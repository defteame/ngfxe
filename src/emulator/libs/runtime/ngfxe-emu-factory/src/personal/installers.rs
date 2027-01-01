// SPDX-License-Identifier: MPL-2.0

//! A build's installers among a person's files: the one with its main image; for a version whose reference variant lies
//! in a package of its own (`BuildPins::variant_package`), the second one that holds it; and for one whose own package
//! lacks the flash loader its lay writes a medium with (`PackageRule::loader_apart`), another phone's package that
//! holds it. Which file is which is read from what each holds, never from its name; a refusal names the one still to
//! give by its package's usual name.
//!
//! The files of a package unpacked, loose, in a folder or in an archive, are a set ([`crate::set`]), each known by what
//! it states. The tested files of a build made by name only ([`only_by_name`]) are taken by the names its pins give them
//! ([`unpacked`]), held to their digests ([`are_tested`]): the lay of a phone with an application engine reads files that
//! state too little for a set. Other files of such a phone under those names, another package's, are a set as well.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::{Build, ImageRole, LoaderPin, Product};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{Error, NodeId, OpCtx};
use ngfxe_fw_facade::Session;
use ngfxe_fw_facade::package::PackageVariant;

use super::identify::{base, firmware_of, is_archive};
use super::offers::Offered;
use crate::inputs::{Package, is_ini, is_loader, loader_in, loader_wanted, open_beside, open_package};
use crate::procedure::dct4::before_extract_delay;
use crate::recipe::{BuildRecipe, NoLibrary, of_or_by_name, only_by_name, packs_tested};
use crate::stamp::fingerprint;
use crate::variant::{default_entry, reference_entry};

/// What of a registered build's package an installer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    /// Every member.
    Whole,
    /// The main image without the reference variant, which a second installer holds.
    MainImage,
    /// The reference variant without the main image.
    Variant,
    /// The main image with other variants than the reference one: another region's package, an operator's.
    Others,
    /// The main image with the files a flash loader writes (`Loader::files`) of other variants than the reference one
    /// alone: nothing is built from it.
    OtherVariants,
    /// The flash loader the build takes from another phone's package.
    Loader,
}

/// The registered builds whose flash files the package `bytes` holds by their names, and what of each ([`Holds`]): the
/// MCU image, the language pack, the content, the NAI file; a member a recipe names none of (a lay's that lays no
/// content) is not looked for. It is an installer, or an archive (`.zip`, `.7z`, `.rar`) of one, of a build's two, or of
/// their unpacked files. A part of a build's members counts only where its pins name a second installer, or where
/// the package's table names other variants it holds whole ([`Holds::Others`]). Each build's
/// recipe is its reference recipe, or the one its procedure makes by name only ([`of_or_by_name`]: the catalogue's
/// builds and their procedures say which), so a person's own package of a build in bring-up is identified and built as
/// any other's. An archive holding a build's main image without its reference packs is a set of files
/// (`identify_loose`). The flash loader a build takes from another phone's package is looked for too, and is a line of
/// its own: one archive may hold it beside the build's own package, and it may be given alone, unpacked.
pub(super) fn installer_holds(name: &str, bytes: &[u8]) -> Vec<(String, Holds)> {
    open_package(name, bytes).map_or_else(|_| Vec::new(), |(s, root)| package_holds(&s, root, (name, bytes)))
}

/// [`installer_holds`] of the file `given` (its name, its bytes), opened as `root` of `s`.
pub(super) fn package_holds(s: &Session, root: NodeId, given: (&str, &[u8])) -> Vec<(String, Holds)> {
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    CATALOGUE
        .builds()
        .filter_map(|(p, b)| of_or_by_name(p, b, &NoLibrary))
        .flat_map(|r| {
            let apart = r
                .loader_apart()
                .and_then(|l| loader_given(s, root, given, &l.pin, &ctx));
            let held = holds(s, root, &r, &ctx);
            let held = held.or_else(|| holds_unpacked(s, root, &r, given.1, &ctx).then_some(Holds::Whole));
            held.into_iter()
                .chain(apart.map(|_| Holds::Loader))
                .map(move |h| (r.build.clone(), h))
        })
        .collect()
}

