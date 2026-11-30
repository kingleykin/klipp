# Klipp on Linux

Klipp runs on X11 and Wayland. Most of it works the same on both; shortcuts, pasting and
watching the clipboard differ, because Wayland does not let apps grab keys, press keys or read
the clipboard on their own.

Tested so far: X11 (Xvfb) and Wayland (headless Sway) in CI, and a real Ubuntu 26.04 with
GNOME 50 on Wayland. KDE Plasma and Hyprland are untested.

## Shortcut

Klipp opens with <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>. <kbd>Super</kbd>+<kbd>V</kbd> is
left to the desktop (GNOME's notification list, KDE's Klipper), and
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> is paste in terminals.

- **X11:** Klipp registers the shortcut itself. Change it in Settings → Shortcuts.
- **Wayland** (GNOME 48+, KDE Plasma, Hyprland): apps cannot grab keys, so Klipp asks the desktop
  through the GlobalShortcuts portal. The first time, the desktop shows a dialog to confirm
  Klipp's shortcut (on GNOME, click **Add**). Change it later in Settings → Shortcuts → **Change
  in System Settings…**, which opens GNOME Settings → Apps → Klipp.
- **Desktops without that portal** (Sway, older GNOME): add a shortcut in your keyboard settings
  that runs `klipp toggle` (with the AppImage: `/path/to/Klipp.AppImage toggle`).

<img src="images/settings-linux.jpg" width="560" alt="Settings on Linux: shortcuts managed by the desktop, and a warning that the input method may catch Super+Shift+V">

## Input methods (Vietnamese and others)

With an input method (IBus, Fcitx; for Vietnamese, Bamboo or Unikey), GNOME on Wayland lets the
input method see keys before the desktop's shortcuts whenever a text field has focus. Some input
methods, Vietnamese ones among them, then turn <kbd>Super</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> into
an underlined, unconfirmed "V", and the history does not open.

- Switch to your plain keyboard layout first (<kbd>Super</kbd>+<kbd>Space</kbd>), or
- give Klipp a shortcut with <kbd>Ctrl</kbd> or <kbd>Alt</kbd> in GNOME Settings → Apps → Klipp.

Klipp's Settings window shows a warning when it sees an input method.

## Pasting for you

- **X11:** works out of the box (XTEST).
- **Wayland:** install `wtype` (Sway, Hyprland and other wlroots compositors) or
  [`ydotool`](https://github.com/ReimuNotMoe/ydotool) with its `ydotoold` service running (any
  compositor, including GNOME and KDE). Without either, choosing an entry copies it and you press
  <kbd>Ctrl</kbd>+<kbd>V</kbd>.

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
