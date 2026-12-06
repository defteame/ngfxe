// SPDX-License-Identifier: MPL-2.0

//! Where a build's DSP image keeps what the audio model reads. Only the addresses are here; every table is read at run
//! time from the DSP image in the MCU's flash, as [`crate::midi`] reads the song from the bank (the bank-peek back
//! door).
//!
//! The DSP's data word `W` of its flash window is MCU byte `0x01000000 + 2 (W − 0x400000)`, most significant byte first
//! (`ngfxe-fw-mcu::dsp`'s data view) \[C\]. A table the DSP's code reads in its RAM is read where its C runtime's
//! initialisation (`cinit`: records `[len][dst hi][dst lo | page]` then `len` words, from the table the reset handler's
//! `main` walks, `0x866D54` on 04.08) copies it from **\[C: a probe; the records the boot walker of
//! `ngfxe-fw-mcu::dsp::boot` reads\]**.
//!
//! **Which layout**: a build is recognised by its own bytes, not its name — [`find`] reads every table a layout names
//! and takes the first whose FNV-1a digest over those words is the one recorded here (a hash: no firmware byte is
//! kept). An image no layout fits gets none: HLE mode then sounds the synthesiser's words as they are. The six target
//! builds: family A's 04.08 and 06.34 (each its own layout), family B's four (one).
//!
//! **Which programs this stand-in knows**: each layout lists the DSP programs it was measured on, by identity
//! ([`Layout::programs`]: `ngfxe_digest::CodeId`, the SHA-256 of the program as its image holds it), the six target
//! builds'. [`knows`](crate::knows) answers from them: the stand-in is offered only for those programs. A run still
//! recognises its image by its words ([`find`]), so the list changes no sound.

use ngfxe_digest::CodeId;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64_u16_le};
use ngfxe_dsp::ports::McuPeek;

use super::fd::{BANDS, COS, CURVE, FADE, OVL, RAMP, SIN};
use super::fir::{TAPS2, WORDS1};
use super::v4::COEFS;

/// The MCU address of the DSP's data word `w` of its flash window, or `None` outside it.
#[must_use]
pub fn flash_mcu(w: u32) -> Option<u32> {
    let off = w.checked_sub(0x40_0000)?;
    (off < 0x40_0000).then(|| 0x0100_0000 + 2 * off)
}

/// Reads DSP flash words through the peek of the MCU's view.
pub struct Flash<'a, B: McuPeek + ?Sized>(pub &'a B);

impl<B: McuPeek + ?Sized> Flash<'_, B> {
    /// Word `w` of the flash window.
    #[must_use]
    pub fn word(&self, w: u32) -> Option<u16> {
        let a = flash_mcu(w)?;
        let mut b = [0u8; 2];
        self.0.peek(a, &mut b).then(|| u16::from_be_bytes(b))
    }

    /// `out.len()` words from `w`.
    pub fn words(&self, w: u32, out: &mut [u16]) -> Option<()> {
        for (k, o) in out.iter_mut().enumerate() {
            *o = self.word(w + k as u32)?;
        }
        Some(())
    }

    /// The flash word that initialises RAM word `ram` for `n` words, through the `cinit` table at `table`: the first
    /// record to data space covering them all.
    #[must_use]
    pub fn cinit(&self, table: u32, ram: u32, n: u32) -> Option<u32> {
        let page = table & !0xFFFF;
        let mut at = table & 0xFFFF;
        for _ in 0..2048 {
            let len = u32::from(self.word(page | at)?);
            if len == 0 {
                return None;
            }
            let w1 = u32::from(self.word(page | ((at + 1) & 0xFFFF))?);
            let w2 = u32::from(self.word(page | ((at + 2) & 0xFFFF))?);
            let dst = (w1 << 8) | (w2 >> 8);
            let data = (at + 3) & 0xFFFF;
            if w2 & 0xFF == 0 && ram >= dst && ram + n <= dst + len {
                return Some(page | (data + ram - dst));
            }
            at = (at + 3 + len) & 0xFFFF;
        }
        None
    }

    /// RAM words `ram..ram + out.len()` as the `cinit` table at `table` initialises them.
    pub fn ram(&self, table: u32, ram: u32, out: &mut [u16]) -> Option<()> {
        let src = self.cinit(table, ram, out.len() as u32)?;
        self.words(src, out)
    }
}

