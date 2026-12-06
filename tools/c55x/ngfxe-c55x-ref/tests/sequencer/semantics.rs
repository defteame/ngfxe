// SPDX-License-Identifier: MPL-2.0

//! The rows' semantics the sequencer meets: the C54x-compatible mode, M40, the swap codes, the `mmap()`
//! qualifier, and the operand forms that stop.

use super::*;

/// SPRU375G p. 5-213: `mmap()` makes an instruction's direct operand an MMR (here `T0 = @T3`, word 0Eh); the words
/// 60h-7Fh "cannot be accessed through this mechanism", and what such an access does no source gives: the packet stops.
#[test]
fn p5_213_mmap_qualifier() {
    let mut st = state(R);
    st.t[3] = 0xBEEF;
    st.dp = 0x4000;
    st.st[0] = st.dp >> 7;
    let code = cat(&[enc(R, 229, &[tr(0), 0x0E << 1]), enc(R, 220, &[])]);
    let mut m = machine(R, st.clone(), mem(), &code);
    step_ok(&mut m);
    assert_eq!((m.st.t[0], m.st.pc), (0xBEEF, end(&code)));
    for off in [0x60u32, 0x7F] {
        let code = cat(&[enc(R, 229, &[tr(0), off << 1]), enc(R, 220, &[])]);
        let mut m = machine(R, st.clone(), mem(), &code);
        assert!(
            matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Unspecified { .. })),
            "mmap(@{off:X}h)"
        );
    }
    // the qualifier "can be paralleled with any instruction making a Smem or Lmem direct memory access (dma)": on an
    // indirect or absolute operand what it does no source gives, and the packet stops too
    for (what, smem) in [("*AR3", vec![ar(3)]), ("*abs16(#0Eh)", vec![ABS16, 0x0E])] {
        let mut fields = vec![tr(0)];
        fields.extend(smem);
        let code = cat(&[enc(R, 229, &fields), enc(R, 220, &[])]);
        let mut m = machine(R, st.clone(), mem(), &code);
        assert!(
            matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Unspecified { .. })),
            "{what} || mmap()"
        );
    }
}

/// SPRU371F §2.10.2.1: "clear/set status register bit instructions do not affect" ASM -- a sentence of its "If C54CM =
/// 1" paragraph; with C54CM = 0 the bit instructions reach ASM's bits as any other (SPRU375G p. 5-386: "affects the
/// selected status bit").
#[test]
fn bit_instructions_and_asm_by_c54cm() {
    for c54 in [false, true] {
        let mut st = state(R);
        setf(R, &mut st, Flag::C54cm, c54);
        st.st[1] &= !0x1F;
        let mut m = machine(R, st, mem(), &enc(R, 85, &[0, 3]));
        step_ok(&mut m);
        assert_eq!(m.st.st[1] & 0x1F, if c54 { 0 } else { 0x08 }, "C54CM {c54}");
    }
}

