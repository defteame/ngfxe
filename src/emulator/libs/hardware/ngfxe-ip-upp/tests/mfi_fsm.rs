// SPDX-License-Identifier: MPL-2.0

//! The MFI's FSMs (`ngfxe_ip_upp::mfi::fsm`): the program memory as the builds' code writes it, an entry's reading, the
//! RX FSM's run (its start and stop, waits, events, the strobe, the window's close, the program's end), the events'
//! interrupts and `MFIFSMCR`'s run bits through the block, and the section. Every program here is synthetic.

use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AccessKind, AddrSpace, Effects, MasterId, Origin, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::clock;
use ngfxe_ip_upp::mfi::fsm::{
    self, Fsm, FsmFacts, IDLE, Op, RUN, RX_CLOSE, RX_DONE, RX_STROBE, Raised, RunEnd, RxPc, TxRun, Wait,
};
use ngfxe_ip_upp::mfi::{self, Mfi, NoTarget};
use ngfxe_ip_upp::scu::RfBusTarget;

/// The DSP's bus master (the UPP node's).
const DSP: MasterId = MasterId(2);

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

/// The side of a die that takes whole words: every word, in order.
#[derive(Default)]
struct WordDie(Vec<u32>);

impl RfBusTarget for WordDie {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        panic!("a frame with an address field: {addr:02X}, {bits} bits, {data:06X}")
    }

    fn takes_words(&self) -> bool {
        true
    }

    fn word(&mut self, word: u32) {
        self.0.push(word);
    }
}

/// An entry that sends the whole word `w`.
const fn whole(w: u32) -> u32 {
    (1 << 31) | (w << 5) | 0x1E
}

/// A line or wait entry: its value in bits 31–21, its argument in bits 20–5.
const fn line(value: u32, argument: u32) -> u32 {
    (value << 21) | (argument << 5) | 0x1F
}

/// An FSM on the UPP's clocks: 26 MHz machine ticks, the 13 MHz system clock.
fn fsm() -> Fsm {
    Fsm::new(26_000_000, 13_000_000)
}

/// Loads `program` from entry 0 as the builds' code does.
fn load_program(f: &mut Fsm, program: &[u32]) {
    for (k, &w) in program.iter().enumerate() {
        f.write(fsm::FPRAR, k as u16, 0);
        f.write(fsm::RXPTR, w as u16, 0);
        f.write(fsm::RXPTR, (w >> 16) as u16, 0);
    }
}

/// Runs every entry due by `now`.
fn run_to(f: &mut Fsm, now: u64, die: &mut Die) -> Vec<fsm::Stepped> {
    let mut out = Vec::new();
    while let Some(s) = f.step(now, die) {
        out.push(s);
    }
    out
}

/// The entries decode as the builds' programs lay them out: the AGC's gain entry the way the code builds it,
/// `(word << 5) | 0x1E` and `(word >> 11) | 0x44D << 5`.
#[test]
fn the_entries_read_as_the_programs_lay_them_out() {
    let word = 0x8005u32;
    let lo = (word << 5 | 0x1E) & 0xFFFF;
    let hi = (word >> 11) | (0x44D << 5);
    assert_eq!(Op::of((hi << 16) | lo), Op::Rf { reg: 13, data: 0x8005 });
    assert_eq!(Op::of(rf(2, 0x6801)), Op::Rf { reg: 2, data: 0x6801 });
    assert_eq!(Op::of(wait(1_536)), Op::Wait { clocks: 1_536 });
    assert_eq!(Op::of(event(1)), Op::Event { id: 1 });
    assert_eq!(Op::of(event(2) | (0x70 << 21)), Op::Event { id: 2 });
    // a write without bits 31 and 27 (a DBUS command), and the other codes
    assert_eq!(Op::of(0x0560_015E), Op::Other { code: 0x1E });
    assert_eq!(Op::of(0x0160_001F), Op::Other { code: 0x1F });
    // the builds' RF-bus entries (the TX program's register 7, 21, 3 and 1 entries as measured); with bits 30-28 not
    // all clear an entry is no write (the word a call on family A takes from the builder's unwritten table)
    assert_eq!(Op::of(0x88E0_C5DE), Op::Rf { reg: 7, data: 0x062E });
    assert_eq!(Op::of(0x8AA4_045E), Op::Rf { reg: 21, data: 0x2022 });
    assert_eq!(Op::of(0x887B_DC3E), Op::Rf { reg: 3, data: 0xDEE1 });
    assert_eq!(Op::of(0x883F_FB7E), Op::Rf { reg: 1, data: 0xFFDB });
    assert_eq!(Op::of(0xD91A_F41E), Op::Other { code: 0x1E });
    for bits in [0b1_1001u32, 0b1_0101, 0b1_0011, 0b1_1111] {
        assert_eq!(Op::of(bits << 27 | 0x1E), Op::Other { code: 0x1E }, "{bits:05b}");
    }
}

/// The memory takes an entry's low half first, its address from `MFIFPRAR` (each write of it restarting the halves).
#[test]
fn the_program_memory_takes_the_low_half_first() {
    let mut f = fsm();
    load_program(&mut f, &[rf(2, 0x6801), wait(24)]);
    assert_eq!(f.program[0], rf(2, 0x6801));
    assert_eq!(f.program[1], wait(24));
    // the TX program's port writes the same memory at its own addresses
    f.write(fsm::FPRAR, 0x40, 0);
    f.write(fsm::TXPTR, 0x1234, 0);
    f.write(fsm::FPRAR, 0x40, 0);
    f.write(fsm::TXPTR, 0xABCD, 0);
    f.write(fsm::TXPTR, 0x0001, 0);
    assert_eq!(f.program[0x40], 0x0001_ABCD, "the address restarts the halves");
}

