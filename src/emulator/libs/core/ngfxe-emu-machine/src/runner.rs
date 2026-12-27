// SPDX-License-Identifier: MPL-2.0

//! The runner: what item 17's cadences do (the session's drivers), and the machine-level lines.
//!
//! The machine decides when a cadence fires ([`crate::horizon`]), the runner what it does. The machine calls
//! [`Runner::fire`] in the order a–h, with `now` not yet advanced. The runner gets the nodes, never the machine, so it
//! cannot move time, run the step or reorder the cadences.
//!
//! Inputs ([`InputEvent`]) wait in the machine's [`InputQueue`], in step order, until item 17a hands the due ones to
//! [`Runner::fire`].

use alloc::vec::Vec;

use ngfxe_emu_core::{DiagEvent, Input, NodeId, ResetNote, Time};

/// Item 17's cadences, in their order. In item 17 each ends the node's quiet window, except a screenshot.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Cadence {
    /// a. The inputs due now ([`Fire::inputs`]), in order.
    Keys,
    /// b. The host links (FBUS, then IrDA), pumped and paced every 1 ms and every off-branch iteration.
    Links,
    /// c. The outputs tick, then the audio render to [`Fire::now`], every 10 ms and every off-branch iteration.
    Outputs,
    /// d. The scenario's poll, every 262,144 steps; [`Flow::End`] ends the run.
    Scenario,
    /// e. The interactive session's frame, every off-branch iteration (while on, its countdown alone is kept on its
    ///    1/60 s grid, ending no batch).
    Window,
    /// f. The FBUS script's pump, every 256 steps, never while off; [`Flow::End`]: the script is done.
    FbusScript,
    /// g. The network's host script, then the speed report, every 4,096 steps, never while off.
    Network,
    /// h. A screenshot, if the panel's frame changed since [`Fire::shot_gen`].
    Screenshot,
}

/// Whether the run goes on after a cadence.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Flow {
    /// It goes on.
    Go,
    /// The run ends at once, mid-step: this step's device phase does not run.
    End,
}

/// Who queued an input.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum InputFrom {
    /// The run's script, known at build (`--keys`, the power-on press's release). A load keeps its pending events.
    Script,
    /// A session's command, given while the machine runs. A load before it lands drops it: the loaded machine never
    /// saw it.
    Session,
}

/// An input the runner applies at item 17a, on one node. A key wired to two nodes is two events.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct InputEvent {
    /// Applied at item 17a of the step that makes the count `at`.
    pub at: u64,
    /// The node, by the machine's index.
    pub node: NodeId,
    /// What is done.
    pub input: Input,
    /// For an input that can switch the phone on: its name in the power line ("a power-key press").
    pub wake: Option<&'static str>,
    /// Who queued it.
    pub from: InputFrom,
}

/// The inputs queued for the nodes, in time order (stable), and how far the runner has got.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct InputQueue {
    ev: Vec<InputEvent>,
    next: usize,
}

impl InputQueue {
    /// Adds an event after every event due at or before its step (a stable merge), never into the history.
    pub fn push(&mut self, e: InputEvent) {
        let mut i = self.ev.len();
        while i > self.next && self.ev[i - 1].at > e.at {
            i -= 1;
        }
        self.ev.insert(i, e);
    }

    /// The next event's step.
    #[must_use]
    pub fn next_at(&self) -> Option<u64> {
        self.ev.get(self.next).map(|e| e.at)
    }

    /// The events due at `steps` (at or before it), consumed.
    pub fn take_due(&mut self, steps: u64) -> core::ops::Range<usize> {
        let from = self.next;
        while self.next < self.ev.len() && self.ev[self.next].at <= steps {
            self.next += 1;
        }
        from..self.next
    }

    /// The events of a range [`InputQueue::take_due`] returned.
    #[must_use]
    pub fn events(&self, r: core::ops::Range<usize>) -> &[InputEvent] {
        &self.ev[r]
    }

