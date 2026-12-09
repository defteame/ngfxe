// SPDX-License-Identifier: MPL-2.0

//! For the engine's tests: a scripted phone at the cable's far end, on a clock the test moves.

#![allow(dead_code, reason = "each test file uses its part")]

use std::collections::VecDeque;
use std::time::Duration;

use ngfxe_pc::fbus::frame::{DEV_PC, DEV_PHONE, FRAME_ID, TYPE_ACK, build_frame_to, checksum};
use ngfxe_pc::fbus::link::TO_FBUS;
use ngfxe_pc::{Pc, Update};

pub(crate) const MS: Duration = Duration::from_millis(1);

/// A frame the PC sent, as the phone read it.
#[derive(Clone, Debug)]
pub(crate) struct Got {
    pub(crate) typ: u8,
    pub(crate) block: Vec<u8>,
    pub(crate) t: Duration,
}

impl Got {
    pub(crate) fn seq(&self) -> u8 {
        self.block[self.block.len() - 1]
    }
    pub(crate) fn payload(&self) -> &[u8] {
        &self.block[..self.block.len() - 2]
    }
}

/// What the phone answers a request with (type, payload), or `None` to ignore it (no ACK either).
pub(crate) type Script_ = Box<dyn FnMut(u8, &[u8], usize) -> Option<Vec<(u8, Vec<u8>)>>>;

/// A scripted phone on the test's clock: ACKs 1 ms after a request, answers 2 ms after.
pub(crate) struct Phone {
    out: VecDeque<(Duration, Vec<u8>)>,
    rx: Vec<u8>,
    seq: u8,
    script: Script_,
    requests: usize,
    pub(crate) got: Vec<Got>,
    /// The cable is a serial port: the phone gives the PC its own bytes back, until the line that ends it.
    pub(crate) serial: bool,
    /// How often that line came.
    pub(crate) lines: usize,
}

impl Phone {
    pub(crate) fn new(script: Script_) -> Phone {
        Phone {
            out: VecDeque::new(),
            rx: Vec::new(),
            seq: 0,
            script,
            requests: 0,
            got: Vec::new(),
            serial: false,
            lines: 0,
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
    pub(crate) fn hear(&mut self, now: Duration, bytes: &[u8]) {
        self.rx.extend_from_slice(bytes);
        if let Some(i) = self.rx.windows(TO_FBUS.len()).position(|w| w == TO_FBUS) {
            self.lines += 1;
            if self.serial {
                self.serial = false;
                self.rx.drain(..i);
            }
        }
        if self.serial {
            self.out.push_back((now + MS, bytes.to_vec()));
            return;
        }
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

    pub(crate) fn sent(&self, typ: u8) -> Vec<&Got> {
        self.got.iter().filter(|g| g.typ == typ).collect()
    }
}

/// Runs the engine against the phone until every job has finished (or `limit` of clock), stepping to the earlier of
/// the engine's deadline and the phone's next frame. Returns the updates in order.
pub(crate) fn run_fbus(pc: &mut Pc, phone: &mut Phone, limit: Duration) -> Vec<Update> {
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
