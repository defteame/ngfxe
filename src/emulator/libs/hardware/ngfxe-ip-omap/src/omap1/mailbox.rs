// SPDX-License-Identifier: MPL-2.0

//! The four mailboxes between the MPU and the DSP, the MPU's side at [`BASE`] \[C:doc: SPRU683A §1.1\].
//!
//! Each holds a data word and a command word. The sender's write of the command sets the mailbox's flag, which holds
//! the receiver's interrupt until the receiver reads the command. The words are the sender's to write, and a flag the
//! sender's to read: here the other processor's access is refused or reads 0 \[S: the manual says "can only be"\]. The
//! sender reads its own words back \[S\].
//!
//! The MPU's two outgoing mailboxes' interrupts are the DSP's to take ([`Mailbox::flags`]). The DSP's side is
//! [`Mailbox::dsp_read`] and [`Mailbox::dsp_write`].

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, Width};

/// Its base in the MPU's map \[C:doc: SPRU683A table 1\].
pub const BASE: u32 = 0xFFFC_F000;
/// Its window.
pub const SIZE: u32 = 0x100;
/// The mailboxes: the MPU's two to the DSP, then the DSP's two to the MPU.
pub const BOXES: usize = 4;
/// The first of the DSP's.
pub const TO_MPU: usize = 2;

/// Each mailbox's data word, command word and flag.
const PLACES: [[u32; 3]; BOXES] = [
    [0x00, 0x04, 0x18],
    [0x24, 0x28, 0x2C],
    [0x08, 0x0C, 0x1C],
    [0x10, 0x14, 0x20],
];

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mailbox", STATE_VERSION);

/// Which of a mailbox's registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The data word.
    Data,
    /// The command word.
    Command,
    /// The flag.
    Flag,
}

/// The mailboxes.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "m->")]
pub struct Mailbox {
    /// The nets the DSP's two drive at the MPU (wiring).
    #[skip(wiring)]
    pub irqs: [Option<NetId>; 2],
    /// The data words.
    #[state]
    pub data: [u16; BOXES],
    /// The command words.
    #[state]
    pub command: [u16; BOXES],
    /// The flags, a bit each.
    #[state]
    pub flags: u8,
    /// Commands sent, a mailbox each.
    #[state]
    pub n_sent: [u64; BOXES],
}

impl Mailbox {
    /// The mailboxes at their reset, the DSP's two on `irqs`.
    #[must_use]
    pub const fn new(irqs: [Option<NetId>; 2]) -> Mailbox {
        Mailbox {
            irqs,
            data: [0; BOXES],
            command: [0; BOXES],
            flags: 0,
            n_sent: [0; BOXES],
        }
    }

    /// The mailbox and the part at `off`.
    #[must_use]
    pub fn place(off: u32) -> Option<(usize, Part)> {
        PLACES.iter().enumerate().find_map(|(n, p)| {
            let k = p.iter().position(|o| *o == off & !3)?;
            Some((n, [Part::Data, Part::Command, Part::Flag][k]))
        })
    }

    /// Whether the MPU sends through mailbox `n`.
    const fn mpus(n: usize) -> bool {
        n < TO_MPU
    }

    /// Part `p` of mailbox `n` as the MPU (`mpu`) or the DSP reads it, with no read's effect.
    const fn value(&self, n: usize, p: Part, mpu: bool) -> u16 {
        match p {
            Part::Data => self.data[n],
            Part::Command => self.command[n],
            Part::Flag if Self::mpus(n) == mpu => (self.flags >> n & 1) as u16,
            Part::Flag => 0,
        }
    }

    fn set_flag(&mut self, n: usize, on: bool, fx: &mut Effects) {
        if (self.flags >> n & 1 != 0) == on {
            return;
        }
        self.flags ^= 1 << n;
        if n >= TO_MPU
            && let Some(net) = self.irqs[n - TO_MPU]
        {
            if on {
                fx.raise(net);
            } else {
                fx.lower(net);
            }
        }
    }

    fn take(&mut self, n: usize, p: Part, mpu: bool, fx: &mut Effects) -> u16 {
        let v = self.value(n, p, mpu);
        if p == Part::Command && Self::mpus(n) != mpu {
            self.set_flag(n, false, fx);
        }
        v
    }

    fn put(&mut self, n: usize, p: Part, mpu: bool, v: u16, fx: &mut Effects) {
        if Self::mpus(n) != mpu || p == Part::Flag {
            fx.count_ro_write();
        } else if p == Part::Data {
            self.data[n] = v;
        } else {
            self.command[n] = v;
            self.n_sent[n] = self.n_sent[n].wrapping_add(1);
            self.set_flag(n, true, fx);
        }
    }

    /// The DSP reads part `p` of mailbox `n`.
    pub fn dsp_read(&mut self, n: usize, p: Part, fx: &mut Effects) -> u16 {
        self.take(n, p, false, fx)
    }

    /// The DSP writes part `p` of mailbox `n`.
    pub fn dsp_write(&mut self, n: usize, p: Part, v: u16, fx: &mut Effects) {
        self.put(n, p, false, v, fx);
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        Self::place(a.off).map_or(0, |(n, p)| lanes::read(u32::from(self.take(n, p, true, fx)), a))
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if let Some((n, p)) = Self::place(a.off) {
            let v = lanes::merge(u32::from(self.value(n, p, true)), a, v);
            self.put(n, p, true, v as u16, fx);
        }
    }
}

regs! {
    /// The MPU's registers.
    pub const REGS: RegTable<Mailbox> = "OMAP1 mailboxes" {
        0x00 ARM2DSP1      L1 off rw(Mailbox::rd, Mailbox::wr);
        0x04 ARM2DSP1b     L1 off rw(Mailbox::rd, Mailbox::wr);
        0x08 DSP2ARM1      L1 off r(Mailbox::rd);
        0x0C DSP2ARM1b     L1 off r(Mailbox::rd);
        0x10 DSP2ARM2      L1 off r(Mailbox::rd);
        0x14 DSP2ARM2b     L1 off r(Mailbox::rd);
        0x18 ARM2DSP1_Flag L1 off r(Mailbox::rd);
        0x1C DSP2MPU1_Flag L1 off r(Mailbox::rd);
        0x20 DSP2MPU2_Flag L1 off r(Mailbox::rd);
        0x24 ARM2DSP2      L1 off rw(Mailbox::rd, Mailbox::wr);
        0x28 ARM2DSP2b     L1 off rw(Mailbox::rd, Mailbox::wr);
        0x2C ARM2DSP2_Flag L1 off r(Mailbox::rd);
    }
}

impl Device for Mailbox {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.mailbox`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.mailbox",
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
        Some(Self::place(off).map_or(0, |(n, p)| lanes::peek(u32::from(self.value(n, p, true)), off, w)))
    }

    /// Every word 0, every flag down.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        for n in 0..BOXES {
            self.set_flag(n, false, &mut cx.fx);
        }
        *self = Mailbox {
            n_sent: self.n_sent,
            ..Mailbox::new(self.irqs)
        };
    }
}
