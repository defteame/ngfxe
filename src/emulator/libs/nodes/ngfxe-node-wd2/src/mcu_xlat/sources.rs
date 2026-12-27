// SPDX-License-Identifier: MPL-2.0

//! The devices' words read without leaving the block ([`Sources`]), and the places whose loads are asked so ([`Places`]):
//! an interrupt controller's empty SOURCE and the registers of the timers.
//!
//! The software asks the controllers for a request far more often than one stands, and takes the time from a timer's
//! count. Neither read moves anything of the device: a count is worked out from the time, and a zero that has come and is
//! still to be raised ends the quiet interval first. What is left of such a read is its value, the bus's count of reads,
//! which is the block's own, and the poll detector's row. Where anything more would come of it it is refused with nothing
//! done: the run leaves before the instruction, and the interpreter makes it.
//!
//! The interpreter's own read of a timer still ends its stretch (`crate::node`'s `stretch`); one after an empty SOURCE
//! goes on.
//!
//! Which loads ask is learnt from where the runs leave, never told: a load that left them time and again and was found to
//! read such a word has its blocks made again, asking. One that meets plain memory too, which a block reads through its
//! TLB, goes back to that for good.

use ngfxe_cpu_arm::{Arm, Ti915tLe};
use ngfxe_emu_bus::{Le, View};
use ngfxe_emu_core::{Effects, Time, Width};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_xlat_arm::ti915t::Ports;

use super::*;
use crate::devs::Devs;
use crate::fabric::{TPS, quiet, ticks};
use crate::node::stretch::Long;

/// The reads that settle how a place's load is made.
const OFTEN: u16 = 64;
/// The places counted at a time.
const PLACES: usize = 256;

/// The places of a side's code whose loads left its runs.
#[derive(Default)]
pub(super) struct Places {
    /// Each with the reads counted for a change.
    met: Vec<(u32, u16)>,
    /// Those that met plain memory: they ask no more.
    plain: Vec<u32>,
}

impl Places {
    /// The load at `pc` asks the devices (`far`), or its block's TLB. It left a run and was found to read a word a
    /// block may read itself (`plain`), or a page the TLB holds (`held`). Whether it changes over: at the [`OFTEN`]th
    /// such read that speaks for it.
    pub(super) fn left(&mut self, pc: u32, far: bool, plain: bool, held: bool) -> bool {
        if !(if far { held } else { plain }) || self.plain.contains(&pc) {
            return false;
        }
        let i = match self.met.iter().position(|m| m.0 == pc) {
            Some(i) => i,
            None => {
                if self.met.len() == PLACES {
                    self.met.clear();
                }
                self.met.push((pc, 0));
                self.met.len() - 1
            }
        };
        self.met[i].1 += 1;
        let often = self.met[i].1 == OFTEN;
        if often {
            self.met.swap_remove(i);
            if far {
                self.plain.push(pc);
            }
        }
        often
    }
}

/// What a run's blocks read of the devices.
pub(super) struct Sources<'a> {
    /// The core as it stands at the run's start.
    pub(super) cpu: &'a Arm<Ti915tLe, Fab>,
    /// The side's context; none refuses every read.
    pub(super) context: Option<&'a Context>,
    pub(super) view: &'a View<Le>,
    pub(super) devs: &'a Devs,
    pub(super) fx: &'a mut Effects,
    pub(super) obs: &'a mut Observer,
    pub(super) long: &'a mut Long,
    /// The node's step, which stands behind the core in a stretch, and the quiet interval's end.
    pub(super) now: u64,
    pub(super) quiet_until: u64,
    /// The passes repeated so far, where the stretch ends at a read that keeps coming back.
    pub(super) passes: Option<u64>,
    /// The eighths of the first block's code before the run's entry.
    pub(super) before: u64,
    /// The reads asked for, and those answered.
    pub(super) asked: u64,
    pub(super) answered: u64,
}

impl Ports for Sources<'_> {
    fn starts(&mut self, before: u64) {
        self.before = before;
    }

    fn word(&mut self, va: u32, r15: u32, now: u64) -> Option<u32> {
        self.asked += 1;
        let pa = self.context?.apart(va)?;
        let timer = quiet::timer(self.view, pa);
        let empty = timer.is_none() && quiet::is_source(self.view, pa, Width::W32) && quiet::is_empty(self.devs, pa);
        if !(empty || timer.is_some()) || !self.obs.poll.read_is_quiet(r15, pa) {
            return None;
        }
        // the instruction's step, as the core's time before a full access gives it
        let end = self.cpu.end_of(self.cpu.count() + (now - self.before) + 1);
        let step = self.now.max(end.0.saturating_sub(1) / TPS);
        // the stretch ends below the quiet interval's end, and whatever a step's end must see to has ended it before
        debug_assert!(
            quiet::before(self.fx, step, self.quiet_until),
            "a stretch past its quiet interval"
        );
        let value = match timer {
            Some(off) => self.devs.timers.quiet_word(off, Time(ticks(step)))?,
            None if self.passes.is_some_and(|n| !self.long.polls.goes_on(r15, pa, step, n)) => return None,
            None => 0,
        };
        let _ = self.obs.poll.read(self.fx, r15, pa, value, 4, 0);
        self.answered += 1;
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place changes over at its [`OFTEN`]th such read and back at as many of plain memory, and then for good; what
    /// speaks for neither counts nothing.
    #[test]
    fn a_place_is_learnt_and_given_up() {
        let mut p = Places::default();
        let mut until = |far, plain, held| (1..=1_000).find(|_| p.left(0x100, far, plain, held));
        let often = Some(u32::from(OFTEN));
        assert_eq!(until(false, false, true), None);
        assert_eq!(until(false, true, false), often);
        assert_eq!(until(true, false, false), None);
        assert_eq!(until(true, true, false), None);
        assert_eq!(until(true, false, true), often);
        assert_eq!(until(false, true, false), None, "given up");
        // each place by itself, however many there are
        let mut p = Places::default();
        for _ in 1..OFTEN {
            assert!((0..PLACES as u32).all(|pc| !p.left(pc, false, true, false)));
        }
        assert!((0..PLACES as u32).all(|pc| p.left(pc, false, true, false)));
        assert!((0..2 * PLACES as u32).all(|pc| !p.left(pc, false, true, false)));
        assert!(p.met.len() <= PLACES);
    }
}
