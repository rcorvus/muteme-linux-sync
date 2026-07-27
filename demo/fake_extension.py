#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Robert Corvus
# SPDX-License-Identifier: GPL-3.0-or-later

"""Stand-in for the Chrome extension + shim: connects to the real daemon's Unix
socket, sends {type:state,...} frames on a script, and prints any {type:toggle}
the daemon sends back. A "physical button press" is simulated by sending SIGUSR1
to the daemon (its handler injects a press), so the whole loop runs with no
MuteMe and no Chrome. Driven by run_demo.sh."""
import json, os, signal, socket, sys, threading, time

SOCK, DAEMON_PID = sys.argv[1], int(sys.argv[2])

def out(msg): print(f"EXT: {msg}", flush=True)

s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.connect(SOCK)
out("connected to daemon")

def receiver():
    f = s.makefile("r")
    for line in f:
        line = line.strip()
        if line:
            out(f"<- received {line} from daemon  (would .click() the Teams mic)")
threading.Thread(target=receiver, daemon=True).start()

def send_state(in_call, muted, note):
    s.sendall((json.dumps({"type": "state", "inCall": in_call, "muted": muted, "app": "teams"}) + "\n").encode())
    out(f"-> state inCall={in_call} muted={muted}   ({note})")

def press(note):
    out(f"** simulating physical MuteMe press (SIGUSR1) — {note}")
    os.kill(DAEMON_PID, signal.SIGUSR1)

time.sleep(0.6)
print("\n--- Scene 1: join a Teams call, mic live ---", flush=True)
send_state(True, False, "joined call, live");            time.sleep(1.5)

print("\n--- Scene 2: mute inside Teams (click the app's mic button) ---", flush=True)
send_state(True, True, "muted in Teams");                time.sleep(1.5)

print("\n--- Scene 3: press the physical button while in the call ---", flush=True)
press("expect daemon -> toggle back to extension");      time.sleep(1.2)
send_state(True, False, "content script echoes post-click Teams state"); time.sleep(1.5)

print("\n--- Scene 4: leave the call -> daemon reverts to OS-mute mode ---", flush=True)
send_state(False, False, "left call");                   time.sleep(1.5)

print("\nEXT: scenario complete", flush=True)
s.close()
