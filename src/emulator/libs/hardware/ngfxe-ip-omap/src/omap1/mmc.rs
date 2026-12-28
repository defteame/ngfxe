// SPDX-License-Identifier: MPL-2.0

//! The MMC/SD host controller at [`BASE`] \[C:doc: SPRU680\].
//!
//! **A command.** A write of `MMC_CMD`'s low byte sends one: 48 bits, behind 80 clocks of a high line where `INIT` asks
//! for them \[C:doc: §1.7.1; the 48 bits are the MMC specification's\]. A clock is `MMC_CON`'s divider of the 48 MHz
//! reference. A command without a response ends in `END_OF_CMD`. One with a response waits for a card. Its response
//! stands in `MMC_RSP0` to `MMC_RSP7`, and `END_OF_CMD` comes with its last bit; `CARD_ERR` comes instead where the
//! card's status has an error's bit, `OCR_BUSY` beside it while a card powers up, `CMD_CRC` where the response has
//! another length than the command's \[S: the checksum is then not where the controller looks\]. Where no card answers,
//! `CMD_TIMEOUT` comes `MMC_CTO` clocks later, or nothing at all where `MMC_CTO` is 0 or the response is an R5
//! \[C:doc: §1.7.6\].
//!
//! **A block's data** pass a FIFO of 32 half-words. A command with data empties it. When it holds `MMC_BUF`'s
//! `AF_Level` + 1 words of a read, or no more than `AE_Level` of a write, the controller asks for the next words, by
//! `A_FULL` or `A_EMPTY`, or by a pulse of the DMA's request where `MMC_BUF` gives it the data; it asks again only after
//! the level's words, and one, were moved \[C:doc: §1.7.4, §1.9\]. A FIFO with no room, or with nothing to send, holds
//! the clock. A word goes from the FIFO into the shifter as soon as that is empty: TI's prefetch register \[C:doc:
//! §1.7.1; when it fills is \[S\]\]. `BLOCK_RS` comes once, after `MMC_NBLK` + 1 blocks: with a read's last word in the
//! FIFO, or out of it where the DMA reads, and with the card's word that it has a write's last block. A block that is not
//! there `MMC_DTO` clocks after it was due ends the transfer in `DATA_TIMEOUT`, one of another length than `MMC_BLEN`'s
//! in `DATA_CRC` \[S\].
//!
//! While a card programs it holds the data line: `CARD_BUSY` as it begins, `EOF_BUSY` as it ends, and between two blocks
//! of a write the next one waits for that.
//!
//! The card is the board's: the node takes each step as it starts ([`Mmc::take_op`]) and gives back what the card does
//! ([`Mmc::answer`], [`Mmc::give`], [`Mmc::stored`]). A step nobody answers is an empty slot's.
//!
//! `MMC_CON`'s `POWER_UP` off is the pseudo reset: the flags fall, a command and a transfer stop and a write of
//! `MMC_CMD` sends nothing \[C:doc: §1.7.3\]. A flag falls where software writes 1 to it; the interrupt stands as long as
//! a flag does that `MMC_IE` lets through.
//!
//! Without a clock, or in a mode other than MMC/SD, no command goes out; one written during another takes its place;
//! one under way ends by the clock it started with \[S\]. `CMD12`'s end stops a transfer. TI's text has it end in
//! `CARD_BUSY` alone after a read of several blocks \[C:doc: §1.7.4\]; here it ends in `END_OF_CMD` too \[S\]. The data
//! line is one bit wide, `MMC_BLEN` reads as written and not what is left, and the stream commands move blocks. The SPI
//! modes and the system test are kept bits.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRU680 table 4\].
pub const BASE: u32 = 0xFFFB_7800;
/// Its window.
pub const SIZE: u32 = 0x100;
/// The FIFO's half-words.
pub const FIFO: usize = 32;
/// The longest block, bytes.
pub const BLOCK: usize = 2048;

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
/// `MMC_NBLK`, which counts down.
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

