// SPDX-License-Identifier: MPL-2.0

//! What a file a person gives is: an installer, a product file, or one of a package's files given loose (or a folder of
//! them), each matched to the builds it serves. A form the factory does not take is named for what it is.

use ngfxe_catalogue::support;
use ngfxe_desc::{BuildPins, FilePin, ImageRole, LoaderPin};
use ngfxe_fw_core::NodeId;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::Session;

use super::installers::{Holds, files_by_name, installers_hold, is_loader_name, package_holds};
use crate::inputs::open_package;
use crate::recipe::{NoLibrary, recipes};
use crate::support::FileRole;
use crate::unlisted::Unlisted;

/// What a file given for a build is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identified {
    /// What it is for, or `None`: neither a build's installer, a product file nor a package's file given loose.
    pub role: Option<FileRole>,
    /// The builds it serves (their recipes' names).
    pub builds: Vec<String>,
    /// What it is, for a person.
    pub what: String,
    /// The package's loose files it is or holds (role [`FileRole::FlashFile`]), each matched to the builds it serves.
    /// Empty for an installer, a product file or an unknown file.
    pub members: Vec<SetMember>,
    /// The builds among [`Identified::builds`] whose main image it holds without the reference variant: a second
    /// installer holds that (role [`FileRole::VariantInstaller`]). Empty for every other file.
    pub without_variant: Vec<String>,
    /// The builds whose flash loader it holds, where their own package holds none: [`Identified::builds`] of another
    /// phone's package (role [`FileRole::LoaderPackage`]), and beside them those of an archive of the phone's package
    /// and that one; or those of a phone whose own flash loader it is, given loose. Empty for every other file.
    pub loader_of: Vec<String>,
    /// The builds among [`Identified::builds`] of which it holds variants alone, whose phone's software another package
    /// holds, each with that package's name where one is known. Empty for every other file.
    pub without_software: Vec<(String, Option<String>)>,
    /// The registered builds of the phone whose modem's image is among [`Identified::members`], of a phone with an
    /// application engine: a version no product lists of that phone may be laid with it too, since the image does not
    /// say with which of the engine's versions it goes. Empty for every other file.
    pub modem_of: Vec<String>,
    /// What it is by its content ([`FileKind`]).
    pub kind: FileKind,
}

/// What a file given for a build is, by its content, including forms the factory does not take (an update package, a
/// whole memory image), so the host can say what to give instead (the factory's table's words: `support::FORMS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A data package installer.
    Installer,
    /// An archive (`.zip`, `.7z`, `.rar`) of an installer or of a package's files.
    Archive,
    /// A Phoenix product file.
    ProductFile,
    /// One of a package's flash files given loose (the phone's software, a manifest), or a folder of them.
    FlashFile,
    /// A language pack or a content pack given loose.
    Pack,
    /// An update package: an installer, an archive or a folder of language or content packs only, no phone software.
    UpdatePackage,
    /// A whole memory image read from a phone (a DCT-4 die: its MCU image and more): a firmware image, not a package.
    FlashImage,
    /// None of these.
    Unknown,
}

/// What a member of a package's files given loose is ([`SetMember`]), by its content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberKind {
    /// A main image's flash file: the phone's software, its build found by its key; of a phone with an application
    /// engine, the modem's.
    MainImage,
    /// The core of an application engine's files: the phone's software itself, which states its version.
    EngineCore,
    /// A language pack; of a phone with an application engine, the variant's file.
    LanguagePack,
    /// A content package; of a phone with an application engine, a variant's user disk.
    ContentPack,
    /// A content image.
    ContentImage,
    /// The package's product-type file.
    ProductType,
    /// A NAI file (a Series 30 package's, the 1600's): the main menu's look and items, laid beside the language pack of
    /// its letters.
    Nai,
    /// A product-code file: a row of the package's table of variants.
    ProductCode,
    /// Another file of the package of a build whose files say too little of themselves, known by its name.
    PackageFile,
}

/// A member of a package's files given loose, matched to the builds it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetMember {
    /// What it is.
    pub kind: MemberKind,
    /// Its name.
    pub name: String,
    /// The builds it serves: a main image's by its key, a language pack's and a product-type file's by the product
    /// and version they state, a content's by the version its name carries (or by the single main image beside it), as
    /// a language pack's that states nothing without its main image; a NAI file's as a language pack's; and any
    /// file's by its name, for a build whose package is taken by its files' names.
    pub builds: Vec<String>,
    /// A language pack's letter (`E`), an engine's variant's number (`16`); of a content or a NAI file, the letters of
    /// the language pack it goes with (`e`, `ED`). `None` for a content whose name has no id, and for an operator's,
    /// whose [`SetMember::reference`] is `false`.
    pub pack: Option<String>,
    /// The pack is its build's reference variant's (the one ngfxe's tests run); `None` where that is unknown (a
    /// content whose name gives no id) or the member is not a pack.
    pub reference: Option<bool>,
}

/// A file's name: the last part of a path.
pub(super) fn base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// What the package opened as `root` of `s` holds of versions no build registers ([`crate::unlisted::in_package`]): its
/// builds by their ids for the product's reference variant, described. `None` where it holds none.
fn unregistered(s: &Session, root: NodeId) -> Option<Identified> {
    let builds = crate::unlisted::in_package(s, root);
    if builds.is_empty() {
        return None;
    }
    Some(Identified {
        role: Some(FileRole::Installer),
        what: format!("a data package installer ({})", untested_words(&builds)),
        builds: builds.iter().map(Unlisted::id).collect(),
        members: Vec::new(),
        without_variant: Vec::new(),
        loader_of: Vec::new(),
        modem_of: Vec::new(),
        without_software: Vec::new(),
        kind: FileKind::Unknown,
    })
}

