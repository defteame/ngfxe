// SPDX-License-Identifier: MPL-2.0

//! The soft-dual packets as the sequencer runs them (the delta register's `L3-SD-FAMILY`, `R2-SOFT-DUAL`).

use super::*;

/// The delta register's soft-dual packet (`L3-SD-FAMILY`, `L3-SD-MEM`; adopted, so the `soft_dual` decode knob is on
/// by default): `T0 = *AR2+` and `T1 = *AR3` merged are `8A 45 84 A5` -- `1000 1` and A4h's bits 6-4,
/// `XXXMMMYY` = AR2, `+`, AR3's high bits, `YMMM` = AR3's low bit, `*ARn`, and A4h's bits 3-0, then A5h (two
/// two-byte members, so no byte follows); both read the state before the packet. With the knob off the head stops as
/// `Unknown`; under `Rev2` the packet runs alike.
#[test]
fn soft_dual_packet_by_default() {
    let bytes = [0x8A, 0x45, 0x84, 0xA5];
    let mut st = state(L3);
    st.ar[2] = 0x0300;
    st.ar[3] = 0x0400;
    st.mdp05 = 1;
    let mut mm = mem();
    mm.set_data(0x01_0300, 0x1111);
    mm.set_data(0x01_0400, 0x2222);
    assert!(Config::new(L3).decode.soft_dual);
    let mut m = machine(L3, st.clone(), mm.clone(), &bytes);
    step_ok(&mut m);
    assert_eq!(
        (m.st.t[0], m.st.t[1], m.st.ar[2], m.st.ar[3]),
        (0x1111, 0x2222, 0x0301, 0x0400)
    );
    assert_eq!(m.st.pc, CODE + 4);
    let mut cfg = Config::new(L3);
    cfg.decode.soft_dual = false;
    let mut prog = bytes.to_vec();
    prog.extend_from_slice(&[NOP; 8]);
    let mut off_mem = mm.clone();
    off_mem.put_prog(CODE, &prog);
    let mut off = Reference::new(cfg, st.clone(), off_mem);
    assert!(matches!(
        off.step(&Lines::default()),
        Outcome::Stop(Stop::Unknown { head: 0x8A, .. })
    ));
    let mut st = state(R);
    (st.ar[2], st.ar[3]) = (0x0300, 0x0400);
    (st.arh[2], st.arh[3]) = (1, 1);
    let mut rev2 = machine(R, st, mm, &bytes);
    step_ok(&mut rev2);
    assert_eq!(
        (rev2.st.t[0], rev2.st.t[1], rev2.st.ar[2], rev2.st.ar[3]),
        (0x1111, 0x2222, 0x0301, 0x0400)
    );
}

/// US 6,658,578 FIG. 47 [R], as `soft_dual_packet_by_default`, with a modifier of the second member's own: `T0 = *AR2+`
/// and `T1 = *AR3-` merged are `8A 45 A4 A5` (`XXXMMMYYYMMM` = 010 001 011 010). T1 reads AR3's word and AR3 steps back
/// by one; T0, which the first member loads, indexes nothing. The mutation tests' survivors in the second member's
/// modifier field.
#[test]
fn soft_dual_pair_second_members_modifier() {
    let mut st = state(L3);
    st.ar[2] = 0x0300;
    st.ar[3] = 0x0400;
    st.t[0] = 0x0010;
    st.mdp05 = 1;
    let mut mm = mem();
    mm.set_data(0x01_0300, 0x1111);
    mm.set_data(0x01_0400, 0x2222);
    mm.set_data(0x01_0410, 0x3333);
    let mut prog = vec![0x8A, 0x45, 0xA4, 0xA5];
    prog.extend_from_slice(&[NOP; 8]);
    mm.put_prog(CODE, &prog);
    let mut cfg = Config::new(L3);
    cfg.decode.soft_dual = true;
    let mut m = Reference::new(cfg, st, mm);
    step_ok(&mut m);
    assert_eq!(
        (m.st.t[0], m.st.t[1], m.st.ar[2], m.st.ar[3]),
        (0x1111, 0x2222, 0x0301, 0x03FF)
    );
}
