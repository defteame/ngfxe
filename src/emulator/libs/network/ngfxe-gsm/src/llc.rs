// SPDX-License-Identifier: MPL-2.0

//! GPRS LLC UI frames (3GPP TS 44.064) between the virtual network's SGSN and the handset: the address field (SAPI),
//! the UI control field (N(U), E, PM) and the 24-bit frame check sequence.
//!
//! The FCS is 44.064 §5.5's CRC-24 (G(x) = x^24 + x^23 + x^21 + x^20 + x^19 + x^17 + x^16 + x^15 + x^13 + x^8 + x^7 +
//! x^5 + x^4 + x^2 + 1) over the bits in sending order (least significant first, hence the reflected register), from
//! all ones, complemented, sent low octet first. The handset's frames agree \[C\] (the development target's four
//! ATTACH REQUEST messages, N(U) 0–3, and its ATTACH COMPLETE).

/// SAPI of GPRS mobility management.
pub const SAPI_GMM: u8 = 1;
/// SAPI of user data, QoS 1 (SNDCP).
pub const SAPI_SNDCP3: u8 = 3;
/// SAPI of short messages.
pub const SAPI_SMS: u8 = 7;
/// Octets of the address and UI control fields.
pub const HDR: usize = 3;
/// Octets of the frame check sequence.
pub const FCS: usize = 3;

/// G(x) without x^24, bit-reversed: the register shifts right.
const CRC24_REFLECTED: u32 = 0x00AD_85DD;

/// CRC-24 over `p`, as the FCS field holds it (low octet first).
#[must_use]
pub fn fcs(p: &[u8]) -> u32 {
    let mut c = 0x00FF_FFFFu32;
    for &b in p {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ CRC24_REFLECTED } else { c >> 1 };
        }
    }
    (c ^ 0x00FF_FFFF) & 0x00FF_FFFF
}

/// Writes an unciphered UI frame on `sapi` with N(U) `nu` (9 bits), `info` and the FCS over the whole frame (PM 1)
/// into `out`, which needs `info.len() + 6` octets. Returns its length.
///
/// The address field (44.064 s6.2) is PD 0, C/R, spare 00, SAPI; the network's frames are commands with C/R 1
/// (s6.2.2). The UI control field (s6.3.5) is `110 xx N(U)8..6 | N(U)5..0 E PM`.
pub fn ui(out: &mut [u8], sapi: u8, nu: u16, info: &[u8]) -> u32 {
    let n = info.len();
    out[0] = 0x40 | (sapi & 0x0F);
    out[1] = 0xC0 | ((nu >> 6) & 7) as u8;
    out[2] = (((nu & 0x3F) << 2) | 0x01) as u8;
    out[HDR..HDR + n].copy_from_slice(info);
    let f = fcs(&out[..HDR + n]);
    out[HDR + n] = f as u8;
    out[HDR + n + 1] = (f >> 8) as u8;
    out[HDR + n + 2] = (f >> 16) as u8;
    (HDR + n + FCS) as u32
}

/// A UI frame, as [`parse_ui`] reads it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ui<'a> {
    /// The SAPI.
    pub sapi: u8,
    /// N(U).
    pub nu: u16,
    /// The information field, inside the frame.
    pub info: &'a [u8],
}

/// Reads a frame from the handset: `Some` if its FCS is right and it is an unciphered UI frame.
#[must_use]
pub fn parse_ui(p: &[u8]) -> Option<Ui<'_>> {
    let len = p.len();
    if len < HDR + FCS {
        return None;
    }
    let body = len - FCS;
    let got = u32::from(p[body]) | u32::from(p[body + 1]) << 8 | u32::from(p[body + 2]) << 16;
    if got != fcs(&p[..body]) {
        return None;
    }
    if p[1] & 0xE0 != 0xC0 {
        return None; // not UI
    }
    if p[2] & 0x02 != 0 {
        return None; // ciphered
    }
    Some(Ui {
        sapi: p[0] & 0x0F,
        nu: u16::from(p[1] & 7) << 6 | u16::from(p[2] >> 2),
        info: &p[HDR..body],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The handset's ATTACH REQUEST frame without its FCS (the development target's build), sent four times with
    /// N(U) 0 to 3.
    const ATTACH_REQ: [u8; 40] = [
        0x01, 0xC0, 0x01, 0x08, 0x01, 0x02, 0xE5, 0x40, 0x71, 0x07, 0x02, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54,
        0x76, 0x98, 0x00, 0xF0, 0x00, 0x00, 0xFF, 0x00, 0x0B, 0x15, 0xF3, 0x82, 0x33, 0x4C, 0x22, 0x32, 0x26, 0x44,
        0xA1, 0x90, 0x17, 0x16,
    ];

    /// The FCS of the handset's four ATTACH REQUEST frames, its ATTACH COMPLETE read back (a flipped bit refused), and
    /// the SGSN's ATTACH ACCEPT framed as the handset accepted it.
    #[test]
    fn llc_frames() {
        let mut f = [0u8; 43];
        f[..40].copy_from_slice(&ATTACH_REQ);
        let want: [[u8; 3]; 4] = [
            [0xC4, 0x60, 0x2B],
            [0xDF, 0x81, 0x4C],
            [0xF2, 0xA2, 0xE4],
            [0xE9, 0x43, 0x83],
        ];
        for (k, w) in want.iter().enumerate() {
            f[2] = 0x01 | ((k as u8) << 2); // N(U) k, E 0, PM 1
            let c = fcs(&f[..40]);
            assert_eq!(c, u32::from(w[0]) | u32::from(w[1]) << 8 | u32::from(w[2]) << 16);
        }
        let complete = [0x01u8, 0xC0, 0x05, 0x08, 0x03, 0x8D, 0x8A, 0x47];
        let u = parse_ui(&complete).unwrap();
        assert!(u.sapi == 1 && u.nu == 1 && u.info == [0x08, 0x03]);
        let mut bad = complete;
        bad[7] ^= 1;
        assert!(parse_ui(&bad).is_none());

        // ATTACH ACCEPT: SAPI 1 command (C/R 1), N(U) 0, PM 1, FCS 40 53 A6.
        let acc = [
            0x08u8, 0x02, 0x01, 0x49, 0x04, 0x00, 0xF1, 0x10, 0x00, 0x01, 0x01, 0x17, 0x16, 0x18, 0x05, 0xF4, 0xC0,
            0x00, 0x00, 0x01,
        ];
        let mut out = [0u8; 26];
        assert_eq!(ui(&mut out, SAPI_GMM, 0, &acc), 26);
        assert!(out[0] == 0x41 && out[1] == 0xC0 && out[2] == 0x01);
        assert_eq!(out[3..23], acc);
        assert!(out[23] == 0x40 && out[24] == 0x53 && out[25] == 0xA6);
        assert_eq!(ui(&mut out, 3, 0x1FF, &[]), 6);
        assert!(out[0] == 0x43 && out[1] == 0xC7 && out[2] == 0xFD);
    }
}
