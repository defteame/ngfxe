// SPDX-License-Identifier: MPL-2.0

//! The DSP's run beside the MPU's: its core, its time, its start and its stop (`Fab::run_dsp`).
//!
//! **Whose turn.** The MPU goes first and the DSP follows it. At each device phase the DSP runs up to the phase's time;
//! before the MPU's access to a block both reach, it runs up to that access's time (`Fab::dsp_first`). So each of
//! the DSP's accesses to such a block comes after every earlier one of the MPU's and before every later one. Plain
//! memory is not so exact: the DSP may see a word the MPU wrote up to [`BEAT`] later in time, and the MPU sees the
//! DSP's up to as much late (known limitations, `ngfxe-node-omap1::dsp-beat`).
//!
//! **No run is cut into it.** While the core executes, a device phase is due at the next whole [`BEAT`] of absolute
//! time after the core's own. A phase that is not due and met no access leaves the DSP alone, so the end of a run, and
//! a load, move nothing. A beat in which the core reached memory only has no phase of its own, and beside a sleeping MPU
//! the node doesn't stop for it (`Fab::dsp_alone`).
//!
//! **Its own blocks** ([`crate::dsp::Side`]) go by the core's time, not the node's, and each does its work at its own:
//! the bundle a due time falls into ends first, and the work has the due time all the same. So a block of the DMA's
//! that waits for no event takes the clocks of its accesses, whatever the core runs beside it \[C:doc: SPRU890A
//! §7.2.12: enabling the channel starts the whole block; §7.2.18: the DSP core's clock times every transfer\]. While
//! the core waits in `IDLE` they alone say when the DSP is next due; the line that moves then wakes it at that time.
//!
//! The codec's words are late beside that run where nothing sees them (`crate::late_words`), and so are the rows of its
//! DMA's blocks (`crate::late_rows`).
//!
//! **Its DMA** works between the core's bundles: after one that reached a port, where one of its pieces ends, and in a
//! device phase for the events of the chip's blocks (`Fab::dsp_dma`).
//!
//! **What its core does not know.** The core stops at an instruction whose effect it does not know \[U\]. The chip's DSP
//! would carry it out; as built, the run ends there in words. Where the phone is to go on
//! ([`Switch::DspLeavesOut`](ngfxe_emu_core::surface::Switch)), the DSP leaves the instruction out instead
//! ([`Lead3::leave_out`]): nothing of it is done, what follows runs. The log has a line for each address; the count and
//! the first address are part of the saved state, and the report has them (known limitations,
//! `ngfxe-node-omap1::dsp-left-out`). Bytes that are no instruction and an access that fails end the run there too.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::fmt::Write as _;

use ngfxe_cpu_c55x::{C55xBus, Config, Lead3, Mode, StackMode, Step, Stop, StopReport};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{AddrSpace, Processor, RunExit, Stream, Time};
use ngfxe_ip_omap::omap1::clocks::DSP_EN;
use ngfxe_isa_c55x::Unknown;

use crate::dsp::{Boot, CPU_DOMAIN, DMA_DOMAIN, DOMAINS, Does, boot_mode, clock_registers};
use crate::fabric::Fab;

/// The run's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // plain memory both processors use is exchanged a beat at a time; the DSP's memories have no waits
    Fidelity {
        device: "dsp-beat",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // an instruction the core does not know the effect of, left out where the phone is to go on
    Fidelity {
        device: "dsp-left-out",
        rung: Rung::L0,
        target: Rung::L2,
    },
];

/// The DSP's core on this fabric.
pub type Core = Lead3<Fab>;

/// Whose steps the fabric is asked about ([`ngfxe_emu_core::StepCrossing`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub(crate) enum Turn {
    /// The MPU's.
    #[default]
    None,
    /// The DSP's, within one beat.
    Beat,
    /// The DSP's, past the ends of beats, beside a sleeping MPU.
    Alone,
}

/// The longest the two processors run apart, in master ticks: a microsecond.
pub const BEAT: u64 = crate::TIME_BASE.master_hz() / 1_000_000;

