// SPDX-License-Identifier: MPL-2.0

//! The down-counter the MPU timers and the watchdog share: `LOAD_TIM` taken at a start and, reloading, at each zero;
//! one count every `2^shift` clocks; the zero passed `LOAD_TIM + 1` counts after the value was taken \[C:doc:
//! SPRU682A §1 and §2.1, the same formula\]. Held in closed form: the count at an epoch and the epoch's time.
//!
//! The clock moves the count, so a start while it stands leaves the count as it was, and `LOAD_TIM` is taken when the
//! clock comes \[S: TI says only that a timer needs its clock; C:fw: the 7710's `epower.dll` starts timer 3 at each
//! idle and waits until it reads 0, also in the half second of switching off in which no driver asks for the timers'
//! clock any more\].

use ngfxe_emu_core::{ClockDomain, Time};

use super::since::SinceTwo;

/// A down-counter.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct Down {
    /// The clock, `None` while it stands: the clock manager's, which the node gives again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// A count is `2^shift` clocks.
    #[state]
    pub shift: u8,
    /// Whether a zero reloads it.
    #[state]
    pub reloads: bool,
    /// The value a start and a reload take.
    #[state]
    pub load: u32,
    /// The count at the epoch, or of a counter that stands.
    #[state]
    pub at_epoch: u32,
    /// The master time the running count is reckoned from.
    #[state]
    pub epoch: u64,
    /// Whether it counts: started, and a single run not yet at its end.
    #[state]
    pub counting: bool,
    /// Whether the last start found the clock standing: `LOAD_TIM` is still to be taken. Version 1 of the sections took
    /// it at once, so none waits there.
    #[state]
    waits: SinceTwo<bool>,
}

impl Down {
    /// A counter that has not started, `load` in its load register and its count.
    pub(super) const fn new(load: u32, shift: u8) -> Down {
        Down {
            clock: None,
            shift,
            reloads: false,
            load,
            at_epoch: load,
            epoch: 0,
            counting: false,
            waits: SinceTwo(false),
        }
    }

    /// The clock while the count moves.
    fn runs(&self) -> Option<ClockDomain> {
        self.clock.filter(|_| self.counting)
    }

    /// The counts since the epoch by `t`.
    fn counts_by(&self, t: Time) -> u64 {
        self.runs().map_or(0, |c| c.edges_by(Time(self.epoch), t) >> self.shift)
    }

    /// The count at `t`, every zero before it caught up.
    #[must_use]
    pub fn count_at(&self, t: Time) -> u32 {
        self.at_epoch
            .saturating_sub(self.counts_by(t).min(u64::from(u32::MAX)) as u32)
    }

    /// The count at `t`, `None` where it passed a zero by then that is not caught up.
    #[inline]
    #[must_use]
    pub fn count_before_zero(&self, t: Time) -> Option<u32> {
        let k = self.counts_by(t);
        (k <= u64::from(self.at_epoch)).then(|| self.at_epoch - k as u32)
    }

    /// When it next passes zero: one count after reaching it.
    #[must_use]
    pub fn zero_time(&self) -> Time {
        self.runs().map_or(Time::NEVER, |c| {
            c.edge_time(Time(self.epoch), (u64::from(self.at_epoch) + 1) << self.shift)
        })
    }

    /// The zeros it passed by `t` and not yet counted.
    pub(super) fn catch_up(&mut self, t: Time) -> u64 {
        let Some(c) = self.runs() else { return 0 };
        let k = self.counts_by(t);
        let first = u64::from(self.at_epoch) + 1;
        if k < first {
            return 0;
        }
        if !self.reloads {
            self.counting = false;
            self.at_epoch = 0;
            return 1;
        }
        let period = u64::from(self.load) + 1;
        let more = (k - first) / period;
        self.epoch = c.edge_time(Time(self.epoch), (first + more * period) << self.shift).0;
        self.at_epoch = self.load;
        more + 1
    }

    /// The count at `t` made the epoch's, its prescaler begun again: what changes next acts from there.
    pub(super) fn rebase(&mut self, t: Time) {
        self.at_epoch = self.count_at(t);
        self.epoch = t.0;
    }

    /// A start at `t`: `LOAD_TIM` taken and the count running from there, or once the clock comes ([`Down::take`]).
    pub(super) fn start(&mut self, t: Time) {
        self.counting = true;
        self.waits.0 = self.clock.is_none();
        if !self.waits.0 {
            self.at_epoch = self.load;
            self.epoch = t.0;
        }
    }

    /// After the clock changed at `t`: a start that waits for it acts now, unless the counter was stopped meanwhile.
    pub(super) fn take(&mut self, t: Time) {
        if self.clock.is_some() && core::mem::take(&mut self.waits.0) && self.counting {
            self.start(t);
        }
    }
}