/// What the installers and archives among `files` hold ([`installer_holds`]), each build once: both of a build's two
/// installers are its whole package.
pub(super) fn installers_hold(files: &[Given]) -> Vec<(String, Holds)> {
    let mut all: Vec<(String, Holds)> = Vec::new();
    for (name, bytes) in files {
        // of the files unpacked, only a flash loader another phone's package holds
        let opens = bytes.starts_with(b"MZ") || is_archive(bytes) || is_loader_name(base(name));
        for held in opens.then(|| installer_holds(base(name), bytes)).into_iter().flatten() {
            if !all.contains(&held) {
                all.push(held);
            }
        }
    }
    let of = |b: &str, h: Holds| all.iter().any(|(x, y)| x == b && *y == h);
    let whole = |b: &str| of(b, Holds::Whole) || (of(b, Holds::MainImage) && of(b, Holds::Variant));
    let mut out: Vec<(String, Holds)> = Vec::new();
    for (b, h) in &all {
        let now = match h {
            Holds::Loader => Holds::Loader,
            _ if whole(b) => Holds::Whole,
            // other variants' files beside the build's own say nothing more
            Holds::OtherVariants if of(b, Holds::MainImage) || of(b, Holds::Variant) => continue,
            Holds::Others if of(b, Holds::MainImage) => continue,
            h => *h,
        };
        if !out.iter().any(|(x, y)| x == b && *y == now) {
            out.push((b.clone(), now));
        }
    }
    out
}

/// Whether `name` is one of those of a flash loader a build takes from another phone's package.
pub(super) fn is_loader_name(name: &str) -> bool {
    let mut builds = CATALOGUE.builds().filter_map(|(p, b)| of_or_by_name(p, b, &NoLibrary));
    builds.any(|r| {
        r.loader_apart()
            .is_some_and(|l| l.pin.members.iter().any(|m| m.eq_ignore_ascii_case(name)))
    })
}

/// The flash loader `pin` names in the file `given`, opened as `root` of `s`: that file itself, unpacked, or a member of
/// the package it is ([`loader_in`]).
fn loader_given(
    s: &Session,
    root: NodeId,
    given: (&str, &[u8]),
    pin: &LoaderPin,
    ctx: &OpCtx<'_>,
) -> Option<(String, Vec<u8>)> {
    let (name, bytes) = given;
    let itself = pin.members.iter().find(|m| m.eq_ignore_ascii_case(name));
    match itself.filter(|_| is_loader(pin, &fingerprint(bytes))) {
        Some(m) => Some((String::from(*m), bytes.to_vec())),
        None => loader_in(s, root, pin, ctx),
    }
}

/// The names of the files the builds made by name only are laid from ([`BuildRecipe::package_files`]), each with its
/// build.
pub(super) fn files_by_name() -> Vec<(String, String)> {
    let builds = CATALOGUE.builds().filter_map(|(p, b)| only_by_name(p, b));
    builds
        .flat_map(|r| {
            let names: Vec<String> = r.package_files().into_iter().map(String::from).collect();
            names.into_iter().map(move |n| (n, r.build.clone()))
        })
        .collect()
}

/// Whether the archive `bytes`, opened as `root`, holds every file `r` is laid from, unpacked: `r` is of a build made by
/// name only.
fn holds_unpacked(s: &Session, root: NodeId, r: &BuildRecipe, bytes: &[u8], ctx: &OpCtx<'_>) -> bool {
    let has = |m: &&str| ngfxe_fw_facade::package::find(s, root, m, ctx).is_ok();
    let by_name = || crate::recipe::pinned(&r.build).is_some_and(|(p, b)| only_by_name(p, b).is_some());
    is_archive(bytes) && by_name() && r.package_files().iter().all(has)
}

