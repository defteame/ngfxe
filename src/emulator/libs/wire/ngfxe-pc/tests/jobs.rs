// SPDX-License-Identifier: MPL-2.0

//! The engines as the virtual PC drives them: sans-IO, on a clock the test moves, with no socket and no thread.
//!
//! - FBUS: [`Pc`] runs gnokii's identify and a script against a scripted phone with synthetic answers: the sequence
//!   bytes (the one-shot 0x20 on every GetModel attempt), 3 s between ignored attempts, every frame ACKed, the
//!   updates in order, the script's progress.
//! - IrDA: [`Pc`] finds, connects to and pushes to `ngfxe-pc`'s own receiver over one simulated air; the discovery's
//!   slots take seconds of the clock, not of the test.
//! - The queue refuses a job for the other link, runs the rest one at a time, and stops them with a reason.

#[path = "support/updates.rs"]
mod updates;

use std::collections::VecDeque;
use std::time::Duration;

use ngfxe_pc::fbus::frame::{DEV_PC, DEV_PHONE, FRAME_ID, TYPE_ACK, build_frame_to, checksum};
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_pc::fbus::{Dialect, Memory};
use ngfxe_pc::io::{Io, Task};
use ngfxe_pc::irda::session::receive;
use ngfxe_pc::irda::{Options, Peer};
use ngfxe_pc::job::JobError;
use ngfxe_pc::{Job, Outcome, Pc, Transport, Update};
use updates::finished;

const MS: Duration = Duration::from_millis(1);

/// A frame the PC sent, as the phone read it.
#[derive(Clone, Debug)]
struct Got {
    typ: u8,
    block: Vec<u8>,
    t: Duration,
}

impl Got {
    fn seq(&self) -> u8 {
        self.block[self.block.len() - 1]
    }
    fn payload(&self) -> &[u8] {
        &self.block[..self.block.len() - 2]
    }
}

/// What the phone answers a request with (type, payload), or `None` to ignore it (no ACK either).
type Script_ = Box<dyn FnMut(u8, &[u8], usize) -> Option<Vec<(u8, Vec<u8>)>>>;

/// A scripted phone on the test's clock: ACKs 1 ms after a request, answers 2 ms after.
struct Phone {
    out: VecDeque<(Duration, Vec<u8>)>,
    rx: Vec<u8>,
    seq: u8,
    script: Script_,
    requests: usize,
    got: Vec<Got>,
}

impl Phone {
    fn new(script: Script_) -> Phone {
        Phone {
            out: VecDeque::new(),
            rx: Vec::new(),
            seq: 0,
            script,
            requests: 0,
            got: Vec::new(),
        }
    }

    fn say(&mut self, at: Duration, typ: u8, payload: &[u8]) {
        let chunks: Vec<&[u8]> = if payload.is_empty() {
            vec![&[][..]]
        } else {
            payload.chunks(120).collect()
        };
        let n = chunks.len();
        for (k, c) in chunks.iter().enumerate() {
            let mut s = self.seq & 7;
            self.seq = (self.seq + 1) & 7;
            if k == 0 {
                s |= 0x40;
            }
            let mut b = c.to_vec();
            b.push((n - k) as u8);
            b.push(s);
            self.out.push_back((at, build_frame_to(typ, &b, DEV_PC, DEV_PHONE)));
        }
    }

    /// Bytes from the PC at `now`.
    fn hear(&mut self, now: Duration, bytes: &[u8]) {
        self.rx.extend_from_slice(bytes);
        loop {
            let Some(i) = self.rx.iter().position(|&b| b == FRAME_ID) else {
                self.rx.clear();
                return;
            };
            self.rx.drain(..i);
            if self.rx.len() < 6 {
                return;
            }
            let n = (usize::from(self.rx[4]) << 8) | usize::from(self.rx[5]);
            let total = 6 + n + (n & 1) + 2;
            if self.rx.len() < total {
                return;
            }
            let f: Vec<u8> = self.rx.drain(..total).collect();
            assert_eq!((f[1], f[2]), (DEV_PHONE, DEV_PC));
            assert_eq!(checksum(&f[..total - 2]), (f[total - 2], f[total - 1]));
            let g = Got {
                typ: f[3],
                block: f[6..6 + n].to_vec(),
                t: now,
            };
            self.got.push(g.clone());
            if g.typ == TYPE_ACK {
                continue;
            }
            self.requests += 1;
            let Some(answers) = (self.script)(g.typ, g.payload(), self.requests) else {
                continue;
            };
            self.out.push_back((
                now + MS,
                build_frame_to(TYPE_ACK, &[g.typ, g.seq() & 0x0F], DEV_PC, DEV_PHONE),
            ));
            for (typ, p) in answers {
                self.say(now + 2 * MS, typ, &p);
            }
        }
    }

