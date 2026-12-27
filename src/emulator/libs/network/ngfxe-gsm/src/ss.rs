// SPDX-License-Identifier: MPL-2.0

//! Supplementary services (3GPP TS 24.080): the three messages of a request that needs no call (REGISTER, FACILITY,
//! RELEASE COMPLETE on protocol discriminator 11), the Facility element in them and in call control's messages, and
//! its component (an operation asked for, its result, an error, a refusal) with the parameters of 3GPP TS 29.002.
//!
//! The components are BER (X.209) with definite lengths and one-octet tags, which is all these operations use.
//! [`Ber`] writes one from its last octet to its first, so every length is known by the time it is written, in a
//! fixed buffer. A reader ([`Tlvs`]) stops at the first element that does not fit.

use ngfxe_emu_core::sms::{Alphabet, sent, septets};

use crate::ie::{bcd_decode, gsm7_unpack, put_septet, put_text};
use crate::l3::{PD_SS, ss};
use crate::lapdm::L3_MAX;

/// The operations (24.080 s4.5).
pub mod op {
    /// RegisterSS: a divert's number is kept, and the divert set.
    pub const REGISTER_SS: u8 = 10;
    /// EraseSS.
    pub const ERASE_SS: u8 = 11;
    /// ActivateSS.
    pub const ACTIVATE_SS: u8 = 12;
    /// DeactivateSS.
    pub const DEACTIVATE_SS: u8 = 13;
    /// InterrogateSS.
    pub const INTERROGATE_SS: u8 = 14;
    /// NotifySS (network to MS): what happens to a call.
    pub const NOTIFY_SS: u8 = 16;
    /// RegisterPassword: a new barring password.
    pub const REGISTER_PASSWORD: u8 = 17;
    /// GetPassword (network to MS).
    pub const GET_PASSWORD: u8 = 18;
    /// ProcessUnstructuredSS-Request: a service code from the phone.
    pub const PROCESS_USSD: u8 = 59;
    /// UnstructuredSS-Request (network to MS): a text that wants an answer.
    pub const USSD_REQUEST: u8 = 60;
    /// UnstructuredSS-Notify (network to MS): a text.
    pub const USSD_NOTIFY: u8 = 61;
    /// *Location notification*, network to phone (24.080 s4.2.2.24): who asks where it is.
    pub const LOCATION_NOTIFICATION: u8 = 116;
    /// ForwardCUG-Info: the closed user group a call is for (24.085), in its SETUP.
    pub const FORWARD_CUG_INFO: u8 = 120;
    /// SplitMPTY.
    pub const SPLIT_MPTY: u8 = 121;
    /// RetrieveMPTY.
    pub const RETRIEVE_MPTY: u8 = 122;
    /// HoldMPTY.
    pub const HOLD_MPTY: u8 = 123;
    /// BuildMPTY.
    pub const BUILD_MPTY: u8 = 124;
    /// ExplicitCT: the two calls connected, without the phone (24.091).
    pub const EXPLICIT_CT: u8 = 126;
}

/// The errors (24.080 s4.5).
pub mod error {
    /// The service is not one of the subscriber's, or the operation is not one of the service's.
    pub const ILLEGAL_SS_OPERATION: u8 = 16;
    /// The service's present state does not allow it.
    pub const SS_ERROR_STATUS: u8 = 17;
    /// The network does not have the service.
    pub const FACILITY_NOT_SUPPORTED: u8 = 21;
    /// An optional parameter the request needs is missing.
    pub const DATA_MISSING: u8 = 35;
    /// A parameter's value is not one expected.
    pub const UNEXPECTED_DATA_VALUE: u8 = 36;
    /// The new password was not registered.
    pub const PW_REGISTRATION_FAILURE: u8 = 37;
    /// The password is wrong.
    pub const NEGATIVE_PW_CHECK: u8 = 38;
    /// Too many wrong passwords.
    pub const PW_ATTEMPTS_VIOLATION: u8 = 43;
    /// The text's alphabet is not known.
    pub const UNKNOWN_ALPHABET: u8 = 71;
}

/// Invoke problem: unrecognized operation (24.080 table 3.15).
pub const PROBLEM_UNRECOGNIZED_OPERATION: u8 = 1;
/// Invoke problem: mistyped parameter.
pub const PROBLEM_MISTYPED_PARAMETER: u8 = 2;

