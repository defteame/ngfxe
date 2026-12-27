// SPDX-License-Identifier: MPL-2.0

//! The MCU's stretch: in a plain batch (`plain`), the instructions of many steps run one after another, the steps then
//! counted together. On with the switch [`crate::levers::MCU_STRETCH`], in a batch with quiet SOURCE reads and DSP
//! input reuse, and there with the MCU's translator ([`crate::mcu_xlat`]), which runs the instructions it can.
//!
//! In the quiet interval a step's end has nothing to do while no access goes through the full bus: the device phase
//! returns at its first test, and the power, the DSP's gate and the interrupt lines stand. An empty read of a
//! controller's SOURCE leaves it so (`crate::fabric`'s `quiet`). Any other full access ends the stretch after its
//! instruction, and the batch runs the rest of that step as any: what the access changed (a device's due time, an
//! interrupt line, the DSP's hold, the MCU's clock) is taken in the step the steps have it in. The core tells the bus
//! an instruction's time before a full access ([`ngfxe_cpu_arm::ArmBus::instruction_ends`]), so the node's clock is the
//! step's when a device reads it.
//!
//! A stretch ends at the batch's horizon and below the quiet interval's end, so inputs, snapshots and due devices find
//! the node where the steps have it. An interrupt line may be up (masked while its handler runs), as long as the core's
//! inputs are the lines as they stand: the core takes it after the instruction that lets it in. It ends before an
//! instruction at a breakpoint ([`Wd2Node::break_at`]) and where the core waits, which the batch meets as it does any.
//!
//! A SOURCE read that comes back from the same place soon after ([`Polls`]) may be a waiting loop's: the stretch ends at
//! it, so that the batch looks for a pass it can repeat (`wait`). A place where none was found is left alone longer.

use alloc::vec::Vec;

use ngfxe_cpu_arm::arch::UNITS;
use ngfxe_cpu_arm::{Arm, Ti915tLe};
use ngfxe_emu_core::{ClockDomain, PowerMode, Time};

use super::Wd2Node;
use crate::fabric::{Fab, TPS, ticks};

/// The steps within which a read from the same place counts as the last one's repeat.
const NEAR: u64 = 256;
/// The repeats that end a stretch, at first and at most.
const FEWEST: u32 = 2;
const MOST: u32 = 1 << 12;

/// A place that read an empty SOURCE.
#[derive(Clone, Copy, Debug, Default)]
struct Poll {
    pc: u32,
    pa: u32,
    /// The step of its last read, the repeats since a stretch ended at it, and how many end the next.
    at: u64,
    n: u32,
    need: u32,
    /// The passes repeated when a stretch last ended at it.
    passes: u64,
}

/// The places that read an empty SOURCE in a stretch, direct-mapped, and those of the pass repeated last. Not state.
#[derive(Debug, Default)]
pub(crate) struct Polls {
    at: [Poll; 16],
    /// The last pass's places: a read at one ends the stretch at once.
    pass: Vec<(u32, u32)>,
}

/// The row of a place in [`Polls`].
#[inline]
const fn slot(pc: u32, pa: u32) -> usize {
    ((pc >> 1 ^ pa >> 6) & 15) as usize
}

impl Polls {
    /// A read at `now`, with `passes` repeated so far; whether the stretch ends at it.
    #[inline]
    fn seen(&mut self, pc: u32, pa: u32, now: u64, passes: u64) -> bool {
        if self.pass.contains(&(pc, pa)) {
            // once, unless it leads to the pass again
            self.pass.clear();
            return true;
        }
        let p = &mut self.at[slot(pc, pa)];
        if p.pc != pc || p.pa != pa {
            *p = Poll {
                pc,
                pa,
                at: now,
                n: 0,
                need: FEWEST,
                passes,
            };
            return false;
        }
        let near = now.wrapping_sub(p.at) <= NEAR;
        p.at = now;
        p.n = if near { p.n + 1 } else { 0 };
        if p.n < p.need {
            return false;
        }
        p.n = 0;
        // the last end here led to no pass: wait longer before the next
        p.need = if p.passes == passes {
            (p.need * 4).min(MOST)
        } else {
            FEWEST
        };
        p.passes = passes;
        true
    }

