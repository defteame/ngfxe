// SPDX-License-Identifier: MPL-2.0

//! A machine of several nodes run together ([`Machine::joined`], `docs/architecture/machine.md#several-nodes`): the
//! step node (node 0) runs the step, every other node runs beside it to the bounds the machine gives
//! ([`NodeRun::run_to`]), and the board's links ([`Links`]) carry what crosses between them.
//!
//! **The bounds.** A node's *earliest send* is the earliest time it can send anything: its time while an agent runs;
//! with every agent gated, its next due time ([`Node::next_due`]); the next item due to it; and another node's earliest
//! send plus the least latency from that node to it, as a send can wake it. It is never before the node's own time,
//! nor, for the step node, before its next step's top, where what it sends now is stamped; for the step node asleep,
//! its next due time is rounded up to a step's end, where its device phase may send. An item sent at `t` arrives at `t`
//! plus its link's latency or later, so:
//!
//! - the step node runs every step whose top is before the earliest time anything another node sends can arrive (its
//!   *window*), and hands off at the first top at or after the next item due to it, which is delivered there;
//! - a node beside it runs to the least of the others' earliest sends plus their latency to it, given each item at the
//!   item's due time, and never past the step node's next sync point: the next cadence, snapshot point or rewind
//!   capture, the run's target, or the step node's own time while it is off, a reached point waits for its event or a
//!   stop of item 16b waits for the top.
//!
//! Every latency is at least 2 master ticks and no earliest send falls behind its node's time, so each hand-off moves
//! time on.
//!
//! **Sends and deliveries.** The step node's sends are taken once at every top and stamped with its time there: what a
//! step sends leaves at the step's end, at most a step late, as item 16b's device accesses are; its batches end at a
//! step that sent ([`StepNode::run_plain`]). What is due to it is delivered at the first top at or after the due time,
//! as a cadence's input is: its quiet window ends and the next step is general, and what a delivery makes it send at
//! once leaves at the next top, also when the run stops, or is saved and loaded, at the delivery's. A node beside it
//! returns at each send, so its sends carry their own times, and what a delivery makes it send at once (a flow-control
//! line the delivery moved) leaves at the delivery's time.
//!
//! **Sync points.** Before every cadence, every node beside the step node is brought to the step node's time, so the
//! runner sees all of them at one time; so is each at every stop of [`Machine::run`] but a node's halt. The sync points
//! bound how far they run, so none is ahead of the step node at a cadence or a foreseen stop. A stop nothing foresees
//! (a node's halt, a model's stop) may leave the nodes at different times, none past anything another may still send
//! it: a consistent state, saved and resumed as it stands.
//!
//! **While the step node is off** (item 4), the switched-off jump is not bounded by the others. After it, before the
//! always-on part looks, they are brought to its time and what is due to the step node by then is delivered to it off:
//! nothing that reached it without power waits for its power-on. How many iterations the time off takes is the
//! caller's, so what such a delivery does to a node may not depend on its time ([`Node::deliver`]). With no wake to
//! come the run ends only once no other node has anything left to do: none runs, waits for a time of its own or is due
//! an item.
//!
//! So, as the step node stamps its sends with its tops' times and a node beside it returns at each send, a run does not
//! depend on how the caller slices it or where it is saved: only where the hand-offs fall does.
//!
//! [`Node::deliver`]: ngfxe_emu_core::Node::deliver
//! [`Node::next_due`]: ngfxe_emu_core::Node::next_due
//! [`StepNode::run_plain`]: ngfxe_emu_core::StepNode::run_plain

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{LinkFault, LinkItem, Links, NodeId, NodeRun, PortId, RunExit, StepNode, Time};

use crate::config::MachineConfig;
use crate::machine::{BuildError, Machine, RunStop};
use crate::runner::{MachineEvent, Runner};

/// How many times in a row a node beside the step node may return with its time where it was, nothing sent and nothing
/// delivered, before the machine takes it as stuck ([`RunStop::NodeHalted`] with its last exit).
const STUCK_RETURNS: u32 = 64;

/// An item a node gave its links, as the record of them holds it ([`Machine::record_links`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct LinkSend {
    /// The node.
    pub node: NodeId,
    /// Its port.
    pub port: PortId,
    /// When it left the node.
    pub at: Time,
    /// The item.
    pub item: LinkItem,
}