/// SPRU371F §2.10.2.1 with C54CM = 1: "whenever T2 is loaded, the five least significant bits are copied to ASM" -- a
/// store to T2's MMR (22h, Table 2-2) loads it too -- and a store to ST1 at its C54x-compatible address (07h, the
/// protected alias) loads T2 with ASM sign-extended. A store to another MMR does neither; nor does a store to T2 with
/// C54CM = 0, or on the Lead3, whose layout has no C54CM [C]. The mutation tests' survivors in the reference's MMR
/// store path.
#[test]
fn mmr_stores_couple_t2_and_asm_under_c54cm() {
    // `@off = T0` (row 238, `Smem = src`; direct addressing, DP = 0), T2 = 1234h and ASM = 3 before
    let store = |model: PageModel, c54: bool, off: u32, t0: u16| {
        let mut st = state(model);
        if model == R {
            setf(R, &mut st, Flag::C54cm, c54);
            st.st[1] = (st.st[1] & !0x1F) | 0x03;
        }
        st.t[0] = t0;
        st.t[2] = 0x1234;
        let mut m = machine(model, st, mem(), &enc(model, 238, &[tr(0), off << 1]));
        step_ok(&mut m);
        m.st
    };
    // T2's MMR: T2 loaded; its five LSBs into ASM with C54CM = 1 only
    let s = store(R, true, 0x22, 0x0035);
    assert_eq!((s.t[2], s.st[1] & 0x1F), (0x0035, 0x15), "T2, C54CM = 1");
    let s = store(R, false, 0x22, 0x0035);
    assert_eq!((s.t[2], s.st[1] & 0x1F), (0x0035, 0x03), "T2, C54CM = 0");
    let s = store(L3, false, 0x22, 0x0035);
    assert_eq!((s.t[2], s.st[1]), (0x0035, state(L3).st[1]), "T2 on the Lead3");
    // another MMR (T1): neither T2 nor ASM
    let s = store(R, true, 0x21, 0x0035);
    assert_eq!((s.t[1], s.t[2], s.st[1] & 0x1F), (0x0035, 0x1234, 0x03), "T1");
    // ST1 at 07h with ASM = 13h (the other bits as they were; the alias spares C54CM): T2 = -13 with C54CM = 1 only
    let s = store(R, true, 0x07, 0x0933);
    assert_eq!((s.st[1] & 0x1F, s.t[2]), (0x13, 0xFFF3), "ST1 at 07h, C54CM = 1");
    let s = store(R, false, 0x07, 0x0913);
    assert_eq!((s.st[1] & 0x1F, s.t[2]), (0x13, 0x1234), "ST1 at 07h, C54CM = 0");
}

/// The operand classes: an accumulator code where the syntax names `TAx` (`mar(TAy + TAx)`, `SP = TAx`, `TAx = SP`) or
/// a 23-bit register (`XAdst = dbl(Lmem)`) is no operand of the row, and the packet stops; the same field with an
/// A-unit or 23-bit code runs.
#[test]
fn accumulator_codes_where_the_syntax_names_ta_or_xa_stop() {
    for model in [R, L3] {
        for (row, vals, runs) in [
            (30u16, vec![0, 1, 9], false), // mar(AR1 + AC1)
            (30, vec![0, 8, 9], true),     // mar(AR1 + AR0)
            (109, vec![0, 2], false),      // SP = AC2
            (109, vec![0, 4], true),       // SP = T0
            (76, vec![0, 3], false),       // AC3 = SP
            (76, vec![0, 12], true),       // AR4 = SP
        ] {
            let mut m = machine(model, state(model), mem(), &enc(model, row, &vals));
            let o = m.step(&Lines::default());
            assert_eq!(
                matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, .. })),
                !runs,
                "{model:?} row {row} {vals:?}: {o:?}"
            );
        }
    }
    // XAdst = dbl(Lmem): a revision-2 row
    for (x, runs) in [(1u32, false), (9, true)] {
        let mut m = machine(R, state(R), mem(), &enc(R, 363, &[ar(2), x]));
        let o = m.step(&Lines::default());
        assert_eq!(
            matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, .. })),
            !runs,
            "XDDD {x}: {o:?}"
        );
    }
}

/// SPRU375G p. 5-247: with two accumulators `xdst = xsrc` assembles as `dst = src`; the 90h encoding with two
/// accumulator codes is never assembled and stops \[U\]; an accumulator into XAR1 runs.
#[test]
fn xdst_xsrc_with_two_accumulators_stops() {
    let mut m = machine(R, state(R), mem(), &enc(R, 212, &[1, 2]));
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { pc: CODE, .. })
    ));
    let mut m = machine(R, state(R), mem(), &enc(R, 212, &[1, 9]));
    assert_eq!(m.step(&Lines::default()), Outcome::Retired);
}

