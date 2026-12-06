// SPDX-License-Identifier: MPL-2.0

//! The record layer: a record written into a ring and published ([`produce`]), one taken from it ([`consume`]), and
//! [`Window`] — the two rings over one buffer with the window's six counters.
//!
//! **A record** is a raw ISI/PhoNet message ([`isi`]): 6 header bytes, then the counted length; it occupies
//! [`isi::words`]`(len) = ((len & 0x7FFF) + 7) >> 1` elements — the firmware's own function at `0x01356FCC` \[C\].
//!
//! **A length field with bit 15 set.** [`consume`] unpacks `6 + len` bytes where `len` keeps bit 15 while the word
//! count masks it: the bytes past the record's elements read as zero (the reference implementation leaves them
//! undefined; no firmware record is known to set the bit).
//!
//! **A consumer takes a record of at most its ring's slots**: a longer word count is not a record. The reference
//! implementation bounds it by the first layout's [`SLOTS`](crate::SLOTS); the later layout's d2m ring holds 500, and
//! no producer makes a record past [`MAX_MSG_WORDS`].

use core::fmt;

use crate::geometry::MAX_MSG_WORDS;
use crate::isi;
use crate::ring::{Ring, wr16};

/// What a record operation did.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum MdiResult {
    /// Done.
    Sent = 0,
    /// Not enough space; the caller retries.
    Full = 1,
    /// Longer than [`MAX_MSG_WORDS`], or not a record at all; the firmware resets.
    Oversize = 2,
    /// Nothing to take.
    Empty = 3,
}

/// The outcome of [`produce`], with what a window counts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Produced {
    /// Written and published: the head moved by `words`.
    Sent {
        /// Elements the record occupies.
        words: u16,
    },
    /// Not enough space (counted in `m2d_full_rejects`, for either ring).
    Full,
    /// Refused; `counted` when it counts in `oversize_rejects` (a word count past [`MAX_MSG_WORDS`]), not when the
    /// buffer is shorter than a header or than its header claims.
    Oversize {
        /// Whether it is counted.
        counted: bool,
    },
}

impl Produced {
    /// The result code.
    #[must_use]
    pub const fn result(self) -> MdiResult {
        match self {
            Produced::Sent { .. } => MdiResult::Sent,
            Produced::Full => MdiResult::Full,
            Produced::Oversize { .. } => MdiResult::Oversize,
        }
    }
}

/// Writes record `msg` into `ring` and publishes it — payload first, then the head, so a half-written record is never
/// visible. The word count comes from the record's own length field, not from `msg.len()`: a buffer that disagrees with
/// its header is refused, as the firmware's path would catch it. An odd byte count leaves the last element's low half
/// zero, not stale.
pub fn produce(buf: &mut [u8], mask: u32, ring: &Ring, msg: &[u8]) -> Produced {
    if msg.len() < isi::HDR_BYTES {
        return Produced::Oversize { counted: false };
    }
    let words = isi::words(isi::len(msg));
    if words == 0 || words > MAX_MSG_WORDS {
        return Produced::Oversize { counted: true };
    }
    if usize::from(words) * 2 > msg.len() + 1 {
        return Produced::Oversize { counted: false };
    }
    if ring.space(buf, mask) < words {
        return Produced::Full;
    }
    let head = ring.head(buf, mask);
    for i in 0..usize::from(words) {
        let hi = msg.get(2 * i).copied().unwrap_or(0);
        let lo = msg.get(2 * i + 1).copied().unwrap_or(0);
        wr16(
            buf,
            mask,
            ring.elem_addr(ring.wrapped(head, i)),
            u16::from_be_bytes([hi, lo]),
        );
    }
    ring.advance_head(buf, mask, words);
    Produced::Sent { words }
}

/// The outcome of [`consume`].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Consumed {
    /// A record was taken: the tail moved by `words`; `bytes` of it were copied (at most the destination's size).
    Taken {
        /// Elements the record occupied.
        words: u16,
        /// Bytes copied into the destination.
        bytes: usize,
    },
    /// Nothing whole to take (an empty ring, a partial record, or a length the ring cannot hold).
    Empty,
}