/// `MMC_CMD`'s `DDir`: the card sends the data.
pub const READ: u16 = 1 << 15;
/// `MMC_CMD`'s type of a command with data, `adtc`: both bits of the field.
pub const WITH_DATA: u16 = 3 << 12;
/// `MMC_CMD`'s `INAB`: 80 clocks before the command.
pub const INIT: u16 = 1 << 7;
/// `MMC_CON`'s `POWER_UP`.
pub const POWER_UP: u16 = 1 << 11;
/// `MMC_BUF`'s `RX_DMA_En`.
pub const RX_DMA: u16 = 1 << 15;
/// `MMC_BUF`'s `TX_DMA_En`.
pub const TX_DMA: u16 = 1 << 7;
/// `MMC_STAT`'s flag of a command's end.
pub const END_OF_CMD: u16 = 1 << 0;
/// `MMC_STAT`'s flag of a card that begins to program.
pub const CARD_BUSY: u16 = 1 << 2;
/// `MMC_STAT`'s flag of a transfer's last block.
pub const BLOCK_RS: u16 = 1 << 3;
/// `MMC_STAT`'s flag of a card that has programmed.
pub const EOF_BUSY: u16 = 1 << 4;
/// `MMC_STAT`'s flag of data that did not come.
pub const DATA_TIMEOUT: u16 = 1 << 5;
/// `MMC_STAT`'s flag of data with a wrong checksum.
pub const DATA_CRC: u16 = 1 << 6;
/// `MMC_STAT`'s flag of a response that did not come.
pub const CMD_TIMEOUT: u16 = 1 << 7;
/// `MMC_STAT`'s flag of a response with a wrong checksum.
pub const CMD_CRC: u16 = 1 << 8;
/// `MMC_STAT`'s flag of a FIFO to empty.
pub const A_FULL: u16 = 1 << 10;
/// `MMC_STAT`'s flag of a FIFO to fill.
pub const A_EMPTY: u16 = 1 << 11;
/// `MMC_STAT`'s flag of a card that has not powered up.
pub const OCR_BUSY: u16 = 1 << 12;
/// `MMC_STAT`'s flag of an error in the card's status.
pub const CARD_ERR: u16 = 1 << 14;
/// `MMC_REV`: version 1.4 \[S: TI names 1.4 and 2.0, not which one this chip has\].
pub const VERSION: u16 = 0x14;

/// `MMC_CMD`'s response field: a status word (R1).
const R1: u16 = 1;
/// A register of 128 bits (R2).
const R2: u16 = 2;
/// The operating conditions (R3).
const R3: u16 = 3;
/// An interrupt's (R5), which has no time-out.
const R5: u16 = 5;
/// An address and a short status (R6).
const R6: u16 = 6;
/// The status bits that are errors in an R1, and in an R6 \[C:doc: table 11\].
const ERRORS: [u32; 2] = [0xFDFF_0000, 0x0000_E008];
/// `MMC_SDIO`'s `CER1_3_En`: bit 3 of an R1 is an error too.
const CER1_3: u16 = 1 << 13;
/// `MMC_SDIO`'s `DTO_PS_En`: `MMC_DTO` counts 1,024 clocks.
const DTO_PS: u16 = 1 << 5;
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
/// The command that stops a transfer.
const STOP: u16 = 12;

/// The clocks between a command and a card's response: the specification has 2 to 64 \[S: which\].
const TO_RESPONSE: u64 = 8;
/// The clocks of a word on the one data line.
const WORD: u64 = 16;
/// The clocks behind a block's data: its checksum and its end bit.
const TAIL: u64 = 17;
/// The clocks from a block's end to the end of the card's word on it.
const TOKEN: u64 = 7;
/// The clocks from a write's response, or a busy card's end, to the block's first bit: two, and the start bit.
const TO_WRITE: u64 = 3;

/// The number of the register at `off`.
const fn index(off: u32) -> usize {
    (off / 4) as usize
}

/// What the controller does on the card's bus, as the board sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// A command: the card's answer is [`Mmc::answer`]'s.
    Command {
        /// Its number.
        index: u8,
        /// Its argument.
        argument: u32,
    },
    /// The next block of a read: [`Mmc::give`].
    Read,
    /// A block of a write has gone out whole, [`Mmc::block`]: [`Mmc::stored`].
    Write,
}

/// A card's response, without its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Response {
    /// One of 48 bits: its word.
    Short(u32),
    /// One of 136 bits: a register, the top word first.
    Long([u32; 4]),
}

