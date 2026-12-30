import {
  Column, KeyEvent, Space, Text, UIScene, audioCapture, state, timers, widgets,
  type InputEvent, type Size, type UI,
} from 'rapp'
import {BeaconWidget} from './BeaconWidget'

// The relay on the desktop, reached over Tailscale through the phone. The host must also be in manifest.json.
// This host is a placeholder. Put the host of your own relay here, in BeaconWidget.ts and in manifest.json.
const RELAY = 'https://relay.example.ts.net/glasses'
const POLL_MS = 4000
const SILENCE_MS = 1800   // stop listening this long after the last recognised word
const SEND_SECONDS = 3    // then send after this countdown unless the dial is turned
const colors = {background: 0x000000, text: 0xf4fff9, muted: 0x8fb8a6, accent: 0x9de9c6}

type Glance = {
  recording: boolean; title: string; note: string; heard: string; segments: number
  lastQuestion: string; lastAnswer: string; recentTitle?: string; recentSummary?: string; nextReminder?: string; nextEvent?: string; weather?: string
  ambient?: boolean; started?: string; noteAt?: string; recentAt?: string; lastAt?: string
  todos?: Array<{title: string; due: string; from?: string}>; todoCount?: number; meetingsToday?: number
}
type View = 'pages' | 'menu' | 'todos' | 'meetings' | 'ask'
const MENU = ['Dashboard', 'To-dos', 'Meetings', 'Agents', 'Translate', 'Ask Claude'] as const

type Agent = {pane: string; agent: string; status: string; title: string; folder: string; summary?: string}
const ASK_AGENT: Agent = {pane: 'ask', agent: 'Claude', status: 'ready', title: 'Ask Claude', folder: ''}

// One press starts listening; it stops on a pause and sends after a short countdown.
type Recent = {id: string; title: string; when: string; summary: string; actions: string}

type Stage = 'idle' | 'listening' | 'draft' | 'sending'

// Cut at a word boundary and mark the cut, so a long line doesn't stop mid-word.
// A length of time as "45m" or "1h 12m".
function span(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / 60000))
  return minutes < 60 ? `${minutes}m` : `${Math.floor(minutes / 60)}h ${minutes % 60}m`
}

function shorten(text: string, limit: number): string {
  if (text.length <= limit) return text
  const cut = text.slice(0, limit - 1)
  const space = cut.lastIndexOf(' ')
  return (space > limit / 2 ? cut.slice(0, space) : cut) + '…'
}

// A WAV file around 16-bit PCM, so the desktop can read the piece without being told its format.
function wav(pcm: Uint8Array, sampleRate: number, channels: number): Uint8Array {
  const out = new Uint8Array(44 + pcm.length)
  const view = new DataView(out.buffer)
  const tag = (at: number, text: string) => { for (let i = 0; i < 4; i++) out[at + i] = text.charCodeAt(i) }
  tag(0, 'RIFF'); view.setUint32(4, 36 + pcm.length, true); tag(8, 'WAVE'); tag(12, 'fmt ')
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, channels, true)
  view.setUint32(24, sampleRate, true); view.setUint32(28, sampleRate * channels * 2, true)
  view.setUint16(32, channels * 2, true); view.setUint16(34, 16, true)
  tag(36, 'data'); view.setUint32(40, pcm.length, true)
  out.set(pcm, 44)
  return out
}

// Loudness of a piece of 16-bit PCM, 0 to 32768.
function loudness(bytes: Uint8Array): number {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength - (bytes.byteLength % 2))
  let sum = 0
  const count = view.byteLength / 2
  for (let i = 0; i < view.byteLength; i += 2) { const v = view.getInt16(i, true); sum += v * v }
  return count ? Math.sqrt(sum / count) : 0
}

function reason(error: unknown): string {
  const e = error as {code?: string; message?: string}
  return String(e?.message || e?.code || 'failed')
}