/// SS-Code (29.002 MAP-SS-Code), as one octet.
pub mod code {
    /// Every service.
    pub const ALL: u8 = 0x00;
    /// Calling line identification presentation.
    pub const CLIP: u8 = 0x11;
    /// Calling line identification restriction.
    pub const CLIR: u8 = 0x12;
    /// Connected line identification presentation.
    pub const COLP: u8 = 0x13;
    /// Every divert.
    pub const ALL_DIVERTS: u8 = 0x20;
    /// Divert, all calls.
    pub const CFU: u8 = 0x21;
    /// Every divert under a condition.
    pub const ALL_CONDITIONAL_DIVERTS: u8 = 0x28;
    /// Divert, busy.
    pub const CFB: u8 = 0x29;
    /// Divert, no answer.
    pub const CFNRY: u8 = 0x2A;
    /// Divert, not reachable.
    pub const CFNRC: u8 = 0x2B;
    /// Call waiting.
    pub const CW: u8 = 0x41;
    /// Every barring.
    pub const ALL_BARRING: u8 = 0x90;
    /// Every barring of outgoing calls.
    pub const ALL_OUTGOING_BARRING: u8 = 0x91;
    /// Barring, all outgoing calls.
    pub const BAOC: u8 = 0x92;
    /// Barring, outgoing international calls.
    pub const BOIC: u8 = 0x93;
    /// Barring, outgoing international calls except to the home country.
    pub const BOIC_EX_HOME: u8 = 0x94;
    /// Every barring of incoming calls.
    pub const ALL_INCOMING_BARRING: u8 = 0x99;
    /// Barring, all incoming calls.
    pub const BAIC: u8 = 0x9A;
    /// Barring, incoming calls when roaming.
    pub const BIC_ROAMING: u8 = 0x9B;
}

/// SS-Status (29.002, 23.011 s2.1.1): active.
pub const STATUS_ACTIVE: u8 = 0x01;
/// SS-Status: registered.
pub const STATUS_REGISTERED: u8 = 0x02;
/// SS-Status: provisioned.
pub const STATUS_PROVISIONED: u8 = 0x04;

/// The tags the operations' parameters use.
pub mod tag {
    /// INTEGER.
    pub const INTEGER: u8 = 0x02;
    /// OCTET STRING.
    pub const OCTETS: u8 = 0x04;
    /// ENUMERATED.
    pub const ENUMERATED: u8 = 0x0A;
    /// NumericString.
    pub const DIGITS: u8 = 0x12;
    /// SEQUENCE.
    pub const SEQUENCE: u8 = 0x30;
}

const INVOKE: u8 = 0xA1;
const RESULT: u8 = 0xA2;
const ERROR: u8 = 0xA3;
const REJECT: u8 = 0xA4;
/// The linked identity of an invoke.
const LINKED: u8 = 0x80;
/// The invoke problem of a reject.
const INVOKE_PROBLEM: u8 = 0x81;
/// The Facility element's identifier (24.080 s3.5).
const IEI_FACILITY: u8 = 0x1C;

/// The elements of a BER string in order, each its tag and its value; one that does not fit ends them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tlvs<'a>(pub &'a [u8]);

impl<'a> Iterator for Tlvs<'a> {
    type Item = (u8, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let (&tag, rest) = self.0.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (len, rest) = match first {
            0..=0x7F => (usize::from(first), rest),
            0x81 => {
                let (&n, rest) = rest.split_first()?;
                (usize::from(n), rest)
            }
            _ => return None, // longer than any message, or of indefinite length
        };
        let (value, rest) = rest.split_at_checked(len)?;
        self.0 = rest;
        Some((tag, value))
    }
}

/// The value of the first element of tag `tag` in `v`.
#[must_use]
pub fn find(v: &[u8], tag: u8) -> Option<&[u8]> {
    Tlvs(v).find(|&(t, _)| t == tag).map(|(_, v)| v)
}

/// The one octet of the first element of tag `tag` in `v`.
#[must_use]
pub fn octet(v: &[u8], tag: u8) -> Option<u8> {
    match find(v, tag) {
        Some(&[b]) => Some(b),
        _ => None,
    }
}

