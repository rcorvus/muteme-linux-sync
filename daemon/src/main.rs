// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

mod controller;
mod protocol;
mod osmute;
mod device;
mod socket;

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

#[tokio::main(flavor = "multi_thread")]
async fn main() -> anyhow::Result<()> {
    let path = resolve_socket_path(
        std::env::var("MUTEME_SOCKET").ok(),
        std::env::var("XDG_RUNTIME_DIR").ok(),
    );

    // Hardware bring-up helper: cycle the LED and print press edges, then exit.
    if std::env::args().any(|a| a == "--probe") {
        return device::probe();
    }

    // Unlink any stale socket file left by a previous run before binding.
    let _ = std::fs::remove_file(&path);

    socket::run(&path).await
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
