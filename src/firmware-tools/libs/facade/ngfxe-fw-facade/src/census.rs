// SPDX-License-Identifier: MPL-2.0

//! The library census: one package walked to its images, each identified, decrypted where a profile serves it and
//! probed (the format crates, the crypt ladder and `ngfxe-fw-census`'s probes as one operation). The records are the
//! census crate's; files, threads and the library's walk are the surface's (`ngfxe-fw census`).
//!
//! The walk descends from the package's node through transport containers (installers, archives, a solid `.dpc`),
//! directories and views, never into a payload (as [`crate::package::find`]), and takes:
//!
//! - every flash container (`phoenix.*`) as an image: its bytes hashed (the record's key), its header's facts read and,
//!   for an MCU image or a WD2 core, its plaintext decrypted in memory ([`crate::decrypt::decrypt_file`]) for the
//!   probes; nothing is written;
//! - the product-type and product-code files as the package's manifest, with a BB5 Care package's packing lists
//!   (`dp.vpl`) and product configurations (designators, versions, variant groups, each file's role);
//! - a file the manifest names as a separate DSP's image (`AdspFile`), by name, length and digest;
//! - a member it cannot open, with why; a member that needs a key the run lacks is counted as `locked` (the CDMA
//!   packages' members are enciphered with a user-held key). A CDMA NFP package is named by its archive; the name's
//!   model number is kept as a name's reading (`ngfxe_fw_census::named`).
//!
//! The kinds' own rules live in their modules: a WD2 core and a variant (`facts`, `software`: the phone's version is
//! the variant's `sw.txt`); a BB5 file, recorded as an inventory (`bb5`) with its plain parts read through its views
//! (`flash`), its security partitions never opened and nothing of a certificate recorded; a DCT-3 flash file
//! (`phoenix.fiasco`, or a raw image no reader recognises), assembled, identified and probed (`dct3`), and an
//! enciphered `crypted V` image recorded as such (`flash`).
//!
//! The per-unit areas are never read: a flash file holds none, and the probes read code and tables.
//!
//! This file holds the census's and the walk's records, the tests' helpers and the walk's construction; the rest,
//! beside `bb5`, `dct3` and [`list`]:
//!
//! | Part | What |
//! |---|---|
//! | `facts` | a flash container's own facts: its platform, its kind, its header's facts |
//! | `software` | the software images probed: an MCU image or a WD2 core, a variant's ROM, a Symbian image |
//! | `flash` | the images a walk lists: a flash container, an enciphered image, a BB5 file's parts, raw DCT-3 images |
//! | `manifest` | the package's manifest and the files it names as a separate DSP's image |
//! | `walk` | one node of the walk, and the walk finished into the census |

mod bb5;
mod dct3;
mod facts;
mod flash;
pub mod list;
mod manifest;
mod software;
mod walk;

use facts::{container_facts, kind_of, platform_of};
use software::{probe_software, probe_variant, symbian};

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ngfxe_fmt_dp::care::{ProductConfig, Vpl};
use ngfxe_fmt_dp::dct3::MarketIni;
use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::manifest::ProductTypeIni;
use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fmt_symbian::rofs::{self, RofsHeader};
use ngfxe_fmt_symbian::rom::RomHeader;
use ngfxe_fmt_symbian::romdir::{self, VMem};
use ngfxe_fw_census::named;
use ngfxe_fw_census::probe::{Image, arch, cp15, loadmap, probe_image, socnames};
use ngfxe_fw_census::record::{
    Bb5Code, CareFacts, ContainerFacts, DecryptFacts, DspProgram, Identity, ImageKind, ImageRecord, ImageRef,
    LadderStep, Locator, LockedMember, MAX_LOCKED_MEMBERS, PackageManifest, PackageOutcome, PackageRecord, PlainFacts,
    Platform, SpaceFacts, SymbianFacts, Unopened, bb5_security_partition, id4,
};
use ngfxe_fw_core::{Error, Limits, NodeId, OpCtx, Source, StatusCode};
use ngfxe_fw_kb::census::{Plain, Slot};

use crate::Session;
use crate::decrypt::{self, DecryptOpts};
use crate::package::last_segment;
use crate::phoenix::FlashFile;