/// Builds no product lists, as their firmware versions.
fn untested_words(builds: &[Unlisted]) -> String {
    let word = |u: &Unlisted| {
        let (type_, version) = (u.product.designator, u.firmware());
        format!("{type_} MCU {version}, {}", crate::variant::NOT_TESTED)
    };
    builds.iter().map(word).collect::<Vec<_>>().join(", ")
}

/// A list of builds, as their firmware versions.
fn firmware_words(builds: &[String]) -> String {
    let v: Vec<String> = builds
        .iter()
        .filter_map(|b| crate::find(b))
        .map(|r| format!("{} MCU {}", r.product, r.firmware))
        .collect();
    v.join(", ")
}

/// What the file `name` with `bytes` is, and its kind ([`FileKind`]). A data package installer is opened (never
/// executed) and holds a recipe's three flash files by name, through its `.dpc` where the recipe has one (or, of a
/// build of two installers, one's part of them; or, another phone's package, a build's flash loader), or is a package
/// of a modelled product that no registered build is ([`crate::unlisted`]). A Phoenix product file that parses well
/// formed serves the builds whose recipes name it; one named otherwise serves every build, and the build checks it. A
/// package's file given loose (a main image's flash file, a language pack, a content package or image, a manifest, or
/// an archive of them) is a flash file, each member matched to the builds it serves ([`SetMember`], [`crate::set`]).
#[must_use]
pub fn identify(name: &str, bytes: &[u8]) -> Identified {
    let mut i = identify_as(name, bytes);
    i.kind = file_kind(base(name), Some(bytes), &i);
    settle(&mut i, bytes);
    i
}

/// Whether `bytes` begin with an archive's signature: a `.zip`'s, a `.7z`'s, a `.rar`'s.
pub(super) fn is_archive(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK")
        || bytes.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C])
        || bytes.starts_with(b"Rar!")
}

/// The least a whole memory image (a die) holds: the MCU image and the window `0x800000` above its base.
const IMAGE_MIN: usize = 0x80_0000;

/// The kind ([`FileKind`]) of the file `name` identified as `i` (`bytes` where it is one file).
fn file_kind(name: &str, bytes: Option<&[u8]>, i: &Identified) -> FileKind {
    let archive = bytes.is_some_and(is_archive);
    match i.role {
        Some(FileRole::ProductFile) => FileKind::ProductFile,
        Some(FileRole::Installer | FileRole::VariantInstaller | FileRole::LoaderPackage) if archive => {
            FileKind::Archive
        }
        Some(FileRole::Installer | FileRole::VariantInstaller | FileRole::LoaderPackage) => FileKind::Installer,
        Some(FileRole::FlashFile) => {
            let alone = matches!(i.members.as_slice(), [m] if base(&m.name) == name);
            // an engine's variant alone is a part of its version's files as they were given, not an update
            let engine = i.builds.iter().any(|b| super::engine::is_one(b));
            let main = engine || i.members.iter().any(|m| m.kind == MemberKind::MainImage);
            let packs = i.members.iter().any(|m| {
                matches!(
                    m.kind,
                    MemberKind::LanguagePack | MemberKind::ContentPack | MemberKind::ContentImage | MemberKind::Nai
                )
            });
            match (alone, main, packs) {
                (true, _, true) => FileKind::Pack,
                (true, ..) => FileKind::FlashFile,
                (false, false, true) => FileKind::UpdatePackage,
                (false, ..) if archive => FileKind::Archive,
                (false, true, _) if bytes.is_some() => FileKind::Installer,
                _ => FileKind::FlashFile,
            }
        }
        None if bytes.is_some_and(|b| b.len() >= IMAGE_MIN && ngfxe_fw_facade::identify::is_mcu(b)) => {
            FileKind::FlashImage
        }
        None => FileKind::Unknown,
    }
}

/// Describes an update package and a whole memory image for what they are (forms not taken; the table's words say
/// what to give instead); an update package loses its role and builds.
fn settle(i: &mut Identified, bytes: &[u8]) {
    match i.kind {
        FileKind::UpdatePackage => {
            i.role = None;
            i.builds.clear();
            i.what = format!("an update package: {}; no phone software in it", i.what);
        }
        FileKind::FlashImage => {
            let of = ngfxe_fw_facade::identify::mcu_identity(bytes)
                .map(|(version, product)| format!(" (the {product}'s software V {version})"))
                .unwrap_or_default();
            i.what = format!("a flash image read from a phone{of}, not a package");
        }
        _ => {}
    }
}

