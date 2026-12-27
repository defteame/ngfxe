// SPDX-License-Identifier: MPL-2.0

//! What a file is, from its bytes. A `.jpg` that holds a GIF is a GIF, a `.txt` that holds a vCard is a vCard, and a
//! tone a phone's store types as MIDI is AMR when its bytes say so: the stores' type ids are not the content \[C:fw:
//! over the phones' content packs, type `0x00040002` holds MIDI files and 896 AMR ones, `0x00020005` GIFs, JPEGs and
//! XHTML\].
//!
//! A [`Hint`] speaks only where the bytes cannot: for an empty file, and for a kind with no mark of its own (a WBMP has
//! none), and then [`Sniffed::by`] says so.

use alloc::string::String;

use ngfxe_bytes::endian::{le_u16, le_u32};
use ngfxe_zip::{Form, Limits as ZipLimits, Names, Rules, Zip};

use crate::header::{self, PictureFormat};
use crate::manifest::{Attributes, Grammar, MAX_TEXT};

/// What a file is. Its name in the protocols is [`Kind::name`]; its extension on a person's computer
/// [`Kind::extension`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Kind {
    /// A JPEG picture.
    Jpeg,
    /// A GIF picture, still or animated.
    Gif,
    /// A PNG picture.
    Png,
    /// A Windows bitmap.
    Bmp,
    /// A wireless bitmap, type 0.
    Wbmp,
    /// A picture of a picture message (Smart Messaging's bitmap).
    NokiaPicture,
    /// A standard MIDI file.
    Midi,
    /// A Nokia ringing tone (Smart Messaging binary).
    NokiaTone,
    /// AMR narrowband speech.
    Amr,
    /// AMR wideband speech.
    AmrWb,
    /// MPEG audio, layer III.
    Mp3,
    /// AAC audio in ADTS frames.
    Aac,
    /// A RIFF WAVE sound.
    Wav,
    /// A 3GP video.
    #[cfg_attr(feature = "serde", serde(rename = "3gp"))]
    ThreeGp,
    /// An MPEG-4 file of another brand.
    Mp4,
    /// A Java archive.
    Jar,
    /// A Java app's descriptor.
    Jad,
    /// A Java app's saved data (a MIDP record store).
    JavaData,
    /// A Symbian app, packed for its phone's installer.
    Sis,
    /// A Nokia theme.
    Theme,
    /// A ZIP archive that is neither.
    Zip,
    /// A multimedia message as the network sends it (an MMS PDU).
    Mms,
    /// Settings sent by an operator (OMA client provisioning, WBXML).
    Settings,
    /// A business card.
    #[cfg_attr(feature = "serde", serde(rename = "vcard"))]
    VCard,
    /// A calendar entry.
    #[cfg_attr(feature = "serde", serde(rename = "vcalendar"))]
    VCalendar,
    /// An HTML or XHTML page.
    Html,
    /// A WML page.
    Wml,
    /// A multimedia message's layout.
    Smil,
    /// Another XML document.
    Xml,
    /// Plain text.
    Text,
    /// Nothing known.
    Unknown,
}

/// What a kind is for: what a list or a preview groups it by.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Class {
    /// A picture.
    Picture,
    /// A tone, music or a recording.
    Sound,
    /// A video.
    Video,
    /// A Java app, its descriptor or its data, or a Symbian app.
    App,
    /// A theme.
    Theme,
    /// A message.
    Message,
    /// A business card or a calendar entry.
    Card,
    /// Text to read: a page, a document, plain text.
    Text,
    /// Anything else.
    Other,
}

impl Kind {
    /// Every kind, in the order declared.
    pub const ALL: [Kind; 31] = [
        Kind::Jpeg,
        Kind::Gif,
        Kind::Png,
        Kind::Bmp,
        Kind::Wbmp,
        Kind::NokiaPicture,
        Kind::Midi,
        Kind::NokiaTone,
        Kind::Amr,
        Kind::AmrWb,
        Kind::Mp3,
        Kind::Aac,
        Kind::Wav,
        Kind::ThreeGp,
        Kind::Mp4,
        Kind::Jar,
        Kind::Jad,
        Kind::JavaData,
        Kind::Sis,
        Kind::Theme,
        Kind::Zip,
        Kind::Mms,
        Kind::Settings,
        Kind::VCard,
        Kind::VCalendar,
        Kind::Html,
        Kind::Wml,
        Kind::Smil,
        Kind::Xml,
        Kind::Text,
        Kind::Unknown,
    ];