async function call<T>(path: string, body?: unknown): Promise<T> {
  const response = await fetch(RELAY + path, body === undefined
    ? {headers: {accept: 'application/json'}}
    : {method: 'POST', headers: {'content-type': 'application/json'}, body: JSON.stringify(body)})
  const text = await response.text()
  if (!response.ok) {
    let message = `status ${response.status}`
    try { message = (JSON.parse(text) as {error?: string}).error || message } catch { /* keep the status */ }
    throw new Error(message)
  }
  return JSON.parse(text) as T
}

// Pages, turned with the dial: page 0 is the glance (meeting notes or the last answer), then one page per
// coding agent in Herdr. The app opens on the agent last spoken to. On an agent page: press once and speak.
// It stops when you pause and sends after a countdown; turning the dial during the countdown cancels.
export class GlanceScene extends UIScene {
  private readonly width = state(540)
  private readonly height = state(220)
  private readonly inner = state(516)
  private readonly header = state('BEACON')
  private readonly main = state('Connecting to the desktop…')
  private readonly detail = state('')
  private timer: ReturnType<typeof timers.setInterval> | undefined
  private busy = false

  private page = 0
  private view: View = 'pages'
  private at = 0            // which menu entry, to-do or meeting is selected
  private glance: Glance | undefined
  private recent: Recent[] = []
  private showActions = false
  private seenKeys = new Set<string>()
  private agents: Agent[] = []
  private agentsAt = 0
  private stage: Stage = 'idle'
  private draft = ''
  private unsubscribe: Array<() => void> = []
  private silence: unknown
  private countdown: unknown
  private opened = false
  private widgetNote = ''   // what happened when Beacon tried to put its widget on the home screen

  // Translate page: audio is cut into pieces at pauses and each piece is sent to the desktop.
  private translating = false
  private dictating = false
  private startedAt = 0
  private shown = false
  private pieces: Uint8Array[] = []
  private pieceBytes = 0
  private quietBytes = 0
  private loudest = 0
  private floor = 400
  private rate = 16000
  private channels = 1
  private uploads: Promise<void> = Promise.resolve()
  private pieceId = 0        // counts finished pieces, so a late provisional line can't overwrite a final one
  private partialBusy = false
  private partialAt = 0

  protected override onCreate(): void {
    super.onCreate()
    this.unsubscribe.push(
      audioCapture.onBinaryData((frame) => this.onAudio(frame.bytes)),
      audioCapture.onSourceChanged((change) => {
        if (!change.stopped || !(this.translating || this.dictating)) return
        this.translating = false
        this.dictating = false
        if (this.stage === 'listening') this.stage = 'idle'
        this.detail.set('The microphone stopped. Press to start again.')
      }),
    )
    void this.installWidget()
    void this.refresh()
    this.timer = timers.setInterval(() => void this.refresh(), POLL_MS)
  }

  // Put the Beacon widget on the glasses' home screen, replacing an older copy so it always runs this
  // version's code. The outcome is shown on the dashboard's bottom line, since this may not be supported.
  private async installWidget(): Promise<void> {
    let step = 'finding the glasses';
    const sleep = (ms: number) => new Promise<void>((resolve) => {
      const timer = timers.setInterval(() => {
        timers.clearInterval(timer);
        resolve();
      }, ms);
    });
    try {
      let found: Awaited<ReturnType<typeof widgets.devices>> = [];
      for (let attempt = 0; attempt < 8; attempt++) {
        try {
          found = await widgets.devices();
          if (found.length) break;
        } catch (error) {
          if ((error as {message?: string})?.message !== 'NOT_READY') throw error;
        }
        if (attempt < 7) await sleep(2000);
      }
      const device = found[0];
      if (!device) { this.widgetNote = 'Widget: glasses bridge not ready after retries.'; return }
      step = 'reading widget sizes'
      const sizes = await widgets.describe(device.deviceRef).catch((error) => 'unknown (' + reason(error) + ')')
      step = 'clearing the old widget'
      const before = await widgets.list()
      for (const old of before) {
        await widgets.uninstall(old.instanceId).catch(() => widgets.removeLocalRecord(old.instanceId).catch(() => undefined))
      }
      step = 'previewing'
      const preview = await widgets.preview(BeaconWidget, {deviceRef: device.deviceRef, size: 'standard'})
      step = 'installing'
      const installation = await preview.install({schedule: {intervalMs: 60000}})
      step = 'checking'
      const status = await installation.getStatus()
      await preview.dispose().catch(() => undefined)
      this.widgetNote = status.deviceSync === 'stored' || status.deviceSync === 'pending'
        ? `Widget added (${status.deviceSync}). Look on the home screen.`
        : `Widget: ${status.deviceSync}${status.reason ? ' · ' + status.reason : ''}`
      void call('/api/report', {text: `widget ok: devices=${found.length} sizes=${JSON.stringify(sizes)} had=${before.length} status=${JSON.stringify(status)}`}).catch(() => undefined)
    } catch (error) {
      const e = error as {code?: unknown; name?: string; message?: string; stack?: string}
      // Not shown on the lens: this app and firmware do not take third-party widgets yet. One quiet try per
      // launch means the widget appears by itself once an update allows it.
      void call('/api/report', {text: `widget failed while ${step}: name=${e?.name} code=${String(e?.code)} message=${e?.message} stack=${String(e?.stack).slice(0, 300)}`}).catch(() => undefined)
    }
  }

