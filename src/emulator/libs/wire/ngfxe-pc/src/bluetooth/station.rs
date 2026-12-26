// SPDX-License-Identifier: MPL-2.0

//! The other device itself, a station on the phone's air ([`ngfxe_bluetooth::air`]): it is found and has a name, takes
//! and asks for a link, pairs, keeps the services a phone may use ([`super::sdp`]; a computer's inbox, a headset's line)
//! and carries the channels and lines a PC's jobs open.
//!
//! It is moved by its caller alone: frames in ([`Station::hears`]), the clock ([`Station::advance`]), frames out
//! ([`Station::output`]). What it sends of data it paces as the air would ([`air::air_us`]), so a file takes the time a
//! file takes. Until a phone asks or a job begins something it says nothing, so a phone whose Bluetooth is off is as it
//! would be without it.
//!
//! **Pairing** is the outcome alone: a code from the phone is compared with this device's own, and equal ones give both
//! sides a number to keep as their key. None of the radio's key mathematics is here. A phone keeps its pairings while
//! this device is made anew with each start of the app: a key it shows that is not known here is from an earlier start,
//! and is kept again.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use ngfxe_bluetooth::air::{self, Address, Body, EVERYONE, FRAME_MAX, Frame, QUIET};
use ngfxe_bluetooth::hci::error;
use ngfxe_digest::mix::SplitMix64;

use super::headset::{Headset, Heard};
use super::l2cap::{self, Channels, PSM_RFCOMM, PSM_SDP};
use super::rfcomm::{self, Mux};
use super::sdp::{self, Record, Uuid};
use super::written;
use crate::error::repr;
use crate::obex::server::{Happened, Inbox, Received};

/// The general inquiry access code: the search every device in range answers.
const GENERAL: [u8; 3] = [0x33, 0x8B, 0x9E];
/// The RFCOMM server a computer's inbox is at.
const INBOX: u8 = 9;
/// The RFCOMM server a headset is at by its older profile ...
const HEADSET: u8 = 1;
/// ... and by Hands-Free.
const HANDS_FREE: u8 = 2;
/// The RFCOMM server the serial port is at, while a job waits there for the phone.
const SERIAL: u8 = 3;
/// This side's link manager: version 1.1, the maker number for internal use, revision 0.
const VERSION: air::Version = [1, 0xFF, 0xFF, 0, 0];
/// Its features: long packets, encryption, the roles changed, hold, sniff and park.
const FEATURES: [u8; 8] = [0xFF, 0x07, 0x04, 0, 0, 0, 0, 0];
/// A headset's: the same, and voice links with their packets and their CVSD (part C, 3.3).
const VOICE_FEATURES: [u8; 8] = [0xFF, 0x3F, 0x05, 0, 0, 0, 0, 0];

/// How long the phone may take to answer the call for a link: a person's word on it included.
const PAGE: Duration = Duration::from_secs(12);
/// How long a link this side asked for stays without a channel on it.
const IDLE: Duration = Duration::from_secs(2);
/// How long a line stays open for the next job: a person reads a folder before the next click.
const KEPT: Duration = Duration::from_secs(60);

/// What kind of device it is: what it offers a phone.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// It takes files.
    #[default]
    Computer,
    /// It takes calls.
    Headset,
}

/// What the other device is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Device {
    /// What it offers.
    pub kind: Kind,
    /// Its address, the low byte first.
    pub address: Address,
    /// Its name.
    pub name: String,
    /// Its class of device, the low byte first.
    pub class: [u8; 3],
    /// The code it pairs with: what the person enters on the phone.
    pub code: String,
}

impl Default for Device {
    /// A desktop computer that takes objects, its address one that no maker has.
    fn default() -> Device {
        Device {
            kind: Kind::Computer,
            address: [0x0A, 0xC1, 0x00, 0x00, 0x00, 0x02],
            name: String::from("ngfxe PC"),
            class: [0x04, 0x01, 0x10],
            code: String::from("1234"),
        }
    }
}

impl Device {
    /// A headset as they were sold: worn on the ear, its code fixed.
    #[must_use]
    pub fn headset() -> Device {
        Device {
            kind: Kind::Headset,
            address: [0x0B, 0xC1, 0x00, 0x00, 0x00, 0x02],
            name: String::from("ngfxe Headset"),
            class: [0x04, 0x04, 0x20],
            code: String::from("0000"),
        }
    }
}

