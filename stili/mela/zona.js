'use strict';
/* ---------- la schermata degli occhiali: cinque posti da riempire ---------- */
const minutiOggi = () => { const d = new Date(); return (d.getHours() * 60 + d.getMinutes()) / 1440; };
const Pezzi = {
  ora: ['Ora', () => ora(), () => [ora(), ''], () => ora()], data: ['Data', () => new Date().getDate() + '', () => [new Date().getDate(), new Date().toLocaleDateString('it-IT', { month: 'short' })], giorno],
  meteo: ['Meteo', () => '6°', () => ['6°', 'sereno'], () => '6°, sereno'], impegno: ['Prossimo impegno', () => '18:30', () => ['18:30', 'palestra'], () => '18:30 palestra'], carica: ['Carica', () => '82%', () => ['82%', 'carica'], () => 'Carica 82%'],
  fare: ['Da fare', () => '2', () => ['2', 'da fare'], () => 'Chiama il dentista'], avvisi: ['Avvisi', () => '3', () => ['3', 'avvisi'], () => '3 avvisi'], giorno: ['Giornata a tacche'], vuoto: ['Niente', () => '', () => ['', ''], () => '']
};
const Posti = { grande: ['Grande', ['ora', 'data', 'meteo', 'impegno', 'carica']], lato: ['Di lato', ['meteo', 'carica', 'impegno', 'avvisi', 'fare', 'vuoto']], sx: ['Riga a sinistra', ['data', 'impegno', 'meteo', 'fare', 'carica', 'vuoto']], dx: ['Riga a destra', ['impegno', 'avvisi', 'meteo', 'carica', 'fare', 'vuoto']], fondo: ['In fondo', ['giorno', 'carica', 'fare', 'vuoto']] };
const D = {
  tutte: Memo.leggi('schermate', [{ n: 'Mattina', p: { grande: 'ora', lato: 'meteo', sx: 'data', dx: 'impegno', fondo: 'giorno' } }, { n: 'Fuori', p: { grande: 'ora', lato: 'carica', sx: 'impegno', dx: 'avvisi', fondo: 'vuoto' } }, { n: 'Sera', p: { grande: 'ora', lato: 'vuoto', sx: 'fare', dx: 'vuoto', fondo: 'carica' } }]),
  uso: Memo.leggi('schermata', 0), vedo: 0, posto: 'grande',
  html(p) {
    const g = Pezzi[p.grande][1](), l = Pezzi[p.lato][2](), t = Math.round(minutiOggi() * 47), fondo = p.fondo === 'giorno' ? tacche(48, t, t) : p.fondo === 'carica' ? tacche(48, 39, 39) : p.fondo === 'fare' ? `<div class="fila f" style="gap:10px">${ico('spunta')}<span>Chiama il dentista</span></div>` : '';
    return `<div class="fra"><div class="g" ${p.grande === 'ora' ? 'data-ora' : ''} style="font-size:138px;margin-left:-6px">${g}</div><div style="text-align:right;padding-top:10px"><div style="font-size:42px;line-height:1" ${p.lato === 'ora' ? 'data-ora' : ''}>${l[0]}</div><div class="f">${l[1]}</div></div></div><div class="fra" style="margin:16px 0 10px;min-height:30px"><span>${Pezzi[p.sx][3]()}</span><span class="f">${Pezzi[p.dx][3]()}</span></div>${fondo}`;
  },
  salva() { Memo.scrivi('schermate', this.tutte); Memo.scrivi('schermata', this.uso); },
  mostra() {
    const s = this.tutte[this.vedo], uso = this.vedo === this.uso;
    $('#d-nomi').innerHTML = this.tutte.map((x, i) => `<button data-d="${i}" aria-pressed="${i === this.vedo}">${esc(x.n)}</button>`).join('') + (this.tutte.length < 8 ? `<button data-d="nuova" aria-label="Nuova schermata">${ico('piu')}</button>` : '');
    $('#d-lente').innerHTML = `<div class="hud"><div class="quadro">${this.html(s.p)}</div></div>${Object.keys(Posti).map(k => `<button class="posto ${k}" data-posto="${k}" aria-label="${Posti[k][0]}" aria-pressed="${k === this.posto}"></button>`).join('')}`;
    $('#d-lente .hud').style.setProperty('--h', ($('#d-lente').clientWidth || 353) / 572);
    $('#d-dove').textContent = Posti[this.posto][0]; $('#d-scelte').innerHTML = Posti[this.posto][1].map(k => `<button data-pezzo="${k}" aria-pressed="${s.p[this.posto] === k}">${Pezzi[k][0]}</button>`).join('');
    $('#d-nome').value = s.n; $('#d-usa').disabled = uso; $('#d-usa').innerHTML = uso ? `<span>In uso sugli occhiali</span>${ico('spunta')}` : `<span>Usa sugli occhiali</span>${ico('freccia')}`; $('#d-via').hidden = this.tutte.length < 2;
    S.via || lente('ora', this.html(s.p));
  }
};
function lenteOra() { lente('ora', D.html(D.tutte[D.uso]?.p || D.tutte[0].p)); }
pagina('schermata', `${testata('Schermata')}<div class="linguette scorri" id="d-nomi"></div><div class="lentina" id="d-lente"></div><p class="dim nota" >Tocca un posto sulla lente e scegli cosa metterci.</p>
  <h2 id="d-dove"></h2><div class="linguette molte" id="d-scelte"></div><div class="card"><label class="riga l0">Nome<input type="text" id="d-nome" maxlength="16" autocomplete="off"></label><button class="riga l0" id="d-via">Elimina questa schermata<span></span>${ico('cestino')}</button></div><button class="pill" id="d-usa" style="margin-top:14px"></button>`);
