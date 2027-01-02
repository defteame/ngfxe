// SPDX-License-Identifier: MPL-2.0

//! The packages of a phone with an application engine (the 7710's, the 9500's), read together.
//!
//! Such a phone is flashed with its modem's image and the engine's files: the core, the variant and, on the 9500, the
//! user disk. Each product code names them, by rule or whole (`[Flashing] ImageFile`, `[ProductInfo] AdspSwId`,
//! `AdspCpId`, `AdspCp2Id`). What its packages do that the others' do not \[C:fw: every package of both phones held\]:
//!
//! - One version's files lie in several packages. A later package may hold variants alone, of a core an earlier one
//!   holds (`RA-2_v_44.1_CCS_emea.exe`'s 42 of 05.22(07)). So whatever a person gives is read as one [`Pool`]: a file a
//!   code names is the one nearest to it, in its own folder, its own package, then any other package.
//! - One package holds several versions, each under its own codes, in folders of their own (the 7710's EMEA 4.0), and the
//!   settings files lie beside the flash files, at the set's top with the flash files in a `.dpc`, or in the `.dpc`
//!   too (`RA-2_v_43.7_CCS_emea.exe`).
//! - An early code's file leaves the user disk out (`AdspCp2Id`), since a phone's update keeps its disk; the file that
//!   restores the factory settings, `<code>_rfs.ini` beside it, names it. A new phone's disk is laid, so its name is
//!   taken from there.
//! - A code's file can name the variant of another version than its core's: Swisscom's 04.51(01) in the 9500's packages
//!   42.0, where it gives no number either, and 43.0, `EURO A Silver` in 43.9. Later packages' files of these codes name
//!   the core's own (`RA2n4511.l120`), which 42.0 and 43.0 hold too.
//! - A code's file can name its variant once more in the user disk's place (the five codes of 04.51(00) in
//!   `RA-2_v_43_MCU_SW_5_22_1.exe`). The user disk of its number lies beside it.
//! - A variant can be one made for another build of its version: 23 of 04.51(00) in the two packages 41.0. The packages
//!   42.0 hold all but two of them made again for the core, which is the same in all.
//! - A package of variants alone may have no product-type file: another package's is read for it, the one that names
//!   files these packages hold, else each code's own names are taken whole.
//!
//! An edition's version is its engine's, which each of the engine's files states in its image's head
//! ([`stated_version`]): several engines go with one modem (4.03.0 and 4.10.0 with 2.300).
//!
//! Flash files no product code's file here names are editions too, by what they state: a variant with the core of its
//! version, and the user disk and the modem's image that go with them by their names.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::manifest::{ProductCodeIni, ProductTypeIni, is_code_file_name, product_type_file_name};
use ngfxe_fmt_dp::resolve::{FlashSet, Folder, MissingReason, Target, TargetOutcome, VariantSelector, resolve};
use ngfxe_fmt_symbian::rofs::{self, RofsHeader};
use ngfxe_fw_core::read::read_upto;
use ngfxe_fw_core::{Error, NodeId, OpCtx, Source};

use super::variants::{NO_CODE, PackageVariant, VariantRow};
use super::{MAX_DEPTH, bytes, descends, last_segment};
use crate::Session;

/// A file an edition is laid from: its name as its product code gives it, and where it lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineFile {
    /// Its name: the file's own where it is there, else the one the product code makes.
    pub name: String,
    /// The file; `None` where none of the packages holds it.
    pub at: Option<NodeId>,
    /// Whether the packages hold files of its name, each made for another build of the version, so that it is not there.
    pub of_another_build: bool,
}

impl EngineFile {
    /// The file `held`; where there is none, the one called `name`, which is not there.
    fn of(held: Option<&Held>, name: impl Into<String>) -> EngineFile {
        EngineFile {
            name: held.map_or_else(|| name.into(), |h| h.name.clone()),
            at: held.map(|h| h.node),
            of_another_build: false,
        }
    }
}

/// An edition of a phone's software: the product codes that lay the same files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edition {
    /// Its rows, by product code ascending; none for flash files given without a product code's file.
    pub rows: Vec<VariantRow>,
    /// The modem's image; `None` where its product code names none.
    pub modem: Option<EngineFile>,
    /// The engine's files in the order a flashing writes them: the core, the variant, the user disk.
    pub engine: Vec<EngineFile>,
    /// The engine's version as its files state it ([`stated_version`]); `None` where none of them is there, or states
    /// one.
    pub version: Option<String>,
}

