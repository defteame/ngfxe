// SPDX-License-Identifier: MPL-2.0

//! The DSP's memory management unit, its registers at [`BASE`] in the MPU's map \[C:doc: SPRU890A chapter 6\].
//!
//! The DSP's 24-bit byte addresses outside its own memories pass this unit on their way into the chip's map. Off, as a
//! reset leaves it, they pass unchanged, into the first 16 MB (§6.2.8). On, each is looked up in [`ENTRIES`] entries,
//! which the MPU writes; an entry covers a section of 1 MB or a page of 64, 4 or 1 KB. An address no valid entry covers
//! is a miss, an access its entry's permission bits do not allow a permission fault: the unit keeps the address and the
//! cause and interrupts the MPU, and the access waits until the MPU has written a right entry and acknowledged
//! ([`DspMmu::held`]), then is made again (§6.2.7). Where two entries cover an address, the first answers \[S\]; the
//! acknowledgement clears the cause \[S\].
//!
//! Writing an entry makes it valid: `CAM_L_REG`'s valid bit is read-only and 0 \[C:doc: SPRU671 table 39\], so what it
//! holds cannot say so, and TI's own driver writes its entries with the bit 0 and has the DSP run from them. SPRU890A's
//! table 34 lists the bit with the written ones. Only a flush or the unit's reset makes an entry invalid.
//!
//! The walk through translation tables in memory is not here: with it enabled a miss ends as one with no valid table
//! entry does, a translation fault. Nor is the pre-fetch, which is part of it.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, Width};

/// Its base in the MPU's map \[C:doc: SPRU890A table 21\].
pub const BASE: u32 = 0xFFFE_D200;
/// Its window.
pub const SIZE: u32 = 0x100;
/// The entries it holds.
pub const ENTRIES: usize = 32;

/// `CNTL_REG` bit 0: clear, the unit is in reset.
pub const OUT_OF_RESET: u16 = 1 << 0;
/// `CNTL_REG` bit 1: the unit translates.
pub const ENABLE: u16 = 1 << 1;
/// `CNTL_REG` bit 2: a miss walks the tables in memory.
pub const WALK: u16 = 1 << 2;

/// `FAULT_ST_REG`: the walk found no valid table entry.
pub const TRANSLATION_FAULT: u16 = 1 << 0;
/// `FAULT_ST_REG`: no entry covers the address, the walk off.
pub const MISS: u16 = 1 << 1;
/// `FAULT_ST_REG`: the entry does not allow the access.
pub const PERMISSION_FAULT: u16 = 1 << 2;

/// `READ_CAM_L_REG` bit 2: the entry is valid. `CAM_L_REG`'s reads 0.
pub const VALID: u16 = 1 << 2;
/// `CAM_L_REG` bit 3: a global flush leaves the entry.
pub const PRESERVED: u16 = 1 << 3;

/// Registers written and read back.
const CNTL: u32 = 0x08;
const FAULT_AD_H: u32 = 0x0C;
const FAULT_AD_L: u32 = 0x10;
const FAULT_ST: u32 = 0x14;
const IT_ACK: u32 = 0x18;
const TTB_H: u32 = 0x1C;
const TTB_L: u32 = 0x20;
const LOCK: u32 = 0x24;
const LD_TLB: u32 = 0x28;
const CAM_H: u32 = 0x2C;
const CAM_L: u32 = 0x30;
const RAM_H: u32 = 0x34;
const RAM_L: u32 = 0x38;
const GFLUSH: u32 = 0x3C;
const FLUSH_ENTRY: u32 = 0x40;
const READ_CAM_H: u32 = 0x44;
const READ_CAM_L: u32 = 0x48;
const READ_RAM_H: u32 = 0x4C;
const READ_RAM_L: u32 = 0x50;
const IDLE_CTRL: u32 = 0x54;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dspmmu", STATE_VERSION);

/// The unit.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "u->")]
pub struct DspMmu {
    /// Its interrupt at the MPU (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// The entries' address words: bits 23 to 10 of the DSP's address above the preserved, valid and size bits, as
    /// `CAM_H_REG` and `CAM_L_REG` hold them.
    #[state]
    cam: [u32; ENTRIES],
    /// Their memory words: bits 31 to 10 of the chip's address and the permission, as `RAM_H_REG` and `RAM_L_REG` do.
    #[state]
    ram: [u32; ENTRIES],
    /// `CNTL_REG`.
    #[state]
    pub control: u16,
    /// `LOCK_REG`: the locked entries' count in bits 14 to 10, the entry the MPU reads or writes in 8 to 4.
    #[state]
    lock: u16,
    /// `CAM_H_REG` and `CAM_L_REG`.
    #[state]
    cam_in: u32,
    /// `RAM_H_REG` and `RAM_L_REG`.
    #[state]
    ram_in: u32,
    /// `READ_CAM_H_REG` and `READ_CAM_L_REG`.
    #[state]
    cam_out: u32,
    /// `READ_RAM_H_REG` and `READ_RAM_L_REG`.
    #[state]
    ram_out: u32,
    /// `TTB_H_REG` and `TTB_L_REG`.
    #[state]
    table: u32,
    /// `DSPMMU_IDLE_CTRL`.
    #[state]
    idle: u16,
    /// `FAULT_AD_H_REG` and `FAULT_AD_L_REG`: the address of the last fault.
    #[state]
    fault_at: u32,
    /// `FAULT_ST_REG`; not 0 while the MPU has the fault to acknowledge.
    #[state]
    fault: u16,
    /// Faults taken.
    #[state]
    pub n_faults: u64,
    /// The entries, or whether they count, changed since the node last asked.
    #[skip(transient)]
    changed: bool,
}

