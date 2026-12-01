#!/bin/sh
# Takes back the /dev/uinput access Klipp's udev rule gave, once it is removed.
set -e
if command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules 2>/dev/null || true
    udevadm trigger --subsystem-match=misc --sysname-match=uinput 2>/dev/null || true
fi
exit 0
