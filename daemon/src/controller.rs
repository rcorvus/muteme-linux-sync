// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Led { Red, Green, Off }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode { Meeting, Os }

pub trait Device { fn set_led(&mut self, led: Led); }
pub trait OsMute {
    fn set_muted(&mut self, muted: bool);
    fn is_muted(&self) -> bool;
}
pub trait ExtSink { fn send_toggle(&mut self); }

pub struct Controller<D: Device, O: OsMute, S: ExtSink> {
    device: D,
    os: O,
    ext: S,
    mode: Mode,
    call_end_default_muted: bool,
}

impl<D: Device, O: OsMute, S: ExtSink> Controller<D, O, S> {
    pub fn new(device: D, os: O, ext: S) -> Self {
        let mut c = Self { device, os, ext, mode: Mode::Os, call_end_default_muted: false };
        c.refresh_os_led();
        c
    }
    pub fn mode(&self) -> Mode { self.mode }
    /// Whether the OS mute gate is currently engaged. Exposed so callers (e.g.
    /// the socket loop) can log the resync-while-OS-muted situation without
    /// duplicating OS-mute state of their own.
    pub fn os_muted(&self) -> bool { self.os.is_muted() }
    fn refresh_os_led(&mut self) {
        let led = if self.os.is_muted() { Led::Red } else { Led::Green };
        self.device.set_led(led);
    }

    pub fn on_press(&mut self) {
        match self.mode {
            Mode::Os => {
                let now = !self.os.is_muted();
                self.os.set_muted(now);
                self.device.set_led(if now { Led::Red } else { Led::Green });
            }
            Mode::Meeting => {
                self.ext.send_toggle();
            }
        }
    }

    pub fn on_meeting_state(&mut self, in_call: bool, muted: bool, resync: bool) {
        if in_call {
            if self.mode == Mode::Os {
                // A fresh call: release the hidden second gate so the app's mute
                // is the only one. On a RESYNC we must not — the user may have
                // OS-muted themselves while the extension was disconnected, and
                // releasing the gate here would silently un-mute them mid-call.
                if !resync {
                    self.os.set_muted(false);
                }
                self.mode = Mode::Meeting;
            }
            self.device.set_led(if muted { Led::Red } else { Led::Green });
        } else {
            self.leave_call();
        }
    }

    fn leave_call(&mut self) {
        if self.mode == Mode::Meeting {
            self.mode = Mode::Os;
            self.os.set_muted(self.call_end_default_muted);
        }
        self.refresh_os_led();
    }

