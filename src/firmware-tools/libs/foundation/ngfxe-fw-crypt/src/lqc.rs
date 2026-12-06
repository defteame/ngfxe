// SPDX-License-Identifier: MPL-2.0

//! The linear–quadratic halfword cipher both flash ciphers are instances of: DCT4Crypt ([`crate::dct4crypt`]) and the
//! TIKU/WD2 cipher ([`crate::tiku`]). Per halfword at absolute flash address `addr`:
//!
//! ```text
//! decrypt:  pt = DE(ct ^ A(addr)) ^ k
//! encrypt:  ct = EN(pt ^ k) ^ A(addr)
//! ```
//!
//! `EN` is a GF(2)-linear bijection on 16 bits given by its 16 columns, `DE` its inverse (derived at compile time by
//! Gauss–Jordan elimination); `A(addr)` XORs a linear term for every set address bit `i + 1` and the value of every
//! quadratic term whose mask bits are all set; `k` is the image's 16-bit key. The instances differ in their columns,
//! their address terms and the byte order of a halfword. Stateless and random-access.
//!
//! Tables at compile time: an instance holds its bases only; both maps are byte-sliced into two 256-entry tables
//! each, so a halfword costs two loads and an XOR.
//!
//! `A` by blocks. `A` is affine-quadratic in the address, so for a 4 KiB block the high address bits are fixed and
//! every quadratic term with one bit in each half becomes linear in the low bits: a block costs one `A` of its base and
//! two small tables, a halfword three loads. [`Spec::a`] is the term-by-term definition the block form is tested
//! against.

use ngfxe_bytes::endian::{be_u16, le_u16};

/// An instance of the cipher: its address terms and halfword byte order, with the tables of `EN` and `DE` derived from
/// `EN`'s columns.
#[derive(Debug)]
pub struct Spec {
    /// The linear address terms: the contribution of address bit `i + 1`.
    pub linear: &'static [u16],
    /// The quadratic address terms `(mask, value)`.
    pub quadratic: &'static [(u32, u16)],
    /// Whether a halfword is stored big-endian (DCT4Crypt) or little-endian (TIKU/WD2).
    pub big_endian: bool,
    en_lo: [u16; 256],
    en_hi: [u16; 256],
    de_lo: [u16; 256],
    de_hi: [u16; 256],
}

impl Spec {
    /// An instance from `EN`'s columns and the address terms; `DE` and the byte-sliced tables are derived. A singular
    /// `en_basis` fails const evaluation (the build).
    #[must_use]
    pub const fn new(
        en_basis: [u16; 16],
        linear: &'static [u16],
        quadratic: &'static [(u32, u16)],
        big_endian: bool,
    ) -> Spec {
        let de_basis = invert(&en_basis);
        Spec {
            linear,
            quadratic,
            big_endian,
            en_lo: slice(&en_basis, 0),
            en_hi: slice(&en_basis, 8),
            de_lo: slice(&de_basis, 0),
            de_hi: slice(&de_basis, 8),
        }
    }

    /// `EN(x)`.
    #[must_use]
    pub fn en(&self, x: u16) -> u16 {
        let [hi, lo] = x.to_be_bytes();
        lut(&self.en_lo, lo) ^ lut(&self.en_hi, hi)
    }

    /// `DE(x)`, the inverse of [`Spec::en`].
    #[must_use]
    pub fn de(&self, x: u16) -> u16 {
        let [hi, lo] = x.to_be_bytes();
        lut(&self.de_lo, lo) ^ lut(&self.de_hi, hi)
    }

    /// `A(addr)`, term by term: the definition the block form is checked against.
    #[must_use]
    #[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // const code; indices bounded by the loops
    pub const fn a(&self, addr: u32) -> u16 {
        let mut m = 0u16;
        let mut i = 0;
        while i < self.linear.len() {
            if (addr >> (i + 1)) & 1 == 1 {
                m ^= self.linear[i];
            }
            i += 1;
        }
        let mut k = 0;
        while k < self.quadratic.len() {
            let (mask, v) = self.quadratic[k];
            if addr & mask == mask {
                m ^= v;
            }
            k += 1;
        }
        m
    }

