// SPDX-License-Identifier: MPL-2.0

//! The MFI's transmit side and the TX FSM (`ngfxe_ip_upp::mfi::tx`, `ngfxe_ip_upp::mfi::fsm`): the TX FIFO, a window
//! paced a sample a quarter bit from its lead, the request to vector 3, the window's samples handed once, the TX FSM's
//! run between the TX line's edges, and the sections. Every value here is synthetic.

use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AccessKind, AddrSpace, Effects, MasterId, Origin, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::clock;
use ngfxe_ip_upp::mfi::fsm::{self, Fsm, IDLE, RUN, TX_EDGE};
use ngfxe_ip_upp::mfi::tx::{self, MfiTx};
use ngfxe_ip_upp::mfi::{Mfi, NoTarget};
use ngfxe_ip_upp::scu::RfBusTarget;

/// The DSP's bus master (the UPP node's).
const DSP: MasterId = MasterId(2);

/// The UPP's clocks: 26 MHz machine ticks, the 13 MHz system clock; the first radio chain's lead.
fn mfi_tx() -> MfiTx {
    MfiTx::new(26_000_000, 13_000_000, tx::FIRST_SAMPLE)
}

/// A sample period: a quarter bit, 12 system clocks, 24 machine ticks.
const PERIOD: u64 = 24;

/// A DSP (or MCU) write of block offset `off` at machine tick `tick`.
fn access(off: u32, master: MasterId, tick: u64) -> Access {
    let ctx = AccessCtx {
        master,
        origin: Origin::default(),
        attrs: AccessAttrs::CPU,
        time: clock::time(tick),
    };
    Access::new(&ctx, AddrSpace::Io, off, Width::W16, AccessKind::Write)
}

/// The FIFO: 64 words in order, a full FIFO refusing the next (counted); `MFIRCSR` bit 10 empties it.
#[test]
fn the_fifo_takes_64_words_and_bit_10_empties_it() {
    let mut t = mfi_tx();
    assert_eq!(t.period, PERIOD);
    for k in 0..65u16 {
        t.write(k);
    }
    assert_eq!((t.ring.count(), t.n_overflow), (64, 1));
    t.flush();
    assert_eq!((t.ring.count(), t.n_flushes), (0, 1));
    // no window: nothing is taken, and no request
    t.take_to(1_000_000, &mut |_| panic!("no window"));
    assert!(!t.request());
    assert_eq!(t.due(), u64::MAX);
}

/// A window: opened by the line at its tick, a sample every quarter bit from the lead on, the FIFO's words in order
/// and 0 once it is empty (counted); the request up while it holds 32 words or fewer, its rise due at the sample
/// that leaves 32; closed by the line, its end taken once.
#[test]
fn a_window_paces_the_fifo_out_and_asks_for_more_at_half() {
    let mut t = mfi_tx();
    for k in 0..64u16 {
        t.write(0x100 + k);
    }
    let mut words: Vec<u16> = Vec::new();
    assert!(t.follow(10_000, true));
    assert!(!t.follow(10_024, true), "a window already runs");
    let first = 10_000 + tx::FIRST_SAMPLE * PERIOD;
    assert_eq!(t.sample_at(0), first);
    assert!(!t.request(), "a full FIFO");
    // the request rises at the sample that leaves 32 words: the 32nd
    assert_eq!(t.due(), first + 31 * PERIOD);
    t.take_to(first + 30 * PERIOD, &mut |w| words.push(w));
    assert_eq!((t.taken, t.ring.count(), t.request()), (31, 33, false));
    t.take_to(t.due(), &mut |w| words.push(w));
    assert_eq!((t.taken, t.ring.count(), t.request()), (32, 32, true));
    assert_eq!(t.due(), u64::MAX, "only the DSP's writes take it down");
    // the DSP's refill: the request falls with the first word above half
    t.write(0x200);
    assert!(!t.request());
    for k in 1..32u16 {
        t.write(0x200 + k);
    }
    // the rest, and 2 samples past the FIFO's end: 0, counted
    t.take_to(first + (32 + 64 + 1) * PERIOD, &mut |w| words.push(w));
    assert_eq!((t.taken, t.ring.count(), t.n_underrun), (98, 0, 2));
    assert!(t.take_end().is_none(), "the window runs");
    let _ = t.follow(first + 98 * PERIOD, false);
    assert!(!t.open);
    assert_eq!(t.take_end(), Some((first, 98)));
    assert!(t.take_end().is_none(), "taken once");
    assert_eq!(words.len(), 98);
    assert_eq!(&words[..2], &[0x100, 0x101]);
    assert_eq!(&words[63..66], &[0x13F, 0x200, 0x201]);
    assert_eq!(&words[96..], &[0, 0]);
    assert_eq!((t.windows, t.n_bursts, t.n_sent), (1, 1, 98));
}

