#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Robert Corvus
# SPDX-License-Identifier: GPL-3.0-or-later

# test-install.sh — full install -> verify -> uninstall -> install round trip
# against a throwaway HOME, with sudo/systemctl/wpctl/cargo replaced by stubs
# that RECORD what they were asked to do. Touches nothing outside $TMPDIR.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fails=0
check()   { if [ "$2" = "$3" ]; then echo "ok   - $1"; else echo "FAIL - $1: expected [$2] got [$3]"; fails=$((fails+1)); fi; }
present() { [ -e "$1" ] && echo present || echo absent; }
check_cmd() { # check_cmd <label> <command...> — asserts the command succeeds
  if "${@:2}"; then echo "ok   - $1"; else echo "FAIL - $1"; fails=$((fails+1)); fi
}

command -v python3 >/dev/null 2>&1 \
  || { echo "FAIL - python3 not found in PATH; the systemctl stub uses it to fabricate the daemon socket that install.sh's verify() checks for, so the whole harness depends on it being present"; exit 1; }

SANDBOX="$(mktemp -d)"
trap 'rm -rf "$SANDBOX"' EXIT
export HOME="$SANDBOX/home"
STUBS="$SANDBOX/stubs"
CALLS="$SANDBOX/calls.log"
mkdir -p "$HOME" "$STUBS"
: >"$CALLS"

# --- stubs --------------------------------------------------------------
# Each records its argv then succeeds. systemctl fakes just enough state for
# install.sh's verify() to pass; wpctl reports a MUTED mic so we can prove
# uninstall unmutes it.
make_stub() { printf '#!/usr/bin/env bash\necho "%s $*" >>"%s"\n%s\n' "$1" "$CALLS" "$2" >"$STUBS/$1"; chmod +x "$STUBS/$1"; }

cat >"$STUBS/systemctl" <<EOF
#!/usr/bin/env bash
echo "systemctl \$*" >>"$CALLS"
case "\$*" in
  *"show-environment"*) exit 0 ;;
  *"is-active"*)        [ -e "$SANDBOX/service-enabled" ] && exit 0 || exit 3 ;;
  *"enable --now"*)     touch "$SANDBOX/service-enabled"
                         # Nothing here actually runs the daemon, so fabricate
                         # the AF_UNIX socket a real start would leave behind —
                         # install.sh's verify() requires it. Left in place
                         # afterwards (never removed here) so uninstall.sh's
                         # own stale-socket cleanup gets genuinely exercised.
                         rm -f "$SANDBOX/muteme.sock"
                         python3 -c "import socket; socket.socket(socket.AF_UNIX).bind('$SANDBOX/muteme.sock')" 2>/dev/null
                         exit 0 ;;
  *"disable --now"*)    rm -f "$SANDBOX/service-enabled"; exit 0 ;;
  *"list-unit-files"*)  exit 0 ;;
  *) exit 0 ;;
esac
EOF
chmod +x "$STUBS/systemctl"

cat >"$STUBS/wpctl" <<EOF
#!/usr/bin/env bash
echo "wpctl \$*" >>"$CALLS"
case "\$*" in
  "get-volume"*) echo "Volume: 0.67 [MUTED]" ;;
esac
exit 0
EOF
chmod +x "$STUBS/wpctl"

# cargo does nothing: the harness pre-stages the "built" binaries where a real
# build would have left them (see STAGE below).
cat >"$STUBS/cargo" <<EOF
#!/usr/bin/env bash
echo "cargo \$*" >>"$CALLS"
exit 0
EOF
chmod +x "$STUBS/cargo"

# sudo records the call then runs the command verbatim — NO shift. The command
# is already \$1 onwards (`sudo install -m 644 …`), so shifting would drop
# `install` and execute its flags as a program.
make_stub sudo    'exec "$@"'
make_stub udevadm 'exit 0'
make_stub lsusb   'exit 0'
make_stub journalctl 'exit 0'
make_stub pkg-config 'exit 0'