    /// Its name in the protocols and the command lines (`jpeg`, `3gp`, `java-data`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Kind::Jpeg => "jpeg",
            Kind::Gif => "gif",
            Kind::Png => "png",
            Kind::Bmp => "bmp",
            Kind::Wbmp => "wbmp",
            Kind::NokiaPicture => "nokia-picture",
            Kind::Midi => "midi",
            Kind::NokiaTone => "nokia-tone",
            Kind::Amr => "amr",
            Kind::AmrWb => "amr-wb",
            Kind::Mp3 => "mp3",
            Kind::Aac => "aac",
            Kind::Wav => "wav",
            Kind::ThreeGp => "3gp",
            Kind::Mp4 => "mp4",
            Kind::Jar => "jar",
            Kind::Jad => "jad",
            Kind::JavaData => "java-data",
            Kind::Sis => "sis",
            Kind::Theme => "theme",
            Kind::Zip => "zip",
            Kind::Mms => "mms",
            Kind::Settings => "settings",
            Kind::VCard => "vcard",
            Kind::VCalendar => "vcalendar",
            Kind::Html => "html",
            Kind::Wml => "wml",
            Kind::Smil => "smil",
            Kind::Xml => "xml",
            Kind::Text => "text",
            Kind::Unknown => "unknown",
        }
    }

    /// What it is, in words (`JPEG picture`).
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Kind::Jpeg => "JPEG picture",
            Kind::Gif => "GIF picture",
            Kind::Png => "PNG picture",
            Kind::Bmp => "BMP picture",
            Kind::Wbmp => "WBMP picture",
            Kind::NokiaPicture => "Nokia picture",
            Kind::Midi => "MIDI tone",
            Kind::NokiaTone => "Nokia ringing tone",
            Kind::Amr => "AMR recording",
            Kind::AmrWb => "AMR-WB recording",
            Kind::Mp3 => "MP3 sound",
            Kind::Aac => "AAC sound",
            Kind::Wav => "WAV sound",
            Kind::ThreeGp => "3GP video",
            Kind::Mp4 => "MP4 video",
            Kind::Jar => "Java app",
            Kind::Jad => "Java app's descriptor",
            Kind::JavaData => "Java app's saved data",
            Kind::Sis => "Symbian app",
            Kind::Theme => "theme",
            Kind::Zip => "ZIP archive",
            Kind::Mms => "multimedia message",
            Kind::Settings => "operator settings",
            Kind::VCard => "business card",
            Kind::VCalendar => "calendar entry",
            Kind::Html => "web page",
            Kind::Wml => "WAP page",
            Kind::Smil => "message layout",
            Kind::Xml => "XML document",
            Kind::Text => "text",
            Kind::Unknown => "file of an unknown kind",
        }
    }

    /// What it is grouped by.
    #[must_use]
    pub const fn class(self) -> Class {
        match self {
            Kind::Jpeg | Kind::Gif | Kind::Png | Kind::Bmp | Kind::Wbmp | Kind::NokiaPicture => Class::Picture,
            Kind::Midi | Kind::NokiaTone | Kind::Amr | Kind::AmrWb | Kind::Mp3 | Kind::Aac | Kind::Wav => Class::Sound,
            Kind::ThreeGp | Kind::Mp4 => Class::Video,
            Kind::Jar | Kind::Jad | Kind::JavaData | Kind::Sis => Class::App,
            Kind::Theme => Class::Theme,
            Kind::Mms => Class::Message,
            Kind::VCard | Kind::VCalendar => Class::Card,
            Kind::Html | Kind::Wml | Kind::Smil | Kind::Xml | Kind::Text => Class::Text,
            Kind::Zip | Kind::Settings | Kind::Unknown => Class::Other,
        }
    }

    /// The extensions it goes by on a person's computer, the one a saved file gets first; none for
    /// [`Kind::Unknown`].
    #[must_use]
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Jpeg => &["jpg", "jpeg", "jpe"],
            Kind::Gif => &["gif"],
            Kind::Png => &["png"],
            Kind::Bmp => &["bmp", "dib"],
            Kind::Wbmp => &["wbmp", "wbm"],
            Kind::NokiaPicture => &["ota", "otb"],
            Kind::Midi => &["mid", "midi", "smf"],
            Kind::NokiaTone => &["ott", "rng"],
            Kind::Amr => &["amr"],
            Kind::AmrWb => &["awb"],
            Kind::Mp3 => &["mp3"],
            Kind::Aac => &["aac", "m4a"],
            Kind::Wav => &["wav"],
            Kind::ThreeGp => &["3gp", "3gpp"],
            Kind::Mp4 => &["mp4", "m4v"],
            Kind::Jar => &["jar"],
            Kind::Jad => &["jad"],
            Kind::JavaData => &["rms"],
            Kind::Sis => &["sis", "sisx"],
            Kind::Theme => &["nth"],
            Kind::Zip => &["zip"],
            Kind::Mms => &["mms"],
            Kind::Settings => &["wbxml", "prov"],
            Kind::VCard => &["vcf"],
            Kind::VCalendar => &["vcs", "ics"],
            Kind::Html => &["html", "htm", "xhtml"],
            Kind::Wml => &["wml"],
            Kind::Smil => &["smil", "smi"],
            Kind::Xml => &["xml"],
            Kind::Text => &["txt"],
            Kind::Unknown => &[],
        }
    }

    /// The extension a saved file of the kind gets; `None` for [`Kind::Unknown`].
    #[must_use]
    pub const fn extension(self) -> Option<&'static str> {
        match self.extensions() {
            [first, ..] => Some(first),
            [] => None,
        }
    }

    /// Its media type, for a page that shows or saves it. A page, a document and a text are all `text/plain`, so
    /// nothing a phone holds is ever rendered.
    #[must_use]
    pub const fn mime(self) -> &'static str {
        match self {
            Kind::Jpeg => "image/jpeg",
            Kind::Gif => "image/gif",
            Kind::Png => "image/png",
            Kind::Bmp => "image/bmp",
            Kind::Wbmp => "image/vnd.wap.wbmp",
            Kind::Midi => "audio/midi",
            Kind::NokiaTone => "application/vnd.nokia.ringing-tone",
            Kind::Amr => "audio/amr",
            Kind::AmrWb => "audio/amr-wb",
            Kind::Mp3 => "audio/mpeg",
            Kind::Aac => "audio/aac",
            Kind::Wav => "audio/wav",
            Kind::ThreeGp => "video/3gpp",
            Kind::Mp4 => "video/mp4",
            Kind::Jar => "application/java-archive",
            Kind::Jad => "text/vnd.sun.j2me.app-descriptor",
            Kind::Sis => "application/vnd.symbian.install",
            Kind::Theme => "application/vnd.nok-s40theme",
            Kind::Zip => "application/zip",
            Kind::Mms => "application/vnd.wap.mms-message",
            Kind::Settings => "application/vnd.wap.connectivity-wbxml",
            Kind::VCard => "text/vcard",
            Kind::VCalendar => "text/calendar",
            Kind::Html | Kind::Wml | Kind::Smil | Kind::Xml | Kind::Text => "text/plain",
            Kind::NokiaPicture | Kind::JavaData | Kind::Unknown => "application/octet-stream",
        }
    }

    /// The kind a phone's store gives a file of type `typ` (the FileManager's object types), where measured: a hint,
    /// never the content.
    #[must_use]
    pub const fn of_store_type(typ: u32) -> Option<Kind> {
        // [C:fw]: the kind most files of each type hold, over the phones' content packs
        Some(match typ {
            0x0001_0005 => Kind::Jad,
            0x0002_0001 => Kind::Jpeg,
            0x0002_0005 => Kind::Gif,
            0x0002_0006 => Kind::Png,
            0x0002_0007 => Kind::Bmp,
            0x0004_0002 => Kind::Midi,
            0x0004_0007 => Kind::Mp3,
            0x0010_0001 => Kind::Jar,
            _ => return None,
        })
    }

    /// The kind of a name's extension (any case).
    #[must_use]
    pub fn of_extension(ext: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|k| k.extensions().iter().any(|e| e.eq_ignore_ascii_case(ext)))
    }
}

