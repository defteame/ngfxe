// SPDX-License-Identifier: MPL-2.0

//! The short-message layers on a dedicated channel: the connection (CP) and relay (RP) protocols of 3GPP TS 24.011,
//! and the TS 23.040 transfer-layer PDUs SMS-DELIVER (to the handset) and SMS-SUBMIT (from it).
//!
//! A host address is digits with a leading `'+'` for an international number (type of number 1), otherwise unknown
//! (0); the numbering plan is ISDN/E.164 (1) either way. NUL-terminated strings follow [`crate::ie`]'s rule.

use crate::ie::{bcd_decode, bcd_encode, gsm7_pack, gsm7_unpack};

/// Most septets in one default-alphabet short message.
pub const TEXT_MAX: usize = 160;
/// Most digits in an address.
pub const ADDR_MAX: usize = 20;

/// CP-DATA (24.011 s8.1.3).
pub const CP_DATA: u8 = 0x01;
/// CP-ACK.
pub const CP_ACK: u8 = 0x04;
/// CP-ERROR.
pub const CP_ERROR: u8 = 0x10;

/// RP-DATA, mobile to network (24.011 s8.2.2).
pub const RP_DATA_MS: u8 = 0x00;
/// RP-DATA, network to mobile.
pub const RP_DATA_NET: u8 = 0x01;
/// RP-ACK, mobile to network.
pub const RP_ACK_MS: u8 = 0x02;
/// RP-ACK, network to mobile.
pub const RP_ACK_NET: u8 = 0x03;
/// RP-ERROR, mobile to network.
pub const RP_ERROR_MS: u8 = 0x04;
/// RP-ERROR, network to mobile.
pub const RP_ERROR_NET: u8 = 0x05;

const TON_NPI_INTL: u8 = 0x91; // international, ISDN/E.164
const TON_NPI_UNKNOWN: u8 = 0x81; // unknown, ISDN/E.164

/// The digits of `num` past a leading `'+'` and whether it is international; `None` for a non-digit or more than
/// [`ADDR_MAX`] digits.
fn digits_of(num: &[u8]) -> Option<(&[u8], bool)> {
    let intl = num.first() == Some(&b'+');
    let d = if intl { &num[1..] } else { num };
    if d.len() > ADDR_MAX || !d.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some((d, intl))
}

/// TP address, 23.040 s9.1.2.5: `[digit count][TON/NPI][BCD]` into `o`. Returns the octets written, 0 if `num` is
/// not a number or does not fit.
pub fn tp_addr(num: &[u8], o: &mut [u8]) -> u32 {
    let Some((d, intl)) = digits_of(num) else { return 0 };
    let n = d.len();
    if n == 0 || o.len() < 2 + n.div_ceil(2) {
        return 0;
    }
    o[0] = n as u8;
    o[1] = if intl { TON_NPI_INTL } else { TON_NPI_UNKNOWN };
    2 + bcd_encode(d, &mut o[2..])
}

/// RP address, 24.011 s8.2.5.1-2: `[octets][TON/NPI][BCD]`; an empty `num` is the zero-length address. Returns the
/// octets written, 0 if `num` is not a number or does not fit.
pub fn rp_addr(num: &[u8], o: &mut [u8]) -> u32 {
    if num.is_empty() {
        if o.is_empty() {
            return 0;
        }
        o[0] = 0;
        return 1;
    }
    let Some((d, intl)) = digits_of(num) else { return 0 };
    let n = d.len();
    if n == 0 || o.len() < 2 + n.div_ceil(2) {
        return 0;
    }
    o[1] = if intl { TON_NPI_INTL } else { TON_NPI_UNKNOWN };
    let k = bcd_encode(d, &mut o[2..]);
    o[0] = (1 + k) as u8;
    2 + k
}

