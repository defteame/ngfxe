// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth controller as a phone's stack meets it: its switch-on, an empty room, and two of them in one room:
//! search and name, a link asked for, refused, taken and lost, data with both flow controls, a pairing with equal and
//! with other codes and the key kept from it, the roles and modes, and the section.

use ngfxe_bluetooth::air::{self, Body, DATA_MAX, EVERYONE, Frame, QUIET};
use ngfxe_bluetooth::hci::{error, event, op};
use ngfxe_emu_state::{load, save};
use ngfxe_part_wireless::{Controller, ControllerConfig};

const HZ: u64 = 26_000_000;
const MS: u64 = HZ / 1000;
const A: [u8; 6] = [1, 0, 0, 0xA, 0, 0];
const B: [u8; 6] = [2, 0, 0, 0xB, 0, 0];
const VERSION: [u8; 8] = [1, 0, 7, 1, 10, 0, 7, 0];
const FEATURES: [u8; 8] = [0xFF, 0xFF, 5, 0, 0, 0, 0, 0];
/// The general inquiry access code.
const GIAC: [u8; 3] = [0x33, 0x8B, 0x9E];

fn config(address: [u8; 6]) -> ControllerConfig {
    ControllerConfig {
        step_hz: HZ,
        address,
        buffers: (339, 64, 8, 8),
        version: VERSION,
        features: FEATURES,
        counts_answers: false,
    }
}

/// One phone's side: its controller, the bytes on their way to it, and the packets it was handed.
struct Side {
    c: Controller,
    air: Vec<u8>,
    got: Vec<Vec<u8>>,
    /// The phone takes nothing.
    asleep: bool,
}

impl Side {
    fn new(address: [u8; 6]) -> Side {
        Side {
            c: Controller::new(config(address)),
            air: Vec::new(),
            got: Vec::new(),
            asleep: false,
        }
    }

    fn collect(&mut self) {
        let mut b = [0; 400];
        while !self.asleep && self.c.next_len() > 0 {
            let want = self.c.next_len();
            let n = self.c.to_host(&mut b);
            assert_eq!(n, want);
            self.got.push(b[..n].to_vec());
        }
    }

    /// What it was handed since the last time, its commands' answers aside.
    fn events(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.got)
            .into_iter()
            .filter(|p| !matches!(p[..], [4, event::COMMAND_COMPLETE | event::COMMAND_STATUS, ..]))
            .collect()
    }
}

/// Two controllers and the time.
struct Room {
    now: u64,
    a: Box<Side>,
    b: Box<Side>,
    /// The two hear each other.
    near: bool,
}

/// An event packet.
fn ev(code: u8, parts: &[&[u8]]) -> Vec<u8> {
    let p = parts.concat();
    [&[4, code, p.len() as u8], &p[..]].concat()
}

/// An ACL packet of the link `handle`.
fn acl(handle: u16, flag: u16, data: &[u8]) -> Vec<u8> {
    let head = [handle | flag << 12, data.len() as u16].map(u16::to_le_bytes);
    [&[2], head.as_flattened(), data].concat()
}

impl Room {
    fn new() -> Room {
        Room {
            now: 1,
            a: Box::new(Side::new(A)),
            b: Box::new(Side::new(B)),
            near: true,
        }
    }

    /// Both listening: seen and connectable.
    fn open() -> Room {
        let mut r = Room::new();
        for on_a in [true, false] {
            r.ok(on_a, op::WRITE_SCAN_ENABLE, &[3]);
        }
        r
    }

    /// Both with a link between them that A has asked for.
    fn linked() -> Room {
        let mut r = Room::open();
        r.send(true, op::CREATE_CONNECTION, &create(B));
        r.run(10);
        r.send(false, op::ACCEPT_CONNECTION, &[&A[..], &[1]].concat());
        r.run(10);
        assert_eq!(
            r.a.events(),
            [ev(event::CONNECTION_COMPLETE, &[&[0, 1, 0], &B, &[1, 0]])]
        );
        assert_eq!(
            r.b.events(),
            [
                ev(event::CONNECTION_REQUEST, &[&A, &[0, 0, 0], &[1]]),
                ev(event::CONNECTION_COMPLETE, &[&[0, 1, 0], &A, &[1, 0]]),
            ]
        );
        r
    }

    fn side(&mut self, a: bool) -> &mut Side {
        if a { &mut self.a } else { &mut self.b }
    }

    /// A command, unanswered yet.
    fn send(&mut self, a: bool, opcode: u16, params: &[u8]) {
        let packet = [&[1], &opcode.to_le_bytes()[..], &[params.len() as u8], params].concat();
        let now = self.now;
        self.side(a).c.from_host(&packet, now);
    }

