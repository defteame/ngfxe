// SPDX-License-Identifier: MPL-2.0

//! A DSP program's identity: its span in a DCT-4 MCU image and the digest that names it.
//!
//! The span is the DSP region as the image delimits it: from [`REGION_START`] to the byte before the MCU entry
//! (the region rule of [`super`]) \[C\]. It holds everything of the program: the vector table, the code the flash
//! executes in place, the sections the reset handler copies and their initialisation records. Unlike
//! [`Flash::of`](super::Flash::of) it does not ask the vector table's byte count to be `0x00FE`: a program whose head
//! is of another form still has its span and its identity.
//!
//! The identity is the SHA-256 of those bytes as the flash holds them. It is total (defined for every image with a
//! decodable entry), where a digest over the walker's parts alone would be undefined on every image the walker refuses;
//! two builds with one identity run one DSP program, tables included. It is a [`CodeId`], the type the census
//! (`ngfxe-fw-census`) records per slot and the phones' descriptors state.

use ngfxe_digest::{CodeId, sha256};

use super::{DspError, N_VECTORS, REGION_START, VECTOR_BYTES, VECTORS_AT};
use crate::entry::{EntryRule, entry_decode};
use crate::facts::DCT4_LINK_BASE;

/// The DSP program's flash span `[start, end)` in `image` (an MCU image or a die linked at `0x01000000`).
///
/// # Errors
/// [`DspError::NoEntry`] without a decodable MCU entry; [`DspError::Region`] when the entry leaves no room for a
/// vector table or lies past the image.
pub fn program_span(image: &[u8]) -> Result<(u32, u32), DspError> {
    let entry = entry_decode(image, DCT4_LINK_BASE, EntryRule::DCT4).map_err(|_| DspError::NoEntry)?;
    let table_end = VECTORS_AT.wrapping_add(VECTOR_BYTES.wrapping_mul(N_VECTORS as u32));
    let last = DCT4_LINK_BASE.saturating_add(u32::try_from(image.len()).unwrap_or(u32::MAX));
    if entry < table_end || entry > last {
        return Err(DspError::Region(entry));
    }
    Ok((REGION_START, entry))
}

/// The bytes of the DSP program of `image`.
///
/// # Errors
/// As [`program_span`].
fn program_bytes(image: &[u8]) -> Result<&[u8], DspError> {
    let (start, end) = program_span(image)?;
    let lo = start.wrapping_sub(DCT4_LINK_BASE) as usize;
    let hi = end.wrapping_sub(DCT4_LINK_BASE) as usize;
    image.get(lo..hi).ok_or(DspError::Region(end))
}

/// The DSP program's identity: the SHA-256 of its bytes (the span [`program_span`] gives).
///
/// # Errors
/// As [`program_span`].
pub fn code_id(image: &[u8]) -> Result<CodeId, DspError> {
    program_bytes(image).map(|b| CodeId(sha256(b)))
}

