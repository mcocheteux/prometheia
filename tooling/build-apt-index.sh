#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
  printf 'Usage: %s <archive directory> <OpenPGP fingerprint>\n' "$0" >&2
  exit 2
fi
cd "$1"
signer=$2
index=dists/stable
packages="$index/main/binary-amd64"
mkdir -p "$packages" pool
dpkg-scanpackages --arch amd64 --multiversion pool /dev/null > "$packages/Packages"
if ! awk '/^Package: / && $2 != "prometheia" { unexpected = 1 } END { exit unexpected }' "$packages/Packages"; then
  printf '%s\n' 'The Prometheia archive may only contain the prometheia package.' >&2
  exit 1
fi
gzip -n -9 -c "$packages/Packages" > "$packages/Packages.gz"
rm -f "$index/Release" "$index/Release.gpg" "$index/InRelease"
release=$(mktemp)
trap 'rm -f "$release"' EXIT
apt-ftparchive \
  -o APT::FTPArchive::Release::Origin=Prometheia \
  -o APT::FTPArchive::Release::Label=Prometheia \
  -o APT::FTPArchive::Release::Suite=stable \
  -o APT::FTPArchive::Release::Codename=stable \
  -o APT::FTPArchive::Release::Architectures=amd64 \
  -o APT::FTPArchive::Release::Components=main \
  release "$index" > "$release"
install -m 644 "$release" "$index/Release"
if [ -n "${PROMETHEIA_APT_PASSPHRASE_FILE:-}" ]; then
  set -- --batch --pinentry-mode loopback --passphrase-file "$PROMETHEIA_APT_PASSPHRASE_FILE"
else
  set --
fi
gpg "$@" --local-user "$signer" --digest-algo SHA256 --output "$index/InRelease" --clearsign "$index/Release"
gpg "$@" --local-user "$signer" --digest-algo SHA256 --armor --output "$index/Release.gpg" --detach-sign "$index/Release"
gpg --batch --export-options export-minimal --export "$signer" > prometheia-archive-keyring.gpg
gpgv --keyring "$PWD/prometheia-archive-keyring.gpg" "$index/InRelease"
