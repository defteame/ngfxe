// SPDX-License-Identifier: MPL-2.0

//! [`Job::FolderPut`] against a scripted phone: `ngfxe-pc`'s own IrDA station as the phone's transceiver, and behind
//! it a folder-browsing service scripted from the measurements on the six builds (a directed CONNECT answered `A0` with
//! a Connection-Id and a Who; SETPATH down the `predef` aliases `A0`, a folder made `A1` (`A0` on 06.34), an unknown
//! alias Not Found; PUT `90` until the final `A0`; DISCONNECT `A0`). The answers are synthetic. The tests check the
//! PC's side: every request's bytes with the Connection-Id first, the files as they landed, the progress, the outcome,
//! and a refusal as the phone's response code.

#[path = "support/updates.rs"]
mod updates;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use ngfxe_pc::io::{Io, Task};
use ngfxe_pc::irda::lmp::{IAS_LSAP, LM_CONNECT, LM_DISC, OBEX_LSAP};
use ngfxe_pc::irda::{Error, Event, FolderPutResult, Options, Peer};
use ngfxe_pc::job::JobError;
use ngfxe_pc::obex::{self, ObexStream, Value};
use ngfxe_pc::{FolderPut, Job, Outcome, Pc, Transport, Update};
use updates::finished;

/// Where a phone that looks at the PC's services asks from: the 6600's own port for it.
const LOOKS_AT: u8 = 0x54;
/// The Connection-Id the scripted service gives.
const CID: u32 = 1;

/// The phone's folder-browsing service, scripted.
#[derive(Debug)]
struct Service {
    /// Folders by path from the service's root (the aliases the phone's table names, and those made).
    folders: Vec<Vec<String>>,
    /// Where SETPATH has gone.
    at: Vec<String>,
    /// Files as they landed: their folder and name, their bytes.
    files: BTreeMap<(Vec<String>, String), Vec<u8>>,
    /// The answer to a folder made (`0xA1`; `0xA0` on 06.34).
    made: u8,
    /// A file name the service refuses (`0xC3` Forbidden).
    forbid: Option<String>,
    /// The PUT under way: its name and the bytes so far.
    put: Option<(String, Vec<u8>)>,
    /// Every request, whole, in order.
    seen: Vec<Vec<u8>>,
    connected: bool,
}

impl Service {
    fn new() -> Service {
        let f = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        Service {
            folders: vec![
                f(&["predefjava"]),
                f(&["predefjava", "predefgames"]),
                f(&["predefjava", "predefapplications"]),
                f(&["predefgallery"]),
                f(&["predefgallery", "predefgraphics"]),
                f(&["predefgallery", "predeftones"]),
            ],
            at: Vec::new(),
            files: BTreeMap::new(),
            made: obex::CREATED,
            forbid: None,
            put: None,
            seen: Vec::new(),
            connected: false,
        }
    }

    /// The headers after a request's fixed fields, checking that the Connection-Id comes first and is ours.
    fn headers(&self, b: &[u8]) -> obex::Headers {
        assert_eq!(
            b.get(..5),
            Some(&obex::connection_id(CID)[..]),
            "the Connection-Id first: {b:02X?}"
        );
        obex::headers(b)
    }

    fn text(h: &obex::Headers, hi: u8) -> Option<String> {
        match h.fields.get(&hi) {
            Some(Value::Text(s)) => Some(s.clone()),
            _ => None,
        }
    }

