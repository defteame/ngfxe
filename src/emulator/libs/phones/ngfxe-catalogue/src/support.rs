// SPDX-License-Identifier: MPL-2.0

//! What this ngfxe runs and builds, per model and hardware revision
//! (`docs/architecture/phones-as-data.md#the-catalogue`): the models, their boards, whether this build models each, and
//! each registered build the factory makes from a person's firmware package, with the package's files. A family being
//! brought up has no row: a person is offered only what boots. Nor has a model the apps hold back until it runs at
//! real time (`crate::held`). The desktop's core sends the table to the page as it is; `cargo xtask gen ts` writes it
//! for the browser (`@ngfxe/core`'s `generated/firmware.json`) with no factory, session or translator.
//! `ngfxe_app_proto::support` is the protocol's view of it, field for field.
//!
//! **The package's files**: the data package installer (an InstallShield set in its PE overlay; in the EMEA/APAC 9.x
//! packages a solid `.dpc` inside it), from which the MCU image is decrypted; for a version whose package with the main
//! image lacks the variant, a second installer that holds it; for one whose own package lacks the flash loader its
//! memory is written with, another phone's package that holds it; and the Phoenix product file (`.pm`) the permanent
//! memory is written from. The product file is optional where the package rule lists `PmSource::Bare`
//! (set by the factory's tests).

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_desc::{
    Board, Build, BuildPins, BuildStatus, DspImpl, Fact, FamilyStatus, FirmwarePairing, ImageRole, LoaderPin,
    PackageRule, PmSource, Product, SwVersion,
};
use serde::Serialize;

use crate::catalogue::Catalogue;

/// What a file is for in a build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    /// The data package installer.
    Installer,
    /// A second data package installer, with the variant: a version's whose package with the main image lacks it.
    VariantInstaller,
    /// Another phone's data package, for the flash loader in it alone: a version's whose own package holds none.
    LoaderPackage,
    /// The Phoenix product file (`.pm`).
    ProductFile,
    /// One of a package's files given loose (a main image's flash file, a pack, a manifest, or a folder or archive of
    /// them), which a build takes with the rest of its set. Never a row of the table.
    FlashFile,
}

/// A file a build needs, as its package names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackageFile {
    /// What it is for.
    pub role: FileRole,
    /// Its name (`rh20_408.exe`, `6220.pm`).
    pub name: String,
    /// What it is, in a word or two after its name (`installer`, `product file`).
    pub what: String,
    /// Its format, for people.
    pub format: String,
    /// The build is also made without it (omitted when false): a product file where the factory lays the product's
    /// dies without one. The factory then makes the permanent memory, and the phone sets itself up at first start.
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub optional: bool,
}

/// A firmware version the factory builds an image of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BuildSupport {
    /// The build (`rh20-0408`).
    pub build: String,
    /// The firmware, for people (`V 04.08`).
    pub firmware: String,
    /// The boards it runs on (the catalogue's pairing, those this build models).
    pub boards: Vec<String>,
    /// The files it is built from.
    pub files: Vec<PackageFile>,
    /// Its package has no content pack (omitted when false): an early phone's, whose loose files are the main image and
    /// a language pack.
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub no_content: bool,
    /// The name of the NAI file its package lays beside each language pack (omitted where it lays none), `?` in the
    /// place of the pack's letters ([`nai_name`]: `rh640_nai7.02?`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nai: Option<String>,
    /// The files its package is made of, by name, where the build is taken by them (omitted otherwise): one laid without
    /// a product file by a rule that names no source for its permanent memory. Its files unpacked say too little of
    /// themselves, so a package given unpacked is whole when each of these is there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub package_files: Vec<String>,
    /// The files of its package by what each is, of a phone with an application engine (omitted otherwise): given
    /// unpacked, it is whole when one of each is there, of whichever variant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineFiles>,
    /// The SHA-256 of the die its golden tests run.
    pub die: String,
    /// The images it makes: the reference image first, then the one without a product file where the package rule lays
    /// one.
    pub dies: Vec<DieSupport>,
    /// What a launcher offers to run its DSP, by name (`lle`, `hle`), the default first ([`dsp_offer`]). The stand-in
    /// is offered only where the build was recorded on it; any other image runs only the DSP's own code.
    pub dsp: Vec<String>,
    /// How far the emulator's tests know it ([`Trial`]): omitted for a verified build; [`Trial::NotFullyTested`] for
    /// one being brought up, its die pinned or not; [`Trial::NotTested`] for a version no build registers
    /// ([`unlisted_model`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trial: Option<Trial>,
}

/// The files a phone with an application engine is laid from, each as a card asks for it while it is not there: by its
/// name of a registered build's, of another version's by what it is, with a registered build's name as an example.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EngineFiles {
    /// The modem's image (`RA2_5227.5501`).
    pub modem: String,
    /// The engine's core, the phone's software itself (`RA2n5227.c01`).
    pub core: String,
    /// The reference variant's file (`RA2n5227.l01`): any other variant's does as well.
    pub variant: String,
    /// The user disk that goes with the variant, by its number (`RA2n5227.u01`); omitted for a phone whose variants
    /// hold it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_disk: Option<String>,
    /// The flash loader, where the phone's own packages hold it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
}

/// How far the emulator's tests know an image. The mark shows wherever the image does (a build's card, the build's end,
/// the list of images, the phone's page, the command line); an image installs whether tested or not. One rule, by die
/// id alone ([`trial`]): a build's main image is its key, and a variant is what is laid beside it.
///
/// | the die | its mark |
/// |---|---|
/// | a verified build's reference variant (`rh20-0634`, `rh20-0634-bare`), from any form | none: the tests run it |
/// | another variant of a verified build (`rh20-0634-0510960`; `rh20-0634-pack-e`, a `.rar` of 06.34 among them) | [`Trial::NotTrialled`] |
/// | a build being brought up, its die pinned (`rm30-v0352`) or not | [`Trial::NotFullyTested`], whatever its variant |
/// | a main image no build is keyed by (`rh20-v0515`, `rh20-v0515-0510960-bare`), or a registered build never verified | [`Trial::NotTested`], whatever its variant |
///
/// A `.rar` of 06.34 with pack E (`rh20-0634-pack-e`) is the second row, though its die is the installer's Euro E die
/// byte for byte (the factory's long row).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trial {
    /// An untested variant: a tested build's main image, byte for byte, with another variant's language pack and
    /// content; built through the factory's checks but not run by the tests.
    NotTrialled,
    /// An untested version: phone software no build registers (its main image no build's key), built through the
    /// factory's checks by its product's package rule.
    NotTested,
    /// A version not fully tested: a build being brought up, whose goldens cover part of it; built through the
    /// factory's checks, and byte for byte its pinned die where it pins one.
    NotFullyTested,
}

