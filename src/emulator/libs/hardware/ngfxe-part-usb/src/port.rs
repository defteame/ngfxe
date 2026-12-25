// SPDX-License-Identifier: MPL-2.0

//! The PC's port at the cable's far end: what the PC asks for ([`ngfxe_usb::cable`]) becomes transactions with the
//! phone's controller ([`ngfxe_usb::bus::Device`]), at a full-speed bus's pace on the machine's own time, and the
//! results go back.
//!
//! The PC itself is outside the machine. What it asks arrives as bytes, inputs of the run; the port keeps the bus's
//! times and the data toggles, so a run with the same bytes at the same steps is the same run. The port knows no
//! descriptor and no class: enumeration is the PC's.
//!
//! A real host asks a device with nothing to send again and again and is told NAK. The port waits until the device
//! says it has something else to answer, so an idle cable costs nothing.
//!
//! With no PC the port never resets the bus, and the phone sees a cable whose data lines stay idle, as behind a
//! charger that has the plug.

use alloc::boxed::Box;
use alloc::vec;

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;
use ngfxe_usb::bus::{Device, Given, Handshake, NUMBER, PACKET_MAX, SETUP_LEN, TO_HOST, transaction_ns};
use ngfxe_usb::cable::{self, DATA_MAX, FRAME_MAX, Outcome, Pipe, Report, Request};

use crate::steps;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The port's section leaf (`wd2.usbport` on the WD2 node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("usbport", STATE_VERSION);

const MS: u64 = 1_000_000;
/// The time a device's pull-up is on before the PC is told of it \[C:doc: USB 2.0, 7.1.7.3, TATTDB\].
pub const DEBOUNCE_NS: u64 = 100 * MS;
/// The time with no traffic after which a device sees the bus idle \[C:doc: 7.1.7.6\].
pub const IDLE_NS: u64 = 3 * MS;
/// A reset from a PC's own port, and the time a device has after it \[C:doc: 7.1.7.5, TDRSTR and TRSTRCY\].
pub const RESET_NS: u64 = 60 * MS;
/// The time a device has to take up a new address \[C:doc: 9.2.6.3\].
pub const ADDRESS_NS: u64 = 2 * MS;
/// The time a device may take for its next packet once data has come, before the request ends with what there is: a
/// frame. A PC's driver has several short requests out at once and sees the same \[D\].
pub const MORE_NS: u64 = MS;
/// The tries at a device that doesn't answer \[C:doc: 8.6: an error count of three\].
const TRIES: u8 = 3;

/// The pipes: the control one and seven others.
pub const PIPES: usize = 8;
/// The control pipe.
const CONTROL: usize = 0;

/// `SET_ADDRESS`'s `bmRequestType` and `bRequest`.
const SET_ADDRESS: [u8; 2] = [0, 5];

/// What a pipe is at.
mod stage {
    /// Nothing.
    pub(super) const NONE: u8 = 0;
    /// The SETUP packet.
    pub(super) const SETUP: u8 = 1;
    /// Data to the device.
    pub(super) const OUT: u8 = 2;
    /// Data from it.
    pub(super) const IN: u8 = 3;
    /// A control transfer's empty packet to the device, after data from it.
    pub(super) const STATUS_OUT: u8 = 4;
    /// A control transfer's empty packet from the device.
    pub(super) const STATUS_IN: u8 = 5;
    /// The request has ended and the PC is not told yet.
    pub(super) const ENDED: u8 = 6;
}

