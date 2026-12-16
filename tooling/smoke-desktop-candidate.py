#!/usr/bin/env python3
"""Verify a private desktop package and its launch against a disposable library."""

import argparse
from contextlib import closing
import ctypes
import hashlib
import json
import os
from queue import Empty, Queue
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from threading import Thread
import time
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmark"))
from make_desktop_fixture import pdf
from mcp_search import source_page

APP_ID = "com.mattiko.prometheia"
DESKTOP_READY = b"Prometheia desktop ready"
SOURCE_LINK_OPENED = b"Prometheia source link "
PAPERS = [
    ("paper", "Candidate upgrade fixture", "attachment"),
    ("second", "Candidate upgrade follow-up", "second-pdf"),
    ("private", "Candidate upgrade private", "private-pdf"),
]
PDFS = {
    attachment: pdf(index, ("0.03 0.74 0.28",) if index == 1 else ())
    for index, (_, _, attachment) in enumerate(PAPERS)
}
DIGESTS = {attachment: hashlib.sha256(data).hexdigest() for attachment, data in PDFS.items()}
CONNECTOR_FILES = (
    "LICENSE",
    "extension/capture.mjs",
    "extension/fonts/OFL-DM-Sans.txt",
    "extension/fonts/dm-sans-latin-ext.woff2",
    "extension/fonts/dm-sans-latin.woff2",
    "extension/fonts/dm-sans.css",
    "extension/icon.png",
    "extension/manifest.json",
    "extension/popup.css",
    "extension/popup.html",
    "extension/popup.mjs",
)


def sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def write_checksum(path, checksum):
    line = f"{checksum}  {path.name}\n"
    path.with_name(path.name + ".sha256").write_text(line, encoding="utf-8")
    return line


def verify_package(directory, suffix):
    packages = list(directory.glob(f"*.{suffix}"))
    if len(packages) != 1:
        raise RuntimeError(f"Expected exactly one {suffix} package in {directory}.")
    package = packages[0]
    expected, filename = Path(f"{package}.sha256").read_text().split(maxsplit=1)
    if filename.strip().lstrip("*") != package.name:
        raise RuntimeError("The checksum names a different package.")
    digest = sha256(package)
    if digest != expected.lower():
        raise RuntimeError(f"Checksum mismatch for {package.name}.")
    return package.resolve(), digest


def verify_windows_x64(binary):
    with binary.open("rb") as file:
        header = file.read(64)
        if len(header) != 64 or header[:2] != b"MZ":
            raise RuntimeError(f"{binary.name} does not have a Windows executable header.")
        file.seek(int.from_bytes(header[60:64], "little"))
        if file.read(6) != b"PE\0\0\x64\x86":
            raise RuntimeError(f"{binary.name} is not a Windows x64 executable.")


def verify_versions(root):
    import tomllib

    version = json.loads((root / "package.json").read_text())["version"]
    lock = json.loads((root / "package-lock.json").read_text())
    tauri = json.loads((root / "src-tauri/tauri.conf.json").read_text())
    versions = {
        "package-lock.json": lock["version"],
        "package-lock.json (root package)": lock["packages"][""]["version"],
        "src-tauri/tauri.conf.json": tauri["version"],
    }
    for crate in ("library", "src-tauri"):
        manifest = root / crate / "Cargo.toml"
        versions[f"{crate}/Cargo.toml"] = tomllib.loads(manifest.read_text())["package"]["version"]
        cargo_lock = root / crate / "Cargo.lock"
        packages = {entry["name"]: entry["version"] for entry in tomllib.loads(cargo_lock.read_text())["package"]
                    if "source" not in entry}
        names = ("prometheia", "prometheia-library") if crate == "src-tauri" else ("prometheia-library",)
        for name in names:
            versions[f"{crate}/Cargo.lock ({name})"] = packages[name]
    for file, value in versions.items():
        if value != version:
            raise RuntimeError(f"{file} has version {value}. Expected {version} from package.json.")
    return version


def require_commit(commit):
    if not re.fullmatch(r"[a-f0-9]{40}", commit):
        raise RuntimeError("Supply the full source commit SHA.")