/// [`identify`] without the kind.
fn identify_as(name: &str, bytes: &[u8]) -> Identified {
    let name = base(name);
    let lower = name.to_ascii_lowercase();
    if is_product_file(name, bytes) {
        let pm = ngfxe_fw_facade::pm::read(bytes);
        if !pm.is_well_formed() || pm.areas().next().is_none() {
            return Identified {
                role: None,
                builds: Vec::new(),
                what: format!(
                    "not a Phoenix product file this build reads{}",
                    pm.malformed_message().unwrap_or_else(|| ": no record in it".to_owned())
                ),
                members: Vec::new(),
                without_variant: Vec::new(),
                loader_of: Vec::new(),
                modem_of: Vec::new(),
                without_software: Vec::new(),
                kind: FileKind::Unknown,
            };
        }
        let all = recipes(&NoLibrary);
        let named: Vec<String> = all
            .iter()
            .filter(|r| r.pm.as_deref().is_some_and(|pm| base(pm).eq_ignore_ascii_case(name)))
            .map(|r| r.build.clone())
            .collect();
        return if named.is_empty() {
            Identified {
                role: Some(FileRole::ProductFile),
                // every build laid from one: a build made from its package alone has no use for it
                builds: all.into_iter().filter(|r| r.pm.is_some()).map(|r| r.build).collect(),
                what: "a Phoenix product file under another name (the build checks it)".to_owned(),
                members: Vec::new(),
                without_variant: Vec::new(),
                loader_of: Vec::new(),
                modem_of: Vec::new(),
                without_software: Vec::new(),
                kind: FileKind::Unknown,
            }
        } else {
            let product = named
                .first()
                .and_then(|b| crate::find(b))
                .map(|r| r.product)
                .unwrap_or_default();
            Identified {
                role: Some(FileRole::ProductFile),
                what: format!("the {product} Phoenix product file"),
                builds: named,
                members: Vec::new(),
                without_variant: Vec::new(),
                loader_of: Vec::new(),
                modem_of: Vec::new(),
                without_software: Vec::new(),
                kind: FileKind::Unknown,
            }
        };
    }
    // a package is unpacked once, for all that is asked of it
    let opened = open_package(name, bytes).ok();
    let held = opened
        .as_ref()
        .map_or_else(Vec::new, |(s, root)| package_holds(s, *root, (name, bytes)));
    if (bytes.starts_with(b"MZ") || is_archive(bytes))
        && let Some(i) = engine_package(&[(name.to_owned(), bytes)], &held, false)
    {
        return i;
    }
    // a phone with an application engine, no edition of it whole: its files one by one
    let parts = |(b, h): &(String, Holds)| *h == Holds::OtherVariants && super::engine::is_one(b);
    if !held.is_empty()
        && is_archive(bytes)
        && held.iter().all(parts)
        && let Some(loose) = identify_loose(vec![(name.to_owned(), bytes.to_vec())])
    {
        return loose;
    }
    if held.is_empty() {
        if let Some(unregistered) = opened.as_ref().and_then(|(s, root)| unregistered(s, *root)) {
            return unregistered;
        }
        let stated = opened
            .as_ref()
            .and_then(|(s, root)| crate::unlisted::product_stated(s, *root));
        drop(opened);
        // one of a package's files given loose, or an archive of them
        if let Some(loose) = identify_loose(vec![(name.to_owned(), bytes.to_vec())]) {
            return loose;
        }
        // a package of a phone no board models: what it states, and why it is not built
        let unmodelled = stated.filter(|(t, _)| !crate::unlisted::models(t)).map(|(t, v)| {
            format!(
                "a data package installer of {}",
                crate::unlisted::why_not(&t, v.as_deref())
            )
        });
        return Identified {
            role: None,
            builds: Vec::new(),
            what: if let Some(w) = unmodelled {
                w
            } else if lower.ends_with(".exe") {
                "not a data package installer of a firmware this ngfxe builds".to_owned()
            } else {
                "neither a data package installer nor a Phoenix product file".to_owned()
            },
            members: Vec::new(),
            without_variant: Vec::new(),
            loader_of: Vec::new(),
            modem_of: Vec::new(),
            without_software: Vec::new(),
            kind: FileKind::Unknown,
        };
    }
    let mut i = installer_of(&held);
    if i.role == Some(FileRole::LoaderPackage) && is_loader_name(name) {
        i.what = loose_loader_words(&i.builds);
    }
    // a package may flash several versions of its phone, not each of them registered
    if i.role == Some(FileRole::Installer)
        && let Some((s, root)) = &opened
    {
        let more = crate::unlisted::in_package(s, *root);
        if !more.is_empty() {
            i.what = format!("{}, and {}", i.what, untested_words(&more));
            i.builds.extend(more.iter().map(Unlisted::id));
        }
    }
    i
}

/// What the package `files`, which hold `held` of the registered builds, is where it is of a phone with an application
/// engine ([`super::engine`]), one file or a `folder` of them; `None` for every other phone's, and for one of them all.
fn engine_package<B: AsRef<[u8]>>(files: &[(String, B)], held: &[(String, Holds)], folder: bool) -> Option<Identified> {
    if !held.iter().all(|(b, _)| super::engine::is_one(b)) {
        return None;
    }
    super::engine::identify(files, held, folder)
}