    fn sent(&self, typ: u8) -> Vec<&Got> {
        self.got.iter().filter(|g| g.typ == typ).collect()
    }
}

/// Runs the engine against the phone until every job has finished (or `limit` of clock), stepping to the earlier of
/// the engine's deadline and the phone's next frame. Returns the updates in order.
fn run_fbus(pc: &mut Pc, phone: &mut Phone, limit: Duration) -> Vec<Update> {
    let mut now = Duration::ZERO;
    let mut ups = Vec::new();
    loop {
        let out = pc.output(now);
        if !out.is_empty() {
            phone.hear(now, &out);
        }
        pc.drain(&mut ups);
        if !pc.busy() || now > limit {
            return ups;
        }
        let next_phone = phone.out.front().map(|(t, _)| *t);
        let next = [pc.deadline(), next_phone]
            .into_iter()
            .flatten()
            .min()
            .expect("something is due");
        now = next.max(now);
        if next_phone.is_some_and(|t| t <= now) {
            let (_, b) = phone.out.pop_front().unwrap();
            pc.input(now, &b);
        } else {
            pc.tick(now);
        }
    }
}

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
    assert_eq!(
        seqs,
        [
            (0x60, Duration::ZERO),
            (0x61, Duration::from_secs(3)),
            (0x42, Duration::from_secs(3) + 2 * MS),
            (0x43, Duration::from_secs(3) + 2 * MS)
        ],
        "the ignored attempt, 3 s later the answered one (a new gnokii link again), the IMEI and the version"
    );
    assert_eq!(phone.sent(TYPE_ACK).len(), 3, "every answer ACKed");
    assert!(matches!(ups.first(), Some(Update::Started { id: i, .. }) if *i == id));
    assert!(!pc.busy() && pc.deadline().is_none());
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
    assert!(pc.output(Duration::from_secs(1)).is_empty());
}

/// One simulated air between the PC's engine and a station running `receive` (the phone's stand-in): bytes cross at
/// once, and the clock steps to the earlier deadline. Returns the PC's updates and what the station received.
fn run_air(
    pc: &mut Pc,
    limit: Duration,
) -> (
    Vec<Update>,
    Option<Result<ngfxe_pc::irda::ReceiveResult, ngfxe_pc::irda::Error>>,
) {
    let io = Io::new(Duration::ZERO);
    let mut station = Peer::new(
        io.clone(),
        Options {
            seed: 99,
            log: None,
            raw: false,
        },
    );
    let mut task = Task::new(async move {
        let mut keep = |name: &str, _: &[u8]| -> Result<String, String> { Ok(format!("kept/{name}")) };
        receive(&mut station, Duration::from_secs(120), &mut keep).await
    });
    let mut got = None;
    let mut now = Duration::ZERO;
    let mut ups = Vec::new();
    loop {
        io.tick(now);
        if got.is_none() {
            got = task.poll(&io);
        }
        let to_phone = pc.output(now);
        let to_pc = io.output();
        if !to_phone.is_empty() {
            io.input(now, &to_phone);
            if got.is_none() {
                got = task.poll(&io);
            }
        }
        if !to_pc.is_empty() {
            pc.input(now, &to_pc);
        }
        pc.drain(&mut ups);
        if (!pc.busy() && !io.has_output()) || now > limit {
            return (ups, got);
        }
        if io.has_output() || pc.has_output() {
            continue; // the same instant: more bytes to cross
        }
        let next = [pc.deadline(), if got.is_none() { io.deadline() } else { None }]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(now + Duration::from_millis(50));
        now = next.max(now);
        pc.tick(now);
    }
}

#[test]
fn a_push_over_the_air_arrives_whole_with_its_progress() {
    let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let id = pc
        .push(Job::ObexPush {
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
    // a new receiver for each: after a discovery with no connection, a receiver waits for an SNRM (as a phone does)
    // and answers no second discovery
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
