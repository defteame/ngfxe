// SPDX-License-Identifier: MPL-2.0

//! The phone's answers, decoded as the tools decode them (gnokii's `ParseLayout()`, `NK6510_IncomingPhonebook()` +
//! `phonebook_decode()`, the version block's lines, GSM 03.38 and 04.08, and the phone's `COMMON_MESSAGE`).
//!
//! A slice past an answer's end is clamped; a single byte read past the end is [`Error::Malformed`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use serde::Serialize;

use super::Error;
use crate::sl;

/// `b[i]`, or an error when the answer ends first.
///
/// # Errors
///
/// [`Error::Malformed`] naming `what` and the index.
pub fn at(b: &[u8], i: usize, what: &str) -> Result<u8, Error> {
    b.get(i)
        .copied()
        .ok_or_else(|| Error::Malformed(format!("{what}: {} byte(s), no byte {i}", b.len())))
}

/// Latin-1, byte for character.
#[must_use]
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&x| char::from(x)).collect()
}

/// A string up to its first NUL, as Latin-1.
#[must_use]
pub fn cstr(b: &[u8]) -> String {
    latin1(b.split(|&x| x == 0).next().unwrap_or(&[]))
}

/// The version block's lines: up to the first NUL, Latin-1, split at `\n`.
#[must_use]
pub fn version_lines(s: &[u8]) -> Vec<String> {
    cstr(s).split('\n').map(String::from).collect()
}

/// UCS-2 big-endian up to the first NUL character; what does not decode becomes U+FFFD (`ngfxe_phonet::text::ucs2_be`).
#[must_use]
pub fn decode_ucs2(b: &[u8]) -> String {
    let s = ngfxe_phonet::text::ucs2_be(b);
    match s.split_once('\0') {
        Some((head, _)) => String::from(head),
        None => s,
    }
}

/// A GSM 04.08 number: its length byte, the type of number, BCD digits (low nibble first, 0xF a filler); `+` for an
/// international number. The network's copy is `ngfxe_gsm::sms::addr_decode`, in a layer this one may not reach;
/// `tests/tests/gsm_text.rs` checks the two agree on an RP address.
#[must_use]
pub fn gsm_number(b: &[u8]) -> String {
    const DIGITS: &[u8; 15] = b"0123456789*#abc";
    if b.len() < 2 {
        return String::new();
    }
    let mut s = String::new();
    if b[1] & 0x70 == 0x10 {
        s.push('+');
    }
    for &x in &b[2..] {
        for d in [x & 0x0F, x >> 4] {
            if d != 0x0F {
                s.push(char::from(DIGITS[usize::from(d)]));
            }
        }
    }
    s
}

/// GSM 03.38's default alphabet, the 128 septets in order.
pub const GSM7: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞ\x1bÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";

/// `septets` characters of packed GSM 7-bit text, fewer when the bytes end first. The network's copy is
/// `ngfxe_gsm::ie::gsm7_unpack` (ASCII, `'?'` where there is none); `tests/tests/gsm_text.rs` checks the two agree.
#[must_use]
pub fn unpack_gsm7(b: &[u8], septets: usize) -> String {
    let table: Vec<char> = GSM7.chars().collect();
    let mut out = String::new();
    let mut n = 0usize;
    let mut acc = 0u32;
    let mut bits = 0u32;
    for &x in b {
        if n >= septets {
            break;
        }
        acc |= u32::from(x) << bits;
        bits += 8;
        while bits >= 7 && n < septets {
            out.push(table[(acc & 0x7F) as usize]);
            n += 1;
            acc >>= 7;
            bits -= 7;
        }
    }
    out
}

/// A message read from a folder (`gnokii --getsms`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Sms {
    /// `deliver`, `status report`, `submit`, or the byte in hex.
    #[serde(rename = "type")]
    pub kind: String,
    /// A delivered message's service-centre time stamp, `20YY-MM-DD hh:mm:ss`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// Who sent it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    /// The service centre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub centre: Option<String>,
    /// The text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The memory it was read from.
    pub memory: u8,
    /// Its location there.
    pub location: u16,
}