/// What a joined machine adds to a machine of one node: the other nodes' entry points and the links.
pub(crate) struct Joined<N> {
    /// The board's links: what is in flight is theirs.
    pub(crate) links: Box<dyn Links + Send>,
    /// [`NodeRun::now`], [`NodeRun::run_to`] and [`NodeRun::take_halt`] of the machine's node type, kept so the step,
    /// written over any [`StepNode`], reaches them.
    now: fn(&N) -> Time,
    run_to: fn(&mut N, Time) -> RunExit,
    take_halt: fn(&mut N) -> Option<String>,
    /// Each node's earliest send, as last computed, and the time it cannot fall behind.
    es: Vec<Time>,
    floor: Vec<Time>,
    /// Reused: a node's sends; the items due to a node.
    sends: Vec<(PortId, LinkItem)>,
    due: Vec<(PortId, LinkItem)>,
    /// The step count at whose top the step node's sends were last taken: a top takes them once, so what a run that
    /// stopped there finds pending is a delivery's or the caller's, and leaves at the next. Not state: a save is made
    /// at a top whose sends were taken, and a load sets it so.
    taken: u64,
    /// A stop met where the run cannot stop (inside a cadence's sync, at a stop of the run), reported at the next top:
    /// a node's halt, a link's refusal. Not state.
    halt: Option<(NodeId, RunExit)>,
    /// A node's halt ended the run in its words: no node runs on, so each shows where it stood. Not state.
    halted: bool,
    fault: Option<LinkFault>,
    /// The record of what the nodes gave the links, while one is kept. Not state.
    record: Option<Vec<LinkSend>>,
}

impl<N> Joined<N> {
    /// Gives node `node`'s taken sends to the links, stamped `at`: how many went, or the first a link refused, which
    /// drops the rest.
    fn give(&mut self, node: NodeId, at: Time) -> Result<usize, LinkFault> {
        let n = self.sends.len();
        for (port, item) in self.sends.drain(..) {
            if let Some(r) = &mut self.record {
                r.push(LinkSend { node, port, at, item });
            }
            self.links.send(node, port, at, item)?;
        }
        Ok(n)
    }

    /// After a load at the top of step `steps`: its sends taken, nothing latched.
    pub(crate) fn loaded(&mut self, steps: u64) {
        self.taken = steps;
        self.halt = None;
        self.halted = false;
        self.fault = None;
    }
}

impl<N: StepNode + NodeRun> Machine<N> {
    /// Builds a machine of several nodes that runs ([`crate::joined`]): node 0 carries the step clock and runs the
    /// step, every other node runs beside it ([`NodeRun`]), and `links` carry what crosses between them, their sections
    /// after the nodes'. The layout names each node ([`Layout::Tree`](crate::Layout::Tree)).
    ///
    /// # Errors
    ///
    /// No step clock in `cfg`, or as [`Machine::new`].
    pub fn joined(nodes: Vec<N>, links: Box<dyn Links + Send>, cfg: MachineConfig) -> Result<Self, BuildError> {
        if cfg.step.is_none() {
            return Err(BuildError::NoStepClock);
        }
        let n = nodes.len();
        let sections: &dyn Links = &*links;
        let mut m = Self::build(nodes, cfg, Some(sections))?;
        let taken = m.nodes[0].clock().steps;
        m.joined = Some(Box::new(Joined {
            links,
            now: <N as NodeRun>::now,
            run_to: <N as NodeRun>::run_to,
            take_halt: <N as NodeRun>::take_halt,
            es: alloc::vec![Time::ZERO; n],
            floor: alloc::vec![Time::ZERO; n],
            sends: Vec::new(),
            due: Vec::new(),
            taken,
            halt: None,
            halted: false,
            fault: None,
            record: None,
        }));
        m.window = 0;
        Ok(m)
    }
}

impl<N: StepNode> Machine<N> {
    /// The link count the `machine` section records: 0 but in a joined machine. A link whose section may be missing is
    /// left out, for a snapshot from before it was joined has the count without it.
    pub(crate) fn link_count(&self) -> u64 {
        self.joined.as_ref().map_or(0, |j| {
            let later = j.links.sections().iter().filter(|d| d.optional).count();
            (j.links.count() - later) as u64
        })
    }

    /// Keeps a record of what the nodes give the links from here on, what no link carries too, or with `on` false stops
    /// and drops it. An instrument: the run is the same with it. A machine of one node keeps none.
    pub fn record_links(&mut self, on: bool) {
        if let Some(j) = self.joined.as_deref_mut() {
            j.record = on.then(Vec::new);
        }
    }

