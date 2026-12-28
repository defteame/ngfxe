// SPDX-License-Identifier: MPL-2.0

//! The data path: a virtual address goes through the variant's MMU to the bus. A refusal by either is noted as the
//! instruction's data abort ([`DataAbort`]) and answered `None`, so the instruction writes nothing (the base-restored
//! model).

use crate::arch::{Arm, DataAbort};
use crate::bus::ArmBus;
use crate::cache::Caches;
use crate::mmu::{Access, Mmu};
use crate::regs::{LR, PC, mode, psr};
use crate::variant::CoreVariant;
use ngfxe_emu_core::Origin;

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// The access's privilege: the mode's, or User's for a translated (`T`) transfer.
    #[inline(always)]
    fn access_privileged(&self, user: bool) -> bool {
        !user && self.privileged()
    }

    /// The origin the bus sees with a full access.
    #[inline(always)]
    fn ctx(&self, user: bool) -> Origin {
        Origin {
            pc: self.regs.r[PC],
            lr: self.regs.r[LR],
            mode: if user {
                mode::USER as u8
            } else {
                (self.regs.cpsr & psr::MODE) as u8
            },
        }
    }

    /// Keeps the instruction's first refusal for the abort after it.
    #[cold]
    #[inline(never)]
    fn note(&mut self, va: u32, size: u8, write: bool, fault: Option<crate::mmu::Fault>) {
        if self.dabt.is_none() {
            self.dabt = Some(DataAbort { va, size, write, fault });
        }
    }

    /// The physical address of a data access, or `None` with the abort noted.
    #[inline(always)]
    fn translate(&mut self, bus: &mut B, va: u32, size: u8, write: bool, user: bool) -> Option<u32> {
        if !V::Mmu::TRANSLATES {
            return Some(va);
        }
        let acc = Access {
            write,
            privileged: self.access_privileged(user),
            size,
        };
        match self.mmu.data(bus, va, acc) {
            Ok(pa) => Some(pa),
            Err(f) => {
                self.note(va, size, write, Some(f));
                None
            }
        }
    }

    /// A read of `size` bytes (1, 2, 4) at `va`: the bus's value (a word unrotated), or `None` (aborted).
    #[inline]
    pub(crate) fn read(&mut self, bus: &mut B, va: u32, size: u8, user: bool) -> Option<u32> {
        let pa = self.translate(bus, va, size, false, user)?;
        if V::Caches::PRESENT {
            self.load_waits(bus, va, pa);
        }
        if let Some(v) = bus.read_plain(pa, size) {
            return Some(v);
        }
        bus.instruction_ends(|| self.ends());
        let ctx = self.ctx(user);
        let d = match size {
            4 => bus.read32(pa, &ctx),
            2 => bus.read16(pa, &ctx),
            _ => bus.read8(pa, &ctx),
        };
        if d.abort {
            self.note(va, size, false, None);
            return None;
        }
        Some(d.value)
    }

    /// A write of `size` bytes of `v` at `va`: `false` when aborted.
    #[inline]
    pub(crate) fn write(&mut self, bus: &mut B, va: u32, size: u8, v: u32, user: bool) -> bool {
        let Some(pa) = self.translate(bus, va, size, true, user) else {
            return false;
        };
        if V::Caches::PRESENT {
            self.store_waits(bus, va, pa);
        }
        if bus.write_plain(pa, size, v) {
            return true;
        }
        bus.instruction_ends(|| self.ends());
        let ctx = self.ctx(user);
        let a = match size {
            4 => bus.write32(pa, v, &ctx),
            2 => bus.write16(pa, v as u16, &ctx),
            _ => bus.write8(pa, v as u8, &ctx),
        };
        if a.abort {
            self.note(va, size, true, None);
            return false;
        }
        true
    }

    /// `LDR`'s word: the word at `va` rotated right by 8 × (`va` & 3).
    #[inline]
    pub(crate) fn read_word_rotated(&mut self, bus: &mut B, va: u32, user: bool) -> Option<u32> {
        let v = self.read(bus, va, 4, user)?;
        Some(v.rotate_right((va & 3) << 3))
    }

    /// A block transfer's loads: `n` words from `start` into `out`, or `None` at the first refused (nothing loaded).
    #[inline]
    pub(crate) fn read_block(&mut self, bus: &mut B, start: u32, n: usize, out: &mut [u32; 16]) -> Option<()> {
        let mut a = start;
        for slot in out.iter_mut().take(n) {
            *slot = self.read(bus, a, 4, false)?;
            a = a.wrapping_add(4);
        }
        Some(())
    }
}
