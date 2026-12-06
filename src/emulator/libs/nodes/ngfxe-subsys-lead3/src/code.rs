// SPDX-License-Identifier: MPL-2.0

//! The code a node owes a processor ([`CodeWrites`]): the program ranges written where it executes, coalesced, which
//! the node hands to the processor's `invalidate_code` before it runs again. The DSP is owed other writers' writes; the
//! ARM, the DSP's writes to memory it executes.

use alloc::vec::Vec;

use ngfxe_emu_core::AddrRange;

/// Program ranges a processor's pre-decoded code must drop, coalesced; past [`CodeWrites::CAP`] ranges the whole cache
/// goes. Not state: a load drops everything.
#[derive(Clone, Default, Debug)]
pub struct CodeWrites {
    ranges: Vec<(u32, u32)>,
    all: bool,
    /// Ranges handed over since the node was built (a test's count; not state).
    pub handed: u64,
}

impl CodeWrites {
    /// Ranges kept before the whole cache is dropped instead.
    pub const CAP: usize = 64;

    /// Owes `[lo, hi)`: merged with the last range when they touch.
    pub fn push(&mut self, lo: u32, hi: u32) {
        if self.all || hi <= lo {
            return;
        }
        if let Some(last) = self.ranges.last_mut()
            && lo <= last.1
            && last.0 <= hi
        {
            last.0 = last.0.min(lo);
            last.1 = last.1.max(hi);
            return;
        }
        if self.ranges.len() >= Self::CAP {
            self.ranges.clear();
            self.all = true;
            return;
        }
        self.ranges.push((lo, hi));
    }

    /// Owes everything (a load, a power-on).
    pub fn flush(&mut self) {
        self.ranges.clear();
        self.all = true;
    }

    /// Whether anything is owed.
    #[must_use]
    pub fn owed(&self) -> bool {
        self.all || !self.ranges.is_empty()
    }

    /// Hands every owed range to `f` (`everything`: the whole space, as one range), and forgets them.
    pub fn take(&mut self, everything: AddrRange, mut f: impl FnMut(AddrRange)) {
        if core::mem::take(&mut self.all) {
            self.ranges.clear();
            self.handed += 1;
            f(everything);
            return;
        }
        for (lo, hi) in self.ranges.drain(..) {
            self.handed += 1;
            f(AddrRange {
                start: u64::from(lo),
                end: u64::from(hi),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// The whole program space of the Lead3 (its 24 bits).
    const PROGRAM_SPACE: AddrRange = AddrRange { start: 0, end: 1 << 24 };

    #[test]
    fn owed_code_coalesces_and_past_the_cap_goes_whole() {
        let mut c = CodeWrites::default();
        assert!(!c.owed());
        c.push(0x100, 0x102);
        c.push(0x102, 0x104); // touching: merged
        c.push(0x200, 0x200); // empty: nothing
        let mut got = vec![];
        c.take(PROGRAM_SPACE, |r| got.push((r.start, r.end)));
        assert_eq!(got, [(0x100, 0x104)]);
        assert!(!c.owed());
        for k in 0..=CodeWrites::CAP as u32 {
            c.push(k * 0x10, k * 0x10 + 2);
        }
        let mut got = vec![];
        c.take(PROGRAM_SPACE, |r| got.push((r.start, r.end)));
        assert_eq!(got, [(0, 1 << 24)], "past the cap: everything");
        c.flush();
        assert!(c.owed());
        assert_eq!(c.handed, 2);
    }
}
