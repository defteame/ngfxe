// SPDX-License-Identifier: MPL-2.0

//! RFCOMM, serial lines side by side on one L2CAP channel (Bluetooth 1.1, part F:1, with TS 07.10 \[R\]).
//!
//! A frame: the address (which line, and who speaks), the control byte, the length of the information in one byte or
//! two, in a line with credits the credits given, the information, and a check sum (TS 07.10, 5.2.1 and 5.2.1.6). Line 0
//! carries the multiplexer's own commands (§5.4.6).
//!
//! **A line opens** in four steps: the multiplexer itself (SABM on line 0, UA), the line's parameters (PN: the frame's
//! size, credits), the line (SABM, UA) and its signals both ways (MSC), before which no data is sent (part F:1, 5.4,
//! 5.5.3). A line's number is its server's channel with the direction bit of the side that has the server.
//!
//! **Flow.** With credits (part F:1, 6.5) a frame of data costs one, and each side gives more as it takes them; without
//! them, a side stops the other by the signals' FC bit or by FCoff.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// Control bytes, the poll bit aside (07.10 table 2).
mod control {
    pub(super) const SABM: u8 = 0x2F;
    pub(super) const UA: u8 = 0x63;
    pub(super) const DM: u8 = 0x0F;
    pub(super) const DISC: u8 = 0x43;
    pub(super) const UIH: u8 = 0xEF;
    /// The poll or final bit.
    pub(super) const PF: u8 = 0x10;
}

/// The multiplexer's commands, as six bits (TS 07.10, 5.4.6.3).
mod command {
    pub(super) const PN: u8 = 0x20;
    pub(super) const TEST: u8 = 0x08;
    pub(super) const FC_ON: u8 = 0x28;
    pub(super) const FC_OFF: u8 = 0x18;
    pub(super) const MSC: u8 = 0x38;
    pub(super) const RPN: u8 = 0x24;
    pub(super) const RLS: u8 = 0x14;
    pub(super) const NSC: u8 = 0x04;
}

/// The signals of a line that is ready: RTC, RTR and DV (TS 07.10, 5.4.6.3.7).
const SIGNALS: u8 = 0x8D;
/// The signals' bit that stops the other side.
const SIGNAL_STOP: u8 = 0x02;
/// The frame size of a line nobody settled (part F:1, 5.3).
const SIZE_DEFAULT: u16 = 127;
/// The frames this side has room for: it gives as many credits and tops them up.
const WINDOW: u16 = 32;
/// The most credits a PN gives.
const FIRST_CREDITS: u16 = 7;

/// The check sum's step for each bit: x^8 + x^2 + x + 1, turned round (TS 07.10, 5.2.1.6).
fn check(bytes: &[u8]) -> u8 {
    let mut c = 0xFFu8;
    for &b in bytes {
        c ^= b;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xE0 } else { c >> 1 };
        }
    }
    0xFF - c
}

/// Where a line is.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Stage {
    /// To be asked for once the multiplexer is up.
    Wanted,
    /// Its parameters are asked for.
    Settling,
    /// Asked for.
    Asked,
    /// Up, the signals not exchanged yet.
    Up,
    /// Open.
    Open,
    /// The end was asked for.
    Closing,
}

/// A line.
#[derive(Clone, Debug)]
struct Line {
    dlci: u8,
    stage: Stage,
    /// The phone asked for it.
    theirs: bool,
    /// The largest information of a frame, both ways.
    size: u16,
    /// Credits are counted on it.
    credits: bool,
    /// The frames the phone still takes.
    may_send: u16,
    /// The frames the phone may still send.
    given: u16,
    /// The phone has stopped it by its signals.
    stopped: bool,
    /// The phone has said its signals, and has taken ours.
    signals: (bool, bool),
    out: VecDeque<u8>,
}

/// What became of a line.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event {
    /// Open.
    Opened {
        /// The line.
        dlci: u8,
        /// The phone asked for it.
        theirs: bool,
    },
    /// Bytes.
    Data {
        /// The line.
        dlci: u8,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// Closed, or refused.
    Closed {
        /// The line.
        dlci: u8,
        /// The other side had taken it: this is no refusal.
        taken: bool,
    },
}

