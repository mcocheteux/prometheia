import { icon } from './icons.js';
import { button, escape, quiet, value } from './reading-ui.js';
import { canvasMapThreshold } from './dense-map.js';

const groupNames = { author: 'Author names', tag: 'Tags', topic: 'Topics' };

function reasons(edge) {
  const topicLabels = edge.shared_topics?.length ? edge.shared_topics : edge.shared_terms;
  return [
    ['Author', edge.shared_authors], ['Tag', edge.shared_tags], ['Topic', topicLabels],
  ].filter(([, labels]) => labels.length).map(([label, labels]) =>
    `<span><b>${label}</b> ${escape(labels.join(', '))}</span>`).join('');
}

const connectionTypes = [
  ['related', 'Related'],
  ['doi', 'Mentioned by'],
  ['references', 'References'],
  ['cited', 'Cited by'],
];

function citingResults(draft) {
  const { citing, error, title, existing } = draft;
  const results = citing?.results || [];
  const status = !draft.doi ? 'Add a DOI to this reference to find citing works.' :
    citing === undefined ? 'Looking up citing works in OpenAlex…' :
    !citing ? 'OpenAlex has no record for this DOI.' : 'OpenAlex found no citing works.';
  const count = citing ? new Intl.NumberFormat().format(citing.total) : '';
  return `<div class="paper-graph-body citing-works">
    <h2>${escape(title)}</h2>
    ${error ? `<p class="form-error" role="alert">${escape(error)}</p>` : results.length ?
      `<p class="muted" role="status">Showing ${results.length} of ${count} citing works from OpenAlex, newest first.</p>
        <ul class="citing-work-list" aria-label="Citing works">${results.map(work => {
          const local = existing.get(work.doi);
          const people = work.authors.slice(0, 3).join(', ') + (work.authors.length > 3 ? ' et al.' : '');
          const details = [people, work.year, work.publication].filter(Boolean).join(' · ');
          return `<li class="citing-work">
            <div class="paper-graph-label">
              ${button('related-cited-open', escape(work.title), '', 'paper-graph-title',
                `${value(work.id)} aria-label="Open ${escape(work.title)} in OpenAlex"`)}
              ${details ? `<p>${escape(details)}</p>` : ''}
            </div>
            ${local ? button('related-open', 'Open reference', '', 'secondary small-button', value(local)) :
              button('related-cited-add', 'Review and add', '', 'secondary small-button', value(work.id))}
          </li>`;
        }).join('')}</ul>` : `<p class="muted" role="status">${status}</p>`}
    </div>
    <footer><span>${citing ? button('related-cited-open', 'View source on OpenAlex', 'arrow',
      'secondary small-button', value(citing.seed)) : ''}</span>
      ${error ? button('related-retry', 'Retry', '', 'primary') : button('close', 'Done', '', 'secondary')}</footer>`;
}

function doiSource({ excerpt, attachment_id, page }, outgoing) {
  const pageAction = outgoing ? `Open page ${escape(page)} in starting paper` : `Open PDF page ${escape(page)}`;
  return `<div class="paper-graph-source">
    <blockquote>${escape(excerpt)}</blockquote>
    ${button('related-source', pageAction, 'arrow', 'secondary small-button',
      `${value(attachment_id)} data-page="${escape(page)}"`)}
  </div>`;
}

function mapDetails(seed, paper, edge) {
  const people = paper.authors.join(' · ');
  return `<div class="paper-map-description">
    <h2>${escape(paper.title)}</h2>
    ${people ? `<p>${escape(people)}</p>` : ''}
    ${paper.id === seed.id ? '<p>Starting paper</p>' :
      edge ? `<div class="paper-graph-reasons">${reasons(edge)}</div>` : ''}
  </div>
  <div class="paper-map-actions">
    ${button('related-open', 'Open reference', '', 'secondary small-button', value(paper.id))}
    ${paper.id === seed.id ? '' :
      button('related-explore', 'Explore from here', 'arrow', 'primary small-button', value(paper.id))}
  </div>`;
}

