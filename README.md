<p align="center">
  <img src="app/icons/128x128.png" width="96" alt="Klipp icon">
</p>

<h1 align="center">Klipp</h1>

<p align="center">
  Your clipboard history, one shortcut away.<br>
  macOS · Linux · <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> / <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>
</p>

<p align="center">
  <a href="https://github.com/kingleykin/klipp/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/kingleykin/klipp"></a>
  <a href="https://github.com/kingleykin/klipp/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/kingleykin/klipp/actions/workflows/ci.yml/badge.svg"></a>
  <a href="#license"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-green"></a>
</p>

<p align="center"><a href="#install">Download</a> · <a href="#how-to-use">How to use</a> · <a href="README.vi.md">Tiếng Việt</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/popup-dark.jpg">
    <img src="docs/images/popup-light.jpg" width="440" alt="Klipp's history popup: a search field and recent copies (text, a link and an image), pinned ones first">
  </picture>
</p>

<details>
<summary>More screenshots</summary>
<p align="center">
  <img src="docs/images/popup-update.jpg" width="380" alt="The history popup saying an update is available, with an Install… button">
  <img src="docs/images/settings-shortcuts.jpg" width="380" alt="Settings, Shortcuts: a recorder button for each action">
  <img src="docs/images/settings-general.jpg" width="380" alt="Settings, General: Launch at login and automatic updates">
  <img src="docs/images/setup-macos.jpg" width="380" alt="The popup asking for the Accessibility permission on macOS">
  <img src="docs/images/settings-linux.jpg" width="380" alt="Settings on Linux: the shortcuts the desktop manages">
</p>
</details>

## Features

- **One shortcut.** Open your clipboard history from any app, like Windows' <kbd>Win</kbd>+<kbd>V</kbd>.
- **Search as you type.** Find an old copy by any word in it, Vietnamese included, or by the app it came from.
- **Pins.** Keep the snippets you reuse at the top. They never count toward the history limit.
- **Text and images.** Klipp keeps text, its formatting and images. Copied files are not supported yet.
- **Paste your way.** Paste with the original formatting, as plain text, or just copy an entry and paste it yourself.
- **Keyboard first.** Arrow keys to browse, <kbd>Space</kbd> to preview, <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd> to paste one of the first nine.
- **Privacy controls.** Pause recording, skip copies that password managers mark as secret, and exclude apps.
- **Liquid Glass.** A compact popup in Apple's glass style, in light and dark.
- **Automatic updates.** Klipp checks for new versions and installs them, signed and verified. A dot on the menu-bar icon tells you when an update needs you. Turn it off in Settings.
- **English and Vietnamese.** Klipp follows your system's language; change it in Settings → General.
- **Command line.** `klipp list`, `klipp paste 42`, `klipp toggle` and more.

## Install

