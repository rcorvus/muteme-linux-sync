#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Robert Corvus
# SPDX-License-Identifier: GPL-3.0-or-later

# install.sh — install muteme-linux-sync on a Linux machine.
#
#   ./dist/install.sh              build from source and install
#   ./dist/install.sh --dry-run    print every action, change nothing
#
# Unlike the previous version this takes NO EXTENSION_ID: the extension's
# identity is pinned by the `key` field in extension/manifest.json, so the id
# is the same on every machine.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
# shellcheck source-path=SCRIPTDIR
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

SKIP_VERIFY=0
for arg in "$@"; do
    case "$arg" in
        --dry-run)     DRY_RUN=1 ;;
        --skip-verify) SKIP_VERIFY=1 ;;
        -h|--help)     sed -n '2,10p' "$0"; exit 0 ;;
        *)             die "unknown option: $arg (try --help)" ;;
    esac
done

# Set when acquire_binaries had to compile, so preflight knows whether the
# Rust toolchain and libudev headers are actually required.
NEEDS_BUILD=1

preflight() {
    log "Checking prerequisites"

    [ "$(uname -s)" = "Linux" ] || die "this installer only supports Linux"

    command -v systemctl >/dev/null 2>&1 \
        || die "systemctl not found; a systemd user session is required"
    systemctl --user show-environment >/dev/null 2>&1 \
        || die "no systemd user session (systemctl --user is not responding)"

    if [ "$NEEDS_BUILD" = "1" ]; then
        command -v cargo >/dev/null 2>&1 \
            || die "cargo not found; install the Rust toolchain from https://rustup.rs"
        command -v pkg-config >/dev/null 2>&1 \
            || die "pkg-config not found; run: $(pkg_install_hint)"
        pkg-config --exists libudev \
            || die "libudev development headers not found; run: $(pkg_install_hint)"
    fi

    command -v wpctl >/dev/null 2>&1 \
        || die "wpctl not found; PipeWire + WirePlumber are required for the OS-mute fallback"

    local dirs; dirs="$(detect_browser_dirs)" || true
    [ -n "$dirs" ] || die "no Chromium-family browser found. Looked for:
$MUTEME_NMH_DIRS"

    # Informational only — plenty of people install before plugging the device in.
    if lsusb 2>/dev/null | grep -qi '3603:0001'; then
        log "MuteMe detected on USB"
    else
        log "No MuteMe detected right now (fine — plug it in whenever)"
    fi
}

acquire_binaries() {
    # SEAM: once GitHub Releases exist, probe for a matching release asset and
    # set NEEDS_BUILD=0 — but that has to happen earlier in main(), before
    # preflight is called, since preflight uses NEEDS_BUILD to decide whether
    # the Rust toolchain and libudev headers are required. By the time
    # acquire_binaries runs, preflight has already made that call.
    log "Building release binaries"
    run cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml"
}

install_files() {
    log "Installing binaries to $MUTEME_BIN_DIR"
    run mkdir -p "$MUTEME_BIN_DIR"
    run install -m 755 "$REPO_ROOT/target/release/$DAEMON_BIN" "$MUTEME_BIN_DIR/$DAEMON_BIN"
    run install -m 755 "$REPO_ROOT/target/release/$SHIM_BIN"   "$MUTEME_BIN_DIR/$SHIM_BIN"

    log "Installing native-messaging manifests"
    local d
    while IFS= read -r d; do
        [ -n "$d" ] || continue
        log "  $d"
        run mkdir -p "$d"
        if [ "$DRY_RUN" = "1" ]; then
            printf '    [dry-run] write %s/%s.json\n' "$d" "$NMH_NAME"
        else
            local tmpl; tmpl="$(cat "$SCRIPT_DIR/$NMH_NAME.json")"
            # Parameter expansion, not sed: the replacement is a filesystem
            # path and must not be reinterpreted as a sed pattern (rules out
            # '&' and '#' corrupting the substitution). The replacement is
            # also quoted: bash 5.2+ treats an unquoted '&' in a
            # pattern-substitution replacement as "the matched text", so an
            # unquoted path containing '&' would come out corrupted even
            # though sed is not involved.
            printf '%s\n' "${tmpl//SHIM_PATH/"$MUTEME_BIN_DIR/$SHIM_BIN"}" >"$d/$NMH_NAME.json"
            chmod 644 "$d/$NMH_NAME.json"
        fi
    done < <(detect_browser_dirs)

    log "Installing systemd --user unit to $MUTEME_UNIT_DIR"
    run mkdir -p "$MUTEME_UNIT_DIR"
    run install -m 644 "$SCRIPT_DIR/$UNIT_FILE" "$MUTEME_UNIT_DIR/$UNIT_FILE"

    # Root is needed only here, and is asked for as late as possible so that
    # everything doable unprivileged is already done.
    log "Installing udev rule to $MUTEME_UDEV_DIR (needs sudo)"
    run sudo install -m 644 "$SCRIPT_DIR/$UDEV_RULE_FILE" "$MUTEME_UDEV_DIR/$UDEV_RULE_FILE"
    run sudo udevadm control --reload
    run sudo udevadm trigger

    # Boot-time safety net: the `udevadm trigger` above fixes the CURRENT boot;
    # this system oneshot re-applies the rule on every FUTURE boot, closing the
    # window where a post-upgrade udevd coldplugs the MuteMe without the rule
    # (which leaves /dev/hidrawN root:root 0600 and the button dead). Enabled,
    # not started: the trigger above already covers now.
    log "Installing udev-retrigger service to $MUTEME_SYSTEM_UNIT_DIR (needs sudo)"
    run sudo install -m 644 "$SCRIPT_DIR/$RETRIGGER_UNIT_FILE" "$MUTEME_SYSTEM_UNIT_DIR/$RETRIGGER_UNIT_FILE"
    run sudo systemctl daemon-reload
    run sudo systemctl enable "$RETRIGGER_UNIT_FILE"

    log "Starting the service"
    run systemctl --user daemon-reload
    run systemctl --user enable --now "$UNIT_FILE"
}

