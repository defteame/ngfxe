// SPDX-License-Identifier: MPL-2.0

//! The engines as the virtual PC drives them: sans-IO, on a clock the test moves, with no socket and no thread.
//!
//! - FBUS: [`Pc`] runs gnokii's identify and a script against a scripted phone with synthetic answers: the sequence
//!   bytes (the one-shot 0x20 on every GetModel attempt), 3 s between ignored attempts, every frame ACKed, the
//!   updates in order, the script's progress. A phone that stalls on the identify's two requests together is there by the
//!   first alone.
//! - IrDA: [`Pc`] finds, connects to and pushes to `ngfxe-pc`'s own receiver over one simulated air; the discovery's
//!   slots take seconds of the clock, not of the test.
//! - The queue refuses a job for the other link, runs the rest one at a time, and stops them with a reason.
//! - However an FBUS job ends, a phone that never forgives a wrong sequence number takes the next tool's 0.
//! - A cable left a serial port is brought back, by a session that hears nothing and on request.
//! - A phone without a hardware version is given one and switched off, in that order; one that has a version keeps it.

#[path = "support/air.rs"]
mod air;
#[path = "support/phone.rs"]
mod phone;
#[path = "support/updates.rs"]
mod updates;

use std::time::Duration;

use air::{Air, kept};
use ngfxe_pc::fbus::frame::TYPE_ACK;
use ngfxe_pc::fbus::link::closing_frame;
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_pc::fbus::{Dialect, Memory};
use ngfxe_pc::io::Task;
use ngfxe_pc::irda::{ReceiveResult, receive};
use ngfxe_pc::job::JobError;
use ngfxe_pc::sync::version::{ASSUMED, Given};
use ngfxe_pc::{Job, Outcome, Pc, Transport, Update};
use phone::{Got, MS, Phone, Script_, run_fbus};
use updates::finished;

const VERSION: &[u8] = b"V 9.99\n01-01-26\nXX-99\nPhone\n(c) Test\nZ";

fn at10(id: u8, data: &[u8]) -> Vec<u8> {
    let mut p = vec![0x01, 0x39, 0x00, id, 0, 0, 0, 0, 0, data.len() as u8];
    p.extend_from_slice(data);
    p
}

#[test]
fn an_identify_job_asks_until_the_phone_answers() {
    let mut phone = Phone::new(Box::new(|typ, p, k| {
        if k <= 1 {
            return None; // still starting
        }
        match (typ, p.get(3)) {
            (0x1B, Some(0x07)) => Some(vec![(0x1B, at10(0x08, VERSION))]),
            (0x1B, Some(0x00)) => Some(vec![(0x1B, at10(0x01, b"???????????????\0"))]),
            _ => Some(vec![]),
        }
    }));
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 7);
    let id = pc
        .push(Job::Identify {
            dialect: Dialect::Gnokii,
            boot_timeout: Duration::from_secs(300),
        })
        .unwrap();
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(60));
    let Ok(Outcome::GnokiiIdentity(g)) = finished(&ups, id) else {
        panic!("{ups:?}");
    };
    assert_eq!(
        (
            g.revision.as_str(),
            g.product.as_str(),
            g.model.as_str(),
            g.ppm.as_str(),
            g.imei.as_str()
        ),
        ("V 9.99", "XX-99", "Phone", "Z", "???????????????")
    );
    assert_eq!(
        g.seconds, 0.002,
        "both answers 2 ms after the requests, on the test's clock"
    );
    let seqs: Vec<(u8, Duration)> = phone.sent(0x1B).iter().map(|g| (g.seq(), g.t)).collect();
    let again = Duration::from_millis(2_200);
    assert_eq!(
        seqs,
        [
            (0x60, Duration::ZERO),
            (0x60, again),
            (0x41, again + 2 * MS),
            (0x42, again + 2 * MS)
        ],
        "the ignored attempt, the opening again after the line for a cable left a serial port, the IMEI and the version"
    );
    assert_eq!(phone.lines, 1);
    assert_eq!(phone.sent(TYPE_ACK).len(), 3, "every answer ACKed");
    assert!(matches!(ups.first(), Some(Update::Started { id: i, .. }) if *i == id));
    assert!(!pc.busy() && pc.deadline().is_none());
}

