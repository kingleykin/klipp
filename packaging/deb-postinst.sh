#!/bin/sh
# Applies Klipp's udev rule (70-klipp-uinput.rules) right away, so the user at
# the computer can use /dev/uinput without logging out.
set -e
if command -v udevadm >/dev/null 2>&1; then
    modprobe uinput 2>/dev/null || true
    udevadm control --reload-rules 2>/dev/null || true
    udevadm trigger --subsystem-match=misc --sysname-match=uinput 2>/dev/null || true
fi
exit 0
