// SPDX-License-Identifier: MPL-2.0

//! TI's TNETW1100B: the controller of an IEEE 802.11b network interface, on a processor's 16-bit memory bus. The chip
//! is an ARM7 with 64 KiB of RAM and no program of its own: the driver lays one into it at each start \[C:doc: the
//! 9500's service manual, the baseband chapter pp. 20 to 22; C:fw\]. That program isn't run here; the model stands for
//! what it does at the driver's interface, read from the driver of the 9500's 05.22 (`WlanPdd.pdd`, `0x50A1CD10`) and
//! from the program it lays, revision 1.10.24.5 \[C:fw\].
//!
//! **What it does here.** It says who it is, starts, takes its settings, and searches the channels its domain allows
//! for as long as the search asks. There is no other station: a search ends with nothing found, and nothing is ever
//! received. A command that would send, join or make a network is answered and has no effect; the model counts it
//! ([`Tnetw::n_unmodelled`]).
//!
//! | Offset | What the window holds |
//! |---|---|
//! | `+0x00` | the soft reset, 1 while it lasts |
//! | `+0x04`, `+0x08` | a register's address, its data |
//! | `+0x10` | the first block of a chain |
//! | `+0x14`, `+0x18` | an address in the chip's memory, the data there |
//! | `+0x1C` | how the memory's address goes on: it stays, or counts up ([`COUNTS_UP`]) |
//!
//! The window is 32 bytes, for the chip has four address lines, and repeats. A word is two halves, the low one first;
//! a store takes effect with the top half, and so does the count of the memory's address.
//!
//! **The start.** Out of its reset the chip's processor is held or finds no program. The driver reads the identity,
//! looks at the EEPROM, holds the processor ([`reg::HOLD`]), lays the program at address 0 and lets it go; the program
//! tells its start with [`event::START`] and names two mailboxes in its memory. The driver then lays a second program,
//! the radio's, where the first one ends, and divides the rest of the memory by the settings ([`setting`]).
//!
//! **A command** is a word in the mailbox with its arguments after it. The driver rings [`reg::BELL`], waits for
//! [`event::COMMAND`] and finds the outcome ([`status`]) in the word's top half.
//!
//! **The interrupt output** is low while an event stands that isn't masked, unless [`reg::LINE_OFF`] holds it high.
//!
//! **The EEPROM** beside the chip holds words for its registers and the station's address. What a phone's own holds is
//! that phone's; this one is made up ([`ADDRESS`]) and has the version the driver leaves as it is. A write to it lasts
//! as long as the machine's state: it is none of the phone's media.
//!
//! Chosen, for neither program tells \[S\]: [`START_US`], [`ANSWER_US`], the EEPROM's two times, [`DOMAIN`], and what
//! an unpowered chip reads, 0.

use alloc::boxed::Box;
use alloc::vec;
use core::fmt;

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Time, Timed, Width};
use ngfxe_emu_state::Visit;

/// The model's key, which the parts' descriptions name.
pub const MODEL_KEY: &str = "tnetw1100b"; // not-a-model-name: the chip's own name

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf; the node composes the name.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tnetw", STATE_VERSION);

/// The window's bytes, after which it repeats.
pub const SPAN: u32 = 0x20;
/// The chip's memory in bytes.
pub const MEMORY: usize = 0x1_0000;
/// The EEPROM's bytes.
pub const EEPROM: usize = 0x400;
/// The registers' bytes: an address past them is one of the memory.
const REGISTERS: u32 = 0x1000;

/// The window's words.
pub mod window {
    /// The soft reset.
    pub const RESET: u32 = 0x00;
    /// A register's address.
    pub const REG_ADDRESS: u32 = 0x04;
    /// Its data.
    pub const REG_DATA: u32 = 0x08;
    /// An address in the memory.
    pub const MEM_ADDRESS: u32 = 0x14;
    /// The data there.
    pub const MEM_DATA: u32 = 0x18;
    /// How the address goes on.
    pub const MEM_CONTROL: u32 = 0x1C;
}

/// The memory's address goes on by a word with each.
pub const COUNTS_UP: u32 = 0x0001_0000;
/// It follows the blocks of a frame, of which there are none here.
const FOLLOWS_BLOCKS: u32 = 0x0002_0000;

