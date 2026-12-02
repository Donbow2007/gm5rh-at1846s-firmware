//! On-air protocol for TEXT on AT1846S radios (GM-5RH / 5RH "L").
//!
//! The AT1846S has no packet modem, but it has a DTMF generator and decoder.
//! Each DTMF digit carries one 4-bit symbol (digit index 0-15: 0-9, A-D,
//! `*`=14, `#`=15). A frame is:
//!
//! ```text
//! preamble  "#*" repeated (receiver may catch any pair)
//! bytes     hdr, from, ...payload..., crc8      (each byte = 2 symbols, high first)
//! ```
//!
//! `hdr` high nibble is the kind (1 = message, 2 = ack), which is never 14 or
//! 15, so a `#` after a `#*` pair is still preamble, not data.
//! Text is packed 6 bits per character from a 64-character set.

#![cfg_attr(not(test), no_std)]

pub const SYM_HASH: u8 = 15;
pub const SYM_STAR: u8 = 14;
pub const PREAMBLE_PAIRS: usize = 3;

pub const KIND_MSG: u8 = 1;
pub const KIND_ACK: u8 = 2;

pub const MAX_CHARS: usize = 50;
/// hdr, from, id, count, packed text (6 bits/char), crc
pub const MAX_FRAME: usize = 4 + (MAX_CHARS * 6).div_ceil(8) + 1;
pub const MAX_SYMBOLS: usize = 2 * PREAMBLE_PAIRS + 2 * MAX_FRAME;
/// Symbols in an acknowledgement frame (preamble + 5 bytes).
pub const ACK_SYMBOLS: usize = 2 * PREAMBLE_PAIRS + 2 * 5;

/// 64-character set. Index 0 is space. Unknown characters become '?'.
pub const CHARSET: &[u8; 64] =
    b" ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,?!-/'():;@#&+=*\"%$_<>~^|\\";

pub fn char_code(c: u8) -> u8 {
    let c = c.to_ascii_uppercase();
    CHARSET.iter().position(|&x| x == c).unwrap_or(39) as u8 // '?'
}

pub fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x07 } else { crc << 1 };
        }
    }
    crc
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Frame {
    /// Group message from `from`, message id `id`.
    Msg { from: u8, id: u8, len: u8, text: [u8; MAX_CHARS] },
    /// Acknowledgement from `from` to `to` for message `id`.
    Ack { from: u8, to: u8, id: u8 },
}

/// Builds the byte frame. Returns the length used in `out`.
pub fn encode_bytes(f: &Frame, out: &mut [u8; MAX_FRAME]) -> usize {
    let n = match *f {
        Frame::Msg { from, id, len, ref text } => {
            let len = (len as usize).min(MAX_CHARS);
            out[0] = KIND_MSG << 4;
            out[1] = from;
            out[2] = id;
            out[3] = len as u8;
            let mut acc: u32 = 0;
            let mut bits = 0;
            let mut o = 4;
            for &c in &text[..len] {
                acc = (acc << 6) | char_code(c) as u32;
                bits += 6;
                while bits >= 8 {
                    bits -= 8;
                    out[o] = (acc >> bits) as u8;
                    o += 1;
                }
            }
            if bits > 0 {
                out[o] = (acc << (8 - bits)) as u8;
                o += 1;
            }
            o
        }
        Frame::Ack { from, to, id } => {
            out[0] = KIND_ACK << 4;
            out[1] = from;
            out[2] = to;
            out[3] = id;
            4
        }
    };
    out[n] = crc8(&out[..n]);
    n + 1
}

/// Full symbol sequence to transmit, including the preamble.
pub fn encode_symbols(f: &Frame, out: &mut [u8; MAX_SYMBOLS]) -> usize {
    let mut bytes = [0u8; MAX_FRAME];
    let n = encode_bytes(f, &mut bytes);
    let mut k = 0;
    for _ in 0..PREAMBLE_PAIRS {
        out[k] = SYM_HASH;
        out[k + 1] = SYM_STAR;
        k += 2;
    }
    for &b in &bytes[..n] {
        out[k] = b >> 4;
        out[k + 1] = b & 0x0F;
        k += 2;
    }
    k
}