/// An installer that holds what `held` says of each build: the package with their main image, one of a build's two that
/// holds its reference variant alone, or another phone's package with a build's flash loader alone. One with other
/// variants' files alone, of a build laid in its reference variant only, serves no build and says what to use.
fn installer_of(held: &[(String, Holds)]) -> Identified {
    let of = |hit: &dyn Fn(Holds) -> bool| -> Vec<String> {
        held.iter().filter(|(_, h)| hit(*h)).map(|(b, _)| b.clone()).collect()
    };
    let others = of(&|h| h == Holds::OtherVariants);
    if others.len() == held.len() {
        return Identified {
            role: None,
            what: format!(
                "a data package installer ({}). The languages in it aren't built in ngfxe yet. Use {}.",
                firmware_words(&others),
                other(&others, |p| Some(p.package))
            ),
            builds: Vec::new(),
            members: Vec::new(),
            without_variant: Vec::new(),
            loader_of: Vec::new(),
            modem_of: Vec::new(),
            without_software: Vec::new(),
            kind: FileKind::Unknown,
        };
    }
    let main = of(&|h| matches!(h, Holds::Whole | Holds::MainImage | Holds::Others));
    let variant = of(&|h| h == Holds::Variant);
    let loader_of = of(&|h| h == Holds::Loader);
    let (role, builds) = if !main.is_empty() {
        (FileRole::Installer, main)
    } else if !variant.is_empty() {
        (FileRole::VariantInstaller, variant)
    } else {
        (FileRole::LoaderPackage, loader_of.clone())
    };
    let without_variant = of(&|h| h == Holds::MainImage);
    let words = firmware_words(&builds);
    // the other installer, by its package's usual name
    let what = match role {
        FileRole::LoaderPackage => loader_words(&builds),
        FileRole::VariantInstaller => {
            let first = other(&builds, |p| Some(p.package));
            format!("a second installer ({words}): languages without the phone's software, which is in {first}")
        }
        _ if without_variant.is_empty() => {
            let apart = builds.iter().filter(|b| !loader_of.contains(b)).find_map(|b| apart(b));
            let apart = apart.map(|(_, l)| format!("; its flash loader is in a package of the {}", l.of));
            format!("a data package installer ({words}){}", apart.unwrap_or_default())
        }
        _ => {
            let second = other(&without_variant, |p| p.variant_package);
            format!("a data package installer ({words}); the languages of the tested variant are in {second}")
        }
    };
    Identified {
        role: Some(role),
        what,
        builds,
        members: Vec::new(),
        without_variant,
        loader_of,
        modem_of: Vec::new(),
        without_software: Vec::new(),
        kind: FileKind::Unknown,
    }
}

/// The phone of the registered build `build` and the flash loader it takes from another phone's package, where it does
/// (`PackageRule::loader_apart`).
fn apart(build: &str) -> Option<(&'static str, LoaderPin)> {
    let (p, b) = crate::recipe::pinned(build)?;
    let (_, rule) = p.package_of(b)?;
    Some((p.model_name(), rule.loader_apart(b.pins?)?))
}

/// What another phone's package is that holds the flash loader of `builds`: whose it is, and beside which phones'
/// installers it goes.
fn loader_words(builds: &[String]) -> String {
    let (whose, phones) = loader_facts(builds);
    format!("a package of the {whose}: the flash loader in it is needed beside the installer of the {phones}")
}

/// [`loader_words`] for that flash loader itself, given alone.
fn loose_loader_words(builds: &[String]) -> String {
    let (whose, phones) = loader_facts(builds);
    format!("the flash loader of the {whose}, needed beside the installer of the {phones}")
}

/// Whose package the flash loader of `builds` is in, and those builds' phones.
fn loader_facts(builds: &[String]) -> (&'static str, String) {
    let of: Vec<_> = builds.iter().filter_map(|b| apart(b)).collect();
    let mut phones: Vec<&str> = of.iter().map(|(phone, _)| *phone).collect();
    phones.dedup();
    let whose = of.first().map_or("another phone", |(_, l)| l.of);
    (whose, phones.join(" and the "))
}

/// The package `pick` takes of the pins of the first of `builds`, by its usual name.
fn other(builds: &[String], pick: impl Fn(&BuildPins) -> Option<FilePin>) -> &'static str {
    let pins = builds.first().and_then(|b| crate::recipe::pinned(b)?.1.pins);
    pins.and_then(pick).map_or("another installer", |f| f.name)
}

/// The factory table's rows for the builds no product lists among those of the file `name`, identified as `is`: each its
/// model's row with that build alone, the file in the installer's place ([`crate::unlisted::Unlisted::support`]), or, where
/// it lacks the phone's software, as the second installer beside the one with that. A host sends them beside a file (the
/// protocol's `FirmwareFile.unlisted`) so a page can show the build's card.
#[must_use]
pub fn unlisted_rows(name: &str, is: &Identified) -> Vec<crate::support::ModelSupport> {
    let row = |b: &String| {
        let u = Unlisted::by_id(b)?;
        let Some((_, software)) = is.without_software.iter().find(|(of, _)| of == b) else {
            return u.support(base(name));
        };
        let mut row = u.support(software.as_deref().unwrap_or("the installer with the phone's software"))?;
        for b in &mut row.builds {
            b.files.insert(1, support::variant_installer_file(base(name)));
        }
        Some(row)
    };
    let builds = is.builds.iter().filter(|b| crate::recipe::pinned(b).is_none());
    builds.filter_map(row).collect()
}

/// What a folder `name` given whole is, its `files` each its path under the folder and its bytes: the installers in it,
/// as one ([`identify`]); or, with none, an unpacked or installed package, its files identified as one set; no role, and
/// a description saying so, where none is a package's file.
#[must_use]
pub fn identify_files(name: &str, files: Vec<(String, Vec<u8>)>) -> Identified {
    let mut i = identify_folder(name, files);
    i.kind = file_kind(base(name), None, &i);
    settle(&mut i, &[]);
    i
}