/// The registers, by their use in the two programs; the names are this model's.
pub mod reg {
    /// Rung by the driver: 1 a command, 2 a message read, 4 frames to send, 8 a received frame given back.
    pub const BELL: u32 = 0x07C;
    /// The events that don't move the interrupt output.
    pub const MASK: u32 = 0x098;
    /// Adds to the mask.
    pub const MASK_SET: u32 = 0x09C;
    /// Takes from it.
    pub const MASK_CLEAR: u32 = 0x0A0;
    /// The events that stand, masked or not ([`super::event`]).
    pub const EVENTS: u32 = 0x0A4;
    /// Clears those written as 1.
    pub const ACKNOWLEDGE: u32 = 0x0AC;
    /// The station's address, its last byte first, in this word and the next.
    pub const ADDRESS: u32 = 0x120;
    /// The EEPROM: 1 writes a byte, 2 reads one; both clear at the end.
    pub const EEPROM_CONTROL: u32 = 0x250;
    /// The byte's address.
    pub const EEPROM_ADDRESS: u32 = 0x254;
    /// The byte.
    pub const EEPROM_DATA: u32 = 0x258;
    /// The radio's register.
    pub const RADIO_ADDRESS: u32 = 0x268;
    /// Its byte.
    pub const RADIO_DATA: u32 = 0x26C;
    /// 1 writes it, 2 reads it.
    pub const RADIO_CONTROL: u32 = 0x270;
    /// Where the commands' mailbox lies.
    pub const COMMAND_BOX: u32 = 0x2A4;
    /// Where the messages' mailbox lies.
    pub const MESSAGE_BOX: u32 = 0x2A8;
    /// Bit 0 loads the registers from the EEPROM.
    pub const EEPROM_LOAD: u32 = 0x2D0;
    /// How the chip is strapped.
    pub const STRAPS: u32 = 0x2D4;
    /// 1 holds the chip's processor. A soft reset leaves it.
    pub const HOLD: u32 = 0x2D8;
    /// Bit 0 holds the interrupt output high.
    pub const LINE_OFF: u32 = 0x2E0;
    /// The end of the memory the program may use, from the EEPROM.
    pub const TOP: u32 = 0x800;
    /// The chip's identity.
    pub const IDENTITY: u32 = 0x900;
}

/// The events, which are the interrupt's sources.
pub mod event {
    /// A command has its outcome.
    pub const COMMAND: u32 = 0x0200;
    /// A message lies in its mailbox.
    pub const MESSAGE: u32 = 0x0400;
    /// A search has ended.
    pub const SEARCHED: u32 = 0x2000;
    /// The program has started.
    pub const START: u32 = 0x4000;
}

/// The commands.
pub mod command {
    /// Answered as the start is.
    pub const START: u16 = 0x00;
    /// Asks for a setting.
    pub const QUERY: u16 = 0x01;
    /// Gives one.
    pub const CONFIGURE: u16 = 0x02;
    /// Turns the receiver on, on a channel.
    pub const RECEIVER_ON: u16 = 0x03;
    /// Turns the transmitter on.
    pub const TRANSMITTER_ON: u16 = 0x04;
    /// Turns the receiver off.
    pub const RECEIVER_OFF: u16 = 0x05;
    /// Turns the transmitter off.
    pub const TRANSMITTER_OFF: u16 = 0x06;
    /// Searches the channels.
    pub const SEARCH: u16 = 0x08;
    /// Ends the search at its next channel.
    pub const STOP_SEARCH: u16 = 0x09;
    /// Joins a network, or makes one.
    pub const JOIN: u16 = 0x0B;
    /// Puts the chip to sleep.
    pub const SLEEP: u16 = 0x0F;
    /// Wakes it.
    pub const WAKE: u16 = 0x10;
    /// Lays the two lists of free blocks.
    pub const LAY_BLOCKS: u16 = 0x12;
    /// The four templates of frames the chip sends by itself, the first of them the search's request.
    pub const TEMPLATES: core::ops::RangeInclusive<u16> = 0x13..=0x16;
    /// The test of the chip's parts.
    pub const TEST: u16 = 0x17;
    /// Starts the radio's program.
    pub const RADIO: u16 = 0x18;
    /// The last one.
    pub const LAST: u16 = 0x19;
}

/// The settings a model of the memory has to know; the others are kept and given back.
pub mod setting {
    /// The receiver's and the transmitter's queues, in two forms.
    pub const QUEUES: [u16; 2] = [0x0002, 0x0003];
    /// The size of a block.
    pub const BLOCK: u16 = 0x0004;
    /// The blocks: where each pool starts, and how many it has.
    pub const POOLS: u16 = 0x0005;
    /// The keys the chip has room for.
    pub const KEYS: u16 = 0x0007;
    /// The memory's division, ten addresses ([`super::map`]).
    pub const MEMORY_MAP: u16 = 0x0008;
    /// A count the driver may only ask for.
    pub const ASKED_ONLY: u16 = 0x000E;
    /// The station's address.
    pub const ADDRESS: u16 = 0x1001;
    /// The regulatory domain, which says what channels there are.
    pub const DOMAIN: u16 = 0x100A;
}

/// The places of [`setting::MEMORY_MAP`].
pub mod map {
    /// The program's start.
    pub const CODE_START: usize = 0;
    /// Its last word, the radio's program with it.
    pub const CODE_END: usize = 1;
    /// The keys.
    pub const KEYS_START: usize = 2;
    /// Their end.
    pub const KEYS_END: usize = 3;
    /// The templates.
    pub const TEMPLATES_START: usize = 4;
    /// Their end.
    pub const TEMPLATES_END: usize = 5;
    /// The queues.
    pub const QUEUES_START: usize = 6;
    /// Their end.
    pub const QUEUES_END: usize = 7;
    /// The blocks.
    pub const POOL_START: usize = 8;
    /// Their end.
    pub const POOL_END: usize = 9;
}

