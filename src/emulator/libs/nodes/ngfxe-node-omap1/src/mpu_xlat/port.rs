// SPDX-License-Identifier: MPL-2.0

//! The run's waits ([`Port`]): asked of the core's own caches, in the program's order.
//!
//! The arena is lent to the blocks for the run, so the core cannot walk the tables through the fabric. It walks in a run
//! for a page of code alone, which it comes to without a fetch of its own; a page of data has its entry in the core's TLB
//! already, as the blocks' TLB is filled from that. The words that map the code's pages are those the last look at the
//! tables kept, and none has changed since: [`Tables`] answers with them.
//!
//! **A device's register** ([`Port::reach`]) is asked on the fabric's own bus, which needs no memory for it. A run asks for
//! one only where the access may leave nothing for the device phase to do (`crate::quiet`); where it left something after
//! all, the run ends behind it, as the interpreter's stretch does. Which instructions ask is learnt from where the runs
//! leave ([`Places`]).

use alloc::vec::Vec;

use ngfxe_cpu_arm::{Ack, ArmBus, Cost, CpReg, Data, FetchRegion, HeldPage, Outside, mode, psr};
use ngfxe_emu_core::{Origin, StepCrossing, Width};
use ngfxe_xlat_arm::cached::{LINE, Ports, Reached, Ready, Transfer, Use};

use super::look::{SIZE, place};
use crate::fabric::Fab;
use crate::node::Mpu;

/// The core's bus during a run: what the SDRAM takes, and the tables' words that map the code.
pub(super) struct Tables<'a> {
    /// The fabric, its memories lent to the blocks.
    pub(super) fab: &'a mut Fab,
    /// Their places in the arena and their values, in order.
    pub(super) words: &'a [(u32, u32)],
    /// The words asked for that are none of these.
    pub(super) lost: u64,
}

impl StepCrossing for Tables<'_> {}

impl ArmBus for Tables<'_> {
    fn table_read(&mut self, pa: u32) -> Data {
        let known = place(&self.fab.view, &self.fab.code, pa)
            .and_then(|at| self.words.binary_search_by_key(&at, |w| w.0).ok())
            .and_then(|i| self.words.get(i));
        match known {
            Some(w) => Data::ok(w.1),
            None => {
                self.lost += 1;
                Data::aborted(0)
            }
        }
    }

    #[inline]
    fn outside(&mut self, pa: u32, access: Outside) -> Cost {
        self.fab.outside(pa, access)
    }

    // a run's own accesses are the blocks'

    fn fetch_region(&mut self, _: u32) -> Option<FetchRegion> {
        None
    }

    fn fetch32(&mut self, _: u32, _: u32) -> [u8; 4] {
        [0; 4]
    }

    fn fetch16(&mut self, _: u32, _: u32) -> [u8; 2] {
        [0; 2]
    }

    fn read32(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }

    fn read16(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }

    fn read8(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }

    fn write32(&mut self, _: u32, _: u32, _: &Origin) -> Ack {
        Ack::ABORT
    }

    fn write16(&mut self, _: u32, _: u16, _: &Origin) -> Ack {
        Ack::ABORT
    }

    fn write8(&mut self, _: u32, _: u8, _: &Origin) -> Ack {
        Ack::ABORT
    }
}

/// The blocks' port to the core that they run in the place of.
pub(super) struct Port<'a> {
    pub(super) cpu: &'a mut Mpu,
    pub(super) bus: Tables<'a>,
    /// The eighths of the run's first block before the point it began at.
    pub(super) before: u64,
    /// The words of what is ready that the run changed, by place.
    pub(super) moved: &'a mut Vec<u16>,
    /// The waits asked for.
    pub(super) asked: u64,
    /// The devices take transfers: not where the run is undone to be checked.
    pub(super) devices: bool,
    /// The page of the last register reached.
    pub(super) page: &'a mut Reachable,
    /// The transfers made, and those refused.
    pub(super) reached: (u64, u64),
}

/// A page of devices as the core's TLB held it, for a side while the MMU stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Reachable {
    va: u32,
    privileged: bool,
    /// The MMU's word on the answer; `None`: no page yet.
    standing: Option<(u32, u64)>,
    held: HeldPage,
}

impl Reachable {
    /// No page.
    pub(super) const NONE: Reachable = Reachable {
        va: 0,
        privileged: false,
        standing: None,
        held: HeldPage {
            pa: 0,
            read: false,
            write: false,
        },
    };
}

