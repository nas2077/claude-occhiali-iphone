'use strict';
/* Le app .rpk: leggere e scrivere il file (uno ZIP con manifest.json e main.js) e farle girare come le fa girare l'app sull'iPhone (examples/hosted/README.md). */
const Rpk = {
  crc(b) { let c = ~0; for (const x of b) { c ^= x; for (let k = 0; k < 8; k++) c = c >>> 1 ^ 0xEDB88320 & -(c & 1); } return ~c >>> 0; },
  async flusso(b, F, v) { return new Uint8Array(await new Response(new Blob([b]).stream().pipeThrough(new F(v))).arrayBuffer()); },
  async scrivi(manifest, codice) {
    const e = new TextEncoder(), pezzi = [], indice = []; let at = 0;
    for (const [n, t] of [['main.js', codice], ['manifest.json', JSON.stringify(manifest, null, 2)]]) {
      const nome = e.encode(n), dati = e.encode(t), z = await this.flusso(dati, CompressionStream, 'deflate-raw'), h = new DataView(new ArrayBuffer(26));
      h.setUint16(0, 20, true); h.setUint16(2, 0x800, true); h.setUint16(4, 8, true); h.setUint16(8, 0x21, true); h.setUint32(10, this.crc(dati), true); h.setUint32(14, z.length, true); h.setUint32(18, dati.length, true); h.setUint16(22, nome.length, true);
      const posto = new DataView(new ArrayBuffer(14)); posto.setUint32(10, at, true); const c = new Uint8Array(h.buffer);
      pezzi.push(new Uint8Array([80, 75, 3, 4]), c, nome, z); indice.push(new Uint8Array([80, 75, 1, 2, 20, 3]), c, new Uint8Array(posto.buffer), nome); at += 30 + nome.length + z.length;
    }
    const lungo = indice.reduce((s, x) => s + x.length, 0), f = new DataView(new ArrayBuffer(22)); f.setUint32(0, 0x06054b50, true); f.setUint16(8, 2, true); f.setUint16(10, 2, true); f.setUint32(12, lungo, true); f.setUint32(16, at, true);
    return new Blob([...pezzi, ...indice, new Uint8Array(f.buffer)], { type: 'application/zip' });
  },
  async leggi(file) {
    if (file.size > 4 * 1024 * 1024) throw Error('Il file supera i 4 MB.');
    const b = new Uint8Array(await file.arrayBuffer()), v = new DataView(b.buffer); let f = b.length - 22; while (f >= 0 && v.getUint32(f, true) !== 0x06054b50) f--; if (f < 0) throw Error('Non è un file .rpk.');
    const n = v.getUint16(f + 10, true), d = new TextDecoder(), tutti = {}; let p = v.getUint32(f + 16, true);
    for (let i = 0; i < Math.min(n, 256); i++) { if (v.getUint32(p, true) !== 0x02014b50) throw Error('Il file è rovinato.'); const m = v.getUint16(p + 10, true), z = v.getUint32(p + 20, true), l = v.getUint16(p + 28, true), x = v.getUint16(p + 30, true), k = v.getUint16(p + 32, true), o = v.getUint32(p + 42, true); tutti[d.decode(b.subarray(p + 46, p + 46 + l))] = { m, z, o }; p += 46 + l + x + k; }
    if (tutti['AndroidManifest.xml']) throw Error('Questo è un APK, cioè un’app per telefoni Android. Per gli occhiali serve un .rpk.');
    const apri = async nome => { const t = tutti[nome]; if (!t) return null; const da = t.o + 30 + v.getUint16(t.o + 26, true) + v.getUint16(t.o + 28, true), z = b.subarray(da, da + t.z), r = t.m === 0 ? z : await this.flusso(z, DecompressionStream, 'deflate-raw'); if (r.length > 2 * 1024 * 1024) throw Error('Il programma è troppo grande.'); return d.decode(r); };
    const mt = await apri('manifest.json'), codice = await apri('main.js'); if (!mt || !codice) throw Error('Nel file mancano manifest.json o main.js.');
    const man = JSON.parse(mt); return { manifest: man, codice };
  }
};
/* Il motore: il programma gira in un worker, qui arriva solo il disegno. */
const LAVORO = `'use strict';{const w=self,post=w.postMessage.bind(w),ev={},att={};let n=0;const chiedi=(k,v)=>new Promise((s,f)=>{att[++n]=[s,f];post({k,v,n})});
const cx=new OffscreenCanvas(8,8).getContext('2d'),mis=(t,z=19)=>{cx.font='500 '+z+'px Inter,sans-serif';return cx.measureText(String(t)).width};
const nomi=['text','number','line','rect','circle','arc','dot','icon','bitmap','clip','unclip','brackets'];
const iolocal={version:1,width:540,height:220,app:APP,measure:mis,close:()=>post({k:'chiudi'}),
 draw(f){const c=[],p={};for(const m of nomi)p[m]=(...a)=>{c.push([m,...a])};f(p);if(c.length>96)throw Error('Troppi comandi in una schermata: '+c.length+' su 96');for(const x of c)if(x[0]==='text'&&new TextEncoder().encode(String(x[1])).length>160)throw Error('Testo troppo lungo');post({k:'disegna',v:JSON.parse(JSON.stringify(c))})},
 on(e,f){(ev[e]||=[]).push(f)},
 wrap(t,l,{size=19,lines=9}={}){const r=[];let o='';for(const p of String(t).split(/\\s+/)){const q=o?o+' '+p:p;if(mis(q,size)>l&&o){r.push(o);o=p}else o=q}if(o)r.push(o);return r.slice(0,lines)},
 storage:{get:k=>chiedi('leggi',k),set:(k,v)=>chiedi('scrivi',[k,v]),remove:k=>chiedi('togli',k),clear:()=>chiedi('svuota'),keys:()=>chiedi('chiavi')},
 calendar:{next:c=>chiedi('impegni',c)},settings:{get:()=>null,all:()=>({}),missing:[]},fetch:()=>Promise.reject(Error('Indirizzo non consentito'))};
w.iolocal=iolocal;w.addEventListener('message',e=>{const d=e.data;if(d.r){const a=att[d.r];delete att[d.r];d.e?a[1](Error(d.e)):a[0](d.v);return}for(const f of ev[d.e]||[])f(d.v)});w.addEventListener('unhandledrejection',e=>post({k:'errore',v:String(e.reason&&e.reason.message||e.reason)}));w.fetch=w.XMLHttpRequest=w.WebSocket=w.importScripts=undefined;}
`;
class AppOspite {
  constructor(app, tela, { errore = () => { }, chiudi = () => { }, icone = {}, eventi = [] } = {}) {
    Object.assign(this, { app, tela, errore, icone, vista: 0 }); const id = 'app.' + app.id;
    const mem = () => { try { return JSON.parse(localStorage[id] || '{}'); } catch { return {}; } }, salva = o => { try { localStorage[id] = JSON.stringify(o); } catch { } };
    this.url = URL.createObjectURL(new Blob([LAVORO.replace('APP', JSON.stringify({ id: app.id, name: app.n, version: '1.0.0' })), app.codice], { type: 'text/javascript' }));
    this.w = new Worker(this.url); this.w.onerror = e => { e.preventDefault(); errore(e.message || 'Il programma si è fermato.'); };
    this.w.onmessage = ({ data: d }) => {
      if (d.k === 'disegna') { this.vista++; try { this.disegna(d.v); } catch (e) { errore(e.message); } return; }
      if (d.k === 'errore') return errore(d.v); if (d.k === 'chiudi') return chiudi();
      const o = mem(); let v = null; if (d.k === 'leggi') v = o[d.v] ?? null; if (d.k === 'scrivi') { o[d.v[0]] = d.v[1]; salva(o); } if (d.k === 'togli') { delete o[d.v]; salva(o); } if (d.k === 'svuota') salva({}); if (d.k === 'chiavi') v = Object.keys(o); if (d.k === 'impegni') v = eventi.slice(0, d.v || 3);
      this.w.postMessage({ r: d.n, v });
    };
  }
  manda(e, v) { this.w?.postMessage({ e, v }); }
  ferma() { this.w?.terminate(); this.w = null; URL.revokeObjectURL(this.url); }
  disegna(l) {
    const c = this.tela.getContext('2d'), s = this.tela.width / 540, G = '#62ffa6', toni = { trace: .28, quiet: .62, text: .9, peak: 1 }; c.setTransform(s, 0, 0, s, 0, 0); c.clearRect(0, 0, 540, 220); c.lineCap = c.lineJoin = 'round'; let tagli = 0;
    for (const [k, ...a] of l) {
      const o = a.at(-1) && typeof a.at(-1) === 'object' && !Array.isArray(a.at(-1)) ? a.at(-1) : {}; c.globalAlpha = toni[o.tone] ?? .9; c.fillStyle = c.strokeStyle = G; c.lineWidth = o.width || 2;
      if (k === 'text') { c.font = `500 ${o.size || 19}px -apple-system,"SF Pro Display",Inter,sans-serif`; c.textAlign = o.align || 'left'; c.textBaseline = 'middle'; c.fillText(String(a[0]), a[1], a[2]); }
      if (k === 'number') { const h = Math.max(16, Math.min(120, o.height || 48)); c.font = `500 ${h / .72}px -apple-system,"SF Pro Display",Inter,sans-serif`; c.textAlign = o.align || 'left'; c.textBaseline = 'alphabetic'; c.globalAlpha = toni[o.tone] ?? 1; c.fillText(String(a[0]), a[1], a[2] + h); }
      if (k === 'line') { c.beginPath(); c.moveTo(a[0], a[1]); c.lineTo(a[2], a[3]); c.stroke(); }
      if (k === 'rect') { c.beginPath(); c.roundRect(a[0], a[1], a[2], a[3], o.radius || 0); o.fill ? c.fill() : c.stroke(); }
      if (k === 'circle') { c.beginPath(); c.arc(a[0], a[1], a[2], 0, 7); c.stroke(); }
      if (k === 'arc') { c.beginPath(); c.arc(a[0], a[1], a[2], a[3] * Math.PI / 180, (a[3] + a[4]) * Math.PI / 180, a[4] < 0); c.stroke(); }
      if (k === 'dot') { c.beginPath(); c.arc(a[0], a[1], a[2], 0, 7); c.fill(); }
      if (k === 'brackets') { const [x, y, w, h] = a, q = 12; c.beginPath(); for (const [X, Y, i, j] of [[x, y, 1, 1], [x + w, y, -1, 1], [x, y + h, 1, -1], [x + w, y + h, -1, -1]]) { c.moveTo(X + i * q, Y); c.lineTo(X, Y); c.lineTo(X, Y + j * q); } c.stroke(); }
      if (k === 'clip') { c.save(); tagli++; c.beginPath(); c.rect(...a.slice(0, 4)); c.clip(); }
      if (k === 'unclip' && tagli) { c.restore(); tagli--; }
      if (k === 'icon') { const z = o.size || 32, p = this.icone[a[0]]; c.save(); c.translate(a[1] - z / 2, a[2] - z / 2); c.scale(z / 24, z / 24); c.lineWidth = 1.7; if (p) for (const d of p.matchAll(/ d="([^"]+)"/g)) c.stroke(new Path2D(d[1])); else { c.beginPath(); c.arc(12, 12, 8, 0, 7); c.stroke(); } c.restore(); }
    }
    while (tagli--) c.restore(); c.globalAlpha = 1;
  }
}
if (typeof module !== 'undefined') module.exports = { Rpk, LAVORO };
