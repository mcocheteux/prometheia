"""Measure paging through 1,000 PDF passages over the packaged MCP command."""
import argparse
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile

from mcp_passages import make_fixture
from mcp_search import connect_mcp, search, source_page

LIMIT = 25
QUERY = {"query": "spatial navigation", "limit": LIMIT, "collection_id": "shared"}
ATTACHMENTS = {f"file{i}" for i in range(500)}


def verify_paging(binary, directory):
    hits = []
    with connect_mcp(binary, directory) as request:
        def lookup(offset):
            return request("tools/call", {"name": "search_library_passages", "arguments": {
                **QUERY, "offset": offset
            }})["structuredContent"]

        for offset in range(0, 1000, LIMIT):
            batch = lookup(offset)
            assert len(batch["passages"]) == LIMIT
            assert batch["indexed_pdfs"] == batch["shared_pdfs"] == len(ATTACHMENTS)
            assert batch["next_offset"] == (offset + LIMIT if offset + LIMIT < 1000 else None)
            hits.extend(batch["passages"])

        # Keep the process running while the user withdraws the collection.
        with sqlite3.connect(directory / "library.sqlite") as db:
            db.execute("DELETE FROM agent_collections")
        revoked = lookup(LIMIT)
        assert not revoked["passages"] and revoked["shared_pdfs"] == 0
        assert revoked["next_offset"] is None

    for batch in (hits[:500], hits[500:]):
        assert {hit["attachment_id"] for hit in batch} == ATTACHMENTS
    links = set()
    for hit in hits:
        file = hit["attachment_id"]
        paper = int(file.removeprefix("file")) * 10
        assert hit["paper"]["id"] == f"paper{paper}"
        assert 1 <= hit["page"] <= 8
        assert source_page(hit["source_url"]) == (file, hit["page"])
        links.add(hit["source_url"])
    assert len(links) == len(hits)
    return dict(passages=len(hits), papers=len(ATTACHMENTS), batches=len(hits) // LIMIT)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--trials", type=int, default=15)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    options = dict(trials=args.trials, tool="search_library_passages", result_key="passages")
    offsets = {str(offset): {**QUERY, "offset": offset} for offset in (0, 25, 250, 500, 975)}
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        make_fixture(directory)
        baseline, expected = search(args.baseline.resolve(), directory, {"0": QUERY}, **options)["0"]
        candidate = search(args.candidate.resolve(), directory, offsets, **options)
        def comparable(passages):
            return [dict(hit, source_url=source_page(hit["source_url"])) for hit in passages]

        assert comparable(candidate["0"][1]) == comparable(expected)
        coverage = verify_paging(args.candidate.resolve(), directory)
    print(json.dumps({
        "coverage": coverage,
        "baseline_first_batch_ms": baseline,
        "baseline_first_batch_median_ms": statistics.median(baseline),
        "candidate_ms": {offset: samples for offset, (samples, _) in candidate.items()},
        "candidate_median_ms": {offset: statistics.median(samples) for offset, (samples, _) in candidate.items()},
    }, indent=2))


if __name__ == "__main__":
    main()