    /// The first pending input that can switch the phone on ([`InputEvent::wake`]).
    #[must_use]
    pub fn first_wake(&self) -> Option<(u64, &'static str)> {
        self.ev[self.next..].iter().find_map(|e| e.wake.map(|w| (e.at, w)))
    }

    /// Re-derives the queue's position from a restored `keys_through`: the events before it are history.
    pub fn rewind(&mut self, keys_through: u64) {
        self.next = self
            .ev
            .iter()
            .position(|e| e.at >= keys_through)
            .unwrap_or(self.ev.len());
    }

    /// Every event, the consumed ones first.
    #[must_use]
    pub fn all(&self) -> &[InputEvent] {
        &self.ev
    }

    /// Keeps only the pending events `keep` takes; the history is never rewritten.
    pub fn retain_pending(&mut self, mut keep: impl FnMut(&InputEvent) -> bool) {
        let mut i = self.next;
        while i < self.ev.len() {
            if keep(&self.ev[i]) {
                i += 1;
            } else {
                self.ev.remove(i);
            }
        }
    }
}

/// What [`Runner::fire`] is given.
#[derive(Debug)]
pub struct Fire<'a> {
    /// Which cadence.
    pub cadence: Cadence,
    /// The step count (in item 17, the step's new count).
    pub steps: u64,
    /// The node's time, not yet advanced (item 17), in master ticks.
    pub now: Time,
    /// The step clock's tick ([`Machine::tick`](crate::Machine::tick)).
    pub tick: u64,
    /// Whether this is an off-branch iteration (item 4) rather than item 17.
    pub off: bool,
    /// [`Cadence::Keys`]: the events due now, in order.
    pub inputs: &'a [InputEvent],
    /// [`Cadence::Screenshot`]: the panel generation last shot (saved in `runner`), for the runner to compare and
    /// update.
    pub shot_gen: &'a mut u64,
}

/// What the switched-off machine does next (the rest of the `power OFF` line).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum OffThen {
    /// The supervisor is in its power-up mode: the sequence starts at once.
    PowerUpAtOnce {
        /// What starts it.
        on_cause: &'static str,
    },
    /// Off until a wake the run reaches.
    Until {
        /// The step it wakes at.
        step: u64,
        /// What wakes it.
        what: &'static str,
    },
    /// Off; the phone's power key or the charger switches it on.
    Window,
    /// Off; the scenario goes on.
    Scenario,
    /// Off; the nodes beside it run on (a joined machine), and the run ends once none has anything left to do.
    Others,
    /// The run ends here.
    RunEnds {
        /// A wake that falls past the budget.
        what: Option<&'static str>,
    },
}

/// Machine-level lines, as data; a frontend renders their text.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum MachineEvent<'a> {
    /// Item 20b: switched off.
    PowerOff {
        /// The step count.
        step: u64,
        /// Why.
        off_cause: &'static str,
        /// What then.
        then: OffThen,
    },
    /// Item 4: PURX released, the phone boots.
    PowerOn {
        /// The step count.
        step: u64,
        /// What switched it on.
        cause: &'static str,
    },
    /// Item 4: nothing can switch it on any more; the run ends.
    NothingWakes {
        /// The step count.
        step: u64,
    },
    /// Item 20c: a software reset.
    Reset {
        /// The step count.
        step: u64,
        /// Which, from where, and why.
        note: ResetNote,
    },
    /// Item 20e: a model's own stop ends the run.
    ModelStop {
        /// The step count.
        step: u64,
        /// The node's report line.
        report: &'a str,
    },
}

