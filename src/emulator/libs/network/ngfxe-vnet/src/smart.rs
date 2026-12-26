// SPDX-License-Identifier: MPL-2.0

//! **Special texts** (`--smart-in`): short messages to a port of the phone of its own, on which it takes a business card,
//! a calendar entry, a ringing tone, a logo, a picture message or a bookmark for what it is. From a number or a name,
//! as a text; what one short message does not hold goes in parts, which the phone joins by their header (3GPP TS 23.040
//! s9.2.3.24).
//!
//! The tone and the logos are the Smart Messaging Specification's (Nokia, 3.0.0), the card and the entry their own
//! formats' text, and the bookmark an *Over The Air Settings Specification* document (Ericsson and Nokia, 7.0), pushed as
//! the browser's settings are ([`crate::ota::browser`]).

use alloc::vec::Vec;

use ngfxe_emu_core::smart::{LOGO, NoSmart, Note, PICTURE, Smart, Tone, bookmark, dots, smart};
use ngfxe_gsm::ie::{self, cstr};
use ngfxe_gsm::sms::{self, TextData, UD_MAX};

use crate::ota::{browser, wdp};
use crate::smsc::{HeldSms, Ready};
use crate::{CStr, Effects, Vnet, vout};

/// The tempos a tone's five bits name, in quarter notes a minute.
const TEMPOS: [u16; 32] = [
    25, 28, 31, 35, 40, 45, 50, 56, 63, 70, 80, 90, 100, 112, 125, 140, 160, 180, 200, 225, 250, 285, 320, 355, 400,
    450, 500, 565, 635, 715, 800, 900,
];

/// A tone's words, each its bits and their count.
mod rtpl {
    /// The command *ringing tone programming*, with the bit that fills its octet.
    pub(super) const PROGRAMMING: u8 = 0x4A;
    /// The command *sound*.
    pub(super) const SOUND: (u32, u32) = (0b001_1101, 7);
    /// The song type *basic*.
    pub(super) const BASIC: (u32, u32) = (0b001, 3);
    /// A pattern's header: its mark, its name (the first) and no repeat.
    pub(super) const PATTERN: (u32, u32) = (0, 3 + 2 + 4);
    /// The instructions' marks, three bits each.
    pub(super) const NOTE: u32 = 0b001;
    pub(super) const SCALE: u32 = 0b010;
    pub(super) const TEMPO: u32 = 0b100;
}

/// Bits, the highest first, into octets.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    free: u32,
}

impl Bits {
    fn put(&mut self, (value, bits): (u32, u32)) {
        for i in (0..bits).rev() {
            if self.free == 0 {
                self.out.push(0);
                self.free = 8;
            }
            self.free -= 1;
            if let Some(last) = self.out.last_mut() {
                *last |= ((value >> i & 1) as u8) << self.free;
            }
        }
    }
}

/// The tone `t` as a phone takes it: one song of one pattern, played once.
fn tone(t: &Tone<'_>) -> Vec<u8> {
    let mut song = Bits::default();
    let mut count = 1;
    let tempo = TEMPOS
        .iter()
        .enumerate()
        .min_by_key(|(_, m)| m.abs_diff(t.beats))
        .map_or(8, |(i, _)| i as u32);
    song.put((rtpl::TEMPO << 5 | tempo, 8));
    let mut octave = None;
    for n in t.notes() {
        let Note {
            pitch, halved, dotted, ..
        } = n;
        if pitch.is_some() && octave != Some(n.octave) {
            octave = Some(n.octave);
            song.put((rtpl::SCALE << 2 | u32::from(n.octave - 4), 5));
            count += 1;
        }
        let note = rtpl::NOTE << 4 | u32::from(pitch.unwrap_or(0));
        song.put((note << 5 | u32::from(halved) << 2 | u32::from(dotted), 12));
        count += 1;
    }
    let mut w = Bits::default();
    w.put((2, 8));
    w.put((u32::from(rtpl::PROGRAMMING), 8));
    w.put(rtpl::SOUND);
    w.put(rtpl::BASIC);
    w.put((t.name.len() as u32, 4));
    for b in t.name.bytes() {
        w.put((u32::from(b), 8));
    }
    w.put((1, 8));
    w.put(rtpl::PATTERN);
    w.put((count, 8));
    // the pattern goes on where the header ends, in the middle of an octet
    let bits = song.out.len() as u32 * 8 - song.free;
    for i in 0..bits {
        let octet = song.out[(i / 8) as usize];
        w.put((u32::from(octet >> (7 - i % 8) & 1), 1));
    }
    w.out.push(0);
    w.out
}

