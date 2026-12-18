// SPDX-License-Identifier: MPL-2.0

//! Information elements of 3GPP TS 44.018 and 24.008, the GSM 7-bit default alphabet of TS 23.038, and BCD digits.
//!
//! An output buffer's length is its capacity. A string argument is its bytes up to the NUL ([`cstr`]). A function
//! that writes a NUL-terminated string writes the string and its NUL and leaves the bytes after it untouched: such
//! buffers are saved whole, stale tail included.

use ngfxe_emu_core::sms::{ESCAPE, GSM7, GSM7_MORE, sent};

/// The bytes of `b` before its first NUL (all of `b` when there is none).
#[must_use]
pub fn cstr(b: &[u8]) -> &[u8] {
    match b.iter().position(|&c| c == 0) {
        Some(n) => &b[..n],
        None => b,
    }
}

/// Writes `src` and a NUL into `dst`, leaving the rest of `dst` as it was.
///
/// # Panics
///
/// When `src` and its NUL do not fit; callers check the length first.
pub fn strcpy(dst: &mut [u8], src: &[u8]) {
    dst[..src.len()].copy_from_slice(src);
    dst[src.len()] = 0;
}

/// [`strcpy`] that cuts `src` to leave room for the NUL instead of panicking; an empty `dst` is left untouched.
pub fn strcpy_cut(dst: &mut [u8], src: &[u8]) {
    let n = src.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&src[..n]);
    if let Some(z) = dst.get_mut(n) {
        *z = 0;
    }
}

/// Location Area Identification, 24.008 10.5.1.3 (5 octets).
pub fn lai(mcc: u16, mnc: u16, mnc3: bool, lac: u16, o: &mut [u8]) {
    let c1 = (mcc / 100 % 10) as u8;
    let c2 = (mcc / 10 % 10) as u8;
    let c3 = (mcc % 10) as u8;
    let (n1, n2, n3) = if mnc3 {
        ((mnc / 100 % 10) as u8, (mnc / 10 % 10) as u8, (mnc % 10) as u8)
    } else {
        ((mnc / 10 % 10) as u8, (mnc % 10) as u8, 0xF)
    };
    o[0] = (c2 << 4) | c1;
    o[1] = (n3 << 4) | c3;
    o[2] = (n2 << 4) | n1;
    o[3] = (lac >> 8) as u8;
    o[4] = lac as u8;
}

/// A frequency list in "bit map 0" format, 44.018 10.5.2.1b.2 (16 octets): ARFCN n in 1..124 is bit (n − 1) mod 8
/// of octet 16 − (n − 1) div 8.
pub fn bitmap0(arfcn: u16, o: &mut [u8]) {
    o[..16].fill(0);
    if (1..=124).contains(&arfcn) {
        o[15 - usize::from((arfcn - 1) >> 3)] |= 1u8 << ((arfcn - 1) & 7);
    }
}

/// RACH Control Parameters, 44.018 10.5.2.29 (3 octets): max retrans 4 (10b), Tx-integer 8 (0101b), not barred,
/// re-establishment not allowed (RE = 1); every access class allowed.
pub fn rach_ctl(o: &mut [u8]) {
    o[0] = (2 << 6) | (5 << 2) | 1;
    o[1] = 0x00;
    o[2] = 0x00;
}

/// Cell Selection Parameters, 44.018 10.5.2.4 (2 octets): hysteresis 4 dB (2), MS-TXPWR-MAX-CCH 5,
/// RXLEV-ACCESS-MIN 0 (−110 dBm).
pub fn cell_sel(o: &mut [u8]) {
    o[0] = (2 << 5) | 5;
    o[1] = 0x00;
}

