'use strict';
{
const $ = s => document.querySelector(s), W = 540, H = 220, G = '98,255,166', PI = Math.PI;
const fermo = matchMedia('(prefers-reduced-motion:reduce)').matches;
const lim = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)), mix = (a, b, t) => a + (b - a) * t;

/* La molla di Apple, la stessa del firmware: durata e rimbalzo, risolta esatta. */
class Molla {
  constructor(x, durata = .4, rimbalzo = 0) { Object.assign(this, { x, v: 0, a: x, w: 2 * PI / durata, z: 1 - rimbalzo }); }
  passo(t) {
    const { w, z } = this, d = this.x - this.a, v = this.v;
    if (z >= 1) { const b = v + w * d, e = Math.exp(-w * t); this.x = this.a + e * (d + b * t); this.v = e * (b - w * (d + b * t)); }
    else { const q = w * Math.sqrt(1 - z * z), e = Math.exp(-z * w * t), b = (v + z * w * d) / q, s = Math.sin(q * t), k = Math.cos(q * t); this.x = this.a + e * (d * k + b * s); this.v = e * (q * (b * k - d * s) - z * w * (d * k + b * s)); }
    return this.x;
  }
  salta(x) { this.x = this.a = x; this.v = 0; }
}

/* ---------- penna ---------- */
let c, num = 'Pieni';
const FN = { Pieni: ['Inter', 600], Tondi: ['Nunito', 700], Alti: ['"Sofia Sans Extra Condensed"', 700] };
const ink = a => `rgba(${G},${a})`;
const car = (px, w = 500, f = 'Inter') => { c.font = `${w} ${px}px ${f},sans-serif`; c.letterSpacing = (f === 'Inter' ? -.022 : 0) * px + 'px'; };
function T(s, x, y, px, { w = 500, a = 1, al = 'left', f = 'Inter', max = 0 } = {}) {
  car(px, w, f); c.textAlign = al; c.textBaseline = 'alphabetic'; c.fillStyle = ink(a);
  if (max) { while (px > 16 && c.measureText(s).width > max) car(--px, w, f); while (s.length > 2 && c.measureText(s).width > max) s = s.replace(/.?…?$/, '') + '…'; }
  c.fillText(s, x, y); return c.measureText(s).width;
}
/* Numeri alti h dalla base alla cima, mai più larghi di max. */
function N(s, x, y, h, max, { al = 'left', a = 1, mezzo = 0 } = {}) {
  const [f, w] = FN[num]; car(100, w, f); c.letterSpacing = (num === 'Pieni' ? -4 : num === 'Tondi' ? -3 : 0) + 'px';
  const m = c.measureText(s), alto = c.measureText('8').actualBoundingBoxAscent, k = Math.min(h / alto, max / m.width); if (mezzo) y = y + alto * k / 2; N.su = y - alto * k; N.giu = y;
  c.save(); c.translate(x, y); c.scale(k, k); c.textAlign = al; c.textBaseline = 'alphabetic'; c.fillStyle = ink(a); c.fillText(s, 0, 0); c.restore(); return m.width * k;
}
const righe = (s, max, px, w, f) => { car(px, w, f); const l = []; let r = ''; for (const p of s.split(' ')) { const n = r ? r + ' ' + p : p; if (r && c.measureText(n).width > max) { l.push(r); r = p; } else r = n; } l.push(r); return l; };
/* Testo grande che si adatta: il carattere più grande con cui sta in n righe. */
function B(s, x, y, max, alto, da, n, { w = 600, f = 'Inter', a = 1, i = 1.14 } = {}) { let px = da, l; do l = righe(s, max, px, w, f); while ((l.length > n || l.length * px * i > alto) && --px > 18); l.forEach((r, k) => T(r, x, y + px * .8 + k * px * i, px, { w, f, a })); return y + l.length * px * i; }
const R = (x, y, w, h, r) => { c.beginPath(); c.roundRect(x, y, w, h, Math.min(r, w / 2, h / 2)); };
const O = (x, y, r, da = 0, a = 2 * PI) => { c.beginPath(); c.arc(x, y, r, da, a); };
const I = {
  casa: 'M4 11.200 12 4.500l8 6.700V19a1.500 1.500 0 0 1-1.500 1.500h-13A1.500 1.500 0 0 1 4 19ZM9.700 20.500v-5.500h4.600v5.500',
  ia: 'M3.500 10.500v3M7.750 7v10M12 3.500v17M16.250 7.500v9M20.500 10.500v3', strada: 'm20.500 3.500-7 17-2.700-7.300-7.300-2.700 17-7Z',
  testi: 'M4 6h16M4 12h16M4 18h9', traduci: 'M3.500 6h10M8.500 3.800V6M11.500 6c-.8 3.800-3.600 6.800-7.500 8.300M5.500 9c1.200 2.500 3.500 4.300 6 5.200M12.500 20.500l4-9.500 4 9.500M13.900 17.300h5.200',
  avviso: 'M20.500 11.500c0 4-3.800 7-8.500 7-1.200 0-2.300-.2-3.300-.5L4 19.500l1.200-3.600a6.500 6.500 0 0 1-1.700-4.400c0-4 3.800-7 8.500-7s8.500 3 8.500 7Z',
  dx: 'M5 20.500V14a5 5 0 0 1 5-5h9.500M14 3.500 19.500 9 14 14.500', nube: 'M7 18.500a4 4 0 0 1-.4-8A5.500 5.500 0 0 1 17.300 9.700a4.400 4.400 0 0 1-.6 8.800Z', giorno: 'M5.500 5.500h13A1.500 1.500 0 0 1 20 7v11.500a1.500 1.500 0 0 1-1.500 1.500h-13A1.500 1.500 0 0 1 4 18.500V7a1.500 1.500 0 0 1 1.500-1.500ZM4 10h16M8.300 3.500v3.500M15.700 3.500v3.500'
};
for (const k in I) I[k] = new Path2D(I[k]);
function ico(n, x, y, l, { a = 1, s = 2.6, nero = false } = {}) { c.save(); c.translate(x - l / 2, y - l / 2); c.scale(l / 24, l / 24); c.lineWidth = s * 24 / l; c.lineCap = c.lineJoin = 'round'; c.strokeStyle = nero ? `rgba(0,0,0,${a})` : ink(a); c.stroke(I[n]); c.restore(); }
const buco = f => { c.save(); c.globalCompositeOperation = 'destination-out'; f(); c.restore(); };

