// SPDX-License-Identifier: MPL-2.0

//! The cells and the ring: big-endian 16-bit cells over the backing store, parameterised on `(buf, mask, addr)`, and
//! one ring's arithmetic.
//!
//! **The arithmetic**: a cursor advances by `(cursor + n) % slots` and an element index wraps by `(start + i) % slots`,
//! both without a 16-bit wrap before the modulo, as the reference implementation's wider sums do. Two guards are
//! ngfxe's own: a ring of no slot leaves a cursor or an index as it is ([`Layout::of`](crate::Layout::of) refuses such
//! a ring), and a cell outside the buffer reads 0 and is not written (a `debug_assert!` names it, so a test build
//! catches what a release build tolerates). No ring a run builds reaches either: the fold mask keeps every cell inside
//! the store, and every layout's rings hold at least one slot.

use crate::geometry::{D2M_BASE, D2M_HEAD, D2M_TAIL, ELEM_BYTES, M2D_BASE, M2D_HEAD, M2D_TAIL, SLOTS};

/// The buffer offset of `addr`: the mask folds a guest address into the backing store.
#[inline]
#[must_use]
pub const fn off(mask: u32, addr: u32) -> usize {
    (addr & mask) as usize
}

/// Reads a big-endian 16-bit cell; one outside the buffer reads 0.
#[inline]
#[must_use]
pub fn rd16(buf: &[u8], mask: u32, addr: u32) -> u16 {
    let o = off(mask, addr);
    debug_assert!(
        o + 1 < buf.len(),
        "the MDI cell {addr:#010X} (offset {o:#X}) is outside a buffer of {} bytes",
        buf.len()
    );
    let hi = buf.get(o).copied().unwrap_or(0);
    let lo = buf.get(o + 1).copied().unwrap_or(0);
    u16::from_be_bytes([hi, lo])
}

/// Writes a big-endian 16-bit cell; one outside the buffer is not written.
#[inline]
pub fn wr16(buf: &mut [u8], mask: u32, addr: u32, v: u16) {
    let o = off(mask, addr);
    debug_assert!(
        o + 1 < buf.len(),
        "the MDI cell {addr:#010X} (offset {o:#X}) is outside a buffer of {} bytes",
        buf.len()
    );
    let [hi, lo] = v.to_be_bytes();
    if let Some(b) = buf.get_mut(o) {
        *b = hi;
    }
    if let Some(b) = buf.get_mut(o + 1) {
        *b = lo;
    }
}

/// `(v + n) % slots` without a 16-bit wrap before the modulo; a ring of no slot leaves `v`.
#[inline]
const fn wrap(v: u16, n: u32, slots: u16) -> u16 {
    if slots == 0 {
        v
    } else {
        ((v as u32 + n) % slots as u32) as u16
    }
}

/// One ring: where its elements and its two cursors live, all cells of the same store, as on silicon (the MCU and the
/// DSP each poll the other's cursor).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ring {
    /// Element 0's address.
    pub base: u32,
    /// The producer's cursor cell; only the producer writes it.
    pub head_addr: u32,
    /// The consumer's cursor cell; only the consumer writes it.
    pub tail_addr: u32,
    /// Its elements: [`SLOTS`] in the first layout, the layout's otherwise ([`crate::Layout`]); at least 1 in any
    /// layout.
    pub slots: u16,
}

impl Ring {
    /// The first layout's MCU → DSP ring.
    pub const M2D: Ring = Ring {
        base: M2D_BASE,
        head_addr: M2D_HEAD,
        tail_addr: M2D_TAIL,
        slots: SLOTS,
    };
    /// The first layout's DSP → MCU ring.
    pub const D2M: Ring = Ring {
        base: D2M_BASE,
        head_addr: D2M_HEAD,
        tail_addr: D2M_TAIL,
        slots: SLOTS,
    };

    /// Element `index`'s address (cursors are element indices from 0).
    #[must_use]
    pub const fn elem_addr(&self, index: u16) -> u32 {
        self.base.wrapping_add(index as u32 * ELEM_BYTES)
    }

    /// The producer's cursor.
    #[must_use]
    pub fn head(&self, buf: &[u8], mask: u32) -> u16 {
        rd16(buf, mask, self.head_addr)
    }

    /// The consumer's cursor.
    #[must_use]
    pub fn tail(&self, buf: &[u8], mask: u32) -> u16 {
        rd16(buf, mask, self.tail_addr)
    }

    /// Elements the consumer may read (in u16 arithmetic: garbage cursors wrap, as recorded).
    #[must_use]
    pub fn avail(&self, buf: &[u8], mask: u32) -> u16 {
        let (h, t) = (self.head(buf, mask), self.tail(buf, mask));
        if h >= t {
            h - t
        } else {
            self.slots.wrapping_sub(t).wrapping_add(h)
        }
    }

    /// Elements the producer may still write: `slots − avail − 1`, the reserved slot of rule 3.
    #[must_use]
    pub fn space(&self, buf: &[u8], mask: u32) -> u16 {
        self.slots.wrapping_sub(self.avail(buf, mask)).wrapping_sub(1)
    }

    /// Whether the consumer has nothing: `head == tail`.
    #[must_use]
    pub fn empty(&self, buf: &[u8], mask: u32) -> bool {
        self.head(buf, mask) == self.tail(buf, mask)
    }

    /// Rule 1, producer side: advances the head by `n` and touches nothing else.
    pub fn advance_head(&self, buf: &mut [u8], mask: u32, n: u16) {
        let h = wrap(self.head(buf, mask), u32::from(n), self.slots);
        wr16(buf, mask, self.head_addr, h);
    }

    /// Rule 1, consumer side: advances the tail by `n` and touches nothing else.
    pub fn advance_tail(&self, buf: &mut [u8], mask: u32, n: u16) {
        let t = wrap(self.tail(buf, mask), u32::from(n), self.slots);
        wr16(buf, mask, self.tail_addr, t);
    }

    /// Element `start + i` modulo the slots.
    #[inline]
    pub(crate) const fn wrapped(&self, start: u16, i: usize) -> u16 {
        wrap(start, i as u32, self.slots)
    }

    /// Reads `dst.len()` elements from `start`, wrapping; moves no cursor.
    pub fn read_elems(&self, buf: &[u8], mask: u32, start: u16, dst: &mut [u16]) {
        for (i, e) in dst.iter_mut().enumerate() {
            *e = rd16(buf, mask, self.elem_addr(self.wrapped(start, i)));
        }
    }

    /// One element `i` places after `start`.
    #[inline]
    pub(crate) fn elem(&self, buf: &[u8], mask: u32, start: u16, i: usize) -> u16 {
        rd16(buf, mask, self.elem_addr(self.wrapped(start, i)))
    }

    /// The record of `words` elements from `start` as bytes, wrapping, each element high byte first: as many bytes as
    /// `dst` holds, those past the record's elements zero; moves no cursor.
    pub(crate) fn unpack(&self, buf: &[u8], mask: u32, start: u16, words: u16, dst: &mut [u8]) {
        for (w, pair) in dst.chunks_mut(2).enumerate() {
            let e = if w < usize::from(words) {
                self.elem(buf, mask, start, w)
            } else {
                0
            };
            pair.copy_from_slice(&e.to_be_bytes()[..pair.len()]);
        }
    }
}
