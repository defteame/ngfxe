// SPDX-License-Identifier: MPL-2.0

//! The MMC/SD host controller at [`BASE`], with nothing in its slot \[C:doc: SPRU680\].
//!
//! A write of `MMC_CMD`'s low byte sends a command: 48 bits, behind 80 clocks of a high line where `INIT` asks for
//! them \[C:doc: §1.7.1; the 48 bits are the MMC specification's\]. A clock is `MMC_CON`'s divider of the 48 MHz
//! reference. A command without a response ends in `END_OF_CMD`. One with a response waits for a card: none answers,
//! and `MMC_CTO` clocks later comes `CMD_TIMEOUT`, or nothing at all where `MMC_CTO` is 0 or the response is an R5
//! \[C:doc: §1.7.6\].
//!
//! `MMC_CON`'s `POWER_UP` off is the pseudo reset: the flags fall, a command stops and a write of `MMC_CMD` sends
//! nothing \[C:doc: §1.7.3\]. A flag falls where software writes 1 to it; the interrupt stands as long as a flag does
//! that `MMC_IE` lets through.
//!
//! Without a clock, or in a mode other than MMC/SD, no command goes out; one written during another takes its place;
//! one under way ends by the clock it started with \[S\]. No card means no response, no data and no request to the
//! DMA: the response registers read 0, `MMC_DATA` takes words and gives 0, and the SPI modes and the system test are
//! kept bits.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRU680 table 4\].
pub const BASE: u32 = 0xFFFB_7800;
/// Its window.
pub const SIZE: u32 = 0x100;

/// `MMC_CMD`: a write of its low byte sends a command.
pub const CMD: u32 = 0x00;
/// `MMC_ARGL`.
pub const ARGL: u32 = 0x04;
/// `MMC_ARGH`.
pub const ARGH: u32 = 0x08;
/// `MMC_CON`.
pub const CON: u32 = 0x0C;
/// `MMC_STAT`: a 1 written clears a flag.
pub const STAT: u32 = 0x10;
/// `MMC_IE`.
pub const IE: u32 = 0x14;
/// `MMC_CTO`.
pub const CTO: u32 = 0x18;
/// `MMC_DTO`.
pub const DTO: u32 = 0x1C;
/// `MMC_DATA`.
pub const DATA: u32 = 0x20;
/// `MMC_BLEN`.
pub const BLEN: u32 = 0x24;
/// `MMC_NBLK`.
pub const NBLK: u32 = 0x28;
/// `MMC_BUF`.
pub const BUF: u32 = 0x2C;
/// `MMC_SPI`, whose start bit reads 0.
pub const SPI: u32 = 0x30;
/// `MMC_SDIO`.
pub const SDIO: u32 = 0x34;
/// `MMC_SYST`.
pub const SYST: u32 = 0x38;
/// `MMC_REV`, read-only: [`VERSION`].
pub const REV: u32 = 0x3C;
/// `MMC_RSP0`, the first of eight, read-only.
pub const RSP0: u32 = 0x40;

/// `MMC_CMD`'s `INAB`: 80 clocks before the command.
pub const INIT: u16 = 1 << 7;
/// `MMC_CON`'s `POWER_UP`.
pub const POWER_UP: u16 = 1 << 11;
/// `MMC_STAT`'s flag of a command's end.
pub const END_OF_CMD: u16 = 1 << 0;
/// `MMC_STAT`'s flag of a response that did not come.
pub const CMD_TIMEOUT: u16 = 1 << 7;
/// `MMC_REV`: version 1.4 \[S: TI names 1.4 and 2.0, not which one this chip has\].
pub const VERSION: u16 = 0x14;

/// `MMC_CMD`'s response field of an R5, which has no time-out.
const R5: u16 = 5;
/// `MMC_CON`'s mode field: 0 for MMC/SD.
const MODE: u16 = 3 << 12;
/// The bits `MMC_CMD` to `MMC_SYST` keep, by their number: none of `MMC_STAT`, which is apart, and `MMC_DATA`.
const BITS: [u16; 15] = [
    0xFFFF, 0xFFFF, 0xFFFF, 0xB8FF, 0, 0x7DFD, 0x00FF, 0xFFFF, 0, 0x07FF, 0x07FF, 0x9F9F, 0x4F3F, 0x2020, 0x1FFE,
];
/// `MMC_BUF` at reset.
const BUF_RESET: u16 = 0x1F00;
/// `MMC_SYST`'s ready input, read-only: high.
const READY: u16 = 1 << 13;

