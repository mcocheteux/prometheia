import { pdfSource } from './desktop.js';

const previews = new Map();
const loading = new Map();
const previewLimit = 24;

function cachedPreview(key, attachment) {
  const cached = previews.get(key);
  // A new library snapshot replaces attachment objects, invalidating changed files.
  if (cached?.attachment !== attachment) return;
  previews.delete(key);
  previews.set(key, cached);
  return cached;
}

async function renderPreview(attachment, page, signal) {
  try {
    const { renderPdfPagePreview } = await import('./pdf-reader.js');
    if (signal.aborted) return null;
    const source = await pdfSource(attachment.id, true);
    if (signal.aborted) {
      await source.close?.();
      return null;
    }
    return await renderPdfPagePreview(source, signal, page);
  } catch {
    // The reader action stays available if the thumbnail fails.
    return null;
  }
}

function subscribePreview(key, attachment, page, show) {
  const cached = cachedPreview(key, attachment);
  if (cached) {
    show(cached.url);
    return;
  }

  let request = loading.get(key);
  if (request?.attachment !== attachment) {
    const controller = new AbortController();
    const consumers = new Set();
    request = { attachment, controller, consumers };
    const pending = request;
    loading.set(key, pending);
    void renderPreview(attachment, page, controller.signal).then(url => {
      if (loading.get(key) === pending) {
        loading.delete(key);
        previews.set(key, { attachment, url });
        if (previews.size > previewLimit) previews.delete(previews.keys().next().value);
      }
      for (const consumer of consumers) consumer(url);
    });
  }
  request.consumers.add(show);
  return () => {
    request.consumers.delete(show);
    if (request.consumers.size) return;
    if (loading.get(key) === request) loading.delete(key);
    request.controller.abort();
  };
}

function previewSlot(show) {
  let stop;
  return (target, attachment, page = 1) => {
    stop?.();
    stop = undefined;
    if (!target || !attachment) return;
    const key = attachment.id + ':' + page;
    const cached = cachedPreview(key, attachment);
    if (cached) {
      show(target, cached.url);
      return;
    }

    let timer;
    let unsubscribe;
    const observer = new IntersectionObserver(([entry]) => {
      clearTimeout(timer);
      if (!entry.isIntersecting) return;
      timer = setTimeout(() => {
        observer.disconnect();
        if (!target.isConnected) return;
        unsubscribe = subscribePreview(key, attachment, page, url => {
          if (target.isConnected) show(target, url);
        });
      }, 360);
    });
    stop = () => {
      observer.disconnect();
      clearTimeout(timer);
      unsubscribe?.();
    };
    observer.observe(target);
  };
}

function showImage(target, url) {
  const image = new Image();
  image.src = url;
  image.alt = '';
  target.replaceChildren(image);
}

export const updatePdfPreview = previewSlot((button, url) => {
  if (url) showImage(button.querySelector('.inspector-preview-image'), url);
  else button.querySelector('strong').textContent = 'Preview unavailable';
});

export const updateReadingPreview = previewSlot((cover, url) => {
  if (url) showImage(cover, url);
});
