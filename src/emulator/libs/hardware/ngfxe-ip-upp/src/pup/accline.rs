// SPDX-License-Identifier: MPL-2.0

//! The accessory line's engine: the UPP's serial block behind the Pop-Port's accessory line, as the firmware's driver
//! works it. Where the board fits it, it answers five PUP registers ([`super::PupPorts::accline`]); elsewhere PUP's
//! latches answer them. The phone is the line's master, and each step of an operation ends in an event the engine
//! raises on its interrupt.
//!
//! The registers and events \[C:fw: the driver's RAM code, read from a snapshot of 06.34; C:run: a probe engine on
//! 06.34, 04.08, 03.10, 04.40 and 5.41, the phone identifying the accessory on it\]:
//!
//! | Register | Is |
//! |---|---|
//! | `+0x34` | the operation's mode in bits 2:0 (0 idle, 1 measure, 2 send, 4 receive), the enables above them |
//! | `+0x36` | the word sent |
//! | `+0x3C` | the value received: a measurement's, or a byte of the accessory's answer |
//! | `+0x3E` | the events; writing a bit 1 clears that event |
//! | `+0x44` | the events' mask: a bit of 1 masks its event |
//!
//! | Event (bit of `+0x3E`) | Is |
//! |---|---|
//! | 1 (`0x02`) | a byte received, in `+0x3C` |
//! | 2 (`0x04`) | ready to send, and a word sent |
//! | 3 (`0x08`) | a measurement done, its value in `+0x3C`; the line turned round for the answer |
//! | 5 (`0x20`) | the answer's end |
//! | 4, 6, 7 | errors the driver handles (none raised here) |
//!
//! Operations \[C:fw; C:run\]: a measurement (mode 1) ends in event 3 with the measured value, which the driver sorts
//! into a class by a table. A send (mode 2) is ready with event 2, takes a word in `+0x36` and ends with event 2 again.
//! A receive (mode 4) turns the line round (event 3), takes the accessory's byte (event 1) and ends (event 5). The
//! interrupt is FIQ source 11, acknowledged at the CTSI.
//!
//! Timing: a byte takes ten bit times at the line's 1 kbit/s, 10 ms \[D\]: Nokia's manual gives 1 kbit/s, and ten bits
//! a byte is the usual framing. The firmware's timeouts allow an identification's eight bytes at that rate \[C:run\]. A
//! send's readiness, the turnaround and an answer's end take one bit time (1 ms), and a measurement one byte's time
//! \[S\]. That is [`Pace::UPP`]. TIKU's PUP has the same engine, driven the same way \[C:fw: the 6230's 05.50\], and
//! another pace ([`Pace::TIKU`]): its software reads 32 registers in one go.

use ngfxe_emu_core::{Effects, NetId};
use ngfxe_emu_state::Visit;

/// The control register's offset in PUP: the mode and the enables.
pub const CTRL: u32 = 0x34;
/// The word sent.
pub const TX: u32 = 0x36;
/// The value received.
pub const RX: u32 = 0x3C;
/// The events.
pub const EVENTS: u32 = 0x3E;
/// The events' mask.
pub const MASK: u32 = 0x44;

/// Whether `off` (PUP's) is one of the engine's registers.
#[must_use]
pub const fn is_reg(off: u32) -> bool {
    matches!(off, CTRL | TX | RX | EVENTS | MASK)
}

/// The modes (`+0x34` bits 2:0).
pub mod mode {
    /// Idle.
    pub const IDLE: u16 = 0;
    /// A measurement.
    pub const MEASURE: u16 = 1;
    /// A send.
    pub const SEND: u16 = 2;
    /// A receive.
    pub const RECEIVE: u16 = 4;
}

/// The events (`+0x3E`).
pub mod ev {
    /// A byte received.
    pub const BYTE: u16 = 0x02;
    /// Ready to send; a word sent.
    pub const SENT: u16 = 0x04;
    /// A measurement done; the line turned round.
    pub const TURN: u16 = 0x08;
    /// The answer's end.
    pub const END: u16 = 0x20;
}