    /// The halfword at byte offset `off` of `b` in this instance's byte order.
    #[must_use]
    pub fn halfword(&self, b: &[u8], off: usize) -> Option<u16> {
        if self.big_endian {
            be_u16(b, off)
        } else {
            le_u16(b, off)
        }
    }

    fn to_bytes(&self, v: u16) -> [u8; 2] {
        if self.big_endian {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }
}

/// The inverse of the GF(2) matrix whose columns are `cols`. The matrix is invertible (a const-evaluation failure
/// otherwise, which fails the build).
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
// const code cannot use `get`; every index is below 16 by its loop bound, and a singular matrix fails the build
pub(crate) const fn invert(cols: &[u16; 16]) -> [u16; 16] {
    // row r of the matrix: bit i set when input bit i reaches output bit r
    let mut rows = [0u16; 16];
    let mut aug = [0u16; 16];
    let mut r = 0;
    while r < 16 {
        let mut i = 0;
        while i < 16 {
            if (cols[i] >> r) & 1 == 1 {
                rows[r] |= 1 << i;
            }
            i += 1;
        }
        aug[r] = 1 << r;
        r += 1;
    }
    // Gauss–Jordan: make rows[i] the unit vector of bit i
    let mut i = 0;
    while i < 16 {
        let mut p = i;
        while p < 16 && (rows[p] >> i) & 1 == 0 {
            p += 1;
        }
        assert!(p < 16, "the EN basis is singular");
        let (tr, ta) = (rows[p], aug[p]);
        rows[p] = rows[i];
        aug[p] = aug[i];
        rows[i] = tr;
        aug[i] = ta;
        let mut q = 0;
        while q < 16 {
            if q != i && (rows[q] >> i) & 1 == 1 {
                rows[q] ^= rows[i];
                aug[q] ^= aug[i];
            }
            q += 1;
        }
        i += 1;
    }
    // input bit i = parity(aug[i] & y): the column for output bit j collects the aug rows that have bit j
    let mut out = [0u16; 16];
    let mut j = 0;
    while j < 16 {
        let mut i = 0;
        while i < 16 {
            if (aug[i] >> j) & 1 == 1 {
                out[j] |= 1 << i;
            }
            i += 1;
        }
        j += 1;
    }
    out
}

/// The byte-sliced table of the linear map with columns `cols` for the byte at bit `shift` (0 or 8).
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // const code; indices bounded by the loops
pub(crate) const fn slice(cols: &[u16; 16], shift: usize) -> [u16; 256] {
    let mut t = [0u16; 256];
    let mut b = 0;
    while b < 256 {
        let mut v = 0u16;
        let mut i = 0;
        while i < 8 {
            if (b >> i) & 1 == 1 {
                v ^= cols[i + shift];
            }
            i += 1;
        }
        t[b] = v;
        b += 1;
    }
    t
}

fn lut(t: &[u16; 256], b: u8) -> u16 {
    // a byte index into a 256-entry table: never out of bounds, and the bound check folds away
    t.get(usize::from(b)).copied().unwrap_or(0)
}

/// Address bits below the block split.
const LOW_BITS: u32 = 12;
/// Halfwords per block.
const LOW_HALVES: usize = 1 << (LOW_BITS - 1);
/// The low address bits of a block.
const LOW_MASK: u32 = (1 << LOW_BITS) - 1;

/// The block engine of one instance: `A` for every even low address, once per engine (`A(addr) = A(high) ^ A(low) ^
/// cross(high, low)`, the cross terms linear in the low bits for a fixed high part).
#[derive(Clone)]
pub struct Engine {
    spec: &'static Spec,
    low: [u16; LOW_HALVES],
}

impl core::fmt::Debug for Engine {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("lqc::Engine")
    }
}

/// `A` over one 4 KiB block: its high part and the cross terms as two small tables over the low bits 1..6 and 7..11.
struct Block {
    high: u16,
    cross_a: [u16; 64],
    cross_b: [u16; 32],
}

impl Engine {
    /// The engine of `spec` (2,048 `A` evaluations).
    #[must_use]
    pub fn new(spec: &'static Spec) -> Engine {
        let mut low = [0u16; LOW_HALVES];
        let mut addr = 0u32;
        for v in &mut low {
            *v = spec.a(addr);
            addr = addr.wrapping_add(2);
        }
        Engine { spec, low }
    }

