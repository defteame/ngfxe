// SPDX-License-Identifier: MPL-2.0

//! The MMC/SD controller: with an empty slot, then with a card on its bus and a DMA behind its FIFO.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, NetId, ResetKind, Time, Timed};
use ngfxe_ip_omap::omap1::mmc::{
    A_EMPTY, A_FULL, ARGH, ARGL, BLEN, BLOCK_RS, BUF, CARD_BUSY, CARD_ERR, CMD, CMD_CRC, CMD_TIMEOUT, CON, CTO, DATA,
    DATA_CRC, DATA_TIMEOUT, DTO, END_OF_CMD, EOF_BUSY, IE, INIT, Mmc, MmcNets, NBLK, OCR_BUSY, Op, POWER_UP, Phase,
    READ, REV, RSP0, RX_DMA, Response, SDIO, SPI, STAT, SYST, TX_DMA, VERSION, WITH_DATA,
};

const IRQ: u16 = 1;
/// The DMA requests of a write and of a read.
const TX: u16 = 2;
const RX: u16 = 3;
/// A divider of 128 of the reference: 375 kHz of 48 MHz.
const SLOW: u32 = 0x80;
/// Every flag.
const ALL: u32 = 0x7DFD;

/// The controller on a reference of a clock a tick, powered up as a driver leaves it.
fn mmc(b: &mut Bench) -> Mmc {
    let mut m = Mmc::new(MmcNets {
        irq: Some(NetId(IRQ)),
        tx_dma: Some(NetId(TX)),
        rx_dma: Some(NetId(RX)),
    });
    m.clock = ClockDomain::new(1, 1);
    b.wr16(&mut m, CON, SLOW);
    b.wr16(&mut m, CON, SLOW | u32::from(POWER_UP));
    b.wr16(&mut m, CTO, 0x40);
    b.wr16(&mut m, IE, ALL);
    m
}

#[test]
fn a_command_without_a_response_ends_after_its_bits() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    // GO_IDLE_STATE behind its 80 clocks, in open drain
    b.wr16(&mut m, CMD, u32::from(INIT) | 1 << 6);
    assert_eq!((b.rd16(&mut m, STAT), m.next_due()), (0, Time((80 + 48) * 128)));
    // an empty slot hears it
    assert_eq!(m.take_op(), Some(Op::Command { index: 0, argument: 0 }));
    m.answer(None, 0);
    let mut twin = mmc(&mut b);
    round_trip("mmc", &mut m, &mut twin);
    b.advance(&mut m, 128 * 128 - 1);
    assert!(!b.fab.is_pending(IRQ));
    b.advance(&mut m, 128 * 128);
    assert_eq!((b.fab.raises(IRQ), b.rd16(&mut m, STAT)), (1, u32::from(END_OF_CMD)));
    assert_eq!(m.next_due(), Time::NEVER);
    b.wr16(&mut m, STAT, ALL);
    assert_eq!((b.fab.is_pending(IRQ), b.rd16(&mut m, STAT)), (false, 0));
}

#[test]
fn a_command_that_wants_a_response_times_out() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    // SEND_OP_COND, whose response is an R3
    b.wr16(&mut m, ARGL, 0x8000);
    b.wr16(&mut m, ARGH, 0x00FF);
    b.wr16(&mut m, CMD, 1 << 12 | 3 << 8 | 1);
    assert_eq!(m.next_due(), Time((48 + 0x40) * 128));
    b.advance(&mut m, (48 + 0x40) * 128);
    assert_eq!(
        b.rd16(&mut m, STAT),
        u32::from(CMD_TIMEOUT),
        "and no end of the command"
    );
    for n in 0..8 {
        assert_eq!(b.rd16(&mut m, RSP0 + n * 4), 0);
    }
    assert_eq!((b.fab.raises(IRQ), m.n_commands), (1, 1));
}

#[test]
fn a_wait_with_no_time_out_has_no_end() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, CMD, 1 << 12 | 5 << 8 | 40);
    assert_eq!(m.next_due(), Time::NEVER, "an R5");
    b.wr16(&mut m, CTO, 0);
    b.wr16(&mut m, CMD, 2 << 12 | 1 << 8 | 13);
    assert_eq!(m.next_due(), Time::NEVER, "MMC_CTO 0");
    b.wr16(&mut m, CMD, 0);
    assert_eq!(m.next_due(), Time(48 * 128), "the next command takes its place");
}

