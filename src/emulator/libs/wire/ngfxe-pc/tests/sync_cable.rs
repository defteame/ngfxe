// SPDX-License-Identifier: MPL-2.0

//! [`Job::Sync`] over the FBUS cable against scripted phones: one whose OBEX server is reached through a pipe that it
//! asks the PC to open, one without a hardware version, one whose server never joins, and one that says nothing more once
//! the session has begun. The sessions themselves are `src/sync/tests.rs`'s, the same for every link.

#[path = "support/phone.rs"]
mod phone;
#[path = "support/updates.rs"]
mod updates;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ngfxe_pc::job::JobError;
use ngfxe_pc::obex::{self, ObexStream, Value};
use ngfxe_pc::sync::{self, Synced};
use ngfxe_pc::{Job, Outcome, Pc, Transport};
use phone::{Phone, run_fbus};
use updates::finished;

/// The server's object, the pipe's number and the controller's own number for its question.
const SERVER: u8 = 0x3A;
const PIPE: u8 = 0x05;
const TURN: u8 = 0xFE;

/// What a phone lacks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lacks {
    Nothing,
    Version,
    Server,
    Words,
}

/// A pipe message to the PC from the object `from`.
fn pipe(from: u8, turn: u8, id: u8, body: &[u8]) -> (u8, Vec<u8>) {
    (0xD9, [&[0x01, from, turn, id, PIPE][..], body].concat())
}

/// Synchronises contacts over the cable with a phone that `lacks` something and refuses every PUT: how it ended, the
/// phone's OBEX requests, and the pipe messages without data that the PC sent.
fn synchronise(lacks: Lacks) -> (Result<Outcome, JobError>, Vec<u8>, Vec<Vec<u8>>) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&asked);
    let mut stream = ObexStream::new();
    let mut size = 0;
    let mut mute = false;
    let mut phone = Phone::new(Box::new(move |typ, p, _| {
        let say = |status: u8| pipe(SERVER, 0x00, 0x60, &[0x05, 0x00, 0x00, 0x00, status]);
        if mute {
            return None;
        }
        Some(match (typ, p.get(3)) {
            (0x1B, Some(0x07)) if lacks == Lacks::Version => vec![(0x1B, vec![0x01, 0x43, 0x00, 0x08, 0x01, 0x00])],
            (0x1B, Some(0x07)) => vec![(
                0x1B,
                b"\x01\x43\x00\x08\x00\x01\x49\x0C\x00\x050000\x00\x00\x00\x00".to_vec(),
            )],
            (0x36, Some(0xF0)) => vec![(0x36, vec![0x01, SERVER, p[2], 0xF0, 0x13, 0x06, 0x02])],
            (0xD9, Some(0x00)) if lacks == Lacks::Server => vec![],
            (0xD9, Some(0x00)) => vec![pipe(
                0x00,
                p[2],
                0x40,
                &[0x00, 0x05, 0x55, 0x55, 0x01, 0x01, 0x04, 0x00, 0x00],
            )],
            // the pipe is there; the server says how much it takes, and waits for the same
            (0xD9, Some(0x41)) => vec![
                pipe(0x00, p[2], 0x61, &[0x00, 0x01, 0x03, 0x04, 0x01, 0x01]),
                pipe(SERVER, 0x00, 0x60, &[0x05, 0x01, 0x00, 0x00, 0x00, 0x00]),
            ],
            (0xD9, Some(0x60)) => {
                size = usize::from(u16::from_be_bytes([p[9], p[10]]));
                vec![say(0x01), pipe(0x00, TURN, 0x46, &[0x00, 0x00])]
            }
            (0xD9, Some(0x47)) => vec![pipe(0x00, p[2], 0x64, &[0x00, 0x00]), say(0x02)],
            (0xD9, Some(0x20)) => {
                let mut a = Vec::new();
                for pkt in stream.feed(&p[5..]) {
                    seen.borrow_mut().push(pkt[0]);
                    if lacks == Lacks::Words && pkt[0] == obex::PUT {
                        mute = true;
                        return None;
                    }
                    let answer = match pkt[0] {
                        obex::CONNECT => {
                            let h = obex::headers(&pkt[7..]);
                            assert_eq!(
                                h.fields.get(&obex::HI_TARGET),
                                Some(&Value::Bytes(sync::TARGET.to_vec()))
                            );
                            let b = [&[0x10, 0x00, 0x04, 0x00][..], &obex::connection_id(1)].concat();
                            obex::packet(obex::SUCCESS, &b)
                        }
                        obex::DISCONNECT => obex::packet(obex::SUCCESS, &[]),
                        _ => obex::packet(0xC3, &[]),
                    };
                    // it stops the PC while it answers, and the answer may come in parts
                    a.push(say(0x01));
                    a.extend(answer.chunks(size.min(8)).map(|c| pipe(SERVER, 0x00, 0x20, c)));
                    a.push(say(0x02));
                }
                a
            }
            (0xD9, Some(0x02)) => vec![pipe(0x00, p[2], 0x03, &[0x00])],
            _ => vec![],
        })
    }));
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 7);
    let job = pc
        .push(Job::Sync {
            on: Transport::Fbus,
            service: Box::default(),
            stores: vec![String::from("contacts")],
            names: Box::default(),
            versioned: true,
            obex_max: 0x400,
            timeout: Duration::from_secs(10),
        })
        .expect("a job for the cable");
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(180));
    let of_pipe = phone.sent(0xD9).into_iter().map(|g| g.payload().to_vec());
    let r = finished(&ups, job).clone();
    let asked = asked.borrow().clone();
    (r, asked, of_pipe.filter(|p| p[3] != 0x20).collect())
}