/// What a kind was decided by.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum By {
    /// The file's own bytes.
    Magic,
    /// The type id its store gives it.
    StoreType,
    /// Its name's extension.
    Extension,
}

/// What is known of a file besides its bytes.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Hint<'a> {
    /// Its name.
    pub name: &'a str,
    /// The type id its store gives it.
    pub store_type: Option<u32>,
}

impl<'a> Hint<'a> {
    /// A name alone.
    #[must_use]
    pub const fn name(name: &'a str) -> Hint<'a> {
        Hint { name, store_type: None }
    }
}

/// What [`sniff`] found.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Sniffed {
    /// The kind.
    pub kind: Kind,
    /// What decided it.
    pub by: By,
    /// Whether it is certain: a mark of the format's own, not a reading of text or a hint.
    pub certain: bool,
}

impl Sniffed {
    const fn new(kind: Kind, by: By, certain: bool) -> Sniffed {
        Sniffed { kind, by, certain }
    }
}

/// `name`'s extension, as written: what follows its last dot, when something stands before the dot.
#[must_use]
pub fn extension_of(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
}

/// What `bytes` are, and by what it is known.
#[must_use]
pub fn sniff(bytes: &[u8], hint: Hint<'_>) -> Sniffed {
    if let Some(kind) = marked(bytes) {
        return Sniffed::new(kind, By::Magic, true);
    }
    let stored = hint
        .store_type
        .and_then(Kind::of_store_type)
        .map(|k| Sniffed::new(k, By::StoreType, false));
    let named = extension_of(hint.name)
        .and_then(Kind::of_extension)
        .map(|k| Sniffed::new(k, By::Extension, false));
    let unknown = Sniffed::new(Kind::Unknown, By::Magic, false);
    if bytes.is_empty() {
        return stored.or(named).unwrap_or(unknown);
    }
    // two pictures have no mark: a WBMP's type and fixed header are two zeros; a Nokia picture has a zero, its width, its
    // height and one bit a pixel
    if let Some(n) = named
        && match n.kind {
            Kind::Wbmp => bytes.starts_with(&[0, 0]),
            Kind::NokiaPicture => matches!(bytes, [0, 1..=u8::MAX, 1..=u8::MAX, 1, ..]),
            _ => false,
        }
    {
        return n;
    }
    if let Some(kind) = text(bytes) {
        return Sniffed::new(kind, By::Magic, false);
    }
    // MPEG audio without a tag starts with a frame's sync alone
    let frame = matches!(bytes, [0xFF, 0xE0..=0xFF, ..]);
    [stored, named]
        .into_iter()
        .flatten()
        .find(|s| frame && matches!(s.kind, Kind::Mp3 | Kind::Aac))
        .unwrap_or(unknown)
}