/// A component (24.080 s3.6): an operation's request or its answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Component<'a> {
    /// An operation asked for.
    Invoke {
        /// Its number, which the answer repeats.
        id: u8,
        /// The operation ([`op`]).
        op: u8,
        /// What follows the operation's code: its parameter as one element, or nothing.
        arg: &'a [u8],
    },
    /// An operation's result.
    Result {
        /// The request's number.
        id: u8,
        /// What follows the operation's code; nothing for an empty result.
        arg: &'a [u8],
    },
    /// An operation's error.
    Error {
        /// The request's number.
        id: u8,
        /// The error ([`error`]).
        code: u8,
    },
    /// A component refused as malformed or unknown.
    Reject,
}

/// The first component of a Facility element's value; `None` when it is not one.
#[must_use]
pub fn component(facility: &[u8]) -> Option<Component<'_>> {
    let (kind, body) = Tlvs(facility).next()?;
    if kind == REJECT {
        return Some(Component::Reject);
    }
    let mut it = Tlvs(body);
    let id = match it.next()? {
        (tag::INTEGER, &[id]) => id,
        _ => return None,
    };
    match kind {
        INVOKE => {
            let mut next = it.next()?;
            if next.0 == LINKED {
                next = it.next()?;
            }
            match next {
                (tag::INTEGER, &[op]) => Some(Component::Invoke { id, op, arg: it.0 }),
                _ => None,
            }
        }
        RESULT => {
            let arg = match it.next() {
                Some((tag::SEQUENCE, s)) => {
                    let mut it = Tlvs(s);
                    it.next()?; // the operation's code
                    it.0
                }
                _ => &[],
            };
            Some(Component::Result { id, arg })
        }
        ERROR => match it.next()? {
            (tag::INTEGER, &[code]) => Some(Component::Error { id, code }),
            _ => None,
        },
        _ => None,
    }
}

/// The most octets of a Facility element's value in a message of [`L3_MAX`]: the header, the element's identifier and
/// its length take four.
pub const FACILITY_MAX: usize = L3_MAX - 4;

/// A BER string written from its last octet to its first.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ber {
    buf: [u8; FACILITY_MAX],
    at: usize,
    full: bool,
}

impl Default for Ber {
    fn default() -> Self {
        Ber {
            buf: [0; FACILITY_MAX],
            at: FACILITY_MAX,
            full: false,
        }
    }
}

impl Ber {
    /// The octets written so far: what [`Ber::wrap`] measures an element from.
    #[must_use]
    pub const fn len(&self) -> usize {
        FACILITY_MAX - self.at
    }

    /// Whether nothing is written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.at == FACILITY_MAX
    }

    /// Puts `v` before what is written.
    pub fn raw(&mut self, v: &[u8]) {
        match self.at.checked_sub(v.len()) {
            Some(at) if !self.full => {
                self.buf[at..self.at].copy_from_slice(v);
                self.at = at;
            }
            _ => self.full = true,
        }
    }

    /// Puts the element of tag `tag` and value `v` before what is written.
    pub fn tlv(&mut self, tag: u8, v: &[u8]) {
        let since = self.len();
        self.raw(v);
        self.wrap(tag, since);
    }

    /// Makes everything written after the first `since` octets the value of an element of tag `tag`.
    pub fn wrap(&mut self, tag: u8, since: usize) {
        let n = (self.len() - since) as u8; // the buffer holds fewer than 256
        if n < 0x80 {
            self.raw(&[tag, n]);
        } else {
            self.raw(&[tag, 0x81, n]);
        }
    }

    /// What is written, or `None` when it did not fit.
    #[must_use]
    pub fn done(&self) -> Option<&[u8]> {
        (!self.full).then(|| &self.buf[self.at..])
    }

    /// An invoke of `op` with the parameter written so far, numbered `id`, answering the invoke `linked` if any.
    #[must_use]
    pub fn invoke(mut self, id: u8, linked: Option<u8>, op: u8) -> Ber {
        self.tlv(tag::INTEGER, &[op]);
        if let Some(l) = linked {
            self.tlv(LINKED, &[l]);
        }
        self.tlv(tag::INTEGER, &[id]);
        self.wrap(INVOKE, 0);
        self
    }

    /// The result of the invoke `id` of `op`, with the parameter written so far; an empty result without one.
    #[must_use]
    pub fn result(mut self, id: u8, op: u8) -> Ber {
        if !self.is_empty() {
            self.tlv(tag::INTEGER, &[op]);
            self.wrap(tag::SEQUENCE, 0);
        }
        self.tlv(tag::INTEGER, &[id]);
        self.wrap(RESULT, 0);
        self
    }

    /// The error `code` of the invoke `id`.
    #[must_use]
    pub fn error(id: u8, code: u8) -> Ber {
        let mut b = Ber::default();
        b.tlv(tag::INTEGER, &[code]);
        b.tlv(tag::INTEGER, &[id]);
        b.wrap(ERROR, 0);
        b
    }

    /// The refusal of the invoke `id` for `problem` ([`PROBLEM_UNRECOGNIZED_OPERATION`]).
    #[must_use]
    pub fn reject(id: u8, problem: u8) -> Ber {
        let mut b = Ber::default();
        b.tlv(INVOKE_PROBLEM, &[problem]);
        b.tlv(tag::INTEGER, &[id]);
        b.wrap(REJECT, 0);
        b
    }
}