/// The engine as PUP reaches it, with the accessory on its line: the node's [`AccLine`] and [`Peer`]
/// ([`super::PupPorts::accline`]).
pub trait AccLinePort {
    /// A read of the engine's register at PUP offset `off`.
    fn read(&self, off: u32) -> u16;
    /// A write of `v` to the engine's register at PUP offset `off`, at the node's tick `now`.
    fn write(&mut self, off: u32, v: u16, now: u64, fx: &mut Effects);
}

/// The accessory on the line, as the engine reaches it (the node's port).
pub trait Peer {
    /// Its answer to a measurement; `None`: nothing answers.
    fn measure(&mut self) -> Option<u16>;
    /// A word the engine sent it.
    fn word(&mut self, w: u16);
    /// Its answer to what it was sent last; `None`: no answer.
    fn answer(&mut self) -> Option<u8>;
}

/// The most events an operation still has to raise.
const QUEUE: usize = 4;

/// The engine; its state is part of the node's `accline` section.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Visit)]
pub struct AccLine {
    /// `+0x34`.
    #[state]
    ctrl: u16,
    /// `+0x36`.
    #[state]
    tx: u16,
    /// `+0x3C`.
    #[state]
    rx: u16,
    /// `+0x3E`.
    #[state]
    events: u16,
    /// `+0x44`.
    #[state]
    mask: u16,
    /// The queued events' times, in the node's ticks.
    #[state]
    q_at: [u64; QUEUE],
    /// Their bits.
    #[state]
    q_bits: [u16; QUEUE],
    /// The value each puts in `+0x3C` with it (a byte's, a measurement's), where it has one.
    #[state]
    q_rx: [u16; QUEUE],
    /// Whether each carries a value.
    #[state]
    q_has_rx: [u8; QUEUE],
    /// The queued events.
    #[state]
    q_len: u8,
    /// Words sent, a count.
    #[state]
    n_words: u64,
    /// Answers received, a count.
    #[state]
    n_answers: u64,
    /// Measurements, a count.
    #[state]
    n_measures: u64,
    /// Interrupts raised, a count.
    #[state]
    n_raises: u64,
    /// The interrupt's net.
    #[skip(wiring)]
    net: Option<NetId>,
    /// Its times.
    #[skip(wiring)]
    pace: Pace,
}

/// One bit time (1 ms at 1 kbit/s) in the node's ticks (the 26 MHz system clock, [`crate::clock`]).
pub const BIT_TICKS: u64 = crate::clock::SYSCLK_HZ / 1000;
/// One byte's time, ten bits, 10 ms.
pub const BYTE_TICKS: u64 = BIT_TICKS * 10;

/// How long the engine takes, in the node's ticks.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Pace {
    /// A word on the line, either way; a measurement.
    pub byte: u64,
    /// Each of a send's readiness, the turnaround and an answer's end.
    pub step: u64,
}

impl Pace {
    /// The UPP phones': ten bit times a byte, a bit time a step.
    pub const UPP: Pace = Pace {
        byte: BYTE_TICKS,
        step: BIT_TICKS,
    };
    /// The TIKU phone's: a byte in its eight bit times and next to nothing between \[D: 05.50 reads 32 registers at once
    /// and gives them 563 ms, waiting 3 ms before the first and 1 ms before each answer, which leaves 16.5 ms for a
    /// register's two bytes; at [`Pace::UPP`] it gave up at the 24th and began again \[C:run\]\]. The steps' length is
    /// \[S\].
    pub const TIKU: Pace = Pace {
        byte: BIT_TICKS * 8,
        step: BIT_TICKS / 10,
    };
}

impl Default for Pace {
    fn default() -> Pace {
        Pace::UPP
    }
}

impl AccLine {
    /// An engine raising its interrupt on `net`, at the UPP's pace.
    #[must_use]
    pub fn new(net: NetId) -> AccLine {
        AccLine {
            net: Some(net),
            ..AccLine::default()
        }
    }

