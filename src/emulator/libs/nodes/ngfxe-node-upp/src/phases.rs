// SPDX-License-Identifier: MPL-2.0

//! Quiet device phases inside a run (`docs/architecture/machine.md#where-it-lives`): the DSP-only batch's run goes on
//! past a device phase only the CTSI is due at (in a call, mostly the sleep clock's 32 kHz edge, about every 800 steps
//! \[C: the runs' census\]) when that phase will move nothing, instead of ending there.
//!
//! At the run's start (`UppNode::ahead_horizon`), where the next due is one the CTSI-only phase would serve
//! (`Fab::ctsi_only_phase`), up to `MAX` phases are predicted quiet (`ngfxe_ip_upp::ctsi::Ctsi::quiet_ticks`), and the
//! run's horizon is the first due not predicted quiet. When the run crosses a predicted phase's step
//! (`Fab::cross_step`, `Fab::take_phases`), the node's time moves to the due and the device phase runs there as the
//! batch's step end runs it.
//!
//! Exact by construction \[D\]:
//! 1. The prediction is `Ctsi::tick`'s own rule, so the phase moves nothing another model or an agent reads, provided
//!    nothing changes what the tick reads, or the others' due, between the prediction and the phase. Within a run only
//!    the DSP's accesses can. An event ends the run in its step, before any predicted due. Of the quiet accesses
//!    (`crate::quiet`), only the timing engine's registers reach what a tick reads, and the phases are predicted again
//!    after one (`Fab::phases_hold`). Where they no longer hold, or the access moved the others' due, it counts as an
//!    event and the run is cut at its step's end.
//! 2. The phase keeps the batch's order against the DSP's work. A pure bundle run past the due reads nothing the phase
//!    writes (the DSP's memory and registers) and writes nothing it reads (the CTSI's state, the time); every bundle
//!    that reaches the I/O space is held to its step's edge (`docs/architecture/machine.md#the-rule`), so it runs after
//!    the crossing has taken every phase due before it.
//! 3. What the batch does between two runs at such a step end is a no-op for a quiet phase. The DSP's inputs (the
//!    CTSI's requests, the MCU's lines and clock, the system select, the window bits, the engine's outputs) are as they
//!    were, so their sampling, the gated MCU's wake, the delivery and the tail find what they found; the I-bit
//!    observer, the poll detector's sleep and the count are the crossing's (`crate::dsp_batch`).
//!
//! A phase taken that was not the predicted one is an invariant failure. Not state; a run-time switch
//! (`UppNode::set_quiet_phases`, on as built). HLE mode, the general step and the MCU-awake batches are untouched,
//! but for the unit's own phase (below).
//!
//! The MCU's translated runs (`crate::mcu_xlat`) go past the same phases, each taken when the run lands
//! (`Fab::next_phase_by`), and, where none is predicted, past the screen refresh's units (`Fab::predict_lcd`)
//! \[C:run: in the games, BRAIN's phase followed 37–50 % of the runs that used their whole budget\]. Exact \[D\]: a
//! unit reads one byte of memory that no write of the run reaches (the run's TLB write entries for those pages are
//! refused, so such a store leaves at its side exit before it writes). It writes the UIF's data register, which the
//! MCU does not read inside a run (an MMIO access is a side exit), raises, prints or traces nothing and moves none of
//! the CTSI's outputs; a run never writes the API RAM's cursors, so the DSP's inputs are as they were. The landing
//! checks each unit (`Fab::lcd_unit_held`).
//!
//! In or out of a run, a unit's device phase ticks BRAIN alone (`Fab::lcd_only_phase`, under the same switch): the
//! whole phase, with every other model asked, was most of what a game that waits for its picture cost \[C:run: 13.8
//! million phases in 520 million steps of the 6610i's Bounce, 9.1 million with the MCU waiting\].

use crate::fabric::Fab;

/// The most CTSI-only phases a run may go past.
pub(crate) const MAX: usize = 8;

/// The most screen refresh units an MCU run may go past; also the size of the predicted dues.
pub(crate) const MAX_LCD: usize = 32;

