// SPDX-License-Identifier: MPL-2.0

//! Single repeats (SPRU375G pp. 5-357..5-369): `repeat(k)`, `repeat(CSR)` and its updates, the conditional
//! repeat and its exit, RPTC, the rows Table 1-4 forbids repeating.

use super::*;

/// p. 5-362 Example 1: `repeat(#3)` then `AC1 = AC1 + (*AR3+ * *AR4+)` runs four times; p. 5-364: `repeat(CSR)` with
/// CSR = 3 the same, CSR unchanged.
#[test]
fn p5_362_364_repeat() {
    for csr in [false, true] {
        let mut st = state(R);
        st.ar[3] = 0x0200;
        st.ar[4] = 0x0400;
        st.csr = 3;
        let rpt = if csr { enc(R, 90, &[0]) } else { enc(R, 98, &[0, 3]) };
        let code = cat(&[rpt, enc(R, 198, &[3, 1, 4, 1, 1, 1, 0, 0, 0, 0])]);
        let mut m = machine(R, st, mac_data(), &code);
        step_ok(&mut m);
        assert_eq!(m.st.rptc, 3);
        steps(&mut m, 4);
        assert_eq!(m.st.ac[1], 0x00_3376_AD10);
        assert_eq!((m.st.ar[3], m.st.ar[4], m.st.rptc, m.st.csr), (0x0204, 0x0404, 0, 3));
        assert_eq!((m.st.pc, m.st.loop_ctx), (end(&code), 0));
    }
}

/// p. 5-361: RPTC "must not be accessed when it is being decremented in the repeat single mechanism": the repeated
/// `@RPTC = T2` (MMR 44h) stops [U]; the same store outside a repeat writes the counter.
#[test]
fn rptc_through_its_mmr_under_a_single_repeat_stops() {
    let mut st = state(R);
    st.t[2] = 7;
    (st.dp, st.dph) = (0, 0);
    st.st[0] &= !0x01FF;
    let store = enc(R, 238, &[tr(2), 0x44 << 1]);
    let mut m = machine(R, st.clone(), mem(), &cat(&[enc(R, 98, &[0, 3]), store.clone()]));
    step_ok(&mut m);
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { .. })
    ));
    let mut m = machine(R, st, mem(), &store);
    step_ok(&mut m);
    assert_eq!(m.st.rptc, 7);
}

/// The Lead3 reads it (`L3-RPTC-READ`): `repeat(#3)` over `*AR2+ = *AR3` with AR3 on MMR 44h stores the iterations left
/// after each, and the repeat ends as any other; revision 2 stops.
#[test]
fn rptc_read_under_a_single_repeat() {
    for model in [L3, R] {
        let mut st = state(model);
        st.ar[2] = 0x0500;
        st.ar[3] = 0x0044;
        let code = cat(&[enc(model, 98, &[0, 3]), enc(model, 175, &[3, 0, 2, 1])]);
        let mut m = machine(model, st, mem(), &code);
        step_ok(&mut m);
        if model == R {
            assert!(matches!(
                m.step(&Lines::default()),
                Outcome::Stop(Stop::Unspecified { .. })
            ));
            continue;
        }
        steps(&mut m, 4);
        let left: Vec<u16> = (0x0500..0x0504).map(|a| m.mem.data_word(a)).collect();
        assert_eq!(left, [3, 2, 1, 0]);
        assert_eq!((m.st.rptc, m.st.pc, m.st.loop_ctx), (0, end(&code), 0));
    }
}

/// pp. 5-365..5-369: `repeat(CSR), CSR += k4` (and `-= k4`, `+= TAx`): RPTC takes the old CSR, CSR changes.
#[test]
fn p5_365_369_repeat_csr_update() {
    for (head, want) in [
        (enc(R, 92, &[0, 2]), 5u16),
        (enc(R, 93, &[0, 2]), 1),
        (enc(R, 91, &[0, tr(1)]), 0x0103),
    ] {
        let mut st = state(R);
        st.csr = 3;
        st.t[1] = 0x0100;
        let code = cat(&[head.clone(), enc(R, 71, &[0, 1, tr(0)])]);
        let mut m = machine(R, st, mem(), &code);
        step_ok(&mut m);
        assert_eq!((m.st.rptc, m.st.csr), (3, want), "{head:02x?}");
        steps(&mut m, 4);
        assert_eq!((m.st.t[0], m.st.pc), (4, end(&code)), "{head:02x?}");
    }
}

