// SPDX-License-Identifier: MPL-2.0

//! A node's ends of the nets that cross: XBUS's UART, the wake lines, XABUS's port, and the record of what crossed.

use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_list};
use ngfxe_emu_core::{LinkItem, PortId, Time, Visitor};

use super::{CHAR, FIFO, FRAME, HALT, LOG, START, port};

/// The transmit FIFO's level at which the firmware is woken to fill it again, half the FIFO \[S\].
pub(crate) const TX_LOW: usize = FIFO / 2;

/// One end of XBUS, as the toy has it: a transmit FIFO sent a character at a time while CTS is up, the transmitter
/// looking at CTS before each character; a receive FIFO whose level drives RTS once flow control is on, RTS falling at
/// [`HALT`] bytes and rising again at [`START`].
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Uart {
    /// Bytes waiting to be sent, oldest first.
    pub tx: Vec<u8>,
    /// When the line is free: the last character's stop bit ends.
    pub line_free: Time,
    /// CTS: the far end's RTS as it last reached this end.
    pub cts: bool,
    /// Bytes received and not yet read, oldest first.
    pub rx: Vec<u8>,
    /// Flow control is on: RTS follows the receive FIFO's level.
    pub flow: bool,
    /// RTS, as this end drives it.
    pub rts: bool,
    /// Characters sent.
    pub sent: u64,
    /// Characters received, those that found the receive FIFO full among them.
    pub received: u64,
    /// Characters that found the receive FIFO full, and were lost.
    pub overruns: u64,
    /// Characters received with a framing error ([`LinkItem::FRAMING`]).
    pub framing: u64,
    /// The most bytes the receive FIFO held.
    pub peak: u8,
}

impl Uart {
    /// When the transmitter starts its next character: when the line is free, while a byte waits and CTS is up.
    #[must_use]
    pub fn tx_due(&self) -> Time {
        if self.cts && !self.tx.is_empty() {
            self.line_free
        } else {
            Time::NEVER
        }
    }

    /// The transmitter at `now`: the next character, when one is due.
    fn transmit(&mut self, now: Time) -> Option<LinkItem> {
        if self.tx_due() > now {
            return None;
        }
        let b = self.tx.remove(0);
        self.line_free = now.saturating_add(u64::from(CHAR));
        self.sent += 1;
        Some(LinkItem::char(u16::from(b), CHAR))
    }

    /// Flow control on: RTS up while the receive FIFO is below the halt level. The level RTS takes.
    fn enable(&mut self) -> LinkItem {
        self.flow = true;
        self.rts = self.rx.len() < HALT;
        LinkItem::Level(self.rts)
    }

    /// A character in: into the receive FIFO, or lost when it is full; RTS falls at the halt level. The level to send
    /// when RTS moved.
    fn receive(&mut self, data: u16, flags: u8) -> Option<LinkItem> {
        self.received += 1;
        if flags & LinkItem::FRAMING != 0 {
            self.framing += 1;
        }
        if self.rx.len() >= FIFO {
            self.overruns += 1;
            return None;
        }
        self.rx.push(data as u8);
        self.peak = self.peak.max(self.rx.len() as u8);
        if self.flow && self.rts && self.rx.len() >= HALT {
            self.rts = false;
            return Some(LinkItem::Level(false));
        }
        None
    }

    /// The firmware reads a byte; RTS rises again at the start level. The level to send when RTS moved.
    fn read(&mut self) -> Option<LinkItem> {
        if self.rx.is_empty() {
            return None;
        }
        self.rx.remove(0);
        if self.flow && !self.rts && self.rx.len() <= START {
            self.rts = true;
            return Some(LinkItem::Level(true));
        }
        None
    }

    fn visit(&mut self, v: &mut dyn Visitor) {
        visit_bytes(v, &mut self.tx, FIFO, "tx", Bound::Count("bytes to send"));
        v.field("line_free");
        v.u64(&mut self.line_free.0);
        v.field("cts");
        v.bool(&mut self.cts);
        visit_bytes(v, &mut self.rx, FIFO, "rx", Bound::Count("bytes received"));
        v.field("flow");
        v.bool(&mut self.flow);
        v.field("rts");
        v.bool(&mut self.rts);
        for (name, n) in [
            ("sent", &mut self.sent),
            ("received", &mut self.received),
            ("overruns", &mut self.overruns),
            ("framing", &mut self.framing),
        ] {
            v.field(name);
            v.u64(n);
        }
        v.field("peak");
        v.u8(&mut self.peak);
    }
}

