// SPDX-License-Identifier: MPL-2.0

//! The pairing rules (SPRU375G §2.2): a pair's reads before its writes, the one-write-a-phase rule, the pairs
//! that may not be.

use super::*;

/// SPRU371F §2.10.1.3: ST0_55's DP field is DP(15-7); which stands when one packet loads DP and writes the field no
/// page says [U]: `DP = #9D10h || bit(ST0, #7) = #0` stops, changing nothing; DP's load alone shows in the field. The
/// mutation tests' survivor in the packet's DP bookkeeping.
#[test]
fn dp_and_its_st0_field_in_one_packet_stop() {
    let code = cat(&[enc(R, 151, &[0x9D10]), enc(R, 82, &[1, 7])]);
    let mut m = machine(R, state(R), mem(), &code);
    let before = m.st.clone();
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { .. })
    ));
    assert_eq!(m.st, before);
    let mut m = machine(R, state(R), mem(), &enc(R, 151, &[0x9D10]));
    step_ok(&mut m);
    assert_eq!((m.st.dp, m.st.st[0] & 0x01FF), (0x9D10, 0x9D10 >> 7));
}

/// SPRU375G §2.2: the members of a pair read the state before the packet (`T0 = T1 || T1 = T0` swaps).
#[test]
fn pair_reads_before_writes() {
    let mut st = state(R);
    st.t[0] = 0x1111;
    st.t[1] = 0x2222;
    let code = cat(&[enc(R, 56, &[0, tr(1), tr(0)]), enc(R, 56, &[1, tr(0), tr(1)])]);
    let mut m = machine(R, st, mem(), &code);
    step_ok(&mut m);
    assert_eq!((m.st.t[0], m.st.t[1], m.st.pc), (0x2222, 0x1111, end(&code)));
}

/// SPRU375G §2.2: one register written by both members stops; a pair longer than 6 bytes, or with a 16- or 23-bit
/// addressing constant, or with a member that cannot be paired, is illegal.
#[test]
fn pair_rules() {
    let both = cat(&[enc(R, 69, &[0, 1, tr(0)]), enc(R, 69, &[1, 2, tr(0)])]);
    let mut m = machine(R, state(R), mem(), &both);
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { .. })
    ));
    let long = cat(&[enc(R, 146, &[0x1234, 0, 0]), enc(R, 48, &[1, 5])]);
    let mut m = machine(R, state(R), mem(), &long);
    assert!(matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Illegal { .. })));
    let k16 = cat(&[enc(R, 229, &[tr(1), ABS16, 0x0300]), enc(R, 69, &[1, 2, tr(0)])]);
    let mut m = machine(R, state(R), mem(), &k16);
    assert!(matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Illegal { .. })));
    let intr = cat(&[enc(R, 216, &[3]), enc(R, 69, &[1, 2, tr(0)])]);
    let mut m = machine(R, state(R), mem(), &intr);
    assert!(matches!(m.step(&Lines::default()), Outcome::Stop(Stop::Illegal { .. })));
}

/// SPRU375G §2.2: "Modifying the data stack pointer (SP) or system stack pointer (SSP) in combination with" the stack
/// instructions -- a load of XSP or XSSP by revision 2's extended-register rows (`xdst = xsrc`, `XAdst = mar(Smem)`,
/// `XAdst = dbl(Lmem)`, xdst coded 4 or 5) modifies SP or SSP: paired with `push(src)` or `ACx = dbl(pop())` the
/// packet is refused; with an XARn destination it runs (the pair differential meets it at scale 2).
#[test]
fn an_extended_load_of_sp_does_not_pair_with_a_stack_instruction() {
    // the extended codes: 4 XSP, 5 XSSP, 8 + n XARn
    for (xddd, refused) in [(4u32, true), (5, true), (15, false)] {
        // `xdst = popboth()` into XSP first, a plain second: a stack instruction and an SP update in one member,
        // combined with nothing -- the packet runs
        let code = cat(&[enc(R, 106, &[0, xddd]), enc(R, 69, &[1, 2, tr(0)])]);
        let mut st = state(R);
        (st.ar[1], st.ar[6], st.sp, st.ssp) = (0x0100, 0x0200, 0x4000, 0x5000);
        let mut m = machine(R, st, mem(), &code);
        let o = m.step(&Lines::default());
        assert_eq!(o, Outcome::Retired, "popboth {xddd}");
        for first in [
            enc(R, 212, &[14, xddd]),
            enc(R, 354, &[ar(1), xddd]),
            enc(R, 363, &[ar(1), xddd]),
        ] {
            for second in [enc(R, 104, &[1, 10]), enc(R, 103, &[1, 1])] {
                let code = cat(&[first.clone(), second]);
                let mut st = state(R);
                (st.ar[1], st.ar[6]) = (0x0100, 0x0200);
                let mut m = machine(R, st, mem(), &code);
                let o = m.step(&Lines::default());
                assert_eq!(
                    matches!(o, Outcome::Stop(Stop::Illegal { .. })),
                    refused,
                    "{xddd}: {o:?}"
                );
            }
        }
    }
}

