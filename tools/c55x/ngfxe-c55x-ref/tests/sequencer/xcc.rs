// SPDX-License-Identifier: MPL-2.0

//! Execute conditionally (pp. 5-159..5-165): the lone and the paired forms, their conditions, what a false
//! condition still does in the address phase.

use super::*;

/// pp. 5-161..5-165: `if (TC1) execute(AD_unit)` / `execute(D_unit)` over `mar(*AR1+)` then `AC1 = AC1 + *AR1`. The
/// D-unit form lets the address phase run even when the condition is false.
#[test]
fn p5_161_165_execute_conditionally() {
    let (ad, d) = (enc(R, 218, &[0x64]), enc(R, 219, &[0x64]));
    for (xcc, tc1, ac1, ar1) in [
        (&ad, true, 0x6321u64, 0x0201u16),
        (&ad, false, 0x6320, 0x0200),
        (&d, true, 0x6321, 0x0201),
        (&d, false, 0x6321, 0x0201),
    ] {
        let mut st = state(R);
        st.ac[1] = 0x4300;
        st.ar[1] = 0x0200;
        setf(R, &mut st, Flag::Tc1, tc1);
        setf(R, &mut st, Flag::Carry, true);
        let mut mm = mem();
        mm.set_data(0x200, 0x2020);
        mm.set_data(0x201, 0x2021);
        let code = cat(&[
            xcc.clone(),
            enc(R, 231, &[ar_inc(1)]),
            enc(R, 252, &[ar(1), acr(1), acr(1)]),
        ]);
        let mut m = machine(R, st, mm, &code);
        steps(&mut m, 3);
        assert_eq!((m.st.ac[1], m.st.ar[1]), (ac1, ar1), "{xcc:02x?} TC1 {tc1}");
        assert!(!getf(R, &m.st, Flag::Carry));
    }
}

/// `L3-XCC-9E`: the 0x9E form is a pair's second and decides for the instruction before it. `AR1 = #1 || if (TC1)
/// execute(...)` sets AR1 only when TC1 is set, and `AR4 = #3` after the pair runs either way; with the condition
/// false the D-unit form keeps the address phase of the instruction before it (`AR3 = *AR2+`: AR2 moves, AR3 is not
/// loaded) and the AD-unit form does not; a 0x96 form paired by an enable bit after it stops \[U\]; a 0x9E entered on
/// its own makes nothing conditional \[S\]. Both page models. The 0x9F form is `L3-XCC-9F`'s, below.
#[test]
fn the_paired_execute_conditionally() {
    for model in [R, L3] {
        for (row, tc1, ar1) in [(225u16, true, 1u16), (225, false, 0), (226, true, 1), (226, false, 0)] {
            let mut st = state(model);
            setf(model, &mut st, Flag::Tc1, tc1);
            let code = cat(&[
                enc(model, 69, &[0, 1, arr(1)]),
                enc(model, row, &[0x64]),
                enc(model, 69, &[0, 3, arr(4)]),
            ]);
            let mut m = machine(model, st, mem(), &code);
            step_ok(&mut m);
            assert_eq!(m.st.pc, CODE + 4, "{model:?} row {row}: one packet of two");
            step_ok(&mut m);
            assert_eq!((m.st.ar[1], m.st.ar[4]), (ar1, 3), "{model:?} row {row} TC1 {tc1}");
        }
        for (row, ar2) in [(225u16, 0x0200u16), (226, 0x0201)] {
            let mut st = state(model);
            st.ar[2] = 0x0200;
            setf(model, &mut st, Flag::Tc1, false);
            let mut mm = mem();
            mm.set_data(0x200, 0x1234);
            let code = cat(&[enc(model, 229, &[arr(3), ar_inc(2)]), enc(model, row, &[0x64])]);
            let mut m = machine(model, st, mm, &code);
            step_ok(&mut m);
            assert_eq!((m.st.ar[2], m.st.ar[3]), (ar2, 0), "{model:?} row {row}");
        }
        let code = cat(&[enc(model, 218, &[0x64]), enc(model, 69, &[1, 1, arr(1)])]);
        let mut m = machine(model, state(model), mem(), &code);
        assert!(
            matches!(
                m.step(&Lines::default()),
                Outcome::Stop(Stop::Unspecified { pc: CODE, .. })
            ),
            "{model:?}: a 0x96 form paired by an enable bit"
        );
        let mut st = state(model);
        setf(model, &mut st, Flag::Tc1, false);
        let code = cat(&[enc(model, 225, &[0x64]), enc(model, 69, &[0, 3, arr(4)])]);
        let mut m = machine(model, st, mem(), &code);
        steps(&mut m, 2);
        assert_eq!(m.st.ar[4], 3, "{model:?}: a 0x9E alone makes nothing conditional");
    }
}

