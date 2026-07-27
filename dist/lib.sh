#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Robert Corvus
# SPDX-License-Identifier: GPL-3.0-or-later

# Shared definitions for install.sh / uninstall.sh / test-install.sh.
# Sourced, never executed. Must have no side effects beyond setting variables
# and defining functions, so tests can source it repeatedly.

# --- identity -----------------------------------------------------------
# Pinned by the `key` field in extension/manifest.json.
#
# These constants are consumed by the scripts that source this file
# (install.sh, uninstall.sh, test-*.sh); shellcheck analyses lib.sh in
# isolation and cannot see those uses.
# shellcheck disable=SC2034
EXTENSION_ID="ijjjemgnacaohacdiopfjapjpbojaaoo"
NMH_NAME="io.github.rcorvus.muteme_linux_sync"
DAEMON_BIN="muteme-linux-syncd"
SHIM_BIN="muteme-linux-sync-shim"
UNIT_FILE="muteme-linux-syncd.service"
UDEV_RULE_FILE="60-muteme.rules"
# Root-level boot-time safety net that re-applies UDEV_RULE_FILE after a
# udev/systemd upgrade+reboot leaves the coldplugged MuteMe without its
# `uaccess` ACL. See dist/muteme-udev-retrigger.service for the full rationale.
RETRIGGER_UNIT_FILE="muteme-udev-retrigger.service"

# --- destinations -------------------------------------------------------
# Every path is overridable so the test harness can redirect the whole
# install into a throwaway tree. Defaults are the real locations.
# NOTE: the systemd unit (muteme-linux-syncd.service) hardcodes
# ExecStart=%h/.local/bin/muteme-linux-syncd, so overriding MUTEME_BIN_DIR
# here is supported for testing, but a real relocation would also need the
# unit file edited to match.
: "${MUTEME_BIN_DIR:=$HOME/.local/bin}"
: "${MUTEME_UNIT_DIR:=$HOME/.config/systemd/user}"
: "${MUTEME_UDEV_DIR:=/etc/udev/rules.d}"
: "${MUTEME_SYSTEM_UNIT_DIR:=/etc/systemd/system}"
: "${MUTEME_SOCKET:=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/muteme-linux-sync.sock}"
: "${DRY_RUN:=0}"

# Candidate Chromium-family native-messaging directories, newline separated.
: "${MUTEME_NMH_DIRS:=$HOME/.config/google-chrome/NativeMessagingHosts
$HOME/.config/chromium/NativeMessagingHosts
$HOME/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts
$HOME/.config/microsoft-edge/NativeMessagingHosts}"

# --- output -------------------------------------------------------------
log()  { printf '==> %s\n' "$*"; }
warn() { printf '!!  %s\n' "$*" >&2; }
die()  { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# Run a command, or just print it under --dry-run.
run() {
    if [ "$DRY_RUN" = "1" ]; then
        printf '    [dry-run] %s\n' "$*"
        return 0
    fi
    "$@"
}

# --- detection ----------------------------------------------------------
# Print each candidate native-messaging directory we should write to.
# A browser counts as present if its NativeMessagingHosts dir exists OR its
# config dir does — browsers create the latter; only native-host installers
# create the former, so requiring it would refuse a fresh Chrome install.
detect_browser_dirs() {
    local d
    while IFS= read -r d; do
        [ -n "$d" ] || continue
        if [ -d "$d" ] || [ -d "$(dirname "$d")" ]; then
            printf '%s\n' "$d"
        fi
    done <<<"$MUTEME_NMH_DIRS"
    return 0
}

detect_pkg_manager() {
    for m in apt-get dnf pacman zypper; do
        if command -v "$m" >/dev/null 2>&1; then printf '%s\n' "$m"; return 0; fi
    done
    printf 'unknown\n'
}

# The exact command that installs the build dependencies for hidapi.
pkg_install_hint() {
    case "$(detect_pkg_manager)" in
        apt-get) echo "sudo apt install -y pkg-config libudev-dev" ;;
        dnf)     echo "sudo dnf install -y pkgconf-pkg-config systemd-devel" ;;
        pacman)  echo "sudo pacman -S --needed pkgconf systemd-libs" ;;
        zypper)  echo "sudo zypper install -y pkg-config systemd-devel" ;;
        *)       echo "install the libudev development headers and pkg-config for your distro" ;;
    esac
}
