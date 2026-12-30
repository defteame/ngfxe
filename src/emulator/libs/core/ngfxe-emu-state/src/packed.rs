// SPDX-License-Identifier: MPL-2.0

//! A registry buffer as the rewind ring keeps it.
//!
//! Much of a large phone's memory is empty: never written, or filled with one byte. [`Packed`] keeps the bytes a save
//! writes in pages, and of a page that is one byte throughout it keeps that byte alone. The rest lies in blocks of equal
//! size, which the next save fills again, so a longer save needs a few blocks more and never a second room beside the
//! first. What comes out is the buffer that went in: [`Packed::to_vec`]. It lives in memory only; a snapshot file holds
//! every byte.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{ResultCode, VisitError, Visitor};

use crate::visitors::record;

/// What a save is framed in ([`crate::Registry::framed`]): bytes written one after another, those of a length again.
pub(crate) trait Room {
    /// Empties it, its memory kept.
    fn empty(&mut self);
    /// How many bytes were written.
    fn written(&self) -> usize;
    /// Writes `bytes` after what is there.
    fn put(&mut self, bytes: &[u8]);
    /// Writes `bytes` over those at `at`, all of them written before.
    fn patch(&mut self, at: usize, bytes: &[u8]);
}

impl Room for Vec<u8> {
    fn empty(&mut self) {
        self.clear();
    }
    fn written(&self) -> usize {
        self.len()
    }
    fn put(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
    fn patch(&mut self, at: usize, bytes: &[u8]) {
        self[at..at + bytes.len()].copy_from_slice(bytes);
    }
}

/// The bytes of a page: what is kept as one byte or whole.
const PAGE: usize = 4096;
/// The pages of a block.
const BLOCK_PAGES: usize = 64;
/// In [`Packed::pages`], the mark of a page of one byte, which is its low eight bits.
const FILLED: u32 = 1 << 31;

/// Bytes written from the first to the last, pages of one byte left out.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Packed {
    len: usize,
    /// Of each page written to its end, the place among those kept, or [`FILLED`] and its byte.
    pages: Vec<u32>,
    /// The pages kept, [`BLOCK_PAGES`] to a block.
    blocks: Vec<Vec<u8>>,
    kept: usize,
    /// The page being written, not yet to its end.
    open: Vec<u8>,
}

impl Packed {
    /// How many bytes were written.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing was written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The memory it takes, bytes.
    #[must_use]
    pub fn held(&self) -> usize {
        let blocks: usize = self.blocks.iter().map(Vec::capacity).sum();
        blocks + self.open.capacity() + self.pages.capacity() * size_of::<u32>()
    }

    /// How many of its bytes are kept whole, not as one for a page.
    #[must_use]
    pub const fn kept(&self) -> usize {
        self.kept * PAGE + self.open.len()
    }

    /// Where it lies: no other's while this one stands and holds something.
    pub(crate) fn place(&self) -> usize {
        if self.pages.is_empty() {
            self.open.as_ptr() as usize
        } else {
            self.pages.as_ptr() as usize
        }
    }

    /// Lets go what nothing was written into.
    pub(crate) fn trim(&mut self) {
        self.blocks.truncate(self.kept.div_ceil(BLOCK_PAGES));
    }

    /// The bytes written.
    #[must_use]
    pub fn to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len);
        self.write_to(&mut out);
        out
    }

    /// Appends the bytes written to `out`.
    pub fn write_to(&self, out: &mut Vec<u8>) {
        for &p in &self.pages {
            if p & FILLED == 0 {
                let at = p as usize % BLOCK_PAGES * PAGE;
                out.extend_from_slice(&self.blocks[p as usize / BLOCK_PAGES][at..at + PAGE]);
            } else {
                out.resize(out.len() + PAGE, p as u8);
            }
        }
        out.extend_from_slice(&self.open);
    }

    fn page(&mut self, page: &[u8]) {
        let p = if one_byte(page) {
            FILLED | u32::from(page[0])
        } else {
            self.keep(page)
        };
        self.pages.push(p);
    }

    /// Keeps `page` whole; returns its place.
    fn keep(&mut self, page: &[u8]) -> u32 {
        let place = self.kept;
        if place / BLOCK_PAGES == self.blocks.len() {
            self.blocks.push(Vec::with_capacity(BLOCK_PAGES * PAGE));
        }
        self.blocks[place / BLOCK_PAGES].extend_from_slice(page);
        self.kept += 1;
        place as u32
    }
}

impl Room for Packed {
    fn empty(&mut self) {
        self.len = 0;
        self.pages.clear();
        for b in &mut self.blocks {
            b.clear();
        }
        self.kept = 0;
        self.open.clear();
    }

    fn written(&self) -> usize {
        self.len
    }

    fn put(&mut self, mut bytes: &[u8]) {
        self.len += bytes.len();
        if self.open.len() + bytes.len() < PAGE {
            self.open.extend_from_slice(bytes);
            return;
        }
        if !self.open.is_empty() {
            let (now, later) = bytes.split_at(PAGE - self.open.len());
            self.open.extend_from_slice(now);
            let mut page = core::mem::take(&mut self.open);
            self.page(&page);
            page.clear();
            self.open = page;
            bytes = later;
        }
        let mut pages = bytes.chunks_exact(PAGE);
        for p in &mut pages {
            self.page(p);
        }
        self.open.extend_from_slice(pages.remainder());
    }

