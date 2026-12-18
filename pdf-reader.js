import { getDocument, GlobalWorkerOptions, PDFDataRangeTransport, TextLayer } from 'pdfjs-dist/legacy/build/pdf.mjs';
import worker from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url';
import { findPageMatches, indexPageText, pdfSearchPattern } from './pdf-search-index.js';

GlobalWorkerOptions.workerSrc = worker;
const documents = new WeakMap();
const labelsByDocument = new WeakMap();
const rendered = new WeakMap();
const painting = new WeakMap();
const pendingAnnotations = new WeakMap();

export function cancelPaint(container) {
  painting.get(container)?.();
}

export async function openPdf(source, signal) {
  const options = { useSystemFonts: true };
  let range;
  let task;
  let stopped = false;
  let rejectLoading;
  const interrupted = new Promise((_, reject) => { rejectLoading = reject; });
  const stop = error => {
    if (stopped) return;
    stopped = true;
    if (task) {
      rejectLoading(error);
      task.destroy().catch(() => {});
    }
    source.close?.().catch(() => {});
  };
  const cancel = () => stop(new Error('Opening the PDF was cancelled.'));

  if (source.read) {
    range = new PDFDataRangeTransport(source.length, source.initialData, true);
    range.requestDataRange = (begin, end) => {
      source.read(begin, end).then(bytes => {
        if (!stopped) range.onDataRange(begin, bytes);
      }).catch(error => stop(new Error(String(error))));
    };
    range.abort = () => {
      stopped = true;
      source.close().catch(() => {});
    };
  }
  try {
    task = getDocument(range
      ? { ...options, range, rangeChunkSize: 64 * 1024, disableStream: true, disableAutoFetch: true }
      : { ...options, data: source.initialData });
    const loading = Promise.race([task.promise, interrupted]);
    signal.addEventListener('abort', cancel, { once: true });
    if (signal.aborted) cancel();
    const pdf = await loading;
    documents.set(pdf, { task, visible: new Map(), search: new Map(), pending: new Map(), searchBytes: 0 });
    return pdf;
  } catch (error) {
    stop(error);
    throw error;
  } finally {
    signal.removeEventListener('abort', cancel);
  }
}

export function closePdf(pdf) {
  const document = documents.get(pdf);
  if (!document) return;
  void document.task.destroy().catch(() => {});
}

export async function renderPdfPagePreview(source, signal, pageNumber) {
  const pdf = await openPdf(source, signal);
  let task;
  let closed = false;
  function close() {
    if (closed) return;
    closed = true;
    closePdf(pdf);
  }
  const abort = () => {
    task?.cancel();
    close();
  };
  signal.addEventListener('abort', abort, { once: true });
  try {
    signal.throwIfAborted();
    const page = await pdf.getPage(Math.min(pageNumber, pdf.numPages));
    signal.throwIfAborted();
    const size = page.getViewport({ scale: 1 });
    const viewport = page.getViewport({ scale: Math.min(1, 180 / size.width, 216 / size.height) });
    const canvas = document.createElement('canvas');
    canvas.width = Math.ceil(viewport.width);
    canvas.height = Math.ceil(viewport.height);
    task = page.render({ canvas, viewport, background: '#fff' });
    await task.promise;
    signal.throwIfAborted();
    return canvas.toDataURL();
  } finally {
    signal.removeEventListener('abort', abort);
    close();
  }
}

export function pageLabels(pdf) {
  if (!labelsByDocument.has(pdf)) {
    labelsByDocument.set(pdf, pdf.getPageLabels().catch(() => null));
  }
  return labelsByDocument.get(pdf);
}

export async function pdfContents(pdf) {
  const destinations = new Map();
  let nextId = 0;
  const entries = nodes => nodes.flatMap(node => {
    const id = String(nextId++);
    const children = entries(node.items ?? []);
    const link = (typeof node.dest === 'string' && node.dest.length > 0) || Array.isArray(node.dest);
    if (!link && !children.length) return [];
    if (link) destinations.set(id, node.dest);
    return [{ id, title: node.title?.trim() || 'Untitled section', children, link }];
  });
  return { entries: entries(await pdf.getOutline() ?? []), destinations };
}