    /// The answer to one request packet.
    fn answer(&mut self, pkt: &[u8]) -> Vec<u8> {
        self.seen.push(pkt.to_vec());
        match pkt[0] {
            obex::CONNECT => {
                let h = obex::headers(&pkt[7..]);
                assert_eq!(
                    h.fields.get(&obex::HI_TARGET),
                    Some(&Value::Bytes(obex::FOLDER_BROWSING.to_vec())),
                    "a CONNECT to the folder-browsing service"
                );
                self.connected = true;
                let mut body = vec![0x10, 0x00, 0x04, 0x00];
                body.extend(obex::connection_id(CID));
                body.extend(obex::bytes(obex::HI_WHO, &obex::FOLDER_BROWSING));
                obex::packet(obex::SUCCESS, &body)
            }
            obex::SETPATH => {
                assert!(self.connected);
                let (flags, consts) = (pkt[3], pkt[4]);
                assert_eq!(consts, 0);
                let h = self.headers(&pkt[5..]);
                let name = Self::text(&h, obex::HI_NAME).unwrap();
                let mut next = self.at.clone();
                next.push(name);
                let code = if self.folders.contains(&next) {
                    obex::SUCCESS
                } else if flags & obex::SETPATH_NO_CREATE == 0 {
                    self.folders.push(next.clone());
                    self.made
                } else {
                    return obex::packet(0xC4, &[]); // Not Found
                };
                self.at = next;
                obex::packet(code, &[])
            }
            op @ (obex::PUT | obex::PUT_FINAL) => {
                let h = match &self.put {
                    None => {
                        let h = self.headers(&pkt[3..]);
                        assert!(
                            !h.fields.contains_key(&obex::HI_TYPE),
                            "no Type: the phone types a file by its name"
                        );
                        assert!(h.body.is_none(), "Name and Length alone in the first packet");
                        let name = Self::text(&h, obex::HI_NAME).unwrap();
                        if self.forbid.as_deref() == Some(name.as_str()) {
                            return obex::packet(0xC3, &[]);
                        }
                        self.put = Some((name, Vec::new()));
                        h
                    }
                    Some(_) => obex::headers(&pkt[3..]),
                };
                if let (Some(b), Some((_, got))) = (h.body, self.put.as_mut()) {
                    got.extend(b);
                }
                if op == obex::PUT_FINAL {
                    let (name, bytes) = self.put.take().unwrap();
                    self.files.insert((self.at.clone(), name), bytes);
                    obex::packet(obex::SUCCESS, &[])
                } else {
                    obex::packet(obex::CONTINUE, &[])
                }
            }
            obex::DISCONNECT => {
                let _ = self.headers(&pkt[3..]);
                self.connected = false;
                obex::packet(obex::SUCCESS, &[])
            }
            _ => obex::packet(obex::NOT_IMPLEMENTED, &[]),
        }
    }
}

/// The phone's side: its station answers the discovery, takes the connection and hands each OBEX packet to the
/// service, sending back its answer, until the DISCONNECT and the PC closes the link. One that `looks` connects to the
/// PC's own list of services at the first request and lets go of it at once.
async fn phone(mut p: Peer, service: Rc<RefCell<Service>>, looks: bool) -> Result<(), Error> {
    let deadline = p.now() + Duration::from_secs(120);
    while !p.answer_discovery(deadline.saturating_sub(p.now())).await? {
        assert!(p.now() < deadline, "the PC never looked for the phone");
    }
    assert!(p.accept_connection(Duration::from_secs(60)).await?, "no SNRM");
    let mut stream = ObexStream::new();
    let (mut done, mut looked) = (false, !looks);
    p.pump(
        &mut |p: &mut Peer| {
            p.lmp_take()?;
            while !p.events.is_empty() {
                let d = match p.events.remove(0) {
                    Event::Data(OBEX_LSAP, d) => d,
                    Event::Connected(LOOKS_AT) => {
                        p.send_ctrl(IAS_LSAP, LOOKS_AT, LM_DISC, 0x01, &[]);
                        continue;
                    }
                    _ => continue,
                };
                if !core::mem::replace(&mut looked, true) {
                    p.new_conn(LOOKS_AT, IAS_LSAP, false);
                    p.send_ctrl(IAS_LSAP, LOOKS_AT, LM_CONNECT, 0, &[]);
                }
                for pkt in stream.feed(&d) {
                    done |= pkt[0] == obex::DISCONNECT;
                    let a = service.borrow_mut().answer(&pkt);
                    p.ttp_send(OBEX_LSAP, &a)?;
                }
            }
            Ok(done || !p.connected)
        },
        Duration::from_secs(120),
    )
    .await?;
    // the PC closes the link after its DISCONNECT
    let _ = p
        .pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                Ok(!p.connected)
            },
            Duration::from_secs(5),
        )
        .await;
    Ok(())
}

/// One simulated air between the PC's engine and the phone: bytes cross at once, and the clock steps to the earlier
/// deadline. Returns the PC's updates.
fn run(pc: &mut Pc, service: &Rc<RefCell<Service>>) -> Vec<Update> {
    run_with(pc, service, false)
}

/// [`run`] with a phone that `looks` at the PC's services meanwhile.
fn run_with(pc: &mut Pc, service: &Rc<RefCell<Service>>, looks: bool) -> Vec<Update> {
    let io = Io::new(Duration::ZERO);
    let station = Peer::new(
        io.clone(),
        Options {
            seed: 99,
            log: None,
            raw: false,
        },
    );
    let mut task = Task::new(phone(station, Rc::clone(service), looks));
    let mut ended = None;
    let mut now = Duration::ZERO;
    let mut ups = Vec::new();
    let limit = Duration::from_secs(600);
    loop {
        io.tick(now);
        if ended.is_none() {
            ended = task.poll(&io);
        }
        let to_phone = pc.output(now);
        let to_pc = io.output();
        if !to_phone.is_empty() {
            io.input(now, &to_phone);
            if ended.is_none() {
                ended = task.poll(&io);
            }
        }
        if !to_pc.is_empty() {
            pc.input(now, &to_pc);
        }
        pc.drain(&mut ups);
        if (!pc.busy() && !io.has_output()) || now > limit {
            return ups;
        }
        if io.has_output() || pc.has_output() {
            continue; // the same instant: more bytes to cross
        }
        let next = [pc.deadline(), if ended.is_none() { io.deadline() } else { None }]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(now + Duration::from_millis(50));
        now = next.max(now);
        pc.tick(now);
    }
}