/// A refill in progress raises no request. Vector 3 entering late, at 29 words, takes the FIFO over half with its first
/// group of four, and the sample before its second group brings it back to 32; the request stays down until the
/// refill's 32nd word and rises again at the sample that leaves 32 words. A refill completed with the FIFO still at
/// half or below raises it at once.
#[test]
fn a_refill_in_progress_raises_no_request() {
    let mut t = mfi_tx();
    for k in 0..64u16 {
        t.write(k);
    }
    assert!(t.refilled(), "the ahead-write's 64 words stand at a half's boundary");
    let _ = t.follow(0, true);
    let first = tx::FIRST_SAMPLE * PERIOD;
    // the request rises at the 32nd sample; v3 runs three samples late
    assert_eq!(t.due(), first + 31 * PERIOD);
    t.take_to(first + 34 * PERIOD, &mut |_| {});
    assert_eq!((t.ring.count(), t.request()), (29, true));
    // its first group of four: over half, the request down
    for k in 0..4u16 {
        t.write(0x100 + k);
    }
    assert_eq!((t.ring.count(), t.request(), t.refilled()), (33, false, false));
    // the sample before its second group: 32 words, and still no request -- the refill runs
    t.take_to(first + 35 * PERIOD, &mut |_| {});
    assert_eq!(t.ring.count(), 32);
    assert!(!t.request(), "a refill in progress raises no request");
    assert_eq!(t.due(), u64::MAX, "only the refill's words re-arm it");
    // the rest of the refill: whole, and the request due at the sample that leaves 32 words
    for k in 4..32u16 {
        t.write(0x100 + k);
    }
    assert_eq!(
        (t.ring.count(), t.n_overflow, t.refilled(), t.request()),
        (60, 0, true, false)
    );
    assert_eq!(t.due(), t.sample_at(t.taken + 28 - 1));
    // a refill that completes with the FIFO at half or below raises it at once: v3 far behind, half its words written,
    // twenty samples taken, the other half
    t.take_to(first + 76 * PERIOD, &mut |_| {});
    assert_eq!((t.ring.count(), t.request()), (19, true));
    for k in 0..16u16 {
        t.write(0x200 + k);
    }
    assert_eq!((t.ring.count(), t.request()), (35, false));
    t.take_to(first + 96 * PERIOD, &mut |_| {});
    assert_eq!(
        (t.ring.count(), t.request()),
        (15, false),
        "under half, the refill not whole"
    );
    for k in 16..32u16 {
        t.write(0x200 + k);
    }
    assert_eq!((t.ring.count(), t.refilled(), t.request()), (31, true, true));
    // a refill begun and left: no request while it is not whole, the FIFO run dry
    t.write(0x300);
    t.take_to(first + 136 * PERIOD, &mut |_| {});
    assert_eq!((t.ring.count(), t.n_underrun, t.request()), (0, 8, false));
    assert_eq!(t.n_overflow, 0);
}

/// The lead is the board's radio chain's: a window's samples start that many sample periods after it opens, the first
/// chain's by [`Mfi::new`]. The section keeps the lead as a fact, so a machine of another chain refuses the first's
/// state.
#[test]
fn the_lead_is_the_radio_chains() {
    let (first, other) = (mfi_tx(), MfiTx::new(26_000_000, 13_000_000, 109));
    assert_eq!((first.lead, other.lead), (118, 109));
    for mut t in [first, other] {
        let lead = t.lead;
        assert!(t.follow(5_000, true));
        assert_eq!(t.sample_at(0), 5_000 + lead * PERIOD);
        assert_eq!(t.sample_at(3), 5_000 + (lead + 3) * PERIOD);
    }
    assert_eq!(Mfi::new(DSP).tx.lead, tx::FIRST_SAMPLE);
    let bytes = save(tx::SECTION.name, &mut mfi_tx()).unwrap();
    let mut other = MfiTx::new(26_000_000, 13_000_000, 109);
    assert!(
        load(tx::SECTION.name, &mut other, &bytes).is_err(),
        "a fact compared on load"
    );
    assert!(load(tx::SECTION.name, &mut mfi_tx(), &bytes).is_ok());
}

