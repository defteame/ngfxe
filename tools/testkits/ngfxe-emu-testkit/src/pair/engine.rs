// SPDX-License-Identifier: MPL-2.0

//! The application engine: the pair's node beside the step node.

use ngfxe_emu_core::{
    AgentId, AgentInfo, ClockDomain, GateReasons, LinkItem, MasterId, PortId, RunExit, Time, Visitor,
};

use super::ends::{Ends, Given};
use super::firmware::{Act, Firmware, Traffic};
use super::{MPU_HZ, TICK, TIME};

/// The engine's MPU clock: a cycle is 78/5 master ticks.
const MPU: ClockDomain = match ClockDomain::from_hz(TIME.master_hz(), MPU_HZ) {
    Some(d) => d,
    None => panic!("a clock of the master"),
};

/// What an action of the engine's firmware takes, in cycles \[S\].
pub const ACTION: u64 = 30;

/// The application engine's MPU beside the step node ([`ngfxe_emu_core::NodeRun`]): held in reset until PURX reaches
/// it, then its firmware's actions and its computing a cycle at a time, asleep when it has nothing to do, woken by what
/// it is given, its transmit FIFO running low and its OS's tick.
///
/// Its time is its devices': at an action, the action's start; while it computes, the MPU's time as far as the next
/// thing its devices do. It returns at every send, so a send carries its time; what a delivery makes it send (RTS)
/// leaves at the delivery's time.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Engine {
    fw: Firmware,
    ends: Ends,
    now: Time,
    /// Held in reset: PURX has not risen.
    reset: bool,
    /// When it left reset; the MPU's cycles since (its time is that of the next cycle's start).
    epoch: Time,
    cycles: u64,
    /// The MPU waits for an interrupt.
    gated: bool,
    /// The OS tick's next time ([`Time::NEVER`] in reset).
    tick_next: Time,
    info: [AgentInfo; 1],
}

impl Engine {
    /// The engine with `traffic`'s firmware, held in reset.
    #[must_use]
    pub fn new(traffic: Traffic) -> Engine {
        let mut e = Engine {
            fw: Firmware::new(traffic, false),
            ends: Ends::new(),
            now: Time::ZERO,
            reset: true,
            epoch: Time::ZERO,
            cycles: 0,
            gated: true,
            tick_next: Time::NEVER,
            info: [AgentInfo {
                id: AgentId(0),
                master: MasterId(1),
                domain: MPU,
                local: Time::ZERO,
            }],
        };
        e.sync();
        e
    }

    /// Its ends of the crossing nets, and what crossed.
    #[must_use]
    pub fn ends(&self) -> &Ends {
        &self.ends
    }

    /// Its firmware.
    #[must_use]
    pub fn firmware(&self) -> &Firmware {
        &self.fw
    }

    /// When it left reset, if it has.
    #[must_use]
    pub fn out_of_reset(&self) -> Option<Time> {
        (!self.reset).then_some(self.epoch)
    }

    /// Its time.
    #[must_use]
    pub fn now(&self) -> Time {
        self.now
    }

    /// Whether its MPU sleeps (or is held in reset).
    #[must_use]
    pub fn asleep(&self) -> bool {
        self.gated
    }

    /// The MPU's time: the start of its next cycle.
    fn local(&self) -> Time {
        MPU.edge_time(self.epoch, self.cycles)
    }

    /// The first cycle that starts at or after `t`.
    fn first_cycle_at(&self, t: Time) -> u64 {
        if t <= self.epoch {
            0
        } else {
            MPU.edges_by(self.epoch, Time(t.0 - 1)) + 1
        }
    }

    fn sync(&mut self) {
        self.info[0].local = if self.reset {
            self.now
        } else {
            self.local().max(self.now)
        };
        self.info[0].domain.gate = if self.reset {
            GateReasons::RESET
        } else if self.gated {
            GateReasons::CLOCK_CONTROL
        } else {
            GateReasons::OPEN
        };
    }

    /// An interrupt: the MPU wakes at its first cycle at or after the engine's time.
    fn wake(&mut self) {
        if self.gated && !self.reset {
            self.gated = false;
            self.cycles = self.cycles.max(self.first_cycle_at(self.now));
        }
    }

    pub(crate) fn agents(&self) -> &[AgentInfo] {
        &self.info
    }

    pub(crate) fn next_due(&self) -> Time {
        if self.reset {
            Time::NEVER
        } else {
            self.ends.next_event().min(self.tick_next)
        }
    }

    /// Runs towards `h` ([`ngfxe_emu_core::NodeRun::run_to`]).
    pub(crate) fn run_to(&mut self, h: Time) -> RunExit {
        let exit = self.run(h);
        self.sync();
        exit
    }

    fn run(&mut self, h: Time) -> RunExit {
        loop {
            if self.reset {
                self.now = self.now.max(h);
                return RunExit::Limit;
            }
            // the devices and the tick at their times; a send returns at once, at its time
            let d = self.ends.devices(self.now);
            if d.wake {
                self.wake();
            }
            if self.tick_next <= self.now {
                self.tick_next = self.tick_next.saturating_add(TICK);
                self.fw.tick();
                self.wake();
            }
            if d.sent {
                return RunExit::Yield;
            }
            if self.now >= h {
                return RunExit::Limit;
            }
            let stop = h.min(self.ends.next_event()).min(self.tick_next);
            if self.gated {
                self.now = stop;
                continue;
            }
            // the MPU runs what starts before `stop`
            let end = self.first_cycle_at(stop);
            if self.cycles >= end {
                self.now = stop;
                continue;
            }
            if self.fw.work > 0 {
                let n = self.fw.work.min(end - self.cycles);
                self.fw.work -= n;
                self.cycles += n;
                continue;
            }
            // an action, at its start: the devices' time moves there
            self.now = self.local().max(self.now);
            match self.fw.act(&mut self.ends, self.now) {
                Act::Sleep => self.gated = true,
                Act::Did => self.cycles += ACTION,
            }
            if self.ends.sending() {
                return RunExit::Yield;
            }
        }
    }

    /// An item given at its time: it acts at once, PURX ending the reset; RTS, when it moved, leaves at once.
    pub(crate) fn deliver(&mut self, port: PortId, item: LinkItem) {
        let at = self.now;
        match self.ends.deliver(at, at, port, item) {
            Given::Purx(true) if self.reset => {
                self.reset = false;
                self.epoch = at;
                self.cycles = 0;
                self.gated = false;
                self.tick_next = at.saturating_add(TICK);
            }
            g => {
                if self.fw.given(g) {
                    self.wake();
                }
            }
        }
        self.sync();
    }

    pub(crate) fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        self.ends.take_sends(out);
    }

    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("now");
        v.u64(&mut self.now.0);
        v.field("reset");
        v.bool(&mut self.reset);
        v.field("epoch");
        v.u64(&mut self.epoch.0);
        v.field("cycles");
        v.u64(&mut self.cycles);
        v.field("gated");
        v.bool(&mut self.gated);
        v.field("tick_next");
        v.u64(&mut self.tick_next.0);
        self.fw.visit(v);
        self.ends.visit(v);
    }

    pub(crate) fn loaded(&mut self) {
        self.sync();
    }
}
