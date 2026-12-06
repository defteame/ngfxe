// SPDX-License-Identifier: MPL-2.0

//! The manuals' valued worked examples, re-typed as vectors: SPRU375G chapter 5 (the algebraic twins of SPRU374G's
//! examples [S: taken from SPRU375G to keep the reference's sources apart from the core's]) and SPRU371F. Each test
//! names its page and mnemonic; an example the text contradicts follows the text and says so (an erratum).

mod support;

use ngfxe_c55x_ref::model::status::Flag;
use ngfxe_c55x_ref::shared::{Memory, PageModel};
use support::*;

const R: PageModel = PageModel::Rev2;

fn mem() -> Memory {
    Memory::new(0x5EED)
}

/// p. 5-5 Example 1: `AC1 = |AC0|` with M40 = 1.
#[test]
fn p5_5_abs_ac_m40() {
    let mut st = state(R);
    st.ac[0] = 0x82_0000_1234;
    st.ac[1] = 0x00_0000_2000;
    setf(R, &mut st, Flag::M40, true);
    let mut m = machine(R, st, mem(), &enc(R, 64, &[0, acr(0), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x7D_FFFF_EDCC);
}

/// p. 5-5 Examples 2 and 3: `AC1 = |AR1|` (0 sets CARRY; a negative AR1 extended by SXMD is negated).
#[test]
fn p5_5_abs_ar() {
    let mut st = state(R);
    st.ar[1] = 0;
    st.ac[1] = 0x2000;
    let mut m = machine(R, st, mem(), &enc(R, 64, &[0, arr(1), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0);
    assert!(getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.ar[1] = 0x8700;
    let mut m = machine(R, st, mem(), &enc(R, 64, &[0, arr(1), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_0000_7900);
}

/// p. 5-6 Examples 4 and 5: `T1 = |AC0|` on AC0(15-0).
#[test]
fn p5_6_abs_t() {
    for (ac, want) in [(0x80_0002_1234u64, 0x1234u16), (0x80_0002_9234, 0x6DCC)] {
        let mut st = state(R);
        st.ac[0] = ac;
        st.t[1] = 0x2000;
        let mut m = machine(R, st, mem(), &enc(R, 64, &[0, acr(0), tr(1)]));
        step_ok(&mut m);
        assert_eq!(m.st.t[1], want);
    }
}

/// p. 5-13: `T1 = T0 + *AR3+` — the A-unit addition. The example shows CARRY 0 -> 1 (a carry out of bit 15); the text
/// gives CARRY to the D-unit ALU only (SPRU371F §2.10.1.2) and is followed: CARRY stays 0 (erratum E11).
#[test]
fn p5_13_add_t_smem() {
    let mut st = state(R);
    st.ar[3] = 0x0302;
    st.t[0] = 0x3300;
    let mut mm = mem();
    mm.set_data(0x0302, 0xEF00);
    let mut m = machine(R, st, mm, &enc(R, 252, &[ar_inc(3), tr(1), tr(0)]));
    step_ok(&mut m);
    assert_eq!((m.st.t[1], m.st.ar[3]), (0x2200, 0x0303));
    assert!(!getf(R, &m.st, Flag::Carry));
}

/// p. 5-19: `AC0 = AC1 + (*AR1 << T0)`. The example shows CARRY 0 -> 1, which no carry out of bit 31 explains;
/// the text's rule is followed (erratum E4): CARRY stays 0.
#[test]
fn p5_19_add_smem_shift_tx() {
    let mut st = state(R);
    st.ac[1] = 0x00_2300_0000;
    st.t[0] = 0x000C;
    st.ar[1] = 0x0200;
    setf(R, &mut st, Flag::Sxmd, false);
    let mut mm = mem();
    mm.set_data(0x0200, 0x0300);
    let mut m = machine(R, st, mm, &enc(R, 279, &[ar(1), 1, 0, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0x00_2330_0000);
    assert!(!getf(R, &m.st, Flag::Acov(0)));
    assert!(!getf(R, &m.st, Flag::Carry));
}

/// p. 5-32 Example 2: `AC1 = adsc(*AR1, AC0, TC2)` with TC2 = 1: an addition that overflows and carries.
#[test]
fn p5_32_adsc() {
    let mut st = state(R);
    st.ac[0] = 0x00_EC00_0000;
    st.ar[1] = 0x0200;
    setf(R, &mut st, Flag::Tc2, true);
    setf(R, &mut st, Flag::Sxmd, false);
    let mut mm = mem();
    mm.set_data(0x0200, 0x3300);
    let mut m = machine(R, st, mm, &enc(R, 284, &[ar(1), 0, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x01_1F00_0000);
    assert!(getf(R, &m.st, Flag::Acov(1)));
    assert!(getf(R, &m.st, Flag::Carry));
}

/// p. 5-35: `AC2 = ads2c(*AR2, AC0, T1, TC1, TC2)` with TC1 = 1, TC2 = 0.
#[test]
fn p5_35_ads2c() {
    let mut st = state(R);
    st.ac[0] = 0x00_EC00_0000;
    st.ar[2] = 0x0201;
    st.t[1] = 2;
    setf(R, &mut st, Flag::Tc1, true);
    let mut mm = mem();
    mm.set_data(0x0201, 0x3300);
    let mut m = machine(R, st, mm, &enc(R, 281, &[ar(2), 0, 2, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[2], 0x00_EC00_CC00);
    assert!(getf(R, &m.st, Flag::Acov(2)));
    assert!(!getf(R, &m.st, Flag::Carry));
}

/// p. 5-39: `AC1 = AC1 & AC0`.
#[test]
fn p5_39_and() {
    let mut st = state(R);
    st.ac[0] = 0x7E_2355_4FC0;
    st.ac[1] = 0x0F_E340_5678;
    let mut m = machine(R, st, mem(), &enc(R, 59, &[0, acr(0), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x0E_2340_4640);
}

/// p. 5-46: `*AR1 = *AR1 & #0FC0`; p. 5-47: `TC1 = *AR0 & #0060h`.
#[test]
fn p5_46_47_and_memory() {
    let mut st = state(R);
    st.ar[1] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0x5678);
    let mut m = machine(R, st, mm, &enc(R, 381, &[ar(1), 0x0FC0]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x0300), 0x0640);
    let mut st = state(R);
    st.ar[0] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0x0040);
    let mut m = machine(R, st, mm, &enc(R, 379, &[ar(0), 0x0060]));
    step_ok(&mut m);
    assert!(getf(R, &m.st, Flag::Tc1));
}

/// p. 5-257: `AC1 = AC1 * AC0` with M40 = 1.
#[test]
fn p5_257_mpy_ac_ac() {
    let mut st = state(R);
    st.ac[0] = 0x02_6000_3400;
    st.ac[1] = 0x00_C000_0000;
    setf(R, &mut st, Flag::M40, true);
    let mut m = machine(R, st, mem(), &enc(R, 118, &[0, 1, 0, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_4800_0000);
}

/// p. 5-278 and p. 5-297: `AC2 = rnd(AC2 +/- (*AR1 * coef(*CDP)))`.
#[test]
fn p5_278_297_mac_mas_cmem() {
    let rows = [enc(R, 241, &[ar(1), 0, 1, 2, 0]), enc(R, 242, &[ar(1), 0, 1, 2, 0])];
    for (code, want) in rows.iter().zip([0x00_EC00_0000u64, 0x00_EC01_0000]) {
        let mut st = state(R);
        st.ac[2] = 0x00_EC00_0000;
        st.ar[1] = 0x0302;
        st.cdp = 0x0202;
        let mut mm = mem();
        mm.set_data(0x0302, 0xFE00);
        mm.set_data(0x0202, 0x0040);
        let mut m = machine(R, st, mm, code);
        step_ok(&mut m);
        assert_eq!(m.st.ac[2], want, "{code:02x?}");
    }
}

/// p. 5-283 and p. 5-301: `AC3 = rnd(AC3 + (uns(*AR2+) * uns(*AR3+)))`, `AC3 = AC3 - (uns(*AR2+) * uns(*AR3+))`.
#[test]
fn p5_283_301_mac_uns_dual() {
    let rows = [
        enc(R, 198, &[2, 1, 3, 1, 3, 3, 0, 3, 0, 1]),
        enc(R, 200, &[2, 1, 3, 1, 3, 3, 0, 3, 0, 0]),
    ];
    for (code, want) in rows.iter().zip([0x00_9221_0000u64, 0xFF_B3E0_EC00]) {
        let mut st = state(R);
        st.ac[3] = 0x00_2300_EC00;
        st.ar[2] = 0x0302;
        st.ar[3] = 0x0202;
        let mut mm = mem();
        mm.set_data(0x0302, 0xFE00);
        mm.set_data(0x0202, 0x7000);
        let mut m = machine(R, st, mm, code);
        step_ok(&mut m);
        assert_eq!(m.st.ac[3], want, "{code:02x?}");
        assert_eq!((m.st.ar[2], m.st.ar[3]), (0x0303, 0x0203));
    }
}

/// p. 5-295: `AC1 = rnd(AC1 - (AC0 * T1))`.
#[test]
fn p5_295_mas_ac_t() {
    let mut st = state(R);
    st.ac[0] = 0x00_EC00_0000;
    st.ac[1] = 0x00_3400_0000;
    st.t[1] = 0x2000;
    let mut m = machine(R, st, mem(), &enc(R, 123, &[0, 1, 0, 1, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_1680_0000);
}

/// p. 5-171: `firs(*AR0, *AR1, coef(*CDP), AC0, AC1)`. The example lists SXMD = 0, but its AC0 needs SXMD = 1
/// (erratum E5): with SXMD = 1 every value matches.
#[test]
fn p5_171_firs() {
    let mut st = state(R);
    st.ac[0] = 0x00_6900_0000;
    st.ac[1] = 0x00_0023_0000;
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    st.cdp = 0x0400;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    mm.set_data(0x0300, 0xEF00);
    mm.set_data(0x0400, 0xA067);
    let mut m = machine(R, st, mm, &enc(R, 195, &[0, 0, 1, 0, 0, 0, 1, 0, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0x00_2300_0000);
    assert_eq!(m.st.ac[1], 0xFF_D8ED_3F00);
    assert!(getf(R, &m.st, Flag::Carry));
    assert!(!getf(R, &m.st, Flag::Acov(0)) && !getf(R, &m.st, Flag::Acov(1)));
}

/// p. 5-170: `firs`'s ACx = (Xmem << #16) + (Ymem << #16) detects overflow as any D-unit addition does, at bit 31 under
/// M40 = 0: 7FFFh and 7FFFh make FFFE 0000h and set ACOV0 (as `p5_171_firs`, SXMD = 1). The mutation tests' survivor in
/// the sum's overflow.
#[test]
fn p5_170_firs_sum_overflows_at_bit_31() {
    let mut st = state(R);
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    st.cdp = 0x0400;
    let mut mm = mem();
    mm.set_data(0x0200, 0x7FFF);
    mm.set_data(0x0300, 0x7FFF);
    mm.set_data(0x0400, 0x0001);
    let mut m = machine(R, st, mm, &enc(R, 195, &[0, 0, 1, 0, 0, 0, 1, 0, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0x00_FFFE_0000);
    assert!(getf(R, &m.st, Flag::Acov(0)));
}

/// p. 5-184: `LO(AC0) = *AR2, HI(AC0) = *AR3` with SXMD = 0 reads Ymem 8000h as +32768, beyond the high part's range at
/// bit 31: ACOV0 is set, and SATD saturates the high part to 7FFFh -- not under C54CM = 1, where no saturation is done.
/// The mutation tests' survivor in the load's saturation.
#[test]
fn p5_184_dual_load_saturates_by_satd_not_c54cm() {
    for (c54, hi) in [(false, 0x7FFFu64), (true, 0x8000)] {
        let mut st = state(R);
        setf(R, &mut st, Flag::Sxmd, false);
        setf(R, &mut st, Flag::Satd, true);
        setf(R, &mut st, Flag::C54cm, c54);
        st.ar[2] = 0x0200;
        st.ar[3] = 0x0300;
        let mut mm = mem();
        mm.set_data(0x0200, 0x1234);
        mm.set_data(0x0300, 0x8000);
        let mut m = machine(R, st, mm, &enc(R, 179, &[2, 0, 3, 0, 0]));
        step_ok(&mut m);
        assert_eq!(m.st.ac[0], hi << 16 | 0x1234, "C54CM {c54}");
        assert!(getf(R, &m.st, Flag::Acov(0)), "C54CM {c54}");
    }
}

/// p. 5-174: `lms(*AR0, *AR1, AC0, AC1)`.
#[test]
fn p5_174_lms() {
    let mut st = state(R);
    st.ac[0] = 0x00_1111_2222;
    st.ac[1] = 0x00_1000_0000;
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0200, 0x1000);
    mm.set_data(0x0300, 0x2000);
    let mut m = machine(R, st, mm, &enc(R, 203, &[0, 0, 1, 0, 0, 1, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0x00_2111_0000);
    assert_eq!(m.st.ac[1], 0x00_1200_0000);
}

/// p. 5-117: `max_diff(AC0, AC1, AC2, AC1)`; p. 5-123: `min_diff(AC0, AC1, AC2, AC1)`.
#[test]
fn p5_117_123_max_min_diff() {
    let mut st = state(R);
    st.ac[0] = 0x10_2400_2222;
    st.ac[1] = 0x90_0000_0000;
    st.trn = [0x1000, 0x0100];
    setf(R, &mut st, Flag::Satd, true);
    setf(R, &mut st, Flag::Carry, true);
    let mut m = machine(R, st, mem(), &enc(R, 19, &[0, 2, 0, 1, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0xFF_8000_DDDE);
    assert_eq!(m.st.ac[2], 0x10_2400_2222);
    assert_eq!(m.st.trn, [0x0800, 0x0080]);
    assert!(getf(R, &m.st, Flag::Acov(1)));
    assert!(!getf(R, &m.st, Flag::Carry));

    let mut st = state(R);
    st.ac[0] = 0x10_2400_2222;
    st.ac[1] = 0x00_8000_DDDE;
    st.ac[2] = 0x10_2400_2222;
    st.trn = [0x0800, 0x0040];
    setf(R, &mut st, Flag::Satd, true);
    let mut m = machine(R, st, mem(), &enc(R, 21, &[0, 2, 0, 1, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0xFF_8000_BBBC);
    assert_eq!(m.st.ac[2], 0x00_8000_DDDE);
    assert_eq!(m.st.trn, [0x8400, 0x8020]);
    assert!(getf(R, &m.st, Flag::Acov(1)));
    assert!(getf(R, &m.st, Flag::Carry));
}

/// p. 5-131: `T1 = exp(AC0)`; p. 5-133: `AC1 = mant(AC0), T1 = -exp(AC0)` (both examples); p. 5-134:
/// `T1 = count(AC1, AC2, TC1)`.
#[test]
fn p5_131_134_exp_mant_count() {
    let mut st = state(R);
    st.ac[0] = 0xFF_FFFF_FFCB;
    let mut m = machine(R, st, mem(), &enc(R, 16, &[0, 0, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.t[1], 0x0019);
    for (ac0, ac1, t1) in [
        (0x21_0A0A_0A0Au64, 0x00_4214_1414u64, 7u16),
        (0x00_E804_0000, 0x00_7402_0000, 1),
    ] {
        let mut st = state(R);
        st.ac[0] = ac0;
        st.ac[1] = 0xFF_FFFF_F001;
        let mut m = machine(R, st, mem(), &enc(R, 17, &[0, 1, 0, 1]));
        step_ok(&mut m);
        assert_eq!((m.st.ac[1], m.st.t[1]), (ac1, t1));
    }
    let mut st = state(R);
    st.ac[1] = 0x7E_2355_4FC0;
    st.ac[2] = 0x0F_E340_5678;
    let mut m = machine(R, st, mem(), &enc(R, 18, &[0, 1, 2, 1, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.t[1], 0x000B);
    assert!(getf(R, &m.st, Flag::Tc1));
}

/// p. 5-377: `AC1 = CARRY \\ AC1 \\ TC2`; p. 5-379: `AC1 = TC2 // AC0 // TC2`.
#[test]
fn p5_377_379_rotates() {
    let mut st = state(R);
    st.ac[1] = 0x0F_E340_5678;
    setf(R, &mut st, Flag::Tc2, true);
    setf(R, &mut st, Flag::Carry, true);
    let mut m = machine(R, st, mem(), &enc(R, 28, &[0, acr(1), acr(1), 2]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_C680_ACF1);
    assert!(getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.ac[0] = 0x5F_B000_1234;
    setf(R, &mut st, Flag::Tc2, true);
    let mut m = machine(R, st, mem(), &enc(R, 29, &[0, acr(0), acr(1), 3]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_D800_091A);
    assert!(!getf(R, &m.st, Flag::Tc2));
}

/// p. 5-381: `AC1 = rnd(AC0)` (RDM = 1); p. 5-383: `AC1 = saturate(AC0)`, `AC1 = saturate(rnd(AC0))`.
#[test]
fn p5_381_383_rnd_saturate() {
    let mut st = state(R);
    st.ac[0] = 0xEF_0FF0_8023;
    setf(R, &mut st, Flag::Rdm, true);
    let mut m = machine(R, st, mem(), &enc(R, 120, &[0, 1, 0, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0xEF_0FF1_0000);
    assert!(getf(R, &m.st, Flag::Acov(1)));
    let mut st = state(R);
    st.ac[0] = 0xEF_0FF0_8023;
    let mut m = machine(R, st, mem(), &enc(R, 121, &[0, 1, 0, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0xFF_8000_0000);
    assert!(getf(R, &m.st, Flag::Acov(1)));
    let mut st = state(R);
    st.ac[0] = 0x00_7FFF_8000;
    let mut m = machine(R, st, mem(), &enc(R, 121, &[0, 1, 0, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_7FFF_0000);
    assert!(getf(R, &m.st, Flag::Acov(1)));
}

/// p. 5-390: `AC0 = sftc(AC0, TC1)` and `sftc(AC0, TC2)`.
#[test]
fn p5_390_sftc() {
    let mut st = state(R);
    st.ac[0] = 0xFF_8765_0055;
    let mut m = machine(R, st, mem(), &enc(R, 128, &[0, 0, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0xFF_8765_0055);
    assert!(getf(R, &m.st, Flag::Tc1));
    let mut st = state(R);
    st.ac[0] = 0x00_1234_0000;
    setf(R, &mut st, Flag::Tc2, true);
    let mut m = machine(R, st, mem(), &enc(R, 128, &[0, 0, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0x00_2468_0000);
    assert!(!getf(R, &m.st, Flag::Tc2));
}

/// p. 5-392: `AC1 = AC0 >>> T0` (T0 = -6); p. 5-395: `AC1 = AC1 <<< #1`.
#[test]
fn p5_392_395_logical_shifts() {
    let mut st = state(R);
    st.ac[0] = 0x5F_B000_1234;
    st.t[0] = 0xFFFA;
    let mut m = machine(R, st, mem(), &enc(R, 129, &[0, 1, 0, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_02C0_0048);
    let mut st = state(R);
    st.ac[1] = 0x8F_E340_5678;
    let mut m = machine(R, st, mem(), &enc(R, 100, &[0, acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_C680_ACF0);
    assert!(getf(R, &m.st, Flag::Carry));
}

/// p. 5-401: `AC2 = AC2 <<C T1` (saturates); p. 5-405: `AC1 = AC0 <<C #-5`; p. 5-410: `T2 = T2 << #1`.
#[test]
fn p5_401_405_410_signed_shifts() {
    let mut st = state(R);
    st.ac[2] = 0x80_AA00_1234;
    st.t[1] = 5;
    setf(R, &mut st, Flag::Satd, true);
    let mut m = machine(R, st, mem(), &enc(R, 131, &[0, 2, 2, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[2], 0xFF_8000_0000);
    assert!(getf(R, &m.st, Flag::Carry));
    assert!(getf(R, &m.st, Flag::Acov(2)));
    let mut st = state(R);
    st.ac[0] = 0xFF_8765_0055;
    st.ac[1] = 0x00_4321_1234;
    let mut m = machine(R, st, mem(), &enc(R, 14, &[0, 1, 0, 0x3B]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0xFF_FC3B_2802);
    assert!(getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.t[2] = 0xEF27;
    setf(R, &mut st, Flag::Sata, true);
    let mut m = machine(R, st, mem(), &enc(R, 75, &[0, tr(2)]));
    step_ok(&mut m);
    assert_eq!(m.st.t[2], 0xDE4E);
}

/// pp. 5-492..5-503: the swaps' examples.
#[test]
fn p5_492_503_swaps() {
    let mut st = state(R);
    st.ac = [0x01_E500_0030, 0x00_FFFF_0000, 0x00_2800_0200, 0x00_8800_0800];
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x10]));
    step_ok(&mut m);
    assert_eq!(
        m.st.ac,
        [0x00_2800_0200, 0x00_8800_0800, 0x01_E500_0030, 0x00_FFFF_0000]
    );
    let mut st = state(R);
    st.ar[0] = 0x6500;
    st.ar[2] = 0x0300;
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x08]));
    step_ok(&mut m);
    assert_eq!((m.st.ar[0], m.st.ar[2]), (0x0300, 0x6500));
    let mut st = state(R);
    st.ar[0..4].copy_from_slice(&[0x0200, 0x0300, 0x6788, 0x0200]);
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x18]));
    step_ok(&mut m);
    assert_eq!(m.st.ar[0..4], [0x6788, 0x0200, 0x0200, 0x0300]);
    let mut st = state(R);
    st.ar[4..8].copy_from_slice(&[0x0200, 0x0300, 0x0240, 0x0400]);
    st.t = [0x0030, 0x0200, 0x3400, 0x0FD3];
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x2C]));
    step_ok(&mut m);
    assert_eq!(m.st.ar[4..8], [0x0030, 0x0200, 0x3400, 0x0FD3]);
    assert_eq!(m.st.t, [0x0200, 0x0300, 0x0240, 0x0400]);
    let mut st = state(R);
    st.t = [0x0200, 0x0300, 0x6788, 0x0200];
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x14]));
    step_ok(&mut m);
    assert_eq!(m.st.t, [0x6788, 0x0200, 0x0200, 0x0300]);
}

/// p. 5-505: `TC1 = bit(T0, @#12)`; p. 5-507: `bit(AC0, pair(AR1(T0)))` (bit 39: TC1 the bit, TC2 = 0); p. 5-509:
/// `TC1 = bit(*AR0, AC0)`; p. 5-512: `TC1 = bit(*AR0, #12), cbit(*AR0, #12)`.
#[test]
fn p5_505_512_bit_tests() {
    let mut st = state(R);
    st.t[0] = 0xFE00;
    let mut m = machine(R, st, mem(), &enc(R, 353, &[12 << 1, tr(0), 0]));
    step_ok(&mut m);
    assert!(getf(R, &m.st, Flag::Tc1));
    let mut st = state(R);
    st.ac[0] = 0xE0_1234_0000;
    st.ar[1] = 0x0026;
    st.t[0] = 1;
    let mut m = machine(R, st, mem(), &enc(R, 351, &[ar_idx_t0(1), acr(0)]));
    step_ok(&mut m);
    assert!(getf(R, &m.st, Flag::Tc1));
    assert!(!getf(R, &m.st, Flag::Tc2));
    let mut st = state(R);
    st.ac[0] = 8;
    st.ar[0] = 0x0300;
    setf(R, &mut st, Flag::Tc1, true);
    let mut mm = mem();
    mm.set_data(0x0300, 0x00C0);
    let mut m = machine(R, st, mm, &enc(R, 299, &[ar(0), acr(0), 0]));
    step_ok(&mut m);
    assert!(!getf(R, &m.st, Flag::Tc1));
    let mut st = state(R);
    st.ar[0] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0x0040);
    let mut m = machine(R, st, mm, &enc(R, 306, &[ar(0), 12]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x0300), 0x1040);
    assert!(!getf(R, &m.st, Flag::Tc1));
}

/// p. 5-128: `cbit(T0, AR1)`; p. 5-129: `AC1 = ~AC0`; p. 5-127: `TC1 = (*AR1+ == #400h)`.
#[test]
fn p5_127_129_cbit_not_cmp_memory() {
    let mut st = state(R);
    st.t[0] = 0xE000;
    st.ar[1] = 0x000C;
    let mut m = machine(R, st, mem(), &enc(R, 352, &[ar(1), tr(0)]));
    step_ok(&mut m);
    assert_eq!(m.st.t[0], 0xF000);
    let mut st = state(R);
    st.ac[0] = 0x7E_2355_4FC0;
    let mut m = machine(R, st, mem(), &enc(R, 66, &[0, acr(0), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x81_DCAA_B03F);
    let mut st = state(R);
    st.ar[1] = 0x0285;
    let mut mm = mem();
    mm.set_data(0x0285, 0x0400);
    let mut m = machine(R, st, mm, &enc(R, 377, &[ar_inc(1), 0x0400]));
    step_ok(&mut m);
    assert!(getf(R, &m.st, Flag::Tc1));
    assert_eq!(m.st.ar[1], 0x0286);
}

/// p. 5-166: `T2 = field_expand(AC0, #8024h)`; p. 5-167: `T2 = field_extract(AC0, #8024h)`.
#[test]
fn p5_166_167_fields() {
    let mut st = state(R);
    st.ac[0] = 0x00_2300_2B65;
    let mut m = machine(R, st, mem(), &enc(R, 148, &[0x8024, tr(2), 0]));
    step_ok(&mut m);
    assert_eq!(m.st.t[2], 0x8004);
    let mut st = state(R);
    st.ac[0] = 0x00_2300_55AA;
    let mut m = machine(R, st, mem(), &enc(R, 147, &[0x8024, tr(2), 0]));
    step_ok(&mut m);
    assert_eq!(m.st.t[2], 0x0002);
}

/// p. 5-142: `HI(AC1) = *AR1 + T1, LO(AC1) = *AR1 - T1`.
#[test]
fn p5_142_dual16_add_sub() {
    let mut st = state(R);
    st.ac[1] = 0x00_2300_0000;
    st.t[1] = 0x4000;
    st.ar[1] = 0x0201;
    setf(R, &mut st, Flag::M40, true);
    let mut mm = mem();
    mm.set_data(0x0201, 0xE300);
    let mut m = machine(R, st, mm, &enc(R, 290, &[ar(1), 1, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_2300_A300);
    assert!(getf(R, &m.st, Flag::Carry));
}

/// p. 5-464 Example 1: `subc(*AR1, AC0, AC1)`; p. 5-483: `AC1 = AC0 - uns(*AR1) - BORROW`.
#[test]
fn p5_464_483_subc_sub_borrow() {
    let mut st = state(R);
    st.ac[0] = 0x23_4300_0000;
    st.ar[1] = 0x0300;
    setf(R, &mut st, Flag::Sxmd, false);
    let mut mm = mem();
    mm.set_data(0x0300, 0x0200);
    let mut m = machine(R, st, mm, &enc(R, 286, &[ar(1), 0, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x46_8400_0001);
    assert!(getf(R, &m.st, Flag::Acov(1)));
    assert!(getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.ac[0] = 0x00_EC00_0000;
    st.ar[1] = 0x0302;
    let mut mm = mem();
    mm.set_data(0x0302, 0xF000);
    let mut m = machine(R, st, mm, &enc(R, 296, &[ar(1), 0, 1, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_EBFF_0FFF);
    assert!(getf(R, &m.st, Flag::Carry));
}

/// p. 5-429: `sqdst(*AR0, *AR1, AC0, AC1)`; p. 5-3: `abdst(*AR0+, *AR1, AC0, AC1)` (M40 = 1).
#[test]
fn p5_429_3_sqdst_abdst() {
    let mut st = state(R);
    st.ac[0] = 0xFF_ABCD_0000;
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0200, 0x0055);
    mm.set_data(0x0300, 0x00AA);
    let mut m = machine(R, st, mm, &enc(R, 204, &[0, 0, 1, 0, 0, 1, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0xFF_FFAB_0000);
    assert_eq!(m.st.ac[1], 0x00_1BB1_8229);
    assert!(!getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.ac[1] = 0x00_E800_0000;
    st.ar[0] = 0x0202;
    st.ar[1] = 0x0302;
    setf(R, &mut st, Flag::M40, true);
    let mut mm = mem();
    mm.set_data(0x0202, 0x3400);
    mm.set_data(0x0302, 0xEF00);
    let mut m = machine(R, st, mm, &enc(R, 205, &[0, 1, 1, 0, 0, 1, 0]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[0], 0x00_4500_0000);
    assert_eq!(m.st.ac[1], 0x00_E800_0000);
    assert_eq!(m.st.ar[0], 0x0203);
    assert!(!getf(R, &m.st, Flag::Carry));
}

/// p. 5-454: `*(#0E10h) = AC0`; p. 5-455: `high_byte(*AR1) = AC1`; p. 5-449: `*AR1 = LO(AC0), *AR2 = HI(AC0)`;
/// p. 5-451: `*AR1+ = pair(HI(AC0))`.
#[test]
fn p5_449_455_stores() {
    let mut st = state(R);
    st.ac[0] = 0x23_0400_6500;
    let mut m = machine(R, st, mem(), &enc(R, 238, &[acr(0), K23, 0x0E10]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x0E10), 0x6500);
    let mut st = state(R);
    st.ac[1] = 0x20_FC00_6788;
    st.ar[1] = 0x0200;
    let mut mm = mem();
    mm.set_data(0x0200, 0x6903);
    let mut m = machine(R, st, mm, &enc(R, 313, &[ar(1), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x0200), 0x8803);
    let mut st = state(R);
    st.ac[0] = 0x01_4500_0030;
    st.ar[1] = 0x0200;
    st.ar[2] = 0x0201;
    let mut m = machine(R, st, mem(), &enc(R, 176, &[1, 0, 2, 0, 0]));
    step_ok(&mut m);
    assert_eq!((m.mem.data_word(0x0200), m.mem.data_word(0x0201)), (0x0030, 0x4500));
    let mut st = state(R);
    st.ac[0] = 0x01_4500_0030;
    st.ac[1] = 0x03_5644_F800;
    st.ar[1] = 0x0200;
    let mut m = machine(R, st, mem(), &enc(R, 347, &[ar_inc(1), 0]));
    step_ok(&mut m);
    assert_eq!((m.mem.data_word(0x0200), m.mem.data_word(0x0201)), (0x4500, 0x5644));
    assert_eq!(m.st.ar[1], 0x0202);
}

/// pp. 5-459..5-460: `*AR1+ = SP`, `*AR1+ = SSP`, `*AR1+ = TRN0`, `*AR1+ = TRN1`; p. 5-462: `dbl(*AR3) = XAR1`.
#[test]
fn p5_459_462_cpu_stores() {
    let mut st = state(R);
    st.ar[1] = 0x0200;
    st.sp = 0x0200;
    st.ssp = 0x0000;
    st.trn = [0x3490, 0x0020];
    let mut bytes = enc(R, 322, &[ar_inc(1)]);
    bytes.extend(enc(R, 323, &[ar_inc(1)]));
    bytes.extend(enc(R, 332, &[ar_inc(1)]));
    bytes.extend(enc(R, 333, &[ar_inc(1)]));
    let mut m = machine(R, st, mem(), &bytes);
    steps(&mut m, 4);
    let got: Vec<u16> = (0x200..0x204).map(|a| m.mem.data_word(a)).collect();
    assert_eq!(got, vec![0x0200, 0x0000, 0x3490, 0x0020]);
    assert_eq!(m.st.ar[1], 0x0204);
    let mut st = state(R);
    st.arh[1] = 0x7F;
    st.ar[1] = 0x3492;
    st.ar[3] = 0x0200;
    let mut m = machine(R, st, mem(), &enc(R, 364, &[ar(3), 0x9]));
    step_ok(&mut m);
    assert_eq!((m.mem.data_word(0x0200), m.mem.data_word(0x0201)), (0x007F, 0x3492));
}

/// p. 5-180: `AC1 = *AR3+ << #16`; p. 5-194: `AR1 = *AR3+`; p. 5-188: `pair(HI(AC2)) = *AR3+` (AR3 + 2 for a
/// long word; the example's + 1 is erratum E6); p. 5-202: `AC1 = #248`; p. 5-209: `XAR1 = dbl(*AR3)`.
#[test]
fn p5_180_209_loads() {
    let mut st = state(R);
    st.ac[1] = 0x00_0200_FC00;
    st.ar[3] = 0x0200;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    let mut m = machine(R, st, mm, &enc(R, 230, &[1, ar_inc(3)]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[1], m.st.ar[3]), (0x00_3400_0000, 0x0201));
    let mut st = state(R);
    st.ar[1] = 0xFC00;
    st.ar[3] = 0x0200;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    let mut m = machine(R, st, mm, &enc(R, 229, &[arr(1), ar_inc(3)]));
    step_ok(&mut m);
    assert_eq!((m.st.ar[1], m.st.ar[3]), (0x3400, 0x0201));
    let mut st = state(R);
    st.ac[2] = 0x00_0200_FC00;
    st.ar[3] = 0x0200;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    mm.set_data(0x0201, 0x0FD3);
    let mut m = machine(R, st, mm, &enc(R, 360, &[ar_inc(3), 2]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[2], m.st.ac[3]), (0x00_3400_0000, 0x00_0FD3_0000));
    assert_eq!(m.st.ar[3], 0x0202);
    let mut st = state(R);
    st.ac[1] = 0x00_0200_FC00;
    let mut m = machine(R, st, mem(), &enc(R, 149, &[248, acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_0000_00F8);
    let mut st = state(R);
    st.ar[3] = 0x0200;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3492);
    mm.set_data(0x0201, 0x0FD3);
    let mut m = machine(R, st, mm, &enc(R, 363, &[ar(3), 0x9]));
    step_ok(&mut m);
    assert_eq!((m.st.arh[1], m.st.ar[1]), (0x12, 0x0FD3));
}

/// p. 5-211: `*(#0501h) = #248` stores 00F8h (the example's F800h is erratum E7); p. 5-212: `delay(*AR1+)`.
#[test]
fn p5_211_212_immediate_store_delay() {
    let mut mm = mem();
    mm.set_data(0x0501, 0xFC00);
    let mut m = machine(R, state(R), mm, &enc(R, 392, &[K23, 248, 0x0501]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x0501), 0x00F8);
    let mut st = state(R);
    st.ar[1] = 0x0200;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    mm.set_data(0x0201, 0x0D80);
    mm.set_data(0x0202, 0x2030);
    let mut m = machine(R, st, mm, &enc(R, 233, &[ar_inc(1)]));
    step_ok(&mut m);
    assert_eq!(
        (
            m.mem.data_word(0x0200),
            m.mem.data_word(0x0201),
            m.mem.data_word(0x0202)
        ),
        (0x3400, 0x3400, 0x2030)
    );
    assert_eq!(m.st.ar[1], 0x0201);
}

/// p. 5-231 and p. 5-235: `mar(AR0 + T0)`, `mar(AR0 - T0)` (XAR0 01:0000 <-> 01:8000).
#[test]
fn p5_231_235_mar() {
    let mut st = state(R);
    st.arh[0] = 0x01;
    st.t[0] = 0x8000;
    let mut m = machine(R, st, mem(), &enc(R, 30, &[0, tr(0), arr(0)]));
    step_ok(&mut m);
    assert_eq!((m.st.arh[0], m.st.ar[0]), (0x01, 0x8000));
    let mut m2 = machine(R, m.st.clone(), mem(), &enc(R, 32, &[0, tr(0), arr(0)]));
    m2.st.pc = CODE;
    step_ok(&mut m2);
    assert_eq!((m2.st.arh[0], m2.st.ar[0]), (0x01, 0x0000));
}

/// p. 5-239: `AR2 = HI(AC0)`; p. 5-241: `AC1 = AC0` (an overflowing move sets ACOV1); p. 5-244: `BRC1 = T1` (BRS1
/// too); p. 5-246: `T1 = BRC1`.
#[test]
fn p5_239_246_moves() {
    let mut st = state(R);
    st.ac[0] = 0x01_E500_0030;
    let mut m = machine(R, st, mem(), &enc(R, 73, &[0, 0, arr(2)]));
    step_ok(&mut m);
    assert_eq!(m.st.ar[2], 0xE500);
    let mut st = state(R);
    st.ac[0] = 0x01_E500_0030;
    st.ac[1] = 0x00_2800_0200;
    let mut m = machine(R, st, mem(), &enc(R, 56, &[0, acr(0), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x01_E500_0030);
    assert!(getf(R, &m.st, Flag::Acov(1)));
    let mut st = state(R);
    st.t[1] = 0x0034;
    st.brc1 = 0x00EA;
    st.brs1 = 0x00EA;
    let mut m = machine(R, st, mem(), &enc(R, 113, &[0, tr(1)]));
    step_ok(&mut m);
    assert_eq!((m.st.brc1, m.st.brs1), (0x0034, 0x0034));
    let mut st = state(R);
    st.t[1] = 0x0034;
    st.brc1 = 0x00EA;
    let mut m = machine(R, st, mem(), &enc(R, 80, &[0, tr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.t[1], 0x00EA);
}

/// p. 5-249: `*(#0500h) = coef(*CDP)`; p. 5-251: `*AR1 = dbl(coef(*(CDP + T0)))`; p. 5-253:
/// `dbl(*AR1) = dbl(*AR0)`.
#[test]
fn p5_249_253_memory_moves() {
    let mut st = state(R);
    st.cdp = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0x3400);
    let mut m = machine(R, st, mm, &enc(R, 373, &[K23, 0, 0x0500]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x0500), 0x3400);
    let mut st = state(R);
    st.t[0] = 5;
    st.cdp = 0x0200;
    st.ar[1] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    mm.set_data(0x0201, 0x0FD3);
    let mut m = machine(R, st, mm, &enc(R, 375, &[ar(1), 3]));
    step_ok(&mut m);
    assert_eq!((m.mem.data_word(0x0300), m.mem.data_word(0x0301)), (0x3400, 0x0FD3));
    assert_eq!(m.st.cdp, 0x0205);
    let mut st = state(R);
    st.ar[0] = 0x0300;
    st.ar[1] = 0x0400;
    let mut mm = mem();
    mm.set_data(0x0300, 0x3400);
    mm.set_data(0x0301, 0x0FD3);
    let mut m = machine(R, st, mm, &enc(R, 174, &[0, 0, 1, 0]));
    step_ok(&mut m);
    assert_eq!((m.mem.data_word(0x0400), m.mem.data_word(0x0401)), (0x3400, 0x0FD3));
}

/// p. 5-340: `push(AR0, AC1)`; p. 5-344: `push(*AR1)`; p. 5-332: `AC0, AC1 = pop()`; p. 5-335:
/// `AC1 = dbl(pop())`; p. 5-336: `*AR1 = pop()`.
#[test]
fn p5_332_344_stack() {
    let mut st = state(R);
    st.ar[0] = 0x0300;
    st.ac[1] = 0x03_5644_F800;
    st.sp = 0x0300;
    let mut m = machine(R, st, mem(), &enc(R, 67, &[0, arr(0), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.sp, 0x02FE);
    assert_eq!((m.mem.data_word(0x02FE), m.mem.data_word(0x02FF)), (0x0300, 0xF800));
    let mut st = state(R);
    st.ar[1] = 0x0200;
    st.sp = 0x0305;
    let mut mm = mem();
    mm.set_data(0x0200, 0x6903);
    let mut m = machine(R, st, mm, &enc(R, 232, &[ar(1)]));
    step_ok(&mut m);
    assert_eq!((m.st.sp, m.mem.data_word(0x0304)), (0x0304, 0x6903));
    let mut st = state(R);
    st.ac[0] = 0x00_4500_0000;
    st.ac[1] = 0xF7_5678_9432;
    st.sp = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0x4890);
    mm.set_data(0x0301, 0x2300);
    let mut m = machine(R, st, mm, &enc(R, 68, &[0, acr(0), acr(1)]));
    step_ok(&mut m);
    assert_eq!(
        (m.st.ac[0], m.st.ac[1], m.st.sp),
        (0x00_4500_4890, 0xF7_5678_2300, 0x0302)
    );
    let mut st = state(R);
    st.ac[1] = 0x03_3800_FC00;
    st.sp = 0x0304;
    let mut mm = mem();
    mm.set_data(0x0304, 0x5644);
    mm.set_data(0x0305, 0xF800);
    let mut m = machine(R, st, mm, &enc(R, 103, &[0, 1]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[1], m.st.sp), (0x03_5644_F800, 0x0306));
    let mut st = state(R);
    st.ar[1] = 0x0200;
    st.sp = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    mm.set_data(0x0300, 0x6903);
    let mut m = machine(R, st, mm, &enc(R, 236, &[ar(1)]));
    step_ok(&mut m);
    assert_eq!((m.mem.data_word(0x0200), m.st.sp), (0x6903, 0x0301));
}

/// p. 5-53: `AC1 = AC1 | (AC0 <<< #4)`; p. 5-56: `*AR1 = *AR1 | #0FC0h`; p. 5-58: `AC1 = AC1 ^ AC0`.
#[test]
fn p5_53_56_58_or_xor() {
    let mut st = state(R);
    st.ac[0] = 0x7E_2355_4FC0;
    st.ac[1] = 0x0F_E340_5678;
    let mut m = machine(R, st.clone(), mem(), &enc(R, 9, &[0, 1, 0, 4]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x0F_F754_FE78);
    let mut m = machine(R, st, mem(), &enc(R, 61, &[0, acr(0), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x71_C015_19B8);
    let mut st = state(R);
    st.ar[1] = 0x0300;
    let mut mm = mem();
    mm.set_data(0x0300, 0x5678);
    let mut m = machine(R, st, mm, &enc(R, 382, &[ar(1), 0x0FC0]));
    step_ok(&mut m);
    assert_eq!(m.mem.data_word(0x0300), 0x5FF8);
}

/// pp. 5-91, 5-387: `bit(ST2, #2) = #0` (AR2LC) and `bit(ST0, #11) = #1` (CARRY).
#[test]
fn p5_91_387_status_bits() {
    let mut st = state(R);
    st.st[2] = (st.st[2] & !0x01FF) | 0x0006;
    let mut m = machine(R, st, mem(), &enc(R, 86, &[0, 2]));
    step_ok(&mut m);
    assert_eq!(m.st.st[2] & 0x01FF, 0x0002);
    let mut st = state(R);
    st.st[0] = 0;
    let mut m = machine(R, st, mem(), &enc(R, 83, &[0, 11]));
    step_ok(&mut m);
    assert_eq!(m.st.st[0], 0x0800);
}

/// p. 5-94 Examples 1 and 2: `TC1 = AC1 == T1` (AC1(15-0) against T1) and `TC1 = T1 >= AC1`.
#[test]
fn p5_94_compare_registers() {
    let mut st = state(R);
    st.ac[1] = 0x00_0028_0400;
    st.t[1] = 0x0400;
    let mut m = machine(R, st, mem(), &enc(R, 23, &[0, acr(1), 0, tr(1), 0, 0]));
    step_ok(&mut m);
    assert!(getf(R, &m.st, Flag::Tc1));
    let mut st = state(R);
    st.ac[1] = 0x80_0000_0400;
    st.t[1] = 0x0500;
    let mut m = machine(R, st, mem(), &enc(R, 23, &[0, tr(1), 2, acr(1), 0, 0]));
    step_ok(&mut m);
    assert!(getf(R, &m.st, Flag::Tc1));
}

/// pp. 5-97, 5-99: `TC2 = TC1 & AC1 == AC2`, `TC2 = !TC1 & AC1 == AC2` (bits 31-0 with M40 = 0); pp. 5-102, 5-104:
/// `TC2 = TC1 | uns(AC1 != AR1)`, `TC2 = !TC1 | uns(AC1 != AR1)`. Table 6-2 p. 6-23: `tt` bit 0 selects the
/// destination TC, bit 1 the source TC.
#[test]
fn p5_97_104_compare_and_combine() {
    for (code, want) in [
        (enc(R, 24, &[0, acr(1), 0, acr(2), 0, 1]), true),
        (enc(R, 25, &[0, acr(1), 0, acr(2), 0, 1]), false),
    ] {
        let mut st = state(R);
        st.ac[1] = 0x80_0028_0400;
        st.ac[2] = 0x00_0028_0400;
        setf(R, &mut st, Flag::Tc1, true);
        let mut m = machine(R, st, mem(), &code);
        step_ok(&mut m);
        assert_eq!(getf(R, &m.st, Flag::Tc2), want, "{code:02x?}");
        assert!(getf(R, &m.st, Flag::Tc1));
    }
    for (code, before, want) in [
        (enc(R, 26, &[0, acr(1), 3, arr(1), 1, 1]), false, true),
        (enc(R, 27, &[0, acr(1), 3, arr(1), 1, 1]), true, false),
    ] {
        let mut st = state(R);
        st.ac[1] = 0x00_8028_0400;
        st.ar[1] = 0x0400;
        setf(R, &mut st, Flag::Tc1, true);
        setf(R, &mut st, Flag::Tc2, before);
        let mut m = machine(R, st, mem(), &code);
        step_ok(&mut m);
        assert_eq!(getf(R, &m.st, Flag::Tc2), want, "{code:02x?}");
    }
}

/// p. 5-107 Examples 2 and 3 (`AC1 = max(AR1, AC1)`, `T1 = max(AC1, T1)`) and p. 5-110 (`T1 = min(AC1, T1)`): the
/// A-unit form leaves CARRY -- SPRU371F §2.10.1.2 has MIN and MAX modify it "when the destination register (dst) is an
/// accumulator"; the examples' CARRY after an A-unit destination is erratum E12. Example 1 (`AC1 = max(AC2, AC1)`,
/// AC1 = 00 8500 0000, M40 = 0) keeps AC1 in the manual, which only a 40-bit comparison gives; the text compares bits
/// 31-0 when M40 = 0 and is followed: AC2 is the maximum (erratum E8).
#[test]
fn p5_107_110_max_min() {
    let mut st = state(R);
    st.ac[1] = 0x00_8500_0000;
    let mut m = machine(R, st, mem(), &enc(R, 62, &[0, acr(2), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0);
    assert!(!getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.ar[1] = 0x8020;
    st.ac[1] = 0x40;
    let mut m = machine(R, st, mem(), &enc(R, 62, &[0, arr(1), acr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x40);
    assert!(getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.ac[1] = 0x00_0000_8020;
    st.t[1] = 0x8010;
    let mut m = machine(R, st, mem(), &enc(R, 62, &[0, acr(1), tr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.t[1], 0x8020);
    assert!(!getf(R, &m.st, Flag::Carry));
    let mut st = state(R);
    st.ac[1] = 0x00_8000_0000;
    st.t[1] = 0x8020;
    let mut m = machine(R, st, mem(), &enc(R, 63, &[0, acr(1), tr(1)]));
    step_ok(&mut m);
    assert_eq!(m.st.t[1], 0x8020);
    assert!(
        !getf(R, &m.st, Flag::Carry),
        "E12: the example's 1 after an A-unit destination"
    );
}

/// p. 5-119: `max_diff_dbl(AC0, AC1, AC2, AC3, TRN1)` with M40 = 1, SATD = 1.
#[test]
fn p5_119_max_diff_dbl() {
    let mut st = state(R);
    st.ac[0] = 0x10_2400_2222;
    st.ac[1] = 0x00_8000_DDDE;
    st.trn[1] = 0x0080;
    setf(R, &mut st, Flag::M40, true);
    setf(R, &mut st, Flag::Satd, true);
    let mut m = machine(R, st, mem(), &enc(R, 20, &[0, 2, 0, 1, 3, 1]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[2], m.st.ac[3]), (0x10_2400_2222, 0xF0_5C00_BBBC));
    assert_eq!(m.st.trn[1], 0x0040);
    assert!(!getf(R, &m.st, Flag::Acov(3)) && !getf(R, &m.st, Flag::Carry));
}

/// p. 5-169: `firsn(*AR0, *AR1, coef(*CDP), AC0, AC1)`, with SXMD = 1 as for `firs` (erratum E5).
#[test]
fn p5_169_firsn() {
    let mut st = state(R);
    st.ac[0] = 0x00_6900_0000;
    st.ac[1] = 0x00_0023_0000;
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    st.cdp = 0x0400;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    mm.set_data(0x0300, 0xEF00);
    mm.set_data(0x0400, 0xA067);
    let mut m = machine(R, st, mm, &enc(R, 196, &[0, 0, 1, 0, 0, 0, 1, 0, 0]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[0], m.st.ac[1]), (0x00_4500_0000, 0xFF_D8ED_3F00));
    assert!(!getf(R, &m.st, Flag::Carry));
    assert!(!getf(R, &m.st, Flag::Acov(0)) && !getf(R, &m.st, Flag::Acov(1)));
}

/// p. 5-222: `mar(*AR2+), AC0 = ((AC0 >> #16) + (uns(*AR1) * uns(coef(*CDP))))`: the unsigned product above 2^31
/// added as a positive value, the overflow detected (M40 = 0).
#[test]
fn p5_222_mar_mac_uns() {
    let mut st = state(R);
    st.ac[0] = 0x00_6900_0000;
    st.ar[1] = 0x0300;
    st.ar[2] = 0x0201;
    st.cdp = 0x0400;
    let mut mm = mem();
    mm.set_data(0x0300, 0xEF00);
    mm.set_data(0x0400, 0xA067);
    let mut m = machine(R, st, mm, &enc(R, 189, &[2, 1, 1, 0, 0, 3, 0, 0, 0]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[0], m.st.ar[2]), (0x00_95C0_9200, 0x0202));
    assert!(getf(R, &m.st, Flag::Acov(0)));
    assert!(!getf(R, &m.st, Flag::Carry));
}

/// p. 5-270: `AC1 = rnd(T0 * *AR0+), *AR1+ = HI(AC0 << T2)` with FRCT = 1.
#[test]
fn p5_270_mpy_and_store() {
    let mut st = state(R);
    st.ac[0] = 0xFF_8421_1234;
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    st.t[0] = 0x4000;
    st.t[2] = 0x0004;
    setf(R, &mut st, Flag::Frct, true);
    let mut mm = mem();
    mm.set_data(0x0200, 0x4000);
    mm.set_data(0x0300, 0x1111);
    let mut m = machine(R, st, mm, &enc(R, 206, &[0, 1, 1, 1, 0, 1, 0, 0, 1]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x00_2000_0000);
    assert_eq!(
        (m.mem.data_word(0x0300), m.st.ar[0], m.st.ar[1]),
        (0x4211, 0x0201, 0x0301)
    );
}

/// p. 5-308: `AC0 = M40(rnd(AC0 - (uns(*AR0) * uns(coef(*CDP))))), AC1 = M40(rnd(AC1 + (uns(*AR1) *
/// uns(coef(*CDP)))))`.
#[test]
fn p5_308_dual_mac_uns() {
    let mut st = state(R);
    st.ac[0] = 0x00_6900_0000;
    st.ac[1] = 0x00_0023_0000;
    st.ar[0] = 0x0200;
    st.ar[1] = 0x0300;
    st.cdp = 0x0400;
    let mut mm = mem();
    mm.set_data(0x0200, 0x3400);
    mm.set_data(0x0300, 0xEF00);
    mm.set_data(0x0400, 0xA067);
    let mut m = machine(R, st, mm, &enc(R, 185, &[0, 0, 1, 0, 0, 3, 0, 1, 1, 1]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[0], m.st.ac[1]), (0x00_486B_0000, 0x00_95E3_0000));
    assert!(!getf(R, &m.st, Flag::Acov(0)) && !getf(R, &m.st, Flag::Acov(1)));
}

/// pp. 5-492..5-501, the swaps `p5_492_503_swaps` leaves out: `swap(AC0, AC2)`, `swap(AR4, T0)`,
/// `swap(pair(AR4), pair(T0))`, `swap(T0, T2)`.
#[test]
fn p5_492_501_more_swaps() {
    let mut st = state(R);
    st.ac[0] = 0x01_E500_0030;
    st.ac[2] = 0x00_2800_0200;
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x00]));
    step_ok(&mut m);
    assert_eq!((m.st.ac[0], m.st.ac[2]), (0x00_2800_0200, 0x01_E500_0030));
    let mut st = state(R);
    st.t[0] = 0x6500;
    st.ar[4] = 0x0300;
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x0C]));
    step_ok(&mut m);
    assert_eq!((m.st.t[0], m.st.ar[4]), (0x0300, 0x6500));
    let mut st = state(R);
    st.ar[4] = 0x0200;
    st.ar[5] = 0x0300;
    st.t[0] = 0x6788;
    st.t[1] = 0x0200;
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x1C]));
    step_ok(&mut m);
    assert_eq!(
        (m.st.ar[4], m.st.ar[5], m.st.t[0], m.st.t[1]),
        (0x6788, 0x0200, 0x0200, 0x0300)
    );
    let mut st = state(R);
    st.t[0] = 0x6500;
    st.t[2] = 0x0300;
    let mut m = machine(R, st, mem(), &enc(R, 132, &[0, 0x04]));
    step_ok(&mut m);
    assert_eq!((m.st.t[0], m.st.t[2]), (0x0300, 0x6500));
}

/// p. 5-464 Example 2: `repeat(CSR)` over `subc(*AR1, AC1, AC1)` with CSR = 1. The example prints AC1 = 00 1A18 0007
/// and CSR = 0; two iterations give 00 1A18 0003 and `repeat(CSR)` leaves CSR alone, which the texts say and the
/// reference follows (erratum E10).
#[test]
fn p5_464_subc_repeated() {
    let mut st = state(R);
    st.ac[1] = 0x00_0746_0000;
    st.ar[1] = 0x0200;
    st.csr = 1;
    setf(R, &mut st, Flag::Sxmd, false);
    let mut mm = mem();
    mm.set_data(0x0200, 0x0100);
    let code = [enc(R, 90, &[0]), enc(R, 286, &[ar(1), 1, 1])].concat();
    let mut m = machine(R, st, mm, &code);
    steps(&mut m, 3);
    assert_eq!((m.st.ac[1], m.st.csr), (0x00_1A18_0003, 1));
    assert!(getf(R, &m.st, Flag::Carry));
    assert!(!getf(R, &m.st, Flag::Acov(1)));
}

/// p. 5-136: `HI(AC1) = HI(*AR1) + HI(AC0), LO(AC1) = LO(*AR1) + LO(AC0)` -- CARRY is the high part's carry out of its
/// 16 bits: high parts summing to FFFFh carry nothing, to 10000h they carry. The mutation tests' survivor in the dual
/// add's carry.
#[test]
fn p5_136_dual_add_carry_at_ffffh() {
    for (lhi, carry) in [(0x7FFFu16, false), (0x8000, true)] {
        let mut st = state(R);
        st.ar[1] = 0x0400;
        st.ac[0] = 0x00_8000_0001;
        setf(R, &mut st, Flag::Carry, !carry);
        let mut mm = mem();
        mm.set_data(0x0400, lhi);
        mm.set_data(0x0401, 0x0001);
        let mut m = machine(R, st, mm, &enc(R, 365, &[ar(1), 0, 1]));
        step_ok(&mut m);
        assert_eq!(getf(R, &m.st, Flag::Carry), carry, "HI(Lmem) {lhi:#x}");
        assert_eq!(m.st.ac[1] & 0xFFFF, 0x0002, "HI(Lmem) {lhi:#x}");
    }
}

/// p. 5-21: `ACy = ACx + uns(Smem) + CARRY` -- the carry out of bit 31 (M40 = 0) counts the carry-in: FFFF FFFFh + 0 + 1
/// carries.
#[test]
fn p5_21_add_with_carry_in() {
    let mut st = state(R);
    st.ac[0] = 0x00_FFFF_FFFF;
    setf(R, &mut st, Flag::Carry, true);
    let mut mm = mem();
    mm.set_data(0x0100, 0);
    let mut m = machine(R, st, mm, &enc(R, 295, &[0x11, 0, 1, 0, 0x0100]));
    step_ok(&mut m);
    assert_eq!(m.st.ac[1], 0x01_0000_0000);
    assert!(getf(R, &m.st, Flag::Carry), "the carry out of bit 31");
}

/// SPRU371F §2.10.4.9: with SMUL, FRCT and SATD set, the product of two -2^15 operands saturates to 7FFF FFFFh (where
/// the doubled product would be 8000 0000h) -- `AC1 = AC0 * T0` (p. 5-258) with AC0(32-16) = 18000h and T0 = 8000h,
/// M40 = 1 so that no later saturation hides it; with SMUL clear the product is 8000 0000h.
#[test]
fn smul_saturates_the_product_of_two_minimum_operands() {
    for (smul, want) in [(true, 0x00_7FFF_FFFFu64), (false, 0x00_8000_0000)] {
        let mut st = state(R);
        st.ac[0] = 0x01_8000_0000;
        st.t[0] = 0x8000;
        for (f, on) in [
            (Flag::Smul, smul),
            (Flag::Frct, true),
            (Flag::Satd, true),
            (Flag::M40, true),
        ] {
            setf(R, &mut st, f, on);
        }
        let mut m = machine(R, st, mem(), &enc(R, 124, &[0, 1, 0, 0, 0]));
        step_ok(&mut m);
        assert_eq!(m.st.ac[1], want, "SMUL {smul}");
    }
}