export async function contentsDestination(pdf, destination) {
  const explicit = typeof destination === 'string' ? await pdf.getDestination(destination) : destination;
  if (!Array.isArray(explicit) || !explicit.length) return null;
  const [ref, mode, first, second, , fourth] = explicit;
  if (!Number.isSafeInteger(ref) && (!ref || typeof ref !== 'object')) return null;
  const index = Number.isSafeInteger(ref) ? ref : await pdf.getPageIndex(ref);
  if (!Number.isSafeInteger(index) || index < 0 || index >= pdf.numPages) return null;
  let coordinates = [];
  switch (mode?.name) {
    case 'XYZ': coordinates = [first, second]; break;
    case 'FitR': coordinates = [first, fourth]; break;
    case 'FitH':
    case 'FitBH': coordinates = [null, first]; break;
    case 'FitV':
    case 'FitBV': coordinates = [first, null]; break;
  }
  const point = coordinates.some(Number.isFinite)
    ? coordinates.map(value => Number.isFinite(value) ? value : null) : null;
  return { page: index + 1, point };
}

async function readTextContent(page) {
  // WebKitGTK exposes getReader() even on versions without stream async iteration.
  const reader = page.streamTextContent().getReader();
  const content = { items: [], styles: Object.create(null), lang: null };
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return content;
      content.items.push(...value.items);
      Object.assign(content.styles, value.styles);
      content.lang ??= value.lang;
    }
  } finally {
    reader.releaseLock();
  }
}

const TEXT_LAYER_PAGES = 4;
const SEARCH_INDEX_BYTES = 8 * 1024 * 1024;
const SEARCH_ENTRY_OVERHEAD = 128;

async function readPageContent(pdf, number) {
  const page = await pdf.getPage(number);
  return pdf.isPureXfa ? page.getTextContent() : readTextContent(page);
}

function pageContent(pdf, number) {
  const cache = documents.get(pdf).visible;
  const previous = cache.get(number);
  if (previous) {
    cache.delete(number);
    cache.set(number, previous);
    return previous;
  }
  const pending = readPageContent(pdf, number).catch(error => {
    if (cache.get(number) === pending) cache.delete(number);
    throw error;
  });
  cache.set(number, pending);
  if (cache.size > TEXT_LAYER_PAGES) cache.delete(cache.keys().next().value);
  return pending;
}

function searchablePage(pdf, number) {
  const cache = documents.get(pdf);
  const indexed = cache.search.get(number) ?? cache.pending.get(number);
  if (indexed) return indexed;
  const pending = (cache.visible.get(number) ?? readPageContent(pdf, number)).then(content => {
    const page = indexPageText(content.items);
    const bytes = page.text.length * 2 + page.spans.byteLength + SEARCH_ENTRY_OVERHEAD;
    // Keep repeated searches fast without retaining full PDF.js text geometry.
    if (cache.searchBytes + bytes <= SEARCH_INDEX_BYTES) {
      cache.search.set(number, page);
      cache.searchBytes += bytes;
    }
    return page;
  }).finally(() => cache.pending.delete(number));
  cache.pending.set(number, pending);
  return pending;
}

export async function searchPdf(pdf, query, current, from = 1, to = pdf.numPages) {
  const pattern = pdfSearchPattern(query);
  if (!pattern) return [];
  const hits = [];
  for (let number = from; number <= Math.min(to, pdf.numPages) && current(); number++) {
    const page = await searchablePage(pdf, number);
    if (!current()) break;
    for (const match of findPageMatches(page, pattern, number)) hits.push(match);
  }
  return hits;
}

function overlay(container, rect, className, color, label) {
  const [x0, y0, x1, y1] = rect;
  const mark = document.createElement('span');
  mark.className = className;
  mark.style.left = `${Math.min(x0, x1)}px`;
  mark.style.top = `${Math.min(y0, y1)}px`;
  mark.style.width = `${Math.abs(x1 - x0)}px`;
  mark.style.height = `${Math.abs(y1 - y0)}px`;
  if (color) mark.style.backgroundColor = color;
  if (label) mark.title = label;
  mark.setAttribute('aria-hidden', 'true');
  container.append(mark);
  return mark;
}

