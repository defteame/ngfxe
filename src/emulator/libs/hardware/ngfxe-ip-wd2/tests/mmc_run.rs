// SPDX-License-Identifier: MPL-2.0

//! The card port at work, driven as the 6230's card driver (05.50) drives it, with a test double of the card: the words of a
//! response, a block each way, the stop command after a last block, and what does not come.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::NetId;
use ngfxe_ip_wd2::mmc::run::{
    BUSY_CLOCKS, CardBus, NO_INDEX, Response, Run, STATUS_COMMAND_RUNS, STATUS_DATA_RUNS, STATUS_DATA_TIMEOUT,
    STATUS_RESPONSE_TIMEOUT, STATUS_WORD, Wants, divisor, kind,
};
use ngfxe_ip_wd2::mmc::{
    ARGUMENT, COMMAND, CONTROL, DATABLOCKSIZE, DATATIMEOUT, Mmc, MmcNets, RESPONSETIMEOUT, STATUS,
};

const RESPONSE: u16 = 1;
const DATA: u16 = 2;
const WORD: u16 = 3;
/// `CCR` with the transfer clock, 20.5833 MHz / 4, as the driver sets it.
const FAST: u32 = 0x4C0;
const HZ: u64 = 26_000_000;

/// The card's double: its next answer, the commands it was given and the blocks it has and was given.
#[derive(Default)]
struct Card {
    answer: Option<Response>,
    given: Vec<(u8, u32)>,
    sends: Vec<u8>,
    took: Vec<Vec<u8>>,
    deaf: bool,
}

impl CardBus for Card {
    fn command(&mut self, index: u8, argument: u32) -> Option<Response> {
        self.given.push((index, argument));
        self.answer
    }
    fn read(&mut self, out: &mut [u8]) -> bool {
        let Some(b) = self.sends.pop() else { return false };
        out.fill(b);
        true
    }
    fn write(&mut self, block: &[u8]) -> bool {
        if !self.deaf {
            self.took.push(block.to_vec());
        }
        !self.deaf
    }
}

struct Fx {
    b: Bench,
    port: Mmc,
    run: Run,
    card: Card,
    now: u64,
}

impl Fx {
    fn new() -> Fx {
        let nets = MmcNets {
            response: Some(NetId(RESPONSE)),
            data: Some(NetId(DATA)),
            word: Some(NetId(WORD)),
        };
        let mut f = Fx {
            b: Bench::new("mmc"),
            port: Mmc { nets, ..Mmc::new() },
            run: Run::new(HZ),
            card: Card::default(),
            now: 1000,
        };
        f.wr(DATABLOCKSIZE, 512);
        f.wr(DATATIMEOUT, 51_458);
        f.wr(RESPONSETIMEOUT, 64);
        f
    }

    fn wr(&mut self, off: u32, v: u32) {
        let (run, port, now) = (&mut self.run, &mut self.port, self.now);
        self.b.wr_with(off, 4, v, |a, v, _| run.write(port, a, v, now, FAST));
        self.b.drain();
    }

    fn rd(&mut self, off: u32) -> u32 {
        let (run, port, now) = (&mut self.run, &mut self.port, self.now);
        let v = self.b.rd_with(off, 4, |a, fx| run.read(port, a, now, fx));
        self.b.drain();
        v
    }

    /// A command as the driver gives it: the index, the argument, the kind, the start, which falls.
    fn start(&mut self, index: u32, arg: u32, k: u8) {
        self.wr(COMMAND, index);
        self.wr(ARGUMENT, arg);
        self.wr(CONTROL, u32::from(k) << 2);
        self.wr(CONTROL, u32::from(k) << 2 | 1);
        assert_eq!(self.rd(CONTROL), u32::from(k) << 2);
    }

    /// To the next due; how many ticks it took, and the net it raised.
    fn next(&mut self) -> (u64, Option<u16>) {
        let due = self.run.due();
        assert_ne!(due, u64::MAX, "nothing is due");
        let before = self.b.fab.raised().len();
        self.run
            .tick(&mut self.port, &mut self.card, due - 1, &mut self.b.cx.fx);
        self.run.tick(&mut self.port, &mut self.card, due, &mut self.b.cx.fx);
        self.b.drain();
        let took = due - self.now;
        self.now = due;
        (took, self.b.fab.raised().get(before).copied())
    }
}