/// The program memory's RF-bus words to one register, by range: the last one a range's run leaves the register holding,
/// and whether a range writes a word; other registers' writes, waits and events, and an entry with bits 30–28 set are
/// no RF-bus writes; a range past the memory's end is cut at it.
#[test]
fn the_program_memory_names_its_rf_words() {
    let mut f = fsm();
    // a receive program: the band three times, another register between
    load_program(
        &mut f,
        &[
            rf(2, 0x6001),
            rf(21, 0x0022),
            rf(2, 0x6801),
            wait(24),
            event(1),
            rf(2, 0x6003),
        ],
    );
    // a transmit program: a band word of its own, then another register
    for (k, w) in [rf(2, 0x4003), rf(7, 0x0002), rf(2, 0x6801) | (0b011 << 28)]
        .into_iter()
        .enumerate()
    {
        f.write(fsm::FPRAR, fsm::TX_BASE + k as u16, 0);
        f.write(fsm::TXPTR, w as u16, 0);
        f.write(fsm::TXPTR, (w >> 16) as u16, 0);
    }
    assert_eq!(
        f.rf_last(0, fsm::TX_BASE, 2),
        Some(0x6003),
        "the receive program's last band word"
    );
    assert_eq!(
        f.rf_last(fsm::TX_BASE, fsm::TX_END, 2),
        Some(0x4003),
        "bits 30-28 set: no RF-bus write"
    );
    assert_eq!(f.rf_last(0, 2, 2), Some(0x6001));
    assert_eq!(f.rf_last(0, fsm::TX_BASE, 7), None);
    assert_eq!(f.rf_last(fsm::TX_BASE, fsm::TX_END, 7), Some(0x0002));
    assert!(f.rf_writes(fsm::TX_BASE, fsm::TX_END, 2, 0x4003));
    assert!(
        !f.rf_writes(0, fsm::TX_BASE, 2, 0x4003),
        "a word of the transmit program's own"
    );
    assert!(f.rf_writes(0, fsm::TX_BASE, 2, 0x6801));
    assert!(!f.rf_writes(fsm::TX_BASE, fsm::TX_END, 2, 0x6801));
    assert!(
        !f.rf_writes(0, fsm::TX_BASE, 2, 0x0022),
        "register 21's word is not register 2's"
    );
    assert_eq!(
        f.rf_last(fsm::TX_BASE, 0x400, 2),
        Some(0x4003),
        "cut at the memory's end"
    );
    assert_eq!(f.rf_last(0x400, 0x500, 2), None);
    assert_eq!(f.rf_last(5, 2, 2), None, "an empty range");
}

/// The RX FSM's run: started by bit 10 at the write's tick, its entries at once up to the first event (the band),
/// a wait moving the next entry by its system clocks (2 machine ticks each); at the event it waits for the RX strobe,
/// and from the strobe's tick goes on; bit 2 stops it, and a start runs from entry 0 again.
#[test]
fn the_rx_fsm_runs_to_its_events_and_goes_on_at_the_strobe() {
    let mut f = fsm();
    load_program(
        &mut f,
        &[
            rf(2, 0x6801),
            wait(24),
            event(1),
            wait(60),
            rf(13, 0x8000),
            wait(1_536),
            rf(13, 0x8005),
            event(1),
        ],
    );
    let mut die = Die::default();
    assert_eq!(f.next(), None, "stopped");
    f.write(fsm::FSMCR, fsm::CR_RX_START, 1_000);
    assert_eq!((f.rx, f.next()), (RUN, Some(1_000)));
    let s = run_to(&mut f, 1_000, &mut die);
    assert_eq!(s.len(), 2, "the band and the wait at the start");
    assert_eq!(die.0, [(2 << 1, 16, 0x6801)]);
    assert_eq!(f.next(), Some(1_048), "24 system clocks later");
    let _ = run_to(&mut f, 1_048, &mut die);
    assert_eq!(f.rx, RX_STROBE, "at the event");
    assert_eq!(f.next(), None);
    // a strobe count that does not move sends nothing on; a new strobe does, at its tick
    f.strobe(0, 2_000);
    assert_eq!(f.rx, RX_STROBE);
    f.strobe(1, 5_000);
    assert_eq!((f.rx, f.next()), (RUN, Some(5_000)));
    let _ = run_to(&mut f, 5_000, &mut die);
    assert_eq!(f.next(), Some(5_120), "60 system clocks");
    let _ = run_to(&mut f, 5_119, &mut die);
    assert_eq!(die.0.len(), 1, "not before its time");
    let _ = run_to(&mut f, 5_120, &mut die);
    assert_eq!(die.0[1], (13 << 1, 16, 0x8000));
    let _ = run_to(&mut f, 5_120 + 3_072, &mut die);
    assert_eq!(die.0[2], (13 << 1, 16, 0x8005));
    assert_eq!(f.rx, RX_STROBE);
    assert_eq!(
        (f.n_starts, f.n_rf, f.n_waits, f.n_events, f.n_resumed, f.n_other),
        (1, 3, 3, 2, 1, 0)
    );
    // bit 2 stops it; a start runs from entry 0
    f.write(fsm::FSMCR, fsm::CR_RX_STOP, 9_000);
    assert_eq!((f.rx, f.pc), (IDLE, 0));
    f.write(fsm::FSMCR, fsm::CR_RX_START, 9_500);
    let _ = run_to(&mut f, 9_500, &mut die);
    assert_eq!(die.0[3], (2 << 1, 16, 0x6801));
}

/// The entries it does not execute are counted, and a run with no event stops at the RX program space's end.
#[test]
fn a_run_with_no_event_stops_at_the_program_spaces_end() {
    let mut f = fsm();
    load_program(&mut f, &[0x0160_001F, 0x0560_015E, rf(21, 0x2028)]);
    f.write(fsm::FSMCR, fsm::CR_RX_START, 0);
    let mut die = Die::default();
    let s = run_to(&mut f, 0, &mut die);
    assert_eq!(s.len(), usize::from(fsm::TX_BASE));
    assert_eq!(die.0, [(21 << 1, 16, 0x2028)]);
    assert_eq!((f.rx, f.n_off_end), (IDLE, 1));
    // the zeroed entries are codes 0: not executed
    assert_eq!(f.n_other, u64::from(fsm::TX_BASE) - 1);
}