/* La scelta è una forma sola che scivola: quello che le passa sotto diventa nero. */
const dentro = (forma, f) => { c.save(); forma(); c.clip(); buco(f); c.restore(); };
const scelta = s => Q[Math.round(lim(s, 0, Q.length - 1))];

/* ---------- cosa c'è da dire ---------- */
const due = n => String(n).padStart(2, '0'), ore = (m = 0) => { const d = new Date(Date.now() + m * 6e4); return d.getHours() + ':' + due(d.getMinutes()); };
const oggi = l => new Date().toLocaleDateString('it-IT', l ? { weekday: 'long', day: 'numeric', month: 'long' } : { weekday: 'short', day: 'numeric' });
const libro = 'Quel ramo del lago di Como, che volge a mezzogiorno, tra due catene non interrotte di monti, tutto a seni e a golfi, a seconda dello sporgere e del rientrare di quelli, vien, quasi a un tratto, a ristringersi, e a prender corso e figura di fiume'.split(' ');
const domanda = 'Che impegni ho stasera?', risposta = 'Alle 19 hai la cena da Marco: parti entro le 18:35.';
const Q = ['casa', 'ia', 'strada', 'testi', 'traduci', 'avviso'];
const nomi = { casa: 'Casa', menu: 'Menu', ia: 'IA', strada: 'Strada', testi: 'Testi', traduci: 'Traduci', avviso: 'Messaggi' };

/* Il testo scorre da solo: la riga che si legge resta ferma nello stesso punto. */
function leggio(m, x, y, max, px, vedi, { w = 550, f = 'Inter', i = 1.26 } = {}) {
  const chiave = px + f + max; if (m.chiave !== chiave) { m.chiave = chiave; m.l = righe(libro.join(' '), max, px, w, f); m.su ||= new Molla(0, .5); }
  const qui = Math.floor(m.t * 2.3) % libro.length; let n = 0, r = 0; for (; r < m.l.length; r++) { const k = m.l[r].split(' ').length; if (n + k > qui) break; n += k; }
  if (m.fermo) m.su.salta(r); else if (r < m.su.a) m.su.salta(r); else m.su.a = r;
  const h = px * i, alto = h * vedi; c.save(); c.beginPath(); c.rect(x - 6, y, max + 12, alto); c.clip();
  m.l.forEach((riga, k) => { const yy = y + (k - m.su.x + Math.floor((vedi - 1) / 2)) * h; if (yy < y - h || yy > y + alto || (vedi === 2 && k < m.su.x - .97)) return; const via = lim(1 - Math.abs(k - m.su.x) / (vedi / 2 + .6)); let xx = x, j = n; riga.split(' ').forEach((p, q) => { const ora = k === r && n + q === qui, letto = k < r || (k === r && n + q < qui); xx += T(p + ' ', xx, yy + px, px, { w, f, a: (ora ? 1 : letto ? .38 : .72) * (k === r ? 1 : .35 + via * .65) }); }); });
  c.restore(); return qui / libro.length;
}

