// SPDX-License-Identifier: MPL-2.0

//! The MFI's transmit side: the samples the DSP's own modulator writes into the MFI, and the window the CTSI opens for
//! them. LLE mode only; its section is [`SECTION`].
//!
//! At each access attempt the DSP loads a ramp table (64 words through `MFITXCR`), writes the UEM's DBUS register 18,
//! arms the TX window (`CTSITTR`, `CTSITSTR`, `CTSIRTCSR` ← 4) and starts the TX FSM ([`super::fsm`]). Every frame
//! while the access is pending, it empties the TX FIFO and fills it with the burst's first 64 samples \[C:
//! `rf-traffic`, RM-37 03.10 and RH-20 04.08; addresses 03.10's, family A the same routines at its own\].
//!
//! The DSP is its own GMSK modulator \[C: the code\]: the burst's differentially encoded bits index a waveform table
//! (`0x85098D`–`0x8509A8`), and every symbol's four samples go to `MFITXSR` (port `0x8488`), one word each
//! (`0x8509FD`). The first 64 words are written ahead (`0x8508E8`: 20 words of the ramp's lead, then eleven symbols);
//! vector 3 (`0x01ADD2`) writes the rest, 32 words at a time, and pads the burst's end with the ramp's last value. A
//! word's two bytes are the sample's I and Q, signed \[D: `|I + jQ|` stays at 89 LSB; I is the low byte, the order in
//! which the network's receiver decodes the burst ([`word_iq`])\].
//!
//! | Rule | Evidence |
//! |---|---|
//! | a DSP write of `MFITXSR` pushes a word into a 64-word FIFO \[S\] | the ahead-write is 64 words \[C\] |
//! | the request is the MFI's own line to vector 3: up while a window runs, the FIFO holds [`REQUEST_AT`] words or fewer and no refill is in progress ([`MfiTx::refilled`]); the core latches its rising edge | v3 reads no `IIDR` and masks nothing \[D\]; it writes 32 words a request \[C\], a FIFO refilled at half \[S\]; the refill rule below |
//! | a window runs while the CTSI's TX line is high (`CTSITTR` on, `CTSITSTR` off) and `CTSIRTC` bit 2 is set | every arming writes `CTSITTR`, `CTSITSTR`, then `CTSIRTCSR` ← 4 (`0x42CF5B`–`0x42CF6F`); every frame's disarm moves both compares past the frame (`0x42F53B`) and writes `CTSIRTCCR` ← `0x3E` (`0x42F0C7`) \[C\]; bit 2 is the TX side's as bit 0 is the RX side's \[D\] |
//! | a sample every quarter bit (12 system clocks), the first [`MfiTx::lead`] after the window opens | four samples a symbol \[D\]; the lead is the board's radio chain's \[S, fitted\] |
//! | a sample from an empty FIFO is 0 (counted) | \[S\] |
//! | a DSP write of `MFIRCSR` with bit 10 empties the FIFO; the bit is a command, not kept | written before every ahead-write (`0x85091E`), never cleared \[S\]; not kept \[D\]: every receive window's start sets bit 8 by a read-modify-write of `MFIRCSR` (RH-20 04.08 `0x429ADB`, `0x01EFDD`; RM-37 03.10 `0x42CD47`), which with bit 10 kept would empty the uplink burst's ahead-written samples on a PDCH \[C: RH-20 04.08\] |
//!
//! The window's samples go to the caller as they are taken ([`MfiTx::take_to`]); the node hands them to the network's
//! receiver when the window closes ([`MfiTx::take_end`]).
//!
//! The refill rule. Vector 3 writes a refill of 32 words in eight groups of four, reads no FIFO status and never writes
//! `IFR0`, in both DSP generations (A 04.08 `0x01E2BE`, 06.34 `0x01E37C`; RM-37 03.10 `0x01ADD2`; RH-37 06.22
//! `0x01DE58`; the packet path, A 04.08 `0x01E212`) \[C:fw\]. A refill in progress therefore raises no request \[D\].
//! Under a plain level rule, a v3 entering late, at 29 to 31 words, would cross 32 with its first group, fall back to
//! 32 at the next sample and be requested again, overflowing the FIFO; the 3220's registration then loses bursts
//! \[C:run\]. So the request asks for a half \[S\]: it is up only while the FIFO's write pointer stands at a half's
//! boundary ([`MfiTx::refilled`]). A refill takes it down at its first word and re-arms it at its 32nd, and the FIFO's
//! own pointer is all the state the rule needs.

use ngfxe_emu_state::Visit;

use super::{WordRing, sample_at, sample_period};