/// The 1100 and the 2300 answer the version, and the IMEI, but of the two asked for together only the first.
#[test]
fn a_phone_that_stalls_on_gnokii_s_identify_is_there() {
    let stalls = || {
        let mut asked_imei = false;
        Phone::new(Box::new(move |typ, p, _| {
            Some(match (typ, p.get(3)) {
                (0x1B, Some(0x07)) if !asked_imei => vec![(0x1B, at10(0x08, VERSION))],
                (0x1B, Some(0x00)) => {
                    asked_imei = true;
                    vec![(0x1B, at10(0x01, b"???????????????\0"))]
                }
                _ => vec![],
            })
        }))
    };
    let ends = |job: Job, phone: &mut Phone| {
        let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 7);
        let id = pc.push(job).unwrap();
        let ups = run_fbus(&mut pc, phone, Duration::from_secs(60));
        finished(&ups, id).clone()
    };
    let identify = Job::Identify {
        dialect: Dialect::Gnokii,
        boot_timeout: Duration::ZERO,
    };
    let r = ends(identify, &mut stalls());
    assert!(matches!(r, Err(JobError::Fbus(_))), "{r:?}");
    let mut phone = stalls();
    assert_eq!(ends(Job::Present, &mut phone), Ok(Outcome::Present));
    assert_eq!(phone.sent(0x1B).len(), 1, "one request");
    // a phone that is off is not there
    let mut off = Phone::new(Box::new(|_, _, _| None));
    let r = ends(Job::Present, &mut off);
    assert!(matches!(r, Err(JobError::Fbus(_))), "{r:?}");
}