/// gnokii's `ParseLayout()` on the `0x14/0x03` answer, from byte 13; the caller fills `memory` and `location`.
///
/// # Errors
///
/// [`Error::Malformed`] for an answer too short for its own layout.
pub fn parse_sms(payload: &[u8]) -> Result<Sms, Error> {
    const W: &str = "the message";
    let m = sl(payload, 13, payload.len());
    let t = at(m, 1, W)?;
    let mut out = Sms {
        kind: match t {
            0x00 => String::from("deliver"),
            0x01 => String::from("status report"),
            0x02 => String::from("submit"),
            other => format!("{other:02X}"),
        },
        ..Sms::default()
    };
    let mut dcs = at(m, 5, W)?;
    let block = match t {
        0x00 => {
            let bcd: Vec<u8> = sl(m, 6, 13).iter().map(|&x| (x & 0x0F) * 10 + (x >> 4)).collect();
            let d = |k: usize| {
                bcd.get(k)
                    .copied()
                    .ok_or_else(|| Error::Malformed(format!("{W}: a short time stamp")))
            };
            out.time = Some(format!(
                "20{:02}-{:02}-{:02} {:02}:{:02}:{:02}",
                d(0)?,
                d(1)?,
                d(2)?,
                d(3)?,
                d(4)?,
                d(5)?
            ));
            16
        }
        0x01 => 20,
        _ => {
            dcs = at(m, 6, W)?;
            8
        }
    };
    let n = at(m, block, W)?;
    let mut p = block + 1;
    for _ in 0..n {
        if p + 2 > m.len() {
            break;
        }
        let (kind, ln) = (m[p], m[p + 1]);
        if kind == 0x82 && matches!(at(m, p + 2, W)?, 0x01 | 0x02) {
            let len = usize::from(at(m, p + 3, W)?);
            let number = gsm_number(sl(m, p + 4, p + 4 + len));
            if m[p + 2] == 0x01 {
                out.sender = Some(number);
            } else {
                out.centre = Some(number);
            }
        } else if kind == 0x80 {
            let ud = sl(m, p + 4, p + 4 + usize::from(at(m, p + 2, W)?));
            out.text = Some(if dcs & 0x0C == 0x08 {
                decode_ucs2(ud)
            } else {
                unpack_gsm7(ud, usize::from(at(m, p + 3, W)?))
            });
        }
        p += usize::from(ln.max(1));
    }
    Ok(out)
}

/// `COMMON_MESSAGE` (message id 0xF0) from the phone's router.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CommonMessage {
    /// Its sub id.
    pub sub: u8,
    /// The message id it answers.
    pub id: u8,
    /// For sub 0x14 ("not reachable"): 0x00 a server registered but not up yet, 0x01 an explicit object with no task.
    pub status: Option<u8>,
}

/// The payload as a `COMMON_MESSAGE`, or `None` for any other message.
#[must_use]
pub fn common_message(payload: &[u8]) -> Option<CommonMessage> {
    if payload.len() < 6 || payload[3] != 0xF0 {
        return None;
    }
    Some(CommonMessage {
        sub: payload[4],
        id: payload[5],
        status: if payload[4] == 0x14 && payload.len() > 6 {
            Some(payload[6])
        } else {
            None
        },
    })
}

/// A phonebook location.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct PhonebookEntry {
    /// Why there is no entry: `empty`, `invalid location`, `invalid memory`, or the cause in hex.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The numbers (an entry with no error).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub numbers: Option<Vec<String>>,
    /// The name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The caller group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u8>,
    /// The location read.
    pub location: u16,
}