function paperMap(seed, neighbors, edges) {
  return networkMap({
    seed, neighbors, connected: paper => edges.has(paper.id),
    label: 'Related paper map', detailsLabel: 'Selected paper',
    initialDetails: mapDetails(seed, seed), seedGlyph: 'paper',
  });
}

// Lay out the connected components in proportion to their node counts, then spread
// their members around each component's centre. Isolated groups remain visible.
export function groupMapPositions(count, links) {
  if (!count) return [];
  const adjacency = Array.from({ length: count }, () => []);
  for (const [from, to] of links) {
    adjacency[from].push(to);
    adjacency[to].push(from);
  }
  const seen = new Set();
  const components = [];
  for (let i = 0; i < count; i++) {
    if (seen.has(i)) continue;
    const component = [i];
    seen.add(i);
    for (const node of component) {
      for (const neighbor of adjacency[node]) {
        if (seen.has(neighbor)) continue;
        seen.add(neighbor);
        component.push(neighbor);
      }
    }
    components.push(component);
  }
  components.sort((a, b) => b.length - a.length || a[0] - b[0]);
  const positions = Array(count);
  const place = (clusters, x, y, width, height, total) => {
    if (clusters.length === 1) {
      const component = clusters[0];
      component.forEach((index, rank) => {
        const angle = -Math.PI / 2 + rank * Math.PI * (3 - Math.sqrt(5));
        const radius = component.length === 1 ? 0 : Math.sqrt((rank + .5) / component.length);
        positions[index] = {
          x: x + width / 2 + .43 * width * radius * Math.cos(angle),
          y: y + height / 2 + .43 * height * radius * Math.sin(angle),
        };
      });
      return;
    }
    let split = 1;
    let size = clusters[0].length;
    while (split < clusters.length - 1 && size + clusters[split].length / 2 < total / 2) {
      size += clusters[split++].length;
    }
    const ratio = size / total;
    if (width >= height) {
      place(clusters.slice(0, split), x, y, width * ratio, height, size);
      place(clusters.slice(split), x + width * ratio, y, width * (1 - ratio), height, total - size);
    } else {
      place(clusters.slice(0, split), x, y, width, height * ratio, size);
      place(clusters.slice(split), x, y + height * ratio, width, height * (1 - ratio), total - size);
    }
  };
  place(components, 9, 10, 82, 77, count);
  if (count > canvasMapThreshold) {
    // Map the rectangular packing into an oval, preserving local neighborhoods.
    for (const point of positions) {
      const x = (point.x - 50) / 41;
      const y = (point.y - 48.5) / 38.5;
      point.x = 50 + 41 * x * Math.sqrt(1 - y * y / 2);
      point.y = 48.5 + 38.5 * y * Math.sqrt(1 - x * x / 2);
    }
  }
  return positions;
}