/// Turns of the core at one time before its own blocks are called endless.
const TURNS: u32 = 256;

/// A core of the chip's DSP: a C55x of revision 2 \[C:doc: SPRU890A §1.1\].
pub(crate) fn core() -> Box<Core> {
    Box::new(Lead3::new(Config::rev2()))
}

impl Fab {
    /// When the DSP next needs the node.
    pub(crate) fn dsp_due(&self) -> Time {
        if self.dsp_out {
            return self.out_due();
        }
        let side = &self.d.side;
        let Some(core) = self.dsp.as_deref().filter(|_| side.runs()) else {
            return Time::NEVER;
        };
        if side.s.asleep || side.mmu.held() {
            let due = side.next_due();
            return if due.max(core.local()) < self.holds {
                due
            } else {
                Time::NEVER
            };
        }
        Time((core.local().0 / BEAT + 1) * BEAT)
    }

    /// The DSP brought to the time of the access the MPU is about to make to a block both reach.
    #[inline]
    pub(crate) fn dsp_first(&mut self, pa: u32) {
        if self.d.side.runs() && crate::map::shared(pa) {
            self.run_dsp(self.reached());
        }
    }

    /// The DSP brought to `to`.
    pub(crate) fn run_dsp(&mut self, to: Time) {
        if self.dsp_out {
            self.out_run(to, true);
        } else if self.d.side.runs() {
            self.dsp_runs(to, false);
        }
    }

    /// The MPU sleeps, and the node goes on to `h`: the time to look at next. The DSP alone runs meanwhile, so no beat of
    /// its needs a phase while its core reaches memory only: it goes on to the last whole beat before a model is due, or
    /// to the end of the first beat in which it did more, the context's time the beat's as if the node had stopped there.
    ///
    /// The codec's words up to a time have no phase either where nothing sees them ([`crate::late_words`]): the run goes
    /// over them, and they go before anything that could see them.
    pub(crate) fn dsp_alone(&mut self, h: Time) -> Time {
        if self.dsp_out {
            return self.out_alone(h);
        }
        let now = self.cx.now;
        if self.d.side.runs() && !self.cx.fx.touched() {
            let due = self.words_late();
            let next = h.min(due);
            let last = Time(next.0 / BEAT * BEAT);
            let waits = self.d.side.s.asleep || self.d.side.mmu.held();
            let runs = !waits && self.dsp_due() <= last;
            if runs {
                self.dsp_beat(self.dsp_due());
                self.dsp_runs(last, true);
                if self.dsp_moved || self.stop.is_some() {
                    let end = Time(self.cx.now);
                    self.words_to(end);
                    self.words_end();
                    return end;
                }
                self.dsp_beat(last);
            }
            self.words_to(if waits { next.min(self.d.side.next_due()) } else { next });
            if self.words_end() || runs {
                self.devs_due = self.d.next_due_from(self.rest_due);
                self.due = self.devs_due.min(self.dsp_due());
            }
        }
        h.min(self.due.max(Time(now + 1)))
    }

    /// The context's time is `end`, where a beat ends.
    pub(crate) fn dsp_beat(&mut self, end: Time) {
        self.cx.now = end.0;
        self.cx.steps = end.0 / crate::TIME_BASE.ticks_per_step();
    }

    /// The DSP's core is about to run a bundle at `local`: the time its accesses have, and, where the node doesn't stop at
    /// each beat, the beat's.
    #[inline]
    pub(crate) fn dsp_starts(&mut self, local: u64) {
        self.d.side.at = Time(local);
        if self.dsp_turn == Turn::Alone && local >= self.cx.now {
            self.dsp_beat(Time((local / BEAT + 1) * BEAT));
        }
    }

