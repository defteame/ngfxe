// SPDX-License-Identifier: MPL-2.0

//! The MicroWire interface at [`BASE`]: a serial master of up to 16 bits out, then up to 16 in, with two chip selects
//! \[C:doc: SPRU686\].
//!
//! `CSR`'s `START` sends the top `NB_BITS_WR` bits of `TDR`, then clocks `NB_BITS_RD` bits into `RDR`. In the
//! automatic mode a write of `TDR` starts it, with `CS_TOGGLE_TX_EN` under a chip select of its own. The transfer lasts
//! its bits at the reference over `SR3`'s divider over the chip select's; `CSRB` reads 1 as long, `RDRB` from its end
//! until `RDR` is read.
//!
//! The device is the board's: the node takes each transfer as it starts ([`Uwire::take_frame`]) and gives back what
//! the device answers ([`Uwire::answer`]), and hears of the chip selects ([`Uwire::take_selects`]). A device is always
//! ready: `CSx_CHK`'s wait is not here. The clock's edges and polarity change nothing. `CSRB`'s delay of up to three
//! clocks is not counted. A word written to `TDR` in a transfer waits for its end; a second one takes its place \[S\].
//!
//! With `IT_EN` a transfer raises two interrupts of the chip's: one for bits sent, one for bits clocked in \[C:doc:
//! SPRU686 §2.7; SPRS197 table 3-8\]. Both come at its end \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRU686 §1.1\].
pub const BASE: u32 = 0xFFFB_3000;
/// Its window.
pub const SIZE: u32 = 0x100;

/// `TDR`, written, and `RDR`, read.
pub const TDR: u32 = 0x00;
/// `CSR`.
pub const CSR: u32 = 0x04;
/// `SR1`.
pub const SR1: u32 = 0x08;
/// `SR2`.
pub const SR2: u32 = 0x0C;
/// `SR3`.
pub const SR3: u32 = 0x10;
/// `SR4`.
pub const SR4: u32 = 0x14;
/// `SR5`.
pub const SR5: u32 = 0x18;

/// `CSR`'s `CS_CMD`.
pub const CS_CMD: u16 = 1 << 12;
/// `CSR`'s `START`.
pub const START: u16 = 1 << 13;
/// `CSR`'s `CSRB`: a transfer is under way.
pub const CSRB: u16 = 1 << 14;
/// `CSR`'s `RDRB`: `RDR` is full.
pub const RDRB: u16 = 1 << 15;
/// `SR3`'s `CLK_EN`.
pub const CLK_EN: u16 = 1 << 0;
/// `SR5`'s `DMA_TX_EN`.
pub const DMA_TX_EN: u16 = 1 << 0;
/// `SR5`'s `IT_EN`.
pub const IT_EN: u16 = 1 << 1;
/// `SR5`'s `AUTO_TX_EN`.
pub const AUTO_TX_EN: u16 = 1 << 2;
/// `SR5`'s `CS_TOGGLE_TX_EN`.
pub const CS_TOGGLE_TX_EN: u16 = 1 << 3;

/// A transfer as the device sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The chip select: 0 or 3.
    pub select: u8,
    /// The bits sent, the last in bit 0 ...
    pub data: u16,
    /// ... and their number.
    pub sent: u8,
    /// The bits clocked in after them.
    pub wanted: u8,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("uwire", STATE_VERSION);

