import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
MAC_TOOLS = r"""
import json
import os
from pathlib import Path
import shutil
import sys

tool = Path(sys.argv[0]).name
args = sys.argv[1:]
if tool == "uname":
    print("Darwin" if args == ["-s"] else os.environ["TEST_ARCH"])
elif tool == "node":
    if args[0].endswith("tauri.js"):
        assert not os.environ.get("APPLE_ID")
        path = Path("src-tauri/target/release/bundle/macos/Prometheia.app/Contents/MacOS")
        path.mkdir(parents=True, exist_ok=True)
        for binary in ("prometheia", "prometheia-rclone"):
            executable = path / binary
            executable.write_text("#!/bin/sh\n" + ('test "$1" = version\n' if binary.endswith("rclone") else "exit 0\n"))
            executable.chmod(0o755)
    elif args[0] != "tooling/prepare-rclone.mjs":
        node = os.environ["TEST_NODE"]
        os.execv(node, [node, *args])
elif tool == "ditto":
    shutil.copytree(*args)
elif tool == "hdiutil":
    image = Path(args[-1])
    if args[0] == "create":
        image.write_bytes(b"fixture")
    elif args[0] == "attach":
        image, mount = Path(args[1]), Path(args[3])
        assert image.stat().st_size
        assert args[2] == "-mountpoint" and args[4:] == ["-nobrowse", "-readonly"]
        shutil.copytree(image.parent / "volume/Prometheia.app", mount / "Prometheia.app")
    elif args[0] == "detach":
        shutil.rmtree(image / "Prometheia.app")
    else:
        assert args[0] == "verify"
        assert image.stat().st_size
elif tool == "codesign" and args[0] == "--sign":
    with Path(args[-1]).open("ab") as image:
        image.write(b" signature")
elif tool == "xcrun":
    if args[:2] == ["notarytool", "submit"]:
        assert Path(args[2]).read_bytes().endswith(b" signature")
        print(json.dumps({"id": "bbbbbbbb-1111-2222-3333-444444444444", "status": os.environ["TEST_NOTARY"]}))
    elif args[:2] == ["stapler", "staple"]:
        assert os.environ["TEST_NOTARY"] == "Accepted"
        with Path(args[-1]).open("ab") as image:
            image.write(b" ticket")
    elif args[:2] == ["stapler", "validate"]:
        assert Path(args[-1]).read_bytes().endswith(b" ticket")
elif tool == "lipo":
    assert args[-2:] == ["-verify_arch", os.environ["TEST_ARCH"]]
    if "mount" in Path(args[0]).parts:
        assert not os.environ.get("TEST_BAD_ARCH")
"""


@unittest.skipUnless(os.name == "posix" and shutil.which("node") and shutil.which("shasum"),
                     "The packaging command needs a POSIX shell, Node, and shasum")
