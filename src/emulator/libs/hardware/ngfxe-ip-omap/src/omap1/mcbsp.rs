// SPDX-License-Identifier: MPL-2.0

//! The buffered serial ports: McBSP2 at [`BASE`] on the MPU's bus, McBSP1 and McBSP3 among the DSP's peripherals
//! \[C:doc: SPRU708 §3 to §5\].
//!
//! TI's own guide to the block is not among this chip's manuals: SPRU708 gives the registers' offsets and resets and
//! the bits its examples set. The other bits are the family's \[S: the same block's fields on TI's DSPs\].
//!
//! **Sending.** With `SPCR2`'s `XRST` and `GRST` set and the port the clock's master (`PCR`'s `CLKXM`), a word written
//! to `DXR1` (its upper half to `DXR2` first) goes to the shift register as soon as that is free, and lasts `XWDLEN1`'s
//! bits at the generator's clock. `XRDY` says that `DXR` is free, `XEMPTY` 0 that nothing is left. Each time `XRDY`
//! rises the transmit interrupt and its DMA request pulse.
//!
//! **Receiving.** In the clock-stop mode, a serial master's, the device's word comes back as the port's own goes out
//! ([`Mcbsp::answer`]). Otherwise the far side gives words ([`Mcbsp::receive`]). A word `DRR` holds unread is not
//! replaced: `RFULL` says a word was lost.
//!
//! Not here: the frame generator's own rate, frames of more than one word, the companding, the channels' selection and
//! the pins as general ones: their registers keep what software writes. A port that is not the clock's master sends
//! nothing.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// McBSP2's base \[C:doc: SPRU708 table 32\].
pub const BASE: u32 = 0xFFFB_1000;
/// McBSP1's and McBSP3's in the MPU's map, through its port into the DSP \[C:doc: SPRU708 tables 5 and 16\].
pub const DSP_BASES: [u32; 2] = [0xE101_1800, 0xE101_7000];
/// A port's window.
pub const SIZE: u32 = 0x100;
/// The halfwords a port has.
pub const HALVES: usize = 31;

/// `DRR2`.
pub const DRR2: u32 = 0x00;
/// `DRR1`: a read frees both.
pub const DRR1: u32 = 0x02;
/// `DXR2`.
pub const DXR2: u32 = 0x04;
/// `DXR1`: a write sends both.
pub const DXR1: u32 = 0x06;
/// `SPCR2`.
pub const SPCR2: u32 = 0x08;
/// `SPCR1`.
pub const SPCR1: u32 = 0x0A;
/// `XCR1`.
pub const XCR1: u32 = 0x12;
/// `SRGR2`.
pub const SRGR2: u32 = 0x14;
/// `SRGR1`.
pub const SRGR1: u32 = 0x16;
/// `PCR0`.
pub const PCR: u32 = 0x24;

/// `SPCR1`'s and `SPCR2`'s bit 0: the receiver, or the transmitter, is out of reset.
pub const RST: u16 = 1 << 0;
/// `SPCR1`'s `RRDY` and `SPCR2`'s `XRDY`.
pub const RDY: u16 = 1 << 1;
/// `SPCR1`'s `RFULL`; `SPCR2`'s `XEMPTY`, active low.
pub const FULL: u16 = 1 << 2;
/// `SPCR2`'s `GRST`: the generator is out of reset.
pub const GRST: u16 = 1 << 6;
/// `SPCR1`'s `CLKSTP`'s upper bit: the clock-stop mode.
pub const CLKSTP: u16 = 1 << 12;
/// `PCR`'s `CLKXM`: the port drives the clock.
pub const CLKXM: u16 = 1 << 9;

/// A word as it goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    /// Its bits, the last in bit 0.
    pub data: u32,
    /// How many.
    pub bits: u8,
}

/// The nets a port pulses (wiring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct McbspNets {
    /// The transmitter's interrupt.
    pub tx_irq: Option<NetId>,
    /// The receiver's.
    pub rx_irq: Option<NetId>,
    /// The transmitter's DMA request.
    pub tx_dma: Option<NetId>,
    /// The receiver's.
    pub rx_dma: Option<NetId>,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, one copy a port.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mcbsp", STATE_VERSION);