/// Decodes a TP address (`tp`: the first octet counts digits) or an RP one (it counts octets) from `o` into `num`,
/// `'+'` first when international. Returns the octets it occupies, 0 when malformed. The PC layer's copy of the RP
/// form is `ngfxe_pc::fbus::decode::gsm_number`; `tests/tests/gsm_text.rs` holds the two equal.
pub fn addr_decode(o: &[u8], tp: bool, num: &mut [u8]) -> u32 {
    let len = o.len() as u32;
    let cap = num.len();
    if len < 1 || cap < 2 {
        return 0;
    }
    if !tp && o[0] == 0 {
        num[0] = 0;
        return 1;
    }
    let o0 = u32::from(o[0]);
    let octets = if tp { o0.div_ceil(2) } else { o0 - 1 };
    let total = if tp { 2 + octets } else { 1 + o0 };
    if total > len || octets > (ADDR_MAX / 2) as u32 {
        return 0;
    }
    let mut k = 0usize;
    if (o[1] >> 4) & 7 == 1 {
        num[k] = b'+';
        k += 1;
    }
    bcd_decode(&o[2..2 + octets as usize], &mut num[k..]);
    total
}

/// 23.040 s9.2.3.11: two decimal digits in swapped nibbles.
const fn semi(v: u32) -> u8 {
    (((v % 10) << 4) | ((v / 10) % 10)) as u8
}

/// The service centre time stamp, 23.040 s9.2.3.11, for `secs` seconds after 2000-01-01 00:00:00, time zone 0. The
/// calendar (proleptic Gregorian, by 400-year eras of 146,097 days, years counted from March) is `ngfxe_host::clock`'s
/// `civil_from_days`, kept here as a `const` copy because the radio layer may not reach the host services;
/// `tests/tests/copies.rs` holds the two equal.
#[must_use]
pub const fn scts(secs: u64) -> [u8; 7] {
    let day = secs / 86400 + 10957; // 2000-01-01
    let tod = (secs % 86400) as u32;
    let z = day + 719_468;
    let era = z / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dd = doy - (153 * mp + 2) / 5 + 1;
    let mm = if mp < 10 { mp + 3 } else { mp - 9 };
    let yy = yoe as u64 + era * 400 + if mm <= 2 { 1 } else { 0 };
    [
        semi((yy % 100) as u32),
        semi(mm),
        semi(dd),
        semi(tod / 3600),
        semi(tod / 60 % 60),
        semi(tod % 60),
        0x00, // GMT
    ]
}

/// SMS-DELIVER, 23.040 s9.2.2.1: from `from`, `text` in the default alphabet, no more messages waiting, time stamp
/// `scts`. Returns the octets written into `o`, 0 when `from` is not a number, `text` is longer than [`TEXT_MAX`] or
/// it does not fit.
pub fn deliver(from: &[u8], text: &[u8], scts: &[u8; 7], o: &mut [u8]) -> u32 {
    let cap = o.len();
    if cap < 1 || text.len() > TEXT_MAX {
        return 0;
    }
    let mut k = 0usize;
    o[k] = 0x04; // SMS-DELIVER, no more messages waiting
    k += 1;
    let a = tp_addr(from, &mut o[k..]);
    if a == 0 {
        return 0;
    }
    k += a as usize;
    if cap < k + 10 {
        return 0;
    }
    o[k] = 0x00; // TP-PID: plain short message
    k += 1;
    o[k] = 0x00; // TP-DCS: default alphabet, no class
    k += 1;
    o[k..k + 7].copy_from_slice(scts);
    k += 7;
    let (ud, septets) = gsm7_pack(text, &mut o[k + 1..]);
    if ud == 0 && !text.is_empty() {
        return 0;
    }
    o[k] = septets as u8;
    k += 1;
    k as u32 + ud
}

