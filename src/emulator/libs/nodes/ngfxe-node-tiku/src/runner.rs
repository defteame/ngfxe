// SPDX-License-Identifier: MPL-2.0

//! The observers between instructions (`--pc-hist`, `--watch`, `--watch-pc`, `--swi-log`) and the fold point
//! (`--fold-at`, the boot guard), as in the UPP node's step (`docs/architecture/machine.md#the-step`).
//!
//! The core's run loop (`RunOn::run`) looks at nothing between instructions, so while an observer is armed
//! ([`Runner::per_insn`]) the core yields after every instruction and the node looks before the next
//! ([`Runner::look`]). The state after one instruction is the state before the next, so the observers after
//! (`--watch-pc`, `--swi-log`) and before (`--pc-hist`, `--watch`) share one look.
//!
//! Each instruction is looked at once, keyed by the core's instruction count, even when a step ends before it runs. A
//! fold is taken at the top of each step, whether or not the core runs in it.
//!
//! Not state: the sections hold no folds (unlike the UPP node's `runner` section), so a fold before a restore is not
//! reported after it. The SWI log starts from the core's count at its first look, and again after a restore takes the
//! count back.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_cpu_arm::{Arm, PC, SectionMmu, Ti925tLe, mode, psr};
use ngfxe_emu_core::Diag;
use ngfxe_emu_instruments::bootguard::BootGuard;
use ngfxe_emu_instruments::panic::GuestPeek;
use ngfxe_emu_instruments::probe::WatchPcReport;
use ngfxe_emu_instruments::swilog::{SwiCore, SwiEntry, SwiLog};

use crate::fabric::Fab;

/// The per-instruction observers and the fold point.
#[derive(Clone, Debug, Default)]
pub struct Runner {
    /// One of them is armed: the core yields after every instruction.
    pub per_insn: bool,
    /// The core's instruction count at the last look; `u64::MAX` before the first.
    looked: u64,
    /// `--fold-at`.
    pub guard: BootGuard,
    /// `--watch-pc`'s pc (0: none).
    pub watch_pc: u32,
    /// Its first execution: the step and `r0`–`r15`, r15 the pc. Boxed to keep the fabric small.
    pub watch_hit: Option<Box<(u64, [u32; 16])>>,
    /// `--swi-log`, if armed.
    swi: Option<Box<Swi>>,
}

/// The `--swi-log` state.
#[derive(Clone, Debug)]
struct Swi {
    /// The log.
    log: Option<SwiLog>,
    /// The core's SWI count the last record was read at, and the record.
    read: (u64, SwiEntry),
}

impl Runner {
    /// The instruments the options arm.
    #[must_use]
    pub fn new(guard: BootGuard, watch_pc: u32, swi_log: bool, probe_per_step: bool) -> Runner {
        Runner {
            per_insn: probe_per_step || watch_pc != 0 || swi_log,
            looked: u64::MAX,
            guard,
            watch_pc,
            watch_hit: None,
            swi: swi_log.then(|| {
                Box::new(Swi {
                    log: None,
                    read: (u64::MAX, SwiEntry::default()),
                })
            }),
        }
    }

    /// `--watch-pc`'s report, `None` without it.
    #[must_use]
    pub fn watch_pc_report(&self) -> Option<WatchPcReport> {
        (self.watch_pc != 0).then_some(WatchPcReport {
            pc: self.watch_pc,
            hit: self.watch_hit.as_deref().copied(),
        })
    }

    /// The fold at the top of step `n`, before its first instruction (`--fold-at`).
    pub fn fold(&mut self, cpu: &Arm<Ti925tLe, Fab>, n: u64) {
        if self.guard.armed() {
            self.guard.step(n, cpu.pc(), &cpu.regs().r, cpu.cpsr());
        }
    }

