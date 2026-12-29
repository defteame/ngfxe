// SPDX-License-Identifier: MPL-2.0

//! The addressing modes against SPRU371F chapter 6 (the circular-buffer Examples 6-1..6-3, the bit-reverse
//! modes §6.5.3.9-10, the direct, absolute and indirect forms) and SPRU375G Table 6-2, in both page models: under
//! `Lead3Mdp` an AR0-AR5 address takes its page from MDP05, AR6/AR7 from MDP67, CDP, DP-direct and `abs16` from MDP,
//! and the stack from page 0 (US 6,658,578 [R]).

mod support;

use ngfxe_c55x_ref::model::mmr::st_read;
use ngfxe_c55x_ref::model::regs::{self, Reg};
use ngfxe_c55x_ref::model::status::{self, Flag, protected_mask};
use ngfxe_c55x_ref::shared::{Lines, MachineState, Memory, Outcome, PageModel, Stop};
use support::*;

const R: PageModel = PageModel::Rev2;
const L3: PageModel = PageModel::Lead3Mdp;
const BOTH: [PageModel; 2] = [R, L3];

/// A memory whose words hold their own address's low 16 bits plus 0x5000 over `base..base + n`.
fn tagged(base: u32, n: u32) -> Memory {
    let mut m = Memory::new(0x5EED);
    for a in base..base + n {
        m.set_data(a, 0x5000 ^ (a as u16));
    }
    m
}

fn tag(a: u32) -> u16 {
    0x5000 ^ (a as u16)
}

/// Sets ARn's page (Rev2: ARnH; Lead3: MDP05 or MDP67).
fn ar_page(model: PageModel, st: &mut MachineState, n: usize, page: u8) {
    match model {
        PageModel::Rev2 => st.arh[n] = page,
        PageModel::Lead3Mdp if n < 6 => st.mdp05 = page,
        PageModel::Lead3Mdp => st.mdp67 = page,
    }
}

/// `dst = Smem` (row 229) over `smem` (and its extension), stepped `n` times; the values loaded and the machine.
fn loads(
    model: PageModel,
    st: MachineState,
    mem: Memory,
    dst: u32,
    smem: &[u32],
    n: usize,
) -> (Vec<u16>, MachineState) {
    let mut vals = vec![dst];
    vals.extend_from_slice(smem);
    let one = enc(model, 229, &vals);
    let code: Vec<u8> = (0..n).flat_map(|_| one.clone()).collect();
    let mut m = machine(model, st, mem, &code);
    let mut got = Vec::new();
    for _ in 0..n {
        step_ok(&mut m);
        got.push(match dst {
            4..=7 => m.st.t[dst as usize - 4],
            8..=15 => m.st.ar[dst as usize - 8],
            _ => m.st.ac[dst as usize] as u16,
        });
    }
    (got, m.st)
}

/// SPRU371F Example 6-1 (p. 6-111): BK03 = 3, AR1LC = 1, AR1's page 01, BSA01 = 0A02h, AR1 = 0: `*AR1+` reads
/// 010A02h, 010A03h, 010A04h, 010A02h and leaves AR1 = 1, 2, 0, 1.
#[test]
fn spru371f_example_6_1() {
    for model in BOTH {
        let mut st = state(model);
        st.bk[0] = 3;
        st.bsa[0] = 0x0A02;
        ar_page(model, &mut st, 1, 0x01);
        setf(model, &mut st, Flag::Arlc(1), true);
        let mut ars = Vec::new();
        let mut got = Vec::new();
        let mut s = st;
        for _ in 0..4 {
            let (v, after) = loads(model, s, tagged(0x01_0A00, 8), tr(0), &[ar_inc(1)], 1);
            got.push(v[0]);
            ars.push(after.ar[1]);
            s = after;
            s.pc = CODE;
        }
        assert_eq!(
            got,
            vec![tag(0x01_0A02), tag(0x01_0A03), tag(0x01_0A04), tag(0x01_0A02)],
            "{model:?}"
        );
        assert_eq!(ars, vec![1, 2, 0, 1], "{model:?}");
    }
}

/// SPRU371F Examples 6-2 and 6-3 (p. 6-112): BK03 = 3 on an aligned pointer (AR1 = 0A01h): 0A01h, 0A02h, 0A00h,
/// with BSA01 = 0 and then 2 added.
#[test]
fn spru371f_examples_6_2_6_3() {
    for model in BOTH {
        for bsa in [0u16, 2] {
            let mut st = state(model);
            st.bk[0] = 3;
            st.bsa[0] = bsa;
            st.ar[1] = 0x0A01;
            ar_page(model, &mut st, 1, 0x01);
            setf(model, &mut st, Flag::Arlc(1), true);
            let (got, after) = loads(model, st, tagged(0x01_0A00, 8), tr(0), &[ar_inc(1)], 3);
            let b = u32::from(bsa);
            assert_eq!(
                got,
                vec![tag(0x01_0A01 + b), tag(0x01_0A02 + b), tag(0x01_0A00 + b)],
                "{model:?} BSA01 {bsa}"
            );
            assert_eq!(after.ar[1], 0x0A01);
        }
    }
}

/// SPRU371F §6.11.3: with C54CM = 1 BK03 serves every auxiliary register (AR5 here, BK47 left 0).
#[test]
fn c54cm_bk03_serves_every_ar() {
    let mut st = state(R);
    st.bk = [3, 0, 0];
    st.ar[5] = 0x0A02;
    st.arh[5] = 1;
    setf(R, &mut st, Flag::C54cm, true);
    setf(R, &mut st, Flag::Arlc(5), true);
    let (got, after) = loads(R, st, tagged(0x01_0A00, 8), tr(0), &[ar_inc(5)], 2);
    assert_eq!(got, vec![tag(0x01_0A02), tag(0x01_0A00)]);
    assert_eq!(after.ar[5], 0x0A01);
}

/// SPRU375G pp. 5-87, 5-175: `circular()` makes every pointer circular, `linear()` every pointer linear, whatever
/// ST2 says.
#[test]
fn circular_and_linear_qualifiers() {
    for (lc, qual, want) in [(false, enc(R, 224, &[]), 0x0A00u16), (true, enc(R, 223, &[]), 0x0A03)] {
        let mut st = state(R);
        st.bk[0] = 3;
        st.ar[1] = 0x0A02;
        st.arh[1] = 1;
        setf(R, &mut st, Flag::Arlc(1), lc);
        let code = [enc(R, 229, &[tr(0), ar_inc(1)]), qual.clone()].concat();
        let mut m = machine(R, st, tagged(0x01_0A00, 8), &code);
        step_ok(&mut m);
        assert_eq!((m.st.t[0], m.st.ar[1]), (tag(0x01_0A02), want), "qualifier {qual:02x?}");
    }
}

