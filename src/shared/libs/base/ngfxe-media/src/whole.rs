// SPDX-License-Identifier: MPL-2.0

//! Whether a file reaches the end its format declares: a file a phone was still writing when its flash was taken, or
//! one whose writing was cut, stops before it. [`Whole::Yes`] is a sign, not a proof: a file pieced from two writings can
//! end in the new one.

use ngfxe_bytes::endian::{be_u16, be_u32, be_u64, le_u32};
use ngfxe_zip::Zip;

use crate::header;
use crate::kind::{DIRECTORY, Kind};

/// Whether a file is whole.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Whole {
    /// It reaches its format's end.
    Yes,
    /// It stops before it.
    No,
    /// Its format has no end to look for.
    Unknown,
}

impl From<bool> for Whole {
    fn from(whole: bool) -> Whole {
        if whole { Whole::Yes } else { Whole::No }
    }
}

/// Whether `b`, a file of `kind`, is whole.
#[must_use]
pub fn whole(b: &[u8], kind: Kind) -> Whole {
    match kind {
        Kind::Jpeg => jpeg(b).is_some().into(),
        Kind::Gif => gif(b).is_some().into(),
        Kind::Png => png(b).is_some().into(),
        // the header's own size of the file, where it gives one
        Kind::Bmp => match le_u32(b, 2) {
            Some(0) => Whole::Unknown,
            Some(n) => (u64::from(n) <= b.len() as u64).into(),
            None => Whole::No,
        },
        Kind::Wbmp => header::picture(b, "a.wbmp").is_ok().into(),
        // its width, its height, one bit a pixel, and its rows, each padded to a byte
        Kind::NokiaPicture => match *b {
            [_, w, h, 1, ref rows @ ..] => {
                (rows.len() >= usize::from(w.div_ceil(8)).saturating_mul(usize::from(h))).into()
            }
            _ => Whole::No,
        },
        Kind::Midi => header::midi(b).is_ok().into(),
        Kind::Amr => amr(b),
        Kind::Wav => match le_u32(b, 4) {
            Some(n) => (u64::from(n).saturating_add(8) <= b.len() as u64).into(),
            None => Whole::No,
        },
        Kind::ThreeGp | Kind::Mp4 => boxes(b).is_some_and(|movie| movie).into(),
        Kind::Jar | Kind::Theme | Kind::Zip => Zip::read(b, &DIRECTORY).is_ok().into(),
        Kind::VCard => ends(b, b"END:VCARD"),
        Kind::VCalendar => ends(b, b"END:VCALENDAR"),
        Kind::AmrWb
        | Kind::NokiaTone
        | Kind::Mp3
        | Kind::Aac
        | Kind::Jad
        | Kind::JavaData
        | Kind::Sis
        | Kind::Mms
        | Kind::Settings
        | Kind::Html
        | Kind::Wml
        | Kind::Smil
        | Kind::Xml
        | Kind::Text
        | Kind::Unknown => Whole::Unknown,
    }
}

/// Whether the last line that is not blank is `line`.
fn ends(b: &[u8], line: &[u8]) -> Whole {
    let b = b.trim_ascii_end();
    b.len()
        .checked_sub(line.len())
        .and_then(|at| b.get(at..))
        .is_some_and(|t| t.eq_ignore_ascii_case(line))
        .into()
}

/// A JPEG's end-of-image marker (ITU-T T.81 §B.1): the segments walked, each scan's data passed over, so the end of a
/// thumbnail inside a segment is never taken for the picture's.
fn jpeg(b: &[u8]) -> Option<()> {
    let mut at = 2usize;
    let mut scan = false;
    loop {
        // the next marker: at once after a segment, anywhere in a scan's data, whose own FF is followed by 00
        while !matches!(b.get(at..)?, [0xFF, 1..=0xFE, ..]) {
            if !scan && b.get(at) != Some(&0xFF) {
                return None;
            }
            at = at.checked_add(1)?;
        }
        let marker = *b.get(at.checked_add(1)?)?;
        at = at.checked_add(2)?;
        match marker {
            0xD9 => return Some(()),
            0x01 | 0xD0..=0xD8 => {}
            _ => {
                let len = usize::from(be_u16(b, at)?);
                if len < 2 {
                    return None;
                }
                at = at.checked_add(len)?;
                scan = marker == 0xDA;
            }
        }
    }
}

/// A GIF's trailer (GIF89a §27): the blocks walked to it.
fn gif(b: &[u8]) -> Option<()> {
    let table = |flags: u8| if flags & 0x80 == 0 { 0 } else { 6usize << (flags & 7) };
    let mut at = 13usize.checked_add(table(*b.get(10)?))?;
    loop {
        match *b.get(at)? {
            0x3B => return Some(()),
            // an image: its descriptor, its colour table, its code size
            0x2C => {
                let flags = *b.get(at.checked_add(9)?)?;
                at = at.checked_add(11)?.checked_add(table(flags))?;
            }
            // an extension and its label
            0x21 => at = at.checked_add(2)?,
            _ => return None,
        }
        // its sub-blocks, to the empty one
        loop {
            let n = usize::from(*b.get(at)?);
            at = at.checked_add(n)?.checked_add(1)?;
            if n == 0 {
                break;
            }
        }
    }
}

/// A PNG's `IEND` chunk, the chunks walked to it.
fn png(b: &[u8]) -> Option<()> {
    let mut at = 8usize;
    loop {
        let len = usize::try_from(be_u32(b, at)?).ok()?;
        let next = at.checked_add(12)?.checked_add(len)?;
        if next > b.len() {
            return None;
        }
        if b.get(at.checked_add(4)?..at.checked_add(8)?)? == b"IEND" {
            return Some(());
        }
        at = next;
    }
}