    /// A command answered at once with Command Complete: what it returns.
    fn ask(&mut self, a: bool, opcode: u16, params: &[u8]) -> Vec<u8> {
        self.side(a).collect();
        self.send(a, opcode, params);
        let mut b = [0; 400];
        let n = self.side(a).c.to_host(&mut b);
        let [l, h] = opcode.to_le_bytes();
        assert_eq!(
            b[..6],
            [4, event::COMMAND_COMPLETE, n as u8 - 3, 1, l, h],
            "{opcode:#06X}"
        );
        b[6..n].to_vec()
    }

    /// A command answered at once with Command Complete and no error.
    fn ok(&mut self, a: bool, opcode: u16, params: &[u8]) {
        assert_eq!(self.ask(a, opcode, params)[0], error::NONE, "{opcode:#06X}");
    }

    /// `ms` milliseconds, each controller called at its due steps and when bytes have come for it.
    fn run(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        loop {
            let mut moved = false;
            for s in [&mut self.a, &mut self.b] {
                let took = s.c.air_in(&s.air[..s.air.len().min(64)]);
                s.air.drain(..took);
                if s.c.due() <= self.now {
                    s.c.advance(self.now);
                    moved = true;
                }
                let got = s.got.len();
                s.collect();
                moved |= took > 0 || s.got.len() > got;
            }
            for a in [true, false] {
                let mut b = [0; 1024];
                let n = self.side(a).c.air_out(&mut b);
                moved |= n > 0;
                if self.near {
                    self.side(!a).air.extend(&b[..n]);
                }
            }
            if moved {
                continue;
            }
            let next = self.a.c.due().min(self.b.c.due());
            assert!(next > self.now, "a due step passed by");
            if next > end {
                break;
            }
            self.now = next;
        }
        self.now = end;
    }
}

/// Create Connection's parameters.
fn create(to: [u8; 6]) -> Vec<u8> {
    [&to[..], &[0x18, 0xCC, 1, 0, 0, 0, 1]].concat()
}

#[test]
fn a_phones_switch_on() {
    let mut r = Room::new();
    r.ok(true, op::RESET, &[]);
    assert_eq!(r.ask(true, op::READ_BD_ADDR, &[]), [&[0], &A[..]].concat());
    assert_eq!(r.ask(true, op::READ_BUFFER_SIZE, &[]), [0, 0x53, 1, 64, 8, 0, 8, 0]);
    assert_eq!(r.ask(true, op::READ_LOCAL_VERSION, &[]), [&[0], &VERSION[..]].concat());
    assert_eq!(
        r.ask(true, op::READ_LOCAL_FEATURES, &[]),
        [&[0], &FEATURES[..]].concat()
    );
    assert_eq!(r.ask(true, op::READ_COUNTRY_CODE, &[]), [0, 0]);
    r.ok(true, op::HOST_FLOW_CONTROL, &[1]);
    r.ok(true, op::HOST_BUFFER_SIZE, &[0xA0, 2, 32, 32, 0, 0, 0]);
    // a setting written is read back, and a reset forgets it
    for (read, v, default) in [
        (op::READ_ACCEPT_TIMEOUT, &[0xA1, 0x20][..], &[0xA0, 0x1F][..]),
        (op::READ_PAGE_TIMEOUT, &[0x00, 0x80], &[0, 0x20]),
        (op::READ_CLASS_OF_DEVICE, &[0x04, 0x02, 0x50], &[0; 3]),
        (op::READ_SCAN_ENABLE, &[3], &[0]),
        (op::READ_AUTHENTICATION, &[1], &[0]),
        (op::READ_VOICE_SETTING, &[0x40, 1], &[0x60, 0]),
        (op::READ_PAGE_SCAN_MODE, &[1], &[0]),
    ] {
        assert_eq!(r.ask(true, read, &[]), [&[0], default].concat(), "{read:#06X}");
        assert_eq!(r.ask(true, read + 1, v), [0]);
        assert_eq!(r.ask(true, read, &[]), [&[0], v].concat(), "{read:#06X}");
        r.ok(true, op::RESET, &[]);
        assert_eq!(r.ask(true, read, &[]), [&[0], default].concat(), "{read:#06X}");
    }
    // the name, NUL-padded
    let mut name = b"Nokia".to_vec();
    name.resize(248, 0);
    r.ok(true, op::WRITE_LOCAL_NAME, &name);
    assert_eq!(r.ask(true, op::READ_LOCAL_NAME, &[]), [&[0], &name[..]].concat());
    assert_eq!(r.a.c.local_name(), b"Nokia");
    // the codes it is searched with
    assert_eq!(r.ask(true, op::READ_IAC_COUNT, &[]), [0, 2]);
    r.ok(true, op::WRITE_CURRENT_IAC_LAP, &[2, 0x33, 0x8B, 0x9E, 0, 0x8B, 0x9E]);
    assert_eq!(
        r.ask(true, op::READ_CURRENT_IAC_LAP, &[]),
        [0, 2, 0x33, 0x8B, 0x9E, 0, 0x8B, 0x9E]
    );
    assert_eq!((r.a.c.n_unknown, r.a.c.n_dropped, r.a.c.active()), (0, 0, false));
    assert_eq!(r.a.c.due(), u64::MAX, "nothing to do by itself");
}