/// Family A's audio server: its set-up's tables in RAM, its stages' tables.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChainLayout {
    /// The audio modes' ids (RAM, 12 words) and their count (RAM, one word) (`0x42634C`).
    pub ids: u32,
    /// See [`ChainLayout::ids`].
    pub count: u32,
    /// Each mode's three settings words (RAM, `0x426380`).
    pub settings: u32,
    /// Each mode's stage-1 table (RAM, 32-bit data word addresses) and its words (RAM) (`0x866F21`).
    pub s1_ptrs: u32,
    /// See [`ChainLayout::s1_ptrs`].
    pub s1_lens: u32,
    /// Stage 2's coefficients (flash, 16 words; `0x833C44`).
    pub s2: u32,
    /// The analysis window's ramp (flash, 24) and the synthesis window's (flash, 12) (`0x8598C3`).
    pub win: u32,
    /// See [`ChainLayout::win`].
    pub win2: u32,
    /// The sine (RAM, 128) and cosine (RAM, 64) tables (the window's RAM + `0xD4`, + `0x154`).
    pub sin: u32,
    /// See [`ChainLayout::sin`].
    pub cos: u32,
    /// The bands' bins (flash, 6) and the fade (flash, 10) (`0x85DD99`, `0x85DDBA`).
    pub bands: u32,
    /// See [`ChainLayout::bands`].
    pub fade: u32,
    /// The five curve sets (flash, three bands' 4 words each, the bands' 4 words apart), by the profile
    /// ([`curve_set`]) (`0x85DDCC`).
    pub curves: [u32; 5],
}

/// A build's layout.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Layout {
    /// The `cinit` table (flash).
    pub cinit: u32,
    /// v4's interpolator's coefficients (RAM, 60 words).
    pub v4_coefs: u32,
    /// v4's gain and dither (its code's constants) and whether it halves the samples around its interpolator.
    pub v4_gain: i16,
    /// See [`Layout::v4_gain`].
    pub v4_dither: i16,
    /// See [`Layout::v4_gain`].
    pub v4_halve: bool,
    /// Family A's audio server.
    pub chain: Option<ChainLayout>,
    /// The digest of every word the layout names ([`Layout::digest_of`]).
    pub digest: u64,
    /// The DSP programs the layout was measured on, by identity; [`knows`](crate::knows) answers from them.
    pub programs: &'static [CodeId],
}

/// The curve set a profile (`F3/13`'s word, the FD descriptor's word `0x20`) selects (`0x85DDCC`, unsigned
/// comparisons): 0–1 the fifth, 2–3 the fourth, 4–5 the third, 8–9 the second, any other the first \[C\].
#[must_use]
pub const fn curve_set(profile: u16) -> usize {
    match profile {
        0 | 1 => 4,
        2 | 3 => 3,
        4 | 5 => 2,
        8 | 9 => 1,
        _ => 0,
    }
}

/// FNV-1a over words, each little-endian (`ngfxe_digest::fnv::fnv1a64_u16_le`,
/// `docs/formats/hash-folds.md#fnv-1a-64-over-little-endian-words`).
fn fnv(h: u64, words: &[u16]) -> u64 {
    words.iter().fold(h, |h, &w| fnv1a64_u16_le(h, w))
}

/// The modes a set-up table holds at most.
pub const MODES: usize = 12;

