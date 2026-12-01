#!/bin/sh
# Takes back the /dev/uinput access Klipp's udev rule gave once Klipp is
# removed. The ACL logind set stays on the device node until something clears
# it, so clear it, then let any other rule (Steam's, say) grant its own again.
set -e
case "$1" in
    remove|purge)
        if command -v setfacl >/dev/null 2>&1 && [ -e /dev/uinput ]; then
            setfacl -b /dev/uinput 2>/dev/null || true
        fi
        if command -v udevadm >/dev/null 2>&1; then
            udevadm control --reload-rules 2>/dev/null || true
            udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput 2>/dev/null || true
        fi
        ;;
esac
exit 0
