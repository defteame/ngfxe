// SPDX-License-Identifier: MPL-2.0

//! Branches (pp. 5-67..5-113): the conditional, auxiliary-register and compare-and-branch forms, and the program
//! fetch's bound.

use super::*;

/// pp. 5-67..5-69: `if (AC0 != #0) goto branch` in its l4, L16 and P24 forms from 004055h (an offset counted from
/// the end of the instruction [S]); p. 5-71: `goto AC0` (AC0(23-0)); pp. 5-72, 5-73: `goto branch` (L16, P24) from
/// 004042h to 006047h, skipping `AC0 = #1`.
#[test]
fn p5_67_73_branches() {
    let mut st = state(R);
    st.ac[0] = 0x00_0000_3000;
    for (code, target) in [
        (enc(R, 133, &[3, 0x10]), 0x40_5Au32),
        (enc(R, 138, &[0x10, 0x305Au32.wrapping_sub(0x4059) & 0xFFFF]), 0x30_5A),
        (enc(R, 134, &[0x10, 0x00_F05A]), 0xF0_5A),
    ] {
        let mut m = machine_at(R, st.clone(), mem(), 0x4055, &code);
        step_ok(&mut m);
        assert_eq!(m.st.pc, target, "{code:02x?}");
    }
    let mut st = state(R);
    st.ac[0] = 0x00_0000_403D;
    let mut m = machine_at(R, st, mem(), 0x1F0A, &enc(R, 213, &[0]));
    step_ok(&mut m);
    assert_eq!(m.st.pc, 0x40_3D);
    for code in [enc(R, 4, &[0, 0x6047 - 0x4045]), enc(R, 136, &[0x00_6047])] {
        let mut st = state(R);
        st.ac[0] = 1;
        let mut m = machine_at(R, st, mem(), 0x4042, &code);
        step_ok(&mut m);
        assert_eq!((m.st.pc, m.st.ac[0]), (0x60_47, 1), "{code:02x?}");
    }
}

/// pp. 5-75, 5-76: `if (*AR1(#6) != #0) goto branch` (AR1 = 5, not modified: taken) and `if (*AR3- != #0) goto
/// branch` (AR3 = 0 compared, then decremented: not taken).
#[test]
fn p5_75_76_branch_on_auxiliary_register() {
    let mut st = state(R);
    st.ar[1] = 0x0005;
    let mut m = machine_at(R, st, mem(), 0x4004, &enc(R, 393, &[1 << 5 | 0x0D, 2, 6]));
    step_ok(&mut m);
    assert_eq!((m.st.pc, m.st.ar[1]), (0x40_0C, 0x0005));
    let mut st = state(R);
    st.ar[3] = 0x0000;
    let mut m = machine_at(R, st, mem(), 0x400F, &enc(R, 393, &[ar_dec(3), 2]));
    step_ok(&mut m);
    assert_eq!((m.st.pc, m.st.ar[3]), (0x40_13, 0xFFFF));
}

/// pp. 5-112, 5-113: `compare (AC0 >= #12) goto branch` (taken, 004071h to 004078h) and `compare (T1 != #1) goto
/// branch` with T1 = 0. The second example shows the branch not taken although 0 != 1 holds; the text is followed
/// and the branch taken (erratum E9).
#[test]
fn p5_112_113_compare_and_branch() {
    let mut st = state(R);
    st.ac[0] = 0x00_0000_3000;
    let mut m = machine_at(R, st, mem(), 0x4071, &enc(R, 140, &[acr(0), 2, 0, 12, 3]));
    step_ok(&mut m);
    assert_eq!(m.st.pc, 0x40_78);
    let mut st = state(R);
    st.t[1] = 0;
    let mut m = machine_at(R, st, mem(), 0x4079, &enc(R, 140, &[tr(1), 3, 0, 1, 3]));
    step_ok(&mut m);
    assert_eq!(m.st.pc, 0x40_80);
}

/// SPRU371F §3.1: program byte addresses 000000h-0000BFh are the MMR block's, and "it is recommended that you do not
/// store program code to these addresses" [C]; a fetch there stops -- up to 0000BFh, not from 0000C0h on. The mutation
/// tests' survivors in the fetch's bound.
#[test]
fn a_fetch_from_the_mmr_blocks_program_addresses_stops() {
    for model in [R, L3] {
        for (pc, stops) in [(0x00_0000u32, true), (0x00_00BF, true), (0x00_00C0, false)] {
            let mut m = machine_at(model, state(model), mem(), pc, &[NOP]);
            let o = m.step(&Lines::default());
            assert_eq!(
                matches!(o, Outcome::Stop(Stop::Unspecified { .. })),
                stops,
                "{model:?} at {pc:06x}: {o:?}"
            );
            assert_eq!(o == Outcome::Retired, !stops, "{model:?} at {pc:06x}: {o:?}");
        }
    }
}

/// p. 5-111: `compare (uns(AC0 RELOP #k8)) goto L8` compares an accumulator on 40 bits under M40 = 1 or C54CM = 1 and
/// on 32 otherwise (the unsigned reading: the value's low 40 or 32 bits), with `<` strict. The mutation tests'
/// survivors in the accumulator's reading and the relation.
#[test]
fn compare_and_branch_reads_the_accumulator_by_m40() {
    for (m40, c54, ac0, relop, k, taken) in [
        (true, false, 0x01_0000_0000u64, 0u32, 0u32, false),
        (false, true, 0x01_0000_0000, 0, 0, false),
        (false, false, 0x01_0000_0000, 0, 0, true),
        (false, false, 0x00_0000_0010, 0, 0x10, true),
        (false, false, 0x00_0000_0005, 1, 5, false),
        (false, false, 0x00_0000_0004, 1, 5, true),
    ] {
        let mut st = state(R);
        setf(R, &mut st, Flag::M40, m40);
        setf(R, &mut st, Flag::C54cm, c54);
        st.ac[0] = ac0;
        let code = enc(R, 140, &[acr(0), relop, 1, k, 0x10]);
        let next = CODE + code.len() as u32;
        let mut m = machine(R, st, mem(), &code);
        step_ok(&mut m);
        let want = if taken { next + 0x10 } else { next };
        assert_eq!(
            m.st.pc, want,
            "M40 {m40} C54CM {c54} AC0 {ac0:#x} relop {relop} k {k:#x}"
        );
    }
}
