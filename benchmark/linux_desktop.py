#!/usr/bin/env python3
"""Time the Linux desktop apps inside a fresh, dedicated 1360x900 Xvfb."""
import hashlib
import json
import os
from pathlib import Path
import re
import sqlite3
import statistics
import subprocess as sp
import time

ROOT = Path(os.environ.get("PROMETHEIA_BENCH_ROOT", "/bench"))
PROMETHEIA = ROOT / "package/usr/bin/prometheia"
ZOTERO = Path("/opt/zotero/zotero")
XCLIP = os.environ.get("PROMETHEIA_BENCH_XCLIP", "xclip")
SEARCH = "Quartz0000"
SWATCH = re.compile(rb"[\xe0-\xff][\x00-\x24][\x88-\xd0]")
INK = re.compile(rb"[\x00-\x64]{3}")
PAPER = re.compile(rb"[\xe8-\xff]{3}")


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], text=True).strip()


def frame(rect):
    return sp.check_output(["import", "-window", "root", "-crop", rect,
                            "-depth", "8", "rgb:-"])


def library_rows(rect, minimum_ink):
    pixels = frame(rect)
    # A black Xvfb root window can appear while a modal is closing.
    return len(PAPER.findall(pixels)) > len(pixels) // 6 and len(INK.findall(pixels)) > minimum_ink


def wait_for(predicate, description, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = predicate()
        if result:
            return result
        time.sleep(0.01)
    raise RuntimeError(f"Timed out waiting for {description}")


def window(pattern):
    def lookup():
        try:
            return x("search", "--onlyvisible", "--name", pattern).splitlines()[-1]
        except sp.CalledProcessError:
            return None
    return wait_for(lookup, pattern)


def launch(app, folder, import_bib=False):
    for name in ("home", "data", "profile"):
        (folder / name).mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, HOME=str(folder / "home"), XDG_DATA_HOME=str(folder / "data"),
               GTK_USE_PORTAL="0")
    if app == "Zotero":
        (folder / "profile/user.js").write_text(
            'user_pref("extensions.zotero.useDataDir", true);\n'
            f'user_pref("extensions.zotero.dataDir", {json.dumps(str(folder / "data"))});\n'
            'user_pref("extensions.zotero.firstRun2", false);\n'
            'user_pref("extensions.zotero.firstRun", false);\n'
            'user_pref("extensions.zotero.automaticScraperUpdates", false);\n'
            'user_pref("app.update.auto", false);\n'
            'user_pref("app.update.enabled", false);\n')
        args = [ZOTERO, "-no-remote", "-profile", folder / "profile"]
        if import_bib:
            args += ["-file", ROOT / "fixture/library.bib"]
        pattern = r"^Zotero$| - Zotero$"
    else:
        env["PATH"] = str(PROMETHEIA.parent) + ":" + env["PATH"]
        args = [PROMETHEIA]
        pattern = "^Prometheia$"
    with (folder / "app.log").open("ab") as log:
        proc = sp.Popen(args, env=env, stdout=log, stderr=sp.STDOUT)
    wid = window(pattern)
    x("windowsize", wid, 1360, 900, "windowmove", wid, 0, 0, "windowfocus", wid)
    return proc, wid


def close(app, proc, wid):
    if app == "Zotero":
        x("windowfocus", wid, "key", "ctrl+q")
    else:
        proc.terminate()
    try:
        proc.wait(timeout=12)
    except sp.TimeoutExpired:
        proc.kill()
        proc.wait()
        raise


def count(db, table):
    try:
        with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True, timeout=0.1) as conn:
            return conn.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
    except sqlite3.OperationalError:
        return None


def process_tree(pid):
    children = {}
    for process in Path("/proc").iterdir():
        if not process.name.isdecimal():
            continue
        try:
            fields = (process / "stat").read_text().rsplit(")", 1)[1].split()
        except FileNotFoundError:
            continue
        if fields[0] != "Z":
            children.setdefault(int(fields[1]), []).append(int(process.name))
    processes = [pid]
    for member in processes:
        processes.extend(children.get(member, ()))
    return processes


