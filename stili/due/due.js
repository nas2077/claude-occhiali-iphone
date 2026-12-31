// Secondo giro: altri otto stili. Usa gli attrezzi di stili.js (T, R, L, P, line, poly, G, f, status, seeded, ORA, HH, MM, DATA...).

const C = (x, y, r, fill, o = '') => `<circle cx="${x}" cy="${y}" r="${r}" fill="${fill}" ${o}/>`;
const st = (c, w, o = '') => `stroke="${c}" stroke-width="${w}" ${o}`;
const tr = (s, t) => `<g transform="${t}">${s}</g>`;
const minuti = now.getHours() * 60 + now.getMinutes();
const pt = (cx, cy, r, gradi) => [cx + r * Math.sin(gradi * Math.PI / 180), cy - r * Math.cos(gradi * Math.PI / 180)];

// ---------- 1. Cubo ----------
const faccia = { sx: (x, y) => `matrix(.866 .5 0 1 ${x} ${y})`, dx: (x, y) => `matrix(.866 -.5 0 1 ${x} ${y})`, su: (x, y) => `matrix(.866 -.5 .866 .5 ${x} ${y})` };
// Spigolo in alto a sinistra in (x,y), lato s. Le tre facce prendono il loro contenuto.
const cubo = (x, y, s, fill, edge, w, dentro = {}, rr = .08) => {
  const k = .866 * s, r = `rx="${s * rr}"`;
  return tr(R(0, 0, s, s, fill[0], `${r} ${st(edge, w)}`) + (dentro.su || ''), faccia.su(x, y)) + tr(R(0, 0, s, s, fill[1], `${r} ${st(edge, w)}`) + (dentro.sx || ''), faccia.sx(x, y)) + tr(R(0, 0, s, s, fill[2], `${r} ${st(edge, w)}`) + (dentro.dx || ''), faccia.dx(x + k, y + s / 2));
};
const cuboS = {
  phone() {
    const w = '#f4fbff', S = f('Sora', 600), s3 = f('Sora', 300);
    const mini = (x, y, n, i) => cubo(x - 29, y, 34, ['url(#q1)', 'url(#q2)', 'url(#q3)'], '#dff8ff', 1, { sx: '' }) + T(x, y + 84, n, 15, w, mid + S);
    return `<defs><linearGradient id="q1" x2="1" y2="1"><stop stop-color="#fff" stop-opacity=".85"/><stop offset="1" stop-color="#8ff0e4" stop-opacity=".45"/></linearGradient><linearGradient id="q2" x2=".6" y2="1"><stop stop-color="#4fd8ff" stop-opacity=".62"/><stop offset=".55" stop-color="#1770c9" stop-opacity=".5"/><stop offset="1" stop-color="#ffb48a" stop-opacity=".7"/></linearGradient><linearGradient id="q3" x2="1" y2="1"><stop stop-color="#ffd9c0" stop-opacity=".62"/><stop offset=".5" stop-color="#ff8f70" stop-opacity=".5"/><stop offset="1" stop-color="#36c7c0" stop-opacity=".55"/></linearGradient><radialGradient id="q0"><stop stop-color="#1c6f8f" stop-opacity=".75"/><stop offset="1" stop-color="#04070d" stop-opacity="0"/></radialGradient></defs>` +
      R(0, 0, 390, 800, '#04070d') + `<ellipse cx="195" cy="400" rx="270" ry="260" fill="url(#q0)"/>` + status(w) + T(195, 128, ORA, 64, w, mid + s3 + 'letter-spacing="-2"') + T(195, 156, DATA, 16, '#a9d6e4', mid + s3) +
      cubo(56.4, 286, 160, ['url(#q1)', 'url(#q2)', 'url(#q3)'], '#eafcff', 2, {
        su: T(80, 78, 'Strada', 29, '#06202c', mid + S) + T(80, 104, 'casa, 12 min', 15, '#06202c', mid + S), sx: T(80, 78, 'Claude', 31, w, mid + S) + T(80, 104, 'ti ascolta', 15, w, mid + S), dx: T(80, 78, 'Avvisi', 31, w, mid + S) + T(80, 104, '3 nuovi', 15, w, mid + S)
      }) +
      T(195, 566, 'Gira la rotella per girare il cubo', 14.5, '#a9d6e4', mid + s3) + mini(72, 612, 'Testi') + mini(195, 612, 'App') + mini(318, 612, 'Regola') + T(195, 752, `Collegati, carica ${CARICA}%`, 15, w, mid + s3);
  },
  lens: [
    () => cubo(16, 58, 104, [G(3), G(.01), G(.01)], G(15), 2.4, { su: tr(ico('sole', 0, 0, G(15), 2.4, 2), 'translate(52 52)'), sx: T(52, 80, HH, 76, G(15), mid + f('Sora', 600) + 'letter-spacing="-4"'), dx: T(52, 80, MM, 76, G(15), mid + f('Sora', 600) + 'letter-spacing="-4"') }) + T(232, 78, giorno, 38, G(15), f('Sora', 600)) + T(232, 112, `${now.getDate()} ${mese}`, 25, G(11), f('Sora', 300)) + cubo(232, 154, 17, [G(12), G(6), G(9)], '#000', 1) + T(274, 178, 'Palestra 18:30', 25, G(13), f('Sora', 600)),
    () => { let o = ''; const s = 34, k = s * .866, pos = [[0, 0], [1, 0], [2, 0], [3, 0], [3, 1], [3, 2], [3, 3]]; // fila di cubi che svolta
      const base = pos.map(([a, b]) => [18 + a * k + b * k, 142 - a * s / 2 + b * s / 2]); [...base.keys()].sort((a, b) => base[a][1] - base[b][1]).forEach(i => { const n = 5 + i * 1.6; o += cubo(...base[i], s, [G(n), G(n * .35), G(n * .6)], '#000', 1.4, {}, .04); });
      return o + T(312, 96, '120 m', 71, G(15), f('Sora', 600) + 'letter-spacing="-3"') + T(314, 140, 'Via Torino', 33, G(14), f('Sora', 600)) + T(314, 176, 'casa in 12 minuti', 21, G(9), f('Sora', 300)); },
    () => cubo(18, 36, 62, [G(7), G(.01), G(3)], G(14), 2, { sx: tr(ico('mic', 0, 0, G(15), 2.6, 1.6), 'translate(31 29)') }) + T(146, 58, 'Che tempo fa stasera?', 23, G(9), f('Sora', 300)) + T(144, 114, 'Piove dalle 21', 48, G(15), f('Sora', 600) + 'letter-spacing="-2"') + T(146, 158, 'Prendi la giacca.', 29, G(12), f('Sora', 300)) + Array.from({ length: 9 }, (_, i) => cubo(146 + i * 40, 180, 14, i < 3 ? [G(2), G(1), G(1.5)] : [G(15), G(6), G(10)], '#000', 1, {}, .04)).join('')
  ]
};

