// SPDX-License-Identifier: MPL-2.0

//! A DCT-3 flash file as the census records it: a FIASCO block stream assembled into its flash image (every block at
//! `address − 0x200000`, fill `0xFF`), identified by the image itself (an MCU image's version block, a language pack's
//! header) and probed.
//!
//! - An MCU image (`ngfxe_fw_mcu::dct3::version`): its version, date and designator as its block spells them, where the
//!   block was found and the firmware id; the instruction-level probes over the whole image (big-endian ARM and Thumb
//!   from flash `0x200000`): the coprocessor-15 census and the instruction forms that tell the core's class, the flash
//!   parts its driver lists, its names; and the runs of C54x code it holds (`ngfxe_fw_census::probe::c54x`), which tell
//!   whether a package carries DSP code at all.
//! - A language pack (`PPM\0`, its banner, its letter): the MCU release its banner names, its letter, its base.
//! - A raw image (a flat `.bin` or `.fls` of the older packages): the same reading over the file as it is. Its platform
//!   is DCT-3 when its designator has one of the generation's prefixes and its code is ARM's by its instruction forms
//!   (`ngfxe_fw_census::rollup::NOT_ARM_BELOW`: a DCT-3 MCU image holds tens of thousands of Thumb calls, an earlier
//!   generation's image under a designator of the same prefix a few hundred by chance). An image that names another
//!   type (a car kit's) or holds another processor's code is recorded with its identity and no platform, as an image of
//!   another generation (not a build).
//! - A file named like a flash image and identified by nothing ([`image_like`]: `.bin`, `.img`, `.nef`, `.fls`, `.rom`,
//!   or the DCT-3 tools' numbered extensions) is the caller's to list by name, length and digest, as an image of no
//!   known kind. That test alone reads a name; it decides what is listed, never what a file is.
//!
//! A DCT-3 image is plaintext: nothing is decrypted, and the build's identity is the assembled image's SHA-256 (two
//! flash files that write the same bytes are one build). The address runs the file writes are recorded; the flash's own
//! geometry is not in a flash file.

use ngfxe_fmt_phoenix::fiasco::{FILL, FLASH_BASE, Fiasco};
use ngfxe_fw_census::probe::{Image, c54x, probe_image};
use ngfxe_fw_census::record::{
    Dct3Facts, Dct3Ppm, DecryptFacts, DspProgram, Identity, ImageKind, ImageRecord, PlainFacts, Platform,
};
use ngfxe_fw_kb::census::{Plain, Slot};
use ngfxe_fw_mcu::dct3::{self, Found};

/// The largest flash image assembled (a DCT-3 flash is 1 to 4 MiB; a Communicator's 16).
const MAX_FLASH: u64 = 64 << 20;

/// The address runs of `f`'s blocks, merged, in address order.
fn runs(f: &Fiasco) -> Vec<[u32; 2]> {
    let mut spans: Vec<(u64, u64)> = f
        .blocks
        .iter()
        .enumerate()
        .filter(|(i, b)| b.len > 0 && !f.overlaps.contains(i))
        .map(|(_, b)| {
            let r = b.addresses();
            (r.start, r.end)
        })
        .collect();
    spans.sort_unstable();
    let mut out: Vec<[u32; 2]> = Vec::new();
    for (start, end) in spans {
        let (Ok(s), Ok(e)) = (u32::try_from(start), u32::try_from(end)) else {
            continue;
        };
        match out.last_mut() {
            Some([_, last]) if s <= *last => *last = (*last).max(e),
            _ => out.push([s, e]),
        }
    }
    out
}