/// The pipe is made between the PC and the server, and the PC opens it when it is asked to, never before.
#[test]
fn a_session_goes_through_a_pipe_to_the_phones_server() {
    let (r, asked, said) = synchronise(Lacks::Nothing);
    assert_eq!(r, Ok(Outcome::Synced(Synced::NotNow)));
    assert_eq!(asked, [obex::CONNECT, obex::PUT, obex::DISCONNECT].repeat(8));
    let create = [
        [0x00, 0x01, 0x03, 0x00, 0x00, 0x00],
        [0x0C, 0x01, 0x05, 0x00, 0x00, SERVER],
        [0x05, 0x01, 0x00, 0x04, 0x04, 0x00],
    ];
    assert_eq!(
        said,
        [
            create.concat(),
            vec![0x00, 0x01, 0x03, 0x41, PIPE, 0x00, 0x00, 0x00, 0x00, 0x00],
            vec![0x00, 0x01, 0x00, 0x60, PIPE, 0x05, 0x01, 0x00, 0x00, 0x02, 0x00],
            vec![0x00, 0x01, TURN, 0x47, PIPE, 0x00, 0x00, 0x00],
            vec![0x00, 0x01, 0x04, 0x02, PIPE, 0x00],
        ]
    );
}

#[test]
fn without_a_version_nothing_is_begun() {
    let (r, asked, said) = synchronise(Lacks::Version);
    assert_eq!(r, Ok(Outcome::Synced(Synced::NoVersion)));
    assert_eq!((asked.len(), said.len()), (0, 0));
}

/// What it was sent may be on it already: another end than that of a phone nobody has met.
#[test]
fn a_phone_that_says_nothing_more_left_in_the_middle() {
    let (r, asked, _) = synchronise(Lacks::Words);
    assert_eq!(r, Ok(Outcome::Synced(Synced::Ended)));
    assert_eq!(asked, [obex::CONNECT, obex::PUT]);
}

#[test]
fn a_phone_whose_server_never_joins_has_no_obex_on_its_cable() {
    let (r, asked, said) = synchronise(Lacks::Server);
    assert!(
        matches!(&r, Err(JobError::Link(e)) if e.to_string().contains("no OBEX on its cable")),
        "{r:?}"
    );
    assert_eq!((asked.len(), said.len()), (0, 1));
}