/// `v` with its high half replaced, or its low one.
const fn half(v: u32, high: bool, h: u16) -> u32 {
    if high {
        v & 0xFFFF | (h as u32) << 16
    } else {
        v & 0xFFFF_0000 | h as u32
    }
}

impl DspMmu {
    /// The unit at its reset, its interrupt on `irq`.
    #[must_use]
    pub const fn new(irq: Option<NetId>) -> DspMmu {
        DspMmu {
            irq,
            cam: [0; ENTRIES],
            ram: [0; ENTRIES],
            control: 0,
            lock: 0,
            cam_in: 0,
            ram_in: 0,
            cam_out: 0,
            ram_out: 0,
            table: 0,
            idle: 0,
            fault_at: 0,
            fault: 0,
            n_faults: 0,
            changed: true,
        }
    }

    /// Whether it translates; else the DSP's addresses pass unchanged.
    #[must_use]
    pub const fn on(&self) -> bool {
        self.control & (ENABLE | OUT_OF_RESET) == ENABLE | OUT_OF_RESET
    }

    /// Whether an answer of [`DspMmu::translate`] may differ from those before the last call of this.
    pub const fn take_changed(&mut self) -> bool {
        let was = self.changed;
        self.changed = false;
        was
    }

    /// Whether a fault waits for the MPU: the access that met it waits with it.
    #[must_use]
    pub const fn held(&self) -> bool {
        self.fault != 0
    }

    /// The bytes below the page's own bits, by an entry's size bits.
    const fn span(cam: u32) -> u32 {
        match cam & 3 {
            0 => 0xF_FFFF,
            1 => 0xFFFF,
            2 => 0xFFF,
            _ => 0x3FF,
        }
    }

    /// The chip's address behind the DSP's byte address `at`, and the last byte of the DSP's this answer holds for
    /// with it; `Err`: the cause, as `FAULT_ST_REG` names it.
    ///
    /// # Errors
    /// No valid entry covers `at`, or the one that does refuses the access.
    pub fn translate(&self, at: u32, write: bool) -> Result<(u32, u32), u16> {
        let at = at & 0xFF_FFFF;
        if !self.on() {
            return Ok((at, 0xFF_FFFF));
        }
        for (cam, ram) in self.cam.iter().zip(&self.ram) {
            let span = Self::span(*cam);
            // the tag's bits 13 to 0 are the address's 23 to 10
            let tag = (cam >> 4 & 0xFFF | (cam >> 16 & 3) << 12) << 10;
            if cam & VALID as u32 == 0 || (at ^ tag) & !span & 0xFF_FFFF != 0 {
                continue;
            }
            let allowed = match ram >> 8 & 3 {
                3 => true,
                2 => !write,
                _ => false,
            };
            return if allowed {
                Ok((ram & 0xFFFF_FC00 & !span | at & span, at | span))
            } else {
                Err(PERMISSION_FAULT)
            };
        }
        Err(if self.control & WALK == 0 {
            MISS
        } else {
            TRANSLATION_FAULT
        })
    }

    /// The access at the DSP's `at` met `cause`: kept, and the MPU interrupted.
    pub fn faults(&mut self, at: u32, cause: u16, fx: &mut Effects) {
        self.fault_at = at & 0xFF_FFFF;
        self.fault = cause;
        self.n_faults = self.n_faults.wrapping_add(1);
        if let Some(net) = self.irq {
            fx.raise(net);
        }
    }

    fn acknowledge(&mut self, fx: &mut Effects) {
        if self.fault != 0 {
            self.fault = 0;
            if let Some(net) = self.irq {
                fx.lower(net);
            }
        }
    }

    /// The entry `LOCK_REG` points at.
    const fn victim(&self) -> usize {
        (self.lock >> 4 & 0x1F) as usize
    }

    /// Every entry's valid and preserved bits cleared, or, `flush`, the valid bit of each not preserved.
    fn clear(&mut self, flush: bool) {
        for cam in &mut self.cam {
            if !flush {
                *cam &= !u32::from(VALID | PRESERVED);
            } else if *cam & u32::from(PRESERVED) == 0 {
                *cam &= !u32::from(VALID);
            }
        }
    }

