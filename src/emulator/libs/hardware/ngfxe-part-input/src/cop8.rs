// SPDX-License-Identifier: MPL-2.0

//! A keyboard behind a controller of its own, National's COP8 with Nokia's program, as the Communicators' lower half
//! has it.
//!
//! The controller scans the keys, senses the lid and tells the phone's processor what moved, a byte at a time: its
//! interrupt line rises ([`KeyController::asks`]), the processor reads a byte at its I²C address, the line falls, and
//! rises again for the next byte. It is never written to \[C:fw: the 9500's `EKeyb.dll`, 05.22, which reads one byte
//! for each rise of the line\]. Its program is not at hand, so this is what that driver takes from it
//! (`docs/reference/known-limitations.md`).
//!
//! The bytes \[C:fw: the same driver\]:
//!
//! | Byte | Tells |
//! |---|---|
//! | below `0xE0` | a key moved: its number in bits 7:1, bit 0 clear for a press and set for a release |
//! | [`LID_OPEN`], [`LID_CLOSED`] | the lid moved |
//! | [`STARTED`] | the program has started: the driver takes the lid for closed and the next keys for held at a start |
//!
//! **The reset line.** Low, it stops the program and drops what waited. After its rise the program tells where things
//! stand: that it has started, the lid if that is open, each key that is held \[D: the driver looks for the keys held
//! at a start after [`STARTED`] alone, and takes no key while it knows the lid as closed\].
//!
//! The self-test's bytes, `0xF0` to `0xF2`, are not sent.

use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::{Ctx, Effects, Fidelity, Leaf, Rung, Time, Timed, leaf};
use ngfxe_emu_state::Visit;

/// The key a part's model names it by.
pub const MODEL_KEY: &str = "cop8";
/// The `cop8` section's version.
pub const STATE_VERSION: u32 = 1;
/// The controller's section.
pub const SECTION: Leaf = leaf!("cop8", STATE_VERSION);

/// The lid is open.
pub const LID_OPEN: u8 = 0xE0;
/// The lid is closed.
pub const LID_CLOSED: u8 = 0xE1;
/// The controller has started.
pub const STARTED: u8 = 0xF3;

/// How many numbers a key can have.
pub const KEYS: u8 = LID_OPEN >> 1;

/// Bytes that can wait to be read \[S\].
const WAITING: usize = 16;
/// Microseconds from the rise of the reset line to the first byte \[S\].
const START_US: u64 = 10_000;
/// Microseconds the interrupt line stays low between two bytes, at the least \[S\].
const GAP_US: u64 = 1_000;

/// What the board gives the controller.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Config {
    /// Its seven-bit I²C address.
    pub address: u8,
    /// Master ticks a microsecond.
    pub ticks_per_us: u64,
}

/// The controller.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Visit)]
pub struct KeyController {
    /// The board's.
    #[skip(wiring)]
    config: Config,
    /// Its reset line is high.
    #[state]
    running: bool,
    /// It has told where things stand since its start.
    #[state]
    told: bool,
    /// The lid is open.
    #[state]
    lid_open: bool,
    /// The keys held, a bit a number.
    #[state]
    held: [u64; 2],
    /// The bytes that wait, the next one first.
    #[state]
    queue: [u8; WAITING],
    /// How many they are.
    #[state]
    queued: u8,
    /// Its interrupt line.
    #[state]
    asks: bool,
    /// A byte was read, and the line's time low has not begun.
    #[state]
    taken: bool,
    /// The master tick it goes on at by itself.
    #[state]
    due: u64,
    /// The bytes read from it.
    #[state]
    pub n_bytes: u64,
    /// The bytes it had no place for.
    #[state]
    pub n_lost: u64,
}

impl KeyController {
    /// The model's fidelity: its bus alone.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "cop8",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The controller held in its reset, no key pressed, the lid open or closed.
    #[must_use]
    pub const fn new(config: Config, lid_open: bool) -> KeyController {
        KeyController {
            config,
            running: false,
            told: false,
            lid_open,
            held: [0; 2],
            queue: [0; WAITING],
            queued: 0,
            asks: false,
            taken: false,
            due: Time::NEVER.0,
            n_bytes: 0,
            n_lost: 0,
        }
    }

