'use strict';
/* ---------- le scelte: ogni <select> tiene il valore, il foglietto lo disegniamo noi ---------- */
const menu = document.createElement('div'); menu.className = 'menu'; menu.popover = 'auto'; menu.role = 'menu'; document.body.append(menu);
let menuDi = null, chiusoDa = null;
const etichette = () => document.querySelectorAll('label:has(>select)');
function vestiScelte() { etichette().forEach(l => { if (l.tabIndex === 0) return; const s = l.querySelector('select'); l.tabIndex = 0; s.tabIndex = -1; l.setAttribute('role', 'button'); l.setAttribute('aria-haspopup', 'menu'); }); }
function apriMenu(l) {
  const s = l.querySelector('select'); if (s.disabled) return; menuDi = l;
  menu.innerHTML = [...s.options].map((o, i) => `<button role="menuitemradio" data-i="${i}" aria-checked="${o.selected}">${esc(o.text)}${ico('spunta')}</button>`).join('');
  menu.setAttribute('aria-label', s.ariaLabel || l.firstChild?.textContent?.trim() || 'Scelte'); menu.showPopover();
  const r = s.getBoundingClientRect(), c = $('#schermo').getBoundingClientRect(), w = menu.offsetWidth, h = menu.offsetHeight, giu = r.bottom + 4 + h < c.bottom - 12, destra = r.left + r.width / 2 > c.left + c.width / 2;
  menu.style.left = Math.max(c.left + 12, Math.min(c.right - 12 - w, destra ? r.right - w + 14 : r.left - 10)) + 'px';
  menu.style.top = Math.max(c.top + 12, giu ? r.bottom - 2 : Math.min(r.top - h + 2, c.bottom - h - 12)) + 'px';
  menu.style.setProperty('--da', `${destra ? '100%' : '0'} ${giu ? '0' : '100%'}`);
  const scelto = menu.children[s.selectedIndex]; scelto?.scrollIntoView({ block: 'nearest' }); scelto?.focus({ preventScroll: true, focusVisible: false });
}
document.addEventListener('pointerdown', () => { chiusoDa = menu.matches(':popover-open') ? menuDi : null; }, true);
document.addEventListener('click', e => { const l = e.target.closest?.('label:has(>select)'); if (!l) return; e.preventDefault(); if (chiusoDa === l) { chiusoDa = null; return; } apriMenu(l); });
document.addEventListener('keydown', e => {
  if (e.target.matches?.('label:has(>select)') && ['Enter', ' ', 'ArrowDown'].includes(e.key)) { e.preventDefault(); return apriMenu(e.target); }
  const b = e.target.closest?.('.menu button'), v = b && { ArrowDown: b.nextElementSibling || menu.firstElementChild, ArrowUp: b.previousElementSibling || menu.lastElementChild }[e.key]; if (v) { e.preventDefault(); v.focus(); }
});
menu.addEventListener('click', e => { const b = e.target.closest('button'); if (!b) return; const l = menuDi, s = l.querySelector('select'), cambia = s.selectedIndex !== +b.dataset.i; s.selectedIndex = +b.dataset.i; menu.hidePopover(); l.focus({ preventScroll: true, focusVisible: false }); if (cambia) { s.dispatchEvent(new Event('input', { bubbles: true })); s.dispatchEvent(new Event('change', { bubbles: true })); } });
vestiScelte(); new MutationObserver(vestiScelte).observe($('#schermo'), { childList: true, subtree: true });
