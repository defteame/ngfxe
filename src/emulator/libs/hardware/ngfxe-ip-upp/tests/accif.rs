// SPDX-License-Identifier: MPL-2.0

//! ACCIF against the recorded values: the F-UART, the IrDA handshake and data path, and the state round trips.
//!
//! The fabric stands in for the CTSI: it records the ACCIF's five sources and reads group 1 (the FIQ group) from them
//! by the CTSI's routing (`GROUP1`). The CTSI's tests hold `test_fiq_routing`'s mask and poll half; its ACCIF half is
//! here.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::AccessAttrs;
use ngfxe_ip_upp::accif::{self, Accif, AccifConfig};
use ngfxe_ip_upp::fixture;
use support::bench;

const IR_BT: u64 = 27080;

/// The CTSI's routing of the ACCIF's sources into group 1: `(net, bit)`.
const GROUP1: [(u16, u16); 5] = [
    (0x17, 0x0001),
    (0x16, 0x0002),
    (0x15, 0x0004),
    (0x14, 0x0008),
    (0x0F, 0x0100),
];

struct T {
    f: Bench,
    acc: Accif,
}

fn new_accif() -> Accif {
    Accif::new(&AccifConfig {
        machine_hz: 26_000_000,
        uart_hz: 26_000_000,
        nets: fixture::wiring::ACCIF_NETS,
    })
}

fn setup() -> T {
    let mut f = bench("accif");
    f.cx.now = 1000;
    T { f, acc: new_accif() }
}

impl T {
    fn grp1(&self) -> u16 {
        GROUP1
            .iter()
            .filter(|(n, _)| self.f.fab.is_pending(*n))
            .fold(0, |a, (_, b)| a | b)
    }
    /// `g_ctsi.pending[1] = 0`: the handler acks every group 1 source.
    fn ack_grp1(&mut self) {
        for (n, _) in GROUP1 {
            self.f.fab.ack(n);
        }
    }
    fn rd(&mut self, off: u32) -> u32 {
        self.f.rd16(&mut self.acc, off)
    }
    fn wr(&mut self, off: u32, v: u32) {
        self.f.wr16(&mut self.acc, off, v);
    }
    fn dma_wr(&mut self, off: u32, v: u32) {
        self.f.attrs = AccessAttrs::DMA;
        self.f.wr16(&mut self.acc, off, v);
        self.f.attrs = AccessAttrs::CPU;
    }
    fn tick_to(&mut self, t: u64) {
        self.f.cx.now = t;
        self.acc.tick(&mut self.f.cx.fx, t);
        self.f.cx.drain(&mut self.f.fab);
    }
}

#[test]
fn test_reset_and_pairs() {
    let mut t = setup();
    assert_eq!(t.rd(accif::FSSR), 0x01C0);
    assert_eq!(t.rd(accif::FSCR), 0xFE3F);
    assert_eq!(t.rd(accif::FBRSR), 0x200E);
    // 0x200E = 14 + 1/8 over 16 samples, 10 bits: 2,260 UART clocks/byte
    assert_eq!(t.acc.byte_ticks(), 2260);

    t.wr(accif::FSCR, 0x0100); // clear bit 8 via FSCR
    assert_eq!(t.rd(accif::FSSR), 0x00C0);
    assert_eq!(t.rd(accif::FSCR) & 0x0100, 0x0100);
    t.wr(accif::FSSR, 0x0101); // set bits 8 and 0 via FSSR
    assert_eq!(t.rd(accif::FSSR), 0x01C1);
    assert_eq!(t.rd(accif::FSCR) & 0x0101, 0);

    // CSR/CCR (+0x3A/+0x3C), the init's `CCR <- 0x0211`
    t.wr(0x3A, 0x0213);
    t.wr(0x3C, 0x0211);
    assert_eq!(t.rd(0x3A), 0x0002);
    assert_eq!(t.rd(0x3C), 0x0211);

    // any other register is storage
    t.wr(0x3E, 0x1234);
    assert_eq!(t.rd(0x3E), 0x1234);
}

#[test]
fn test_tx() {
    let mut t = setup();
    let mut got = [0u8; 8];
    t.wr(accif::FTXR, 0x1E0C); // at now = 1000
    assert_eq!(t.rd(accif::FSSR) & u32::from(accif::FS_TXEMPTY), 0);
    t.tick_to(1000 + 2 * 2260 - 1);
    assert_eq!(t.acc.host_recv(&mut got), 0);
    assert_eq!(t.grp1() & 0x0002, 0);
    t.tick_to(1000 + 2 * 2260);
    assert_eq!(t.acc.host_recv(&mut got), 2);
    assert_eq!(got[0], 0x1E); // high byte first
    assert_eq!(got[1], 0x0C);
    assert_eq!(
        t.rd(accif::FSSR) & u32::from(accif::FS_TXEMPTY),
        u32::from(accif::FS_TXEMPTY)
    );
    assert_eq!(t.grp1() & 0x0002, 0x0002); // int 0x16 = group 1 bit 1

    // 8-bit TX (FSSR bit 1): the high byte only
    t.wr(accif::FSSR, u32::from(accif::FS_TX8));
    t.f.cx.now = 20000;
    t.wr(accif::FTXR, 0x5566);
    t.tick_to(20000 + 2260);
    assert_eq!(t.acc.host_recv(&mut got), 1);
    assert_eq!(got[0], 0x55);
    assert_eq!(t.acc.n_tx_bytes, 3);
}