/// [`identify_files`] without the kind.
fn identify_folder(name: &str, files: Vec<(String, Vec<u8>)>) -> Identified {
    let within = |i: Identified| Identified {
        what: format!("a folder with {}", i.what),
        ..i
    };
    let held = installers_hold(&files);
    if let Some(i) = engine_package(&files, &held, true) {
        return within(i);
    }
    if held.iter().any(|(_, h)| *h != Holds::Loader) {
        return within(installer_of(&held));
    }
    let mut packed = files.iter().filter(|(_, b)| b.starts_with(b"MZ") || is_archive(b));
    let of_one = |(n, b): &(String, Vec<u8>)| {
        open_package(base(n), b)
            .ok()
            .and_then(|(s, root)| unregistered(&s, root))
    };
    if let Some(i) = packed.find_map(of_one) {
        return within(i);
    }
    // the flash loader of another phone's package beside the phone's own files unpacked
    if let Some(loose) = identify_loose(files) {
        return Identified {
            loader_of: held.into_iter().map(|(b, _)| b).chain(loose.loader_of).collect(),
            ..loose
        };
    }
    if !held.is_empty() {
        return within(installer_of(&held));
    }
    Identified {
        role: None,
        builds: Vec::new(),
        what: format!("{}: a folder with no firmware files", base(name)),
        members: Vec::new(),
        without_variant: Vec::new(),
        loader_of: Vec::new(),
        modem_of: Vec::new(),
        without_software: Vec::new(),
        kind: FileKind::Unknown,
    }
}

/// Whether a file's first bytes `head` are one of a firmware package's files by their content (a Phoenix flash
/// container or window, a package's manifest, a product file, an installer), so a host routes a file dropped anywhere
/// to a build, never by its name (the desktop's drop). A quick check; the file is identified whole afterwards
/// ([`identify`]).
#[must_use]
pub fn looks_like_package(head: &[u8]) -> bool {
    let Ok((s, n)) = open_package("head", head) else {
        return false;
    };
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    s.interpretation(n, &ctx).ok().flatten().is_some_and(|c| {
        let f = c.format.as_str();
        [
            "phoenix.",
            "ppm.window",
            "dp.product-type-ini",
            "dp.product-code-ini",
            "pm.pm-file",
            "installer.",
        ]
        .iter()
        .any(|p| f.starts_with(p))
    })
}

/// The members of the set `files` make, matched to their builds; `None` where none is one of a package's files. A flash
/// file that says nothing of itself, under a name no build's has, has no role and says what it needs.
fn identify_loose(files: Vec<(String, Vec<u8>)>) -> Option<Identified> {
    let set = crate::unpack::set(files).ok()?;
    if let Some(whose) = crate::set::of_another_type(&set) {
        return Some(Identified {
            role: None,
            builds: Vec::new(),
            what: format!("the files of a data package of {whose}"),
            members: Vec::new(),
            without_variant: Vec::new(),
            loader_of: Vec::new(),
            modem_of: Vec::new(),
            without_software: Vec::new(),
            kind: FileKind::Unknown,
        });
    }
    let found = crate::set::found(&set);
    let named = files_by_name();
    // the flash files of a phone with an application engine, which the set knows by their form alone
    let part = |m: &ngfxe_fw_facade::set::Member| {
        if !super::engine::may_be_part(&m.name) {
            return None;
        }
        super::engine::part(&m.name, &set.bytes(m).ok()?)
    };
    let parts: Vec<Option<super::engine::Part>> = set.members.iter().map(part).collect();
    let members: Vec<SetMember> = set
        .members
        .iter()
        .zip(&parts)
        .enumerate()
        .filter_map(|(i, (m, part))| {
            let is = part.as_ref().map(super::engine::Part::member);
            by_name(&named, m, is.or_else(|| set_member(&found, i, m)))
        })
        .collect();
    let parts: Vec<super::engine::Part> = parts.into_iter().flatten().collect();
    // such a phone's own flash loader, which every version of it is written with
    let loader = |m: &ngfxe_fw_facade::set::Member| {
        if !named.iter().any(|(n, _)| n.eq_ignore_ascii_case(&m.name)) {
            return Vec::new();
        }
        let bytes = set.bytes(m).ok();
        bytes.map_or_else(Vec::new, |b| super::engine::loader_of(&m.name, &b))
    };
    let loader_of: Vec<String> = set.members.iter().flat_map(loader).collect();
    if members.is_empty() {
        let unnamed = set
            .members
            .iter()
            .any(|m| m.what == ngfxe_fw_facade::set::What::DataFile);
        return unnamed.then(|| Identified {
            role: None,
            builds: Vec::new(),
            what: "a flash file that does not say which phone it is for: give it under its own name, with the phone's \
                   software (the main flash file)"
                .to_owned(),
            members: Vec::new(),
            without_variant: Vec::new(),
            loader_of: Vec::new(),
            modem_of: Vec::new(),
            without_software: Vec::new(),
            kind: FileKind::Unknown,
        });
    }
    let mut builds: Vec<String> = Vec::new();
    for b in members.iter().flat_map(|m| m.builds.iter()) {
        if !builds.contains(b) {
            builds.push(b.clone());
        }
    }
    Some(Identified {
        role: Some(FileRole::FlashFile),
        what: match (members.as_slice(), parts.as_slice()) {
            ([_], [part]) => part.words(),
            _ => loose_words(&set, &members),
        },
        builds,
        members,
        without_variant: Vec::new(),
        loader_of,
        modem_of: parts.iter().flat_map(super::engine::Part::modem_of).collect(),
        without_software: Vec::new(),
        kind: FileKind::Unknown,
    })
}

/// The reference variant's pack id of the build `build` for a member of `kind`: its language pack's letter, its
/// content's id, its NAI file's letters (the language pack's). `None` for a content where the build is laid without
/// one.
fn reference_pack(build: &str, kind: MemberKind) -> Option<&'static str> {
    let Some((p, b)) = crate::recipe::pinned(build) else {
        // a build no product lists: its product's reference variant's
        let (ppm, content) = Unlisted::by_id(build)?.reference_ids()?;
        return match kind {
            MemberKind::LanguagePack | MemberKind::Nai => Some(ppm),
            MemberKind::ContentPack | MemberKind::ContentImage => Some(content).filter(|id| !id.is_empty()),
            _ => None,
        };
    };
    match kind {
        MemberKind::LanguagePack | MemberKind::Nai => crate::recipe::reference_pack(p, None, ImageRole::Ppm),
        // the content its recipe's procedure lays
        MemberKind::ContentPack | MemberKind::ContentImage => {
            let procedure = crate::recipe::of(p, b, &NoLibrary)?.procedure;
            crate::recipe::reference_pack(p, Some(procedure), ImageRole::Ucp)
        }
        _ => None,
    }
}

