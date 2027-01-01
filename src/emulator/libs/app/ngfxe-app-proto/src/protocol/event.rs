// SPDX-License-Identifier: MPL-2.0

//! What the core answers a page ([`Event`]), and the JSON error of either direction.

use serde::{Deserialize, Serialize};

use super::caps::{Capability, Unavailable};
use super::choices::{DspMode, LiveDevice, LiveRight};
use super::files::{DragGuess, ImportFor, ImportReport};
use super::keys::KeyBindings;
use super::phone_files::{FilesSaved, FilesSaving, FilesView};
use super::probe::ProbeResult;
use super::skins::{SkinChecked, SkinDraftDoc, SkinLibrary, SkinSvgExported, SkinSvgImported};
use super::stats::CoreStats;
use super::storage::{StorageSilence, StorageUse};
#[cfg(doc)]
use super::{Command, PROTOCOL, PickFor};
use crate::face::Face;
use crate::library::{Model, SnapshotInfo};
use crate::lights::LightsReport;
use crate::premade::{ImageOffer, ImageTransfer};
use crate::status::PhoneStatus;
use crate::support::{BuildProgress, FirmwareFile, Support, VariantOffer};
use ngfxe_app_model::command::{Notice, PhoneState};
use ngfxe_app_model::content::ContentView;
use ngfxe_app_model::content::headset::HeadsetView;
use ngfxe_app_model::content::received::ReceivedView;
use ngfxe_app_model::files::FolderHeld;
use ngfxe_app_model::files::{FilesDeleted, FilesDeleting, FolderMade};
use ngfxe_app_model::personal::{PersonalFound, PersonalView};
use ngfxe_app_model::sync::PcSync;
use ngfxe_media::personal::{Calendar, Contact};

