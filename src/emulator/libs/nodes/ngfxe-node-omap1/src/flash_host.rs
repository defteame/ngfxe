// SPDX-License-Identifier: MPL-2.0

//! The host of a flash loader: what the phone's own flashing mode does around the loader it was sent, so a medium is
//! laid by the maker's own writer.
//!
//! A loader is a program for the MPU. The phone's flashing mode takes it over the cable, puts it into memory and calls
//! it: once to clear and set its own data, once to start it, giving it seven services, then once for each message of
//! the cable. The loader calls the services: a buffer for an answer, the sending of one, a restart, a line of text.
//! [`FlashHost`] plays that side. It writes no byte of the medium and knows nothing of what the loader writes.
//!
//! Known, from one loader read in full \[C:fw: a loader of the DiskOnChip, its entries, its use of the services and its
//! messages\]: the block at the payload's `+0x80` ([`MAGIC`], then the entries for a message, for the start, for the
//! last result, and for its data), the order of the services, the messages' form, and which services wait. The seventh
//! service is known from the 7710's loader, which prints its steps and its errors through it. Not known:
//! how the phone's flashing mode itself answers, as it is not modelled; its buffers' size and place here are ngfxe's
//! own.
//!
//! Between two calls the MPU stands at the return's trap; time passes only inside a call.
//!
//! [`lay_chip`] is the whole of it for an erased chip: the loader's file, the chip's division, the package's files.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_bytes::endian::le_u32;
use ngfxe_emu_core::{NodeRun, Processor, RunExit, Time};

use crate::boot::{self, CLOCKS, NO_WATCHDOG};
use crate::node::Omap1Node;

/// The word before a loader's entries \[C:fw: at `+0x80` of every loader of the chip read, two makers' parts\].
pub const MAGIC: u32 = 0x7432_1987;
/// Where the loader of the DiskOnChip runs from \[C:fw: its own addresses\].
const LOADER: u32 = crate::SDRAM_BASE;
/// A block of a package's file as [`lay_chip`] sends it.
const BLOCK: usize = 0x8000;
/// Where the entries' block lies in the payload.
const ENTRIES: usize = 0x80;

/// The messages' resource: the flashing mode's.
pub const RESOURCE: u8 = 0x6F;
/// A message's bytes before its data.
pub const HEAD: usize = 10;
/// The bytes of a message its length field leaves out.
const UNCOUNTED: usize = 6;
/// The header of a record of a file the loader writes.
const RECORD: usize = 16;
/// What begins the data of the record that divides the chip ([`area`]).
const DIVISION: u32 = 0x9912_3457;

/// The loader's messages, by the host's requests; an answer has bit 5 turned.
pub mod message {
    /// The loader is to restart the phone.
    pub const RESTART: u8 = 0x04;
    /// Asks for the state.
    pub const STATE: u8 = 0x05;
    /// The data's block size and length; opens the medium.
    pub const BEGIN: u8 = 0x4A;
    /// One block of the data.
    pub const BLOCK: u8 = 0x4B;
    /// The version, sent by itself at the start.
    pub const VERSION: u8 = 0xF0;
}

/// What the state's answer gives.
pub mod state {
    /// Started, nothing written.
    pub const STARTED: u8 = 0xE0;
    /// The data's blocks are under way.
    pub const WRITING: u8 = 0xFE;
    /// All the data are written and the medium closed.
    pub const DONE: u8 = 0xFC;
}

/// Where the host keeps its own things: 1 MiB of the SDRAM the loader does not use.
const HOST: u32 = 0x1200_0000;
/// The services' traps, a word each: `bx lr`.
const TRAPS: u32 = HOST;
/// The trap a call returns to: a branch to itself.
const RETURN: u32 = trap(TRAPS_IN_ALL - 1);
/// The program that sets the chip up before the loader's start.
const PREPARE: u32 = HOST + 0x800;
/// The answers' buffers, one after another in turn.
const ANSWERS: u32 = HOST + 0x1000;
/// One answer's buffer.
const ANSWER_SIZE: u32 = 0x400;
/// How many there are.
const ANSWER_BUFFERS: u32 = 4;
/// The message under way.
const REQUEST: u32 = HOST + 0x1_0000;
/// The stack's end, 256 KiB under it.
const STACK: u32 = HOST + 0x10_0000;

