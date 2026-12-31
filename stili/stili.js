// Otto stili per l'app Occhiali. Ogni stile ha un telefono (390x800) e tre schermate per la lente (540x220).
// Nella lente c'è solo luce verde: G(0) è spento e quindi trasparente, G(15) è il massimo.

const G = n => `rgb(${Math.round(70 * n / 15)},${Math.round(255 * n / 15)},${Math.round(140 * n / 15)})`;
const now = new Date();
const p2 = n => String(n).padStart(2, '0');
const HH = p2(now.getHours()), MM = p2(now.getMinutes()), ORA = `${HH}:${MM}`;
const giorno = now.toLocaleDateString('it-IT', { weekday: 'long' });
const mese = now.toLocaleDateString('it-IT', { month: 'long' });
const DATA = `${giorno} ${now.getDate()} ${mese}`;
const CARICA = 82;

const T = (x, y, s, size, fill, o = '') => `<text x="${x}" y="${y}" font-size="${size}" fill="${fill}" ${o}>${s}</text>`;
const R = (x, y, w, h, fill, o = '') => `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${fill}" ${o}/>`;
const L = (x1, y1, x2, y2, c, w = 1, o = '') => `<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="${c}" stroke-width="${w}" ${o}/>`;
const P = (d, fill, o = '') => `<path d="${d}" fill="${fill}" ${o}/>`;
const line = (d, c, w, o = '') => P(d, 'none', `stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" ${o}`);
const poly = (pts, fill, o = '') => `<polygon points="${pts.map(p => p.map(n => +n.toFixed(1)).join()).join(' ')}" fill="${fill}" ${o}/>`;
const mid = 'text-anchor="middle"', end = 'text-anchor="end"';
const f = (name, w = 400) => `font-family="'${name}', sans-serif" font-weight="${w}"`;
const ctx = document.createElement('canvas').getContext('2d');
const wide = (s, size, font, w = 400) => { ctx.font = `${w} ${size}px "${font}"`; return ctx.measureText(s).width; };
const seeded = s => () => (s = (s * 16807) % 2147483647) / 2147483647;

// Barra di stato del telefono
const status = c => T(48, 40, ORA, 16, c, f('Inter Tight', 600)) + R(140, 14, 110, 32, '#000', 'rx="16"') +
  R(318, 27, 25, 13, 'none', `rx="4" stroke="${c}" stroke-width="1.4"`) + R(320, 29, 18, 9, c, 'rx="2"') + R(344.5, 31, 2, 5, c, 'rx="1"');

// ---------- 1. Taglio ----------
const cut = (word, x, y, size, rot, dark, light) => {
  const r = seeded(word.length * 91 + size); let cx = 0, back = '', top = '';
  [...word].forEach((ch, i) => {
    const s = size * (.86 + .3 * r()), w = wide(ch, s, 'Anton') + size * .1, h = s * 1.02, dy = (r() - .5) * size * .1, a = (r() - .5) * 9;
    const box = i % 3 === 1, tr = `transform="rotate(${a.toFixed(1)} ${cx + w / 2} ${dy - h / 2})"`;
    back += R(cx - size * .07, dy - h * .98, w + size * .14, h * 1.12, dark, tr);
    top += `<g ${tr}>${box ? R(cx + 1, dy - h * .9, w - 2, h * .96, light) : ''}${T(cx + size * .05, dy, ch, s, box ? dark : light, f('Anton'))}</g>`;
    cx += w * .97;
  });
  return `<g transform="translate(${x} ${y}) rotate(${rot})">${back}${top}</g>`;
};
const star = (cx, cy, r1, r2, n, fill, rot = 0, o = '') => poly(Array.from({ length: n * 2 }, (_, i) => { const a = Math.PI * i / n + rot, r = i % 2 ? r2 : r1; return [cx + r * Math.sin(a), cy - r * Math.cos(a)]; }), fill, o);
const occhiali = (fill, stroke, w, inner) =>
  `<path d="M-128 -34 L-10 -26 Q0 -34 10 -26 L128 -34 L136 -16 L124 10 Q116 48 66 46 Q22 44 12 2 Q0 -10 -12 2 Q-22 44 -66 46 Q-116 48 -124 10 L-136 -16Z" fill="${fill}" stroke="${stroke}" stroke-width="${w}" stroke-linejoin="round"/>` +
  `<path d="M-112 -18 L-24 -12 Q-24 32 -66 32 Q-108 32 -112 -18Z M112 -18 L24 -12 Q24 32 66 32 Q108 32 112 -18Z" fill="${inner}"/>`;
const taglio = {
  phone() {
    const k = '#0c0c0c', w = '#fff', p = '#ff2d78'; let b = '';
    for (let i = 0; i < 6; i++) b += star(330, 190, 560 - i * 92, 260 - i * 43, 7, i % 2 ? p : k, .2);
    return R(0, 0, 390, 800, p) + `<g opacity=".95">${b}</g>` + poly([[0, 330], [390, 250], [390, 800], [0, 800]], p) + poly([[0, 330], [390, 250], [390, 268], [0, 352]], w) +
      poly([[149, 802], [392, 427], [392, 802]], k) +
      `<g transform="translate(196 186) rotate(-9) scale(1.2)">${occhiali(w, k, 9, k)}<g fill="${p}">${Array.from({ length: 60 }, (_, i) => { const x = 34 + (i % 10) * 8, y = -10 + (i / 10 | 0) * 8; return y < 30 - Math.abs(x - 68) * .35 ? `<circle cx="${x}" cy="${y}" r="${1 + (x - 30) / 30}"/>` : ''; }).join('')}</g>${T(-68, 18, HH + ' ' + MM, 27, w, mid + f('Anton'))}</g>` +
      cut('CLAUDE', 26, 432, 92, -7, k, w) + cut('STRADA', 62, 520, 58, -4, k, w) + cut('AVVISI', 34, 590, 50, -8, k, w) + cut('TESTI', 96, 648, 46, -3, k, w) + cut('APP', 48, 712, 52, -9, k, w) +
      poly([[318, 356], [386, 334], [366, 380]], w) + `<g transform="rotate(-6 290 740)">${R(206, 712, 160, 46, w)}${R(212, 718, 148, 34, k)}${T(286, 743, `CARICA ${CARICA}`, 23, w, mid + f('Anton'))}</g>` + status(w);
  },
  lens: [
    () => cut(HH, 26, 146, 118, -6, '#000', G(15)) + cut(MM, 178, 158, 118, 4, '#000', G(15)) + star(438, 104, 100, 46, 7, G(4), .2) + star(438, 104, 68, 32, 7, '#000', .2) + T(438, 124, '6°', 54, G(15), mid + f('Anton')) + `<g transform="rotate(-3 180 200)">${R(40, 180, 262, 32, G(15))}${T(171, 204, 'PALESTRA 18:30', 23, '#000', mid + f('Anton'))}</g>`,
    () => poly([[20, 178], [96, 60], [170, 60], [170, 20], [262, 92], [170, 164], [170, 122], [124, 122], [88, 178]], G(15)) + poly([[8, 196], [60, 184], [276, 184], [262, 200]], G(6)) + cut('120', 292, 106, 84, -5, '#000', G(15)) + T(442, 92, 'metri', 30, G(12), f('Anton') + 'transform="rotate(-5 442 92)"') + `<g transform="rotate(-3 400 150)">${R(286, 130, 224, 42, G(15))}${T(398, 162, 'VIA TORINO', 31, '#000', mid + f('Anton'))}</g>`,
    () => `<g transform="rotate(-3 150 40)">${R(18, 16, 284, 34, G(5))}${T(160, 42, 'Che tempo fa stasera?', 22, G(15), mid + f('Anton'))}</g>` + cut('PIOVE', 26, 146, 82, -4, '#000', G(15)) + cut('ALLE', 256, 138, 60, 3, '#000', G(15)) + cut('21', 398, 152, 100, 5, '#000', G(15)) + T(42, 200, 'Prendi la giacca.', 30, G(15), f('Anton')) + star(318, 188, 24, 10, 5, G(8), .3)
  ]
};