/// The flash image `f` assembles from `file`: offset 0 = flash `0x200000`; `None` for a file with a block below
/// the flash base or an image over [`MAX_FLASH`].
fn assemble(f: &Fiasco, file: &[u8]) -> Option<Vec<u8>> {
    let extent = f.flash_extent()?;
    if extent.end > MAX_FLASH {
        return None;
    }
    let mut image = vec![FILL; usize::try_from(extent.end).ok()?];
    let base = u64::from(FLASH_BASE);
    for (i, b) in f.blocks.iter().enumerate() {
        if b.len == 0 || f.overlaps.contains(&i) {
            continue;
        }
        let at = usize::try_from(b.addresses().start.checked_sub(base)?).ok()?;
        let from = usize::try_from(b.data_at()).ok()?;
        let len = usize::try_from(b.len).ok()?;
        let src = file.get(from..from.checked_add(len)?)?;
        image.get_mut(at..at.checked_add(len)?)?.copy_from_slice(src);
    }
    Some(image)
}

/// The designator a version block's type field spells when no table knows its prefix: two to four capitals, a hyphen,
/// one to three digits, up to three capitals (`HF-20`). The field is the image's own statement of its type, so its
/// shape is enough.
fn field_designator(field: &str) -> Option<String> {
    let f = field.trim();
    let letters = f.bytes().take_while(u8::is_ascii_uppercase).count();
    let rest = f.get(letters..)?.strip_prefix('-')?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let suffix = rest.get(digits..)?;
    ((2..=4).contains(&letters)
        && (1..=3).contains(&digits)
        && suffix.len() <= 3
        && suffix.bytes().all(|c| c.is_ascii_uppercase()))
    .then(|| f.to_owned())
}

/// The designators a DCT-3 designator field names, normalised.
fn designators(field: &str) -> Vec<String> {
    let mut out: Vec<String> = ngfxe_fw_kb::designators(field)
        .iter()
        .map(|d| d.as_str().to_owned())
        .collect();
    if out.is_empty()
        && let Some(d) = ngfxe_fw_kb::dct3::normalise(field)
            .map(String::from)
            .or_else(|| field_designator(field))
    {
        out.push(d);
    }
    out
}

/// Whether the file name `name` is one flash images carry: `.bin`, `.img`, `.nef`, `.fls`, `.rom`, a DCT-3 flash
/// file's extension (`ngfxe_fw_kb::dct3::file_role`), or three digits (a split image's part).
pub(super) fn image_like(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    matches!(ext.as_str(), "bin" | "img" | "nef" | "fls" | "rom")
        || ngfxe_fw_kb::dct3::file_role(name).is_some()
        || (ext.len() == 3 && ext.bytes().all(|c| c.is_ascii_digit()))
}

/// Whether the designator field `product` is of the DCT-3 generation's prefixes.
fn dct3_designator(product: &str) -> bool {
    let letters: String = product
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect::<String>()
        .to_ascii_uppercase();
    ngfxe_fw_kb::dct3::is_prefix(&letters)
}

/// Reads the flash image `image` (offset 0 = flash `0x200000`) into `r`: an MCU image's identity and probes, or a
/// language pack's header at `lowest` (the lowest offset written). Returns whether it identified.
fn read_image(image: &[u8], lowest: usize, facts: &mut Dct3Facts, r: &mut ImageRecord, deep: bool) -> bool {
    match dct3::identify(image, lowest) {
        Some(dct3::Identity::Mcu(v)) => {
            r.kind = ImageKind::Mcu;
            facts.version_at = Some((
                u32::try_from(v.offset).unwrap_or(u32::MAX),
                match v.found {
                    Found::Fixed => "fixed",
                    Found::Searched => "searched",
                }
                .to_owned(),
            ));
            facts.fw_id = format!("{:08X}", v.fw_id());
            r.identity = Some(Identity {
                source: "version-block".to_owned(),
                version: v.version.clone(),
                date: v.date.clone(),
                designators: designators(&v.product),
                product: v.product.clone(),
                models: Vec::new(),
            });
            r.decrypt = Some(DecryptFacts {
                profile: String::new(),
                outcome: Plain::Plaintext,
                ladder: Vec::new(),
                error: None,
            });
            r.plain = Some(PlainFacts {
                base: FLASH_BASE,
                len: image.len() as u64,
                sha256: ngfxe_digest::sha256_hex(image).to_string(),
            });
            if deep {
                let p = probe_image(&Image::new(image, r.platform));
                r.silicon = Some(p.silicon);
                r.names = Some(p.names);
                r.software = Some(p.software);
                facts.c54x = c54x::find(image, FLASH_BASE);
                let mut dsp = p.dsp;
                dsp.programs = facts
                    .c54x
                    .iter()
                    .map(|x| DspProgram {
                        slot: Slot::Dsp,
                        at: x.at,
                        len: x.len,
                        code_id: x.code_id.clone(),
                        rule: "c54x-density".to_owned(),
                        vec: None,
                        walk: None,
                    })
                    .collect();
                r.dsp = Some(dsp);
            }
            true
        }
        Some(dct3::Identity::Ppm { offset, header }) => {
            r.kind = ImageKind::Ppm;
            facts.ppm = Some(Dct3Ppm {
                letter: header.letter.clone(),
                base: FLASH_BASE.wrapping_add(u32::try_from(offset).unwrap_or(u32::MAX)),
            });
            r.identity = Some(Identity {
                source: "ppm-banner".to_owned(),
                version: header.version.clone(),
                date: header.date.clone(),
                designators: designators(&header.product),
                product: header.product,
                models: Vec::new(),
            });
            true
        }
        None => false,
    }
}

