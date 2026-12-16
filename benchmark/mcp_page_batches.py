#!/usr/bin/env python3
"""Compare one MCP page batch with eight serial requests for the same sources."""

import argparse
import hashlib
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile
import time

from make_desktop_fixture import pdf
from mcp_passages import make_fixture
from mcp_search import connect_mcp


def materialize_sources(directory, indices):
    """Replace eight synthetic index entries with PDFs and matching page text."""
    folder = directory / "pdfs"
    folder.mkdir()
    with sqlite3.connect(directory / "library.sqlite") as db:
        for index in indices:
            cached_digest = f"{index:064x}"
            data = pdf(index)
            digest = hashlib.sha256(data).hexdigest()
            (folder / f"{digest}.pdf").write_bytes(data)
            db.execute("UPDATE attachments SET digest=? WHERE id=?", (digest, f"file{index}"))
            db.execute("DELETE FROM pdf_page_text WHERE digest MATCH ?", (cached_digest,))
            db.execute("DELETE FROM pdf_indexed WHERE digest=?", (cached_digest,))
            db.execute("INSERT INTO pdf_indexed VALUES (?,1,0)", (digest,))
            db.execute(
                "INSERT INTO pdf_page_text VALUES (?,1,?)",
                (digest, f"Prometheia benchmark fixture {index:04d}"),
            )


def measure(binary, directory, indices, trials):
    with connect_mcp(binary, directory) as request:
        def tool(name, args):
            reply = request("tools/call", {"name": name, "arguments": args})
            assert not reply.get("isError"), reply
            return reply["structuredContent"]

        paper_indices = {f"paper{i * 10}": i for i in indices}
        search = tool("search_library_passages", {
            "query": "benchmark fixture",
            "paper_ids": list(paper_indices),
        })
        hits = search["passages"]
        assert len(hits) == len(paper_indices)
        assert {hit["paper"]["id"] for hit in hits} == paper_indices.keys()
        pages = [{"attachment_id": hit["attachment_id"], "page": hit["page"]} for hit in hits]

        def serial():
            return [tool("read_pdf_page", page) for page in pages]

        def batch():
            return tool("read_pdf_pages", {"pages": pages, "max_chars": 4500})["pages"]

        expected = serial()
        for hit, result in zip(hits, expected, strict=True):
            assert result["source_url"] == hit["source_url"]
            assert result["page"] == result["page_count"] == 1
            index = paper_indices[hit["paper"]["id"]]
            assert result["text"] == f"Prometheia benchmark fixture {index:04d}"
        assert batch() == expected

        samples = {"serial_ms": [], "batch_ms": []}
        methods = [("serial_ms", serial), ("batch_ms", batch)]
        for trial in range(trials):
            for name, run in (methods if trial % 2 == 0 else reversed(methods)):
                start = time.perf_counter()
                response = run()
                elapsed = (time.perf_counter() - start) * 1000
                assert response == expected
                samples[name].append(round(elapsed, 4))
        return samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--trials", type=int, default=31)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    indices = list(range(0, 104, 13))
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        make_fixture(directory)
        materialize_sources(directory, indices)
        samples = measure(args.binary.resolve(), directory, indices, args.trials)
    print(json.dumps({
        "page_count": len(indices),
        "trials": args.trials,
        **samples,
        "serial_median_ms": statistics.median(samples["serial_ms"]),
        "batch_median_ms": statistics.median(samples["batch_ms"]),
    }, indent=2))


if __name__ == "__main__":
    main()
