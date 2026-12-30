// SPDX-License-Identifier: MPL-2.0

//! Every frontend's way into the machine: the runtime that opens, runs and commands a phone, in the protocol's values.
//! Those values (the options, commands, events, report, and the replay log's header and records) are
//! `ngfxe-emu-proto`'s: a frontend takes them from there, and the session re-exports none. This crate is the runtime
//! over them:
//!
//! - [`SessionOptions`]: every command-line option as data, one field each, filled by `ngfxe-args` from `ngfxe run`'s
//!   flags or by an app's launcher. The options judged only after the image is read keep their spelling, and [`spec`]
//!   parses each at its point in the open. [`identity_list`] and [`mode_identities`] hash the machine-shaping ones.
//! - [`SessionInputs`]: the bytes the options name, as data. A read failure is data too, reported at its point in the
//!   open ([`inputs`]).
//! - [`Command`], [`Event`], [`Report`]: each command names its slot of the step; each printed line is an event.
//!   [`Status`], [`GuestDuration`], [`RunStop`], [`OpenError`] and [`Finish`] are the session's own.
//! - [`replay`]: the log keyed `(epoch, step)`: what a command is logged as ([`replay::entry_of`]), a live input's
//!   blob, and the player that gives the records back.
//! - [`open`]: [`Session::open`]'s build, and an image opener for each image platform, chosen by reading the image
//!   ([`open::platform`]). [`open::dct4`] reads an image into its identity, its board, the laid media and its
//!   landmarks; [`open::tiku`] lays a TIKU image raw on its NOR; `open::wd2` (feature `wd2`) names a WD2 core, an
//!   installer's pair or a die by its ROM and lays its board's boot slot. [`open::entry_only`] answers `ngfxe
//!   identify` with no machine.
//! - [`probes`]: the probes' options as the machine's configuration, and the report sections of the probes,
//!   `--watch-pc` and the outputs.
//! - [`surface`]: the user's surface ([`Session::panel`], [`Session::network`], [`Session::media`],
//!   [`Session::sounds`], [`Session::microphones`], [`Session::cameras`]), each read from the node that owns it, and
//!   the nodes' inspectors ([`Session::inspectors`], [`Session::inspect`]). [`snapshot`]: a snapshot file's format,
//!   schema and die. [`trace`]: an LST1 trace replayed on the machine's core.
//!
//! Host-free and `Send`: nothing here reads a clock, a file or the environment; paths are data.

extern crate alloc;

use ngfxe_emu_proto::api::{Command, Event, ReplayHeader, ReplayRecord, Report};
use ngfxe_emu_proto::options::SessionOptions;

pub(crate) mod accessory;
pub(crate) mod api;
mod command;
pub(crate) mod die_ids;
mod drivers;
pub mod dsp;
mod end;
pub(crate) mod identity;
pub mod inputs;
pub(crate) mod internet;
pub mod live;
pub(crate) mod made_before;
pub(crate) mod mailbox;
pub(crate) mod mms;
pub mod open;
pub mod probes;
pub(crate) mod relay;
pub mod replay;
pub(crate) mod restore;
mod screen;
mod session;
pub(crate) mod settings_then;
pub mod snapshot;
pub(crate) mod sounds;
pub mod surface;
pub(crate) mod sync;
pub mod trace;
pub(crate) mod upload;
mod xlat;

pub use api::{Apart, Finish, GuestDuration, OpenError, RunStop, Setting, Settings, Status, TakenBy};
pub use identity::{IdentityFacts, fold_mode, identity_list, mode_identities};
/// A board's DiskOnChip laid by its maker's own flash loader, for the factory (feature `upp-omap1`).
#[cfg(feature = "upp-omap1")]
pub use ngfxe_assembly::chip;
/// The operator's Sync service, as a computer at the phone has it for a while ([`Session::sync_service`]).
pub use ngfxe_assembly::config::SyncService;
/// The machine-behaviour numbers of a SoC line (its node crate's) and of a board: what the factory keys a die by and
/// the images name one by; and a die's translators' profile in the form its image brings. Re-exported from
/// `ngfxe-assembly`: hosts reach the machine only through the session.
pub use ngfxe_assembly::{behaviour, board_behaviour, board_goes_on, plain_profile};