    /// The record since the last call. Each node's items are in the order it sent them; one node's may stand before
    /// another's earlier ones, as one runs ahead of the other.
    pub fn take_link_record(&mut self) -> Vec<LinkSend> {
        self.joined
            .as_deref_mut()
            .and_then(|j| j.record.as_mut())
            .map_or_else(Vec::new, core::mem::take)
    }

    /// The step node's sends since the last top, stamped with its time now, once a top ([`Joined::taken`]). Called at
    /// every top of a joined machine.
    pub(crate) fn take_step_sends(&mut self) -> Result<(), LinkFault> {
        let Some(j) = self.joined.as_deref_mut() else {
            return Ok(());
        };
        let c = self.nodes[0].clock();
        if j.taken == c.steps {
            return Ok(());
        }
        j.taken = c.steps;
        self.nodes[0].take_sends(&mut j.sends);
        if j.sends.is_empty() {
            return Ok(());
        }
        self.stats.link_sends += j.sends.len() as u64;
        j.give(NodeId(0), c.now).map(|_| ())
    }

    /// A joined machine's work at the run loop's top: the step node's sends, then, where its window ends, the hand-off.
    #[inline(never)]
    pub(crate) fn joined_top<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> Option<RunStop> {
        if let Err(f) = self.take_step_sends() {
            return Some(self.link_stop(runner, &f));
        }
        if self.nodes[0].clock().steps < self.window {
            return None;
        }
        self.hand_off(runner, until)
    }