/// One pipe: an endpoint and the request on it.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
struct Line {
    /// It belongs to an endpoint.
    #[state]
    used: bool,
    /// The device's address.
    #[state]
    address: u8,
    /// The endpoint's.
    #[state]
    endpoint: u8,
    /// Its packet size.
    #[state]
    packet: u8,
    /// The milliseconds between two tries, 0 for a bulk or control endpoint.
    #[state]
    interval: u8,
    /// The step of the next try, for one with an interval; for a bulk one to the host, the step at which what has come is
    /// all there is.
    #[state]
    next: u64,
    /// The next packet is DATA1.
    #[state]
    data1: bool,
    /// What the request is at.
    #[state]
    stage: u8,
    /// The transactions in a row that got no answer.
    #[state]
    silent: u8,
    /// How it ended.
    #[state]
    outcome: u8,
    /// A control transfer's SETUP packet.
    #[state]
    setup: [u8; SETUP_LEN],
    /// The bytes to go to the device, or the most to come from it.
    #[state]
    len: u16,
    /// Those that went or came.
    #[state]
    at: u16,
    /// The data.
    #[state]
    data: [u8; DATA_MAX],
}

impl Line {
    const EMPTY: Line = Line {
        used: false,
        address: 0,
        endpoint: 0,
        packet: 0,
        interval: 0,
        next: 0,
        data1: false,
        stage: stage::NONE,
        silent: 0,
        outcome: 0,
        setup: [0; SETUP_LEN],
        len: 0,
        at: 0,
        data: [0; DATA_MAX],
    };

    /// Its endpoint is at its start, with nothing asked of it: another may have the pipe.
    const fn free(&self) -> bool {
        !self.used || self.stage == stage::NONE && !self.data1
    }

    /// Data has come from a bulk endpoint and there may be more.
    const fn gathers(&self) -> bool {
        self.stage == stage::IN && self.interval == 0 && self.endpoint & NUMBER != 0 && self.at > 0
    }

    /// A request is under way.
    const fn busy(&self) -> bool {
        !matches!(self.stage, stage::NONE | stage::ENDED)
    }

    /// The endpoint its next transaction is with.
    const fn target(&self) -> u8 {
        match self.stage {
            stage::IN | stage::STATUS_IN => self.endpoint | TO_HOST,
            _ => self.endpoint & NUMBER,
        }
    }

    /// Whether its next transaction would bring anything.
    fn ready(&self, dev: &impl Device) -> bool {
        self.busy() && (self.stage == stage::SETUP || dev.ready(self.address, self.target()))
    }

    fn end(&mut self, outcome: Outcome) {
        self.stage = stage::ENDED;
        self.outcome = outcome.number();
    }

    fn begin(&mut self, stage: u8, len: usize) {
        self.stage = stage;
        self.silent = 0;
        self.len = len as u16;
        self.at = 0;
    }

    /// The packet to go to the device next.
    fn chunk(&self) -> &[u8] {
        let (at, len) = (usize::from(self.at), usize::from(self.len));
        &self.data[at..len.min(at + usize::from(self.packet))]
    }

    /// The stage after a control transfer's data.
    const fn status(&self) -> u8 {
        if self.stage == stage::IN {
            stage::STATUS_OUT
        } else {
            stage::STATUS_IN
        }
    }

    /// The data has gone or come; a control transfer has its status to do.
    fn through(&mut self) {
        if self.endpoint & NUMBER == 0 {
            self.stage = self.status();
            self.data1 = true;
        } else {
            self.end(Outcome::Done);
        }
    }

    /// The device didn't answer.
    fn silent(&mut self) {
        self.silent += 1;
        if self.silent == TRIES {
            self.end(Outcome::Silent);
        }
    }

