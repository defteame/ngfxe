// SPDX-License-Identifier: MPL-2.0

//! The controller's links: asked for and answered, their data, their voice, their pairing, their roles and modes, and
//! their end.
//!
//! **A pairing.** Who starts it asks the phone's stack for the key it kept (Link Key Request) and shows it to the other
//! side ([`Body::Key`]), or, with none kept, asks for the code (PIN Code Request) and sends it ([`Body::Pair`]). The other
//! side asks its own stack for the same thing and compares. With equal codes both stacks are given the same key to keep
//! (Link Key Notification).

use ngfxe_bluetooth::air::{self, Address, Body, Frame};
use ngfxe_bluetooth::hci::{FIRST, LATER, SCAN_PAGE, SLOT_US, error, event, kind, op};
use ngfxe_digest::mix::SplitMix64;
use ngfxe_emu_state::Visit;

use super::{ACCEPT_TIMEOUT, Controller, LINKS, PAGE_TIMEOUT};

/// How long the other side may take over a pairing's step: the link manager's response timeout \[C:doc: part C, 4\].
const ANSWER_US: u64 = 30_000_000;
/// Link Key Notification's type of a key made by a pairing: a combination key \[C:doc: part H:1, 5.2.24\].
const COMBINATION: u8 = 0;

/// Where a link is.
mod stage {
    /// Nowhere: the place is free.
    pub(super) const FREE: u8 = 0;
    /// The phone has asked the other device for it.
    pub(super) const PAGING: u8 = 1;
    /// The other device has asked, and the phone has not answered.
    pub(super) const ASKED: u8 = 2;
    /// Up.
    pub(super) const UP: u8 = 3;
}

/// What a link's pairing waits for.
mod wait {
    /// Nothing.
    pub(super) const NONE: u8 = 0;
    /// The phone's key, to show it.
    pub(super) const OWN_KEY: u8 = 1;
    /// The other side's word on the key shown.
    pub(super) const KEY_SHOWN: u8 = 2;
    /// The phone's code, to send it.
    pub(super) const OWN_CODE: u8 = 3;
    /// The other side's word on the code sent.
    pub(super) const CODE_SENT: u8 = 4;
    /// The phone's key, to compare it with the one shown.
    pub(super) const COMPARE_KEY: u8 = 5;
    /// The phone's code, to compare it with the one sent.
    pub(super) const COMPARE_CODE: u8 = 6;
}

/// Where a link's voice link is.
mod voice {
    /// Nowhere.
    pub(super) const NONE: u8 = 0;
    /// The phone has asked the other device for it.
    pub(super) const ASKING: u8 = 1;
    /// The other device has asked, and the phone has not answered.
    pub(super) const ASKED: u8 = 2;
    /// Up.
    pub(super) const UP: u8 = 3;
}

/// The kind of a link in Connection Request and Connection Complete \[C:doc: part H:1, 5.2.3 and 5.2.4\].
mod carries {
    pub(super) const VOICE: u8 = 0;
    pub(super) const DATA: u8 = 1;
}

/// A link's mode, as Mode Change names it \[C:doc: part H:1, 5.2.20\].
mod mode {
    pub(super) const ACTIVE: u8 = 0;
    pub(super) const SNIFF: u8 = 2;
}

/// A link.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Link {
    /// Where it is ([`stage`]).
    #[state]
    stage: u8,
    /// The other device.
    #[state]
    peer: [u8; 6],
    /// Its link manager's version.
    #[state]
    version: [u8; 5],
    /// Its features.
    #[state]
    features: [u8; 8],
    /// The phone is the link's slave.
    #[state]
    slave: bool,
    /// Its policy settings, kept for the phone.
    #[state]
    policy: u16,
    /// Its supervision timeout, in slots.
    #[state]
    supervision: u16,
    /// The step the question for it ends unanswered; 0 when none is open.
    #[state]
    ask_end: u64,
    /// The step something was last heard on it.
    #[state]
    heard_at: u64,
    /// Its other side was asked for a sign since.
    #[state]
    polled: bool,
    /// What its pairing waits for ([`wait`]).
    #[state]
    wait: u8,
    /// The step that ends unanswered; 0 when it waits for the phone or for nothing.
    #[state]
    wait_end: u64,
    /// The key or the code to compare, or the one sent, padded with zeros.
    #[state]
    secret: [u8; 16],
    /// Encryption was asked for, and the answer is out.
    #[state]
    encrypting: bool,
    /// A change of the roles was.
    #[state]
    switching: bool,
    /// The ACL packets the phone has from it and has not given back.
    #[state]
    pub(super) with_phone: u16,
    /// Where its voice link is ([`voice`]).
    #[state]
    voice: u8,
    /// The step the question for that ends unanswered; 0 when none is open.
    #[state]
    voice_end: u64,
}

