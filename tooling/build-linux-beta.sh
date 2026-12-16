#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

case "${1:-}" in
  ""|--verify) ;;
  *) printf '%s\n' 'Usage: tooling/build-linux-beta.sh [--verify]' >&2; exit 2 ;;
esac
test "$#" -le 1

SOURCE_DATE_EPOCH=$(git show -s --format=%ct HEAD)
export SOURCE_DATE_EPOCH
source_commit=
if git diff --quiet HEAD -- 2>/dev/null; then
  source_commit=$(git rev-parse HEAD)
fi

case "$(uname -m)" in
  x86_64) platform=linux/amd64; architecture=amd64 ;;
  aarch64) platform=linux/arm64; architecture=arm64 ;;
  *) printf '%s\n' 'The Debian build supports x86-64 and ARM64.' >&2; exit 1 ;;
esac
image="prometheia-linux-beta:$architecture"
docker build --platform "$platform" --tag "$image" --file tooling/linux-beta.Dockerfile tooling

cache="${XDG_CACHE_HOME:-$HOME/.cache}/prometheia-linux-beta/$architecture"
mkdir -p "$cache/cargo" "$cache/npm"
source_record=src-tauri/target/release/bundle/deb/source-commit.txt
rm -f "$source_record"
docker run --rm --platform "$platform" --user "$(id -u):$(id -g)" \
  --mount "type=bind,src=$PWD,dst=/workspace" \
  --mount "type=bind,src=$cache,dst=/cache" \
  --env HOME=/cache --env CARGO_HOME=/cache/cargo --env npm_config_cache=/cache/npm \
  --env SOURCE_DATE_EPOCH \
  --env PROMETHEIA_GOOGLE_CLIENT_ID --env PROMETHEIA_GOOGLE_CLIENT_SECRET \
  "$image" sh -euc '
    npm ci --no-audit --no-fund
    if [ "$1" = --verify ]; then npm run verify:candidate; fi
    npm run package:linux
    version=$(node -p "require(\"./package.json\").version")
    cd src-tauri/target/release/bundle/deb
    package="Prometheia_${version}_$(dpkg --print-architecture).deb"
    # Tauri bundles the same payload with wall-clock timestamps and the build user in the ar headers.
    staging=$(mktemp -d ./.deb-stage.XXXXXX)
    cleanup() { rm -rf -- "$staging"; }
    trap cleanup EXIT
    dpkg-deb --raw-extract "$package" "$staging/root"
    for size in 32 48 256; do
      test -s "$staging/root/usr/share/icons/hicolor/${size}x${size}/apps/prometheia.png" || {
        printf "%s\n" "Missing Prometheia launcher icon at ${size}x${size}." >&2
        exit 1
      }
    done
    find "$staging/root" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
    dpkg-deb --root-owner-group -Zgzip --build "$staging/root" "$staging/$package"
    mv "$staging/$package" "$package"
    test "$(dpkg-deb --field "$package" Version)" = "$version"
    dpkg-deb --contents "$package" | awk "\$NF ~ /(^|\/)usr\/bin\/prometheia$/ { app=1 } \$NF ~ /(^|\/)usr\/bin\/prometheia-rclone$/ { helper=1 } END { exit !(app && helper) }"
    sha256sum "$package" > "$package.sha256"
  ' -- "${1:-}"

if [ -n "$source_commit" ] && git diff --quiet HEAD -- && [ "$source_commit" = "$(git rev-parse HEAD)" ]; then
  printf '%s\n' "$source_commit" > "$source_record"
fi
