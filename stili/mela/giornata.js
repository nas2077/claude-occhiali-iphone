'use strict';
/* Il life log: come le frasi sentite diventano momenti della giornata. Solo conti, niente schermo: così si prova da solo (prove/giornata.mjs). */
const Giornata = {
  PAUSA: 10 * 60e3,          // silenzio che chiude un momento
  LUNGO: 60 * 60e3,          // un momento non dura più di un'ora di seguito, se c'è una pausa di mezzo minuto dove tagliare
  /* Aggiunge una frase { t, chi, testo } al suo momento; ne apre uno nuovo dopo il silenzio. Torna il momento toccato e quello eventualmente chiuso. */
  aggiungi(momenti, frase) {
    const testo = String(frase.testo || '').replace(/\s+/g, ' ').trim(); if (!testo) return { momento: null, chiuso: null };
    let m = momenti.at(-1), chiuso = null; const u = m?.righe.at(-1);
    if (u && frase.t < u.t) return this.inMezzo(momenti, { ...frase, testo });          // arrivata tardi: va al suo posto
    if (u && u.chi === (frase.chi || 'tu') && this.doppione(u.testo, testo) && frase.t - u.t < 8e3) { if (testo.length > u.testo.length) u.testo = testo; m.a = frase.t; return { momento: m, chiuso }; }
    const salto = m ? frase.t - m.a : Infinity, giorno = m && new Date(m.a).toDateString() !== new Date(frase.t).toDateString();
    if (!m || m.fermo || salto > this.PAUSA || giorno || (frase.t - m.da > this.LUNGO && salto > 30e3)) { if (m && !m.fermo) { m.fermo = true; chiuso = m; } m = { id: 'm' + frase.t, da: frase.t, a: frase.t, titolo: '', breve: '', ricorda: [], righe: [], fermo: false }; momenti.push(m); }
    m.righe.push({ t: frase.t, chi: frase.chi || 'tu', testo }); m.a = frase.t; return { momento: m, chiuso };
  },
  inMezzo(momenti, f) {
    const m = [...momenti].reverse().find(x => x.da - this.PAUSA <= f.t && f.t <= x.a + this.PAUSA); if (!m) return { momento: null, chiuso: null };
    const i = m.righe.findIndex(r => r.t > f.t); m.righe.splice(i < 0 ? m.righe.length : i, 0, { t: f.t, chi: f.chi || 'tu', testo: f.testo }); m.da = Math.min(m.da, f.t); m.titolo = m.breve = ''; return { momento: m, chiuso: null };
  },
  /* Il riconoscitore a volte ridà la stessa frase, o la stessa più lunga. */
  doppione(a, b) { const n = s => s.toLowerCase().replace(/[^\p{L}\p{N} ]/gu, '').replace(/\s+/g, ' ').trim(), x = n(a), y = n(b); return x === y || (x.length > 12 && (y.startsWith(x) || x.startsWith(y))); },
  chiudi(momenti, ora) { const m = momenti.at(-1); if (m && !m.fermo && ora - m.a > this.PAUSA) { m.fermo = true; return m; } return null; },
  parole(m) { return m.righe.reduce((s, r) => s + r.testo.split(' ').length, 0); },
  /* Quanto si è parlato, a fette, per la riga di tacche. */
  fette(momenti, da, a, n) { const f = Array(n).fill(0); for (const m of momenti) for (const r of m.righe) { const i = Math.floor((r.t - da) / (a - da) * n); if (i >= 0 && i < n) f[i] += r.testo.split(' ').length; } const max = Math.max(1, ...f); return f.map(x => x / max); },
  cerca(momenti, q) { const n = s => s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, ''), p = n(q).split(/\s+/).filter(Boolean); if (!p.length) return momenti; return momenti.filter(m => { const t = n([m.titolo, m.breve, ...m.ricorda.map(r => r.t), ...m.righe.map(r => r.testo)].join(' ')); return p.every(x => t.includes(x)); }); },
  testo(m, nomi = { tu: 'Io' }) { return m.righe.map(r => `[${new Date(r.t).toTimeString().slice(0, 5)}] ${nomi[r.chi] || r.chi}: ${r.testo}`).join('\n'); },
  /* Quello che si dà a Claude per una giornata lunga: prima i riassunti, poi le parole dei momenti che c'entrano, fino a un tetto. */
  perDomanda(momenti, q, tetto = 24000) {
    const capi = momenti.map(m => `${new Date(m.da).toTimeString().slice(0, 5)} ${m.titolo}: ${m.breve} ${m.ricorda.map(r => (r.fatto ? '[fatto] ' : '[da fare] ') + r.t).join('; ')}`).join('\n');
    const chiavi = q.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(x => x.length > 3), voti = momenti.map(m => { const t = this.testo(m).toLowerCase(); return { m, v: chiavi.reduce((s, k) => s + (t.includes(k.slice(0, 5)) ? 1 : 0), 0) }; }).sort((a, b) => b.v - a.v || b.m.da - a.m.da);
    let r = capi + '\n\nParole:\n'; for (const { m } of voti) { const t = this.testo(m) + '\n---\n'; if (r.length + t.length > tetto) { r += t.slice(0, Math.max(0, tetto - r.length)); break; } r += t; } return r;
  }
};
if (typeof module !== 'undefined') module.exports = Giornata;
