// SPDX-License-Identifier: MPL-2.0

//! One state, one file, however it is saved: a save into an older buffer, a measurement, the undo copy of a refused load
//! and each capture of a rewind ring that has gone round, whose buffers are its oldest captures', hold the bytes of a
//! plain save.

use ngfxe_emu_core::{
    AgentId, AgentInfo, Jump, Node, NodeClock, PowerMode, PowerNote, PowerWake, ResetNote, ResultCode, RunExit,
    SectionDecl, StepNode, Time, Visitor, section,
};
use ngfxe_emu_machine::{Machine, MachineConfig};
use ngfxe_emu_state::d4sn::SnapId;
use ngfxe_emu_state::{Rewind, SectionSource};
use ngfxe_emu_testkit::phone;

/// The snapshot header's identity: this node's numbers.
const ID: SnapId = SnapId {
    machine_config: 1,
    firmware: 2,
    options: 3,
    die: 4,
};

/// No section but the node's.
struct NoExtras;

impl SectionSource for NoExtras {
    fn visit_section(&mut self, _: usize, v: &mut dyn Visitor) {
        v.fail(ResultCode::ErrInval, "no extra section".into());
    }
}

const SECTIONS: [SectionDecl; 2] = [section!("count", 1), section!("words", 1)];

/// A node whose list grows and shrinks.
#[derive(Default)]
struct Count {
    count: u64,
    words: Vec<u8>,
}

impl Count {
    /// Leaves the list `len` long, each byte another than before.
    fn work(&mut self, len: usize) {
        self.count += 1;
        self.words = (0..len as u64).map(|k| (k * 7 + self.count) as u8).collect();
    }
}

impl Node for Count {
    fn agents(&self) -> &[AgentInfo] {
        &[]
    }
    fn run_agent(&mut self, _: AgentId, _: Time) -> RunExit {
        RunExit::Limit
    }
    fn device_phase(&mut self, _: Time) {}
    fn next_due(&self) -> Time {
        Time::NEVER
    }
    fn sections(&self) -> &[SectionDecl] {
        &SECTIONS
    }
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match index {
            0 => v.u64(&mut self.count),
            1 => v.rest(&mut self.words),
            _ => v.fail(ResultCode::ErrInval, "no such section".into()),
        }
    }
}

/// The machine here only saves and loads ([`Machine::new`]), so none of it runs.
impl StepNode for Count {
    fn clock(&self) -> NodeClock {
        NodeClock::default()
    }
    fn end_quiet(&mut self, _: bool) {}
    fn may_sleep(&self) -> bool {
        false
    }
    fn jump(&mut self, _: u64, _: Jump) {}
    fn powered(&self) -> bool {
        true
    }
    fn power_mode(&self) -> PowerMode {
        PowerMode::On
    }
    fn power_wake(&self) -> PowerWake {
        PowerWake::Never
    }
    fn off_tick(&mut self) -> Option<&'static str> {
        None
    }
    fn power_off(&mut self) -> PowerNote {
        unreachable!("never run")
    }
    fn sw_reset(&mut self) -> Option<ResetNote> {
        None
    }
    fn take_stop(&mut self) -> Option<String> {
        None
    }
}

/// A machine whose node's list is 1,000 bytes long.
fn machine() -> Machine<Count> {
    let config = MachineConfig {
        step: None,
        ..MachineConfig::stepped(phone::TIME_BASE)
    };
    let mut m = Machine::new(vec![Count::default()], config).expect("one node");
    m.node_mut(0).work(1_000);
    m
}

#[test]
fn a_save_into_an_older_buffer_is_the_plain_save() {
    let mut m = machine();
    let whole = m.save().expect("a save");
    assert_eq!(m.measure(&mut NoExtras).expect("a length"), whole.len());
    for old in [0, 10, 5_000] {
        let into = m.save_into(&mut NoExtras, vec![0xA5; old]).expect("a save");
        assert_eq!(into, whole, "over {old} older bytes");
    }
}

#[test]
fn a_refused_load_leaves_the_state_it_met() {
    let mut m = machine();
    let whole = m.save().expect("a save");
    m.node_mut(0).work(2_000);
    let later = m.save().expect("a save");
    assert!(m.load(&whole[..whole.len() - 1]).is_err());
    assert_eq!(m.save().expect("a save"), later);
    m.load(&whole).expect("a load");
    assert_eq!(m.save().expect("a save"), whole);
}

/// A ring of 3 gone round three times, its captures taken as the session takes them, longer and shorter ones in turn.
#[test]
fn every_capture_of_a_full_ring_is_the_plain_save() {
    let mut m = machine();
    let mut ring = Rewind::new(ID, 3).expect("a ring");
    let mut want = Vec::new();
    for step in 1..=9 {
        m.node_mut(0).work(step as usize * 3_700 % 10_000);
        want.push(m.save().expect("a save"));
        let len = m.measure(&mut NoExtras).expect("a length");
        let buf = m.save_into(&mut NoExtras, ring.take_buffer(len)).expect("a save");
        ring.push(buf, step, step);
        let newest = ring.newest().and_then(|r| ring.slot(r)).expect("the capture");
        assert!(newest.buf == want[step as usize - 1], "the capture at step {step}");
    }
    let oldest = ring.oldest().and_then(|r| ring.slot(r)).expect("the ring is full");
    assert_eq!((oldest.step, ring.n_evicted), (7, 6));
    assert!(oldest.buf == want[6], "the oldest is whole after six went");
}