/// p. 5-359: `while (AC1 > #0 && (RPTC < #7)) repeat` with `AC1 = AC1 - (T0 * *AR1)`: RPTC 4107h, then 4106h at the
/// first iteration; eight iterations; RPTC 4100h after -- the condition stays in RPTC(15-8) (p. 5-357), where the
/// example shows 0000h (erratum E13).
#[test]
fn p5_359_while_repeat() {
    let mut st = state(R);
    st.ac[1] = 0x00_2359_0340;
    st.t[0] = 0x0340;
    st.ar[1] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0x2354);
    let code = cat(&[enc(R, 1, &[0, 0x41, 7]), enc(R, 251, &[ar(1), 0, 0, 1, 0, 1])]);
    let mut m = machine(R, st, mm, &code);
    step_ok(&mut m);
    assert_eq!(m.st.rptc, 0x4107);
    step_ok(&mut m);
    assert_eq!(m.st.rptc, 0x4106);
    steps(&mut m, 7);
    assert_eq!(m.st.ac[1], 0x00_1FC2_7B40);
    assert_eq!((m.st.rptc, m.st.csr, m.st.pc), (0x4100, 0, end(&code)));
}

/// p. 5-358's exit table, built: `while (AC0 > #0 && (RPTC < #9)) repeat` over `*AR2+ = AC0 || AC0 = AC0 - #1` with
/// AC0 = 3. The fourth iteration tests false: RPTC(7-0) = 7 not performed, CSR = 4; its store still happens (the
/// `rptcc_exit_store` knob) and its register write does not; AR2 keeps the failing iteration's and the four behind
/// it's modifications (`rptcc_lookahead`), so `repeat(CSR)` over `mar(*AR2-)` rewinds it to after the last store.
#[test]
fn p5_358_while_repeat_exit() {
    for lookahead in [true, false] {
        let mut st = state(R);
        st.ac[0] = 3;
        st.ar[2] = 0x0500;
        let body = cat(&[enc(R, 238, &[acr(0), ar_inc(2)]), enc(R, 72, &[1, 1, acr(0)])]);
        let code = cat(&[enc(R, 1, &[0, 0x40, 9]), body]);
        let mut cfg = Config::new(R);
        cfg.knobs.rptcc_lookahead = lookahead;
        let mut mm = mem();
        let mut prog = code.clone();
        prog.extend_from_slice(&[NOP; 8]);
        mm.put_prog(CODE, &prog);
        let mut m = Reference::new(cfg, st, mm);
        steps(&mut m, 5);
        assert_eq!((m.st.ac[0], m.st.rptc, m.st.csr), (0, 0x4007, 4));
        let stored: Vec<u16> = (0x500..0x504).map(|a| m.mem.data_word(a)).collect();
        assert_eq!(stored, vec![3, 2, 1, 0]);
        assert_eq!(m.st.ar[2], if lookahead { 0x0508 } else { 0x0504 });
        assert_eq!((m.st.pc, m.st.loop_ctx), (end(&code), 0));
    }
}

/// A conditional repeat that runs to its count leaves RPTC(7-0) = 0 and CSR = 0 (p. 5-358, "Never"), and its
/// condition in RPTC(15-8) (p. 5-357).
#[test]
fn p5_358_while_repeat_never_false() {
    let mut st = state(R);
    st.ac[0] = 100;
    st.csr = 9;
    let code = cat(&[enc(R, 1, &[0, 0x40, 2]), enc(R, 72, &[0, 1, acr(0)])]);
    let mut m = machine(R, st, mem(), &code);
    steps(&mut m, 4);
    assert_eq!((m.st.ac[0], m.st.rptc, m.st.csr, m.st.pc), (97, 0x4000, 0, end(&code)));
}