/// The mark of die `die` (`<build>[-<variant>][-bare]`) in [`crate::CATALOGUE`], by [`Trial`]'s table.
#[must_use]
pub fn trial(die: &str) -> Option<Trial> {
    let d = crate::ids::read_die_id(die);
    match crate::CATALOGUE.build(d.build).map(|(_, b)| build_trial(b)) {
        Some(None) => d.variant.map(|_| Trial::NotTrialled),
        Some(Some(t)) => Some(t),
        None => Some(Trial::NotTested),
    }
}

/// The mark of a registered build's reference image: none for a verified build, which the tests run in full;
/// [`Trial::NotFullyTested`] for one being brought up, though its die is pinned and its goldens run (a person may build
/// and run it, and is told so); [`Trial::NotTested`] for one never verified.
fn build_trial(b: &Build) -> Option<Trial> {
    match b.status {
        BuildStatus::Verified { .. } => None,
        BuildStatus::Bringup { .. } => Some(Trial::NotFullyTested),
        BuildStatus::Unverified => Some(Trial::NotTested),
    }
}

/// An image a build makes: its reference image, or the one laid without a product file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DieSupport {
    /// Its die id (`rh20-0408`, `rh20-0408-bare`: [`crate::ids::die_id`]): the build its factory stamp names.
    pub id: String,
    /// The SHA-256 of the die the tests run, hex; empty where the build pins none.
    pub sha256: String,
    /// Its permanent memory is laid from a product file; else the factory makes its starting content and the phone sets
    /// itself up at first start.
    pub product_file: bool,
    /// The DSP implementations it runs fully with (it reaches the network and meets the scenario goldens), by name, as
    /// the tests measured them (`PackageRule::pm_sources`); `None` where nothing is stated.
    pub runs_fully_with: Option<Vec<String>>,
}

/// A form a firmware package comes in, as the table sends it ([`Form`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FormSupport {
    /// Its id (`installer`, `zip`, `7z`, …).
    pub id: String,
    /// The factory builds a phone from a package in this form.
    pub taken: bool,
    /// What it is ([`Form::words`]).
    pub words: String,
    /// The file endings it goes by ([`Form::names`]).
    pub names: Vec<String>,
    /// What a build takes from it, where its words say only what it is ([`Form::holds`]).
    pub holds: Option<String>,
    /// Where it is not taken: what to do instead ([`Form::instead`]).
    pub instead: Option<String>,
    /// Example file names of this form ([`Form::examples`]).
    pub examples: Vec<String>,
}

/// A form a firmware package comes in, with its text for a page: what it is, its endings, what a build takes from it,
/// and, where the factory does not take it, what to do instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Form {
    /// Its id.
    pub id: &'static str,
    /// The factory builds a phone from a package in this form (a test builds from it; see [`FORMS`]).
    pub taken: bool,
    /// What it is, in plain words; a page shows its endings beside them.
    pub words: &'static str,
    /// The file endings it goes by (none: it has no one ending).
    pub names: &'static [&'static str],
    /// What a build takes from it, where `words` says only what it is (an archive).
    pub holds: Option<&'static str>,
    /// What to do instead, where it is not taken (a page names its other tab after it).
    pub instead: Option<&'static str>,
    /// File names of this form in the packages people have, for a page to show (a firmware library \[C\]). Examples
    /// only: a file is known by its content, never its name.
    pub examples: &'static [&'static str],
}

/// What an archive the factory opens holds for a build: either form beside it (the installer, the package's files
/// unpacked).
const ARCHIVE_HOLDS: &str = "of either";

/// The forms a firmware package comes in and whether the factory builds from each. A file is identified by its content
/// (`personal::identify`), never its name.
///
/// - **Taken** where a test in `tests/tests/factory.rs` builds the build's pinned dies byte for byte from that form:
///   the long rows `built_from_form` (the installer inside a `.zip`; the unpacked flash files in a `.zip`, a `.7z` and
///   a RAR 4 `.rar`, its main image stored and its packs coded; the installer in a RAR 5 `.rar`), the long rows
///   `built_from_set` (the flash files given loose, the die laid without a product file; an unpacked folder with the
///   product file, the reference die), and every factory test (the installer itself).
/// - **Not taken**: an update package (language or content packs only, no phone software); a whole memory image read
///   from a phone (a firmware image, not a package).
pub const FORMS: [Form; 7] = [
    Form {
        id: "installer",
        taken: true,
        words: "The data package installer (.exe), usually tens of MB. ngfxe never runs or installs it: it extracts \
                the file and takes only what it needs.",
        names: &[".exe"],
        holds: None,
        instead: None,
        examples: &[
            "RH-20_DP_ver_14_0_mcusw_06_34.exe", // not-a-model-name: an example of a file's name
            "NPL-5_v_4_0_LTA_mcusw_3_17.exe",    // not-a-model-name: an example of a file's name
            "RH-37dp_v_10.00_mcu06.22.exe",      // not-a-model-name: an example of a file's name
        ],
    },
    Form {
        id: "zip",
        taken: true,
        words: "An archive",
        names: &[".zip"],
        holds: Some(ARCHIVE_HOLDS),
        instead: None,
        examples: &[],
    },
    Form {
        id: "7z",
        taken: true,
        words: "An archive",
        names: &[".7z"],
        holds: Some(ARCHIVE_HOLDS),
        instead: None,
        examples: &[],
    },
    Form {
        id: "rar",
        taken: true,
        words: "An archive",
        names: &[".rar"],
        holds: Some(ARCHIVE_HOLDS),
        instead: None,
        examples: &[],
    },
    Form {
        id: "folder-or-flash-files",
        taken: true,
        words: "The unpacked files, or a folder of them.",
        names: &[],
        holds: None,
        instead: None,
        examples: &["rh2040pra04.080", "rh2040_04.08a", "rh2040_04.08.ucp_a"],
    },
    Form {
        id: "update-package",
        taken: false,
        words: "An update package",
        names: &[],
        holds: None,
        instead: Some("add the full package"),
        examples: &[],
    },
    Form {
        id: "flash-image",
        taken: false,
        words: "A flash image",
        names: &[],
        holds: None,
        instead: Some("use"),
        examples: &[],
    },
];

/// A hardware revision of a model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RevisionSupport {
    /// The board's id.
    pub board: String,
    /// Its name for people (`HWID 0901`); empty where no document gives it.
    pub name: String,
    /// The catalogue's title.
    pub title: String,
    /// This build models it.
    pub runs: bool,
    /// Why not, for people (`… isn't emulated`); the resolver's reason is [`crate::modelled()`]'s.
    pub why: Option<String>,
}

/// A model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelSupport {
    /// The type designator.
    pub product: String,
    /// The marketing name.
    pub model: String,
    /// The other names its type was sold under, in the catalogue's order (left out of the JSON where it has none).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    /// Its default look (`package/look`, a built-in picture look), empty where it has none.
    pub skin: String,
    /// Its hardware revisions.
    pub revisions: Vec<RevisionSupport>,
    /// The firmware versions the factory builds.
    pub builds: Vec<BuildSupport>,
}