/// How deep the walk descends.
const MAX_DEPTH: usize = 12;
/// The most nodes one package's walk visits.
const MAX_NODES: usize = 400_000;
/// The largest flash file read whole.
const MAX_IMAGE: u64 = 1 << 30;
/// The most ROM entries listed.
const MAX_ROM_ENTRIES: usize = 200_000;
/// The largest partition view of a BB5 file read whole.
const MAX_PART: u64 = 256 << 20;
/// The largest plain code partition of a BB5 file probed as a loader (the loaders are a few kilobytes to a few
/// hundred; the cellular software and the OS images are read by their own rules).
const MAX_LOADER: u64 = 2 << 20;
/// The file sub-types of a Care packing list the census keeps: the flash files and the content.
const FLASH_SUBTYPES: &[&str] = &[
    "Mcu",
    "Ppm",
    "Content",
    "MemoryCardContent",
    "Rofs",
    "Uda",
    "Language",
    "Core",
];
// The sizes between which a file no reader recognises is tried as a DCT-3 raw image, and how many per package.
const RAW_MIN: u64 = 64 << 10;
const RAW_MAX: u64 = 32 << 20;
const MAX_RAW: usize = 48;

/// What one package's census found.
#[derive(Clone, Debug)]
pub struct PackageCensus {
    /// The package's record.
    pub record: PackageRecord,
    /// The records of the images it carries that were not known before.
    pub images: Vec<ImageRecord>,
}

fn text(v: &[u8]) -> String {
    String::from_utf8_lossy(v).trim_end_matches('\0').to_owned()
}

/// The SHA-256 of a source, read in pieces.
///
/// # Errors
/// What reading it fails with.
pub fn digest_of(src: &Source) -> Result<[u8; 32], Error> {
    let mut h = ngfxe_digest::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let len = src.len();
    let mut at = 0u64;
    while at < len {
        let n = usize::try_from(len.saturating_sub(at)).map_or(buf.len(), |r| r.min(buf.len()));
        let piece = buf.get_mut(..n).unwrap_or_default();
        src.read_exact_at(at, piece)?;
        h.update(piece);
        at = at.saturating_add(n as u64);
    }
    Ok(h.finalize())
}

/// The platform a Symbian image's install stub names: `Series60v3.1.sis` → `Series60v3.1` (the stub of the UI
/// platform the image was built as; `Series80v…`, `Series90v…` alike).
fn platform_stub(lower_name: &str) -> Option<String> {
    let stem = lower_name.strip_suffix(".sis")?;
    let rest = stem.strip_prefix("series")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let version = rest.get(digits..)?.strip_prefix('v')?;
    let ok = (2..=3).contains(&digits)
        && !version.is_empty()
        && version.len() <= 6
        && version.bytes().all(|c| c.is_ascii_digit() || c == b'.');
    ok.then(|| format!("Series{}v{version}", rest.get(..digits).unwrap_or_default()))
}

/// The model a `model.txt` names: its text without a copyright notice before it (`(C) Nokia N96` → `N96`), when a
/// short name is left.
fn model_name(text: &str) -> Option<String> {
    let mut t = text.trim();
    for lead in ["(c)", "(C)", "©"] {
        t = t.strip_prefix(lead).unwrap_or(t).trim_start();
    }
    for lead in ["Nokia", "NOKIA", "nokia"] {
        t = t.strip_prefix(lead).unwrap_or(t).trim_start();
    }
    let ok = (2..=24).contains(&t.len())
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '.'))
        && !t.eq_ignore_ascii_case("nmp");
    ok.then(|| t.to_owned())
}

/// The identity a `sw.txt` spells (`V <version> | <date> | <designator> | …`, as [`symbian`] joins its lines). The
/// later S60 builds write the version without its `V `: such a line is taken when its first field is digits and
/// dots and its third names a designator.
fn sw_txt_identity(line: &str) -> Option<Identity> {
    let mut parts = line.split(" | ").map(str::trim);
    let first = parts.next()?;
    let date = parts.next().unwrap_or_default().to_owned();
    let product = parts.next().unwrap_or_default().to_owned();
    let version = match first.strip_prefix("V ") {
        Some(v) => v.trim().to_owned(),
        None => {
            let bare = first.contains('.')
                && first.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                && first.as_bytes().first().is_some_and(u8::is_ascii_digit);
            if !bare || ngfxe_fw_kb::designators(&product).is_empty() {
                return None;
            }
            first.to_owned()
        }
    };
    if version.is_empty() {
        return None;
    }
    Some(Identity {
        source: "sw.txt".to_owned(),
        version,
        date,
        designators: ngfxe_fw_kb::designators(&product)
            .iter()
            .map(|d| d.as_str().to_owned())
            .collect(),
        product,
        models: Vec::new(),
    })
}

