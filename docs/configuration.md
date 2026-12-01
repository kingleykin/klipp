# Configuration

Settings writes the config file for you. You can also edit it by hand while Klipp runs; Settings
reads it again before every change, so your edits are kept.

## Files

| | macOS | Linux |
|---|---|---|
| Config | `~/Library/Application Support/klipp/config.toml` | `~/.config/klipp/config.toml` |
| History | `~/Library/Application Support/klipp/history.sqlite3` | `~/.local/share/klipp/history.sqlite3` |

Set `KLIPP_HOME=/some/dir` to keep both in one directory instead (handy for testing).

## config.toml

```toml
[hotkeys]
toggle_history = "Cmd+Shift+V"        # "Super+Alt+V" on Linux
paste_plain_last = "Cmd+Alt+Shift+V"  # "" on Linux
pause_recording = ""                  # empty = no shortcut
clear_history = ""

[history]
max_items = 200          # unpinned entries to keep (1–10000); pinned ones never count
poll_interval_ms = 250   # 50–5000, applies after a restart

[privacy]
excluded_apps = ["com.apple.keychainaccess"]   # bundle ids (macOS) or window classes (Linux X11)

[general]
launch_at_login = false
auto_update = true       # check GitHub for new versions and install them
language = "auto"        # "auto" (the system's language), "en" or "vi"
```

Rules:

- Unknown keys are errors, so typos are caught instead of silently ignored.
- Shortcuts need at least one modifier. Letters, digits and Space need Ctrl or Cmd/Super, so a
  shortcut can never block typing.
- If the file has a problem, Klipp pauses recording and Settings refuses to overwrite it, so a
  typo can never make Klipp prune entries you meant to keep. Fix the file, then restart Klipp.
- On Wayland the desktop owns the shortcuts (see [linux.md](linux.md)); the `[hotkeys]` values are
  only offered to it as suggestions.