impl Link {
    /// A free place.
    pub(super) const NONE: Link = Link {
        stage: stage::FREE,
        peer: [0; 6],
        version: [0; 5],
        features: [0; 8],
        slave: false,
        policy: 0,
        supervision: 0,
        ask_end: 0,
        heard_at: 0,
        polled: false,
        wait: wait::NONE,
        wait_end: 0,
        secret: [0; 16],
        encrypting: false,
        switching: false,
        with_phone: 0,
        voice: voice::NONE,
        voice_end: 0,
    };

    /// Whether the place is free.
    pub(super) const fn is_free(&self) -> bool {
        self.stage == stage::FREE
    }

    const fn is_up(&self) -> bool {
        self.stage == stage::UP
    }

    /// Whether its voice link is up.
    pub(super) const fn has_voice(&self) -> bool {
        self.voice == voice::UP
    }
}

/// A code or a key, padded to 16 bytes.
fn padded(bytes: &[u8]) -> [u8; 16] {
    core::array::from_fn(|i| bytes.get(i).copied().unwrap_or(0))
}

/// The handle of the link at place `i`.
const fn handle(i: usize) -> u16 {
    1 + i as u16
}

/// The handle of its voice link.
const fn voice_handle(i: usize) -> u16 {
    handle(LINKS + i)
}

impl Controller {
    /// The place of the link with `peer`, whatever its stage.
    pub(super) fn link_with(&self, peer: Address) -> Option<usize> {
        self.links.iter().position(|l| !l.is_free() && l.peer == peer)
    }

    /// The place of the link `h` that is up; the flags above a handle's twelve bits don't count.
    fn place(&self, h: u16) -> Option<usize> {
        let i = usize::from(h & 0x0FFF).checked_sub(1)?;
        self.links.get(i).filter(|l| l.is_up()).map(|_| i)
    }

    /// The link `h` that is up.
    pub(super) fn link_of(&mut self, h: u16) -> Option<&mut Link> {
        self.place(h).map(|i| &mut self.links[i])
    }

    /// The next step the link at `i` has work at.
    pub(super) fn link_due(&self, i: usize) -> u64 {
        let l = &self.links[i];
        let mut at = u64::MAX;
        for t in [l.ask_end, l.wait_end, l.voice_end] {
            if t != 0 {
                at = at.min(t);
            }
        }
        if l.is_up() {
            let silence = if l.polled {
                self.supervision(i)
            } else {
                self.steps(air::POLL_US)
            };
            at = at.min(l.heard_at + silence);
        }
        at
    }

    /// What is due on the links by `now`.
    pub(super) fn links_advance(&mut self, now: u64) {
        for i in 0..LINKS {
            let l = self.links[i];
            if self.link_due(i) > now {
                continue;
            }
            if l.ask_end != 0 && now >= l.ask_end {
                if l.stage == stage::PAGING {
                    self.link_failed(i, error::PAGE_TIMEOUT);
                } else {
                    self.say(l.peer, Body::Refuse(error::HOST_TIMEOUT));
                    self.link_failed(i, error::HOST_TIMEOUT);
                }
                continue;
            }
            if l.wait_end != 0 && now >= l.wait_end {
                self.pairing_failed(i, error::ANSWER_TIMEOUT);
            }
            if l.voice_end != 0 && now >= l.voice_end {
                if l.voice == voice::ASKED {
                    self.say(l.peer, Body::VoiceIs(error::HOST_TIMEOUT));
                    self.voice_answered(i, error::HOST_TIMEOUT);
                } else {
                    self.voice_answered(i, error::ANSWER_TIMEOUT);
                }
            }
            if !l.is_up() {
                continue;
            }
            if now >= l.heard_at + self.supervision(i) {
                self.say(l.peer, Body::Detach(error::CONNECTION_TIMEOUT));
                self.link_lost(i, error::CONNECTION_TIMEOUT, now);
            } else if !l.polled && now >= l.heard_at + self.steps(air::POLL_US) {
                self.links[i].polled = true;
                self.say(l.peer, Body::Poll);
            }
        }
    }

