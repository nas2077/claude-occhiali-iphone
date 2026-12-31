'use strict';
const $ = (s, e = document) => e.querySelector(s), $$ = (s, e = document) => [...e.querySelectorAll(s)];
const fermo = matchMedia('(prefers-reduced-motion:reduce)').matches;
const I = {
  occhiali: '<path d="M2.500 9.500h1.200M20.300 9.500h1.200M10.300 10.600c1-.8 2.400-.8 3.400 0"/><path d="M4 8.700c1.900-.7 4.200-.7 6 0 .4 3-.3 5.800-3 5.800S3.500 11.700 4 8.700ZM14 8.700c1.900-.7 4.200-.7 6 0 .4 3-.3 5.800-3 5.800s-3.400-2.800-3-5.800Z"/>',
  strada: '<path d="m20.500 3.500-7 17-2.700-7.300L3.500 10.500l17-7Z"/>',
  claude: '<path d="M3 10.500v3M7.500 7v10M12 3.500v17M16.500 7.500v9M21 10.500v3"/>',
  testi: '<path d="M4 6h16M4 12h16M4 18h9"/>',
  regola: '<path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.600"/><circle cx="8" cy="17" r="2.600"/>',
  campana: '<path d="M6 10a6 6 0 0 1 12 0c0 4.500 1.800 6 1.800 6H4.200S6 14.500 6 10ZM10 19.500a2.200 2.200 0 0 0 4 0"/>',
  avanti: '<path d="m9 5.500 6.500 6.500L9 18.500"/>', dietro: '<path d="M15 5.500 8.500 12l6.500 6.500"/>', freccia: '<path d="M4 12h15.500M13.500 6l6 6-6 6"/>',
  sx: '<path d="M19 20v-5.500a5 5 0 0 0-5-5H4.500M10 4 4.500 9.500 10 15"/>', dx: '<path d="M5 20v-5.500a5 5 0 0 1 5-5h9.500M14 4l5.500 5.500L14 15"/>', dritto: '<path d="M12 20.500V4M6 10l6-6 6 6"/>', arrivo: '<path d="M12 21s-6.500-6-6.500-11.200a6.500 6.500 0 0 1 13 0C18.500 15 12 21 12 21Z"/><circle cx="12" cy="9.800" r="2.300"/>',
  bici: '<circle cx="5.800" cy="16" r="3.600"/><circle cx="18.200" cy="16" r="3.600"/><path d="M5.800 16 9 9.500h6l3.200 6.500M9 9.500l3.300 6.500L15 9.500 14.200 7H16.500M7.500 7.500h3"/>',
  piedi: '<circle cx="13" cy="4" r="1.700"/><path d="M13.500 21 12 15.500l-2.500-2.300.8-5.200L7 10v3M9.500 15.500 7.500 21M13 8.500l2 2.500 2.500.8"/>', auto: '<path d="M4 16.500v-4l2-5.200A2 2 0 0 1 7.900 6h8.200A2 2 0 0 1 18 7.300l2 5.200v4M4 12.500h16M3.500 12.500v6h2.800v-2h11.400v2h2.800v-6"/>',
  play: '<path class="p" d="M8 5.200c0-.8.900-1.300 1.600-.8l9.600 6.700c.6.400.6 1.300 0 1.700l-9.600 6.700c-.7.500-1.600 0-1.600-.8V5.200Z"/>', pausa: '<rect class="p" x="6.500" y="5" width="3.800" height="14" rx="1.200"/><rect class="p" x="13.700" y="5" width="3.800" height="14" rx="1.200"/>',
  prima: '<path class="p" d="M19 6.500v11L11.500 12 19 6.500ZM11.500 6.500v11L4 12l7.500-5.500Z"/>', dopo: '<path class="p" d="M5 6.500v11l7.500-5.500L5 6.500ZM12.500 6.500v11L20 12l-7.500-5.500Z"/>', meno: '<path d="M6 12h12"/>', piu: '<path d="M6 12h12M12 6v12"/>',
  pacco: '<path d="M4 8l8-4 8 4v8l-8 4-8-4V8ZM4 8l8 4 8-4M12 12v8"/>', busta: '<path d="M20.500 11.500c0 4-3.800 7-8.500 7-1.200 0-2.300-.2-3.300-.5L4 19.500l1.200-3.600a6.500 6.500 0 0 1-1.700-4.400c0-4 3.800-7 8.500-7s8.500 3 8.500 7Z"/>', orologio: '<circle cx="12" cy="12" r="8.500"/><path d="M12 7.500V12l3 2"/>'
};
const ico = n => `<svg class="i" viewBox="0 0 24 24" aria-hidden="true">${I[n]}</svg>`;
const tacche = (n, piene, segno = -1) => `<div class="tacche" aria-hidden="true">${Array.from({ length: n }, (_, i) => `<i class="${i === segno ? 'q' : i < piene ? 'p' : ''}" style="--n:${i}"></i>`).join('')}</div>`;
const due = n => String(n).padStart(2, '0'), ora = (d = new Date()) => due(d.getHours()) + ':' + due(d.getMinutes());
const giorno = () => new Date().toLocaleDateString('it-IT', { weekday: 'long', day: 'numeric', month: 'long' });
const parole = (t, da = 0) => t.split(' ').map((p, i) => `<span class="w" style="--n:${i + da}">${p}</span>`).join(' ');