/// A circular step past what one correction brings back into the index's bits stops: no source has it. A buffer of no
/// words holds the pointer to nothing, and it moves linearly (the delta register's `R2-CIRC-ZERO` [D]).
#[test]
fn a_step_past_the_index_bits_stops_and_one_in_a_buffer_of_none_is_linear() {
    let step = |bk: u16, t0: u16| {
        let mut st = state(R);
        st.bk[0] = bk;
        st.t[0] = t0;
        st.ar[1] = 0x0A01;
        st.arh[1] = 1;
        setf(R, &mut st, Flag::Arlc(1), true);
        let mut m = machine(R, st, tagged(0x01_0A00, 8), &enc(R, 229, &[tr(1), ar_t0(1)]));
        (m.step(&Lines::default()), m.st.t[1], m.st.ar[1])
    };
    // BK = 3, two bits, index 1: 1 + 5 - 3 = 3 is their last, 1 + 6 - 3 = 4 past them; 1 - 4 + 3 = 0, 1 - 5 + 3 below 0
    assert_eq!(step(3, 5), (Outcome::Retired, tag(0x01_0A01), 0x0A03));
    assert_eq!(step(3, 0xFFFC), (Outcome::Retired, tag(0x01_0A01), 0x0A00));
    for t0 in [6, 0xFFFB] {
        assert!(
            matches!(step(3, t0).0, Outcome::Stop(Stop::Unspecified { .. })),
            "T0 {t0:04X}"
        );
    }
    assert_eq!(step(0, 5), (Outcome::Retired, tag(0x01_0A01), 0x0A06));
    assert_eq!(step(0, 0xFFFC), (Outcome::Retired, tag(0x01_0A01), 0x09FD));
}

/// SPRU371F §6.11.2 bounds offsets and "a programmed amount (supplied by a constant or by T0, AR0, or T1)" by BK - 1;
/// the fixed +/-1 of `*ARn+` is none, so a buffer of one word wraps it back to index 0, and T0 = BK = 1 does the same
/// (the delta register's `R2-CIRC-STEP` [D]).
#[test]
fn circular_fixed_steps_and_programmed_ones() {
    let run = |bk: u16, t0: u16, ar1: u16, mode: u32| {
        let mut st = state(R);
        (st.bk[0], st.t[0], st.ar[1], st.arh[1]) = (bk, t0, ar1, 1);
        setf(R, &mut st, Flag::Arlc(1), true);
        let mut m = machine(R, st, tagged(0x01_0A00, 8), &enc(R, 229, &[tr(1), mode]));
        let o = m.step(&Lines::default());
        (o, m.st.ar[1])
    };
    assert_eq!(run(1, 0, 0x0A00, ar_inc(1)), (Outcome::Retired, 0x0A00));
    assert_eq!(run(1, 1, 0x0A00, ar_t0(1)), (Outcome::Retired, 0x0A00));
}

/// The delta register's `L3-CIRC-INDEX` and `R2-CIRC-INDEX` (adopted [D]): a circular pointer's index may be anywhere.
/// `*AR1` is BSA01 + AR1 for index 41 of 32 words, index 9 of 8 and a buffer of none; a move corrects once (US
/// 6,363,470's Table 2 [R]): 41 + 1 - 32 = 10, 41 - 1 = 40 left alone, a step of 0 compared too (41 - 32 = 9), 400h of
/// 400h words back by 40h without a correction. A step of the whole buffer, up or down, is corrected back to where it
/// began (`L3-CIRC-STEP`, `R2-CIRC-STEP`). A longer one stops under the Lead3; under revision 2 it is corrected once and
/// stops where that leaves the index's bits. A move with BK = 0 stops under the Lead3.
#[test]
fn a_circular_pointer_is_held_to_no_range() {
    let run = |model: PageModel, bk: u16, t0: u16, ar1: u16, mode: u32| {
        let mut st = state(model);
        (st.bk[0], st.bsa[0], st.t[0], st.ar[1]) = (bk, 0x0A00, t0, ar1);
        ar_page(model, &mut st, 1, 1);
        setf(model, &mut st, Flag::Arlc(1), true);
        let mut m = machine(model, st, tagged(0x01_0A00, 0x1400), &enc(model, 229, &[tr(1), mode]));
        let o = m.step(&Lines::default());
        (o, m.st.t[1], m.st.ar[1])
    };
    let stops = |model, bk, t0, mode| {
        assert!(
            matches!(
                run(model, bk, t0, 0x29, mode).0,
                Outcome::Stop(Stop::Unspecified { .. })
            ),
            "{model:?}: BK {bk}, T0 {t0:04X}"
        );
    };
    for model in BOTH {
        for bk in [32, 8, 0] {
            assert_eq!(
                run(model, bk, 0, 0x29, ar(1)),
                (Outcome::Retired, tag(0x0A29), 0x29),
                "{model:?}: BK {bk}"
            );
        }
        for (bk, t0, from, mode, after) in [
            (32u16, 0u16, 0x29u16, ar_inc(1), 10u16),
            (32, 0xFFFF, 0x29, ar_t0(1), 40),
            (32, 0, 0x29, ar_t0(1), 9),
            (33, 32, 0x123F, ar_t0(1), 0x123E),
            (0x400, 0xFFC0, 0x400, ar_t0(1), 0x3C0),
        ] {
            assert_eq!(
                run(model, bk, t0, from, mode),
                (Outcome::Retired, tag(0x0A00 + u32::from(from)), after),
                "{model:?}: BK {bk}, T0 {t0:04X}, AR1 {from:04X}"
            );
        }
        for t0 in [41, 0xFFD7] {
            assert_eq!(
                run(model, 41, t0, 0x1200, ar_t0(1)),
                (Outcome::Retired, tag(0x1C00), 0x1200),
                "{model:?}: T0 {t0:04X}"
            );
        }
    }
    // a music decoder's 402h in a ring of 400h words (revision 2): two words back from 60h and from 2, and up from the
    // ring's last word to a word past its end; index 41 of 32 words by 33 is 42, by 55 past its six bits, 1 by -402h
    // below 0
    for (bk, t0, from, after) in [
        (0x400, 0xFBFE, 0x060, 0x05E),
        (0x400, 0xFBFE, 0x002, 0x000),
        (0x400, 0x0402, 0x3FF, 0x401),
        (32, 33, 0x29, 0x2A),
    ] {
        assert_eq!(
            run(R, bk, t0, from, ar_t0(1)),
            (Outcome::Retired, tag(0x0A00 + u32::from(from)), after),
            "BK {bk}, T0 {t0:04X}, AR1 {from:04X}"
        );
    }
    stops(R, 32, 55, ar_t0(1));
    assert!(matches!(
        run(R, 0x400, 0xFBFE, 1, ar_t0(1)).0,
        Outcome::Stop(Stop::Unspecified { .. })
    ));
    stops(L3, 32, 33, ar_t0(1));
    stops(L3, 0, 0, ar_inc(1));
}