/// The quiet phases a run may go past ([`crate::fabric::Fab::qp`]). Not state.
pub(crate) struct QuietPhases {
    /// The switch (`UppNode::set_quiet_phases`): on as built.
    pub(crate) on: bool,
    /// The dues predicted quiet, ascending; `dues[next..n]` are still to take (at most [`MAX`] CTSI-only phases).
    dues: [u64; MAX_LCD],
    n: usize,
    next: usize,
    /// The first due not predicted quiet: the run's horizon is before it (0: nothing armed).
    until: u64,
    /// Whether the armed phases are the screen refresh's units (an MCU run, `Fab::arm_mcu_phases`); `src` is
    /// `[lo, hi)`, the memory they read, which the run must not write.
    pub(crate) lcd: bool,
    pub(crate) src: (u32, u32),
    /// The back-off after an access that moved the others' due cut a run (the transmit FIFO, written a word at a
    /// time, moves its due at each word): `skip` runs left unarmed, and the next back-off (doubling up to 63 runs,
    /// halved by each phase taken).
    skip: u32,
    backoff: u32,
    /// The counts.
    pub(crate) stats: PhaseStats,
}

/// What the quiet phases did (not state).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseStats {
    /// Runs whose horizon went past one or more predicted phases.
    pub armed: u64,
    /// Phases predicted quiet.
    pub predicted: u64,
    /// Phases taken inside a run, at their crossing.
    pub taken: u64,
    /// Quiet accesses of the timing engine's registers after which the phases were predicted again.
    pub again: u64,
    /// Quiet accesses counted as an event (the prediction no longer held).
    pub cut: u64,
    /// Phases taken inside a run that were not the predicted quiet one (an invariant: always 0).
    pub missed: u64,
    /// MCU runs whose horizon went past the screen refresh's units.
    pub lcd_armed: u64,
    /// Those units predicted.
    pub lcd_units: u64,
    /// The screen refresh's units taken alone, in or out of a run (`Fab::lcd_only_phase`).
    pub lcd_alone: u64,
}

impl Default for QuietPhases {
    fn default() -> Self {
        QuietPhases {
            on: true,
            dues: [0; MAX_LCD],
            n: 0,
            next: 0,
            until: 0,
            lcd: false,
            src: (0, 0),
            skip: 0,
            backoff: 0,
            stats: PhaseStats::default(),
        }
    }
}

impl QuietPhases {
    /// Whether a run goes past predicted phases now.
    #[inline]
    pub(crate) const fn armed(&self) -> bool {
        self.until != 0
    }

    /// Clears the prediction (after the run).
    #[inline]
    pub(crate) fn disarm(&mut self) {
        self.until = 0;
        self.n = 0;
        self.next = 0;
        self.lcd = false;
        self.src = (0, 0);
    }

    /// The next predicted due not taken yet.
    #[inline]
    fn peek(&self) -> Option<u64> {
        (self.next < self.n).then(|| self.dues[self.next])
    }

    /// The next predicted due not taken yet, or after the last one the horizon's due (the translator's unit check).
    #[cfg(mcu_xlat)]
    #[inline]
    pub(crate) fn next_or_until(&self) -> u64 {
        self.peek().unwrap_or(self.until)
    }
}

impl Fab {
    /// Whether a device phase at `q` would be a CTSI-only phase (`Fab::ctsi_only_phase`'s conditions as they stand
    /// now) with nothing traced.
    fn ctsi_only_at(&self, q: u64) -> bool {
        !self.cx.fx.touched()
            && !self.cx.fx.tracing()
            && self.st.others_due > q
            && self.d.lle.is_some()
            && matches!(self.d.dsp, crate::slot::DspSlot::Lle)
    }

    /// Whether the next due may be the DSP's ([`crate::beside`]), which no run goes past: it is out, or a look at it
    /// ends the quiet window.
    #[inline]
    fn cut_short(&self) -> bool {
        self.split && (self.away || self.cut.0 == self.st.quiet_until)
    }

    /// Predicts up to [`MAX`] quiet phases from the next due into `dues` ([`ngfxe_ip_upp::ctsi::Ctsi::quiet_ticks`]).
    /// Returns how many, and the first due not predicted quiet (or `bound`).
    fn predict(&self, bound: u64, dues: &mut [u64; MAX_LCD]) -> (usize, u64) {
        let t = self.st.quiet_until;
        if t >= bound || !self.ctsi_only_at(t) {
            return (0, t.min(bound));
        }
        self.d
            .ctsi
            .quiet_ticks(t, self.st.others_due, self.ctsi_due_late, bound, &mut dues[..MAX])
    }

