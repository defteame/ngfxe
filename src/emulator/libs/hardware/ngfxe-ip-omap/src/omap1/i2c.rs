// SPDX-License-Identifier: MPL-2.0

//! The I2C controller at [`BASE`], as the bus's master \[C:doc: SPRU681B §2\].
//!
//! `I2C_CON`'s `STT` sends a start and the address of `I2C_SA`, then `I2C_CNT` bytes go out of the four-byte FIFO or
//! into it, a byte taking nine SCL periods of `(SCLL + 6 + SCLH + 6) × (PSC + 1)` reference clocks. A FIFO with
//! nothing to send, or no room, holds the bus (`XUDF`, `ROVR`). After the last byte comes the stop, if `STP` asked for
//! one; else the bus is held for another start.
//!
//! The devices are the board's: the node takes each byte as it starts ([`I2c::take_op`]) and gives back the device's
//! answer ([`I2c::answer`]). No device stretches the clock.
//!
//! Each event sets its flag in `I2C_STAT` and asks for the interrupt where `I2C_IE` has it on. `I2C_IV` reads the first
//! asking event's code and takes its question back; `NACK`'s and `ARDY`'s flags go with it, `RRDY`'s and `XRDY`'s stay
//! as long as there is a word to read, or room for one \[C:doc: §2.7.3\]. The line stays up from the first question to
//! the read, then drops and rises again for the next \[C:doc: §2.7.4\]: TI calls the interrupt an edge, Symbian sets
//! its handler to a level \[C:fw\], and both work. A word written that leaves room for one still wanted asks again
//! \[S\]. The DMA requests pulse as `RRDY` and `XRDY` rise \[C:doc: §2.6\].
//!
//! The slave's side, the repeat mode, the 10-bit addresses, the arbitration and the system test are not here: nothing
//! else masters the board's bus. `RM` counts as 0 \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRS197 table 3-24\].
pub const BASE: u32 = 0xFFFB_3800;
/// Its window.
pub const SIZE: u32 = 0x100;
/// The FIFO's bytes.
pub const FIFO: usize = 4;

/// `I2C_REV`, read-only: [`VERSION`].
pub const REV: u32 = 0x00;
/// `I2C_IE`.
pub const IE: u32 = 0x04;
/// `I2C_STAT`, read-only.
pub const STAT: u32 = 0x08;
/// `I2C_IV`: a read clears the flag it names.
pub const IV: u32 = 0x0C;
/// `I2C_BUF`.
pub const BUF: u32 = 0x14;
/// `I2C_CNT`.
pub const CNT: u32 = 0x18;
/// `I2C_DATA`.
pub const DATA: u32 = 0x1C;
/// `I2C_CON`.
pub const CON: u32 = 0x24;
/// `I2C_OA`.
pub const OA: u32 = 0x28;
/// `I2C_SA`.
pub const SA: u32 = 0x2C;
/// `I2C_PSC`.
pub const PSC: u32 = 0x30;
/// `I2C_SCLL`.
pub const SCLL: u32 = 0x34;
/// `I2C_SCLH`.
pub const SCLH: u32 = 0x38;
/// `I2C_SYSTEST`.
pub const SYSTEST: u32 = 0x3C;

/// The interrupt flags, in `I2C_IE`'s and `I2C_STAT`'s bits: `I2C_IV`'s code is the bit's number and one.
pub mod flag {
    /// `NACK`: a device did not acknowledge.
    pub const NACK: u16 = 1 << 1;
    /// `ARDY`: the transfer programmed is done.
    pub const ARDY: u16 = 1 << 2;
    /// `RRDY`: received data waits.
    pub const RRDY: u16 = 1 << 3;
    /// `XRDY`: data to send is wanted.
    pub const XRDY: u16 = 1 << 4;
}
/// `I2C_STAT`'s other bits.
pub mod status {
    /// `XUDF`: the sender waits for data.
    pub const XUDF: u16 = 1 << 10;
    /// `ROVR`: the receiver waits for room.
    pub const ROVR: u16 = 1 << 11;
    /// `BB`: the bus is taken.
    pub const BB: u16 = 1 << 12;
    /// `SBD`: the last read gave one byte.
    pub const SBD: u16 = 1 << 15;
}
/// What `I2C_REV` reads: version 1.1 \[C:doc: SPRS197 table 3-24\].
pub const VERSION: u16 = 0x11;
/// `I2C_CON`'s bits.
pub mod con {
    /// `STT`.
    pub const STT: u16 = 1 << 0;
    /// `STP`.
    pub const STP: u16 = 1 << 1;
    /// `TRX`.
    pub const TRX: u16 = 1 << 9;
    /// `MST`.
    pub const MST: u16 = 1 << 10;
    /// `BE`.
    pub const BE: u16 = 1 << 14;
    /// `I2C_EN`.
    pub const EN: u16 = 1 << 15;
}
/// `I2C_BUF`'s `XDMA_EN`.
pub const XDMA_EN: u16 = 1 << 7;
/// `I2C_BUF`'s `RDMA_EN`.
pub const RDMA_EN: u16 = 1 << 15;