/// SPRU371F §6.5.3.9: `*(AR4 + T0B)` with T0 = 8 visits a 16-point FFT's bit-reversed order; §6.5.3.10 steps back.
#[test]
fn bit_reverse() {
    for model in BOTH {
        let mut st = state(model);
        st.ar[4] = 0x0100;
        st.t[0] = 8;
        ar_page(model, &mut st, 4, 1);
        let (got, after) = loads(model, st, tagged(0x01_0100, 16), tr(2), &[4 << 5 | 0x1D], 8);
        let order = [0u32, 8, 4, 12, 2, 10, 6, 14];
        let want: Vec<u16> = order.iter().map(|o| tag(0x01_0100 + o)).collect();
        assert_eq!(got, want, "{model:?}");
        assert_eq!(after.ar[4], 0x0101);
        let mut back = after;
        back.pc = CODE;
        let (_, after) = loads(model, back, tagged(0x01_0100, 16), tr(2), &[4 << 5 | 0x1F], 8);
        assert_eq!(after.ar[4], 0x0100, "{model:?}");
    }
}

/// SPRU371F §6.5.3.9 note: a bit-reverse operand on a circular pointer adds BSA. The delta register's `L3-REV-CIRC` and
/// `R2-REV-CIRC` (adopted [D]): the pointer moves with reverse carry as a linear one does and is held to no buffer, the
/// address BSA plus its value before the move -- `*(AR4 + T0B)` with T0 = 8 walks a 16-word buffer in bit-reversed
/// order, and an index past BK runs, or BK = 0; a sum past FFFFh stops.
#[test]
fn bit_reverse_on_a_circular_pointer() {
    let rev = 4 << 5 | 0x1D; // *(AR4 + T0B)
    for model in BOTH {
        // AR4 circular at `ar4` in a buffer of `bk` words at BSA45 = 0100h, page 1
        let circ = |ar4: u16, bk: u16| {
            let mut st = state(model);
            (st.ar[4], st.t[0], st.bk[1], st.bsa[2]) = (ar4, 8, bk, 0x0100);
            ar_page(model, &mut st, 4, 1);
            setf(model, &mut st, Flag::Arlc(4), true);
            st
        };
        let (got, after) = loads(model, circ(0x0003, 16), tagged(0x01_0100, 16), tr(2), &[rev], 1);
        assert_eq!((got[0], after.ar[4]), (tag(0x01_0103), 0x000B), "{model:?}");
        let (got, after) = loads(model, circ(0, 16), tagged(0x01_0100, 16), tr(2), &[rev], 16);
        let order = [0u32, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15];
        let want: Vec<u16> = order.iter().map(|o| tag(0x01_0100 + o)).collect();
        assert_eq!((got, after.ar[4]), (want, 0), "{model:?}");
        // index 13 of a 12-word buffer, and of one of no words: BSA45 + 0Dh, and AR4 moves to 3
        for bk in [12, 0] {
            let mut m = machine(
                model,
                circ(0x000D, bk),
                tagged(0x01_0100, 16),
                &enc(model, 229, &[tr(2), rev]),
            );
            let o = m.step(&Lines::default());
            assert_eq!(
                (o, m.st.t[2], m.st.ar[4]),
                (Outcome::Retired, tag(0x01_010D), 0x0003),
                "{model:?} BK {bk}"
            );
        }
        // BSA45 + AR4 past FFFFh
        let mut far = circ(0x000D, 16);
        far.bsa[2] = 0xFFF3;
        let mut m = machine(model, far, Memory::new(1), &enc(model, 229, &[tr(2), rev]));
        assert!(
            matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Unspecified { .. })),
            "{model:?}"
        );
    }
}

/// The delta register's `L3-REV-CIRC` (adopted [D]) at the boot's call of the firmware's FFT: its bit-reversed copy of
/// N = 128 complex words, `AC0 = dbl(*AR1+)` (p. 5-183) then `dbl(*(AR2 + T0B)) = AC0` (p. 5-445) with T0 = 80h,
/// through AR2 circular from 0 with BK03 = 24. The pointer is held to no buffer: its index runs past BK to 254 and
/// nothing stops, each element on its own word pair at BSA23 plus its bit-reversed index -- on revision 2 alike
/// (`R2-REV-CIRC`, adopted [D]).
#[test]
fn a_bit_reversed_pointer_is_held_to_no_buffer() {
    for model in BOTH {
        let mut st = state(model);
        (st.ar[1], st.ar[2], st.t[0], st.bk[0], st.bsa[1]) = (0x0200, 0, 0x80, 24, 0x0400);
        ar_page(model, &mut st, 1, 1);
        ar_page(model, &mut st, 2, 1);
        setf(model, &mut st, Flag::Arlc(2), true);
        // AC0 = dbl(*AR1+) (g = 0: no M40), dbl(*(AR2 + T0B)) = AC0
        let copy = [
            enc(model, 359, &[ar_inc(1), 0, 0]),
            enc(model, 343, &[2 << 5 | 0x1D, 0]),
        ]
        .concat();
        let code: Vec<u8> = (0..128).flat_map(|_| copy.clone()).collect();
        let mut m = machine(model, st, tagged(0x01_0200, 256), &code);
        steps(&mut m, 256);
        // element k: the source's long word k; the word pair at `a`
        let element = |k: u32| (tag(0x01_0200 + 2 * k), tag(0x01_0201 + 2 * k));
        let pair = |a: u32| (m.mem.data_word(a), m.mem.data_word(a + 1));
        for k in 0..128u32 {
            let index = u32::from((k as u8).reverse_bits());
            assert_eq!(
                pair(0x01_0400 + index),
                element(k),
                "{model:?} element {k}, index {index}"
            );
        }
        assert_eq!(m.st.ar[2], 0x0001, "{model:?}");
    }
}

/// SPRU375G Table 6-2 p. 6-16 and SPRU371F §6.5.3: the premodified, T1 and indexed forms.
#[test]
fn indirect_forms() {
    // (the addressing byte's low five bits, the address read, AR2 after)
    let cases: [(u32, u32, u16); 6] = [
        (0x19, 0x0201, 0x0201), // *+AR2
        (0x1B, 0x01FF, 0x01FF), // *-AR2
        (0x13, 0x0200, 0x0203), // *(AR2 + T1): the address is AR2, then AR2 += T1
        (0x17, 0x0203, 0x0200), // *AR2(T1): AR2 + T1, AR2 unmodified
        (0x0B, 0x0205, 0x0200), // *AR2(T0)
        (0x05, 0x0200, 0x01FF), // *AR2-
    ];
    for model in BOTH {
        for (mode, addr, ar2) in cases {
            let mut st = state(model);
            st.ar[2] = 0x0200;
            st.t = [5, 3, 0, 0];
            ar_page(model, &mut st, 2, 1);
            let (got, after) = loads(model, st, tagged(0x01_01F0, 32), tr(0), &[2 << 5 | mode], 1);
            assert_eq!(
                (got[0], after.ar[2]),
                (tag(0x01_0000 | addr), ar2),
                "{model:?} mode {mode:#x}"
            );
        }
    }
}

/// SPRU371F §6.5.3.17 (ARMS = 1): `*ARn(short(#k3))` reads ARn + k3 and leaves ARn.
#[test]
fn arms_short_offsets() {
    for k in 1u32..=7 {
        let mut st = state(R);
        st.ar[3] = 0x0200;
        st.arh[3] = 1;
        setf(R, &mut st, Flag::Arms, true);
        let (got, after) = loads(R, st, tagged(0x01_0200, 8), tr(0), &[3 << 5 | 0x10 | k << 1 | 1], 1);
        assert_eq!((got[0], after.ar[3]), (tag(0x01_0200 + k), 0x0200));
    }
}

