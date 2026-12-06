// SPDX-License-Identifier: MPL-2.0

//! Block repeats (pp. 5-346..5-356; SPRU371F §2.9.2): `localrepeat` and `blockrepeat`, the two levels, a
//! branch out of a loop, the C54x-compatible mode's BRAF, the instruction queue's bound on a local loop.

use super::*;

/// p. 5-349's `localrepeat` example (the addresses rebased): RSA0 the first instruction of the loop, REA0 the last,
/// BRC0 counted down to 0, the body run BRC0 + 1 times.
#[test]
fn p5_349_localrepeat() {
    let body = cat(&[enc(R, 71, &[0, 1, tr(0)]), enc(R, 71, &[0, 2, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 3]), enc(R, 97, &[0, 2]), body]);
    let mut m = machine(R, state(R), mem(), &code);
    steps(&mut m, 2);
    assert_eq!((m.st.brc0, m.st.rsa[0], m.st.rea[0]), (3, CODE + 5, CODE + 7));
    steps(&mut m, 8);
    assert_eq!((m.st.t[0], m.st.t[1], m.st.brc0), (4, 8, 0));
    assert_eq!((m.st.pc, m.st.loop_ctx), (end(&code), 0));
}

/// pp. 5-347, 5-354: a loop inside a loop is level 1 (BRC1 reloaded from BRS1 at each start; BRS1 unchanged).
#[test]
fn nested_block_repeat() {
    let inner = cat(&[enc(R, 71, &[0, 1, tr(1)]), enc(R, 71, &[0, 1, tr(2)])]);
    let outer = cat(&[
        enc(R, 71, &[0, 1, tr(0)]),
        enc(R, 97, &[0, 2]),
        inner,
        enc(R, 71, &[0, 1, tr(3)]),
    ]);
    let code = cat(&[enc(R, 48, &[0, 1]), enc(R, 49, &[0, 2]), enc(R, 7, &[0, 8]), outer]);
    let mut m = machine(R, state(R), mem(), &code);
    steps(&mut m, 3);
    assert_eq!((m.st.brc1, m.st.brs1, m.st.rea[0]), (2, 2, CODE + 0x11));
    steps(&mut m, 18);
    assert_eq!(m.st.t, [2, 6, 6, 2]);
    assert_eq!((m.st.brc0, m.st.brc1, m.st.brs1, m.st.rea[1]), (0, 0, 2, CODE + 0x0F));
    assert_eq!((m.st.pc, m.st.loop_ctx), (end(&code), 0));
}

/// Level 0's last packet reached with level 1 active and its end elsewhere -- loops that do not nest, which only a
/// restored context or a rewritten REA1 makes: no page says what the loop does, and the packet stops [U].
#[test]
fn level_0_s_end_with_level_1_active_elsewhere_stops() {
    let code = vec![NOP; 4];
    let mut st = state(R);
    st.loop_ctx = 7;
    (st.rsa, st.rea, st.brc0, st.brc1) = ([CODE, 0x9000], [CODE + 2, 0x9004], 1, 1);
    let mut m = machine(R, st, mem(), &code);
    steps(&mut m, 2);
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { pc, .. }) if pc == CODE + 2
    ));
}

/// Both levels active and `goto L16` landing inside level 1's code and outside level 0's -- loops that do not nest,
/// which only a restored context or rewritten RSA/REA registers make: no page says which loop the branch clears, and
/// the packet stops [U]; landing outside both clears both, landing inside both keeps them (the program differential's
/// interrupts meet it).
#[test]
fn a_branch_into_level_1_and_out_of_level_0_stops() {
    // goto L16 over one NOP: from CODE to CODE + 4
    let code = cat(&[enc(R, 4, &[0, 1]), vec![NOP; 4]]);
    for (rsa, rea, want) in [
        ([0x9000, CODE], [0x9004, CODE + 6], None),
        ([0x9000, 0x9000], [0x9004, 0x9002], Some(0)),
        ([CODE, CODE], [CODE + 6, CODE + 6], Some(7)),
    ] {
        let mut st = state(R);
        st.loop_ctx = 7;
        (st.rsa, st.rea, st.brc0, st.brc1) = (rsa, rea, 1, 1);
        let mut m = machine(R, st, mem(), &code);
        let o = m.step(&Lines::default());
        match want {
            None => assert!(
                matches!(o, Outcome::Stop(Stop::Unspecified { pc, .. }) if pc == CODE),
                "{rsa:X?} {rea:X?}: {o:?}"
            ),
            Some(ctx) => assert_eq!((o, m.st.pc, m.st.loop_ctx), (Outcome::Retired, CODE + 4, ctx)),
        }
    }
}

