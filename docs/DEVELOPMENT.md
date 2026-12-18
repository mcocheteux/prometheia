# Develop Prometheia

## Run on Linux

Install Rust 1.96.0, Node.js 22.23.2, and the [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/#linux). On Debian or Ubuntu:

```sh
sudo apt install build-essential libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libssl-dev libayatana-appindicator3-dev
npm ci
XDG_DATA_HOME="$(mktemp -d)" npm run desktop
```

Install [rclone](https://rclone.org/install/) on your PATH to test sync in development. Release packages include a checksum-verified copy. To explore the sample interface in a browser, run `npm run dev` and open [the preview](http://127.0.0.1:1420/).

The app stores its library in its OS application data directory. On Linux this defaults to `~/.local/share/com.mattiko.prometheia/`. Back up your library through **Sync & backup** before testing an installer against an existing profile.

## Run on Windows

Install the native x64 builds of Rust 1.96.0 and Node.js 22.23.2. Follow [Tauri’s Windows setup](https://v2.tauri.app/start/prerequisites/#windows), including WebView2 and the Microsoft C++ build tools. Run `npm ci` and `npm run desktop`. Use a separate Windows account for migration and upgrade tests.

## Check a change

Run `npm run verify:candidate` to test the frontend, Rust library, and Tauri app in release mode. For the reader keyboard checks, install Python Playwright and its Chromium browser, build the frontend, then run `python3 tooling/check-keyboard-navigation.py dist`. Use [synthetic benchmark fixtures](../benchmark/make_desktop_fixture.py) for import and reader workflows.

### Design review

Use [the Prometheia design system](../DESIGN.md) and its Impeccable live-panel data in `.impeccable/design.json` before editing the interface. The shared Codex hook manifest runs Impeccable after UI edits and at the end of a task when the project-local skill is installed. To enable it in a trusted checkout:

```sh
npx impeccable install --providers=codex --project --yes
.agents/skills/impeccable/scripts/impeccable hooks on
.agents/skills/impeccable/scripts/impeccable hooks status
```

Reload the coding agent's project settings and accept its hook trust prompt if shown. The local skill installation, consent and review cache are ignored by Git.

## Package desktop builds

| Host | Build | Output under `src-tauri/target/release/bundle/` |
| --- | --- | --- |
| macOS on Apple silicon | `npm ci`, then `npm run package:macos -- --distribution` | `dmg-distribution/aarch64/` |
| Linux x86-64 with Docker | `sh tooling/build-linux-beta.sh --verify` | `deb/*.deb` and checksum |
| Windows x64 | `npm ci`, `npm run verify:candidate`, then `npm run package:windows` | `nsis/*-setup.exe` |

The Debian build pins the toolchain images and the package snapshot. Both platforms use the committed dependency lockfiles and verify the corresponding rclone archive. Build from a clean checkout to record the source commit. A source build supports Google Drive with a user-supplied desktop OAuth client. Managed releases can supply their own desktop OAuth registration at build time. Keep their credentials out of the source tree, build logs, and pull request workflows.

Before distributing an update, verify its checksum, then test a clean installation and an in-place upgrade of a disposable library. Include collections, PDFs, notes, highlights, and a citation with a source-page link. The [desktop smoke script](../tooling/smoke-desktop-candidate.py) supports fixture seeding and packaged source-link verification. Test Windows with the intended signing and distribution settings.

Staged macOS and Windows distribution builds require a clean checkout, including untracked files. Keep private Windows signing configuration outside the checkout. The Windows verification record includes a SHA-256 digest of the signing settings passed to Tauri.

For the macOS distribution build, set `APPLE_SIGNING_IDENTITY` to an installed Developer ID Application identity and `PROMETHEIA_NOTARY_PROFILE` to an authenticated keychain profile. On macOS 27 with the pinned Rust toolchain, pass `CARGO_PROFILE_RELEASE_STRIP=none` to match the notarized candidate. The packaging script checks the signature and the stapled notarization ticket.

The Windows beta workflow verifies a fresh installation by default. To add the Windows 0.5.0 upgrade test, set the repository variables `PROMETHEIA_WINDOWS_BASELINE_URL` and `PROMETHEIA_WINDOWS_BASELINE_SHA256` to an accessible HTTPS installer URL and its SHA-256 digest. The verification record reports whether the upgrade ran.

## Chromium connector

In Chrome, Edge, or Brave, open the extensions page, enable Developer mode, and choose **Load unpacked**. Select the [extension directory](../extension/) from the matching desktop source. The popup previews the active tab and hands the citation to the app through its registered protocol handler. Try a DOI landing page and a direct PDF using a disposable library.

For a release, include the `extension` directory, `LICENSE`, and `COPYRIGHT` from the same commit as the installers. Publish the matching Corresponding Source alongside the candidate artifacts, including the build scripts and the source and notices required by bundled dependencies. Share SHA-256 checksums for the installers, source archive, and connector.


## Publish the stable Linux APT archive

The [Mattiko Linux guide](https://mattiko.com/prometheia/linux/) configures the signed archive at `https://apt.mattiko.com/`. The `stable` suite tracks Prometheia releases on amd64. It does not refer to a Debian release codename.

1. Prepare a clean staging directory. Put the verified public release's `prometheia` package under `pool/main/p/prometheia/`, keeping published package filenames versioned. Verify the SHA-256 against the GitHub release. Leave the pool empty if no release is public.
2. Run `sh tooling/build-apt-index.sh /path/to/staging ARCHIVE_FINGERPRINT` with Debian's `dpkg-dev`, `apt-utils`, and GnuPG installed. The script generates and signs the metadata, exports the public key, and verifies `InRelease`. Use the archive signing key in a private keyring. For noninteractive local signing, `PROMETHEIA_APT_PASSPHRASE_FILE` accepts the path to a private passphrase file.
3. Deploy the staged archive as static files in the `prometheia-apt` Vercel project. Keep the existing root page and cache settings. Upload only `pool/`, `dists/`, the exported public key, and hosting files. Keep the private key and test archives local.
4. Verify `apt update`, `apt install prometheia`, and upgrade from the previous package in a disposable Debian or Ubuntu environment. Publish the release's matching source and notices with the installers.
