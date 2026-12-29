// SPDX-License-Identifier: MPL-2.0

//! A phone's own files (*Phone content*, *Export all content…*): what its flash holds, as a page lists it ([`FilesView`],
//! a [`PhoneFile`] a row), and what a save or an export did ([`FilesSaved`]).
//!
//! The files are read from the phone's flash as the app keeps it, whether the phone runs or not; its cable is not used.
//! Everything listed can be previewed and saved. [`FileMark`]s are information: nothing is refused for one.

#[cfg(doc)]
use super::{Command, Event};
use ngfxe_media::{By, Kind};
use serde::{Deserialize, Serialize};

use super::files::LeftOut;
use ngfxe_app_model::files::{FileHeld, FolderHeld};
use ngfxe_app_model::personal::PersonalKept;

/// A fact about a file, shown as a badge or a line. The apps never send `deleted` and `older-copy`: only the firmware
/// studio reads those.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum FileMark {
    /// It came with the phone.
    Prebuilt,
    /// The phone does not send it on (its attributes say so); it is saved like any other.
    ForwardLocked,
    /// The running phone is writing it: it is taken once it no longer changes.
    BeingWritten,
    /// It is not whole, and nothing writes it any more.
    CutShort,
    /// Deleted on the phone; its bytes are still in the flash.
    Deleted,
    /// An older copy of a file the phone wrote again.
    OlderCopy,
}

/// A file as a preview takes it, in the apps and the firmware studio alike.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FileView {
    /// Its id: what [`Command::FileBytes`] and [`Command::SaveFiles`] take. A file keeps it while it keeps its place
    /// and its name.
    pub id: String,
    /// Its name as it may be shown (no control or direction characters); left out by the studio before its reveal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub name: Option<String>,
    /// What it is.
    pub kind: Kind,
    /// What told its kind.
    pub kind_by: By,
    /// Its data's length, bytes.
    pub size: u64,
    /// The time the phone gave it, in the phone's own clock, which has no zone (`2004-12-07T18:03:00`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<String>,
    /// The type the phone's store gives it, a number of the phone's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub store_type: Option<u32>,
    /// The kind that type names, where it names another than the bytes do (an AMR recording stored as a MIDI tone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stored_as: Option<Kind>,
    /// Its marks.
    pub marks: Vec<FileMark>,
}

/// A kind of the apps' file browser and of *Export all content…*, by what a file is, wherever it lies.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FileGroup {
    /// *Photos and videos*: JPEG pictures and videos.
    Photos,
    /// *Pictures*: the other pictures.
    Pictures,
    /// *Sounds*: tones and recordings.
    Sounds,
    /// *Music*.
    Music,
    /// *Apps and games*: Java apps, with their descriptors and saved data, and Symbian apps.
    Apps,
    /// *Themes*.
    Themes,
    /// *Messages*: multimedia messages.
    Messages,
    /// Everything else, seen under *All files*.
    #[default]
    Other,
}

/// Where a file came from, by the folder it lies in (the browser's two filters).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FileFrom {
    /// *From the camera*.
    Camera,
    /// *Received*.
    Received,
}

/// A row of the apps' file browser: the file, with what the browser groups it by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneFile {
    /// The file.
    #[serde(flatten)]
    pub view: FileView,
    /// Its kind in the browser.
    pub group: FileGroup,
    /// The folder it lies in, by the phone's names from the top (`["Gallery", "Graphics"]`), as they may be shown.
    pub folder: Vec<String>,
    /// Where it came from, where its folder says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from: Option<FileFrom>,
    /// A checksum of its bytes: another one, and a thumbnail or preview made before is stale.
    pub crc: u16,
    /// What [`Command::DeleteFiles`] names it by. Only a file in one of the Gallery's folders that is
    /// not being written has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub held: Option<FileHeld>,
}

/// A folder of the Gallery, empty or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneFolder {
    /// Its path by the phone's names from the top (`["Gallery", "Graphics"]`), as they may be shown: what
    /// [`PhoneFile::folder`] says of the files in it.
    pub folder: Vec<String>,
    /// What an install names it by ([`Command::Install`], [`Command::Pick`]): files put here go into it.
    pub held: FolderHeld,
    /// The phone counts on it: it takes files, and is not deleted.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub stays: bool,
}

/// A part of a multimedia message: a file of its own, previewed and saved by its own id.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MultimediaPart {
    /// The part as a file. A message's layout is one too (`smil`), the last.
    #[serde(flatten)]
    pub view: FileView,
    /// What it says, of a text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<String>,
}