/// Takes one record from `ring` into `dst`: the length element first (it sets how many elements the record occupies),
/// then the rest; the tail advances by the record's words. `6 + len` bytes are unpacked, capped at `dst.len()`; bytes
/// past the record's elements (bit 15 set in the length) read as zero.
pub fn consume(buf: &mut [u8], mask: u32, ring: &Ring, dst: &mut [u8]) -> Consumed {
    if ring.empty(buf, mask) {
        return Consumed::Empty;
    }
    let tail = ring.tail(buf, mask);
    let avail = ring.avail(buf, mask);
    if avail < 3 {
        return Consumed::Empty; // a partial record: the producer is mid-write
    }
    let len = ring.elem(buf, mask, tail, 2);
    let words = isi::words(len);
    if words == 0 || words > ring.slots || avail < words {
        return Consumed::Empty;
    }
    let n = (isi::HDR_BYTES + usize::from(len)).min(dst.len());
    ring.unpack(buf, mask, tail, words, &mut dst[..n]);
    ring.advance_tail(buf, mask, words);
    Consumed::Taken { words, bytes: n }
}

/// A window's counters (the machine's are its `mdi` section's).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Counters {
    /// Records the MCU sent into m2d ([`Window::m2d_send`]; the machine's firmware writes the rings itself, so only a
    /// test moves it).
    pub m2d_sent: u32,
    /// Records the DSP drained from m2d.
    pub m2d_drained: u32,
    /// Records the DSP posted to d2m.
    pub d2m_posted: u32,
    /// Records the MCU took from d2m (a test's reader).
    pub d2m_taken: u32,
    /// Productions refused for space, on either ring: both count here, as in the reference implementation.
    pub m2d_full_rejects: u32,
    /// Productions refused for a word count past [`MAX_MSG_WORDS`].
    pub oversize_rejects: u32,
}

impl Counters {
    /// All zero.
    pub const ZERO: Counters = Counters {
        m2d_sent: 0,
        m2d_drained: 0,
        d2m_posted: 0,
        d2m_taken: 0,
        m2d_full_rejects: 0,
        oversize_rejects: 0,
    };
}

/// **The MDI window** without its store and its interrupts: the two rings over one buffer folded by a mask, whether the
/// window's interrupts are raised, and its counters. The buffer is the API RAM, handed to every operation. The
/// window's owner raises its two interrupts where [`Window::edge`] says: the machine's MDI block on its nets
/// (`ngfxe_ip_upp::mdi`), the DSP boundary's port on `0x405`/`0x406` (`ngfxe_dsp::mdi`).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Window {
    /// Folds a guest address into the buffer (`0x7FF` over the machine's 2 KiB store).
    pub mask: u32,
    /// MCU → DSP.
    pub m2d: Ring,
    /// DSP → MCU.
    pub d2m: Ring,
    /// Whether the DSP-side operations raise the window's interrupts.
    pub raise_irqs: bool,
    /// The counters.
    pub counters: Counters,
}

/// Which ring a record operation works on.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Way {
    M2d,
    D2m,
}

impl Window {
    /// The first layout's window over a buffer folded by `mask`, interrupts off.
    #[must_use]
    pub const fn new(mask: u32) -> Window {
        Window {
            mask,
            m2d: Ring::M2D,
            d2m: Ring::D2M,
            raise_irqs: false,
            counters: Counters::ZERO,
        }
    }

    /// The window `layout` lays out, over a buffer folded by `mask`, interrupts off.
    #[must_use]
    pub const fn of(layout: &crate::Layout, mask: u32) -> Window {
        Window {
            mask,
            m2d: layout.m2d(),
            d2m: layout.d2m(),
            raise_irqs: false,
            counters: Counters::ZERO,
        }
    }

    /// Whether an operation that answered `r` raises its ring's interrupt: a record taken from m2d or posted to d2m,
    /// with the window's interrupts on.
    #[must_use]
    pub const fn edge(&self, r: MdiResult) -> bool {
        self.raise_irqs && matches!(r, MdiResult::Sent)
    }

    /// Zeroes the four cursors (the runner's power-on).
    pub fn reset_cursors(&self, buf: &mut [u8]) {
        for a in [
            self.m2d.head_addr,
            self.m2d.tail_addr,
            self.d2m.head_addr,
            self.d2m.tail_addr,
        ] {
            wr16(buf, self.mask, a, 0);
        }
    }

