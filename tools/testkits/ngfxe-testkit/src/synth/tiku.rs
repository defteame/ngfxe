// SPDX-License-Identifier: MPL-2.0

//! The TIKU/WD2 cipher's slow reference and synthetic TIKU MCU images and WD2 cores.
//!
//! **The reference is written in the other domain.** The product (`ngfxe-fw-crypt::tiku`) holds `EN`'s columns and the
//! address mask `A` as the ciphertext sees it (`ct = EN(pt ^ k) ^ A(addr)`); this reference holds `DE`'s columns and
//! the mask as the plaintext sees it, `A' = DE(A)`: `pt = DE(ct) ^ A'(addr) ^ k`, `ct = EN(pt ^ k ^ A'(addr))`, with
//! `EN` the exhaustive inverse of `DE` by lookup. The two parametrisations were transcribed separately from the
//! project's own measurements of the cipher (no tool's code was read); a property test checks one against the other on
//! every halfword, so a slip in either shows. Little-endian halfwords; bits 1–23 of the address; `A'(0) = 0`. The
//! constants are algorithm facts, facts of Nokia's own format (`LICENSING.md`) — no key: fixtures draw keys from a
//! seeded generator.
//!
//! **The images** carry the plaintext header as measured on 72 TIKU builds (the vector table of `LDR PC,
//! [PC, #0x18]` with the reserved vector `0`, the entry at `+0x20`, the magic at `+0x100`, `F8 1F` at `+0x124`, `KaeP` at
//! `+0x128`, the stored checksum at `+0x170`, the window descriptor at `+0x174`, the end pointer at `+0x1FC`) and
//! synthetic bytes wherever the real bytes are Nokia's: a body of seeded noise with a firmware's share of `0x0000`
//! halfwords and an ARM `NOP` at the entry. A WD2 core has `B` vectors into plaintext boot code below the window, no
//! stored checksum and plaintext above the window.

use crate::rng::Rng;

/// `DE`'s column for ciphertext bit `j`.
const DE_COLS: [u16; 16] = [
    0x0401, 0x0012, 0x2004, 0x8008, 0x0010, 0x00A0, 0x0144, 0x0080, 0x0109, 0x0202, 0x4400, 0x0840, 0x1000, 0x2200,
    0x5000, 0x8020,
];

/// The plaintext-side linear terms: the contribution of address bit `i + 1`.
const LIN_PT: [u16; 23] = [
    0x52C1, 0xE110, 0x002C, 0x0200, 0x1004, 0x8040, 0x0C30, 0x1821, 0x0504, 0x8014, 0x0890, 0x2040, 0x0504, 0x0810,
    0x1200, 0x0080, 0x0001, 0x0068, 0x0A00, 0x8004, 0x0120, 0x2002, 0x0081,
];

/// The plaintext-side quadratic terms `(mask, value)`: all but one flip a single plaintext bit.
const QUAD_PT: [(u32, u16); 27] = [
    (0x00_0024, 0x0080),
    (0x00_0048, 0x1000),
    (0x00_0108, 0x0020),
    (0x00_0410, 0x0001),
    (0x00_0440, 0x8000),
    (0x00_0600, 0x0004),
    (0x00_0820, 0x0400),
    (0x00_0840, 0x2000),
    (0x00_0880, 0x0010),
    (0x00_1040, 0x0040),
    (0x00_1800, 0x0008),
    (0x00_2008, 0x0002),
    (0x00_2020, 0x0004),
    (0x00_2080, 0x0400),
    (0x00_2200, 0x0100),
    (0x00_4020, 0x0008),
    (0x00_4400, 0x0010),
    (0x00_8010, 0x4240),
    (0x00_8100, 0x1000),
    (0x01_0040, 0x4000),
    (0x01_0080, 0x0100),
    (0x01_0100, 0x0200),
    (0x01_0800, 0x0080),
    (0x02_0100, 0x0001),
    (0x02_0200, 0x0002),
    (0x02_1000, 0x8000),
    (0x04_0080, 0x0020),
];

/// `DE(x)`: the XOR of `DE_COLS[j]` over the set bits `j` of `x`, one bit at a time.
#[must_use]
pub fn de(x: u16) -> u16 {
    let mut out = 0;
    for (j, col) in DE_COLS.iter().enumerate() {
        if (x >> j) & 1 == 1 {
            out ^= col;
        }
    }
    out
}

/// `A'(addr)`, the mask as the plaintext sees it, term by term.
#[must_use]
pub fn a_pt(addr: u32) -> u16 {
    let mut m = 0;
    for (i, v) in LIN_PT.iter().enumerate() {
        if (addr >> (i + 1)) & 1 == 1 {
            m ^= v;
        }
    }
    for (mask, v) in QUAD_PT {
        if addr & mask == mask {
            m ^= v;
        }
    }
    m
}

