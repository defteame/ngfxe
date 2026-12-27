// SPDX-License-Identifier: MPL-2.0

//! The card port's commands and data in their time, with a card in the slot or none: a [`CardBus`] that keeps silent is an
//! empty slot.
//!
//! The driver \[C:fw: the 6230's 05.50, its card driver read whole\]:
//!
//! - `CONTROL` bits 2–5 are a command's kind ([`kind`]), bit 1 stops what runs, bit 6 is set once before the first command.
//! - The response comes word by word. Each word raises [`MmcNets::word`](super::MmcNets::word) and is read from `ARGUMENT`,
//!   a 128-bit register's top word first; the end raises `response`. `COMMAND` then reads the response's own index, `0x3F`
//!   where the response has none, by which the driver tells a status word from the operating conditions.
//! - The data moves a block at a time, a copy-engine transfer each, armed before the command that starts the block. Its end
//!   raises `data`. A first block follows its command's response; with the stop command, the response follows the block.
//! - `STATUS & 0x6E3` is an error. Bit 7 makes the driver double `DATATIMEOUT`, bit 5 `BUSYTIMEOUT`; the time-outs are counted
//!   in clocks of the card's bus.
//!
//! The 7610's card driver (EPBUSM.DLL, 4.0421.4) tells what the error bits mean \[C:fw: it turns each into one of its stack's
//! error codes; D: the meanings are those codes' public names\]: 1 and 0 a checksum of the response and of the data, 6 no
//! response in time, 7 no data in time, 5 busy for too long, 9 and 10 the hardware's error. It also reads three bits of the
//! port's state, which 05.50 masks away as it reads \[C:fw: the 7610's driver reads `STATUS` before each of its waits and goes
//! on at once where what it waits for is there, and stops the port where bit 2 or 3 is set\]: bit 3 while a command runs
//! ([`STATUS_COMMAND_RUNS`]), bit 2 while a command's data runs ([`STATUS_DATA_RUNS`]), bit 8 while a word of the response
//! waits to be read ([`STATUS_WORD`]).
//!
//! The response ends without its last word read \[C:fw: the 7610's driver waits for the command's end before it reads a
//! status word, and a register's fourth word, with bit 8 still set; D: else it would wait for ever\]: the last word waits in
//! `ARGUMENT` until it is read.
//!
//! A block with the stop command after it (kinds 7 and 10) shows its command running from the block's start to the stop
//! command's response's end \[C:fw: after such a block the 7610's driver waits for bit 3 clear, bit 2 clear and its
//! channel's end, the response's word taken as had (`0x503FB9F0`, its events from `STATUS` at `0x503FB8A0`), then reads
//! the stop command's status word where bit 8 says one waits (`0x503FB488`); the clean-up it runs after each command
//! (`0x503FA60C`) stops the port, as an error, where bit 2 or 3 is still set; D: with bit 3 clear through the block,
//! its wait ends before the stop command goes, and every such read ends stopped and is made again\]. That bit 2 is held
//! to the stop command's end instead is not ruled out \[U\].
//!
//! Chosen \[S\]: a word before the last is held until it is read, the next 32 clocks later: the bus's clock stands while the
//! port is full. The end comes 8 clocks after the last word is there. The card answers 8 clocks after a command, has a block
//! ready after [`ACCESS_US`] and a written one stored after [`STORE_US`].
//!
//! The port has no bus of its own. The node asks [`Run::wants`], moves the block between [`Run::block`] and the memory as the
//! copy engine's channel says, and calls [`Run::moved`]. A write's block after the first is wanted as its command starts, due
//! at once: its channel was armed before, so the node moves it at the port's next tick, not at a channel's start.

use ngfxe_emu_core::{Access, Effects};
use ngfxe_emu_state::Visit;

use super::{ARGUMENT, COMMAND, CONTROL, CONTROL_START, DATABLOCKSIZE, DATATIMEOUT, Mmc, RESPONSETIMEOUT, STATUS};

