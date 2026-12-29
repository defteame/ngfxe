// SPDX-License-Identifier: MPL-2.0

//! The wireless network's controller, driven as the 9500's driver drives it \[C:fw: 05.22's `WlanPdd.pdd`\].

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{Time, Timed};
use ngfxe_part_wireless::tnetw::{
    ADDRESS, ANSWER_US, COUNTS_UP, EEPROM_READ_US, EEPROM_WRITE_US, IDENTITY, MEMORY, SPAN, START_US, TIME_UNIT_US,
    Tnetw, channels, command, event, map, reg, setting, status, window,
};

/// A master of 10 ticks a microsecond.
const US: u64 = 10;
/// The words of the program a test lays: any, but for the first one, which is not 0.
const PROGRAM: u32 = 0x2BD7;
/// The driver's mask.
const MASK: u32 = 0x1280;

struct Card {
    b: Bench,
    c: Tnetw,
}

impl Card {
    /// The chip powered and out of its reset.
    fn new() -> Card {
        let mut t = Card {
            b: Bench::new("wlan"),
            c: Tnetw::new(US),
        };
        assert!(t.c.pins(true, true, Time(0)));
        t
    }

    /// The chip with its program started, its start told and acknowledged, the driver's mask set.
    fn started() -> Card {
        let mut t = Card::new();
        t.lay();
        t.wait(START_US);
        t.put(reg::ACKNOWLEDGE, event::START);
        t.put(reg::MASK, MASK);
        t
    }

    fn wait(&mut self, us: u64) {
        let to = self.b.t + us * US;
        self.b.advance(&mut self.c, to);
    }

    fn put(&mut self, at: u32, v: u32) {
        self.b.wr32(&mut self.c, window::REG_ADDRESS, at);
        self.b.wr32(&mut self.c, window::REG_DATA, v);
    }

    /// A register, read as the driver does: two halves.
    fn get(&mut self, at: u32) -> u32 {
        self.b.wr32(&mut self.c, window::REG_ADDRESS, at);
        let low = self.b.rd16(&mut self.c, window::REG_DATA);
        low | self.b.rd16(&mut self.c, window::REG_DATA + 2) << 16
    }

    /// Words into the memory, the address counting up, which the driver has it do for them alone (`0x50A1D07C`).
    fn write(&mut self, at: u32, words: &[u32]) {
        self.b.wr32(&mut self.c, window::MEM_CONTROL, COUNTS_UP);
        self.b.wr32(&mut self.c, window::MEM_ADDRESS, at);
        for w in words {
            self.b.wr32(&mut self.c, window::MEM_DATA, *w);
        }
        self.b.wr32(&mut self.c, window::MEM_CONTROL, 0);
    }

    /// One word, the address as it is.
    fn write_one(&mut self, at: u32, word: u32) {
        self.b.wr32(&mut self.c, window::MEM_ADDRESS, at);
        self.b.wr32(&mut self.c, window::MEM_DATA, word);
    }

    fn read(&mut self, at: u32) -> u32 {
        self.b.wr32(&mut self.c, window::MEM_ADDRESS, at);
        let low = self.b.rd16(&mut self.c, window::MEM_DATA);
        low | self.b.rd16(&mut self.c, window::MEM_DATA + 2) << 16
    }

    fn soft_reset(&mut self) {
        self.b.wr32(&mut self.c, window::RESET, 1);
        self.b.wr32(&mut self.c, window::RESET, 0);
    }

    /// The program laid and let go (`0x50A1D51C`).
    fn lay(&mut self) {
        self.put(reg::HOLD, 1);
        self.soft_reset();
        self.put(reg::EEPROM_LOAD, 1);
        self.write(0, &vec![0xEA00_22D0; PROGRAM as usize]);
        self.put(reg::HOLD, 0);
    }

    /// Command `number` with `args`, and its outcome (`0x50A1D7A4`).
    fn command(&mut self, number: u16, args: &[u32]) -> u16 {
        let at = self.get(reg::COMMAND_BOX);
        self.write_one(at, number.into());
        self.write(at + 4, args);
        self.put(reg::BELL, 1);
        let told = if number == command::START {
            event::START
        } else {
            event::COMMAND
        };
        assert_eq!(self.get(reg::EVENTS) & told, 0, "not at once");
        self.wait(ANSWER_US);
        assert_eq!(self.get(reg::EVENTS) & told, told);
        self.put(reg::ACKNOWLEDGE, told);
        (self.read(at) >> 16) as u16
    }

    fn configure(&mut self, number: u16, data: &[u32]) -> u16 {
        let mut args = vec![u32::from(number) | (data.len() as u32 * 4) << 16];
        args.extend(data);
        self.command(command::CONFIGURE, &args)
    }