/// What happened on the air, for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The phone and this device have a link.
    Linked {
        /// The phone's address.
        phone: Address,
    },
    /// The link is over.
    Unlinked {
        /// The phone's address.
        phone: Address,
    },
    /// The phone and this device are paired.
    Paired {
        /// The phone's address.
        phone: Address,
    },
    /// The phone asks its person for the code of a pairing: this device's is `code`.
    CodeAsked {
        /// The phone's address.
        phone: Address,
        /// The code to enter there.
        code: String,
    },
    /// A pairing came to nothing: the codes differ, or the phone would not.
    NotPaired {
        /// The phone's address.
        phone: Address,
        /// Why ([`ngfxe_bluetooth::hci::error`]).
        reason: u8,
    },
    /// A file is coming from the phone.
    Receiving {
        /// Its name.
        name: String,
        /// The bytes so far.
        done: usize,
        /// Its length, when the phone said it.
        length: Option<u32>,
    },
    /// A file has come from the phone.
    Received(Received),
    /// A file that was coming from the phone will not: the phone gave it up, or its line or the link ended.
    Broken {
        /// Its name.
        name: String,
    },
    /// Something at the headset.
    Headset(Heard),
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::Linked { phone } => write!(f, "linked with {}", written(*phone)),
            Event::Unlinked { phone } => write!(f, "the link with {} is over", written(*phone)),
            Event::Paired { phone } => write!(f, "paired with {}", written(*phone)),
            Event::CodeAsked { phone, code } => {
                write!(f, "{} asks for the code: {code}", written(*phone))
            }
            Event::NotPaired { phone, reason } => {
                write!(f, "not paired with {} (reason {reason:#04x})", written(*phone))
            }
            Event::Receiving { name, done, length } => match length {
                Some(n) => write!(f, "receiving {}: {done} of {n} bytes", repr(name)),
                None => write!(f, "receiving {}: {done} bytes", repr(name)),
            },
            Event::Received(o) => write!(f, "received {} ({} bytes)", repr(&o.name), o.bytes),
            Event::Broken { name } => write!(f, "{} broke off", repr(name)),
            Event::Headset(h) => match h {
                Heard::Connected => f.write_str("the phone uses it"),
                Heard::Gone => f.write_str("the phone uses it no more"),
                Heard::Ring => f.write_str("it rings"),
                Heard::Speaker(n) => write!(f, "its volume is {n}"),
                Heard::Microphone(n) => write!(f, "its microphone is at {n}"),
                Heard::Voice(true) => f.write_str("the call's sound is on it"),
                Heard::Voice(false) => f.write_str("the call's sound is off it"),
            },
        }
    }
}

/// What is known of a phone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Known {
    /// Its class of device.
    pub(super) class: Option<[u8; 3]>,
    /// Its name.
    pub(super) name: Option<String>,
    /// When it last answered a search.
    pub(super) found: Option<Duration>,
    /// The key both keep.
    key: Option<[u8; 16]>,
}

impl Known {
    /// Whether it has been there for this device before: found, or linked.
    pub(super) const fn met(&self) -> bool {
        self.class.is_some() || self.key.is_some()
    }
}

/// Where a job's end of a channel or a line is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum At {
    /// An L2CAP channel.
    Channel(u16),
    /// A server of the phone's, asked for once the multiplexer on `channel` is there.
    Server { channel: u16, server: u8 },
    /// A line of the multiplexer on `channel`.
    Line { channel: u16, dlci: u8 },
    /// A server of this device's, offered to the phone: a line once it has connected.
    Offered(u8),
}

/// How an end is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum State {
    Opening,
    Open,
    Closed,
}

/// A job's end.
#[derive(Clone, Debug)]
struct End {
    id: u32,
    at: At,
    state: State,
    /// The phone had taken the line before it closed.
    taken: bool,
    /// What the phone sent, not taken yet: packets of a channel, bytes of a line.
    got: VecDeque<Vec<u8>>,
}

/// A line of a job's that stays open for the next one.
#[derive(Copy, Clone, Debug)]
struct Kept {
    /// The phone's service it is to.
    service: Uuid,
    id: u32,
    until: Duration,
}

/// What serves a line the phone opened.
#[derive(Clone, Debug)]
enum Served {
    Files(Inbox),
    Calls(Headset),
}

impl Served {
    /// The line is over: what the person is told of it.
    fn end(&mut self) -> Option<Event> {
        match self {
            Served::Files(inbox) => inbox.give_up().map(|name| Event::Broken { name }),
            Served::Calls(_) => Some(Event::Headset(Heard::Gone)),
        }
    }
}

/// A link.
#[derive(Clone, Debug)]
struct Link {
    phone: Address,
    up: bool,
    /// This side asked for it.
    ours: bool,
    /// When the question for it ends.
    ask_end: Duration,
    heard_at: Duration,
    polled: bool,
    /// Since when it has had no channel, and no code to wait for.
    idle: Option<Duration>,
    /// Pieces of packets for the phone, the first of each marked.
    out: VecDeque<(bool, Vec<u8>)>,
    /// When the air is free for the next.
    free_at: Duration,
    channels: Channels,
    /// The channels a service discovery of the phone's is on.
    asked: Vec<u16>,
    muxes: BTreeMap<u16, Mux>,
    /// The phone's lines to this device's service.
    served: BTreeMap<(u16, u8), Served>,
    /// A call's sound has its link beside this one.
    voice: bool,
    /// The phone asks its person for the code, or is about to: the link stays for the answer.
    code_asked: bool,
}

