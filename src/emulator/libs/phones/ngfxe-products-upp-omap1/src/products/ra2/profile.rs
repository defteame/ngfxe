// SPDX-License-Identifier: MPL-2.0

//! The 9500's product profile, which the factory makes for a die laid without a product file: the file Nokia's package
//! names for the reference variant, with the keyboard of the phone that is drawn.
//!
//! **Where it is kept**: PM record 4, packed as [`crate::profile`] says. This modem's accessor (`0x011C5848`) reads
//! items 0 to 28. Its first default set is at `0x0123EB50` \[C:fw\].
//!
//! **What is laid** \[C:fw\]: sub 1 is the default set's three words with the 28 items of `RA2nxxxx.P01.pp`, which the
//! file of product code 0516733 names (`ProductProfileFile`) and Phoenix writes as one of the code's settings. They
//! differ from the default in four: 19 is 0, and 25, 26 and 27 have a value where the default has 0. Item 28, which the
//! file does not name, stays the default's, as do subs 0 and 2.
//!
//! **What the items are**: the file does not say. Items 25 to 27 hold numbers as Symbian counts its languages: the
//! package's German profiles have 3, its French ones 2, its Russian ones 16. The engine's `Custom.ldd` asks the modem
//! for the profile (resource `0x1B`, message 3) and takes 25 and 26 from the answer; 26 is the keyboard, by which the
//! keys' signs are chosen \[C:fw\].
//!
//! **The one item that is not the file's** is the keyboard ([`KEYBOARD`]). 0516733 has 1, the British one, whose signs
//! stand on other keys than on the phone in the picture. That phone's keys carry the signs of keyboard 10, which the
//! package's profile `RA2nxxxx.P20.pp` has: with it, each key types what is drawn on it.

use ngfxe_desc::MadeRecord;

use crate::profile;

/// The image's first default set, sub 1's three words (`0x0123EB50`) \[C:fw\].
pub(super) const DEFAULT: [u32; 3] = [0xF8D0_0500, 0x2E00_0000, 0x0000_0000];

/// `RA2nxxxx.P01.pp`, the profile of product code 0516733: its items 0 to 27 \[C:fw\].
pub(super) const P01: [u32; 28] = [
    31, 0, 6, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 1, 1, 0, 1, 1, 1,
];

/// The keyboard: its item, and the number of the one whose signs the drawn phone's keys carry.
pub(super) const KEYBOARD: (usize, u32) = (26, 10);

/// The default set's words with [`P01`]'s items and the drawn phone's [`KEYBOARD`].
const fn laid() -> [u32; 3] {
    let mut words = DEFAULT;
    let mut item = 0;
    while item < P01.len() {
        words = profile::with_item(words, item, P01[item]);
        item += 1;
    }
    profile::with_item(words, KEYBOARD.0, KEYBOARD.1)
}

/// Sub 1: `F8D00500 0E008500 01000000`.
pub(super) static ITEMS: [u8; 12] = profile::be_bytes(laid());

/// The three subs of record 4.
pub(super) static PROFILE: [MadeRecord; 3] = profile::records(&ITEMS);

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::profile::item;

    /// The default has its items where the profile's file has them (0, 2 and 3: 31, 6 and 1), so the fields are read
    /// right; what is laid is the file's items and the drawn phone's keyboard, four away from the default.
    #[test]
    fn the_profile_is_the_file_s_with_the_drawn_keyboard() {
        assert_eq!([0, 2, 3].map(|n| item(DEFAULT, n)), [31, 6, 1]);
        let words = laid();
        assert_eq!(words, [0xF8D0_0500, 0x0E00_8500, 0x0100_0000]);
        for (n, &value) in P01.iter().enumerate() {
            let want = if n == KEYBOARD.0 { KEYBOARD.1 } else { value };
            assert_eq!(item(words, n), want, "item {n}");
        }
        let away: Vec<usize> = (0..=28).filter(|&n| item(words, n) != item(DEFAULT, n)).collect();
        assert_eq!(away, [19, 25, 26, 27]);
    }
}