/// `L3-XCC-9F`, a reading this reference adopts from the firmware's evidence, not from TI's text (the pages name the
/// use "with a previous instruction" and give it no opcode), so the core's agreement with it here confirms nothing on
/// its own: the 0x9F form is a pair's second too, the instruction before it runs whatever the condition, and the
/// condition, read on the state before the pair, decides for the packet after the pair, one instruction or an
/// enable-bit pair, as the form alone does. `AR1 = #1 || if (TC1) execute(...)` sets AR1 either way and `AR4 = #3`
/// after the pair only when TC1 is set; with the condition false the D-unit form keeps the address phase of the packet
/// after the pair (`AR3 = *AR2+`: AR2 moves, AR3 is not loaded) and the AD-unit form does not. Both page models.
#[test]
fn the_9f_execute_conditionally_decides_for_the_packet_after_its_pair() {
    for model in [R, L3] {
        for (row, tc1, ar4) in [(227u16, true, 3u16), (227, false, 0), (228, true, 3), (228, false, 0)] {
            let mut st = state(model);
            setf(model, &mut st, Flag::Tc1, tc1);
            let code = cat(&[
                enc(model, 69, &[0, 1, arr(1)]),
                enc(model, row, &[0x64]),
                enc(model, 69, &[0, 3, arr(4)]),
            ]);
            let mut m = machine(model, st, mem(), &code);
            step_ok(&mut m);
            assert_eq!(
                (m.st.pc, m.st.ar[1]),
                (CODE + 4, 1),
                "{model:?} row {row} TC1 {tc1}: one packet of two, the move run"
            );
            step_ok(&mut m);
            assert_eq!(
                (m.st.pc, m.st.ar[4]),
                (end(&code), ar4),
                "{model:?} row {row} TC1 {tc1}"
            );
        }
        for (row, ar2) in [(227u16, 0x0200u16), (228, 0x0201)] {
            let mut st = state(model);
            st.ar[2] = 0x0200;
            setf(model, &mut st, Flag::Tc1, false);
            let mut mm = mem();
            mm.set_data(0x200, 0x1234);
            let code = cat(&[
                enc(model, 69, &[0, 1, arr(1)]),
                enc(model, row, &[0x64]),
                enc(model, 229, &[arr(3), ar_inc(2)]),
            ]);
            let mut m = machine(model, st, mm, &code);
            steps(&mut m, 2);
            assert_eq!((m.st.ar[1], m.st.ar[2], m.st.ar[3]), (1, ar2, 0), "{model:?} row {row}");
        }
        // the use "with a previous instruction and two paralleled instructions": `AR4 = #3 || AR6 = #2` after the
        // pair runs or not as one
        for (row, tc1, moved) in [
            (227u16, true, (3u16, 2u16)),
            (227, false, (0, 0)),
            (228, true, (3, 2)),
            (228, false, (0, 0)),
        ] {
            let mut st = state(model);
            setf(model, &mut st, Flag::Tc1, tc1);
            let code = cat(&[
                enc(model, 69, &[0, 1, arr(1)]),
                enc(model, row, &[0x64]),
                enc(model, 69, &[0, 3, arr(4)]),
                enc(model, 69, &[1, 2, arr(6)]),
            ]);
            let mut m = machine(model, st, mem(), &code);
            steps(&mut m, 2);
            assert_eq!(
                (m.st.pc, m.st.ar[1], (m.st.ar[4], m.st.ar[6])),
                (end(&code), 1, moved),
                "{model:?} row {row} TC1 {tc1}"
            );
        }
    }
}

