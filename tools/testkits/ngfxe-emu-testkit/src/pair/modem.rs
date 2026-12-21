// SPDX-License-Identifier: MPL-2.0

//! The modem: the pair's step node.

use ngfxe_emu_core::{AgentId, AgentInfo, GateReasons, LinkItem, MasterId, NodeClock, PortId, Time, Visitor};

use super::TPS;
use super::ends::Ends;
use super::firmware::{Act, Firmware, Traffic};

/// The modem's MCU as the step node: a step of computing or one action of its firmware a step, its devices at each
/// step's end, asleep (its clock stopped) when its firmware has nothing to do, woken by what it is given and by its
/// transmit FIFO running low.
///
/// What an action sends leaves at the step's end, the next top's time; what its devices send, at the time they act;
/// what a delivery makes it send (RTS), at the next top.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Modem {
    fw: Firmware,
    ends: Ends,
    steps: u64,
    /// Its time in steps: the device phase's.
    now: u64,
    gated: bool,
    /// Something reached it since the device phase (the quiet window); not state.
    touched: bool,
    info: [AgentInfo; 1],
}

impl Modem {
    /// The modem with `traffic`'s firmware, at its first step, running.
    #[must_use]
    pub fn new(traffic: Traffic) -> Modem {
        let mut m = Modem {
            fw: Firmware::new(traffic, true),
            ends: Ends::new(),
            steps: 0,
            now: 0,
            gated: false,
            touched: false,
            info: [AgentInfo {
                id: AgentId(0),
                master: MasterId::MCU,
                domain: super::TIME.step_domain(),
                local: Time::ZERO,
            }],
        };
        m.sync();
        m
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

    /// Whether its MCU sleeps.
    #[must_use]
    pub fn asleep(&self) -> bool {
        self.gated
    }

    fn time(&self) -> Time {
        Time(self.now * TPS)
    }

    fn sync(&mut self) {
        self.info[0].local = Time(self.steps * TPS);
        self.info[0].domain.gate = if self.gated {
            GateReasons::CLOCK_CONTROL
        } else {
            GateReasons::OPEN
        };
    }

    pub(crate) fn agents(&self) -> &[AgentInfo] {
        &self.info
    }

    pub(crate) fn clock(&self) -> NodeClock {
        NodeClock {
            steps: self.steps,
            now: self.time(),
        }
    }

    /// Items 6–16: a step of computing, or an action whose sends leave at the step's end; the count moves on.
    pub(crate) fn step(&mut self) {
        if !self.gated {
            if self.fw.work > 0 {
                self.fw.work -= 1;
            } else if self.fw.act(&mut self.ends, Time((self.now + 1) * TPS)) == Act::Sleep {
                self.gated = true;
            }
        }
        self.steps += 1;
        self.sync();
    }

    /// Item 18 at `t`: the devices at their times.
    pub(crate) fn device_phase(&mut self, t: Time) {
        self.now = t.0 / TPS;
        self.touched = false;
        if self.ends.devices(t).wake {
            self.gated = false;
        }
        self.sync();
    }

    pub(crate) fn next_due(&self) -> Time {
        if self.touched {
            self.time()
        } else {
            self.ends.next_event()
        }
    }

    /// Item 5: whole steps while the MCU runs, up to step `until`, stopping after a step that sent (its action or its
    /// devices). Steps of computing none of whose ends reaches a device's time go in one move, their device phases
    /// having nothing to do.
    pub(crate) fn run_plain(&mut self, until: u64) -> u64 {
        let mut ran = 0;
        while self.steps < until && !self.gated {
            if self.fw.work > 0 && !self.touched {
                // the last step count whose step ends before the devices' next time
                let ev = self.ends.next_event();
                let last = if ev == Time::NEVER {
                    u64::MAX
                } else {
                    ev.0.div_ceil(TPS).saturating_sub(1)
                };
                let k = (until - self.steps)
                    .min(self.fw.work)
                    .min(last.saturating_sub(self.steps));
                if k > 0 {
                    self.steps += k;
                    self.now += k;
                    self.fw.work -= k;
                    ran += k;
                    continue;
                }
            }
            self.step();
            ran += 1;
            self.device_phase(Time((self.now + 1) * TPS));
            if self.ends.sending() {
                break;
            }
        }
        self.sync();
        ran
    }

    pub(crate) fn may_sleep(&self) -> bool {
        self.gated && !self.touched
    }

    pub(crate) fn end_quiet(&mut self) {
        self.touched = true;
    }

    pub(crate) fn jump(&mut self, k: u64) {
        self.steps += k;
        self.now += k;
        self.sync();
    }

    /// An item given at a top: it acts at once; RTS, when it moved, leaves at the next top.
    pub(crate) fn deliver(&mut self, port: PortId, item: LinkItem) {
        let at = self.time();
        let g = self.ends.deliver(at, Time(at.0 + TPS), port, item);
        if self.fw.given(g) {
            self.gated = false;
        }
        self.touched = true;
        self.sync();
    }

    pub(crate) fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        self.ends.take_sends(out);
    }

    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("steps");
        v.u64(&mut self.steps);
        v.field("now");
        v.u64(&mut self.now);
        v.field("gated");
        v.bool(&mut self.gated);
        self.fw.visit(v);
        self.ends.visit(v);
    }

    pub(crate) fn loaded(&mut self) {
        self.touched = false;
        self.sync();
    }
}