/// The files `r` is laid from among `files`, by their names ([`BuildRecipe::package_files`]): loose, or in an archive of
/// them, with the settings file that states when the extraction is sent; `None` where one is not there.
fn unpacked(r: &BuildRecipe, files: &[Given]) -> Option<Vec<Given>> {
    let names = r.package_files();
    let lacking = |out: &[Given]| -> Vec<&str> {
        let has = |m: &str| out.iter().any(|(n, _)| n == m);
        names.iter().copied().filter(|m| !has(m)).collect()
    };
    let states = |n: &str, b: &[u8]| is_ini(n) && before_extract_delay([(n, b)]).is_some();
    let loose = |m: &&str| {
        let (_, b) = files.iter().find(|(n, _)| base(n).eq_ignore_ascii_case(m))?;
        Some((String::from(*m), b.clone()))
    };
    let mut out: Vec<Given> = names.iter().filter_map(loose).collect();
    let mut delay = files
        .iter()
        .find(|(n, b)| states(base(n), b))
        .map(|(n, b)| (String::from(base(n)), b.clone()));
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let packed = |n: &str, b: &[u8]| is_archive(b) || n.to_ascii_lowercase().ends_with(".dpc");
    for (name, bytes) in files.iter().filter(|(n, b)| packed(n, b)) {
        let wanted = lacking(&out);
        if wanted.is_empty() {
            break;
        }
        let Ok((s, root)) = open_package(base(name), bytes) else {
            continue;
        };
        for m in wanted {
            let found = ngfxe_fw_facade::package::find(&s, root, m, &ctx);
            if let Some(b) = found.ok().and_then(|n| ngfxe_fw_facade::package::bytes(&s, n).ok()) {
                out.push((String::from(m), b));
            }
        }
        let type_file = ngfxe_fw_facade::package::type_file_name(&r.product);
        for beside in [r.mcu.as_str(), type_file.as_str()] {
            let files = ngfxe_fw_facade::package::beside(&s, root, beside, &ctx).unwrap_or_default();
            delay = delay.or_else(|| {
                files.into_iter().filter(|(n, _)| is_ini(n)).find_map(|(n, at)| {
                    let b = ngfxe_fw_facade::package::bytes(&s, at).ok()?;
                    states(&n, &b).then_some((n, b))
                })
            });
        }
    }
    let whole = lacking(&out).is_empty();
    out.extend(delay);
    whole.then_some(out)
}

/// Whether `files`, a package's under their names, are the tested ones of `build` ([`packs_tested`]): another package of
/// the version may name its own as they are named, and its files are a set ([`crate::set`]).
fn are_tested(build: &Build, files: &[Given]) -> bool {
    packs_tested(build, |_, name| {
        let named = files.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
        named.map(|(_, b)| b.clone())
    })
}

/// The registered builds whose main image the package `bytes` holds with its reference variant, or, for a build of two
/// installers, without it ([`installer_holds`]).
pub(super) fn installer_builds(name: &str, bytes: &[u8]) -> Vec<String> {
    let held = installer_holds(name, bytes).into_iter();
    held.filter(|(_, h)| matches!(h, Holds::Whole | Holds::MainImage | Holds::Others))
        .map(|(b, _)| b)
        .collect()
}

/// What of `r`'s package `root` holds; `None` for nothing, or a part of the members of a package that is one installer
/// and whose table names no variant it holds whole.
fn holds(s: &Session, root: NodeId, r: &BuildRecipe, ctx: &OpCtx<'_>) -> Option<Holds> {
    let two = r.variant_installer.is_some();
    let has = |from: NodeId, m: &str| m.is_empty() || ngfxe_fw_facade::package::find(s, from, m, ctx).is_ok();
    let packs = |from: NodeId| [&r.ppm, &r.ucp].into_iter().chain(&r.nai).all(|m| has(from, m));
    // through its solid archive, where it has one
    let from = match r.dpc.as_deref() {
        Some(dpc) => ngfxe_fw_facade::package::find(s, root, dpc, ctx).ok(),
        None => Some(root),
    };
    if let Some(from) = from.filter(|n| has(*n, &r.mcu)) {
        let mut written = r.loader.iter().flat_map(|l| &l.files);
        if !written.all(|m| has(from, m)) {
            return Some(Holds::OtherVariants);
        }
        // its own flash loader beside them, which only an unpacked package lacks
        let own = r.loader_within().map(|l| l.pin.members);
        if own.is_some_and(|names| !names.iter().any(|m| has(root, m))) {
            return None;
        }
        if packs(from) || (two && packs(root)) {
            return Some(Holds::Whole);
        }
        if two {
            return Some(Holds::MainImage);
        }
        let (product, build) = crate::recipe::pinned(&r.build)?;
        let (_, entries) = own_table(s, root, product, build, ctx).ok()?;
        return entries.iter().any(|e| e.complete).then_some(Holds::Others);
    }
    (two && packs(root)).then_some(Holds::Variant)
}

