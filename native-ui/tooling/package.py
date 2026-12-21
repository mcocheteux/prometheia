#!/usr/bin/env python3
"""Stage a native Prometheia release from a clean, matching source commit."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
NATIVE = ROOT / "native-ui"
CLOUD = ROOT / "src-tauri/target/cloud-tools"
PDFIUM_RELEASE = "chromium/7881"
WINDOWS_PDFIUM_SHA = "73cc0de638ac2095e7445bf56a38200a5b7c7ca0e9f4ba144598f2457377ac08"
RCLONE_SHA = {
    "x86_64-unknown-linux-gnu": "020570e6bba0b1aa6277cab1872ed106c083f88bc248bcfd5f6198b9e4e46f52",
    "x86_64-pc-windows-msvc": "c0a188cb877427a4729f4e386e01dd3a1c6fb7b0ac3142d338e550b87ff3d714",
}


def run(*arguments, **kwargs):
    return subprocess.run(arguments, cwd=ROOT, check=True, **kwargs)


def output(*arguments):
    return run(*arguments, stdout=subprocess.PIPE, encoding="utf-8").stdout.strip()


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify(path, expected):
    if sha256(path) != expected:
        raise RuntimeError(f"Checksum mismatch: {path.name}")


def install(source, destination, executable=False):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(0o755 if executable else 0o644)


def rust_notices(destination, target):
    """Include license declarations and upstream text shipped by resolved crates."""
    metadata = json.loads(output(
        "cargo", "metadata", "--locked", "--format-version", "1",
        "--manifest-path", str(NATIVE / "Cargo.toml"), "--filter-platform", target,
    ))
    lines = []
    for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if not package.get("source"):
            continue
        name = f'{package["name"]}-{package["version"]}'
        root = Path(package["manifest_path"]).parent
        lines.append(f'{name}\t{package.get("license") or "See license file"}\t{package.get("repository") or package.get("source")}')
        files = {
            path for path in root.iterdir()
            if path.is_file() and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))
        }
        if package.get("license_file"):
            path = root / package["license_file"]
            if path.is_file():
                files.add(path)
        for path in sorted(files):
            install(path, destination / "rust" / name / path.name)
    (destination / "rust-dependencies.tsv").write_text(
        "Package\tLicense declaration\tUpstream\n" + "\n".join(lines) + "\n",
        encoding="utf-8",
    )


def stage_pdfium(app, windows):
    if windows:
        with tempfile.TemporaryDirectory() as work:
            scratch = Path(work)
            archive = scratch / "pdfium.tgz"
            run("curl.exe", "--fail", "--silent", "--show-error", "--location", "--retry", "3",
                f"https://github.com/bblanchon/pdfium-binaries/releases/download/{PDFIUM_RELEASE}/pdfium-win-x64.tgz",
                "--output", str(archive))
            verify(archive, WINDOWS_PDFIUM_SHA)
            with tarfile.open(archive, "r:gz") as tar:
                tar.extractall(scratch, filter="data")
            install(scratch / "bin/pdfium.dll", app / "pdfium.dll", True)
            notices = app / "licenses/pdfium"
            notices.mkdir(parents=True)
            for name in ("LICENSE", "VERSION"):
                install(scratch / name, notices / name)
            shutil.copytree(scratch / "licenses", notices / "upstream")
    else:
        run("sh", str(NATIVE / "tooling/prepare-pdfium.sh"), str(app))
        shutil.move(app / "pdfium-notices", app / "licenses/pdfium")


def stage_payload(app, binary, target, commit, version):
    windows = target.endswith("windows-msvc")
    suffix = ".exe" if windows else ""
    app.mkdir(parents=True)
    install(binary, app / f"prometheia{suffix}", True)
    helper = CLOUD / f"prometheia-rclone-{target}{suffix}"
    verify(helper, RCLONE_SHA[target])
    install(helper, app / f"prometheia-rclone{suffix}", True)
    notices = app / "licenses"
    notices.mkdir()
    for name in ("LICENSE", "COPYRIGHT", "THIRD_PARTY.md"):
        install(ROOT / name, notices / name)
    for name in ("LICENSE-GPUI-INPUT-APACHE", "logic-licenses.txt",
                 "OFL-DM-Sans.txt", "OFL-DM-Serif-Text.txt"):
        install(NATIVE / "assets" / name, notices / name)
    install(CLOUD / "rclone-README.txt", notices / "rclone-LICENSE.txt")
    stage_pdfium(app, windows)
    rust_notices(notices, target)
    (app / "source-commit.txt").write_text(commit + "\n", encoding="ascii")
    (app / "version.txt").write_text(version + "\n", encoding="ascii")


def deb_package(root, output_path, version, epoch):
    app = root / "usr/lib/prometheia"
    (root / "usr/bin").mkdir(parents=True)
    (root / "usr/bin/prometheia").symlink_to("../lib/prometheia/prometheia")
    (root / "usr/bin/prometheia-rclone").symlink_to("../lib/prometheia/prometheia-rclone")
    applications = root / "usr/share/applications"
    applications.mkdir(parents=True)
    install(NATIVE / "tooling/prometheia.desktop", applications / "prometheia.desktop")
    for size, name in [(32, "32x32.png"), (48, "48x48.png"), (256, "icon.png")]:
        install(ROOT / "src-tauri/icons" / name,
                root / f"usr/share/icons/hicolor/{size}x{size}/apps/prometheia.png")
    install(ROOT / "COPYRIGHT", root / "usr/share/doc/prometheia/copyright")
    (root / "DEBIAN").mkdir()
    deb_version = version.replace("-rc.", "~rc.")
    installed_size = sum(path.stat().st_size for path in root.rglob("*")
                         if path.is_file() and not path.is_symlink()) // 1024
    (root / "DEBIAN/control").write_text(
        f"Package: prometheia\nVersion: {deb_version}\nArchitecture: amd64\n"
        "Maintainer: Mattiko <contact@mattiko.com>\nSection: education\nPriority: optional\n"
        f"Installed-Size: {installed_size}\n"
        "Depends: libc6 (>= 2.35), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, "
        "libx11-6, libfontconfig1, libvulkan1, libegl1, libgl1, libglx0, xdg-utils, desktop-file-utils, hicolor-icon-theme, poppler-utils\n"
        "Recommends: mesa-vulkan-drivers, tesseract-ocr\n"
        "Description: Local research and reference manager\n"
        " Prometheia native GPUI release candidate. Import papers, read PDFs, and connect AI agents via MCP.\n",
        encoding="utf-8",
    )
    for path in [root, *root.rglob("*")]:
        os.utime(path, (epoch, epoch), follow_symlinks=False)
        if path.is_dir() and not path.is_symlink():
            path.chmod(0o755)
    run("dpkg-deb", "--root-owner-group", "-Zgzip", "--build", str(root), str(output_path),
        env={**os.environ, "SOURCE_DATE_EPOCH": str(epoch)})


def windows_package(app, output_path, version):
    nsis = shutil.which("makensis") or str(
        Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / "NSIS/makensis.exe"
    )
    numeric, _, prerelease = version.partition("-rc.")
    product_version = f"{numeric}.{prerelease or 0}"
    run(nsis, "/V2", "/WX", f"/DINPUT_DIR={app}", f"/DOUTPUT_FILE={output_path}",
        f"/DVERSION={version}", f"/DPRODUCT_VERSION={product_version}",
        str(NATIVE / "tooling/prometheia.nsi"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=RCLONE_SHA, required=True)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    target = args.target
    windows = target.endswith("windows-msvc")
    if windows != (os.name == "nt"):
        parser.error("Build the installer on its target operating system.")
    if output("git", "status", "--porcelain", "--untracked-files=normal"):
        raise RuntimeError("Package a clean source commit.")
    commit = output("git", "rev-parse", "HEAD")
    epoch = int(output("git", "show", "-s", "--format=%ct", "HEAD"))
    version = tomllib.loads((NATIVE / "Cargo.toml").read_text())["package"]["version"]
    binary = args.binary.resolve(strict=True)
    destination = args.output.resolve()
    destination.mkdir(parents=True, exist_ok=True)
    package_name = f"Prometheia-{version}-{'Windows-x64-setup.exe' if windows else 'Linux-x64.deb'}"
    source_name = f"Prometheia-{version}-Source.tar.gz"
    if (destination / package_name).exists() or (destination / source_name).exists():
        raise RuntimeError("Release artifacts already exist in the output directory.")
    run("node", str(ROOT / "tooling/prepare-rclone.mjs"))
    with tempfile.TemporaryDirectory(dir=destination) as work:
        scratch = Path(work)
        root = scratch / "root"
        app = root if windows else root / "usr/lib/prometheia"
        stage_payload(app, binary, target, commit, version)
        package = scratch / package_name
        if windows:
            windows_package(app, package, version)
        else:
            deb_package(root, package, version, epoch)
        source = scratch / source_name
        run("git", "archive", "--format=tar.gz", f"--prefix=prometheia-{version}/",
            f"--output={source}", commit)
        # Preserve the resolved license notices alongside the source and installer.
        shutil.make_archive(str(scratch / f"Prometheia-{version}-{'Windows' if windows else 'Linux'}-Notices"),
                            "zip", str(app / "licenses"))
        artifacts = [package, source, *scratch.glob("*-Notices.zip")]
        (scratch / "source-commit.txt").write_text(commit + "\n", encoding="ascii")
        artifacts.append(scratch / "source-commit.txt")
        for path in artifacts:
            target_path = destination / path.name
            shutil.move(path, target_path)
        (destination / "SHA256SUMS").write_text(
            "".join(f"{sha256(destination / path.name)}  {path.name}\n" for path in artifacts),
            encoding="ascii",
        )
    print(destination / package_name)


if __name__ == "__main__":
    main()
