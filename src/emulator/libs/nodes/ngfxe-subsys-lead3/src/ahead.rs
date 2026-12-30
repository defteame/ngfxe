// SPDX-License-Identifier: MPL-2.0

//! A DSP that runs ahead of its machine in a node of its own, the second node: the node is a [`Runner`], and [`Second`]
//! drives it. Only the DSP runs there, on copies of the blocks its ports reach, and a record is kept of everything the
//! core took from outside its own memory and gave to it ([`Rec`], in [`Log`]), in the core's order. The machine's node
//! performs the same accesses on the real blocks in their steps and compares; the first difference sets the second
//! node back ([`Second::back`]): to its last kept point, over the known records with their values answered from the
//! record, then on from the true value on true copies of the blocks ([`Runner::Truth`]).
//!
//! So up to the first difference the core ran as it runs in the machine: it was given the same values and the same
//! lines at the same places. A wrong guess costs time only.
//!
//! Most accesses change nothing anyone else looks at (a FIFO's next word, a coder's register). Such a record is quiet
//! ([`Rec::quiet`]): the machine's node may perform it later than in its step, many at once, but before anything else
//! touches what it reached.
//!
//! Nothing here is state: what the machine saves is the machine's node's, which takes the DSP home first
//! ([`Second::home`]).

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use ngfxe_emu_core::{IrqInputs, RunExit, StoreId};

use crate::agent::AgentSave;

/// The steps past the one it needs that the machine's node, having to wait, lets the second make first: at a wake for
/// each step both sides would spend more on the wakes than on the steps.
const BUNCH: u64 = 4_000;

/// ... with `lead` steps ahead at most, of which it is a small part.
pub(crate) fn bunch(lead: u64) -> u64 {
    BUNCH.min(lead / 8)
}

/// What a record is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The core's lines given to it: before its run in the step, or ([`Rec::after`]) after it.
    Lines,
    /// What its receiver heard at the step's top: a sum of it.
    Heard,
    /// A port read, its value.
    PortRead,
    /// A port written.
    PortWrite,
    /// A data word read outside its own memory.
    Read,
    /// A data word written there.
    Write,
    /// The second node cannot take this step: the machine's node runs it. Its value is the reason.
    Home,
}

/// One record.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    /// The step.
    pub step: u64,
    /// The core's pc.
    pub pc: u32,
    /// What it is.
    pub kind: Kind,
    /// For [`Kind::Lines`]: after the run in the step.
    pub after: bool,
    /// Nothing the machine looks at follows from it: it may be performed after its step.
    pub quiet: bool,
    /// The port or the data word.
    pub at: u32,
    /// The value.
    pub value: u64,
}

impl Rec {
    /// `sum` heard at the top of step `step`.
    #[must_use]
    pub const fn heard(step: u64, sum: u64) -> Rec {
        Rec {
            step,
            pc: 0,
            kind: Kind::Heard,
            after: false,
            quiet: false,
            at: 0,
            value: sum,
        }
    }

    /// Whether it is of the step's top, before the core's run there.
    #[must_use]
    pub const fn top(&self) -> bool {
        matches!(self.kind, Kind::Lines | Kind::Heard) && !self.after
    }

    /// The lines `lines` given to the core in step `step`, after its run there or before.
    #[must_use]
    pub const fn lines(step: u64, after: bool, lines: IrqInputs) -> Rec {
        Rec {
            step,
            pc: 0,
            kind: Kind::Lines,
            after,
            quiet: false,
            at: 0,
            value: lines.0,
        }
    }

    /// Step `step` not taken for the reason `why` at `at`.
    #[must_use]
    pub const fn home(step: u64, why: u8, at: u32) -> Rec {
        Rec {
            step,
            pc: 0,
            kind: Kind::Home,
            after: false,
            quiet: false,
            at,
            value: why as u64,
        }
    }
}

/// Where the core goes on after a set-back.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Right after the last record kept, a read whose value is now the true one.
    Access,
    /// At the step's top, its lines given.
    Top(u64),
    /// After its run in the step, its lines given.
    Tail(u64),
}