#[test]
fn test_rx() {
    let mut t = setup();
    let msg = [0x1Eu8, 0x00, 0x0C];
    t.wr(accif::FSSR, u32::from(accif::FS_RX8)); // as the driver sets it
    assert_eq!(t.acc.host_send(&msg), 3);

    t.tick_to(5000);
    assert_eq!(t.grp1() & 0x0004, 0x0004); // int 0x15, the wake-up
    assert_eq!(t.grp1() & 0x0001, 0); // no byte yet
    t.tick_to(5000 + 2260);
    assert_eq!(t.grp1() & 0x0001, 0x0001); // int 0x17
    t.ack_grp1(); // the handler acks ...
    t.tick_to(5000 + 3 * 2260); // ... but has not read FRXR
    assert_eq!(t.grp1() & 0x0001, 0);
    assert_eq!(t.rd(accif::FRXR), 0x1E00);
    t.tick_to(5000 + 3 * 2260 + 1);
    assert_eq!(t.grp1() & 0x0001, 0x0001);
    assert_eq!(t.rd(accif::FRXR), 0x0000);
    t.tick_to(5000 + 5 * 2260);
    assert_eq!(t.rd(accif::FRXR), 0x0C00);
    assert_eq!(t.acc.host_pending(), 0);
    assert_eq!(t.acc.n_wakes, 1); // one message, one wake

    // the burst is over; the next message wakes the UART again
    t.tick_to(5000 + 6 * 2260);
    assert_eq!(t.acc.host_send(&msg[..1]), 1);
    t.tick_to(5000 + 7 * 2260);
    assert_eq!(t.acc.n_wakes, 2);
}

/// A byte left unread (it arrived before the driver was up) is overrun by the next 10 ms later, and the arrival is
/// signalled again; a byte read in time is never overrun.
#[test]
fn test_rx_unread_byte() {
    let mut t = setup();
    let msg = [0x55u8, 0x1E, 0x00];
    let (t0, stale) = (5000u64, 26_000_000u64 / accif::RX_STALE_DIV);
    t.wr(accif::FSSR, u32::from(accif::FS_RX8));
    assert_eq!(t.acc.host_send(&msg), 3);
    t.tick_to(t0);
    t.tick_to(t0 + 2260); // 0x55 in FRXR, 0x15 + 0x17 raised
    assert_eq!(t.grp1() & 0x0005, 0x0005);
    t.ack_grp1(); // the driver's init acks them
    t.tick_to(t0 + 2260 + stale - 1); // nobody reads: nothing new
    assert_eq!(t.grp1() & 0x0005, 0);
    assert_eq!(t.acc.n_rx_overruns, 0);
    t.tick_to(t0 + 2260 + stale); // the next byte overruns it
    assert_eq!(t.grp1() & 0x0005, 0x0005); // ... and is signalled
    assert_eq!(t.acc.n_rx_overruns, 1);
    assert_eq!(t.rd(accif::FRXR), 0x1E00);
    t.tick_to(t0 + 2 * 2260 + stale); // read in time: the rest flows
    assert_eq!(t.rd(accif::FRXR), 0x0000);
    assert_eq!(t.acc.host_pending(), 0);
    assert_eq!(t.acc.n_rx_overruns, 1);
    assert_eq!(t.acc.n_rx_bytes, 3);
}

/// The third port with nothing on its rings: `LSSR` reads "nothing waits to be sent" (bit 7) and "nothing is on the
/// line" (bit 9) whatever was written, its other bits as stored; a block not so told reads them as written. The flag is
/// wiring: the section's bytes do not change.
#[test]
fn test_lport_idle() {
    let mut t = setup();
    assert_eq!(t.rd(accif::LSSR), 0, "as written: nothing");
    let before = ngfxe_emu_state::save(accif::SECTION.name, &mut t.acc).unwrap();
    t.acc.set_lport_idle(true);
    assert_eq!(ngfxe_emu_state::save(accif::SECTION.name, &mut t.acc).unwrap(), before);
    assert_eq!(t.rd(accif::LSSR), u32::from(accif::LS_TXNONE | accif::LS_LINE_EMPTY));
    t.wr(accif::LSSR, 0x0003);
    assert_eq!(t.rd(accif::LSSR), 0x0283);
    t.wr(accif::LSCR, 0x0081);
    assert_eq!(t.rd(accif::LSSR), 0x0282, "still nothing waiting, bit 0 cleared");
    t.acc.set_lport_idle(false);
    assert_eq!(t.rd(accif::LSSR), 0x0002);
}

/// The ACCIF half of `test_fiq_routing`: the word gone raises 0x16, a group 1 (FIQ) source, once.
#[test]
fn test_fiq_routing() {
    let mut t = setup();
    t.wr(accif::FTXR, 0x5555);
    t.tick_to(1000 + 2 * 2260);
    assert_eq!(t.grp1(), 0x0002);
    assert_eq!(t.f.fab.raises(0x16), 1);
    assert_eq!(t.f.fab.log.len(), 1, "nothing else reached the fabric");
}