/// The section's leaf (LLE mode only): the MFI's and its `tx` sub-section.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi", "tx", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;

/// `MFITXSR`'s offset: the TX FIFO's write port.
pub const TXSR: u32 = 0x010;
/// `MFIRCSR`'s offset.
pub const RCSR: u32 = 0x00A;
/// `MFIRCSR` bit 10: empties the TX FIFO \[S\], a command the register does not keep \[D\].
pub const RCSR_TX_FLUSH: u16 = 1 << 10;
/// The TX FIFO's words \[S\].
pub const FIFO_WORDS: usize = 64;
/// The request is up while the FIFO holds this many words or fewer, a window running and the last refill whole \[S\].
pub const REQUEST_AT: u16 = 32;
/// The FIFO's half: what vector 3 writes a request \[C:fw\]. The DSP's writes stand at a half's boundary when the
/// FIFO's write pointer is a multiple of it \[S\].
pub const HALF_WORDS: u16 = 32;
/// A sample's period in system clocks: a quarter bit, four samples a symbol \[D\].
pub const SAMPLE_SYS_CLOCKS: u64 = 12;
/// Sample periods from the window's opening to its first sample on the first radio chain \[S, fitted\]. At 118 (29.5
/// bit periods) the network finds the six builds' access and SDCCH bursts at their nominal instant (timing advance 0);
/// at 116 they are two samples early \[C: RM-37 03.10 and the other builds\]. It stands for the transmit latency
/// together with the receive latency that the receive side's `crate::mfi::FIRST_SAMPLE` leaves out \[D: the DSP times
/// its transmission from its receive timing\]; only a real phone would part them.
///
/// It is the first chain's: boards fitting HLGA618A or HELGO73A, whose builds open the window at quarter bit 1,681 and
/// write 20 lead words \[C:fw: 04.08, 06.34, 03.10, the 7250i's 5.41\]. Another chain has its own lead,
/// `ngfxe_desc::RfPart::tx_lead`, which [`MfiTx::new`] takes.
pub const FIRST_SAMPLE: u64 = 118;

/// A word of the FIFO as the sample it carries, `(I, Q)`: I in the low byte, Q in the high one, both signed.
#[must_use]
pub const fn word_iq(w: u16) -> (i8, i8) {
    (w as u8 as i8, (w >> 8) as u8 as i8)
}

/// The MFI's transmit side. Its section is [`SECTION`], LLE mode only.
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct MfiTx {
    /// Machine ticks a sample: the build's clocks' ratio ([`SAMPLE_SYS_CLOCKS`] system clocks).
    #[fact("the MFI's transmit sample period in machine ticks")]
    pub period: u64,
    /// Sample periods from a window's opening to its first sample: the board's radio chain's ([`FIRST_SAMPLE`] on the
    /// first).
    #[fact("the MFI's transmit samples from the window's opening to the first: the board's radio chain's")]
    pub lead: u64,
    /// The FIFO.
    #[state]
    pub ring: WordRing<FIFO_WORDS>,
    /// A window runs.
    #[state]
    pub open: bool,
    /// The running window's opening (machine tick).
    #[state]
    pub start: u64,
    /// Samples the running (or the last) window has taken.
    #[state]
    pub taken: u64,
    /// A window has closed and the caller has not yet taken its end ([`MfiTx::take_end`]).
    #[state]
    pub ended: bool,
    /// Windows opened.
    #[state]
    pub windows: u64,
    /// Words written by the DSP.
    #[state]
    pub n_written: u64,
    /// Words refused: the FIFO full.
    #[state]
    pub n_overflow: u64,
    /// Samples sent from an empty FIFO (0).
    #[state]
    pub n_underrun: u64,
    /// Samples sent.
    #[state]
    pub n_sent: u64,
    /// The FIFO emptied by `MFIRCSR` bit 10.
    #[state]
    pub n_flushes: u64,
    /// Windows whose end the caller took.
    #[state]
    pub n_bursts: u64,
}

impl MfiTx {
    /// No window, an empty FIFO, for machine ticks at `machine_hz` and the system clock at `sys_hz` (the CTSI's), a
    /// window's first sample `lead` sample periods after it opens: the board's radio chain's ([`FIRST_SAMPLE`] on the
    /// first).
    #[must_use]
    pub fn new(machine_hz: u64, sys_hz: u64, lead: u64) -> MfiTx {
        MfiTx {
            period: sample_period(machine_hz, sys_hz, SAMPLE_SYS_CLOCKS),
            lead,
            ring: WordRing::new(),
            open: false,
            start: 0,
            taken: 0,
            ended: false,
            windows: 0,
            n_written: 0,
            n_overflow: 0,
            n_underrun: 0,
            n_sent: 0,
            n_flushes: 0,
            n_bursts: 0,
        }
    }

