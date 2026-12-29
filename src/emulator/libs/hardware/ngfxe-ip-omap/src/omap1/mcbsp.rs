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
//! **The far side as the master** ([`Far`]) drives the bit clock and the frame syncs, as an audio codec does
//! \[C:doc: SPRU708 §3.4\]. The word in the shift register starts at the next frame sync, and that frees `DXR`; the
//! frame's further words follow by their lengths. The port gives them out with a mark at each frame's first
//! ([`Word::first`]). A frame that comes with nothing to send repeats the last word on the line: here it is none. For
//! the receiver the node lays the line's bits at each frame sync ([`Mcbsp::take_frame`], [`Mcbsp::line`]) and the port
//! cuts them into the frame's words, each received as its last bit comes. While `RFULL` stands the receiver waits, and
//! starts again with a whole frame \[S\].
//!
//! Not here: the frame generator's own rate, a master's frames of more than one word, the companding, the channels'
//! selection and the pins as general ones: their registers keep what software writes.

use alloc::vec::Vec;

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
/// `RCR2`.
pub const RCR2: u32 = 0x0C;
/// `RCR1`.
pub const RCR1: u32 = 0x0E;
/// `XCR2`.
pub const XCR2: u32 = 0x10;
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
/// Its `CLKRM`: the receiver's.
pub const CLKRM: u16 = 1 << 8;
/// Its `FSXM`: the port drives the transmitter's frame sync.
pub const FSXM: u16 = 1 << 11;
/// Its `FSRM`: the receiver's.
pub const FSRM: u16 = 1 << 10;
/// `XCR2`'s and `RCR2`'s `XPHASE` and `RPHASE`: a frame has a second phase.
pub const PHASE: u16 = 1 << 15;

/// A word as it goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    /// Its bits, the last in bit 0.
    pub data: u32,
    /// How many.
    pub bits: u8,
    /// The first of a frame.
    pub first: bool,
    /// When it starts; a frame's first at the frame's sync.
    pub at: Time,
}

/// What is known of a word to come, where a port sends without a pause ([`Mcbsp::steady`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steady {
    /// It starts no sooner than this.
    pub by: Time,
    /// The shortest time from one word's start to the next one's, in master ticks.
    pub apart: u64,
    /// Whether each word raises the transmitter's interrupt too.
    pub told: bool,
}

/// The clocks of a far side that is the master (wiring): `None` while one stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Far {
    /// The bit clock.
    pub bit: Option<ClockDomain>,
    /// The transmitter's frame syncs, counted from the master's time 0.
    pub tx: Option<ClockDomain>,
    /// The receiver's.
    pub rx: Option<ClockDomain>,
}

/// A frame's words by its two control registers: each phase's word length and count, and the delay of the first bit.
#[derive(Clone, Copy)]
struct Shape {
    one: u16,
    two: u16,
}

impl Shape {
    /// Word `k`'s bits; `None` past the frame's last.
    const fn bits(self, k: u16) -> Option<u8> {
        let first = word_count(self.one);
        if k < first {
            Some(word_bits(self.one))
        } else if self.two & PHASE != 0 && k < first + word_count(self.two) {
            Some(word_bits(self.two))
        } else {
            None
        }
    }

    /// The bits from the frame's sync to word `k`'s first.
    fn before(self, k: u16) -> u64 {
        u64::from(self.two & 3) + (0..k).filter_map(|n| self.bits(n)).map(u64::from).sum::<u64>()
    }
}

/// A phase's words, by a control register's `FRLEN`.
const fn word_count(r: u16) -> u16 {
    (r >> 8 & 0x7F) + 1
}

/// A word's bits, by a control register's `WDLEN`.
const fn word_bits(r: u16) -> u8 {
    match r >> 5 & 7 {
        0 => 8,
        1 => 12,
        2 => 16,
        3 => 20,
        4 => 24,
        _ => 32,
    }
}

