import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { linkedBibliography } from './linked-bibtex.js';

const digest = text => createHash('sha256').update(text).digest('hex');
const reference = (id, title, collections) => ({
  id, title, collections, kind: 'journalArticle', authors: ['Ada Lovelace'], creators: [],
  fields: { citationKey: 'ada2026', date: '2026' },
});

test('legacy links and collection links share keys and only the conflicted file pauses', async () => {
  const legacy = '/test/library.bib';
  const review = '/test/review.bib';
  const methods = '/test/methods.bib';
  const files = new Map([[legacy, 'legacy export']]);
  const writes = [];
  let stored = JSON.stringify({ path: legacy, digest: digest(files.get(legacy)), keys: { keeper: 'fixed-key' } });
  globalThis.localStorage = { getItem: () => stored, setItem: (_, value) => { stored = value; } };
  globalThis.window = { __TAURI_INTERNALS__: {
    invoke(name, { path, text, previous }) {
      assert.equal(name, 'update_linked_bibtex');
      if (files.has(path) && (!previous || digest(files.get(path)) !== previous)) {
        throw new Error('This bibliography changed outside Prometheia.');
      }
      writes.push(path);
      files.set(path, text);
      return digest(text);
    },
  } };

  let references = [
    reference('keeper', 'Kept paper', []),
    reference('alias', 'Earlier citation', ['review']),
    reference('comparison', 'Comparison paper', ['methods']),
    reference('other', 'Private working paper', []),
  ];
  let collections = [{ id: 'review' }, { id: 'methods' }];
  const aliases = { alias: 'keeper' };
  const notices = [];
  const bibliography = linkedBibliography(() => ({ references, collections, aliases }), paused => notices.push(paused));

  await bibliography.refresh();
  assert.match(files.get(legacy), /Private working paper/);
  assert.match(files.get(legacy), /fixed-key/);
  await bibliography.link(review, 'review');
  await bibliography.link(methods, 'methods');
  await assert.rejects(bibliography.link(methods, 'review'), /already linked/);
  const reviewBefore = files.get(review);
  const methodsBefore = files.get(methods);
  assert.match(reviewBefore, /Kept paper/);
  assert.match(reviewBefore, /Earlier citation/);
  assert.doesNotMatch(reviewBefore, /Comparison paper|Private working paper/);
  assert.match(methodsBefore, /Comparison paper/);
  assert.doesNotMatch(methodsBefore, /Kept paper|Private working paper/);
  assert.equal((reviewBefore.match(/fixed-key/g) || []).length, 1);

  writes.length = 0;
  references = references.map(row => row.id === 'other' ? { ...row, title: 'Private working paper revised' } : row);
  await bibliography.refresh();
  assert.deepEqual(writes, [legacy]);

  files.set(review, '% hand-edited by a colleague');
  references = references.map(row => ({ ...row, title: row.title + ' updated' }));
  await bibliography.refresh();
  assert.equal(files.get(review), '% hand-edited by a colleague');
  assert.match(files.get(methods), /Comparison paper updated/);
  assert.match(files.get(legacy), /Private working paper revised updated/);
  assert.deepEqual(bibliography.status().filter(row => row.error).map(row => row.path), [review]);
  assert.equal(notices.filter(Boolean).length, 1);
  await bibliography.refresh();
  assert.equal(notices.filter(Boolean).length, 1);

  files.set(review, reviewBefore);
  await bibliography.refresh(review);
  assert.match(files.get(review), /Kept paper updated/);
  assert.equal(bibliography.status().find(row => row.path === review).error, '');
  assert.equal(bibliography.reserveKeys().keeper, 'fixed-key');

  collections = collections.filter(row => row.id !== 'methods');
  await bibliography.refresh();
  assert.match(files.get(methods), /Comparison paper updated/);
  assert.match(bibliography.status().find(row => row.path === methods).error, /collection is unavailable/);
  await bibliography.stop(methods);
  assert.ok(files.has(methods));
  assert.deepEqual(JSON.parse(stored).links.map(item => item.path), [legacy, review]);
});