/// The delta register's `R2-LATER-FORMS` [U]: one of the eleven rows with a reserved bit set, in which SWPU067E's Table
/// 6-1 has another instruction, stops and changes nothing, alone, as a pair's second and as a soft-dual packet's; with
/// the bits 0 it runs.
#[test]
fn a_reserved_bit_a_later_manual_uses_stops() {
    let stops = |o: &Outcome| matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, what }) if what.contains("R2-LATER-FORMS"));
    for model in [R, L3] {
        for (row, fields, bits) in [
            (30, vec![0, arr(1), arr(2)], 4),
            (31, vec![0, arr(1), arr(2)], 4),
            (32, vec![0, arr(1), arr(2)], 4),
            (36, vec![0, arr(1), arr(2)], 4),
            (37, vec![0, arr(1), arr(2)], 4),
            (38, vec![0, arr(1), arr(2)], 4),
            (214, vec![0], 6),
            (215, vec![], 8),
            (216, vec![3], 2),
            (217, vec![3], 2),
            (239, vec![ar(1), 0, 0, 0, 0], 2),
        ] {
            let plain = enc(model, row, &fields);
            let set: Vec<(usize, u8)> = (0..plain.len())
                .flat_map(|i| (0..8).map(move |b| (i, 1u8 << b)))
                .filter(|(i, b)| reserved_bits(row, *i) & b != 0)
                .collect();
            assert_eq!(set.len(), bits, "row {row}");
            let o = machine(model, state(model), mem(), &plain).step(&Lines::default());
            assert!(!stops(&o), "row {row}: {o:?}");
            for (i, b) in set {
                let mut code = plain.clone();
                code[i] |= b;
                let mut m = machine(model, state(model), mem(), &code);
                let before = m.st.clone();
                let o = m.step(&Lines::default());
                assert!(stops(&o), "row {row}, byte {i}, {b:02x}: {o:?}");
                assert_eq!(m.st, before);
            }
        }
        let mar = |e: u32, low: u8| {
            let mut b = enc(model, 31, &[e, arr(1), arr(2)]);
            b[1] |= low;
            b
        };
        for low in [0u8, 1, 2, 4, 8] {
            let pair = cat(&[vec![NOP], mar(1, low)]);
            // `T0 = *AR1` before it
            let packet = ngfxe_c55x_ref::encode::soft_dual(&enc(model, 229, &[tr(0), ar(1)]), &mar(0, low), None);
            for code in [pair, packet] {
                let o = machine(model, state(model), mem(), &code).step(&Lines::default());
                assert_eq!(o == Outcome::Retired, low == 0, "{code:02x?}: {o:?}");
                assert_eq!(stops(&o), low != 0, "{code:02x?}: {o:?}");
            }
        }
    }
}