#[test]
fn a_script_runs_its_requests_in_order_with_its_progress() {
    let mut phone = Phone::new(Box::new(|typ, p, _| {
        Some(vec![(typ, vec![0x01, 0x00, 0x00, p[3] | 0x80])])
    }));
    let step = |k: u8, carries: u64| Step {
        what: format!("step {k}"),
        typ: 0x6D,
        payload: vec![0x00, 0x01, 0x00, k],
        reply: None,
        msgids: Some(vec![k | 0x80]),
        timeout: Duration::from_secs(5),
        carries,
    };
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
    let id = pc
        .push(Job::Script(Script {
            steps: vec![step(1, 0), step(2, 600), step(3, 400)],
            total: 1000,
        }))
        .unwrap();
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(60));
    let Ok(Outcome::Script(s)) = finished(&ups, id) else {
        panic!("{ups:?}");
    };
    assert_eq!(s.answers.len(), 3);
    assert_eq!(s.answers[2].payload, [0x01, 0x00, 0x00, 0x83]);
    let progress: Vec<(u64, u64)> = ups
        .iter()
        .filter_map(|u| match u {
            Update::Progress { done, total, .. } => Some((*done, *total)),
            _ => None,
        })
        .collect();
    assert_eq!(progress, [(0, 1000), (600, 1000), (1000, 1000)]);
    let notes: Vec<&str> = ups
        .iter()
        .filter_map(|u| match u {
            Update::Note { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(notes, ["step 1 (1 of 3)", "step 2 (2 of 3)", "step 3 (3 of 3)"]);
    let seqs: Vec<u8> = phone.sent(0x6D).iter().map(|g| g.seq()).collect();
    assert_eq!(seqs, [0x60, 0x41, 0x42], "one gnokii session");
}

#[test]
fn the_queue_runs_one_job_at_a_time_and_refuses_the_other_link() {
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
    let push = Job::ObexPush {
        on: Transport::Irda,
        name: String::from("a.vcf"),
        mime: None,
        data: vec![1],
        obex_max: 1024,
        timeout: Duration::from_secs(1),
    };
    assert_eq!(pc.push(push.clone()), Err(push));
    let a = pc.push(Job::ReadSms).unwrap();
    let b = pc
        .push(Job::ReadPhonebook {
            memory: Memory::Sim,
            first: 1,
            last: 2,
        })
        .unwrap();
    // nobody answers: the first waits for its answer, the second waits its turn
    let _ = pc.output(Duration::ZERO);
    assert_eq!(pc.running(), Some(a));
    assert!(pc.deadline().is_some());
    pc.stop_all("the session went back to a snapshot");
    let mut ups = Vec::new();
    pc.drain(&mut ups);
    assert!(matches!(&ups[0], Update::Queued { id, .. } if *id == b));
    assert!(matches!(&ups[1], Update::Started { id, .. } if *id == a));
    assert_eq!(
        finished(&ups, a),
        &Err(JobError::Stopped(String::from("the session went back to a snapshot")))
    );
    assert!(finished(&ups, b).is_err());
    assert!(!pc.busy());
    assert_eq!(
        pc.output(Duration::from_secs(1)),
        closing_frame(),
        "the session that had begun is closed; the one that had not says nothing"
    );
    assert!(pc.output(Duration::from_secs(2)).is_empty());
}

/// The sequence number a phone expects after `frames`, as RH-20 06.34 and NPL-5 03.17 keep it: bit 0x20 sets it to 0,
/// the number expected moves it on, and any other changes nothing.
fn expected_after(frames: &[Got]) -> u8 {
    let mut want = 0u8;
    for g in frames.iter().filter(|g| g.typ != TYPE_ACK) {
        if g.seq() & 0x20 != 0 {
            want = 0;
        }
        if g.seq() & 7 == want {
            want = (want + 1) & 7;
        }
    }
    want
}

#[test]
fn however_a_job_ends_the_phone_expects_the_next_tool_at_0() {
    let model = || Job::Exchange {
        typ: 0x1B,
        payload: vec![0x00, 0x01, 0x00, 0x07, 0x01, 0x00],
    };
    // done, and left unanswered
    for answers in [true, false] {
        let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
        let id = pc.push(model()).unwrap();
        let mut phone = Phone::new(Box::new(move |typ, _, _| {
            Some(if answers && typ == 0x1B {
                vec![(0x1B, vec![0x01, 0x00, 0x00, 0x08])]
            } else {
                Vec::new()
            })
        }));
        let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(60));
        assert_eq!(finished(&ups, id).is_ok(), answers);
        phone.hear(Duration::from_secs(60), &pc.output(Duration::from_secs(60)));
        assert_eq!(expected_after(&phone.got), 0, "answered: {answers}");
        let before = phone.got.len() - 1;
        assert_ne!(expected_after(&phone.got[..before]), 0, "its last frame did that");
    }
    // stopped with a request on its way
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
    let _ = pc.push(model()).unwrap();
    let mut phone = Phone::new(Box::new(|_, _, _| None));
    phone.hear(Duration::ZERO, &pc.output(Duration::ZERO));
    assert_eq!(expected_after(&phone.got), 1);
    pc.stop_running("stopped by the person");
    phone.hear(MS, &pc.output(MS));
    assert_eq!(expected_after(&phone.got), 0);
}

#[test]
fn one_job_is_stopped_whether_it_runs_or_waits() {
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
    let ids = [0; 3].map(|_| pc.push(Job::Reset).unwrap());
    let _ = pc.output(Duration::ZERO);
    assert_eq!(pc.running(), Some(ids[0]));
    pc.stop(ids[1], "stopped by the person");
    pc.stop(ids[0], "stopped by the person");
    let _ = pc.output(MS);
    assert_eq!(pc.running(), Some(ids[2]), "the others go on");
    let mut ups = Vec::new();
    pc.drain(&mut ups);
    for id in &ids[..2] {
        let want = Err(JobError::Stopped(String::from("stopped by the person")));
        assert_eq!(finished(&ups, *id), &want);
    }
}

/// Nokia PC Suite leaves the phone's cable a serial port, where an FBUS frame gets only its own bytes back. A session that
/// hears nothing sends the line that ends it, once, and opens again; a phone that speaks FBUS never hears the line.
#[test]
fn a_cable_left_a_serial_port_is_brought_back() {
    let answers = || -> Script_ {
        Box::new(|typ, _, _| {
            Some(if typ == 0x1B {
                vec![(0x1B, vec![0x01, 0, 0, 0x08])]
            } else {
                Vec::new()
            })
        })
    };
    let model = || Job::Exchange {
        typ: 0x1B,
        payload: vec![0x00, 0x01, 0x00, 0x07, 0x01, 0x00],
    };
    for serial in [true, false] {
        let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
        let id = pc.push(model()).unwrap();
        let mut phone = Phone::new(answers());
        phone.serial = serial;
        let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(60));
        assert!(finished(&ups, id).is_ok(), "{ups:?}");
        assert_eq!(phone.lines, usize::from(serial), "only a phone that says nothing");
        let first = phone.sent(0x1B)[0];
        assert_eq!(first.seq(), 0x60, "the session opens from its start");
        assert!(first.t < Duration::from_secs(3), "{:?}", first.t);
    }
    // a phone that is off: the line once, then the failure it always was
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
    let id = pc.push(model()).unwrap();
    let mut phone = Phone::new(Box::new(|_, _, _| None));
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(60));
    assert!(matches!(finished(&ups, id), Err(JobError::Fbus(_))), "{ups:?}");
    assert_eq!((phone.lines, phone.sent(0x1B).len()), (1, 2));
}

