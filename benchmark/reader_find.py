#!/usr/bin/env python3
"""Compare same-page Find in PDF navigation in two compiled desktop frontends."""

import argparse
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
from statistics import median

from playwright.sync_api import expect, sync_playwright

from library_typing import serve
from linux_pdf_search import fixture


INIT = """
(() => {
  const title = 'Reader find fixture';
  const reference = {
    id: 'report', title, kind: 'journalArticle', fields: {}, collections: [], authors: [],
    starred: false, tags: [], annotations: [], notes: [],
    attachments: [{ id: 'report-pdf', title, filename: 'report.pdf', available: true }],
  };
  let intent = { type: 'open', source: { attachment: 'report-pdf', page: '1' } };
  window.startFixture = bytes => {
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async name => {
        if (name === 'library_snapshot') return { references: [reference], collections: [] };
        if (name === 'research_action') return { inbox: [], merged: {}, searches: [], projects: [] };
        if (name === 'take_startup_intent') {
          const pending = intent;
          intent = null;
          return pending;
        }
        if (name === 'open_reader_pdf') return bytes;
        return null;
      },
    };
  };
})();
"""

MEASURE = """
async steps => {
  const root = document.querySelector('#app');
  const currentMark = () => root.querySelector('.pdf-search-hit.current');
  const canvas = () => root.querySelector('.pdf-page canvas');
  const field = () => root.querySelector('#pdf-query');
  const initialCanvas = canvas();
  const elapsed = [];
  for (let index = 2; index < steps + 2; index++) {
    await new Promise((resolve, reject) => {
      const expected = index + ' of 120';
      const status = () => root.querySelector('.find-status').textContent;
      const observer = new MutationObserver(() => {
        const mark = currentMark();
        if (status() !== expected || !mark) return;
        observer.disconnect();
        clearTimeout(timeout);
        if (!mark.getBoundingClientRect().width || document.activeElement !== field() ||
            root.querySelector('.pdf-page').dataset.page !== '1') {
          reject(new Error('Match selection lost layout, focus, or the current page.'));
          return;
        }
        elapsed.push(Number((performance.now() - start).toFixed(3)));
        resolve();
      });
      const timeout = setTimeout(() => {
        observer.disconnect();
        reject(new Error('Timed out waiting for ' + expected));
      }, 5000);
      observer.observe(root, { subtree: true, childList: true, attributes: true, attributeFilter: ['class'] });
      const start = performance.now();
      field().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    });
  }
  return { elapsed, retainedCanvas: canvas() === initialCanvas };
}
"""


def measure(browser, url, document, steps):
    with browser.new_context(viewport={"width": 1360, "height": 900}) as context:
        page = context.new_page()
        page.add_init_script(INIT + f"\nwindow.startFixture({json.dumps(list(document))});")
        page.goto(url)
        expect(page.locator(".pdf-text-layer span").first).to_be_attached(timeout=12000)
        page.keyboard.press("Control+f")
        search = page.locator("#pdf-query")
        search.fill("calibrated")
        expect(page.locator(".find-status")).to_have_text("1 of 120")
        expect(page.locator(".pdf-search-hit.current")).to_be_visible()
        search.press("Shift+Enter")
        expect(page.locator(".reader-page-status")).to_have_text("Page 2 of 2")
        expect(page.locator(".pdf-search-hit.current")).to_be_visible()
        search.press("Enter")
        expect(page.locator(".reader-page-status")).to_have_text("Page 1 of 2")
        expect(page.locator(".find-status")).to_have_text("1 of 120")
        expect(page.locator(".pdf-search-hit.current")).to_be_visible()
        return page.evaluate(MEASURE, steps)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    document = fixture(count=2)
    reply = len(document).to_bytes(8, "little") + bytes(4) + document
    steps = 18
    with ExitStack() as stack:
        pw = stack.enter_context(sync_playwright())
        browser = pw.chromium.launch()
        urls = {label: stack.enter_context(serve(path.resolve(strict=True)))
                for label, path in (("baseline", args.baseline), ("candidate", args.candidate))}
        trials = {label: [] for label in urls}
        for pair in range(7):
            for label in (urls if pair % 2 == 0 else reversed(urls)):
                trial = measure(browser, urls[label], reply, steps)
                trials[label].append(trial)
        browser_version = browser.version
        browser.close()
    assert all(trial["retainedCanvas"] for trial in trials["candidate"])
    print(json.dumps({
        "chromium": browser_version,
        "fixture_sha256": hashlib.sha256(document).hexdigest(),
        "steps_per_trial": steps,
        "median_ms": {label: median(value for trial in rows for value in trial["elapsed"])
                      for label, rows in trials.items()},
        "trials": trials,
    }, indent=2))


if __name__ == "__main__":
    main()
