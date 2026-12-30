// SPDX-License-Identifier: MPL-2.0

//! What a node keeps elsewhere for speed ([`Node::settle`]) comes home before the machine saves its sections: a save, a
//! save into a given buffer, a measurement alone, a load's undo copy and each capture of a rewind ring that has gone
//! round hold the same bytes as the machine whose node keeps nothing elsewhere.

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

/// A node whose work grows a list. `apart`, it lies elsewhere until the node is settled: the sections lack it.
#[derive(Default)]
struct Halves {
    apart: bool,
    count: u64,
    words: Vec<u8>,
    out: Vec<u8>,
}

impl Halves {
    fn work(&mut self, bytes: usize) {
        let from = self.count + self.out.len() as u64;
        let done = (from..from + bytes as u64).map(|k| (k * 7) as u8);
        if self.apart {
            self.out.extend(done);
        } else {
            self.words.extend(done);
            self.count += bytes as u64;
        }
    }
}

impl Node for Halves {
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
    fn settle(&mut self) {
        self.count += self.out.len() as u64;
        self.words.append(&mut self.out);
    }
}

/// The machine here only saves and loads ([`Machine::new`]), so none of it runs.
impl StepNode for Halves {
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

/// A machine whose node has done 1,000 bytes of work, elsewhere where it is `apart`.
fn machine(apart: bool) -> Machine<Halves> {
    let node = Halves {
        apart,
        ..Halves::default()
    };
    let config = MachineConfig {
        step: None,
        ..MachineConfig::stepped(phone::TIME_BASE)
    };
    let mut m = Machine::new(vec![node], config).expect("one node");
    m.node_mut(0).work(1_000);
    m
}

#[test]
fn a_save_holds_what_was_elsewhere() {
    let whole = machine(false).save().expect("a save");
    assert_eq!(machine(true).save().expect("a save"), whole, "a save");
    let old = vec![0xA5; 5_000];
    let into = machine(true).save_into(&mut NoExtras, old).expect("a save");
    assert_eq!(into, whole, "a save into an older buffer, nothing measured before");
    let len = machine(true).measure(&mut NoExtras).expect("a length");
    assert_eq!(len, whole.len(), "a measurement, nothing saved after");
}

/// The refused load's undo copy: the node goes on with the work that was elsewhere when the load began.
#[test]
fn a_refused_load_keeps_what_was_elsewhere() {
    let whole = machine(false).save().expect("a save");
    let mut m = machine(true);
    let mut cut = whole.clone();
    cut.truncate(whole.len() - 1);
    assert!(m.load(&cut).is_err());
    assert_eq!(m.save().expect("a save"), whole);
    m.node_mut(0).work(10);
    m.load(&whole).expect("a load");
    assert_eq!(
        m.save().expect("a save"),
        whole,
        "the work after the save is gone with the load"
    );
}

/// A ring of 3 gone round three times, its captures taken as the session takes them, with work elsewhere at each.
#[test]
fn every_capture_of_a_full_ring_holds_what_was_elsewhere() {
    let (mut one, mut two) = (machine(false), machine(true));
    let mut ring = Rewind::new(ID, 3).expect("a ring");
    let mut want = Vec::new();
    for step in 1..=9 {
        for m in [&mut one, &mut two] {
            m.node_mut(0).work(step as usize * 37 % 100);
        }
        want.push(one.save().expect("a save"));
        assert!(!two.nodes()[0].out.is_empty(), "work is elsewhere at step {step}");
        let len = two.measure(&mut NoExtras).expect("a length");
        let buf = two.save_packed(&mut NoExtras, ring.take_buffer()).expect("a save");
        assert_eq!(buf.len(), len, "as measured");
        ring.push(buf, step, step);
        let newest = ring.newest().and_then(|r| ring.slot(r)).expect("the capture");
        assert!(
            newest.buf.to_vec() == want[step as usize - 1],
            "the capture at step {step}"
        );
    }
    let oldest = ring.oldest().and_then(|r| ring.slot(r)).expect("the ring is full");
    assert_eq!((oldest.step, ring.n_evicted), (7, 6));
    assert!(oldest.buf.to_vec() == want[6], "the oldest is whole after six went");
}