    /// Its next transaction with `dev`; the bytes of data it carried.
    fn transact(&mut self, dev: &mut impl Device) -> usize {
        let number = self.endpoint & NUMBER;
        match self.stage {
            stage::SETUP => {
                if dev.setup(self.address, &self.setup) == Handshake::Ack {
                    self.silent = 0;
                    self.data1 = true;
                    self.stage = match (self.len, self.setup[0] & TO_HOST != 0) {
                        (0, _) => stage::STATUS_IN,
                        (_, true) => stage::IN,
                        (_, false) => stage::OUT,
                    };
                } else {
                    self.silent();
                }
                SETUP_LEN
            }
            stage::OUT | stage::STATUS_OUT => {
                let bytes = if self.stage == stage::OUT { self.chunk() } else { &[] };
                let n = bytes.len();
                match dev.take(self.address, number, self.data1, bytes) {
                    Handshake::Ack => {
                        self.silent = 0;
                        self.data1 = !self.data1;
                        if self.stage == stage::STATUS_OUT {
                            self.end(Outcome::Done);
                        } else {
                            self.at += n as u16;
                            if self.at == self.len {
                                self.through();
                            }
                        }
                    }
                    Handshake::Nak => {}
                    Handshake::Stall => self.end(Outcome::Stalled),
                    Handshake::Silent => self.silent(),
                }
                n
            }
            _ => {
                let mut packet = [0; PACKET_MAX];
                match dev.give(self.address, number, &mut packet) {
                    Given::Packet { len, data1 } => {
                        self.silent = 0;
                        // one sent again, by its toggle: acknowledged and dropped
                        if data1 == self.data1 {
                            self.data1 = !data1;
                            self.came(&packet[..len]);
                        }
                        len
                    }
                    Given::Nak => 0,
                    Given::Stall => {
                        self.end(Outcome::Stalled);
                        0
                    }
                    Given::Silent => {
                        self.silent();
                        0
                    }
                }
            }
        }
    }

    /// A packet from the device.
    fn came(&mut self, packet: &[u8]) {
        if self.stage == stage::STATUS_IN {
            self.end(Outcome::Done);
            return;
        }
        let (at, len) = (usize::from(self.at), usize::from(self.len));
        if packet.len() > usize::from(self.packet) || at + packet.len() > len {
            self.end(Outcome::TooMuch);
            return;
        }
        self.data[at..at + packet.len()].copy_from_slice(packet);
        self.at += packet.len() as u16;
        if packet.len() < usize::from(self.packet) || usize::from(self.at) == len {
            self.through();
        }
    }
}

/// The port.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Port {
    /// The node's steps a second.
    #[fact("the node's steps a second")]
    pub step_hz: u64,
    /// A device's pull-up is on.
    #[state]
    present: bool,
    /// The PC may be told so.
    #[state]
    connected: bool,
    /// The step it may; 0 when none is due.
    #[state]
    connected_at: u64,
    /// The step the device sees the bus idle; 0 when none is due.
    #[state]
    idle_at: u64,
    /// The PC has asked for a reset.
    #[state]
    reset_asked: bool,
    /// The step the reset is over; 0 with none under way.
    #[state]
    reset_until: u64,
    /// The bus carries frames.
    #[state]
    running: bool,
    /// The bus is free from this step.
    #[state]
    free_at: u64,
    /// The pipe whose transaction is on the bus, plus one; 0 for none.
    #[state]
    on_bus: u8,
    /// The step the device answers it.
    #[state]
    answer_at: u64,
    /// The bulk pipe whose turn it is.
    #[state]
    turn: u8,
    /// The PC is to be told whether a device is there.
    #[state]
    tell_port: bool,
    /// It is to be told that the reset is over.
    #[state]
    tell_reset: bool,
    /// The pipes, [`PIPES`] of them.
    #[state]
    lines: Box<[Line]>,
    /// The PC's frame so far.
    #[state]
    asked: [u8; FRAME_MAX],
    /// Its bytes: up to three more than a length of 16 bits says.
    #[state]
    asked_len: u32,
    /// The frame on its way to the PC.
    #[state]
    told: [u8; FRAME_MAX],
    /// Its bytes.
    #[state]
    told_len: u16,
    /// Those the PC has.
    #[state]
    told_at: u16,
    /// The transactions so far.
    #[state]
    pub n_transactions: u64,
    /// The PC's frames that made no sense, or named more endpoints than the port has pipes.
    #[state]
    pub n_refused: u64,
}

