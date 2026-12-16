#!/usr/bin/env python3
"""Compare cold MCP page batches that alternate between two unindexed PDFs."""

import argparse
import hashlib
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile
import time

from linux_pdf_search import fixture
from mcp_search import SCHEMA, connect_mcp, source_page

PAGE_COUNT = 90
REQUESTS = [
    {"attachment_id": document, "page": page}
    for page in (2, 20, 72, 90)
    for document in ("Atlas", "Survey")
]


def make_library(directory):
    folder = directory / "pdfs"
    folder.mkdir()
    with sqlite3.connect(directory / "library.sqlite") as db:
        db.executescript(SCHEMA.read_text())
        db.execute("INSERT INTO collections VALUES ('shared',NULL,'Shared','Fixture')")
        db.execute("INSERT INTO agent_config VALUES (1,1)")
        db.execute("INSERT INTO agent_collections VALUES ('shared')")
        for placement, document in enumerate(("Atlas", "Survey")):
            data = fixture(PAGE_COUNT, prefix=f"{document} ")
            digest = hashlib.sha256(data).hexdigest()
            (folder / f"{digest}.pdf").write_bytes(data)
            db.execute(
                "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES "
                "(?,?,'journalArticle','[]','{}','[]')",
                (f"paper-{document}", document),
            )
            db.execute("INSERT INTO memberships VALUES ('shared',?,?)", (f"paper-{document}", placement))
            db.execute(
                "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?,?,?,'fixture.pdf',?)",
                (document, f"paper-{document}", document, digest),
            )


def measure(binary, directory):
    with connect_mcp(binary, directory) as request:
        start = time.perf_counter()
        reply = request("tools/call", {
            "name": "read_pdf_pages",
            "arguments": {"pages": REQUESTS, "max_chars": 160},
        })
        elapsed = (time.perf_counter() - start) * 1000
        assert not reply.get("isError"), reply
        pages = reply["structuredContent"]["pages"]
        for source, page in zip(REQUESTS, pages, strict=True):
            document = source["attachment_id"]
            number = source["page"]
            assert page["attachment_id"] == document
            assert page["paper_id"] == f"paper-{document}"
            assert page["page"] == number and page["page_count"] == PAGE_COUNT
            assert source_page(page["source_url"]) == (document, number)
            assert page["text"].startswith(f"{document} {number}.0 The observation")
            assert page["next_offset"] == 160
        return round(elapsed, 2), pages


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--trials", type=int, default=7)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    binaries = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    samples = {name: [] for name in binaries}
    expected = None
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        make_library(directory)
        for trial in range(args.trials):
            for name in (binaries if trial % 2 == 0 else reversed(binaries)):
                elapsed, pages = measure(binaries[name], directory)
                pages = [dict(page, source_url=source_page(page["source_url"])) for page in pages]
                if expected is None:
                    expected = pages
                assert pages == expected
                samples[name].append(elapsed)
    print(json.dumps({
        "trials": args.trials,
        "requests": REQUESTS,
        "pages_per_pdf": PAGE_COUNT,
        "timing": "first batch per MCP process after initialize",
        "samples_ms": samples,
        "median_ms": {name: statistics.median(values) for name, values in samples.items()},
    }, indent=2))


if __name__ == "__main__":
    main()