export PATH="$STUBS:$PATH"

# Redirect every destination into the sandbox.
export MUTEME_BIN_DIR="$HOME/.local/bin"
export MUTEME_UNIT_DIR="$HOME/.config/systemd/user"
export MUTEME_UDEV_DIR="$SANDBOX/udev"
export MUTEME_SYSTEM_UNIT_DIR="$SANDBOX/system-units"
export MUTEME_SOCKET="$SANDBOX/muteme.sock"
# Regression coverage for the detect_browser_dirs() bug (dist/lib.sh, Fix 1 +
# Fix 2 in the installer review): real browsers create their own config dir
# but NOT its NativeMessagingHosts subdirectory — only a native-host
# installer creates that. So this candidate gets ONLY its parent config dir
# created below, never the NMH dir itself, simulating a fresh Chrome-family
# install. It is listed LAST because the old buggy detect_browser_dirs()
# returned the exit status of its last `[ -d "$d" ]` test (no explicit
# `return 0`), and under install.sh's `set -e` that silently killed the
# entire install unless the LAST candidate happened to already exist.
FRESH_BROWSER_CONFIG="$HOME/.config/BraveSoftware/Brave-Browser"
FRESH_BROWSER_NMH="$FRESH_BROWSER_CONFIG/NativeMessagingHosts"
export MUTEME_NMH_DIRS="$HOME/.config/google-chrome/NativeMessagingHosts
$HOME/.config/chromium/NativeMessagingHosts
$FRESH_BROWSER_NMH"
mkdir -p "$MUTEME_UDEV_DIR" "$MUTEME_SYSTEM_UNIT_DIR" \
         "$HOME/.config/google-chrome/NativeMessagingHosts" \
         "$HOME/.config/chromium/NativeMessagingHosts"
mkdir -p "$FRESH_BROWSER_CONFIG"

# install.sh copies binaries from REPO_ROOT/target/release; point that at the
# sandbox by staging fake artifacts where the real build would have left them.
STAGE="$SANDBOX/repo"
mkdir -p "$STAGE/dist" "$STAGE/target/release"
cp "$HERE"/lib.sh "$HERE"/install.sh "$HERE"/uninstall.sh "$STAGE/dist/"
cp "$HERE"/muteme-linux-syncd.service "$HERE"/60-muteme.rules \
   "$HERE"/muteme-udev-retrigger.service \
   "$HERE"/io.github.rcorvus.muteme_linux_sync.json "$STAGE/dist/"
printf '#!/bin/true\n' >"$STAGE/target/release/muteme-linux-syncd"
printf '#!/bin/true\n' >"$STAGE/target/release/muteme-linux-sync-shim"
chmod +x "$STAGE/target/release/"*

NMH_A="$HOME/.config/google-chrome/NativeMessagingHosts/io.github.rcorvus.muteme_linux_sync.json"
NMH_B="$HOME/.config/chromium/NativeMessagingHosts/io.github.rcorvus.muteme_linux_sync.json"
NMH_FRESH="$FRESH_BROWSER_NMH/io.github.rcorvus.muteme_linux_sync.json"

