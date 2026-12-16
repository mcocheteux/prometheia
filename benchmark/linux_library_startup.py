"""Measure Debian desktop startup with a large catalog and notes."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import time

from linux_desktop import INK, frame, wait_for, window, x
from linux_source_links import process_memory


def with_notes(library, target):
    shutil.copytree(library, target)
    with closing(sqlite3.connect(target / "library.sqlite")) as db, db:
        refs = db.execute("SELECT id FROM refs ORDER BY id").fetchall()
        db.executemany("INSERT INTO notes VALUES (?, ?, NULL, ?, ?)", (
            (f"notes-{n}-{i}", reference, f"Comparison with trial {i + 1}",
             "<p>Observed gains were stable across several calibration attempts. "
             "Consider how the randomized baseline compares across groups.</p>" * 9)
            for n, (reference,) in enumerate(refs) for i in range(3)
        ))
        assert db.execute("SELECT count(*) FROM notes").fetchone()[0] == 3 * len(refs)


def measure(binary, fixture):
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        library = folder / "data/com.mattiko.prometheia"
        shutil.copytree(fixture, library)
        env = dict(os.environ, HOME=work, XDG_DATA_HOME=str(library.parent), PROMETHEIA_VERIFY_DESKTOP="1")
        log = folder / "desktop.log"
        with log.open("wb") as stream:
            start = time.perf_counter()
            app = subprocess.Popen([binary], stdout=stream, stderr=subprocess.STDOUT, env=env)
            try:
                wait_for(lambda: b"Prometheia desktop ready" in log.read_bytes(), "desktop readiness")
                startup = (time.perf_counter() - start) * 1000
                wid = window("^Prometheia$")
                x("windowsize", wid, 1360, 900, "windowmove", wid, 0, 0, "windowfocus", wid)
                wait_for(lambda: len(INK.findall(frame("145x140+285+287"))) > 260, "visible library rows")
                main_anon, tree_anon, pss = process_memory(app.pid)
            finally:
                app.terminate()
                app.wait(timeout=12)
        return dict(startup_ms=round(startup, 1), main_anon_mib=main_anon,
                    tree_anon_mib=tree_anon, tree_pss_mib=pss)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--trials", type=int, default=5)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    binaries = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    with tempfile.TemporaryDirectory() as work:
        enriched = Path(work) / "notes"
        with_notes(args.fixture, enriched)
        for label, fixture in (("imported", args.fixture), ("with_notes", enriched)):
            for trial in range(args.trials):
                for name in (binaries if trial % 2 == 0 else reversed(binaries)):
                    result = measure(binaries[name], fixture)
                    print(json.dumps(dict(fixture=label, build=name, trial=trial + 1, **result)), flush=True)


if __name__ == "__main__":
    main()
