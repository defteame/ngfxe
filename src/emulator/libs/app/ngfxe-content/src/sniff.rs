// SPDX-License-Identifier: MPL-2.0

//! What a file is, from its bytes: the name only breaks a tie the bytes cannot (a WBMP has no magic) — a `.jpg` that
//! holds a GIF is a GIF, a `.txt` that holds a vCard is a vCard.

use crate::manifest::{Attributes, Grammar};
use crate::media::{self, PictureFormat};
use crate::versit;

/// What a file's bytes say it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sniffed {
    /// A ZIP archive: a JAR when its manifest says so (the suite's check decides).
    Jar,
    /// A MIDlet suite's descriptor.
    Jad,
    /// A picture.
    Picture(PictureFormat),
    /// A standard MIDI file.
    Midi,
    /// A Nokia ringing tone (Smart Messaging binary).
    NokiaTone,
    /// AMR speech.
    Amr,
    /// A vCard.
    VCard,
    /// A vCalendar.
    VCalendar,
    /// Nothing known.
    Unknown,
}

impl Sniffed {
    /// What it is.
    pub const fn words(self) -> &'static str {
        match self {
            Sniffed::Jar => "a JAR (Java archive)",
            Sniffed::Jad => "a JAD (Java application descriptor)",
            Sniffed::Picture(PictureFormat::Jpeg) => "a JPEG picture",
            Sniffed::Picture(PictureFormat::Gif) => "a GIF picture",
            Sniffed::Picture(PictureFormat::Png) => "a PNG picture",
            Sniffed::Picture(PictureFormat::Bmp) => "a BMP picture",
            Sniffed::Picture(PictureFormat::Wbmp) => "a WBMP picture",
            Sniffed::Midi => "a MIDI tone",
            Sniffed::NokiaTone => "a Nokia ringing tone",
            Sniffed::Amr => "an AMR recording",
            Sniffed::VCard => "a business card (vCard)",
            Sniffed::VCalendar => "a calendar entry (vCalendar)",
            Sniffed::Unknown => "a file of a kind the phones do not take",
        }
    }
}

/// Whether `b` reads as a JAD: attributes, among them a `MIDlet-` one that only a descriptor or a manifest has.
fn looks_like_jad(b: &[u8]) -> bool {
    if b.len() > crate::manifest::MAX_TEXT || b.starts_with(b"Manifest-Version") {
        return false;
    }
    match Attributes::parse(b, Grammar::Jad) {
        Ok(a) => a.get("MIDlet-Jar-URL").is_some() || (a.get("MIDlet-Name").is_some() && a.get("MIDlet-1").is_some()),
        Err(_) => false,
    }
}

/// What `bytes` are; `name` is the file's name as the person gave it.
pub fn sniff(bytes: &[u8], name: &str) -> Sniffed {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        return Sniffed::Jar;
    }
    if let Some(f) = media::picture_format(bytes, name) {
        return Sniffed::Picture(f);
    }
    if media::is_midi(bytes) {
        return Sniffed::Midi;
    }
    if media::is_amr(bytes) {
        return Sniffed::Amr;
    }
    if media::is_nokia_tone(bytes) {
        return Sniffed::NokiaTone;
    }
    if versit::is_vcard(bytes) {
        return Sniffed::VCard;
    }
    if versit::is_vcalendar(bytes) {
        return Sniffed::VCalendar;
    }
    if looks_like_jad(bytes) {
        return Sniffed::Jad;
    }
    Sniffed::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bytes_decide_not_the_name() {
        assert_eq!(
            sniff(b"GIF89a\x01\0\x01\0", "photo.jpg"),
            Sniffed::Picture(PictureFormat::Gif)
        );
        assert_eq!(
            sniff(b"BEGIN:VCARD\r\nVERSION:2.1\r\nEND:VCARD\r\n", "notes.txt"),
            Sniffed::VCard
        );
        assert_eq!(sniff(b"MIDlet-Name: G\nMIDlet-Jar-URL: g.jar\n", "x"), Sniffed::Jad);
        assert_eq!(
            sniff(b"Manifest-Version: 1.0\nMIDlet-Name: G\nMIDlet-1: G, , a.B\n", "x.jad"),
            Sniffed::Unknown
        );
        assert_eq!(
            sniff(&[0, 0, 8, 1, 0xFF], "a.wbmp"),
            Sniffed::Picture(PictureFormat::Wbmp)
        );
        assert_eq!(sniff(&[0, 0, 8, 1, 0xFF], "a.bin"), Sniffed::Unknown);
        assert_eq!(sniff(b"PK\x03\x04", "a.zip"), Sniffed::Jar);
        assert_eq!(sniff(b"", ""), Sniffed::Unknown);
    }
}