/// The table of variants of `product`'s package `root`, where its files lie in it ([`crate::unlisted::files_at`]): the
/// entries that lay `build`'s main image (a package may hold several versions).
///
/// # Errors
/// What reading the package fails with.
fn own_table(
    s: &Session,
    root: NodeId,
    product: &Product,
    build: &Build,
    ctx: &OpCtx<'_>,
) -> Result<(NodeId, Vec<PackageVariant>), Error> {
    let at = crate::unlisted::files_at(s, root, product, ctx)?;
    let mut entries = ngfxe_fw_facade::package::variants(s, at, product.designator, ctx)?;
    let own = build.pins.and_then(|p| p.member(ImageRole::Mcu));
    entries.retain(|e| {
        let (laid, own) = (e.mcu.as_deref(), own);
        laid.zip(own).is_none_or(|(a, b)| a.eq_ignore_ascii_case(b))
    });
    Ok((at, entries))
}

/// The member `name` of `build`'s package `root`, through the solid archive its pins name, where it has one.
fn member(s: &Session, root: NodeId, build: &Build, name: &str, ctx: &OpCtx<'_>) -> Option<Vec<u8>> {
    let container = build.pins.and_then(|p| p.container);
    let packed = container.and_then(|c| ngfxe_fw_facade::package::find(s, root, c, ctx).ok());
    let found = ngfxe_fw_facade::package::find(s, packed.unwrap_or(root), name, ctx).ok()?;
    ngfxe_fw_facade::package::bytes(s, found).ok()
}

/// The entry of `entries` that is `build`'s tested variant ([`reference_entry`]), where the files it lays in the package
/// `roots` are the tested image's ([`packs_tested`]).
fn tested_entry(
    s: &Session,
    roots: &[NodeId],
    product: &Product,
    build: &Build,
    entries: &[PackageVariant],
    ctx: &OpCtx<'_>,
) -> Option<usize> {
    let file = |_: ImageRole, name: &str| roots.iter().find_map(|root| member(s, *root, build, name, ctx));
    reference_entry(product, build, entries).filter(|_| packs_tested(build, file))
}

/// The table of variants of the package `bytes` named `name` for the registered `build` of `product`, and its tested
/// variant's entry where it holds that one.
///
/// # Errors
/// In words: a file that is no package, or a table that does not read.
pub(super) fn table_of(
    name: &str,
    bytes: &[u8],
    product: &Product,
    build: &Build,
) -> Result<(Vec<PackageVariant>, Option<usize>), String> {
    let (s, root) = open_package(name, bytes)?;
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let (_, entries) =
        own_table(&s, root, product, build, &ctx).map_err(|e| format!("{name}: its table of variants: {e}"))?;
    let tested = tested_entry(&s, &[root], product, build, &entries, &ctx);
    Ok((entries, tested))
}

/// The packages a recipe's die is laid from: its package, the variant's own for a recipe that names a second installer
/// ([`BuildRecipe::variant_installer`]), and what holds its flash loader for one that takes it from another phone's
/// package ([`BuildRecipe::loader_apart`]).
#[derive(Clone, Debug)]
pub struct Packages {
    /// The package with the main image.
    pub package: Package,
    /// The variant's own.
    pub variant: Option<Package>,
    /// The one with the flash loader: of another phone's package that one file alone, taken out of it.
    pub loader: Option<Package>,
}

impl From<Package> for Packages {
    fn from(package: Package) -> Packages {
        Packages {
            package,
            variant: None,
            loader: None,
        }
    }
}

/// A file a person gives: its name and its bytes.
pub(super) type Given = (String, Vec<u8>);

/// A registered build's installers among a person's files ([`installers_of`]).
pub struct Installers<'f> {
    product: &'static Product,
    build: &'static Build,
    /// The one with the main image.
    main: Option<&'f Given>,
    /// The one with the reference variant, for a build of two: `main` itself where that holds it too.
    variant: Option<&'f Given>,
    /// The flash loader and its name, where any of them holds the one the build takes from another phone's package.
    loader: Option<Given>,
    /// Its package's files, where they are given unpacked and no installer of the build is ([`unpacked`]).
    files: Option<Vec<Given>>,
    /// They hold the main image with other variants than the tested one: another package of the version.
    others: bool,
}