/// What the controller does on the bus, as the board sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// A start, or another without a stop, with a 7-bit address: the answer's `ack` says a device has it.
    Start {
        /// The address.
        address: u8,
        /// Whether the device sends.
        read: bool,
    },
    /// A byte to the device: the answer's `ack` is its own.
    Write(u8),
    /// A byte from the device, the answer's `data`.
    Read {
        /// Whether the controller asks for another.
        more: bool,
    },
    /// A stop: no answer.
    Stop,
}

/// The transfer's phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// The bus is free.
    #[default]
    Idle = 0,
    /// The address goes out.
    Address = 1,
    /// A byte crosses.
    Data = 2,
    /// The FIFO has nothing to send, or no room.
    Starved = 3,
    /// The bytes are done, or one was refused: the bus is held for software.
    Held = 4,
}

impl ngfxe_emu_state::Wire<u32> for Phase {
    fn to_wire(&self) -> u32 {
        *self as u32
    }
    fn from_wire(w: u32) -> Option<Phase> {
        [Phase::Idle, Phase::Address, Phase::Data, Phase::Starved, Phase::Held]
            .get(w as usize)
            .copied()
    }
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("i2c", STATE_VERSION);

/// The nets the controller drives: the interrupt a level, the DMA's requests pulses (wiring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct I2cNets {
    /// Its interrupt.
    pub irq: Option<NetId>,
    /// Its transmitter's DMA request.
    pub tx_dma: Option<NetId>,
    /// Its receiver's.
    pub rx_dma: Option<NetId>,
}

/// The controller.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "i->")]
pub struct I2c {
    /// The nets it drives.
    #[skip(wiring)]
    pub nets: I2cNets,
    /// The reference clock, `None` while it stands: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// `I2C_IE`.
    #[state]
    pub ie: u16,
    /// `I2C_STAT`'s interrupt flags.
    #[state]
    pub flags: u16,
    /// The events that ask, not yet read from `I2C_IV`.
    #[state]
    asking: u16,
    /// Whether the interrupt's line is up.
    #[state]
    line: bool,
    /// `I2C_BUF`.
    #[state]
    pub buf: u16,
    /// `I2C_CNT` as written.
    #[state]
    pub cnt: u16,
    /// The bytes left to cross.
    #[state]
    pub left: u16,
    /// `I2C_CON`.
    #[state]
    pub con: u16,
    /// `I2C_OA`.
    #[state]
    pub oa: u16,
    /// `I2C_SA`.
    #[state]
    pub sa: u16,
    /// `I2C_PSC`.
    #[state]
    pub psc: u8,
    /// `I2C_SCLL`.
    #[state]
    pub scll: u8,
    /// `I2C_SCLH`.
    #[state]
    pub sclh: u8,
    /// `I2C_SYSTEST`.
    #[state]
    pub systest: u16,
    /// The FIFO's bytes, the oldest first.
    #[state]
    fifo: [u8; FIFO],
    /// How many.
    #[state]
    n: u8,
    /// What an empty FIFO's read gives: the last one's data.
    #[state]
    last: u16,
    /// `SBD`.
    #[state]
    single: bool,
    /// Where the transfer is.
    #[state]
    #[wire(enum8)]
    pub phase: Phase,
    /// Whether it sends.
    #[state]
    sends: bool,
    /// When the byte under way ends.
    #[state]
    end: u64,
    /// The device acknowledges the byte under way.
    #[state]
    ack: bool,
    /// The byte it gives.
    #[state]
    data: u8,
    /// Bytes that crossed, addresses among them.
    #[state]
    pub n_bytes: u64,
    /// What started and the node has not taken, a stop then a start at most.
    #[skip(transient)]
    ops: [Option<Op>; 2],
}

fn pulse(net: Option<NetId>, fx: &mut Effects) {
    if let Some(net) = net {
        fx.raise(net);
        fx.lower(net);
    }
}

