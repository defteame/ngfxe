// SPDX-License-Identifier: MPL-2.0

//! The Pop-Port's accessory line on the UPP node (`ngfxe_node_upp::accline`): taken off HEADINT for the engine and
//! given back, which is an edge of HEADINT with an accessory on it.

mod support;

use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, PlugHow};
use ngfxe_emu_core::{Node, Time};
use ngfxe_ip_upp::uif::cbus;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::accline::AccessoryFit;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_pmic_uem::uemek::{SECOND_DEVICE, VOUT_REG};
use ngfxe_pmic_uem::{CBUS_DEVICE, mode};

const PC: u32 = 0x0100_0100;
/// The UIF, with the CBUS master in it.
const UIF: u32 = 0x0601_0400;
/// `UEMID1R`, and HEAD in it.
const STATUS: u8 = 0x15;
const HEAD: u16 = 1 << 13;
/// Master ticks a machine tick, and a CBUS transfer of 16 bits in machine ticks, with room.
const TPS: u64 = 90;
const TRANSFER: u64 = 2_600;

/// The headset that names itself.
const HEADSET: u16 = 0x0421;

/// A driver's CBUS write.
fn cbus_write(n: &mut UppNode, device: u8, reg: u8, v: u16) {
    let mut wr = |off, v: u16| n.fab_mut().write(By::Cpu(PC), 2, UIF + off, u32::from(v));
    wr(cbus::CBDLR, cbus::DLR_WRITE | 15);
    let at = u16::from(device) << cbus::AR_DEV_SHIFT | u16::from(reg);
    wr(cbus::CBAR, cbus::AR_START_WRITE | at);
    wr(cbus::CBLDR, v);
    let end = n.fab().ctx().now + TRANSFER;
    while n.fab().ctx().now < end {
        let now = n.fab().ctx().now;
        let due = n.next_due().0 / TPS;
        n.device_phase(Time(due.clamp(now + 1, end) * TPS));
    }
    let ar = n.fab_mut().read(By::Cpu(PC), 2, UIF + cbus::CBAR);
    assert_ne!(ar & u32::from(cbus::AR_READY), 0, "the transfer over");
}

/// Whether HEAD rose since the last time, cleared as the driver clears it.
fn edge(n: &mut UppNode) -> bool {
    let was = n.fab().devs().uem().int_raw1 & HEAD != 0;
    cbus_write(n, CBUS_DEVICE, STATUS, HEAD);
    was
}

/// An edge with an accessory on the line, at the giving back alone; none with nothing on it, and none at a write that
/// leaves the bit. A phone with a UEM has the bit in CBCtrl3R (the 6220's), one with a UEMEK in its second device's
/// register (the 5140's), where CBCtrl3R's bit says nothing of the line.
#[test]
fn the_line_given_back_to_headint_is_an_edge_with_an_accessory_on_it() {
    let uemek = u8::try_from(VOUT_REG).unwrap();
    for (board, device, reg, bit, gives_back) in [
        ("rh20-0901", CBUS_DEVICE, 0x1B, 0x2000, true),
        ("npl5-r1", SECOND_DEVICE, uemek, 0x0400, true),
        ("npl5-r1", CBUS_DEVICE, 0x1B, 0x2000, false),
    ] {
        let o = UppOptions {
            accessory: Some(AccessoryFit::EMPTY),
            ..UppOptions::default()
        };
        let mut n = support::node_from(&support::facts(board), &o, PC);
        // the inputs' events are latched only while it is on
        n.fab_mut().devs_mut().uem_mut().power_mode = mode::PWR_ON;
        let _ = edge(&mut n);
        let turn = |n: &mut UppNode| {
            [bit | 0x0004, bit, 0x0004, 0x0004].map(|v| {
                cbus_write(n, device, reg, v);
                edge(n)
            })
        };
        assert_eq!(turn(&mut n), [false; 4], "{board}: nothing on the line");
        let put = Input::Accessory {
            word: HEADSET,
            how: PlugHow::In,
        };
        assert!(matches!(n.input(&put), Applied::Done { .. }), "{board}");
        assert!(edge(&mut n), "{board}: put in");
        assert_eq!(turn(&mut n), [false, false, gives_back, false], "{board}: given back");
    }
}