/// A transfer's phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// No transfer.
    #[default]
    Idle = 0,
    /// The command with data goes out, or its response is under way.
    Expect = 1,
    /// The card has been asked for a block.
    Access = 2,
    /// A word comes in.
    Receive = 3,
    /// It has no room in the FIFO: the clock stands.
    Full = 4,
    /// The block's checksum comes in.
    Check = 5,
    /// The last block is in the FIFO, and the DMA takes the rest.
    Drain = 6,
    /// A word goes out.
    Send = 7,
    /// The FIFO has no word to send: the clock stands.
    Starved = 8,
    /// The block's checksum goes out, and the card's word on it comes.
    Token = 9,
    /// The card has the block and programs.
    Program = 10,
    /// No block came, or the card took none: the time-out runs.
    Late = 11,
}

impl ngfxe_emu_state::Wire<u32> for Phase {
    fn to_wire(&self) -> u32 {
        *self as u32
    }
    fn from_wire(w: u32) -> Option<Phase> {
        [
            Phase::Idle,
            Phase::Expect,
            Phase::Access,
            Phase::Receive,
            Phase::Full,
            Phase::Check,
            Phase::Drain,
            Phase::Send,
            Phase::Starved,
            Phase::Token,
            Phase::Program,
            Phase::Late,
        ]
        .get(w as usize)
        .copied()
    }
}

/// The nets the controller drives: the interrupt a level, the DMA's requests pulses (wiring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MmcNets {
    /// Its interrupt.
    pub irq: Option<NetId>,
    /// The DMA request of a write.
    pub tx_dma: Option<NetId>,
    /// The DMA request of a read.
    pub rx_dma: Option<NetId>,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mmc", STATE_VERSION);

/// Nothing is due.
const NEVER: u64 = Time::NEVER.0;

/// The controller.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "m->")]
pub struct Mmc {
    /// The nets it drives.
    #[skip(wiring)]
    pub nets: MmcNets,
    /// The 48 MHz clock, `None` while nothing requests it: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// The registers `MMC_CMD` to `MMC_SYST` as written, by their number; of `MMC_DATA` the high byte written before
    /// its low one.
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
    /// ... and raises these flags there.
    #[state]
    leaves: u16,
    /// Whether the interrupt stands.
    #[state]
    asks: bool,
    /// `MMC_RSP0` to `MMC_RSP7`; they read 0 until the response is whole \[S\].
    #[state]
    response: [u16; 8],
    /// How long the card is busy after the response, in the node's time.
    #[state]
    then_busy: u64,
    /// When the card lets go of the data line; [`Time::NEVER`] while it does not hold it.
    #[state]
    release: u64,
    /// Where the transfer is.
    #[state]
    #[wire(enum8)]
    pub phase: Phase,
    /// Whether it is a write.
    #[state]
    sends: bool,
    /// When the phase ends; [`Time::NEVER`] where something else ends it.
    #[state]
    due: u64,
    /// The block's half-words that have crossed.
    #[state]
    moved: u16,
    /// Whether the card's block has the length `MMC_BLEN` gives.
    #[state]
    whole: bool,
    /// The block on the bus.
    #[state]
    block: [u8; BLOCK],
    /// The FIFO's words, the oldest first.
    #[state]
    fifo: [u16; FIFO],
    /// How many.
    #[state]
    level: u8,
    /// A write's word out of the FIFO, next to go or going ...
    #[state]
    next: u16,
    /// ... where there is one.
    #[state]
    loaded: bool,
    /// What an empty FIFO's read gives: the last word read.
    #[state]
    last: u16,
    /// The words still to move for the last request: until then it asks for no more.
    #[state]
    asked: u8,
    /// The words of a write software has still to give.
    #[state]
    to_fill: u32,
    /// Commands sent so far.
    #[state]
    pub n_commands: u64,
    /// The command the node has not taken.
    #[skip(transient)]
    command: Option<Op>,
    /// When its last bit is out.
    #[skip(transient)]
    sent: u64,
    /// The block's step the node has not taken.
    #[skip(transient)]
    step: Option<Op>,
    /// When it began.
    #[skip(transient)]
    since: u64,
}

fn pulse(net: Option<NetId>, fx: &mut Effects) {
    if let Some(net) = net {
        fx.raise(net);
        fx.lower(net);
    }
}

