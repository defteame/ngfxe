// SPDX-License-Identifier: MPL-2.0

//! The FBUS sequences against a scripted phone on a clock the test moves (no socket, no emulator): the sequence
//! bytes of gnokii's and Gammu's sessions, the ACKs, a retransmission ACKed and not kept, the same sequence byte on a
//! new frame, a message in three frames, and the Level 0–1 probes' verdicts. The phone's answers are synthetic: real
//! layouts, made-up values.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use ngfxe_pc_tcp::fbus::frame::{DEV_PC, DEV_PHONE, FRAME_ID, TYPE_ACK, build_frame_to, checksum};
use ngfxe_pc_tcp::fbus::{Dialect, Link, Memory, seq};
use ngfxe_pc_tcp::wire::{Recv, Wire};

/// A frame the PC sent, as the phone read it.
#[derive(Clone, Debug)]
struct Got {
    typ: u8,
    block: Vec<u8>,
    good: bool,
}

impl Got {
    fn seq(&self) -> u8 {
        self.block[self.block.len() - 1]
    }
    fn payload(&self) -> &[u8] {
        &self.block[..self.block.len() - 2]
    }
}

/// What the phone does with a request: the messages it answers with (type, payload), or `None` to ignore it, with no
/// ACK either (a phone whose FBUS driver is not up).
type Script = Box<dyn FnMut(u8, &[u8], usize) -> Option<Vec<(u8, Vec<u8>)>>>;

/// The scripted phone: frames in are parsed and judged, ACKs and answers go out 1 and 2 ms later.
struct Phone {
    now: Duration,
    out: VecDeque<(Duration, Vec<u8>)>,
    rx: Vec<u8>,
    seq: u8,
    script: Script,
    requests: usize,
    got: Vec<Got>,
    /// Every message is sent twice (a phone that did not see the PC's ACK in time).
    twice: bool,
}

impl Phone {
    fn new(script: Script) -> Phone {
        Phone {
            now: Duration::ZERO,
            out: VecDeque::new(),
            rx: Vec::new(),
            seq: 0,
            script,
            requests: 0,
            got: Vec::new(),
            twice: false,
        }
    }

    fn queue(&mut self, at: Duration, typ: u8, block: &[u8]) {
        self.out.push_back((at, build_frame_to(typ, block, DEV_PC, DEV_PHONE)));
    }

    /// A message to the PC, in frames of 120 bytes at most, frames-to-go counting down.
    fn say(&mut self, at: Duration, typ: u8, payload: &[u8]) {
        let chunks: Vec<&[u8]> = if payload.is_empty() {
            vec![&[][..]]
        } else {
            payload.chunks(120).collect()
        };
        let n = chunks.len();
        let mut frames = Vec::new();
        for (k, c) in chunks.iter().enumerate() {
            let mut s = self.seq & 7;
            self.seq = (self.seq + 1) & 7;
            if k == 0 {
                s |= 0x40;
            }
            let mut b = c.to_vec();
            b.push((n - k) as u8);
            b.push(s);
            frames.push(b);
        }
        for b in &frames {
            self.queue(at, typ, b);
            if self.twice {
                self.queue(at, typ, b);
            }
        }
    }

    fn take(&mut self) {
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
            assert_eq!((f[1], f[2]), (DEV_PHONE, DEV_PC), "a frame for the phone from the PC");
            let good = checksum(&f[..total - 2]) == (f[total - 2], f[total - 1]);
            let g = Got {
                typ: f[3],
                block: f[6..6 + n].to_vec(),
                good,
            };
            self.got.push(g.clone());
            if !good || g.typ == TYPE_ACK {
                continue; // a bad checksum is dropped silently; the PC's ACKs are noted
            }
            self.requests += 1;
            let k = self.requests;
            let Some(answers) = (self.script)(g.typ, g.payload(), k) else {
                continue;
            };
            let (t1, t2) = (self.now + Duration::from_millis(1), self.now + Duration::from_millis(2));
            self.queue(t1, TYPE_ACK, &[g.typ, g.seq() & 0x0F]);
            for (typ, p) in answers {
                self.say(t2, typ, &p);
            }
        }
    }

    /// The PC's frames of a type, ACKs aside.
    fn sent(&self, typ: u8) -> Vec<&Got> {
        self.got.iter().filter(|g| g.typ == typ).collect()
    }
}