fn status(word: u32, index: u32) -> Option<Response> {
    Some(Response {
        words: [word, 0, 0, 0],
        count: 1,
        index,
    })
}

/// Clocks of the fast bus in the node's ticks.
fn clocks(n: u64) -> u64 {
    (n * 4 * HZ).div_ceil(20_583_333)
}

#[test]
fn the_bus_s_clock_is_the_divisor_the_driver_writes() {
    assert_eq!([0x400, 0x440, 0x480, 0x4C0].map(divisor), [1, 2, 3, 4]);
    assert_eq!([0x500, 0x700, 0].map(divisor), [132, 164, 164]);
    assert_eq!(divisor(0x4C0 | 0xFFFF_F000 | 0x3F), 4, "the port's bits alone");
}

/// A word before the last waits until it is read, the next 32 clocks after the read; the end follows the last word, read or
/// not, as the 7610's driver waits for the end before it reads it.
#[test]
fn a_word_before_the_last_waits_to_be_read_and_the_end_follows_the_last() {
    let mut f = Fx::new();
    f.card.answer = status(0x900, 13);
    f.start(13, 0x10000, kind::STATUS);
    assert_eq!(f.next(), (clocks(96), Some(WORD)));
    assert_eq!(f.card.given, [(13, 0x10000)]);
    assert_eq!(f.next(), (clocks(8), Some(RESPONSE)), "the end, the word not read");
    assert_eq!((f.rd(STATUS), f.rd(COMMAND)), (STATUS_WORD, 13), "the word waits");
    assert_eq!(f.rd(ARGUMENT), 0x900);
    assert_eq!((f.rd(STATUS), f.run.due()), (0, u64::MAX));
    // a register: three words, each 32 clocks after the one before was read; the end 8 clocks after the fourth
    f.card.answer = Some(Response {
        words: [1, 2, 3, 4],
        count: 4,
        index: NO_INDEX,
    });
    f.start(9, 0x10000, kind::REGISTER);
    assert_eq!(f.next(), (clocks(96), Some(WORD)));
    for w in 1..=3 {
        assert_eq!(f.run.due(), u64::MAX, "word {w} waits");
        f.now += 5000;
        assert_eq!(f.rd(ARGUMENT), w);
        assert_eq!(f.next(), (clocks(32), Some(WORD)));
    }
    assert_eq!(f.next(), (clocks(8), Some(RESPONSE)));
    assert_eq!(f.rd(STATUS), STATUS_WORD);
    assert_eq!((f.rd(ARGUMENT), f.rd(COMMAND)), (4, NO_INDEX));
    assert_eq!((f.rd(STATUS), f.run.due()), (0, u64::MAX));
}

#[test]
fn a_command_with_no_response_ends_and_one_not_answered_times_out() {
    let mut f = Fx::new();
    f.start(0, 0, kind::NONE);
    assert_eq!(f.next(), (clocks(48), Some(RESPONSE)));
    assert_eq!((f.rd(STATUS), f.run.due()), (0, u64::MAX));
    f.start(1, 0, kind::CONDITIONS);
    assert_eq!(f.next().1, None);
    assert_eq!(f.next(), (clocks(16), Some(RESPONSE)));
    assert_eq!(f.rd(STATUS), STATUS_RESPONSE_TIMEOUT);
    // the next command's status is its own: the error gone, the command running
    f.card.answer = status(0, 13);
    f.start(13, 0, kind::STATUS);
    assert_eq!(f.rd(STATUS), STATUS_COMMAND_RUNS);
}