/// `CONTROL` bit 1: stops what runs \[C:fw: the driver's recovery, and its end of a counted transfer\].
pub const CONTROL_STOP: u32 = 1 << 1;
/// `STATUS` bit 6: no response in time \[C:fw + D: the 7610's card driver, above\].
pub const STATUS_RESPONSE_TIMEOUT: u32 = 1 << 6;
/// `STATUS` bit 7: no data in time \[C:fw\].
pub const STATUS_DATA_TIMEOUT: u32 = 1 << 7;
/// `STATUS` bit 2: a command's data runs, from the command's start to the data's end \[C:fw: the 7610's card driver, above:
/// clear is its event of `IrqMMCDataIdle`; D: from the start, or its wait for the data, armed after the response's, would
/// pass at once\].
pub const STATUS_DATA_RUNS: u32 = 1 << 2;
/// `STATUS` bit 3: a command runs, from its start to its response's end, and the stop command after a block from the
/// block's start (the module's text) \[C:fw: the same driver; clear is its event of `IrqMMCCmdIdle`\].
pub const STATUS_COMMAND_RUNS: u32 = 1 << 3;
/// `STATUS` bit 8: a word of the response waits in `ARGUMENT`, until it is read \[C:fw: the same driver; set is its event of
/// `IrqMMCCmdRdy`, and it reads a response's word only with the bit set\].
pub const STATUS_WORD: u32 = 1 << 8;
/// The index a response without one reads as \[C:fw\].
pub const NO_INDEX: u32 = 0x3F;
/// The longest block, bytes.
pub const BLOCK: usize = 512;
/// The microseconds a card takes to a block's first bit \[S\].
pub const ACCESS_US: u64 = 100;
/// The microseconds it takes to store a block \[S\].
pub const STORE_US: u64 = 250;
/// The clocks a card is busy after a response of [`kind::STATUS_BUSY`] \[S\].
pub const BUSY_CLOCKS: u64 = 8;

/// The clock the card's bus divides, Hz: 20.5833 MHz, the timers' \[C:fw: the driver counts its time-outs in a quarter of it\].
pub const CLOCK_HZ: u64 = 20_583_333;

/// BRAIN's `CCR` bits that are the port's clock: bits 6–10 \[C:fw\].
const CCR_CLOCK: u32 = 0x7C0;

/// What the card's bus divides [`CLOCK_HZ`] by, from BRAIN's `CCR` \[C:fw: the driver's clock routine writes `0x400` and the
/// divisor less one in bits 6–7 for 1 to 4, `0x500` for 132 and `0x700` for 164; D: that those two are divisors, as 4 is, by
/// the time-outs: a card's start wants 400 kHz or less\]. Any other value runs at the slowest \[S\].
#[must_use]
pub const fn divisor(ccr: u32) -> u64 {
    match ccr & CCR_CLOCK {
        0x500 => 132,
        v @ (0x400 | 0x440 | 0x480 | 0x4C0) => ((v >> 6) & 3) as u64 + 1,
        _ => 164,
    }
}

/// A command's kinds, `CONTROL` bits 2–5 \[C:fw\].
pub mod kind {
    /// No response.
    pub const NONE: u8 = 0;
    /// A status word.
    pub const STATUS: u8 = 1;
    /// The operating conditions.
    pub const CONDITIONS: u8 = 2;
    /// A register of 128 bits.
    pub const REGISTER: u8 = 3;
    /// A status word, then the card busy: its end is the data's \[C:fw: the 7610's card driver gives it for a response of
    /// type R1b and waits for the data's end after the command's; D: R1b is a status word and then the card busy\].
    pub const STATUS_BUSY: u8 = 4;
    /// A write's first block, after its command's status.
    pub const WRITE: u8 = 5;
    /// Its next block: no command.
    pub const WRITE_NEXT: u8 = 6;
    /// Its last, then the stop command.
    pub const WRITE_LAST: u8 = 7;
    /// A read's first block, after its command's status.
    pub const READ: u8 = 8;
    /// Its next block: no command.
    pub const READ_NEXT: u8 = 9;
    /// Its last, then the stop command.
    pub const READ_LAST: u8 = 10;
}

/// A card's response.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Response {
    /// Its words, the first first.
    pub words: [u32; 4],
    /// How many: 1 or 4.
    pub count: u8,
    /// Its index, [`NO_INDEX`] where it has none.
    pub index: u32,
}

/// The card in the slot.
pub trait CardBus {
    /// Command `index` with `argument`: its response, `None` where the card keeps silent.
    fn command(&mut self, index: u8, argument: u32) -> Option<Response>;
    /// The next block of the read under way into `out`; `false` where the card sends none.
    fn read(&mut self, out: &mut [u8]) -> bool;
    /// The next block of the write under way; `false` where the card takes none.
    fn write(&mut self, block: &[u8]) -> bool;
}

