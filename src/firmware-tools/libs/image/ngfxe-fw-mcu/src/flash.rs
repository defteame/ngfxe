// SPDX-License-Identifier: MPL-2.0

//! Whether a DCT-4 image knows a flash part: a row of its flash driver's table of parts.
//!
//! The start-up reads the fitted NOR's JEDEC ids and looks them up in a table of the parts the build supports; a part it
//! does not list fails an assertion (`hw_conf.c`) \[C:run: the 1100's 3.44 and the 2300's 3.55 on 0020/8823\], and a WD2
//! core hangs before its kernel \[C:run: the 6600's 4.09.1 on 0001/277E\]. The rows have one size and begin with the
//! manufacturer id and the device id as two halfwords in the image's byte order \[C:fw\]. A build lists the parts of its
//! time, so a phone's first versions can lack a part that later units were fitted with.
//!
//! The rule: the pair asked for stands in a run of at least [`MIN_ROWS`] rows at one stride of 16 to 64 bytes, each row
//! begun by one of six makers' ids and a device id of the era's families. Two rows are enough where each
//! takes any extended id, `0xFFFF` in its third halfword (the 2300's 3.42 lists two parts \[C:fw\]).

use ngfxe_bytes::endian::{be_u16, le_u16};

/// JEDEC manufacturer ids of the parts such tables list: AMD/Spansion, Fujitsu, ST, Intel, Toshiba, Samsung
/// \[C:doc, JEDEC JEP106\].
const MAKERS: [u16; 6] = [0x01, 0x04, 0x20, 0x89, 0x98, 0xEC];
/// The rows a table needs.
pub const MIN_ROWS: usize = 4;
/// The rows a table needs when each takes any extended id.
const MIN_ANY: usize = 2;
/// The most rows counted of one table.
const MAX_ROWS: usize = 32;

/// The byte order of an image's halfwords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// The ARM7 cores' (UPP).
    Big,
    /// The ARM9 cores' (TIKU, WD2).
    Little,
}

/// Whether `d` is a device id of the families the tables list: AMD's `22xx`, its extended ids' first word (`237E` to
/// `2A7E`, the last the S29NS032J's, which the 9500's and the 7710's modem software list first \[C:fw\]), and Intel's
/// and ST's `88xx`.
const fn device(d: u16) -> bool {
    matches!(d >> 8, 0x22..=0x2A | 0x88 | 0x89) && d & 0xFF != 0
}

/// Whether a row of the part `maker`/`dev` is taken for one here. A part whose row isn't can't be told to be missing from
/// an image's table.
#[must_use]
pub fn can_be_listed(maker: u16, dev: u16) -> bool {
    MAKERS.contains(&maker) && device(dev)
}

/// The part named by the two halfwords at `at`, where they can begin a row, and whether the row takes any extended id.
fn row((image, order): (&[u8], Order), at: usize) -> Option<(u16, u16, bool)> {
    let half = |by| {
        let at = at.checked_add(by)?;
        match order {
            Order::Big => be_u16(image, at),
            Order::Little => le_u16(image, at),
        }
    };
    let (maker, dev) = (half(0)?, half(2)?);
    can_be_listed(maker, dev).then_some((maker, dev, half(4) == Some(0xFFFF)))
}