/// The inverse of [`de`] as an exhaustive table (`table[de(y)] = y`); panics if `DE` were not a bijection.
#[must_use]
pub fn en_table() -> Vec<u16> {
    let mut t = vec![0u16; 1 << 16];
    let mut seen = vec![false; 1 << 16];
    for y in 0..=u16::MAX {
        let x = usize::from(de(y));
        assert!(!seen[x], "DE is not a bijection");
        seen[x] = true;
        t[x] = y;
    }
    t
}

/// Encrypts the little-endian halfwords of `buf` (byte offset `o` at flash address `o`) inside `[from, to)` and
/// outside `holes` (byte ranges), with `en` from [`en_table`].
///
/// # Panics
/// On an odd `from`.
pub fn encrypt(buf: &mut [u8], key: u16, from: usize, to: usize, holes: &[core::ops::Range<usize>], en: &[u16]) {
    assert!(from.is_multiple_of(2), "the window starts on a halfword");
    let mut o = from;
    while o + 1 < buf.len().min(to) {
        if !holes.iter().any(|h| h.contains(&o) || h.contains(&(o + 1))) {
            let pt = u16::from_le_bytes([buf[o], buf[o + 1]]);
            let ct = en[usize::from(pt ^ key ^ a_pt(o as u32))];
            buf[o..o + 2].copy_from_slice(&ct.to_le_bytes());
        }
        o += 2;
    }
}

/// Decrypts what [`encrypt`] encrypted.
///
/// # Panics
/// On an odd `from`.
pub fn decrypt(buf: &mut [u8], key: u16, from: usize, to: usize, holes: &[core::ops::Range<usize>]) {
    assert!(from.is_multiple_of(2), "the window starts on a halfword");
    let mut o = from;
    while o + 1 < buf.len().min(to) {
        if !holes.iter().any(|h| h.contains(&o) || h.contains(&(o + 1))) {
            let ct = u16::from_le_bytes([buf[o], buf[o + 1]]);
            let pt = de(ct) ^ a_pt(o as u32) ^ key;
            buf[o..o + 2].copy_from_slice(&pt.to_le_bytes());
        }
        o += 2;
    }
}

/// `LDR PC, [PC, #0x18]`, little-endian: every TIKU vector but the reserved one.
const LDR_PC: u32 = 0xE59F_F018;
/// An ARM `NOP` (`MOV R0, R0`): an always-condition instruction for the entry.
const ARM_NOP: u32 = 0xE1A0_0000;

/// A TIKU MCU image to build (flash base 0).
#[derive(Clone, Debug)]
pub struct TikuSpec {
    /// The image length (even).
    pub len: usize,
    /// The window descriptor: start and end (`0x200`, and a 1 MiB boundary minus 4 on most builds).
    pub window: (u32, u32),
    /// The entry the vector at `+0x20` names (inside the window, word aligned).
    pub entry: u32,
    /// Whether the end pointer at `+0x1FC` is set (`len - 1`) or `FFFFFFFF` (the WCDMA builds).
    pub end_pointer: bool,
    /// Never-written ranges inside the image (byte offsets; filled `0xFF`).
    pub holes: Vec<core::ops::Range<usize>>,
    /// The checksum stored at `+0x170` is off by this much (0: correct).
    pub sum_error: u16,
    /// The seed of the synthetic body.
    pub seed: u64,
}

impl TikuSpec {
    /// A 192 KiB image: the window from `0x200`, the entry at its start, the end pointer set, no holes.
    #[must_use]
    pub fn typical(seed: u64) -> Self {
        TikuSpec {
            len: 192 * 1024,
            window: (0x200, 0x8F_FFFC),
            entry: 0x200,
            end_pointer: true,
            holes: Vec::new(),
            sum_error: 0,
            seed,
        }
    }
}

