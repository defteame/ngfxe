// SPDX-License-Identifier: MPL-2.0

//! The text messages' messages (resource `0x14`): the phone's folders, what each holds on the phone and on the SIM card,
//! and the messages.
//!
//! The layouts are gnokii's and Gammu's \[R\], measured on 6220 06.34, 6610i 04.40, 7250i 05.41, 3220 06.22 and 5140
//! 03.17 \[C:run\]. A message is a head of its kind, then blocks: its text, its numbers, the time it was saved at. The
//! fields a head holds are the network's own (3GPP 23.040 \[C:doc\]).
//!
//! **Reading leaves a message as it is.** [`read`]'s byte after the location says whether the phone marks the message
//! read: gnokii and Gammu send 1, and an unread message is read from then on; with 0 the answer is the same and the
//! message stays unread \[C:run, all five\].

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::be_u16;
use ngfxe_media::personal::{Bitmap, Keeper, MessageKind, Part, TextMessage, When};

use crate::{isi, pbk, text};

/// The messages' resource (the FBUS frame's type).
pub const PN_SMS: u8 = 0x14;
/// How many messages there are (answer `0x09`).
pub const STATUS: u8 = 0x08;
/// The folders (answer `0x13`).
pub const FOLDERS: u8 = 0x12;
/// The places of a folder's messages (answer `0x0D`; `0x0B` where it cannot say).
pub const LIST: u8 = 0x0C;
/// One message (answer `0x03`).
pub const READ: u8 = 0x02;
/// The folder of the templates, a person's own and the ones that came with the phone. Its name is the phone's language's,
/// its number always this \[C:run\].
pub const TEMPLATES: u8 = 0x05;

/// Its byte in a request, for where a message is kept.
#[must_use]
pub const fn keeper_code(k: Keeper) -> u8 {
    match k {
        Keeper::Sim => 0x01,
        Keeper::Phone => 0x02,
    }
}

/// `0x08`: how many messages there are.
#[must_use]
pub fn status() -> Vec<u8> {
    isi::request(STATUS, &[0, 0])
}

/// Whether [`status`]'s answer counts the messages: the phones refuse while there is no SIM card, or its PIN is not given,
/// and then list its folders as empty \[C:run\].
#[must_use]
pub fn sim_there(p: &[u8]) -> bool {
    p.get(isi::BODY_MSG_ID) == Some(&0x09) && p.get(4) == Some(&0)
}

/// `0x12`: the folders.
#[must_use]
pub fn folders() -> Vec<u8> {
    isi::request(FOLDERS, &[0, 0])
}

/// `0x0C`: the places of the messages in `folder` on `keeper`.
#[must_use]
pub fn list(keeper: Keeper, folder: u8) -> Vec<u8> {
    isi::request(LIST, &[keeper_code(keeper), folder, 0x0F, 0x55, 0x55, 0x55])
}

/// `0x02`: the message at `location` of `folder` on `keeper`, left unread if it is.
#[must_use]
pub fn read(keeper: Keeper, folder: u8, location: u16) -> Vec<u8> {
    let [hi, lo] = location.to_be_bytes();
    isi::request(READ, &[keeper_code(keeper), folder, hi, lo, 0, 0])
}

/// A folder.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Folder {
    /// Its number.
    pub id: u8,
    /// Its name, in the phone's language.
    pub name: String,
}

/// Reads [`folders`]'s answer: a count, then a block a folder (its length, its number, its name's characters and the
/// name); `None` when it is cut short before the first.
#[must_use]
pub fn folders_answer(p: &[u8]) -> Option<Vec<Folder>> {
    let n = usize::from(*p.get(5)?);
    let mut rest = p.get(6..)?;
    let mut out = Vec::new();
    while out.len() < n
        && let Some((b, after)) = rest
            .get(1)
            .filter(|len| **len >= 4)
            .and_then(|len| rest.split_at_checked(usize::from(*len)))
    {
        rest = after;
        let chars = usize::from(b.get(3).copied().unwrap_or_default());
        let name = b.get(4..).unwrap_or_default();
        out.push(Folder {
            id: b.get(2).copied().unwrap_or_default(),
            name: text::ucs2_to_nul(name.get(..chars.saturating_mul(2)).unwrap_or(name)),
        });
    }
    Some(out)
}

