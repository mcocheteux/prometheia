#!/bin/sh
# Install the pinned PDFium runtime alongside a native preview executable.
set -eu
destination=${1:?Usage: prepare-pdfium.sh BINARY_DIRECTORY}
case "$(uname -s):$(uname -m)" in
  Linux:x86_64)
    archive=pdfium-linux-x64.tgz
    library=libpdfium.so
    digest=1470e21b8b4a3b4ad7f85684e2da11d94f3b69a86d81dee11b9b6709d927ac1d
    ;;
  Darwin:arm64)
    archive=pdfium-mac-arm64.tgz
    library=libpdfium.dylib
    digest=52e94ca5aa8847934330daf3f8150c190682c5ca93831468794f8b90d4392e40
    ;;
  Darwin:x86_64)
    archive=pdfium-mac-x64.tgz
    library=libpdfium.dylib
    digest=6dedf83990e0e3d6b7c93c9e7589c5a126b0ae14b7464d76120cff7a26afb18b
    ;;
  *) echo "No pinned PDFium runtime for this platform." >&2; exit 1 ;;
esac
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT HUP INT TERM
url="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/7881/$archive"
curl --fail --silent --show-error --location "$url" --output "$stage/pdfium.tgz"
if command -v sha256sum >/dev/null 2>&1; then
  printf '%s  %s\n' "$digest" "$stage/pdfium.tgz" | sha256sum --check
else
  printf '%s  %s\n' "$digest" "$stage/pdfium.tgz" | shasum -a 256 --check
fi
tar -xzf "$stage/pdfium.tgz" -C "$stage"
mkdir -p "$destination/pdfium-notices"
install -m 755 "$stage/lib/$library" "$destination/$library"
install -m 644 "$stage/LICENSE" "$stage/VERSION" "$destination/pdfium-notices/"
cp -a "$stage/licenses/." "$destination/pdfium-notices/"