impl Edition {
    /// Its files: the modem's image, then the engine's.
    pub fn files(&self) -> impl Iterator<Item = &EngineFile> {
        self.modem.iter().chain(&self.engine)
    }

    /// The names of the files the packages lack.
    pub fn lacks(&self) -> impl Iterator<Item = &str> {
        self.files().filter(|f| f.at.is_none()).map(|f| f.name.as_str())
    }

    /// Whether it can be laid: a modem's image, a core and a variant, and every file it names there.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.modem.is_some() && self.engine.len() > 1 && self.lacks().next().is_none()
    }

    /// It as an entry of a package's table of variants: its engine's core, its variant in the language pack's place, its
    /// user disk in the content's.
    #[must_use]
    pub fn entry(&self) -> PackageVariant {
        let engine = |i: usize| self.engine.get(i).map(|f| f.name.clone());
        PackageVariant {
            code: self.rows.first().map(|r| r.code.clone()),
            rows: self.rows.clone(),
            mcu: self.modem.as_ref().map(|f| f.name.clone()),
            version: self.version.clone(),
            container: None,
            core: engine(0),
            ppm: engine(1),
            content: engine(2),
            nai: None,
            letter: engine(1).and_then(|n| number_of(&n).map(str::to_owned)),
            pack_id: None,
            languages: Vec::new(),
            content_files: None,
            complete: self.is_whole(),
        }
    }
}