echo "### install (1st)"
bash "$STAGE/dist/install.sh" >"$SANDBOX/install1.log" 2>&1
check "install exits 0"            "0"       "$?"
check "daemon installed"           "present" "$(present "$MUTEME_BIN_DIR/muteme-linux-syncd")"
check "shim installed"             "present" "$(present "$MUTEME_BIN_DIR/muteme-linux-sync-shim")"
check "unit installed"             "present" "$(present "$MUTEME_UNIT_DIR/muteme-linux-syncd.service")"
check "udev rule installed"        "present" "$(present "$MUTEME_UDEV_DIR/60-muteme.rules")"
check "retrigger service installed" "present" "$(present "$MUTEME_SYSTEM_UNIT_DIR/muteme-udev-retrigger.service")"
check "chrome manifest written"    "present" "$(present "$NMH_A")"
check "chromium manifest written"  "present" "$(present "$NMH_B")"
# Fix 1 + Fix 2 regression: a browser whose config dir exists but whose
# NativeMessagingHosts subdir did NOT exist before install must still get a
# manifest (see the FRESH_BROWSER_CONFIG setup above). Against the old
# detect_browser_dirs() this candidate being last in the list made the whole
# install die during preflight, so install1.log would show only "Checking
# prerequisites" and every check above would also read absent.
check "fresh-browser manifest written" "present" "$(present "$NMH_FRESH")"
check_cmd "manifest names the pinned id" \
  grep -q "ijjjemgnacaohacdiopfjapjpbojaaoo" "$NMH_A"
grep -q "SHIM_PATH" "$NMH_A" \
  && { echo "FAIL - SHIM_PATH placeholder not substituted"; fails=$((fails+1)); } \
  || echo "ok   - SHIM_PATH placeholder substituted"
check_cmd "manifest path points at the MUTEME_BIN_DIR shim" \
  grep -qF "\"path\": \"$MUTEME_BIN_DIR/muteme-linux-sync-shim\"" "$NMH_A"

# Sorted snapshot of every path install touched, to compare against a second
# run below (Fix 8d: idempotency must mean the same set of paths exists
# afterward, not just that the exit code was 0 both times). This is a path
# listing only — `find | sort` does not inspect file content, so it would not
# catch a second install silently rewriting a file's contents.
TREE1="$(find "$HOME" "$MUTEME_UDEV_DIR" "$MUTEME_SYSTEM_UNIT_DIR" | sort)"

echo "### install (2nd, idempotency)"
bash "$STAGE/dist/install.sh" >"$SANDBOX/install2.log" 2>&1
check "second install exits 0" "0" "$?"
TREE2="$(find "$HOME" "$MUTEME_UDEV_DIR" "$MUTEME_SYSTEM_UNIT_DIR" | sort)"
check "idempotent install: sandbox tree unchanged" "$TREE1" "$TREE2"

echo "### verify() rejects a manifest naming the wrong extension id"
# Corrupt the SOURCE template, not an already-installed manifest: install.sh
# always rewrites every manifest from the template on each run, so corrupting
# an installed copy would just get silently repaired by the next install
# before verify() ever saw it. Corrupting the template makes install.sh
# faithfully (re)install a wrong-id manifest everywhere, so verify()'s check
# against the pinned $EXTENSION_ID from lib.sh must catch it.
NMH_TEMPLATE="$STAGE/dist/io.github.rcorvus.muteme_linux_sync.json"
cp "$NMH_TEMPLATE" "$NMH_TEMPLATE.orig"
sed -i 's/ijjjemgnacaohacdiopfjapjpbojaaoo/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/' "$NMH_TEMPLATE"
bash "$STAGE/dist/install.sh" >"$SANDBOX/install-badid.log" 2>&1
badid_exit=$?
if [ "$badid_exit" -ne 0 ]; then
  echo "ok   - install exits non-zero when the manifest names the wrong extension id"
else
  echo "FAIL - install exited 0 despite a wrong-id manifest"; fails=$((fails+1))
fi
check_cmd "verify() reported the extension id mismatch" \
  grep -q "does not name the pinned extension id" "$SANDBOX/install-badid.log"
mv "$NMH_TEMPLATE.orig" "$NMH_TEMPLATE"