impl I2c {
    /// The controller at its reset \[C:doc: tables 4 to 22\].
    #[must_use]
    pub const fn new(nets: I2cNets) -> I2c {
        I2c {
            nets,
            clock: None,
            ie: 0,
            flags: 0,
            asking: 0,
            line: false,
            buf: 0,
            cnt: 0,
            left: 0,
            con: 0,
            oa: 0,
            sa: 0x03FF,
            psc: 0,
            scll: 0,
            sclh: 0,
            systest: 0,
            fifo: [0; FIFO],
            n: 0,
            last: 0,
            single: false,
            phase: Phase::Idle,
            sends: false,
            end: 0,
            ack: false,
            data: 0,
            n_bytes: 0,
            ops: [None; 2],
        }
    }

    /// What the controller did on the bus since the last call, in order: the node gives each to the devices and calls
    /// [`I2c::answer`] for a start and a byte.
    pub const fn take_op(&mut self) -> Option<Op> {
        let first = self.ops[0].take();
        self.ops[0] = self.ops[1].take();
        first
    }

    /// The devices' answer to the start or byte taken: whether one acknowledges, and the byte it gives.
    pub const fn answer(&mut self, ack: bool, data: u8) {
        self.ack = ack;
        self.data = data;
    }

    fn op(&mut self, op: Op) {
        let at = usize::from(self.ops[0].is_some());
        self.ops[at] = Some(op);
        if op != Op::Stop {
            // nobody answers: no device, the line high
            self.ack = false;
            self.data = 0xFF;
        }
    }

    /// The reference clocks an SCL period takes.
    fn scl(&self) -> u64 {
        (u64::from(self.scll) + 6 + u64::from(self.sclh) + 6) * (u64::from(self.psc) + 1)
    }

    /// `t` and `periods` of SCL; never where the clock stands.
    fn after(&self, t: Time, periods: u64) -> u64 {
        self.clock
            .map_or(Time::NEVER.0, |c| c.edge_time(t, periods * self.scl()).0)
    }

    /// Raises flags: each new one asks for the interrupt, and a data flag pulses its DMA request in its place.
    fn flag(&mut self, f: u16, fx: &mut Effects) {
        let new = f & !self.flags;
        self.flags |= f;
        self.asking |= new;
        if new & flag::RRDY != 0 && self.buf & RDMA_EN != 0 {
            pulse(self.nets.rx_dma, fx);
        }
        if new & flag::XRDY != 0 && self.buf & XDMA_EN != 0 {
            pulse(self.nets.tx_dma, fx);
        }
        self.settle(fx);
    }

    /// Takes flags back, and their questions.
    fn unflag(&mut self, f: u16, fx: &mut Effects) {
        self.flags &= !f;
        self.asking &= !f;
        self.settle(fx);
    }

    /// The interrupt's line follows the questions.
    fn settle(&mut self, fx: &mut Effects) {
        let on = self.asking & self.ie != 0;
        if on == self.line {
            return;
        }
        self.line = on;
        match self.nets.irq {
            Some(net) if on => fx.raise(net),
            Some(net) => fx.lower(net),
            None => {}
        }
    }

    /// A start at `t`: the bus taken, the address out.
    fn start(&mut self, t: Time, fx: &mut Effects) {
        self.sends = self.con & con::TRX != 0;
        self.con &= !con::STT;
        self.left = self.cnt;
        if self.sends {
            // a word written before the start may hold a byte more than go
            self.n = u16::from(self.n).min(self.cnt) as u8;
        }
        self.phase = Phase::Address;
        self.end = self.after(t, 10);
        self.op(Op::Start {
            address: (self.sa & 0x7F) as u8,
            read: !self.sends,
        });
        self.want(fx);
    }

    /// The bus let go.
    fn stop(&mut self) {
        self.con &= !(con::STP | con::MST);
        self.phase = Phase::Idle;
        self.op(Op::Stop);
    }

    /// `XRDY` while bytes beyond the FIFO's are to be sent and a word has room.
    fn want(&mut self, fx: &mut Effects) {
        if self.sends && u16::from(self.n) < self.left && usize::from(self.n) + 2 <= FIFO {
            self.flag(flag::XRDY, fx);
        } else {
            self.unflag(flag::XRDY, fx);
        }
    }

