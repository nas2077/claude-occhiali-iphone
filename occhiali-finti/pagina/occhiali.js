{
const $ = (id) => document.getElementById(id), penna = $('schermo').getContext('2d'), foglio = penna.createImageData(540, 220)
const C = { impegno: 1, meteo: 2, sentito: 5, domanda: 8, risposta: 9, fare: 11, bozza: 16, stato: 17, voce: 18, traduzione: 19, strada: 25, posa: 26, percorso: 27, via: 28, agenda: 30, tramonto: 32, citta: 33, pausa: 35, timer: 37 }
let o, prima = 0, giro = 1, ascolta = false, traduce = false, timer = [], viaggio = null, chiedi = null, cerca = false, detta = null, discorso = [], ferma = null
let fare = [['Chiamare la banca', 'today'], ['Prenotare il treno', 'Fri 9:00 AM'], ['Comprare il pane', '']]
const ora = () => new Date(), minuti = (d = ora()) => d.getHours() * 60 + d.getMinutes(), secondi = (d = ora()) => minuti(d) * 60 + d.getSeconds()
const orario = (m) => `${Math.floor(m / 60) % 24}:${String(m % 60).padStart(2, '0')}`

// --- il telefono manda parole agli occhiali ---
const byte = new TextEncoder()
function taglia(t, max) { let b = byte.encode(t); if (b.length <= max) return b; while (b.length > max - 3) { t = t.replace(/\s*\S+$/, '') || t.slice(0, -1); b = byte.encode(t) } return byte.encode(t + '…') }
function campo(quale, testo, riga = 0, quante = 0, g = 0) { const b = taglia(String(testo), 240); new Uint8Array(o.memory.buffer).set(b, o.parole()); o.campo(quale, riga, quante, g, b.length) }
function lista(quale, righe) { giro = giro % 250 + 1; if (!righe.length) campo(quale, '', 0, 0, giro); righe.forEach((r, i) => campo(quale, r, i, righe.length, giro)) }
function avvisa(app, chi, testo) { const p = [app, chi, testo].map((t) => byte.encode(t)), m = new Uint8Array(o.memory.buffer, o.parole(), 4096); let i = 0; for (const b of p) { m.set(b, i); i += b.length } o.notifica(...p.map((b) => b.length)) }
function orologio() { const d = ora(); o.orologio(d.getFullYear(), d.getMonth() + 1, d.getDate(), d.getDay() || 7, d.getHours(), d.getMinutes(), d.getSeconds()) }
function giornata() {
  const m = minuti(), a = Math.min(m + 49, 1380), b = Math.min(m + 240, 1410)
  campo(C.meteo, '7°C Partly Cloudy · H 9° L 2°'); campo(C.citta, 'Milano'); campo(C.tramonto, '1005')
  campo(C.agenda, `${a} ${a + 29} - Dentista\n${b} ${b + 29} ${b - 25} Cena da Marco`)
  lista(C.fare, fare.map((r) => r.join('\x1f')))
}
const mandaTimer = () => campo(C.timer, timer.length ? [secondi(), ...timer.map((t) => `${t.fine % 86400} ${t.nome}`)].join('\x1f') : '')

const hex = (...punti) => punti.flat().map((n) => Math.round(n).toString(16).padStart(2, '0')).join('')
// Punti ogni 5 metri: su, a destra, su. Le vie intorno sono di fantasia.
const GIRO = [[128, 40], [128, 130], [192, 130], [192, 250]]
const STRADE = ['0' + hex([20, 126], [90, 129], [128, 130], [192, 130], [250, 136]), '0' + hex([128, 5], [128, 130], [131, 190], [138, 250]), '1' + hex([192, 10], [192, 130], [192, 250]), '1' + hex([15, 78], [128, 80], [192, 84], [250, 82]), '1' + hex([20, 184], [131, 188], [192, 190], [250, 180]),
  '2' + hex([72, 10], [78, 127], [70, 250]), '2' + hex([160, 20], [160, 130], [163, 189]), '2' + hex([226, 40], [222, 133], [228, 240]), '2' + hex([30, 40], [128, 46], [192, 44]), '3' + hex([100, 80], [103, 129]), '3' + hex([128, 158], [192, 160]), '3' + hex([40, 220], [134, 222])]

// --- una strada di prova: parte subito e si muove ---
function parti(meta, mezzo) {
  const passi = [[450, 'Via Carducci', 'right'], [320, 'Corso Magenta', 'left'], [600, 'Sempre dritto', 'straight'], [0, 'Sei arrivato', 'arrive']]
  viaggio = { meta, passi, i: 0, resta: passi[0][0], passo: mezzo === 'piedi' ? 14 : mezzo === 'auto' ? 60 : 32, mezzo }
  campo(C.percorso, hex(...GIRO)); lista(C.via, STRADE)
  avanza()
}
function avanza() {
  if (!viaggio) return
  const v = viaggio, [, dire, verso] = v.passi[v.i], poi = v.passi[v.i + 1], tutto = v.resta + v.passi.slice(v.i + 1).reduce((s, p) => s + p[0], 0)
  const durata = Math.max(1, Math.ceil(tutto / (v.mezzo === 'piedi' ? 78 : v.mezzo === 'auto' ? 420 : 230)))
  campo(C.strada, [v.resta ? `${v.resta} m` : 'Arrivo', dire, tutto ? `${orario(minuti() + durata)} · ${durata} min` : '', poi ? poi[1] : '', v.meta, verso, ...(v.mezzo === 'piedi' ? ['0'] : [])].join('\x1f'))
  const n = Math.min(v.i, 2), [[x, y], [X, Y]] = [GIRO[n], GIRO[n + 1]], f = v.i > 2 ? 1 : 1 - v.resta / v.passi[v.i][0]
  campo(C.posa, hex([x + (X - x) * f, y + (Y - y) * f, n === 1 ? 0 : 127, n === 1 ? 127 : 0]))
  if (!v.resta) { if (v.i === v.passi.length - 1) { if (!v.fine) v.fine = setTimeout(basta, 6000); return } v.i++; v.resta = v.passi[v.i][0]; return }
  v.resta = Math.max(0, v.resta - v.passo)
}
function basta() { if (viaggio) clearTimeout(viaggio.fine); viaggio = null; campo(C.strada, ''); campo(C.percorso, ''); campo(C.posa, ''); lista(C.via, []) }

// --- Claude ---
const COME = `Sei Claude dentro un paio di occhiali smart. Rispondi sempre in italiano con una o due frasi corte, al massimo 200 caratteri, prima il dato richiesto. Solo testo semplice: niente elenchi, markdown, emoji o indirizzi web. Non hai la posta né i messaggi di chi parla: se te li chiede, di' che negli occhiali finti non ci sono.`
async function domanda(testo) {
  testo = testo.trim(); if (!testo) return
  ascolta = false; campo(C.voce, 'idle')
  if (traduce) return traduci(testo)
  mostra(testo, '')
  const via = GlassesRules.viaggioDetto(testo)
  if (via?.ferma) { basta(); return mostra(testo, 'Navigazione finita.') }
  if (via) { mostra(testo, `Strada di prova verso ${via.meta}.`); return setTimeout(parti, 1100, via.meta, via.mezzo || 'bici') }
  const t = GlassesRules.timerSaid(testo)
  if (t) {
    if (t.timer?.cancel) timer = t.timer.label ? timer.filter((x) => x.nome !== t.timer.label) : []
    else if (t.timer) timer = [...timer, { fine: secondi() + t.timer.seconds, nome: t.timer.label || `${Math.round(t.timer.seconds / 60) || 1} min` }].slice(-3)
    mandaTimer(); return mostra(testo, t.answer)
  }
  if (!chiedi) return mostra(testo, 'Claude qui non è disponibile: apri la pagina dentro Claude.')
  ferma?.abort(); const mio = ferma = new AbortController(); campo(C.risposta, 'Ci penso…')
  const d = ora(), agenda = `Oggi è ${d.toLocaleDateString('it-IT', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })}, ore ${orario(minuti(d))}. Impegni di esempio: dentista tra poco, cena da Marco stasera. Cose da fare: ${fare.map((r) => r[0]).join(', ') || 'nessuna'}.`
  const storia = [...discorso, { role: 'user', content: testo }]
  try {
    const r = await chiedi([{ role: 'user', content: `${COME}\n${agenda}\n\nConversazione:\n${storia.map((m) => (m.role === 'user' ? 'Persona: ' : 'Tu: ') + m.content).join('\n')}\n\nScrivi solo la tua prossima risposta.` }], { signal: mio.signal, cache: false, ...(cerca ? { webSearch: true } : {}), onText: ({ text }) => { if (ferma === mio && !/^Thinking/.test(text)) campo(C.risposta, text.replace(/[*#`_]/g, '')) } })
    if (ferma !== mio) return
    const detto = r.text.replace(/[*#`_]/g, '').trim(); discorso = [...storia, { role: 'assistant', content: detto }].slice(-8); campo(C.risposta, detto)
  } catch (e) {
    if (ferma !== mio) return
    campo(C.risposta, e?.code === 'not_granted' ? 'Per rispondere serve il tuo permesso.' : e?.code === 'rate_limited' ? 'Troppe domande di fila: aspetta un momento.' : 'Non ho risposto. Riprova.')
  }
}
function mostra(d, r) { campo(C.domanda, d); campo(C.risposta, r) }
async function traduci(testo) {
  campo(C.sentito, testo); if (!chiedi) return
  try { const r = await chiedi(`Traduci in italiano. Se è già italiano, traduci in inglese. Scrivi solo la traduzione.\n\n${testo}`, { cache: false }); if (traduce) campo(C.traduzione, r.text) } catch { campo(C.stato, 'Traduzione non riuscita') }
}
// Le parole arrivano prima che si apra la domanda: gli occhiali vanno su Claude da soli.
function manda(testo) { if (!testo.trim()) return; if (!ascolta && !traduce) { chiuso = true; o.tasto(2, 0); passo(1 / 60); passo(1 / 60); chiuso = false } domanda(testo) }
let chiuso = false

function azioni() {
  for (let a; (a = o.azione());) {
    const cosa = a & 255, riga = a >> 8 & 255, arg = a >>> 16
    if (cosa === 1) giornata()
    if (cosa === 2) { fare.splice(riga, 1); lista(C.fare, fare.map((r) => r.join('\x1f'))) }
    if (cosa === 3) { if (chiuso) continue; ascolta = true; campo(C.voce, 'listening'); $('testo').placeholder = 'Ti ascolto: scrivi o detta'; $('testo').focus({ preventScroll: true }) }
    if (cosa === 4) { if ($('testo').value.trim()) invia(); else { ascolta = false; campo(C.voce, 'idle') } }
    if (cosa === 6) { ascolta = false; campo(C.voce, 'idle'); campo(C.bozza, ''); $('testo').value = '' }
    if (cosa === 7) { traduce = arg === 1; campo(C.traduzione, ''); campo(C.sentito, ''); campo(C.voce, traduce ? 'translating' : 'idle') }
    if (cosa === 8) campo(C.pausa, arg ? String((minuti() + arg) % 1440) : '')
    if (cosa !== 3 && !ascolta) $('testo').placeholder = traduce ? 'Scrivi in un’altra lingua' : 'Parla con Claude'
  }
}
function invia() { const t = $('testo').value; $('testo').value = ''; detta?.stop?.(); manda(t); $('testo').placeholder = 'Parla con Claude' }

// --- schermo: luce verde ---
const VERDE = Array.from({ length: 256 }, (_, l) => [l * .36, l, l * .58])
function disegna(spento) {
  const p = new Uint8Array(o.memory.buffer, o.punti(), 118800), q = foglio.data
  for (let i = 0, j = 0; i < 118800; i++, j += 4) { const l = spento ? 0 : p[i], c = VERDE[l]; q[j] = c[0]; q[j + 1] = c[1]; q[j + 2] = c[2]; q[j + 3] = l ? 255 : 0 }
  penna.putImageData(foglio, 0, 0)
}
function passo(dt) { const r = o.passo(dt); if (r) disegna(r === 2); azioni() }
function fotogramma(t) { passo(Math.min(.05, Math.max(.001, (t - prima) / 1000))); prima = t; requestAnimationFrame(fotogramma) }

// --- rotella ---
let y0 = null, resto = 0, mosso = false, lungo = 0, premuto = 0, ultimo = 0, giri = 0, tenuto = false
const R = $('rotella')
const gira = (n) => { for (let i = 0; i < Math.abs(n); i++) o.tasto(0, Math.sign(n)); giri += n * 12; R.style.setProperty('--g', `${((giri % 12) + 12) % 12}px`); navigator.vibrate?.(4) }
const clic = () => { const t = performance.now(); if (t - ultimo < 320) { ultimo = 0; o.tasto(2, 0) } else { ultimo = t; o.tasto(1, 0) } navigator.vibrate?.(12) }
const casa = () => { o.tasto(3, 0); tenuto = true; setTimeout(() => { o.tasto(4, 0); tenuto = false }, 900) }
R.addEventListener('pointerdown', (e) => { R.setPointerCapture(e.pointerId); y0 = e.clientY; resto = 0; mosso = false; premuto = performance.now(); lungo = setTimeout(() => { if (!mosso) { tenuto = true; o.tasto(3, 0) } }, 280) })
R.addEventListener('pointermove', (e) => { if (y0 === null) return; resto += e.clientY - y0; y0 = e.clientY; if (Math.abs(resto) > 7 && !tenuto) { mosso = true; clearTimeout(lungo) } if (mosso) { const n = Math.trunc(resto / 22); if (n) { resto -= n * 22; gira(n) } } })
const su = () => { if (y0 === null) return; y0 = null; clearTimeout(lungo); if (tenuto) { tenuto = false; o.tasto(4, 0) } else if (!mosso) clic() }
R.addEventListener('pointerup', su); R.addEventListener('pointercancel', su)
R.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); if (!e.repeat) clic() } })
let ruota = 0
addEventListener('wheel', (e) => { if (!o) return; e.preventDefault(); ruota += e.deltaY; const n = Math.trunc(ruota / 60); if (n) { ruota = 0; gira(Math.sign(n)) } }, { passive: false })
addEventListener('keydown', (e) => { if (!o || e.target === $('testo') || e.target === R && /Enter| /.test(e.key)) return; const n = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key]; if (n) { e.preventDefault(); gira(n) } else if (e.key === 'Enter' && e.target === document.body) clic(); else if (e.key === 'Escape') casa() })
$('claude').onclick = () => { o.tasto(2, 0); $('testo').focus({ preventScroll: true }) }
$('casa').onclick = casa
const MESSAGGI = [['WhatsApp', 'Filippo', 'Ci vediamo alle otto davanti al cinema?'], ['Messaggi', 'Mamma', 'Hai mangiato? Chiamami quando puoi'], ['WhatsApp', 'Marco', 'Porta il gelato, il resto lo faccio io']]
let quale = 0; $('avviso').onclick = () => avvisa(...MESSAGGI[quale++ % 3])
const BRANO = 'Buonasera a tutti. Oggi vi racconto come è nato questo progetto, e perché è durato tre anni.\nTutto comincia da una domanda semplice: si può leggere un discorso senza abbassare mai gli occhi? La risposta è sì, se le parole stanno dove guardi.\nGira la rotella per andare avanti e indietro, toccala per fermarti.'
$('leggi').onclick = () => { const a = byte.encode('Discorso'), b = byte.encode(BRANO), m = new Uint8Array(o.memory.buffer, o.parole(), 4096); m.set(a); m.set(b, a.length); o.leggio(a.length, b.length, 140, 22) }
let cifre = 0; $('cifre').onclick = () => { cifre = (cifre + 1) % 3; o.cifre(cifre); $('cifre').textContent = `Numeri: ${['alti', 'pieni', 'tondi'][cifre]}` }
$('domanda').onsubmit = (e) => { e.preventDefault(); invia() }

// --- la strada fuori fuoco dietro le lenti ---
function strada() {
  const c = $('strada'), w = c.width = innerWidth, h = c.height = innerHeight, g = c.getContext('2d'), s = (n) => { const x = Math.sin(n * 91.7) * 4375.5; return x - Math.floor(x) }
  const cielo = g.createLinearGradient(0, 0, 0, h); [[0, '#141b38'], [.34, '#3b3760'], [.52, '#a4586a'], [.6, '#e58f5c'], [.62, '#2a2632'], [1, '#0a0b10']].forEach(([a, b]) => cielo.addColorStop(a, b)); g.fillStyle = cielo; g.fillRect(0, 0, w, h)
  g.filter = `blur(${Math.max(5, w / 130)}px)`
  for (const lato of [0, 1]) for (let i = 0; i < 6; i++) { const p = i / 6, x = lato ? w - w * .46 * p : w * .46 * p - w * .14, a = h * (.62 - .56 * (1 - p) ** 1.3 - .06 * s(i + lato * 9)); g.fillStyle = ['#1b1a2b', '#25213a', '#2f2947', '#3d3355', '#543f62', '#6f4c68'][i]; g.fillRect(x, a, w * .16, h * .64 - a); for (let k = 0; k < 14; k++) if (s(k * 3 + i * 17 + lato * 40) > .45) { g.fillStyle = `hsla(${34 + 14 * s(k)},90%,66%,${.5 + .4 * s(k + 5)})`; g.fillRect(x + w * .16 * (.12 + .76 * s(k + i)), a + (h * .6 - a) * s(k * 7 + i), w * .012, h * .016) } }
  g.globalCompositeOperation = 'screen'
  for (let i = 0; i < 46; i++) { const p = s(i), x = w * (.5 + (s(i + 50) - .5) * (.25 + p * 1.2)), y = h * (.6 + p * .3 * s(i + 9)), r = Math.max(5, w * (.006 + .026 * p)); g.fillStyle = `hsla(${[36, 20, 4, 350, 190][i % 5]},95%,62%,${.18 + .3 * s(i + 3)})`; g.beginPath(); g.arc(x, y, r, 0, 7); g.fill() }
}
addEventListener('resize', strada); strada()

async function avvia() {
  const dati = await fetch('occhiali.wasm').then((r) => { if (!r.ok) throw r.status; return r.arrayBuffer() })
  o = (await WebAssembly.instantiate(dati, {})).instance.exports
  orologio(); giornata(); setInterval(orologio, 1000); setInterval(avanza, 900); setInterval(() => { const n = timer.length; timer = timer.filter((t) => t.fine > secondi()); if (n !== timer.length) mandaTimer() }, 1500)
  prima = performance.now(); requestAnimationFrame(fotogramma); window.occhiali = { gira, clic, casa, manda, o }
  const usa = (n) => window.claude?.use?.(n).catch(() => null) ?? null
  chiedi = await usa('sample'); cerca = !!(await chiedi?.limits?.().catch(() => null))?.webSearch
  detta = await usa('dictation'); if (!detta) return
  let vivo = false; const V = $('voce'); V.hidden = false
  detta.onPartial(({ text }) => { $('testo').value = text }); detta.onFinal(({ text }) => { $('testo').value = text; detta.stop(); invia() }); detta.onState(({ state }) => { vivo = state === 'listening'; V.classList.toggle('vivo', vivo) })
  V.onclick = () => { if (vivo) return detta.stop(); detta.start().catch(() => {}); if (!ascolta) o.tasto(2, 0) }
}
avvia().catch((e) => { $('aiuto').textContent = `Gli occhiali non si sono accesi (${e}). Ricarica la pagina.` })
}