/// The IR handshake (IRCSR <- 0x0400, spin on IRUSR bit 6, IRCCR <- 0x0400): the acknowledge follows the request.
#[test]
fn test_ir_handshake() {
    let mut t = setup();
    let ack = u32::from(accif::IRUS_ACK);
    assert_eq!(t.rd(accif::IRUSR) & ack, 0); // idle
    t.wr(accif::IRCSR, 0x0008); // another control bit: no ack
    assert_eq!(t.rd(accif::IRUSR) & ack, 0);
    t.wr(accif::IRCSR, u32::from(accif::IR_REQ));
    assert_eq!(t.rd(accif::IRCSR), 0x0408);
    assert_eq!(t.rd(accif::IRUSR) & ack, ack); // the spin ends
    t.wr(accif::IRCCR, u32::from(accif::IR_REQ));
    assert_eq!(t.rd(accif::IRCSR), 0x0008);
    assert_eq!(t.rd(accif::IRUSR) & ack, 0);
    // every other IRUSR bit stays plain storage
    t.wr(accif::IRUSR, 0x0005);
    assert_eq!(t.rd(accif::IRUSR), 0x0005);
    t.wr(accif::IRCSR, u32::from(accif::IR_REQ));
    assert_eq!(t.rd(accif::IRUSR), 0x0045);
    assert_eq!(t.acc.n_ir_status_reads, 6); // the six reads above
}

/// A word on the TX wire and a message half in from the host, restored into a twin, finish on the twin at the same
/// ticks with the same bytes.
#[test]
fn test_state_roundtrip() {
    let mut t = setup();
    let msg = [0x1Eu8, 0x00, 0x0C];
    t.wr(accif::FSSR, u32::from(accif::FS_RX8));
    assert_eq!(t.acc.host_send(&msg), 3);
    t.tick_to(5000); // the wake-up
    t.tick_to(5000 + 2260); // the first byte in FRXR
    t.wr(accif::FTXR, 0x1E0C); // a word on the way out
    let mut twin = new_accif();
    round_trip("upp.accif", &mut t.acc, &mut twin);
    // both run on, the same way
    t.f.pc = 0;
    let t0 = t.f.cx.now;
    let (mut fa, mut fb) = ([0u32; 4], [0u32; 4]);
    for k in 0..4u64 {
        fa[k as usize] = t.f.rd16(&mut t.acc, accif::FRXR);
        fb[k as usize] = t.f.rd16(&mut twin, accif::FRXR);
        t.acc.tick(&mut t.f.cx.fx, t0 + (k + 1) * 2260);
        twin.tick(&mut t.f.cx.fx, t0 + (k + 1) * 2260);
        t.f.cx.drain(&mut t.f.fab);
    }
    assert_eq!(fa[0], 0x1E00);
    assert_eq!(fa, fb);
    let (mut ga, mut gb) = ([0u8; 4], [0u8; 4]);
    let na = t.acc.host_recv(&mut ga);
    let nb = twin.host_recv(&mut gb);
    assert_eq!(na, 2);
    assert_eq!(nb, na);
    assert_eq!(ga[..na], gb[..nb]);
    assert_eq!(twin.n_rx_reads, t.acc.n_rx_reads);
}

#[test]
fn test_ir_tx() {
    let mut t = setup();
    let mut got = [0u8; 8];
    assert_eq!(t.acc.ir_byte_ticks(), IR_BT);
    assert!(!t.acc.ir_tx_dreq()); // nothing armed it yet
    t.wr(accif::RBTXR, 0xFFC0); // the CPU's first word
    assert!(t.acc.ir_tx_dreq()); // now the DMA may follow
    assert_eq!(t.rd(accif::RBTXCR), 0x10); // one word in, none out
    {
        // a second word fills the holding register: the request drops until the first has left
        t.dma_wr(accif::RBTXR, 0x0102);
        assert!(!t.acc.ir_tx_dreq());
        t.tick_to(1000 + 2 * IR_BT);
        assert!(t.acc.ir_tx_dreq());
        t.tick_to(1000 + 4 * IR_BT); // and it leaves after it
        let mut four = [0u8; 4];
        assert_eq!(t.acc.ir_host_recv(&mut four), 4);
        assert_eq!(four, [0xFF, 0xC0, 0x01, 0x02]);
        t = setup();
        t.wr(accif::RBTXR, 0xFFC0);
    }
    t.tick_to(1000 + IR_BT - 1);
    assert_eq!(t.acc.ir_host_recv(&mut got), 0);
    t.tick_to(1000 + IR_BT);
    assert_eq!(t.acc.ir_host_recv(&mut got), 1);
    assert_eq!(got[0], 0xFF); // high byte first
    t.tick_to(1000 + 2 * IR_BT);
    assert_eq!(t.acc.ir_host_recv(&mut got), 1);
    assert_eq!(got[0], 0xC0);
    assert_eq!(t.rd(accif::RBTXCR), 0x11);
    // 8-bit TX: CPU upper byte followed by the DMA's right-aligned byte.
    t.wr(accif::IRCSR, u32::from(accif::IR_TX8));
    t.wr(accif::RBTXR, 0x7D5D);
    t.dma_wr(accif::RBTXR, 0x00C1);
    t.tick_to(1000 + 4 * IR_BT);
    assert_eq!(t.acc.ir_host_recv(&mut got), 2);
    assert_eq!(got[..2], [0x7D, 0xC1]);
    // SIR off (ACCIFCSR bit 1): nothing leaves.
    t.wr(accif::CSR, u32::from(accif::CS_SIROFF));
    assert!(!t.acc.ir_tx_dreq());
    t.wr(accif::RBTXR, 0x9696);
    t.tick_to(1000 + 8 * IR_BT);
    assert_eq!(t.acc.ir_host_recv(&mut got), 0);
    assert_eq!(t.acc.ir.n_tx_dropped, 1);
    // a TX flush pulse disarms the request until the next CPU word
    t.wr(accif::CCR, u32::from(accif::CS_SIROFF));
    assert!(t.acc.ir_tx_dreq());
    t.wr(accif::RBCSR, u32::from(accif::RB_TXFLUSH | accif::RB_RXFLUSH));
    assert!(!t.acc.ir_tx_dreq());
    // routed to FBUS (RBCSR bits 2..1 = 3): the ring is not IR's
    t.wr(accif::RBCSR, 0x0006);
    t.wr(accif::RBTXR, 0x1111);
    assert!(!t.acc.ir_tx_dreq());
}

