#!/usr/bin/env python3
"""Compare Linux desktop startup and warm PDF link forwarding in two packages."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlencode

from linux_desktop import SWATCH, frame, process_tree, wait_for

METRICS = (
    "startup_ms", "app_anon_mib", "tree_anon_mib", "tree_pss_mib",
    "forward_exit_ms", "linked_page_ms",
)
PSS = re.compile(r"^(Pss(?:_Anon)?):\s+(\d+) kB", re.M)


def process_memory(pid):
    time.sleep(3)
    samples = []
    for _ in range(3):
        owners = process_tree(pid)
        try:
            values = {
                owner: {key: int(kb) / 1024 for key, kb in PSS.findall(
                    Path(f"/proc/{owner}/smaps_rollup").read_text())}
                for owner in owners
            }
        except (FileNotFoundError, ProcessLookupError):
            continue
        if owners == process_tree(pid):
            samples.append((
                values[pid]["Pss_Anon"],
                sum(item["Pss_Anon"] for item in values.values()),
                sum(item["Pss"] for item in values.values()),
            ))
        time.sleep(0.25)
    if not samples:
        raise RuntimeError("The app process tree changed throughout memory sampling.")
    return tuple(round(statistics.median(column), 2) for column in zip(*samples))


def measure(binary, fixture):
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        library = folder / "data/com.mattiko.prometheia"
        shutil.copytree(fixture, library)
        with closing(sqlite3.connect(library / "library.sqlite")) as db:
            attachment = db.execute("SELECT id FROM attachments ORDER BY id LIMIT 1").fetchone()[0]
        link = "prometheia://open?" + urlencode({"attachment": attachment, "page": 1})
        env = dict(os.environ, HOME=work, XDG_DATA_HOME=str(library.parent), PROMETHEIA_VERIFY_DESKTOP="1")
        log = folder / "desktop.log"
        with log.open("wb") as stream:
            start = time.perf_counter()
            app = subprocess.Popen([binary], stdout=stream, stderr=subprocess.STDOUT, env=env)
            try:
                wait_for(lambda: b"Prometheia desktop ready" in log.read_bytes(), "desktop readiness")
                startup = (time.perf_counter() - start) * 1000
                memory = process_memory(app.pid)

                start = time.perf_counter()
                subprocess.run([binary, link], stdout=stream, stderr=subprocess.STDOUT, env=env,
                               check=True, timeout=5)
                forwarded = (time.perf_counter() - start) * 1000
                wait_for(lambda: len(SWATCH.findall(frame("520x500+420+225"))) > 1200, "linked PDF page")
                linked = (time.perf_counter() - start) * 1000
            finally:
                app.terminate()
                try:
                    app.wait(timeout=12)
                except subprocess.TimeoutExpired:
                    app.kill()
                    app.wait(timeout=5)
                    raise
    return (round(startup, 1), *memory, round(forwarded, 1), round(linked, 1))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path, help="Extracted baseline executable")
    parser.add_argument("candidate", type=Path, help="Extracted candidate executable")
    parser.add_argument("fixture", type=Path, help="Closed Prometheia library from the desktop benchmark")
    parser.add_argument("--trials", type=int, default=7)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    binaries = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    samples = {name: {metric: [] for metric in METRICS} for name in binaries}
    for trial in range(args.trials):
        order = binaries if trial % 2 == 0 else reversed(binaries)
        for name in order:
            values = measure(binaries[name], args.fixture)
            for metric, value in zip(METRICS, values, strict=True):
                samples[name][metric].append(value)
            print(name, *values, file=sys.stderr, flush=True)
    print(json.dumps(samples, indent=2))


if __name__ == "__main__":
    main()