// ---------- 2. Fumetto ----------
const retino = (id, c, passo, r) => `<pattern id="${id}" width="${passo}" height="${passo}" patternUnits="userSpaceOnUse" patternTransform="rotate(28)"><circle cx="${passo / 2}" cy="${passo / 2}" r="${r}" fill="${c}"/></pattern>`;
const nuvola = (x, y, w, h, tail, fill, stroke, sw) => P(`M${x + w * .5} ${y} C${x + w * .9} ${y - 2} ${x + w + 4} ${y + h * .2} ${x + w} ${y + h * .55} C${x + w * .98} ${y + h * .95} ${x + w * .7} ${y + h + 2} ${x + w * .42} ${y + h} L${tail[0]} ${tail[1]} L${x + w * .26} ${y + h * .97} C${x + w * .06} ${y + h * .92} ${x - 4} ${y + h * .75} ${x} ${y + h * .45} C${x + 2} ${y + h * .12} ${x + w * .2} ${y + 1} ${x + w * .5} ${y}Z`, fill, st(stroke, sw, 'stroke-linejoin="round"'));
const raggiera = (cx, cy, r1, r2, n, c, sd) => { const q = seeded(sd); return Array.from({ length: n }, (_, i) => { const a = i / n * 360 + q() * 5, s = r1 * (1 + q() * .35), w = .5 + q() * 1.5; return poly([pt(cx, cy, s, a), pt(cx, cy, r2, a - w), pt(cx, cy, r2, a + w)], c); }).join(''); };
const fumetto = {
  phone() {
    const k = '#0b0a16', b = '#2a3be0', w = '#fff', y = '#ffd93b', B = f('Bangers'), N = f('Comic Neue', 700), vig = (id, p, s) => `<clipPath id="${id}">${poly(p, '#000')}</clipPath><g clip-path="url(#${id})">${s}</g>` + poly(p, 'none', st(k, 5, 'stroke-linejoin="round"'));
    const q = seeded(3); let case1 = ''; for (let i = 0; i < 9; i++) { const x = i * 46 - 10, h = 90 + q() * 120; case1 += R(x, 398 - h, 44, h, i % 2 ? '#151a63' : '#0f1246'); for (let j = 0; j < 7; j++) if (q() > .5) case1 += R(x + 7 + (j % 3) * 12, 398 - h + 12 + (j / 3 | 0) * 22, 7, 12, y); }
    const testa = P('M118 400 C120 356 150 344 172 338 C168 326 160 318 156 300 C148 298 146 276 152 270 C146 232 158 196 204 194 C252 192 262 232 256 270 C262 276 260 298 252 300 C248 320 240 328 238 338 C262 344 292 356 296 400Z', k) + P('M148 246 C138 214 160 180 206 180 C250 180 268 210 260 244 C250 226 238 222 222 226 C200 216 164 222 148 246Z', '#0b0a16') + line('M256 270 C262 236 254 206 226 196 M296 400 C290 366 268 350 242 342', '#6f7dff', 4);
    return `<defs>${retino('r1', '#5a69ff', 9, 2.6)}${retino('r2', k, 8, 2)}</defs>` + R(0, 0, 390, 800, w) + R(0, 0, 390, 62, w) + status(k) +
      vig('p1', [[14, 66], [376, 66], [376, 402], [14, 422]], R(0, 60, 390, 370, b) + R(0, 60, 390, 370, 'url(#r1)') + C(250, 190, 104, '#fff6cf') + case1 + testa + tr(`<g transform="scale(.52)">${occhiali(w, k, 7, '#bfe4ff')}</g>` + L(-52, -4, -34, 10, w, 4) + L(20, -4, 38, 10, w, 4), 'translate(204 262)') + R(0, 60, 130, 370, 'url(#r2)', 'opacity=".5"')) +
      R(26, 80, 152, 58, y, st(k, 4)) + T(38, 104, `${giorno},`, 17, k, N) + T(38, 126, `ore ${ORA}`, 20, k, N) + nuvola(244, 82, 120, 64, [268, 250], w, k, 4) + T(304, 110, 'Dimmi,', 19, k, mid + N) + T(304, 131, 'ti ascolto.', 19, k, mid + N) +
      vig('p2', [[14, 438], [186, 429], [172, 612], [14, 612]], R(0, 420, 200, 200, y) + poly([[70, 505], [116, 505], [230, 640], [-40, 640]], k) + poly([[91, 505], [95, 505], [106, 640], [84, 640]], w) + raggiera(93, 503, 24, 230, 46, w, 5) + poly([[70, 505], [116, 505], [230, 640], [-40, 640]], k) + poly([[91, 512], [95, 512], [104, 640], [84, 640]], w)) + T(30, 476, 'STRADA', 40, w, B + st(k, 8, 'paint-order="stroke" stroke-linejoin="round"')) + T(24, 600, '12 min', 18, w, N) +
      vig('p3', [[200, 428], [376, 418], [376, 612], [186, 612]], R(180, 410, 210, 210, '#ff5136') + R(180, 410, 210, 210, 'url(#r2)', 'opacity=".28"') + star(284, 508, 78, 50, 11, w, .1, st(k, 5, 'stroke-linejoin="round"')) + T(284, 527, 'DRIN!', 46, k, mid + B + 'transform="rotate(-9 284 510)"')) + T(366, 603, '3 avvisi', 19, w, end + N) +
      vig('p4', [[14, 628], [376, 628], [376, 782], [14, 782]], R(0, 620, 390, 170, '#0f1246') + R(0, 620, 390, 170, 'url(#r1)', 'opacity=".45"')) + nuvola(34, 640, 322, 80, [92, 748], w, k, 5) + T(196, 694, 'CHIEDI A CLAUDE', 40, k, mid + B) + [['Testi', 160], ['App', 236], ['Regola', 318]].map(([t, x]) => T(x, 766, t, 21, w, mid + N)).join('');
  },
  lens: [
    () => nuvola(14, 8, 338, 142, [56, 196], '#000', G(15), 4) + T(184, 118, ORA, 118, G(15), mid + f('Bangers')) + R(372, 20, 158, 66, G(13)) + T(384, 47, giorno + ',', 22, '#000', f('Comic Neue', 700)) + T(384, 73, `${now.getDate()} ${mese}`, 22, '#000', f('Comic Neue', 700)) + R(196, 170, 332, 40, '#000', st(G(10), 2.4)) + T(362, 197, 'Più tardi, alle 18:30: palestra', 21, G(13), mid + f('Comic Neue', 700)),
    () => raggiera(146, 106, 104, 150, 40, G(6), 9) + poly([[40, 186], [84, 78], [150, 78], [150, 28], [252, 100], [150, 172], [150, 126], [118, 126], [96, 186]], G(15), st('#000', 7, 'stroke-linejoin="round"')) + T(284, 104, '120 M!', 98, G(15), f('Bangers')) + R(286, 124, 236, 42, G(13)) + T(404, 154, 'Via Torino', 29, '#000', mid + f('Comic Neue', 700)) + T(288, 196, 'e poi 12 minuti a casa...', 20, G(9), f('Comic Neue', 700)),
    () => R(14, 10, 262, 36, G(10)) + T(145, 35, 'Che tempo fa stasera?', 22, '#000', mid + f('Comic Neue', 700)) + nuvola(16, 58, 392, 122, [70, 214], '#000', G(15), 4) + T(212, 118, 'PIOVE DALLE 21!', 53, G(15), mid + f('Bangers')) + T(212, 154, 'Prendi la giacca.', 28, G(12), mid + f('Comic Neue', 700)) + (() => { const q = seeded(41); return Array.from({ length: 24 }, (_, i) => line(`M${436 + (i % 6) * 18 + q() * 8} ${10 + (i / 6 | 0) * 46 + q() * 18}l-9 ${20 + q() * 14}`, G(8 + q() * 6), 3)).join(''); })()
  ]
};