  protected override onResize(size: Size): void {
    super.onResize(size)
    this.width.set(size.width)
    this.height.set(size.height)
    this.inner.set(Math.max(120, size.width - 24))
  }

  protected override onInputEvent(event: InputEvent): void {
    if (!(event instanceof KeyEvent) || event.repeat) return
    const key = event.key ?? ''
    // Dial and temple keys arrive as key codes; arrow keys and Enter are accepted too, for the emulator.
    const next = key === 'ArrowRight' || key === 'ArrowDown' || [22, 20, 39, 40].includes(event.code)
    const previous = key === 'ArrowLeft' || key === 'ArrowUp' || [21, 19, 37, 38].includes(event.code)
    const press = key === 'Enter' || key === ' ' || [23, 66, 13, 32].includes(event.code)
    // Tell the desktop about each new key once, so unmapped crown gestures can be found out.
    const name = `${event.code}/${key}`
    if (!this.seenKeys.has(name)) {
      this.seenKeys.add(name)
      void call('/api/report', {text: `key code=${event.code} key=${key} mapped=${next ? 'next' : previous ? 'previous' : press ? 'press' : 'no'}`}).catch(() => undefined)
    }
    if (next) this.turn(1)
    else if (previous) this.turn(-1)
    else if (press) void this.press()
    else this.detail.set(`Key ${event.code}${key ? ' ' + key : ''} is not mapped yet.`)
  }

  private get translatePage(): number { return this.agents.length + 1 }

  private async toggleTranslate(): Promise<void> {
    if (this.translating) {
      this.translating = false
      this.cut()
      await audioCapture.stopStream().catch(() => undefined)
      this.detail.set('Stopped. Press to translate again.')
      return
    }
    try {
      // The four-microphone mode hears the room, which is what a conversation needs.
      const source = await this.openMicrophone('microphone.4mic')
      this.translating = true
      this.header.set('TRANSLATE · listening')
      this.main.set('Listening…')
      this.detail.set(`${source.label}. Press to stop.`)
    } catch (error) {
      this.main.set('Can’t listen.')
      this.detail.set(reason(error))
    }
  }

  // Start streaming from the glasses' microphone in the wanted mode, or from whatever microphone there is.
  private async openMicrophone(channel: string) {
    const sources = await audioCapture.sources()
    const source = sources.find((s) => s.kind === 'glasses' && s.channelId === channel)
      ?? sources.find((s) => s.kind === 'glasses') ?? sources[0]
    if (!source) throw new Error('No microphone is available.')
    if (!/16|s16|pcm/i.test(source.format)) throw new Error(`Unsupported audio format ${source.format}.`)
    this.rate = source.sampleRate
    this.channels = source.channels
    this.pieces = []; this.pieceBytes = 0; this.quietBytes = 0; this.loudest = 0
    this.startedAt = Date.now()
    await audioCapture.startStream({sources: [source], mode: 'independent', onSourceLoss: 'stopAll', delivery: 'binary'})
    return source
  }