/// Mobile Identity, 24.008 10.5.1.4, from its value part `v`: an IMSI's or IMEI's digits into `digits`
/// (NUL-terminated; empty for a TMSI), a TMSI (type 4) into `tmsi`. Returns the identity type, 0 when malformed.
pub fn mi_decode(v: &[u8], digits: Option<&mut [u8]>, tmsi: Option<&mut u32>) -> u8 {
    let len = v.len();
    if len < 1 {
        return 0;
    }
    let ty = v[0] & 7;
    if ty == 4 {
        if len < 5 {
            return 0;
        }
        if let Some(t) = tmsi {
            *t = u32::from(v[1]) << 24 | u32::from(v[2]) << 16 | u32::from(v[3]) << 8 | u32::from(v[4]);
        }
        if let Some(d) = digits
            && !d.is_empty()
        {
            d[0] = 0;
        }
        return ty;
    }
    // IMSI/IMEI: first digit in the high nibble of octet 1, then pairs low nibble first; odd/even indicator bit 3
    // of octet 1; 0xF filler.
    if let Some(d) = digits
        && !d.is_empty()
    {
        let cap = d.len();
        let mut k = 0usize;
        d[k] = b'0'.wrapping_add(v[0] >> 4);
        k += 1;
        let mut i = 1usize;
        while i < len && k + 2 < cap {
            let lo = v[i] & 0xF;
            let hi = v[i] >> 4;
            if lo <= 9 {
                d[k] = b'0' + lo;
                k += 1;
            }
            if hi <= 9 {
                d[k] = b'0' + hi;
                k += 1;
            }
            i += 1;
        }
        d[if k < cap { k } else { cap - 1 }] = 0;
    }
    ty
}

/// The value part of a Mobile Identity type 1 (IMSI): the first digit in octet 1's high nibble with the odd/even
/// indicator and the type, then pairs low nibble first, 0xF-filled. Returns the octets (at most 8), 0 when `imsi` is
/// not 1..15 digits.
pub fn mi_imsi(imsi: &[u8], o: &mut [u8]) -> u32 {
    let n = imsi.len();
    if !(1..=15).contains(&n) || !imsi.iter().all(u8::is_ascii_digit) {
        return 0;
    }
    o[0] = ((imsi[0] - b'0') << 4) | if n % 2 == 1 { 0x08 } else { 0 } | 0x01;
    let mut k = 1usize;
    let mut i = 1usize;
    while i < n {
        let lo = imsi[i] - b'0';
        let hi = if i + 1 < n { imsi[i + 1] - b'0' } else { 0xF };
        o[k] = (hi << 4) | lo;
        k += 1;
        i += 2;
    }
    k as u32
}

/// The default-alphabet (23.038) septet of an ASCII character, `'?'` where it has none.
const fn gsm7_of(c: u8) -> u8 {
    match c {
        b'@' => 0x00,
        b'$' => 0x02,
        b'_' => 0x11,
        b'\n' => 0x0A,
        b'\r' => 0x0D,
        0x20..=0x23 | 0x25..=0x3F | b'A'..=b'Z' | b'a'..=b'z' => c,
        _ => b'?',
    }
}

/// Writes septet number `at` of packed text into `out` (23.038 s6.1.2.1.1), whose octets there are still clear.
pub(crate) fn put_septet(out: &mut [u8], at: usize, septet: u8) {
    let (octet, bit) = (at * 7 / 8, at * 7 % 8);
    let s = septet & 0x7F;
    out[octet] |= s << bit;
    if bit > 1 {
        out[octet + 1] |= s >> (8 - bit);
    }
}

/// Septet number `at` of packed text.
const fn septet_at(inp: &[u8], at: usize) -> u8 {
    let (octet, bit) = (at * 7 / 8, at * 7 % 8);
    let low = inp[octet] >> bit;
    let high = if bit > 1 { inp[octet + 1] << (8 - bit) } else { 0 };
    (low | high) & 0x7F
}

/// Packs ASCII `text` into GSM 7-bit septets in `out` (23.038 s6.1.2.1.1), `'?'` for a character outside the default
/// alphabet. Returns `(octets, septets)`, `(0, 0)` when it does not fit.
pub fn gsm7_pack(text: &[u8], out: &mut [u8]) -> (u32, u32) {
    let n = text.len() as u32;
    let bytes = n.wrapping_mul(7).wrapping_add(7) / 8;
    if bytes as usize > out.len() {
        return (0, 0);
    }
    out[..bytes as usize].fill(0);
    for (i, &c) in text.iter().enumerate() {
        put_septet(out, i, gsm7_of(c));
    }
    (bytes, n)
}