/// SPRU375G p. 5-238: `XAdst = mar(Smem)` supports the offset modes but not pre- or post-modification:
/// `XAR1 = mar(*AR2(T0))` runs, `XAR1 = mar(*AR2+)` stops.
#[test]
fn xadst_mar_with_a_modifying_operand_stops() {
    let mut m = machine(R, state(R), mem(), &enc(R, 354, &[ar_idx_t0(2), 9]));
    assert_eq!(m.step(&Lines::default()), Outcome::Retired);
    let mut m = machine(R, state(R), mem(), &enc(R, 354, &[ar_inc(2), 9]));
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { pc: CODE, .. })
    ));
}

/// SPRU371F §2.10.4.10 and §2.10.2.3: with C54CM = 1, SST and C16 affect "some" instructions no page names \[U\]: a
/// shifter store (`Smem = HI(ACx << #SHIFTW)`) with SST = 1 and `ACy = ACx + dbl(Lmem)` with C16 = 1 stop; each runs
/// with its bit clear, or with C54CM = 0.
#[test]
fn sst_and_c16_under_c54cm_stop_where_they_could_apply() {
    for (row, vals, flag) in [
        (341u16, vec![ar(1), 0, 0], Flag::Sst),
        (355, vec![ar(2), 0, 1], Flag::C16),
    ] {
        for (c54, on, stops) in [(true, true, true), (true, false, false), (false, true, false)] {
            let mut st = state(R);
            st.ar[1] = 0x0200;
            st.ar[2] = 0x0400;
            setf(R, &mut st, Flag::C54cm, c54);
            setf(R, &mut st, flag, on);
            let mut m = machine(R, st, mem(), &enc(R, row, &vals));
            let o = m.step(&Lines::default());
            assert_eq!(
                matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, .. })),
                stops,
                "row {row} C54CM {c54} {flag:?} {on}: {o:?}"
            );
        }
    }
}

/// SPRU375G pp. 5-178, 5-179, 5-182: with C54CM = 1 "no overflow detection, report, and saturation is done after the
/// shifting operation" of `ACx = high_byte(Smem) << #SHIFTW` (and the `low_byte`, `uns(Smem)` forms): 7Fh << 31 leaves
/// ACOV0 clear and the 40-bit value unsaturated; with C54CM = 0, M40 = 0 and SATD = 1 it overflows, reports and
/// saturates.
#[test]
fn shifted_byte_loads_under_c54cm_report_no_overflow() {
    for (c54, acov, ac0) in [(true, false, 0x3F_8000_0000u64), (false, true, 0x00_7FFF_FFFF)] {
        let mut st = state(R);
        st.ar[1] = 0x0200;
        setf(R, &mut st, Flag::C54cm, c54);
        setf(R, &mut st, Flag::M40, false);
        setf(R, &mut st, Flag::Satd, true);
        setf(R, &mut st, Flag::Sxmd, true);
        let mut mm = mem();
        mm.set_data(0x200, 0x7F00);
        let mut m = machine(R, st, mm, &enc(R, 301, &[ar(1), 0, 31]));
        step_ok(&mut m);
        assert_eq!((getf(R, &m.st, Flag::Acov(0)), m.st.ac[0]), (acov, ac0), "C54CM {c54}");
    }
}

/// SPRU375G p. 5-328: `readport()` qualifies a word access; `dst = uns(high_byte(Smem)) || readport()` stops, the word
/// load `dst = Smem || readport()` runs.
#[test]
fn a_byte_access_in_io_space_stops() {
    for (row, vals, runs) in [(292u16, vec![ar(1), 9, 0], false), (229, vec![9, ar(1)], true)] {
        let mut st = state(R);
        st.ar[1] = 0x0040;
        let code = cat(&[enc(R, row, &vals), enc(R, 221, &[])]);
        let mut m = machine(R, st, mem(), &code);
        let o = m.step(&Lines::default());
        assert_eq!(o == Outcome::Retired, runs, "row {row}: {o:?}");
    }
}

