// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{self, Read};

pub fn encode(msg: &str) -> Vec<u8> {
    let bytes = msg.as_bytes();
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

pub fn read_message<R: Read>(r: &mut R) -> io::Result<Option<String>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let n = u32::from_le_bytes(len) as usize;
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn round_trips_a_message() {
        let framed = encode("{\"type\":\"toggle\"}");
        assert_eq!(&framed[..4], &(17u32).to_le_bytes()); // 17-byte payload
        let mut cur = Cursor::new(framed);
        assert_eq!(read_message(&mut cur).unwrap().as_deref(), Some("{\"type\":\"toggle\"}"));
        assert_eq!(read_message(&mut cur).unwrap(), None); // EOF
    }
}