/// Reads [`list`]'s answer: the messages' places, lowest first; `None` when it is cut short.
#[must_use]
pub fn list_answer(p: &[u8]) -> Option<Vec<u16>> {
    if *p.get(isi::BODY_MSG_ID)? != 0x0D {
        return Some(Vec::new());
    }
    let n = usize::from(be_u16(p, 6)?);
    let places = p.get(8..)?.chunks_exact(2).take(n);
    let mut out: Vec<u16> = places.filter_map(|c| be_u16(c, 0)).collect();
    out.sort_unstable();
    out.dedup();
    Some(out)
}

/// Reads [`read`]'s answer as a message of `folder`; `None` when it is cut short, or of a kind that is not known.
#[must_use]
pub fn message(p: &[u8], folder: &Folder) -> Option<TextMessage> {
    let state = *p.get(5)?;
    let mut m = TextMessage {
        keeper: if *p.get(6)? == keeper_code(Keeper::Sim) {
            Keeper::Sim
        } else {
            Keeper::Phone
        },
        folder: folder.name.clone(),
        location: be_u16(p, 8)?,
        unread: state == 0x03,
        template: folder.id == TEMPLATES,
        ..TextMessage::default()
    };
    let mut b = p.get(14..)?;
    if *b.first()? == 0xA0 {
        m.picture = picture(b);
        // the message it goes with comes after it; one that came with the phone is the picture alone
        let after = usize::from(be_u16(b, 6)?).saturating_add(4);
        match b.get(after..) {
            Some(rest) if *b.get(1)? > 1 && !rest.is_empty() => b = rest,
            _ => {
                m.kind = MessageKind::Draft;
                m.prebuilt = m.template;
                return Some(m);
            }
        }
    }
    // where the number of blocks is, the coding, and whether the text opens with a header of its own
    let (blocks, coding) = match *b.first()? {
        0x00 => {
            m.time = stamp(b.get(5..)?);
            (15, *b.get(4)?)
        }
        0x01 => {
            m.kind = MessageKind::Report;
            m.time = stamp(b.get(5..)?);
            (19, 0)
        }
        0x02 => {
            m.kind = if state == 0x05 {
                MessageKind::Sent
            } else {
                MessageKind::Draft
            };
            (7, *b.get(5)?)
        }
        _ => return None,
    };
    let header = *b.get(2)? & 0x40 != 0;
    let (mut saved, mut alone) = (None, true);
    let mut rest = b.get(usize::from(blocks + 1u8)..)?;
    for _ in 0..*b.get(usize::from(blocks))? {
        let Some((k, after)) = rest
            .get(1)
            .filter(|len| **len >= 2)
            .and_then(|len| rest.split_at_checked(usize::from(*len).min(rest.len())))
        else {
            break;
        };
        rest = after;
        alone &= k.first() == Some(&0x80);
        match *k.first()? {
            0x80 => words(&mut m, k, coding, header),
            0x82 if k.get(2) == Some(&0x01) => m.number = address(k.get(4..).unwrap_or_default()),
            0x84 => saved = pbk::time(k.get(2..).unwrap_or_default()),
            _ => {}
        }
    }
    // a template the phone came with is its text alone; one a person kept has room for its numbers, whether the phone's
    // clock was set (and it has a time) or not
    m.prebuilt = m.template && m.kind == MessageKind::Draft && m.picture.is_none() && alone;
    m.time = m.time.or(saved);
    Some(m)
}

