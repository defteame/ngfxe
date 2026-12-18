// SPDX-License-Identifier: MPL-2.0

//! A package's variants: its product-code files read in one walk, each row resolved to its files as Phoenix's resolver
//! names them ([`super::flash_set`]'s, `ngfxe-fmt-dp`'s `resolve`), and the rows that lay the same files (main image,
//! language pack, content pack) kept as one entry ([`PackageVariant`]). Each distinct pack is opened once: a language
//! pack for its letter and languages, a content pack for its count of files. A pack its build keeps enciphered is read
//! with the entry's main image, decrypted once and only for such a pack ([`window::window_of`]).
//!
//! - An entry is what a person chooses: the 81 product codes of `RH-20`'s 06.34 package make 42 entries \[C:run\]; the
//!   replacement-unit rows, and an operator's row that lays a retail entry's files, fold into it. An entry is known by
//!   its lowest product code ([`PackageVariant::code`], the die id's code) and that code's group, the retail group's in
//!   every entry that holds one (`Euro E`, not the operator's row beside it).
//! - The code of zeros is no phone's: a package may hold one for the bench (`RM-4`'s 08.11, `WorstCase`). It is no row.
//! - A language pack no product code names (06.34's `I`, `O` and `X`) is an entry of its own, by its letter (`code`
//!   absent, no rows): the package's product-type file names its files by a letter as it names a code's
//!   (`VariantSelector::Letter`), with the content pack of the same letter. A file the letter's template names that
//!   does not read as a language pack is none (`RM-37`'s main image `rm-3703.100` matches `rm-3703.10?` with `0`); a
//!   type file that names its packs by the whole file name (`?`, `RM-37`'s 04.40) offers none by letter.
//! - A package that names its main image per product code (`RM-37`'s 04.40) gives each entry its own main image and
//!   version.
//! - The files lie at the top of the installation set (with a `.dpc`'s members there) or, for files unpacked into a
//!   folder or an archive of one, in the folder of the product-type file ([`super::beside`]).
//!
//! Nothing here chooses: the product's reference variant (the default) is the catalogue's
//! (`Product.reference_variant`), which the factory marks.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::manifest::{ProductCodeIni, ProductTypeIni, is_code_file_name, product_type_file_name};
use ngfxe_fmt_dp::resolve::{
    FlashSet, Folder, MissingReason, TargetOutcome, VariantSelector, product_relative, resolve,
};
use ngfxe_fmt_ppm::fman;
use ngfxe_fmt_ppm::model::Ppm;
use ngfxe_fw_core::{Error, Limits, NodeId, OpCtx};
use ngfxe_fw_proto::identify::LanguageFacts;

use super::{beside, bytes, last_segment, top_level};
use crate::Session;
use crate::decrypt::{DataCipher, DecryptOpts, checksum_closes, decrypt_file};
use crate::phoenix::FlashFile;
use crate::window;

/// One row of a package's table: a product code and the group its file names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantRow {
    /// The product code (`"0510960"`).
    pub code: String,
    /// Its group: `[ProductInfo] Description` (`"Euro E"`, `"Country Variant Finland"`, an operator's name).
    pub group: Option<String>,
}

/// One entry of a package's variants: the rows that lay the same files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageVariant {
    /// The entry's lowest product code, its id among the package's variants; `None` for a pack no product code names,
    /// offered by its letter.
    pub code: Option<String>,
    /// Its rows, by product code ascending.
    pub rows: Vec<VariantRow>,
    /// The main image's flash file.
    pub mcu: Option<String>,
    /// The main image's version: the product-type file's, else the product code's own (`[Flashing]
    /// ImageFileVersion`).
    pub version: Option<String>,
    /// The solid archive the main image lies in (`flashfiles.dpc`), where it lies in one.
    pub container: Option<String>,
    /// The language pack's flash file.
    pub ppm: Option<String>,
    /// The content pack's flash file; `None` for a package that flashes none, or that lacks the entry's
    /// ([`PackageVariant::complete`] tells them apart).
    pub content: Option<String>,
    /// The NAI file (`NaiFile1`, a Series 30 package's), where the package names one for the entry's first row.
    pub nai: Option<String>,
    /// The language pack's letter, as its header spells it (`E`).
    pub letter: Option<String>,
    /// The language pack's languages, in its order (the phone's language list's).
    pub languages: Vec<LanguageFacts>,
    /// The content pack's files.
    pub content_files: Option<u64>,
    /// Whether the package holds every file the entry flashes, its main image among them, and each pack it flashes
    /// reads as a window.
    pub complete: bool,
}

