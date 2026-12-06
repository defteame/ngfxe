// SPDX-License-Identifier: MPL-2.0

//! The synthetic trial's program, generated: no firmware byte in git — the image the session's tests and the trials
//! open on a board where no die is needed.

/// The synthetic trial's image, exactly: 744 bytes, every byte not listed `0xFF`, words big-endian.
#[must_use]
pub fn synthetic_image() -> Vec<u8> {
    let mut img = vec![0xFFu8; 744];
    let mut put = |off: usize, w: u32| img[off..off + 4].copy_from_slice(&w.to_be_bytes());
    put(0x100, 0xEA00_003E); // B 0x01000200
    let code: [u32; 35] = [
        0xE59F_0084,
        0xE3A0_1038,
        0xE581_0000,
        0xE321_F0D2,
        0xE59F_D078,
        0xE321_F0D3,
        0xE59F_D074,
        0xE59F_4074,
        0xE59F_6074,
        0xE59F_5074,
        0xE3A0_0080,
        0xE1C4_01B2,
        0xE1D6_01B6,
        0xE280_0001,
        0xE1C6_01B8,
        0xE321_F053,
        0xE1D6_01B6,
        0xE3A0_00E7,
        0xE1C5_02B0,
        0xE3A0_0020,
        0xE1C5_02B6,
        0xE59F_0048,
        0xE1C5_02B2,
        0xE3A0_0010,
        0xE1C4_03B2,
        0xEAFF_FFF5,
        0xE92D_000F,
        0xE59F_2028,
        0xE3A0_0080,
        0xE1C2_00B0,
        0xE1D2_01B8,
        0xE280_0001,
        0xE1C2_01B8,
        0xE8BD_000F,
        0xE25E_F004,
    ];
    for (i, &w) in code.iter().enumerate() {
        put(0x200 + 4 * i, w);
    }
    let literals: [u32; 7] = [
        0x0100_0268,
        0x0000_8000,
        0x0000_9000,
        0x0601_0000,
        0x0601_0100,
        0x0601_0400,
        0x0000_0232,
    ];
    for (i, &w) in literals.iter().enumerate() {
        put(0x28C + 4 * i, w);
    }
    img
}