/// The manuals' conflict on the `uns()` forms' operands (SPRU371F §2.10.2.11: sign-extended whatever SXMD; SPRU375G's
/// pages: "according to SXMD"): `AC0 = *AR2 * *AR3` with *AR2 = 8001h stops under SXMD = 0 and runs under SXMD = 1, or
/// with `uns(*AR2)`, or with bit 15 clear.
#[test]
fn a_signed_dual_mac_operand_under_sxmd_0_stops() {
    for (sxmd, uu, xv, runs) in [
        (false, 0u32, 0x8001u16, false),
        (true, 0, 0x8001, true),
        (false, 2, 0x8001, true),
        (false, 0, 0x7001, true),
    ] {
        let mut st = state(R);
        setf(R, &mut st, Flag::Sxmd, sxmd);
        st.ar[2] = 0x0302;
        st.ar[3] = 0x0202;
        let mut mm = mem();
        mm.set_data(0x0302, xv);
        mm.set_data(0x0202, 0x0002);
        let mut m = machine(R, st, mm, &enc(R, 197, &[2, 0, 3, 0, 0, 0, uu, 0, 0]));
        let o = m.step(&Lines::default());
        assert_eq!(o == Outcome::Retired, runs, "SXMD {sxmd} uu {uu} {xv:#x}: {o:?}");
    }
}

/// SPRU375G pp. 5-439, 5-444: with C54CM = 1 the saturating store compares the rounded 40-bit result's bits 39-31 with
/// the input's sign: `HI(saturate(rnd(AC1)))` of -1 rounds to 7FFFh, whose top bits disagree with the input's sign:
/// saturated to FF 8000 0000, 8000h stored; with C54CM = 0 the value fits and 0000h is stored.
#[test]
fn a_saturating_store_under_c54cm_checks_the_inputs_sign() {
    for (c54, want) in [(true, 0x8000u16), (false, 0x0000)] {
        let mut st = state(R);
        st.ac[1] = 0xFF_FFFF_FFFF;
        st.ar[1] = 0x0300;
        setf(R, &mut st, Flag::C54cm, c54);
        setf(R, &mut st, Flag::Sxmd, true);
        setf(R, &mut st, Flag::Rdm, false);
        let mut m = machine(R, st, mem(), &enc(R, 339, &[ar(1), 1, 0, 1]));
        step_ok(&mut m);
        assert_eq!(m.mem.data_word(0x0300), want, "C54CM {c54}");
    }
}

/// The swap codes the differential's generator draws row 132 with: `swap_code_defined` answers Table 6-2's codes (p.
/// 6-20) -- 00h `swap(AC0, AC2)` and 38h `swap(AR0, AR1)` among them, 02h and 3Fh not. The mutation tests' survivors in
/// the predicate.
#[test]
fn the_swap_codes_the_generator_draws() {
    assert!(swap_code_defined(0x00) && swap_code_defined(0x38));
    assert!(!swap_code_defined(0x02) && !swap_code_defined(0x3F));
}

/// A register a swap names (SPRU375G pp. 5-492..5-503).
#[derive(Clone, Copy, Debug)]
enum Sw {
    Ac(usize),
    T(usize),
    Ar(usize),
}