/// A multimedia message of the phone's own store, read from its flash as its files are. [`Command::SaveFiles`] takes its
/// id too: its parts and a text of its facts, in a folder of their own.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MultimediaMessage {
    /// Its id.
    pub id: String,
    /// The phone's folder it is in, as the phone's menus call it (`Inbox`).
    pub folder: String,
    /// Who it is from: a number or an address; none in one the phone sends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub from: Option<String>,
    /// Who it is to.
    pub to: Vec<String>,
    /// Who it goes to as well.
    pub cc: Vec<String>,
    /// Its subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub subject: Option<String>,
    /// When it was sent by the network's clock, milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub at: Option<u64>,
    /// The time the phone gave it, in the phone's own clock, which has no zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<String>,
    /// Its length, bytes.
    pub size: u64,
    /// Its marks.
    pub marks: Vec<FileMark>,
    /// A checksum of its bytes: another one, and what was made of its parts before is stale.
    pub crc: u16,
    /// Its parts, in the order the phone shows them; one that does not read is its file, as its only part.
    pub parts: Vec<MultimediaPart>,
}

impl core::fmt::Debug for MultimediaPart {
    /// What it is and its length, never its name or what it says.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} ({} bytes)", self.view.kind.name(), self.view.size)
    }
}

impl core::fmt::Debug for MultimediaMessage {
    /// Its id and its parts, never whose it is or what it says.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} {:?}", self.id, self.parts)
    }
}

/// What an app is, by the phone's folder it lies in.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AppKind {
    /// Among the phone's games.
    Game,
    /// Among its applications.
    App,
}

/// A Java app of the phone's, made of its files: a row of *Apps and games*. Every Java file of [`FileGroup::Apps`] is in one
/// app's `files`, and in no other's; a Symbian app's file is in none, and is listed as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneApp {
    /// Its id: that of the first of its `files`, which [`Command::SaveFiles`] takes.
    pub id: String,
    /// Its name as it may be shown: the suite's own, else its first app's, else a file's name.
    pub name: String,
    /// Who made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub vendor: Option<String>,
    /// Its version, as its maker wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<String>,
    /// A game or an application, where its folder says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub kind: Option<AppKind>,
    /// Its files' ids among [`FilesView::files`]: its JAR, its descriptor, then what it saved.
    pub files: Vec<String>,
    /// Its JAR's id, where it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub jar: Option<String>,
    /// Its descriptor's id (the JAD's), where it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub jad: Option<String>,
    /// The length of its files together, bytes.
    pub size: u64,
    /// The time the phone gave it, in the phone's own clock, which has no zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<String>,
    /// Its marks. It came with the phone where its JAR did: the phone writes a descriptor again when the app is used.
    pub marks: Vec<FileMark>,
    /// A checksum of the first of its files, its JAR where it has one: another one, and what was made of its icon before is
    /// stale.
    pub crc: u16,
    /// Its icon, a PNG picture inside its JAR: a file of its own for [`Command::FileBytes`], in no listing. None where it
    /// names none or the JAR has none by that name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub icon: Option<FileView>,
    /// What [`Command::DeleteFiles`] names it by: its folder, with every file in it. Only an app among the phone's games or
    /// applications has it, none of whose files is being written, on a phone that keeps no list of its apps beside their
    /// files: there the app's entry would stay, where the phone's own *Delete* removes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub held: Option<FileHeld>,
}

/// Where a listing's flash came from, for the words beside its time.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FilesSource {
    /// The phone's memory as kept (*As kept 10:42:31*).
    #[default]
    Kept,
    /// The running phone's memory, of a phone that keeps nothing after it stops (*Read 10:42:31*).
    Session,
    /// The phone's memory as another tab, where it runs, kept it (*As kept 18:03. It runs in another tab.*).
    OtherTab,
    /// The phone's flash image: it has no memory of its own yet.
    Image,
}

/// Where a listing stands.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FilesState {
    /// Being read for the first time; no files yet.
    #[default]
    Reading,
    /// Dropped and being read again: the phone went back to a snapshot.
    AfterSnapshot,
    /// Dropped and being read again: the phone restarted.
    AfterRestart,
    /// Read. It follows a running phone by itself.
    Ready,
    /// It could not be read ([`FilesView::error`]).
    Failed,
}

/// How full a place of the phone's is, bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Space {
    /// What its files and folders take.
    pub used: u64,
    /// What there is for them.
    pub size: u64,
}

/// A drive of a Series 60 phone.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DriveName {
    /// C:, the phone's own memory.
    Phone,
    /// E:, the memory card.
    Card,
    /// Z:, the ROM: what is on it came with the phone.
    BuiltIn,
}

/// A drive of a Series 60 phone, with every file on it: what *All files* begins with ([`FilesView::drives`]). Its list is
/// long and rarely changes, so it does not come with the listing: a page asks for it as for a file's bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DriveView {
    /// Which.
    pub drive: DriveName,
    /// The letter the phone's programs know it by (`E`).
    pub letter: char,
    /// The files on it.
    pub files: u32,
    /// Their bytes.
    pub bytes: u64,
    /// The id of its list, which [`Command::FileBytes`] takes: a [`DriveList`] as JSON. Another one whenever something on the
    /// drive changed.
    pub list: String,
}