/// The multiplexer on one L2CAP channel.
#[derive(Clone, Debug)]
pub struct Mux {
    /// This side opened the channel, and speaks first.
    first: bool,
    /// Line 0 is up.
    up: bool,
    /// The largest payload the phone takes on the channel.
    mtu: u16,
    /// The phone has stopped all lines.
    stopped: bool,
    /// The server channels this side has.
    servers: Vec<u8>,
    lines: Vec<Line>,
    out: VecDeque<Vec<u8>>,
    events: VecDeque<Event>,
}

impl Mux {
    /// The multiplexer on a channel that takes `mtu` bytes at the phone; `first`: this side opened it. The phone may ask
    /// for the server channels `servers`.
    #[must_use]
    pub fn new(first: bool, mtu: u16, servers: &[u8]) -> Mux {
        let mut m = Mux {
            first,
            up: false,
            mtu,
            stopped: false,
            servers: servers.to_vec(),
            lines: Vec::new(),
            out: VecDeque::new(),
            events: VecDeque::new(),
        };
        if first {
            m.frame(0, true, control::SABM | control::PF, None, &[]);
        }
        m
    }

    /// The next frame for the channel.
    pub fn next_out(&mut self) -> Option<Vec<u8>> {
        self.out.pop_front()
    }

    /// What happened next.
    pub fn next_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// Whether this side opened the channel.
    #[must_use]
    pub const fn opened_here(&self) -> bool {
        self.first
    }

    /// Whether it has no line.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The bytes of `dlci` that still wait for the phone.
    #[must_use]
    pub fn waiting(&self, dlci: u8) -> usize {
        self.line(dlci).map_or(0, |l| l.out.len())
    }

    /// The server channel a line belongs to.
    #[must_use]
    pub const fn server(dlci: u8) -> u8 {
        dlci >> 1
    }

    fn line(&self, dlci: u8) -> Option<&Line> {
        self.lines.iter().find(|l| l.dlci == dlci)
    }

    fn line_mut(&mut self, dlci: u8) -> Option<&mut Line> {
        self.lines.iter_mut().find(|l| l.dlci == dlci)
    }

    /// The largest information a frame on the channel can carry: the channel's payload less the longest head and the
    /// check sum.
    fn size(&self) -> u16 {
        self.mtu.min(super::l2cap::MTU_IN).saturating_sub(6).max(SIZE_DEFAULT)
    }

    /// A frame. `command`: a command of this side's, else the answer to one of the phone's.
    fn frame(&mut self, dlci: u8, command: bool, control: u8, credits: Option<u8>, info: &[u8]) {
        // who opened the channel says 1 in commands and hears 1 in answers (part F:1, 5.1.3)
        let cr = u8::from(command == self.first);
        let mut f = vec![dlci << 2 | cr << 1 | 1, control];
        let n = info.len();
        if n < 0x80 {
            f.push((n as u8) << 1 | 1);
        } else {
            f.extend_from_slice(&[(n as u8) << 1, (n >> 7) as u8]);
        }
        let covered = if control & !control::PF == control::UIH {
            2
        } else {
            f.len()
        };
        let sum = check(&f[..covered]);
        f.extend(credits);
        f.extend_from_slice(info);
        f.push(sum);
        self.out.push_back(f);
    }

    /// A command of the multiplexer's, or the answer to one.
    fn tell(&mut self, kind: u8, command: bool, value: &[u8]) {
        let mut b = vec![kind << 2 | u8::from(command) << 1 | 1, (value.len() as u8) << 1 | 1];
        b.extend_from_slice(value);
        self.frame(0, true, control::UIH, None, &b);
    }

    /// The parameters of the line at `dlci`, asked or answered.
    fn tell_parameters(&mut self, dlci: u8, command: bool, credits: bool, size: u16) {
        let flow = match (credits, command) {
            (false, _) => 0,
            (true, true) => 0xF0,
            (true, false) => 0xE0,
        };
        let [l, h] = size.to_le_bytes();
        let k = if credits { FIRST_CREDITS as u8 } else { 0 };
        self.tell(command::PN, command, &[dlci, flow, 7, 0, l, h, 0, k]);
    }

    /// Asks for a line to the phone's server `channel`: its number.
    pub fn open(&mut self, channel: u8) -> u8 {
        // the server's side has the direction bit 1 when it opened the channel (part F:1, 5.4)
        let dlci = channel << 1 | u8::from(!self.first);
        if self.line(dlci).is_none() {
            self.lines.push(Line {
                dlci,
                stage: Stage::Wanted,
                theirs: false,
                size: self.size(),
                credits: false,
                may_send: 0,
                given: 0,
                stopped: false,
                signals: (false, false),
                out: VecDeque::new(),
            });
            if self.up {
                self.want();
            }
        }
        dlci
    }

