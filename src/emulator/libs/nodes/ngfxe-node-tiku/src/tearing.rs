// SPDX-License-Identifier: MPL-2.0

//! The panel's tearing line as an interrupt: a pulse a panel frame, which the display driver starts a refresh from when
//! it wants it in step with the panel.
//!
//! \[C:fw: 05.50's display driver (`0x95E88`) starts a plain refresh at once; asked for one in step, it keeps the
//! copy's address and length, gives GPIO21 its interrupt function, enables interrupt id `0x4BA` (`0x95E56`) and starts
//! the copy in that interrupt's handler (`0x95E32`). With no pulse its timer gives up after six ticks, "LCD DMA
//! TIMEOUT!!!" in the trace\] \[C:run: the camera's viewfinder asks for its pictures so; nothing before it does\].
//!
//! The pulses are the panel's own, [`PER_SECOND`] of them at whole turns of the node's time while the panel's tearing
//! line is on ([`ngfxe_part_display::Lcd::tearing`]). Only a pulse the firmware waits for is made, so a phone that
//! never asks has none. The line's level at the pin does not pulse (known-limitations row
//! `ngfxe-part-display::lcd.te`).

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

/// The pulse's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a chosen rate; made only while the firmware waits for one
    Fidelity {
        device: "tearing",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The panel's frames a second \[S: the controller's frame rate is not read\].
const PER_SECOND: u64 = 60;

/// The section's version.
const STATE_VERSION: u32 = 1;
/// The section (`tiku.tearing`).
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tearing", STATE_VERSION);

/// No pulse due.
const NEVER: u64 = u64::MAX;

/// When the next pulse the firmware waits for comes.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub(crate) struct Tearing {
    /// Its node tick; [`NEVER`] while the firmware waits for none.
    #[state]
    next: u64,
    /// Pulses made.
    #[state]
    pub(crate) n: u64,
}

impl Default for Tearing {
    fn default() -> Self {
        Tearing { next: NEVER, n: 0 }
    }
}

impl Tearing {
    /// The node tick of the next pulse.
    pub(crate) const fn due(&self) -> u64 {
        self.next
    }

    /// Takes the pulses to `now` at `hz` node ticks a second, the firmware waiting for one or not; whether one comes
    /// now.
    pub(crate) const fn advance(&mut self, waited: bool, now: u64, hz: u64) -> bool {
        let turn = hz / PER_SECOND;
        if !waited {
            self.next = NEVER;
            return false;
        }
        let pulse = self.next <= now;
        if pulse {
            self.n = self.n.wrapping_add(1);
        }
        if pulse || self.next == NEVER {
            self.next = (now / turn + 1) * turn;
        }
        pulse
    }
}

#[cfg(test)]
mod tests {
    use super::{NEVER, Tearing};

    #[test]
    fn a_pulse_comes_at_the_panel_s_next_turn_while_it_is_waited_for() {
        let (mut t, hz) = (Tearing::default(), 6000);
        assert!(!t.advance(false, 50, hz) && t.due() == NEVER);
        // asked for between two turns of 100: the next one
        assert!(!t.advance(true, 250, hz) && t.due() == 300);
        assert!(!t.advance(true, 299, hz));
        assert!(t.advance(true, 300, hz) && t.due() == 400);
        // no longer waited for, then asked again at a turn: the one after
        assert!(!t.advance(false, 310, hz) && t.due() == NEVER);
        assert!(!t.advance(true, 500, hz) && t.due() == 600);
        assert_eq!(t.n, 1);
    }
}