  private take(): Uint8Array {
    const pcm = new Uint8Array(this.pieceBytes)
    let at = 0
    for (const piece of this.pieces) { pcm.set(piece, at); at += piece.length }
    this.pieces = []; this.pieceBytes = 0; this.quietBytes = 0; this.loudest = 0
    return pcm
  }

  private onAudio(bytes: Uint8Array): void {
    if (this.dictating) return this.onDictation(bytes)
    if (!this.translating) return
    const level = loudness(bytes)
    // The quiet level is learned from the quietest moments, so a noisy room doesn't count as speech.
    this.floor = Math.max(150, Math.min(this.floor * 1.002, level < this.floor ? level * 0.5 + this.floor * 0.5 : this.floor * 1.002))
    const quiet = level < this.floor * 2.5
    this.pieces.push(bytes.slice())
    this.pieceBytes += bytes.length
    this.quietBytes = quiet ? this.quietBytes + bytes.length : 0
    if (!quiet) this.loudest = Math.max(this.loudest, level)
    const second = this.rate * this.channels * 2
    // Cut at a pause once there is enough to translate, or after seven seconds without one.
    if ((this.pieceBytes > second * 1.5 && this.quietBytes > second * 0.45) || this.pieceBytes > second * 7) this.cut()
    else if (this.loudest > 0 && this.pieceBytes > second * 1.2 && !this.partialBusy && Date.now() - this.partialAt > 1200) this.peek()
  }

  // While the person is still talking, translate the sentence so far and show it as a provisional line.
  private peek(): void {
    const id = this.pieceId
    const pcm = new Uint8Array(this.pieceBytes)
    let at = 0
    for (const piece of this.pieces) { pcm.set(piece, at); at += piece.length }
    this.partialBusy = true
    this.partialAt = Date.now()
    void fetch(RELAY + '/api/translate?partial=1', {method: 'POST', headers: {'content-type': 'audio/wav'}, body: wav(pcm, this.rate, this.channels)})
      .then(async (response) => {
        if (!response.ok) return
        const line = JSON.parse(await response.text()) as {heard: string; english: string}
        if (!line.english || id !== this.pieceId || !this.translating || this.view !== 'pages' || this.page !== this.translatePage) return
        this.shown = true
        this.main.set(line.english + ' …')
        this.detail.set(shorten(line.heard, 110))
      })
      .catch(() => undefined)
      .finally(() => { this.partialBusy = false })
  }

  private cut(): void {
    const spoken = this.loudest > 0 && this.pieceBytes - this.quietBytes > this.rate * this.channels * 2 * 0.3
    const pcm = this.take()
    this.pieceId += 1
    if (!spoken) return
    const body = wav(pcm, this.rate, this.channels)
    // One upload at a time, in order, so lines appear in the order they were said.
    this.uploads = this.uploads.then(async () => {
      try {
        const response = await fetch(RELAY + '/api/translate', {method: 'POST', headers: {'content-type': 'audio/wav'}, body})
        if (!response.ok) throw new Error(`status ${response.status}`)
        const line = JSON.parse(await response.text()) as {heard: string; english: string}
        if (!line.english || this.view !== 'pages' || this.page !== this.translatePage) return
        this.shown = true
        this.main.set(line.english)
        if (this.translating) this.detail.set(shorten(line.heard, 110))
      } catch (error) {
        if (this.view === 'pages' && this.page === this.translatePage) this.detail.set('Translation failed: ' + reason(error))
      }
    })
  }

  private turn(step: number): void {
    if (this.stage === 'listening') return
    if (this.translating) void this.toggleTranslate()
    this.shown = false
    if (this.stage === 'draft') {
      // Turning the dial throws the draft away instead of sending it.
      timers.clearInterval(this.countdown)
      this.stage = 'idle'
      this.draft = ''
      void this.refresh()
      return
    }
    this.move(step)
    void this.refresh(true)
  }

  private openMenu(entry: number): void {
    this.view = 'menu'
    this.at = entry
  }