    /// The next byte at `t`, or what comes after the last.
    fn next(&mut self, t: Time, fx: &mut Effects) {
        self.phase = Phase::Data;
        if self.left == 0 {
            let stops = self.con & con::STP != 0;
            if stops {
                self.stop();
            } else {
                self.phase = Phase::Held;
            }
            // a receiver's last bytes come before it is done
            if self.sends || self.n == 0 || !stops {
                self.flag(flag::ARDY, fx);
            }
            return;
        }
        if self.sends {
            if self.n == 0 {
                self.phase = Phase::Starved;
                return;
            }
            let b = self.fifo[0];
            self.fifo.rotate_left(1);
            self.n -= 1;
            self.op(Op::Write(b));
        } else {
            if usize::from(self.n) == FIFO {
                self.phase = Phase::Starved;
                return;
            }
            self.op(Op::Read { more: self.left > 1 });
        }
        self.left -= 1;
        self.end = self.after(t, 9);
        self.want(fx);
    }

    /// The byte that ends by `t`.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if !matches!(self.phase, Phase::Address | Phase::Data) || self.end > t.0 {
            return;
        }
        let end = Time(self.end);
        self.n_bytes += 1;
        let received = self.phase == Phase::Data && !self.sends;
        if received {
            self.fifo[usize::from(self.n) % FIFO] = self.data;
            self.n += 1;
            if self.n.is_multiple_of(2) || self.left == 0 {
                self.flag(flag::RRDY, fx);
            }
        } else if !self.ack {
            self.phase = Phase::Held;
            self.flag(flag::NACK, fx);
            return;
        }
        self.next(end, fx);
    }

    /// The register at `off`, with no read's effect.
    #[must_use]
    pub fn value(&self, off: u32) -> u32 {
        u32::from(match off & !3 {
            REV => VERSION,
            IE => self.ie,
            STAT => self.stat(),
            IV => self.vector(),
            BUF => self.buf,
            CNT if self.phase == Phase::Idle => self.cnt,
            CNT => self.left,
            DATA => self.front().0,
            CON => self.con,
            OA => self.oa,
            SA => self.sa,
            PSC => u16::from(self.psc),
            SCLL => u16::from(self.scll),
            SCLH => u16::from(self.sclh),
            SYSTEST => self.systest,
            _ => 0,
        })
    }

    fn stat(&self) -> u16 {
        let mut v = self.flags;
        if self.phase != Phase::Idle {
            v |= status::BB;
        }
        if self.phase == Phase::Starved {
            v |= if self.sends { status::XUDF } else { status::ROVR };
        }
        if self.single {
            v |= status::SBD;
        }
        v
    }

    /// The first asking event's code, 0 for none.
    const fn vector(&self) -> u16 {
        if self.asking == 0 {
            0
        } else {
            self.asking.trailing_zeros() as u16 + 1
        }
    }

    /// What a read of the FIFO gives, and the bytes it takes.
    const fn front(&self) -> (u16, u8) {
        let big = self.con & con::BE != 0;
        match self.n {
            0 => (self.last, 0),
            1 if big => ((self.fifo[0] as u16) << 8, 1),
            1 => (self.fifo[0] as u16, 1),
            _ if big => (u16::from_be_bytes([self.fifo[0], self.fifo[1]]), 2),
            _ => (u16::from_le_bytes([self.fifo[0], self.fifo[1]]), 2),
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let v = self.value(a.off);
        match a.off & !3 {
            IV => {
                let read = self.asking & self.asking.wrapping_neg();
                // the line drops for a moment even where another event asks
                let left = core::mem::take(&mut self.asking) & !read;
                self.settle(fx);
                self.asking = left;
                self.unflag(read & (flag::NACK | flag::ARDY), fx);
                if read == flag::ARDY {
                    self.single = false;
                }
            }
            DATA if !self.sends => self.taken(a.time, fx),
            _ => {}
        }
        lanes::read(v, a)
    }

    /// The receive FIFO's front read.
    fn taken(&mut self, t: Time, fx: &mut Effects) {
        let (v, bytes) = self.front();
        if bytes == 0 {
            return;
        }
        self.last = v;
        self.single = bytes == 1;
        self.fifo.rotate_left(usize::from(bytes));
        self.n -= bytes;
        if self.n < 2 && (self.n == 0 || self.left != 0) {
            self.unflag(flag::RRDY, fx);
        } else if self.buf & RDMA_EN != 0 {
            pulse(self.nets.rx_dma, fx);
        }
        match self.phase {
            Phase::Starved => self.next(t, fx),
            Phase::Idle if self.n == 0 => self.flag(flag::ARDY, fx),
            _ => {}
        }
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        if a.off & !3 == DATA {
            self.put(a, v, fx);
            return;
        }
        let v = lanes::merge(self.value(a.off), a, v) as u16;
        match a.off & !3 {
            IE => {
                self.ie = v & 0x1F;
                self.settle(fx);
            }
            BUF => {
                self.buf = v & (RDMA_EN | XDMA_EN);
                // a DMA's data flag interrupts no more
                if v & RDMA_EN != 0 {
                    self.ie &= !flag::RRDY;
                }
                if v & XDMA_EN != 0 {
                    self.ie &= !flag::XRDY;
                }
                self.settle(fx);
            }
            CNT => {
                self.cnt = v;
                self.left = v;
            }
            CON => self.con_wr(v, a.time, fx),
            OA => self.oa = v & 0x3FF,
            SA => self.sa = v & 0x3FF,
            PSC => self.psc = v as u8,
            SCLL => self.scll = v as u8,
            SCLH => self.sclh = v as u8,
            _ => self.systest = v & 0xF00F,
        }
    }

    /// `I2C_CON` written: the module off is in reset, a start or a stop where the bus is the master's.
    fn con_wr(&mut self, v: u16, t: Time, fx: &mut Effects) {
        self.con = v & 0xCF07;
        if v & con::EN == 0 {
            if self.phase != Phase::Idle {
                self.op(Op::Stop);
            }
            self.phase = Phase::Idle;
            self.unflag(!0, fx);
            self.single = false;
            self.n = 0;
            return;
        }
        if v & con::MST == 0 || !matches!(self.phase, Phase::Idle | Phase::Held) {
            return;
        }
        if v & con::STT != 0 {
            self.start(t, fx);
        } else if v & con::STP != 0 && self.phase == Phase::Held {
            self.n = 0;
            self.stop();
        }
    }

    /// `I2C_DATA` written: a word's bytes in the order `BE` gives, only as many as are still to go.
    fn put(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        let bytes = if self.con & con::BE != 0 {
            (v as u16).to_be_bytes()
        } else {
            (v as u16).to_le_bytes()
        };
        let count = if a.size() == 1 { 1 } else { 2 };
        let bytes = if a.size() == 1 { [v as u8, 0] } else { bytes };
        if usize::from(self.n) + count > FIFO {
            return;
        }
        for b in &bytes[..count] {
            // before a start nothing says how many go
            if self.phase != Phase::Idle && u16::from(self.n) >= self.left {
                break;
            }
            self.fifo[usize::from(self.n)] = *b;
            self.n += 1;
        }
        self.unflag(flag::XRDY, fx);
        if self.phase == Phase::Starved && self.sends {
            self.next(a.time, fx);
        } else if self.phase != Phase::Idle {
            self.want(fx);
        }
    }
}