/// The number of a variant's or a user disk's file, which the two of one edition share: the digits its name ends with
/// (`16` of `RA2n5227.l16`, of `RM12mPR4.10.0.V16`).
#[must_use]
pub fn number_of(name: &str) -> Option<&str> {
    let (_, ending) = name.rsplit_once('.')?;
    let number = ending.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    (number.len() < ending.len() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then_some(number)
}

/// The name of a flash file without its ending, which a core shares with its variants and their user disks
/// (`RA2n5227` of `RA2n5227.l16`).
fn stem_of(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// The name of the user disk that goes with the variant `name` (`RA2n5227.u16` of `RA2n5227.l16`) \[C:fw: every user
/// disk of the 9500's packages\].
fn disk_of(name: &str) -> String {
    format!("{}.u{}", stem_of(name), number_of(name).unwrap_or_default())
}

/// A file of a [`Pool`].
struct Held {
    name: String,
    node: NodeId,
    /// The folder it lies in, by its path.
    folder: String,
    /// Which of the packages it is of; `None` for a file given by itself.
    package: Option<usize>,
}

/// The files of everything a person gives, read as one: each package's through its transport containers and folders,
/// and those given by themselves.
pub struct Pool {
    all: Vec<Held>,
}

impl Pool {
    /// The pool of what was given: each opened file by the path it was given under.
    ///
    /// # Errors
    /// What walking a package fails with.
    pub fn of(s: &Session, given: &[(String, NodeId)], ctx: &OpCtx<'_>) -> Result<Pool, Error> {
        let mut all = Vec::new();
        for (i, (path, root)) in given.iter().enumerate() {
            let (folder, name) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
            let itself = || Held {
                name: name.to_owned(),
                node: *root,
                folder: folder.to_owned(),
                package: None,
            };
            let opens = descends(s, *root, 1, name, ctx);
            let held = if opens { files_of(s, *root, i, ctx)? } else { Vec::new() };
            if held.is_empty() {
                all.push(itself());
            }
            all.extend(held);
        }
        Ok(Pool { all })
    }

    /// The files named `name` (ASCII case-insensitive).
    pub fn named<'p>(&'p self, name: &'p str) -> impl Iterator<Item = NodeId> + 'p {
        self.called(name).map(|h| h.node)
    }

    /// The files named `name`, each with its place.
    fn called<'p>(&'p self, name: &str) -> impl Iterator<Item = &'p Held> {
        self.all.iter().filter(move |h| h.name.eq_ignore_ascii_case(name))
    }

    /// The file named `name` nearest to the folder `folder` of the package `package`.
    fn nearest(&self, name: &str, folder: &str, package: Option<usize>) -> Option<&Held> {
        self.called(name)
            .min_by_key(|h| (h.package != package || h.folder != folder, h.package != package))
    }

    /// The editions of the product `designator` (`"RA-2"`) these files make, by their lowest product codes. A code that
    /// two packages give for one version is the first whole one's. One whose files are not all there is an edition
    /// still, which names what it lacks ([`Edition::lacks`]); one of whose engine no file is there is none.
    pub fn editions(&self, s: &Session, designator: &str) -> Vec<Edition> {
        let mut out = self.coded(s, designator);
        state_versions(s, &mut out);
        out.retain(|e| e.version.is_some());
        out = self.with_own_variants(s, out);
        if out.is_empty() {
            out = self.stated(s, designator);
        }
        out = self.with_fitting_variants(s, out);
        one_of_each_code(&mut out);
        out
    }

    /// The editions the product codes' files name.
    fn coded(&self, s: &Session, designator: &str) -> Vec<Edition> {
        let type_file = product_type_file_name(designator);
        let types: Vec<(&Held, ProductTypeIni)> = self
            .all
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(&type_file))
            .filter_map(|h| Some((h, read(s, h, ProductTypeIni::from_ini)?)))
            // its own spelling of the type (`RA_2` beside the codes' `RA-2`) tells no code from another's
            .map(|(h, t)| (h, ProductTypeIni { product_type: None, ..t }))
            .collect();
        let whole_names = whole_names();
        let folder = Folder::new(self.all.iter().map(|h| h.name.clone()));
        let mut out: BTreeMap<Vec<String>, Edition> = BTreeMap::new();
        for h in self.all.iter().filter(|h| is_code_file_name(&h.name)) {
            let Some(code) = h.name.get(..7).filter(|c| *c != NO_CODE) else {
                continue;
            };
            let Some(ini) = self.code_of(s, h) else { continue };
            if !ini.product_type.as_deref().is_some_and(|p| is_same_type(p, designator)) {
                continue;
            }
            // the product-type file nearest to the code whose rules name files that are there
            let mut near: Vec<&(&Held, ProductTypeIni)> = types.iter().collect();
            near.sort_by_key(|(t, _)| (t.package != h.package || t.folder != h.folder, t.package != h.package));
            let rules = near
                .iter()
                .map(|(_, t)| t)
                .chain(whole_names.iter().filter(|_| types.is_empty()));
            let sel = VariantSelector::Code(code.to_owned());
            let sets = rules.map(|t| resolve(t, Some(&ini), &sel, &folder));
            let Some(set) = sets.min_by_key(lacking) else { continue };
            if set.mcu.outcome == TargetOutcome::Missing(MissingReason::CodeNotForType) {
                continue;
            }
            let file = |t: &Target| {
                let name = t.file.as_deref().or(t.expected.as_deref())?;
                // a rule that is the code's id alone names nothing for a code that gives none (the 7710's user disk)
                if name.bytes().all(|b| b == b'?') {
                    return None;
                }
                let held = self.nearest(last_segment(name), &h.folder, h.package);
                Some(EngineFile::of(held, name))
            };
            let mut engine: Vec<EngineFile> = set.adsp.iter().filter_map(file).collect();
            if let [_, variant, disk] = engine.as_mut_slice()
                && disk.name.eq_ignore_ascii_case(&variant.name)
            {
                let name = disk_of(&variant.name);
                *disk = EngineFile::of(self.nearest(&name, &h.folder, h.package), name);
            }
            let modem = file(&set.mcu);
            let key = modem
                .iter()
                .chain(&engine)
                .map(|f| format!("{}:{:?}", f.name.to_ascii_lowercase(), f.at))
                .collect();
            let e = out.entry(key).or_insert_with(|| Edition {
                rows: Vec::new(),
                modem,
                engine,
                version: None,
            });
            if !e.rows.iter().any(|r| r.code == code) {
                e.rows.push(VariantRow {
                    code: code.to_owned(),
                    group: ini.description,
                });
            }
        }
        out.into_values().collect()
    }

    /// The product code's file `h`, its user disk named by the file of its factory settings where its own names none.
    fn code_of(&self, s: &Session, h: &Held) -> Option<ProductCodeIni> {
        let mut code = read(s, h, ProductCodeIni::from_ini)?;
        if code.adsp_ids.iter().any(Option::is_none) {
            let rfs = format!("{}_rfs.ini", h.name.get(..7)?);
            let beside = self.nearest(&rfs, &h.folder, h.package);
            let beside = beside.filter(|f| f.folder == h.folder && f.package == h.package);
            if let Some(whole) = beside.and_then(|f| read(s, f, ProductCodeIni::from_ini)) {
                for (id, other) in code.adsp_ids.iter_mut().zip(whole.adsp_ids) {
                    *id = id.take().or(other);
                }
            }
        }
        Some(code)
    }

    /// The editions `all`, each with its core's own variant. The core's start looks in a language image for the version
    /// and the time of the core it was made for, and leaves out one made for another \[C:fw: the first code of
    /// `RA2n4511.c01`'s system\]: the phone has no language then, and its display stays white \[C:run\]. So an edition
    /// whose code's file names the variant of another version has the files of its core's name instead, here or
    /// lacking, and stands after those whose files are right. A variant that is not here is told by its name alone:
    /// Nokia's rows give a core and its variant one name, but for the three that are wrong \[C:fw: the code files of
    /// both phones\].
    fn with_own_variants(&self, s: &Session, all: Vec<Edition>) -> Vec<Edition> {
        let is_right = |e: &Edition| {
            let [core, variant, ..] = e.engine.as_slice() else {
                return true;
            };
            if core.at.is_none() || stem_of(&core.name).eq_ignore_ascii_case(stem_of(&variant.name)) {
                return true;
            }
            let Some(at) = variant.at else {
                return false;
            };
            let stated = bytes(s, at).ok().and_then(|b| stated_version(&b));
            stated.is_none() || stated == e.version
        };
        let (mut out, mut others): (Vec<_>, Vec<_>) = all.into_iter().partition(is_right);
        for e in &mut others {
            let Some((core, files)) = e.engine.split_first_mut() else {
                continue;
            };
            for f in files {
                let ending = f.name.get(stem_of(&f.name).len()..).unwrap_or_default();
                let name = format!("{}{ending}", stem_of(&core.name));
                *f = EngineFile::of(self.own(&name), name);
            }
        }
        out.append(&mut others);
        out
    }

    /// The editions `all`, each with a variant that was made for its core ([`FileSystems::fit`]). Where the one it names
    /// was not, it has another file of the core's name or of the variant's that fits, a variant with the user disk beside
    /// it, and stands after those whose files are right; where there is none, its variant is not there.
    fn with_fitting_variants(&self, s: &Session, all: Vec<Edition>) -> Vec<Edition> {
        let mut systems = FileSystems::default();
        let mut out = Vec::new();
        let mut others = Vec::new();
        for e in all {
            let pair = e.engine.first().zip(e.engine.get(1));
            match pair.and_then(|(core, variant)| core.at.zip(variant.at)) {
                Some((core, variant)) if !systems.fit(s, core, variant) => others.push((e, core, variant)),
                _ => out.push(e),
            }
        }
        for (mut e, core_at, variant_at) in others {
            let [core, variant, disks @ ..] = e.engine.as_mut_slice() else {
                continue;
            };
            if let Some(h) = self.called(&core.name).find(|h| systems.fit(s, h.node, variant_at)) {
                core.at = Some(h.node);
            } else if let Some(h) = self.called(&variant.name).find(|h| systems.fit(s, core_at, h.node)) {
                variant.at = Some(h.node);
                for d in disks {
                    d.at = self.nearest(&d.name, &h.folder, h.package).map(|u| u.node);
                }
            } else {
                variant.at = None;
                variant.of_another_build = true;
            }
            // of files no code names, the one it has now may be an edition already
            if !out.contains(&e) {
                out.push(e);
            }
        }
        out
    }

    /// The file `name`, a core's own. For a name whose number the product code does not give (`RA2n4511.l?`) it is the one
    /// there is with a number, where there is no other.
    fn own(&self, name: &str) -> Option<&Held> {
        let is_it = |h: &&Held| match name.split_once('?') {
            None => h.name.eq_ignore_ascii_case(name),
            Some((start, _)) => number_of(&h.name)
                .and_then(|n| h.name.strip_suffix(n))
                .is_some_and(|s| s.eq_ignore_ascii_case(start)),
        };
        let mut all = self.all.iter().filter(is_it);
        let first = all.next()?;
        all.all(|h| h.name.eq_ignore_ascii_case(&first.name)).then_some(first)
    }

    /// The editions of flash files no product code's file names: each variant, with the core of its version, the
    /// user disk of its number and the modem's image that go with them by their names. The files are `designator`'s by
    /// the start of their names, as its packages spell it (`RA2n5227.c01`, `RM12mPR4.10.0.c1u`) \[C:fw\].
    fn stated(&self, s: &Session, designator: &str) -> Vec<Edition> {
        let files: Vec<(&Held, Is)> = self
            .all
            .iter()
            .filter(|h| is_named_for(designator, &h.name))
            .filter_map(|h| Some((h, what_is(&bytes(s, h.node).ok()?))))
            .collect();
        let of = |kind: fn(&Is) -> bool| files.iter().filter(move |(_, is)| kind(is)).collect::<Vec<_>>();
        let cores = of(|is| matches!(is, Is::Core(_)));
        let disks = of(|is| matches!(is, Is::UserDisk));
        let modems = of(|is| matches!(is, Is::NoEngineFile));
        let held = |h: &Held| EngineFile::of(Some(h), "");
        let lacking = |name: String| EngineFile::of(None, name);
        let mut out = Vec::new();
        for (v, is) in &files {
            let Is::Variant { version, disk } = is else { continue };
            let stem = stem_of(&v.name);
            let same_stem = |n: &str| stem_of(n).eq_ignore_ascii_case(stem);
            // the core of its name, else the only one of its version
            let of_version: Vec<_> = cores
                .iter()
                .filter(|(_, c)| matches!(c, Is::Core(x) if x == version))
                .collect();
            let named = of_version.iter().find(|(h, _)| same_stem(&h.name));
            let core = named.or(of_version.first().filter(|_| of_version.len() == 1));
            let mut engine = vec![
                core.map_or_else(|| lacking(format!("{stem}.c01")), |(h, _)| held(h)),
                held(v),
            ];
            if *disk {
                let number = number_of(&v.name);
                let its = disks
                    .iter()
                    .find(|(h, _)| same_stem(&h.name) && number_of(&h.name) == number);
                engine.push(its.map_or_else(|| lacking(disk_of(&v.name)), |(h, _)| held(h)));
            }
            // the modem's image that carries the engine's number in its name, else the only one, of all or of its folder
            let number = digits_of(designator, stem);
            let its = modems
                .iter()
                .find(|(h, _)| !number.is_empty() && digits_of(designator, &h.name).starts_with(&number));
            let beside: Vec<_> = modems.iter().filter(|(h, _)| h.folder == v.folder).collect();
            let modem = its
                .or(modems.first().filter(|_| modems.len() == 1))
                .or(beside.first().filter(|_| beside.len() == 1).copied())
                .map(|(h, _)| held(h));
            out.push(Edition {
                rows: Vec::new(),
                modem,
                engine,
                version: Some(version.clone()),
            });
        }
        out
    }
}