    /// The silence after which the link at `i` is lost: its timeout, at least as long as the other side has to answer.
    fn supervision(&self, i: usize) -> u64 {
        self.steps(match self.links[i].supervision {
            0 => u64::MAX / self.step_hz.max(1),
            slots => (u64::from(slots) * SLOT_US).max(air::SUPERVISION_US),
        })
    }

    // --- a link's beginning and end ---------------------------------------------------------------------------------

    /// Connection Complete for the link at `i`, or for its voice link: what it `carries`.
    fn connection_complete(&mut self, i: usize, carries: u8, status: u8) {
        let peer = self.links[i].peer;
        let h = match (status, carries) {
            (error::NONE, carries::DATA) => handle(i),
            (error::NONE, _) => voice_handle(i),
            _ => 0,
        };
        // no encryption
        self.event(
            event::CONNECTION_COMPLETE,
            &[&[status], &h.to_le_bytes(), &peer, &[carries, 0]],
        );
    }

    /// Disconnection Complete for the link or the voice link `h`.
    fn disconnected(&mut self, h: u16, reason: u8) {
        self.event(
            event::DISCONNECTION_COMPLETE,
            &[&[error::NONE], &h.to_le_bytes(), &[reason]],
        );
    }

    /// The question for the link at `i` has come to nothing.
    fn link_failed(&mut self, i: usize, status: u8) {
        self.connection_complete(i, carries::DATA, status);
        self.links[i] = Link::NONE;
    }

    /// The link at `i` is up.
    fn link_up(&mut self, i: usize, slave: bool, now: u64) {
        let l = &mut self.links[i];
        (l.stage, l.slave, l.ask_end) = (stage::UP, slave, 0);
        (l.heard_at, l.polled) = (now, false);
        l.supervision = (air::SUPERVISION_US / SLOT_US) as u16;
        self.connection_complete(i, carries::DATA, error::NONE);
    }

    /// The link at `i` is down: what it had under way ends, its voice and its data with it.
    fn link_lost(&mut self, i: usize, reason: u8, now: u64) {
        self.voice_lost(i, reason);
        self.pairing_failed(i, reason);
        self.disconnected(handle(i), reason);
        self.links[i] = Link::NONE;
        // the packets still queued are its phone's again
        self.drop_data(handle(i), now);
    }

    // --- voice ------------------------------------------------------------------------------------------------------

    /// The question for the voice link of the link at `i` has its answer.
    fn voice_answered(&mut self, i: usize, status: u8) {
        let l = &mut self.links[i];
        l.voice = if status == error::NONE { voice::UP } else { voice::NONE };
        l.voice_end = 0;
        self.connection_complete(i, carries::VOICE, status);
    }

    /// The voice link of the link at `i` is down, or the question for it over.
    fn voice_lost(&mut self, i: usize, reason: u8) {
        match self.links[i].voice {
            voice::UP => self.disconnected(voice_handle(i), reason),
            voice::ASKING => self.connection_complete(i, carries::VOICE, reason),
            // the phone's answer finds no connection
            _ => {}
        }
        (self.links[i].voice, self.links[i].voice_end) = (voice::NONE, 0);
    }

    /// The link whose voice link `h` is up.
    fn voice_place(&self, h: u16) -> Option<usize> {
        (0..LINKS).find(|&i| voice_handle(i) == h & 0x0FFF && self.links[i].has_voice())
    }

    /// The phone asks for a voice link beside the link `h`; the status. One at a time: a module has one set of voice pins.
    fn add_voice(&mut self, h: u16, now: u64) -> u8 {
        let Some(i) = self.place(h) else {
            return error::NO_CONNECTION;
        };
        if self.links.iter().any(|l| l.voice != voice::NONE) {
            return error::MAX_VOICE;
        }
        self.links[i].voice = voice::ASKING;
        self.links[i].voice_end = now + self.steps(ANSWER_US);
        self.say(self.links[i].peer, Body::Voice);
        error::NONE
    }