fn put32(img: &mut [u8], at: usize, v: u32) {
    img[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// A body of seeded noise with a firmware's share of zero halfwords (about one in eight).
fn body(r: &mut Rng, img: &mut [u8], from: usize) {
    let mut o = from;
    while o + 1 < img.len() {
        let v = if r.below(8) == 0 { 0 } else { r.u16() };
        img[o..o + 2].copy_from_slice(&v.to_le_bytes());
        o += 2;
    }
}

/// The 16-bit sum of `img`'s little-endian halfwords over `[from, to)`, skipping halfwords in `holes`.
#[must_use]
fn window_sum(img: &[u8], from: usize, to: usize, holes: &[core::ops::Range<usize>]) -> u16 {
    let mut s = 0u16;
    let mut o = from;
    while o + 1 < to.min(img.len()) {
        if !holes.iter().any(|h| h.contains(&o) || h.contains(&(o + 1))) {
            s = s.wrapping_add(u16::from_le_bytes([img[o], img[o + 1]]));
        }
        o += 2;
    }
    s
}

/// The flat plaintext TIKU image of `spec` (holes read `0xFF`, as a flattened sparse image fills them).
///
/// # Panics
/// On an odd length, a window or entry outside the image.
#[must_use]
pub fn image(spec: &TikuSpec) -> Vec<u8> {
    let (start, end) = (spec.window.0 as usize, spec.window.1 as usize);
    assert!(spec.len.is_multiple_of(2) && spec.len > start && start >= 0x200 && start < end);
    assert!(spec.entry as usize >= start && (spec.entry as usize) + 4 <= spec.len && spec.entry.is_multiple_of(4));
    let mut r = Rng::seeded(spec.seed);
    let mut img = vec![0u8; spec.len];
    body(&mut r, &mut img, 0x200);
    for v in 0..8 {
        put32(&mut img, v * 4, if v == 5 { 0 } else { LDR_PC });
    }
    put32(&mut img, 0x20, spec.entry);
    for v in 1..8 {
        put32(
            &mut img,
            0x20 + v * 4,
            if v == 5 { 0 } else { spec.entry + 0x40 * v as u32 },
        );
    }
    img[0x40..0x100].fill(0);
    img[0x100..0x200].fill(0);
    img[0x100..0x104].copy_from_slice(&[0x7E, 0xAD, 0x1B, 0xB6]);
    img[0x124..0x126].copy_from_slice(&[0xF8, 0x1F]);
    img[0x128..0x12C].copy_from_slice(b"KaeP");
    img[0x12C..0x164].fill(0xFF);
    put32(&mut img, 0x16C, 0xFFFF_FFFF);
    put32(&mut img, 0x174, spec.window.0);
    put32(&mut img, 0x178, spec.window.1);
    img[0x1D8..0x1E0].fill(0xFF);
    put32(&mut img, 0x1E0, spec.entry);
    let last = spec.len as u32 - 1;
    put32(&mut img, 0x1FC, if spec.end_pointer { last } else { 0xFFFF_FFFF });
    if start > 0x200 {
        img[0x200..start].fill(0); // the 7600's zero padding below its window
    }
    put32(&mut img, spec.entry as usize, ARM_NOP);
    for h in &spec.holes {
        img[h.clone()].fill(0xFF);
    }
    let sum = window_sum(&img, start, spec.len, &spec.holes).wrapping_add(spec.sum_error);
    put32(&mut img, 0x170, u32::from(sum));
    img
}

/// `image` enciphered under `key` over its window, holes left as they are.
#[must_use]
pub fn encipher(img: &[u8], spec: &TikuSpec, key: u16) -> Vec<u8> {
    let mut c = img.to_vec();
    encrypt(
        &mut c,
        key,
        spec.window.0 as usize,
        spec.window.1 as usize,
        &spec.holes,
        &en_table(),
    );
    c
}

/// A WD2 core's first `len` bytes (flash base 0): `B` vectors into plaintext boot code, the window `[0xA000, end)`
/// with a firmware's zero share, no stored checksum, plaintext above the window.
///
/// # Panics
/// When `end` is not inside `len` or below `0xA000`.
#[must_use]
pub fn wd2_core(len: usize, end: u32, seed: u64) -> Vec<u8> {
    assert!((end as usize) < len && end > 0xA000 && len.is_multiple_of(2));
    let mut r = Rng::seeded(seed);
    let mut img = r.bytes(len);
    body(&mut r, &mut img, 0xA000);
    for v in 0..8u32 {
        put32(&mut img, (v * 4) as usize, 0xEA00_0000 | (0xC6 + 3 * v)); // B into the boot code
    }
    img[0x100..0x200].fill(0xFF);
    put32(&mut img, 0x174, 0xA000);
    put32(&mut img, 0x178, end);
    put32(&mut img, 0x17C, 0x11C4);
    let tail = r.bytes(len - end as usize);
    img[end as usize..].copy_from_slice(&tail);
    img
}

#[cfg(test)]
mod tests {
    use super::{TikuSpec, a_pt, de, decrypt, en_table, encipher, image, window_sum};
    use crate::rng::Rng;

    #[test]
    fn de_is_linear_and_invertible() {
        let en = en_table();
        let mut r = Rng::seeded(21);
        for _ in 0..1000 {
            let (x, y) = (r.u16(), r.u16());
            assert_eq!(de(x ^ y), de(x) ^ de(y));
            assert_eq!(de(en[usize::from(x)]), x);
        }
        assert_eq!(a_pt(0), 0);
    }

    #[test]
    fn an_image_closes_its_checksum_and_round_trips() {
        let hole = 0x8000..0x9000;
        let spec = TikuSpec {
            holes: core::slice::from_ref(&hole).to_vec(),
            ..TikuSpec::typical(7)
        };
        let plain = image(&spec);
        let stored = u16::from_le_bytes([plain[0x170], plain[0x171]]);
        assert_eq!(window_sum(&plain, 0x200, plain.len(), &spec.holes), stored);
        let key = 0x2468;
        let mut c = encipher(&plain, &spec, key);
        assert_eq!(c[..0x200], plain[..0x200], "the header stays plaintext");
        assert_eq!(c[0x8000..0x9000], plain[0x8000..0x9000], "holes stay as they are");
        assert_ne!(c[0x200..0x400], plain[0x200..0x400]);
        decrypt(&mut c, key, 0x200, 0x8F_FFFC, &spec.holes);
        assert_eq!(c, plain);
    }
}
