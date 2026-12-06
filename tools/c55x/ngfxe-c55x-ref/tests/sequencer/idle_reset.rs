// SPDX-License-Identifier: MPL-2.0

//! IDLE (p. 5-172), the hardware and software resets, and the stack gate a reset closes.

use super::*;

/// p. 5-172 with US 6,658,578 §9 [R]: IDLE waits; an interrupt enabled in IER wakes it; with INTM = 1 execution
/// resumes after `idle` without an ISR, with INTM = 0 the ISR runs.
#[test]
fn p5_172_idle() {
    for intm in [true, false] {
        let mut st = state(R);
        setf(R, &mut st, Flag::Intm, intm);
        st.ier[0] = 1 << 4;
        st.ivpd = 0x0100;
        let mut mm = mem();
        mm.put_prog(0x01_0020, &[0x00, 0x00, 0x90, 0x00]);
        let code = cat(&[enc(R, 168, &[]), enc(R, 71, &[0, 1, tr(0)])]);
        let mut m = machine(R, st, mm, &code);
        step_ok(&mut m);
        assert!(m.st.idle);
        assert_eq!(m.step(&Lines::default()), Outcome::Idle);
        let req = Lines {
            request: [1 << 4, 0],
            ..Lines::default()
        };
        let o = m.step(&req);
        if intm {
            assert_eq!(o, Outcome::Retired);
            assert_eq!((m.st.t[0], m.st.ifr[0]), (1, 1 << 4));
        } else {
            assert_eq!(o, Outcome::Interrupt { vector: 4 });
            assert_eq!(m.st.pc, 0x9000);
        }
        assert!(!m.st.idle);
    }
}

/// p. 5-172 as `p5_172_idle` checks it, over the second pair of interrupt registers (IFR1 and IER1: vectors 16-23,
/// BERRINT, DLOGINT, RTOSINT; SPRU371F chapter 5): an interrupt wakes an idle CPU when its flag and its enable bit are
/// both set; an enable bit without its flag, a flag without its enable bit, or the two on different interrupts leave it
/// idle. The mutation tests' survivors in the wake-up test.
#[test]
fn idle_wakes_on_an_enabled_interrupt_of_ifr1() {
    for (ier1, ifr1, wakes) in [
        (0x0001u16, 0x0000u16, false),
        (0x0000, 0x0001, false),
        (0x0002, 0x0001, false),
        (0x0001, 0x0001, true),
    ] {
        let mut st = state(R);
        st.idle = true;
        st.ier[1] = ier1;
        st.ifr[1] = ifr1;
        let mut m = machine(R, st, mem(), &[]);
        let o = m.step(&Lines::default());
        assert_eq!(
            (o == Outcome::Idle, m.st.idle),
            (!wakes, !wakes),
            "IER1 {ier1:#x}, IFR1 {ifr1:#x}: {o:?}"
        );
    }
}

/// SPRU371F §5.5.1: a hardware reset loads the reset values, reads the stack configuration from the reset vector's bits
/// 29-28, and holds every interrupt off until SP and SSP are both written (note 2). The ISR clears INTM, then writes SP
/// and SSP; the gate opens at boundary 5 and the request is taken at 8, the sixth after the clear, with the pre-2.2
/// window (§2.10.2.8, the `intm_window` knob) as without it: the clear reaches acceptance five packets on in both, not
/// at once (the trace replay).
#[test]
fn hardware_reset_and_the_stack_gate() {
    for (window, at) in [(5u8, 8usize), (0, 8)] {
        let mut mm = mem();
        // the reset vector at FFFF00h: the 32-bit stack (10b), the ISR at 009000h; vector 2 at FFFF10h
        mm.put_prog(0xFF_FF00, &[0x20, 0x00, 0x90, 0x00]);
        mm.put_prog(0xFF_FF10, &[0x00, 0x00, 0xA0, 0x00]);
        let isr = cat(&[
            enc(R, 84, &[0, 11]),
            enc(R, 159, &[0x4000]),
            enc(R, 152, &[0x5000]),
            vec![NOP; 16],
        ]);
        mm.put_prog(0x9000, &isr);
        let mut cfg = Config::new(R);
        cfg.knobs.intm_window = window;
        let mut m = Reference::new(cfg, state(R), mm);
        let reset = Lines {
            reset: true,
            ..Lines::default()
        };
        assert_eq!(m.step(&reset), Outcome::Interrupt { vector: 0 });
        assert_eq!((m.st.pc, m.st.stack_mode, m.st.stack_init), (0x9000, 2, 0));
        assert_eq!(m.st.st, [0x3800, 0x2920, 0x7000, 0x1C00]);
        m.st.ier[0] = 1 << 2;
        let req = Lines {
            request: [1 << 2, 0],
            ..Lines::default()
        };
        let mut taken = None;
        for boundary in 2..=12 {
            match m.step(&req) {
                Outcome::Retired => {}
                Outcome::Interrupt { vector: 2 } => {
                    taken = Some(boundary);
                    break;
                }
                o => panic!("boundary {boundary}: {o:?}"),
            }
            if boundary == 4 {
                assert_eq!(m.st.stack_init, 3);
            }
        }
        assert_eq!(taken, Some(at), "window {window}");
        assert_eq!(m.st.pc, 0xA000);
    }
}