/// The table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Support {
    /// The models the emulator runs, by name.
    pub models: Vec<ModelSupport>,
    /// The forms a firmware package comes in, and whether the factory builds from each ([`FORMS`]).
    pub forms: Vec<FormSupport>,
}

/// A version for people: in the `MM.mm` form as the factory's recipes and the bulletins spell it (`04.08`), in the
/// dotted form whole, as `sw.txt` spells it and its build id holds it (`4.0421.4`, `7.0642.0ch`).
#[must_use]
pub fn version_text(v: SwVersion) -> String {
    match v {
        SwVersion::MajorMinor { major, minor } => format!("{major:02}.{minor:02}"),
        SwVersion::Dotted { .. } | SwVersion::ShortDotted { .. } => format!("{}", v.id_fragment()),
    }
}

/// The version of `b` a person knows it by, without its `V`: the application engine's as the phone writes it
/// (`05.22(07)`), else the main image's ([`version_text`]). `None` for a build that states neither.
#[must_use]
pub fn firmware_text(b: &Build) -> Option<String> {
    let engine = b.identity.engine().map(str::to_owned);
    engine.or_else(|| b.mcu_version().map(version_text))
}

/// The version for people of a build of `product` that no product lists, read by `rule`: the application engine's as the
/// phone writes it (`crate::engine`), else the main image's ([`version_text`]).
#[must_use]
pub fn unlisted_text(product: &Product, rule: &PackageRule, version: SwVersion) -> String {
    if crate::engine::is_by_engine(rule) {
        crate::engine::text_of(product, version)
    } else {
        version_text(version)
    }
}

/// A revision for people: its HWID (`HWID 0901`) or its range with an en dash (`HWID 0901–0903`); nothing where no
/// document gives one (such a model has one revision here, and the apps name none: its id means nothing to a person).
#[must_use]
pub fn revision_name(b: &Board) -> String {
    match b.hwid.value() {
        None => String::new(),
        Some(h) if h.first == h.last => format!("HWID {}", h.first),
        Some(h) => format!("HWID {}–{}", h.first, h.last),
    }
}

/// The installer `name` as a row names it: its payload in a solid `.dpc` where `dpc`, else in its PE overlay.
fn installer_file(name: &str, dpc: bool) -> PackageFile {
    PackageFile {
        role: FileRole::Installer,
        name: name.to_owned(),
        what: "installer".to_owned(),
        format: if dpc {
            "a Windows installer (.exe): an InstallShield set, its payload in a solid .dpc".to_owned()
        } else {
            "a Windows installer (.exe): an InstallShield set in its PE overlay".to_owned()
        },
        optional: false,
    }
}

/// The installer `name` of a variant's own package as a row names it.
#[must_use]
pub fn variant_installer_file(name: &str) -> PackageFile {
    PackageFile {
        role: FileRole::VariantInstaller,
        what: "second installer".to_owned(),
        ..installer_file(name, false)
    }
}

/// The package another phone's flash loader is taken from, as a row names it: the first of those known to hold it.
fn loader_file(pin: LoaderPin) -> Option<PackageFile> {
    pin.packages.first().map(|p| PackageFile {
        role: FileRole::LoaderPackage,
        what: format!("package of the {}", pin.of),
        ..installer_file(p.name, false)
    })
}

/// The flash loader a version of `product` that no product lists, read by `rule`, takes from another phone's package, as
/// its registered builds do (`PackageRule::loader_apart`); `None` where they take it from their own, or need none.
#[must_use]
pub fn loader_apart(product: &Product, rule: &PackageRule) -> Option<LoaderPin> {
    let pins = product.shared_builds().find_map(|b| b.pins)?;
    rule.loader_apart(pins)
}

/// The product file `name` as a row names it, `optional` where a die is laid without one too.
fn product_file(name: &str, optional: bool) -> PackageFile {
    PackageFile {
        role: FileRole::ProductFile,
        name: name.to_owned(),
        what: "product file".to_owned(),
        format: "a Phoenix product file (.pm): the product's permanent memory".to_owned(),
        optional,
    }
}

/// The files of a build's package: the installer, the variant's own installer where its pins name one
/// (`BuildPins::variant_package`), another phone's package where `rule` takes its flash loader from one
/// (`PackageRule::loader_apart`), and the product file the pins name, if any (`BuildPins::product_file`), optional
/// where `rule` lays a die without one.
fn files(pins: &BuildPins, rule: Option<&PackageRule>) -> Vec<PackageFile> {
    let no_product_file = rule.is_some_and(|r| r.lays_from(PmSource::Bare));
    let installer = installer_file(pins.package.name, pins.container.is_some());
    let product_file = pins.product_file.map(|f| product_file(f.name, no_product_file));
    let variant = pins.variant_package.map(|p| variant_installer_file(p.name));
    let loader = rule.and_then(|r| r.loader_apart(pins)).and_then(loader_file);
    core::iter::once(installer)
        .chain(variant)
        .chain(loader)
        .chain(product_file)
        .collect()
}

/// The files of `b`'s package by name, where it is taken by them ([`BuildSupport::package_files`]): the members its pins
/// name, those a flash loader writes, and that loader where the package holds it. Empty for every other build.
#[must_use]
pub fn package_files(p: &Product, b: &Build) -> Vec<String> {
    let by_name =
        |pins: &&BuildPins, rule: &PackageRule| pins.product_file.is_none() && !rule.lays_from(PmSource::Bare);
    let of = b.pins.zip(p.package_of(b).map(|(_, rule)| rule));
    let Some((pins, rule)) = of.filter(|(pins, rule)| by_name(pins, rule)) else {
        return Vec::new();
    };
    let one = |role| pins.member(role);
    let written = pins.members_of(ImageRole::Ape);
    let loader = rule.loader.as_ref().and_then(Fact::value);
    let own = loader.filter(|_| rule.loader_apart(pins).is_none());
    [ImageRole::Mcu, ImageRole::Ppm, ImageRole::Ucp, ImageRole::Nai]
        .into_iter()
        .filter_map(one)
        .chain(written)
        .chain(own.and_then(|l| l.members.first().copied()))
        .map(str::to_owned)
        .collect()
}