Entra.schermata = () => { D.vedo = D.uso; D.mostra(); }; Esce.schermata = () => { D.salva(); S.via || lenteOra(); };
$('#v-schermata').addEventListener('click', e => {
  const b = e.target.closest('button'); if (!b) return; const s = D.tutte[D.vedo];
  if (b.dataset.d === 'nuova') { D.tutte.push({ n: 'Nuova ' + (D.tutte.length + 1), p: { ...s.p } }); D.vedo = D.tutte.length - 1; } else if (b.dataset.d) D.vedo = +b.dataset.d;
  if (b.dataset.posto) D.posto = b.dataset.posto; if (b.dataset.pezzo) s.p[D.posto] = b.dataset.pezzo; if (b.id === 'd-usa') D.uso = D.vedo;
  if (b.id === 'd-via') { D.tutte.splice(D.vedo, 1); if (D.uso > D.vedo) D.uso--; D.uso = Math.min(D.uso, D.tutte.length - 1); D.vedo = D.uso; }
  D.salva(); D.mostra();
});
$('#d-nome').oninput = e => { D.tutte[D.vedo].n = e.target.value || 'Senza nome'; D.salva(); $(`#d-nomi [data-d="${D.vedo}"]`).textContent = D.tutte[D.vedo].n; };

/* ---------- le app ---------- */
const CRONO = `let prima = 0, da = null, giri = [], batte = null;
const passati = () => prima + (da === null ? 0 : Date.now() - da);
const orologio = (ms, decimi) => { const s = Math.floor(ms / 1000), t = Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0'); return decimi ? t + '.' + Math.floor(ms / 100) % 10 : t; };
function disegna() {
  const ms = passati(), va = da !== null;
  iolocal.draw((c) => {
    c.text(va ? 'In corsa' : ms ? 'Fermo' : 'Cronometro', 270, 24, { size: 22, align: 'center', tone: 'quiet' });
    c.number(orologio(ms, !va && ms > 0), 270, 52, { height: 84, align: 'center' });
    if (giri.length) { const u = giri[giri.length - 1], p = giri[giri.length - 2] || 0; c.text('Giro ' + giri.length + ': ' + orologio(u - p, true), 270, 166, { size: 22, align: 'center' }); }
    c.text(va ? 'Clic: ferma. Gira: segna il giro' : ms ? 'Clic: riparti. Gira: azzera' : 'Clic: parti', 270, 202, { size: 19, align: 'center', tone: 'quiet' });
  });
}
function aspetta() { batte = setTimeout(() => { disegna(); aspetta(); }, 1000 - (passati() % 1000) + 5); }
iolocal.on('press', () => { if (da === null) { da = Date.now(); aspetta(); } else { prima = passati(); da = null; clearTimeout(batte); } disegna(); });
iolocal.on('turn', () => { if (da !== null) giri.push(passati()); else { prima = 0; giri = []; } disegna(); });
iolocal.on('resume', disegna);
disegna();
`;
const Fisse = { strada: ['Strada', 'strada'], traduci: ['Traduci', 'traduci'], trascrivi: ['Trascrivi', 'trascrivi'], testi: ['Testi', 'testi'], giornata: ['Giornata', 'giornata'], avvisi: ['Avvisi', 'campana'] };
const A = {
  st: Memo.leggi('app', { su: ['strada', 'traduci', 'trascrivi', 'testi', 'giornata', 'avvisi', 'x-crono'], giu: [], ospiti: { 'x-crono': { id: 'x-crono', n: 'Cronometro', codice: CRONO } } }), modo: false, sel: 0,
  salva() { Memo.scrivi('app', this.st); }, nome(id) { return Fisse[id]?.[0] || this.st.ospiti[id]?.n || id; }, icona(id) { return Fisse[id] ? ico(Fisse[id][1]) : `<em>${esc([...this.nome(id)][0] || '?').toUpperCase()}</em>`; },
  bottone(id, su) { return `<button class="app" data-app="${esc(id)}" aria-label="${esc(this.nome(id))}${this.modo ? su ? ', togli dagli occhiali' : ', metti sugli occhiali' : ''}"><span>${this.icona(id)}${this.modo ? `<i>${ico(su ? 'meno' : 'piu')}</i>` : ''}</span>${esc(this.nome(id))}</button>`; },
  mostra() {
    $('#a-modo').textContent = this.modo ? 'Fatto' : 'Modifica'; $('#v-app').classList.toggle('modo', this.modo);
    $('#a-su').innerHTML = this.st.su.map(i => this.bottone(i, 1)).join('') + (this.modo ? '' : `<button class="app nuova" data-va="aggiungi"><span>${ico('piu')}</span>Aggiungi</button>`);
    $('#a-giu').innerHTML = this.st.giu.map(i => this.bottone(i, 0)).join(''); $('#a-giu').hidden = $('#a-giu-t').hidden = !this.st.giu.length; $('#a-nota').hidden = !this.modo;
    $('#a-scherm').innerHTML = `${ico('schermo')}Schermata<span>${esc(D.tutte[D.uso].n)}</span>${ico('avanti')}`; this.scelte();
  },
  scelte() { const v = { strada: 'Via Carroccio', traduci: 'inglese', trascrivi: 'microfono spento', testi: '2 pronti', giornata: L.spia(), avvisi: '3 nuovi' }; $('#scelte').innerHTML = this.st.su.slice(0, 4).map(i => `<button class="riga" data-app="${esc(i)}">${Fisse[i] ? ico(Fisse[i][1]) : ico('griglia')}${esc(this.nome(i))}<span>${v[i] || ''}</span>${ico('avanti')}</button>`).join(''); },
  apri(id) { if (Fisse[id]) return vai(id); if (this.st.ospiti[id]) { O.id = id; vai('ospite'); } },
  menu() { const l = this.st.su, n = l.length; if (!n) return; this.sel = (this.sel % n + n) % n; lente('menu', `<div class="giostra">${[-2, -1, 0, 1, 2].map(d => { const i = this.sel + d; return `<span class="${d ? '' : 'qui'}">${l[i] ? this.icona(l[i]) : ''}</span>`; }).join('')}</div><div class="nomeapp">${esc(this.nome(l[this.sel]))}</div>${tacche(n * 5, 0, this.sel * 5 + 2)}`); }
};
pagina('app', `<div class="testa largo"><h1>App</h1><button class="testo" id="a-modo">Modifica</button></div><div class="card"><button class="riga" id="a-scherm" data-va="schermata"></button></div><h2>Sugli occhiali</h2><p class="dim nota" id="a-nota">Trascina per cambiare l’ordine, tocca per togliere.</p><div class="griglia" id="a-su"></div><h2 id="a-giu-t">Da parte</h2><div class="griglia" id="a-giu"></div>`);
Entra.app = () => { A.modo = false; A.mostra(); S.via || (A.sel = 0, A.menu()); };
$('#a-modo').onclick = () => { A.modo = !A.modo; A.mostra(); };
$('#v-casa').addEventListener('click', e => { const b = e.target.closest('[data-app]'); b && A.apri(b.dataset.app); });
{ /* tocca e trascina */
  let p = null; const z = () => $('#telefono').currentCSSZoom || 1, g = $('#v-app');
  g.addEventListener('pointerdown', e => { const b = e.target.closest('.app[data-app]'); if (!b || !A.modo) return; p = { b, x: e.clientX, y: e.clientY, mosso: false }; });
  g.addEventListener('pointermove', e => {
    if (!p) return; if (!p.mosso) { if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < 7) return; p.mosso = true; const r = p.b.getBoundingClientRect(); p.dx = p.x - r.left; p.dy = p.y - r.top; try { g.setPointerCapture(e.pointerId); } catch { } p.b.classList.add('presa'); }
    p.b.style.translate = 'none'; p.b.style.pointerEvents = 'none'; let r = p.b.getBoundingClientRect(); const t = document.elementsFromPoint(e.clientX, e.clientY).map(x => x.closest?.('.app[data-app]')).find(x => x && x !== p.b);
    if (t && t.parentNode === p.b.parentNode && !t.dataset.vola) { const c = [...p.b.parentNode.children], prima = c.map(x => x.getBoundingClientRect()); c.indexOf(t) > c.indexOf(p.b) ? t.after(p.b) : t.before(p.b); c.forEach((x, i) => { if (x === p.b) return; const n = x.getBoundingClientRect(), k = z(), a = prima[i]; if (a.left !== n.left || a.top !== n.top) { x.dataset.vola = 1; x.animate([{ transform: `translate(${(a.left - n.left) / k}px,${(a.top - n.top) / k}px)` }, { transform: 'none' }], { duration: fermo ? 1 : 260, easing: 'cubic-bezier(.2,.9,.3,1)' }).finished.finally(() => delete x.dataset.vola); } }); r = p.b.getBoundingClientRect(); }
    p.b.style.translate = `${(e.clientX - p.dx - r.left) / z()}px ${(e.clientY - p.dy - r.top) / z()}px`;
  });
  const su = () => { if (!p) return; const { b, mosso } = p; p = null; if (!mosso) return; b.classList.remove('presa'); b.style.translate = b.style.pointerEvents = ''; const k = b.parentNode.id === 'a-su' ? 'su' : 'giu'; A.st[k] = $$('[data-app]', b.parentNode).map(x => x.dataset.app); A.salva(); A.appena = Date.now(); A.scelte(); S.via || A.menu(); };
  g.addEventListener('pointerup', su); g.addEventListener('pointercancel', su);
  g.addEventListener('click', e => { const b = e.target.closest('.app[data-app]'); if (!b) return; if (!A.modo) return A.apri(b.dataset.app); if (Date.now() - (A.appena || 0) < 250) return; const i = b.dataset.app, s = A.st.su.includes(i); A.st.su = A.st.su.filter(x => x !== i); A.st.giu = A.st.giu.filter(x => x !== i); A.st[s ? 'giu' : 'su'].push(i); A.salva(); A.mostra(); S.via || A.menu(); });
}

