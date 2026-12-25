// SPDX-License-Identifier: MPL-2.0

//! The Point-to-Point Protocol (RFC 1661) at a PC's end of a byte line, for a phone that calls: the frames
//! ([`frame`]), the link's negotiation (LCP), the addresses' (IPCP, RFC 1332, with the name server of RFC 1877), and
//! IPv4 packets both ways.
//!
//! [`Ppp`] is a state machine without a line or a clock: bytes heard go in with the time ([`Ppp::input`]), bytes to
//! send ([`Ppp::output`]) and [`Event`]s come out, and [`Ppp::next_due`] says when to call [`Ppp::advance`].
//!
//! **What this end asks and allows** (\[S\] where the RFCs leave it open):
//!
//! - It asks the phone for no name and password. A phone that sends them unasked (PAP, RFC 1334) is told they are
//!   right; what it sent is neither looked at nor kept.
//! - It hands the phone its address and is its name server, whatever address the phone asks for.
//! - It takes no header or data compression: the option is rejected, and the protocols of compression and encryption
//!   are answered as unknown (Protocol-Reject).
//! - A phone that negotiates again brings the link down and up ([`Event::Down`], then [`Event::Up`]).

pub mod frame;

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use frame::{Style, Unwrap, wrap};
use ngfxe_bytes::hex::HexSpaced;

/// IPv4's protocol number on the line.
const IPV4: u16 = 0x0021;
/// IPCP's.
const IPCP: u16 = 0x8021;
/// LCP's.
const LCP: u16 = 0xC021;
/// PAP's (RFC 1334).
const PAP: u16 = 0xC023;

// the codes LCP and IPCP share (RFC 1661 §5)
const REQUEST: u8 = 1;
const ACK: u8 = 2;
const NAK: u8 = 3;
const REJECT: u8 = 4;
const TERMINATE: u8 = 5;
const TERMINATE_ACK: u8 = 6;
const CODE_REJECT: u8 = 7;
// LCP's own
const PROTOCOL_REJECT: u8 = 8;
const ECHO: u8 = 9;
const ECHO_REPLY: u8 = 10;
const DISCARD: u8 = 11;

// LCP's options (RFC 1661 §6, RFC 1662 §7.1)
const MRU: u8 = 1;
const ACCM: u8 = 2;
const MAGIC: u8 = 5;
const SHORT_PROTOCOL: u8 = 7;
const SHORT_HEADER: u8 = 8;
// IPCP's (RFC 1332 §3, RFC 1877 §1)
const ADDRESS: u8 = 3;
const NAME_SERVER: u8 = 129;
const NAME_SERVER_2: u8 = 131;

/// The information field both ends take unless they say otherwise (RFC 1661 §6.1).
pub const MRU_DEFAULT: usize = 1_500;
/// The shortest the phone may ask for \[S\].
const MRU_MIN: usize = 128;
/// How long an unanswered request waits before it goes again (RFC 1661 §4.6: 3 s).
const RESTART: Duration = Duration::from_secs(3);
/// Requests before the phone is given up (RFC 1661 §4.6: 10).
const TRIES: u8 = 10;
/// Options corrected before they are refused outright, so that the two ends come to an end (RFC 1661 §4.6: 5).
const CORRECTIONS: u8 = 5;

/// The addresses of the link.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// This end's address, also the name server's.
    pub ours: [u8; 4],
    /// The address handed to the phone.
    pub theirs: [u8; 4],
    /// The number that tells this end's packets from its own come back (RFC 1661 §6.4); not 0.
    pub magic: u32,
}

/// What came of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Packets can go both ways.
    Up,
    /// An IPv4 packet from the phone.
    Packet(Vec<u8>),
    /// No packet can go any more, and why.
    Down(&'static str),
}

/// How far one negotiation is (RFC 1661 §4.2).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
enum State {
    /// Not begun, or given up.
    #[default]
    Stopped,
    /// Our request is out.
    Asked,
    /// … and the phone agreed to it.
    TheyAgreed,
    /// … and we agreed to the phone's.
    WeAgreed,
    /// Both agreed.
    Open,
}

