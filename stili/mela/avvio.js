'use strict';
/* ---------- avvio ---------- */
function misura() { const largo = innerWidth > 819; document.documentElement.style.setProperty('--z', largo ? Math.min(1.12, (innerHeight - 40) / 876) : 1); hud.style.setProperty('--h', $('.occhio').offsetWidth / 1800 * 1.72); S.via || S.guarda(); }
addEventListener('resize', misura);
S.pannello(); T.dice(); T.tasto(); Regole.applica(); A.scelte(); tema(Memo.leggi('tema', 'chiaro')); misura(); vai('inizio');
setInterval(() => { const o = ora(); $$('[data-ora]').forEach(e => { if (e.textContent !== o) e.textContent = o; }); }, 1000); $$('[data-ora]').forEach(e => e.textContent = ora());