/// The lines of the loader's text that are kept.
const LINES: usize = 64;
/// The most that is taken of one text, and the widest a value is written.
const TEXT: usize = 0x200;

const BX_LR: u32 = 0xE12F_FF1E;
const HERE: u32 = 0xEAFF_FFFE;

/// The services, in the order the start takes them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Service {
    /// `(&p)`: a buffer's address into `p`.
    Buffer,
    /// `(p)`: sends the answer at `p`.
    Send,
    /// `(p)`: sends the answer at `p`, the loader's work going on.
    SendMore,
    /// `(p)`: the buffer is not used.
    Release,
    /// `()`: restarts the phone.
    Restart,
    /// The sixth, taken and never called by the loaders read.
    Sixth,
    /// `(text, values...)`: prints the text with the values put in by `printf`'s rules \[C:fw: the 7710's loader, from
    /// its start at `0x1000F8C0` on; it goes without where the start was given a 0 for it\].
    Print,
}

const SERVICES: [Service; 7] = [
    Service::Buffer,
    Service::Send,
    Service::SendMore,
    Service::Release,
    Service::Restart,
    Service::Sixth,
    Service::Print,
];
/// The traps' count: the services' and the return's.
const TRAPS_IN_ALL: u32 = SERVICES.len() as u32 + 1;

/// The address of trap `n`; the last is the return's.
const fn trap(n: u32) -> u32 {
    TRAPS + 4 * n
}

/// Why a loader's call did not end well.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LoaderFault {
    /// The payload has no block of entries.
    NoLoader,
    /// A memory of the chip does not hold what the host lays.
    NoMemory(u32),
    /// The core has no breakpoint left for a trap.
    NoTrap,
    /// The call did not return in the time given.
    Late {
        /// Where the MPU stood.
        pc: u32,
    },
    /// The node stopped.
    Stopped(String),
    /// The loader called a service the host does not know the use of.
    Unknown(&'static str),
    /// No answer, or another than the one asked for.
    Answer(String),
    /// The loader's answer gives an error.
    Refused(String),
    /// Whoever asked for the write ended it.
    Ended,
}

/// One message.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Message {
    /// Its number.
    pub id: u8,
    /// Its data.
    pub data: Vec<u8>,
}

impl Message {
    /// The message as it goes to the loader, `transaction` its number of the exchange.
    #[must_use]
    pub fn bytes(&self, transaction: u8) -> Vec<u8> {
        let mut b = Vec::with_capacity(HEAD + self.data.len());
        let counted = (HEAD - UNCOUNTED + self.data.len()) as u16;
        b.extend([0, 0, 0x10, RESOURCE]);
        b.extend(counted.to_be_bytes());
        b.extend([0, 0, transaction, self.id]);
        b.extend(&self.data);
        b
    }
}

/// The record that has the loader format the chip: its header, then the image area's size and what it takes of the
/// chip \[C:fw: the second record of the 9500's file `RA2n5221.C01`, 40 MiB over 80 MiB there; the area's cells hold
/// half of what the others do\]. The header: `0x28`, an address, the data's sum taken to 0, the record's kind and what
/// to do with it, the data's length, and its own sum. The data's text, a name, stays empty.
#[must_use]
pub fn area(image: u32, raw: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(32);
    data.extend(DIVISION.to_le_bytes());
    data.extend(image.to_le_bytes());
    data.extend(raw.to_le_bytes());
    data.resize(32, 0);
    let sum = |b: &[u8]| b.iter().fold(0u8, |s, x| s.wrapping_add(*x));
    let mut b = Vec::with_capacity(48);
    b.extend([0x28, 0, 0, 0, 0, sum(&data).wrapping_neg(), 0xF0, 1]);
    b.extend((data.len() as u32).to_be_bytes());
    b.extend([0; 3]);
    b.push(!sum(&b[1..]));
    b.extend(data);
    b
}