/// The first edge of `clock` after `t`.
fn edge_after(clock: &ClockDomain, t: u64) -> u64 {
    clock.edge_time(Time::ZERO, clock.edges_by(Time::ZERO, Time(t)) + 1).0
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
    /// The far side's clocks, the node's to give, again after a load.
    #[skip(derived)]
    pub far: Far,
    /// The registers in address order, the two control registers' status bits 0.
    #[state]
    pub r: [u16; HALVES],
    /// `DXR` holds a word not yet in the shift register.
    #[state]
    waits: bool,
    /// A word is in the shift register ...
    #[state]
    pub busy: bool,
    /// ... until this time, or to start at it where the far side is the master ...
    #[state]
    end: u64,
    /// ... and the device answers it with this.
    #[state]
    coming: u32,
    /// The word that starts then.
    #[state]
    shift: u32,
    /// The words of the transmitter's frame that have started: 0 between two frames ...
    #[state]
    tx_word: u16,
    /// ... which began at this time.
    #[state]
    tx_frame: u64,
    /// The receiver's frame: 0 while it waits for the sync, else one more than the words that came ...
    #[state]
    rx_word: u16,
    /// ... since it began at this time ...
    #[state]
    rx_frame: u64,
    /// ... the next one, or the sync, at this one ...
    #[state]
    rx_next: u64,
    /// ... and the line's bits from its first, that one on top.
    #[state]
    line: u64,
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
    /// The words that started and the node has not taken.
    #[skip(transient)]
    out: Vec<Word>,
    /// A receiver's frame began and the node has not laid the line's bits.
    #[skip(transient)]
    opened: bool,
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
            far: Far {
                bit: None,
                tx: None,
                rx: None,
            },
            r,
            waits: false,
            busy: false,
            end: 0,
            coming: 0,
            shift: 0,
            tx_word: 0,
            tx_frame: 0,
            rx_word: 0,
            rx_frame: 0,
            rx_next: u64::MAX,
            line: 0,
            ready: false,
            full: false,
            n_tx: 0,
            n_rx: 0,
            out: Vec::new(),
            opened: false,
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

    /// Whether the transmitter's clock and frames are the far side's.
    const fn follows(&self) -> bool {
        self.reg(PCR) & (CLKXM | FSXM) == 0
    }

    /// Whether the transmitter sends.
    #[must_use]
    pub const fn sends(&self) -> bool {
        if self.follows() {
            return self.reg(SPCR2) & RST != 0 && self.far.tx.is_some() && self.far.bit.is_some();
        }
        self.reg(SPCR2) & (RST | GRST) == RST | GRST && self.reg(PCR) & CLKXM != 0 && self.clock.is_some()
    }

    /// Whether the receiver takes the far side's frames.
    const fn hears(&self) -> bool {
        self.reg(SPCR1) & (RST | CLKSTP) == RST
            && self.reg(PCR) & (CLKRM | FSRM) == 0
            && self.far.rx.is_some()
            && self.far.bit.is_some()
    }

    const fn tx_shape(&self) -> Shape {
        Shape {
            one: self.reg(XCR1),
            two: self.reg(XCR2),
        }
    }

    const fn rx_shape(&self) -> Shape {
        Shape {
            one: self.reg(RCR1),
            two: self.reg(RCR2),
        }
    }

    /// The registers the clock the port drives follows from.
    #[must_use]
    pub const fn generator(&self) -> [u16; 3] {
        [self.reg(PCR), self.reg(SPCR2), self.reg(SRGR1)]
    }

    /// The bit clock the port drives, by its generator.
    #[must_use]
    pub fn drives(&self) -> Option<ClockDomain> {
        if self.reg(PCR) & CLKXM == 0 || self.reg(SPCR2) & GRST == 0 {
            return None;
        }
        let (num, den) = self.clock?.ratio();
        ClockDomain::new(num * (u64::from(self.reg(SRGR1) & 0xFF) + 1), den)
    }

    /// A word that started since the last call: the node gives it to the device and calls [`Mcbsp::answer`] where that
    /// answers.
    pub fn take_out(&mut self) -> Option<Word> {
        (!self.out.is_empty()).then(|| self.out.remove(0))
    }

    /// Whether a frame of the far side's began for the receiver since the last call: the node answers with
    /// [`Mcbsp::line`].
    pub const fn take_frame(&mut self) -> bool {
        core::mem::replace(&mut self.opened, false)
    }

    /// The line's bits from the frame's first word on, that one's first on top.
    pub const fn line(&mut self, bits: u64) {
        self.line = bits;
    }

    /// The far side's clocks are `far` from `t` on.
    pub fn set_far(&mut self, far: Far, t: Time, fx: &mut Effects) {
        if far == self.far {
            return;
        }
        self.catch_up(t, fx);
        self.far = far;
        if self.busy && self.follows() {
            self.end = self.starts(t);
        }
        self.listen(t);
        self.start(t, fx);
    }

    /// What is known of the `n`-th word from now on, the word in the shift register the first: `None` unless the port
    /// sends in a far master's frames, has the word after that one too, and hears nothing.
    #[must_use]
    pub fn steady(&self, n: u64) -> Option<Steady> {
        let sends = self.follows() && self.sends() && self.busy && self.waits;
        if !sends || self.rx_next != Time::NEVER.0 {
            return None;
        }
        let (bit, frames) = (self.far.bit?, self.far.tx?);
        let shape = self.tx_shape();
        let words = (0..).take_while(|k| shape.bits(*k).is_some()).count() as u16;
        // the frame of the word in the shift register
        let from = if self.tx_word == 0 { self.end } else { self.tx_frame };
        let whole = (u64::from(self.tx_word) + n.saturating_sub(1)) / u64::from(words);
        let by = if whole == 0 {
            Time(self.end)
        } else {
            frames.edge_time(Time::ZERO, frames.edges_by(Time::ZERO, Time(from)) + whole)
        };
        // from a word to the next of its frame, and from the last one to the next frame
        let ticks = |bits: u64| bit.edge_time(Time::ZERO, bits).0;
        let last = frames
            .edge_time(Time::ZERO, 1)
            .0
            .saturating_sub(ticks(shape.before(words - 1)));
        let apart = (0..words - 1).filter_map(|k| shape.bits(k)).map(|b| ticks(b.into()));
        Some(Steady {
            by,
            apart: apart.fold(last, u64::min),
            told: self.reg(SPCR2) >> 4 & 3 == 0 && self.nets.tx_irq.is_some(),
        })
    }

    /// When the word in the shift register starts, from `t` on.
    fn starts(&self, t: Time) -> u64 {
        let (Some(bit), Some(frames)) = (self.far.bit, self.far.tx) else {
            return Time::NEVER.0;
        };
        if self.tx_word == 0 {
            edge_after(&frames, t.0)
        } else {
            let bits = self.tx_shape().before(self.tx_word);
            bit.edge_time(Time(self.tx_frame), bits).0.max(t.0)
        }
    }

    /// The receiver waits for a frame's sync from `t` on, if it takes any.
    fn listen(&mut self, t: Time) {
        self.rx_word = 0;
        self.rx_next = match self.far.rx {
            Some(frames) if self.hears() => edge_after(&frames, t.0),
            _ => Time::NEVER.0,
        };
    }

    /// The word in the shift register starts, the far side the master.
    fn go(&mut self, fx: &mut Effects) {
        let t = self.end;
        let shape = self.tx_shape();
        let first = self.tx_word == 0;
        if first {
            self.tx_frame = t;
        }
        let bits = shape.bits(self.tx_word).unwrap_or(16);
        self.tx_word = if shape.bits(self.tx_word + 1).is_some() {
            self.tx_word + 1
        } else {
            0
        };
        self.busy = false;
        self.n_tx = self.n_tx.wrapping_add(1);
        self.out.push(Word {
            data: self.shift & u32::MAX >> (32 - u32::from(bits)),
            bits,
            first,
            at: Time(t),
        });
        self.start(Time(t), fx);
    }

    /// What the receiver waited for is there: a frame's sync, or a word's last bit.
    fn come(&mut self, fx: &mut Effects) {
        let t = self.rx_next;
        let shape = self.rx_shape();
        if self.rx_word == 0 {
            (self.rx_frame, self.rx_word, self.opened) = (t, 1, true);
        } else {
            let k = self.rx_word - 1;
            let from = shape.before(k) - shape.before(0);
            let bits = shape.bits(k).unwrap_or(16);
            let v = self.line.checked_shl(from as u32).unwrap_or(0) >> (64 - u32::from(bits));
            self.receive(v as u32, fx);
            if self.full {
                // nothing more until the software reads
                (self.rx_word, self.rx_next) = (0, Time::NEVER.0);
                return;
            }
            if shape.bits(self.rx_word).is_none() {
                self.listen(Time(t));
                return;
            }
            self.rx_word += 1;
        }
        self.rx_next = match self.far.bit {
            Some(bit) => bit.edge_time(Time(self.rx_frame), shape.before(self.rx_word)).0,
            None => Time::NEVER.0,
        };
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

    /// The two halves of `DXR`.
    fn held(&self) -> u32 {
        u32::from(self.reg(DXR1)) | u32::from(self.reg(DXR2)) << 16
    }

    /// The word in `DXR` as the clock's master sends it, and its bits.
    fn outgoing(&self) -> (u32, u8) {
        let bits = word_bits(self.reg(XCR1));
        (self.held() & u32::MAX >> (32 - u32::from(bits)), bits)
    }

    /// The word the port sent last as its clock's master, and its bits: `DXR` holds it until software writes the next.
    /// `None` before the first, and while the next waits.
    #[must_use]
    pub fn last_word(&self) -> Option<(u32, u8)> {
        (self.n_tx != 0 && !self.waits).then(|| self.outgoing())
    }

    /// The word in `DXR` into the shift register at `t`, if both are ready for it.
    fn start(&mut self, t: Time, fx: &mut Effects) {
        if !self.waits || self.busy || !self.sends() {
            return;
        }
        if self.follows() {
            if self.tx_word != 0 && self.starts(Time::ZERO) < t.0 {
                // the frame went by without it
                self.tx_word = 0;
            }
            (self.waits, self.busy, self.shift) = (false, true, self.held());
            self.end = self.starts(t);
            self.free(fx);
            return;
        }
        let (data, bits) = self.outgoing();
        let clocks = u64::from(bits) * (u64::from(self.reg(SRGR1) & 0xFF) + 1);
        self.waits = false;
        self.busy = true;
        self.end = self.clock.map_or(Time::NEVER.0, |c| c.edge_time(t, clocks).0);
        self.coming = 0;
        self.n_tx = self.n_tx.wrapping_add(1);
        self.out.push(Word {
            data,
            bits,
            first: true,
            at: t,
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
        loop {
            let tx = if self.busy { self.end } else { Time::NEVER.0 };
            let due = tx.min(self.rx_next);
            if due > t.0 || due == Time::NEVER.0 {
                return;
            }
            if self.rx_next < tx {
                self.come(fx);
            } else if self.follows() {
                self.go(fx);
            } else {
                self.busy = false;
                if self.reg(SPCR1) & CLKSTP != 0 {
                    self.receive(self.coming, fx);
                }
                self.start(Time(self.end), fx);
            }
        }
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
            let stood = self.full;
            self.ready = false;
            self.full = false;
            if stood {
                self.listen(a.time);
            }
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
                self.listen(a.time);
            }
            SPCR1 if was & RST == 0 => self.listen(a.time),
            SPCR2 if v & RST == 0 => {
                self.waits = false;
                self.busy = false;
                self.tx_word = 0;
            }
            // `XRDY` rises once: here, or, with a word put into `DXR` before, as that one leaves it
            SPCR2 if was & RST == 0 && !self.waits => self.free(fx),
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
        0x0C RCR2  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x0E RCR1  L1 off rw(Mcbsp::rd, Mcbsp::wr);
        0x10 XCR2  L1 off rw(Mcbsp::rd, Mcbsp::wr);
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
            far: self.far,
            n_tx: self.n_tx,
            n_rx: self.n_rx,
            ..Mcbsp::new(self.nets)
        };
    }
}

impl Timed for Mcbsp {
    fn next_due(&self) -> Time {
        let tx = if self.busy { self.end } else { Time::NEVER.0 };
        Time(tx.min(self.rx_next))
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