// ---------- 3. Bestie ----------
// Tutto è fatto di quarti di cerchio: Q(x, y, r, angolo) con l'angolo pieno in alto a sinistra = 0.
const Q = (x, y, r, a, c) => P([`M${x} ${y}h${r}a${r} ${r} 0 0 1 ${-r} ${r}z`, `M${x + r} ${y}v${r}a${r} ${r} 0 0 1 ${-r} ${-r}z`, `M${x + r} ${y + r}h${-r}a${r} ${r} 0 0 1 ${r} ${-r}z`, `M${x} ${y + r}v${-r}a${r} ${r} 0 0 1 ${r} ${r}z`][a], c);
const occhio = (x, y, r, k, w, dx = 0) => C(x, y, r, w) + C(x + dx, y + r * .1, r * .52, k) + P(`M${x - r} ${y}a${r} ${r} 0 0 1 ${2 * r} 0z`, k) + C(x + dx - r * .1, y + r * .3, r * .12, w);
const gufo = (k, w, a, dx = 0) => Q(-60, -96, 36, 3, k) + Q(24, -96, 36, 2, k) + P('M-60 -20a60 60 0 0 1 120 0v70a60 60 0 0 1 -120 0z', k) + P('M-36 24a36 36 0 0 1 72 0v26a36 36 0 0 1 -72 0z', w) + [0, 1, 2].map(j => [0, 1, 2, 3].slice(j % 2, 4).map(i => P(`M${-30 + i * 18 - (j % 2 ? 9 : 0)} ${20 + j * 18}h14a7 7 0 0 1 -14 0z`, k)).join('')).join('') +
  [0, 1, 2].map(j => Q(-84, 0 + j * 24, 24, 2, k) + Q(60, 0 + j * 24, 24, 3, k)).join('') + R(-7, -36, 14, 24, w) + C(-25, -24, 27, w) + C(25, -24, 27, w) + occhio(-25, -24, 20, k, w, dx) + occhio(25, -24, 20, k, w, dx) + poly([[-9, -8], [9, -8], [0, 12]], a) + Q(-34, 108, 16, 1, a) + Q(-16, 108, 16, 0, a) + Q(2, 108, 16, 1, a) + Q(20, 108, 16, 0, a);
const lepre = (k, w) => P('M-26 -34v-36a12 12 0 0 1 24 0v36zM2 -34v-36a12 12 0 0 1 24 0v36z', k) + P('M-19 -40v-28a5 5 0 0 1 10 0v28zM9 -40v-28a5 5 0 0 1 10 0v28z', w) + P('M-34 -8a34 34 0 0 1 68 0v10a34 34 0 0 1 -68 0z', k) + occhio(-15, -8, 11, k, w) + occhio(15, -8, 11, k, w) + P('M-14 20a14 14 0 0 1 28 0z', w) + P('M-5 12h10l-5 6z', k);
const volpe = (k, w) => Q(-38, -58, 34, 3, k) + Q(4, -58, 34, 2, k) + P('M-38 -26h76v14a38 38 0 0 1 -76 0z', k) + Q(-38, -12, 34, 3, w).replace(/^/, '') + Q(4, -12, 34, 2, w) + occhio(-17, -16, 10, k, w) + occhio(17, -16, 10, k, w) + C(0, 22, 6, k);
const gallo = (k, w, a) => C(-14, -46, 10, a) + C(2, -52, 11, a) + C(18, -46, 10, a) + P('M-30 -12a30 30 0 0 1 60 0v40h-60z', k) + occhio(-6, -14, 13, k, w) + poly([[26, -14], [52, -4], [26, 4]], a) + Q(8, 4, 20, 0, a);
const rondine = (k, w) => Q(-96, 0, 56, 0, k) + Q(-60, -60, 60, 3, k).replace(k, k) + Q(-60, 0, 60, 0, k) + Q(0, -60, 60, 3, k) + Q(0, 0, 60, 0, k) + poly([[58, -14], [96, 0], [58, 14]], k) + occhio(30, -14, 11, '#000', w, 3);
const bestie = {
  phone() {
    const k = '#14122e', w = '#fff3df', a = '#ff8a2b', g = '#6d7bff', W = f('Lexend', 700), n = f('Lexend', 400);
    const tana = (x, y, col, be, t, s) => R(x, y, 169, 118, col, 'rx="0"') + Q(x + 169 - 40, y, 40, 1, g) + tr(be, `translate(${x + 122} ${y + 72}) scale(.76)`) + T(x + 12, y + 32, t, 20, k, W) + (s ? T(x + 12, y + 106, s, 13.5, k, n) : '');
    return R(0, 0, 390, 800, g) + Q(0, 62, 110, 0, '#8794ff') + Q(280, 250, 110, 2, '#8794ff') + Q(280, 62, 110, 1, '#5563ee') + Q(0, 250, 110, 3, '#5563ee') + status(k) + tr(gufo(k, w, a), 'translate(195 220) scale(1.22)') + R(0, 371, 390, 429, w) + Q(0, 332, 40, 3, w).replace(/^/, '') + Q(350, 332, 40, 2, w) + T(24, 414, ORA, 44, k, W + 'letter-spacing="-1.5"') + T(366, 398, 'collegati', 15, k, end + n) + T(366, 418, `carica ${CARICA}%`, 15, k, end + n) +
      tana(20, 434, '#ffc7a0', lepre(k, w), 'Strada', 'in bici') + tana(201, 434, '#a9e5d3', gallo(k, w, a), 'Avvisi', '3 nuovi') + tana(20, 564, '#ffe07a', volpe(k, w), 'Testi', '') + tana(201, 564, '#c9ccff', tr(rondine(k, w), 'scale(.52)'), 'App', '') + R(20, 700, 350, 66, k, 'rx="33"') + tr(gufo(w, k, a), 'translate(62 730) scale(.27)') + T(214, 741, 'Chiedi al gufo', 24, w, mid + W);
  },
  lens: [
    () => tr(gufo(G(12), '#000', G(15)), 'translate(98 106) scale(.88)') + T(206, 116, ORA, 100, G(15), f('Lexend', 700) + 'letter-spacing="-4"') + T(210, 154, DATA, 24, G(11), f('Lexend', 400)) + T(210, 190, 'Palestra alle 18:30', 22, G(9), f('Lexend', 400)),
    () => tr(rondine(G(15), G(15)), 'translate(136 104) scale(1.22)') + [40, 104, 168].map((y, i) => L(4, y, 4 + 26 + i % 2 * 12, y, G(6), 5)).join('') + T(278, 100, '120 m', 76, G(15), f('Lexend', 700) + 'letter-spacing="-3"') + T(280, 144, 'Via Torino', 34, G(14), f('Lexend', 700)) + T(280, 180, 'casa in 12 minuti', 22, G(9), f('Lexend', 400)),
    () => { const q = seeded(6); let o = ''; for (let i = 0; i < 22; i++) { const x = 6 + q() * 190, y = q() * 190; if (y < 40 || x < 22 || x > 178) o += Q(x, y, 9, 1, G(6)) + ''; } return o + tr(gufo(G(12), '#000', G(15)), 'translate(100 150) scale(.6)') + P('M14 78a86 62 0 0 1 172 0a14 12 0 0 0 -28.6 0a14 12 0 0 0 -28.6 0a14 12 0 0 0 -28.8 0a14 12 0 0 0 -28.6 0a14 12 0 0 0 -28.8 0a14 12 0 0 0 -28.6 0z', G(15)) + L(100, 78, 100, 92, G(15), 4) + T(212, 50, 'Che tempo fa stasera?', 23, G(9), f('Lexend', 400)) + T(210, 112, 'Piove dalle 21', 44, G(15), f('Lexend', 700) + 'letter-spacing="-1.8"') + T(212, 158, 'Prendi la giacca.', 30, G(12), f('Lexend', 400)); }
  ]
};

