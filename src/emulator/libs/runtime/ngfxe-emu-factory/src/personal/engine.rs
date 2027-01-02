// SPDX-License-Identifier: MPL-2.0

//! The builds of a phone with an application engine (the 7710's, the 9500's) in whatever a person gives: installers,
//! archives of them, their files unpacked.
//!
//! Such a phone's packages are read together ([`ngfxe_fw_facade::package::Pool`]), since one version's files lie in
//! several of them: every edition their product codes name is an entry of its version's table of variants, whether or
//! not all its files are here. A version is the engine's ([`ngfxe_catalogue::engine`]): a registered build's, whose
//! editions are its variants, or one no product lists ([`Unlisted`]).
//!
//! A die is laid from the files of its edition alone, a set named after the modem's image as an unpacked package's is,
//! with the flash loader found among the files given by its digest. The registered build's own die goes by its
//! installer where that is given whole ([`super::installers_of`]).
//!
//! Flash files given loose are members of a set, each by its content ([`part`]): the core and a variant state their
//! engine's version, a user disk's is in its name, and the modem's image, which states its own, goes with whichever
//! version's files lie beside it ([`Identified::modem_of`]).

use ngfxe_catalogue::{CATALOGUE, engine, ids};
use ngfxe_desc::{Build, FirmwarePairing, ImageRole, LoaderPin, PmSource, Product};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::Session;
use ngfxe_fw_facade::package::{Edition, EngineFile, EnginePart, PackageVariant, Pool, number_of};

use super::identify::{FileKind, Identified, MemberKind, SetMember, base, firmware_of};
use super::installers::{Given, Holds, Packages, installers_of};
use super::offers::{Offer, OfferKind, Offered};
use crate::inputs::{Package, is_loader, loader_wanted, open_beside};
use crate::recipe::{BuildRecipe, NoLibrary, for_another, for_variant, packs_tested};
use crate::stamp::fingerprint;
use crate::support::FileRole;
use crate::unlisted::{Members, Unlisted};
use crate::variant::{self, Variant};

/// The products whose builds these are, each with the pairing its packages are read by.
fn products() -> impl Iterator<Item = (&'static Product, &'static FirmwarePairing)> {
    CATALOGUE.products().filter_map(|p| {
        let by_engine = |f: &&FirmwarePairing| f.package.is_some_and(engine::is_by_engine);
        p.pairings.iter().find(by_engine).map(|f| (p, f))
    })
}

/// Whether `id` is the id of a build of a phone with an application engine, registered or not.
pub(crate) fn is_one(id: &str) -> bool {
    products().any(|(p, _)| p.builds.iter().any(|b| b.id == id))
        || Unlisted::by_id(id).is_some_and(|u| engine::is_by_engine(u.rule))
}