/// p. 5-346: "the block-repeat operation can only be cleared by branching to a destination address outside the
/// active block-repeat loop" (a `blockrepeat`: a local loop's branches must stay inside it, below).
#[test]
fn branch_out_of_a_loop_clears_it() {
    let body = cat(&[enc(R, 96, &[0, 4]), enc(R, 71, &[0, 1, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 5]), enc(R, 7, &[0, 2]), body, vec![NOP; 4]]);
    let mut m = machine(R, state(R), mem(), &code);
    steps(&mut m, 3);
    assert_eq!((m.st.pc, m.st.loop_ctx, m.st.brc0, m.st.t[1]), (CODE + 0x0C, 0, 5, 0));
}

/// p. 5-349: "The only branch instructions allowed in a localrepeat structure are the branch instructions with a target
/// branch address pointing to an instruction included within the loop code and being at a higher address than the
/// branching instruction", and section 1.5's instructions (p. 5-348) include the calls: in a local loop a branch out
/// stops, a forward branch within runs, a call stops even when its condition is false.
#[test]
fn a_local_loops_branches_stay_forward_within_it() {
    // goto L7 out of the loop, from its first instruction
    let body = cat(&[enc(R, 96, &[0, 4]), enc(R, 71, &[0, 1, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 5]), enc(R, 97, &[0, 2]), body, vec![NOP; 4]]);
    let mut m = machine(R, state(R), mem(), &code);
    steps(&mut m, 2);
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { pc, .. }) if pc == CODE + 5
    ));
    // goto L7 over the next instruction, to the loop's last
    let body = cat(&[
        enc(R, 96, &[0, 2]),
        enc(R, 71, &[0, 1, tr(0)]),
        enc(R, 71, &[0, 1, tr(1)]),
    ]);
    let code = cat(&[enc(R, 48, &[0, 1]), enc(R, 97, &[0, 4]), body]);
    let mut m = machine(R, state(R), mem(), &code);
    steps(&mut m, 2 + 2 * 2);
    assert_eq!((m.st.t[0], m.st.t[1], m.st.pc, m.st.loop_ctx), (0, 2, end(&code), 0));
    // if (TC1) call L16 with TC1 clear
    let body = cat(&[enc(R, 139, &[0x64, 0x10]), enc(R, 71, &[0, 1, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 1]), enc(R, 97, &[0, 4]), body]);
    let mut st = state(R);
    setf(R, &mut st, Flag::Tc1, false);
    let mut m = machine(R, st, mem(), &code);
    steps(&mut m, 2);
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { pc, .. }) if pc == CODE + 5
    ));
}

/// Two program-flow effects in one packet -- a taken branch or return and a repeat's setup, or two repeats: no page
/// gives the next fetch and the loop context, and the packet stops [U]; a conditional return not taken is no flow
/// change, and beside a repeat the packet runs (the program differential meets it at scale 2).
#[test]
fn a_packet_with_two_program_flow_effects_stops() {
    // goto L16 || repeat(k8); blockrepeat{} || goto L16; repeat(k8) || blockrepeat{}
    for code in [
        cat(&[enc(R, 4, &[0, 0x20]), enc(R, 98, &[1, 3])]),
        cat(&[enc(R, 7, &[0, 4]), enc(R, 4, &[1, 0x20])]),
        cat(&[enc(R, 98, &[0, 1]), enc(R, 7, &[1, 4])]),
    ] {
        let mut m = machine(R, state(R), mem(), &code);
        assert!(matches!(
            m.step(&Lines::default()),
            Outcome::Stop(Stop::Unspecified { pc, .. }) if pc == CODE
        ));
    }
    // if (TC1) return || blockrepeat{}: taken, a stop; not taken, the loop set up
    for (tc1, stops) in [(true, true), (false, false)] {
        let code = cat(&[enc(R, 2, &[0, 0x64]), enc(R, 7, &[1, 4])]);
        let mut st = state(R);
        setf(R, &mut st, Flag::Tc1, tc1);
        let mut m = machine(R, st, mem(), &code);
        let o = m.step(&Lines::default());
        assert_eq!(
            matches!(o, Outcome::Stop(Stop::Unspecified { .. })),
            stops,
            "TC1 {tc1}: {o:?}"
        );
        if !stops {
            assert_eq!(
                (m.st.pc, m.st.loop_ctx & 0x0F, m.st.rsa[0]),
                (end(&code), 2, end(&code))
            );
        }
    }
}