/// A port.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "b->")]
pub struct Mcbsp {
    /// The nets it pulses.
    #[skip(wiring)]
    pub nets: McbspNets,
    /// The generator's input clock, `None` while it stands: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// The registers in address order, the two control registers' status bits 0.
    #[state]
    pub r: [u16; HALVES],
    /// `DXR` holds a word not yet in the shift register.
    #[state]
    waits: bool,
    /// A word is in the shift register ...
    #[state]
    pub busy: bool,
    /// ... until this time ...
    #[state]
    end: u64,
    /// ... and the device answers it with this.
    #[state]
    coming: u32,
    /// `RRDY`.
    #[state]
    pub ready: bool,
    /// `RFULL`.
    #[state]
    pub full: bool,
    /// Words sent.
    #[state]
    pub n_tx: u64,
    /// Words received.
    #[state]
    pub n_rx: u64,
    /// The word that started and the node has not taken.
    #[skip(transient)]
    out: Option<Word>,
}

impl Mcbsp {
    /// A port at its reset \[C:doc: SPRU708 table 32\].
    #[must_use]
    pub const fn new(nets: McbspNets) -> Mcbsp {
        let mut r = [0; HALVES];
        r[(SRGR2 / 2) as usize] = 0x2000;
        r[(SRGR1 / 2) as usize] = 0x0001;
        Mcbsp {
            nets,
            clock: None,
            r,
            waits: false,
            busy: false,
            end: 0,
            coming: 0,
            ready: false,
            full: false,
            n_tx: 0,
            n_rx: 0,
            out: None,
        }
    }

    const fn reg(&self, off: u32) -> u16 {
        self.r[(off / 2) as usize]
    }

    fn pulse(net: Option<NetId>, fx: &mut Effects) {
        if let Some(net) = net {
            fx.raise(net);
            fx.lower(net);
        }
    }

    /// Whether the transmitter sends.
    #[must_use]
    pub const fn sends(&self) -> bool {
        self.reg(SPCR2) & (RST | GRST) == RST | GRST && self.reg(PCR) & CLKXM != 0 && self.clock.is_some()
    }

    /// A word's bits, by `XWDLEN1`.
    const fn bits(&self) -> u8 {
        match self.reg(XCR1) >> 5 & 7 {
            0 => 8,
            1 => 12,
            2 => 16,
            3 => 20,
            4 => 24,
            _ => 32,
        }
    }

    /// The word that started since the last call: the node gives it to the device and calls [`Mcbsp::answer`] where
    /// that answers.
    pub const fn take_out(&mut self) -> Option<Word> {
        self.out.take()
    }

    /// The device's bits to the word taken.
    pub const fn answer(&mut self, v: u32) {
        self.coming = v;
    }

    /// A word off the line, the last bit in bit 0.
    pub fn receive(&mut self, v: u32, fx: &mut Effects) {
        if self.reg(SPCR1) & RST == 0 {
            return;
        }
        if self.ready {
            self.full = true;
            return;
        }
        self.r[(DRR1 / 2) as usize] = v as u16;
        self.r[(DRR2 / 2) as usize] = (v >> 16) as u16;
        self.ready = true;
        self.n_rx = self.n_rx.wrapping_add(1);
        Self::pulse(self.nets.rx_dma, fx);
        if self.reg(SPCR1) >> 4 & 3 == 0 {
            Self::pulse(self.nets.rx_irq, fx);
        }
    }

    /// The word in `DXR` into the shift register at `t`, if both are ready for it.
    fn start(&mut self, t: Time, fx: &mut Effects) {
        if !self.waits || self.busy || !self.sends() {
            return;
        }
        let bits = self.bits();
        let data = u32::from(self.reg(DXR1)) | u32::from(self.reg(DXR2)) << 16;
        let clocks = u64::from(bits) * (u64::from(self.reg(SRGR1) & 0xFF) + 1);
        self.waits = false;
        self.busy = true;
        self.end = self.clock.map_or(Time::NEVER.0, |c| c.edge_time(t, clocks).0);
        self.coming = 0;
        self.n_tx = self.n_tx.wrapping_add(1);
        self.out = Some(Word {
            data: data & u32::MAX >> (32 - u32::from(bits)),
            bits,
        });
        self.free(fx);
    }

