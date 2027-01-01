// SPDX-License-Identifier: MPL-2.0

//! PPM-area windows: a language pack or a content package (UCP) as the image `ngfxe run --ppm` lays (its Phoenix
//! container's CPU space flattened, or the bytes themselves when they start `PPM\0` or `PPMV`), a pack its build keeps
//! enciphered ([`window_of`]), a TIKU language pack's and content pack's little-endian windows as the factory lays them
//! ([`placed`], [`tiku_window`]), and what a window says of itself as a pack ([`pack_facts`]).

use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fmt_ppm::fman;
use ngfxe_fmt_ppm::model::{MAGIC_LE, Ppm};
use ngfxe_fw_core::{Error, Limits};
/// The kb's row for a language a pack names `name` (`UK00`, `UKRA`): what the windows here, and the factory's hosts,
/// name a pack's languages by.
pub use ngfxe_fw_kb::languages::pack_language;
use ngfxe_fw_proto::identify::{LanguageFacts, PackFacts};

use crate::decrypt::DataCipher;
use crate::phoenix::FlashFile;

/// A window image and where its container placed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The window image (starting `PPM\0` or `PPMV`).
    pub bytes: Vec<u8>,
    /// The flash address it lies at: where the container's CPU space starts, or past what it repeats of the main image
    /// ([`window_of`]). `None` when the input already was a window.
    pub base: Option<u32>,
    /// The container's `C8` erase areas, inclusive (empty for a bare window).
    pub erase_areas: Vec<(u32, u32)>,
    /// The container's record count (0 for a bare window).
    pub records: usize,
}

/// Whether `b` starts as a PPM-area window does: with one of the magics the firmware's PPM accessor takes (the die
/// checks' `window`, [`ngfxe_fw_write::die::checks::window_magic`]).
#[must_use]
pub fn is_window(b: &[u8]) -> bool {
    ngfxe_fw_write::die::checks::window_magic(b)
}

/// Whether `b` starts as a NAI file does: a `LIST` chunk of the form `NAI\0` \[C: the 1600's 07.02, its
/// `rh640_nai7.02aa`\].
#[must_use]
pub fn is_nai(b: &[u8]) -> bool {
    b.get(..4) == Some(b"LIST") && b.get(8..12) == Some(b"NAI\0")
}

/// What the NAI file `b` states of itself: the lines of its `VERS` chunk, the last of its `LIST` (`V 7.02`, the date,
/// `RH-64`, `(c) NMP`, `N1600`, then its variant's letters, `aa`) \[C: every NAI file of the 1600's packages read, 4.04
/// to 7.02; the lines parted by a backslash and an `n`\]. Empty where it has none.
pub(crate) fn nai_lines(b: &[u8]) -> Vec<String> {
    let word = |at: usize| Some(u32::from_be_bytes(*b.get(at..)?.first_chunk()?) as usize);
    let end = word(4).map_or(0, |len| len.saturating_add(8)).min(b.len());
    // the chunks after the list's form, each its name, its length and its bytes
    let mut at = 12usize;
    while let Some(len) = word(at.saturating_add(4)) {
        let from = at.saturating_add(8);
        let next = from.saturating_add(len);
        if next > end {
            break;
        }
        if b.get(at..at.saturating_add(4)) == Some(b"VERS") {
            let text = String::from_utf8_lossy(b.get(from..next).unwrap_or_default()).replace("\\n", "\n");
            return text
                .trim_end_matches('\0')
                .split('\n')
                .map(|l| l.trim().to_owned())
                .collect();
        }
        at = next;
    }
    Vec::new()
}

/// The data file `c` in plaintext where it is a NAI file under its build's key, with the address it lies at; `None` for
/// any other file, and where the build has the phone read the file's base in the clear.
pub(crate) fn nai_deciphered(c: &FlashFile, k: &DataCipher) -> Result<Option<(u32, Vec<u8>)>, Error> {
    let (base, src) = c.flash_cpu()?;
    let head = k.read(&src, base, base, src.len().min(12))?;
    if !head.is_some_and(|h| is_nai(&h)) {
        return Ok(None);
    }
    Ok(k.read(&src, base, base, src.len())?.map(|plain| (base, plain)))
}