/// The kinds with a mark of their own at the start.
fn marked(b: &[u8]) -> Option<Kind> {
    if b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06") {
        return Some(archive(b));
    }
    if let Some(f) = header::picture_format(b, "") {
        return Some(match f {
            PictureFormat::Jpeg => Kind::Jpeg,
            PictureFormat::Gif => Kind::Gif,
            PictureFormat::Png => Kind::Png,
            PictureFormat::Bmp => Kind::Bmp,
            PictureFormat::Wbmp => Kind::Wbmp,
        });
    }
    if header::is_midi(b) {
        return Some(Kind::Midi);
    }
    if header::is_amr(b) {
        return Some(if b.starts_with(b"#!AMR-WB\n") {
            Kind::AmrWb
        } else {
            Kind::Amr
        });
    }
    if header::is_nokia_tone(b) {
        return Some(Kind::NokiaTone);
    }
    if b.starts_with(b"ID3") {
        return Some(Kind::Mp3);
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE") {
        return Some(Kind::Wav);
    }
    // ISO base media (ISO/IEC 14496-12 §4.3): a first box `ftyp`, its brand after it; the audio brands (`M4A `, a book's
    // `M4B `, a protected `M4P `) hold AAC sound and no picture
    if b.get(4..8) == Some(b"ftyp") {
        return Some(match b.get(8..11) {
            Some(b"3gp") => Kind::ThreeGp,
            Some(b"M4A" | b"M4B" | b"M4P") => Kind::Aac,
            _ => Kind::Mp4,
        });
    }
    if b.starts_with(b"midp-rms") {
        return Some(Kind::JavaData);
    }
    if is_sis(b) {
        return Some(Kind::Sis);
    }
    // OMA client provisioning: WBXML 1.1 to 1.3, the public id 0x0B ("-//WAPFORUM//DTD PROV 1.0//EN"), UTF-8
    if matches!(b, [1..=3, 0x0B, 0x6A, ..]) {
        return Some(Kind::Settings);
    }
    // an MMS PDU (OMA MMS encapsulation §7): its first header the message type, its next another header's name
    if matches!(b, [0x8C, 0x80..=0x97, 0x80..=0xFF, ..]) {
        return Some(Kind::Mms);
    }
    versit(b)
}

