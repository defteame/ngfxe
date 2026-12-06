// SPDX-License-Identifier: MPL-2.0

//! The DCT4Crypt transform, re-implemented from measurements and published descriptions — never ported from `decr.c`
//! or TriX, which are unlicensed and read for facts only.
//!
//! Per big-endian halfword at absolute flash address `addr`:
//!
//! ```text
//! decrypt:  pt = DE(ct ^ A(addr)) ^ k
//! encrypt:  ct = EN(pt ^ k) ^ A(addr)
//! ```
//!
//! `EN` is a fixed GF(2)-linear bijection on 16 bits whose column for plaintext bit `i` is [`EN_BASIS`]`[i]`; `DE`
//! is its inverse; `A(addr)` XORs [`ADDR_LINEAR`]`[i]` for every set address bit `i + 1` (bits 1..24; bit 0 and bits
//! 25+ contribute nothing) and the value of every [`ADDR_QUADRATIC`] term whose mask bits are all set; `k` is the
//! image's 16-bit basecode. No chaining, no state: the transform is random-access per halfword \[C\].
//!
//! The repository holds only the three bases: algorithm constants, facts, not keys. [`crate::lqc`] derives `DE` and
//! the byte-sliced tables at compile time and computes `A` by 4 KiB blocks (the published description's
//! "block-precomputed" form); [`Spec::a`] is the term-by-term definition the block form is tested against. The tests
//! reproduce the published `DE` basis and check `EN(DE(x)) == x` for all 65,536 halfwords.

use core::fmt;

use crate::lqc::Spec;

/// `EN`'s column for plaintext bit `i` (`MBIT`).
pub const EN_BASIS: [u16; 16] = [
    0x1221, 0xA91A, 0x52A5, 0x0908, 0xA918, 0x1020, 0xFFFF, 0x52A1, 0x0100, 0x1220, 0xAD1A, 0x0900, 0x1000, 0x2908,
    0x5221, 0xA908,
];

/// The linear address terms: the contribution of address bit `i + 1` (`MADDR`, address bits 14 and 23 contribute
/// nothing linearly).
pub const ADDR_LINEAR: [u16; 24] = [
    0x0FAE, 0x3E7F, 0xC99F, 0xD6F7, 0xA71B, 0x14C4, 0x52A5, 0xCBB1, 0x4285, 0xEFDF, 0xDFF7, 0x5080, 0xEE9F, 0x0000,
    0x8432, 0x5221, 0x4084, 0xA91A, 0x56E7, 0xB93A, 0x5B21, 0xA818, 0x0000, 0xEFDF,
];

/// The quadratic address terms `(mask, value)`: `value` is XORed in when every bit of `mask` is set in the address
/// (`MADDR_ADJ`). Every mask has two bits except `0x800000`, a lone bit 23.
pub const ADDR_QUADRATIC: [(u32, u16); 25] = [
    (0x0_0140, 0x1000),
    (0x0_0220, 0x52A1),
    (0x0_0480, 0x1221),
    (0x0_0600, 0xB928),
    (0x0_0810, 0x5221),
    (0x0_0840, 0x1220),
    (0x0_0900, 0x2008),
    (0x0_1020, 0x1221),
    (0x0_1080, 0x0908),
    (0x0_1100, 0x52A1),
    (0x0_2020, 0x0100),
    (0x0_2080, 0xFBBD),
    (0x0_4010, 0xA91A),
    (0x0_4040, 0xA908),
    (0x0_8008, 0x2908),
    (0x0_9000, 0x1000),
    (0x0_A000, 0xBD3A),
    (0x1_0010, 0xAD1A),
    (0x1_0040, 0x5221),
    (0x1_0400, 0x0908),
    (0x2_0200, 0x53A5),
    (0x4_0040, 0xA91A),
    (0x4_4000, 0x1B20),
    (0x8_0100, 0xA918),
    (0x80_0000, 0xB908),
];

