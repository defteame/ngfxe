// SPDX-License-Identifier: MPL-2.0

//! The replay log: a header that pins everything a session started from (the canonical options, the SHA-256 of each
//! start medium, the RTC state used, the SHA-256 of every host blob), then one record per applied command, keyed
//! `(epoch, step)`. A load increments the epoch and records the loaded file's SHA-256, so a key logged after a load is
//! never confused with one of the same step before it. The session emits records as [`Event::Replay`]; the frontend
//! writes them ([`ReplayHeader`], [`ReplayRecord`]), and `ngfxe run --replay LOG` reproduces an interactive session
//! exactly, giving each record back where [`player`] says.
//!
//! A record is emitted when its command reaches the machine: a key, a plug or a sensor when item 17a applies it (keyed
//! by that step); a screenshot, a save, link bytes, a link opened or a load when given (keyed by the stop's step); an
//! SMS, a call or a hang-up when given, keyed by the network pump's point that will take it.
//!
//! Live inputs are logged as [`ReplayEntry::Supply`] records of what the machine took in ([`live`](crate::live)), so a
//! frame's record can come after records of later steps; a replay gives supplies back by their keys. The frontend
//! keeps the blob itself ([`Event::LiveInput`]) only when the user asked; a replay without it is refused by name.

use alloc::vec::Vec;

use ngfxe_emu_proto::api::{Command, ReplayEntry, ReplayRecord};
#[cfg(doc)]
use ngfxe_emu_proto::api::{Event, ReplayHeader};
use ngfxe_emu_proto::payload::{InputKind, InputSupply, Scene};

pub mod player;

/// The entry that logs `command`. `None` for a command a replay does not reproduce (pause and resume: pacing is the
/// frontend's) or whose record the machine decides (a live frame or sound, logged as the [`ReplayEntry::Supply`] of
/// what it became). A load is logged as its file's SHA-256, a supplied input as its blob's ([`supply_sha256`]), a
/// built-in sound's answer as a supply under its own SHA-256, and every other command as it is.
#[must_use]
pub fn entry_of(command: &Command) -> Option<ReplayEntry> {
    match command {
        Command::Pause | Command::Resume | Command::CameraFrame { .. } | Command::MicPcm { .. } => None,
        Command::LoadSnapshot(bytes) => Some(ReplayEntry::Load { sha256: sha256(bytes) }),
        Command::Supply(s) => Some(ReplayEntry::Supply {
            kind: s.kind(),
            sha256: supply_sha256(s),
        }),
        // a built-in sound: by its own SHA-256, the set's
        Command::SoundAnswer(a) => Some(ReplayEntry::Supply {
            kind: InputKind::Sound,
            sha256: a.sha256,
        }),
        Command::Key { .. }
        | Command::Hold { .. }
        | Command::Plug { .. }
        | Command::Pointer { .. }
        | Command::Sensor { .. }
        | Command::Pose(_)
        | Command::SmsIn { .. }
        | Command::CallIn { .. }
        | Command::Hangup
        | Command::HangupOf { .. }
        | Command::SettingsIn { .. }
        | Command::PositionIn { .. }
        | Command::TimeIn { .. }
        | Command::Battery(_)
        | Command::Screenshot
        | Command::SaveSnapshot
        | Command::LinkBytes { .. }
        | Command::OpenLink { .. }
        | Command::InternetAnswer(_)
        | Command::PocFrame(_)
        | Command::MmsIn { .. }
        | Command::MailIn { .. }
        | Command::SyncIn { .. }
        | Command::SyncBack(_)
        | Command::MailboxBack(_)
        | Command::MmsEcho(_)
        | Command::RelayAnswer(_)
        | Command::OtaOffer { .. }
        | Command::ServiceIn { .. }
        | Command::BroadcastIn { .. }
        | Command::PortIn { .. }
        | Command::SmartIn { .. }
        | Command::FlashIn { .. } => Some(ReplayEntry::Command(command.clone())),
    }
}

