// SPDX-License-Identifier: MPL-2.0

//! How *Export phone instance* and a duplicate wait for the keeper, one rule for both hosts: what the keeper was given
//! before (a snapshot or screenshot just taken, the running phone's state) is written before the folder is read. The
//! wait lasts while the keeper makes progress (a live source's kept media can leave a backlog of many small files) and
//! gives up when it has written nothing for [`STALL_MS`] or has not caught up in [`CAP_MS`]; Export (or the duplicate)
//! then reports why and makes nothing, never a copy missing what was asked for before. `[C:run]` The longest catch-up
//! seen: 549 ms with a phone at full speed writing its log alongside, 1.3 s on one CPU beside three busy threads;
//! [`CAP_MS`] is twenty times that.

/// How long the keeper may write nothing before Export gives up on it, ms.
pub(crate) const STALL_MS: u64 = 5_000;
/// The longest Export waits for a keeper that keeps writing, ms.
pub(crate) const CAP_MS: u64 = 30_000;

/// What a look at the keeper finds ([`Wait::look`]).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Look {
    /// Everything given before the wait is written.
    CaughtUp,
    /// Still writing: look again.
    Writing,
    /// Nothing written for [`STALL_MS`]: given up.
    Stalled,
    /// Not caught up in [`CAP_MS`]: given up.
    Capped,
}

/// A wait for the keeper: when it began, the jobs written when it last saw progress and when that was.
#[derive(Debug)]
pub(crate) struct Wait {
    begun: u64,
    done: u64,
    moved: u64,
}

impl Wait {
    /// A wait begun at `now` (ms, the host's clock), the keeper having written `done` jobs.
    pub(crate) fn new(now: u64, done: u64) -> Wait {
        Wait {
            begun: now,
            done,
            moved: now,
        }
    }

    /// One look at `now` (ms, the same clock): `done`, the jobs the keeper has written; `caught_up`, whether everything
    /// given before the wait is.
    pub(crate) fn look(&mut self, now: u64, done: u64, caught_up: bool) -> Look {
        if caught_up {
            return Look::CaughtUp;
        }
        if done > self.done {
            self.done = done;
            self.moved = now;
        }
        if now.saturating_sub(self.moved) >= STALL_MS {
            return Look::Stalled;
        }
        if now.saturating_sub(self.begun) >= CAP_MS {
            return Look::Capped;
        }
        Look::Writing
    }
}

/// What a wait given up ([`Look::Stalled`], [`Look::Capped`]) did not do; none for any other look.
pub(crate) fn late(l: Look) -> Option<String> {
    match l {
        Look::Stalled => Some(format!(
            "keeping the phone's last changes did not answer in {} s",
            STALL_MS / 1_000
        )),
        Look::Capped => Some(format!(
            "keeping the phone's last changes did not end in {} s",
            CAP_MS / 1_000
        )),
        Look::CaughtUp | Look::Writing => None,
    }
}

/// Export's words for a wait given up ([`late`]), as an error; none for any other look.
pub(crate) fn given_up(l: Look) -> Option<String> {
    late(l).map(|w| format!("Export: {w}: nothing exported"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keeper_caught_up_ends_the_wait_whenever() {
        let mut w = Wait::new(1_000, 7);
        assert_eq!(w.look(1_000, 7, true), Look::CaughtUp);
        // even past both limits: caught up is caught up
        assert_eq!(w.look(1_000 + 30_000 + 5_000, 7, true), Look::CaughtUp);
        // and a wait that goes on is no give-up: no words of one
        assert_eq!(given_up(Look::CaughtUp), None);
        assert_eq!(given_up(Look::Writing), None);
        assert_eq!(late(Look::Writing), None);
    }

    #[test]
    fn a_keeper_that_writes_nothing_for_5_s_is_given_up() {
        let mut w = Wait::new(0, 3);
        assert_eq!(w.look(4_999, 3, false), Look::Writing);
        assert_eq!(w.look(5_000, 3, false), Look::Stalled);
        assert_eq!(
            given_up(Look::Stalled).as_deref(),
            Some("Export: keeping the phone's last changes did not answer in 5 s: nothing exported")
        );
        // the same words of the keeper whoever waited: a duplicate says them in its own
        assert_eq!(
            late(Look::Stalled).as_deref(),
            Some("keeping the phone's last changes did not answer in 5 s")
        );
    }

    #[test]
    fn a_keeper_that_writes_is_waited_for_quietly_and_given_up_at_30_s() {
        let mut w = Wait::new(0, 0);
        let mut t = 0;
        let mut done = 0;
        // a job written every second: never a stall, and nothing said while it writes
        let last = loop {
            t += 1_000;
            done += 1;
            match w.look(t, done, false) {
                Look::Writing => {}
                l => break l,
            }
        };
        assert_eq!(last, Look::Capped);
        assert_eq!(t, 30_000);
        assert_eq!(
            given_up(Look::Capped).as_deref(),
            Some("Export: keeping the phone's last changes did not end in 30 s: nothing exported")
        );
    }

    #[test]
    fn progress_restarts_the_stall_and_a_later_stall_still_gives_up() {
        let mut w = Wait::new(0, 0);
        assert_eq!(w.look(4_000, 0, false), Look::Writing);
        // a job written at 4.5 s: the stall counts from then
        assert_eq!(w.look(4_500, 1, false), Look::Writing);
        assert_eq!(w.look(9_000, 1, false), Look::Writing);
        assert_eq!(w.look(9_500, 1, false), Look::Stalled);
    }
}