/// `STATUS` bits 2, 3 and 8 follow the port's state, as the 7610's driver reads them before each of its waits: a command
/// runs from its start to its response's end, a word waits until it is read, a command's data runs from the command's
/// start to the data's end, the stop command after a last block runs after the block; no data runs after a command no card
/// answered, and a stop leaves nothing running.
#[test]
fn status_tells_what_runs_and_what_waits() {
    const C: u32 = STATUS_COMMAND_RUNS;
    const D: u32 = STATUS_DATA_RUNS;
    const W: u32 = STATUS_WORD;
    let mut f = Fx::new();
    assert_eq!(f.rd(STATUS), 0, "nothing runs");
    f.card.answer = status(0x900, 18);
    f.card.sends = vec![2, 1];
    f.start(18, 0x200, kind::READ);
    assert_eq!(f.rd(STATUS), C | D, "the command and its data");
    assert_eq!(f.next().1, Some(WORD));
    assert_eq!(f.rd(STATUS), C | D | W);
    assert_eq!(f.rd(ARGUMENT), 0x900);
    assert_eq!(f.rd(STATUS), C | D, "the word read");
    assert_eq!(f.next().1, Some(RESPONSE));
    assert_eq!(f.rd(STATUS), D, "the response over, the block to come");
    f.next();
    f.run.moved(&f.port, f.now);
    assert_eq!(f.next().1, Some(DATA));
    assert_eq!(f.rd(STATUS), 0, "the block over");
    // a last block: its data, then the stop command
    f.start(12, 0, kind::READ_LAST);
    assert_eq!(f.rd(STATUS), C | D, "the stop command runs from the block's start");
    f.next();
    f.run.moved(&f.port, f.now);
    assert_eq!(f.next().1, Some(DATA));
    assert_eq!(f.rd(STATUS), C, "the stop command goes out");
    assert_eq!(f.next().1, Some(WORD));
    f.rd(ARGUMENT);
    assert_eq!(f.next().1, Some(RESPONSE));
    assert_eq!(f.rd(STATUS), 0);
    // no answer: the error at once, the command's end after the time-out, and no data
    f.card.answer = None;
    f.start(17, 0, kind::READ);
    assert_eq!(f.next().1, None);
    assert_eq!(f.rd(STATUS), C | D | STATUS_RESPONSE_TIMEOUT);
    assert_eq!(f.next().1, Some(RESPONSE));
    assert_eq!((f.rd(STATUS), f.run.due()), (STATUS_RESPONSE_TIMEOUT, u64::MAX));
    // a stop
    f.start(18, 0, kind::READ_NEXT);
    assert_eq!(f.rd(STATUS), D);
    f.wr(CONTROL, 2);
    assert_eq!(f.rd(STATUS), 0, "nothing runs after a stop");
}

/// A status word and then the card busy, as the 7610's driver asks for a response of type R1b: the data runs from the start
/// to the busy's end, which raises `data`, and the word waits to be read; no busy follows a command no card answered.
#[test]
fn a_status_then_busy_ends_its_data_after_the_response() {
    const C: u32 = STATUS_COMMAND_RUNS;
    const D: u32 = STATUS_DATA_RUNS;
    const W: u32 = STATUS_WORD;
    let mut f = Fx::new();
    f.card.answer = status(0x900, 7);
    f.start(7, 0x10000, kind::STATUS_BUSY);
    assert_eq!(f.rd(STATUS), C | D);
    assert_eq!(f.next(), (clocks(96), Some(WORD)));
    assert_eq!(f.next(), (clocks(8), Some(RESPONSE)));
    assert_eq!(f.rd(STATUS), D | W, "the command over, the card busy");
    assert_eq!(f.next(), (clocks(BUSY_CLOCKS), Some(DATA)));
    assert_eq!(f.rd(STATUS), W, "ready, the word still to read");
    assert_eq!(f.rd(ARGUMENT), 0x900);
    assert_eq!((f.rd(STATUS), f.rd(COMMAND), f.run.due()), (0, 7, u64::MAX));
    assert_eq!(f.run.n_blocks, 0, "no block moved");
    // no answer: the time-out, and no busy
    f.card.answer = None;
    f.start(12, 0, kind::STATUS_BUSY);
    assert_eq!(f.next().1, None);
    assert_eq!(f.next().1, Some(RESPONSE));
    assert_eq!((f.rd(STATUS), f.run.due()), (STATUS_RESPONSE_TIMEOUT, u64::MAX));
}

