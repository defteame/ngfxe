// SPDX-License-Identifier: MPL-2.0

//! The FBUS cable's jobs over the USB cable ([`Job::OnUsb`]), with a phone at its other end that has a modem and Nokia's
//! own function, and answers canned messages: they go as they are, without FBUS, and in whatever pieces the bus gives.

#[path = "support/updates.rs"]
mod updates;

use std::time::Duration;

use ngfxe_pc::fbus::packets::message;
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_pc::job::JobError;
use ngfxe_pc::sync::{self, Synced};
use ngfxe_pc::usb::descriptor::{Configuration, PHONET};
use ngfxe_pc::{Error, Job, Outcome, Pc, Transport, Update};
use ngfxe_usb::cable::{self, Outcome as End, Report, Request};
use updates::finished;

const DEVICE: [u8; 18] = [18, 1, 0, 2, 2, 0, 0, 64, 0x21, 4, 0x0F, 4, 0, 1, 1, 2, 0, 1];

/// A modem's control interface at 0 with nothing behind it, and Nokia's function at 1 and 2 on endpoint 3.
#[rustfmt::skip]
const CONFIGURATION: [u8; 69] = [
    9, 2, 69, 0, 3, 1, 0, 0xC0, 0,
    9, 4, 0, 0, 0, 2, 8, 0, 0,
    9, 4, 1, 0, 0, 2, 0xFE, 0, 0,
    5, 0x24, 0, 0x10, 1,
    5, 0x24, 6, 1, 2,
    9, 4, 2, 0, 0, 0x0A, 0, 0, 0,
    9, 4, 2, 1, 2, 0x0A, 0, 0, 0,
    7, 5, 0x83, 2, 64, 0, 0,
    7, 5, 0x03, 2, 64, 0, 0,
];

/// The version request of the first contact, and its answer.
const ASK: [u8; 6] = [0x00, 0x01, 0x00, 0x07, 0x01, 0x00];
const VERSION: &[u8] = b"\x01\x39\x00\x08\0\0\0\0\0\x27V 9.99\n01-01-26\nXX-99\nPhone\n(c) Test\nZ";

type Answers = Box<dyn FnMut(u8, &[u8]) -> Vec<(u8, Vec<u8>)>>;

/// The phone and the port it is plugged into.
struct Plug {
    here: bool,
    /// It has Nokia's function; else one of a kind nobody knows stands there.
    own: bool,
    address: u8,
    /// The setting of Nokia's data interface.
    open: bool,
    frame: Vec<u8>,
    /// What came to its endpoint and is no whole transfer yet; every message that came.
    got: Vec<u8>,
    heard: Vec<(u8, Vec<u8>)>,
    answers: Answers,
    gives: Vec<u8>,
    /// It gives so many bytes at a time.
    piece: usize,
    wanted: usize,
    /// It is pulled out when so many messages have come.
    leaves: Option<usize>,
    out: Vec<u8>,
}

impl Plug {
    fn new(answers: Answers) -> Plug {
        Plug {
            here: true,
            own: true,
            address: 0,
            open: false,
            frame: Vec::new(),
            got: Vec::new(),
            heard: Vec::new(),
            answers,
            gives: Vec::new(),
            piece: usize::MAX,
            wanted: 0,
            leaves: None,
            out: Vec::new(),
        }
    }

    fn tell(&mut self, r: &Report<'_>) {
        let (head, data) = r.write();
        self.out.extend_from_slice(&head);
        self.out.extend_from_slice(data);
    }

    fn end(&mut self, endpoint: u8, outcome: End, sent: usize, data: &[u8]) {
        self.tell(&Report::Ended {
            address: self.address,
            endpoint,
            outcome,
            sent: sent as u16,
            data,
        });
    }

