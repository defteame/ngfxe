// SPDX-License-Identifier: MPL-2.0

//! IrPHY's SIR framing (IrPHY 1.4 §5.2): extra BOFs, a BOF, the frame with `0xC0`, `0xC1` and `0x7D` escaped as
//! `0x7D, b ^ 0x20`, the FCS least significant byte first, an EOF. The phone's `irda_hal` builds and unwraps this
//! stream in software.

use alloc::vec;
use alloc::vec::Vec;

// the FCS: CRC-16/X.25 as IrLAP uses it (reflected 0x8408, initial 0xFFFF, complemented), sent least significant
// byte first
use ngfxe_digest::crc::crc16_x25 as fcs16;

/// Beginning of frame.
pub const BOF: u8 = 0xC0;
/// End of frame.
pub const EOF: u8 = 0xC1;
/// Control escape.
pub const CE: u8 = 0x7D;
/// An extra beginning of frame.
pub const XBOF: u8 = 0xFF;
/// The extra BOFs the peer puts in front of a frame.
pub const XBOFS: usize = 10;

/// One frame on the air: `xbofs` extra BOFs, a BOF, the frame and its FCS escaped, an EOF.
#[must_use]
pub fn sir_wrap(frame: &[u8], xbofs: usize) -> Vec<u8> {
    let f = fcs16(frame);
    let mut out = vec![XBOF; xbofs];
    out.push(BOF);
    for &b in frame.iter().chain(f.to_le_bytes().iter()) {
        if matches!(b, BOF | EOF | CE) {
            out.push(CE);
            out.push(b ^ 0x20);
        } else {
            out.push(b);
        }
    }
    out.push(EOF);
    out
}

/// Bytes in, frames out: what lies between a BOF and an EOF, unescaped, kept when its FCS checks (the FCS taken
/// off).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SirUnwrap {
    buf: Vec<u8>,
    inside: bool,
    esc: bool,
    /// Frames dropped: too short, or the FCS failed.
    pub bad: u32,
}

impl SirUnwrap {
    /// An unwrapper outside any frame.
    #[must_use]
    pub fn new() -> SirUnwrap {
        SirUnwrap::default()
    }

    /// A frame has begun and not ended.
    #[must_use]
    pub fn inside(&self) -> bool {
        self.inside
    }

    /// Bytes heard; the frames they complete.
    pub fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        for &b in data {
            if b == BOF {
                self.buf.clear();
                self.inside = true;
                self.esc = false;
            } else if !self.inside {
                continue;
            } else if b == EOF {
                self.inside = false;
                let n = self.buf.len();
                if n >= 4 && fcs16(&self.buf[..n - 2]) == u16::from_le_bytes([self.buf[n - 2], self.buf[n - 1]]) {
                    frames.push(self.buf[..n - 2].to_vec());
                } else {
                    self.bad += 1;
                }
            } else if b == CE {
                self.esc = true;
            } else {
                self.buf.push(if self.esc { b ^ 0x20 } else { b });
                self.esc = false;
            }
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fcs_is_crc16_x25() {
        // the catalogue's check value of CRC-16/IBM-SDLC (X.25): "123456789" -> 0x906E
        assert_eq!(fcs16(b"123456789"), 0x906E);
        // a frame with its FCS appended runs to the residue 0xF0B8 (complemented: 0x0F47)
        let mut f = vec![0xFFu8, 0x93, 0x01, 0x02];
        f.extend_from_slice(&fcs16(&f).to_le_bytes());
        assert_eq!(fcs16(&f), 0x0F47);
    }

    #[test]
    fn a_frame_wraps_and_unwraps_with_its_escapes() {
        let frame = [0xFEu8, 0xBF, 0xC0, 0x7D, 0xC1, 0x00];
        let w = sir_wrap(&frame, 3);
        assert_eq!(&w[..4], &[XBOF, XBOF, XBOF, BOF]);
        assert_eq!(&w[4..8], &[0xFE, 0xBF, CE, 0xE0]);
        assert_eq!(*w.last().expect("an EOF"), EOF);
        let mut u = SirUnwrap::new();
        let (a, b) = w.split_at(7);
        assert!(u.feed(a).is_empty());
        assert!(u.inside());
        assert_eq!(u.feed(b), [frame.to_vec()]);
        assert!(!u.inside());
        // a broken FCS is dropped and counted, and so is a runt
        let mut bad = w.clone();
        let k = bad.len() - 2;
        bad[k] ^= 0x01;
        assert!(u.feed(&bad).is_empty());
        assert!(u.feed(&[BOF, 1, 2, EOF]).is_empty());
        assert_eq!(u.bad, 2);
    }
}
