// SPDX-License-Identifier: MPL-2.0

//! The product profile as the family's modems keep it, which the factory makes for a die laid without a product file:
//! what a phone's own profile (`products/<slug>/profile.rs`) is packed with.
//!
//! **Where it is kept** \[C\]: PM record 4, as the 5140's: sub 0 the default set's number (1 byte), sub 1 the items
//! packed in three words (12 bytes), sub 2 eleven words more (44 bytes). At its start the modem reads the three subs;
//! if any is missing it writes a default set instead, the first of the image's ten. So all three subs are laid. The
//! accessor reads item *n* from a field of one of the three words ([`FIELDS`]).
//!
//! | | RA-2, 4.55.01 | RM-12, 2.300 |
//! |---|---|---|
//! | the accessor | `0x011C5848`, items 0 to 28 | `0x011C7F4C`, items 0 to 32 |
//! | the read of the three subs | `0x011C5610` | `0x011C7D14` |
//! | the write of a default set | `0x011C57FC` | `0x011C7F00` |
//! | the first default set | `0x0123EB50` | `0x0123B4B0` |
//!
//! The two accessors read items 0 to 28 from the same fields, and the first default sets have the same sub 2 \[C:fw\].

use ngfxe_desc::{MadePayload, MadeRecord};

/// PM record 4, the product profile.
pub const RECORD: u16 = 4;

/// Sub 0: the default set's number, 1, as the modem writes it where there is no profile \[C\].
static NUMBER: [u8; 1] = [1];

/// Where the profile's accessor reads each item, by item: (word, lowest bit, width) \[C: its switch's cases, each a
/// load of one word and its shifts\]. The RA-2's has the first 29, the RM-12's all.
pub const FIELDS: [(usize, u32, u32); 33] = [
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
    (2, 22, 1),
    (2, 21, 1), // 30
    (2, 20, 1),
    (2, 19, 1),
];

/// `words` with `value` written into the field of `item` ([`FIELDS`]).
pub const fn with_item(mut words: [u32; 3], item: usize, value: u32) -> [u32; 3] {
    let (w, lo, width) = FIELDS[item];
    let mask = ((1u32 << width) - 1) << lo;
    words[w] = (words[w] & !mask) | ((value << lo) & mask);
    words
}

/// `words` with each of `items` (item, value) written into its field.
pub const fn with_items(mut words: [u32; 3], items: &[(usize, u32)]) -> [u32; 3] {
    let mut i = 0;
    while i < items.len() {
        words = with_item(words, items[i].0, items[i].1);
        i += 1;
    }
    words
}

/// Three words as the record holds them, big-endian.
pub const fn be_bytes(words: [u32; 3]) -> [u8; 12] {
    let mut out = [0u8; 12];
    let mut i = 0;
    while i < out.len() {
        out[i] = words[i / 4].to_be_bytes()[i % 4];
        i += 1;
    }
    out
}

/// Sub 2: the first default set's other eleven words \[C:fw\].
static REST: [u8; 44] = [
    0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// The three subs of record 4 with `items` as sub 1.
pub const fn records(items: &'static [u8; 12]) -> [MadeRecord; 3] {
    [record(0, &NUMBER), record(1, items), record(2, &REST)]
}

/// One sub of record 4.
const fn record(sub: u16, bytes: &'static [u8]) -> MadeRecord {
    MadeRecord {
        id: RECORD,
        sub,
        payload: MadePayload::Bytes(bytes),
    }
}

/// Item `n` of three words, as the accessor reads it.
#[cfg(test)]
pub(crate) fn item(words: [u32; 3], n: usize) -> u32 {
    let (w, lo, width) = FIELDS[n];
    (words[w] >> lo) & ((1u32 << width) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The record's three subs have the lengths the modem reads.
    #[test]
    fn the_record_has_its_three_subs() {
        static ITEMS: [u8; 12] = [0; 12];
        assert_eq!(
            records(&ITEMS).map(|r| (r.id, r.sub, r.len())),
            [(4, 0, 1), (4, 1, 12), (4, 2, 44)]
        );
    }
}