/// On the air by the phone's own doing alone: its scans or its search, not its settings.
#[test]
fn on_the_air_once_the_phone_is() {
    let mut r = Room::new();
    r.ok(true, op::RESET, &[]);
    r.ok(true, op::WRITE_LOCAL_NAME, b"Nokia");
    r.ok(true, op::WRITE_CLASS_OF_DEVICE, &[0x04, 0x02, 0x50]);
    assert!(!r.a.c.on_air());
    for (scans, on) in [(2, true), (0, false), (3, true), (0, false)] {
        r.ok(true, op::WRITE_SCAN_ENABLE, &[scans]);
        assert_eq!(r.a.c.on_air(), on, "scans {scans}");
    }
    r.send(true, op::INQUIRY, &[0x33, 0x8B, 0x9E, 1, 0]);
    assert!(r.a.c.on_air(), "it looks for others");
    r.run(1_280);
    assert!(!r.a.c.on_air());
}

#[test]
fn what_it_does_not_know() {
    let mut r = Room::new();
    assert_eq!(r.ask(true, 0x0C01, &[0xFF; 8]), [error::UNKNOWN_COMMAND]);
    assert_eq!(r.a.c.n_unknown, 1);
    // cut short, voice, a link that isn't there
    for p in [
        &[1, 3][..],
        &[1, 0x13, 0x0C, 5, 1],
        &[3, 1, 0, 0],
        &[],
        &acl(1, 2, &[1]),
    ] {
        r.a.c.from_host(p, 1);
    }
    assert_eq!((r.a.c.n_dropped, r.a.c.next_len()), (5, 0));
}

#[test]
fn an_empty_room() {
    let mut r = Room::open();
    r.near = false;
    r.send(true, op::INQUIRY, &[0x33, 0x8B, 0x9E, 2, 0]);
    r.send(true, op::REMOTE_NAME, &[&B[..], &[1, 0, 0, 0]].concat());
    r.send(true, op::CREATE_CONNECTION, &create(B));
    assert!(r.a.c.active());
    r.run(2_559);
    assert_eq!(r.a.events(), [[0; 0]; 0], "both still under way");
    r.run(1);
    assert_eq!(r.a.events(), [ev(event::INQUIRY_COMPLETE, &[&[0]])]);
    // the page timeout, 0x2000 slots
    r.run(2_560);
    assert_eq!(
        r.a.events(),
        [
            ev(event::REMOTE_NAME_COMPLETE, &[&[error::PAGE_TIMEOUT], &B, &[0; 248]]),
            ev(event::CONNECTION_COMPLETE, &[&[error::PAGE_TIMEOUT, 0, 0], &B, &[1, 0]]),
        ]
    );
    assert_eq!((r.a.c.active(), r.a.c.due()), (false, u64::MAX));
}

#[test]
fn a_search_and_a_name() {
    let mut r = Room::open();
    r.ok(false, op::WRITE_CLASS_OF_DEVICE, &[0x0C, 0x02, 0x50]);
    r.ok(false, op::WRITE_LOCAL_NAME, b"Other");
    r.send(true, op::INQUIRY, &[0x33, 0x8B, 0x9E, 4, 0]);
    r.run(10_000);
    assert_eq!(
        r.a.events(),
        [
            ev(
                event::INQUIRY_RESULT,
                &[&[1], &B, &[1, 0, 0], &[0x0C, 0x02, 0x50], &[0, 0]]
            ),
            ev(event::INQUIRY_COMPLETE, &[&[0]]),
        ],
        "named once, however often it answers"
    );
    // enough with one
    r.send(true, op::INQUIRY, &[0x33, 0x8B, 0x9E, 4, 1]);
    r.run(10);
    assert_eq!(r.a.events().len(), 2);
    r.send(true, op::REMOTE_NAME, &[&B[..], &[1, 0, 0, 0]].concat());
    r.run(10);
    let mut name = b"Other".to_vec();
    name.resize(248, 0);
    assert_eq!(r.a.events(), [ev(event::REMOTE_NAME_COMPLETE, &[&[0], &B, &name])]);
    // hidden, still connectable; then neither
    for (scan, answers) in [(2, true), (0, false)] {
        r.ok(false, op::WRITE_SCAN_ENABLE, &[scan]);
        r.send(true, op::INQUIRY, &[0x33, 0x8B, 0x9E, 1, 0]);
        r.run(1_280);
        assert_eq!(r.a.events(), [ev(event::INQUIRY_COMPLETE, &[&[0]])]);
        r.send(true, op::REMOTE_NAME, &[&B[..], &[1, 0, 0, 0]].concat());
        r.run(5_120);
        assert_eq!(r.a.events()[0][3], if answers { 0 } else { error::PAGE_TIMEOUT });
    }
    // another code than those it listens for
    r.ok(false, op::WRITE_SCAN_ENABLE, &[3]);
    r.send(true, op::INQUIRY, &[0x00, 0x8B, 0x9E, 1, 0]);
    r.run(1_280);
    assert_eq!(r.a.events().len(), 1);
    // a search called off
    r.send(true, op::INQUIRY, &[&GIAC[..], &[4, 0]].concat());
    r.ok(true, op::INQUIRY_CANCEL, &[]);
    r.run(10_000);
    assert_eq!(r.a.events(), [[0; 0]; 0]);
}