/// Whether `b` starts as a Symbian installation file: up to Symbian OS 8 the app's own UID, the UID of the system it is
/// for (`0x1000006D`, or `0x10003A12` from version 6 on) and the installer's; from version 9 on the format's UID first.
fn is_sis(b: &[u8]) -> bool {
    let uid = |at| le_u32(b, at);
    matches!((uid(4), uid(8)), (Some(0x1000_006D | 0x1000_3A12), Some(0x1000_0419))) || uid(0) == Some(0x1020_1A7A)
}

/// The most files of an archive read to tell what it is.
const ARCHIVE_ENTRIES: usize = 4096;

/// The reader's rules for an archive whose directory alone is read: any name, any size, at most [`ARCHIVE_ENTRIES`].
pub(crate) const DIRECTORY: Rules = Rules {
    limits: ZipLimits {
        entries: ARCHIVE_ENTRIES,
        entry: u32::MAX,
        total: u64::MAX,
        ratio: u32::MAX,
    },
    names: Names::Lossy(|n| Some(String::from(n))),
    form: Form::Loose,
};

/// A ZIP archive's kind by its files' names, or by its first file's where its directory is missing (an archive cut
/// short, or the start of one).
fn archive(b: &[u8]) -> Kind {
    let of = |name: &str| {
        if name.eq_ignore_ascii_case("META-INF/MANIFEST.MF") || name.eq_ignore_ascii_case("META-INF/") {
            Some(Kind::Jar)
        } else if name.eq_ignore_ascii_case("theme_descriptor.xml") {
            Some(Kind::Theme)
        } else {
            None
        }
    };
    let found = match Zip::read(b, &DIRECTORY) {
        Ok(z) => z.entries().iter().find_map(|e| of(&e.name)),
        Err(_) => le_u16(b, 26)
            .and_then(|n| b.get(30..usize::from(n).checked_add(30)?))
            .and_then(|n| core::str::from_utf8(n).ok())
            .and_then(of),
    };
    found.unwrap_or(Kind::Zip)
}

/// A vCard or a vCalendar: its `BEGIN` line first, any case, blank lines and a byte-order mark before it aside.
fn versit(b: &[u8]) -> Option<Kind> {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b).trim_ascii_start();
    let begins = |word: &[u8]| b.get(..word.len()).is_some_and(|h| h.eq_ignore_ascii_case(word));
    if begins(b"BEGIN:VCARD") {
        Some(Kind::VCard)
    } else if begins(b"BEGIN:VCALENDAR") {
        Some(Kind::VCalendar)
    } else {
        None
    }
}