impl Mmc {
    /// The controller at its reset.
    #[must_use]
    pub const fn new(nets: MmcNets) -> Mmc {
        let mut regs = [0; 15];
        regs[index(BUF)] = BUF_RESET;
        Mmc {
            nets,
            clock: None,
            regs,
            stat: 0,
            busy: false,
            end: 0,
            leaves: 0,
            asks: false,
            response: [0; 8],
            then_busy: 0,
            release: NEVER,
            phase: Phase::Idle,
            sends: false,
            due: NEVER,
            moved: 0,
            whole: true,
            block: [0; BLOCK],
            fifo: [0; FIFO],
            level: 0,
            next: 0,
            loaded: false,
            last: 0,
            asked: 0,
            to_fill: 0,
            n_commands: 0,
            command: None,
            sent: 0,
            step: None,
            since: 0,
        }
    }

    const fn reg(&self, off: u32) -> u16 {
        self.regs[index(off)]
    }

    /// `t` and `clocks` of the card's bus; never where its clock stands.
    fn after(&self, t: u64, clocks: u64) -> u64 {
        let divider = u64::from(self.reg(CON) & 0xFF);
        match self.clock {
            Some(c) if divider != 0 => c.edge_time(Time(t), clocks * divider).0,
            _ => NEVER,
        }
    }

    /// The bytes of a block.
    const fn len(&self) -> usize {
        self.reg(BLEN) as usize + 1
    }

    /// Its half-words.
    const fn words(&self) -> u16 {
        (self.reg(BLEN) + 2) / 2
    }

    // --- the board's side ----------------------------------------------------------------------------------------

    /// What the controller did on the bus since the last call. The node has the card do it and calls [`Mmc::answer`],
    /// [`Mmc::give`] or [`Mmc::stored`] at the same time.
    pub fn take_op(&mut self) -> Option<Op> {
        self.command.take().or_else(|| self.step.take())
    }

    /// The card's response to the command taken, and the time it is busy after it. `None`: no card answers.
    pub fn answer(&mut self, response: Option<Response>, busy: u64) {
        let sent = core::mem::take(&mut self.sent);
        let kind = self.reg(CMD) >> 8 & 7;
        let wait = u64::from(self.reg(CTO));
        let late = kind != R5 && wait != 0 && wait < TO_RESPONSE;
        let Some(r) = response.filter(|_| kind != 0 && !late) else {
            return;
        };
        let bits = match r {
            Response::Short(word) => {
                self.response[7] = (word >> 16) as u16;
                self.response[6] = word as u16;
                48
            }
            Response::Long(words) => {
                for (n, w) in words.into_iter().enumerate() {
                    self.response[7 - 2 * n] = (w >> 16) as u16;
                    self.response[6 - 2 * n] = w as u16;
                }
                136
            }
        };
        self.leaves = match r {
            Response::Short(_) if kind == R2 => CMD_CRC,
            Response::Long(_) if kind != R2 => CMD_CRC,
            Response::Short(word) if kind == R3 && word >> 31 == 0 => END_OF_CMD | OCR_BUSY,
            Response::Short(word) if self.errs(kind, word) => CARD_ERR,
            _ => END_OF_CMD,
        };
        self.busy = true;
        self.end = self.after(sent, TO_RESPONSE + bits);
        self.then_busy = busy;
    }

    /// Whether the word of a response of `kind` has an error the controller looks for.
    const fn errs(&self, kind: u16, word: u32) -> bool {
        match kind {
            R1 => word & ERRORS[0] != 0 || self.reg(SDIO) & CER1_3 != 0 && word & 8 != 0,
            R6 => word & ERRORS[1] != 0,
            _ => false,
        }
    }

    /// The block the card sends, its first bit `access` of the node's time after it was asked for. `None`: it sends
    /// none.
    pub fn give(&mut self, block: Option<&[u8]>, access: u64) {
        let since = core::mem::take(&mut self.since);
        if self.phase != Phase::Access {
            return;
        }
        let Some(b) = block else {
            self.late(since);
            return;
        };
        let n = b.len().min(BLOCK);
        self.block[..n].copy_from_slice(&b[..n]);
        self.block[n..].fill(0);
        self.whole = b.len() == self.len();
        self.phase = Phase::Receive;
        self.due = self.after(since.saturating_add(access), 1 + WORD);
    }

