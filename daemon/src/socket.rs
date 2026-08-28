// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

//! Unix-socket server + event loop.
//!
//! Concurrency model (see task-8 brief):
//! - The `hidapi::HidDevice` is NOT `Sync`, so it lives in exactly one dedicated
//!   `std::thread`. That thread drains LED commands (from a `std::sync::mpsc`)
//!   and blocks on button presses, forwarding each press to the async owner loop
//!   over a `tokio::sync::mpsc`.
//! - The `Controller` is owned by a single async task and never touches the
//!   `HidDevice` directly; it drives a `ChannelDevice` (LED commands over a
//!   channel) and a `SenderSink` (toggle bytes over a channel).
//! - A single `tokio::select!` loop applies every event serially, so there is no
//!   shared mutability across threads/tasks.

use std::sync::mpsc as std_mpsc;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixListener;
use tokio::sync::mpsc as tokio_mpsc;

use crate::controller::{Controller, Device, ExtSink, Led, Mode};
use crate::device::HidDevice;
use crate::osmute::WpctlOsMute;
use crate::protocol::{parse_from_ext, to_ext_json, FromExt, ToExt};

/// Events delivered to the owner loop. Only `Press` is produced today (by the
/// HID thread); the remaining variants document the wider event vocabulary the
/// loop reacts to (client connect/disconnect + parsed ext messages are handled
/// inline in the `select!` branches rather than routed through this enum).
#[allow(dead_code)]
enum Event {
    Press,
    Ext(FromExt),
    ExtConnected,
    ExtDisconnected,
}

/// Lightweight `Device` the `Controller` drives: every `set_led` is forwarded to
/// the HID thread over a std channel. The `Controller` therefore never has to
/// touch (or be generic over) the non-`Sync` `HidDevice`.
struct ChannelDevice {
    led_tx: std_mpsc::Sender<Led>,
}

impl Device for ChannelDevice {
    fn set_led(&mut self, led: Led) {
        // Log every LED decision the Controller makes. This is the only window
        // onto the LED when no physical device is attached (the HID thread is
        // stuck retrying open()), which is what makes a hardware-free demo of
        // the Meeting->button direction observable.
        eprintln!("muteme: LED -> {}", match led {
            Led::Red => "RED (muted)",
            Led::Green => "GREEN (live)",
            Led::Off => "OFF",
        });
        let _ = self.led_tx.send(led);
    }
}

/// `ExtSink` that pushes a newline-framed toggle message onto a tokio channel;
/// the owner loop forwards it to the connected client (or drops it if none).
struct SenderSink {
    toggle_tx: tokio_mpsc::UnboundedSender<String>,
}

impl ExtSink for SenderSink {
    fn send_toggle(&mut self) {
        let _ = self.toggle_tx.send(to_ext_json(&ToExt::Toggle) + "\n");
    }
}

/// How long a failed `open()` stays unremarkable. Measured on this laptop the
/// ACL handover completes on the first 2s retry; 10s is five retries of headroom
/// for a loaded boot, while still reporting a genuinely missing device promptly.
const OPEN_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// Decides whether a failed `HidDevice::open()` is worth printing.
///
/// Two failures look identical to the retry loop but mean opposite things:
///
/// - **Expected.** For ~2s after login the MuteMe's `uaccess` ACL still belongs
///   to the greeter, so `open()` gets EACCES. logind re-applies the ACL when the
///   session goes active, and the very next retry succeeds. Nothing is wrong and
///   there is nothing to act on, but the daemon starts in that same instant, so
///   it hit this on every single boot.
/// - **Persistent.** No MuteMe attached, or the udev rule really is missing. The
///   retry loop never gives up (by design — see the HID thread below), so an
///   unconditional log here repeats forever at the 2s retry interval.
///
/// Elapsed time is what separates them, so `now` is passed in rather than read
/// from the clock: the tests drive the whole state machine without sleeping.
pub struct OpenFailureReporter {
    grace: std::time::Duration,
    /// Start of the current failure streak; cleared by `on_success`.
    streak_start: Option<std::time::Instant>,
    /// The message already printed for this streak, if any.
    reported: Option<String>,
}

