#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Robert Corvus
# SPDX-License-Identifier: GPL-3.0-or-later

# uninstall.sh — remove muteme-linux-sync.
#
#   ./dist/uninstall.sh            remove everything
#   ./dist/uninstall.sh --dry-run  print every action, change nothing
#
# Safe to run twice, and on a machine where nothing was ever installed.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source-path=SCRIPTDIR
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

for arg in "$@"; do
    case "$arg" in
        --dry-run) DRY_RUN=1 ;;
        -h|--help) sed -n '2,7p' "$0"; exit 0 ;;
        *)         die "unknown option: $arg (try --help)" ;;
    esac
done

# STEP 1, deliberately first. If the daemon is holding a PipeWire mute when we
# remove it, the user is left silent with no button to unmute and no obvious
# cause. Doing this before any teardown means a later failure still leaves a
# working microphone.
unmute_microphone() {
    command -v wpctl >/dev/null 2>&1 || return 0
    local state=""
    state="$(wpctl get-volume @DEFAULT_AUDIO_SOURCE@ 2>/dev/null)" || state="UNKNOWN"
    # If we cannot read the state, unmute anyway: leaving a mute in place that
    # the daemon may have set is far worse than a redundant unmute.
    if [ "$state" = "UNKNOWN" ] || printf '%s' "$state" | grep -q '\[MUTED\]'; then
        log "Unmuting your microphone, because the button that would have"
        log "unmuted it is being removed."
        run wpctl set-mute @DEFAULT_AUDIO_SOURCE@ 0 \
            || warn "could not unmute the microphone; continuing with removal anyway"
    fi
}

stop_service() {
    if systemctl --user list-unit-files "$UNIT_FILE" >/dev/null 2>&1; then
        log "Stopping and disabling $UNIT_FILE"
        run systemctl --user disable --now "$UNIT_FILE" || true
    fi
}

remove_nmh_manifests() {
    local d f removed=0
    while IFS= read -r d; do
        [ -n "$d" ] || continue
        f="$d/$NMH_NAME.json"
        if [ -f "$f" ]; then log "Removing $f"; run rm -f "$f"; removed=$((removed+1)); fi
    done < <(detect_browser_dirs)
    [ "$removed" -gt 0 ] || log "No native-messaging manifests to remove"
}

remove_binaries() {
    local b
    for b in "$DAEMON_BIN" "$SHIM_BIN"; do
        if [ -e "$MUTEME_BIN_DIR/$b" ]; then
            log "Removing $MUTEME_BIN_DIR/$b"; run rm -f "$MUTEME_BIN_DIR/$b"
        fi
    done
}

remove_unit_and_socket() {
    if [ -e "$MUTEME_UNIT_DIR/$UNIT_FILE" ]; then
        log "Removing $MUTEME_UNIT_DIR/$UNIT_FILE"
        run rm -f "$MUTEME_UNIT_DIR/$UNIT_FILE"
        run systemctl --user daemon-reload || true
        run systemctl --user reset-failed || true
    fi
    [ -S "$MUTEME_SOCKET" ] && { log "Removing stale socket $MUTEME_SOCKET"; run rm -f "$MUTEME_SOCKET"; }
    return 0
}

# Another MuteMe project may share this rule file — its name is not namespaced.
# Removing it would silently break that other install.
other_muteme_install_present() {
    local f
    for f in "$MUTEME_BIN_DIR"/muteme-*syncd "$MUTEME_BIN_DIR"/muteme-*-syncd; do
        [ -e "$f" ] || continue
        [ "$(basename "$f")" = "$DAEMON_BIN" ] && continue
        return 0
    done
    for f in "$MUTEME_UNIT_DIR"/muteme-*.service; do
        [ -e "$f" ] || continue
        [ "$(basename "$f")" = "$UNIT_FILE" ] && continue
        return 0
    done
    return 1
}

remove_udev_rule() {
    local rule="$MUTEME_UDEV_DIR/$UDEV_RULE_FILE"
    [ -e "$rule" ] || { log "No udev rule to remove"; return 0; }

    if other_muteme_install_present; then
        warn "Leaving $rule in place: another MuteMe install still uses it."
        warn "Remove it yourself with: sudo rm $rule"
        return 0
    fi

    log "Removing $rule (needs sudo)"
    if run sudo rm -f "$rule"; then
        run sudo udevadm control --reload || true
    else
        warn "Could not remove $rule (no sudo?). Everything else was removed."
        warn "To finish: sudo rm $rule && sudo udevadm control --reload"
    fi
    return 0
}

# The retrigger service re-applies the shared udev rule, so it benefits any
# MuteMe install; leave it if another one is still present (same reasoning as
# remove_udev_rule).
remove_retrigger_service() {
    local unit="$MUTEME_SYSTEM_UNIT_DIR/$RETRIGGER_UNIT_FILE"
    [ -e "$unit" ] || { log "No udev-retrigger service to remove"; return 0; }

    if other_muteme_install_present; then
        warn "Leaving $unit in place: another MuteMe install still benefits from it."
        warn "Remove it yourself with: sudo systemctl disable --now $RETRIGGER_UNIT_FILE && sudo rm $unit"
        return 0
    fi

    log "Removing $unit (needs sudo)"
    run sudo systemctl disable "$RETRIGGER_UNIT_FILE" || true
    if run sudo rm -f "$unit"; then
        run sudo systemctl daemon-reload || true
    else
        warn "Could not remove $unit (no sudo?). Everything else was removed."
        warn "To finish: sudo systemctl disable --now $RETRIGGER_UNIT_FILE && sudo rm $unit"
    fi
    return 0
}

main() {
    unmute_microphone
    stop_service
    remove_nmh_manifests
    remove_binaries
    remove_unit_and_socket
    remove_retrigger_service
    remove_udev_rule

    cat <<EOF

==> Uninstalled.

One thing this script cannot do for you: remove the browser extension.
  chrome://extensions  ->  MuteMe Meeting Sync  ->  Remove

Your source tree was not touched.
EOF
}

main