def package_connector(root, output, commit, *, web_store=False):
    require_commit(commit)
    manifest_path = "extension/manifest.json"
    manifest = json.loads(subprocess.check_output(
        ["git", "show", f"{commit}:{manifest_path}"], cwd=root,
    ))
    version = manifest["version"]
    if not re.fullmatch(r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){0,3}", version):
        raise RuntimeError("The connector manifest must use a numeric browser extension version.")
    parts = [int(part) for part in version.split(".")]
    if not any(parts) or max(parts) > 65535 or manifest["manifest_version"] != 3:
        raise RuntimeError("The connector manifest has an unsupported version.")

    output = output.resolve()
    suffix = "-web-store" if web_store else ""
    name = f"Save-to-Prometheia-{version}{suffix}.zip"
    destination = output / name
    with tempfile.TemporaryDirectory(dir=output) as temp:
        private_archive = Path(temp) / "connector.zip"
        subprocess.run(["git", "archive", "--format=zip", "-o", str(private_archive), commit,
                        "--", *CONNECTOR_FILES], cwd=root, check=True)
        archive = private_archive
        expected = CONNECTOR_FILES
        if web_store:
            archive = Path(temp) / name
            expected = tuple(path.removeprefix("extension/") for path in CONNECTOR_FILES)
            with ZipFile(private_archive) as source, ZipFile(archive, "w") as store:
                for source_path, store_path in zip(CONNECTOR_FILES, expected, strict=True):
                    info = ZipInfo(store_path, source.getinfo(source_path).date_time)
                    store.writestr(info, source.read(source_path), compress_type=ZIP_DEFLATED)
        with ZipFile(archive) as contents:
            files = [entry.filename for entry in contents.infolist() if not entry.is_dir()]
            if sorted(files) != sorted(expected) or contents.testzip():
                raise RuntimeError("The connector archive is missing required files or failed verification.")
        if destination.exists() or destination.with_name(name + ".sha256").exists():
            raise RuntimeError(f"Connector output already exists: {destination}.")
        checksum = sha256(archive)
        archive.rename(destination)
    return {"version": version, "filename": name, "sha256": checksum}


def distribution_verification(directory, platform, commit, checksum):
    if platform == "linux-amd64":
        return {"kind": "sha256"}
    record_path = directory / "verification.json"
    if not record_path.is_file():
        raise RuntimeError(f"{platform} is missing the native distribution verification record.")
    record = json.loads(record_path.read_text(encoding="utf-8"))
    if (record.get("platform"), record.get("source_commit"), record.get("sha256")) != (platform, commit, checksum):
        raise RuntimeError(f"{platform} verification record does not match the installer bytes and source commit.")
    if platform.startswith("macos-"):
        submission = record.get("notary_submission_id", "")
        if record.get("kind") != "apple-notarized" or not isinstance(submission, str) or not re.fullmatch(
            r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", submission, re.I,
        ):
            raise RuntimeError(f"{platform} did not record an accepted macOS notarization.")
        return {"kind": "apple-notarized", "notary_submission_id": submission}
    thumbprint = record.get("signer_thumbprint", "")
    if (record.get("kind") != "windows-authenticode" or record.get("timestamped") is not True
            or not isinstance(thumbprint, str)
            or not re.fullmatch(r"[A-F0-9]{40}", thumbprint)):
        raise RuntimeError(f"{platform} did not record a timestamped Authenticode signature.")
    return {"kind": "windows-authenticode", "signer_thumbprint": thumbprint, "timestamped": True}


def assemble_candidate(directory, output, commit, version, root=ROOT, *, distribution=False):
    require_commit(commit)
    platforms = {
        "linux-amd64": "amd64.deb",
        "macos-arm64": "aarch64.dmg",
        "macos-x64": "x64.dmg",
        "windows-x64": "x64-setup.exe",
    }
    installers = []
    for platform, target in platforms.items():
        artifact = directory / f"prometheia-{platform}"
        if (artifact / "source-commit.txt").read_text().strip() != commit:
            raise RuntimeError(f"{platform} was built from a different commit.")
        package, checksum = verify_package(artifact, target.rsplit(".", 1)[1])
        if package.name != f"Prometheia_{version}_{target}":
            raise RuntimeError(f"Unexpected installer for {platform}: {package.name}.")
        verification = distribution_verification(artifact, platform, commit, checksum) if distribution else None
        installers.append((platform, package, checksum, verification))

    output = output.resolve()
    if output.exists():
        raise RuntimeError(f"Candidate output already exists: {output}")
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        candidate = Path(temp) / "candidate"
        candidate.mkdir()
        checksums = []
        artifacts = []
        for platform, package, checksum, verification in installers:
            path = candidate / package.name
            shutil.copyfile(package, path)
            if sha256(path) != checksum:
                raise RuntimeError(f"Checksum mismatch while copying {package.name}.")
            checksums.append(write_checksum(path, checksum))
            entry = {"platform": platform, "filename": package.name, "sha256": checksum}
            if verification is not None:
                entry["verification"] = verification
            artifacts.append(entry)
        connector = package_connector(root, candidate, commit)
        checksums.append(write_checksum(candidate / connector["filename"], connector["sha256"]))
        (candidate / "SHA256SUMS").write_text("".join(checksums))
        manifest = {"version": version, "source_commit": commit, "artifacts": artifacts, "connector": connector}
        filename = "distribution.json" if distribution else "candidate.json"
        (candidate / filename).write_text(json.dumps(manifest, indent=2) + "\n")
        candidate.rename(output)
    print(output)


