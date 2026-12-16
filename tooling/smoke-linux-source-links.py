#!/usr/bin/env python3
"""Exercise the installed Linux source-link handler on a disposable X display."""

import hashlib
import os
from pathlib import Path
import re
import signal
import sqlite3
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmark"))
from linux_desktop import SWATCH, frame, wait_for, window, x
from make_desktop_fixture import pdf

WINDOW_TITLE = "^Prometheia$"
VIEWPORT = "520x500+420+225"
GREEN = re.compile(rb"[\x00-\x24][\xa0-\xd0][\x25-\x58]")


def make_library(data):
    library = data / "com.mattiko.prometheia"
    files = library / "pdfs"
    files.mkdir(parents=True)
    with sqlite3.connect(library / "library.sqlite") as db:
        db.executescript((ROOT / "library/src/schema.sql").read_text())
        for number, body in enumerate((pdf(0), pdf(1, ("0.03 0.74 0.28",)))):
            paper = f"paper-{number}"
            digest = hashlib.sha256(body).hexdigest()
            (files / f"{digest}.pdf").write_bytes(body)
            db.execute(
                "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES "
                "(?,?,'journalArticle','[]','{}','[]')",
                (paper, f"Source {number}"),
            )
            db.execute(
                "INSERT INTO attachments (id,reference_id,title,filename,digest) "
                "VALUES (?,?,'Fixture PDF','fixture.pdf',?)",
                (f"pdf-{number}", paper, digest),
            )


def visible_windows():
    try:
        return x("search", "--onlyvisible", "--name", WINDOW_TITLE).splitlines()
    except subprocess.CalledProcessError:
        return []


def open_source(number, page):
    subprocess.run(["gio", "open", f"prometheia://open?attachment=pdf-{number}&page={page}"], check=True)


def visible_page(swatch):
    return len(swatch.findall(frame(VIEWPORT))) > 1200


def verify_reader_scrolling(original):
    def marker_visible():
        return len(SWATCH.findall(frame("250x60+425+480"))) > 1200

    wait_for(marker_visible, "top portion of the source PDF")
    x("windowfocus", original, "mousemove", 600, 650, "click", 1, "click", "--repeat", 12, 5)
    wait_for(lambda: not marker_visible(), "source PDF scrolled down", timeout=5)
    x("click", "--repeat", 12, 4)
    wait_for(marker_visible, "source PDF scrolled back up", timeout=5)
    print("Mouse-wheel scrolling moved the PDF in both directions.", flush=True)


def verify_reader_shortcuts(original):
    x("windowfocus", original, "key", "ctrl+k")
    wait_for(lambda: not visible_page(GREEN), "leaving the reader for workspace search")
    x("type", "Source 0")
    x("key", "Return")
    wait_for(lambda: visible_page(SWATCH), "opening the matching paper from workspace search")
    x("key", "ctrl+9")
    wait_for(lambda: visible_page(GREEN), "returning to the last tab at its original page")
    x("key", "ctrl+1")
    wait_for(lambda: visible_page(SWATCH), "opening the first tab")
    x("key", "Delete")
    wait_for(lambda: visible_page(GREEN), "closing the first tab and opening its neighbor")
    x("key", "Delete")
    wait_for(lambda: not visible_page(GREEN), "returning to the workspace after closing the last tab")
    if visible_windows() != [original]:
        raise RuntimeError("The reader shortcuts changed the set of windows.")
    print("Keyboard shortcuts searched the workspace, switched tabs, and closed PDFs in the original window.", flush=True)


def main():
    if visible_windows():
        raise RuntimeError("Run this check on a dedicated display without Prometheia open.")
    with tempfile.TemporaryDirectory() as work:
        os.environ.update(HOME=work, XDG_DATA_HOME=f"{work}/data", XDG_CONFIG_HOME=f"{work}/config")
        make_library(Path(os.environ["XDG_DATA_HOME"]))
        subprocess.run(["gio", "mime", "x-scheme-handler/prometheia", "Prometheia.desktop"], check=True)
        try:
            open_source(0, 1)
            original = window(WINDOW_TITLE)
            x("windowsize", original, 1360, 900, "windowmove", original, 0, 0)
            wait_for(lambda: visible_page(SWATCH), "source PDF on cold launch")
            print("Cold link rendered the cited PDF.", flush=True)
            verify_reader_scrolling(original)

            open_source(1, 2)

            def switched_source():
                windows = visible_windows()
                if windows != [original]:
                    raise RuntimeError(f"Opening the second source changed the set of windows: {windows}")
                return visible_page(GREEN)

            wait_for(switched_source, "page 2 of the second source PDF in the running window")
            print("Warm link rendered page 2 of the second cited PDF in the original window.", flush=True)
            x("windowfocus", original, "mousemove", 600, 650, "click", 1, "click", "--repeat", 6, 4)
            wait_for(lambda: visible_page(SWATCH), "wheel navigation to the previous PDF page")
            x("click", "--repeat", 6, 5)
            wait_for(switched_source, "wheel navigation back to the cited PDF page")
            print("Mouse-wheel navigation turned both ways at the page edges.", flush=True)
            verify_reader_shortcuts(original)
        finally:
            processes = {int(x("getwindowpid", wid)) for wid in visible_windows()}
            for pid in processes:
                os.kill(pid, signal.SIGTERM)


if __name__ == "__main__":
    main()
