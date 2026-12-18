// SPDX-License-Identifier: MPL-2.0

//! The pixel interpolation extension (`ngfxe_ip_tiku::hwe::pi`) against H.263's half-pel interpolation, through the
//! code sequences of the A-DSP's routines operand for operand as the core hands them over: the coder's four, one for
//! each alignment of the 18 x 18 MBE (SPRU098's `HWE_PI_16x16_0`-`3`, appendix A; the A-DSP's at 0x818525, 0x818621,
//! 0x81871D and 0x818819), and the decoder's motion compensation (the A-DSP's at 0x81A3F1, its two variants).

use ngfxe_ip_tiku::hwe::{Flow, Hwe, Op};

/// A routine: its steps before the block, the block, its steps after. A step is its code (two hex digits), the long
/// word it reads (`a`/`A` through AR2, `b`/`B` through AR3; the capital adds T0 after, the small 2) and the long store
/// beside it (`<`/`{` through AR0, `>`/`}` through AR1; the brace adds T1 after, the other 2), which stores AC1 as the
/// bundle began. A step that reads is the `ADD dbl(Lmem), AC0, AC1` data flow, one that does not `AC1 = copr(k8, AC0,
/// AC1)`.
type Routine = [&'static str; 3];

/// The coder routines, for the MBE's alignment 0-3 in its first long word; the block runs 16 times.
const CODER: [Routine; 4] = [
    [
        "00a 10b 11 12 13a 10b 11 12 13a 10b 11 12< 13a> 10b< 11> 12< 13A>",
        "10B< 11a> 10b< 11> 12< 13a> 10b< 11> 12< 13a> 10b{ 11} 12< 13a> 10b< 11> 12< 13A>",
        "10B< 11> 10< 11> 12< 13> 10< 11> 12< 13> 10< 11>",
    ],
    [
        "00a 16b 17 12a 14b 15 13 12a 14b 15 13",
        "12a< 14b> 15< 13> 12A< 14B> 15< 13a> 16b< 17> 12a< 14b> 15< 13> 12a< 14b> 15{ 13}",
        "12a< 14b> 15< 13> 12a< 14b> 15< 13> 16< 17> 12< 14> 15< 13> 12< 14> 15< 13>",
    ],
    [
        "00a 18b 19a 10b 11 12 13a 10b 11 12 13a",
        "10b< 11> 12< 13A> 10B< 11> 12< 13a> 18b< 19a> 10b< 11> 12< 13a> 10b< 11> 12{ 13a}",
        "10b< 11> 12< 13a> 10b< 11> 12< 13> 18< 19> 10< 11> 12< 13> 10< 11> 12< 13>",
    ],
    [
        "00a 1Ab 1Ba 14b 15 13 12a 14b 15 13 12a 14b",
        "15< 13> 12a< 14b> 15A< 1CB> 1Da< 1Ab> 1Ba< 14b> 15< 13> 12a< 14b> 15< 13> 12a{ 14b}",
        "15< 13> 12a< 14b> 15a< 1Cb> 1Da< 1Ab> 1B< 14> 15< 13> 12< 14> 15< 13> 12< 14>",
    ],
];

/// The decoder routine's variants, for the alignments 0-1 and 2-3 (the second stores from one output later); the
/// block runs 15 times.
const DECODER: [Routine; 2] = [
    [
        "00a 10b 11a 10b 11a 10b 11a 10b< 11A< 10B< 11a<",
        "10b< 11a< 10b< 11a< 10b 11a 10b< 11A< 10B< 11a<",
        "12< 13< 12< 13<",
    ],
    [
        "00a 10b 11a 10b 11a 10b 11a 10b 11A< 10B< 11a<",
        "10b< 11a< 10b< 11a< 10b< 11a 10b 11A< 10B< 11a<",
        "12< 13< 12< 13< 12<",
    ],
];

/// A memory of 16-bit words and the registers the routines run on.
struct Machine {
    m: Vec<u16>,
    ar: [usize; 4],
    t0: usize,
    t1: usize,
    ac0: u64,
    ac1: u64,
}

impl Machine {
    /// Runs one step on `hwe` as the core runs its bundle.
    fn step(&mut self, hwe: &mut Hwe, step: &str) {
        let code = u8::from_str_radix(&step[..2], 16).expect("code");
        let (mut read, mut store) = (None, None);
        for c in step[2..].chars() {
            match c {
                'a' | 'A' => read = Some((2, c == 'A')),
                'b' | 'B' => read = Some((3, c == 'B')),
                '<' | '{' => store = Some((0, c == '{')),
                '>' | '}' => store = Some((1, c == '}')),
                _ => panic!("step {step}"),
            }
        }
        let stored = self.ac1;
        let mem = match read {
            Some((r, t0)) => {
                let a = self.ar[r];
                self.ar[r] = a + if t0 { self.t0 } else { 2 };
                [self.m[a], self.m[a + 1], 0]
            }
            None => [0; 3],
        };
        let o = hwe.run(&Op {
            code,
            flow: if read.is_some() { Flow::Long } else { Flow::Acc },
            acx: self.ac0,
            acy: self.ac1,
            mem,
        });
        if let Some((r, t1)) = store {
            let a = self.ar[r];
            self.ar[r] = a + if t1 { self.t1 } else { 2 };
            self.m[a] = (stored >> 16) as u16;
            self.m[a + 1] = stored as u16;
        }
        if let Some(v) = o.acy {
            self.ac1 = v;
        }
    }

    /// Runs `routine`, its block `times` times.
    fn routine(&mut self, hwe: &mut Hwe, [before, block, after]: Routine, times: usize) {
        let steps = before
            .split_whitespace()
            .chain((0..times).flat_map(|_| block.split_whitespace()))
            .chain(after.split_whitespace());
        for step in steps {
            self.step(hwe, step);
        }
    }
}

/// A frame of random pixels, `w` x `h`, at word 0 of a memory with room after it, two pixels a word (the first the
/// high byte).
fn frame(w: usize, h: usize, seed: &mut u32) -> (Vec<Vec<u32>>, Vec<u16>) {
    let mut next = || {
        *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (*seed >> 16) & 0xFF
    };
    let px: Vec<Vec<u32>> = (0..h).map(|_| (0..w).map(|_| next()).collect()).collect();
    let mut m = vec![0x5A5A; 0x2000];
    for (y, row) in px.iter().enumerate() {
        for x in (0..w).step_by(2) {
            m[y * w / 2 + x / 2] = (row[x] << 8 | row[x + 1]) as u16;
        }
    }
    (px, m)
}

/// Where the outputs go.
const DST: usize = 0x1000;

#[test]
fn the_coder_routines_lay_out_the_mbes_half_pels() {
    // each line pair of the MBE takes 36 words: its U and O pixels, U U O O a long word, then its M and R pixels, M M
    // R R; pair j of a line is the MBE's columns 2j + 1 and 2j + 2, and of a line's 36 outputs the first 33 are of use
    // (U and M left of the macroblock's 17 columns and one past, O and R at its 16)
    let (w, h) = (48, 40);
    let mut seed = 1;
    let mut hwe = Hwe::new();
    for (align, routine) in CODER.into_iter().enumerate() {
        for round in [1, 0] {
            let (px, m) = frame(w, h, &mut seed);
            let (x0, y0) = (8 + align, 4);
            let src = y0 * w / 2 + 4;
            let mut x = Machine {
                m,
                ar: [DST, DST + 18, src, src + w / 2],
                t0: w / 2 - 8 - if align == 3 { 2 } else { 0 },
                t1: 20,
                ac0: 0x24 | round << 4 | align as u64,
                ac1: 0x12_3456_789A,
            };
            x.routine(&mut hwe, routine, 16);
            let r = round as u32;
            let p = |row: usize, col: usize| px[y0 + row][x0 + col];
            let byte = |word: usize, k: usize| u32::from(x.m[word] >> (8 - 8 * k) & 0xFF);
            for rp in 0..17 {
                for j in 0..9 {
                    for k in 0..2 {
                        let c = 2 * j + k + 1;
                        let uo = DST + 36 * rp + 2 * j;
                        let at = format!("align {align}, rounding {round}, line pair {rp}, column {c}");
                        if c <= 17 {
                            let u = (p(rp, c - 1) + p(rp, c) + r) >> 1;
                            let mm = (p(rp, c - 1) + p(rp, c) + p(rp + 1, c - 1) + p(rp + 1, c) + 2 * r) >> 2;
                            assert_eq!(byte(uo, k), u, "U, {at}");
                            assert_eq!(byte(uo + 18, k), mm, "M, {at}");
                        }
                        if c <= 16 {
                            assert_eq!(byte(uo + 1, k), p(rp, c), "O, {at}");
                            assert_eq!(byte(uo + 19, k), (p(rp, c) + p(rp + 1, c) + r) >> 1, "R, {at}");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(hwe.n_nops, 0);
}

#[test]
fn the_decoder_routine_gives_h263s_prediction() {
    // a 16 x 16 block at the half-pel position (x2, y2), each vector the routine takes (a half-pel across, both, down),
    // each alignment of the source, both roundings: 16-bit pixels, row by row
    let (w, h) = (64, 48);
    let mut seed = 2;
    let mut hwe = Hwe::new();
    for case in 0..96 {
        let (px, m) = frame(w, h, &mut seed);
        let ((fx, fy), vector) = [((1, 0), 1), ((1, 1), 2), ((0, 1), 3)][case % 3];
        let x2 = 2 * (4 + (case / 3) % 8 + (case / 24) % 2 * 9) + fx;
        let y2 = 2 * (5 + (case / 3) % 5) + fy;
        let round = (case / 48) as u32 ^ 1;
        // the routine's set-up: the source from the pixel before the vector's, a long word aligned
        let (xs, ys) = ((x2 - 1) / 2, y2 / 2);
        let align = xs % 4;
        let src = ys * w / 2 + xs / 4 * 2;
        let mut x = Machine {
            m,
            ar: [DST, 0, src, src + w / 2],
            t0: w / 2 - 8,
            t1: 0,
            ac0: u64::from(round << 4 | vector << 2) | align as u64,
            ac1: 0x0F_EDCB_A987,
        };
        x.routine(&mut hwe, DECODER[align / 2], 15);
        let (bx, by) = (x2 / 2, y2 / 2);
        let p = |y: usize, x: usize| px[y][x];
        for i in 0..16 {
            for j in 0..16 {
                let (y, x0) = (by + i, bx + j);
                let want = match (fx, fy) {
                    (1, 0) => (p(y, x0) + p(y, x0 + 1) + round) >> 1,
                    (1, 1) => (p(y, x0) + p(y, x0 + 1) + p(y + 1, x0) + p(y + 1, x0 + 1) + 2 * round) >> 2,
                    _ => (p(y, x0) + p(y + 1, x0) + round) >> 1,
                };
                assert_eq!(
                    u32::from(x.m[DST + 16 * i + j]),
                    want,
                    "case {case}: ({x2}, {y2}) half-pels, rounding {round}, pixel ({j}, {i})"
                );
            }
        }
    }
    assert_eq!(hwe.n_nops, 0);
}