/// Unpacks `septets` septets of `inp`, from septet `first` on, into `out` as NUL-terminated UTF-8 ([`put_text`]);
/// returns the octets before the NUL. An escape and the septet after it are one character of the second table, or the
/// first table's where the second has none (23.038 s6.2.1.1). `inp` must hold the septets' octets. The wire layer's
/// copy is `ngfxe_phonet::text::gsm7`; `tests/tests/gsm_text.rs` holds the two equal.
pub fn gsm7_unpack(inp: &[u8], first: u32, septets: u32, out: &mut [u8]) -> u32 {
    let mut escaped = false;
    let chars = (first..first + septets).filter_map(|i| {
        let s = septet_at(inp, i as usize);
        if s == ESCAPE && !escaped {
            escaped = true;
            return None;
        }
        let second = GSM7_MORE.iter().find(|&&(k, _)| escaped && k == s).map(|&(_, c)| c);
        escaped = false;
        second.or_else(|| GSM7.chars().nth(usize::from(s)))
    });
    put_text(out, chars)
}

/// Writes `text` into `out` as NUL-terminated UTF-8, up to the last character that fits whole, `'?'` for a control
/// character ([`sent`]); returns the octets before the NUL.
pub fn put_text(out: &mut [u8], text: impl Iterator<Item = char>) -> u32 {
    let mut k = 0usize;
    for c in text {
        let c = sent(c);
        if k + c.len_utf8() >= out.len() {
            break;
        }
        k += c.encode_utf8(&mut out[k..]).len();
    }
    if let Some(z) = out.get_mut(k) {
        *z = 0;
    }
    k as u32
}

/// Network Name, 24.008 10.5.3.5a, as TLV with `iei` (0x43 full, 0x45 short): GSM default alphabet, no country
/// initials. Returns the octets written into `o`, 0 when it does not fit or `name` is empty.
pub fn network_name(iei: u8, name: &[u8], o: &mut [u8]) -> u32 {
    if o.len() < 4 {
        return 0;
    }
    let (n, septets) = gsm7_pack(name, &mut o[3..]);
    if n == 0 {
        return 0;
    }
    let spare = n * 8 - septets * 7;
    o[0] = iei;
    o[1] = (n + 1) as u8;
    o[2] = (0x80 | spare) as u8; // ext, GSM 7-bit, no CI
    n + 3
}

/// Local Time Zone, 24.008 10.5.3.8, as TV with IEI 0x46 (2 octets): `q` quarter hours east of UTC
/// ([`crate::sms::zone_octet`]). Returns the octets written, 0 when they do not fit.
pub fn local_time_zone(q: i8, o: &mut [u8]) -> u32 {
    if o.len() < 2 {
        return 0;
    }
    o[0] = 0x46;
    o[1] = crate::sms::zone_octet(q);
    2
}

/// Universal Time and Local Time Zone, 24.008 10.5.3.9, as TV with IEI 0x47 (8 octets): the year, month, day, hour,
/// minute and second of `secs` seconds after 2000-01-01 00:00:00 UTC, in UTC, as 23.040's time stamp writes them, then
/// the local time zone, `q` quarter hours east of UTC. Returns the octets written, 0 when they do not fit.
pub fn universal_time(secs: u64, q: i8, o: &mut [u8]) -> u32 {
    if o.len() < 8 {
        return 0;
    }
    let t = crate::sms::scts(secs);
    o[0] = 0x47;
    o[1..7].copy_from_slice(&t[..6]);
    o[7] = crate::sms::zone_octet(q);
    8
}

/// Network Daylight Saving Time, 24.008 10.5.3.12, as TLV with IEI 0x49 (3 octets): the `hours` (0 to 2, more taken as
/// 2) the local time zone holds for daylight saving. Returns the octets written, 0 when they do not fit.
pub fn daylight_saving(hours: u8, o: &mut [u8]) -> u32 {
    if o.len() < 3 {
        return 0;
    }
    o[0] = 0x49;
    o[1] = 1;
    o[2] = hours.min(2);
    3
}

