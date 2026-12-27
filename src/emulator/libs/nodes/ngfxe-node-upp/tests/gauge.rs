// SPDX-License-Identifier: MPL-2.0

//! The current gauge on the CBUS master beside the power chip (`ngfxe_part_power::Zocus`), on a registered board given
//! one: its identity, a register written and read back, its section, and the same transfers on a board without it.

mod support;

use ngfxe_ip_upp::uif;
use ngfxe_ip_upp::uif::cbus;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::{BoardFacts, GaugeFacts};
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_part_power::zocus::{MODEL_KEY, TICKS_PER_UNIT, ZERO_POINT, reg};
use support::{carry, facts, node, node_from, sections_of, tone};

const BOARD: &str = "rh20-0901";
const ENTRY: u32 = 0x0100_0100;
const DEVICE: u8 = 4;
/// Machine ticks past a 16-bit transfer's at 1 MHz.
const TRANSFER: u64 = 40 * 26;

fn fitted() -> BoardFacts {
    BoardFacts {
        gauge: Some(GaugeFacts {
            part: "a gauge",
            model: MODEL_KEY,
            device: DEVICE,
            id: 0x0400,
        }),
        ..facts(BOARD)
    }
}

/// A 16-bit transfer with register `r`: the length, then the address with its start bit, then a write's data.
fn transfer(n: &mut UppNode, r: u8, write: Option<u16>) {
    let mut wr = |off, v| n.fab_mut().write(By::Cpu(ENTRY), 2, uif::BASE + off, v);
    let to = u32::from(DEVICE) << cbus::AR_DEV_SHIFT | u32::from(r);
    if let Some(v) = write {
        wr(cbus::CBDLR, u32::from(cbus::DLR_WRITE) | 15);
        wr(cbus::CBAR, to | u32::from(cbus::AR_START_WRITE));
        wr(cbus::CBLDR, u32::from(v));
    } else {
        wr(cbus::CBDLR, 15);
        wr(cbus::CBAR, to | u32::from(cbus::AR_START_READ));
    }
    tone::run(n, TRANSFER);
}

fn read(n: &mut UppNode, r: u8) -> u16 {
    transfer(n, r, None);
    n.fab_mut().read(By::Cpu(ENTRY), 2, uif::BASE + cbus::CBLDR) as u16
}

/// The gauge answers at its device with its identity and no current, keeps what is written, also in a copy, and leaves
/// the power chip its own device.
#[test]
fn the_gauge_answers_at_its_device() {
    let mut n = node_from(&fitted(), &UppOptions::default(), ENTRY);
    assert_eq!(read(&mut n, reg::ID), 0x0400);
    assert_eq!(read(&mut n, reg::REFERENCE), TICKS_PER_UNIT);
    let unit = i32::from(read(&mut n, reg::COUNT)) - i32::from(ZERO_POINT);
    assert!((0..=2).contains(&unit), "no current but the gauge's own offset: {unit}");
    transfer(&mut n, reg::STATUS, Some(0x0040));
    assert_eq!(read(&mut n, reg::STATUS), 0x0040);

    let mut twin = node_from(&fitted(), &UppOptions::default(), ENTRY);
    carry(&mut n, &mut twin);
    assert_eq!(read(&mut twin, reg::STATUS), 0x0040);
}

/// A board without a gauge has no section of it, and nothing answers at the device.
#[test]
fn a_board_without_a_gauge_answers_nothing() {
    let mut n = node(BOARD, ENTRY);
    assert_eq!(read(&mut n, reg::ID), 0);
    let mut with = node_from(&fitted(), &UppOptions::default(), ENTRY);
    let names = |n: &mut UppNode| sections_of(n).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
    let plain = names(&mut n);
    let more: Vec<String> = names(&mut with).into_iter().filter(|s| !plain.contains(s)).collect();
    assert_eq!(more, ["upp.zocus"]);
}

/// A gauge no model answers for refuses the build.
#[test]
fn an_unknown_gauge_is_refused() {
    let r = facts(BOARD);
    let bf = BoardFacts {
        gauge: Some(GaugeFacts {
            part: "a gauge",
            model: "none",
            device: DEVICE,
            id: 0,
        }),
        ..r
    };
    let e = support::refused(&bf, ENTRY);
    assert_eq!(
        e,
        "the current gauge a gauge: no model for its key \"none\" in this build"
    );
}