/* ---------- la lente ---------- */
const hud = $('#hud'); let quadroOra = '';
function lente(nome, html) {
  $$('.quadro', hud).forEach(q => { q.classList.add('esce'); setTimeout(() => q.remove(), 230); });
  quadroOra = nome; if (!html) return;
  const q = document.createElement('div'); q.className = 'quadro'; q.dataset.q = nome; q.innerHTML = html; hud.append(q); return q;
}
function lenteOra() {
  const d = new Date(), t = Math.round((d.getHours() * 60 + d.getMinutes()) / 1440 * 47);
  lente('ora', `<div class="fra"><div class="g" data-ora style="font-size:138px;margin-left:-6px">${ora()}</div><div style="text-align:right;padding-top:10px"><div style="font-size:42px;line-height:1">6°</div><div class="f">sereno</div></div></div>
  <div class="fra" style="margin:16px 0 10px"><span>${giorno()}</span><span class="f">18:30 palestra</span></div>${tacche(48, t, t)}`);
}
const avvisi = [
  { i: 'busta', n: 'Mamma', o: '09:12', t: 'Passi a cena stasera?' },
  { i: 'orologio', n: 'Palestra', o: '18:30', t: 'Oggi alle 18:30, gambe.' },
  { i: 'pacco', n: 'Pacco', o: '08:40', t: 'In consegna entro le 13.' }];
function lenteAvviso(a) {
  lente('avviso', `<div class="fila" style="font-size:30px;padding-top:12px">${ico(a.i).replace('class="i"', 'class="i" style="width:38px;height:38px"')}<span>${a.n}</span><span class="f" style="margin-left:auto;font-size:24px">${a.o}</span></div><div style="font-size:48px;line-height:1.1;margin-top:24px;letter-spacing:-.035em">${parole(a.t, 2)}</div>`);
}

