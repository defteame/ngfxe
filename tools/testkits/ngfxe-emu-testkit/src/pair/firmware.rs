// SPDX-License-Identifier: MPL-2.0

//! The pair's firmware: one state machine for both nodes, by [`Traffic`], run an action at a time.

use ngfxe_emu_core::{LinkItem, Time, Visitor};

use super::ends::{Ends, Given};
use super::{FIFO, port};

/// The bytes of a message \[S\].
pub const MSG: u32 = 8;

/// What the modem computes on a message before its next, in steps: 100 µs \[S\].
pub const MODEM_WORK: u64 = 2_600;

/// What the engine computes on a message before its answer, in cycles: 100 µs \[S\].
pub const ENGINE_WORK: u64 = 15_000;

/// What the engine computes at each tick of its OS, in cycles: 10 µs \[S\].
pub const TICK_WORK: u64 = 1_500;

/// The traffic the pair's firmware makes. Each starts the same way: the modem turns its flow control on (RTS up) and
/// releases the engine (PURX up); the engine, out of reset, turns its flow control on and keeps its OS's tick.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Traffic {
    /// Nothing crosses after the start: the modem sleeps, the engine wakes at each tick, computes and sleeps.
    Idle,
    /// Messages both ways, one at a time: the modem raises its wake line and sends a message of [`MSG`] bytes; the
    /// engine, woken by it, reads it, computes and answers the same way; the modem reads the answer, computes and sends
    /// its next. Both sleep between.
    PingPong,
    /// Both ends send without pause, XBUS full both ways, and XABUS's words go both ways; each reads every byte it is
    /// given as it comes.
    Stream,
    /// Both compute without pause, and nothing crosses after the start.
    Busy,
    /// The modem sends without pause, and the engine reads what it is given only at its tick: flow control holds the
    /// modem back.
    SlowReader,
}

/// What an action did.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Act {
    /// Something.
    Did,
    /// Nothing was left to do: the processor waits for an interrupt.
    Sleep,
}

/// A node's firmware: its traffic and its end (not state), and where it stands.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Firmware {
    traffic: Traffic,
    modem: bool,
    /// The start is done.
    up: bool,
    /// Computing left before the next action: steps on the modem, cycles on the engine.
    pub(crate) work: u64,
    /// Bytes of the message being sent still to queue.
    out: u32,
    /// Bytes of the message being received read so far.
    inn: u32,
    /// Messages queued whole.
    pub sent: u64,
    /// Messages read whole.
    pub got: u64,
    /// Bytes queued: the next byte's number.
    pub queued: u64,
    /// The slow reader reads its receive FIFO dry (from its tick).
    drain: bool,
}

impl Firmware {
    pub(crate) fn new(traffic: Traffic, modem: bool) -> Firmware {
        Firmware {
            traffic,
            modem,
            up: false,
            work: 0,
            out: 0,
            inn: 0,
            sent: 0,
            got: 0,
            queued: 0,
            drain: false,
        }
    }

    /// The traffic it makes.
    #[must_use]
    pub fn traffic(&self) -> Traffic {
        self.traffic
    }

    /// Whether it reads each byte as it comes (an interrupt per character) rather than at its tick.
    fn reads_as_given(&self) -> bool {
        self.modem || self.traffic != Traffic::SlowReader
    }

    /// Whether it keeps its transmit FIFO full.
    fn streams(&self) -> bool {
        self.traffic == Traffic::Stream || (self.traffic == Traffic::SlowReader && self.modem)
    }

    /// One action, its sends stamped `at`.
    pub(crate) fn act(&mut self, e: &mut Ends, at: Time) -> Act {
        if !self.up {
            self.up = true;
            e.enable_flow(at);
            if self.modem {
                e.send(at, port::PURX, LinkItem::Level(true));
            }
            if self.traffic == Traffic::Busy {
                self.work = u64::MAX;
            }
            return Act::Did;
        }
        // a call's words go once the far end's flow control is on
        if self.traffic == Traffic::Stream && e.pcm_next == Time::NEVER && e.uart.cts {
            e.pcm_next = at;
            return Act::Did;
        }
        // a byte read, the receive FIFO's interrupt's work
        if !e.uart.rx.is_empty() && (self.reads_as_given() || self.drain) {
            e.read(at);
            if e.uart.rx.is_empty() {
                self.drain = false;
            }
            if self.traffic == Traffic::PingPong {
                self.inn += 1;
                if self.inn == MSG {
                    // a message in: compute on it, then send the next (the modem) or the answer (the engine)
                    self.inn = 0;
                    self.got += 1;
                    self.out = MSG;
                    self.work = if self.modem { MODEM_WORK } else { ENGINE_WORK };
                }
            }
            return Act::Did;
        }
        // a message queued whole: its wake line falls once the FIFO has emptied onto the line
        if e.wake_out && self.out == 0 && e.uart.tx.is_empty() {
            e.wake_out = false;
            e.send(at, port::WAKE_OUT, LinkItem::Level(false));
            return Act::Did;
        }
        let more = self.streams() || self.out > 0;
        if more && e.uart.tx.len() < FIFO {
            // a message starts with its wake line's rising edge
            if self.traffic == Traffic::PingPong && !e.wake_out {
                e.wake_out = true;
                e.send(at, port::WAKE_OUT, LinkItem::Level(true));
                return Act::Did;
            }
            let byte = (self.queued as u8) ^ if self.modem { 0 } else { 0x80 };
            e.uart.tx.push(byte);
            self.queued += 1;
            if self.out > 0 {
                self.out -= 1;
                if self.out == 0 {
                    self.sent += 1;
                }
            }
            return Act::Did;
        }
        Act::Sleep
    }

    /// A delivery; whether it interrupts the processor.
    pub(crate) fn given(&mut self, g: Given) -> bool {
        match g {
            Given::Char => self.reads_as_given(),
            // the modem's first message waits for the engine's flow control, and so does a call's first word
            Given::Cts(true) if self.modem && self.traffic == Traffic::PingPong && self.sent == 0 && self.out == 0 => {
                self.out = MSG;
                true
            }
            Given::Cts(true) => self.traffic == Traffic::Stream,
            Given::Wake => true,
            Given::Cts(_) | Given::Purx(_) | Given::Other => false,
        }
    }

    /// The engine's OS tick.
    pub(crate) fn tick(&mut self) {
        match self.traffic {
            Traffic::SlowReader => self.drain = true,
            Traffic::Busy => {}
            _ => self.work = self.work.saturating_add(TICK_WORK),
        }
    }

    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("up");
        v.bool(&mut self.up);
        v.field("work");
        v.u64(&mut self.work);
        v.field("out");
        v.u32(&mut self.out);
        v.field("inn");
        v.u32(&mut self.inn);
        v.field("sent");
        v.u64(&mut self.sent);
        v.field("got");
        v.u64(&mut self.got);
        v.field("queued");
        v.u64(&mut self.queued);
        v.field("drain");
        v.bool(&mut self.drain);
    }
}