    /// The other side of the link at `i` asks for a voice link.
    fn voice_asked(&mut self, i: usize, now: u64) {
        let peer = self.links[i].peer;
        if self.links.iter().any(|l| l.voice != voice::NONE) {
            return self.say(peer, Body::VoiceIs(error::LIMITED_RESOURCES));
        }
        self.links[i].voice = voice::ASKED;
        self.links[i].voice_end = now + self.timeout(ACCEPT_TIMEOUT);
        // of no known class: its link told it, and no phone's stack here asks again
        self.event(event::CONNECTION_REQUEST, &[&peer, &[0, 0, 0], &[carries::VOICE]]);
    }

    // --- data -------------------------------------------------------------------------------------------------------

    /// Data from the phone: handle and flags, and the bytes. It waits its turn on the air.
    pub(super) fn data(&mut self, h: u16, data: &[u8], now: u64) {
        if self.place(h).is_none() || !self.out.put_packet(&[&h.to_le_bytes(), data]) {
            self.n_dropped += 1;
            return;
        }
        if self.out_at == 0 {
            self.out_at = now + self.steps(air::air_us(data.len()));
        }
    }

    /// The packet at the front of the queue has crossed the air, and the next goes out.
    pub(super) fn sent(&mut self, now: u64) {
        let mut b = [0; 2 + air::DATA_MAX];
        let n = self.out.take_packet(&mut b);
        let (h, data) = (u16::from_le_bytes([b[0], b[1]]), &b[2..n.max(2)]);
        if let Some(i) = self.place(h) {
            let first = (h >> 12) as u8 & 3 != LATER;
            self.say(self.links[i].peer, Body::Data { first, bytes: data });
            self.event(event::COMPLETED_PACKETS, &[&[1], &handle(i).to_le_bytes(), &[1, 0]]);
        }
        self.next_out(now);
    }

    /// The time the packet at the front takes.
    fn next_out(&mut self, now: u64) {
        let n = self.out.packet_len();
        self.out_at = if n == 0 {
            0
        } else {
            now + self.steps(air::air_us(n - 2))
        };
    }

    /// The packets of link `h` out of the queue: each packet goes through it once.
    fn drop_data(&mut self, h: u16, now: u64) {
        let mut b = [0; 2 + air::DATA_MAX];
        let mut left = self.out.len();
        let mut front = false;
        while left > 0 {
            let whole = left == self.out.len();
            let n = self.out.take_packet(&mut b);
            left = left.saturating_sub(2 + n);
            if u16::from_le_bytes([b[0], b[1]]) & 0x0FFF != h {
                self.out.put_packet(&[&b[..n]]);
            } else if whole {
                front = true;
            }
        }
        if front {
            self.next_out(now);
        }
    }

    // --- pairing ----------------------------------------------------------------------------------------------------

    /// What the link at `i` waited for in its pairing has failed: the phone hears of it when it was the phone's.
    fn pairing_failed(&mut self, i: usize, status: u8) {
        let l = &mut self.links[i];
        let was = core::mem::replace(&mut l.wait, wait::NONE);
        l.wait_end = 0;
        if matches!(was, wait::OWN_KEY | wait::KEY_SHOWN | wait::OWN_CODE | wait::CODE_SENT) {
            self.authenticated(i, status);
        }
    }

    /// Authentication Complete for the link at `i`.
    fn authenticated(&mut self, i: usize, status: u8) {
        let l = &mut self.links[i];
        (l.wait, l.wait_end) = (wait::NONE, 0);
        self.event(event::AUTHENTICATION_COMPLETE, &[&[status], &handle(i).to_le_bytes()]);
    }

    /// The link at `i` waits for the other side.
    fn wait_for_peer(&mut self, i: usize, what: u8, now: u64) {
        self.links[i].wait = what;
        self.links[i].wait_end = now + self.steps(ANSWER_US);
    }

    /// The phone is asked for the key it keeps with the other side of the link at `i`.
    fn ask_key(&mut self, i: usize, what: u8) {
        self.links[i].wait = what;
        let peer = self.links[i].peer;
        self.event(event::LINK_KEY_REQUEST, &[&peer]);
    }

