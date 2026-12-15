// SPDX-License-Identifier: MPL-2.0

//! The running phone's flash for the reader of its files (*Phone content*, [`Host::files`]): whole when its files are
//! opened, then the blocks each write of the kept state changed, so the reader follows the phone with no storage read
//! and no machine touched. A phone that keeps nothing has no kept state to follow: its flash is compared with what was
//! handed over last, at the same pace. A snapshot loaded drops what was read: the phone is kept at once and its flash
//! handed over whole again. Of a phone without a file system the reader is told that alone ([`FilesFeed::NoFiles`]).
//!
//! Each block goes with the phone's own time it was last seen to change at ([`Flash::changed`]): the reader takes a file
//! once nothing of it changed for a while.

use std::borrow::Cow;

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
}

/// The phone's flash at a moment.
pub struct Flash<'a> {
    /// The whole die.
    pub die: &'a [u8],
    /// The 64 KiB blocks to hand over: none, the flash is as it was last handed over.
    pub blocks: Cow<'a, [usize]>,
    /// The blocks are the whole die (the first time, and after [`FilesFeed::Restored`]).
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
}

/// The blocks of `die` that differ from `was` (all of them where it has another size).
pub(super) fn differing(die: &[u8], was: &[u8]) -> Vec<usize> {
    if die.len() != was.len() {
        return (0..die.len().div_ceil(BLOCK)).collect();
    }
    die.chunks(BLOCK)
        .zip(was.chunks(BLOCK))
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i)
        .collect()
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
            w.asked_us = None;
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

    /// After a write of the kept state that the folder took: its changed `blocks` to the reader.
    pub(super) fn feed_kept<H: Host>(&mut self, h: &mut H, blocks: &[usize]) {
        if !self.s.keeps_files() {
            return;
        }
        let Some(w) = self.files.as_mut() else { return };
        w.own = None;
        let die = crate::kept::medium(&self.s);
        if die.is_empty() {
            return;
        }
        let whole = !core::mem::replace(&mut w.whole, true);
        h.files(&FilesFeed::Flash(Flash {
            die: &die,
            blocks: if whole {
                (0..die.len().div_ceil(BLOCK)).collect()
            } else {
                Cow::Borrowed(blocks)
            },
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
        let Some(w) = self.files.as_mut() else { return };
        let die = crate::kept::medium(&self.s);
        if die.is_empty() || self.s.status().broken.is_some() {
            return;
        }
        let now = guest_us(&self.s);
        let whole = !core::mem::replace(&mut w.whole, true) || w.own.is_none();
        let (was, changes) = w.own.get_or_insert_with(Default::default);
        let blocks = differing(&die, was);
        if whole {
            *was = die.to_vec();
        } else {
            changes.seen(&blocks, now);
            lay(was, &die, &blocks);
        }
        h.files(&FilesFeed::Flash(Flash {
            die: &die,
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
    }
}