export function networkMap({ seed, neighbors, connected, label, detailsLabel, initialDetails, seedGlyph,
  active = 0, links = [], dense = false, companion = '', canvas = false, directed = false }) {
  const groupMap = !seed;
  const positions = groupMap && !canvas ? groupMapPositions(neighbors.length, links) : [];
  const memberNodes = (canvas ? [] : neighbors).map((paper, index) => {
    if (groupMap) return { paper, ...positions[index] };
    const angle = -Math.PI / 2 + 2 * Math.PI * index / neighbors.length;
    const radius = 0.88 + 0.12 * Math.cos(index * 2.4);
    return { paper, x: 50 + 34 * radius * Math.cos(angle), y: 47 + 32 * radius * Math.sin(angle) };
  });
  const nodes = groupMap ? memberNodes : [{ paper: seed, x: 50, y: 47, anchor: true }, ...memberNodes];
  const lines = groupMap ? '' : memberNodes.map(({ paper, x, y }, index) => connected(paper)
    ? `<line class="${active === index + 1 ? 'map-edge-active' : ''}" data-map-edge="${index + 1}" x1="50%" y1="47%" x2="${x}%" y2="${y}%"/>` : '').join('');
  const activeNeighbors = new Set((canvas ? [] : links).flatMap(([from, to]) => active === from ? [to] : active === to ? [from] : []));
  const crossLinks = (canvas ? [] : links).map(([from, to, weight]) => `<line class="map-cross-link${active === from || active === to ? ' map-edge-active' : ''}" data-map-from="${from}" data-map-to="${to}"
    style="--map-edge-weight:${weight || 1}"${directed ? ' marker-end="url(#map-citation-arrow)"' : ''} x1="${nodes[from].x}%" y1="${nodes[from].y}%" x2="${nodes[to].x}%" y2="${nodes[to].y}%"/>`).join('');
  return `<div class="paper-map">
    ${groupMap ? '<div class="paper-map-stage">' : ''}
    <div class="paper-map-viewport${dense ? ' map-dense' : ''}${groupMap ? ' map-groups' : ''}${canvas ? ' map-canvas-viewport' : ''}${active >= (groupMap ? 0 : 1) ? ' map-has-selection' : ''}" tabindex="0" role="region" aria-label="${escape(label)}"
      aria-keyshortcuts="+ - 0">
      <div class="paper-map-plane">
        ${canvas ? '<canvas class="map-canvas" aria-hidden="true"></canvas>' :
        `<svg class="paper-map-edges" aria-hidden="true">${directed ? '<defs><marker id="map-citation-arrow" markerUnits="userSpaceOnUse" markerWidth="7" markerHeight="7" refX="19" refY="3" orient="auto" viewBox="0 0 7 6"><path d="M0 0 L7 3 L0 6 Z" fill="var(--graph-line)"/></marker></defs>' : ''}${crossLinks}${lines}</svg>
        ${nodes.map(({ paper, x, y, anchor }, index) => `<button type="button" class="paper-map-node${paper.landmark ? ' map-landmark' : ''}${activeNeighbors.has(index) ? ' map-neighbor' : ''}"
          data-map-node="${index}"${anchor ? ' data-map-anchor' : ''} style="left:${x}%;top:${y}%"
          aria-pressed="${index === active}" aria-label="${escape(paper.title)}" title="${escape(paper.title)}">
          <span class="paper-map-marker" ${paper.markerSize ? `style="--marker-size:${paper.markerSize}px"` : ''}>${anchor ? icon(seedGlyph, 16) : ''}</span>
          <span class="paper-map-label" aria-hidden="true">${escape(paper.title)}</span>
        </button>`).join('')}`}
      </div>
    </div>
    <div class="paper-map-zoom" role="group" aria-label="Map zoom">
      <button type="button" class="icon-button" data-map-zoom="out" aria-label="Zoom out map"
        title="Zoom out" disabled>${icon('minus', 16)}</button>
      ${groupMap ? '<output class="map-zoom-level" aria-label="Zoom level">100%</output>' : ''}
      <button type="button" class="icon-button" data-map-zoom="in" aria-label="Zoom in map"
        title="Zoom in">${icon('plus', 16)}</button>
      <button type="button" class="secondary small-button" data-map-zoom="fit" aria-label="Fit map">Fit</button>
    </div>
    ${groupMap ? `</div><div class="paper-map-side">
      <section class="paper-map-details map-selection-panel" aria-label="${escape(detailsLabel)}" aria-live="polite"${active < 0 ? ' hidden' : ''}>
        ${initialDetails}
      </section>
      ${companion}
    </div>` : ''}
  </div>
  ${groupMap ? '' : `<section class="paper-map-details" aria-label="${escape(detailsLabel)}" aria-live="polite">${initialDetails}</section>`}`;
}