    /// The block that has gone out.
    #[must_use]
    pub fn block(&self) -> &[u8] {
        &self.block[..self.len()]
    }

    /// The card took the block and programs it for `busy` of the node's time. `None`: it took none.
    pub fn stored(&mut self, busy: Option<u64>, fx: &mut Effects) {
        let since = core::mem::take(&mut self.since);
        if self.phase != Phase::Program {
            return;
        }
        let Some(busy) = busy else {
            self.late(since);
            return;
        };
        self.hold(since, busy);
        if self.reg(NBLK) == 0 {
            self.phase = Phase::Idle;
            self.stat |= BLOCK_RS;
        } else {
            self.regs[index(NBLK)] -= 1;
        }
        self.settle(fx);
    }

    /// The card holds the data line for `busy` from `t` on.
    fn hold(&mut self, t: u64, busy: u64) {
        self.stat |= CARD_BUSY;
        self.release = t.saturating_add(busy);
    }

    // --- the bus -------------------------------------------------------------------------------------------------

    /// Sends the command in `MMC_CMD` at `t`.
    fn send(&mut self, t: Time, fx: &mut Effects) {
        let con = self.reg(CON);
        if self.clock.is_none() || con & POWER_UP == 0 || con & MODE != 0 || con & 0xFF == 0 {
            return;
        }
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
        self.end = self.after(t.0, clocks);
        self.leaves = leaves;
        self.response = [0; 8];
        self.then_busy = 0;
        self.sent = self.after(t.0, sent);
        self.command = Some(Op::Command {
            index: (cmd & 0x3F) as u8,
            argument: u32::from(self.reg(ARGH)) << 16 | u32::from(self.reg(ARGL)),
        });
        if cmd & WITH_DATA == WITH_DATA {
            self.clear();
            self.phase = Phase::Expect;
            self.sends = cmd & READ == 0;
            if self.sends {
                self.to_fill = u32::from(self.words()) * (u32::from(self.reg(NBLK)) + 1);
                self.ask(fx);
            }
        }
    }

    /// No transfer, and an empty FIFO.
    fn clear(&mut self) {
        self.phase = Phase::Idle;
        self.sends = false;
        self.due = NEVER;
        self.moved = 0;
        self.level = 0;
        self.loaded = false;
        self.asked = 0;
        self.to_fill = 0;
        self.step = None;
    }

    /// The transfer ends; what the FIFO has stays.
    fn finish(&mut self, flags: u16) {
        self.phase = Phase::Idle;
        self.due = NEVER;
        self.stat |= flags;
    }

    /// The step `op` of a block begins at `t`.
    fn begin(&mut self, phase: Phase, op: Op, t: u64) {
        self.phase = phase;
        self.due = NEVER;
        self.step = Some(op);
        self.since = t;
    }

    /// The card does not do its part: the time-out runs from the step's begin at `since`, where it has one.
    fn late(&mut self, since: u64) {
        let unit = if self.reg(SDIO) & DTO_PS != 0 { 1024 } else { 1 };
        self.phase = Phase::Late;
        self.due = match u64::from(self.reg(DTO)) {
            0 => NEVER,
            n => self.after(since, n * unit),
        };
    }

    /// Asks for the next words where the FIFO's level says so and the last request's have been moved.
    fn ask(&mut self, fx: &mut Effects) {
        if self.asked != 0 {
            return;
        }
        let buf = self.reg(BUF);
        let (due, words, dma, net, flag) = if self.sends {
            let level = (buf & 0x1F) as u8;
            let due = self.to_fill != 0 && self.level <= level;
            (due, level + 1, TX_DMA, self.nets.tx_dma, A_EMPTY)
        } else {
            let level = (buf >> 8 & 0x1F) as u8;
            (self.level > level, level + 1, RX_DMA, self.nets.rx_dma, A_FULL)
        };
        if !due {
            return;
        }
        self.asked = words;
        if buf & dma == 0 {
            self.stat |= flag;
        } else {
            pulse(net, fx);
        }
    }

    /// The first word of a write's block goes out from `t` on.
    fn block_out(&mut self, t: u64) {
        self.moved = 0;
        self.word_out(t, TO_WRITE);
    }