/// Through the block: a DSP write of the FSMs' registers reaches them at the access's machine tick; an MCU write
/// (which the firmware never makes) does not; the UPP's reset stops the run and keeps the memory.
#[test]
fn the_block_hands_the_dsps_writes_to_the_fsms() {
    let mut m = Mfi::new(DSP);
    let mut fx = Effects::default();
    let mut nothing = NoTarget;
    let access = |off: u32, master: MasterId, tick: u64| {
        let ctx = AccessCtx {
            master,
            origin: Origin::default(),
            attrs: AccessAttrs::CPU,
            time: clock::time(tick),
        };
        Access::new(&ctx, AddrSpace::Io, off, Width::W16, AccessKind::Write)
    };
    let w = rf(2, 0x6801);
    for (off, v) in [(fsm::FPRAR, 0u32), (fsm::RXPTR, w & 0xFFFF), (fsm::RXPTR, w >> 16)] {
        m.write_bus(&access(off, DSP, 10), v, &mut fx, &mut nothing);
    }
    assert_eq!(m.fsm.program[0], w);
    m.write_bus(&access(fsm::FSMCR, MasterId::MCU, 20), 0x400, &mut fx, &mut nothing);
    assert_eq!(m.fsm.rx, IDLE, "the MCU's write is not the DSP's");
    m.write_bus(&access(fsm::FSMCR, DSP, 30), 0x400, &mut fx, &mut nothing);
    assert_eq!((m.fsm.rx, m.fsm.next()), (RUN, Some(30)));
    let mut cx = ngfxe_emu_core::Ctx::new("t");
    ngfxe_emu_bus::Device::reset(&mut m, ngfxe_emu_core::ResetKind::PowerOn, &mut cx);
    assert_eq!(m.fsm.rx, IDLE);
    assert_eq!(m.fsm.program[0], w, "the memory kept");
}

/// An event with bit 27 is the program's end: the run stops there, and `MFIFSMCR` reads bit 10 (whether the RX FSM
/// runs) clear; the other bits as written.
#[test]
fn an_event_with_bit_27_ends_the_run() {
    let mut f = fsm();
    load_program(&mut f, &[event(1), wait(12), event(0) | fsm::EVENT_END, rf(2, 0x6801)]);
    assert_eq!(
        f.control(0x0400),
        0x0000,
        "a latch of 0x400 reads clear while the FSM is stopped"
    );
    f.write(fsm::FSMCR, fsm::CR_RX_START, 0);
    assert_eq!(f.control(0x0400), 0x0400);
    assert_eq!(f.control(0x0005), 0x0405, "the other bits as written");
    let mut die = Die::default();
    let _ = run_to(&mut f, 0, &mut die);
    assert_eq!(f.rx, RX_STROBE, "waits at the first event");
    assert_eq!(f.control(0), 0x0400, "a run waiting at an event runs");
    f.strobe(1, 100);
    let _ = run_to(&mut f, 124, &mut die);
    assert_eq!(
        (f.rx, f.pc, f.n_ends),
        (IDLE, 3, 1),
        "stopped at the end, the entry after it not run"
    );
    assert!(die.0.is_empty());
    assert_eq!(f.control(0x0400), 0x0000);
}

/// A run waiting at an event goes on at the receive window's close as at a strobe; an open window, or a close with no
/// run waiting, sends nothing on.
#[test]
fn the_windows_close_sends_a_waiting_run_on() {
    let mut f = fsm();
    load_program(
        &mut f,
        &[
            event(1),
            rf(13, 0x8000),
            event(1),
            rf(2, 0xFFFF),
            event(2) | fsm::EVENT_END,
        ],
    );
    f.rx_window(true, 10);
    f.write(fsm::FSMCR, fsm::CR_RX_START, 20);
    let mut die = Die::default();
    let _ = run_to(&mut f, 20, &mut die);
    f.rx_window(true, 30);
    assert_eq!(f.rx, RX_STROBE, "the window still open");
    f.strobe(1, 40);
    let _ = run_to(&mut f, 40, &mut die);
    assert_eq!(
        (f.rx, die.0.len()),
        (RX_STROBE, 1),
        "the strobe sent it to the second event"
    );
    f.rx_window(false, 500);
    assert_eq!((f.rx, f.next(), f.n_closed), (RUN, Some(500), 1));
    let _ = run_to(&mut f, 500, &mut die);
    assert_eq!(die.0[1], (2 << 1, 16, 0xFFFF));
    assert_eq!((f.rx, f.n_ends), (IDLE, 1));
    f.rx_window(true, 600);
    f.rx_window(false, 700);
    assert_eq!((f.rx, f.n_closed), (IDLE, 1), "no run waiting");
}

/// Past its window's close a run's later events raise and the run goes on to its end, in the window's frame (RH-19
/// 06.31's three-event packet program); a two-event program keeps today's states, run after the close and no mark.
#[test]
fn past_its_windows_close_a_run_goes_on_to_its_end() {
    let three = [
        event(1),
        wait(100),
        event(1),
        rf(13, 0x4708),
        event(1),
        rf(13, 0x0888),
        wait(7296),
        event(0) | (3 << 25) | fsm::EVENT_END,
    ];
    let mut f = fsm();
    load_program(&mut f, &three);
    let mut die = Die::default();
    f.write(fsm::FSMCR, fsm::CR_RX_START, 0);
    let _ = run_to(&mut f, 0, &mut die);
    assert_eq!(
        (f.rx, f.pc),
        (RX_STROBE, 1),
        "the first event waits for the window's opening"
    );
    f.rx_window(true, 1_000);
    f.strobe(1, 1_000);
    let _ = run_to(&mut f, 1_200, &mut die);
    assert_eq!((f.rx, f.pc), (RX_STROBE, 3), "the second for its close");
    f.rx_window(false, 6_000);
    assert_eq!(f.rx, RX_DONE, "an event comes before the end: marked");
    let stepped = run_to(&mut f, 6_000 + 14_592, &mut die);
    let raised: Vec<_> = stepped.iter().filter_map(fsm::Stepped::raised).collect();
    assert_eq!(
        raised,
        vec![Raised::Rx(1), Raised::Rx(0)],
        "the third event raised, then the end"
    );
    assert_eq!(
        (f.rx, f.n_ends, f.control(0x0400) & fsm::CR_RX_START),
        (IDLE, 1, 0),
        "ended in its frame"
    );
    assert_eq!(die.0, vec![(13 << 1, 16, 0x4708), (13 << 1, 16, 0x0888)]);
    // the next strobe finds no run to send on
    f.strobe(2, 120_000);
    assert_eq!(f.rx, IDLE);

    // two events: the close sends the run on unmarked, as before
    let two = [
        event(1),
        rf(13, 0x8000),
        event(1),
        rf(2, 0xFFFF),
        event(2) | fsm::EVENT_END,
    ];
    let mut g = fsm();
    load_program(&mut g, &two);
    g.write(fsm::FSMCR, fsm::CR_RX_START, 0);
    let _ = run_to(&mut g, 0, &mut die);
    g.rx_window(true, 1_000);
    g.strobe(1, 1_000);
    let _ = run_to(&mut g, 1_000, &mut die);
    g.rx_window(false, 6_000);
    assert_eq!(g.rx, RUN, "no event before the end: no mark");
    let _ = run_to(&mut g, 6_000, &mut die);
    assert_eq!((g.rx, g.n_ends), (IDLE, 1));
}