// ---------- 2. Quadro ----------
const SEG = { 0: 'abcdef', 1: 'bc', 2: 'abged', 3: 'abgcd', 4: 'fgbc', 5: 'afgcd', 6: 'afgedc', 7: 'abc', 8: 'abcdefg', 9: 'abcdfg', '-': 'g' };
const seg = (s, x, y, w, h, on, off, k = .15) => {
  let out = '', cx = x; const t = w * k, g = t * .16, m = h / 2;
  for (const ch of s) {
    if (ch === ':') { out += R(cx, y + h * .27, t, t, on) + R(cx, y + h * .63, t, t, on); cx += t * 2.4; continue; }
    const H = (yy) => [[cx + g + t * .5, yy], [cx + g + t, yy - t / 2], [cx + w - t - g, yy - t / 2], [cx + w - g - t * .5, yy], [cx + w - t - g, yy + t / 2], [cx + g + t, yy + t / 2]];
    const V = (xx, a, b) => [[xx, a + g], [xx + t / 2, a + g + t / 2], [xx + t / 2, b - g - t / 2], [xx, b - g], [xx - t / 2, b - g - t / 2], [xx - t / 2, a + g + t / 2]];
    const all = { a: H(y + t / 2), g: H(y + m), d: H(y + h - t / 2), f: V(cx + t / 2, y + t / 2, y + m), b: V(cx + w - t / 2, y + t / 2, y + m), e: V(cx + t / 2, y + m, y + h - t / 2), c: V(cx + w - t / 2, y + m, y + h - t / 2) };
    for (const n in all) { const lit = (SEG[ch] || '').includes(n); if (lit || off) out += poly(all[n], lit ? on : off); }
    cx += w + t * 1.1;
  }
  return out;
};
const montatura = (c, w, inner = 'none') => line('M-92 8 Q-92 -26 -56 -26 L-28 -26 Q-10 -26 -8 -4 Q0 -12 8 -4 Q10 -26 28 -26 L56 -26 Q92 -26 92 8', c, w) +
  `<path d="M-84 -14 Q-82 24 -48 24 Q-12 24 -10 -8 Q-12 -18 -28 -18 L-64 -18 Q-84 -18 -84 -14Z M84 -14 Q82 24 48 24 Q12 24 10 -8 Q12 -18 28 -18 L64 -18 Q84 -18 84 -14Z" fill="${inner}" stroke="${c}" stroke-width="${w}"/>`;