impl Port {
    /// Its known-limitations row (`ngfxe-part-usb::usbport`).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "usbport",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The port with nothing plugged in, at `step_hz` steps a second.
    #[must_use]
    pub fn new(step_hz: u64) -> Port {
        Port {
            step_hz,
            present: false,
            connected: false,
            connected_at: 0,
            idle_at: 0,
            reset_asked: false,
            reset_until: 0,
            running: false,
            free_at: 0,
            on_bus: 0,
            answer_at: 0,
            turn: 1,
            tell_port: false,
            tell_reset: false,
            lines: vec![Line::EMPTY; PIPES].into_boxed_slice(),
            asked: [0; FRAME_MAX],
            asked_len: 0,
            told: [0; FRAME_MAX],
            told_len: 0,
            told_at: 0,
            n_transactions: 0,
            n_refused: 0,
        }
    }

    const fn after(&self, now: u64, ns: u64) -> u64 {
        now + steps(ns, self.step_hz)
    }

    /// The PC's bytes. All are taken: a request that comes while its pipe is busy replaces the one under way.
    pub fn offer(&mut self, bytes: &[u8]) -> usize {
        for &b in bytes {
            let at = self.asked_len as usize;
            if at == 0 && b == 0 {
                continue;
            }
            // a frame too long to be one: its bytes are counted off and dropped
            if let Some(to) = self.asked.get_mut(at) {
                *to = b;
            }
            self.asked_len += 1;
            let have = self.asked_len as usize;
            if have >= 3 && cable::length(&self.asked).is_some_and(|whole| have == whole) {
                self.asked_len = 0;
                let frame = self.asked;
                match frame.get(..have).and_then(Request::read) {
                    Some(r) => self.ask(&r),
                    None => self.n_refused += 1,
                }
            }
        }
        bytes.len()
    }

    /// One request.
    fn ask(&mut self, r: &Request<'_>) {
        match *r {
            Request::Attach => {
                for l in &mut self.lines {
                    l.stage = stage::NONE;
                }
                self.on_bus = 0;
                self.told_len = 0;
                self.told_at = 0;
                self.tell_reset = false;
                self.tell_port = true;
            }
            Request::Reset => self.reset_asked = true,
            Request::Control {
                address,
                packet,
                setup,
                data,
            } => {
                let l = &mut self.lines[CONTROL];
                *l = Line {
                    used: true,
                    address,
                    packet: packet.clamp(8, PACKET_MAX as u8),
                    setup,
                    ..Line::EMPTY
                };
                let len = if setup[0] & TO_HOST != 0 {
                    usize::from(u16::from_le_bytes([setup[6], setup[7]])).min(DATA_MAX)
                } else {
                    l.data[..data.len()].copy_from_slice(data);
                    data.len()
                };
                l.begin(stage::SETUP, len);
                self.asked_of(CONTROL);
            }
            Request::Out { pipe, data } => {
                if let Some(i) = self.line(pipe) {
                    let l = &mut self.lines[i];
                    l.data[..data.len()].copy_from_slice(data);
                    l.begin(stage::OUT, data.len());
                    self.asked_of(i);
                }
            }
            Request::In { pipe, most } => {
                if let Some(i) = self.line(pipe) {
                    self.lines[i].begin(stage::IN, usize::from(most).min(DATA_MAX));
                    self.asked_of(i);
                }
            }
            Request::Cancel {
                address,
                endpoint,
                afresh,
            } => {
                if let Some(i) = self.find(address, endpoint) {
                    self.lines[i].stage = stage::NONE;
                    if afresh {
                        self.lines[i].data1 = false;
                    }
                    self.taken_off(i);
                }
            }
        }
    }

    /// Pipe `i` has a new request: one of its own on the bus is void, and with no running bus it ends at once.
    fn asked_of(&mut self, i: usize) {
        self.taken_off(i);
        if !self.running {
            self.lines[i].end(Outcome::Gone);
        }
    }

    /// Pipe `i`'s transaction off the bus.
    const fn taken_off(&mut self, i: usize) {
        if self.on_bus as usize == i + 1 {
            self.on_bus = 0;
        }
    }