/// `L3-XCC-9F`'s condition is read on the state before the pair: `T1 = #0 || if (T1 != #0) execute(AD_unit)` from
/// T1 = 5 runs `AR4 = #3` after it, and `T1 = #5 || ...` from T1 = 0 does not, though the move has run by then. A 0x9F
/// entered on its own (a branch into its pair) decides for the packet after it as the form alone does \[S\].
#[test]
fn the_9f_execute_conditionally_reads_its_condition_as_the_pair_starts() {
    for model in [R, L3] {
        for (before, k, ar4) in [(5u16, 0u32, 3u16), (0, 5, 0)] {
            let mut st = state(model);
            st.t[1] = before;
            let code = cat(&[
                enc(model, 69, &[0, k, tr(1)]),
                enc(model, 227, &[0x15]),
                enc(model, 69, &[0, 3, arr(4)]),
            ]);
            let mut m = machine(model, st, mem(), &code);
            steps(&mut m, 2);
            assert_eq!(
                (m.st.t[1], m.st.ar[4]),
                (k as u16, ar4),
                "{model:?} T1 {before} then {k}"
            );
        }
        for (tc1, ar4) in [(true, 3u16), (false, 0)] {
            let mut st = state(model);
            setf(model, &mut st, Flag::Tc1, tc1);
            let code = cat(&[enc(model, 227, &[0x64]), enc(model, 69, &[0, 3, arr(4)])]);
            let mut m = machine(model, st, mem(), &code);
            steps(&mut m, 2);
            assert_eq!(m.st.ar[4], ar4, "{model:?}: a 0x9F alone, TC1 {tc1}");
        }
    }
}

/// What `L3-XCC-9F`'s reading cannot take stops: a program-control packet after the pair (no execute-conditionally
/// controls one), a partner that is itself an execute-conditionally or a program-control instruction (no use pairs
/// them), and a pair under a lone 0x96's verdict (an execute-conditionally controlling one). With the reading's knob
/// off the form stops wherever it is \[U\], as before the evidence.
#[test]
fn what_the_9f_execute_conditionally_cannot_take_stops() {
    use ngfxe_c55x_ref::decode::DecodeKnobs;
    let undef_at = |m: &mut Reference, at: u32| {
        let o = m.step(&Lines::default());
        matches!(o, Outcome::Stop(Stop::Unspecified { pc, .. }) if pc == at)
    };
    for model in [R, L3] {
        let mut st = state(model);
        setf(model, &mut st, Flag::Tc1, true);
        let code = cat(&[
            enc(model, 69, &[0, 1, arr(1)]),
            enc(model, 227, &[0x64]),
            enc(model, 96, &[0, 0x10]),
        ]);
        let mut m = machine(model, st, mem(), &code);
        step_ok(&mut m);
        assert!(undef_at(&mut m, CODE + 4), "{model:?}: a branch after the pair");
        for first in [enc(model, 218, &[0x64]), enc(model, 96, &[0, 0x10])] {
            let code = cat(&[first.clone(), enc(model, 227, &[0x64])]);
            let mut m = machine(model, state(model), mem(), &code);
            assert!(undef_at(&mut m, CODE), "{model:?}: the partner {first:02x?}");
        }
        let code = cat(&[
            enc(model, 218, &[0x64]),
            enc(model, 69, &[0, 1, arr(1)]),
            enc(model, 227, &[0x64]),
        ]);
        let mut st = state(model);
        setf(model, &mut st, Flag::Tc1, true);
        let mut m = machine(model, st, mem(), &code);
        step_ok(&mut m);
        assert!(undef_at(&mut m, CODE + 2), "{model:?}: under a 0x96's verdict");
        // the knob off: the pair stops where it starts
        let mut mm = mem();
        let mut code = cat(&[enc(model, 69, &[0, 1, arr(1)]), enc(model, 227, &[0x64])]);
        code.extend_from_slice(&[NOP; 8]);
        mm.put_prog(CODE, &code);
        let cfg = Config {
            decode: DecodeKnobs {
                xcc_after_previous: false,
                ..DecodeKnobs::default()
            },
            ..Config::new(model)
        };
        let mut m = Reference::new(cfg, state(model), mm);
        step_ok(&mut m);
        assert!(undef_at(&mut m, CODE + 2), "{model:?}: the knob off");
    }
}