    pub fn on_ext_disconnect(&mut self) {
        self.mode = Mode::Os;
        self.refresh_os_led();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Inner { led: Option<Led>, os_muted: bool, toggles: u32 }
    #[derive(Clone, Default)]
    struct Mocks(Rc<RefCell<Inner>>);
    impl Device for Mocks { fn set_led(&mut self, led: Led) { self.0.borrow_mut().led = Some(led); } }
    impl OsMute for Mocks {
        fn set_muted(&mut self, m: bool) { self.0.borrow_mut().os_muted = m; }
        fn is_muted(&self) -> bool { self.0.borrow().os_muted }
    }
    impl ExtSink for Mocks { fn send_toggle(&mut self) { self.0.borrow_mut().toggles += 1; } }

    #[test]
    fn starts_in_os_mode_led_reflects_os_mute() {
        let m = Mocks::default();
        m.0.borrow_mut().os_muted = true;
        let c = Controller::new(m.clone(), m.clone(), m.clone());
        assert_eq!(c.mode(), Mode::Os);
        assert_eq!(m.0.borrow().led, Some(Led::Red));
    }

    #[test]
    fn press_in_os_mode_toggles_os_mute_and_led() {
        let m = Mocks::default(); // starts unmuted
        let mut c = Controller::new(m.clone(), m.clone(), m.clone());
        c.on_press();
        assert!(m.0.borrow().os_muted);
        assert_eq!(m.0.borrow().led, Some(Led::Red));
        c.on_press();
        assert!(!m.0.borrow().os_muted);
        assert_eq!(m.0.borrow().led, Some(Led::Green));
        assert_eq!(m.0.borrow().toggles, 0); // no ext toggle in OS mode
    }

    #[test]
    fn call_start_releases_os_mute_and_enters_meeting_mode() {
        let m = Mocks::default();
        m.0.borrow_mut().os_muted = true;             // was OS-muted before the call
        let mut c = Controller::new(m.clone(), m.clone(), m.clone());
        c.on_meeting_state(true, false, false);                 // call starts, Meeting live
        assert_eq!(c.mode(), Mode::Meeting);
        assert!(!m.0.borrow().os_muted);               // hidden 2nd gate released
        assert_eq!(m.0.borrow().led, Some(Led::Green));
        c.on_meeting_state(true, true, false);                  // Meeting muted (e.g. from the app)
        assert_eq!(m.0.borrow().led, Some(Led::Red));
    }

    #[test]
    fn press_in_meeting_mode_sends_toggle_and_waits_for_echo() {
        let m = Mocks::default();
        let mut c = Controller::new(m.clone(), m.clone(), m.clone());
        c.on_meeting_state(true, false, false);                 // enter Meeting mode, LED green
        c.on_press();
        assert_eq!(m.0.borrow().toggles, 1);           // asked Meeting app to toggle
        assert_eq!(m.0.borrow().led, Some(Led::Green)); // LED unchanged until echo
        c.on_meeting_state(true, true, false);                  // echo: now muted
        assert_eq!(m.0.borrow().led, Some(Led::Red));
    }

    #[test]
    fn call_end_returns_to_os_mode_unmuted() {
        let m = Mocks::default();
        let mut c = Controller::new(m.clone(), m.clone(), m.clone());
        c.on_meeting_state(true, true, false);      // in call, muted
        c.on_meeting_state(false, false, false);    // call ends
        assert_eq!(c.mode(), Mode::Os);
        assert!(!m.0.borrow().os_muted);   // default un-muted
        assert_eq!(m.0.borrow().led, Some(Led::Green));
    }

    #[test]
    fn disconnect_reverts_to_os_mode() {
        let m = Mocks::default();
        let mut c = Controller::new(m.clone(), m.clone(), m.clone());
        c.on_meeting_state(true, true, false);      // Meeting mode, muted
        c.on_ext_disconnect();
        assert_eq!(c.mode(), Mode::Os);
        // LED now reflects OS gate (unmuted since we never OS-muted) -> green
        assert_eq!(m.0.borrow().led, Some(Led::Green));
    }

    #[test]
    fn resync_into_meeting_mode_leaves_an_os_mute_engaged() {
        let m = Mocks::default();
        let mut c = Controller::new(m.clone(), m.clone(), m.clone());
        c.on_meeting_state(true, true, false);      // live call, Meeting mode
        c.on_ext_disconnect();                      // daemon forgets, reverts to Os mode
        c.on_press();                                // user OS-mutes themselves while disconnected
        assert!(m.0.borrow().os_muted);
        c.on_meeting_state(true, false, true);      // extension reconnects and resyncs
        assert_eq!(c.mode(), Mode::Meeting);
        assert!(m.0.borrow().os_muted);            // hidden 2nd gate must stay engaged
    }

    #[test]
    fn fresh_call_into_meeting_mode_still_releases_the_os_gate() {
        let m = Mocks::default();
        m.0.borrow_mut().os_muted = true;             // was OS-muted before the call
        let mut c = Controller::new(m.clone(), m.clone(), m.clone());
        c.on_meeting_state(true, false, false);     // fresh call, not a resync
        assert_eq!(c.mode(), Mode::Meeting);
        assert!(!m.0.borrow().os_muted);           // hidden 2nd gate released, as before
    }
}