#[test]
fn test_ir_rx() {
    let mut t = setup();
    // a frame's tail: two whole words, then the EOF alone in a new word
    let air = [0xFFu8, 0xC0, 0x01, 0x02, 0xC1];
    t.tick_to(999); // the air is quiet
    let now = t.f.cx.now;
    assert_eq!(t.acc.ir_host_send(now, &air), 5);
    t.tick_to(1000); // the first byte takes a byte
    assert!(!t.acc.ir_rx_dreq());
    t.tick_to(1000 + 2 * IR_BT);
    assert!(t.acc.ir_rx_dreq()); // a word waits
    assert_eq!(t.grp1() & 0x0008, 0x0008); // HW_AccIRRxInt1, bit 3
    assert_eq!(t.rd(accif::RBRXCR), 0x10);
    assert_eq!(t.rd(accif::RBRXR), 0xFFC0); // first byte high
    assert_eq!(t.rd(accif::RBRXCR), 0x11);
    t.tick_to(1000 + 5 * IR_BT);
    assert_eq!(t.acc.ir.n_rx_frames, 1);
    assert_eq!(t.grp1() & 0x0100, 0); // not while a word waits
    assert_eq!(t.rd(accif::RBRXR), 0x0102);
    assert!(!t.acc.ir_rx_dreq()); // the lone EOF is not there
    t.tick_to(1000 + 5 * IR_BT + 1);
    assert_eq!(t.grp1() & 0x0100, 0x0100); // frame end: fiq 0x0F, bit 8
    assert_eq!(t.rd(accif::RBRXCR), 0x22); // pointers equal: drained

    // an EOF that completes a word is in it, and the frame ends once it is read
    t.ack_grp1();
    let air2 = [0x7Eu8, 0xC1];
    let t1 = 1000 + 6 * IR_BT;
    t.tick_to(t1);
    let now = t.f.cx.now;
    assert_eq!(t.acc.ir_host_send(now, &air2), 2);
    t.tick_to(t1 + 1);
    assert!(!t.acc.ir_rx_dreq());
    t.tick_to(t1 + 2 * IR_BT);
    assert_eq!(t.grp1() & 0x0100, 0);
    assert_eq!(t.rd(accif::RBRXR), 0x7EC1);
    t.tick_to(t1 + 2 * IR_BT + 1);
    assert_eq!(t.grp1() & 0x0100, 0x0100);
    assert_eq!(t.acc.ir.n_rx_frames, 2);
}

/// With IRCSR bit 3 clear the receiver hears the phone's own LED: the self-test's 0x6969 words come back as RX
/// entries, one HW_AccIRRxInt1 each; with SIR off, 0x9696 raises none.
#[test]
fn test_ir_self_test_echo() {
    let mut t = setup();
    t.wr(accif::IRCSR, u32::from(accif::IR_RX8));
    t.wr(accif::IRCCR, u32::from(accif::IR_NOECHO));
    let mut entries = 0u32;
    let mut tt = 1000u64;
    for _ in 0..20 {
        // more than the ring holds
        t.f.cx.now = tt;
        t.wr(accif::RBTXR, 0x6969);
        for k in 1..=2u64 {
            t.tick_to(tt + k * IR_BT);
            if t.grp1() & 0x0008 != 0 {
                entries += 1;
                t.ack_grp1();
            }
        }
        tt += 3 * IR_BT;
    }
    assert_eq!(entries, 40);
    assert_eq!(t.acc.ir.n_echo, 40);
    assert!(t.acc.ir.n_rx_overflow > 0); // nobody read the ring
    t.wr(accif::CSR, u32::from(accif::CS_SIROFF));
    t.f.cx.now = tt;
    t.wr(accif::RBTXR, 0x9696);
    t.tick_to(tt + 3 * IR_BT);
    assert_eq!(t.grp1() & 0x0008, 0);
    // and with the echo suppressed (the open's IRCSR bit 3) nothing comes back
    let mut t = setup();
    t.wr(accif::RBTXR, 0x6969);
    t.tick_to(1000 + 3 * IR_BT);
    assert_eq!(t.acc.ir.n_echo, 0);
    assert_eq!(t.grp1() & 0x0008, 0);
    // a transceiver powered down by its SD line neither sends nor hears
    let mut t = setup();
    t.acc.ir_power(false);
    let now = t.f.cx.now;
    let _ = t.acc.ir_host_send(now, &[0x55]);
    t.tick_to(1000 + 2 * IR_BT);
    assert_eq!(t.acc.ir.n_rx_dropped, 1);
    assert!(!t.acc.ir_rx_dreq());
}

