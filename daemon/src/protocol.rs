// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type")]
pub enum FromExt {
    #[serde(rename = "state")]
    State {
        #[serde(rename = "inCall")] in_call: bool,
        muted: bool,
        /// Which meeting app produced this state ("teams" / "zoom"). Optional so
        /// older extension builds and demo/fake_extension.py still parse. Used
        /// only for logging — the daemon's behavior does not depend on it.
        #[serde(default)] app: Option<String>,
        /// Set when the extension is re-announcing after a reconnect rather than
        /// reporting a fresh call. The daemon must NOT release the OS mute gate
        /// in that case — the user may have deliberately OS-muted themselves
        /// while we were disconnected, and releasing it would silently un-mute
        /// them. Defaults to false so older clients still parse.
        #[serde(default)] resync: bool,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
pub enum ToExt {
    #[serde(rename = "toggle")]
    Toggle,
}

pub fn parse_from_ext(s: &str) -> serde_json::Result<FromExt> { serde_json::from_str(s) }
pub fn to_ext_json(m: &ToExt) -> String { serde_json::to_string(m).expect("serialize") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_state_message_without_app() {
        let m = parse_from_ext(r#"{"type":"state","inCall":true,"muted":false}"#).unwrap();
        assert_eq!(m, FromExt::State { in_call: true, muted: false, app: None, resync: false });
    }

    #[test]
    fn parses_state_message_with_app() {
        let m = parse_from_ext(r#"{"type":"state","inCall":true,"muted":false,"app":"zoom"}"#).unwrap();
        assert_eq!(
            m,
            FromExt::State { in_call: true, muted: false, app: Some("zoom".to_string()), resync: false }
        );
    }

    #[test]
    fn parses_state_message_without_resync_as_false() {
        let m = parse_from_ext(r#"{"type":"state","inCall":true,"muted":false,"app":"zoom"}"#).unwrap();
        assert_eq!(
            m,
            FromExt::State { in_call: true, muted: false, app: Some("zoom".to_string()), resync: false }
        );
    }

    #[test]
    fn parses_state_message_with_resync_true() {
        let m = parse_from_ext(
            r#"{"type":"state","inCall":true,"muted":false,"app":"zoom","resync":true}"#,
        )
        .unwrap();
        assert_eq!(
            m,
            FromExt::State { in_call: true, muted: false, app: Some("zoom".to_string()), resync: true }
        );
    }

    #[test]
    fn serializes_toggle() {
        assert_eq!(to_ext_json(&ToExt::Toggle), r#"{"type":"toggle"}"#);
    }
}