/// One negotiation.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Control {
    state: State,
    /// The identifier of our latest request.
    id: u8,
    /// Requests sent without an answer.
    tries: u8,
    /// When the request goes again.
    due: Option<Duration>,
    /// Options of the phone's corrected so far.
    corrections: u8,
}

/// Which negotiation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Layer {
    Link,
    Address,
}

impl Layer {
    const fn protocol(self) -> u16 {
        match self {
            Layer::Link => LCP,
            Layer::Address => IPCP,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Layer::Link => "link",
            Layer::Address => "address",
        }
    }
}

/// What we ask of the link, each until the phone rejects it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Wish {
    accm: Option<u32>,
    magic: bool,
    short_protocol: bool,
    short_header: bool,
    address: bool,
}

/// The PC's end of a PPP link.
#[derive(Clone, Debug)]
pub struct Ppp {
    config: Config,
    now: Duration,
    unwrap: Unwrap,
    out: Vec<u8>,
    events: VecDeque<Event>,
    notes: Vec<String>,
    link: Control,
    address: Control,
    wish: Wish,
    /// What the phone asked of our frames; ours follow it once the link is open.
    style: Style,
    mru: usize,
    /// The identifier of our packets that need no answer.
    id: u8,
}

/// One option as it stands in a request: its type and value.
type Item<'a> = (u8, &'a [u8]);

/// A request's options; `None` when they don't add up.
fn options(mut b: &[u8]) -> Option<Vec<Item<'_>>> {
    let mut out = Vec::new();
    while let [kind, len, ..] = *b {
        let len = usize::from(len);
        if len < 2 {
            return None;
        }
        out.push((kind, b.get(2..len)?));
        b = b.get(len..)?;
    }
    b.is_empty().then_some(out)
}

/// Appends an option.
fn option(out: &mut Vec<u8>, kind: u8, value: &[u8]) {
    out.extend_from_slice(&[kind, value.len() as u8 + 2]);
    out.extend_from_slice(value);
}

/// What we say to one option of the phone's.
enum Verdict {
    Fine,
    /// This value instead.
    Rather(Vec<u8>),
    /// Not at all.
    Never,
}

impl Ppp {
    /// This end of a line that is open now; its first request is ready to go.
    #[must_use]
    pub fn new(config: Config, now: Duration) -> Ppp {
        let mut p = Ppp {
            config,
            now,
            unwrap: Unwrap::default(),
            out: Vec::new(),
            events: VecDeque::new(),
            notes: Vec::new(),
            link: Control::default(),
            address: Control::default(),
            wish: Wish {
                accm: Some(0),
                magic: true,
                short_protocol: true,
                short_header: true,
                address: true,
            },
            style: Style::PLAIN,
            mru: MRU_DEFAULT,
            id: 0,
        };
        p.begin(Layer::Link);
        p
    }

    // --- the caller's side ------------------------------------------------------------------------------------------

    /// Bytes the phone sent, heard at `now`.
    pub fn input(&mut self, now: Duration, bytes: &[u8]) {
        self.now = now;
        for (protocol, information) in self.unwrap.feed(bytes) {
            self.frame(protocol, &information);
        }
    }

    /// Runs what is due at `now`.
    pub fn advance(&mut self, now: Duration) {
        self.now = now;
        for layer in [Layer::Link, Layer::Address] {
            let c = self.control(layer);
            if c.due.is_none_or(|t| now < t) {
                continue;
            }
            if c.tries < TRIES {
                self.ask(layer);
                continue;
            }
            self.stop();
            self.down("the phone does not answer the PPP negotiation");
        }
    }

    /// When [`Ppp::advance`] has something to do.
    #[must_use]
    pub fn next_due(&self) -> Option<Duration> {
        [self.link.due, self.address.due].into_iter().flatten().min()
    }