def memory_pss(pid):
    # PSS apportions shared pages instead of summing duplicate RSS contributions.
    # Wait for the process tree to settle after opening a view.
    time.sleep(5)
    samples = []
    for _ in range(3):
        memory = 0
        processes = process_tree(pid)
        try:
            for member in processes:
                status = Path(f"/proc/{member}/smaps_rollup").read_text()
                memory += int(re.search(r"^Pss:\s+(\d+) kB", status, re.M)[1])
        except (FileNotFoundError, ProcessLookupError):
            continue
        except PermissionError as error:
            raise RuntimeError(f"Cannot measure the complete process tree for PID {pid}") from error
        if processes == process_tree(pid):
            samples.append(memory / 1024)
        time.sleep(0.25)
    if not samples:
        raise RuntimeError(f"The app process tree changed throughout memory sampling for PID {pid}")
    return round(statistics.median(samples), 2)


def pdf_hashes(folder, pattern):
    return sorted(hashlib.sha256(path.read_bytes()).digest()
                  for path in folder.glob(pattern))


def zotero_import(folder, reference_count, fixture_pdfs):
    proc, wid = launch("Zotero", folder, import_bib=True)
    confirm = window("^Import File$")
    x("windowfocus", confirm)
    rect = "130x105+257+246"
    database = folder / "data/zotero.sqlite"
    start = time.perf_counter()
    x("key", "Return")
    wait_for(lambda: library_rows(rect, 350), "Zotero library rows", 240)
    duration = elapsed(start)
    close("Zotero", proc, wid)
    assert count(database, "itemAttachments") == len(fixture_pdfs), "Zotero did not import all fixture PDFs"
    assert count(database, "items") == reference_count + len(fixture_pdfs), "Zotero imported an unexpected number of items"
    assert pdf_hashes(folder / "data/storage", "*/*.pdf") == fixture_pdfs, "Zotero fixture PDF hashes differ"
    return duration


def prometheia_import(folder, source, reference_count, fixture_pdfs):
    proc, wid = launch("Prometheia", folder)
    time.sleep(1)
    x("mousemove", 885, 32, "click", 1)
    time.sleep(0.3)
    x("mousemove", 495, 500, "click", 1)
    chooser = window(r"Select.*|Open.*|Choose.*")
    x("windowfocus", chooser, "mousemove", 250, 200, "click", 1, "key", "ctrl+l")
    time.sleep(0.2)
    x("type", source)
    x("key", "Return")
    time.sleep(0.3)
    x("mousemove", 1045, 800, "click", 1)
    time.sleep(2.5)
    database = folder / "data/com.mattiko.prometheia/library.sqlite"
    start = time.perf_counter()
    x("mousemove", 885, 642, "click", 1)
    wait_for(lambda: count(database, "refs") == reference_count and
             len(INK.findall(frame("145x140+285+287"))) > 260,
             "Prometheia library rows", 60)
    duration = elapsed(start)
    assert count(database, "attachments") == len(fixture_pdfs)
    assert pdf_hashes(database.parent / "pdfs", "*.pdf") == fixture_pdfs
    close("Prometheia", proc, wid)
    return duration