/// Most octets of 8-bit user data in one short message, header included (23.040 s9.2.3.16: TP-UDL counts octets for
/// 8-bit data; s9.2.3.24: at most 140).
pub const UD_MAX: usize = 140;
/// TP-DCS: 8-bit data, no message class (23.038 s4, coding group `00xx`: bits 3..2 `01`).
pub const DCS_8BIT: u8 = 0x04;
/// TP-DCS: 8-bit data, class 1, ME-specific (23.038 s4, coding group `1111`: bit 2 set, class 1).
pub const DCS_8BIT_CLASS1: u8 = 0xF5;
/// User data header IEI: concatenated short messages, 8-bit reference (23.040 s9.2.3.24.1).
pub const IEI_CONCAT8: u8 = 0x00;
/// User data header IEI: application port addressing, 16-bit ports (23.040 s9.2.3.24.4).
pub const IEI_PORTS16: u8 = 0x05;

/// Application port addressing, 16-bit (23.040 s9.2.3.24.4): `[IEI 05][04][destination][originator]`, ports
/// big-endian.
#[must_use]
pub const fn ie_ports16(dst: u16, src: u16) -> [u8; 6] {
    let (d, s) = (dst.to_be_bytes(), src.to_be_bytes());
    [IEI_PORTS16, 4, d[0], d[1], s[0], s[1]]
}

/// Concatenated short messages, 8-bit reference (23.040 s9.2.3.24.1): `[IEI 00][03][reference][parts][this part]`,
/// the parts counted from 1.
#[must_use]
pub const fn ie_concat8(reference: u8, parts: u8, seq: u8) -> [u8; 5] {
    [IEI_CONCAT8, 3, reference, parts, seq]
}

/// SMS-DELIVER with 8-bit user data (23.040 s9.2.2.1): from `from`, TP-PID `pid`, TP-DCS `dcs` (8-bit, so TP-UDL
/// counts octets), time stamp `scts`, no more messages waiting, TP-UD `ud` as given, and TP-UDHI set when `udhi`
/// (`ud`'s first octet is then the header length, s9.2.3.24). Returns the octets written into `o`, 0 when `from` is
/// not a number, `ud` is longer than [`UD_MAX`] or it does not fit.
pub fn deliver_data(from: &[u8], pid: u8, dcs: u8, scts: &[u8; 7], udhi: bool, ud: &[u8], o: &mut [u8]) -> u32 {
    let cap = o.len();
    if cap < 1 || ud.len() > UD_MAX {
        return 0;
    }
    o[0] = 0x04 | if udhi { 0x40 } else { 0 }; // SMS-DELIVER, no more messages waiting, TP-UDHI
    let a = tp_addr(from, &mut o[1..]) as usize;
    if a == 0 {
        return 0;
    }
    let k = 1 + a;
    let n = k + 2 + 7 + 1 + ud.len();
    if cap < n {
        return 0;
    }
    o[k] = pid;
    o[k + 1] = dcs;
    o[k + 2..k + 9].copy_from_slice(scts);
    o[k + 9] = ud.len() as u8;
    o[k + 10..n].copy_from_slice(ud);
    n as u32
}

/// The fields of an SMS-SUBMIT (23.040 s9.2.2.2) the host reads.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SmsSubmit {
    /// TP-MR.
    pub mr: u8,
    /// TP-DCS.
    pub dcs: u8,
    /// TP-DA, NUL-terminated.
    pub to: [u8; ADDR_MAX + 2],
    /// TP-UD as ASCII (`'?'` for a character with none), NUL-terminated; empty for 8-bit data.
    pub text: [u8; TEXT_MAX + 1],
}

impl Default for SmsSubmit {
    fn default() -> Self {
        SmsSubmit {
            mr: 0,
            dcs: 0,
            to: [0; ADDR_MAX + 2],
            text: [0; TEXT_MAX + 1],
        }
    }
}