/// The device on the air.
#[derive(Clone, Debug)]
pub struct Station {
    device: Device,
    now: Duration,
    heard: [u8; FRAME_MAX],
    heard_n: usize,
    out: Vec<u8>,
    /// The phone's end of the stream may be in the middle of a frame: silence goes before the next.
    cut: bool,
    known: BTreeMap<Address, Known>,
    link: Option<Link>,
    ends: Vec<End>,
    next_end: u32,
    kept: Option<Kept>,
    keys: u64,
    /// The outcome of the last pairing on this link: 0, or the reason it failed.
    pub(super) pairing: Option<u8>,
    records: Vec<Record>,
    events: Vec<Event>,
}

impl Station {
    /// `device`, coming on the air at `now`.
    #[must_use]
    pub fn new(device: Device, now: Duration) -> Station {
        let records = match device.kind {
            Kind::Computer => [Record::object_push(INBOX, "Object Push")].into(),
            Kind::Headset => [
                Record::headset(HEADSET, "Headset"),
                Record::hands_free(HANDS_FREE, "Hands-Free unit"),
            ]
            .into(),
        };
        Station {
            device,
            now,
            heard: [0; FRAME_MAX],
            heard_n: 0,
            out: Vec::new(),
            cut: true,
            known: BTreeMap::new(),
            link: None,
            ends: Vec::new(),
            next_end: 0,
            kept: None,
            keys: 0,
            pairing: None,
            records,
            events: Vec::new(),
        }
    }

    /// What it is.
    #[must_use]
    pub const fn device(&self) -> &Device {
        &self.device
    }

    /// The phone went back to an earlier moment: what was on the air is lost, and every link. The keys stay, as the
    /// device's own memory does. Nothing is said of it: a phone with a link from that moment learns that it is over from
    /// the answer to whatever it says next.
    pub fn replug(&mut self) {
        self.heard_n = 0;
        self.lose();
        self.out.clear();
        self.cut = true;
    }

    /// It leaves the air: its link is ended first. The frames that say so are in [`Station::output`].
    pub fn leave(&mut self) {
        self.detach(error::POWER_OFF);
    }

    /// What happened since the last call.
    pub fn events(&mut self) -> Vec<Event> {
        core::mem::take(&mut self.events)
    }

