#!/usr/bin/env python3
"""Measure scoped topic discovery and evidence retrieval across plural variants."""

import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import sqlite3
from statistics import median
import tempfile
import time

from mcp_passages import make_fixture
from mcp_search import connect_mcp, source_page


CASES = {
    "groups": ("list_research_groups", {"kind": "topic", "query": "battery sensors", "limit": 25}),
    "graph": ("related_papers", {"paper_id": "paper0", "connection": "topic", "limit": 25}),
    "passages": ("search_library_passages", {
        "query": "controlled load",
        "neighborhood": {"paper_id": "paper0", "connection": "topic", "limit": 25},
    }),
}


def fixture(directory):
    make_fixture(directory)
    with sqlite3.connect(directory / "library.sqlite") as db:
        db.executemany("UPDATE refs SET title=?,fields=? WHERE id=?", (
            (title, json.dumps({"abstractNote": abstract}), paper)
            for paper, title, abstract in (
                ("paper0", "Battery sensors", ""),
                ("paper10", "Battery sensor controls", ""),
                ("paper20", "Electrical equipment", "Battery sensors monitor load."),
                ("paper30", "Battery. Sensors", ""),
                ("paper5000", "Battery sensor controls", ""),
            )
        ))
        for index in (1, 500):
            db.execute(
                "UPDATE pdf_page_text SET text=? WHERE pdf_page_text MATCH ? AND page=6",
                ("Results under controlled load.", f'digest:"{index:064x}"'),
            )


def call(request, case):
    name, arguments = CASES[case]
    result = request("tools/call", {"name": name, "arguments": arguments})
    assert not result.get("isError"), result
    return result["structuredContent"]


def measure(binaries, directory, trials):
    with ExitStack() as stack:
        requests = {
            label: stack.enter_context(connect_mcp(binary, directory))
            for label, binary in binaries.items()
        }
        expected = {
            label: {case: call(request, case) for case in CASES}
            for label, request in requests.items()
        }
        samples = {label: {case: [] for case in CASES} for label in binaries}
        for trial in range(trials):
            for case in CASES:
                order = requests if trial % 2 == 0 else reversed(requests)
                for label in order:
                    start = time.perf_counter()
                    response = call(requests[label], case)
                    elapsed = (time.perf_counter() - start) * 1000
                    assert response == expected[label][case]
                    samples[label][case].append(round(elapsed, 2))
    return expected, samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--trials", type=int, default=15)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    binaries = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        fixture(directory)
        results, samples = measure(binaries, directory, args.trials)

    summary = {}
    for label, calls in results.items():
        neighbors = {edge["to"]: edge["shared_topics"] for edge in calls["graph"]["edges"]}
        topic = next(group for group in calls["groups"]["groups"] if group["label"] == "battery sensors")
        assert "paper5000" not in neighbors and "paper5000" not in topic["example_paper_ids"]
        summary[label] = {
            "group_paper_count": topic["paper_count"],
            "group_key": topic["key"],
            "related_topics": neighbors,
            "sources": [passage["source_url"] for passage in calls["passages"]["passages"]],
            "median_ms": {case: median(values) for case, values in samples[label].items()},
            "samples_ms": samples[label],
        }
    assert summary["baseline"]["group_paper_count"] == 2
    assert summary["candidate"]["group_paper_count"] == 3
    assert summary["candidate"]["related_topics"]["paper10"] == ["battery sensors"]
    assert summary["candidate"]["related_topics"]["paper30"] == []
    assert summary["baseline"]["sources"] == []
    assert [source_page(link) for link in summary["candidate"]["sources"]] == [("file1", 6)]
    print(json.dumps({"trials": args.trials, **summary}, indent=2))


if __name__ == "__main__":
    main()