def library_path():
    if sys.platform == "win32":
        root = Path(os.environ["LOCALAPPDATA"])
    elif sys.platform == "darwin":
        root = Path.home() / "Library/Application Support"
    else:
        root = Path(os.environ.get("XDG_DATA_HOME", str(Path.home() / ".local/share")))
    return root / APP_ID / "library.sqlite"


def visible_window(pid, *, check_work_area=False):
    if sys.platform != "win32":
        return True
    from ctypes import wintypes

    user32 = ctypes.windll.user32
    callback_type = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    user32.GetWindowThreadProcessId.argtypes = (wintypes.HWND, ctypes.POINTER(wintypes.DWORD))
    user32.IsWindowVisible.argtypes = (wintypes.HWND,)
    user32.EnumWindows.argtypes = (callback_type, wintypes.LPARAM)
    windows = []

    @callback_type
    def visit(handle, _):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(handle, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(handle):
            windows.append(handle)
        return True

    user32.EnumWindows(visit, 0)
    if windows and check_work_area:
        verify_windows_work_area(windows[0])
    return bool(windows)


def verify_windows_work_area(window):
    from ctypes import wintypes

    class MonitorInfo(ctypes.Structure):
        _fields_ = [
            ("size", wintypes.DWORD),
            ("monitor", wintypes.RECT),
            ("work", wintypes.RECT),
            ("flags", wintypes.DWORD),
        ]

    user32 = ctypes.windll.user32
    user32.MonitorFromWindow.argtypes = (wintypes.HWND, wintypes.DWORD)
    user32.MonitorFromWindow.restype = wintypes.HANDLE
    user32.GetMonitorInfoW.argtypes = (wintypes.HANDLE, ctypes.POINTER(MonitorInfo))
    user32.SetThreadDpiAwarenessContext.argtypes = (ctypes.c_void_p,)
    user32.SetThreadDpiAwarenessContext.restype = ctypes.c_void_p
    frame_bounds = ctypes.windll.dwmapi.DwmGetWindowAttribute
    frame_bounds.argtypes = (wintypes.HWND, wintypes.DWORD, ctypes.POINTER(wintypes.RECT), wintypes.DWORD)
    visible_frame = wintypes.RECT()
    monitor = MonitorInfo(size=ctypes.sizeof(MonitorInfo))
    # Match DWM's physical coordinates even when the smoke runner is DPI unaware.
    previous_dpi_context = user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
    try:
        nearest = user32.MonitorFromWindow(window, 2)
        if not user32.GetMonitorInfoW(nearest, ctypes.byref(monitor)):
            raise RuntimeError("Could not read the Windows monitor work area.")
        if frame_bounds(window, 9, ctypes.byref(visible_frame), ctypes.sizeof(visible_frame)) != 0:
            raise RuntimeError("Could not read the visible Windows window frame.")
    finally:
        if previous_dpi_context:
            user32.SetThreadDpiAwarenessContext(previous_dpi_context)

    def edges(rect):
        return rect.left, rect.top, rect.right, rect.bottom

    left, top, right, bottom = edges(visible_frame)
    work = monitor.work
    if left < work.left or top < work.top or right > work.right or bottom > work.bottom:
        raise RuntimeError(f"Window frame {edges(visible_frame)} extends beyond the work area {edges(work)}.")


def verify_library(db, stage):
    with closing(sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True, timeout=1)) as conn:
        # The baseline deliberately removes this rebuildable index from the fixture.
        # Its presence proves that the candidate actually opened the existing database.
        if not conn.execute(
            "SELECT 1 FROM sqlite_schema WHERE type='index' AND name='refs_attachments'"
        ).fetchone():
            return False
        tables = conn.execute(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN "
            "('refs','attachments','annotations','notes','note_edits','agent_config','agent_collections')"
        ).fetchone()[0]
        if tables != 7:
            return False
        if conn.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
            raise RuntimeError("Library integrity check failed.")
        if stage != "upgrade":
            if conn.execute("SELECT id FROM refs LIMIT 1").fetchone():
                raise RuntimeError("Expected an empty library.")
            return True

        expected = {
            "SELECT id, title FROM refs ORDER BY id": sorted((paper, title) for paper, title, _ in PAPERS),
            "SELECT collection_id, reference_id FROM memberships ORDER BY reference_id": [
                ("collection", "paper"), ("collection", "second"),
            ],
            "SELECT id, digest FROM attachments ORDER BY id": sorted(DIGESTS.items()),
            "SELECT note_id, plain_text FROM note_edits": [("note", "Edited before upgrade")],
            "SELECT id, page_label, text FROM annotations": [("highlight", "1", "Fixture excerpt")],
            "SELECT enabled FROM agent_config": [(1,)],
            "SELECT collection_id FROM agent_collections": [("collection",)],
        }
        for query, records in expected.items():
            if conn.execute(query).fetchall() != records:
                raise RuntimeError(f"Upgrade changed fixture records for {query}.")
        permission_table = conn.execute(
            "SELECT 1 FROM sqlite_schema WHERE type='table' AND name='agent_note_permission'"
        ).fetchone()
        if permission_table and conn.execute("SELECT 1 FROM agent_note_permission").fetchone():
            raise RuntimeError("Upgrade unexpectedly enabled agent note creation.")

    for attachment, data in PDFS.items():
        path = db.parent / "pdfs" / f"{DIGESTS[attachment]}.pdf"
        if path.read_bytes() != data:
            raise RuntimeError(f"Upgrade changed fixture PDF {attachment}.")
    return True