echo "### uninstall"
: >"$CALLS"
bash "$STAGE/dist/uninstall.sh" >"$SANDBOX/uninstall.log" 2>&1
check "uninstall exits 0"          "0"      "$?"
check "daemon removed"             "absent" "$(present "$MUTEME_BIN_DIR/muteme-linux-syncd")"
check "shim removed"               "absent" "$(present "$MUTEME_BIN_DIR/muteme-linux-sync-shim")"
check "unit removed"               "absent" "$(present "$MUTEME_UNIT_DIR/muteme-linux-syncd.service")"
check "chrome manifest removed"    "absent" "$(present "$NMH_A")"
check "chromium manifest removed"  "absent" "$(present "$NMH_B")"
check "udev rule removed"          "absent" "$(present "$MUTEME_UDEV_DIR/60-muteme.rules")"
check "retrigger service removed"  "absent" "$(present "$MUTEME_SYSTEM_UNIT_DIR/muteme-udev-retrigger.service")"
check_cmd "uninstall unmuted the microphone" \
  grep -q "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ 0" "$CALLS"

echo "### uninstall again (idempotency on a clean machine)"
bash "$STAGE/dist/uninstall.sh" >"$SANDBOX/uninstall2.log" 2>&1
check "second uninstall exits 0" "0" "$?"

echo "### uninstall leaves the shared udev rule when another MuteMe is present"
bash "$STAGE/dist/install.sh" >/dev/null 2>&1
printf '#!/bin/true\n' >"$MUTEME_BIN_DIR/muteme-teams-syncd"; chmod +x "$MUTEME_BIN_DIR/muteme-teams-syncd"
bash "$STAGE/dist/uninstall.sh" >"$SANDBOX/uninstall3.log" 2>&1
check "shared udev rule preserved" "present" "$(present "$MUTEME_UDEV_DIR/60-muteme.rules")"
check "shared retrigger service preserved" "present" "$(present "$MUTEME_SYSTEM_UNIT_DIR/muteme-udev-retrigger.service")"
rm -f "$MUTEME_BIN_DIR/muteme-teams-syncd"

echo "### install (3rd, after uninstall)"
bash "$STAGE/dist/install.sh" >"$SANDBOX/install3.log" 2>&1
check "reinstall after uninstall exits 0" "0" "$?"
check "reinstall restored the daemon" "present" "$(present "$MUTEME_BIN_DIR/muteme-linux-syncd")"

echo "### uninstall exits 0 even when sudo fails"
# remove_udev_rule() is the only uninstall step that shells out to sudo. On a
# machine with no passwordless sudo and no interactive terminal that call can
# fail outright; uninstall must still remove everything it can (Fix 5 fixed
# the analogous problem for unmute_microphone()'s wpctl call).
#
# Assert the rule is present BEFORE we run this uninstall: without this, if
# the rule happened to already be absent, remove_udev_rule() would return
# early ("No udev rule to remove"), sudo would never even be invoked, and the
# "still present after" check below would pass vacuously without exercising
# the sudo-failure path at all.
check "udev rule present before sudo-fail uninstall" "present" "$(present "$MUTEME_UDEV_DIR/60-muteme.rules")"
cat >"$STUBS/sudo" <<'SUDOFAIL'
#!/usr/bin/env bash
exit 1
SUDOFAIL
chmod +x "$STUBS/sudo"
bash "$STAGE/dist/uninstall.sh" >"$SANDBOX/uninstall-sudofail.log" 2>&1
check "uninstall exits 0 when sudo fails"   "0"      "$?"
check "daemon removed despite sudo failure" "absent" "$(present "$MUTEME_BIN_DIR/muteme-linux-syncd")"
check "shim removed despite sudo failure"   "absent" "$(present "$MUTEME_BIN_DIR/muteme-linux-sync-shim")"
# Since sudo failed, remove_udev_rule() must not have removed the rule.
check "udev rule survives sudo failure" "present" "$(present "$MUTEME_UDEV_DIR/60-muteme.rules")"
# Restore the recording sudo stub in case anything is added after this point.
make_stub sudo 'exec "$@"'

echo
if [ "$fails" -eq 0 ]; then echo "ALL PASS"; else echo "$fails FAILURE(S)"; echo "--- logs in $SANDBOX ---"; trap - EXIT; exit 1; fi