/// The division of the chip `file` states itself, where it does: the image area's size and what it takes of the chip,
/// from its record of the kind [`area`] makes \[C:fw: every engine core of the 7710's holds one, and one of the 9500's\].
/// A phone's core and its variant are laid on the division its own version was made for.
#[must_use]
pub fn division(file: &[u8]) -> Option<(u32, u32)> {
    let mut rest = program(file)?;
    while let Some((head, data)) = rest.split_at_checked(RECORD).filter(|(h, _)| h[0] == 0x28) {
        let len = u32::from_be_bytes([head[8], head[9], head[10], head[11]]) as usize;
        let (data, next) = data.split_at_checked(len)?;
        let word = |at: usize| {
            let b = data.get(at..at + 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        if (head[6], head[7], word(0)) == (0xF0, 1, Some(DIVISION)) {
            return word(4).zip(word(8)).filter(|(image, raw)| *image > 0 && image <= raw);
        }
        rest = next;
    }
    None
}

/// What an erased chip is laid with ([`lay_chip`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ChipFiles<'a> {
    /// The flash loader's file, as a package holds it.
    pub loader: &'a [u8],
    /// The image area's size, and what it takes of the chip ([`area`]).
    pub area: (u32, u32),
    /// The package's files as they are, in the order they are written.
    pub files: &'a [&'a [u8]],
}

/// The program in a flash loader's file: what follows its header, whose length is the big-endian word at byte 1
/// \[C:fw: the files of the DiskOnChip's loaders\]. `None` for a file that ends before.
#[must_use]
pub fn program(file: &[u8]) -> Option<&[u8]> {
    let n = file.get(1..5)?;
    let header = u32::from_be_bytes([n[0], n[1], n[2], n[3]]) as usize;
    file.get(5usize.checked_add(header)?..)
}

