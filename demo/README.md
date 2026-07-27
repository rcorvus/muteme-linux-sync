# Hardware-free demo

Exercises the **real daemon binary** end-to-end with no MuteMe device and no Chrome.
A stand-in "extension" (`fake_extension.py`) connects to the daemon over the real Unix
socket, plays a scripted Teams call, and a physical button press is simulated with
`SIGUSR1`.

```bash
cargo build
demo/run_demo.sh
```

You'll see the daemon's log narrate the full loop: LED goes GREEN/RED as Teams mute
state arrives (Teams → MuteMe), and a simulated press emits a `toggle` back to the
extension (MuteMe → Teams), plus the call-start/call-end mode handoff.

## The SIGUSR1 press hook

The daemon treats `SIGUSR1` as a physical button press, so you can drive it by hand
without hardware:

```bash
kill -USR1 "$(pgrep -f muteme-linux-syncd)"
```

The `failed to open HID device ... (retrying in 2s)` lines are expected — that's the
daemon running headless with no MuteMe attached; it retries the device forever without
busy-spinning.
