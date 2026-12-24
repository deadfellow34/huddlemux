//! Win32 key events become the same UTF-8 and escape sequences as a Unix PTY.
//! Keep a high surrogate between console reads, even while the reply is streaming.
#[derive(Default)]
pub(super) struct Decoder(Option<u16>);
impl Decoder {
    pub(super) fn feed(&mut self, key: u16, unit: u16, shift: bool, out: &mut Vec<u8>) {
        if key == 0x0d && shift {
            out.extend_from_slice(b"\x1b\r");
            return;
        }
        if unit == 0 {
            // Also accept native key events from classic console hosts.
            let seq: &[u8] = match key {
                0x21 => b"\x1b[5~",
                0x22 => b"\x1b[6~",
                0x23 => b"\x1b[F",
                0x24 => b"\x1b[H",
                0x25 => b"\x1b[D",
                0x26 => b"\x1b[A",
                0x27 => b"\x1b[C",
                0x28 => b"\x1b[B",
                0x2e => b"\x1b[3~",
                _ => b"",
            };
            out.extend_from_slice(seq);
            return;
        }
        if (0xd800..=0xdbff).contains(&unit) {
            self.0 = Some(unit);
            return;
        }
        for c in char::decode_utf16(self.0.take().into_iter().chain([unit])).flatten() {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_keyboard_handles_split_unicode_arrows_and_modifiers() {
        let mut d = Decoder::default();
        let mut text = Vec::new();
        for unit in "İşçi 🦀".encode_utf16() {
            d.feed(0, unit, false, &mut text);
        }
        d.feed(0x10, 0, true, &mut text);
        d.feed(0x26, 0, false, &mut text);
        d.feed(0x0d, 13, true, &mut text);
        d.feed(0x43, 3, false, &mut text);
        assert_eq!(text, "İşçi 🦀\x1b[A\x1b\r\x03".as_bytes());
    }

    #[test]
    fn windows_vt_bracketed_paste_remains_a_paste() {
        let mut d = Decoder::default();
        let mut text = Vec::new();
        let paste = "\x1b[200~satır\r\n\x1b[201~";
        for unit in paste.encode_utf16() {
            d.feed(0, unit, false, &mut text)
        }
        assert_eq!(text, paste.as_bytes());
    }
}
