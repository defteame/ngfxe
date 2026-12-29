// SPDX-License-Identifier: MPL-2.0

//! The telephone of a phone whose power key switches that alone. The rest of such a phone starts with its battery and
//! leaves the telephone off, so a person holds the key once more. At a start from switched off the driver holds it for
//! them, when and as long as the board says ([`Session::telephone_start`](ngfxe_emu_session::Session::telephone_start)):
//! like every other phone, this one is then on.
//!
//! - The press is a command of the session's, in the replay log as a person's is. It is no person's key all the same: a
//!   fast start goes on, and a reset soon after it is one nobody asked for. It is the machine's alone, so nothing a
//!   page does with its own keys (a lid moved, the window left) lets it go.
//! - Until the modem says that the telephone is on, the status says nothing of it, where the modem alone would say that
//!   it is off: it starts. After [`GIVEN_UP_MS`] the status says what the modem does.
//! - A person's own press of the key comes before it, and a snapshot loaded ends it.

use ngfxe_app_proto::status::PhoneStatus;

/// When the status no longer waits for the telephone, milliseconds of machine time: the 9500's is on after 46 s.
const GIVEN_UP_MS: u64 = 60_000;

/// The start of a phone's telephone: the press that switches it on, and how far it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SwitchOn {
    /// The power key, by its place in the board's key set.
    key: u16,
    /// When it goes down and when it comes up, machine milliseconds.
    down_at: u64,
    up_at: u64,
    /// When the telephone's display is at rest.
    ready_at: u64,
    /// The key is down.
    down: bool,
}

/// What the driver does with the key now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Edge {
    /// The key.
    pub(super) key: u16,
    /// It goes down, or up.
    pub(super) down: bool,
}

impl SwitchOn {
    /// The press of `key`, down after `after` milliseconds of machine time and held for `hold`; the telephone's display
    /// is at rest at `ready`.
    pub(super) fn new(key: u16, (after, hold): (u32, u32), ready: u32) -> SwitchOn {
        SwitchOn {
            key,
            down_at: after.into(),
            up_at: u64::from(after) + u64::from(hold),
            ready_at: ready.into(),
            down: false,
        }
    }

    /// The key it presses.
    pub(super) const fn key(&self) -> u16 {
        self.key
    }

    /// The key's edge due at machine millisecond `now`.
    pub(super) fn edge(&mut self, now: u64) -> Option<Edge> {
        let down = (self.down_at..self.up_at).contains(&now);
        (down != self.down).then(|| {
            self.down = down;
            Edge { key: self.key, down }
        })
    }

    /// Puts the start into the status `st` (its time, telephone and `drawn` as they are now). Whether it goes on.
    pub(super) fn say(&self, st: &mut PhoneStatus) -> bool {
        let now = st.guest_ms;
        if st.telephone != Some(true) {
            if now >= GIVEN_UP_MS {
                return false;
            }
            st.telephone = None;
        }
        let on = self.down || now < self.ready_at || !st.drawn;
        if on {
            let share = now.saturating_mul(1000) / self.ready_at.max(1);
            st.starting = Some(u16::try_from(share.min(1000)).unwrap_or(1000));
        }
        on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 9500's.
    fn start() -> SwitchOn {
        SwitchOn::new(3, (5_000, 3_000), 65_000)
    }

    #[test]
    fn the_key_goes_down_and_up_once_at_its_times() {
        let mut s = start();
        let edges: Vec<(u64, bool)> = (0..70_000)
            .step_by(4)
            .filter_map(|now| s.edge(now).map(|e| (now, e.down)))
            .collect();
        assert_eq!(edges, [(5_000, true), (8_000, false)]);
        // a slice longer than what is left of it still lets the key go
        let mut s = start();
        assert_eq!(s.edge(5_300), Some(Edge { key: 3, down: true }));
        assert_eq!(s.edge(9_000), Some(Edge { key: 3, down: false }));
    }

    /// The status at `guest_ms`, the modem saying `telephone`: whether the start goes on, and what the page is told.
    fn said(guest_ms: u64, telephone: Option<bool>, drawn: bool) -> (bool, Option<bool>, Option<u16>) {
        let mut st = PhoneStatus {
            guest_ms,
            telephone,
            drawn,
            ..PhoneStatus::default()
        };
        let on = start().say(&mut st);
        (on, st.telephone, st.starting)
    }

    #[test]
    fn a_start_says_how_far_it_is_until_the_telephone_is_at_rest() {
        assert_eq!(said(0, None, false), (true, None, Some(0)));
        assert_eq!(
            said(17_550, Some(false), false),
            (true, None, Some(270)),
            "not off: it starts"
        );
        assert_eq!(said(46_000, Some(true), false), (true, Some(true), Some(707)));
        assert_eq!(said(64_999, Some(true), true), (true, Some(true), Some(999)));
        assert_eq!(said(65_000, Some(true), true), (false, Some(true), None));
        assert_eq!(
            said(80_000, Some(true), false),
            (true, Some(true), Some(1000)),
            "nothing seen yet"
        );
    }

    #[test]
    fn a_telephone_that_stays_off_is_off() {
        assert_eq!(said(59_999, Some(false), true), (true, None, Some(923)));
        assert_eq!(said(60_000, Some(false), true), (false, Some(false), None));
        assert_eq!(said(60_000, None, true), (false, None, None));
    }
}