impl PackageVariant {
    /// The group the entry is known by: its lowest product code's (`"Euro E"`); `None` for a pack no code names.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        self.rows.first().and_then(|r| r.group.as_deref())
    }

    /// Its product codes, ascending.
    pub fn codes(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().map(|r| r.code.as_str())
    }
}

/// The files a package's table resolves against: the installation set's top level, or the folder of its product-type
/// file, with the members of each solid `.dpc` among them.
pub(super) struct Files {
    /// The folder's own files.
    pub top: Vec<(String, NodeId)>,
    /// Every file: the folder's, then each `.dpc`'s members.
    pub all: Vec<(String, NodeId, Option<String>)>,
}

impl Files {
    /// The files of `root`'s package whose product-type file is `type_file`.
    pub(super) fn of(s: &Session, root: NodeId, type_file: &str, ctx: &OpCtx<'_>) -> Result<Files, Error> {
        let top = top_level(s, root, ctx)?;
        if top.is_empty() {
            return Files::over(s, beside(s, root, type_file, ctx)?, ctx);
        }
        Files::over(s, top, ctx)
    }

    /// The files of the folder `top` and the members of each `.dpc` among them.
    pub(super) fn over(s: &Session, top: Vec<(String, NodeId)>, ctx: &OpCtx<'_>) -> Result<Files, Error> {
        let mut all: Vec<(String, NodeId, Option<String>)> = top.iter().map(|(n, k)| (n.clone(), *k, None)).collect();
        for (n, k) in &top {
            if n.len() > 4
                && n.get(n.len().saturating_sub(4)..)
                    .is_some_and(|x| x.eq_ignore_ascii_case(".dpc"))
            {
                for m in s.children(*k, ctx)?.iter() {
                    let path = s.path_of(*m)?;
                    all.push((last_segment(path.as_str()).to_owned(), *m, Some(n.clone())));
                }
            }
        }
        Ok(Files { top, all })
    }

    /// The folder's file named `want` (ASCII case-insensitive).
    pub(super) fn named(&self, want: &str) -> Option<NodeId> {
        self.top
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(want))
            .map(|(_, k)| *k)
    }

    /// Any file named `want`, a `.dpc`'s member too, and the `.dpc` it lies in.
    pub(super) fn member(&self, want: &str) -> Option<(NodeId, Option<&str>)> {
        self.all
            .iter()
            .find(|(n, _, _)| n.eq_ignore_ascii_case(want))
            .map(|(_, k, dpc)| (*k, dpc.as_deref()))
    }

    /// The resolver's folder: every file's name.
    pub(super) fn folder(&self) -> Folder {
        Folder::new(self.all.iter().map(|(n, _, _)| n.clone()))
    }
}

/// The ids a template with one `?` (`rh2040_06.34?`) takes among `names`: the part each matching name puts in its
/// place, letters and digits only (so `rh2040_06.34.ucp_g` is not `rh2040_06.34?`'s), lower-cased, distinct.
fn template_ids<'a>(template: &str, names: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    let rel = product_relative(template).to_ascii_lowercase();
    let Some((pre, post)) = rel.split_once('?').filter(|(_, post)| !post.contains('?')) else {
        return BTreeSet::new();
    };
    names
        .filter_map(|n| {
            let n = n.to_ascii_lowercase();
            let id = n.strip_prefix(pre)?.strip_suffix(post)?.to_owned();
            (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(id)
        })
        .collect()
}

