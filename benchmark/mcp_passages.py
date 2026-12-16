#!/usr/bin/env python3
"""Compare warm local MCP evidence search on a synthetic PDF index."""

import argparse
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile

from mcp_search import SCHEMA, search


def make_fixture(directory):
    with sqlite3.connect(directory / "library.sqlite") as db:
        db.executescript(SCHEMA.read_text())
        db.execute("INSERT INTO collections VALUES ('shared',NULL,'Shared','Fixture')")
        db.execute("INSERT INTO collections VALUES ('private',NULL,'Private','Fixture')")
        db.execute("INSERT INTO agent_config VALUES (1,1)")
        db.execute("INSERT INTO agent_collections VALUES ('shared')")
        db.executemany(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES "
            "(?,?,'journalArticle',?,'{\"date\":\"2026\"}','[]')",
            ((f"paper{i}", f"Synthetic paper {i}", json.dumps([f"Researcher {i}"])) for i in range(10_000)),
        )
        db.executemany("INSERT INTO memberships VALUES (?,?,?)", (
            ("shared" if i < 5000 else "private", f"paper{i}", i) for i in range(10_000)
        ))
        for i in range(1000):
            digest = f"{i:064x}"
            db.execute(
                "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?,?,?,'fixture.pdf',?)",
                (f"file{i}", f"paper{i * 10}", f"Fixture {i}", digest),
            )
            db.execute("INSERT INTO pdf_indexed VALUES (?,8,0)", [digest])
            db.executemany("INSERT INTO pdf_page_text VALUES (?,?,?)", (
                (digest, page, "Retinal calibration reduces drift in a controlled trial."
                 if i % 13 == 0 and page == 4 else "Notes on spatial navigation for the laboratory fixture.")
                for page in range(1, 9)
            ))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--trials", type=int, default=9)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    queries = ["retinal calibration", "spatial navigation"]
    cases = {query: {"query": query, "limit": 12} for query in queries}
    ranked = {query: {**arguments, "order": "relevance"} for query, arguments in cases.items()}
    options = dict(trials=args.trials, tool="search_library_passages", result_key="passages")

    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        make_fixture(directory)
        before = search(args.baseline.resolve(), directory, cases, **options)
        relevance = search(args.candidate.resolve(), directory, ranked, **options)
        papers = search(args.candidate.resolve(), directory, cases, **options)

    for query in queries:
        previous, hits = before[query]
        candidate, candidate_hits = relevance[query]
        diverse, diverse_hits = papers[query]
        assert hits == candidate_hits, query
        assert len(hits) == len(diverse_hits) == 12, query
        for hit in hits + diverse_hits:
            assert int(hit["paper"]["id"].removeprefix("paper")) < 5000, hit
        print(json.dumps({
            "query": query,
            "baseline_ms": previous,
            "candidate_relevance_ms": candidate,
            "candidate_papers_ms": diverse,
            "baseline_median_ms": statistics.median(previous),
            "candidate_relevance_median_ms": statistics.median(candidate),
            "candidate_papers_median_ms": statistics.median(diverse),
            "baseline_distinct_papers": len({hit["paper"]["id"] for hit in hits}),
            "candidate_distinct_papers": len({hit["paper"]["id"] for hit in diverse_hits}),
        }), flush=True)


if __name__ == "__main__":
    main()