/// No interrupt is taken between a 0x9F pair and the packet after it, which its verdict decides for \[S\]; it is taken
/// after.
#[test]
fn no_interrupt_between_a_9f_pair_and_its_packet() {
    let mut st = state(R);
    setf(R, &mut st, Flag::Intm, false);
    st.ier[0] = 1 << 5;
    st.ivpd = 0x0100;
    let mut mm = mem();
    mm.put_prog(0x01_0028, &[0x00, 0x00, 0x90, 0x00]);
    let code = cat(&[
        enc(R, 69, &[0, 1, arr(1)]),
        enc(R, 227, &[0x64]),
        enc(R, 71, &[0, 1, tr(0)]),
    ]);
    let mut m = machine(R, st, mm, &code);
    let req = Lines {
        request: [1 << 5, 0],
        ..Lines::default()
    };
    step_ok(&mut m);
    assert_eq!(m.step(&req), Outcome::Retired);
    assert_eq!(m.step(&Lines::default()), Outcome::Interrupt { vector: 5 });
}

/// No interrupt is taken between an execute-conditionally and the packet it controls [S]; it is taken after.
#[test]
fn no_interrupt_between_xcc_and_its_packet() {
    let mut st = state(R);
    setf(R, &mut st, Flag::Intm, false);
    st.ier[0] = 1 << 5;
    st.ivpd = 0x0100;
    let mut mm = mem();
    mm.put_prog(0x01_0028, &[0x00, 0x00, 0x90, 0x00]);
    let code = cat(&[enc(R, 218, &[0x64]), enc(R, 71, &[0, 1, tr(0)])]);
    let mut m = machine(R, st, mm, &code);
    step_ok(&mut m);
    let req = Lines {
        request: [1 << 5, 0],
        ..Lines::default()
    };
    assert_eq!(m.step(&req), Outcome::Retired);
    assert_eq!(m.step(&Lines::default()), Outcome::Interrupt { vector: 5 });
}

/// SPRU371F Figure 1-7 ("SP during pushes and pops" among the address phase's registers) and SPRU375G p. 5-163
/// ("operations performed in the address phase are always executed"): under a false `if (TC1) execute(D_unit)`,
/// `T1 = pop()` moves SP and loads nothing; `pshboth(XAR1)` moves SP and SSP.
#[test]
fn a_false_execute_d_unit_still_moves_the_stack_pointers() {
    for (row, vals, sp, ssp) in [
        (102u16, vec![0, tr(1)], 0x4001u16, 0x5000u16),
        (107, vec![0, 9], 0x3FFF, 0x4FFF),
    ] {
        let mut st = state(R);
        st.t[1] = 0x1111;
        setf(R, &mut st, Flag::Tc1, false);
        let code = cat(&[enc(R, 219, &[0x64]), enc(R, row, &vals)]);
        let mut m = machine(R, st, mem(), &code);
        steps(&mut m, 2);
        assert_eq!(
            (m.st.sp, m.st.ssp, m.st.t[1], m.st.pc),
            (sp, ssp, 0x1111, end(&code)),
            "row {row}"
        );
    }
}

/// SPRU375G p. 5-163 ("operations performed in the address phase are always executed") over the delta register's rows:
/// `MDP05 = #40h` (`L3-MDP-K7`) loads in the address phase, as its family's `DPH = #k7` does, so a false
/// `if (TC1) execute(D_unit)` leaves it loading; `MDP05 = *AR1` (`L3-MDP-LOAD`) reads memory in the execute phase and
/// loads nothing. The mutation tests' survivors in the delta rows' stage.
#[test]
fn a_false_execute_d_unit_and_the_delta_rows() {
    for (row, vals, mdp05) in [
        (delta_row("L3-MDP-K7", 0).0, vec![0, 0x40], 0x40u8),
        (delta_row("L3-MDP-LOAD", 0).0, vec![ar(1)], 0x07),
    ] {
        let mut st = state(L3);
        st.mdp05 = 0x07;
        st.ar[1] = 0x0300;
        setf(L3, &mut st, Flag::Tc1, false);
        let mut mm = mem();
        mm.set_data(0x07_0300, 0x0055);
        let code = cat(&[enc(L3, 219, &[0x64]), enc(L3, row, &vals)]);
        let mut m = machine(L3, st, mm, &code);
        steps(&mut m, 2);
        assert_eq!((m.st.mdp05, m.st.pc), (mdp05, end(&code)), "row {row}");
    }
}