/// Two bytes a write replaced: the store, the offset there, the bytes.
pub type Replaced = (StoreId, u32, [u8; 2]);

/// The record and its answers, on the second node's bus. `T` is the node's copy of the machine's blocks.
pub struct Log<T> {
    recs: VecDeque<Rec>,
    /// The index of the first record kept.
    base: u64,
    /// The next answer, while the core goes over known records.
    at: u64,
    /// It goes over known records.
    rerun: bool,
    /// The blocks to go on with at the last answer, and whether that answer is an access.
    truth: Option<Box<T>>,
    place: Place,
    /// The bytes its writes outside its internal RAM replaced, oldest first.
    undo: VecDeque<Replaced>,
    undo_base: u64,
    home: Option<(u8, u32)>,
}

impl<T> Default for Log<T> {
    fn default() -> Log<T> {
        Log {
            recs: VecDeque::new(),
            base: 0,
            at: 0,
            rerun: false,
            truth: None,
            place: Place::Access,
            undo: VecDeque::new(),
            undo_base: 0,
            home: None,
        }
    }
}

impl<T> Log<T> {
    fn end(&self) -> u64 {
        self.base + self.recs.len() as u64
    }

    fn get(&self, i: u64) -> Option<&Rec> {
        self.recs.get(usize::try_from(i.checked_sub(self.base)?).ok()?)
    }

    fn clear(&mut self) {
        self.recs.clear();
        self.base = 0;
        self.at = 0;
        self.rerun = false;
        self.truth = None;
        self.undo.clear();
        self.undo_base = 0;
        self.home = None;
    }

    /// Whether the core goes over known records: its ports are answered from them, its blocks are not asked.
    #[must_use]
    #[inline]
    pub const fn rerun(&self) -> bool {
        self.rerun
    }

    /// Appends `r`, what is no access of the core's.
    pub fn note(&mut self, r: Rec) {
        self.recs.push_back(r);
    }

    /// One of the core's accesses outside its own memory in step `step`, done with value `v` (`quiet`: [`Rec::quiet`]):
    /// recorded, or, over known records, answered from them. Returns the value the core takes and, at the last known record, the blocks to go on
    /// with.
    ///
    /// # Panics
    ///
    /// Where the core leaves its record: it is then not the core that made it.
    pub fn access(
        &mut self,
        (step, pc): (u64, u32),
        kind: Kind,
        at: u32,
        v: u16,
        quiet: bool,
    ) -> (u16, Option<Box<T>>) {
        if !self.rerun {
            self.recs.push_back(Rec {
                step,
                pc,
                kind,
                after: false,
                quiet,
                at,
                value: u64::from(v),
            });
            return (v, None);
        }
        let r = self.get(self.at).copied();
        let Some(r) = r.filter(|r| r.step == step && r.pc == pc && r.kind == kind && r.at == at) else {
            let near: Vec<Rec> = (self.at.saturating_sub(12)..self.at + 6)
                .filter_map(|i| self.get(i).copied())
                .collect();
            panic!(
                "the second node leaves its record: {kind:?} {at:06X} at step {step} pc {pc:06X}, known {r:?}; {} of {}..{}, \
                 to {:?}; around it {near:#?}",
                self.at,
                self.base,
                self.end(),
                self.place
            );
        };
        let write = matches!(kind, Kind::PortWrite | Kind::Write);
        assert!(
            !write || r.value == u64::from(v),
            "the second node writes another value: {r:?}, {v:04X}"
        );
        self.at += 1;
        let mut truth = None;
        if self.at == self.end() && self.place == Place::Access {
            self.rerun = false;
            truth = self.truth.take();
        }
        (r.value as u16, truth)
    }

    /// The core cannot take this step here, for the node's reason `why` at `at`.
    #[cold]
    pub fn home(&mut self, why: u8, at: u32) {
        self.home.get_or_insert((why, at));
    }