    /// The lines that waited for the multiplexer are asked for.
    fn want(&mut self) {
        for i in 0..self.lines.len() {
            let l = &mut self.lines[i];
            if l.stage == Stage::Wanted {
                l.stage = Stage::Settling;
                let (dlci, size) = (l.dlci, l.size);
                self.tell_parameters(dlci, true, true, size);
            }
        }
    }

    /// Bytes for the line `dlci`.
    pub fn send(&mut self, dlci: u8, bytes: &[u8]) {
        if let Some(l) = self.line_mut(dlci) {
            l.out.extend(bytes);
            self.push(dlci);
        }
    }

    /// Ends the line `dlci`.
    pub fn close(&mut self, dlci: u8) {
        match self.line_mut(dlci) {
            Some(l) if matches!(l.stage, Stage::Asked | Stage::Up | Stage::Open) => {
                l.stage = Stage::Closing;
                self.frame(dlci, true, control::DISC | control::PF, None, &[]);
            }
            Some(l) if l.stage != Stage::Closing => self.gone(dlci),
            _ => {}
        }
    }

    /// The line `dlci` is no more.
    fn gone(&mut self, dlci: u8) {
        if let Some(i) = self.lines.iter().position(|l| l.dlci == dlci) {
            let stage = self.lines.remove(i).stage;
            let taken = matches!(stage, Stage::Up | Stage::Open | Stage::Closing);
            self.events.push_back(Event::Closed { dlci, taken });
        }
    }

    /// Every line is no more, and the multiplexer: the channel has closed.
    pub fn end(&mut self) {
        self.up = false;
        while let Some(l) = self.lines.first() {
            let dlci = l.dlci;
            self.gone(dlci);
        }
    }

    /// The frames the phone has room for on the line `dlci`.
    fn push(&mut self, dlci: u8) {
        loop {
            let stopped = self.stopped;
            let Some(l) = self.line_mut(dlci) else { return };
            if l.stage != Stage::Open || l.out.is_empty() || (l.credits && l.may_send == 0) {
                return;
            }
            if !l.credits && (stopped || l.stopped) {
                return;
            }
            let n = l.out.len().min(usize::from(l.size));
            let part: Vec<u8> = l.out.drain(..n).collect();
            if l.credits {
                l.may_send -= 1;
            }
            self.frame(dlci, true, control::UIH, None, &part);
        }
    }

    /// More credits for the phone once it has used half of them.
    fn give(&mut self, dlci: u8) {
        if let Some(l) = self.line_mut(dlci)
            && l.credits
            && l.given <= WINDOW / 2
        {
            let more = WINDOW - l.given;
            l.given = WINDOW;
            self.frame(dlci, true, control::UIH | control::PF, Some(more as u8), &[]);
        }
    }

    /// The line is up: its signals, and more credits.
    fn line_up(&mut self, dlci: u8) {
        if let Some(l) = self.line_mut(dlci) {
            l.stage = Stage::Up;
            self.tell(command::MSC, true, &[dlci << 2 | 3, SIGNALS]);
        }
    }

    /// The line is open once the signals have gone both ways.
    fn signalled(&mut self, dlci: u8) {
        if let Some(l) = self.line_mut(dlci)
            && l.stage == Stage::Up
            && l.signals == (true, true)
        {
            l.stage = Stage::Open;
            let theirs = l.theirs;
            self.events.push_back(Event::Opened { dlci, theirs });
            self.give(dlci);
            self.push(dlci);
        }
    }

