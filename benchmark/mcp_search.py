#!/usr/bin/env python3
"""Compare warm MCP search calls through the stdio process on synthetic libraries."""

import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import sqlite3
import statistics
import subprocess
import tempfile
import time
from urllib.parse import parse_qs, urlsplit

SCHEMA = Path(__file__).resolve().parents[1] / "library/src/schema.sql"


def source_page(link):
    url = urlsplit(link)
    assert (url.scheme, url.netloc) == ("prometheia", "open")
    query = parse_qs(url.query, strict_parsing=True)
    (attachment,) = query["attachment"]
    (page,) = query["page"]
    return attachment, int(page)


def make_fixture(directory, shared, old_schema):
    directory.mkdir()
    with sqlite3.connect(directory / "library.sqlite") as db:
        db.executescript(SCHEMA.read_text())
        if old_schema:
            db.execute("DROP INDEX IF EXISTS memberships_by_reference")
        db.executemany(
            "INSERT INTO collections (id, name, library) VALUES (?, ?, 'Fixture')",
            ((f"collection-{i:02}", f"Collection {i:02}") for i in range(100)),
        )
        db.executemany(
            "INSERT INTO refs (id, title, kind, authors, fields, tags) VALUES "
            "(?, ?, 'journalArticle', ?, ?, ?)",
            (
                (
                    f"paper-{i:05}",
                    f"Navigation study {i:05}",
                    json.dumps(["Ada Researcher"]),
                    json.dumps({"abstractNote": f"An experimental study of city maps. Protocol {i:05}."}),
                    json.dumps(["cartography"]),
                )
                for i in range(10_000)
            ),
        )
        db.executemany(
            "INSERT INTO memberships VALUES (?, ?, ?)",
            ((f"collection-{i // 100:02}", f"paper-{i:05}", i % 100) for i in range(10_000)),
        )
        db.execute("INSERT INTO agent_config VALUES (1, 1)")
        db.execute(
            "INSERT INTO agent_collections SELECT id FROM collections ORDER BY id LIMIT ?", (shared,)
        )


@contextmanager
def connect_mcp(binary, directory):
    with subprocess.Popen(
        [binary, "mcp", "--library", directory],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    ) as process:
        request_id = 0

        def send(message, **payload):
            process.stdin.write(json.dumps({"jsonrpc": "2.0", "method": message, **payload}) + "\n")
            process.stdin.flush()

        def request(method, params):
            nonlocal request_id
            request_id += 1
            send(method, id=request_id, params=params)
            reply = json.loads(process.stdout.readline())
            assert reply["id"] == request_id, reply
            return reply["result"]

        try:
            request(
                "initialize",
                {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": {"name": "mcp-search-benchmark", "version": "1"},
                },
            )
            send("notifications/initialized")
            yield request
        finally:
            process.stdin.close()


def search(binary, directory, cases, trials, *, tool="search_papers", result_key="papers"):
    with connect_mcp(binary, directory) as request:
        measurements = {}
        for label, args in cases.items():
            samples = []
            for run in range(trials + 1):
                started = time.perf_counter()
                response = request("tools/call", {"name": tool, "arguments": args})
                matches = response["structuredContent"][result_key]
                elapsed = (time.perf_counter() - started) * 1000
                if run:
                    assert matches == original, label
                    samples.append(round(elapsed, 2))
                else:
                    original = matches
            measurements[label] = (samples, original)
    return measurements


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--trials", type=int, default=5)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")

    with tempfile.TemporaryDirectory() as work:
        for shared, cases in [
            (5, {
                "limited scope, metadata match": {"query": "protocol 00499"},
                "limited scope, no match": {"query": "protocol 09999"},
            }),
            (100, {
                "full scope, exact title": {"query": "Navigation study 09999"},
                "full scope, selected collection": {"query": "cartography", "collection_id": "collection-99"},
                "full scope, common title": {"query": "navigation"},
            }),
        ]:
            baseline_dir = Path(work) / f"baseline-{shared}"
            candidate_dir = Path(work) / f"candidate-{shared}"
            make_fixture(baseline_dir, shared, old_schema=True)
            make_fixture(candidate_dir, shared, old_schema=False)
            baseline = search(args.baseline.resolve(), baseline_dir, cases, args.trials)
            candidate = search(args.candidate.resolve(), candidate_dir, cases, args.trials)
            for label, (before, papers) in baseline.items():
                after, candidate_papers = candidate[label]
                assert papers == candidate_papers, label
                print(json.dumps({
                    "scenario": label, "shared_collections": shared, "matching_papers_returned": len(papers),
                    "baseline_ms": before, "candidate_ms": after,
                    "baseline_median_ms": statistics.median(before),
                    "candidate_median_ms": statistics.median(after),
                }), flush=True)


if __name__ == "__main__":
    main()