/// Expected total frame length (bytes incl. crc) once the first bytes are known.
fn frame_len(bytes: &[u8]) -> Option<usize> {
    match bytes.first()? >> 4 {
        KIND_ACK => Some(5),
        KIND_MSG => {
            let count = *bytes.get(3)? as usize;
            if count == 0 || count > MAX_CHARS {
                return Some(0); // invalid
            }
            Some(4 + (count * 6).div_ceil(8) + 1)
        }
        _ => Some(0),
    }
}

pub fn decode_bytes(b: &[u8]) -> Option<Frame> {
    let n = frame_len(b)?;
    if n == 0 || b.len() < n || crc8(&b[..n - 1]) != b[n - 1] {
        return None;
    }
    match b[0] >> 4 {
        KIND_ACK => Some(Frame::Ack { from: b[1], to: b[2], id: b[3] }),
        KIND_MSG => {
            let len = b[3] as usize;
            let mut text = [0u8; MAX_CHARS];
            let mut acc: u32 = 0;
            let mut bits = 0;
            let mut i = 0;
            for &byte in &b[4..n - 1] {
                acc = (acc << 8) | byte as u32;
                bits += 8;
                while bits >= 6 && i < len {
                    bits -= 6;
                    text[i] = CHARSET[((acc >> bits) & 0x3F) as usize];
                    i += 1;
                }
            }
            Some(Frame::Msg { from: b[1], id: b[2], len: len as u8, text })
        }
        _ => None,
    }
}

/// Symbol-stream receiver. Feed every decoded DTMF symbol with the time since
/// the previous one; a long gap resets it.
pub struct Decoder {
    state: u8, // 0 = hunting, 1 = saw '#', 2 = in sync, reading data
    bytes: [u8; MAX_FRAME],
    n: usize,
    half: Option<u8>,
}

pub const GAP_RESET_MS: u32 = 600;

impl Decoder {
    pub const fn new() -> Self {
        Decoder { state: 0, bytes: [0; MAX_FRAME], n: 0, half: None }
    }

    pub fn reset(&mut self) {
        *self = Decoder::new();
    }

    pub fn in_frame(&self) -> bool {
        self.state != 0
    }