/// Whether the plain image `image` lists the flash part `maker`/`dev` in a table of parts.
///
/// Every start of a phone asks it of the whole flash: the pair's four bytes are looked for as they stand, and a table
/// only around those found.
#[must_use]
pub fn lists(image: (&[u8], Order), maker: u16, dev: u16) -> bool {
    if !can_be_listed(maker, dev) {
        return false;
    }
    let ([a, b], [c, d]) = match image.1 {
        Order::Big => (maker.to_be_bytes(), dev.to_be_bytes()),
        Order::Little => (maker.to_le_bytes(), dev.to_le_bytes()),
    };
    let pair = [a, b, c, d];
    // the rows of the run through `at`, itself left out, each with any extended id where `any` asks for it
    let rows = |at: usize, stride: usize, any: bool| {
        let way = |up: bool| {
            (1..MAX_ROWS)
                .map_while(|n| {
                    let by = stride.checked_mul(n)?;
                    let at = if up { at.checked_add(by)? } else { at.checked_sub(by)? };
                    row(image, at).filter(|r| r.2 || !any)
                })
                .count()
        };
        way(true).saturating_add(way(false)).saturating_add(1)
    };
    let (words, _) = image.0.as_chunks::<4>();
    words.iter().enumerate().any(|(n, word)| {
        *word == pair
            && n.checked_mul(4).is_some_and(|at| {
                let any = row(image, at).is_some_and(|r| r.2);
                (16..=64)
                    .step_by(4)
                    .any(|s| rows(at, s, false) >= MIN_ROWS || any && rows(at, s, true) >= MIN_ANY)
            })
    })
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::Order::{Big, Little};
    use super::lists;

    fn table(at: usize, stride: usize, parts: &[(u16, u16)]) -> Vec<u8> {
        let mut image = vec![0u8; 0x400];
        for (n, (m, d)) in parts.iter().enumerate() {
            let o = at + n * stride;
            image[o..o + 2].copy_from_slice(&m.to_be_bytes());
            image[o + 2..o + 4].copy_from_slice(&d.to_be_bytes());
            image[o + 4..o + 8].copy_from_slice(&0xFFFF_0500u32.to_be_bytes());
        }
        image
    }

    /// The parts of a table are listed, at its stride; one that stands alone, or among pairs side by side, is not.
    #[test]
    fn a_part_is_listed_in_a_table_of_parts_alone() {
        let parts = [(0x0089, 0x8874), (0x0001, 0x257E), (0x0020, 0x88DE), (0x0001, 0x22D1)];
        let image = table(0x104, 24, &parts);
        let swapped: Vec<u8> = image.as_chunks::<2>().0.iter().flat_map(|&[a, b]| [b, a]).collect();
        for (m, d) in parts {
            assert!(lists((&image, Big), m, d), "{m:04X}/{d:04X}");
            assert!(!lists((&image, Little), m, d), "{m:04X}/{d:04X} in the other order");
            assert!(
                lists((&swapped, Little), m, d),
                "{m:04X}/{d:04X} of a little-endian image"
            );
        }
        assert!(!lists((&image, Big), 0x0020, 0x8823));
        let mut three = table(0x104, 24, &parts[..3]);
        assert!(
            lists((&three, Big), 0x0020, 0x88DE),
            "three rows, each for any extended id"
        );
        for n in 0..3 {
            three[0x108 + n * 24] = 0;
        }
        assert!(!lists((&three, Big), 0x0020, 0x88DE), "three rows");
        assert!(
            !lists((&table(0x104, 4, &parts), Big), 0x0020, 0x88DE),
            "a list of pairs"
        );
        assert!(!lists((&[], Big), 0x0020, 0x88DE));
    }

    /// The rows as the modem software of the 9500 has them, each with an extended id of its own: the board's part is
    /// listed beside the others, so the board keeps it.
    #[test]
    fn the_part_of_a_two_processor_phones_modem_is_listed() {
        let rows = [
            (0x0001, 0x247E),
            (0x0001, 0x2A7E),
            (0x0001, 0x2A7E),
            (0x0020, 0x8828),
            (0x0020, 0x8828),
            (0x0001, 0x257E),
        ];
        let mut image = table(0x160, 24, &rows);
        for (n, ext) in [0x0020u16, 0x0111, 0x011E, 0x0111, 0x011D, 0x0040].iter().enumerate() {
            image[0x164 + n * 24..0x166 + n * 24].copy_from_slice(&ext.to_be_bytes());
        }
        for (m, d) in rows {
            assert!(lists((&image, Big), m, d), "{m:04X}/{d:04X}");
        }
    }
}