/// Every folder of a drive and every file, the system's and the hidden ones too, by their real names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DriveList {
    /// Which drive.
    pub drive: DriveName,
    /// Its folders, the drive's top among them, by path; those with nothing in them too.
    pub folders: Vec<DriveFolder>,
}

/// A folder of a drive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DriveFolder {
    /// Its names from the drive's top, as they may be shown; none: the top.
    pub path: Vec<String>,
    /// The files in it, by name.
    pub files: Vec<DriveFile>,
}

/// A file of a drive, by its folder's entry alone: its bytes were not read for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DriveFile {
    /// Its id: what [`Command::FileBytes`] and [`Command::SaveFiles`] take. That of a file that is in [`FilesView::files`] too is
    /// `@` and its id there. Several saved by such ids keep their folders, from the first that is not the same for all.
    pub id: String,
    /// Its name as it may be shown.
    pub name: String,
    /// Its length, bytes.
    pub size: u32,
    /// The time the phone gave it; a file in the ROM has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time: Option<String>,
    /// What its name says it is.
    pub kind: Kind,
    /// Another number once the phone wrote it again.
    pub crc: u16,
}

/// A phone's files ([`Event::Files`]), whole, whenever they change while they are open ([`Command::OpenFiles`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FilesView {
    /// The phone's key, as it was asked (empty: the running phone's).
    pub key: String,
    /// Where the listing stands.
    pub state: FilesState,
    /// Where its flash came from.
    pub source: FilesSource,
    /// When the phone's memory was kept, or read, milliseconds since 1970; none where no time is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub at: Option<u64>,
    /// The files that came with the phone are known ([`FileMark::Prebuilt`]); false: the page leaves the switch *Include
    /// pre-built content* out and says they can't be told apart.
    pub prebuilt: bool,
    /// The files, folder by folder, by name. The message store's are `messages`.
    pub files: Vec<PhoneFile>,
    /// The multimedia messages, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<MultimediaMessage>>", optional))]
    pub messages: Vec<MultimediaMessage>,
    /// The lists of a person's the phone's files hold, of a phone whose files do (a Series 60 one's): those that can be
    /// shown. They change with the files; [`Command::ReadPersonal`] is for the other phones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PersonalKept>>", optional))]
    pub personal: Vec<PersonalKept>,
    /// The Java apps, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PhoneApp>>", optional))]
    pub apps: Vec<PhoneApp>,
    /// The Gallery's folders, by path, and the memory card's: its top and each of its folders.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PhoneFolder>>", optional))]
    pub folders: Vec<PhoneFolder>,
    /// How full the phone's memory is, where that is known: the Gallery's own volume, of a phone that keeps one (the 6230),
    /// or a Series 60 phone's C: drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub memory: Option<Space>,
    /// The drives of a Series 60 phone, in the order of their letters; none of another's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<DriveView>>", optional))]
    pub drives: Vec<DriveView>,
    /// How full the memory card in the slot is, where its files can be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub card: Option<Space>,
    /// Why it could not be read, with [`FilesState::Failed`]; with [`FilesState::Ready`], why the phone's own memory is not in
    /// the listing, which has the memory card's files alone, or that it is damaged, beside its files as last read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
}

/// A save or an export under way ([`Event::FilesSaving`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FilesSaving {
    /// The phone's key, as it was asked.
    pub key: String,
    /// The files written so far.
    pub done: u32,
    /// The files to write.
    pub of: u32,
    /// The files it waits for, by name: the phone is writing them, and they are taken at a later keep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub waiting: Vec<String>,
}

/// What a save or an export did ([`Event::FilesSaved`]): the answer to [`Command::SaveFiles`] and
/// [`Command::ExportFiles`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FilesSaved {
    /// The phone's key, as it was asked.
    pub key: String,
    /// What was written: a file's name, a zip's, or a folder's. Empty with `cancelled`.
    pub name: String,
    /// Where it was written, for people; none in a browser, whose download has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub path: Option<String>,
    /// The person cancelled it, in the host's dialog or with [`Command::CancelFiles`]. Files already written into a
    /// folder stay there.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub cancelled: bool,
    /// The files written (an export's README not counted).
    pub files: u32,
    /// Their bytes.
    pub bytes: u64,
    /// The files asked for and not written, each with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<LeftOut>>", optional))]
    pub left_out: Vec<LeftOut>,
    /// Of what [`Command::SaveFiles`] asked for, the ids of what is not there whole: a file that is left out, or a message
    /// with a part that is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub missed: Vec<String>,
}