fn names(p: &[&str]) -> Vec<String> {
    p.iter().map(|s| (*s).to_owned()).collect()
}

fn job(path: &[&str], make: Option<&str>, objects: &[(&str, &[u8])]) -> Job {
    Job::FolderPut(FolderPut {
        path: names(path),
        make: make.map(str::to_owned),
        objects: objects.iter().map(|(n, b)| ((*n).to_owned(), b.to_vec())).collect(),
        obex_max: 65_535,
        timeout: Duration::from_secs(30),
    })
}

/// The 6600 looks for a computer's PC Suite whenever it has a link, asks our list of services and lets go of it, all
/// while a file is on its way \[C:run\].
#[test]
fn a_phone_that_looks_at_our_services_meanwhile_still_gets_its_file() {
    let service = Rc::new(RefCell::new(Service::new()));
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let jar: Vec<u8> = (0..3000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let id = pc
        .push(job(&["predefjava", "predefgames"], None, &[("Game.jar", &jar)]))
        .unwrap();
    let ups = run_with(&mut pc, &service, true);
    assert!(matches!(finished(&ups, id), Ok(Outcome::FolderPut(_))), "{ups:?}");
    let at = (names(&["predefjava", "predefgames"]), "Game.jar".to_owned());
    assert_eq!(service.borrow().files.get(&at), Some(&jar));
}

#[test]
fn a_suite_goes_down_the_aliases_into_a_folder_of_its_own() {
    let jad: Vec<u8> = (0..200u32).map(|i| b'a' + (i % 26) as u8).collect();
    let jar: Vec<u8> = (0..3000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let service = Rc::new(RefCell::new(Service::new()));
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let j = job(
        &["predefjava", "predefgames"],
        Some("Game"),
        &[("Game.jad", &jad), ("Game.jar", &jar)],
    );
    assert_eq!(j.transport(), Transport::Irda);
    assert_eq!(j.what(), "put 2 file(s) into predefjava/predefgames/Game over infrared");
    let id = pc.push(j).unwrap();
    let ups = run(&mut pc, &service);
    let Ok(Outcome::FolderPut(r)) = finished(&ups, id) else {
        panic!("{ups:?}");
    };
    let sent: Vec<(&str, usize, usize)> = r.put.iter().map(|s| (s.name.as_str(), s.bytes, s.packets)).collect();
    assert_eq!(
        (r.connection, r.max_packet, r.path.clone(), r.made.clone()),
        (
            Some(CID),
            1024,
            names(&["predefjava", "predefgames"]),
            Some(("Game".to_owned(), 0xA1))
        )
    );
    assert_eq!(
        sent,
        [("Game.jad", 200, 2), ("Game.jar", 3000, 4)],
        "the headers alone, then bodies of at most 1,018 bytes (the phone's 1,024 less the packet's and the header's)"
    );
    assert_eq!(r.phone_nickname, ngfxe_pc::irda::NICKNAME);
    let s = service.borrow();
    let folder = names(&["predefjava", "predefgames", "Game"]);
    assert_eq!(s.files.get(&(folder.clone(), "Game.jad".to_owned())), Some(&jad));
    assert_eq!(s.files.get(&(folder, "Game.jar".to_owned())), Some(&jar));
    // the requests' bytes: the measured CONNECT, then each with the Connection-Id first
    let seen = &s.seen;
    assert_eq!(
        &seen[0][..10],
        &[0x80, 0x00, 0x1A, 0x10, 0x00, 0x04, 0x00, 0x46, 0x00, 0x13],
        "the measured CONNECT"
    );
    assert_eq!(&seen[0][10..], &obex::FOLDER_BROWSING);
    let setpaths: Vec<(u8, String)> = seen
        .iter()
        .filter(|p| p[0] == obex::SETPATH)
        .map(|p| {
            let Some(Value::Text(n)) = obex::headers(&p[5..]).fields.get(&obex::HI_NAME).cloned() else {
                panic!("a SETPATH without a Name");
            };
            (p[3], n)
        })
        .collect();
    assert_eq!(
        setpaths,
        [
            (0x02, "predefjava".to_owned()),
            (0x02, "predefgames".to_owned()),
            (0x00, "Game".to_owned())
        ],
        "down the aliases, not made; the suite's folder made"
    );
    let first_puts: Vec<&Vec<u8>> = seen
        .iter()
        .filter(|p| p[0] == obex::PUT && p.get(3) == Some(&obex::HI_CONNECTION_ID))
        .collect();
    assert_eq!(
        first_puts.len(),
        2,
        "each file's first packet carries the Connection-Id"
    );
    let last = seen.last().unwrap();
    assert_eq!(
        last.as_slice(),
        &[0x81, 0x00, 0x08, 0xCB, 0, 0, 0, 1],
        "DISCONNECT on the connection"
    );
    // the progress: the service answered, then each body packet, the two files together
    let progress: Vec<(u64, u64)> = ups
        .iter()
        .filter_map(|u| match u {
            Update::Progress { done, total, .. } => Some((*done, *total)),
            _ => None,
        })
        .collect();
    assert_eq!(
        progress,
        [
            (0, 3200),
            (0, 3200),
            (200, 3200),
            (200, 3200),
            (1218, 3200),
            (2236, 3200),
            (3200, 3200)
        ]
    );
    let notes: Vec<&str> = ups
        .iter()
        .filter_map(|u| match u {
            Update::Note { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for want in [
        "looking for the phone",
        "OBEX CONNECT to the folder-browsing service: 0xa0, connection 1, the phone takes 1024-byte packets",
        "OBEX SETPATH 'predefjava': 0xa0",
        "OBEX SETPATH making 'Game': 0xa1",
        "OBEX PUT 'Game.jar': 3000 byte(s) in 4 packet(s): success",
    ] {
        assert!(notes.contains(&want), "no note {want:?} in {notes:?}");
    }
}

#[test]
fn a_picture_goes_into_its_gallery_folder_and_06_34_s_answer_to_a_folder_made_is_taken() {
    let gif = b"GIF87a...".to_vec();
    let service = Rc::new(RefCell::new(Service::new()));
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let id = pc
        .push(job(&["predefgallery", "predefgraphics"], None, &[("p.gif", &gif)]))
        .unwrap();
    let ups = run(&mut pc, &service);
    let Ok(Outcome::FolderPut(r)) = finished(&ups, id) else {
        panic!("{ups:?}");
    };
    assert_eq!(r.made, None, "no folder made for a picture");
    assert_eq!(
        service
            .borrow()
            .files
            .get(&(names(&["predefgallery", "predefgraphics"]), "p.gif".to_owned())),
        Some(&gif)
    );
    // 06.34 answers a folder made A0: taken as done
    let service = Rc::new(RefCell::new(Service::new()));
    service.borrow_mut().made = obex::SUCCESS;
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let id = pc
        .push(job(
            &["predefjava", "predefapplications"],
            Some("App"),
            &[("App.jar", b"PK")],
        ))
        .unwrap();
    let ups = run(&mut pc, &service);
    let Ok(Outcome::FolderPut(FolderPutResult { made, .. })) = finished(&ups, id) else {
        panic!("{ups:?}");
    };
    assert_eq!(made, &Some(("App".to_owned(), 0xA0)));
}

#[test]
fn a_refusal_is_the_request_and_the_phone_s_response_code() {
    // an alias the phone does not have: Not Found, and nothing put
    let service = Rc::new(RefCell::new(Service::new()));
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let id = pc
        .push(job(&["predefjava", "predefthemes"], None, &[("t.bin", b"x")]))
        .unwrap();
    let ups = run(&mut pc, &service);
    let Err(JobError::Irda(e)) = finished(&ups, id) else {
        panic!("{ups:?}");
    };
    assert_eq!(
        e,
        &Error::Refused {
            what: "SETPATH 'predefthemes'".to_owned(),
            code: 0xC4
        }
    );
    assert_eq!(e.to_string(), "OBEX SETPATH 'predefthemes': the phone answered 0xc4");
    assert!(service.borrow().files.is_empty());
    assert_eq!(
        service.borrow().seen.last().map(|p| p[0]),
        Some(obex::DISCONNECT),
        "the session closed after the refusal: the phone is free for the next"
    );
    // a file the phone forbids: the files before it stay
    let service = Rc::new(RefCell::new(Service::new()));
    service.borrow_mut().forbid = Some("b.txt".to_owned());
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let id = pc
        .push(job(
            &["predefgallery", "predefgraphics"],
            None,
            &[("a.gif", b"GIF89a"), ("b.txt", b"text")],
        ))
        .unwrap();
    let ups = run(&mut pc, &service);
    assert_eq!(
        finished(&ups, id),
        &Err(JobError::Irda(Error::Refused {
            what: "PUT 'b.txt'".to_owned(),
            code: 0xC3
        }))
    );
    assert_eq!(service.borrow().files.len(), 1, "a.gif stayed");
}