/// A Series 30 package's NAI file (`bytes`, its flash file, parsed under `limits`) as a [`Window`]: its container's
/// CPU space flattened, with the base the container lays it at and its erase areas; deciphered under its build's key
/// (`cipher`, asked for only then) where the build has the phone read it enciphered.
///
/// # Errors
/// What parsing the container fails with; [`Error::Mismatch`] for a file that is no NAI file, deciphered or not.
pub fn nai(bytes: Vec<u8>, limits: &Limits, cipher: impl FnOnce() -> Option<DataCipher>) -> Result<Window, Error> {
    let c = FlashFile::parse(bytes, limits)?;
    let (base, flat) = c.flash_cpu_bytes()?;
    if is_nai(&flat) {
        return Ok(of_container(&c, base, flat));
    }
    if c.model.role == FlashContent::DataFile
        && let Some(k) = cipher()
        && let Some((at, plain)) = nai_deciphered(&c, &k)?
    {
        return Ok(of_container(&c, at, plain));
    }
    Err(Error::Mismatch {
        node: None,
        what: format!("flattens to 0x{base:08X} but is no NAI file, deciphered or not").into(),
    })
}

/// The window of `bytes`: the bytes themselves when they are one, else their container (parsed under `limits`)
/// flattened, which must start as a window does.
///
/// # Errors
/// What parsing the container fails with; [`Error::Mismatch`] naming the base when the flattened space does not start
/// `PPM\0` (not a PPM or UCP container).
pub fn window(bytes: Vec<u8>, limits: &Limits) -> Result<Window, Error> {
    window_of(bytes, limits, || None)
}

/// The window of `bytes`, a pack of the build whose data files `cipher` reads: as [`window`] reads it, or, where the
/// build has the phone read it enciphered, deciphered under the build's key. `cipher` is asked for only when the pack
/// is not plaintext as it stands.
///
/// # Errors
/// As [`window`]; [`Error::Mismatch`] too for a file that is no pack of the build.
pub fn window_of(
    bytes: Vec<u8>,
    limits: &Limits,
    cipher: impl FnOnce() -> Option<DataCipher>,
) -> Result<Window, Error> {
    if is_window(&bytes) {
        return Ok(Window {
            bytes,
            base: None,
            erase_areas: Vec::new(),
            records: 0,
        });
    }
    let c = FlashFile::parse(bytes, limits)?;
    let (base, flat) = c.flash_cpu_bytes()?;
    if is_window(&flat) {
        return Ok(of_container(&c, base, flat));
    }
    let build = (c.model.role == FlashContent::DataFile).then(cipher).flatten();
    if let Some(w) = build.as_ref().map(|k| deciphered(&c, k)).transpose()?.flatten() {
        return Ok(w);
    }
    let why = match build {
        Some(_) => {
            "does not start \"PPM\\0\", deciphered under its build's key neither -- another build's pack, or no pack"
        }
        None => "does not start \"PPM\\0\" -- not a PPM/UCP container",
    };
    Err(Error::Mismatch {
        node: None,
        what: format!("flattens to 0x{base:08X} but {why}").into(),
    })
}

/// The window the data file `c` holds under its build's key; `None` where the build has the phone read the file's base
/// in the clear, and where the file holds no window (another build's pack, or no pack).
///
/// Such a file starts with its window (the 8310's), or with the main image's last bytes once more, where the two share
/// an erase block: the window then follows the image's end \[C: the 2300's\].
pub(crate) fn deciphered(c: &FlashFile, k: &DataCipher) -> Result<Option<Window>, Error> {
    let (base, src) = c.flash_cpu()?;
    for at in [base, k.image_end()] {
        let left = src.len().saturating_sub(u64::from(at.saturating_sub(base)));
        if at < base || at % 2 != 0 || left < 4 {
            continue;
        }
        let starts = k.read(&src, base, at, 4)?.is_some_and(|head| is_window(&head));
        if starts && let Some(w) = k.read(&src, base, at, left)? {
            return Ok(Some(of_container(c, at, w)));
        }
    }
    Ok(None)
}