    fn patch(&mut self, at: usize, bytes: &[u8]) {
        for (at, b) in (at..).zip(bytes) {
            let (page, i) = (at / PAGE, at % PAGE);
            let Some(p) = self.pages.get(page).copied() else {
                self.open[i] = *b;
                continue;
            };
            let kept = if p & FILLED == 0 {
                p
            } else if p as u8 == *b {
                continue;
            } else {
                let kept = self.keep(&[p as u8; PAGE]);
                self.pages[page] = kept;
                kept
            } as usize;
            self.blocks[kept / BLOCK_PAGES][kept % BLOCK_PAGES * PAGE + i] = *b;
        }
    }
}

/// Whether `page` is one byte throughout.
fn one_byte(page: &[u8]) -> bool {
    let all = u64::from_ne_bytes([page[0]; 8]);
    let (words, rest) = page.as_chunks::<8>();
    words.iter().all(|w| u64::from_ne_bytes(*w) == all) && rest.iter().all(|b| *b == page[0])
}

/// Saves into a [`Packed`]: appends every visited value, as [`crate::Saver`] does to a plain buffer.
pub(crate) struct Packer<'a> {
    section: &'a str,
    out: Packed,
    err: Option<VisitError>,
}

impl<'a> Packer<'a> {
    /// A saver of section `section` (named in failures) that appends to `out`.
    pub(crate) const fn appending(section: &'a str, out: Packed) -> Packer<'a> {
        Packer {
            section,
            out,
            err: None,
        }
    }

    /// What was written and the first failure.
    pub(crate) fn into_parts(self) -> (Packed, Option<VisitError>) {
        (self.out, self.err)
    }
}

impl Visitor for Packer<'_> {
    fn loading(&self) -> bool {
        false
    }
    fn error(&self) -> Option<&VisitError> {
        self.err.as_ref()
    }
    fn fail(&mut self, code: ResultCode, why: String) {
        record(&mut self.err, code, why);
    }
    fn section(&self) -> &str {
        self.section
    }
    fn raw(&mut self, buf: &mut [u8]) {
        if self.err.is_none() {
            self.out.put(buf);
        }
    }
    fn rest(&mut self, buf: &mut Vec<u8>) {
        if self.err.is_none() {
            self.out.put(buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// Bytes no page of which is one byte throughout.
    fn mixed(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 + i / 251) as u8).collect()
    }

    /// What went in comes out, in whatever pieces it was written, and only the pages of more than one byte are kept.
    #[test]
    fn what_was_written_comes_out() {
        let mut plain = mixed(3 * PAGE + 100);
        plain.extend(vec![0; 90 * PAGE]);
        plain.extend(mixed(70 * PAGE));
        plain.extend(vec![0xFF; 5 * PAGE + 9]);
        plain.push(1);
        for piece in [1, 8, 1000, PAGE - 1, PAGE, PAGE + 1, 40 * PAGE, plain.len()] {
            let mut p = Packed::default();
            for b in plain.chunks(piece) {
                p.put(b);
            }
            assert_eq!((p.len(), p.to_vec() == plain), (plain.len(), true), "by {piece}");
            // the mixed ones, and those a run of one byte begins or ends in
            assert!((73..=77).contains(&p.kept), "by {piece}: {} pages kept", p.kept);
            assert!(p.held() < 160 * PAGE, "by {piece}: {}", p.held());
        }
    }

    /// Bytes written over others, in a page kept whole, in one of one byte, over the edge of two and in the last.
    #[test]
    fn a_length_is_written_over() {
        let mut plain = vec![0; 2 * PAGE];
        plain.extend(mixed(PAGE));
        plain.extend([9; 50]);
        let mut p = Packed::default();
        p.put(&plain);
        assert_eq!(p.kept, 1);
        for (at, kept) in [
            (PAGE + 10, 2),
            (PAGE - 4, 3),
            (2 * PAGE - 4, 3),
            (2 * PAGE + 77, 3),
            (3 * PAGE + 3, 3),
        ] {
            let new = (at as u64 | 0x0102_0304_0506_0708).to_le_bytes();
            plain[at..at + 8].copy_from_slice(&new);
            p.patch(at, &new);
            assert_eq!((p.kept, p.to_vec() == plain), (kept, true), "at {at}");
        }
        // the byte that is there already keeps the page as it was
        let mut p = Packed::default();
        p.put(&[0; PAGE]);
        p.patch(5, &[0; 8]);
        assert_eq!((p.kept, p.to_vec()), (0, vec![0; PAGE]));
    }

    /// Filled again it holds what a new one does, in the blocks it had; what a shorter save leaves over is let go.
    #[test]
    fn a_used_one_is_filled_again() {
        let (long, short) = (mixed(200 * PAGE), mixed(BLOCK_PAGES * PAGE));
        let mut p = Packed::default();
        p.put(&long);
        p.trim();
        let (at, held) = (p.blocks[0].as_ptr(), p.held());
        for (plain, blocks) in [(&long, 4), (&short, 1), (&long, 4)] {
            p.empty();
            assert!(p.is_empty());
            p.put(plain);
            p.trim();
            assert_eq!((p.blocks.len(), p.to_vec() == *plain), (blocks, true));
            assert_eq!(p.blocks[0].as_ptr(), at);
            assert!(p.held() <= held);
            let mut new = Packed::default();
            new.put(plain);
            assert!(p == new);
        }
    }
}