/// p. 5-349 (C54CM = 1): only level 0, BRAF set while the loop runs; SPRU371F §2.10.2.2: "The last instruction of the
/// loop enters the decode phase, and BRC0 is decremented to 0. BRAF is automatically cleared one cycle later" -- the
/// last iteration runs with BRAF clear.
#[test]
fn c54cm_block_repeat_braf() {
    let mut st = state(R);
    setf(R, &mut st, Flag::C54cm, true);
    let body = cat(&[enc(R, 71, &[0, 1, tr(0)]), enc(R, 71, &[0, 1, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 1]), enc(R, 97, &[0, 2]), body]);
    let top = CODE + (code.len() - 4) as u32;
    let mut m = machine(R, st, mem(), &code);
    steps(&mut m, 2);
    assert!(getf(R, &m.st, Flag::Braf));
    steps(&mut m, 2);
    assert!(
        !getf(R, &m.st, Flag::Braf),
        "BRC0 decremented to 0: cleared, the last iteration to come"
    );
    assert_eq!((m.st.brc0, m.st.pc, m.st.t[0], m.st.t[1]), (0, top, 1, 1));
    steps(&mut m, 2);
    assert!(!getf(R, &m.st, Flag::Braf));
    assert_eq!((m.st.t[0], m.st.t[1], m.st.pc), (2, 2, end(&code)));
}

/// pp. 5-348, 5-355: a repeat instruction as the last instruction of a loop stops.
#[test]
fn repeat_as_the_last_instruction_of_a_loop_stops() {
    let body = cat(&[enc(R, 71, &[0, 1, tr(0)]), enc(R, 98, &[0, 1])]);
    let code = cat(&[enc(R, 48, &[0, 1]), enc(R, 97, &[0, 2]), body]);
    let mut m = machine(R, state(R), mem(), &code);
    steps(&mut m, 3);
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { .. })
    ));
}

/// SPRU371F §2.10.2.2 in the C54x-compatible mode: a block repeat started with BRC0 = 0 runs its body once -- its end
/// finds the count at 0 and ends the loop, BRAF cleared. The mutation tests' survivor in the C54x loop's decision.
#[test]
fn a_c54x_block_repeat_from_brc0_zero_runs_once() {
    let body = cat(&[enc(R, 71, &[0, 1, tr(0)]), enc(R, 71, &[0, 1, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 0]), enc(R, 7, &[0, 2]), body]);
    let mut st = state(R);
    setf(R, &mut st, Flag::C54cm, true);
    let mut m = machine(R, st, mem(), &code);
    steps(&mut m, 4);
    assert_eq!((m.st.t[0], m.st.t[1], m.st.brc0, m.st.pc), (1, 1, 0, end(&code)));
    assert!(!getf(R, &m.st, Flag::Braf));
}

/// SPRU375G pp. 5-348, 5-349 at level 1: a local loop's code may hold no call -- a `localrepeat` inside a `blockrepeat`
/// is level 1's local loop (SPRU371F Table 2-11's codes 8 and 9), and a call there stops as it does at level 0. The
/// mutation tests' survivor in the local level's codes.
#[test]
fn a_call_in_a_level_1_local_loop_stops() {
    let sub = 0x9000u32;
    let inner = cat(&[
        enc(R, 5, &[0, (sub - (CODE + 14)) & 0xFFFF]),
        enc(R, 71, &[0, 1, tr(1)]),
    ]);
    let outer = cat(&[enc(R, 97, &[0, 3]), inner, enc(R, 71, &[0, 1, tr(2)])]);
    let code = cat(&[enc(R, 48, &[0, 0]), enc(R, 49, &[0, 0]), enc(R, 7, &[0, 7]), outer]);
    let mut mm = mem();
    mm.put_prog(sub, &cat(&[enc(R, 94, &[0]), vec![NOP; 8]]));
    let mut m = machine(R, state(R), mm, &code);
    steps(&mut m, 4);
    assert!(matches!(m.st.loop_ctx & 0x0F, 8 | 9), "{:#x}", m.st.loop_ctx);
    assert_eq!(m.st.pc, CODE + 11);
    let o = m.step(&Lines::default());
    assert!(matches!(o, Outcome::Stop(Stop::Unspecified { .. })), "{o:?}");
}

