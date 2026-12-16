#!/usr/bin/env python3
"""Measure the first raster from a PDFium runner in a fresh process."""

import argparse
import json
from pathlib import Path
import statistics
import subprocess as sp
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('runner', type=Path)
    parser.add_argument('pdf', type=Path, nargs='+')
    parser.add_argument('--trials', type=int, default=10)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error('--trials must be positive')
    if len({pdf.name for pdf in args.pdf}) != len(args.pdf):
        parser.error('PDF file names must be distinct')

    results = {}
    runner = args.runner.resolve()
    for pdf in args.pdf:
        command = [runner, pdf.resolve()]
        sp.run(command, check=True, stdout=sp.DEVNULL)
        samples = []
        for _ in range(args.trials):
            start = time.perf_counter()
            engine_ms = float(sp.check_output(command, text=True))
            samples.append(dict(engine_ms=engine_ms, process_ms=1000 * (time.perf_counter() - start)))
        results[pdf.name] = samples
        print(pdf.name, {key: statistics.median(row[key] for row in samples) for key in samples[0]})
    with args.output.open('x') as stream:
        json.dump(results, stream, indent=2)
        stream.write('\n')


if __name__ == '__main__':
    main()