/* ---------- 1. Quadrante: il bordo misura sempre una cosa ---------- */
const BORDO = (() => { const x = 9, y = 9, w = 522, h = 202, r = 58, lati = [[w / 2 - r, 't'], [PI * r / 2, 'a', x + w - r, y + r, -PI / 2], [h - 2 * r, 'r'], [PI * r / 2, 'a', x + w - r, y + h - r, 0], [w - 2 * r, 'b'], [PI * r / 2, 'a', x + r, y + h - r, PI / 2], [h - 2 * r, 'l'], [PI * r / 2, 'a', x + r, y + r, PI], [w / 2 - r, 't2']];
  const tot = lati.reduce((s, l) => s + l[0], 0); return Array.from({ length: 120 }, (_, i) => { let s = i / 120 * tot; for (const l of lati) { if (s > l[0]) { s -= l[0]; continue; } const k = l[1]; if (k === 't') return [x + w / 2 + s, y, 0, 1]; if (k === 't2') return [x + r + s, y, 0, 1]; if (k === 'r') return [x + w, y + r + s, -1, 0]; if (k === 'b') return [x + w - r - s, y + h, 0, -1]; if (k === 'l') return [x, y + h - r - s, 1, 0]; const an = l[4] + s / r; return [l[2] + Math.cos(an) * r, l[3] + Math.sin(an) * r, -Math.cos(an), -Math.sin(an)]; } return [x + w / 2, y, 0, 1]; }); })();
function bordo(f) { c.lineCap = 'round'; BORDO.forEach(([x, y, dx, dy], i) => { const [a, l] = f(i / 120, i), n = (i % 10 ? 9 : 15) * l; c.lineWidth = i % 10 ? 2 : 3.2; c.strokeStyle = ink(a); c.beginPath(); c.moveTo(x, y); c.lineTo(x + dx * n, y + dy * n); c.stroke(); }); }
const pieno = k => t => [t < k ? 1 : .26, 1];
function tondo(x, y, r, k, f) { c.lineCap = 'round'; c.lineWidth = 5; c.strokeStyle = ink(.24); O(x, y, r, PI * .75, PI * 2.25); c.stroke(); c.strokeStyle = ink(1); O(x, y, r, PI * .75, PI * (.75 + 1.5 * k)); c.stroke(); f(); }
const Quadrante = {
  nome: 'Quadrante', dice: 'Come il quadrante notturno dell’Apple Watch Ultra: strumenti precisi, tacche tutto intorno, ogni cosa al suo posto.', numeri: 'Pieni',
  perche: [['Il bordo misura', 'Le tacche sono la nostra firma anche nell’app. Qui dicono sempre quanto manca: secondi, strada, pagina, voce.'], ['Tre punti fissi', 'Il dato grande a sinistra, il resto a destra. L’occhio impara dove guardare e non cerca più.'], ['Solo linee', 'Sulla lente il nero è trasparente: linee sottili lasciano vedere la strada dietro.']],
  fondo(S) {
    const s = new Date(), sec = (s.getSeconds() + s.getMilliseconds() / 1000) / 60, k = { casa: sec, strada: .62, testi: S.pag || .18, traduci: 0, avviso: 1 - lim(S.tq / 8) };
    if (S.sc === 'menu') bordo(t => { const d = Math.abs(((t - S.sel.x / Q.length + 1.5) % 1) - .5); return [d < .075 ? 1 : .24, d < .075 ? 1.35 : 1]; });
    else if (S.sc === 'ia' || S.sc === 'traduci') bordo((t, i) => { const v = Math.abs(Math.sin(i * 1.7 + S.t * 7) * Math.sin(i * .37 - S.t * 4)) * (S.sc === 'ia' ? Math.exp(-S.tq * .9) : .7); return [.26 + v * .74, .7 + v * 1.5]; });
    else bordo(pieno(k[S.sc]));
  },
  casa() { T(oggi(1), 58, 66, 21, { a: .66, max: 300 }); N(ore(), 56, 142, 64, 290); T('Dentista tra 49 min', 58, 176, 22, { w: 550, max: 300 }); tondo(432, 72, 31, .35, () => T('7°', 435, 81, 26, { w: 600, al: 'center' })); tondo(432, 150, 31, .82, () => T('82', 432, 159, 26, { w: 600, al: 'center' })); },
  menu(S) { const s = S.sel.x, posti = Q.map((n, i) => [n, 270 + (i - s) * 98]).filter(([, x]) => x > 60 && x < 480); posti.forEach(([n, x]) => ico(n, x, 92, 36, { a: .62 * lim((210 - Math.abs(x - 270)) / 60) })); c.fillStyle = ink(1); O(270, 92, 40); c.fill(); dentro(() => O(270, 92, 40), () => posti.forEach(([n, x]) => ico(n, x, 92, 40, { nero: true, s: 3 }))); T(nomi[scelta(s)], 270, 174, 28, { w: 600, al: 'center' }); },
  ia() { T(domanda, 56, 68, 21, { a: .62 }); B(risposta, 56, 88, 428, 100, 36, 2); },
  strada(S) { ico('dx', 100, 110, 88, { s: 7 }); const w = N('450', 164, 116, 52, 140); T('m', 171 + w, 116, 30, { a: .66 }); T('via Carducci', 164, 158, 28, { w: 600, max: 200 }); const g = Math.sin(S.t * .5) * .35; c.save(); c.translate(432, 104); c.rotate(g); for (let i = 0; i < 40; i++) { c.save(); c.rotate(i * PI / 20); c.lineWidth = i % 10 ? 2 : 3.4; c.strokeStyle = ink(i % 10 ? .4 : 1); c.beginPath(); c.moveTo(0, -46); c.lineTo(0, i % 10 ? -40 : -36); c.stroke(); c.restore(); } c.restore(); ico('strada', 432, 104, 34, { s: 3 }); T(ore(9), 432, 184, 21, { al: 'center', w: 600 }); },
  testi(S) { S.pag = leggio(S.m[0], 56, 48, 428, 32, 3); },
  traduci() { T('Where is the platform?', 56, 86, 22, { a: .62 }); B('Dov’è il binario?', 56, 108, 428, 80, 48, 1); },
  avviso() { c.strokeStyle = ink(1); c.lineWidth = 2.6; O(98, 110, 40); c.stroke(); ico('avviso', 98, 110, 42, { s: 3 }); T('Mamma', 164, 92, 24, { a: .66 }); B('Passi a cena stasera?', 164, 104, 316, 76, 32, 2); }
};