/// A version file's identity found in `bytes` by its form: UTF-16 `V `, then text whose lines (ended by the two
/// characters `\n`) are a version, a date and a field that names a designator.
fn utf16_identity(bytes: &[u8]) -> Option<Identity> {
    let mut at = 0usize;
    while let Some(pos) = bytes
        .get(at..)
        .and_then(|rest| rest.windows(4).position(|w| w == [b'V', 0, b' ', 0]))
    {
        let start = at.saturating_add(pos);
        let text: String = bytes
            .get(start..)
            .unwrap_or_default()
            .chunks_exact(2)
            .take(96)
            .map_while(|u| match u {
                [c, 0] if c.is_ascii_graphic() || *c == b' ' => Some(char::from(*c)),
                _ => None,
            })
            .collect();
        let line = text.replace("\\n", " | ");
        if let Some(id) = sw_txt_identity(&line)
            && !id.designators.is_empty()
            && id.version.contains('.')
            && id.version.bytes().any(|c| c.is_ascii_digit())
        {
            return Some(id);
        }
        at = start.saturating_add(2);
    }
    None
}

/// The record of the flash file `bytes` named `name`, of format `format`; `deep` runs the decryption and the probes
/// of a software image.
fn image_record(name: &str, format: &str, bytes: Vec<u8>, key: String, deep: bool, limits: &Limits) -> ImageRecord {
    let size = bytes.len() as u64;
    let c = match FlashFile::parse(bytes, limits) {
        Ok(c) => c,
        Err(_) => return ImageRecord::new(key, size, name.to_owned(), ImageKind::Other, Platform::Unknown),
    };
    let facts = container_facts(&c, format);
    let kind = kind_of(&c);
    let platform = platform_of(facts.c2.as_deref(), c.model.role);
    let mut r = ImageRecord::new(key, size, name.to_owned(), kind, platform);
    r.container = Some(facts);
    // a BB5 file: its structure as an inventory, its kind by what it holds; its plain parts are the walk's to
    // read through the container's views (`Walk::bb5_parts`)
    if let Some(b) = ngfxe_fmt_phoenix::bb5::analyse(&c.model, &c.bytes) {
        r.kind = bb5::kind(&b);
        r.platform = Platform::Bb5;
        r.bb5 = Some(Box::new(bb5::facts(&c, &b)));
        return r;
    }
    if deep && kind.is_software() {
        probe_software(&c, &mut r);
    }
    if deep && kind == ImageKind::Variant {
        probe_variant(&c, &mut r);
    }
    r
}

/// Whether the file name `name` fits the manifest's template `template` (both lower case): equal, or the template's
/// text before and after its `?` (the id a product code fills in) at the name's ends. A template with fewer than three
/// literal characters names nothing by itself.
fn template_matches(template: &str, name: &str) -> bool {
    let literal = template.chars().filter(|c| *c != '?').count();
    if literal < 3 {
        return false;
    }
    match template.split_once('?') {
        None => template == name,
        Some((head, tail)) => {
            let tail = tail.trim_start_matches('?');
            name.len() >= head.len().saturating_add(tail.len()) && name.starts_with(head) && name.ends_with(tail)
        }
    }
}

/// One package's walk: what it has gathered so far.
struct Walk<'a> {
    s: &'a Session,
    ctx: &'a OpCtx<'a>,
    record: PackageRecord,
    images: Vec<ImageRecord>,
    manifest: PackageManifest,
    /// The files no reader recognises: a manifest may name one as a separate DSP's image.
    leaves: Vec<(String, NodeId)>,
    /// Members that could hold a payload and could not be opened: they make the package partial.
    blocked: usize,
    /// Whether any container opened to members.
    opened_any: bool,
    /// Whether a Phoenix container of the DCT-4 era or later was read: such a package holds no DCT-3 raw image.
    modern: bool,
    /// The packing lists read so far.
    care: CareFacts,
    /// The product codes the packing lists name.
    care_codes: BTreeSet<String>,
    /// The files the packing lists name, lower case, each with its sub-type.
    care_files: BTreeMap<String, String>,
}