    /// Arms the quiet phases from the next due for the run to take at their crossing (for `UppNode::ahead_horizon`),
    /// unless the switch is off or a back-off holds. Returns the run's horizon: the first due not predicted quiet, or
    /// `bound`.
    pub(crate) fn arm_phases(&mut self, bound: u64) -> u64 {
        self.qp.disarm();
        if !self.qp.on || self.cut_short() {
            return self.st.quiet_until.min(bound);
        }
        if self.qp.skip != 0 {
            self.qp.skip -= 1;
            return self.st.quiet_until.min(bound);
        }
        let mut dues = [0; MAX_LCD];
        let (n, until) = self.predict(bound, &mut dues);
        if n != 0 {
            self.qp.dues = dues;
            self.qp.n = n;
            self.qp.until = until;
            self.qp.stats.armed += 1;
            self.qp.stats.predicted += n as u64;
        }
        until
    }

    /// Whether the predicted phases still hold after a quiet DSP access. `sync`: an access of the timing engine's
    /// registers, whose handlers may move its compares, so the rest are predicted again (the CTSI's other quiet
    /// registers, the DSP's masks, `CTSIDSPCCSR2/CCCR2`, `CTSIRTC`, the IIDRs read and two latches, hold nothing a tick
    /// reads). `others`: the access moved the others' earliest due later, so the next device phase is a whole one.
    /// `false`: the access counts as an event and the run is cut at its step's end.
    pub(crate) fn phases_hold(&mut self, sync: bool, others: bool) -> bool {
        if !self.qp.armed() {
            return true;
        }
        if sync {
            // predict the rest again from the CTSI as the access left it: the horizon must not come earlier
            self.qp.stats.again += 1;
            let mut dues = [0; MAX_LCD];
            let (n, until) = self.predict(self.qp.until, &mut dues);
            if until < self.qp.until {
                self.qp.stats.cut += 1;
                return false;
            }
            // every due before the horizon is still quiet: the run takes these
            self.qp.dues = dues;
            self.qp.n = n;
            self.qp.next = 0;
        }
        // the next device phase is a whole one, which finds every due again
        if others {
            self.qp.stats.cut += 1;
            self.qp.backoff = (self.qp.backoff * 2 + 1).min(63);
            self.qp.skip = self.qp.backoff;
            return false;
        }
        true
    }

    /// Takes the predicted phases due by step `to`, each in its place (for `Fab::cross_step`).
    pub(crate) fn take_phases(&mut self, to: u64) {
        while let Some(d) = self.qp.peek()
            && d <= to
        {
            self.qp.next += 1;
            let k = d.saturating_sub(self.cx.now);
            if k == 0 || d != self.st.quiet_until || !self.ctsi_only_at(d) {
                // not where the prediction put it (an invariant)
                self.qp.stats.missed += 1;
                self.cx
                    .fx
                    .invariant("a quiet device phase predicted where none was due");
                continue;
            }
            // cross the steps before it, run the phase at its due as the batch's step end would, then count the next
            // step (its item 16)
            self.cx.steps = self.cx.steps.wrapping_add(k - 1);
            self.cx.now = d;
            self.device_phase(false);
            self.cx.steps = self.cx.steps.wrapping_add(1);
            self.qp.stats.taken += 1;
            self.qp.backoff >>= 1;
            // the phase was quiet and the next due is the next predicted one (after the last, none before the horizon)
            let next = self.qp.peek().unwrap_or(self.qp.until);
            if self.runs.phase != crate::census::RunWhy::CtsiQuiet
                || (self.qp.next < self.qp.n && self.st.quiet_until != next)
                || self.st.quiet_until < next
            {
                self.qp.stats.missed += 1;
                self.cx
                    .fx
                    .invariant("a quiet device phase predicted that moved something");
            }
        }
    }
}

// the MCU's translated runs, in a build with the translator only (`build.rs`)
#[cfg(mcu_xlat)]
impl Fab {
    /// Arms an MCU run's quiet phases: the CTSI-only ones ([`Fab::arm_phases`]), else the screen refresh's units
    /// ([`Fab::predict_lcd`]), with the bytes they read in [`QuietPhases::src`]. Returns the first due not predicted
    /// quiet, or `bound`.
    pub(crate) fn arm_mcu_phases(&mut self, bound: u64) -> u64 {
        let h = self.arm_phases(bound);
        if self.qp.armed() || !self.qp.on || self.cut_short() {
            return h;
        }
        let mut dues = [0; MAX_LCD];
        let (n, until, src) = self.predict_lcd(bound, &mut dues);
        if n == 0 {
            return h;
        }
        let q = &mut self.qp;
        q.dues = dues;
        q.n = n;
        q.next = 0;
        q.until = until;
        q.lcd = true;
        q.src = src;
        q.stats.lcd_armed += 1;
        q.stats.lcd_units += n as u64;
        until
    }

