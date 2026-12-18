import { escape } from './reading-ui.js';

export const canvasMapThreshold = 200;
export const mapListPageSize = 50;

export function mapGroupRows(groups, selected, page = 0) {
  const offset = page * mapListPageSize;
  return groups.slice(offset, offset + mapListPageSize).map((group, index) => {
    const rank = offset + index;
    return `<li><button type="button" class="map-group-select" data-map-select="${rank}" aria-pressed="${rank === selected}">
      <span>${escape(group.label)}</span><small>${group.paper_count.toLocaleString()}</small></button></li>`;
  }).join('');
}

function spatialIndex(positions) {
  const cells = new Map();
  const grid = Math.max(4, Math.ceil(Math.sqrt(positions.length / 8)));
  const size = 100 / grid;
  positions.forEach(({ x, y }, index) => {
    const key = Math.floor(y / size) * grid + Math.floor(x / size);
    if (!cells.has(key)) cells.set(key, []);
    cells.get(key).push(index);
  });
  return (left, top, right, bottom) => {
    const indices = [];
    const startX = Math.max(0, Math.floor(left / size));
    const endX = Math.min(grid - 1, Math.floor(right / size));
    const startY = Math.max(0, Math.floor(top / size));
    const endY = Math.min(grid - 1, Math.floor(bottom / size));
    for (let y = startY; y <= endY; y++) {
      for (let x = startX; x <= endX; x++) {
        const cell = cells.get(y * grid + x);
        if (cell) indices.push(...cell);
      }
    }
    return indices;
  };
}