/// What a pack's file says of itself, read once.
#[derive(Clone, Default)]
struct PackRead {
    window: bool,
    letter: Option<String>,
    languages: Vec<LanguageFacts>,
    files: Option<u64>,
}

/// What the build of the main image `name` reads its data files with: the image's flash file decrypted, its checksum
/// closing.
fn data_cipher(s: &Session, files: &Files, name: &str, limits: &Limits) -> Option<DataCipher> {
    let (node, _) = files.member(name)?;
    let file = FlashFile::parse(bytes(s, node).ok()?, limits).ok()?;
    let d = decrypt_file(&file, &DecryptOpts::default()).ok()?;
    checksum_closes(&d.report).then(|| d.data_cipher()).flatten()
}

/// A pack's file read as a window (its Phoenix container flattened, [`window::window_of`]); `cipher` is its build's.
fn read_pack(
    s: &Session,
    files: &Files,
    name: &str,
    limits: &Limits,
    cipher: impl FnOnce() -> Option<DataCipher>,
) -> PackRead {
    let Some((node, _)) = files.member(name) else {
        return PackRead::default();
    };
    let Some(w) = bytes(s, node)
        .ok()
        .and_then(|b| window::window_of(b, limits, cipher).ok())
    else {
        return PackRead::default();
    };
    let Ok(p) = Ppm::parse(&w.bytes) else {
        return PackRead::default();
    };
    if p.header.is_ucp() {
        PackRead {
            window: true,
            files: Some(fman::entries(&p, &w.bytes).iter().filter(|e| !e.is_folder()).count() as u64),
            ..PackRead::default()
        }
    } else {
        let letter = p.header.letter_text();
        PackRead {
            window: true,
            letter: (!letter.is_empty()).then_some(letter),
            languages: window::languages(&p),
            files: None,
        }
    }
}

/// The product code no phone has: a package's own stand-in for the bench.
const NO_CODE: &str = "0000000";

/// The key an entry is kept by: the files it lays.
type Key = (Option<String>, Option<String>, Option<String>);

/// An entry as the walk builds it.
struct Building {
    rows: Vec<VariantRow>,
    version: Option<String>,
    complete: bool,
    nai: Option<String>,
}

/// The NAI file a flash set names, where its folder holds it.
fn nai_of(set: &FlashSet) -> Option<String> {
    set.nai.as_ref().and_then(|t| t.file.clone())
}

