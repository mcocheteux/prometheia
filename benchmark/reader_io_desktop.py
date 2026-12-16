#!/usr/bin/env python3
"""Compare first-page latency and memory for a large PDF in two Linux builds."""

import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import statistics
import subprocess as sp
import time

import linux_desktop as desktop


TITLE = 'Field atlas for reader I/O'
PHRASE = 'landmark recovery protocol'
MARKER = '640x175+290+95'


def prepare_library(catalog, pdf, destination):
    shutil.copytree(catalog / 'pdfs', destination / 'pdfs')
    database = (catalog.resolve() / 'library.sqlite').as_uri() + '?mode=ro&immutable=1'
    with closing(sqlite3.connect(database, uri=True)) as source, closing(sqlite3.connect(destination / 'library.sqlite')) as output:
        source.backup(output)
        with pdf.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        shutil.copyfile(pdf, destination / 'pdfs' / f'{digest}.pdf')
        with output:
            output.execute(
                "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES ('bench:atlas',?,'journalArticle','[]','{}','[]')",
                (TITLE,))
            output.execute(
                "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES ('bench:atlas:pdf','bench:atlas','Field atlas','atlas.pdf',?)",
                (digest,))


def owns_pdf(pid):
    for handle in Path(f'/proc/{pid}/fd').iterdir():
        try:
            if Path(os.readlink(handle)).suffix == '.pdf':
                return True
        except FileNotFoundError:
            pass
    return False


def measure(binary, library, folder):
    desktop.PROMETHEIA = binary
    desktop.SEARCH = TITLE
    shutil.copytree(library, folder / 'data/com.mattiko.prometheia')
    proc, wid = desktop.launch('Prometheia', folder)
    try:
        # Give the copied library time to open before starting the process-tree samples.
        time.sleep(2)
        library_pss = desktop.memory_pss(proc.pid)
        desktop.search_focus('Prometheia', wid)
        query = desktop.clipboard()
        try:
            desktop.x('key', 'ctrl+v')
            time.sleep(.45)
            desktop.x('mousemove', 760, 70)
            start = time.perf_counter()
            desktop.x('key', 'Return')
            desktop.wait_for(lambda: len(desktop.SWATCH.findall(desktop.frame(MARKER))) > 1200,
                             'first atlas page')
            first_page = desktop.elapsed(start)
            reader_pss = desktop.memory_pss(proc.pid)
        finally:
            query.terminate()
            query.wait()

        desktop.x('key', 'ctrl+f')
        desktop.SEARCH = PHRASE
        query = desktop.clipboard()
        try:
            desktop.x('key', 'ctrl+v')
            time.sleep(3)
            sp.run(['import', '-window', 'root', str(folder / 'reader-search.png')], check=True)
        finally:
            query.terminate()
            query.wait()

        held = owns_pdf(proc.pid)
        desktop.x('mousemove', 202, 20, 'click', 1)
        desktop.wait_for(lambda: not owns_pdf(proc.pid), 'reader PDF file closed')
        return dict(first_page_ms=first_page, library_pss_mib=library_pss, reader_pss_mib=reader_pss,
                    open_pdf_handles=int(held))
    finally:
        desktop.close('Prometheia', proc, wid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('baseline', type=Path, help='Previously packaged Prometheia executable')
    parser.add_argument('candidate', type=Path, help='New packaged Prometheia executable')
    parser.add_argument('catalog', type=Path, help='Closed fixture directory with library.sqlite and pdfs/')
    parser.add_argument('atlas', type=Path, help='PDF made by make_reader_fixture.py')
    parser.add_argument('--trials', type=int, default=3)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error('--trials must be positive')
    run = desktop.ROOT.resolve() / 'reader-io'
    run.mkdir()
    library = run / 'source'
    prepare_library(args.catalog, args.atlas, library)
    results = {'baseline': [], 'candidate': []}
    for trial in range(args.trials):
        order = ('baseline', 'candidate') if trial % 2 == 0 else ('candidate', 'baseline')
        for label in order:
            sample = measure(getattr(args, label).resolve(), library, run / f'{label}-{trial}')
            results[label].append(sample)
            print(label, sample, flush=True)
            (run / 'timings.json').write_text(json.dumps(results, indent=2) + '\n')
    for label, rows in results.items():
        print(label, {key: statistics.median(row[key] for row in rows) for key in rows[0]}, flush=True)


if __name__ == '__main__':
    main()