/// SPRU375G pp. 5-492..5-503, each swap syntax with its opcode `0101 111E 00kk kkkk`: the 17 codes of row 132 and the
/// registers each exchanges -- in parallel for a `pair()` or a `block()` form ("the following two swap instructions
/// are performed in parallel") \[C\].
const SWAPS: [(u32, &[(Sw, Sw)]); 17] = [
    (0x00, &[(Sw::Ac(0), Sw::Ac(2))]),
    (0x01, &[(Sw::Ac(1), Sw::Ac(3))]),
    (0x10, &[(Sw::Ac(0), Sw::Ac(2)), (Sw::Ac(1), Sw::Ac(3))]),
    (0x38, &[(Sw::Ar(0), Sw::Ar(1))]),
    (0x08, &[(Sw::Ar(0), Sw::Ar(2))]),
    (0x09, &[(Sw::Ar(1), Sw::Ar(3))]),
    (0x18, &[(Sw::Ar(0), Sw::Ar(2)), (Sw::Ar(1), Sw::Ar(3))]),
    (0x0C, &[(Sw::Ar(4), Sw::T(0))]),
    (0x0D, &[(Sw::Ar(5), Sw::T(1))]),
    (0x0E, &[(Sw::Ar(6), Sw::T(2))]),
    (0x0F, &[(Sw::Ar(7), Sw::T(3))]),
    (0x1C, &[(Sw::Ar(4), Sw::T(0)), (Sw::Ar(5), Sw::T(1))]),
    (0x1E, &[(Sw::Ar(6), Sw::T(2)), (Sw::Ar(7), Sw::T(3))]),
    (
        0x2C,
        &[
            (Sw::Ar(4), Sw::T(0)),
            (Sw::Ar(5), Sw::T(1)),
            (Sw::Ar(6), Sw::T(2)),
            (Sw::Ar(7), Sw::T(3)),
        ],
    ),
    (0x04, &[(Sw::T(0), Sw::T(2))]),
    (0x05, &[(Sw::T(1), Sw::T(3))]),
    (0x14, &[(Sw::T(0), Sw::T(2)), (Sw::T(1), Sw::T(3))]),
];

/// Every swap code exchanges the registers its syntax names and leaves every other accumulator, T and AR as it was, in
/// both page models (`SWAPS`, from the manual's pages). The mutation tests found six codes' arms of the reference's
/// swap table unchecked -- the differential's generator draws only the codes the reference defines, so it cannot see
/// one deleted, and TI's worked examples cover nine codes.
#[test]
fn every_swap_code_exchanges_its_registers() {
    let get = |st: &ngfxe_c55x_ref::shared::MachineState, r: Sw| match r {
        Sw::Ac(n) => st.ac[n],
        Sw::T(n) => u64::from(st.t[n]),
        Sw::Ar(n) => u64::from(st.ar[n]),
    };
    let put = |st: &mut ngfxe_c55x_ref::shared::MachineState, r: Sw, v: u64| match r {
        Sw::Ac(n) => st.ac[n] = v,
        Sw::T(n) => st.t[n] = v as u16,
        Sw::Ar(n) => st.ar[n] = v as u16,
    };
    for model in [R, L3] {
        for (code, pairs) in SWAPS {
            let mut st = state(model);
            for n in 0..4 {
                st.ac[n] = 0x11_2233_4400 + n as u64;
                st.t[n] = 0x1000 + n as u16;
            }
            for n in 0..8 {
                st.ar[n] = 0x2000 + n as u16;
            }
            let mut want = st.clone();
            for &(a, b) in pairs {
                let (va, vb) = (get(&st, a), get(&st, b));
                put(&mut want, a, vb);
                put(&mut want, b, va);
            }
            let mut m = machine(model, st, mem(), &enc(model, 132, &[0, code]));
            step_ok(&mut m);
            assert_eq!(
                (m.st.ac, m.st.t, m.st.ar),
                (want.ac, want.t, want.ar),
                "{model:?}: swap code {code:02X}h"
            );
        }
    }
}

/// pp. 5-93..5-104: `TC1 = uns(AC0 == AC1)` compares two accumulators on 40 bits under M40 = 1 or C54CM = 1 and on 32
/// bits otherwise: AC0 = 1 0000 0000h and AC1 = 0 differ in the first two, agree in the third. The mutation tests'
/// survivor in the comparison's width.
#[test]
fn accumulator_compare_width_by_m40() {
    for (m40, c54, equal) in [(true, false, false), (false, true, false), (false, false, true)] {
        let mut st = state(R);
        setf(R, &mut st, Flag::M40, m40);
        setf(R, &mut st, Flag::C54cm, c54);
        setf(R, &mut st, Flag::Tc1, !equal);
        st.ac[0] = 0x01_0000_0000;
        st.ac[1] = 0;
        let mut m = machine(R, st, mem(), &enc(R, 23, &[0, acr(0), 0, acr(1), 1, 0]));
        step_ok(&mut m);
        assert_eq!(getf(R, &m.st, Flag::Tc1), equal, "M40 {m40} C54CM {c54}");
    }
}