/// A command's outcome.
pub mod status {
    /// Done.
    pub const DONE: u16 = 0x01;
    /// No such command.
    pub const UNKNOWN: u16 = 0x02;
    /// No such setting.
    pub const NO_SETTING: u16 = 0x03;
    /// A channel the domain doesn't allow.
    pub const CHANNEL: u16 = 0x05;
    /// A setting that can't be given.
    pub const NOT_GIVEN: u16 = 0x07;
    /// A setting that can't be asked for.
    pub const NOT_ASKED: u16 = 0x0C;
    /// The receiver is off already.
    pub const RECEIVER_OFF: u16 = 0x0D;
    /// A value the setting doesn't take.
    pub const VALUE: u16 = 0x0E;
    /// A search is under way.
    pub const SEARCHING: u16 = 0x0F;
}

/// What the chip identifies itself with \[C:fw: `0x50A1D43C`\].
pub const IDENTITY: u32 = 0x8400_104C;
/// [`reg::STRAPS`] out of the reset: the bits the driver wants, and no others \[D: `0x50A1D464`\].
const STRAPS: u32 = 0x00E0;

/// The station's address of the made EEPROM, its last byte first as the chip keeps it: 02:00:00:00:00:01, a locally
/// administered one, no real chip's \[S\].
pub const ADDRESS: [u8; 6] = [0x01, 0x00, 0x00, 0x00, 0x00, 0x02];
/// The end of the program's memory in the made EEPROM, as in the driver's own image of one.
const TOP: u32 = 0xFF00;
/// Where the EEPROM has its version and its mark.
const EEPROM_VERSION: usize = 0x3FC;
/// The version the driver leaves as it is, and the mark by which it takes the contents for an EEPROM's
/// \[C:fw: `0x50A20280`\].
const EEPROM_LABEL: [u8; 4] = [4, 0, 0xCE, 0x79];
/// The domain before the driver gives one: ETSI's \[S\].
pub const DOMAIN: u8 = 0x30;

/// From the processor's release to [`event::START`] \[S\].
pub const START_US: u64 = 20_000;
/// From the bell to a command's outcome \[S\].
pub const ANSWER_US: u64 = 100;
/// A byte read from the EEPROM \[S: four bytes on a two-wire bus at 400 kHz\].
pub const EEPROM_READ_US: u64 = 100;
/// A byte written to it \[S: the usual time of such a part\].
pub const EEPROM_WRITE_US: u64 = 5_000;
/// The unit of a search's times \[C:fw: `0xB000` of the program's 44 MHz ticks\].
pub const TIME_UNIT_US: u64 = 1_024;

/// The program's first word after its vectors, which it names as its start.
const CODE_START: u32 = 0x30;
/// What the program keeps free at the memory's top, then the message's mailbox, and the command's below that.
const TOP_KEPT: u32 = 8;
const MESSAGE_BOX: u32 = 0x2C;
const COMMAND_BOX: u32 = 0x184;
/// The least memory in which the program can lay the two.
const TOP_LEAST: u32 = 0x1000;
/// The mark of the last block in a list.
const LAST_BLOCK: u32 = 0x0200_0000;
/// The message that a search has ended.
const MESSAGE_SEARCHED: u32 = 1;
/// A search's channels: every one of the domain.
const ALL_CHANNELS: u16 = 0x8000;
/// A search's rounds: until it is stopped.
const FOR_EVER: u16 = 0xFFFF;
/// A search's options: listen, send no request.
const LISTENS: u8 = 1;

/// The bytes of a setting kept: longer ones are the queues' and the like, which the model takes apart.
const KEPT: usize = 48;
/// The places for them: the settings below `0x20`, then those from `0x1000`.
const PLACES: usize = 0x40;

/// The place of setting `number`; `None` for one the program doesn't know.
const fn place(number: u16) -> Option<usize> {
    match number {
        0x0002..=0x0008 | 0x000A | 0x000C..=0x0016 | 0x0018..=0x001A => Some(number as usize),
        0x1001 | 0x1005..=0x100B | 0x100D..=0x1011 => Some(0x20 + (number as usize & 0x1F)),
        _ => None,
    }
}

/// The channels of domain `domain`, channel 1 the lowest bit; `None` for one the program doesn't know \[C:fw\].
#[must_use]
pub const fn channels(domain: u8) -> Option<u16> {
    match domain {
        0x10 | 0x20 => Some(0x07FF),
        0x30 => Some(0x1FFF),
        0x31 => Some(0x0600),
        0x32 => Some(0x1E00),
        0x40 => Some(0x2000),
        0x41 => Some(0x3FFF),
        0x51 => Some(0x01FC),
        _ => None,
    }
}

