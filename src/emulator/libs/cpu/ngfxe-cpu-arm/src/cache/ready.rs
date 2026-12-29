// SPDX-License-Identifier: MPL-2.0

//! The accesses that ask the caches for nothing ([`Ready`]): a word a set and kind of access, the number of the one line
//! there whose access costs no time and moves nothing the caches hold. The interpreter asks it first, and translated code
//! holds a copy of the words and compares one in place of a call.

use alloc::boxed::Box;

use super::{CODE_SETS, DATA_SETS, LINE, Side, boxed};

/// What an access is to the caches.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Use {
    /// An instruction's fetch.
    Fetch,
    /// A data read.
    Load,
    /// A data write.
    Store,
}

impl Use {
    /// The first word of this kind of access, a word a set.
    #[must_use]
    pub const fn first(self) -> usize {
        match self {
            Use::Fetch => 0,
            Use::Load => CODE_SETS,
            Use::Store => CODE_SETS + DATA_SETS,
        }
    }

    /// Its sets.
    #[must_use]
    pub const fn sets(self) -> usize {
        match self {
            Use::Fetch => CODE_SETS,
            Use::Load | Use::Store => DATA_SETS,
        }
    }

    /// The word that speaks for the line of `mva`.
    #[inline(always)]
    #[must_use]
    pub const fn word(self, mva: u32) -> usize {
        self.first() + (mva / LINE) as usize % self.sets()
    }
}

/// The words.
pub const WORDS: usize = CODE_SETS + 2 * DATA_SETS;
/// No line: past every line's number.
pub const NONE: u32 = u32::MAX;

/// The words, and those changed since they were last copied. What the caches and TLBs hold says each, so not state.
///
/// A fetch's or a read's word names a line its cache holds as the last one its set used, in a page its TLB holds. A write's
/// names such a line that is dirty and stays in the cache when written.
#[derive(Clone, Debug)]
pub(super) struct Ready {
    words: Box<[u32; WORDS]>,
    changed: [u64; WORDS / 64],
    /// The parts of `changed` with a bit set, a bit each: a wait changes a word or two, and they are copied after each.
    parts: u32,
}

/// A bit for each part of [`Ready::changed`].
const PARTS: u32 = {
    assert!(WORDS / 64 < 32);
    (1 << (WORDS / 64)) - 1
};

impl PartialEq for Ready {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Ready {}

impl Default for Ready {
    fn default() -> Self {
        Self {
            words: boxed(NONE),
            changed: [u64::MAX; WORDS / 64],
            parts: PARTS,
        }
    }
}

impl Ready {
    /// Whether the access `what` at `mva` asks for nothing.
    #[inline(always)]
    pub(super) fn is(&self, what: Use, mva: u32) -> bool {
        self.words[what.word(mva)] == mva / LINE
    }

    fn put(&mut self, at: usize, word: u32) {
        if self.words[at] != word {
            self.words[at] = word;
            self.changed[at / 64] |= 1 << (at % 64);
            self.parts |= 1 << (at / 64);
        }
    }

    /// The access `what` at `mva` asks for nothing from here on.
    pub(super) fn set(&mut self, what: Use, mva: u32) {
        self.put(what.word(mva), mva / LINE);
    }

    /// The line of `mva` is the last one its set used: no write to another there is ready.
    pub(super) fn used(&mut self, mva: u32) {
        self.set(Use::Load, mva);
        if !self.is(Use::Store, mva) {
            self.put(Use::Store.word(mva), NONE);
        }
    }

    /// Nothing is ready of `what` in the set of `mva`.
    pub(super) fn unset(&mut self, what: Use, mva: u32) {
        self.put(what.word(mva), NONE);
    }

    /// Nothing is ready of `what`.
    pub(super) fn clear(&mut self, what: Use) {
        for at in what.first()..what.first() + what.sets() {
            self.put(at, NONE);
        }
    }

    /// Nothing is ready at all, and every word is copied again.
    pub(super) fn clear_all(&mut self) {
        *self = Self::default();
    }

    /// TLB `side` lost its entry for the `mask` and one bytes at `base`: nothing there is ready.
    pub(super) fn leaves(&mut self, side: Side, base: u32, mask: u32) {
        let range = match side {
            Side::Code => Use::Fetch.first()..Use::Load.first(),
            Side::Data => Use::Load.first()..WORDS,
        };
        let (base, mask) = (base / LINE, mask / LINE);
        for at in range {
            let w = self.words[at];
            if (w ^ base) & !mask == 0 && w != NONE {
                self.put(at, NONE);
            }
        }
    }

    /// The words.
    pub(super) fn words(&self) -> &[u32; WORDS] {
        &self.words
    }

    /// Tells `f` each word changed since the last call, with its place.
    pub(super) fn changes(&mut self, f: &mut dyn FnMut(usize, u32)) {
        let mut parts = core::mem::take(&mut self.parts);
        while parts != 0 {
            let k = parts.trailing_zeros() as usize;
            parts &= parts - 1;
            let mut left = core::mem::take(&mut self.changed[k]);
            while left != 0 {
                let at = 64 * k + left.trailing_zeros() as usize;
                left &= left - 1;
                f(at, self.words[at]);
            }
        }
    }
}
