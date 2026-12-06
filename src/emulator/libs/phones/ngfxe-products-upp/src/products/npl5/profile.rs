// SPDX-License-Identifier: MPL-2.0

//! The 5140's product profile, which the factory makes for a die laid without a product file: the firmware's default
//! with the items DP 18.0's `euro.pp` gives for product code 0514552, the reference variant. The phone is then set up
//! as a retail 5140 of that code and names itself a 5140 (NPL-5), not the 5140b (NPL-4) its image also serves.
//!
//! **The name sets** \[C\] (3.17): the image carries the 5140b's names ("Nokia 5140b", `NPL-4`, …) and the 5140's
//! ("Nokia 5140", `NPL-5`, …). Their accessor (`0x0147A2C8`) picks by item 15 of the product profile: 1 the 5140's
//! set; anything else, or an unread profile, the 5140b's. Gammu's identify (`0xD1`) answers the model from that set;
//! gnokii's version answer (`0x1B` `07`) is a fixed string that names NPL-5 either way.
//!
//! **Where it is kept** \[C\]: PM record 4: sub 0 the version (1 byte), sub 1 the items packed in three words (12
//! bytes), sub 2 44 bytes more. The accessor (`0x0148DCA4`) reads item *n* from a field of one of the three words
//! ([`FIELDS`]: items 0–62). At its start the phone reads the three subs (`0x0148DA6C`); if any is missing it writes its
//! default profile instead (`0x0148DC58` with version 1: the image's first default set, at `0x017A8128`), whose item 15
//! is 0; the die without this record answered NPL-4 \[C:run\]. So all three subs are laid.
//!
//! **What is laid** \[C\]: sub 1 is the default set's three words with each item of `euro.pp` (the profile product
//! code 0514552's `.ini` names, which Phoenix writes as one of the code's settings), read item by item from the
//! package. `euro.pp` holds items 0–61 and differs from the default in seven ([`EURO_A`]); item 62, which it does not
//! name, stays the default's. Subs 0 and 2 are the default set's (the profile file has no part of them). Neither the
//! firmware nor any 5140 package names what the seven items do. Item 15 is the name set's (above); the package's
//! profiles show the rest: every NPL-5 profile of the 5140's packages sets item 15 to 1 and every NPL-4 profile to 0,
//! while the other six follow the package's version and market (DP 9.0's EURO profiles, for 3.10, keep the default's
//! 11, 13, 26, 31, 40 and 57; DP 2.0's LTA profiles and every NPL-4 profile set 11 and 13 to 1 and 26 and 40 to 0 and
//! keep 31 and 57; only one NPL-4 operator profile sets 31).

use ngfxe_desc::{MadePayload, MadeRecord};

/// PM record 4, the product profile.
pub const RECORD: u16 = 4;

/// Sub 0: the profile's version, 1, as the firmware writes it with its first default set \[C:run: the die's own
/// profile read version 1\].
pub static VERSION: [u8; 1] = [1];

/// The image's first default set, sub 1's three words (`0x017A8128`; read so by the die's start) \[C, C:run\].
pub const DEFAULT: [u32; 3] = [0xF8D1_0200, 0x07FC_2848, 0x1800_9200];

/// Where the profile's accessor (`0x0148DCA4`) reads each item, by item: (word, lowest bit, width) \[C: its switch's
/// 63 cases, each a load of one word and its shifts, or a mask of bit 0\].
pub const FIELDS: [(usize, u32, u32); 63] = [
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
    (0, 1, 8), // 15: the name set
    (0, 0, 1),
    (1, 31, 1),
    (1, 30, 1),
    (1, 29, 1),
    (1, 28, 1), // 20
    (1, 27, 1),
    (1, 25, 2),
    (1, 23, 2),
    (1, 22, 1),
    (1, 21, 1), // 25
    (1, 20, 1),
    (1, 19, 1),
    (1, 18, 1),
    (1, 17, 1),
    (1, 16, 1), // 30
    (1, 15, 1),
    (1, 14, 1),
    (1, 13, 1),
    (1, 12, 1),
    (1, 11, 1), // 35
    (1, 10, 1),
    (1, 9, 1),
    (1, 8, 1),
    (1, 7, 1),
    (1, 6, 1), // 40
    (1, 5, 1),
    (1, 4, 1),
    (1, 3, 1),
    (1, 2, 1),
    (1, 1, 1), // 45
    (1, 0, 1),
    (2, 28, 4),
    (2, 27, 1),
    (2, 26, 1),
    (2, 25, 1), // 50
    (2, 24, 1),
    (2, 23, 1),
    (2, 16, 7),
    (2, 15, 1),
    (2, 14, 1), // 55
    (2, 13, 1),
    (2, 12, 1),
    (2, 11, 1),
    (2, 10, 1),
    (2, 9, 1), // 60
    (2, 8, 1),
    (2, 7, 1),
];

