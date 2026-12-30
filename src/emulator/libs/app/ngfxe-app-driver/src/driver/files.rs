// SPDX-License-Identifier: MPL-2.0

//! The running phone's flash for the reader of its files (*Phone content*, [`Host::files`]): whole when its files are
//! opened, then the blocks each write of the kept state changed, so the reader follows the phone with no storage read
//! and no machine touched. A phone that keeps nothing has no kept state to follow: its flash is compared with what was
//! handed over last, at the same pace. A snapshot loaded drops what was read: the phone is kept at once and its flash
//! handed over whole again. Of a phone without a file system the reader is told that alone ([`FilesFeed::NoFiles`]).
//!
//! A phone with a DiskOnChip (the 9500, the 7710) keeps its files there, on a drive the chip's software spreads over
//! it. The drive is what is handed over of it, as the phone sees it ([`volumes::drive`]), compared with what was handed
//! over last. The images it starts from, where its ROM's drive is, lie on another volume, which the phone never changes: it is
//! handed over once ([`FilesFeed::Images`]).
//!
//! Each block goes with the phone's own time it was last seen to change at ([`Flash::changed`]): the reader takes a file
//! once nothing of it changed for a while.

use std::borrow::Cow;

use ngfxe_card::images;
use ngfxe_card::volumes::{self, Volume};
use ngfxe_emu_session::Session;
use ngfxe_hostlink::Opens;

use super::host::Host;
use super::{BLOCK, Phone};

/// The shortest time between two reads a person asks for, microseconds of the wall: a phone kept in IndexedDB writes its
/// whole die each time.
const ASKED_EVERY_US: u64 = 2_000_000;