    /// The word that is next goes out from `t` on, behind `lead` clocks.
    fn word_out(&mut self, t: u64, lead: u64) {
        if self.loaded {
            self.phase = Phase::Send;
            self.due = self.after(t, lead + WORD);
        } else {
            self.phase = Phase::Starved;
            self.due = NEVER;
        }
    }

    /// A word out of the FIFO, where the shifter is empty.
    fn load(&mut self) {
        if !self.loaded && self.level != 0 {
            self.next = self.fifo[0];
            self.loaded = true;
            self.fifo.rotate_left(1);
            self.level -= 1;
        }
    }

    /// A word came in at `t`, where the FIFO has room for it.
    fn word_in(&mut self, t: u64) {
        if usize::from(self.level) == FIFO {
            self.phase = Phase::Full;
            self.due = NEVER;
            return;
        }
        let at = usize::from(self.moved) * 2;
        self.fifo[usize::from(self.level)] = u16::from_le_bytes([self.block[at], self.block[at + 1]]);
        self.level += 1;
        self.moved += 1;
        (self.phase, self.due) = if self.moved == self.words() {
            (Phase::Check, self.after(t, TAIL))
        } else {
            (Phase::Receive, self.after(t, WORD))
        };
    }

    /// The phase that ends at `t`.
    fn turn(&mut self, t: u64, fx: &mut Effects) {
        match self.phase {
            Phase::Receive => {
                self.word_in(t);
                self.ask(fx);
            }
            Phase::Check if !self.whole => self.finish(DATA_CRC),
            Phase::Check if self.reg(NBLK) != 0 => {
                self.regs[index(NBLK)] -= 1;
                self.moved = 0;
                self.begin(Phase::Access, Op::Read, t);
            }
            Phase::Check if self.level != 0 && self.reg(BUF) & RX_DMA != 0 => {
                self.phase = Phase::Drain;
                self.due = NEVER;
            }
            Phase::Check => self.finish(BLOCK_RS),
            Phase::Send => {
                let at = usize::from(self.moved) * 2;
                self.block[at..at + 2].copy_from_slice(&self.next.to_le_bytes());
                self.moved += 1;
                self.loaded = false;
                self.load();
                if self.moved == self.words() {
                    self.phase = Phase::Token;
                    self.due = self.after(t, TAIL + TOKEN);
                } else {
                    self.word_out(t, 0);
                }
                self.ask(fx);
            }
            Phase::Token => self.begin(Phase::Program, Op::Write, t),
            Phase::Late => self.finish(DATA_TIMEOUT),
            _ => self.due = NEVER,
        }
    }

    /// The command ends at `t`.
    fn command_over(&mut self, t: u64) {
        self.busy = false;
        self.stat |= self.leaves;
        if self.leaves & END_OF_CMD == 0 {
            // no card, or one that says no: no data follow [S]
            if self.phase == Phase::Expect {
                self.finish(0);
            }
            return;
        }
        if self.then_busy != 0 {
            self.hold(t, self.then_busy);
        }
        if self.phase == Phase::Expect {
            if self.sends {
                self.block_out(t);
            } else {
                self.begin(Phase::Access, Op::Read, t);
            }
        } else if self.reg(CMD) & 0x3F == STOP {
            self.finish(0);
        }
    }

    /// When the command under way ends, or the card lets go of the data line, whichever comes first.
    fn lines(&self) -> u64 {
        let command = if self.busy { self.end } else { NEVER };
        command.min(self.release)
    }

