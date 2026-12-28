// SPDX-License-Identifier: MPL-2.0

//! The session's own API types: what a frontend reads ([`Status`]), why `run` returned ([`RunStop`]), why `open`
//! refused ([`OpenError`]) and what `finish` leaves ([`Finish`]). They are never kept or sent. The commands, events and
//! report a frontend sends and drains are the protocol's (`ngfxe-emu-proto`'s `api`).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::surface::MediaHandle;
use ngfxe_emu_proto::api::Report;
use ngfxe_emu_proto::common::{Lights, MediaSlot, RtcState};
use ngfxe_emu_proto::payload::{
    BatteryStatus, CallState, ExitKind, InputKind, NetworkStatus, Plugs, PowerState, RunEnd,
};

/// Why `open` refused: the first check that fails, in the open's fixed order, with the run's text. Defined in
/// `ngfxe-emu-spec`, whose option parsers return it too.
pub use ngfxe_emu_spec::{Apart, OpenError, Setting, Settings, TakenBy};

/// The session's state at a glance: lights, vibra, battery, network, call, power, machine time.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Status {
    /// The step count.
    pub steps: u64,
    /// Guest time, microseconds.
    pub guest_us: u64,
    /// The replay epoch: 0 from the start, one more after each load.
    pub epoch: u32,
    /// Power.
    pub power: PowerState,
    /// Lights.
    pub lights: Lights,
    /// The vibra runs.
    pub vibra: bool,
    /// The battery.
    pub battery: BatteryStatus,
    /// What is plugged in.
    pub plugs: Plugs,
    /// The network.
    pub network: NetworkStatus,
    /// The call.
    pub call: CallState,
    /// Guest time is stopped.
    pub paused: bool,
    /// Why the session is broken (a load refused and its undo failed), if it is.
    pub broken: Option<String>,
}

/// How much guest time a `run` may take. The budget is an entry of the machine's horizon, so plain batches, the sleep
/// skip and the switched-off jump all stop exactly at it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GuestDuration {
    /// This many steps (a CLI run's `--steps`).
    Steps(u64),
    /// This much guest time in microseconds, converted at the board's step clock (a paced frontend's slice).
    Micros(u64),
}

/// Why `run` returned. Every stop is at the top of a step, where commands apply and a snapshot taken equals a run's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunStop {
    /// The budget passed.
    Budget,
    /// Guest time is paused ([`Command::Pause`](ngfxe_emu_proto::api::Command::Pause)): nothing ran.
    Paused,
    /// The phone is off and nothing scripted can switch it on: an interactive session waits for the power key or the
    /// charger (a CLI session ends instead, [`RunEnd::NothingWakes`]).
    Off,
    /// A model needs an input ([`Event::Need`](ngfxe_emu_proto::api::Event::Need)); answer with
    /// [`Command::Supply`](ngfxe_emu_proto::api::Command::Supply).
    Need(InputKind),
    /// The run is over; `finish` the session.
    Ended(RunEnd),
    /// A load was refused and its undo failed: the session must not run; `finish` it (nothing is written back).
    Broken(String),
}

/// What a finished session leaves.
#[derive(Clone)]
pub struct Finish {
    /// The media to keep, each under its slot (the die `--nor-out` writes, a kept phone's slots). Each is a handle read
    /// on demand: a copy of the medium as the session ended, a DiskOnChip's its file (`ngfxe_card::disk`).
    pub media: Vec<(MediaSlot, MediaHandle)>,
    /// The RTC to keep (`--rtc`).
    pub rtc: Option<RtcState>,
    /// What is on the SIM card ([`Session::sim_card`](crate::Session::sim_card)), where that is not what a new card
    /// holds.
    pub sim: Option<Vec<u8>>,
    /// The memory card as its file ([`Session::memory_card`](crate::Session::memory_card)), where one was in.
    pub card: Option<Vec<u8>>,
    /// The report.
    pub report: Report,
    /// The exit.
    pub exit: ExitKind,
    /// Why the session was broken, if it was: then no kept media, RTC or replay writes happen.
    pub broken: Option<String>,
}

impl core::fmt::Debug for Finish {
    /// Each medium by its slot and its length (a handle shows no bytes).
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let media: Vec<(&str, u64)> = self.media.iter().map(|(slot, m)| (slot.0.as_str(), m.len())).collect();
        f.debug_struct("Finish")
            .field("media", &media)
            .field("rtc", &self.rtc)
            .field("sim", &self.sim.as_ref().map(Vec::len))
            .field("card", &self.card.as_ref().map(Vec::len))
            .field("report", &self.report)
            .field("exit", &self.exit)
            .field("broken", &self.broken)
            .finish()
    }
}
