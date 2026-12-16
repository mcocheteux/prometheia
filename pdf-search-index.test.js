import assert from 'node:assert/strict';
import test from 'node:test';
import { findPageMatches, indexPageText, pdfSearchPattern } from './pdf-search-index.js';

const item = (str, x, y, width, hasEOL = false) => ({
  str, transform: [1, 0, 0, 1, x, y], width, height: 10, hasEOL,
});

test('PDF search keeps spans aligned with text layer items across gaps and lines', () => {
  const page = indexPageText([
    item('An', 0, 20, 10),
    { type: 'beginMarkedContent' },
    item('atomy', 10, 20, 25, true),
    item('', 0, 10, 0),
    item('of', 0, 10, 10),
    item('memory', 15, 10, 30),
  ]);
  assert.equal(page.text, 'Anatomy of memory');
  assert.deepEqual([...findPageMatches(page, pdfSearchPattern('ATOMY   OF MEM'), 7)], [{
    page: 7,
    pieces: [{ index: 1, from: 0, to: 5 }, { index: 3, from: 0, to: 2 }, { index: 4, from: 0, to: 3 }],
    text: 'atomy of mem',
  }]);
});

test('PDF search treats punctuation literally and preserves UTF-16 offsets', () => {
  const page = indexPageText([item('😀 [é] [É] e', 0, 0, 40)]);
  assert.deepEqual([...findPageMatches(page, pdfSearchPattern('[É]'), 1)], [
    { page: 1, pieces: [{ index: 0, from: 3, to: 6 }], text: '[é]' },
    { page: 1, pieces: [{ index: 0, from: 7, to: 10 }], text: '[É]' },
  ]);
  assert.equal(pdfSearchPattern('   '), null);
});
