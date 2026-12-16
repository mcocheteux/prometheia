#!/usr/bin/env python3
"""Time a committed PDF note save in two packaged Linux builds."""

import argparse
from contextlib import closing
import json
from pathlib import Path
import shutil
import sqlite3
import tempfile
from time import perf_counter

import linux_desktop as desktop


def page_visible():
    return len(desktop.SWATCH.findall(desktop.frame("30x30+250+300"))) > 700


def measure(binary, fixture, saves):
    with tempfile.TemporaryDirectory() as work:
        profile = Path(work)
        library = profile / "data/com.mattiko.prometheia"
        shutil.copytree(fixture / "pdfs", library / "pdfs")
        database = library / "library.sqlite"
        uri = (fixture / "library.sqlite").as_uri() + "?mode=ro&immutable=1"
        with closing(sqlite3.connect(uri, uri=True)) as source, closing(sqlite3.connect(database)) as db:
            source.backup(db)
            assert db.execute("SELECT COUNT(*) FROM refs").fetchone()[0] == 10000
            assert db.execute("SELECT COUNT(*) FROM notes").fetchone()[0] == 0
        desktop.PROMETHEIA = binary
        process, window_id = desktop.launch("Prometheia", profile)
        try:
            desktop.wait_for(
                lambda: desktop.frame("23x23+1311+22").count(bytes.fromhex("515c78")) > 8,
                "selected reference in the library",
            )
            desktop.x("key", "ctrl+k", "Return")
            desktop.wait_for(page_visible, "PDF page")
            times = []
            for index in range(saves):
                title = f"Reader note {index + 1}"
                desktop.x("mousemove", 1290, 273, "sleep", .12, "click", 1)
                desktop.wait_for(lambda: not page_visible(), "note dialog")
                desktop.x("mousemove", 570, 412, "click", 1, "type", title)
                desktop.x("mousemove", 908, 616, "sleep", .08)
                start = perf_counter()
                desktop.x("mousedown", 1, "mouseup", 1)
                desktop.wait_for(page_visible, "the current PDF page after saving")
                times.append(desktop.elapsed(start))
                with closing(sqlite3.connect(database)) as db:
                    placement = db.execute(
                        """SELECT p.position FROM notes n
                           JOIN note_positions p ON p.note_id=n.id
                           WHERE n.title=?""",
                        [title],
                    ).fetchone()
                    assert placement and json.loads(placement[0])["pageIndex"] == 0
            return times
        finally:
            desktop.close("Prometheia", process, window_id)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("fixture", type=Path, help="Closed 10,000-reference benchmark library")
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--saves", type=int, default=5)
    args = parser.parse_args()
    if args.trials < 1 or args.saves < 1:
        parser.error("Choose at least one pair and one note save per run.")
    binaries = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    samples = {label: [] for label in binaries}
    for trial in range(args.trials):
        labels = binaries if trial % 2 == 0 else reversed(binaries)
        for label in labels:
            samples[label].append(measure(binaries[label], args.fixture.resolve(), args.saves))
    print(json.dumps(samples, indent=2))


if __name__ == "__main__":
    main()