function revealBounds(stage, bounds) {
  const box = stage.getBoundingClientRect();
  const left = box.left + stage.clientLeft;
  const right = left + stage.clientWidth;
  if (bounds.width > stage.clientWidth) {
    stage.scrollLeft += (bounds.left + bounds.right - left - right) / 2;
  } else if (bounds.left < left) {
    stage.scrollLeft += bounds.left - left;
  } else if (bounds.right > right) {
    stage.scrollLeft += bounds.right - right;
  }

  const top = box.top + stage.clientTop;
  const bottom = top + stage.clientHeight;
  if (bounds.top >= top && bounds.bottom <= bottom) return;
  stage.scrollTop += (bounds.top + bounds.bottom - top - bottom) / 2;
}

function paintSearch(container, spans, matches) {
  const origin = container.getBoundingClientRect();
  const fragment = document.createDocumentFragment();
  const marks = new Map();
  for (const match of matches) {
    const nodes = [];
    for (const piece of match.pieces) {
      const span = spans[piece.index];
      const text = span?.firstChild;
      if (text?.nodeType !== Node.TEXT_NODE || piece.to > text.length) continue;
      const range = document.createRange();
      range.setStart(text, piece.from);
      range.setEnd(text, piece.to);
      for (const rect of range.getClientRects()) {
        const box = [rect.left - origin.left, rect.top - origin.top, rect.right - origin.left, rect.bottom - origin.top];
        nodes.push(overlay(fragment, box, 'pdf-search-hit'));
      }
    }
    marks.set(match, nodes);
  }
  container.append(fragment);
  return marks;
}

async function paintInternalLinks(container, page, viewport, state) {
  const annotations = await page.getAnnotations({ intent: 'display' });
  if (!container.isConnected) return;
  for (const annotation of annotations) {
    const { dest, rect, subtype, contentsObj } = annotation;
    if (subtype !== 'Link' || (!Array.isArray(dest) && !(typeof dest === 'string' && dest.length)) ||
        rect?.length !== 4 || !rect.every(Number.isFinite)) continue;
    const [x0, y0, x1, y1] = viewportRectangle(viewport, rect);
    if (Math.abs(x1 - x0) < 1 || Math.abs(y1 - y0) < 1) continue;
    const id = String(state.links.size + 1);
    const link = document.createElement('button');
    const label = contentsObj?.str?.trim() || annotation.overlaidText?.trim() || `Internal PDF link ${id}`;
    link.type = 'button';
    link.className = 'pdf-internal-link';
    link.dataset.desktop = 'open-pdf-link';
    link.dataset.value = id;
    link.setAttribute('role', 'link');
    link.setAttribute('aria-label', label);
    link.title = label;
    link.style.left = `${Math.min(x0, x1)}px`;
    link.style.top = `${Math.min(y0, y1)}px`;
    link.style.width = `${Math.abs(x1 - x0)}px`;
    link.style.height = `${Math.abs(y1 - y0)}px`;
    state.links.set(id, dest);
    container.append(link);
  }
}

export function pdfLinkDestination(container, id) {
  return rendered.get(container)?.links.get(id);
}

function pageViewport(page, stage, { zoom, fit, rotation }) {
  const angle = (page.rotate + rotation) % 360;
  const natural = page.getViewport({ scale: 1, rotation: angle });
  const baseWidth = Math.min(780, Math.max(220, stage.clientWidth - 50));
  let scale = zoom * baseWidth / natural.width;
  if (fit) {
    const padding = getComputedStyle(stage);
    const width = stage.clientWidth - parseFloat(padding.paddingLeft) - parseFloat(padding.paddingRight);
    scale = Math.max(1, width) / natural.width;
    if (fit === 'page') {
      const height = stage.clientHeight - parseFloat(padding.paddingTop) - parseFloat(padding.paddingBottom);
      scale = Math.min(scale, Math.max(1, height) / natural.height);
    }
  }
  return { viewport: page.getViewport({ scale, rotation: angle }), baseWidth, angle };
}

export async function measurePdfPage(pdf, number, stage, options) {
  const page = await pdf.getPage(number);
  const { viewport } = pageViewport(page, stage, options);
  return { width: viewport.width, height: viewport.height };
}