    /// The instance.
    #[must_use]
    pub fn spec(&self) -> &'static Spec {
        self.spec
    }

    fn block(&self, high: u32) -> Block {
        let mut cross_a = [0u16; 64];
        let mut cross_b = [0u16; 32];
        for &(mask, v) in self.spec.quadratic {
            let (lo, hi) = (mask & LOW_MASK, mask & !LOW_MASK);
            if lo == 0 || hi == 0 || high & hi != hi {
                continue; // wholly in one half (inside A(high) or A(low)), or the high bits are not all set
            }
            // one low bit (a single-bit low part is every cross mask measured; anything else is folded bit-wise)
            let bit = lo.trailing_zeros();
            if lo.count_ones() != 1 || bit == 0 {
                continue;
            }
            if bit <= 6 {
                let b = bit.wrapping_sub(1);
                for (j, c) in cross_a.iter_mut().enumerate() {
                    if (j >> b) & 1 == 1 {
                        *c ^= v;
                    }
                }
            } else {
                let b = bit.wrapping_sub(7);
                for (j, c) in cross_b.iter_mut().enumerate() {
                    if (j >> b) & 1 == 1 {
                        *c ^= v;
                    }
                }
            }
        }
        Block {
            high: self.spec.a(high),
            cross_a,
            cross_b,
        }
    }

    /// `A(addr)` by the block tables (equal to [`Spec::a`] for every even address; tested).
    #[must_use]
    pub fn a(&self, addr: u32) -> u16 {
        let b = self.block(addr & !LOW_MASK);
        self.a_in(&b, addr)
    }

    fn a_in(&self, b: &Block, addr: u32) -> u16 {
        let l = addr & LOW_MASK;
        let low = self.low.get((l >> 1) as usize).copied().unwrap_or(0);
        let ca = b.cross_a.get(((l >> 1) & 0x3F) as usize).copied().unwrap_or(0);
        let cb = b.cross_b.get(((l >> 7) & 0x1F) as usize).copied().unwrap_or(0);
        b.high ^ low ^ ca ^ cb
    }

    /// Decrypts `buf` in place: its halfwords lie at `addr, addr + 2, …` (`addr` even). A trailing odd byte is not a
    /// halfword and stays as it is.
    pub fn decrypt(&self, buf: &mut [u8], addr: u32, key: u16) {
        let s = self.spec;
        self.run(buf, addr, |ct, am| s.de(ct ^ am) ^ key);
    }

    /// Encrypts `buf` in place (the inverse of [`Engine::decrypt`]).
    pub fn encrypt(&self, buf: &mut [u8], addr: u32, key: u16) {
        let s = self.spec;
        self.run(buf, addr, |pt, am| s.en(pt ^ key) ^ am);
    }

    /// The key-0 plaintext of `buf`'s halfwords, appended to `out` (`DE(ct ^ A(addr))`; the plaintext is this
    /// XOR the key): the ladders' view of a region before any key.
    pub fn key0(&self, buf: &[u8], addr: u32, out: &mut alloc::vec::Vec<u16>) {
        let s = self.spec;
        let mut at = addr & !1;
        let mut block_of = u32::MAX;
        let mut b = Block {
            high: 0,
            cross_a: [0; 64],
            cross_b: [0; 32],
        };
        for hw in buf.chunks_exact(2) {
            let high = at & !LOW_MASK;
            if high != block_of {
                b = self.block(high);
                block_of = high;
            }
            if let Some(ct) = s.halfword(hw, 0) {
                out.push(s.de(ct ^ self.a_in(&b, at)));
            }
            at = at.wrapping_add(2);
        }
    }

    fn run(&self, buf: &mut [u8], addr: u32, f: impl Fn(u16, u16) -> u16) {
        let s = self.spec;
        let mut at = addr & !1;
        let mut block_of = u32::MAX;
        let mut b = Block {
            high: 0,
            cross_a: [0; 64],
            cross_b: [0; 32],
        };
        for hw in buf.chunks_exact_mut(2) {
            let high = at & !LOW_MASK;
            if high != block_of {
                b = self.block(high);
                block_of = high;
            }
            if let Some(x) = s.halfword(hw, 0) {
                let v = f(x, self.a_in(&b, at));
                hw.copy_from_slice(&s.to_bytes(v));
            }
            at = at.wrapping_add(2);
        }
    }
}