impl Wire for Phone {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.rx.extend_from_slice(bytes);
        self.take();
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<Recv> {
        match self.out.front() {
            Some((at, _)) if *at <= self.now + timeout => {
                self.now = self.now.max(*at);
                let (_, b) = self.out.pop_front().unwrap();
                buf[..b.len()].copy_from_slice(&b);
                Ok(Recv::Data(b.len()))
            }
            _ => {
                self.now += timeout;
                Ok(Recv::Quiet)
            }
        }
    }

    fn now(&self) -> Duration {
        self.now
    }
}

/// A synthetic version block: revision, date, product, model, copyright, PPM.
const VERSION: &[u8] = b"V 9.99\n01-01-26\nXX-99\nPhone\n(c) Test\nZ";

/// An answer carrying `data` after byte 9 (its length there), msg id `id`.
fn at10(id: u8, data: &[u8]) -> Vec<u8> {
    let mut p = vec![0x01, 0x39, 0x00, id, 0, 0, 0, 0, 0, data.len() as u8];
    p.extend_from_slice(data);
    p
}

/// The phone's side of gnokii's identify, ignoring the first `boot` requests.
fn identify_script(boot: usize) -> Script {
    Box::new(move |typ, p, k| {
        if k <= boot {
            return None;
        }
        match (typ, p.get(3)) {
            (0x1B, Some(0x07)) => Some(vec![(0x1B, at10(0x08, VERSION))]),
            (0x1B, Some(0x00)) if p.get(4) == Some(&0x41) => Some(vec![(0x1B, at10(0x01, b"???????????????\0"))]),
            _ => Some(vec![]),
        }
    })
}

#[test]
fn gnokii_identify_sets_its_one_shot_on_every_attempt() {
    // the opening, said again after the line for a cable left a serial port, and gnokii's next attempt 3 s later
    let mut link = Link::new(Phone::new(identify_script(2)), Dialect::Gnokii);
    let id = seq::gnokii_identify(&mut link, Duration::from_secs(300)).unwrap();
    assert_eq!(
        (
            id.revision.as_str(),
            id.date.as_str(),
            id.product.as_str(),
            id.model.as_str(),
            id.ppm.as_str()
        ),
        ("V 9.99", "01-01-26", "XX-99", "Phone", "Z")
    );
    assert_eq!(id.imei, "???????????????");
    let phone = link.into_wire();
    let seqs: Vec<u8> = phone.sent(0x1B).iter().map(|g| g.seq()).collect();
    // the ignored opening (0x60) twice, the answered attempt (0x61: a new gnokii link again), the IMEI, the version
    assert_eq!(seqs, [0x60, 0x60, 0x61, 0x42, 0x43]);
    // the unanswered attempt waited its 3 s
    assert!(phone.now >= Duration::from_secs(3));
    // every frame the phone sent was ACKed
    let acks: Vec<&Got> = phone.sent(TYPE_ACK);
    assert_eq!(acks.len(), 3, "the GetModel, IMEI and version answers");
    assert_eq!(acks[0].block, [0x1B, 0x00]);
}

#[test]
fn gammu_identify_starts_its_counter_again_on_every_attempt() {
    let script: Script = Box::new(|typ, p, k| {
        if k == 1 {
            return None; // booting
        }
        Some(match typ {
            0xD1 => {
                let mut a = vec![0x01, 0x00, 0x03, 0x00];
                a.extend_from_slice(VERSION);
                vec![(0xD2, a)]
            }
            0x10 => vec![],
            // the PPM (HEADER 07 01 00), the hardware (00 03 02 07 00 02), the product code (00 03 04 0B 00 02),
            // the IMEI (HEADER 00 41), the UEM (00 03 02 07 00 08): Gammu takes any 0x1B answer to each
            0x1B => match (p[1], p[3], p.get(5)) {
                (0x01, 0x07, _) => vec![(0x1B, at10(0x08, VERSION))],
                (0x03, 0x07, Some(0x02)) => vec![(0x1B, at10(0x03, b"0999\0"))],
                (0x03, 0x0B, _) => vec![(0x1B, at10(0x05, b"1234567\0"))],
                (0x01, 0x00, _) => vec![(0x1B, at10(0x01, b"???????????????\0"))],
                (0x03, 0x07, Some(0x08)) => vec![(0x1B, vec![0x03, 0x37, 0x02, 0x08, 0x01, 0x00])],
                _ => vec![],
            },
            0x42 => vec![(0x42, vec![0x01, 0x39, 0x00, 0x08, 0, 0, 0, 0])],
            0x53 => vec![(0x53, vec![0x01, 0x39, 0x00, 0x13, 0x00])],
            _ => vec![],
        })
    });
    let mut link = Link::new(Phone::new(script), Dialect::Gammu);
    let g = seq::gammu_identify(&mut link, Duration::from_secs(300)).unwrap();
    assert_eq!(
        (g.firmware.as_str(), g.model.as_str(), g.name.as_str(), g.ppm.as_str()),
        ("9.99", "XX-99", "Phone", "Z")
    );
    assert_eq!(g.manufactured, "no SIM card");
    assert_eq!(g.hardware.as_deref(), Some("0999"));
    assert_eq!(g.product_code.as_deref(), Some("1234567"));
    assert_eq!(g.imei.as_deref(), Some("???????????????"));
    assert_eq!(g.uem, "03 37 02 08 01 00", "the short answer, whole");
    let phone = link.into_wire();
    let d1: Vec<u8> = phone.sent(0xD1).iter().map(|g| g.seq()).collect();
    assert_eq!(d1, [0x40, 0x40], "each attempt a new Gammu run, no 0x20");
    let order: Vec<u8> = phone.got.iter().filter(|g| g.typ != TYPE_ACK).map(|g| g.typ).collect();
    assert_eq!(
        order,
        [
            0xD1, 0xD1, 0x10, 0x1B, 0x1B, 0x1B, 0x42, 0x42, 0x1B, 0x53, 0x53, 0x53, 0x1B
        ],
        "Gammu's identify, request for request"
    );
}

