// SPDX-License-Identifier: MPL-2.0

//! A small deterministic generator for synthetic fixtures: every fixture takes an explicit seed, replayable through
//! `NGFXE_TEST_SEED`. SplitMix64, `ngfxe-digest`'s: not cryptographic, not meant to be.

use ngfxe_digest::mix::SplitMix64;

/// A SplitMix64 generator.
#[derive(Clone, Debug)]
pub struct Rng(SplitMix64);

impl Rng {
    /// A generator from `seed`.
    #[must_use]
    pub const fn seeded(seed: u64) -> Self {
        Rng(SplitMix64(seed))
    }

    /// A generator from [`Rng::seed_from_env`]: `NGFXE_TEST_SEED` when set, else `default`.
    #[must_use]
    pub fn from_env(default: u64) -> Self {
        Rng::seeded(Rng::seed_from_env(default))
    }

    /// The run's generator for one test: the seed from [`Rng::seed_from_env`] (`NGFXE_TEST_SEED`, else `default`)
    /// mixed with `salt`, so that each test of a binary draws its own stream and one variable replays them all.
    #[must_use]
    pub fn salted(default: u64, salt: u64) -> Self {
        Rng::seeded(Rng::seed_from_env(default) ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    /// The seed from `NGFXE_TEST_SEED` (decimal or `0x` hex; the host's table, `ngfxe_host::roots`) when set, else
    /// `default`; print it on failure.
    #[must_use]
    pub fn seed_from_env(default: u64) -> u64 {
        ngfxe_host::roots::read_env("NGFXE_TEST_SEED")
            .and_then(|v| v.into_string().ok())
            .and_then(|s| {
                let s = s.trim();
                s.strip_prefix("0x")
                    .map_or_else(|| s.parse().ok(), |h| u64::from_str_radix(h, 16).ok())
            })
            .unwrap_or(default)
    }

    /// The next 64 bits.
    pub fn u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// The next 32 bits (the high half of the next 64).
    pub fn u32(&mut self) -> u32 {
        self.0.next_u32()
    }

    /// The next 16 bits.
    pub fn u16(&mut self) -> u16 {
        (self.u64() >> 48) as u16
    }

    /// The next byte.
    pub fn u8(&mut self) -> u8 {
        (self.u64() >> 56) as u8
    }

    /// A value in `0..n` (`n > 0`).
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.u64() % n }
    }

    /// True with a chance of `pct` in 100: one draw below 100.
    pub fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }

    /// A value in `lo..=hi` (`lo <= hi`): `lo` plus one draw below the span (the whole of `u64`: any value).
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        match (hi - lo).checked_add(1) {
            Some(span) => lo + self.below(span),
            None => self.u64(),
        }
    }

    /// `n` random bytes.
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.u8()).collect()
    }

    /// `n` bytes of compressible text-like data (words from a small alphabet with repeats), for codecs to chew on.
    pub fn text(&mut self, n: usize) -> Vec<u8> {
        const WORDS: [&[u8]; 8] = [
            b"flash ",
            b"record ",
            b"window ",
            b"segment ",
            b"block ",
            b"chunk ",
            b"member ",
            b"\r\n",
        ];
        let mut out = Vec::with_capacity(n + 16);
        while out.len() < n {
            let w = WORDS
                .get(self.below(WORDS.len() as u64) as usize)
                .copied()
                .unwrap_or(b" ");
            out.extend_from_slice(w);
        }
        out.truncate(n);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn is_deterministic() {
        let mut a = Rng::seeded(7);
        let mut b = Rng::seeded(7);
        assert_eq!(a.bytes(32), b.bytes(32));
        assert_ne!(Rng::seeded(8).u64(), Rng::seeded(7).u64());
        assert_eq!(Rng::seeded(1).text(100).len(), 100);
        assert!(Rng::seeded(3).below(10) < 10);
    }

    /// The draws are ngfxe-digest's SplitMix64 from the seed, so a fixture's values do not depend on which kit made it.
    #[test]
    fn draws_are_the_one_generator() {
        let mut a = Rng::seeded(0x5EED);
        let mut b = ngfxe_digest::mix::SplitMix64(0x5EED);
        for _ in 0..8 {
            assert_eq!(a.u64(), b.next_u64());
        }
        assert_eq!(Rng::seeded(9).u32(), (Rng::seeded(9).u64() >> 32) as u32);
    }

    #[test]
    fn chance_and_range_draw_once_below_their_span() {
        let mut a = Rng::seeded(11);
        let mut b = Rng::seeded(11);
        for _ in 0..64 {
            assert_eq!(a.chance(30), b.below(100) < 30);
            let v = a.range(5, 9);
            assert_eq!(v, 5 + b.below(5));
            assert!((5..=9).contains(&v));
        }
        assert!(!Rng::seeded(1).chance(0));
        assert!(Rng::seeded(1).chance(100));
        assert_eq!(Rng::seeded(2).range(7, 7), 7);
        assert_eq!(Rng::seeded(4).range(0, u64::MAX), Rng::seeded(4).u64());
    }

    #[test]
    fn salted_and_from_env_mix_the_seed() {
        if ngfxe_host::roots::read_env("NGFXE_TEST_SEED").is_some() {
            return; // a replayed run's seed is the variable's
        }
        assert_eq!(Rng::from_env(21).u64(), Rng::seeded(21).u64());
        let salted = 21 ^ 3u64.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        assert_eq!(Rng::salted(21, 3).u64(), Rng::seeded(salted).u64());
        assert_eq!(Rng::salted(21, 0).u64(), Rng::seeded(21).u64());
    }
}