/// The set member `m`, matched as `is` ([`set_member`]), with the builds it serves by its name among `named`
/// ([`files_by_name`]): one that says nothing of itself, or of no build, is such a build's file by its name alone.
fn by_name(named: &[(String, String)], m: &ngfxe_fw_facade::set::Member, is: Option<SetMember>) -> Option<SetMember> {
    let of = named.iter().filter(|(n, _)| n.eq_ignore_ascii_case(&m.name));
    let builds: Vec<String> = of.map(|(_, b)| b.clone()).collect();
    if builds.is_empty() {
        return is;
    }
    Some(match is.filter(|x| !x.builds.is_empty()) {
        Some(mut x) => {
            let more = builds.into_iter().filter(|b| !x.builds.contains(b)).collect::<Vec<_>>();
            x.builds.extend(more);
            x
        }
        None => SetMember {
            kind: MemberKind::PackageFile,
            name: m.name.clone(),
            builds,
            pack: None,
            reference: None,
        },
    })
}

/// The set member `m` (the `i`th of its set, whose main images are `found`) as a [`SetMember`], matched; `None` for a
/// member that is none of a package's files (a product file given inside a folder is the folder's, never the build's).
fn set_member(found: &[crate::set::Found], i: usize, m: &ngfxe_fw_facade::set::Member) -> Option<SetMember> {
    use ngfxe_fw_facade::set::What;
    // a main image's builds: its registered build's ids, else the build no product lists it is
    let of_main = |pick: &dyn Fn(&crate::set::Found) -> bool| -> Vec<String> {
        found
            .iter()
            .filter(|f| pick(f))
            .flat_map(|f| {
                f.builds
                    .iter()
                    .map(|(_, b)| b.id.to_owned())
                    .chain(f.unlisted.map(|u| u.id()))
            })
            .collect()
    };
    let (kind, builds, pack) = match &m.what {
        What::MainImage(_) => (MemberKind::MainImage, of_main(&|f| f.main == i), None),
        What::LanguagePack(l) => {
            let builds = match (l.product.as_deref(), l.version.as_deref()) {
                (Some(d), Some(v)) => crate::set::builds_of(d, v),
                _ => Vec::new(),
            };
            (MemberKind::LanguagePack, builds, Some(l.letter.clone()))
        }
        // a Symbian phone's: its core's by the digest it repeats
        What::SymbianVariant(v) => (
            MemberKind::LanguagePack,
            of_main(&|f| f.languages.contains(&i)),
            v.id.clone(),
        ),
        What::ContentPack | What::ContentImage => {
            let mut builds = of_main(&|f| f.contents.contains(&i));
            for b in crate::set::content_builds(m) {
                if !builds.contains(&b) {
                    builds.push(b);
                }
            }
            let kind = if m.what == What::ContentPack {
                MemberKind::ContentPack
            } else {
                MemberKind::ContentImage
            };
            // its id; what it goes with, below
            (kind, builds, crate::set::content_id(&m.name).map(str::to_owned))
        }
        What::ProductType(t) => {
            let builds = match (t.product_type.as_deref(), t.image_file_version.as_deref()) {
                (Some(d), Some(v)) => crate::set::builds_of(d, v),
                _ => Vec::new(),
            };
            (MemberKind::ProductType, builds, None)
        }
        What::ProductCode(_) => (MemberKind::ProductCode, Vec::new(), None),
        What::Nai(n) => {
            let builds = match (n.product.as_deref(), n.version.as_deref()) {
                (Some(d), Some(v)) => crate::set::builds_of(d, v),
                _ => Vec::new(),
            };
            // a demonstration's states other letters: no variant lays it
            let letters = n.letters.as_deref().and_then(crate::set::pack_letters);
            (MemberKind::Nai, builds, letters)
        }
        // an early phone's language pack or NAI file, enciphered, its main image not here: its name says which it is
        What::DataFile => {
            let (kind, (builds, letter)) = crate::set::language_builds(&m.name)
                .map(|x| (MemberKind::LanguagePack, x))
                .or_else(|| Some((MemberKind::Nai, crate::set::nai_builds(&m.name)?)))?;
            (kind, builds, Some(letter))
        }
        What::ProductFile | What::Settings | What::Other(_) => return None,
    };
    let reference = match (&pack, builds.first()) {
        (Some(id), Some(b)) => reference_pack(b, kind).map(|r| r.eq_ignore_ascii_case(id)),
        _ => None,
    };
    let pack = if matches!(kind, MemberKind::ContentPack | MemberKind::ContentImage) {
        let rule = builds.first().and_then(|b| crate::set::rule_of_build(b));
        crate::set::content_pack(rule, &m.name).map(str::to_owned)
    } else {
        pack
    };
    Some(SetMember {
        kind,
        name: m.name.clone(),
        builds,
        pack,
        reference,
    })
}

