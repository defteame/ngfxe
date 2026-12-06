// SPDX-License-Identifier: MPL-2.0

//! The image's own header: its layout facts, at the fixed offsets of its image platform.
//!
//! | Platform | Field | Where | Evidence |
//! |---|---|---|---|
//! | DCT-4 | the entry branch's target | the big-endian ARM `B` at `+0x100` | `ngfxe_fw_mcu::entry` \[C:fw\] |
//! | DCT-4 | the inclusive last MCU byte | `+0xFC`, kept when it lies inside the image | `ngfxe_fw_mcu::span` \[C:fw\] |
//! | DCT-4 | the language-pack window's base | `+0x8C`, kept unless all ones | `ngfxe_fw_mcu::header` \[C:fw\] |
//! | TIKU, WD2 | the window, the entry word, the last MCU byte, the handlers | `ngfxe_fw_mcu::tiku::header`'s fixed offsets (little-endian) | \[C:fw\] |
//!
//! Nothing below the header's layout fields is read: the per-unit hole of a DCT-4 header (`+0x2C…+0x64`) is never in
//! a flash file and is not looked at.

use ngfxe_fw_mcu::entry::{EntryRule, entry_decode};
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::tiku::header as tiku_header;

use super::Image;
use crate::record::{HeaderFacts, Platform};

fn dct4(img: &Image<'_>) -> HeaderFacts {
    let mut h = HeaderFacts {
        entry: entry_decode(img.bytes, img.base, EntryRule::DCT4).ok(),
        ..HeaderFacts::default()
    };
    if let Some(m) = McuHeader::parse(img.bytes) {
        let len = u32::try_from(img.bytes.len()).unwrap_or(u32::MAX);
        if m.end_pointer.checked_sub(img.base).is_some_and(|o| o < len) {
            h.end = Some(m.end_pointer);
        }
        if m.ppm_base() != u32::MAX {
            h.ppm_base = Some(m.ppm_base());
        }
    }
    h
}

fn little(img: &Image<'_>) -> HeaderFacts {
    let h = tiku_header::parse(img.bytes);
    HeaderFacts {
        window: h.window,
        entry: h.entry,
        end: h.end,
        reset_zero: h.reset_zero,
        handlers: h.handlers,
        ..HeaderFacts::default()
    }
}

/// The header facts of `img`.
#[must_use]
pub fn read(img: &Image<'_>) -> HeaderFacts {
    match img.platform {
        Platform::Dct4 => dct4(img),
        Platform::Tiku | Platform::Wd2 => little(img),
        _ => HeaderFacts::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::read;
    use crate::probe::Image;
    use crate::record::Platform;

    #[test]
    fn a_dct4_header_gives_entry_end_and_window_base() {
        let mut b = vec![0u8; 0x400];
        b[0x100..0x104].copy_from_slice(&0xEA00_003Eu32.to_be_bytes()); // B +0xF8 from 0x01000108
        b[0xFC..0x100].copy_from_slice(&0x0100_03FFu32.to_be_bytes());
        b[0x8C..0x90].copy_from_slice(&0x0180_0000u32.to_be_bytes());
        let h = read(&Image::new(&b, Platform::Dct4));
        assert_eq!(h.entry, Some(0x0100_0200));
        assert_eq!(h.end, Some(0x0100_03FF));
        assert_eq!(h.ppm_base, Some(0x0180_0000));
        // an end pointer outside the image and an all-ones window base are not facts
        b[0xFC..0x100].copy_from_slice(&0x0299_C6B2u32.to_be_bytes());
        b[0x8C..0x90].copy_from_slice(&u32::MAX.to_be_bytes());
        let h = read(&Image::new(&b, Platform::Dct4));
        assert_eq!((h.end, h.ppm_base), (None, None));
    }

    #[test]
    fn a_tiku_header_gives_the_window_the_entry_and_the_handlers() {
        let mut b = vec![0u8; 0x400];
        for i in 1..8usize {
            b[i * 4..i * 4 + 4].copy_from_slice(&0xE59F_F018u32.to_le_bytes());
            b[0x20 + i * 4..0x24 + i * 4].copy_from_slice(&(0xA000u32 + i as u32).to_le_bytes());
        }
        b[0x174..0x178].copy_from_slice(&0x200u32.to_le_bytes());
        b[0x178..0x17C].copy_from_slice(&0x0093_FFFCu32.to_le_bytes());
        b[0x1E0..0x1E4].copy_from_slice(&0x200u32.to_le_bytes());
        b[0x1FC..0x200].copy_from_slice(&u32::MAX.to_le_bytes());
        let h = read(&Image::new(&b, Platform::Tiku));
        assert_eq!(h.window, Some([0x200, 0x0093_FFFC]));
        assert_eq!((h.entry, h.end, h.reset_zero), (Some(0x200), None, Some(true)));
        assert_eq!(h.handlers.len(), 8);
        assert_eq!((h.handlers[0], h.handlers[7]), (0, 0xA007));
    }

    #[test]
    fn a_wd2_vector_table_of_branches_gives_its_targets() {
        let mut b = vec![0u8; 0x400];
        b[0..4].copy_from_slice(&0xEA00_00BEu32.to_le_bytes()); // B 0x300
        b[0x174..0x178].copy_from_slice(&0xA000u32.to_le_bytes());
        b[0x178..0x17C].copy_from_slice(&0x0029_5000u32.to_le_bytes());
        let h = read(&Image::new(&b, Platform::Wd2));
        assert_eq!(h.window, Some([0xA000, 0x0029_5000]));
        assert_eq!((h.reset_zero, h.handlers.first().copied()), (Some(false), Some(0x300)));
        assert_eq!(h.entry, None);
    }
}
