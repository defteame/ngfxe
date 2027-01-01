// SPDX-License-Identifier: MPL-2.0

//! The start in the boot block's place: the registers it leaves for the loader, its status to the other node and the
//! boot command it waits for.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_emu_core::{LinkItem, Node as _, NodeRun as _, PortId, RunExit, Time};
use ngfxe_ip_omap::omap1::clocks::status::{ARM_WDRST, POR};
use ngfxe_ip_omap::omap1::watchdog;
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::links::port;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE, TIME_BASE, boot};
use support::{bytes, joined_node_of, ms};

/// Where the loader lies.
const LOADER: u32 = SDRAM_BASE + 0x3B0_0000;
/// Where it says that it runs.
const SIGN: u32 = SDRAM_BASE + 0x1000;
/// Master ticks of a character at 1 Mbit/s.
const CHARACTER: u32 = (TIME_BASE.master_hz() / 100_000) as u32;

/// No character sent.
const NOTHING: [u16; 0] = [];

/// [`node_of`] a start that is ready to receive once its first status is out.
fn node() -> Omap1Node {
    node_of(false)
}

/// A loader that says that it runs: its entry is its second word. `ready` as [`boot::start`] takes it.
fn node_of(ready: bool) -> Omap1Node {
    let loader = [
        0xEAFF_FFFE, // b    .
        0xE59F_0004, // ldr  r0, =SIGN
        0xE580_0000, // str  r0, [r0]
        0xEAFF_FFFE, // b    .
        SIGN,
    ];
    joined_node_of(boot::start(bytes(&loader), LOADER, LOADER + 4, ready), false)
}

/// Runs `n` to `h`: the characters it sent.
fn run(n: &mut Omap1Node, h: Time) -> Vec<u16> {
    let mut all = Vec::new();
    loop {
        let exit = n.run_to(h);
        let mut sent: Vec<(PortId, LinkItem)> = Vec::new();
        n.take_sends(&mut sent);
        all.extend(sent.iter().filter_map(|&(p, i)| match i {
            LinkItem::Char { data, .. } if p == port::DATA => Some(data),
            _ => None,
        }));
        match exit {
            RunExit::Limit => return all,
            RunExit::Yield => {}
            stop => panic!("{stop:?}: {:?}", n.take_halt()),
        }
    }
}

fn started(n: &Omap1Node) -> bool {
    n.fab().peek(SIGN, 4).unwrap() == SIGN.to_le_bytes()
}

/// The frame of a status of 1.
const STATUS: [u16; 4] = [0xF0, 0x00, 0x01, 0x6B];

/// The modem acknowledges the status and sends the boot command; the loader is entered at once, the clocks set.
#[test]
fn the_boot_command_starts_the_loader() {
    let mut n = node();
    n.deliver(port::CTS, LinkItem::Level(false));
    assert_eq!(run(&mut n, ms(2)), NOTHING, "the modem still sets its receiver up");
    assert_eq!(run(&mut n, ms(5)), STATUS);
    assert!(!started(&n));
    let mhz = |d: ngfxe_emu_core::ClockDomain| {
        let (num, den) = d.ratio();
        TIME_BASE.master_hz() * den / num / 1_000_000
    };
    assert_eq!((mhz(n.fab().tree.mpu), mhz(n.fab().tree.traffic)), (150, 75));
    assert_ne!(n.fab().d.clkm.sysst & POR, 0, "the loader reads why the chip started");
    assert_eq!(
        n.fab().tree.uarts[2].map(mhz),
        Some(12),
        "the loader prints before it sets a clock"
    );
    // the acknowledgement, then the command: normal start
    for b in [0x30, 0xF0, 0x00, 0x00, 0xF0, 0x02, 0x03, 0x00] {
        assert!(!started(&n));
        n.deliver(port::DATA, LinkItem::char(b, CHARACTER));
        let next = Time(n.now().0 + u64::from(CHARACTER));
        assert_eq!(run(&mut n, next), NOTHING);
    }
    let soon = Time(n.now().0 + ms(1).0);
    assert_eq!(run(&mut n, soon), NOTHING);
    assert!(started(&n));
}

/// No modem answers: four statuses, then the loader all the same. One that is never ready to receive hears none.
#[test]
fn without_a_boot_command_the_loader_starts_after_four_statuses() {
    let mut n = node();
    n.deliver(port::CTS, LinkItem::Level(false));
    assert_eq!(run(&mut n, ms(790)), STATUS.repeat(4));
    assert!(!started(&n));
    assert_eq!(run(&mut n, ms(810)), NOTHING);
    assert!(started(&n));

    let mut n = node();
    assert_eq!(run(&mut n, ms(810)), NOTHING);
    assert!(started(&n));
}