    /// The phone is asked for the code, and the other side told that it is.
    fn ask_code(&mut self, i: usize, what: u8) {
        self.links[i].wait = what;
        let peer = self.links[i].peer;
        self.event(event::PIN_REQUEST, &[&peer]);
        self.say(peer, Body::CodeAsked);
    }

    /// The phone has the key it keeps with the link at `i`, or none.
    fn own_key(&mut self, i: usize, key: Option<[u8; 16]>, now: u64) {
        let l = self.links[i];
        match (l.wait, key) {
            (wait::OWN_KEY, Some(key)) => {
                self.say(l.peer, Body::Key(key));
                self.wait_for_peer(i, wait::KEY_SHOWN, now);
            }
            (wait::OWN_KEY, None) => self.ask_code(i, wait::OWN_CODE),
            (wait::COMPARE_KEY, key) => {
                self.links[i].wait = wait::NONE;
                self.say(
                    l.peer,
                    match key {
                        Some(k) if k == l.secret => Body::KeyOk,
                        Some(_) => Body::No(error::AUTHENTICATION),
                        None => Body::No(error::KEY_MISSING),
                    },
                );
            }
            _ => {}
        }
    }

    /// The person has entered the code for the link at `i`, or would not.
    fn own_code(&mut self, i: usize, code: Option<&[u8]>, now: u64) {
        let l = self.links[i];
        match (l.wait, code) {
            (wait::OWN_CODE, Some(code)) => {
                self.say(l.peer, Body::Pair(code));
                self.wait_for_peer(i, wait::CODE_SENT, now);
            }
            (wait::OWN_CODE, None) => self.authenticated(i, error::KEY_MISSING),
            (wait::COMPARE_CODE, code) => {
                self.links[i].wait = wait::NONE;
                match code {
                    Some(c) if padded(c) == l.secret => {
                        let key = self.make_key(l.peer, now);
                        self.say(l.peer, Body::Paired(key));
                        self.key_made(l.peer, key);
                    }
                    Some(_) => self.say(l.peer, Body::No(error::AUTHENTICATION)),
                    None => self.say(l.peer, Body::No(error::PAIRING_NOT_ALLOWED)),
                }
            }
            _ => {}
        }
    }

    /// Link Key Notification: the key both sides keep from now on.
    fn key_made(&mut self, peer: Address, key: [u8; 16]) {
        self.event(event::LINK_KEY_NOTIFICATION, &[&peer, &key, &[COMBINATION]]);
    }

    /// A number for a new pairing: another each time, the same in every run.
    fn make_key(&mut self, peer: Address, now: u64) -> [u8; 16] {
        self.keys = self.keys.wrapping_add(1);
        let word = |a: Address| u64::from_le_bytes([a[0], a[1], a[2], a[3], a[4], a[5], 0, 0]);
        let mut g = SplitMix64(word(self.address) ^ word(peer).rotate_left(16) ^ now ^ (u64::from(self.keys) << 48));
        let (a, b) = (g.next_u64().to_le_bytes(), g.next_u64().to_le_bytes());
        core::array::from_fn(|i| if i < 8 { a[i] } else { b[i - 8] })
    }

    // --- the phone's commands on links ------------------------------------------------------------------------------