    /// Bytes from the PC.
    fn hear(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.frame.is_empty() && b == 0 {
                continue;
            }
            self.frame.push(b);
            if cable::length(&self.frame) == Some(self.frame.len()) {
                let f = std::mem::take(&mut self.frame);
                self.ask(&Request::read(&f).expect("a request"));
            }
        }
    }

    fn ask(&mut self, r: &Request<'_>) {
        match *r {
            Request::Attach => self.tell(&Report::Port { connected: self.here }),
            Request::Reset => {
                self.address = 0;
                self.tell(&Report::Reset);
            }
            Request::Control { setup, data, .. } if self.here => {
                match self.control(setup) {
                    Some(b) => {
                        let len = b.len().min(usize::from(u16::from_le_bytes([setup[6], setup[7]])));
                        self.end(0, End::Done, data.len(), &b[..len]);
                    }
                    None => self.end(0, End::Stalled, 0, &[]),
                }
                if setup[..2] == [0, 5] {
                    self.address = setup[2];
                }
            }
            Request::Control { .. } => self.end(0, End::Gone, 0, &[]),
            Request::Out { pipe, data } => {
                assert_eq!((pipe.endpoint, self.open), (3, true), "Nokia's function, open");
                self.end(3, End::Done, data.len(), &[]);
                self.got.extend_from_slice(data);
                // it reads a transfer to its end, a packet that isn't full
                if data.is_empty() || !data.len().is_multiple_of(64) {
                    self.work();
                }
            }
            Request::In { pipe, most } => {
                assert_eq!(pipe.endpoint, 0x83);
                self.wanted = most.into();
                self.give();
            }
            Request::Cancel { endpoint, .. } => {
                if endpoint == 0x83 {
                    self.wanted = 0;
                }
            }
        }
    }

    /// The answer to a control transfer; `None` refuses it.
    fn control(&mut self, s: [u8; 8]) -> Option<Vec<u8>> {
        Some(match s {
            [0x80, 6, _, 1, ..] => DEVICE.to_vec(),
            [0x80, 6, _, 2, ..] => {
                let mut c = CONFIGURATION;
                if !self.own {
                    c[24] = 0x7F;
                }
                c.to_vec()
            }
            [0x80, 6, 0, 3, ..] => vec![4, 3, 9, 4],
            [0x80, 6, _, 3, ..] => vec![4, 3, b'P', 0],
            [0x80, 8, ..] => vec![u8::from(self.address != 0)],
            [1, 11, setting @ (0 | 1), _, 2, ..] => {
                self.open = setting == 1;
                Vec::new()
            }
            [0, 5 | 9, ..] => Vec::new(),
            _ => return None,
        })
    }

    /// What Nokia's program does with the messages that came.
    fn work(&mut self) {
        while let Some(&[medium, to, from, typ, h, l]) = self.got.first_chunk()
            && let end = 6 + usize::from(u16::from_be_bytes([h, l]))
            && self.got.len() >= end
        {
            assert_eq!((medium, to, from), (0x1B, 0x00, 0x10));
            let m = self.got.drain(..end).skip(6).collect::<Vec<u8>>();
            for (typ, payload) in (self.answers)(typ, &m) {
                let mut b = message(typ, &payload);
                (b[1], b[2]) = (0x10, 0x00); // from the phone
                self.gives.extend(b);
            }
            self.heard.push((typ, m));
        }
        if self.leaves == Some(self.heard.len()) {
            self.here = false;
            self.end(0x83, End::Gone, 0, &[]);
            self.tell(&Report::Port { connected: false });
        } else {
            self.give();
        }
    }

    fn give(&mut self) {
        let n = self.gives.len().min(self.wanted).min(self.piece);
        if n > 0 {
            let b: Vec<u8> = self.gives.drain(..n).collect();
            self.wanted = 0;
            self.end(0x83, End::Done, 0, &b);
        }
    }
}

const LOOK: Duration = Duration::from_secs(10);

/// Runs `job` over USB against `plug` to its end, the clock moved to each deadline: the updates and its result.
fn run(plug: &mut Plug, job: Job) -> (Vec<Update>, Result<Outcome, JobError>) {
    let on_usb = Job::OnUsb {
        job: Box::new(job),
        timeout: LOOK,
    };
    work(plug, on_usb)
}

/// Runs `job` against `plug` to its end, as [`run`] does.
fn work(plug: &mut Plug, job: Job) -> (Vec<Update>, Result<Outcome, JobError>) {
    let mut pc = Pc::new(Transport::Usb, Duration::ZERO, 7);
    let id = pc.push(job).expect("a job of this cable");
    let (mut now, mut ups) = (Duration::ZERO, Vec::new());
    for _ in 0..10_000 {
        plug.hear(&pc.output(now));
        pc.drain(&mut ups);
        if !pc.busy() {
            let result = finished(&ups, id).clone();
            return (ups, result);
        }
        let said = std::mem::take(&mut plug.out);
        if said.is_empty() {
            now = pc.deadline().expect("a deadline").max(now);
            pc.tick(now);
        } else {
            pc.input(now, &said);
        }
    }
    panic!("no end: {ups:?}");
}

