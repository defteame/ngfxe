// SPDX-License-Identifier: MPL-2.0

//! The short-message layers on a dedicated channel: the connection (CP) and relay (RP) protocols of 3GPP TS 24.011,
//! and the TS 23.040 transfer-layer PDUs SMS-DELIVER and SMS-STATUS-REPORT (to the handset) and SMS-SUBMIT (from it).
//!
//! A host address is digits with a leading `'+'` for an international number (type of number 1), otherwise unknown
//! (0); the numbering plan is ISDN/E.164 (1) either way. A text may also come from a name ([`tp_sender`]).
//! NUL-terminated strings follow [`crate::ie`]'s rule.

use ngfxe_emu_core::sms::{Alphabet, Sender, sender, sent, septets};

use crate::ie::{bcd_decode, bcd_encode, gsm7_pack, gsm7_unpack, put_septet, put_text};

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
/// RP-SMMA, mobile to network: it has room for messages again.
pub const RP_SMMA_MS: u8 = 0x06;

/// RP cause 22: memory capacity exceeded (24.011 annex E-2). The one cause that is about the phone's store and not about
/// the message (23.040 §11.1).
pub const RP_CAUSE_NO_ROOM: u8 = 22;
/// RP cause 69: requested facility not implemented (24.011 annex E-2).
pub const RP_CAUSE_NOT_IMPLEMENTED: u8 = 69;

const TON_NPI_INTL: u8 = 0x91; // international, ISDN/E.164
const TON_NPI_UNKNOWN: u8 = 0x81; // unknown, ISDN/E.164
const TON_ALPHANUMERIC: u8 = 0xD0; // alphanumeric, no numbering plan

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