    /// A command on a link or for one.
    pub(super) fn link_command(&mut self, opcode: u16, params: &[u8], now: u64) {
        const OK: &[u8] = &[error::NONE];
        let at = |i: usize| params.get(i).copied().unwrap_or(0);
        let word = |i: usize| u16::from_le_bytes([at(i), at(i + 1)]);
        let peer: Address = core::array::from_fn(at);
        match opcode {
            op::CREATE_CONNECTION => {
                let free = self.links.iter().position(Link::is_free);
                match (self.link_with(peer), free) {
                    (Some(_), _) => self.status(opcode, error::CONNECTION_EXISTS),
                    (None, None) => self.status(opcode, error::MAX_CONNECTIONS),
                    (None, Some(i)) => {
                        self.links[i] = Link {
                            stage: stage::PAGING,
                            peer,
                            ask_end: now + self.timeout(PAGE_TIMEOUT),
                            ..Link::NONE
                        };
                        self.status(opcode, error::NONE);
                        self.page(peer);
                    }
                }
            }
            op::ACCEPT_CONNECTION | op::REJECT_CONNECTION => {
                let with = self.link_with(peer);
                if let Some(i) = with.filter(|&i| self.links[i].voice == voice::ASKED) {
                    let answer = if opcode == op::REJECT_CONNECTION {
                        at(6)
                    } else {
                        error::NONE
                    };
                    self.status(opcode, error::NONE);
                    self.say(peer, Body::VoiceIs(answer));
                    return self.voice_answered(i, answer);
                }
                let Some(i) = with.filter(|&i| self.links[i].stage == stage::ASKED) else {
                    return self.status(opcode, error::NO_CONNECTION);
                };
                self.status(opcode, error::NONE);
                if opcode == op::REJECT_CONNECTION {
                    self.say(peer, Body::Refuse(at(6)));
                    self.link_failed(i, at(6));
                    return;
                }
                let master = at(6) == 0;
                self.say(
                    peer,
                    Body::Accept {
                        version: self.lmp_version(),
                        features: self.features,
                        master,
                    },
                );
                if master {
                    self.event(event::ROLE_CHANGE, &[OK, &peer, &[0]]);
                }
                self.link_up(i, !master, now);
            }
            op::ADD_SCO => {
                let status = self.add_voice(word(0), now);
                self.status(opcode, status);
            }
            op::DISCONNECT | op::CHANGE_PACKET_TYPE if self.voice_place(word(0)).is_some() => {
                self.status(opcode, error::NONE);
                if let Some(i) = self.voice_place(word(0)).filter(|_| opcode == op::DISCONNECT) {
                    self.say(self.links[i].peer, Body::VoiceEnd(at(2)));
                    self.voice_lost(i, error::LOCAL_ENDED);
                } else {
                    self.event(
                        event::PACKET_TYPE_CHANGED,
                        &[OK, &word(0).to_le_bytes(), &[at(2), at(3)]],
                    );
                }
            }
            op::LINK_KEY_REPLY | op::LINK_KEY_NEGATIVE => {
                self.complete(opcode, &[OK, &peer]);
                if let Some(i) = self.link_with(peer) {
                    let key = (opcode == op::LINK_KEY_REPLY).then(|| core::array::from_fn(|k| at(6 + k)));
                    self.own_key(i, key, now);
                }
            }
            op::PIN_REPLY | op::PIN_NEGATIVE => {
                self.complete(opcode, &[OK, &peer]);
                if let Some(i) = self.link_with(peer) {
                    let code: [u8; 16] = core::array::from_fn(|k| at(7 + k));
                    let n = usize::from(at(6)).min(16);
                    self.own_code(i, (opcode == op::PIN_REPLY && n > 0).then_some(&code[..n]), now);
                }
            }
            op::SWITCH_ROLE => {
                let Some(i) = self.link_with(peer).filter(|&i| self.links[i].is_up()) else {
                    return self.status(opcode, error::NO_CONNECTION);
                };
                self.status(opcode, error::NONE);
                if self.links[i].slave == (at(6) != 0) {
                    self.event(event::ROLE_CHANGE, &[OK, &peer, &[at(6)]]);
                } else {
                    self.links[i].switching = true;
                    self.say(peer, Body::Role);
                }
            }
            op::DISCONNECT
            | op::CHANGE_PACKET_TYPE
            | op::AUTHENTICATE
            | op::ENCRYPT
            | op::REMOTE_FEATURES
            | op::REMOTE_VERSION
            | op::CLOCK_OFFSET
            | op::SNIFF
            | op::EXIT_SNIFF => {
                let Some(i) = self.place(word(0)) else {
                    return self.status(opcode, error::NO_CONNECTION);
                };
                if opcode == op::AUTHENTICATE && self.links[i].wait != wait::NONE {
                    return self.status(opcode, error::DISALLOWED);
                }
                self.status(opcode, error::NONE);
                self.on_link(opcode, i, at(2), [at(2), at(3)], now);
            }
            op::ROLE_DISCOVERY
            | op::READ_LINK_POLICY
            | op::WRITE_LINK_POLICY
            | op::READ_SUPERVISION
            | op::WRITE_SUPERVISION => {
                let h = word(0).to_le_bytes();
                let Some(l) = self.link_of(word(0)) else {
                    return self.complete(opcode, &[&[error::NO_CONNECTION], &h]);
                };
                match opcode {
                    op::WRITE_LINK_POLICY => l.policy = word(2),
                    op::WRITE_SUPERVISION => l.supervision = word(2),
                    _ => {}
                }
                let (role, policy, supervision) = (u8::from(l.slave), l.policy, l.supervision);
                match opcode {
                    op::ROLE_DISCOVERY => self.complete(opcode, &[OK, &h, &[role]]),
                    op::READ_LINK_POLICY => self.complete(opcode, &[OK, &h, &policy.to_le_bytes()]),
                    op::READ_SUPERVISION => self.complete(opcode, &[OK, &h, &supervision.to_le_bytes()]),
                    _ => self.complete(opcode, &[OK, &h]),
                }
            }
            _ => self.unknown(opcode),
        }
    }

