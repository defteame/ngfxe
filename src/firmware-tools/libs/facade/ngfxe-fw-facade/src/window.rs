// SPDX-License-Identifier: MPL-2.0

//! PPM-area windows: a language pack or a content package (UCP) as the image `ngfxe run --ppm` lays (its Phoenix
//! container's CPU space flattened, or the bytes themselves when they start `PPM\0` or `PPMV`), a TIKU language pack's
//! little-endian window as the factory's bring-up lay places it ([`tiku_window`]), and what a window says of itself
//! as a pack ([`pack_facts`]).

use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fmt_ppm::fman;
use ngfxe_fmt_ppm::model::{MAGIC_LE, Ppm};
use ngfxe_fw_core::{Error, Limits};
/// The kb's row for a language a pack names `name` (`UK00`, `UKRA`): what the windows here, and the factory's hosts,
/// name a pack's languages by.
pub use ngfxe_fw_kb::languages::pack_language;
use ngfxe_fw_proto::identify::{LanguageFacts, PackFacts};

use crate::phoenix::FlashFile;

/// A window image and where its container placed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The window image (starting `PPM\0` or `PPMV`).
    pub bytes: Vec<u8>,
    /// The flash address the container's CPU space starts at (`None` when the input already was a window).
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

/// The window of `bytes`: the bytes themselves when they are one, else their container (parsed under `limits`)
/// flattened, which must start as a window does.
///
/// # Errors
/// What parsing the container fails with; [`Error::Mismatch`] naming the base when the flattened space does not start
/// `PPM\0` (not a PPM or UCP container).
pub fn window(bytes: Vec<u8>, limits: &Limits) -> Result<Window, Error> {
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
    if !is_window(&flat) {
        return Err(Error::Mismatch {
            node: None,
            what: format!("flattens to 0x{base:08X} but does not start \"PPM\\0\" -- not a PPM/UCP container").into(),
        });
    }
    Ok(Window {
        bytes: flat,
        base: Some(base),
        erase_areas: c.erase_areas(),
        records: c.model.records().len(),
    })
}

/// A TIKU language pack's window (`bytes`, its flash file): its Phoenix container's CPU space flattened, with the base
/// the container lays it at and its erase areas: a little-endian window (`\0MPP`) whose header names a banner or a
/// letter (`ngfxe_fmt_phoenix::FlashContent::PpmLe`) \[C:fw: the 6230's packages lay it at `0x940000` on 05.50, at
/// `0x900000` on the 3.x builds\]. Never a bare window: its container says where it is laid. Parsed under `limits`.
///
/// # Errors
/// What parsing the container fails with; [`Error::Mismatch`] for a TIKU content pack (`UcpLe`: a pack the phone
/// unpacks into its file stores) and for any other container.
pub fn tiku_window(bytes: Vec<u8>, limits: &Limits) -> Result<Window, Error> {
    let c = FlashFile::parse(bytes, limits)?;
    let mismatch = |what: String| Error::Mismatch {
        node: None,
        what: what.into(),
    };
    match c.model.role {
        FlashContent::PpmLe => {}
        FlashContent::UcpLe => {
            return Err(mismatch(String::from(
                "a TIKU content pack (no banner and no letter in its header), not a language pack",
            )));
        }
        other => {
            return Err(mismatch(format!(
                "a {} container, not a TIKU language pack",
                other.name()
            )));
        }
    }
    let (base, flat) = c.flash_cpu_bytes()?;
    if !flat.starts_with(&MAGIC_LE) {
        return Err(mismatch(format!(
            "flattens to 0x{base:08X} but does not start \"\\0MPP\" -- not a TIKU language pack"
        )));
    }
    Ok(Window {
        bytes: flat,
        base: Some(base),
        erase_areas: c.erase_areas(),
        records: c.model.records().len(),
    })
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