// ---------- 4. Filo ----------
const CIFRE = { 0: 'M30 100C-6 100 -6 0 30 0C66 0 66 100 30 100', 1: 'M8 26C20 18 28 10 32 0L32 100', 2: 'M6 26C6 -8 54 -8 52 26C50 56 18 70 4 100C24 94 40 102 60 99', 3: 'M6 12C16 -6 54 -4 50 24C48 44 28 46 22 46C36 46 58 52 56 74C54 104 18 106 2 88', 4: 'M44 100L44 0C36 26 16 56 0 70L60 68', 5: 'M52 1L15 2L10 45C28 34 58 42 57 70C56 104 18 106 2 90', 6: 'M46 1C18 14 3 44 3 68C3 112 58 110 58 70C58 40 14 38 4 66', 7: 'M3 4C20 -2 40 4 57 1C42 32 28 64 24 100', 8: 'M30 46C-4 40 4 0 30 0C56 0 64 40 30 46C-8 54 -4 100 30 100C64 100 68 54 30 46', 9: 'M55 34C50 64 2 60 4 30C6 -8 58 -8 56 32C55 60 46 86 26 100' };
const penna = (d, c, w, i = 0, o = '') => `<path class="penna" style="--i:${i}" pathLength="1" d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" ${o}/>`;
const oraFilo = (x, y, s, c, w, i0 = 0, gap = 78) => { let o = '', cx = x; [...ORA].forEach((ch, i) => { if (ch === ':') { o += C(cx + 4 * s, y + 34 * s, w * .95, c) + C(cx + 4 * s, y + 74 * s, w * .95, c); cx += 30 * s; return; } o += tr(penna(CIFRE[ch], c, w / s, i0 + i), `translate(${cx} ${y}) scale(${s})`); cx += gap * s; }); return o; };
const filo = {
  phone() {
    const g = '#e63a24', w = '#fff6ea', D = f('Delius');
    const voce = (y, a, b) => T(112, y, a, 31, w, D) + T(366, y, b, 17, w, end + D);
    return R(0, 0, 390, 800, g) + status(w) +
      penna('M-6 196 C30 196 40 150 66 128 C96 104 170 106 180 146 C188 190 150 218 112 212 C76 206 62 166 74 130 C92 104 160 112 178 140 C186 128 204 128 212 140 C230 108 306 102 322 132 C334 172 312 210 272 212 C232 214 206 184 212 142 C220 108 296 106 318 128 C346 148 340 190 396 190', w, 3.4) + penna('M96 176 C112 150 124 150 118 172 M250 176 C266 150 278 150 272 172', w, 2.4) +
      oraFilo(48, 254, 1, w, 4.4) + penna('M-6 392 C60 360 70 400 78 354 C100 352 250 356 340 354 C420 350 380 430 300 418 C220 404 90 396 60 440 C40 474 60 496 76 484 C92 470 66 452 54 478 C36 520 40 546 60 552 C84 558 86 528 64 532 C36 540 40 596 58 612 C82 626 90 594 66 594 C36 600 34 668 90 690 C130 706 150 700 160 716', w, 3.4, 2) +
      voce(488, 'Strada', 'casa, 12 min') + voce(556, 'Avvisi', '3 da leggere') + voce(618, 'Testi', 'pronti') +
      penna('M160 716 C166 690 200 676 222 694 C250 716 236 764 202 764 C166 764 150 726 176 702 C190 690 206 688 214 692 C260 670 330 690 396 660', w, 3.4, 3) + tr(line(icone.mic, w, 2.4), 'translate(200 724) scale(1.35)') + T(30, 742, 'App', 20, w, D) + T(262, 742, 'Chiedi a', 20, w, D) + T(262, 766, 'Claude', 20, w, D);
  },
  lens: [
    () => penna('M-4 182 C40 182 54 176 62 150 C38 132 40 92 74 84 C112 78 132 116 112 142 C92 162 60 150 60 120 M88 66 L90 44 M124 82 L142 66 M134 118 L158 120 M52 82 L38 68', G(15), 4) + oraFilo(192, 36, 1.06, G(15), 5.4, 1, 77) + penna('M62 150 C70 184 120 178 190 176 C300 172 380 182 544 172', G(8), 3, 3) + T(196, 206, DATA, 23, G(11), f('Delius')) + T(526, 206, '6°', 25, G(13), end + f('Delius')),
    () => penna('M-4 200 C40 206 70 204 84 190 C98 176 66 164 68 184 C70 206 104 196 108 150 C112 104 108 72 146 66 C176 62 190 66 232 66 M196 30 C206 48 220 58 236 66 C218 76 206 86 198 104', G(15), 7) + T(268, 94, '120 metri', 54, G(15), f('Delius')) + T(270, 140, 'Via Torino', 35, G(14), f('Delius')) + T(270, 180, 'casa in 12 minuti', 23, G(9), f('Delius')) + penna('M236 66 C262 78 238 150 262 192 C280 206 420 196 544 200', G(5), 2.6, 2),
    () => penna('M-4 196 C90 206 210 196 330 200 C400 204 392 140 398 108 C376 104 372 72 402 68 C404 34 456 26 468 56 C492 44 522 62 512 88 C530 106 510 116 494 112 C464 116 430 112 398 108', G(15), 4) + [[420, 132], [448, 142], [476, 130], [502, 144]].map(([x, y], i) => penna(`M${x} ${y} c-10 18 -8 28 0 28 c9 0 10 -10 0 -28`, G(12), 3, i + 2)).join('') + T(20, 46, 'Che tempo fa stasera?', 24, G(9), f('Delius')) + T(18, 112, 'Piove dalle 21.', 50, G(15), f('Delius')) + T(20, 162, 'Prendi la giacca.', 34, G(12), f('Delius'))
  ]
};