    /// Predicts the screen refresh's units into `dues`. The next due must be BRAIN's alone: channel 0 sending memory
    /// to the LCD's data register (`UIFLCDTDR`) a byte or a halfword a unit, one byte-time apart, channel 1 idle, every
    /// other model due later, nothing touched, traced or live, and no DR4T trace. Units are predicted up to
    /// [`MAX_LCD`], before the others' due and `bound`, and never the transfer's last (its completion raises the
    /// channel's line). Returns how many, the first due not predicted, and the bytes read (`[lo, hi)`, plain RAM).
    fn predict_lcd(&mut self, bound: u64, dues: &mut [u64; MAX_LCD]) -> (usize, u64, (u32, u32)) {
        let t = self.st.quiet_until;
        let none = (0, t.min(bound), (0, 0));
        if t >= bound
            || self.cx.fx.touched()
            || self.cx.fx.tracing()
            || self.cx.fx.has_trace()
            || self.cx.fx.is_live()
            || self.dr4t.is_some()
            || self.d.lle.is_none()
            || !matches!(self.d.dsp, crate::slot::DspSlot::Lle)
        {
            return none;
        }
        let [c0, c1] = &self.brain.dma;
        let uif = &self.d.uif;
        if !c0.active
            || !c0.to_io
            || c0.io != crate::fabric::LCDTDR
            || !matches!(c0.width, 1 | 2)
            || c1.active
            || uif.byte_ticks == 0
            || uif.lcd_dreq_due(c0.start) != t
        {
            return none;
        }
        let (width, ram, left, bt) = (
            u32::from(c0.width),
            c0.ram,
            c0.total.saturating_sub(c0.done),
            u64::from(uif.byte_ticks),
        );
        if self.brain_due() != t {
            return none;
        }
        let end = self.due_but_brain().min(bound);
        // the last unit raises the channel's completion: none predicted from it on
        let most = (left as usize).saturating_sub(1).min(MAX_LCD);
        let (mut n, mut d) = (0, t);
        while n < most && d < end {
            dues[n] = d;
            n += 1;
            d = d.saturating_add(bt);
        }
        // the bytes the units read: plain RAM, none a device's, none notified
        let hi = ram.wrapping_add(width * n as u32);
        let plain = hi > ram
            && self
                .view
                .region_at(ram)
                .and_then(|i| self.view.region(i))
                .is_some_and(|r| {
                    r.kind == ngfxe_emu_bus::kind::RAM
                        && r.dev.is_none()
                        && !r.notify
                        && r.alias_delta == 0
                        && r.backing.is_some()
                        && ram >= r.base
                        && u64::from(hi) <= u64::from(r.base) + u64::from(r.size)
                });
        if n == 0 || !plain {
            return none;
        }
        (n, d.min(end), (ram, hi))
    }

    /// Whether a screen refresh unit was taken as predicted: after its device phase, the channel is one unit on and
    /// still active, nothing reached the CTSI since `irqs` ([`ngfxe_ip_upp::ctsi::Ctsi::commands`]; its own due is past
    /// the horizon), nothing was printed, raised or traced, and the next due is the next predicted one (after the last,
    /// the horizon's or later).
    pub(crate) fn lcd_unit_held(&self, done: u32, irqs: (u64, u64)) -> bool {
        let c0 = &self.brain.dma[0];
        let next = self.qp.next_or_until();
        c0.active
            && c0.done == done.wrapping_add(1)
            && self.d.ctsi.commands() == irqs
            && !self.cx.fx.has_diags()
            && !self.cx.fx.has_trace()
            && self.d.lines.is_empty()
            && (self.st.quiet_until == next || (self.qp.next >= self.qp.n && self.st.quiet_until >= next))
    }

    /// Takes the next predicted due at or before time `to`; the MCU's translated run then runs the phase itself.
    pub(crate) fn next_phase_by(&mut self, to: u64) -> Option<u64> {
        let d = self.qp.peek().filter(|&d| d <= to)?;
        self.qp.next += 1;
        Some(d)
    }
}