/* ---------- le pagine ---------- */
const riga = (i, n, s, va) => `<button class="riga" data-va="${va}">${ico(i)}${n}<span>${s}</span>${ico('avanti')}</button>`;
const inter = (id, n, su) => `<label class="riga l0">${n}<input class="inter" type="checkbox" role="switch" id="${id}" ${su ? 'checked' : ''}></label>`;
const V = {
  inizio: `<img class="eroe solo-c" src="foto/eroe-chiaro.webp" alt="I tuoi occhiali"><img class="eroe solo-s" src="foto/eroe-scuro.webp" alt="I tuoi occhiali"><h1>Tutto davanti<br>agli occhi.</h1><div class="giu"><button class="pill" id="collega"><span>Collega</span>${ico('freccia')}</button></div>`,
  casa: `<div class="testa"><button class="tondo" data-va="regola" aria-label="Regola">${ico('occhiali')}</button><button class="tondo" data-va="avvisi" aria-label="Avvisi, 3 nuovi">${ico('campana')}<b></b></button></div>
    <div class="carica"><strong>82<small>%</small></strong><span class="verde">Collegati</span></div>${tacche(56, 46, 46)}
    <div class="gira" id="gira" role="img" aria-label="I tuoi occhiali, trascina per girarli"><canvas width="1100" height="538"></canvas></div>
    <div class="card"><div class="maniglia"></div>${riga('claude', 'Claude', 'doppio clic', 'claude')}${riga('strada', 'Strada', 'Via Carroccio', 'strada')}${riga('testi', 'Testi', '2 pronti', 'testi')}${riga('campana', 'Avvisi', '3 nuovi', 'avvisi')}</div>`,
  strada: `<div class="prosp" id="prosp"></div><div class="io" id="io">${ico('strada').replace('class="i"', 'class="i" style="rotate:-45deg"')}</div><div class="velo"></div>
    <div class="sopra card vetro" id="sopra"></div><div class="sotto card vetro" id="sotto"></div>`,
  claude: `<div class="onda" id="onda" aria-hidden="true">${'<i></i>'.repeat(41)}</div><div class="detto" id="detto" aria-live="polite"></div>
    <div class="card" style="margin-top:18px">${['Che tempo fa stasera?', 'Portami in Via Carroccio', 'Che avvisi ho?'].map((d, i) => `<button class="riga l0" data-dom="${i}">${d}<span></span>${ico('avanti')}</button>`).join('')}</div>`,
  testi: `<h1>Testi</h1><div class="linguette" id="linguette"></div><div class="leggio" id="leggio"><div></div></div>
    <div class="card comandi"><div class="tasti"><button id="t-meno" aria-label="Più lento">${ico('meno')}</button><button id="t-prima" aria-label="Riga prima">${ico('prima')}</button><button class="play" id="t-play" aria-label="Avvia"></button><button id="t-dopo" aria-label="Riga dopo">${ico('dopo')}</button><button id="t-piu" aria-label="Più veloce">${ico('piu')}</button></div>
    <input type="range" id="t-vel" min="60" max="220" step="10" value="120" aria-label="Velocità"><div class="fra dim" style="font-size:15px;padding-top:4px"><span>Velocità</span><span id="t-dice"></span></div></div>`,
  regola: `<h1>Regola</h1><div class="card luce"><img class="solo-c" src="foto/g08.webp" alt=""><img class="solo-s" src="foto/s08.webp" alt=""><div><b>Luce</b><p class="dim" id="l-dice">80%</p></div><input type="range" id="lum" min="35" max="100" value="80" aria-label="Luce della lente"></div>
    <div class="card">${inter('i-voce', 'Solo la mia voce', 1)}${inter('i-avv', 'Avvisi sulla lente', 1)}${inter('i-scuro', 'Aspetto scuro', 0)}</div>
    <div class="card"><label class="riga l0">Per chiamarlo<input type="text" id="frase" value="Ehi Claude" maxlength="18" autocomplete="off"></label></div>
    <div class="card">${[['Gira', 'ti muovi'], ['Clic', 'apri'], ['Doppio clic', 'Claude'], ['Tieni premuto', 'torni all’ora']].map(r => `<div class="riga l0">${r[0]}<span>${r[1]}</span></div>`).join('')}</div>
    <div class="card"><div class="riga l0">Modello<span>RayNeo iO</span></div><div class="riga l0">Peso<span>33 g</span></div></div>`,
  avvisi: `<div class="testa"><button class="tondo" data-va="casa" aria-label="Indietro">${ico('dietro')}</button></div><h1>Avvisi</h1>${avvisi.map((a, i) => `<button class="avviso" data-avv="${i}" aria-pressed="false"><div>${ico(a.i)}${a.n}<span>${a.o}</span></div><p>${a.t}</p></button>`).join('')}`
};
$('#viste').innerHTML = Object.entries(V).map(([k, h]) => `<section class="vista" id="v-${k}">${h}</section>`).join('');
const linguette = ['casa', 'strada', 'claude', 'testi', 'regola'];
$('#barra').innerHTML = [['occhiali', 'Occhiali'], ['strada', 'Strada'], ['claude', 'Claude'], ['testi', 'Testi'], ['regola', 'Regola']].map(([i, n], k) => `<button data-va="${linguette[k]}" aria-label="${n}">${ico(i)}</button>`).join('');
let qui = '';
function vai(v) {
  if (v === qui) return; const prima = qui; qui = v;
  $$('.vista').forEach(e => { const su = e.id === 'v-' + v; e.classList.toggle('su', su); e.inert = !su; });
  const k = linguette.indexOf(v === 'avvisi' ? 'casa' : v); $('#barra').classList.toggle('via', k < 0); $('#barra').inert = k < 0; if (k >= 0) $('#barra').style.setProperty('--k', k);
  $$('#barra button').forEach((b, i) => i === k ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current'));
  if (prima === 'testi') T.ferma(); if (prima === 'strada' && !S.via) 0; if (prima === 'claude') C.zitto();
  if (v === 'inizio') lente('');
  if (v === 'casa') { S.via || lenteOra(); prima === 'inizio' && giraDa(-1); }
  if (v === 'regola') S.via || lenteOra();
  if (v === 'strada') { S.via || lenteMeta(); S.guarda(); }
  if (v === 'claude') C.apri(); if (v === 'testi') T.apri();
  if (v === 'avvisi') { $$('.avviso').forEach(b => b.setAttribute('aria-pressed', 'false')); S.via || lenteOra(); }
}
document.addEventListener('click', e => {
  const b = e.target.closest('button'); if (!b) return;
  if (b.dataset.va) vai(b.dataset.va);
  if (b.dataset.dom) C.chiedi(+b.dataset.dom);
  if (b.dataset.temaV) tema(b.dataset.temaV);
  if (b.dataset.avv) { const su = b.getAttribute('aria-pressed') !== 'true'; $$('.avviso').forEach(x => x.setAttribute('aria-pressed', 'false')); b.setAttribute('aria-pressed', su); if (S.via) return; su && $('#i-avv').checked ? lenteAvviso(avvisi[b.dataset.avv]) : lenteOra(); }
});
$('#collega').onclick = e => {
  const b = e.currentTarget; if (b.dataset.su) return; b.dataset.su = 1; const era = b.innerHTML; b.innerHTML = '<span>Cerco i tuoi occhiali</span>' + tacche(18, 0);
  setTimeout(() => lente('ciao', `<div style="height:100%;display:grid;place-items:center">${ico('occhiali').replace('class="i"', 'class="i" style="width:150px;height:150px;stroke-width:.9"')}</div>`), 700);
  setTimeout(() => { b.innerHTML = '<span>Collegati</span>'; }, 1500);
  setTimeout(() => { vai('casa'); delete b.dataset.su; b.innerHTML = era; }, 2200);
};

/* ---------- aspetto ---------- */
function tema(t) {
  document.documentElement.dataset.tema = t; $('#i-scuro').checked = t === 'scuro';
  $$('[data-tema-v]').forEach(b => b.setAttribute('aria-pressed', b.dataset.temaV === t)); carica(); disegna();
}
$('#i-scuro').onchange = e => tema(e.target.checked ? 'scuro' : 'chiaro');
const fetta = r => r.style.setProperty('--v', (r.value - r.min) / (r.max - r.min) * 100 + '%');
$('#lum').oninput = e => { fetta(e.target); $('#l-dice').textContent = e.target.value + '%'; hud.style.setProperty('--lum', e.target.value / 100); };

/* ---------- gli occhiali che girano ---------- */
const giri = {}, cv = $('#gira canvas'), cx = cv.getContext('2d'); let ang = 10, vel = 0, preso = null, animo = 0;
function carica() { const p = document.documentElement.dataset.tema === 'scuro' ? 's' : 'g'; if (giri[p]) return; giri[p] = Array.from({ length: 37 }, (_, i) => { const m = new Image(); m.onload = () => Math.round(ang) === i && disegna(); m.src = `foto/${p}${due(i)}.webp`; return m; }); }
function disegna() {
  const s = giri[document.documentElement.dataset.tema === 'scuro' ? 's' : 'g']; if (!s) return;
  const a = Math.max(0, Math.min(36, ang)), m = s[Math.round(a)]; if (!m.complete || !m.naturalWidth) return;
  cx.clearRect(0, 0, cv.width, cv.height); const h = cv.width * m.naturalHeight / m.naturalWidth; cx.drawImage(m, 0, (cv.height - h) / 2, cv.width, h);
}
function giraDa(a) { ang = a; const da = a, t0 = performance.now(); if (fermo) { ang = 10; return disegna(); } const id = ++animo; (function f(t) { if (id !== animo) return; const k = Math.min(1, Math.max(0, (t - t0) / 1700)), e = 1 - (1 - k) ** 4; ang = da + (10 - da) * e * 1; disegna(); k < 1 && requestAnimationFrame(f); })(t0); }
const gi = $('#gira');
gi.onpointerdown = e => { animo++; preso = { x: e.clientX, a: ang }; vel = 0; gi.setPointerCapture(e.pointerId); };
gi.onpointermove = e => { if (!preso) return; const n = Math.max(0, Math.min(36, preso.a + (e.clientX - preso.x) / 9)); vel = n - ang; ang = n; disegna(); };
gi.onpointerup = gi.onpointercancel = () => { if (!preso) return; preso = null; const id = ++animo; (function f() { if (id !== animo || Math.abs(vel) < .03) return; ang = Math.max(0, Math.min(36, ang + vel)); vel *= .93; disegna(); requestAnimationFrame(f); })(); };

/* ---------- strada ---------- */
const M = window.MAPPA, px = 111320 / 60000, giro = M.giro, som = [0];
for (let i = 1; i < giro.length; i++) som[i] = som[i - 1] + Math.hypot(giro[i][0] - giro[i - 1][0], giro[i][1] - giro[i - 1][1]) * px;
const tot = som.at(-1);
function punto(m) { m = Math.max(0, Math.min(tot, m)); let i = 1; while (i < giro.length - 1 && som[i] < m) i++; const k = (m - som[i - 1]) / (som[i] - som[i - 1] || 1), a = giro[i - 1], b = giro[i]; return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]; }
const svolte = M.passi.filter(p => Math.abs(p.g) > 40).map(p => ({ m: p.a, via: p.via, v: p.g < 0 ? 'sx' : 'dx' }));
const modi = { bici: ['8 min', 8, 'in bici'], piedi: ['23 min', 23, 'a piedi'], auto: ['11 min', 11, 'in auto'] };
const nomiMappa = [['Duomo', 1105, 300], ['Corso Magenta', 700, 165, -3], ['Via Carducci', 420, 300, -69], ['Sant’Ambrogio', 590, 400], ['Via Torino', 965, 440, -52], ['Via Carroccio', 455, 552]];
const Z = 1.7;
$('#prosp').innerHTML = `<svg class="mappa" id="mappa" viewBox="0 0 ${M.w} ${M.h}" width="${M.w * Z}" height="${M.h * Z}" aria-hidden="true"><path d="${M.l.verde}" fill="var(--parco)"/><path d="${M.l.acqua}" fill="var(--acqua)"/><path d="${M.l.canale}" class="t" style="stroke:var(--acqua);stroke-width:7"/><path d="${M.l.mon}" fill="var(--mon)"/><path class="t" stroke-width="6" d="${M.l.s}"/><path class="t" stroke-width="9" d="${M.l.m}"/><path class="t" stroke-width="13" d="${M.l.l}"/><path class="giro" id="giro" pathLength="1" d="M${giro.map(p => p.join(' ')).join('L')}"/><circle cx="${giro[0][0]}" cy="${giro[0][1]}" r="11" fill="var(--card)" stroke="var(--ink)" stroke-width="6"/><circle cx="${giro.at(-1)[0]}" cy="${giro.at(-1)[1]}" r="14" fill="var(--ink)"/><circle cx="${giro.at(-1)[0]}" cy="${giro.at(-1)[1]}" r="5" fill="var(--card)"/>${nomiMappa.map(n => `<text x="${n[1]}" y="${n[2]}" ${n[3] ? `transform="rotate(${n[3]} ${n[1]} ${n[2]})"` : ''}>${n[0]}</text>`).join('')}</svg>`;
function lenteMeta() { const m = modi[S.modo]; lente('meta', `<div class="fila f" style="font-size:26px;padding-top:12px">${ico(S.modo).replace('class="i"', 'class="i" style="width:34px;height:34px"')}<span>${m[2]}</span></div><div class="g" style="font-size:104px;margin:14px 0 16px -5px">${m[0]}</div><div class="fra" style="font-size:30px"><span>Via Carroccio</span><span class="f">1,9 km</span></div>`); }
const S = {
  modo: 'bici', via: false, m: 0, cam: null,
  pannello() {
    const m = modi[this.modo], arr = ora(new Date(Date.now() + m[1] * 6e4));
    $('#sopra').innerHTML = `${ico('arrivo')}<div><b>Via Carroccio</b><span class="dim">Milano</span></div>`;
    $('#sotto').innerHTML = `<div class="tempo"><strong>${m[0]}</strong><span class="dim">1,9 km, arrivi alle ${arr}</span></div><div class="scelta" role="group" aria-label="Mezzo" style="--k:${Object.keys(modi).indexOf(this.modo)}">${Object.keys(modi).map(k => `<button data-modo="${k}" aria-pressed="${k === this.modo}" style="display:flex;align-items:center;justify-content:center;gap:7px">${ico(k)}${k[0].toUpperCase() + k.slice(1)}</button>`).join('')}</div><button class="pill" id="parti"><span>Parti</span>${ico('freccia')}</button>`;
  },
  misura() { const s = $('#schermo'); return [s.clientWidth, s.clientHeight]; },
  meta() { const [w, h] = this.misura(), a = 110, b = h - 330, z = Math.min((w - 24) / 800, Math.max(120, b - a) / 420); return { x: 752, y: 355, z, r: 0, t: 0, px: w / 2, py: (a + Math.max(b, a + 120)) / 2 }; },
  mostra(c) { const e = $('#mappa'); $('#prosp').style.perspective = '900px'; $('#prosp').style.perspectiveOrigin = `50% ${c.py}px`; e.style.transform = `translate(${c.px}px,${c.py}px) rotateX(${c.t}deg) rotateZ(${c.r}deg) scale(${c.z / Z}) translate(${-c.x * Z}px,${-c.y * Z}px)`; },
  guarda() { if (this.via) return; this.cam = this.meta(); this.mostra(this.cam); },
  parti() {
    if (this.via) return; this.via = true; this.m = 0; this.finita = 0; $('#v-strada').classList.add('guida'); this.cam ||= this.meta(); this.ult = ''; let t0 = performance.now(), p0 = t0;
    const f = t => {
      if (!this.via) return; const dt = Math.min(.05, Math.max(0, (t - p0) / 1000)); p0 = t; const s = (t - t0) / 1000;
      const pr = svolte.find(q => q.m > this.m), dist = pr ? pr.m - this.m : tot - this.m;
      if (s > 1.1) this.m = Math.min(tot, this.m + dt * (dist < 60 || (pr && this.m < 40) ? 26 : 44));
      const p = punto(this.m), q = punto(this.m + 34), [w, h] = this.misura(); let r = -90 - Math.atan2(q[1] - p[1], q[0] - p[0]) * 180 / Math.PI; if (this.m > tot - 36) r = this.cam.r;
      const c = this.cam, k = 1 - Math.exp(-dt * 3.4); r = c.r + ((r - c.r + 540) % 360 + 360) % 360 - 180; c.x += (p[0] - c.x) * (s > 2.2 ? 1 - Math.exp(-dt * 12) : k); c.y += (p[1] - c.y) * (s > 2.2 ? 1 - Math.exp(-dt * 12) : k); c.z += (1.55 - c.z) * k; c.r += (r - c.r) * k; c.t += (48 - c.t) * k; c.py += (Math.min(h * .53, h - 306) - c.py) * k; c.px = w / 2; this.mostra(c);
      $('#io').style.translate = `${c.px}px ${c.py}px`; this.dice(pr, dist);
      if (this.m >= tot && !this.finita) { this.finita = t; } if (this.finita && t - this.finita > 3200) return this.fine();
      requestAnimationFrame(f);
    };
    this.dice(svolte[0], svolte[0].m); requestAnimationFrame(f);
  },
  dice(pr, dist) {
    const qui = this.m >= tot, d = dist > 200 ? Math.round(dist / 50) * 50 : Math.max(0, Math.round(dist / 10) * 10), chi = qui ? 'arrivo' : pr ? pr.via : 'fine', v = qui ? 'arrivo' : pr ? pr.v : 'dritto', via = pr ? pr.via : 'Via Carroccio', verso = { sx: 'a sinistra', dx: 'a destra', dritto: 'sei quasi arrivato' }[v];
    const min = Math.max(1, Math.ceil(modi[this.modo][1] * (1 - this.m / tot)));
    if (chi !== this.ult) {
      this.ult = chi; this.da = Math.max(1, dist);
      $('#sopra').innerHTML = `<div class="freccia">${ico(v)}</div><div><b data-d></b><span class="dim">${qui ? 'Via Carroccio' : via + (pr ? ', ' + verso : '')}</span></div>`;
      $('#sotto').innerHTML = `<div class="tempo"><strong data-min></strong><span class="dim">Via Carroccio</span></div><button class="pill" id="ferma"><span>${qui ? 'Fatto' : 'Ferma'}</span></button>`;
      lente('strada', qui ? `<div style="height:100%;display:flex;align-items:center;gap:30px">${ico('arrivo').replace('class="i"', 'class="i" style="width:130px;height:130px;stroke-width:1.200"')}<div><div style="font-size:54px;letter-spacing:-.04em;line-height:1.050">Sei arrivato</div><div class="f" style="font-size:30px;margin-top:6px">Via Carroccio</div></div></div>`
        : `<div style="display:flex;gap:26px;align-items:center;padding-top:4px">${ico(v).replace('class="i"', 'class="i" style="width:136px;height:136px;stroke-width:1.700"')}<div style="min-width:0"><div class="g" data-d style="font-size:92px;margin-left:-4px;white-space:nowrap"></div><div style="font-size:32px;margin-top:14px;white-space:nowrap">${via}</div></div></div><div class="fra f" style="margin:8px 0 6px"><span>${verso}</span><span data-min></span></div>${tacche(48, 0)}`);
    }
    const td = qui ? 'Sei arrivato' : d + ' m'; $$('[data-d]').forEach(e => { if (e.closest('.esce')) return; const x = e.closest('#hud') ? td : qui ? td : 'Tra ' + td; if (e.textContent !== x) e.textContent = x; });
    $$('[data-min]').forEach(e => { const x = qui ? '0 min' : min + ' min'; if (e.textContent !== x) e.textContent = x; });
    const n = Math.round((1 - dist / this.da) * 48); $$('.quadro:not(.esce) .tacche i', hud).forEach((i, k) => { if (quadroOra === 'strada') i.className = k === n ? 'q' : k < n ? 'p' : ''; });
  },
  fine() { this.via = false; $('#v-strada').classList.remove('guida'); this.pannello(); const da = { ...this.cam }, a = this.meta(), t0 = performance.now(); a.r = Math.round(da.r / 360) * 360;
    const f = t => { if (this.via) return; const k = fermo ? 1 : Math.min(1, Math.max(0, (t - t0) / 900)), e = 1 - (1 - k) ** 4; for (const x in a) this.cam[x] = da[x] + (a[x] - da[x]) * e; if (k === 1) this.cam.r = 0; this.mostra(this.cam); k < 1 && requestAnimationFrame(f); }; requestAnimationFrame(f); qui === 'strada' ? lenteMeta() : lenteOra(); }
};
$('#v-strada').addEventListener('click', e => { const b = e.target.closest('button'); if (!b) return; if (b.id === 'parti') S.parti(); if (b.id === 'ferma') S.fine(); if (b.dataset.modo) { S.modo = b.dataset.modo; const k = Object.keys(modi).indexOf(S.modo); $('#sotto .scelta').style.setProperty('--k', k); $$('[data-modo]').forEach(x => x.setAttribute('aria-pressed', x === b)); const m = modi[S.modo]; $('#sotto .tempo strong').textContent = m[0]; $('#sotto .tempo span').textContent = `1,9 km, arrivi alle ${ora(new Date(Date.now() + m[1] * 6e4))}`; lenteMeta(); } });