/// SPRU371F §6.4 and US 6,658,578 [R]: DP-direct (`@dma`) is page:(DP + offset) — DPH under `Rev2`, MDP under
/// `Lead3Mdp`; with CPL = 1 it is SP-relative, in SPH's page (`Rev2`) or page 0 (`Lead3Mdp`); `*abs16(#k16)` takes
/// DPH/MDP's page; `*(#k23)` is absolute.
#[test]
fn direct_and_absolute() {
    for model in BOTH {
        let mut st = state(model);
        st.dph = 2;
        st.dp = 0x0400;
        st.st[0] = (st.st[0] & !0x1FF) | (st.dp >> 7);
        st.sp = 0x4000;
        st.sph = if model == R { 3 } else { 0 };
        let mut mem = tagged(0x02_0400, 16);
        for (b, n) in [(0x03_4000u32, 16u32), (0x00_4000, 16), (0x02_1234, 1), (0x05_4321, 1)] {
            for a in b..b + n {
                mem.set_data(a, tag(a));
            }
        }
        let (got, _) = loads(model, st.clone(), mem.clone(), tr(0), &[5 << 1], 1);
        assert_eq!(got[0], tag(0x02_0405), "{model:?} @dma");
        let mut cpl = st.clone();
        setf(model, &mut cpl, Flag::Cpl, true);
        let (got, _) = loads(model, cpl, mem.clone(), tr(0), &[5 << 1], 1);
        let sp_page = if model == R { 0x03_0000 } else { 0 };
        assert_eq!(got[0], tag(sp_page + 0x4005), "{model:?} *SP(#5)");
        let (got, _) = loads(model, st.clone(), mem.clone(), tr(0), &[ABS16, 0x1234], 1);
        assert_eq!(got[0], tag(0x02_1234), "{model:?} abs16");
        let (got, _) = loads(model, st, mem, tr(0), &[K23, 0x05_4321], 1);
        assert_eq!(got[0], tag(0x05_4321), "{model:?} k23");
    }
}

/// SPRU371F §3.1 and Table 2-2: data addresses 00h-5Fh of page 0 are the MMRs (every page under `Lead3Mdp`, the
/// `mmr_every_page` knob [R]); the reserved words read 0 and a write to one stops (`L3-MMR-RSVD`, `R2-MMR-RSVD`).
#[test]
fn mmr_block() {
    for model in BOTH {
        let mut st = state(model);
        st.t[3] = 0xBEEF;
        let (got, _) = loads(model, st.clone(), Memory::new(1), tr(0), &[0x0E << 1], 1);
        assert_eq!(got[0], 0xBEEF, "{model:?}");
        st.dph = 1;
        let (got, _) = loads(model, st.clone(), Memory::new(1), tr(0), &[0x0E << 1], 1);
        let background = Memory::new(1).data_word(0x01_000E);
        assert_eq!(
            got[0],
            if model == L3 { 0xBEEF } else { background },
            "{model:?} page 1"
        );
        st.dph = 0;
        // 5Eh: a reserved word reads 0 and its write stops
        let mut m = machine(model, st.clone(), Memory::new(1), &enc(model, 229, &[tr(0), 0x5E << 1]));
        let o = m.step(&Lines::default());
        assert_eq!((o, m.st.t[0]), (Outcome::Retired, 0), "{model:?}");
        let mut m = machine(model, st.clone(), Memory::new(1), &enc(model, 238, &[tr(0), 0x5E << 1]));
        assert!(
            matches!(m.step(&Lines::default()), Outcome::Stop(Stop::UnknownMmr { .. })),
            "{model:?} a write"
        );
        // 1Eh: XPC, a stored byte (Table 2-2), in both models
        st.xpc = 0xA5;
        let (got, _) = loads(model, st, Memory::new(1), tr(0), &[0x1E << 1], 1);
        assert_eq!(got[0], 0x00A5, "{model:?} XPC");
    }
}

/// What a word of the MMR block reads.
#[derive(Clone, Copy, Debug)]
enum Word {
    /// A whole register (IER0, IFR0 and DBIER0 with bits 1-0 reserved, reading 0: Figures 2-12..2-14).
    Whole(Reg),
    /// A register's bits from `lo` up, at most 16 of them.
    Part(Reg, u32),
    /// ST`n` at its native address.
    St(usize),
    /// ST`n` at its alias (revision 2's protected bits read 0).
    Alias(usize),
    /// The Lead3's acknowledgement word: CACLR and the idle requests acted on.
    Ack,
    /// The Lead3's words reserved for test (05h) and reserved (1Fh, 4Eh-5Fh), which read 0 (`L3-MMR-05`, `L3-MMR-1F`,
    /// `L3-MMR-RSVD`).
    Zero,
}