  // The crown alone gets everywhere: turn to move, press to open, and turn back past the first item of any
  // list to return to the menu. From the dashboard, any turn or press opens the menu.
  private move(step: number): void {
    if (this.view === 'menu') {
      const to = this.at + step
      if (to < 0) { this.view = 'pages'; this.page = 0 }      // above the top: back to the dashboard
      else this.at = Math.min(MENU.length - 1, to)
    } else if (this.view === 'todos' || this.view === 'meetings') {
      const count = this.view === 'todos' ? (this.glance?.todos?.length ?? 0) : this.recent.length
      const to = this.at + step
      this.showActions = false
      if (to < 0) this.openMenu(this.view === 'todos' ? 1 : 2)
      else this.at = Math.min(Math.max(0, count - 1), to)
    } else if (this.view === 'ask') {
      this.view = 'menu'
      this.at = MENU.length - 1
    } else if (this.page === 0) {
      this.openMenu(step > 0 ? 1 : 0)
    } else if (this.page === this.translatePage) {
      this.openMenu(4)
    } else {
      const to = this.page + step
      if (to < 1) this.openMenu(3)
      else this.page = Math.min(this.agents.length, to)
      this.main.set('…')
      this.detail.set('')
    }
  }

  private async press(): Promise<void> {
    if (this.view === 'menu') {
      const entry = this.at
      this.view = entry === 1 ? 'todos' : entry === 2 ? 'meetings' : entry === 5 ? 'ask' : 'pages'
      this.at = 0
      this.showActions = false
      if (entry === 0) this.page = 0
      if (entry === 3) this.page = this.agents.length ? 1 : 0
      if (entry === 4) this.page = this.translatePage
      this.main.set('…')
      this.detail.set('')
      return void this.refresh(true)
    }
    if (this.view === 'todos') {
      const todo = this.glance?.todos?.[this.at]
      if (!todo) return
      this.main.set('Done: ' + todo.title)
      this.detail.set('')
      await call('/api/todos/done', {title: todo.title}).catch(() => undefined)
      this.at = Math.max(0, this.at - 1)
      return void this.refresh(true)
    }
    if (this.view === 'meetings') {
      this.showActions = !this.showActions
      return void this.refresh(true)
    }
    if (this.view === 'ask') {
      if (this.stage === 'idle') await this.startListening(ASK_AGENT)
      else if (this.stage === 'listening') await this.stopListening()
      else if (this.stage === 'draft') await this.send(ASK_AGENT)
      return
    }
    if (this.page === 0) {
      this.openMenu(0)
      return void this.refresh(true)
    }
    if (this.page === this.translatePage) return this.toggleTranslate()
    const agent = this.agents[this.page - 1]
    if (!agent) return
    if (this.stage === 'idle') await this.startListening(agent)
    else if (this.stage === 'listening') await this.stopListening()
    else if (this.stage === 'draft') await this.send(agent)
  }

  // A prompt is recorded whole and transcribed by Whisper on the desktop, which hears names and code words
  // better than the phone's recogniser. It ends on a pause, on a press, or after 40 seconds.
  private async startListening(agent: Agent): Promise<void> {
    this.draft = ''
    this.stage = 'listening'
    this.header.set(`SPEAK · ${shorten(agent.title, 30)}`)
    this.main.set('Listening…')
    this.detail.set('Speak. It sends when you pause.')
    try {
      await this.openMicrophone('microphone.24h')
      this.dictating = true
    } catch (error) {
      this.stage = 'idle'
      this.main.set('Can’t listen.')
      this.detail.set(reason(error))
    }
  }

  private onDictation(bytes: Uint8Array): void {
    const level = loudness(bytes)
    this.floor = Math.max(150, Math.min(this.floor * 1.002, level < this.floor ? level * 0.5 + this.floor * 0.5 : this.floor * 1.002))
    const quiet = level < this.floor * 2.5
    const second = this.rate * this.channels * 2
    this.pieces.push(bytes.slice())
    this.pieceBytes += bytes.length
    this.quietBytes = quiet ? this.quietBytes + bytes.length : 0
    if (!quiet) this.loudest = Math.max(this.loudest, level)
    const waited = Date.now() - this.startedAt
    if (this.loudest > 0 && this.quietBytes > second * (SILENCE_MS / 1000)) void this.stopListening()
    else if (this.loudest === 0 && waited > 8000) void this.stopListening()
    else if (waited > 40000) void this.stopListening()
  }

