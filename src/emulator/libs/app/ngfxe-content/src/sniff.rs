// SPDX-License-Identifier: MPL-2.0

//! What of the phones' content a file is, from its bytes: [`ngfxe_media`]'s kind, narrowed to what an install knows.

use ngfxe_media::{Hint, Kind};

use crate::audio;

/// The content `bytes` are, `name` the file's name as the person gave it: [`Kind::Jar`] for any ZIP archive but a theme
/// (the suite's check decides), [`Kind::Amr`] for both of AMR's forms, the music and video kinds by their frames and
/// boxes whatever the name, and [`Kind::Unknown`] for anything else, which goes only into a folder a person chose.
pub fn sniff(bytes: &[u8], name: &str) -> Kind {
    match ngfxe_media::sniff(bytes, Hint::name(name)).kind {
        Kind::Jar | Kind::Zip => Kind::Jar,
        Kind::Amr | Kind::AmrWb => Kind::Amr,
        k @ (Kind::Jpeg
        | Kind::Gif
        | Kind::Png
        | Kind::Bmp
        | Kind::Wbmp
        | Kind::Midi
        | Kind::NokiaTone
        | Kind::Jad
        | Kind::Sis
        | Kind::VCard
        | Kind::VCalendar
        | Kind::Aac
        | Kind::Wav
        | Kind::ThreeGp
        | Kind::Mp4
        | Kind::Theme) => k,
        // an MP3 with a tag before its frames, or one whose name says so
        Kind::Mp3 => Kind::Mp3,
        Kind::NokiaPicture
        | Kind::JavaData
        | Kind::Mms
        | Kind::Settings
        | Kind::Html
        | Kind::Wml
        | Kind::Smil
        | Kind::Xml
        | Kind::Text
        | Kind::Unknown => {
            // MPEG audio without a tag starts with a frame's sync alone, whatever the name
            if audio::mp3(bytes).is_some() {
                Kind::Mp3
            } else if audio::adts(bytes) {
                Kind::Aac
            } else {
                Kind::Unknown
            }
        }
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
        // a Symbian app by its UIDs, whatever its name
        let app = b"\x01\0\0\0\x12\x3A\0\x10\x19\x04\0\x10";
        assert_eq!(sniff(app, "a.jar"), Kind::Sis);
        assert_eq!(sniff(b"hello", "a.sis"), Kind::Unknown);
        assert_eq!(sniff(b"", ""), Kind::Unknown);
    }

    #[test]
    fn music_and_video_are_told_by_their_bytes() {
        assert_eq!(sniff(b"\0\0\0\x18ftyp3gp5\0\0\0\0", "a.3gp"), Kind::ThreeGp);
        assert_eq!(sniff(b"\0\0\0\x18ftypisom\0\0\0\0", "a"), Kind::Mp4);
        assert_eq!(sniff(b"\0\0\0\x1cftypM4A \0\0\x02\0", "a"), Kind::Aac);
        assert_eq!(sniff(b"RIFF\0\0\0\0WAVEfmt ", "a"), Kind::Wav);
        assert_eq!(sniff(b"ID3\x04\0\0\0\0\0\0", "a"), Kind::Mp3);
        // a tagless MP3's two frames, named as anything
        let mut mp3 = alloc::vec![0u8; 364];
        mp3[..4].copy_from_slice(&[0xFF, 0xF3, 0x70, 0xC4]);
        mp3[182..186].copy_from_slice(&[0xFF, 0xF3, 0x70, 0xC4]);
        assert_eq!(sniff(&mp3, "song"), Kind::Mp3);
    }
}