/// A message of protocol discriminator 11 (24.080 s2.3 to s2.5) on transaction `ti` (its flag in bit 3), carrying
/// `facility`: a TLV in REGISTER and RELEASE COMPLETE, without its identifier in FACILITY. Returns the octets written
/// into `o`, 0 when it does not fit.
pub fn message(ti: u8, ty: u8, facility: &[u8], o: &mut [u8]) -> usize {
    let head = if ty == ss::FACILITY { 3 } else { 4 };
    let n = head + facility.len();
    if o.len() < n || facility.len() > FACILITY_MAX {
        return 0;
    }
    o[0] = (ti << 4) | PD_SS;
    o[1] = ty;
    if ty != ss::FACILITY {
        o[2] = IEI_FACILITY;
    }
    o[head - 1] = facility.len() as u8;
    o[head..n].copy_from_slice(facility);
    n
}

/// The Facility element's value in the elements `ies` of a message whose elements all carry an identifier (REGISTER,
/// RELEASE COMPLETE, and call control's messages past their mandatory part).
#[must_use]
pub fn facility_among(mut ies: &[u8]) -> Option<&[u8]> {
    while let [iei, rest @ ..] = ies {
        if iei & 0x80 != 0 {
            ies = rest; // one octet (24.007 s11.2.1.1.1)
            continue;
        }
        let (len, rest) = rest.split_first()?;
        let (v, next) = rest.split_at_checked(usize::from(*len))?;
        if *iei == IEI_FACILITY {
            return Some(v);
        }
        ies = next;
    }
    None
}

/// The Facility element's value in the message `m` of protocol discriminator 11.
#[must_use]
pub fn facility_of(m: &[u8]) -> Option<&[u8]> {
    let ty = m.get(1)? & 0x3F;
    if ty == ss::FACILITY {
        let (len, rest) = m.get(2..)?.split_first()?;
        return rest.get(..usize::from(*len));
    }
    facility_among(m.get(2..)?)
}

/// The most octets of a service code's text (29.002 maxUSSD-StringLength).
pub const USSD_MAX: usize = 160;
/// The most characters of the default alphabet in it.
pub const USSD_SEPTETS: usize = USSD_MAX * 8 / 7;
/// Its data coding scheme for the default alphabet, no language named (23.038 s5: `0000 1111`).
pub const USSD_GSM7: u8 = 0x0F;
/// Its data coding scheme for UCS-2 (23.038 s5: `01`, no class, bits 3..2 `10`).
pub const USSD_UCS2: u8 = 0x48;

/// A service code's text as it lies in the message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UssdData {
    /// The data coding scheme.
    pub dcs: u8,
    /// Octets of `octets` in use.
    pub len: u8,
    /// The string.
    pub octets: [u8; USSD_MAX],
}

impl UssdData {
    /// `text` in the default alphabet where that has every character, else in UCS-2, cut at the last character that
    /// fits.
    ///
    /// Packed text ends on a carriage return where the last octet would have seven bits spare, which would read as
    /// one more `@` (23.038 s6.1.2.3.1).
    #[must_use]
    pub fn of(text: &str) -> UssdData {
        let mut octets = [0u8; USSD_MAX];
        if Alphabet::of(text) == Alphabet::Ucs2 {
            let mut n = 0;
            for c in text.chars() {
                let mut two = [0u16; 2];
                let units = sent(c).encode_utf16(&mut two);
                if n + 2 * units.len() > USSD_MAX {
                    break;
                }
                for u in units {
                    octets[n..n + 2].copy_from_slice(&u.to_be_bytes());
                    n += 2;
                }
            }
            return UssdData {
                dcs: USSD_UCS2,
                len: n as u8,
                octets,
            };
        }
        UssdData::gsm7(text, USSD_SEPTETS)
    }

