#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

case "$#:${1:-}" in
  0:) output=dmg ;;
  1:--candidate) output=dmg-candidate ;;
  1:--distribution) output=dmg-distribution ;;
  *) printf '%s\n' 'Usage: tooling/package-macos.sh [--candidate | --distribution]' >&2; exit 2 ;;
esac

machine=$(uname -m)
case "$machine" in
  arm64) arch=aarch64; platform=macos-arm64 ;;
  x86_64) arch=x64; platform=macos-x64 ;;
  *) printf '%s\n' 'Build the macOS disk image on an Apple silicon or Intel Mac.' >&2; exit 1 ;;
esac
test "$(uname -s)" = Darwin
version=$(node -p 'require("./package.json").version')
bundle=src-tauri/target/release/bundle
image="Prometheia_${version}_${arch}.dmg"

if [ "$output" != dmg ]; then
  if [ -n "$(git status --porcelain --untracked-files=normal)" ]; then
    printf '%s\n' 'Build staged artifacts from a clean source commit.' >&2
    exit 2
  fi
  source_commit=$(git rev-parse HEAD)
  destination="$bundle/$output/$arch/$version"
  if [ -e "$destination" ]; then
    printf 'Package output already exists: %s\n' "$destination" >&2
    exit 1
  fi
fi

if [ "$output" = dmg-distribution ]; then
  case "${APPLE_SIGNING_IDENTITY:-}" in
    'Developer ID Application: '*) ;;
    *) printf '%s\n' 'Set APPLE_SIGNING_IDENTITY to the installed Developer ID Application identity.' >&2; exit 2 ;;
  esac
  : "${PROMETHEIA_NOTARY_PROFILE:?Set PROMETHEIA_NOTARY_PROFILE to an existing notarytool keychain profile.}"
  # Notarize the finished image using the keychain profile.
  unset APPLE_ID APPLE_PASSWORD APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH
  xcrun --find notarytool >/dev/null
  xcrun --find stapler >/dev/null
fi

node tooling/prepare-rclone.mjs
node node_modules/@tauri-apps/cli/tauri.js build --bundles app --config src-tauri/tauri.cloud.conf.json -- --locked

scratch=$(mktemp -d "$PWD/$bundle/prometheia-image.XXXXXX")
mounted=false
cleanup() {
  if [ "$mounted" = true ]; then
    hdiutil detach "$scratch/mount" || return 1
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
mkdir -p "$scratch/volume"
app="$scratch/volume/Prometheia.app"
ditto "$bundle/macos/Prometheia.app" "$app"
ln -s /Applications "$scratch/volume/Applications"

if [ "$output" = dmg-distribution ]; then
  codesign --verify --deep --strict "$app"
  helper="$app/Contents/MacOS/prometheia-rclone"
  codesign --verify --strict "$helper"
  lipo "$app/Contents/MacOS/prometheia" -verify_arch "$machine"
  lipo "$helper" -verify_arch "$machine"
fi

# Build the distribution image directly from the volume folder.
hdiutil create -quiet -volname Prometheia -fs HFS+ -format UDZO \
  -srcfolder "$scratch/volume" "$scratch/$image"

if [ "$output" = dmg-distribution ]; then
  codesign --sign "$APPLE_SIGNING_IDENTITY" --timestamp "$scratch/$image"
  xcrun notarytool submit "$scratch/$image" --keychain-profile "$PROMETHEIA_NOTARY_PROFILE" \
    --wait --output-format json > "$scratch/notarization.json"
  node -e '
    const result = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8"));
    console.log("Apple notarization: " + result.status + " (" + result.id + ")");
    if (result.status !== "Accepted" || !/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(result.id)) {
      process.exitCode = 1;
    }
  ' "$scratch/notarization.json"
  xcrun stapler staple "$scratch/$image"
  xcrun stapler validate "$scratch/$image"
  codesign --verify --strict "$scratch/$image"
fi

hdiutil verify "$scratch/$image"
if [ "$output" = dmg-candidate ]; then
  mkdir "$scratch/mount"
  hdiutil attach "$scratch/$image" -mountpoint "$scratch/mount" -nobrowse -readonly
  mounted=true
  binaries="$scratch/mount/Prometheia.app/Contents/MacOS"
  for binary in prometheia prometheia-rclone; do
    test -x "$binaries/$binary"
    lipo "$binaries/$binary" -verify_arch "$machine"
  done
  "$binaries/prometheia-rclone" version
  hdiutil detach "$scratch/mount"
  mounted=false
fi

if [ "$output" != dmg ]; then
  if [ -n "$(git status --porcelain --untracked-files=normal)" ] || [ "$source_commit" != "$(git rev-parse HEAD)" ]; then
    printf '%s\n' 'The source changed during packaging.' >&2
    exit 1
  fi
  mkdir -p "$(dirname "$destination")" "$scratch/staged"
  mv "$scratch/$image" "$scratch/staged/$image"
  (cd "$scratch/staged" && shasum -a 256 "$image" > "$image.sha256")
  node -e '
    const fs = require("node:fs");
    const path = require("node:path");
    const [scratch, image, commit, platform, destination, output] = process.argv.slice(1);
    const staged = path.join(scratch, "staged");
    fs.writeFileSync(path.join(staged, "source-commit.txt"), commit + "\n");
    if (output === "dmg-distribution") {
      const notarization = JSON.parse(fs.readFileSync(path.join(scratch, "notarization.json"), "utf8"));
      const sha256 = fs.readFileSync(path.join(staged, image + ".sha256"), "utf8").split(/\s+/)[0];
      fs.writeFileSync(path.join(staged, "verification.json"), JSON.stringify({
        platform, kind: "apple-notarized", source_commit: commit, sha256,
        notary_submission_id: notarization.id,
      }, null, 2) + "\n");
    }
    if (fs.existsSync(destination)) throw new Error("Package output already exists: " + destination);
    fs.renameSync(staged, destination);
  ' "$scratch" "$image" "$source_commit" "$platform" "$destination" "$output"
  printf 'Verified macOS image and SHA-256 checksum in %s\n' "$destination"
else
  mkdir -p "$bundle/$output"
  mv -f "$scratch/$image" "$bundle/$output/$image"
fi