/// A build's firmware version for people (`V 06.34`), where a registered build has one or the id is of a build no
/// product lists.
pub(super) fn firmware_of(build: &str) -> Option<String> {
    crate::recipe::pinned(build)
        .and_then(|(_, b)| support::firmware_text(b))
        .or_else(|| Unlisted::by_id(build).map(|u| u.firmware()))
        .map(|v| format!("V {v}"))
}

/// A description of a set's members: the single member's, or the members counted by kind.
fn loose_words(set: &ngfxe_fw_facade::set::Set, members: &[SetMember]) -> String {
    use ngfxe_fw_facade::set::What;
    let one = |m: &SetMember| -> String {
        let firmware = m.builds.first().and_then(|b| firmware_of(b));
        let product = |b: Option<&String>| {
            b.and_then(|b| {
                crate::recipe::pinned(b)
                    .and_then(|(_, b)| b.mcu_designator())
                    .or_else(|| Unlisted::by_id(b).map(|u| u.designator()))
            })
            .unwrap_or_default()
        };
        // a build no product lists says so
        let untested = |b: Option<&String>| {
            if b.is_some_and(|b| crate::recipe::pinned(b).is_none()) {
                format!(", {}", crate::variant::NOT_TESTED)
            } else {
                String::new()
            }
        };
        match m.kind {
            MemberKind::MainImage => match (firmware, m.builds.first()) {
                (Some(f), Some(b)) => format!(
                    "the phone's software of the {} {f} (its main image, a flash file){}",
                    product(Some(b)),
                    untested(Some(b))
                ),
                (None, Some(b)) => format!("the phone's software ({b}, its main image, a flash file)"),
                (_, None) => {
                    let img = set.members.iter().find_map(|x| match &x.what {
                        What::MainImage(i) if x.name == m.name => Some(i),
                        _ => None,
                    });
                    // why a main image does not decrypt; or for one that does, the phone it states and why no firmware
                    // of it is built
                    let why = img
                        .and_then(|i| i.why.clone())
                        .or_else(|| {
                            img.and_then(|i| {
                                i.product
                                    .as_deref()
                                    .map(|d| format!("of {}", crate::unlisted::why_not(d, i.version.as_deref())))
                            })
                        })
                        .unwrap_or_else(|| "of no product this ngfxe models".to_owned());
                    format!("a main image's flash file, {why}")
                }
            },
            MemberKind::LanguagePack => {
                let langs = set.members.iter().find_map(|x| match &x.what {
                    What::LanguagePack(l) if x.name == m.name => Some(l.languages.len()),
                    What::SymbianVariant(v) if x.name == m.name => Some(v.languages.len()),
                    _ => None,
                });
                let symbian = set
                    .members
                    .iter()
                    .any(|x| x.name == m.name && matches!(x.what, What::SymbianVariant(_)));
                // a pack of a phone no board models: what it states, and why
                let stated = set.members.iter().find_map(|x| match &x.what {
                    What::LanguagePack(l) if x.name == m.name => {
                        l.product.as_deref().map(|d| (d, l.version.as_deref()))
                    }
                    What::SymbianVariant(v) if x.name == m.name => {
                        let other = |d: &&str| !crate::unlisted::models(d);
                        v.product.as_deref().filter(other).map(|d| (d, None))
                    }
                    _ => None,
                });
                let of = match (&firmware, stated) {
                    (Some(f), _) => format!(
                        " of the {} {f}{}",
                        product(m.builds.first()),
                        untested(m.builds.first())
                    ),
                    (None, Some((d, v))) => format!(" of {}", crate::unlisted::why_not(d, v)),
                    (None, None) if symbian => String::from(
                        " of a Symbian phone: give it together with the phone's software it is for (the main flash \
                         file)",
                    ),
                    (None, None) => String::new(),
                };
                let pack = m.pack.as_deref().unwrap_or("?");
                match langs {
                    Some(n) => format!("a language pack (pack {pack}, {n} languages){of}"),
                    // known by its name: its languages are read with the phone's software beside it
                    None => format!("a language pack (pack {pack}){of}, by its name"),
                }
            }
            MemberKind::ContentPack | MemberKind::ContentImage => {
                let what = if m.kind == MemberKind::ContentPack {
                    "a content package"
                } else {
                    "a content image"
                };
                match firmware {
                    Some(f) => format!(
                        "{what} of {f}{}",
                        crate::set::content_id(&m.name).map_or_else(String::new, |id| {
                            let whose = if m.pack.is_none() { ", an operator's" } else { "" };
                            format!(" (pack {id}{whose})")
                        })
                    ),
                    None => format!("{what}: its name does not say which phone software it is for"),
                }
            }
            MemberKind::Nai => {
                let whose = match &m.pack {
                    Some(pack) => format!("the menu, variant {pack}"),
                    None => String::from("a menu no variant has"),
                };
                let read = set
                    .members
                    .iter()
                    .any(|x| x.name == m.name && matches!(x.what, What::Nai(_)));
                format!(
                    "a NAI file ({whose}){}{}",
                    firmware.map_or_else(String::new, |f| format!(
                        " of the {} {f}{}",
                        product(m.builds.first()),
                        untested(m.builds.first())
                    )),
                    if read { "" } else { ", by its name" }
                )
            }
            MemberKind::EngineCore => format!(
                "the phone's software{}",
                firmware.map_or_else(String::new, |f| format!(" of the {} {f}", product(m.builds.first())))
            ),
            MemberKind::ProductType => format!(
                "a package's product-type file{}",
                firmware.map_or_else(String::new, |f| format!(" ({} {f})", product(m.builds.first())))
            ),
            MemberKind::ProductCode => "a product-code file: a row of a package's table of variants".to_owned(),
            MemberKind::PackageFile => format!(
                "a flash file{}, by its name",
                firmware.map_or_else(String::new, |f| format!(" of the {} {f}", product(m.builds.first())))
            ),
        }
    };
    if let [m] = members {
        return one(m);
    }
    let count = |k: MemberKind| members.iter().filter(|m| m.kind == k).count();
    let mut parts: Vec<String> = members
        .iter()
        .filter(|m| m.kind == MemberKind::MainImage)
        .map(one)
        .collect();
    for (k, singular, plural) in [
        (
            MemberKind::EngineCore,
            "the phone's software",
            "the software of several versions",
        ),
        (MemberKind::LanguagePack, "a language pack", "language packs"),
        (MemberKind::ContentPack, "a content package", "content packages"),
        (MemberKind::ContentImage, "a content image", "content images"),
        (MemberKind::Nai, "a NAI file", "NAI files"),
        (MemberKind::PackageFile, "a flash file", "flash files"),
        (MemberKind::ProductType, "the product-type file", "product-type files"),
        (MemberKind::ProductCode, "a product-code file", "product-code files"),
    ] {
        match count(k) {
            0 => {}
            1 => parts.push(singular.to_owned()),
            n => parts.push(format!("{n} {plural}")),
        }
    }
    format!("a package's files: {}", parts.join(", "))
}