    /// `text` in the default alphabet, a character it lacks as `?`, cut at the last one that fits in `most` septets.
    #[must_use]
    pub fn gsm7(text: &str, most: usize) -> UssdData {
        let mut octets = [0u8; USSD_MAX];
        let mut n = 0usize;
        for c in text.chars() {
            let (escape, septet) = septets(sent(c)).unwrap_or((None, b'?'));
            if n + 1 + usize::from(escape.is_some()) > most.min(USSD_SEPTETS) {
                break;
            }
            for s in escape.into_iter().chain([septet]) {
                put_septet(&mut octets, n, s);
                n += 1;
            }
        }
        if n % 8 == 7 {
            put_septet(&mut octets, n, b'\r');
            n += 1;
        }
        UssdData {
            dcs: USSD_GSM7,
            len: (n * 7).div_ceil(8) as u8,
            octets,
        }
    }

    /// The parameter of the three operations that carry a text (29.002 USSD-Arg, USSD-Res), into `b`.
    pub fn write(&self, b: &mut Ber) {
        let since = b.len();
        b.tlv(tag::OCTETS, &self.octets[..usize::from(self.len)]);
        b.tlv(tag::OCTETS, &[self.dcs]);
        b.wrap(tag::SEQUENCE, since);
    }
}

/// Room for a service code's text in UTF-8 and its NUL: 182 characters of at most three octets.
pub const USSD_UTF8: usize = 3 * USSD_SEPTETS + 1;

/// The text of a USSD parameter `arg` (29.002 USSD-Arg, USSD-Res) into `out`, NUL-terminated; returns its octets.
/// `None` without a text, or for one in 8-bit data or an unknown scheme.
pub fn ussd_text(arg: &[u8], out: &mut [u8; USSD_UTF8]) -> Option<u32> {
    let mut it = Tlvs(find(arg, tag::SEQUENCE)?);
    let (tag::OCTETS, &[dcs]) = it.next()? else {
        return None;
    };
    let (tag::OCTETS, s) = it.next()? else {
        return None;
    };
    if s.len() > USSD_MAX {
        return None;
    }
    // 23.038 s5, the cell broadcast scheme: a language named by the scheme or by the text's first characters, then
    // the general and the message groups with the alphabet in bits 3..2
    let (ucs2, skip) = match dcs {
        0x00..=0x0F | 0x20..=0x3F => (false, 0),
        0x10 => (false, 3),
        0x11 => (true, 2),
        0x40..=0x7F if dcs & 0x0C == 0x00 => (false, 0),
        0x40..=0x7F if dcs & 0x0C == 0x08 => (true, 0),
        0xF0..=0xFF if dcs & 0x04 == 0 => (false, 0),
        _ => return None,
    };
    if ucs2 {
        let units = s.get(skip..)?.as_chunks::<2>().0.iter().map(|&u| u16::from_be_bytes(u));
        return Some(put_text(
            out,
            char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)),
        ));
    }
    Some(packed_text(s, skip, out))
}

/// The text packed in the octets `s` (23.038 s6.1.2.3) after its first `skip` characters, into `out`, NUL-terminated;
/// returns its octets.
pub fn packed_text(s: &[u8], skip: usize, out: &mut [u8; USSD_UTF8]) -> u32 {
    let mut n = s.len() * 8 / 7;
    // the carriage return that fills the last octet
    if n.is_multiple_of(8) && n != 0 && s[s.len() - 1] >> 1 == b'\r' {
        n -= 1;
    }
    let skip = skip.min(n);
    gsm7_unpack(s, skip as u32, (n - skip) as u32, out)
}

/// The basic service a request is about (29.002 BasicServiceCode).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BasicService {
    /// A bearer service or group: data calls.
    Bearer(u8),
    /// A teleservice or group: speech, short messages, fax.
    Tele(u8),
}

