// SPDX-License-Identifier: MPL-2.0

//! Cell broadcast: a page of a message (23.041 s9.4.1), the four blocks it goes in (44.012 s3.3) and when they go on
//! the CBCH (45.002 s6.5.4).

use ngfxe_emu_core::broadcast::LANGUAGES;
use ngfxe_emu_core::sms::{Alphabet, sent, septets};

use crate::PAD;
use crate::ie::put_septet;

/// The octets of a block of the CBCH, its type first.
pub const BLOCK_BYTES: usize = 23;
/// The octets of a page.
pub const PAGE_BYTES: usize = 88;
/// The octets of a page's text, after its header of six.
const TEXT_BYTES: usize = PAGE_BYTES - HEAD;
const HEAD: usize = 6;
/// The octets of a page in a block, after the block type.
const PART: usize = PAGE_BYTES / BLOCKS as usize;
/// The blocks a page goes in.
pub const BLOCKS: u8 = 4;
/// The SDCCH/8 subchannel the CBCH takes (45.002 s6.4: SDCCH/8(2)).
pub const SUBCHANNEL: u8 = 2;

/// The data coding of a text whose language is not said, in the default alphabet and in UCS-2 (23.038 s5).
const DCS_GSM7: u8 = 0x0F;
const DCS_UCS2: u8 = 0x48;
/// The data coding of a text with its language before it: two letters and a carriage return in the default alphabet;
/// two letters in as many octets before UCS-2.
const DCS_GSM7_NAMED: u8 = 0x10;
const DCS_UCS2_NAMED: u8 = 0x11;
/// What fills a page past its text: a carriage return, in either alphabet (23.038 s6.1.2.2.1).
const FILL: u8 = 0x0D;

/// Which block of the CBCH goes in frame `fn_`'s multiframe (45.002 s6.5.4, TB): 0 to 3 a page's four, 4 to 7 the
/// extended CBCH's.
#[must_use]
pub const fn turn(fn_: u32) -> u8 {
    ((fn_ / 51) % 8) as u8
}

/// A text of a cell broadcast, or one page of it: its language (two letters, or none said), its alphabet and itself.
#[derive(Copy, Clone, Debug)]
pub struct Text<'a> {
    /// The language, two small letters (ISO 639); empty where none is said.
    pub language: &'a str,
    /// The alphabet of the whole text.
    pub alphabet: Alphabet,
    /// The characters.
    pub text: &'a str,
}

/// Page `n` of `of` (from 1) of the message `serial` on `topic`. What of `t` the page has no room for is left out: the
/// caller cuts the text (`ngfxe_net_vocab::broadcast::pages`).
#[must_use]
pub fn page(serial: u16, topic: u16, (n, of): (u8, u8), t: &Text<'_>) -> [u8; PAGE_BYTES] {
    let mut o = [0u8; PAGE_BYTES];
    o[..2].copy_from_slice(&serial.to_be_bytes());
    o[2..4].copy_from_slice(&topic.to_be_bytes());
    o[5] = (n << 4) | (of & 0x0F);
    let known = LANGUAGES.iter().position(|&l| l == t.language);
    let named = !t.language.is_empty();
    let letters = t.language.bytes();
    let (head, out) = o.split_at_mut(HEAD);
    head[4] = match (t.alphabet, known) {
        (Alphabet::Gsm7, Some(k)) => k as u8,
        (Alphabet::Gsm7, None) if named => DCS_GSM7_NAMED,
        (Alphabet::Gsm7, None) => DCS_GSM7,
        (Alphabet::Ucs2, _) if named => DCS_UCS2_NAMED,
        (Alphabet::Ucs2, _) => DCS_UCS2,
    };
    match t.alphabet {
        Alphabet::Gsm7 => {
            // a small letter is its own septet
            let before = (head[4] == DCS_GSM7_NAMED).then(|| letters.chain([FILL]));
            let codes = t.text.chars().flat_map(|c| {
                let (escape, s) = septets(sent(c)).unwrap_or((None, 0x3F));
                escape.into_iter().chain([s])
            });
            let room = TEXT_BYTES * 8 / 7;
            let all = before.into_iter().flatten().chain(codes);
            for (at, s) in all.chain(core::iter::repeat(FILL)).take(room).enumerate() {
                put_septet(out, at, s);
            }
        }
        Alphabet::Ucs2 => {
            let at = if named { 2 } else { 0 };
            for (k, s) in letters.enumerate() {
                put_septet(out, k, s);
            }
            let units = t.text.chars().flat_map(|c| {
                let mut u = [0u16; 2];
                let n = sent(c).encode_utf16(&mut u).len();
                u.into_iter().take(n)
            });
            for (o, u) in out[at..]
                .chunks_exact_mut(2)
                .zip(units.chain(core::iter::repeat(u16::from(FILL))))
            {
                o.copy_from_slice(&u.to_be_bytes());
            }
        }
    }
    o
}

