// SPDX-License-Identifier: MPL-2.0

//! The A-DSP's transfer block on TIKU's die: four channels that move 16-bit words between the A-DSP's internal RAM and
//! the rest of its data space, at its I/O ports `0x1800`–`0x184F` \[C:fw: 05.50's A-DSP, its transfer task at
//! `0x80D194` and its two handlers, `0x023663` and `0x023532`\]. No table of the firmware's and no register database
//! names it, and the MCU never reaches it \[C:run\]; the module is named by what it does \[S\].
//!
//! What the A-DSP's code does with it \[C:fw unless tagged\]:
//!
//! - At its start the task writes 3 to `GLOBAL` (port `0x1801`) and unmasks the block's end at the CTSI for the A-DSP
//!   (`CTSIADSPIMCR5` ← bit 15).
//! - For a request (count, address, address) it takes a free channel, sets the channel's bit in `ENABLE_A` and
//!   `ENABLE_B` (`0x1803`, `0x1805`), and writes the channel's `COUNT`, `CONTROL` (0, or `0x40` when the internal address
//!   is the request's first), `INTERNAL`, `EXTERNAL_HI` and `EXTERNAL_LO`, then `CONTROL` |= 1 to start it. A request
//!   whose second address is internal moves into the internal RAM ([`TO_EXTERNAL`] clear), one whose first is moves out
//!   ([`TO_EXTERNAL`] set) \[D: which address the task takes as internal\].
//! - `INTERNAL` is a data word address of the internal RAM, coded: words `0x8000`–`0xFFFF` as `0x0000`–`0x7FFF`,
//!   words `0x4000`–`0x7FFF` as `0x8000`–`0xBFFF` ([`internal_word`]). `EXTERNAL_HI:EXTERNAL_LO` is a data word address
//!   as the A-DSP's core reaches it: its flash window from `0x700000`, the MCU's SDRAM from `0x600000` \[C:run: a
//!   recording's first request moves 866 words from `0x74E780` to `0xB49C`, then the picture in 2,048-word pieces from
//!   `0x690008` on\].
//! - The end handler (vector 6, through the CTSI's bank 5 bit 15) reads `DONE` (`0x1802`) and posts one "done" a set
//!   bit, then acknowledges the CTSI. Reading `DONE` clears it \[D: else a later channel's end would post an earlier one's
//!   again\].
//! - The status handler (vector 24) reads `STATUS` (`0x1804`) and each flagged channel's `CH_STATUS`: bit 4 makes it
//!   set `CONTROL` bit 1, bits 5–7 are errors it reports. Nothing here sets a status \[S\].
//!
//! The block keeps what is written, as a store of 16-bit cells a port each, with `DONE` cleared by its read. A
//! `CONTROL` write with [`START`] set starts the channel: the node takes the start ([`Xfer::take_started`]), moves the
//! words through the A-DSP's own view of its data space and ends the channel ([`Xfer::finished`]); the move takes no
//! time \[S\]. The reset values are 0 \[U\].

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The first port of the block's window \[C:fw\].
pub const FIRST_PORT: u16 = 0x1800;
/// Its ports.
pub const PORTS: u16 = 0x50;
/// Its window in the A-DSP's I/O view, bytes (a port each two bytes).
pub const SIZE: u32 = PORTS as u32 * 2;
/// The channels.
pub const CHANNELS: usize = 4;
/// A channel's ports: the first channel's at `0x1810`, the next `0x10` on.
pub const CHANNEL_PORTS: u16 = 0x10;

/// The global and mask ports.
pub mod port {
    /// `GLOBAL`: written 3 at the transfer task's start.
    pub const GLOBAL: u16 = 0x1801;
    /// `DONE`: a bit a channel that ended; cleared by its read.
    pub const DONE: u16 = 0x1802;
    /// `ENABLE_A`: a bit a channel, set at its start.
    pub const ENABLE_A: u16 = 0x1803;
    /// `STATUS`: a bit a channel with a status (none is set here).
    pub const STATUS: u16 = 0x1804;
    /// `ENABLE_B`: a bit a channel, set at its start.
    pub const ENABLE_B: u16 = 0x1805;
    /// Channel 0's first port.
    pub const CHANNEL0: u16 = 0x1810;
}

/// A channel's ports, from its first.
pub mod reg {
    /// `CONTROL`: [`super::START`], [`super::TO_EXTERNAL`]; bit 1 is the status handler's.
    pub const CONTROL: u16 = 0;
    /// `CH_STATUS`: bit 4, and the errors' bits 5–7.
    pub const CH_STATUS: u16 = 1;
    /// `COUNT`: the words to move.
    pub const COUNT: u16 = 2;
    /// `INTERNAL`: the internal RAM's word, coded ([`super::internal_word`]).
    pub const INTERNAL: u16 = 4;
    /// `EXTERNAL_HI`: the other word address's high half.
    pub const EXTERNAL_HI: u16 = 5;
    /// `EXTERNAL_LO`: its low half.
    pub const EXTERNAL_LO: u16 = 6;
}

/// `CONTROL`'s start bit, written last.
pub const START: u16 = 1 << 0;
/// `CONTROL`'s direction: set, the words go from the internal RAM out; clear, they come in.
pub const TO_EXTERNAL: u16 = 1 << 6;