/// A read of three blocks as the driver makes it without a count: the first after its command's response, the next with no
/// command, the last with the stop command after it.
#[test]
fn a_read_s_blocks_are_drained_and_the_stop_command_follows_the_last() {
    let mut f = Fx::new();
    f.card.answer = status(0x900, 18);
    f.card.sends = vec![3, 2, 1];
    f.start(18, 0x200, kind::READ);
    f.next();
    assert_eq!(f.rd(ARGUMENT), 0x900);
    assert_eq!(f.next().1, Some(RESPONSE));
    for (block, k) in [(1, kind::READ), (2, kind::READ_NEXT), (3, kind::READ_LAST)] {
        if block > 1 {
            f.start(if block == 3 { 12 } else { 18 }, 0, k);
        }
        let (took, net) = f.next();
        assert_eq!(
            (took, net),
            (clocks(512 * 8 + 18) + 2600, None),
            "the block's bits after 100 us"
        );
        assert_eq!((f.run.wants(), f.run.due()), (Some(Wants::Drain), u64::MAX));
        assert_eq!(f.run.block(&f.port), [block; 512]);
        f.run.moved(&f.port, f.now);
        assert_eq!(f.next().1, Some(DATA));
    }
    assert_eq!(f.card.given, [(18, 0x200)], "the stop command is still to go");
    f.card.answer = status(0xB00, 12);
    assert_eq!(f.next().1, Some(WORD));
    assert_eq!(f.rd(ARGUMENT), 0xB00);
    assert_eq!(f.next().1, Some(RESPONSE));
    assert_eq!((f.rd(STATUS), f.run.n_blocks), (0, 3));
    assert_eq!(f.card.given.last(), Some(&(12, 0)));
}

#[test]
fn a_write_s_blocks_are_filled_and_stored() {
    let mut f = Fx::new();
    f.card.answer = status(0x900, 25);
    f.start(25, 0, kind::WRITE);
    f.next();
    f.rd(ARGUMENT);
    assert_eq!(f.next().1, Some(RESPONSE));
    for b in [7, 8] {
        if b == 8 {
            f.start(25, 0, kind::WRITE_NEXT);
            // wanted at once: the driver arms the channel before it starts the block, and the node moves the block at the
            // port's due tick, the channel's start long past
            assert_eq!(f.run.due(), f.now, "the next block is due at once");
        }
        assert_eq!(f.run.wants(), Some(Wants::Fill));
        f.run.block(&f.port).fill(b);
        f.run.moved(&f.port, f.now);
        assert_eq!(f.next(), (clocks(512 * 8 + 26) + 6500, Some(DATA)), "stored in 250 us");
    }
    assert_eq!(f.card.took, [vec![7; 512], vec![8; 512]]);
    // a block of another length, as the lock command's
    f.wr(DATABLOCKSIZE, 6);
    f.start(42, 0, kind::WRITE_NEXT);
    assert_eq!(f.run.block(&f.port).len(), 6);
}

#[test]
fn data_that_does_not_come_times_out_and_a_stop_ends_what_runs() {
    let mut f = Fx::new();
    f.start(18, 0, kind::READ_NEXT);
    assert_eq!(f.next().1, None);
    assert_eq!(f.next(), (clocks(51_458), Some(DATA)));
    assert_eq!(f.rd(STATUS), STATUS_DATA_TIMEOUT);
    f.card.deaf = true;
    f.start(25, 0, kind::WRITE_NEXT);
    f.run.moved(&f.port, f.now);
    assert_eq!(f.next().1, None);
    assert_eq!(f.next().1, Some(DATA));
    assert_eq!((f.rd(STATUS), f.run.n_timeouts), (STATUS_DATA_TIMEOUT, 2));
    f.start(25, 0, kind::WRITE_NEXT);
    f.wr(CONTROL, 2);
    assert_eq!((f.run.wants(), f.run.due()), (None, u64::MAX));
}

#[test]
fn the_port_at_work_is_saved_and_laid_back() {
    let mut f = Fx::new();
    f.card.answer = status(0x900, 18);
    f.card.sends = vec![5];
    f.start(18, 0x200, kind::READ);
    f.next();
    let mut b = Run::new(HZ);
    round_trip("mmc.run", &mut f.run, &mut b);
    f.rd(ARGUMENT);
    f.next();
    f.next();
    let mut b = Run::new(HZ);
    round_trip("mmc.run", &mut f.run, &mut b);
    assert_eq!((b.wants(), b.block(&f.port)[511]), (Some(Wants::Drain), 5));
}