/// Answers the version request and, of the type 0x6D, everything with the request's id and one more, its data turned.
fn phone(typ: u8, m: &[u8]) -> Vec<(u8, Vec<u8>)> {
    match typ {
        0x1B if m == ASK => vec![(0x1B, VERSION.to_vec())],
        0x6D => {
            let mut back = m[..3].to_vec();
            back.push(m[3] + 1);
            back.extend(m[4..].iter().rev());
            // an indication nobody asked for comes first
            vec![(0x0A, vec![1, 2, 3, 4]), (0x6D, back)]
        }
        _ => vec![],
    }
}

fn step(id: u8, data: &[u8]) -> Step {
    let mut payload = vec![0x00, 0x01, 0x00, id];
    payload.extend_from_slice(data);
    Step {
        what: format!("step {id:02X}"),
        typ: 0x6D,
        payload,
        reply: Some(0x6D),
        msgids: Some(vec![id + 1]),
        timeout: Duration::from_secs(5),
        carries: data.len() as u64,
    }
}

/// Three steps of which the middle one is longer than an FBUS frame and than a request of the cable.
fn script() -> (Vec<u8>, Job) {
    let long: Vec<u8> = (0..5_000u32).map(|x| (x * 11) as u8).collect();
    let steps = vec![step(0x10, &[]), step(0x20, &long), step(0x30, &[1, 2])];
    let total = long.len() as u64 + 2;
    (long, Job::Script(Script { steps, total }))
}

#[test]
fn nokias_function_is_found_by_its_subclass() {
    let c = Configuration::read(&CONFIGURATION).unwrap();
    let f: Vec<_> = c.functions(PHONET).collect();
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].control, f[0].data, f[0].setting, f[0].rest), (1, 2, 1, Some(0)));
    assert_eq!((f[0].from_phone.address, f[0].to_phone.address), (0x83, 0x03));
}

/// The messages go once each, whole and in order, with nothing of FBUS between them, and the function is at rest after.
#[test]
fn a_script_runs_message_by_message() {
    for piece in [usize::MAX, 64, 7] {
        let mut plug = Plug::new(Box::new(phone));
        plug.piece = piece;
        let (long, job) = script();
        let (ups, result) = run(&mut plug, job);
        let Ok(Outcome::Script(r)) = result else {
            panic!("{result:?}");
        };
        assert_eq!(r.answers.len(), 3);
        assert_eq!(r.answers[1].payload[..4], [0x00, 0x01, 0x00, 0x21]);
        assert!(r.answers[1].payload[4..].iter().eq(long.iter().rev()));
        let sent: Vec<_> = plug.heard.iter().map(|(t, m)| (*t, m.len())).collect();
        assert_eq!(sent, [(0x6D, 4), (0x6D, 5_004), (0x6D, 6)], "the steps, nothing twice");
        assert!(!plug.open);
        let what = ups.iter().find_map(|u| match u {
            Update::Started { what, .. } => Some(what.as_str()),
            _ => None,
        });
        assert!(what.is_some_and(|w| w.ends_with(", over USB")), "{what:?}");
        assert!(ups.iter().any(|u| matches!(
            u,
            Update::Progress {
                done: 5_002,
                total: 5_002,
                ..
            }
        )));
    }
}

/// A message that fills its last packet is answered as any other: the phone sees its end by an empty packet.
#[test]
fn messages_that_fill_their_last_packet() {
    for n in [63, 64, 65, 128, 384, 2048] {
        let mut plug = Plug::new(Box::new(phone));
        // six bytes of head and the four of a step's request before its data
        let job = Job::Script(Script {
            steps: vec![step(0x20, &vec![7; n - 10])],
            total: 0,
        });
        let (_, result) = run(&mut plug, job);
        assert!(matches!(result, Ok(Outcome::Script(_))), "{n} bytes: {result:?}");
        assert_eq!(plug.heard.len(), 1);
    }
}

