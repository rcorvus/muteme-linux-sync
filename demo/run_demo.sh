#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Robert Corvus
# SPDX-License-Identifier: GPL-3.0-or-later

# Hardware-free end-to-end demo of the daemon: the real muteme-linux-syncd binary
# driven by a fake extension (demo/fake_extension.py) over the real Unix socket.
# No MuteMe device and no Chrome required. A physical button press is simulated
# with SIGUSR1. Run:  cargo build && demo/run_demo.sh
set -uo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
# AF_UNIX paths must be < ~108 chars, so keep the socket short (XDG_RUNTIME_DIR).
SOCK="${XDG_RUNTIME_DIR:-/tmp}/mm-demo.sock"
BIN="$ROOT/target/debug/muteme-linux-syncd"

[ -x "$BIN" ] || { echo "daemon not built — run: (cd '$ROOT' && cargo build)"; exit 1; }

rm -f "$SOCK"
echo "=== starting daemon (MuteMe intentionally absent) ==="
MUTEME_SOCKET="$SOCK" "$BIN" &
DPID=$!

# Wait for the daemon to bind its socket.
for _ in $(seq 1 50); do [ -S "$SOCK" ] && break; sleep 0.1; done

python3 "$HERE/fake_extension.py" "$SOCK" "$DPID"

sleep 0.4
kill "$DPID" 2>/dev/null
wait "$DPID" 2>/dev/null
rm -f "$SOCK"
echo "=== daemon stopped ==="
