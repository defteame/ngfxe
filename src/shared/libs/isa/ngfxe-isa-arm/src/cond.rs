// SPDX-License-Identifier: MPL-2.0

//! Condition codes.
//!
//! [`passes`] reads the table ARMStep consults (mGBA's `arm.c` `conditionLut`): entry `c` has bit `nzcv` set
//! when condition `c` passes with flags `nzcv` (N in bit 3). `NV` (15) passes for no flags: on ARMv4T it never
//! executes, and mGBA does not decode the ARMv5 unconditional space behind it.
//!
//! Transcribes mGBA's `arm.c`'s `conditionLut`: MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau.

/// For each condition, the 16 NZCV values (N = bit 3) under which it passes.
const COND_LUT: [u16; 16] = [
    0xF0F0, // EQ
    0x0F0F, // NE
    0xCCCC, // CS
    0x3333, // CC
    0xFF00, // MI
    0x00FF, // PL
    0xAAAA, // VS
    0x5555, // VC
    0x0C0C, // HI
    0xF3F3, // LS
    0xAA55, // GE
    0x55AA, // LT
    0x0A05, // GT
    0xF5FA, // LE
    0xFFFF, // AL
    0x0000, // NV
];

/// Whether condition `cond` passes with the flags of `cpsr` (N, Z, C, V in bits 31:28).
#[must_use]
#[inline]
pub const fn passes(cond: u32, cpsr: u32) -> bool {
    (COND_LUT[(cond & 0xF) as usize] >> (cpsr >> 28)) & 1 != 0
}

/// The mnemonic suffix of a condition (`""` for AL, `"nv"` for NV), lower case.
#[must_use]
pub const fn suffix(cond: u32) -> &'static str {
    match cond & 0xF {
        0 => "eq",
        1 => "ne",
        2 => "cs",
        3 => "cc",
        4 => "mi",
        5 => "pl",
        6 => "vs",
        7 => "vc",
        8 => "hi",
        9 => "ls",
        10 => "ge",
        11 => "lt",
        12 => "gt",
        13 => "le",
        14 => "",
        _ => "nv",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table against the flag logic it encodes (isa-inlines.h `ARM_COND_*`).
    #[test]
    fn lut_matches_the_flag_logic() {
        for nzcv in 0..16u32 {
            let (n, z, c, v) = (nzcv & 8 != 0, nzcv & 4 != 0, nzcv & 2 != 0, nzcv & 1 != 0);
            let want = [
                z,
                !z,
                c,
                !c,
                n,
                !n,
                v,
                !v,
                c && !z,
                !c || z,
                n == v,
                n != v,
                !z && n == v,
                z || n != v,
                true,
                false,
            ];
            for (cond, w) in want.iter().enumerate() {
                assert_eq!(passes(cond as u32, nzcv << 28), *w, "cond {cond} nzcv {nzcv:04b}");
            }
        }
    }
}