/// p. 5-361: `repeat(#k16)` loads RPTC with k16 and the next instruction runs k16 + 1 times, RPTC counting down on its
/// 16 bits (a conditional repeat's count is RPTC's low byte, its condition the high byte: p. 5-357). With k16 = 100h
/// the instruction is still repeating after its third run, RPTC FDh. The mutation tests' survivors in the count's
/// choice.
#[test]
fn a_single_repeat_counts_on_sixteen_bits() {
    let rpt = enc(R, 6, &[0, 0x0100]);
    let at = CODE + rpt.len() as u32;
    let mut m = machine(R, state(R), mem(), &cat(&[rpt, enc(R, 71, &[0, 1, tr(0)])]));
    step_ok(&mut m);
    assert_eq!(m.st.rptc, 0x0100);
    steps(&mut m, 3);
    assert_eq!((m.st.t[0], m.st.rptc, m.st.pc), (3, 0x00FD, at));
}

/// Table 1-4 (pp. 1-20..1-22): its `†` rows -- `Smem = K16` (row 392) among them -- cannot be repeated with the
/// `*(#k23)` addressing alone; with `*abs16(#k16)` or an indirect address a single repeat runs them. The mutation
/// tests' survivors in the k23 test (the instruction's length against its row's with a 16-bit extension).
#[test]
fn a_single_repeat_refuses_the_k23_forms_alone() {
    for (fields, runs) in [
        (vec![ar(1), 0x0005], true),
        (vec![ABS16, 0x0005, 0x0400], true),
        (vec![K23, 0x0005, 0x00_0400], false),
    ] {
        let mut st = state(R);
        st.ar[1] = 0x0400;
        let code = cat(&[enc(R, 98, &[0, 1]), enc(R, 392, &fields)]);
        let mut m = machine(R, st, mem(), &code);
        step_ok(&mut m);
        let o = m.step(&Lines::default());
        assert_eq!(o == Outcome::Retired, runs, "{fields:x?}: {o:?}");
        if runs {
            step_ok(&mut m);
            assert_eq!((m.st.pc, m.mem.data_word(0x0400)), (end(&code), 0x0005), "{fields:x?}");
        }
    }
}

/// Table 1-4 (pp. 1-20..1-22): a repeated instruction that cannot be repeated stops.
#[test]
fn not_repeatable_stops() {
    let code = cat(&[enc(R, 98, &[0, 2]), enc(R, 98, &[0, 2])]);
    let mut m = machine(R, state(R), mem(), &code);
    step_ok(&mut m);
    let before = m.st.clone();
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { .. })
    ));
    assert_eq!(m.st, before, "a stop changes nothing");
}

/// The rows the differential's generator filters by: `not_repeatable` answers the reference's reading of SPRU375G Table
/// 1-4 (a single repeat itself, row 1, and `idle`, row 168, may not be repeated; a store, row 238, may); `uses_stack`
/// names the rows that push or pop (`if (cond) return`, row 2; `Smem = pop()`, row 236; not row 238). The mutation
/// tests' survivors in the two predicates.
#[test]
fn the_row_predicates_the_generator_filters_by() {
    assert!(not_repeatable(1) && not_repeatable(168) && !not_repeatable(238));
    assert!(uses_stack(2) && uses_stack(236) && !uses_stack(238));
}

/// SPRU371F §1.6 note: one word written twice by a packet is undefined -- the failing iteration of a conditional
/// repeat, whose stores are made (p. 5-358), included: `Xmem = LO(AC1), Ymem = HI(AC1)` with `*AR0+` and `*AR0` both at
/// AR0 stops at the repeated packet.
#[test]
fn a_failing_repeat_s_stores_to_one_word_stop() {
    let mut st = state(R);
    st.t[2] = 5;
    st.ar[0] = 0x0400;
    let code = cat(&[enc(R, 1, &[0, 0x26, 0]), enc(R, 176, &[0, 1, 0, 0, 1])]);
    let mut m = machine(R, st, mem(), &code);
    step_ok(&mut m);
    assert!(matches!(
        m.step(&Lines::default()),
        Outcome::Stop(Stop::Unspecified { pc, .. }) if pc == CODE + 3
    ));
}