/// A search ends with its status alone, or with the number of its answers after it where the module says so.
#[test]
fn a_search_s_end_in_the_module_s_form() {
    for (counts, near, end) in [(false, true, &[0][..]), (true, true, &[0, 1]), (true, false, &[0, 0])] {
        let mut r = Room::open();
        r.near = near;
        r.a.c = Controller::new(ControllerConfig {
            counts_answers: counts,
            ..config(A)
        });
        for _ in 0..2 {
            r.send(true, op::INQUIRY, &[&GIAC[..], &[1, 0]].concat());
            r.run(1_280);
            assert_eq!(r.a.events().last(), Some(&ev(event::INQUIRY_COMPLETE, &[end])));
            // the module's form outlives a reset
            r.ok(true, op::RESET, &[]);
        }
    }
}

#[test]
fn a_link_refused_and_unanswered() {
    let mut r = Room::open();
    r.send(true, op::CREATE_CONNECTION, &create(B));
    r.run(10);
    r.send(false, op::REJECT_CONNECTION, &[&A[..], &[0x0F]].concat());
    r.run(10);
    assert_eq!(
        r.a.events(),
        [ev(event::CONNECTION_COMPLETE, &[&[0x0F, 0, 0], &B, &[1, 0]])]
    );
    assert_eq!(
        r.b.events()[1],
        ev(event::CONNECTION_COMPLETE, &[&[0x0F, 0, 0], &A, &[1, 0]])
    );
    // nobody answers: the page ends before the accept timeout does
    r.ok(true, op::WRITE_PAGE_TIMEOUT, &[0, 0x40]);
    r.send(true, op::CREATE_CONNECTION, &create(B));
    r.run(5_100);
    assert_eq!(
        r.a.events(),
        [ev(
            event::CONNECTION_COMPLETE,
            &[&[error::HOST_TIMEOUT, 0, 0], &B, &[1, 0]]
        )]
    );
    assert_eq!(r.b.events()[1][3], error::HOST_TIMEOUT);
    assert!(!r.a.c.active() && !r.b.c.active());
}

#[test]
fn a_link_ends_from_either_side() {
    for by_a in [true, false] {
        let mut r = Room::linked();
        r.send(by_a, op::DISCONNECT, &[1, 0, error::USER_ENDED]);
        r.run(10);
        let (own, other) = (
            ev(event::DISCONNECTION_COMPLETE, &[&[0, 1, 0, 0x16]]),
            ev(event::DISCONNECTION_COMPLETE, &[&[0, 1, 0, 0x13]]),
        );
        assert_eq!(r.side(by_a).events(), [own]);
        assert_eq!(r.side(!by_a).events(), [other]);
        assert!(!r.a.c.active() && !r.b.c.active());
        r.send(by_a, op::DISCONNECT, &[1, 0, 0x13]);
        assert_eq!(r.side(by_a).c.next_len(), 7);
        r.side(by_a).collect();
        assert_eq!(r.side(by_a).got.pop().unwrap()[3], error::NO_CONNECTION);
    }
}

#[test]
fn a_link_with_a_silent_side_is_lost() {
    let mut r = Room::linked();
    r.run(60_000);
    assert_eq!(r.a.events(), [[0; 0]; 0], "asked after, and answered");
    r.near = false;
    r.run(30_000);
    let lost = ev(event::DISCONNECTION_COMPLETE, &[&[0, 1, 0, error::CONNECTION_TIMEOUT]]);
    assert_eq!(r.a.events(), [&lost[..]]);
    assert_eq!(r.b.events(), [&lost[..]]);
    // and one whose side has started again
    let mut r = Room::linked();
    r.ok(false, op::RESET, &[]);
    r.run(10);
    assert_eq!(r.a.events(), [&lost[..]]);
}