/* ---------- 2. StandBy: una cosa sola, enorme ---------- */
const E = '"Sofia Sans Extra Condensed"';
const StandBy = {
  nome: 'StandBy', dice: 'Come l’iPhone in carica sul comodino: una cosa sola per volta, così grande che si legge senza guardarla davvero.', numeri: 'Alti',
  perche: [['Un’occhiata basta', 'I numeri occupano tutta l’altezza. Camminando si leggono in un attimo.'], ['Lettere alte e strette', 'La lente è larga e bassa: un carattere stretto riempie l’altezza senza uscire dai lati.'], ['Si gira come un rullo', 'Le voci salgono e scendono nello stesso verso della corona, quindi il dito sa già cosa succede.']],
  verso: 'y',
  casa() { const w = N(ore(), 14, 110, 176, 380, { mezzo: 1 }), s = N.su, g = N.giu, x = Math.max(w + 40, 300); T(oggi(), x, s + 21, 28, { w: 600, max: 526 - x }); ico('nube', x + 14, s + 50, 30); T('7°', x + 38, s + 60, 28, { w: 600 }); T('Dentista', x, g - 32, 24, { a: .66, max: 526 - x }); T(ore(49), x, g, 28, { w: 600, max: 526 - x }); },
  menu(S) { const s = S.sel.x; Q.forEach((n, i) => { const d = i - s, l = Math.abs(d); if (l > 1.7) return; const k = lim(1 - l), y = 110 + d * 86, a = (.34 + .66 * k) * lim(1.7 - l, 0, .7) / .7, px = mix(46, 122, k); ico(n, 66, y, mix(32, 80, k), { a, s: mix(2.6, 6.5, k) }); T(nomi[n], 134, y + px * .35, px, { w: 700, f: E, a }); }); },
  ia() { T(domanda, 20, 52, 24, { a: .62 }); B(risposta, 18, 70, 504, 140, 78, 2, { f: E, w: 650, i: 1 }); },
  strada() { ico('dx', 84, 92, 138, { s: 12 }); const w = N('450', 178, 142, 126, 220); T('m', 186 + w, 146, 44, { w: 600, a: .66 }); T('via Carducci', 178, 200, 40, { w: 650, f: E, max: 260 }); T(ore(9), 524, 200, 28, { al: 'right', w: 600, a: .66 }); },
  testi(S) { S.pag = leggio(S.m[1], 20, 16, 500, 72, 2, { f: E, w: 650, i: 1.16 }); c.fillStyle = ink(.25); R(20, 208, 500, 4, 2); c.fill(); c.fillStyle = ink(1); R(20, 208, Math.max(4, 500 * S.pag), 4, 2); c.fill(); },
  traduci() { B('Dov’è il binario?', 18, 18, 504, 130, 118, 1, { f: E, w: 700, i: 1 }); T('Where is the platform?', 20, 196, 28, { a: .6 }); },
  avviso() { ico('avviso', 52, 50, 56, { s: 4.500 }); T('Mamma', 96, 68, 56, { f: E, w: 600, a: .7 }); B('Passi a cena stasera?', 18, 92, 504, 118, 98, 1, { f: E, w: 700, i: 1 }); }
};