/// A card or an entry as its format has it: every line ended by a carriage return and a line feed.
fn lines(content: &str) -> Vec<u8> {
    content.lines().flat_map(|l| l.bytes().chain(*b"\r\n")).collect()
}

/// The specification's version, a logo's and a picture message's first octet.
const VERSION: u8 = b'0';

/// The picture of `size` at the start of `content` in the over-the-air bitmap format: one plane of a dot a bit, the
/// ink's set.
fn bitmap(content: &str, size: (usize, usize)) -> Vec<u8> {
    let digit = |b: u8| char::from(b).to_digit(16).unwrap_or(0) as u8;
    let digits = dots(content, size).map_or("", |(d, _)| d);
    let mut o = alloc::vec![0, size.0 as u8, size.1 as u8, 1];
    o.extend(
        digits
            .as_bytes()
            .chunks_exact(2)
            .map(|p| digit(p[0]) << 4 | digit(p[1])),
    );
    o
}

/// A logo, with the network it is for (an operator's).
fn logo(content: &str, plmn: Option<[u8; 3]>) -> Vec<u8> {
    let mut o = alloc::vec![VERSION];
    if let Some(p) = plmn {
        o.extend_from_slice(&p);
        o.push(b'\n');
    }
    o.extend(bitmap(content, LOGO));
    o
}

/// A picture message: its text in ISO 8859-1, where it has one, and its picture, each after its number and its length.
fn picture(content: &str) -> Vec<u8> {
    const TEXT: u8 = 0;
    const BITMAP: u8 = 2;
    let text = dots(content, PICTURE).map_or("", |(_, rest)| rest.trim_start());
    let text: Vec<u8> = text.chars().filter_map(|c| u8::try_from(c).ok()).collect();
    let mut o = alloc::vec![VERSION];
    for (item, octets) in [(TEXT, text), (BITMAP, bitmap(content, PICTURE))] {
        if !octets.is_empty() {
            o.push(item);
            o.extend_from_slice(&(octets.len() as u16).to_be_bytes());
            o.extend(octets);
        }
    }
    o
}

impl Vnet {
    /// The octets the phone's port gets for `content` of `kind`, and the port they come from.
    fn smart_octets(&self, kind: Smart, content: &str) -> (Vec<u8>, u16) {
        let port = kind.port();
        match kind {
            Smart::Card | Smart::Entry => (lines(content), port),
            Smart::Tone => (Tone::parse(content).map(|t| tone(&t)).unwrap_or_default(), port),
            Smart::Logo => {
                let mut lai = [0; 5];
                ie::lai(self.cell.mcc, self.cell.mnc, self.cell.mnc3, 0, &mut lai);
                (logo(content, Some([lai[0], lai[1], lai[2]])), port)
            }
            Smart::GroupLogo => (logo(content, None), port),
            Smart::Picture => (picture(content), port),
            Smart::Bookmark => {
                let (url, name) = bookmark(content);
                (browser::push_bookmark(self.rp_ref, url, name), browser::SRC_PORT)
            }
        }
    }