    /// The command `opcode`, its status given, on the link at `i`; `v` and `w` are its first parameter behind the handle,
    /// as a byte and as two.
    fn on_link(&mut self, opcode: u16, i: usize, v: u8, w: [u8; 2], now: u64) {
        const OK: &[u8] = &[error::NONE];
        let l = self.links[i];
        let h = handle(i).to_le_bytes();
        match opcode {
            op::DISCONNECT => {
                self.say(l.peer, Body::Detach(v));
                self.link_lost(i, error::LOCAL_ENDED, now);
            }
            op::CHANGE_PACKET_TYPE => self.event(event::PACKET_TYPE_CHANGED, &[OK, &h, &w]),
            op::AUTHENTICATE => self.ask_key(i, wait::OWN_KEY),
            op::ENCRYPT => {
                self.links[i].encrypting = true;
                self.say(l.peer, Body::Encrypt(v != 0));
            }
            op::REMOTE_FEATURES => self.event(event::REMOTE_FEATURES_COMPLETE, &[OK, &h, &l.features]),
            op::REMOTE_VERSION => self.event(event::REMOTE_VERSION_COMPLETE, &[OK, &h, &l.version]),
            op::CLOCK_OFFSET => self.event(event::CLOCK_OFFSET_COMPLETE, &[OK, &h, &[0, 0]]),
            // the longest interval asked for; the air here knows no mode
            op::SNIFF => self.event(event::MODE_CHANGE, &[OK, &h, &[mode::SNIFF], &w]),
            _ => self.event(event::MODE_CHANGE, &[OK, &h, &[mode::ACTIVE], &[0, 0]]),
        }
    }

    /// The link manager's part of Read Local Version Information's answer: its version, the maker and its revision.
    const fn lmp_version(&self) -> air::Version {
        let v = self.version;
        [v[3], v[4], v[5], v[6], v[7]]
    }

    /// The device `peer` is asked for a link.
    fn page(&mut self, peer: Address) {
        let (class, version, features) = (self.class(), self.lmp_version(), self.features);
        self.say(
            peer,
            Body::Page {
                class,
                version,
                features,
            },
        );
    }

    // --- the air's frames on links ----------------------------------------------------------------------------------

    /// A frame about the link with its sender, or the question for one.
    pub(super) fn link_hears(&mut self, f: &Frame<'_>, now: u64) {
        let peer = f.from;
        let at = self.link_with(peer);
        if let Some(i) = at {
            (self.links[i].heard_at, self.links[i].polled) = (now, false);
        }
        if let Body::Page {
            class,
            version,
            features,
        } = f.body
        {
            self.paged(peer, at, class, (version, features), now);
            return;
        }
        let Some(i) = at else {
            // a side that believes in a link that isn't there
            if matches!(f.body, Body::Data { .. } | Body::Poll) {
                self.say(peer, Body::Detach(error::CONNECTION_TIMEOUT));
            }
            return;
        };
        match (self.links[i].stage, f.body) {
            (
                stage::PAGING,
                Body::Accept {
                    version,
                    features,
                    master,
                },
            ) => {
                (self.links[i].version, self.links[i].features) = (version, features);
                if master {
                    self.event(event::ROLE_CHANGE, &[&[error::NONE], &peer, &[1]]);
                }
                self.link_up(i, master, now);
            }
            (stage::PAGING, Body::Refuse(reason)) => self.link_failed(i, reason),
            (stage::PAGING, Body::Hello) => self.page(peer),
            // it has gone before the phone answered: the phone's answer finds no connection
            (stage::ASKED, Body::Hello | Body::Detach(_)) => self.links[i] = Link::NONE,
            (stage::UP, _) => self.up_hears(i, f, now),
            _ => {}
        }
    }