/// The interface.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "w->")]
pub struct Uwire {
    /// The nets its interrupts pulse: bits sent, bits clocked in (wiring).
    #[skip(wiring)]
    pub irq: [Option<NetId>; 2],
    /// The net its DMA request drives (wiring).
    #[skip(wiring)]
    pub dma: Option<NetId>,
    /// The reference clock, `None` while it stands: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// `TDR`.
    #[state]
    pub tdr: u16,
    /// `RDR`.
    #[state]
    pub rdr: u16,
    /// `CSR` but its two status bits and `START`.
    #[state]
    pub csr: u16,
    /// `SR1` to `SR5`.
    #[state]
    pub sr: [u16; 5],
    /// A word in `TDR` waits for the transfer's end, in the automatic mode.
    #[state]
    waits: bool,
    /// A transfer is under way ...
    #[state]
    pub busy: bool,
    /// ... until this time ...
    #[state]
    end: u64,
    /// ... sends bits ...
    #[state]
    sends: bool,
    /// ... and asks for some ...
    #[state]
    receives: bool,
    /// ... which are these.
    #[state]
    coming: u16,
    /// `RDRB`.
    #[state]
    pub full: bool,
    /// Whether the DMA request stands.
    #[state]
    asks: bool,
    /// Whether a chip select is active, as the board last heard ...
    #[state]
    selects: bool,
    /// ... and which, 0 or 3.
    #[state]
    selected: u8,
    /// Transfers so far.
    #[state]
    pub n_frames: u64,
    /// The transfer that started and the node has not taken.
    #[skip(transient)]
    frame: Option<Frame>,
    /// Whether the chip select moved since the node last asked.
    #[skip(transient)]
    select_moved: bool,
}

impl Uwire {
    /// The interface at its reset, what TI leaves undefined 0 \[S\].
    #[must_use]
    pub const fn new(irq: [Option<NetId>; 2], dma: Option<NetId>) -> Uwire {
        Uwire {
            irq,
            dma,
            clock: None,
            tdr: 0,
            rdr: 0,
            csr: 0,
            sr: [0; 5],
            waits: false,
            busy: false,
            end: 0,
            sends: false,
            receives: false,
            coming: 0,
            full: false,
            asks: false,
            selects: false,
            selected: 0,
            n_frames: 0,
            frame: None,
            select_moved: false,
        }
    }

    const fn sr5(&self) -> u16 {
        self.sr[4]
    }

    /// The chip select `CSR` names, 0 or 3; the two reserved ones as they are.
    const fn index(&self) -> u8 {
        (self.csr >> 10 & 3) as u8
    }

    /// Reference clocks a serial clock.
    const fn bit_clocks(&self) -> u64 {
        let internal = [2, 4, 7, 10][(self.sr[2] >> 1 & 3) as usize];
        let select = if self.index() == 3 {
            self.sr[1] >> 9
        } else {
            self.sr[0] >> 3
        };
        // the reserved divider as the last one
        internal * [2, 4, 8, 8][(select & 3) as usize]
    }

    /// The transfer that started since the last call: the node gives it to the device and calls [`Uwire::answer`].
    pub const fn take_frame(&mut self) -> Option<Frame> {
        self.frame.take()
    }

    /// Whether a transfer at the chip select `select` has started that the node has not taken, or a word waits to start
    /// one.
    #[must_use]
    pub const fn starts_at(&self, select: u8) -> bool {
        let started = match &self.frame {
            Some(f) => f.select == select,
            None => false,
        };
        started || self.waits && self.index() == select
    }

    /// The device's bits to the transfer taken, the last in bit 0.
    pub const fn answer(&mut self, v: u16) {
        if self.receives {
            self.coming = v;
        }
    }

    /// The chip select's new state, if it moved since the last call: the one active, if any.
    pub const fn take_selects(&mut self) -> Option<Option<u8>> {
        if !self.select_moved {
            return None;
        }
        self.select_moved = false;
        Some(if self.selects { Some(self.selected) } else { None })
    }

