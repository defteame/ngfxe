// SPDX-License-Identifier: MPL-2.0

//! Software and hardware interrupts (pp. 5-411..5-418, SPRU371F chapter 5): priority, INTM and its window, NMI.

use super::*;

/// pp. 5-411..5-412: `intr(#3)`: the frame (SP-1 ST2, SP-2 ST1, SP-3 PC(15-0); SSP-1 ST0(15-9), SSP-2 DBSTAT, SSP-3
/// loop:PC(23-16)), INTM and DBGM set, the ISR from bytes 1-3 of IVPD:18h; then `return_int` restores it all. In
/// the fast-return configuration the return address and loop context go to RETA/CFCT and their old values to the
/// stacks. p. 5-417: `trap` leaves INTM alone.
#[test]
fn p5_411_417_intr_trap_return_int() {
    let (intr, trap) = (enc(R, 216, &[3]), enc(R, 217, &[3]));
    for (mode, code, sets_intm) in [
        (0u8, &intr, true),
        (1, &intr, true),
        (2, &intr, true),
        (1, &trap, false),
    ] {
        let mut st = state(R);
        st.stack_mode = mode;
        st.ivpd = 0x0100;
        st.dbstat = 0x1234;
        st.reta = 0x00_4321;
        setf(R, &mut st, Flag::Intm, false);
        setf(R, &mut st, Flag::Tc2, true);
        let (st0, st1, st2) = (st.st[0], st.st[1], st.st[2]);
        let mut mm = mem();
        mm.put_prog(0x01_0018, &[0x00, 0x00, 0x90, 0x00]);
        mm.put_prog(0x9000, &cat(&[enc(R, 95, &[0]), vec![NOP; 8]]));
        let mut m = machine(R, st, mm, code);
        step_ok(&mut m);
        let ret = CODE + 2;
        assert_eq!((m.st.pc, m.st.sp, m.st.ssp), (0x9000, 0x3FFD, 0x4FFD), "mode {mode}");
        assert_eq!(getf(R, &m.st, Flag::Intm), sets_intm);
        assert!(getf(R, &m.st, Flag::Dbgm));
        let sp: Vec<u16> = [0x3FFF, 0x3FFE, 0x3FFD].iter().map(|a| m.mem.data_word(*a)).collect();
        let ssp: Vec<u16> = [0x4FFF, 0x4FFE, 0x4FFD].iter().map(|a| m.mem.data_word(*a)).collect();
        let lo = if mode == 0 { 0x4321 } else { ret as u16 };
        assert_eq!(sp, vec![st2, st1, lo]);
        assert_eq!(ssp, vec![st0 & 0xFE00, 0x1234, 0x0000]);
        if mode == 0 {
            assert_eq!(m.st.reta, ret);
        }
        step_ok(&mut m);
        assert_eq!((m.st.pc, m.st.sp, m.st.ssp), (ret, 0x4000, 0x5000));
        assert_eq!((m.st.st[0], m.st.st[1], m.st.dbstat), (st0, st1, 0x1234));
        assert_eq!(m.st.reta, 0x00_4321);
    }
}

/// SPRU371F Table 5-2: two pending maskable interrupts are taken by hardware priority (16 before 3); IFR's flag is
/// cleared as it is taken; INTM = 1 holds both.
#[test]
fn interrupt_priority_and_intm() {
    let mut st = state(R);
    st.ivpd = 0x0100;
    st.ivph = 0x0200;
    st.ier = [1 << 3, 1 << 0];
    st.stack_mode = 1;
    let mut mm = mem();
    mm.put_prog(0x01_0018, &[0x00, 0x00, 0x90, 0x00]);
    mm.put_prog(0x02_0080, &[0x00, 0x00, 0xA0, 0x00]);
    let code = vec![NOP; 4];
    let req = Lines {
        request: [1 << 3, 1 << 0],
        ..Lines::default()
    };
    let mut m = machine(R, st.clone(), mm.clone(), &code);
    assert_eq!(m.step(&req), Outcome::Retired, "INTM = 1 holds them");
    assert_eq!(m.st.ifr, [1 << 3, 1 << 0]);
    setf(R, &mut st, Flag::Intm, false);
    let mut m = machine(R, st, mm, &code);
    assert_eq!(m.step(&req), Outcome::Interrupt { vector: 16 });
    assert_eq!((m.st.pc, m.st.ifr), (0xA000, [1 << 3, 0]));
    assert!(getf(R, &m.st, Flag::Intm));
}

