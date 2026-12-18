#!/usr/bin/env python3
"""Measure rendered desktop workflows on identical, isolated library copies.

Run in a dedicated 1360x900 X11 desktop. The fixture must include the
Quartz0000 title and magenta-swatch PDF made by the desktop benchmark.
"""
import argparse
import json
import os
import re
from pathlib import Path
import shutil
import statistics
import subprocess as sp
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "benchmark"))
import linux_desktop as desktop


def launch(name, binary, folder, library):
    if name == "Tauri":
        desktop.PROMETHEIA = binary
        return desktop.launch("Prometheia", folder)
    with (folder / "app.log").open("wb") as log:
        env = dict(os.environ)
        if name in ("Hayro", "PDFium"):
            env.update(PROMETHEIA_PDF_RENDERER=name.lower(), PROMETHEIA_RASTER_TRACE="1")
        proc = sp.Popen([binary, "--library", library], stdout=log, stderr=sp.STDOUT, env=env)
    try:
        wid = desktop.window(r"^Prometheia.*GPUI")
        desktop.x("windowsize", wid, 1360, 900, "windowmove", wid, 0, 0, "windowfocus", wid)
    except BaseException:
        proc.terminate()
        proc.wait(timeout=10)
        raise
    return proc, wid


def screenshot(folder, name):
    sp.run(["import", "-window", "root", str(folder / f"{name}.png")], check=True)


def trial(name, binary, fixture, folder, searches, next_page=False):
    library = folder / "data/com.mattiko.prometheia"
    library.mkdir(parents=True)
    shutil.copyfile(fixture / "library.sqlite", library / "library.sqlite")
    shutil.copytree(fixture / "pdfs", library / "pdfs")
    start = time.perf_counter()
    proc, wid = launch(name, binary, folder, library)
    try:
        desktop.wait_for(lambda: desktop.library_rows("360x300+260+170", 1100), f"{name} populated catalog")
        startup = desktop.elapsed(start)
        pss = desktop.memory_pss(proc.pid)
        screenshot(folder, "library")

        def focus():
            desktop.x("windowfocus", wid, "mousemove", 420, 50, "click", 1, "key", "ctrl+a", "key", "BackSpace")

        rectangle = "420x180+265+170"
        search = desktop.title_search_samples(name, rectangle, focus, searches)
        screenshot(folder, "search")
        start = time.perf_counter()
        # Both selected-paper inspectors expose the same single-click reader action.
        desktop.x("mousemove", 1200, 185, "click", 1)
        desktop.wait_for(lambda: len(desktop.SWATCH.findall(desktop.frame("780x490+236+110"))) > 1000,
                         f"{name} first PDF page")
        reader = desktop.elapsed(start)
        screenshot(folder, "reader")
        reader_pss = desktop.memory_pss(proc.pid)
        if name in ("Hayro", "PDFium"):
            trace = (folder / "app.log").read_text(errors="replace")
            if f"raster backend={name} page=1 full=true" not in trace:
                raise RuntimeError(f"{name} full-page raster not confirmed: {trace[-2000:]}")
        result = dict(startup_ms=startup, search_ms=search, pdf_ms=reader,
                      library_pss_mib=round(pss, 2), reader_pss_mib=round(reader_pss, 2))
        if next_page:
            green = re.compile(rb"[\x00-\x25][\xc0-\xff][\x00-\x50]")
            start = time.perf_counter()
            desktop.x("key", "Right")
            desktop.wait_for(lambda: len(green.findall(desktop.frame("780x490+236+110"))) > 1000,
                             f"{name} next PDF page")
            result["next_page_ms"] = desktop.elapsed(start)
            screenshot(folder, "reader-next")
        return result
    finally:
        desktop.close("Prometheia", proc, wid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gpui", type=Path)
    parser.add_argument("tauri", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--trials", type=int, default=5)
    parser.add_argument("--searches", type=int, default=4)
    parser.add_argument("--renderers", action="store_true", help="Compare both renderers using the same GPUI executable")
    parser.add_argument("--next-page", action="store_true", help="Measure green-swatch page two on the atlas fixture")
    args = parser.parse_args()
    args.output.mkdir()
    choices = [("GPUI", args.gpui.resolve()), ("Tauri", args.tauri.resolve())]
    if args.renderers:
        choices = [(name, args.gpui.resolve()) for name in ("PDFium", "Hayro")]
    samples = {name: [] for name, _ in choices}
    for run in range(args.trials):
        for name, binary in choices if run % 2 == 0 else reversed(choices):
            result = trial(name, binary, args.fixture, args.output / f"{name.lower()}-{run}", args.searches, args.next_page)
            samples[name].append(result)
            print(name, result, flush=True)
            (args.output / "samples.json").write_text(json.dumps(samples, indent=2) + "\n")
    summary = {name: {
        "startup_ms": statistics.median(sample["startup_ms"] for sample in items),
        "search_ms": statistics.median(ms for sample in items for ms in sample["search_ms"]),
        "pdf_ms": statistics.median(sample["pdf_ms"] for sample in items),
        "library_pss_mib": statistics.median(sample["library_pss_mib"] for sample in items),
        "reader_pss_mib": statistics.median(sample["reader_pss_mib"] for sample in items),
    } for name, items in samples.items()}
    for name, items in samples.items():
        if all("next_page_ms" in sample for sample in items):
            summary[name]["next_page_ms"] = statistics.median(sample["next_page_ms"] for sample in items)
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
