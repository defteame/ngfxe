// SPDX-License-Identifier: MPL-2.0

//! **A DSP slot on a mailbox that is not the MDI**: [`DspSlot`] holding a model at a doorbell and two words
//! ([`Doorbell`]: no ring, no record, no `MdiPort`), nothing ([`ngfxe_dsp::NullDsp`]), a replay of recorded answers
//! ([`Answers`]) and the agent's arm. The slot carries no mailbox: its kind, its accessors and a node's own dispatch
//! hold for implementations that know nothing of the MDI, and `NullDsp` is a gated agent on any bus.

use core::convert::Infallible;
use std::collections::VecDeque;

use ngfxe_dsp::{DspSlot, NullDsp};
use ngfxe_emu_core::{DspImpl, RunExit, RunOn, Time};

/// The toy's mailbox: a command word, its answer, and a doorbell the MCU rings.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
struct Doorbell {
    /// The command the MCU wrote.
    command: u16,
    /// The answer the DSP side wrote.
    answer: u16,
    /// The doorbell rung and not yet answered.
    rung: bool,
    /// Answers given.
    answered: u32,
}

impl Doorbell {
    /// The MCU writes `command` and rings.
    fn ring(&mut self, command: u16) {
        self.command = command;
        self.rung = true;
    }

    fn answer(&mut self, a: u16) {
        self.answer = a;
        self.rung = false;
        self.answered += 1;
    }
}

/// A model of the DSP's program at the doorbell: it answers a command with its square.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Squarer {
    /// Commands served.
    served: u32,
}

/// A replay of recorded answers, one per ring.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Answers {
    /// The answers left.
    left: VecDeque<u16>,
}

/// The toy's slot: the model and the replay boxed, nothing for the agent's arm (the agent is a node's), no shadow.
type ToySlot = DspSlot<Box<Squarer>, Box<Answers>, Infallible>;

/// The toy node's device phase: the model serves the doorbell by its rule and the replay from its answers; `Null` and
/// the agent serve nothing here.
fn tick(slot: &mut ToySlot, m: &mut Doorbell) {
    if !m.rung {
        return;
    }
    match slot {
        DspSlot::Hle(s) => {
            s.served += 1;
            m.answer(m.command.wrapping_mul(m.command));
        }
        DspSlot::Replay(r) => {
            if let Some(a) = r.left.pop_front() {
                m.answer(a);
            }
        }
        DspSlot::Null(_) | DspSlot::Lle => {}
        DspSlot::Shadow(x) => match *x {},
    }
}

#[test]
fn the_slot_holds_a_model_of_another_mailbox() {
    let mut slot: ToySlot = DspSlot::Hle(Box::default());
    assert_eq!(slot.kind(), DspImpl::Hle);
    assert_eq!(format!("{slot:?}"), "DspSlot::Hle");
    let mut m = Doorbell::default();
    m.ring(12);
    tick(&mut slot, &mut m);
    assert_eq!((m.answer, m.rung, m.answered), (144, false, 1));
    assert_eq!(slot.hle().map(|s| s.served), Some(1));
    assert!(slot.replay().is_none());
    // a ring answered once
    tick(&mut slot, &mut m);
    assert_eq!(m.answered, 1);
}

#[test]
fn a_replay_answers_from_its_record_and_null_answers_nothing() {
    let mut slot: ToySlot = DspSlot::Replay(Box::new(Answers {
        left: [7, 9].into_iter().collect(),
    }));
    assert_eq!(slot.kind(), DspImpl::Replay);
    let mut m = Doorbell::default();
    for (c, want) in [(3, 7), (4, 9)] {
        m.ring(c);
        tick(&mut slot, &mut m);
        assert_eq!(m.answer, want);
    }
    assert_eq!(slot.replay().map(|r| r.left.len()), Some(0));
    let mut null: ToySlot = DspSlot::Null(NullDsp);
    m.ring(5);
    tick(&mut null, &mut m);
    assert!(m.rung, "nothing behind the mailbox: the ring stays unanswered");
    assert_eq!(null.kind(), DspImpl::Null);
}

#[test]
fn the_agent_s_arm_is_the_node_s_and_null_is_gated_on_any_bus() {
    let mut slot: ToySlot = DspSlot::Lle;
    assert_eq!(slot.kind(), DspImpl::Lle);
    let mut m = Doorbell::default();
    m.ring(2);
    tick(&mut slot, &mut m);
    assert!(
        m.rung,
        "the agent answers through its own code on the node's bus, not the slot"
    );
    // `NullDsp` as an agent: gated for good, whatever its bus
    struct NoBus;
    assert_eq!(
        RunOn::<NoBus>::run(&mut NullDsp, &mut NoBus, Time(1_000)),
        RunExit::Gated
    );
    assert!(slot.hle().is_none());
}