/// What the port is at ([`Run::phase`]).
mod phase {
    pub(super) const IDLE: u8 = 0;
    /// The command goes out; due at the response's first word.
    pub(super) const COMMAND: u8 = 1;
    /// A word before the last waits in `ARGUMENT` to be read.
    pub(super) const WORD: u8 = 2;
    /// The next word comes; due when it is there.
    pub(super) const NEXT: u8 = 3;
    /// The response's end comes.
    pub(super) const END: u8 = 4;
    /// A block comes from the card; due when it is whole.
    pub(super) const FROM_CARD: u8 = 5;
    /// It waits for the copy engine to take it.
    pub(super) const DRAIN: u8 = 6;
    /// A block is wanted from the copy engine.
    pub(super) const FILL: u8 = 7;
    /// It goes to the card; due when the card has stored it.
    pub(super) const TO_CARD: u8 = 8;
    /// The block is over; due as its end is told.
    pub(super) const DATA_END: u8 = 9;
    /// No data came; due at the time-out.
    pub(super) const NO_DATA: u8 = 10;
    /// The card is busy after the response; due when it is ready.
    pub(super) const BUSY: u8 = 11;
}

/// Which way a block waits to be moved.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Wants {
    /// From the memory into [`Run::block`].
    Fill,
    /// From [`Run::block`] to the memory.
    Drain,
}

/// The port at work. Its fields are its section's, in order.
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The node's ticks a second.
    #[fact("the node's ticks a second")]
    tick_hz: u64,
    #[state]
    phase: u8,
    /// The node's tick the phase ends at; [`u64::MAX`] while nothing is due.
    #[state]
    due: u64,
    #[state]
    kind: u8,
    /// The command under way, or the stop command a last block ends with.
    #[state]
    index: u8,
    #[state]
    argument: u32,
    /// What the bus divides the clock by ([`divisor`]).
    #[state]
    divisor: u64,
    #[state]
    words: [u32; 4],
    #[state]
    count: u8,
    /// The next word to come or to read.
    #[state]
    at: u8,
    #[state]
    answer_index: u32,
    /// The block between the card and the memory.
    #[state]
    block: [u8; BLOCK],
    /// Commands started.
    #[state]
    pub n_commands: u64,
    /// Blocks moved.
    #[state]
    pub n_blocks: u64,
    /// Commands no one answered, and blocks that did not come.
    #[state]
    pub n_timeouts: u64,
}

/// The `mmc.run` section's version.
pub const STATE_VERSION: u32 = 1;
/// The port at work.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mmc", "run", STATE_VERSION);

impl Run {
    /// The port of a node of `tick_hz` ticks a second, nothing under way.
    #[must_use]
    pub const fn new(tick_hz: u64) -> Run {
        Run {
            tick_hz,
            phase: phase::IDLE,
            due: u64::MAX,
            kind: 0,
            index: 0,
            argument: 0,
            divisor: 164,
            words: [0; 4],
            count: 0,
            at: 0,
            answer_index: 0,
            block: [0; BLOCK],
            n_commands: 0,
            n_blocks: 0,
            n_timeouts: 0,
        }
    }

    /// The node's tick it next moves at; [`u64::MAX`] where it waits for nothing or for an access.
    #[must_use]
    pub const fn due(&self) -> u64 {
        self.due
    }

    /// The block to move, where one waits.
    #[must_use]
    pub const fn wants(&self) -> Option<Wants> {
        match self.phase {
            phase::DRAIN => Some(Wants::Drain),
            phase::FILL => Some(Wants::Fill),
            _ => None,
        }
    }

