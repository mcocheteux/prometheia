"""Measure author grouping, graph traversal, and evidence search through local MCP."""
import argparse
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile

from mcp_passages import make_fixture
from mcp_search import search, source_page

VARIANTS = ("Ana García", "García, Ana", "Ana Garcia", "Ana Garci\u0301a")
PAPERS = {f"paper{i * 10}" for i in range(12)}
OLD_MATCHES = {f"paper{i * 10}" for i in (0, 4, 8)}


def fixture(directory):
    make_fixture(directory)
    with sqlite3.connect(directory / "library.sqlite") as db:
        db.executemany("UPDATE refs SET authors=? WHERE id=?", (
            (json.dumps([VARIANTS[i % len(VARIANTS)]]), f"paper{i * 10}") for i in (*range(12), 500)
        ))


def measure(binary, directory, trials, expected, group_count):
    def measure_tool(tool, result_key, arguments):
        return search(binary, directory, {"author": {"collection_id": "shared", **arguments}},
                      trials, tool=tool, result_key=result_key)["author"]

    group_ms, groups = measure_tool("list_research_groups", "groups", {"kind": "author", "query": "ana"})
    graph_ms, edges = measure_tool("related_papers", "edges",
                                    {"paper_id": "paper0", "connection": "author", "limit": 12})
    search_ms, passages = measure_tool("search_library_passages", "passages", {
        "query": "spatial navigation", "group": {"kind": "author", "key": "ana garcía"}, "limit": 25
    })

    assert len(groups) == group_count
    assert sum(group["paper_count"] for group in groups) == 12
    assert {edge["to"] for edge in edges} == expected - {"paper0"}
    assert {hit["paper"]["id"] for hit in passages} == expected
    assert all(source_page(hit["source_url"]) == (hit["attachment_id"], hit["page"]) for hit in passages)
    return {
        "groups": len(groups), "related_papers": len(edges), "papers_with_passages": len(expected),
        "passages": len(passages),
        **{name + "_time": {"samples_ms": samples, "median_ms": statistics.median(samples)}
           for name, samples in (("groups", group_ms), ("graph", graph_ms), ("passages", search_ms))},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--trials", type=int, default=15)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        fixture(directory)
        baseline = measure(args.baseline.resolve(), directory, args.trials, OLD_MATCHES, 4)
        candidate = measure(args.candidate.resolve(), directory, args.trials, PAPERS, 1)
    print(json.dumps({"baseline": baseline, "candidate": candidate}, indent=2))


if __name__ == "__main__":
    main()