def seed_library(db, *, for_upgrade):
    for attachment, data in PDFS.items():
        (db.parent / "pdfs" / f"{DIGESTS[attachment]}.pdf").write_bytes(data)
    with closing(sqlite3.connect(db)) as conn, conn:
        conn.execute("PRAGMA foreign_keys=ON")
        conn.executemany(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?,?,'journalArticle','[]','{}','[]')",
            [(paper, title) for paper, title, _ in PAPERS],
        )
        conn.execute("INSERT INTO collections VALUES ('collection',NULL,'Release fixtures','My Library')")
        conn.execute("INSERT INTO memberships VALUES ('collection','paper',0), ('collection','second',1)")
        conn.execute("INSERT INTO notes VALUES ('note','paper',NULL,'Fixture note','')")
        conn.execute(
            "INSERT INTO note_edits (note_id, title, plain_text) VALUES ('note','Fixture note','Edited before upgrade')"
        )
        conn.execute("INSERT INTO agent_config (singleton,enabled) VALUES (1,1)")
        conn.execute("INSERT INTO agent_collections VALUES ('collection')")
        if for_upgrade:
            conn.execute("DROP INDEX refs_attachments")
        conn.executemany(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) "
            "VALUES (?,?,'Fixture PDF','fixture.pdf',?)",
            [(attachment, paper, DIGESTS[attachment]) for paper, _, attachment in PAPERS],
        )
        conn.execute(
            "INSERT INTO annotations (id,attachment_id,kind,text,comment,color,page_label,position,sort_index,author) "
            "VALUES ('highlight','attachment',1,'Fixture excerpt','','#ffd400','1',?, '00001','')",
            ['{"pageIndex":0,"rects":[[50,730,270,750]]}'],
        )


def index_fixture_pdfs(db):
    with closing(sqlite3.connect(db)) as conn, conn:
        conn.executemany("INSERT INTO pdf_indexed VALUES (?,1,0)", [(digest,) for digest in DIGESTS.values()])
        conn.executemany(
            "INSERT INTO pdf_page_text VALUES (?,1,?)",
            [(digest, f"Prometheia benchmark fixture {index:04d}")
             for index, digest in enumerate(DIGESTS.values())],
        )