/// SPRU375G p. 5-349: a branch in a local loop must land "at a higher address than the branching instruction": `goto`
/// to itself stops, `goto` to the next instruction runs. The mutation tests' survivor in the forward test.
#[test]
fn a_branch_to_itself_in_a_local_loop_stops() {
    for (l7, runs) in [(0x7Eu32, false), (0, true)] {
        let body = cat(&[enc(R, 96, &[0, l7]), enc(R, 71, &[0, 1, tr(1)])]);
        let code = cat(&[enc(R, 48, &[0, 0]), enc(R, 97, &[0, 2]), body]);
        let mut m = machine(R, state(R), mem(), &code);
        steps(&mut m, 2);
        assert_eq!(m.st.pc, CODE + 5);
        let o = m.step(&Lines::default());
        assert_eq!(o == Outcome::Retired, runs, "L7 {l7:#x}: {o:?}");
        if runs {
            assert_eq!(m.st.pc, CODE + 7);
        }
    }
}

/// SPRU371F §2.10.2.2 in the C54x-compatible mode: BRAF is the loop's status (no loop-context code); a near branch out
/// of the loop does not end it ("BRAF is not cleared by the execution of other call or branch instructions"); FB and
/// FCALL (`goto P24`, `call P24`) clear BRAF, their conditional forms do not; a write of 0 to BRC0 clears it. With
/// C54CM = 0, "BRAF is not used": `goto P24` leaves it. (the N-version differential.)
#[test]
fn c54cm_braf_rules() {
    // the loop: BRC0 = 1; localrepeat over two instructions; a near branch out from its first
    let body = cat(&[enc(R, 96, &[0, 0x10]), enc(R, 71, &[0, 1, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 1]), enc(R, 97, &[0, 2]), body]);
    let mut st = state(R);
    setf(R, &mut st, Flag::C54cm, true);
    let mut m = machine(R, st, mem(), &code);
    steps(&mut m, 3);
    assert!(getf(R, &m.st, Flag::Braf), "a near branch out keeps the C54x loop");
    assert_eq!(m.st.loop_ctx, 0, "no loop-context code in the C54x mode");
    // the far forms: goto P24 and call P24 clear BRAF with C54CM = 1 only; if (cond) goto P24 never
    for (row, fields, c54, cleared) in [
        (136u16, vec![0x00_9000u32], true, true),
        (137, vec![0x00_9000], true, true),
        (134, vec![0x64, 0x00_9000], true, false),
        (136, vec![0x00_9000], false, false),
    ] {
        let mut st = state(R);
        setf(R, &mut st, Flag::C54cm, c54);
        setf(R, &mut st, Flag::Braf, true);
        setf(R, &mut st, Flag::Tc1, true);
        let mut m = machine(R, st, mem(), &enc(R, row, &fields));
        step_ok(&mut m);
        assert_eq!(getf(R, &m.st, Flag::Braf), !cleared, "row {row}, C54CM {c54}");
    }
    // BRC0 = #0 over BRC0 = 0
    let mut st = state(R);
    setf(R, &mut st, Flag::C54cm, true);
    setf(R, &mut st, Flag::Braf, true);
    let mut m = machine(R, st, mem(), &enc(R, 48, &[0, 0]));
    step_ok(&mut m);
    assert!(!getf(R, &m.st, Flag::Braf));
}