impl Layout {
    /// The digest of the words this layout names in the image behind `f`, or `None` when one cannot be read.
    pub fn digest_of<B: McuPeek + ?Sized>(&self, f: &Flash<'_, B>) -> Option<u64> {
        let mut h = FNV1A64_OFFSET;
        let mut v4 = [0u16; COEFS];
        f.ram(self.cinit, self.v4_coefs, &mut v4)?;
        h = fnv(h, &v4);
        if let Some(c) = &self.chain {
            let mut ids = [0u16; MODES];
            let mut count = [0u16; 1];
            let mut settings = [0u16; 3 * MODES];
            let mut ptrs = [0u16; 2 * MODES];
            let mut lens = [0u16; MODES];
            f.ram(self.cinit, c.ids, &mut ids)?;
            f.ram(self.cinit, c.count, &mut count)?;
            f.ram(self.cinit, c.settings, &mut settings)?;
            f.ram(self.cinit, c.s1_ptrs, &mut ptrs)?;
            f.ram(self.cinit, c.s1_lens, &mut lens)?;
            for x in [&ids[..], &count, &settings, &ptrs, &lens] {
                h = fnv(h, x);
            }
            for m in 0..MODES {
                let mut t = [0u16; WORDS1];
                let p = u32::from(ptrs[2 * m]) << 16 | u32::from(ptrs[2 * m + 1]);
                f.words(p, &mut t)?;
                h = fnv(h, &t);
            }
            let mut s2 = [0u16; TAPS2];
            let mut win = [0u16; RAMP];
            let mut win2 = [0u16; OVL];
            let mut sin = [0u16; SIN];
            let mut cos = [0u16; COS];
            let mut bands = [0u16; 2 * BANDS];
            let mut fade = [0u16; FADE];
            f.words(c.s2, &mut s2)?;
            f.words(c.win, &mut win)?;
            f.words(c.win2, &mut win2)?;
            f.ram(self.cinit, c.sin, &mut sin)?;
            f.ram(self.cinit, c.cos, &mut cos)?;
            f.words(c.bands, &mut bands)?;
            f.words(c.fade, &mut fade)?;
            for x in [&s2[..], &win, &win2, &sin, &cos, &bands, &fade] {
                h = fnv(h, x);
            }
            for &set in &c.curves {
                let mut cv = [0u16; BANDS * CURVE];
                f.words(set, &mut cv)?;
                h = fnv(h, &cv);
            }
        }
        Some(h)
    }
}

/// The layouts of the six target builds (addresses from their code; the digests from their dies).
pub const LAYOUTS: [Layout; 3] = [
    // family A, 04.08
    Layout {
        cinit: 0x43_B47F,
        v4_coefs: 0xE4FC,
        v4_gain: 0x2D4F,
        v4_dither: 0x0733,
        v4_halve: false,
        chain: Some(ChainLayout {
            ids: 0xE07A,
            count: 0xE086,
            settings: 0xE184,
            s1_ptrs: 0xE160,
            s1_lens: 0xE178,
            s2: 0x43_B43D,
            win: 0x43_B3EB,
            win2: 0x43_B403,
            sin: 0xDBC8,
            cos: 0xDC48,
            bands: 0x43_B36A,
            fade: 0x43_B45D,
            curves: [0x43_B37C, 0x43_B370, 0x43_B388, 0x43_B394, 0x43_B3A0],
        }),
        digest: 0xF43D_B3C4_4920_F355,
        programs: &[CodeId::of_hex(
            "c15c726b62790972404dce51c80a33cfb08b638b1219f22fa8b75a7955e199ff",
        )],
    },
    // family A, 06.34
    Layout {
        cinit: 0x43_B485,
        v4_coefs: 0xE512,
        v4_gain: 0x2D4F,
        v4_dither: 0x0733,
        v4_halve: true,
        chain: Some(ChainLayout {
            ids: 0xE090,
            count: 0xE09C,
            settings: 0xE19A,
            s1_ptrs: 0xE176,
            s1_lens: 0xE18E,
            s2: 0x43_B453,
            win: 0x43_B3F1,
            win2: 0x43_B409,
            sin: 0xDBDE,
            cos: 0xDC5E,
            bands: 0x43_B370,
            fade: 0x43_B463,
            curves: [0x43_B382, 0x43_B376, 0x43_B38E, 0x43_B39A, 0x43_B3A6],
        }),
        digest: 0x976D_1107_177A_A1A9,
        programs: &[CodeId::of_hex(
            "517612079484c6be58f5877395dfaadc3d5db2947e15fb19a8ab4e6714e209e7",
        )],
    },
    // family B, 03.10, 04.10, 04.20, 04.40
    Layout {
        cinit: 0x43_3976,
        v4_coefs: 0xCB50,
        v4_gain: 0x32D6,
        v4_dither: 0x16C8,
        v4_halve: false,
        chain: None,
        digest: 0xACDC_53A1_3D31_B8BB,
        programs: &[
            CodeId::of_hex("442fbe0994023db9919b1f0a3ec260876574db3620098213507d305c444ffeb4"),
            CodeId::of_hex("cd967d7dc0fdbb5554bcc6b477357fe29da2ac3333d893d52ee0cc463fc54048"),
            CodeId::of_hex("1d9196237e2e27a98865e002eecdaffdfc5f3eb513b058e70b5be771716ba437"),
            CodeId::of_hex("89a74a2eef9e83d918d7192b1e0ff5c48acdf0ccef73f60951e7086184325a5d"),
        ],
    },
];

