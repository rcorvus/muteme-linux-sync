#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Robert Corvus
# SPDX-License-Identifier: GPL-3.0-or-later

# Unit tests for dist/lib.sh. Runs anywhere; touches nothing outside $TMPDIR.
# shellcheck source-path=SCRIPTDIR
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fails=0
check() { # check <label> <expected> <actual>
  if [ "$2" = "$3" ]; then echo "ok   - $1"; else echo "FAIL - $1: expected [$2] got [$3]"; fails=$((fails+1)); fi
}

HOME="$(mktemp -d)"; export HOME
source "$HERE/lib.sh"

check "extension id is pinned" "ijjjemgnacaohacdiopfjapjpbojaaoo" "$EXTENSION_ID"
check "bin dir defaults under HOME" "$HOME/.local/bin" "$MUTEME_BIN_DIR"
check "unit dir defaults under HOME" "$HOME/.config/systemd/user" "$MUTEME_UNIT_DIR"
check "udev dir defaults to system" "/etc/udev/rules.d" "$MUTEME_UDEV_DIR"

# Overrides win.
( MUTEME_BIN_DIR=/tmp/xyz; export MUTEME_BIN_DIR
  source "$HERE/lib.sh"
  check "override respected" "/tmp/xyz" "$MUTEME_BIN_DIR" ) || true

# Browser detection finds only dirs that exist.
mkdir -p "$HOME/.config/google-chrome/NativeMessagingHosts" \
         "$HOME/.config/chromium/NativeMessagingHosts"
found="$(detect_browser_dirs | sort | tr '\n' ' ')"
check "detects the two present browsers" \
  "$HOME/.config/chromium/NativeMessagingHosts $HOME/.config/google-chrome/NativeMessagingHosts " \
  "$found"

# dry-run: run() must not execute.
probe="$HOME/probe"
DRY_RUN=1 run touch "$probe"
check "dry-run does not execute" "absent" "$([ -e "$probe" ] && echo present || echo absent)"
DRY_RUN=0 run touch "$probe"
check "wet run executes" "present" "$([ -e "$probe" ] && echo present || echo absent)"

# Package hint mentions the udev dev package.
hint="$(pkg_install_hint)"
case "$hint" in *udev*|*systemd-devel*) echo "ok   - hint mentions a udev package";; *) echo "FAIL - hint: $hint"; fails=$((fails+1));; esac

echo
if [ "$fails" -eq 0 ]; then
  echo "ALL PASS"
else
  echo "$fails FAILURE(S)"
  exit 1
fi