/// The files a build of `p` read by `rule` is laid from, of a phone with an application engine: `b`'s by their names, or
/// (`None`) a version's no product lists, by what they are.
fn engine_files(p: &Product, rule: Option<&PackageRule>, b: Option<&Build>) -> Option<EngineFiles> {
    let rule = rule.filter(|r| crate::engine::is_by_engine(r))?;
    let pins = match b {
        Some(b) => b.pins?,
        None => p.shared_builds().find_map(|b| b.pins)?,
    };
    let called = |what: &str, name: &str| match b {
        Some(_) => name.to_owned(),
        None => format!("{what} (like {name})"),
    };
    let mut engine = pins.members_of(ImageRole::Ape);
    let own = rule.loader.as_ref().and_then(Fact::value);
    let own = own.filter(|_| loader_apart(p, rule).is_none());
    Some(EngineFiles {
        modem: called("the modem's software", pins.member(ImageRole::Mcu)?),
        core: called("the phone's software", engine.next()?),
        variant: called("a language file", engine.next()?),
        user_disk: engine.next().map(|n| called("its user disk", n)),
        loader: own.and_then(|l| l.members.first()).map(|n| (*n).to_owned()),
    })
}

/// Whether a package read by `pins` has a content member: a content pack, or a content image.
fn names_content(pins: &BuildPins) -> bool {
    [ImageRole::Ucp, ImageRole::ContentImage]
        .iter()
        .any(|role| pins.member(*role).is_some())
}

/// `p`'s row of the table: its designator, first marketing name, the other names, default look, `revisions` and the
/// `builds` the factory makes of it.
fn model_row(p: &Product, revisions: Vec<RevisionSupport>, builds: Vec<BuildSupport>) -> ModelSupport {
    ModelSupport {
        product: p.designator.to_owned(),
        model: p.model_name().to_owned(),
        also: p.names.iter().skip(1).map(|&n| n.to_owned()).collect(),
        skin: p.default_skin.unwrap_or_default().to_owned(),
        revisions,
        builds,
    }
}

/// A build the factory makes from a person's package: one with pins and an MCU version.
fn factory_build(catalogue: &Catalogue, p: &Product, b: &Build, runs_on: &[String]) -> Option<BuildSupport> {
    let pins = b.pins?;
    let firmware = firmware_text(b)?;
    let rule = p.package_of(b).map(|(_, rule)| rule);
    Some(BuildSupport {
        build: b.id.to_owned(),
        firmware: format!("V {firmware}"),
        boards: runs_on.to_vec(),
        files: files(pins, rule),
        no_content: !names_content(pins),
        nai: b.mcu_version().and_then(|v| nai_name(p, v)),
        package_files: package_files(p, b),
        engine: engine_files(p, rule, Some(b)),
        die: b.reference_die().unwrap_or_default().to_owned(),
        dies: dies(b, rule),
        dsp: dsp_offer(catalogue, Some(b), p.pairing_of(b), pins.board),
        trial: build_trial(b),
    })
}

/// What a launcher offers to run the DSP of an image of `build` (`None`: an image no registered build names), judged by
/// `pairing` on `board` (`docs/architecture/processors-and-dsp.md#which-runs-by-default`), by name, the default first:
/// the build's override, else the pairing's rule (`dsp::default_of`); then the DSP's own code where a core crate runs
/// every slot's kind; then what a verified build's goldens were recorded on (`dsp::recorded_of`): `["lle", "hle"]` for
/// the six tested builds. The stand-in is offered only where a build was recorded on it, which the catalogue records
/// only for a program the stand-in admits (`tests/dsp.rs` holds those to its layouts). So an image of any other program
/// (the 7250i's 5.41, or a build no product lists) is offered only the DSP's own code, and `ngfxe run` refuses
/// `--dsp hle` on it.
#[must_use]
pub fn dsp_offer(
    catalogue: &Catalogue,
    build: Option<&Build>,
    pairing: Option<&FirmwarePairing>,
    board: &Board,
) -> Vec<String> {
    let caps = catalogue.capabilities();
    let slots = crate::dsp::slots_run(board, pairing);
    let mut out: Vec<String> = Vec::new();
    let mut add = |d: DspImpl| {
        if !out.iter().any(|x| x == d.name()) {
            out.push(d.name().to_owned());
        }
    };
    for s in &slots {
        add(crate::dsp::default_of(s, build, pairing));
    }
    let lle = !slots.is_empty()
        && slots.iter().all(|s| {
            s.dsp
                .kind
                .value()
                .is_some_and(|k| crate::dsp::dsp_core_runs(caps, k).is_ok())
        });
    if lle {
        add(DspImpl::Lle);
    }
    for s in &slots {
        add(crate::dsp::recorded_of(s, build, pairing));
    }
    out
}

/// The images `b` makes: from a product file (the reference source, which every rule takes), and without one where
/// `rule` lays a die so. A build whose pins name no product file makes one image, its reference die laid without one
/// (`Build::die_without_product_file`).
fn dies(b: &Build, rule: Option<&PackageRule>) -> Vec<DieSupport> {
    if b.laid_without_product_file() {
        return vec![DieSupport {
            id: b.id.to_owned(),
            sha256: b.die_without_product_file().unwrap_or_default().to_owned(),
            product_file: false,
            runs_fully_with: rule
                .and_then(|r| r.runs_fully_with(PmSource::Bare))
                .map(|d| d.iter().map(|x| DspImpl::name(*x).to_owned()).collect()),
        }];
    }
    [PmSource::ProductFile, PmSource::Bare]
        .into_iter()
        .filter(|&source| source == crate::ids::REFERENCE_SOURCE || rule.is_some_and(|r| r.lays_from(source)))
        .map(|source| DieSupport {
            id: crate::ids::die_id(b.id, source),
            sha256: match source {
                PmSource::ProductFile => b.reference_die(),
                PmSource::Bare => b.die_without_product_file(),
            }
            .unwrap_or_default()
            .to_owned(),
            product_file: source == PmSource::ProductFile,
            runs_fully_with: rule
                .and_then(|r| r.runs_fully_with(source))
                .map(|d| d.iter().map(|x| DspImpl::name(*x).to_owned()).collect()),
        })
        .collect()
}

/// The table over `catalogue`: every product with a board its families model (none of a family being brought up, nor a
/// model the apps hold back: `crate::held::HELD_FROM_APPS`), its revisions, and the builds the factory makes of it
/// (those whose package a step of one of its families lays).
#[must_use]
pub fn table_of(catalogue: &Catalogue) -> Support {
    let mut models = Vec::new();
    let offered = catalogue
        .families
        .iter()
        .filter(|f| f.status != FamilyStatus::Bringup)
        .flat_map(|f| f.products)
        .filter(|p| !crate::held::held_from_apps(p.designator));
    for p in offered {
        let revisions = revisions_of(catalogue, p);
        if !revisions.iter().any(|r| r.runs) {
            continue;
        }
        let runs_on = runs_on(p, &revisions);
        // the factory makes a build only where a step of an enabled family lays its own pairing's package rule
        // (`Capabilities::procedures`)
        let laid = |b: &Build| {
            p.package_of(b)
                .is_none_or(|(_, rule)| catalogue.capabilities().procedure(rule.procedure))
        };
        let builds = p
            .builds
            .iter()
            .filter(|b| laid(b))
            .filter_map(|b| factory_build(catalogue, p, b, &runs_on))
            .collect();
        models.push(model_row(p, revisions, builds));
    }
    models.sort_by(|a, b| a.model.cmp(&b.model));
    let forms = FORMS
        .iter()
        .map(|f| FormSupport {
            id: f.id.to_owned(),
            taken: f.taken,
            words: f.words.to_owned(),
            names: f.names.iter().map(|&n| n.to_owned()).collect(),
            holds: f.holds.map(str::to_owned),
            instead: f.instead.map(str::to_owned),
            examples: f.examples.iter().map(|&n| n.to_owned()).collect(),
        })
        .collect();
    Support { models, forms }
}

