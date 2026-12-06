// SPDX-License-Identifier: MPL-2.0

//! Calls and returns (pp. 5-370..5-375, SPRU371F §4.4): the context saved and restored, the stacks, the flow
//! stage's stops.

use super::*;

/// pp. 5-85, 5-372 with SPRU371F §4.3: `call L16` then `return`, slow (the return address and loop context on the
/// stacks) and fast (in RETA/CFCT, whose old values go to the stacks).
#[test]
fn p5_85_372_call_return() {
    for mode in [0u8, 1] {
        let mut st = state(R);
        st.stack_mode = mode;
        st.reta = 0x12_3456;
        st.cfct = 0x02;
        let sub = 0x9000u32;
        let code = enc(R, 5, &[0, (sub - (CODE + 3)) & 0xFFFF]);
        let mut mm = mem();
        mm.put_prog(sub, &cat(&[enc(R, 69, &[0, 5, tr(0)]), enc(R, 94, &[0]), vec![NOP; 8]]));
        let mut m = machine(R, st, mm, &code);
        step_ok(&mut m);
        assert_eq!((m.st.pc, m.st.sp, m.st.ssp), (sub, 0x3FFF, 0x4FFF));
        let (hi, lo) = (m.mem.data_word(0x4FFF), m.mem.data_word(0x3FFF));
        if mode == 0 {
            assert_eq!((hi, lo, m.st.reta, m.st.cfct), (0x0212, 0x3456, CODE + 3, 0));
        } else {
            assert_eq!((hi, lo, m.st.reta), (0x0000, (CODE + 3) as u16, 0x12_3456));
        }
        steps(&mut m, 2);
        assert_eq!((m.st.pc, m.st.sp, m.st.ssp, m.st.t[0]), (CODE + 3, 0x4000, 0x5000, 5));
        assert_eq!((m.st.reta, m.st.cfct), (0x12_3456, 0x02));
    }
}

/// SPRU371F §§4.4.1, 4.4.3 inside a block repeat: the slow return's call saves the loop context in the system stack's
/// word beside PC(23-16), and `return` restores it, so the loop goes on after the subroutine -- `blockrepeat` over
/// `call sub` and `T1 = T1 + #1` with BRC0 = 1 calls twice. The mutation tests' survivor in the saved word.
#[test]
fn a_call_inside_a_block_repeat_keeps_the_loop() {
    let sub = 0x9000u32;
    let call = enc(R, 5, &[0, (sub - (CODE + 9)) & 0xFFFF]);
    let body = cat(&[call, enc(R, 71, &[0, 1, tr(1)])]);
    let code = cat(&[enc(R, 48, &[0, 1]), enc(R, 7, &[0, 3]), body]);
    let mut st = state(R);
    st.stack_mode = 1;
    let mut mm = mem();
    mm.put_prog(sub, &cat(&[enc(R, 71, &[0, 5, tr(0)]), enc(R, 94, &[0]), vec![NOP; 8]]));
    let mut m = machine(R, st, mm, &code);
    steps(&mut m, 2);
    let ctx = m.st.loop_ctx;
    assert_ne!(ctx, 0);
    step_ok(&mut m);
    assert_eq!(
        (m.st.pc, m.mem.data_word(0x4FFF), m.mem.data_word(0x3FFF)),
        (sub, u16::from(ctx) << 8, (CODE + 9) as u16)
    );
    steps(&mut m, 2);
    assert_eq!((m.st.pc, m.st.loop_ctx), (CODE + 9, ctx));
    steps(&mut m, 5);
    assert_eq!((m.st.t[0], m.st.t[1], m.st.pc, m.st.loop_ctx), (10, 2, end(&code), 0));
}