function movePaperNodes(plane) {
  const edges = new Map([...plane.querySelectorAll('[data-map-edge]')]
    .map(edge => [Number(edge.dataset.mapEdge), edge]));
  const nodes = [...plane.querySelectorAll('[data-map-node]')].map((element, index) => {
    const x = parseFloat(element.style.left);
    const y = parseFloat(element.style.top);
    return { element, edge: edges.get(index), links: [], overlaps: [], x, y, anchorX: x, anchorY: y, vx: 0, vy: 0 };
  });
  for (const edge of plane.querySelectorAll('.map-cross-link')) {
    const from = nodes[Number(edge.dataset.mapFrom)];
    const to = nodes[Number(edge.dataset.mapTo)];
    from.links.push([edge, '1']);
    to.links.push([edge, '2']);
    from.overlaps.push(to);
    to.overlaps.push(from);
  }
  const grouped = plane.parentElement.classList.contains('map-groups');
  const movable = nodes.filter(node => !node.element.hasAttribute('data-map-anchor'));
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  let frames = 0;
  let frame;
  let pinned;
  const bound = (value, min, max) => Math.min(max, Math.max(min, value));
  const draw = node => {
    node.element.style.left = `${node.x}%`;
    node.element.style.top = `${node.y}%`;
    node.edge?.setAttribute('x2', `${node.x}%`);
    node.edge?.setAttribute('y2', `${node.y}%`);
    for (const [edge, endpoint] of node.links) {
      edge.setAttribute(`x${endpoint}`, `${node.x}%`);
      edge.setAttribute(`y${endpoint}`, `${node.y}%`);
    }
  };

  function settle() {
    frame = undefined;
    if (!plane.isConnected || reducedMotion.matches || nodes.length > 64) return;
    const aspect = plane.clientHeight / Math.max(1, plane.clientWidth);
    for (const node of movable) {
      if (node === pinned) continue;
      const anchorStrength = grouped ? .07 : .029;
      node.vx += (node.anchorX - node.x) * anchorStrength;
      node.vy += (node.anchorY - node.y) * anchorStrength;
      for (const peer of node.overlaps) {
        const dx = peer.x - node.x;
        const dy = peer.y - node.y;
        const distance = Math.hypot(dx, dy * aspect);
        const desired = grouped ? 26 : 18;
        if (distance > desired) {
          const pull = (grouped ? .003 : .009) * (distance - desired) / distance;
          node.vx += dx * pull;
          node.vy += dy * pull;
        }
      }
      for (const neighbor of nodes) {
        if (neighbor === node) continue;
        const dx = node.x - neighbor.x;
        const dy = node.y - neighbor.y;
        const distance = Math.hypot(dx, dy * aspect);
        const spacing = grouped ? 11 : 10;
        if (distance > 0 && distance < spacing) {
          const push = (spacing - distance) * .045 / distance;
          node.vx += dx * push;
          node.vy += dy * push;
        }
      }
    }
    for (const node of movable) {
      if (node === pinned) continue;
      node.vx *= .8;
      node.vy *= .8;
      node.x = bound(node.x + node.vx, 11, 89);
      node.y = bound(node.y + node.vy, 10, 81);
      draw(node);
    }
    if (--frames > 0) frame = requestAnimationFrame(settle);
  }

  function wake() {
    if (reducedMotion.matches) return;
    frames = 54;
    if (frame === undefined) frame = requestAnimationFrame(settle);
  }

  if (!reducedMotion.matches && nodes.length <= 64) {
    for (const node of movable) {
      node.x = node.anchorX * .94 + 50 * .06;
      node.y = node.anchorY * .94 + 47 * .06;
      draw(node);
    }
    wake();
  }

  return {
    move(index, offsetX, offsetY, clientX, clientY) {
      pinned = nodes[index];
      const bounds = plane.getBoundingClientRect();
      pinned.x = bound((clientX - bounds.left - offsetX) * 100 / bounds.width, 11, 89);
      pinned.y = bound((clientY - bounds.top - offsetY) * 100 / bounds.height, 10, 81);
      pinned.vx = pinned.vy = 0;
      draw(pinned);
      wake();
    },
    release() {
      if (!pinned) return;
      pinned = null;
      wake();
    },
  };
}