    /// The DSP's own two cursors in `buf`: its m2d tail and its d2m head.
    #[must_use]
    pub fn dsp_cursors(&self, buf: &[u8]) -> (u16, u16) {
        (self.m2d.tail(buf, self.mask), self.d2m.head(buf, self.mask))
    }

    const fn ring(&self, w: Way) -> Ring {
        match w {
            Way::M2d => self.m2d,
            Way::D2m => self.d2m,
        }
    }

    fn produce(&mut self, buf: &mut [u8], w: Way, msg: &[u8]) -> MdiResult {
        let p = produce(buf, self.mask, &self.ring(w), msg);
        let c = &mut self.counters;
        match p {
            Produced::Sent { .. } => {
                let n = match w {
                    Way::M2d => &mut c.m2d_sent,
                    Way::D2m => &mut c.d2m_posted,
                };
                *n = n.wrapping_add(1);
            }
            Produced::Full => c.m2d_full_rejects = c.m2d_full_rejects.wrapping_add(1),
            Produced::Oversize { counted: true } => c.oversize_rejects = c.oversize_rejects.wrapping_add(1),
            Produced::Oversize { counted: false } => {}
        }
        p.result()
    }

    fn consume(&mut self, buf: &mut [u8], w: Way, dst: &mut [u8]) -> (MdiResult, usize) {
        match consume(buf, self.mask, &self.ring(w), dst) {
            Consumed::Taken { bytes, .. } => {
                let c = &mut self.counters;
                let n = match w {
                    Way::M2d => &mut c.m2d_drained,
                    Way::D2m => &mut c.d2m_taken,
                };
                *n = n.wrapping_add(1);
                (MdiResult::Sent, bytes)
            }
            Consumed::Empty => (MdiResult::Empty, 0),
        }
    }

    /// The MCU produces into m2d.
    pub fn m2d_send(&mut self, buf: &mut [u8], msg: &[u8]) -> MdiResult {
        self.produce(buf, Way::M2d, msg)
    }

    /// The DSP consumes from m2d: the result and the bytes copied. The m2d interrupt (`HW_M2DInt`, 0x406 on the UPP8M)
    /// per record drained where [`Window::edge`] says (`MDI_SEND_TASK` counts chunks and stops after 5 without an ack,
    /// `0x01356FB8` \[D\]).
    pub fn m2d_take(&mut self, buf: &mut [u8], dst: &mut [u8]) -> (MdiResult, usize) {
        self.consume(buf, Way::M2d, dst)
    }

    /// The DSP produces into d2m. The d2m interrupt (`HW_D2MInt`, 0x405) per record posted where [`Window::edge`]
    /// says (the receive ISR masks the source and drains everything before unmasking, `0x01356F1C`, so an edge only on
    /// empty → non-empty could be lost \[C\]).
    pub fn d2m_post(&mut self, buf: &mut [u8], msg: &[u8]) -> MdiResult {
        self.produce(buf, Way::D2m, msg)
    }

    /// The MCU consumes from d2m: no interrupt, the MCU is the one being told.
    pub fn d2m_take(&mut self, buf: &mut [u8], dst: &mut [u8]) -> (MdiResult, usize) {
        self.consume(buf, Way::D2m, dst)
    }

    /// The window's report: one line for the rings, one for the counters, in the reference implementation's format.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, buf: &[u8], f: &mut impl fmt::Write) -> fmt::Result {
        let (m, d, k) = (&self.m2d, &self.d2m, self.mask);
        writeln!(
            f,
            "MDI  m2d head={} tail={} avail={} space={}  d2m head={} tail={} avail={}",
            m.head(buf, k),
            m.tail(buf, k),
            m.avail(buf, k),
            m.space(buf, k),
            d.head(buf, k),
            d.tail(buf, k),
            d.avail(buf, k)
        )?;
        let c = &self.counters;
        writeln!(
            f,
            "MDI  sent={} drained={} posted={} taken={} full-rejects={} oversize={}",
            c.m2d_sent, c.m2d_drained, c.d2m_posted, c.d2m_taken, c.m2d_full_rejects, c.oversize_rejects
        )
    }
}