    /// Before a write of the core's outside its internal RAM: what it replaces.
    #[inline]
    pub fn replaced(&mut self, bytes: Replaced) {
        self.undo.push_back(bytes);
    }
}

/// The second node as [`Second`] drives it.
pub trait Runner {
    /// The machine's blocks as the DSP finds them at one point, copied.
    type Truth;
    /// What of the DSP's own a kept point holds beside its core: its internal RAM, its counts.
    type Kept;
    /// What the DSP goes out with: itself and the machine's blocks.
    type Start;
    /// The DSP itself, as it comes home.
    type Body;
    /// What the host has given the phone to hear while the DSP is out ([`Runner::hear`]).
    type Ears;

    /// Its record.
    fn log(&mut self) -> &mut Log<Self::Truth>;
    /// Its record, to read.
    fn log_ref(&self) -> &Log<Self::Truth>;
    /// Its step.
    fn now(&self) -> u64;
    /// Its clock put to `step`.
    fn set_now(&mut self, step: u64);
    /// The step its blocks have to be looked at next ([`Runner::phase`]).
    fn due(&self) -> u64;
    /// ... put to `step`: nothing of them is due before.
    fn set_due(&mut self, step: u64);
    /// Whether an access touched what a step's end looks at.
    fn touched(&self) -> bool;
    /// ... forgotten.
    fn untouch(&mut self);
    /// The lines its blocks give the core.
    fn lines(&self) -> IrqInputs;
    /// The lines the core has.
    fn given(&self) -> IrqInputs;
    /// Gives the core `lines` at the node's step.
    fn give(&mut self, lines: IrqInputs);
    /// Whether the core's gate is open.
    fn open(&self) -> bool;
    /// The core's instructions.
    fn done(&self) -> u64;
    /// Runs the core in the step in progress, on past its end where nothing meets it, up to step `to`. The node's clock
    /// stands in the step it ended in.
    fn run(&mut self, to: u64) -> RunExit;
    /// Its blocks at the node's step.
    fn phase(&mut self);
    /// Drops what its blocks printed or queued.
    fn hush(&mut self);
    /// Whether something stopped the node; the stop is taken.
    fn take_stop(&mut self) -> bool;
    /// The core's state.
    fn save(&self) -> AgentSave;
    /// What else a kept point holds, in the room of `spare` where one is given.
    fn keep(&self, spare: Option<Self::Kept>) -> Self::Kept;
    /// The DSP as it was at the top of step `step`: its core `agent`, `kept`, and the bytes of `undo` put back, the newest
    /// first.
    fn put_back(&mut self, step: u64, agent: &AgentSave, kept: &Self::Kept, undo: &[Replaced]);
    /// Takes the machine's blocks for its own at the node's step.
    fn take(&mut self, truth: Box<Self::Truth>);
    /// Takes the DSP as `start` has it, at the top of its step with its lines given.
    fn start(&mut self, start: Box<Self::Start>);
    /// The DSP as it stands, on its way home.
    fn body(&mut self) -> Self::Body;
    /// The DSP as it was at a kept point: its core `agent`, `kept`, and the bytes of `undo` put back, the newest first.
    fn body_at(&self, agent: &AgentSave, kept: &Self::Kept, undo: &mut dyn Iterator<Item = &Replaced>) -> Self::Body;
    /// The phone hears `ears` from now on. What the node has taken ahead stands until it is set back.
    fn hear(&mut self, ears: Self::Ears);
    /// Between two runs of the core, as it goes out and before each kept point: the time to give memory back.
    fn tidy(&mut self) {}
}

/// The reason of a second node made here in the place of one that is gone with its processor core ([`crate::safe`]).
pub const GONE: u8 = 0xFC;
/// The reason of a second node whose machine waited for it with neither moving; the node's own reasons are below it.
pub const STILL: u8 = 0xFD;
/// The reason of one whose core stopped.
pub const STOP: u8 = 0xFE;
/// The reason of one that has nothing to do ([`Pace::idle`]).
pub const IDLE: u8 = 0xFF;