/// The installers of the registered build `build` among `files`; `None` where none of them is one, or no build of that
/// id is registered.
#[must_use]
pub fn installers_of<'f>(build: &str, files: &'f [Given]) -> Option<Installers<'f>> {
    let (product, registered) = crate::recipe::pinned(build)?;
    let r = of_or_by_name(product, registered, &NoLibrary)?;
    let two = r.variant_installer.is_some();
    let d = DefaultCtx::default();
    let mut loader = None;
    // each with whether its variant's files are the tested ones (`packs_tested`)
    let mut held: Vec<(&Given, Holds, bool)> = Vec::new();
    for f in files {
        let Ok((s, root)) = open_package(base(&f.0), &f.1) else {
            continue;
        };
        if let Some(h) = holds(&s, root, &r, &d.ctx()) {
            let file = |_: ImageRole, name: &str| member(&s, root, registered, name, &d.ctx());
            held.push((f, h, h != Holds::Others && packs_tested(registered, file)));
        }
        if loader.is_none() {
            let given = (base(&f.0), f.1.as_slice());
            loader = r
                .loader_apart()
                .and_then(|l| loader_given(&s, root, given, &l.pin, &d.ctx()));
        }
    }
    // one whose variant is the tested one before another of its kind
    let first = |h: Holds| {
        let of = |tested: bool| held.iter().find(|(_, x, t)| *x == h && *t == tested);
        of(true).or_else(|| of(false)).map(|(f, _, t)| (*f, *t))
    };
    let whole = first(Holds::Whole);
    let main = whole
        .or_else(|| first(Holds::MainImage))
        .or_else(|| first(Holds::Others));
    let variant = whole.filter(|_| two).or_else(|| first(Holds::Variant));
    let by_name = || only_by_name(product, registered);
    let i = Installers {
        product,
        build: registered,
        main: main.map(|(f, _)| f),
        variant: variant.map(|(f, _)| f),
        loader,
        files: main
            .map_or_else(by_name, |_| None)
            .and_then(|r| unpacked(&r, files))
            // an application engine's files are read by their own rules, other ones than the tested too (`super::engine`)
            .filter(|files| r.loader.is_some() || are_tested(registered, files)),
        others: main.is_some() && variant.or(main).is_some_and(|(_, tested)| !tested),
    };
    (i.main.is_some() || i.variant.is_some() || i.loader.is_some() || i.files.is_some()).then_some(i)
}