export async function paintPdf(container, pdf, number, options, annotations) {
  const page = await pdf.getPage(number);
  if (!container.isConnected) return;
  const { viewport, baseWidth, angle } = pageViewport(page, container.parentElement, options);
  // Leave very large pages at their requested display size while bounding the bitmap.
  const density = Math.min(2, window.devicePixelRatio || 1, 8192 / Math.max(viewport.width, viewport.height),
    Math.sqrt(12_000_000 / (viewport.width * viewport.height)));
  const canvas = document.createElement('canvas');
  canvas.width = Math.ceil(viewport.width * density);
  canvas.height = Math.ceil(viewport.height * density);
  canvas.style.width = `${viewport.width}px`;
  canvas.style.height = `${viewport.height}px`;
  container.style.width = canvas.style.width;
  container.style.height = canvas.style.height;
  container.style.setProperty('--total-scale-factor', viewport.scale * viewport.userUnit);
  container.append(canvas);

  const textContainer = document.createElement('div');
  textContainer.className = 'pdf-text-layer';
  container.append(textContainer);
  const task = page.render({ canvas, viewport, transform: density === 1 ? undefined : [density, 0, 0, density, 0, 0] });
  let layer;
  let cancelled = false;
  const cancel = () => {
    cancelled = true;
    task.cancel();
    layer?.cancel();
  };
  painting.set(container, cancel);
  try {
    const text = pageContent(pdf, number).then(content => {
      if (cancelled || !container.isConnected) return;
      layer = new TextLayer({ textContentSource: content, container: textContainer, viewport });
      const sideways = angle % 180 !== 0;
      textContainer.style.width = sideways ? canvas.style.height : canvas.style.width;
      textContainer.style.height = sideways ? canvas.style.width : canvas.style.height;
      return layer.render();
    });
    await Promise.all([task.promise, text]);
  } catch (error) {
    cancel();
    throw error;
  } finally {
    painting.delete(container);
  }
  if (!container.isConnected || !layer) return;
  const state = { number, viewport, textContainer, textDivs: layer.textDivs,
    matches: [], marks: new Map(), current: null, passage: null, passageMarks: [], links: new Map() };
  rendered.set(container, state);
  void paintInternalLinks(container, page, viewport, state).catch(() => {});
  updatePdfAnnotations(container, pendingAnnotations.get(container) ?? annotations);
  pendingAnnotations.delete(container);
  return viewport.width / baseWidth;
}

function viewportRectangle(viewport, [x0, y0, x1, y1]) {
  return [...viewport.convertToViewportPoint(x0, y0), ...viewport.convertToViewportPoint(x1, y1)];
}

export function updatePdfMarks(container, matches, currentMatch, passage, revealMatch = true) {
  const page = rendered.get(container);
  if (!page) return false;
  if (matches.length !== page.matches.length || matches.some((match, index) => match !== page.matches[index])) {
    for (const nodes of page.marks.values()) for (const mark of nodes) mark.remove();
    page.marks = paintSearch(container, page.textDivs, matches);
    page.matches = matches;
    page.current = null;
  }
  if (page.current !== currentMatch) {
    for (const mark of page.marks.get(page.current) ?? []) mark.classList.remove('current');
    for (const mark of page.marks.get(currentMatch) ?? []) mark.classList.add('current');
    page.current = currentMatch;
  }
  const activePassage = passage?.pageIndex === page.number - 1 ? passage : null;
  if (page.passage !== activePassage) {
    for (const mark of page.passageMarks) mark.remove();
    const rects = Array.isArray(activePassage?.rects) ? activePassage.rects.filter(rect =>
      Array.isArray(rect) && rect.length === 4 && rect.every(Number.isFinite)) : [];
    page.passageMarks = rects.map(rect =>
      overlay(container, viewportRectangle(page.viewport, rect), 'pdf-passage-target'));
    page.passage = activePassage;
  }
  const stage = container.parentElement;
  if (activePassage) {
    if (activePassage.point) {
      const [x, y] = activePassage.point;
      const [pageLeft, , , pageTop] = page.viewport.viewBox;
      const [left, top] = page.viewport.convertToViewportPoint(x ?? pageLeft, y ?? pageTop);
      const box = container.getBoundingClientRect();
      revealBounds(stage, new DOMRect(box.left + left, box.top + top, 1, 1));
    } else if (page.passageMarks.length) {
      revealBounds(stage, page.passageMarks[0].getBoundingClientRect());
    } else {
      stage.scrollTop += container.getBoundingClientRect().top - stage.getBoundingClientRect().top;
    }
    return true;
  }
  const selected = page.marks.get(currentMatch)?.[0];
  if (selected && revealMatch) revealBounds(stage, selected.getBoundingClientRect());
  return Boolean(selected && revealMatch);
}