/* ---------- un'app ospite che gira ---------- */
const O = {
  id: '', gira: null,
  icone: { apps: I.griglia, day: I.giornata, navigation: I.strada, settings: I.regola, reader: I.testi, hold: I.orologio, left: I.dietro, right: I.avanti, todos: I.spunta, live: I.claude, dashboard: I.schermo },
  parte() {
    this.ferma(); const a = A.st.ospiti[this.id]; if (!a) return; $('#o-nome').textContent = a.n; $('#o-dice').textContent = ''; S.via && S.fine();
    const q = lente('ospite', '<canvas width="1080" height="440"></canvas>'); const s = $('#o-tela').getContext('2d'); $('#o-tela').width = 1080;
    this.gira = new AppOspite(a, $('canvas', q), { icone: this.icone, errore: m => { $('#o-dice').textContent = 'L’app si è fermata: ' + m; }, chiudi: () => indietro(), eventi: [{ title: 'Palestra', start: new Date().setHours(18, 30), end: new Date().setHours(19, 30) }] });
    const d = this.gira.disegna.bind(this.gira); this.gira.disegna = l => { d(l); s.clearRect(0, 0, 1080, 440); s.drawImage(this.gira.tela, 0, 0); };
  },
  ferma() { this.gira?.ferma(); this.gira = null; }
};
pagina('ospite', `<div class="testa sotto-testa"><button class="tondo" data-indietro aria-label="Indietro">${ico('dietro')}</button><b id="o-nome"></b><i class="tondo vuoto"></i></div><div class="lentina"><canvas id="o-tela" width="1080" height="440"></canvas></div>
  <div class="rotellina"><button data-r="-1" aria-label="Gira indietro">${ico('dietro')}</button><button data-r="0" class="play">Clic</button><button data-r="1" aria-label="Gira avanti">${ico('avanti')}</button></div><p class="dim nota" id="o-dice" role="status"></p>
  <form class="chiedi" id="o-cambia"><input type="text" id="o-testo" placeholder="Cambiala con Claude" autocomplete="off" aria-label="Cosa cambiare"><button class="tondo" aria-label="Manda">${ico('invia')}</button></form>
  <div class="card" style="margin-top:14px"><button class="riga" id="o-salva">${ico('file')}Salva il file .rpk<span></span></button><button class="riga" id="o-via">${ico('cestino')}Elimina l’app<span></span></button></div>`);