const dallalto = (c, w) => line('M-86 40 Q-60 54 0 48 Q60 54 86 40 L80 30 Q50 40 0 36 Q-50 40 -80 30Z', c, w) + line('M-84 36 L-88 -50 Q-88 -70 -76 -78 M-76 32 L-78 -46 Q-78 -60 -68 -70 M84 36 L88 -50 Q88 -70 76 -78 M76 32 L78 -46 Q78 -60 68 -70 M-76 -78 L-68 -70 M76 -78 L68 -70', c, w) + line('M-66 34 L-30 38 M30 38 L66 34', c, w * 2.4);
const gauge = (x, y, n, lit, c, off, flip) => Array.from({ length: n }, (_, i) => R(x, y - i * 11, 26 + (flip ? 0 : 0), 7, i < lit ? c : off)).join('');
const icone = {
  mic: 'M0 -13 Q6 -13 6 -7 L6 0 Q6 6 0 6 Q-6 6 -6 0 L-6 -7 Q-6 -13 0 -13Z M-11 -1 Q-11 11 0 11 Q11 11 11 -1 M0 11 L0 17',
  via: 'M-12 15 L-12 -2 Q-12 -8 -5 -8 L10 -8 M3 -16 L11 -8 L3 0', avv: 'M-11 9 L11 9 Q7 5 7 -3 Q7 -12 0 -12 Q-7 -12 -7 -3 Q-7 5 -11 9Z M-3 14 L3 14',
  app: 'M-11 -11 L-3 -11 L-3 -3 L-11 -3Z M3 -11 L11 -11 L11 -3 L3 -3Z M-11 3 L-3 3 L-3 11 L-11 11Z M3 3 L11 3 L11 11 L3 11Z', testo: 'M-13 -10 L13 -10 M-13 -2 L13 -2 M-13 6 L4 6', sole: 'M0 -6 A6 6 0 1 1 0 6 A6 6 0 1 1 0 -6 M0 -15 L0 -11 M0 11 L0 15 M-15 0 L-11 0 M11 0 L15 0 M-10 -10 L-8 -8 M8 8 L10 10 M10 -10 L8 -8 M-8 8 L-10 10'
};
const ico = (n, x, y, c, w = 2, s = 1) => `<g transform="translate(${x} ${y}) scale(${s})">${line(icone[n], c, w)}</g>`;
const quadro = {
  phone() {
    const c = '#5dffd6', o = '#ff8a1f', d = '#12332d', q = f('Michroma'); let tel = '';
    [['mic', 'Claude', 1], ['via', 'Strada', 1], ['avv', 'Avvisi', 0], ['testo', 'Testi', 0], ['app', 'App', 0], ['sole', 'Luce', 0]].forEach(([i, n, lit], k) => {
      const x = 30 + (k % 3) * 112, y = 494 + (k / 3 | 0) * 98, col = lit ? (k ? c : o) : '#3f8f80';
      tel += R(x, y, 106, 90, lit ? (k ? '#0d2b26' : '#3a1f07') : '#0a1513', `stroke="${col}" stroke-width="1.6"`) + ico(i, x + 53, y + 36, col, 2.4, 1.15) + T(x + 53, y + 76, n, 11.5, col, mid + q);
    });
    return R(0, 0, 390, 800, '#050908') + status(c) +
      line('M30 86 L112 86 L132 70 L258 70 L278 86 L360 86', c, 2) + T(195, 92, DATA, 11.5, c, mid + q) +
      seg(ORA, 60, 116, 54, 92, c, d) +
      line('M24 250 L82 250 L82 462 L24 462Z', c, 2) + T(53, 270, 'F', 12, c, mid + q) + gauge(40, 444, 14, 12, c, d) + T(53, 482, `${CARICA}%`, 12, c, mid + q) +
      line('M308 250 L366 250 L366 462 L308 462Z', c, 2) + T(337, 270, 'BT', 12, c, mid + q) + gauge(324, 444, 14, 9, c, d) + T(337, 482, '64%', 12, c, mid + q) +
      `<g transform="translate(195 366) scale(1.12)">${dallalto(c, 2.2)}</g>` + R(130, 436, 130, 26, c) + T(195, 454, 'collegati', 12, '#04110e', mid + q) +
      tel + R(30, 700, 330, 56, 'none', `stroke="${o}" stroke-width="2"`) + T(195, 734, 'Parla con Claude', 15, o, mid + q);
  },
  lens: [
    () => seg(ORA, 128, 40, 58, 104, G(15), G(1.6)) + line('M16 24 L86 24 L86 196 L16 196Z', G(9), 2) + Array.from({ length: 12 }, (_, i) => R(30, 176 - i * 12, 42, 7, i < 10 ? G(13) : G(2))).join('') + T(270, 184, DATA, 14.5, G(11), mid + f('Michroma')) + line('M454 24 L524 24 L524 196 L454 196Z', G(9), 2) + ico('sole', 489, 66, G(15), 2.4, 1.3) + seg('6', 474, 108, 30, 54, G(15), G(1.6)) + T(489, 186, 'gradi', 10, G(11), mid + f('Michroma')) + line('M108 24 L200 24 L212 14 L328 14 L340 24 L432 24', G(7), 2),
    () => line('M80 196 L80 112 Q80 84 108 84 L170 84', G(15), 15) + line('M146 50 L182 84 L146 118', G(15), 15) + line('M56 200 L56 60 M104 200 L104 128 M104 128 L200 128 M56 60 L104 40', G(5), 2) + seg('120', 238, 38, 58, 100, G(15), G(1.6)) + T(456, 134, 'metri', 17, G(12), f('Michroma')) + T(240, 178, 'Via Torino', 22, G(15), f('Michroma')) + Array.from({ length: 16 }, (_, i) => R(240 + i * 17.5, 192, 13, 8, i < 5 ? G(15) : G(3))).join(''),
    () => R(20, 18, 34, 34, G(15)) + ico('mic', 37, 34, '#000', 2.6, .95) + T(68, 42, 'Che tempo fa stasera?', 15.5, G(9), f('Michroma')) + L(20, 66, 520, 66, G(5), 2) + T(20, 116, 'Piove dalle 21.', 30, G(15), f('Michroma')) + T(20, 158, 'Prendi la giacca.', 24, G(12), f('Michroma')) + Array.from({ length: 40 }, (_, i) => { const h = 4 + 22 * Math.abs(Math.sin(i * .7) * Math.sin(i * .23 + 1)); return R(20 + i * 12.5, 202 - h, 7, h, G(i < 26 ? 11 : 3)); }).join('')
  ]
};