/// The IrDA side restored mid-exchange into a twin (a word on the LED with one behind it, a received half-word, a
/// frame end waiting for the drain) goes on the same way.
#[test]
fn test_ir_state_roundtrip() {
    let mut t = setup();
    let air = [0x11u8, 0x22, 0x33];
    t.tick_to(999);
    let now = t.f.cx.now;
    assert_eq!(t.acc.ir_host_send(now, &air), 3);
    t.tick_to(1000 + 3 * IR_BT); // 0x1122 in the ring, 0x33 half in
    t.f.cx.now = 1000 + 3 * IR_BT;
    t.wr(accif::RBTXR, 0xC0FF); // a word on the way out ...
    t.dma_wr(accif::RBTXR, 0x7DC1); // ... and one behind it
    t.acc.ir_power(true);
    let mut twin = new_accif();
    twin.ir_power(false); // the restore must bring it back
    round_trip("upp.accif", &mut t.acc, &mut twin);
    assert!(twin.ir.powered);
    let now = t.f.cx.now;
    let _ = t.acc.ir_host_send(now, &[0xC1]);
    let _ = twin.ir_host_send(now, &[0xC1]);
    let (mut wa, mut wb) = ([0u32; 3], [0u32; 3]);
    for k in 0..3u64 {
        let tk = 1000 + (4 + k) * IR_BT;
        t.acc.tick(&mut t.f.cx.fx, tk);
        twin.tick(&mut t.f.cx.fx, tk);
        t.f.cx.drain(&mut t.f.fab);
        t.f.pc = 0;
        wa[k as usize] = t.f.rd16(&mut t.acc, accif::RBRXR);
        wb[k as usize] = t.f.rd16(&mut twin, accif::RBRXR);
    }
    assert_eq!(wa, wb);
    assert_eq!(wa[0], 0x1122);
    let (mut ta, mut tb) = ([0u8; 8], [0u8; 8]);
    let na = t.acc.ir_host_recv(&mut ta);
    let nb = twin.ir_host_recv(&mut tb);
    assert_eq!(na, 3); // C0 FF 7D; the C1 is on its way
    assert_eq!(nb, na);
    assert_eq!(ta[..na], tb[..nb]);
    assert_eq!(twin.ir.n_rx_frames, t.acc.ir.n_rx_frames);
    let want = (twin.ir.rx_wp << 4) | twin.ir.rx_rp;
    assert_eq!(t.rd(accif::RBRXCR), want);
}

/// The interrupt-served ring's two further nets in group 1: something heard (`0x12`) and the TX ring empty (`0x13`).
const HEARD: u32 = 0x0020;
const TX_EMPTY: u32 = 0x0010;

/// ACCIF with its infrared ring served from interrupts, opened as the NHL-10's driver opens it: a byte a word each way,
/// deaf to its own light, the ring routed to infrared, SIR on, every byte's interrupt asked for.
fn served() -> T {
    let mut t = setup();
    t.acc.serve_ir(fixture::wiring::IR_SERVED);
    t.wr(accif::RBCSR, u32::from(accif::RB_TXFLUSH | accif::RB_RXFLUSH));
    t.wr(accif::RBCCR, 0x001E);
    t.wr(
        accif::IRCSR,
        u32::from(accif::IR_RX8 | accif::IR_TX8 | accif::IR_NOECHO),
    );
    t.wr(accif::RBRXICWR, 0);
    t.wr(accif::CCR, u32::from(accif::CS_SIROFF));
    t
}

impl T {
    /// Group 1 with the served ring's two nets.
    fn served_grp1(&self) -> u32 {
        let on = |net, bit| if self.f.fab.is_pending(net) { bit } else { 0 };
        u32::from(self.grp1()) | on(0x12, HEARD) | on(0x13, TX_EMPTY)
    }
    fn ack_served(&mut self) {
        self.ack_grp1();
        self.f.fab.ack(0x12);
        self.f.fab.ack(0x13);
    }
    /// The words waiting, read as the driver reads them: until RBRXCR's pointers meet, the byte in the high half.
    fn drain(&mut self) -> Vec<u8> {
        let mut got = Vec::new();
        while waiting(self.rd(accif::RBRXCR)) != 0 {
            got.push((self.rd(accif::RBRXR) >> 8) as u8);
        }
        got
    }
}

/// A frame into an interrupt-served ring: a byte a word; the RX net at the first byte, then at the seven words the driver
/// asks for; the activity net at every byte; the frame end's with its byte, while words still wait.
#[test]
fn test_ir_served_rx() {
    let mut t = served();
    let air = [0xC0u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0xC1];
    t.tick_to(999);
    assert_eq!(t.acc.ir_host_send(999, &air), air.len());
    t.tick_to(999 + IR_BT);
    assert_eq!(t.served_grp1(), 0x0008 | HEARD);
    assert_eq!(t.drain(), [0xC0]);
    t.wr(accif::RBRXICWR, 7);
    t.ack_served();
    t.tick_to(999 + 7 * IR_BT);
    assert_eq!(t.served_grp1(), HEARD, "six words wait");
    t.tick_to(999 + 8 * IR_BT);
    assert_eq!(t.served_grp1(), 0x0008 | HEARD, "seven do");
    assert_eq!(t.drain(), [1, 2, 3, 4, 5, 6, 7]);
    t.ack_served();
    t.tick_to(999 + 11 * IR_BT);
    assert_eq!(
        t.served_grp1(),
        0x0100 | HEARD,
        "the frame's end, three words short of seven"
    );
    assert_eq!(t.drain(), [8, 9, 0xC1]);
    assert_eq!(t.acc.ir.n_rx_frames, 1);
    t.ack_served();
    t.tick_to(999 + 20 * IR_BT);
    assert_eq!(t.served_grp1(), 0, "and nothing more once it is read");
    assert_eq!(t.acc.tick_due(), u64::MAX);
}

