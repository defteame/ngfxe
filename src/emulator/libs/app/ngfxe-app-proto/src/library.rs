// SPDX-License-Identifier: MPL-2.0

//! The library's model as plain data: the phones and flash images a host keeps ([`PhoneCard`], [`ImageCard`]), each
//! one's machine panel ([`Panel`]) and options. The host fills them (natively from the file system on an identification
//! thread, on the web in the core's worker) and sends them whole ([`Model`], the protocol's `library` event); the page
//! only draws them.

use serde::{Deserialize, Serialize};

use crate::face::Face;
use ngfxe_app_model::options::PhoneOptions;

/// The machine panel of a phone or an image.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Panel {
    /// Label and value, in this order: Firmware, Image, Board, Silicon, Companion, Fitted, State, File.
    pub rows: Vec<(String, String)>,
    /// Why it cannot run, when it cannot.
    pub why: Option<String>,
    /// Something to know (the image was rebuilt since the kept phone was made …).
    pub note: Option<String>,
    /// The phone as it will be drawn (for "as large as fits").
    pub face: Option<Face>,
    /// It has a folder (*Reset*, *Open folder*).
    pub has_folder: bool,
    /// It has kept state (Reset).
    pub kept: bool,
}

impl Panel {
    /// A row.
    pub fn row(&mut self, label: &str, value: impl Into<String>) {
        self.rows.push((label.to_owned(), value.into()));
    }
}

/// Where a phone that failed starts again from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RestartFrom {
    /// Its kept state: the die and the clock as the last write left them (its image, when it keeps none).
    Kept,
    /// Its folder's newest snapshot.
    NewestSnapshot,
    /// This snapshot file (the rewind ring's capture), restored on the die its session started from.
    Snapshot(String),
    /// The moment it was left in (the core's [`crate::protocol::Event::Ready`] names the phone); its kept state where
    /// anything was saved since, or the moment is not this core's.
    Resume,
}

/// The phone that ran when the program ended without being closed: it goes on from there ([`RestartFrom::Resume`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LeftPhone {
    /// Its key ([`PhoneCard::key`]).
    pub key: String,
    /// When its moment was kept, seconds since 1970.
    pub left_unix: i64,
}

/// How a phone was as it was started again with nobody touching it: after its own restart, or for an option or a memory
/// card changed. The next start keeps it so. A start without it is one from switched off: in the phone's first position,
/// its telephone switched on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneLeft {
    /// The position it was in, by its place in `Face::poses`; left out by a phone of one shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pose: Option<u32>,
    /// Whether its telephone was on, as the last status told it; left out where that told nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub telephone: Option<bool>,
}

/// Where a flash image came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ImageSource {
    /// Downloaded from a registry (installed in a die cache; its `origin` file says so).
    ReadyMade,
    /// Built on this computer from the person's own firmware package (its `origin` file says so).
    Built,
    /// A die cache's die the app did not fetch or build: the factory's own (`ngfxe factory build`), or a cache the
    /// person gave the app.
    #[default]
    Cache,
    /// An image file the person imported (a die, an MCU image).
    File,
}

impl ImageSource {
    /// The source a die cache's `origin` file names (its first word), else the cache's own.
    #[must_use]
    pub fn of_origin(text: &str) -> ImageSource {
        match text.split_whitespace().next() {
            Some("ready-made") => ImageSource::ReadyMade,
            Some("built") => ImageSource::Built,
            _ => ImageSource::Cache,
        }
    }
}

/// A phone's memory card slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CardSlot {
    /// The card in it: its size, bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub card: Option<u64>,
    /// The card taken out last, which can be put back: its size, bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub out: Option<u64>,
    /// The letter the phone's programs know its drive by ([`crate::face::Face::card_drive`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub drive: Option<char>,
}

/// A phone as *Phone instances* lists it: every phone folder, named.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneCard {
    /// Its key (`phone:<folder>`): what `open`, `remove`, `export` … take; its panel and options are listed by it.
    pub key: String,
    /// Its name ([`ngfxe_app_model::folder::PhoneRecord`]'s, else one made from its firmware).
    pub name: String,
    /// The model: its marketing name and type designator (`Nokia 6220 (RH-20)`), from the catalogue.
    pub model: String,
    /// The type designator (`RH-20`).
    pub product: String,
    /// The hardware revision it runs as, for people (`HWID 0901`); empty when the model has one only.
    pub revision: String,
    /// The board id of that revision (the catalogue's); where nothing here identifies its image, the board its record
    /// says it was made as (a family's whose machine this host does not run: the page tells the family by it).
    pub board: String,
    /// The firmware, for people (`V 04.08`).
    pub firmware: String,
    /// The flash image it was made from, when it is on this computer: its key ([`ImageCard::key`]).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub image: Option<String>,
    /// When it was made, seconds since 1970 (0: unknown).
    pub made: i64,
    /// When it was last started, seconds since 1970 (0: never).
    pub started: i64,
    /// Its snapshots.
    pub snapshots: u32,
    /// It runs the phone's own DSP code (LLE mode), else the stand-in.
    pub lle: bool,
    /// It has a memory of its own (it ran and kept it); else it starts from its flash image.
    pub memory: bool,
    /// Why it cannot start, when it cannot (its flash image gone and no memory of its own; an image that no longer
    /// identifies).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub why: Option<String>,
    /// The DSP choices a launcher offers (`hle`, `lle`), its default first, when its flash image is known
    /// ([`ImageCard::dsp`]).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub dsp: Option<Vec<String>>,
    /// Its own files can be read from its flash (*Phone content…*, *Export all content…*).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub files: bool,
    /// Its memory card slot, where the model has one (*Memory card…*).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub card_slot: Option<CardSlot>,
}