/// The variants of `root`'s package for the product `designator` (`"RH-20"`: its product-type file's name). Entries
/// with product codes first, by their lowest code; then the packs no code names, by letter.
///
/// # Errors
/// [`Error::NotFound`] when the package holds no product-type file of the designator; what walking or reading the
/// package fails with.
pub fn variants(s: &Session, root: NodeId, designator: &str, ctx: &OpCtx<'_>) -> Result<Vec<PackageVariant>, Error> {
    let type_file = product_type_file_name(designator);
    let files = Files::of(s, root, &type_file, ctx)?;
    let type_ini = files.named(&type_file).ok_or(Error::NotFound)?;
    let t = ProductTypeIni::from_ini(&Ini::parse(&bytes(s, type_ini)?)).ok_or(Error::NotFound)?;
    let folder = files.folder();
    let key = |set: &FlashSet| -> Key { (set.mcu.file.clone(), set.ppm.file.clone(), set.content.file.clone()) };

    // the rows: every product-code file of this product, resolved
    let mut entries: BTreeMap<Key, Building> = BTreeMap::new();
    let mut codes: Vec<(&str, NodeId)> = files
        .top
        .iter()
        .filter(|(n, _)| is_code_file_name(n))
        .filter_map(|(n, k)| n.get(..7).map(|c| (c, *k)))
        .filter(|(code, _)| *code != NO_CODE)
        .collect();
    codes.sort_unstable();
    for (code, node) in codes {
        let Some(v) = ProductCodeIni::from_ini(&Ini::parse(&bytes(s, node)?)) else {
            continue;
        };
        let set = resolve(&t, Some(&v), &VariantSelector::Code(code.to_owned()), &folder);
        // a code of another product the package also serves is not this product's row
        if set.mcu.outcome == TargetOutcome::Missing(MissingReason::CodeNotForType) {
            continue;
        }
        let complete = set.complete() && set.mcu.file.is_some();
        let e = entries.entry(key(&set)).or_insert_with(|| Building {
            rows: Vec::new(),
            version: v.image_file_version.clone().or_else(|| t.image_file_version.clone()),
            complete,
            nai: nai_of(&set),
        });
        e.complete &= complete;
        e.rows.push(VariantRow {
            code: code.to_owned(),
            group: v.description.clone(),
        });
    }

    // the language packs no code names: by letter, the content pack of the same letter with each
    let named: BTreeSet<String> = entries
        .keys()
        .filter_map(|(_, ppm, _)| ppm.as_deref().map(str::to_ascii_lowercase))
        .collect();
    let letters = t
        .pack_template()
        .map(|tpl| template_ids(&tpl, files.all.iter().map(|(n, _, _)| n.as_str())))
        .unwrap_or_default();
    let mut by_letter: Vec<(Key, Building)> = Vec::new();
    for l in letters {
        let set = resolve(&t, None, &VariantSelector::Letter(l), &folder);
        let k = key(&set);
        if k.1.as_deref().is_none_or(|p| named.contains(&p.to_ascii_lowercase())) || entries.contains_key(&k) {
            continue;
        }
        let complete = set.complete() && set.mcu.file.is_some();
        by_letter.push((
            k,
            Building {
                rows: Vec::new(),
                version: t.image_file_version.clone(),
                complete,
                nai: nai_of(&set),
            },
        ));
    }

    // each distinct pack read once, and each main image an enciphered pack needs
    let mut packs: BTreeMap<String, PackRead> = BTreeMap::new();
    let mut ciphers: BTreeMap<String, Option<DataCipher>> = BTreeMap::new();
    let mut read = |name: &Option<String>, mcu: &Option<String>| -> PackRead {
        let Some(n) = name else {
            return PackRead::default();
        };
        let cipher = || {
            let m = mcu.as_deref()?;
            ciphers
                .entry(m.to_ascii_lowercase())
                .or_insert_with(|| data_cipher(s, &files, m, ctx.limits))
                .clone()
        };
        packs
            .entry(n.to_ascii_lowercase())
            .or_insert_with(|| read_pack(s, &files, n, ctx.limits, cipher))
            .clone()
    };
    let mut out: Vec<PackageVariant> = Vec::new();
    let mut coded: Vec<(Key, Building)> = entries.into_iter().collect();
    coded.sort_by(|a, b| {
        a.1.rows
            .first()
            .map(|r| &r.code)
            .cmp(&b.1.rows.first().map(|r| &r.code))
    });
    let coded_len = coded.len();
    for (i, ((mcu, ppm, content), b)) in coded.into_iter().chain(by_letter).enumerate() {
        let lang = read(&ppm, &mcu);
        // a file the letter's template names that is no language pack: no pack, no entry (what a file is, is read from
        // its bytes)
        if i >= coded_len && lang.letter.is_none() {
            continue;
        }
        let cont = read(&content, &mcu);
        let container = mcu
            .as_deref()
            .and_then(|m| files.member(m))
            .and_then(|(_, dpc)| dpc.map(str::to_owned));
        out.push(PackageVariant {
            code: b.rows.first().map(|r| r.code.clone()),
            // an entry complete without a content is a package's that flashes none
            complete: b.complete && lang.window && (content.is_none() || cont.window),
            rows: b.rows,
            mcu,
            version: b.version,
            container,
            ppm,
            content,
            nai: b.nai,
            letter: lang.letter,
            languages: lang.languages,
            content_files: cont.files,
        });
    }
    Ok(out)
}