/* ---------- 3. Isola: una sola forma che cambia ---------- */
const FORME = { casa: [330, 58], menu: [516, 84], ia: [516, 148], strada: [516, 106], testi: [516, 158], traduci: [516, 122], avviso: [470, 96] };
const Isola = {
  nome: 'Isola', dice: 'Come la Dynamic Island: una sola forma in basso che si allarga quando serve e torna piccola. Il resto della vista è libero.', numeri: 'Pieni',
  perche: [['Prima la strada, poi lo schermo', 'A riposo occupa meno di un sesto della lente. Si può tenere accesa mentre si cammina.'], ['Una forma sola', 'Niente appare o sparisce di colpo: la stessa pastiglia diventa menu, svolta o messaggio, e si capisce da dove arriva.'], ['Sta in basso', 'In basso non copre le facce né i semafori, e l’occhio la trova sempre lì.']],
  forma: true,
  fondo(S) { const [w, h] = [S.fw.x, S.fh.x], x = 270 - w / 2, y = 212 - h; S.scatola = [x, y, w, h]; c.fillStyle = ink(.12); R(x, y, w, h, 42); c.fill(); c.lineWidth = 2; c.strokeStyle = ink(.6); R(x + 1, y + 1, w - 2, h - 2, 41); c.stroke(); },
  casa() { const w = N(ore(), 134, 196, 25, 100); c.fillStyle = ink(.4); R(134 + w + 18, 168, 2, 30, 1); c.fill(); T('Dentista tra 49 min', 134 + w + 36, 192, 21, { max: 392 - 134 - w - 18 }); },
  menu(S) {
    const s = lim(S.sel.x, 0, Q.length - 1), da = Math.floor(s), f = s - da, largo = n => (car(24, 600), 74 + c.measureText(nomi[n]).width); let x = 34; const posti = Q.map((n, i) => { const k = lim(1 - Math.abs(i - s)), w = mix(58, largo(n), k), p = { n, x, w, k }; x += w + 8; return p; });
    const px = f ? mix(posti[da].x, posti[da + 1].x, f) : posti[da].x, pw = f ? mix(largo(Q[da]), largo(Q[da + 1]), f) : largo(Q[da]), forma = () => R(px, 142, pw, 56, 28);
    posti.forEach(p => ico(p.n, p.x + 29, 170, 32, { a: .75 })); c.fillStyle = ink(1); forma(); c.fill();
    dentro(forma, () => posti.forEach(p => { ico(p.n, p.x + 29, 170, 32, { nero: true, s: 3 }); if (p.k > .5) { c.save(); c.beginPath(); c.rect(p.x + 50, 142, p.w - 50, 56); c.clip(); T(nomi[p.n], p.x + 54, 179, 24, { w: 600, a: p.k * 2 - 1 }); c.restore(); } }));
  },
  ia(S) { for (let i = 0; i < 7; i++) { const v = 5 + 13 * Math.abs(Math.sin(S.t * 6 + i * 1.3)) * (.25 + Math.exp(-S.tq)); c.lineWidth = 3; c.lineCap = 'round'; c.strokeStyle = ink(1); c.beginPath(); c.moveTo(42 + i * 8, 97 - v / 2); c.lineTo(42 + i * 8, 97 + v / 2); c.stroke(); } T(domanda, 108, 104, 21, { a: .66 }); B(risposta, 38, 122, 464, 80, 32, 2); },
  strada() { ico('dx', 76, 159, 66, { s: 6 }); const w = N('450', 126, 164, 34, 100); T('m', 132 + w, 164, 26, { a: .66 }); T('via Carducci', 126, 193, 23, { max: 230 }); T(ore(9), 502, 160, 26, { al: 'right', w: 600 }); T('9 min', 502, 190, 21, { al: 'right', a: .66 }); },
  testi(S) { S.pag = leggio(S.m[2], 40, 66, 460, 30, 3, { i: 1.24 }); c.fillStyle = ink(.25); R(40, 194, 460, 4, 2); c.fill(); c.fillStyle = ink(1); R(40, 194, Math.max(4, 460 * S.pag), 4, 2); c.fill(); },
  traduci() { T('Where is the platform?', 42, 127, 22, { a: .62 }); B('Dov’è il binario?', 42, 140, 456, 60, 46, 1); },
  avviso() { c.fillStyle = ink(1); O(84, 164, 29); c.fill(); buco(() => ico('avviso', 84, 164, 34, { nero: true, s: 3 })); T('Mamma', 130, 154, 21, { a: .66 }); T('Passi a cena stasera?', 130, 185, 27, { w: 600, max: 350 }); }
};