/// A point the core may be put back to: the top of a step, its lines given.
struct Point<K> {
    step: u64,
    at: u64,
    undo: u64,
    agent: AgentSave,
    kept: K,
}

/// What it did.
#[derive(Copy, Clone, Debug, Default)]
pub struct Work {
    /// Points kept.
    pub kept: u64,
    /// Set-backs.
    pub backs: u64,
    /// Steps run again over known records.
    pub rerun_steps: u64,
    /// Steps its core ran in.
    pub ran: u64,
    /// Steps it could not take.
    pub homes: u64,
}

/// How it runs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Pace {
    /// Steps between two kept points.
    pub every: u64,
    /// The steps in which a core that ran fewer than so many instructions has nothing to do: it goes home. `None`: it
    /// stays out.
    pub idle: Option<(u64, u64)>,
}

/// A second node at work.
pub struct Second<N: Runner> {
    /// The node.
    pub node: Box<N>,
    points: VecDeque<Point<N::Kept>>,
    spare: Vec<N::Kept>,
    /// How it runs.
    pub pace: Pace,
    front: u64,
    halted: bool,
    /// The step and the core's instructions when it was last seen at work.
    work_at: (u64, u64),
    /// What it did.
    pub work: Work,
}

impl<N: Runner> Second<N> {
    /// The second node over `node`, just built.
    #[must_use]
    pub fn new(node: Box<N>, pace: Pace) -> Second<N> {
        Second {
            node,
            points: VecDeque::new(),
            spare: Vec::new(),
            pace,
            front: 0,
            halted: false,
            work_at: (0, 0),
            work: Work::default(),
        }
    }

    /// Every step below it is done, its records made, and the lines at its top given.
    #[must_use]
    pub const fn front(&self) -> u64 {
        self.front
    }

    /// The core cannot go on here: its last record says why.
    #[must_use]
    pub const fn halted(&self) -> bool {
        self.halted
    }

    /// Record `i`, where it is made and its step done.
    #[must_use]
    pub fn get(&self, i: u64) -> Option<Rec> {
        self.node.log_ref().get(i).copied()
    }

    /// The DSP goes out as `start` has it. Its records count from 0 again.
    pub fn start(&mut self, start: Box<N::Start>) {
        self.node.start(start);
        self.node.tidy();
        self.spare.extend(self.points.drain(..).map(|k| k.kept));
        self.node.log().clear();
        self.halted = false;
        self.node.untouch();
        self.front = self.node.now();
        self.work_at = (self.front, self.node.done());
        self.keep();
    }

    /// The DSP out as `start` has it but for its step: it stands at the top of step `step`, its lines given, with the
    /// records `recs` from number `at` on done after it.
    pub fn again(&mut self, start: Box<N::Start>, step: u64, at: u64, recs: VecDeque<Rec>) {
        self.start(start);
        if let Some(k) = self.points.front_mut() {
            (k.step, k.at) = (step, at);
        }
        let l = self.node.log();
        (l.recs, l.base) = (recs, at);
    }

    /// The step of the oldest point kept.
    pub fn oldest(&self) -> u64 {
        self.points.front().map_or(0, |k| k.step)
    }

    /// The number of the first record after the oldest point kept, and the DSP there.
    pub fn oldest_body(&self) -> (u64, N::Body) {
        let k = self.points.front().expect("a kept point");
        let l = self.node.log_ref();
        let after = l.undo.len() - (k.undo - l.undo_base) as usize;
        let mut undo = l.undo.iter().rev().take(after);
        (k.at, self.node.body_at(&k.agent, &k.kept, &mut undo))
    }

    /// Whether the core has had nothing to do for a while.
    fn idles(&mut self) -> bool {
        let Some((steps, least)) = self.pace.idle else {
            return false;
        };
        let (now, done) = (self.front, self.node.done());
        let (at, from) = self.work_at;
        // a set-back may take both below what they were
        if now < at || done < from || done - from >= least {
            self.work_at = (now, done);
            return false;
        }
        now - at >= steps
    }

