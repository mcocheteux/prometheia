#!/usr/bin/env python3
"""Measure a DOI graph lookup and scoped passage search through local MCP."""

import argparse
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile

from mcp_passages import make_fixture
from mcp_search import search, source_page


def seed_outgoing_references(db, ids):
    mentions = [f"10.2500/target-{index}" for index in ids]
    db.executemany("UPDATE refs SET fields=? WHERE id=?", [
        (json.dumps({"DOI": doi, "date": "2026"}), f"paper{index * 10}")
        for index, doi in zip(ids, mentions, strict=True)
    ])
    db.execute(
        "UPDATE pdf_page_text SET text=text || ? WHERE digest MATCH ? AND page=8",
        (" Studies reviewed: " + "; ".join(mentions) + ".", "0" * 64),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--trials", type=int, default=15)
    parser.add_argument("--outgoing", action="store_true", help="Also follow DOIs in the seed PDF")
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    sources = range(1, 13)
    expected = {f"paper{i * 10}" for i in sources}
    seed = {"paper_id": "paper0", "connection": "doi"}
    binary = args.binary.resolve()
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        make_fixture(directory)
        with sqlite3.connect(directory / "library.sqlite") as db:
            db.execute("UPDATE refs SET fields=? WHERE id='paper0'",
                       [json.dumps({"DOI": "10.2500/benchmark", "date": "2026"})])
            db.executemany(
                "UPDATE pdf_page_text SET text=text || ? WHERE digest MATCH ? AND page=7",
                [(" Comparative luminance study, DOI 10.2500/benchmark.", f"{i:064x}")
                 for i in [*sources, *range(500, 512)]],
            )
            db.execute(
                "UPDATE pdf_page_text SET text=text || ? WHERE digest MATCH ? AND page=7",
                (" Tokens alone do not link 10 2500 benchmark.", f"{13:064x}"),
            )
            if args.outgoing:
                seed_outgoing_references(db, [*sources, *range(500, 512)])
        edges_ms, edges = search(binary, directory, {"doi": seed}, args.trials,
                                 tool="related_papers", result_key="edges")["doi"]
        passages_ms, passages = search(
            binary, directory, {"doi": {"query": "luminance", "neighborhood": seed}},
            args.trials, tool="search_library_passages", result_key="passages",
        )["doi"]
        outgoing = {}
        if args.outgoing:
            outgoing_args = {"paper_id": "paper0", "connection": "references"}
            outgoing_ms, references = search(
                binary, directory, {"references": outgoing_args}, args.trials,
                tool="related_papers", result_key="edges",
            )["references"]
            assert {edge["to"] for edge in references} == expected
            assert len(references) == len(expected)
            assert all(edge["from"] == "paper0" and
                       source_page(edge["doi_mention"]["source_url"]) == ("file0", 8)
                       for edge in references)
            outgoing = {"outgoing_graph_ms": outgoing_ms, "outgoing_graph_median_ms": statistics.median(outgoing_ms)}
    assert {edge["from"] for edge in edges} == expected
    assert {hit["paper"]["id"] for hit in passages} == expected
    assert len(edges) == len(passages) == len(expected)
    assert all(edge["to"] == "paper0" and edge["doi_mention"]["page"] == 7 for edge in edges)
    page_links = {edge["doi_mention"]["source_url"] for edge in edges}
    assert {hit["source_url"] for hit in passages} == page_links
    print(json.dumps({
        "shared_mention_papers": len(edges),
        "trials": args.trials,
        "graph_ms": edges_ms,
        "graph_median_ms": statistics.median(edges_ms),
        "neighborhood_search_ms": passages_ms,
        "neighborhood_search_median_ms": statistics.median(passages_ms),
        **outgoing,
    }, indent=2))


if __name__ == "__main__":
    main()