/// A program that measures in steps, an event with id 2 between them (NHM-7 06.20's: events 13, 2, 2 and 1, the end):
/// the window's close sends the run on to its next event, where it waits with the working gain in the die. The words
/// past it, the power-down's among them, come with the next strobes, or never when the DSP starts the program anew.
#[test]
fn a_measurement_s_run_waits_at_its_next_step() {
    let steps = [
        rf(13, 0x0024),
        event(13),
        wait(1_200),
        event(2),
        rf(13, 0x0025),
        wait(264),
        rf(13, 0x8025),
        event(2),
        rf(13, 0x8119),
        event(1),
        rf(13, 0x04E1),
        event(0) | (3 << 25) | fsm::EVENT_END,
    ];
    let mut f = fsm();
    load_program(&mut f, &steps);
    let mut die = Die::default();
    f.write(fsm::FSMCR, fsm::CR_RX_START, 0);
    let _ = run_to(&mut f, 0, &mut die);
    f.rx_window(true, 1_000);
    f.strobe(1, 1_000);
    let _ = run_to(&mut f, 3_400, &mut die);
    assert_eq!((f.rx, f.pc), (RX_STROBE, 4), "the second event, in the window");
    f.rx_window(false, 17_000);
    assert_eq!(f.rx, RUN, "a step of the measurement: no mark");
    let stepped = run_to(&mut f, 60_000, &mut die);
    let raised: Vec<_> = stepped.iter().filter_map(fsm::Stepped::raised).collect();
    assert_eq!(raised, vec![Raised::Rx(2)], "one event on");
    assert_eq!((f.rx, f.pc), (RX_STROBE, 8), "and there it waits");
    let gains = |d: &Die| d.0.iter().map(|w| w.2).collect::<Vec<_>>();
    assert_eq!(gains(&die), vec![0x0024, 0x0025, 0x8025], "the working gain stands");

    // not started anew: a step a strobe, to the program's end
    f.strobe(2, 120_000);
    let _ = run_to(&mut f, 120_000, &mut die);
    assert_eq!((f.rx, f.pc, f.n_ends), (RX_STROBE, 10, 0));
    f.strobe(3, 240_000);
    let _ = run_to(&mut f, 240_000, &mut die);
    assert_eq!((f.rx, f.n_ends), (IDLE, 1));
    assert_eq!(gains(&die), vec![0x0024, 0x0025, 0x8025, 0x8119, 0x04E1]);
}

/// `0x0180001F` waits for the window's close (NHM-7 06.20's measuring program, shortened): after a short window the
/// close sends the run on and the power-down follows at once, as before; in a window kept open across frames (the
/// FCCH search) the next frame's strobe takes the run to it, and the power-down waits for the close, the working gain
/// standing.
#[test]
fn the_power_down_waits_for_the_windows_close() {
    let program = [
        event(1),
        rf(13, 0x0025),
        wait(768),
        rf(13, 0x8019),
        event(1),
        fsm::WAIT_CLOSE,
        rf(13, 0x0025),
        rf(2, 0xFFFF),
        rf(13, 0x04E1),
        event(0) | fsm::EVENT_END,
    ];
    let gains = |d: &Die| d.0.iter().map(|w| w.2).collect::<Vec<_>>();
    // a short window: closed before the next strobe
    let mut f = fsm();
    load_program(&mut f, &program);
    let mut die = Die::default();
    f.write(fsm::FSMCR, fsm::CR_RX_START, 0);
    let _ = run_to(&mut f, 0, &mut die);
    f.rx_window(true, 1_000);
    f.strobe(1, 1_000);
    let _ = run_to(&mut f, 5_000, &mut die);
    assert_eq!((f.rx, f.pc), (RX_STROBE, 5));
    f.rx_window(false, 11_000);
    let _ = run_to(&mut f, 11_000, &mut die);
    assert_eq!((f.rx, f.n_ends), (IDLE, 1), "on to the end at the close");
    assert_eq!(gains(&die), vec![0x0025, 0x8019, 0x0025, 0xFFFF, 0x04E1]);
    assert_eq!(f.n_other, 1, "the wait passed, not executed: no window open");

    // a search: the window stays open over the next frame's strobe
    let mut g = fsm();
    load_program(&mut g, &program);
    let mut die = Die::default();
    g.write(fsm::FSMCR, fsm::CR_RX_START, 0);
    let _ = run_to(&mut g, 0, &mut die);
    g.rx_window(true, 1_000);
    g.strobe(1, 1_000);
    let _ = run_to(&mut g, 5_000, &mut die);
    g.strobe(2, 121_000);
    let _ = run_to(&mut g, 121_000, &mut die);
    assert_eq!((g.rx, g.pc), (RX_CLOSE, 6), "waits at 0x0180001F");
    assert_eq!(g.next(), None);
    g.strobe(3, 241_000);
    let _ = run_to(&mut g, 241_000, &mut die);
    assert_eq!(
        gains(&die),
        vec![0x0025, 0x8019],
        "the working gain stands over the strobes"
    );
    assert_eq!(
        g.control(0x0400) & fsm::CR_RX_START,
        fsm::CR_RX_START,
        "the run still counts as running"
    );
    g.rx_window(false, 3_000_000);
    assert_eq!((g.rx, g.next(), g.n_closed), (RUN, Some(3_000_000), 1));
    let _ = run_to(&mut g, 3_000_000, &mut die);
    assert_eq!((g.rx, g.n_ends), (IDLE, 1));
    assert_eq!(gains(&die), vec![0x0025, 0x8019, 0x0025, 0xFFFF, 0x04E1]);
}

