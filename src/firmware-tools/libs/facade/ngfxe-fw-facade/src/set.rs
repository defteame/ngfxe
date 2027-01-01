// SPDX-License-Identifier: MPL-2.0

//! A set of files, identified: whatever a person gives for a phone (loose flash files, the files of an unpacked or
//! installed folder, the members of any archive or solid `.dpc` among them), each identified by its content, never by
//! its name or extension, as one of the kinds of a data package's files ([`What`]).
//!
//! - [`Set::open`] opens each file given as a root of one session and walks it as [`crate::package::find`] walks a
//!   package (through archives, solid `.dpc`s, directories and views, never into a payload), except an installer, which
//!   is listed as what it is (the factory finds a recipe's members in it by name). Every file reached is identified
//!   ([`Set::members`]).
//! - A main image (a Phoenix container of an MCU role) is decrypted in memory, never written, by the factory's
//!   operation ([`crate::decrypt::decrypt_file`], its stored checksum closing); its plaintext's digest is the build's
//!   key, and the identity it states is read ([`MainImage`]): a WD2 core's is its ROM's, past the window its key covers
//!   ([`wd2::identity`]).
//! - A language pack (a PPM container whose window carries a banner) states its product, version, letter and languages
//!   ([`LanguagePack`]). A WD2 variant, the whole pack of a Symbian phone's language and region, states its id, its
//!   languages and the ROM it is for, by the digest of it that its boot block repeats ([`SymbianVariant`]). A content package
//!   (a UCP container) and a content image state nothing of what they are for: a
//!   caller matches them by the name the package's templates give them. A pack its build keeps enciphered is read with
//!   the main image of its build, where the set holds it ([`crate::decrypt::DataCipher`]); without that image it states
//!   nothing either ([`What::DataFile`]). A Series 30 package's NAI file is read the same way, and states its product,
//!   version and variant ([`NaiFile`]).
//! - The package's manifests (product-type, product-code and other settings files) and a product file are told by their
//!   own grammars (`dp.product-type-ini`, `dp.product-code-ini`, `pm.pm-file`; an INI's sections).
//! - A file given lies in the folder its given name names, a container's member in its parent ([`Member::folder`]); one
//!   folder's files are one package's.
//!
//! The facts are the files' own. Which build a key names, which packs go with it and which variant they make are the
//! factory's (`ngfxe_emu_factory`'s set); a variant is never chosen here.

use std::collections::VecDeque;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_dp::ids::{PRODUCT_CODE_INI, PRODUCT_TYPE_INI};
use ngfxe_fmt_dp::ini::{Ini, looks_like_ini};
use ngfxe_fmt_dp::manifest::{ProductCodeIni, ProductTypeIni};
use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fmt_pm::ids::PM_FILE;
use ngfxe_fmt_ppm::ids::{PPM_WINDOW, PPM_WINDOW_LE};
use ngfxe_fmt_ppm::model::Ppm;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{Error, FormatId, Limits, NodeId};
use ngfxe_fw_mcu::ident::FwIdent;

use crate::decrypt::{DataCipher, DecryptOpts, checksum_closes, decrypt_file};
use crate::package::{LanguageFacts, last_segment, symbian_language, transport};
use crate::phoenix::FlashFile;
use crate::{Config, HostServices, Session, wd2};

/// How deep the walk descends (format descents and directories).
const MAX_DEPTH: usize = 10;
/// The most members one set lists (an installed folder holds a few hundred files).
const MAX_MEMBERS: usize = 20_000;
/// The largest member read whole to be identified (a flash file is a few MiB; an installer tens).
const MAX_READ: u64 = 256 << 20;
/// The largest text read as a settings file.
const MAX_TEXT: u64 = 4 << 20;