/// Decodes an SMS-SUBMIT `t`: `None` if the TPDU is not one, or is malformed.
#[must_use]
pub fn submit_decode(t: &[u8]) -> Option<SmsSubmit> {
    let mut s = SmsSubmit::default();
    let len = t.len();
    if len < 7 || t[0] & 3 != 1 {
        return None;
    }
    let udhi = t[0] & 0x40 != 0;
    let vpf = (t[0] >> 3) & 3;
    let mut k = 1usize;
    s.mr = t[k];
    k += 1;
    let a = addr_decode(&t[k..], true, &mut s.to);
    if a == 0 {
        return None;
    }
    k += a as usize;
    if k + 2 > len {
        return None;
    }
    k += 1; // TP-PID
    s.dcs = t[k];
    k += 1;
    k += match vpf {
        2 => 1,
        0 => 0,
        _ => 7,
    }; // TP-VP
    if k + 1 > len {
        return None;
    }
    let udl = usize::from(t[k]);
    k += 1;
    let ud = &t[k..];
    let avail = len - k;
    if s.dcs & 0x0C == 0x08 {
        // UCS2: UDL in octets
        let end = udl.min(avail);
        let mut i = if udhi && end != 0 { usize::from(ud[0]) + 1 } else { 0 };
        let mut j = 0usize;
        while i + 1 < end && j < TEXT_MAX {
            let c = u16::from(ud[i]) << 8 | u16::from(ud[i + 1]);
            s.text[j] = if (0x20..0x7F).contains(&c) { c as u8 } else { b'?' };
            j += 1;
            i += 2;
        }
        s.text[j] = 0;
        return Some(s);
    }
    if s.dcs & 0x0C != 0x00 {
        return Some(s); // 8-bit data: no text
    }
    if (udl * 7).div_ceil(8) > avail || udl > TEXT_MAX + 8 {
        return None;
    }
    let mut all = [0u8; TEXT_MAX + 9];
    gsm7_unpack(ud, udl as u32, &mut all);
    // A user data header occupies whole septets, padded (23.040 s9.2.3.24).
    let skip = if udhi && avail != 0 {
        ((usize::from(ud[0]) + 1) * 8).div_ceil(7)
    } else {
        0
    };
    let n = crate::ie::cstr(&all).len();
    if skip < n {
        let m = (n - skip).min(TEXT_MAX);
        s.text[..m].copy_from_slice(&all[skip..skip + m]);
        s.text[m] = 0;
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ie::cstr;

    /// Worked cases: 23.040 time stamps (one a leap day), TP and RP addresses, an SMS-DELIVER and a phone's
    /// SMS-SUBMIT.
    #[test]
    fn sms_codec() {
        // 23.040 s9.2.3.11: 2026-01-01 00:00:00 and a leap day.
        let o = scts(9497 * 86400);
        assert!(o[0] == 0x62 && o[1] == 0x10 && o[2] == 0x10 && o[3] == 0 && o[6] == 0);
        let o = scts(8825 * 86400 + 12 * 3600 + 34 * 60 + 56); // 2024-02-29
        assert_eq!(o[..6], [0x42, 0x20, 0x92, 0x21, 0x43, 0x65]);
        // Addresses: TP counts digits, RP counts octets.
        let mut o = [0u8; 64];
        assert_eq!(tp_addr(b"+15551234", &mut o), 6);
        assert!(o[0] == 8 && o[1] == 0x91 && o[2] == 0x51 && o[5] == 0x43);
        assert_eq!(rp_addr(b"12345", &mut o), 5);
        assert!(o[0] == 4 && o[1] == 0x81 && o[4] == 0xF5);
        let mut num = [0u8; 24];
        assert_eq!(addr_decode(&o[..5], false, &mut num), 5);
        assert_eq!(cstr(&num), b"12345");
        assert_eq!(tp_addr(b"12a", &mut o), 0);
        // SMS-DELIVER: MTI 0, no more messages, the originator, PID/DCS 0, the time stamp, "Hi" in two septets.
        let st = [0x62u8, 0x10, 0x10, 0, 0, 0, 0];
        let n = deliver(b"+15551234", b"Hi", &st, &mut o) as usize;
        assert_eq!(n, 1 + 6 + 2 + 7 + 1 + 2);
        assert!(o[0] == 0x04 && o[7] == 0 && o[8] == 0 && o[16] == 2);
        assert!(o[17] == 0xC8 && o[18] == 0x34); // 'H' 'i' packed
        // SMS-SUBMIT from a phone: VPF relative, to 12345, "Test".
        let sub = [
            0x11u8, 0x07, 0x05, 0x81, 0x21, 0x43, 0xF5, 0x00, 0x00, 0xA7, 0x04, 0xD4, 0xF2, 0x9C, 0x0E,
        ];
        let s = submit_decode(&sub).unwrap();
        assert_eq!(s.mr, 7);
        assert_eq!(cstr(&s.to), b"12345");
        assert_eq!(cstr(&s.text), b"Test");
        assert_eq!(submit_decode(&o[..n]), None); // an SMS-DELIVER is refused
    }

    /// 23.040 s9.2.2.1 and s9.2.3.24: an 8-bit SMS-DELIVER with a port-addressing header, octet by octet.
    #[test]
    fn an_8bit_deliver_with_a_header() {
        assert_eq!(ie_ports16(49999, 49154), [0x05, 0x04, 0xC3, 0x4F, 0xC0, 0x02]);
        assert_eq!(ie_ports16(2948, 9200), [0x05, 0x04, 0x0B, 0x84, 0x23, 0xF0]);
        assert_eq!(ie_concat8(0x2A, 3, 1), [0x00, 0x03, 0x2A, 0x03, 0x01]);
        let st = [0x62u8, 0x10, 0x10, 0, 0, 0, 0];
        let ud = [0x06u8, 0x05, 0x04, 0xC3, 0x4F, 0xC0, 0x02, 0xAB];
        let mut o = [0u8; 64];
        let n = deliver_data(b"+15551234", 0x00, DCS_8BIT_CLASS1, &st, true, &ud, &mut o) as usize;
        assert_eq!(n, 1 + 6 + 2 + 7 + 1 + ud.len());
        assert_eq!(o[0], 0x44, "SMS-DELIVER, no more messages waiting, TP-UDHI");
        assert_eq!(&o[7..9], &[0x00, 0xF5], "TP-PID, TP-DCS");
        assert_eq!(o[16], 8, "TP-UDL counts octets, the header's included");
        assert_eq!(&o[17..n], &ud);
        assert_eq!(
            deliver_data(b"+15551234", 0, DCS_8BIT, &st, false, &ud, &mut o) as usize,
            n
        );
        assert_eq!(o[0], 0x04, "no header, no TP-UDHI");
        assert_eq!(deliver_data(b"x", 0, DCS_8BIT, &st, false, &ud, &mut o), 0);
        assert_eq!(
            deliver_data(b"1", 0, DCS_8BIT, &st, false, &[0; UD_MAX + 1], &mut [0; 200]),
            0
        );
        assert_eq!(
            deliver_data(b"1", 0, DCS_8BIT, &st, false, &ud, &mut o[..20]),
            0,
            "too small"
        );
        let full = [0u8; UD_MAX];
        assert_eq!(
            deliver_data(b"1", 0, DCS_8BIT, &st, false, &full, &mut [0; 200]),
            1 + 3 + 2 + 7 + 1 + 140
        );
    }

    #[test]
    fn the_empty_rp_address() {
        let mut o = [9u8; 4];
        assert_eq!(rp_addr(b"", &mut o), 1);
        assert_eq!(o[0], 0);
        assert_eq!(rp_addr(b"", &mut []), 0);
        let mut num = [7u8; 4];
        assert_eq!(addr_decode(&[0], false, &mut num), 1);
        assert_eq!(num[0], 0);
    }
}