// ---------- 5. Anse ----------
// Linee parallele: campiono una curva morbida e la sposto lungo la normale.
const morbida = (p, n = 24) => { const o = []; for (let i = 0; i < p.length - 1; i++) { const [a, b, c, d] = [p[i - 1] || p[i], p[i], p[i + 1], p[i + 2] || p[i + 1]]; for (let k = 0; k < n; k++) { const t = k / n, h = (q) => .5 * (2 * b[q] + (c[q] - a[q]) * t + (2 * a[q] - 5 * b[q] + 4 * c[q] - d[q]) * t * t + (3 * b[q] - a[q] - 3 * c[q] + d[q]) * t * t * t); o.push([h(0), h(1)]); } } o.push(p[p.length - 1]); return o; };
const accanto = (s, off) => s.map(([x, y], i) => { const a = s[Math.max(0, i - 1)], b = s[Math.min(s.length - 1, i + 1)], dx = b[0] - a[0], dy = b[1] - a[1], l = Math.hypot(dx, dy) || 1; return [x - dy / l * off, y + dx / l * off]; });
const tracciato = s => 'M' + s.map(p => p.map(n => n.toFixed(1)).join(' ')).join('L');
const fascio = (p, cols, w) => { const s = morbida(p); return cols.map((c, i) => line(tracciato(accanto(s, (i - (cols.length - 1) / 2) * w * 1.18)), c, w)).join(''); };
const scambio = (x, y, a, len, r, fill, k, sw) => tr(R(-len / 2, -r, len, 2 * r, fill, `rx="${r}" ${st(k, sw)}`), `translate(${x} ${y}) rotate(${a})`);
const anse = {
  phone() {
    const k = '#0d1b3e', w = '#fff', o = '#ff7a1a', b = '#0b4fd6', p = '#e2226b', v = '#19a974', F = f('Figtree', 800), n = f('Figtree', 500);
    const A = [[-20, 250], [70, 196], [200, 178], [310, 232], [300, 322], [190, 350], [82, 392], [84, 486], [190, 522], [306, 560], [312, 640], [250, 700], [200, 830]];
    const ferm = (x, y, t, s, e) => T(x, y, t, 22, k, F + (e ? end : '')) + T(x, y + 20, s, 15.5, k, n + (e ? end : ''));
    return R(0, 0, 390, 800, '#a6dff0') + P('M-10 120 C80 70 180 150 270 96 C340 60 400 96 400 96 L400 640 C360 690 410 740 400 810 L-10 810 C40 720 -20 690 20 610 C50 540 -20 500 -10 420Z', w) + P('M150 262 C176 236 236 240 240 270 C240 298 178 306 156 296 C136 286 138 272 150 262Z', '#a6dff0') + status(k) + T(24, 104, 'Oggi', 40, k, F + 'letter-spacing="-1"') + T(366, 98, DATA, 16, k, end + n) +
      fascio([[400, 436], [344, 446], [286, 484], [214, 502], [130, 520], [50, 580], [70, 670], [60, 830]], [v], 11) + fascio([[-20, 330], [60, 300], [140, 214], [214, 206], [260, 190], [330, 150], [400, 176]], [p], 11) + fascio(A, [b, o], 11) +
      scambio(92, 197, 78, 42, 9, w, k, 4) + ferm(26, 150, ORA, 'adesso') + scambio(303, 282, 4, 40, 9, w, k, 4) + ferm(270, 292, 'Palestra', '18:30', 1) + scambio(84, 440, 0, 40, 9, w, k, 4) + ferm(114, 426, 'Pioggia', 'dalle 21') + scambio(310, 606, 0, 40, 9, w, k, 4) + ferm(274, 610, 'Casa', '12 min in bici', 1) +
      R(16, 672, 358, 108, w, `rx="24" ${st(k, 4)}`) + [['C', 'Claude', b, 34, 690], ['S', 'Strada', o, 206, 690], ['A', 'Avvisi', p, 34, 734], ['T', 'Testi', v, 206, 734]].map(([l, t, c, x, y]) => R(x, y, 34, 32, c, 'rx="9"') + T(x + 17, y + 23.5, l, 21, w, mid + F) + T(x + 46, y + 23, t, 20, k, F)).join('');
  },
  lens: [
    () => T(18, 112, ORA, 122, G(15), f('Figtree', 800) + 'letter-spacing="-5"') + T(524, 60, giorno, 30, G(14), end + f('Figtree', 800)) + T(524, 90, `${now.getDate()} ${mese}`, 23, G(10), end + f('Figtree', 500)) + fascio([[-10, 150], [70, 154], [170, 144], [290, 164], [410, 146], [550, 150]], [G(15), G(6)], 9) + scambio(58, 153, 90, 34, 9, '#000', G(15), 3.6) + scambio(292, 164, 90, 34, 9, '#000', G(15), 3.6) + scambio(474, 146, 90, 34, 9, '#000', G(15), 3.6) + T(58, 206, 'ora', 21, G(15), mid + f('Figtree', 800)) + T(292, 208, 'palestra 18:30', 21, G(12), mid + f('Figtree', 800)) + T(474, 204, 'casa', 21, G(12), mid + f('Figtree', 800)),
    () => fascio([[62, 240], [62, 176], [72, 112], [120, 76], [190, 70], [250, 70]], [G(5), G(15), G(5)], 13) + poly([[238, 34], [290, 70], [238, 106]], G(15)) + scambio(66, 170, 2, 62, 11, '#000', G(15), 4) + T(312, 100, '120 m', 76, G(15), f('Figtree', 800) + 'letter-spacing="-3"') + T(314, 146, 'Via Torino', 36, G(14), f('Figtree', 800)) + T(314, 182, 'casa in 12 minuti', 23, G(9), f('Figtree', 500)),
    () => T(20, 42, 'Che tempo fa stasera?', 24, G(9), f('Figtree', 500)) + T(18, 100, 'Piove dalle 21', 59, G(15), f('Figtree', 800) + 'letter-spacing="-2"') + T(20, 138, 'Prendi la giacca.', 30, G(12), f('Figtree', 500)) + fascio([[-10, 172], [90, 166], [210, 178], [330, 166], [550, 172]], [G(6)], 10) + line(tracciato(morbida([[270, 172], [330, 166], [440, 170], [550, 172]])), G(15), 10, 'stroke-dasharray="1 17"') + [[50, '18'], [160, '19'], [270, '21'], [400, '23']].map(([x, h], i) => C(x, [168, 173, 171, 168][i], 9, '#000', st(G(i > 1 ? 15 : 8), 3.6)) + T(x, 208, h, 20, G(i > 1 ? 15 : 9), mid + f('Figtree', 800))).join('')
  ]
};