/// The running phone's flash, for the reader of its files ([`Host::files`]).
pub enum FilesFeed<'a> {
    /// Its flash now.
    Flash(Flash<'a>),
    /// What was read before is no longer the phone's: it went back to a snapshot. Its flash whole follows.
    Restored,
    /// The phone has no file system ([`Session::keeps_files`]): there is nothing to read in its flash, and none follows.
    NoFiles,
    /// The images a phone with a DiskOnChip starts from, on the volume they lie in: before its flash, the first time.
    Images(&'a Volume<'a>),
    /// Its memory card as its file, at the phone's own time, microseconds: before its flash the first time, then as it changed.
    Card(&'a [u8], u64),
    /// Its SIM card as its file, or none in the phone: before its flash the first time, then as it changed.
    Sim(Option<&'a [u8]>),
}

/// A phone's memory as its files are read from it, in 64 KiB blocks: the die's, then those of its NAND where it has one (the
/// 6230), whose number goes on from the die's.
pub struct Memory<'a> {
    die: Cow<'a, [u8]>,
    nand: Cow<'a, [u8]>,
}

impl<'a> Memory<'a> {
    /// The memory the session `s` holds now; `None` where it has none to hand over.
    pub(super) fn of(s: &'a Session) -> Option<Memory<'a>> {
        let m = Memory {
            die: crate::kept::medium(s),
            nand: crate::kept::nand(s),
        };
        (!m.die.is_empty()).then_some(m)
    }

    /// How many blocks the die has: the NAND's first.
    fn of_die(&self) -> usize {
        self.die.len().div_ceil(BLOCK)
    }

    /// How many blocks.
    fn blocks(&self) -> usize {
        self.of_die() + self.nand.len().div_ceil(BLOCK)
    }

    /// The block `b`; the last of a medium may be shorter, one past the end is empty.
    #[must_use]
    pub fn block(&self, b: usize) -> &[u8] {
        let (of, b) = match b.checked_sub(self.of_die()) {
            Some(b) => (&self.nand, b),
            None => (&self.die, b),
        };
        of.chunks(BLOCK).nth(b).unwrap_or_default()
    }

    /// The blocks that differ from `was`, a copy ([`Memory::copy`]); all of them where it has another size.
    pub(super) fn differing(&self, was: &[u8]) -> Vec<usize> {
        if was.len() != self.die.len() + self.nand.len() {
            return (0..self.blocks()).collect();
        }
        let (die, nand) = was.split_at(self.die.len());
        let mut blocks = differing(&self.die, die);
        blocks.extend(differing(&self.nand, nand).iter().map(|b| b + self.of_die()));
        blocks
    }

    /// The whole memory, the NAND after the die.
    pub(super) fn copy(&self) -> Vec<u8> {
        [&*self.die, &*self.nand].concat()
    }

    /// Copies `blocks` into `into`, a copy of its size.
    pub(super) fn lay(&self, into: &mut [u8], blocks: &[usize]) {
        for &b in blocks {
            let block = self.block(b);
            into[b * BLOCK..][..block.len()].copy_from_slice(block);
        }
    }
}

/// The phone's flash at a moment.
pub struct Flash<'a> {
    /// The whole memory.
    pub memory: Memory<'a>,
    /// The 64 KiB blocks to hand over: none, the flash is as it was last handed over.
    pub blocks: Cow<'a, [usize]>,
    /// The blocks are the whole memory (the first time, and after [`FilesFeed::Restored`]).
    pub whole: bool,
    /// The blocks seen to change since the phone started, each with the phone's own time then, microseconds.
    pub changed: &'a [(usize, u64)],
    /// The phone's own time now, microseconds.
    pub guest_us: u64,
    /// This is the state its folder holds now; false: its memory alone, of a phone that keeps nothing (or whose storage
    /// refused it).
    pub kept: bool,
    /// The phone may write on: false once it is off or closed, its flash at rest.
    pub running: bool,
    /// It is paused: nothing is written until it runs again.
    pub paused: bool,
    /// Whether the blocks' changes were followed since the phone started: false for a phone that keeps nothing, whose
    /// flash is looked at from the first hand-over on.
    pub followed: bool,
}

/// The blocks seen to change, each with the phone's own time it was last seen to.
#[derive(Debug, Default)]
pub(super) struct Changes(Vec<(usize, u64)>);

impl Changes {
    /// `blocks` seen changed at the phone's `guest_us`.
    pub(super) fn seen(&mut self, blocks: &[usize], guest_us: u64) {
        for &b in blocks {
            match self.0.iter_mut().find(|(i, _)| *i == b) {
                Some((_, at)) => *at = guest_us,
                None => self.0.push((b, guest_us)),
            }
        }
    }

    /// Each block and when.
    pub(super) fn all(&self) -> &[(usize, u64)] {
        &self.0
    }

    /// Nothing seen (the phone went back to a snapshot, its time with it).
    pub(super) fn forget(&mut self) {
        self.0.clear();
    }
}

/// The drive on a phone's DiskOnChip as it was last handed over.
#[derive(Debug, Default)]
struct OnDisk {
    /// The chip's count of changes when it was read; `None` before the first time.
    count: Option<u64>,
    bytes: Vec<u8>,
    changes: Changes,
}

impl OnDisk {
    /// The drive is `now`, read at the chip's `count` of changes: its blocks that changed since the last time, seen at
    /// the phone's time `at` (`None`: before it started).
    fn read(&mut self, now: Vec<u8>, count: u64, at: Option<u64>) -> Vec<usize> {
        let there = now.chunks(BLOCK).enumerate();
        let was = |b: usize| self.bytes.chunks(BLOCK).nth(b).unwrap_or_default();
        let blocks: Vec<usize> = there.filter(|(b, now)| !same(now, was(*b))).map(|(b, _)| b).collect();
        if let Some(at) = at {
            self.changes.seen(&blocks, at);
        }
        self.bytes = now;
        self.count = Some(count);
        blocks
    }
}

/// The reader of the running phone's files, while its files are open.
#[derive(Debug, Default)]
pub(super) struct Watch {
    /// The flash was handed over whole.
    whole: bool,
    /// When a person's read was last made, wall microseconds.
    asked_us: Option<u64>,
    /// A person's read waits for [`ASKED_EVERY_US`].
    again: bool,
    /// A phone that keeps nothing: its flash as last handed over, and the changes seen since.
    own: Option<(Vec<u8>, Changes)>,
    /// The images of a phone with a DiskOnChip were handed over.
    images: bool,
    /// The drive of a phone with a DiskOnChip.
    disk: OnDisk,
    /// The memory card's count of changes as last handed over.
    card: Option<u64>,
    /// The SIM card as last handed over, or that there was none; `None` before the first time.
    sim: Option<Option<Vec<u8>>>,
}

/// The blocks of `die` that differ from `was` (all of them where it has another size).
pub(crate) fn differing(die: &[u8], was: &[u8]) -> Vec<usize> {
    if die.len() != was.len() {
        return (0..die.len().div_ceil(BLOCK)).collect();
    }
    die.chunks(BLOCK)
        .zip(was.chunks(BLOCK))
        .enumerate()
        .filter(|(_, (a, b))| !same(a, b))
        .map(|(i, _)| i)
        .collect()
}

/// Whether `a` and `b` hold the same bytes: `a == b`, by words. A browser's module has no fast comparison of its own, and
/// goes through a phone's whole memory byte by byte with the plain one, every few seconds.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    let ((a, a_end), (b, b_end)) = (a.as_chunks::<64>(), b.as_chunks::<64>());
    let differs = |a: &[u8; 64], b: &[u8; 64]| {
        let words = a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0);
        words.fold(0, |d, (a, b)| d | (u64::from_ne_bytes(*a) ^ u64::from_ne_bytes(*b))) != 0
    };
    a.len() == b.len() && a_end == b_end && !a.iter().zip(b).any(|(a, b)| differs(a, b))
}