/// A main image's facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainImage {
    /// The build's key: the SHA-256 of its plaintext, lower-case hex, where it decrypted and its checksum closed.
    pub key: Option<String>,
    /// The version its image states (`6.34`: the identity's field 0 without `V `), where it states one.
    pub version: Option<String>,
    /// The type designator its image states (`RH-20`).
    pub product: Option<String>,
    /// The digest its boot block holds of its ROM: a WD2 core's ([`wd2::core_digest`]).
    pub rom: Option<String>,
    /// Why there is no key.
    pub why: Option<String>,
}

impl MainImage {
    /// The facts of an image whose plaintext is `plain`, its checksum closed, and which states `identity`.
    fn of(plain: &[u8], identity: Option<FwIdent>) -> MainImage {
        MainImage {
            key: Some(ngfxe_digest::Hex(&ngfxe_digest::sha256(plain)).to_string()),
            version: identity.as_ref().and_then(|id| version_of(&id.version)),
            product: identity.map(|id| id.product),
            rom: None,
            why: None,
        }
    }

    /// An image with no key: decrypting it refused (`refusal`), or its checksum does not close.
    fn unread(refusal: Option<&Error>) -> MainImage {
        MainImage {
            key: None,
            version: None,
            product: None,
            rom: None,
            why: Some(refusal.map_or_else(
                || "decrypted, but its checksum does not close".to_owned(),
                |e| format!("it does not decrypt: {e}"),
            )),
        }
    }
}

/// A language pack's facts: its banner's and its header's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePack {
    /// The version its banner states (`6.34`: field 0 without `V `).
    pub version: Option<String>,
    /// The type designator its banner states (`RH-20`).
    pub product: Option<String>,
    /// Its letter (`E`).
    pub letter: String,
    /// Its languages, as the reader names them (`EN00`, `UKRA`).
    pub languages: Vec<String>,
}

/// A WD2 variant's facts (Phoenix's `PpmId` of a Symbian phone): its extension ROM's ([`wd2::variant_facts`]) and its boot
/// block's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbianVariant {
    /// Its id, as its `lang.txt` states it (`02`).
    pub id: Option<String>,
    /// Its languages, named as a package's table names them.
    pub languages: Vec<LanguageFacts>,
    /// The digest of the ROM it goes with: its core's own ([`MainImage::rom`]), which its boot block repeats.
    pub rom: Option<String>,
    /// The type designator its version file states (`RH-51`).
    pub product: Option<String>,
}

/// A NAI file's facts: a Series 30 package's third flash file, beside the main image and the language pack (the 1600's
/// `NaiFile1`: its main menu's look and items).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NaiFile {
    /// The version it states (`7.02`: its first line without `V `).
    pub version: Option<String>,
    /// The type designator it states (`RH-64`).
    pub product: Option<String>,
    /// The letters of the variant it is for, as it states them (`aa`): its language pack's. A maker's demonstration
    /// file states others (`aa_demo_1`).
    pub letters: Option<String>,
}

/// What a member is, by its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A main image's flash file.
    MainImage(MainImage),
    /// A language pack.
    LanguagePack(LanguagePack),
    /// A WD2 variant.
    SymbianVariant(SymbianVariant),
    /// A content package (UCP): it states nothing of what it is for.
    ContentPack,
    /// A content image: likewise.
    ContentImage,
    /// A NAI file.
    Nai(NaiFile),
    /// A data file with nothing in plaintext that says what it is: an early phone's language pack or NAI file, which
    /// its build keeps enciphered, with no main image of that build in the set; or a content not recognised here.
    DataFile,
    /// The package's product-type file.
    ProductType(ProductTypeIni),
    /// A product-code file: one row of the package's table of variants.
    ProductCode(ProductCodeIni),
    /// A Phoenix product file (`.pm`).
    ProductFile,
    /// Another of the package's settings files (an INI text).
    Settings,
    /// None of these: the format recognised, where one was.
    Other(Option<String>),
}

impl What {
    /// Whether it is a flash file of a package's: a main image, a pack, a content image or a NAI file.
    #[must_use]
    pub fn is_flash(&self) -> bool {
        matches!(
            self,
            What::MainImage(_)
                | What::LanguagePack(_)
                | What::SymbianVariant(_)
                | What::ContentPack
                | What::ContentImage
                | What::Nai(_)
                | What::DataFile
        )
    }

