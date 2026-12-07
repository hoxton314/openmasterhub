#!/usr/bin/env bash
# Dump what a Linux host's USB-C ports see of their partner (power negotiation, identity, alt modes).
# Run it on the machine plugged into the Base's "DisplayPort" USB-C port (docs/HARDWARE.md).
# Usage: tools/typec-probe.sh [label]   -> prints a report; redirect it to a file to compare runs.
set -uo pipefail
echo "# typec-probe ${1:-} $(date -Is)"
[[ -d /sys/class/typec ]] || { echo "no /sys/class/typec (no UCSI/TCPM driver on this host)"; exit 1; }

show() { [[ -r $1 ]] && printf '%s: %s\n' "${1#/sys/class/typec/}" "$(tr '\n' ' ' <"$1")"; }

for port in /sys/class/typec/port[0-9]; do
    p=$(basename "$port")
    echo; echo "## $p"
    for f in data_role power_role power_operation_mode orientation usb_power_delivery_revision; do show "$port/$f"; done
    for a in "$port"/"$p".*; do [[ -d $a ]] && echo "own alt mode $(basename "$a"): svid=$(cat "$a/svid") active=$(cat "$a/active" 2>/dev/null)"; done

    partner=$port-partner
    [[ -d $partner ]] || { echo "partner: none"; continue; }
    echo "partner: present"
    for f in accessory_mode supports_usb_power_delivery usb_power_delivery_revision number_of_alternate_modes; do show "$partner/$f"; done
    if [[ -d $partner/identity ]]; then
        for f in "$partner"/identity/*; do show "$f"; done
    else
        echo "identity: none (no Discover Identity reply)"
    fi
    for a in "$partner"/"$p"-partner.*; do
        [[ -d $a ]] && echo "partner alt mode $(basename "$a"): svid=$(cat "$a/svid") vdo=$(cat "$a/vdo" 2>/dev/null) active=$(cat "$a/active" 2>/dev/null)"
    done
    for caps in sink-capabilities source-capabilities; do
        for pdo in "$partner"/usb_power_delivery/"$caps"/[0-9]*; do
            [[ -d $pdo ]] || continue
            fields=$(for f in "$pdo"/*; do [[ -f $f ]] && printf '%s=%s ' "$(basename "$f")" "$(cat "$f")"; done)
            echo "partner $caps $(basename "$pdo"): $fields"
        done
    done
done

echo; echo "## display connectors"
for c in /sys/class/drm/card*-*; do [[ -r $c/status ]] && echo "$(basename "$c") $(cat "$c/status")"; done

for psy in /sys/class/power_supply/ucsi-source-psy-*; do
    [[ -d $psy ]] || continue
    echo; echo "## $(basename "$psy")"
    for f in online usb_type voltage_now current_now current_max; do show "$psy/$f"; done
done