/// Reads the network's own form of a message (3GPP 23.040 §9.2.2 \[C:doc\]) into `m`: its number, its time and its text;
/// `None` when it is cut short, or of a kind a phone does not keep.
#[must_use]
pub fn network(m: &mut TextMessage, b: &[u8]) -> Option<()> {
    let (first, mut rest) = b.split_first()?;
    let sent = match first & 3 {
        0 => false,
        1 => true,
        _ => return None,
    };
    if sent {
        // the number the phone gave it
        rest = rest.get(1..)?;
    }
    let digits = usize::from(*rest.first()?).div_ceil(2);
    m.number = address(rest.get(..digits.checked_add(2)?)?);
    rest = rest.get(digits.checked_add(2)?..)?;
    let dcs = *rest.get(1)?;
    rest = rest.get(2..)?;
    if sent {
        // how long the network keeps it for its receiver
        rest = rest.get(
            match first & 0x18 {
                0 => 0,
                0x10 => 1,
                _ => 7,
            }..,
        )?;
    } else {
        m.time = stamp(rest);
        rest = rest.get(7..)?;
    }
    let (chars, body) = rest.split_first()?;
    let chars = usize::from(*chars);
    let bytes = match coding_of(dcs) {
        Coding::Gsm7 => (chars * 7).div_ceil(8),
        Coding::Data | Coding::Ucs2 => chars,
    };
    said(m, body.get(..bytes)?, chars, dcs, first & 0x40 != 0);
    Some(())
}

/// A service centre's time: seven numbers of two digits, each with its digits the wrong way round, the last the zone,
/// which says how far the six are from UTC and is left out: they are the sender's local time.
fn stamp(b: &[u8]) -> Option<When> {
    let [year, month, day, hour, minute, second] = b.first_chunk::<6>()?.map(|x| (x & 0x0F) * 10 + (x >> 4));
    When::new(2000 + u16::from(year), month, day, hour, minute, second)
}

/// A number as the network writes it: its digits' count, its type, then two digits a byte; letters, for a sender that
/// has a name instead.
fn address(b: &[u8]) -> String {
    let (Some(&n), Some(&kind)) = (b.first(), b.get(1)) else {
        return String::new();
    };
    let digits = b.get(2..).unwrap_or_default();
    if kind & 0x70 == 0x50 {
        return text::gsm7(digits, 0, usize::from(n) * 4 / 7);
    }
    let mut out = String::from(if kind & 0x70 == 0x10 && n > 0 { "+" } else { "" });
    let each = digits.iter().flat_map(|x| [x & 0x0F, x >> 4]).take(usize::from(n));
    out.extend(each.filter_map(|d| b"0123456789*#abc".get(usize::from(d)).map(|c| char::from(*c))));
    out
}

/// How a text is coded.
enum Coding {
    Gsm7,
    Data,
    Ucs2,
}

/// The coding a message names (3GPP 23.038 §4).
fn coding_of(dcs: u8) -> Coding {
    match dcs >> 4 {
        // the general group, and the one for messages that delete themselves
        0x0..=0x7 => match dcs & 0x0C {
            0x04 => Coding::Data,
            0x08 => Coding::Ucs2,
            _ => Coding::Gsm7,
        },
        // a message that waits, in UCS-2
        0xE => Coding::Ucs2,
        0xF if dcs & 0x04 != 0 => Coding::Data,
        _ => Coding::Gsm7,
    }
}

/// The text block `k` as `m`'s text: its bytes' count, its characters' count, then the text, after a header of its own
/// where it has one.
fn words(m: &mut TextMessage, k: &[u8], dcs: u8, header: bool) {
    let n = usize::from(k.get(2).copied().unwrap_or_default());
    let chars = usize::from(k.get(3).copied().unwrap_or_default());
    let body = k.get(4..).unwrap_or_default();
    said(m, body.get(..n).unwrap_or(body), chars, dcs, header);
}

/// `body`, of `chars` characters, as `m`'s text, after a header of its own where it has one.
fn said(m: &mut TextMessage, body: &[u8], chars: usize, dcs: u8, header: bool) {
    let mut head = 0;
    if header && let Some(len) = body.first() {
        head = usize::from(*len) + 1;
        let (part, port) = elements(body.get(1..head).unwrap_or_default());
        m.part = part;
        m.data = port;
    }
    let after = body.get(head..).unwrap_or_default();
    match coding_of(dcs) {
        _ if m.data => {}
        // a picture's words are a byte a character
        Coding::Data if m.picture.is_some() => m.text = after.iter().map(|b| char::from(*b)).collect(),
        Coding::Data => m.data = true,
        Coding::Ucs2 => m.text = text::ucs2_to_nul(after),
        // the header takes whole characters, so the text begins at the next one
        Coding::Gsm7 => {
            let skip = (head * 8).div_ceil(7);
            m.text = text::gsm7(body, skip, chars.saturating_sub(skip));
        }
    }
}

