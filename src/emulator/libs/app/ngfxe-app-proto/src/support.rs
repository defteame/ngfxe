// SPDX-License-Identifier: MPL-2.0

//! The firmware this ngfxe runs and builds, per model and hardware revision, as the protocol carries it to a page
//! ([`crate::protocol::Event::Firmware`]): the catalogue's models and the emulator's, each one's hardware revisions,
//! and the firmware versions whose images it builds from the person's own package, with the package's files named. Its
//! one source is the factory's table (`ngfxe_emu_factory::support`), which the desktop's core sends and
//! `cargo xtask gen ts` writes for the browser (`generated/firmware.json`). Also a build in progress
//! ([`BuildProgress`]) and the files offered for one ([`FirmwareFile`]), including a package's loose files, each member
//! matched to the builds it serves ([`FlashMember`]).

use serde::{Deserialize, Serialize};

/// A file of a firmware package a build needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    /// The data package installer: the firmware (MCU), its language packs and content.
    Installer,
    /// A second data package installer, with a version's variants alone: the first holds its firmware without the
    /// reference variant.
    VariantInstaller,
    /// Another phone's data package, for the flash loader in it alone: the version's own package holds none.
    LoaderPackage,
    /// The Phoenix product file (`.pm`): the product's permanent memory the factory writes.
    ProductFile,
    /// One of a package's files given loose (a main image's flash file, a language pack, a content package or image,
    /// the package's manifests), or a folder or archive of them: a build takes it with the rest of its set
    /// ([`FirmwareFile::members`]). Only offered files have it; never a row of the table.
    FlashFile,
}

/// What a file offered for a build is, by its content ([`FirmwareFile::kind`]), beside its role, so a file in a form
/// the factory does not take can say what it is and what to give instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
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
    /// An update package: an installer or an archive of language or content packs only, no phone software.
    UpdatePackage,
    /// A whole memory image read from a phone: a flash image, not a package.
    FlashImage,
    /// None of these.
    Unknown,
}

/// What a member of a package's files given loose is, by its content ([`FlashMember`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MemberKind {
    /// A main image's flash file: the phone's software, its build found by the image's own digest; of a phone with an
    /// application engine ([`BuildSupport::engine`]), the modem's.
    MainImage,
    /// The core of an application engine's files: the phone's software itself.
    EngineCore,
    /// A language pack; of a phone with an application engine, a variant's file.
    LanguagePack,
    /// A content package (the content the phone's first start installs); of a phone with an application engine, a
    /// variant's user disk.
    ContentPack,
    /// A content image (content laid in place).
    ContentImage,
    /// A NAI file (a Series 30 package's, the 1600's: the main menu's look and items), laid beside the language pack of
    /// its letters.
    Nai,
    /// The package's product-type file.
    ProductType,
    /// A product-code file: a row of the package's table of variants.
    ProductCode,
    /// Another file of a package taken by its files' names ([`BuildSupport::package_files`]): it says nothing of itself.
    PackageFile,
}

/// A member of a package's loose files ([`FirmwareFile::members`]): what it is and the builds it serves. A build of the
/// reference variant takes the build's main image, language pack and content of that variant (`reference`); the page
/// tells from the members offered what a build has and still needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FlashMember {
    /// What it is.
    pub kind: MemberKind,
    /// Its name.
    pub name: String,
    /// The builds it serves: a main image's by its own digest, a language pack's and a product-type file's by the
    /// product and version they state, a content's by the version its name carries.
    pub builds: Vec<String>,
    /// A language pack's letter (`E`), an engine's variant's number (`16`); of a content or a NAI file, the letters of the language pack it goes with (`e`,
    /// `ED`). Omitted for a content whose name has no id, and for an operator's (`reference` is `false`): only its
    /// package's product codes say its language pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pack: Option<String>,
    /// The pack is its build's reference variant's (the one the emulator's tests run); absent where unknown (a content
    /// whose name gives no id) or not a pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reference: Option<bool>,
}