    /// A read as [`Polls::seen`] takes it where the stretch goes on after it; `false` with nothing noted where it ends.
    #[inline]
    #[cfg_attr(not(mcu_xlat), allow(dead_code, reason = "the translator's"))]
    pub(crate) fn goes_on(&mut self, pc: u32, pa: u32, now: u64, passes: u64) -> bool {
        let p = &self.at[slot(pc, pa)];
        let again = p.pc == pc && p.pa == pa && now.wrapping_sub(p.at) <= NEAR;
        if self.pass.contains(&(pc, pa)) || (again && p.n + 1 >= p.need) {
            return false;
        }
        !self.seen(pc, pa, now, passes)
    }

    /// The places of a pass just repeated.
    pub(super) fn found(&mut self, sites: impl Iterator<Item = (u32, u32)>) {
        self.pass.clear();
        self.pass.extend(sites);
    }
}

/// How the batch goes on after a stretch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Leave {
    /// It ran to its end, or stopped before an instruction.
    #[default]
    No,
    /// After an access through the full bus. A device's marks the step it lies in for the device phase
    /// ([`ngfxe_emu_core::Effects::touched`]).
    Phase,
    /// After an empty SOURCE read that keeps coming back: a pass may start here.
    Poll,
}

/// The stretch's part of the fabric. Not state.
#[derive(Debug, Default)]
pub(crate) struct Long {
    /// The core is in a stretch: the node's clock stands behind it.
    pub(crate) on: bool,
    pub(crate) leave: Leave,
    pub(crate) polls: Polls,
    /// The interpreter's full reads that a block may make itself (`crate::mcu_xlat`'s sources): those of an empty SOURCE
    /// register that a stretch went on after, and of the timers' words.
    #[cfg_attr(not(mcu_xlat), allow(dead_code, reason = "the translator's"))]
    pub(crate) plain: u64,
    /// The core's count before the instruction being run, its clock's origin and its master ticks per cycle.
    from: u64,
    origin: Time,
    cycle: (u64, u64),
    /// The stretches run and the whole steps in them.
    runs: u64,
    steps: u64,
}

impl Long {
    /// The core goes into a stretch, its clock as it stands: what stops or changes it ends the stretch.
    fn starts(&mut self, cpu: &Arm<Ti915tLe, Fab>) {
        self.on = true;
        self.leave = Leave::No;
        self.origin = cpu.end_of(0);
        self.cycle = cpu.clock().ratio();
    }

    /// When the instruction being run makes its accesses, as the core has it: the end of its first eighth. For a walk of
    /// the page tables, before which the core says nothing.
    #[cold]
    pub(crate) fn instruction_ends(&self) -> Time {
        let (num, den) = self.cycle;
        ClockDomain::new(num, den * u64::from(UNITS)).map_or(self.origin, |eighth| {
            eighth.edge_time(self.origin, self.from.saturating_add(1))
        })
    }
}

/// How the core's run in a stretch ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// Every instruction that starts below the last step's end has run.
    Steps,
    /// Before the instruction at a breakpoint.
    Break,
    /// After an instruction the node must look after: one with a full access.
    Access,
    /// The core waits.
    Waits,
    /// After an instruction that went elsewhere, where asked: the translator's next place to try.
    Head,
}

/// What a stretch did.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Ran {
    /// Its whole steps, each with an empty device phase.
    pub(super) whole: u64,
    pub(super) leave: Leave,
}

impl Fab {
    /// The core's instruction in a stretch ends at `end`: the node's clock goes to its step.
    #[cold]
    pub(crate) fn step_of(&mut self, end: Time) {
        let now = end.0.saturating_sub(1) / TPS;
        let k = now.saturating_sub(self.cx.now);
        self.cx.steps = self.cx.steps.wrapping_add(k);
        self.cx.now = self.cx.now.wrapping_add(k);
    }

