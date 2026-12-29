// SPDX-License-Identifier: MPL-2.0

//! The inter-processor UART at the node (`ngfxe_node_upp::xbus`), on a registered board given its lines, driven
//! register for register as the 9500's modem software drives it (`xbus_drv.c`, V 4.55.01): what the node tells its
//! links, a message out and one in through BRAIN's channels, the two lines' interrupts, its state carried in the middle
//! of a message, and a board without it.

mod support;

use ngfxe_desc::{LinkKind, NetRole};
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_core::{AgentId, LinkItem, Node, PortId, StepNode as _};
use ngfxe_ip_upp::accif::wired::LRB_ON;
use ngfxe_ip_upp::accif::{self, LBRSR, LRBCSR, LRBRXR, LRBTXR, LSCR, LSSR};
use ngfxe_ip_upp::{brain, pup, uif};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::{BoardFacts, XbusPins};
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::line;
use ngfxe_node_upp::xbus::port;
use ngfxe_part_wireless::air;
use ngfxe_part_wireless::outputs::{Channel, Output, SILENT};
use support::radio::{MONO, STEREO, tune_to};
use support::{carry, facts, lay, node, node_from, ram, reset_cpu, sections_of, tone, words};

const BOARD: &str = "rh20-0901";
const ENTRY: u32 = 0x0100_0100;
/// The processor's pc for its accesses.
const PC: u32 = 0x0100_0100;
/// Master ticks a machine tick.
const TPS: u32 = 90;
/// Machine ticks of a byte at the driver's divisor for 26 MHz, `0xA001`.
const BYTE: u32 = 260;
/// The driver's control words: channel 0 sends bytes, channel 1 receives halfwords (`0x011A1A24`).
const SEND: u32 = 0x0159;
const RECEIVE: u32 = 0x0195;

/// A registered board's facts with the four lines on the pins the driver uses.
fn wired() -> BoardFacts {
    BoardFacts {
        xbus: Some(XbusPins {
            rts: 21,
            cts: 18,
            wake_out: (1, 1),
            wake_in: (1, 3),
            purx: true,
            voice: false,
        }),
        ..facts(BOARD)
    }
}

fn wr(n: &mut UppNode, width: u8, addr: u32, v: u32) {
    n.fab_mut().write(By::Cpu(PC), width, addr, v);
}

/// What the node sends since the last call.
fn sends(n: &mut UppNode) -> Vec<(PortId, LinkItem)> {
    let mut out = Vec::new();
    n.take_sends(&mut out);
    out
}

/// The port's set-up at 1 Mbit/s (`0x011B098E`), without its pins.
fn set_up(n: &mut UppNode) {
    let at = |off| accif::BASE + off;
    wr(n, 2, at(LSSR), 0x0004);
    wr(n, 2, at(LSSR), 0x0002);
    wr(n, 2, at(LSCR), 0x0001);
    wr(n, 2, at(LRBCSR), u32::from(LRB_ON));
    wr(n, 2, at(LBRSR), 0xA001);
    wr(n, 2, at(LSCR), 0x0004);
}

/// Channel `ch` from or to the port, `units` of them at `buffer`.
fn dma(n: &mut UppNode, ch: usize, io: u32, buffer: u32, units: u32, control: u32) {
    let [ctl, size, ior, ramr] = [
        [brain::CH0CTLR, brain::CH0SIZER, brain::CH0IOR, brain::CH0RAMR],
        [brain::CH1CTLR, brain::CH1SIZER, brain::CH1IOR, brain::CH1RAMR],
    ][ch]
        .map(|off| brain::BASE + off);
    wr(n, 4, ior, accif::BASE + io);
    wr(n, 4, ramr, buffer);
    wr(n, 2, size, units);
    wr(n, 2, ctl, control);
}

/// A buffer in the PDRAM.
fn buffer(n: &UppNode) -> u32 {
    n.fab().pdram_base() + 0x6000
}

/// CTSI's pending interrupts of group `g`.
fn pending(n: &UppNode, g: usize) -> u16 {
    n.fab().devs().ctsi().pending_of(g)
}

