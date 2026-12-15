// SPDX-License-Identifier: MPL-2.0

//! A person's skin library on the wire ([`super::Event::SkinLibrary`]): the built-in and imported packages, the drafts
//! and the bytes they take, as the *Skins* page lists them; a draft's operations and a draft read back
//! ([`super::Event::SkinDraftRead`]); a manifest checked as an editor keeps it ([`super::Event::SkinChecked`]); a
//! view's outlines imported from an SVG drawing ([`super::Event::SkinSvgImported`]) and exported to one
//! ([`super::Event::SkinSvgExported`]).

use serde::{Deserialize, Serialize};

use crate::face::{Skin, SkinKind, SkinRect};

/// The skin library: every package a page may list, the drafts, the bytes the person's packages and drafts take, and
/// the notices (a package of the person's that a built-in one hides).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinLibrary {
    /// The packages: the built-in ones in their ids' order, then the person's own in theirs.
    pub packages: Vec<SkinPackage>,
    /// The drafts, in their ids' order.
    pub drafts: Vec<SkinDraft>,
    /// The bytes the person's packages and drafts take in the host's storage.
    pub used: u64,
    /// What a person should know of the library, a line each (a package of theirs a built-in one hides).
    pub notices: Vec<String>,
    /// The running phone's looks fitted again to the library (its face's `skins`, as its picker lists them), when a
    /// phone runs.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub running: Option<Vec<Skin>>,
}

/// A skin package as the library lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinPackage {
    /// Its id (its folder's name).
    pub id: String,
    /// Its title.
    pub title: String,
    /// Built in (read-only; its pictures beside the page), or the person's own (imported; its pictures by
    /// [`super::Command::SkinFile`]).
    pub built_in: bool,
    /// Its looks in order, including any this version cannot draw (a 3D model), named by kind.
    pub skins: Vec<SkinEntry>,
    /// The phones it fits, by type designator (`RH-20`), in order; `["*"]`: every phone (all its looks are generic).
    pub fits: Vec<String>,
    /// Its one free-text note: what it is, and anything people should know about it and its pictures.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub description: Option<String>,
    /// What its check found wrong (none: the checks pass), a line each.
    pub findings: Vec<String>,
    /// The files a frontend loads of it, by name, its manifest apart (`ngfxe_skin::v5::Package::shipped`). A built-in
    /// package's are beside the page; a browser's page sends them with [`super::Command::SkinDuplicate`] and
    /// [`super::Command::SkinSaveCopy`].
    pub files: Vec<String>,
    /// The picture a card shows: its first picture look's front view (`front.webp`), when it has one.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub front: Option<String>,
    /// Its pictures' credits (its picture looks' views', then its models'), each once, in the package's order: whose
    /// each is and on what terms, as *Credits and notices* lists them; none where it records none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pictures: Option<Vec<PictureCredit>>,
}

/// A picture's credit as a package's manifest gives it (`ngfxe_skin::v5::Rights`): whose it is, its licence or its
/// publisher's terms, and where it was published.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PictureCredit {
    /// Whose it is, as a credit line names it, with its year where known (`Nokia press image, 2003`).
    pub credit: String,
    /// Its licence, an SPDX identifier (`CC-BY-4.0`), where it has one.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub licence: Option<String>,
    /// Its publisher's terms, word for word, where given: with no licence, the picture is a press picture.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub terms: Option<String>,
    /// Where it was published, best first.
    pub sources: Vec<PictureSource>,
}

/// Where a picture was published: its address, and a saved copy of it (a web archive's) where the manifest names one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PictureSource {
    /// The address it was published at.
    pub url: String,
    /// A saved copy of it.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub archive: Option<String>,
}

/// A look of a package as the library lists it: its id, title, kind, the dot a chip shows, its front picture and where
/// the phone stands in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinEntry {
    /// Its id within the package.
    pub id: String,
    /// Its title.
    pub title: String,
    /// What it is.
    pub kind: SkinKind,
    /// The dot a chip shows beside its title: red, green, blue.
    pub swatch: Option<[u8; 3]>,
    /// The picture a card shows of it: a picture look's first front view (on a phone of several poses, its first
    /// pose's), when it has one.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub front: Option<String>,
    /// Where the phone stands in that picture, in its pixels (the view's `frame`: a card's tile fits to it, cropping a
    /// picture wider than the phone), with the picture.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub frame: Option<SkinRect>,
    /// The phone's monochrome display in that picture, which a card draws unlit beneath it. Omitted for a phone with a
    /// colour display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub glass: Option<SkinGlass>,
}

/// A monochrome display with its light off, as a card draws it beneath a picture cut through at its window.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinGlass {
    /// Where its cells are, in the picture's pixels (the view's screen).
    pub screen: SkinRect,
    /// Its glass's colour: red, green, blue.
    pub ground: [u8; 3],
}

