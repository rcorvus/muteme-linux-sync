// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::controller::{Device, Led};

// MuteMe (muteme.com) — VID:PID 3603:0001. Confirmed against the physical
// device on 2026-07-20: LED output uses the RGB bitmask below, and a tap
// streams byte 3 == 0x04 on the touch-down edge (see `press_edge`). The older
// MuteMe Original (20a0:42da) shares this same report contract.
pub const VID: u16 = 0x3603;
pub const PID: u16 = 0x0001;

/// Output report: [report_id=0, cmd]. cmd bit0=red, bit1=green, bit2=blue.
pub fn led_report(led: Led) -> [u8; 2] {
    let cmd = match led { Led::Red => 0b001, Led::Green => 0b010, Led::Off => 0b000 };
    [0x00, cmd]
}

/// Input report byte 3, value 0x04 = released->pressed transition.
pub fn press_edge(input_report: &[u8]) -> bool {
    input_report.get(3).copied().unwrap_or(0) == 0x04
}

pub struct HidDevice { dev: hidapi::HidDevice }

impl HidDevice {
    pub fn open() -> anyhow::Result<Self> {
        let api = hidapi::HidApi::new()?;
        let dev = api.open(VID, PID)?;
        Ok(HidDevice { dev })
    }
    /// Blocks up to `timeout_ms` for an input report. `Ok(Some(true))` on a press
    /// edge, `Ok(Some(false))` on any other report, `Ok(None)` on a normal timeout
    /// (no report arrived — expected every poll while idle). `Err` means the
    /// underlying read itself failed (e.g. the device was unplugged) and is
    /// distinct from a timeout so callers can react to a real device error.
    pub fn read_press_blocking(&self, timeout_ms: i32) -> std::io::Result<Option<bool>> {
        let mut buf = [0u8; 8];
        match self.dev.read_timeout(&mut buf, timeout_ms) {
            Ok(0) => Ok(None),
            Ok(_) => Ok(Some(press_edge(&buf))),
            Err(e) => Err(std::io::Error::other(e.to_string())),
        }
    }
}

impl Device for HidDevice {
    fn set_led(&mut self, led: Led) {
        let _ = self.dev.write(&led_report(led));
    }
}

/// Hardware bring-up helper (invoked via `--probe`, not unit-tested): open the
/// device, cycle the LED Red -> Green -> Off, then print each press edge for
/// ~5 seconds before returning.
pub fn probe() -> anyhow::Result<()> {
    use std::time::{Duration, Instant};

    let mut dev = HidDevice::open()?;

    println!("muteme: probe — cycling LED red -> green -> off");
    dev.set_led(Led::Red);
    std::thread::sleep(Duration::from_millis(500));
    dev.set_led(Led::Green);
    std::thread::sleep(Duration::from_millis(500));
    dev.set_led(Led::Off);
    std::thread::sleep(Duration::from_millis(500));

    println!("muteme: probe — press the button (listening ~5s)...");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if let Ok(Some(true)) = dev.read_press_blocking(100) {
            println!("muteme: press edge detected");
        }
    }

    println!("muteme: probe — done");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::Led;
    #[test]
    fn led_report_bytes() {
        assert_eq!(led_report(Led::Red),   [0x00, 0b0000_0001]);
        assert_eq!(led_report(Led::Green), [0x00, 0b0000_0010]);
        assert_eq!(led_report(Led::Off),   [0x00, 0b0000_0000]);
    }
    #[test]
    fn detects_press_edge_in_byte3() {
        // byte0 is report id (0), byte3 carries state; 0x04 = pressed transition
        assert!(press_edge(&[0,0,0,0x04,0,0,0,0]));
        assert!(!press_edge(&[0,0,0,0x02,0,0,0,0])); // released transition
        assert!(!press_edge(&[0,0,0,0x00,0,0,0,0]));
    }
}
