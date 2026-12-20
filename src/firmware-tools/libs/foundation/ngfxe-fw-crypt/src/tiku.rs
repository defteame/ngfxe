// SPDX-License-Identifier: MPL-2.0

//! The TIKU/WD2 flash cipher: every TIKU (DCT-4.5) MCU image and the ISA window of every UPP_WD2 core, implemented
//! from measurements — no tool's code was read.
//!
//! The shape is DCT4Crypt's ([`crate::lqc`]), per little-endian halfword at absolute flash address `addr`:
//!
//! ```text
//! decrypt:  pt = DE(ct ^ A(addr)) ^ k
//! encrypt:  ct = EN(pt ^ k) ^ A(addr)
//! ```
//!
//! with its own bases: `EN`'s 16 columns ([`EN_BASIS`]), 23 linear address terms (address bits 1–23, [`ADDR_LINEAR`])
//! and 27 quadratic ones ([`ADDR_QUADRATIC`]: pairs of bits up to 17 and one pair across bit 18; no term joins two bits
//! above 17, none has three bits). `A(0) = 0`: a constant term is a property of no image and folds into the key.
//! These are algorithm constants, as DCT4Crypt's are: one table for the whole platform, measured on the reference
//! images and closed by Nokia's own checksum on 72 of 72 TIKU MCU images; bits 24 and up are never used by an image and
//! contribute nothing here \[U\]. No key is here: `k` is recovered per image at run time ([`crate::ladder`]) from the
//! image's own stored checksum.
//!
//! The containers: Phoenix `A2` (`C2` `TIKU BT2` or `WD2 BT2`), CPU space from flash address 0, little-endian. The
//! bytes of `[start, end)` are enciphered with one 16-bit key per image; everything else is plaintext, and a hole (an
//! address no record writes) is never enciphered and reads `FF`. TIKU and WD2 windows share the constants.
//!
//! The window ([`Window`]): the plaintext header at `+0x100` (little-endian, DCT-4's header rearranged) names the
//! enciphered range in a descriptor at `+0x174`: its start (`0x200` on every TIKU build but the 7600's `0x20000`;
//! `0xA000`, the ISA window, on WD2) and its end. Everything outside is plaintext: the vector table and the header
//! below the start, WD2's boot code below `0xA000` and its EKA1 ROM above the window.
//!
//! Nokia's checksum ([`StoredSum`]): a TIKU header stores at `+0x170` the 16-bit sum of the plaintext's
//! little-endian halfwords from the window's start through the inclusive end pointer at `+0x1FC` (through the last
//! written byte when the end pointer is `FFFFFFFF`, the WCDMA builds), holes counting nothing. Where the end pointer is
//! set the sum ends with the MCU span: data regions above it (the 6230's at `0x800000`) are enciphered but not summed.
//! The sum is DCT-4's (`+0x26`, big-endian from `+0x100`) moved: little-endian, from the window's start, at `+0x170`
//! \[C: 72 of 72 TIKU images\]. WD2 stores none there (`FFFFFFFF`): its key is the statistical mode, and what proves it
//! is Nokia's ROM digest table at `0x8F00`, the MD5 the boot checks over the core as the CPU reads it, the window
//! deciphered (`ngfxe-fw-mcu`'s `wd2`, the ladder's `RomDigest`; [`crate::ladder`]) \[C:fw\].
//!
//! The header (flash `0x000`–`0x1FF`, plaintext), measured on 72 TIKU MCU images of 14 product types and 96 WD2
//! core windows of 7 image lines; `ngfxe_fw_core::tiku` holds the places of its marks and fields:
//!
//! | Offset | TIKU MCU image | WD2 core |
//! |---|---|---|
//! | `0x00`–`0x1F` | ARM vectors: `LDR PC, [PC, #0x18]` (`E59FF018`) in every slot but the reserved one; the reset slot reads `0` on 55 of 72 builds, from 2004 on \[C\] | ARM `B` vectors into the plaintext boot code |
//! | `0x20`–`0x3F` | the handlers' addresses; `+0x20` the reset entry \[C\] | — |
//! | `0x100` | magic `7E AD 1B B6` \[C\] | as TIKU |
//! | `0x124` | `F8 1F 23 A5` \[C\]: DCT-4's `F8 1F` and a constant where DCT-4 keeps its checksum | — |
//! | `0x128` | `KaeP` | — |
//! | `0x12C`–`0x163` | never written by a package (DCT-4's per-unit area) | — |
//! | `0x16C` | `FFFFFFFF` | `FFFFFFFF` |
//! | `0x170` | the stored checksum (`u16le`, the word's high half `0`) | `FFFFFFFF`: none |
//! | `0x174` | the window's start (`u32le`): `0x200`, or `0x20000` on the 7600 | `0xA000` |
//! | `0x178` | the window's end (`u32le`): a 1 MiB boundary minus 4 (`…FFFC`) | a 4 KiB boundary, exclusive (plaintext Thumb code follows) |
//! | `0x17C` | a per-build word, `0xA00`…`0x40000` \[U\] | `0x11C4` or `0xBC4` \[U\] |
//! | `0x180`, `0x184` | two per-build words; equal across two builds whose keys and checksums differ, so no content checksum \[U\] | rewritten by every variant \[U\] |
//! | `0x188`–`0x190` | `0x200`, a size, an address or `0` \[U\] | `0`, `0x20`, `0x200`, `0x9000`/`0x6000` \[U\] |
//! | `0x1D8`–`0x1DF` | `FF` × 8 | — |
//! | `0x1E0` | the entry (`u32le`), equal to the word at `+0x20` \[C\]: `0x200`, `0x210`, `0x1710` or `0x20010` | `0` |
//! | `0x1E4`–`0x1F3` | two address pairs, like DCT-4's unencrypted ranges at `+0x8C`–`+0x98` \[S\] | — |
//! | `0x1F4`–`0x1FB` | a constant | — |
//! | `0x1FC` | the end pointer: the inclusive last byte of the MCU span (`u32le`); `FFFFFFFF` on the WCDMA builds | — |

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::tiku::{END_POINTER_AT, STORED_SUM_AT, WINDOW_END_AT, WINDOW_START_AT};

