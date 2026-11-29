# Klipp

Clipboard history for macOS and Linux, in the spirit of Windows' <kbd>Win</kbd>+<kbd>V</kbd>.
Written in Rust, with a [Tauri](https://tauri.app) window.

> **Status: early development (milestone 2 of 5).** On macOS, Klipp lives in the menu bar,
> records clipboard history and opens a history popup with a global shortcut; choosing an
> entry pastes it. The shortcut settings screen is next. See [docs/PLAN.md](docs/PLAN.md).

## Shortcuts

| | macOS | Linux |
|---|---|---|
| Open or close the history popup | <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> | <kbd>Super</kbd>+<kbd>V</kbd> |
| Paste the newest entry as plain text | <kbd>⌘</kbd><kbd>⌥</kbd><kbd>⇧</kbd><kbd>V</kbd> | <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> |

In the popup: type to search; <kbd>↵</kbd> or a click pastes; <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd>
(<kbd>Ctrl</kbd>+<kbd>1</kbd>–<kbd>9</kbd> on Linux) pastes that entry; <kbd>⌘</kbd><kbd>↵</kbd> only
copies; <kbd>↑</kbd><kbd>↓</kbd> move; <kbd>P</kbd> pins; <kbd>⌘</kbd><kbd>⌫</kbd> removes;
<kbd>esc</kbd> closes. The popup opens next to the text caret when the app you are typing in
reports it, otherwise next to the pointer.

Shortcuts are set in `config.toml` for now; a settings screen comes in milestone 3.

### macOS permission

To press <kbd>⌘</kbd><kbd>V</kbd> for you and to find the text caret, Klipp needs
**System Settings → Privacy & Security → Accessibility**. Without it, choosing an entry copies it
and you press <kbd>⌘</kbd><kbd>V</kbd> yourself; the popup explains this and has a button that
opens the right settings page.

## What works today

- Menu-bar app (no Dock icon) with Show History, Pause Recording and Quit.
- Global shortcuts from `config.toml`; problems (a shortcut taken by another app, a duplicate)
  are shown in the popup instead of failing silently.
- History popup in Apple's Liquid Glass style, with paste on select (macOS).
- Records copied text in the background on macOS.
- Linux support is **experimental and untested**: it polls through `arboard` (X11, or Wayland
  compositors with the data-control protocol such as KDE and wlroots). GNOME on Wayland may not work.
- Never records content that password managers mark as concealed or transient (macOS only for now;
  on Linux, text copied from a password manager **is** recorded until milestone 4).
- De-duplicates: copying something already in the history moves it to the top.
- Keeps the newest 200 unpinned entries by default; pinned entries are never pruned.
- Search is case-insensitive, including Vietnamese and other non-ASCII text.
- `klipp` command-line tool:
  - history: `list`, `show`, `pin`, `unpin`, `delete`, `clear`, `config`, and `daemon` to record
    without the app;
  - the running app: `toggle`, `open`, `close`, `paste [id]`, `status`. `paste` only copies unless
    you add `--press`, which presses ⌘V in the frontmost app (from a terminal, that is the terminal).
    On Wayland, where apps cannot register global shortcuts, bind `klipp toggle` to a key in your
    desktop's settings.

## Privacy

Clipboard history can contain secrets, so:

- the database and its directory are created readable by your user only (0600 / 0700);
- deleted entries are overwritten on disk (`secure_delete`) and flushed out of the write-ahead log;
- if the config file has a problem, recording pauses instead of falling back to defaults, so a typo
  can never make Klipp prune entries you meant to keep.

## Build and run

You need Rust 1.89 or newer. On Linux, also install the
[Tauri system dependencies](https://v2.tauri.app/start/prerequisites/#linux).

```bash
cargo build --workspace
cargo run -p klipp-app          # the desktop app
cargo run -p klipp-cli -- list  # the CLI (binary name: klipp)
```

On macOS, `scripts/bundle_macos.sh` builds `target/release/Klipp.app` (ad-hoc signed, so macOS
asks for the Accessibility permission again after every rebuild).

Set `KLIPP_HOME=/some/dir` to keep the config and database in one directory while developing.

## Files

| | macOS | Linux |
|---|---|---|
| Config | `~/Library/Application Support/klipp/config.toml` | `~/.config/klipp/config.toml` |
| History | `~/Library/Application Support/klipp/history.sqlite3` | `~/.local/share/klipp/history.sqlite3` |

Run `klipp config init` to write the default config, and `klipp config show` to check it.

```toml
[hotkeys]
toggle_history = "Cmd+Shift+V"      # "Super+V" on Linux
paste_plain_last = "Cmd+Alt+Shift+V"
pause_recording = ""                 # empty = no shortcut
clear_history = ""

[history]
max_items = 200          # unpinned entries to keep (1–10000); pinned ones never count
poll_interval_ms = 250   # 50–5000
```

Unknown keys are errors, so typos are caught instead of silently ignored. Shortcuts need at least
one modifier; letters, digits and Space need Ctrl or Cmd/Super so they cannot block typing.

## Project layout

```
crates/klipp-core      config, hotkey parsing, SQLite history store (no OS code)
crates/klipp-platform  clipboard access per OS
crates/klipp-cli       the `klipp` command
app/                   Tauri desktop app (Rust + plain HTML/JS UI in app/ui)
```

## Tiếng Việt

Klipp là công cụ lịch sử clipboard cho macOS và Linux, giống <kbd>Win</kbd>+<kbd>V</kbd> trên Windows.
Kế hoạch chi tiết bằng tiếng Việt nằm ở [docs/PLAN.md](docs/PLAN.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