/// NMI is taken whatever INTM and IER say (SPRU371F §5.3).
#[test]
fn nmi_is_not_maskable() {
    let mut st = state(R);
    st.ivpd = 0x0100;
    let mut mm = mem();
    mm.put_prog(0x01_0008, &[0x00, 0x00, 0x90, 0x00]);
    let mut m = machine(R, st, mm, &[NOP; 2]);
    let nmi = Lines {
        nmi: true,
        ..Lines::default()
    };
    assert_eq!(m.step(&nmi), Outcome::Interrupt { vector: 1 });
    assert_eq!(m.st.pc, 0x9000);
}

/// SPRU371F §2.10.2.8, before revision 2.2: "an interrupt can be taken in between any of the 5 instructions following
/// the INTM set instruction" (the `intm_window` knob, default 5 [S]). With INTM = 0, a request first raised at any of
/// the five boundaries after `bit(ST1, #11) = #1` is taken, one raised at the sixth is not; with the window closed (0:
/// revision 2.2 and later) the set masks it at once. The mutation tests' survivors in the window's reading of INTM.
#[test]
fn a_set_of_intm_leaves_five_boundaries_open() {
    for (window, at, taken) in [
        (5u8, 1usize, true),
        (5, 2, true),
        (5, 3, true),
        (5, 4, true),
        (5, 5, true),
        (5, 6, false),
        (0, 1, false),
    ] {
        let mut st = state(R);
        setf(R, &mut st, Flag::Intm, false);
        st.ier[0] = 1 << 4;
        st.ivpd = 0x0100;
        let mut mm = mem();
        mm.put_prog(0x01_0020, &[0x00, 0x00, 0x90, 0x00]);
        mm.put_prog(CODE, &cat(&[enc(R, 85, &[0, 11]), vec![NOP; 16]]));
        let mut cfg = Config::new(R);
        cfg.knobs.intm_window = window;
        let mut m = Reference::new(cfg, st, mm);
        step_ok(&mut m);
        assert!(getf(R, &m.st, Flag::Intm));
        steps(&mut m, at - 1);
        let req = Lines {
            request: [1 << 4, 0],
            ..Lines::default()
        };
        let o = m.step(&req);
        assert_eq!(
            o == Outcome::Interrupt { vector: 4 },
            taken,
            "window {window}, boundary {at} after the set: {o:?}"
        );
    }
}

/// SPRU371F §2.10.2.8's pre-2.2 window follows "the INTM set instruction"; `intr(k5)` sets INTM as its branch to the
/// service routine does (pp. 5-411..5-412, as `p5_411_417_intr_trap_return_int` checks), and a maskable request raised
/// at the routine's first boundary waits (the `intm_window` knob at its default, 5). The mutation tests' survivor in
/// the window's exceptions.
#[test]
fn a_software_interrupt_masks_at_once() {
    let mut st = state(R);
    st.ivpd = 0x0100;
    st.ier[0] = 1 << 4;
    setf(R, &mut st, Flag::Intm, false);
    let mut mm = mem();
    mm.put_prog(0x01_0018, &[0x00, 0x00, 0x90, 0x00]);
    mm.put_prog(0x01_0020, &[0x00, 0x00, 0xA0, 0x00]);
    mm.put_prog(0x9000, &[NOP; 8]);
    let mut m = machine(R, st, mm, &enc(R, 216, &[3]));
    step_ok(&mut m);
    assert_eq!(m.st.pc, 0x9000);
    assert!(getf(R, &m.st, Flag::Intm));
    let req = Lines {
        request: [1 << 4, 0],
        ..Lines::default()
    };
    assert_eq!(m.step(&req), Outcome::Retired);
    assert_eq!((m.st.pc, m.st.ifr[0]), (0x9001, 1 << 4));
}