    /// Queues a special text for the subscriber, in as many short messages as it takes, and pages it (once registered).
    /// False, with a line and nothing queued, when `from` is neither a number nor a name, `content` is not what `kind`
    /// holds ([`ngfxe_emu_core::smart`]) or the queue has no room for all of them.
    pub fn smart_to_ms(&mut self, fx: &mut Effects, from: &[u8], kind: Smart, content: &str) -> bool {
        let from = cstr(from);
        let held = self.mt_n as usize;
        // grows with every text taken, as a text's (`sms_to_ms`)
        let reference = self.rp_ref.wrapping_add(self.mt_n as u8);
        let cut = match smart(kind, content) {
            Err(NoSmart::Content) => Err("its content is not one the kind holds"),
            Err(NoSmart::Long) => Err("it is too long"),
            Ok(()) if sms::tp_sender(from, &mut [0; 16]) == 0 => Err("that is neither a number nor a name"),
            Ok(()) => {
                let (octets, src) = self.smart_octets(kind, content);
                let parts = wdp::parts(&octets, kind.port(), src, reference).unwrap_or_default();
                if parts.is_empty() || held.saturating_add(parts.len()) > self.mt.len() {
                    Err("the service centre is full")
                } else {
                    Ok((octets.len(), parts))
                }
            }
        };
        let (octets, parts) = match cut {
            Ok(c) => c,
            Err(why) => {
                vout!(
                    self,
                    fx,
                    "NET  special text for the phone from {} ({}): {why}",
                    CStr(from),
                    kind.name()
                );
                return false;
            }
        };
        let of = parts.len() as u8;
        for (i, p) in parts.iter().enumerate() {
            let mut ud = [0u8; UD_MAX];
            ud[..p.len()].copy_from_slice(p);
            let data = TextData {
                dcs: sms::DCS_8BIT_CLASS1,
                udhi: true,
                udl: p.len() as u8,
                len: p.len() as u8,
                ud,
            };
            self.mt[held + i] = HeldSms::ready(
                from,
                &Ready {
                    seq: i as u8 + 1,
                    of,
                    data,
                },
            );
        }
        self.mt_n += u32::from(of);
        vout!(
            self,
            fx,
            "NET  special text for the phone from {} ({}): {octets} octets in {of} message(s)",
            CStr(from),
            kind.name()
        );
        if self.page_left == 0 {
            self.page(fx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read back bit by bit: the header, the name, one pattern, then the tempo, the octave where it changes, the notes.
    #[test]
    fn a_tone_bit_by_bit() {
        let o = tone(&Tone::parse("Ab:d=8,o=5,b=125:c,p,4d#6.").unwrap());
        assert_eq!(o[..2], [0x02, 0x4A]);
        let mut at = 16;
        let mut take = |n: u32| {
            let mut v = 0u32;
            for _ in 0..n {
                v = v << 1 | u32::from(o[at / 8] >> (7 - at % 8) & 1);
                at += 1;
            }
            v
        };
        assert_eq!((take(7), take(3), take(4)), (0b001_1101, 1, 2));
        assert_eq!((take(8), take(8)), (u32::from(b'A'), u32::from(b'b')));
        assert_eq!(
            (take(8), take(9), take(8)),
            (1, 0, 6),
            "one pattern, once, of six instructions"
        );
        assert_eq!((take(3), take(5)), (0b100, 14), "125 a minute");
        assert_eq!((take(3), take(2)), (0b010, 1), "A is 880 Hz");
        assert_eq!((take(3), take(4), take(3), take(2)), (1, 1, 3, 0));
        assert_eq!((take(3), take(4), take(3), take(2)), (1, 0, 3, 0), "a pause");
        assert_eq!((take(3), take(2)), (0b010, 2));
        assert_eq!((take(3), take(4), take(3), take(2)), (1, 4, 2, 1));
        assert_eq!(o.len(), at.div_ceil(8) + 1, "the last octet's rest, and the end");
        assert_eq!(o.last(), Some(&0));
    }

    #[test]
    fn a_cards_lines_end_as_its_format_has_them() {
        for card in ["BEGIN:VCARD\nEND:VCARD", "BEGIN:VCARD\r\nEND:VCARD\r\n"] {
            assert_eq!(lines(card), b"BEGIN:VCARD\r\nEND:VCARD\r\n");
        }
    }

    #[test]
    fn a_logo_has_its_size_and_its_rows() {
        let digits = "80".repeat(LOGO.0 / 8 * LOGO.1);
        let own = logo(&digits, Some([0x00, 0xF1, 0x10]));
        assert_eq!(own[..9], [0x30, 0x00, 0xF1, 0x10, 0x0A, 0x00, 72, 14, 1]);
        assert_eq!((own.len(), own[9]), (9 + 126, 0x80));
        assert_eq!(logo(&digits, None)[..5], [0x30, 0x00, 72, 14, 1]);
    }

    #[test]
    fn a_picture_message_has_its_text_and_its_picture() {
        let digits = "01".repeat(PICTURE.0 / 8 * PICTURE.1);
        let bare = picture(&digits);
        assert_eq!(bare[..8], [0x30, 0x02, 0x01, 0x00, 0x00, 72, 28, 1]);
        assert_eq!((bare.len(), bare[8]), (4 + 256, 0x01));
        let with = picture(&(digits + " Hé"));
        assert_eq!(with[..6], [0x30, 0x00, 0x00, 0x02, b'H', 0xE9]);
        assert_eq!(with[6..], bare[1..]);
    }
}