/// The rules of a package with no product-type file: each code names its files whole.
fn whole_names() -> Option<ProductTypeIni> {
    let rules = b"[Flashing]\nImageFile=NONE\nAdspFile=?\nAdspCpFile=?\nAdspCp2File=?\n";
    ProductTypeIni::from_ini(&Ini::parse(rules))
}

/// Every file under `root`, the package `package`, through its transport containers and folders.
fn files_of(s: &Session, root: NodeId, package: usize, ctx: &OpCtx<'_>) -> Result<Vec<Held>, Error> {
    let mut out = Vec::new();
    let mut q = VecDeque::from([(root, 0usize)]);
    while let Some((n, depth)) = q.pop_front() {
        let path = s.path_of(n)?;
        let path = path.as_str();
        if depth <= MAX_DEPTH && descends(s, n, depth, path, ctx) {
            // one this build cannot open is passed over, as `find` does
            if let Ok(kids) = s.children(n, ctx) {
                q.extend(kids.iter().map(|k| (*k, depth.saturating_add(1))));
            }
        } else if depth > 0 && s.node(n)?.source.is_some() {
            let name = last_segment(path);
            out.push(Held {
                name: name.to_owned(),
                node: n,
                folder: path.strip_suffix(name).unwrap_or_default().to_owned(),
                package: Some(package),
            });
        }
    }
    Ok(out)
}

