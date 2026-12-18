// SPDX-License-Identifier: MPL-2.0

//! Counting loops in closed form on the architecture core: a delay loop (a register counted down by an immediate,
//! setting the flags, and a conditional branch back to the decrement) runs any number of its instructions at once, as
//! the interpreter would one by one.
//!
//! Recognition is by the two instructions, with no address list. At an instruction boundary, the pc at the decrement:
//! - ARM `SUBS Rd, Rd, #imm8` (no rotation, condition always, `Rd` not the pc), or Thumb `SUB Rd, #imm8` or
//!   `SUB Rd, Rd, #imm3`;
//! - the next instruction branches back to the decrement on CS, HI, NE, GE, GT or PL.
//!
//! The closed form ([`ArchCountLoop::mark_after`]): the core has no pipeline, so after `m` instructions from the head it
//! has made `s = ⌈m/2⌉` decrements, the register holds `x0 − s·k`, N, Z, C and V are the last decrement's, the pc is at
//! the decrement, at the branch or past the exit, the instructions' count has moved by `m` and the clock's count by
//! what those instructions take ([`ArchCountLoop::cost`]: the ARM9TDMI's cycles in eighths, a decrement one, a branch
//! three taken and one falling through, each with the memory's fold of the window it is fetched from; no load, so no
//! interlock). The other registers, CPSR's other bits and the SPSR are the head's. [`ArchCountLoop::boundary`] finds
//! the first instruction boundary at or past a clock count, where a run to that count stops. The iterations come from
//! the mGBA core's arithmetic (`crate::mgba::count`), shared by both cores: the branch is taken while its condition
//! holds on the flags of `x − k`; a loop that never ends is not recognised.
//!
//! The node decides when the loop may be passed over (`ngfxe-node-tiku`'s waiting loops): nothing else may run, take an
//! interrupt or write the loop's instructions meanwhile.

use ngfxe_isa_arm::arm9;

use crate::arch::mark::ArchMark;
use crate::arch::{ARM_CLASSES, Arm, THUMB_CLASSES, UNITS};
use crate::bus::ArmBus;
use crate::mgba::count::{CONDS, iterations, sub_flags};
use crate::regs::{PC, psr};
use crate::variant::CoreVariant;

/// A counting loop recognised at its head ([`Arm::count_loop`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ArchCountLoop {
    /// The decrement's address: the loop's head.
    pub head: u32,
    /// Thumb state.
    pub thumb: bool,
    /// The register counted down.
    rd: usize,
    /// The decrement.
    k: u32,
    /// The iterations to the exit (the last branch falls through).
    iters: u64,
    /// What the decrement, a branch taken and a branch falling through take of the clock's count.
    cost: [u64; 3],
    /// The memory's fold the decrement and the branch take, of their costs.
    fold: [u64; 2],
    /// The core at the head.
    base: ArchMark,
}

impl ArchCountLoop {
    /// The iterations from the head to the loop's exit.
    #[must_use]
    pub const fn iterations(&self) -> u64 {
        self.iters
    }

    /// The instructions from the head to the exit, the exit's branch included: two an iteration.
    #[must_use]
    pub const fn insns(&self) -> u64 {
        self.iters.saturating_mul(2)
    }

    /// The core at the head.
    #[must_use]
    pub const fn base(&self) -> &ArchMark {
        &self.base
    }

    /// The instruction words the loop runs on: the decrement and the branch.
    #[must_use]
    pub const fn width(&self) -> u32 {
        if self.thumb { 2 } else { 4 }
    }

    /// What the decrement, a branch taken and a branch falling through take of the clock's count.
    #[must_use]
    pub const fn cost(&self) -> [u64; 3] {
        self.cost
    }

    /// The clock's count the first `m` instructions from the head take (`m` ≤ [`ArchCountLoop::insns`]).
    fn count_of(&self, m: u64) -> u64 {
        let [dec, taken, out] = self.cost;
        let (q, r) = (m / 2, m % 2);
        if m == self.insns() && m != 0 {
            (q - 1).wrapping_mul(dec + taken).wrapping_add(dec + out)
        } else {
            q.wrapping_mul(dec + taken).wrapping_add(r * dec)
        }
    }

    /// The instructions from the head to the first boundary whose clock count is `d` or more past the head's, or to the
    /// exit when the loop ends before.
    #[must_use]
    pub fn boundary(&self, d: u64) -> u64 {
        let [dec, taken, _] = self.cost;
        let turn = dec + taken;
        let (q, rem) = (d / turn, d % turn);
        let m = if rem == 0 {
            2 * q
        } else if rem <= dec {
            2 * q + 1
        } else {
            2 * q + 2
        };
        m.min(self.insns())
    }