/* ---------- claude ---------- */
const domande = [['Che tempo fa stasera?', 'Piove dalle 21. Prendi la giacca.'], ['Portami in Via Carroccio', ''], ['Che avvisi ho?', 'Mamma ti chiede se passi a cena.']];
const C = {
  forza: 0, meta: 0, tempi: [],
  apri() { this.zitto(); this.meta = .22; this.gira(); $('#detto').innerHTML = `<p class="q">${testo($('#frase').value || 'Ehi Claude')}</p><p class="a">${parole('Dimmi.').replaceAll('class="w"', '')}</p>`; this.quadro('', 'Dimmi.'); },
  quadro(q, a) { S.via && S.fine(); lente('claude', `<div class="fila" style="padding-top:8px;height:44px"><div class="onda">${'<i></i>'.repeat(q ? 9 : 21)}</div><span class="f" style="font-size:26px;white-space:nowrap">${q}</span></div><div style="font-size:${a.length > 12 ? 56 : 84}px;line-height:1.080;letter-spacing:-.042em;margin-top:22px;text-wrap:balance">${parole(a)}</div>`); },
  dopo(f, t) { this.tempi.push(setTimeout(f, t)); },
  zitto() { this.tempi.forEach(clearTimeout); this.tempi = []; this.meta = 0; },
  chiedi(i) {
    this.zitto(); let [q, a] = domande[i]; if (i === 1) a = `Ti porto ${modi[S.modo][2]}, ${modi[S.modo][1]} minuti.`;
    this.meta = 1; this.gira(); $('#detto').innerHTML = `<p class="q">${q}</p>`; this.quadro(q, '');
    this.dopo(() => { this.meta = .3; $('#detto').innerHTML = `<p class="q">${q}</p><p class="a">${parole(a).replaceAll('class="w"', '')}</p>`; this.quadro(q, a); }, 1250);
    if (i === 1) this.dopo(() => { vai('strada'); S.parti(); }, 3300); else this.dopo(() => { this.meta = .1; }, 3600);
  },
  gira() { if (this.vivo) return; this.vivo = 1; const f = t => { this.forza += (this.meta - this.forza) * .09; const s = t / 1000; [$$('#onda i'), $$('.quadro:not(.esce) .onda i', hud)].forEach(l => l.forEach((b, i) => { const n = l.length, c = 1 - Math.abs(i - (n - 1) / 2) / (n / 2 + .5), o = Math.abs(Math.sin(s * 5.1 + i * .73) * Math.sin(s * 3.3 + i * 1.31)); b.style.transform = `scaleY(${(.04 + this.forza * (.12 + o * .95) * (.25 + c * .75)).toFixed(3)})`; })); if (qui !== 'claude' && this.forza < .01) { this.vivo = 0; return; } fermo ? this.vivo = 0 : requestAnimationFrame(f); }; requestAnimationFrame(f); }
};
const testo = s => s.replace(/[<>&]/g, c => `&#${c.charCodeAt(0)};`);