use crate::dct4crypt::Key;
use crate::lqc::Spec;

/// `EN`'s column for plaintext bit `i`.
pub const EN_BASIS: [u16; 16] = [
    0x5401, 0x0012, 0x2216, 0x80A8, 0x0010, 0x00A0, 0xF7FF, 0x0080, 0xD5A9, 0x0212, 0x5400, 0xFFFF, 0x1000, 0x2212,
    0x5000, 0x80A0,
];

/// The linear address terms: the contribution of address bit `i + 1` (bits 1–23).
pub const ADDR_LINEAR: [u16; 23] = [
    0xE16C, 0x270B, 0xA21E, 0x0212, 0x3216, 0x775F, 0xAB4F, 0xBB5E, 0xA3BF, 0xA2A6, 0xFF6F, 0xD5ED, 0xA3BF, 0xFFEF,
    0x1212, 0x0080, 0x5401, 0x77F7, 0xFDED, 0xA2B6, 0xD509, 0x2200, 0x5481,
];

/// The quadratic address terms `(mask, value)`: `value` is XORed in when both bits of `mask` are set in the address.
/// Each value but one is a column of `EN` (the mask flips one plaintext bit).
pub const ADDR_QUADRATIC: [(u32, u16); 27] = [
    (0x00_0024, 0x0080),
    (0x00_0048, 0x1000),
    (0x00_0108, 0x00A0),
    (0x00_0410, 0x5401),
    (0x00_0440, 0x80A0),
    (0x00_0600, 0x2216),
    (0x00_0820, 0x5400),
    (0x00_0840, 0x2212),
    (0x00_0880, 0x0010),
    (0x00_1040, 0xF7FF),
    (0x00_1800, 0x80A8),
    (0x00_2008, 0x0012),
    (0x00_2020, 0x2216),
    (0x00_2080, 0x5400),
    (0x00_2200, 0xD5A9),
    (0x00_4020, 0x80A8),
    (0x00_4400, 0x0010),
    (0x00_8010, 0xA5ED),
    (0x00_8100, 0x1000),
    (0x01_0040, 0x5000),
    (0x01_0080, 0xD5A9),
    (0x01_0100, 0x0212),
    (0x01_0800, 0x0080),
    (0x02_0100, 0x5401),
    (0x02_0200, 0x0012),
    (0x02_1000, 0x80A0),
    (0x04_0080, 0x00A0),
];

