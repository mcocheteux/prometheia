#!/usr/bin/env python3
"""Compare input-to-layout time for two compiled desktop frontends in Chromium."""

import argparse
from contextlib import contextmanager, ExitStack
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
from statistics import median
from threading import Thread

from playwright.sync_api import sync_playwright


class QuietHandler(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


@contextmanager
def serve(directory):
    with ThreadingHTTPServer(("127.0.0.1", 0), partial(QuietHandler, directory=directory)) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}"
        finally:
            server.shutdown()
            thread.join()


FIXTURE = """
(() => {
  const annotations = [{
    text: 'Métrique du dispositif. Valeurs répétées pour vérifier la méthode. '.repeat(39),
  }];
  const references = Array.from({length: 10000}, (_, index) => {
    const title = index < 2500 ? 'Spatial navigation' : 'Signal processing';
    const quartz = index < 300 ? ' Quartz' : '';
    return {
      id: String(index),
      title: title + quartz + ' ' + String(index).padStart(4, '0'),
      kind: 'journalArticle',
      authors: ['Ana Muñoz'],
      fields: {date:'2026', abstractNote:'Independent field evaluation of the calibration protocol.'},
      annotations: index % 5 === 0 ? annotations : [],
      notes: [], attachments: [], tags: [], collections: [],
    };
  });
  window.__TAURI_INTERNALS__ = {
    transformCallback: () => 1,
    invoke: async name => {
      if (name === 'library_snapshot') return {references, collections: []};
      if (name === 'research_action') return {inbox: [], merged: {}, searches: [], projects: []};
      if (name === 'sync_status') return {target: null};
      return null;
    },
  };
})();
"""

MEASURE = """
queries => {
  const input = document.querySelector('#desktop-query');
  const results = [];
  const samples = [];
  input.focus();
  for (const query of queries) {
    const start = performance.now();
    input.value = query;
    input.dispatchEvent(new InputEvent('input', {bubbles:true}));
    document.querySelector('.workspace-content').getBoundingClientRect();
    samples.push(performance.now() - start);
    if (document.activeElement !== input) throw new Error('Search focus was lost');
    results.push({
      count: document.querySelector('.page-title p').textContent,
      names: [...document.querySelectorAll('.paper-row strong')].map(row => row.textContent),
    });
  }
  input.value = '';
  input.dispatchEvent(new InputEvent('input', {bubbles:true}));
  return {results, samples};
}
"""

QUERIES = [
    "s", "sp", "spa", "spat", "spati", "spatia", "spatial", "spatial ",
    "spatial n", "spatial na", "spatial nav", "spatial navigation",
    "spatial navigation q", "spatial navigation qu", "spatial navigation quartz",
    "spatial navigation quar", "navigation", '"spatial navigation"', "gesture",
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--trials", type=int, default=9)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    with sync_playwright() as pw, ExitStack() as stack:
        browser = pw.chromium.launch()
        stack.callback(browser.close)
        pages = {}
        for label in ("baseline", "candidate"):
            url = stack.enter_context(serve(getattr(args, label).resolve()))
            page = browser.new_page(viewport={"width": 1360, "height": 900}, locale="en-US")
            page.add_init_script(FIXTURE)
            page.goto(url)
            page.get_by_text("10000 references", exact=True).wait_for()
            pages[label] = page

        samples = {label: [] for label in pages}
        expected = None
        for trial in range(args.trials + 1):
            order = pages if trial % 2 == 0 else reversed(pages)
            for label in order:
                observation = pages[label].evaluate(MEASURE, QUERIES)
                if expected is None:
                    expected = observation["results"]
                assert observation["results"] == expected
                if trial:
                    samples[label].append([round(ms, 2) for ms in observation["samples"]])
        counts = [result["count"] for result in expected]
        assert counts[0] == "10000 references"
        assert counts[1] == "4000 references", counts
        assert counts[2:12] == ["2500 references"] * 10, counts
        assert counts[12:16] == ["740 references"] * 2 + ["300 references"] * 2, counts
        assert counts[16:] == ["2500 references", "2500 references", "0 references"]
        print(json.dumps({
            "chromium": browser.version,
            "trials": args.trials,
            "references": 10000,
            "with_long_annotations": 2000,
            "queries": QUERIES,
            "result_counts": counts,
            "median_sequence_ms": {
                label: round(median(map(sum, cases)), 2) for label, cases in samples.items()
            },
            "median_first_input_ms": {
                label: median(case[0] for case in cases) for label, cases in samples.items()
            },
            "samples_ms": samples,
        }, indent=2))


if __name__ == "__main__":
    main()