/// Block `n` (0 to 3) of `page`: the block type (44.012 s3.3.1: the link protocol 01, the last block's bit, the block's
/// number) and 22 octets of the page.
pub fn block(page: &[u8; PAGE_BYTES], n: u8, out: &mut [u8; BLOCK_BYTES]) {
    let last = if n + 1 == BLOCKS { 0x10 } else { 0 };
    out[0] = 0x20 | last | (n & 0x0F);
    let at = usize::from(n) * PART;
    out[1..].copy_from_slice(&page[at..at + PART]);
}

/// The null message: a block that holds none (44.012 s3.4).
pub fn null(out: &mut [u8; BLOCK_BYTES]) {
    out.fill(PAD);
    out[0] = 0x2F;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text<'a>(language: &'a str, text: &'a str) -> Text<'a> {
        Text {
            language,
            alphabet: Alphabet::of(text),
            text,
        }
    }

    #[test]
    fn a_page_is_the_standards() {
        let read = |p: &[u8; PAGE_BYTES]| {
            let mut text = [0u8; 200];
            crate::ie::gsm7_unpack(&p[HEAD..], 0, 93, &mut text);
            text
        };
        let p = page(0x4010, 50, (1, 1), &text("", "Area 1"));
        assert_eq!(p[..6], [0x40, 0x10, 0x00, 0x32, 0x0F, 0x11]);
        let t = read(&p);
        assert_eq!(&t[..7], b"Area 1\r");
        assert!(t[6..93].iter().all(|&c| c == b'\r'), "carriage returns after it");
        let p = page(0, 999, (2, 15), &text("", "Їж"));
        assert_eq!(p[2..6], [0x03, 0xE7, 0x48, 0x2F]);
        assert_eq!(p[6..12], [0x04, 0x07, 0x04, 0x36, 0x00, 0x0D]);
    }

    /// A language by the coding's number, before a text of the default alphabet, before one of UCS-2.
    #[test]
    fn a_page_says_its_language() {
        assert_eq!(page(0, 1, (1, 1), &text("de", "Tag"))[4], 0x00);
        assert_eq!(page(0, 1, (1, 1), &text("en", "Day"))[4], 0x01);
        assert_eq!(page(0, 1, (1, 1), &text("pl", "Day"))[4], 0x0E);
        let p = page(0, 1, (1, 1), &text("cs", "Den"));
        assert_eq!(p[4], 0x10);
        let mut t = [0u8; 200];
        crate::ie::gsm7_unpack(&p[HEAD..], 0, 93, &mut t);
        assert_eq!(&t[..7], b"cs\rDen\r");
        let p = page(0, 1, (1, 1), &text("uk", "Їж"));
        assert_eq!(p[4], 0x11);
        // "uk" in fourteen bits, then the text
        assert_eq!(p[6..14], [0xF5, 0x35, 0x04, 0x07, 0x04, 0x36, 0x00, 0x0D]);
    }

    #[test]
    fn a_page_goes_in_four_blocks() {
        let mut p = [0u8; PAGE_BYTES];
        for (i, b) in p.iter_mut().enumerate() {
            *b = i as u8;
        }
        let mut out = [0u8; BLOCK_BYTES];
        for (n, ty) in [(0u8, 0x20u8), (1, 0x21), (2, 0x22), (3, 0x33)] {
            block(&p, n, &mut out);
            assert_eq!(out[0], ty);
            assert_eq!((out[1], out[22]), (n * 22, n * 22 + 21));
        }
        null(&mut out);
        assert_eq!(out[0], 0x2F);
        assert!(out[1..].iter().all(|&b| b == 0x2B));
    }

    #[test]
    fn a_page_takes_every_eighth_multiframe() {
        assert_eq!(turn(51 * 8 + 8), 0);
        assert_eq!(turn(51 * 11 + 8), 3);
        assert_eq!(turn(51 * 15 + 8), 7);
    }
}