#[test]
fn nothing_goes_out_without_power_a_clock_or_the_mode() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    let on = u32::from(POWER_UP);
    for con in [SLOW, on, on | SLOW | 1 << 12] {
        b.wr16(&mut m, CON, con);
        b.wr16(&mut m, CMD, 0);
        assert_eq!(m.next_due(), Time::NEVER, "MMC_CON {con:#X}");
    }
    b.wr16(&mut m, CON, on | SLOW);
    m.clock = None;
    b.wr16(&mut m, CMD, 0);
    assert_eq!((m.next_due(), m.n_commands), (Time::NEVER, 0));
}

#[test]
fn power_off_drops_the_flags_and_the_command() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, CMD, 0);
    b.advance(&mut m, 48 * 128);
    b.wr16(&mut m, CMD, 0);
    assert!(b.fab.is_pending(IRQ) && m.busy);
    b.wr16(&mut m, CON, SLOW);
    assert_eq!((b.fab.is_pending(IRQ), m.busy, b.rd16(&mut m, STAT)), (false, false, 0));
    assert_eq!(b.rd16(&mut m, IE), ALL, "the registers stay");
}

#[test]
fn the_interrupt_follows_the_mask() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, IE, 0);
    b.wr16(&mut m, CMD, 0);
    b.advance(&mut m, 48 * 128);
    assert_eq!((b.fab.raises(IRQ), b.rd16(&mut m, STAT)), (0, 1));
    b.wr16(&mut m, IE, 1);
    assert!(b.fab.is_pending(IRQ));
    b.wr16(&mut m, IE, 0);
    assert!(!b.fab.is_pending(IRQ));
}

#[test]
fn a_command_written_by_bytes_goes_with_its_low_one() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr(&mut m, CMD + 1, 1, 0x13);
    assert_eq!(m.n_commands, 0);
    b.wr(&mut m, CMD, 1, 0x01);
    assert_eq!((m.n_commands, b.rd16(&mut m, CMD)), (1, 0x1301));
}

#[test]
fn its_reset_leaves_what_ti_gives() {
    let mut b = Bench::new("omap1");
    let mut m = mmc(&mut b);
    b.wr16(&mut m, CMD, 0);
    b.advance(&mut m, 48 * 128);
    b.wr16(&mut m, DATA, 0x1234);
    b.wr16(&mut m, SPI, 0xFFFF);
    assert_eq!(
        (b.rd16(&mut m, DATA), b.rd16(&mut m, SPI)),
        (0, 0x4F3F),
        "no FIFO; the start reads 0"
    );
    m.reset(ResetKind::Block, &mut b.cx);
    b.drain();
    assert!(!b.fab.is_pending(IRQ));
    let read = [CMD, CON, STAT, IE, CTO, BUF, SPI, SYST, REV].map(|off| b.rd16(&mut m, off));
    assert_eq!(read, [0, 0, 0, 0, 0, 0x1F00, 0, 0x2000, u32::from(VERSION)]);
}

/// A card's clock is two ticks here.
const CLOCK: u64 = 2;
/// The end of a command with a status word: 48 bits, 8 clocks and 48 bits.
const STATUS_END: u64 = (48 + 8 + 48) * CLOCK;
/// What the card takes to find a block, and to store one.
const ACCESS: u64 = 1000;
const STORE: u64 = 5000;
/// Commands with a status word: a block's read and its write.
const READ_BLOCK: u32 = READ as u32 | WITH_DATA as u32 | 1 << 8 | 17;
const WRITE_BLOCK: u32 = WITH_DATA as u32 | 1 << 8 | 24;

/// A card that says what a test lays before it.
#[derive(Default)]
struct Card {
    /// The next responses, the last one again and again.
    responses: Vec<Option<Response>>,
    /// The blocks it sends.
    blocks: Vec<Vec<u8>>,
    /// The blocks it was sent; `None` in `room` once it takes no more.
    taken: Vec<Vec<u8>>,
    room: Option<usize>,
    /// How long it is busy after a response.
    busy: u64,
    /// The commands it heard.
    heard: Vec<(u8, u32)>,
}

impl Card {
    fn saying(r: Response) -> Card {
        Card {
            responses: vec![Some(r)],
            ..Card::default()
        }
    }

