// SPDX-License-Identifier: MPL-2.0

//! The pixel interpolation extension (codes `000x xxxx`): H.263's half-pel interpolation of a block, for the encoder's
//! search (coder mode) and its motion compensation (decoder mode) (SPRU098 chapter 4).
//!
//! **The arithmetic** \[R: US 6,930,689; C: SPRU098 §4.1\]: of a square of pixels `A B / C D`, `U = (A + B + r)/2`,
//! `M = (A + B + C + D + 2r)/4`, `R = (B + D + r)/2`, 8-bit pixels, `r` 1 with the rounding bit (`+1/2` LSB) and 0
//! without (truncation). In a line's terms, with `P(c)` its pixel `c` and `Q(c)` the line below's: `U(c) = (P(c-1) +
//! P(c) + r)/2` the half-pel left of `c` (the decoder's vector `[-1/2; 0]`), `M(c)` the square's centre left and below
//! (`[-1/2; -1/2]` from below), `R(c) = (P(c) + Q(c) + r)/2` below `c` (`[0; 1/2]`) \[C: SPRU098 §4.3.1's vectors\].
//!
//! **The code** \[C: SPRU098 Table 4-1; the A-DSP's routines at 0x818525-0x81891D (the coder's four, one an alignment)
//! and 0x81A3F1 (the decoder's)\]. Code `00` is the init: ACx bits 5-0 are the mode (1 the coder), the rounding, the
//! vector or output order (2 bits), the alignment (2 bits). The running codes `10`-`1D` load the upper or the lower
//! line's input register with a long word and the partial or the complete results register. The routines read the two
//! lines a long word (four pixels) at a time, one in each line's order, and store `ACy` beside the next instruction.
//!
//! **The registers, as far as the code relies on them** \[S\]:
//!
//! - An input register's load takes the long word the instruction before read: every upper load in the routines
//!   follows a read of the upper line and every lower load one of the lower line, which no other reading gives.
//! - A results load computes two output positions of the latest upper word: the first half (its pixels 0-1) or the
//!   second (2-3), and gives out what it computed a fixed number of results loads before: the routines throw away the
//!   first outputs (the pipe's launch, "not counted" in SPRU098's cycles) and exactly so many.
//! - In the coder mode the partial results are a line's U and original (O) pixels, the complete ones the M and R
//!   pixels between it and the line below, four 8-bit pixels an output, two of each kind (the alternate order the
//!   code asks for: `U U O O`, `M M R R`; the normal order interleaves them). A results load computes its kind's next
//!   two columns of the line, nine loads a line (the MBE's 18 columns); the codes `16`-`1B`, which the routines give a
//!   line's first load of each kind, start the next line. The partial results come out 4 loads late (5 at the
//!   alignment 3, whose lines take six long words), the complete ones 5.
//! - In the decoder mode both registers compute the one kind of pixel the vector names, two a load as 16-bit words, the
//!   complete results the first half and the partial the second; they come out 5 loads late, in load order. The
//!   alignment's low bit moves the pixels by one; its high bit, two pixels, is the routine's (the A-DSP's has a variant
//!   that stores from one output later).

use ngfxe_emu_state::Visit;

use super::{Flow, Op, Out, pair};

/// The words a line's ring keeps.
const WORDS: usize = 16;
/// The results a queue keeps.
const SLOTS: usize = 8;

/// The partial results' delay in the coder mode, in partial loads, for an MBE that takes five long words a line \[S:
/// the coder routines' first stored output\]; one more for six (the alignment 3).
pub const CODER_PARTIAL_DELAY: u32 = 4;
/// The complete results' delay in the coder mode, in complete loads.
pub const CODER_COMPLETE_DELAY: u32 = 5;
/// The delay in the decoder mode, in results loads of either kind.
pub const DECODER_DELAY: u32 = 5;
/// The coder mode's output pairs a line: the MBE's 18 columns, two a load \[C: SPRU098 §4.1.1, the 18 x 18 MBE\].
pub const PAIRS: u32 = 9;

/// The settings' bits (ACx at the init).
pub mod set {
    /// The coder mode (else the decoder's).
    pub const CODER: u8 = 1 << 5;
    /// The rounding: `+1/2` LSB (else truncation).
    pub const ROUND: u8 = 1 << 4;
    /// The vector (decoder) or the output order (coder): bits 3-2.
    pub const VECTOR_SHIFT: u8 = 2;
    /// The alignment: bits 1-0.
    pub const ALIGN: u8 = 3;
}

/// What a running code loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Loads {
    /// The upper line's input register.
    upper: bool,
    /// The lower line's.
    lower: bool,
    /// A results register: the complete (`true`) or the partial.
    results: Option<bool>,
}