  private async stopListening(): Promise<void> {
    if (this.stage !== 'listening' || !this.dictating) return
    this.dictating = false
    this.stage = 'sending'
    const spoken = this.loudest > 0
    const body = wav(this.take(), this.rate, this.channels)
    await audioCapture.stopStream().catch(() => undefined)
    let text = ''
    if (spoken) {
      this.main.set('…')
      this.detail.set('Transcribing.')
      try {
        const response = await fetch(RELAY + '/api/transcribe', {method: 'POST', headers: {'content-type': 'audio/wav'}, body})
        if (!response.ok) throw new Error(`status ${response.status}`)
        text = (JSON.parse(await response.text()) as {text: string}).text.trim()
      } catch (error) {
        this.stage = 'idle'
        this.main.set('Couldn’t transcribe that.')
        this.detail.set(reason(error) + ' Press to try again.')
        return
      }
    }
    if (!text) {
      this.stage = 'idle'
      this.main.set('Didn’t catch that.')
      this.detail.set('Press to try again.')
      return
    }
    this.draft = text
    this.stage = 'draft'
    this.header.set('SENDING')
    this.main.set(text)
    const agent = this.view === 'ask' ? ASK_AGENT : this.agents[this.page - 1]
    let left = SEND_SECONDS
    this.detail.set(`Sending in ${left}. Turn the dial to cancel.`)
    this.countdown = timers.setInterval(() => {
      if (this.stage !== 'draft') return timers.clearInterval(this.countdown)
      left -= 1
      if (left > 0) return this.detail.set(`Sending in ${left}. Turn the dial to cancel.`)
      timers.clearInterval(this.countdown)
      if (agent) void this.send(agent)
    }, 1000)
  }

  private async send(agent: Agent): Promise<void> {
    if (this.stage !== 'draft') return
    timers.clearInterval(this.countdown)
    this.stage = 'sending'
    this.detail.set('Sending…')
    try {
      if (agent.pane === 'ask') {
        await call<{answer: string}>('/api/ask', {question: this.draft})
        this.draft = ''
        this.stage = 'idle'
        void this.refresh(true)
        return
      }
      await call(`/api/agents/${encodeURIComponent(agent.pane)}/prompt`, {text: this.draft})
      this.draft = ''
      this.stage = 'idle'
      this.main.set('Sent.')
      this.detail.set('')
    } catch (error) {
      this.stage = 'draft'
      this.detail.set(reason(error) + ' Press to retry.')
    }
  }

  private async refresh(force = false): Promise<void> {
    if (this.busy && !force) return
    if (this.stage !== 'idle' || this.translating) return
    this.busy = true
    let page = this.page
    try {
      if (Date.now() - this.agentsAt > 30000) {
        try {
          const listed = await call<{agents: Agent[]; last?: string}>('/api/agents')
          const current = this.agents[this.page - 1]?.pane
          this.agents = listed.agents
          this.agentsAt = Date.now()
          // Keep the same agent in view if the list changed; on first load, open on the one last spoken to.
          const want = this.page > 0 && this.page !== this.translatePage ? current : undefined
          this.opened = true
          if (want) this.page = this.agents.findIndex((a) => a.pane === want) + 1
          else if (this.page > this.agents.length + 1) this.page = 0
        } catch { /* agents are optional: the glance page still works without Herdr */ }
      }
      page = this.page
      if (this.view !== 'pages') await this.showView()
      else if (page === 0) await this.showGlance()
      else if (page === this.translatePage) this.showTranslate()
      else await this.showAgent(page)
    } catch (error) {
      if (page !== this.page || this.stage !== 'idle') return
      this.header.set('LENS')
      this.main.set('Can’t reach the desktop.')
      this.detail.set('Check Tailscale is on. ' + reason(error))
    } finally {
      this.busy = false
    }
  }