/// An item that crossed: when, which way, at which port.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Record {
    /// When the node sent it (the time the machine stamps it with) or was given it.
    pub at: Time,
    /// The node sent it.
    pub out: bool,
    /// The node's port.
    pub port: PortId,
    /// The item.
    pub item: LinkItem,
}

impl Record {
    const BLANK: Record = Record {
        at: Time::ZERO,
        out: false,
        port: PortId(0),
        item: LinkItem::Level(false),
    };
}

/// What a delivery was, for the node and its firmware.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Given {
    /// A character, into the receive FIFO.
    Char,
    /// CTS moved.
    Cts(bool),
    /// The wake line rose.
    Wake,
    /// PURX's level.
    Purx(bool),
    /// Anything else: a word, the wake line falling.
    Other,
}

/// What the devices did at a time.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct Devices {
    /// They sent.
    pub(crate) sent: bool,
    /// The firmware is woken: the transmit FIFO fell to its low level, or emptied under a message's wake line.
    pub(crate) wake: bool,
}

/// A node's ends of the crossing nets, and the record of what crossed: a digest of every item sent and given, and the
/// first [`LOG`] of them.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ends {
    /// XBUS.
    pub uart: Uart,
    /// The wake line this node drives.
    pub wake_out: bool,
    /// The wake line that wakes it, as it last reached it.
    pub wake_in: bool,
    /// The wake line's rising edges it saw.
    pub wakes: u64,
    /// XABUS: when its next word goes ([`Time::NEVER`] while no call runs).
    pub pcm_next: Time,
    /// XABUS's words sent.
    pub pcm_sent: u64,
    /// XABUS's words received.
    pub pcm_got: u64,
    /// The FNV-1a digest of every record.
    pub digest: u64,
    /// The records made.
    pub records: u64,
    /// The first [`LOG`] records.
    pub log: Vec<Record>,
    /// Sent since the machine last took them.
    sends: Vec<(PortId, LinkItem)>,
}

impl Ends {
    pub(crate) fn new() -> Ends {
        Ends {
            uart: Uart::default(),
            wake_out: false,
            wake_in: false,
            wakes: 0,
            pcm_next: Time::NEVER,
            pcm_sent: 0,
            pcm_got: 0,
            digest: FNV_BASIS,
            records: 0,
            log: Vec::new(),
            sends: Vec::new(),
        }
    }

    /// The records of what the node sent at `port`.
    pub fn sent_at(&self, port: PortId) -> impl Iterator<Item = &Record> {
        self.log.iter().filter(move |r| r.out && r.port == port)
    }

    /// The records of what the node was given at `port`.
    pub fn given_at(&self, port: PortId) -> impl Iterator<Item = &Record> {
        self.log.iter().filter(move |r| !r.out && r.port == port)
    }

    fn record(&mut self, at: Time, out: bool, port: PortId, item: LinkItem) {
        let (kind, a, b, c) = item_words(item);
        let mut h = self.digest;
        for x in [
            at.0,
            u64::from(out),
            u64::from(port.0),
            u64::from(kind),
            u64::from(a),
            u64::from(b),
            u64::from(c),
        ] {
            for byte in x.to_le_bytes() {
                h = (h ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
            }
        }
        self.digest = h;
        self.records += 1;
        if self.log.len() < LOG {
            self.log.push(Record { at, out, port, item });
        }
    }

    /// Sends `item` at `port`, stamped `at` by the machine.
    pub(crate) fn send(&mut self, at: Time, port: PortId, item: LinkItem) {
        self.record(at, true, port, item);
        self.sends.push((port, item));
    }

    /// Whether anything waits for the machine to take it.
    pub(crate) fn sending(&self) -> bool {
        !self.sends.is_empty()
    }

    pub(crate) fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        out.append(&mut self.sends);
    }

    /// Flow control on: RTS sent at `at`.
    pub(crate) fn enable_flow(&mut self, at: Time) {
        let rts = self.uart.enable();
        self.send(at, port::RTS, rts);
    }

    /// The firmware reads a byte; RTS sent at `at` when it rose.
    pub(crate) fn read(&mut self, at: Time) {
        if let Some(rts) = self.uart.read() {
            self.send(at, port::RTS, rts);
        }
    }