/// A skin draft as the library lists it: kept by the editor beside the packages (`skin-drafts/<id>/`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinDraft {
    /// Its id (its folder's name).
    pub id: String,
    /// The package it edits.
    pub package: String,
    /// The document's title.
    pub title: String,
    /// The phones the document fits, by type designator; `["*"]`: every phone.
    pub fits: Vec<String>,
    /// When it was last changed, milliseconds since 1970.
    pub changed: u64,
}

/// What [`super::Command::SkinDraft`] does to a draft.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinDraftOp {
    /// Discard it: its folder is deleted.
    Discard,
    /// Keep it: the document, the editor's block and any new pictures the command carries, written whole in place of
    /// the previous draft ([`super::Event::SkinDraftKept`]).
    Keep,
    /// Read it back ([`super::Event::SkinDraftRead`]).
    Read,
}

/// A file a save, a draft or a new skin brings beside its manifest ([`super::Command::SkinSave`],
/// [`super::Command::SkinSaveCopy`], [`super::Command::SkinDraft`], [`super::Command::SkinNew`]): a new picture, or one
/// replacing the package's file of that name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinFileBytes {
    /// Its name in the package (`front-2.webp`).
    pub name: String,
    /// Its bytes in base64 (RFC 4648, padded): both hosts take them in the message itself.
    pub bytes: String,
}

/// A file under a new name that a save or a draft makes, byte for byte, from a file the package has or the same save
/// brings (a look made like another, a view duplicated), so one picture is never named by two views and its bytes never
/// travel again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinFileCopy {
    /// The new file's name in the package.
    pub name: String,
    /// The file it holds the bytes of, by its name.
    pub from: String,
}

/// A skin draft read back for the editor ([`super::Command::SkinDraft`]'s `read`): what it edits, when it was kept, the
/// document and the editor's block as kept, and its new pictures (each by [`super::Command::SkinFile`] with `draft`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinDraftDoc {
    /// Its id (its folder's name): the package's, or a copy's not saved yet.
    pub id: String,
    /// The package it edits (a copy's: the package it is copied from).
    pub package: String,
    /// When it was kept, milliseconds since 1970.
    pub changed: u64,
    /// The document as the editor kept it: its manifest's JSON text, unchecked (a draft is unfinished work).
    pub manifest: String,
    /// The editor's own block as it gave it (JSON text), where it gave one.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub editor: Option<String>,
    /// Its new pictures, by name (each by [`super::Command::SkinFile`] with `draft`).
    pub files: Vec<String>,
    /// Its copies, each a new name for a file the package or the draft has, as it kept them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileCopy>>", optional))]
    pub copies: Vec<SkinFileCopy>,
}

/// A manifest checked as an editor keeps it ([`super::Command::SkinCheck`]): what is wrong or worth saying, each line
/// where it points; the board the rows are of; and each picture view's rows against that board's face (its checklist).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinChecked {
    /// What the check and the fit to each named board found: its errors (each refuses the package), then its notes.
    pub findings: Vec<SkinFinding>,
    /// The board the rows are of (its id); none: the package names no registered board, and the views have no rows.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub board: Option<String>,
    /// Each picture view's rows against the board's face, in the manifest's order.
    pub views: Vec<SkinViewRows>,
}

/// A line of a package's check ([`SkinChecked`]): its words and where it points, as far as known (no place: the package
/// as a whole).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinFinding {
    /// The check's words.
    pub words: String,
    /// An error (the package is refused for it), else a note.
    pub error: bool,
    /// The look, by its index in the package's `looks`.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub skin: Option<u32>,
    /// The view, by its index in its look.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub view: Option<u32>,
    /// A shape of the view.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub shape: Option<SkinShapeAt>,
    /// The field at fault, by its key in the manifest where the line points (`licence`, `picture`, `scale`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub field: Option<String>,
    /// What a note of the fit is about, by the ids it names, for an editor that says it in its own words; omitted for
    /// every other line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub about: Option<SkinAbout>,
}

/// What a note of the fit is about ([`SkinFinding::about`]; the look is the finding's `skin`): what it says, and the
/// ids it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinAbout {
    /// What the note says.
    pub kind: SkinAboutKind,
    /// The ids it names: the keys no view places, in the face's order; the display's, the light's or the pose's id;
    /// none for a 3D model.
    pub names: Vec<String>,
}

/// What a note of the fit says of its look ([`SkinAbout`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinAboutKind {
    /// No view places these keys of the phone (the phone's menu offers them).
    Keys,
    /// No view shows this display.
    Display,
    /// No view shows this light.
    Light,
    /// No front view shows the phone in this pose.
    Pose,
    /// The look is a 3D model, which is not drawn.
    Model,
}

/// A shape of a view: what it is and its index in the view's list of that kind (the frame's: 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinShapeAt {
    /// What it is.
    pub kind: SkinShapeKind,
    /// Its index in the view's list of that kind.
    pub index: u32,
}

