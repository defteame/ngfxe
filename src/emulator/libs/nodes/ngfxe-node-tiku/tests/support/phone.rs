// SPDX-License-Identifier: MPL-2.0

//! The 6230's node on a die that does nothing, its registers driven from here as a driver drives them.

#![allow(dead_code, reason = "not every test binary drives the phone's registers")]

use core::slice;

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{AccessCtx, AgentId, Node, StepNode, Time};
use ngfxe_ip_upp::uif::cbus;
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_products_tiku::products::rh12::RH12_0660;

/// Master ticks a step.
const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// PUP's base on TIKU's die (`ngfxe_node_tiku::map`'s row).
pub(crate) const PUP: u32 = 0x0C34_8200;
/// The UIF's, with the CBUS master in it.
const UIF: u32 = 0x0C34_8400;
/// A millisecond in steps.
pub(crate) const MS: u64 = 26_000;
/// A CBUS transfer of 16 bits, with room.
const CBUS_STEPS: u64 = MS / 10;

/// The 6230's node with `o`, on a die whose first instruction branches to itself.
pub(crate) fn node(o: &TikuOptions) -> TikuNode {
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let mut die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    die[ENTRY as usize..][..4].copy_from_slice(&0xEAFF_FFFE_u32.to_le_bytes());
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        o,
        super::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap()
}

/// Runs `steps` more as the machine does, and returns what it printed.
pub(crate) fn run(n: &mut TikuNode, steps: u64) -> Vec<String> {
    let until = n.clock().steps + steps;
    let mut lines = Vec::new();
    while n.clock().steps < until {
        let p = n.run_plain(AgentId(0), until, &[]);
        assert!(p.halt.is_none());
        if p.steps == 0 {
            let b = Time(n.clock().now.0 + TPS);
            let _ = n.run_agent(AgentId(0), b);
            n.device_phase(b);
        }
        assert_eq!(n.take_stop(), None);
        n.take_diags(&mut lines);
    }
    lines.iter().map(ToString::to_string).collect()
}

/// The MCU's half-word at `a` at the phone's time: written with `v` first where given, else read.
fn mcu16(n: &mut TikuNode, a: u32, v: Option<u16>) -> u16 {
    let ac = AccessCtx::harness(n.clock().now);
    let f = n.fab_mut();
    let mut bus = Bus {
        views: slice::from_mut(&mut f.view),
        view: 0,
        stores: &mut f.stores,
        devs: &mut *f.d,
        ctx: &mut f.cx,
        obs: &mut f.obs,
    };
    match v {
        Some(v) => {
            bus.write16(&ac, a, v);
            0
        }
        None => bus.read16(&ac, a),
    }
}

/// The MCU writes the half-word `v` at `a`.
pub(crate) fn w16(n: &mut TikuNode, a: u32, v: u16) {
    let _ = mcu16(n, a, Some(v));
}

/// The MCU reads the half-word at `a`.
pub(crate) fn r16(n: &mut TikuNode, a: u32) -> u16 {
    mcu16(n, a, None)
}

/// The driver's write of `v` to register `reg` of the CBUS device `device`, the transfer over; what was printed.
pub(crate) fn cbus_write(n: &mut TikuNode, device: u8, reg: u8, v: u16) -> Vec<String> {
    w16(n, UIF + cbus::CBDLR, cbus::DLR_WRITE | 15);
    let at = u16::from(device) << cbus::AR_DEV_SHIFT | u16::from(reg);
    w16(n, UIF + cbus::CBAR, cbus::AR_START_WRITE | at);
    w16(n, UIF + cbus::CBLDR, v);
    let said = run(n, CBUS_STEPS);
    assert_ne!(r16(n, UIF + cbus::CBAR) & cbus::AR_READY, 0, "the transfer over");
    said
}