/// SPRS076O §3.5.2 and its pin table ("when NMI is activated, the interrupt is always performed"): an NMI detected at a
/// boundary that takes nothing -- between a standalone execute-conditionally and its instruction -- is held and taken
/// at the next boundary.
#[test]
fn an_nmi_waits_out_a_boundary_that_takes_nothing() {
    let code = cat(&[enc(R, 218, &[0x64]), enc(R, 71, &[0, 1, tr(1)]), vec![NOP; 4]]);
    let mut m = machine(R, state(R), mem(), &code);
    step_ok(&mut m);
    let nmi = Lines {
        nmi: true,
        ..Lines::default()
    };
    assert_eq!(m.step(&nmi), Outcome::Retired);
    assert!(m.st.nmi_pending);
    assert_eq!(m.step(&Lines::default()), Outcome::Interrupt { vector: 1 });
    assert!(!m.st.nmi_pending);
}

/// A request held at `boundary` (INTM `intm` at the start) of `code` under the `intm_window` knob `window`: the step
/// of the first 14 it was taken at, if one.
fn taken_from(code: &[u8], intm: bool, window: u8, boundary: usize) -> Option<usize> {
    let mut st = state(R);
    setf(R, &mut st, Flag::Intm, intm);
    st.ier[0] = 1 << 4;
    st.ivpd = 0x0100;
    let mut mm = mem();
    mm.put_prog(0x01_0020, &[0x00, 0x00, 0x90, 0x00]);
    mm.put_prog(0x9000, &[NOP; 8]);
    mm.put_prog(CODE, code);
    let mut cfg = Config::new(R);
    cfg.knobs.intm_window = window;
    let mut m = Reference::new(cfg, st, mm);
    steps(&mut m, boundary);
    let req = Lines {
        request: [1 << 4, 0],
        ..Lines::default()
    };
    (boundary..14).find(|_| m.step(&req) == Outcome::Interrupt { vector: 4 })
}

/// SPRU371F §2.10.2.8: INTM "is updated in the execute phase of the pipeline", five packets behind the decode where an
/// interrupt is taken -- a clear too [C, D]: after `bit(ST1, #11) = #0` from INTM = 1 a request is taken at the sixth
/// boundary, under both readings of the knob; and changes closer than five packets each arrive in turn --
/// `bit(ST1, #11) = #0; nop; bit(ST1, #11) = #1`, the firmware's wait loops' shape (A 04.08 `0x01F585`), leaves
/// boundaries 6 and 7 open before revision 2.2 and none from it.
#[test]
fn a_clear_of_intm_reaches_acceptance_five_packets_on() {
    let clear = cat(&[enc(R, 84, &[0, 11]), vec![NOP; 16]]);
    for window in [5u8, 0] {
        for at in 0..=8usize {
            assert_eq!(
                taken_from(&clear, true, window, at),
                Some(at.max(6)),
                "window {window}: a clear, the request from boundary {at}"
            );
        }
    }
    let wait = cat(&[enc(R, 84, &[0, 11]), vec![NOP], enc(R, 85, &[0, 11]), vec![NOP; 16]]);
    for at in 0..=9usize {
        let want = match at {
            0..=6 => Some(6),
            7 => Some(7),
            _ => None,
        };
        assert_eq!(
            taken_from(&wait, true, 5, at),
            want,
            "window 5: the wait loop, the request from boundary {at}"
        );
        assert_eq!(
            taken_from(&wait, true, 0, at),
            None,
            "window 0: the wait loop, the request from boundary {at}"
        );
    }
}