    /// The DSP brought to `to`; `alone`, past the ends of beats, to that of the first in which it did more than run its
    /// core on its memories.
    #[inline(never)]
    fn dsp_runs(&mut self, to: Time, alone: bool) {
        // out of the fabric while it runs on it
        let Some(mut core) = self.dsp.take() else { return };
        let (touched, needs) = (self.cx.fx.take_touched(), core::mem::take(&mut self.needs));
        self.dsp_sees(&mut core);
        self.dsp_turn = if alone { Turn::Alone } else { Turn::Beat };
        self.dsp_to(&mut core, to);
        self.dsp_turn = Turn::None;
        self.dsp = Some(core);
        self.dsp_moved |= self.cx.fx.take_touched();
        self.needs = needs;
        if touched {
            self.cx.fx.touch();
        }
    }

    fn dsp_to(&mut self, core: &mut Core, mut to: Time) {
        let (mut turns, mut when) = (0, Time::ZERO);
        self.late_rows.look();
        while self.stop.is_none() {
            if self.dsp_turn == Turn::Alone && self.dsp_moved {
                // the node looks at the end of this beat
                self.dsp_turn = Turn::Beat;
                to = to.min(Time(self.cx.now));
            }
            let (side, from) = (&self.d.side, core.local());
            let waits = side.s.asleep || side.mmu.held();
            let due = if waits {
                side.next_due()
            } else {
                self.rows_due(core, from.min(to))
            };
            if waits && (due > to || due.max(from) >= self.holds) {
                if !self.d.side.s.asleep && from < to {
                    // the pipeline stands until the MPU has seen to the fault
                    core.set_local(to);
                }
                return;
            }
            // what fell due by now, at its own time
            if waits || due <= from.min(to) {
                self.late_rows.look();
                self.dsp_starts(due.0);
                self.words_first();
                turns = if due > when { 1 } else { turns + 1 };
                when = due;
                if turns == TURNS {
                    if self.halts() {
                        return;
                    }
                    self.cx
                        .fx
                        .invariant("the DSP's own blocks found work at one time without end (loop cut)");
                    return;
                }
                self.dsp_moved = true;
                self.notes_for(Some((waits.then_some(due), due)));
                self.d.side.advance(due, &mut self.cx);
                self.drain();
                self.dsp_dma(due);
                self.notes_for(None);
                self.dsp_sees_dma(core);
                if waits {
                    self.dsp_wakes(core, due);
                }
                continue;
            }
            if from >= to {
                return;
            }
            self.dsp_bundles(core, to.min(due));
            self.dsp_woke += core.local().0.saturating_sub(from.0);
            // what the DMA does now belongs to the last bundle
            self.notes_for(Some((None, self.d.side.at)));
            self.dsp_dma(core.local());
            self.notes_for(None);
            self.dsp_sees_dma(core);
        }
    }

    /// The DMA's part of a device phase at `now`: the events the phase brought. Whether there was one.
    pub(crate) fn dsp_dma_moves(&mut self, now: Time) -> bool {
        if self.dsp_out {
            return self.out_moves(now);
        }
        let asked = self.d.side.asks != 0;
        if asked {
            self.moves_begin(now, false);
            self.dsp_dma(now);
            self.moves_end();
        }
        asked
    }

    /// The DMA at `at`: the events that came and the pieces that are ready, each moved at once.
    pub(crate) fn dsp_dma(&mut self, at: Time) {
        self.rows_begin();
        self.dsp_dma_works(at);
        self.rows_end();
    }

