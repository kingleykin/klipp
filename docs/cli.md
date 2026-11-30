# The `klipp` command

The `.deb` installs `klipp` in `/usr/bin`. On macOS it is inside the app, at
`/Applications/Klipp.app/Contents/MacOS/klipp`. The AppImage has no separate command: run
`Klipp_x.y.z_amd64.AppImage toggle` and so on.

```
klipp list | show ID | pin ID | unpin ID | delete ID | clear     the history
klipp toggle | open | close | settings | status                   the running app
klipp paste [ID] [--press]                                         copy an entry; --press also pastes it
klipp config path | show | init                                    the config file
klipp daemon                                                       record without the app
```

- `paste` only copies, unless you add `--press`, which also pastes into the frontmost app (from a
  terminal, that is the terminal). Without an ID it uses the newest entry.
- `toggle`, `open`, `close`, `settings` and `status` talk to the running app; `status` prints one
  line such as
  `recording=yes paused=no accessibility=no popup=closed shortcuts=Super+Shift+V problems=0`.
- `daemon` records the clipboard without the desktop app, for servers or minimal setups.

Examples:

```bash
klipp list | head          # the newest entries
klipp paste 42 --press     # paste entry 42 where you are typing
klipp toggle               # open or close the history (for a desktop shortcut)
```