/// The record of the FIASCO file `bytes` named `name`; `deep` runs the probes of an MCU image. A file that walks as
/// blocks and assembles to nothing the image readers identify is a flash file of no known kind; one of a few
/// hundred bytes that happens to walk (a first byte of `0x0B` and sums that close) is not listed by the caller
/// ([`listable`]).
pub(super) fn fiasco_record(name: &str, bytes: &[u8], key: String, deep: bool) -> ImageRecord {
    let mut r = ImageRecord::new(
        key,
        bytes.len() as u64,
        name.to_owned(),
        ImageKind::Other,
        Platform::Dct3,
    );
    let Ok(f) = Fiasco::parse(bytes) else {
        r.platform = Platform::Unknown;
        return r;
    };
    let mut facts = Dct3Facts {
        form: "fiasco".to_owned(),
        base: FLASH_BASE,
        runs: runs(&f),
        blocks: u32::try_from(f.blocks.len()).unwrap_or(u32::MAX),
        bad_blocks: u32::try_from(f.bad_data()).unwrap_or(u32::MAX),
        ..Dct3Facts::default()
    };
    if let Some(image) = assemble(&f, bytes) {
        let lowest = f
            .flash_extent()
            .and_then(|e| usize::try_from(e.start).ok())
            .unwrap_or(0);
        read_image(&image, lowest, &mut facts, &mut r, deep);
    }
    r.dct3 = Some(Box::new(facts));
    r
}

/// Whether a flash-file record is one to list: an identified image, or a file large enough to be a flash file
/// (one flash block of `0x2000` bytes at the least).
pub(super) fn listable(r: &ImageRecord) -> bool {
    r.identity.is_some() || r.size >= 0x2000
}

/// The record of the flat file `bytes` named `name`, when it is a raw image: a file that holds one version block
/// that names a type, or a language pack's header at its start. Its platform is DCT-3 when the designator is of
/// the generation's prefixes, and then `deep` runs the probes; an image of another type keeps its identity and its
/// digest and is not probed (its byte order and its base are not known here).
pub(super) fn raw_record(name: &str, bytes: &[u8], key: &str, deep: bool) -> Option<ImageRecord> {
    let mut r = ImageRecord::new(
        key.to_owned(),
        bytes.len() as u64,
        name.to_owned(),
        ImageKind::Other,
        Platform::Dct3,
    );
    let mut facts = Dct3Facts {
        form: "raw".to_owned(),
        base: FLASH_BASE,
        ..Dct3Facts::default()
    };
    if !read_image(bytes, 0, &mut facts, &mut r, false) {
        return None;
    }
    let id = r.identity.as_ref()?;
    if id.designators.is_empty() {
        return None;
    }
    if dct3_designator(&id.product) {
        if deep {
            read_image(bytes, 0, &mut facts, &mut r, true);
            // a designator of the generation's prefixes over another processor's code: an earlier generation's
            let arm = r
                .silicon
                .as_ref()
                .and_then(|s| s.arch.as_ref())
                .is_none_or(|a| a.thumb_bl >= ngfxe_fw_census::rollup::NOT_ARM_BELOW);
            if r.kind == ImageKind::Mcu && !arm {
                of_no_platform(&mut r);
                facts.c54x.clear();
            }
        }
        r.dct3 = Some(Box::new(facts));
    } else {
        of_no_platform(&mut r);
    }
    Some(r)
}