/* ---------- 4. Pila: schede che si impilano ---------- */
const scheda = (x, y, w, h, r = 34, a = .15) => { c.fillStyle = ink(a); R(x, y, w, h, r); c.fill(); };
const Pila = {
  nome: 'Pila', dice: 'Come la pila di widget dell’Apple Watch: schede morbide una sull’altra, la più importante davanti e la prossima che spunta.', numeri: 'Tondi',
  perche: [['Prima quello che serve ora', 'La scheda davanti cambia da sola con l’ora e il posto. Quella sotto dice già cosa viene dopo.'], ['Superfici, non righe', 'Un velo di verde tiene insieme le cose della stessa scheda, senza cornici né linee.'], ['L’app nasce dalla sua icona', 'Il riquadro toccato si allarga fino a diventare la pagina, come sulla Home dell’iPhone.']],
  zoom: true,
  casa() { scheda(48, 146, 444, 90, 30, .09); ico('giorno', 88, 184, 34, { a: .8 }); T('Dentista', 118, 193, 25, { w: 600, a: .85 }); T('tra 49 min', 464, 193, 23, { al: 'right', a: .7 }); scheda(22, 8, 496, 126); N(ore(), 46, 101, 62, 270); T(oggi(), 492, 62, 24, { al: 'right', w: 600 }); T('7°', 492, 100, 24, { al: 'right', w: 600 }); ico('nube', 442, 91, 30); },
  menu(S) { const s = S.sel.x, forma = () => R(207, 21, 126, 126, 36), posti = Q.map((n, i) => { const d = i - s; return [n, 270 + d * 124 + Math.sign(d) * 10 * lim(Math.abs(d)), lim(1 - Math.abs(d))]; }).filter(p => p[1] > -60 && p[1] < 600); posti.forEach(([n, x]) => { scheda(x - 48, 36, 96, 96, 28); ico(n, x, 84, 46, { s: 3.2 }); }); buco(() => { c.fillStyle = '#000'; forma(); c.fill(); }); c.fillStyle = ink(1); forma(); c.fill(); dentro(forma, () => posti.forEach(([n, x, k]) => ico(n, x, 84, mix(46, 60, k), { nero: true, s: mix(3.2, 4.5, k) }))); T(nomi[scelta(s)], 270, 192, 29, { w: 600, al: 'center' }); },
  ia() { T(domanda, 46, 66, 23, { a: .66 }); B(risposta, 46, 88, 448, 110, 42, 2); },
  strada() { scheda(30, 26, 168, 168, 32, .2); ico('dx', 114, 110, 116, { s: 11 }); const w = N('450', 224, 96, 54, 160); T('m', 232 + w, 96, 32, { a: .7, w: 600 }); T('via Carducci', 224, 136, 30, { w: 600, max: 270 }); T('Arrivi alle ' + ore(9), 224, 176, 23, { a: .7, max: 270 }); },
  testi(S) { S.pag = leggio(S.m[3], 46, 30, 448, 35, 3, { w: 600, i: 1.3 }); c.fillStyle = ink(.25); R(46, 184, 448, 6, 3); c.fill(); c.fillStyle = ink(1); R(46, 184, Math.max(6, 448 * S.pag), 6, 3); c.fill(); },
  traduci() { T('Where is the platform?', 46, 80, 24, { a: .66 }); B('Dov’è il binario?', 46, 104, 448, 90, 54, 1); },
  avviso() { c.fillStyle = ink(1); O(92, 76, 38); c.fill(); buco(() => ico('avviso', 92, 76, 46, { nero: true, s: 4 })); T('Mamma', 150, 88, 34, { w: 600 }); T('ora', 494, 86, 22, { al: 'right', a: .66 }); B('Passi a cena stasera?', 46, 130, 448, 60, 40, 1); }
};
const STILI = [Quadrante, StandBy, Isola, Pila];