/// What the core sends a page: `{ type: … }` on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The answer to [`Command::Hello`]: the core's protocol and version, where it keeps the phones, where it runs and
    /// what its host can do (a page shows what the host has, never asking which host it is).
    Ready {
        /// [`PROTOCOL`].
        protocol: u32,
        /// The core's version (the workspace's).
        version: String,
        /// Where the phones are kept, for people (`OPFS (synchronous access handles)`, `IndexedDB`, `memory …`, the
        /// desktop's folder).
        storage: String,
        /// Where the core runs, for people (the web core's worker, the desktop app's own threads); empty from a core
        /// that does not say.
        #[serde(default)]
        host: String,
        /// What its host can do beyond the protocol every core speaks, sorted ([`Capability`]).
        #[serde(default)]
        capabilities: Vec<Capability>,
        /// The DSP choice its host keeps ([`Capability::HostDsp`]: the desktop's `dsp.toml`); left out by a host that
        /// keeps none (the web's is the page's own).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        dsp: Option<DspMode>,
        /// The queue before sound after a silence, milliseconds, as its host keeps it ([`Capability::HostAudio`]: the
        /// desktop's `audio.toml`, [`Command::AudioQueue`]); left out by a host that keeps none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        audio_queue: Option<u32>,
        /// Whether that queue is adaptive ([`Command::AudioQueue`]'s `adaptive`), as its host keeps it; left out by a
        /// host that keeps none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        audio_adaptive: Option<bool>,
        /// What its host could do but cannot now, with the reason (the internet without a relay, or without the site's
        /// access code); empty from a core that does not say.
        #[serde(default)]
        unavailable: Vec<Unavailable>,
        /// The phone that ran when the program was ended, whose moment is kept; left out by a host that keeps none, and
        /// after a phone was stopped.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        resume: Option<crate::library::LeftPhone>,
    },
    /// The launcher's model, whole: after `hello`, `refresh` and every change.
    Library(Box<Model>),
    /// A configuration file's text (`keymap.ini`), at `hello` and after a write; null: none.
    Config {
        /// The file's name.
        name: String,
        /// Its text.
        text: Option<String>,
    },
    /// The key map as the page needs it: at `hello`, when a phone opens (checked against its keys), after a write.
    Keys(Box<KeyBindings>),
    /// What a checked text would make ([`Command::CheckKeymap`]): its bindings (against the running phone's keys if one
    /// runs), errors (a text with any is refused) and notes. Nothing changes.
    KeymapChecked(Box<KeyBindings>),
    /// A phone is starting: its face and its folder (for people).
    Opened {
        /// The phone as a window draws it.
        // boxed: by far the largest of the events
        face: Box<Face>,
        /// Its folder.
        folder: String,
    },
    /// The phone's status: when it changed, and every quarter second for the clock and the speed.
    Status(Box<PhoneStatus>),
    /// The phone's lights while they change: each of [`Face::lights`] in order, over the window since the last report
    /// (its level now, its highest and its mean), at most every 20 ms of host time.
    Lights(Box<LightsReport>),
    /// Where the phone's session stands.
    State {
        /// Opening, running, refused, ended, broken, panicked, closed.
        state: PhoneState,
    },
    /// A line for the window's foot.
    Notice(Notice),
    /// Lines the session printed (a page keeps a tail for a failure's view).
    Log {
        /// The lines.
        lines: Vec<String>,
    },
    /// The rewind ring's capture a failure left in the folder (start from it with `from: { snapshot: path }`).
    Rewind {
        /// The step it was taken at.
        step: u64,
        /// Its file.
        path: String,
        /// The step the phone failed at.
        failed: u64,
        /// What failed, as the log names it (`reset 0x1A`, `data abort`).
        what: String,
        /// How long before the failure it was taken, by the phone's clock, ms.
        before_ms: u64,
    },
    /// A file for the person: its name; the `Blob` travels beside the message (`blob`).
    Download {
        /// Its name.
        name: String,
    },
    /// A multimedia message the phone sent through the emulated operator's MMSC: its parts are kept in the phone's
    /// folder (`folder`) and shown here (a text's words, a picture as a `data:` URL).
    MmsSent {
        /// The MMSC's number for it.
        id: u32,
        /// Its recipients, as the phone addressed them.
        to: Vec<String>,
        /// Its subject.
        subject: String,
        /// The folder its parts were written to (for people).
        folder: String,
        /// Its parts, in order.
        parts: Vec<MmsPartView>,
    },
    /// A mail the phone sent through the emulated operator's mail service, which hands it to nobody else.
    MailSent(Box<MailSentView>),
    /// What the emulated operator's Sync service has to tell: how the phone's synchronisation goes, and what the
    /// service keeps.
    Sync(Box<SyncView>),
    /// A file taken into storage for the camera, the microphone or a snapshot: what for, and its path now.
    Imported {
        /// What for.
        purpose: ImportFor,
        /// Its path in storage.
        path: String,
    },
    /// What an import did.
    ImportReport(Box<ImportReport>),
    /// The core's counters, every second while a phone runs.
    Stats(Box<CoreStats>),
    /// A probe's answer.
    Probe(Box<ProbeResult>),
    /// An imported skin's picture ([`Command::SkinFile`]): its bytes beside (`blob`), or why not.
    SkinFile {
        /// The package's id.
        id: String,
        /// The picture's file.
        file: String,
        /// Why there are no bytes.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        error: Option<String>,
    },
    /// The person's skin library ([`Command::SkinList`]): after `hello` and every change of it.
    SkinLibrary(Box<SkinLibrary>),
    /// A skin opened for the editor ([`Command::SkinOpen`]): its manifest's canonical text and the files a frontend
    /// loads (a built-in skin's beside the page, an imported one's by [`Command::SkinFile`]), with the built-in
    /// pictures marked.
    SkinDoc {
        /// The package's id.
        package: String,
        /// Its manifest's canonical text (`skin.json`).
        manifest: String,
        /// The files a frontend loads of it, by name.
        files: Vec<String>,
        /// Its pictures from a built-in package, by name (all of a built-in's, and a duplicate's too): their credit,
        /// licence and terms travel with them as their publisher gave them.
        builtin: Vec<String>,
    },
    /// A skin draft kept ([`Command::SkinDraft`]'s `keep`): its id and when the core kept it, milliseconds since 1970.
    SkinDraftKept {
        /// The draft's id.
        id: String,
        /// When it was kept.
        changed: u64,
    },
    /// A skin draft read back ([`Command::SkinDraft`]'s `read`).
    SkinDraftRead(Box<SkinDraftDoc>),
    /// A skin package's manifest checked ([`Command::SkinCheck`]): its findings and its views' rows.
    SkinChecked(Box<SkinChecked>),
    /// Outlines imported into a view from an SVG drawing ([`Command::SkinImportSvg`]): the manifest as the import
    /// leaves it, and its report.
    SkinSvgImported(Box<SkinSvgImported>),
    /// A view's outlines exported as an SVG drawing ([`Command::SkinExportSvg`]).
    SkinSvgExported(Box<SkinSvgExported>),
    /// A package saved as one of the person's own ([`Command::SkinDuplicate`], [`Command::SkinRename`],
    /// [`Command::SkinSave`], [`Command::SkinSaveCopy`], [`Command::SkinNew`]), or why not.
    SkinSaved {
        /// The package's id.
        package: String,
        /// Why it was not saved.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        error: Option<String>,
        /// Not saved because one of the person's own packages has that id; asked again with `replace`, it is replaced.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        mine: bool,
        /// The version it was saved as, when an editor saved it or a page made it ([`Command::SkinSave`],
        /// [`Command::SkinSaveCopy`], [`Command::SkinNew`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        version: Option<u32>,
    },
    /// A stored file's size and SHA-256, or why not.
    Hash {
        /// Its path.
        path: String,
        /// Its size, bytes.
        size: Option<u64>,
        /// Its SHA-256, hex.
        sha256: Option<String>,
        /// Why there is none.
        error: Option<String>,
    },
    /// A display's canvas as the core sized it.
    Display {
        /// The display ([`Command::Display`]): 0 the main one.
        display: u8,
        /// Pixels across (the LCD's × `scale`, with a monochrome display's margin).
        width: u32,
        /// Pixels down.
        height: u32,
        /// Canvas pixels per LCD pixel.
        scale: u32,
    },
    /// The core's module panicked: its message. It runs nothing more; a page starts a new core on the same storage (the
    /// kept phones are there).
    Panic {
        /// The message.
        message: String,
    },
    /// The request the envelope's `req` names failed, and why: its only failure answer (see
    /// [`envelope`](crate::protocol::envelope)'s request ids). A page refuses the request and shows the message as an
    /// error notice.
    Failed {
        /// Why, for people.
        message: String,
    },
    /// A message the core could not take (another protocol, a malformed command), and why.
    Error {
        /// Why.
        message: String,
    },
    /// The phone's camera took the last live frame (or a live camera was just attached): send the next
    /// ([`Command::CameraFrame`]) in the stream's own aspect, covering `width × height`, the sensor's size; the core
    /// crops and scales as the camera model does. A page answers at its own pace, at most 15 frames a second, with its
    /// newest frame.
    NeedFrame {
        /// The sensor's pixels across.
        width: u32,
        /// The sensor's pixels down.
        height: u32,
    },
    /// What the running phone's camera would capture next, small ([`Command::PreviewCamera`]): the moving test card, a
    /// picture, the card or a live frame, at the sensor's aspect.
    CameraPreview {
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
        /// `width × height` RGB888 pixels, a byte per channel, row after row, in base64 (RFC 4648, padded).
        rgb: String,
    },
    /// The pre-built images' offer ([`Command::ImageOffer`]); on the wire `catalog`, the word pages read.
    #[serde(rename = "catalog")]
    ImageOffer(Box<ImageOffer>),
    /// An image's download: its progress (about every 256 KiB at most), then its end.
    Image {
        /// The image's id.
        id: String,
        /// Where it stands.
        transfer: ImageTransfer,
    },
    /// The install queue ([`Command::Install`]), whole, when it changes: each item's files, kind and routes, and where
    /// it stands (checked, waiting for the link with the person's step, sending n %, waiting for the phone, installed,
    /// or refused with the reason).
    Content(Box<ContentView>),
    /// What the running phone sent to the PC (over infrared or Bluetooth), whenever it changes: a file begins to come,
    /// goes on, is here, broke off, was let go. The first, empty, says that the PC listens. The host keeps the files in its
    /// memory until they are let go ([`Command::ClearReceived`]) or the phone closes, and writes none by itself:
    /// [`Command::FileBytes`] gives one's bytes and [`Command::SaveFiles`] saves them, with no key.
    Received(Box<ReceivedView>),
    /// How the wireless headset beside the running phone stands ([`Command::Headset`]), when that changes: near it or not,
    /// the phone connected to it, a call's sound on it.
    Headset(HeadsetView),
    /// The host's cameras and microphones ([`Command::Devices`], [`Capability::HostCapture`]) by the names
    /// [`Command::LiveCamera`] and [`Command::LiveMic`] take, in the host's order (its default microphone first).
    Devices {
        /// The cameras.
        cameras: Vec<String>,
        /// The microphones.
        mics: Vec<String>,
        /// Why a list could not be had.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        error: Option<String>,
    },
    /// The system asks the person whether the app may use a device of the host's own, or has their answer
    /// ([`Capability::HostAsks`]): after [`Command::LiveCamera`] or [`Command::LiveMic`] where it was not allowed yet.
    LiveRight {
        /// The device.
        device: LiveDevice,
        /// What came of it.
        right: LiveRight,
    },
    /// A memory card was made, put in or taken out ([`Command::MakeCard`], [`Command::InsertCard`], [`Command::TakeOutCard`]),
    /// files were picked for one ([`Command::PickCardFiles`]), or put on one or deleted from it ([`Command::CardAdd`],
    /// [`Command::CardDelete`], [`Command::WriteCard`]).
    MemoryCard {
        /// The phone's key; empty for one made.
        key: String,
        /// It was; false: the person gave the host's dialog up, and nothing changed.
        done: bool,
        /// Where [`Command::CardAdd`] put the files: their paths from the card's top (`Images/Beach.jpg`), in the order
        /// they were given.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        put: Vec<String>,
    },
    /// The running phone has written what it was writing ([`super::PhoneCommand::FinishWriting`]): its memory and its
    /// card have been still for a while, or it is off.
    FinishedWriting {
        /// It has; false: it still writes after a long wait, or was paused meanwhile.
        still: bool,
    },
    /// A file written where the host's save dialog said ([`Command::Export`], [`Command::ExportImage`],
    /// [`Command::SaveSound`] and [`Command::SaveText`] with [`Capability::HostDialogs`]: *Export phone instance*'s zip,
    /// *Export flash image…*'s file, a captured sound's copy, *Export outlines as SVG…*'s drawing).
    Saved {
        /// Its name.
        name: String,
        /// Where it was written; null: the person cancelled the dialog and nothing was written.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        path: Option<String>,
    },
    /// Files dragged over the host's window ([`Capability::HostDialogs`]: the desktop's shell, whose drop handling
    /// hides the page's drag events): what they hold as their drop would route them, while they are over it, and null
    /// once they leave or are dropped ([`Command::Drop`] follows a drop). The page shows its drop overlay as for its
    /// own drags. A page's own core never sends it.
    Drag {
        /// What the files hold; null: none is over the window any more.
        guess: Option<DragGuess>,
    },
    /// Files dropped onto the host's window for the memory card ([`Command::DropInto`], [`Capability::HostDialogs`]): kept, as
    /// [`Command::PickCardFiles`] keeps what its dialog gave, for the next [`Command::CardAdd`]. The page asks as for its own
    /// drop. A page's own core never sends it.
    CardFiles {
        /// The folder; null: each file into its kind's own.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        folder: Option<FolderHeld>,
    },
    /// The memory card of a phone that does not run, as its file beside the message ([`Command::ReadCard`]), for a browser's
    /// page to change and put back ([`Command::WriteCard`]).
    CardRead {
        /// The phone's key.
        key: String,
        /// The card's digest as the core tells it (16 hexadecimal digits), which [`Command::WriteCard`] gives back.
        digest: String,
    },
    /// A phone made ([`Command::MakePhone`], [`Command::CopyPhone`]): its key, once the library lists it.
    Made {
        /// The new phone's key.
        key: String,
    },
    /// A phone's snapshots ([`Command::Snapshots`], and after a snapshot is saved, named or deleted), newest first.
    Snapshots {
        /// The phone's key (the running phone's when asked with an empty key).
        key: String,
        /// Its snapshots.
        list: Vec<SnapshotInfo>,
    },
    /// The firmware this ngfxe runs and builds ([`Command::Firmware`]).
    Firmware(Box<Support>),
    /// What the host keeps, by kind ([`Command::Storage`], [`Command::RemoveLeftovers`], [`Command::ClearData`],
    /// [`Command::ClearCache`]).
    Storage(Box<StorageUse>),
    /// Files offered for a build, identified ([`Command::FirmwareFiles`], or picked: [`PickFor::Firmware`]).
    FirmwareFiles {
        /// Each file, in the order given.
        files: Vec<FirmwareFile>,
    },
    /// The variants a build of the given files offers ([`Command::FirmwareVariants`]), the reference variant marked;
    /// empty where the files hold no table and no pack (the reason in `why`).
    FirmwareVariants {
        /// The factory's build.
        build: String,
        /// Its variants.
        entries: Vec<VariantOffer>,
        /// Why there are none, where there are none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        why: Option<String>,
    },
    /// A build's progress, then its end ([`Command::BuildImage`]).
    Build {
        /// The factory's build.
        build: String,
        /// Where it stands.
        progress: BuildProgress,
    },
    /// The browser's database, where a browser without the file storage a page needs keeps the phones, has fallen
    /// silent (true: what was asked of it waits, and nothing was answered for 15 seconds), or answers again (false). It
    /// may come before [`Event::Ready`]: the core's start asks it too. Only from a web core that keeps its phones there.
    StorageSilent(StorageSilence),
    /// The way to the site's gateway as the web core finds it after [`Event::Ready`], and whenever it changes (the
    /// desktop never uses one): what the page shows (nothing while it works), and whether the phone's internet and its
    /// own connections are available (null) or why not, from the gateway's answer. `Ready` offers both before the
    /// gateway answers where the page's environment names a gateway and the page holds its code.
    Gateway {
        /// What the page shows.
        health: ngfxe_app_model::gateway::health::Health,
        /// Why the phone's internet is not available, if it is not ([`Capability::Internet`]).
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        internet_off: Option<String>,
        /// Why the phone's own connections are not, if they are not ([`Capability::Relay`]).
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        relay_off: Option<String>,
    },
    /// A phone's files ([`Command::OpenFiles`]): whole, as they are read and whenever they change, until they are
    /// closed. No line of a log names one.
    Files(Box<FilesView>),
    /// A file's bytes ([`Command::FileBytes`]), beside the message (`blob`), or why there are none.
    FileBytes {
        /// The phone's key, as it was asked.
        key: String,
        /// The file's id.
        id: String,
        /// Its media type, where the bytes beside do not have it (the desktop's; a browser's `Blob` does).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        mime: Option<String>,
        /// The file's whole length, where the bytes beside are its first ones only (the request's `max`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        total: Option<u64>,
        /// Why there are no bytes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        error: Option<String>,
    },
    /// A save or an export of a phone's files under way: its files written so far.
    FilesSaving(Box<FilesSaving>),
    /// What a save or an export of a phone's files did ([`Command::SaveFiles`], [`Command::ExportFiles`]). In a browser
    /// the file itself is a [`Event::Download`] just before it.
    FilesSaved(Box<FilesSaved>),
    /// How far the reads of the running phone's personal data are ([`Command::ReadPersonal`]), whenever one moves.
    Personal(Box<PersonalView>),
    /// A list of it, read. The page has the only copy.
    PersonalFound(Box<PersonalFound>),
    /// A delete of the running phone's files that waits or is under way ([`Command::DeleteFiles`]), whenever it moves.
    FilesDeleting(Box<FilesDeleting>),
    /// What a delete did. The listing ([`Event::Files`]) follows once the phone has kept it.
    FilesDeleted(Box<FilesDeleted>),
    /// What became of a folder to make on the running phone ([`Command::MakeFolder`]). The listing follows once the phone
    /// has kept it.
    FolderMade(Box<FolderMade>),
    /// How a synchronisation with the PC goes ([`Command::Synchronise`]), whenever that changes.
    PcSync(Box<PcSync>),
    /// The host's window was asked to close (the desktop's close button) while a phone runs: the page asks as its Stop
    /// asks and sends [`Command::CloseWindow`] once the phone has stopped; if the person keeps the phone, the window
    /// stays (the page sends nothing). Also sent while the page holds the close ([`Command::HoldClose`]) with no phone
    /// running: the page sends [`Command::CloseWindow`] when done. A page's own core never sends it.
    CloseAsked,
}

