// SPDX-License-Identifier: MPL-2.0

//! The motion estimation extension (codes `010x xxxx`): the sums of absolute differences of a reference block and three
//! blocks of the search window at once, the encoder's block matching (SPRU098 chapter 3).
//!
//! **The arithmetic** \[R: US 6,930,689\]: an operator adds to its error the absolute differences of two reference
//! pixels and two search pixels, `Error(n) = Error(n-1) + |Pr(k) - Ps(m)| + |Pr(k+1) - Ps(m+1)|`, 8-bit pixels and
//! 16-bit errors, the errors kept in the accumulators' halves: AD1 in ACx's low half, AD2 in its high half, AD3 in
//! ACy's low half \[C: SPRU098 §3.4.2\].
//!
//! **The code** \[C: SPRU098 Tables 3-1 and 3-2\]: with bit 4 set it is the init, its bits 3-1 the distance between the
//! blocks (`001` the half-pel search's, `010` one pixel, `100` two, `101` four, `110` eight); with bit 4 clear, bits
//! 3-1 switch AD3, AD2 and AD1 on and bit 0 takes the search window's odd line (Xmem's) or its even line (Ymem's).
//! Every instruction reads two pixels of each line and two of the reference block (Cmem), in the dual MAC's data flow.
//! The A-DSP's code uses the distances one half (its four half-pel routines at 0x81891F-0x818B2B) and one (its
//! integer search's at 0x81A37B).
//!
//! **The registers, as far as the code relies on them** \[S\], after the patent's FIG. 19 (a 9-word register file for
//! the reference pixels, a word and a half of buffer for each line's):
//!
//! - An instruction adds the pixels the instructions before it read: the routines switch an operator on at the
//!   instruction after the one that reads its first pixels, and off after the one after its last.
//! - The operators compare the reference with a line from its first word's pixel `p`, `p + D` and `p + 2D`: `D` the
//!   distance (one pixel for the half-pel search, whose lines the pixel interpolation lays out a half-pel a byte), `p`
//!   1 at the distance 1 (SPRU098: its blocks begin at a word's second pixel) and 0 at the others.
//! - An operator at an odd pixel takes its pair across two words, the earlier's second pixel and the later's first (the
//!   patent's 8-bit delay), so one instruction later. Each operator takes the reference pair, and the line, of as many
//!   instructions back as it lags AD1: the routines switch AD2 and AD3 on and off that many instructions after AD1, and
//!   switch lines meanwhile.
//! - The init clears ACx, ACy and the registers; an operator switched off leaves its half alone, and the accumulators'
//!   guard bits read 0 (the errors are unsigned).

use ngfxe_emu_state::Visit;

use super::{Flow, Op, Out};

/// The reference words the register file keeps: the latest, and eight before it (the distance 8's AD3 lags AD1 by
/// eight instructions).
const REFS: usize = 9;

/// The init's bit.
const INIT: u8 = 1 << 4;

/// An operator's place in the pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    /// The instructions it lags AD1 by: its reference pair's and its line's.
    lag: usize,
    /// Whether it takes its pair across two words.
    across: bool,
}

/// The place of an operator at pixel `o`, the first's at pixel `p`: it adds its first pair the instruction after the one
/// that reads pixel `o + 1`.
const fn place(o: usize, p: usize) -> Place {
    Place {
        lag: o.div_ceil(2) - p.div_ceil(2),
        across: o % 2 == 1,
    }
}

/// The sum of the absolute differences of two pixel pairs, a pixel a byte.
const fn sad2(a: u16, b: u16) -> u16 {
    (a >> 8).abs_diff(b >> 8) + (a & 0xFF).abs_diff(b & 0xFF)
}

/// The extension's registers.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Me {
    /// The distance the last init gave (its bits 3-1); 0 before any.
    #[state]
    pub distance: u8,
    /// The reference words read, the latest first.
    #[state]
    pub refs: [u16; REFS],
    /// The odd line's words read (Xmem's), the latest first.
    #[state]
    pub odd: [u16; 2],
    /// The even line's (Ymem's).
    #[state]
    pub even: [u16; 2],
    /// The instructions' line bits, the latest in bit 0.
    #[state]
    pub lines: u16,
}

impl Me {
    /// Runs `op`; `None` for a code the extension does not take, a distance SPRU098 does not give, or a data flow other
    /// than the dual MAC's.
    pub fn run(&mut self, op: &Op) -> Option<Out> {
        if op.flow != Flow::Dual {
            return None;
        }
        let code = op.code & 0x1F;
        let [x, y, c] = op.mem;
        if code & INIT != 0 {
            let distance = (code >> 1) & 7;
            if !matches!(distance, 0b001 | 0b010 | 0b100 | 0b101 | 0b110) {
                return None;
            }
            *self = Me {
                distance,
                ..Me::default()
            };
            self.load(code, x, y, c);
            return Some(Out {
                acx: Some(0),
                acy: Some(0),
            });
        }
        // a coder's search runs millions a second: each distance has code of its own, its operators' places constants
        let errors = match self.distance {
            0b001 => self.errors::<0, 1>(code, op),
            0b010 => self.errors::<1, 1>(code, op),
            0b100 => self.errors::<0, 2>(code, op),
            0b101 => self.errors::<0, 4>(code, op),
            0b110 => self.errors::<0, 8>(code, op),
            _ => return None,
        };
        self.load(code, x, y, c);
        Some(Out {
            acx: Some(u64::from(errors[1]) << 16 | u64::from(errors[0])),
            acy: Some(op.acy & 0xFFFF_0000 | u64::from(errors[2])),
        })
    }

    /// The three errors after `op`: the first operator at pixel `P` of the line read, the others `D` and `2 D` behind it.
    fn errors<const P: usize, const D: usize>(&self, code: u8, op: &Op) -> [u16; 3] {
        [
            self.error(code & 2 != 0, const { place(P, P) }, code, op.acx as u16),
            self.error(code & 4 != 0, const { place(P + D, P) }, code, (op.acx >> 16) as u16),
            self.error(code & 8 != 0, const { place(P + 2 * D, P) }, code, op.acy as u16),
        ]
    }

    /// `error` with the differences the operator at `place` adds, where it is `on`.
    #[inline(always)]
    fn error(&self, on: bool, place: Place, code: u8, error: u16) -> u16 {
        if !on {
            return error;
        }
        let odd = if place.lag == 0 {
            code & 1
        } else {
            (self.lines >> (place.lag - 1)) as u8 & 1
        };
        let line = if odd != 0 { self.odd } else { self.even };
        let s = if place.across {
            line[1] << 8 | line[0] >> 8
        } else {
            line[0]
        };
        error.wrapping_add(sad2(self.refs[place.lag], s))
    }

    /// Takes in what an instruction read, and its line bit.
    fn load(&mut self, code: u8, x: u16, y: u16, c: u16) {
        self.refs.copy_within(0..REFS - 1, 1);
        self.refs[0] = c;
        self.odd = [x, self.odd[0]];
        self.even = [y, self.even[0]];
        self.lines = self.lines << 1 | u16::from(code & 1);
    }
}