// Large maps use one viewport-sized canvas. Only visible nodes are drawn at
// higher zoom levels, and idle maps have no animation or polling loop.
export function mountDenseGroupMap(form, { groups, positions, links, selected, renderDetails, camera, directed = false, onContext }) {
  const viewport = form.querySelector('.paper-map-viewport');
  const plane = viewport.firstElementChild;
  const canvas = plane.querySelector('canvas');
  const context = canvas.getContext('2d');
  if (!context) return;
  const controls = form.querySelector('.paper-map-zoom');
  const details = form.querySelector('.paper-map-details');
  const side = form.querySelector('.paper-map-side');
  const list = side.querySelector('.map-group-list ul');
  const pager = side.querySelector('.map-list-pager');
  const maxScale = Math.max(4, Math.ceil(Math.sqrt(groups.length)));
  const largest = groups.reduce((max, group) => Math.max(max, group.paper_count), 1);
  const sizes = groups.map(group => 2 + 11 * Math.sqrt(group.paper_count / largest));
  const adjacency = Array.from({ length: groups.length }, () => []);
  const connected = new Set();
  for (const [from, to, weight] of links) {
    const edge = { from, to, weight };
    adjacency[from].push(edge);
    adjacency[to].push(edge);
  }
  const inBounds = spatialIndex(positions);
  let page = selected >= 0 ? Math.floor(selected / mapListPageSize) : 0;
  let scale = 1;
  let hover = -1;
  let frame;
  let drag;
  let ignoreClick = false;
  let width = 0;
  let height = 0;
  let ratio = 1;
  let radiusScale = 1;
  let colors;
  let overview;

  function resize() {
    width = viewport.clientWidth;
    height = viewport.clientHeight;
    if (!width || !height) return;
    ratio = Math.min(devicePixelRatio || 1, 2);
    updateDensity();
    canvas.style.width = `${width}px`;
    canvas.style.height = `${height}px`;
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    updateColors();
  }
  function updateColors() {
    overview = null;
    const style = getComputedStyle(viewport);
    colors = {
      ink: style.getPropertyValue('--ink').trim(),
      muted: style.getPropertyValue('--muted').trim(),
      accent: style.getPropertyValue('--accent').trim(),
      strong: style.getPropertyValue('--accent-strong').trim(),
      surface: style.getPropertyValue('--surface').trim(),
      line: style.getPropertyValue('--graph-line').trim(),
    };
    requestDraw();
  }

  function point(index) {
    const position = positions[index];
    return {
      x: position.x * width * scale / 100 - viewport.scrollLeft,
      y: position.y * height * scale / 100 - viewport.scrollTop,
    };
  }
  function updateDensity() {
    // Scale marker area to the space available per node, then recover size on zoom.
    radiusScale = Math.min(1, Math.sqrt(width * height * .60 / groups.length) * scale / 38);
  }
  function radius(index) {
    return Math.max(.85, sizes[index] * radiusScale);
  }
  function candidates(margin = 20) {
    return inBounds(
      (viewport.scrollLeft - margin) * 100 / (width * scale),
      (viewport.scrollTop - margin) * 100 / (height * scale),
      (viewport.scrollLeft + width + margin) * 100 / (width * scale),
      (viewport.scrollTop + height + margin) * 100 / (height * scale),
    );
  }
  function hit(x, y) {
    const padding = 18;
    const px = (x + viewport.scrollLeft) * 100 / (width * scale);
    const py = (y + viewport.scrollTop) * 100 / (height * scale);
    const dx = padding * 100 / (width * scale);
    const dy = padding * 100 / (height * scale);
    let best = -1;
    let distance = Infinity;
    for (const index of inBounds(px - dx, py - dy, px + dx, py + dy)) {
      const current = point(index);
      const next = Math.hypot(current.x - x, current.y - y);
      if (next < distance && next < Math.max(6, radius(index) + 3)) {
        best = index;
        distance = next;
      }
    }
    return best;
  }
  function overviewImage() {
    if (overview) return overview;
    overview = document.createElement('canvas');
    const resolution = Math.min(2, Math.max(ratio, 1.5));
    overview.width = Math.round(width * resolution);
    overview.height = Math.round(height * resolution);
    const ctx = overview.getContext('2d');
    ctx.setTransform(resolution, 0, 0, resolution, 0, 0);
    ctx.beginPath();
    for (const [from, to] of links) {
      const a = positions[from];
      const b = positions[to];
      ctx.moveTo(a.x * width / 100, a.y * height / 100);
      ctx.lineTo(b.x * width / 100, b.y * height / 100);
    }
    ctx.strokeStyle = colors.line;
    ctx.globalAlpha = .55;
    ctx.lineWidth = .7;
    ctx.stroke();
    ctx.beginPath();
    const density = Math.min(1, Math.sqrt(width * height * .60 / groups.length) / 38);
    positions.forEach(({ x, y }, index) => {
      const px = x * width / 100;
      const py = y * height / 100;
      const r = Math.max(.85, sizes[index] * density);
      ctx.moveTo(px + r, py);
      ctx.arc(px, py, r, 0, Math.PI * 2);
    });
    ctx.fillStyle = colors.accent;
    ctx.globalAlpha = .72;
    ctx.fill();
    return overview;
  }
  function draw() {
    frame = undefined;
    if (!canvas.isConnected || !width || !height) return;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, width, height);
    const cached = groups.length >= 2000 && scale <= 2.4;
    const visible = cached ? [...new Set([selected, hover, ...connected])].filter(index => index >= 0) : candidates();
    const left = viewport.scrollLeft;
    const top = viewport.scrollTop;
    const sx = width * scale / 100;
    const sy = height * scale / 100;
    const edges = new Set();
    if (cached) {
      context.globalAlpha = selected >= 0 ? .35 : 1;
      context.drawImage(overviewImage(), -left, -top, width * scale, height * scale);
      if (selected >= 0) for (const edge of adjacency[selected]) edges.add(edge);
    } else {
      for (const index of visible) for (const edge of adjacency[index]) edges.add(edge);
    }
    // Draw the cached overview while navigating from a distance, and batch
    // individual paths as soon as the user zooms into a smaller neighborhood.
    for (const active of cached ? [true] : [false, true]) {
      context.beginPath();
      for (const { from, to } of edges) {
        if ((from === selected || to === selected) !== active) continue;
        const a = positions[from];
        const b = positions[to];
        context.moveTo(a.x * sx - left, a.y * sy - top);
        context.lineTo(b.x * sx - left, b.y * sy - top);
      }
      context.strokeStyle = active ? colors.strong : colors.line;
      context.globalAlpha = active ? 1 : selected >= 0 ? .25 : .55;
      context.lineWidth = active ? 1.65 : .7;
      context.stroke();
      if (directed && (active || (!cached && visible.length <= 60))) {
        context.beginPath();
        for (const { from, to } of edges) {
          if ((from === selected || to === selected) !== active) continue;
          const a = positions[from];
          const b = positions[to];
          const dx = (b.x - a.x) * sx;
          const dy = (b.y - a.y) * sy;
          const length = Math.hypot(dx, dy);
          if (length < 20) continue;
          const ux = dx / length;
          const uy = dy / length;
          const x = a.x * sx - left + dx * .65;
          const y = a.y * sy - top + dy * .65;
          context.moveTo(x, y);
          context.lineTo(x - ux * 7 - uy * 3, y - uy * 7 + ux * 3);
          context.lineTo(x - ux * 7 + uy * 3, y - uy * 7 - ux * 3);
          context.closePath();
        }
        context.fillStyle = active ? colors.strong : colors.line;
        context.fill();
      }
    }
    for (const emphasized of cached ? [true] : [false, true]) {
      context.beginPath();
      for (const index of visible) {
        if ((index === selected || index === hover || connected.has(index)) !== emphasized) continue;
        const position = positions[index];
        const x = position.x * sx - left;
        const y = position.y * sy - top;
        const r = radius(index);
        context.moveTo(x + r, y);
        context.arc(x, y, r, 0, Math.PI * 2);
      }
      context.fillStyle = emphasized ? colors.strong : colors.accent;
      context.globalAlpha = emphasized ? 1 : selected >= 0 ? .30 : .72;
      context.fill();
    }
    context.globalAlpha = 1;
    context.font = '600 12px DM Sans, sans-serif';
    context.textBaseline = 'middle';
    // Labels on the overview are intentionally sparse; zoom and pointer focus reveal the rest.
    const labels = new Set([selected, hover]);
    if (scale === 1 && groups.length <= 1000) for (let i = 0; i < Math.min(4, groups.length); i++) labels.add(i);
    if (scale >= Math.max(4, Math.sqrt(groups.length) / 5) && visible.length <= 60) {
      for (const index of visible) labels.add(index);
    }
    const occupied = [];
    for (const index of labels) {
      if (index < 0) continue;
      const { x, y } = point(index);
      if (x < 0 || y < 0 || x > width || y > height) continue;
      let label = groups[index].label;
      const max = Math.max(10, Math.min(160, width - 12));
      if (context.measureText(label).width > max) {
        while (label.length > 1 && context.measureText(label + '…').width > max) label = label.slice(0, -1);
        label += '…';
      }
      const measured = context.measureText(label).width;
      const lx = Math.max(4, Math.min(width - measured - 8, x - measured / 2));
      const ly = Math.min(height - 16, y + radius(index) + 13);
      const box = { left: lx - 3, right: lx + measured + 3, top: ly - 8, bottom: ly + 8 };
      if (occupied.some(peer => box.left < peer.right && box.right > peer.left && box.top < peer.bottom && box.bottom > peer.top)) continue;
      occupied.push(box);
      context.fillStyle = colors.surface;
      context.fillRect(lx - 3, ly - 8, measured + 6, 16);
      context.fillStyle = index === selected || index === hover ? colors.strong : colors.ink;
      context.fillText(label, lx, ly, max);
    }
  }
  function requestDraw() {
    if (frame === undefined) frame = requestAnimationFrame(draw);
  }
  function updateList() {
    list.innerHTML = mapGroupRows(groups, selected, page);
    const pages = Math.ceil(groups.length / mapListPageSize);
    pager.querySelector('output').textContent = `${page + 1} / ${pages}`;
    pager.querySelector('[data-map-page="prev"]').disabled = page === 0;
    pager.querySelector('[data-map-page="next"]').disabled = page + 1 === pages;
  }
  function select(index, center = false) {
    selected = index;
    connected.clear();
    if (index >= 0) {
      for (const edge of adjacency[index]) connected.add(edge.from === index ? edge.to : edge.from);
      page = Math.floor(index / mapListPageSize);
      if (center) {
        setZoom(Math.max(scale, Math.sqrt(groups.length) / 7));
        const { x, y } = point(index);
        viewport.scrollBy(x - width / 2, y - height / 2);
      }
    }
    viewport.classList.toggle('map-has-selection', index >= 0);
    details.innerHTML = renderDetails(index);
    details.hidden = index < 0;
    updateList();
    const row = list.querySelector('[aria-pressed="true"]');
    if (row) {
      const bounds = row.getBoundingClientRect();
      const area = list.getBoundingClientRect();
      if (bounds.top < area.top || bounds.bottom > area.bottom) list.scrollTop += bounds.top - area.top;
    }
    requestDraw();
  }
  function setZoom(next, x = width / 2, y = height / 2) {
    const clamped = Math.max(1, Math.min(maxScale, next));
    const relative = clamped / scale;
    const left = (viewport.scrollLeft + x) * relative - x;
    const top = (viewport.scrollTop + y) * relative - y;
    scale = clamped;
    updateDensity();
    plane.style.setProperty('--map-zoom', scale);
    viewport.classList.toggle('map-zoomed', scale > 1);
    viewport.scrollTo(left, top);
    controls.querySelector('[data-map-zoom="out"]').disabled = scale === 1;
    controls.querySelector('[data-map-zoom="in"]').disabled = scale === maxScale;
    controls.querySelector('.map-zoom-level').textContent = `${Math.round(scale * 100)}%`;
    camera.scale = scale;
    requestDraw();
  }
  function zoom(action) {
    if (action === 'fit') {
      setZoom(1);
      viewport.scrollTo(0, 0);
    } else {
      const next = action === 'in' ? scale * 1.3 : scale / 1.3;
      setZoom(next < 1.01 ? 1 : next);
    }
  }
  const observer = new ResizeObserver(resize);
  observer.observe(viewport);
  resize();
  if (camera.scale) {
    const { x, y } = camera;
    setZoom(camera.scale);
    viewport.scrollTo(x || 0, y || 0);
  }
  select(selected);
  viewport.addEventListener('scroll', () => {
    camera.x = viewport.scrollLeft;
    camera.y = viewport.scrollTop;
    requestDraw();
  }, { passive: true });
  controls.addEventListener('click', event => {
    const control = event.target.closest('[data-map-zoom]');
    if (control) zoom(control.dataset.mapZoom);
  });
  canvas.addEventListener('wheel', event => {
    if (!event.deltaY) return;
    event.preventDefault();
    const bounds = canvas.getBoundingClientRect();
    const pixels = event.deltaY * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? height : 1);
    setZoom(scale * Math.exp(Math.max(-.45, Math.min(.45, -pixels / 400))),
      event.clientX - bounds.left, event.clientY - bounds.top);
  }, { passive: false });
  canvas.addEventListener('pointerdown', event => {
    if (event.button || !event.isPrimary) return;
    ignoreClick = false;
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY, left: viewport.scrollLeft, top: viewport.scrollTop, active: false };
  });
  canvas.addEventListener('pointermove', event => {
    if (drag?.id === event.pointerId && scale > 1) {
      if (!drag.active && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) >= 5) {
        drag.active = true;
        canvas.setPointerCapture(event.pointerId);
        viewport.classList.add('map-dragging');
      }
      if (drag.active) {
        viewport.scrollTo(drag.left + drag.x - event.clientX, drag.top + drag.y - event.clientY);
        return;
      }
    }
    const bounds = canvas.getBoundingClientRect();
    const next = hit(event.clientX - bounds.left, event.clientY - bounds.top);
    if (hover !== next) {
      hover = next;
      canvas.style.cursor = hover >= 0 ? 'pointer' : scale > 1 ? 'grab' : 'default';
      canvas.title = hover >= 0 ? groups[hover].label : '';
      requestDraw();
    }
  });
  const endDrag = event => {
    if (event.pointerId !== drag?.id) return;
    ignoreClick = drag.active;
    drag = null;
    viewport.classList.remove('map-dragging');
  };
  canvas.addEventListener('pointerup', endDrag);
  canvas.addEventListener('pointercancel', endDrag);
  canvas.addEventListener('lostpointercapture', endDrag);
  canvas.addEventListener('pointerleave', event => {
    if (!drag?.active) endDrag(event);
    hover = -1;
    requestDraw();
  });
  if (onContext) form.addEventListener('contextmenu', event => {
    const trigger = event.target.closest('[data-map-select]');
    const bounds = canvas.getBoundingClientRect();
    const index = trigger ? Number(trigger.dataset.mapSelect) : event.target === canvas
      ? hit(event.clientX - bounds.left, event.clientY - bounds.top) : event.target === viewport ? selected : -1;
    if (index < 0 || !groups[index]) return;
    event.preventDefault();
    event.stopPropagation();
    onContext(event, index, () => select(index), trigger || viewport);
  });
  canvas.addEventListener('click', event => {
    if (ignoreClick) return;
    const bounds = canvas.getBoundingClientRect();
    select(hit(event.clientX - bounds.left, event.clientY - bounds.top));
  });
  viewport.addEventListener('keydown', event => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
    const action = { '+': 'in', '=': 'in', '-': 'out', '0': 'fit' }[event.key];
    const pan = { ArrowLeft: [-70, 0], ArrowRight: [70, 0], ArrowUp: [0, -70], ArrowDown: [0, 70] }[event.key];
    if (action || pan || event.key === 'Escape') {
      event.preventDefault();
      if (action) zoom(action);
      else if (pan) viewport.scrollBy(...pan);
      else select(-1);
    }
  });
  side.addEventListener('click', event => {
    if (event.target.closest('[data-map-clear]')) {
      select(-1);
      viewport.focus({ preventScroll: true });
      return;
    }
    const group = event.target.closest('[data-map-select]');
    if (group) {
      const browser = group.closest('.map-group-browser');
      select(Number(group.dataset.mapSelect), true);
      if (browser) browser.open = false;
      viewport.focus({ preventScroll: true });
      return;
    }
    const next = event.target.closest('[data-map-page]');
    if (!next) return;
    page += next.dataset.mapPage === 'next' ? 1 : -1;
    updateList();
    list.scrollTop = 0;
  });
  // Dispose when the map is replaced; no observer or frame stays alive in other workspaces.
  const mutation = new MutationObserver(records => {
    if (!canvas.isConnected) {
      observer.disconnect();
      mutation.disconnect();
      if (frame !== undefined) cancelAnimationFrame(frame);
      return;
    }
    if (records.some(record => record.attributeName === 'data-theme')) updateColors();
  });
  mutation.observe(document.body, { childList: true, subtree: true });
  mutation.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
}