/// The instance of the linear–quadratic cipher: these bases, little-endian halfwords.
pub static SPEC: Spec = Spec::new(EN_BASIS, &ADDR_LINEAR, &ADDR_QUADRATIC, false);

/// The lowest window start: the header below it is always plaintext.
pub const MIN_START: u32 = 0x200;

/// The enciphered range a header names: flash addresses `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Window {
    /// The first enciphered byte.
    pub start: u32,
    /// The end of the window (TIKU's reads `…FFFC`, WD2's a 4 KiB boundary; no image writes TIKU's last word, so
    /// whether the hardware counts it is unknown, \[U\]).
    pub end: u32,
}

impl Window {
    /// The descriptor of `head` (an image's first `0x200` bytes at flash address 0): `None` unless the start is even,
    /// at or above [`MIN_START`], and below the end.
    #[must_use]
    pub fn parse(head: &[u8]) -> Option<Window> {
        let start = le_u32(head, WINDOW_START_AT)?;
        let end = le_u32(head, WINDOW_END_AT)?;
        (start % 2 == 0 && start >= MIN_START && start < end).then_some(Window { start, end })
    }

    /// The window clipped to an image of `len` bytes at flash address 0, as offsets.
    #[must_use]
    pub fn within(&self, len: u64) -> Option<core::ops::Range<u64>> {
        let (s, e) = (u64::from(self.start), u64::from(self.end).min(len));
        (s < e).then_some(s..e)
    }
}

/// The stored checksum and the range it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoredSum {
    /// `u16le @ +0x170`.
    pub stored: u16,
    /// The inclusive end pointer at `+0x1FC`, when one is set (`None` for `FFFFFFFF`: through the last written byte).
    pub last: Option<u32>,
}

impl StoredSum {
    /// The stored checksum of a TIKU header (`head`: the image's first `0x200` bytes); `None` when the field reads
    /// `FFFF` and the word before it `FFFFFFFF` (WD2: no checksum stored).
    #[must_use]
    pub fn parse(head: &[u8]) -> Option<StoredSum> {
        let w = le_u32(head, STORED_SUM_AT)?;
        if w == 0xFFFF_FFFF {
            return None;
        }
        let stored = u16::try_from(w & 0xFFFF).ok()?;
        let ep = le_u32(head, END_POINTER_AT)?;
        Some(StoredSum {
            stored,
            last: (ep != 0xFFFF_FFFF).then_some(ep),
        })
    }

    /// The summed range as offsets of an image of `len` bytes: `[window start, last]` inclusive, as a half-open
    /// range of even length.
    #[must_use]
    pub fn range(&self, w: &Window, len: u64) -> Option<core::ops::Range<u64>> {
        let s = u64::from(w.start);
        let e = match self.last {
            Some(l) => u64::from(l).checked_add(1)?.min(len),
            None => len,
        };
        let e = e.saturating_sub(e.saturating_sub(s) % 2);
        (s < e).then_some(s..e)
    }
}