    fn answers(&mut self, b: &mut Bench, m: &mut Mmc) {
        while let Some(op) = m.take_op() {
            match op {
                Op::Command { index, argument } => {
                    self.heard.push((index, argument));
                    let r = if self.responses.len() > 1 {
                        self.responses.remove(0)
                    } else {
                        self.responses.first().copied().flatten()
                    };
                    m.answer(r, self.busy);
                }
                Op::Read => {
                    let block = (!self.blocks.is_empty()).then(|| self.blocks.remove(0));
                    m.give(block.as_deref(), ACCESS);
                }
                Op::Write => {
                    let took = self.room.is_none_or(|n| self.taken.len() < n);
                    if took {
                        self.taken.push(m.block().to_vec());
                    }
                    m.stored(took.then_some(STORE), &mut b.cx.fx);
                    b.drain();
                }
            }
        }
    }
}

/// What a run shows outside: the time, the flags, the requests made so far.
type Seen = Vec<(u64, u32, usize, usize)>;

/// A controller on a fast clock with a card, a DMA channel that serves each request at once, and what they showed.
struct Rig {
    b: Bench,
    m: Mmc,
    card: Card,
    /// The words the channel writes, and those it read.
    out: Vec<u16>,
    read: Vec<u16>,
    served: usize,
    seen: Seen,
}

impl Rig {
    fn new(card: Card) -> Rig {
        let mut b = Bench::new("omap1");
        let mut m = mmc(&mut b);
        b.wr16(&mut m, CON, u32::from(POWER_UP) | CLOCK as u32);
        Rig {
            b,
            m,
            card,
            out: Vec::new(),
            read: Vec::new(),
            served: 0,
            seen: Vec::new(),
        }
    }

    fn set(&mut self, regs: &[(u32, u32)]) {
        for &(off, v) in regs {
            self.b.wr16(&mut self.m, off, v);
        }
        self.turn();
    }

    /// The card's and the channel's side at this time, and a note of what changed.
    fn turn(&mut self) {
        loop {
            self.card.answers(&mut self.b, &mut self.m);
            let asked = self.b.fab.raises(TX) + self.b.fab.raises(RX);
            if self.served == asked {
                break;
            }
            self.served += 1;
            let buf = self.m.value(BUF);
            if buf & u32::from(RX_DMA) != 0 {
                for _ in 0..(buf >> 8 & 0x1F) + 1 {
                    let word = self.b.rd16(&mut self.m, DATA);
                    self.read.push(word as u16);
                }
            } else {
                for _ in 0..(buf & 0x1F) + 1 {
                    if !self.out.is_empty() {
                        let word = self.out.remove(0);
                        self.b.wr16(&mut self.m, DATA, u32::from(word));
                    }
                }
            }
        }
        let now = (self.m.value(STAT), self.b.fab.raises(TX), self.b.fab.raises(RX));
        if self.seen.last().map(|x| (x.1, x.2, x.3)) != Some(now) {
            self.seen.push((self.b.t, now.0, now.1, now.2));
        }
    }

    /// To `until`, from one due time to the next, or by `step` ticks.
    fn run(&mut self, until: u64, step: Option<u64>) {
        loop {
            let next = step.map_or(self.m.next_due().0, |n| self.b.t + n);
            if next > until {
                break;
            }
            self.b.advance(&mut self.m, next);
            self.turn();
        }
    }

    /// When `flag` first stood.
    fn at(&self, flag: u16) -> Option<u64> {
        self.seen.iter().find(|x| x.1 & u32::from(flag) != 0).map(|x| x.0)
    }
}

/// 512 bytes that tell their places.
fn sector(seed: u8) -> Vec<u8> {
    (0..512u32)
        .map(|k| (k as u8).wrapping_mul(3) ^ (k >> 8) as u8 ^ seed)
        .collect()
}

fn words(bytes: &[u8]) -> Vec<u16> {
    bytes.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()
}

const OK: Response = Response::Short(0x0000_0900);