    fn dsp_dma_works(&mut self, at: Time) {
        let Some(clock) = self.d.side.clock else { return };
        loop {
            let side = &mut *self.d.side;
            if side.asks != 0 {
                self.dsp_moved = true;
                let mut asks = core::mem::take(&mut side.asks);
                let twice = core::mem::take(&mut side.twice);
                self.note_asks(asks, twice);
                let side = &mut *self.d.side;
                while asks != 0 {
                    let line = asks.trailing_zeros();
                    asks &= asks - 1;
                    for _ in 0..=twice >> line & 1 {
                        side.dma.request(line as u16, at, &mut self.cx.fx);
                    }
                }
                self.drain();
            }
            let side = &mut *self.d.side;
            let Some(mut b) = side.dma.next_burst(side.s.istr & DMA_DOMAIN != 0) else {
                return;
            };
            side.at = at;
            self.dsp_moved = true;
            let mut failed = false;
            while b.count != 0 && !failed {
                let n = self.dsp_row(&b);
                if n != 0 {
                    b.pass(n);
                    continue;
                }
                let e = b.element();
                failed = !self.dsp_element(e);
                if !failed {
                    b.step();
                } else if !self.halts() && self.prints {
                    let n = b.channel;
                    self.cx.fx.print(
                        Stream::Stderr,
                        format_args!("dsp       DMA channel {n} stopped at {e:X?}"),
                    );
                }
            }
            self.d.side.dma.done(&b, failed, at, clock, &mut self.cx.fx);
            self.drain();
            // served here: no bundle need stop for it
            let _ = self.cx.fx.take_touched();
        }
    }

    /// The core's bundles that start before `limit`, up to one that reached a port.
    fn dsp_bundles(&mut self, core: &mut Core, limit: Time) {
        self.dsp_rom_mode(core);
        let lines = self.d.side.lines(self.d.mailbox.flags);
        core.set_irq_inputs(lines);
        let exit = if self.d.side.s.istr & CPU_DOMAIN == 0 {
            self.dsp_run_ahead(core, limit)
        } else {
            // the core's own domain idles: the interrupt it takes ends the core's idle and no other domain's
            self.dsp_starts(core.local().0);
            let step = core.step(self);
            if step == Step::Ran && !core.regs().idle {
                self.dsp_moved = true;
                self.d.side.s.istr &= !CPU_DOMAIN;
                if core::mem::take(&mut self.d.clkm.dsp_idle) {
                    self.note_idle();
                }
            }
            match step {
                Step::Ran => RunExit::Yield,
                Step::Idle => RunExit::Gated,
                Step::Stopped => RunExit::Stop,
            }
        };
        match exit {
            RunExit::Gated if !core.stalled() => {
                self.dsp_moved = true;
                let s = &mut self.d.side.s;
                (s.asleep, s.seen) = (true, lines.0);
            }
            RunExit::Stop => {
                self.dsp_moved = true;
                self.dsp_stops(core);
            }
            _ => {
                if self.cx.fx.take_touched() {
                    self.dsp_moved = true;
                    self.drain();
                }
            }
        }
    }

    /// The core's bundles that start before `limit`, translated where they can be, each told to the fabric as it starts
    /// ([`Fab::dsp_starts`], by the crossing of a step of one tick).
    fn dsp_run_ahead(&mut self, core: &mut Core, limit: Time) -> RunExit {
        let mut x = self.dsp_xlat.take();
        let here = core.local();
        let exit = match x.as_deref_mut() {
            Some(x) => core.run_ahead_with(self, limit, here, Some(x)),
            None => core.run_ahead(self, limit, here),
        };
        if x.is_some() {
            self.dsp_xlat = x;
        }
        exit
    }

    /// A core that waits goes on at `t`, if a line has moved since it went to wait.
    fn dsp_wakes(&mut self, core: &mut Core, t: Time) {
        let lines = self.d.side.lines(self.d.mailbox.flags).0;
        let s = &mut self.d.side.s;
        if s.asleep && lines != s.seen {
            s.asleep = false;
            if core.local() < t {
                core.set_local(t);
            }
        }
    }

    /// The same at the end of a device phase, for the lines the phase moved.
    pub(crate) fn dsp_after_phase(&mut self, now: Time) {
        if !self.d.side.runs() || self.dsp_out && self.out_after_phase(now) {
            return;
        }
        let Some(mut core) = self.dsp.take() else { return };
        self.dsp_wakes(&mut core, now);
        self.dsp = Some(core);
    }