#[test]
fn a_retransmission_is_acked_again_and_not_kept() {
    let mut phone = Phone::new(Box::new(|_, _, _| Some(vec![(0x1B, at10(0x08, VERSION))])));
    phone.twice = true;
    let mut link = Link::new(phone, Dialect::Gnokii);
    let m = link
        .request(0x1B, &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00], None, Some(&[0x08]))
        .unwrap();
    assert_eq!(m.frames.len(), 1);
    // drain what else is on its way
    while link.pump(Duration::from_millis(50)).unwrap() && link.now() < Duration::from_secs(1) {}
    assert!(link.messages.is_empty(), "the retransmission is not a second message");
    let phone = link.into_wire();
    assert_eq!(phone.sent(TYPE_ACK).len(), 2, "both copies ACKed");
}

/// The phone counts its frames of every type together, and only to eight: an answer eight frames after the last one of
/// its type has the same sequence byte, and is a new answer.
#[test]
fn an_answer_eight_frames_after_the_last_of_its_type_is_kept() {
    let version = || (0x1B, at10(0x08, VERSION));
    let mut link = Link::new(
        Phone::new(Box::new(move |_, _, k| {
            let others = if k == 1 { 0 } else { 7 };
            let mut said = vec![(0x0A, vec![0x01, 0x6A, 0x00, 0x1E, 0x64, 0x3E]); others];
            said.push(version());
            Some(said)
        })),
        Dialect::Gnokii,
    );
    for _ in 0..2 {
        let m = link
            .request(0x1B, &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00], None, Some(&[0x08]))
            .unwrap();
        assert_eq!(m.frames[0].seq(), 0x40);
    }
}

/// The phone of the Level 0–1 probes (synthetic payloads).
fn conformance_script() -> Script {
    Box::new(|typ, p, _| {
        Some(match (typ, p.get(3)) {
            (0x1B, Some(0x07)) => vec![(0x1B, at10(0x08, VERSION))],
            (0x1B, Some(0x7E)) => vec![(0x1B, vec![0x01, 0x37, 0x00, 0xF0, 0x01, 0x7E, 0, 0, 0, 0])],
            (0x99, Some(0x01)) if p[0] == 0x08 => vec![(0x99, vec![0x01, 0x08, 0x00, 0xF0, 0x14, 0x01, 0x01, 0, 0, 0])],
            (0x99, _) => vec![], // a resource nobody serves: ACKed, then silent
            (0x14, Some(0x12)) => {
                let mut a = vec![0x01, 0x23, 0x00, 0x13];
                a.extend((0..354u32).map(|i| i as u8));
                vec![(0x14, a)]
            }
            _ => vec![],
        })
    })
}