/// The first of [`LAYOUTS`] whose digest the image behind `bank` gives, its index.
pub fn find<B: McuPeek + ?Sized>(bank: &B) -> Option<usize> {
    let f = Flash(bank);
    LAYOUTS
        .iter()
        .position(|l| l.digest_of(&f).is_some_and(|d| d == l.digest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// A flash window of words at MCU `0x01000000`.
    struct Img(Vec<u16>);

    impl McuPeek for Img {
        fn peek(&self, a: u32, out: &mut [u8]) -> bool {
            for (k, o) in out.iter_mut().enumerate() {
                let b = a as usize + k;
                let Some(w) = b.checked_sub(0x0100_0000).and_then(|x| self.0.get(x / 2)) else {
                    return false;
                };
                *o = if b.is_multiple_of(2) { (w >> 8) as u8 } else { *w as u8 };
            }
            true
        }
    }

    #[test]
    fn the_flash_window_is_word_addressed() {
        assert_eq!(flash_mcu(0x40_0000), Some(0x0100_0000));
        assert_eq!(flash_mcu(0x43_B47F), Some(0x0100_0000 + 2 * 0x3_B47F));
        assert_eq!(flash_mcu(0x3F_FFFF), None);
    }

    #[test]
    fn cinit_finds_the_record_that_covers_a_ram_word() {
        // table at word 0x400010: [3][0x00][0x1000 | 0] a b c, [2][0x00][0x2000 | 1 (I/O)] d e, [2][0x12][0x3400] f g, 0
        let mut img = alloc::vec![0u16; 0x40];
        let t = [
            3u16, 0x0010, 0x0000, 0xA, 0xB, 0xC, 2, 0x0020, 0x0001, 0xD, 0xE, 2, 0x0012, 0x3400, 0xF, 0x10, 0,
        ];
        img[0x10..0x10 + t.len()].copy_from_slice(&t);
        let f = Flash(&Img(img));
        // record 1: dst 0x1000
        assert_eq!(f.cinit(0x40_0010, 0x1001, 2), Some(0x40_0014));
        // record 2 is I/O: not data
        assert_eq!(f.cinit(0x40_0010, 0x2000, 1), None);
        // record 3: dst (0x12 << 8) | 0x34 = 0x1234
        let mut w = [0u16; 2];
        assert_eq!(f.ram(0x40_0010, 0x1234, &mut w), Some(()));
        assert_eq!(w, [0xF, 0x10]);
        // past a record
        assert_eq!(f.cinit(0x40_0010, 0x1002, 2), None);
    }

    #[test]
    fn the_stand_in_knows_the_programs_its_layouts_list_and_no_other() {
        use crate::knows;
        let listed: usize = LAYOUTS.iter().map(|l| l.programs.len()).sum();
        assert_eq!(listed, 6, "the six target builds' programs");
        for l in &LAYOUTS {
            for p in l.programs {
                assert!(knows(p));
                // each program is one layout's
                assert_eq!(LAYOUTS.iter().filter(|o| o.programs.contains(p)).count(), 1, "{p}");
            }
        }
        assert!(!knows(&CodeId([0; 32])));
        assert!(!knows(&CodeId::of_hex(
            "c15c726b62790972404dce51c80a33cfb08b638b1219f22fa8b75a7955e199fe"
        )));
    }

    #[test]
    fn the_profiles_curve_sets() {
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map(curve_set),
            [4, 4, 3, 3, 2, 2, 0, 0, 1, 1, 0]
        );
    }
}