/// The chip and its EEPROM.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct Tnetw {
    /// The master's ticks in a microsecond.
    #[fact("the master's ticks in a microsecond")]
    ticks_per_us: u64,
    /// Powered, and out of its reset.
    #[state]
    on: bool,
    /// The window's words, as written.
    #[state]
    words: [u32; 8],
    /// The registers.
    #[state]
    regs: Box<[u32]>,
    /// The memory.
    #[state]
    memory: Box<[u8]>,
    /// The EEPROM.
    #[state]
    eeprom: Box<[u8]>,
    /// The radio's registers.
    #[state]
    radio: [u8; 0x100],
    /// The last word laid into the memory while the processor was held: the program's end.
    #[state]
    laid: u32,
    /// The program runs.
    #[state]
    runs: bool,
    /// When it will; 0 for no start under way. The other times are the same.
    #[state]
    start_at: u64,
    /// When the command under way has its outcome.
    #[state]
    answer_at: u64,
    /// The event that tells it.
    #[state]
    answer: u32,
    /// When the EEPROM is done.
    #[state]
    eeprom_at: u64,
    /// When the search began.
    #[state]
    search_from: u64,
    /// Its time on a channel; 0 without a search.
    #[state]
    search_step: u64,
    /// Its end; 0 for a search without one.
    #[state]
    search_at: u64,
    /// The receiver is on.
    #[state]
    receives: bool,
    /// The memory's division ([`map`]).
    #[state]
    map: [u32; 10],
    /// The templates laid, a bit each from [`command::TEMPLATES`]' first.
    #[state]
    templates: u8,
    /// The settings given.
    #[state]
    settings: Box<[u8]>,
    /// A bit for each that was.
    #[state]
    given: u64,
    /// A bit for each that was asked for and never given.
    #[state]
    asked: u64,
    /// A bit for each command answered without its effect.
    #[state]
    unmodelled: u32,
    /// Starts of the program.
    #[state]
    pub n_starts: u64,
    /// Commands.
    #[state]
    pub n_commands: u64,
    /// Searches.
    #[state]
    pub n_searches: u64,
    /// Commands answered without their effect, frames the driver would send, and accesses along a frame's blocks.
    #[state]
    pub n_unmodelled: u64,
}

impl Tnetw {
    /// The chip without power, with a made EEPROM, on a master of `ticks_per_us` ticks a microsecond.
    #[must_use]
    pub fn new(ticks_per_us: u64) -> Tnetw {
        let zeros = |n: usize| vec![0; n].into_boxed_slice();
        let mut chip = Tnetw {
            ticks_per_us,
            on: false,
            words: [0; 8],
            regs: vec![0; REGISTERS as usize / 4].into_boxed_slice(),
            memory: zeros(MEMORY),
            eeprom: made_eeprom(),
            radio: [0; 0x100],
            laid: 0,
            runs: false,
            start_at: 0,
            answer_at: 0,
            answer: 0,
            eeprom_at: 0,
            search_from: 0,
            search_step: 0,
            search_at: 0,
            receives: false,
            map: [0; 10],
            templates: 0,
            settings: zeros(PLACES * KEPT),
            given: 0,
            asked: 0,
            unmodelled: 0,
            n_starts: 0,
            n_commands: 0,
            n_searches: 0,
            n_unmodelled: 0,
        };
        chip.lose_power();
        chip
    }

    /// The supply's switch and the reset input, high for `powered` and `released`, at `now`. Without either the chip
    /// is as new, but for its EEPROM. Whether it went on or off.
    pub fn pins(&mut self, powered: bool, released: bool, now: Time) -> bool {
        let on = powered && released;
        if on == self.on {
            return false;
        }
        self.catch_up(now);
        self.lose_power();
        self.on = on;
        true
    }

    /// Whether the interrupt output is low.
    #[must_use]
    pub fn asks(&self) -> bool {
        self.on && self.get(reg::EVENTS) & !self.get(reg::MASK) != 0 && self.get(reg::LINE_OFF) & 1 == 0
    }

    /// Everything but the EEPROM and the counts as at power-on.
    fn lose_power(&mut self) {
        self.on = false;
        self.words = [0; 8];
        self.memory.fill(0);
        self.radio = [0; 0x100];
        self.laid = 0;
        self.regs[reg::HOLD as usize / 4] = 0;
        self.eeprom_at = 0;
        self.reset_registers();
    }

    /// The soft reset: the registers as at power-on but for the hold, and the program stopped.
    fn reset_registers(&mut self) {
        let hold = self.get(reg::HOLD);
        self.regs.fill(0);
        self.regs[reg::HOLD as usize / 4] = hold;
        self.regs[reg::STRAPS as usize / 4] = STRAPS;
        self.regs[reg::IDENTITY as usize / 4] = IDENTITY;
        self.stop();
    }

    /// The program runs no more, and forgets what it was told.
    fn stop(&mut self) {
        self.runs = false;
        self.start_at = 0;
        self.answer_at = 0;
        self.end_search();
        self.receives = false;
        self.map = [0; 10];
        self.templates = 0;
        self.settings.fill(0);
        self.given = 0;
    }

    fn end_search(&mut self) {
        self.search_step = 0;
        self.search_at = 0;
    }

    fn after(&self, now: Time, us: u64) -> u64 {
        now.0 + us * self.ticks_per_us
    }

    /// Whether the soft reset lasts.
    fn in_reset(&self) -> bool {
        self.words[window::RESET as usize / 4] & 1 != 0
    }

    /// The processor starts at address 0, where nothing holds it and a program lies there.
    fn go(&mut self, now: Time) {
        let free = !self.in_reset() && self.get(reg::HOLD) & 1 == 0;
        if free && !self.runs && self.start_at == 0 && self.word(0) != 0 {
            self.start_at = self.after(now, START_US);
        }
    }