/// A raw image the census identifies and cannot place on a platform: kept with its identity as an image of another
/// generation (`ImageKind::Other`), not a build, nothing probed, no plaintext claimed. The low-end packages of the BB5
/// library that are not Phoenix containers carry a version block in every flat file (the software, the language packs,
/// each variant's content image), so such a file is no build of its own.
fn of_no_platform(r: &mut ImageRecord) {
    r.kind = ImageKind::Other;
    r.platform = Platform::Unknown;
    r.decrypt = None;
    r.plain = None;
    r.silicon = None;
    r.dsp = None;
    r.names = None;
    r.software = None;
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_census::record::{ImageKind, Platform};

    use super::{dct3_designator, fiasco_record, image_like, raw_record};

    /// A FIASCO block: `0x0B`, address, data sum, length, header sum, data.
    fn block(address: u32, data: &[u8]) -> Vec<u8> {
        let a = address.to_be_bytes();
        let l = u32::try_from(data.len()).unwrap().to_be_bytes();
        let dchk = data.iter().fold(0u8, |s, b| s.wrapping_add(*b)).wrapping_neg();
        let mut h = vec![0x0B, a[1], a[2], a[3], dchk, l[1], l[2], l[3]];
        let hchk = !h[1..8].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        h.push(hchk);
        h.extend_from_slice(data);
        h
    }

    #[test]
    fn an_mcu_image_is_assembled_identified_and_probed() {
        let mut first = vec![0x11u8; 0x2000];
        first[0x1FC..0x1FC + 32].copy_from_slice(b"V 12.34\n01-02-03\nNSM-91\n(c) NMP.");
        let mut file = block(0x0020_0000, &first);
        file.extend(block(0x0020_2000, &[0x22u8; 0x2000]));
        let r = fiasco_record("x.340", &file, "k".repeat(64), true);
        assert_eq!((r.kind, r.platform), (ImageKind::Mcu, Platform::Dct3));
        let id = r.identity.unwrap();
        assert_eq!(
            (
                id.source.as_str(),
                id.version.as_str(),
                id.date.as_str(),
                id.designators.as_slice()
            ),
            ("version-block", "12.34", "01-02-03", &["NSM-91".to_owned()][..])
        );
        let d = r.dct3.unwrap();
        assert_eq!(
            (d.form.as_str(), d.base, d.blocks, d.bad_blocks),
            ("fiasco", 0x0020_0000, 2, 0)
        );
        assert_eq!(d.runs, [[0x0020_0000, 0x0020_4000]]);
        assert_eq!(d.version_at, Some((0x1FC, "fixed".to_owned())));
        assert_eq!(d.fw_id.len(), 8);
        assert!(d.c54x.is_empty());
        assert_eq!(r.plain.unwrap().len, 0x4000);
        assert_eq!(r.decrypt.unwrap().outcome.name(), "plaintext");
        assert!(r.silicon.is_some() && r.names.is_some());
    }

    #[test]
    fn a_language_pack_gives_its_letter_and_base_and_garbage_gives_nothing() {
        let mut pack = b"PPM\0V 12.34\n01-02-03\nNSM-91\n(c) NMP.\0\xff\xff\xffB\0\xff\xff".to_vec();
        pack.resize(0x2000, 0xFF);
        let file = block(0x0034_0000, &pack);
        let r = fiasco_record("x.34b", &file, "k".repeat(64), true);
        assert_eq!((r.kind, r.platform), (ImageKind::Ppm, Platform::Dct3));
        let d = r.dct3.unwrap();
        let p = d.ppm.unwrap();
        assert_eq!((p.letter.as_str(), p.base), ("B", 0x0034_0000));
        assert_eq!(r.identity.unwrap().source, "ppm-banner");
        assert!(r.plain.is_none(), "a language pack is not a build");
        let junk = fiasco_record("x.bin", &[0u8; 64], "k".repeat(64), true);
        assert_eq!((junk.kind, junk.platform), (ImageKind::Other, Platform::Unknown));
        assert!(!super::listable(&junk), "a few bytes are not a flash file");
        assert!(super::listable(&fiasco_record("x.34b", &file, "k".repeat(64), false)));
        // a block of a few bytes walks as a flash file and is none
        let tiny = fiasco_record("x_signature.bin", &block(0x0020_0000, &[1, 2, 3]), "k".repeat(64), true);
        assert!(tiny.identity.is_none() && !super::listable(&tiny));
    }

    #[test]
    fn a_raw_image_is_one_only_with_a_dct3_designator() {
        let mut img = vec![0x33u8; 0x4000];
        img[0x1FC..0x1FC + 32].copy_from_slice(b"V 12.34\n01-02-03\nNSM-91\n(c) NMP.");
        let r = raw_record("x.fls", &img, &"k".repeat(64), false).unwrap();
        assert_eq!((r.kind, r.dct3.unwrap().form.as_str()), (ImageKind::Mcu, "raw"));
        // an image that names another type keeps its identity and takes no platform
        let mut other = vec![0x33u8; 0x4000];
        other[0x1FC..0x1FC + 32].copy_from_slice(b"V 12.34\n01-02-03\nXYZ-91\n(c) NMP.");
        let o = raw_record("x.bin", &other, &"k".repeat(64), true).unwrap();
        assert_eq!((o.kind, o.platform), (ImageKind::Other, Platform::Unknown));
        assert_eq!(o.identity.unwrap().designators, ["XYZ-91"]);
        assert!(o.dct3.is_none() && o.silicon.is_none() && o.plain.is_none());
        assert!(raw_record("x.bin", &[0u8; 0x400], &"k".repeat(64), false).is_none());
        assert!(dct3_designator("NSM-91") && !dct3_designator("XYZ-91") && !dct3_designator("-1"));
        // probed, a raw image whose code is not ARM's is of no known platform: the made-up bytes hold no Thumb call
        let probed = raw_record("x.fls", &img, &"k".repeat(64), true).unwrap();
        assert_eq!((probed.kind, probed.platform), (ImageKind::Other, Platform::Unknown));
        assert!(probed.silicon.is_none() && probed.identity.is_some() && probed.dct3.is_some());
        // and one that holds the generation's share of them is DCT-3
        let mut arm = Vec::new();
        for k in 0u16..0x4000 {
            arm.extend_from_slice(&(0xF000 | (k & 0x3FF)).to_be_bytes());
            arm.extend_from_slice(&(0xF800 | (k & 0x7FF)).to_be_bytes());
        }
        arm[0x1FC..0x1FC + 32].copy_from_slice(b"V 12.34\n01-02-03\nNSM-91\n(c) NMP.");
        let probed = raw_record("x.fls", &arm, &"k".repeat(64), true).unwrap();
        assert_eq!((probed.kind, probed.platform), (ImageKind::Mcu, Platform::Dct3));
        assert!(probed.silicon.is_some());
    }

    #[test]
    fn flash_image_names() {
        for n in ["a.bin", "A.IMG", "x.nef", "y.fls", "abc_9.910", "abc_9.91a", "part.002"] {
            assert!(image_like(n), "{n}");
        }
        for n in ["setup.exe", "readme.txt", "noext", "a.b2", "x.ini"] {
            assert!(!image_like(n), "{n}");
        }
    }
}
