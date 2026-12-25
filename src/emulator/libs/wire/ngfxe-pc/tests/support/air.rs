// SPDX-License-Identifier: MPL-2.0

//! For the engine's tests: the PC and a phone's station in one air.

use std::time::Duration;

use ngfxe_pc::io::{Io, Task};
use ngfxe_pc::irda::{Options, Peer};
use ngfxe_pc::{Pc, Update};

/// One simulated air between the PC's engine and a phone's station: bytes cross at once, and the clock steps to the
/// earlier deadline.
pub(crate) struct Air<'a> {
    /// The PC.
    pub(crate) pc: &'a mut Pc,
    now: Duration,
    /// What it said so far.
    pub(crate) ups: Vec<Update>,
}

impl<'a> Air<'a> {
    /// The PC with nobody there yet.
    pub(crate) fn before(pc: &'a mut Pc) -> Air<'a> {
        Air {
            pc,
            now: Duration::ZERO,
            ups: Vec::new(),
        }
    }

    /// A phone's station that appears now, and its port.
    pub(crate) fn phone(&self) -> (Io, Peer) {
        let io = Io::new(self.now);
        let opts = Options {
            seed: 99,
            log: None,
            raw: false,
        };
        (io.clone(), Peer::new(io, opts))
    }

    /// Runs both sides until `over`, asked with whether the phone is done, or for `limit`: what the phone came to.
    pub(crate) fn run<T>(
        &mut self,
        io: &Io,
        mut phone: Task<T>,
        limit: Duration,
        mut over: impl FnMut(&mut Pc, &[Update], bool) -> bool,
    ) -> Option<T> {
        let (mut got, limit) = (None, self.now + limit);
        loop {
            io.tick(self.now);
            if got.is_none() {
                got = phone.poll(io);
            }
            let to_phone = self.pc.output(self.now);
            let to_pc = io.output();
            if !to_phone.is_empty() {
                io.input(self.now, &to_phone);
                if got.is_none() {
                    got = phone.poll(io);
                }
            }
            if !to_pc.is_empty() {
                self.pc.input(self.now, &to_pc);
            }
            self.pc.drain(&mut self.ups);
            if (over(self.pc, &self.ups, got.is_some()) && !io.has_output()) || self.now > limit {
                return got;
            }
            if io.has_output() || self.pc.has_output() {
                continue; // the same instant: more bytes to cross
            }
            let next = [self.pc.deadline(), if got.is_none() { io.deadline() } else { None }]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(self.now + Duration::from_millis(50));
            self.now = next.max(self.now);
            self.pc.tick(self.now);
        }
    }
}

/// Where a phone keeps what it receives.
pub(crate) fn kept(name: &str, _: &[u8]) -> Result<String, String> {
    Ok(format!("kept/{name}"))
}