    /// The program has started: it names its mailboxes and its memory. One whose memory has no top known stays silent.
    fn started(&mut self) {
        let top = self.get(reg::TOP) % MEMORY as u32;
        if top < TOP_LEAST {
            return;
        }
        self.runs = true;
        self.n_starts += 1;
        let messages = top - TOP_KEPT - MESSAGE_BOX;
        let commands = messages - COMMAND_BOX;
        self.regs[reg::MESSAGE_BOX as usize / 4] = messages;
        self.regs[reg::COMMAND_BOX as usize / 4] = commands;
        self.set_word(messages, 0);
        self.set_word(commands, 0);
        self.map[map::CODE_START] = CODE_START;
        self.map[map::CODE_END] = self.laid;
        self.map[map::POOL_END] = commands - 4;
        if let Some(at) = place(setting::DOMAIN) {
            self.settings[at * KEPT] = DOMAIN;
            self.given |= 1 << at;
        }
        self.raise(event::START);
    }

    fn raise(&mut self, events: u32) {
        self.regs[reg::EVENTS as usize / 4] |= events;
    }

    /// What is due by `now`.
    fn catch_up(&mut self, now: Time) {
        let due = |at: &mut u64| {
            let is = *at != 0 && *at <= now.0;
            if is {
                *at = 0;
            }
            is
        };
        if due(&mut self.eeprom_at) {
            self.regs[reg::EEPROM_CONTROL as usize / 4] = 0;
        }
        if due(&mut self.start_at) {
            self.started();
        }
        if due(&mut self.answer_at) {
            self.raise(self.answer);
        }
        if due(&mut self.search_at) {
            self.end_search();
            // an earlier message the driver never read is one lost
            let old = self.get(reg::MESSAGE_BOX);
            let lost = if self.word(old) >> 16 > 1 { 0x8000_0000 } else { 0 };
            self.set_word(old, lost | MESSAGE_SEARCHED);
            self.raise(event::MESSAGE | event::SEARCHED);
        }
    }

    /// The register at `at`, or the memory's word where the registers end.
    fn get(&self, at: u32) -> u32 {
        if at < REGISTERS {
            self.regs[at as usize / 4]
        } else {
            self.word(at)
        }
    }

    /// The memory's word at `at`, 0 past its end.
    fn word(&self, at: u32) -> u32 {
        let at = at as usize & !3;
        match self.memory.get(at..at.wrapping_add(4)) {
            Some(&[a, b, c, d]) => u32::from_le_bytes([a, b, c, d]),
            _ => 0,
        }
    }

    fn set_word(&mut self, at: u32, v: u32) {
        let at = at as usize & !3;
        if let Some(to) = self.memory.get_mut(at..at.wrapping_add(4)) {
            to.copy_from_slice(&v.to_le_bytes());
        }
    }

    fn byte(&self, at: u32) -> u8 {
        self.memory.get(at as usize).copied().unwrap_or(0)
    }

    fn half(&self, at: u32) -> u16 {
        u16::from_le_bytes([self.byte(at), self.byte(at + 1)])
    }

    /// A register written.
    fn set(&mut self, at: u32, v: u32, now: Time) {
        if at >= REGISTERS {
            self.set_word(at, v);
            return;
        }
        let was = self.get(at);
        let mut kept = v;
        match at {
            reg::IDENTITY | reg::EVENTS => kept = was,
            reg::MASK_SET | reg::MASK_CLEAR => {
                let mask = &mut self.regs[reg::MASK as usize / 4];
                *mask = if at == reg::MASK_SET { *mask | v } else { *mask & !v };
                kept = 0;
            }
            reg::ACKNOWLEDGE => {
                self.regs[reg::EVENTS as usize / 4] &= !v;
                kept = 0;
            }
            reg::BELL => {
                kept = 0;
                if v & 0xC != 0 {
                    self.n_unmodelled += 1;
                }
            }
            reg::EEPROM_LOAD => {
                kept = v & !1;
                if v & 1 != 0 {
                    self.load_registers();
                }
            }
            reg::EEPROM_CONTROL if v & 3 != 0 => {
                let byte = self.get(reg::EEPROM_ADDRESS) as usize % EEPROM;
                let us = if v & 1 != 0 {
                    self.eeprom[byte] = self.get(reg::EEPROM_DATA) as u8;
                    EEPROM_WRITE_US
                } else {
                    self.regs[reg::EEPROM_DATA as usize / 4] = self.eeprom[byte].into();
                    EEPROM_READ_US
                };
                self.eeprom_at = self.after(now, us);
            }
            reg::RADIO_CONTROL => {
                kept = 0;
                let n = self.get(reg::RADIO_ADDRESS) as usize % self.radio.len();
                if v & 1 != 0 {
                    self.radio[n] = self.get(reg::RADIO_DATA) as u8;
                } else if v & 2 != 0 {
                    self.regs[reg::RADIO_DATA as usize / 4] = self.radio[n].into();
                }
            }
            _ => {}
        }
        self.regs[at as usize / 4] = kept;
        match at {
            reg::HOLD if v & 1 != 0 => {
                self.stop();
                self.laid = 0;
            }
            reg::HOLD => self.go(now),
            reg::BELL if v & 1 != 0 && self.runs => self.obey(now),
            _ => {}
        }
    }