/// A file a build needs, as the package names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PackageFile {
    /// What it is for.
    pub role: FileRole,
    /// Its name as the package has it (`rh20_408.exe`, `6220.pm`).
    pub name: String,
    /// What it is.
    pub what: String,
    /// Its format.
    pub format: String,
    /// A build is made without it too (omitted otherwise: the build waits for it): a product file of a model the
    /// factory builds from the installer alone; the factory then makes the phone's permanent memory, and the phone sets
    /// itself up at its first start like a new one.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub optional: bool,
}

/// A firmware version a build makes an image of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct BuildSupport {
    /// The factory's build (`rh20-0408`): what [`crate::protocol::Command::BuildImage`] names.
    pub build: String,
    /// The firmware, for people (`V 04.08`).
    pub firmware: String,
    /// The hardware revisions (boards) it runs on.
    pub boards: Vec<String>,
    /// The files it is built from.
    pub files: Vec<PackageFile>,
    /// Its package has no content pack (omitted otherwise): an early phone's, whose loose files are the phone's
    /// software and a language pack.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub no_content: bool,
    /// The name of the NAI file its package lays beside each language pack (omitted where it lays none), `?` in the
    /// place of the pack's letters (`rh640_nai7.02?`): a variant given as loose files needs its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nai: Option<String>,
    /// The files its package is made of, by name, where it is taken by them (omitted otherwise): given unpacked, it is
    /// whole when each is among the files offered ([`FirmwareFile::members`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub package_files: Vec<String>,
    /// The files of its package by what each is, of a phone with an application engine (the 7710, the 9500; omitted
    /// otherwise): given unpacked, it is whole when one of each is among the files offered, of whichever variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub engine: Option<EngineFiles>,
    /// The SHA-256 of the image the emulator's golden tests run (a build is held to it), hex.
    pub die: String,
    /// The images it makes, by what their permanent memory starts from: the reference image first (from a product
    /// file), then the one without a product file where the model is built from the installer alone.
    pub dies: Vec<DieSupport>,
    /// The DSP choices a launcher offers (`hle`, the stand-in; `lle`, the phone's own DSP code), its default first; the
    /// stand-in only for a program it has admitted.
    pub dsp: Vec<String>,
    /// How far the emulator's tests know it: omitted for a verified build; `not_fully_tested` for one being brought up;
    /// `not_tested` for a version no build registers ([`FirmwareFile::unlisted`]). A page shows it on the build's card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub trial: Option<crate::library::Trial>,
}

/// The files a phone with an application engine is laid from ([`BuildSupport::engine`]), each as a card asks for it
/// while it is not there: a registered build's by its name, another version's by what it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EngineFiles {
    /// The modem's image ([`MemberKind::MainImage`]).
    pub modem: String,
    /// The engine's core, the phone's software itself ([`MemberKind::EngineCore`]).
    pub core: String,
    /// The tested variant's file ([`MemberKind::LanguagePack`]); any other variant's does as well.
    pub variant: String,
    /// The user disk that goes with the variant, by its number ([`MemberKind::ContentPack`]); omitted for a phone whose
    /// variants hold it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub user_disk: Option<String>,
    /// The flash loader, by its name, where the phone's own packages hold it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub loader: Option<String>,
}

/// An image a build makes ([`BuildSupport::dies`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DieSupport {
    /// Its die id (`rh20-0408`, `rh20-0408-bare`): the build an image's factory stamp names
    /// ([`crate::library::ImageCard::build`]).
    pub id: String,
    /// The SHA-256 of the image the emulator's tests run, hex: a build of it is held to it.
    pub sha256: String,
    /// Its permanent memory is laid from a product file; else its starting content is the factory's own and the phone
    /// sets itself up at its first start, like a new one.
    pub product_file: bool,
    /// The DSP implementations it runs fully with (`hle`, `lle`: it reaches the network and meets the tests' goldens),
    /// as measured; null where nothing is stated. Under one not listed it starts and runs but does not reach the
    /// network; a page says so where the DSP is chosen.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub runs_fully_with: Option<Vec<String>>,
}

