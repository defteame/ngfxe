// SPDX-License-Identifier: MPL-2.0

//! The wireless network's controller on the node, reached as the 9500's driver reaches it \[C:fw: 05.22's
//! `WlanPdd.pdd`\]: its supply and its reset on two GPIO lines, its window on chip select 2, its interrupt on an MPUIO
//! line.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::{Node as _, NodeRun as _, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::gpio;
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE};
use ngfxe_part_wireless::tnetw::{COUNTS_UP, IDENTITY, START_US, event, reg, window};
use support::{WLAN_LINES, bytes, ms, wlan_node_of};

const CODE: u32 = SDRAM_BASE + 0x8000;
/// Chip select 2.
const CHIP: u32 = 0x0800_0000;
const POWER: u16 = 1 << WLAN_LINES[1];
const RELEASE: u16 = 1 << WLAN_LINES[2];

/// The board's node, its MPU in a loop, the two lines outputs and low.
fn node() -> Omap1Node {
    let start = Start {
        pieces: vec![(CODE, bytes(&[0xEAFF_FFFE]))], // B to itself
        entry: CODE,
        ..Start::default()
    };
    let mut n = wlan_node_of(start, 2, WLAN_LINES).unwrap();
    put16(&mut n, gpio::BASE + gpio::PIN_CONTROL, !0);
    lines(&mut n, 0);
    put16(&mut n, gpio::BASE + gpio::DIRECTION, !(POWER | RELEASE));
    n
}

fn put16(n: &mut Omap1Node, pa: u32, v: u16) {
    let _ = n.fab_mut().write16(pa, v, &Origin::default());
    wait(n, 1);
}

fn lines(n: &mut Omap1Node, high: u16) {
    put16(n, gpio::BASE + gpio::DATA_OUTPUT, high);
}

/// Runs `n` for `us` microseconds.
fn wait(n: &mut Omap1Node, us: u64) {
    let end = Time(n.now().0 + ms(1).0 * us / 1000);
    while n.now() < end {
        let exit = n.run_to(end);
        assert!(matches!(exit, RunExit::Limit | RunExit::Yield), "{exit:?}");
    }
}

fn put(n: &mut Omap1Node, off: u32, v: u32) {
    let _ = n.fab_mut().write32(CHIP + off, v, &Origin::default());
    wait(n, 1);
}

fn set(n: &mut Omap1Node, at: u32, v: u32) {
    put(n, window::REG_ADDRESS, at);
    put(n, window::REG_DATA, v);
}

fn get(n: &mut Omap1Node, at: u32) -> u32 {
    put(n, window::REG_ADDRESS, at);
    n.fab_mut().read32(CHIP + window::REG_DATA, &Origin::default()).value
}

/// The interrupt's line at the MPUIO.
fn line(n: &Omap1Node) -> bool {
    n.fab().d.mpuio.input >> WLAN_LINES[0] & 1 != 0
}

/// A program laid and let go.
fn begin(n: &mut Omap1Node) {
    lines(n, POWER);
    lines(n, POWER | RELEASE);
    set(n, reg::HOLD, 1);
    set(n, reg::EEPROM_LOAD, 1);
    put(n, window::MEM_CONTROL, COUNTS_UP);
    put(n, window::MEM_ADDRESS, 0);
    put(n, window::MEM_DATA, 0xEA00_22D0);
    set(n, reg::HOLD, 0);
}

#[test]
fn the_chip_answers_with_its_supply_on_and_its_reset_released() {
    let mut n = node();
    for (high, answers) in [
        (0, 0),
        (RELEASE, 0),
        (POWER, 0),
        (POWER | RELEASE, IDENTITY),
        (RELEASE, 0),
    ] {
        lines(&mut n, high);
        assert_eq!(get(&mut n, reg::IDENTITY), answers, "{high:#X}");
    }
}

/// The line falls with the program's start, and rises once the driver has taken the event.
#[test]
fn its_interrupt_is_on_the_board_s_line() {
    let mut n = node();
    begin(&mut n);
    assert!(line(&n), "nothing to tell yet");
    wait(&mut n, START_US);
    assert!(!line(&n));
    assert_eq!(get(&mut n, reg::EVENTS), event::START);
    set(&mut n, reg::ACKNOWLEDGE, event::START);
    assert!(line(&n));
    let said = n.fab().d.wlan.as_ref().unwrap();
    assert_eq!((said.chip.n_starts, said.chip.n_unmodelled), (1, 0));
}

/// A node saved in the chip's start goes on as the one it was saved from.
#[test]
fn a_start_under_way_is_saved() {
    let saved = |n: &mut Omap1Node| -> Vec<(String, Vec<u8>)> {
        let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
        let one = |(i, name)| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            (name, w.finish().unwrap())
        };
        names.into_iter().enumerate().map(one).collect()
    };
    let mut a = node();
    begin(&mut a);
    let mut b = node();
    for (i, (name, data)) in saved(&mut a).into_iter().enumerate() {
        let mut r = Loader::new(&name, &data);
        b.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None), "{name}");
    }
    b.loaded();
    for n in [&mut a, &mut b] {
        assert!(line(n));
        wait(n, START_US);
        assert!(!line(n));
    }
    for ((name, a), (_, b)) in saved(&mut a).into_iter().zip(saved(&mut b)) {
        assert!(a == b, "{name} differs");
    }
}

#[test]
fn a_board_the_node_can_t_join_is_refused() {
    let [irq, power, reset] = WLAN_LINES;
    for (cs, lines, why) in [
        (1, WLAN_LINES, "not on chip select 2"),
        (2, [16, power, reset], "no line 16"),
        (2, [irq, 17, reset], "no line 17"),
    ] {
        let refused = wlan_node_of(Start::default(), cs, lines).err().unwrap();
        assert!(refused.to_string().contains(why), "{refused}");
    }
}