    /// A full access in a stretch by `pc`: an empty SOURCE read at `empty` that left the quiet interval standing, or
    /// another, which ends it.
    #[inline]
    pub(crate) fn long_access(&mut self, pc: u32, empty: Option<u32>) {
        if self.long.leave == Leave::Phase {
            return;
        }
        match empty {
            None => self.long.leave = Leave::Phase,
            Some(pa) if self.levers.mcu_wait => {
                if self.long.polls.seen(pc, pa, self.cx.now, self.poll.passes()) {
                    self.long.leave = Leave::Poll;
                    self.poll.before();
                    self.poll.source(pc, pa);
                } else {
                    self.long.plain += 1;
                }
            }
            Some(_) => self.long.plain += 1,
        }
    }
}

impl Fab {
    /// Takes the writes the stores noted: into the MCU's marked code pages ([`crate::code`]), and into the DSP's large
    /// RAM, whose code the DSP is owed. One test where nothing was written.
    #[inline]
    pub(crate) fn note_code(&mut self) {
        if self.mem.stores.has_hits() {
            let (ram, dsp) = (self.dsp_ram, &mut self.dsp);
            self.code.note(&mut self.mem.stores, |id, off, len| {
                if id == ram
                    && let Some(d) = dsp.as_deref_mut()
                {
                    crate::dsp_views::owe_code(d, off, len);
                }
            });
        }
    }
}

impl Wd2Node {
    /// The stretches run and the whole steps in them since construction. Not state.
    #[must_use]
    pub fn mcu_stretches(&self) -> (u64, u64) {
        (self.fab.long.runs, self.fab.long.steps)
    }

    /// The MCU's steps from here as one stretch, at most `remaining` of them and below the quiet interval's end; `None`
    /// where none may start.
    pub(super) fn mcu_stretch(&mut self, remaining: u64) -> Option<Ran> {
        let f = &*self.fab;
        let now = f.cx.now;
        let k = remaining.min(f.quiet_until.saturating_sub(now).saturating_sub(1));
        let fx = &f.cx.fx;
        if k < 2
            || !(f.levers.quiet_source && f.levers.dsp_sample)
            || now != f.cx.steps
            || f.running
            || f.halted()
            || self.cpu.waiting()
            || self.cpu.has_breakpoints() == self.stops.is_empty()
            || !self.dsp_out()
            || f.d.uem.power_state() != PowerMode::On
            || f.d.uem.power_mode() != ngfxe_pmic_uem::mode::PWR_ON
            || fx.touched()
            || fx.is_live()
            || fx.pending_abort().is_some()
            || fx.has_diags()
            || fx.tracing()
            || fx.has_trace()
            || self.cpu.irq_lines() != f.lines()
            || f.mem.stores.has_hits()
            || ticks(now + k) == u64::MAX
        {
            return None;
        }
        let last = self.cpu.count_by(Time(ticks(now + k)));
        // a pass being looked for would start before the stretch
        self.fab.poll.clear();
        self.fab.long.starts(&self.cpu);
        let end = self.mcu_code(last);
        // the store that stops the core's clock goes by the full bus, so the stretch ended after it (`crate::idle`)
        self.take_idle_stop();
        self.fab.long.on = false;
        let leave = core::mem::take(&mut self.fab.long.leave);
        // the MCU is set back: nothing of the stretch counts ([`crate::lead`])
        if self.fab.lead.dead {
            return None;
        }
        let cpu = &self.cpu;
        match end {
            // every step below the end is over
            End::Steps => {
                self.fab.cx.steps += now + k - self.fab.cx.now;
                self.fab.cx.now = now + k;
            }
            // the step the next instruction starts in
            End::Break => {
                let t = cpu.end_of(cpu.count().saturating_add(1));
                self.fab.step_of(t);
            }
            // the step the waiting instruction started in, whose run finds the core waiting
            End::Waits => {
                let from = cpu.count().saturating_sub(u64::from(cpu.took()));
                let t = cpu.end_of(from.saturating_add(1));
                self.fab.step_of(t);
            }
            // the bus took the clock to the instruction's step; a head is the translator's alone
            End::Access | End::Head => {}
        }
        let t = Time(ticks(self.fab.cx.now));
        self.agents[0].local = t;
        self.agents[1].local = t;
        let whole = self.fab.cx.now - now;
        self.fab.long.runs += 1;
        self.fab.long.steps += whole;
        Some(Ran { whole, leave })
    }