def verify_evidence(evidence, shared_pages):
    if (evidence["indexed_pdfs"], evidence["shared_pdfs"]) != (2, 2):
        raise RuntimeError("The evidence batch has the wrong shared PDF coverage.")
    results = evidence["results"]
    if [result["query"] for result in results] != ["fixture 0000", "benchmark fixture", "fixture 0002"]:
        raise RuntimeError("The evidence batch changed the query order.")
    expected_sources = [
        {shared_pages[0]["source_url"]},
        {page["source_url"] for page in shared_pages},
        set(),
    ]
    for result, sources in zip(results, expected_sources, strict=True):
        passages = result["passages"]
        if result["returned_papers"] != len(sources) or len(passages) != len(sources):
            raise RuntimeError(f"Unexpected paper coverage for {result['query']}.")
        if {passage["source_url"] for passage in passages} != sources:
            raise RuntimeError(f"Incorrect source pages for {result['query']}.")
        for passage in passages:
            source = next(page for page in shared_pages if page["source_url"] == passage["source_url"])
            if (
                passage["paper"]["id"] != source["paper_id"]
                or passage["attachment_id"] != source["attachment_id"]
                or passage["page"] != source["page"]
                or passage["excerpt"] != source["text"].strip()
            ):
                raise RuntimeError("Evidence and source page reads disagree.")
    expected = [(paper, paper, title) for paper, title, _ in PAPERS[:2]]
    records = [
        (entry["paper_id"], entry["csl_json"]["id"], entry["csl_json"]["title"])
        for entry in evidence["bibliography"]
    ]
    if records != expected:
        raise RuntimeError("Evidence citations are out of order, duplicated, or outside the shared collection.")
    sources = [
        (source["source_url"], source["paper_id"], source["query_indices"])
        for source in evidence["sources"]
    ]
    if sources != [
        (shared_pages[0]["source_url"], shared_pages[0]["paper_id"], [0, 1]),
        (shared_pages[1]["source_url"], shared_pages[1]["paper_id"], [1]),
    ]:
        raise RuntimeError("Evidence did not link each verified page to all its matching queries.")
    if not any(
        group["kind"] == "topic" and group["key"] == "candidate upgrade"
        and group["evidence_paper_ids"] == ["paper", "second"]
        for group in evidence["related_groups"]
    ):
        raise RuntimeError("Evidence did not connect the two shared papers by topic.")