impl Installers<'_> {
    /// What a person still gives for a build of two installers: the second one, by its package's usual name.
    fn lacks_variant(&self) -> String {
        let name = self.build.pins.and_then(|p| p.variant_package).map_or("", |p| p.name);
        format!("{} also needs its second installer: add {name}", self.firmware())
    }

    /// Whether the build is one of two installers.
    pub(super) fn of_two(&self) -> bool {
        self.build.pins.is_some_and(|p| p.variant_package.is_some())
    }

    /// Whether every file of the build's tested variant is here but a flash loader of another phone's package, in its
    /// installer or unpacked, and each is the tested image's ([`packs_tested`]).
    pub(super) fn has_tested(&self) -> bool {
        let unpacked = self.files.as_ref().is_some_and(|files| are_tested(self.build, files));
        self.main.is_some() && !self.others || unpacked
    }

    /// Whether the build's package is given unpacked, with no installer of it: its reference variant alone.
    pub(super) fn is_unpacked(&self) -> bool {
        self.files.is_some()
    }

    /// The slug of the variant laid where nobody chooses one ([`default_entry`]), for a package that holds the main image
    /// with other variants than the tested one; `None` for the tested variant's own package, whose die has the build's
    /// id.
    ///
    /// # Errors
    /// As [`Installers::variants`]; a package that names no variant whose files it holds.
    pub(super) fn other_variant(&self) -> Result<Option<String>, String> {
        if !self.others || self.main.is_none() {
            return Ok(None);
        }
        let table = self.variants()?;
        let chosen = default_entry(self.product, table.reference, &table.entries);
        let e = chosen.and_then(|i| table.entries.get(i));
        e.and_then(|e| ngfxe_catalogue::ids::variant_slug(e.code.as_deref(), e.letter.as_deref()))
            .map(Some)
            .ok_or_else(|| {
                let name = self.name_of(false);
                format!("{name}: its table of variants names none whose files it holds")
            })
    }

    /// What a person still gives beside a second installer, or another phone's package, alone: the one with the phone's
    /// software, by its package's usual name.
    fn lacks_main(&self) -> String {
        let name = self.build.pins.map_or("", |p| p.package.name);
        format!(
            "{} also needs the installer with the phone's software: add {name}",
            self.firmware()
        )
    }

    /// Its version, for a person (`V 5.53.0`).
    fn firmware(&self) -> String {
        firmware_of(self.build.id).unwrap_or_else(|| String::from(self.build.id))
    }

    /// The build's variants its installers hold ([`Offered`]): the table of the package with the main image, then the
    /// second one's, read beside it.
    ///
    /// # Errors
    /// In words: no package with the main image among them, or a table that does not read.
    pub fn variants(&self) -> Result<Offered, String> {
        let (name, bytes) = self.main.ok_or_else(|| self.lacks_main())?;
        let name = base(name);
        let (s, root) = open_package(name, bytes)?;
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let fail = |e| format!("{name}: its table of variants: {e}");
        let (at, mut entries) = own_table(&s, root, self.product, self.build, &ctx).map_err(fail)?;
        let designator = self.product.designator;
        let mut roots = vec![root];
        let own = entries.len();
        let member = self.build.pins.and_then(|p| p.member(ImageRole::Ppm));
        if let Some(((second, bytes), member)) = self.variant.zip(member) {
            let second = base(second);
            // the second installer in the same session: its files are named by the first one's
            let beside = if self.in_one() {
                root
            } else {
                open_beside(&s, second, bytes)?
            };
            roots.push(beside);
            let more = ngfxe_fw_facade::package::variants_beside(&s, beside, member, at, designator, &ctx)
                .map_err(|e| format!("{second}: its table of variants: {e}"))?;
            let slug = |e: &PackageVariant| ngfxe_catalogue::ids::variant_slug(e.code.as_deref(), e.letter.as_deref());
            let known: Vec<Option<String>> = entries.iter().map(slug).collect();
            entries.extend(more.into_iter().filter(|e| !known.contains(&slug(e))));
        }
        let reference = tested_entry(&s, &roots, self.product, self.build, &entries, &ctx);
        Ok(Offered {
            build: String::from(self.build.id),
            entries,
            reference,
            own,
        })
    }

    /// The name of the file that holds the variants of its own table, or (`second`) of the second one's, for a message.
    #[must_use]
    pub fn name_of(&self, second: bool) -> &str {
        let of = if second { self.variant } else { self.main };
        of.or(self.main).or(self.variant).map_or("", |(n, _)| base(n))
    }

    /// Whether one file holds the main image and the reference variant.
    fn in_one(&self) -> bool {
        self.main.zip(self.variant).is_some_and(|(a, b)| core::ptr::eq(a, b))
    }

    /// The recipe `r` of one of the build's variants as these files lay it, with its packages: from the installer with
    /// the main image alone where `r` names one installer, or that one holds the reference variant too; else from the
    /// two; or from its package's files given unpacked. A flash loader `r` takes from another phone's package comes with
    /// them, that one file.
    ///
    /// # Errors
    /// In words: the installer still to give, by its package's usual name.
    pub fn laid(&self, r: BuildRecipe) -> Result<(BuildRecipe, Packages), String> {
        let apart = || match r.loader_apart() {
            Some(l) => {
                let file = self.loader.clone().ok_or_else(|| loader_wanted(&r, l))?;
                Ok::<_, String>(Some(Package::Set(vec![file])))
            }
            None => Ok(None),
        };
        if let Some(files) = &self.files {
            let package = Package::Set(files.clone());
            // its own flash loader is one of them
            let loader = apart()?.or_else(|| r.loader_within().map(|_| package.clone()));
            let packages = Packages {
                loader,
                ..package.into()
            };
            return Ok((r.of_unpacked(), packages));
        }
        let (_, main) = self.main.ok_or_else(|| self.lacks_main())?;
        let package = Package::One(main.clone());
        let loader = apart()?;
        if r.variant_installer.is_none() || self.in_one() {
            let packages = Packages {
                loader,
                ..package.into()
            };
            return Ok((r.of_one_installer(), packages));
        }
        let (_, variant) = self.variant.ok_or_else(|| self.lacks_variant())?;
        let packages = Packages {
            package,
            variant: Some(Package::One(variant.clone())),
            loader,
        };
        Ok((r, packages))
    }
}

