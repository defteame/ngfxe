// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth module on TIKU's node (`ngfxe_node_tiku::bluetooth`): fitted on the 6230's boards on its GenIO lines;
//! the accessory block's third port both ways, its pointers in bytes and its interrupts; the module's start driven
//! through the port as 05.50's stack drives it; sleep and wake on the lines, which raise GenIO lines 2 and 3 where
//! routed; SDMA's request 3 from the receive ring, two words left for the driver's timeout; a caller on the air's port,
//! with RTS holding its packet back; the two sections, optional.

mod support;

use core::slice;

use ngfxe_bluetooth::air::{Body, Frame};
use ngfxe_desc::{Board, ResolvedNode};
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_core::{AccessCtx, AgentId, Node, StepNode, Time, Visitor};
use ngfxe_emu_state::{Registry, SectionSource};
use ngfxe_ip_upp::{accif, pup};
use ngfxe_ip_wd2::brain::Row;
use ngfxe_ip_wd2::sdma::{START, reg};
use ngfxe_node_tiku::bluetooth::BtPins;
use ngfxe_node_tiku::map::ACCIF;
use ngfxe_node_tiku::{ENTRY, NODE, NOR_SLOT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_part_wireless::bc213143a::STAYS_US;
use ngfxe_part_wireless::bluecore2::{ANSWER_US, BOOT_US, BUSY_US, READY_US, WAKE_US};
use ngfxe_products_tiku::products::rh12::{RH12_0660, RH12_0720};

/// Master ticks a step.
const TPS: u64 = TIME_BASE.master_hz() / TIME_BASE.step_hz();
/// PUP's base on TIKU's die (`ngfxe_node_tiku::map`'s row).
const PUP: u32 = 0x0C34_8200;
/// A millisecond in steps.
const MS: u64 = 26_000;

/// The CTSI's sources: the port's transmit and receive interrupts (group 1 bits 10 and 9), GenIO lines 2 and 3 (group 3
/// bits 2 and 3).
const TX: (usize, u16, u32) = (1, 1 << 10, 0x0D);
const RX: (usize, u16, u32) = (1, 1 << 9, 0x0E);
const LINE2: (usize, u16, u32) = (3, 1 << 2, 0x416);
const LINE3: (usize, u16, u32) = (3, 1 << 3, 0x415);

/// The 6230's node on `board` (each board's own node: the 0720's has ST's module) on a die whose first instruction
/// branches to itself.
fn node_of(board: &'static Board) -> TikuNode {
    let r = ResolvedNode::of(board, NODE).unwrap();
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
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap()
}

fn node() -> TikuNode {
    node_of(&RH12_0660)
}

/// Runs `steps` more as the machine does.
fn run(n: &mut TikuNode, steps: u64) {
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
}

/// The MCU's half-word at `a`: written with `v` first where given, else read.
fn mcu16(n: &mut TikuNode, a: u32, v: Option<u16>) -> u16 {
    let f = n.fab_mut();
    let mut bus = Bus {
        views: slice::from_mut(&mut f.view),
        view: 0,
        stores: &mut f.stores,
        devs: &mut *f.d,
        ctx: &mut f.cx,
        obs: &mut f.obs,
    };
    let ac = AccessCtx::harness(Time::ZERO);
    match v {
        Some(v) => {
            bus.write16(&ac, a, v);
            0
        }
        None => bus.read16(&ac, a),
    }
}

/// The MCU writes the half-word `v` at `a`.
fn w16(n: &mut TikuNode, a: u32, v: u16) {
    let _ = mcu16(n, a, Some(v));
}

/// The MCU reads the half-word at `a`.
fn r16(n: &mut TikuNode, a: u32) -> u16 {
    mcu16(n, a, None)
}

/// Whether the CTSI source `s` is pending; then lowers it.
fn took(n: &mut TikuNode, s: (usize, u16, u32)) -> bool {
    let c = &mut n.fab_mut().d.ctsi.ctsi;
    let up = c.pending_of(s.0) & s.1 != 0;
    c.lower_source(s.2);
    up
}

/// The driver's set-up of the port and the lines at its start: 1.3 Mbit/s, lines 2 and 3 routed to GenIO 16 and 12 on
/// both edges, the module's wake-up line high (RTS low and the reset low are the latches' reset values).
fn set_up(n: &mut TikuNode) {
    run(n, 100);
    w16(n, ACCIF + accif::LBRSR, 0x4001);
    w16(n, PUP + pup::PISR1, 8 << 8);
    w16(n, PUP + pup::ESR, 0b1010);
    w16(n, PUP + pup::PSR1, 1 << 13);
    run(n, 100);
    for s in [TX, RX, LINE2, LINE3] {
        let _ = took(n, s);
    }
}

/// The host's packet out through `LRBTXR`, padded, the low byte of each half-word first, in chunks of seven words as
/// the driver sends (the ring holds eight), each let out before the next; then `steps` run.
fn send(n: &mut TikuNode, p: &[u8], steps: u64) {
    let mut b = p.to_vec();
    if b.len() % 2 == 1 {
        b.push(0);
    }
    let words: Vec<u16> = b.chunks(2).map(|w| u16::from(w[0]) | u16::from(w[1]) << 8).collect();
    let chunks: Vec<&[u16]> = words.chunks(7).collect();
    for (k, chunk) in chunks.iter().enumerate() {
        for &w in *chunk {
            w16(n, ACCIF + accif::LRBTXR, w);
        }
        if k + 1 < chunks.len() {
            run(n, chunk.len() as u64 * 400 + 400);
        }
    }
    run(n, steps);
}

/// The words waiting in the receive ring, by `LRBRXCR`'s pointers.
fn waiting(n: &mut TikuNode) -> u16 {
    let p = r16(n, ACCIF + accif::LRBRXCR);
    ((p >> 4).wrapping_sub(p) & 0xF) / 2
}

/// The module's bytes as they come, read from `LRBRXR` every 1,000 steps, until none came for a millisecond.
fn receive(n: &mut TikuNode) -> Vec<u8> {
    let mut out = Vec::new();
    let mut quiet = 0;
    while quiet < MS {
        let k = waiting(n);
        for _ in 0..k {
            let w = r16(n, ACCIF + accif::LRBRXR);
            out.extend_from_slice(&w.to_le_bytes());
        }
        quiet = if k == 0 { quiet + 1_000 } else { 0 };
        run(n, 1_000);
    }
    out
}

/// GenIO `pin`'s level.
fn level(n: &TikuNode, pin: u32) -> bool {
    n.fab().d.pup.level(pin)
}

/// The stack's packets \[C:fw: 05.50's\]: its link's configuration, its sleep, its version query, a persistent key (the
/// address, made up here) and the warm reset.
const LINK: [u8; 10] = [0x06, 0x08, 0x00, 0x27, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65];
const SLEEP: [u8; 4] = [0x07, 0x02, 0x55, 0x00];
const VERSION_QUERY: [u8; 7] = [0x01, 0x00, 0xFC, 0x03, 0xF3, 0x21, 0x01];
const ADDRESS_KEY: [u8; 29] = [
    0x01, 0x00, 0xFC, 0x19, 0xC2, 0x02, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x03, 0x70, 0x00, 0x00, 0x01, 0x00, 0x04, 0x00,
    0x08, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88,
];
const WARM_RESET: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x02, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
/// The steps from the reset's release to a started module, and a little.
const BOOTED: u64 = BOOT_US * MS / 1_000 + MS;
/// The steps a sleeping module takes to wake, and a little.
const AWAKE: u64 = WAKE_US * MS / 1_000 + MS;
/// The steps from the warm reset's packet to the ready event: its pulse, the restart behind it, and a little.
const RESTART: u64 = (3 * BUSY_US + BOOT_US + READY_US) * MS / 1_000 + MS;
/// The steps the module stays awake behind a packet, and a little.
const STAYS: u64 = (ANSWER_US + STAYS_US) * MS / 1_000 + MS;
/// The module's ready event, padded.
const READY: [u8; 8] = [0x04, 0x0F, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00];

/// Both of the 6230's nodes fit the module on the schematics' lines, with its two sections optional.
#[test]
fn the_6230_s_boards_fit_the_module_on_its_lines() {
    for n in [node(), node_of(&RH12_0720)] {
        let bt = n.fab().d.bt.as_deref().expect("the module fitted");
        assert_eq!(
            bt.pins,
            BtPins {
                reset: 15,
                wake: 13,
                rts: 22,
                cts: 16,
                host_wake: 12,
            }
        );
        let optional: Vec<String> = n
            .sections()
            .iter()
            .filter(|d| d.optional)
            .map(|d| format!("{}", d.name))
            .collect();
        for s in ["bluecore2", "lport"] {
            assert!(optional.iter().any(|o| o.ends_with(s)), "{s} optional: {optional:?}");
        }
    }
}

/// The reset's release: CTS falls 5 ms later and the module's wake-up line rises, raising lines 2 and 3. The link's
/// configuration out through the transmit ring (its pointers in bytes, its interrupt as it empties) and back through
/// the receive ring (its interrupt per word), bytes 2 and 7 set; CTS busy 1 ms after the answer is taken, free 1 ms
/// later.
#[test]
fn the_link_s_first_packet_both_ways_through_the_port() {
    let mut n = node();
    set_up(&mut n);
    assert!(
        level(&n, 16) && !level(&n, 12),
        "in reset: CTS high, its wake-up line low"
    );
    w16(&mut n, PUP + pup::PSR1, 1 << 15);
    run(&mut n, BOOT_US * MS / 1_000 - 200);
    assert!(level(&n, 16));
    run(&mut n, 400);
    assert!(!level(&n, 16) && level(&n, 12), "booted");
    assert!(took(&mut n, LINE2) && took(&mut n, LINE3));
    send(&mut n, &LINK, 0);
    assert_eq!(r16(&mut n, ACCIF + accif::LRBTXCR), 0xA0, "five half-words written");
    run(&mut n, 5 * 400 + ANSWER_US * MS / 1_000 + 10 * 200 + 400);
    assert_eq!(r16(&mut n, ACCIF + accif::LRBTXCR), 0xAA, "all out");
    assert!(took(&mut n, TX));
    assert!(took(&mut n, RX));
    assert_eq!(r16(&mut n, ACCIF + accif::LRBRXCR), 0xA0, "five words in");
    let words: Vec<u16> = (0..5).map(|_| r16(&mut n, ACCIF + accif::LRBRXR)).collect();
    assert_eq!(words, [0x0806, 0x2720, 0x0001, 0x4400, 0x6590]);
    assert_eq!(r16(&mut n, ACCIF + accif::LRBRXCR), 0xAA);
    assert!(!level(&n, 16), "free while its answer goes");
    run(&mut n, MS + 200);
    assert!(level(&n, 16), "busy 1 ms after its answer is taken");
    assert!(took(&mut n, LINE2));
    run(&mut n, MS);
    assert!(!level(&n, 16), "free again");
    assert!(took(&mut n, LINE2));
}

/// The module's start through the port as 05.50's stack drives it, then its sleep and wake on the wake-up line: CTS and
/// its own wake-up line follow, each edge raising its GenIO line.
#[test]
fn the_start_then_sleep_and_wake_on_the_lines() {
    let mut n = node();
    set_up(&mut n);
    w16(&mut n, PUP + pup::PSR1, 1 << 15);
    run(&mut n, BOOTED);
    send(&mut n, &LINK, MS);
    assert_eq!(receive(&mut n).len(), LINK.len());
    run(&mut n, 2 * MS);
    send(&mut n, &SLEEP, MS);
    let mut got = receive(&mut n);
    run(&mut n, READY_US * MS / 1_000);
    got.extend(receive(&mut n));
    assert_eq!(
        got,
        [&[0x07, 0x02, 0xCC, 0x00][..], &READY].concat(),
        "the sleep's answer, then ready"
    );
    send(&mut n, &VERSION_QUERY, MS);
    let v = receive(&mut n);
    assert_eq!(
        (v[1], &v[8..12]),
        (0x0F, &[0x04, 0xFF, 10, 0xF3][..]),
        "its status, then it"
    );
    send(&mut n, &ADDRESS_KEY, MS);
    assert_eq!(receive(&mut n).len(), 28, "the key's GETRESP, more than the ring holds");
    send(&mut n, &WARM_RESET, RESTART);
    assert_eq!(receive(&mut n), READY, "ready again after the warm reset");
    let started = |n: &TikuNode| n.fab().d.bt.as_deref().is_some_and(|b| b.chip.started());
    assert!(started(&n));
    for s in [LINE2, LINE3] {
        let _ = took(&mut n, s);
    }
    // the wake-up line low: asleep a while behind the last packet
    w16(&mut n, PUP + pup::PCR1, 1 << 13);
    run(&mut n, 100);
    assert!(!level(&n, 16) && level(&n, 12), "awake yet");
    run(&mut n, STAYS);
    assert!(level(&n, 16) && !level(&n, 12), "asleep");
    assert!(took(&mut n, LINE2) && took(&mut n, LINE3));
    // high again: awake 5 ms later
    w16(&mut n, PUP + pup::PSR1, 1 << 13);
    run(&mut n, WAKE_US * MS / 1_000 - 200);
    assert!(level(&n, 16));
    run(&mut n, 400);
    assert!(!level(&n, 16) && level(&n, 12), "awake");
    assert!(took(&mut n, LINE2) && took(&mut n, LINE3));
}

/// A caller on the air's port wakes the sleeping module, whose wake-up line tells the phone; the packet waits for the
/// phone's RTS.
#[test]
fn a_caller_wakes_the_module_and_waits_for_rts() {
    let mut n = node();
    let mut ports = Vec::new();
    n.host_ports(&mut ports);
    let names: Vec<_> = ports.iter().map(|p| p.name).collect();
    assert_eq!(names, ["fbus", "ir", "bt"]);
    set_up(&mut n);
    w16(&mut n, PUP + pup::PSR1, 1 << 15);
    run(&mut n, BOOTED);
    // the address's words, a byte of each unused
    let mut key = ADDRESS_KEY;
    (key[22], key[26]) = (0, 0);
    for (p, wait) in [
        (&LINK[..], 3 * MS),
        (&SLEEP, READY_US * MS / 1_000 + MS),
        (&key, 3 * MS),
        (&WARM_RESET, RESTART),
        // Write Scan Enable: both scans
        (&[0x01, 0x1A, 0x0C, 0x01, 0x03], 3 * MS),
    ] {
        send(&mut n, p, MS);
        receive(&mut n);
        run(&mut n, wait);
        receive(&mut n);
    }
    // RTS high, the wake-up line low
    w16(&mut n, PUP + pup::PSR2, 1 << 6);
    w16(&mut n, PUP + pup::PCR1, 1 << 13);
    run(&mut n, STAYS);
    assert!(level(&n, 16) && !level(&n, 12), "asleep");
    let page = Frame {
        to: [0x33, 0x44, 0x11, 0x55, 0x77, 0x88],
        from: [9; 6],
        body: Body::Page {
            class: [0x04, 0x01, 0x02],
            version: [1, 0, 0, 0, 0],
            features: [0; 8],
        },
    };
    let bytes = page.write();
    assert_eq!(n.port_send(2, &bytes), bytes.len());
    // as the runner has it after a port's bytes
    n.end_quiet(false);
    run(&mut n, AWAKE);
    assert!(!level(&n, 16) && level(&n, 12), "awake");
    assert_eq!((n.port_pending(2), waiting(&mut n)), (0, 0));
    w16(&mut n, PUP + pup::PCR2, 1 << 6);
    assert_eq!(receive(&mut n)[..3], [0x04, 0x04, 10], "Connection Request");
}

/// SDMA's request 3 moves the receive ring's words into the memory while three wait: of the link's five, three, the last
/// two left for the driver's timeout.
#[test]
fn request_3_moves_words_and_leaves_the_last_two() {
    let mut n = node();
    set_up(&mut n);
    w16(&mut n, PUP + pup::PSR1, 1 << 15);
    run(&mut n, BOOTED);
    let sdram = {
        let f = n.fab();
        f.view
            .regions()
            .iter()
            .find(|r| r.backing.is_some_and(|b| b.store == f.ids.sdram))
            .unwrap()
            .base
    };
    let dst = sdram + 0x1000;
    {
        let f = n.fab_mut();
        f.d.brain.out[Row::Drsr as usize] = 3;
        let s = &mut f.d.sdma;
        s.set_word(0, reg::SRCP, ACCIF + accif::LRBRXR);
        s.set_word(0, reg::SRCS, 16);
        s.set_word(0, reg::DSTP, dst);
        s.set_word(0, reg::DSTI, 2);
        s.set_word(0, reg::DSTS, 16);
        s.set_word(0, reg::COUNT, 9);
        s.set_word(0, reg::COMMAND, START);
    }
    send(&mut n, &LINK, 5 * 400 + ANSWER_US * MS / 1_000 + 10 * 200 + 400);
    assert_eq!(r16(&mut n, ACCIF + accif::LRBRXCR), 0xA6, "two words left");
    assert_eq!(n.fab().d.sdma.word(0, reg::COUNT), 6);
    let f = n.fab();
    let at = (dst - sdram) as usize;
    assert_eq!(
        &f.stores.bytes(f.ids.sdram)[at..at + 8],
        &[0x06, 0x08, 0x20, 0x27, 0x01, 0x00, 0x00, 0x00]
    );
}

// --- the sections ----------------------------------------------------------------------------------------------------

/// The node's sections as a state registry's source, `map` choosing which of the node's are in it.
struct Source<'a> {
    node: &'a mut TikuNode,
    map: Vec<usize>,
}