/// The delta register's `L3-PAIR-STATUS` [S]: a status bit both members of a pair write in one phase is undefined
/// (SPRU374G §2.2) -- under the Lead3 the second member's value stands; revision 2 stops but for CARRY
/// (`R2-PAIR-CARRY` [S]). Family B's packet path runs `SFTL AC0, #1 || SFTL AR1, #-1` (`50 00 51 91`; 03.10 0x84D64F):
/// both shifts done, CARRY the second's, AR1's bit 0. A revision-2 MP3 decoder runs `ADD AC1, AC0 || SFTL AR2, #1`
/// (`24 10 51 A0`): the sum and the shift done, CARRY the shift's, AR2's bit 15.
/// `MOV AC1, AC0 || XCCPART overflow(AC0)` (`22 10 9E E0`) over ACOV0 set: the move overflows AC0 (M40 =
/// 0) and sets ACOV0 in the execute phase, the XCCPART's test clears it there ("the corresponding ACOVx is cleared",
/// SPRU375G Table 1-3) -- the second's clear: ACOV0 ends clear.
#[test]
fn a_status_bit_both_members_write_takes_the_seconds_value() {
    let twice =
        |o: &Outcome| matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, what }) if *what == WRITTEN_TWICE);
    for (ac0, ar1, carry) in [
        (0x00_8000_0001u64, 0x0002u16, false),
        (0x00_0000_0001, 0x0003, true),
        (0x00_8000_0000, 0x0001, true),
    ] {
        for model in [L3, R] {
            let mut st = state(model);
            setf(model, &mut st, Flag::M40, false);
            setf(model, &mut st, Flag::Carry, !carry);
            (st.ac[0], st.ar[1]) = (ac0, ar1);
            let mut m = machine(model, st, mem(), &[0x50, 0x00, 0x51, 0x91]);
            let o = m.step(&Lines::default());
            assert!(!matches!(o, Outcome::Stop(_)), "{o:?}");
            assert_eq!(
                (m.st.ac[0], m.st.ar[1], m.st.pc),
                ((ac0 << 1) & 0xFFFF_FFFF, ar1 >> 1, CODE + 4)
            );
            assert_eq!(getf(model, &m.st, Flag::Carry), carry, "{ac0:010X}, {ar1:04X}");
        }
    }
    for (ac0, ar2, carry) in [(0x00_FFFF_FFFFu64, 0x0001u16, false), (1, 0x8001, true)] {
        for model in [L3, R] {
            let mut st = state(model);
            setf(model, &mut st, Flag::M40, false);
            setf(model, &mut st, Flag::Satd, false);
            setf(model, &mut st, Flag::Carry, !carry);
            (st.ac[0], st.ac[1], st.ar[2]) = (ac0, 1, ar2);
            let mut m = machine(model, st, mem(), &[0x24, 0x10, 0x51, 0xA0]);
            let o = m.step(&Lines::default());
            assert!(!matches!(o, Outcome::Stop(_)), "{o:?}");
            assert_eq!((m.st.ac[0], m.st.ar[2], m.st.pc), (ac0 + 1, ar2 << 1, CODE + 4));
            assert_eq!(getf(model, &m.st, Flag::Carry), carry, "{ac0:010X}, {ar2:04X}");
        }
    }
    for model in [L3, R] {
        let mut st = state(model);
        setf(model, &mut st, Flag::M40, false);
        setf(model, &mut st, Flag::Satd, false);
        setf(model, &mut st, Flag::Acov(0), true);
        st.ac[1] = 0x00_8000_0000;
        let mut m = machine(model, st, mem(), &[0x22, 0x10, 0x9E, 0xE0]);
        let o = m.step(&Lines::default());
        if model == L3 {
            assert!(!matches!(o, Outcome::Stop(_)), "{o:?}");
            assert_eq!(m.st.ac[0], 0x00_8000_0000, "the move ran");
            assert!(!getf(model, &m.st, Flag::Acov(0)), "the XCCPART's clear stands");
        } else {
            assert!(twice(&o), "{o:?}");
        }
    }
}

/// The delta register's `L3-PAIR-ONE-WORD` is the two members' writes: a lone instruction's dual write of one word --
/// `Xmem = LO(AC1), Ymem = HI(AC1)` with `*AR0+` and `*AR0` both at AR0, LO and HI one value -- stays SPRU371F §1.6's
/// undefined case under each model, and so as a pair's first member beside `T0 = #7` (`3D 74`): a stop (found by the
/// long tier's heavy runs of the row and program differentials and the mode matrices, row 176).
#[test]
fn one_member_s_two_writes_of_one_word_stop_even_with_one_value() {
    for model in [L3, R] {
        for paired in [false, true] {
            let mut st = state(model);
            st.mdp05 = 5;
            st.ar[0] = 0x0400;
            st.ac[1] = 0x00_1234_1234;
            let mut code = enc(model, 176, &[0, 1, 0, 0, 1]);
            if paired {
                code.extend([0x3D, 0x74]);
            }
            let mut m = machine(model, st, mem(), &code);
            let o = m.step(&Lines::default());
            assert!(
                matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, what }) if what.contains("written twice")),
                "{model:?}, paired {paired}: {o:?}"
            );
        }
    }
}