/// SPRU371F §5.5.1 note 2 in the 32-bit stack configuration, as `hardware_reset_and_the_stack_gate` reads it: a push,
/// which moves SSP with SP, initialises neither pointer [S, the note names initialisation] -- after `push(T0)` and `SP
/// = #4000h` the request still waits, and `SSP = #5000h` opens the gate. The mutation tests' survivor in the gate's SSP
/// test.
#[test]
fn a_push_initialises_no_stack_pointer() {
    let mut mm = mem();
    mm.put_prog(0xFF_FF00, &[0x20, 0x00, 0x90, 0x00]);
    mm.put_prog(0xFF_FF10, &[0x00, 0x00, 0xA0, 0x00]);
    let isr = cat(&[
        enc(R, 84, &[0, 11]),
        enc(R, 104, &[0, tr(0)]),
        enc(R, 159, &[0x4000]),
        vec![NOP; 4],
        enc(R, 152, &[0x5000]),
        vec![NOP; 8],
    ]);
    mm.put_prog(0x9000, &isr);
    let mut m = Reference::new(Config::new(R), state(R), mm);
    let reset = Lines {
        reset: true,
        ..Lines::default()
    };
    assert_eq!(m.step(&reset), Outcome::Interrupt { vector: 0 });
    assert_eq!(m.st.stack_mode, 2);
    m.st.ier[0] = 1 << 2;
    let req = Lines {
        request: [1 << 2, 0],
        ..Lines::default()
    };
    for boundary in 1..=8 {
        assert_eq!(m.step(&req), Outcome::Retired, "boundary {boundary}");
    }
    assert_eq!(m.st.stack_init, 3);
    assert_eq!(m.step(&req), Outcome::Interrupt { vector: 2 });
}

/// SPRU371F §2.10.4.7: MPNMC after a hardware reset "may be dependent on the state of predefined pins" -- the
/// `mpnmc_reset` knob [S]: ST3's reset value (1C00h) with MPNMC (bit 6 in both layouts) set when the knob is on, and
/// nothing else. The mutation tests' survivors in the reset's MPNMC.
#[test]
fn the_hardware_reset_takes_mpnmc_from_the_knob() {
    for model in [R, L3] {
        for (pin, st3) in [(false, 0x1C00u16), (true, 0x1C40)] {
            let mut mm = mem();
            mm.put_prog(0xFF_FF00, &[0x20, 0x00, 0x90, 0x00]);
            let mut cfg = Config::new(model);
            cfg.knobs.mpnmc_reset = pin;
            let mut m = Reference::new(cfg, state(model), mm);
            let reset = Lines {
                reset: true,
                ..Lines::default()
            };
            assert_eq!(m.step(&reset), Outcome::Interrupt { vector: 0 });
            assert_eq!(m.st.st[3], st3, "{model:?} pin {pin}");
        }
    }
}

/// SPRU375G p. 5-413, Table 5-5: `reset` loads ST0-ST2's software-reset values (ST3 and IVPD untouched), clears IFR
/// and T2, and runs the reset ISR.
#[test]
fn p5_413_software_reset() {
    let mut st = state(R);
    st.ifr = [0x00F0, 0x0003];
    st.t[2] = 7;
    st.st[3] = 0x1C04;
    st.dp = 0xFF80;
    st.st[0] |= 0x1FF;
    st.ivpd = 0x0100;
    let mut mm = mem();
    mm.put_prog(0x01_0000, &[0x10, 0x00, 0x90, 0x00]);
    let mut m = machine(R, st, mm, &enc(R, 215, &[]));
    step_ok(&mut m);
    assert_eq!(m.st.pc, 0x9000);
    assert_eq!(
        (m.st.ifr, m.st.t[2], m.st.st[3], m.st.dp & 0xFF80),
        ([0, 0], 0, 0x1C04, 0)
    );
    assert_eq!(m.st.st[0] & 0xFE00, 0x3800);
    assert!(getf(R, &m.st, Flag::Intm) && getf(R, &m.st, Flag::C54cm) && getf(R, &m.st, Flag::Sxmd));
    assert_eq!(m.st.stack_mode, 1);
}

/// SPRU371F §5.5.1 note 2: after a hardware reset interrupts wait until "the stack pointers are initialized by a
/// software write to each pointer" -- a load: `SP = SP + #0` and a push do not open the gate, `SP = #k` does [S, the
/// core's reading, shared].
#[test]
fn only_a_load_of_a_stack_pointer_opens_the_reset_gate() {
    for (code, loads) in [
        (enc(R, 99, &[0, 0]), false),
        (enc(R, 104, &[0, tr(0)]), false),
        (enc(R, 159, &[0x3000]), true),
    ] {
        let mut st = state(R);
        st.stack_init = 0;
        let mut m = machine(R, st, mem(), &code);
        step_ok(&mut m);
        assert_eq!(m.st.stack_init & 1 != 0, loads, "{code:02x?}");
    }
}