    /// The first `N` words of a setting.
    fn query<const N: usize>(&mut self, number: u16) -> [u32; N] {
        let args = u32::from(number) | (N as u32 * 4) << 16;
        assert_eq!(self.command(command::QUERY, &[args]), status::DONE, "0x{number:X}");
        let at = self.get(reg::COMMAND_BOX) + 8;
        core::array::from_fn(|n| self.read(at + 4 * n as u32))
    }

    /// The memory's division, with the place `to` moved behind the one before it, as the driver does each time.
    fn divide(&mut self, to: usize) -> [u32; 10] {
        let mut m = self.query::<10>(setting::MEMORY_MAP);
        m[to] = m[to - 1] + 4;
        assert_eq!(self.configure(setting::MEMORY_MAP, &m), status::DONE);
        m
    }

    /// A search of every channel, `units` on each (`0x50A23B94`).
    fn search(&mut self, units: u32) -> u16 {
        self.command(command::SEARCH, &[0x0001_0001, 0x0014_8000, units | units << 16])
    }
}

#[test]
fn an_unpowered_chip_reads_nothing_and_a_powered_one_says_who_it_is() {
    let mut t = Card::new();
    assert_eq!(t.get(reg::IDENTITY), IDENTITY);
    assert_eq!(t.get(reg::STRAPS) & 0x1FE, 0xE0, "the driver's second look");
    // four address lines: the window repeats
    t.b.wr32(&mut t.c, 5 * SPAN + window::REG_ADDRESS, reg::IDENTITY);
    assert_eq!(t.b.rd32(&mut t.c, 9 * SPAN + window::REG_DATA), IDENTITY);
    t.write(0x100, &[7]);
    assert_eq!(t.read(0x100), 7);
    for (powered, released) in [(false, true), (true, false)] {
        assert!(t.c.pins(powered, released, Time(t.b.t)));
        assert_eq!((t.get(reg::IDENTITY), t.read(0x100)), (0, 0));
        assert!(!t.c.asks() && t.c.next_due() == Time::NEVER);
        assert!(t.c.pins(true, true, Time(t.b.t)));
        assert_eq!((t.get(reg::IDENTITY), t.read(0x100)), (IDENTITY, 0));
    }
    assert!(!t.c.pins(true, true, Time(t.b.t)), "as it was");
}

/// The bytes the driver looks at before it decides about the EEPROM (`0x50A201F0`), and one written.
#[test]
fn the_eeprom_is_one_the_driver_leaves_alone() {
    let mut t = Card::new();
    let mut byte = |at: u32| {
        t.put(reg::EEPROM_ADDRESS, at);
        t.put(reg::EEPROM_CONTROL, 2);
        assert_eq!(t.get(reg::EEPROM_CONTROL), 2, "busy");
        t.wait(EEPROM_READ_US);
        assert_eq!(t.get(reg::EEPROM_CONTROL), 0);
        t.get(reg::EEPROM_DATA)
    };
    assert_eq!([0x3FE, 0x3FF].map(&mut byte), [0xCE, 0x79], "the mark");
    assert!(byte(0x3FC) > 3, "the version it keeps");
    t.put(reg::EEPROM_ADDRESS, 0x2DC);
    t.put(reg::EEPROM_DATA, 0x42);
    t.put(reg::EEPROM_CONTROL, 1);
    t.wait(EEPROM_WRITE_US);
    t.put(reg::EEPROM_CONTROL, 2);
    t.wait(EEPROM_READ_US);
    assert_eq!(t.get(reg::EEPROM_DATA), 0x42);
}

#[test]
fn the_program_starts_once_it_is_laid_and_let_go() {
    let mut t = Card::new();
    t.soft_reset();
    assert_eq!(t.c.next_due(), Time::NEVER, "no program lies there");
    t.lay();
    assert_eq!(t.get(reg::EVENTS), 0);
    t.wait(START_US);
    assert_eq!(t.get(reg::EVENTS), event::START);
    assert!(t.c.asks(), "not masked");
    t.put(reg::LINE_OFF, 1);
    assert!(!t.c.asks());
    t.put(reg::LINE_OFF, 0);
    t.put(reg::MASK, event::START);
    assert!(!t.c.asks());
    t.put(reg::MASK_CLEAR, event::START);
    assert!(t.c.asks());
    t.put(reg::ACKNOWLEDGE, event::START);
    assert!(!t.c.asks());
    let boxes = [reg::COMMAND_BOX, reg::MESSAGE_BOX].map(|r| t.get(r));
    assert_eq!(boxes, [0xFD48, 0xFECC], "below the memory's top the EEPROM names");
    // a reset stops it, and so does the hold
    t.soft_reset();
    assert_eq!(t.get(reg::COMMAND_BOX), 0);
    t.wait(START_US);
    assert_eq!(t.get(reg::EVENTS), 0, "without the EEPROM's words it has no top");
}