/// A JSON text that is not a command of this protocol, or does not encode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError(pub String);

impl core::fmt::Display for JsonError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for JsonError {}

impl Event {
    /// An event from its JSON.
    ///
    /// # Errors
    /// The JSON's, in serde's words.
    pub fn from_json(text: &str) -> Result<Event, JsonError> {
        serde_json::from_str(text).map_err(|e| JsonError(e.to_string()))
    }

    /// Its JSON.
    ///
    /// # Errors
    /// A float that JSON cannot carry (a probe's timing gone wrong); serde's words.
    pub fn to_json(&self) -> Result<String, JsonError> {
        serde_json::to_string(self).map_err(|e| JsonError(e.to_string()))
    }
}

/// A mail the phone sent as a page shows it ([`Event::MailSent`]): its text and its attached files, kept in the phone's
/// folder too (`folder`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MailSentView {
    /// The service's number for it.
    pub id: u32,
    /// Its recipients' addresses, hidden copies among them.
    pub to: Vec<String>,
    /// Its subject.
    pub subject: String,
    /// Its text (empty: none).
    pub text: String,
    /// The folder its text and its files were written to (for people).
    pub folder: String,
    /// Its attached files, in order.
    pub files: Vec<MailFile>,
}

/// How the phone's synchronisation goes and what the operator's Sync service keeps, as a page shows it
/// ([`Event::Sync`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SyncView {
    /// Where the last synchronisation stands.
    pub stage: SyncStage,
    /// What it did, for each of the service's stores it is about.
    pub counts: Vec<SyncCounts>,
    /// What the service keeps, where that may have changed; nothing while the phone is at it.
    pub kept: Option<SyncKept>,
}