    /// Everything due by `t`.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        loop {
            let first = self.lines().min(self.due);
            if first > t.0 || first == NEVER {
                break;
            }
            if self.busy && self.end == first {
                self.command_over(first);
            } else if self.due == first {
                self.turn(first, fx);
            } else {
                self.release = NEVER;
                self.stat |= EOF_BUSY;
                if self.phase == Phase::Program {
                    self.block_out(first);
                }
            }
            self.settle(fx);
        }
    }

    // --- software's side -----------------------------------------------------------------------------------------

    /// The interrupt follows the flags.
    fn settle(&mut self, fx: &mut Effects) {
        let asks = self.stat & self.reg(IE) != 0;
        if asks != self.asks {
            self.asks = asks;
            if let Some(net) = self.nets.irq {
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
            STAT => self.stat,
            DATA if self.sends || self.level == 0 => self.last,
            DATA => self.fifo[0],
            SYST => self.reg(SYST) | READY,
            REV => VERSION,
            n @ CMD..SYST => self.reg(n),
            n @ RSP0..0x60 if !self.busy => self.response[index(n - RSP0)],
            _ => 0,
        }) as u32
    }

    /// Software or the DMA took the FIFO's oldest word at `t`.
    fn taken(&mut self, t: Time, fx: &mut Effects) {
        if self.sends || self.level == 0 {
            return;
        }
        self.last = self.fifo[0];
        self.fifo.rotate_left(1);
        self.level -= 1;
        self.asked = self.asked.saturating_sub(1);
        match self.phase {
            Phase::Full => self.word_in(t.0),
            Phase::Drain if self.level == 0 => self.finish(BLOCK_RS),
            _ => {}
        }
        self.ask(fx);
    }

    /// Software or the DMA put `word` in the FIFO at `t`: into one with room, in a write.
    fn given(&mut self, word: u16, t: Time, fx: &mut Effects) {
        if !self.sends || usize::from(self.level) == FIFO {
            return;
        }
        self.fifo[usize::from(self.level)] = word;
        self.level += 1;
        self.asked = self.asked.saturating_sub(1);
        self.to_fill = self.to_fill.saturating_sub(1);
        self.load();
        if self.phase == Phase::Starved {
            self.word_out(t.0, 0);
        }
        self.ask(fx);
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let v = lanes::read(self.value(a.off), a);
        // the high byte is read first, and the low one takes the word [C:doc: §1.7.8]
        if a.off == DATA {
            self.taken(a.time, fx);
            self.settle(fx);
        }
        v
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let off = a.off & !3;
        let n = index(off);
        match off {
            STAT => self.stat &= !(lanes::merge(0, a, v) as u16),
            DATA => {
                let word = lanes::merge(u32::from(self.regs[n]), a, v) as u16;
                if a.off == DATA {
                    self.regs[n] = 0;
                    self.given(word, a.time, fx);
                } else {
                    self.regs[n] = word & 0xFF00;
                }
            }
            _ => self.regs[n] = lanes::merge(u32::from(self.regs[n]), a, v) as u16 & BITS[n],
        }
        if a.off == CMD {
            self.send(a.time, fx);
        }
        if off == BUF && self.phase != Phase::Idle {
            self.ask(fx);
        }
        if self.reg(CON) & POWER_UP == 0 {
            self.stat = 0;
            self.busy = false;
            self.release = NEVER;
            self.command = None;
            self.clear();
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
        0x1C MMC_DTO  L1 off rw(Mmc::rd, Mmc::wr);
        0x20 MMC_DATA L1 off rw(Mmc::rd, Mmc::wr);
        0x24 MMC_BLEN L1 off rw(Mmc::rd, Mmc::wr);
        0x28 MMC_NBLK L1 off rw(Mmc::rd, Mmc::wr);
        0x2C MMC_BUF  L1 off rw(Mmc::rd, Mmc::wr);
        0x30 MMC_SPI  L0 off rw(Mmc::rd, Mmc::wr);
        0x34 MMC_SDIO L1 off rw(Mmc::rd, Mmc::wr);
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
            ..Mmc::new(self.nets)
        };
        self.settle(&mut cx.fx);
    }
}

impl Timed for Mmc {
    /// A word on the bus that nothing outside can see is caught up with later: the next time is that of the word that
    /// fills or empties the FIFO to its level or the bus's hold, or ends the block.
    fn next_due(&self) -> Time {
        let left = u64::from(self.words() - self.moved.min(self.words()));
        let level = u64::from(self.level);
        let words = match self.phase {
            Phase::Receive if self.asked == 0 => {
                left.min((u64::from(self.reg(BUF) >> 8 & 0x1F) + 1).saturating_sub(level))
            }
            Phase::Receive => left.min(FIFO as u64 + 1 - level),
            Phase::Send if self.asked == 0 && self.to_fill != 0 => {
                left.min(level.saturating_sub(u64::from(self.reg(BUF) & 0x1F)))
            }
            Phase::Send => left.min(level + 1),
            _ => 1,
        };
        let due = if self.due == NEVER {
            NEVER
        } else {
            self.after(self.due, words.saturating_sub(1) * WORD)
        };
        Time(due.min(self.lines()))
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
