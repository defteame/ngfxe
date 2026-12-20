// SPDX-License-Identifier: MPL-2.0

//! CCP, the PDA generation's camera port: the sensor's frames and lines in, at `0x0C3CA000` (`0x40` bytes) on TIKU's
//! die \[C:fw\].
//!
//! Fifteen 32-bit registers from `+0x00` are named \[C:fw: Nokia's register database, the TIKU EDGE device\]; the
//! firmware also uses a sixteenth, [`R3C`].
//!
//! In the firmware \[C:fw: the 6230's 05.50, the camera driver\], the port's start (`0x42044`) writes `BUSCLKENR`,
//! `LNR`, `CLR` and the sync codes (line start and end `FF000000` and `FF000001`, frame start and end `FF000002` and
//! `FF000003`), then reads `STATUSR` and sets every bit of `STATUSMASKR`. `CR` is not reached. For each picture:
//!
//! - the driver reads `STATUSR` and clears `STATUSMASKR` bit 3; the port's interrupt then comes with a picture's end
//!   ([`FRAME_END`]). Its handler (`0x24E14`) reads `STATUSR`, masks everything and reads `STATUSR` again;
//! - it empties the FIFO (`0x42024`: `FIFODATAR` read until it gives 0, 64 times at most), starts the copy engine on
//!   the FIFO for the next picture and goes on only if `STATUSR` bits 12–11 read 3: between pictures ([`BETWEEN`])
//!   \[D\];
//! - when the copy ends (`0x24C84`) it wants bits 12–11 at 3 again and bits 6, 8, 9 and 10, the errors, clear.
//!
//! The 7610's driver \[C:fw: 4.0421.4's `camxpdd.pdd`\], with the port at `0x0C121000` on WD2's die, writes the same
//! registers and unmasks a picture's start as well as its end (`STATUSMASKR` ← `0xFFE7`, `0x503E4548`;
//! [`FRAME_START`], [`FRAME_END`]). Its handler (`0x503E2F40`) queues the picture's work on the start; on the end it
//! stops the copy engine and takes the picture's length from the words the engine was still to move. It does not read
//! bits 12–11.
//!
//! The model: `STATUSR`'s low eleven bits are events, which a read clears \[D: the driver reads the register before it
//! unmasks, and does not read what it gets\]. The port's interrupt is a level, high while an event waits unmasked
//! ([`Ccp::asserted`]) \[C:run: the driver's handler writes no acknowledge to the interrupt controller; with a latched
//! line it was entered again at once, for ever\]: reading the status or masking the event drops it. Bits 12–11 read 3
//! between pictures and 0 while one comes in. The port itself holds no pixels: the node moves a picture from the sensor
//! through the copy engine when it ends ([`Ccp::frame_start`], [`Ccp::frame_end`]), so `FIFODATAR` reads 0, empty, and
//! no error comes \[S\]. The sync codes and `CR` are latches.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

use crate::lanes::{lanes, merge, peek_lanes};

/// The block's base \[C:fw\].
pub const BASE: u32 = 0x0C3C_A000;
/// The block's window in bytes \[C:fw\].
pub const SPAN: u32 = 0x40;
/// Its registers: one a word.
pub const NREGS: usize = (SPAN >> 2) as usize;

/// `LNR`.
pub const LNR: u32 = 0x00;
/// `CLR`.
pub const CLR: u32 = 0x04;
/// `FSCMR`: the frame start code, its `M` register (the names' pair \[D\]).
pub const FSCMR: u32 = 0x08;
/// `FSCLR`: the frame start code, its `L` register.
pub const FSCLR: u32 = 0x0C;
/// `FECMR`: the frame end code, its `M` register (the names' pair \[D\]).
pub const FECMR: u32 = 0x10;
/// `FECLR`: the frame end code, its `L` register.
pub const FECLR: u32 = 0x14;
/// `LSCMR`: the line start code, its `M` register (the names' pair \[D\]).
pub const LSCMR: u32 = 0x18;
/// `LSCLR`: the line start code, its `L` register.
pub const LSCLR: u32 = 0x1C;
/// `LECMR`: the line end code, its `M` register (the names' pair \[D\]).
pub const LECMR: u32 = 0x20;
/// `LECLR`: the line end code, its `L` register.
pub const LECLR: u32 = 0x24;
/// `CR` (not reached).
pub const CR: u32 = 0x28;
/// `FIFODATAR`, read-only: the pixels.
pub const FIFODATAR: u32 = 0x2C;
/// `STATUSR`, read-only.
pub const STATUSR: u32 = 0x30;
/// `STATUSMASKR`.
pub const STATUSMASKR: u32 = 0x34;
/// `BUSCLKENR`: the camera bus's clock enable.
pub const BUSCLKENR: u32 = 0x38;
/// The register at `+0x3C`, named by its offset since Nokia's register database names none there. The firmware sets and
/// then clears its bit 0, each a read-modify-write, before each picture \[C:fw\]: a strobe of something \[U\].
pub const R3C: u32 = 0x3C;

