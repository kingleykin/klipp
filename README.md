# Klipp

Clipboard history for macOS and Linux, in the spirit of Windows' <kbd>Win</kbd>+<kbd>V</kbd>.
Written in Rust, with a [Tauri](https://tauri.app) window in Apple's Liquid Glass style.

<p align="center">
  <img src="docs/images/popup-light.jpg" width="380" alt="Klipp's history popup in light mode: a search field and recent copies, pinned ones first">
  <img src="docs/images/popup-dark.jpg" width="380" alt="The same popup in dark mode">
</p>

> **Status: 0.3.0.** Everything in the plan is implemented. macOS is tested on a real
> machine. On Linux, CI tests X11 (Xvfb) and Wayland (headless Sway); on a real Ubuntu 26.04
> (GNOME 50, Wayland) the shortcut works, and copying and pasting there are still being tested.
> KDE and Hyprland are untested. See [docs/PLAN.md](docs/PLAN.md).

## Download

Latest version: **0.3.0** · [all releases](https://github.com/kingleykin/klipp/releases)

| System | Download |
|---|---|
| macOS, Apple Silicon (M1 and later) | [Klipp_0.3.0_aarch64.dmg](https://github.com/kingleykin/klipp/releases/download/v0.3.0/Klipp_0.3.0_aarch64.dmg) |
| macOS, Intel | [Klipp_0.3.0_x64.dmg](https://github.com/kingleykin/klipp/releases/download/v0.3.0/Klipp_0.3.0_x64.dmg) |
| Debian, Ubuntu (x86_64) | [Klipp_0.3.0_amd64.deb](https://github.com/kingleykin/klipp/releases/download/v0.3.0/Klipp_0.3.0_amd64.deb) |
| Debian, Ubuntu (arm64) | [Klipp_0.3.0_arm64.deb](https://github.com/kingleykin/klipp/releases/download/v0.3.0/Klipp_0.3.0_arm64.deb) |
| Other Linux (x86_64) | [Klipp_0.3.0_amd64.AppImage](https://github.com/kingleykin/klipp/releases/download/v0.3.0/Klipp_0.3.0_amd64.AppImage) |
| Other Linux (arm64) | [Klipp_0.3.0_aarch64.AppImage](https://github.com/kingleykin/klipp/releases/download/v0.3.0/Klipp_0.3.0_aarch64.AppImage) |

## Setup

### macOS

1. Download the `.dmg` for your Mac (Apple Silicon or Intel, see [Download](#download)), open it
   and drag **Klipp** to **Applications**.
2. Open Klipp from Applications. Klipp is not notarized by Apple, so the first time macOS refuses
   to open it: go to **System Settings → Privacy & Security**, scroll down and click **Open
   Anyway**. (Or run `xattr -dr com.apple.quarantine /Applications/Klipp.app` once in Terminal.)
3. Klipp lives in the menu bar, with no Dock icon. Press <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd>:
   the first time, the history asks for permission to paste for you. Click **Open System
   Settings…** and turn Klipp on under **Privacy & Security → Accessibility**. Without it, Klipp
   still records and copies entries, and you press <kbd>⌘</kbd><kbd>V</kbd> yourself (**Use Copy
   Only**).

   <img src="docs/images/setup-macos.jpg" width="380" alt="The popup asking for the Accessibility permission, with Open System Settings… and Use Copy Only buttons">

4. Open **Settings** (menu-bar icon → Settings…, or <kbd>⌘</kbd><kbd>,</kbd> in the history) to
   start Klipp at login, change the shortcuts or turn automatic updates off.

   <img src="docs/images/settings-general.jpg" width="560" alt="Settings, General: Launch at login and Updates">

The `klipp` command is inside the app, at `/Applications/Klipp.app/Contents/MacOS/klipp`.

### Ubuntu, Debian

1. Download the `.deb` (x86_64 or arm64, see [Download](#download)) and install it:

   ```bash
   sudo apt install ./Klipp_0.3.0_amd64.deb
   ```

   This also installs the `klipp` command. The top-bar icon uses `libayatana-appindicator3`
   (installed with it); GNOME shows it through the AppIndicator extension, which Ubuntu turns on
   by default.
2. Start **Klipp** from the app menu.
3. On **Wayland** (Ubuntu's default), GNOME asks you to confirm Klipp's shortcut,
   <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>. Click **Add**. To change it later, open
   **Settings → Shortcuts → Change in System Settings…**. On **X11**, Klipp registers the
   shortcut itself, and you can change it in Settings.
4. To have Klipp paste for you on Wayland, install `wtype` (Sway, Hyprland) or
   [`ydotool`](https://github.com/ReimuNotMoe/ydotool) with its `ydotoold` service running (GNOME,
   KDE). Without either, Klipp copies the entry and you press <kbd>Ctrl</kbd>+<kbd>V</kbd>. On X11
   pasting works out of the box.
5. If you type with an input method (IBus, Fcitx; for Vietnamese: Bamboo, Unikey), read
   [Input methods](#input-methods) below. Settings shows a warning when it sees one.

   <img src="docs/images/settings-linux.jpg" width="560" alt="Settings on Linux: shortcuts managed by the desktop, and a warning that the input method may catch Super+Shift+V">

### Other Linux (AppImage)

```bash
chmod +x Klipp_0.3.0_amd64.AppImage
./Klipp_0.3.0_amd64.AppImage
```

The AppImage has no separate `klipp` command; run `Klipp_0.3.0_amd64.AppImage toggle` (also
`open`, `close`, `settings`, `status`). The rest is as for Ubuntu above.

## How to use

1. Start Klipp. It runs in the background with an icon in the menu bar (macOS) or the top bar
   (Linux), and records everything you copy from then on.
2. Copy as usual with <kbd>⌘</kbd><kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>C</kbd>.
3. Where you want to paste, press <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> (macOS) or
   <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> (Linux). The history opens next to your cursor
   (on Linux Wayland, where the desktop places it).
4. Pick an entry with the arrow keys (or type to search) and press <kbd>↵</kbd>: Klipp pastes it
   into the app you were in (on Linux Wayland this needs `ydotool` or `wtype`, otherwise press
   <kbd>Ctrl</kbd>+<kbd>V</kbd> yourself). <kbd>esc</kbd> closes the history.
5. Change shortcuts, how much history to keep and which apps to ignore in **Settings** (the
   menu-bar icon → Settings…).

On macOS, allow Klipp in **System Settings → Privacy & Security → Accessibility** the first time,
so it can paste for you (see [Pasting for you](#pasting-for-you)).

## Updates

From 0.3.0, Klipp updates itself. It checks GitHub a little after it starts and then every few
hours, downloads a new version, verifies its signature, and installs it:

- **macOS** and the **AppImage**: automatically. Klipp restarts into the new version when you are
  not using it (the history and Settings are closed). Because Klipp is not signed with an Apple
  Developer ID, macOS asks again for the Accessibility permission after each update.
- **.deb**: installing needs your administrator password, so Klipp downloads the update and waits:
  choose **Install Klipp x.y.z…** in the menu-bar icon or in Settings → General.

Only published releases are offered, never drafts or pre-releases. Turn automatic updates off in
**Settings → General** (or `auto_update = false` in the config); **Check for Updates…** in the
menu-bar icon still works then, and asks before installing.

## Shortcuts

| | macOS | Linux |
|---|---|---|
| Open or close the history popup | <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> |
| Paste the newest entry as plain text | <kbd>⌘</kbd><kbd>⌥</kbd><kbd>⇧</kbd><kbd>V</kbd> | not set (<kbd>Ctrl</kbd>+<kbd>V</kbd> already pastes it) |
| Pause recording, clear history | not set | not set |

Change them in **Settings → Shortcuts** (menu-bar icon → Settings…, or <kbd>⌘</kbd><kbd>,</kbd> in
the popup): click a shortcut and press the new keys.

<img src="docs/images/settings-shortcuts.jpg" width="560" alt="Settings, Shortcuts: a recorder button for each action">
 A shortcut another app already uses, or one
the system reserves, is refused and the previous one stays.

On Linux, <kbd>Super</kbd>+<kbd>V</kbd> is left to the desktop (GNOME's notification list, KDE's
Klipper), and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> is paste in terminals, so Klipp uses
<kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>.

**Wayland** (GNOME 48+, KDE Plasma, Hyprland): apps cannot grab keys themselves, so Klipp asks the
desktop through the GlobalShortcuts portal. The first time, the desktop shows a dialog to confirm
Klipp's shortcut; change it later in Settings → Shortcuts → *Change in System Settings…*. On a
desktop without that portal (Sway, older GNOME), add a shortcut in your keyboard settings that runs
`klipp toggle` (with the AppImage: `/path/to/Klipp.AppImage toggle`).

### Input methods

With an input method (IBus, Fcitx; for example Vietnamese with Bamboo or Unikey), on GNOME Wayland the
input method sees keys before the desktop's shortcuts whenever a text field has focus. Some, such
as Vietnamese ones, turn <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> into an underlined,
unconfirmed "V" instead, and the history does not open. Switch to your plain keyboard layout first
(<kbd>Super</kbd>+<kbd>Space</kbd>), or give Klipp a shortcut with <kbd>Ctrl</kbd> or <kbd>Alt</kbd>
in GNOME Settings → Apps → Klipp. Klipp's Settings window warns when it sees an input method.

In the popup:

| Key | Action |
|---|---|
| type | search (case-insensitive, including Vietnamese; also matches the source app) |
| <kbd>↵</kbd> or click | paste, with the original formatting |
| <kbd>⇧</kbd><kbd>↵</kbd> | paste as plain text |
| <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd> | paste entry 1–9 (<kbd>Ctrl</kbd> on Linux) |
| <kbd>⌘</kbd><kbd>↵</kbd> | copy only |
| <kbd>Space</kbd> | preview the whole entry (text or image) |
| <kbd>P</kbd> / <kbd>⌘</kbd><kbd>⌫</kbd> | pin / delete (<kbd>⌘</kbd><kbd>Z</kbd> undoes for 5 seconds) |
| <kbd>esc</kbd> | close |

The popup opens next to the text caret when the app you are typing in reports it (macOS),
otherwise next to the pointer.

### Pasting for you

- **macOS:** Klipp needs **System Settings → Privacy & Security → Accessibility** to press
  <kbd>⌘</kbd><kbd>V</kbd> and to find the caret. Without it, choosing an entry copies it and you press
  <kbd>⌘</kbd><kbd>V</kbd>; the popup explains this and opens the right settings page. Klipp works
  out which key types "v" in your keyboard layout, so Dvorak and similar layouts paste correctly.
- **Linux X11:** works out of the box (XTEST).
- **Linux Wayland:** install `wtype` (Sway, Hyprland and other wlroots compositors) or `ydotool`
  (any compositor including GNOME and KDE, with `ydotoold` running). Without either, choosing an
  entry copies it and you press <kbd>Ctrl</kbd>+<kbd>V</kbd>.

## What it records

- Text, text with its formatting (HTML/RTF on macOS, HTML on Linux), and images (PNG/TIFF on macOS).
  Copied files are not recorded yet.
- The app each copy came from ("from Safari").
- Never content that password managers mark as concealed or transient (macOS `org.nspasteboard`
  types, Linux `x-kde-passwordManagerHint`), and never copies from apps you exclude in
  **Settings → Privacy**. Exclusions go by the app in front when the copy is detected (within
  0.25 s), so switching apps in that moment can let a copy through; on Wayland the app cannot be
  seen, so exclusions do not apply there. Password-manager markers do not have this limit.
- Copying something already in the history moves it to the top. The newest 200 unpinned entries are
  kept (change it in Settings → History); pinned entries are never removed.

On Linux, Klipp watches the clipboard with XFixes on X11 and the data-control protocol on Wayland
(KDE, wlroots compositors); on GNOME Wayland it falls back to XWayland and then to polling.

## Troubleshooting on Linux

- **`klipp status`** shows whether Klipp is recording, which shortcuts are bound and how many
  problems it has (the popup lists them).
- **Logs:** quit Klipp, then run `RUST_LOG=info klipp-app` in a terminal. On Wayland, each press of
  the shortcut logs `desktop shortcut pressed: toggle_history`; if pressing it logs nothing, the
  desktop did not send it (see input methods above).
- **GNOME:** shortcuts from apps do not work while the Overview (<kbd>Super</kbd>) is open. If you
  restart the portal (`systemctl --user restart xdg-desktop-portal`), restart Klipp too, or its
  shortcut stops until you do.

## Privacy

Clipboard history can contain secrets, so:

- the database and its directory are readable by your user only (0600 / 0700);
- deleted entries are overwritten on disk (`secure_delete`) and flushed out of the write-ahead log;
  Undo keeps a deleted entry in memory only, for 5 seconds;
- if the config file has a problem, recording pauses and Settings refuses to overwrite it, so a typo
  can never make Klipp prune entries you meant to keep;
- logs never contain clipboard content.

## Command line

```
klipp list | show ID | pin ID | unpin ID | delete ID | clear     the history
klipp toggle | open | close | settings | status                   the running app
klipp paste [ID] [--press]                                         copy an entry; --press also pastes it
klipp config path | show | init                                    the config file
klipp daemon                                                       record without the app
```

`paste` only copies unless you add `--press`, which pastes into the frontmost app (from a terminal,
that is the terminal).

## Build from source

You need Rust 1.89 or newer. On Linux, also install the
[Tauri system dependencies](https://v2.tauri.app/start/prerequisites/#linux).

```bash
cargo build --workspace
cargo run -p klipp-app          # the desktop app
cargo run -p klipp-cli -- list  # the CLI (binary name: klipp)
```

- `scripts/bundle_macos.sh` builds `target/release/Klipp.app` quickly for trying things on macOS.
- Installers: `cargo install tauri-cli --version "^2"`, copy a release build of `klipp` to
  `dist/klipp`, then `cd app && cargo tauri build`. Pushing a `v*` tag does all of this on GitHub
  Actions and attaches the `.dmg`, `.deb` and `.AppImage` files to a draft release.
- The app is signed ad hoc, so macOS asks for the Accessibility permission again after every
  rebuild. Signing with a Developer ID and notarizing needs an Apple Developer account.
- Set `KLIPP_HOME=/some/dir` to keep the config and database in one directory while developing.

## Files

| | macOS | Linux |
|---|---|---|
| Config | `~/Library/Application Support/klipp/config.toml` | `~/.config/klipp/config.toml` |
| History | `~/Library/Application Support/klipp/history.sqlite3` | `~/.local/share/klipp/history.sqlite3` |

Settings writes the config file for you; you can also edit it by hand:

```toml
[hotkeys]
toggle_history = "Cmd+Shift+V"      # "Super+Shift+V" on Linux
paste_plain_last = "Cmd+Alt+Shift+V"  # "" on Linux
pause_recording = ""                 # empty = no shortcut
clear_history = ""

[history]
max_items = 200          # unpinned entries to keep (1–10000); pinned ones never count
poll_interval_ms = 250   # 50–5000, applies after a restart

[privacy]
excluded_apps = ["com.apple.keychainaccess"]   # bundle ids (macOS) or window classes (Linux X11)

[general]
launch_at_login = false
auto_update = true       # check GitHub for new versions and install them
```

Unknown keys are errors, so typos are caught instead of silently ignored. Shortcuts need at least
one modifier; letters, digits and Space need Ctrl or Cmd/Super so they cannot block typing.

## Project layout

```
crates/klipp-core      config, hotkeys, SQLite history store, image handling (no OS code)
crates/klipp-platform  clipboard access, pasting, focus and caret per OS
crates/klipp-cli       the `klipp` command
app/                   Tauri desktop app (Rust + plain HTML/CSS/JS in app/ui)
scripts/               icon generator, quick macOS bundle
```

## Tiếng Việt

Klipp là công cụ lịch sử clipboard cho macOS và Linux, giống <kbd>Win</kbd>+<kbd>V</kbd> trên Windows.

- **Mở bảng lịch sử:** <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> trên macOS,
  <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> trên Linux. Đổi phím trong Settings.
- **Tải về:** chọn file theo máy ở mục [Download](#download) phía trên.
- **Cài trên macOS:**
  1. Mở file `.dmg`, kéo **Klipp** vào **Applications**.
  2. Mở Klipp. Lần đầu macOS sẽ chặn: vào **System Settings → Privacy & Security**, bấm
     **Open Anyway**.
  3. Bấm <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd>, chọn **Open System Settings…** rồi bật Klipp trong
     **Privacy & Security → Accessibility** để Klipp tự dán.
  4. Vào **Settings → General** để bật "Launch at login" (mở cùng máy).
- **Cài trên Ubuntu:**
  1. Chạy `sudo apt install ./Klipp_0.3.0_amd64.deb`, rồi mở **Klipp** từ danh sách ứng dụng.
  2. GNOME sẽ hỏi xác nhận phím tắt <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>: bấm **Add**.
  3. Muốn Klipp tự dán trên Wayland, cài `ydotool` và chạy dịch vụ `ydotoold`; nếu không, bạn
     bấm <kbd>Ctrl</kbd>+<kbd>V</kbd> sau khi chọn mục.
- **Cập nhật:** từ bản 0.3.0, Klipp tự kiểm tra và cài bản mới (bản `.deb` sẽ hỏi trước vì cần mật
  khẩu). Tắt trong **Settings → General**.
- **Cách dùng:** mở Klipp (chạy nền, có biểu tượng trên thanh menu), copy như bình thường, rồi bấm
  phím tắt ở chỗ muốn dán; chọn mục bằng phím mũi tên hoặc gõ để tìm, <kbd>↵</kbd> để dán,
  <kbd>esc</kbd> để đóng.
- **Gõ tiếng Việt trên Linux (GNOME Wayland):** khi đang gõ trong ô văn bản, bộ gõ (Bamboo, Unikey…)
  có thể "nuốt" phím tắt và hiện chữ "V" gạch chân thay vì mở bảng. Chuyển sang bàn phím thường
  (<kbd>Super</kbd>+<kbd>Space</kbd>) trước khi bấm, hoặc đặt phím tắt có <kbd>Ctrl</kbd> hay
  <kbd>Alt</kbd> trong GNOME Settings → Apps → Klipp.

Kế hoạch chi tiết bằng tiếng Việt nằm ở [docs/PLAN.md](docs/PLAN.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