class MacPackagingTest(unittest.TestCase):
    def setUp(self):
        project = Path(self.enterContext(tempfile.TemporaryDirectory()))
        tooling = project / "tooling"
        tooling.mkdir()
        shutil.copyfile(ROOT / "tooling/package-macos.sh", tooling / "package-macos.sh")
        (project / "package.json").write_text('{"version":"1.0.0"}')
        (project / ".gitignore").write_text("target/\n/tooling/mac-tool\n" + "".join(
            f"/tooling/{name}\n" for name in ("uname", "node", "ditto", "hdiutil", "codesign", "xcrun", "lipo")
        ))
        stub = tooling / "mac-tool"
        stub.write_text(f"#!{sys.executable}\n{MAC_TOOLS}")
        stub.chmod(0o755)
        for name in ("uname", "node", "ditto", "hdiutil", "codesign", "xcrun", "lipo"):
            (tooling / name).symlink_to(stub.name)
        def git(*args):
            return subprocess.check_output(["git", *args], cwd=project, text=True).strip()

        git("init", "--quiet")
        git("add", ".gitignore", "package.json", "tooling/package-macos.sh")
        git("-c", "user.name=Candidate fixture", "-c", "user.email=fixture@example.invalid",
            "commit", "--quiet", "--no-gpg-sign", "-m", "Fixture package source")
        self.commit = git("rev-parse", "HEAD")
        node = subprocess.check_output(["node", "-p", "process.execPath"], text=True).strip()
        self.env = dict(os.environ, PATH=f"{tooling}:{os.environ['PATH']}", TEST_NODE=node,
                        TEST_ARCH="arm64", TEST_NOTARY="Invalid", APPLE_SIGNING_IDENTITY="")
        self.git = git
        self.project = project
        self.bundle = project / "src-tauri/target/release/bundle"

    def package(self, *args):
        return subprocess.run(["sh", "tooling/package-macos.sh", *args], cwd=self.project,
                              env=self.env, capture_output=True, text=True)

    def test_candidate_stages_only_verified_native_images(self):
        candidates = self.bundle / "dmg-candidate"
        self.env["TEST_BAD_ARCH"] = "1"
        self.assertNotEqual(self.package("--candidate").returncode, 0)
        self.assertFalse(candidates.exists())
        self.assertEqual(list(self.bundle.glob("prometheia-image.*")), [])
        del self.env["TEST_BAD_ARCH"]
        for host, arch in (("arm64", "aarch64"), ("x86_64", "x64")):
            with self.subTest(arch=arch):
                self.env["TEST_ARCH"] = host
                result = self.package("--candidate")
                self.assertEqual(result.returncode, 0, result.stderr)
                stage = candidates / arch / "1.0.0"
                image = stage / f"Prometheia_1.0.0_{arch}.dmg"
                checksum = hashlib.sha256(image.read_bytes()).hexdigest()
                self.assertEqual(image.with_suffix(".dmg.sha256").read_text().split(),
                                 [checksum, image.name])
                self.assertEqual((stage / "source-commit.txt").read_text().strip(), self.commit)
                self.assertFalse((stage / "verification.json").exists())
                self.assertIn("already exists", self.package("--candidate").stderr)

    def test_distribution_stages_only_accepted_and_stapled_images(self):
        distribution = self.bundle / "dmg-distribution"
        engineering = self.package()
        self.assertEqual(engineering.returncode, 0, engineering.stderr)
        self.assertTrue((self.bundle / "dmg/Prometheia_1.0.0_aarch64.dmg").exists())
        self.assertEqual(self.package("--distribution").returncode, 2)
        self.env.update(APPLE_SIGNING_IDENTITY="Developer ID Application: Example (TEST)",
                        PROMETHEIA_NOTARY_PROFILE="fixture", APPLE_ID="unused-in-distribution-mode")
        (self.project / "package.json").write_text('{"version":"1.0.1"}')
        self.assertIn("clean source commit", self.package("--distribution").stderr)
        self.assertIn("clean source commit", self.package("--candidate").stderr)
        self.git("restore", "package.json")
        overlay = self.project / "src-tauri/tauri.macos.conf.json"
        overlay.write_text('{"bundle":{"macOS":{"minimumSystemVersion":"14.0"}}}')
        self.assertIn("clean source commit", self.package("--distribution").stderr)
        overlay.unlink()
        rejected = self.package("--distribution")
        self.assertEqual(rejected.returncode, 1, rejected.stderr)
        self.assertIn("Apple notarization: Invalid", rejected.stdout)
        self.assertFalse(distribution.exists())
        for host, arch in (("arm64", "aarch64"), ("x86_64", "x64")):
            self.env.update(TEST_ARCH=host, TEST_NOTARY="Accepted")
            accepted = self.package("--distribution")
            self.assertEqual(accepted.returncode, 0, accepted.stderr)
            stage = distribution / arch / "1.0.0"
            image = stage / f"Prometheia_1.0.0_{arch}.dmg"
            payload = image.read_bytes()
            self.assertTrue(payload.endswith(b" signature ticket"))
            checksum = hashlib.sha256(payload).hexdigest()
            self.assertEqual(image.with_suffix(".dmg.sha256").read_text().split(),
                             [checksum, image.name])
            self.assertEqual((stage / "source-commit.txt").read_text().strip(), self.commit)
            self.assertEqual(json.loads((stage / "verification.json").read_text()), {
                "platform": "macos-arm64" if arch == "aarch64" else "macos-x64",
                "kind": "apple-notarized", "source_commit": self.commit, "sha256": checksum,
                "notary_submission_id": "bbbbbbbb-1111-2222-3333-444444444444",
            })
            self.assertIn("already exists", self.package("--distribution").stderr)