    /// Runs the core while its count is below `last`, as [`ngfxe_emu_core::RunOn::run`] does but for the wait and the
    /// breakpoint, which the batch's own run takes. What else makes that run yield (a stop, the clock's) is set by a full
    /// access, which ends the stretch. With `heads` it ends after a branch too.
    #[inline(never)]
    pub(crate) fn run_long(&mut self, last: u64, heads: bool) -> End {
        let (cpu, fab, stops) = (&mut *self.cpu, &mut *self.fab, &self.stops[..]);
        while cpu.count() < last {
            if cpu.waiting() {
                return End::Waits;
            }
            let pc = cpu.pc();
            if stops.contains(&pc) {
                return End::Break;
            }
            fab.long.from = cpu.count();
            cpu.run_step(fab);
            if fab.long.leave != Leave::No {
                return End::Access;
            }
            if heads && !matches!(cpu.pc().wrapping_sub(pc), 2 | 4) {
                return End::Head;
            }
        }
        if cpu.waiting() { End::Waits } else { End::Steps }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A walk's time is the core's own ([`Arm::end_of`]) at any clock: the 7610's 123.5 MHz of the master's 2.34 GHz,
    /// and 104 MHz of it.
    #[test]
    fn a_walk_has_its_time_by_the_core_s_clock() {
        for (num, den) in [(crate::MCU_NUM, crate::MCU_DEN), (45, 2)] {
            let mut cpu: Arm<Ti915tLe, Fab> = Arm::new();
            cpu.set_clock(ClockDomain::new(num, den).unwrap());
            cpu.set_local(Time(77));
            let mut long = Long::default();
            long.starts(&cpu);
            for from in [0, 1, 7, 8, 1_000_003] {
                long.from = from;
                assert_eq!(long.instruction_ends(), cpu.end_of(from + 1), "{num}/{den} at {from}");
            }
        }
    }

    /// A read asked first ends the stretch where one told does, with nothing noted, and is noted alike where it does not.
    #[test]
    fn a_read_asked_first_is_noted_where_the_stretch_goes_on() {
        let (mut told, mut asked) = (Polls::default(), Polls::default());
        let (mut at, mut ends) = (0, 0);
        for i in 0u32..20_000 {
            // three places, two in one row; now and then a long pause, a pass repeated or found
            let pc = [0x100, 0x102, 0x120][(i % 7 % 3) as usize];
            at += if i % 97 == 0 { NEAR + 1 } else { u64::from(i % 5) };
            let passes = u64::from(i / 1_000);
            if i % 1_009 == 0 {
                for p in [&mut told, &mut asked] {
                    p.found([(pc, 0x200)].into_iter());
                }
            }
            let was = alloc::format!("{asked:?}");
            let on = asked.goes_on(pc, 0x200, at, passes);
            if !on {
                assert_eq!(alloc::format!("{asked:?}"), was, "read {i}");
                assert!(asked.seen(pc, 0x200, at, passes));
                ends += 1;
            }
            assert_eq!(told.seen(pc, 0x200, at, passes), !on, "read {i}");
            assert_eq!(alloc::format!("{asked:?}"), alloc::format!("{told:?}"), "read {i}");
        }
        assert!(ends > 20, "{ends}");
    }

    /// A place read again soon ends a stretch at its second repeat; one that led to no pass is asked again four times
    /// later each time, and one that did as soon as at first. A read long after the last starts over.
    #[test]
    fn a_place_that_leads_to_no_pass_is_left_alone_longer() {
        let mut p = Polls::default();
        let mut at = 0;
        let until = |p: &mut Polls, at: &mut u64, passes| {
            (1..).find(|_| {
                *at += 1;
                p.seen(0x100, 0x200, *at, passes)
            })
        };
        assert_eq!(until(&mut p, &mut at, 0), Some(3), "met, then two repeats");
        assert_eq!(until(&mut p, &mut at, 0), Some(8));
        assert_eq!(until(&mut p, &mut at, 5), Some(32));
        assert_eq!(until(&mut p, &mut at, 5), Some(2), "it led to passes");
        at += NEAR + 1;
        assert_eq!(until(&mut p, &mut at, 5), Some(9), "a read long after is the first");
        assert!(!p.seen(0x100, 0x240, at, 5));
    }
}