    /// The step node's window ended: report what was latched, let the others run until nothing can reach the step node
    /// unseen at or before its time, deliver what is due to it, and set its next window.
    fn hand_off<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, until: u64) -> Option<RunStop> {
        if let Some(stop) = self.latched(runner) {
            return Some(stop);
        }
        self.stats.handoffs += 1;
        let c = self.nodes[0].clock();
        let target = self.beside_target(until);
        self.earliest_sends(target);
        if self.earliest_arrival() <= c.now {
            if self.advance_beside(runner, target) {
                return self.latched(runner);
            }
            self.earliest_sends(target);
            debug_assert!(
                self.earliest_arrival() > c.now,
                "every node at its bound leaves the step node a step"
            );
        }
        // what is due to the step node at this top, as a cadence's input: its quiet window ends
        if self.deliver_step(c.now) {
            self.nodes[0].end_quiet(false);
            self.plain_until = 0;
            self.drain_diags(0, runner);
            // it may have woken: its earliest send moved
            self.earliest_sends(target);
        }
        // the window: the steps whose tops come before anything another node sends can arrive, up to the next item due
        let (arrival, next) = (self.earliest_arrival(), self.next_due_to(0));
        let tps = self.tps();
        let steps_to = |t: Time| t.0.saturating_sub(c.now.0).div_ceil(tps);
        self.window = c.steps.saturating_add(steps_to(arrival).min(steps_to(next)).max(1));
        None
    }

    /// Delivers what is due to the step node by `now`, its time. Whether anything was.
    #[inline(never)]
    fn deliver_step(&mut self, now: Time) -> bool {
        let Some(j) = self.joined.as_deref_mut() else {
            return false;
        };
        j.links.take_due(NodeId(0), now, &mut j.due);
        let got = j.due.len();
        for (port, item) in j.due.drain(..) {
            self.nodes[0].deliver(port, item);
        }
        self.stats.link_deliveries += got as u64;
        got > 0
    }

    /// The off branch's jump taken, before the always-on part looks: the other nodes brought to the step node's time,
    /// and what is due to it by then delivered to it off.
    pub(crate) fn deliver_off<R: Runner<N> + ?Sized>(&mut self, runner: &mut R) {
        self.sync_beside(runner);
        self.deliver_step(self.nodes[0].clock().now);
    }

    /// Whether a node beside the step node has anything left to do: an agent of it runs, it is due at a time of its
    /// own, or an item is on its way to it. False in a machine of one node.
    pub(crate) fn others_live(&self) -> bool {
        let Some(j) = self.joined.as_deref() else {
            return false;
        };
        self.nodes.iter().enumerate().skip(1).any(|(i, n)| {
            n.agents().iter().any(|a| a.gate().is_open())
                || !n.next_due().is_never()
                || !j.links.next_due(NodeId(i as u8)).is_never()
        })
    }

    /// How far the nodes beside the step node may run before the step node gets there: its next sync point (the next
    /// cadence, snapshot point or rewind capture, a fold, the run's target); its time while it is off (the next
    /// off-branch iteration brings them on), while a reached point waits for its event, or while an agent's stop waits
    /// for this top.
    #[inline(never)]
    fn beside_target(&self, until: u64) -> Time {
        let c = self.nodes[0].clock();
        if !self.nodes[0].powered() || self.halt.is_some() || self.points.iter().any(|p| !p.done && p.at <= c.steps) {
            return c.now;
        }
        let fold = self.nodes[0].next_general_step(c.steps);
        let h = self.entries(fold).horizon(c.steps).min(until).max(c.steps);
        c.now.saturating_add((h - c.steps).saturating_mul(self.tps()))
    }

    /// Whether the step node sleeps: on, every agent gated, nothing touched.
    fn step_node_asleep(&self) -> bool {
        let n = &self.nodes[0];
        n.powered() && !n.step_agent_runs() && !self.other_agent_runs() && n.may_sleep()
    }

    /// Each node's earliest send ([`Joined::es`]), `target` being the step node's next sync point.
    #[inline(never)]
    fn earliest_sends(&mut self, target: Time) {
        let tps = self.tps();
        let c = self.nodes[0].clock();
        // the step node stamps what it sends at its tops, the next a step on; asleep, nothing runs in it before its
        // next due time or the next cadence (an input) wakes it, and its devices may send in the device phase at the
        // first step's end at or after that time
        let next_top = c.now.saturating_add(tps);
        let own0 = if self.step_node_asleep() {
            let q = self.nodes[0].next_due().min(target);
            Time(q.0.div_ceil(tps).saturating_mul(tps)).max(next_top)
        } else {
            next_top
        };
        let Some(j) = self.joined.as_deref_mut() else {
            return;
        };
        for (i, node) in self.nodes.iter().enumerate() {
            let (floor, own) = if i == 0 {
                (next_top, own0)
            } else {
                let t = (j.now)(node);
                let runs = node.agents().iter().any(|a| a.gate().is_open());
                (t, if runs { t } else { node.next_due().max(t) })
            };
            j.floor[i] = floor;
            j.es[i] = own.min(j.links.next_due(NodeId(i as u8))).max(floor);
        }
        // a send can wake a node: what reaches it from another's earliest send, never before its own floor; a path
        // through every node is at most n - 1 links long
        let n = self.nodes.len();
        for _ in 1..n {
            for to in 0..n {
                for from in (0..n).filter(|&f| f != to) {
                    let l = j.links.lookahead(NodeId(from as u8), NodeId(to as u8));
                    let via = j.es[from].saturating_add(l.0).max(j.floor[to]);
                    if via < j.es[to] {
                        j.es[to] = via;
                    }
                }
            }
        }
    }

    /// The earliest time anything another node sends can reach the step node.
    fn earliest_arrival(&self) -> Time {
        let Some(j) = self.joined.as_deref() else {
            return Time::NEVER;
        };
        (1..self.nodes.len())
            .map(|i| j.es[i].saturating_add(j.links.lookahead(NodeId(i as u8), NodeId(0)).0))
            .fold(Time::NEVER, Time::min)
    }

    /// When the next item in flight reaches node `i`.
    fn next_due_to(&self, i: usize) -> Time {
        self.joined
            .as_deref()
            .map_or(Time::NEVER, |j| j.links.next_due(NodeId(i as u8)))
    }

    /// How far node `i` may run: until anything another node may yet send can reach it, and not past `target`.
    fn bound(&self, i: usize, target: Time) -> Time {
        let Some(j) = self.joined.as_deref() else {
            return target;
        };
        (0..self.nodes.len())
            .filter(|&k| k != i)
            .map(|k| j.es[k].saturating_add(j.links.lookahead(NodeId(k as u8), NodeId(i as u8)).0))
            .fold(target, Time::min)
    }

    /// Runs each node beside the step node to its bound, up to `target`, round after round while one moves. True when
    /// one stopped or a link refused (latched for the next top).
    fn advance_beside<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, target: Time) -> bool {
        loop {
            self.earliest_sends(target);
            let mut moved = false;
            for i in 1..self.nodes.len() {
                let h = self.bound(i, target);
                match self.run_beside(runner, i, h) {
                    Some(m) => moved |= m,
                    None => return true,
                }
            }
            if !moved {
                return false;
            }
        }
    }

    /// Runs node `i` to `h`: each item due to it delivered at its time, before it runs on, and what the delivery made
    /// it send at once stamped with that time; its other sends stamped with its time when it returns. `Some(whether it
    /// moved)`, or `None` when it stopped or a link refused (latched).
    #[inline(never)]
    fn run_beside<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, i: usize, h: Time) -> Option<bool> {
        let id = NodeId(i as u8);
        let (mut moved, mut stuck) = (false, 0);
        loop {
            let Some(j) = self.joined.as_deref_mut() else {
                return Some(moved);
            };
            let t = (j.now)(&self.nodes[i]);
            j.links.take_due(id, t, &mut j.due);
            let got = j.due.len();
            for (port, item) in j.due.drain(..) {
                self.nodes[i].deliver(port, item);
            }
            self.stats.link_deliveries += got as u64;
            let answered = if got > 0 { self.send_beside(i, t)? } else { 0 };
            if t >= h {
                return Some(moved || got > 0);
            }
            let Some(j) = self.joined.as_deref_mut() else {
                return Some(moved);
            };
            let exit = (j.run_to)(&mut self.nodes[i], h.min(j.links.next_due(id)));
            let t2 = (j.now)(&self.nodes[i]);
            let sent = answered + self.send_beside(i, t2)?;
            self.stats.beside_runs += 1;
            self.drain_diags(i, runner);
            let progressed = t2 > t || sent > 0 || got > 0;
            moved |= progressed;
            match exit {
                RunExit::Limit | RunExit::Yield | RunExit::Gated => {
                    stuck = if progressed { 0 } else { stuck + 1 };
                    if stuck >= STUCK_RETURNS {
                        return self.latch_halt(id, exit);
                    }
                }
                stop => return self.latch_halt(id, stop),
            }
        }
    }

    /// Node `i`'s sends, stamped `at`: how many, or `None` when a link refused one (latched for the next top).
    fn send_beside(&mut self, i: usize, at: Time) -> Option<usize> {
        let Some(j) = self.joined.as_deref_mut() else {
            return Some(0);
        };
        self.nodes[i].take_sends(&mut j.sends);
        match j.give(NodeId(i as u8), at) {
            Ok(sent) => {
                self.stats.link_sends += sent as u64;
                Some(sent)
            }
            Err(f) => {
                j.fault.get_or_insert(f);
                self.window = 0;
                None
            }
        }
    }

    /// Latches a node's stop for the next top.
    fn latch_halt(&mut self, node: NodeId, exit: RunExit) -> Option<bool> {
        if let Some(j) = self.joined.as_deref_mut() {
            j.halt.get_or_insert((node, exit));
        }
        self.window = 0;
        None
    }

    /// A stop latched since the last top: a link's refusal ends the run as a model's stop, and so does a node's stop
    /// that says why ([`NodeRun::take_halt`]); any other node's halt stops it.
    fn latched<R: Runner<N> + ?Sized>(&mut self, runner: &mut R) -> Option<RunStop> {
        let j = self.joined.as_deref_mut()?;
        if let Some(f) = j.fault.take() {
            return Some(self.link_stop(runner, &f));
        }
        let (node, exit) = j.halt.take()?;
        if exit == RunExit::Stop
            && let Some(why) = self.nodes.get_mut(usize::from(node.0)).and_then(j.take_halt)
        {
            j.halted = true;
            return Some(self.stop_in_words(runner, &why));
        }
        Some(RunStop::NodeHalted { node, exit })
    }

    /// A link refused an item: the run ends as at a model's stop (item 20e), the report naming the link.
    pub(crate) fn link_stop<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, f: &LinkFault) -> RunStop {
        self.stop_in_words(runner, &f.why)
    }

    /// The run ends as at a model's stop, its report `why`.
    fn stop_in_words<R: Runner<N> + ?Sized>(&mut self, runner: &mut R, why: &str) -> RunStop {
        let s = self.nodes[0].clock().steps;
        runner.event(&MachineEvent::ModelStop { step: s, report: why });
        runner.rewind_failure("model stop", s);
        RunStop::ModelStop
    }

    /// A sync point: every node beside the step node brought to the step node's time (before a cadence, at a stop of
    /// the run). A stop met meanwhile is latched for the next top. Once a node's halt ended the run, none moves.
    pub(crate) fn sync_beside<R: Runner<N> + ?Sized>(&mut self, runner: &mut R) {
        if self.joined.as_deref().is_some_and(|j| j.halted) {
            return;
        }
        let now = self.nodes[0].clock().now;
        let _ = self.advance_beside(runner, now);
    }

    /// After a cadence: what the runner made the other nodes print, and a hand-off at the next top, as the cadence may
    /// have woken any node.
    pub(crate) fn after_fire<R: Runner<N> + ?Sized>(&mut self, runner: &mut R) {
        for i in 1..self.nodes.len() {
            self.drain_diags(i, runner);
        }
        self.window = self.window.min(self.nodes[0].clock().steps);
    }
}