/// A row of Table 4-1.
const fn l(upper: bool, lower: bool, complete: Option<bool>) -> Loads {
    Loads {
        upper,
        lower,
        results: complete,
    }
}

/// Table 4-1: what each running code loads \[C\]; `None` for a code outside it.
const fn loads(code: u8) -> Option<Loads> {
    Some(match code {
        0x10 => l(true, false, Some(true)),
        0x11 => l(false, true, Some(false)),
        0x12 => l(false, false, Some(true)),
        0x13 => l(false, false, Some(false)),
        0x14 => l(true, false, Some(false)),
        0x15 => l(false, true, Some(true)),
        0x16 => l(true, false, Some(true)),
        0x17 => l(false, true, Some(false)),
        0x18 => l(true, false, Some(true)),
        0x19 => l(false, true, Some(false)),
        0x1A => l(true, false, Some(false)),
        0x1B => l(false, true, Some(true)),
        0x1C => l(true, false, Some(false)),
        0x1D => l(false, true, Some(true)),
        _ => return None,
    })
}

/// A queue of computations: each the place of its two output pixels (the coder mode's pair index since the init; the
/// decoder mode's upper word index since the init, times two, plus its half).
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Queue {
    /// The places, a ring.
    #[state]
    pub slot: [u32; SLOTS],
    /// The computations queued since the init.
    #[state]
    pub n: u32,
}

impl Queue {
    /// Queues `s` and gives the one queued `delay` before, if any.
    fn push(&mut self, s: u32, delay: u32) -> Option<u32> {
        self.slot[self.n as usize % SLOTS] = s;
        self.n += 1;
        let back = self.n.checked_sub(delay + 1)?;
        Some(self.slot[back as usize % SLOTS])
    }

    /// The place the next coder computation takes: the next pair, or a line's first where the code's style starts one
    /// (styles 2-4, `16`-`1B`, which the routines give each line's first pair).
    fn next_pair(&self, starts_line: bool) -> u32 {
        let n = self.n_pairs();
        if starts_line && !n.is_multiple_of(PAIRS) {
            n.div_ceil(PAIRS) * PAIRS
        } else {
            n
        }
    }

    /// The pairs placed so far (the last place, plus one).
    fn n_pairs(&self) -> u32 {
        if self.n == 0 {
            0
        } else {
            self.slot[(self.n - 1) as usize % SLOTS] + 1
        }
    }
}

/// The extension's registers.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pi {
    /// The settings the last init gave (ACx bits 5-0).
    #[state]
    pub settings: u8,
    /// The long word the last read gave, which the next input load takes.
    #[state]
    pub latch: u32,
    /// The upper line's words loaded since the init, a ring.
    #[state]
    pub upper: [u32; WORDS],
    /// How many.
    #[state]
    pub n_upper: u32,
    /// The lower line's.
    #[state]
    pub lower: [u32; WORDS],
    /// How many.
    #[state]
    pub n_lower: u32,
    /// The partial results queued (the coder mode's), or every result (the decoder mode's).
    #[state]
    pub partial: Queue,
    /// The complete results queued (the coder mode's).
    #[state]
    pub complete: Queue,
}

/// Pixel `i` (0-3, the first the long word's most significant byte) of a long word.
const fn byte(w: u32, i: usize) -> u32 {
    (w >> (24 - 8 * i)) & 0xFF
}

impl Pi {
    /// Runs `op`; `None` for a code the extension does not take.
    pub fn run(&mut self, op: &Op) -> Option<Out> {
        let read = (op.flow == Flow::Long).then(|| u32::from(op.mem[0]) << 16 | u32::from(op.mem[1]));
        if op.code & 0x10 == 0 {
            // the init: the settings from ACx, everything else from the start
            *self = Pi {
                settings: (op.acx & 0x3F) as u8,
                latch: read.unwrap_or(0),
                ..Pi::default()
            };
            return Some(Out::default());
        }
        let l = loads(op.code)?;
        if l.upper {
            self.upper[self.n_upper as usize % WORDS] = self.latch;
            self.n_upper += 1;
        }
        if l.lower {
            self.lower[self.n_lower as usize % WORDS] = self.latch;
            self.n_lower += 1;
        }
        if let Some(w) = read {
            self.latch = w;
        }
        let Some(complete) = l.results else {
            return Some(Out::default());
        };
        let coder = self.settings & set::CODER != 0;
        let out = if coder {
            // styles 2-4 start a line (the routines' codes 16-1B, at each line's first pair)
            let starts = (0x16..=0x1B).contains(&op.code);
            let six = self.settings & set::ALIGN == 3;
            if complete {
                let s = self.complete.next_pair(starts);
                self.complete
                    .push(s, CODER_COMPLETE_DELAY)
                    .map(|s| self.coder_output(s, true))
            } else {
                let s = self.partial.next_pair(starts);
                self.partial
                    .push(s, CODER_PARTIAL_DELAY + u32::from(six))
                    .map(|s| self.coder_output(s, false))
            }
        } else {
            let s = 2 * self.n_upper + u32::from(!complete);
            self.partial.push(s, DECODER_DELAY).map(|s| self.decoder_output(s))
        };
        Some(Out {
            acx: None,
            acy: Some(out.unwrap_or(0)),
        })
    }