    /// Whether it is one of a package's settings files: a manifest or another INI.
    #[must_use]
    pub fn is_settings(&self) -> bool {
        matches!(self, What::ProductType(_) | What::ProductCode(_) | What::Settings)
    }
}

/// A file a set's walk reached, identified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The file given it is, or lies inside: its index among the files given.
    pub file: usize,
    /// Its name: the last part of its path (the file given's own name, without its folder, for the file itself).
    pub name: String,
    /// The folder it lies in: the members of one folder are one package's files.
    pub folder: String,
    /// Its size, bytes.
    pub size: u64,
    /// What it is.
    pub what: What,
    /// Its node in the set's session ([`Set::bytes`]).
    pub node: NodeId,
}

/// A set of files, opened and identified.
#[derive(Debug)]
pub struct Set {
    session: Session,
    /// The files given, by the names they were given under.
    pub files: Vec<String>,
    /// Every file the walk reached, in the order of the files given, each breadth first.
    pub members: Vec<Member>,
}

/// A name's folder and its last part: `a/b/c.ini` → (`a/b`, `c.ini`); `c.ini` → (``, `c.ini`).
fn split_name(name: &str) -> (&str, &str) {
    match name.rfind(['/', '\\']) {
        Some(i) => (
            name.get(..i).unwrap_or_default(),
            name.get(i.saturating_add(1)..).unwrap_or_default(),
        ),
        None => ("", name),
    }
}

/// The version a banner or an identity spells (`V 6.34` → `6.34`), where it spells one.
fn version_of(field: &str) -> Option<String> {
    let v = field.trim().strip_prefix("V ").unwrap_or(field).trim();
    (!v.is_empty()).then(|| v.to_owned())
}

/// A Phoenix container read on its own.
struct Flash {
    what: What,
    /// What its build's data files are read with, where it is a main image that decrypted.
    cipher: Option<DataCipher>,
    /// Whether it is a data file that says nothing in plaintext: an enciphered pack or NAI file, where a main image
    /// reads it.
    data: bool,
}

/// Whether a container of `role` is a content image: the FileManager's pages, the second type's among them. The 3220's
/// early packages (3.30 to 3.37) begin theirs with a page of that type, and a phone's permanent memory is in no package
/// \[C:fw\].
pub(crate) fn is_content_image(role: FlashContent) -> bool {
    matches!(role, FlashContent::ContentImage | FlashContent::PmmImage)
}

/// What a Phoenix container is.
fn phoenix(bytes: Vec<u8>, format: FormatId, limits: &Limits) -> Flash {
    let plain = |what: What| Flash {
        what,
        cipher: None,
        data: false,
    };
    let other = What::Other(Some(format.as_str().to_owned()));
    let Ok(c) = FlashFile::parse(bytes, limits) else {
        return plain(other);
    };
    if let Some(v) = wd2_variant(&c) {
        return plain(What::SymbianVariant(v));
    }
    match c.model.role {
        FlashContent::McuDct4 | FlashContent::McuTiku | FlashContent::McuWd2 => {
            let (image, cipher) = main_image(&c);
            Flash {
                cipher,
                ..plain(What::MainImage(image))
            }
        }
        FlashContent::Ppm | FlashContent::PpmLe | FlashContent::UcpLe => {
            plain(match crate::window::of_pack(c, limits, || None) {
                Ok(w) => window(&w.bytes).unwrap_or(other),
                Err(_) => other,
            })
        }
        role if is_content_image(role) => plain(What::ContentImage),
        FlashContent::DataFile => match c.flash_cpu_bytes() {
            Ok((_, flat)) if crate::window::is_nai(&flat) => plain(What::Nai(nai_file(&flat))),
            _ => Flash {
                data: true,
                ..plain(What::DataFile)
            },
        },
        _ => plain(other),
    }
}

