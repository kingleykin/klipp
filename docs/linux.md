# Klipp on Linux

Klipp runs on X11 and Wayland. Most of it works the same on both; shortcuts, pasting and
watching the clipboard differ, because Wayland does not let apps grab keys, press keys or read
the clipboard on their own.

Tested so far: X11 (Xvfb) and Wayland (headless Sway) in CI, and a real Ubuntu 26.04 with
GNOME 50 on Wayland. KDE Plasma and Hyprland are untested.

## Shortcut

Klipp opens with <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>. <kbd>Super</kbd>+<kbd>V</kbd> is left to the desktop (GNOME's
notification list, KDE's Klipper), <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> is paste in
terminals, and input methods let combinations with <kbd>Alt</kbd> through (see below). <kbd>Super</kbd>
and <kbd>Alt</kbd> sit side by side, so it is as easy to press as <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>.
Versions 0.2.1–0.3.1 used <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>, and an existing setup
keeps it: change it once in Settings → Shortcuts (on Wayland, **Change in System Settings…**).

- **X11:** Klipp registers the shortcut itself. Change it in Settings → Shortcuts.
- **Wayland** (GNOME 48+, KDE Plasma, Hyprland): apps cannot grab keys, so Klipp asks the desktop
  through the GlobalShortcuts portal. The first time, the desktop shows a dialog to confirm
  Klipp's shortcut (on GNOME, click **Add**). Change it later in Settings → Shortcuts → **Change
  in System Settings…**, which opens GNOME Settings → Apps → Klipp.
- **Desktops without that portal** (Sway, older GNOME): add a shortcut in your keyboard settings
  that runs `klipp toggle` (with the AppImage: `/path/to/Klipp.AppImage toggle`).

<img src="images/settings-linux.jpg" width="560" alt="Settings on Linux: shortcuts managed by the desktop">

## Input methods (Vietnamese and others)

With an input method (IBus, Fcitx; for Vietnamese, Bamboo or Unikey), GNOME on Wayland lets the
input method see keys before the desktop's shortcuts whenever a text field has focus. Some input
methods turn <kbd>Super</kbd> combinations into typed letters: ibus-unikey, for example, only
lets keys with <kbd>Ctrl</kbd> or <kbd>Alt</kbd> through, so <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> becomes an underlined,
unconfirmed "V" and the history does not open. Keys with <kbd>Ctrl</kbd> or <kbd>Alt</kbd> pass
through the Vietnamese input methods (Bamboo, Unikey), which is why <kbd>Ctrl</kbd>+<kbd>C</kbd> still copies and why
Klipp's default, <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>, works while you type.

If Klipp's shortcut uses <kbd>Super</kbd> without <kbd>Alt</kbd> or <kbd>Ctrl</kbd>:

- change it to <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> (Settings → Shortcuts → **Change in System Settings…**), or
- switch to your plain keyboard layout first (<kbd>Super</kbd>+<kbd>Space</kbd>).

Klipp's Settings window warns when it sees an input method and the shortcut uses <kbd>Super</kbd>
without <kbd>Alt</kbd> or <kbd>Ctrl</kbd>.

## Pasting for you

- **X11:** works out of the box (XTEST).
- **Wayland, from the `.deb`:** Klipp presses <kbd>Ctrl</kbd>+<kbd>V</kbd> with its own virtual
  keyboard (`/dev/uinput`), like ydotool but built in: nothing else to install, no daemon, no
  dialog. The `.deb` installs a udev rule (`/usr/lib/udev/rules.d/70-klipp-uinput.rules`) that lets
  the user at the computer use `/dev/uinput`, the same access Steam's `steam-devices` package gives
  game controllers.

  That access is not limited to Klipp: any program running as you can then create input devices
  (keyboards, mice) and so type or click anywhere, including password prompts and the lock screen.
  It does not let programs read your keystrokes (the `input` group does). The check is made when a
  device is opened, so a program that opened it while you were at the computer keeps it.

  To turn it off for good (an update would bring a deleted file back), mask the rule and reboot;
  Klipp then uses `wtype`/`ydotool` or the desktop's permission (below):

  ```bash
  sudo ln -s /dev/null /etc/udev/rules.d/70-klipp-uinput.rules
  sudo reboot
  ```

  Keys are sent by position, like ydotool. On GNOME, Klipp notices a layout that moves V (Dvorak,
  Bépo, Neo, Workman, Colemak-DH) and pastes through the desktop instead; on other desktops with
  such a layout, install `wtype` or mask the rule. Removing the `.deb` takes the access back; a
  reboot clears what is left.
- **Wayland, without access to `/dev/uinput`** (the AppImage, or the rule masked): Klipp presses
  <kbd>Ctrl</kbd>+<kbd>V</kbd> through the desktop's RemoteDesktop portal (GNOME, KDE). The first
  time you choose an entry, the desktop asks whether Klipp may control the keyboard; allow it once,
  and Klipp keeps the permission (a restore token in its data folder, readable only by you). GNOME
  calls this "remote desktop" and shows its indicator for a moment on each paste: nothing leaves
  your computer. If you refuse, Klipp copies the entry and you press <kbd>Ctrl</kbd>+<kbd>V</kbd>,
  until it restarts.
- **wtype or ydotool**, when they work, are used before the portal (`wtype` even before the virtual
  keyboard, as it types the right character on any layout): `wtype` on compositors with
  the virtual-keyboard protocol (Sway, Hyprland), [`ydotool`](https://github.com/ReimuNotMoe/ydotool)
  anywhere. ydotool needs its `ydotoold` service, which needs access to `/dev/uinput`; on Ubuntu
  the packaged service fails until your user is in the `input` group (`sudo usermod -aG input
  $USER`, then log in again). Klipp only uses ydotool when its daemon answers, so a broken one
  falls back instead of failing silently.

On Wayland the popup appears where the desktop places it, not next to the text caret.

## Watching the clipboard

Klipp uses XFixes on X11 and the data-control protocol on Wayland (KDE, wlroots compositors).
GNOME has no data-control protocol, so there Klipp falls back to XWayland and then to polling;
copies made in some Wayland-only apps may show up late or be missed.

Excluded apps (Settings → Privacy) only work on X11: on Wayland Klipp cannot see which app a
copy came from.

## Tray icon

The top-bar icon uses `libayatana-appindicator3`, which the `.deb` installs. GNOME shows it only
with the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/);
Ubuntu ships it turned on.

## Troubleshooting

- **`klipp status`** shows whether Klipp is recording, which shortcuts are bound and how many
  problems it has (the popup lists them).
- **Logs:** quit Klipp, then run `RUST_LOG=info klipp-app` in a terminal. On Wayland, each press of
  the shortcut logs `desktop shortcut pressed: toggle_history`. If a press logs nothing, the
  desktop did not send it: check the input method (above).
- **GNOME Overview:** shortcuts from apps do not work while the Overview (<kbd>Super</kbd>) is open.
- **Portal restarted:** after `systemctl --user restart xdg-desktop-portal`, restart Klipp too, or
  its shortcut stops until you do.