impl Port<'_> {
    /// The physical address of the register at `va` that the transfer `t` reaches.
    #[inline]
    fn register(&mut self, t: Transfer, va: u32) -> Option<(u32, Width)> {
        let (mmu, privileged) = (self.cpu.mmu(), self.cpu.cpsr() & psr::MODE != mode::USER);
        let (page, standing) = (va & !(SIZE - 1), Some(mmu.standing()));
        if (self.page.va, self.page.privileged, self.page.standing) != (page, privileged, standing) {
            // a page the TLB does not hold yet is asked for again
            *self.page = Reachable {
                va: page,
                privileged,
                standing,
                held: mmu.held_page(page, privileged)?,
            };
        }
        let held = self.page.held;
        let w = match t.bytes {
            1 => Width::W8,
            2 => Width::W16,
            _ => Width::W32,
        };
        let pa = held.pa | (va & (SIZE - 1));
        let lets = if t.write { held.write } else { held.read };
        let whole = va & u32::from(t.bytes - 1) == 0;
        let count = !t.write && t.bytes == 4 && Fab::counts(pa).is_some();
        (lets && whole && (count || self.bus.fab.may_reach(pa, w, t.write))).then_some((pa, w))
    }

    fn reaches(&mut self, t: Transfer, va: u32, value: u32, pc: u32, now: u64, ready: &Ready) -> Option<Reached> {
        let (pa, w) = self.register(t, va)?;
        // the time a full access has: the end of the instruction's first eighth
        let end = self.cpu.end_of(self.cpu.count() + now + 1);
        let origin = Origin {
            pc: pc.wrapping_add(8),
            // as the run found it
            lr: self.cpu.regs().r[14],
            mode: (self.cpu.cpsr() & psr::MODE) as u8,
        };
        let f = &mut *self.bus.fab;
        f.instruction_ends(|| end);
        if !f.may_rest() {
            return None;
        }
        // nothing is refused from here on
        let count = if t.write || w != Width::W32 {
            None
        } else {
            Fab::counts(pa)
        };
        let value = match count.and_then(|n| f.count(n, pa, &origin)) {
            Some(v) => v,
            None => long_way(f, t.write, w, pa, value, &origin),
        };
        let ends = f.yield_after_step();
        let mut wait = 0;
        let line = pc / LINE;
        let at = Use::Fetch.first() + (line & (Use::Fetch.sets() - 1));
        if t.line && ready.words.get(at as usize) != Some(&line) {
            wait = self
                .cpu
                .waits_in_run(&mut self.bus, ngfxe_cpu_arm::Use::Fetch, pc, 1, now);
        }
        let what = if t.write {
            ngfxe_cpu_arm::Use::Store
        } else {
            ngfxe_cpu_arm::Use::Load
        };
        wait += self.cpu.waits_in_run(&mut self.bus, what, va, 1, now + u64::from(wait));
        Some(Reached { value, wait, ends })
    }
}

/// The access over the bus, which the block counts itself.
#[inline(never)]
fn long_way(f: &mut Fab, write: bool, w: Width, pa: u32, value: u32, origin: &Origin) -> u32 {
    let (reads, writes) = (f.view.counters().n_reads, f.view.counters().n_writes);
    let value = match (write, w) {
        (true, w) => {
            match w {
                Width::W8 => f.write8(pa, value as u8, origin),
                Width::W16 => f.write16(pa, value as u16, origin),
                Width::W32 => f.write32(pa, value, origin),
            };
            0
        }
        (false, Width::W8) => f.read8(pa, origin).value,
        (false, Width::W16) => f.read16(pa, origin).value,
        (false, Width::W32) => f.read32(pa, origin).value,
    };
    let c = f.view.counters_mut();
    (c.n_reads, c.n_writes) = (reads, writes);
    value
}

impl Ports for Port<'_> {
    fn starts(&mut self, before: u64) {
        self.before = before;
    }

    fn waits(&mut self, what: Use, va: u32, n: u32, now: u64, ready: &mut Ready) -> u32 {
        let what = match what {
            Use::Fetch => ngfxe_cpu_arm::Use::Fetch,
            Use::Load => ngfxe_cpu_arm::Use::Load,
            Use::Store => ngfxe_cpu_arm::Use::Store,
        };
        let now = now.wrapping_sub(self.before);
        let wait = self.cpu.waits_in_run(&mut self.bus, what, va, n, now);
        self.moves(ready);
        wait
    }

    fn orders(&mut self, (crm, opc2): (u8, u8), value: u32, now: u64, ready: &mut Ready) -> u32 {
        let now = now.wrapping_sub(self.before);
        let reg = CpReg::p15(0, 7, crm, opc2);
        let wait = self.cpu.order_in_run(&mut self.bus, reg, value, now);
        self.moves(ready);
        wait
    }

    fn reach(&mut self, t: Transfer, va: u32, value: u32, pc: u32, now: u64, ready: &mut Ready) -> Option<Reached> {
        if !self.devices {
            return None;
        }
        let r = self.reaches(t, va, value, pc, now.wrapping_sub(self.before), ready);
        if r.is_some() {
            self.reached.0 += 1;
            self.moves(ready);
        } else {
            self.reached.1 += 1;
        }
        r
    }
}

/// The reads that settle how a place's transfer is made.
const OFTEN: u16 = 64;
/// The places counted at a time.
const PLACES: usize = 256;

/// The places of a side's code whose transfers left its runs.
#[derive(Default)]
pub(super) struct Places {
    /// Each with the transfers counted for a change.
    met: Vec<(u32, u16)>,
    /// Those that met plain memory: they ask no more.
    plain: Vec<u32>,
}

impl Places {
    /// The transfer at `pc` left a run, and speaks for another way to make it: for a place that asks the devices (`far`)
    /// one of plain memory, else one of a register that ended nothing. Whether the place changes over: at the
    /// [`OFTEN`]th, and back but once.
    pub(super) fn left(&mut self, pc: u32, far: bool) -> bool {
        if self.plain.contains(&pc) {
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

impl Port<'_> {
    /// The core was asked: the words of what is ready that moved, into the frame's copy.
    #[inline]
    fn moves(&mut self, ready: &mut Ready) {
        self.asked += 1;
        let moved = &mut *self.moved;
        self.cpu.ready_changes(&mut |at, word| {
            if let Some(w) = ready.words.get_mut(at) {
                *w = word;
            }
            moved.push(at as u16);
        });
    }
}