/// A form a firmware package comes in, and whether a build takes it ([`Support::forms`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FormSupport {
    /// Its id (`installer`, `zip`, `7z`, `rar`, `folder-or-flash-files`, `update-package`, `flash-image`); a page words
    /// each itself.
    pub id: String,
    /// A build takes a package in this form: the factory finds the phone's software in it by its content.
    pub taken: bool,
    /// What it is, in plain words (the factory's; may be empty, leaving them to a page).
    #[serde(default)]
    pub words: String,
    /// The file endings it goes by (none: it has no single ending).
    #[serde(default)]
    pub names: Vec<String>,
    /// What a build takes from it, where its words say only what it is.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub holds: Option<String>,
    /// Where it is not taken, what to do instead (a page names its other tab after it, where the form has one).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub instead: Option<String>,
    /// Names files of this form go by in packages people have, so a page can show what one looks like (examples only: a
    /// file is known by its content; may be empty).
    #[serde(default)]
    pub examples: Vec<String>,
}

/// A hardware revision of a model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RevisionSupport {
    /// The board's id (`rh20-0901`).
    pub board: String,
    /// For people (`HWID 0901`); empty where no document gives it.
    pub name: String,
    /// The catalogue's title.
    pub title: String,
    /// The emulator runs it.
    pub runs: bool,
    /// Why not, when it does not.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub why: Option<String>,
}

/// A model and what the emulator does with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ModelSupport {
    /// The type designator (`RH-20`).
    pub product: String,
    /// The marketing name (`Nokia 6220`).
    pub model: String,
    /// The other names its type was sold under (omitted when it has none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub also: Vec<String>,
    /// The built-in look it shows first, `<package>/<look>` (`rh-20/grey`; a package's id alone: its first look); empty
    /// where it has none.
    pub skin: String,
    /// Its hardware revisions, the catalogue's order.
    pub revisions: Vec<RevisionSupport>,
    /// The firmware versions a build makes an image of.
    pub builds: Vec<BuildSupport>,
}

/// The table ([`crate::protocol::Event::Firmware`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Support {
    /// The models, by name.
    pub models: Vec<ModelSupport>,
    /// The forms a firmware package comes in, and whether a build takes each (the factory's list).
    pub forms: Vec<FormSupport>,
}

/// A file offered for a build, identified ([`crate::protocol::Event::FirmwareFiles`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FirmwareFile {
    /// Where the host has it: a path (the desktop's), or the name it was taken in by (the browser's).
    pub path: String,
    /// Its name.
    pub name: String,
    /// Its size, bytes.
    pub size: u64,
    /// What it is.
    pub what: String,
    /// What it is for in a build, when it is one of a build's files.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub role: Option<FileRole>,
    /// The builds it is a file of.
    pub builds: Vec<String>,
    /// What of a package's loose files it is or holds ([`FileRole::FlashFile`]): each member, matched to the builds it
    /// serves (omitted when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<FlashMember>>", optional))]
    pub members: Vec<FlashMember>,
    /// The builds among [`FirmwareFile::builds`] whose firmware it holds without their reference variant: a second
    /// installer holds that ([`FileRole::VariantInstaller`]; omitted when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub without_variant: Vec<String>,
    /// The builds among [`FirmwareFile::builds`] of which it holds variants alone, without the phone's software: the
    /// package with that comes first and this one is its second installer ([`FileRole::VariantInstaller`]), whatever it
    /// is for its other builds (omitted when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub without_software: Vec<String>,
    /// The builds whose flash loader it holds, where their own package holds none: every build of another phone's
    /// package ([`FileRole::LoaderPackage`]), and those of an archive that holds the phone's package and that one
    /// (omitted when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub loader_of: Vec<String>,
    /// The registered builds of the phone whose modem's image is among its members, of a phone with an application
    /// engine (omitted when empty): a version no build registers of that phone is built with it too, since the image
    /// doesn't say with which version it goes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub modem_of: Vec<String>,
    /// What it is, by its content: beside its role, what a file of a form not taken is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub kind: Option<FileKind>,
    /// The versions among [`FirmwareFile::builds`] no build registers: each one's model with that build alone, as the
    /// factory's table would list it ([`BuildSupport::trial`] `not_tested`), so a page makes its card as for a
    /// registered build (omitted when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ModelSupport>>", optional))]
    pub unlisted: Vec<ModelSupport>,
}