#[test]
fn data_both_ways_and_the_credits() {
    let mut r = Room::linked();
    // eight packets fill the module's room; each comes back once it has crossed: 3.75 ms
    let sent: Vec<Vec<u8>> = (0..8u8)
        .map(|k| acl(1, if k == 0 { 2 } else { 1 }, &[k; DATA_MAX]))
        .collect();
    for p in &sent {
        r.a.c.from_host(p, r.now);
    }
    r.run(4);
    assert_eq!(r.a.events(), [ev(event::COMPLETED_PACKETS, &[&[1, 1, 0, 1, 0]])]);
    assert_eq!(r.b.events(), sent[..1]);
    r.run(26);
    assert_eq!(r.a.events().len(), 7);
    assert_eq!(r.b.events(), sent[1..]);
    // the other way, a small one: one slot and its answer's
    let small = acl(1, 2, b"hello");
    r.b.c.from_host(&small, r.now);
    r.run(2);
    assert_eq!(r.a.events(), [small]);
    assert_eq!((r.a.c.n_dropped, r.b.c.n_dropped), (0, 0));
}

#[test]
fn the_phones_own_flow_control() {
    let mut r = Room::linked();
    r.ok(false, op::HOST_FLOW_CONTROL, &[1]);
    r.ok(false, op::HOST_BUFFER_SIZE, &[0xA0, 2, 32, 2, 0, 0, 0]);
    for k in 0..6u8 {
        r.a.c.from_host(&acl(1, 2, &[k; 100]), r.now);
    }
    r.run(100);
    assert_eq!(r.b.events().len(), 2, "the phone has room for two");
    r.send(false, op::HOST_COMPLETED, &[1, 1, 0, 1, 0]);
    assert_eq!(r.b.c.next_len(), 0, "a command without an answer");
    r.run(100);
    assert_eq!(r.b.events(), [acl(1, 2, &[2; 100])]);
    r.send(false, op::HOST_COMPLETED, &[1, 1, 0, 2, 0]);
    r.run(100);
    assert_eq!(r.b.events().len(), 2);
    r.send(false, op::HOST_COMPLETED, &[1, 1, 0, 2, 0]);
    r.run(100);
    assert_eq!(r.b.events(), [acl(1, 2, &[5; 100])]);
    assert_eq!((r.a.c.n_dropped, r.b.c.n_dropped), (0, 0));
}

#[test]
fn a_phone_that_reads_nothing_loses_nothing() {
    let mut r = Room::linked();
    let sent: Vec<Vec<u8>> = (0..8u8).map(|k| acl(1, 2, &[k; DATA_MAX])).collect();
    for p in &sent {
        r.a.c.from_host(p, r.now);
    }
    r.b.asleep = true;
    r.run(200);
    r.b.asleep = false;
    r.run(200);
    assert_eq!(r.b.events(), sent);
    assert_eq!((r.a.c.n_dropped, r.b.c.n_dropped), (0, 0));
}

/// A asks for the pairing; both phones answer with their codes. The two sides' events.
fn pair(r: &mut Room, a: &[u8], b: &[u8]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let reply = |code: &[u8], of: [u8; 6]| {
        let mut p = [&of[..], &[code.len() as u8], code].concat();
        p.resize(23, 0);
        p
    };
    r.send(true, op::AUTHENTICATE, &[1, 0]);
    r.run(10);
    assert_eq!(r.a.events(), [ev(event::LINK_KEY_REQUEST, &[&B])]);
    r.ok(true, op::LINK_KEY_NEGATIVE, &B);
    r.run(10);
    assert_eq!(r.a.events(), [ev(event::PIN_REQUEST, &[&B])]);
    assert_eq!(r.b.events(), [[0; 0]; 0], "not before A's person has a code");
    r.run(5_000);
    r.ok(true, op::PIN_REPLY, &reply(a, B));
    r.run(10);
    assert_eq!(r.b.events(), [ev(event::PIN_REQUEST, &[&A])]);
    r.run(5_000);
    if b.is_empty() {
        r.ok(false, op::PIN_NEGATIVE, &A);
    } else {
        r.ok(false, op::PIN_REPLY, &reply(b, A));
    }
    r.run(10);
    (r.a.events(), r.b.events())
}

