// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth chip on the node, reached as the 9500's driver reaches it \[C:fw: 05.22's `Bc02_uart1.pdd` and
//! `H4PlusHci.dll`\]: its reset and its wake-up line on two GPIO lines, its packets on UART1 with RTS and CTS, the
//! line it wakes the MPU by on an MPUIO line, its air a host port.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_core::{Node as _, NodeRun as _, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::clocks::{self, enable};
use ngfxe_ip_omap::omap1::{gpio, uart};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::fabric::Fab;
use ngfxe_node_omap1::{BT_PORT, Omap1Node, SDRAM_BASE};
use ngfxe_part_wireless::bc213143a::STAYS_US;
use ngfxe_part_wireless::bluecore2::{ANSWER_US, BOOT_US, BUSY_US, READY_US, WAKE_US};
use support::{BLUETOOTH_LINES, bluetooth_node_of, bytes, later_parts, load_from_before, ms, node_of};

const CODE: u32 = SDRAM_BASE + 0x8000;
const RELEASE: u16 = 1 << BLUETOOTH_LINES[0];
const WAKE: u16 = 1 << BLUETOOTH_LINES[1];
/// The driver's first rate, 37,500 baud: 12 MHz by 20.
const DIVISOR: u8 = 20;
/// A character at that rate, in microseconds, rounded up.
const CHAR_US: u64 = 267;

/// The driver's packet of type 6, as the 9500's sends it, and as the 7710's does \[C:run\].
const LINK: [u8; 12] = [0x06, 0x0A, 0x00, 0x3B, 0x03, 0x00, 0x00, 0x4C, 0xE0, 0x2E, 0xFF, 0xFF];
const LINK_SHORT: [u8; 10] = [0x06, 0x08, 0x00, 0x3B, 0x03, 0x00, 0x00, 0x4C, 0xE0, 0x2E];
/// Its packet of type 7.
const SLEEP: [u8; 4] = [0x07, 0x02, 0x55, 0x00];
/// The chip is ready: a Command Status for opcode 0, padded.
const READY: [u8; 8] = [0x04, 0x0F, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00];
/// A warm reset, BCCMD variable `0x4002` in a vendor command.
const WARM_RESET: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x02, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];

/// A start whose MPU stays in a loop.
fn idle() -> Start {
    Start {
        pieces: vec![(CODE, bytes(&[0xEAFF_FFFE]))], // B to itself
        entry: CODE,
        ..Start::default()
    }
}

/// The board's node, its MPU in a loop, UART1 at the driver's first rate, the two lines outputs and low.
fn node() -> Omap1Node {
    let mut n = bluetooth_node_of(idle(), 1, BLUETOOTH_LINES).unwrap();
    put16(&mut n, clocks::CLKM_BASE + clocks::IDLECT2, enable::XORPCK);
    for (off, v) in [
        (uart::LCR, 0x83),
        (uart::RHR, DIVISOR),
        (uart::LCR, 0x03),
        (uart::IIR, 0x07),
        (uart::MCR, uart::MCR_RTS),
        (uart::MDR1, 0),
    ] {
        put(&mut n, off, v);
    }
    put16(&mut n, gpio::BASE + gpio::PIN_CONTROL, !0);
    lines(&mut n, 0);
    put16(&mut n, gpio::BASE + gpio::DIRECTION, !(RELEASE | WAKE));
    n
}

/// Runs `n` for `us` microseconds.
fn wait(n: &mut Omap1Node, us: u64) {
    let end = Time(n.now().0 + ms(1).0 * us / 1000);
    while n.now() < end {
        let exit = n.run_to(end);
        assert!(matches!(exit, RunExit::Limit | RunExit::Yield), "{exit:?}");
    }
}

/// The bus as an instruction of the MPU that ends now has it.
fn bus(n: &mut Omap1Node) -> &mut Fab {
    let now = n.now();
    n.fab_mut().instruction_ends(|| now);
    n.fab_mut()
}

fn put16(n: &mut Omap1Node, pa: u32, v: u16) {
    let _ = bus(n).write16(pa, v, &Origin::default());
    wait(n, 1);
}