/// SPRU371F Table 2-2 (pp. 2-4..2-8) \[C\], and the Lead3's rows (`mmr.rs`'s module notes: MDP at 2Bh, MDP05 and MDP67
/// at 2Ch and 2Dh, the acknowledgement at 37h, the aliases plain views, ST2 at 4Bh, 05h reading 0; no SPH and no
/// CDPH).
fn table_2_2(model: PageModel) -> Vec<(u8, Word)> {
    use Word::{Ack, Alias, Part, St, Whole, Zero};
    let mut t = vec![
        (0x00, Whole(Reg::Ier(0))),
        (0x01, Whole(Reg::Ifr(0))),
        (0x08, Part(Reg::Ac(0), 0)),
        (0x09, Part(Reg::Ac(0), 16)),
        (0x0A, Part(Reg::Ac(0), 32)),
        (0x0B, Part(Reg::Ac(1), 0)),
        (0x0C, Part(Reg::Ac(1), 16)),
        (0x0D, Part(Reg::Ac(1), 32)),
        (0x0E, Whole(Reg::T(3))),
        (0x0F, Whole(Reg::Trn(0))),
        (0x18, Whole(Reg::Sp)),
        (0x19, Whole(Reg::Bk(0))),
        (0x1A, Whole(Reg::Brc0)),
        (0x1B, Part(Reg::Rsa(0), 0)),
        (0x1C, Part(Reg::Rea(0), 0)),
        (0x1E, Whole(Reg::Xpc)),
        (0x24, Part(Reg::Ac(2), 0)),
        (0x25, Part(Reg::Ac(2), 16)),
        (0x26, Part(Reg::Ac(2), 32)),
        (0x27, Whole(Reg::Cdp)),
        (0x28, Part(Reg::Ac(3), 0)),
        (0x29, Part(Reg::Ac(3), 16)),
        (0x2A, Part(Reg::Ac(3), 32)),
        (0x2B, Whole(Reg::Dph)),
        (0x2E, Whole(Reg::Dp)),
        (0x2F, Whole(Reg::Pdp)),
        (0x30, Whole(Reg::Bk(1))),
        (0x31, Whole(Reg::Bk(2))),
        (0x38, Whole(Reg::Trn(1))),
        (0x39, Whole(Reg::Brc1)),
        (0x3A, Whole(Reg::Brs1)),
        (0x3B, Whole(Reg::Csr)),
        (0x3C, Part(Reg::Rsa(0), 16)),
        (0x3D, Part(Reg::Rsa(0), 0)),
        (0x3E, Part(Reg::Rea(0), 16)),
        (0x3F, Part(Reg::Rea(0), 0)),
        (0x40, Part(Reg::Rsa(1), 16)),
        (0x41, Part(Reg::Rsa(1), 0)),
        (0x42, Part(Reg::Rea(1), 16)),
        (0x43, Part(Reg::Rea(1), 0)),
        (0x44, Whole(Reg::Rptc)),
        (0x45, Whole(Reg::Ier(1))),
        (0x46, Whole(Reg::Ifr(1))),
        (0x47, Whole(Reg::Dbier(0))),
        (0x48, Whole(Reg::Dbier(1))),
        (0x49, Whole(Reg::Ivpd)),
        (0x4A, Whole(Reg::Ivph)),
        (0x4B, St(2)),
        (0x4C, Whole(Reg::Ssp)),
        (0x4D, Whole(Reg::Sp)),
    ];
    t.extend((0..8u8).map(|n| (0x10 + n, Whole(Reg::Ar(n)))));
    t.extend((0..4u8).map(|n| (0x20 + n, Whole(Reg::T(n)))));
    t.extend((0..5u8).map(|n| (0x32 + n, Whole(Reg::Bsa(n)))));
    if model == R {
        t.extend([
            (0x02, St(0)),
            (0x03, St(1)),
            (0x04, St(3)),
            (0x06, Alias(0)),
            (0x07, Alias(1)),
            (0x1D, Alias(3)),
            (0x37, Whole(Reg::Latch)),
            (0x4E, Whole(Reg::Sph)),
            (0x4F, Whole(Reg::Cdph)),
            (0x05, Zero),
            (0x1F, Zero),
            (0x2C, Zero),
            (0x2D, Zero),
        ]);
        t.extend((0x50..=0x5Fu8).map(|w| (w, Zero)));
    } else {
        t.extend([
            (0x02, St(0)),
            (0x06, St(0)),
            (0x03, St(1)),
            (0x07, St(1)),
            (0x04, St(3)),
            (0x1D, St(3)),
            (0x05, Zero),
            (0x1F, Zero),
            (0x4E, Zero),
            (0x4F, Zero),
            (0x50, Zero),
            (0x51, Zero),
            (0x52, Zero),
            (0x53, Zero),
            (0x54, Zero),
            (0x55, Zero),
            (0x56, Zero),
            (0x57, Zero),
            (0x58, Zero),
            (0x59, Zero),
            (0x5A, Zero),
            (0x5B, Zero),
            (0x5C, Zero),
            (0x5D, Zero),
            (0x5E, Zero),
            (0x5F, Zero),
            (0x2C, Whole(Reg::Mdp05)),
            (0x2D, Whole(Reg::Mdp67)),
            (0x37, Ack),
        ]);
    }
    t
}

/// The MMR block against Table 2-2, word by word, in both page models: `T0 = @off` (DP = 0) reads the register the
/// table names at each declared word -- each register holding a value of its own, and the Lead3's 05h reading 0
/// (`L3-MMR-05`) -- and every other word of the block stops. The mutation tests' survivors in the MMR map
/// (`mmr::lookup`'s rows).
#[test]
fn every_word_of_the_mmr_block_by_table_2_2() {
    for model in BOTH {
        let mut st = state(model);
        st.ier = [0x1237, 0x0321];
        st.ifr = [0x0F0D, 0x0123];
        st.ac = [0x71_2345_6789, 0x62_3456_789A, 0x53_4567_89AB, 0x44_5678_9ABC];
        st.t = [0x1001, 0x2002, 0x3003, 0x4004];
        st.trn = [0x5005, 0x6006];
        st.ar = [0xA0A0, 0xA1A1, 0xA2A2, 0xA3A3, 0xA4A4, 0xA5A5, 0xA6A6, 0xA7A7];
        (st.sp, st.ssp, st.sph) = (0x0B0B, 0x0C0C, 0x0D);
        (st.cdp, st.cdph) = (0x0E0E, 0x0F);
        st.bk = [0x1111, 0x2222, 0x3333];
        (st.brc0, st.brc1, st.brs1) = (0x0123, 0x0234, 0x0345);
        st.rsa = [0x12_3456, 0x23_4567];
        st.rea = [0x34_5678, 0x45_6789];
        (st.xpc, st.pdp, st.csr, st.rptc) = (0x5A, 0x0101, 0x0456, 0x0567);
        st.bsa = [0x1010, 0x2020, 0x3030, 0x4040, 0x5050];
        st.dbier = [0x678B, 0x0789];
        (st.ivpd, st.ivph, st.mmr_latch) = (0x8901, 0x9012, 0xABCD);
        (st.mdp05, st.mdp67, st.idle_ack) = (0x12, 0x13, 0x1);
        (st.dp, st.dph) = (0, 0);
        let table = table_2_2(model);
        for off in 0x00..=0x5Fu8 {
            let mut m = machine(
                model,
                st.clone(),
                Memory::new(1),
                &enc(model, 229, &[tr(0), u32::from(off) << 1]),
            );
            let o = m.step(&Lines::default());
            let Some(&(_, word)) = table.iter().find(|(w, _)| *w == off) else {
                assert!(
                    matches!(o, Outcome::Stop(Stop::UnknownMmr { .. })),
                    "{model:?} {off:02X}h: {o:?}"
                );
                continue;
            };
            assert_eq!(o, Outcome::Retired, "{model:?} {off:02X}h");
            let want = match word {
                Word::Whole(r @ (Reg::Ier(0) | Reg::Ifr(0) | Reg::Dbier(0))) => regs::get(&st, r) as u16 & 0xFFFC,
                Word::Whole(r) => regs::get(&st, r) as u16,
                Word::Part(r, lo) => {
                    let width = (r.width() - lo).min(16);
                    ((regs::get(&st, r) >> lo) & ((1 << width) - 1)) as u16
                }
                Word::St(n) => st_read(&st, model, n),
                Word::Alias(n) => st_read(&st, model, n) & !protected_mask(model, n),
                Word::Ack => (st.st[3] & 0x2000) | u16::from(st.idle_ack & 0x3),
                Word::Zero => 0,
            };
            assert_eq!(m.st.t[0], want, "{model:?} {off:02X}h, {word:?}");
        }
    }
}

/// SPRU371F §2.10.4.4: CBERR (ST3_55 bit 7 in revision 2's layout) can be cleared by a write and not set: `@04h = T0`
/// with CBERR's bit set leaves a clear CBERR clear and a set one set, with the bit clear clears it, and ST3's other
/// bits take the value written (here the ones they held). The mutation tests' survivors in the clear-only rule.
#[test]
fn cberr_is_clear_only() {
    for (cberr, write, after) in [(false, true, false), (true, false, false), (true, true, true)] {
        let mut st = state(R);
        setf(R, &mut st, Flag::Cberr, cberr);
        let old = st.st[3];
        st.t[0] = if write { old | 0x0080 } else { old & !0x0080 };
        let mut m = machine(R, st, Memory::new(1), &enc(R, 238, &[tr(0), 0x04 << 1]));
        step_ok(&mut m);
        let want = if after { old | 0x0080 } else { old & !0x0080 };
        assert_eq!(m.st.st[3], want, "CBERR {cberr}, written {write}");
    }
}