#[test]
fn the_level_0_1_probes_give_their_verdicts() {
    let mut link = Link::new(Phone::new(conformance_script()), Dialect::Gnokii);
    let c = seq::conformance(&mut link, Some(seq::SMS_FOLDER_LIST)).unwrap();
    assert_eq!(c.ack.seq, "00");
    assert_eq!(c.ack.wall_ms, Some(1.0));
    assert_eq!(c.answer.wall_ms, Some(2.0));
    assert!(c.bad_checksum.silent);
    assert!(c.bad_checksum.retransmission_answered);
    assert_eq!(c.unknown_resource.sent, "99 00 01 00 01");
    assert!(c.unknown_resource.ack.is_some() && c.unknown_resource.answer.is_none());
    assert_eq!(c.object_with_no_task.sub.as_deref(), Some("14"));
    assert_eq!(c.object_with_no_task.status.as_deref(), Some("01"));
    assert_eq!(c.unknown_msgid.sent, "1B 00 01 00 7e");
    assert_eq!(
        c.unknown_msgid.answer.as_deref(),
        Some("1B 01 37 00 f0 01 7e 00 00 00 00")
    );
    assert_eq!(c.unknown_msgid.sub.as_deref(), Some("01"));
    let sg = c.segmentation.expect("the folder list asked for");
    assert_eq!(sg.frames, 3);
    assert_eq!(sg.ftg, [3, 2, 1]);
    assert_eq!(sg.largest_block, 120);
    assert_eq!(sg.bytes, 358);
    assert!(sg.first_seq_has_0x40);
    let phone = link.into_wire();
    // the bad frame went out once with its checksum broken, then whole, with the same sequence byte
    let bad: Vec<&Got> = phone.got.iter().filter(|g| !g.good).collect();
    assert_eq!(bad.len(), 1);
    let again = phone.got.iter().filter(|g| g.good && g.block == bad[0].block).count();
    assert_eq!(again, 1);
}

#[test]
fn with_no_long_request_the_probes_leave_segmentation_out() {
    let mut link = Link::new(Phone::new(conformance_script()), Dialect::Gnokii);
    let c = seq::conformance(&mut link, None).unwrap();
    assert!(c.ack.wall_ms.is_some() && c.bad_checksum.retransmission_answered);
    assert_eq!(c.unknown_msgid.sub.as_deref(), Some("01"));
    assert_eq!(c.segmentation, None);
    let phone = link.into_wire();
    assert!(phone.got.iter().all(|g| g.typ != 0x14), "nothing of type 0x14 sent");
}

#[test]
fn phonebook_and_sms_decode_the_phone_s_layouts() {
    // a phonebook entry: name block 0x07, group 0x1E, number 0x0B (gnokii's phonebook_decode layout)
    fn block(kind: u8, data: &[u8]) -> Vec<u8> {
        let mut b = vec![kind, 0, 0, (data.len() + 5) as u8, 0xFF];
        b.extend_from_slice(data);
        b
    }
    fn ucs2(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }
    let mut entry = vec![
        0x01, 0x07, 0x00, 0x08, 0, 0, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3,
    ];
    // the name: b[5] its length, b[6..] the text; the group: b[5]; a number: b[9] its length, b[10..] the text
    let name = ucs2("Alice");
    let mut nb = vec![name.len() as u8];
    nb.extend_from_slice(&name);
    entry.extend(block(0x07, &nb));
    entry.extend(block(0x1E, &[6, 0, 0x55]));
    let num = ucs2("+15550001");
    let mut numb = vec![0x0A, 0, 0, 0, num.len() as u8];
    numb.extend_from_slice(&num);
    entry.extend(block(0x0B, &numb));
    let script: Script = Box::new(move |typ, p, _| {
        Some(match (typ, p.get(3)) {
            (0x03, Some(0x0B)) => vec![(0x03, vec![0x01, 0x5C, 0x00, 0x0C, 0x00, 0x01, 0x04, 0, 0, 0x10])],
            (0x03, Some(0x07)) => vec![(0x03, entry.clone())],
            _ => vec![],
        })
    });
    let mut link = Link::new(Phone::new(script), Dialect::Gnokii);
    let w = seq::write_phonebook(&mut link, Memory::Phone, 1, "Alice", "+15550001").unwrap();
    assert!(w.ok, "{}", w.answer);
    let r = seq::read_phonebook(&mut link, Memory::Phone, 1, 1).unwrap();
    assert_eq!(r[0].name.as_deref(), Some("Alice"));
    assert_eq!(r[0].numbers.as_deref(), Some(&[String::from("+15550001")][..]));
    assert_eq!(r[0].group, Some(6));
    let phone = link.into_wire();
    // the write's request: HEADER, 0x0B, the memory and location, three blocks
    let w = phone.sent(0x03)[0];
    assert_eq!(
        &w.payload()[..14],
        &[
            0x00, 0x01, 0x00, 0x0B, 0x00, 0x01, 0x01, 0x00, 0x00, 0x10, 0x02, 0x05, 0x00, 0x01
        ]
    );
    assert_eq!(w.payload()[21], 3);
}