/* ---------- testi ---------- */
const libri = { Brindisi: ['Un minuto solo, poi si mangia.', 'Ci conosciamo da quando la strada sotto casa era il nostro campo.', 'Tu parcheggiavi la bici contro la porta e facevi gol lo stesso.', 'Oggi ti sposi, e quella bici ce l’hai ancora.', 'A chi ti ha trovato, e ha deciso di tenerti.', 'Alzate i bicchieri.'], Presentazione: ['Buongiorno a tutti, grazie di essere qui.', 'Vi faccio vedere una cosa che ho addosso da stamattina.', 'Sembrano occhiali normali, e pesano trentatré grammi.', 'Il testo che sto leggendo è scritto sulle lenti.', 'Voi non lo vedete, io sì.', 'Adesso vi mostro come funziona.'] };
const T = {
  libro: 'Brindisi', n: 0, va: false,
  apri() { this.scegli(this.libro); },
  scegli(l) { this.ferma(); this.libro = l; this.n = 0; $('#linguette').innerHTML = Object.keys(libri).map(k => `<button data-libro="${k}" aria-pressed="${k === l}">${k}</button>`).join(''); $('#leggio div').innerHTML = libri[l].map((r, i) => `<button data-r="${i}">${r}</button>`).join('');
    lente('testi', `<div class="leggio3"><div>${libri[l].map(r => `<p>${r}</p>`).join('')}</div></div><div style="position:absolute;inset:auto 8px 6px">${tacche(48, 0)}</div>`); this.segna(); },
  segna() {
    [['#leggio', 'button'], ['.quadro:not(.esce) .leggio3', 'p']].forEach(([c, e]) => { const b = $(c); if (!b) return; const l = $$(e, b), o = l[this.n]; l.forEach((x, i) => x.classList.toggle('ora', i === this.n)); $('div', b).style.translate = `0 ${-(o.offsetTop + (c === '#leggio' ? o.offsetHeight / 2 - 20 : o.offsetHeight / 2 - 24))}px`; });
    const k = Math.round((this.n + 1) / libri[this.libro].length * 48) - 1; $$('.quadro:not(.esce) .tacche i', hud).forEach((i, j) => { i.className = j === k ? 'q' : j < k ? 'p' : ''; });
  },
  vel() { return +$('#t-vel').value; },
  passo(d) { this.n = Math.max(0, Math.min(libri[this.libro].length - 1, this.n + d)); this.segna(); this.va && this.aspetta(); },
  aspetta() { clearTimeout(this.t); const r = libri[this.libro]; this.t = setTimeout(() => { if (this.n >= r.length - 1) return this.ferma(); this.n++; this.segna(); this.aspetta(); }, r[this.n].split(' ').length / this.vel() * 6e4 + 350); },
  tasto() { $('#t-play').innerHTML = ico(this.va ? 'pausa' : 'play'); $('#t-play').setAttribute('aria-label', this.va ? 'Pausa' : 'Avvia'); },
  avvia() { if (this.n >= libri[this.libro].length - 1) { this.n = 0; this.segna(); } this.va = true; this.tasto(); this.aspetta(); },
  ferma() { clearTimeout(this.t); this.va = false; this.tasto(); },
  dice() { fetta($('#t-vel')); $('#t-dice').textContent = this.vel() + ' parole al minuto'; }
};
$('#t-play').onclick = () => T.va ? T.ferma() : T.avvia(); $('#t-prima').onclick = () => T.passo(-1); $('#t-dopo').onclick = () => T.passo(1);
$('#t-vel').oninput = () => { T.dice(); T.va && T.aspetta(); }; $('#t-meno').onclick = () => { $('#t-vel').stepDown(); $('#t-vel').oninput(); }; $('#t-piu').onclick = () => { $('#t-vel').stepUp(); $('#t-vel').oninput(); };
$('#v-testi').addEventListener('click', e => { const b = e.target.closest('button'); if (b?.dataset.libro) T.scegli(b.dataset.libro); if (b?.dataset.r) { T.n = +b.dataset.r; T.passo(0); } });

/* ---------- avvio ---------- */
function misura() { const largo = innerWidth > 819; document.documentElement.style.setProperty('--z', largo ? Math.min(1.12, (innerHeight - 40) / 876) : 1); hud.style.setProperty('--h', $('.occhio').offsetWidth / 1800 * 1.72); S.via || S.guarda(); }
addEventListener('resize', misura);
S.pannello(); T.dice(); T.tasto(); $('#lum').oninput({ target: $('#lum') }); tema('chiaro'); misura(); vai('inizio');
setInterval(() => { const o = ora(); $$('[data-ora]').forEach(e => { if (e.textContent !== o) e.textContent = o; }); }, 1000); $$('[data-ora]').forEach(e => e.textContent = ora());