/// Whether the file `name` with `bytes` is a product file: by its name (`.pm`), else by its content, an ASCII text of a
/// `.pm`'s grammar, well formed, with records (the probe `pm.pm-file`'s rule).
pub(super) fn is_product_file(name: &str, bytes: &[u8]) -> bool {
    if base(name).to_ascii_lowercase().ends_with(".pm") {
        return true;
    }
    let text = !bytes.is_empty() && bytes.iter().all(|b| *b != 0 && *b < 0x80);
    text && {
        let pm = ngfxe_fw_facade::pm::read(bytes);
        pm.is_well_formed() && pm.record_count() > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_neither_is_said_so() {
        let x = identify("notes.txt", b"hello");
        assert_eq!(x.role, None);
        assert!(x.builds.is_empty());
        assert_eq!(x.what, "neither a data package installer nor a Phoenix product file");
        let y = identify("C:\\Downloads\\setup.exe", b"MZ not an installer");
        assert_eq!(y.role, None);
        assert_eq!(y.what, "not a data package installer of a firmware this ngfxe builds");
    }

    /// A package of a phone ngfxe has none of says which phone it is for, and which type of that phone there is.
    #[test]
    fn a_package_of_another_phone_names_it() {
        use ngfxe_testkit::synth::isc::{IsFile, IsSetSpec, build};
        let of = |type_: &str| {
            let ini = format!("[ProductInfo]\r\nProductType={type_}\r\n[Flashing]\r\nImageFile=shared_03.600\r\n");
            let file = IsFile::new("the_type.ini", 1, ini.into_bytes(), true);
            let set = build(&IsSetSpec::new(&["", type_], vec![file]));
            identify("x.exe", &ngfxe_testkit::synth::launcher::installer_b(&set).bytes)
        };
        let x = of("ZZ-99");
        assert_eq!((x.role, x.builds.len()), (None, 0));
        assert_eq!(
            x.what,
            "a data package installer of the ZZ-99, a phone ngfxe doesn't have"
        );
        // a type of a modelled phone that no build is of, in the words of every other refusal
        for one in crate::unlisted::other_types() {
            let x = of(&one);
            assert_eq!((x.role, x.builds.len()), (None, 0), "{one}");
            assert_eq!(
                x.what,
                format!("a data package installer of {}", crate::unlisted::why_not(&one, None))
            );
        }
    }

    /// A package that holds other variants' files alone serves no build: what it is, and the package to use.
    #[test]
    fn a_package_without_the_variant_that_is_built_serves_no_build() {
        let r = recipes(&NoLibrary).into_iter().next().expect("a registered build");
        let x = installer_of(&[(r.build.clone(), Holds::OtherVariants)]);
        assert_eq!((x.role, x.builds.len()), (None, 0));
        assert_eq!(
            x.what,
            format!(
                "a data package installer ({} MCU {}). The languages in it aren't built in ngfxe yet. Use {}.",
                r.product, r.firmware, r.installer
            )
        );
        // beside a flash loader it is that loader's package
        let both = [(r.build.clone(), Holds::OtherVariants), (r.build, Holds::Loader)];
        assert_eq!(installer_of(&both).role, Some(FileRole::LoaderPackage));
    }

    #[test]
    fn a_product_file_by_another_name_serves_every_build_that_takes_one() {
        // a synthetic .pm: one record, well formed
        let x = identify("mine.pm", b"[1]\n0=0001\n");
        assert_eq!(x.role, Some(FileRole::ProductFile));
        let (take, without): (Vec<_>, Vec<_>) = recipes(&NoLibrary).into_iter().partition(|r| r.pm.is_some());
        assert_eq!(x.builds.len(), take.len());
        assert!(!without.is_empty() && without.iter().all(|r| !x.builds.contains(&r.build)));
        assert!(x.what.contains("the build checks it"), "{}", x.what);
        // one that does not parse, and one with no record
        let bad = identify("mine.pm", b"hello");
        assert_eq!(bad.role, None);
        assert!(
            bad.what
                .starts_with("not a Phoenix product file this build reads: 1 malformed"),
            "{}",
            bad.what
        );
        assert_eq!(
            identify("empty.pm", b"").what,
            "not a Phoenix product file this build reads: no record in it"
        );
    }
}