    /// Sets its pace (wiring).
    pub const fn set_pace(&mut self, pace: Pace) {
        self.pace = pace;
    }

    /// One step's time, in ticks.
    const fn step(&self) -> u64 {
        self.pace.step
    }

    /// One byte's time, in ticks.
    const fn byte(&self) -> u64 {
        self.pace.byte
    }

    /// A read of the engine's register `off`.
    #[must_use]
    pub const fn read(&self, off: u32) -> u16 {
        match off {
            CTRL => self.ctrl,
            TX => self.tx,
            RX => self.rx,
            EVENTS => self.events,
            MASK => self.mask,
            _ => 0,
        }
    }

    /// A write of `v` to the engine's register `off` at the node's tick `now`, the accessory `peer` on the line.
    pub fn write(&mut self, off: u32, v: u16, now: u64, peer: &mut dyn Peer, fx: &mut Effects) {
        match off {
            CTRL => {
                let was = self.ctrl & 7;
                self.ctrl = v;
                let m = v & 7;
                if m != was {
                    self.start(m, now, peer);
                }
            }
            TX => {
                self.tx = v;
                if self.ctrl & 7 == mode::SEND {
                    self.n_words = self.n_words.wrapping_add(1);
                    peer.word(v);
                    let at = now + self.byte();
                    self.push(at, ev::SENT, None);
                }
            }
            RX => self.rx = v,
            EVENTS => self.events &= !v,
            MASK => self.mask = v,
            _ => {}
        }
        self.raise_if(fx);
    }

    /// An operation begins in mode `m`.
    fn start(&mut self, m: u16, now: u64, peer: &mut dyn Peer) {
        self.q_len = 0;
        match m {
            mode::MEASURE => {
                self.n_measures = self.n_measures.wrapping_add(1);
                if let Some(v) = peer.measure() {
                    let at = now + self.byte();
                    self.push(at, ev::TURN, Some(v));
                }
            }
            mode::SEND => {
                let at = now + self.step();
                self.push(at, ev::SENT, None);
            }
            mode::RECEIVE => {
                if let Some(b) = peer.answer() {
                    self.n_answers = self.n_answers.wrapping_add(1);
                    let turn = now + self.step();
                    let byte = turn + self.byte();
                    self.push(turn, ev::TURN, None);
                    self.push(byte, ev::BYTE, Some(u16::from(b)));
                    self.push(byte + self.step(), ev::END, None);
                }
            }
            _ => {}
        }
    }

    /// Queues the event `bits` at `at`, with the value it brings.
    fn push(&mut self, at: u64, bits: u16, rx: Option<u16>) {
        let k = usize::from(self.q_len);
        if k < QUEUE {
            self.q_at[k] = at;
            self.q_bits[k] = bits;
            self.q_rx[k] = rx.unwrap_or(0);
            self.q_has_rx[k] = u8::from(rx.is_some());
            self.q_len += 1;
        }
    }

    /// When the next queued event is due, in ticks; `u64::MAX`: none.
    #[must_use]
    pub fn due(&self) -> u64 {
        if self.q_len == 0 { u64::MAX } else { self.q_at[0] }
    }

    /// Advances the engine to the node's tick `now`: raises each queued event that is due, in order.
    pub fn tick(&mut self, now: u64, fx: &mut Effects) {
        if self.due() > now {
            return;
        }
        while self.q_len > 0 && self.q_at[0] <= now {
            if self.q_has_rx[0] != 0 {
                self.rx = self.q_rx[0];
            }
            self.events |= self.q_bits[0];
            let n = usize::from(self.q_len);
            for k in 1..n {
                self.q_at[k - 1] = self.q_at[k];
                self.q_bits[k - 1] = self.q_bits[k];
                self.q_rx[k - 1] = self.q_rx[k];
                self.q_has_rx[k - 1] = self.q_has_rx[k];
            }
            self.q_len -= 1;
        }
        self.raise_if(fx);
    }

