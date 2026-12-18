const panes = {
  navigation: { name: 'Folder navigation', selector: '#library-navigation', css: '--navigation-width', min: 185, max: 340, ratio: .24, direction: 1 },
  details: { name: 'Reference details', selector: '#reference-details', css: '--details-width', min: 260, max: 460, ratio: .31, direction: -1 },
};

const preference = side => `prometheia.desktop.panel-width.${side}`;
const limit = pane => Math.floor(Math.min(pane.max, innerWidth * pane.ratio));
const clampWidth = (pane, width) => Math.round(Math.max(pane.min, Math.min(width, limit(pane))));

export function paneDivider(side) {
  const pane = panes[side];
  return `<div class="pane-divider pane-divider--${side}" id="resize-${side}" data-pane-divider="${side}"
    role="separator" tabindex="0" aria-orientation="vertical" aria-label="Resize ${pane.name.toLowerCase()}"
    aria-controls="${pane.selector.slice(1)}" aria-valuemin="${pane.min}" aria-valuemax="${pane.max}"
    aria-valuenow="${pane.min}" title="Drag to resize · Double-click to reset"></div>`;
}

export function mountPaneSizing(root) {
  const style = document.documentElement.style;
  for (const [side, pane] of Object.entries(panes)) {
    const stored = Number(localStorage.getItem(preference(side)));
    if (stored >= pane.min && stored <= pane.max) style.setProperty(pane.css, `${stored}px`);
  }
  const measure = pane => Math.round(root.querySelector(pane.selector)?.getBoundingClientRect().width || 0);
  const update = divider => {
    const pane = panes[divider.dataset.paneDivider];
    const width = measure(pane);
    if (!width || !divider.getClientRects().length) return;
    divider.setAttribute('aria-valuemax', String(limit(pane)));
    divider.setAttribute('aria-valuenow', String(width));
  };
  const setWidth = (divider, width, save = true) => {
    const side = divider.dataset.paneDivider;
    const pane = panes[side];
    const next = clampWidth(pane, width);
    style.setProperty(pane.css, `${next}px`);
    divider.setAttribute('aria-valuenow', String(next));
    if (save) localStorage.setItem(preference(side), String(next));
  };
  root.addEventListener('pointerdown', event => {
    const divider = event.target.closest('[data-pane-divider]');
    if (!divider || event.button !== 0) return;
    const side = divider.dataset.paneDivider;
    const pane = panes[side];
    const startWidth = measure(pane);
    const startX = event.clientX;
    event.preventDefault();
    divider.focus({ preventScroll: true });
    divider.setPointerCapture(event.pointerId);
    document.documentElement.classList.add('resizing-panes');
    const move = next => setWidth(divider, startWidth + (next.clientX - startX) * pane.direction, false);
    const finish = () => {
      divider.removeEventListener('pointermove', move);
      divider.removeEventListener('lostpointercapture', finish);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', finish);
      document.documentElement.classList.remove('resizing-panes');
      const finalWidth = measure(pane);
      if (finalWidth) setWidth(divider, finalWidth);
    };
    divider.addEventListener('pointermove', move);
    divider.addEventListener('lostpointercapture', finish, { once: true });
    window.addEventListener('pointerup', finish, { once: true });
    window.addEventListener('pointercancel', finish, { once: true });
  });
  root.addEventListener('dblclick', event => {
    const divider = event.target.closest('[data-pane-divider]');
    if (!divider) return;
    const side = divider.dataset.paneDivider;
    style.removeProperty(panes[side].css);
    localStorage.removeItem(preference(side));
    update(divider);
  });
  root.addEventListener('keydown', event => {
    const divider = event.target.closest('[data-pane-divider]');
    if (!divider || !['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    const pane = panes[divider.dataset.paneDivider];
    const step = event.key === 'ArrowLeft' ? -12 : 12;
    setWidth(divider, event.key === 'Home' ? pane.min : event.key === 'End' ? limit(pane) : measure(pane) + step * pane.direction);
  });
  root.addEventListener('focusin', event => {
    if (event.target.matches('[data-pane-divider]')) update(event.target);
  });
  const refresh = () => root.querySelectorAll('[data-pane-divider]').forEach(update);
  window.addEventListener('resize', refresh);
  return refresh;
}
