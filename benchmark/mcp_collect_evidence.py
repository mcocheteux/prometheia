#!/usr/bin/env python3
"""Compare one graph-scoped evidence request with separate searches and citations."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import sqlite3
from statistics import median
import tempfile
from time import perf_counter

from mcp_passages import make_fixture
from mcp_search import connect_mcp


QUERIES = [
    {"query": "retinal calibration"},
    {"query": "spatial navigation"},
    {"query": "controlled trial"},
    {"query": "laboratory fixture"},
    {"query": "drift", "alternatives": ["repeatability"]},
    {"query": "limitations"},
]
SCOPE = {"neighborhood": {"paper_id": "paper0", "connection": "topic", "limit": 25}}
LIMIT = 3


def fixture(directory):
    make_fixture(directory)
    with sqlite3.connect(directory / "library.sqlite") as db:
        db.executemany("UPDATE refs SET title=? WHERE id=?", (
            (f"Adaptive photometry study {index}", f"paper{10 * index}") for index in range(26)
        ))
        db.execute("UPDATE refs SET title='Adaptive photometry study' WHERE id='paper5000'")


def measure(binary, directory, trials):
    with connect_mcp(binary, directory) as request:
        def tool(name, arguments):
            reply = request("tools/call", {"name": name, "arguments": arguments})
            if reply.get("isError"):
                raise RuntimeError(f"{name} failed: {reply}")
            return reply["structuredContent"]

        def batch():
            response = tool("collect_evidence", {
                "queries": QUERIES, "passages_per_query": LIMIT, **SCOPE,
            })
            coverage = response["indexed_pdfs"], response["shared_pdfs"]
            return (coverage, response["results"], response["bibliography"],
                    response["sources"], response["related_groups"])

        def separate():
            results = []
            paper_ids = {}
            coverage = None
            for query in QUERIES:
                response = tool("search_library_passages", {**query, **SCOPE, "limit": LIMIT})
                counts = response.pop("indexed_pdfs"), response.pop("shared_pdfs")
                if coverage is None:
                    coverage = counts
                assert counts == coverage
                for passage in response["passages"]:
                    paper_ids[passage["paper"]["id"]] = None
                results.append({"query": query["query"], **response})
            bibliography = tool("get_citation_records", {"paper_ids": list(paper_ids)})["records"]
            return coverage, results, bibliography

        expected = batch()
        assert separate() == expected[:3]
        coverage, results, bibliography, sources, groups = expected
        assert coverage == (26, 26)
        assert [len(row["passages"]) for row in results] == [2, 3, 2, 3, 2, 0]
        assert len(bibliography) == 4
        assert all(int(entry["paper_id"].removeprefix("paper")) < 5000 for entry in bibliography)
        expected_indices = {}
        for index, result in enumerate(results):
            for passage in result["passages"]:
                expected_indices.setdefault(passage["source_url"], []).append(index)
        assert len(sources) == len(expected_indices)
        assert {source["source_url"]: source["query_indices"] for source in sources} == expected_indices
        assert {source["paper_id"] for source in sources} == {row["paper_id"] for row in bibliography}
        assert any(group["kind"] == "topic" and group["key"] == "adaptive photometry" for group in groups)

        timings = {"batch": [], "separate": []}
        runners = [("batch", batch), ("separate", separate)]
        for trial in range(trials):
            for label, runner in (runners if trial % 2 == 0 else reversed(runners)):
                start = perf_counter()
                response = runner()
                elapsed_ms = (perf_counter() - start) * 1000
                assert response == (expected if label == "batch" else expected[:3])
                timings[label].append(round(elapsed_ms, 2))
    return {"timings_ms": timings, "bibliography_ids": [entry["paper_id"] for entry in bibliography],
            "distinct_source_pages": len(sources), "related_groups": groups,
            "scope_indexed_pdfs": coverage[0], "passages_per_query": [len(row["passages"]) for row in results]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--trials", type=int, default=15)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        fixture(directory)
        result = measure(binary, directory, args.trials)
    with binary.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    result.update(
        host=platform.platform(),
        binary_sha256=digest,
        trials=args.trials,
        medians_ms={name: round(median(values), 2) for name, values in result["timings_ms"].items()},
    )
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