impl OpenFailureReporter {
    pub fn new(grace: std::time::Duration) -> Self {
        Self { grace, streak_start: None, reported: None }
    }

    /// Record a failed `open()`; returns true if the caller should log it.
    pub fn on_failure(&mut self, now: std::time::Instant, err: &str) -> bool {
        let start = *self.streak_start.get_or_insert(now);
        // Still inside the window where this is the expected login handover.
        if now.duration_since(start) < self.grace {
            return false;
        }
        // Persistent, but the user has already been told this exact thing.
        if self.reported.as_deref() == Some(err) {
            return false;
        }
        self.reported = Some(err.to_string());
        true
    }

    /// Record a successful `open()`, ending the current failure streak.
    pub fn on_success(&mut self) {
        self.streak_start = None;
        self.reported = None;
    }
}

/// Split a growable read buffer into complete newline-terminated frames,
/// returning the frames (without their trailing `\n`) and leaving any trailing
/// partial line in `buf`. Blank/whitespace-only lines are skipped.
pub fn drain_lines(buf: &mut String) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(i) = buf.find('\n') {
        let line: String = buf[..i].to_string();
        buf.drain(..=i);
        if !line.trim().is_empty() {
            out.push(line);
        }
    }
    out
}

/// Read the next line from the connected client, if any. When no client is
/// connected this future never resolves (`pending`), which makes the branch a
/// no-op in the `select!` loop without any risk of panicking on `unwrap`.
async fn read_client_line(
    lines: &mut Option<tokio::io::Lines<BufReader<OwnedReadHalf>>>,
) -> std::io::Result<Option<String>> {
    match lines.as_mut() {
        Some(l) => l.next_line().await,
        None => std::future::pending().await,
    }
}