/// A word's sample: I the low byte, Q the high one, both signed.
#[test]
fn a_words_sample_is_q_high_i_low() {
    assert_eq!(tx::word_iq(0xC040), (0x40, -0x40));
    assert_eq!(tx::word_iq(0x0101), (1, 1));
    assert_eq!(tx::word_iq(0x7F80), (-128, 127));
}

/// Through the block: the DSP's `MFITXSR` writes fill the FIFO and its `MFIRCSR` bit 10 empties it; the MCU's writes
/// (which the firmware never makes) do neither; the request reaches vector 3's line; the UPP's reset empties it.
#[test]
fn the_block_hands_the_dsps_samples_to_the_fifo() {
    let mut m = Mfi::new(DSP);
    let mut fx = Effects::default();
    let mut nothing = NoTarget;
    m.write_bus(&access(tx::TXSR, DSP, 10), 0x1234, &mut fx, &mut nothing);
    m.write_bus(&access(tx::TXSR, MasterId::MCU, 11), 0x5678, &mut fx, &mut nothing);
    assert_eq!(m.tx.ring.count(), 1, "the MCU's write is not the DSP's");
    m.write_bus(&access(tx::RCSR, DSP, 12), 0x0100, &mut fx, &mut nothing);
    assert_eq!(m.tx.ring.count(), 1, "bit 8 alone keeps it");
    m.write_bus(&access(tx::RCSR, DSP, 13), 0x0400, &mut fx, &mut nothing);
    assert_eq!(m.tx.ring.count(), 0);
    let _ = m.tx.follow(100, true);
    assert!(m.tx_request(), "an empty FIFO in a window");
    // the flush is a command, not kept: MFIRCSR reads bit 10 clear, and the receive window's read-modify-write of bit 8
    // empties nothing
    assert_eq!(m.latches.latch_at(tx::RCSR), Some(0x0000));
    m.write_bus(&access(tx::TXSR, DSP, 14), 0x1111, &mut fx, &mut nothing);
    let rcsr = m.latches.latch_at(tx::RCSR).unwrap();
    m.write_bus(
        &access(tx::RCSR, DSP, 15),
        u32::from(rcsr | 0x0100),
        &mut fx,
        &mut nothing,
    );
    assert_eq!(
        m.tx.ring.count(),
        1,
        "the window's start keeps the ahead-written samples"
    );
    assert_eq!(m.latches.latch_at(tx::RCSR), Some(0x0100));
    let mut cx = ngfxe_emu_core::Ctx::new("t");
    ngfxe_emu_bus::Device::reset(&mut m, ngfxe_emu_core::ResetKind::PowerOn, &mut cx);
    assert!(!m.tx.open && !m.tx_request());
}

/// The section round-trips a running window; another saves differently.
#[test]
fn the_tx_section() {
    let mut t = mfi_tx();
    for k in 0..40u16 {
        t.write(k);
    }
    let _ = t.follow(500, true);
    t.take_to(500 + (tx::FIRST_SAMPLE + 5) * PERIOD, &mut |_| {});
    let bytes = save(tx::SECTION.name, &mut t).unwrap();
    let mut back = mfi_tx();
    load(tx::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, t);
    assert_ne!(save(tx::SECTION.name, &mut mfi_tx()).unwrap(), bytes);
    let mut s = String::new();
    t.report(&mut s).unwrap();
    assert!(s.contains("1 window(s) (one running)"), "{s}");
}

// --- the TX FSM --------------------------------------------------------------------------------------------------------

/// An RF-bus write of `data` to register `reg`.
const fn rf(reg: u32, data: u32) -> u32 {
    (1 << 31) | (1 << 27) | (reg << 21) | (data << 5) | 0x1E
}

/// A wait of `clocks` system clocks.
const fn wait(clocks: u32) -> u32 {
    (clocks << 5) | 0x0B
}

/// An event with id `id`.
const fn event(id: u32) -> u32 {
    (id << 21) | 0x07
}

/// The die's side of the bus: every transfer, in order.
#[derive(Default)]
struct Die(Vec<(u8, u8, u32)>);

impl RfBusTarget for Die {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.push((addr, bits, data));
        None
    }
}

/// Runs every entry due by `now`.
fn run_to(f: &mut Fsm, now: u64, die: &mut Die) -> usize {
    let mut n = 0;
    while f.step(now, die).is_some() {
        n += 1;
    }
    n
}

