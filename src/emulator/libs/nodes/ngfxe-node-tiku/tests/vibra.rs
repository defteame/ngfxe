// SPDX-License-Identifier: MPL-2.0

//! The vibra's lines of TIKU's node (`ngfxe_node_tiku::outputs`): a `VIBRA` line at each change of the power chip's
//! vibra register, as the UPP's node prints them.

mod support;

use ngfxe_node_tiku::{TikuNode, TikuOptions};
use support::phone::{cbus_write, node, run};

/// The power chip's device on the CBUS, and its vibra register: bit 3 on, bits 7:4 the level.
const UEM: u8 = ngfxe_pmic_uem::CBUS_DEVICE;
const VIBRA: u8 = 0x11;

/// The lines of `said` about the vibra, without their step.
fn vibra(said: Vec<String>) -> Vec<String> {
    said.into_iter()
        .filter(|l| l.starts_with("VIBRA"))
        .map(|l| l.split_whitespace().skip(3).collect::<Vec<_>>().join(" "))
        .collect()
}

fn write(n: &mut TikuNode, v: u16) -> Vec<String> {
    vibra(cbus_write(n, UEM, VIBRA, v))
}

/// On with its level, another level, off: a line each. The same value again, another level while it is off, and another
/// register's write say nothing.
#[test]
fn a_line_at_each_change_of_the_vibra() {
    let mut n = node(&TikuOptions::default());
    assert!(vibra(run(&mut n, 100)).is_empty());
    assert_eq!(write(&mut n, 0x0058), ["on, level 5"]);
    assert!(write(&mut n, 0x0058).is_empty());
    assert!(vibra(cbus_write(&mut n, UEM, 0x13, 1)).is_empty());
    assert_eq!(write(&mut n, 0x0098), ["on, level 9"]);
    assert_eq!(write(&mut n, 0x0090), ["off"]);
    assert!(write(&mut n, 0x0050).is_empty());
}
