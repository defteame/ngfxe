// SPDX-License-Identifier: MPL-2.0

//! [`AbsentNode`]: the place of a board's node the machine runs without, a declared silence (a phone's modem alone,
//! before this build runs its application engine).
//!
//! It keeps the node's index and id in the machine. It has no agent, answers no part of the user's surface, holds no
//! medium, sends nothing and drops what reaches it. Its time is its only state: a joined machine brings every node to
//! the step node's time at a sync point ([`NodeRun::run_to`]).

use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_core::{
    AgentId, AgentInfo, Inspect, Jump, Node, NodeClock, NodeRun, PowerMode, PowerNote, PowerWake, ResetNote, RunExit,
    SectionDecl, StepNode, Time, Visitor,
};

use alloc::string::String;

/// Its one section, `<node id>.absent`: its time.
static SECTIONS: [SectionDecl; 1] = [ngfxe_emu_core::section!("absent", 1)];

/// A node declared absent.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct AbsentNode {
    now: Time,
}

impl Node for AbsentNode {
    fn agents(&self) -> &[AgentInfo] {
        &[]
    }
    fn run_agent(&mut self, _a: AgentId, _limit: Time) -> RunExit {
        RunExit::Gated
    }
    fn kind(&self) -> &'static str {
        "absent"
    }
    fn device_phase(&mut self, now: Time) {
        self.now = now;
    }
    fn next_due(&self) -> Time {
        Time::NEVER
    }
    fn sections(&self) -> &[SectionDecl] {
        &SECTIONS
    }
    fn visit_section(&mut self, _index: usize, v: &mut dyn Visitor) {
        v.u64(&mut self.now.0);
    }
}

impl NodeRun for AbsentNode {
    fn now(&self) -> Time {
        self.now
    }
    fn run_to(&mut self, h: Time) -> RunExit {
        self.now = h;
        RunExit::Limit
    }
}

impl PhoneIo for AbsentNode {}
impl Inspect for AbsentNode {}

/// The machine's node type steps, so this one has the calls; the machine makes them on its first node alone, and a
/// board's step node is never absent (the assembly refuses it).
impl StepNode for AbsentNode {
    fn clock(&self) -> NodeClock {
        NodeClock {
            steps: 0,
            now: self.now,
        }
    }
    fn end_quiet(&mut self, _lines_stale: bool) {}
    fn may_sleep(&self) -> bool {
        true
    }
    fn jump(&mut self, _k: u64, _why: Jump) {}
    fn powered(&self) -> bool {
        false
    }
    fn power_mode(&self) -> PowerMode {
        PowerMode::Off
    }
    fn power_wake(&self) -> PowerWake {
        PowerWake::Never
    }
    fn off_tick(&mut self) -> Option<&'static str> {
        None
    }
    fn power_off(&mut self) -> PowerNote {
        PowerNote::default()
    }
    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }
    fn take_stop(&mut self) -> Option<String> {
        None
    }
}