/// The first call tells the links every line's idle level and that the port receives nothing yet; then each change
/// once: the port's set-up, the request to send, the wake line's pulse.
#[test]
fn the_links_hear_each_change_once() {
    let mut n = node_from(&wired(), &UppOptions::default(), ENTRY);
    let level = |p, l| (p, LinkItem::Level(l));
    let time = |t| (port::DATA, LinkItem::CharTime(t));
    assert_eq!(
        sends(&mut n),
        [
            level(port::RTS, true),
            level(port::WAKE_OUT, true),
            time(0),
            level(port::PURX, true),
            (line::LEFT, LinkItem::Word(0)),
            (line::RIGHT, LinkItem::Word(0)),
        ]
    );
    assert_eq!(sends(&mut n), []);

    set_up(&mut n);
    assert_eq!(sends(&mut n), [time(BYTE * TPS)]);

    // GenIO 21 low, then an output: low before it is driven, as the driver's own set-up has it (`0x011B08E8`)
    wr(&mut n, 2, pup::BASE + pup::PCR2, 1 << 5);
    assert_eq!(sends(&mut n), [], "an input's latch drives nothing");
    wr(&mut n, 2, pup::BASE + pup::DCR2, 1 << 5);
    assert_eq!(sends(&mut n), [level(port::RTS, false)]);
    wr(&mut n, 2, pup::BASE + pup::PSR2, 1 << 5);
    assert_eq!(sends(&mut n), [level(port::RTS, true)]);

    // the wake line: pulled up until its pull-up is off or the chip drives it
    wr(&mut n, 2, uif::BASE + uif::P1PUCR, 0x0200);
    assert_eq!(sends(&mut n), [level(port::WAKE_OUT, false)]);
    wr(&mut n, 2, uif::BASE + uif::P1PUCR, 0x0002);
    assert_eq!(sends(&mut n), [level(port::WAKE_OUT, true)]);
    wr(&mut n, 2, uif::BASE + uif::P1DDR, 0x0802);
    assert_eq!(sends(&mut n), [level(port::WAKE_OUT, false)]);

    // the wake pulse (`0x011B0924`); the port's set and clear bytes are written together, as the driver writes them
    wr(&mut n, 2, uif::BASE + uif::P1DR, 0x0002);
    assert_eq!(sends(&mut n), [level(port::WAKE_OUT, true)]);
    wr(&mut n, 2, uif::BASE + uif::P1DR, 0x0000);
    assert_eq!(sends(&mut n), [level(port::WAKE_OUT, false)]);
}

/// What the FM receiver's two outputs carry is told at each change of its registers: a station's two channels, both the
/// same where the phone or the station gives mono, nothing while it is muted, between stations or without its supply. A
/// loaded node tells it again.
#[test]
fn the_receiver_s_outputs_are_told_at_each_change() {
    let told = |n: &mut UppNode| -> Vec<u16> {
        let words = sends(n).into_iter().filter_map(|(p, i)| match i {
            LinkItem::Word(w) if p == line::LEFT || p == line::RIGHT => Some(w as u16),
            _ => None,
        });
        words.collect()
    };
    let of = |station, channel| Output { station, channel }.word();
    let mut n = node_from(&wired(), &UppOptions::default(), ENTRY);
    assert_eq!(told(&mut n), [SILENT; 2]);
    tune_to(&mut n, 87_500, 0, STEREO);
    assert_eq!(told(&mut n), [of(0, Channel::Left), of(0, Channel::Right)]);
    assert!(told(&mut n).is_empty(), "it told all of it");

    let mut twin = node_from(&wired(), &UppOptions::default(), ENTRY);
    assert_eq!(told(&mut twin), [SILENT; 2]);
    for load in ["another state", "the same state again"] {
        carry(&mut n, &mut twin);
        assert_eq!(told(&mut twin), [of(0, Channel::Left), of(0, Channel::Right)], "{load}");
    }

    for (khz, first, third, want) in [
        (87_500, 0, MONO, [of(0, Channel::Mono); 2]),
        (91_500, 0, STEREO, [of(1, Channel::Mono); 2]),
        (90_000, 0, STEREO, [SILENT; 2]),
        (100_100, 0, STEREO, [of(3, Channel::Left), of(3, Channel::Right)]),
        (100_100, air::MUTE, STEREO, [SILENT; 2]),
        (100_100, 0, MONO, [of(3, Channel::Mono); 2]),
    ] {
        tune_to(&mut n, khz, first, third);
        assert_eq!(told(&mut n), want, "{khz} kHz, {first:02X}, {third:02X}");
    }
    for (off, want) in [(true, SILENT), (false, of(3, Channel::Mono))] {
        n.fab_mut().devs_mut().uem_mut().purx_asserted = off;
        assert_eq!(told(&mut n), [want; 2], "its supply off: {off}");
    }
    assert_eq!(
        ["VAFL", "VAFR", "VAFM"].map(|pin| line::port_of(LinkKind::Net(NetRole::Signal), true, pin)),
        [Some(line::LEFT), Some(line::RIGHT), None]
    );
}