/// Through the block: the DSP's read of `MFIFSMCR` has bits 10 and 8 from the FSMs' runs.
#[test]
fn the_block_reads_the_fsms_runs_in_mfifsmcr() {
    let mut m = Mfi::new(DSP);
    let mut fx = Effects::default();
    let mut nothing = NoTarget;
    let at = |off: u32, master: MasterId, tick: u64, kind: AccessKind| {
        let ctx = AccessCtx {
            master,
            origin: Origin::default(),
            attrs: AccessAttrs::CPU,
            time: clock::time(tick),
        };
        Access::new(&ctx, AddrSpace::Io, off, Width::W16, kind)
    };
    for (off, v) in [
        (fsm::FPRAR, 0u32),
        (fsm::RXPTR, event(0) & 0xFFFF),
        (fsm::RXPTR, (event(0) | fsm::EVENT_END) >> 16),
    ] {
        m.write_bus(&at(off, DSP, 10, AccessKind::Write), v, &mut fx, &mut nothing);
    }
    m.write_bus(
        &at(fsm::FSMCR, DSP, 20, AccessKind::Write),
        0x400,
        &mut fx,
        &mut nothing,
    );
    let read = |m: &mut Mfi, master: MasterId| {
        let mut fx = Effects::default();
        ngfxe_emu_bus::Device::read(m, &at(fsm::FSMCR, master, 30, AccessKind::Read), &mut fx)
    };
    assert_eq!(read(&mut m, DSP), 0x400, "started");
    let _ = m.fsm.step(20, &mut Die::default());
    assert_eq!(m.fsm.rx, IDLE, "ended at its only entry");
    assert_eq!(read(&mut m, DSP), 0, "bit 10 clear: the run ended");
    assert_eq!(read(&mut m, MasterId::MCU), 0x400, "the MCU reads the latch");
    m.fsm.tx = RUN;
    assert_eq!(read(&mut m, DSP), 0x100, "bit 8: the TX FSM runs");
}

/// `MFIRXFSMPCR` as the chip states it. The UPP's latch: written `0x30`, a start still runs from entry 0, and a read
/// returns what was written. TIKU's program counter: written `0x30`, a start runs from there; read mid-run, the entry
/// the run executes next; at the run's end, 0 again, so the next start runs from entry 0; a stop sets it back to 0.
#[test]
fn mfirxfsmpcr_is_a_latch_or_the_rx_fsms_program_counter_as_the_chip_states() {
    let at = |off: u32, tick: u64, kind: AccessKind| {
        let ctx = AccessCtx {
            master: DSP,
            origin: Origin::default(),
            attrs: AccessAttrs::CPU,
            time: clock::time(tick),
        };
        Access::new(&ctx, AddrSpace::Io, off, Width::W16, kind)
    };
    let program = |m: &mut Mfi| {
        let mut fx = Effects::default();
        let mut nothing = NoTarget;
        let mut put = |k: u32, w: u32| {
            for (off, v) in [(fsm::FPRAR, k), (fsm::RXPTR, w & 0xFFFF), (fsm::RXPTR, w >> 16)] {
                m.write_bus(&at(off, 0, AccessKind::Write), v, &mut fx, &mut nothing);
            }
        };
        put(0, rf(2, 0x0001));
        put(1, event(0) | fsm::EVENT_END);
        put(0x30, rf(2, 0x0030));
        put(0x31, wait(12));
        put(0x32, event(4) | fsm::EVENT_END);
    };
    let write = |m: &mut Mfi, off: u32, v: u32, tick: u64| {
        m.write_bus(
            &at(off, tick, AccessKind::Write),
            v,
            &mut Effects::default(),
            &mut NoTarget,
        );
    };
    let read_pc =
        |m: &mut Mfi| ngfxe_emu_bus::Device::read(m, &at(fsm::RXPCR, 0, AccessKind::Read), &mut Effects::default());

    // the UPP's: a latch
    let mut upp = Mfi::new(DSP);
    assert_eq!(upp.fsm.facts, FsmFacts::UPP);
    program(&mut upp);
    write(&mut upp, fsm::RXPCR, 0x30, 10);
    write(&mut upp, fsm::FSMCR, u32::from(fsm::CR_RX_START), 10);
    let mut die = Die::default();
    let _ = run_to(&mut upp.fsm, 10, &mut die);
    assert_eq!(die.0, [(2 << 1, 16, 0x0001)], "the run from entry 0");
    assert_eq!(read_pc(&mut upp), 0x30, "the latch as written");

    // TIKU's: the program counter
    let tiku = FsmFacts {
        rx_pc: RxPc::ProgramCounter,
        ..FsmFacts::UPP
    };
    let mut m = Mfi::new(DSP).with_fsm_facts(tiku);
    program(&mut m);
    write(&mut m, fsm::RXPCR, 0x30, 10);
    assert_eq!(read_pc(&mut m), 0x30);
    write(&mut m, fsm::FSMCR, u32::from(fsm::CR_RX_START), 10);
    let mut die = Die::default();
    let first = m.fsm.step(10, &mut die).expect("an entry due");
    assert_eq!(
        (first.entry, die.0.clone()),
        (0x30, vec![(2 << 1, 16, 0x0030)]),
        "the run from 0x30"
    );
    let _ = m.fsm.step(10, &mut die);
    assert_eq!((m.fsm.rx, read_pc(&mut m)), (RUN, 0x32), "mid-run: the entry next");
    let _ = run_to(&mut m.fsm, 100, &mut die);
    assert_eq!((m.fsm.rx, read_pc(&mut m)), (IDLE, 0), "the end: back to 0");
    write(&mut m, fsm::FSMCR, u32::from(fsm::CR_RX_START), 200);
    let _ = run_to(&mut m.fsm, 200, &mut die);
    assert_eq!(die.0.last(), Some(&(2 << 1, 16, 0x0001)), "the next start from entry 0");
    write(&mut m, fsm::RXPCR, 0x31, 300);
    write(&mut m, fsm::FSMCR, u32::from(fsm::CR_RX_STOP), 300);
    assert_eq!(read_pc(&mut m), 0, "a stop sets it back to 0");
}

