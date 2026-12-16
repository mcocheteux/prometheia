import { isBibliographyReference } from './citation-keys.js';
import { year } from './library-view.js';
import { button, escape, quiet, value } from './reading-ui.js';

export function collectionScope(id, collections, selected) {
  return `<label class="research-scope">Folder<select id="${id}">
    <option value="">Entire library</option>${collections.map(collection =>
      `<option value="${escape(collection.id)}" ${selected === collection.id ? 'selected' : ''}>${escape(collection.name)}</option>`).join('')}</select></label>`;
}

function increment(counts, key) {
  counts.set(key, (counts.get(key) || 0) + 1);
}

function rankedList(entries, action) {
  const scale = entries[0][1];
  return `<ol class="stats-ranking">${entries.map(([label, count]) => `<li>
    ${button(action, `<span>${escape(label)}</span><strong>${count.toLocaleString()}</strong>
      <i aria-hidden="true" style="--bar:${100 * count / scale}%"></i>`, '', 'stats-bar', value(label))}
  </li>`).join('')}</ol>`;
}

export function libraryStats(library, collection, topics) {
  const papers = library.references.filter(item => isBibliographyReference(item) &&
    (!collection || item.collections.includes(collection)));
  const authors = new Map();
  const names = new Map();
  const decades = new Map();
  let withPdf = 0;
  let unknown = 0;
  for (const paper of papers) {
    const paperNames = new Set();
    for (const name of paper.authors) {
      const label = name.trim().replace(/\s+/gu, ' ');
      if (!label) continue;
      const key = label.normalize('NFC').toLowerCase();
      if (!names.has(key)) names.set(key, label);
      paperNames.add(key);
    }
    for (const name of paperNames) increment(authors, name);
    if (paper.attachments.some(file => file.available)) withPdf++;
    const published = Number(year(paper));
    if (published) increment(decades, Math.floor(published / 10) * 10);
    else unknown++;
  }
  const metrics = [['References', papers.length], ['Distinct author names', authors.size], ['References with PDFs', withPdf]];
  const years = [...decades].sort(([a], [b]) => a - b);
  const max = Math.max(1, ...decades.values());
  const topAuthors = [...authors].sort((a, b) => b[1] - a[1] || names.get(a[0]).localeCompare(names.get(b[0])))
    .slice(0, 6).map(([name, count]) => [names.get(name), count]);
  const topTopics = topics?.groups?.slice(0, 6).map(group => [group.label, group.paper_count]);
  return `<div class="research-page-heading"><h1 tabindex="-1">Library stats</h1>
    ${collectionScope('stats-scope', library.collections, collection)}</div>
  <dl class="stats-summary">${metrics.map(([label, count]) =>
    `<div><dt>${label}</dt><dd>${count.toLocaleString()}</dd></div>`).join('')}</dl>
  <div class="stats-breakdowns${years.length <= 3 ? ' stats-compact' : ''}">
  <section class="stats-publication"><h2>Publications by decade</h2>
    ${years.length ? `<ul class="stats-decades" aria-label="Publications by decade">${years.map(([decade, count]) =>
      `<li><strong>${count.toLocaleString()}</strong><div aria-hidden="true"><i style="--bar:${100 * count / max}%"></i></div><span>${decade}s</span></li>`).join('')}</ul>`
      : quiet('No publication years recorded in this collection.')}
    ${unknown ? quiet(`${unknown.toLocaleString()} without a publication year`) : ''}
  </section>
    <section><h2>Most represented authors</h2>${topAuthors.length ? rankedList(topAuthors, 'stats-author') : quiet('No authors recorded in this collection.')}</section>
    <section><h2>Recurring topics</h2>${topics?.error ? `<p role="status">${escape(topics.error)}</p>${button('stats-retry', 'Retry', '', 'secondary small-button')}` :
      topics?.loading ? '<p class="muted" role="status">Finding topics…</p>' :
      topTopics?.length ? rankedList(topTopics, 'stats-topic') : quiet('No recurring topics in this collection.')}
    </section>
  </div>`;
}