/// The window `bytes` of the container `c`, at flash address `base`.
fn of_container(c: &FlashFile, base: u32, bytes: Vec<u8>) -> Window {
    Window {
        bytes,
        base: Some(base),
        erase_areas: c.erase_areas(),
        records: c.model.records().len(),
    }
}

/// A TIKU language pack's window (`bytes`, its flash file): [`placed`]'s [`Pack::Language`].
///
/// # Errors
/// As [`placed`].
pub fn tiku_window(bytes: Vec<u8>, limits: &Limits) -> Result<Window, Error> {
    placed(bytes, limits, Pack::Language)
}

/// Which pack [`placed`] reads.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Pack {
    /// A language pack: its header names a banner or a letter (`ngfxe_fmt_phoenix::FlashContent::PpmLe`).
    Language,
    /// A content pack: neither (`FlashContent::UcpLe`), which the phone unpacks into its file stores at its first
    /// boot.
    Content,
}

impl Pack {
    const fn role(self) -> FlashContent {
        match self {
            Pack::Language => FlashContent::PpmLe,
            Pack::Content => FlashContent::UcpLe,
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Pack::Language => "language pack",
            Pack::Content => "content pack",
        }
    }
}

/// A little-endian pack's window (`bytes`, its flash file): its Phoenix container's CPU space flattened, with the base
/// the container lays it at and its erase areas: a window starting `\0MPP` \[C:fw: the 6230's packages lay both packs
/// at `0x940000` on 05.x, at `0x900000` on the 3.x builds\]. Never a bare window: its container says where it is laid.
/// Parsed under `limits`.
///
/// # Errors
/// What parsing the container fails with; [`Error::Mismatch`] for the other pack and for any other container.
pub fn placed(bytes: Vec<u8>, limits: &Limits, pack: Pack) -> Result<Window, Error> {
    let c = FlashFile::parse(bytes, limits)?;
    let mismatch = |what: String| Error::Mismatch {
        node: None,
        what: what.into(),
    };
    let what = pack.words();
    match c.model.role {
        r if r == pack.role() => {}
        FlashContent::PpmLe => return Err(mismatch(format!("a TIKU language pack, not a {what}"))),
        FlashContent::UcpLe => {
            return Err(mismatch(format!(
                "a TIKU content pack (no banner and no letter in its header), not a {what}"
            )));
        }
        r => return Err(mismatch(format!("a {} container, not a TIKU {what}", r.name()))),
    }
    let (base, flat) = c.flash_cpu_bytes()?;
    if !flat.starts_with(&MAGIC_LE) {
        return Err(mismatch(format!(
            "flattens to 0x{base:08X} but does not start \"\\0MPP\" -- not a TIKU {what}"
        )));
    }
    Ok(Window {
        bytes: flat,
        base: Some(base),
        erase_areas: c.erase_areas(),
        records: c.model.records().len(),
    })
}

/// The window of a package's pack `c`, of either byte order: [`placed`]'s where its container is a little-endian pack's,
/// else [`window_of`]'s (`cipher` as there).
///
/// # Errors
/// As the one that reads it.
pub(crate) fn of_pack(
    c: FlashFile,
    limits: &Limits,
    cipher: impl FnOnce() -> Option<DataCipher>,
) -> Result<Window, Error> {
    match c.model.role {
        FlashContent::PpmLe => placed(c.bytes, limits, Pack::Language),
        FlashContent::UcpLe => placed(c.bytes, limits, Pack::Content),
        _ => window_of(c.bytes, limits, cipher),
    }
}