/// The internal RAM's data word that `INTERNAL`'s value `coded` names, as the transfer task codes it: words
/// `0x8000`–`0xFFFF` as `0x0000`–`0x7FFF`, words `0x4000`–`0x7FFF` as `0x8000`–`0xBFFF` \[C:fw\]. A value from
/// `0xC000`, which the task never writes, is taken as the second range's \[U\].
#[must_use]
pub const fn internal_word(coded: u16) -> u32 {
    if coded < 0x8000 {
        coded as u32 + 0x8000
    } else {
        coded as u32 - 0x4000
    }
}

/// One channel's transfer, as its ports stand.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Transfer {
    /// The words to move.
    pub count: u16,
    /// The internal RAM's first data word.
    pub internal: u32,
    /// The other side's first data word.
    pub external: u32,
    /// The direction: out of the internal RAM when set.
    pub to_external: bool,
}

impl Transfer {
    /// The first word read and the first written.
    #[must_use]
    pub const fn from_to(&self) -> (u32, u32) {
        if self.to_external {
            (self.internal, self.external)
        } else {
            (self.external, self.internal)
        }
    }
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.adsp.xfer` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("xfer", STATE_VERSION);

/// The block. Its fields are its section's, in order.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Xfer {
    /// The ports' cells, by port less [`FIRST_PORT`].
    #[state]
    pub cell: [u16; PORTS as usize],
    /// The channels started.
    #[state]
    pub n_starts: u64,
    /// The channels ended.
    #[state]
    pub n_ends: u64,
    /// The words moved.
    #[state]
    pub n_words: u64,
    /// The channels a `CONTROL` write started that the node has not taken yet (within one access).
    #[skip(transient)]
    started: u8,
}

impl Default for Xfer {
    fn default() -> Self {
        Xfer::new()
    }
}

impl Xfer {
    /// The block at its reset.
    #[must_use]
    pub const fn new() -> Xfer {
        Xfer {
            cell: [0; PORTS as usize],
            n_starts: 0,
            n_ends: 0,
            n_words: 0,
            started: 0,
        }
    }

    /// Port `p`'s cell; 0 outside the window.
    #[must_use]
    pub const fn port(&self, p: u16) -> u16 {
        match p.checked_sub(FIRST_PORT) {
            Some(i) if i < PORTS => self.cell[i as usize],
            _ => 0,
        }
    }

    /// Channel `ch`'s port `reg` (from [`reg`]).
    #[must_use]
    pub const fn channel_port(ch: usize, reg: u16) -> u16 {
        port::CHANNEL0 + (ch as u16 & 3) * CHANNEL_PORTS + reg
    }

    /// Channel `ch`'s transfer as its ports stand.
    #[must_use]
    pub fn transfer(&self, ch: usize) -> Transfer {
        let at = |r| self.port(Xfer::channel_port(ch, r));
        Transfer {
            count: at(reg::COUNT),
            internal: internal_word(at(reg::INTERNAL)),
            external: (u32::from(at(reg::EXTERNAL_HI)) << 16) | u32::from(at(reg::EXTERNAL_LO)),
            to_external: at(reg::CONTROL) & TO_EXTERNAL != 0,
        }
    }

    /// A channel a `CONTROL` write started since the last call, the lowest first; `None` when none waits.
    pub fn take_started(&mut self) -> Option<usize> {
        if self.started == 0 {
            return None;
        }
        let ch = self.started.trailing_zeros() as usize;
        self.started &= !(1 << ch);
        Some(ch)
    }

    /// Channel `ch` has moved `words`: its start bit cleared, its bit set in `DONE`.
    pub fn finished(&mut self, ch: usize, words: u64) {
        let c = Xfer::channel_port(ch, reg::CONTROL) - FIRST_PORT;
        self.cell[c as usize] &= !START;
        self.cell[(port::DONE - FIRST_PORT) as usize] |= 1 << (ch & 3);
        self.n_ends = self.n_ends.wrapping_add(1);
        self.n_words = self.n_words.wrapping_add(words);
    }

    /// The reset: every cell 0, the counts kept.
    pub fn reset_state(&mut self) {
        self.cell = [0; PORTS as usize];
        self.started = 0;
    }

    /// The port an access at byte `off` of the window reaches, if inside it.
    const fn port_at(off: u32) -> Option<u16> {
        if off < SIZE {
            Some(FIRST_PORT + (off / 2) as u16)
        } else {
            None
        }
    }
}

impl Device for Xfer {
    const FIDELITY: Fidelity = Fidelity {
        device: "xfer",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let Some(p) = Xfer::port_at(a.off) else { return 0 };
        let v = self.port(p);
        if p == port::DONE {
            self.cell[(p - FIRST_PORT) as usize] = 0;
        }
        u32::from(v)
    }

    fn write(&mut self, a: &Access, v: u32, _: &mut Effects) {
        let Some(p) = Xfer::port_at(a.off) else { return };
        let v = v as u16;
        self.cell[(p - FIRST_PORT) as usize] = v;
        if let Some(i) = p.checked_sub(port::CHANNEL0)
            && i % CHANNEL_PORTS == reg::CONTROL
            && usize::from(i / CHANNEL_PORTS) < CHANNELS
            && v & START != 0
        {
            self.started |= 1 << (i / CHANNEL_PORTS);
            self.n_starts = self.n_starts.wrapping_add(1);
        }
    }

    /// Side-effect free: a port's cell, `DONE` not cleared; 0 outside the window.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(Xfer::port_at(off).map_or(0, |p| u32::from(self.port(p))))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