/// What a shape of a view is, each kind in its own list: a key (`keys`), a cap of several keys (`caps`), a light
/// (`lights`), a move (`moves`), a screen (`screens`), a hole the cutout cuts (the picture's `cutout.holes`), the
/// frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinShapeKind {
    /// A key.
    Key,
    /// A cap of several keys.
    Cap,
    /// A light.
    Light,
    /// A move to another pose.
    Move,
    /// A screen.
    Screen,
    /// A hole the cutout cuts.
    Hole,
    /// The view's frame.
    Frame,
}

/// A picture view's rows against a board's face ([`SkinChecked::views`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinViewRows {
    /// The look, by its index in the package's `looks`.
    pub skin: u32,
    /// The view, by its index in its look.
    pub view: u32,
    /// The face's displays, keys, lights and poses, each with its state on this view, in the face's order; then what
    /// the view places that the face lacks.
    pub rows: Vec<SkinFaceRow>,
}

/// A row of a view's checklist: a display, a key, a light or a pose of the face, and its state on the view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinFaceRow {
    /// What it is.
    pub kind: SkinRowKind,
    /// Its name: the face's (`main`, `5`, `keypad`, `open`), or the view's where the face lacks it.
    pub name: String,
    /// A key's function, where the face gives one (`power`, `hook`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub function: Option<String>,
    /// Its state on the view.
    pub state: SkinRowState,
    /// The shapes that place it, by index in the view's list of their kind (a display's screens, a key's entries, a
    /// light's; a pose has none).
    pub shapes: Vec<u32>,
}

/// What a row of a view's checklist is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinRowKind {
    /// A display, placed by a screen.
    Display,
    /// A key, placed by its entry in the view's keys.
    Key,
    /// A light, placed by its entry in the view's lights.
    Light,
    /// A pose, which the view shows.
    Pose,
}

/// A row's state on a view: placed once, not placed (no fault for a key the picture does not show), placed twice, or a
/// name the face lacks.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinRowState {
    /// Placed once.
    Placed,
    /// Not placed.
    Unplaced,
    /// Placed more than once.
    Twice,
    /// Placed, and not on the phone.
    NotOnPhone,
}

/// What became of a name of an SVG drawing imported into a view ([`SkinSvgRow`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinSvgOutcome {
    /// The item's outline (a screen's box) was replaced by the shape's.
    #[default]
    Replaced,
    /// The item was added to the view from the shape.
    Added,
    /// The item stays as it was: the drawing does not name it.
    LeftAlone,
    /// The shape was not imported: its reason says why.
    Refused,
}

/// A line of an SVG drawing's import ([`SkinSvgImported`]): a named shape of the drawing, or an item of the view the
/// drawing does not name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinSvgRow {
    /// The shape's name (`key-5`, `cap-up_down`, `screen-main`); for an item the drawing does not name, the name its
    /// shape would have.
    pub name: String,
    /// The item it names (`key 5`, `the cap of up and down`); empty for a name that names nothing.
    pub item: String,
    /// What became of it.
    pub outcome: SkinSvgOutcome,
    /// Why it was refused or left alone; for one replaced or added, where it was read from
    /// (`from the path on line 12`).
    pub reason: String,
    /// The line of the drawing its shape starts on; none for an item the drawing does not name.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub line: Option<u32>,
    /// Its new outline, for a key, cap, cap hole, light, move or cutout hole replaced or added: the `ngfxe.skin/5`
    /// outline as canonical JSON on one line (`[[100, 420, 6], [160, 420, 6], …]`).
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub outline: Option<String>,
    /// Its new box, for a screen replaced or added: `[x, y, width, height]`.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub rect: Option<[u16; 4]>,
}

/// A shape of an imported SVG drawing named for no part of the phone, or not named: left alone ([`SkinSvgImported`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinSvgUnknown {
    /// Its name (its label, else its id); empty where it has none.
    pub name: String,
    /// Its element (`path`).
    pub element: String,
    /// The line it starts on.
    pub line: u32,
}

/// Outlines imported from an SVG drawing into one view of a manifest ([`super::Command::SkinImportSvg`]): the manifest
/// as the import leaves it, and its report (`docs/formats/skin.md#outlines-from-svg`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinSvgImported {
    /// The manifest with the import applied, in its canonical text: only the named items of the view changed.
    pub manifest: String,
    /// One row per named shape in the drawing's order, then one per item of the view the drawing does not name.
    pub rows: Vec<SkinSvgRow>,
    /// The shapes named for no part of the phone, or not named, in the drawing's order: left alone.
    pub unknown: Vec<SkinSvgUnknown>,
    /// The report as `ngfxe skin import-svg` prints it, a line each.
    pub lines: Vec<String>,
}

/// A view's outlines exported as an SVG drawing ([`super::Command::SkinExportSvg`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinSvgExported {
    /// The drawing's text: sized to the picture, each item a shape named as the import reads it, no picture inside.
    pub svg: String,
    /// The items left out, each with why (a face's name a shape's name cannot write).
    pub notes: Vec<String>,
}