/// How much of a file is read to say it is text.
const TEXT_HEAD: usize = 4096;

/// The text kinds: a JAD by its attributes, a page or a document by its first tag, else text whose characters are all
/// ones a person reads (UTF-8, or UTF-16 with or without its byte-order mark).
fn text(b: &[u8]) -> Option<Kind> {
    if looks_like_jad(b) {
        return Some(Kind::Jad);
    }
    let head = b.get(..TEXT_HEAD).unwrap_or(b);
    let readable = |c: char| !c.is_control() || matches!(c, '\t' | '\n' | '\r' | '\u{C}');
    let utf8 = match core::str::from_utf8(head) {
        Ok(s) => Some(s),
        // a character the cut went through
        Err(e) if e.error_len().is_none() && head.len() < b.len() => {
            head.get(..e.valid_up_to()).and_then(|h| core::str::from_utf8(h).ok())
        }
        Err(_) => None,
    };
    if let Some(s) = utf8.filter(|s| s.chars().all(readable)) {
        return Some(markup(s));
    }
    utf16(head).filter(|s| s.chars().all(readable)).map(|s| markup(&s))
}

/// UTF-16 text: by its byte-order mark, else in the order that makes every character one of Latin-1's.
fn utf16(b: &[u8]) -> Option<String> {
    let zeros = |from: usize| b.len() >= 4 && b.iter().skip(from).step_by(2).all(|c| *c == 0);
    let (big, body) = match b {
        [0xFE, 0xFF, rest @ ..] => (true, rest),
        [0xFF, 0xFE, rest @ ..] => (false, rest),
        _ if zeros(0) => (true, b),
        _ if zeros(1) => (false, b),
        _ => return None,
    };
    let units = body.as_chunks::<2>().0.iter().map(|c| {
        if big {
            u16::from_be_bytes(*c)
        } else {
            u16::from_le_bytes(*c)
        }
    });
    let mut out: String = char::decode_utf16(units).collect::<Result<_, _>>().ok()?;
    // a text may end with one NUL
    if out.ends_with('\0') {
        out.pop();
    }
    (!out.is_empty()).then_some(out)
}

/// What a text is, by its first element, whatever declarations and comments stand before it.
fn markup(s: &str) -> Kind {
    let s = s.trim_start_matches('\u{FEFF}').trim_start();
    let other = if s.starts_with("<?xml") { Kind::Xml } else { Kind::Text };
    let mut rest = s;
    while let Some(after) = rest.strip_prefix('<') {
        let end = match after {
            a if a.starts_with("!--") => "-->",
            a if a.starts_with(['?', '!']) => ">",
            a => {
                let name = a.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
                return [("html", Kind::Html), ("wml", Kind::Wml), ("smil", Kind::Smil)]
                    .into_iter()
                    .find(|(tag, _)| name.eq_ignore_ascii_case(tag))
                    .map_or(other, |(_, k)| k);
            }
        };
        match after.split_once(end) {
            Some((_, r)) => rest = r.trim_start(),
            None => break,
        }
    }
    other
}