impl Walk<'_> {
    fn unopened(&mut self, name: String, why: String, blocks: bool) {
        self.record.unopened.push(Unopened { name, why });
        if blocks {
            self.blocked = self.blocked.saturating_add(1);
        }
    }

    /// Lists the image `r` in the package's record, and keeps its record unless it was `seen` before.
    fn list(&mut self, r: ImageRecord, seen: bool) {
        self.record.images.push(ImageRef {
            key: r.key.clone(),
            name: r.name.clone(),
            kind: r.kind,
            size: r.size,
        });
        if !seen {
            self.images.push(r);
        }
    }
}

/// The census of the package at `root` of `s`, which sits at `locator`.
///
/// `known` is asked once per image with the image's key: `true` when a record of it exists already (or another
/// worker has claimed it), in which case the image is listed in the package's record and not probed again.
pub fn package(
    s: &Session,
    root: NodeId,
    locator: Locator,
    known: &mut dyn FnMut(&str) -> bool,
    ctx: &OpCtx<'_>,
) -> PackageCensus {
    let mut w = Walk {
        s,
        ctx,
        record: PackageRecord::new(String::new(), locator, PackageOutcome::Failed),
        images: Vec::new(),
        manifest: PackageManifest::default(),
        leaves: Vec::new(),
        blocked: 0,
        opened_any: false,
        modern: false,
        care: CareFacts::default(),
        care_codes: BTreeSet::new(),
        care_files: BTreeMap::new(),
    };
    let fail = |mut record: PackageRecord, why: String| {
        record.error = Some(why);
        PackageCensus {
            record,
            images: Vec::new(),
        }
    };
    let src = match s.node(root).map(|n| n.source.clone()) {
        Ok(Some(src)) => src,
        Ok(None) => return fail(w.record, "not a file".to_owned()),
        Err(e) => return fail(w.record, e.to_string()),
    };
    w.record.key = match digest_of(&src) {
        Ok(d) => ngfxe_digest::Hex(&d).to_string(),
        Err(e) => return fail(w.record, format!("cannot be read: {e}")),
    };
    w.record.format = s
        .interpretation(root, ctx)
        .ok()
        .flatten()
        .map(|c| c.format.as_str().to_owned());
    let mut q = VecDeque::from([(root, 0usize)]);
    let mut visited = 0usize;
    while let Some((n, depth)) = q.pop_front() {
        visited = visited.saturating_add(1);
        if visited > MAX_NODES {
            w.unopened(String::new(), format!("the walk stopped at {MAX_NODES} nodes"), true);
            break;
        }
        match w.visit(n, depth, known) {
            Ok(kids) => q.extend(kids.into_iter().map(|k| (k, depth.saturating_add(1)))),
            Err(e) => return fail(w.record, e.to_string()),
        }
    }
    w.aux_dsp_files(known);
    w.raw_images(known);
    w.finish()
}

#[cfg(test)]
mod tests {
    use ngfxe_bytes::Memory;
    use ngfxe_fw_census::record::{ImageKind, Locator, Platform};
    use ngfxe_fw_core::ctx::DefaultCtx;

    use super::{Limits, digest_of, image_record, package, sw_txt_identity, template_matches, utf16_identity};
    use crate::{Config, HostServices, Session};

    #[test]
    fn a_file_no_reader_knows_is_a_failed_package_with_its_key() {
        let s = Session::new(Config::default(), HostServices::default()).unwrap();
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let n = s
            .open_source(Memory::source(b"not a package".to_vec()), "x.bin", &ctx)
            .unwrap();
        let loc = Locator {
            archive: "x.bin".to_owned(),
            member: String::new(),
            size: 13,
            root: String::new(),
        };
        let c = package(&s, n, loc, &mut |_| false, &ctx);
        assert_eq!(c.record.outcome.name(), "failed");
        assert_eq!(c.record.error.as_deref(), Some("no reader recognises it"));
        assert_eq!(c.record.key, ngfxe_digest::sha256_hex(b"not a package").to_string());
        assert!(c.images.is_empty() && c.record.images.is_empty());
        assert_eq!(
            digest_of(&Memory::source(vec![7u8; 3 << 20])).unwrap(),
            ngfxe_digest::sha256(&vec![7u8; 3 << 20]),
            "the pieces hash as the whole"
        );
    }