#[test]
fn a_phone_is_made_ready_for_any_tool_on_request() {
    for serial in [false, true] {
        let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
        let id = pc.push(Job::Reset).unwrap();
        // the phone ACKs and answers nothing
        let mut phone = Phone::new(Box::new(|_, _, _| Some(Vec::new())));
        phone.serial = serial;
        let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(60));
        assert_eq!(finished(&ups, id), &Ok(Outcome::Reset));
        assert_eq!(phone.lines, 1, "serial: {serial}");
        assert_eq!(phone.sent(0x10)[0].payload(), [0x00, 0x01, 0x00, 0x10, 0x00]);
        assert_eq!(expected_after(&phone.got), 0);
    }
    // a phone that says nothing fails the job
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 1);
    let id = pc.push(Job::Reset).unwrap();
    let mut silent = Phone::new(Box::new(|_, _, _| None));
    let ups = run_fbus(&mut pc, &mut silent, Duration::from_secs(120));
    assert!(matches!(finished(&ups, id), Err(JobError::Fbus(_))), "{ups:?}");
}

/// The PC's jobs before a phone that runs `receive`: the PC's updates and what the phone received.
fn run_air(pc: &mut Pc, limit: Duration) -> (Vec<Update>, Option<Result<ReceiveResult, ngfxe_pc::irda::Error>>) {
    let mut air = Air::before(pc);
    let (io, mut station) = air.phone();
    let phone = Task::new(async move { receive(&mut station, Duration::from_secs(120), &mut kept).await });
    let got = air.run(&io, phone, limit, |pc, _, _| !pc.busy());
    (air.ups, got)
}