    const fn value(&self, off: u32) -> u16 {
        match off {
            CNTL => self.control,
            FAULT_AD_H => (self.fault_at >> 16) as u16,
            FAULT_AD_L => self.fault_at as u16,
            FAULT_ST => self.fault,
            TTB_H => (self.table >> 16) as u16,
            TTB_L => self.table as u16,
            LOCK => self.lock,
            CAM_H => (self.cam_in >> 16) as u16,
            CAM_L => self.cam_in as u16,
            RAM_H => (self.ram_in >> 16) as u16,
            RAM_L => self.ram_in as u16,
            READ_CAM_H => (self.cam_out >> 16) as u16,
            READ_CAM_L => self.cam_out as u16,
            READ_RAM_H => (self.ram_out >> 16) as u16,
            READ_RAM_L => self.ram_out as u16,
            IDLE_CTRL => self.idle,
            // the orders read 0, their work done
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(u32::from(self.value(a.off & !3)), a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let off = a.off & !3;
        let v = lanes::merge(u32::from(self.value(off)), a, v) as u16;
        self.changed |= matches!(off, CNTL | LD_TLB | GFLUSH | FLUSH_ENTRY);
        match off {
            CNTL => {
                self.control = v & (WALK | ENABLE | OUT_OF_RESET);
                if v & OUT_OF_RESET == 0 {
                    self.clear(false);
                }
            }
            IT_ACK if v & 1 != 0 => self.acknowledge(fx),
            TTB_H => self.table = half(self.table, true, v),
            TTB_L => self.table = half(self.table, false, v & 0xFF80),
            LOCK => self.lock = v & 0x7DF0,
            LD_TLB => {
                let n = self.victim();
                if v & 1 != 0 {
                    (self.cam[n], self.ram[n]) = (self.cam_in | u32::from(VALID), self.ram_in);
                }
                if v & 2 != 0 {
                    (self.cam_out, self.ram_out) = (self.cam[n], self.ram[n]);
                }
            }
            CAM_H => self.cam_in = half(self.cam_in, true, v & 3),
            CAM_L => self.cam_in = half(self.cam_in, false, v & !VALID),
            RAM_H => self.ram_in = half(self.ram_in, true, v),
            RAM_L => self.ram_in = half(self.ram_in, false, v & 0xFF00),
            GFLUSH if v & 1 != 0 => self.clear(true),
            FLUSH_ENTRY if v & 1 != 0 => {
                let n = self.victim();
                self.cam[n] &= !u32::from(VALID | PRESERVED);
            }
            IDLE_CTRL => self.idle = v & 3,
            _ => {}
        }
    }
}

regs! {
    /// The MPU's registers.
    pub const REGS: RegTable<DspMmu> = "OMAP1 DSP MMU" {
        0x00 PREFETCH_REG     L0 off rw(DspMmu::rd, DspMmu::wr);
        0x04 WALKING_ST_REG   L0 off r(DspMmu::rd);
        0x08 CNTL_REG         L1 off rw(DspMmu::rd, DspMmu::wr);
        0x0C FAULT_AD_H_REG   L1 off r(DspMmu::rd);
        0x10 FAULT_AD_L_REG   L1 off r(DspMmu::rd);
        0x14 FAULT_ST_REG     L1 off r(DspMmu::rd);
        0x18 IT_ACK_REG       L1 off rw(DspMmu::rd, DspMmu::wr);
        0x1C TTB_H_REG        L0 off rw(DspMmu::rd, DspMmu::wr);
        0x20 TTB_L_REG        L0 off rw(DspMmu::rd, DspMmu::wr);
        0x24 LOCK_REG         L1 off rw(DspMmu::rd, DspMmu::wr);
        0x28 LD_TLB_REG       L1 off rw(DspMmu::rd, DspMmu::wr);
        0x2C CAM_H_REG        L1 off rw(DspMmu::rd, DspMmu::wr);
        0x30 CAM_L_REG        L1 off rw(DspMmu::rd, DspMmu::wr);
        0x34 RAM_H_REG        L1 off rw(DspMmu::rd, DspMmu::wr);
        0x38 RAM_L_REG        L1 off rw(DspMmu::rd, DspMmu::wr);
        0x3C GFLUSH_REG       L1 off rw(DspMmu::rd, DspMmu::wr);
        0x40 FLUSH_ENTRY_REG  L1 off rw(DspMmu::rd, DspMmu::wr);
        0x44 READ_CAM_H_REG   L1 off r(DspMmu::rd);
        0x48 READ_CAM_L_REG   L1 off r(DspMmu::rd);
        0x4C READ_RAM_H_REG   L1 off r(DspMmu::rd);
        0x50 READ_RAM_L_REG   L1 off r(DspMmu::rd);
        0x54 DSPMMU_IDLE_CTRL L0 off rw(DspMmu::rd, DspMmu::wr);
    }
}

impl Device for DspMmu {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.dsp.mmu`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.dsp.mmu",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(lanes::peek(u32::from(self.value(off & !3)), off, w))
    }

    /// Off, every register 0, no entry valid.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        self.acknowledge(&mut cx.fx);
        *self = DspMmu {
            n_faults: self.n_faults,
            ..DspMmu::new(self.irq)
        };
    }
}