/// Where a synchronisation of the phone's Sync program stands ([`SyncView`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SyncStage {
    /// The phone has not synchronised.
    None,
    /// It is at it.
    Running,
    /// It finished.
    Done,
    /// It stopped before the end: it said so, or closed its connection.
    Ended,
    /// It fell silent before the end.
    Silent,
}

/// Which of the Sync service's stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SyncStore {
    /// The contacts.
    Contacts,
    /// The calendar, with the to-dos.
    Calendar,
    /// The notes.
    Notes,
}

/// What a synchronisation did to one store so far ([`SyncView`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SyncCounts {
    /// The store.
    pub store: SyncStore,
    /// Entries that came from the phone.
    pub added: u32,
    /// Entries the phone changed.
    pub changed: u32,
    /// Entries the phone deleted.
    pub deleted: u32,
    /// Changes the phone took.
    pub sent: u32,
    /// Changes it refused, without the deletions.
    pub refused: u32,
    /// Deletions it answered with an error.
    pub deletions: u32,
}

/// What the Sync service keeps ([`SyncView`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SyncKept {
    /// The contacts.
    pub contacts: Vec<Contact>,
    /// The calendar's entries, the to-dos and the notes.
    pub calendar: Calendar,
    /// All of them as files, for *Save all*: the contacts and the calendar as address books and calendars import them,
    /// none for an empty list, and a text for each note.
    pub files: Vec<MailFile>,
    /// Those of them that may be at the phone though it hasn't said so, by name (a contact's, a calendar entry's words;
    /// empty: it has none): they go there only once a person asks for it (`PhoneCommand::SyncIn`'s `again`).
    pub unsure: Vec<String>,
    /// What the phone didn't take in the last synchronisation, by name: it isn't there, or not as it is here.
    pub refused: Vec<String>,
    /// What was deleted here and the phone answered with an error in the last synchronisation, by name: it may be gone
    /// there all the same.
    pub deletions: Vec<String>,
    /// The phone went off in the middle of a synchronisation and no longer knows what is new or changed on it: what is here
    /// may lack some of its contacts.
    pub short: bool,
}

/// A file with its name: attached to a mail, either way ([`MailSentView`], `PhoneCommand::MailIn`), or with contacts
/// and calendar entries (`PhoneCommand::SyncIn`, [`SyncKept`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MailFile {
    /// Its name.
    pub name: String,
    /// The file as a `data:` URL, of its media type.
    pub data_url: String,
}

/// A part of a multimedia message as a page shows it ([`Event::MmsSent`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MmsPartView {
    /// Its media type (`image/jpeg`, `text/plain; charset=utf-8`).
    pub content_type: String,
    /// Its file's name in the folder.
    pub name: String,
    /// Its octets.
    pub size: u32,
    /// A text's words (a `text/…` part's).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub text: Option<String>,
    /// A picture, a sound or a video as a `data:` URL (an `image/…`, `audio/…` or `video/…` part's).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub data_url: Option<String>,
}
