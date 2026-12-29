// SPDX-License-Identifier: MPL-2.0

//! The app's *Switch on or off*: when the driver presses the power key, and for how long. A phone that is off (switched
//! off with its own key, in the same session) is switched on by a press as long as its board holds the key at a start
//! (`ngfxe_desc::Keypad::start_hold_ms`, which the driver reads through the session), [`hold_ms::POWER`] at least. A
//! phone that is on is switched off by a press as long as its board says (`ngfxe_desc::Keypad::off_hold_ms`). In the
//! first seconds after a start the start's own hold may still hold the key, and a press then would only let it up: the
//! press is given once that hold has let go, after the gap the firmware needs between a key's release and its next
//! press ([`MIN_GAP_MS`]), as a person's press then would be. A phone still starting takes no press to switch off (the
//! 8310 pressed two seconds into its start stays on, \[C:run\]): its start's own release is the earliest a press
//! counts.

use crate::command::hold_ms;
use crate::input::MIN_GAP_MS;

/// How the power key is pressed: from machine millisecond `at`, for `ms`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PowerPress {
    /// When the press begins, machine milliseconds.
    pub at: u64,
    /// How long it holds.
    pub ms: u64,
}

/// How long a phone's board holds the power key, ms.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PowerHolds {
    /// To switch on.
    pub start: u64,
    /// To switch off.
    pub off: u64,
}

/// The press for a phone that is on (`on`) or off, asked at machine millisecond `now`; `held_until`, while the start's
/// own hold still holds the key, when it lets go.
#[must_use]
pub fn power_press(on: bool, now: u64, board: PowerHolds, held_until: Option<u64>) -> PowerPress {
    if !on {
        return PowerPress {
            at: now,
            ms: hold_ms::POWER.max(board.start),
        };
    }
    let at = match held_until {
        Some(until) if until > now => until + MIN_GAP_MS,
        _ => now,
    };
    PowerPress { at, ms: board.off }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board that starts as long as this and is switched off as nearly every phone.
    fn starts(start: u64) -> PowerHolds {
        PowerHolds { start, off: 1_500 }
    }

    /// A phone switched off with its own key and on again: as long as its board holds the key at a start, 1.5 s at least.
    #[test]
    fn a_phone_off_is_pressed_as_long_as_its_board_starts() {
        // the 8310's board: eight seconds
        assert_eq!(
            power_press(false, 60_000, starts(8_000), None),
            PowerPress { at: 60_000, ms: 8_000 }
        );
        // a board of a second: the app's own 1.5 s
        assert_eq!(power_press(false, 60_000, starts(1_000), None).ms, hold_ms::POWER);
        // the 7710's, held longer to switch off: not to switch on
        let list = PowerHolds {
            start: 1_000,
            off: 4_000,
        };
        assert_eq!(power_press(false, 60_000, list, None).ms, hold_ms::POWER);
        assert_eq!(power_press(true, 60_000, list, None).ms, 4_000);
    }

    /// A phone on is pressed as long as its board switches off, whatever its start; in the start's own hold, once that
    /// hold has let go.
    #[test]
    fn a_phone_on_is_switched_off_after_the_starts_own_hold() {
        let plain = PowerPress { at: 60_000, ms: 1_500 };
        assert_eq!(power_press(true, 60_000, starts(8_000), None), plain);
        assert_eq!(
            power_press(true, 60_000, starts(1_000), Some(60_000)),
            plain,
            "its hold over"
        );
        // the 8310 two seconds after its start, its hold until the eighth
        assert_eq!(
            power_press(true, 2_000, starts(8_000), Some(8_000)),
            PowerPress {
                at: 8_000 + MIN_GAP_MS,
                ms: 1_500
            }
        );
        // a board of a second, half a second in
        assert_eq!(
            power_press(true, 500, starts(1_000), Some(1_000)).at,
            1_000 + MIN_GAP_MS
        );
    }
}