/// Whether `a` and `b` are one type designator, whatever stands between its letters and its number (`RA_2`, `RA-2`).
fn is_same_type(a: &str, b: &str) -> bool {
    let plain = |t: &str| {
        t.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect::<String>()
    };
    plain(a) == plain(b)
}

/// Whether `name` is a settings file's, or a product profile's, which a package keeps beside its flash files.
fn is_settings(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".ini", ".pp", ".txt", ".pm", ".adl"]
        .iter()
        .any(|e| lower.ends_with(e))
}

/// The settings file `h`, read by `of`.
fn read<T>(s: &Session, h: &Held, of: impl Fn(&Ini) -> Option<T>) -> Option<T> {
    of(&Ini::parse(&bytes(s, h.node).ok()?))
}

/// How many files of `set` a phone's lay needs are not there.
fn lacking(set: &FlashSet) -> usize {
    let engine = set.adsp.iter().filter(|t| t.file.is_none()).count();
    engine.saturating_add(usize::from(set.mcu.file.is_none()))
}

/// Each edition's version, from its core where that is there, else from another of its files. A core is read once, and
/// of the editions whose core is not there one file alone.
fn state_versions(s: &Session, editions: &mut [Edition]) {
    let mut known: BTreeMap<String, String> = BTreeMap::new();
    for e in editions.iter_mut().filter(|e| e.version.is_none()) {
        let Some(core) = e.engine.first() else { continue };
        if e.engine.iter().all(|f| f.at.is_none()) {
            continue;
        }
        let key = format!("{}:{:?}", core.name.to_ascii_lowercase(), core.at);
        let of = |f: &EngineFile| stated_version(&bytes(s, f.at?).ok()?);
        e.version = known.get(&key).cloned().or_else(|| e.engine.iter().find_map(of));
        if let Some(v) = &e.version {
            known.insert(key, v.clone());
        }
    }
}

