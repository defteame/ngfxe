// SPDX-License-Identifier: MPL-2.0

//! Commands a flag gives the session at a step it names (`--plug`, `--unplug`, `--mms-in`, `--mail-in`, `--sync-in`): a
//! slice ends at each one's step exactly, so a run is the same each time, and each is given at that stop.

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_session::Session;

/// The commands still to give, by step; at one step, in the order given.
#[derive(Debug)]
pub(crate) struct Due(Vec<(u64, Command)>);

impl Due {
    /// The commands, each with its step, ordered by step (a stable sort: at one step, the order given).
    pub(crate) fn new(mut due: Vec<(u64, Command)>) -> Due {
        due.sort_by_key(|(at, _)| *at);
        Due(due)
    }

    /// The step the next command is given at, after `now` (a slice ends there).
    pub(crate) fn next(&self, now: u64) -> Option<u64> {
        self.0.iter().map(|(at, _)| *at).find(|&at| at > now)
    }

    /// The commands due by now, given to the session.
    pub(crate) fn give(&mut self, s: &mut Session) {
        let now = s.steps();
        while self.0.first().is_some_and(|(at, _)| *at <= now) {
            let (_, c) = self.0.remove(0);
            s.command(c);
        }
    }

    /// The commands still to give, in order.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> &[(u64, Command)] {
        &self.0
    }
}