    #[test]
    fn bytes_that_are_no_container_are_an_image_of_no_kind() {
        let r = image_record(
            "x.fls",
            "phoenix.a2",
            vec![0xA2, 0, 0, 0],
            "k".repeat(64),
            true,
            &Limits::desktop(),
        );
        assert_eq!((r.kind, r.platform), (ImageKind::Other, Platform::Unknown));
        assert!(r.container.is_none() && r.decrypt.is_none());
    }

    #[test]
    fn a_version_file_gives_version_date_and_designators() {
        let id = sw_txt_identity("V 7.0642.0 | 10-11-06 | RH-904 | (c)NMP").unwrap();
        assert_eq!(
            (id.version.as_str(), id.date.as_str(), id.product.as_str()),
            ("7.0642.0", "10-11-06", "RH-904")
        );
        assert_eq!(
            (id.source.as_str(), id.designators.as_slice()),
            ("sw.txt", &["RH-904".to_owned()][..])
        );
        assert!(sw_txt_identity("7.0642.0 | 10-11-06").is_none());
        // the later builds' form: no `V `, and then the designator must be there
        let bare = sw_txt_identity("10.065 | 22-08-08 | RM-904 | (C) Nokia").unwrap();
        assert_eq!(
            (bare.version.as_str(), bare.date.as_str(), bare.designators.as_slice()),
            ("10.065", "22-08-08", &["RM-904".to_owned()][..])
        );
        assert!(sw_txt_identity("hello.world | 22-08-08 | RM-904").is_none());
        assert!(sw_txt_identity("V  | 10-11-06").is_none());
    }

    #[test]
    fn a_version_file_is_found_in_data_by_its_form() {
        let utf16 = |t: &str| -> Vec<u8> { t.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut data = vec![0x41u8; 0x400];
        data.extend(utf16("V x\\nnot a version"));
        data.extend([0xFFu8; 6]);
        data.extend(utf16("V 4.03\\n26-11-2003\\nNEM-900\\n(c)NMP"));
        data.extend([0u8; 64]);
        let id = utf16_identity(&data).unwrap();
        assert_eq!(
            (id.version.as_str(), id.date.as_str(), id.product.as_str()),
            ("4.03", "26-11-2003", "NEM-900")
        );
        assert_eq!(id.designators, ["NEM-900"]);
        assert!(
            utf16_identity(&utf16("V 1.0\\n01-01-01\\nhello")).is_none(),
            "no designator named"
        );
        assert!(utf16_identity(&[0u8; 256]).is_none());
    }

    #[test]
    fn a_model_file_gives_a_name_without_its_notice() {
        assert_eq!(super::model_name("(C) Nokia N99").as_deref(), Some("N99"));
        assert_eq!(super::model_name("N99").as_deref(), Some("N99"));
        assert_eq!(super::model_name("(c) Nokia"), None);
        assert_eq!(super::model_name("(C) NMP"), None);
        assert_eq!(super::model_name("a | b"), None);
    }

    #[test]
    fn a_stub_names_the_platform_it_was_built_as() {
        assert_eq!(
            super::platform_stub("series60v3.1.sis").as_deref(),
            Some("Series60v3.1")
        );
        assert_eq!(
            super::platform_stub("series80v2.0.sis").as_deref(),
            Some("Series80v2.0")
        );
        assert_eq!(super::platform_stub("series60v.sis"), None);
        assert_eq!(super::platform_stub("series60.sis"), None);
        assert_eq!(super::platform_stub("other.sis"), None);
    }

    #[test]
    fn a_manifests_template_names_its_file() {
        assert!(template_matches("e403a400h450.usb", "e403a400h450.usb"));
        assert!(!template_matches("e403a400h450.usb", "e403a400h451.usb"));
        assert!(template_matches("nhl901_adsp_?.bin", "nhl901_adsp_0412.bin"));
        assert!(!template_matches("nhl901_adsp_?.bin", "nhl901_cmt_0412.bin"));
        assert!(!template_matches("?", "anything.bin") && !template_matches("?.x", "a.x"));
    }
}