    /// The machine tick of the running window's sample `n` (from 0).
    #[must_use]
    pub const fn sample_at(&self, n: u64) -> u64 {
        sample_at(self.start, self.lead, self.period, n)
    }

    /// The request to vector 3: a window runs, the FIFO holds [`REQUEST_AT`] words or fewer and the DSP's last refill
    /// is whole ([`MfiTx::refilled`]).
    #[must_use]
    pub const fn request(&self) -> bool {
        self.open && self.ring.count() <= REQUEST_AT && self.refilled()
    }

    /// Whether the DSP's writes stand at a half's boundary, no refill in progress: the FIFO's write pointer (the oldest
    /// word's index plus the words held) is a multiple of [`HALF_WORDS`].
    #[must_use]
    pub const fn refilled(&self) -> bool {
        (self.ring.head() + self.ring.count()).is_multiple_of(HALF_WORDS)
    }

    /// A DSP write of `MFITXSR`: the word into the FIFO (refused, counted, when it is full).
    pub fn write(&mut self, w: u16) {
        self.n_written = self.n_written.wrapping_add(1);
        if !self.ring.push(w) {
            self.n_overflow = self.n_overflow.wrapping_add(1);
        }
    }

    /// `MFIRCSR` bit 10: the FIFO emptied.
    pub fn flush(&mut self) {
        self.ring.clear();
        self.n_flushes = self.n_flushes.wrapping_add(1);
    }

    /// The running window's samples with instants up to machine tick `now`, taken from the FIFO in order and handed
    /// to `out` (0 from an empty FIFO).
    pub fn take_to(&mut self, now: u64, out: &mut impl FnMut(u16)) {
        if !self.open {
            return;
        }
        while self.sample_at(self.taken) <= now {
            let w = self.ring.pop().unwrap_or_else(|| {
                self.n_underrun = self.n_underrun.wrapping_add(1);
                0
            });
            out(w);
            self.taken += 1;
            self.n_sent = self.n_sent.wrapping_add(1);
        }
    }

    /// The window as the CTSI stands at machine tick `now` (the device phase, after the CTSI's tick; the samples
    /// before `now` taken first, [`MfiTx::take_to`]). `on` is the TX line high with `CTSIRTC` bit 2 set. Its rise opens
    /// a window at `now`, the line's own tick (the engine is due at its compares); its fall ends it
    /// ([`MfiTx::take_end`]). Returns whether a window opened.
    pub fn follow(&mut self, now: u64, on: bool) -> bool {
        if on && !self.open {
            self.open = true;
            self.start = now;
            self.taken = 0;
            self.ended = false;
            self.windows = self.windows.wrapping_add(1);
            return true;
        }
        if !on && self.open {
            self.open = false;
            self.ended = self.taken != 0;
        }
        false
    }

    /// The instant the request rises while a window runs: the sample that leaves [`REQUEST_AT`] words in the FIFO.
    /// `u64::MAX` with no window, the request up or a refill in progress: only the DSP's writes change those, and the
    /// window's end is the CTSI's due.
    #[must_use]
    pub fn due(&self) -> u64 {
        if !self.open || self.ring.count() <= REQUEST_AT || !self.refilled() {
            return u64::MAX;
        }
        self.sample_at(self.taken + u64::from(self.ring.count() - REQUEST_AT) - 1)
    }

    /// A closed window's end, once: the machine tick of its first sample and how many it took; `None` while a window
    /// runs, or once taken.
    pub fn take_end(&mut self) -> Option<(u64, u64)> {
        if !self.ended {
            return None;
        }
        self.ended = false;
        self.n_bursts = self.n_bursts.wrapping_add(1);
        Some((self.sample_at(0), self.taken))
    }

    /// The UPP's reset: no window, an empty FIFO; the counts stay.
    pub fn reset(&mut self) {
        self.open = false;
        self.ended = false;
        self.ring.wipe();
    }

    /// The report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mfi.tx    {} window(s) ({}), {} burst(s) to the network; {} word(s) written, {} sent, FIFO {} word(s); \
             overflow {}, underrun {}, {} flush(es); a sample every {} machine tick(s)",
            self.windows,
            if self.open { "one running" } else { "none running" },
            self.n_bursts,
            self.n_written,
            self.n_sent,
            self.ring.count(),
            self.n_overflow,
            self.n_underrun,
            self.n_flushes,
            self.period
        )
    }
}
