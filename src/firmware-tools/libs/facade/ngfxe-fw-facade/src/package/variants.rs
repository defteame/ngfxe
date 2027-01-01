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
//! - A package may hold another version's files beside those its product-type file names (the 1600's 28.10: 06.46 beside
//!   06.41, whole \[C:fw\]). That file's names carry its version, so another main image under such a name is read by the
//!   same file with its own version in each name ([`other_versions`]).
//! - A package that names its main image per product code (`RM-37`'s 04.40) gives each entry its own main image and
//!   version.
//! - The files lie at the top of the installation set (with a `.dpc`'s members there) or, for files unpacked into a
//!   folder or an archive of one, in the folder of the product-type file ([`super::beside`]).
//! - A WD2 package (the 7610's): each product code names its core (`[Flashing] ImageFile`, `ImageFileVersion`) and its
//!   variant by the variant's whole file name (`[ProductInfo] PpmId`; the type file's `PPMFile=?`, its `ImageFile`
//!   empty), and there is no content pack (the type file names no `ContentFile`) \[C:fw: the RH-51 packages' INI
//!   files\]. The variant is no language pack but an EKA1 extension ROM ([`crate::wd2`]): its id is its `lang.txt`'s
//!   ([`PackageVariant::pack_id`]), its languages its resources' `.rNN` suffixes (Symbian's `TLanguage` codes, a language's
//!   name here its number), and it has no letter. Such an entry is complete when the package holds its core and its variant
//!   reads as an extension ROM, with no content named. One package may hold several cores, each under its own codes
//!   ([`main_images`]).
//! - A phone with an application engine (the 9500's package): each product code names the engine's files whole
//!   (`[ProductInfo] AdspSwId`, `AdspCpId`, `AdspCp2Id`), and no language pack or content beside them, since the engine's
//!   variant is one of those files. Such an entry is complete when the package holds its main image and each of them; it
//!   has no letter and no languages here.
//!
//! Nothing here chooses: the product's reference variant (the default) is the catalogue's
//! (`Product.reference_variant`), which the factory marks.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::manifest::{ProductCodeIni, ProductTypeIni, is_code_file_name, product_type_file_name};
use ngfxe_fmt_dp::resolve::{
    FlashSet, Folder, MissingReason, Target, TargetOutcome, VariantSelector, product_relative, resolve,
};
use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fmt_ppm::fman;
use ngfxe_fmt_ppm::model::Ppm;
use ngfxe_fw_core::{Error, Limits, NodeId, OpCtx};
use ngfxe_fw_kb::languages::pack_language;
use ngfxe_fw_proto::identify::LanguageFacts;