    /// A frame from the channel. One that is cut or whose check sum is wrong is passed over.
    pub fn hears(&mut self, f: &[u8]) {
        let [address, control, l0, ..] = *f else { return };
        let (n, head) = if l0 & 1 != 0 {
            (usize::from(l0 >> 1), 3)
        } else {
            let Some(&l1) = f.get(3) else { return };
            (usize::from(l0 >> 1) | usize::from(l1) << 7, 4)
        };
        let dlci = address >> 2;
        let kind = control & !control::PF;
        let uih = kind == control::UIH;
        let credits = uih && control & control::PF != 0 && dlci != 0 && self.line(dlci).is_some_and(|l| l.credits);
        let at = head + usize::from(credits);
        let (Some(info), Some(&sum)) = (f.get(at..at + n), f.get(at + n)) else {
            return;
        };
        if check(&f[..if uih { 2 } else { head }]) != sum {
            return;
        }
        match kind {
            control::SABM => self.asked(dlci),
            control::UA => self.taken(dlci),
            control::DM => {
                if dlci == 0 {
                    self.end();
                } else {
                    self.gone(dlci);
                }
            }
            control::DISC => {
                self.frame(dlci, false, control::UA | control::PF, None, &[]);
                if dlci == 0 {
                    self.end();
                } else {
                    self.gone(dlci);
                }
            }
            control::UIH if dlci == 0 => self.commands(info),
            control::UIH => {
                if credits && let Some(l) = self.line_mut(dlci) {
                    l.may_send = l.may_send.saturating_add(u16::from(f[head]));
                }
                if !info.is_empty() && self.line(dlci).is_some_and(|l| l.stage != Stage::Closing) {
                    self.events.push_back(Event::Data {
                        dlci,
                        bytes: info.to_vec(),
                    });
                    if let Some(l) = self.line_mut(dlci) {
                        l.given = l.given.saturating_sub(1);
                    }
                    self.give(dlci);
                }
                self.push(dlci);
            }
            _ => {}
        }
    }

    /// The phone asks for the multiplexer (`dlci` 0) or for a line.
    fn asked(&mut self, dlci: u8) {
        if dlci == 0 {
            self.up = true;
            self.frame(0, false, control::UA | control::PF, None, &[]);
            self.want();
            return;
        }
        // its number carries this side's direction bit: 1 for who opened the channel
        if !self.servers.contains(&Mux::server(dlci)) || dlci & 1 != u8::from(self.first) {
            self.lines.retain(|l| l.dlci != dlci);
            self.frame(dlci, false, control::DM | control::PF, None, &[]);
            return;
        }
        self.theirs(dlci);
        self.frame(dlci, false, control::UA | control::PF, None, &[]);
        self.line_up(dlci);
    }

    /// The line `dlci` the phone speaks of, made when it is new.
    fn theirs(&mut self, dlci: u8) -> &mut Line {
        let i = match self.lines.iter().position(|l| l.dlci == dlci) {
            Some(i) => i,
            None => {
                self.lines.push(Line {
                    dlci,
                    stage: Stage::Settling,
                    theirs: true,
                    size: SIZE_DEFAULT,
                    credits: false,
                    may_send: 0,
                    given: 0,
                    stopped: false,
                    signals: (false, false),
                    out: VecDeque::new(),
                });
                self.lines.len() - 1
            }
        };
        &mut self.lines[i]
    }

    /// The phone has taken what was asked of it.
    fn taken(&mut self, dlci: u8) {
        if dlci == 0 {
            self.up = true;
            self.want();
            return;
        }
        match self.line(dlci).map(|l| l.stage) {
            Some(Stage::Asked) => self.line_up(dlci),
            Some(Stage::Closing) => self.gone(dlci),
            _ => {}
        }
    }

    /// The multiplexer's commands in one frame.
    fn commands(&mut self, mut b: &[u8]) {
        while let Some(&[kind, l0]) = b.first_chunk::<2>() {
            let (n, head) = match (l0 & 1, b.get(2)) {
                (1, _) => (usize::from(l0 >> 1), 2),
                (_, Some(&l1)) => (usize::from(l0 >> 1) | usize::from(l1) << 7, 3),
                _ => return,
            };
            let Some(v) = b.get(head..head + n) else { return };
            self.told(kind >> 2, kind & 2 != 0, kind, v);
            b = &b[head + n..];
        }
    }