/// The number of the register at `off`.
const fn index(off: u32) -> usize {
    (off / 4) as usize
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mmc", STATE_VERSION);

/// The controller.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "m->")]
pub struct Mmc {
    /// The net its interrupt drives (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// The 48 MHz clock, `None` while nothing requests it: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// The registers `MMC_CMD` to `MMC_SYST` as written, by their number.
    #[state]
    regs: [u16; 15],
    /// `MMC_STAT`.
    #[state]
    pub stat: u16,
    /// A command is under way ...
    #[state]
    pub busy: bool,
    /// ... until this time ...
    #[state]
    end: u64,
    /// ... and raises this flag there.
    #[state]
    leaves: u16,
    /// Whether the interrupt stands.
    #[state]
    asks: bool,
    /// Commands sent so far.
    #[state]
    pub n_commands: u64,
}

impl Mmc {
    /// The controller at its reset.
    #[must_use]
    pub const fn new(irq: Option<NetId>) -> Mmc {
        let mut regs = [0; 15];
        regs[index(BUF)] = BUF_RESET;
        Mmc {
            irq,
            clock: None,
            regs,
            stat: 0,
            busy: false,
            end: 0,
            leaves: 0,
            asks: false,
            n_commands: 0,
        }
    }

    const fn reg(&self, off: u32) -> u16 {
        self.regs[index(off)]
    }

    /// Everything due by `t`.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if self.busy && self.end <= t.0 {
            self.busy = false;
            self.stat |= self.leaves;
            self.settle(fx);
        }
    }

    /// Sends the command in `MMC_CMD` at `t`.
    fn send(&mut self, t: Time) {
        let con = self.reg(CON);
        let divider = u64::from(con & 0xFF);
        let Some(clock) = self
            .clock
            .filter(|_| con & POWER_UP != 0 && con & MODE == 0 && divider != 0)
        else {
            return;
        };
        self.n_commands += 1;
        let cmd = self.reg(CMD);
        let sent = if cmd & INIT != 0 { 80 + 48 } else { 48 };
        let response = cmd >> 8 & 7;
        let wait = self.reg(CTO);
        let (clocks, leaves) = if response == 0 {
            (sent, END_OF_CMD)
        } else {
            (sent + u64::from(wait), CMD_TIMEOUT)
        };
        // with no time-out, the wait for a card has no end
        self.busy = response == 0 || response != R5 && wait != 0;
        self.end = clock.edge_time(t, clocks * divider).0;
        self.leaves = leaves;
    }

    /// The interrupt follows the flags.
    fn settle(&mut self, fx: &mut Effects) {
        let asks = self.stat & self.reg(IE) != 0;
        if asks != self.asks {
            self.asks = asks;
            if let Some(net) = self.irq {
                if asks {
                    fx.raise(net);
                } else {
                    fx.lower(net);
                }
            }
        }
    }

    /// The register at `off`.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        (match off & !3 {
            STAT => self.stat,
            SYST => self.reg(SYST) | READY,
            REV => VERSION,
            n @ CMD..SYST => self.reg(n),
            _ => 0,
        }) as u32
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(self.value(a.off), a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let off = a.off & !3;
        if off == STAT {
            self.stat &= !(lanes::merge(0, a, v) as u16);
        } else {
            let n = index(off);
            self.regs[n] = lanes::merge(u32::from(self.regs[n]), a, v) as u16 & BITS[n];
        }
        if off == CMD && a.off & 3 == 0 {
            self.send(a.time);
        }
        if self.reg(CON) & POWER_UP == 0 {
            self.stat = 0;
            self.busy = false;
        }
        self.settle(fx);
    }
}

regs! {
    /// The controller's registers.
    pub const REGS: RegTable<Mmc> = "OMAP1 MMC/SD" {
        0x00 MMC_CMD  L1 off rw(Mmc::rd, Mmc::wr);
        0x04 MMC_ARGL L1 off rw(Mmc::rd, Mmc::wr);
        0x08 MMC_ARGH L1 off rw(Mmc::rd, Mmc::wr);
        0x0C MMC_CON  L1 off rw(Mmc::rd, Mmc::wr);
        0x10 MMC_STAT L1 off rw(Mmc::rd, Mmc::wr);
        0x14 MMC_IE   L1 off rw(Mmc::rd, Mmc::wr);
        0x18 MMC_CTO  L1 off rw(Mmc::rd, Mmc::wr);
        0x1C MMC_DTO  L0 off rw(Mmc::rd, Mmc::wr);
        0x20 MMC_DATA L0 off rw(Mmc::rd, Mmc::wr);
        0x24 MMC_BLEN L0 off rw(Mmc::rd, Mmc::wr);
        0x28 MMC_NBLK L0 off rw(Mmc::rd, Mmc::wr);
        0x2C MMC_BUF  L0 off rw(Mmc::rd, Mmc::wr);
        0x30 MMC_SPI  L0 off rw(Mmc::rd, Mmc::wr);
        0x34 MMC_SDIO L0 off rw(Mmc::rd, Mmc::wr);
        0x38 MMC_SYST L0 off rw(Mmc::rd, Mmc::wr);
        0x3C MMC_REV  L0 off r(Mmc::rd);
        0x40 MMC_RSP0 L1 off r(Mmc::rd);
        0x44 MMC_RSP1 L1 off r(Mmc::rd);
        0x48 MMC_RSP2 L1 off r(Mmc::rd);
        0x4C MMC_RSP3 L1 off r(Mmc::rd);
        0x50 MMC_RSP4 L1 off r(Mmc::rd);
        0x54 MMC_RSP5 L1 off r(Mmc::rd);
        0x58 MMC_RSP6 L1 off r(Mmc::rd);
        0x5C MMC_RSP7 L1 off r(Mmc::rd);
    }
}

impl Device for Mmc {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.mmc`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.mmc",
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
        *self = Mmc {
            clock: self.clock,
            asks: self.asks,
            n_commands: self.n_commands,
            ..Mmc::new(self.irq)
        };
        self.settle(&mut cx.fx);
    }
}

impl Timed for Mmc {
    fn next_due(&self) -> Time {
        if self.busy { Time(self.end) } else { Time::NEVER }
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