/// The bytes among `s`, each with its time on the line.
fn bytes(s: &[(PortId, LinkItem)]) -> Vec<(u16, u32)> {
    s.iter()
        .filter_map(|&(p, i)| match i {
            LinkItem::Char { data, ticks, flags: 0 } if p == port::DATA => Some((data, ticks)),
            _ => None,
        })
        .collect()
}

/// A message as the driver sends it: channel 0 for all but the first byte, then that byte by hand; they leave in
/// order, a byte-time apart, and the channel ends. A copy made in its middle sends the same rest.
#[test]
fn a_message_goes_out_through_the_dma() {
    let mut n = node_from(&wired(), &UppOptions::default(), ENTRY);
    set_up(&mut n);
    let at = buffer(&n);
    lay(&mut n, at, &[0x28, 0x00, 0x04, 0x6C, 1, 2, 3, 4]);
    dma(&mut n, 0, LRBTXR, at + 1, 7, SEND);
    tone::run(&mut n, 4);
    assert_eq!(bytes(&sends(&mut n)), [], "the channel waits for the first byte");
    wr(&mut n, 2, accif::BASE + LRBTXR, 0x2800);

    let run = |n: &mut UppNode, count: usize| {
        let mut line = Vec::new();
        for _ in 0..count {
            tone::run(n, u64::from(BYTE));
            line.extend(bytes(&sends(n)));
        }
        line
    };
    let t = BYTE * TPS;
    assert_eq!(run(&mut n, 3), [(0x28, t), (0x00, t), (0x04, t)]);
    let mut twin = node_from(&wired(), &UppOptions::default(), ENTRY);
    carry(&mut n, &mut twin);
    for n in [&mut n, &mut twin] {
        assert_eq!(run(n, 8), [(0x6C, t), (1, t), (2, t), (3, t), (4, t)]);
        let moved = n.fab_mut().read(By::Cpu(PC), 2, brain::BASE + brain::CH0COUNTR);
        assert_eq!(moved, 7);
    }
    assert!(
        sections_of(&mut n) == sections_of(&mut twin),
        "the twin went on as the node did"
    );
}

/// Whether the telephone is on is what the modem's software told last in a message that left ([`Panel::telephone`]).
/// Not known: as the node is made, by a message that is still on its way, after a reset, without the port. A copy made
/// in the middle of a message learns it with the rest.
///
/// [`Panel::telephone`]: ngfxe_emu_core::surface::Panel::telephone
#[test]
fn the_modem_tells_whether_its_telephone_is_on() {
    let mut n = node_from(&wired(), &UppOptions::default(), ENTRY);
    assert_eq!(n.panel().telephone, None);
    set_up(&mut n);
    let at = buffer(&n);
    // the state 1, a working telephone, as the 9500's software tells it
    let told = [
        0x28, 0x00, 0x0C, 0x36, 0, 0, 0, 0x15, 6, 0, 0x4A, 0x2F, 0, 0xC0, 0x01, 0x04,
    ];
    lay(&mut n, at, &told);
    dma(&mut n, 0, LRBTXR, at + 1, 15, SEND);
    wr(&mut n, 2, accif::BASE + LRBTXR, 0x2800);
    let run = |n: &mut UppNode, count: usize| {
        (0..count)
            .map(|_| {
                tone::run(n, u64::from(BYTE));
                bytes(&sends(n)).len()
            })
            .sum::<usize>()
    };
    assert_eq!(run(&mut n, 14), 14);
    assert_eq!(n.panel().telephone, None, "not told yet");
    let mut twin = node_from(&wired(), &UppOptions::default(), ENTRY);
    carry(&mut n, &mut twin);
    for n in [&mut n, &mut twin] {
        assert_eq!(run(n, 4), 2);
        assert_eq!(n.panel().telephone, Some(true));
    }
    wr(&mut n, 2, 0x0601_0000, 4); // CTSIARR
    n.sw_reset().expect("the reset path latched a reset");
    assert_eq!(n.panel().telephone, None);
    assert_eq!(node(BOARD, ENTRY).panel().telephone, None);
}