/// A flash image as the model pages, *Files no phone can run* and *New phone* show it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageCard {
    /// Its key: the path the host lists it by (what `make_phone` and `remove` take).
    pub key: String,
    /// The model (`Nokia 6220 (RH-20)`).
    pub model: String,
    /// The type designator (`RH-20`).
    pub product: String,
    /// The board it resolves to (the catalogue's id): the revision it was made on.
    pub board: String,
    /// That revision, for people (`HWID 0901`).
    pub revision: String,
    /// The firmware, for people (`V 04.08`).
    pub firmware: String,
    /// Where it came from.
    pub source: ImageSource,
    /// Its size, bytes.
    pub size: u64,
    /// Its SHA-256, hex.
    pub sha256: String,
    /// The factory's build, when a factory made it.
    pub build: String,
    /// The phones made from it, by key.
    pub used_by: Vec<String>,
    /// A whole die (else an MCU image only: no language pack, no content).
    pub whole: bool,
    /// Why no phone can run it, when none can.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub why: Option<String>,
    /// The kind of that refusal, for a page that words it by kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub refusal: Option<ImageRefusal>,
    /// The DSP choices a launcher offers (`hle`, `lle`), its default first, when the core identified it; the stand-in
    /// only for a program it admits.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub dsp: Option<Vec<String>>,
    /// The variant it is of, where the factory made it of another than the product's reference variant (from its
    /// stamp); omitted for every other image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub variant: Option<ImageVariant>,
    /// The medium kept beside it, by its size in bytes, where one came with it: the 6230's NAND (its Gallery), picked
    /// or dropped with its NOR, or beside a die's; omitted where none lies beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub media: Option<u64>,
}

/// The kind of an image's refusal ([`ImageCard::refusal`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ImageRefusal {
    /// The file is empty or could not be read.
    Unreadable,
    /// No flash image has its size.
    NotAnImage,
    /// It has no identity block: not a DCT-4 MCU image, or an encrypted one.
    NoIdentity,
}

/// The variant an image is of ([`ImageCard::variant`]): its name and how far it is known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageVariant {
    /// Its name: its group (`Euro E`), else its languages.
    pub name: String,
    /// How far it is known; the page words it.
    pub trial: Trial,
}

/// How far an image of a variant is known: the facts a page words wherever the image shows (its card, a build's end,
/// the images' list, the phone's page), by the catalogue's rule on its die id (`ngfxe_catalogue::support::trial`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Trial {
    /// An untested variant: the same phone software as a tested build's, with another language pack and content; built
    /// through the factory's checks, not run by the emulator's tests.
    NotTrialled,
    /// An untested version: phone software the emulator's tests never ran (a version no build registers, whatever its
    /// variant); built through the factory's checks by its product's package rule.
    NotTested,
    /// Not fully tested: a build being brought up, whatever its variant, whose tests cover part of it; built through
    /// the factory's checks.
    NotFullyTested,
}

/// A phone's snapshot ([`crate::protocol::Event::Snapshots`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SnapshotInfo {
    /// Its file: its path as `open`'s `from` and `load_snapshot` take it.
    pub file: String,
    /// The name the person gave it; empty when none (shown by its time).
    pub name: String,
    /// When it was taken, seconds since 1970 (from its file's name; 0: unknown).
    pub taken: i64,
    /// Its size, bytes.
    pub size: u64,
    /// Taken in LLE mode (the phone's own DSP code): it restores in that mode only.
    pub lle: bool,
    /// The rewind ring's capture a failure left (not the person's).
    pub rewind: bool,
}

/// The library's model, whole: the phones and images, each one's panel and options, and the options a new phone starts
/// with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Model {
    /// Each phone's and each image's panel, by key.
    pub panels: Vec<(String, Panel)>,
    /// Each one's options (its folder's, else the last used), by key.
    pub options: Vec<(String, PhoneOptions)>,
    /// The options a new phone starts with.
    pub defaults: PhoneOptions,
    /// A line under the lists: where the images come from.
    pub sources: String,
    /// Identification is still going on.
    pub busy: bool,
    /// The machine behaviour this host runs (`ngfxe_emu_session::MACHINE_BEHAVIOUR`; 0 where the host does not say).
    pub machine_behaviour: u32,
    /// The kept phones last run under a machine behaviour other than this host's, by key, with that behaviour, read
    /// from the newest replay log's header in each folder (the web app warns at start and offers to keep the phone or
    /// start it afresh). A phone whose log does not say is not listed.
    pub kept_behaviours: Vec<(String, u32)>,
    /// The phones, each a phone folder, by name; each one's panel and options are listed by key in [`Model::panels`]
    /// and [`Model::options`].
    #[serde(default)]
    pub phones: Vec<PhoneCard>,
    /// The flash images on this computer, by model and firmware; each one's panel by its key.
    #[serde(default)]
    pub images: Vec<ImageCard>,
    /// What the phones and images use of the storage, bytes (0: the host does not say).
    #[serde(default)]
    pub used: u64,
}