    /// When the devices next act: the transmitter's next character, XABUS's next word.
    pub(crate) fn next_event(&self) -> Time {
        self.uart.tx_due().min(self.pcm_next)
    }

    /// The devices at `now`: the transmitter's character and XABUS's word, when due.
    pub(crate) fn devices(&mut self, now: Time) -> Devices {
        let mut d = Devices::default();
        if let Some(item) = self.uart.transmit(now) {
            self.send(now, port::XBUS, item);
            d.sent = true;
            d.wake = self.uart.tx.len() == TX_LOW || (self.uart.tx.is_empty() && self.wake_out);
        }
        if self.pcm_next <= now {
            self.send(now, port::XABUS, LinkItem::Word(self.pcm_sent as u32));
            self.pcm_sent += 1;
            self.pcm_next = self.pcm_next.saturating_add(FRAME);
            d.sent = true;
        }
        d
    }

    /// An item given at `at`: into the UART, onto a line, into XABUS's port. RTS, when a character moved it, is sent
    /// stamped `send_at`.
    pub(crate) fn deliver(&mut self, at: Time, send_at: Time, port: PortId, item: LinkItem) -> Given {
        self.record(at, false, port, item);
        match (port, item) {
            (port::XBUS, LinkItem::Char { data, flags, .. }) => {
                if let Some(rts) = self.uart.receive(data, flags) {
                    self.send(send_at, port::RTS, rts);
                }
                Given::Char
            }
            (port::CTS, LinkItem::Level(l)) => {
                self.uart.cts = l;
                Given::Cts(l)
            }
            (port::WAKE_IN, LinkItem::Level(l)) => {
                let rose = l && !self.wake_in;
                self.wake_in = l;
                if rose {
                    self.wakes += 1;
                    Given::Wake
                } else {
                    Given::Other
                }
            }
            (port::PURX, LinkItem::Level(l)) => Given::Purx(l),
            (port::XABUS, LinkItem::Word(_)) => {
                self.pcm_got += 1;
                Given::Other
            }
            _ => Given::Other,
        }
    }

    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        self.uart.visit(v);
        v.field("wake_out");
        v.bool(&mut self.wake_out);
        v.field("wake_in");
        v.bool(&mut self.wake_in);
        v.field("wakes");
        v.u64(&mut self.wakes);
        v.field("pcm_next");
        v.u64(&mut self.pcm_next.0);
        v.field("pcm_sent");
        v.u64(&mut self.pcm_sent);
        v.field("pcm_got");
        v.u64(&mut self.pcm_got);
        v.field("digest");
        v.u64(&mut self.digest);
        v.field("records");
        v.u64(&mut self.records);
        visit_list(
            v,
            &mut self.log,
            LOG,
            "log",
            Bound::Count("records"),
            || Record::BLANK,
            |r, v| {
                v.u64(&mut r.at.0);
                v.bool(&mut r.out);
                v.u8(&mut r.port.0);
                visit_item(&mut r.item, v);
            },
        );
        visit_list(
            v,
            &mut self.sends,
            64,
            "sends",
            Bound::Count("items to send"),
            || (PortId(0), LinkItem::Level(false)),
            |e, v| {
                v.u8(&mut e.0.0);
                visit_item(&mut e.1, v);
            },
        );
    }
}

const FNV_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// An item as four words: its kind, then its fields.
fn item_words(item: LinkItem) -> (u8, u32, u32, u8) {
    match item {
        LinkItem::Char { data, ticks, flags } => (0, u32::from(data), ticks, flags),
        LinkItem::CharTime(t) => (1, t, 0, 0),
        LinkItem::Level(l) => (2, u32::from(l), 0, 0),
        LinkItem::Word(w) => (3, w, 0, 0),
    }
}

fn visit_item(it: &mut LinkItem, v: &mut dyn Visitor) {
    let (mut kind, mut a, mut b, mut c) = item_words(*it);
    v.u8(&mut kind);
    v.u32(&mut a);
    v.u32(&mut b);
    v.u8(&mut c);
    if v.loading() {
        *it = match kind {
            0 => LinkItem::Char {
                data: a as u16,
                ticks: b,
                flags: c,
            },
            1 => LinkItem::CharTime(a),
            2 => LinkItem::Level(a != 0),
            _ => LinkItem::Word(a),
        };
    }
}