/// The control entry at a program's end, as the chip states it: the UPP's runs go on past it to the next event with bit
/// 27; TIKU's end there, the RX FSM's and the TX FSM's, with no event raised and the entries after it not run.
#[test]
fn a_control_entry_ends_the_run_where_the_chip_states_it() {
    let program = [
        rf(2, 1),
        fsm::CONTROL_END,
        wait(7_500),
        rf(2, 2),
        event(0) | fsm::EVENT_END,
    ];
    for (facts, ends) in [
        (FsmFacts::UPP, false),
        (
            FsmFacts {
                run_end: RunEnd::Control,
                ..FsmFacts::UPP
            },
            true,
        ),
    ] {
        // both FSMs on the same program, the TX FSM's at its own base
        let mut f = fsm();
        f.facts = facts;
        load_program(&mut f, &program);
        for (k, &w) in program.iter().enumerate() {
            f.program[usize::from(fsm::TX_BASE) + k] = w;
        }
        f.write(fsm::FSMCR, fsm::CR_RX_START | fsm::CR_TX_START, 0);
        let mut die = Die::default();
        let ran = run_to(&mut f, 0, &mut die);
        assert_eq!((f.rx == IDLE, f.tx == IDLE), (ends, ends), "{facts:?}");
        assert!(ran.iter().all(|s| s.raised().is_none()), "no event raised");
        let _ = run_to(&mut f, 100_000, &mut die);
        assert_eq!(die.0.len(), if ends { 2 } else { 4 }, "the writes after it");
        assert_eq!(
            (f.rx, f.tx, f.n_ends, f.n_tx_ends),
            (IDLE, IDLE, 1, 1),
            "each run ended once"
        );
    }
}

/// A later program in the same memory cannot extend the current receive window on a part whose
/// control entry ends the run. With the UPP rules that same entry is passed over.
#[test]
fn the_receive_window_looks_only_as_far_as_the_chips_run_end() {
    let program = [
        event(1),
        event(1),
        fsm::CONTROL_END,
        event(2),
        event(0) | fsm::EVENT_END,
    ];
    for (run_end, expected) in [(RunEnd::Control, RUN), (RunEnd::EventOnly, RX_DONE)] {
        let mut f = fsm();
        f.facts.run_end = run_end;
        load_program(&mut f, &program);
        let mut die = Die::default();
        f.write(fsm::FSMCR, fsm::CR_RX_START, 0);
        let _ = run_to(&mut f, 0, &mut die);
        f.rx_window(true, 1_000);
        f.strobe(1, 1_000);
        let _ = run_to(&mut f, 1_000, &mut die);
        assert_eq!((f.rx, f.pc), (RX_STROBE, 2));
        f.rx_window(false, 6_000);
        assert_eq!(f.rx, expected, "{run_end:?}");
        let _ = run_to(&mut f, 6_000, &mut die);
        assert_eq!((f.rx, f.n_ends), (IDLE, 1));
    }
}

/// The RX FSM's event raises its interrupt with its id in `MFIFSMIIDR` bits 7–4; the TX FSM's its own with its id in
/// bits 3–0, the other's bits kept. The DSP reads the id there, and its handler's `MFIFSMCR` ← 4 at the RX FSM's id 2
/// (the window's end) stops the run waiting at it, so bit 10 reads clear before the next strobe.
#[test]
fn the_rx_fsms_event_raises_with_its_id_in_mfifsmiidr() {
    let mut m = Mfi::new(DSP);
    let mut fx = Effects::default();
    let mut nothing = NoTarget;
    let at = |off: u32, tick: u64, kind: AccessKind| {
        let ctx = AccessCtx {
            master: DSP,
            origin: Origin::default(),
            attrs: AccessAttrs::CPU,
            time: clock::time(tick),
        };
        Access::new(&ctx, AddrSpace::Io, off, Width::W16, kind)
    };
    // the RX program: the measured gain, the window's end (id 2), an id-1 event; the TX program: an id-3 event
    let rx = [rf(13, 0x8001), event(2), event(1), rf(2, 0xFEFF)];
    let tx = [event(3)];
    let words = rx
        .iter()
        .enumerate()
        .map(|(k, &w)| (k as u16, fsm::RXPTR, w))
        .chain(tx.iter().map(|&w| (fsm::TX_BASE, fsm::TXPTR, w)));
    for (entry, port, w) in words {
        m.write_bus(
            &at(fsm::FPRAR, 10, AccessKind::Write),
            u32::from(entry),
            &mut fx,
            &mut nothing,
        );
        m.write_bus(&at(port, 10, AccessKind::Write), w & 0xFFFF, &mut fx, &mut nothing);
        m.write_bus(&at(port, 10, AccessKind::Write), w >> 16, &mut fx, &mut nothing);
    }
    let read = |m: &mut Mfi, off: u32| {
        let mut fx = Effects::default();
        ngfxe_emu_bus::Device::read(m, &at(off, 30, AccessKind::Read), &mut fx)
    };
    m.write_bus(&at(fsm::FSMCR, 20, AccessKind::Write), 0x400, &mut fx, &mut nothing);
    let mut die = Die::default();
    let first = m.fsm_step(20, &mut die).unwrap();
    assert_eq!(first.raised(), None, "an RF-bus write raises nothing");
    let end = m.fsm_step(20, &mut die).unwrap();
    assert_eq!(end.raised(), Some(Raised::Rx(2)));
    assert_eq!(read(&mut m, mfi::FSMIIDR), 0x20, "the RX FSM's id in bits 7-4");
    assert_eq!(
        (m.fsm.rx, read(&mut m, fsm::FSMCR) & 0x400),
        (RX_STROBE, 0x400),
        "waiting at the event"
    );
    // the TX FSM's event raises its own, its id in bits 3-0 beside the RX FSM's
    m.write_bus(&at(fsm::FSMCR, 25, AccessKind::Write), 0x100, &mut fx, &mut nothing);
    let t = m.fsm_step(25, &mut die).unwrap();
    assert_eq!(
        (t.entry, t.op, t.raised()),
        (fsm::TX_BASE, Op::Event { id: 3 }, Some(Raised::Tx(3)))
    );
    assert_eq!(
        read(&mut m, mfi::FSMIIDR),
        0x23,
        "the TX FSM's id in bits 3-0, the RX FSM's kept"
    );
    // v7's answer to the RX FSM's id 2: MFIFSMCR <- 4 stops the run; nothing after the event runs, bit 10 reads clear
    m.write_bus(&at(fsm::FSMCR, 30, AccessKind::Write), 0x4, &mut fx, &mut nothing);
    assert_eq!(m.fsm.rx, IDLE);
    assert_eq!(
        read(&mut m, fsm::FSMCR) & 0x400,
        0,
        "bit 10 clear: the frame work's poll goes on"
    );
    m.fsm.strobe(1, 40);
    assert_eq!(
        (m.fsm_step(40, &mut die), die.0.len()),
        (None, 1),
        "no strobe sends a stopped run on"
    );
}