    /// The rounding's `r`.
    const fn r(&self) -> u32 {
        (self.settings >> 4) as u32 & 1
    }

    /// Pixel `c` (from -4) of the upper or the lower line, relative to the first pixel of the word loaded `word`-th
    /// since the init (from 1; 0 for one never loaded or no longer kept).
    fn pixel(&self, lower: bool, word: u32, c: i32) -> u32 {
        let (ring, n) = if lower {
            (&self.lower, self.n_lower)
        } else {
            (&self.upper, self.n_upper)
        };
        let index = i64::from(word) - 1 + i64::from(c.div_euclid(4));
        if index < 0 || index >= i64::from(n) || i64::from(n) - index > WORDS as i64 {
            return 0;
        }
        byte(ring[index as usize % WORDS], c.rem_euclid(4) as usize)
    }

    /// `U(c)`, the half-pel left of the upper line's `c`.
    fn u(&self, word: u32, c: i32) -> u32 {
        (self.pixel(false, word, c - 1) + self.pixel(false, word, c) + self.r()) >> 1
    }

    /// `M(c)`, the centre left of `c` between the upper and the lower line.
    fn m(&self, word: u32, c: i32) -> u32 {
        let p = |lower, c| self.pixel(lower, word, c);
        (p(false, c - 1) + p(false, c) + p(true, c - 1) + p(true, c) + 2 * self.r()) >> 2
    }

    /// `R(c)`, the half-pel between the upper and the lower line at `c`.
    fn rr(&self, word: u32, c: i32) -> u32 {
        (self.pixel(false, word, c) + self.pixel(true, word, c) + self.r()) >> 1
    }

    /// A coder output of pair `s` (since the init): `U U O O` (partial) or `M M R R` (complete) in the alternate
    /// order, `U O U O` or `M R M R` in the normal one, a pixel a byte. Pair `j` of a line takes the MBE's columns `2j +
    /// 1` and `2j + 2`, the macroblock's `2j` and `2j + 1`, as the decoder mode takes the pixel after the alignment's
    /// first (the motion estimation's routines read the U and M pixels left of the macroblock's columns, its O and R
    /// pixels at them, from each line's first word); the MBE lies the alignment's pixels into the line's first long
    /// word, and a line takes five long words, six at the alignment 3 \[C: the routines' reads\]. Of a line's 36
    /// outputs the first 33 are of use, as SPRU098 has it: U left of the macroblock's 17 columns and one past, O at its
    /// 16.
    fn coder_output(&self, s: u32, complete: bool) -> u64 {
        let a = u32::from(self.settings & set::ALIGN);
        let words = 5 + u32::from(a == 3);
        let (line, j) = (s / PAIRS, s % PAIRS);
        let first = line * words + 1;
        let c0 = (a + 2 * j + 1) as i32;
        let (x, y): ([u32; 2], [u32; 2]) = if complete {
            (
                [self.m(first, c0), self.m(first, c0 + 1)],
                [self.rr(first, c0), self.rr(first, c0 + 1)],
            )
        } else {
            (
                [self.u(first, c0), self.u(first, c0 + 1)],
                [self.pixel(false, first, c0), self.pixel(false, first, c0 + 1)],
            )
        };
        let alternate = (self.settings >> set::VECTOR_SHIFT) & 3 != 0;
        let px = if alternate {
            [x[0], x[1], y[0], y[1]]
        } else {
            [x[0], y[0], x[1], y[1]]
        };
        pair((px[0] << 8 | px[1]) as u16, (px[2] << 8 | px[3]) as u16)
    }

    /// A decoder output of place `s`: the two pixels of the vector's kind, of the half `s % 2` of the upper word `s /
    /// 2`, a 16-bit word each.
    fn decoder_output(&self, s: u32) -> u64 {
        let (word, half) = (s / 2, s % 2);
        let c0 = 2 * half as i32 + i32::from(self.settings & 1) + 1;
        let px = |c| match (self.settings >> set::VECTOR_SHIFT) & 3 {
            1 => self.u(word, c),
            2 => self.m(word, c),
            3 => self.rr(word, c),
            _ => self.pixel(false, word, c),
        };
        pair(px(c0) as u16, px(c0 + 1) as u16)
    }
}