/// The driver's settings in its order (`0x50A1DF20`): each one's place follows from what the program made of the last.
#[test]
fn the_memory_is_divided_as_the_driver_expects() {
    let mut t = Card::started();
    let m = t.query::<10>(setting::MEMORY_MAP);
    assert_eq!((m[map::CODE_START], m[map::CODE_END]), (0x30, 4 * PROGRAM - 4));
    assert_eq!(m[map::POOL_END], 0xFD44);
    assert_eq!(t.command(command::RADIO, &[m[map::CODE_END], 0x864]), status::DONE);
    let m = t.divide(map::KEYS_START);
    assert_eq!(m[map::KEYS_START], 4 * PROGRAM + 0x864);
    assert_eq!(t.configure(setting::KEYS, &[6]), status::DONE);
    let m = t.divide(map::TEMPLATES_START);
    assert_eq!(m[map::KEYS_END] - m[map::KEYS_START], 4 + 6 * 0x64 + 0x190);
    assert_eq!(t.configure(setting::BLOCK, &[0x100]), status::DONE);
    for (n, len) in [(0x16, 0x5A), (0x15, 0x1A), (0x13, 0x66), (0x14, 0x66)] {
        assert_eq!(t.command(n, &[len]), status::DONE);
    }
    let laid = t.query::<10>(setting::MEMORY_MAP)[map::TEMPLATES_END];
    assert!(laid > m[map::TEMPLATES_START] + 0x5A + 0x1A + 2 * 0x66);
    // laid again for a search, it keeps its room
    assert_eq!(t.command(0x13, &[0x20]), status::DONE);
    let m = t.divide(map::QUEUES_START);
    assert_eq!(m[map::TEMPLATES_END], laid);
    assert_eq!(t.configure(setting::QUEUES[1], &[0x4D8]), status::DONE);
    let m = t.divide(map::POOL_START);
    assert_eq!(m[map::QUEUES_END], m[map::QUEUES_START] + 0x4D8);

    let receive = m[map::POOL_START].next_multiple_of(32);
    let (count, send) = ((m[map::POOL_END] - receive) / 0x100 - 0x15, 0x15);
    let to_send = receive + count * 0x100;
    let pools = [0, 0, receive, to_send, count | send << 16];
    assert_eq!(t.configure(setting::POOLS, &pools), status::DONE);
    assert_eq!(t.command(command::LAY_BLOCKS, &[]), status::DONE);
    assert_eq!(t.read(receive), (receive + 0x100) >> 5);
    for (from, n) in [(receive, count), (to_send, send)] {
        assert_eq!(t.read(from + (n - 1) * 0x100), 0x0200_0000, "the last of a list");
    }
    assert!(to_send + send * 0x100 <= m[map::POOL_END]);
}

#[test]
fn a_command_tells_its_outcome() {
    let mut t = Card::started();
    assert_eq!(t.command(command::START, &[]), status::DONE);
    assert_eq!(t.command(0x1A, &[]), status::UNKNOWN);
    assert_eq!(t.command(command::QUERY, &[0x0001]), status::NO_SETTING);
    assert_eq!(t.command(command::QUERY, &[setting::KEYS.into()]), status::NOT_ASKED);
    assert_eq!(t.configure(setting::ASKED_ONLY, &[0]), status::NOT_GIVEN);
    assert_eq!(t.command(command::RECEIVER_OFF, &[]), status::RECEIVER_OFF);
    assert_eq!(t.command(command::RECEIVER_ON, &[10]), status::DONE);
    assert_eq!(t.command(command::RECEIVER_OFF, &[]), status::DONE);
    assert_eq!(t.command(command::TRANSMITTER_ON, &[10]), status::DONE);
    // France's channels begin at 10
    assert_eq!(t.configure(setting::DOMAIN, &[0x32]), status::DONE);
    assert_eq!(t.query::<1>(setting::DOMAIN), [0x32]);
    assert_eq!(t.command(command::TRANSMITTER_ON, &[1]), status::CHANNEL);
    assert_eq!(t.configure(setting::DOMAIN, &[0x33]), status::VALUE);
    for number in [command::SLEEP, command::WAKE, command::TRANSMITTER_OFF] {
        assert_eq!(t.command(number, &[]), status::DONE);
    }
    // a setting comes back as it was given
    assert_eq!(t.configure(0x100F, &[0x70]), status::DONE);
    assert_eq!(t.query::<1>(0x100F), [0x70]);
    let [a, b, c, d, e, f] = ADDRESS;
    let own = [u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, 0, 0])];
    assert_eq!(t.query::<2>(setting::ADDRESS), own);
    assert_eq!(ADDRESS[5] & 3, 2, "locally administered, one station's");
    // to join a network is answered, and nothing comes of it
    assert_eq!(t.c.n_unmodelled, 0);
    assert_eq!(t.command(command::JOIN, &[0, 0, 0, 0x000B_0000]), status::DONE);
    assert_eq!((t.c.n_unmodelled, t.get(reg::EVENTS)), (1, 0));
}