/// The instance of the linear–quadratic cipher ([`crate::lqc`]): these bases, big-endian halfwords.
pub static SPEC: Spec = Spec::new(EN_BASIS, &ADDR_LINEAR, &ADDR_QUADRATIC, true);

/// A DCT4Crypt basecode, the per-image 16-bit key. Private: it may reach a decrypt report or a sidecar the emulator
/// reads, never a log, a golden or a diagnostic, so it has no `Display`, its `Debug` is redacted, and only
/// [`Key::expose`] reads it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key(u16);

impl Key {
    /// Wraps a key value.
    #[must_use]
    pub const fn new(value: u16) -> Key {
        Key(value)
    }

    /// The value; the name marks every use for review.
    #[must_use]
    pub const fn expose(self) -> u16 {
        self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(<private, redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::{EN_BASIS, Key, SPEC};
    use crate::lqc::{Engine, invert};

    /// `DE`'s basis as published (derived by the same elimination).
    const DE_BASIS_PUBLISHED: [u16; 16] = [
        0x0201, 0x0012, 0x0084, 0x0808, 0x8010, 0x1020, 0x0444, 0x4080, 0x0100, 0x0220, 0x0402, 0x0900, 0x1000, 0x2008,
        0x4001, 0xA000,
    ];

    #[test]
    fn de_inverts_en_on_every_halfword() {
        assert_eq!(invert(&EN_BASIS), DE_BASIS_PUBLISHED);
        for (j, &c) in DE_BASIS_PUBLISHED.iter().enumerate() {
            assert_eq!(SPEC.de(1 << j), c);
        }
        for x in 0..=u16::MAX {
            assert_eq!(SPEC.de(SPEC.en(x)), x);
            assert_eq!(SPEC.en(SPEC.de(x)), x);
        }
    }

    #[test]
    fn the_block_form_equals_the_definition() {
        let e = Engine::new(&SPEC);
        let mut addr = 0x0100_0000u32;
        // every address bit that matters, stepped irregularly across blocks
        while addr < 0x0200_0000 {
            assert_eq!(e.a(addr), SPEC.a(addr), "{addr:#x}");
            addr = addr.wrapping_add(0x1_2346);
        }
        for addr in (0..0x2_0000u32).step_by(2) {
            assert_eq!(e.a(addr), SPEC.a(addr), "{addr:#x}");
        }
        assert_eq!(e.a(0x0180_0000), SPEC.a(0x0180_0000), "bit 23, the lone quadratic term");
    }

    #[test]
    fn halfwords_and_runs_round_trip() {
        let k = Key::new(0x5AA5);
        let e = Engine::new(&SPEC);
        let mut buf: [u8; 64] = core::array::from_fn(|i| (i as u8).wrapping_mul(37));
        let orig = buf;
        e.encrypt(&mut buf, 0x0100_0FF0, k.expose());
        assert_ne!(buf, orig);
        for (i, hw) in buf.chunks_exact(2).enumerate() {
            let at = 0x0100_0FF0 + 2 * i as u32;
            let ct = u16::from_be_bytes([hw[0], hw[1]]);
            let pt = u16::from_be_bytes([orig[2 * i], orig[2 * i + 1]]);
            assert_eq!(ct, SPEC.en(pt ^ k.expose()) ^ SPEC.a(at), "across a block edge");
            assert_eq!(SPEC.de(ct ^ SPEC.a(at)) ^ k.expose(), pt);
        }
        e.decrypt(&mut buf, 0x0100_0FF0, k.expose());
        assert_eq!(buf, orig);
        let mut odd = [1u8, 2, 3];
        e.encrypt(&mut odd, 0x0100_0000, k.expose());
        assert_eq!(odd[2], 3, "a trailing odd byte is not a halfword");
        assert_eq!(alloc::format!("{k:?}"), "Key(<private, redacted>)");
    }
}