/// Table 6-2 pp. 6-17..6-18, the conditions' last group: 78h is `TC1 | TC2` -- true with either set, false with
/// neither -- and 77h is reserved: revision 2 stops on it, the Lead3's knob reads it true (US 6,658,578 Table 61's note
/// [R]). Over `if (cond) execute(AD_unit)` and `T0 = T0 + #1`. The mutation tests' survivors in the group's decoding.
#[test]
fn the_last_condition_group() {
    for (model, code, tc1, tc2, runs) in [
        (R, 0x78u32, true, false, Some(true)),
        (R, 0x78, false, true, Some(true)),
        (R, 0x78, false, false, Some(false)),
        (R, 0x77, true, true, None),
        (L3, 0x77, false, false, Some(true)),
    ] {
        let mut st = state(model);
        setf(model, &mut st, Flag::Tc1, tc1);
        setf(model, &mut st, Flag::Tc2, tc2);
        let code_bytes = cat(&[enc(model, 218, &[code]), enc(model, 71, &[0, 1, tr(0)])]);
        let mut m = machine(model, st, mem(), &code_bytes);
        let o = m.step(&Lines::default());
        match runs {
            None => assert!(
                matches!(o, Outcome::Stop(Stop::Unspecified { .. })),
                "{model:?} {code:#x}: {o:?}"
            ),
            Some(v) => {
                assert_eq!(o, Outcome::Retired, "{model:?} {code:#x}");
                step_ok(&mut m);
                assert_eq!(m.st.t[0], u16::from(v), "{model:?} {code:#x} TC1 {tc1} TC2 {tc2}");
            }
        }
    }
}

/// `L3-XCC-9E`'s decode knob names the paired execute-conditionally's head: set to 0x9F, the 0x9F form is the pair's
/// second that decides for the instruction before it, and a 0x9E form -- the head the knob does not name -- stops
/// \[U\].
#[test]
fn the_paired_execute_conditionally_is_the_knobs_head() {
    use ngfxe_c55x_ref::decode::DecodeKnobs;
    let with_9f = |model: PageModel, st, code: &[u8]| {
        let mut mm = mem();
        let mut code = code.to_vec();
        code.extend_from_slice(&[NOP; 8]);
        mm.put_prog(CODE, &code);
        let cfg = Config {
            decode: DecodeKnobs {
                xcc_second_head: 0x9F,
                ..DecodeKnobs::default()
            },
            ..Config::new(model)
        };
        Reference::new(cfg, st, mm)
    };
    for model in [R, L3] {
        for (tc1, ar1) in [(true, 1u16), (false, 0)] {
            let mut st = state(model);
            setf(model, &mut st, Flag::Tc1, tc1);
            let code = cat(&[enc(model, 69, &[0, 1, arr(1)]), enc(model, 227, &[0x64])]);
            let mut m = with_9f(model, st, &code);
            step_ok(&mut m);
            assert_eq!((m.st.pc, m.st.ar[1]), (CODE + 4, ar1), "{model:?}: 9Fh, TC1 {tc1}");
        }
        // the other head takes `L3-XCC-9F`'s reading: under the default knob a 9Fh form pairs and decides for the
        // packet after the pair; under the 9Fh knob a 9Eh form does (`xcc_after_previous`)
        for (head_row, knob_9f) in [(227u16, false), (225, true)] {
            let code = cat(&[
                enc(model, 69, &[0, 1, arr(1)]),
                enc(model, head_row, &[0x64]),
                enc(model, 69, &[0, 3, arr(4)]),
            ]);
            let st = state(model);
            let mut m = if knob_9f {
                with_9f(model, st, &code)
            } else {
                machine(model, st, mem(), &code)
            };
            step_ok(&mut m);
            assert_eq!(
                (m.st.pc, m.st.ar[1]),
                (CODE + 4, 1),
                "{model:?} row {head_row}: one packet, the move run"
            );
            step_ok(&mut m);
            assert_eq!(
                m.st.ar[4], 0,
                "{model:?} row {head_row}: TC1 clear, the packet after skipped"
            );
        }
    }
}
