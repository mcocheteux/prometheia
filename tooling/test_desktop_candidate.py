import hashlib
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import unittest
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1]
TOOLS = runpy.run_path(str(ROOT / "tooling/smoke-desktop-candidate.py"))
VERSION = "1.2.3"
EXPECTED = {
    "linux-amd64": "Prometheia_1.2.3_amd64.deb",
    "macos-arm64": "Prometheia_1.2.3_aarch64.dmg",
    "macos-x64": "Prometheia_1.2.3_x64.dmg",
    "windows-x64": "Prometheia_1.2.3_x64-setup.exe",
}


class CandidateTest(unittest.TestCase):
    def setUp(self):
        directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.installers = directory / "installers"
        self.output = directory / "candidate"
        self.source = directory / "source"
        shutil.copytree(ROOT / "extension", self.source / "extension")
        shutil.copyfile(ROOT / "LICENSE", self.source / "LICENSE")
        self.git("init", "--quiet")
        self.commit = self.commit_connector()
        for platform, name in EXPECTED.items():
            folder = self.installers / f"prometheia-{platform}"
            folder.mkdir(parents=True)
            (folder / "source-commit.txt").write_text(self.commit + "\n")
            package = folder / name
            package.write_bytes(platform.encode())
            checksum = hashlib.sha256(package.read_bytes()).hexdigest()
            (folder / f"{name}.sha256").write_text(f"{checksum}  {name}\n")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.source, text=True).strip()

    def commit_connector(self):
        self.git("add", "--all")
        self.git("-c", "user.name=Candidate fixture", "-c", "user.email=fixture@example.invalid",
                 "commit", "--quiet", "--no-gpg-sign", "-m", "Fixture connector snapshot")
        return self.git("rev-parse", "HEAD")

    def assemble(self, version=VERSION, *, distribution=False):
        TOOLS["assemble_candidate"](self.installers, self.output, self.commit, version,
                                    root=self.source, distribution=distribution)

    def record_native_verification(self):
        records = {}
        for platform, name in EXPECTED.items():
            if platform == "linux-amd64":
                continue
            directory = self.installers / f"prometheia-{platform}"
            checksum = hashlib.sha256((directory / name).read_bytes()).hexdigest()
            record = {"platform": platform, "source_commit": self.commit, "sha256": checksum}
            if platform.startswith("macos-"):
                record.update(kind="apple-notarized", notary_submission_id="bbbbbbbb-1111-2222-3333-444444444444")
            else:
                record.update(kind="windows-authenticode", signer_thumbprint="AB" * 20, timestamped=True)
            path = directory / "verification.json"
            path.write_text(json.dumps(record))
            records[platform] = path
        return records

    def test_builds_manifest_and_checksums(self):
        self.assemble()
        manifest = json.loads((self.output / "candidate.json").read_text())
        self.assertEqual(manifest["version"], VERSION)
        self.assertEqual(manifest["source_commit"], self.commit)
        self.assertEqual({row["platform"]: row["filename"] for row in manifest["artifacts"]}, EXPECTED)
        checksums = []
        for row in [*manifest["artifacts"], manifest["connector"]]:
            package = self.output / row["filename"]
            checksum = hashlib.sha256(package.read_bytes()).hexdigest()
            self.assertEqual(row["sha256"], checksum)
            line = f"{checksum}  {package.name}\n"
            self.assertEqual((self.output / f"{package.name}.sha256").read_text(), line)
            checksums.append(line)
        self.assertEqual((self.output / "SHA256SUMS").read_text(), "".join(checksums))

    def test_connector_uses_candidate_commit_and_excludes_development_files(self):
        connector = self.source / "extension"
        original_popup = (connector / "popup.mjs").read_bytes()
        (connector / "popup.mjs").write_text("// Changed after candidate build")
        self.commit_connector()
        (connector / "notes.txt").write_text("Local notes")
        self.assemble()
        metadata = json.loads((self.output / "candidate.json").read_text())["connector"]
        with ZipFile(self.output / metadata["filename"]) as archive:
            manifest = json.loads(archive.read("extension/manifest.json"))
            self.assertEqual(archive.read("extension/popup.mjs"), original_popup)
            self.assertEqual(metadata["filename"], f"Save-to-Prometheia-{manifest['version']}.zip")
            self.assertEqual(metadata["version"], manifest["version"])
            self.assertIn("LICENSE", archive.namelist())
            self.assertNotIn("extension/capture.test.mjs", archive.namelist())
            self.assertNotIn("extension/notes.txt", archive.namelist())

        other = self.output.parent / "repeat"
        other.mkdir()
        repeat = TOOLS["package_connector"](self.source, other, self.commit)
        self.assertEqual(repeat, metadata)

        store = TOOLS["package_connector"](self.source, other, self.commit, web_store=True)
        self.assertEqual(store["filename"], f"Save-to-Prometheia-{manifest['version']}-web-store.zip")
        with (
            ZipFile(other / store["filename"]) as store_archive,
            ZipFile(self.output / metadata["filename"]) as private_archive,
        ):
            expected = {
                entry.filename.removeprefix("extension/"): private_archive.read(entry)
                for entry in private_archive.infolist() if not entry.is_dir()
            }
            self.assertEqual(store_archive.namelist(), sorted(expected))
            for name, content in expected.items():
                self.assertEqual(store_archive.read(name), content)
        self.assertEqual(TOOLS["package_connector"](self.source, self.output, self.commit, web_store=True), store)

    def test_missing_connector_file_leaves_candidate_unassembled(self):
        (self.source / "extension" / "popup.html").unlink()
        self.commit = self.commit_connector()
        for artifact in self.installers.glob("*/source-commit.txt"):
            artifact.write_text(self.commit + "\n")
        with self.assertRaises(subprocess.CalledProcessError):
            self.assemble()
        self.assertFalse(self.output.exists())

    def test_rejects_mixed_commits(self):
        commit_file = self.installers / "prometheia-windows-x64/source-commit.txt"
        commit_file.write_text("b" * 40)
        with self.assertRaisesRegex(RuntimeError, "different commit"):
            self.assemble()
        self.assertFalse(self.output.exists())

    def test_distribution_contains_checksum_bound_native_verification(self):
        self.record_native_verification()
        self.assemble(distribution=True)
        manifest = json.loads((self.output / "distribution.json").read_text())
        self.assertFalse((self.output / "candidate.json").exists())
        self.assertEqual(manifest["source_commit"], self.commit)
        artifacts = {row["platform"]: row for row in manifest["artifacts"]}
        self.assertEqual(artifacts["linux-amd64"]["verification"], {"kind": "sha256"})
        self.assertEqual(artifacts["macos-arm64"]["verification"]["kind"], "apple-notarized")
        self.assertEqual(artifacts["macos-x64"]["verification"]["kind"], "apple-notarized")
        self.assertEqual(artifacts["windows-x64"]["verification"]["kind"], "windows-authenticode")
        for row in [*artifacts.values(), manifest["connector"]]:
            self.assertEqual(hashlib.sha256((self.output / row["filename"]).read_bytes()).hexdigest(), row["sha256"])

    def test_distribution_rejects_engineering_installers(self):
        with self.assertRaisesRegex(RuntimeError, "missing the native distribution verification"):
            self.assemble(distribution=True)
        self.assertFalse(self.output.exists())

    def test_distribution_rejects_a_signature_record_for_replaced_bytes(self):
        self.record_native_verification()
        directory = self.installers / "prometheia-macos-arm64"
        image = directory / EXPECTED["macos-arm64"]
        image.write_bytes(b"replacement disk image")
        checksum = hashlib.sha256(image.read_bytes()).hexdigest()
        image.with_suffix(".dmg.sha256").write_text(f"{checksum}  {image.name}\n")
        with self.assertRaisesRegex(RuntimeError, "verification record does not match"):
            self.assemble(distribution=True)
        self.assertFalse(self.output.exists())

    def test_distribution_rejects_a_missing_windows_timestamp(self):
        path = self.record_native_verification()["windows-x64"]
        record = json.loads(path.read_text())
        path.write_text(json.dumps(record | {"timestamped": False}))
        with self.assertRaisesRegex(RuntimeError, "did not record a timestamped"):
            self.assemble(distribution=True)
        self.assertFalse(self.output.exists())

    def test_rejects_tampered_package(self):
        package = self.installers / "prometheia-linux-amd64" / EXPECTED["linux-amd64"]
        package.write_bytes(b"damaged")
        with self.assertRaisesRegex(RuntimeError, "Checksum mismatch"):
            self.assemble()
        self.assertFalse(self.output.exists())

    def test_rejects_wrong_release_version(self):
        with self.assertRaisesRegex(RuntimeError, "Unexpected installer"):
            self.assemble(version="1.2.4")
        self.assertFalse(self.output.exists())

    def test_windows_binary_check_rejects_an_x86_pe(self):
        executable = self.installers / "installed.exe"
        header = b"MZ" + bytes(58) + (64).to_bytes(4, "little")
        executable.write_bytes(header + b"PE\0\0\x64\x86")
        TOOLS["verify_windows_x64"](executable)
        executable.write_bytes(header + b"PE\0\0\x4c\x01")
        with self.assertRaisesRegex(RuntimeError, "not a Windows x64 executable"):
            TOOLS["verify_windows_x64"](executable)

    def test_rejects_version_drift(self):
        with tempfile.TemporaryDirectory() as temp:
            fixture = Path(temp)
            for name in ("package.json", "package-lock.json", "src-tauri/tauri.conf.json",
                         "src-tauri/Cargo.toml", "src-tauri/Cargo.lock", "library/Cargo.toml", "library/Cargo.lock"):
                destination = fixture / name
                destination.parent.mkdir(exist_ok=True)
                shutil.copyfile(ROOT / name, destination)
            tauri = fixture / "src-tauri/tauri.conf.json"
            config = json.loads(tauri.read_text())
            config["version"] += "-mismatch"
            tauri.write_text(json.dumps(config))
            with self.assertRaisesRegex(RuntimeError, "src-tauri/tauri.conf.json"):
                TOOLS["verify_versions"](fixture)


if __name__ == "__main__":
    unittest.main()