/// SPRU371F §1.4: a parallel store writes in the write phase, after the packet's flow has read what it reads. `*AR1
/// = T0 || return` with AR1 at the data stack's top (slow return) returns to the word the packet found, and the store
/// lands; `*AR1 = T0 || localrepeat{}` with AR1 at the loop's last packet, a `nop` ending at the queue's 63rd byte,
/// has the queue check read that `nop`, not the 4-byte load the store makes of it; the core returns to the word it
/// found too.
#[test]
fn a_parallel_store_lands_after_the_flows_reads() {
    let mut st = state(R);
    st.stack_mode = 1;
    st.sp = 0x3FFF;
    st.ssp = 0x4FFF;
    st.ar[1] = 0x3FFF;
    st.t[0] = 0xA000;
    let mut mm = mem();
    mm.set_data(0x3FFF, 0x9000);
    mm.set_data(0x4FFF, 0x0000);
    let code = cat(&[enc(R, 238, &[tr(0), ar(1)]), enc(R, 94, &[1])]);
    let mut m = machine(R, st, mm, &code);
    step_ok(&mut m);
    assert_eq!(
        (m.st.pc, m.st.sp, m.st.ssp, m.mem.data_word(0x3FFF)),
        (0x9000, 0x4000, 0x5000, 0xA000)
    );
    let mut code = enc(R, 238, &[tr(0), ar(1)]);
    code.extend(enc(R, 97, &[1, 62]));
    code.extend(core::iter::repeat_n(NOP, 63));
    let mut st = state(R);
    st.brc0 = 1;
    st.ar[1] = ((CODE + 0x42) >> 1) as u16;
    st.t[0] = 0xA411;
    let mut m = machine(R, st, mem(), &code);
    step_ok(&mut m);
    assert_eq!(
        (m.st.rea[0], m.mem.data_word((CODE + 0x42) >> 1)),
        (CODE + 0x42, 0xA411)
    );
}

/// p. 5-370: `if (ACOV0 = #0) return` (`!overflow(AC0)`) with ACOV0 = 0 returns; Table 1-3: a condition on
/// `overflow(ACx)` clears ACOVx, so `if (overflow(AC0)) return` with ACOV0 = 1 returns and leaves it 0.
#[test]
fn p5_370_conditional_return() {
    for (acov, code) in [(false, 0x70u32), (true, 0x60)] {
        let mut st = state(R);
        st.stack_mode = 1;
        setf(R, &mut st, Flag::Acov(0), acov);
        let mut mm = mem();
        mm.set_data(0x3FFF, 0x9000);
        mm.set_data(0x4FFF, 0x0000);
        st.sp = 0x3FFF;
        st.ssp = 0x4FFF;
        let mut m = machine(R, st, mm, &enc(R, 2, &[0, code]));
        step_ok(&mut m);
        assert!(!getf(R, &m.st, Flag::Acov(0)));
        assert_eq!((m.st.pc, m.st.sp, m.st.ssp), (0x9000, 0x4000, 0x5000));
    }
}

/// The Lead3 page model runs the same sequencer: a call and return with the stacks in page 0 [R].
#[test]
fn lead3_call_return() {
    let mut st = state(L3);
    st.stack_mode = 1;
    let sub = 0x9000u32;
    let code = enc(L3, 5, &[0, (sub - (CODE + 3)) & 0xFFFF]);
    let mut mm = mem();
    mm.put_prog(sub, &cat(&[enc(L3, 94, &[0]), vec![NOP; 8]]));
    let mut m = machine(L3, st, mm, &code);
    step_ok(&mut m);
    assert_eq!((m.st.pc, m.mem.data_word(0x3FFF)), (sub, (CODE + 3) as u16));
    step_ok(&mut m);
    assert_eq!((m.st.pc, m.st.sp, m.st.ssp), (CODE + 3, 0x4000, 0x5000));
}

