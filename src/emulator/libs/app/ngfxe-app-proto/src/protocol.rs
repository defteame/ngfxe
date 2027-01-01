// SPDX-License-Identifier: MPL-2.0

//! A core's typed boundary on either host (`docs/architecture/apps.md#one-ui-three-hosts`): what a page sends the core
//! ([`Command`]) and what the core answers ([`Event`]). The core (the wasm module in the browser's worker, or the same
//! code native in the desktop app) owns the machine, the display's drawing, the sound, the storage and the key map.
//! These are serde types, JSON on the wire; `cargo xtask gen ts` writes their TypeScript declarations to
//! `src/emulator/libs/app/ngfxe-core/src/generated/protocol.ts`.
//!
//! The wire: each message is an envelope, a plain object posted between the page and the core's worker (under Node, a
//! `MessageChannel`):
//!
//! | Way | Envelope | What travels beside the JSON |
//! |---|---|---|
//! | page → core | `{ protocol: 3, command: Command, req?, files?, port?, canvas?, pixels? }` | the `File`s, `Blob`s or `ArrayBuffer`s of an import, a probe or an install; the audio worklet's `MessagePort` (a live microphone's worklet's, too); the display's `OffscreenCanvas`; a live camera frame's pixels, an `ArrayBuffer` (all three transferred) |
//! | core → page | `{ protocol: 3, event: Event, req?, blob? }` | a download's `Blob`, a skin's picture, a phone's file |
//!
//! `command` and `event` are JSON as serde writes it: Rust field names, enums tagged by `type` (a phone's commands by
//! `cmd`), 64-bit counts as numbers. A message of another [`PROTOCOL`] is answered by [`Event::Error`] and not obeyed;
//! request ids (`req`) match answers to requests ([`envelope`]). Large payloads travel beside the JSON in their own
//! envelope field, transferred where possible: the core turns only `command` into JSON.
//!
//! On the web the core draws the LCD into the canvas the page transferred ([`Command::Display`], at the LCD's size
//! times an integer; the page scales it with `image-rendering: pixelated`); the desktop sends frames as binary messages
//! ([`envelope::desktop`]). The sound never crosses the page: the core posts 16 kHz PCM to the audio worklet's port
//! ([`Command::Audio`]).
//!
//! Live sources: the page opens the camera and microphone (`getUserMedia`). An attached camera
//! ([`Command::LiveCamera`]) gets a frame request whenever the phone's camera took the last one ([`Event::NeedFrame`]);
//! the page answers with its newest frame ([`Command::CameraFrame`]), at most 15 a second. An attached microphone
//! ([`Command::LiveMic`]) sends its sound from its worklet straight to the core. The status names the attached sources
//! ([`PhoneStatus`]'s `live_camera`, `live_mic`).
//!
//! What differs between hosts is a [`Capability`] the core announces in [`Event::Ready`]. A host that takes files by
//! path (the desktop's dialogs and drops: [`Command::Pick`], [`Command::Drop`]) reads them itself, reports what a drag
//! over its window holds ([`Event::Drag`]), names its cameras and microphones instead of streaming them
//! ([`Command::Devices`]) and saves files where its dialog says ([`Event::Saved`]).
//!
//! Keys: the page forwards `KeyboardEvent.code` and its flags ([`PhoneCommand::Key`]), and for a phone with a keyboard
//! the character typed; the core's translator applies the key map and the keyboard's signs
//! ([`ngfxe_app_model::input`]). A window shortcut, and whether to keep a key from the browser, the page
//! decides at once by the tap rule ([`ngfxe_app_model::tap`]) over the [`KeyBindings`] the core sends; `@ngfxe/core`'s
//! twin of the rule is held to it by the generated cases.
//!
//! Every type is named `protocol::<Type>`, whichever module holds it.

#![cfg_attr(
    feature = "ts",
    allow(
        clippy::large_stack_frames,
        reason = "ts-rs's derive builds a large type's declaration in one frame (Command 80-96 KiB, Event 64-80 KiB, \
                  PhoneCommand 32-40 KiB, CoreStats 17-18 KiB); the feature is the generator's alone"
    )
)]

mod caps;
mod choices;
mod command;
pub mod envelope;
#[allow(
    clippy::large_stack_frames,
    reason = "serde's derive reads an Event with one arm for each of its kinds in one frame, a little over 16 KiB in an \
              unoptimised build; a page reads the JSON itself, only tests read an Event back"
)]
mod event;
mod files;
mod handle;
mod keys;
mod phone_files;
mod probe;
mod read;
mod skins;
pub mod sound_ring;
mod stats;
mod storage;
#[cfg(doc)]
use crate::status::PhoneStatus;

#[cfg(test)]
mod tests;

pub use self::caps::{Capability, Unavailable};
pub use self::choices::{DspMode, LiveDevice, LiveRight, StoreChoice};
pub use self::command::{Command, DATA_FOLDER, MmsFile, PROGRAM_FOLDER, PhoneCommand};
pub use self::event::{
    Event, JsonError, MailFile, MailSentView, MmsPartView, SyncCounts, SyncKept, SyncStage, SyncStore, SyncView,
};
pub use self::files::{DragGuess, ImportFor, ImportReport, LeftOut, PickFor};
pub use self::handle::{PcPhone, SoundAsk};
#[cfg(any(test, feature = "ts"))]
pub(crate) use self::keys::tap::{Edge, Keyboard, verdict_on};
#[cfg(any(test, feature = "ts"))]
pub use self::keys::tap::{table_of, verdict};
pub use self::keys::{KeyBindings, KeyChord, KeyVerdict, ShortcutChord};
pub use self::phone_files::{
    AppKind, DriveFile, DriveFolder, DriveList, DriveName, DriveView, FileFrom, FileGroup, FileMark, FileView,
    FilesSaved, FilesSaving, FilesSource, FilesState, FilesView, MultimediaMessage, MultimediaPart, PhoneApp,
    PhoneFile, PhoneFolder, Space,
};
pub use self::probe::{ProbeRequest, ProbeResult, SoundSecond, SpeedSwitch};
pub use self::skins::{
    PictureCredit, PictureSource, SkinAbout, SkinAboutKind, SkinChecked, SkinDraft, SkinDraftDoc, SkinDraftOp,
    SkinEntry, SkinFaceRow, SkinFileBytes, SkinFileCopy, SkinFinding, SkinGlass, SkinLibrary, SkinPackage, SkinRowKind,
    SkinRowState, SkinShapeAt, SkinShapeKind, SkinSvgExported, SkinSvgImported, SkinSvgOutcome, SkinSvgRow,
    SkinSvgUnknown, SkinViewRows,
};
pub use self::stats::{AudioGap, AudioStats, CoreStats, DriverStats, SliceParts, TraceRow};
pub use self::storage::{StorageKind, StoragePart, StorageSilence, StorageUse};
pub use ngfxe_app_model::files::{
    AppHeld, FileHeld, FilesDeleted, FilesDeleting, FolderHeld, FolderMade, predefined, series60,
};
pub use ngfxe_app_model::personal::{
    PersonalData, PersonalFound, PersonalKept, PersonalList, PersonalRow, PersonalState, PersonalView,
};
pub use ngfxe_app_model::sync::{PcSync, PcSyncStage};

/// The protocol's version: a page's client and the core must agree on it.
pub const PROTOCOL: u32 = 3;