Download the file for your system from the **[latest release](https://github.com/kingleykin/klipp/releases/latest)**.

Latest version: **0.3.4**

| System | Download |
|---|---|
| macOS 11+, Apple Silicon (M1 and later) | [Klipp_0.3.4_aarch64.dmg](https://github.com/kingleykin/klipp/releases/download/v0.3.4/Klipp_0.3.4_aarch64.dmg) |
| macOS 11+, Intel | [Klipp_0.3.4_x64.dmg](https://github.com/kingleykin/klipp/releases/download/v0.3.4/Klipp_0.3.4_x64.dmg) |
| Ubuntu / Debian, x86_64 | [Klipp_0.3.4_amd64.deb](https://github.com/kingleykin/klipp/releases/download/v0.3.4/Klipp_0.3.4_amd64.deb) |
| Ubuntu / Debian, arm64 | [Klipp_0.3.4_arm64.deb](https://github.com/kingleykin/klipp/releases/download/v0.3.4/Klipp_0.3.4_arm64.deb) |
| Linux, any distro, x86_64 | [Klipp_0.3.4_amd64.AppImage](https://github.com/kingleykin/klipp/releases/download/v0.3.4/Klipp_0.3.4_amd64.AppImage) |
| Linux, any distro, arm64 | [Klipp_0.3.4_aarch64.AppImage](https://github.com/kingleykin/klipp/releases/download/v0.3.4/Klipp_0.3.4_aarch64.AppImage) |

> Klipp is not signed with an Apple Developer ID yet, so macOS warns you the first time. The steps below are needed once.

### macOS

1. Open the `.dmg` and drag **Klipp** into **Applications**.
2. Open Klipp. macOS says it cannot verify the developer. Click **Done**.
3. Open **System Settings → Privacy & Security**, scroll down, and click **Open Anyway** next to Klipp.
4. Press <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd>. The first time, Klipp asks for the **Accessibility** permission so it can paste for you: click **Open System Settings…** and turn Klipp on. Without it, Klipp still copies the entry and you press <kbd>⌘</kbd><kbd>V</kbd>.

Or run this once in Terminal instead of steps 2 and 3:

```bash
xattr -dr com.apple.quarantine /Applications/Klipp.app
```

Klipp lives in the menu bar, with no Dock icon.

### Linux

Ubuntu or Debian:

```bash
sudo apt install ./Klipp_*_amd64.deb
```

AppImage:

```bash
chmod +x Klipp_*_amd64.AppImage
./Klipp_*_amd64.AppImage
```

On ARM64, use the files ending in `_arm64.deb` or `_aarch64.AppImage`.

Then start **Klipp** from the app menu. On Wayland (Ubuntu's default), GNOME asks you to confirm Klipp's shortcut: click **Add**. The `.deb` lets Klipp press <kbd>Ctrl</kbd>+<kbd>V</kbd> for you with its own virtual keyboard; see [Linux notes](docs/linux.md#pasting-for-you) for what that allows and how to turn it off. With the AppImage, GNOME asks once whether Klipp may control the keyboard.

The shortcut is <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>: the <kbd>Alt</kbd> in it lets it through input methods for Vietnamese and other languages (IBus, Fcitx) even while you type, and <kbd>Super</kbd> and <kbd>Alt</kbd> sit side by side. If you pick a shortcut with <kbd>Super</kbd> but without <kbd>Alt</kbd> or <kbd>Ctrl</kbd>, see [Linux notes](docs/linux.md#input-methods-vietnamese-and-others).

## How to use

1. Copy as usual. Klipp records everything you copy while it runs.
2. Where you want to paste, press <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> (macOS) or <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> (Linux).
3. Pick an entry with the arrow keys or type to search, then press <kbd>↵</kbd>. Klipp pastes it into the app you were in.

| Key in the history | Action |
|---|---|
| type | search |
| <kbd>↵</kbd> or click | paste, with the original formatting |
| <kbd>⇧</kbd><kbd>↵</kbd> | paste as plain text |
| <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd> | paste entry 1–9 (<kbd>Ctrl</kbd> on Linux) |
| <kbd>⌘</kbd><kbd>↵</kbd> | copy only |
| <kbd>Space</kbd> | preview the whole entry |
| <kbd>P</kbd> / <kbd>⌘</kbd><kbd>⌫</kbd> | pin / delete (<kbd>⌘</kbd><kbd>Z</kbd> undoes for 5 seconds) |
| <kbd>esc</kbd> | close |

Open **Settings** from the menu-bar icon (or <kbd>⌘</kbd><kbd>,</kbd> in the history) to change shortcuts, how much to keep, apps to ignore, launch at login and updates.

## FAQ

### Does Klipp send my clipboard anywhere?

No. Your history stays on your computer. Klipp only goes online to check GitHub for a new version and to download it.

### Does it record passwords?

Klipp skips copies that password managers mark as concealed or transient (macOS `org.nspasteboard` types, Linux `x-kde-passwordManagerHint`), and copies from apps you exclude in **Settings → Privacy**. Exclusions go by the app in front when the copy is seen, so they can miss a copy if you switch apps at that moment, and they do not work on Linux Wayland. Pause recording from the menu-bar icon when you handle secrets.

### Why does choosing an entry only copy it?

Klipp needs permission to press paste for you: **Accessibility** on macOS; on Linux Wayland, the desktop asks the first time you choose an entry (or `wtype`/`ydotool`, see [Linux notes](docs/linux.md#pasting-for-you)). Without it, the entry is on the clipboard and you press <kbd>⌘</kbd><kbd>V</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd>.

### The shortcut types a "V" instead of opening Klipp (Linux)

Your input method caught the shortcut: on GNOME Wayland it sees keys before the desktop's shortcuts, and some input methods (such as Unikey) type a letter for <kbd>Super</kbd> combinations without <kbd>Alt</kbd> or <kbd>Ctrl</kbd>. Use <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>, Klipp's default since 0.3.2: open Klipp's **Settings → Shortcuts → Change in System Settings…** and set it there. Or switch to your plain keyboard layout (<kbd>Super</kbd>+<kbd>Space</kbd>) before pressing the shortcut. More in [Linux notes](docs/linux.md).

### How do updates work?

Klipp checks GitHub a little after it starts and then every few hours. It installs only updates signed with the project's key. On macOS and with the AppImage, it installs by itself and restarts when you are not using it. A `.deb` asks for your password, so Klipp waits for you to choose **Install Klipp x.y.z…** in the menu-bar icon or Settings. Turn automatic updates off in **Settings → General**.

### macOS keeps asking for Accessibility, even though Klipp is on

System Settings is still listing an older copy of Klipp, which no longer matches the app. In the history, click **Reset Klipp’s permission**: it removes the old entry and asks again, then turn Klipp on.

macOS ties the permission to the app's signature. From 0.3.1, every version is signed with the same Klipp certificate, so the permission survives updates and reinstalls. Coming from 0.3.0 or earlier, you grant it once more.

### Where is my history stored?

In a SQLite file readable only by you: `~/Library/Application Support/klipp/` on macOS, `~/.local/share/klipp/` on Linux. Deleted entries are overwritten on disk, and logs never contain clipboard content. See [Configuration](docs/configuration.md).

## More

- [Linux notes](docs/linux.md): shortcuts on Wayland, input methods, pasting, troubleshooting.
- [Configuration](docs/configuration.md): files and `config.toml`.
- [Command line](docs/cli.md): the `klipp` command.
- [Development](docs/development.md): building, releasing, project layout.
- [Plan](docs/PLAN.md) (Vietnamese).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