    /// Its interrupt line: high while a byte waits to be read.
    #[must_use]
    pub const fn asks(&self) -> bool {
        self.asks
    }

    /// Whether the lid is open.
    #[must_use]
    pub const fn lid_open(&self) -> bool {
        self.lid_open
    }

    /// Its reset line at `high`, at `now`. Whether it moved.
    pub fn reset(&mut self, high: bool, now: Time) -> bool {
        if self.running == high {
            return false;
        }
        *self = KeyController {
            running: high,
            held: self.held,
            n_bytes: self.n_bytes,
            n_lost: self.n_lost,
            ..KeyController::new(self.config, self.lid_open)
        };
        if high {
            self.due = now.0 + START_US * self.config.ticks_per_us;
        }
        true
    }

    /// Key `number` goes down or up. Whether it moved; `None` for a number no key has.
    pub fn key(&mut self, number: u8, down: bool) -> Option<bool> {
        let word = self.held.get_mut(usize::from(number / 64)).filter(|_| number < KEYS)?;
        let bit = 1u64 << (number % 64);
        if (*word & bit != 0) == down {
            return Some(false);
        }
        *word ^= bit;
        self.tell(number << 1 | u8::from(!down));
        Some(true)
    }

    /// The lid opens or closes. Whether it moved.
    pub fn lid(&mut self, open: bool) -> bool {
        if self.lid_open == open {
            return false;
        }
        self.lid_open = open;
        self.tell(if open { LID_OPEN } else { LID_CLOSED });
        true
    }

    /// Something moved: a byte waits, once the program has told where things stand.
    fn tell(&mut self, byte: u8) {
        if !self.told {
            return;
        }
        self.put(byte);
        if !self.asks && !self.taken && self.due == Time::NEVER.0 {
            self.due = 0;
        }
    }

    fn put(&mut self, byte: u8) {
        match self.queue.get_mut(usize::from(self.queued)) {
            Some(place) => {
                *place = byte;
                self.queued += 1;
            }
            None => self.n_lost = self.n_lost.wrapping_add(1),
        }
    }
}

impl Timed for KeyController {
    fn next_due(&self) -> Time {
        if self.taken { Time::ZERO } else { Time(self.due) }
    }

    fn advance(&mut self, now: Time, _: &mut Ctx) {
        if core::mem::take(&mut self.taken) {
            self.due = now.0 + GAP_US * self.config.ticks_per_us;
        }
        if now.0 < self.due {
            return;
        }
        self.due = Time::NEVER.0;
        if !self.told {
            self.told = true;
            self.put(STARTED);
            if self.lid_open {
                self.put(LID_OPEN);
            }
            for n in 0..KEYS {
                if self.held[usize::from(n / 64)] >> (n % 64) & 1 != 0 {
                    self.put(n << 1);
                }
            }
        }
        self.asks = self.queued != 0;
    }
}

impl I2cTarget for KeyController {
    /// Its own address, for a read, while a byte waits \[S: the driver asks at no other time\].
    fn addressed(&mut self, address: u8, read: bool, _: &mut Effects) -> bool {
        address == self.config.address && read && self.asks
    }

    /// Never asked: it acknowledges no write.
    fn written(&mut self, _: u8, _: &mut Effects) -> bool {
        false
    }

