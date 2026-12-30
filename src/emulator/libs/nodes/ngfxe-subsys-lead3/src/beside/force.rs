// SPDX-License-Identifier: MPL-2.0

//! Set-backs where nothing differs, and homes nothing asks for: what they put back must be what was there. For the
//! tests.

/// Where they come.
#[derive(Copy, Clone, Debug, Default)]
pub(super) struct Force {
    /// At every so many places a set-back may go to; 0: none.
    pub(super) every: u64,
    /// At one place in 64, chosen by this seed; 0: none.
    pub(super) random: u64,
    /// Home at every so many steps' ends; 0: never.
    pub(super) home: u64,
    /// At home for so many steps more each time, whatever there is to do; 0: none. What the counts must show.
    pub(super) park: u64,
    places: u64,
    ends: u64,
}

impl Force {
    /// Whether the place come to now is one.
    pub(super) fn here(&mut self) -> bool {
        self.places += 1;
        let mut hit = self.every != 0 && self.places.is_multiple_of(self.every);
        if self.random != 0 {
            // xorshift64
            self.random ^= self.random << 13;
            self.random ^= self.random >> 7;
            self.random ^= self.random << 17;
            hit |= self.random >> 58 == 0;
        }
        hit
    }

    /// Whether the step ended now is one to go home at.
    pub(super) fn home(&mut self) -> bool {
        self.ends += 1;
        self.home != 0 && self.ends.is_multiple_of(self.home)
    }
}