/// What a text's own header says: its part in a longer one, and whether it is for a program, by a port.
fn elements(mut h: &[u8]) -> (Option<Part>, bool) {
    let (mut part, mut port) = (None, false);
    while let [id, len, rest @ ..] = h {
        let Some((e, after)) = rest.split_at_checked(usize::from(*len)) else {
            break;
        };
        h = after;
        match (id, e) {
            (0x00, [r, of, number]) => part = Some((u16::from(*r), *of, *number)),
            (0x08, [hi, lo, of, number]) => part = Some((u16::from_be_bytes([*hi, *lo]), *of, *number)),
            (0x04 | 0x05, _) => port = true,
            _ => {}
        }
    }
    let part = part.map(|(reference, of, number)| Part { reference, number, of });
    (part.filter(|p| p.of > 1), port)
}

/// The picture of a picture message, its first part: its width, height and length in bytes at 12, then its rows from 16.
fn picture(b: &[u8]) -> Option<Bitmap> {
    let n = usize::from(be_u16(b, 14)?);
    Some(Bitmap {
        width: *b.get(12)?,
        height: *b.get(13)?,
        rows: b.get(16..)?.get(..n)?.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    fn folder(id: u8, name: &str) -> Folder {
        Folder {
            id,
            name: name.to_string(),
        }
    }

    /// "Hello from the network" as 6220 06.34 answers it, unread on the SIM card.
    const HELLO: [u8; 80] = [
        0x01, 0x63, 0x00, 0x03, 0x00, 0x03, 0x01, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x40, 0x04, 0x00,
        0x00, 0x62, 0x10, 0x10, 0x00, 0x00, 0x31, 0x00, 0x00, 0x00, 0x00, 0x03, 0x82, 0x0C, 0x01, 0x06, 0x08, 0x91,
        0x51, 0x55, 0x10, 0x00, 0x00, 0x00, 0x82, 0x0C, 0x02, 0x06, 0x05, 0x91, 0x51, 0x55, 0x10, 0x00, 0x00, 0x00,
        0x80, 0x18, 0x14, 0x16, 0xC8, 0x32, 0x9B, 0xFD, 0x06, 0x99, 0xE5, 0xEF, 0x36, 0x88, 0x8E, 0x2E, 0x83, 0xDC,
        0x65, 0xFA, 0xFD, 0x2D, 0x5F, 0x03, 0x00, 0x00,
    ];

    #[test]
    fn requests_are_the_measured_bytes() {
        assert_eq!(status(), [0, 1, 0, 8, 0, 0]);
        assert!(sim_there(&[1, 0x63, 0, 9, 0, 8]) && !sim_there(&[1, 0x63, 0, 9, 0x0F, 0]));
        assert_eq!(folders(), [0, 1, 0, 0x12, 0, 0]);
        assert_eq!(list(Keeper::Phone, 5), [0, 1, 0, 0x0C, 2, 5, 0x0F, 0x55, 0x55, 0x55]);
        // the last two bytes 0: an unread message stays unread
        assert_eq!(read(Keeper::Sim, 2, 1), [0, 1, 0, 2, 1, 2, 0, 1, 0, 0]);
    }

    #[test]
    fn folders_and_places_are_read() {
        let mut p = alloc::vec![0x01, 0x63, 0, 0x13, 0, 2];
        for (id, name) in [(2u8, "Inbox"), (4, "Archive")] {
            let mut b = alloc::vec![1, 0x58, id, name.len() as u8];
            b.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
            b.resize(0x58, 0);
            p.extend(b);
        }
        assert_eq!(
            folders_answer(&p),
            Some(alloc::vec![folder(2, "Inbox"), folder(4, "Archive")])
        );
        assert_eq!(folders_answer(&p[..20]).map(|f| f.len()), Some(0));
        let l = [0x01, 0x63, 0, 0x0D, 0, 0, 0, 2, 0, 2, 0, 1, 0x55, 0x55];
        assert_eq!(list_answer(&l), Some(alloc::vec![1, 2]));
        assert_eq!(list_answer(&[0x01, 0x63, 0, 0x0B, 0]), Some(Vec::new()));
    }

    #[test]
    fn a_received_message_is_read() {
        assert_eq!(
            message(&HELLO, &folder(2, "Inbox")),
            Some(TextMessage {
                keeper: Keeper::Sim,
                folder: "Inbox".to_string(),
                location: 1,
                unread: true,
                time: When::new(2026, 1, 1, 0, 0, 13),
                number: "+15550100".to_string(),
                text: "Hello from the network".to_string(),
                ..TextMessage::default()
            })
        );
        let mut read = HELLO;
        read[5] = 1;
        assert!(!message(&read, &folder(2, "Inbox")).expect("a message").unread);
    }

    /// A template of 6220 06.34's, one a person saved there, and one saved in the Archive: a person's has its numbers'
    /// blocks, and a time where the phone's clock was set.
    #[test]
    fn a_template_is_told_from_a_persons_own() {
        let came = [
            0x01, 0x63, 0, 3, 0, 7, 2, 5, 0, 1, 0, 0, 0, 1, 2, 0x18, 1, 0, 0, 0, 0, 1, 0x80, 0x10, 0x0C, 0x0C, 0x50,
            0x76, 0x39, 0x3C, 0x2F, 0x83, 0xC6, 0x61, 0x36, 0x1B, 0x04, 0,
        ];
        // told by the folder's number, whatever the phone's language calls it
        let m = message(&came, &folder(5, "Mallit")).expect("a message");
        assert!(m.template && m.prebuilt && m.time.is_none() && m.kind == MessageKind::Draft);
        assert_eq!(m.text.chars().count(), 12);
        let own = [
            0x01, 0x63, 0, 3, 0, 7, 2, 5, 0, 0x15, 0, 0, 0, 1, 2, 0x2C, 1, 0, 0, 0, 0, 4, 0x82, 8, 1, 0, 0, 0, 0, 0,
            0x82, 8, 2, 0, 0, 0, 0, 0, 0x80, 8, 2, 2, 0xC7, 0x37, 0, 0, 0x84, 0x0C, 7, 0xEA, 12, 7, 10, 0x1F, 0x2B, 0,
            0, 0,
        ];
        let m = message(&own, &folder(5, "Templates")).expect("a message");
        assert!(m.template && !m.prebuilt);
        assert_eq!((m.text.as_str(), m.number.as_str()), ("Go", ""));
        assert_eq!(m.time, When::new(2026, 12, 7, 10, 31, 43));
        let unset = [
            0x01, 0x63, 0, 3, 0, 7, 2, 5, 0, 0x15, 0, 0, 0, 1, 2, 0x20, 1, 0, 0, 0, 0, 3, 0x82, 8, 1, 0, 0, 0, 0, 0,
            0x82, 8, 2, 0, 0, 0, 0, 0, 0x80, 8, 2, 2, 0xC2, 0x32, 0, 0,
        ];
        let m = message(&unset, &folder(5, "Templates")).expect("a message");
        assert!(m.template && !m.prebuilt && m.time.is_none());
        assert_eq!(m.text, "Be");
        let mut archived = own;
        archived[5] = 5;
        let m = message(&archived, &folder(3, "Sent items")).expect("a message");
        assert_eq!((m.kind, m.template, m.prebuilt), (MessageKind::Sent, false, false));
    }

    #[test]
    fn a_picture_message_has_its_picture() {
        let mut p = alloc::vec![0x01, 0x63, 0, 3, 0, 7, 2, 5, 0, 0x0B, 0, 0, 0, 1];
        p.extend([0xA0, 1, 1, 0x0C, 0xA1, 0x55, 1, 8, 2, 1, 0, 1, 72, 28, 0, 252]);
        p.extend((0..252u16).map(|i| i as u8));
        let m = message(&p, &folder(5, "Templates")).expect("a message");
        let b = m.picture.expect("a picture");
        assert_eq!((b.width, b.height, b.rows.len()), (72, 28, 252));
        assert!(m.prebuilt && m.text.is_empty());
        // one whose words a person wrote: the picture, then the message
        let mut own = p.clone();
        own[14..24].copy_from_slice(&[0xA0, 2, 1, 0x30, 0xA1, 0, 1, 8, 1, 0]);
        own.extend([
            2, 0x24, 1, 0, 0, 4, 0, 3, 0x82, 8, 1, 0, 0, 0, 0, 0, 0x82, 8, 2, 0, 0, 0, 0, 0,
        ]);
        own.extend([0x80, 0x0C, 6, 6, 0x4E, 0x61, 0x6A, 0x65, 0x61, 0xE5, 0, 0]);
        let m = message(&own, &folder(5, "Templates")).expect("a message");
        assert!(m.template && !m.prebuilt && m.picture.is_some() && m.kind == MessageKind::Draft);
        assert_eq!((m.text.as_str(), m.data), ("Najeaå", false));
        for n in 0..own.len() {
            let _ = message(&own[..n], &folder(5, "Templates"));
        }
        p.pop();
        assert!(
            message(&p, &folder(5, "Templates"))
                .expect("a message")
                .picture
                .is_none()
        );
    }

    /// A message of `HELLO`'s head with `block` as its text, the coding and whether it has a header.
    fn coded(dcs: u8, header: bool, chars: u8, body: &[u8]) -> TextMessage {
        let mut p = HELLO[..54].to_vec();
        p[16] |= if header { 0x40 } else { 0 };
        p[18] = dcs;
        p.extend([0x80, body.len() as u8 + 4, body.len() as u8, chars]);
        p.extend_from_slice(body);
        message(&p, &folder(2, "Inbox")).expect("a message")
    }

    /// A part of a longer text: the header's characters are no text, whichever alphabet it is in.
    #[test]
    fn a_part_of_a_longer_text_begins_after_its_header() {
        let header = [5, 0, 3, 0x2A, 2, 1];
        // "Hello" from the eighth septet on: 6 octets are 48 bits, one bit of fill
        let mut gsm = header.to_vec();
        let septets = [0x48u8, 0x65, 0x6C, 0x6C, 0x6F];
        let mut bits = 49usize;
        gsm.resize(11, 0);
        for s in septets {
            for k in 0..7 {
                gsm[bits / 8] |= (s >> k & 1) << (bits % 8);
                bits += 1;
            }
        }
        let m = coded(0, true, 7 + 5, &gsm);
        let part = Some(Part {
            reference: 0x2A,
            number: 1,
            of: 2,
        });
        assert_eq!((m.text.as_str(), m.part), ("Hello", part));
        let mut ucs = alloc::vec![6, 8, 4, 0x01, 0x2A, 3, 2];
        ucs.extend("Zażółć".encode_utf16().flat_map(u16::to_be_bytes));
        let m = coded(8, true, ucs.len() as u8, &ucs);
        assert_eq!(m.text, "Zażółć");
        assert_eq!(m.part.map(|p| (p.reference, p.number, p.of)), Some((0x012A, 2, 3)));
        // a tone sent to its port is data, though it is coded as text would be
        let tone = [6, 5, 4, 0x15, 0x81, 0, 0, 2, 0x4A, 0x3A];
        let m = coded(4, true, 10, &tone);
        assert!(m.data && m.text.is_empty() && m.part.is_none());
        assert!(coded(0xF5, false, 3, &[1, 2, 3]).data);
    }

    #[test]
    fn a_sender_may_have_a_name() {
        // "Bank": 4 letters in 4 octets, counted in half-octets
        assert_eq!(address(&[7, 0xD0, 0xC2, 0xB0, 0x7B, 0x0D]), "Bank");
        assert_eq!(address(&[7, 0x81, 0x55, 0x15, 0x32, 0xF4]), "5551234");
        assert_eq!(address(&[0, 0x91]), "");
        assert_eq!(address(&[]), "");
    }

    #[test]
    fn a_damaged_message_never_reads_past_its_end() {
        let f = folder(2, "Inbox");
        for n in 0..HELLO.len() {
            let _ = message(&HELLO[..n], &f);
        }
        for at in 0..HELLO.len() {
            for v in [0, 1, 2, 0x40, 0x7F, 0x80, 0xA0, 0xFF] {
                let mut q = HELLO;
                q[at] = v;
                let _ = message(&q, &f);
                let _ = folders_answer(&q);
                let _ = list_answer(&q);
            }
        }
    }
}
