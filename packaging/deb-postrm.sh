#!/bin/sh
# Takes back the /dev/uinput access Klipp's udev rule gave once Klipp is
# removed. logind's ACL stays on the device node, so clear it, unless another
# rule (Steam's steam-devices, say) grants the same access. Udev events are not
# triggered here: udev keeps a device's earlier tags on "change" events, which
# would hand the access straight back. A reboot clears the rest.
set -e
case "$1" in
    remove|purge)
        if command -v udevadm >/dev/null 2>&1; then
            udevadm control --reload-rules 2>/dev/null || true
        fi
        others=$(grep -lsE 'uinput.*uaccess|uaccess.*uinput' /usr/lib/udev/rules.d/*.rules /etc/udev/rules.d/*.rules 2>/dev/null || true)
        if [ -z "$others" ] && command -v setfacl >/dev/null 2>&1 && [ -e /dev/uinput ]; then
            setfacl -b /dev/uinput 2>/dev/null || true
        fi
        ;;
esac
exit 0