/// ST3_55's CACLR (bit 13 in both layouts) starts the cache's flush and reads 0 once the flush is done (SPRU371F
/// §2.10.4.3) [C]; no cache is modelled, so the flush is done at once [S] -- `@04h = T0` with the bit set leaves it
/// clear, ST3's other bits as written. The mutation tests' survivor in the write's CACLR rule.
#[test]
fn caclr_reads_0_after_a_write() {
    for model in BOTH {
        let mut st = state(model);
        let old = st.st[3];
        st.t[0] = old | 0x2000;
        let mut m = machine(model, st, Memory::new(1), &enc(model, 238, &[tr(0), 0x04 << 1]));
        step_ok(&mut m);
        assert_eq!(m.st.st[3], old & !0x2000, "{model:?}");
    }
}

/// Revision 2's protected aliases write their register's writable bits and spare the protected ones (SPRU371F Figure
/// 2-16's highlighted bits) [C]: `@07h = T0` changes SXMD and leaves C54CM; `@1Dh = T0` leaves ST3's bit 3, which reads
/// 0 and takes no write (R-0), clear. The mutation tests' survivors in the alias write's mask.
#[test]
fn the_st_aliases_write_their_writable_bits() {
    let mut st = state(R);
    let st1 = st.st[1];
    st.t[0] = st1 ^ 0x0100 ^ 0x0020;
    let mut m = machine(R, st, Memory::new(1), &enc(R, 238, &[tr(0), 0x07 << 1]));
    step_ok(&mut m);
    assert_eq!(m.st.st[1], st1 ^ 0x0100, "ST1 at 07h");
    let mut st = state(R);
    let st3 = st.st[3];
    st.t[0] = st3 | 0x0008;
    let mut m = machine(R, st, Memory::new(1), &enc(R, 238, &[tr(0), 0x1D << 1]));
    step_ok(&mut m);
    assert_eq!(m.st.st[3], st3, "ST3 at 1Dh");
}

/// SPRU371F Figure 2-16's reserved status bits read as their fixed values, whatever the state holds: ST2_55's bits
/// 14-13 as 11b and bit 9 as 0, ST3_55's bit 3 as 0 (`T0 = @4Bh`, `T0 = @04h`, both page models) [C]. The mutation
/// tests' survivors in the fixed reads.
#[test]
fn reserved_status_bits_read_their_fixed_values() {
    for model in BOTH {
        let mut st = state(model);
        st.st[2] = 0x0201;
        st.st[3] |= 0x0008;
        let st3 = st.st[3];
        let code = [
            enc(model, 229, &[tr(0), 0x4B << 1]),
            enc(model, 229, &[tr(1), 0x04 << 1]),
        ]
        .concat();
        let mut m = machine(model, st, Memory::new(1), &code);
        steps(&mut m, 2);
        assert_eq!((m.st.t[0], m.st.t[1]), (0x6001, st3 & !0x0008), "{model:?}");
    }
}

/// SPRU371F Table 2-2: word 18h is SP in both page models (the C54x-compatible address beside 4Dh): `T0 = @18h` loads
/// it, `@18h = T1` stores it. The mutation tests' survivor in the MMR map.
#[test]
fn mmr_18h_is_sp() {
    for model in BOTH {
        let mut st = state(model);
        st.sp = 0x3F00;
        st.t[1] = 0x3E00;
        let code = [
            enc(model, 229, &[tr(0), 0x18 << 1]),
            enc(model, 238, &[tr(1), 0x18 << 1]),
        ]
        .concat();
        let mut m = machine(model, st, Memory::new(1), &code);
        step_ok(&mut m);
        assert_eq!(m.st.t[0], 0x3F00, "{model:?}");
        step_ok(&mut m);
        assert_eq!(m.st.sp, 0x3E00, "{model:?}");
    }
}

/// SPRU375G p. 5-328 and SPRU371F §6.3: `*port(#k16)` and `@dma || readport()` (PDP:offset) read I/O space.
#[test]
fn io_space() {
    for model in BOTH {
        let mut st = state(model);
        st.pdp = 0x0012;
        let mut mem = Memory::new(3);
        mem.set_io(0x1234, 0xA5A5);
        mem.set_io(0x0012 << 7 | 5, 0x5A5A);
        let (got, _) = loads(model, st.clone(), mem.clone(), tr(0), &[0x51, 0x1234], 1);
        assert_eq!(got[0], 0xA5A5, "{model:?} *port(#1234h)");
        let code = [enc(model, 229, &[tr(0), 5 << 1]), enc(model, 221, &[])].concat();
        let mut m = machine(model, st, mem, &code);
        step_ok(&mut m);
        assert_eq!(m.st.t[0], 0x5A5A, "{model:?} readport()");
    }
}

/// SPRU371F §3.3.2: a long word is read at A (MSW) and A ^ 1 (LSW): an odd address pairs with the word before it.
#[test]
fn long_word_alignment() {
    for (a, hi, lo) in [(0x0300u16, 0x0300u32, 0x0301u32), (0x0301, 0x0301, 0x0300)] {
        let mut st = state(R);
        st.ar[1] = a;
        st.arh[1] = 1;
        let mut m = machine(R, st, tagged(0x01_0300, 2), &enc(R, 360, &[ar(1), 2]));
        step_ok(&mut m);
        assert_eq!(
            (m.st.ac[2] >> 16 & 0xFFFF, m.st.ac[3] >> 16 & 0xFFFF),
            (u64::from(tag(0x01_0000 | hi)), u64::from(tag(0x01_0000 | lo)))
        );
    }
}