def verify_mcp(binary, db, stage):
    command = [str(binary.resolve(strict=True)), "mcp", "--library", str(db.parent)]
    expected_notes = {("note", "paper")}
    request_evidence = {
        "queries": [{"query": query} for query in ("fixture 0000", "benchmark fixture", "fixture 0002")],
        "neighborhood": {"paper_id": "paper", "connection": "topic"},
    }
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, encoding="utf-8") as server:
        replies = Queue()

        def read_replies():
            for line in server.stdout:
                replies.put(line)
            replies.put(None)

        Thread(target=read_replies, daemon=True).start()
        request_id = 0

        def send(method, **payload):
            server.stdin.write(json.dumps({"jsonrpc": "2.0", "method": method, **payload}) + "\n")
            server.stdin.flush()

        def request(method, params):
            nonlocal request_id
            request_id += 1
            send(method, id=request_id, params=params)
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                try:
                    line = replies.get(timeout=max(0, deadline - time.monotonic()))
                except Empty:
                    break
                if line is None:
                    raise RuntimeError(f"MCP stopped during {method}. Exit status: {server.poll()}.")
                reply = json.loads(line)
                if reply.get("id") != request_id:
                    continue
                if "error" in reply:
                    raise RuntimeError(f"MCP request {method} failed: {reply['error']}")
                return reply["result"]
            raise RuntimeError(f"Timed out waiting for the packaged MCP server to answer {method}.")

        def call_tool(name, arguments):
            return request("tools/call", {"name": name, "arguments": arguments})

        def tool(name, **arguments):
            result = call_tool(name, arguments)
            if result.get("isError"):
                raise RuntimeError(f"MCP tool {name} failed: {result}")
            return result["structuredContent"]

        def require_denied(name, **arguments):
            if call_tool(name, arguments).get("isError") is not True:
                raise RuntimeError(f"The packaged MCP server allowed {name} without permission.")

        try:
            server_info = request("initialize", {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "private-candidate-smoke", "version": "1"},
            })["serverInfo"]
            if server_info["name"] != "prometheia":
                raise RuntimeError("The package launched a different MCP server.")
            send("notifications/initialized")
            tools = {item["name"]: item for item in request("tools/list", {})["tools"]}
            if not tools.get("read_pdf_pages", {}).get("annotations", {}).get("readOnlyHint"):
                raise RuntimeError("The package does not advertise batch PDF retrieval as read-only.")
            if tools.get("collect_evidence", {}).get("annotations", {}).get("readOnlyHint") is not True:
                raise RuntimeError("The package does not advertise cross-paper evidence as read-only.")
            if tools.get("create_note", {}).get("annotations", {}).get("readOnlyHint") is not False:
                raise RuntimeError("The package does not advertise note creation as a write.")
            scope = tool("list_shared_collections")
            if stage == "fresh":
                if scope["enabled"] or scope["collections"] or scope.get("allow_note_creation"):
                    raise RuntimeError("The fresh profile granted MCP access without opt-in.")
                require_denied("search_papers", query="candidate upgrade")
                require_denied("collect_evidence", **request_evidence)
                seed_library(db, for_upgrade=False)
                scope = tool("list_shared_collections")
            collections = [row["id"] for row in scope["collections"]]
            if not scope["enabled"] or collections != ["collection"]:
                raise RuntimeError("The packaged MCP server did not use the saved collection scope.")
            if scope.get("allow_note_creation"):
                raise RuntimeError("Read access unexpectedly granted note creation.")
            found = tool("search_papers", query="candidate upgrade")["papers"]
            if {paper["id"] for paper in found} != {"paper", "second"}:
                raise RuntimeError("The packaged MCP search returned the wrong set of shared papers.")
            topic = tool("related_papers", paper_id="paper", connection="topic")
            if [(edge["to"], edge["shared_topics"]) for edge in topic["edges"]] != [
                ("second", ["candidate upgrade"]),
            ]:
                raise RuntimeError("The packaged MCP topic graph lost the shared title link or crossed its scope.")
            citations = tool("get_citation_records", paper_ids=["paper", "second", "private", "unknown"])["records"]
            if (
                [record["paper_id"] for record in citations] != ["paper", "second", "private", "unknown"]
                or [row["csl_json"]["title"] for row in citations[:2]] != [title for _, title, _ in PAPERS[:2]]
                or not citations[2].get("error") or citations[2]["error"] != citations[3].get("error")
                or "csl_json" in citations[2] or "csl_json" in citations[3]
            ):
                raise RuntimeError("The packaged MCP citation records lost ordering or crossed the shared scope.")
            page = tool("read_pdf_page", attachment_id="attachment", page=1)
            pages = tool("read_pdf_pages", pages=[
                {"attachment_id": attachment, "page": 1}
                for attachment in ("attachment", "private-pdf", "second-pdf", "unknown")
            ])["pages"]
            if len(pages) != 4 or pages[0] != page:
                raise RuntimeError("Batch and single-page reads did not agree.")
            shared = (pages[0], pages[2])
            for index, (entry, (paper_id, _, attachment)) in enumerate(zip(shared, PAPERS[:2], strict=True)):
                if (
                    entry["paper_id"] != paper_id
                    or entry["page"] != 1
                    or entry["text"].strip() != f"Prometheia benchmark fixture {index:04d}"
                    or source_page(entry["source_url"]) != (attachment, 1)
                ):
                    raise RuntimeError(f"The packaged MCP server returned the wrong source for {paper_id}.")
            private, unknown = pages[1], pages[3]
            if not private.get("error") or private["error"] != unknown.get("error") or "text" in private:
                raise RuntimeError("The packaged MCP server disclosed an unshared attachment.")
            later_page = tool("read_pdf_page", attachment_id="second-pdf", page=2)
            if (
                later_page["page"] != 2
                or later_page["text"].strip() != "Prometheia benchmark fixture 0001 page 2"
                or source_page(later_page["source_url"]) != ("second-pdf", 2)
            ):
                raise RuntimeError("The packaged MCP server returned the wrong second page or source link.")

            index_fixture_pdfs(db)
            evidence = tool("collect_evidence", **request_evidence)
            verify_evidence(evidence, shared)
            require_denied("collect_evidence", **{
                **request_evidence, "neighborhood": {"paper_id": "private", "connection": "topic"},
            })
            # Even without a graph filter, terms unique to an unshared PDF return nothing.
            private_evidence = tool("collect_evidence", queries=[{"query": "fixture 0002"}])
            if private_evidence["results"][0]["passages"] or any(
                private_evidence[key] for key in ("bibliography", "sources", "related_groups")
            ):
                raise RuntimeError("Evidence search disclosed an unshared paper.")

            annotations = tool("get_annotations", paper_id="paper")
            notes = [(note["id"], note["text"]) for note in annotations["notes"]]
            highlights = [(highlight["page"], highlight["text"]) for highlight in annotations["highlights"]]
            if notes != [("note", "Edited before upgrade")] or highlights != [(1, "Fixture excerpt")]:
                raise RuntimeError("The packaged MCP server lost the edited note or highlight.")
            require_denied("create_note", paper_id="paper", title="Blocked note", text="No write grant")

            if stage == "fresh":
                with closing(sqlite3.connect(db)) as conn, conn:
                    conn.execute("INSERT INTO agent_note_permission VALUES (1)")
                if not tool("list_shared_collections").get("allow_note_creation"):
                    raise RuntimeError("The running MCP server did not see the new write grant.")
                require_denied("create_note", paper_id="private", title="Unshared note", text="Outside the scope")
                text = "Note created after an explicit grant."
                note = tool("create_note", paper_id="paper", title="Authorized note", text=text)
                if note["paper_id"] != "paper" or tool("read_note", note_id=note["note_id"])["text"] != text:
                    raise RuntimeError("The packaged MCP server did not return the authorized note.")
                expected_notes.add((note["note_id"], "paper"))
                with closing(sqlite3.connect(db)) as conn, conn:
                    conn.execute("UPDATE agent_config SET enabled=0 WHERE singleton=1")
                revoked = tool("list_shared_collections")
                if revoked["enabled"] or revoked["collections"] or revoked.get("allow_note_creation"):
                    raise RuntimeError("The running MCP server retained access after revocation.")
                require_denied("read_pdf_page", attachment_id="attachment", page=1)
                require_denied("collect_evidence", **request_evidence)
                require_denied("create_note", paper_id="paper", title="Revoked write", text="No access")
                with closing(sqlite3.connect(db)) as conn, conn:
                    conn.execute("UPDATE agent_config SET enabled=1 WHERE singleton=1")
                if tool("list_shared_collections").get("allow_note_creation"):
                    raise RuntimeError("Re-enabling agent access restored a revoked write grant.")
                restored_page = tool("read_pdf_page", attachment_id="attachment", page=1)
                if (restored_page["source_url"], restored_page["text"].strip()) != (page["source_url"], page["text"].strip()):
                    raise RuntimeError("Restored read access returned a different source page.")
                if tool("collect_evidence", **request_evidence) != evidence:
                    raise RuntimeError("Restored read access returned different evidence or citations.")
                require_denied("create_note", paper_id="paper", title="Still revoked", text="Read access only")
        finally:
            server.stdin.close()
            try:
                server.wait(timeout=3)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait(timeout=5)

    with closing(sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True)) as conn:
        if set(conn.execute("SELECT id, reference_id FROM notes")) != expected_notes:
            raise RuntimeError("The packaged MCP server changed notes outside the allowed write.")

    print(f"Verified the packaged MCP server on the {stage} library.")
    return page["source_url"], later_page["source_url"]