// ---------- 3. Esploso ----------
const iso = (x, y, z) => [195 + (x - y) * .866, 400 + (x + y) * .5 - z];
const plate = (w, d, r, z, c, sw, fill = 'none', cx = 0, cy = 0) => {
  const pts = []; for (const [sx, sy, a0] of [[1, 1, 0], [-1, 1, 90], [-1, -1, 180], [1, -1, 270]]) for (let i = 0; i <= 8; i++) { const a = (a0 + i * 11.25) * Math.PI / 180; pts.push(iso(cx + sx * (w - r) + r * Math.cos(a), cy + sy * (d - r) + r * Math.sin(a), z)); }
  return poly(pts, fill, `stroke="${c}" stroke-width="${sw}" stroke-linejoin="round"`);
};
const esploso = {
  phone() {
    const c = '#dcdcd8', k = '#131313', g = f('Familjen Grotesk', 400), b = f('Familjen Grotesk', 600); let d = '';
    const slab = (z, t) => plate(118, 58, 26, z - t, c, 1.1, k) + plate(118, 58, 26, z, c, 1.1, k);
    const lenti = (z, extra) => plate(46, 40, 20, z, c, 1.1, k, -58) + plate(46, 40, 20, z, c, 1.1, k, 58) + extra;
    d += slab(-88, 10) + Array.from({ length: 5 }, (_, i) => plate(4, 4, 4, -88, c, 1, k, -90 + i * 45, 0)).join('') + plate(16, 26, 4, -88, c, 1, k, 0, 0);
    d += slab(-14, 12) + lenti(-14, '');
    const scr = z => { let s = ''; for (const cx of [-58, 58]) { s += plate(34, 24, 3, z, c, 1.1, k, cx); for (let i = 1; i < 8; i++) { const a = iso(cx - 34 + i * 8.5, -24, z), e = iso(cx - 34 + i * 8.5, 24, z); s += L(...a, ...e, c, .5); } for (let i = 1; i < 5; i++) { const a = iso(cx - 34, -24 + i * 9.6, z), e = iso(cx + 34, -24 + i * 9.6, z); s += L(...a, ...e, c, .5); } } return s; };
    d += scr(56) + lenti(118, plate(43, 37, 18, 122, c, .7, 'none', -58) + plate(43, 37, 18, 122, c, .7, 'none', 58));
    for (const [x, y] of [[-104, 0], [104, 0]]) { const a = iso(x, y, 118), e = iso(x, y, -88); d += L(...a, ...e, c, .6, 'stroke-dasharray="2 5"'); }
    const col = (x, y, h, s) => T(x, y, h, 21, c, b) + s.map((l, i) => T(x, y + 21 + i * 17, l, 14.5, '#a9a9a4', g)).join('');
    return R(0, 0, 390, 800, k) + status(c) + T(22, 168, CARICA, 128, c, g + 'letter-spacing="-6"') + T(168, 92, 'percento', 19, c, g) + T(168, 113, 'di carica', 19, c, g) + T(368, 92, 'collegati', 19, c, end + g) + T(368, 113, ORA, 19, c, end + g) +
      `<g transform="translate(0 8)">${d}</g>` + T(24, 290, 'vetro', 14, c, g) + L(60, 285, 92, 285, c, .7) + T(366, 338, 'schermo', 14, c, end + g) + L(312, 333, 286, 333, c, .7) + T(24, 424, 'telaio', 14, c, g) + L(64, 419, 92, 419, c, .7) + T(366, 494, 'microfoni', 14, c, end + g) + L(302, 489, 276, 489, c, .7) +
      col(22, 606, 'Claude', ['Doppio clic', 'oppure «Hey Claude»']) + col(222, 606, 'Strada', ['In bici', 'Casa, 12 min']) + col(22, 692, 'Avvisi', ['3 da leggere']) + col(222, 692, 'Testi', ['Teleprompter']) + L(22, 744, 368, 744, '#4a4a47', 1) + T(22, 772, 'App', 16, c, b) + T(368, 772, 'Regola', 16, c, end + b);
  },
  lens: [
    () => T(14, 128, HH, 150, G(15), f('Familjen Grotesk') + 'letter-spacing="-6"') + T(526, 128, MM, 150, G(15), end + f('Familjen Grotesk') + 'letter-spacing="-6"') + `<g transform="translate(270 78) scale(.92)">${montatura(G(9), 1.8)}</g>` + L(18, 158, 522, 158, G(5), 1.4) + T(18, 190, giorno, 23, G(15), f('Familjen Grotesk', 600)) + T(18, 212, `${now.getDate()} ${mese}`, 19, G(9), f('Familjen Grotesk')) + T(270, 190, 'Palestra', 23, G(15), mid + f('Familjen Grotesk', 600)) + T(270, 212, '18:30', 19, G(9), mid + f('Familjen Grotesk')) + T(522, 190, '6 gradi', 23, G(15), end + f('Familjen Grotesk', 600)) + T(522, 212, 'sereno', 19, G(9), end + f('Familjen Grotesk')),
    () => { // strada in assonometria, col percorso rialzato
      const q = (x, y, z = 0) => [150 + (x - y) * .8, 118 + (x + y) * .42 - z]; const s = (a, c, w) => line('M' + a.map(p => q(...p).map(n => n.toFixed(1)).join(' ')).join('L'), c, w);
      const box = (x, y, w, d, h) => { const c = [[x, y], [x + w, y], [x + w, y + d], [x, y + d]]; return poly(c.map(a => q(...a, h)), '#000', `stroke="${G(6)}" stroke-width="1.4"`) + s([[x, y + d, h], [x, y + d], [x + w, y + d], [x + w, y + d, h]], G(6), 1.4) + s([[x + w, y + d], [x + w, y], [x + w, y, h]], G(6), 1.4); };
      return box(-88, -78, 60, 54, 26) + box(22, -82, 66, 52, 40) + box(-90, 26, 62, 56, 18) + s([[-3, 104], [-3, 0], [112, 0]], G(15), 7) + s([[96, -12], [114, 0], [96, 12]], G(15), 7) + box(24, 24, 60, 54, 14) + T(300, 104, '120', 116, G(15), f('Familjen Grotesk') + 'letter-spacing="-5"') + T(490, 104, 'm', 34, G(10), f('Familjen Grotesk')) + L(304, 126, 522, 126, G(5), 1.4) + T(304, 160, 'Via Torino', 30, G(15), f('Familjen Grotesk', 600)) + T(304, 190, 'a destra, arrivo in 12 min', 18.5, G(9), f('Familjen Grotesk'));
    },
    () => T(18, 40, 'Che tempo fa stasera?', 21, G(9), f('Familjen Grotesk')) + T(16, 112, 'Piove dalle 21', 66, G(15), f('Familjen Grotesk') + 'letter-spacing="-2.4"') + L(18, 138, 522, 138, G(5), 1.4) + Array.from({ length: 9 }, (_, i) => { const x = 244 + i * 31, w = [0, 0, 0, 8, 24, 32, 30, 18, 6][i]; return R(x, 196 - w, 21, w || 1, i > 2 ? G(12) : G(5)) + (i % 2 ? '' : T(x + 10, 214, 18 + i > 23 ? i - 6 : 18 + i, 14, G(9), mid + f('Familjen Grotesk'))); }).join('') + T(18, 176, 'Prendi la giacca.', 25, G(15), f('Familjen Grotesk', 600))
  ]
};