/// A stop in a packet's flow stage names the packet: `return` with the stacks' tops in the MMR block (SPRU371F Table
/// 6-20), and `reset` over a reset vector with the reserved stack configuration (Table 4-2), stop at their own address,
/// not the next packet's.
#[test]
fn flow_stage_stops_name_the_packet() {
    for model in [R, L3] {
        let mut st = state(model);
        st.sp = 0x0010;
        st.ssp = 0x0020;
        st.stack_mode = 1;
        let mut m = machine(model, st, mem(), &enc(model, 94, &[0]));
        assert!(
            matches!(
                m.step(&Lines::default()),
                Outcome::Stop(Stop::Unspecified { pc: CODE, .. })
            ),
            "{model:?} return"
        );
        let mut st = state(model);
        st.ivpd = 0x0100;
        let mut mm = mem();
        mm.put_prog(0x01_0000, &[0x30, 0x00, 0x90, 0x00]);
        let mut m = machine(model, st, mm, &enc(model, 215, &[]));
        assert!(
            matches!(
                m.step(&Lines::default()),
                Outcome::Stop(Stop::Unspecified { pc: CODE, .. })
            ),
            "{model:?} reset"
        );
    }
}

/// A return restores only a loop context a call or an interrupt saves (SPRU371F Table 2-11's block-repeat codes, the
/// conditional-repeat bit with the single-repeat bit): a restored code 5, or 40h alone, stops at the return; 82h runs,
/// its unused bits 5-4 dropped.
#[test]
fn a_return_restores_only_a_defined_loop_context() {
    for model in [R, L3] {
        for (ctx, runs) in [(0x05u8, false), (0x40, false), (0x82, true), (0xB2, true)] {
            let mut st = state(model);
            st.stack_mode = 1;
            let mut mm = mem();
            // the stacks in page 0 (`state`'s SPH is 0): the return address 01:0000h and the loop context
            mm.set_data(0x5000, u16::from(ctx) << 8 | 0x01);
            mm.set_data(0x4000, 0x0000);
            let mut m = machine(model, st, mm, &enc(model, 94, &[0]));
            let o = m.step(&Lines::default());
            if runs {
                assert_eq!(o, Outcome::Retired, "{model:?} {ctx:02x}");
                assert_eq!(m.st.loop_ctx, ctx & !0x30, "{model:?} {ctx:02x}");
            } else {
                assert!(
                    matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, .. })),
                    "{model:?} {ctx:02x}: {o:?}"
                );
            }
        }
    }
}

/// SPRU371F §1.6 note: a dual data write to one address is undefined -- a call (its return address pushed on the data
/// stack and the loop context on the system stack, §4.4) with both stack tops at one word stops at the call; apart, it
/// runs.
#[test]
fn a_context_save_writing_one_word_twice_stops() {
    for model in [R, L3] {
        for (ssp, runs) in [(0x4000u16, false), (0x5000, true)] {
            let mut st = state(model);
            st.stack_mode = 1;
            st.ssp = ssp;
            let mut m = machine(model, st, mem(), &enc(model, 5, &[0, 0x10]));
            let o = m.step(&Lines::default());
            assert_eq!(o == Outcome::Retired, runs, "{model:?} SSP {ssp:#x}: {o:?}");
            if !runs {
                assert!(matches!(o, Outcome::Stop(Stop::Unspecified { pc: CODE, .. })), "{o:?}");
            }
        }
    }
}

/// SPRU371F Figure 1-7 (SP and SSP move in the address phase) and SPRU375G p. 5-330 (`popboth()` may load XSP or XSSP):
/// `XSSP = popboth()` ends with SSP the loaded word, SP one up.
#[test]
fn popboth_into_a_stack_pointer() {
    let mut st = state(R);
    st.sp = 0x3000;
    st.ssp = 0x5000;
    let mut mm = mem();
    mm.set_data(0x3000, 0x1234);
    mm.set_data(0x5000, 0x0007);
    let mut m = machine(R, st, mm, &enc(R, 106, &[0, 5]));
    step_ok(&mut m);
    assert_eq!((m.st.sp, m.st.ssp, m.st.sph), (0x3001, 0x1234, 0x07));
}