#[test]
fn a_pairing_and_its_key() {
    let mut r = Room::linked();
    let (a, b) = pair(&mut r, b"1234", b"1234");
    let key = a[0][9..25].to_vec();
    assert_eq!(
        a,
        [
            ev(event::LINK_KEY_NOTIFICATION, &[&B, &key, &[0]]),
            ev(event::AUTHENTICATION_COMPLETE, &[&[0, 1, 0]]),
        ]
    );
    assert_eq!(b, [ev(event::LINK_KEY_NOTIFICATION, &[&A, &key, &[0]])], "the same key");
    // encryption, seen by both
    r.send(true, op::ENCRYPT, &[1, 0, 1]);
    r.run(10);
    let on = ev(event::ENCRYPTION_CHANGE, &[&[0, 1, 0, 1]]);
    assert_eq!(r.a.events(), [&on[..]]);
    assert_eq!(r.b.events(), [&on[..]]);
    // later the key does it, with no code
    for (kept, status) in [
        (Some(key.clone()), error::NONE),
        (Some(vec![9; 16]), error::AUTHENTICATION),
        (None, error::KEY_MISSING),
    ] {
        r.send(false, op::AUTHENTICATE, &[1, 0]);
        r.run(1);
        assert_eq!(r.b.events(), [ev(event::LINK_KEY_REQUEST, &[&A])]);
        r.ok(false, op::LINK_KEY_REPLY, &[&A[..], &key].concat());
        r.run(10);
        assert_eq!(r.a.events(), [ev(event::LINK_KEY_REQUEST, &[&B])]);
        match kept {
            Some(k) => r.ok(true, op::LINK_KEY_REPLY, &[&B[..], &k].concat()),
            None => r.ok(true, op::LINK_KEY_NEGATIVE, &B),
        }
        r.run(10);
        assert_eq!(r.b.events(), [ev(event::AUTHENTICATION_COMPLETE, &[&[status, 1, 0]])]);
    }
    // another pairing, another key
    let (again, _) = pair(&mut r, b"1234", b"1234");
    assert_ne!(again[0][9..25], key[..]);
}

#[test]
fn a_pairing_that_fails() {
    let mut r = Room::linked();
    for (b, status) in [(&b"1235"[..], error::AUTHENTICATION), (b"", error::PAIRING_NOT_ALLOWED)] {
        let (a, b) = pair(&mut r, b"1234", b);
        assert_eq!(a, [ev(event::AUTHENTICATION_COMPLETE, &[&[status, 1, 0]])]);
        assert_eq!(b, [[0; 0]; 0]);
    }
    // the person at A would not
    r.send(true, op::AUTHENTICATE, &[1, 0]);
    r.ok(true, op::LINK_KEY_NEGATIVE, &B);
    r.ok(true, op::PIN_NEGATIVE, &B);
    r.a.collect();
    assert_eq!(
        r.a.events().last(),
        Some(&ev(event::AUTHENTICATION_COMPLETE, &[&[error::KEY_MISSING, 1, 0]]))
    );
    // the person at B never answers
    r.send(true, op::AUTHENTICATE, &[1, 0]);
    r.ok(true, op::LINK_KEY_NEGATIVE, &B);
    r.ok(true, op::PIN_REPLY, &[&B[..], &[1, 0x31], &[0; 15]].concat());
    r.run(30_010);
    assert_eq!(
        r.a.events().last(),
        Some(&ev(event::AUTHENTICATION_COMPLETE, &[&[error::ANSWER_TIMEOUT, 1, 0]]))
    );
}

#[test]
fn roles_modes_and_what_is_asked_of_a_link() {
    let mut r = Room::linked();
    assert_eq!(
        r.ask(true, op::ROLE_DISCOVERY, &[1, 0]),
        [0, 1, 0, 0],
        "who asks is the master"
    );
    assert_eq!(r.ask(false, op::ROLE_DISCOVERY, &[1, 0]), [0, 1, 0, 1]);
    r.send(false, op::SWITCH_ROLE, &[&A[..], &[0]].concat());
    r.run(10);
    assert_eq!(r.a.events(), [ev(event::ROLE_CHANGE, &[&[0], &B, &[1]])]);
    assert_eq!(r.b.events(), [ev(event::ROLE_CHANGE, &[&[0], &A, &[0]])]);
    assert_eq!(r.ask(true, op::ROLE_DISCOVERY, &[1, 0]), [0, 1, 0, 1]);
    // to the role it has: nothing crosses
    r.send(false, op::SWITCH_ROLE, &[&A[..], &[0]].concat());
    r.run(10);
    assert_eq!((r.a.events().len(), r.b.events().len()), (0, 1));
    r.ok(true, op::WRITE_LINK_POLICY, &[1, 0, 5, 0]);
    assert_eq!(r.ask(true, op::READ_LINK_POLICY, &[1, 0]), [0, 1, 0, 5, 0]);
    r.ok(true, op::WRITE_SUPERVISION, &[1, 0, 0x00, 0x20]);
    assert_eq!(r.ask(true, op::READ_SUPERVISION, &[1, 0]), [0, 1, 0, 0x00, 0x20]);
    for (opcode, params, answer) in [
        (
            op::SNIFF,
            &[1, 0, 0x20, 3, 0x20, 3, 4, 0, 1, 0][..],
            ev(event::MODE_CHANGE, &[&[0, 1, 0, 2, 0x20, 3]]),
        ),
        (op::EXIT_SNIFF, &[1, 0], ev(event::MODE_CHANGE, &[&[0, 1, 0, 0, 0, 0]])),
        (
            op::CHANGE_PACKET_TYPE,
            &[1, 0, 0x18, 0xCC],
            ev(event::PACKET_TYPE_CHANGED, &[&[0, 1, 0, 0x18, 0xCC]]),
        ),
        (
            op::REMOTE_FEATURES,
            &[1, 0],
            ev(event::REMOTE_FEATURES_COMPLETE, &[&[0, 1, 0], &FEATURES]),
        ),
        (
            op::REMOTE_VERSION,
            &[1, 0],
            ev(event::REMOTE_VERSION_COMPLETE, &[&[0, 1, 0], &VERSION[3..]]),
        ),
        (
            op::CLOCK_OFFSET,
            &[1, 0],
            ev(event::CLOCK_OFFSET_COMPLETE, &[&[0, 1, 0, 0, 0]]),
        ),
    ] {
        r.send(true, opcode, params);
        r.run(10);
        assert_eq!(r.a.events(), [answer], "{opcode:#06X}");
    }
    // no link of that number
    assert_eq!(r.ask(true, op::ROLE_DISCOVERY, &[2, 0]), [error::NO_CONNECTION, 2, 0]);
}