/// The section round-trips a running FSM; another saves differently.
#[test]
fn the_section() {
    let mut f = fsm();
    load_program(&mut f, &[rf(2, 0x6801), wait(24), event(1)]);
    f.write(fsm::FSMCR, fsm::CR_RX_START, 100);
    let _ = f.step(100, &mut Die::default());
    let bytes = save(fsm::SECTION.name, &mut f).unwrap();
    let mut back = fsm();
    load(fsm::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, f);
    assert_ne!(save(fsm::SECTION.name, &mut fsm()).unwrap(), bytes);
    let mut s = String::new();
    f.report(&mut s).unwrap();
    assert!(
        s.contains("the RX FSM runs at entry 0x01: 1 start(s), 1 RF-bus write(s)"),
        "{s}"
    );
}

/// A program for a die that takes whole words runs by its own wait entries: the receive run holds for the strobe, sends
/// the gain in the open window, raises its event without waiting, holds the synthesiser for the window's close, and
/// ends at its end entry; what stands behind that does not run.
#[test]
fn a_whole_word_program_runs_by_its_own_waits() {
    let (gain, off) = (0xC0_28DA, 0x20_0004);
    let program = [
        line(0x0B, 0),
        wait(24),
        whole(gain),
        wait(1_176),
        line(0x01, 0x0B),
        event(1),
        line(0x0C, 0),
        whole(off),
        wait(72),
        line(0x03, 1),
        whole(gain),
        event(3) | fsm::EVENT_END,
    ];
    let mut f = fsm();
    load_program(&mut f, &program);
    let mut die = WordDie::default();
    let run = |f: &mut Fsm, now: u64, die: &mut WordDie| {
        let mut raised = Vec::new();
        while let Some(s) = f.step(now, die) {
            raised.extend(s.raised().map(|r| (r, s.at)));
        }
        raised
    };
    f.write(fsm::FSMCR, fsm::CR_RX_START, 100);
    assert_eq!(run(&mut f, 900, &mut die), []);
    assert_eq!((f.rx, f.next(), f.rx_running()), (fsm::RX_OPENS, None, true));
    f.strobe(1, 1_000);
    f.rx_window(true, 1_000);
    // 24 system clocks are 48 ticks, the event 1,200 clocks after the strobe
    assert_eq!(run(&mut f, 1_047, &mut die), []);
    assert_eq!(die.0, []);
    assert_eq!(run(&mut f, 1_048, &mut die), []);
    assert_eq!(die.0, [gain]);
    assert_eq!(run(&mut f, 8_000, &mut die), [(Raised::Rx(1), 3_400)]);
    assert_eq!((f.rx, f.next()), (RX_CLOSE, None));
    // another strobe is not the close
    f.strobe(2, 8_500);
    assert_eq!(f.rx, RX_CLOSE);
    f.rx_window(false, 9_000);
    assert_eq!(run(&mut f, 20_000, &mut die), []);
    assert_eq!(die.0, [gain, off]);
    assert_eq!((f.rx, f.n_ends, f.n_closed, f.rx_running()), (IDLE, 1, 1, false));
    assert_eq!((f.n_rf, f.n_other), (2, 1), "the line entry is passed, counted");

    // the same memory for a die with address fields: the event waits for the strobe, the words are not executed
    let mut old = fsm();
    load_program(&mut old, &program);
    let mut other = Die::default();
    old.write(fsm::FSMCR, fsm::CR_RX_START, 100);
    run_to(&mut old, 9_000, &mut other);
    assert_eq!((old.rx, old.n_rf, other.0.len()), (RX_STROBE, 0, 0));
}

/// The transmit run of such a program holds for the TX line's rise, raises its event, holds for the fall and ends. A
/// line that stands as awaited holds nothing.
#[test]
fn a_whole_word_transmit_program_follows_the_line() {
    let (idle, off, mode) = (0x80_0002, 0x20_0004, 0x84_0330);
    let program = [
        line(0x07, 0),
        wait(120),
        whole(idle),
        line(0x09, 0),
        event(4),
        wait(625),
        line(0x08, 0),
        whole(off),
        whole(mode),
        line(0x03, 1),
    ];
    for rises_first in [false, true] {
        let mut f = fsm();
        for (k, &w) in program.iter().enumerate() {
            f.write(fsm::FPRAR, fsm::TX_BASE + k as u16, 0);
            f.write(fsm::TXPTR, w as u16, 0);
            f.write(fsm::TXPTR, (w >> 16) as u16, 0);
        }
        let mut die = WordDie::default();
        if rises_first {
            f.tx_line(true, 50);
        }
        f.write(fsm::FSMCR, fsm::CR_TX_START, 100);
        while f.step(900, &mut die).is_some() {}
        if !rises_first {
            assert_eq!((f.tx, f.next(), die.0.len()), (fsm::TX_RISES, None, 0));
            f.tx_line(true, 1_000);
        }
        while f.step(6_000, &mut die).is_some() {}
        assert_eq!((f.tx, f.n_tx_events), (fsm::TX_FALLS, 1));
        assert_eq!(die.0, [idle]);
        f.tx_line(false, 7_000);
        while f.step(7_000, &mut die).is_some() {}
        assert_eq!(die.0, [idle, off, mode]);
        assert_eq!((f.tx, f.n_tx_ends, f.n_tx_rf), (IDLE, 1, 3));
    }
}