/// The phone listens once its driver has switched infrared on, not as soon as the transceiver has power, nor while it
/// tests its own LED; SIR off ends it, and SIR on alone brings it back. Whichever way the ring is served.
#[test]
fn test_ir_hears() {
    for mut t in [setup(), served()] {
        assert!(t.acc.ir.powered && !t.acc.ir_hears(), "power alone");
        t.wr(accif::IRCSR, u32::from(accif::IR_NOECHO));
        assert!(!t.acc.ir_hears(), "power alone, deaf to itself");
        t.wr(accif::IRCSR, u32::from(accif::IR_RXON));
        assert!(t.acc.ir_hears());
        t.wr(accif::IRCCR, u32::from(accif::IR_NOECHO));
        assert!(!t.acc.ir_hears(), "a test of its own LED");
        t.wr(accif::IRCSR, u32::from(accif::IR_NOECHO));
        assert!(t.acc.ir_hears());
        t.wr(accif::CSR, u32::from(accif::CS_SIROFF));
        assert!(!t.acc.ir_hears(), "switched off");
        t.wr(accif::CCR, u32::from(accif::CS_SIROFF));
        assert!(t.acc.ir_hears());
        t.acc.ir_power(false);
        assert!(!t.acc.ir_hears(), "without power");
    }
}

/// Sixteen bytes unread: the pointers would show sixteen words as none, so the sixteenth is lost and fifteen are read.
#[test]
fn test_ir_served_rx_overflow() {
    let mut t = served();
    let air: Vec<u8> = (0..16).collect();
    t.tick_to(999);
    assert_eq!(t.acc.ir_host_send(999, &air), 16);
    t.tick_to(999 + 16 * IR_BT);
    assert_eq!(t.acc.ir.n_rx_overflow, 1);
    assert_eq!(t.drain(), air[..15]);
}

/// Sixteen bytes out of an interrupt-served ring, a byte a word from the high half: the TX net and IRUSR bit 2 once the
/// last has left, and not before.
#[test]
fn test_ir_served_tx() {
    let mut t = served();
    let empty = u32::from(accif::IRUS_TXEMPTY);
    assert_eq!(t.rd(accif::IRUSR) & empty, empty);
    t.wr(accif::RBTXICWR, 15);
    for b in 0..16u32 {
        t.wr(accif::RBTXR, (0x40 + b) << 8);
    }
    assert_eq!(t.rd(accif::IRUSR) & empty, 0);
    t.tick_to(1000 + 16 * IR_BT - 1);
    assert_eq!(t.served_grp1(), 0);
    t.tick_to(1000 + 16 * IR_BT);
    assert_eq!(t.served_grp1(), TX_EMPTY);
    assert_eq!(t.rd(accif::IRUSR) & empty, empty);
    assert_eq!(waiting(t.rd(accif::RBTXCR)), 0);
    let mut out = [0u8; 32];
    assert_eq!(t.acc.ir_host_recv(&mut out), 16);
    let want: Vec<u8> = (0x40..0x50).collect();
    assert_eq!(out[..16], want);
    // a ring no one serves from interrupts says nothing of the kind
    let mut t = setup();
    assert_eq!(t.rd(accif::IRUSR) & empty, 0);
}

/// A cable byte at FBRSR's reset value.
const BT: u64 = 2260;

/// The serial driver's set-up: one byte a word each way, the rings flushed and routed to the F-UART, the RX net at
/// eight words.
fn ring_to_fuart(t: &mut T) {
    t.wr(accif::FSSR, u32::from(accif::FS_RX8));
    t.wr(accif::FSSR, u32::from(accif::FS_TX8));
    t.wr(accif::RBTXICWR, 1);
    t.wr(accif::RBCSR, u32::from(accif::RB_TXFLUSH | accif::RB_RXFLUSH));
    t.wr(accif::RBCCR, 0x0079);
    t.wr(accif::RBCSR, u32::from(accif::RB_FUART));
    t.wr(accif::RBTXICWR, 0x000F);
    t.wr(accif::RBRXICWR, 8);
}

/// The driver's way out of it: the rings to none.
fn ring_to_none(t: &mut T) {
    t.wr(accif::RBCCR, 0x0002);
    t.wr(accif::RBCSR, 0x0004);
}

/// The words waiting, as the driver counts them from a pointer register.
fn waiting(cr: u32) -> u32 {
    ((cr >> 4) & 0x0F).wrapping_sub(cr & 0x0F) & 0x0F
}

impl T {
    /// Ticks at every byte-time from `from` (exclusive), `n` of them.
    fn bytes(&mut self, from: u64, n: u64) {
        for k in 1..=n {
            self.tick_to(from + k * BT);
        }
    }
}