def open_installed_link(binary, link):
    if sys.platform == "win32":
        os.startfile(link)
        return
    if sys.platform == "darwin":
        import plistlib

        bundle = binary.parents[2]
        with (bundle / "Contents" / "Info.plist").open("rb") as file:
            types = plistlib.load(file).get("CFBundleURLTypes", [])
        if not any("prometheia" in entry.get("CFBundleURLSchemes", []) for entry in types):
            raise RuntimeError("The installed macOS bundle did not declare the Prometheia scheme.")
        command = ["/usr/bin/open", "-a", str(bundle), link]
    else:
        command = ["gio", "launch", "/usr/share/applications/Prometheia.desktop", link]
    subprocess.run(command, check=True, timeout=15)


def verify_source_links(binary, links):
    def wait_for_page(app, log_path, attachment, page):
        deadline = time.monotonic() + 35
        while app.poll() is None and time.monotonic() < deadline:
            lines = log_path.read_bytes().split(b"\n")[:-1]  # Ignore partially written lines.
            reported = [
                json.loads(line[len(SOURCE_LINK_OPENED):])
                for line in lines if line.startswith(SOURCE_LINK_OPENED)
            ]
            if (
                reported and reported[-1] == {"attachment": attachment, "page": page}
                and visible_window(app.pid)
            ):
                return
            time.sleep(0.25)
        print(log_path.read_text(encoding="utf-8", errors="replace"), file=sys.stderr)
        raise RuntimeError(f"The original desktop did not render {attachment}, page {page}. Exit: {app.poll()}.")

    binary = binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as work:
        log_path = Path(work) / "links.log"
        with log_path.open("wb") as logs, subprocess.Popen(
            [str(binary), links[0]], stdout=logs, stderr=subprocess.STDOUT,
            env=dict(os.environ, PROMETHEIA_VERIFY_DESKTOP="1"),
        ) as app:
            try:
                wait_for_page(app, log_path, "attachment", 1)
                print("The cited PDF rendered from a link passed at startup.", flush=True)
                open_installed_link(binary, links[1])
                wait_for_page(app, log_path, "second-pdf", 2)
                print("The installed URI handler rendered the second cited PDF at page 2 in the running app.")
            finally:
                if app.poll() is None:
                    app.terminate()
                    try:
                        app.wait(timeout=8)
                    except subprocess.TimeoutExpired:
                        app.kill()
                        app.wait(timeout=5)