    /// Bytes to send since the last call.
    #[must_use]
    pub fn output(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.out)
    }

    /// The next thing that happened.
    pub fn event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// What was negotiated, a line each, since the last call.
    #[must_use]
    pub fn notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// Whether packets can go.
    #[must_use]
    pub fn up(&self) -> bool {
        self.link.state == State::Open && self.address.state == State::Open
    }

    /// The longest packet the phone takes.
    #[must_use]
    pub fn mru(&self) -> usize {
        self.mru
    }

    /// Frames of the phone's that were damaged.
    #[must_use]
    pub fn damaged(&self) -> u32 {
        self.unwrap.bad
    }

    /// Sends the phone an IPv4 packet; nothing while the link is not up.
    pub fn packet(&mut self, p: &[u8]) {
        if self.up() {
            wrap(&mut self.out, IPV4, p, self.style);
        }
    }

    /// Ends the link: tells the phone, and is down.
    pub fn close(&mut self) {
        if self.link.state != State::Stopped {
            let id = self.next_id();
            self.send(Layer::Link, TERMINATE, id, &[]);
            self.stop();
        }
    }

    // --- sending ----------------------------------------------------------------------------------------------------

    fn next_id(&mut self) -> u8 {
        self.id = self.id.wrapping_add(1);
        self.id
    }

    fn control(&mut self, layer: Layer) -> &mut Control {
        match layer {
            Layer::Link => &mut self.link,
            Layer::Address => &mut self.address,
        }
    }

    /// A packet of `layer`'s negotiation. The link's own go as if nothing were agreed (RFC 1661 §6.6, RFC 1662 §7).
    fn send(&mut self, layer: Layer, code: u8, id: u8, body: &[u8]) {
        let mut p = vec![code, id];
        p.extend_from_slice(&(body.len() as u16 + 4).to_be_bytes());
        p.extend_from_slice(body);
        let style = match layer {
            Layer::Link => Style::PLAIN,
            Layer::Address => self.style,
        };
        wrap(&mut self.out, layer.protocol(), &p, style);
    }

    /// Our request of `layer`, new or again.
    fn ask(&mut self, layer: Layer) {
        let w = self.wish;
        let mut body = Vec::new();
        match layer {
            Layer::Link => {
                if let Some(map) = w.accm {
                    option(&mut body, ACCM, &map.to_be_bytes());
                }
                if w.magic {
                    option(&mut body, MAGIC, &self.config.magic.to_be_bytes());
                }
                if w.short_protocol {
                    option(&mut body, SHORT_PROTOCOL, &[]);
                }
                if w.short_header {
                    option(&mut body, SHORT_HEADER, &[]);
                }
            }
            Layer::Address => {
                if w.address {
                    option(&mut body, ADDRESS, &self.config.ours);
                }
            }
        }
        let due = self.now + RESTART;
        let id = self.next_id();
        let c = self.control(layer);
        c.id = id;
        c.tries += 1;
        c.due = Some(due);
        self.send(layer, REQUEST, id, &body);
    }

    /// Starts a negotiation from nothing.
    fn begin(&mut self, layer: Layer) {
        *self.control(layer) = Control {
            state: State::Asked,
            ..Control::default()
        };
        self.ask(layer);
    }

    fn stop(&mut self) {
        self.link = Control::default();
        self.address = Control::default();
        self.style = Style::PLAIN;
    }

    fn down(&mut self, why: &'static str) {
        self.events.push_back(Event::Down(why));
    }

    // --- the negotiations -------------------------------------------------------------------------------------------

    fn frame(&mut self, protocol: u16, b: &[u8]) {
        match protocol {
            LCP => self.packet_of(Layer::Link, b),
            // before the link is agreed, nothing else is taken (RFC 1661 §3.4)
            _ if self.link.state != State::Open => {}
            IPCP => self.packet_of(Layer::Address, b),
            IPV4 if self.up() => self.events.push_back(Event::Packet(b.to_vec())),
            IPV4 => {}
            PAP => self.name_and_password(b),
            _ => {
                self.notes
                    .push(format!("PPP: protocol {protocol:#06x} is not spoken here"));
                let mut body = protocol.to_be_bytes().to_vec();
                body.extend_from_slice(b.get(..b.len().min(self.mru.saturating_sub(6))).unwrap_or(b));
                let id = self.next_id();
                self.send(Layer::Link, PROTOCOL_REJECT, id, &body);
            }
        }
    }

    /// A name and a password sent unasked: right, whatever they are (RFC 1334 §2.2.2). Only the identifier is read.
    fn name_and_password(&mut self, b: &[u8]) {
        if let [REQUEST, id, ..] = *b {
            self.notes.push(String::from(
                "PPP: the phone gave a name and a password unasked; accepted, not kept",
            ));
            // an acknowledgement with an empty message
            wrap(&mut self.out, PAP, &[ACK, id, 0, 5, 0], self.style);
        }
    }

    /// A packet of a negotiation.
    fn packet_of(&mut self, layer: Layer, p: &[u8]) {
        let [code, id, hi, lo, ..] = *p else { return };
        let len = usize::from(u16::from_be_bytes([hi, lo]));
        let Some(body) = p.get(4..len) else { return };
        match (code, layer) {
            (REQUEST, _) => self.requested(layer, id, body),
            (ACK, _) => self.agreed(layer, id),
            (NAK | REJECT, _) => self.declined(layer, id, code == REJECT, body),
            (TERMINATE, _) => {
                self.send(layer, TERMINATE_ACK, id, &[]);
                if self.link.state != State::Stopped {
                    self.stop();
                    self.down("the phone ended the PPP link");
                }
            }
            (TERMINATE_ACK, _) => {}
            (CODE_REJECT, _) => self.notes.push(format!(
                "PPP: the phone does not know a packet of the {} negotiation",
                layer.name()
            )),
            (PROTOCOL_REJECT, Layer::Link) => {
                if let Some(&[IPCP_HI, IPCP_LO]) = body.first_chunk::<2>() {
                    self.stop();
                    self.down("the phone speaks no IPv4 over PPP");
                }
            }
            (ECHO, Layer::Link) => {
                if self.link.state == State::Open {
                    let mut answer = self.config.magic.to_be_bytes().to_vec();
                    answer.extend_from_slice(body.get(4..).unwrap_or(&[]));
                    self.send(layer, ECHO_REPLY, id, &answer);
                }
            }
            (ECHO_REPLY | DISCARD, Layer::Link) => {}
            _ => self.send(layer, CODE_REJECT, id, p.get(..len).unwrap_or(p)),
        }
    }

    /// The phone's request: agreed to, corrected or refused (RFC 1661 §4.4, "RCR").
    fn requested(&mut self, layer: Layer, id: u8, body: &[u8]) {
        let Some(asked) = options(body) else { return };
        if layer == Layer::Link && self.control(layer).state == State::Stopped {
            self.begin(layer); // given up, and the phone calls after all
        }
        if self.control(layer).state == State::Open {
            // it begins anew
            self.notes
                .push(format!("PPP: the phone negotiates the {} again", layer.name()));
            self.address = Control::default();
            self.down("the phone began the PPP link anew");
            self.begin(layer);
        }
        let (mut never, mut rather) = (Vec::new(), Vec::new());
        let patient = self.control(layer).corrections < CORRECTIONS;
        for &(kind, value) in &asked {
            let v = match layer {
                Layer::Link => self.link_option(kind, value),
                Layer::Address => self.address_option(kind, value),
            };
            match v {
                Verdict::Fine => {}
                Verdict::Rather(v) if patient => option(&mut rather, kind, &v),
                Verdict::Rather(_) | Verdict::Never => option(&mut never, kind, value),
            }
        }
        let line = asked
            .iter()
            .map(|(k, v)| format!(" {k}={}", HexSpaced(v)))
            .collect::<String>();
        let (code, answer) = if !never.is_empty() {
            (REJECT, &never[..])
        } else if !rather.is_empty() {
            self.control(layer).corrections += 1;
            (NAK, &rather[..])
        } else {
            (ACK, body)
        };
        self.notes.push(format!(
            "PPP: the phone asks of the {}:{line}: {}",
            layer.name(),
            match code {
                ACK => String::from("agreed"),
                NAK => format!("rather {}", HexSpaced(answer)),
                _ => format!("not {}", HexSpaced(answer)),
            }
        ));
        self.send(layer, code, id, answer);
        let c = self.control(layer);
        c.state = match (c.state, code == ACK) {
            (State::TheyAgreed, true) => State::Open,
            (State::Asked | State::WeAgreed, true) => State::WeAgreed,
            (State::WeAgreed, false) => State::Asked,
            (s, _) => s,
        };
        if code == ACK && layer == Layer::Link {
            self.adopt(&asked);
        }
        self.opened(layer);
    }

    /// Takes over what the phone asked of our frames.
    fn adopt(&mut self, asked: &[Item<'_>]) {
        self.style = Style::PLAIN;
        self.mru = MRU_DEFAULT;
        for &(kind, value) in asked {
            match (kind, value) {
                (MRU, &[hi, lo]) => self.mru = usize::from(u16::from_be_bytes([hi, lo])).min(MRU_DEFAULT),
                (ACCM, &[a, b, c, d]) => self.style.accm = u32::from_be_bytes([a, b, c, d]),
                (SHORT_PROTOCOL, _) => self.style.short_protocol = true,
                (SHORT_HEADER, _) => self.style.short_header = true,
                _ => {}
            }
        }
    }

    fn link_option(&self, kind: u8, value: &[u8]) -> Verdict {
        match (kind, value) {
            (MRU, &[hi, lo]) if usize::from(u16::from_be_bytes([hi, lo])) < MRU_MIN => {
                Verdict::Rather((MRU_DEFAULT as u16).to_be_bytes().to_vec())
            }
            // its own number back: the line returns what is sent (RFC 1661 §6.4)
            (MAGIC, v) if *v == self.config.magic.to_be_bytes() => {
                Verdict::Rather((!self.config.magic).to_be_bytes().to_vec())
            }
            (MRU, [_, _]) | (ACCM | MAGIC, [_, _, _, _]) | (SHORT_PROTOCOL | SHORT_HEADER, []) => Verdict::Fine,
            _ => Verdict::Never,
        }
    }

    fn address_option(&self, kind: u8, value: &[u8]) -> Verdict {
        let want = match kind {
            ADDRESS => self.config.theirs,
            NAME_SERVER | NAME_SERVER_2 => self.config.ours,
            _ => return Verdict::Never,
        };
        if value == want {
            Verdict::Fine
        } else {
            Verdict::Rather(want.to_vec())
        }
    }

    /// The phone agreed to our request ("RCA").
    fn agreed(&mut self, layer: Layer, id: u8) {
        let c = self.control(layer);
        if c.id != id {
            return;
        }
        match c.state {
            State::Asked => c.state = State::TheyAgreed,
            State::WeAgreed => c.state = State::Open,
            State::Stopped | State::TheyAgreed | State::Open => return,
        }
        c.tries = 0;
        self.opened(layer);
    }

    /// The phone wants something else in our request, or something out of it ("RCN").
    fn declined(&mut self, layer: Layer, id: u8, out: bool, body: &[u8]) {
        let c = *self.control(layer);
        if c.id != id || !matches!(c.state, State::Asked | State::WeAgreed) {
            return;
        }
        let Some(items) = options(body) else { return };
        for (kind, value) in items {
            match (layer, kind) {
                (Layer::Link, ACCM) => {
                    self.wish.accm = match value {
                        &[a, b, c, d] if !out => Some(u32::from_be_bytes([a, b, c, d])),
                        _ => None,
                    };
                }
                // a correction of these has no use here: the option goes
                (Layer::Link, MAGIC) => self.wish.magic = false,
                (Layer::Link, SHORT_PROTOCOL) => self.wish.short_protocol = false,
                (Layer::Link, SHORT_HEADER) => self.wish.short_header = false,
                (Layer::Address, ADDRESS) => self.wish.address = false,
                _ => {}
            }
        }
        self.ask(layer);
    }

    /// What follows when a negotiation has just been agreed both ways.
    fn opened(&mut self, layer: Layer) {
        let c = self.control(layer);
        if c.state != State::Open {
            return;
        }
        c.due = None;
        match layer {
            Layer::Link => self.begin(Layer::Address),
            Layer::Address => self.events.push_back(Event::Up),
        }
    }
}