Entra.ospite = () => O.parte(); Esce.ospite = () => { O.ferma(); S.via || lenteOra(); };
$('.rotellina').addEventListener('click', e => { const b = e.target.closest('button'); if (b) +b.dataset.r ? O.gira?.manda('turn', +b.dataset.r) : O.gira?.manda('press'); });
const manifesto = a => ({ package: 'local.anas.' + (a.id.replace(/[^a-z0-9]/g, '') || 'app'), version: '1.0.0', name: a.n, iolocalIcon: 'apps', permissions: a.codice.includes('calendar.') ? ['iolocal.calendar'] : [], networkHosts: [] });
$('#o-salva').onclick = async () => { const a = A.st.ospiti[O.id], f = await Rpk.scrivi(manifesto(a), a.codice), nome = a.n.toLowerCase().replace(/[^a-z0-9]+/g, '-') + '.rpk'; let d = null; try { d = await window.claude?.use?.('downloads'); } catch { } if (!d) { $('#o-dice').textContent = 'Qui il salvataggio è chiuso. Apri la pagina su claude.ai.'; return; } try { await d.save({ filename: nome, data: f }); $('#o-dice').textContent = 'Salvato: ' + nome; } catch { $('#o-dice').textContent = 'Non salvato.'; } };
$('#o-via').onclick = () => { const i = O.id; O.ferma(); delete A.st.ospiti[i]; A.st.su = A.st.su.filter(x => x !== i); A.st.giu = A.st.giu.filter(x => x !== i); A.salva(); indietro(); };
$('#o-cambia').onsubmit = async e => { e.preventDefault(); const t = $('#o-testo').value.trim(); if (!t) return; const a = A.st.ospiti[O.id]; $('#o-dice').textContent = 'Claude la sta cambiando…'; try { const n = await Fai.scrivi(t, a); Object.assign(a, { n: n.n, codice: n.codice }); A.salva(); $('#o-testo').value = ''; O.parte(); $('#o-dice').textContent = 'Fatto.'; } catch (x) { $('#o-dice').textContent = x.message; } };

