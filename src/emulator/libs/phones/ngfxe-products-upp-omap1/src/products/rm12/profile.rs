// SPDX-License-Identifier: MPL-2.0

//! The 7710's product profile, which the factory makes for a die laid without a product file: the default one of the
//! package the phone is made from, whole. How the modem keeps it: [`crate::profile`].
//!
//! **Which file** \[C:fw\]: the 5.1 EMEA package has four profiles. Seven of its 66 product codes name one of the other
//! three (a second line, CPHS, Brazil). The other 59, the reference variant's 0630809 among them, name none; their
//! files hold the line `UseDefaultProductProfile=Yes`, but as a comment. What is laid is
//! `rm12pr410002.300_default.pp`, the default by its name \[D\].
//!
//! **What it changes**: one item. The modem's first default set, which it writes where there is no profile, has every
//! item of the file but 6, which is 1 there and 0 in the file \[C:fw\]. Nokia's dictionary for the 9500 calls it "CSP",
//! supported or not: the customer service profile, a file a SIM card may have and ngfxe's own does not. Language,
//! keyboard and keypad (25 to 27), the three the engine's `Custom.ldd` asks the modem for, are 0 in both \[C:fw\].

use ngfxe_desc::MadeRecord;

use crate::profile;

/// The image's first default set, sub 1's three words (`0x0123B4B0`) \[C:fw\].
pub(super) const DEFAULT: [u32; 3] = [0xF8D2_0500, 0x2E00_0000, 0x00D0_0000];

/// `rm12pr410002.300_default.pp`: its 24 items \[C:fw\].
pub(super) const FILE: [(usize, u32); 24] = [
    (0, 31),
    (1, 0),
    (2, 6),
    (3, 1),
    (4, 0),
    (6, 0),
    (11, 0),
    (13, 1),
    (14, 0),
    (15, 1),
    (16, 0),
    (17, 0),
    (19, 1),
    (20, 0),
    (21, 1),
    (22, 1),
    (23, 1),
    (25, 0),
    (26, 0),
    (27, 0),
    (28, 1),
    (29, 1),
    (30, 0),
    (31, 1),
];

/// Sub 1: `F8D00500 2E000000 00D00000`.
pub(super) static ITEMS: [u8; 12] = profile::be_bytes(profile::with_items(DEFAULT, &FILE));

/// The three subs of record 4.
pub(super) static PROFILE: [MadeRecord; 3] = profile::records(&ITEMS);

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    /// The fields are read right (the default has all of the file's items but one), and the file changes that one.
    #[test]
    fn the_file_differs_from_the_default_in_one_item() {
        let laid = profile::with_items(DEFAULT, &FILE);
        assert_eq!(laid, [0xF8D0_0500, 0x2E00_0000, 0x00D0_0000]);
        for (n, value) in FILE {
            assert_eq!(profile::item(laid, n), value, "item {n}");
        }
        let away: Vec<usize> = (0..profile::FIELDS.len())
            .filter(|&n| profile::item(laid, n) != profile::item(DEFAULT, n))
            .collect();
        assert_eq!(away, [6]);
    }
}
