// SPDX-License-Identifier: MPL-2.0

//! A dual operand whose two members modify one auxiliary register alike (the delta register's `L3-DUAL-ONE-MOD` and
//! `R2-DUAL-ONE-MOD` [D]). Both members read the same register value and it moves once; only then is v4's circular FIR
//! the FIR of its taps (`tests/tests/dsp_dual_pointer.rs`), and only then do the sums of a speech coder pair the right
//! coefficients. SPRU374G §3.4.2 rejects two different modifications, which stop in both models.

mod support;

use ngfxe_cpu_c55x::{Config, Stop};
use support::Asm;
use support::a_unit::{MOV_X_Y, core, step, stop, xy};

/// `MAC[R][40] [uns(]Xmem[)], [uns(]Cmem[)], ACd :: MAC[R][40] [uns(]Ymem[)], [uns(]Cmem[)], ACb`.
const MAC_MAC: &str = "10000011 mmmmmmnn nnnn00cc uwddbbgr";

#[test]
fn an_xmem_and_a_ymem_modifying_one_register_alike_move_it_once() {
    // MOV *AR2+, *AR2+: the word at AR2 read and written back, AR2 moved by 1 once
    for cfg in [Config::lead3(), Config::rev2()] {
        let mut a = Asm::default();
        a.ins(MOV_X_Y, &[(b'm', xy(2, 1)), (b'n', xy(2, 1))], None, &[]);
        let (mut c, mut bus) = core(cfg, &a);
        let r = c.regs_mut();
        (r.mdp05, r.arh[2], r.ar[2]) = (0x05, 0x05, 0x0100);
        bus.inner.put_words(0x05_0100, &[0x1234]);
        step(&mut c, &mut bus);
        assert_eq!(bus.reads, [0x05_0100]);
        assert_eq!(bus.writes, [(0x05_0100, 0x1234)]);
        assert_eq!(c.regs().ar[2], 0x0101);
        // *AR2+ with *AR2-: two values for one register stop
        let mut a = Asm::default();
        a.ins(MOV_X_Y, &[(b'm', xy(2, 1)), (b'n', xy(2, 2))], None, &[]);
        let (mut c, mut bus) = core(cfg, &a);
        c.regs_mut().ar[2] = 0x0100;
        assert!(matches!(stop(&mut c, &mut bus), Stop::Invalid(_)));
    }
}

#[test]
fn a_speech_coders_symmetric_sums_on_revision_2() {
    // the narrowband AMR encoder's step from its predictor to the two polynomials: MPY *AR2+, *CDP, AC1 ::
    // MPY *AR2+, *CDP, AC2, then MAS *AR3-, *CDP, AC2 :: MAC *AR3-, *CDP, AC1, five times: a[i] + a[11 - i] and
    // a[i] - a[11 - i], each pointer one word on a time
    let mut a = Asm::default();
    for _ in 0..5 {
        a.bytes.extend([0x82, 0x45, 0x10, 0x18, 0x83, 0x69, 0xA4, 0x24]);
    }
    let (mut c, mut bus) = core(Config::rev2(), &a);
    let r = c.regs_mut();
    (r.ar[2], r.ar[3], r.cdp) = (0x0101, 0x010A, 0x0200);
    let taps = [4096_u16, 1, 20, 300, 4000, 5, 600, 70, 8, 9000, 10];
    bus.inner.put_words(0x0100, &taps);
    bus.inner.put_words(0x0200, &[1]);
    for i in 1..=5 {
        step(&mut c, &mut bus);
        step(&mut c, &mut bus);
        let (x, y) = (u64::from(taps[i]), u64::from(taps[11 - i]));
        assert_eq!(c.regs().ac[1], x + y, "the sum of {i}");
        assert_eq!(
            c.regs().ac[2],
            x.wrapping_sub(y) & 0xFF_FFFF_FFFF,
            "the difference of {i}"
        );
    }
    assert_eq!((c.regs().ar[2], c.regs().ar[3], c.regs().cdp), (0x0106, 0x0105, 0x0200));
}

#[test]
fn the_circular_fir_s_dual_mac() {
    // MAC *AR4+, uns(*CDP), AC3 :: MAC *AR4+, uns(*CDP), AC0 (v4's circular FIR): both halves multiply the word at AR4
    // by the coefficient, and AR4 moves once
    let mut a = Asm::default();
    a.ins(
        MAC_MAC,
        &[
            (b'm', xy(4, 1)),
            (b'n', xy(4, 1)),
            (b'c', 0),
            (b'u', 0),
            (b'w', 1),
            (b'd', 3),
            (b'b', 0),
        ],
        None,
        &[],
    );
    let (mut c, mut bus) = core(Config::lead3(), &a);
    let r = c.regs_mut();
    (r.mdp05, r.dph) = (0x05, 0x05);
    (r.ar[4], r.cdp) = (0x0100, 0x0200);
    r.ac = [0x10, 0, 0, 0x20];
    bus.inner.put_words(0x05_0100, &[3]);
    bus.inner.put_words(0x05_0200, &[0xFFFB]);
    step(&mut c, &mut bus);
    // 3 x uns(0xFFFB) = 3 x 65,531 into each accumulator
    assert_eq!((c.regs().ac[3], c.regs().ac[0]), (0x20 + 196_593, 0x10 + 196_593));
    assert_eq!((c.regs().ar[4], c.regs().cdp), (0x0101, 0x0200));
}