/// The table over the enabled families ([`crate::CATALOGUE`]).
#[must_use]
pub fn table() -> Support {
    table_of(&crate::CATALOGUE)
}

/// A product's hardware revisions as the table lists them: each board, and whether this build models it.
fn revisions_of(catalogue: &Catalogue, p: &Product) -> Vec<RevisionSupport> {
    p.boards
        .iter()
        .map(|b| {
            let runs = catalogue.modelled(b).is_ok();
            RevisionSupport {
                board: b.id.to_owned(),
                name: revision_name(b),
                title: b.title.to_owned(),
                runs,
                why: (!runs).then(|| format!("{} isn't emulated", b.title)),
            }
        })
        .collect()
}

/// The boards `p`'s own pairings run its builds on, among the revisions this build models (never another product's: a
/// twin's pairing names its parent's designator).
fn runs_on(p: &Product, revisions: &[RevisionSupport]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in p.pairings.iter().flat_map(|f| f.boards.iter()) {
        if revisions.iter().any(|r| r.runs && r.board == b.id) && !out.iter().any(|x| x == b.id) {
            out.push(b.id.to_owned());
        }
    }
    out
}

/// The package rule by which `product`'s version `version`, which **no build registers with its files**
/// (`Build::pins`), is read through `pairing`: where no build `product` shares ([`Product::shared_builds`]) has pins of
/// that version, the pairing reads a package and accepts an MCU image, and `catalogue` models a board of `product`. Of a
/// phone with an application engine the version is its engine's (`crate::engine`): no registered build's engine has it,
/// and no registered build the id it gives. The factory builds such a package by this rule
/// (`ngfxe_emu_factory::unlisted::Unlisted`); its table row is [`unlisted_model`].
#[must_use]
pub fn unlisted_rule(
    catalogue: &Catalogue,
    product: &Product,
    pairing: &FirmwarePairing,
    version: SwVersion,
) -> Option<&'static PackageRule> {
    let rule = rule_of(catalogue, product, pairing)?;
    let registered = if crate::engine::is_by_engine(rule) {
        let id = crate::ids::build_id(product.designator, version);
        crate::engine::registered(product, version).is_some() || product.shared_builds().any(|b| b.id == id)
    } else {
        product
            .shared_builds()
            .any(|b| b.pins.is_some() && b.mcu_version() == Some(version))
    };
    (!registered).then_some(rule)
}

/// [`unlisted_rule`] for a main image that is no registered build's, whatever its version: one version may have
/// several (the 6600's 5.53.0 has four, one for each region's letters \[C:fw\]). None for a phone with an application
/// engine, whose builds are told by that engine's version and not by their modem's image (`crate::engine`).
#[must_use]
pub fn another_rule(
    catalogue: &Catalogue,
    product: &Product,
    pairing: &FirmwarePairing,
) -> Option<&'static PackageRule> {
    rule_of(catalogue, product, pairing).filter(|r| !crate::engine::is_by_engine(r))
}

/// The package rule of `pairing`, where it accepts an MCU image and `catalogue` models a board of `product`.
fn rule_of(catalogue: &Catalogue, product: &Product, pairing: &FirmwarePairing) -> Option<&'static PackageRule> {
    let rule = pairing.package?;
    pairing.designator(ImageRole::Mcu)?;
    product
        .boards
        .iter()
        .any(|b| catalogue.modelled(b).is_ok())
        .then_some(rule)
}

/// The name the pins of `product`'s builds ([`Product::shared_builds`]) give its product file, where one does; a
/// version no build registers takes it by that name. Where none does (the 3220's `RH-37` and the 5140's `NPL-5` builds
/// are laid without one), [`unlisted_model`] describes it (`the RH-37 product file (.pm)`) and the factory's recipe
/// names it by the product's slug (`rh37.pm`).
#[must_use]
pub fn pinned_product_file(product: &Product) -> Option<&'static str> {
    product
        .shared_builds()
        .find_map(|b| b.pins.and_then(|p| p.product_file).map(|f| f.name))
}

/// The start of the names of `product`'s NAI files, before their version (`rh640_nai`), as the pins of its builds
/// ([`Product::shared_builds`]) name them for the reference variant; `None` for a product whose packages have none.
#[must_use]
pub fn nai_stem(product: &Product) -> Option<&'static str> {
    let letters = product.reference_variant?.pack(ImageRole::Ppm)?;
    product.shared_builds().find_map(|b| {
        let name = b.pins?.member(ImageRole::Nai)?;
        name.strip_suffix(letters)?
            .strip_suffix(&nai_version(b.mcu_version()?)?)
    })
}

/// The name of the NAI file `product`'s package of `version` lays beside a language pack, by the rule of the package's
/// product-type file (`NaiFile1`): [`nai_stem`], the version, `?` in the place of the pack's letters
/// (`rh640_nai7.02?`). `None` where its packages have none.
#[must_use]
pub fn nai_name(product: &Product, version: SwVersion) -> Option<String> {
    Some(format!("{}{}?", nai_stem(product)?, nai_version(version)?))
}

/// A version as a NAI file's name spells it: `7.02`, where the other flash files have `07.02` \[C: thirteen of the
/// 1600's packages, 4.04 to 7.02\]. `None` for a dotted one.
fn nai_version(v: SwVersion) -> Option<String> {
    match v {
        SwVersion::MajorMinor { major, minor } => Some(format!("{major}.{minor:02}")),
        SwVersion::Dotted { .. } | SwVersion::ShortDotted { .. } => None,
    }
}