/// Copies `blocks` of `die` into `into`, a copy of its size.
pub(super) fn lay(into: &mut [u8], die: &[u8], blocks: &[usize]) {
    for &b in blocks {
        let at = b * BLOCK;
        let end = (at + BLOCK).min(die.len());
        into[at..end].copy_from_slice(&die[at..end]);
    }
}

/// The phone's own time.
fn guest_us(s: &Session) -> u64 {
    s.status().guest_us
}

impl<E: Opens> Phone<E> {
    /// Opens the phone's files, or reads them again now: the state is kept at once, at most every two seconds while the
    /// phone runs (an earlier ask waits), and the flash handed to the host ([`Host::files`]), then followed until
    /// [`Phone::close_files`]. `false`: the session has no flash to hand over (the machine broke), and the state its
    /// folder keeps is all there is.
    pub fn read_files<H: Host>(&mut self, h: &mut H) -> bool {
        if !self.s.keeps_files() {
            self.files.get_or_insert_with(Watch::default);
            h.files(&FilesFeed::NoFiles);
            return true;
        }
        if self.s.status().broken.is_some() || crate::kept::medium(&self.s).is_empty() {
            return false;
        }
        let now = h.wall_us();
        let runs = !(self.paused || self.ended || self.closed);
        let w = self.files.get_or_insert_with(Watch::default);
        if runs && w.asked_us.is_some_and(|at| now.saturating_sub(at) < ASKED_EVERY_US) {
            w.again = true;
            return true;
        }
        w.again = false;
        w.asked_us = Some(now);
        self.persist(h, "files");
        true
    }

    /// The flash handed over whole at the next read (the host's reader is a new one).
    pub fn files_anew(&mut self) {
        if let Some(w) = self.files.as_mut() {
            w.whole = false;
            w.images = false;
            w.asked_us = None;
            w.card = None;
            w.sim = None;
        }
    }

    /// Closes the phone's files: nothing more is handed over.
    pub fn close_files(&mut self) {
        self.files = None;
    }

    /// Whether the phone's files are open.
    #[must_use]
    pub fn files_open(&self) -> bool {
        self.files.is_some()
    }

    /// A person's read that waited, made once its time has come.
    pub(super) fn files_due<H: Host>(&mut self, h: &mut H) {
        if self.files.as_ref().is_some_and(|w| w.again) {
            self.read_files(h);
        }
    }

    /// The memory card to the reader, where one is in and it changed, and the SIM card.
    fn feed_cards<H: Host>(&mut self, h: &mut H) {
        if let Some(w) = self.files.as_mut() {
            let sim = self.s.sim_card();
            if w.sim.as_ref() != Some(&sim) {
                h.files(&FilesFeed::Sim(sim.as_deref()));
                w.sim = Some(sim);
            }
        }
        let now = self.s.memory_card_changes();
        let Some(w) = self.files.as_mut().filter(|w| w.card != now) else {
            return;
        };
        if let Some(card) = self.s.memory_card() {
            // a card just opened with the phone's files was not seen to change
            let at = w.card.map_or(0, |_| guest_us(&self.s));
            h.files(&FilesFeed::Card(&card.to_file(), at));
        }
        w.card = now;
    }

