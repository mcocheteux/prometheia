#!/usr/bin/env python3
"""Measure a populated GPUI library probe against the Tauri desktop on Linux."""

import argparse
import json
from pathlib import Path
import shutil
import statistics
import subprocess as sp
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import linux_desktop as desktop


def measure(variant, args, folder):
    library = folder / 'data/com.mattiko.prometheia'
    library.mkdir(parents=True)
    shutil.copy2(args.catalog / 'library.sqlite', library / 'library.sqlite')
    shutil.copytree(args.catalog / 'pdfs', library / 'pdfs')
    if variant == 'GPUI library probe':
        with (folder / 'app.log').open('wb') as log:
            proc = sp.Popen([args.probe.resolve(), library], stdout=log, stderr=sp.STDOUT)
        try:
            desktop.window('^Prometheia library probe$')
        except Exception:
            proc.terminate()
            proc.wait(timeout=10)
            raise
    else:
        desktop.PROMETHEIA = args.prometheia.resolve()
        proc, _ = desktop.launch('Prometheia', folder)
    try:
        # Match dark text in the results area. This excludes the top bar and sidebar.
        desktop.wait_for(lambda: len(desktop.INK.findall(desktop.frame('400x200+254+128'))) > 350,
                         f'{variant} visible library rows')
        pss = desktop.memory_pss(proc.pid)
        sp.run(['import', '-window', 'root', str(folder / 'library.png')], check=True)
        return pss
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('probe', type=Path, help='Compiled native library probe')
    parser.add_argument('prometheia', type=Path, help='Executable from the unpacked Linux package')
    parser.add_argument('catalog', type=Path, help='Closed synthetic library with library.sqlite and pdfs/')
    parser.add_argument('--trials', type=int, default=3)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error('--trials must be positive')
    run = desktop.ROOT.resolve() / 'native-shell'
    run.mkdir()
    results = {'GPUI library probe': [], 'Prometheia desktop': []}
    for trial in range(args.trials):
        variants = tuple(results) if trial % 2 == 0 else tuple(reversed(results))
        for variant in variants:
            path = run / f'{variant.lower().replace(" ", "-")}-{trial}'
            value = measure(variant, args, path)
            results[variant].append(value)
            print(variant, value, flush=True)
            (run / 'memory.json').write_text(json.dumps(results, indent=2) + '\n')
    print({name: statistics.median(values) for name, values in results.items()}, flush=True)


if __name__ == '__main__':
    main()