/// Lays the erased chip of `node` whole: the loader formats it, then writes the files one after another. It is laid
/// and started again after the format, as it keeps the refused begin ([`FlashHost::format`]). No call may take longer
/// than `within`. `each` hears a file's number and the bytes of it gone, after each block; its `false` ends the lay.
///
/// # Errors
///
/// [`LoaderFault`]: a file that is no loader, a call that did not end, an error the loader answers with, or an end
/// `each` asked for.
pub fn lay_chip(
    node: &mut Omap1Node,
    what: &ChipFiles<'_>,
    within: Time,
    each: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<(), LoaderFault> {
    let loader = program(what.loader).ok_or(LoaderFault::NoLoader)?;
    let (image, raw) = what.area;
    let mut h = FlashHost::new(node, loader, LOADER, within)?;
    h.start(node)?;
    h.format(node, image, raw)?;
    let mut h = FlashHost::new(node, loader, LOADER, within)?;
    h.start(node)?;
    for (n, file) in what.files.iter().enumerate() {
        h.write(node, file, BLOCK, &mut |gone| each(n, gone))?;
    }
    Ok(())
}

/// A loader in a node's memory and the host around it.
#[derive(Clone, Debug)]
pub struct FlashHost {
    message: u32,
    start: u32,
    transaction: u8,
    next_buffer: u32,
    sent: Vec<Message>,
    restarted: bool,
    /// What the loader printed: its lines, and the one it has not ended.
    lines: VecDeque<String>,
    line: String,
    /// The longest a call may take, in the node's time.
    pub within: Time,
}

impl FlashHost {
    /// Lays `payload` at `at` and the host's own things, sets the traps, and sets the chip up as the code the loader is
    /// called from must have \[S\]: its working clocks, no watchdog.
    ///
    /// # Errors
    ///
    /// [`LoaderFault`]: no block of entries, no memory at an address, a node that does not run, or a loader whose data
    /// are not set in the time given.
    pub fn new(node: &mut Omap1Node, payload: &[u8], at: u32, within: Time) -> Result<FlashHost, LoaderFault> {
        let word = |n: usize| {
            let at = ENTRIES + 4 * n;
            let b = payload.get(at..at + 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let (Some(MAGIC), Some(message), Some(start), Some(data)) = (word(0), word(1), word(2), word(4)) else {
            return Err(LoaderFault::NoLoader);
        };
        lay(node, at, payload)?;
        for at in (0..TRAPS_IN_ALL).map(trap) {
            let word = if at == RETURN { HERE } else { BX_LR };
            lay(node, at, &word.to_le_bytes())?;
            if !node.core_mut().debug().add_breakpoint(u64::from(at), true) {
                return Err(LoaderFault::NoTrap);
            }
        }
        lay(
            node,
            PREPARE,
            &boot::program(&[BX_LR], NO_WATCHDOG.iter().chain(&CLOCKS)),
        )?;
        let mut h = FlashHost {
            message,
            start,
            transaction: 0,
            next_buffer: 0,
            sent: Vec::new(),
            restarted: false,
            lines: VecDeque::new(),
            line: String::new(),
            within,
        };
        h.call(node, PREPARE, [0; 4], &[])?;
        // it clears the loader's data and sets those that start with a value; without it a pointer among them is 0
        h.call(node, data, [0; 4], &[])?;
        Ok(h)
    }

    /// Whether the loader asked for the phone's restart.
    #[must_use]
    pub const fn restarted(&self) -> bool {
        self.restarted
    }

    /// The newest lines the loader printed, the oldest of them first; it may not have ended the last.
    pub fn said(&self) -> impl DoubleEndedIterator<Item = &str> {
        let open = (!self.line.is_empty()).then_some(&self.line);
        self.lines.iter().chain(open).map(String::as_str)
    }

    /// Starts the loader; its greeting, which gives its version.
    ///
    /// # Errors
    ///
    /// [`LoaderFault`]: the call did not end, or gave no greeting.
    pub fn start(&mut self, node: &mut Omap1Node) -> Result<Message, LoaderFault> {
        self.call(
            node,
            self.start,
            [trap(0), trap(1), trap(2), trap(3)],
            &[trap(4), trap(5), trap(6)],
        )?;
        self.answer(message::VERSION)
    }

    /// Sends one message and takes its answer.
    ///
    /// # Errors
    ///
    /// [`LoaderFault`]: the call did not end, or the answer is another message's.
    pub fn ask(&mut self, node: &mut Omap1Node, m: &Message) -> Result<Message, LoaderFault> {
        self.transaction = self.transaction.wrapping_add(1);
        lay(node, REQUEST, &m.bytes(self.transaction))?;
        self.call(node, self.message, [REQUEST, 0, 0, 0], &[])?;
        self.answer(if m.id == message::VERSION {
            message::VERSION
        } else {
            m.id ^ 0x20
        })
    }

    /// Has the loader format an erased chip: an image area of `image` bytes over `raw` bytes of the chip, by the record
    /// a package's own file holds for it ([`area`]).
    ///
    /// On such a chip the loader refuses the begin and keeps that as an error, yet it takes a file's last block
    /// without a look at the error \[C:fw: the loader of the DiskOnChip, `0x10004B20` to `0x10004B78`\]. So the record
    /// goes as a file of one block, and the loader is to be laid and started again afterwards.
    ///
    /// # Errors
    ///
    /// [`LoaderFault`]: a call that did not end, or an error in the block's answer or in the state after it.
    pub fn format(&mut self, node: &mut Omap1Node, image: u32, raw: u32) -> Result<(), LoaderFault> {
        let file = area(image, raw);
        self.begin(node, file.len(), 0x400)?;
        self.block(node, 1, &file)?;
        self.finished(node)
    }

    /// Writes `file`, the package's file as it is, in blocks of `block` bytes (a multiple of 64). `each` hears the
    /// bytes gone after each block; its `false` ends the write there.
    ///
    /// # Errors
    ///
    /// [`LoaderFault`]: a call that did not end, an error in an answer, a state other than done at the end, or an end
    /// `each` asked for.
    pub fn write(
        &mut self,
        node: &mut Omap1Node,
        file: &[u8],
        block: usize,
        each: &mut dyn FnMut(usize) -> bool,
    ) -> Result<(), LoaderFault> {
        let a = self.begin(node, file.len(), block)?;
        if a.data.first() != Some(&0) {
            return Err(self.refused(format!("the begin: {:02X?}", a.data)));
        }
        let mut gone = 0;
        for (n, piece) in file.chunks(block).enumerate() {
            self.block(node, (n + 1) as u16, piece)?;
            gone += piece.len();
            if !each(gone) {
                return Err(LoaderFault::Ended);
            }
        }
        self.finished(node)
    }

    /// The begin of a file of `len` bytes in blocks of `block`; its answer.
    fn begin(&mut self, node: &mut Omap1Node, len: usize, block: usize) -> Result<Message, LoaderFault> {
        let mut data = Vec::with_capacity(8);
        data.extend(((block / 64) as u16).to_be_bytes());
        data.extend((len as u32).to_be_bytes());
        data.extend([0, 0]);
        self.ask(
            node,
            &Message {
                id: message::BEGIN,
                data,
            },
        )
    }

    /// Block `number` of a file, from 1.
    fn block(&mut self, node: &mut Omap1Node, number: u16, piece: &[u8]) -> Result<(), LoaderFault> {
        let mut data = Vec::with_capacity(10 + piece.len());
        data.extend(number.to_be_bytes());
        data.extend((piece.len() as u32).to_be_bytes());
        data.extend([0; 4]);
        data.extend(piece);
        let a = self.ask(
            node,
            &Message {
                id: message::BLOCK,
                data,
            },
        )?;
        // the number, a u32 of 0, the status
        if a.data.get(..2) != Some(&number.to_be_bytes()) || a.data.get(6) != Some(&0) {
            return Err(self.refused(format!("block {number}: {:02X?}", a.data)));
        }
        Ok(())
    }

    /// Whether the loader has taken the whole file: a block's answer goes out before the block is written, so an error
    /// in the last but one shows only here.
    fn finished(&mut self, node: &mut Omap1Node) -> Result<(), LoaderFault> {
        let s = self.ask(
            node,
            &Message {
                id: message::STATE,
                data: Vec::new(),
            },
        )?;
        match s.data.first() {
            Some(&state::DONE) => Ok(()),
            _ => Err(self.refused(format!("the state at the end: {:02X?}", s.data))),
        }
    }

    /// The loader's error in `what`, with its own last three lines where it prints.
    fn refused(&self, what: String) -> LoaderFault {
        let mut last: Vec<&str> = self.said().rev().take(3).collect();
        last.reverse();
        LoaderFault::Refused(if last.is_empty() {
            what
        } else {
            format!("{what}; it printed: {}", last.join(" | "))
        })
    }

    /// Takes a text the loader prints: line by line, empty ones left out.
    fn print(&mut self, text: &str) {
        for (n, part) in text.split('\n').enumerate() {
            if n != 0 && !self.line.is_empty() {
                if self.lines.len() == LINES {
                    self.lines.pop_front();
                }
                self.lines.push_back(core::mem::take(&mut self.line));
            }
            if self.line.len() < TEXT {
                self.line.push_str(part);
            }
        }
    }

    /// The one message sent since the last call.
    fn answer(&mut self, id: u8) -> Result<Message, LoaderFault> {
        let mut sent = core::mem::take(&mut self.sent);
        match sent.pop() {
            Some(m) if m.id == id && sent.is_empty() => Ok(m),
            m => Err(LoaderFault::Answer(format!(
                "asked for 0x{id:02X}, sent: {sent:02X?} {m:02X?}"
            ))),
        }
    }

    /// Calls `entry` as the flashing mode does, and serves it until it returns.
    fn call(&mut self, node: &mut Omap1Node, entry: u32, r: [u32; 4], stack: &[u32]) -> Result<(), LoaderFault> {
        let sp = STACK - 4 * stack.len() as u32;
        for (n, v) in stack.iter().enumerate() {
            lay(node, sp + 4 * n as u32, &v.to_le_bytes())?;
        }
        let d = node.core_mut().debug();
        for (n, v) in r.into_iter().enumerate() {
            d.set_reg(n, u64::from(v));
        }
        d.set_reg(13, u64::from(sp));
        d.set_reg(14, u64::from(RETURN));
        d.set_reg(15, u64::from(entry));
        let end = Time(node.now().0.saturating_add(self.within.0));
        loop {
            match node.run_to(end) {
                RunExit::Breakpoint { pc } if pc == u64::from(RETURN) => return Ok(()),
                RunExit::Breakpoint { pc } => {
                    let n = pc.wrapping_sub(u64::from(TRAPS)) / 4;
                    match SERVICES.get(n as usize) {
                        Some(&s) => self.serve(node, s)?,
                        None => return Err(LoaderFault::Unknown("a breakpoint of another's")),
                    }
                }
                RunExit::Limit => {
                    return Err(LoaderFault::Late {
                        pc: node.core().regs().r[15],
                    });
                }
                stop => {
                    let why = node.take_halt().unwrap_or_default();
                    return Err(LoaderFault::Stopped(format!("{stop:?} {why}")));
                }
            }
        }
    }

    /// One service; the trap's `bx lr` runs after it.
    fn serve(&mut self, node: &mut Omap1Node, s: Service) -> Result<(), LoaderFault> {
        let r0 = node.core().regs().r[0];
        match s {
            Service::Buffer => {
                let at = ANSWERS + ANSWER_SIZE * self.next_buffer;
                self.next_buffer = (self.next_buffer + 1) % ANSWER_BUFFERS;
                lay(node, r0, &at.to_le_bytes())
            }
            Service::Send | Service::SendMore => {
                let m = sent(node, r0)?;
                self.sent.push(m);
                Ok(())
            }
            Service::Release => Ok(()),
            Service::Restart => {
                self.restarted = true;
                Ok(())
            }
            Service::Sixth => Err(LoaderFault::Unknown("the sixth service")),
            Service::Print => {
                self.print(&printed(node));
                Ok(())
            }
        }
    }
}

/// The message the loader left at `at`.
fn sent(node: &Omap1Node, at: u32) -> Result<Message, LoaderFault> {
    let head = node.fab().peek(at, HEAD as u32).ok_or(LoaderFault::NoMemory(at))?;
    let len = UNCOUNTED + usize::from(u16::from_be_bytes([head[4], head[5]]));
    let (resource, id) = (head[3], head[9]);
    if resource != RESOURCE || !(HEAD..=ANSWER_SIZE as usize).contains(&len) {
        return Err(LoaderFault::Answer(format!("no message of the loader's: {head:02X?}")));
    }
    let all = node.fab().peek(at, len as u32).ok_or(LoaderFault::NoMemory(at))?;
    Ok(Message {
        id,
        data: all[HEAD..].to_vec(),
    })
}

/// The text of a call that prints: the one at `r0`, its values from `r1` to `r3` and then from the stack put in. The
/// texts of the 7710's loader ask for `%d`, `%u`, `%X` and `%s`, with a width, zeros before it and an `l` \[C:fw\].
fn printed(node: &Omap1Node) -> String {
    let r = node.core().regs().r;
    let word = |at| node.fab().peek(at, 4).and_then(|b| le_u32(b, 0));
    let on_stack = (r[13]..).step_by(4).map(|at| word(at).unwrap_or(0));
    let mut values = r[1..4].iter().copied().chain(on_stack);
    let mut value = || values.next().unwrap_or(0);
    let text = text_at(node, r[0]);
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let (mut fill, mut width) = (' ', 0);
        let kind = loop {
            match chars.next() {
                Some('0') if width == 0 => fill = '0',
                Some('l') => {}
                Some(c) if c.is_ascii_digit() => width = (10 * width + usize::from(c as u8 - b'0')).min(TEXT),
                c => break c,
            }
        };
        let put = match kind {
            Some('d') => value().cast_signed().to_string(),
            Some('u') => value().to_string(),
            Some('X') => format!("{:X}", value()),
            Some('s') => text_at(node, value()),
            Some(other) => other.to_string(),
            None => break,
        };
        out.extend(core::iter::repeat_n(fill, width.saturating_sub(put.len())));
        out.push_str(&put);
    }
    out
}

/// The text at `at`, up to the 0 that ends it.
fn text_at(node: &Omap1Node, at: u32) -> String {
    (0..TEXT as u32)
        .map_while(|n| node.fab().peek(at.wrapping_add(n), 1)?.first().copied())
        .take_while(|c| *c != 0)
        .map(char::from)
        .collect()
}

/// Lays bytes at a physical address.
fn lay(node: &mut Omap1Node, at: u32, bytes: &[u8]) -> Result<(), LoaderFault> {
    if node.fab_mut().lay(at, bytes) {
        Ok(())
    } else {
        Err(LoaderFault::NoMemory(at))
    }
}