    /// The frames for the phone since the last call.
    pub fn output(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.out)
    }

    /// Whether there is something for the phone.
    #[must_use]
    pub fn has_output(&self) -> bool {
        !self.out.is_empty()
    }

    /// Whether a link is there or asked for: something is under way.
    #[must_use]
    pub const fn busy(&self) -> bool {
        self.link.is_some()
    }

    /// What is known of the phones heard so far.
    pub(super) fn known(&self) -> impl Iterator<Item = (Address, &Known)> {
        self.known.iter().map(|(a, k)| (*a, k))
    }

    /// The phone there is a link with.
    #[must_use]
    pub fn linked(&self) -> Option<Address> {
        self.link.as_ref().filter(|l| l.up).map(|l| l.phone)
    }

    /// When [`Station::advance`] has work next, though nothing arrives.
    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        let l = self.link.as_ref()?;
        if !l.up {
            return Some(l.ask_end);
        }
        let silence = if l.polled { air::SUPERVISION_US } else { air::POLL_US };
        let mut at = l.heard_at + Duration::from_micros(silence);
        if !l.out.is_empty() {
            at = at.min(l.free_at);
        }
        if let Some(t) = l.idle {
            at = at.min(t + IDLE);
        }
        if let Some(k) = self.kept {
            at = at.min(k.until);
        }
        Some(at)
    }

    // --- the air ----------------------------------------------------------------------------------------------------

    fn say(&mut self, to: Address, body: Body<'_>) {
        if core::mem::take(&mut self.cut) {
            self.out.extend_from_slice(&QUIET);
        }
        let from = self.device.address;
        self.out.extend_from_slice(&Frame { to, from, body }.write());
    }

    /// Bytes from the phone at `now`.
    pub fn hears(&mut self, now: Duration, bytes: &[u8]) {
        self.now = self.now.max(now);
        for &b in bytes {
            self.heard_n = air::hear(&mut self.heard, self.heard_n, b);
            if air::length(&self.heard[..self.heard_n]) == Some(self.heard_n) {
                let (b, n) = (self.heard, core::mem::take(&mut self.heard_n));
                if let Some(f) = air::read(&b[..n]) {
                    self.frame(&f);
                }
            }
        }
    }

    /// What is due by `now`.
    pub fn advance(&mut self, now: Duration) {
        self.now = now;
        let Some(l) = self.link.as_mut() else { return };
        if !l.up {
            if now >= l.ask_end {
                self.lose();
            }
            return;
        }
        let silent = now.saturating_sub(l.heard_at);
        if silent >= Duration::from_micros(air::SUPERVISION_US) {
            self.detach(error::CONNECTION_TIMEOUT);
            return;
        }
        if silent >= Duration::from_micros(air::POLL_US) && !l.polled {
            l.polled = true;
            let phone = l.phone;
            self.say(phone, Body::Poll);
        }
        if self
            .kept
            .is_some_and(|k| now >= k.until || self.state(k.id) != State::Open)
        {
            self.drop_kept();
        }
        self.settle();
        let Some(l) = self.link.as_ref() else { return };
        if l.idle.is_some_and(|t| now >= t + IDLE) {
            self.detach(error::USER_ENDED);
        }
    }

    /// The link's end, said to the phone.
    fn detach(&mut self, reason: u8) {
        if let Some(phone) = self.link.as_ref().map(|l| l.phone) {
            self.say(phone, Body::Detach(reason));
            self.lose();
        }
    }

    /// The link is no more, and what was on it.
    fn lose(&mut self) {
        // a phone may let go of the link before it calls back
        for e in self.ends.iter_mut().filter(|e| !matches!(e.at, At::Offered(_))) {
            e.state = State::Closed;
        }
        if let Some(mut l) = self.link.take().filter(|l| l.up) {
            self.voice(&mut l, false);
            self.events.extend(l.served.values_mut().filter_map(Served::end));
            self.events.push(Event::Unlinked { phone: l.phone });
        }
        self.drop_kept();
    }

    /// A link with `phone`.
    fn link(&self, phone: Address, up: bool, ours: bool) -> Link {
        Link {
            phone,
            up,
            ours,
            ask_end: self.now + PAGE,
            heard_at: self.now,
            polled: false,
            idle: None,
            out: VecDeque::new(),
            free_at: self.now,
            channels: Channels::new(),
            asked: Vec::new(),
            muxes: BTreeMap::new(),
            served: BTreeMap::new(),
            voice: false,
            code_asked: false,
        }
    }

    /// A frame from the phone.
    fn frame(&mut self, f: &Frame<'_>) {
        if (f.to != self.device.address && f.to != EVERYONE) || f.from == self.device.address {
            return;
        }
        let (phone, now) = (f.from, self.now);
        let known = self.known.entry(phone).or_default();
        // whether there is a link with it, and that it is up
        let up = self.link.as_ref().filter(|l| l.phone == phone).map(|l| l.up);
        if let Some(l) = self.link.as_mut().filter(|l| l.phone == phone) {
            (l.heard_at, l.polled) = (now, false);
        }
        match f.body {
            Body::Inquiry(code) if code == GENERAL => self.say(phone, Body::Found(self.device.class)),
            Body::Found(class) => (known.class, known.found) = (Some(class), Some(now)),
            Body::NameAsk => {
                let name = self.device.name.clone();
                self.say(phone, Body::Name(name.as_bytes()));
            }
            Body::Name(name) => known.name = Some(String::from_utf8_lossy(name).into_owned()),
            Body::Page { class, .. } => {
                known.class = Some(class);
                match (up, self.link.is_some()) {
                    // it has begun anew
                    (Some(true), _) => self.lose(),
                    // both have asked: its question is as good as an answer
                    (Some(false), _) | (None, false) => {}
                    (None, true) => return self.say(phone, Body::Refuse(error::LIMITED_RESOURCES)),
                }
                let ours = up == Some(false);
                self.link = Some(self.link(phone, true, ours));
                self.say(
                    phone,
                    Body::Accept {
                        version: VERSION,
                        features: self.features(),
                        master: false,
                    },
                );
                self.events.push(Event::Linked { phone });
            }
            Body::Accept { .. } if up == Some(false) => {
                if let Some(l) = self.link.as_mut() {
                    l.up = true;
                }
                self.events.push(Event::Linked { phone });
            }
            Body::Refuse(_) if up == Some(false) => self.lose(),
            Body::Hello if up == Some(false) => self.page(phone),
            Body::Hello | Body::Detach(_) if up.is_some() => self.lose(),
            Body::Data { first, bytes } if up == Some(true) => {
                if let Some(l) = self.link.as_mut() {
                    l.channels.hears(first, bytes);
                }
                self.settle();
            }
            Body::Data { .. } | Body::Poll if up.is_none() => self.say(phone, Body::Detach(error::CONNECTION_TIMEOUT)),
            Body::Poll => self.say(phone, Body::Alive),
            Body::Pair(code) if up == Some(true) => {
                if code == self.device.code.as_bytes() {
                    let key = self.make_key(phone);
                    self.say(phone, Body::Paired(key));
                    self.paired(phone, key);
                } else {
                    self.say(phone, Body::No(error::AUTHENTICATION));
                    self.not_paired(phone, error::AUTHENTICATION);
                }
            }
            Body::Paired(key) if up == Some(true) => self.paired(phone, key),
            Body::Key(key) if up == Some(true) => {
                let same = *known.key.get_or_insert(key) == key;
                let answer = if same {
                    Body::KeyOk
                } else {
                    Body::No(error::AUTHENTICATION)
                };
                self.say(phone, answer);
            }
            Body::KeyOk => self.pairing = Some(error::NONE),
            Body::CodeAsked if up == Some(true) => {
                self.code_asked(true);
                let code = self.device.code.clone();
                self.events.push(Event::CodeAsked { phone, code });
            }
            Body::No(reason) => self.not_paired(phone, reason),
            Body::Encrypt(on) => self.say(phone, Body::EncryptIs(on)),
            Body::Role => self.say(phone, Body::RoleIs(error::NONE)),
            // a computer has no sound to give
            Body::Voice if up == Some(true) => {
                let takes = self.device.kind == Kind::Headset;
                let status = if takes { error::NONE } else { error::LIMITED_RESOURCES };
                self.say(phone, Body::VoiceIs(status));
                self.voice_is(takes);
            }
            Body::VoiceEnd(_) if up == Some(true) => self.voice_is(false),
            _ => {}
        }
    }

    /// The call's sound has its link, or no more.
    fn voice(&mut self, l: &mut Link, on: bool) {
        if core::mem::replace(&mut l.voice, on) != on {
            self.events.push(Event::Headset(Heard::Voice(on)));
        }
    }

    fn voice_is(&mut self, on: bool) {
        if let Some(mut l) = self.link.take() {
            self.voice(&mut l, on);
            self.link = Some(l);
        }
    }

    const fn features(&self) -> [u8; 8] {
        match self.device.kind {
            Kind::Computer => FEATURES,
            Kind::Headset => VOICE_FEATURES,
        }
    }

    fn page(&mut self, phone: Address) {
        let (class, features) = (self.device.class, self.features());
        self.say(
            phone,
            Body::Page {
                class,
                version: VERSION,
                features,
            },
        );
    }

    fn paired(&mut self, phone: Address, key: [u8; 16]) {
        self.known.entry(phone).or_default().key = Some(key);
        self.pairing = Some(error::NONE);
        self.code_asked(false);
        self.events.push(Event::Paired { phone });
    }

    fn not_paired(&mut self, phone: Address, reason: u8) {
        self.pairing = Some(reason);
        self.code_asked(false);
        self.events.push(Event::NotPaired { phone, reason });
    }

    /// The phone's person is asked for the code, or no more: this device had the answer or waits no longer.
    pub(super) fn code_asked(&mut self, asked: bool) {
        if let Some(l) = &mut self.link {
            l.code_asked = asked;
        }
    }

    /// Whether the phone asks its person for the code now.
    #[must_use]
    pub fn asks_code(&self) -> bool {
        self.link.as_ref().is_some_and(|l| l.code_asked)
    }

    /// A number for a new pairing: another each time, the same in every run.
    fn make_key(&mut self, phone: Address) -> [u8; 16] {
        self.keys += 1;
        let word = |a: Address| u64::from_le_bytes([a[0], a[1], a[2], a[3], a[4], a[5], 0, 0]);
        let mut g = SplitMix64(word(self.device.address) ^ word(phone).rotate_left(16) ^ self.keys << 48);
        let (a, b) = (g.next_u64().to_le_bytes(), g.next_u64().to_le_bytes());
        core::array::from_fn(|i| if i < 8 { a[i] } else { b[i - 8] })
    }

    // --- the link's channels and lines ------------------------------------------------------------------------------

    /// Everything the link's layers have for each other, and then for the air as far as it is free.
    fn settle(&mut self) {
        let Some(mut l) = self.link.take().filter(|l| l.up) else {
            return;
        };
        loop {
            let mut moved = false;
            while let Some(e) = l.channels.next_event() {
                moved = true;
                self.channel(&mut l, e);
            }
            let on: Vec<u16> = l.muxes.keys().copied().collect();
            for channel in on {
                while let Some(e) = l.muxes.get_mut(&channel).and_then(Mux::next_event) {
                    moved = true;
                    self.line(&mut l, channel, e);
                }
                while let Some(f) = l.muxes.get_mut(&channel).and_then(Mux::next_out) {
                    moved = true;
                    l.channels.send(channel, &f);
                }
            }
            if !moved {
                break;
            }
        }
        while let Some(p) = l.channels.next_out() {
            if l.out.is_empty() {
                l.free_at = l.free_at.max(self.now);
            }
            let pieces = p.chunks(air::DATA_MAX).enumerate();
            l.out.extend(pieces.map(|(k, b)| (k == 0, b.to_vec())));
        }
        while l.free_at <= self.now
            && let Some((first, bytes)) = l.out.pop_front()
        {
            l.free_at += Duration::from_micros(air::air_us(bytes.len()));
            self.say(l.phone, Body::Data { first, bytes: &bytes });
        }
        let carries = !l.channels.is_empty() || !self.ends.is_empty() || !l.out.is_empty();
        let used = !l.ours || carries || l.code_asked;
        l.idle = if used { None } else { l.idle.or(Some(self.now)) };
        self.link = Some(l);
    }

    fn end_at(&mut self, at: At) -> Option<&mut End> {
        self.ends.iter_mut().find(|e| e.at == at)
    }

    /// What became of a channel.
    fn channel(&mut self, l: &mut Link, e: l2cap::Event) {
        match e {
            l2cap::Event::Opened { channel, psm, theirs } => {
                match (psm, theirs) {
                    (PSM_SDP, true) => l.asked.push(channel),
                    (PSM_RFCOMM, _) => {
                        let offered = self.end_at(At::Offered(SERIAL)).is_some();
                        let servers: &[u8] = match self.device.kind {
                            Kind::Computer if offered => &[INBOX, SERIAL],
                            Kind::Computer => &[INBOX],
                            Kind::Headset => &[HEADSET, HANDS_FREE],
                        };
                        let m = Mux::new(!theirs, l.channels.mtu(channel), servers);
                        let m = l.muxes.entry(channel).or_insert(m);
                        for e in &mut self.ends {
                            if let At::Server { channel: c, server } = e.at
                                && c == channel
                            {
                                e.at = At::Line {
                                    channel,
                                    dlci: m.open(server),
                                };
                            }
                        }
                    }
                    _ => {}
                }
                if let Some(e) = self.end_at(At::Channel(channel)) {
                    e.state = State::Open;
                }
            }
            l2cap::Event::Data { channel, bytes } => {
                if let Some(m) = l.muxes.get_mut(&channel) {
                    m.hears(&bytes);
                } else if l.asked.contains(&channel) {
                    let mtu = usize::from(l.channels.mtu(channel));
                    if let Some(a) = sdp::answer(&self.records, &bytes, mtu) {
                        l.channels.send(channel, &a);
                    }
                } else if let Some(e) = self.end_at(At::Channel(channel)) {
                    e.got.push_back(bytes);
                }
            }
            l2cap::Event::Closed { channel, .. } => {
                l.asked.retain(|&c| c != channel);
                l.muxes.remove(&channel);
                for (_, served) in l.served.iter_mut().filter(|((c, _), _)| *c == channel) {
                    self.events.extend(served.end());
                }
                l.served.retain(|&(c, _), _| c != channel);
                for e in &mut self.ends {
                    if matches!(e.at, At::Channel(c) | At::Server { channel: c, .. } | At::Line { channel: c, .. } if c == channel)
                    {
                        e.state = State::Closed;
                    }
                }
            }
        }
    }

    /// What became of a line of the multiplexer on `channel`.
    fn line(&mut self, l: &mut Link, channel: u16, e: rfcomm::Event) {
        match e {
            rfcomm::Event::Opened { dlci, theirs } => {
                if theirs && self.device.kind == Kind::Computer && Mux::server(dlci) == SERIAL {
                    if let Some(e) = self.end_at(At::Offered(SERIAL)) {
                        (e.at, e.state) = (At::Line { channel, dlci }, State::Open);
                    }
                    self.withdraw();
                } else if theirs {
                    let served = match self.device.kind {
                        Kind::Computer => Served::Files(Inbox::new()),
                        Kind::Headset => {
                            self.events.push(Event::Headset(Heard::Connected));
                            // a line's number is its server's and a bit for the side
                            if dlci >> 1 == HANDS_FREE {
                                let (headset, first) = Headset::hands_free();
                                if let Some(m) = l.muxes.get_mut(&channel) {
                                    m.send(dlci, &first);
                                }
                                Served::Calls(headset)
                            } else {
                                Served::Calls(Headset::default())
                            }
                        }
                    };
                    l.served.insert((channel, dlci), served);
                } else if let Some(e) = self.end_at(At::Line { channel, dlci }) {
                    e.state = State::Open;
                }
            }
            rfcomm::Event::Data { dlci, bytes } => match l.served.get_mut(&(channel, dlci)) {
                Some(Served::Files(inbox)) => {
                    for (answer, what) in inbox.feed(&bytes) {
                        if let Some(m) = l.muxes.get_mut(&channel) {
                            m.send(dlci, &answer);
                        }
                        match what {
                            Happened::Part { name, done, length } => {
                                self.events.push(Event::Receiving { name, done, length });
                            }
                            Happened::Object(o) => self.events.push(Event::Received(o)),
                            Happened::GivenUp(name) => self.events.push(Event::Broken { name }),
                            _ => {}
                        }
                    }
                }
                Some(Served::Calls(headset)) => {
                    let (heard, command) = headset.feed(&bytes);
                    self.events.extend(heard.into_iter().map(Event::Headset));
                    if let (Some(c), Some(m)) = (command, l.muxes.get_mut(&channel)) {
                        m.send(dlci, &c);
                    }
                }
                None => {
                    if let Some(e) = self.end_at(At::Line { channel, dlci }) {
                        e.got.push_back(bytes);
                    }
                }
            },
            rfcomm::Event::Closed { dlci, taken } => {
                let ended = l.served.remove(&(channel, dlci)).and_then(|mut s| s.end());
                self.events.extend(ended);
                if let Some(e) = self.end_at(At::Line { channel, dlci }) {
                    (e.state, e.taken) = (State::Closed, taken);
                }
                // who opened the multiplexer ends it with its last line
                if let Some(m) = l.muxes.get(&channel).filter(|m| m.is_empty()) {
                    let ours = m.opened_here();
                    if ours && !self.ends.iter().any(|e| e.at.on(channel) && e.state != State::Closed) {
                        l.channels.close(channel);
                    }
                }
            }
        }
    }

    // --- what the person does with the headset ----------------------------------------------------------------------

    /// What `f` makes of the headset's line, sent; whether the phone has a line to it.
    fn with_headset(&mut self, f: impl FnOnce(&mut Headset) -> Option<Vec<u8>>) -> bool {
        let Some(l) = self.link.as_mut().filter(|l| l.up) else {
            return false;
        };
        let line = l.served.iter_mut().find_map(|(&(channel, dlci), s)| match s {
            Served::Calls(h) => Some((channel, dlci, h)),
            Served::Files(_) => None,
        });
        let Some((channel, dlci, h)) = line else { return false };
        if let (Some(command), Some(m)) = (f(h), l.muxes.get_mut(&channel)) {
            m.send(dlci, &command);
        }
        self.settle();
        true
    }

    /// The headset's button: it takes a call and ends one. False without a line from the phone.
    pub fn press(&mut self) -> bool {
        self.with_headset(Headset::press)
    }

    /// The headset's volume, turned at the headset to `volume` of [`super::headset::VOLUME_MAX`].
    pub fn turn_speaker(&mut self, volume: u8) -> bool {
        self.with_headset(|h| h.speaker(volume))
    }

    /// The gain of the headset's microphone, turned at the headset.
    pub fn turn_microphone(&mut self, gain: u8) -> bool {
        self.with_headset(|h| h.microphone(gain))
    }

    // --- what a job asks --------------------------------------------------------------------------------------------

    /// Asks who is there.
    pub(super) fn search(&mut self) {
        self.say(EVERYONE, Body::Inquiry(GENERAL));
    }

    /// Asks `phone` for its name.
    pub(super) fn ask_name(&mut self, phone: Address) {
        self.say(phone, Body::NameAsk);
    }

    /// Calls `phone` for a link, unless there is one or it is asked for; false when another phone has the link.
    pub(super) fn call(&mut self, phone: Address) -> bool {
        if let Some(l) = &self.link {
            return l.phone == phone;
        }
        self.link = Some(self.link(phone, false, true));
        self.pairing = None;
        self.page(phone);
        true
    }

    /// Asks the phone it is linked with for a pairing, by this device's code.
    pub(super) fn pair(&mut self) {
        self.pairing = None;
        if let Some(phone) = self.linked() {
            let code = self.device.code.clone();
            self.say(phone, Body::Pair(code.as_bytes()));
            self.code_asked(true);
        }
    }

    /// Whether it keeps a key with `phone`.
    #[must_use]
    pub fn paired_with(&self, phone: Address) -> bool {
        self.known.get(&phone).is_some_and(|k| k.key.is_some())
    }

    fn add_end(&mut self, at: At, state: State) -> u32 {
        self.next_end = self.next_end.wrapping_add(1);
        self.ends.push(End {
            id: self.next_end,
            at,
            state,
            taken: false,
            got: VecDeque::new(),
        });
        self.next_end
    }

    /// Opens a channel to the phone's service discovery: a job's end.
    pub(super) fn open_sdp(&mut self) -> Option<u32> {
        let channel = self.link.as_mut().filter(|l| l.up)?.channels.open(PSM_SDP);
        let id = self.add_end(At::Channel(channel), State::Opening);
        self.settle();
        Some(id)
    }

    /// Opens a line to the phone's RFCOMM server `server`: a job's end.
    pub(super) fn open_line(&mut self, server: u8) -> Option<u32> {
        let l = self.link.as_mut().filter(|l| l.up)?;
        let at = if let Some((&channel, m)) = l.muxes.iter_mut().next() {
            At::Line {
                channel,
                dlci: m.open(server),
            }
        } else {
            At::Server {
                channel: l.channels.open(PSM_RFCOMM),
                server,
            }
        };
        let id = self.add_end(at, State::Opening);
        self.settle();
        Some(id)
    }

    /// Offers the phone a serial port: the end is open once the phone has connected to it, and the port is there for
    /// that one line.
    pub(super) fn offer_serial(&mut self) -> u32 {
        self.withdraw();
        self.records.push(Record::serial_port(SERIAL, "Serial Port"));
        self.add_end(At::Offered(SERIAL), State::Opening)
    }

    /// The serial port is offered no more.
    fn withdraw(&mut self) {
        let serial = sdp::short(sdp::uuid::SERIAL_PORT);
        self.records.retain(|r| !r.classes().contains(&serial));
    }

    /// How the end `id` is.
    pub(super) fn state(&self, id: u32) -> State {
        self.ends.iter().find(|e| e.id == id).map_or(State::Closed, |e| e.state)
    }

    /// Whether the phone took the line `id` and let go of it again.
    pub(super) fn let_go(&self, id: u32) -> bool {
        self.ends.iter().any(|e| e.id == id && e.taken)
    }

    /// The next the phone sent to the end `id`: a channel's packet, a line's bytes.
    pub(super) fn take(&mut self, id: u32) -> Option<Vec<u8>> {
        self.ends.iter_mut().find(|e| e.id == id)?.got.pop_front()
    }

    /// Sends `bytes` from the end `id`.
    pub(super) fn send(&mut self, id: u32, bytes: &[u8]) {
        let (Some(e), Some(l)) = (self.ends.iter().find(|e| e.id == id), self.link.as_mut()) else {
            return;
        };
        match e.at {
            At::Channel(c) => l.channels.send(c, bytes),
            At::Line { channel, dlci } => {
                if let Some(m) = l.muxes.get_mut(&channel) {
                    m.send(dlci, bytes);
                }
            }
            At::Server { .. } | At::Offered(_) => {}
        }
        self.settle();
    }

    /// The bytes sent from the line `id` that have not gone to the phone yet.
    pub(super) fn waiting(&self, id: u32) -> usize {
        let (Some(e), Some(l)) = (self.ends.iter().find(|e| e.id == id), self.link.as_ref()) else {
            return 0;
        };
        let At::Line { channel, dlci } = e.at else { return 0 };
        let queued: usize = l.out.iter().map(|(_, b)| b.len()).sum();
        queued + l.muxes.get(&channel).map_or(0, |m| m.waiting(dlci))
    }

    /// Ends the end `id` and forgets it.
    pub(super) fn close(&mut self, id: u32) {
        let Some(i) = self.ends.iter().position(|e| e.id == id) else {
            return;
        };
        let e = self.ends.remove(i);
        if e.at == At::Offered(SERIAL) {
            self.withdraw();
        }
        if e.state != State::Closed
            && let Some(l) = self.link.as_mut()
        {
            match e.at {
                At::Channel(channel) | At::Server { channel, .. } => l.channels.close(channel),
                At::Line { channel, dlci } => {
                    if let Some(m) = l.muxes.get_mut(&channel) {
                        m.close(dlci);
                    }
                }
                At::Offered(_) => {}
            }
        }
        self.settle();
    }

    /// Leaves the line `id` to the phone's `service` open for the next job that wants it, for [`KEPT`]: the phone asks
    /// its person at each new one.
    pub(super) fn keep(&mut self, service: Uuid, id: u32) {
        self.drop_kept();
        let until = self.now + KEPT;
        self.kept = Some(Kept { service, id, until });
    }

    /// The line an earlier job left open to the phone's `service`, this job's from now on.
    pub(super) fn take_kept(&mut self, service: Uuid) -> Option<u32> {
        let k = self
            .kept
            .filter(|k| k.service == service && self.state(k.id) == State::Open)?;
        self.kept = None;
        Some(k.id)
    }

    fn drop_kept(&mut self) {
        if let Some(k) = self.kept.take() {
            self.close(k.id);
        }
    }

    /// Whether nothing is under way on the link: it is there for a kept line alone.
    #[must_use]
    pub fn rests(&self) -> bool {
        let kept = self.kept.is_some() && self.ends.len() == 1;
        kept && self
            .link
            .as_ref()
            .is_some_and(|l| l.out.is_empty() && l.served.is_empty() && !l.code_asked)
    }

    /// A job is over, however it ended: its ends are closed, but for a line it kept.
    pub fn end_job(&mut self) {
        let kept = self.kept.map(|k| k.id);
        while let Some(id) = self.ends.iter().map(|e| e.id).find(|id| Some(*id) != kept) {
            self.close(id);
        }
        // a call nobody waits for any more
        if self.link.as_ref().is_some_and(|l| !l.up) {
            self.detach(error::USER_ENDED);
        }
    }
}

impl At {
    /// Whether it is on the multiplexer's channel `channel`.
    fn on(self, channel: u16) -> bool {
        matches!(self, At::Server { channel: c, .. } | At::Line { channel: c, .. } if c == channel)
    }
}