#[test]
fn a_card_s_response_stands_with_the_command_s_end() {
    let end = u32::from(END_OF_CMD);
    let long = [0x0011_2233, 0x4455_6677, 0x8899_AABB, 0xCCDD_EEFF];
    let cases = [
        // the response field, the response, the flags, the clocks from the command's end
        (1, Response::Short(0x1234_0900 & 0x0000_FFFF), end, 8 + 48),
        (1, Response::Short(1 << 22 | 0x900), u32::from(CARD_ERR), 8 + 48),
        (2, Response::Long(long), end, 8 + 136),
        (3, Response::Short(0x80FF_8000), end, 8 + 48),
        (3, Response::Short(0x00FF_8000), end | u32::from(OCR_BUSY), 8 + 48),
        (2, OK, u32::from(CMD_CRC), 8 + 48),
        (1, Response::Long(long), u32::from(CMD_CRC), 8 + 136),
    ];
    for (kind, r, flags, clocks) in cases {
        let mut x = Rig::new(Card::saying(r));
        x.set(&[(CTO, 0xFD), (ARGL, 0x5678), (ARGH, 0x1234), (CMD, kind << 8 | 9)]);
        assert_eq!(x.card.heard, [(9, 0x1234_5678)]);
        let due = (48 + clocks) * CLOCK;
        assert_eq!(x.m.next_due(), Time(due), "{r:?}");
        x.run(due - 1, Some(1));
        assert_eq!(
            (x.m.value(STAT), x.m.value(RSP0 + 24)),
            (0, 0),
            "{r:?}: not before its end"
        );
        x.run(due, None);
        assert_eq!(x.m.value(STAT), flags, "{r:?}");
        let halves: Vec<u32> = (0..8).rev().map(|n| x.m.value(RSP0 + 4 * n)).collect();
        match r {
            Response::Short(w) => assert_eq!(halves[..2], [w >> 16, w & 0xFFFF]),
            Response::Long(ws) => {
                let want: Vec<u32> = ws.iter().flat_map(|w| [w >> 16, w & 0xFFFF]).collect();
                assert_eq!(halves, want);
            }
        }
        assert_eq!(x.m.next_due(), Time::NEVER);
    }
}

/// A response later than `MMC_CTO` is none; a busy card holds the line after its response.
#[test]
fn a_late_response_is_none_and_a_busy_card_says_when_it_is_done() {
    let mut x = Rig::new(Card::saying(OK));
    x.set(&[(CTO, 4), (CMD, 1 << 8 | 13)]);
    x.run(10_000, None);
    assert_eq!(x.seen.last(), Some(&((48 + 4) * CLOCK, u32::from(CMD_TIMEOUT), 0, 0)));

    let mut x = Rig::new(Card {
        busy: STORE,
        ..Card::saying(OK)
    });
    x.set(&[(CTO, 0xFD), (CMD, 1 << 11 | 1 << 8 | 38)]);
    x.run(10_000, None);
    let begun = u32::from(END_OF_CMD | CARD_BUSY);
    assert_eq!(
        x.seen[1..],
        [
            (STATUS_END, begun, 0, 0),
            (STATUS_END + STORE, begun | u32::from(EOF_BUSY), 0, 0)
        ]
    );
}

/// What a phone's driver does: a block of 512 bytes through the DMA, 32 half-words a request.
fn reads_a_block(step: Option<u64>) -> Rig {
    let mut x = Rig::new(Card {
        blocks: vec![sector(1)],
        ..Card::saying(OK)
    });
    x.set(&[
        (CTO, 0xFD),
        (BLEN, 511),
        (BUF, u32::from(RX_DMA) | 0x1F00),
        (CMD, READ_BLOCK),
    ]);
    x.run(20_000, step);
    x
}

#[test]
fn a_block_comes_in_through_the_dma() {
    let x = reads_a_block(None);
    assert_eq!(x.read, words(&sector(1)));
    assert_eq!(x.b.fab.raises(RX), 8, "256 half-words, 32 a request");
    let first = STATUS_END + ACCESS + (1 + 16) * CLOCK;
    assert_eq!(
        x.seen[2].0,
        first + 31 * 16 * CLOCK,
        "the first request, with the 32nd word"
    );
    assert_eq!(x.at(BLOCK_RS), Some(first + (255 * 16 + 17) * CLOCK));
    assert_eq!(x.m.value(STAT), u32::from(END_OF_CMD | BLOCK_RS));
    assert_eq!((x.m.phase, x.m.next_due()), (Phase::Idle, Time::NEVER));
    assert_eq!(reads_a_block(Some(1)).seen, x.seen, "by single ticks");
}