    /// The pipe of an endpoint, if it has one.
    fn find(&self, address: u8, endpoint: u8) -> Option<usize> {
        self.lines
            .iter()
            .position(|l| l.used && l.address == address && l.endpoint == endpoint)
    }

    /// The pipe of an endpoint, a free one where it has none ([`Line::free`]); none where the frame names no such
    /// endpoint or all are taken.
    fn line(&mut self, p: Pipe) -> Option<usize> {
        let fits = p.endpoint & NUMBER != 0 && (1..=PACKET_MAX as u8).contains(&p.packet);
        let found = self
            .find(p.address, p.endpoint)
            .or_else(|| (CONTROL + 1..PIPES).find(|&i| self.lines[i].free()))
            .filter(|_| fits);
        let Some(i) = found else {
            self.n_refused += 1;
            return None;
        };
        let l = &mut self.lines[i];
        if !l.used || (l.address, l.endpoint) != (p.address, p.endpoint) {
            *l = Line {
                used: true,
                address: p.address,
                endpoint: p.endpoint,
                ..Line::EMPTY
            };
        }
        l.packet = p.packet;
        l.interval = p.interval;
        Some(i)
    }

    /// The bus stops: the requests under way end, the endpoints' toggles are gone.
    fn halt(&mut self) {
        self.running = false;
        self.reset_until = 0;
        self.on_bus = 0;
        for l in &mut self.lines {
            l.data1 = false;
            if l.busy() {
                l.end(Outcome::Gone);
            }
        }
    }

    /// The bus's work due by `now`, with `dev` at the cable's other end.
    pub fn advance(&mut self, now: u64, dev: &mut impl Device) {
        self.look(now, dev);
        if self.on_bus != 0 && now >= self.answer_at {
            let i = usize::from(self.on_bus) - 1;
            self.on_bus = 0;
            let bytes = self.lines[i].transact(dev);
            self.n_transactions += 1;
            self.free_at = self.after(now, transaction_ns(bytes) - transaction_ns(0));
            let l = &mut self.lines[i];
            if l.interval != 0 {
                l.next = now + steps(u64::from(l.interval) * MS, self.step_hz);
            } else if l.gathers() {
                l.next = now + steps(MORE_NS, self.step_hz);
            }
            if i == CONTROL && l.stage == stage::ENDED && l.setup[..2] == SET_ADDRESS {
                self.free_at = self.after(now, ADDRESS_NS);
            }
        }
        for (i, l) in self.lines.iter_mut().enumerate() {
            if l.gathers() && now >= l.next && usize::from(self.on_bus) != i + 1 && !l.ready(dev) {
                l.end(Outcome::Done);
            }
        }
        if self.on_bus == 0
            && self.running
            && now >= self.free_at
            && let Some(i) = self.choose(now, dev)
        {
            self.on_bus = i as u8 + 1;
            self.answer_at = self.after(now, transaction_ns(0));
        }
    }

    /// The device's coming and going, the reset and the idle bus.
    fn look(&mut self, now: u64, dev: &mut impl Device) {
        if dev.connected() != self.present {
            self.present = !self.present;
            self.idle_at = 0;
            self.connected_at = 0;
            if self.present {
                self.connected_at = self.after(now, DEBOUNCE_NS);
                self.idle_at = self.after(now, IDLE_NS);
            } else {
                self.halt();
                self.tell_reset = false;
                self.tell_port |= self.connected;
                self.connected = false;
            }
        }
        if self.connected_at != 0 && now >= self.connected_at {
            self.connected_at = 0;
            self.connected = true;
            self.tell_port = true;
        }
        if self.idle_at != 0 && now >= self.idle_at {
            self.idle_at = 0;
            dev.suspend(true);
        }
        if self.reset_asked {
            self.reset_asked = false;
            if self.connected {
                self.halt();
                self.idle_at = 0;
                dev.reset();
                self.reset_until = self.after(now, RESET_NS);
            } else {
                self.tell_port = true;
            }
        }
        if self.reset_until != 0 && now >= self.reset_until {
            self.reset_until = 0;
            dev.reset_over();
            self.running = true;
            self.free_at = now;
            self.tell_reset = true;
        }
    }