#[test]
fn a_controller_that_takes_the_masters_role_with_the_link() {
    let mut r = Room::open();
    r.send(true, op::CREATE_CONNECTION, &create(B));
    r.run(10);
    r.b.events();
    r.send(false, op::ACCEPT_CONNECTION, &[&A[..], &[0]].concat());
    r.run(10);
    assert_eq!(
        r.a.events(),
        [
            ev(event::ROLE_CHANGE, &[&[0], &B, &[1]]),
            ev(event::CONNECTION_COMPLETE, &[&[0, 1, 0], &B, &[1, 0]]),
        ]
    );
    assert_eq!(r.b.events()[0], ev(event::ROLE_CHANGE, &[&[0], &A, &[0]]));
    assert_eq!(r.ask(false, op::ROLE_DISCOVERY, &[1, 0]), [0, 1, 0, 0]);
}

/// Two sides with a voice link beside their link, which A has asked for.
fn talking() -> Room {
    let mut r = Room::linked();
    r.send(true, op::ADD_SCO, &[1, 0, 0x80, 0]);
    r.run(10);
    assert!(!r.a.c.voice() && !r.b.c.voice(), "not taken yet");
    assert_eq!(r.b.events(), [ev(event::CONNECTION_REQUEST, &[&A, &[0, 0, 0], &[0]])]);
    r.send(false, op::ACCEPT_CONNECTION, &[&A[..], &[1]].concat());
    r.run(10);
    let up = |peer: [u8; 6]| ev(event::CONNECTION_COMPLETE, &[&[0, 8, 0], &peer, &[0, 0]]);
    assert_eq!((r.a.events(), r.b.events()), (vec![up(B)], vec![up(A)]));
    assert!(r.a.c.voice() && r.b.c.voice());
    r
}

/// Disconnection Complete of the link `h`.
fn down(h: u8, reason: u8) -> Vec<u8> {
    ev(event::DISCONNECTION_COMPLETE, &[&[0, h, 0, reason]])
}

#[test]
fn a_voice_link_ends_and_its_link_stays() {
    for by_a in [true, false] {
        let mut r = talking();
        r.send(by_a, op::CHANGE_PACKET_TYPE, &[8, 0, 0x20, 0]);
        r.send(by_a, op::ADD_SCO, &[1, 0, 0x80, 0]);
        r.side(by_a).collect();
        assert_eq!(r.side(by_a).got.pop().unwrap()[3], error::MAX_VOICE);
        r.side(by_a).events();
        r.run(60_000);
        assert!(r.a.c.voice(), "it lasts");
        r.send(by_a, op::DISCONNECT, &[8, 0, error::USER_ENDED]);
        r.run(10);
        assert_eq!(r.side(by_a).events(), [down(8, error::LOCAL_ENDED)]);
        assert_eq!(r.side(!by_a).events(), [down(8, error::USER_ENDED)]);
        assert!(!r.a.c.voice() && !r.b.c.voice());
        assert_eq!(r.ask(true, op::ROLE_DISCOVERY, &[1, 0]), [0, 1, 0, 0], "the link stays");
        // it is over: its handle is nobody's
        r.send(by_a, op::DISCONNECT, &[8, 0, error::USER_ENDED]);
        r.side(by_a).collect();
        assert_eq!(r.side(by_a).got.pop().unwrap()[3], error::NO_CONNECTION);
    }
}