fn put(n: &mut Omap1Node, off: u32, v: u8) {
    let _ = bus(n).write8(uart::BASES[0] + off, v, &Origin::default());
    wait(n, 1);
}

fn get(n: &mut Omap1Node, off: u32) -> u8 {
    bus(n).read8(uart::BASES[0] + off, &Origin::default()).value as u8
}

fn lines(n: &mut Omap1Node, high: u16) {
    put16(n, gpio::BASE + gpio::DATA_OUTPUT, high);
}

/// The chip's two lines as the MPU sees them: its CTS (low: send), its wake-up line.
fn chip_lines(n: &mut Omap1Node) -> (bool, bool) {
    let sends = get(n, uart::MSR) & 0x10 != 0;
    (sends, n.fab().d.mpuio.input >> BLUETOOTH_LINES[2] & 1 != 0)
}

/// A packet to the chip, all of it sent.
fn tell(n: &mut Omap1Node, p: &[u8]) {
    for &b in p {
        put(n, uart::RHR, b);
    }
    wait(n, p.len() as u64 * CHAR_US);
}

/// What the receive FIFO holds.
fn read(n: &mut Omap1Node) -> Vec<u8> {
    let mut out = Vec::new();
    while get(n, uart::LSR) & 1 != 0 {
        out.push(get(n, uart::RHR));
    }
    wait(n, 1);
    out
}

/// The chip's answer to `p`, of as many bytes.
fn ask(n: &mut Omap1Node, p: &[u8]) -> Vec<u8> {
    tell(n, p);
    wait(n, ANSWER_US + (p.len() as u64 + 1) * CHAR_US);
    let answer = read(n);
    // the busy pulse of its CTS behind it
    wait(n, 3 * BUSY_US);
    answer
}

/// The chip out of its reset and started by its driver's steps, warm reset included.
fn start(n: &mut Omap1Node) {
    lines(n, RELEASE | WAKE);
    wait(n, BOOT_US);
    ask(n, &LINK);
    ask(n, &SLEEP);
    wait(n, READY_US + 9 * CHAR_US);
    assert_eq!(read(n), READY);
    wait(n, 3 * BUSY_US);
    tell(n, &WARM_RESET);
    wait(n, 4 * BUSY_US + BOOT_US + READY_US + 9 * CHAR_US);
    assert_eq!(read(n), READY);
    wait(n, 3 * BUSY_US);
}

/// Held, the chip says "don't send" and nothing answers; released, it boots and answers both phones' first packet, no
/// sooner than the characters take.
#[test]
fn the_chip_answers_once_its_reset_is_released() {
    for link in [&LINK[..], &LINK_SHORT[..]] {
        let mut n = node();
        assert_eq!(chip_lines(&mut n), (false, false));
        lines(&mut n, RELEASE | WAKE);
        wait(&mut n, BOOT_US);
        assert_eq!(chip_lines(&mut n), (true, true));

        let mut answer = link.to_vec();
        answer[2] = 0x20;
        tell(&mut n, link);
        wait(&mut n, ANSWER_US);
        assert!(read(&mut n).is_empty(), "before a character's time");
        wait(&mut n, (link.len() as u64 + 1) * CHAR_US);
        assert_eq!(read(&mut n), answer);

        lines(&mut n, WAKE);
        assert_eq!(chip_lines(&mut n), (false, false), "held again");
    }
}

/// With the MPU's RTS high the chip keeps its packet.
#[test]
fn the_chip_waits_for_the_mpu_s_rts() {
    let mut n = node();
    lines(&mut n, RELEASE | WAKE);
    wait(&mut n, BOOT_US);
    put(&mut n, uart::MCR, 0);
    assert!(ask(&mut n, &LINK).is_empty(), "no RTS");
    put(&mut n, uart::MCR, uart::MCR_RTS);
    wait(&mut n, ANSWER_US + 13 * CHAR_US);
    assert_eq!(read(&mut n).len(), LINK.len());
}