/// The machine-behaviour number of the registered board `id` ([`board_behaviour`]): what an app holding only a board's
/// id judges a kept phone by. `None` for a board this build does not register or links no node crate for.
#[must_use]
pub fn behaviour_of_board(id: &str) -> Option<u32> {
    ngfxe_catalogue::CATALOGUE.board(id).and_then(board_behaviour)
}

/// Whether a phone of the registered board `id` kept under the machine-behaviour number `saved` goes on under today's
/// ([`board_goes_on`]); not for a board this build does not register.
#[must_use]
pub fn goes_on_board(id: &str, saved: u32) -> bool {
    ngfxe_catalogue::CATALOGUE
        .board(id)
        .is_some_and(|b| board_goes_on(b, saved))
}
pub use inputs::{CoverSuiteFiles, Input, InputError, InputWhy, SessionInputs, XlatSlot, XlatStore};
pub use live::LiveStatus;
/// Makes LLE mode's DSP translator on a second worker in the browser (feature `xlat-wasm`).
#[cfg(all(feature = "xlat-wasm", target_arch = "wasm32", target_os = "unknown"))]
pub use ngfxe_assembly::XlatMaker;
/// The service of the browser's second worker that runs a phone's DSP (feature `second-core`).
#[cfg(feature = "second-core")]
pub use ngfxe_assembly::second;
/// How a build takes the operator's settings over the air ([`Session::settings_ota`]), and the note it shows for them
/// ([`Session::settings_note`]).
pub use ngfxe_desc::content::{SettingsNote, SettingsOta};
/// A machine's translators carried to a later session of this process or worker ([`SessionInputs::xlat_caches`]).
pub use ngfxe_emu_core::XlatCaches;
/// The frontend's way to start a thread ([`SessionInputs::spawn`]).
pub use ngfxe_emu_core::build::{Job, Spawner};
/// The frontend's way to lend a line to a second worker ([`SessionInputs::line`]), and the line's two ends.
pub use ngfxe_emu_core::line;
/// A message the scripted PC on the FBUS cable received from the phone ([`Session::drain_fbus_received`]).
pub use ngfxe_emu_script::fbus::FbusReceived;
/// Re-exported from `ngfxe-emu-spec`: the late options' parsers ([`spec`]) and the C runtime's number syntax as MSVC
/// reads it ([`cnum`]).
pub use ngfxe_emu_spec::{cnum, spec};
pub use session::{AUDIO_RATE, Frame, Session, snap_path};
/// A built-in sound's answer checked against the SHA-256 the machine named, as the session checks a frontend's
/// (`Command::SoundAnswer`): the content to give the machine (`PhoneIo::sound_supply`), for a tool that runs the machine
/// out of its session (`Session::into_assembled`).
pub use sounds::content as sound_content;
pub use surface::Inspector;

/// The machine-behaviour number of the reference boards (the UPP node's): what a reader with no board in hand judges
/// by. A machine's own number is its node kind's ([`board_behaviour`]).
pub const MACHINE_BEHAVIOUR: u32 = ngfxe_assembly::BEHAVIOUR_OF_RECORD;

// Every type a session thread or a worker takes or gives is `Send` and `Sync`. `Session: Send` is asserted in
// `session.rs`. The inputs natively only: on wasm32 the translators they may carry hold the engine's handles in the
// worker's one thread (`ngfxe_emu_core::xlat`), and the inputs are made and used there.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn send_sync<T: Send + Sync>() {}
    send_sync::<SessionInputs>();
};
const _: () = {
    const fn send_sync<T: Send + Sync>() {}
    send_sync::<SessionOptions>();
    send_sync::<Command>();
    send_sync::<Event>();
    send_sync::<Status>();
    send_sync::<Report>();
    send_sync::<RunStop>();
    send_sync::<OpenError>();
    send_sync::<Finish>();
    send_sync::<ReplayHeader>();
    send_sync::<ReplayRecord>();
    send_sync::<FbusReceived>();
};