/// A phone that is pulled out ends the job at once, and the reason is that, not a silence.
#[test]
fn a_phone_that_goes_in_the_middle() {
    let mut plug = Plug::new(Box::new(phone));
    plug.leaves = Some(2);
    let (_, result) = run(&mut plug, script().1);
    assert!(
        matches!(&result, Err(JobError::Link(Error::Timeout(w))) if w.contains("cable")),
        "{result:?}"
    );
}

#[test]
fn a_phone_is_there_by_its_version() {
    let mut plug = Plug::new(Box::new(phone));
    let (_, result) = run(&mut plug, Job::Present);
    assert!(matches!(result, Ok(Outcome::Present)), "{result:?}");
    assert_eq!(plug.heard, [(0x1B, ASK.to_vec())]);
}

/// A phone that is there and silent: the job's own reason stands.
#[test]
fn a_phone_that_does_not_answer() {
    let mut plug = Plug::new(Box::new(|_, _| vec![]));
    let exchange = Job::Exchange {
        typ: 0x6D,
        payload: vec![0, 1, 0, 0x10],
    };
    let (_, result) = run(&mut plug, exchange);
    assert!(matches!(result, Err(JobError::Fbus(_))), "{result:?}");
    assert!(!plug.open);
}

/// The probes of FBUS itself have nothing to ask on this cable.
#[test]
fn fbus_probes_are_not_for_usb() {
    let mut plug = Plug::new(Box::new(phone));
    let (_, result) = run(&mut plug, Job::Conformance);
    assert!(result.is_err());
    assert_eq!(plug.heard, []);
}

fn synchronisation() -> Job {
    Job::Sync {
        on: Transport::Usb,
        service: Box::default(),
        stores: vec![String::from("contacts")],
        names: Box::default(),
        versioned: true,
        obex_max: 0x2000,
        timeout: LOOK,
    }
}

/// A synchronisation asks for the phone's hardware version before anything else: a phone without one would start again
/// in the middle, and hears no more. One with it is gone on with, to its OBEX, which this one doesn't have.
#[test]
fn a_phone_without_a_hardware_version_is_not_synchronised() {
    let asked = [(sync::PN_PHONE_INFO, sync::ASK_VERSION.to_vec())];
    let mut plug = Plug::new(Box::new(|_, _| vec![(0x1B, vec![0x01, 0x43, 0x00, 0x08, 0x01, 0x00])]));
    let (_, result) = work(&mut plug, synchronisation());
    assert_eq!(result, Ok(Outcome::Synced(Synced::NoVersion)));
    assert_eq!((plug.heard.as_slice(), plug.open), (&asked[..], false));
    let answer = b"\x01\x43\x00\x08\x00\x01\x49\x0C\x00\x051234\0\0\0\0";
    let mut plug = Plug::new(Box::new(|_, _| vec![(0x1B, answer.to_vec())]));
    let (_, result) = work(&mut plug, synchronisation());
    assert!(
        matches!(&result, Err(JobError::Link(Error::Protocol(w))) if w.contains("OBEX")),
        "{result:?}"
    );
    assert_eq!((plug.heard.as_slice(), plug.open), (&asked[..], false));
}

/// A phone without Nokia's function has nothing to say its version with: it isn't asked, and the synchronisation goes on
/// to its OBEX.
#[test]
fn a_phone_without_nokias_function_is_not_asked_for_its_version() {
    let mut plug = Plug::new(Box::new(phone));
    plug.own = false;
    let (_, result) = work(&mut plug, synchronisation());
    assert!(
        matches!(&result, Err(JobError::Link(Error::Protocol(w))) if w.contains("no OBEX")),
        "{result:?}"
    );
    assert_eq!((plug.heard, plug.open), (vec![], false));
}

/// One that synchronises without a hardware version isn't asked either, though it could say that it has none.
#[test]
fn a_phone_that_needs_no_hardware_version_is_not_asked_for_it() {
    let mut plug = Plug::new(Box::new(phone));
    let mut job = synchronisation();
    if let Job::Sync { versioned, .. } = &mut job {
        *versioned = false;
    }
    let (_, result) = work(&mut plug, job);
    assert!(
        matches!(&result, Err(JobError::Link(Error::Protocol(w))) if w.contains("no OBEX")),
        "{result:?}"
    );
    assert_eq!((plug.heard, plug.open), (vec![], false));
}
