// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::Command;
use crate::controller::OsMute;

pub fn parse_muted(stdout: &str) -> bool { stdout.contains("[MUTED]") }

const SRC: &str = "@DEFAULT_AUDIO_SOURCE@";

pub struct WpctlOsMute;

impl WpctlOsMute {
    pub fn new() -> Self { WpctlOsMute }
}

impl OsMute for WpctlOsMute {
    fn set_muted(&mut self, muted: bool) {
        let arg = if muted { "1" } else { "0" };
        let _ = Command::new("wpctl").args(["set-mute", SRC, arg]).status();
    }
    fn is_muted(&self) -> bool {
        Command::new("wpctl").args(["get-volume", SRC]).output()
            .ok()
            .map(|o| parse_muted(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_muted_flag() {
        assert!(parse_muted("Volume: 1.00 [MUTED]"));
        assert!(!parse_muted("Volume: 1.00"));
        assert!(parse_muted("Volume: 0.55 [MUTED]\n"));
    }
}
