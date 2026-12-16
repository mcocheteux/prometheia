import { capturePage } from './capture.mjs';

const byId = id => document.getElementById(id);
const status = byId('status');
const open = byId('open');
const recovery = byId('recovery');
const copyStatus = byId('copy-status');

open.addEventListener('click', () => { recovery.open = true; });
byId('copy-link').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(open.href);
    copyStatus.textContent = 'Link copied. Paste it into your browser’s address bar to try again.';
  } catch {
    byId('manual-copy').hidden = false;
    const field = byId('capture-link');
    field.value = open.href;
    field.focus();
    field.select();
    copyStatus.textContent = 'Copy the selected link and paste it into your browser’s address bar.';
  }
});

async function preview() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab?.id || !/^https?:\/\//i.test(tab.url ?? '')) {
    status.textContent = 'Open a paper or a PDF on the web to capture it.';
    return;
  }
  let link;
  try {
    const [frame] = await chrome.scripting.executeScript({ target: { tabId: tab.id }, func: capturePage });
    link = frame?.result;
  } catch {
    const fallback = capturePage({ title: tab.title, querySelectorAll: () => [] }, tab.url);
    if (fallback && new URL(fallback).searchParams.has('pdfUrl')) link = fallback;
  }
  if (!link) {
    status.textContent = 'Chrome could not read this page. Try opening the article’s publisher page.';
    return;
  }
  const params = new URL(link).searchParams;
  const site = new URL(params.get('url')).hostname;
  const authors = params.getAll('author');
  byId('publication').textContent = [params.get('journal') || site, params.get('date')?.match(/^\d{4}/)?.[0]]
    .filter(Boolean).join(' · ');
  byId('paper-title').textContent = params.get('title');
  byId('authors').textContent = authors.length > 3 ? `${authors.slice(0, 3).join(', ')} et al.` : authors.join(', ');
  open.href = byId('retry').href = link;
  byId('reference').hidden = byId('actions').hidden = false;
  status.textContent = '';
}

preview().catch(() => {
  status.textContent = 'This tab couldn’t be read. Reopen the connector to try again.';
});
