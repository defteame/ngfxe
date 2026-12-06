// SPDX-License-Identifier: MPL-2.0

//! The drivers' random source: SplitMix64 over a caller-given seed (no host entropy, no global state), and the
//! edge-biased value generators every driver draws from.

use crate::model::alu;
use crate::shared::mix;

/// SplitMix64 (Steele, Lea, Flood 2014): a 64-bit state stepped by a Weyl constant and mixed.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// A generator seeded with `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }

    /// A value in `0..n` (`n` > 0), by the multiply-shift reduction.
    pub fn below(&mut self, n: u64) -> u64 {
        debug_assert!(n > 0);
        ((u128::from(self.next_u64()) * u128::from(n)) >> 64) as u64
    }

    /// True with probability `num / den`.
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }

    /// One element of `xs` (non-empty).
    pub fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }

    /// `width` random bits.
    pub fn bits(&mut self, width: u32) -> u64 {
        if width >= 64 {
            self.next_u64()
        } else {
            self.next_u64() & ((1u64 << width) - 1)
        }
    }

    /// A 16-bit value, half the time one of the edges ([`EDGE16`]).
    pub fn u16_edge(&mut self) -> u16 {
        if self.chance(1, 2) {
            self.pick(&EDGE16)
        } else {
            self.bits(16) as u16
        }
    }

    /// A 40-bit accumulator value: an edge ([`EDGE40`]), a sign-extended 32-bit value, a sign-extended 16-bit value
    /// placed high or low, or 40 random bits.
    pub fn ac_edge(&mut self) -> u64 {
        match self.below(8) {
            0..=2 => self.pick(&EDGE40),
            3 | 4 => sext(self.bits(32), 32),
            5 => sext(u64::from(self.u16_edge()) << 16, 32),
            6 => sext(u64::from(self.u16_edge()), 16),
            _ => self.bits(40),
        }
    }

    /// A field value of `width` bits: 0, all ones, 1, the sign boundary, or random.
    pub fn field(&mut self, width: u8) -> u32 {
        let w = u32::from(width);
        let max = if w >= 32 { u32::MAX } else { (1u32 << w) - 1 };
        match self.below(8) {
            0 => 0,
            1 => max,
            2 => 1 & max,
            3 if w > 1 => 1 << (w - 1),
            4 if w > 1 => (1 << (w - 1)) - 1,
            _ => self.bits(w) as u32,
        }
    }
}

/// A case's seed from the run's seed and the case's coordinates, so every case replays alone.
#[must_use]
pub fn case_seed(seed: u64, parts: &[u64]) -> u64 {
    parts.iter().fold(mix(seed ^ 0xD17E_5EED), |acc, p| {
        mix(acc ^ p.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    })
}

/// `v`'s low `width` bits sign-extended to 40 bits.
#[must_use]
pub fn sext(v: u64, width: u32) -> u64 {
    alu::sx(v, width) as u64 & alu::MASK40
}

/// 16-bit edges: zero, one, the sign boundary on both sides, all ones, the byte boundaries.
pub const EDGE16: [u16; 14] = [
    0x0000, 0x0001, 0x0002, 0x7FFF, 0x8000, 0x8001, 0xFFFF, 0xFFFE, 0x00FF, 0x0100, 0xFF00, 0x4000, 0xC000, 0x0080,
];

/// 40-bit accumulator edges: the 32- and 40-bit saturation values and their neighbours, the guard-bit boundaries,
/// the rounding half (8000h), and the dual-16 boundaries.
pub const EDGE40: [u64; 18] = [
    0x00_0000_0000,
    0x00_0000_0001,
    0xFF_FFFF_FFFF,
    0x00_7FFF_FFFF,
    0xFF_8000_0000,
    0x00_8000_0000,
    0xFF_7FFF_FFFF,
    0x7F_FFFF_FFFF,
    0x80_0000_0000,
    0x00_FFFF_FFFF,
    0x01_0000_0000,
    0x00_0000_8000,
    0x00_7FFF_8000,
    0x00_0001_8000,
    0xFF_FFFF_8000,
    0x00_0000_7FFF,
    0x00_7FFF_7FFF,
    0x00_8000_8000,
];