/// Whether `b` reads as a JAD: attributes, among them where its JAR is, or a suite's in a list that does not begin as a
/// manifest. A descriptor made from a manifest may begin as one \[C:run: the 6220's Backgammon\].
fn looks_like_jad(b: &[u8]) -> bool {
    if b.len() > MAX_TEXT {
        return false;
    }
    let Ok(a) = Attributes::parse(b, Grammar::Jad) else {
        return false;
    };
    let has = |name: &str| a.get(name).is_some();
    has("MIDlet-Jar-URL") || (has("MIDlet-Name") && has("MIDlet-1") && !b.starts_with(b"Manifest-Version"))
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::vec::Vec;

    use super::*;

    fn kind(bytes: &[u8], name: &str) -> Kind {
        sniff(bytes, Hint::name(name)).kind
    }

    #[test]
    fn the_bytes_decide_not_the_name() {
        assert_eq!(kind(b"GIF89a\x01\0\x01\0", "photo.jpg"), Kind::Gif);
        assert_eq!(
            kind(b"BEGIN:VCARD\r\nVERSION:2.1\r\nEND:VCARD\r\n", "notes.txt"),
            Kind::VCard
        );
        assert_eq!(kind(b"MIDlet-Name: G\nMIDlet-Jar-URL: g.jar\n", "x"), Kind::Jad);
        assert_eq!(
            kind(b"Manifest-Version: 1.0\nMIDlet-Name: G\nMIDlet-1: G, , a.B\n", "x.jad"),
            Kind::Text,
            "a manifest is no descriptor"
        );
        assert_eq!(
            kind(b"Manifest-Version: 1.0\nMIDlet-Name: G\nMIDlet-Jar-URL: g.jar\n", "x"),
            Kind::Jad,
            "one made from a manifest, by what a manifest has not"
        );
        assert_eq!(kind(&[0, 0, 8, 1, 0xFF], "a.wbmp"), Kind::Wbmp);
        assert_eq!(kind(&[0, 0, 8, 1, 0xFF], "a.bin"), Kind::Unknown);
        assert_eq!(kind(&[0, 8, 1, 1, 0xFF], "1.ota"), Kind::NokiaPicture);
        assert_eq!(kind(&[0, 8, 1, 1, 0xFF], "a.bin"), Kind::Unknown);
        assert_eq!(kind(&[0, 0, 1, 1, 0xFF], "1.ota"), Kind::Unknown, "no width");
        assert_eq!(kind(b"", ""), Kind::Unknown);
    }

    /// A tone stored as MIDI whose bytes are AMR is AMR; one stored as a GIF that is none is nothing known.
    #[test]
    fn the_store_s_type_is_a_hint_only() {
        let stored = |bytes, typ| {
            let hint = Hint {
                name: "Tone",
                store_type: Some(typ),
            };
            let s = sniff(bytes, hint);
            (s.kind, s.by, s.certain)
        };
        assert_eq!(stored(b"#!AMR\n\x3C\0\0", 0x0004_0002), (Kind::Amr, By::Magic, true));
        assert_eq!(
            stored(b"\x01\x02\x03\x04", 0x0002_0005),
            (Kind::Unknown, By::Magic, false)
        );
        assert_eq!(stored(b"", 0x0002_0005), (Kind::Gif, By::StoreType, false));
        // an MP3 without a tag has a frame's sync and nothing more
        assert_eq!(
            stored(b"\xFF\xFB\x90\x00", 0x0004_0007),
            (Kind::Mp3, By::StoreType, false)
        );
        assert_eq!(stored(b"\x01\x02\x03\x04", 0x0004_0007).0, Kind::Unknown);
        assert_eq!(kind(b"\xFF\xF1\x50\x80", "a.aac"), Kind::Aac);
    }

    fn zip(names: &[&str]) -> Vec<u8> {
        let mut w = ngfxe_zip::Writer::new(false);
        for n in names {
            w.add(n, b"x", ngfxe_zip::DosTime::EARLIEST).unwrap();
        }
        w.finish().unwrap()
    }

    #[test]
    fn archives_by_what_they_hold() {
        let jar = zip(&["META-INF/MANIFEST.MF", "a.class"]);
        assert_eq!(kind(&jar, "a"), Kind::Jar);
        assert_eq!(kind(&zip(&["a.jpg", "theme_descriptor.xml"]), "a.jar"), Kind::Theme);
        assert_eq!(kind(&zip(&["a.txt"]), "a.jar"), Kind::Zip);
        assert_eq!(kind(&jar[..40], "a"), Kind::Zip, "a name cut short");
        assert_eq!(
            kind(&jar[..60], "a"),
            Kind::Jar,
            "by its first file where the directory is missing"
        );
        assert_eq!(kind(b"PK\x03\x04", "a.zip"), Kind::Zip);
    }

    #[test]
    fn sounds_videos_messages_and_data_by_their_marks() {
        assert_eq!(kind(b"MThd\0\0\0\x06", "a"), Kind::Midi);
        assert_eq!(kind(b"#!AMR-WB\n\x04", "a"), Kind::AmrWb);
        assert_eq!(kind(b"\x02\x4A\x3A\x51", "a"), Kind::NokiaTone);
        assert_eq!(kind(b"ID3\x03\0\0\0\0\0\0", "a"), Kind::Mp3);
        assert_eq!(kind(b"RIFF\x24\0\0\0WAVEfmt ", "a"), Kind::Wav);
        assert_eq!(kind(b"\0\0\0\x18ftyp3gp5\0\0\0\0", "a"), Kind::ThreeGp);
        assert_eq!(kind(b"\0\0\0\x18ftypisom\0\0\0\0", "a"), Kind::Mp4);
        assert_eq!(kind(b"\0\0\0\x1cftypM4A \0\0\x02\0", "a.m4a"), Kind::Aac);
        assert_eq!(kind(b"midp-rms\0\x01", "a"), Kind::JavaData);
        let app = b"\x01\x02\x03\x04\x12\x3A\0\x10\x19\x04\0\x10\0\0\0\0";
        assert_eq!(kind(app, "a.jar"), Kind::Sis);
        assert_eq!(
            kind(&app[..11], "a.sis"),
            Kind::Unknown,
            "cut short before what tells it"
        );
        assert_eq!(kind(b"\x7A\x1A\x20\x10\0\0\0\0", "a"), Kind::Sis);
        assert_eq!(kind(b"\x03\x0B\x6A\0\x45", "a"), Kind::Settings);
        assert_eq!(kind(b"\x8C\x84\x98abc\0\x8D\x90", "a"), Kind::Mms);
        assert_eq!(kind(b"\x8C\x20\x98", "a"), Kind::Unknown);
    }

    #[test]
    fn texts_and_pages() {
        assert_eq!(kind("na\u{EF}ve notes\r\n".as_bytes(), "a"), Kind::Text);
        assert_eq!(kind(b"a\x01b", "a.txt"), Kind::Unknown, "a name makes no text");
        assert_eq!(kind(b"\0H\0i\0!", "a"), Kind::Text, "UTF-16BE without a mark");
        assert_eq!(kind(b"\xFF\xFEH\0i\0", "a"), Kind::Text);
        assert_eq!(kind(b"<html><body>", "a"), Kind::Html);
        let xhtml = b"<?xml version=\"1.0\"?>\n<!-- a --><!DOCTYPE html PUBLIC \"x\">\n<html xmlns=\"y\">";
        assert_eq!(kind(xhtml, "a.dat"), Kind::Html);
        assert_eq!(kind(b"<?xml version=\"1.0\"?><wml>", "a"), Kind::Wml);
        assert_eq!(kind(b"<smil><head/>", "a"), Kind::Smil);
        assert_eq!(kind(b"<?xml version=\"1.0\"?><theme/>", "a"), Kind::Xml);
        assert_eq!(kind(b"<3 you", "a"), Kind::Text);
        assert_eq!(kind(b"<?xml never closed", "a"), Kind::Xml);
        // a character cut by the head's end is no fault of the text's
        let mut long = alloc::vec![b'a'; TEXT_HEAD - 1];
        long.extend_from_slice("\u{E9}\u{E9}".as_bytes());
        assert_eq!(kind(&long, "a"), Kind::Text);
    }

    #[test]
    fn every_kind_has_its_own_name_and_extensions() {
        let names: BTreeSet<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
        assert_eq!(names.len(), Kind::ALL.len());
        let mut seen = BTreeSet::new();
        for k in Kind::ALL {
            for e in k.extensions() {
                assert!(seen.insert(*e), "{e} twice");
                assert_eq!(Kind::of_extension(&e.to_ascii_uppercase()), Some(k));
            }
        }
        assert_eq!(Kind::Unknown.extension(), None);
        assert_eq!(extension_of("a.b.JPG"), Some("JPG"));
        assert_eq!((extension_of(".jpg"), extension_of("a.")), (None, None));
    }
}