/// The table row of a version of `product` that **no build registers**, read by `pairing` ([`unlisted_rule`]): its
/// model with that build alone, so a host that found it among a person's files (`ngfxe_emu_factory::unlisted`) shows a
/// card as for a registered build. The row has its id (`rh20-v0515`, [`crate::ids::build_id`]; with the start of its
/// main image's `digest`, for another image of a version one has, [`crate::ids::another_build_id`]), its firmware, the
/// boards the product's pairings run its builds on, its files (`package` in the installer's place, another phone's
/// package where the product's builds take their flash loader from one, and a product file named as
/// [`pinned_product_file`] says, optional where the rule lays a die without one), no pinned die, its images by
/// die id, the DSP offer of an image no registered build names (its own code alone) and [`Trial::NotTested`]. `None`
/// where it is no such build, or no board of the product's pairings is modelled.
#[must_use]
pub fn unlisted_model(
    catalogue: &Catalogue,
    product: &Product,
    pairing: &FirmwarePairing,
    version: SwVersion,
    digest: Option<&str>,
    package: &str,
) -> Option<ModelSupport> {
    let (rule, id) = match digest {
        None => {
            let rule = unlisted_rule(catalogue, product, pairing, version)?;
            (rule, crate::ids::build_id(product.designator, version))
        }
        Some(d) => {
            let rule = another_rule(catalogue, product, pairing)?;
            (rule, crate::ids::another_build_id(product.designator, version, d)?)
        }
    };
    let revisions = revisions_of(catalogue, product);
    let runs_on = runs_on(product, &revisions);
    let board = runs_on.first().and_then(|b| catalogue.board(b))?;
    let firmware = unlisted_text(product, rule, version);
    let designator = product.designator;
    let pm_name =
        pinned_product_file(product).map_or_else(|| format!("the {designator} product file (.pm)"), str::to_owned);
    // a package no build pins: whether its payload sits in a `.dpc` is unknown, so it is named as an overlay's
    let loader = loader_apart(product, rule).and_then(loader_file);
    let files = core::iter::once(installer_file(package, false))
        .chain(loader)
        .chain([product_file(&pm_name, rule.lays_from(PmSource::Bare))])
        .collect();
    let dies = [PmSource::ProductFile, PmSource::Bare]
        .into_iter()
        .filter(|&source| rule.lays_from(source))
        .map(|source| DieSupport {
            id: crate::ids::die_id(&id, source),
            sha256: String::new(),
            product_file: source == PmSource::ProductFile,
            runs_fully_with: None,
        })
        .collect();
    let build = BuildSupport {
        build: id,
        firmware: format!("V {firmware}"),
        boards: runs_on,
        files,
        // as its product's registered packages: none of them has a content
        no_content: !product.shared_builds().filter_map(|b| b.pins).any(names_content),
        nai: nai_name(product, version),
        package_files: Vec::new(),
        engine: engine_files(product, Some(rule), None),
        die: String::new(),
        dies,
        dsp: dsp_offer(catalogue, None, Some(pairing), board),
        trial: Some(Trial::NotTested),
    };
    Some(model_row(product, revisions, vec![build]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type sold under two names is listed under the first and names the other; one with a single name writes none.
    #[test]
    fn a_type_sold_under_two_names_says_both() {
        let t = table();
        let of = |product: &str| t.models.iter().find(|m| m.product == product).expect("listed");
        assert_eq!(of("RH-19").model, "Nokia 3100");
        assert_eq!(of("RH-19").also, ["Nokia 3120"]);
        assert!(of("RH-20").also.is_empty());
        assert!(!serde_json::to_string(of("RH-20")).unwrap().contains("also"));
    }

    /// A revision reads as its HWID, a range with an en dash between its ends; one whose HWID no document gives has no
    /// name, and is its model's only one, so none is ever chosen by a name it has not.
    #[test]
    fn a_revision_reads_as_its_hwid_or_its_range() {
        let name = |id: &str| revision_name(crate::CATALOGUE.board(id).expect("a board"));
        assert_eq!(name("rh20-0901"), "HWID 0901");
        assert_eq!(name("nhm7-0801"), "HWID 0801–0802");
        assert_eq!(name("rh19-2701"), "HWID 2701–2704");
        assert_eq!(name("rm37"), "");
        for m in table().models {
            let unnamed = m.revisions.iter().filter(|r| r.name.is_empty()).count();
            assert!(
                unnamed == 0 || m.revisions.len() == 1,
                "{}: {unnamed} without a name",
                m.product
            );
        }
    }

    /// Every registered build with pins of a family that is offered (not one being brought up) is a firmware of a listed
    /// model, titled by its product and version; each listed model runs on at least one revision. A family being brought
    /// up has no model listed, nor has a model the apps hold back (`crate::held`).
    #[test]
    fn the_registered_builds_are_the_tables_builds() {
        let t = table();
        let offered = |p: &Product| {
            crate::CATALOGUE
                .families
                .iter()
                .any(|f| f.status != FamilyStatus::Bringup && f.products.iter().any(|q| core::ptr::eq(*q, p)))
        };
        for (p, b) in crate::CATALOGUE.builds() {
            if !offered(p) {
                assert!(t.models.iter().all(|m| m.product != p.designator), "{}", b.id);
                continue;
            }
            let Some(pins) = b.pins else { continue };
            if crate::held::held_from_apps(p.designator) {
                assert!(!t.models.iter().any(|m| m.product == p.designator), "{}", b.id);
                continue;
            }
            let firmware = firmware_text(b).unwrap();
            assert!(
                b.title.contains(p.designator) && b.title.contains(&firmware),
                "{}",
                b.id
            );
            let m = t
                .models
                .iter()
                .find(|m| m.product == p.designator)
                .unwrap_or_else(|| panic!("{}: its model is listed", b.id));
            let s = m.builds.iter().find(|s| s.build == b.id).unwrap();
            assert!(!s.boards.is_empty(), "{}: runs on a revision", b.id);
            assert_eq!(Some(s.die.as_str()), b.reference_die());
            assert_eq!(s.firmware, format!("V {firmware}"));
            let rule = p.package_of(b).map(|(_, rule)| rule);
            // pins with no product file: the installer alone (a version's two, where the variant is in a second one,
            // and another phone's package where the flash loader is in that), and one image laid without it, with what
            // the rule states of that source
            let Some(product_file) = pins.product_file else {
                assert_eq!(
                    s.files
                        .iter()
                        .map(|f| (f.role, f.name.as_str(), f.optional))
                        .collect::<Vec<_>>(),
                    core::iter::once((FileRole::Installer, pins.package.name, false))
                        .chain(
                            pins.variant_package
                                .map(|f| (FileRole::VariantInstaller, f.name, false))
                        )
                        .chain(rule.and_then(|r| r.loader_apart(pins)).map(|l| (
                            FileRole::LoaderPackage,
                            l.packages[0].name,
                            false
                        )))
                        .collect::<Vec<_>>(),
                    "{}",
                    b.id
                );
                let stated = rule
                    .and_then(|r| r.runs_fully_with(PmSource::Bare))
                    .map(|x| x.iter().map(|i| i.name().to_owned()).collect::<Vec<_>>());
                assert_eq!(
                    s.dies
                        .iter()
                        .map(|d| (
                            d.id.as_str(),
                            d.sha256.as_str(),
                            d.product_file,
                            d.runs_fully_with.clone()
                        ))
                        .collect::<Vec<_>>(),
                    [(b.id, s.die.as_str(), false, stated)],
                    "{}",
                    b.id
                );
                continue;
            };
            assert_eq!(s.files.len(), 2);
            assert_eq!(
                (s.files[0].name.as_str(), s.files[1].name.as_str()),
                (pins.package.name, product_file.name)
            );
            assert_eq!(
                (s.files[0].role, s.files[1].role),
                (FileRole::Installer, FileRole::ProductFile)
            );
            // the installer is always needed; the product file is optional exactly where the package rule lays a die
            // without one
            let lays_bare = p
                .pairings
                .iter()
                .filter_map(|x| x.package)
                .any(|r| r.lays_from(PmSource::Bare));
            assert!(!s.files[0].optional, "{}", b.id);
            assert_eq!(s.files[1].optional, lays_bare, "{}", b.id);
            assert_eq!(
                s.files[1].format, "a Phoenix product file (.pm): the product's permanent memory",
                "{}",
                b.id
            );
            // its images: the reference from the product file, then the one without it where the rule lays one, each by
            // die id and pinned digest with what it runs fully with
            let want: Vec<(String, String, bool)> = [(PmSource::ProductFile, b.reference_die())]
                .into_iter()
                .chain(lays_bare.then_some((PmSource::Bare, b.bare_die())))
                .map(|(source, sha)| {
                    (
                        crate::ids::die_id(b.id, source),
                        sha.unwrap_or_default().to_owned(),
                        source == PmSource::ProductFile,
                    )
                })
                .collect();
            let got: Vec<(String, String, bool)> = s
                .dies
                .iter()
                .map(|d| (d.id.clone(), d.sha256.clone(), d.product_file))
                .collect();
            assert_eq!(got, want, "{}", b.id);
            assert_eq!(s.dies[0].sha256, s.die, "{}", b.id);
            for d in &s.dies {
                let (_, source) = crate::ids::parse_die_id(&d.id);
                let stated = rule
                    .and_then(|r| r.runs_fully_with(source))
                    .map(|x| x.iter().map(|i| i.name()).collect::<Vec<_>>());
                assert_eq!(
                    d.runs_fully_with
                        .as_ref()
                        .map(|x| x.iter().map(String::as_str).collect::<Vec<_>>()),
                    stated,
                    "{}",
                    d.id
                );
                assert!(!d.sha256.is_empty(), "{}: a pinned digest", d.id);
            }
        }
        // each model its product's look, or none (the built-in Generic skin); the reference boards' products have a
        // picture each
        for m in &t.models {
            assert!(m.revisions.iter().any(|r| r.runs), "{}", m.product);
            // a revision this build does not run says so for people, by its title; one it runs, nothing
            for r in &m.revisions {
                let want = (!r.runs).then(|| format!("{} isn't emulated", r.title));
                assert_eq!(r.why, want, "{}", r.board);
            }
            let p = crate::CATALOGUE
                .products()
                .find(|p| p.designator == m.product)
                .expect("a registered product");
            assert_eq!(m.skin, p.default_skin.unwrap_or_default(), "{}", m.product);
        }
        for b in crate::CATALOGUE.reference().boards() {
            let p = crate::CATALOGUE.product_of(b.id).expect("its product");
            let m = t.models.iter().find(|m| m.product == p.designator).expect("listed");
            assert!(!m.skin.is_empty(), "{}: a picture", m.product);
        }
    }

    /// The table lists [`FORMS`] in order, each once: the installer and a `.rar` (`ngfxe-fmt-archive`'s reader)
    /// taken, an update package not.
    #[test]
    fn the_forms_are_listed_once_each() {
        let t = table();
        let ids: Vec<&str> = t.forms.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, FORMS.iter().map(|f| f.id).collect::<Vec<_>>());
        let mut once = ids.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), ids.len());
        let taken = |id: &str| t.forms.iter().find(|f| f.id == id).map(|f| f.taken);
        assert_eq!(taken("installer"), Some(true));
        assert_eq!(taken("rar"), Some(true));
        assert_eq!(taken("update-package"), Some(false));
        // every form says what it is; one not taken says what to do instead, a taken one does not; an archive says what
        // a build takes from it
        for f in &t.forms {
            assert!(f.words.len() > 8, "{}: its words", f.id);
            assert_eq!(
                f.instead.is_some(),
                !f.taken,
                "{}: what to do instead where not taken",
                f.id
            );
        }
        let zip = t.forms.iter().find(|f| f.id == "zip").expect("listed");
        assert_eq!(zip.names, [".zip"]);
        assert_eq!(zip.holds.as_deref(), Some("of either"));
    }

    /// What a launcher offers: every build's default first, the DSP's own code where a core runs it, and the stand-in
    /// only where the build was recorded on it. The six tested builds offer both, their own code first; a build
    /// recorded on the DSP's own code is offered it alone.
    #[test]
    fn a_launcher_is_offered_the_stand_in_only_where_the_build_was_recorded_on_it() {
        let t = table();
        for (p, b) in crate::CATALOGUE.builds() {
            let Some(row) = t.models.iter().flat_map(|m| m.builds.iter()).find(|x| x.build == b.id) else {
                continue;
            };
            let board = b.pins.map(|x| x.board).expect("a listed build has pins");
            let slots = crate::dsp::slots(board);
            let default = crate::dsp::default_of(&slots[0], Some(b), p.pairing_of(b));
            let recorded = crate::dsp::recorded_of(&slots[0], Some(b), p.pairing_of(b));
            assert_eq!(row.dsp.first().map(String::as_str), Some(default.name()), "{}", b.id);
            assert_eq!(
                row.dsp.iter().any(|d| d == "hle"),
                default == DspImpl::Hle || recorded == DspImpl::Hle,
                "{}: the stand-in offered only where the build was recorded on it",
                b.id
            );
            assert!(row.dsp.iter().any(|d| d == "lle"), "{}: the DSP's own code", b.id);
        }
        let view = crate::CATALOGUE.reference();
        for (_, b) in view.builds() {
            let row = t.models.iter().flat_map(|m| m.builds.iter()).find(|x| x.build == b.id);
            assert_eq!(
                row.map(|r| r.dsp.clone()),
                Some(vec!["lle".to_owned(), "hle".to_owned()]),
                "{}",
                b.id
            );
        }
        // an image no registered build names, judged by a pairing on its board: no recorded program, so its own code
        // alone, as `ngfxe run` refuses `--dsp hle` on it
        for (p, f) in view.pairings() {
            for board in f.boards {
                assert_eq!(
                    dsp_offer(&crate::CATALOGUE, None, Some(f), board),
                    ["lle"],
                    "{}",
                    p.designator
                );
            }
        }
    }

    /// `optional` is in the table's JSON only where set.
    #[test]
    fn the_optional_flag_is_written_only_where_set() {
        let row = |optional| PackageFile {
            role: FileRole::ProductFile,
            name: "x.pm".to_owned(),
            what: "w".to_owned(),
            format: "f".to_owned(),
            optional,
        };
        let json = |f: &PackageFile| serde_json::to_string(f).unwrap_or_default();
        assert_eq!(
            json(&row(false)),
            r#"{"role":"product_file","name":"x.pm","what":"w","format":"f"}"#
        );
        assert_eq!(
            json(&row(true)),
            r#"{"role":"product_file","name":"x.pm","what":"w","format":"f","optional":true}"#
        );
    }

    /// The mark by die id ([`Trial`]'s table): none for a verified build's reference variant (with or without a
    /// product file), *untested variant* for its other variants (by product code or pack letter), *not fully tested*
    /// for a build being brought up and *untested version* for a version no build registers, whatever its variant.
    /// The table's rows carry the build's own.
    #[test]
    fn a_die_s_mark_is_its_build_s_and_its_variant_s() {
        let t = table();
        let mut verified = 0;
        for (_, b) in crate::CATALOGUE.builds() {
            if let Some(mark) = build_trial(b) {
                assert_eq!(trial(b.id), Some(mark), "{}: not verified", b.id);
                assert_eq!(
                    trial(&format!("{}-pack-e", b.id)),
                    Some(mark),
                    "{}: whatever its variant",
                    b.id
                );
                continue;
            }
            verified += 1;
            for source in [PmSource::ProductFile, PmSource::Bare] {
                assert_eq!(trial(&crate::ids::die_id(b.id, source)), None, "{}", b.id);
                for slug in ["0510960", "pack-e"] {
                    let id = crate::ids::variant_die_id(b.id, Some(slug), source);
                    assert_eq!(trial(&id), Some(Trial::NotTrialled), "{id}");
                }
            }
        }
        assert!(verified >= 6, "the builds of record: {verified}");
        for id in [
            "rh20-v0515",
            "rh20-v0515-bare",
            "rh20-v0515-0510960",
            "rh20-v0515-pack-e-bare",
            "zz99-v0100",
        ] {
            assert_eq!(trial(id), Some(Trial::NotTested), "{id}");
        }
        for b in t.models.iter().flat_map(|m| m.builds.iter()) {
            let of_build = crate::CATALOGUE.build(&b.build).and_then(|(_, x)| build_trial(x));
            assert_eq!(b.trial, of_build, "{}", b.build);
        }
        let json = |t: Trial| serde_json::to_string(&t).unwrap_or_default();
        assert_eq!(json(Trial::NotTested), r#""not_tested""#);
        assert_eq!(json(Trial::NotFullyTested), r#""not_fully_tested""#);
    }

    /// A build being brought up is marked *not fully tested* though its die is pinned, a verified one not: the 6020's
    /// 03.52 and 05.22, by their die ids and by the rows the factory's table makes of them.
    #[test]
    fn a_build_being_brought_up_is_marked_though_its_die_is_pinned() {
        for (id, mark) in [("rm30-v0522", None), ("rm30-v0352", Some(Trial::NotFullyTested))] {
            let Some((p, b)) = crate::CATALOGUE.build(id) else {
                panic!("{id}: registered")
            };
            assert!(b.reference_die().is_some(), "{id}: its die pinned");
            for source in [PmSource::ProductFile, PmSource::Bare] {
                assert_eq!(trial(&crate::ids::die_id(id, source)), mark, "{id} ({source:?})");
            }
            let runs_on = runs_on(p, &revisions_of(&crate::CATALOGUE, p));
            let Some(row) = factory_build(&crate::CATALOGUE, p, b, &runs_on) else {
                panic!("{id}: the factory makes it")
            };
            assert_eq!(row.trial, mark, "{id}: its row");
            assert_eq!(
                row.die,
                b.reference_die().unwrap_or_default(),
                "{id}: its die still the one checked"
            );
        }
    }

    /// A version no build registers gets its model's row with that build alone: its id by the grammar, the package
    /// given and a product file optional where the rule lays a die without one (named by the pins, else described), its
    /// images by die id with no pinned digest, the DSP offer of an unnamed image, *untested version*; none for a
    /// registered version.
    #[test]
    fn an_unlisted_version_s_row_is_its_model_s_with_it_alone() {
        let t = table();
        let mut n = 0;
        let mut unpinned = 0;
        for p in crate::CATALOGUE.products() {
            let Some(listed) = t.models.iter().find(|m| m.product == p.designator) else {
                continue;
            };
            let v = SwVersion::MajorMinor { major: 99, minor: 98 };
            let Some((f, m)) = p
                .pairings
                .iter()
                .find_map(|f| Some((f, unlisted_model(&crate::CATALOGUE, p, f, v, None, "mine.exe")?)))
            else {
                continue;
            };
            assert!(unlisted_rule(&crate::CATALOGUE, p, f, v).is_some(), "{}", p.designator);
            n += 1;
            assert_eq!(
                (&m.product, &m.model, &m.revisions),
                (&listed.product, &listed.model, &listed.revisions)
            );
            let [b] = m.builds.as_slice() else {
                panic!("{}: one build", p.designator)
            };
            let id = crate::ids::build_id(p.designator, v);
            assert_eq!((b.build.as_str(), b.firmware.as_str()), (id.as_str(), "V 99.98"));
            assert_eq!((b.die.as_str(), b.trial), ("", Some(Trial::NotTested)));
            assert_eq!(
                b.files.first().map(|f| (f.role, f.name.as_str())),
                Some((FileRole::Installer, "mine.exe"))
            );
            let bare = p
                .pairings
                .iter()
                .filter_map(|f| f.package)
                .any(|r| r.lays_from(PmSource::Bare));
            assert_eq!(
                b.files.get(1).map(|f| (f.role, f.optional)),
                Some((FileRole::ProductFile, bare))
            );
            // the product file by the name the builds' pins give it; where they name none, described
            let named = pinned_product_file(p).map_or_else(
                || {
                    unpinned += 1;
                    format!("the {} product file (.pm)", p.designator)
                },
                str::to_owned,
            );
            assert_eq!(b.files.get(1).map(|f| f.name.as_str()), Some(named.as_str()));
            let ids: Vec<&str> = b.dies.iter().map(|d| d.id.as_str()).collect();
            let want_bare = crate::ids::die_id(&id, PmSource::Bare);
            assert_eq!(ids.contains(&want_bare.as_str()), bare, "{ids:?}");
            assert!(b.dies.iter().all(|d| d.sha256.is_empty()));
            assert!(!b.dsp.is_empty() && !b.boards.is_empty(), "{}", b.build);
            // a registered build's version has its own row
            if let Some(v) = p.builds.iter().find_map(|x| x.mcu_version()) {
                assert!(unlisted_model(&crate::CATALOGUE, p, f, v, None, "mine.exe").is_none());
                assert!(unlisted_rule(&crate::CATALOGUE, p, f, v).is_none());
            }
        }
        assert!(n >= 2, "the products a person's package of builds: {n}");
        assert!(unpinned >= 1, "a product whose builds pin no product file: {unpinned}");
    }
}
