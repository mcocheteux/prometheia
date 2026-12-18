import { icon } from './icons.js';

// A single, viewport-bounded menu shared by the desktop's contextual surfaces.
export function contextMenu(onError) {
  const menu = document.createElement('div');
  menu.className = 'context-menu';
  menu.setAttribute('role', 'menu');
  menu.hidden = true;
  document.body.append(menu);
  let opener;
  let actions = [];
  const enabled = () => [...menu.querySelectorAll('button:not(:disabled)')];
  function close(restore = false) {
    if (menu.hidden) return;
    menu.hidden = true;
    menu.replaceChildren();
    if (restore && opener?.isConnected) opener.focus({ preventScroll: true });
    opener = null;
    actions = [];
  }
  function open(event, label, entries, focus = event.target) {
    close();
    opener = focus;
    actions = entries;
    menu.setAttribute('aria-label', label);
    for (const [index, entry] of entries.entries()) {
      if (!entry) {
        const line = document.createElement('hr');
        line.setAttribute('role', 'separator');
        menu.append(line);
        continue;
      }
      const button = document.createElement('button');
      button.type = 'button';
      button.setAttribute('role', 'menuitem');
      button.dataset.index = index;
      button.disabled = Boolean(entry.disabled);
      if (entry.danger) button.classList.add('danger-button');
      if (entry.icon) button.innerHTML = icon(entry.icon, 16);
      const label = document.createElement('span');
      label.textContent = entry.label;
      button.append(label);
      menu.append(button);
    }
    menu.hidden = false;
    const bounds = focus.getBoundingClientRect();
    const x = event.clientX || bounds.left + Math.min(bounds.width / 2, 20);
    const y = event.clientY || bounds.bottom;
    menu.style.left = `${Math.max(6, Math.min(x, innerWidth - menu.offsetWidth - 6))}px`;
    menu.style.top = `${Math.max(6, Math.min(y, innerHeight - menu.offsetHeight - 6))}px`;
    enabled()[0]?.focus({ preventScroll: true });
  }
  menu.addEventListener('click', event => {
    const target = event.target.closest('button[data-index]');
    if (!target || target.disabled) return;
    event.stopPropagation();
    const action = actions[Number(target.dataset.index)]?.run;
    close(true);
    Promise.resolve().then(action).catch(onError);
  });
  menu.addEventListener('keydown', event => {
    const buttons = enabled();
    const index = buttons.indexOf(document.activeElement);
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault();
      event.stopPropagation();
      const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1 :
        (index + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length;
      buttons[next]?.focus({ preventScroll: true });
    }
  });
  document.addEventListener('pointerdown', event => {
    if (!menu.contains(event.target)) close();
  }, true);
  document.addEventListener('focusin', event => {
    if (!menu.hidden && !menu.contains(event.target)) close();
  });
  // Map selection can schedule its own scroll after opening a menu. Only user scrolling should dismiss it.
  document.addEventListener('wheel', event => {
    if (!menu.contains(event.target)) close();
  }, { capture: true, passive: true });
  window.addEventListener('resize', () => close());
  window.addEventListener('blur', () => close());
  return { open, close };
}