// ---------- 6. Quota ----------
const rilievo = (monti, ond = 1) => (x, y) => { let h = 0; for (const [a, b, r, k, e = 1] of monti) { const dx = (x - a) / e, dy = y - b, d2 = (dx * dx + dy * dy) / (r * r), an = Math.atan2(dy, dx); h += k * Math.exp(-d2 * (1 + .22 * ond * Math.sin(an * 3 + a) + .12 * ond * Math.sin(an * 7 + b))); } return h + ond * .025 * Math.sin(x * .045 + y * .03) + ond * .018 * Math.sin(y * .07 - x * .02); };
const curve = (h, x0, y0, w, hh, lv, passo = 5) => { // marching squares, un tratto per cella
  const nx = Math.ceil(w / passo), ny = Math.ceil(hh / passo), v = []; for (let j = 0; j <= ny; j++) for (let i = 0; i <= nx; i++) v.push(h(x0 + i * passo, y0 + j * passo));
  return lv.map(l => { let d = ''; for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) { const a = v[j * (nx + 1) + i], b = v[j * (nx + 1) + i + 1], c = v[(j + 1) * (nx + 1) + i + 1], e = v[(j + 1) * (nx + 1) + i], x = x0 + i * passo, y = y0 + j * passo, p = []; if (a > l !== b > l) p.push([x + passo * (l - a) / (b - a), y]); if (b > l !== c > l) p.push([x + passo, y + passo * (l - b) / (c - b)]); if (e > l !== c > l) p.push([x + passo * (l - e) / (c - e), y + passo]); if (a > l !== e > l) p.push([x, y + passo * (l - a) / (e - a)]); for (let k = 0; k + 1 < p.length; k += 2) d += `M${p[k][0].toFixed(1)} ${p[k][1].toFixed(1)}L${p[k + 1][0].toFixed(1)} ${p[k + 1][1].toFixed(1)}`; } return d; });
};
let mappaQ;
const quota = {
  phone() {
    const k = '#123a45', w = '#fff', F = f('Overpass', 700), n = f('Overpass', 400);
    const H = rilievo([[118, 214, 96, 1], [292, 348, 78, .86], [96, 438, 70, .66], [330, 120, 60, .5], [214, 520, 60, .3]]), cols = ['#2f9ea0', '#58b7ae', '#8fd0b8', '#ffe0c2', '#ffc9a6', '#ffae8c', '#fb8f78', '#ee6f68', '#d9505a', '#fff1e4'];
    if (!mappaQ) { const s = 2.5, c = document.createElement('canvas'); c.width = 390 * s; c.height = 600 * s; const x = c.getContext('2d'), im = x.createImageData(c.width, c.height), rgb = cols.map(h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16))); for (let j = 0; j < c.height; j++) for (let i = 0; i < c.width; i++) { const h = H(i / s, j / s), t = Math.max(0, Math.min(9, Math.floor(h * 9.4 + .4))), q = rgb[t], o = (j * c.width + i) * 4, ombra = H(i / s - 3, j / s - 4) * 9.4 + .4 > t + 1 ? .86 : 1; im.data[o] = q[0] * ombra; im.data[o + 1] = q[1] * ombra; im.data[o + 2] = q[2] * ombra; im.data[o + 3] = 255; } x.putImageData(im, 0, 0); mappaQ = c.toDataURL('image/jpeg', .9); }
    const lv = curve(H, 0, 0, 390, 600, Array.from({ length: 22 }, (_, i) => .06 + i * .045));
    const cima = (x, y, t, s, e) => poly([[x - 7, y + 5], [x + 7, y + 5], [x, y - 8]], k) + T(x + (e ? -14 : 14), y - 1, t, 23, k, F + (e ? end : '')) + T(x + (e ? -14 : 14), y + 18, s, 14.5, k, n + (e ? end : ''));
    return R(0, 0, 390, 800, '#2f9ea0') + `<image href="${mappaQ}" width="390" height="600" preserveAspectRatio="none"/>` + lv.map((d, i) => P(d, 'none', st(k, i % 5 ? .55 : 1.3, 'opacity=".55"'))).join('') + status(k) +
      line('M40 560 C70 520 176 520 190 470 C202 420 170 390 194 350 C214 322 250 334 276 346', w, 5, 'stroke-dasharray="1 11"') + C(40, 560, 8, w, st(k, 3)) + cima(104, 206, 'Claude', 'ti ascolta') + cima(290, 344, 'Casa', '12 min') + cima(86, 432, 'Avvisi', '3 nuovi') + cima(322, 124, 'Testi', '', 1) +
      R(0, 584, 390, 216, '#fff1e4') + P('M0 586 C60 560 120 600 200 578 C280 558 330 594 390 572 L390 620 L0 620Z', '#fff1e4') + T(24, 654, ORA, 60, k, F + 'letter-spacing="-2"') + T(366, 630, giorno, 18, k, end + F) + T(366, 652, `${now.getDate()} ${mese}`, 18, k, end + n) + R(24, 676, 342, 58, '#ee6f68', 'rx="16"') + T(195, 713, 'Parti da qui', 24, w, mid + F) + T(24, 772, 'App', 19, k, F) + T(195, 772, `Carica ${CARICA}%`, 19, k, mid + n) + T(366, 772, 'Regola', 19, k, end + F);
  },
  lens: [
    () => { const H = rilievo([[430, 96, 70, 1, 1.3], [300, 190, 50, .4, 1.6]]); return curve(H, 250, 0, 290, 220, Array.from({ length: 11 }, (_, i) => .1 + i * .085), 4).map((d, i) => P(d, 'none', st(G(3 + i * .9), i % 4 ? 1.5 : 2.6))).join('') + R(8, 24, 296, 104, '#000', 'opacity=".9"') + T(14, 116, ORA, 112, G(15), f('Overpass', 700) + 'letter-spacing="-5"') + T(18, 156, DATA, 24, G(12), f('Overpass', 700)) + T(18, 190, 'Palestra alle 18:30', 22, G(9), f('Overpass', 400)) + poly([[430, 88], [440, 106], [420, 106]], G(15)) + T(430, 82, '6°', 27, G(15), mid + f('Overpass', 700)); },
    () => { const H = rilievo([[70, 70, 46, .9, 1.2], [214, 160, 48, .9, 1.2]]); return curve(H, 0, 0, 280, 220, Array.from({ length: 7 }, (_, i) => .12 + i * .12), 4).map(d => P(d, 'none', st(G(4.5), 1.4))).join('') + line('M52 214 C70 170 116 168 132 130 C146 96 170 88 222 88', '#000', 20) + line('M52 214 C70 170 116 168 132 130 C146 96 170 88 222 88', G(15), 9) + line('M198 56 L232 88 L198 120', G(15), 9) + T(290, 100, '120 m', 78, G(15), f('Overpass', 700) + 'letter-spacing="-3"') + T(292, 146, 'Via Torino', 36, G(14), f('Overpass', 700)) + T(292, 182, 'casa in 12 minuti', 23, G(9), f('Overpass', 400)); },
    () => { const H = rilievo([[446, 90, 60, 1, 1.2], [350, 200, 46, .45, 1.8]], 1.5); return curve(H, 330, 0, 210, 220, Array.from({ length: 8 }, (_, i) => .16 + i * .11), 4).map((d, i) => P(d, 'none', st(G(4 + i), 1.8))).join('') + T(446, 104, 'pioggia', 23, G(15), mid + f('Overpass', 700) + st('#000', 8, 'paint-order="stroke"')) + T(18, 44, 'Che tempo fa stasera?', 24, G(9), f('Overpass', 400)) + T(16, 108, 'Piove dalle 21', 52, G(15), f('Overpass', 700) + 'letter-spacing="-2"') + T(18, 156, 'Prendi la giacca.', 33, G(12), f('Overpass', 400)); }
  ]
};