/// The session's drivers, called by the step (`N` is the machine's node type).
pub trait Runner<N> {
    /// A cadence falls due (item 17, or an off-branch iteration with [`Fire::off`]). `nodes` are in the machine's
    /// order, the step node first.
    fn fire(&mut self, nodes: &mut [N], f: &mut Fire<'_>) -> Flow;

    /// Whether a scenario is still running: it bounds the off jump and keeps a switched-off run alive
    /// ([`OffThen::Scenario`]).
    fn scenario_running(&self) -> bool {
        false
    }

    /// A rewind trigger (item 20a's new watchdog starvation, 20e's model stop): the ring writes its oldest capture.
    fn rewind_failure(&mut self, what: &str, step: u64) {
        let _ = (what, step);
    }

    /// A diagnostic of node `node`, in order among everything else. The machine names the node: [`DiagEvent`] carries
    /// no id.
    fn diag(&mut self, node: NodeId, d: &DiagEvent) {
        let _ = (node, d);
    }

    /// A machine-level line.
    fn event(&mut self, e: &MachineEvent<'_>) {
        let _ = e;
    }
}

/// A runner that does nothing.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NoRunner;

impl<N> Runner<N> for NoRunner {
    fn fire(&mut self, nodes: &mut [N], f: &mut Fire<'_>) -> Flow {
        let _ = (nodes, f);
        Flow::Go
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(at: u64, id: u16) -> InputEvent {
        InputEvent {
            at,
            node: NodeId(0),
            input: Input::Key { id, down: true },
            wake: None,
            from: InputFrom::Script,
        }
    }

    fn ids(ev: &[InputEvent]) -> Vec<u16> {
        ev.iter()
            .map(|e| match e.input {
                Input::Key { id, .. } => id,
                _ => u16::MAX,
            })
            .collect()
    }

    #[test]
    fn the_input_queue_is_a_stable_merge_that_never_rewrites_history() {
        let mut q = InputQueue::default();
        q.push(key(10, 1));
        q.push(key(5, 2));
        q.push(key(10, 3));
        assert_eq!(ids(q.all()), [2, 1, 3]);
        let r = q.take_due(7);
        assert_eq!(ids(q.events(r)), [2]);
        q.push(key(1, 4)); // late: it cannot go before what already ran
        assert_eq!(q.next_at(), Some(1));
        let r = q.take_due(10);
        assert_eq!(ids(q.events(r)), [4, 1, 3]);
        q.rewind(6);
        assert_eq!(
            q.next_at(),
            Some(10),
            "restored at keys_through 6: the step-5 event is history"
        );
    }

    /// The queue orders by step alone: events of one step keep their queue order across nodes, kinds and sources;
    /// `retain_pending` drops a session's pending events and keeps the history; the first wake is the first pending
    /// event with one.
    #[test]
    fn the_queue_keeps_nodes_kinds_and_hands_in_their_order() {
        let on = |at, node, input, from| InputEvent {
            at,
            node: NodeId(node),
            input,
            wake: None,
            from,
        };
        let lid = Input::Switch { id: 0, position: 1 };
        let reading = Input::Sensor { id: 3, value: 0x155 };
        let mut q = InputQueue::default();
        q.push(on(4, 0, Input::Key { id: 9, down: true }, InputFrom::Script));
        q.push(on(8, 1, lid, InputFrom::Session));
        q.push(on(8, 0, lid, InputFrom::Session));
        q.push(on(8, 0, reading, InputFrom::Session));
        q.push(on(8, 0, reading, InputFrom::Session)); // an equal reading: a second event, after the first
        q.push(on(8, 1, Input::Key { id: 2, down: false }, InputFrom::Script));
        q.push(InputEvent {
            wake: Some("a power-key press"),
            ..on(9, 1, Input::Key { id: 1, down: true }, InputFrom::Script)
        });
        let order: Vec<(u8, Input)> = q.all().iter().map(|e| (e.node.0, e.input)).collect();
        assert_eq!(
            order,
            [
                (0, Input::Key { id: 9, down: true }),
                (1, lid),
                (0, lid),
                (0, reading),
                (0, reading),
                (1, Input::Key { id: 2, down: false }),
                (1, Input::Key { id: 1, down: true }),
            ]
        );
        assert_eq!(q.first_wake(), Some((9, "a power-key press")));
        let _ = q.take_due(4);
        q.retain_pending(|e| e.from == InputFrom::Script);
        assert_eq!(q.all().len(), 3, "the history, and the script's two pending");
        assert_eq!(ids(&q.all()[1..]), [2, 1]);
        let _ = q.take_due(9);
        assert_eq!(q.first_wake(), None, "a wake behind the position is history");
    }
}
