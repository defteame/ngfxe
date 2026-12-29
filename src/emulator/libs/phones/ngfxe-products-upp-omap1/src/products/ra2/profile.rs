// SPDX-License-Identifier: MPL-2.0

//! The 9500's product profile, which the factory makes for a die laid without a product file: the file Nokia's package
//! names for the reference variant, with the keyboard of the phone that is drawn.
//!
//! **Where it is kept** \[C\]: the modem's PM record 4, as the 5140's: sub 0 the default set's number (1 byte), sub 1
//! the items packed in three words (12 bytes), sub 2 eleven words more (44 bytes). The accessor (`0x011C5848`) reads
//! item *n* from a field of one of the three words ([`FIELDS`]: items 0 to 28). At its start the modem reads the three
//! subs (`0x011C5610`); if any is missing it writes a default set instead (`0x011C57FC` with number 1: the first of
//! the image's ten, at `0x0123EB50`). So all three subs are laid.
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

use ngfxe_desc::{MadePayload, MadeRecord};

/// PM record 4, the product profile.
pub(super) const RECORD: u16 = 4;

/// Sub 0: the default set's number, 1, as the modem writes it where there is no profile \[C\].
pub(super) static NUMBER: [u8; 1] = [1];

/// The image's first default set, sub 1's three words (`0x0123EB50`) \[C:fw\].
pub(super) const DEFAULT: [u32; 3] = [0xF8D0_0500, 0x2E00_0000, 0x0000_0000];

/// Where the profile's accessor (`0x011C5848`) reads each item, by item: (word, lowest bit, width) \[C: its switch's
/// 29 cases, each a load of one word and its shifts\].
pub(super) const FIELDS: [(usize, u32, u32); 29] = [
    (0, 27, 5), // 0
    (0, 26, 1),
    (0, 21, 5),
    (0, 20, 1),
    (0, 19, 1),
    (0, 18, 1), // 5
    (0, 17, 1),
    (0, 16, 1),
    (0, 15, 1),
    (0, 14, 1),
    (0, 13, 1), // 10
    (0, 12, 1),
    (0, 11, 1),
    (0, 10, 1),
    (0, 9, 1),
    (0, 8, 1), // 15
    (0, 0, 8),
    (1, 31, 1),
    (1, 30, 1),
    (1, 29, 1),
    (1, 28, 1), // 20
    (1, 27, 1),
    (1, 26, 1),
    (1, 25, 1),
    (1, 23, 2),
    (1, 15, 8), // 25
    (1, 7, 8),  // the keyboard
    (2, 24, 8),
    (2, 23, 1),
];

/// `RA2nxxxx.P01.pp`, the profile of product code 0516733: its items 0 to 27 \[C:fw\].
pub(super) const P01: [u32; 28] = [
    31, 0, 6, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 1, 1, 0, 1, 1, 1,
];

/// The keyboard: its item, and the number of the one whose signs the drawn phone's keys carry.
pub(super) const KEYBOARD: (usize, u32) = (26, 10);

/// `words` with `value` written into the field of `item` ([`FIELDS`]).
const fn with_item(mut words: [u32; 3], item: usize, value: u32) -> [u32; 3] {
    let (w, lo, width) = FIELDS[item];
    let mask = ((1u32 << width) - 1) << lo;
    words[w] = (words[w] & !mask) | ((value << lo) & mask);
    words
}

/// The default set's words with [`P01`]'s items and the drawn phone's [`KEYBOARD`].
const fn laid() -> [u32; 3] {
    let mut words = DEFAULT;
    let mut item = 0;
    while item < P01.len() {
        words = with_item(words, item, P01[item]);
        item += 1;
    }
    with_item(words, KEYBOARD.0, KEYBOARD.1)
}

/// Three words as the record holds them, big-endian.
const fn be_bytes(words: [u32; 3]) -> [u8; 12] {
    let mut out = [0u8; 12];
    let mut i = 0;
    while i < out.len() {
        out[i] = words[i / 4].to_be_bytes()[i % 4];
        i += 1;
    }
    out
}

/// Sub 1: `F8D00500 0E008500 01000000`.
pub(super) static ITEMS: [u8; 12] = be_bytes(laid());

/// Sub 2: the default set's other eleven words \[C:fw\].
pub(super) static REST: [u8; 44] = [
    0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// The three subs of record 4.
pub(super) static PROFILE: [MadeRecord; 3] = [
    MadeRecord {
        id: RECORD,
        sub: 0,
        payload: MadePayload::Bytes(&NUMBER),
    },
    MadeRecord {
        id: RECORD,
        sub: 1,
        payload: MadePayload::Bytes(&ITEMS),
    },
    MadeRecord {
        id: RECORD,
        sub: 2,
        payload: MadePayload::Bytes(&REST),
    },
];

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    /// Item `n` of three words, as the accessor reads it.
    fn item(words: [u32; 3], n: usize) -> u32 {
        let (w, lo, width) = FIELDS[n];
        (words[w] >> lo) & ((1u32 << width) - 1)
    }

    /// No two items' fields overlap, and each lies inside its word.
    #[test]
    fn the_fields_do_not_overlap() {
        let mut seen = [0u32; 3];
        for (n, &(w, lo, width)) in FIELDS.iter().enumerate() {
            assert!(lo + width <= 32, "item {n} leaves its word");
            let mask = ((1u32 << width) - 1) << lo;
            assert_eq!(seen[w] & mask, 0, "item {n} overlaps");
            seen[w] |= mask;
        }
    }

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
        let away: Vec<usize> = (0..FIELDS.len())
            .filter(|&n| item(words, n) != item(DEFAULT, n))
            .collect();
        assert_eq!(away, [19, 25, 26, 27]);
        assert_eq!(
            PROFILE.map(|r| (r.id, r.sub, r.len())),
            [(4, 0, 1), (4, 1, 12), (4, 2, 44)]
        );
    }
}