regs! {
    /// The controller's registers.
    pub const REGS: RegTable<I2c> = "OMAP1 I2C" {
        0x00 I2C_REV     L0 off r(I2c::rd);
        0x04 I2C_IE      L1 off rw(I2c::rd, I2c::wr);
        0x08 I2C_STAT    L1 off r(I2c::rd);
        0x0C I2C_IV      L1 off r(I2c::rd);
        0x14 I2C_BUF     L1 off rw(I2c::rd, I2c::wr);
        0x18 I2C_CNT     L1 off rw(I2c::rd, I2c::wr);
        0x1C I2C_DATA    L1 off rw(I2c::rd, I2c::wr);
        0x24 I2C_CON     L1 off rw(I2c::rd, I2c::wr);
        0x28 I2C_OA      L0 off rw(I2c::rd, I2c::wr);
        0x2C I2C_SA      L1 off rw(I2c::rd, I2c::wr);
        0x30 I2C_PSC     L1 off rw(I2c::rd, I2c::wr);
        0x34 I2C_SCLL    L1 off rw(I2c::rd, I2c::wr);
        0x38 I2C_SCLH    L1 off rw(I2c::rd, I2c::wr);
        0x3C I2C_SYSTEST L0 off rw(I2c::rd, I2c::wr);
    }
}

impl Device for I2c {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.i2c`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.i2c",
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
        let taken = self.phase != Phase::Idle;
        *self = I2c {
            clock: self.clock,
            line: self.line,
            n_bytes: self.n_bytes,
            ..I2c::new(self.nets)
        };
        self.settle(&mut cx.fx);
        if taken {
            self.op(Op::Stop);
        }
    }
}

impl Timed for I2c {
    fn next_due(&self) -> Time {
        if matches!(self.phase, Phase::Address | Phase::Data) {
            Time(self.end)
        } else {
            Time::NEVER
        }
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