    /// Raises the interrupt while an unmasked event stands.
    fn raise_if(&mut self, fx: &mut Effects) {
        if self.events & !self.mask & 0xFF != 0
            && let Some(net) = self.net
        {
            self.n_raises = self.n_raises.wrapping_add(1);
            fx.raise(net);
        }
    }

    /// Loads the registers from the latches of a PUP without the engine (`latch(off)` each), for a machine saved
    /// without the engine and restored with it. The mode and enables, the word, the value and the mask are taken as
    /// written. No event stands (writing an event bit clears it, and nothing raised one) and no operation is under way.
    /// A phone at its idle screen has latched only its `0xFF` writes to the events and the mask \[C:run, RH-20 06.34\],
    /// so the engine stands as one that took those writes.
    pub fn from_latches(&mut self, latch: impl Fn(u32) -> u16) {
        self.ctrl = latch(CTRL);
        self.tx = latch(TX);
        self.rx = latch(RX);
        self.events = 0;
        self.mask = latch(MASK);
        self.q_len = 0;
    }

    /// The report's counts: words sent, answers, measurements, interrupts raised.
    #[must_use]
    pub const fn counts(&self) -> (u64, u64, u64, u64) {
        (self.n_words, self.n_answers, self.n_measures, self.n_raises)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A peer answering as an accessory with an 8-byte identity at registers 0-7.
    struct Acc {
        last: Option<u16>,
        words: alloc::vec::Vec<u16>,
    }

    impl Peer for Acc {
        fn measure(&mut self) -> Option<u16> {
            Some(0x12)
        }
        fn word(&mut self, w: u16) {
            self.words.push(w);
            self.last = Some(w);
        }
        fn answer(&mut self) -> Option<u8> {
            self.last.take().map(|w| (w >> 2) as u8 + 0x80)
        }
    }

    fn fx() -> Effects {
        Effects::default()
    }

    /// A measurement: event 3 a byte's time later, its value in `+0x3C`, the interrupt raised while unmasked.
    #[test]
    fn a_measurement_ends_in_event_3_with_its_value() {
        let mut e = AccLine::new(NetId(11));
        let mut a = Acc {
            last: None,
            words: alloc::vec::Vec::new(),
        };
        let mut f = fx();
        e.write(MASK, 0, 0, &mut a, &mut f);
        e.write(CTRL, 0x21, 100, &mut a, &mut f);
        assert_eq!(e.due(), 100 + 260_000);
        e.tick(100 + 259_999, &mut f);
        assert_eq!(e.read(EVENTS), 0);
        e.tick(100 + 260_000, &mut f);
        assert_eq!((e.read(EVENTS), e.read(RX)), (ev::TURN, 0x12));
        assert_eq!(e.counts().3, 1);
        e.write(EVENTS, ev::TURN, 260_200, &mut a, &mut f);
        assert_eq!(e.read(EVENTS), 0);
    }

    /// A command and its answer: ready, the word sent, then the receive's turnaround, byte and end in order.
    #[test]
    fn a_command_is_sent_and_answered() {
        let mut e = AccLine::new(NetId(11));
        let mut a = Acc {
            last: None,
            words: alloc::vec::Vec::new(),
        };
        let mut f = fx();
        e.write(CTRL, mode::SEND, 0, &mut a, &mut f);
        e.tick(26_000, &mut f);
        assert_eq!(e.read(EVENTS), ev::SENT);
        e.write(EVENTS, ev::SENT, 26_000, &mut a, &mut f);
        e.write(TX, 0x0C, 26_000, &mut a, &mut f);
        e.tick(26_000 + 260_000, &mut f);
        assert_eq!(e.read(EVENTS), ev::SENT);
        e.write(EVENTS, 0xFF, 300_000, &mut a, &mut f);
        e.write(CTRL, mode::IDLE, 300_000, &mut a, &mut f);
        e.write(CTRL, mode::RECEIVE, 310_000, &mut a, &mut f);
        e.tick(310_000 + 26_000, &mut f);
        assert_eq!(e.read(EVENTS), ev::TURN);
        e.write(EVENTS, ev::TURN, 340_000, &mut a, &mut f);
        e.tick(310_000 + 26_000 + 260_000, &mut f);
        assert_eq!((e.read(EVENTS), e.read(RX)), (ev::BYTE, 0x83));
        e.write(EVENTS, ev::BYTE, 700_000, &mut a, &mut f);
        e.tick(310_000 + 26_000 + 260_000 + 26_000, &mut f);
        assert_eq!(e.read(EVENTS), ev::END);
        assert_eq!(a.words, [0x0C]);
        assert_eq!(e.counts().0, 1);
    }

    /// 05.50's 32 registers at TIKU's pace: with the 3 ms the driver waits before the first and the 1 ms before each
    /// answer they are through before its 563 ms are over; at the UPP's they are not.
    #[test]
    fn the_tiku_pace_reads_32_registers_in_time() {
        let read = |pace: Pace| {
            let mut e = AccLine::new(NetId(11));
            e.set_pace(pace);
            let mut a = Acc {
                last: None,
                words: alloc::vec::Vec::new(),
            };
            let mut f = fx();
            let mut now = 3 * BIT_TICKS;
            for reg in 0..32u16 {
                e.write(CTRL, mode::SEND, now, &mut a, &mut f);
                now = e.due();
                e.tick(now, &mut f);
                e.write(TX, reg << 2, now, &mut a, &mut f);
                now = e.due();
                e.tick(now, &mut f);
                e.write(CTRL, mode::IDLE, now, &mut a, &mut f);
                now += BIT_TICKS;
                e.write(CTRL, mode::RECEIVE, now, &mut a, &mut f);
                while e.due() != u64::MAX {
                    now = e.due();
                    e.tick(now, &mut f);
                }
                assert_eq!(e.read(RX), reg + 0x80);
            }
            now / BIT_TICKS
        };
        assert!(read(Pace::TIKU) < 563, "{} ms", read(Pace::TIKU));
        assert!(read(Pace::UPP) > 563, "{} ms", read(Pace::UPP));
    }

    /// A machine saved without the engine: the writes PUP latched become the engine's registers, with the events cleared
    /// and no operation under way, and the engine works on from there.
    #[test]
    fn the_latched_writes_become_the_engine_s_registers() {
        let mut e = AccLine::new(NetId(11));
        e.from_latches(|off| match off {
            EVENTS | MASK => 0xFF,
            CTRL => 0x20,
            _ => 0,
        });
        assert_eq!([CTRL, TX, RX, EVENTS, MASK].map(|o| e.read(o)), [0x20, 0, 0, 0, 0xFF]);
        assert_eq!(e.due(), u64::MAX);
        let mut a = Acc {
            last: None,
            words: alloc::vec::Vec::new(),
        };
        let mut f = fx();
        e.write(CTRL, 0x21, 0, &mut a, &mut f);
        e.tick(260_000, &mut f);
        assert_eq!((e.read(EVENTS), e.counts().3), (ev::TURN, 0), "masked as written");
    }

    /// A masked event raises nothing; unmasking it raises it.
    #[test]
    fn a_masked_event_waits_for_its_mask() {
        let mut e = AccLine::new(NetId(11));
        let mut a = Acc {
            last: None,
            words: alloc::vec::Vec::new(),
        };
        let mut f = fx();
        e.write(MASK, 0xFF, 0, &mut a, &mut f);
        e.write(CTRL, mode::MEASURE, 0, &mut a, &mut f);
        e.tick(1_000_000, &mut f);
        assert_eq!((e.read(EVENTS), e.counts().3), (ev::TURN, 0));
        e.write(MASK, 0, 1_000_000, &mut a, &mut f);
        assert_eq!(e.counts().3, 1);
    }
}