/// `STATUSR`'s event for a picture's end \[C:fw: the one the driver unmasks\].
pub const FRAME_END: u32 = 1 << 3;
/// `STATUSR`'s event for a picture's start \[C:fw: the 7610's driver unmasks it with the end's; the 6230's keeps it
/// masked\].
pub const FRAME_START: u32 = 1 << 4;
/// `STATUSR`'s bits 12–11, both set between pictures.
pub const BETWEEN: u32 = 3 << 11;
/// `STATUSR`'s events: the bits `STATUSMASKR` masks (the driver's `0x3FF`) and the error above them, bit 10.
const EVENTS: u32 = 0x7FF;

/// The section's version.
pub const STATE_VERSION: u32 = 2;
/// The block's section leaf (`tiku.ccp` on the node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("ccp", STATE_VERSION);

/// The camera port.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, Default, PartialEq, Eq)]
pub struct Ccp {
    /// Every register's latch, indexed `off >> 2` (`STATUSR` and `FIFODATAR` unused).
    #[state]
    pub reg: [u32; NREGS],
    /// Writes per register, the model's count; a reset keeps them.
    #[state]
    pub n_wr: [u64; NREGS],
    /// The events no read has cleared.
    #[state]
    events: u32,
    /// A picture is coming in.
    #[state]
    receiving: bool,
    /// Pictures that ended.
    #[state]
    pub n_frames: u64,
}

impl Ccp {
    /// The port: every latch 0.
    #[must_use]
    pub const fn new() -> Ccp {
        Ccp {
            reg: [0; NREGS],
            n_wr: [0; NREGS],
            events: 0,
            receiving: false,
            n_frames: 0,
        }
    }

    /// The interrupt line's level: an event waits unmasked.
    #[must_use]
    pub const fn asserted(&self) -> bool {
        self.events & !self.reg[(STATUSMASKR >> 2) as usize] != 0
    }

    /// Whether the port's bus clock is on (`BUSCLKENR` bit 0): without it no picture comes in.
    #[must_use]
    pub const fn clocked(&self) -> bool {
        self.reg[(BUSCLKENR >> 2) as usize] & 1 != 0
    }

    /// Whether a picture is coming in.
    #[must_use]
    pub const fn receiving(&self) -> bool {
        self.receiving
    }

    /// A picture starts coming in: its event.
    pub const fn frame_start(&mut self) {
        self.receiving = true;
        self.events |= FRAME_START;
    }

    /// The picture ended: its event.
    pub const fn frame_end(&mut self) {
        self.receiving = false;
        self.n_frames = self.n_frames.wrapping_add(1);
        self.events |= FRAME_END;
    }

    /// The sensor went away: nothing comes in and nothing waits.
    pub const fn lost(&mut self) {
        self.receiving = false;
    }

    /// The register at `off` (word-aligned) as read: its latch; `STATUSR` the events and whether a picture is coming
    /// in; `FIFODATAR` 0, empty.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        let off = off & !3;
        if off == STATUSR {
            return self.events & EVENTS | if self.receiving { 0 } else { BETWEEN };
        }
        if off == FIFODATAR || off >= SPAN {
            return 0;
        }
        self.reg[(off >> 2) as usize]
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes(self.value(a.off), a)
    }

    fn status_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let v = self.rd(a, fx);
        self.events = 0;
        v
    }

    fn wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let i = ((a.off & !3) >> 2) as usize;
        if let (Some(r), Some(n)) = (self.reg.get(i).copied(), self.n_wr.get(i).copied()) {
            self.reg[i] = merge(r, a, v);
            self.n_wr[i] = n.wrapping_add(1);
        }
    }

    fn clock_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.wr(a, fx, v);
        // the port's clock starts or stops the sensor's pictures
        fx.touch();
    }
}

regs! {
    /// The port's registers at their offsets.
    pub const REGS: RegTable<Ccp> = "PDA CCP" {
        0x00 LNR         L0 off rw(Ccp::rd, Ccp::wr);
        0x04 CLR         L0 off rw(Ccp::rd, Ccp::wr);
        0x08 FSCMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x0C FSCLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x10 FECMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x14 FECLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x18 LSCMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x1C LSCLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x20 LECMR       L0 off rw(Ccp::rd, Ccp::wr);
        0x24 LECLR       L0 off rw(Ccp::rd, Ccp::wr);
        0x28 CR          L0 off rw(Ccp::rd, Ccp::wr);
        0x2C FIFODATAR   L0 off r(Ccp::rd);
        0x30 STATUSR     L1 off r(Ccp::status_rd);
        0x34 STATUSMASKR L1 off rw(Ccp::rd, Ccp::wr);
        0x38 BUSCLKENR   L1 off rw(Ccp::rd, Ccp::clock_wr);
        0x3C R3C         L0 off rw(Ccp::rd, Ccp::wr);
    }
}

impl Device for Ccp {
    const FIDELITY: Fidelity = Fidelity {
        device: "pda.ccp",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(peek_lanes(self.value(off), off, w))
    }

    /// Every latch 0 \[S\], no event and no picture; the counters survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reg = [0; NREGS];
        self.events = 0;
        self.receiving = false;
    }
}