/* ---------- un paio di occhiali ---------- */
function occhiali(tela, stile, sc) {
  const S = { sc, pr: null, t: 0, tq: 0, sel: new Molla(0, .35, .15), p: new Molla(1, .42), fw: new Molla(FORME[sc][0], .45, .2), fh: new Molla(FORME[sc][1], .45, .12), m: [{}, {}, {}, {}], vivi: 1 };
  S.m.forEach(m => m.t = 6); const x = tela.getContext('2d');
  S.vai = n => { if (n === S.sc) return; S.pr = S.sc; S.sc = n; S.tq = 0; S.p.salta(0); S.p.a = 1; [S.fw.a, S.fh.a] = FORME[n]; };
  S.misura = () => { const w = Math.round(tela.clientWidth * Math.min(3, devicePixelRatio || 1)); if (w && tela.width !== w) { tela.width = w; tela.height = Math.round(w * tela.clientHeight / tela.clientWidth); } };
  S.disegna = (dt, bordi = 0) => {
    S.misura(); if (!tela.width) return; c = x; num = scelto || stile.v.numeri; S.t += dt; S.tq += dt; S.m.forEach(m => { if (S.sc === 'testi') m.t += dt; m.su?.passo(dt); }); for (const m of [S.sel, S.p, S.fw, S.fh]) m.passo(dt);
    const k = tela.width / (W + bordi * 2), v = stile.v, p = S.p.x; c.setTransform(1, 0, 0, 1, 0, 0); c.clearRect(0, 0, tela.width, tela.height); c.setTransform(k, 0, 0, k, bordi * k, bordi * k);
    v.fondo?.(S);
    const strato = (n, a, scala, dy) => { if (a <= .004) return; c.save(); if (v.forma) { R(...S.scatola, 42); c.clip(); } else if (zona && n !== 'casa' && n !== 'menu') { R(...zona); c.clip(); } c.globalAlpha = a; c.translate(270, 110 + dy); c.scale(scala, scala); c.translate(-270, -110); v[n](S); c.restore(); };
    const nuovo = lim((p - .26) * 1.7), vecchio = lim(1 - p * 3.8); let zona = null;
    if (v.zoom) { const piena = n => n !== 'casa' && n !== 'menu', apre = piena(S.sc), chiude = S.pr && piena(S.pr); if (apre || (chiude && p < .995)) { const q = apre ? (S.pr && piena(S.pr) ? 1 : p) : 1 - p; zona = [mix(207, 16, q), mix(21, 8, q), mix(126, 508, q), mix(126, 204, q), mix(36, 40, q)]; c.save(); c.globalAlpha = lim(q * 4); scheda(...zona, mix(.6, .15, lim(q * 1.4))); c.restore(); } }
    if (S.pr && p < .995) strato(S.pr, vecchio, v.verso ? 1 : 1 + p * .05, v.verso ? -p * 90 : 0);
    strato(S.sc, S.pr ? nuovo : 1, v.verso || v.forma ? 1 : .94 + .06 * p, v.verso ? (1 - p) * 90 : v.forma ? (1 - p) * 10 : 0);
  };
  return S;
}