verify() {
    log "Verifying the install"
    local problems=0

    for b in "$DAEMON_BIN" "$SHIM_BIN"; do
        if [ -x "$MUTEME_BIN_DIR/$b" ]; then
            log "  ok: $MUTEME_BIN_DIR/$b"
        else
            warn "missing or not executable: $MUTEME_BIN_DIR/$b"; problems=$((problems+1))
        fi
    done

    if systemctl --user is-active --quiet "$UNIT_FILE"; then
        log "  ok: $UNIT_FILE is active"
    else
        warn "$UNIT_FILE is not active. Try: systemctl --user status $UNIT_FILE"
        problems=$((problems+1))
    fi

    # Type=simple means `systemctl --user enable --now` returns at fork/exec,
    # before the daemon has bound its socket. Poll for up to 5s rather than
    # racing it.
    local waited=0
    while [ ! -S "$MUTEME_SOCKET" ] && [ "$waited" -lt 20 ]; do
        sleep 0.25; waited=$((waited+1))
    done
    if [ -S "$MUTEME_SOCKET" ]; then
        log "  ok: socket $MUTEME_SOCKET"
    else
        warn "socket not found at $MUTEME_SOCKET after 5s"; problems=$((problems+1))
    fi

    local d f
    while IFS= read -r d; do
        [ -n "$d" ] || continue
        f="$d/$NMH_NAME.json"
        if [ ! -f "$f" ]; then
            warn "native-messaging manifest missing: $f"; problems=$((problems+1)); continue
        fi
        if ! grep -q "chrome-extension://$EXTENSION_ID/" "$f"; then
            warn "$f does not name the pinned extension id $EXTENSION_ID"; problems=$((problems+1))
        else
            # Check the shim path recorded INSIDE the manifest, not an
            # assumed location — MUTEME_BIN_DIR may have been overridden and
            # install_files() writes whatever it resolved into the manifest.
            local shim_path
            shim_path="$(grep '"path"' "$f" | sed -E 's/.*"path"[[:space:]]*:[[:space:]]*"([^"]*)".*/\1/')" || true
            if [ -z "$shim_path" ]; then
                warn "$f: could not extract the shim path from the manifest"; problems=$((problems+1))
            elif [ ! -x "$shim_path" ]; then
                warn "$f points at a shim that is not executable: $shim_path"; problems=$((problems+1))
            else
                log "  ok: $f"
            fi
        fi
    done < <(detect_browser_dirs)

    # Device trouble is a warning, never a failure: the user may not have
    # plugged the button in yet, which is a perfectly normal state.
    if journalctl --user -u "$UNIT_FILE" -n 20 --no-pager 2>/dev/null \
         | grep -q "failed to open HID device"; then
        warn "the daemon cannot open the MuteMe yet (unplugged? try replugging it)"
    fi

    [ "$problems" -eq 0 ] || die "$problems problem(s) found above"
    log "Verification passed"
}

main() {
    preflight
    acquire_binaries
    install_files
    if [ "$SKIP_VERIFY" = "1" ] || [ "$DRY_RUN" = "1" ]; then
        log "Skipping verification"
    else
        verify
    fi

    cat <<EOF

==> Installed.

Two things only you can do:

  1. Load the extension:
       chrome://extensions  ->  Developer mode  ->  Load unpacked
       $REPO_ROOT/extension
     It will always get the id $EXTENSION_ID.

  2. If a Teams or Zoom tab is already open, reload it (Ctrl+R). Chrome does
     not inject a content script into a tab that was open beforehand.

To remove everything later:  $SCRIPT_DIR/uninstall.sh
EOF
}

main
