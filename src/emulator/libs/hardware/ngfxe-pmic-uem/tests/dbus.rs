// SPDX-License-Identifier: MPL-2.0

//! The UEM's DBUS target (`ngfxe_pmic_uem::dbus`): a register file that reads back what was written, in the frame's
//! length; a transfer longer than a register is counted; the section.

use ngfxe_emu_state::{load, save};
use ngfxe_pmic_uem::dbus::{self, Dbus};

/// The frame's address field for register `r`, a read when `read`.
const fn addr(r: u8, read: bool) -> u8 {
    (r << 1) | read as u8
}

#[test]
fn reads_answer_the_register() {
    let mut d = Dbus::new();
    assert_eq!(d.transfer(addr(13, true), 16, 0), Some(0), "0 from its power-on reset");
    assert_eq!(d.reg(13), None);
    assert_eq!(d.transfer(addr(13, false), 16, 0x0100), None);
    assert_eq!(d.transfer(addr(1, false), 8, 0x0006), None);
    // the read answers register 13, not the last data written to any register
    assert_eq!(d.transfer(addr(13, true), 16, 0x0006), Some(0x0100));
    // a read-modify-write of bits 7-4 keeps the rest
    let v = d.transfer(addr(13, true), 16, 0).unwrap();
    d.transfer(addr(13, false), 16, (v & 0xFF0F) | 0x0070);
    assert_eq!(d.reg(13), Some(0x0170));
    // register 1 in 8 bits
    d.transfer(addr(1, false), 8, 0x1234);
    assert_eq!(d.reg(1), Some(0x34));
    assert_eq!(d.transfer(addr(1, true), 8, 0), Some(0x34));
    assert_eq!(d.transfers(), (4, 4));
    assert_eq!(d.n_long, 0);
    d.transfer(addr(2, false), 22, 0x3F_FFFF);
    assert_eq!((d.n_long, d.reg(2)), (1, Some(0xFFFF)));
    let mut s = String::new();
    d.report(&mut s).unwrap();
    assert!(s.contains("registers (writes/reads): 1 2/1 2 1/0 13 2/3"), "{s}");
}

#[test]
fn the_section() {
    let mut d = Dbus::new();
    d.transfer(addr(15, false), 16, 0x01AA);
    let bytes = save(dbus::SECTION.name, &mut d).unwrap();
    let mut back = Dbus::new();
    load(dbus::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    assert_ne!(save(dbus::SECTION.name, &mut Dbus::new()).unwrap(), bytes);
    assert_eq!(dbus::STATE_VERSION, 1);
}