/* ---------- la pagina ---------- */
const memo = { leggi() { try { return JSON.parse(localStorage.lenti || '{}'); } catch { return {}; } }, scrivi() { try { localStorage.lenti = JSON.stringify({ stile: STILI.indexOf(uso.v), scelto, luce }); } catch { } } };
const prima = memo.leggi(), uso = { v: STILI[prima.stile] || Quadrante }; let scelto = FN[prima.scelto] ? prima.scelto : null, luce = [.6, .85, 1].includes(prima.luce) ? prima.luce : 1;
const L = occhiali($('#lente'), uso, 'casa'); let guida = !fermo, prossima = 2.6, tappa = 0, piccole = [];
const segna = (id, voci, vale, fai) => { const e = $(id), b = e.querySelector('b'); e.replaceChildren(...(b ? [b] : []), ...voci.map(([n, v]) => { const t = document.createElement('button'); t.textContent = n; t.setAttribute('aria-pressed', vale(v)); t.onclick = () => { fai(v); mostra(); }; return t; })); };
const motivi = { casa: 'La prima cosa: che ora è e cosa viene dopo. È quello per cui si guarda un orologio.', menu: 'Si gira e si preme. Il nome compare solo per la voce scelta, le altre bastano come segno.', ia: 'La domanda piccola conferma che ha capito. La risposta è grande perché è quella che serve.', strada: 'Prima la svolta, poi quanto manca, poi il nome della via: l’ordine in cui servono camminando.', testi: 'Si accende la parola da dire e la riga resta ferma nello stesso punto, così l’occhio non rincorre.', traduci: 'La traduzione è grande. L’originale resta piccolo per controllare un nome o un numero.', avviso: 'Chi scrive e cosa dice, poi sparisce da solo. Niente da chiudere.' };
function mostra() {
  const v = uso.v; segna('#stili', STILI.map(s => [s.nome, s]), s => s === v, s => { uso.v = s; if (L.sc === 'menu') L.sel.salta(L.sel.a); });
  segna('#numeri', Object.keys(FN).map(n => [n, n]), n => n === (scelto || v.numeri), n => { scelto = n; });
  segna('#luci', [['Bassa', .6], ['Media', .85], ['Alta', 1]], n => n === luce, n => { luce = n; });
  $('#lente').style.opacity = luce; $('#nome').textContent = v.nome; $('#dice').textContent = v.dice;
  $('#perche').innerHTML = v.perche.map(([a, b]) => `<p><b>${a}</b>${b}</p>`).join('');
  piccole.forEach(p => { p.disegna(0, 16); }); memo.scrivi();
}
$('#tutte').innerHTML = ['casa', 'menu', 'ia', 'strada', 'testi', 'traduci', 'avviso'].map(n => `<button data-n="${n}"><canvas></canvas><b>${nomi[n]}</b><span>${motivi[n]}</span></button>`).join('');
piccole = [...document.querySelectorAll('#tutte button')].map(b => { const n = b.dataset.n, s = occhiali(b.firstChild, uso, n); if (n === 'menu') s.sel.salta(2); s.tq = 1.2; s.t = 3; s.m.forEach(m => m.fermo = true); b.onclick = () => { guida = false; if (n !== 'menu') L.sel.a = Math.max(0, Q.indexOf(n)); L.vai(n); scrollTo({ top: 0, behavior: fermo ? 'auto' : 'smooth' }); }; return s; });
let g = 0; const gira = d => { guida = false; g += d * 11; $('#ruota').style.setProperty('--g', (g % 11) + 'px'); if (L.sc === 'menu') L.sel.a = lim(L.sel.a + d, 0, Q.length - 1); else if (L.sc === 'casa') L.vai('menu'); else { L.sel.a = Math.max(0, Q.indexOf(L.sc)); L.vai('menu'); } };
const premi = () => { guida = false; if (L.sc === 'casa') L.vai('menu'); else if (L.sc === 'menu') L.vai(Q[L.sel.a]); else { L.sel.a = Math.max(0, Q.indexOf(L.sc)); L.vai('menu'); } };
$('#su').onclick = () => gira(-1); $('#giu').onclick = () => gira(1); $('#premi').onclick = premi; $('#torna').onclick = () => { guida = false; L.vai('casa'); };
{ const r = $('#ruota'); let y = null, mosso = 0; r.onpointerdown = e => { r.setPointerCapture(e.pointerId); y = e.clientY; mosso = 0; }; r.onpointermove = e => { if (y === null) return; const d = e.clientY - y; if (Math.abs(d) > 22) { gira(Math.sign(d)); y = e.clientY; mosso = 1; } }; r.onpointerup = () => { if (y !== null && !mosso) premi(); y = null; }; r.onkeydown = e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); premi(); } }; r.addEventListener('wheel', e => { e.preventDefault(); if (performance.now() - (r.u || 0) > 90) { r.u = performance.now(); gira(Math.sign(e.deltaY)); } }, { passive: false }); }
addEventListener('keydown', e => { if (e.target.id === 'ruota' || !e.target.closest('input')) { if (e.key === 'ArrowLeft') gira(-1); if (e.key === 'ArrowRight') gira(1); if (e.key === 'Escape') L.vai('casa'); } });
const giro = [() => L.vai('menu'), () => L.sel.a = 1, () => L.sel.a = 2, () => L.vai('strada'), () => { L.sel.a = 1; L.vai('menu'); }, () => L.vai('ia'), () => L.vai('testi'), () => L.vai('avviso'), () => { L.sel.a = 0; L.vai('casa'); }], tempi = [.9, .7, .9, 3.4, .9, 3.2, 4.5, 3, 3];
let ieri = 0; function batte(t) { const dt = Math.min(.05, (t - ieri) / 1000 || 0); ieri = t; if (guida && (prossima -= dt) <= 0) { giro[tappa](); prossima = tempi[tappa]; tappa = (tappa + 1) % giro.length; } if (fermo) L.p.salta(1); L.disegna(dt); requestAnimationFrame(batte); }
window.lenti = { L, STILI, uso, mostra, ferma() { guida = false; } };
const pronto = () => { L.m.forEach(m => m.chiave = 0); piccole.forEach(p => p.m.forEach(m => m.chiave = 0)); mostra(); };
mostra(); requestAnimationFrame(batte);
Promise.all(['600 40px Inter', '700 40px Nunito', '700 40px "Sofia Sans Extra Condensed"', '500 40px Inter'].map(f => document.fonts.load(f, 'Ora 0123'))).then(pronto, pronto);
const ro = new ResizeObserver(() => piccole.forEach(p => p.disegna(0, 16))); ro.observe($('#tutte'));
}