// ---------- 4. Eclissi ----------
const raggi = (cx, cy, r, len, n, c, quota, sd = 5, w0 = 2.4) => { const q = seeded(sd); let o = ''; for (let i = 0; i < n; i++) { const u = i / n, a = u * Math.PI * 2, lit = u < quota, l = (lit ? .45 + .55 * q() : .12) * len, w = (.4 + q() * .9) * w0 * Math.PI / n * r / 6, s = Math.sin(a), k = -Math.cos(a), b = (q() - .5) * .05; o += poly([[cx + s * r - k * w, cy + k * r + s * w], [cx + Math.sin(a + b) * (r + l), cy - Math.cos(a + b) * (r + l)], [cx + s * r + k * w, cy + k * r - s * w]], c); } return o; };
const tratto = (cx, cy, r, c, step, sw, sd) => {
  const q = seeded(sd), mari = Array.from({ length: 5 }, () => [(q() - .5) * r * 1.3, (q() - .5) * r * 1.3, r * (.16 + q() * .22)]); let o = '';
  [.62, -.5].forEach((a, k) => { const ca = Math.cos(a), sa = Math.sin(a);
    for (let d = -r + 1; d < r; d += step * (.85 + q() * .3)) { const h = Math.sqrt(r * r - d * d); let on = 0;
      for (let t = -h; t <= h; t += 1.5) { const x = t * ca - d * sa, y = t * sa + d * ca, mare = mari.some(m => Math.hypot(x - m[0], y - m[1]) < m[2] + q() * 5), lum = -(x * .8 + y * .6) / r, ink = (k ? lum > .18 + q() * .16 : lum > -.62 + q() * .2) !== mare && q() > .03;
        if (ink && !on) o += `M${(cx + x).toFixed(1)} ${(cy + y).toFixed(1)}`; if (!ink && on || on && t + 1.5 > h) o += `L${(cx + x).toFixed(1)} ${(cy + y).toFixed(1)}`; on = ink; } } });
  return P(o, 'none', `stroke="${c}" stroke-width="${sw}" stroke-linecap="round"`);
};
const eclissi = {
  phone() {
    const k = '#1b1145', c = '#f7e6ff', o = '#ff9f7d', q = seeded(12), y = f('Young Serif'); let sky = '', st = '';
    for (let i = -40; i < 100; i++) { let x = 0; while (x < 390) { const l = 14 + q() * 60; const y0 = i * 7 + x * .45; if (y0 > 0 && y0 < 470) sky += `M${x.toFixed(0)} ${y0.toFixed(1)}L${Math.min(390, x + l).toFixed(0)} ${(i * 7 + Math.min(390, x + l) * .45).toFixed(1)}`; x += l + 4 + q() * 26; } }
    for (let i = 0; i < 46; i++) st += star(q() * 390, 60 + q() * 400, 3 + q() * 5, 1.4, 4 + (q() * 3 | 0), c, q());
    const row = (yy, a, b) => T(30, yy, a, 25, c, y) + T(360, yy, b, 16, o, end + y) + L(30, yy + 15, 360, yy + 15, c, .8, 'opacity=".4"');
    return R(0, 0, 390, 800, k) + P(sky, 'none', `stroke="${c}" stroke-width=".8" opacity=".34"`) + st + `<circle cx="195" cy="262" r="146" fill="${k}"/>` + raggi(195, 262, 108, 56, 230, c, CARICA / 100) + `<circle cx="195" cy="262" r="109" fill="${k}"/>` + tratto(195, 262, 106, c, 3.6, .9, 9) + `<circle cx="195" cy="262" r="66" fill="${k}"/>` +
      T(195, 274, ORA, 45, c, mid + y) + T(195, 300, `carica ${CARICA}%`, 15, o, mid + y) + P(`M0 462 ${Array.from({ length: 40 }, (_, i) => `L${i * 10} ${462 + (q() * 9).toFixed(1)}`).join('')}L390 800L0 800Z`, k) + status(c) +
      T(195, 508, 'Occhiali collegati', 29, c, mid + y) + row(560, 'Claude', 'in ascolto') + row(608, 'Strada', 'in bici') + row(656, 'Avvisi', '3 nuovi') + R(30, 698, 330, 60, c, 'rx="30"') + T(195, 737, 'Chiedi a Claude', 23, k, mid + y);
  },
  lens: [
    () => raggi(112, 110, 60, 40, 130, G(15), CARICA / 100, 5, 2.6) + tratto(112, 110, 56, G(9), 6, 1, 9) + T(222, 116, ORA, 88, G(15), f('Young Serif')) + T(226, 154, DATA, 22, G(11), f('Young Serif')) + T(226, 188, 'Palestra alle 18:30', 20, G(8), f('Young Serif')) + star(498, 40, 11, 3, 4, G(12)) + star(462, 22, 7, 2, 5, G(8)) + star(26, 24, 8, 2.4, 4, G(9)),
    () => { const q = seeded(4); let o = ''; for (let i = 0; i < 90; i++) { const u = q(), w = 15 * (1 - u * .1), y = 206 - u * 124, x = 84 + (q() - .5) * w * 2; o += `M${x.toFixed(1)} ${y.toFixed(1)}l${(q() * 2 - 1).toFixed(1)} -${(8 + q() * 16).toFixed(1)}`; } for (let i = 0; i < 90; i++) { const x = 92 + q() * 84, y = 78 + (q() - .5) * 30; o += `M${x.toFixed(1)} ${y.toFixed(1)}l${(8 + q() * 16).toFixed(1)} ${(q() * 2 - 1).toFixed(1)}`; } return line(o, G(14), 2) + poly([[178, 34], [238, 78], [178, 124], [190, 78]], G(15)) + T(268, 98, '120 metri', 52, G(15), f('Young Serif')) + T(270, 142, 'Via Torino', 31, G(13), f('Young Serif')) + T(270, 180, 'arrivi in 12 minuti', 20, G(8), f('Young Serif')); },
    () => { const q = seeded(8); let o = ''; for (let i = 0; i < 70; i++) { const x = 396 + q() * 122, y = 92 + q() * 96, l = 9 + q() * 18; o += `M${x.toFixed(1)} ${y.toFixed(1)}l${(-l * .32).toFixed(1)} ${l.toFixed(1)}`; } return tratto(458, 58, 32, G(13), 4.5, 1.2, 3) + tratto(426, 70, 21, G(13), 4.5, 1.2, 6) + tratto(492, 70, 20, G(13), 4.5, 1.2, 7) + line(o, G(10), 1.8) + T(20, 44, 'Che tempo fa stasera?', 21, G(8), f('Young Serif')) + T(20, 112, 'Piove dalle 21.', 47, G(15), f('Young Serif')) + T(20, 166, 'Prendi la giacca.', 34, G(12), f('Young Serif')); }
  ]
};