    /// The look before the instruction at the core's pc, once per instruction.
    pub fn look(&mut self, cpu: &Arm<Ti925tLe, Fab>, f: &mut Fab) {
        let count = cpu.counts().steps;
        if count == self.looked {
            return;
        }
        let back = count < self.looked && self.looked != u64::MAX;
        self.looked = count;
        let n = f.cx.steps;
        let pc = cpu.pc();
        let regs = cpu.regs().r;
        if let Some(swi) = self.swi.as_deref_mut() {
            let taken = cpu.counts().swi;
            if back {
                swi.log = None;
            }
            let log = swi.log.get_or_insert_with(|| SwiLog::new(taken));
            if swi.read.0 != taken {
                swi.read = (taken, swi_entry(cpu, f, taken));
            }
            let core = SwiCore {
                n_swi: taken,
                last: swi.read.1,
                exec_pc: pc,
                cpsr: cpu.cpsr(),
                thumb: cpu.is_thumb(),
                r0: regs[0],
            };
            let mut lines: Vec<Diag> = Vec::new();
            log.step(&mut lines, &core, n, &Guest { fab: f, mmu: cpu.mmu() });
            for l in lines {
                f.cx.fx.diag(l);
            }
        }
        if self.watch_pc != 0 && self.watch_hit.is_none() && pc == self.watch_pc {
            self.watch_hit = Some(Box::new((n, regs)));
        }
        if let Some(p) = f.obs.probe.get_mut() {
            p.pc(pc);
            if p.watch_maybe(pc) {
                let mut g = regs;
                g[PC] = pc;
                p.watch_hit(&mut f.cx.fx, pc, n, &g, cpu.cpsr());
            }
        }
    }
}

/// The SWI the core took last, read from what its entry left: the return address in SVC's `lr`, the caller's CPSR in
/// its SPSR, `r0` and `r1` as the caller set them (an exception entry banks neither), and the immediate from the
/// instruction. The core keeps only the count; the rest is read right after the entry, in SVC mode unless a FIQ came
/// in between \[D: the SWI masks IRQ, not FIQ\], in which case the record is the FIQ entry's.
fn swi_entry(cpu: &Arm<Ti925tLe, Fab>, f: &Fab, seq: u64) -> SwiEntry {
    let caller = cpu.spsr();
    let thumb = caller & psr::T != 0;
    let ret = cpu.regs().r[ngfxe_cpu_arm::LR];
    let at = ret.wrapping_sub(if thumb { 2 } else { 4 });
    let peek = Guest { fab: f, mmu: cpu.mmu() };
    let imm = if thumb {
        peek.half(at).map_or(0, |h| u32::from(h & 0xFF))
    } else {
        peek.word(at).map_or(0, |w| w & 0x00FF_FFFF)
    };
    let in_svc = cpu.cpsr() & psr::MODE == mode::SUPERVISOR;
    SwiEntry {
        seq,
        pc: at,
        imm,
        r0: cpu.regs().r[0],
        r1: cpu.regs().r[1],
        ret,
        mode: if in_svc { (caller & psr::MODE) as u8 } else { 0 },
        thumb,
    }
}

/// The guest's memory as an observer reads it: a virtual address through the section table (never the core's TLB) to
/// the store behind it, with no bus effect. A device, an unmapped address or a second-level page table reads `None`.
struct Guest<'a> {
    fab: &'a Fab,
    mmu: &'a SectionMmu,
}

impl Guest<'_> {
    /// The physical address of `va`, or `None`.
    fn pa(&self, va: u32) -> Option<u32> {
        self.mmu.peek_pa(va, |at| {
            let d = self.fab.peek(at, 4)?;
            Some(u32::from_le_bytes([d[0], d[1], d[2], d[3]]))
        })
    }

    fn word(&self, va: u32) -> Option<u32> {
        let b = self.fab.peek(self.pa(va)?, 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn half(&self, va: u32) -> Option<u16> {
        let b = self.fab.peek(self.pa(va)?, 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }
}

impl GuestPeek for Guest<'_> {
    fn peek8(&self, addr: u32) -> Option<u8> {
        self.fab.peek(self.pa(addr)?, 1).map(|b| b[0])
    }
}