    /// One command of the phone's, or its answer to one.
    fn told(&mut self, kind: u8, command: bool, byte: u8, v: &[u8]) {
        match (kind, command) {
            (command::PN, _) => {
                let [dlci, flow, _, _, l, h, _, k] = *v else { return };
                let credits = flow >> 4 == if command { 0xF } else { 0xE };
                let size = u16::from_le_bytes([l, h]).min(self.size()).max(1);
                if command {
                    let line = self.theirs(dlci);
                    (line.credits, line.size) = (credits, size);
                    line.may_send = u16::from(k);
                    line.given = FIRST_CREDITS;
                    self.tell_parameters(dlci, false, credits, size);
                } else if let Some(line) = self.line_mut(dlci).filter(|l| l.stage == Stage::Settling) {
                    (line.credits, line.size, line.stage) = (credits, size, Stage::Asked);
                    line.may_send = u16::from(k);
                    line.given = FIRST_CREDITS;
                    self.frame(dlci, true, control::SABM | control::PF, None, &[]);
                }
            }
            (command::MSC, _) => {
                let [address, signals, ..] = *v else { return };
                let dlci = address >> 2;
                if command {
                    self.tell(command::MSC, false, v);
                }
                if let Some(l) = self.line_mut(dlci) {
                    if command {
                        l.signals.0 = true;
                        l.stopped = signals & SIGNAL_STOP != 0;
                    } else {
                        l.signals.1 = true;
                    }
                    self.signalled(dlci);
                    self.push(dlci);
                }
            }
            (command::FC_ON | command::FC_OFF, true) => {
                self.stopped = kind == command::FC_OFF;
                self.tell(kind, false, &[]);
                for i in 0..self.lines.len() {
                    let dlci = self.lines[i].dlci;
                    self.push(dlci);
                }
            }
            (command::TEST | command::RLS, true) => self.tell(kind, false, v),
            (command::RPN, true) => {
                // asked for the line's settings, or told them: 9,600 8N1 for a question, else as they came
                let v = match *v {
                    [address] => vec![address, 3, 3, 0, 0x11, 0x13, 0x7F, 0x3F],
                    _ => v.to_vec(),
                };
                self.tell(kind, false, &v);
            }
            (_, false) => {}
            _ => self.tell(command::NSC, false, &[byte]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cross(a: &mut Mux, b: &mut Mux) -> usize {
        let mut n = 0;
        loop {
            let (x, y) = (a.next_out(), b.next_out());
            if x.is_none() && y.is_none() {
                return n;
            }
            if let Some(f) = x {
                n += 1;
                b.hears(&f);
            }
            if let Some(f) = y {
                n += 1;
                a.hears(&f);
            }
        }
    }

    fn events(m: &mut Mux) -> Vec<Event> {
        core::iter::from_fn(|| m.next_event()).collect()
    }

    fn data(m: &mut Mux) -> Vec<u8> {
        events(m)
            .into_iter()
            .flat_map(|e| match e {
                Event::Data { bytes, .. } => bytes,
                e => panic!("{e:?}"),
            })
            .collect()
    }

    /// The check sums of known frames: SABM and UA on line 0, and data (07.10's own way of counting).
    #[test]
    fn the_first_frames() {
        let mut m = Mux::new(true, 1691, &[]);
        assert_eq!(m.next_out().unwrap(), [0x03, 0x3F, 0x01, 0x1C]);
        m.open(12);
        assert!(m.next_out().is_none(), "not before the multiplexer is up");
        m.hears(&[0x03, 0x73, 0x01, 0xD7]);
        // PN: line 24, credits asked, 1,685 bytes a frame, seven credits
        let pn = m.next_out().unwrap();
        assert_eq!(
            pn[..pn.len() - 1],
            [0x03, 0xEF, 0x15, 0x83, 0x11, 24, 0xF0, 7, 0, 0x95, 6, 0, 7]
        );
        assert_eq!(pn[pn.len() - 1], 0x70);
    }

    #[test]
    fn a_line_each_way_with_its_data() {
        for (first, dlci) in [(true, 18), (false, 19)] {
            let (mut a, mut b) = (Mux::new(first, 1000, &[5]), Mux::new(!first, 700, &[9]));
            assert_eq!(a.open(9), dlci);
            cross(&mut a, &mut b);
            assert_eq!(events(&mut a), [Event::Opened { dlci, theirs: false }]);
            assert_eq!(events(&mut b), [Event::Opened { dlci, theirs: true }]);
            // much more than the credits: they come back as the frames are taken
            let big: Vec<u8> = (0..100_000u32).map(|x| (x / 3) as u8).collect();
            a.send(dlci, &big);
            assert!(a.waiting(dlci) > 0);
            b.send(dlci, b"hello");
            cross(&mut a, &mut b);
            assert_eq!(a.waiting(dlci), 0);
            assert_eq!(data(&mut b), big);
            assert_eq!(data(&mut a), b"hello");
            // the other side's server on the same multiplexer
            let back = b.open(5);
            assert_eq!(back, 10 | u8::from(first));
            cross(&mut a, &mut b);
            assert_eq!(
                events(&mut a),
                [Event::Opened {
                    dlci: back,
                    theirs: true
                }]
            );
            events(&mut b);
            a.close(dlci);
            cross(&mut a, &mut b);
            assert_eq!(events(&mut a), [Event::Closed { dlci, taken: true }]);
            assert_eq!(events(&mut b), [Event::Closed { dlci, taken: true }]);
            assert!(!a.is_empty());
            a.end();
            assert!(a.is_empty());
        }
    }

    #[test]
    fn a_server_that_is_not_there() {
        let (mut a, mut b) = (Mux::new(true, 1000, &[]), Mux::new(false, 1000, &[9]));
        let dlci = a.open(10);
        cross(&mut a, &mut b);
        assert_eq!(events(&mut a), [Event::Closed { dlci, taken: false }]);
        assert!(events(&mut b).is_empty() && b.is_empty());
    }

    /// A phone without credits, which stops the line by its signals and then all lines.
    #[test]
    fn a_line_let_go_before_its_signals_was_taken() {
        let (mut a, mut b) = (Mux::new(true, 1000, &[]), Mux::new(false, 1000, &[9]));
        let dlci = a.open(9);
        // up to the other side's yes, and then its end
        while b.line(dlci).is_none_or(|l| l.stage != Stage::Up) {
            a.next_out().into_iter().for_each(|f| b.hears(&f));
            while let Some(f) = b.next_out() {
                a.hears(&f);
            }
        }
        b.close(dlci);
        cross(&mut a, &mut b);
        assert_eq!(events(&mut a), [Event::Closed { dlci, taken: true }]);
    }

    #[test]
    fn without_credits_the_signals_stop_a_line() {
        let mut a = Mux::new(true, 1000, &[]);
        let mut phone = Mux::new(false, 1000, &[1]);
        let dlci = a.open(1);
        a.hears(&[0x03, 0x73, 0x01, 0xD7]);
        while a.next_out().is_some() {}
        // its answer to PN: no credits, 100 bytes
        phone.tell(command::PN, false, &[dlci, 0, 0, 0, 100, 0, 0, 0]);
        phone.out.pop_front().map(|f| a.hears(&f)).unwrap();
        assert_eq!(a.next_out().unwrap()[1], 0x3F, "the line is asked for");
        phone.frame(dlci, false, control::UA | control::PF, None, &[]);
        phone.tell(command::MSC, true, &[dlci << 2 | 3, SIGNALS]);
        phone.tell(command::MSC, false, &[dlci << 2 | 3, SIGNALS]);
        while let Some(f) = phone.out.pop_front() {
            a.hears(&f);
        }
        assert_eq!(events(&mut a), [Event::Opened { dlci, theirs: false }]);
        while a.next_out().is_some() {}
        for (stop, go) in [
            (
                (command::MSC, vec![dlci << 2 | 3, SIGNALS | SIGNAL_STOP]),
                (command::MSC, vec![dlci << 2 | 3, SIGNALS]),
            ),
            ((command::FC_OFF, vec![]), (command::FC_ON, vec![])),
        ] {
            phone.tell(stop.0, true, &stop.1);
            a.hears(&phone.out.pop_front().unwrap());
            a.next_out().unwrap();
            a.send(dlci, &[5; 150]);
            assert!(a.next_out().is_none(), "stopped");
            phone.tell(go.0, true, &go.1);
            a.hears(&phone.out.pop_front().unwrap());
            a.next_out().unwrap();
            assert_eq!(a.next_out().unwrap().len(), 3 + 100 + 1);
            assert_eq!(a.next_out().unwrap().len(), 3 + 50 + 1);
        }
    }

    #[test]
    fn what_is_cut_or_wrong_is_passed_over() {
        let mut m = Mux::new(false, 1000, &[1]);
        for f in [
            &[][..],
            &[3],
            &[3, 0x3F, 1],
            &[3, 0x3F, 1, 0],
            &[3, 0xEF, 9, 0x83, 0x11, 1, 2, 0x70],
            &[9, 0xEF, 0],
        ] {
            m.hears(f);
        }
        assert!(m.next_out().is_none());
        m.hears(&[3, 0x3F, 1, 0x1C]);
        assert_eq!(m.next_out().unwrap(), [0x03, 0x73, 0x01, 0xD7]);
    }
}