/// Leaves each product code of a version in one edition, the first whole one that has it; the editions by their lowest
/// codes.
fn one_of_each_code(editions: &mut Vec<Edition>) {
    editions.sort_by_key(|e| !e.is_whole());
    let mut seen: Vec<(Option<String>, String)> = Vec::new();
    for e in editions.iter_mut() {
        let version = e.version.clone();
        let coded = !e.rows.is_empty();
        e.rows.retain(|r| {
            let row = (version.clone(), r.code.clone());
            let new = !seen.contains(&row);
            if new {
                seen.push(row);
            }
            new
        });
        e.rows.sort_by(|a, b| a.code.cmp(&b.code));
        if coded && e.rows.is_empty() {
            e.engine.clear();
        }
    }
    editions.retain(|e| !e.engine.is_empty());
    editions.sort_by(|a, b| a.rows.first().map(|r| &r.code).cmp(&b.rows.first().map(|r| &r.code)));
}

/// The byte a flash file's container begins with.
const CONTAINER: u8 = 0xA2;
/// The header of a file's record before its data, and the byte each starts with.
const RECORD: (usize, u8) = (16, 0x28);
/// What an image's head begins with, little-endian, and where it states its version.
const IMAGE: (u32, core::ops::Range<usize>) = (0x9912_3456, 0x24..0x38);
/// The partitions of an engine's chip that tell its files apart: the core's system, a variant's language, and a user
/// disk, which a 7710's core and variant hold too \[C:fw: every engine file of both phones\].
const SYSTEM: u8 = 0x02;
const LANGUAGE: u8 = 0x03;
const USER_DISK: u8 = 0xF1;

/// What a flash file given by itself is of an edition's files ([`part_of`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnginePart {
    /// The modem's image, which states its own version and not its engine's.
    Modem,
    /// The core of this version of the engine, the phone's software itself.
    Core(String),
    /// A variant of this version, and whether a user disk of its number goes with it.
    Variant {
        /// The engine's version.
        version: String,
        /// Whether a user disk goes with it.
        disk: bool,
    },
    /// A user disk, with its version where its name carries one.
    UserDisk(Option<String>),
}

/// What the flash file `name` with the bytes `file` is of the phone `designator`'s (`"RA-2"`), a phone with an
/// application engine: the phone by the start of its name ([`Pool::editions`]'s rule for files no product code names),
/// what it is by its images. `None` for a file of another name or form.
#[must_use]
pub fn part_of(designator: &str, name: &str, file: &[u8]) -> Option<EnginePart> {
    if !is_named_for(designator, name) || file.first() != Some(&CONTAINER) {
        return None;
    }
    Some(match what_is(file) {
        Is::Core(version) => EnginePart::Core(version),
        Is::Variant { version, disk } => EnginePart::Variant { version, disk },
        Is::UserDisk => EnginePart::UserDisk(version_named(designator, name)),
        Is::NoEngineFile => EnginePart::Modem,
    })
}