    /// Keeps the point it stands at: the top of a step, its lines given.
    fn keep(&mut self) {
        let kept = self.node.keep(self.spare.pop());
        let l = self.node.log_ref();
        let k = Point {
            step: self.node.now(),
            at: l.end(),
            undo: l.undo_base + l.undo.len() as u64,
            agent: self.node.save(),
            kept,
        };
        self.points.push_back(k);
        self.work.kept += 1;
    }

    /// The machine's node has taken the records below `at` and passed step `step`: no set-back goes below either.
    pub fn passed(&mut self, at: u64, step: u64) {
        let mut moved = false;
        while self.points.len() > 1 && self.points[1].at <= at && self.points[1].step <= step {
            if let Some(k) = self.points.pop_front() {
                self.spare.push(k.kept);
            }
            moved = true;
        }
        if moved && let Some((at, undo)) = self.points.front().map(|k| (k.at, k.undo)) {
            let l = self.node.log();
            let n = (at - l.base) as usize;
            l.recs.drain(..n);
            l.base = at;
            let n = (undo - l.undo_base) as usize;
            l.undo.drain(..n);
            l.undo_base = undo;
        }
    }

    /// The lines its blocks give, recorded and given where they moved.
    fn sample(&mut self, after: bool) {
        let lines = self.node.lines();
        if self.node.given() != lines {
            let r = Rec::lines(self.node.now(), after, lines);
            self.node.log().recs.push_back(r);
            self.node.give(lines);
        }
    }

    /// Runs the steps below `limit`; `each`, asked at every run's top, may end it.
    #[inline(never)]
    pub fn run(&mut self, limit: u64, mut each: impl FnMut(&mut Second<N>) -> bool) {
        while !self.halted {
            self.sample(false);
            let now = self.node.now();
            self.front = now;
            if each(self) || now >= limit {
                break;
            }
            if self.idles() {
                self.give_up(IDLE);
                break;
            }
            if self.points.back().is_none_or(|k| now >= k.step + self.pace.every) {
                self.node.tidy();
                self.keep();
            }
            let to = self.node.due().max(now + 1).min(limit);
            if self.node.open() {
                let exit = self.node.run(to);
                self.work.ran += self.node.now() + 1 - now;
                self.ran(exit);
            } else {
                self.node.set_now(to);
                if to >= self.node.due() {
                    self.node.phase();
                }
                self.node.hush();
            }
        }
    }

    /// After the core's run, in the step it ended in.
    fn ran(&mut self, exit: RunExit) {
        self.node.hush();
        let step = self.node.now();
        if self.node.take_stop() || exit == RunExit::Stop {
            self.node.log().home(STOP, 0);
        }
        if let Some((why, at)) = self.node.log().home.take() {
            // the step is the machine's node's: its records go
            let l = self.node.log();
            while l.recs.back().is_some_and(|r| r.step >= step && !r.top()) {
                l.recs.pop_back();
            }
            l.recs.push_back(Rec::home(step, why, at));
            self.halted = true;
            self.front = step;
            self.work.homes += 1;
            return;
        }
        self.sample(true);
        self.node.set_now(step + 1);
        if self.node.touched() || step + 1 >= self.node.due() {
            self.node.phase();
            self.node.hush();
        }
    }

    /// The core goes home at the step it stands at.
    pub fn give_up(&mut self, why: u8) {
        let r = Rec::home(self.front, why, 0);
        self.node.log().recs.push_back(r);
        self.halted = true;
        self.work.homes += 1;
    }