    /// Everything due by `t`.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if !self.busy || self.end > t.0 {
            return;
        }
        let end = Time(self.end);
        self.busy = false;
        let moved = [self.sends, self.receives];
        if core::mem::take(&mut self.receives) {
            let v = self.coming;
            self.rdr = v;
            self.full = true;
        }
        if self.sr5() & IT_EN != 0 {
            for net in self
                .irq
                .into_iter()
                .zip(moved)
                .filter_map(|(net, on)| net.filter(|_| on))
            {
                fx.raise(net);
                fx.lower(net);
            }
        }
        if self.waits {
            self.start(end);
        }
        self.settle(fx);
    }

    /// Starts a transfer at `t`, which ends at once where it has no bits or no clock.
    fn start(&mut self, t: Time) {
        let sent = (self.csr >> 5 & 0x1F).min(16) as u8;
        let wanted = (self.csr & 0x1F).min(16) as u8;
        self.waits = false;
        let bits = u64::from(sent) + u64::from(wanted);
        let Some(clock) = self.clock.filter(|_| self.sr[2] & CLK_EN != 0 && bits != 0) else {
            return;
        };
        self.busy = true;
        self.end = clock.edge_time(t, bits * self.bit_clocks()).0;
        self.sends = sent != 0;
        self.receives = wanted != 0;
        self.coming = 0;
        self.n_frames += 1;
        self.frame = Some(Frame {
            select: self.index(),
            data: (u32::from(self.tdr) >> (16 - u32::from(sent))) as u16,
            sent,
            wanted,
        });
    }

    /// The chip select and the DMA request follow the state.
    fn settle(&mut self, fx: &mut Effects) {
        let toggles = self.sr5() & (AUTO_TX_EN | CS_TOGGLE_TX_EN) == AUTO_TX_EN | CS_TOGGLE_TX_EN;
        let on = if toggles { self.busy } else { self.csr & CS_CMD != 0 };
        let which = if on { self.index() } else { 0 };
        if (on, which) != (self.selects, self.selected) {
            (self.selects, self.selected) = (on, which);
            self.select_moved = true;
        }
        let asks = self.sr5() & (AUTO_TX_EN | DMA_TX_EN) == AUTO_TX_EN | DMA_TX_EN && !self.waits;
        if asks != self.asks {
            self.asks = asks;
            if let Some(net) = self.dma {
                if asks {
                    fx.raise(net);
                } else {
                    fx.lower(net);
                }
            }
        }
    }

    /// The register at `off`, with no read's effect.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        (match off & !3 {
            TDR => self.rdr,
            CSR => self.csr | if self.busy { CSRB } else { 0 } | if self.full { RDRB } else { 0 },
            n @ SR1..=SR5 => self.sr[((n - SR1) / 4) as usize],
            _ => 0,
        }) as u32
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let v = self.value(a.off);
        if a.off & !3 == TDR {
            self.full = false;
        }
        lanes::read(v, a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        match a.off & !3 {
            TDR => {
                self.tdr = lanes::merge(u32::from(self.tdr), a, v) as u16;
                if self.sr5() & AUTO_TX_EN != 0 {
                    self.waits = true;
                    // a word taken frees the slot: the request falls and rises
                    self.settle(fx);
                    if !self.busy {
                        self.start(a.time);
                    }
                }
            }
            CSR => {
                let v = lanes::merge(u32::from(self.csr), a, v) as u16;
                self.csr = v & 0x1FFF;
                if v & START != 0 && self.sr5() & AUTO_TX_EN == 0 && !self.busy {
                    self.settle(fx);
                    self.start(a.time);
                }
            }
            off => {
                const BITS: [u16; 5] = [0x003F, 0x0FC0, 0x0007, 0x0001, 0x000F];
                let n = ((off - SR1) / 4) as usize;
                self.sr[n] = lanes::merge(u32::from(self.sr[n]), a, v) as u16 & BITS[n];
            }
        }
        self.settle(fx);
    }
}

regs! {
    /// The interface's registers.
    pub const REGS: RegTable<Uwire> = "OMAP1 MicroWire" {
        0x00 TDR_RDR L1 off rw(Uwire::rd, Uwire::wr);
        0x04 CSR     L1 off rw(Uwire::rd, Uwire::wr);
        0x08 SR1     L1 off rw(Uwire::rd, Uwire::wr);
        0x0C SR2     L1 off rw(Uwire::rd, Uwire::wr);
        0x10 SR3     L1 off rw(Uwire::rd, Uwire::wr);
        0x14 SR4     L0 off rw(Uwire::rd, Uwire::wr);
        0x18 SR5     L1 off rw(Uwire::rd, Uwire::wr);
    }
}

impl Device for Uwire {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.uwire`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.uwire",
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

    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        *self = Uwire {
            clock: self.clock,
            asks: self.asks,
            selects: self.selects,
            selected: self.selected,
            n_frames: self.n_frames,
            ..Uwire::new(self.irq, self.dma)
        };
        self.settle(&mut cx.fx);
    }
}

impl Timed for Uwire {
    fn next_due(&self) -> Time {
        if self.busy { Time(self.end) } else { Time::NEVER }
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