    /// The block's bytes, as many as `DATABLOCKSIZE` says.
    pub fn block<'a>(&'a mut self, port: &Mmc) -> &'a mut [u8] {
        &mut self.block[..block_len(port)]
    }

    /// Goes to `phase` `clocks` of the card's bus and `us` microseconds after `now`.
    fn go(&mut self, phase: u8, now: u64, clocks: u64, us: u64) {
        let bus = (clocks * self.divisor * self.tick_hz).div_ceil(CLOCK_HZ);
        self.phase = phase;
        self.due = now + bus + (us * self.tick_hz).div_ceil(1_000_000);
    }

    fn wait(&mut self, phase: u8) {
        self.phase = phase;
        self.due = u64::MAX;
    }

    /// The reset: nothing under way; the counters survive.
    pub fn reset(&mut self) {
        self.wait(phase::IDLE);
    }

    /// The port's read `a` at `now`. A read of `ARGUMENT` takes the word that waits there.
    pub fn read(&mut self, port: &mut Mmc, a: &Access, now: u64, fx: &mut Effects) -> u32 {
        let v = super::REGS.read(port, a, fx);
        if a.off & !3 == ARGUMENT {
            clear(port, STATUS_WORD);
            if self.phase == phase::WORD {
                self.at += 1;
                self.go(phase::NEXT, now, 32, 0);
            }
        }
        v
    }

    /// The port's write `a` at `now`; `ccr` is BRAIN's `CCR`, the bus's clock. The start bit falls as it is written.
    pub fn write(&mut self, port: &mut Mmc, a: &Access, value: u32, now: u64, ccr: u32) {
        let i = ((a.off & !3) >> 2) as usize;
        let (Some(r), Some(n)) = (port.reg.get_mut(i), port.n_wr.get_mut(i)) else {
            return;
        };
        *r = ngfxe_emu_bus::lanes::merge(*r, a, value);
        *n = n.wrapping_add(1);
        if a.off & !3 != CONTROL {
            return;
        }
        let control = *r;
        *r &= !CONTROL_START;
        if control & CONTROL_STOP != 0 {
            self.wait(phase::IDLE);
            // nothing runs, and no word waits [S]
            clear(port, STATUS_COMMAND_RUNS | STATUS_DATA_RUNS | STATUS_WORD);
        }
        if control & CONTROL_START != 0 {
            self.start(port, ((control >> 2) & 0xF) as u8, now, ccr);
        }
    }

    fn start(&mut self, port: &mut Mmc, k: u8, now: u64, ccr: u32) {
        self.n_commands += 1;
        self.kind = k;
        self.index = (port.value(COMMAND) & 0x3F) as u8;
        self.argument = port.value(ARGUMENT);
        self.divisor = divisor(ccr);
        port.reg[(STATUS >> 2) as usize] = 0;
        if k == kind::STATUS_BUSY || (kind::WRITE..=kind::READ_LAST).contains(&k) {
            set(port, STATUS_DATA_RUNS);
        }
        // the stop command after the block runs from the block's start (the module's text)
        if matches!(k, kind::WRITE_LAST | kind::READ_LAST) {
            set(port, STATUS_COMMAND_RUNS);
        }
        match k {
            // wanted at once: its channel was armed before this start, so no channel's start will move it
            kind::WRITE_NEXT | kind::WRITE_LAST => {
                self.phase = phase::FILL;
                self.due = now;
            }
            kind::READ_NEXT | kind::READ_LAST => self.block_in(port, now),
            _ => self.send(port, now),
        }
    }

    /// The command's 48 clocks, 8 to the response, 8 of its head and 32 of its first word.
    fn send(&mut self, port: &mut Mmc, now: u64) {
        set(port, STATUS_COMMAND_RUNS);
        let answered = if self.kind == kind::NONE { 0 } else { 8 + 8 + 32 };
        self.go(phase::COMMAND, now, 48 + answered, 0);
    }

    /// A block's bits from the card, with its start, its checksum and its end.
    fn block_in(&mut self, port: &Mmc, now: u64) {
        self.go(phase::FROM_CARD, now, block_len(port) as u64 * 8 + 18, ACCESS_US);
    }

    /// The copy engine moved the block: a block drained is over, one filled goes to the card.
    pub fn moved(&mut self, port: &Mmc, now: u64) {
        match self.phase {
            phase::DRAIN => self.go(phase::DATA_END, now, 8, 0),
            // its bits, and the card's word that they came whole
            phase::FILL => self.go(phase::TO_CARD, now, block_len(port) as u64 * 8 + 26, STORE_US),
            _ => {}
        }
    }

    /// What is due at `now`.
    pub fn tick(&mut self, port: &mut Mmc, card: &mut dyn CardBus, now: u64, fx: &mut Effects) {
        if now < self.due {
            return;
        }
        let nets = port.nets;
        let mut raise = |net: Option<ngfxe_emu_core::NetId>| {
            if let Some(n) = net {
                fx.raise(n);
            }
        };
        match self.phase {
            phase::COMMAND => {
                let answer = card.command(self.index, self.argument);
                if self.kind == kind::NONE {
                    self.wait(phase::IDLE);
                    clear(port, STATUS_COMMAND_RUNS);
                    raise(nets.response);
                    return;
                }
                let Some(a) = answer else {
                    self.n_timeouts += 1;
                    port.reg[(STATUS >> 2) as usize] |= STATUS_RESPONSE_TIMEOUT;
                    self.count = 0;
                    // the clocks of a response that did not come have passed; the rest of the time-out
                    let left = u64::from(port.value(RESPONSETIMEOUT)).saturating_sub(48);
                    self.go(phase::END, now, left, 0);
                    return;
                };
                (self.words, self.count, self.at) = (a.words, a.count.clamp(1, 4), 0);
                self.answer_index = a.index;
                self.word_there(port, now);
                raise(nets.word);
            }
            phase::NEXT => {
                self.word_there(port, now);
                raise(nets.word);
            }
            phase::END => {
                let answered = self.count > 0;
                clear(port, STATUS_COMMAND_RUNS);
                if answered {
                    port.reg[(COMMAND >> 2) as usize] = self.answer_index;
                } else {
                    // no data follows a command no card answered
                    clear(port, STATUS_DATA_RUNS);
                }
                match self.kind {
                    kind::READ if answered => self.block_in(port, now),
                    kind::WRITE if answered => self.wait(phase::FILL),
                    kind::STATUS_BUSY if answered => self.go(phase::BUSY, now, BUSY_CLOCKS, 0),
                    _ => self.wait(phase::IDLE),
                }
                raise(nets.response);
            }
            phase::FROM_CARD => {
                let len = block_len(port);
                if card.read(&mut self.block[..len]) {
                    self.wait(phase::DRAIN);
                } else {
                    self.go(phase::NO_DATA, now, u64::from(port.value(DATATIMEOUT)), 0);
                }
            }
            phase::TO_CARD => {
                let len = block_len(port);
                if card.write(&self.block[..len]) {
                    self.data_over(port, now);
                    raise(nets.data);
                    self.n_blocks += 1;
                } else {
                    self.go(phase::NO_DATA, now, u64::from(port.value(DATATIMEOUT)), 0);
                }
            }
            phase::DATA_END => {
                self.n_blocks += 1;
                self.data_over(port, now);
                raise(nets.data);
            }
            phase::NO_DATA => {
                self.n_timeouts += 1;
                port.reg[(STATUS >> 2) as usize] |= STATUS_DATA_TIMEOUT;
                self.data_over(port, now);
                raise(nets.data);
            }
            phase::BUSY => {
                self.data_over(port, now);
                raise(nets.data);
            }
            _ => self.due = u64::MAX,
        }
    }

    /// The word at [`Run::at`] into `ARGUMENT`, where it waits to be read: the next comes after its read, the end after the last
    /// without one.
    fn word_there(&mut self, port: &mut Mmc, now: u64) {
        port.reg[(ARGUMENT >> 2) as usize] = self.words[usize::from(self.at)];
        set(port, STATUS_WORD);
        if self.at + 1 < self.count {
            self.wait(phase::WORD);
        } else {
            self.go(phase::END, now, 8, 0);
        }
    }

    /// After a block: its data over, then the stop command where the kind has one, else nothing.
    fn data_over(&mut self, port: &mut Mmc, now: u64) {
        clear(port, STATUS_DATA_RUNS);
        match self.kind {
            kind::READ_LAST | kind::WRITE_LAST => self.send(port, now),
            _ => self.wait(phase::IDLE),
        }
    }
}

/// `DATABLOCKSIZE`, within what a block holds.
fn block_len(port: &Mmc) -> usize {
    (port.value(DATABLOCKSIZE) as usize).min(BLOCK)
}

/// `STATUS` with `bits` set.
const fn set(port: &mut Mmc, bits: u32) {
    port.reg[(STATUS >> 2) as usize] |= bits;
}

/// `STATUS` with `bits` clear.
const fn clear(port: &mut Mmc, bits: u32) {
    port.reg[(STATUS >> 2) as usize] &= !bits;
}