    /// The pipe whose transaction is next: the control pipe, an interrupt one whose time has come, the bulk ones in
    /// turn.
    fn choose(&mut self, now: u64, dev: &impl Device) -> Option<usize> {
        if self.lines[CONTROL].ready(dev) {
            return Some(CONTROL);
        }
        let due = |l: &Line| l.interval != 0 && now >= l.next && l.ready(dev);
        if let Some(i) = self.lines.iter().position(due) {
            return Some(i);
        }
        let first = usize::from(self.turn).max(CONTROL + 1);
        let i = (first..PIPES)
            .chain(CONTROL + 1..first)
            .find(|&i| self.lines[i].interval == 0 && self.lines[i].ready(dev))?;
        self.turn = if i + 1 == PIPES { 1 } else { i as u8 + 1 };
        Some(i)
    }

    /// The next step [`Port::advance`] has work at with `dev` as it is; `u64::MAX` when none.
    pub fn due(&self, dev: &impl Device) -> u64 {
        if self.reset_asked || dev.connected() != self.present {
            return 0;
        }
        let set = |at: u64| if at == 0 { u64::MAX } else { at };
        let mut due = set(self.connected_at).min(set(self.idle_at)).min(set(self.reset_until));
        if self.on_bus != 0 {
            due = due.min(self.answer_at);
        } else if self.running {
            for l in self.lines.iter().filter(|l| l.ready(dev)) {
                due = due.min(if l.interval == 0 {
                    self.free_at
                } else {
                    self.free_at.max(l.next)
                });
            }
        }
        for l in self.lines.iter().filter(|l| l.gathers() && !l.ready(dev)) {
            due = due.min(l.next);
        }
        due
    }

    /// Bytes for the PC into `out`, and how many.
    pub fn collect(&mut self, out: &mut [u8]) -> usize {
        let mut n = 0;
        while n < out.len() {
            if self.told_at == self.told_len && !self.tell() {
                break;
            }
            let left = &self.told[usize::from(self.told_at)..usize::from(self.told_len)];
            let k = left.len().min(out.len() - n);
            out[n..n + k].copy_from_slice(&left[..k]);
            self.told_at += k as u16;
            n += k;
        }
        n
    }

    /// The next report into the frame for the PC, if there is one: what became of the port, then the requests' ends.
    fn tell(&mut self) -> bool {
        let gone = self.tell_port && !self.connected;
        let ended = self.lines.iter().position(|l| l.stage == stage::ENDED);
        // a device that went is told after its requests' ends, one that came before anything of it
        let report = match ended {
            Some(i) if gone || !(self.tell_port || self.tell_reset) => {
                let l = &mut self.lines[i];
                l.stage = stage::NONE;
                let (l, at) = (&self.lines[i], usize::from(self.lines[i].at));
                let from = l.setup[0] & TO_HOST != 0 || l.endpoint & TO_HOST != 0;
                Report::Ended {
                    address: l.address,
                    endpoint: l.endpoint,
                    outcome: Outcome::of(l.outcome).unwrap_or(Outcome::Gone),
                    sent: if from { 0 } else { l.at },
                    data: if from { &l.data[..at] } else { &[] },
                }
            }
            _ if self.tell_port => {
                self.tell_port = false;
                Report::Port {
                    connected: self.connected,
                }
            }
            _ if self.tell_reset => {
                self.tell_reset = false;
                Report::Reset
            }
            _ => return false,
        };
        let (head, data) = report.write();
        let n = head.len() + data.len();
        self.told[..head.len()].copy_from_slice(&head);
        self.told[head.len()..n].copy_from_slice(data);
        self.told_len = n as u16;
        self.told_at = 0;
        true
    }
}