/// A batch of steps ends at the step that sent, so each character leaves at its own time and none takes another's
/// place.
#[test]
fn a_batch_ends_at_a_send() {
    let mut n = node_from(&wired(), &UppOptions::default(), ENTRY);
    let spin = buffer(&n);
    lay(&mut n, spin, &words(&[0xEAFF_FFFE])); // b .
    reset_cpu(&mut n, spin);
    set_up(&mut n);
    let _ = sends(&mut n);
    for b in [0x11, 0x22, 0x33] {
        wr(&mut n, 2, accif::BASE + LRBTXR, b << 8);
    }
    let steps = |n: &UppNode| n.fab().ctx().steps;
    let end = steps(&n) + 4 * u64::from(BYTE);
    let mut line = Vec::new();
    while steps(&n) < end {
        assert_ne!(n.run_plain(AgentId(0), end, &[]).steps, 0, "a loop's steps are plain");
        let at = steps(&n);
        line.extend(bytes(&sends(&mut n)).into_iter().map(|(b, _)| (b, at)));
    }
    let first = line[0].1;
    let byte = u64::from(BYTE);
    assert_eq!(line, [(0x11, first), (0x22, first + byte), (0x33, first + 2 * byte)]);
}

/// A message's header as the links hand it over: channel 1 moves its two words. A damaged character is dropped.
#[test]
fn a_message_comes_in_through_the_dma() {
    let mut n = node_from(&wired(), &UppOptions::default(), ENTRY);
    set_up(&mut n);
    let at = buffer(&n);
    lay(&mut n, at, &[0xEE; 6]);
    dma(&mut n, 1, LRBRXR, at, 2, RECEIVE);
    let t = BYTE * TPS;
    n.deliver(
        port::DATA,
        LinkItem::Char {
            data: 0x55,
            ticks: t,
            flags: 1,
        },
    );
    for b in [0x10, 0x00, 0x00, 0x70] {
        n.deliver(port::DATA, LinkItem::char(b, t));
        tone::run(&mut n, u64::from(BYTE));
    }
    assert_eq!(ram(&n, at, 6), [0x10, 0x00, 0x00, 0x70, 0xEE, 0xEE]);
    assert_eq!(pending(&n, 3) & 1 << 3, 0);
}

/// The far end's request at the clear-to-send pin raises GenIO interrupt line 3 at either edge, and its wake pulse
/// latches as a rise; both lines read high until it says otherwise.
#[test]
fn the_far_ends_lines_interrupt() {
    /// GenIO interrupt line 3's bit in CTSI's group 3, the keypad's in group 2.
    const LINE3: u16 = 1 << 3;
    const KEYPAD: u16 = 1 << 2;
    let mut n = node_from(&wired(), &UppOptions::default(), ENTRY);
    // line 3 on pin 18 (its slot 6), either edge
    wr(&mut n, 2, pup::BASE + pup::PISR1, 6 << 12);
    wr(&mut n, 2, pup::BASE + pup::ESR, u32::from(pup::MODE_EDGES) << 2);
    // port 1's line 3: its rise, unmasked
    wr(&mut n, 2, uif::BASE + uif::P1IER, 0x0008);
    wr(&mut n, 2, uif::BASE + uif::P1IMR, 0x0008);
    let cts = |n: &UppNode| n.fab().devs().pup().level(18);
    assert!(cts(&n), "not ready");
    n.deliver(port::CTS, LinkItem::Level(true));
    assert_eq!(pending(&n, 3) & LINE3, 0, "no change, no interrupt");
    n.deliver(port::CTS, LinkItem::Level(false));
    assert!(!cts(&n));
    assert_eq!(pending(&n, 3) & LINE3, LINE3);

    assert_eq!(pending(&n, 2) & KEYPAD, 0);
    n.deliver(port::WAKE_IN, LinkItem::Level(false));
    assert_eq!(pending(&n, 2) & KEYPAD, 0, "the fall");
    n.deliver(port::WAKE_IN, LinkItem::Level(true));
    assert_eq!(pending(&n, 2) & KEYPAD, KEYPAD, "the rise");
}

/// A board that wires no such port tells the links nothing, takes nothing from them and has neither section.
#[test]
fn a_board_without_it_is_silent() {
    let mut n = node(BOARD, ENTRY);
    set_up(&mut n);
    wr(&mut n, 2, accif::BASE + LRBTXR, 0x2800);
    let before = sections_of(&mut n);
    n.deliver(port::DATA, LinkItem::char(0x55, 1));
    n.deliver(port::CTS, LinkItem::Level(false));
    tone::run(&mut n, 1);
    assert_eq!(sends(&mut n), []);
    let names = |s: &[(String, Vec<u8>)]| s.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    assert!(
        names(&before)
            .iter()
            .all(|n| !n.ends_with("xbus") && !n.ends_with("lport"))
    );
    let mut wired = node_from(&wired(), &UppOptions::default(), ENTRY);
    let more: Vec<String> = names(&sections_of(&mut wired))
        .into_iter()
        .filter(|n| !names(&before).contains(n))
        .collect();
    assert_eq!(more, ["upp.uif.lines", "upp.accif.lport", "upp.xbus"]);
}