#[test]
fn a_push_over_the_air_arrives_whole_with_its_progress() {
    let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let id = pc
        .push(Job::ObexPush {
            on: Transport::Irda,
            name: String::from("pictures/test.bin"),
            mime: Some(String::from("application/x-test")),
            data: data.clone(),
            obex_max: 1024,
            timeout: Duration::from_secs(60),
        })
        .unwrap();
    let (ups, got) = run_air(&mut pc, Duration::from_secs(600));
    let Ok(Outcome::Pushed(r)) = finished(&ups, id) else {
        panic!("{ups:?}");
    };
    let sent = r.sent.as_ref().unwrap();
    assert_eq!(
        (sent.bytes, sent.packets),
        (3000, 4),
        "the headers alone, then 1,018 + 1,018 + 964 bytes of body"
    );
    assert_eq!(r.phone_nickname, ngfxe_pc::irda::NICKNAME);
    let got = got.expect("the receiver finished").unwrap();
    assert_eq!(got.received.len(), 1);
    let o = &got.received[0];
    assert_eq!(
        (o.name.as_str(), o.bytes, o.length),
        ("pictures/test.bin", 3000, Some(3000))
    );
    assert_eq!(o.kind.as_deref(), Some("application/x-test"), "the job's own OBEX Type");
    assert_eq!(o.body, data);
    let progress: Vec<u64> = ups
        .iter()
        .filter_map(|u| match u {
            Update::Progress { done, .. } => Some(*done),
            _ => None,
        })
        .collect();
    assert_eq!(progress, [0, 1018, 2036, 3000]);
    let notes: Vec<&str> = ups
        .iter()
        .filter_map(|u| match u {
            Update::Note { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for want in [
        "looking for the phone",
        "OBEX CONNECT: 0xa0, the phone takes 8192-byte packets",
    ] {
        assert!(notes.contains(&want), "no note {want:?} in {notes:?}");
    }
}

#[test]
fn discovery_and_an_obex_session_find_the_receiver() {
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let d = pc
        .push(Job::Discover {
            timeout: Duration::from_secs(30),
        })
        .unwrap();
    let (ups, _) = run_air(&mut pc, Duration::from_secs(600));
    let Ok(Outcome::Discovered(found)) = finished(&ups, d) else {
        panic!("{ups:?}");
    };
    assert_eq!(found.phone_nickname, ngfxe_pc::irda::NICKNAME);
    assert_eq!(found.hints, "84 20", "Computer + extension; IrOBEX");
    let c = pc
        .push(Job::ObexConnect {
            timeout: Duration::from_secs(30),
        })
        .unwrap();
    let (ups, got) = run_air(&mut pc, Duration::from_secs(600));
    let Ok(Outcome::ObexConnected(o)) = finished(&ups, c) else {
        panic!("{ups:?}");
    };
    assert_eq!((o.response, o.lsap, o.max_packet), (0xA0, 0x05, 8192));
    let got = got.expect("the receiver finished").unwrap();
    assert!(got.received.is_empty(), "nothing was put");
}

/// A phone whose hardware version is `has`, and that takes a new one with status `takes`; the job gives it `text`.
fn given(has: Option<&'static [u8; 4]>, takes: u8, text: &str) -> (Phone, Result<Outcome, JobError>) {
    let mut phone = Phone::new(Box::new(move |typ, p, _| match (typ, p.get(3)) {
        (0x1B, Some(0x07)) => Some(vec![(
            0x1B,
            has.map_or(vec![0x01, 0x43, 0x00, 0x08, 0x01, 0x00], |v| {
                [
                    &[0x01, 0x43, 0x00, 0x08, 0x00, 0x01, 0x49, 0x0C, 0x00, 0x05][..],
                    v,
                    &[0; 4],
                ]
                .concat()
            }),
        )]),
        (0x1B, Some(0x09)) => Some(vec![(0x1B, vec![0x01, 0x43, 0x00, 0x0A, takes])]),
        (0x15, Some(0x05)) => Some(vec![(0x15, vec![0x01, 0x43, 0x00, 0x68, 0x00, 0x00])]),
        _ => Some(vec![]),
    }));
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 7);
    let id = pc.push(Job::GiveVersion(text.into())).unwrap();
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(60));
    let result = finished(&ups, id).clone();
    (phone, result)
}

#[test]
fn a_phone_without_a_hardware_version_is_given_one() {
    let requests = |phone: &Phone| -> Vec<(u8, Vec<u8>)> {
        let asked = phone.got.iter().filter(|g| matches!(g.typ, 0x1B | 0x15));
        asked.map(|g| (g.typ, g.payload().to_vec())).collect()
    };
    let ask = (0x1B, vec![0x00, 0x01, 0x00, 0x07, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00]);
    let write = (
        0x1B,
        b"\x00\x01\x00\x09\x00\x01\x49\x0C\x00\x000000\x00\x00\x00\x00".to_vec(),
    );
    let off = (0x15, vec![0x00, 0x01, 0x00, 0x05, 0x00, 0x00]);

    let (phone, result) = given(None, 0, ASSUMED);
    assert!(matches!(result, Ok(Outcome::Version(Given::GoesOff))), "{result:?}");
    assert_eq!(requests(&phone), [ask.clone(), write.clone(), off]);

    let (phone, result) = given(Some(b"0660"), 0, ASSUMED);
    assert!(matches!(result, Ok(Outcome::Version(Given::Has))), "{result:?}");
    assert_eq!(requests(&phone), std::slice::from_ref(&ask), "its own stays");

    let (phone, result) = given(None, 1, ASSUMED);
    assert!(matches!(result, Err(JobError::Fbus(_))), "{result:?}");
    assert_eq!(requests(&phone), [ask, write], "refused, so it stays on");

    let (phone, result) = given(None, 0, "66");
    assert!(matches!(result, Err(JobError::Fbus(_))), "{result:?}");
    assert_eq!(requests(&phone), [], "no version of four characters");
}