    /// Back to the newest kept point at or before record `at` and step `step`.
    fn go_back(&mut self, at: u64, step: u64) {
        while self.points.len() > 1 && self.points.back().is_some_and(|k| k.at > at || k.step > step) {
            if let Some(k) = self.points.pop_back() {
                self.spare.push(k.kept);
            }
        }
        let k = self.points.back().expect("a kept point");
        assert!(k.at <= at && k.step <= step, "a set-back below the first kept point");
        let l = self.node.log();
        l.home = None;
        l.at = k.at;
        let n = (k.undo - l.undo_base) as usize;
        let mut undo: Vec<Replaced> = l.undo.drain(n..).collect();
        undo.reverse();
        self.node.put_back(k.step, &k.agent, &k.kept, &undo);
        self.node.untouch();
        self.halted = false;
    }

    /// The core over its known records to `place` (or to the last one's access), where `truth`'s blocks take over.
    fn over(&mut self, place: Place, truth: Option<Box<N::Truth>>) {
        let from = self.node.now();
        let l = self.node.log();
        l.rerun = true;
        l.place = place;
        l.truth = truth;
        let last = match place {
            Place::Access => l.get(l.end() - 1).map_or(from, |r| r.step) + 1,
            Place::Top(s) => s,
            Place::Tail(s) => s + 1,
        };
        loop {
            self.known(false);
            let now = self.node.now();
            if place == Place::Top(now) {
                self.arrive();
                break;
            }
            // to the next step whose lines move or whose receiver hears, or the last
            let l = self.node.log();
            let mut stop = last;
            let mut i = l.at;
            while let Some(r) = l.get(i) {
                if matches!(r.kind, Kind::Lines | Kind::Heard) {
                    stop = stop.min(if r.after { r.step + 1 } else { r.step });
                    break;
                }
                i += 1;
            }
            assert!(stop > now, "a record left behind at step {now}: {:?}", l.get(l.at));
            if !self.node.open() {
                self.node.set_now(stop);
                continue;
            }
            self.node.set_due(stop);
            self.node.untouch();
            let exit = self.node.run(stop);
            if !self.node.log().rerun {
                // the true value taken in this step: on from here as in a first run
                self.ran(exit);
                break;
            }
            self.node.hush();
            let _ = self.node.take_stop();
            self.node.log().home = None;
            self.known(true);
            let s = self.node.now();
            if place == Place::Tail(s) {
                self.arrive();
                self.ran(exit);
                break;
            }
            self.node.set_now(s + 1);
        }
        self.work.rerun_steps += self.node.now() - from;
    }

    /// Gives the core the lines the record has at the node's step, before or after its run there; what was heard there is
    /// in the record's values already.
    fn known(&mut self, after: bool) {
        let now = self.node.now();
        loop {
            let l = self.node.log();
            let Some(r) = l
                .get(l.at)
                .copied()
                .filter(|r| matches!(r.kind, Kind::Lines | Kind::Heard) && r.step == now && r.after == after)
            else {
                break;
            };
            l.at += 1;
            if r.kind == Kind::Lines {
                self.node.give(IrqInputs(r.value));
            }
        }
    }

    /// The last known record passed: the true blocks take over.
    fn arrive(&mut self) {
        let l = self.node.log();
        assert_eq!(l.at, l.end(), "records left at the set-back's end");
        l.rerun = false;
        if let Some(t) = l.truth.take() {
            self.node.take(t);
        }
    }

    /// Sets the core back in step `step`: the records from `at` go, `last` comes after them where given, and it goes on at
    /// `place` with `truth`.
    #[inline(never)]
    pub fn back(&mut self, at: u64, last: Option<Rec>, place: Place, step: u64, truth: Box<N::Truth>) {
        self.work.backs += 1;
        self.go_back(at, step);
        let l = self.node.log();
        l.recs.truncate((at - l.base) as usize);
        l.recs.extend(last);
        self.over(place, Some(truth));
        if !self.halted {
            self.sample(false);
            self.front = self.node.now();
        }
    }

    /// The DSP to take home, at the top of step `step`, the records below `at` behind it.
    pub fn home(&mut self, at: u64, step: u64) -> N::Body {
        self.go_back(at, step);
        let l = self.node.log();
        l.recs.truncate((at - l.base) as usize);
        self.over(Place::Top(step), None);
        self.halted = true;
        self.node.body()
    }
}