// ---------- 5. Puntini ----------
const BAY = [0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21];
const grana = (w, h, on, fn) => { const c = document.createElement('canvas'); c.width = w; c.height = h; const x = c.getContext('2d'); x.fillStyle = on; for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) if (fn(i, j) > (BAY[(j & 7) * 8 + (i & 7)] + .5) / 64) x.fillRect(i, j, 1, 1); return c.toDataURL(); };
const img = (src, x, y, w, h) => `<image href="${src}" x="${x}" y="${y}" width="${w}" height="${h}" preserveAspectRatio="none" style="image-rendering:pixelated"/>`;
const case_ = (seedn, w, base, lo, hi) => { const q = seeded(seedn), a = []; let x = 0; while (x < w) { const n = 6 + (q() * 12 | 0), h = lo + q() * (hi - lo), t = q(); for (let i = 0; i < n && x < w; i++, x++) a.push([base - h - (t > .7 && i === (n >> 1) ? 7 : 0), q() > .5]); } return a; };
const puntini = {
  phone() {
    const k = '#201b10', yel = '#ffcb14', W = 130, H = 150, far = case_(5, W, 92, 8, 26), near = case_(21, W, 100, 16, 46), px = f('Jersey 10');
    // 1 = nero. Sole basso, due file di case, strada con la bici.
    const pic = grana(W, H, k, (i, j) => { if (j >= 100) { const v = (j - 98) / 52, c = 65, hw = 8 + v * 74, u = (i - c) / hw; if (Math.abs(u) < 1) return Math.abs(u) < .035 && ((1 / v * 5) % 1) < .5 ? 0 : .74 - v * .16; return .30 + .18 * Math.sin(1 / v * 6); }
      if (j > near[i][0] && (i < 46 || i > 84)) return (i % 5 > 1 && i % 5 < 4 && (j | 0) % 7 > 2 && (j % 7) < 6 && near[i][1]) ? .1 : .96; if (j > far[i][0]) return .56; const d = Math.hypot(i - 66, j - 62); return d < 25 ? 0 : Math.max(0, .42 - j / 260 + (d < 40 ? -.12 : 0)); });
    const bici = `<g transform="translate(195 402) scale(1)">${['M-30 0a15 15 0 1 0 .1 0Z', 'M34 0a15 15 0 1 0 .1 0Z'].map(d => P(d, 'none', `stroke="${yel}" stroke-width="10"`) + P(d, 'none', `stroke="${k}" stroke-width="5"`)).join('')}${line('M-30 15 L-10 -14 L22 -14 L4 15Z M-10 -14 L4 15 M34 15 L20 -24 L30 -26 M-16 -20 L-4 -20', yel, 10)}${line('M-30 15 L-10 -14 L22 -14 L4 15Z M-10 -14 L4 15 M34 15 L20 -24 L30 -26 M-16 -20 L-4 -20', k, 5)}</g>`;
    const win = (x, y, w, h, t, inv) => R(x + 5, y + 5, w, h, k) + R(x, y, w, h, inv ? k : yel, `stroke="${k}" stroke-width="3"`) + T(x + 14, y + h / 2 + 10, t[0], 31, inv ? yel : k, px) + (t[1] ? T(x + w - 14, y + h / 2 + 9, t[1], 24, inv ? yel : k, end + px) : '');
    return R(0, 0, 390, 800, yel) + img(pic, 0, 0, 390, 450) + bici + R(0, 0, 390, 62, yel) + R(0, 60, 390, 4, k) + R(0, 446, 390, 4, k) + status(k).replace(/font-size="16"/, 'font-size="16"') + R(20, 76, 128, 64, yel, `stroke="${k}" stroke-width="3"`) + T(84, 124, ORA, 54, k, mid + px) +
      R(300, 76, 70, 34, yel, `stroke="${k}" stroke-width="3"`) + Array.from({ length: 5 }, (_, i) => R(306 + i * 12, 82, 9, 22, i < 4 ? k : 'none', `stroke="${k}" stroke-width="1.5"`)).join('') +
      T(22, 494, 'Occhiali collegati', 35, k, px) + win(20, 512, 344, 58, ['Parla con Claude', 'clic clic'], 1) + win(20, 586, 344, 50, ['Portami a...', 'in bici']) + win(20, 652, 164, 50, ['Avvisi', '3']) + win(200, 652, 164, 50, ['Testi', '']) + win(20, 718, 164, 50, ['App', '6']) + win(200, 718, 164, 50, ['Regola', '']);
  },
  lens: [
    () => { const W = 180, H = 74, c = case_(33, W, 68, 8, 30).map(([a, b], i) => [i < 96 ? Math.max(a, 53 - i * .05) : a, b]); return img(grana(W, H, G(12), (i, j) => { const d = Math.hypot(i - 140, j - 34); if (j > c[i][0]) return (i % 5 > 1 && i % 5 < 4 && j % 6 > 2 && c[i][1]) ? .95 : .06; return d < 21 ? .72 - (j - 14) / 70 : 0; }), 0, 0, 540, 222) + T(16, 92, ORA, 118, G(15), f('Jersey 10')) + T(20, 126, DATA, 29, G(12), f('Jersey 10')); },
    () => { const W = 86, H = 74; return img(grana(W, H, G(13), (i, j) => { const v = (j - 24) / 50; if (j < 24) return 0; const hw = 5 + v * 38, u = (i - 43) / hw; return Math.abs(u) > 1 ? 0 : Math.abs(Math.abs(u) - .96) < .06 ? 1 : .16; }), 0, 0, 258, 222) + P('M111 210h36v-84h48v30h12v-12h12v-12h12v-12h12v-12h-12v-12h-12v-12h-12v-12h-12v30h-84z', G(15), 'stroke="#000" stroke-width="6" paint-order="stroke"') + T(278, 98, '120 m', 102, G(15), f('Jersey 10')) + T(280, 146, 'Via Torino', 47, G(14), f('Jersey 10')) + T(280, 184, 'casa in 12 minuti', 31, G(9), f('Jersey 10')); },
    () => { const W = 46, H = 40; return img(grana(W, H, G(13), (i, j) => { const n = Math.min(Math.hypot(i - 16, j - 16) - 9, Math.hypot(i - 28, j - 13) - 11, Math.hypot(i - 38, j - 18) - 7); if (n < 0 && j < 23) return .55 + (14 - j) / 26; return j > 24 && (i * 2 + j) % 9 === 0 && (j + i) % 5 < 3 ? 1 : 0; }), 386, 40, 138, 120) + R(16, 14, 344, 40, G(13)) + T(28, 44, 'Che tempo fa stasera?', 35, '#000', f('Jersey 10')) + T(18, 120, 'Piove dalle 21.', 66, G(15), f('Jersey 10')) + T(18, 172, 'Prendi la giacca!', 47, G(12), f('Jersey 10')); }
  ]
};

// ---------- 6. Palette ----------
const flap = (ch, x, y, w, h, ink, a, b, gap) => `<g class="flap" style="transform-origin:${x + w / 2}px ${y + h / 2}px">` + R(x, y, w, h, a, 'rx="3"') + R(x, y + h / 2, w, h / 2, b, 'rx="3"') + (ch.trim() ? T(x + w / 2, y + h * .81, ch, h * .86, ink, mid + f('Barlow Condensed', 600)) : '') + R(x, y + h / 2 - .9, w, 1.8, gap) + '</g>';
const righe = (s, n, x, y, w, h, g, ink, a, b, gap) => [...s.padEnd(n).slice(0, n)].map((c, i) => flap(c, x + i * (w + g), y, w, h, typeof ink === 'function' ? ink(i) : ink, a, b, gap)).join('');
const palette = {
  phone() {
    const bl = '#1447c8', a = '#25272b', b = '#1a1c1f', w = '#fff', y = '#ffe14d', B = f('Barlow Condensed', 600), n = 14, cw = 22.7, g = 2.4, X = 20;
    const r = (t, yy, h, ink = w) => righe(t, n, X, yy, cw, h, g, ink, a, b, '#0b0c0d');
    const voce = (yy, l, v, t, d) => T(X, yy - 8, l, 18, w, B) + T(370, yy - 8, v, 18, w, end + B) + r(t, yy, 42) + (d ? `<circle cx="370" cy="${yy + 21}" r="0"/>` : '');
    return R(0, 0, 390, 800, bl) + status(w) + T(X, 104, 'Occhiali', 40, w, B) + T(370, 104, DATA, 21, w, end + B) +
      righe(HH + MM, 4, X, 122, 83, 118, 6, w, a, b, '#0b0c0d') + R(14, 256, 362, 376, '#0b0c0d', 'rx="8"') +
      T(X + 2, 280, 'Cosa', 16, '#b9bcc4', B) + T(368, 280, 'Stato', 16, '#b9bcc4', end + B) +
      [['CLAUDE', 'PRONTO'], ['CASA', '12 MIN'], ['PALESTRA', '18:30'], ['AVVISI', '3 NUOVI'], ['TESTI', 'PRONTI'], ['CARICA', CARICA + '%']].map(([d, v], i) => r(d + v.padStart(n - d.length), 290 + i * 56, 49, k => k >= n - v.length ? y : w)).join('') +
      R(20, 650, 350, 60, y, 'rx="6"') + T(195, 691, 'Parla con Claude', 32, '#10131a', mid + B) + [['Strada', 62], ['Avvisi', 150], ['App', 236], ['Regola', 324]].map(([t, x], i) => T(x, 756, t, 22, w, mid + B) + (i ? '' : R(34, 766, 56, 4, w))).join('');
  },
  lens: [
    () => { const h = [...HH, ...MM]; return h.map((c, i) => flap(c, 14 + i * 86 + (i > 1 ? 12 : 0), 12, 80, 122, G(15), G(2.4), G(1.3), '#000')).join('') + righe('6°C', 5, 382, 12, 27, 58, 3, G(15), G(2.4), G(1.3), '#000') + righe('SOLE', 5, 382, 76, 27, 58, 3, G(12), G(2.4), G(1.3), '#000') + righe('18:30 PALESTRA', 17, 14, 152, 27.4, 54, 3, i => i < 5 ? G(9) : G(15), G(2.4), G(1.3), '#000'); },
    () => R(14, 12, 150, 122, G(2.4), 'rx="4"') + line('M56 118 L56 78 Q56 62 72 62 L116 62 M98 40 L122 62 L98 84', G(15), 13) + R(14, 72, 150, 2, '#000') + righe('120M', 4, 176, 12, 84, 122, 5, i => i > 2 ? G(9) : G(15), G(2.4), G(1.3), '#000') + righe('VIA TORINO  12 MIN', 18, 14, 152, 25.6, 54, 3, i => i > 10 ? G(9) : G(15), G(2.4), G(1.3), '#000'),
    () => T(16, 32, 'Che tempo fa stasera?', 27, G(9), f('Barlow Condensed', 600)) + righe('PIOVE ALLE 21', 13, 14, 48, 36.6, 78, 3, i => i > 10 ? G(15) : G(13), G(2.4), G(1.3), '#000') + righe('PRENDI LA GIACCA', 17, 14, 142, 27.4, 60, 3, G(12), G(2.4), G(1.3), '#000')
  ]
};

