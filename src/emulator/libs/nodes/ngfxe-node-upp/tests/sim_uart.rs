// SPDX-License-Identifier: MPL-2.0

//! The SIM UART's half of the SIM device test, driven as the RH-20 SIM driver drives it: nothing moves until VSIM and
//! the SIM clock are on, TX is paced one character-time apart, the ATR raises FIQ id 9 on the ICVR count, and GISR is
//! write-1-to-clear. The card's half is `src/emulator/libs/hardware/ngfxe-part-sim/tests/card.rs`.
//!
//! Neither `ngfxe-ip-upp::simif` nor `ngfxe-part-sim` depends on the other, so the test lives here, with the node's
//! wrapper putting the card behind SIMIF's `SimContacts`.

use ngfxe_device_bench::{Bench, Recorder, round_trip};
use ngfxe_ip_upp::clock::MASTER_PER_TICK;
use ngfxe_ip_upp::simif::{CardSlot, Simif, SimifConfig, SimifCx};
use ngfxe_node_upp::ports::{Card, Contacts};
use ngfxe_node_upp::wiring;
use ngfxe_part_sim::{MiniSim, SimCard};

/// The machine clock.
const MACHINE_HZ: u64 = 26_000_000;

/// The built-in card, no PIN.
fn card_fresh() -> Card {
    SimCard::new(MiniSim::new(None).expect("the card builds"))
}

/// The UART, with no card until one is attached.
fn uart() -> Simif {
    Simif::new(&SimifConfig {
        card_fitted: false,
        ..wiring::simif(MACHINE_HZ)
    })
    .expect("a non-zero machine clock")
}

/// The bench (SIMIF callback registered, FIQ id 9 counted), the UART and the card. Accesses are halfwords from a
/// zeroed call site, at the context's time in UPP ticks.
struct Fix {
    bench: Bench,
    sif: Simif,
    card: Card,
}

impl Fix {
    fn new() -> Fix {
        let mut bench = Bench::new("sim_uart").ticks(MASTER_PER_TICK);
        Simif::register(&mut bench.cx.sched, wiring::CB_SIMIF).expect("the SIMIF callback registers");
        Fix {
            bench,
            sif: uart(),
            card: card_fresh(),
        }
    }

    /// What reached the fabric.
    fn fiq(&self) -> &Recorder {
        &self.bench.fab
    }

    /// A read through the device bracket.
    fn rd(&mut self, off: u32) -> u32 {
        self.bench.rd16(&mut self.sif, off)
    }

    /// A write through the device bracket.
    fn wr(&mut self, off: u32, v: u32) {
        self.bench.wr16(&mut self.sif, off, v);
    }

    /// Runs `n` ticks, one at a time, firing every due SIMIF event and applying what it raised.
    fn run_ticks(&mut self, n: u64) {
        for _ in 0..n {
            self.bench.cx.now += 1;
            let (sif, card) = (&mut self.sif, &mut self.card);
            let fitted = sif.card != CardSlot::Empty;
            self.bench.cx.run_due(|cx, e| {
                let mut port = Contacts(card);
                sif.event(cx, e.ctx_id, fitted.then_some(&mut port));
            });
            self.bench.drain();
        }
    }

    /// Sets the UEM's SIM lines (`sugr`, `cbcreg`) outside any callback.
    fn uem(&mut self, sugr: u16, cbcreg: u16) {
        let mut port = Contacts(&mut self.card);
        self.sif.supply(&mut self.bench.cx, sugr, cbcreg, Some(&mut port));
    }

    /// Sets the SIM clock (`sfssr`, on or off) outside any callback.
    fn clock(&mut self, sfssr: u16, on: bool) {
        let mut port = Contacts(&mut self.card);
        self.sif
            .clock(&mut SimifCx::of(&mut self.bench.cx), sfssr, on, Some(&mut port));
    }
}

#[test]
fn the_uart_and_the_card() {
    let mut b = Fix::new();
    b.sif.attach_card(true);

    // No VSIM, no clock: the card stays dark.
    b.run_ticks(1000);
    assert!(!b.card.engine().powered());

    // The driver: RX mode, ICVR = 4 (interrupt at 5 bytes, the ATR length), then VSIM (UEM SUGR b3) and the SIM
    // clock (CTSI CC1 b9, SFSSR 8).
    b.wr(0x06, 0x0038 | 0x0002); // FIFO resets + RX
    assert_eq!(b.rd(0x06) & 0x0038, 0, "the strobes self-clear");
    b.wr(0x08, 4);
    b.uem(0x0008, 0x0000);
    b.clock(8, true);
    assert!(b.card.engine().powered());
    // 3.25 MHz, 372 clocks/etu, 12 etu/char, 8 ticks/clock: ~35.7 k ticks per character; the ATR (5) plus the
    // 2000-clock reset delay fits in 250 k.
    b.run_ticks(250_000);
    assert_eq!(b.sif.n_rx, 5);
    assert_eq!(b.rd(0x00) & 0x0010, 0x0010, "RX count reached");
    assert!(b.fiq().raises(wiring::SIMIF_FIQ.0) >= 1);
    assert_eq!(b.rd(0x0C), 0x3B, "the ATR through the FIFO");
    for _ in 0..4 {
        let _ = b.rd(0x0C);
    }
    b.wr(0x00, 0x0010); // W1C lowers the line
    assert_eq!(b.rd(0x00), 0);
    assert!(b.fiq().lowers(wiring::SIMIF_FIQ.0) >= 1);

    // TX: SELECT's header, one character-time apart; the card's ACK once the UART turns around.
    b.wr(0x06, 0x0038 | 0x0001); // reset + TX
    for x in [0xA0, 0xA4, 0x00, 0x00, 0x02] {
        b.wr(0x0C, x);
    }
    b.wr(0x12, 0x0800); // last chunk queued
    b.run_ticks(40_000);
    assert!(b.sif.n_tx >= 1 && b.sif.n_tx < 5, "paced, not instant: {}", b.sif.n_tx);
    b.run_ticks(200_000);
    assert_eq!(b.sif.n_tx, 5);
    assert_eq!(b.rd(0x00) & 0x0008, 0x0008, "TX complete");
    b.wr(0x00, 0x0008);
    b.wr(0x06, 0x0038 | 0x0002); // reset + RX
    b.wr(0x08, 0); // one byte: the ACK
    b.run_ticks(100_000);
    assert_eq!(b.rd(0x0C), 0xA4);
    assert_eq!(b.card.engine().n_apdu(), 0, "waiting for the 2 data bytes");

    // Card removed: VSIM stays, nobody answers.
    b.sif.attach_card(false);
    assert_eq!(b.sif.card, CardSlot::Empty);

    // The section round trip.
    let mut twin = uart();
    let bytes = round_trip("upp.simif", &mut b.sif, &mut twin);
    assert!(!bytes.is_empty());
}

/// A UART restored with its card out has it out and can put it back. The section saves only where the card is; the
/// card is the node's binding, handed to every call.
#[test]
fn a_restored_uart_keeps_its_card_where_it_was() {
    let (mut s1, mut s2) = (uart(), uart());
    s1.attach_card(true);
    s2.attach_card(true);
    s1.card_out(true);
    round_trip("upp.simif", &mut s1, &mut s2);
    assert_eq!(s2.card, CardSlot::Out);
    s2.card_out(false); // and back in
    assert_eq!(s2.card, CardSlot::In);
}