  // The first page is a dashboard that can stay up all day: the time and what Lens is doing on top, the
  // newest thing worth reading in the middle (a fresh note, a just-finished meeting, a fresh answer, or
  // otherwise the agents and the next reminder), and a quieter status line underneath.
  private async showGlance(): Promise<void> {
    const glance = await call<Glance>('/api/glance')
    this.glance = glance
    if (this.view !== 'pages' || this.page !== 0 || this.stage !== 'idle') return
    const now = new Date()
    const clock = `${now.getHours() % 12 || 12}:${String(now.getMinutes()).padStart(2, '0')}`
    const since = (at?: string) => (at ? Date.now() - Date.parse(at) : Infinity)
    const mode = !glance.recording ? 'BEACON'
      : glance.ambient || glance.title === 'Listening' ? `LISTENING ${span(since(glance.started))}`
      : `REC ${span(since(glance.started))} · ${shorten(glance.title || 'Meeting', 22)}`
    this.header.set(`${clock} · ${mode}`)

    const by = (status: string) => this.agents.filter((a) => a.status === status).length
    // Name the agent when only one is waiting: that is the one to go and answer.
    const waiting = this.agents.filter((a) => a.status === 'blocked')
    const agents = [
      waiting.length === 1 ? `Needs you: ${shorten(waiting[0].title || waiting[0].folder, 26)}`
        : waiting.length ? `${waiting.length} agents need you` : '',
      by('done') ? `${by('done')} done` : '',
      by('working') ? `${by('working')} working` : '',
    ].filter(Boolean).join(' · ')
    const heard = glance.recording && glance.heard ? '… ' + glance.heard.slice(-70) : ''
    const todos = glance.todos ?? []
    const count = glance.todoCount ?? todos.length
    const met = glance.meetingsToday ?? 0
    const tally = `${count} to-do${count === 1 ? '' : 's'} · ${met} meeting${met === 1 ? '' : 's'} written up today`

    if (glance.recording && glance.note && since(glance.noteAt) < 300000) {
      this.main.set(glance.note)
      this.detail.set([tally, agents].filter(Boolean).join('  ·  '))
    } else if (glance.recentTitle && since(glance.recentAt) < 600000) {
      this.main.set('Written up: ' + shorten(glance.recentTitle, 40) + '. ' + (glance.recentSummary || ''))
      this.detail.set([tally, agents].filter(Boolean).join('  ·  '))
    } else if (glance.lastAnswer && since(glance.lastAt) < 600000) {
      this.main.set(glance.lastAnswer)
      this.detail.set([tally, agents].filter(Boolean).join('  ·  '))
    } else {
      const lines = todos.length
        ? [tally, ...todos.slice(0, 3).map((t) => '· ' + shorten(t.title, t.due ? 26 : 36) + (t.due ? ' · ' + t.due : ''))]
        : [
            'No to-dos yet.',
            glance.nextEvent ? shorten(glance.nextEvent, 44) : '',
            glance.weather ? shorten(glance.weather, 44) : '',
            met ? `${met} meeting${met === 1 ? '' : 's'} written up today.` : '',
            glance.recentTitle ? 'Last: ' + shorten(glance.recentTitle, 32) : '',
            glance.nextReminder || '',
          ].filter(Boolean)
      this.main.set(lines.slice(0, 4).join('\n'))
      this.detail.set(this.widgetNote || [agents, heard || (glance.recording ? '' : 'Lens is not listening.')].filter(Boolean).join('  ·  '))
    }
  }