def launch(binary, stage, check_source_links=False):
    db = library_path()
    if db.exists() != (stage == "upgrade"):
        raise RuntimeError(f"Unexpected library state for {stage} at {db}. Use a disposable profile.")
    if stage == "upgrade":
        with closing(sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True)) as conn:
            if {row[0] for row in conn.execute("SELECT id FROM refs")} != {paper for paper, _, _ in PAPERS}:
                raise RuntimeError("The upgrade profile is missing the baseline fixture.")
    with tempfile.TemporaryDirectory() as work:
        log_path = Path(work) / "desktop.log"
        with log_path.open("wb") as logs, subprocess.Popen(
            [str(binary.resolve(strict=True))], stdout=logs, stderr=subprocess.STDOUT,
            env=dict(os.environ, PROMETHEIA_VERIFY_DESKTOP="1"),
        ) as app:
            try:
                deadline = time.monotonic() + 45
                # Historical baseline installers predate the frontend readiness signal.
                rendered = stage == "baseline"
                while app.poll() is None and time.monotonic() < deadline:
                    rendered = rendered or DESKTOP_READY in log_path.read_bytes().splitlines()
                    if rendered and db.is_file() and visible_window(app.pid, check_work_area=stage != "baseline"):
                        try:
                            if verify_library(db, stage):
                                break
                        except sqlite3.OperationalError as error:
                            if "locked" not in str(error):
                                raise
                    time.sleep(0.25)
                else:
                    print(log_path.read_text(encoding="utf-8", errors="replace"), file=sys.stderr)
                    pending = "report a rendered desktop window" if not rendered else f"open the {stage} library"
                    raise RuntimeError(f"Application did not {pending}. Exit status: {app.poll()}.")
            finally:
                if app.poll() is None:
                    app.terminate()
                    try:
                        app.wait(timeout=8)
                    except subprocess.TimeoutExpired:
                        app.kill()
                        app.wait(timeout=5)

    if stage == "baseline":
        seed_library(db, for_upgrade=True)
    else:
        print(f"Verified the rendered desktop window on the {stage} library.")
        links = verify_mcp(binary, db, stage)
        if check_source_links:
            verify_source_links(binary, links)
    print(f"Verified {stage} library at {db}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    package = commands.add_parser("verify-package")
    package.add_argument("directory", type=Path)
    package.add_argument("suffix", choices=("deb", "dmg", "exe"))
    windows = commands.add_parser("verify-windows-x64")
    windows.add_argument("binaries", type=Path, nargs="+")
    start = commands.add_parser("launch")
    start.add_argument("binary", type=Path)
    start.add_argument("stage", choices=("fresh", "baseline", "upgrade"))
    start.add_argument("--check-source-links", action="store_true")
    commands.add_parser("verify-versions")
    connector = commands.add_parser("package-connector")
    connector.add_argument("output", type=Path)
    connector.add_argument("commit")
    connector.add_argument("--web-store", action="store_true", help="Put the manifest at the ZIP root.")
    candidate = commands.add_parser("assemble")
    candidate.add_argument("directory", type=Path)
    candidate.add_argument("output", type=Path)
    candidate.add_argument("commit")
    candidate.add_argument("--distribution", action="store_true")
    args = parser.parse_args()
    if args.command == "verify-package":
        package, _ = verify_package(args.directory, args.suffix)
        print(package)
    elif args.command == "verify-windows-x64":
        for binary in args.binaries:
            verify_windows_x64(binary)
    elif args.command == "launch":
        launch(args.binary, args.stage, args.check_source_links)
    elif args.command == "package-connector":
        args.output.mkdir(parents=True, exist_ok=True)
        connector = package_connector(ROOT, args.output, args.commit, web_store=args.web_store)
        path = (args.output / connector["filename"]).resolve()
        write_checksum(path, connector["sha256"])
        print(path)
    elif args.command == "verify-versions":
        print(verify_versions(ROOT))
    else:
        if args.distribution:
            require_commit(args.commit)
            version = json.loads(subprocess.check_output(
                ["git", "show", f"{args.commit}:package.json"], cwd=ROOT,
            ))["version"]
        else:
            version = verify_versions(ROOT)
        assemble_candidate(args.directory, args.output, args.commit, version, distribution=args.distribution)


if __name__ == "__main__":
    main()