#[test]
fn a_voice_link_goes_before_its_link() {
    let mut r = talking();
    r.send(true, op::DISCONNECT, &[1, 0, error::USER_ENDED]);
    r.run(10);
    let both = |reason| [down(8, reason), down(1, reason)];
    assert_eq!(r.a.events(), both(error::LOCAL_ENDED));
    assert_eq!(r.b.events(), both(error::USER_ENDED));
    assert!(!r.a.c.voice() && !r.b.c.voice());
    // and with a side that hears nothing any more
    let mut r = talking();
    r.near = false;
    r.run(30_000);
    assert_eq!(r.a.events(), both(error::CONNECTION_TIMEOUT));
}

#[test]
fn a_voice_link_not_taken() {
    let not = |status, peer: [u8; 6]| ev(event::CONNECTION_COMPLETE, &[&[status, 0, 0], &peer, &[0, 0]]);
    let mut r = Room::linked();
    r.send(true, op::ADD_SCO, &[2, 0, 0x80, 0]);
    r.a.collect();
    assert_eq!(r.a.got.pop().unwrap()[3], error::NO_CONNECTION);
    // refused
    r.send(true, op::ADD_SCO, &[1, 0, 0x80, 0]);
    r.run(10);
    r.send(false, op::REJECT_CONNECTION, &[&A[..], &[0x0F]].concat());
    r.run(10);
    assert_eq!(r.a.events(), [not(0x0F, B)]);
    assert_eq!(r.b.events()[1..], [not(0x0F, A)]);
    // unanswered: the phone's connection accept timeout
    r.send(true, op::ADD_SCO, &[1, 0, 0x80, 0]);
    r.run(20_000);
    assert_eq!(r.a.events(), [not(error::HOST_TIMEOUT, B)]);
    assert_eq!(r.b.events()[1..], [not(error::HOST_TIMEOUT, A)]);
    // the link goes while it is asked for: only who asked has something to hear of the voice
    r.send(true, op::ADD_SCO, &[1, 0, 0x80, 0]);
    r.run(10);
    r.send(false, op::DISCONNECT, &[1, 0, error::USER_ENDED]);
    r.run(10);
    assert_eq!(r.a.events(), [not(error::USER_ENDED, B), down(1, error::USER_ENDED)]);
    assert_eq!(r.b.events()[1..], [down(1, error::LOCAL_ENDED)]);
    assert!(!r.a.c.voice() && !r.b.c.voice());
}

#[test]
fn an_address_the_phone_gives() {
    let mut r = Room::open();
    let given = [9, 8, 7, 6, 5, 4];
    r.b.c.set_address(given);
    r.b.c.reset();
    r.ok(false, op::WRITE_SCAN_ENABLE, &[3]);
    assert_eq!(r.ask(false, op::READ_BD_ADDR, &[]), [0, 9, 8, 7, 6, 5, 4]);
    r.send(true, op::INQUIRY, &[0x33, 0x8B, 0x9E, 1, 1]);
    r.run(10);
    assert_eq!(r.a.events()[0][4..10], given);
}

/// The section holds a link with data on its way and half a frame from the air; the other side, new, says the quiet and
/// Hello, and the link is lost cleanly.
#[test]
fn its_section_resumes_with_a_link() {
    let mut r = Room::linked();
    r.a.c.from_host(&acl(1, 2, &[7; 200]), r.now);
    let data = Frame {
        to: A,
        from: B,
        body: Body::Data {
            first: true,
            bytes: &[5; 50],
        },
    }
    .write();
    r.a.c.air_in(&data[..30]);
    let mut m = r.a.c.clone();
    let bytes = save("module", &mut m).unwrap();
    let mut back = Controller::new(config([0; 6]));
    load("module", &mut back, &bytes).unwrap();
    assert_eq!(back, m);
    assert_eq!(back.due(), m.due());
    assert!(back.active());
    r.a.c = back;
    let hello = Frame {
        to: EVERYONE,
        from: B,
        body: Body::Hello,
    }
    .write();
    let stream = [&QUIET[..], &hello].concat();
    let mut at = 0;
    while at < stream.len() {
        at += r.a.c.air_in(&stream[at..]);
        r.a.c.advance(r.now);
    }
    r.a.collect();
    let got = r.a.events();
    assert_eq!(
        got.last(),
        Some(&ev(
            event::DISCONNECTION_COMPLETE,
            &[&[0, 1, 0, error::CONNECTION_TIMEOUT]]
        ))
    );
    assert!(!r.a.c.active());
    // another clock is another machine
    let mut other = Controller::new(ControllerConfig {
        step_hz: HZ + 1,
        ..config(A)
    });
    assert!(load("module", &mut other, &bytes).is_err());
}

#[test]
fn a_small_packets_time_is_the_airs() {
    let mut r = Room::linked();
    r.a.c.from_host(&acl(1, 2, &[1; 27]), r.now);
    let us = (r.a.c.due() - r.now) * 1_000_000 / HZ;
    assert_eq!(us, air::air_us(27));
}