impl BasicService {
    /// The first one among the elements `v`.
    #[must_use]
    pub fn among(v: &[u8]) -> Option<BasicService> {
        Tlvs(v).find_map(|t| match t {
            (0x82, &[b]) => Some(BasicService::Bearer(b)),
            (0x83, &[b]) => Some(BasicService::Tele(b)),
            _ => None,
        })
    }

    /// Its element, into `b`.
    pub fn write(self, b: &mut Ber) {
        match self {
            BasicService::Bearer(c) => b.tlv(0x82, &[c]),
            BasicService::Tele(c) => b.tlv(0x83, &[c]),
        }
    }
}

/// A number as 29.002's AddressString carries it (the type and plan octet, then the digits) into `num`,
/// NUL-terminated, an international one after a `+`. False when `v` is empty or longer than `num`.
pub fn address(v: &[u8], num: &mut [u8]) -> bool {
    let [kind, digits @ ..] = v else { return false };
    if digits.is_empty() || 2 * digits.len() + 2 > num.len() {
        return false;
    }
    let mut k = 0usize;
    if (kind >> 4) & 7 == 1 {
        num[0] = b'+';
        k = 1;
    }
    bcd_decode(digits, &mut num[k..]);
    true
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::*;
    use crate::ie::cstr;

    /// A USSD parameter's text.
    fn text_of(d: &UssdData) -> String {
        let mut b = Ber::default();
        d.write(&mut b);
        let mut out = [0u8; USSD_UTF8];
        let n = ussd_text(b.done().unwrap(), &mut out).unwrap();
        String::from_utf8(out[..n as usize].to_vec()).unwrap()
    }

    /// `*100#` as every phone sends it: the packed text of 23.038 and the components of 24.080, octet for octet.
    #[test]
    fn a_service_code_is_written_as_the_specification_has_it() {
        let mut b = Ber::default();
        UssdData::of("*100#").write(&mut b);
        let b = b.invoke(1, None, op::PROCESS_USSD);
        let want = [
            0xA1, 0x12, 0x02, 0x01, 0x01, 0x02, 0x01, 0x3B, 0x30, 0x0A, 0x04, 0x01, 0x0F, 0x04, 0x05, 0xAA, 0x18, 0x0C,
            0x36, 0x02,
        ];
        assert_eq!(b.done(), Some(&want[..]));
        let mut m = [0u8; L3_MAX];
        let n = message(0, ss::REGISTER, &want, &mut m);
        assert_eq!(m[..4], [0x0B, 0x3B, 0x1C, 20]);
        m[n..n + 3].copy_from_slice(&[0x7F, 0x01, 0x00]); // the phone's SS version
        assert_eq!(facility_of(&m[..n + 3]), Some(&want[..]));
        let Some(Component::Invoke { id: 1, op: 59, arg }) = component(&want) else {
            panic!("not an invoke")
        };
        let mut out = [0u8; USSD_UTF8];
        assert_eq!(ussd_text(arg, &mut out), Some(5));
        assert_eq!(cstr(&out), b"*100#");
    }

    /// Text of every length comes back as it was, the ones that end on seven spare bits included.
    #[test]
    fn a_text_of_any_length_reads_back() {
        for n in 0..=USSD_SEPTETS {
            let t: String = ('a'..='z').cycle().take(n).collect();
            let d = UssdData::of(&t);
            assert_eq!(d.dcs, USSD_GSM7);
            // 182 characters leave no room for the carriage return, and need none
            assert_eq!(text_of(&d), t, "{n} characters");
        }
        let cut = UssdData::of(&"a".repeat(USSD_SEPTETS + 9));
        assert_eq!(text_of(&cut).len(), USSD_SEPTETS);
        for t in ["1 €\n2 [x]", "Привіт", "a😀b"] {
            assert_eq!(text_of(&UssdData::of(t)), t);
        }
        assert_eq!(UssdData::of("Привіт").dcs, USSD_UCS2);
        assert_eq!(text_of(&UssdData::of(&"ї".repeat(99))).chars().count(), 80);
    }

    #[test]
    fn a_text_in_an_unknown_scheme_is_none() {
        let mut out = [0u8; USSD_UTF8];
        let arg = |dcs: u8| [0x30, 0x06, 0x04, 0x01, dcs, 0x04, 0x01, 0x31];
        assert_eq!(ussd_text(&arg(0x0F), &mut out), Some(1));
        assert_eq!(ussd_text(&arg(0x44), &mut out), None, "8-bit data");
        assert_eq!(ussd_text(&arg(0x90), &mut out), None, "a group for other uses");
        assert_eq!(ussd_text(&[0x30, 0x03, 0x04, 0x01, 0x0F], &mut out), None, "no text");
    }

    /// The answers' three forms, and an answer that links to the request it belongs to.
    #[test]
    fn components_read_back() {
        let mut p = Ber::default();
        p.tlv(0x80, &[STATUS_PROVISIONED | STATUS_ACTIVE]);
        let r = p.result(7, op::INTERROGATE_SS);
        assert_eq!(
            r.done(),
            Some(
                &[
                    0xA2, 0x0B, 0x02, 0x01, 0x07, 0x30, 0x06, 0x02, 0x01, 0x0E, 0x80, 0x01, 0x05
                ][..]
            )
        );
        assert_eq!(
            component(r.done().unwrap()),
            Some(Component::Result {
                id: 7,
                arg: &[0x80, 0x01, 0x05]
            })
        );
        let empty = Ber::default().result(7, op::ERASE_SS);
        assert_eq!(empty.done(), Some(&[0xA2, 0x03, 0x02, 0x01, 0x07][..]));
        assert_eq!(
            component(empty.done().unwrap()),
            Some(Component::Result { id: 7, arg: &[] })
        );
        let e = Ber::error(3, error::NEGATIVE_PW_CHECK);
        assert_eq!(e.done(), Some(&[0xA3, 0x06, 0x02, 0x01, 0x03, 0x02, 0x01, 0x26][..]));
        assert_eq!(component(e.done().unwrap()), Some(Component::Error { id: 3, code: 38 }));
        let j = Ber::reject(3, PROBLEM_UNRECOGNIZED_OPERATION);
        assert_eq!(j.done(), Some(&[0xA4, 0x06, 0x02, 0x01, 0x03, 0x81, 0x01, 0x01][..]));
        assert_eq!(component(j.done().unwrap()), Some(Component::Reject));
        let mut g = Ber::default();
        g.tlv(tag::ENUMERATED, &[0]);
        let g = g.invoke(9, Some(3), op::GET_PASSWORD);
        assert_eq!(
            component(g.done().unwrap()),
            Some(Component::Invoke {
                id: 9,
                op: op::GET_PASSWORD,
                arg: &[0x0A, 0x01, 0x00]
            })
        );
    }

    /// A length past 127 takes two octets, and what does not fit is not written at all.
    #[test]
    fn long_and_too_long() {
        let mut b = Ber::default();
        b.tlv(tag::OCTETS, &[0x55; 130]);
        assert_eq!(b.done().unwrap()[..3], [0x04, 0x81, 130]);
        assert_eq!(find(b.done().unwrap(), tag::OCTETS).map(<[u8]>::len), Some(130));
        b.tlv(tag::OCTETS, &[0x55; 130]);
        assert_eq!(b.done(), None);
    }

    /// Whatever octets a message holds, reading it ends.
    #[test]
    fn a_broken_component_is_none() {
        let whole = [0xA1u8, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x3B];
        assert!(component(&whole).is_some());
        for n in 0..whole.len() {
            assert_eq!(component(&whole[..n]), None, "{n} octets");
        }
        assert_eq!(component(&[0xA1, 0x80, 0x00, 0x00]), None, "indefinite length");
        assert_eq!(facility_of(&[0x0B, 0x3B, 0x1C, 0x05, 0x00]), None);
        assert_eq!(facility_of(&[0x0B, 0x3A, 0x05, 0x00]), None);
        assert_eq!(facility_of(&[0x0B, 0x2A]), None);
        assert_eq!(Tlvs(&[0x04, 0x02, 0x01]).collect::<Vec<_>>(), []);
    }

    #[test]
    fn a_number_reads_with_its_type() {
        let mut num = [0u8; 22];
        assert!(address(&[0x91, 0x51, 0x55, 0x10, 0x32, 0xF4], &mut num));
        assert_eq!(cstr(&num), b"+155501234");
        assert!(address(&[0x81, 0x21, 0xF3], &mut num));
        assert_eq!(cstr(&num), b"123");
        assert!(!address(&[0x81], &mut num));
        assert!(!address(&[0x81; 12], &mut num));
    }
}
