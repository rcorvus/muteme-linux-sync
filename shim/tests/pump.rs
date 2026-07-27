// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

// shim/tests/pump.rs — spawns the built muteme-linux-sync-shim binary, asserts
// bidirectional relay between Chrome-style framed stdio and a newline-delimited
// Unix socket.
//
// The integration test cannot import the binary crate's `framing` module, so the
// 4-byte little-endian length prefix is constructed/parsed inline here.

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Build a Chrome native-messaging frame: 4-byte LE length prefix + payload bytes.
fn encode_frame(payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

/// Read exactly one Chrome native-messaging frame from `r`, blocking until the
/// full frame (length prefix + payload) has arrived.
fn read_frame<R: Read>(r: &mut R) -> String {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf).expect("read length prefix");
    let n = u32::from_le_bytes(len_buf) as usize;
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).expect("read payload");
    String::from_utf8(buf).expect("payload is valid utf8")
}

/// Read a single newline-delimited line from `r` (byte-at-a-time; test-only).
fn read_line<R: Read>(r: &mut R) -> String {
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = r.read(&mut byte).expect("read socket byte");
        assert_ne!(n, 0, "socket EOF before newline");
        if byte[0] == b'\n' {
            break;
        }
        out.push(byte[0]);
    }
    String::from_utf8(out).expect("line is valid utf8")
}

#[test]
fn relays_messages_bidirectionally() {
    let socket_path =
        std::env::temp_dir().join(format!("muteme-shim-test-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket_path);
    let listener = UnixListener::bind(&socket_path).expect("bind unix listener");

    let bin = env!("CARGO_BIN_EXE_muteme-linux-sync-shim");
    let mut child = Command::new(bin)
        .env("MUTEME_SOCKET", &socket_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn shim");

    // Accept the shim's connection to our fake daemon socket.
    listener.set_nonblocking(false).unwrap();
    let (mut sock, _addr) = {
        // Give the shim a moment to connect; UnixListener::accept blocks, but bound
        // it with a background thread + timeout so a hung shim fails fast instead
        // of hanging the test suite forever.
        let (tx, rx) = std::sync::mpsc::channel();
        let listener_clone = listener.try_clone().expect("clone listener");
        std::thread::spawn(move || {
            let res = listener_clone.accept();
            let _ = tx.send(res);
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("shim connected to socket within timeout")
            .expect("accept succeeded")
    };

    let mut child_stdin = child.stdin.take().expect("child stdin");
    let mut child_stdout = child.stdout.take().expect("child stdout");

    // --- stdin -> socket ---
    let frame = encode_frame("{\"type\":\"toggle\"}");
    child_stdin.write_all(&frame).expect("write frame to child stdin");
    child_stdin.flush().expect("flush child stdin");

    sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let line = read_line(&mut sock);
    assert_eq!(line, "{\"type\":\"toggle\"}");

    // --- socket -> stdout ---
    sock.write_all(b"{\"type\":\"state\"}\n")
        .expect("write line to socket");
    sock.flush().expect("flush socket");

    // ChildStdout has no read-timeout knob, so use a watchdog thread + deadline instead.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_frame(&mut child_stdout));
    });
    let got = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("stdout frame arrived within timeout");
    assert_eq!(got, "{\"type\":\"state\"}");

    // Close the child's stdin so its stdin-reader thread sees EOF and the process exits.
    drop(child_stdin);
    let status = child.wait().expect("wait for shim to exit");
    assert!(status.success(), "shim exited with {status:?}");

    let _ = std::fs::remove_file(&socket_path);
}