def clipboard():
    proc = sp.Popen([XCLIP, "-selection", "clipboard", "-quiet"],
                    stdin=sp.PIPE, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    proc.stdin.write(SEARCH.encode())
    proc.stdin.close()
    time.sleep(0.08)
    if proc.poll() is not None:
        raise RuntimeError("xclip failed")
    return proc


def elapsed(start):
    return round((time.perf_counter() - start) * 1000, 1)


def search_focus(app, wid):
    x("windowfocus", wid)
    if app == "Zotero":
        x("key", "ctrl+f")
    else:
        x("mousemove", 465, 31, "click", 1)
    x("key", "ctrl+a", "BackSpace")


def title_search_samples(app, rect, focus, searches):
    owner = clipboard()
    try:
        focus()
        time.sleep(0.4)
        blank = frame(rect)
        x("key", "ctrl+v")
        wait_for(lambda: frame(rect) != blank, f"{app} initial result")
        time.sleep(0.5)
        result = frame(rect)
        assert result != blank
        samples = []
        for _ in range(searches):
            focus()
            wait_for(lambda: frame(rect) != result, f"{app} cleared search")
            time.sleep(0.35)
            start = time.perf_counter()
            x("key", "ctrl+v")
            wait_for(lambda: frame(rect) == result, f"{app} settled result")
            samples.append(elapsed(start))
        return samples
    finally:
        owner.terminate()
        owner.wait()


def search_and_reader(app, folder, searches, reader_rect="470x350+430+290"):
    proc, wid = launch(app, folder)
    rows = "130x105+257+246" if app == "Zotero" else "145x140+285+287"
    wait_for(lambda: library_rows(rows, 250), f"{app} library rows")
    library_memory = memory_pss(proc.pid)
    # Sample the result title and subtitle away from toolbar focus and hover states.
    rect = "320x96+250+185" if app == "Zotero" else "260x36+290+347"
    samples = title_search_samples(app, rect, lambda: search_focus(app, wid), searches)
    sp.run(["import", "-window", "root", str(folder / f"{app}-search.png")], check=True)
    if app == "Zotero":
        x("mousemove", 380, 196)
    start = time.perf_counter()
    if app == "Zotero":
        x("click", "--repeat", 2, "--delay", 10, 1)
    else:
        x("key", "Return")
    wait_for(lambda: len(SWATCH.findall(frame(reader_rect))) > 1000,
             f"{app} rendered PDF page")
    reader = elapsed(start)
    reader_memory = memory_pss(proc.pid)
    sp.run(["import", "-window", "root", str(folder / f"{app}-reader.png")], check=True)
    if app == "Zotero":
        x("key", "ctrl+w")
        time.sleep(0.3)
    close(app, proc, wid)
    return samples, reader, library_memory, reader_memory


def main():
    run = ROOT / os.environ.get("PROMETHEIA_BENCH_RUN", "timed")
    run.mkdir()
    fixture_pdfs = pdf_hashes(ROOT / "fixture/pdf", "*.pdf")
    assert len(fixture_pdfs) == 20
    bibtex = (ROOT / "fixture/library.bib").read_text()
    linked_pdfs = [Path(path) for path in re.findall(r"^ file=\{:(.*):application/pdf\}$", bibtex, re.M)]
    if len(linked_pdfs) != len(fixture_pdfs) or not all(path.is_file() for path in linked_pdfs):
        raise ValueError("The generated BibTeX must point to all 20 fixture PDFs on this host")
    if sorted(hashlib.sha256(path.read_bytes()).digest() for path in linked_pdfs) != fixture_pdfs:
        raise ValueError("The linked BibTeX PDFs differ from the benchmark fixture PDFs")
    reference_count = len(re.findall(r"^@article\{", bibtex, re.M))
    assert reference_count >= len(fixture_pdfs)
    trials = int(os.environ.get("PROMETHEIA_BENCH_TRIALS", "3"))
    assert trials > 0
    reader_rect = os.environ.get("PROMETHEIA_BENCH_READER_RECT", "470x350+430+290")
    stats = {app: {metric: [] for metric in ("import", "search", "reader", "library_pss_mib", "reader_pss_mib")}
             for app in ("Prometheia", "Zotero")}

    def report(app, metric, samples):
        stats[app][metric].extend(samples)
        (run / "timings.json").write_text(json.dumps(stats, indent=2) + "\n")
        print(app, metric, samples, flush=True)

    for index in range(trials):
        zotero = run / f"zotero-{index}"
        prometheia = run / f"prometheia-{index}"
        report("Zotero", "import", [zotero_import(zotero, reference_count, fixture_pdfs)])
        report("Prometheia", "import",
               [prometheia_import(prometheia, zotero / "data/zotero.sqlite", reference_count, fixture_pdfs)])

    for index in range(trials):
        for app in ("Zotero", "Prometheia"):
            searches, reader, library_memory, reader_memory = search_and_reader(
                app, run / f"{app.lower()}-{index}", 3, reader_rect)
            report(app, "search", searches)
            report(app, "reader", [reader])
            report(app, "library_pss_mib", [library_memory])
            report(app, "reader_pss_mib", [reader_memory])

    print({app: {metric: statistics.median(values) for metric, values in timings.items()}
           for app, timings in stats.items()})


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sp.run(["import", "-window", "root", str(ROOT / "benchmark-failure.png")], check=False)
        raise