/// The line to the modem that says that the chip is ready to receive: up as soon as the program has set UART2 up where
/// the start is told so, before the modem is heard at all, and again after a reset; else not before the first status is
/// out. What is sent, and when the loader starts, is the same.
#[test]
fn a_start_is_ready_to_receive_before_or_after_its_first_status() {
    // the line's levels by `h`: false is ready
    let levels = |n: &mut Omap1Node, h: Time| {
        let mut all = Vec::new();
        loop {
            let exit = n.run_to(h);
            let mut sent: Vec<(PortId, LinkItem)> = Vec::new();
            n.take_sends(&mut sent);
            all.extend(sent.iter().filter_map(|&(p, i)| match i {
                LinkItem::Level(l) if p == port::RTS => Some(l),
                _ => None,
            }));
            match exit {
                RunExit::Limit => return all,
                RunExit::Yield => {}
                stop => panic!("{stop:?}: {:?}", n.take_halt()),
            }
        }
    };
    let (mut first, mut after) = (node_of(true), node_of(false));
    assert_eq!(
        levels(&mut first, ms(1)).last(),
        Some(&false),
        "ready before the modem is heard"
    );
    assert!(!levels(&mut after, ms(1)).contains(&false));
    for n in [&mut first, &mut after] {
        n.deliver(port::CTS, LinkItem::Level(false));
        assert_eq!(run(n, ms(790)), STATUS.repeat(4));
        assert!(!started(n));
        assert_eq!(run(n, ms(810)), NOTHING);
        assert!(started(n));
    }
}

/// `loader` started by the boot command, at once.
fn commanded(loader: &[u32]) -> Omap1Node {
    let mut n = joined_node_of(boot::start(bytes(loader), LOADER, LOADER + 4, false), false);
    n.deliver(port::CTS, LinkItem::Level(false));
    assert_eq!(run(&mut n, ms(5)), STATUS);
    for b in [0xF0, 0x02, 0x03, 0x00] {
        n.deliver(port::DATA, LinkItem::char(b, CHARACTER));
        let next = Time(n.now().0 + u64::from(CHARACTER));
        assert_eq!(run(&mut n, next), NOTHING);
    }
    n
}

/// The word at `at`.
fn word(n: &Omap1Node, at: u32) -> u32 {
    u32::from_le_bytes(n.fab().peek(at, 4).unwrap().try_into().unwrap())
}

/// The watchdog bites 19.57 s after a reset. A loader can take longer: the start has stopped it. One entered with
/// nothing before it is cut off.
#[test]
fn a_loader_has_more_time_than_the_watchdog_gives() {
    // counts its starts and sleeps
    let loader = [
        0xEAFF_FFFE, // b    .
        0xE59F_0014, // ldr  r0, =SIGN
        0xE590_1000, // ldr  r1, [r0]
        0xE281_1001, // add  r1, r1, #1
        0xE580_1000, // str  r1, [r0]
        0xE3A0_0000, // mov  r0, #0
        0xEE07_0F90, // rest: mcr p15, 0, r0, c7, c0, 4
        0xEAFF_FFFD, // b    rest
        SIGN,
    ];
    let mut n = commanded(&loader);
    run(&mut n, ms(45_000));
    assert_eq!(word(&n, SIGN), 1, "one start");

    let alone = Start {
        pieces: vec![(LOADER, bytes(&loader))],
        entry: LOADER + 4,
        regs: Vec::new(),
        at_reset: true,
    };
    let mut n = joined_node_of(alone, false);
    run(&mut n, ms(19_560));
    assert_eq!(word(&n, SIGN), 1);
    run(&mut n, ms(19_580));
    assert_eq!(word(&n, SIGN), 2, "bitten");
    assert_ne!(n.fab().d.clkm.sysst & ARM_WDRST, 0);
}

/// Software can make it a watchdog again, as the 7710's does \[C:fw\]: it bites once nothing serves it any more.
#[test]
fn a_watchdog_the_software_starts_again_bites_when_it_is_left_alone() {
    let loader = [
        0xEAFF_FFFE, // b    .
        0xE59F_0048, // ldr  r0, =SIGN
        0xE590_1000, // ldr  r1, [r0]
        0xE281_1001, // add  r1, r1, #1
        0xE580_1000, // str  r1, [r0] ; the starts
        0xE59F_203C, // ldr  r2, =the watchdog
        0xE3A0_3902, // mov  r3, #0x8000
        0xE1C2_30B8, // strh r3, [r2, #8] ; TIMER_MODE: a watchdog
        0xE3A0_4028, // mov  r4, #40
        0xE204_5001, // serve: and r5, r4, #1
        0xE285_5010, // add  r5, r5, #0x10
        0xE1C2_50B4, // strh r5, [r2, #4] ; LOAD_TIM: some 5 ms
        0xE3A0_6A02, // mov  r6, #0x2000
        0xE256_6001, // wait: subs r6, r6, #1
        0x1AFF_FFFD, // bne  wait
        0xE254_4001, // subs r4, r4, #1
        0x1AFF_FFF7, // bne  serve
        0xE580_1004, // str  r1, [r0, #4] ; served, in this start
        0xE3A0_0000, // mov  r0, #0
        0xEE07_0F90, // rest: mcr p15, 0, r0, c7, c0, 4
        0xEAFF_FFFD, // b    rest
        SIGN,
        watchdog::BASE,
    ];
    let mut n = commanded(&loader);
    let mut begun = None;
    while word(&n, SIGN + 4) == 0 {
        assert!(n.now() < ms(500), "not served to the end");
        let next = Time(n.now().0 + ms(1).0);
        run(&mut n, next);
        begun = begun.or((word(&n, SIGN) == 1).then(|| n.now()));
    }
    assert!(n.now().0 - begun.unwrap().0 > ms(10).0, "longer than one wait of it");
    assert_eq!(word(&n, SIGN), 1, "none while it is served");
    let bitten = |n: &Omap1Node| n.fab().d.clkm.sysst & ARM_WDRST != 0;
    assert!(!bitten(&n));
    let soon = Time(n.now().0 + ms(10).0);
    run(&mut n, soon);
    assert!(bitten(&n), "once it is left alone");
}