/* ---------- nuova app: con Claude o da un file ---------- */
const Fai = {
  regole: `Scrivi una piccola app per occhiali con uno schermo di 540 per 220 punti, un colore solo, e una rotella. Testi in italiano, brevi. È JavaScript semplice che gira in un worker con l'oggetto globale iolocal:
- iolocal.draw((c) => ...) ridisegna tutto. Comandi: c.text(testo, x, y, {size: 16|19|22, align: 'left'|'center'|'right', tone}) con y al centro della riga; c.number(testo, x, y, {height: 16..120, align, tone}) solo cifre : . - con y in alto, ogni cifra è larga 0,85 volte height e i due punti 0,4 volte; c.line(x0,y0,x1,y1,{width:2..6,tone}); c.rect(x,y,w,h,{radius,width,tone}); c.circle(cx,cy,r,{width,tone}); c.arc(cx,cy,r,inizio,ampiezza,{width,tone}) in gradi orari da destra; c.dot(cx,cy,r,{tone}) r 1..12; c.brackets(x,y,w,h,{tone}). tone: 'trace','quiet','text','peak'.
- iolocal.on('turn', (passi) => ...) rotella, passi negativi verso l'alto; iolocal.on('press', () => ...) clic; iolocal.on('resume', () => ...).
- iolocal.measure(testo, size), iolocal.wrap(testo, larghezza, {size, lines}).
- iolocal.storage.get(chiave) e set(chiave, valore), con promesse. iolocal.calendar.next(n) dà [{title,start,end}]. setTimeout e setInterval da 100 ms in su.
Limiti: 96 comandi e 2048 byte a schermata, 160 byte a testo, 10 schermate al secondo. Niente rete, document, window, import, eval. Tieni 14 punti dai bordi, un'informazione grande al centro, niente scritte che si toccano o attraversano cerchi e linee: fai i conti delle larghezze, la riga di aiuto in basso con size 19 e tone 'quiet'. Disegna subito all'avvio. Doppio clic e pressione lunga non ti arrivano.
Rispondi solo con JSON: {"nome": "massimo 14 lettere", "codice": "tutto il programma"}.`,
  prova(a) { return new Promise((si, no) => { const t = document.createElement('canvas'); t.width = 540; t.height = 220; let v = 0; const o = new AppOspite(a, t, { errore: m => fine(m) }), d = o.disegna.bind(o); o.disegna = l => { d(l); v++; }; const fine = m => { clearTimeout(k); o.ferma(); m ? no(Error(m)) : si(); }; setTimeout(() => { o.manda('turn', 1); o.manda('press'); }, 500); const k = setTimeout(() => fine(v ? '' : 'Non ha disegnato niente.'), 1300); }); },
  async scrivi(idea, vecchia) {
    const s = await claudeVero(); if (!s) throw Error('Qui Claude non è collegato. Apri la pagina su claude.ai.');
    const m = [{ role: 'user', content: `${this.regole}\n\n${vecchia ? `Questa è l'app di adesso, «${vecchia.n}»:\n${vecchia.codice}\n\nCambiala così: ` : 'L’app che voglio: '}${idea}` }]; let ult = '';
    for (let i = 0; i < 3; i++) {
      let r; try { r = await s.json(m, { modelTier: 'complex' }); } catch (e) { if (e.code === 'not_granted') throw Error('Serve il tuo permesso per usare Claude in questa pagina.'); if (e.code === 'rate_limited') throw Error('Claude è occupato. Riprova tra poco.'); ult = 'La risposta non era JSON.'; r = null; }
      if (r?.codice) { const a = { id: vecchia?.id || 'x-' + Date.now().toString(36), n: String(r.nome || 'App').slice(0, 14), codice: String(r.codice) }; try { await this.prova({ ...a, id: 'prova' }); return a; } catch (e) { ult = e.message; } m.push({ role: 'assistant', content: JSON.stringify(r) }, { role: 'user', content: `Provandola esce questo errore: ${ult}. Correggi e ridammi il JSON intero.` }); }
    }
    throw Error('Non è venuta: ' + ult);
  },
  metti(a) { if (Object.keys(A.st.ospiti).length >= 8) throw Error('Sugli occhiali ci stanno 8 app aggiunte. Eliminane una.'); A.st.ospiti[a.id] = a; if (!A.st.su.includes(a.id)) A.st.su.push(a.id); A.salva(); O.id = a.id; strada0.pop(); vai('ospite', true); strada0 = ['app']; }
};
pagina('aggiungi', `${testata('Nuova app')}<h1>Cosa ti serve?</h1><textarea id="n-idea" rows="4" placeholder="Un contatore per le ripetizioni in palestra, col recupero di un minuto" aria-label="Descrivi l’app"></textarea>
  <div class="linguette molte" id="n-idee">${['Lista della spesa', 'Conto alla rovescia', 'Lancia i dadi'].map(x => `<button data-idea="${x}">${x}</button>`).join('')}</div><button class="pill" id="n-fai"><span>Falla con Claude</span>${ico('freccia')}</button><p class="dim nota" id="n-dice" role="status"></p>
  <div class="card"><button class="riga" id="n-file">${ico('file')}Da un file .rpk<span></span>${ico('avanti')}</button></div><input type="file" id="n-scegli" accept=".rpk,.apk,.zip" hidden>`);
Entra.aggiungi = () => { $('#n-dice').textContent = ''; };
$('#n-idee').onclick = e => { const b = e.target.closest('button'); if (b) $('#n-idea').value = { 'Lista della spesa': 'Lista della spesa con dieci cose comuni: giro per scegliere, clic per spuntare, e si ricorda cosa ho preso', 'Conto alla rovescia': 'Conto alla rovescia: giro per scegliere i minuti, clic per partire e fermare, con un arco che si svuota', 'Lancia i dadi': 'Due dadi disegnati bene: clic per lanciarli, sotto la somma, giro per passare da uno a tre dadi' }[b.dataset.idea]; };
$('#n-fai').onclick = async e => { const t = $('#n-idea').value.trim(), b = e.currentTarget; if (!t) return $('#n-idea').focus(); if (b.disabled) return; b.disabled = true; const era = b.innerHTML; b.innerHTML = '<span>Claude la scrive</span>' + tacche(18, 0); $('#n-dice').textContent = ''; try { Fai.metti(await Fai.scrivi(t)); $('#n-idea').value = ''; } catch (x) { $('#n-dice').textContent = x.message; } b.disabled = false; b.innerHTML = era; };
$('#n-file').onclick = () => $('#n-scegli').click();
$('#n-scegli').onchange = async e => { const f = e.target.files[0]; e.target.value = ''; if (!f) return; try { const { manifest: m, codice } = await Rpk.leggi(f); if (m.apiLevel && !m.iolocalIcon) throw Error('Questa app usa i pezzi di RayNeo: si apre dall’app sull’iPhone, non da questa pagina.'); Fai.metti({ id: 'x-' + String(m.package || m.name || f.name).replace(/[^a-z0-9.]/gi, '').slice(-24), n: String(!m.name || m.name[0] === '@' ? f.name.replace(/\.\w+$/, '') : m.name).slice(0, 14), codice }); } catch (x) { $('#n-dice').textContent = x.message; } };
