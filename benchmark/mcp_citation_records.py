"""Verify and time CSL-JSON batches from the private Linux package."""
import argparse
import json
from pathlib import Path
import sqlite3
import statistics
import tempfile

from mcp_passages import make_fixture
from mcp_search import connect_mcp, search

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--bibliography", type=Path, help="Optional CSL-JSON output for schema validation")
    args = parser.parse_args()
    binary = args.binary.resolve()
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        make_fixture(directory)
        with sqlite3.connect(directory / "library.sqlite") as db:
            ids = [f"paper{i}" for i in range(25)]
            db.executemany("UPDATE refs SET fields=? WHERE id=?", (
                (json.dumps({
                    "publicationTitle": "Journal of Optical Methods", "date": "2024-06-00 June 2024",
                    "DOI": f"https://doi.org/10.2500/Fixture{i}", "volume": "5", "issue": "2",
                    "pages": "20-40", "URL": f"https://example.org/studies/{i}", "abstractNote": "Work in progress",
                }), paper) for i, paper in enumerate(ids)
            ))
            for paper in ids:
                db.execute("INSERT INTO creator_details VALUES (?,?)", (paper, json.dumps([
                    {"given": "Ana", "family": "Muñoz", "literal": False, "role": "author"},
                    {"given": "", "family": "Research Collective", "literal": True, "role": "author"},
                ])))
        samples, records = search(binary, directory, {"batch": {"paper_ids": ids}}, 15,
                                  tool="get_citation_records", result_key="records")["batch"]
        assert [row["paper_id"] for row in records] == ids
        bibliography = [record["csl_json"] for record in records]
        for i, item in enumerate(bibliography):
            assert item["id"] == ids[i]
            assert item["type"] == "article-journal"
            assert item["container-title"] == "Journal of Optical Methods"
            assert item["author"][0] == {"given": "Ana", "family": "Muñoz"}
            assert item["author"][1] == {"literal": "Research Collective"}
            assert item["issued"] == {"date-parts": [[2024, 6]]}
            assert item["DOI"] == f"10.2500/fixture{i}"
            assert item["URL"] == f"https://example.org/studies/{i}"
            assert "abstract" not in item and "note" not in item
        with connect_mcp(binary, directory) as request:
            invalid = request("tools/call", {"name": "get_citation_records",
                                             "arguments": {"paper_ids": ["paper5000", "unknown"]}})
            denied = invalid["structuredContent"]["records"]
            assert denied[0]["error"] == denied[1]["error"]
            assert all("csl_json" not in row for row in denied)
            with sqlite3.connect(directory / "library.sqlite") as db:
                db.execute("UPDATE agent_config SET enabled=0 WHERE singleton=1")
            revoked = request("tools/call", {"name": "get_citation_records", "arguments": {"paper_ids": ids}})
            assert revoked["isError"]
        if args.bibliography:
            args.bibliography.write_text(json.dumps(bibliography, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(json.dumps({"records": len(records), "warm_ms": samples, "median_ms": statistics.median(samples)}))


if __name__ == "__main__":
    main()