/// And its write: a half-word a request.
fn writes_a_block(step: Option<u64>) -> Rig {
    let mut x = Rig::new(Card::saying(OK));
    x.out = words(&sector(2));
    x.set(&[
        (CTO, 0xFD),
        (BLEN, 511),
        (BUF, u32::from(TX_DMA) | 0x1F00),
        (CMD, WRITE_BLOCK),
    ]);
    x.run(20_000, step);
    x
}

#[test]
fn a_block_goes_out_through_the_dma() {
    let x = writes_a_block(None);
    assert_eq!(x.card.taken, [sector(2)]);
    assert_eq!(x.b.fab.raises(TX), 256);
    let done = STATUS_END + (3 + 256 * 16 + 17 + 7) * CLOCK;
    assert_eq!((x.at(BLOCK_RS), x.at(CARD_BUSY)), (Some(done), Some(done)));
    assert_eq!(x.at(EOF_BUSY), Some(done + STORE));
    assert_eq!((x.m.phase, x.m.next_due()), (Phase::Idle, Time::NEVER));
    assert_eq!(writes_a_block(Some(1)).seen, x.seen, "by single ticks");
}

/// Without the DMA the flags ask, once a level's words; the FIFO's room holds the bus.
#[test]
fn software_moves_three_blocks_by_the_flags() {
    let mut x = Rig::new(Card {
        blocks: vec![sector(1), sector(2), sector(3)],
        ..Card::saying(OK)
    });
    x.set(&[(CTO, 0xFD), (BLEN, 511), (NBLK, 2), (BUF, 0x0F00), (CMD, READ_BLOCK)]);
    // nobody reads: the bus stops when the 33rd word finds no room
    x.run(20_000, None);
    let first = STATUS_END + ACCESS + (1 + 16) * CLOCK;
    assert_eq!(x.at(A_FULL), Some(first + 15 * 16 * CLOCK));
    assert_eq!((x.m.phase, x.m.next_due()), (Phase::Full, Time::NEVER));
    let mut got = Vec::new();
    while got.len() < 3 * 256 {
        assert_ne!(x.m.value(STAT) & u32::from(A_FULL), 0, "after {} words", got.len());
        x.set(&[(STAT, u32::from(A_FULL))]);
        for _ in 0..16 {
            let word = x.b.rd16(&mut x.m, DATA);
            got.push(word as u16);
        }
        let t = x.b.t;
        x.run(t + 20_000, None);
    }
    assert_eq!(got, words(&[sector(1), sector(2), sector(3)].concat()));
    assert_eq!((x.m.value(NBLK), x.m.value(STAT) & u32::from(BLOCK_RS)), (0, 8));
}

/// A write of two blocks waits for the card between them, and for its words where they are late.
#[test]
fn a_write_waits_for_the_card_and_for_its_words() {
    let mut x = Rig::new(Card::saying(OK));
    x.set(&[(CTO, 0xFD), (BLEN, 511), (NBLK, 1), (BUF, 0x000F), (CMD, WRITE_BLOCK)]);
    assert_eq!(x.m.value(STAT), u32::from(A_EMPTY), "it asks before the response");
    x.run(20_000, None);
    assert_eq!((x.m.phase, x.m.next_due()), (Phase::Starved, Time::NEVER));
    let all = words(&[sector(4), sector(5)].concat());
    let begun = x.b.t;
    for piece in all.chunks(16) {
        assert_ne!(x.m.value(STAT) & u32::from(A_EMPTY), 0);
        x.set(&[(STAT, u32::from(A_EMPTY))]);
        for w in piece {
            x.b.wr16(&mut x.m, DATA, u32::from(*w));
        }
        x.turn();
        let t = x.b.t;
        while x.m.value(STAT) & u32::from(A_EMPTY) == 0 && x.m.next_due() != Time::NEVER {
            assert!(x.b.t < t + 100_000);
            let due = x.m.next_due().0;
            x.run(due, None);
        }
    }
    let t = x.b.t;
    x.run(t + 100_000, None);
    assert_eq!(x.card.taken, [sector(4), sector(5)]);
    // the words were there in time but for the first
    let block = (256 * 16 + 17 + 7) * CLOCK;
    assert_eq!(x.at(CARD_BUSY), Some(begun + block));
    assert_eq!(x.at(BLOCK_RS), Some(begun + 2 * block + STORE + 3 * CLOCK));
    assert_eq!(
        x.m.value(STAT) & u32::from(A_EMPTY),
        0,
        "no word is wanted behind the last"
    );
}

