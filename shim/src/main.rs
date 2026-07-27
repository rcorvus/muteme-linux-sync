// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

mod framing;

use framing::{encode, read_message};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process;
use std::thread;

/// Resolve the daemon<->shim socket path. Prefer $MUTEME_SOCKET, else
/// $XDG_RUNTIME_DIR/muteme-linux-sync.sock, else a uid-1000 fallback.
fn resolve_socket_path(muteme: Option<String>, xdg: Option<String>) -> String {
    if let Some(s) = muteme.filter(|s| !s.is_empty()) {
        return s;
    }
    if let Some(d) = xdg.filter(|s| !s.is_empty()) {
        return format!("{}/muteme-linux-sync.sock", d.trim_end_matches('/'));
    }
    "/run/user/1000/muteme-linux-sync.sock".to_string()
}

fn main() {
    let socket_path = resolve_socket_path(
        std::env::var("MUTEME_SOCKET").ok(),
        std::env::var("XDG_RUNTIME_DIR").ok(),
    );

    let stream = match UnixStream::connect(&socket_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("muteme-linux-sync-shim: failed to connect to {socket_path}: {e}");
            process::exit(1);
        }
    };

    let write_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("muteme-linux-sync-shim: failed to clone socket: {e}");
            process::exit(1);
        }
    };

    // Thread A: stdin (Chrome frames) -> Unix socket (newline-delimited JSON).
    let thread_a = thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut socket = write_stream;
        loop {
            match read_message(&mut stdin) {
                Ok(Some(line)) => {
                    if socket.write_all(line.as_bytes()).is_err() {
                        break;
                    }
                    if socket.write_all(b"\n").is_err() {
                        break;
                    }
                    if socket.flush().is_err() {
                        break;
                    }
                }
                Ok(None) => break, // stdin EOF (Chrome closed the pipe)
                Err(_) => break,
            }
        }
    });

    // Thread B: Unix socket (newline-delimited JSON) -> stdout (Chrome frames).
    let thread_b = thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut stdout = io::stdout();
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break, // socket EOF (daemon closed the connection)
                Ok(_) => {
                    let payload = line.strip_suffix('\n').unwrap_or(&line);
                    let framed = encode(payload);
                    if stdout.write_all(&framed).is_err() {
                        break;
                    }
                    if stdout.flush().is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    // Exit the process as soon as either side reaches EOF/closes.
    let _ = wait_for_first(thread_a, thread_b);
    process::exit(0);
}

/// Block until either thread finishes, then return. Whichever thread finishes
/// first indicates its side of the pump closed (EOF or error); the other side
/// is left running in a process that is about to exit, so it's fine to not
/// explicitly join it here.
fn wait_for_first(a: thread::JoinHandle<()>, b: thread::JoinHandle<()>) -> thread::Result<()> {
    loop {
        if a.is_finished() {
            return a.join();
        }
        if b.is_finished() {
            return b.join();
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_socket_path;

    #[test]
    fn env_var_wins() {
        assert_eq!(
            resolve_socket_path(Some("/x/y.sock".into()), Some("/run/user/1000".into())),
            "/x/y.sock"
        );
    }

    #[test]
    fn falls_back_to_xdg_runtime_dir() {
        assert_eq!(
            resolve_socket_path(None, Some("/run/user/1000".into())),
            "/run/user/1000/muteme-linux-sync.sock"
        );
    }

    #[test]
    fn falls_back_to_uid_1000_when_neither_set() {
        assert_eq!(
            resolve_socket_path(None, None),
            "/run/user/1000/muteme-linux-sync.sock"
        );
    }
}