/// Started, the chip sleeps with the MPU's line low, a while after its last packet, and wakes with the line.
#[test]
fn it_sleeps_and_wakes_on_the_board_s_lines() {
    let mut n = node();
    start(&mut n);
    assert_eq!(chip_lines(&mut n), (true, true));
    lines(&mut n, RELEASE);
    wait(&mut n, BUSY_US);
    assert_eq!(chip_lines(&mut n), (true, true), "awake for its packet to be read");
    wait(&mut n, STAYS_US);
    assert_eq!(chip_lines(&mut n), (false, false), "asleep");
    lines(&mut n, RELEASE | WAKE);
    assert_eq!(chip_lines(&mut n), (false, false), "not awake yet");
    wait(&mut n, WAKE_US);
    assert_eq!(chip_lines(&mut n), (true, true));
}

/// The chip's air is a host port, dead until the phone has switched its Bluetooth on; a board without the chip has none.
#[test]
fn its_air_is_a_host_port() {
    let ports = |n: &Omap1Node| {
        let mut out = Vec::new();
        n.host_ports(&mut out);
        out.iter().map(|p| p.name).collect::<Vec<_>>()
    };
    let mut n = node();
    assert_eq!(ports(&n), [BT_PORT]);
    start(&mut n);
    assert!(!n.port_live(0));
    assert_eq!(n.port_pending(0), 0);
    assert!(ports(&node_of(idle())).is_empty());
}

/// A snapshot from before the chip had a model loads with it held in its reset, whatever it did until then; from there
/// it starts as in a new phone.
#[test]
fn a_snapshot_from_before_the_chip_loads_with_it_in_its_reset() {
    let mut n = node();
    lines(&mut n, RELEASE | WAKE);
    wait(&mut n, BOOT_US);
    for b in LINK {
        put(&mut n, uart::RHR, b);
    }
    wait(&mut n, LINK.len() as u64 * CHAR_US / 2);
    let mut new = bluetooth_node_of(idle(), 1, BLUETOOTH_LINES).unwrap();
    let want = later_parts(&mut new);
    assert_ne!(later_parts(&mut n), want);
    load_from_before(&mut n, &mut new);
    assert_eq!(later_parts(&mut n), want);
}

/// A node saved in the middle of a packet each way goes on as the one it was saved from.
#[test]
fn a_packet_under_way_is_saved() {
    let saved = |n: &mut Omap1Node| -> Vec<(String, Vec<u8>)> {
        let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
        let one = |(i, name)| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            (name, w.finish().unwrap())
        };
        names.into_iter().enumerate().map(one).collect()
    };
    let half = LINK.len() as u64 * CHAR_US / 2;
    for after in [0, LINK.len() as u64 * CHAR_US + ANSWER_US] {
        let mut a = node();
        lines(&mut a, RELEASE | WAKE);
        wait(&mut a, BOOT_US);
        for b in LINK {
            put(&mut a, uart::RHR, b);
        }
        wait(&mut a, after + half);
        let mut b = node();
        for (i, (name, data)) in saved(&mut a).into_iter().enumerate() {
            let mut r = Loader::new(&name, &data);
            b.visit_section(i, &mut r);
            assert_eq!((r.remaining(), r.into_error()), (0, None), "{name}");
        }
        b.loaded();
        for n in [&mut a, &mut b] {
            wait(n, ANSWER_US + 25 * CHAR_US);
            assert_eq!(read(n).len(), LINK.len());
        }
        for ((name, a), (_, b)) in saved(&mut a).into_iter().zip(saved(&mut b)) {
            assert!(a == b, "{name} differs");
        }
    }
}

#[test]
fn a_board_the_node_can_t_join_is_refused() {
    let [reset, wake, host_wake] = BLUETOOTH_LINES;
    for (uart, lines, why) in [
        (3, BLUETOOTH_LINES, "not on UART1"),
        (1, [16, wake, host_wake], "no line 16"),
        (1, [reset, 17, host_wake], "no line 17"),
        (1, [reset, wake, 18], "no line 18"),
    ] {
        let refused = bluetooth_node_of(Start::default(), uart, lines).err().unwrap();
        assert!(refused.to_string().contains(why), "{refused}");
    }
}