/// The cable's bytes enter the ring at the byte-time, one a word; the RX net waits for eight, the wake does not.
#[test]
fn test_ring_rx() {
    let mut t = setup();
    ring_to_fuart(&mut t);
    assert_eq!(t.acc.tick_due(), u64::MAX);
    assert_eq!(t.acc.host_send(b"at&f\r\nati3"), 10);
    assert_eq!(t.acc.tick_due(), 0);
    t.tick_to(5000);
    assert_eq!(t.grp1(), 0x0004, "the wake alone");
    assert_eq!(t.acc.tick_due(), 5000 + BT);
    t.bytes(5000, 7);
    assert_eq!(t.grp1(), 0x0004, "seven words wait: no RX net");
    assert_eq!(waiting(t.rd(accif::RBRXCR)), 7);
    t.tick_to(5000 + 8 * BT);
    assert_eq!(t.grp1(), 0x0005, "the eighth fires it");
    t.ack_grp1();
    for b in b"at&f\r\nat" {
        assert_eq!(t.rd(accif::RBRXR), u32::from(*b) << 8);
    }
    assert_eq!(t.rd(accif::RBRXCR), 0x88);
    t.bytes(5000 + 8 * BT, 4);
    assert_eq!(t.grp1(), 0, "two more: the driver's own poll finds them");
    assert_eq!(waiting(t.rd(accif::RBRXCR)), 2);
    assert_eq!(t.rd(accif::RBRXR), u32::from(b'i') << 8);
    assert_eq!(t.rd(accif::RBRXR), u32::from(b'3') << 8);
    assert_eq!(t.rd(accif::RBRXR), 0, "empty");
    assert_eq!((t.acc.n_rx_bytes, t.acc.n_rx_reads, t.acc.n_wakes), (10, 0, 1));
    assert_eq!(t.acc.tick_due(), u64::MAX);
    // FSSR bit 0 clear: two bytes a word
    t.wr(accif::FSCR, u32::from(accif::FS_RX8));
    assert_eq!(t.acc.host_send(&[0x12, 0x34, 0x56]), 3);
    t.tick_to(100_000);
    t.bytes(100_000, 3);
    assert_eq!(waiting(t.rd(accif::RBRXCR)), 1);
    assert_eq!(t.rd(accif::RBRXR), 0x1234);
}

/// Sixteen bytes through RBTXR leave for the cable at the byte-time; the TX net fires once, as the last leaves.
#[test]
fn test_ring_tx() {
    let mut t = setup();
    ring_to_fuart(&mut t);
    let sent = u32::from(accif::FS_TXEMPTY | accif::FS_TXNONE);
    let msg = *b"\r\nNokia 6220\r\nOK";
    t.f.cx.now = 1000;
    for b in msg {
        t.wr(accif::RBTXR, u32::from(b) << 8);
    }
    assert_eq!(t.rd(accif::RBTXCR), 0x00, "sixteen words in: the pointers meet");
    t.wr(accif::RBTXR, 0x5500);
    assert_eq!(t.acc.ir.n_tx_dropped, 1, "no room for a seventeenth");
    assert_eq!(t.rd(accif::FSSR) & sent, 0);
    assert_eq!(t.acc.tick_due(), 1000 + BT);
    assert!(!t.acc.ir_tx_dreq());
    let mut got = [0u8; 32];
    t.tick_to(1000 + 15 * BT);
    assert_eq!(t.acc.host_recv(&mut got), 15);
    assert_eq!(got[..15], msg[..15]);
    assert_eq!(t.rd(accif::RBTXCR), 0x0F);
    assert_eq!(t.grp1(), 0);
    t.tick_to(1000 + 16 * BT);
    assert_eq!(t.acc.host_recv(&mut got), 1);
    assert_eq!(got[0], msg[15]);
    assert_eq!(t.grp1(), 0x0002);
    assert_eq!(t.f.fab.raises(0x16), 1);
    assert_eq!(t.rd(accif::FSSR) & sent, sent);
    assert_eq!((t.acc.n_tx_bytes, t.acc.ir.n_tx_bytes), (16, 0));
    assert_eq!(t.acc.ir_host_recv(&mut got), 0, "nothing on the air");
    assert_eq!(t.acc.tick_due(), u64::MAX);
}

/// Fifteen unread words hold the line; one read lets the next byte in, and 10 ms without a read loses it.
#[test]
fn test_ring_overrun() {
    let mut t = setup();
    ring_to_fuart(&mut t);
    let msg: Vec<u8> = (0x20..0x38).collect();
    assert_eq!(t.acc.host_send(&msg), 24);
    t.tick_to(5000);
    t.bytes(5000, 40);
    let last = 5000 + 15 * BT;
    assert_eq!(waiting(t.rd(accif::RBRXCR)), 15);
    assert_eq!((t.acc.host_pending(), t.acc.n_rx_overruns), (9, 0));
    let stale = 26_000_000 / accif::RX_STALE_DIV;
    assert_eq!(t.acc.tick_due(), last + stale);
    assert_eq!(t.rd(accif::RBRXR), 0x2000);
    t.tick_to(5000 + 41 * BT);
    assert_eq!((waiting(t.rd(accif::RBRXCR)), t.acc.host_pending()), (15, 8));
    t.ack_grp1();
    let lost = 5000 + 41 * BT + stale;
    t.tick_to(lost - 1);
    assert_eq!((t.grp1(), t.acc.n_rx_overruns), (0, 0));
    t.tick_to(lost);
    assert_eq!((t.acc.host_pending(), t.acc.n_rx_overruns), (7, 1));
    assert_eq!(t.grp1(), 0x0004, "the arrival is signalled again");
    // the words the ring holds are the oldest, in order
    for b in 0x21..0x30u32 {
        assert_eq!(t.rd(accif::RBRXR), b << 8);
    }
    t.tick_to(lost + BT);
    assert_eq!(t.rd(accif::RBRXR), 0x3100, "0x30 was lost");
}