/// A main image's facts, decrypted in memory, its checksum closing; and what its build's data files are read with.
fn main_image(c: &FlashFile) -> (MainImage, Option<DataCipher>) {
    if c.model.role == FlashContent::McuWd2 {
        return (wd2_core(c), None);
    }
    match decrypt_file(c, &DecryptOpts::default()) {
        Ok(dec) if checksum_closes(&dec.report) => {
            // a TIKU image spells its designator field as its files are named (`RH12_28_-`)
            let identity = ngfxe_fw_mcu::little_endian_identity(&dec.plain)
                .unwrap_or_else(|| ngfxe_fw_mcu::image_facts(&dec.plain).identity)
                .ok();
            (MainImage::of(&dec.plain, identity), dec.data_cipher())
        }
        Ok(_) => (MainImage::unread(None), None),
        Err(e) => (MainImage::unread(Some(&e)), None),
    }
}

/// A WD2 core's facts, as [`main_image`]'s: laid alone, so that its whole ROM is read, and named by the version file in
/// it ([`wd2::identity`]).
fn wd2_core(c: &FlashFile) -> MainImage {
    match wd2::lay(c, None, &DecryptOpts::default()) {
        Ok(laid) if checksum_closes(&laid.report) => {
            let drive = wd2::drive(&*laid.flash).ok().flatten();
            MainImage {
                rom: wd2::core_digest(c),
                ..MainImage::of(&laid.plain, drive.and_then(|d| wd2::identity(&d).ok()))
            }
        }
        Ok(_) => MainImage::unread(None),
        Err(e) => MainImage::unread(Some(&e)),
    }
}

/// The facts of the WD2 variant `c`; `None` for a core and for another file.
fn wd2_variant(c: &FlashFile) -> Option<SymbianVariant> {
    let facts = wd2::variant_facts(c).ok().flatten()?;
    Some(SymbianVariant {
        id: facts.id,
        languages: facts.languages.into_iter().map(symbian_language).collect(),
        rom: wd2::core_digest(c),
        product: facts.product,
    })
}

/// The type designator a banner's field spells: as it stands, or, where it is spelled as a TIKU phone's flash files are
/// named (`RH12_28_-`), the first it names (`RH-12`), which its main image's identity gives too.
fn product_of(field: &str) -> String {
    let field = field.trim();
    let named = ngfxe_fw_mcu::tiku::ident::designators(field);
    named.into_iter().next().unwrap_or_else(|| field.to_owned())
}

/// What a PPM-area window is: a language pack with a banner, or a content package without one.
fn window(w: &[u8]) -> Option<What> {
    let p = Ppm::parse(w).ok()?;
    if p.header.is_ucp() {
        return Some(What::ContentPack);
    }
    let fields = p.header.banner_fields();
    Some(What::LanguagePack(LanguagePack {
        version: fields.first().and_then(|f| version_of(f)),
        product: fields.get(2).map(|p| product_of(p)).filter(|p| !p.is_empty()),
        letter: p.header.letter_text(),
        languages: p.languages(),
    }))
}

/// What the NAI file `b`, in plaintext, states of itself.
fn nai_file(b: &[u8]) -> NaiFile {
    let lines = crate::window::nai_lines(b);
    let line = |i: usize| lines.get(i).filter(|l| !l.is_empty());
    NaiFile {
        version: line(0).and_then(|l| version_of(l)),
        product: line(2).cloned(),
        letters: line(5).cloned(),
    }
}

/// What the data file `file` is, read with the main image `c` is of: a pack, a NAI file, or `None`.
fn enciphered(file: &FlashFile, c: &DataCipher) -> Option<What> {
    if let Some(w) = crate::window::deciphered(file, c).ok().flatten() {
        return window(&w.bytes);
    }
    let (_, plain) = crate::window::nai_deciphered(file, c).ok().flatten()?;
    Some(What::Nai(nai_file(&plain)))
}