#[test]
fn data_that_do_not_come_end_in_their_flags() {
    let read = |card: Card, more: &[(u32, u32)]| {
        let mut x = Rig::new(card);
        x.set(&[(CTO, 0xFD), (BLEN, 511), (DTO, 100)]);
        x.set(more);
        x.set(&[(CMD, READ_BLOCK)]);
        x.run(1_000_000, None);
        (x.at(DATA_TIMEOUT), x.at(DATA_CRC).is_some(), x.at(BLOCK_RS), x.m.phase)
    };
    let none = || Card::saying(OK);
    let (over, scaled) = (STATUS_END + 100 * CLOCK, STATUS_END + 100 * 1024 * CLOCK);
    assert_eq!(read(none(), &[]), (Some(over), false, None, Phase::Idle));
    assert_eq!(
        read(none(), &[(SDIO, 1 << 5)]),
        (Some(scaled), false, None, Phase::Idle)
    );
    assert_eq!(read(none(), &[(DTO, 0)]), (None, false, None, Phase::Late));
    let short = Card {
        blocks: vec![sector(1)[..32].to_vec()],
        ..none()
    };
    assert!(read(short, &[(BLEN, 63)]).1, "a block of another length");
    // a command the card refuses, or that nobody hears, has no data
    let refused = Card::saying(Response::Short(1 << 31 | 0x900));
    assert_eq!(read(refused, &[]), (None, false, None, Phase::Idle));
    assert_eq!(read(Card::default(), &[]), (None, false, None, Phase::Idle));

    // a block the card does not take
    let mut x = Rig::new(Card {
        room: Some(0),
        ..Card::saying(OK)
    });
    x.out = words(&sector(2));
    x.set(&[
        (CTO, 0xFD),
        (DTO, 100),
        (BLEN, 511),
        (BUF, u32::from(TX_DMA)),
        (CMD, WRITE_BLOCK),
    ]);
    x.run(1_000_000, None);
    let sent = STATUS_END + (3 + 256 * 16 + 17 + 7) * CLOCK;
    assert_eq!((x.at(DATA_TIMEOUT), x.at(BLOCK_RS)), (Some(sent + 100 * CLOCK), None));
}

#[test]
fn the_stop_command_and_the_power_end_a_transfer() {
    let mid = || {
        let mut x = Rig::new(Card {
            blocks: vec![sector(1), sector(2)],
            ..Card::saying(OK)
        });
        x.set(&[
            (CTO, 0xFD),
            (BLEN, 511),
            (NBLK, 9),
            (BUF, u32::from(RX_DMA) | 0x1F00),
            (CMD, READ_BLOCK),
        ]);
        x.run(3000, None);
        assert_eq!(x.m.phase, Phase::Receive);
        x
    };
    let mut x = mid();
    x.set(&[(STAT, ALL), (CMD, 1 << 8 | 12)]);
    x.run(1_000_000, None);
    assert_eq!((x.m.phase, x.m.value(STAT)), (Phase::Idle, u32::from(END_OF_CMD)));
    let mut x = mid();
    x.set(&[(CON, CLOCK as u32)]);
    assert_eq!(
        (x.m.phase, x.m.value(STAT), x.m.next_due()),
        (Phase::Idle, 0, Time::NEVER)
    );
}

/// A controller saved in the middle of a block goes on as the one it was saved from.
#[test]
fn a_block_goes_on_after_a_load() {
    for at in [100, 1500, 4000, 9000] {
        let whole = reads_a_block(None);
        let mut x = Rig::new(Card {
            blocks: vec![sector(1)],
            ..Card::saying(OK)
        });
        x.set(&[
            (CTO, 0xFD),
            (BLEN, 511),
            (BUF, u32::from(RX_DMA) | 0x1F00),
            (CMD, READ_BLOCK),
        ]);
        x.run(at, None);
        x.b.advance(&mut x.m, at);
        x.turn();
        let mut b = Bench::new("omap1");
        let mut twin = mmc(&mut b);
        round_trip("mmc", &mut x.m, &mut twin);
        x.m = twin;
        x.run(20_000, None);
        assert_eq!(
            (&x.read, x.at(BLOCK_RS)),
            (&whole.read, whole.at(BLOCK_RS)),
            "from {at}"
        );
    }
}
