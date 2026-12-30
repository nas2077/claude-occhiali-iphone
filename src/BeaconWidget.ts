import {Column, Text, UIWidget, type UI} from 'rapp'

// The home-screen widget: to-dos and what Lens is doing, refreshed on its own once a minute even when Beacon
// is closed. This module runs as its own task, so it must not import the scene or start timers.
const RELAY = 'https://relay.example.ts.net/glasses'

export type BeaconModel = {head: string; lines: string[]}

type Glance = {
  recording?: boolean; ambient?: boolean; title?: string; note?: string; noteAt?: string
  todos?: Array<{title: string; due: string}>; todoCount?: number; meetingsToday?: number
  recentTitle?: string; recentAt?: string
}

function fit(text: string, limit: number): string {
  return text.length <= limit ? text : text.slice(0, limit - 1).trimEnd() + '…'
}

export class BeaconWidget extends UIWidget<BeaconModel> {
  get previewModel(): BeaconModel {
    return {head: 'BEACON', lines: ['Waiting for the desktop…']}
  }

  build(model: Readonly<BeaconModel>): UI {
    const width = this.viewport.width
    const height = this.viewport.height
    const inner = Math.max(40, width - 16)
    const small = Math.max(11, Math.min(14, Math.round(height / 9)))
    const body = Math.max(13, Math.min(20, Math.round(height / 6.5)))
    // About how many characters fit on a line at the body size.
    const chars = Math.max(12, Math.floor(inner / (body * 0.52)))
    const rows = Math.max(1, Math.floor((height - 16 - small - 6) / (body + 5)))
    const line = (at: number) => fit(model.lines[at] ?? '', chars)
    return Column({justify: 'start'}, [
      Text({str: fit(model.head, Math.floor(inner / (small * 0.55))), maxLines: 1})
        .style({width: inner, height: small + 6, fontSize: small, textColor: 0x9de9c6}),
      Text({str: line(0), maxLines: 1}).style({width: inner, height: body + 5, fontSize: body, textColor: 0xf4fff9}),
      Text({str: rows > 1 ? line(1) : '', maxLines: 1}).style({width: inner, height: body + 5, fontSize: body, textColor: 0xf4fff9}),
      Text({str: rows > 2 ? line(2) : '', maxLines: 1}).style({width: inner, height: body + 5, fontSize: body, textColor: 0xf4fff9}),
      Text({str: rows > 3 ? line(3) : '', maxLines: 1}).style({width: inner, height: body + 5, fontSize: body, textColor: 0xf4fff9}),
    ]).style({width, height, padding: 8, backgroundColor: 0x000000})
  }

  async update(old: Readonly<BeaconModel>, context: {signal: AbortSignal}): Promise<BeaconModel> {
    try {
      const response = await fetch(RELAY + '/api/glance', {headers: {accept: 'application/json'}, signal: context.signal})
      if (!response.ok) throw new Error(`status ${response.status}`)
      const glance = JSON.parse(await response.text()) as Glance
      const count = glance.todoCount ?? 0
      const met = glance.meetingsToday ?? 0
      const state = !glance.recording ? 'not listening' : glance.ambient ? 'listening' : 'recording'
      const head = `BEACON · ${state} · ${count} to-do${count === 1 ? '' : 's'} · ${met} written up`
      const fresh = (at?: string, ms = 600000) => Boolean(at) && Date.now() - Date.parse(at as string) < ms
      const lines: string[] = []
      if (glance.recording && glance.note && fresh(glance.noteAt, 300000)) lines.push(glance.note)
      else if (glance.recentTitle && fresh(glance.recentAt)) lines.push('Written up: ' + glance.recentTitle)
      for (const todo of glance.todos ?? []) lines.push('· ' + todo.title + (todo.due ? ' · ' + todo.due : ''))
      if (!lines.length) lines.push('No to-dos yet.')
      return {head, lines: lines.slice(0, 4)}
    } catch {
      return {head: 'BEACON · can’t reach the desktop', lines: [...old.lines]}
    }
  }
}