/// What a settings text is: a manifest of the package's, a product file, another INI, or `None`.
fn text(format: Option<FormatId>, bytes: &[u8]) -> Option<What> {
    match format {
        Some(PRODUCT_TYPE_INI) => ProductTypeIni::from_ini(&Ini::parse(bytes)).map(What::ProductType),
        Some(PRODUCT_CODE_INI) => ProductCodeIni::from_ini(&Ini::parse(bytes)).map(What::ProductCode),
        Some(PM_FILE) => Some(What::ProductFile),
        _ => looks_like_ini(bytes).then_some(What::Settings),
    }
}

impl Set {
    /// Opens the set of `files` (each a name, a path under a folder given, and its bytes), walked and identified.
    ///
    /// # Errors
    /// What making the session fails with; what walking a file fails with is the file's [`What::Other`], never the
    /// set's error.
    pub fn open(files: Vec<(String, Vec<u8>)>) -> Result<Set, Error> {
        let session = Session::new(Config::default(), HostServices::default())?;
        Set::open_in(
            session,
            files.into_iter().map(|(n, b)| (n, Memory::source(b))).collect(),
        )
    }

    /// As [`Set::open`], in a `session` of the caller's that holds nothing yet: what the files unpack to lies where its
    /// host services put it.
    ///
    /// # Errors
    /// [`Set::open`]'s.
    pub fn open_in(session: Session, files: Vec<(String, Source)>) -> Result<Set, Error> {
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let mut names = Vec::with_capacity(files.len());
        let mut roots = Vec::with_capacity(files.len());
        for (i, (name, source)) in files.into_iter().enumerate() {
            // a root's name is unique in a session: the index keeps two files of one name apart
            let root = session.open_source(source, &format!("{i}:{name}"), &ctx)?;
            names.push(name);
            roots.push(root);
        }
        let mut members: Vec<Member> = Vec::new();
        // the main images' readers of data files, each with its folder; the data files that say nothing in plaintext
        let mut ciphers: Vec<(String, DataCipher)> = Vec::new();
        let mut data: Vec<usize> = Vec::new();
        for (i, root) in roots.iter().enumerate() {
            let (folder, name) = split_name(names.get(i).map_or("", String::as_str));
            let mut q = VecDeque::from([(*root, 0usize)]);
            while let Some((n, depth)) = q.pop_front() {
                if members.len() >= MAX_MEMBERS {
                    break;
                }
                let path = session.path_of(n)?;
                let path = path.as_str().to_owned();
                let node = session.node(n)?;
                let format = session.interpretation(n, &ctx).ok().flatten().map(|c| c.format);
                // the walk's descent: a transport by its format's declared role, but an installer, whose own form the
                // factory reads; a directory, a view; never a payload
                let descends = match format {
                    Some(f) => f.family() != ngfxe_fmt_installer::ids::FAMILY && transport(&session, f) == Some(true),
                    None => last_segment(&path).starts_with('@') || (depth > 0 && node.source.is_none()),
                };
                if depth <= MAX_DEPTH && descends {
                    if let Ok(kids) = session.children(n, &ctx) {
                        q.extend(kids.iter().map(|k| (*k, depth.saturating_add(1))));
                    }
                    continue;
                }
                let Some(src) = node.source.as_ref() else {
                    continue;
                };
                let size = src.len();
                let read = |limit: u64| {
                    (size <= limit)
                        .then(|| crate::package::bytes(&session, n).ok())
                        .flatten()
                };
                let mut cipher = None;
                let what = match format {
                    Some(f) if f.family() == ngfxe_fmt_phoenix::ids::FAMILY => match read(MAX_READ) {
                        Some(b) => {
                            let read = phoenix(b, f, ctx.limits);
                            cipher = read.cipher;
                            if read.data {
                                data.push(members.len());
                            }
                            read.what
                        }
                        None => What::Other(Some(f.as_str().to_owned())),
                    },
                    Some(f @ (PPM_WINDOW | PPM_WINDOW_LE)) => read(MAX_READ)
                        .and_then(|b| window(&b))
                        .unwrap_or(What::Other(Some(f.as_str().to_owned()))),
                    f => read(MAX_TEXT)
                        .and_then(|b| text(f, &b))
                        .unwrap_or_else(|| What::Other(f.map(|f| f.as_str().to_owned()))),
                };
                let (member_folder, member_name) = if depth == 0 {
                    (folder.to_owned(), name.to_owned())
                } else {
                    let parent = node.parent.map(|p| session.path_of(p)).transpose()?;
                    (
                        format!("{i}!{}", parent.as_ref().map_or("", |p| p.as_str())),
                        last_segment(&path).to_owned(),
                    )
                };
                ciphers.extend(cipher.map(|c| (member_folder.clone(), c)));
                members.push(Member {
                    file: i,
                    name: member_name,
                    folder: member_folder,
                    size,
                    what,
                    node: n,
                });
            }
        }
        if ciphers.is_empty() {
            data.clear(); // no main image to read them with
        }
        for m in data {
            let Some(m) = members.get_mut(m) else { continue };
            let file = crate::package::bytes(&session, m.node).and_then(|b| FlashFile::parse(b, ctx.limits));
            let Ok(file) = file else { continue };
            // its own folder's main images first: one folder's files are one package's
            ciphers.sort_by_key(|(folder, _)| *folder != m.folder);
            if let Some(what) = ciphers.iter().find_map(|(_, c)| enciphered(&file, c)) {
                m.what = what;
            }
        }
        Ok(Set {
            session,
            files: names,
            members,
        })
    }