/// The TX FSM's run: loaded through `MFITXPTR` at `0x40`, started by bit 8 at the write's tick, its entries at once to
/// its first event, then on at each edge of the TX line (the window's opening, its end), and stopped by bit 0; the RX
/// FSM beside it untouched.
#[test]
fn the_tx_fsm_runs_between_the_tx_lines_edges() {
    let mut f = Fsm::new(26_000_000, 13_000_000);
    let program = [
        rf(7, 0x062E),
        wait(120),
        event(3),
        wait(768),
        event(3),
        rf(7, 0x000E),
        event(7),
    ];
    for (k, &w) in program.iter().enumerate() {
        f.write(fsm::FPRAR, fsm::TX_BASE + k as u16, 0);
        f.write(fsm::TXPTR, w as u16, 0);
        f.write(fsm::TXPTR, (w >> 16) as u16, 0);
    }
    let mut die = Die::default();
    f.write(fsm::FSMCR, fsm::CR_TX_START, 1_000);
    assert_eq!((f.tx, f.tx_pc, f.next()), (RUN, fsm::TX_BASE, Some(1_000)));
    assert_eq!(f.rx, IDLE, "the RX FSM not started");
    assert_eq!(run_to(&mut f, 1_000, &mut die), 2);
    assert_eq!(die.0, [(7 << 1, 16, 0x062E)]);
    assert_eq!(f.next(), Some(1_240), "120 system clocks later");
    let _ = run_to(&mut f, 1_240, &mut die);
    assert_eq!((f.tx, f.next()), (TX_EDGE, None));
    // the line as it was changes nothing; its rise sends the run on at its tick
    f.tx_line(false, 2_000);
    assert_eq!(f.tx, TX_EDGE);
    f.tx_line(true, 3_000);
    assert_eq!((f.tx, f.next()), (RUN, Some(3_000)));
    let _ = run_to(&mut f, 3_000 + 1_536, &mut die);
    assert_eq!(f.tx, TX_EDGE, "at the second event");
    // the window's end sends it on: the power-down, then the last event
    f.tx_line(false, 20_000);
    let _ = run_to(&mut f, 20_000, &mut die);
    assert_eq!(die.0[1], (7 << 1, 16, 0x000E));
    assert_eq!(f.tx, TX_EDGE);
    assert_eq!(
        (f.n_tx_starts, f.n_tx_rf, f.n_tx_waits, f.n_tx_events, f.n_tx_resumed),
        (1, 2, 2, 3, 2)
    );
    // bit 0 stops it
    f.write(fsm::FSMCR, fsm::CR_TX_STOP, 30_000);
    assert_eq!((f.tx, f.tx_pc), (IDLE, fsm::TX_BASE));
    let mut s = String::new();
    f.report(&mut s).unwrap();
    assert!(
        s.contains("the TX FSM stopped at entry 0x40: 1 start(s), 2 RF-bus write(s)"),
        "{s}"
    );
}

/// Both FSMs running: the earlier entry first, the RX FSM's on a tie (the whole RX program here, its entries all due
/// at once, and its run off its space's end), then the TX FSM's; a TX run with no event stops at the memory's end.
#[test]
fn both_fsms_step_in_time_order() {
    let mut f = Fsm::new(26_000_000, 13_000_000);
    f.write(fsm::FPRAR, 0, 0);
    f.write(fsm::RXPTR, rf(2, 1) as u16, 0);
    f.write(fsm::RXPTR, (rf(2, 1) >> 16) as u16, 0);
    f.write(fsm::FPRAR, fsm::TX_BASE, 0);
    f.write(fsm::TXPTR, rf(3, 2) as u16, 0);
    f.write(fsm::TXPTR, (rf(3, 2) >> 16) as u16, 0);
    f.write(fsm::FSMCR, fsm::CR_TX_START | fsm::CR_RX_START, 50);
    let mut die = Die::default();
    let mut entries = Vec::new();
    while let Some(s) = f.step(50, &mut die) {
        entries.push(s.entry);
    }
    let want: Vec<u16> = (0..fsm::TX_END).collect();
    assert_eq!(entries, want, "the RX program, then the TX program");
    assert_eq!((f.rx, f.n_off_end, f.tx, f.n_tx_off_end), (IDLE, 1, IDLE, 1));
    assert_eq!(die.0, [(2 << 1, 16, 1), (3 << 1, 16, 2)]);
}