/// The flushes empty the rings on the cable as they do for infrared.
#[test]
fn test_ring_flush() {
    let mut t = setup();
    ring_to_fuart(&mut t);
    let sent = u32::from(accif::FS_TXEMPTY | accif::FS_TXNONE);
    assert_eq!(t.acc.host_send(b"abc"), 3);
    t.tick_to(5000);
    t.bytes(5000, 3);
    t.wr(accif::RBTXR, 0x4100);
    t.wr(accif::RBTXR, 0x4200);
    t.wr(accif::RBCSR, u32::from(accif::RB_RXFLUSH));
    assert_eq!(waiting(t.rd(accif::RBRXCR)), 0);
    assert_eq!(t.rd(accif::RBRXR), 0);
    assert_eq!(waiting(t.rd(accif::RBTXCR)), 2, "the RX flush is the RX ring's");
    t.ack_grp1();
    t.wr(accif::RBCSR, u32::from(accif::RB_TXFLUSH));
    assert_eq!(waiting(t.rd(accif::RBTXCR)), 0);
    assert_eq!(t.rd(accif::FSSR) & sent, sent);
    t.tick_to(5000 + 20 * BT);
    let mut got = [0u8; 8];
    assert_eq!((t.acc.host_recv(&mut got), t.grp1()), (0, 0));
}

/// Infrared is deaf and mute while the rings are the F-UART's. Routed to none, the cable is FRXR's again and what the
/// driver had still to send is dropped; routed to 0, the rings are infrared's.
#[test]
fn test_ring_and_back() {
    let mut t = setup();
    let mut got = [0u8; 8];
    ring_to_fuart(&mut t);
    assert_eq!(t.acc.ir_host_send(t.f.cx.now, &[0xFF, 0xC0]), 2);
    t.tick_to(1000 + 3 * IR_BT);
    assert_eq!((t.acc.ir.n_rx_dropped, t.grp1()), (2, 0));

    let now = t.f.cx.now;
    t.wr(accif::RBTXR, 0x4100);
    t.wr(accif::RBTXR, 0x4200);
    t.tick_to(now + BT);
    ring_to_none(&mut t);
    assert_eq!(t.acc.ir.n_tx_dropped, 1);
    let sent = u32::from(accif::FS_TXEMPTY | accif::FS_TXNONE);
    assert_eq!(t.rd(accif::FSSR) & sent, sent);
    assert_eq!(t.acc.host_send(&[0x1E]), 1);
    let now = t.f.cx.now;
    t.tick_to(now + IR_BT);
    t.tick_to(now + IR_BT + BT);
    assert_eq!(t.grp1(), 0x0005);
    assert_eq!(t.rd(accif::FRXR), 0x1E00);
    assert_eq!(t.acc.host_recv(&mut got), 1);
    assert_eq!((got[0], t.acc.ir_host_recv(&mut got)), (0x41, 0));

    // infrared's own opening
    t.ack_grp1();
    t.wr(accif::RBCCR, 0x0006);
    t.wr(accif::RBCSR, 0x0000);
    t.wr(accif::RBCSR, u32::from(accif::RB_TXFLUSH | accif::RB_RXFLUSH));
    let now = t.f.cx.now;
    assert_eq!(t.acc.ir_host_send(now, &[0x11, 0x22]), 2);
    t.wr(accif::RBTXR, 0xFFC0);
    t.tick_to(now + 2 * IR_BT);
    assert_eq!(t.rd(accif::RBRXR), 0x1122);
    assert_eq!(t.acc.ir_host_recv(&mut got), 2);
    assert_eq!(got[..2], [0xFF, 0xC0]);
    assert_eq!(t.acc.host_recv(&mut got), 0);
}

/// The rings on the cable saved half way, received words waiting and others on their way out, go on the same in a twin.
#[test]
fn test_ring_state_roundtrip() {
    let mut t = setup();
    ring_to_fuart(&mut t);
    assert_eq!(t.acc.host_send(b"at*nokiafbus"), 12);
    t.tick_to(5000);
    t.bytes(5000, 5);
    t.wr(accif::RBTXR, 0x4F00);
    t.wr(accif::RBTXR, 0x4B00);
    let mut twin = new_accif();
    round_trip("upp.accif", &mut t.acc, &mut twin);
    let t0 = t.f.cx.now;
    assert_eq!(t.acc.tick_due(), twin.tick_due());
    for k in 1..=7 {
        t.acc.tick(&mut t.f.cx.fx, t0 + k * BT);
        twin.tick(&mut t.f.cx.fx, t0 + k * BT);
        t.f.cx.drain(&mut t.f.fab);
        assert_eq!(t.acc, twin, "{k} bytes on");
    }
    let mut got = [0u8; 4];
    assert_eq!(twin.host_recv(&mut got), 2);
    assert_eq!(got[..2], *b"OK");
    for b in b"at*nokiafbus" {
        assert_eq!(t.f.rd16(&mut twin, accif::RBRXR), u32::from(*b) << 8);
    }
}