    pub fn push(&mut self, sym: u8, gap_ms: u32) -> Option<Frame> {
        let sym = sym & 0x0F;
        if gap_ms > GAP_RESET_MS {
            self.reset();
        }
        match self.state {
            0 => {
                if sym == SYM_HASH {
                    self.state = 1;
                }
                None
            }
            1 => {
                self.state = if sym == SYM_STAR { 2 } else if sym == SYM_HASH { 1 } else { 0 };
                self.n = 0;
                self.half = None;
                None
            }
            _ => {
                // still preamble?
                if self.n == 0 && self.half.is_none() && sym == SYM_HASH {
                    self.state = 1;
                    return None;
                }
                match self.half.take() {
                    None => {
                        self.half = Some(sym);
                        None
                    }
                    Some(hi) => {
                        if self.n >= MAX_FRAME {
                            self.reset();
                            return None;
                        }
                        self.bytes[self.n] = (hi << 4) | sym;
                        self.n += 1;
                        match frame_len(&self.bytes[..self.n]) {
                            Some(0) => {
                                self.reset();
                                None
                            }
                            Some(total) if self.n >= total => {
                                let f = decode_bytes(&self.bytes[..self.n]);
                                self.reset();
                                f
                            }
                            _ => None,
                        }
                    }
                }
            }
        }
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Reply slot for this radio, so several receivers don't acknowledge at once.
/// Returns a delay in ms; slots are wider than one ack frame on the air.
pub fn reply_delay_ms(me: u8, ack_air_ms: u32) -> u32 {
    300 + (me as u32 % 4) * (ack_air_ms + 400)
}

/// Time on air for `symbols` with the given tone/gap timing.
pub fn air_ms(symbols: usize, tone_ms: u32, gap_ms: u32) -> u32 {
    symbols as u32 * (tone_ms + gap_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(s: &[u8]) -> Frame {
        let mut text = [0u8; MAX_CHARS];
        text[..s.len()].copy_from_slice(s);
        Frame::Msg { from: 0x42, id: 7, len: s.len() as u8, text }
    }

    fn run(f: &Frame) -> Option<Frame> {
        let mut syms = [0u8; MAX_SYMBOLS];
        let n = encode_symbols(f, &mut syms);
        let mut d = Decoder::new();
        let mut out = None;
        for &s in &syms[..n] {
            if let Some(x) = d.push(s, 120) {
                out = Some(x);
            }
        }
        out
    }

    #[test]
    fn roundtrip_message_and_ack() {
        for s in [&b"HI"[..], b"ARE YOU OK?", b"STAY PUT, I'M COMING TO YOU", &[b'Z'; 50][..]] {
            assert_eq!(run(&msg(s)), Some(msg(s)), "{:?}", core::str::from_utf8(s));
        }
        let a = Frame::Ack { from: 1, to: 0xFE, id: 0xEE };
        assert_eq!(run(&a), Some(a));
    }

    #[test]
    fn lowercase_and_unknown_chars() {
        let got = run(&msg(b"ok\x01")).unwrap();
        assert_eq!(got, msg(b"OK?"));
    }

    #[test]
    fn corrupted_symbol_is_rejected() {
        let f = msg(b"ALL OK HERE");
        let mut syms = [0u8; MAX_SYMBOLS];
        let n = encode_symbols(&f, &mut syms);
        for i in 2 * PREAMBLE_PAIRS..n {
            let mut d = Decoder::new();
            let mut bad = syms;
            bad[i] ^= 0x5;
            let out = bad[..n].iter().filter_map(|&s| d.push(s, 120)).next();
            assert_ne!(out, Some(f), "flip at {i} accepted");
        }
    }

    #[test]
    fn late_start_catches_later_preamble_pair() {
        let f = msg(b"YES");
        let mut syms = [0u8; MAX_SYMBOLS];
        let n = encode_symbols(&f, &mut syms);
        let mut d = Decoder::new();
        let out = syms[3..n].iter().filter_map(|&s| d.push(s, 120)).next();
        assert_eq!(out, Some(f));
    }

    #[test]
    fn long_gap_resets() {
        let f = msg(b"NO");
        let mut syms = [0u8; MAX_SYMBOLS];
        let n = encode_symbols(&f, &mut syms);
        let mut d = Decoder::new();
        for (i, &s) in syms[..n].iter().enumerate() {
            let gap = if i == n / 2 { 2000 } else { 120 };
            assert!(d.push(s, gap).is_none());
        }
    }

    #[test]
    fn noise_then_frame() {
        let f = Frame::Ack { from: 9, to: 3, id: 4 };
        let mut syms = [0u8; MAX_SYMBOLS];
        let n = encode_symbols(&f, &mut syms);
        let mut d = Decoder::new();
        for s in [1, 5, 15, 2, 15, 15, 7] {
            d.push(s, 120);
        }
        let out = syms[..n].iter().filter_map(|&s| d.push(s, 120)).next();
        assert_eq!(out, Some(f));
    }

    #[test]
    fn timing_budget() {
        let mut syms = [0u8; MAX_SYMBOLS];
        let n_ack = encode_symbols(&Frame::Ack { from: 1, to: 2, id: 3 }, &mut syms);
        let n_max = encode_symbols(&msg(&[b'A'; 50]), &mut syms);
        // 70 ms tone + 50 ms gap
        assert_eq!(n_ack, ACK_SYMBOLS);
        assert!(air_ms(n_ack, 70, 50) < 2500);
        assert!(air_ms(n_max, 70, 50) < 12_000);
        // reply slots never overlap an ack
        let ack = air_ms(n_ack, 70, 50);
        for a in 0..4u8 {
            for b in (a + 1)..4 {
                let (x, y) = (reply_delay_ms(a, ack), reply_delay_ms(b, ack));
                assert!(x.abs_diff(y) >= ack);
            }
        }
    }
}