  // The menu and the two lists opened from it.
  private async showView(): Promise<void> {
    const view = this.view
    if (view === 'meetings') this.recent = (await call<{meetings: Recent[]}>('/api/recent')).meetings
    else this.glance = await call<Glance>('/api/glance')
    if (this.view !== view || this.stage !== 'idle') return
    if (view === 'menu') {
      const glance = this.glance
      const busy = this.agents.filter((a) => a.status === 'working' || a.status === 'blocked').length
      const notes = [
        glance?.recording ? 'listening' : 'not listening',
        `${glance?.todoCount ?? 0}`,
        `${glance?.meetingsToday ?? 0} today`,
        `${this.agents.length}${busy ? ', ' + busy + ' busy' : ''}`,
        'German, Hindi, Marathi',
        'Claude via Tailscale',
      ]
      // Four lines fit, so the list slides to keep the chosen entry in view.
      const first = Math.max(0, Math.min(this.at - 1, MENU.length - 4))
      this.header.set('BEACON · MENU')
      this.main.set(MENU.slice(first, first + 4).map((name, i) =>
        `${first + i === this.at ? '> ' : '   '}${name} (${notes[first + i]})`).join('\n'))
      this.detail.set('Turn to move, press to open. Turn back past the top for the dashboard.')
    } else if (view === 'ask') {
      this.header.set('ASK · CLAUDE')
      const last = this.glance?.lastAnswer
      this.main.set(last || 'Press to speak a question.')
      this.detail.set(last ? 'Press to ask again. Turn back for the menu.' : 'Claude on the desktop, over Tailscale.')
    } else if (view === 'todos') {
      const todos = this.glance?.todos ?? []
      this.at = Math.min(this.at, Math.max(0, todos.length - 1))
      const todo = todos[this.at]
      this.header.set(todo ? `TO-DO ${this.at + 1}/${todos.length}${todo.due ? ' · ' + todo.due : ''}` : 'TO-DOS')
      this.main.set(todo ? todo.title : 'Nothing to do.')
      this.detail.set(todo
        ? `${todo.from ? 'From: ' + shorten(todo.from, 44) + '. ' : ''}Press when done. Turn back for the menu.`
        : 'Turn back for the menu.')
    } else {
      this.at = Math.min(this.at, Math.max(0, this.recent.length - 1))
      const meeting = this.recent[this.at]
      this.header.set(meeting ? `${this.at + 1}/${this.recent.length} · ${meeting.when} · ${shorten(meeting.title, 28)}` : 'MEETINGS')
      this.main.set(meeting
        ? shorten((this.showActions ? 'Actions: ' + (meeting.actions || 'none recorded.') : meeting.summary) || meeting.title, 170)
        : 'No meetings written up yet.')
      this.detail.set(meeting
        ? `Press for ${this.showActions ? 'the summary' : 'action items'}. Turn back for the menu.`
        : 'Turn back for the menu.')
    }
  }

  private showTranslate(): void {
    if (this.shown) return   // keep the last translation on screen after stopping
    this.header.set('TRANSLATE · German, Hindi, Marathi → English')
    this.main.set('Press to start translating what you hear.')
    this.detail.set('Press again to stop.')
  }

  private async showAgent(page: number): Promise<void> {
    const agent = this.agents[page - 1]
    if (!agent) {
      this.page = 0
      return
    }
    this.header.set(`${page}/${this.agents.length} · ${shorten(agent.title, 24)} · ${agent.status}`)
    const reply = await call<Agent>(`/api/agents/${encodeURIComponent(agent.pane)}/reply`)
    if (this.view !== 'pages' || this.page !== page || this.stage !== 'idle') return
    this.header.set(`${page}/${this.agents.length} · ${shorten(agent.title, 24)} · ${reply.status}`)
    this.main.set(reply.summary || 'No recent reply.')
    this.detail.set(reply.status === 'blocked' ? 'Waiting on you. Answer on the phone.' : 'Press to speak a prompt. Turn back past the first for the menu.')
  }

  protected override buildContent(): UI {
    return Column({justify: 'start'}, [
      Text({str: this.header, maxLines: 1}).style({width: this.inner, height: 20, fontSize: 14, textColor: colors.accent}),
      Space(6),
      Text({str: this.main, maxLines: 4}).style({width: this.inner, height: 116, fontSize: 24, textColor: colors.text}),
      Space(6),
      Text({str: this.detail, maxLines: 2}).style({width: this.inner, height: 44, fontSize: 14, textColor: colors.muted}),
    ]).style({width: this.width, height: this.height, padding: 12, background: colors.background})
  }
}