/// A text's originator as a TP address: a number ([`tp_addr`]), or a name ([`sender`]) as an alphanumeric address
/// (23.040 s9.1.2.5): each character its septet in the default alphabet (a name holds the first table's alone), packed
/// seven bits each (23.038 s6.1.2.1), the first octet counting the half-octets they fill. Returns the octets written
/// into `o`, 0 if `from` is neither or does not fit.
pub fn tp_sender(from: &[u8], o: &mut [u8]) -> u32 {
    let Some(name) = core::str::from_utf8(from)
        .ok()
        .filter(|f| sender(f) == Some(Sender::Name))
    else {
        return tp_addr(from, o);
    };
    let n = name.chars().count();
    let octets = (n * 7).div_ceil(8);
    let Some(packed) = o.get_mut(2..2 + octets) else {
        return 0;
    };
    packed.fill(0);
    for (i, c) in name.chars().enumerate() {
        let Some((None, s)) = septets(c) else { return 0 };
        put_septet(packed, i, s);
    }
    o[0] = (n * 7).div_ceil(4) as u8;
    o[1] = TON_ALPHANUMERIC;
    2 + octets as u32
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

/// Decodes a TP address (`tp`: the first octet counts digits, or half-octets for a name) or an RP one (it counts
/// octets) from `o` into `num`, `'+'` first when international, a name as its characters. Returns the octets it
/// occupies, 0 when malformed. The PC layer's copy of the RP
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
    if tp && (o[1] >> 4) & 7 == 5 {
        gsm7_unpack(&o[2..2 + octets as usize], 0, o0 * 4 / 7, num);
        return total;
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

/// A time zone as 23.040 s9.2.3.11 and 24.008 10.5.3.8 write it: `q` quarter hours east of UTC (−79..=79) as two
/// semi-octets, the sign in bit 3 of the first (set west of UTC).
#[must_use]
pub const fn zone_octet(q: i8) -> u8 {
    let s = semi(q.unsigned_abs() as u32);
    if q < 0 { s | 0x08 } else { s }
}

/// The service centre time stamp in a time zone: the local time of `secs` seconds after 2000-01-01 00:00:00 UTC,
/// `q` quarter hours east of UTC, with the zone in its last octet. [`scts`] is this in zone 0.
#[must_use]
pub const fn scts_in(secs: u64, q: i8) -> [u8; 7] {
    let off = q.unsigned_abs() as u64 * 900;
    let local = if q < 0 {
        secs.saturating_sub(off)
    } else {
        secs.saturating_add(off)
    };
    let mut t = scts(local);
    t[6] = zone_octet(q);
    t
}

/// SMS-DELIVER, 23.040 s9.2.2.1: from `from` (a number or a name, [`tp_sender`]), `text` in the default alphabet, no
/// more messages waiting, time stamp `scts`. Returns the octets written into `o`, 0 when `from` is neither, `text` is
/// longer than [`TEXT_MAX`] or it does not fit.
pub fn deliver(from: &[u8], text: &[u8], scts: &[u8; 7], o: &mut [u8]) -> u32 {
    let cap = o.len();
    if cap < 1 || text.len() > TEXT_MAX {
        return 0;
    }
    let mut k = 0usize;
    o[k] = 0x04; // SMS-DELIVER, no more messages waiting
    k += 1;
    let a = tp_sender(from, &mut o[k..]);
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
/// TP-DCS: UCS-2, no message class (23.038 s4, coding group `00xx`: bits 3..2 `10`).
pub const DCS_UCS2: u8 = 0x08;
/// In TP-DCS over a text's alphabet: class 0, a flash text, which the phone shows at once and does not keep by itself
/// (23.038 s4, coding group `00xx`: bit 4 says that bits 1..0 hold the class).
pub const DCS_CLASS0: u8 = 0x10;
/// TP-More-Messages-to-Send in an SMS-DELIVER's first octet (23.040 s9.2.3.2): set, no more messages wait for the MS
/// in this service centre; clear, more do. [`deliver`] and [`deliver_data`] set it; the service centre clears it on all
/// but the last of the messages it sends on one connection.
pub const TP_MMS: u8 = 0x04;
/// User data header IEI: concatenated short messages, 8-bit reference (23.040 s9.2.3.24.1).
pub const IEI_CONCAT8: u8 = 0x00;
/// User data header IEI: concatenated short messages, 16-bit reference (23.040 s9.2.3.24.8).
pub const IEI_CONCAT16: u8 = 0x08;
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
/// neither a number nor a name, `ud` is longer than [`UD_MAX`] or it does not fit.
pub fn deliver_data(from: &[u8], pid: u8, dcs: u8, scts: &[u8; 7], udhi: bool, ud: &[u8], o: &mut [u8]) -> u32 {
    if ud.len() > UD_MAX {
        return 0;
    }
    deliver_ud(from, [pid, dcs], scts, udhi, ud.len() as u8, ud, o)
}

/// SMS-DELIVER carrying one message of a text ([`text_data`]): from `from`, TP-PID 0, time stamp `scts`, no more
/// messages waiting. Returns the octets written into `o`, 0 when `from` is neither a number nor a name or it does not
/// fit.
pub fn deliver_text(from: &[u8], scts: &[u8; 7], d: &TextData, o: &mut [u8]) -> u32 {
    let Some(ud) = d.ud.get(..usize::from(d.len)) else {
        return 0;
    };
    deliver_ud(from, [0x00, d.dcs], scts, d.udhi, d.udl, ud, o)
}

/// The SMS-DELIVER of [`deliver_data`] and [`deliver_text`]: TP-PID and TP-DCS, then TP-UDL as given.
fn deliver_ud(from: &[u8], how: [u8; 2], scts: &[u8; 7], udhi: bool, udl: u8, ud: &[u8], o: &mut [u8]) -> u32 {
    let cap = o.len();
    if cap < 1 {
        return 0;
    }
    o[0] = 0x04 | if udhi { 0x40 } else { 0 }; // SMS-DELIVER, no more messages waiting, TP-UDHI
    let a = tp_sender(from, &mut o[1..]) as usize;
    if a == 0 {
        return 0;
    }
    let k = 1 + a;
    let n = k + 2 + 7 + 1 + ud.len();
    if cap < n {
        return 0;
    }
    o[k..k + 2].copy_from_slice(&how);
    o[k + 2..k + 9].copy_from_slice(scts);
    o[k + 9] = udl;
    o[k + 10..n].copy_from_slice(ud);
    n as u32
}

/// SMS-STATUS-REPORT (23.040 s9.2.2.3) on the text `mr` (its TP-MR) to `to`: taken by the service centre at `scts`, and
/// at `dt` its status became `st` (0: the recipient has it). No more messages waiting. Returns the octets written into
/// `o`, 0 when `to` is not a number or it does not fit.
pub fn status_report(mr: u8, to: &[u8], scts: &[u8; 7], dt: &[u8; 7], st: u8, o: &mut [u8]) -> u32 {
    if o.len() < 2 {
        return 0;
    }
    o[0] = 0x02 | TP_MMS;
    o[1] = mr;
    let a = tp_addr(to, &mut o[2..]) as usize;
    let k = 2 + a;
    if a == 0 || o.len() < k + 15 {
        return 0;
    }
    o[k..k + 7].copy_from_slice(scts);
    o[k + 7..k + 14].copy_from_slice(dt);
    o[k + 14] = st;
    (k + 15) as u32
}

/// One message of a text as it lies in the TPDU: how its user data reads, and the octets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextData {
    /// TP-DCS: the default alphabet or UCS-2, no message class ([`text_data`]); with [`DCS_CLASS0`] a flash text.
    pub dcs: u8,
    /// TP-UDHI: `ud` begins with a header.
    pub udhi: bool,
    /// TP-UDL: septets in the default alphabet, octets in UCS-2, the header's included.
    pub udl: u8,
    /// Octets of `ud` in use.
    pub len: u8,
    /// TP-UD.
    pub ud: [u8; UD_MAX],
}

/// The user data of `part`, one of a text's [`parts`](ngfxe_emu_core::sms::parts), in `alphabet`, under a header of the
/// elements `ies` one after the other: [`ie_ports16`] for a text to a port, [`ie_concat8`] where the text goes in
/// several; none, no header. `None` when one message does not hold it.
#[must_use]
pub fn text_data(part: &str, alphabet: Alphabet, ies: &[u8]) -> Option<TextData> {
    let mut ud = [0u8; UD_MAX];
    // the header: its length, then the elements
    let header = if ies.is_empty() { 0 } else { 1 + ies.len() };
    if header != 0 {
        ud[0] = ies.len() as u8;
        ud.get_mut(1..header)?.copy_from_slice(ies);
    }
    let (dcs, udl, len) = match alphabet {
        Alphabet::Gsm7 => {
            let mut n = header_septets(header);
            for c in part.chars() {
                let (escape, septet) = septets(sent(c))?;
                for s in escape.into_iter().chain([septet]) {
                    if n == TEXT_MAX {
                        return None;
                    }
                    put_septet(&mut ud, n, s);
                    n += 1;
                }
            }
            (0x00, n, (n * 7).div_ceil(8))
        }
        Alphabet::Ucs2 => {
            let mut n = header;
            for c in part.chars() {
                for unit in sent(c).encode_utf16(&mut [0; 2]) {
                    ud.get_mut(n..n + 2)?.copy_from_slice(&unit.to_be_bytes());
                    n += 2;
                }
            }
            (DCS_UCS2, n, n)
        }
    };
    Some(TextData {
        dcs,
        udhi: header != 0,
        udl: udl as u8,
        len: len as u8,
        ud,
    })
}

/// The whole septets a user data header of `octets` takes, its length octet included: the text starts at the next one
/// (23.040 s9.2.3.24).
const fn header_septets(octets: usize) -> usize {
    (octets * 8).div_ceil(7)
}

/// A message's place in a longer text, from its concatenation header.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Concat {
    /// The text's reference, the same in all its messages.
    pub reference: u16,
    /// The text's messages.
    pub of: u8,
    /// This one's number, from 1.
    pub seq: u8,
}

/// The concatenation element among a user data header's `ies` (23.040 s9.2.3.24): `[IEI][length][data]`, one after
/// the other. `None` without one, or for a number outside its text's.
fn concat_of(mut ies: &[u8]) -> Option<Concat> {
    while let [iei, len, rest @ ..] = ies {
        let (data, next) = rest.split_at_checked(usize::from(*len))?;
        let c = match (*iei, data) {
            (IEI_CONCAT8, &[r, of, seq]) => Some((u16::from(r), of, seq)),
            (IEI_CONCAT16, &[hi, lo, of, seq]) => Some((u16::from_be_bytes([hi, lo]), of, seq)),
            _ => None,
        };
        if let Some((reference, of, seq)) = c {
            return (1..=of).contains(&seq).then_some(Concat { reference, of, seq });
        }
        ies = next;
    }
    None
}

/// Whether user data `ud`, which begins with its header, is for an application port (23.040 s9.2.3.24.4, 16-bit ports).
#[must_use]
pub fn to_port(ud: &[u8]) -> bool {
    let mut ies = match ud {
        [n, rest @ ..] => rest.get(..usize::from(*n)).unwrap_or(&[]),
        [] => &[],
    };
    while let [iei, len, rest @ ..] = ies {
        if *iei == IEI_PORTS16 {
            return true;
        }
        ies = rest.get(usize::from(*len)..).unwrap_or(&[]);
    }
    false
}

/// The fields of an SMS-SUBMIT (23.040 s9.2.2.2) the host reads.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SmsSubmit {
    /// TP-MR.
    pub mr: u8,
    /// TP-SRR: the phone wants a delivery report.
    pub srr: bool,
    /// TP-DCS.
    pub dcs: u8,
    /// TP-DA, NUL-terminated.
    pub to: [u8; ADDR_MAX + 2],
    /// Its place in a longer text; `None` for a text of one message.
    pub concat: Option<Concat>,
    /// TP-UD past its header as UTF-8, NUL-terminated; empty for 8-bit data.
    pub text: [u8; TEXT_UTF8 + 1],
}

