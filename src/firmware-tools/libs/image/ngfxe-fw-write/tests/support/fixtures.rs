// SPDX-License-Identifier: MPL-2.0

//! The laying's synthetic fixtures, built in code (no firmware byte): an 8 KiB MCU image with the header's end pointer,
//! the entry `B` and an identity block, a flat PMM and PPM windows. Each is a byte pattern that is never `0xFF`, so an
//! erased cell can never pass for a laid one.

#![allow(unreachable_pub, reason = "test support: `lay.rs` includes it as a module")]

use ngfxe_fw_write::lay::DieBoard;
use ngfxe_fw_write::layout::Nor;

/// The flash base.
pub const BASE: u32 = 0x0100_0000;
/// The synthetic MCU image's size.
pub const MCU_SIZE: usize = 0x2000;
/// The synthetic flat PMM's size.
pub const PMM_SIZE: usize = 0x1800;
/// The runner's default `--pmm` base.
pub const PMM_BASE: u32 = 0x01A0_0000;
/// The PPM window's base.
pub const PPM_BASE: u32 = 0x0180_0000;
/// The window's size.
pub const PPM_WIN: usize = 0x20_0000;
/// A "language pack" ...
pub const PPMA_SIZE: usize = 0x3000;
/// ... and a shorter one replacing it.
pub const PPMB_SIZE: usize = 0x1000;
/// The die's size.
pub const DIE_SIZE: usize = 0x0100_0000;
/// Where the identity block goes (the kit's `synth::mcu::IDENT_AT`).
pub const IDENT_OFF: usize = ngfxe_testkit::synth::mcu::IDENT_AT;
/// The identity block the runner resolves the machine from, with its terminating NUL.
pub const IDENT: &[u8] = b"V t0.01\n23-09-26\nRH-20\n(test)\0";

/// The board the identity block pairs with (section 0: `machine   board rh20-0901 + ...`).
pub const BOARD: DieBoard<'static> = DieBoard {
    id: "rh20-0901",
    nor: Nor {
        base: BASE,
        size: DIE_SIZE as u32,
    },
};

/// `pat(i, salt)`: `((i * 131) + salt) % 0xFF`.
pub fn pat(i: usize, salt: u32) -> u8 {
    let i = u32::try_from(i).expect("an index below 4 GiB");
    u8::try_from(i.wrapping_mul(131).wrapping_add(salt) % 0xFF).expect("below 0xFF")
}

/// `n` bytes of the pattern `salt`.
pub fn pattern(n: usize, salt: u32) -> Vec<u8> {
    (0..n).map(|i| pat(i, salt)).collect()
}

/// The synthetic MCU image of `len` bytes: the pattern 7, in the shape the machine reads (the test kit's
/// `synth::mcu::stamp`: the end pointer at `+0xFC`, the inclusive last byte; the entry `B` at `+0x100`,
/// `0x01000108 + (0x0003BE << 2) = 0x01001000`; the identity block at `+0x1800` when asked).
pub fn mcu_image(len: usize, with_ident: bool) -> Vec<u8> {
    let mut img = pattern(len, 7);
    let text = std::str::from_utf8(&IDENT[..IDENT.len() - 1]).expect("an ASCII identity block");
    let idents: &[&str] = if with_ident { &[text] } else { &[] };
    ngfxe_testkit::synth::mcu::stamp(&mut img, idents);
    img
}

/// A window image: `PPM\0`, then the pattern `salt` indexed from the file's start.
pub fn ppm_image(n: usize, salt: u32) -> Vec<u8> {
    let mut b = pattern(n, salt);
    b[..4].copy_from_slice(b"PPM\0");
    b
}

/// `die[off..off + len]` is the pattern `salt` from index `from`.
pub fn is_pattern_from(die: &[u8], off: usize, len: usize, salt: u32, from: usize) -> bool {
    (0..len).all(|i| die[off + i] == pat(from + i, salt))
}

/// `die[off..off + len]` is erased.
pub fn is_erased(die: &[u8], off: usize, len: usize) -> bool {
    die[off..off + len].iter().all(|&b| b == 0xFF)
}
