// Keep page geometry in the document flow, with canvases and text layers only near the viewport.
const MAX_ACTIVE = 12;
const MAX_PENDING = 2;

export function continuousReader(stage, { count, active, estimate, measure, paint, cancel, onActive }) {
  const slots = [];
  const mounted = new Map();
  const measured = new Set();
  let activePage = active;
  let frame = 0;
  let pending = 0;
  let disposed = false;
  let started = false;
  let wanted = new Set();
  let initialPosition;
  let jumpTop = null;
  let jumpPosition = null;
  const setSize = (slot, size) => {
    slot.style.width = `${size.width}px`;
    slot.style.height = `${size.height}px`;
  };
  function slotFor(number) {
    const slot = document.createElement('div');
    slot.className = 'pdf-page';
    slot.dataset.page = number;
    slot.setAttribute('aria-label', `PDF page ${number}`);
    setSize(slot, estimate);
    return slot;
  }
  function markActive(number) {
    slots[activePage - 1]?.removeAttribute('data-active-page');
    activePage = number;
    slots[number - 1]?.setAttribute('data-active-page', '');
  }
  function firstAt(offset) {
    let lower = 0, upper = slots.length - 1;
    while (lower < upper) {
      const midpoint = (lower + upper) >> 1;
      const slot = slots[midpoint];
      if (slot.offsetTop + slot.offsetHeight <= offset) lower = midpoint + 1;
      else upper = midpoint;
    }
    return lower + 1;
  }
  function sizePage(number, size) {
    const slot = slots[number - 1];
    if (!slot) return;
    const previousHeight = slot.offsetHeight;
    const beforeViewport = slot.offsetTop + previousHeight <= stage.scrollTop;
    setSize(slot, size);
    if (beforeViewport) {
      stage.scrollTop += slot.offsetHeight - previousHeight;
      if (jumpTop !== null) jumpTop = stage.scrollTop;
    } else if (number === activePage && jumpPosition && jumpTop !== null && Math.abs(stage.scrollTop - jumpTop) < 1) {
      placePage(slot, jumpPosition);
    }
    schedule();
  }
  function evict(number) {
    const previous = mounted.get(number);
    if (!previous) return;
    cancel(previous);
    const slot = previous.cloneNode(false);
    delete slot.dataset.painted;
    delete slot.dataset.document;
    delete slot.dataset.drawnZoom;
    slot.classList.remove('region-selectable');
    previous.replaceWith(slot);
    slots[number - 1] = slot;
    mounted.delete(number);
  }
  function pump() {
    if (disposed || !started) return;
    const candidates = [...wanted].filter(number => !mounted.has(number))
      .sort((a, b) => Math.abs(a - activePage) - Math.abs(b - activePage));
    while (pending < MAX_PENDING && candidates.length) {
      const number = candidates.shift();
      const slot = slots[number - 1];
      mounted.set(number, slot);
      pending++;
      void (async () => {
        if (!measured.has(number)) {
          const size = await measure(number);
          if (disposed || mounted.get(number) !== slot) return;
          sizePage(number, size);
          measured.add(number);
        }
        if (!disposed && mounted.get(number) === slot) await paint(slot, number);
      })().catch(error => {
        if (slot.isConnected && mounted.get(number) === slot) slot.textContent = `Cannot render this page: ${error.message || error}`;
      }).finally(() => {
        pending--;
        if (!disposed) pump();
      });
    }
  }
  function update() {
    frame = 0;
    if (disposed || !started) return;
    const top = stage.scrollTop;
    const height = stage.clientHeight;
    const first = firstAt(top);
    const last = firstAt(top + height);
    const pinned = jumpTop !== null && Math.abs(top - jumpTop) < 1;
    if (!pinned) {
      jumpTop = null;
      jumpPosition = null;
    }
    const number = pinned ? activePage : top > 0 && top + height >= stage.scrollHeight - 2 ? count :
      firstAt(top + Math.min(height * .1, 26));
    if (number !== activePage) {
      markActive(number);
      onActive(number);
    }
    wanted = new Set([activePage]);
    for (let page = first; page <= last && wanted.size < MAX_ACTIVE; page++) wanted.add(page);
    for (const page of [first - 1, last + 1]) {
      if (page >= 1 && page <= count && wanted.size < MAX_ACTIVE) wanted.add(page);
    }
    const selection = document.getSelection();
    const selected = selection && !selection.isCollapsed
      ? selection.anchorNode?.parentElement?.closest('.pdf-page') : null;
    for (const [page, slot] of mounted) {
      if (slot === selected || slot.contains(document.activeElement) || slot.querySelector('.clip-selection')) continue;
      if (!wanted.has(page)) evict(page);
    }
    pump();
  }
  function schedule() {
    if (!frame && started && !disposed) frame = requestAnimationFrame(update);
  }
  function placePage(slot, position) {
    const padding = parseFloat(getComputedStyle(stage).paddingTop) || 0;
    const within = position.y * Math.max(0, slot.offsetHeight - stage.clientHeight + padding * 2);
    stage.scrollTop = Math.max(0, slot.offsetTop - padding + within);
    stage.scrollLeft = position.x * Math.max(0, stage.scrollWidth - stage.clientWidth);
    jumpTop = stage.scrollTop;
  }
  function scrollTo(number, position = { x: 0, y: 0 }) {
    if (!started) {
      initialPosition = { number, position };
      return;
    }
    markActive(number);
    jumpPosition = position;
    placePage(slots[number - 1], position);
    // Keep an explicit page jump authoritative until the next scroll gesture.
    wanted = new Set([number]);
    for (const other of [number - 1, number + 1]) if (other >= 1 && other <= count) wanted.add(other);
    for (const page of mounted.keys()) if (!wanted.has(page)) evict(page);
    pump();
  }
  function position() {
    const slot = slots[activePage - 1];
    if (!started || !slot) return null;
    const padding = parseFloat(getComputedStyle(stage).paddingTop) || 0;
    const maximum = Math.max(0, slot.offsetHeight - stage.clientHeight + padding * 2);
    return {
      x: stage.scrollWidth > stage.clientWidth ? Math.max(0, Math.min(1, stage.scrollLeft / (stage.scrollWidth - stage.clientWidth))) : 0,
      y: maximum ? Math.max(0, Math.min(1, (stage.scrollTop - slot.offsetTop + padding) / maximum)) : 0,
    };
  }
  function begin(size) {
    if (disposed) return;
    estimate = size;
    const fragment = document.createDocumentFragment();
    for (let number = 1; number <= count; number++) {
      const slot = slotFor(number);
      slots.push(slot);
      fragment.append(slot);
    }
    stage.replaceChildren(fragment);
    started = true;
    const { number, position } = initialPosition ?? { number: active, position: { x: 0, y: 0 } };
    scrollTo(number, position);
    stage.addEventListener('scroll', schedule, { passive: true });
    schedule();
  }
  function dispose() {
    disposed = true;
    cancelAnimationFrame(frame);
    stage.removeEventListener('scroll', schedule);
    for (const slot of mounted.values()) cancel(slot);
    mounted.clear();
  }
  return { begin, scrollTo, position, dispose, active: () => slots[activePage - 1], schedule };
}