// ---------- 7. Vetrata ----------
// Le due linee dell'orologio tagliano il disco: ogni spicchio prende un colore suo.
const vetro = (cx, cy, r, cols, lead, sw) => {
  const am = now.getMinutes() * 6, ah = (now.getHours() % 12) * 30 + now.getMinutes() / 2, id = 'v' + Math.round(cx * 7 + cy + r); const d = (a, q) => [cx + Math.sin(a * Math.PI / 180) * q, cy - Math.cos(a * Math.PI / 180) * q];
  const tri = (a, len, w) => [d(a, len), d(a + 180 - w, r * 1.5), d(a + 180 + w, r * 1.5)], half = (a) => [d(a, r * 2), d(a + 90, r * 2), d(a + 180, r * 2)];
  const M = tri(am, r * .92, 26), H = tri(ah, r * .6, 34);
  return `<defs><clipPath id="${id}"><circle cx="${cx}" cy="${cy}" r="${r}"/></clipPath><clipPath id="${id}m">${poly(M, '#000')}</clipPath></defs><g clip-path="url(#${id})">` + R(cx - r, cy - r, r * 2, r * 2, cols[0]) + poly(half(am), cols[1]) + poly(H, cols[2]) + poly(M, cols[3]) + `<g clip-path="url(#${id}m)">${poly(H, cols[4])}</g>` + poly(H, 'none', `stroke="${lead}" stroke-width="${sw}" stroke-linejoin="round"`) + poly(M, 'none', `stroke="${lead}" stroke-width="${sw}" stroke-linejoin="round"`) + L(...d(am, r), ...d(am + 180, r), lead, sw * .6) + '</g>' + `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${lead}" stroke-width="${sw * 1.3}"/>` + Array.from({ length: 12 }, (_, i) => L(...d(i * 30, r * .97), ...d(i * 30, r * (i % 3 ? .9 : .84)), lead, sw * .9)).join('');
};
const vetrata = {
  phone() {
    const k = '#17120f', c = { g: '#ffc531', t: '#ef4e37', v: '#12797c', a: '#8ed4ec', l: '#e6dcf8', b: '#2b3fb5' }, J = f('Outfit', 600), S = `stroke="${k}" stroke-width="7" stroke-linejoin="round"`;
    const vet = (p, col) => poly(p, col, S);
    return R(0, 0, 390, 800, c.l) + vet([[-10, -10], [150, -10], [96, 150], [-10, 210]], c.a) + vet([[400, -10], [262, -10], [310, 150], [400, 190]], c.a) + status(k) + vetro(195, 232, 148, [c.l, c.a, c.t, c.g, '#f08a2c'], k, 6) +
      vet([[-10, 404], [250, 446], [190, 596], [-10, 560]], c.t) + vet([[250, 446], [400, 404], [400, 640], [190, 596]], c.v) + vet([[-10, 560], [190, 596], [150, 810], [-10, 810]], c.g) + vet([[190, 596], [400, 640], [400, 700], [168, 714]], c.a) + vet([[168, 714], [400, 700], [400, 810], [150, 810]], c.b) +
      T(22, 482, 'Claude', 38, '#fff', J) + T(24, 510, 'chiedi quello che vuoi', 15.5, '#fff', f('Outfit', 400)) + T(252, 526, 'Strada', 31, '#fff', J) + T(252, 551, 'casa, 12 min', 15.5, '#fff', f('Outfit', 400)) + T(24, 660, 'Avvisi', 31, k, J) + T(24, 684, '3 da leggere', 15.5, k, f('Outfit', 400)) + T(206, 674, 'Testi', 25, k, J) + T(188, 766, 'App e regole', 25, '#fff', J) + T(24, 770, `${CARICA}%`, 25, k, J);
  },
  lens: [
    () => vetro(108, 110, 96, ['#000', G(2), G(5), G(14), G(9)], G(15), 2.6).replace(/stroke="rgb\(70,255,140\)" stroke-width="2.6"/g, 'stroke="#000" stroke-width="4"') + T(232, 116, ORA, 92, G(15), f('Outfit', 600) + 'letter-spacing="-2"') + T(236, 152, DATA, 23, G(12), f('Outfit', 400)) + poly([[236, 176], [262, 170], [254, 200], [240, 196]], G(9)) + T(274, 195, 'Palestra 18:30', 22, G(9), f('Outfit', 400)),
    () => poly([[60, 212], [112, 212], [112, 128], [60, 76]], G(6)) + poly([[60, 76], [112, 128], [158, 128], [158, 76]], G(10)) + poly([[158, 26], [158, 102], [246, 102]], G(15)) + poly([[158, 102], [158, 178], [246, 102]], G(12)) + poly([[60, 76], [158, 76], [158, 62], [84, 50]], G(3)) + T(272, 102, '120 m', 80, G(15), f('Outfit', 600) + 'letter-spacing="-2"') + T(274, 146, 'Via Torino', 34, G(14), f('Outfit', 600)) + T(274, 182, 'casa in 12 minuti', 22, G(9), f('Outfit', 400)),
    () => T(20, 42, 'Che tempo fa stasera?', 23, G(9), f('Outfit', 400)) + T(18, 112, 'Piove dalle 21', 57, G(15), f('Outfit', 600) + 'letter-spacing="-1.4"') + T(20, 160, 'Prendi la giacca.', 33, G(12), f('Outfit', 400)) + [[430, 96, 1], [474, 70, 1.5], [506, 116, .9]].map(([x, y, s]) => poly([[x, y], [x + 13 * s, y + 34 * s], [x, y + 50 * s]], G(14)) + poly([[x, y], [x - 13 * s, y + 34 * s], [x, y + 50 * s]], G(7))).join('') + [[20, 9], [120, 5], [220, 12], [330, 4], [410, 8]].map(([x, n], i, a) => poly([[x, 186], [(a[i + 1] || [522])[0], 186], [(a[i + 1] || [522])[0] - 14 * (i < 4), 204], [x - 14 * (i > 0), 204]], G(n))).join('')
  ]
};