    /// The core's mark after `m` instructions from the head (`m` ≤ [`ArchCountLoop::insns`]; more is taken as that).
    #[must_use]
    pub fn mark_after(&self, m: u64) -> ArchMark {
        let m = m.min(self.insns());
        let (q, r) = (m / 2, m % 2);
        let s = q + r;
        let w = self.width();
        let mut out = self.base;
        let x0 = self.base.r[self.rd];
        if s != 0 {
            let before = x0.wrapping_sub(((s - 1) as u32).wrapping_mul(self.k));
            out.r[self.rd] = before.wrapping_sub(self.k);
            out.cpsr = (self.base.cpsr & !0xF000_0000) | sub_flags(before, self.k);
        }
        // at the decrement, at the branch, or past the exit
        let at = if r == 1 {
            1
        } else if q == self.iters && q != 0 {
            2
        } else {
            0
        };
        out.r[PC] = self.head.wrapping_add(at * w);
        out.steps = self.base.steps.wrapping_add(m);
        out.since = self.base.since.wrapping_add(self.count_of(m));
        // `s` decrements and `m − s` branches
        let [fd, fb] = self.fold;
        out.fold = self
            .base
            .fold
            .wrapping_add(s.wrapping_mul(fd))
            .wrapping_add((m - s).wrapping_mul(fb));
        out
    }
}

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// The counting loop whose head the core stands at, or `None`. Its two instructions are read through the fetch
    /// path (which may derive the fetch window, as the next fetch would; nothing is counted).
    pub fn count_loop(&mut self, bus: &mut B) -> Option<ArchCountLoop> {
        if self.waiting {
            return None;
        }
        let thumb = self.regs.cpsr & psr::T != 0;
        let w: u32 = if thumb { 2 } else { 4 };
        let head = self.regs.r[PC];
        let dec = self.fetch(bus, head, thumb).ok()?;
        let fold_dec = u64::from(self.window.fold);
        let (rd, k) = if thumb {
            match dec & 0xF800 {
                // SUB Rd, #imm8
                0x3800 => (((dec >> 8) & 7) as usize, dec & 0xFF),
                // SUB Rd, Rn, #imm3 with Rn = Rd
                _ if dec & 0xFE00 == 0x1E00 && (dec >> 3) & 7 == dec & 7 => ((dec & 7) as usize, (dec >> 6) & 7),
                _ => return None,
            }
        } else {
            // SUBS Rd, Rd, #imm8, always
            if dec & 0xFFF0_0F00 != 0xE250_0000 || (dec >> 16) & 0xF != (dec >> 12) & 0xF {
                return None;
            }
            let rd = ((dec >> 12) & 0xF) as usize;
            if rd == PC {
                return None;
            }
            (rd, dec & 0xFF)
        };
        let br = self.fetch(bus, head.wrapping_add(w), thumb).ok()?;
        let fold_br = u64::from(self.window.fold);
        let cond = if thumb {
            // Bcc back to the decrement: from the branch's pc + 4, −6 bytes
            if br & 0xF000 != 0xD000 || br & 0xFF != 0xFD {
                return None;
            }
            (br >> 8) & 0xF
        } else {
            // Bcc back to the decrement: from the branch's pc + 8, −12 bytes
            if br & 0x0F00_0000 != 0x0A00_0000 || br & 0x00FF_FFFF != 0x00FF_FFFD {
                return None;
            }
            br >> 28
        };
        if !CONDS.contains(&cond) {
            return None;
        }
        let iters = iterations(self.regs.r[rd], k, cond)?;
        // the ARM9TDMI's cycles: the decrement's, the branch's taken and falling through
        let (dc, tc, oc) = if thumb {
            let (d, b) = (dec as u16, br as u16);
            let bc = THUMB_CLASSES[(b >> 6) as usize & 0x3FF];
            (
                arm9::thumb_cycles(d, THUMB_CLASSES[(d >> 6) as usize & 0x3FF], false),
                arm9::thumb_cycles(b, bc, true),
                arm9::thumb_cycles(b, bc, false),
            )
        } else {
            let class = |op: u32| ARM_CLASSES[ngfxe_isa_arm::arm_index(op) as usize & 0xFFF];
            (
                arm9::arm_cycles(dec, class(dec)),
                arm9::arm_cycles(br, class(br)),
                arm9::FAILED,
            )
        };
        let eighths = |c: u32| u64::from(c * UNITS);
        Some(ArchCountLoop {
            head,
            thumb,
            rd,
            k,
            iters,
            cost: [eighths(dc) + fold_dec, eighths(tc) + fold_br, eighths(oc) + fold_br],
            fold: [fold_dec, fold_br],
            base: self.mark(),
        })
    }
}