export function mountPaperMap(form, draft) {
  if (!form.querySelector('.paper-map-viewport')) return;
  const [seed, ...neighbors] = draft.graph.papers;
  const papers = [seed, ...relatedNeighbors(draft, neighbors)];
  const edges = new Map(draft.graph.edges.map(edge => [edge.to, edge]));
  mountNetworkMap(form, index => {
    const paper = papers[index];
    return mapDetails(seed, paper, edges.get(paper.id));
  });
}

export function mountNetworkMap(form, renderDetails, { revealDetails = true, wheelZoom = false, camera, onContext } = {}) {
  const viewport = form.querySelector('.paper-map-viewport');
  if (!viewport) return;
  const plane = viewport.firstElementChild;
  const details = form.querySelector('.paper-map-details');
  const controls = form.querySelector('.paper-map-zoom');
  const density = Math.sqrt(plane.querySelectorAll('[data-map-node]').length);
  const maxScale = wheelZoom ? Math.max(4, Math.ceil(density)) : 2.2;
  let scale = 1;
  let drag;
  let ignorePointerClick = false;
  const layout = movePaperNodes(plane);

  const groupMap = viewport.classList.contains('map-groups');
  const select = (node, center = false) => {
    if (!node) return;
    if (center) {
      const bounds = node.getBoundingClientRect();
      const area = viewport.getBoundingClientRect();
      viewport.scrollTo(viewport.scrollLeft + bounds.left + bounds.width / 2 - area.left - area.width / 2,
        viewport.scrollTop + bounds.top + bounds.height / 2 - area.top - area.height / 2);
    }
    const index = Number(node.dataset.mapNode);
    if (node.getAttribute('aria-pressed') === 'true') return;
    plane.querySelector('[aria-pressed="true"]')?.setAttribute('aria-pressed', 'false');
    for (const edge of plane.querySelectorAll('.map-edge-active')) edge.classList.remove('map-edge-active');
    node.setAttribute('aria-pressed', 'true');
    viewport.classList.toggle('map-has-selection', groupMap || index > 0);
    plane.querySelector(`[data-map-edge="${index}"]`)?.classList.add('map-edge-active');
    for (const edge of plane.querySelectorAll(`[data-map-from="${index}"], [data-map-to="${index}"]`)) {
      edge.classList.add('map-edge-active');
    }
    details.innerHTML = renderDetails(index);
    if (groupMap) details.hidden = false;
    for (const trigger of form.querySelectorAll('[data-map-select]')) {
      const selected = Number(trigger.dataset.mapSelect) === index;
      trigger.setAttribute('aria-pressed', selected);
      if (!selected || !trigger.matches('.map-group-select')) continue;
      const list = trigger.closest('ul');
      const bounds = trigger.getBoundingClientRect();
      const area = list.getBoundingClientRect();
      if (bounds.top < area.top || bounds.bottom > area.bottom) {
        list.scrollTop += bounds.top - area.top;
      }
    }
    for (const peer of plane.querySelectorAll('.map-neighbor')) peer.classList.remove('map-neighbor');
    for (const edge of plane.querySelectorAll('.map-cross-link.map-edge-active')) {
      for (const peer of [edge.dataset.mapFrom, edge.dataset.mapTo]) {
        if (Number(peer) !== index) plane.querySelector(`[data-map-node="${peer}"]`)?.classList.add('map-neighbor');
      }
    }
    if (revealDetails) details.scrollIntoView({ block: 'nearest' });
  };

  function clearSelection() {
    if (!groupMap || !viewport.classList.contains('map-has-selection')) return;
    plane.querySelector('[aria-pressed="true"]')?.setAttribute('aria-pressed', 'false');
    viewport.classList.remove('map-has-selection');
    for (const edge of plane.querySelectorAll('.map-edge-active')) edge.classList.remove('map-edge-active');
    for (const peer of plane.querySelectorAll('.map-neighbor')) peer.classList.remove('map-neighbor');
    for (const trigger of form.querySelectorAll('[data-map-select]')) trigger.setAttribute('aria-pressed', 'false');
    details.innerHTML = renderDetails(-1);
    details.hidden = true;
  }

  function setZoom(next, anchorX = viewport.clientWidth / 2, anchorY = viewport.clientHeight / 2) {
    const clamped = Math.max(1, Math.min(maxScale, next));
    const relative = clamped / scale;
    const x = (viewport.scrollLeft + anchorX) * relative - anchorX;
    const y = (viewport.scrollTop + anchorY) * relative - anchorY;
    scale = clamped;
    plane.style.setProperty('--map-zoom', scale);
    viewport.classList.toggle('map-zoomed', scale > 1);
    viewport.classList.toggle('map-labels-visible', scale >= Math.max(2, density / 3));
    viewport.scrollTo(x, y);
    const out = controls.querySelector('[data-map-zoom="out"]');
    const plus = controls.querySelector('[data-map-zoom="in"]');
    const fit = controls.querySelector('[data-map-zoom="fit"]');
    if ((scale === 1 && document.activeElement === out) ||
        (scale === maxScale && document.activeElement === plus)) fit.focus();
    const level = controls.querySelector('.map-zoom-level');
    if (level) level.textContent = `${Math.round(scale * 100)}%`;
    out.disabled = scale === 1;
    plus.disabled = scale === maxScale;
    if (camera) {
      camera.scale = scale;
      camera.x = viewport.scrollLeft;
      camera.y = viewport.scrollTop;
    }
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

  if (camera?.scale) {
    const { x, y } = camera;
    setZoom(camera.scale);
    viewport.scrollTo(x || 0, y || 0);
  }
  if (camera) viewport.addEventListener('scroll', () => {
    camera.x = viewport.scrollLeft;
    camera.y = viewport.scrollTop;
  }, { passive: true });

  if (onContext) form.addEventListener('contextmenu', event => {
    const trigger = event.target.closest('[data-map-node], [data-map-select]');
    if (!trigger) return;
    const index = Number(trigger.dataset.mapNode ?? trigger.dataset.mapSelect);
    const node = plane.querySelector(`[data-map-node="${index}"]`);
    if (!node) return;
    event.preventDefault();
    event.stopPropagation();
    onContext(event, index, () => select(node), trigger);
  });
  viewport.addEventListener('click', event => {
    const node = event.target.closest('[data-map-node]');
    if (ignorePointerClick && event.detail) return;
    if (node) select(node);
    else clearSelection();
  });
  const side = form.querySelector('.paper-map-side');
  side?.addEventListener('click', event => {
    if (event.target.closest('[data-map-clear]')) {
      clearSelection();
      viewport.focus({ preventScroll: true });
      return;
    }
    const trigger = event.target.closest('[data-map-select]');
    if (!trigger || !form.contains(trigger)) return;
    const node = plane.querySelector(`[data-map-node="${trigger.dataset.mapSelect}"]`);
    select(node, true);
    const browser = trigger.closest('.map-group-browser');
    if (browser) browser.open = false;
    node?.focus({ preventScroll: true });
  });
  controls.addEventListener('click', event => {
    const control = event.target.closest('[data-map-zoom]');
    if (control) zoom(control.dataset.mapZoom);
  });
  viewport.addEventListener('keydown', event => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
    if (event.key === 'Escape' && groupMap && viewport.classList.contains('map-has-selection')) {
      event.preventDefault();
      event.stopPropagation();
      clearSelection();
      return;
    }
    const action = { '+': 'in', '=': 'in', '-': 'out', '0': 'fit' }[event.key];
    if (action) {
      event.preventDefault();
      zoom(action);
    } else if (event.target === viewport && scale > 1) {
      const pan = { ArrowLeft: [-70, 0], ArrowRight: [70, 0], ArrowUp: [0, -70], ArrowDown: [0, 70] }[event.key];
      if (pan) {
        event.preventDefault();
        viewport.scrollBy(...pan);
      }
    }
  });
  viewport.addEventListener('wheel', event => {
    if ((!wheelZoom && !event.ctrlKey && !event.metaKey) || !event.deltaY) return;
    event.preventDefault();
    if (!wheelZoom) {
      zoom(event.deltaY < 0 ? 'in' : 'out');
      return;
    }
    const bounds = viewport.getBoundingClientRect();
    const pixels = event.deltaY * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? viewport.clientHeight : 1);
    const exponent = Math.max(-0.45, Math.min(0.45, -pixels / 400));
    setZoom(scale * Math.exp(exponent), event.clientX - bounds.left, event.clientY - bounds.top);
  }, { passive: false });
  viewport.addEventListener('pointerdown', event => {
    if (event.button || !event.isPrimary) return;
    ignorePointerClick = false;
    const node = event.target.closest('[data-map-node]');
    const index = Number(node?.dataset.mapNode);
    if (node?.hasAttribute('data-map-anchor') || (!node && (scale === 1 || event.pointerType !== 'mouse'))) return;
    const bounds = node?.getBoundingClientRect();
    drag = {
      id: event.pointerId, node, index, active: false, x: event.clientX, y: event.clientY,
      offsetX: bounds ? event.clientX - bounds.left - bounds.width / 2 : viewport.scrollLeft,
      offsetY: bounds ? event.clientY - bounds.top - bounds.height / 2 : viewport.scrollTop,
    };
  });
  viewport.addEventListener('pointermove', event => {
    if (event.pointerId !== drag?.id) return;
    if (!drag.active) {
      if (Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5) return;
      drag.active = true;
      (drag.node || viewport).setPointerCapture(event.pointerId);
      viewport.classList.add('map-dragging');
    }
    if (drag.node) layout.move(drag.index, drag.offsetX, drag.offsetY, event.clientX, event.clientY);
    else viewport.scrollTo(drag.offsetX + drag.x - event.clientX, drag.offsetY + drag.y - event.clientY);
  });
  const endDrag = event => {
    if (event.pointerId !== drag?.id) return;
    ignorePointerClick = drag.active;
    if (drag.active) layout.release();
    drag = null;
    viewport.classList.remove('map-dragging');
  };
  viewport.addEventListener('pointerup', endDrag);
  viewport.addEventListener('pointercancel', endDrag);
  viewport.addEventListener('lostpointercapture', endDrag);
  viewport.addEventListener('pointerleave', event => {
    if (!drag?.active) endDrag(event);
  });
}