/// The identity what a host keeps of `image`'s DSP code goes by, whichever platform's image it is: a DCT-4 image's
/// program ([`code_id`]), a TIKU die's firmware, whose two DSPs have a program each
/// ([`firmware_id`](crate::tiku::dsp::firmware_id)), a WD2 die's ([`firmware_id`](crate::wd2::firmware_id)). `None` for an
/// image that is none of them.
#[must_use]
pub fn kept_id(image: &[u8]) -> Option<CodeId> {
    code_id(image)
        .ok()
        .or_else(|| crate::tiku::dsp::firmware_id(image))
        .or_else(|| crate::wd2::firmware_id(image))
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    extern crate alloc;

    use alloc::vec;
    use alloc::vec::Vec;

    use super::{code_id, kept_id, program_span};
    use crate::dsp::DspError;
    use crate::tiku::dsp::FIRMWARE_HEAD;

    /// An image whose entry branch at `+0x100` targets `0x01000000 + entry`, its DSP region filled from `seed`.
    fn image(entry: u32, len: usize, seed: u8) -> Vec<u8> {
        let mut b = vec![0u8; len];
        let off = (entry - 0x108) / 4;
        b[0x100..0x104].copy_from_slice(&(0xEA00_0000 | off).to_be_bytes());
        for (i, x) in b.iter_mut().enumerate().skip(0x104).take(entry as usize - 0x104) {
            *x = seed.wrapping_add(i as u8);
        }
        b
    }

    #[test]
    fn the_span_runs_from_the_table_to_the_entry_whatever_the_table_count() {
        let b = image(0x400, 0x800, 7);
        assert_eq!(program_span(&b), Ok((0x0100_0104, 0x0100_0400)));
        // the identity covers the region and nothing after it
        let mut later = b.clone();
        later[0x400..].fill(0x55);
        assert_eq!(code_id(&b), code_id(&later));
        // a byte of the region moves it
        let mut other = b.clone();
        other[0x3FF] ^= 1;
        assert_ne!(code_id(&b), code_id(&other));
        assert_ne!(code_id(&b), code_id(&image(0x400, 0x800, 8)));
    }

    #[test]
    fn an_image_without_an_entry_or_room_has_no_program() {
        assert_eq!(program_span(&[0u8; 0x400]), Err(DspError::NoEntry));
        let short = image(0x120, 0x400, 1);
        assert!(matches!(program_span(&short), Err(DspError::Region(0x0100_0120))));
        let past = image(0x1000, 0x400, 1);
        assert!(matches!(code_id(&past), Err(DspError::Region(_))));
        assert_eq!(kept_id(&past), None);
    }

    /// What is kept goes by a DCT-4 image's program, and by a TIKU die's firmware: the header's marks tell it, its first
    /// 64 KiB are its identity, and what the phone writes above them is not.
    #[test]
    fn what_is_kept_goes_by_the_program_or_the_firmware() {
        let b = image(0x400, 0x800, 7);
        assert_eq!(kept_id(&b), code_id(&b).ok());
        let mut die = vec![0xFFu8; FIRMWARE_HEAD + 0x1000];
        assert_eq!(kept_id(&die), None);
        die[0x100..0x104].copy_from_slice(&[0x7E, 0xAD, 0x1B, 0xB6]);
        die[0x128..0x12C].copy_from_slice(b"KaeP");
        let id = kept_id(&die);
        assert!(id.is_some());
        // the phone's own data
        die[FIRMWARE_HEAD] = 0;
        assert_eq!(kept_id(&die), id);
        // another firmware's checksum
        die[0x170] = 0;
        assert_ne!(kept_id(&die), id);
        assert_eq!(kept_id(&die[..0x200]), None);
    }

    /// A WD2 die's firmware, known by its core ROM's digest, is what is kept goes by there.
    #[test]
    fn what_is_kept_of_a_wd2_phone_goes_by_its_firmware() {
        use crate::wd2::{CORE_ENTRY, FIRMWARE_HEAD, tests::put_entry};
        let mut die = vec![0xFFu8; FIRMWARE_HEAD + 0x1000];
        // the extension's digest alone is no firmware
        put_entry(&mut die, 0, 0x5080_0000, 0x5080_0FFF, [2; 16]);
        assert_eq!(kept_id(&die), None);
        put_entry(&mut die, usize::from(CORE_ENTRY), 0x5000_9000, 0x507F_FFFF, [1; 16]);
        let id = kept_id(&die);
        assert!(id.is_some());
        die[FIRMWARE_HEAD] = 0;
        assert_eq!(kept_id(&die), id);
        put_entry(&mut die, usize::from(CORE_ENTRY), 0x5000_9000, 0x507F_FFFF, [3; 16]);
        assert_ne!(kept_id(&die), id);
        assert_eq!(kept_id(&die[..0x9000]), None);
    }
}
