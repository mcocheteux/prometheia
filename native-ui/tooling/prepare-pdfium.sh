#!/bin/sh
# Install the pinned Linux x64 PDFium runtime alongside a preview executable.
set -eu
destination=${1:?Usage: prepare-pdfium.sh BINARY_DIRECTORY}
case "$(uname -s):$(uname -m)" in
  Linux:x86_64) ;;
  *) echo "This preview runtime is pinned for Linux x64." >&2; exit 1 ;;
esac
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT HUP INT TERM
url='https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/7881/pdfium-linux-x64.tgz'
digest='1470e21b8b4a3b4ad7f85684e2da11d94f3b69a86d81dee11b9b6709d927ac1d'
curl --fail --silent --show-error --location "$url" --output "$stage/pdfium.tgz"
printf '%s  %s\n' "$digest" "$stage/pdfium.tgz" | sha256sum --check
tar -xzf "$stage/pdfium.tgz" -C "$stage"
mkdir -p "$destination/pdfium-notices"
install -m 755 "$stage/lib/libpdfium.so" "$destination/libpdfium.so"
install -m 644 "$stage/LICENSE" "$stage/VERSION" "$destination/pdfium-notices/"
cp -a "$stage/licenses/." "$destination/pdfium-notices/"
