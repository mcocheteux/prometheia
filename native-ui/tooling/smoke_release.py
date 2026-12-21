#!/usr/bin/env python3
"""Verify the installed native release CLI, stdio MCP and desktop activation."""
import argparse
import json
from pathlib import Path
from queue import Queue
import subprocess
import tempfile
from threading import Thread
import time


def request(server, responses, method, params, identifier):
    server.stdin.write(json.dumps({"jsonrpc": "2.0", "id": identifier,
                                   "method": method, "params": params}) + "\n")
    server.stdin.flush()
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        reply = json.loads(responses.get(timeout=max(0.1, deadline - time.monotonic())))
        if reply.get("id") == identifier:
            if "error" in reply:
                raise RuntimeError(reply["error"])
            return reply["result"]
    raise RuntimeError(f"No response to {method}")


def verify_mcp(binary, library):
    with subprocess.Popen([str(binary), "mcp", "--library", str(library)], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True, encoding="utf-8") as server:
        responses = Queue()
        def read_responses():
            for line in server.stdout:
                responses.put(line)

        Thread(target=read_responses, daemon=True).start()
        try:
            request(server, responses, "initialize", {
                "protocolVersion": "2024-11-05", "capabilities": {},
                "clientInfo": {"name": "release-smoke", "version": "1"},
            }, 1)
            server.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
            server.stdin.flush()
            tools = request(server, responses, "tools/list", {}, 2)["tools"]
            assert tools, "MCP returned no tools"
        finally:
            server.terminate()
            server.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    suffix = binary.suffix if binary.suffix.lower() == ".exe" else ""
    if not (binary.parent / f"prometheia-rclone{suffix}").is_file():
        raise RuntimeError("Bundled rclone is missing.")
    pdfium = "pdfium.dll" if suffix else "libpdfium.so"
    if not (binary.parent / pdfium).is_file():
        raise RuntimeError("Bundled PDFium is missing.")
    assert "Prometheia 0.7.0-rc.1" in subprocess.check_output(
        [str(binary), "--version"], text=True, timeout=15)
    with tempfile.TemporaryDirectory() as work:
        library = Path(work) / "library"
        app = subprocess.Popen([str(binary), "--library", str(library)])
        try:
            deadline = time.monotonic() + 30
            while not (library / "library.sqlite").exists():
                if app.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("Native desktop did not initialize the library.")
                time.sleep(0.2)
            time.sleep(3)
            assert app.poll() is None, "Desktop exited after library initialization"
            forwarded = subprocess.run(
                [str(binary), "--library", str(library),
                 "prometheia://capture?title=Release%20smoke%20paper"],
                timeout=15, check=True,
            )
            assert forwarded.returncode == 0 and app.poll() is None
            verify_mcp(binary, library)
        finally:
            app.terminate()
            app.wait(timeout=15)
    print("Native release CLI, connector forwarding and MCP verified.")


if __name__ == "__main__":
    main()
