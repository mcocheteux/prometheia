"""Measure title-based fallback edges and local evidence retrieval in a focused library."""
import argparse
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile

from mcp_passages import make_fixture
from mcp_search import search, source_page


def focused_fixture(directory):
    make_fixture(directory)
    with sqlite3.connect(directory / "library.sqlite") as db:
        db.execute("""
            UPDATE refs SET title=replace(title, 'Synthetic paper ', 'Retinal calibration cohort ')
            WHERE id IN (SELECT reference_id FROM memberships WHERE collection_id='shared')
        """)
        db.executemany("UPDATE refs SET title=?,fields=? WHERE id=?", (
            (title, json.dumps({"abstractNote": abstract}), paper)
            for paper, title, abstract in (
                ("paper0", "Retinal calibration: adaptive photometry", ""),
                ("paper20", "Retinal calibration with adaptive photometry", ""),
                ("paper30", "New optical measurements", "Retinal calibration with adaptive photometry."),
                ("paper40", "Other optical equipment", "Retinal calibration is sometimes used."),
                ("paper5000", "Retinal calibration: adaptive photometry", ""),
            )
        ))
        for index in (1, 4, 500):
            db.execute("UPDATE pdf_page_text SET text=? WHERE pdf_page_text MATCH ? AND page=6",
                       ("Cross-device validation on the control group.", f'digest:"{index:064x}"'))


def run(binary, directory, trials):
    graph = {"paper_id": "paper0", "collection_id": "shared", "connection": "topic", "limit": 12}
    neighborhood = {key: value for key, value in graph.items() if key != "collection_id"}
    graph_ms, edges = search(binary, directory, {"topic": graph}, trials,
                         tool="related_papers", result_key="edges")["topic"]
    passage_ms, passages = search(
        binary, directory, {"topic": {
            "query": "cross-device validation", "collection_id": "shared", "neighborhood": neighborhood,
        }},
        trials, tool="search_library_passages", result_key="passages",
    )["topic"]
    assert all(int(edge["to"].removeprefix("paper")) < 5000 for edge in edges)
    return {
        "graph_ms": graph_ms, "graph_median_ms": statistics.median(graph_ms),
        "passages_ms": passage_ms, "passages_median_ms": statistics.median(passage_ms),
        "edges": edges, "passages": passages,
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
        focused_fixture(directory)
        baseline = run(args.baseline.resolve(), directory, args.trials)
        candidate = run(args.candidate.resolve(), directory, args.trials)
    assert len(baseline["edges"]) == 2, baseline["edges"]
    assert not baseline["passages"], baseline["passages"]
    assert len(candidate["edges"]) == 12, candidate["edges"]
    assert candidate["edges"][0]["to"] == "paper20"
    assert candidate["edges"][1]["to"] == "paper30"
    broad = next(edge for edge in candidate["edges"] if edge["to"] == "paper10")
    assert broad["shared_topics"] == ["retinal calibration"]
    assert [source_page(hit["source_url"]) for hit in candidate["passages"]] == [("file1", 6)]
    print(json.dumps({"baseline": baseline, "candidate": candidate}, indent=2))


if __name__ == "__main__":
    main()