/// What the window `w` says of itself as a pack: a language pack's letter, banner and languages (named through
/// [`ngfxe_fw_kb::languages`]), or a content pack's count of files; `None` when `w` is no window.
#[must_use]
pub fn pack_facts(w: &[u8]) -> Option<PackFacts> {
    let p = Ppm::parse(w).ok()?;
    if p.header.is_ucp() {
        let files = fman::entries(&p, w).iter().filter(|e| !e.is_folder()).count();
        return Some(PackFacts {
            kind: "content".to_owned(),
            letter: None,
            banner: Vec::new(),
            languages: Vec::new(),
            files: Some(files as u64),
        });
    }
    let letter = p.header.letter_text();
    Some(PackFacts {
        kind: "language".to_owned(),
        letter: (!letter.is_empty()).then_some(letter),
        banner: p.header.banner_fields().into_iter().filter(|f| !f.is_empty()).collect(),
        languages: languages(&p),
        files: None,
    })
}

/// The languages of a language pack, in its order: the `TEXT` chunk's sub-entries but `COMM` (by
/// name, never by id), each with its id and the kb's names for it.
#[must_use]
pub fn languages(p: &Ppm) -> Vec<LanguageFacts> {
    let Some(text) = p.chunk(b"TEXT") else {
        return Vec::new();
    };
    text.subs
        .iter()
        .map(|s| (s.name_text(), s.id))
        .filter(|(n, _)| n != "COMM" && !n.is_empty())
        .map(|(name, id)| {
            let row = pack_language(&name);
            LanguageFacts {
                name,
                id,
                tag: row.map(|r| r.tag.to_owned()),
                english: row.map(|r| r.english.to_owned()),
                own: row.map(|r| r.own.to_owned()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ngfxe_testkit::synth::phoenix::{Token, container, records_from_image};

    use super::*;

    /// A TIKU flash file of `body` laid at `0x940000`, erasing its 2 MiB.
    fn fls(body: &[u8]) -> Vec<u8> {
        let mut b = body.to_vec();
        b.resize(0x800, 0x5A);
        container(
            0xA2,
            &[
                Token::asciiz(0xC2, "TIKU BT2"),
                Token::erase_areas(&[(0x0094_0000, 0x00B3_FFFF)]),
            ],
            &records_from_image(0x0094_0000, &b, 0x400, &[]),
        )
    }

    /// Each pack is read by its own kind, where its container lays it; the other kind is refused in words.
    #[test]
    fn each_pack_is_read_by_its_kind_where_its_container_lays_it() {
        let limits = Limits::default();
        // a language pack names a banner or a letter; a content pack's header is zero
        let language = fls(b"\0MPPV 05.50");
        let mut head = vec![0u8; 0x2C];
        head[1..4].copy_from_slice(b"MPP");
        let content = fls(&head);
        let w = placed(content.clone(), &limits, Pack::Content).unwrap();
        assert_eq!(
            (w.base, w.erase_areas.as_slice(), &w.bytes[..4]),
            (Some(0x0094_0000), &[(0x0094_0000, 0x00B3_FFFF)][..], &b"\0MPP"[..])
        );
        let w = placed(language.clone(), &limits, Pack::Language).unwrap();
        assert_eq!((w.base, w.bytes.len()), (Some(0x0094_0000), 0x800));
        assert_eq!(tiku_window(language.clone(), &limits), Ok(w));
        let why = |b: Vec<u8>, p: Pack| placed(b, &limits, p).unwrap_err().to_string();
        assert!(why(language, Pack::Content).contains("a TIKU language pack, not a content pack"));
        assert!(why(content, Pack::Language).contains("a TIKU content pack"));
        assert!(why(fls(b"PPM\0V 1.00"), Pack::Language).contains("container, not a TIKU language pack"));
    }
}
