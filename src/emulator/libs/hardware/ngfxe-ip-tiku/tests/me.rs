// SPDX-License-Identifier: MPL-2.0

//! The motion estimation extension (`ngfxe_ip_tiku::hwe::me`) against the sums of absolute differences it must give,
//! through the code sequences of SPRU098's macros (appendix A) operand for operand as the core hands them over: the
//! integer searches at the distances 1, 2, 4 and 8 (`HWE_ME_1`, the A-DSP's at 0x81A37B; `HWE_ME_2`, `_4`, `_8`), and the
//! half-pel searches over the pixel interpolation's output (`HWE_ME_half_1`-`4`, the A-DSP's at 0x81891F, 0x8189B3,
//! 0x818A42 and 0x818ABA).

use ngfxe_ip_tiku::hwe::{Flow, Hwe, Op, Out};

/// A macro: its steps before the block, the block, its steps after. A step is its code (two hex digits) and how it
/// moves Xmem's pointer (AR0), Ymem's (AR1) and Cmem's (CDP) after reading through them: `+` by one, `T` by T0, `t` by
/// T1, `.` not at all; `xN` repeats it N times. The step `c` adds T2 to CDP. Every step is the dual MAC's data flow,
/// `ACx, ACy = copr(k8, ACx, ACy, Xmem, Ymem, Cmem)` with AC0 and AC1.
type Macro = [&'static str; 3];

/// The integer searches' block.
const ROWS: &str = "4E+++x6 4ET++ 4E+++ 4F+++x6 4F+T+ 4F+++";

/// `HWE_ME_1`, `HWE_ME_2`, `HWE_ME_4` and `HWE_ME_8`, the block 7 times, and the pixels their blocks begin at.
const INTEGER: [(Macro, [usize; 3]); 4] = [
    (
        [
            "54+.. 40+.+ 47+.+ 4F+.+x5 4F+++x2",
            "4E+++x5 4ET++ 4E+++x2 4F+++x5 4F+T+ 4F+++x2",
            "4E+++x8 49.+. 40...",
        ],
        [1, 2, 3],
    ),
    (
        ["58+.+ 43+.+ 47+.+ 4F+.+x5 4F+++", ROWS, "4E+++x8 4D.+. 49.+. 40..."],
        [0, 2, 4],
    ),
    (
        [
            "5A+.+ 43+.+x2 47+.+x2 4F+.+x3 4F+++",
            ROWS,
            "4E+++x8 4D.+.x2 49.+.x2 40...",
        ],
        [0, 4, 8],
    ),
    (
        ["5C+.+ 43+.+x4 47+.+x3 47+++", ROWS, "4E+++x8 4D.+.x4 49.+.x4 40..."],
        [0, 8, 16],
    ),
];

/// `HWE_ME_half_1` (two 16 x 16 candidates, the block 7 times) and `HWE_ME_half_2` (one).
const HALF_16: [Macro; 2] = [
    [
        "52t.+ 43t.+ 47t.+x6 47tt+",
        "46tt+x5 46Tt+ 46tt+x2 47tt+x5 47tT+ 47tt+x2",
        "46tt+x8 45.t. 40...",
    ],
    [
        "52t.+ 43t.+x7 43tt+",
        "42tt+x5 42Tt+ 42tt+x2 43tt+x5 43tT+ 43tt+x2",
        "42tt+x8 40...",
    ],
];

/// `HWE_ME_half_3` (two 8 x 8 candidates, the block 3 times) and `HWE_ME_half_4` (one).
const HALF_8: [Macro; 2] = [
    [
        "52t.+ 43t.+ 47t.+x2 c 47.t+",
        "46.t+x2 46Tt+ c 46t.+ 47t.+x2 47tT+ c 47.t+",
        "46.t+x4 45... 40...",
    ],
    [
        "52t.+ 43t.+x3 c 43.t+",
        "42.t+x2 42Tt+ c 42t.+ 43t.+x2 43tT+ c 43.t+",
        "42.t+x2 42.t. 42... 40...",
    ],
];

/// A memory of 16-bit words and the registers the macros run on.
struct Machine {
    m: Vec<u16>,
    /// AR0, AR1, CDP.
    p: [usize; 3],
    /// T0, T1, T2.
    t: [usize; 3],
    ac: [u64; 2],
}

impl Machine {
    /// Runs one step on `hwe` as the core runs its bundle.
    fn step(&mut self, hwe: &mut Hwe, step: &str) {
        if step == "c" {
            self.p[2] += self.t[2];
            return;
        }
        let code = u8::from_str_radix(&step[..2], 16).expect("code");
        let mut mem = [0; 3];
        for (i, md) in step[2..5].chars().enumerate() {
            mem[i] = self.m[self.p[i]];
            self.p[i] += match md {
                '+' => 1,
                'T' => self.t[0],
                't' => self.t[1],
                '.' => 0,
                _ => panic!("step {step}"),
            };
        }
        let o = hwe.run(&Op {
            code,
            flow: Flow::Dual,
            acx: self.ac[0],
            acy: self.ac[1],
            mem,
        });
        self.ac = [o.acx.expect("ACx"), o.acy.expect("ACy")];
    }

    /// Runs `m`, its block `times` times.
    fn run(&mut self, hwe: &mut Hwe, [before, block, after]: Macro, times: usize) {
        let steps = before
            .split_whitespace()
            .chain((0..times).flat_map(|_| block.split_whitespace()))
            .chain(after.split_whitespace());
        for step in steps {
            let (step, n) = step
                .split_once('x')
                .map_or((step, 1), |(s, n)| (s, n.parse().expect("count")));
            for _ in 0..n {
                self.step(hwe, step);
            }
        }
    }

    /// AD1, AD2 and AD3: AC0's halves and AC1's low half.
    fn errors(&self) -> [u64; 3] {
        [self.ac[0] & 0xFFFF, self.ac[0] >> 16 & 0xFFFF, self.ac[1] & 0xFFFF]
    }
}

/// Random pixels, `w` x `h`.
fn pixels(w: usize, h: usize, seed: &mut u32) -> Vec<Vec<u32>> {
    let mut next = || {
        *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (*seed >> 16) & 0xFF
    };
    (0..h).map(|_| (0..w).map(|_| next()).collect()).collect()
}

/// Puts `px` at word `at` of `m`, two pixels a word (the first the high byte).
fn put(m: &mut [u16], at: usize, px: &[Vec<u32>]) {
    for (y, row) in px.iter().enumerate() {
        for x in (0..row.len()).step_by(2) {
            m[at + y * row.len() / 2 + x / 2] = (row[x] << 8 | row[x + 1]) as u16;
        }
    }
}

/// Where the reference block goes, 16 x 16 packed.
const REF: usize = 0x1800;

#[test]
fn the_integer_searches_give_the_three_blocks_sads() {
    // a 48-pixel window, AR1 a line below AR0, T0 (48 - 15) as SPRU098's example 3-4 sets it; the blocks at the
    // macro's pixels from the line's word AR0 points at, every line below it
    let (w, h) = (48, 40);
    let mut seed = 3;
    let mut hwe = Hwe::new();
    for (i, (mac, at)) in INTEGER.iter().enumerate() {
        for case in 0..12 {
            let win = pixels(w, h, &mut seed);
            let rf = pixels(16, 16, &mut seed);
            let mut m = vec![0x5A5A; 0x2000];
            put(&mut m, 0, &win);
            put(&mut m, REF, &rf);
            let (w0, y0) = ((case * 5) % (w / 2 - 16 - at[2] / 2 + 1), (case * 7) % (h - 16));
            let mut x = Machine {
                m,
                p: [y0 * w / 2 + w0, (y0 + 1) * w / 2 + w0, REF],
                t: [w - 15, 0, 0],
                ac: [0x12_3456_789A, 0x0F_EDCB_A987],
            };
            x.run(&mut hwe, *mac, 7);
            let sad = |x0: usize| -> u64 {
                (0..16)
                    .flat_map(|r| (0..16).map(move |c| (r, c)))
                    .map(|(r, c)| u64::from(rf[r][c].abs_diff(win[y0 + r][x0 + c])))
                    .sum()
            };
            let want = at.map(|a| sad(2 * w0 + a));
            assert_eq!(x.errors(), want, "macro {i}, case {case}: word {w0}, line {y0}");
        }
    }
    assert_eq!(hwe.n_nops, 0);
}

/// A half-pel sample of `px` at (`hx`, `hy`) half-pels, H.263's interpolation with its rounding.
fn half(px: &[Vec<u32>], hx: usize, hy: usize) -> u32 {
    let (x, y) = (hx / 2, hy / 2);
    match (hx % 2, hy % 2) {
        (0, 0) => px[y][x],
        (1, 0) => (px[y][x] + px[y][x + 1] + 1) >> 1,
        (0, 1) => (px[y][x] + px[y + 1][x] + 1) >> 1,
        _ => (px[y][x] + px[y][x + 1] + px[y + 1][x] + px[y + 1][x + 1] + 2) >> 2,
    }
}

/// A candidate's place across and down, in half-pels.
type HalfPel = (isize, isize);

/// Where the interpolated MBE goes.
const MBE: usize = 0x1000;

/// The pixel interpolation's coder output for the 18 x 18 MBE whose pixel (1, 1) is `px`'s (`mx`, `my`): 17 line pairs of
/// 36 words, U U O O and then M M R R a long word, pair j of a line the MBE's columns 2j + 1 and 2j + 2; the outputs of
/// no use (U and M right of column 17, O and R right of 16) garbage.
fn interpolated(m: &mut [u16], px: &[Vec<u32>], mx: usize, my: usize) {
    // the MBE's column c of line pair r: U left of it, O at it, M left of it and below, R below it
    let at = |r: usize, c: usize, dx: usize, dy: usize| {
        if c > 16 + dx {
            0xA5
        } else {
            half(px, 2 * (mx + c) - 2 - dx, 2 * (my + r) - 2 + dy)
        }
    };
    for r in 0..17 {
        for j in 0..9 {
            let (c0, c1) = (2 * j + 1, 2 * j + 2);
            let word = |dx, dy| (at(r, c0, dx, dy) << 8 | at(r, c1, dx, dy)) as u16;
            let base = MBE + 36 * r + 2 * j;
            m[base] = word(1, 0);
            m[base + 1] = word(0, 0);
            m[base + 18] = word(1, 1);
            m[base + 19] = word(0, 1);
        }
    }
}

#[test]
fn the_half_pel_searches_give_the_candidates_sads() {
    // the candidates around a macroblock at half a pixel, as the A-DSP's driver calls the macros: AR0 at the U, M, O or R
    // lines (the vertical -1/2, 0 or +1/2), AR1 a line pair below, T0 = 42 (the 16 x 16s) or 64 (the 8 x 8s, with T1 = 2
    // and T2 = 4); AD1 the candidate at -1/2 across (or at 0), AD2 the one at +1/2
    let (w, h) = (48, 40);
    let mut seed = 4;
    let mut hwe = Hwe::new();
    for case in 0..8 {
        let px = pixels(w, h, &mut seed);
        let rf = pixels(16, 16, &mut seed);
        let (mx, my) = (9 + case % 4, 5 + case % 3);
        let mut m = vec![0x5A5A; 0x2000];
        put(&mut m, REF, &rf);
        interpolated(&mut m, &px, mx, my);
        let sad = |n: usize, bx: usize, by: usize, (dx, dy): (isize, isize)| -> u64 {
            (0..n)
                .flat_map(|r| (0..n).map(move |c| (r, c)))
                .map(|(r, c)| {
                    let hx = (2 * (mx + bx + c)) as isize + dx;
                    let hy = (2 * (my + by + r)) as isize + dy;
                    u64::from(rf[by + r][bx + c].abs_diff(half(&px, hx as usize, hy as usize)))
                })
                .sum()
        };
        // the lines and the candidates of AD1 and AD2
        let lines: [(usize, HalfPel, Option<HalfPel>, usize); 6] = [
            (0x12, (-1, -1), Some((1, -1)), 0),
            (0x24, (-1, 0), Some((1, 0)), 0),
            (0x36, (-1, 1), Some((1, 1)), 0),
            (0x13, (0, -1), None, 1),
            (0x25, (0, 0), None, 1),
            (0x37, (0, 1), None, 1),
        ];
        for (off, ad1, ad2, k) in lines {
            let mut x = Machine {
                m: m.clone(),
                p: [MBE + off, MBE + off + 36, REF],
                t: [42, 2, 0],
                ac: [0xFF_FFFF_FFFF; 2],
            };
            x.run(&mut hwe, HALF_16[k], 7);
            let e = x.errors();
            assert_eq!(e[0], sad(16, 0, 0, ad1), "16 x 16 at +{off:02X}, case {case}: AD1");
            if let Some(ad2) = ad2 {
                assert_eq!(e[1], sad(16, 0, 0, ad2), "16 x 16 at +{off:02X}, case {case}: AD2");
            }
            for b in 0..4 {
                let (bx, by) = (b % 2 * 8, b / 2 * 8);
                let a = MBE + off + bx + 36 * by;
                let mut x = Machine {
                    m: m.clone(),
                    p: [a, a + 36, REF + bx / 2 + 8 * by],
                    t: [64, 2, 4],
                    ac: [0xFF_FFFF_FFFF; 2],
                };
                x.run(&mut hwe, HALF_8[k], 3);
                let e = x.errors();
                assert_eq!(e[0], sad(8, bx, by, ad1), "8 x 8 {b} at +{off:02X}, case {case}: AD1");
                if let Some(ad2) = ad2 {
                    assert_eq!(e[1], sad(8, bx, by, ad2), "8 x 8 {b} at +{off:02X}, case {case}: AD2");
                }
            }
        }
    }
    assert_eq!(hwe.n_nops, 0);
}

#[test]
fn the_init_clears_and_the_rest_is_a_no_operation() {
    let mut hwe = Hwe::new();
    let op = |code, flow| Op {
        code,
        flow,
        acx: 0x12_3456_789A,
        acy: 0x0F_EDCB_A987,
        mem: [0x0102, 0x0304, 0x0506],
    };
    // before any init, a running code does nothing
    assert_eq!(hwe.run(&op(0x4E, Flow::Dual)), Out::default());
    // the init clears both accumulators
    let o = hwe.run(&op(0x54, Flow::Dual));
    assert_eq!((o.acx, o.acy), (Some(0), Some(0)));
    // every operator off: the accumulators as they were
    let o = hwe.run(&op(0x40, Flow::Dual));
    assert_eq!((o.acx, o.acy), (Some(0x3456_789A), Some(0xEDCB_A987)));
    // the distances SPRU098 does not give, and the other data flows, write nothing
    for (code, flow) in [
        (0x50, Flow::Dual),
        (0x56, Flow::Dual),
        (0x5E, Flow::Dual),
        (0x4E, Flow::Xy),
        (0x54, Flow::Acc),
    ] {
        assert_eq!(hwe.run(&op(code, flow)), Out::default(), "{code:02X} {flow:?}");
    }
    assert_eq!(hwe.n_nops, 6);
}