// ---------- 7. Cronografo ----------
const guilloche = (cx, cy, r0, r1, passo, n, amp, c, w) => { let o = ''; for (let r = r0; r < r1; r += passo) { let d = ''; for (let i = 0; i <= 240; i++) { const a = i * 1.5, q = r + amp * (r / r1) * (2 * Math.abs(Math.sin(a * n / 2 * Math.PI / 180)) - 1); d += (i ? 'L' : 'M') + pt(cx, cy, q, a).map(v => v.toFixed(1)).join(' '); } o += d; } return P(o, 'none', st(c, w)); };
const tacche = (cx, cy, r, n, l, c, w, da = 0, a = 360) => Array.from({ length: n }, (_, i) => { const g = da + (a - da) * i / n; return L(...pt(cx, cy, r, g), ...pt(cx, cy, r - l, g), c, w); }).join('');
const lancia = (cx, cy, len, g, c, w, cuore) => tr(poly([[-w * .5, 14], [w * .5, 14], [w, -len * .55], [0, -len], [-w, -len * .55]], c) + (cuore ? poly([[-w * .2, -len * .2], [w * .2, -len * .2], [w * .45, -len * .55], [0, -len * .86], [-w * .45, -len * .55]], cuore) : ''), `translate(${cx} ${cy}) rotate(${g})`);
const gOre = (now.getHours() % 12) * 30 + now.getMinutes() / 2, gMin = now.getMinutes() * 6;
const cronografo = {
  phone() {
    const k = '#17120f', o = '#d68a5c', J = f('Jost', 500), j4 = f('Jost', 400), w = '#fff7ee', cx = 195, cy = 282;
    const conta = (x, y, r, q, t) => C(x, y, r + 2, '#8f4f2d') + C(x, y, r, 'url(#ra)') + Array.from({ length: 9 }, (_, i) => C(x, y, r - 3 - i * 4, 'none', st('#a9623b', .8))).join('') + tacche(x, y, r - 2, 24, 5, k, 1.1) + tacche(x, y, r - 2, 4, 8, k, 2) + T(x, y + r * .55, t, 11.5, k, mid + J) + lancia(x, y, r - 9, q, k, 2.4) + C(x, y, 4, k);
    const tasto = (y, h, t, s) => R(24, y, 342, h, 'url(#ac)', 'rx="10"') + R(24, y, 342, h, 'none', `rx="10" ${st('#7d828c', 1)}`) + T(44, y + h / 2 + 8, t, 23, k, J) + T(346, y + h / 2 + 7, s, 17, '#4a4038', end + j4);
    return `<defs><radialGradient id="ra" cx=".4" cy=".3"><stop stop-color="#f3b78d"/><stop offset=".6" stop-color="${o}"/><stop offset="1" stop-color="#b0633a"/></radialGradient><linearGradient id="ac" x2="0" y2="1"><stop stop-color="#f3f1ee"/><stop offset=".5" stop-color="#cfccc8"/><stop offset="1" stop-color="#e6e3df"/></linearGradient><linearGradient id="lu" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#fff"/><stop offset=".45" stop-color="#85888e"/><stop offset=".6" stop-color="#e9ebee"/><stop offset="1" stop-color="#6c7077"/></linearGradient></defs>` + R(0, 0, 390, 800, '#221a16') + status(w) +
      R(352, 262, 38, 40, 'url(#lu)', 'rx="6"') + Array.from({ length: 6 }, (_, i) => R(354, 266 + i * 6, 36, 2, '#4d5056')).join('') + tr(R(0, -13, 34, 26, 'url(#lu)', 'rx="5"'), 'translate(338 178) rotate(-36)') + tr(R(0, -13, 34, 26, 'url(#lu)', 'rx="5"'), 'translate(338 386) rotate(36)') +
      C(cx, cy, 178, 'url(#lu)') + C(cx, cy, 164, '#3b2a21') + C(cx, cy, 160, 'url(#ra)') + guilloche(cx, cy, 8, 158, 3.4, 12, 7, '#a05a34', .9) + tacche(cx, cy, 157, 60, 7, k, 1.2) + tacche(cx, cy, 157, 12, 15, w, 5) +
      [[12, 0], [1, 30], [2, 60], [4, 120], [5, 150], [7, 210], [8, 240], [10, 300], [11, 330]].map(([n, g]) => { const [x, y] = pt(cx, cy, 124, g); return T(x, y + 11, n, 31, k, mid + J); }).join('') + conta(195, 214, 32, CARICA * 3.6, 'carica') + conta(127, 282, 32, 60, 'segnale') + conta(195, 350, 32, 90, 'avvisi') + R(262, 268, 72, 28, k, 'rx="3"') + T(298, 289, `${giorno.slice(0, 3)} ${now.getDate()}`, 19, w, mid + J) +
      lancia(cx, cy, 88, gOre, k, 8, w) + lancia(cx, cy, 136, gMin, k, 7, w) + C(cx, cy, 10, k) + C(cx, cy, 4, o) +
      tasto(490, 56, 'Claude', 'doppio clic') + tasto(556, 56, 'Strada', 'casa, 12 min') + tasto(622, 56, 'Avvisi', '3 nuovi') + tasto(688, 56, 'Testi', 'teleprompter') + T(195, 774, 'App e regole', 18, '#e8b592', mid + J);
  },
  lens: [
    () => C(112, 110, 102, 'none', st(G(15), 3)) + guilloche(112, 110, 22, 76, 7, 12, 6, G(4), 1.3) + tacche(112, 110, 98, 60, 5, G(8), 1.4) + tacche(112, 110, 98, 12, 14, G(15), 4) + lancia(112, 110, 56, gOre, G(15), 6, '#000') + lancia(112, 110, 82, gMin, G(15), 5, '#000') + C(112, 110, 7, G(15)) + T(238, 104, ORA, 88, G(15), f('Jost', 500) + 'letter-spacing="-2"') + T(242, 144, DATA, 25, G(12), f('Jost', 500)) + C(256, 180, 16, 'none', st(G(10), 2)) + tacche(256, 180, 14, 12, 4, G(8), 1.4) + lancia(256, 180, 12, 195, G(15), 1.6) + T(284, 188, 'Palestra 18:30', 24, G(10), f('Jost', 400)),
    () => tacche(140, 176, 132, 60, 11, G(7), 2, -90, 90) + tacche(140, 176, 132, 12, 22, G(15), 4, -90, 90.01) + L(8, 176, 30, 176, G(15), 4) + L(250, 176, 272, 176, G(15), 4) + line('M58 176A82 82 0 0 1 222 176', G(5), 1.8) + lancia(140, 176, 112, 62, G(15), 12, '#000') + C(140, 176, 14, G(15)) + T(140, 212, 'a destra', 23, G(12), mid + f('Jost', 500)) + T(316, 100, '120 m', 76, G(15), f('Jost', 500) + 'letter-spacing="-2"') + T(318, 146, 'Via Torino', 37, G(14), f('Jost', 500)) + T(318, 182, 'casa in 12 minuti', 24, G(9), f('Jost', 400)),
    () => { const [x1, y1] = pt(440, 110, 74, 270), [x2, y2] = pt(440, 110, 74, 0); return P(`M440 110L${x1} ${y1}A74 74 0 0 1 ${x2} ${y2}Z`, G(8)) + C(440, 110, 88, 'none', st(G(15), 3)) + tacche(440, 110, 84, 12, 12, G(15), 3) + tacche(440, 110, 84, 60, 5, G(7), 1.4) + lancia(440, 110, 70, 270, G(15), 5, '#000') + C(440, 110, 7, G(15)) + T(20, 46, 'Che tempo fa stasera?', 25, G(9), f('Jost', 400)) + T(18, 108, 'Piove dalle 21', 53, G(15), f('Jost', 500) + 'letter-spacing="-1"') + T(20, 156, 'Prendi la giacca.', 34, G(12), f('Jost', 400)); }
  ]
};