export function updatePdfAnnotations(container, annotations) {
  const page = rendered.get(container);
  if (!page) {
    pendingAnnotations.set(container, annotations);
    return;
  }
  for (const mark of container.querySelectorAll('.pdf-highlight')) mark.remove();
  for (const annotation of annotations.filter(item => item.position?.pageIndex === page.number - 1)) {
    if (!Array.isArray(annotation.position.rects)) continue;
    for (const rect of annotation.position.rects) {
      if (!Array.isArray(rect) || rect.length !== 4 || !rect.every(Number.isFinite)) continue;
      const [x0, y0, x1, y1] = viewportRectangle(page.viewport, rect);
      const left = Math.min(x0, x1), right = Math.max(x0, x1);
      const top = Math.min(y0, y1), bottom = Math.max(y0, y1);
      let box = [left, top, right, bottom];
      if (annotation.kind === 5) {
        // Keep the underline on the edge that was below the text in PDF coordinates.
        switch (page.viewport.rotation) {
          case 90: box = [left, top, left + 2, bottom]; break;
          case 180: box = [left, top, right, top + 2]; break;
          case 270: box = [right - 2, top, right, bottom]; break;
          default: box = [left, bottom - 2, right, bottom];
        }
      }
      const color = /^#[0-9a-f]{6}$/i.test(annotation.color) ? annotation.color : '#ffcc66';
      overlay(container, box, 'pdf-highlight', color, annotation.text || annotation.comment);
    }
  }
}

export function selectedText(container) {
  const page = rendered.get(container);
  const selection = window.getSelection();
  if (!page || !selection?.rangeCount || !selection.toString().trim()) return null;
  const range = selection.getRangeAt(0);
  if (!page.textContainer.contains(range.startContainer) || !page.textContainer.contains(range.endContainer)) return null;
  const origin = container.getBoundingClientRect();
  return selectionPosition(page, origin, selection.toString().trim(), [...range.getClientRects()]);
}

export function selectedMatch(container, match) {
  const page = rendered.get(container);
  if (!page || page.number !== match?.page) return null;
  const marks = page.marks.get(match);
  if (!marks?.length) return null;
  return selectionPosition(page, container.getBoundingClientRect(), match.text, marks.map(mark => mark.getBoundingClientRect()));
}

function selectionPosition(page, origin, text, bounds) {
  const rects = bounds.filter(rect => rect.width > .5 && rect.height > .5).map(rect => {
    const start = page.viewport.convertToPdfPoint(rect.left - origin.left, rect.top - origin.top);
    const end = page.viewport.convertToPdfPoint(rect.right - origin.left, rect.bottom - origin.top);
    return [Math.min(start[0], end[0]), Math.min(start[1], end[1]), Math.max(start[0], end[0]), Math.max(start[1], end[1])];
  });
  return rects.length ? { text, pageIndex: page.number - 1, rects } : null;
}

export function cropRegion(container, [x1, y1, x2, y2]) {
  const page = rendered.get(container);
  const canvas = container.querySelector('canvas');
  if (!page || !canvas) return null;
  const bounds = canvas.getBoundingClientRect();
  const scale = canvas.width / bounds.width;
  const clamp = (point, max) => Math.min(max, Math.max(0, point));
  const left = clamp(Math.min(x1, x2) - bounds.left, bounds.width);
  const right = clamp(Math.max(x1, x2) - bounds.left, bounds.width);
  const top = clamp(Math.min(y1, y2) - bounds.top, bounds.height);
  const bottom = clamp(Math.max(y1, y2) - bounds.top, bounds.height);
  if (right - left < 6 || bottom - top < 6) return null;
  const limit = Math.min(scale, 1500 / Math.max(right - left, bottom - top));
  const image = document.createElement('canvas');
  image.width = Math.ceil((right - left) * limit);
  image.height = Math.ceil((bottom - top) * limit);
  image.getContext('2d').drawImage(canvas, left * scale, top * scale,
    (right - left) * scale, (bottom - top) * scale, 0, 0, image.width, image.height);
  const a = page.viewport.convertToPdfPoint(left, top);
  const b = page.viewport.convertToPdfPoint(right, bottom);
  return { pageIndex: page.number - 1, rects: [[Math.min(a[0], b[0]), Math.min(a[1], b[1]),
    Math.max(a[0], b[0]), Math.max(a[1], b[1])]], image: image.toDataURL('image/jpeg', 0.9) };
}