/// IPCP's protocol number in two octets, as a Protocol-Reject names it.
const IPCP_HI: u8 = (IPCP >> 8) as u8;
const IPCP_LO: u8 = IPCP as u8;

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: Config = Config {
        ours: [10, 65, 0, 1],
        theirs: [10, 65, 0, 2],
        magic: 0x0102_0304,
    };

    /// The phone's end: what it says goes in as frames, what it hears comes out as packets.
    struct Phone {
        ppp: Ppp,
        ears: Unwrap,
        now: Duration,
    }

    impl Phone {
        fn new() -> Phone {
            Phone {
                ppp: Ppp::new(CONFIG, Duration::ZERO),
                ears: Unwrap::default(),
                now: Duration::ZERO,
            }
        }

        fn hears(&mut self) -> Vec<(u16, Vec<u8>)> {
            let b = self.ppp.output();
            self.ears.feed(&b)
        }

        /// Says a packet; what the PC answers.
        fn says(&mut self, protocol: u16, p: &[u8]) -> Vec<(u16, Vec<u8>)> {
            let mut b = Vec::new();
            wrap(&mut b, protocol, p, Style::PLAIN);
            self.ppp.input(self.now, &b);
            self.hears()
        }

        /// Agrees to the PC's request as heard, with a request of its own that the PC agrees to.
        fn agrees(&mut self, protocol: u16, request: &[u8], own: &[u8]) -> Vec<(u16, Vec<u8>)> {
            let mut ack = request.to_vec();
            ack[0] = ACK;
            assert!(self.says(protocol, &ack).is_empty());
            let mut p = vec![REQUEST, 9, 0, own.len() as u8 + 4];
            p.extend_from_slice(own);
            let mut said = self.says(protocol, &p);
            p[0] = ACK;
            assert_eq!(said.remove(0), (protocol, p));
            said
        }

        /// A phone whose link is up.
        fn up() -> Phone {
            let mut p = Phone::new();
            let ask = p.hears().remove(0).1;
            let ask = p.agrees(LCP, &ask, &[]).remove(0).1;
            assert!(p.agrees(IPCP, &ask, &[ADDRESS, 6, 10, 65, 0, 2]).is_empty());
            assert_eq!(p.ppp.event(), Some(Event::Up));
            p
        }
    }

    #[test]
    fn the_link_and_then_the_address_are_negotiated() {
        let mut p = Phone::new();
        let heard = p.hears();
        // no escapes, a magic number, a short protocol, a short header
        let ask = [1, 1, 0, 20, 2, 6, 0, 0, 0, 0, 5, 6, 1, 2, 3, 4, 7, 2, 8, 2];
        assert_eq!(heard, [(LCP, ask.to_vec())]);
        assert!(!p.ppp.up());
        let next = p.agrees(LCP, &ask, &[1, 4, 0x02, 0x40, 7, 2]);
        assert_eq!(p.ppp.mru(), 576);
        assert_eq!(next, [(IPCP, vec![1, 2, 0, 10, 3, 6, 10, 65, 0, 1])]);
        p.agrees(IPCP, &next[0].1, &[3, 6, 10, 65, 0, 2]);
        assert_eq!(p.ppp.event(), Some(Event::Up));
        // packets go both ways, those from here with the short protocol the phone allowed
        assert!(p.says(IPV4, b"from the phone").is_empty());
        assert_eq!(p.ppp.event(), Some(Event::Packet(b"from the phone".to_vec())));
        p.ppp.packet(b"to it");
        let raw = p.ppp.output();
        assert_eq!(&raw[..6], &[0x7E, 0xFF, 0x7D, 0x23, 0x21, b't']);
        assert_eq!(p.ears.feed(&raw), [(IPV4, b"to it".to_vec())]);
        assert_eq!(p.ppp.next_due(), None, "nothing to wait for");
    }

    #[test]
    fn what_the_phone_may_not_have_is_refused_or_corrected() {
        let mut p = Phone::new();
        p.hears();
        // authentication of this end and a callback are refused, with nothing else said of the rest
        let r = p.says(LCP, &[1, 5, 0, 15, 3, 4, 0xC0, 0x23, 13, 3, 6, 5, 6, 9]);
        assert!(r.is_empty(), "options that don't add up are no request");
        let r = p.says(LCP, &[1, 5, 0, 13, 3, 4, 0xC0, 0x23, 13, 3, 6, 7, 2]);
        assert_eq!(r, [(LCP, vec![4, 5, 0, 11, 3, 4, 0xC0, 0x23, 13, 3, 6])]);
        let r = p.says(LCP, &[1, 6, 0, 8, 1, 4, 0, 10]);
        assert_eq!(r, [(LCP, vec![3, 6, 0, 8, 1, 4, 0x05, 0xDC])], "too short packets");
        // its own magic number come back
        let r = p.says(LCP, &[1, 7, 0, 10, 5, 6, 1, 2, 3, 4]);
        assert_eq!(r[0].1[..4], [3, 7, 0, 10]);
        // a phone that insists is refused in the end
        for id in 0..CORRECTIONS {
            p.says(LCP, &[1, id, 0, 8, 1, 4, 0, 10]);
        }
        assert_eq!(p.says(LCP, &[1, 77, 0, 8, 1, 4, 0, 10])[0].1[0], REJECT);
    }

    #[test]
    fn what_the_phone_rejects_is_not_asked_again() {
        let mut p = Phone::new();
        p.hears();
        let r = p.says(LCP, &[4, 1, 0, 8, 7, 2, 8, 2]);
        assert_eq!(r, [(LCP, vec![1, 2, 0, 16, 2, 6, 0, 0, 0, 0, 5, 6, 1, 2, 3, 4])]);
        let r = p.says(LCP, &[3, 2, 0, 10, 2, 6, 0, 0x0A, 0, 0]);
        assert_eq!(r, [(LCP, vec![1, 3, 0, 16, 2, 6, 0, 0x0A, 0, 0, 5, 6, 1, 2, 3, 4])]);
        assert!(
            p.says(LCP, &[4, 2, 0, 8, 7, 2, 8, 2]).is_empty(),
            "an answer to an old one"
        );
    }

    #[test]
    fn a_silent_phone_is_asked_ten_times_and_a_late_one_is_taken() {
        let mut p = Phone::new();
        let mut asked = p.hears().len();
        while let Some(t) = p.ppp.next_due() {
            p.now = t;
            p.ppp.advance(t);
            asked += p.hears().len();
        }
        assert_eq!((asked, p.now), (10, Duration::from_secs(30)));
        assert!(matches!(p.ppp.event(), Some(Event::Down(_))));
        let r = p.says(LCP, &[1, 1, 0, 4]);
        assert_eq!(r.iter().map(|(_, b)| b[0]).collect::<Vec<_>>(), [REQUEST, ACK]);
    }

    #[test]
    fn a_link_that_is_up_answers_ends_and_begins_anew() {
        let mut p = Phone::up();
        assert_eq!(
            p.says(LCP, &[ECHO, 3, 0, 10, 9, 9, 9, 9, b'h', b'i']),
            [(LCP, vec![ECHO_REPLY, 3, 0, 10, 1, 2, 3, 4, b'h', b'i'])]
        );
        // compression's negotiation
        let r = p.says(0x80FD, &[1, 1, 0, 4]);
        assert_eq!(r[0].0, LCP);
        assert_eq!(
            (r[0].1[0], &r[0].1[4..]),
            (PROTOCOL_REJECT, &[0x80, 0xFD, 1, 1, 0, 4][..])
        );
        assert_eq!(p.says(LCP, &[12, 8, 0, 4])[0].1, [CODE_REJECT, 8, 0, 8, 12, 8, 0, 4]);
        // the phone starts again: down, and a new negotiation from this end too
        let r = p.says(LCP, &[1, 1, 0, 4]);
        assert_eq!(r.iter().map(|(_, b)| b[0]).collect::<Vec<_>>(), [REQUEST, ACK]);
        assert!(matches!(p.ppp.event(), Some(Event::Down(_))));
        assert!(!p.ppp.up());
        let mut p = Phone::up();
        assert_eq!(
            p.says(LCP, &[TERMINATE, 4, 0, 4]),
            [(LCP, vec![TERMINATE_ACK, 4, 0, 4])]
        );
        assert!(matches!(p.ppp.event(), Some(Event::Down(_))));
        p.ppp.packet(b"too late");
        assert!(p.hears().is_empty());
        let mut p = Phone::up();
        p.ppp.close();
        assert_eq!(p.hears()[0].1[0], TERMINATE);
    }
}