/// Run the daemon: bind the Unix socket, spawn the HID thread, and drive the
/// `Controller` from a single owner loop. Never returns under normal operation.
pub async fn run(socket_path: &str) -> anyhow::Result<()> {
    let listener = UnixListener::bind(socket_path)?;
    eprintln!("muteme: daemon up; listening on {socket_path}");

    // LED commands: owner loop -> HID thread.
    let (led_tx, led_rx) = std_mpsc::channel::<Led>();
    // Button presses: HID thread -> owner loop.
    let (press_tx, mut press_rx) = tokio_mpsc::unbounded_channel::<Event>();
    // Toggle messages: Controller (via SenderSink) -> owner loop -> client.
    let (toggle_tx, mut toggle_rx) = tokio_mpsc::unbounded_channel::<String>();

    // SIGUSR1 stands in for a physical button press so the full loop can be
    // exercised with no MuteMe attached: `kill -USR1 <pid>` injects one press.
    // Cloned before the HID thread moves `press_tx`, so both sources stay live.
    let sig_press_tx = press_tx.clone();
    tokio::spawn(async move {
        let mut sig = match tokio::signal::unix::signal(
            tokio::signal::unix::SignalKind::user_defined1(),
        ) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("muteme: could not install SIGUSR1 handler: {e}");
                return;
            }
        };
        while sig.recv().await.is_some() {
            eprintln!("muteme: simulated button press (SIGUSR1)");
            if sig_press_tx.send(Event::Press).is_err() {
                break; // owner loop gone.
            }
        }
    });

    // Dedicated thread owns the non-Sync HidDevice. Open it *inside* the thread
    // so the device never moves across threads.
    //
    // Outer loop: retry `HidDevice::open()` forever (2s backoff) instead of
    // returning on failure. Returning would drop `press_tx`, which permanently
    // closes `press_rx` on the owner side — its unguarded `select!` branch would
    // then resolve to `Ready(None)` immediately and forever, hot-spinning the
    // owner loop at 100% CPU with no way to recover even if the device is
    // plugged in later. Retrying keeps `press_tx` alive for the life of the
    // thread, so `press_rx` never closes and that branch always parks normally.
    //
    // `open()` failures are filtered through `OpenFailureReporter` rather than
    // printed unconditionally: the first seconds after login are expected to
    // fail (the uaccess ACL is still being handed over from the greeter), and a
    // genuinely absent device would otherwise repeat the same line every 2s for
    // the life of the daemon.
    let mut open_failures = OpenFailureReporter::new(OPEN_GRACE);
    std::thread::spawn(move || loop {
        let mut dev = match HidDevice::open() {
            Ok(d) => {
                open_failures.on_success();
                d
            }
            Err(e) => {
                let msg = format!("{e:#}");
                if open_failures.on_failure(std::time::Instant::now(), &msg) {
                    eprintln!("muteme: failed to open HID device: {msg} (retrying every 2s; will not repeat)");
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
                continue;
            }
        };
        // Inner health loop: run while the device stays open and healthy.
        loop {
            // Apply any pending LED commands first.
            while let Ok(led) = led_rx.try_recv() {
                dev.set_led(led);
            }
            // Then poll for a press (100ms timeout keeps LED latency low). The
            // blocking read is what keeps this thread parked instead of
            // busy-spinning; a real read error (e.g. device unplugged) breaks
            // back out to the outer loop to retry opening the device.
            match dev.read_press_blocking(100) {
                Ok(Some(true)) => {
                    if press_tx.send(Event::Press).is_err() {
                        return; // owner loop is gone; nothing left to do.
                    }
                }
                Ok(Some(false)) | Ok(None) => continue,
                Err(e) => {
                    eprintln!("muteme: HID read error: {e:#} (device unplugged? retrying)");
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    break; // back to the outer loop to re-open the device.
                }
            }
        }
    });

    // The Controller drives channel-backed peripherals only.
    let device = ChannelDevice { led_tx };
    let os = WpctlOsMute::new();
    let sink = SenderSink { toggle_tx };
    let mut controller = Controller::new(device, os, sink);

    // Connected-client state (at most one client at a time).
    let mut client_lines: Option<tokio::io::Lines<BufReader<OwnedReadHalf>>> = None;
    let mut client_write: Option<OwnedWriteHalf> = None;

    loop {
        tokio::select! {
            // Accept a new client only while none is connected.
            accepted = listener.accept(), if client_lines.is_none() => {
                match accepted {
                    Ok((stream, _addr)) => {
                        eprintln!("muteme: extension connected (via shim)");
                        let (read, write) = stream.into_split();
                        client_lines = Some(BufReader::new(read).lines());
                        client_write = Some(write);
                    }
                    Err(e) => eprintln!("muteme: accept error: {e}"),
                }
            }

            // Read the connected client's next line (guarded on a client present).
            line = read_client_line(&mut client_lines), if client_lines.is_some() => {
                match line {
                    Ok(Some(l)) => match parse_from_ext(&l) {
                        Ok(FromExt::State { in_call, muted, app, resync }) => {
                            let app = app.as_deref().unwrap_or("unknown");
                            let suffix = if resync { " (resync)" } else { "" };
                            eprintln!("muteme: <- ext state: app={app} inCall={in_call} muted={muted}{suffix}");
                            // This is the exact situation the resync fix protects: the
                            // user OS-muted themselves while the extension was gone, and
                            // without the flag this re-announce would have silently
                            // released that mute. Surface it so it's diagnosable from
                            // the log rather than a silent no-op.
                            if resync && controller.mode() == Mode::Os && controller.os_muted() {
                                eprintln!("muteme: resync while OS-muted; leaving the OS gate engaged (press to unmute)");
                            }
                            controller.on_meeting_state(in_call, muted, resync);
                        }
                        Err(_) => { /* ignore malformed line, keep the client */ }
                    },
                    Ok(None) | Err(_) => {
                        // EOF or read error => client disconnected.
                        eprintln!("muteme: extension disconnected -> reverting to OS mode");
                        controller.on_ext_disconnect();
                        client_lines = None;
                        client_write = None;
                    }
                }
            }

            // Button presses are ALWAYS handled, even with no client connected,
            // so the OS-mute fallback works between/outside calls.
            ev = press_rx.recv() => {
                match ev {
                    Some(Event::Press) => controller.on_press(),
                    _ => { /* other variants unused; None = HID thread ended */ }
                }
            }

            // Toggle bytes destined for the client (dropped if none connected).
            msg = toggle_rx.recv() => {
                if let Some(s) = msg {
                    if let Some(w) = client_write.as_mut() {
                        eprintln!("muteme: -> toggle to extension (Meeting mode)");
                        let _ = w.write_all(s.as_bytes()).await;
                        let _ = w.flush().await;
                    } else {
                        eprintln!("muteme: press had nothing to toggle (no extension connected)");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_newline_frames() {
        let mut buf = String::from("{\"a\":1}\n{\"b\":2}\n{\"c\"");
        let frames = drain_lines(&mut buf);
        assert_eq!(frames, vec!["{\"a\":1}".to_string(), "{\"b\":2}".to_string()]);
        assert_eq!(buf, "{\"c\""); // partial retained
    }

    mod open_failure_reporter {
        use super::super::OpenFailureReporter;
        use std::time::{Duration, Instant};

        const GRACE: Duration = Duration::from_secs(10);
        const EACCES: &str = "Failed to open a device with path '/dev/hidraw6': Permission denied";

        /// The boot race: silent while logind is still moving the ACL over.
        #[test]
        fn stays_quiet_while_the_login_acl_race_resolves() {
            let mut r = OpenFailureReporter::new(GRACE);
            let t0 = Instant::now();
            assert!(!r.on_failure(t0, EACCES));
            assert!(!r.on_failure(t0 + Duration::from_secs(2), EACCES));
            assert!(!r.on_failure(t0 + Duration::from_secs(9), EACCES));
        }

        #[test]
        fn reports_once_when_the_failure_outlives_the_grace_window() {
            let mut r = OpenFailureReporter::new(GRACE);
            let t0 = Instant::now();
            assert!(!r.on_failure(t0, EACCES));
            assert!(r.on_failure(t0 + Duration::from_secs(11), EACCES));
        }

        /// No MuteMe attached: the retry loop fails every 2s forever, but the
        /// user only needs to be told once.
        #[test]
        fn does_not_repeat_an_already_reported_failure() {
            let mut r = OpenFailureReporter::new(GRACE);
            let t0 = Instant::now();
            assert!(!r.on_failure(t0, "device not found"));
            assert!(r.on_failure(t0 + Duration::from_secs(11), "device not found"));
            assert!(!r.on_failure(t0 + Duration::from_secs(13), "device not found"));
            assert!(!r.on_failure(t0 + Duration::from_secs(600), "device not found"));
        }

        /// A different error is a different problem — it must not be swallowed
        /// by the suppression of the previous one.
        #[test]
        fn reports_a_different_error_even_after_one_was_reported() {
            let mut r = OpenFailureReporter::new(GRACE);
            let t0 = Instant::now();
            assert!(!r.on_failure(t0, EACCES));
            assert!(r.on_failure(t0 + Duration::from_secs(11), EACCES));
            assert!(r.on_failure(t0 + Duration::from_secs(12), "device not found"));
        }

        /// Unplug/replug: each new streak gets its own grace window, so a
        /// momentary blip after a working session stays quiet too.
        #[test]
        fn a_success_resets_the_grace_window() {
            let mut r = OpenFailureReporter::new(GRACE);
            let t0 = Instant::now();
            assert!(!r.on_failure(t0, EACCES));
            assert!(r.on_failure(t0 + Duration::from_secs(11), EACCES));
            r.on_success();
            assert!(!r.on_failure(t0 + Duration::from_secs(20), EACCES));
            assert!(r.on_failure(t0 + Duration::from_secs(31), EACCES));
        }
    }
}