use super::{WithoutTypeFile, beside, bytes, in_product_folder, is_dpc, last_segment, top_level};
use crate::Session;
use crate::decrypt::{DataCipher, DecryptOpts, checksum_closes, decrypt_file};
use crate::phoenix::FlashFile;
use crate::{wd2, window};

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
    /// The application engine's core, where the phone has an engine whose files the entry names ([`super::Pool`]): its
    /// variant is then [`PackageVariant::ppm`], its user disk [`PackageVariant::content`].
    pub core: Option<String>,
    /// The language pack's flash file (a WD2 variant's: the variant itself).
    pub ppm: Option<String>,
    /// The content pack's flash file; `None` for a package that flashes none, or that lacks the entry's
    /// ([`PackageVariant::complete`] tells them apart).
    pub content: Option<String>,
    /// The NAI file (`NaiFile1`, a Series 30 package's), where the package names one for the entry's first row.
    pub nai: Option<String>,
    /// The language pack's letter, as its header spells it (`E`); none for a WD2 variant.
    pub letter: Option<String>,
    /// The language pack's own id where it states one: a WD2 variant's `lang.txt` (`26`).
    pub pack_id: Option<String>,
    /// The language pack's languages, in its order (the phone's language list's); a WD2 variant's by their `TLanguage`
    /// codes, ascending (name `01`, id 1).
    pub languages: Vec<LanguageFacts>,
    /// The content pack's files.
    pub content_files: Option<u64>,
    /// Whether the package holds every file the entry flashes, its main image among them, and each pack it flashes
    /// reads as a window; a WD2 entry's variant reads as an extension ROM, with no content pack named; an application
    /// engine's files are there, with no pack named.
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
    /// The files of `root`'s package for the product `designator`: the installation set's top level, or, where `root`
    /// holds none (files unpacked into a folder, or the folder of a set that keeps the product's files apart, as the
    /// 7610's keeps them in `RH-51/`, read at that folder), the product's folder
    /// ([`super::product_folder_or`]).
    pub(super) fn of(
        s: &Session,
        root: NodeId,
        designator: &str,
        without: WithoutTypeFile,
        ctx: &OpCtx<'_>,
    ) -> Result<Files, Error> {
        let top = top_level(s, root, ctx)?;
        if top.is_empty() {
            return Files::over(s, in_product_folder(s, root, designator, without, ctx)?, ctx);
        }
        Files::over(s, top, ctx)
    }

    /// The files of the folder `top` and the members of each `.dpc` among them.
    pub(super) fn over(s: &Session, top: Vec<(String, NodeId)>, ctx: &OpCtx<'_>) -> Result<Files, Error> {
        let mut all: Vec<(String, NodeId, Option<String>)> = top.iter().map(|(n, k)| (n.clone(), *k, None)).collect();
        for (n, k) in &top {
            if is_dpc(n) {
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

    /// The settings file named `want` (the product type's, a product code's): the folder's own, else a `.dpc`'s member
    /// (the 3100's 05.91 keeps its type's there, the 6020's 04.80 its codes' too).
    pub(super) fn settings(&self, want: &str) -> Option<NodeId> {
        self.named(want).or_else(|| self.member(want).map(|(k, _)| k))
    }

    /// The product codes' files, `(code, node)` by code ascending: the folder's own, else the `.dpc`'s members; the
    /// code of zeros left out.
    fn codes(&self) -> Vec<(&str, NodeId)> {
        let named = |own: bool| {
            let files = self.all.iter().filter(move |(_, _, dpc)| dpc.is_none() == own);
            files
                .filter(|(n, _, _)| is_code_file_name(n))
                .filter_map(|(n, k, _)| n.get(..7).map(|c| (c, *k)))
                .filter(|(code, _)| *code != NO_CODE)
        };
        let mut out: Vec<(&str, NodeId)> = named(true).collect();
        if out.is_empty() {
            out = named(false).collect();
        }
        out.sort_unstable();
        out
    }

    /// Whether a product code's file is among them.
    pub(super) fn has_codes(&self) -> bool {
        !self.codes().is_empty()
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
    /// A content image: a content laid at its own address, no window (the 3220's, the 6020's).
    image: bool,
    /// A WD2 variant: an EKA1 extension ROM, read by its tree.
    extension: bool,
    letter: Option<String>,
    id: Option<String>,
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

/// A language as a WD2 variant's resources name it: its `TLanguage` code, two digits at least (`01`, `157`), with the
/// kb's names for it.
pub(crate) fn symbian_language(code: u16) -> LanguageFacts {
    let name = format!("{code:02}");
    let row = pack_language(&name);
    LanguageFacts {
        id: u32::from(code),
        tag: row.map(|r| r.tag.to_owned()),
        english: row.map(|r| r.english.to_owned()),
        own: row.map(|r| r.own.to_owned()),
        name,
    }
}

/// A pack's file read as a window (its Phoenix container flattened, [`window::of_pack`]; `cipher` is its build's), or,
/// a WD2 variant, as an extension ROM ([`wd2::variant_facts`]).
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
    let Ok(b) = bytes(s, node) else {
        return PackRead::default();
    };
    // a WD2 variant is no window: its space runs from flash 0 to its extension ROM in chip select 1, read by its tree
    let w = if window::is_window(&b) {
        window::window_of(b, limits, cipher)
    } else {
        match FlashFile::parse(b, limits) {
            Ok(f) if f.model.role == FlashContent::McuWd2 => {
                return match wd2::variant_facts(&f) {
                    Ok(Some(v)) => PackRead {
                        extension: true,
                        id: v.id,
                        languages: v.languages.into_iter().map(symbian_language).collect(),
                        ..PackRead::default()
                    },
                    _ => PackRead::default(),
                };
            }
            Ok(f) if crate::set::is_content_image(f.model.role) => {
                return PackRead {
                    image: true,
                    ..PackRead::default()
                };
            }
            Ok(f) => window::of_pack(f, limits, cipher),
            Err(_) => return PackRead::default(),
        }
    };
    let Ok(w) = w else {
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
            ..PackRead::default()
        }
    }
}

/// The product code no phone has: a package's own stand-in for the bench.
pub(super) const NO_CODE: &str = "0000000";

/// The key an entry is kept by: the files it lays, an application engine's last ([`engine_of`]).
type Key = (Option<String>, Option<String>, Option<String>, Vec<String>);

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

/// The application engine's files a flash set names where it names no pack beside them: the phone's language and content
/// are the engine's. Empty for every other package's.
fn engine_of(set: &FlashSet) -> Vec<String> {
    if set.ppm.expected.is_some() || set.content.expected.is_some() {
        return Vec::new();
    }
    set.adsp.iter().filter_map(|t| t.expected.clone()).collect()
}

/// Whether the package holds the main image and each file `set` names: an application engine's where it names no pack.
fn is_whole(set: &FlashSet) -> bool {
    let rest = if engine_of(set).is_empty() {
        set.complete()
    } else {
        set.adsp.iter().all(Target::satisfied)
    };
    rest && set.mcu.file.is_some()
}

/// A product's table as its settings files give it, no flash file opened.
struct Table {
    /// The files it resolves against.
    files: Files,
    /// Each version's rows: the product-type file's own first, then those of the other ones the package holds.
    versions: Vec<VersionRows>,
}

/// The rows of one version of a product's table.
struct VersionRows {
    /// The product-type file, as it reads for the version.
    product_type: ProductTypeIni,
    /// Each product code of this product, ascending, with its file and what that lays.
    codes: Vec<(String, ProductCodeIni, FlashSet)>,
}

/// Where `name` carries a version as a flash file's name does (`06.41` in `rh64_06.410`): the offset of its five bytes.
fn version_at(name: &str) -> Option<usize> {
    name.as_bytes().windows(5).position(|w| {
        let digit = |i: usize| w.get(i).is_some_and(u8::is_ascii_digit);
        digit(0) && digit(1) && w.get(2) == Some(&b'.') && digit(3) && digit(4)
    })
}

/// The product-type file `t` as it reads for each other version whose main image lies among `files`: under the name `t`
/// gives its own, but for the version in it. That version, as the main image's name spells it or without its first zero
/// (`rh640_nai6.41?`), is replaced in every name. Ascending; none for a file whose main image's name carries no version.
fn other_versions(files: &Files, t: &ProductTypeIni) -> Vec<ProductTypeIni> {
    let Some((image, at)) = t.image_file.as_deref().and_then(|i| Some((i, version_at(i)?))) else {
        return Vec::new();
    };
    let split = |n: &str| {
        let (start, rest) = n.split_at_checked(at)?;
        let (version, end) = rest.split_at_checked(5)?;
        (version_at(version) == Some(0))
            .then(|| (start.to_ascii_lowercase(), version.to_owned(), end.to_ascii_lowercase()))
    };
    let Some((start, own, end)) = split(image) else {
        return Vec::new();
    };
    let others: BTreeSet<String> = files
        .all
        .iter()
        .filter_map(|(n, _, _)| split(n))
        .filter(|(s, v, e)| *s == start && *e == end && *v != own)
        .map(|(_, v, _)| v)
        .collect();
    let short = |v: &str| v.strip_prefix('0').unwrap_or(v).to_owned();
    let renamed = |name: &Option<String>, v: &str| {
        name.as_deref().map(|n| {
            if n.contains(&own) {
                n.replace(&own, v)
            } else {
                n.replace(&short(&own), &short(v))
            }
        })
    };
    let read_for = |v: String| ProductTypeIni {
        image_file: renamed(&t.image_file, &v),
        ppm_file: renamed(&t.ppm_file, &v),
        content_file: renamed(&t.content_file, &v),
        nai_file1: renamed(&t.nai_file1, &v),
        image_file_version: Some(v),
        ..t.clone()
    };
    others.into_iter().map(read_for).collect()
}

/// The table of `root`'s package for the product `designator`; where its installation set holds no product-type file
/// of the designator, by the rules `without` names, if any (the caller's, by its family).
fn table(
    s: &Session,
    root: NodeId,
    designator: &str,
    without: WithoutTypeFile,
    ctx: &OpCtx<'_>,
) -> Result<Table, Error> {
    let type_file = product_type_file_name(designator);
    let files = Files::of(s, root, designator, without, ctx)?;
    let product_type = match (files.settings(&type_file), without.rules(designator)) {
        (Some(type_ini), _) => ProductTypeIni::from_ini(&Ini::parse(&bytes(s, type_ini)?)).ok_or(Error::NotFound)?,
        (None, Some(t)) if files.has_codes() => t,
        (None, _) => return Err(Error::NotFound),
    };
    let mut versions = vec![VersionRows {
        codes: codes_of(s, &files, &product_type)?,
        product_type,
    }];
    let others = versions.first().map(|own| other_versions(&files, &own.product_type));
    for product_type in others.unwrap_or_default() {
        let codes = codes_of(s, &files, &product_type)?;
        // an image without its packs is no version to choose
        if codes.iter().any(|(_, _, set)| is_whole(set)) {
            versions.push(VersionRows { product_type, codes });
        }
    }
    Ok(Table { files, versions })
}

/// The product codes of the folder `files`, ascending, each with its file and what that lays by `product_type`; the
/// code of zeros and another product's codes left out.
fn codes_of(
    s: &Session,
    files: &Files,
    product_type: &ProductTypeIni,
) -> Result<Vec<(String, ProductCodeIni, FlashSet)>, Error> {
    let folder = files.folder();
    let mut codes = Vec::new();
    for (code, node) in files.codes() {
        let Some(v) = ProductCodeIni::from_ini(&Ini::parse(&bytes(s, node)?)) else {
            continue;
        };
        let set = resolve(product_type, Some(&v), &VariantSelector::Code(code.to_owned()), &folder);
        // a code of another product the package also serves is not this product's row
        if set.mcu.outcome == TargetOutcome::Missing(MissingReason::CodeNotForType) {
            continue;
        }
        codes.push((code.to_owned(), v, set));
    }
    Ok(codes)
}

/// The main images the product codes of `root`'s package for the product `designator` name, each once, in the codes'
/// order, those the package holds: what a package flashes whose product-type file names none (a WD2 package's, which
/// [`super::flash_set`] names only for a code). The version a code's file gives beside one (`ImageFileVersion`) leaves
/// out a China build's mark (`4.0421.4` for a core that spells `4.0421.4ch` \[C:fw: the RH-51 packages\]), so a caller
/// asks the image itself.
///
/// # Errors
/// As [`variants()`].
pub fn main_images(s: &Session, root: NodeId, designator: &str, ctx: &OpCtx<'_>) -> Result<Vec<String>, Error> {
    main_images_or(s, root, designator, WithoutTypeFile::Nothing, ctx)
}

/// [`main_images`], by the rules `without` names where the installation set holds no product-type file of the designator
/// (as [`variants_or`]).
///
/// # Errors
/// As [`variants()`].
pub fn main_images_or(
    s: &Session,
    root: NodeId,
    designator: &str,
    without: WithoutTypeFile,
    ctx: &OpCtx<'_>,
) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::new();
    let versions = table(s, root, designator, without, ctx)?.versions;
    for (_, _, set) in versions.into_iter().flat_map(|v| v.codes) {
        if let Some(name) = set.mcu.file.filter(|m| !out.contains(m)) {
            out.push(name);
        }
    }
    Ok(out)
}

/// The variants of `root`'s package for the product `designator` (`"RH-20"`: its product-type file's name). Entries
/// with product codes first, by their lowest code; then the packs no code names, by letter.
///
/// # Errors
/// [`Error::NotFound`] when the package holds no product-type file of the designator; what walking or reading the
/// package fails with.
pub fn variants(s: &Session, root: NodeId, designator: &str, ctx: &OpCtx<'_>) -> Result<Vec<PackageVariant>, Error> {
    variants_or(s, root, designator, WithoutTypeFile::Nothing, ctx)
}

/// [`variants()`], where `root`'s installation set holds no product-type file of the designator read by the rules
/// `without` names, if any: its product codes' files at the set's top, each naming the product and its own flash
/// files (the 7610's EA 5.03: [`crate::wd2::type_rules`]). With [`WithoutTypeFile::Nothing`] it is [`variants()`].
///
/// # Errors
/// As [`variants()`].
pub fn variants_or(
    s: &Session,
    root: NodeId,
    designator: &str,
    without: WithoutTypeFile,
    ctx: &OpCtx<'_>,
) -> Result<Vec<PackageVariant>, Error> {
    entries_of(s, table(s, root, designator, without, ctx)?, ctx)
}

/// The variants of a package that holds a version's variants alone, neither its main image nor its product-type file
/// (Nokia's later, smaller packages of a version, installed over the one with the main image: the 6600's EUR 5.06
/// beside its EUR 5.0 \[C:fw\]). `member` names a file of `root`'s package that lies in the folder of its product
/// codes' files (one of its variants); `core` is the package with the main image, in the same session, whose
/// product-type file for the product `designator` names the files. An entry is complete where the two packages hold
/// every file it flashes; one whose variant lies in `core` is `core`'s own ([`variants()`]) and left out here.
///
/// # Errors
/// [`Error::NotFound`] when `core` holds no product-type file of the designator; what walking or reading the packages
/// fails with.
pub fn variants_beside(
    s: &Session,
    root: NodeId,
    member: &str,
    core: NodeId,
    designator: &str,
    ctx: &OpCtx<'_>,
) -> Result<Vec<PackageVariant>, Error> {
    let type_file = product_type_file_name(designator);
    let base = Files::of(s, core, designator, WithoutTypeFile::Nothing, ctx)?;
    let type_ini = base.settings(&type_file).ok_or(Error::NotFound)?;
    let product_type = ProductTypeIni::from_ini(&Ini::parse(&bytes(s, type_ini)?)).ok_or(Error::NotFound)?;
    let mut files = Files::over(s, beside(s, root, member, ctx)?, ctx)?;
    let own = files.folder();
    let lacking = base.all.into_iter().filter(|(n, _, _)| own.lookup(n).is_none());
    files.all.extend(lacking);
    let codes = codes_of(s, &files, &product_type)?;
    let table = Table {
        files,
        versions: vec![VersionRows { product_type, codes }],
    };
    let mut entries = entries_of(s, table, ctx)?;
    entries.retain(|e| e.ppm.as_deref().is_some_and(|p| own.lookup(p).is_some()));
    Ok(entries)
}

/// The entries of the table `t`: its rows that lay the same files, then the packs no code names ([`variants()`]).
fn entries_of(s: &Session, t: Table, ctx: &OpCtx<'_>) -> Result<Vec<PackageVariant>, Error> {
    let Table { files, versions } = t;
    let folder = files.folder();
    let key = |set: &FlashSet| -> Key {
        let packs = (set.ppm.file.clone(), set.content.file.clone());
        (set.mcu.file.clone(), packs.0, packs.1, engine_of(set))
    };

    let mut entries: BTreeMap<Key, Building> = BTreeMap::new();
    let mut by_letter: Vec<(Key, Building)> = Vec::new();
    for VersionRows { product_type: t, codes } in versions {
        // the rows: every product code of this product; one that names its files whole lays the same for each version
        let before: BTreeSet<Key> = entries.keys().cloned().collect();
        for (code, v, set) in codes {
            let k = key(&set);
            if before.contains(&k) {
                continue;
            }
            let complete = is_whole(&set);
            let e = entries.entry(k).or_insert_with(|| Building {
                rows: Vec::new(),
                version: v.image_file_version.clone().or_else(|| t.image_file_version.clone()),
                complete,
                nai: nai_of(&set),
            });
            e.complete &= complete;
            e.rows.push(VariantRow {
                code,
                group: v.description,
            });
        }

        // the language packs no code names: by letter, the content pack of the same letter with each
        let named: BTreeSet<String> = entries
            .keys()
            .filter_map(|(_, ppm, _, _)| ppm.as_deref().map(str::to_ascii_lowercase))
            .collect();
        let letters = t
            .pack_template()
            .map(|tpl| template_ids(&tpl, files.all.iter().map(|(n, _, _)| n.as_str())))
            .unwrap_or_default();
        for l in letters {
            let set = resolve(&t, None, &VariantSelector::Letter(l), &folder);
            let k = key(&set);
            if k.1.as_deref().is_none_or(|p| named.contains(&p.to_ascii_lowercase())) || entries.contains_key(&k) {
                continue;
            }
            let complete = is_whole(&set);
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
    for (i, ((mcu, ppm, content, engine), b)) in coded.into_iter().chain(by_letter).enumerate() {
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
        // an entry complete without a content is a package's that flashes none; a WD2 variant (an extension ROM) is the
        // whole pack, and no content is named beside it
        let packs_read = if lang.extension {
            content.is_none()
        } else if !engine.is_empty() {
            // no pack: the engine's files, each there where the set is complete
            true
        } else {
            lang.window && (content.is_none() || cont.window || cont.image)
        };
        out.push(PackageVariant {
            code: b.rows.first().map(|r| r.code.clone()),
            complete: b.complete && packs_read,
            rows: b.rows,
            mcu,
            version: b.version,
            container,
            core: None,
            ppm,
            content,
            nai: b.nai,
            letter: lang.letter,
            pack_id: lang.id,
            languages: lang.languages,
            content_files: cont.files,
        });
    }
    Ok(out)
}