    /// The EEPROM's list into the registers: a count of words, a register's address in two bytes, the words; a count of
    /// 0 ends it.
    fn load_registers(&mut self) {
        let mut rest = &self.eeprom[..EEPROM_VERSION];
        while let [n, a, b, words @ ..] = rest
            && *n != 0
        {
            let mut at = u32::from(u16::from_le_bytes([*a, *b]));
            let (words, after) = words.split_at(words.len().min(usize::from(*n) * 4));
            for w in words.chunks_exact(4) {
                if at < REGISTERS {
                    self.regs[at as usize / 4] = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
                }
                at += 4;
            }
            rest = after;
        }
    }

    /// The command in the mailbox, which lies in the memory whatever the driver made of the register.
    fn obey(&mut self, now: Time) {
        let at = self.get(reg::COMMAND_BOX) & (MEMORY as u32 - 4);
        let word = self.word(at);
        let (number, args) = (word as u16, at + 4);
        self.n_commands += 1;
        self.answer = event::COMMAND;
        let outcome = if word >> 16 != 0 || number > command::LAST {
            status::UNKNOWN
        } else {
            self.answered(number, args, now)
        };
        self.set_word(at, u32::from(outcome) << 16 | u32::from(number));
        self.answer_at = self.after(now, ANSWER_US);
    }

    /// The outcome of command `number`, its arguments at `args`.
    fn answered(&mut self, number: u16, args: u32, now: Time) -> u16 {
        match number {
            command::START => self.answer = event::START,
            command::QUERY => return self.query(args),
            command::CONFIGURE => return self.configure(args),
            command::RECEIVER_ON => self.receives = true,
            command::TRANSMITTER_ON if !self.allows(u16::from(self.byte(args))) => return status::CHANNEL,
            command::RECEIVER_OFF if !core::mem::take(&mut self.receives) => return status::RECEIVER_OFF,
            command::TRANSMITTER_ON
            | command::RECEIVER_OFF
            | command::TRANSMITTER_OFF
            | command::SLEEP
            | command::WAKE => {}
            command::SEARCH => return self.search(args, now),
            command::STOP_SEARCH => self.stop_search(now),
            command::LAY_BLOCKS => self.lay_blocks(),
            0x13..=0x16 => self.lay_template(number, args),
            command::RADIO => {
                let end = self.map[map::CODE_END];
                self.map[map::CODE_END] = end.wrapping_add(self.word(args + 4));
            }
            _ => {
                self.n_unmodelled += 1;
                self.unmodelled |= 1 << number;
                if number == command::JOIN && !self.allows(u16::from(self.byte(args + 0xE))) {
                    return status::CHANNEL;
                }
                if number == command::TEST && self.byte(args) == 0xFF {
                    self.answer = event::START;
                }
            }
        }
        status::DONE
    }

    /// Whether the domain has channel `n`, 0 for the program's own, 11.
    fn allows(&self, n: u16) -> bool {
        let n = if n == 0 { 11 } else { n };
        n <= 16 && self.channels() >> (n - 1) & 1 != 0
    }

    /// The domain's channels.
    fn channels(&self) -> u16 {
        let domain = place(setting::DOMAIN).map_or(DOMAIN, |at| self.settings[at * KEPT]);
        channels(domain).unwrap_or(0)
    }

    /// The setting asked for at `args`: its number, its length, room for its bytes.
    fn query(&mut self, args: u32) -> u16 {
        let (number, len, data) = (self.half(args), usize::from(self.half(args + 2)), args + 4);
        let Some(at) = place(number) else {
            return status::NO_SETTING;
        };
        match number {
            setting::KEYS => return status::NOT_ASKED,
            setting::MEMORY_MAP => {
                for (word, to) in self.map.into_iter().zip((data..).step_by(4)) {
                    self.set_word(to, word);
                }
            }
            setting::ADDRESS => {
                self.set_word(data, self.get(reg::ADDRESS));
                self.set_word(data + 4, self.get(reg::ADDRESS + 4));
            }
            _ => {
                if self.given >> at & 1 == 0 {
                    self.asked |= 1 << at;
                }
                let kept = &self.settings[at * KEPT..][..len.min(KEPT)];
                if let Some(to) = self.memory.get_mut(data as usize..data as usize + kept.len()) {
                    to.copy_from_slice(kept);
                }
            }
        }
        status::DONE
    }

    /// The setting given at `args`.
    fn configure(&mut self, args: u32) -> u16 {
        let (number, len, data) = (self.half(args), usize::from(self.half(args + 2)), args + 4);
        let Some(at) = place(number) else {
            return status::NO_SETTING;
        };
        match number {
            setting::ASKED_ONLY => return status::NOT_GIVEN,
            setting::DOMAIN if channels(self.byte(data)).is_none() => return status::VALUE,
            setting::MEMORY_MAP => {
                self.map = core::array::from_fn(|n| self.word(data + 4 * n as u32));
            }
            setting::KEYS => self.divide_keys(data),
            setting::ADDRESS => {
                self.regs[reg::ADDRESS as usize / 4] = self.word(data);
                self.regs[reg::ADDRESS as usize / 4 + 1] = self.half(data + 4).into();
            }
            n if setting::QUEUES.contains(&n) => {
                self.map[map::QUEUES_END] = self.map[map::QUEUES_START].wrapping_add(self.word(data));
            }
            _ => {}
        }
        self.given |= 1 << at;
        let from = data as usize;
        if let Some(bytes) = self.memory.get(from..from + len.min(KEPT)) {
            self.settings[at * KEPT..][..bytes.len()].copy_from_slice(bytes);
        }
        status::DONE
    }