    /// A member's bytes, whole.
    ///
    /// # Errors
    /// What reading it fails with.
    pub fn bytes(&self, m: &Member) -> Result<Vec<u8>, Error> {
        crate::package::bytes(&self.session, m.node)
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use ngfxe_testkit::synth::die::{MCU_AREAS, PPM_AREAS, WINDOW_BASE, mcu, ppm};
    use ngfxe_testkit::synth::phoenix::{container, records_from_image, typical_mcu_tokens};
    use ngfxe_testkit::synth::ppm::{FmanEntry, WindowSpec, fman_chunk, window as ucp_window};
    use ngfxe_testkit::synth::wd2 as wd2_syn;
    use ngfxe_testkit::synth::{crypt, mcu::BASE, zip};

    use super::*;

    /// A Phoenix container of `image` at `base`, the per-unit hole left out where it is an MCU image's.
    fn fls(base: u32, image: &[u8], areas: &[(u32, u32)], hole: bool) -> Vec<u8> {
        let holes: Vec<core::ops::Range<u32>> = if hole {
            core::iter::once(base + 0x2C..base + 0x64).collect()
        } else {
            Vec::new()
        };
        container(
            0xA2,
            &typical_mcu_tokens(areas),
            &records_from_image(base, image, 0x4000, &holes),
        )
    }

    /// The synthetic main image, enciphered as a DCT-4 MCU file is (from `+0x84`, under a key of the test's).
    fn main_fls() -> Vec<u8> {
        let mut cipher = mcu();
        crypt::encrypt(&mut cipher, BASE, 0x1D2C, 0x84, &[]);
        fls(BASE, &cipher, &MCU_AREAS, true)
    }

    fn ucp() -> Vec<u8> {
        ucp_window(&WindowSpec::ucp(&[FmanEntry::file("/", "a.txt", 1, b"hi")]))
    }

    /// Loose files, identified by what they hold whatever their names: the main image decrypted for its key and its
    /// identity, the language pack by its banner, the content package, the manifests, a product file, a stranger.
    #[test]
    fn loose_files_are_told_by_their_content() {
        let set = Set::open(vec![
            ("x/one".to_owned(), main_fls()),
            ("x/two.bin".to_owned(), fls(WINDOW_BASE, &ppm(), &PPM_AREAS, false)),
            ("x/three".to_owned(), fls(WINDOW_BASE, &ucp(), &PPM_AREAS, false)),
            (
                "x/zz_00.txt".to_owned(),
                b"[ProductInfo]\r\nProductType=ZZ-0\r\n[Flashing]\r\nImageFile=zz0?.000\r\nPPMFile=zz0?\r\n\
                  ImageFileVersion=9.99\r\nBeforeExtractDelay=4000\r\n"
                    .to_vec(),
            ),
            (
                "x/0000001.ini".to_owned(),
                b"[ProductInfo]\r\nProductType=ZZ-0\r\nPpmId=t\r\nContentPackageId=t\r\nDescription=Test T\r\n"
                    .to_vec(),
            ),
            ("x/setup.ini".to_owned(), b"[Startup]\r\nAppName=x\r\n".to_vec()),
            ("mine".to_owned(), ngfxe_testkit::synth::die::PM.to_vec()),
            ("notes.pm".to_owned(), vec![0x5A; 64]),
        ])
        .unwrap();
        let what: Vec<(&str, &str, &What)> = set
            .members
            .iter()
            .map(|m| (m.folder.as_str(), m.name.as_str(), &m.what))
            .collect();
        let main = match what[0].2 {
            What::MainImage(m) => m.clone(),
            other => unreachable!("not a main image: {other:?}"),
        };
        assert_eq!((what[0].0, what[0].1), ("x", "one"));
        assert_eq!(
            (main.version.as_deref(), main.product.as_deref(), main.why.as_deref()),
            (Some("z9.99"), Some("ZZ-0"), None)
        );
        assert_eq!(main.key.as_ref().map(String::len), Some(64), "{main:?}");
        let lang = match what[1].2 {
            What::LanguagePack(l) => l.clone(),
            other => unreachable!("not a language pack: {other:?}"),
        };
        assert_eq!(
            (lang.version.as_deref(), lang.product.as_deref(), lang.letter.as_str()),
            (Some("z9.99"), Some("ZZ-0"), "t")
        );
        assert_eq!(lang.languages, ["ENGL"]);
        assert_eq!(what[2].2, &What::ContentPack);
        assert!(matches!(what[3].2, What::ProductType(t) if t.image_file_version.as_deref() == Some("9.99")));
        assert!(matches!(what[4].2, What::ProductCode(c) if c.description.as_deref() == Some("Test T")));
        assert_eq!(what[5].2, &What::Settings);
        assert_eq!((what[6].1, what[6].2), ("mine", &What::ProductFile));
        assert!(matches!(what[7], ("", "notes.pm", What::Other(_))), "{:?}", what[7]);
        assert!(set.members.iter().take(3).all(|m| m.what.is_flash()));
        assert!(set.members.iter().skip(3).take(3).all(|m| m.what.is_settings()));
        // a member's bytes are the file's
        assert_eq!(
            set.bytes(&set.members[2]).unwrap(),
            fls(WINDOW_BASE, &ucp(), &PPM_AREAS, false)
        );
    }

    /// Packs of the other byte order, each in its container, state what the others do; a phone's type spelled as its
    /// files are named is the one its main image states.
    #[test]
    fn packs_of_the_other_byte_order_are_told_by_their_content() {
        let entry = [FmanEntry::file("/", "a.txt", 1, b"hi")];
        let little = |w: WindowSpec| {
            let w = WindowSpec { big_endian: false, ..w };
            fls(WINDOW_BASE, &ucp_window(&w), &PPM_AREAS, false)
        };
        let set = Set::open(vec![
            (
                "one".to_owned(),
                little(WindowSpec {
                    banner: b"V 05.50\n07-07-05\nZZ12_28_-\n(c) Test".to_vec(),
                    ..WindowSpec::ppm(Vec::new())
                }),
            ),
            (
                "two".to_owned(),
                little(WindowSpec {
                    chunks: vec![fman_chunk(&entry, false)],
                    ..WindowSpec::ucp(&entry)
                }),
            ),
        ])
        .unwrap();
        let What::LanguagePack(l) = &set.members[0].what else {
            unreachable!("not a language pack: {:?}", set.members[0].what)
        };
        assert_eq!(
            (l.version.as_deref(), l.product.as_deref(), l.letter.as_str()),
            (Some("05.50"), Some("ZZ-12"), "t")
        );
        assert_eq!(set.members[1].what, What::ContentPack);
    }

    /// A container among the files given: its members are the set's, each in the folder it lies in; the container
    /// itself is not a member. A main image that does not decrypt says why.
    #[test]
    fn a_container_s_members_are_the_set_s() {
        let entry = |name: &str, data: Vec<u8>| zip::Entry {
            name: name.to_owned(),
            data,
            method: zip::Method::Stored,
        };
        let mut broken = mcu();
        broken[0x200] ^= 0xFF;
        let archive = zip::build(
            &[
                entry("pkg/a.fls", fls(WINDOW_BASE, &ppm(), &PPM_AREAS, false)),
                entry("pkg/b.fls", fls(BASE, &broken, &MCU_AREAS, true)),
            ],
            &[],
        );
        let set = Set::open(vec![("files.zip".to_owned(), archive)]).unwrap();
        assert_eq!(set.members.len(), 2, "{:?}", set.members);
        assert_eq!(set.members[0].name, "a.fls");
        assert!(matches!(set.members[0].what, What::LanguagePack(_)));
        assert_eq!(set.members[0].folder, set.members[1].folder);
        assert!(set.members[0].folder.starts_with("0!"), "{}", set.members[0].folder);
        let m = match &set.members[1].what {
            What::MainImage(m) => m.clone(),
            other => unreachable!("not a main image: {other:?}"),
        };
        assert_eq!(m.key, None);
        assert!(m.why.is_some(), "{m:?}");
    }

    /// A WD2 core's key is its window's plaintext's, as decrypting gives it; its phone and its version are its ROM's
    /// version file's, past that window: a China build's mark among them. Its variant states its id and its languages,
    /// and the digest of the core's ROM that the core's boot block holds; another core's variant states another.
    #[test]
    fn a_wd2_core_is_named_by_its_rom_s_version_file() {
        let c = wd2_syn::core_named(0x7D03, &["V 1.0001.1ch", "01-02-09", "XW-01", "(c)NMP"]);
        let other = wd2_syn::core_named(0x7D03, &["V 1.0002.0", "01-03-09", "XW-01", "(c)NMP"]);
        let v = wd2_syn::variant(&c, 0x26, "26", &[1, 157]);
        let w = wd2_syn::variant(&other, 0x26, "26", &[1]);
        let core = FlashFile::parse(c.file.clone(), &Limits::default()).unwrap();
        let plain = decrypt_file(&core, &DecryptOpts::default()).unwrap().plain;
        let file = |name: &str, bytes: Vec<u8>| (name.to_owned(), bytes);
        let set = Set::open(vec![file("one", c.file), file("two", v.file), file("three", w.file)]).unwrap();
        let [one, two, three] = &set.members[..] else {
            unreachable!("three flash files: {:?}", set.members)
        };
        let What::MainImage(core) = &one.what else {
            unreachable!("a core: {one:?}")
        };
        assert_eq!(
            (core.version.as_deref(), core.product.as_deref(), core.why.as_deref()),
            (Some("1.0001.1ch"), Some("XW-01"), None)
        );
        assert_eq!(
            core.key,
            Some(ngfxe_digest::Hex(&ngfxe_digest::sha256(&plain)).to_string())
        );
        let (What::SymbianVariant(own), What::SymbianVariant(others)) = (&two.what, &three.what) else {
            unreachable!("two variants: {two:?}, {three:?}")
        };
        let names: Vec<&str> = own.languages.iter().map(|l| l.name.as_str()).collect();
        assert_eq!((own.id.as_deref(), names), (Some("26"), vec!["01", "157"]));
        assert!(core.rom.is_some() && own.rom == core.rom, "{own:?}");
        assert!(others.rom.is_some() && others.rom != core.rom, "{others:?}");
        assert!(two.what.is_flash());
    }
}