/// gnokii's `NK6510_IncomingPhonebook()` 0x08 + `phonebook_decode()`; the caller fills `location`.
///
/// # Errors
///
/// [`Error::Malformed`] for an answer too short for its own layout.
pub fn parse_phonebook(payload: &[u8]) -> Result<PhonebookEntry, Error> {
    const W: &str = "the phonebook entry";
    if at(payload, 6, W)? == 0x0F {
        let cause = at(payload, 10, W)?;
        return Ok(PhonebookEntry {
            error: Some(match cause {
                0x30 | 0x33 => String::from("empty"),
                0x34 => String::from("invalid location"),
                0x31 => String::from("invalid memory"),
                other => format!("{other:02X}"),
            }),
            ..PhonebookEntry::default()
        });
    }
    let mut out = PhonebookEntry {
        numbers: Some(Vec::new()),
        ..PhonebookEntry::default()
    };
    let blocks = at(payload, 21, W)?;
    let mut p = 22usize;
    for _ in 0..blocks {
        if p + 4 > payload.len() {
            break;
        }
        let (kind, size) = (payload[p], usize::from(payload[p + 3]));
        let b = sl(payload, p, p + size);
        match kind {
            0x07 => out.name = Some(decode_ucs2(sl(b, 6, 6 + usize::from(at(b, 5, W)?)))),
            0x0B => {
                let number = decode_ucs2(sl(b, 10, 10 + usize::from(at(b, 9, W)?)));
                out.numbers.get_or_insert_with(Vec::new).push(number);
            }
            0x1E => out.group = Some(at(b, 5, W)?),
            _ => {}
        }
        p += size.max(1);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gsm_alphabet_has_128_septets() {
        assert_eq!(GSM7.chars().count(), 128);
        assert_eq!(GSM7.chars().nth(0x41), Some('A'));
        assert_eq!(GSM7.chars().nth(0x1B), Some('\x1b'));
    }

    #[test]
    fn packed_text_unpacks() {
        // "hellohello", GSM 03.38's own example
        let packed = [0xE8, 0x32, 0x9B, 0xFD, 0x46, 0x97, 0xD9, 0xEC, 0x37];
        assert_eq!(unpack_gsm7(&packed, 10), "hellohello");
        assert_eq!(unpack_gsm7(&packed, 5), "hello");
        assert_eq!(unpack_gsm7(&[], 3), "");
    }

    #[test]
    fn numbers_and_strings_decode() {
        assert_eq!(gsm_number(&[0x06, 0x91, 0x51, 0x55, 0x21, 0x43]), "+15551234");
        assert_eq!(gsm_number(&[0x05, 0x81, 0x21, 0xF3]), "123");
        assert_eq!(gsm_number(&[0x05]), "");
        assert_eq!(decode_ucs2(&[0x00, 0x41, 0x00, 0x6C, 0x00, 0x00, 0x00, 0x42]), "Al");
        assert_eq!(decode_ucs2(&[0x00, 0x41, 0x00]), "A\u{FFFD}");
        assert_eq!(
            version_lines(b"V 9.99\n01-01-26\nXX-0\0junk"),
            ["V 9.99", "01-01-26", "XX-0"]
        );
        assert_eq!(version_lines(b""), [""]);
    }

    #[test]
    fn common_messages() {
        assert_eq!(
            common_message(&[0x01, 0x08, 0x00, 0xF0, 0x14, 0x01, 0x01]),
            Some(CommonMessage {
                sub: 0x14,
                id: 0x01,
                status: Some(0x01)
            })
        );
        assert_eq!(
            common_message(&[0x01, 0x08, 0x00, 0xF0, 0x01, 0x7E]),
            Some(CommonMessage {
                sub: 0x01,
                id: 0x7E,
                status: None
            })
        );
        assert_eq!(common_message(&[0x01, 0x08, 0x00, 0x08, 0x01, 0x7E]), None);
    }

    #[test]
    fn a_short_answer_is_malformed_not_a_panic() {
        assert!(matches!(parse_sms(&[0; 14]), Err(Error::Malformed(_))));
        assert!(matches!(parse_phonebook(&[0; 6]), Err(Error::Malformed(_))));
        assert_eq!(sl(&[1, 2, 3], 2, 9), &[3]);
        assert_eq!(sl(&[1, 2, 3], 5, 9), &[] as &[u8]);
    }
}