    /// After a write of the kept state that the folder took: the memory's changed `blocks` to the reader.
    pub(super) fn feed_kept<H: Host>(&mut self, h: &mut H, blocks: &[usize]) {
        if !self.s.keeps_files() {
            return;
        }
        self.feed_cards(h);
        if self.feed_disk(h, true) {
            return;
        }
        let Some(w) = self.files.as_mut() else { return };
        w.own = None;
        let Some(memory) = Memory::of(&self.s) else { return };
        let whole = !core::mem::replace(&mut w.whole, true);
        h.files(&FilesFeed::Flash(Flash {
            blocks: if whole {
                (0..memory.blocks()).collect()
            } else {
                Cow::Borrowed(blocks)
            },
            memory,
            whole,
            changed: self.kept.changes(),
            guest_us: guest_us(&self.s),
            kept: true,
            running: !(self.ended || self.closed),
            paused: self.paused,
            followed: true,
        }));
    }

    /// The flash of a phone that keeps nothing (or whose folder refused its state) to the reader: what changed since it
    /// was last handed over.
    pub(super) fn feed_unkept<H: Host>(&mut self, h: &mut H) {
        if !self.s.keeps_files() {
            return;
        }
        self.feed_cards(h);
        if self.feed_disk(h, false) {
            return;
        }
        let Some(w) = self.files.as_mut() else { return };
        let Some(memory) = Memory::of(&self.s).filter(|_| self.s.status().broken.is_none()) else {
            return;
        };
        let now = guest_us(&self.s);
        let whole = !core::mem::replace(&mut w.whole, true) || w.own.is_none();
        let (was, changes) = w.own.get_or_insert_with(Default::default);
        let blocks = memory.differing(was);
        if whole {
            *was = memory.copy();
        } else {
            changes.seen(&blocks, now);
            memory.lay(was, &blocks);
        }
        h.files(&FilesFeed::Flash(Flash {
            memory,
            blocks: Cow::Owned(blocks),
            whole,
            changed: changes.all(),
            guest_us: now,
            kept: false,
            running: !(self.ended || self.closed),
            paused: self.paused,
            followed: false,
        }));
    }

    /// The drive of a phone with a DiskOnChip to the reader, whose state is `kept` or not: whole the first time and
    /// when it has another length, else the blocks of it that changed. `false`: the phone has no such chip.
    fn feed_disk<H: Host>(&mut self, h: &mut H, kept: bool) -> bool {
        let Some(count) = self.s.disk_changes() else {
            return false;
        };
        let now = guest_us(&self.s);
        let Some(w) = self.files.as_mut().filter(|_| self.s.status().broken.is_none()) else {
            return true;
        };
        let mut whole = !core::mem::replace(&mut w.whole, true);
        let mut blocks = Vec::new();
        let moved = w.disk.count != Some(count);
        let disk = (moved || !w.images).then(|| self.s.disk()).flatten();
        if let Some(disk) = &disk
            && !core::mem::replace(&mut w.images, true)
            && let Some(v) = images::volume(disk)
        {
            h.files(&FilesFeed::Images(&v));
        }
        if let Some(disk) = disk.filter(|_| moved) {
            // the chip of a phone whose state is kept was looked at since its start: what it has at the first reading
            // is as old as its last change
            let first = w.disk.count.is_none();
            let seen = if first && kept {
                self.beside.disk_moved()
            } else {
                Some(now)
            };
            let had = w.disk.bytes.len();
            blocks = w.disk.read(volumes::drive(&disk), count, seen.map(|at| at.min(now)));
            whole |= w.disk.bytes.len() != had;
        }
        if whole {
            blocks = (0..w.disk.bytes.len().div_ceil(BLOCK)).collect();
        }
        h.files(&FilesFeed::Flash(Flash {
            memory: Memory {
                die: Cow::Borrowed(&w.disk.bytes),
                nand: Cow::default(),
            },
            blocks: Cow::Owned(blocks),
            whole,
            changed: w.disk.changes.all(),
            guest_us: now,
            kept,
            running: !(self.ended || self.closed),
            paused: self.paused,
            followed: true,
        }));
        true
    }