/// AMR speech (RFC 4867 §5.3): frames of their modes' sizes. One that stops inside a frame is cut; one that ends with a
/// frame may have had more.
fn amr(b: &[u8]) -> Whole {
    /// A frame's bytes after its header, by its type; 0 for the types with no data.
    const SIZES: [u8; 16] = [12, 13, 15, 17, 19, 20, 26, 31, 5, 0, 0, 0, 0, 0, 0, 0];
    let mut at = 6usize;
    while let Some(head) = b.get(at) {
        let size = SIZES.get(usize::from((head >> 3) & 15)).copied().unwrap_or(0);
        at = at.saturating_add(1).saturating_add(usize::from(size));
    }
    if at > b.len() { Whole::No } else { Whole::Unknown }
}

/// An ISO base media file's top boxes (ISO/IEC 14496-12 §4.2), each within the file to its end: whether a movie box is
/// among them. `None` when one runs past the end.
fn boxes(b: &[u8]) -> Option<bool> {
    let mut at = 0usize;
    let mut movie = false;
    while at < b.len() {
        let name = b.get(at.checked_add(4)?..at.checked_add(8)?)?;
        movie |= name == b"moov";
        let len = match be_u32(b, at)? {
            // to the end of the file
            0 => return Some(movie),
            1 => usize::try_from(be_u64(b, at.checked_add(8)?)?).ok()?,
            n => usize::try_from(n).ok()?,
        };
        if len < 8 {
            return None;
        }
        at = at.checked_add(len)?;
    }
    (at == b.len()).then_some(movie)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use alloc::vec::Vec;

    use super::{Whole, whole};
    use crate::kind::{Hint, Kind, sniff};

    /// Every proper start of `file` is not whole; the file is.
    fn every_cut_shows(file: &[u8], kind: Kind) {
        assert_eq!(sniff(file, Hint::default()).kind, kind);
        assert_eq!(whole(file, kind), Whole::Yes);
        for n in 0..file.len() {
            assert_eq!(whole(&file[..n], kind), Whole::No, "{kind:?} cut at {n}");
        }
    }

    #[test]
    fn a_file_cut_anywhere_is_not_whole() {
        // SOI, an APP1 whose thumbnail has an end of its own, SOF0, a scan with a stuffed FF and a restart, EOI
        let mut jpeg = alloc::vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 8, 0xFF, 0xD8, 1, 2, 0xFF, 0xD9];
        jpeg.extend_from_slice(&[0xFF, 0xC0, 0, 5, 8, 0, 1, 0xFF, 0xDA, 0, 4, 1, 1]);
        jpeg.extend_from_slice(&[9, 0xFF, 0, 8, 0xFF, 0xD0, 7, 0xFF, 0xFF, 0xD9]);
        every_cut_shows(&jpeg, Kind::Jpeg);

        let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0".to_vec();
        gif.extend_from_slice(&[0; 6]);
        gif.extend_from_slice(&[0x21, 0xF9, 4, 0, 0, 0, 0, 0]);
        gif.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x3B, 0, 0x3B]);
        every_cut_shows(&gif, Kind::Gif);

        let mut png = alloc::vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 2];
        png.extend_from_slice(b"IHDR\0\0crc4\0\0\0\0IENDcrc4");
        every_cut_shows(&png, Kind::Png);

        every_cut_shows(b"\0\0\0\x0Cftyp3gp5\0\0\0\x0Amoov\0\0", Kind::ThreeGp);
        every_cut_shows(b"BEGIN:VCARD\r\nN:A\r\nEND:VCARD", Kind::VCard);

        let mut w = ngfxe_zip::Writer::new(false);
        w.add("a.txt", b"hello", ngfxe_zip::DosTime::EARLIEST).unwrap();
        every_cut_shows(&w.finish().unwrap(), Kind::Zip);
    }

    #[test]
    fn a_sound_stops_on_a_frame_or_in_one() {
        let mut amr = b"#!AMR\n".to_vec();
        amr.extend([0x3C].iter().chain(&[0u8; 31]));
        assert_eq!(whole(&amr, Kind::Amr), Whole::Unknown, "it may have had more frames");
        amr.push(0x3C);
        assert_eq!(whole(&amr, Kind::Amr), Whole::No);
        let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk\0\0\0\x04".to_vec();
        midi.extend_from_slice(&[0, 0xFF, 0x2F, 0]);
        assert_eq!(whole(&midi, Kind::Midi), Whole::Yes);
        assert_eq!(whole(&midi[..20], Kind::Midi), Whole::No);
    }

    #[test]
    fn a_nokia_picture_is_whole_with_its_last_row() {
        // nine pixels are two bytes a row
        let picture = [0, 9, 2, 1, 0xFF, 0x80, 0xFF, 0x80];
        for n in 0..=picture.len() {
            assert_eq!(
                whole(&picture[..n], Kind::NokiaPicture),
                (n == picture.len()).into(),
                "{n}"
            );
        }
    }

    #[test]
    fn a_file_with_no_end_is_not_judged() {
        let text: Vec<u8> = b"hello".to_vec();
        assert_eq!(whole(&text, Kind::Text), Whole::Unknown);
        assert_eq!(whole(b"\0\0\0\x18ftypisom", Kind::Mp4), Whole::No);
        assert_eq!(
            whole(b"\0\0\0\0moov", Kind::Mp4),
            Whole::Yes,
            "a last box to the file's end"
        );
        assert_eq!(whole(b"\xFF\xFF\xFF\xFFmoov", Kind::Mp4), Whole::No);
    }
}