/// The number of `product`'s reference variant's files (`01` of `RA2n5227.l01`), as its builds' pins name them.
fn reference_number(product: &'static Product) -> Option<&'static str> {
    let pins = product.shared_builds().find_map(|b| b.pins)?;
    number_of(pins.members_of(ImageRole::Ape).nth(1)?)
}

/// Which build an edition is of.
#[derive(Clone, Copy)]
enum Of {
    /// A registered one.
    Registered(&'static Product, &'static Build),
    /// One no product lists.
    Unlisted(Unlisted),
}

/// A build some of whose files are among those given.
pub(super) struct EngineBuild {
    of: Of,
    /// Its editions, by their lowest product codes.
    editions: Vec<Edition>,
    /// The one of a registered build that is its tested variant: it lays the files the build's pins name, and those here
    /// are the tested image's ([`packs_tested`]).
    tested: Option<usize>,
}

impl EngineBuild {
    /// Its id.
    fn id(&self) -> String {
        match self.of {
            Of::Registered(_, b) => String::from(b.id),
            Of::Unlisted(u) => u.id(),
        }
    }

    /// Its product's designator and its version, for a person (`RA-2 MCU 05.22(01)`).
    fn words(&self) -> String {
        match self.of {
            Of::Registered(p, b) => {
                let firmware = ngfxe_catalogue::support::firmware_text(b).unwrap_or_default();
                format!("{} MCU {firmware}", p.designator)
            }
            Of::Unlisted(u) => format!("{} MCU {}, {}", u.product.designator, u.firmware(), variant::NOT_TESTED),
        }
    }

    /// Its phone and its version, for a person who still has to add a file (`The Nokia 9500 Communicator's 05.22(01)`).
    fn version(&self) -> String {
        let (product, firmware) = match self.of {
            Of::Registered(p, b) => (p, ngfxe_catalogue::support::firmware_text(b).unwrap_or_default()),
            Of::Unlisted(u) => (u.product, u.firmware()),
        };
        let firmware = firmware.trim_start_matches("V ");
        format!("The {}'s {firmware}", product.model_name())
    }

    /// The flash loader its lay needs, and whether another phone's package holds it.
    fn loader(&self) -> Option<(LoaderPin, bool)> {
        let (product, rule) = match self.of {
            Of::Registered(p, b) => (p, p.package_of(b)?.1),
            Of::Unlisted(u) => (u.product, u.rule),
        };
        let pin = rule.loader.as_ref()?.value()?;
        Some((pin, ngfxe_catalogue::support::loader_apart(product, rule).is_some()))
    }

    /// Its table of variants: an entry for each edition.
    fn table(&self) -> Vec<PackageVariant> {
        self.editions.iter().map(Edition::entry).collect()
    }

    /// The entry of `table` that is the product's reference variant: a registered build's tested one, of another the one
    /// with the product's reference code, or, of files no code names, with its number.
    fn reference(&self, table: &[PackageVariant]) -> Option<usize> {
        match self.of {
            Of::Registered(..) => self.tested,
            Of::Unlisted(u) => u.reference_entry(table).or_else(|| {
                let number = reference_number(u.product)?;
                let its = |e: &PackageVariant| e.rows.is_empty() && e.letter.as_deref() == Some(number);
                table.iter().position(its)
            }),
        }
    }

    /// The edition of a registered build that is its tested variant ([`EngineBuild::tested`]).
    fn tested_edition(&self, s: &Session) -> Option<usize> {
        let Of::Registered(_, build) = self.of else {
            return None;
        };
        let pins = build.pins?;
        let mcu = pins.member(ImageRole::Mcu).into_iter();
        let pinned: Vec<&str> = mcu.chain(pins.members_of(ImageRole::Ape)).collect();
        let lays = |e: &Edition| {
            let names: Vec<&str> = e.files().map(|f| f.name.as_str()).collect();
            names.len() == pinned.len() && names.iter().zip(&pinned).all(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        let i = self.editions.iter().position(lays)?;
        let e = self.editions.get(i)?;
        let file = |_: ImageRole, name: &str| {
            let f = e.files().find(|f| f.name.eq_ignore_ascii_case(name))?;
            ngfxe_fw_facade::package::bytes(s, f.at?).ok()
        };
        packs_tested(build, file).then_some(i)
    }

    /// The package known to hold the file `name`, for a person who lacks it.
    fn holder(&self, name: &str) -> Option<&'static str> {
        let (pin, _) = self.loader()?;
        pin.holder(name)
    }

    /// What the edition `e` lacks, for a person: each package known to hold some of it, with those files' names, then
    /// the files no package is known for (`RA-2_v_43.0_CCS_MCU_5.22_emea.exe for RA2_5221.4900 and RA2n5221.c01`). One
    /// whose name a file here has, made for another build of the version, says so.
    fn lacks(&self, e: &Edition) -> Option<String> {
        let mut by: Vec<(Option<&str>, Vec<String>)> = Vec::new();
        for f in e.files().filter(|f| f.at.is_none()) {
            let package = self.holder(&f.name);
            let name = if f.of_another_build {
                format!(
                    "another {} (the one here was made for another build of this version)",
                    f.name
                )
            } else {
                f.name.clone()
            };
            match by.iter_mut().find(|(p, _)| *p == package) {
                Some((_, names)) => names.push(name),
                None => by.push((package, vec![name])),
            }
        }
        let of_package = |(package, names): (Option<&str>, Vec<String>)| {
            let names = names.join(" and ");
            package.map_or_else(|| names.clone(), |p| format!("{p} for {names}"))
        };
        let mut words: Vec<String> = by.into_iter().map(of_package).collect();
        if e.modem.is_none() {
            words.push(String::from("the modem's software"));
        }
        if e.engine.len() < 2 && e.engine.iter().all(|f| f.at.is_some()) {
            words.push(String::from("a language file"));
        }
        (!words.is_empty()).then(|| words.join(", and "))
    }

    /// The package that holds what its editions lack most often, the phone's software itself where that is known.
    fn first_lacking(&self) -> Option<&'static str> {
        let core = self.editions.iter().filter_map(|e| e.engine.first());
        let other = self.editions.iter().flat_map(Edition::files);
        core.chain(other)
            .filter(|f| f.at.is_none())
            .find_map(|f| self.holder(&f.name))
    }

    /// The edition of the variant `slug` by its place in the table; for `None` the one laid where nobody chooses: the
    /// reference variant's, else the first whole one with the number of the product's reference variant (`01` of
    /// `RA2n5227.l01`), else the first whole one, else the first.
    ///
    /// # Errors
    /// In words: no edition is so named, or several are.
    fn choose(&self, slug: Option<&str>) -> Result<usize, String> {
        let table = self.table();
        if let Some(slug) = slug {
            return variant::pick(&table, slug);
        }
        let product = match self.of {
            Of::Registered(p, _) => p,
            Of::Unlisted(u) => u.product,
        };
        let number = reference_number(product);
        let whole = |fits: &dyn Fn(&PackageVariant) -> bool| table.iter().position(|e| e.complete && fits(e));
        let first = whole(&|e| number.is_some() && e.letter.as_deref() == number).or_else(|| whole(&|_| true));
        Ok(self.reference(&table).or(first).unwrap_or_default())
    }

    /// The recipe of the edition at `i` of the table as its own files lay it: a set, named after the modem's image.
    ///
    /// # Errors
    /// In words: a file it lacks, with the package known to hold it.
    fn recipe(&self, i: usize) -> Result<BuildRecipe, String> {
        let table = self.table();
        let (e, edition) = table.get(i).zip(self.editions.get(i)).ok_or_else(|| self.words())?;
        if let Some(lacks) = self.lacks(edition) {
            return Err(format!("{} also needs {lacks}", self.version()));
        }
        let v = Variant::of_entry(e).ok_or_else(|| format!("{}: that variant lacks a file", self.words()))?;
        let reference = self.reference(&table) == Some(i);
        let r = match self.of {
            Of::Registered(p, b) => {
                let recipe_of = if reference { for_variant } else { for_another };
                recipe_of(p, b, &v, PmSource::ProductFile, &NoLibrary)
                    .ok_or_else(|| format!("{}: no recipe of that variant", self.words()))?
            }
            Of::Unlisted(u) => {
                let mcu = v.mcu.clone().unwrap_or_default();
                let m = Members {
                    installer: mcu.clone(),
                    dpc: None,
                    mcu,
                    ucp: String::new(),
                    ppm: String::new(),
                    nai: None,
                };
                u.recipe(m, v, reference)?
            }
        };
        Ok(r.of_unpacked())
    }
}

/// What a person's files hold of these phones' software.
pub(super) struct Engines {
    s: Session,
    pool: Pool,
    builds: Vec<EngineBuild>,
}

/// The builds of these phones in `files`; `None` where there is none.
pub(super) fn read<B: AsRef<[u8]>>(files: &[(String, B)]) -> Option<Engines> {
    let s = crate::unpack::session().ok()?;
    let d = DefaultCtx::default();
    let given: Vec<_> = files
        .iter()
        .filter_map(|(path, bytes)| Some((path.clone(), open_beside(&s, base(path), bytes.as_ref()).ok()?)))
        .collect();
    let pool = Pool::of(&s, &given, &d.ctx()).ok()?;
    let mut builds: Vec<EngineBuild> = Vec::new();
    for (product, pairing) in products() {
        for e in pool.editions(&s, product.designator) {
            let Some(version) = e.version.as_deref().and_then(engine::version_of) else {
                continue;
            };
            let of = match engine::registered(product, version) {
                Some(b) => Of::Registered(product, b),
                None => match Unlisted::new(product, pairing, version) {
                    Some(u) => Of::Unlisted(u),
                    None => continue,
                },
            };
            let mut build = EngineBuild {
                of,
                editions: vec![e],
                tested: None,
            };
            match builds.iter_mut().find(|b| b.id() == build.id()) {
                Some(b) => b.editions.append(&mut build.editions),
                None => builds.push(build),
            }
        }
    }
    for b in &mut builds {
        b.tested = b.tested_edition(&s);
    }
    (!builds.is_empty()).then_some(Engines { s, pool, builds })
}

impl Engines {
    /// The build `id`.
    fn build(&self, id: &str) -> Option<&EngineBuild> {
        self.builds.iter().find(|b| b.id() == id)
    }

    /// The file `f`'s bytes.
    fn bytes(&self, f: &EngineFile) -> Option<Given> {
        Some((f.name.clone(), ngfxe_fw_facade::package::bytes(&self.s, f.at?).ok()?))
    }

    /// The recipe of `b`'s edition at `i` with its packages: its files as a set, and the flash loader.
    ///
    /// # Errors
    /// In words: a file it lacks, or the package with the flash loader, still to give.
    fn laid(&self, b: &EngineBuild, i: usize) -> Result<(BuildRecipe, Packages), String> {
        let r = b.recipe(i)?;
        let edition = b.editions.get(i).ok_or_else(|| b.words())?;
        let mut files: Vec<Given> = edition.files().filter_map(|f| self.bytes(f)).collect();
        let l = r
            .loader
            .as_deref()
            .ok_or_else(|| format!("{}: no flash loader is known", b.words()))?;
        let found = l.pin.members.iter().find_map(|m| {
            self.pool.named(m).find_map(|n| {
                let bytes = ngfxe_fw_facade::package::bytes(&self.s, n).ok()?;
                is_loader(&l.pin, &fingerprint(&bytes)).then(|| (String::from(*m), bytes))
            })
        });
        let found = found.ok_or_else(|| loader_wanted(&r, l))?;
        let loader = if r.loader_apart().is_some() {
            Package::Set(vec![found])
        } else {
            files.push(found);
            Package::Set(files.clone())
        };
        let packages = Packages {
            loader: Some(loader),
            ..Package::Set(files).into()
        };
        Ok((r, packages))
    }
}

/// The recipe of the die `die` (a build of these phones, [`is_one`]) with its packages from the files given; `None`
/// where they hold nothing of it.
///
/// # Errors
/// In words: what is still to give, or no variant is so named.
pub(super) fn laid(die: &str, files: &[Given]) -> Option<Result<(BuildRecipe, Packages), String>> {
    let d = ids::read_die_id(die);
    // the registered build's own die goes by its installer, or its files unpacked, where they are the tested ones
    if d.variant.is_none()
        && let Some(r) = crate::find(die)
        && let Some(given) = installers_of(d.build, files).filter(super::Installers::has_tested)
    {
        return Some(given.laid(r));
    }
    let held = read(files)?;
    let b = held.build(d.build)?;
    Some(b.choose(d.variant).and_then(|i| held.laid(b, i)))
}

/// The recipe of the variant `variant` (a product code, a group's name, a die id's slug; the reference one for `None`)
/// of `build`, a build of a phone with an application engine, as the files given lay it; `None` for every other build,
/// and where the files hold nothing of it.
///
/// # Errors
/// In words: no variant is so named, or a file it lacks is still to give.
#[must_use]
pub fn engine_recipe(build: &str, variant: Option<&str>, files: &[Given]) -> Option<Result<BuildRecipe, String>> {
    if !is_one(build) {
        return None;
    }
    let held = read(files)?;
    let b = held.build(build)?;
    Some(b.choose(variant).and_then(|i| b.recipe(i)))
}

/// The table of variants of every build of these phones the files hold.
pub(super) fn tables(files: &[Given]) -> Vec<Offered> {
    let builds = read(files).map(|e| e.builds).unwrap_or_default();
    builds
        .iter()
        .map(|b| {
            let entries = b.table();
            Offered {
                build: b.id(),
                reference: b.reference(&entries),
                own: entries.len(),
                entries,
            }
        })
        .collect()
}

/// The variants `files` offer for the build `id` of these phones, the one laid where nobody chooses first; `None` where
/// they hold nothing of it.
pub(super) fn offers(id: &str, files: &[Given]) -> Option<Vec<Offer>> {
    let held = read(files)?;
    let b = held.build(id)?;
    let table = b.table();
    let reference = b.reference(&table);
    let one = |(i, (e, edition)): (usize, (&PackageVariant, &Edition))| {
        let slug = ids::variant_slug(e.code.as_deref(), e.letter.as_deref());
        let reference = reference == Some(i);
        let die = if reference {
            String::from(id)
        } else {
            ids::variant_die_id(id, slug.as_deref(), PmSource::ProductFile)
        };
        Offer {
            die,
            slug,
            code: e.code.clone(),
            rows: e.rows.clone(),
            letter: e.letter.clone(),
            languages: e.languages.clone(),
            reference,
            complete: edition.is_whole(),
            lacks: b.lacks(edition),
            kind: kind_of(e),
        }
    };
    let first = b.choose(None).ok()?;
    let mut offers: Vec<Offer> = table.iter().zip(&b.editions).enumerate().map(one).collect();
    if first < offers.len() {
        let lead = offers.remove(first);
        offers.insert(0, lead);
    }
    Some(offers)
}

/// The kind of an edition: the 9500's variants of three digits (`l101` to `l165`) are made for an operator, and a row
/// that names a country, or a country's variant (`CV`), is a country's \[C:fw: the groups of every product code of both
/// phones\].
fn kind_of(e: &PackageVariant) -> OfferKind {
    if e.letter.as_deref().is_some_and(|n| n.len() > 2) {
        return OfferKind::Operator;
    }
    let country = |g: &str| {
        let words: Vec<String> = g
            .split(|c: char| !c.is_ascii_alphanumeric())
            .map(str::to_lowercase)
            .collect();
        words.iter().any(|w| w == "cv")
            || (words.iter().any(|w| w == "country") && words.iter().any(|w| w.starts_with('v')))
    };
    if !e.rows.is_empty() && e.rows.iter().all(|r| r.group.as_deref().is_some_and(country)) {
        OfferKind::Country
    } else {
        OfferKind::Standard
    }
}

/// A flash file of these phones given loose, by its content.
pub(super) struct Part {
    product: &'static Product,
    /// Its name.
    name: String,
    is: EnginePart,
    /// The build it is of; `None` for the modem's image, and for a user disk whose name carries no version.
    build: Option<String>,
}

/// What the flash file `name` with `bytes` is of these phones'; `None` for a file of none of them.
pub(super) fn part(name: &str, bytes: &[u8]) -> Option<Part> {
    products().find_map(|(product, pairing)| {
        let is = ngfxe_fw_facade::package::part_of(product.designator, name, bytes)?;
        let version = match &is {
            EnginePart::Core(v) | EnginePart::Variant { version: v, .. } => Some(v),
            EnginePart::UserDisk(v) => v.as_ref(),
            EnginePart::Modem => None,
        };
        let build = version.and_then(|v| engine::version_of(v)).and_then(|v| {
            let registered = engine::registered(product, v).map(|b| String::from(b.id));
            registered.or_else(|| Unlisted::new(product, pairing, v).map(|u| u.id()))
        });
        Some(Part {
            product,
            name: String::from(name),
            is,
            build,
        })
    })
}

/// Whether `name` is a flash file's that may be one of these phones' ([`part`]): by the start of its name, so that no
/// other phone's file is read for it.
pub(super) fn may_be_part(name: &str) -> bool {
    products().any(|(p, _)| ngfxe_fw_facade::package::is_named_for(p.designator, name))
}

/// The registered builds of the phone whose own packages hold the flash loader that `name` with `bytes` is, by its
/// digest; empty for every other file.
pub(super) fn loader_of(name: &str, bytes: &[u8]) -> Vec<String> {
    let own = |(p, f): &(&'static Product, &'static FirmwarePairing)| {
        let rule = f
            .package
            .filter(|r| ngfxe_catalogue::support::loader_apart(p, r).is_none())?;
        let pin = rule.loader.as_ref()?.value()?;
        let named = pin.members.iter().any(|m| m.eq_ignore_ascii_case(name));
        (named && is_loader(&pin, &fingerprint(bytes))).then_some(*p)
    };
    products().filter_map(|x| own(&x)).flat_map(registered_ids).collect()
}

/// The builds `product` registers, by their ids.
fn registered_ids(product: &'static Product) -> impl Iterator<Item = String> {
    let pinned = product.shared_builds().filter(|b| b.pins.is_some());
    pinned.map(|b| String::from(b.id))
}

impl Part {
    /// It as a member of a set, its variant's number in the place of a pack's letter.
    pub(super) fn member(&self) -> SetMember {
        let kind = match self.is {
            EnginePart::Modem => MemberKind::MainImage,
            EnginePart::Core(_) => MemberKind::EngineCore,
            EnginePart::Variant { .. } => MemberKind::LanguagePack,
            EnginePart::UserDisk(_) => MemberKind::ContentPack,
        };
        let is_pack = matches!(kind, MemberKind::LanguagePack | MemberKind::ContentPack);
        let pack = number_of(&self.name).filter(|_| is_pack);
        SetMember {
            kind,
            name: self.name.clone(),
            builds: self.build.iter().cloned().collect(),
            pack: pack.map(String::from),
            reference: pack.map(|n| reference_number(self.product) == Some(n)),
        }
    }

    /// The registered builds of its phone, where it is the modem's image: with which of the phone's versions it goes,
    /// it does not say.
    pub(super) fn modem_of(&self) -> Vec<String> {
        let of = (self.is == EnginePart::Modem).then_some(self.product);
        of.into_iter().flat_map(registered_ids).collect()
    }

    /// What it is, for a person.
    pub(super) fn words(&self) -> String {
        let number = number_of(&self.name).map(|n| format!(" ({n})")).unwrap_or_default();
        let (what, more) = match self.is {
            EnginePart::Modem => ("the modem's software", String::new()),
            EnginePart::Core(_) => ("the phone's software", String::from(" (its main flash file)")),
            EnginePart::Variant { .. } => ("a language file", number),
            EnginePart::UserDisk(_) => ("the user disk of a language file", number),
        };
        let firmware = self.build.as_deref().and_then(firmware_of);
        let untested = self.build.as_deref().is_some_and(|b| CATALOGUE.build(b).is_none());
        let of = match firmware {
            Some(f) if untested => format!("{} {f}, {}", self.product.designator, variant::NOT_TESTED),
            Some(f) => format!("{} {f}", self.product.designator),
            None => String::from(self.product.designator),
        };
        let beside = if self.is == EnginePart::Modem {
            ". It goes with more than one version: add the other files of yours"
        } else {
            ""
        };
        format!("{what}{more} of the {of}{beside}")
    }
}

/// What `files` are, `held` what they hold of registered builds ([`super::installers::installers_hold`]); `None` where
/// they hold no edition of these phones. Files with an edition whole are its package; others, whose every edition lacks
/// a file another package holds (the later packages' variants without their core), are a second one. Flash files without
/// a product code's file are a set's, each told for what it is ([`part`]), where they make no edition whole, and always
/// where they lie in a `folder` as they are: `None` too. In an installer they are a package's all the same: a region's
/// own one brings a language file beside codes whose files are all in another \[C:fw: the 9500's 42.1\].
pub(super) fn identify<B: AsRef<[u8]>>(
    files: &[(String, B)],
    held: &[(String, Holds)],
    folder: bool,
) -> Option<Identified> {
    let all = read(files)?;
    let is_whole = |b: &&EngineBuild| b.editions.iter().any(Edition::is_whole);
    let mut editions = all.builds.iter().flat_map(|b| &b.editions);
    let installed = files.iter().any(|(_, b)| b.as_ref().starts_with(b"MZ"));
    let loose = !installed && (folder || !all.builds.iter().any(|b| is_whole(&b)));
    if loose && editions.all(|e| e.rows.is_empty()) {
        return None;
    }
    let (whole, parts): (Vec<&EngineBuild>, Vec<&EngineBuild>) = all.builds.iter().partition(is_whole);
    let words = |of: &[&EngineBuild]| of.iter().map(|b| b.words()).collect::<Vec<_>>().join("; ");
    let (role, what) = if whole.is_empty() {
        let software = parts.iter().find_map(|b| b.first_lacking());
        let software = software.map(|p| format!(", which is in {p}")).unwrap_or_default();
        (
            FileRole::VariantInstaller,
            format!(
                "a second installer ({}): languages without the phone's software{software}",
                words(&parts)
            ),
        )
    } else {
        let loader = |b: &&&EngineBuild| !held.iter().any(|(id, h)| *h == Holds::Loader && *id == b.id());
        let apart = whole
            .iter()
            .filter(loader)
            .find_map(|b| b.loader().filter(|(_, apart)| *apart));
        let apart = apart.map(|(pin, _)| format!("; its flash loader is in a package of the {}", pin.of));
        (
            FileRole::Installer,
            format!(
                "a data package installer ({}){}",
                words(&whole),
                apart.unwrap_or_default()
            ),
        )
    };
    // another phone's package among them has the flash loader of those whose own packages have none
    let loads = held.iter().any(|(_, h)| *h == Holds::Loader);
    let takes = |b: &&EngineBuild| loads && b.loader().is_some_and(|(_, apart)| apart);
    Some(Identified {
        role: Some(role),
        what,
        builds: whole.iter().chain(&parts).map(|b| b.id()).collect(),
        members: Vec::new(),
        without_variant: Vec::new(),
        loader_of: all.builds.iter().filter(takes).map(EngineBuild::id).collect(),
        modem_of: Vec::new(),
        without_software: parts
            .iter()
            .map(|b| (b.id(), b.first_lacking().map(String::from)))
            .collect(),
        kind: FileKind::Unknown,
    })
}