/// BCD semi-octets of an ASCII number into `o` (24.008 10.5.4.7 style: low nibble first, 0xF filler); returns the
/// octets written. A non-digit is encoded as the low nibble of its wrapping difference from `'0'`.
pub fn bcd_encode(digits: &[u8], o: &mut [u8]) -> u32 {
    let n = digits.len();
    let mut k = 0usize;
    let mut i = 0usize;
    while i < n && k < o.len() {
        let lo = digits[i].wrapping_sub(b'0');
        let hi = if i + 1 < n {
            digits[i + 1].wrapping_sub(b'0')
        } else {
            0xF
        };
        o[k] = (hi << 4) | (lo & 0xF);
        k += 1;
        i += 2;
    }
    k as u32
}

/// The digit symbols of a semi-octet (0xF, the filler, is never written).
const BCD_SYM: &[u8; 16] = b"0123456789*#abc\0";

/// The reverse of [`bcd_encode`]: at most `digits.len()` − 1 digits, NUL-terminated; returns the digits written. The
/// PC layer reads the same semi-octets in `ngfxe_pc::fbus::decode::gsm_number` ([`crate::sms::addr_decode`]).
pub fn bcd_decode(o: &[u8], digits: &mut [u8]) -> u32 {
    let cap = digits.len();
    let mut k = 0usize;
    for &b in o {
        if k + 1 >= cap {
            break;
        }
        let lo = b & 0xF;
        let hi = b >> 4;
        if lo != 0xF {
            digits[k] = BCD_SYM[usize::from(lo)];
            k += 1;
        }
        if hi != 0xF && k + 1 < cap {
            digits[k] = BCD_SYM[usize::from(hi)];
            k += 1;
        }
    }
    if cap != 0 {
        digits[k] = 0;
    }
    k as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The network's time for MM INFORMATION (24.008 10.5.3.8, 10.5.3.9, 10.5.3.12): the zone, the universal time with
    /// the zone, the daylight saving; each refuses a buffer too short.
    #[test]
    fn the_network_s_time() {
        let mut o = [0u8; 8];
        assert_eq!(local_time_zone(8, &mut o), 2);
        assert_eq!(o[..2], [0x46, 0x80]);
        // 2026-01-01 00:01:05 UTC, the local zone UTC-5
        assert_eq!(universal_time(9497 * 86400 + 65, -20, &mut o), 8);
        assert_eq!(o, [0x47, 0x62, 0x10, 0x10, 0x00, 0x10, 0x50, 0x0A]);
        assert_eq!(daylight_saving(1, &mut o), 3);
        assert_eq!(o[..3], [0x49, 0x01, 0x01]);
        assert_eq!(daylight_saving(5, &mut o), 3);
        assert_eq!(o[2], 2);
        assert_eq!(local_time_zone(0, &mut o[..1]), 0);
        assert_eq!(universal_time(0, 0, &mut o[..7]), 0);
        assert_eq!(daylight_saving(0, &mut o[..2]), 0);
    }

    /// Worked examples: LAIs (24.008 10.5.1.3), a frequency bit map, 23.038's packing example, an IMSI's digits and
    /// BCD.
    #[test]
    fn ie_codecs() {
        let mut l = [0u8; 5];
        lai(1, 1, false, 0x0001, &mut l);
        assert_eq!(l, [0x00, 0xF1, 0x10, 0, 1]);
        lai(234, 15, false, 0x1234, &mut l);
        assert_eq!(l[..3], [0x32, 0xF4, 0x51]);
        lai(310, 260, true, 1, &mut l);
        assert_eq!(l[..3], [0x13, 0x00, 0x62]);

        let mut bm = [0xAAu8; 16];
        bitmap0(62, &mut bm);
        assert_eq!(bm[15 - 61 / 8], 1 << (61 % 8));

        let mut p = [0u8; 32];
        let mut s = [0u8; 40];
        let (k, sep) = gsm7_pack(b"hellohello", &mut p);
        assert_eq!(sep, 10);
        assert_eq!(k, 9); // the size in 23.038's example
        assert_eq!(p[..4], [0xE8, 0x32, 0x9B, 0xFD]);
        gsm7_unpack(&p, 0, sep, &mut s);
        assert_eq!(cstr(&s), b"hellohello");

        let imsi_bcd = [0x08u8, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98];
        let mut digits = [0u8; 20];
        let mut tmsi = 0u32;
        assert_eq!(mi_decode(&imsi_bcd[1..9], Some(&mut digits), Some(&mut tmsi)), 1);
        assert_eq!(cstr(&digits), b"001010123456789");

        let mut bcd = [0u8; 8];
        let mut back = [0u8; 20];
        let nb = bcd_encode(b"12345", &mut bcd);
        assert_eq!(nb, 3);
        assert_eq!(bcd[..3], [0x21, 0x43, 0xF5]);
        bcd_decode(&bcd[..nb as usize], &mut back);
        assert_eq!(cstr(&back), b"12345");
    }

    /// `strcpy_cut` writes a string that fits as [`strcpy`] does, cuts a longer one to leave room for the NUL, and
    /// leaves an empty buffer untouched.
    #[test]
    fn a_string_is_cut_to_fit() {
        let mut b = [0x55u8; 6];
        strcpy_cut(&mut b, b"abc");
        assert_eq!(b, *b"abc\0UU");
        let mut whole = [0x55u8; 6];
        strcpy(&mut whole, b"abc");
        assert_eq!(b, whole);
        strcpy_cut(&mut b, b"abcdefgh");
        assert_eq!(b, *b"abcde\0");
        strcpy_cut(&mut [], b"abc");
        let mut one = [9u8; 1];
        strcpy_cut(&mut one, b"abc");
        assert_eq!(one, [0]);
    }

    #[test]
    fn digits_leave_the_stale_tail() {
        let mut d = [0x55u8; 16];
        let v = [0x19u8, 0x32, 0xF4];
        assert_eq!(mi_decode(&v, Some(&mut d), None), 1);
        assert_eq!(d[..5], *b"1234\0");
        assert!(
            d[5..].iter().all(|&b| b == 0x55),
            "the bytes after the NUL are left stale"
        );
        // a capacity of one: the first digit, then overwritten by the NUL
        let mut one = [9u8; 1];
        assert_eq!(mi_decode(&v, Some(&mut one), None), 1);
        assert_eq!(one, [0]);
        // a TMSI
        let t = [0xF4u8, 0xC0, 0, 0, 1];
        let mut tm = 0u32;
        assert_eq!(mi_decode(&t, Some(&mut d), Some(&mut tm)), 4);
        assert_eq!((tm, d[0]), (0xC000_0001, 0));
        assert_eq!(mi_decode(&t[..4], None, Some(&mut tm)), 0);
    }

    #[test]
    fn imsi_identity_round_trips() {
        let mut o = [0u8; 8];
        let k = mi_imsi(b"001010123456789", &mut o);
        assert_eq!(k, 8);
        assert_eq!(o, [0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98]);
        let mut d = [0u8; 16];
        assert_eq!(mi_decode(&o[..k as usize], Some(&mut d), None), 1);
        assert_eq!(cstr(&d), b"001010123456789");
        assert_eq!(mi_imsi(b"", &mut o), 0);
        assert_eq!(mi_imsi(b"0010101234567890", &mut o), 0);
        assert_eq!(mi_imsi(b"12a", &mut o), 0);
    }

    #[test]
    fn network_name_packs_septets() {
        let mut o = [0u8; 64];
        let n = network_name(0x43, b"ngfxe", &mut o);
        assert_eq!(n, 8);
        // 5 septets in 5 octets: 5 spare bits
        assert_eq!(o[..3], [0x43, 6, 0x85]);
        let mut name = [0u8; 40];
        let septets = u32::from(o[1] - 1) * 8 / 7;
        gsm7_unpack(&o[3..], 0, septets, &mut name);
        assert_eq!(cstr(&name), b"ngfxe");
        assert_eq!(network_name(0x45, b"", &mut o), 0);
        assert_eq!(network_name(0x45, b"x", &mut o[..3]), 0);
    }
}