/// Every command, with every setting's number and with nonsense behind it, from the mailbox and from a place that is
/// none, over a division of nonsense: the machine goes on, and so does the chip.
#[test]
fn no_nonsense_of_a_driver_s_stops_the_machine() {
    let mut t = Card::started();
    let own = t.get(reg::COMMAND_BOX);
    for (mailbox, fill) in [(own, 0), (own, !0), (!0, 0), (!0, !0)] {
        t.put(reg::COMMAND_BOX, own);
        assert_eq!(t.configure(setting::MEMORY_MAP, &[!0; 10]), status::DONE);
        t.put(reg::COMMAND_BOX, mailbox);
        let at = mailbox & (MEMORY as u32 - 4);
        for number in 0..=command::LAST + 1 {
            for which in (0..0x20).chain(0x1000..0x1020) {
                t.write_one(at, number.into());
                let mut args = [fill; 12];
                args[0] = fill << 16 | which;
                t.write(at + 4, &args);
                t.put(reg::BELL, 1);
                t.wait(ANSWER_US);
                t.put(reg::ACKNOWLEDGE, !0);
            }
        }
    }
    t.put(reg::COMMAND_BOX, own);
    assert_eq!(t.command(command::WAKE, &[]), status::DONE);
}

#[test]
fn a_search_takes_its_time_on_every_channel_and_finds_nothing() {
    let mut t = Card::started();
    assert_eq!(channels(0x30).map(u16::count_ones), Some(13));
    let from = t.b.t;
    assert_eq!(t.search(75), status::DONE);
    assert_eq!(t.search(75), status::SEARCHING);
    let end = from + (ANSWER_US + 13 * 75 * TIME_UNIT_US) * US;
    assert_eq!(t.c.next_due(), Time(end));
    t.b.advance(&mut t.c, end - 1);
    assert!(!t.c.asks() && t.get(reg::EVENTS) == 0);
    t.b.advance(&mut t.c, end);
    assert!(t.c.asks());
    assert_eq!(t.get(reg::EVENTS), event::MESSAGE | event::SEARCHED);
    let at = t.get(reg::MESSAGE_BOX);
    assert_eq!(t.read(at), 1, "the search's end, and nothing with it");
    // the driver's answer to a message (`0x50A20820`)
    t.write(at, &[0x0001_0001]);
    t.put(reg::BELL, 2);
    t.put(reg::ACKNOWLEDGE, event::MESSAGE);
    t.put(reg::ACKNOWLEDGE, event::SEARCHED);
    assert!(
        !t.c.asks() && t.c.next_due() == Time::NEVER,
        "it searches only when asked"
    );

    // stopped, it ends with the channel it is on
    let from = t.b.t;
    assert_eq!(t.search(100), status::DONE);
    t.wait(150 * TIME_UNIT_US);
    assert_eq!(t.command(command::STOP_SEARCH, &[]), status::DONE);
    assert_eq!(t.c.next_due(), Time(from + (ANSWER_US + 200 * TIME_UNIT_US) * US));
    assert_eq!((t.c.n_searches, t.c.n_unmodelled), (2, 0));
}

#[test]
fn a_chip_saved_in_a_search_goes_on() {
    let mut t = Card::started();
    assert_eq!(t.configure(0x100F, &[0x70]), status::DONE);
    assert_eq!(t.search(50), status::DONE);
    let mut other = Tnetw::new(US);
    round_trip("wlan", &mut t.c, &mut other);
    t.c = other;
    let due = t.c.next_due();
    t.b.advance(&mut t.c, due.0);
    assert_eq!(t.get(reg::EVENTS), event::MESSAGE | event::SEARCHED);
    let mut said = String::new();
    t.c.report(&mut said).unwrap();
    assert_eq!(
        said,
        "wlan      1 start(s), 2 command(s), 1 search(es), 0 not modelled\n"
    );
}