    /// The device `peer` asks for a link.
    fn paged(&mut self, peer: Address, at: Option<usize>, class: [u8; 3], what: (air::Version, [u8; 8]), now: u64) {
        match at.map(|i| (i, self.links[i].stage)) {
            Some((i, stage::UP)) => {
                self.link_lost(i, error::CONNECTION_TIMEOUT, now);
            }
            Some((_, stage::PAGING)) => return self.say(peer, Body::Refuse(error::CONNECTION_EXISTS)),
            Some(_) => return,
            None => {}
        }
        if self.scan_enable() & SCAN_PAGE == 0 {
            return;
        }
        let Some(i) = self.links.iter().position(Link::is_free) else {
            return self.say(peer, Body::Refuse(error::LIMITED_RESOURCES));
        };
        self.links[i] = Link {
            stage: stage::ASKED,
            peer,
            version: what.0,
            features: what.1,
            ask_end: now + self.timeout(ACCEPT_TIMEOUT),
            ..Link::NONE
        };
        self.event(event::CONNECTION_REQUEST, &[&peer, &class, &[carries::DATA]]);
    }

    /// A frame on the link at `i`, which is up.
    fn up_hears(&mut self, i: usize, f: &Frame<'_>, now: u64) {
        const OK: &[u8] = &[error::NONE];
        let l = self.links[i];
        let h = handle(i).to_le_bytes();
        match f.body {
            Body::Data { first, bytes } => {
                let flag = if first { FIRST } else { LATER };
                let head = (handle(i) | u16::from(flag) << 12).to_le_bytes();
                self.links[i].with_phone += 1;
                self.hand(&[&[kind::ACL], &head, &(bytes.len() as u16).to_le_bytes(), bytes]);
            }
            Body::Poll => self.say(l.peer, Body::Alive),
            Body::Hello => {
                self.link_lost(i, error::CONNECTION_TIMEOUT, now);
            }
            Body::Detach(reason) => {
                self.link_lost(i, reason, now);
            }
            Body::Key(_) | Body::Pair(_) if l.wait != wait::NONE => {
                self.say(l.peer, Body::No(error::AUTHENTICATION));
            }
            Body::Key(key) => {
                self.links[i].secret = key;
                self.ask_key(i, wait::COMPARE_KEY);
            }
            Body::Pair(code) => {
                self.links[i].secret = padded(code);
                self.ask_code(i, wait::COMPARE_CODE);
            }
            Body::KeyOk if l.wait == wait::KEY_SHOWN => self.authenticated(i, error::NONE),
            Body::Paired(key) if l.wait == wait::CODE_SENT => {
                self.key_made(l.peer, key);
                self.authenticated(i, error::NONE);
            }
            Body::No(reason) => self.pairing_failed(i, reason),
            Body::Encrypt(on) => {
                self.say(l.peer, Body::EncryptIs(on));
                self.event(event::ENCRYPTION_CHANGE, &[OK, &h, &[u8::from(on)]]);
            }
            Body::EncryptIs(on) if l.encrypting => {
                self.links[i].encrypting = false;
                self.event(event::ENCRYPTION_CHANGE, &[OK, &h, &[u8::from(on)]]);
            }
            Body::Role => {
                self.links[i].slave = !l.slave;
                self.say(l.peer, Body::RoleIs(error::NONE));
                self.event(event::ROLE_CHANGE, &[OK, &l.peer, &[u8::from(!l.slave)]]);
            }
            Body::RoleIs(status) if l.switching => {
                let slave = l.slave != (status == error::NONE);
                (self.links[i].switching, self.links[i].slave) = (false, slave);
                self.event(event::ROLE_CHANGE, &[&[status], &l.peer, &[u8::from(slave)]]);
            }
            Body::Voice => self.voice_asked(i, now),
            Body::VoiceIs(status) if l.voice == voice::ASKING => self.voice_answered(i, status),
            // one it has let go before the phone's answer finds no connection either
            Body::VoiceEnd(reason) if l.voice != voice::ASKING => self.voice_lost(i, reason),
            _ => {}
        }
    }
}