/// SPRU371F Table 2-8: XDP is DPH:DP (23 bits); SPRU375G p. 5-247: `xdst = xsrc` moves it whole -- `XAR1 = XDP` loads
/// AR1H with DPH and AR1 with DP, `AC0 = XDP` loads the 23 bits into AC0. The mutation tests' survivors in XDP's read.
#[test]
fn xdp_moves_as_dph_over_dp() {
    let mut st = state(R);
    st.dph = 0x12;
    st.dp = 0x3456;
    st.st[0] = (st.st[0] & !0x01FF) | (st.dp >> 7);
    let mut m = machine(R, st.clone(), mem(), &enc(R, 212, &[6, 9]));
    step_ok(&mut m);
    assert_eq!((m.st.arh[1], m.st.ar[1]), (0x12, 0x3456));
    let mut m = machine(R, st, mem(), &enc(R, 212, &[6, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0x12_3456);
}

/// SPRU375G p. 5-5: with C54CM = 1 `dst = |src|` takes the sign at bit 39 ("as if M40 status bit was locally set to 1")
/// while overflow detection and saturation follow M40 itself ("to ensure compatibility versus overflow detection and
/// saturation... this instruction must be executed with M40 = 0"): |8A 77EE 2881h| is 75 8811 D77Fh, an overflow of 32
/// bits under M40 = 0.
#[test]
fn abs_under_c54cm_detects_overflow_by_m40() {
    for (m40, acov) in [(false, true), (true, false)] {
        let mut st = state(R);
        st.ac[0] = 0x8A_77EE_2881;
        setf(R, &mut st, Flag::C54cm, true);
        setf(R, &mut st, Flag::M40, m40);
        setf(R, &mut st, Flag::Satd, false);
        let mut m = machine(R, st, mem(), &enc(R, 64, &[0, acr(0), acr(0)]));
        step_ok(&mut m);
        assert_eq!(
            (m.st.ac[0], getf(R, &m.st, Flag::Acov(0))),
            (0x75_8811_D77F, acov),
            "M40 {m40}"
        );
    }
}

/// SPRU375G p. 5-313: `dst = -src` sets CARRY for a zero source only, and "overflow detection and CARRY status bit
/// depends on M40": AC1 = 80 0000 0000h is 0 on bits 31-0, so CARRY = 1 under M40 = 0 and 0 under M40 = 1.
#[test]
fn negation_tests_the_source_for_zero_on_m40_s_width() {
    for (m40, carry) in [(false, true), (true, false)] {
        let mut st = state(R);
        st.ac[1] = 0x80_0000_0000;
        setf(R, &mut st, Flag::M40, m40);
        let mut m = machine(R, st, mem(), &enc(R, 65, &[0, acr(1), acr(0)]));
        step_ok(&mut m);
        assert_eq!(getf(R, &m.st, Flag::Carry), carry, "M40 {m40}");
    }
}

/// SPRU375G p. 5-212: `delay(Smem)`'s two addresses come from ARAU X and Y, 16-bit offsets in the operand's page: from
/// 05 FFFFh the word goes to 05 0000h, not 06 0000h.
#[test]
fn delay_wraps_in_its_page() {
    let mut st = state(R);
    st.ar[3] = 0xFFFF;
    st.arh[3] = 0x05;
    let mut mm = mem();
    mm.set_data(0x05_FFFF, 0x0A5C);
    let mut m = machine(R, st, mm, &enc(R, 233, &[ar(3)]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x05_0000), 0x0A5C);
    assert_ne!(m.mem.data_word(0x06_0000), 0x0A5C);
}
