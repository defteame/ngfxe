// SPDX-License-Identifier: MPL-2.0

//! PPP's frames on a byte line (RFC 1662, "HDLC-like framing"): a flag, the address and control octets, the protocol,
//! the information, a frame check sequence (least significant octet first) and a flag, with an octet that would be
//! misread sent as `0x7D, octet ^ 0x20`.

use alloc::vec::Vec;

// the FCS-16 (RFC 1662 §C.2): reflected 0x8408, initial 0xFFFF, complemented
use ngfxe_digest::crc::crc16_x25 as fcs16;

/// The flag between frames.
pub const FLAG: u8 = 0x7E;
/// The control escape.
pub const ESCAPE: u8 = 0x7D;
/// The address octet: all stations.
const ADDRESS: u8 = 0xFF;
/// The control octet: unnumbered information.
const CONTROL: u8 = 0x03;
/// The longest frame taken, octets \[S\]: past the 1,500 of an information field, with room to spare.
const FRAME_MAX: usize = 4_096;

/// What the far end asked of the frames sent to it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Style {
    /// The control characters it wants escaped, a bit each (the async control character map, RFC 1662 §7.1).
    pub accm: u32,
    /// It takes a protocol below 0x100 in one octet (RFC 1661 §6.5).
    pub short_protocol: bool,
    /// It takes frames without the address and control octets (RFC 1661 §6.6).
    pub short_header: bool,
}

impl Style {
    /// Before anything is agreed, and for the link's own negotiation at any time (RFC 1662 §7).
    pub const PLAIN: Style = Style {
        accm: 0xFFFF_FFFF,
        short_protocol: false,
        short_header: false,
    };
}

/// Appends the frame of `information` under `protocol` to `out`.
pub fn wrap(out: &mut Vec<u8>, protocol: u16, information: &[u8], style: Style) {
    let mut f = Vec::with_capacity(information.len() + 6);
    if !style.short_header {
        f.extend_from_slice(&[ADDRESS, CONTROL]);
    }
    let [hi, lo] = protocol.to_be_bytes();
    if hi != 0 || !style.short_protocol {
        f.push(hi);
    }
    f.push(lo);
    f.extend_from_slice(information);
    let fcs = fcs16(&f);
    f.extend_from_slice(&fcs.to_le_bytes());
    out.push(FLAG);
    for b in f {
        let mapped = b < 0x20 && style.accm >> b & 1 != 0;
        if mapped || b == FLAG || b == ESCAPE {
            out.extend_from_slice(&[ESCAPE, b ^ 0x20]);
        } else {
            out.push(b);
        }
    }
    out.push(FLAG);
}

/// Bytes in, frames out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unwrap {
    buf: Vec<u8>,
    escaped: bool,
    /// The frame under way is too long: dropped up to the next flag.
    over: bool,
    /// Frames dropped: too short, too long, cut off, or with a wrong check sequence.
    pub bad: u32,
}

impl Unwrap {
    /// Bytes heard; the frames they complete, each its protocol and information.
    pub fn feed(&mut self, data: &[u8]) -> Vec<(u16, Vec<u8>)> {
        let mut frames = Vec::new();
        for &b in data {
            match b {
                FLAG => {
                    let whole = !self.escaped && !self.over;
                    let f = core::mem::take(&mut self.buf);
                    self.escaped = false;
                    self.over = false;
                    match read(&f).filter(|_| whole) {
                        Some(got) => frames.push(got),
                        // two flags with nothing between them are no frame
                        None if f.is_empty() && whole => {}
                        None => self.bad = self.bad.wrapping_add(1),
                    }
                }
                _ if self.over => {}
                ESCAPE => self.escaped = true,
                _ if self.buf.len() >= FRAME_MAX => self.over = true,
                _ => {
                    self.buf.push(if self.escaped { b ^ 0x20 } else { b });
                    self.escaped = false;
                }
            }
        }
        frames
    }
}

/// A frame's protocol and information, its escapes undone, when its check sequence is right.
fn read(f: &[u8]) -> Option<(u16, Vec<u8>)> {
    let (body, fcs) = f.split_last_chunk::<2>()?;
    if fcs16(body) != u16::from_le_bytes(*fcs) {
        return None;
    }
    let body = body.strip_prefix(&[ADDRESS, CONTROL]).unwrap_or(body);
    // a protocol's last octet is odd and any before it even (RFC 1661 §2)
    match body {
        [lo, rest @ ..] if lo & 1 != 0 => Some((u16::from(*lo), rest.to_vec())),
        [hi, lo, rest @ ..] => Some((u16::from_be_bytes([*hi, *lo]), rest.to_vec())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// A Configure-Request of LCP without options, with its check sequence.
    const EMPTY_REQUEST: [u8; 10] = [0xFF, 0x03, 0xC0, 0x21, 0x01, 0x01, 0x00, 0x04, 0xD1, 0xB5];

    #[test]
    fn a_frame_escapes_what_it_must_and_reads_back() {
        let mut out = Vec::new();
        wrap(&mut out, 0xC021, &EMPTY_REQUEST[4..8], Style::PLAIN);
        // the control octet and the four of the packet go escaped
        assert_eq!(
            out,
            [
                0x7E, 0xFF, 0x7D, 0x23, 0xC0, 0x21, 0x7D, 0x21, 0x7D, 0x21, 0x7D, 0x20, 0x7D, 0x24, 0xD1, 0xB5, 0x7E
            ]
        );
        let mut u = Unwrap::default();
        let (a, b) = out.split_at(6);
        assert!(u.feed(a).is_empty());
        assert_eq!(u.feed(b), [(0xC021, EMPTY_REQUEST[4..8].to_vec())]);
        assert_eq!(u.bad, 0);
    }

    #[test]
    fn the_short_forms_leave_out_what_the_far_end_allows() {
        let style = Style {
            accm: 0,
            short_protocol: true,
            short_header: true,
        };
        let mut out = Vec::new();
        wrap(&mut out, 0x0021, &[0x45, 0x00, 0x7E, 0x7D], style);
        assert_eq!(&out[..8], &[0x7E, 0x21, 0x45, 0x00, 0x7D, 0x5E, 0x7D, 0x5D]);
        assert_eq!(Unwrap::default().feed(&out), [(0x0021, vec![0x45, 0x00, 0x7E, 0x7D])]);
        // a protocol of two octets keeps both
        out.clear();
        wrap(&mut out, 0xC021, &[], style);
        assert_eq!(&out[..3], &[0x7E, 0xC0, 0x21]);
    }

    #[test]
    fn a_damaged_frame_is_dropped_and_the_next_one_read() {
        let mut good = Vec::new();
        wrap(&mut good, 0x0021, b"packet", Style::PLAIN);
        let mut u = Unwrap::default();
        let mut hurt = good.clone();
        hurt[6] ^= 0x10;
        assert!(u.feed(&hurt).is_empty());
        assert!(u.feed(&[0x55, FLAG]).is_empty(), "too short");
        assert!(u.feed(&[1, 2, 3, ESCAPE, FLAG]).is_empty(), "cut off (§4.3)");
        assert!(u.feed(&vec![0x41; FRAME_MAX + 9]).is_empty());
        assert_eq!(u.feed(&good), [(0x0021, b"packet".to_vec())], "after one too long");
        assert_eq!(u.bad, 4);
        // one flag may end a frame and begin the next
        let mut two = good.clone();
        two.extend_from_slice(&good[1..]);
        assert_eq!(u.feed(&two).len(), 2);
    }
}
