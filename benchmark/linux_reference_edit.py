#!/usr/bin/env python3
"""Measure a title edit from Save changes to the updated inspector on Linux."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
from time import perf_counter

import linux_desktop as desktop

INSPECTOR = "270x52+1059+125"
SIDEBAR = "10x10+12+632"


def measure(binary, fixture, edits, capture):
    with tempfile.TemporaryDirectory() as work:
        profile = Path(work)
        library = profile / "data/com.mattiko.prometheia"
        shutil.copytree(fixture / "pdfs", library / "pdfs")
        database = library / "library.sqlite"
        source_uri = (fixture / "library.sqlite").as_uri() + "?mode=ro&immutable=1"
        with closing(sqlite3.connect(source_uri, uri=True)) as source, closing(sqlite3.connect(database)) as db:
            source.backup(db)
            assert db.execute("SELECT COUNT(*) FROM refs").fetchone()[0] == 10000
            paper, = db.execute("SELECT id FROM refs WHERE title='Quartz0000 calibration trial'").fetchone()
        desktop.PROMETHEIA = binary
        process, window_id = desktop.launch("Prometheia", profile)
        try:
            desktop.wait_for(lambda: desktop.library_rows("145x140+285+287", 250),
                             "the fixture library")
            side = desktop.frame(SIDEBAR)
            samples = []
            for index in range(edits + 1):
                title = f"Quartz0000 calibration {'draft' if index % 2 == 0 else 'trial'}"
                inspector = desktop.frame(INSPECTOR)
                desktop.x("mousemove", 1315, 236, "click", 1)
                desktop.wait_for(lambda: desktop.frame(SIDEBAR) != side, "the reference editor")
                desktop.x("key", "Tab", "Tab", "Tab", "ctrl+a", "type", title)
                desktop.x("mousemove", 1120, 340)
                start = perf_counter()
                desktop.x("keydown", "Return", "keyup", "Return")
                desktop.wait_for(lambda: desktop.frame(SIDEBAR) == side and desktop.frame(INSPECTOR) != inspector,
                                 "the committed title in the inspector")
                duration = desktop.elapsed(start)
                with closing(sqlite3.connect(database)) as db:
                    assert db.execute("SELECT title FROM refs WHERE id=?", [paper]).fetchone() == (title,)
                    assert db.execute("SELECT COUNT(*) FROM refs").fetchone()[0] == 10000
                if index:
                    samples.append(duration)
            return samples
        except Exception:
            subprocess.run(["import", "-window", "root", str(capture)], check=False)
            raise
        finally:
            desktop.close("Prometheia", process, window_id)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--trials", type=int, default=5)
    parser.add_argument("--edits", type=int, default=5)
    parser.add_argument("--failure", type=Path, default=Path("reference-edit-failure.png"))
    args = parser.parse_args()
    if args.trials < 1 or args.edits < 1:
        parser.error("Choose at least one pair and one edit.")
    binaries = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    samples = {label: [] for label in binaries}
    for trial in range(args.trials):
        for label in binaries if trial % 2 == 0 else reversed(binaries):
            samples[label].append(measure(binaries[label], args.fixture.resolve(), args.edits, args.failure))
        print(json.dumps(samples), flush=True)


if __name__ == "__main__":
    main()
