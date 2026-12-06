// SPDX-License-Identifier: MPL-2.0

//! The BCCH, registration and authentication.

use super::*;

use ngfxe_vnet::Auc;

#[test]
fn test_bcch() {
    let mut t = T::fresh(None);
    let mut b = [0u8; 23];
    // TC 0..3 of the first multiframes: SI1, SI2, SI3, SI4 (45.002 6.3.1.3).
    assert!(t.dl(UmChan::Bcch, 0, 0, 2, &mut b));
    assert!(b[0] == 0x55 && b[1] == 0x06 && b[2] == 0x19);
    assert!(t.dl(UmChan::Bcch, 0, 0, 51 + 2, &mut b));
    assert!(b[0] == 0x59 && b[1] == 0x06 && b[2] == 0x1A);
    assert!(t.dl(UmChan::Bcch, 0, 0, 2 * 51 + 2, &mut b));
    assert!(b[0] == 0x49 && b[1] == 0x06 && b[2] == 0x1B);
    assert!(b[3] == 0x00 && b[4] == 0x01); // CI 1
    assert!(b[5] == 0x00 && b[6] == 0xF1 && b[7] == 0x10); // 001/01
    assert_eq!(b[10], 0x48); // ATT, BS_AG_BLKS_RES 1, CCCH 0
    assert!(t.dl(UmChan::Bcch, 0, 0, 3 * 51 + 2, &mut b));
    assert!(b[0] == 0x31 && b[1] == 0x06 && b[2] == 0x1C);
    // Wrong carrier or timeslot: nothing.
    let off = UmBlock {
        arfcn: 63,
        tn: 0,
        chan: UmChan::Bcch,
        sub: 0,
        frame: 2,
    };
    assert!(!t.n.dl(&mut t.fx, &off, &mut b));
    assert!(!t.dl(UmChan::Bcch, 1, 0, 2, &mut b));
    // Idle CCCH: the paging fill.
    assert!(t.dl(UmChan::Ccch, 0, 3, 22, &mut b));
    assert!(b[0] == 0x15 && b[1] == 0x06 && b[2] == 0x21 && b[5] == 0xF0);
    // The radio: our carrier at the configured level, others at the floor.
    assert_eq!(t.n.rxlev(62), -62);
    assert_eq!(t.n.rxlev(61), ngfxe_um::NOISE_DBM);
    assert_eq!(t.n.sync(62), Some(13));
    assert_eq!(t.n.sync(10), None);
    let c = t.n.clock(120_000 * 7 + 5);
    assert_eq!(c.frame, 7);
    assert_eq!(c.start, 120_000 * 7);
    roundtrip(&mut t);
}

#[test]
fn test_registration() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    assert_eq!(t.n.n_lu_accept, 1);
    assert_eq!(t.n.n_release, 1);
    roundtrip(&mut t);
}

#[test]
fn test_authentication() {
    let c = VnetCell {
        auth: Some(Auc(a3a8_5a)),
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&c));
    t.register_ms(true, true);
    assert_eq!(t.n.n_lu_accept, 1);

    roundtrip(&mut t);
    let mut t = T::fresh(Some(&c));
    t.register_ms(true, false);
    assert_eq!(t.n.n_lu_accept, 0);
    assert!(!t.n.sub.registered);
    roundtrip(&mut t);
}
