"""Measure two full-document searches in paired Linux desktop packages."""
import hashlib
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess as sp
import sys
import tempfile
import time

from linux_desktop import SWATCH, frame, wait_for, window, x
from linux_source_links import process_memory

GREEN = re.compile(rb"[\x00-\x24][\xa0-\xd0][\x25-\x58]")
BLUE = re.compile(rb"[\x00-\x24][\x30-\x65][\xd0-\xff]")
MARKERS = {
    1: ("0.94 0.03 0.68", "Open report"),
    550: ("0.06 0.73 0.23", "Garnet spindle"),
    585: ("0.06 0.31 0.94", "Cobalt weaver"),
}


def fixture(count=600, prefix=""):
    kids = " ".join(f"{page * 2 + 2} 0 R" for page in range(1, count + 1))
    objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Count {count} /Kids [{kids}] >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    for page in range(1, count + 1):
        content = ""
        if page in MARKERS:
            color, phrase = MARKERS[page]
            content += f"q {color} rg 75 440 450 250 re f Q\nBT /F1 14 Tf 50 740 Td ({phrase}) Tj ET\n"
        for line in range(60):
            sentence = "The observation includes the complete calibrated range and the original source record."
            content += f"BT /F1 9 Tf 50 {705 - 11 * line} Td ({prefix}{page}.{line} {sentence}) Tj ET\n"
        objects.extend((
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources "
            f"<< /Font << /F1 3 0 R >> >> /Contents {page * 2 + 3} 0 R >>",
            f"<< /Length {len(content)} >>\nstream\n{content}endstream",
        ))
    document = bytearray(b"%PDF-1.4\n")
    offsets = []
    for index, obj in enumerate(objects, 1):
        offsets.append(len(document))
        document.extend(f"{index} 0 obj\n{obj}\nendobj\n".encode())
    xref = len(document)
    document.extend(f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode())
    document.extend("".join(f"{offset:010d} 00000 n \n" for offset in offsets).encode())
    document.extend(f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    return document


def paint(swatch):
    wait_for(lambda: len(swatch.findall(frame("520x500+420+225"))) > 1200, "matched PDF page", timeout=45)


def search(query, swatch):
    x("key", "ctrl+f", "ctrl+a")
    sp.run(["xclip", "-selection", "clipboard", "-in"], input=query.encode(),
           stdout=sp.DEVNULL, stderr=sp.DEVNULL, check=True)
    start = time.perf_counter()
    x("key", "ctrl+v")
    paint(swatch)
    return round((time.perf_counter() - start) * 1000, 1)


def measure(executable, document):
    with tempfile.TemporaryDirectory() as work:
        library = Path(work) / "data/com.mattiko.prometheia"
        pdfs = library / "pdfs"
        pdfs.mkdir(parents=True)
        digest = hashlib.sha256(document).hexdigest()
        (pdfs / f"{digest}.pdf").write_bytes(document)
        with sqlite3.connect(library / "library.sqlite") as db:
            db.executescript(Path("library/src/schema.sql").read_text())
            db.execute("INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES "
                       "('paper','Calibration report','journalArticle','[]','{}','[]')")
            db.execute("INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES "
                       "('atlas','paper','Calibration report','calibration.pdf',?)", (digest,))
        env = dict(os.environ, HOME=work, XDG_DATA_HOME=str(library.parent), GTK_USE_PORTAL="0")
        with tempfile.TemporaryFile() as log:
            app = sp.Popen([executable, "prometheia://open?attachment=atlas&page=1"],
                           env=env, stdout=log, stderr=sp.STDOUT)
            try:
                wid = window("^Prometheia$")
                x("windowsize", wid, 1360, 900, "windowmove", wid, 0, 0, "windowfocus", wid)
                paint(SWATCH)
                _, idle_anon, idle_pss = process_memory(app.pid)
                first = search(MARKERS[550][1], GREEN)
                _, search_anon, search_pss = process_memory(app.pid)
                second = search(MARKERS[585][1], BLUE)
            except Exception:
                log.seek(0)
                print(log.read().decode(errors="replace"), file=sys.stderr)
                raise
            finally:
                app.terminate()
                app.wait(timeout=12)
        return dict(first_search_ms=first, repeat_search_ms=second, before_anon_mib=idle_anon,
                    after_anon_mib=search_anon, before_pss_mib=idle_pss, after_pss_mib=search_pss)


if __name__ == "__main__":
    document = fixture()
    binaries = dict(zip(("baseline", "candidate"), sys.argv[1:3], strict=True))
    results = {name: [] for name in binaries}
    for trial in range(3):
        for name in (binaries if trial % 2 == 0 else reversed(binaries)):
            result = measure(binaries[name], document)
            results[name].append(result)
            print(name, result, file=sys.stderr, flush=True)
    print(json.dumps(results, indent=2))