/// A variant a build of the given files offers ([`crate::protocol::Event::FirmwareVariants`]): one entry of the list a
/// person chooses from (the package's product codes that lay the same files, or a set's language pack by its letter),
/// named as the factory names its image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VariantOffer {
    /// Its slug in the image's id (`0510960`, `pack-e`): what [`crate::protocol::Command::BuildImage`]'s `variant`
    /// names; `None` for an entry with neither a product code nor a letter.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub slug: Option<String>,
    /// Its lowest product code.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub code: Option<String>,
    /// Every product code of it, ascending.
    pub codes: Vec<String>,
    /// Its group, as the package names it: its lowest code's (`Euro E`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub group: Option<String>,
    /// Every code's group, by code (a replacement unit's, an operator's, a country's edition's).
    pub groups: Vec<OfferRow>,
    /// Its language pack's letter (`E`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub letter: Option<String>,
    /// Its languages, in the pack's order (the phone's language list's).
    pub languages: Vec<OfferLanguage>,
    /// The product's reference variant: the one the emulator's tests run.
    pub reference: bool,
    /// The id of the image it makes (`rh20-0634-0510960`; the reference variant's, the build's).
    pub die: String,
    /// The files given hold every file it flashes.
    pub complete: bool,
    /// The file they lack for it, where its name is known (omitted otherwise): the NAI file its language pack goes with
    /// (`rh640_nai7.02ed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lacks: Option<String>,
    /// Which of the list's three groups it is in, by the factory's rule: operator where its content pack is not the one
    /// its language pack's letter names (the content's id, `….ucp_<id>`, is not the letter: `VOD_C`, `CSL`); else
    /// country where every row's group names a country edition (`Country Variant …`); else standard. Omitted when
    /// standard.
    #[serde(default, skip_serializing_if = "OfferKind::is_standard")]
    #[cfg_attr(feature = "ts", ts(as = "Option<OfferKind>", optional))]
    pub kind: OfferKind,
}

/// The group of the list a [`VariantOffer`] is of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum OfferKind {
    /// A retail edition, one per language pack (`Euro E`), with the replacement units' and country editions' rows that
    /// lay its files folded in.
    #[default]
    Standard,
    /// A retail edition every row of which names a country.
    Country,
    /// An operator's or retailer's edition: its own content (the operator's pictures, tones and applications, not its
    /// settings).
    Operator,
}

impl OfferKind {
    /// Whether it is [`OfferKind::Standard`] (omitted from the JSON).
    #[must_use]
    pub fn is_standard(&self) -> bool {
        *self == OfferKind::Standard
    }
}

/// A product code of a [`VariantOffer`] and the group its file names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OfferRow {
    /// The product code (`0510960`).
    pub code: String,
    /// Its group (`Euro E`, `Country Variant Finland`, an operator's name).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub group: Option<String>,
}

/// A language of a [`VariantOffer`]: the pack's name for it and the tools' table's (`ngfxe-fw-kb`'s), absent for a name
/// the table lacks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OfferLanguage {
    /// As the pack names it (`UK00`, `UKRA`).
    pub name: String,
    /// Its tag (BCP 47, `uk`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub tag: Option<String>,
    /// Its name in English (`Ukrainian`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub english: Option<String>,
    /// Its own name (`Українська`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub own: Option<String>,
}

/// A build as it goes ([`crate::protocol::Event::Build`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BuildProgress {
    /// In progress: the stage it is at and how many of the stages are done.
    Running {
        /// The stage.
        stage: String,
        /// Stages done.
        done: u32,
        /// Stages in all.
        of: u32,
    },
    /// Made and kept: the flash image's key, and whether it is byte for byte the image the golden tests run.
    Done {
        /// The image's key.
        key: String,
        /// It is the reference image.
        reference: bool,
        /// Nothing was made (omitted otherwise): the image kept here is already the one these files make.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        kept: bool,
        /// The phone asks its person the questions of its first start (omitted otherwise), which the tested image's
        /// answered while it was built: this image's phone asked others.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        asks: bool,
    },
    /// Failed, and why (naming a missing file).
    Failed {
        /// Why.
        why: String,
    },
    /// Cancelled.
    Cancelled,
}