/// SHA-256 (`ngfxe-digest`): what a replay keys a loaded file and a supplied input by.
pub use ngfxe_digest::sha256;

/// The SHA-256 a supplied input is kept under: of its canonical bytes (`ngfxe-emu-proto`'s `encode_value`, postcard
/// of the value), so the frontend stores the blob once and a replay finds it by the record.
#[must_use]
pub fn supply_sha256(s: &InputSupply) -> [u8; 32] {
    let (head, points) = supply_parts(s);
    let mut all = ngfxe_digest::Sha256::new();
    all.update(&head);
    all.update(points);
    all.finalize()
}

/// A supplied input's canonical bytes in two parts, the second a camera picture's points where they lie: what is hashed
/// ([`supply_sha256`]) without a copy of the picture made for it.
#[must_use]
pub fn supply_parts(s: &InputSupply) -> (Vec<u8>, &[u8]) {
    // postcard cannot refuse these types (no maps, no unsized sequences); an empty encoding would still hash
    // deterministically
    let InputSupply::Camera(p) = s else {
        return (ngfxe_emu_proto::encode_value(s).unwrap_or_default(), &[]);
    };
    let bare = InputSupply::Camera(Scene {
        name: p.name.clone(),
        rgb: Vec::new(),
        ..*p
    });
    let mut head = ngfxe_emu_proto::encode_value(&bare).unwrap_or_default();
    // the points come last, after their count: the bare one's is a zero, a byte
    head.pop();
    head.extend(ngfxe_emu_proto::encode_value(&(p.rgb.len() as u64)).unwrap_or_default());
    (head, &p.rgb)
}

/// The record of an input of `kind` that the machine took in at `(epoch, step)`, by its hash ([`supply_sha256`]), which
/// is the last [`HASH`] bytes of the record's own.
#[must_use]
pub fn supplied(epoch: u32, step: u64, kind: InputKind, sha256: [u8; 32]) -> ReplayRecord {
    ReplayRecord {
        epoch,
        step,
        entry: ReplayEntry::Supply { kind, sha256 },
    }
}

/// How long the hash is that a supplied input's record ends with ([`supplied`]).
pub const HASH: usize = 32;

/// Where a replay log's live inputs are kept: a folder of this name beside the log, one file a blob.
pub const LIVE_DIR: &str = "live";
/// The note written into [`LIVE_DIR`] with its first blob: what the folder holds is personal data.
pub const LIVE_NOTE: &str = "PERSONAL-DATA.txt";
/// The note's text.
pub const LIVE_NOTE_TEXT: &str = "What this folder holds is personal data: camera frames and \
microphone sound this computer's own devices captured, as a phone session took them in. They were kept because the \
replay log beside them was asked to keep its live media; the log replays only with them. Never put them in a \
repository; delete the folder to forget them (the log then no longer replays).\n";

/// A live input's file name in [`LIVE_DIR`]: its SHA-256 in hex, `.live`. The file holds the input's canonical bytes
/// (`ngfxe-emu-proto`'s `encode_value`, whose SHA-256 the record names).
#[must_use]
pub fn live_file_name(sha256: &[u8; 32]) -> String {
    alloc::format!("{}.live", ngfxe_digest::Hex(sha256))
}

/// A live input from its kept file's bytes, when they are the input whose SHA-256 is `sha256`.
#[must_use]
pub fn live_input(bytes: &[u8], sha256: &[u8; 32]) -> Option<InputSupply> {
    (self::sha256(bytes) == *sha256)
        .then(|| ngfxe_emu_proto::decode_value(bytes).ok())
        .flatten()
}

/// A live input's kept file's bytes (its canonical bytes).
#[must_use]
pub fn live_bytes(input: &InputSupply) -> Vec<u8> {
    ngfxe_emu_proto::encode_value(input).unwrap_or_default()
}
