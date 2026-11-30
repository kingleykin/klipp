# Development

## Build from source

You need Rust 1.89 or newer. On Linux, also install the
[Tauri system dependencies](https://v2.tauri.app/start/prerequisites/#linux).

```bash
git clone https://github.com/kingleykin/klipp.git
cd klipp
cargo build --workspace
cargo run -p klipp-app          # the desktop app
cargo run -p klipp-cli -- list  # the CLI (binary name: klipp)
cargo test --workspace
```

- `scripts/bundle_macos.sh` builds `target/release/Klipp.app` quickly for trying things on macOS.
- Set `KLIPP_HOME=/some/dir` to keep the config and database in one directory while developing.
- The app is signed ad hoc, so macOS asks for the Accessibility permission again after every
  rebuild. Signing with a Developer ID and notarizing needs an Apple Developer account.
- Debug builds never update themselves.

## Installers

```bash
cargo install tauri-cli --version "^2"
cargo build --release -p klipp-cli
mkdir -p dist && cp target/release/klipp dist/klipp
cd app && cargo tauri build
```

The installers carry the `klipp` command from `dist/klipp`. Building the signed update packages
locally needs the signing key (below) in `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

## Releasing

1. Update the version in `Cargo.toml` (workspace and internal dependencies) and
   `app/tauri.conf.json`, run `cargo check` so `Cargo.lock` follows, and push.
2. Push a tag `vX.Y.Z` that matches the version. GitHub Actions builds macOS (Apple Silicon and
   Intel) and Linux (x86_64 and arm64), signs the update packages and writes `latest.json`, all
   into one **draft** release. The release job fails if the tag and the app version differ, or if
   any update package has no signature.
3. Check the draft, then publish it as a normal release. Installed copies read `latest.json` from
   the newest published, non-pre-release release, so drafts and pre-releases reach no one.
4. Point the download links in `README.md` and `README.vi.md` at the new version (the file
   names carry it, e.g. `Klipp_X.Y.Z_aarch64.dmg`).

The macOS app is signed with Klipp's own self-signed certificate ("Klipp Code Signing"), from the
secrets `MACOS_CERTIFICATE` (a base64 `.p12`) and `MACOS_CERTIFICATE_PASSWORD`. The certificate is
not Apple's, so Gatekeeper still asks once; but every version has the same signing identity, so
macOS keeps the Accessibility permission across updates. CI trusts it on the runner only, so
`codesign` accepts it. Without the secrets, builds are signed ad hoc. Keep the `.p12` safe and
reuse it: a new certificate means every user grants the permission again.

Update packages are signed with the key in the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; the matching public key is in `app/tauri.conf.json`. Keep
the private key safe: without it, installed copies cannot be updated.

To try an update end to end before publishing, build two versions with
`--config '{"plugins":{"updater":{"dangerousInsecureTransportProtocol":true}}}'`, serve a
`latest.json` and the newer package from a local web server, and start the older one with
`KLIPP_UPDATE_ENDPOINT=http://127.0.0.1:PORT/latest.json` (and a separate `KLIPP_HOME`).

## Project layout

```
crates/klipp-core      config, hotkeys, SQLite history store, image handling (no OS code)
crates/klipp-platform  clipboard access, pasting, focus and caret per OS
crates/klipp-cli       the `klipp` command
app/                   Tauri desktop app (Rust + plain HTML/CSS/JS in app/ui)
  src/updater.rs       automatic updates
  src/portal.rs        Wayland global shortcuts
packaging/             .desktop files for Linux
scripts/               icon generator, quick macOS bundle
docs/                  user docs and the plan (PLAN.md, in Vietnamese)
.github/workflows/     CI and release builds
```
