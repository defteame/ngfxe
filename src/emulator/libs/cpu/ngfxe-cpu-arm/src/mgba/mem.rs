// SPDX-License-Identifier: MPL-2.0

//! The data path: the binding's memory interface, with the misalignment tripwire, the `--abort-at` injection, the tap
//! and the data-abort model. A refused access is noted once per instruction with the registers as they stood; a SWP
//! whose read was refused writes nothing; an LDM stops overwriting from the refused word on. LDM/STM go word by word
//! through the single-word bus path, so a device sees every transaction.

use ngfxe_isa_arm::arm::BlockDir;

use crate::abort::CpuAbort;
use crate::mgba::cpu::{Arm7tdmi, INJECT_SOURCE};
use crate::mgba::records::{CpuInsn, insn_class};
use crate::mgba::{MgbaBus, TapKind};
use crate::regs::{PC, SP};
use crate::variant::CoreVariant;

/// How many registers a block transfer moves the base by; an empty list counts as sixteen.
#[inline(always)]
const fn lsm_total(mask: u32) -> u32 {
    if mask == 0 { 16 } else { mask.count_ones() }
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// The executing instruction's address while it runs (`gprs[PC]` less two widths).
    #[inline(always)]
    fn access_pc(&self) -> u32 {
        self.core.gprs[PC].wrapping_sub(if self.core.thumb { 4 } else { 8 })
    }

    /// A misaligned access: the tripwire notes it.
    #[cold]
    #[inline(never)]
    fn trip_misaligned(&mut self, bus: &mut B, addr: u32, size: u8) {
        self.trip_gen = self.trip_gen.wrapping_add(1);
        let pc = self.access_pc();
        self.bind.trip.data(addr, size, pc, self.fly.steps);
        self.announce(bus);
    }

    /// Whether this access is the one `--abort-at` refuses.
    #[inline(always)]
    fn inject(&mut self) -> bool {
        if self.bind.inject_dabt_at == 0 {
            return false;
        }
        self.inject_slow()
    }

    #[cold]
    #[inline(never)]
    fn inject_slow(&mut self) -> bool {
        if !self.fly.in_step || self.fly.steps < self.bind.inject_dabt_at {
            return false;
        }
        self.bind.inject_dabt_at = 0;
        true
    }

    /// A refused access: the first of the instruction is recorded with the registers as they stand (a single transfer's
    /// destination not yet written, its base already written back).
    #[cold]
    #[inline(never)]
    fn note(&mut self, bus: &mut B, addr: u32, size: u8, is_write: bool, injected: bool) {
        if !self.fly.in_step || self.fly.dabt {
            return;
        }
        self.fly.step_class = insn_class(self.fly.step_op, self.fly.step_thumb);
        let mut a = CpuAbort {
            step: self.fly.steps,
            pc: self.fly.step_pc,
            addr,
            size,
            is_write,
            thumb: self.core.thumb,
            mode: (self.core.cpsr & 0x1F) as u8,
            ..CpuAbort::default()
        };
        if injected {
            a.source.set(INJECT_SOURCE);
        } else {
            bus.abort_source(&mut a.source);
        }
        self.fly.dabt_info = a;
        self.fly.dabt_regs = self.core.gprs;
        self.fly.dabt = true;
    }

    /// A swap whose read was refused must not write.
    #[inline(always)]
    fn swp_suppressed(&self) -> bool {
        self.fly.dabt && self.fly.in_step && self.fly.step_class == CpuInsn::Swp
    }

    /// The bus read of `N` bytes at `addr`, the part every load shares.
    #[inline(always)]
    fn bus_read<const N: u8>(&mut self, bus: &mut B, addr: u32) -> u32 {
        let (v, abort, injected) = if self.inject() {
            (0, true, true)
        } else if let Some(v) = bus.read_plain(addr, N) {
            (v, false, false)
        } else {
            let ctx = self.ctx();
            let d = match N {
                4 => bus.read32(addr, &ctx),
                2 => bus.read16(addr, &ctx),
                _ => bus.read8(addr, &ctx),
            };
            (d.value, d.abort, false)
        };
        if B::TAP {
            bus.tap(TapKind::Read, N, addr, v);
        }
        if abort {
            self.note(bus, addr, N, false, injected);
        }
        v
    }

    /// The bus write of the low `N` bytes of `v` at `addr`, the part every store shares after its tap (and a SWP's
    /// suppression). A write into a marked code page is kept for its user (`crate::mgba::code`).
    #[inline(always)]
    fn bus_write<const N: u8>(&mut self, bus: &mut B, addr: u32, v: u32) {
        self.code_store(addr, u32::from(N));
        let (abort, injected) = if self.inject() {
            (true, true)
        } else if bus.write_plain(addr, N, v) {
            (false, false)
        } else {
            let ctx = self.ctx();
            let a = match N {
                4 => bus.write32(addr, v, &ctx),
                2 => bus.write16(addr, v as u16, &ctx),
                _ => bus.write8(addr, v as u8, &ctx),
            };
            (a.abort, false)
        };
        if abort {
            self.note(bus, addr, N, true, injected);
        }
    }

    /// A word load through the bus: the bus word, unrotated.
    #[inline]
    pub(crate) fn load32(&mut self, bus: &mut B, addr: u32) -> u32 {
        if addr & 3 != 0 {
            self.trip_misaligned(bus, addr, 4);
        }
        self.bus_read::<4>(bus, addr)
    }

    /// The bus word rotated right by 8 × (addr & 3) on the way in: an unaligned `LDR`'s rotate, in the core (mGBA
    /// leaves it to its bus).
    #[inline]
    pub(crate) fn load32_rotated(&mut self, bus: &mut B, addr: u32) -> u32 {
        let v = self.load32(bus, addr);
        v.rotate_right((addr & 3) << 3)
    }

    /// A halfword load through the bus.
    #[inline]
    pub(crate) fn load16(&mut self, bus: &mut B, addr: u32) -> u32 {
        if addr & 1 != 0 {
            self.trip_misaligned(bus, addr, 2);
        }
        self.bus_read::<2>(bus, addr)
    }

    /// A byte load through the bus.
    #[inline]
    pub(crate) fn load8(&mut self, bus: &mut B, addr: u32) -> u32 {
        self.bus_read::<1>(bus, addr)
    }

    /// A word store through the bus.
    #[inline]
    pub(crate) fn store32(&mut self, bus: &mut B, addr: u32, v: u32) {
        if addr & 3 != 0 {
            self.trip_misaligned(bus, addr, 4);
        }
        if B::TAP {
            bus.tap(TapKind::Write, 4, addr, v);
        }
        if self.swp_suppressed() {
            return;
        }
        self.bus_write::<4>(bus, addr, v);
    }

    /// A halfword store through the bus.
    #[inline]
    pub(crate) fn store16(&mut self, bus: &mut B, addr: u32, v: u32) {
        if addr & 1 != 0 {
            self.trip_misaligned(bus, addr, 2);
        }
        let v = v & 0xFFFF;
        if B::TAP {
            bus.tap(TapKind::Write, 2, addr, v);
        }
        self.bus_write::<2>(bus, addr, v);
    }

    /// A byte store through the bus.
    #[inline]
    pub(crate) fn store8(&mut self, bus: &mut B, addr: u32, v: u32) {
        let v = v & 0xFF;
        if B::TAP {
            bus.tap(TapKind::Write, 1, addr, v);
        }
        if self.swp_suppressed() {
            return;
        }
        self.bus_write::<1>(bus, addr, v);
    }

    /// A block transfer's word read, tapped and noted like a single load.
    #[inline(always)]
    fn lsm_read(&mut self, bus: &mut B, a: u32) -> u32 {
        self.bus_read::<4>(bus, a)
    }

    /// A block transfer's word write.
    #[inline(always)]
    fn lsm_write(&mut self, bus: &mut B, a: u32, v: u32) {
        if B::TAP {
            bus.tap(TapKind::Write, 4, a, v);
        }
        self.bus_write::<4>(bus, a, v);
    }

    /// The executing LDM's base register (for a writeback-less LDM's abort rule).
    fn ldm_base_reg(&self) -> Option<usize> {
        if !self.fly.in_step {
            return None;
        }
        let op = self.fly.step_op;
        if !self.fly.step_thumb {
            return Some(((op >> 16) & 0xF) as usize);
        }
        Some(if (op & 0xF000) == 0xB000 {
            SP
        } else {
            ((op >> 8) & 7) as usize
        })
    }

    /// An LDM: ascending register order; an empty list loads R15 only and moves the base ±0x40; an abort stops the
    /// overwriting and leaves the base as the base-updated model has it. Returns the written-back address. `wb_rn` is
    /// the base register when the instruction writes back.
    pub(crate) fn load_multiple(
        &mut self,
        bus: &mut B,
        base: u32,
        mask: u32,
        dir: BlockDir,
        wb_rn: Option<usize>,
    ) -> u32 {
        let total = lsm_total(mask);
        if base & 3 != 0 {
            self.trip_misaligned(bus, base, 4);
        }
        let addr = match dir {
            BlockDir::Ia => base,
            BlockDir::Ib => base.wrapping_add(4),
            BlockDir::Da => base.wrapping_sub(total * 4).wrapping_add(4),
            BlockDir::Db => base.wrapping_sub(total * 4),
        };
        let wb_val = if dir.down() {
            base.wrapping_sub(total * 4)
        } else {
            base.wrapping_add(total * 4)
        };
        if mask == 0 {
            let v = self.lsm_read(bus, addr);
            if !self.fly.dabt || !self.fly.in_step {
                self.core.gprs[PC] = v;
            }
            return wb_val;
        }
        let dabt_before = self.fly.dabt;
        let mut a = addr;
        for i in 0..16 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let v = self.lsm_read(bus, a);
            if !self.fly.dabt || !self.fly.in_step {
                self.core.gprs[i] = v;
            }
            a = a.wrapping_add(4);
        }
        if self.fly.dabt
            && !dabt_before
            && self.fly.in_step
            && let Some(rn) = wb_rn.or_else(|| self.ldm_base_reg())
            && mask & (1 << rn) != 0
        {
            self.core.gprs[rn] = if wb_rn.is_some() { wb_val } else { base };
        }
        wb_val
    }

    /// An STM: an empty list stores R15 + 4 (ARM) / + 2 (Thumb) and moves the base ±0x40; with writeback and the base
    /// in the list but not lowest, the written-back base is stored; R15 is stored + 4 (the instruction + 12). Every
    /// word crosses the bus even after a refused one.
    pub(crate) fn store_multiple(
        &mut self,
        bus: &mut B,
        base: u32,
        mask: u32,
        dir: BlockDir,
        wb_rn: Option<usize>,
    ) -> u32 {
        let total = lsm_total(mask);
        if base & 3 != 0 {
            self.trip_misaligned(bus, base, 4);
        }
        let addr = match dir {
            BlockDir::Ia => base,
            BlockDir::Ib => base.wrapping_add(4),
            BlockDir::Da => base.wrapping_sub(total * 4).wrapping_add(4),
            BlockDir::Db => base.wrapping_sub(total * 4),
        };
        if mask == 0 {
            let v = self.core.gprs[PC].wrapping_add(self.width());
            self.lsm_write(bus, addr, v);
            return if dir.down() {
                base.wrapping_sub(0x40)
            } else {
                base.wrapping_add(0x40)
            };
        }
        let wb_val = if dir.down() {
            base.wrapping_sub(total * 4)
        } else {
            base.wrapping_add(total * 4)
        };
        let base_lowest = match wb_rn {
            Some(rn) => mask & ((1u32 << rn) - 1) == 0,
            None => false,
        };
        let mut a = addr;
        for i in 0..16 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let mut v = self.core.gprs[i];
            if wb_rn == Some(i) && !base_lowest {
                v = wb_val;
            }
            if i == PC {
                v = v.wrapping_add(4);
            }
            self.lsm_write(bus, a, v);
            a = a.wrapping_add(4);
        }
        wb_val
    }
}