/// SPRU375G p. 5-329 Examples 1 and 2: `T2 = *AR3 || readport()` reads I/O, `*AR3 = T2 || writeport()` writes it; a
/// read through `writeport()`, a port qualifier on an addressing extension, `mmap()` on a byte load and `circular()`
/// on a direct operand are illegal packets (pp. 5-87, 5-213, 5-328).
#[test]
fn p5_329_port_qualifiers_and_the_qualifier_rules() {
    let mut st = state(R);
    st.ar[3] = 0x0040;
    st.t[2] = 0x1234;
    let mut mem = Memory::new(3);
    mem.set_io(0x0040, 0x0F0F);
    let code = [enc(R, 229, &[tr(2), ar(3)]), enc(R, 221, &[])].concat();
    let mut m = machine(R, st.clone(), mem.clone(), &code);
    step_ok(&mut m);
    assert_eq!(m.st.t[2], 0x0F0F);
    let code = [enc(R, 238, &[tr(2), ar(3)]), enc(R, 222, &[])].concat();
    let mut m = machine(R, st.clone(), mem.clone(), &code);
    step_ok(&mut m);
    assert_eq!(m.mem.io_word(0x0040), 0x1234);
    // a read-modify-write is both a read and a write operation: `*AR3 = *AR3 | #0F000h || writeport()` (the firmware's
    // I/O-port OR on every build [D]) and its readport twin read and write I/O space
    for q in [222u16, 221] {
        let code = [enc(R, 382, &[ar(3), 0xF000]), enc(R, q, &[])].concat();
        let mut m = machine(R, st.clone(), mem.clone(), &code);
        step_ok(&mut m);
        assert_eq!(m.mem.io_word(0x0040), 0xFF0F, "qualifier row {q}");
    }
    for (what, code) in [
        (
            "read through writeport()",
            [enc(R, 229, &[tr(2), ar(3)]), enc(R, 222, &[])].concat(),
        ),
        (
            "write through readport()",
            [enc(R, 238, &[tr(2), ar(3)]), enc(R, 221, &[])].concat(),
        ),
        (
            "port on an extension",
            [enc(R, 229, &[tr(2), ABS16, 0x40]), enc(R, 221, &[])].concat(),
        ),
        (
            "mmap() on a byte load",
            [enc(R, 292, &[5 << 1, tr(2), 0]), enc(R, 220, &[])].concat(),
        ),
        (
            "circular() on a direct operand",
            [enc(R, 229, &[tr(2), 5 << 1]), enc(R, 224, &[])].concat(),
        ),
    ] {
        let mut m = machine(R, st.clone(), mem.clone(), &code);
        assert!(
            matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Illegal { .. })),
            "{what}"
        );
    }
}

/// The qualifier rules' other halves: `mmap()` "can be paralleled with any instruction making a Smem or Lmem direct
/// memory access" (SPRU375G p. 5-213), `readport()`/`writeport()` qualify a word Smem or a dual operand and not
/// `delay()` (p. 5-328), `linear()`/`circular()` an indirect memory access (pp. 5-175, 5-87): each on `T0 = T0 + #1`,
/// which has no memory operand, and a port qualifier on `delay(*AR3)` are illegal packets. The mutation tests'
/// survivors in the rules' guards.
#[test]
fn qualifiers_without_their_operand_are_illegal() {
    let mut st = state(R);
    st.ar[3] = 0x0040;
    let add = enc(R, 71, &[0, 1, tr(0)]);
    for (what, insn, q) in [
        ("mmap()", add.clone(), 220u16),
        ("readport()", add.clone(), 221),
        ("writeport()", add.clone(), 222),
        ("linear()", add.clone(), 223),
        ("circular()", add, 224),
        ("readport() on delay()", enc(R, 233, &[ar(3)]), 221),
        ("writeport() on delay()", enc(R, 233, &[ar(3)]), 222),
    ] {
        let code = [insn, enc(R, q, &[])].concat();
        let mut m = machine(R, st.clone(), Memory::new(3), &code);
        let o = m.step(&Lines::default());
        assert!(matches!(o, Outcome::Stop(Stop::Illegal { .. })), "{what}: {o:?}");
    }
}

/// SPRU375G p. 5-328 on a dual access: `readport()` reaches a read Xmem, `writeport()` a written Ymem, the other
/// operand staying in data space -- `*AR3 = *AR2` (row 175, `Ymem = Xmem`) with each moves I/O to data and data to I/O;
/// and `linear()` qualifies the dual operands, which are indirect (pp. 5-175, 5-87). The mutation tests' survivors in
/// the dual operands' qualifiers.
#[test]
fn port_qualifiers_on_a_dual_access() {
    let mut st = state(R);
    st.ar[2] = 0x0400;
    st.ar[3] = 0x0500;
    let mut mem = Memory::new(3);
    mem.set_data(0x0400, 0x1111);
    mem.set_io(0x0400, 0x2222);
    let untouched = (mem.data_word(0x0500), mem.io_word(0x0500));
    let mv = enc(R, 175, &[2, 0, 3, 0]);
    for (what, q, data, io) in [
        ("readport()", 221u16, 0x2222, untouched.1),
        ("writeport()", 222, untouched.0, 0x1111),
        ("linear()", 223, 0x1111, untouched.1),
    ] {
        let code = [mv.clone(), enc(R, q, &[])].concat();
        let mut m = machine(R, st.clone(), mem.clone(), &code);
        let o = m.step(&Lines::default());
        assert_eq!(o, Outcome::Retired, "{what}");
        assert_eq!((m.mem.data_word(0x0500), m.mem.io_word(0x0500)), (data, io), "{what}");
    }
}

/// SPRU375G p. 5-328: `readport()` reaches a read Smem or Xmem, never a coefficient:
/// `AC0 = *AR2 * coef(*CDP), AC1 = *AR3 * coef(*CDP) || readport()` (row 180) reads Xmem from I/O and Ymem and Cmem
/// from data. The mutation tests' survivor in the Cmem operand's qualifier.
#[test]
fn readport_leaves_the_coefficient_in_data_space() {
    let mut st = state(R);
    st.ar[2] = 0x0400;
    st.ar[3] = 0x0500;
    st.cdp = 0x0600;
    let mut mem = Memory::new(3);
    mem.set_io(0x0400, 2);
    mem.set_data(0x0400, 5);
    mem.set_data(0x0500, 3);
    mem.set_io(0x0500, 13);
    mem.set_data(0x0600, 7);
    mem.set_io(0x0600, 11);
    let code = [enc(R, 180, &[2, 0, 3, 0, 0, 0, 0, 1, 0, 0]), enc(R, 221, &[])].concat();
    let mut m = machine(R, st, mem, &code);
    step_ok(&mut m);
    assert_eq!((m.st.ac[0], m.st.ac[1]), (14, 21));
}

/// SPRU375G p. 5-213: `mmap()` qualifies an instruction's Smem or Lmem direct access, never its coefficient: `@20h =
/// coef(*CDP) || mmap()` (row 373) stores CDP's data word into T0's MMR, DP elsewhere. The mutation tests' survivor in
/// the Cmem operand's qualifier.
#[test]
fn mmap_leaves_the_coefficient_in_data_space() {
    let mut st = state(R);
    st.dp = 0x4000;
    st.st[0] = st.dp >> 7;
    st.cdp = 0x0600;
    let mut mem = Memory::new(3);
    mem.set_data(0x0600, 0x1234);
    let before = mem.data_word(0x4020);
    let code = [enc(R, 373, &[0x20 << 1, 0]), enc(R, 220, &[])].concat();
    let mut m = machine(R, st, mem, &code);
    step_ok(&mut m);
    assert_eq!((m.st.t[0], m.mem.data_word(0x4020)), (0x1234, before));
}

