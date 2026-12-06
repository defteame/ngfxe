// SPDX-License-Identifier: MPL-2.0

//! The identity block of a TIKU image: `V <version>`, the build date and the designator field, each on its line, as
//! every DCT-4 image carries it ([`crate::ident`]). That module's own grammar reads it first and takes the TIKU builds
//! whose field is a designator (`NHM-1`, `RM-82`) \[C:fw\]. Seven product types spell the field as their flash files
//! are named instead (`RH12_28_-` on every build of the 6230's, `RM47_-48`, `RM111_-`), which that grammar refuses (it
//! is held to its goldens rule for rule), so a second reading follows it here: that module's loose reading under
//! [`LooseRule::TIKU`] (the library census's identity of 72 TIKU MCU images, the field against the designators it names
//! \[C:fw\]):
//!
//! - the block: `V `, a version of letters, digits and dots with a dot and a digit in it, padding spaces, a line end;
//!   the date (`DD-MM-YY`, `DD-MM-YYYY`, `D-Mon-YY` or `DD-Mon-YY`), a line end; the field, a line end;
//! - the field ([`designators`]): its first segment the series' letters and the product's number (`RH12`), then `_` and
//!   `-` separating segments, each of digits another product of the series (`28`) or none; two to three capitals, at
//!   most sixteen characters;
//! - the products it names: each segment's number after the series' letters and a hyphen (`RH-12`, `RH-28`), in the
//!   field's order; the block's designator is the first (the product the image's own flash files are named for first).
//!
//! An image whose blocks name two products under the first reading is refused as [`crate::ident`] refuses it; the
//! second reading takes the first block it finds.
//!
//! This is the emulator's reading (its session opens a TIKU image by it). The library census reads the same block by a
//! rule of its own (`ngfxe-fw-census`'s identity probe): the loose reading under [`LooseRule::WIDE`] (dotted dates too,
//! `/` and `+` in the field), the field kept as spelled and its products named by the knowledge base's designator
//! grammar, which joins a bare number to the designator before it only when one of `/ _ + , &` alone stands between
//! them. So `RM47_-48` names RM-47 there, and RM-47 and RM-48 here ([`designators`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::ident::{FwIdent, IdentError, LooseRule, identify as dct4_identify, loose_blocks};

/// The longest designator field the second reading takes.
const FIELD_MAX: usize = LooseRule::TIKU.field_len.1;

/// The identity of the TIKU image `image` loaded at `base`: the DCT-4 grammar's, else the block whose
/// field is spelled as the flash files are named, its `product` the first designator the field names.
///
/// # Errors
/// [`IdentError::TwoProducts`] as the DCT-4 grammar finds it; [`IdentError::NotFound`] when neither reading finds a
/// block.
pub fn identify(image: &[u8], base: u32) -> Result<FwIdent, IdentError> {
    match dct4_identify(image, base) {
        Err(IdentError::NotFound) => compound(image, base).ok_or(IdentError::NotFound),
        other => other,
    }
}

/// The products a designator field spelled as the flash files are named names, in its order; empty for a field that is
/// not so spelled.
#[must_use]
pub fn designators(field: &str) -> Vec<String> {
    if field.is_empty() || field.len() > FIELD_MAX {
        return Vec::new();
    }
    let mut segments = field.split(['_', '-']);
    let Some(first) = segments.next() else {
        return Vec::new();
    };
    let letters = first.bytes().take_while(u8::is_ascii_uppercase).count();
    let (series, number) = first.split_at(letters);
    if !(2..=3).contains(&letters) || !digits(number) {
        return Vec::new();
    }
    let mut out = alloc::vec![format!("{series}-{number}")];
    for s in segments {
        if s.is_empty() {
            continue;
        }
        if !digits(s) {
            return Vec::new();
        }
        let d = format!("{series}-{s}");
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// Whether `s` is one to four digits.
fn digits(s: &str) -> bool {
    (1..=4).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit())
}

/// The first block of `image` whose field is spelled as the flash files are named: the loose reading
/// under [`LooseRule::TIKU`], its designator the first the field names.
fn compound(image: &[u8], base: u32) -> Option<FwIdent> {
    let block = loose_blocks(image, base, &LooseRule::TIKU, |f| !designators(f).is_empty()).next()?;
    let product = designators(&block.field).into_iter().next()?;
    Some(FwIdent {
        va: block.va,
        version: block.version,
        date: block.date,
        product,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(text: &[u8]) -> Vec<u8> {
        let mut b = alloc::vec![0u8; 0x200];
        b.extend_from_slice(text);
        b.extend_from_slice(&[0u8; 64]);
        b
    }

    /// Each shape of compound field the census read (`RH12_28_-`, `RM47_-48`, `RM8_-9`, `RM111_-`, `RM13_-`) names the
    /// designators its spelling gives \[C:fw\] -- here in made-up series, so no product is named; a designator is not
    /// one.
    #[test]
    fn a_field_spelled_as_the_flash_files_names_its_products() {
        for (field, want) in [
            ("XY12_34_-", &["XY-12", "XY-34"][..]),
            ("XY47_-48", &["XY-47", "XY-48"]),
            ("XY8_-9", &["XY-8", "XY-9"]),
            ("XYZ111_-", &["XYZ-111"]),
            ("XY13_-", &["XY-13"]),
        ] {
            assert_eq!(designators(field), want, "{field}");
        }
        for not in ["", "xy12_34_-", "X12_-", "XY_12", "XY12_3a_-", "XY12_34_56_78_90_-"] {
            assert!(designators(not).is_empty(), "{not}");
        }
    }

    /// A block with a compound field is read by the second reading, its designator the first the field names; a
    /// designator field is the DCT-4 grammar's; ciphertext-like bytes carry none.
    #[test]
    fn the_block_is_read_by_either_reading() {
        let b = image(b"V 05.50\n07-07-05\nXY12_34_-\n(c) maker");
        let id = identify(&b, 0).unwrap();
        assert_eq!(
            (id.va, id.version.as_str(), id.date.as_str(), id.product.as_str()),
            (0x200, "05.50", "07-07-05", "XY-12")
        );
        let b = image(b"V 03.14   \n02-Apr-04\nXY8_-9\n");
        assert_eq!(identify(&b, 0x100).unwrap().product, "XY-8");
        let b = image(b"V 4.21\n10-02-05\nXY-1\n(c) maker");
        assert_eq!(identify(&b, 0).unwrap().product, "XY-1");
        assert_eq!(identify(&[0x5Au8; 0x400], 0), Err(IdentError::NotFound));
        let b = image(b"V 05.50\n07-07-05\nxy12_34_-\n");
        assert_eq!(identify(&b, 0), Err(IdentError::NotFound));
    }
}