function relatedNeighbors({ graph, group }, neighbors) {
  const matching = graph.groups[group]?.paper_ids;
  return matching ? neighbors.filter(paper => matching.includes(paper.id)) : neighbors;
}

export function paperGraphForm(header, draft) {
  const { graph, group, title, error, history, mode } = draft;
  const incoming = mode === 'doi';
  const outgoing = mode === 'references';
  const byDoi = incoming || outgoing;
  const back = history.length ? button('related-back', 'Previous paper', 'back', 'secondary small-button') : '';
  const modes = `<div class="research-group-kinds paper-graph-modes" role="group" aria-label="Connection type">
    ${connectionTypes.map(([key, text]) =>
      button('related-mode', text, '', 'research-group-kind',
        `${value(key)} aria-pressed="${key === mode}"${key === 'cited' ? ' title="Find citing works through OpenAlex"' : ''}`)).join('')}
  </div>`;
  if (mode === 'cited') {
    return `${header}<div class="paper-graph-toolbar">${back}${modes}</div>${citingResults(draft)}`;
  }
  if (!graph) {
    const loading = outgoing ? 'Finding references in' : incoming ? 'Finding DOI mentions of' : 'Finding connections for';
    return `${header}
      <div class="paper-graph-toolbar">${back}${modes}</div>
      <div class="paper-graph-body">
        ${error ? `<p class="form-error" role="alert">${escape(error)}</p>`
          : `<p class="muted" role="status">${loading} ${escape(title)}…</p>`}
      </div>
      <footer><span></span>${error ? button('related-retry', 'Retry', '', 'primary') : ''}</footer>`;
  }

  const [seed, ...neighbors] = graph.papers;
  const edges = new Map(graph.edges.map(edge => [incoming ? edge.from : edge.to, edge]));
  const shown = relatedNeighbors(draft, neighbors);
  const haveMap = !byDoi && neighbors.length > 0;
  const showMap = haveMap && shown.length > 0 && draft.view !== 'list';
  let empty = 'No related papers in your library yet.';
  let listLabel = 'Connected papers';
  let footer = 'Links use shared author names, tags, and terms in titles or abstracts.';
  if (incoming) {
    empty = seed.doi ? 'No indexed PDFs in your library mention this DOI.' : 'This reference has no DOI.';
    listLabel = 'Papers mentioning this DOI';
    footer = 'Open the page to read the mention in context.';
  } else if (outgoing) {
    empty = graph.source_pdf_indexed
      ? 'No DOI matches to other papers in your library.'
      : 'This paper has no indexed PDF. Choose Index PDFs to index its local attachments.';
    listLabel = 'References matched by DOI';
    footer = 'References are matched to DOIs found in the starting paper.';
  }
  if (graph.doi_scan_limited) footer = 'Showing a partial set of matches.';
  return `${header}
    <div class="paper-graph-toolbar">${back}${modes}
      ${!byDoi && graph.groups.length ? `<label class="paper-graph-filter">Show
        <select id="related-group">
          <option value="">All connections</option>
          ${Object.entries(groupNames).map(([kind, label]) => {
            const options = graph.groups.flatMap((entry, index) => entry.kind === kind
              ? [`<option value="${index}" ${String(index) === group ? 'selected' : ''}>${escape(entry.label)}</option>`] : []);
            return options.length ? `<optgroup label="${label}">${options.join('')}</optgroup>` : '';
          }).join('')}
        </select></label>` : ''}
    </div>
    <div class="paper-graph-body">
      ${haveMap ? `<div class="paper-map-header">
        <p>${shown.length === 1 ? '1 connected paper' : `${shown.length} connected papers`}</p>
        <div class="research-group-kinds" role="group" aria-label="Related papers view">
          ${[['map', 'Map', 'graph'], ['list', 'List', 'contents']].map(([key, label, glyph]) =>
            button('related-view', label, glyph, 'research-group-kind',
              `${value(key)} aria-pressed="${key === (draft.view || 'map')}"`)).join('')}
        </div>
      </div>` : ''}
      ${showMap ? paperMap(seed, shown, edges) : `<div class="paper-graph">
        <article class="paper-graph-seed">
          ${icon('paper', 20)}
          <div><h2>${escape(seed.title)}</h2>
          ${seed.authors.length ? `<p>${escape(seed.authors.join(' · '))}</p>` : ''}
          ${incoming && seed.doi ? `<p>${escape(seed.doi)}</p>` : ''}</div>
          ${button('related-open', 'Open reference', '', 'secondary small-button', value(seed.id))}
        </article>
        ${shown.length ? `<ul class="paper-graph-list" aria-label="${listLabel}">${shown.map(paper => `<li>
          <article class="paper-graph-node">
            <div class="paper-graph-label">
              ${button('related-open', `<span>${escape(paper.title)}</span>`, '', 'paper-graph-title', value(paper.id))}
              ${paper.authors.length ? `<p>${escape(paper.authors.join(' · '))}</p>` : ''}
            </div>
            ${button('related-explore', icon('graph', 18), '', 'icon-button paper-graph-explore',
              `${value(paper.id)} aria-label="Explore connections for ${escape(paper.title)}" title="Explore connections"`)}
            ${byDoi ? doiSource(edges.get(paper.id).doi_mention, outgoing) :
              `<div class="paper-graph-reasons">${reasons(edges.get(paper.id))}</div>`}
          </article></li>`).join('')}</ul>`
          : quiet(empty) }
      </div>`}
    </div>
    <footer><span>${neighbors.length || graph.doi_scan_limited ? footer : ''}</span>
      ${button('close', 'Done', '', 'secondary')}</footer>`;
}