    /// `XRDY` rose.
    fn free(&self, fx: &mut Effects) {
        Self::pulse(self.nets.tx_dma, fx);
        if self.reg(SPCR2) >> 4 & 3 == 0 {
            Self::pulse(self.nets.tx_irq, fx);
        }
    }

    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if !self.busy || self.end > t.0 {
            return;
        }
        self.busy = false;
        if self.reg(SPCR1) & CLKSTP != 0 {
            self.receive(self.coming, fx);
        }
        self.start(Time(self.end), fx);
    }

    /// The register at `off` (even), with no read's effect.
    #[must_use]
    pub const fn value(&self, off: u32) -> u16 {
        let v = self.reg(off);
        match off {
            SPCR1 => v | if self.ready { RDY } else { 0 } | if self.full { FULL } else { 0 },
            SPCR2 if v & RST != 0 => {
                v | if self.waits { 0 } else { RDY } | if self.waits || self.busy { FULL } else { 0 }
            }
            _ => v,
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let v = self.value(a.off & !1);
        if a.off & !1 == DRR1 {
            self.ready = false;
            self.full = false;
        }
        u32::from(v >> (8 * (a.off & 1)))
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let off = a.off & !1;
        let was = self.reg(off);
        let v = if a.size() == 1 {
            let at = 8 * (a.off & 1);
            was & !(0xFF << at) | (v as u16 & 0xFF) << at
        } else {
            v as u16
        };
        self.r[(off / 2) as usize] = match off {
            SPCR1 | SPCR2 => v & !(RDY | FULL),
            _ => v,
        };
        match off {
            DXR1 => self.waits = true,
            SPCR1 if v & RST == 0 => {
                self.ready = false;
                self.full = false;
            }
            SPCR2 if v & RST == 0 => {
                self.waits = false;
                self.busy = false;
            }
            SPCR2 if was & RST == 0 => self.free(fx),
            _ => {}
        }
        self.start(a.time, fx);
    }
}

regs! {
    /// A port's registers.
    pub const REGS: RegTable<Mcbsp> = "OMAP1 McBSP" {
        0x00 DRR2  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x02 DRR1  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x04 DXR2  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x06 DXR1  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x08 SPCR2 L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x0A SPCR1 L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x0C RCR2  L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x0E RCR1  L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x10 XCR2  L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x12 XCR1  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x14 SRGR2 L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x16 SRGR1 L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x18 MCR2  L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x1A MCR1  L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x1C RCERA L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x1E RCERB L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x20 XCERA L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x22 XCERB L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x24 PCR0  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x26 RCERC L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x28 RCERD L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x2A XCERC L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x2C XCERD L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x2E RCERE L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x30 RCERF L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x32 XCERE L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x34 XCERF L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x36 RCERG L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x38 RCERH L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x3A XCERG L0 off rw(Mcbsp::rd, Mcbsp::wr);
        0x3C XCERH L0 off rw(Mcbsp::rd, Mcbsp::wr);
    }
}

impl Device for Mcbsp {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.mcbsp`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.mcbsp",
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
        if off & !1 >= 2 * HALVES as u32 {
            return Some(0);
        }
        let v = u32::from(self.value(off & !1)) >> (8 * (off & 1));
        Some(if w == Width::W8 { v & 0xFF } else { v })
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = Mcbsp {
            clock: self.clock,
            n_tx: self.n_tx,
            n_rx: self.n_rx,
            ..Mcbsp::new(self.nets)
        };
    }
}

impl Timed for Mcbsp {
    fn next_due(&self) -> Time {
        if self.busy { Time(self.end) } else { Time::NEVER }
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