/// Whether the flash file `name` is named for the phone `designator`: its letters and digits, then no digit, as its
/// packages spell it (`RA2n5227.c01`, `RM12mPR4.10.0.c1u`) \[C:fw\].
#[must_use]
pub fn is_named_for(designator: &str, name: &str) -> bool {
    let start: String = designator.chars().filter(char::is_ascii_alphanumeric).collect();
    let same = name.get(..start.len()).is_some_and(|n| n.eq_ignore_ascii_case(&start));
    let rest = name.get(start.len()..).and_then(|r| r.chars().next());
    same && rest.is_some_and(|c| !c.is_ascii_digit()) && name.contains('.') && !is_settings(name)
}

/// The digits of `name` after those of the phone `designator`.
fn digits_of(designator: &str, name: &str) -> String {
    let start = designator.chars().filter(char::is_ascii_alphanumeric).count();
    name.chars().skip(start).filter(char::is_ascii_digit).collect()
}

/// The engine's version the name of a phone's user disk carries: four digits, one of the major number, two of the minor
/// and one of the last (`5.22(7)` of `RA2n5227.u16`) \[C:fw: every user disk of the 9500's packages\].
fn version_named(designator: &str, name: &str) -> Option<String> {
    let (stem, _) = name.rsplit_once('.')?;
    let digits = digits_of(designator, stem);
    let (major, rest) = digits.split_at_checked(1).filter(|_| digits.len() == 4)?;
    let (minor, last) = rest.split_at_checked(2)?;
    Some(format!("{major}.{minor}({last})"))
}

/// What a flash file is of an engine's, by its images.
enum Is {
    /// A core of this version.
    Core(String),
    /// A variant of this version, and whether a user disk of its own goes with it.
    Variant { version: String, disk: bool },
    /// A user disk.
    UserDisk,
    /// None of them.
    NoEngineFile,
}

/// What the flash file `file` is.
fn what_is(file: &[u8]) -> Is {
    let mut disk = false;
    for (partition, data) in images(file) {
        match (partition, text_of(data).and_then(version_in)) {
            (SYSTEM, Some(version)) => return Is::Core(version),
            // the 9500's, which states its version as `05.22(07)`, has its user disk apart
            (LANGUAGE, Some(version)) => {
                let disk = version.contains('(');
                return Is::Variant { version, disk };
            }
            (USER_DISK, _) => disk = true,
            _ => {}
        }
    }
    if disk { Is::UserDisk } else { Is::NoEngineFile }
}

/// The images of an engine's flash file: each its partition and its data; none for a file of another form.
fn images(file: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let head = file.get(1..5).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    let mut rest = head
        .and_then(|n| file.get((n as usize).checked_add(5)?..))
        .unwrap_or_default();
    core::iter::from_fn(move || {
        let (head, data) = rest
            .split_at_checked(RECORD.0)
            .filter(|(h, _)| h.first() == Some(&RECORD.1))?;
        let len = u32::from_be_bytes(head.get(8..12)?.try_into().ok()?) as usize;
        let (data, next) = data.split_at_checked(len)?;
        rest = next;
        Some((*head.get(6)?, data))
    })
}

/// The most entries of a file system that are read; the phones' have about 1,100.
const ENTRIES_MAX: usize = 0x4000;

/// A file of a file system in the engine's chip: its place, counted from the core's file system on, and its size.
type Place = (u32, u32);

/// The files a file system in the engine's chip lists.
struct Listed {
    /// Those it holds itself.
    own: BTreeSet<Place>,
    /// Those it takes from the one before it: a variant's from its core's.
    others: Vec<Place>,
}

