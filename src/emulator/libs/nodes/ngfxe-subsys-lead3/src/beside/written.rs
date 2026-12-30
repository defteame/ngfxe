// SPDX-License-Identifier: MPL-2.0

//! The API RAM's words the MCU wrote and the DSP has not been seen to take, and up to which record the DSP read each: a
//! read that waited is as good as in its step only where nobody wrote the word since ([`crate::beside`]).

use alloc::vec::Vec;

/// Where the API RAM lies.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ApiRam {
    /// Its first byte in the MCU's space.
    pub mcu: u32,
    /// Its first byte in the DSP's data space.
    pub dsp: u32,
    /// Its bytes.
    pub bytes: u32,
}

/// Its words.
pub(super) struct Written {
    pub(super) api: ApiRam,
    words: Vec<u64>,
    any: bool,
    read: Vec<u64>,
}

impl Written {
    pub(super) fn new(api: ApiRam) -> Written {
        let n = api.bytes as usize / 2;
        Written {
            api,
            words: alloc::vec![0; n.div_ceil(64)],
            any: false,
            read: alloc::vec![0; n],
        }
    }

    /// The word's number of the DSP's data word `word`.
    #[inline]
    pub(super) const fn of(&self, word: u32) -> usize {
        (word.wrapping_sub(self.api.dsp / 2)) as usize
    }

    #[inline]
    pub(super) fn has(&self, k: usize) -> bool {
        self.any && self.words.get(k / 64).is_some_and(|w| w >> (k % 64) & 1 != 0)
    }

    fn set(&mut self, k: usize) {
        if let Some(w) = self.words.get_mut(k / 64) {
            *w |= 1 << (k % 64);
            self.any = true;
        }
    }

    #[inline]
    pub(super) fn take(&mut self, k: usize) {
        if self.any
            && let Some(w) = self.words.get_mut(k / 64)
        {
            *w &= !(1 << (k % 64));
        }
    }

    /// Word `k` is read by the record before record `n`, which waits.
    #[inline]
    pub(super) fn looked(&mut self, k: usize, n: u64) {
        if let Some(at) = self.read.get_mut(k) {
            *at = n;
        }
    }

    /// `bytes` bytes at byte `off` written; whether a record from `n` on read one of them.
    pub(super) fn wrote(&mut self, off: u32, bytes: u32, n: u64) -> bool {
        let mut again = false;
        for k in off / 2..(off + bytes).div_ceil(2) {
            let k = k as usize;
            self.set(k);
            again |= self.read.get(k).is_some_and(|&i| i > n);
        }
        again
    }

    /// The second node has the API RAM as it is.
    pub(super) fn clear(&mut self) {
        if self.any {
            self.words.fill(0);
            self.any = false;
        }
    }

    /// The records begin anew.
    pub(super) fn begin(&mut self) {
        self.read.fill(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_written_is_known_until_it_is_taken() {
        let mut w = Written::new(ApiRam {
            mcu: 0x1_0000,
            dsp: 0x8000,
            bytes: 0x400,
        });
        let k = w.of(0x4000 + 70);
        assert_eq!(k, 70);
        w.looked(k, 5);
        // a byte written is its word's
        assert!(!w.wrote(141, 1, 5) && w.has(k) && !w.has(k + 1) && !w.has(k - 1));
        assert!(w.wrote(140, 4, 4) && w.has(k + 1));
        w.take(k);
        assert!(!w.has(k) && w.has(k + 1));
        w.clear();
        assert!(!w.has(k + 1));
        w.begin();
        assert!(!w.wrote(140, 2, 0));
    }

    #[test]
    fn a_word_outside_is_none() {
        let mut w = Written::new(ApiRam {
            mcu: 0,
            dsp: 0x8000,
            bytes: 0x100,
        });
        let below = w.of(0x3FFF);
        w.looked(below, 9);
        assert!(!w.has(below) && !w.wrote(0x100, 2, 0) && !w.has(0x80));
    }
}