    /// The room for the keys, behind the programs.
    fn divide_keys(&mut self, data: u32) {
        let (keys, option) = (u32::from(self.half(data)), self.byte(data + 2));
        let start = self.map[map::CODE_END].wrapping_add(4);
        // a table of hashes in front, where the option leaves them on
        let (keys, table) = if option & 9 == 0 {
            (keys, 4 << (keys >> 6).min(8))
        } else {
            (0, 0)
        };
        self.map[map::KEYS_START] = start;
        self.map[map::KEYS_END] = start.wrapping_add(table + keys * 0x64 + 0x190);
    }

    /// The bytes of a block, by the setting.
    fn block(&self) -> u32 {
        let at = usize::from(setting::BLOCK) * KEPT;
        u32::from(u16::from_le_bytes([self.settings[at], self.settings[at + 1]])).max(4)
    }

    /// The two lists of free blocks: each one's first word names the next, the last carries a mark.
    fn lay_blocks(&mut self) {
        let pools = &self.settings[usize::from(setting::POOLS) * KEPT..][..KEPT];
        let word = |n: usize| u32::from_le_bytes([pools[n], pools[n + 1], pools[n + 2], pools[n + 3]]);
        let count = |n: usize| u32::from(u16::from_le_bytes([pools[n], pools[n + 1]]));
        let block = self.block();
        for (from, n) in [(word(8), count(16)), (word(12), count(18))] {
            for k in 0..n.min(MEMORY as u32 / block) {
                let at = from.wrapping_add(k * block);
                let next = if k + 1 == n {
                    LAST_BLOCK
                } else {
                    at.wrapping_add(block) >> 5
                };
                self.set_word(at, next);
            }
        }
    }

    /// The template of command `number`, its length and its bytes at `args`: the first time each takes room.
    fn lay_template(&mut self, number: u16, args: u32) {
        let bit = 1 << (number - command::TEMPLATES.start());
        if self.templates == 0 {
            self.map[map::TEMPLATES_END] = self.map[map::TEMPLATES_START];
        }
        if self.templates & bit != 0 {
            return;
        }
        self.templates |= bit;
        let len = u32::from(self.half(args));
        let end = self.map[map::TEMPLATES_END];
        self.map[map::TEMPLATES_END] = if number >= 0x15 {
            // these two go out as frames do, in blocks
            let room = self.block() - 4;
            let pieces = if len <= room { 0 } else { len.div_ceil(room.max(1)) };
            (end.wrapping_add(31) & !31).wrapping_add(len + 4 * pieces + 4) & !3
        } else {
            end.wrapping_add(len + 4) & !3
        };
    }

    /// The search asked for at `args`, whose end is its time on every channel later.
    fn search(&mut self, args: u32, now: Time) -> u16 {
        if self.search_step != 0 {
            return status::SEARCHING;
        }
        let (rounds, first, which) = (self.half(args), self.half(args + 2), self.half(args + 4));
        let steps = if which == ALL_CHANNELS {
            self.channels().count_ones()
        } else if self.allows(first) {
            1
        } else {
            return status::CHANNEL;
        };
        let listens = self.byte(args + 7) & LISTENS != 0;
        let units = self.half(args + if listens { 0xA } else { 8 });
        self.n_searches += 1;
        self.search_from = self.after(now, ANSWER_US);
        self.search_step = u64::from(units.max(1)) * TIME_UNIT_US * self.ticks_per_us;
        if rounds != FOR_EVER {
            let steps = u64::from(steps) * u64::from(rounds.max(1));
            self.search_at = self.search_from + steps * self.search_step;
        }
        status::DONE
    }

    /// The search under way ends with the channel it is on.
    fn stop_search(&mut self, now: Time) {
        if self.search_step == 0 {
            return;
        }
        let steps = now.0.saturating_sub(self.search_from) / self.search_step + 1;
        let end = self.search_from + steps * self.search_step;
        if self.search_at == 0 || end < self.search_at {
            self.search_at = end;
        }
    }

    /// The half of the window at `off`, read.
    fn read_half(&mut self, off: u32) -> u16 {
        let top = off & 2 != 0;
        let word = match off & !3 {
            window::REG_DATA => self.get(self.words[window::REG_ADDRESS as usize / 4]),
            window::MEM_DATA => {
                let v = if self.follows_blocks() {
                    0
                } else {
                    self.word(self.place())
                };
                if top {
                    self.next_word();
                }
                v
            }
            at => self.words[at as usize / 4],
        };
        if top { (word >> 16) as u16 } else { word as u16 }
    }