/// Most octets of one message's text in UTF-8: 160 characters of the default alphabet's first table, each at most two
/// (one of the second table, at most three, takes two septets; UCS-2 holds 70 characters, each at most three).
pub const TEXT_UTF8: usize = 2 * TEXT_MAX;

impl Default for SmsSubmit {
    fn default() -> Self {
        SmsSubmit {
            mr: 0,
            srr: false,
            dcs: 0,
            to: [0; ADDR_MAX + 2],
            concat: None,
            text: [0; TEXT_UTF8 + 1],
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
    s.srr = t[0] & 0x20 != 0;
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
    // the header: its length octet and what it counts
    let header = match ud.first() {
        Some(&n) if udhi => 1 + usize::from(n),
        _ => 0,
    };
    s.concat = ud.get(1..header).and_then(concat_of);
    match s.dcs & 0x0C {
        0x08 => {
            // UCS-2: UDL in octets
            let octets = ud.get(header..udl.min(ud.len())).unwrap_or(&[]);
            let units = octets.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
            let chars = char::decode_utf16(units).map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER));
            put_text(&mut s.text, chars);
        }
        0x00 => {
            if (udl * 7).div_ceil(8) > ud.len() || udl > TEXT_MAX + 8 {
                return None;
            }
            let first = header_septets(header).min(udl);
            gsm7_unpack(ud, first as u32, (udl - first) as u32, &mut s.text);
        }
        _ => {} // 8-bit data: no text
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ie::cstr;

    /// A time zone's octet: quarter hours as two swapped semi-octets, bit 3 set west of UTC (23.040 s9.2.3.11's
    /// example: −03:00 is 0x2A, 12 quarters with the sign); a time stamp in a zone is the local time with the zone.
    #[test]
    fn a_time_zone_and_a_local_time_stamp() {
        assert_eq!(zone_octet(0), 0x00);
        assert_eq!(zone_octet(8), 0x80); // +02:00
        assert_eq!(zone_octet(-12), 0x29); // -03:00
        assert_eq!(zone_octet(23), 0x32); // +05:45
        assert_eq!(zone_octet(56), 0x65); // +14:00
        assert_eq!(zone_octet(-48), 0x8C); // -12:00
        let jan1 = 9497 * 86400; // 2026-01-01 00:00:00 UTC
        assert_eq!(scts_in(jan1, 0), scts(jan1));
        // UTC+2: 02:00 the same day; UTC-5: 19:00 the day before, 2025-12-31
        assert_eq!(scts_in(jan1, 8), [0x62, 0x10, 0x10, 0x20, 0x00, 0x00, 0x80]);
        assert_eq!(scts_in(jan1, -20), [0x52, 0x21, 0x13, 0x91, 0x00, 0x00, 0x0A]);
    }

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
        assert_eq!(
            deliver_data("My€Bank".as_bytes(), 0, DCS_8BIT, &st, false, &ud, &mut o),
            0,
            "neither a number nor a name"
        );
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

    /// The text of `d`'s octets as a phone's message would carry it back: an SMS-SUBMIT to 1 around them.
    fn read_back(d: &TextData) -> SmsSubmit {
        let mut t = alloc::vec![0x01 | if d.udhi { 0x40 } else { 0 }, 0, 1, 0x81, 0xF1, 0, d.dcs, d.udl];
        t.extend_from_slice(&d.ud[..usize::from(d.len)]);
        submit_decode(&t).unwrap()
    }

    /// A text of one message in each alphabet: no header, TP-UDL in septets and in octets.
    #[test]
    fn one_message_of_a_text() {
        let d = text_data("Hi", Alphabet::Gsm7, &[]).unwrap();
        assert_eq!((d.dcs, d.udhi, d.udl, d.len), (0x00, false, 2, 2));
        assert_eq!(d.ud[..2], [0xC8, 0x34]);
        // the second table: an escape before the sign
        let d = text_data("1€", Alphabet::Gsm7, &[]).unwrap();
        assert_eq!((d.udl, d.len), (3, 3));
        assert_eq!(d.ud[..3], [0x31 | 0x80, 0x0D | 0x40, 0x19]);
        assert_eq!(cstr(&read_back(&d).text), "1€".as_bytes());
        let d = text_data("Їж 😀", Alphabet::Ucs2, &[]).unwrap();
        assert_eq!((d.dcs, d.udhi, d.udl, d.len), (DCS_UCS2, false, 10, 10));
        assert_eq!(d.ud[..10], [0x04, 0x07, 0x04, 0x36, 0x00, 0x20, 0xD8, 0x3D, 0xDE, 0x00]);
        assert_eq!(cstr(&read_back(&d).text), "Їж 😀".as_bytes());
        assert_eq!(text_data("Ї", Alphabet::Gsm7, &[]), None, "not in the alphabet");
    }

    /// A part under its header (23.040 s9.2.3.24): the text starts at the next whole septet, a part of 153 characters
    /// (67 in UCS-2) fills the message, and one more does not fit.
    #[test]
    fn a_part_under_its_header() {
        let ie = ie_concat8(0x2A, 3, 2);
        let d = text_data("AB", Alphabet::Gsm7, &ie).unwrap();
        // six octets are 48 bits: one fill bit, then 'A' and 'B' from bit 49
        assert_eq!(d.ud[..8], [0x05, 0x00, 0x03, 0x2A, 0x03, 0x02, 0x82, 0x42]);
        assert_eq!((d.udhi, d.udl, d.len), (true, 9, 8));
        let s = read_back(&d);
        assert_eq!(cstr(&s.text), b"AB");
        let place = Concat {
            reference: 0x2A,
            of: 3,
            seq: 2,
        };
        assert_eq!(s.concat, Some(place));
        for (alphabet, c) in [(Alphabet::Gsm7, 'a'), (Alphabet::Ucs2, 'ї')] {
            let text = |n| core::iter::repeat_n(c, n).collect::<alloc::string::String>();
            let full = text_data(&text(alphabet.part()), alphabet, &ie).unwrap();
            assert_eq!(usize::from(full.len), UD_MAX, "{alphabet:?}");
            assert_eq!(cstr(&read_back(&full).text), text(alphabet.part()).as_bytes());
            assert_eq!(text_data(&text(alphabet.part() + 1), alphabet, &ie), None);
            assert!(text_data(&text(alphabet.alone()), alphabet, &[]).is_some());
            assert_eq!(text_data(&text(alphabet.alone() + 1), alphabet, &[]), None);
        }
    }

    /// A text for a port under both elements: the ports first, then the part's place. The text starts at the next whole
    /// septet, and what the cut leaves for it fills the message.
    #[test]
    fn a_text_for_a_port_under_its_header() {
        let ports = ie_ports16(5000, 5000);
        let d = text_data("AB", Alphabet::Gsm7, &ports).unwrap();
        // seven octets are eight septets: no fill bit
        assert_eq!(d.ud[..9], [0x06, 0x05, 0x04, 0x13, 0x88, 0x13, 0x88, 0x41, 0x21]);
        assert_eq!((d.udhi, d.udl, d.len), (true, 10, 9));
        assert_eq!(cstr(&read_back(&d).text), b"AB");
        let mut both = ports.to_vec();
        both.extend_from_slice(&ie_concat8(0x2A, 2, 1));
        for (alphabet, c, part) in [(Alphabet::Gsm7, 'a', 146), (Alphabet::Ucs2, 'ї', 64)] {
            let text = |n| core::iter::repeat_n(c, n).collect::<alloc::string::String>();
            let full = text_data(&text(part), alphabet, &both).unwrap();
            assert_eq!(full.ud[0], 11, "{alphabet:?}");
            let s = read_back(&full);
            assert_eq!(cstr(&s.text), text(part).as_bytes());
            assert_eq!(s.concat.map(|c| (c.reference, c.of, c.seq)), Some((0x2A, 2, 1)));
            assert_eq!(text_data(&text(part + 1), alphabet, &both), None);
        }
        assert_eq!(
            text_data("", Alphabet::Gsm7, &[0; UD_MAX]),
            None,
            "no room for the header"
        );
    }

    /// The SMS-DELIVER of a part: TP-UDHI set, TP-UDL as the part has it.
    #[test]
    fn a_part_is_delivered() {
        let st = [0x62u8, 0x10, 0x10, 0, 0, 0, 0];
        let d = text_data("AB", Alphabet::Gsm7, &ie_concat8(1, 2, 1)).unwrap();
        let mut o = [0u8; 64];
        let n = deliver_text(b"+15551234", &st, &d, &mut o) as usize;
        assert_eq!(n, 1 + 6 + 2 + 7 + 1 + 8);
        assert_eq!((o[0], o[7], o[8], o[16]), (0x44, 0x00, 0x00, 9));
        assert_eq!(o[17..n], d.ud[..8]);
        assert_eq!(
            deliver_text("My€Bank".as_bytes(), &st, &d, &mut o),
            0,
            "neither a number nor a name"
        );
    }

    /// The header's elements one after the other: the 16-bit reference, another element before it, and what is no
    /// place in a text.
    #[test]
    fn a_header_says_the_place() {
        let c = |reference, of, seq| Some(Concat { reference, of, seq });
        assert_eq!(concat_of(&[0x00, 3, 7, 2, 1]), c(7, 2, 1));
        assert_eq!(concat_of(&[0x08, 4, 1, 2, 3, 3]), c(0x0102, 3, 3));
        assert_eq!(concat_of(&[0x05, 4, 0, 0, 0, 0, 0x00, 3, 7, 2, 2]), c(7, 2, 2));
        assert_eq!(concat_of(&[0x00, 3, 7, 2, 3]), None, "the third of two");
        assert_eq!(concat_of(&[0x00, 3, 7, 2, 0]), None, "numbers start at 1");
        assert_eq!(concat_of(&[0x00, 9, 7]), None, "cut short");
        assert_eq!(concat_of(&[]), None);
    }

    /// A name as a text's originator (23.040 s9.1.2.5): type of number alphanumeric, its characters packed seven bits
    /// each, counted in half-octets. "Bank" is the wire layer's reader's own case (`ngfxe_phonet::sms`'s
    /// `a_sender_may_have_a_name`); a number goes as before, and what is neither goes nowhere.
    #[test]
    fn a_text_may_come_from_a_name() {
        let mut o = [0u8; 16];
        assert_eq!(tp_sender(b"Bank", &mut o), 6);
        assert_eq!(o[..6], [7, 0xD0, 0xC2, 0xB0, 0x7B, 0x0D]);
        let mut name = [0u8; 24];
        assert_eq!(addr_decode(&o[..6], true, &mut name), 6);
        assert_eq!(cstr(&name), b"Bank");
        // eleven characters fill ten octets: 77 bits, 20 half-octets
        assert_eq!(tp_sender(b"Abcdefghijk", &mut o), 12);
        assert_eq!((o[0], o[1]), (20, 0xD0));
        assert_eq!(addr_decode(&o[..12], true, &mut name), 12);
        assert_eq!(cstr(&name), b"Abcdefghijk");
        let mut num = [0u8; 16];
        assert_eq!(tp_sender(b"+15551234", &mut o), tp_addr(b"+15551234", &mut num));
        assert_eq!(o[..6], num[..6]);
        // the alphabet's signs and letters beside the English ones, a septet each
        for who in ["My-Bank", "Zürich", "A&B £5", "+"] {
            let n = tp_sender(who.as_bytes(), &mut o) as usize;
            assert_eq!(o[1], 0xD0, "{who}");
            name.fill(0);
            assert_eq!(addr_decode(&o[..n], true, &mut name) as usize, n, "{who}");
            assert_eq!(cstr(&name), who.as_bytes(), "{who}");
        }
        for bad in ["Abcdefghijkl", "My€Bank", "", "   "] {
            assert_eq!(tp_sender(bad.as_bytes(), &mut o), 0, "{bad:?}");
        }
        assert_eq!(tp_sender(b"Bank", &mut o[..5]), 0, "too small");
        assert_eq!(tp_addr(b"Bank", &mut o), 0, "a call comes from a number");
        // the SMS-DELIVER carries it
        let st = [0x62u8, 0x10, 0x10, 0, 0, 0, 0];
        let mut d = [0u8; 64];
        let n = deliver(b"Bank", b"Hi", &st, &mut d) as usize;
        assert_eq!(n, 1 + 6 + 2 + 7 + 1 + 2);
        assert_eq!(d[1..7], [7, 0xD0, 0xC2, 0xB0, 0x7B, 0x0D]);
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