impl SectionSource for Source<'_> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        self.node.visit_section(self.map[index], v);
    }
}

/// A registry of `n`'s sections that `keep` takes, and the node's indexes of them.
fn registry(n: &TikuNode, keep: impl Fn(&str) -> bool) -> (Registry, Vec<usize>) {
    let mut r = Registry::new();
    let mut map = Vec::new();
    for (i, d) in n.sections().iter().enumerate() {
        let name = format!("{}", d.name);
        if !keep(&name) {
            continue;
        }
        if d.optional {
            r.register_optional(&name, d.version).unwrap();
        } else {
            r.register(&name, d.version).unwrap();
        }
        map.push(i);
    }
    (r, map)
}

/// A snapshot without the two sections (taken before the module was modelled) restores with the module and the port at
/// their reset; one with them refuses to load where the machine has no model for them, saying so.
#[test]
fn its_sections_may_be_absent_and_a_machine_without_them_refuses_them_plainly() {
    let is_bt = |s: &str| s.ends_with("bluecore2") || s.ends_with("lport");
    let mut a = node();
    set_up(&mut a);
    w16(&mut a, PUP + pup::PSR1, 1 << 15);
    run(&mut a, BOOTED);
    send(&mut a, &LINK, MS);
    let (without, map) = registry(&a, |s| !is_bt(s));
    let bytes = without.save(&mut Source { node: &mut a, map }).unwrap();
    let mut b = node();
    let (full, map) = registry(&b, |_| true);
    full.load(&mut Source { node: &mut b, map }, &bytes).unwrap();
    let fresh = node();
    assert_eq!(b.fab().d.bt, fresh.fab().d.bt);
    let (full_a, map) = registry(&a, |_| true);
    let bytes = full_a.save(&mut Source { node: &mut a, map }).unwrap();
    let mut c = node();
    let (older, map) = registry(&c, |s| !is_bt(s));
    let e = older.load(&mut Source { node: &mut c, map }, &bytes).unwrap_err();
    assert!(e.why.contains("this machine has no model for"), "{}", e.why);
}