// ---------- 8. Manifesto ----------
const manifesto = {
  phone() {
    const k = '#0b0b0b', I = f('Inter Tight', 500), t = s => I + `letter-spacing="${-s * .045}"`;
    const big = (y, a, r1, r2) => T(18, y, a, 78, k, t(78)) + T(372, y - 34, r1, 16, k, end + I) + T(372, y - 13, r2, 16, k, end + I);
    return `<defs><radialGradient id="mA"><stop offset="0" stop-color="#ff5a1f"/><stop offset=".5" stop-color="#ff8f5e" stop-opacity=".8"/><stop offset="1" stop-color="#ffd3bd" stop-opacity="0"/></radialGradient><radialGradient id="mB"><stop offset="0" stop-color="#2d49ff"/><stop offset=".55" stop-color="#7f93ff" stop-opacity=".65"/><stop offset="1" stop-color="#ccd4ff" stop-opacity="0"/></radialGradient></defs>` +
      R(0, 0, 390, 800, '#fff') + `<ellipse cx="308" cy="300" rx="190" ry="150" fill="url(#mA)"/><ellipse cx="90" cy="430" rx="210" ry="130" fill="url(#mB)" opacity=".8"/>` + status(k) +
      T(18, 98, 'Occhiali', 21, k, t(21)) + T(18, 121, 'collegati', 21, k, t(21)) + T(195, 98, 'Carica', 21, k, t(21)) + T(195, 121, `${CARICA}%`, 21, k, t(21)) + T(372, 98, giorno, 21, k, end + t(21)) + T(372, 121, `${now.getDate()} ${mese}`, 21, k, end + t(21)) +
      T(12, 280, ORA, 148, k, I + 'letter-spacing="-9"') + big(400, 'Chiedi', 'a Claude', 'clic clic') + big(484, 'Vai', 'casa, 12 min', 'in bici') + big(568, 'Leggi', '3 avvisi', 'da ieri') + big(652, 'Parla', 'col testo', 'davanti') + R(18, 690, 354, 2, k) + T(18, 734, 'App', 27, k, t(27)) + T(195, 734, 'Luce', 27, k, t(27)) + T(372, 734, 'Regola', 27, k, end + t(27));
  },
  lens: [
    () => T(6, 146, ORA, 184, G(15), f('Inter Tight', 500) + 'letter-spacing="-10"') + T(14, 200, DATA, 25, G(11), f('Inter Tight', 500)) + T(526, 200, 'Palestra 18:30', 25, G(11), end + f('Inter Tight', 500)) + T(526, 40, '6°', 34, G(15), end + f('Inter Tight', 500)),
    () => T(8, 142, '120', 184, G(15), f('Inter Tight', 500) + 'letter-spacing="-11"') + T(276, 142, 'm', 62, G(15), f('Inter Tight', 500)) + line('M414 142 L414 84 L506 84 M464 38 L510 84 L464 130', G(15), 17).replace(/stroke-linecap="round" stroke-linejoin="round"/, 'stroke-linecap="butt" stroke-linejoin="miter"') + T(14, 200, 'Via Torino', 34, G(15), f('Inter Tight', 500)) + T(526, 200, '12 min', 34, G(9), end + f('Inter Tight', 500)),
    () => T(14, 34, 'Che tempo fa stasera?', 22, G(8), f('Inter Tight', 500)) + T(10, 118, 'Piove dalle 21.', 80, G(15), f('Inter Tight', 500) + 'letter-spacing="-3.6"') + T(11, 192, 'Prendi la giacca.', 69, G(9), f('Inter Tight', 500) + 'letter-spacing="-3"')
  ]
};

const STILI = [
  { id: 'taglio', nome: 'Taglio', bg: '#0c0c0c', ink: '#fff', k: taglio, testo: 'Parole ritagliate e storte, come il menu di un videogioco. Sugli occhiali entra di colpo.', da: 'r/persona5', url: 'https://redd.it/1c5900p' },
  { id: 'manifesto', nome: 'Manifesto', bg: '#ffffff', ink: '#0b0b0b', k: manifesto, testo: 'Solo parole enormi, niente disegni. L\'ora riempie tutta la lente.', da: 'r/graphic_design', url: 'https://redd.it/1ysdzmt' },
  { id: 'eclissi', nome: 'Eclissi', bg: '#120a33', ink: '#f7e6ff', k: eclissi, testo: 'Disegno inciso a mano. I raggi attorno alla luna sono la batteria: quando cala, si accorciano.', da: 'r/iosapps', url: 'https://redd.it/1vlhaog' },
  { id: 'puntini', nome: 'Puntini', bg: '#ffcb14', ink: '#201b10', k: puntini, testo: 'Tutto a puntini, come una console tascabile. Ogni schermata ha il suo paesaggio.', da: 'r/pixelart', url: 'https://redd.it/14jej89' },
  { id: 'vetrata', nome: 'Vetrata', bg: '#12797c', ink: '#fff', k: vetrata, testo: 'Vetri colorati tagliati dalle lancette. Sugli occhiali i colori diventano gradazioni di verde.', da: 'r/pebble', url: 'https://redd.it/1yu1qw8' },
  { id: 'esploso', nome: 'Esploso', bg: '#1f1f1e', ink: '#dcdcd8', k: esploso, testo: 'Disegno tecnico a linee sottili, con gli occhiali smontati pezzo per pezzo.', da: 'r/web_design', url: 'https://redd.it/1nzxwbl' },
  { id: 'palette', nome: 'Palette', bg: '#0d338f', ink: '#fff', k: palette, testo: 'Il tabellone della stazione. Quando cambia qualcosa, le lettere girano.', da: 'r/3Dprinting', url: 'https://redd.it/1jeub4g' },
  { id: 'quadro', nome: 'Quadro', bg: '#0a1a17', ink: '#b9ffee', k: quadro, testo: 'Il cruscotto digitale delle auto anni Ottanta. È nato verde su nero, come la tua lente.', da: 'r/cassettefuturism', url: 'https://redd.it/1vf8lry' }
];