    /// The byte that waits, once; the line is high after it.
    fn read(&mut self) -> u8 {
        if !self.asks {
            return 0xFF;
        }
        let byte = self.queue[0];
        self.queue.copy_within(1.., 0);
        self.queue[WAITING - 1] = 0;
        self.queued = self.queued.saturating_sub(1);
        (self.asks, self.taken) = (false, true);
        self.n_bytes = self.n_bytes.wrapping_add(1);
        byte
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use ngfxe_emu_core::FaultPolicy;

    use super::*;

    const AT: u8 = 0x56;
    const US: u64 = 10;

    /// A controller and the time.
    struct Bench {
        c: KeyController,
        cx: Ctx,
        now: Time,
    }

    impl Bench {
        fn new(lid_open: bool) -> Bench {
            Bench {
                c: KeyController::new(
                    Config {
                        address: AT,
                        ticks_per_us: US,
                    },
                    lid_open,
                ),
                cx: Ctx::new("cop8"),
                now: Time(5),
            }
        }

        /// The bytes a driver reads, one a rise of the line, and when each rose; until nothing is left to come.
        fn drain(&mut self) -> Vec<(u64, u8)> {
            let mut out = Vec::new();
            while self.c.next_due() != Time::NEVER {
                self.now = self.now.max(self.c.next_due());
                self.c.advance(self.now, &mut self.cx);
                if self.c.asks() {
                    let mut fx = Effects::new(FaultPolicy::Zero);
                    assert!(self.c.addressed(AT, true, &mut fx));
                    out.push((self.now.0, self.c.read()));
                    assert!(
                        !self.c.asks() && !self.c.addressed(AT, true, &mut fx),
                        "one read a rise"
                    );
                    assert_eq!(self.c.read(), 0xFF);
                }
            }
            out
        }

        fn bytes(&mut self) -> Vec<u8> {
            self.drain().into_iter().map(|(_, b)| b).collect()
        }
    }

    /// After the reset line rises it tells that it started, the lid if that is open, and the keys held; the line is low
    /// between two bytes.
    #[test]
    fn a_start_tells_where_things_stand() {
        let mut b = Bench::new(true);
        assert_eq!(b.drain(), [], "held in reset");
        assert_eq!(b.c.key(0x10, true), Some(true));
        assert!(b.c.reset(true, b.now) && !b.c.reset(true, b.now));
        let first = 5 + START_US * US;
        assert_eq!(
            b.drain(),
            [
                (first, STARTED),
                (first + GAP_US * US, LID_OPEN),
                (first + 2 * GAP_US * US, 0x20)
            ]
        );

        let mut b = Bench::new(false);
        b.c.reset(true, b.now);
        assert_eq!(b.bytes(), [STARTED]);
    }

    /// A press, a release and the lid are a byte each, and only a move is told.
    #[test]
    fn what_moves_is_told_once() {
        let mut b = Bench::new(false);
        b.c.reset(true, b.now);
        b.bytes();
        assert!(b.c.lid(true) && !b.c.lid(true));
        assert_eq!((b.c.key(0x58, true), b.c.key(0x58, true)), (Some(true), Some(false)));
        assert_eq!(b.c.key(0x58, false), Some(true));
        assert_eq!((b.c.key(KEYS - 1, true), b.c.key(KEYS, true)), (Some(true), None));
        assert!(b.c.lid(false));
        assert_eq!(b.bytes(), [LID_OPEN, 0xB0, 0xB1, 0xDE, LID_CLOSED]);
        assert_eq!((b.c.n_bytes, b.c.n_lost), (6, 0));
    }

    /// The reset line's fall drops what waited; the next start tells the lid and the keys anew.
    #[test]
    fn a_reset_drops_what_waited() {
        let mut b = Bench::new(true);
        b.c.reset(true, b.now);
        b.bytes();
        b.c.key(1, true);
        b.c.advance(b.now, &mut b.cx);
        assert!(b.c.asks());
        assert!(b.c.reset(false, b.now));
        assert!(!b.c.asks());
        b.c.key(2, true);
        assert_eq!(b.drain(), []);
        b.c.reset(true, b.now);
        assert_eq!(b.bytes(), [STARTED, LID_OPEN, 0x02, 0x04]);
    }

    /// Nobody reads: the bytes past the places are counted, and the first ones stay.
    #[test]
    fn bytes_past_the_places_are_lost() {
        let mut b = Bench::new(false);
        b.c.reset(true, b.now);
        b.bytes();
        for n in 0..20 {
            b.c.key(n, true);
        }
        assert_eq!(b.c.n_lost, 4);
        let first: Vec<u8> = (0..16).map(|n| n << 1).collect();
        assert_eq!(b.bytes(), first);
    }

    /// It answers a read of its own address alone.
    #[test]
    fn it_answers_no_write_and_no_other_address() {
        let mut b = Bench::new(false);
        b.c.reset(true, b.now);
        b.now = Time(START_US * US + 5);
        b.c.advance(b.now, &mut b.cx);
        let mut fx = Effects::new(FaultPolicy::Zero);
        assert!(!b.c.addressed(AT, false, &mut fx) && !b.c.addressed(AT + 1, true, &mut fx));
        assert!(!b.c.written(0, &mut fx));
        assert!(b.c.addressed(AT, true, &mut fx));
    }
}