    /// The phone went back to a snapshot: what was read is dropped, the state kept and the flash handed over again.
    pub(super) fn files_restored<H: Host>(&mut self, h: &mut H) {
        self.kept.forget_changes();
        let Some(w) = self.files.as_mut() else { return };
        *w = Watch::default();
        h.files(&FilesFeed::Restored);
        self.read_files(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_seen_at_the_last_time_it_changed() {
        let mut c = Changes::default();
        c.seen(&[3, 1], 10);
        c.seen(&[1], 20);
        c.seen(&[], 30);
        assert_eq!(c.all(), [(3, 10), (1, 20)]);
        c.forget();
        assert!(c.all().is_empty());
    }

    #[test]
    fn the_blocks_that_differ_are_laid_into_the_copy() {
        let mut die = vec![0xFF_u8; 3 * BLOCK];
        let mut was = die.clone();
        assert!(differing(&die, &was).is_empty());
        die[BLOCK + 7] = 0;
        assert_eq!(differing(&die, &was), [1]);
        lay(&mut was, &die, &[1]);
        assert_eq!(was, die);
        assert_eq!(differing(&die, &[]), [0, 1, 2], "a copy of another size: all of it");
        // one that ends inside a word, its very last byte changed
        let kept = vec![0xFF_u8; BLOCK + 13];
        let mut now = kept.clone();
        now[BLOCK + 12] = 0xFE;
        assert_eq!(differing(&now, &kept), [1]);
    }

    /// The comparison by words finds what the plain one does: a byte changed at every place, and another length.
    #[test]
    fn a_byte_that_differs_is_found_wherever_it_lies() {
        let all: Vec<u8> = (0..200_u8).collect();
        for n in [0, 1, 7, 63, 64, 65, 128, 131, 200] {
            let a = &all[..n];
            let mut b = a.to_vec();
            assert!(same(a, &b), "{n}");
            for k in 0..n {
                b[k] ^= 0x10;
                assert!(!same(a, &b), "byte {k} of {n}");
                b[k] = a[k];
            }
            assert!(n == 0 || !same(a, &a[..n - 1]) && !same(&a[..n - 1], a), "{n}");
        }
    }

    /// A drive that grew is another length: its new blocks changed, and those before them that did; what is there no
    /// more changed nothing. What it had at the first reading is as old as is known, or older than the phone's start.
    #[test]
    fn a_drive_s_blocks_are_seen_to_change_as_it_grows() {
        let mut d = OnDisk::default();
        let mut bytes = vec![1_u8; 2 * BLOCK];
        assert_eq!(d.read(bytes.clone(), 1, None), [0, 1]);
        assert!(d.changes.all().is_empty());
        bytes[BLOCK] = 2;
        bytes.resize(4 * BLOCK, 3);
        assert_eq!(d.read(bytes.clone(), 2, Some(50)), [1, 2, 3]);
        assert_eq!(d.changes.all(), [(1, 50), (2, 50), (3, 50)]);
        bytes.truncate(BLOCK);
        assert!(d.read(bytes.clone(), 3, Some(60)).is_empty());
        assert_eq!((d.bytes, d.count), (bytes, Some(3)));
    }

    /// The NAND's blocks go on from the die's, and a copy of both has them in that order.
    #[test]
    fn a_nand_s_blocks_come_after_the_die_s() {
        let die = vec![1_u8; 2 * BLOCK];
        let mut nand = vec![2_u8; BLOCK + 10];
        let of = |nand: &[u8]| Memory {
            die: Cow::Owned(die.clone()),
            nand: Cow::Owned(nand.to_vec()),
        };
        let m = of(&nand);
        assert_eq!(m.blocks(), 4);
        assert_eq!(
            (m.block(1)[0], m.block(2)[0], m.block(3).len(), m.block(4).len()),
            (1, 2, 10, 0)
        );
        let mut was = m.copy();
        assert!(m.differing(&was).is_empty());
        nand[BLOCK + 3] = 7;
        let now = of(&nand);
        assert_eq!(now.differing(&was), [3]);
        now.lay(&mut was, &[3]);
        assert_eq!(was, now.copy());
        assert_eq!(now.differing(&die), [0, 1, 2, 3], "a copy of the die alone");
    }
}
