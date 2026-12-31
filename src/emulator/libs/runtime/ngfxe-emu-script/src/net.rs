// SPDX-License-Identifier: MPL-2.0

//! The network's host script (item 17's network cadence): `--sms-in`, `--call-in`, `--hangup`, `--settings-in`,
//! `--service-in`, `--broadcast-in`, `--port-in`, `--smart-in`, `--flash-in`, `--position-in`, `--time-in`, and the
//! session's commands of the same kinds, which enter the same script at the pump's next point.
//!
//! The events come parsed (`SessionOptions.net.host`; `ngfxe-args` checks the grammar and the cap of 16) and live in
//! the network model once added (its state section carries `host_through`, the step the script was last pumped at).
//! This driver owns the pump's cadence and the step a session command lands at, through the [`NetworkHost`] port.
//!
//! # Where the runner calls it
//!
//! | When | Call |
//! |---|---|
//! | the build: `SessionOptions.net.host` | none: the assembly adds the events as it builds the network |
//! | item 17's network cadence: every 4,096 steps, never while off | none: the session pumps the world on each node whose radio camps on one |
//! | a session command (`SmsIn`, `CallIn`, `Hangup`, `SettingsIn`, `ServiceIn`, `BroadcastIn`, `PortIn`, `SmartIn`, `FlashIn`, `PositionIn`, `TimeIn`) | [`command`]: the event at [`next_pump`], the step its replay record is keyed by |

use ngfxe_emu_proto::options::{NetHost, NetHostEvent};

/// The pump's period in steps: it runs where `(steps & 0xFFF) == 0`.
pub const PUMP: u64 = 4096;

/// The network model's host side, as the session reaches it.
pub trait NetworkHost {
    /// Adds an event to the network's script (fired in step order, equal steps in the order added); false when the
    /// script is full.
    fn add(&mut self, event: &NetHostEvent) -> bool;
}

/// The first pump point (a multiple of [`PUMP`]) at or after `step`: where an event for `step` fires.
#[must_use]
pub const fn next_pump(step: u64) -> u64 {
    match step.checked_add(PUMP - 1) {
        Some(v) => v & !(PUMP - 1),
        None => !(PUMP - 1),
    }
}

/// Adds a session command given at the stop point whose step count is `steps`: the event fires at
/// [`next_pump`]`(steps + 1)`, as its scripted twin would. Returns that step, which keys the command's replay record,
/// or `None` when the network's script is full.
pub fn command(net: &mut dyn NetworkHost, what: &NetHost, steps: u64) -> Option<u64> {
    let at = next_pump(steps.saturating_add(1));
    net.add(&NetHostEvent { at, what: what.clone() }).then_some(at)
}