/// A jump of `by` entries.
const fn jump(by: i32) -> u32 {
    ((by as u32 & 0x7F) << 21) | 0x07
}

/// An FSM that takes its TX program by the instruction set, with `program` loaded from the TX program's first entry
/// and started at tick 100.
fn transmitting(program: &[u32]) -> Fsm {
    let mut f = fsm();
    f.facts.tx_run = TxRun::Instructions;
    for (k, &w) in program.iter().enumerate() {
        f.write(fsm::FPRAR, fsm::TX_BASE + k as u16, 0);
        f.write(fsm::TXPTR, w as u16, 0);
        f.write(fsm::TXPTR, (w >> 16) as u16, 0);
    }
    f.write(fsm::FSMCR, fsm::CR_TX_START, 100);
    f
}

/// A TX entry reads as the instruction it is: a jump by seven signed bits, an interrupt by its number, the waits for
/// the line and the end; a write and a delay as the RX program's.
#[test]
fn a_tx_entry_reads_as_its_instruction() {
    for words in [false, true] {
        let of = |w| Op::instruction(w, words);
        for by in [0, 1, 5, 63, -1, -29, -64] {
            assert_eq!(of(jump(by)), Op::Jump { by: by as i8 });
        }
        assert_eq!(of(jump(5) | 1 << 28), Op::Other { code: 0x07 });
        assert_eq!(of(line(0x04, 3)), Op::Interrupt { id: 3 });
        assert_eq!(of(line(0x07, 0)), Op::Line(Wait::TxOn));
        assert_eq!(of(line(0x08, 0)), Op::Line(Wait::TxOff));
        assert_eq!(of(line(0x03, 1)), Op::Line(Wait::End));
        assert_eq!(of(line(0x09, 0)), Op::Other { code: 0x1F });
        assert_eq!(of(wait(264)), Op::Wait { clocks: 264 });
        assert_eq!(of(0x0560_015E), Op::Other { code: 0x1E });
    }
    assert_eq!(Op::instruction(rf(3, 0xDEE1), false), Op::Rf { reg: 3, data: 0xDEE1 });
    assert_eq!(Op::instruction(whole(0x80_0002), true), Op::RfWord { word: 0x80_0002 });
}

/// A TX run holds for the line's rise and fall, passes the entries its jumps leave out and ends at its stop. Entries
/// the program's builder left unwritten hold what their memory held: here writes that would tune the synthesiser, an
/// endless delay and a stop.
#[test]
fn a_tx_run_passes_the_entries_its_jumps_leave_out() {
    let program = [
        line(0x07, 0),
        rf(7, 0x062E),
        wait(100),
        jump(5),
        rf(11, 0x17FF),
        rf(8, 0xD7A0),
        wait(0xFFFF),
        line(0x03, 1),
        // ahead past the program's end, and back from there
        jump(6),
        line(0x08, 0),
        rf(3, 0xFFFB),
        line(0x04, 1),
        line(0x03, 1),
        rf(9, 0),
        wait(50),
        line(0x04, 2),
        jump(-7),
    ];
    let mut f = transmitting(&program);
    let mut die = Die::default();
    assert!(run_to(&mut f, 900, &mut die).iter().all(|s| s.raised().is_none()));
    assert_eq!(
        (f.tx, f.next(), die.0.len()),
        (fsm::TX_RISES, None, 0),
        "holds for the rise"
    );
    f.tx_line(true, 1_000);
    let before = run_to(&mut f, 5_000, &mut die);
    let raised = |s: &[fsm::Stepped]| s.iter().filter_map(fsm::Stepped::raised).collect::<Vec<_>>();
    assert_eq!(raised(&before), [Raised::Tx(2)]);
    assert_eq!((f.tx, f.next()), (fsm::TX_FALLS, None), "holds for the fall");
    assert_eq!(die.0, [(7 << 1, 16, 0x062E)]);
    f.tx_line(false, 5_000);
    assert_eq!(raised(&run_to(&mut f, 5_000, &mut die)), [Raised::Tx(1)]);
    assert_eq!(die.0, [(7 << 1, 16, 0x062E), (3 << 1, 16, 0xFFFB)]);
    assert_eq!((f.tx, f.n_tx_ends, f.n_tx_events, f.n_tx_off_end), (IDLE, 1, 2, 0));
    assert_eq!(f.control(fsm::CR_TX_START), 0, "MFIFSMCR bit 8 reads clear");
}

/// Whatever a TX program holds, a run lets time pass: a jump to itself or back holds no tick for ever, and a run that
/// leaves the TX program's space stops.
#[test]
fn a_tx_run_that_loops_takes_time() {
    for program in [&[jump(0)][..], &[line(0x09, 0), jump(-1)]] {
        let mut f = transmitting(program);
        let steps = run_to(&mut f, 300, &mut Die::default()).len();
        assert!((100..=202).contains(&steps), "{steps} entries in 200 ticks");
        assert_eq!(f.tx, RUN);
    }
    // ahead to the space's last entry, whose zeroed word is passed, and back into the RX program's
    for (by, entries) in [(63, 2), (-1, 1)] {
        let mut f = transmitting(&[jump(by)]);
        assert_eq!(run_to(&mut f, 300, &mut Die::default()).len(), entries);
        assert_eq!((f.tx, f.n_tx_off_end), (IDLE, 1), "{by}");
    }
}