/// SPRU371F Table 6-20: a dual read's Ymem, a dual write's Xmem and a Cmem read cannot reach the MMRs (a bus
/// error): the reference stops, but goes on from a Ymem's under revision 2, which raises the error and reads 0 (the
/// delta register's `R2-YMEM-MMR`). A dual read's Xmem can.
#[test]
fn table_6_20_bus_restrictions() {
    let mut st = state(R);
    st.ar[2] = 0x000E; // T3's MMR
    st.ar[3] = 0x0300;
    st.cdp = 0x0301;
    st.t[3] = 0x0002;
    let mut mem = Memory::new(3);
    mem.set_data(0x0300, 0x0003);
    mem.set_data(0x0301, 0x0004);
    // AC3 = AC3 + (*AR2 * *AR3): Xmem on the MMR is allowed
    let mut m = machine(
        R,
        st.clone(),
        mem.clone(),
        &enc(R, 198, &[2, 0, 3, 0, 3, 3, 0, 0, 0, 0]),
    );
    step_ok(&mut m);
    assert_eq!(m.st.ac[3], 6);
    // Ymem on it: AC3 = AC3 + (*AR3 * 0)
    let ymem = [3, 0, 2, 0, 3, 3, 0, 0, 0, 0];
    let mut s = st.clone();
    s.ac[3] = 5;
    let mut m = machine(R, s, mem.clone(), &enc(R, 198, &ymem));
    step_ok(&mut m);
    assert_eq!((m.st.ac[3], m.st.ifr[1]), (5, 0x0100));
    let (r, b) = status::place(R, Flag::Cberr).expect("revision 2 has CBERR");
    assert_eq!(m.st.st[r] >> b & 1, 1);
    let mut s = st.clone();
    (s.mdp05, s.ar[3]) = (0, 0x0300);
    let mut m = machine(L3, s, mem.clone(), &enc(L3, 198, &ymem));
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { .. })
    ));
    for (what, code) in [
        ("a dual write's Xmem on an MMR", enc(R, 176, &[2, 0, 3, 0, 0])),
        ("Cmem on an MMR", enc(R, 241, &[ar(3), 0, 0, 1, 0])),
    ] {
        let mut s = st.clone();
        if what.starts_with("Cmem") {
            s.cdp = 0x000E;
        }
        let mut m = machine(R, s, mem.clone(), &code);
        assert!(
            matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Unspecified { .. })),
            "{what}"
        );
    }
}

/// SPRU375G Tables 3-5..3-7 and Table 6-2 (the MMM field): with C54CM = 1 the index of `*(ARn + T0)` and `*ARn(T0)`
/// is AR0, not T0 (Table 6-2 p. 6-16 prints T0 for both values of C54CM: erratum E3).
#[test]
fn c54cm_indexes_by_ar0() {
    for (c54, idx_reg_used) in [(false, 5u16), (true, 2)] {
        let mut st = state(R);
        st.ar[0] = 2;
        st.t[0] = 5;
        st.ar[1] = 0x0300;
        st.arh[1] = 1;
        setf(R, &mut st, Flag::C54cm, c54);
        let (got, after) = loads(R, st, tagged(0x01_0300, 8), tr(2), &[ar_t0(1)], 1);
        assert_eq!(
            (got[0], after.ar[1]),
            (tag(0x01_0300), 0x0300 + idx_reg_used),
            "C54CM {c54}"
        );
    }
}

/// SPRU371F §6.4.2 note: "You can use the same ARn for both operands only if one of the operands does not modify
/// ARn" -- a modifying mode modifies whatever its step: `*AR1+, *(AR1 + T1)` with T1 = 0 stops (two writes of AR1 in
/// the address phase), `*AR1+, *AR1` runs.
#[test]
fn a_zero_step_is_still_a_modification() {
    for model in [R, L3] {
        for (ymod, runs) in [(4u32, false), (0, true)] {
            let mut st = state(model);
            st.ar[1] = 0x0982;
            st.t[1] = 0;
            st.cdp = 0x0500;
            // ACx = ... (uns(Xmem) * uns(coef(Cmem))) >> 16, ACy likewise: Xmem = *AR1+, Ymem = *(AR1 + T1) or *AR1
            let code = enc(model, 191, &[1, 1, 1, ymod, 2, 0, 3, 0, 0, 0]);
            let mut m = machine(model, st, Memory::new(1), &code);
            let o = m.step(&Lines::default());
            assert_eq!(o == Outcome::Retired, runs, "{model:?} Ymem modifier {ymod}: {o:?}");
        }
    }
}

/// The delta register's `L3-DUAL-ONE-MOD` and `R2-DUAL-ONE-MOD` (adopted [D]): an Xmem and a Ymem that leave one
/// auxiliary register at one value move it once, both address units writing the one result they computed --
/// `*AR1+, *AR1+` runs and AR1 steps by one; `*AR1+, *AR1-` stops.
#[test]
fn an_ar_its_xmem_and_ymem_modify_alike_moves_once() {
    for (model, ymod, runs) in [(L3, 1, true), (R, 1, true), (L3, 2, false), (R, 2, false)] {
        let mut st = state(model);
        st.ar[1] = 0x0982;
        st.cdp = 0x0500;
        let code = enc(model, 191, &[1, 1, 1, ymod, 2, 0, 3, 0, 0, 0]);
        let mut m = machine(model, st, Memory::new(1), &code);
        let o = m.step(&Lines::default());
        assert_eq!(o == Outcome::Retired, runs, "{model:?} Ymem modifier {ymod}: {o:?}");
        if runs {
            assert_eq!(m.st.ar[1], 0x0983);
        }
    }
}

/// SPRU371F §6.11: a circular operand's address is BSA plus the buffer index, a 16-bit offset in the pointer's page --
/// BSA01 + AR1's index = FFFFh exactly reads word FFFFh; one more is past the page, which the manual leaves undefined:
/// a stop \[U\].
#[test]
fn a_circular_buffer_ends_at_its_pages_last_word() {
    for (bsa, stops) in [(0xFFFDu16, false), (0xFFFE, true)] {
        let mut st = state(R);
        (st.bk[0], st.ar[1], st.arh[1], st.bsa[0]) = (4, 2, 1, bsa);
        setf(R, &mut st, Flag::Arlc(1), true);
        let mut m = machine(R, st, tagged(0x01_FFF8, 8), &enc(R, 229, &[tr(1), ar(1)]));
        if stops {
            assert!(
                matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Unspecified { .. })),
                "BSA {bsa:04X}h"
            );
        } else {
            step_ok(&mut m);
            assert_eq!(m.st.t[1], tag(0x01_FFFF), "BSA {bsa:04X}h");
        }
    }
}

/// A register bit takes a bit number, with no data or port access (SPRU371F §6.8).
#[test]
fn register_bits_have_no_port_or_mmr_operand() {
    for model in BOTH {
        let mut st = state(model);
        st.ar[3] = 3;
        st.t[3] = 0x0010;
        for (address, qualifier) in [(ar(3), 221), (ar(3), 222), (3 << 1, 220)] {
            let op = enc(model, 352, &[address, tr(3)]);
            let mut plain = machine(model, st.clone(), Memory::new(3), &op);
            step_ok(&mut plain);
            assert_eq!(plain.st.t[3], 0x0018);
            let code = [op, enc(model, qualifier, &[])].concat();
            let mut qualified = machine(model, st.clone(), Memory::new(3), &code);
            assert!(matches!(
                qualified.step(&Lines::default()),
                Outcome::Stop(Stop::Unspecified { .. })
            ));
            assert_eq!(qualified.st.t[3], 0x0010);
        }
    }
}