/// The items, as (item, value), where product code 0514552's profile (DP 18.0's `euro.pp`) differs from the default,
/// read from the package \[C\]; item 15 is the 5140's name set.
pub const EURO_A: [(usize, u32); 7] = [(11, 1), (13, 1), (15, 1), (26, 0), (31, 1), (40, 0), (57, 0)];

/// `words` with each of `items` written into its field ([`FIELDS`]).
const fn with_items(mut words: [u32; 3], items: &[(usize, u32)]) -> [u32; 3] {
    let mut i = 0;
    while i < items.len() {
        let (item, value) = items[i];
        let (w, lo, width) = FIELDS[item];
        let mask = ((1u32 << width) - 1) << lo;
        words[w] = (words[w] & !mask) | ((value << lo) & mask);
        i += 1;
    }
    words
}

/// Three words as the record holds them, big-endian.
const fn be_bytes(words: [u32; 3]) -> [u8; 12] {
    let mut out = [0u8; 12];
    let mut w = 0;
    while w < 3 {
        let b = words[w].to_be_bytes();
        let mut k = 0;
        while k < 4 {
            out[w * 4 + k] = b[k];
            k += 1;
        }
        w += 1;
    }
    out
}

/// Sub 1: the default set's words with [`EURO_A`]'s items: `F8D11602 07ECA808 18008200`.
pub static ITEMS: [u8; 12] = be_bytes(with_items(DEFAULT, &EURO_A));

/// Sub 2: the default set's other 44 bytes, as the firmware writes them with version 1 \[C\].
pub static REST: [u8; 44] = [
    0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// The three subs of record 4.
pub static PROFILE: [MadeRecord; 3] = [
    MadeRecord {
        id: RECORD,
        sub: 0,
        payload: MadePayload::Bytes(&VERSION),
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

    /// The default reads as the firmware read it at the die's start (items 0, 2, 3: 31, 6, 1; 15: 0), the laid words
    /// are the default's but the seven items, each `euro.pp`'s, and the record's three subs keep their lengths.
    #[test]
    fn the_profile_is_the_default_with_euro_a_s_items() {
        assert_eq!((item(DEFAULT, 0), item(DEFAULT, 2), item(DEFAULT, 3)), (31, 6, 1));
        assert_eq!(item(DEFAULT, 15), 0);
        let laid = with_items(DEFAULT, &EURO_A);
        assert_eq!(laid, [0xF8D1_1602, 0x07EC_A808, 0x1800_8200]);
        for n in 0..FIELDS.len() {
            let want = EURO_A
                .iter()
                .find(|(i, _)| *i == n)
                .map_or(item(DEFAULT, n), |(_, v)| *v);
            assert_eq!(item(laid, n), want, "item {n}");
        }
        assert_eq!(item(laid, 15), 1, "the 5140's name set");
        for (n, v) in EURO_A {
            assert_ne!(item(DEFAULT, n), v, "item {n} is listed but the default's");
        }
        assert_eq!(
            ITEMS,
            [0xF8, 0xD1, 0x16, 0x02, 0x07, 0xEC, 0xA8, 0x08, 0x18, 0x00, 0x82, 0x00]
        );
        assert_eq!(
            PROFILE.map(|r| (r.id, r.sub, r.len())),
            [(4, 0, 1), (4, 1, 12), (4, 2, 44)]
        );
    }
}
