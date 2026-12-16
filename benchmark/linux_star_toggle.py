#!/usr/bin/env python3
"""Time committed star changes in two Linux desktop builds."""

import argparse
from contextlib import closing
import json
from pathlib import Path
import shutil
import sqlite3
import tempfile
from time import perf_counter

import linux_desktop as desktop


STAR_REGION = "23x23+1311+22"
STAR_OUTLINE = bytes.fromhex("515c78")
STAR_FILL = bytes.fromhex("f6cf8c")


def star_visible():
    return desktop.frame(STAR_REGION).count(STAR_FILL) > 20


def measure(binary, fixture, toggles):
    with tempfile.TemporaryDirectory() as work:
        profile = Path(work)
        library = profile / "data/com.mattiko.prometheia"
        shutil.copytree(fixture / "pdfs", library / "pdfs")
        database = library / "library.sqlite"
        source_uri = (fixture / "library.sqlite").as_uri() + "?mode=ro&immutable=1"
        with closing(sqlite3.connect(source_uri, uri=True)) as source, closing(sqlite3.connect(database)) as db:
            source.backup(db)
            assert db.execute("SELECT COUNT(*) FROM refs").fetchone()[0] == 10000
            assert db.execute("SELECT COUNT(*) FROM refs WHERE starred").fetchone()[0] == 0
        desktop.PROMETHEIA = binary
        process, window_id = desktop.launch("Prometheia", profile)
        try:
            desktop.wait_for(lambda: desktop.frame(STAR_REGION).count(STAR_OUTLINE) > 8,
                             "the selected reference's star button")
            # Warm the control and give it keyboard focus.
            desktop.x("mousemove", 1322, 33, "sleep", .15, "click", 1)
            desktop.wait_for(star_visible, "a starred reference")
            desktop.x("mousemove", 1190, 100)
            timings = []
            for index in range(toggles):
                expected = index % 2 == 1
                start = perf_counter()
                desktop.x("keydown", "Return", "keyup", "Return")
                desktop.wait_for(lambda: star_visible() == expected, "updated star")
                timings.append(desktop.elapsed(start))
                with closing(sqlite3.connect(database)) as db:
                    flags = db.execute("SELECT COUNT(*) FROM refs WHERE starred").fetchone()[0]
                assert flags == int(expected), "Visible star changed before the library was saved"
            return timings
        finally:
            desktop.close("Prometheia", process, window_id)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("fixture", type=Path, help="Closed 10,000-reference benchmark library")
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--toggles", type=int, default=5)
    args = parser.parse_args()
    if args.trials < 1 or args.toggles < 1:
        parser.error("Choose at least one pair and one toggle per run.")
    binaries = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    samples = {label: [] for label in binaries}
    for trial in range(args.trials):
        labels = binaries if trial % 2 == 0 else reversed(binaries)
        for label in labels:
            times = measure(binaries[label], args.fixture.resolve(), args.toggles)
            samples[label].append(times)
    print(json.dumps(samples, indent=2))


if __name__ == "__main__":
    main()