impl Listed {
    /// Of the file system in the engine's flash file `file`, of which no more than its directories is read; `None` where
    /// it has none that reads to its end.
    fn of(file: &Source) -> Option<Listed> {
        const HEADS: u64 = (RECORD.0 + rofs::HEADER_LEN) as u64;
        let head = read_upto(file, 0, 5).ok()?;
        let (&CONTAINER, n) = head.split_first()? else {
            return None;
        };
        let mut at = u64::from(u32::from_be_bytes(n.try_into().ok()?)).checked_add(5)?;
        loop {
            let start = read_upto(file, at, HEADS).ok()?;
            let (head, image) = start.split_at_checked(RECORD.0)?;
            if head.first() != Some(&RECORD.1) {
                return None;
            }
            let data = at.checked_add(RECORD.0 as u64)?;
            if let Some(h) = RofsHeader::parse(image) {
                let origin = rofs::origin(&h);
                let end = h
                    .file_entries_offset
                    .checked_add(h.file_entries_size)?
                    .checked_sub(origin)?;
                let directories = read_upto(file, data, u64::from(end)).ok()?;
                let listing = rofs::listing(&directories, &h, origin, ENTRIES_MAX);
                if listing.stop.is_some() {
                    return None;
                }
                let places = listing.files().filter(|f| f.address != u32::MAX);
                let places = places.map(|f| (f.address.wrapping_add(origin), f.size));
                let (own, others) = places.partition::<Vec<_>, _>(|(place, _)| *place >= origin);
                let own = own.into_iter().collect();
                return Some(Listed { own, others });
            }
            at = data.checked_add(u64::from(u32::from_be_bytes(head.get(8..12)?.try_into().ok()?)))?;
        }
    }
}

/// The file systems of the engine's flash files, each read once.
#[derive(Default)]
struct FileSystems(BTreeMap<NodeId, Option<Listed>>);

impl FileSystems {
    /// Of the flash file `n`.
    fn read(&mut self, s: &Session, n: NodeId) {
        let of = || Listed::of(s.node(n).ok()?.source.as_ref()?);
        self.0.entry(n).or_insert_with(of);
    }

    /// Whether the variant `variant` was made for the core `core`: every file its file system takes from the core's lies
    /// there, at its place and with its size. So it is with every variant but 23, which take 785 of their 863 files from
    /// places they are not at: the phone finds none of its programs, and its display stays white \[C:fw: every variant of
    /// the 9500's packages; C:run: those 23\]. Files that list none, as the 7710's variants, say nothing against each
    /// other.
    fn fit(&mut self, s: &Session, core: NodeId, variant: NodeId) -> bool {
        self.read(s, variant);
        if self.0.get(&variant).is_none_or(Option::is_none) {
            return true;
        }
        self.read(s, core);
        let of = |n: &NodeId| self.0.get(n).and_then(Option::as_ref);
        let Some((core, variant)) = of(&core).zip(of(&variant)) else {
            return true;
        };
        variant.others.iter().all(|f| core.own.contains(f))
    }
}

/// The text an image's head states it is by; `None` for data that begins no image.
fn text_of(data: &[u8]) -> Option<&str> {
    let text = data
        .strip_prefix(&IMAGE.0.to_le_bytes())
        .and_then(|_| data.get(IMAGE.1))?;
    core::str::from_utf8(text.split(|b| *b == 0).next()?).ok()
}

/// The version an engine's flash file states in the head of its image, a core's system or a variant's language: `4.10.0`
/// of `V4.10.0 0538 RM-12`, `05.22(07)` of `001C03110505.22(07)` (a number, what the image is, its date, its version)
/// \[C:fw: every core and variant of both phones\]. The letter of a region's core (`Vc4.58.0`: China's) is no part of it:
/// its product codes tell its editions apart. A last number left out is 0 (`3.26.0` of the core `V3.26 …`, whose variants
/// state `3.26.0`). `None` for a file that holds neither.
#[must_use]
pub fn stated_version(file: &[u8]) -> Option<String> {
    match what_is(file) {
        Is::Core(version) | Is::Variant { version, .. } => Some(version),
        Is::UserDisk | Is::NoEngineFile => None,
    }
}

/// The version in an image's own text ([`stated_version`]).
fn version_in(text: &str) -> Option<String> {
    let version = if let Some(rest) = text.strip_prefix('V') {
        let rest = rest.trim_start_matches(|c: char| c.is_ascii_lowercase());
        rest.split(' ').next()?
    } else {
        let (number, rest) = text.split_at_checked(3)?;
        let (kind, rest) = rest.split_at_checked(1)?;
        let (date, version) = rest.split_at_checked(6)?;
        let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
        if !digits(number) || !digits(date) || digits(kind) {
            return None;
        }
        version
    };
    let plain = |b: u8| b.is_ascii_digit() || b".()".contains(&b);
    let dots = version.matches('.').count();
    let whole = dots > 1 || version.contains('(');
    (dots > 0 && version.bytes().all(plain)).then(|| format!("{version}{}", if whole { "" } else { ".0" }))
}