/// The 16-bit sum of `plain`'s little-endian halfwords over `range` (offsets), skipping every halfword that touches a
/// hole (`is_hole(off)`): Nokia's checksum when `plain` is the plaintext.
#[must_use]
pub fn sum16(plain: &[u8], range: core::ops::Range<u64>, holes: &[core::ops::Range<u64>]) -> u16 {
    let mut s = 0u16;
    let mut off = range.start;
    let mut h = holes.iter().peekable();
    while off.saturating_add(1) < range.end {
        while h.peek().is_some_and(|x| x.end <= off) {
            h.next();
        }
        if let Some(x) = h.peek()
            && x.start <= off.saturating_add(1)
            && off < x.end
        {
            off = x.end.saturating_add(x.end % 2);
            continue;
        }
        let v = usize::try_from(off).ok().and_then(|o| plain.get(o..o.checked_add(2)?));
        if let Some([lo, hi]) = v.map(|v| [v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0)]) {
            s = s.wrapping_add(u16::from_le_bytes([lo, hi]));
        }
        off = off.saturating_add(2);
    }
    s
}

/// The keys whose plaintext sums to `stored`, given the key-0 plaintext's bit counts over the summed range: with `n`
/// halfwords of which `ones[b]` have bit `b` set, the plaintext under `k` sums to `Σ_b 2^b · (k_b ? n − ones[b] :
/// ones[b])`, so every key is evaluated from 16 counts without decrypting. The candidates come back in key order;
/// several are common (when `n − 2·ones[b]` vanishes modulo `2^(16−b)`, bit `b` of the key does not move the sum), so
/// the caller ranks them.
#[must_use]
pub fn keys_for_sum(n: u64, ones: &[u64; 16], stored: u16) -> alloc::vec::Vec<Key> {
    let mut out = alloc::vec::Vec::new();
    // the sum's contribution of bit b with k_b = 0 and k_b = 1, modulo 2^16
    let mut c0 = [0u16; 16];
    let mut c1 = [0u16; 16];
    for (b, ((&o, z), w1)) in ones.iter().zip(c0.iter_mut()).zip(c1.iter_mut()).enumerate() {
        let w = 1u64 << b;
        *z = (o.wrapping_mul(w) & 0xFFFF) as u16;
        *w1 = (n.wrapping_sub(o).wrapping_mul(w) & 0xFFFF) as u16;
    }
    let base = c0.iter().fold(0u16, |a, &v| a.wrapping_add(v));
    for k in 0..=u16::MAX {
        let mut s = base;
        for b in 0..16 {
            if (k >> b) & 1 == 1 {
                s = s
                    .wrapping_sub(c0.get(b).copied().unwrap_or(0))
                    .wrapping_add(c1.get(b).copied().unwrap_or(0));
            }
        }
        if s == stored {
            out.push(Key::new(k));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{EN_BASIS, Key, SPEC, StoredSum, Window, keys_for_sum, sum16};
    use crate::lqc::{Engine, invert};

    #[test]
    fn de_inverts_en_on_every_halfword() {
        for x in 0..=u16::MAX {
            assert_eq!(SPEC.de(SPEC.en(x)), x);
            assert_eq!(SPEC.en(SPEC.de(x)), x);
        }
        for (i, &c) in EN_BASIS.iter().enumerate() {
            assert_eq!(SPEC.de(c), 1 << i);
        }
        for (j, &c) in invert(&EN_BASIS).iter().enumerate() {
            assert_eq!(SPEC.de(1 << j), c);
        }
    }

    #[test]
    fn the_block_form_equals_the_definition() {
        let e = Engine::new(&SPEC);
        let mut addr = 0u32;
        while addr < 0x0100_0000 {
            assert_eq!(e.a(addr), SPEC.a(addr), "{addr:#x}");
            addr = addr.wrapping_add(0x1_2346);
        }
        for addr in (0..0x4_0000u32).step_by(2) {
            assert_eq!(e.a(addr), SPEC.a(addr), "{addr:#x}");
        }
        assert_eq!(SPEC.a(0), 0, "no constant term");
    }

    #[test]
    fn halfwords_and_runs_round_trip_little_endian() {
        let k = Key::new(0x1357).expose();
        let e = Engine::new(&SPEC);
        let mut buf: [u8; 64] = core::array::from_fn(|i| (i as u8).wrapping_mul(29));
        let orig = buf;
        e.encrypt(&mut buf, 0x0003_FFF0, k);
        assert_ne!(buf, orig);
        for (i, hw) in buf.chunks_exact(2).enumerate() {
            let at = 0x0003_FFF0 + 2 * i as u32;
            let ct = u16::from_le_bytes([hw[0], hw[1]]);
            let pt = u16::from_le_bytes([orig[2 * i], orig[2 * i + 1]]);
            assert_eq!(
                ct,
                SPEC.en(pt ^ k) ^ SPEC.a(at),
                "across a block edge and the bit-18 term"
            );
            assert_eq!(SPEC.de(ct ^ SPEC.a(at)) ^ k, pt);
        }
        e.decrypt(&mut buf, 0x0003_FFF0, k);
        assert_eq!(buf, orig);
    }

    #[test]
    fn the_header_fields() {
        let mut h = [0xFFu8; 0x200];
        assert_eq!(Window::parse(&h), None);
        assert_eq!(StoredSum::parse(&h), None, "WD2 stores no sum");
        h[0x174..0x178].copy_from_slice(&0x200u32.to_le_bytes());
        h[0x178..0x17C].copy_from_slice(&0x8F_FFFCu32.to_le_bytes());
        h[0x16C..0x170].copy_from_slice(&[0xFF; 4]);
        h[0x170..0x174].copy_from_slice(&0x0000_1234u32.to_le_bytes());
        h[0x1FC..0x200].copy_from_slice(&0x7FFu32.to_le_bytes());
        let w = Window::parse(&h).unwrap();
        assert_eq!((w.start, w.end), (0x200, 0x8F_FFFC));
        assert_eq!(w.within(0x900), Some(0x200..0x900));
        let s = StoredSum::parse(&h).unwrap();
        assert_eq!((s.stored, s.last), (0x1234, Some(0x7FF)));
        assert_eq!(
            s.range(&w, 0x900),
            Some(0x200..0x800),
            "the end pointer is the inclusive last byte"
        );
        h[0x1FC..0x200].fill(0xFF);
        assert_eq!(StoredSum::parse(&h).unwrap().range(&w, 0x900), Some(0x200..0x900));
    }

    #[test]
    fn the_sum_skips_holes_and_the_key_set_holds_the_key() {
        let plain: alloc::vec::Vec<u8> = (0..0x400u32).map(|i| (i.wrapping_mul(13) >> 2) as u8).collect();
        let all = sum16(&plain, 0..0x400, &[]);
        let hole = 0x100..0x180;
        let some = sum16(&plain, 0..0x400, core::slice::from_ref(&hole));
        let gap = sum16(&plain, 0x100..0x180, &[]);
        assert_eq!(some.wrapping_add(gap), all);
        // the counts of a key-0 plaintext predict every key's sum
        let k0: alloc::vec::Vec<u16> = plain
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let key = 0xBEEFu16;
        let stored = k0.iter().fold(0u16, |s, &v| s.wrapping_add(v ^ key));
        let mut ones = [0u64; 16];
        for v in &k0 {
            for (b, o) in ones.iter_mut().enumerate() {
                *o += u64::from((v >> b) & 1);
            }
        }
        let keys = keys_for_sum(k0.len() as u64, &ones, stored);
        assert!(keys.contains(&Key::new(key)));
        for k in &keys {
            let s = k0.iter().fold(0u16, |s, &v| s.wrapping_add(v ^ k.expose()));
            assert_eq!(s, stored, "every candidate sums to the stored value");
        }
        let others = (0..=u16::MAX)
            .filter(|&k| k0.iter().fold(0u16, |s, &v| s.wrapping_add(v ^ k)) == stored)
            .count();
        assert_eq!(others, keys.len(), "and no other key does");
    }
}