/// The recipe `r` as the installers among `files` lay it, with its packages: a registered build's
/// ([`Installers::laid`]), or the installer that holds the version no build registers it is of.
///
/// # Errors
/// In words: the installer still to give, or none of the files is one of the build's.
pub fn packages(r: &BuildRecipe, files: &[Given]) -> Result<(BuildRecipe, Packages), String> {
    let build = ngfxe_catalogue::ids::read_die_id(&r.build).build;
    if super::engine::is_one(build)
        && let Some(laid) = super::engine::laid(&r.build, files)
    {
        return laid;
    }
    if let Some(i) = installers_of(build, files) {
        return i.laid(r.clone());
    }
    let holds = |(n, b): &&Given| {
        crate::unlisted::in_installer(base(n), b)
            .iter()
            .any(|u| u.id() == build)
    };
    let (_, bytes) = files
        .iter()
        .find(holds)
        .ok_or_else(|| format!("{build}: none of the files given is its installer"))?;
    Ok((r.clone(), Package::One(bytes.clone()).into()))
}

#[cfg(test)]
mod tests {
    use ngfxe_desc::{ChipArea, Digest, FilePin, LoaderPin};

    use super::*;
    use crate::recipe::{Loader, recipes};

    /// A flash loader another phone's package holds: its bytes, and a recipe that takes it from there.
    fn taking(file: &[u8]) -> BuildRecipe {
        let digest = Digest {
            size: file.len() as u64,
            sha256: Box::leak(ngfxe_digest::sha256_hex(file).to_string().into_boxed_str()),
        };
        let packages = Box::leak(Box::new([FilePin {
            name: "other_phone.exe",
            digest,
        }]));
        BuildRecipe {
            loader: Some(Box::new(Loader {
                installer: String::from("other_phone.exe"),
                pin: LoaderPin {
                    packages,
                    of: "Other Phone",
                    members: &["other.ldr"],
                    digest,
                    area: ChipArea { image: 1, raw: 2 },
                    elsewhere: &[],
                },
                files: Vec::new(),
            })),
            ..recipes(&NoLibrary).into_iter().next().expect("a registered build")
        }
    }

    /// The build's own package goes with the one file of the other phone's, and without that file the refusal says
    /// whose package is wanted, for what, and its name; a recipe that takes none asks for none.
    #[test]
    fn another_phones_flash_loader_comes_with_the_package_or_is_asked_for() {
        let file = vec![7; 64];
        let r = taking(&file);
        let main: Given = (String::from("mine.exe"), vec![1, 2, 3]);
        let (product, build) = CATALOGUE.build(&r.build).expect("registered");
        let given = |loader| Installers {
            product,
            build,
            main: Some(&main),
            variant: None,
            loader,
            files: None,
            others: false,
        };
        let (_, p) = given(Some((String::from("other.ldr"), file.clone())))
            .laid(r.clone())
            .expect("both given");
        assert_eq!(p.package, Package::One(main.1.clone()));
        assert_eq!(p.loader, Some(Package::Set(vec![(String::from("other.ldr"), file)])));
        assert_eq!(
            given(None)
                .laid(r.clone())
                .expect_err("the other phone's package is not here"),
            format!(
                "The {} also needs the package of the Other Phone for its flash loader: add other_phone.exe",
                product.model_name()
            )
        );
        // from the phone's own package, or no loader at all: nothing beside it
        let own = Loader {
            installer: r.installer.clone(),
            ..*r.loader.clone().expect("its loader")
        };
        for loader in [Some(Box::new(own)), None] {
            let r = BuildRecipe { loader, ..r.clone() };
            let (_, p) = given(None).laid(r).expect("one package");
            assert!(p.loader.is_none() && p.variant.is_none());
        }
    }
}