/// SPRU375G p. 5-348 and Figure 5-2, the loop's first instruction at misalignment 3: 60 bytes run, 61 ending in a
/// single instruction stop, 61 ending in a pair run, 62 stop.
#[test]
fn a_local_loop_must_fit_the_queue() {
    for model in [R, L3] {
        for (n, pair_last, fits) in [
            (60usize, false, true),
            (61, false, false),
            (61, true, true),
            (62, true, false),
        ] {
            let last = if pair_last { 2 } else { 1 };
            let mut code = enc(model, 97, &[0, (n - last) as u32]);
            code.extend(core::iter::repeat_n(NOP, n - last));
            code.push(NOP);
            if pair_last {
                code.push(NOP | 1);
            }
            let mut st = state(model);
            st.brc0 = 1;
            let mut m = machine_at(model, st, mem(), CODE + 1, &code);
            let o = m.step(&Lines::default());
            assert_eq!(
                o == Outcome::Retired,
                fits,
                "{model:?} {n} bytes, pair last {pair_last}: {o:?}"
            );
        }
    }
}

/// SPRU375G p. 5-348, as `a_local_loop_must_fit_the_queue` reads it, over the loop's last packet whole: its bytes read
/// on from REA, so that the packet's length is its own -- a 4-byte `T0 = *abs16(#k16)`; a soft-dual pair (US 6,658,578
/// FIG. 47 [R], the Lead3's knob on), which may end on the 64th byte; an illegal pair longer than six bytes, judged as
/// the pair it is (its members' lengths, 7); a qualifier with no instruction before it, judged by its first byte. The
/// first instruction at misalignment 3, the last packet `start` bytes from the aligned address. The mutation tests'
/// survivors in the check's reading of the packet.
#[test]
fn the_queue_check_reads_the_loops_last_packet_whole() {
    let load = enc(R, 229, &[tr(0), ABS16, 0x0400]);
    let illegal_pair = cat(&[load.clone(), enc(R, 48, &[1, 3])]);
    let lone_qualifier = cat(&[enc(R, 221, &[]), load.clone()]);
    let soft_dual = vec![0x8A, 0x45, 0x84, 0xA5];
    for (what, model, last, start, fits) in [
        ("a 4-byte instruction", R, &load, 59usize, true),
        ("a 4-byte instruction", R, &load, 60, false),
        ("a soft-dual pair", L3, &soft_dual, 60, true),
        ("a soft-dual pair", L3, &soft_dual, 61, false),
        ("a 7-byte pair", R, &illegal_pair, 57, true),
        ("a 7-byte pair", R, &illegal_pair, 58, false),
        ("a lone qualifier", R, &lone_qualifier, 62, true),
    ] {
        let gap = start - 3;
        let mut code = enc(model, 97, &[0, gap as u32]);
        code.extend(core::iter::repeat_n(NOP, gap));
        code.extend_from_slice(last);
        let mut st = state(model);
        st.brc0 = 1;
        let mut mm = mem();
        let mut prog = code.clone();
        prog.extend_from_slice(&[NOP; 8]);
        mm.put_prog(CODE + 1, &prog);
        st.pc = CODE + 1;
        let mut cfg = Config::new(model);
        cfg.decode.soft_dual = model == L3;
        let mut m = Reference::new(cfg, st, mm);
        let o = m.step(&Lines::default());
        assert_eq!(o == Outcome::Retired, fits, "{what} at {start}: {o:?}");
    }
}

/// SPRU375G p. 5-348, as `a_local_loop_must_fit_the_queue` reads it, with a store paired with the `localrepeat`: the
/// loop's last packet, a `nop` ending at the queue's 63rd byte, fits whatever the store writes elsewhere -- here a word
/// in data page 1, which holds none of the loop's code. The mutation tests' survivor in the reader of program bytes
/// through the packet's pending writes.
#[test]
fn a_store_beside_localrepeat_leaves_the_loops_code_alone() {
    // `*AR1 = T0 || localrepeat{}` at CODE (4 bytes); the loop from CODE + 4 (aligned) to its last packet 62 bytes on
    let mut code = enc(R, 238, &[tr(0), ar(1)]);
    code.extend(enc(R, 97, &[1, 62]));
    code.extend(core::iter::repeat_n(NOP, 63));
    let mut st = state(R);
    st.brc0 = 1;
    st.arh[1] = 0x01;
    st.ar[1] = 0x0084;
    st.t[0] = 0xA420;
    let mut m = machine(R, st, mem(), &code);
    step_ok(&mut m);
    assert_eq!((m.st.rsa[0], m.st.rea[0]), (CODE + 4, CODE + 0x42));
    assert_eq!(m.mem.data_word(0x01_0084), 0xA420);
}
