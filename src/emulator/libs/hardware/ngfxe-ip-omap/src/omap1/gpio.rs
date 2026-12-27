// SPDX-License-Identifier: MPL-2.0

//! The 16 general-purpose pins the MPU and the DSP share, the MPU's side at [`BASE`] \[C:doc: SPRU679A §1\].
//!
//! `PIN_CONTROL_REG` gives each pin to one of the two processors, at reset to the MPU. A processor reads and writes
//! only its own pins' bits. `DIRECTION_CONTROL_REG`'s ones are inputs. An input that changes the way its
//! `INTERRUPT_CONTROL_REG` bit asks (1 rising, 0 falling) sets its `INTERRUPT_STATUS_REG` bit, which a 1 written
//! clears; the interrupt line stands while an unmasked status bit does.
//!
//! TI calls a pin's input bit undefined while the pin is an output: here it is the output's level \[S\]. A masked pin's
//! edge still sets its status bit \[S: the manual says the mask stops the request\]. Inputs count at once: their
//! capture of four peripheral clocks \[C:doc: §1.2\] is not counted. An input nobody drives reads 0 \[S: the pins'
//! pull-downs\].
//!
//! The DSP's side of the block is not here.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, Width};

/// Its base in the MPU's map \[C:doc: SPRU679A table 1\].
pub const BASE: u32 = 0xFFFC_E000;
/// Its window.
pub const SIZE: u32 = 0x100;

/// `DATA_INPUT_REG`.
pub const DATA_INPUT: u32 = 0x00;
/// `DATA_OUTPUT_REG`.
pub const DATA_OUTPUT: u32 = 0x04;
/// `DIRECTION_CONTROL_REG`: 1 an input.
pub const DIRECTION: u32 = 0x08;
/// `INTERRUPT_CONTROL_REG`: 1 a rising edge.
pub const INTERRUPT_CONTROL: u32 = 0x0C;
/// `INTERRUPT_MASK_REG`: 1 masked.
pub const INTERRUPT_MASK: u32 = 0x10;
/// `INTERRUPT_STATUS_REG`.
pub const INTERRUPT_STATUS: u32 = 0x14;
/// `PIN_CONTROL_REG`: 1 the MPU's.
pub const PIN_CONTROL: u32 = 0x18;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("gpio", STATE_VERSION);

/// The block's MPU side.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "g->")]
pub struct Gpio {
    /// The net its interrupt drives (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// `DATA_OUTPUT_REG`.
    #[state]
    pub out: u16,
    /// `DIRECTION_CONTROL_REG`.
    #[state]
    pub dir: u16,
    /// `INTERRUPT_CONTROL_REG`.
    #[state]
    pub rising: u16,
    /// `INTERRUPT_MASK_REG`.
    #[state]
    pub mask: u16,
    /// `INTERRUPT_STATUS_REG`.
    #[state]
    pub status: u16,
    /// `PIN_CONTROL_REG`.
    #[state]
    pub mpu: u16,
    /// The levels the board drives.
    #[state]
    pub input: u16,
    /// Whether the interrupt line stands.
    #[state]
    pub line: bool,
    /// Pins whose drive the last write changed, for the node to pass on.
    #[skip(transient)]
    moved: u16,
}

impl Gpio {
    /// The block at its reset \[C:doc: tables 2 to 8\], its interrupt on `irq`.
    #[must_use]
    pub const fn new(irq: Option<NetId>) -> Gpio {
        Gpio {
            irq,
            out: 0xFFFF,
            dir: 0xFFFF,
            rising: 0xFFFF,
            mask: 0xFFFF,
            status: 0,
            mpu: 0xFFFF,
            input: 0,
            line: false,
            moved: 0,
        }
    }

    /// How the chip drives pin `pin`: its level, or `None` while it is an input or the DSP's.
    #[must_use]
    pub const fn driven(&self, pin: u32) -> Option<bool> {
        let bit = 1u16 << (pin & 15);
        if self.dir & bit == 0 && self.mpu & bit != 0 {
            Some(self.out & bit != 0)
        } else {
            None
        }
    }