// ---------- 8. Vento ----------
const giro = Math.max(0, Math.min(1, (minuti - 480) / 525)); // dalle 8 alle 16:45, il giorno d'inverno
const soffio = (x, y, s, c, w) => tr(line('M0 0H70c18 0 18-26 2-26c-10 0-14 8-10 14M-16 16H104c22 0 22 30 2 30c-12 0-16-10-10-16M10 32H56c14 0 14 20 2 20', c, w / s), `translate(${x} ${y}) scale(${s})`);
const vento = {
  phone() {
    const k = '#1f3346', s = '#ff8f1f', a = f('Mulish', 200), n = f('Mulish', 400), A = pt(195, 372, 160, -90 + 180 * giro);
    const voce = (y, t, d, i) => tr(line(icone[i], k, 1.5), `translate(42 ${y - 7}) scale(.95)`) + T(74, y, t, 22, k, n) + T(362, y, d, 17, '#5c7489', end + n) + L(28, y + 23, 362, y + 23, k, .6, 'opacity=".3"');
    return `<defs><linearGradient id="ci" x2="0" y2="1"><stop stop-color="#a9d4f2"/><stop offset=".5" stop-color="#ffe9d2"/><stop offset=".62" stop-color="#fff"/></linearGradient><radialGradient id="so"><stop stop-color="#ffb35c" stop-opacity=".75"/><stop offset="1" stop-color="#ffb35c" stop-opacity="0"/></radialGradient></defs>` + R(0, 0, 390, 800, 'url(#ci)') + status(k) + T(195, 108, DATA, 18, k, mid + n) + line('M35 372A160 160 0 0 1 355 372', k, 1.2, 'stroke-dasharray="1 7"') + line(`M35 372A160 160 0 0 1 ${A[0]} ${A[1]}`, k, 1.6) + L(20, 372, 370, 372, k, .8) + C(...A, 46, 'url(#so)') + C(...A, 11, s) + T(195, 342, ORA, 78, k, mid + a + 'letter-spacing="-3"') + T(20, 396, 'alba', 14.5, k, '' + n) + T(370, 396, 'tramonto', 14.5, k, end + n) +
      T(195, 430, '6 gradi, sereno fino alle 21', 18, k, mid + n) + voce(498, 'Strada', 'casa, 12 min', 'via') + voce(550, 'Avvisi', '3 nuovi', 'avv') + voce(602, 'Testi', 'pronti', 'testo') + voce(654, 'App', '6', 'app') + C(195, 728, 38, '#fff', st(k, 1.2)) + tr(line(icone.mic, s, 1.8), 'translate(195 726) scale(1.3)') + T(56, 734, `${CARICA}%`, 18, k, mid + n) + T(334, 734, 'Regola', 18, k, mid + n);
  },
  lens: [
    () => { const B = pt(270, 172, 160, -90 + 180 * giro), e = 'stroke-dasharray="1 8"'; return line('M44 172C44 -46 496 -46 496 172', G(7), 2.6, e) + L(10, 172, 530, 172, G(6), 1.6) + (() => { const t = giro, u = 1 - t, x = u ** 3 * 44 + 3 * u * u * t * 44 + 3 * u * t * t * 496 + t ** 3 * 496, y = u ** 3 * 172 - 3 * u * u * t * 46 - 3 * u * t * t * 46 + t ** 3 * 172; return C(x, y, 19, '#000') + C(x, y, 11, G(15)) + tacche(x, y, 23, 8, 6, G(12), 2.4); })() + T(270, 152, ORA, 104, G(15), mid + f('Mulish', 300) + 'letter-spacing="-4"') + T(14, 204, DATA, 23, G(12), f('Mulish', 400)) + T(526, 204, 'Palestra 18:30', 23, G(12), end + f('Mulish', 400)); },
    () => line('M34 206C34 120 60 84 214 84', G(15), 4.5) + line('M178 50L216 84L178 118', G(15), 4.5) + line('M66 206C66 150 90 118 170 116M4 206C4 90 60 52 150 52', G(5), 2) + T(262, 104, '120 m', 88, G(15), f('Mulish', 300) + 'letter-spacing="-4"') + T(266, 148, 'Via Torino', 34, G(14), f('Mulish', 400)) + T(266, 184, 'casa in 12 minuti', 23, G(9), f('Mulish', 400)),
    () => T(16, 42, 'Che tempo fa stasera?', 24, G(9), f('Mulish', 400)) + T(12, 112, 'Piove dalle 21', 62, G(15), f('Mulish', 300) + 'letter-spacing="-2.4"') + T(16, 162, 'Prendi la giacca.', 32, G(12), f('Mulish', 400)) + soffio(424, 64, .82, G(14), 3.6) + Array.from({ length: 9 }, (_, i) => line(`M${418 + i * 13} ${132 + (i % 3) * 16}l-6 26`, G(i % 2 ? 8 : 13), 2.6)).join('') + L(16, 192, 524, 192, G(5), 1.6) + L(300, 192, 524, 192, G(15), 4)
  ]
};

const STILI2 = [
  { id: 'fumetto', nome: 'Fumetto', bg: '#ffffff', ink: '#0b0a16', k: fumetto, testo: 'Una pagina di fumetto noir. Claude ti risponde dentro le nuvolette.', da: 'r/IndieDev', url: 'https://redd.it/1g9x37a' },
  { id: 'cubo', nome: 'Cubo', bg: '#04070d', ink: '#f4fbff', k: cuboS, testo: 'Un cubo di vetro che gira con la rotella, come i menu delle console del 2000.', da: 'r/y2kaesthetic', url: 'https://redd.it/1qw3lpm' },
  { id: 'vento', nome: 'Vento', bg: '#e4f1fa', ink: '#1f3346', k: vento, testo: 'Leggerissimo, quasi vuoto. Il sole si sposta sull\'arco insieme alla giornata.', da: 'r/iosapps', url: 'https://redd.it/1w6baok' },
  { id: 'cronografo', nome: 'Cronografo', bg: '#221a16', ink: '#fff7ee', k: cronografo, testo: 'Un orologio di rame inciso. Batteria, segnale e avvisi sono i tre quadranti piccoli.', da: 'r/Watches', url: 'https://redd.it/10mjqe3' },
  { id: 'bestie', nome: 'Bestie', bg: '#6d7bff', ink: '#14122e', k: bestie, testo: 'Animali fatti solo di quarti di cerchio. Il gufo con gli occhiali è Claude, e se piove apre l\'ombrello.', da: 'r/graphic_design', url: 'https://redd.it/is1ms9' },
  { id: 'quota', nome: 'Quota', bg: '#2f9ea0', ink: '#ffffff', k: quota, testo: 'Una mappa di montagna: ogni cosa che puoi fare è una cima.', da: 'r/MapPorn', url: 'https://redd.it/m92h24' },
  { id: 'filo', nome: 'Filo', bg: '#e63a24', ink: '#fff6ea', k: filo, testo: 'Una riga sola che disegna tutto: l\'ora, la svolta, la nuvola. Si traccia davanti ai tuoi occhi.', da: 'r/Design', url: 'https://redd.it/gdji0n' },
  { id: 'anse', nome: 'Anse', bg: '#a6dff0', ink: '#0d1b3e', k: anse, testo: 'La tua giornata come una metropolitana, con le fermate al posto degli impegni.', da: 'r/TransitDiagrams', url: 'https://redd.it/1wu4yk6' }
];