    /// The half of the window at `off`, written.
    fn write_half(&mut self, off: u32, v: u16, now: Time) {
        let n = off as usize / 4;
        let word = self.words[n];
        self.words[n] = if off & 2 != 0 {
            word & 0xFFFF | u32::from(v) << 16
        } else {
            word & 0xFFFF_0000 | u32::from(v)
        };
        let word = self.words[n];
        match (off & !3, off & 2 != 0) {
            (window::RESET, false) if v & 1 != 0 => self.reset_registers(),
            (window::RESET, false) => self.go(now),
            (window::REG_DATA, true) => self.set(self.words[window::REG_ADDRESS as usize / 4], word, now),
            (window::MEM_DATA, true) => {
                if !self.follows_blocks() {
                    let at = self.place();
                    self.set_word(at, word);
                    if self.get(reg::HOLD) & 1 != 0 && (at as usize) < MEMORY {
                        self.laid = self.laid.max(at);
                    }
                }
                self.next_word();
            }
            _ => {}
        }
    }

    /// The memory's address in the window.
    fn place(&self) -> u32 {
        self.words[window::MEM_ADDRESS as usize / 4]
    }

    fn follows_blocks(&self) -> bool {
        self.words[window::MEM_CONTROL as usize / 4] & FOLLOWS_BLOCKS != 0
    }

    /// The memory's address goes on after a word, or an access along a frame's blocks is counted.
    fn next_word(&mut self) {
        if self.follows_blocks() {
            self.n_unmodelled += 1;
        } else if self.words[window::MEM_CONTROL as usize / 4] & COUNTS_UP != 0 {
            let at = &mut self.words[window::MEM_ADDRESS as usize / 4];
            *at = at.wrapping_add(4);
        }
    }

    /// The report's line.
    ///
    /// # Errors
    ///
    /// What `out` refuses.
    pub fn report(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(
            out,
            "wlan      {} start(s), {} command(s), {} search(es), {} not modelled",
            self.n_starts, self.n_commands, self.n_searches, self.n_unmodelled
        )?;
        for (what, bits) in [
            ("commands", u64::from(self.unmodelled)),
            ("asked, never given:", self.asked),
        ] {
            if bits != 0 {
                write!(out, "; {what}")?;
                for n in (0..64).filter(|n| bits >> n & 1 != 0) {
                    // a setting's place past the first row is one from 0x1000
                    let number = if n < 0x20 { n } else { 0x1000 + (n - 0x20) };
                    write!(out, " 0x{number:X}")?;
                }
            }
        }
        writeln!(out)
    }
}

/// The EEPROM of a made phone: the station's address and the memory's top for the registers, its version and its mark.
fn made_eeprom() -> Box<[u8]> {
    let [a, b, c, d, e, f] = ADDRESS;
    let mut bytes = vec![0; EEPROM].into_boxed_slice();
    let lists: [(u32, &[u32]); 2] = [
        (
            reg::ADDRESS,
            &[u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, 0, 0])],
        ),
        (reg::TOP, &[TOP]),
    ];
    let list = lists.iter().flat_map(|(at, words)| {
        let [lo, hi, ..] = at.to_le_bytes();
        let head = [words.len() as u8, lo, hi];
        head.into_iter().chain(words.iter().flat_map(|w| w.to_le_bytes()))
    });
    for (to, from) in bytes.iter_mut().zip(list) {
        *to = from;
    }
    bytes[EEPROM_VERSION..].copy_from_slice(&EEPROM_LABEL);
    bytes
}

impl Device for Tnetw {
    // Its known-limitations row is `ngfxe-part-wireless::tnetw`.
    const FIDELITY: Fidelity = Fidelity {
        device: "tnetw",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.catch_up(a.time);
        if !self.on {
            return 0;
        }
        let off = a.off % SPAN;
        match a.width {
            Width::W32 => {
                let low = self.read_half(off & !3);
                u32::from(low) | u32::from(self.read_half(off & !3 | 2)) << 16
            }
            Width::W16 => self.read_half(off & !1).into(),
            Width::W8 => (self.read_half(off & !1) >> (8 * (off & 1)) & 0xFF).into(),
        }
    }

    fn write(&mut self, a: &Access, value: u32, _: &mut Effects) {
        self.catch_up(a.time);
        if !self.on {
            return;
        }
        let off = a.off % SPAN;
        match a.width {
            Width::W32 => {
                self.write_half(off & !3, value as u16, a.time);
                self.write_half(off & !3 | 2, (value >> 16) as u16, a.time);
            }
            // the chip has no lines for a single byte: it takes both lanes
            Width::W16 | Width::W8 => self.write_half(off & !1, value as u16, a.time),
        }
    }

    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        None
    }

    /// The supply gone and back. A reset of the processor beside it isn't one of the chip's: that comes at its pins.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.lose_power();
    }
}

impl Timed for Tnetw {
    fn next_due(&self) -> Time {
        [self.start_at, self.answer_at, self.eeprom_at, self.search_at]
            .into_iter()
            .filter(|at| *at != 0)
            .min()
            .map_or(Time::NEVER, Time)
    }

    fn advance(&mut self, now: Time, _: &mut Ctx) {
        self.catch_up(now);
    }
}