    /// The core stopped: a fetch its memory management unit has no entry for waits for the MPU; an instruction whose
    /// effect it does not know is left out where the phone is to go on; anything else stops the run in words.
    fn dsp_stops(&mut self, core: &mut Core) {
        if self.halts() {
            return;
        }
        let Some(report) = core.stopped().copied() else { return };
        let fetch = matches!(
            report.stop,
            Stop::Unknown(Unknown::Truncated(_))
                | Stop::Unmapped {
                    space: AddrSpace::Program,
                    ..
                }
        );
        if let Some((at, cause)) = self.dsp_missed.take().filter(|_| fetch) {
            let _ = core.take_stop();
            self.d.side.mmu.faults(at, cause, &mut self.cx.fx);
            self.drain();
            return;
        }
        let bytes = self.dsp_code(&report);
        if self.dsp_leaves_out && core.leave_out(self).is_some() {
            self.dsp_left_out(&report, &bytes);
            return;
        }
        let _ = core.take_stop();
        if self.stop.is_none() {
            self.dsp_ended = true;
            self.stop = Some(format!("the application processor's DSP: {report}, bytes{bytes}"));
        }
    }

    /// The bytes from the instruction on that `report` names, as many as one can have.
    fn dsp_code(&mut self, report: &StopReport) -> String {
        let mut code = [0; 8];
        let n = C55xBus::fetch(self, report.pc, &mut code);
        self.dsp_missed = None;
        code[..n].iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, " {b:02X}");
            s
        })
    }

    /// The instruction `report` names is left out: a line in the log at its address's first time, and the count.
    #[cold]
    fn dsp_left_out(&mut self, report: &StopReport, bytes: &str) {
        if self.d.side.leaves_out(report.pc) {
            self.cx.fx.print(
                Stream::Stderr,
                format_args!("dsp       leaves out an instruction whose effect is not known: {report}, bytes{bytes}"),
            );
        }
    }

    /// The MPU put the DSP in reset or let it out of it, at `now`.
    pub(crate) fn dsp_released(&mut self, now: Time) {
        let on = self.d.clkm.rstct1 & DSP_EN != 0;
        let does = Does::of(self.d.side.s.does);
        if on && does != Does::Held {
            return;
        }
        self.out_leaves(now);
        self.d.side.reset(&mut self.cx);
        self.d.clkm.dsp_idle = false;
        self.drain();
        if !on {
            return;
        }
        let Some(mut core) = self.dsp.take() else { return };
        core.hardware_reset();
        core.flush_code();
        core.set_local(now);
        let boot = Boot::of(boot_mode(&self.d));
        // the pin the bit follows at a reset [C:doc: SPRU371F table 5-6; SPRU890A table 105]
        core.set_mode(Mode::Mpnmc, boot == Boot::Vector);
        self.d.side.s.does = match boot {
            Boot::Idle => {
                self.d.side.s.icr = DOMAINS;
                self.d.side.s.istr = DOMAINS;
                self.d.clkm.dsp_idle = true;
                Does::Rests
            }
            Boot::Reserved => Does::Held,
            Boot::Vector => Does::Runs,
            Boot::Goes(to) => {
                core.force_pc(to);
                let r = core.regs_mut();
                (r.sp, r.ssp) = (0xA0, 0xC0);
                (r.sp_init, r.ssp_init) = (true, true);
                r.stack = StackMode::DualFast;
                Does::Runs
            }
        } as u8;
        self.dsp = Some(core);
        self.dsp_clocks(now);
    }

    /// The clocks of the DSP's core and its own blocks are the registers', from `now` on.
    pub(crate) fn dsp_clocks(&mut self, now: Time) {
        self.out_leaves(now);
        let clock = self.tree.dsp;
        if self.d.side.clock != clock {
            if let Some(core) = self.dsp.as_deref_mut() {
                if self.d.side.clock.is_none() && core.local() < now {
                    // it stood until now
                    core.set_local(now);
                }
                if let Some(c) = clock {
                    let (num, den) = c.ratio();
                    core.set_rate(num, den);
                }
            }
            self.d.side.clock = clock;
        }
        let (ckctl, idlect2) = clock_registers(&self.d);
        self.d.side.set_clocks(ckctl, idlect2, now, &mut self.cx.fx);
        self.d.give_dsp_clocks(now);
        self.drain();
    }
}
