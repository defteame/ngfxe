// SPDX-License-Identifier: MPL-2.0

//! What of the phones' content a file is, from its bytes: [`ngfxe_media`]'s kind, narrowed to what an install knows.

use ngfxe_media::{Hint, Kind};

/// The content `bytes` are, `name` the file's name as the person gave it: [`Kind::Jar`] for any ZIP archive (the suite's
/// check decides), [`Kind::Amr`] for both of AMR's forms, and [`Kind::Unknown`] for a kind no install knows.
pub fn sniff(bytes: &[u8], name: &str) -> Kind {
    match ngfxe_media::sniff(bytes, Hint::name(name)).kind {
        Kind::Jar | Kind::Theme | Kind::Zip => Kind::Jar,
        Kind::Amr | Kind::AmrWb => Kind::Amr,
        k @ (Kind::Jpeg
        | Kind::Gif
        | Kind::Png
        | Kind::Bmp
        | Kind::Wbmp
        | Kind::Midi
        | Kind::NokiaTone
        | Kind::Jad
        | Kind::VCard
        | Kind::VCalendar) => k,
        Kind::Mp3
        | Kind::Aac
        | Kind::Wav
        | Kind::ThreeGp
        | Kind::Mp4
        | Kind::JavaData
        | Kind::Mms
        | Kind::Settings
        | Kind::Html
        | Kind::Wml
        | Kind::Smil
        | Kind::Xml
        | Kind::Text
        | Kind::Unknown => Kind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_no_install_knows_is_unknown() {
        assert_eq!(sniff(b"GIF89a\x01\0\x01\0", "photo.jpg"), Kind::Gif);
        assert_eq!(sniff(b"PK\x03\x04", "a.zip"), Kind::Jar);
        assert_eq!(sniff(b"#!AMR-WB\n", "a"), Kind::Amr);
        assert_eq!(sniff(b"hello", "a.txt"), Kind::Unknown);
        assert_eq!(sniff(b"\0\0\0\x18ftyp3gp5", "a.3gp"), Kind::Unknown);
        assert_eq!(sniff(b"", ""), Kind::Unknown);
    }
}