    /// The pins (a bit each) whose drive changed since the node last asked, once.
    pub const fn take_moved(&mut self) -> u16 {
        let m = self.moved;
        self.moved = 0;
        m
    }

    /// The level the board holds `pin` at.
    #[must_use]
    pub const fn held(&self, pin: u32) -> bool {
        self.input & 1u16 << (pin & 15) != 0
    }

    /// The board drives pin `pin` to `level`.
    pub fn drive(&mut self, pin: u32, level: bool, fx: &mut Effects) {
        let bit = 1u16 << (pin & 15);
        if (self.input & bit != 0) == level {
            return;
        }
        self.input ^= bit;
        if self.dir & self.mpu & bit != 0 && (self.rising & bit != 0) == level {
            self.status |= bit;
            self.settle(fx);
        }
    }

    /// The interrupt line follows the status and the mask.
    fn settle(&mut self, fx: &mut Effects) {
        let line = self.status & !self.mask & self.mpu != 0;
        if line == self.line {
            return;
        }
        self.line = line;
        if let Some(net) = self.irq {
            if line {
                fx.raise(net);
            } else {
                fx.lower(net);
            }
        }
    }

    /// The register at `off`, as the MPU reads it.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        (match off & !3 {
            DATA_INPUT => (self.input & self.dir | self.out & !self.dir) & self.mpu,
            DATA_OUTPUT => self.out,
            DIRECTION => self.dir,
            INTERRUPT_CONTROL => self.rising,
            INTERRUPT_MASK => self.mask,
            INTERRUPT_STATUS => self.status & self.mpu,
            PIN_CONTROL => self.mpu,
            _ => 0,
        }) as u32
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.value(a.off), a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let off = a.off & !3;
        // a status byte not written clears nothing
        let old = if off == INTERRUPT_STATUS { 0 } else { self.value(off) };
        let v = lanes::merge(old, a, v) as u16;
        let own = |old: u16| old & !self.mpu | v & self.mpu;
        let before = (self.out | self.dir, self.dir);
        match off {
            DATA_OUTPUT => self.out = own(self.out),
            DIRECTION => self.dir = own(self.dir),
            INTERRUPT_CONTROL => self.rising = own(self.rising),
            INTERRUPT_MASK => self.mask = own(self.mask),
            INTERRUPT_STATUS => self.status &= !(v & self.mpu),
            _ => {
                self.moved |= (self.mpu ^ v) & !self.dir;
                self.mpu = v;
            }
        }
        self.moved |= (before.0 ^ (self.out | self.dir) | before.1 ^ self.dir) & self.mpu;
        self.settle(fx);
    }
}

regs! {
    /// The MPU's registers.
    pub const REGS: RegTable<Gpio> = "OMAP1 GPIO" {
        0x00 DATA_INPUT_REG        L1 off r(Gpio::rd);
        0x04 DATA_OUTPUT_REG       L1 off rw(Gpio::rd, Gpio::wr);
        0x08 DIRECTION_CONTROL_REG L1 off rw(Gpio::rd, Gpio::wr);
        0x0C INTERRUPT_CONTROL_REG L1 off rw(Gpio::rd, Gpio::wr);
        0x10 INTERRUPT_MASK_REG    L1 off rw(Gpio::rd, Gpio::wr);
        0x14 INTERRUPT_STATUS_REG  L1 off rw(Gpio::rd, Gpio::wr);
        0x18 PIN_CONTROL_REG       L1 off rw(Gpio::rd, Gpio::wr);
    }
}

impl Device for Gpio {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.gpio`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.gpio",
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
        Some(lanes::peek(self.value(off), off, w))
    }

    /// The registers' reset; the board drives on.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        let was = self.clone();
        *self = Gpio {
            input: was.input,
            line: was.line,
            moved: was.moved | !was.dir,
            ..Gpio::new(was.irq)
        };
        self.settle(&mut cx.fx);
    }
}
