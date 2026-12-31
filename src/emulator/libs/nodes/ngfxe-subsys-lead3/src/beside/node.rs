// SPDX-License-Identifier: MPL-2.0

//! A machine's node whose DSP can go out ([`NearNode`]), and what it does at a step's end: whether the DSP goes, its
//! place in the step while it is out, and its way home.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{GateReasons, IrqInputs};

use super::near::{perform, put_back, wait};
use super::{ASK, Beside, Came, For, IDLE, LOOK, Making, Near, PeerOf, StartOf, TwoCoresStats, WORKS};
use crate::ahead::{self, Kind, Place, Rec, Second};
use crate::gain::{Load, Stretch};
use crate::line::{Lined, Wired};
use crate::peer::Peer;

/// What makes a second node, on the thread it is to run on.
pub type Maker<F> = Box<dyn FnOnce() -> Option<Second<<F as Near>::Far>> + Send>;

/// The machine's node. Its DSP is an agent whose record it keeps.
pub trait NearNode: Sized {
    /// Its bus.
    type Bus: Near;
    /// What stands before a run of the DSP's and is asked for after it ([`NearNode::before_run`]).
    type Before;

    /// Its bus.
    fn bus(&self) -> &Self::Bus;
    /// ... to change.
    fn bus_mut(&mut self) -> &mut Self::Bus;

    /// The DSP's gate; `None` in a node without its core.
    fn dsp_gate(&self) -> Option<GateReasons>;
    /// The core's instructions.
    fn dsp_done(&self) -> Option<u64>;
    /// The lines the core has.
    fn dsp_given(&self) -> IrqInputs;

    /// The device phase at the context's step.
    fn blocks_phase(&mut self);
    /// Whether the DSP can run on a core of its own as the machine's blocks are: with power, not held, no reset asked.
    fn fits(&self) -> bool;
    /// Whether nothing else of the node's keeps the DSP here at the step's top: a transfer of its DMA's, somebody who
    /// looks at each of its steps, a stop.
    fn free(&self) -> bool;
    /// The DSP's inputs sampled at the context's step, and its record with it.
    fn sample_dsp(&mut self);
    /// The agents' records after what was done in the DSP's place of the step.
    fn refresh(&mut self);
    /// Before the first of the DSP's accesses in its place of the step: the first half of what a run is held in.
    fn before_run(&mut self) -> Self::Before;
    /// ... and after the last: the other half, and what the accesses queued.
    fn after_run(&mut self, before: Self::Before);
    /// The DSP, home again, runs in step `step`.
    fn run_step(&mut self, step: u64);

    /// The order that has a second node made over a line as `m` says; `None` where none can be.
    fn second_order(&self, own: &<Self::Bus as Near>::Own, m: Making) -> Option<Vec<u8>>;
    /// This end's means for that line.
    fn second_wire(&self) -> <<Self::Bus as Near>::Far as Wired>::Wire;
    /// What makes a second node as `m` says on a thread or here; `None` where none can be.
    fn second_maker(&self, own: &<Self::Bus as Near>::Own, m: Making) -> Option<Maker<Self::Bus>>;
    /// What the DSP starts out with at the step's top, `list`: with the blocks the phone kept from earlier sessions, and
    /// how many those are; `None` where it cannot.
    fn start(&self, list: bool) -> Option<(Box<StartOf<Self::Bus>>, u64)>;
    /// The DSP is out: its record says so.
    fn gone(&mut self);
    /// The core takes what came home; its memory has.
    fn take_core(&mut self, came: Came);

    /// The device phase at the context's step, the DSP's place in the step before it.
    fn beside_phase(&mut self) {
        let away = self.bus().away();
        let Some(b) = self.bus().beside().filter(|b| b.on || away) else {
            self.blocks_phase();
            return;
        };
        let (due, moved) = (b.due, b.moved);
        self.bus_mut().cut(u64::MAX);
        let now = self.bus().now();
        let shut = shut_by(self);
        if let Some(b) = self.bus_mut().beside_mut()
            && let Some((from, k)) = b.shut.take().filter(|s| shut == Some(s.1))
        {
            b.count.shut[k] += now.saturating_sub(from);
        }
        if away && (now >= due || moved) {
            slot(self, now);
            // a sampling in there put its due in again; the phase works the window's end out by the blocks alone
            self.bus_mut().cut(u64::MAX);
        }
        if self.bus().away() && (now >= self.bus().window() || self.bus().touched()) {
            self.bus_mut().beside_flush(now);
        }
        self.blocks_phase();
        self.beside_in();
        if self.bus().away() {
            blocks(self, now);
        }
        if self.bus().away() && self.bus_mut().beside_mut().is_some_and(|b| b.force.home()) {
            let now = self.bus().now();
            home_at(self, now, For::Settle as usize);
        }
        let now = self.bus().now();
        if self.bus().away()
            && let Some(rest) = self.bus_mut().beside_mut().and_then(|b| b.lost(now))
        {
            home_at(self, now, For::Busy as usize);
            if let Some(b) = self.bus_mut().beside_mut() {
                b.rest = now + rest;
            }
        }
        if self.bus().beside().is_some_and(|b| b.did.is_none()) {
            did(self, false);
        }
        if !self.bus().away() && works(self) && may_go(self) {
            // its lines at this step's top first
            self.sample_dsp();
            if may_go(self) && made(self) {
                go(self);
            }
        }
        if !self.bus().away() {
            let (now, shut) = (self.bus().now(), shut_by(self));
            if let Some(b) = self.bus_mut().beside_mut() {
                b.shut = shut.map(|k| (now, k));
            }
        }
        cut(self);
    }

    /// The DSP's part of a sampling while it is out: its lines compared with those it was given, or home where an input
    /// moved that it cannot take out there.
    fn beside_sample(&mut self) {
        let f = self.bus();
        let Some(b) = f.beside().filter(|_| f.away()) else {
            return;
        };
        let (now, after) = (f.now(), b.after);
        if !self.fits() || Some(f.marks()) != b.marks {
            home_at(self, now + u64::from(after), For::Input as usize);
            return;
        }
        let lines = f.dsp_lines();
        if lines == b.lines {
            return;
        }
        let f = self.bus_mut();
        f.beside_flush(now);
        wait(f, now + 1, now + u64::from(after));
        let Some(b) = f.beside_mut() else { return };
        let was = core::mem::replace(&mut b.lines, lines);
        let r = Rec::lines(now, after, lines);
        let place = if after { Place::Tail(now) } else { Place::Top(now) };
        if b.next() == Some(r) {
            b.n += 1;
            if b.force.here() {
                back(f, None, place, if after { 7 } else { 6 });
            }
        } else {
            let had = b.next();
            let given = had.filter(|h| h.kind == Kind::Lines && h.step == now);
            let at = u32::from(after) | had.map_or(4, |h| u32::from(h.step > now) << 1);
            b.count_differs((now, 0), Kind::Lines, at, lines.0, given.map_or(was.0, |h| h.value));
            back(f, Some(r), place, 3);
        }
        cut(self);
    }

    /// The DSP home, at the node's step: before a save, a reset, a switch.
    fn beside_home(&mut self) {
        self.beside_in();
        if self.bus().away() {
            let now = self.bus().now();
            home_at(self, now, For::Settle as usize);
            cut(self);
        }
    }

    /// With `on` the DSP is at home and stays there, whatever the switch says (the machine's audit).
    fn beside_stays(&mut self, on: bool) {
        if on {
            self.beside_home();
        }
        if let Some(b) = self.bus_mut().beside_mut() {
            b.whole = on;
        }
    }

    /// The DSP's core home after its memory ([`Near::beside_memory`]), where it waits to be.
    fn beside_in(&mut self) {
        let Some(came) = self.bus_mut().beside_mut().and_then(|b| b.came.take()) else {
            return;
        };
        self.take_core(came);
        did(self, true);
    }

    /// The DSP home, and its second node made again when it next goes out: a switch both have is turned.
    fn beside_anew(&mut self) {
        self.beside_home();
        if let Some(b) = self.bus_mut().beside_mut() {
            b.end_peer();
        }
    }

    /// Turns the switch, or a part of it for the tests: `part` is the name's rest, nothing or `.back.3`; false where it is
    /// none. The quiet window begins anew with it: that is the node's to do.
    fn beside_set(&mut self, part: &str, on: bool) -> bool {
        self.beside_home();
        if self.bus().beside().is_some_and(|b| b.on) {
            did(self, false);
        }
        let Some(b) = self.bus_mut().beside_mut() else {
            return false;
        };
        let mut words = part.split('.').skip(1);
        let what = words.next().unwrap_or_default();
        let n = words.next().and_then(|n| n.parse::<u64>().ok());
        let set = |of: u64| if on { of } else { 0 };
        match (what, n) {
            ("", None) => (b.on, b.did, b.shut) = (on, None, None),
            ("turns", None) => b.turns = on,
            ("stay", None) => b.stay = on,
            ("back", Some(n)) => b.force.every = set(n),
            ("random", Some(n)) => b.force.random = set(n),
            ("home", Some(n)) => b.force.home = set(n),
            ("park", Some(n)) => b.force.park = set(n),
            ("lead", Some(n)) => b.lead = n,
            ("every", Some(n)) => b.every = n,
            ("after", Some(n)) => b.after_steps = n * (<Self::Bus as Near>::STEP_HZ / 1_000),
            ("places", Some(n)) => b.places = u32::try_from(n).unwrap_or(u32::MAX),
            ("idle", None) => b.idle = on,
            ("deaf", None) => b.deaf = on,
            _ => return false,
        }
        b.rest = 0;
        b.end_peer();
        true
    }

    /// The DSP's place given up with nothing taken home: the state it had goes (a load, whose quiet window begins anew).
    fn beside_forget(&mut self) {
        self.bus_mut().set_away(false);
        if let Some(b) = self.bus_mut().beside_mut() {
            b.came = None;
            b.rest = 0;
            // the steps may be earlier ones, and its core another
            (b.look, b.did, b.shut) = (None, None, None);
            (b.stretch, b.load) = (Stretch::default(), Load::default());
        }
        self.bus_mut().cut(u64::MAX);
    }

    /// What the DSP on a core of its own did so far.
    fn beside_stats(&self) -> TwoCoresStats {
        let f = self.bus();
        let Some(b) = f.beside() else {
            return TwoCoresStats::default();
        };
        let mut c = b.count;
        if f.away() {
            c.steps_out += f.now().saturating_sub(b.since);
        } else if let (Some(from), Some(n)) = (b.did, self.dsp_done()) {
            c.insns[1] += n.saturating_sub(from);
        }
        if let Some((from, k)) = b.shut.filter(|s| shut_by(self) == Some(s.1)) {
            c.shut[k] += f.now().saturating_sub(from);
        }
        c
    }

    /// ... for the report, in words where it may go out and never did; nothing with the switch off.
    fn beside_lines(&self) -> Vec<String> {
        match self.bus().beside() {
            Some(b) if b.count.outs != 0 => alloc::vec![b.report(&self.beside_stats())],
            Some(b) if b.on => alloc::vec![String::from("two-cores none: the DSP has not gone out")],
            _ => Vec::new(),
        }
    }
}

/// The DSP's due put into the quiet window's end.
fn cut<N: NearNode>(n: &mut N) {
    let f = n.bus_mut();
    let (now, out) = (f.now(), f.away());
    let due = match f.beside_mut() {
        Some(b) => {
            b.due = b.due_of(out, now);
            b.due
        }
        None => u64::MAX,
    };
    f.cut(due);
}

/// Why its core does not run, as its place in [`TwoCoresStats::shut`]: `None` where it does.
fn shut_by<N: NearNode>(n: &N) -> Option<usize> {
    let gate = n.dsp_gate()?;
    (!gate.is_open()).then_some(usize::from(gate != GateReasons::IDLE))
}

/// Whether the DSP has work enough to go out for, at home: by its instructions over the last [`LOOK`] steps, and by how
/// long it has been at work and how much it did in that time ([`Near::AT_WORK_US`], [`Load`]).
fn works<N: NearNode>(n: &mut N) -> bool {
    let Some(done) = n.dsp_done() else { return false };
    let now = n.bus().now();
    let Some(b) = n.bus_mut().beside_mut() else {
        return false;
    };
    if b.idle {
        return true;
    }
    let (at, from) = *b.look.get_or_insert((now, done));
    let steps = now.saturating_sub(at);
    if steps < LOOK {
        return false;
    }
    b.look = Some((now, done));
    let works = done.saturating_sub(from).saturating_mul(WORKS) >= steps;
    let long = b.stretch.look(now, works, IDLE.0);
    if b.after_steps == 0 {
        return works;
    }
    if long == Some(0) {
        b.load.begins(now, done);
    }
    b.load.look(now, done, b.after_steps) && long.is_some_and(|n| n >= b.after_steps)
}

/// Whether the DSP may go out now, at a step's top.
fn may_go<N: NearNode>(n: &N) -> bool {
    let f = n.bus();
    let (Some(b), Some(gate)) = (f.beside(), n.dsp_gate()) else {
        return false;
    };
    b.on && !b.whole && f.now() >= b.rest && n.fits() && (gate.is_open() || gate == GateReasons::IDLE) && n.free()
}

/// The second node, made on the core it is to run on, or by turns.
fn peer<N: NearNode>(n: &N, b: &mut Beside<N::Bus>) -> Option<PeerOf<N::Bus>> {
    let (m, mhz) = (b.making(), N::Bus::STEP_HZ / 1_000_000);
    if !b.turns && b.line.is_some() {
        let (made, again) = (n.second_order(&b.own, m)?, n.second_maker(&b.own, m)?);
        return Some(Peer::Line(Box::new(Lined::new(
            b.line.take()?,
            n.second_wire(),
            &made,
            again,
            mhz,
        ))));
    }
    let make = n.second_maker(&b.own, m)?;
    #[cfg(not(target_arch = "wasm32"))]
    if !b.turns {
        let core = b.core.as_ref()?;
        return Some(Peer::Thread(Box::new(crate::link::Threaded::new(make, core, mhz))));
    }
    Some(Peer::Turns(Box::new(make()?)))
}

/// Whether the second node is there to go out to. It is made on the core it is to run on while the DSP runs on here;
/// where it is not made yet that is asked again after a while.
fn made<N: NearNode>(n: &mut N) -> bool {
    let Some(mut b) = n.bus_mut().beside_at().take() else {
        return false;
    };
    if b.peer.is_none() && b.has_core() {
        b.peer = peer(n, &mut b);
        b.untold = true;
        b.on = b.peer.is_some();
    }
    let made = match b.peer.as_mut().map(Peer::made) {
        Some(Some(made)) => b.stay || made && b.peer.as_mut().is_some_and(Peer::free),
        Some(None) => {
            (b.peer, b.on) = (None, false);
            false
        }
        None => false,
    };
    if !made {
        b.rest = n.bus().now() + ASK;
    }
    *n.bus_mut().beside_at() = Some(b);
    made
}

/// Sends the DSP out at the step's top.
fn go<N: NearNode>(n: &mut N) {
    did(n, false);
    let Some(mut b) = n.bus_mut().beside_at().take() else {
        return;
    };
    if let Some(p) = b.peer.as_mut() {
        p.begin();
    }
    if let Some((s, told)) = n.start(b.untold) {
        b.untold = false;
        b.count.blocks[0] += told;
        b.lines = n.dsp_given();
        b.n = 0;
        b.level();
        b.written.begin();
        let f = n.bus_mut();
        let now = f.now();
        b.marks = Some(f.marks());
        b.air = f.air();
        b.audio = f.converters();
        b.mic = f.mic().samples().len();
        b.hears = false;
        b.after = false;
        b.since = now;
        b.count.outs += 1;
        f.set_away(true);
        let lead = b.lead;
        if let Some(p) = b.peer.as_mut() {
            p.start(n.bus(), s, now, lead);
        }
        n.gone();
    }
    *n.bus_mut().beside_at() = Some(b);
}

/// The DSP's place in the step before `now`: its accesses there performed and compared, then what follows a run.
#[inline(never)]
fn slot<N: NearNode>(n: &mut N, now: u64) {
    let s = now - 1;
    let f = n.bus_mut();
    wait(f, now, now);
    let Some(b) = f.beside_mut() else { return };
    if b.asks().is_none_or(|step| step > s) && !b.moved {
        return;
    }
    f.beside_flush(s);
    let Some(r) = f.beside().and_then(Beside::next).filter(|r| r.step <= s) else {
        return;
    };
    debug_assert_eq!(r.step, s, "a record left behind: {r:?}");
    f.set_now(s);
    step(n, now, s);
    let f = n.bus_mut();
    if let Some(b) = f.beside_mut() {
        b.after = false;
    }
    f.set_now(now);
}

fn step<N: NearNode>(n: &mut N, now: u64, s: u64) {
    // lines it was given at the step's top, or a frame it heard, that never came
    if next(n.bus()).is_some_and(|r| r.top()) {
        back(n.bus_mut(), None, Place::Top(s), 4);
    }
    let mut before = None;
    loop {
        wait(n.bus_mut(), now, now);
        let Some(b) = n.bus_mut().beside_mut() else { return };
        let Some(r) = b.next().filter(|r| r.step == s) else {
            break;
        };
        match r.kind {
            Kind::Lines | Kind::Heard => break,
            Kind::Home => {
                debug_assert!(before.is_none(), "a step taken in part");
                let why = match r.value as u8 {
                    ahead::STOP => For::Stop as usize,
                    ahead::IDLE => For::Idle as usize,
                    ahead::STILL => For::Still as usize,
                    ahead::GONE => For::Lost as usize,
                    why => usize::from(why),
                };
                home_at(n, s, why);
                n.run_step(s);
                return;
            }
            _ => {}
        }
        if !r.quiet || r.kind == Kind::Read {
            b.count_eager(&r);
        }
        if before.is_none() {
            before = Some(n.before_run());
        }
        perform(n.bus_mut(), &r, None);
    }
    let any = before.is_some();
    if let Some(before) = before {
        if let Some(b) = n.bus_mut().beside_mut() {
            b.count.slots += 1;
            b.after = true;
        }
        n.after_run(before);
        n.refresh();
    }
    let f = n.bus_mut();
    if next(f).is_some_and(|r| r.step == s && r.kind == Kind::Lines && r.after) {
        back(f, None, Place::Tail(s), 4);
    } else if any && f.away() && f.beside_mut().is_some_and(|b| b.force.here()) {
        back(f, None, Place::Tail(s), 7);
    }
}

/// The next record while the DSP is out.
fn next<F: Near>(f: &F) -> Option<Rec> {
    f.beside().filter(|_| f.away())?.next()
}

/// Sets the second node back to the records taken, with `last` after them, to go on at `place`.
fn back<F: Near>(f: &mut F, last: Option<Rec>, place: Place, why: usize) {
    let mut truth = f.truth(None);
    let hears = f.beside_mut().is_some_and(|b| core::mem::take(&mut b.hears));
    if let Some(t) = truth.as_deref_mut().filter(|_| hears) {
        f.with_mic(t);
    }
    let more = u64::from(last.is_some());
    put_back(f, 0, last, place, why, truth);
    if let Some(b) = f.beside_mut() {
        b.n += more;
    }
}

/// After the device phase of step `now`: a frame the receiver heard compared with the second node's, and the blocks
/// copied there again where something else moved them than the DSP and their own time.
fn blocks<N: NearNode>(n: &mut N, now: u64) {
    let f = n.bus_mut();
    let (air, audio, mic) = (f.air(), f.converters(), f.mic().samples().len());
    let Some(b) = f.beside() else { return };
    let sound = (mic != b.mic || b.hears) && !b.deaf;
    let why = if b.moved {
        10
    } else if sound {
        11
    } else if audio != b.audio {
        9
    } else {
        8
    };
    let heard = (air != b.air).then(|| Rec::heard(now, f.air_sum()));
    if heard.is_none() && why == 8 {
        if f.beside_mut().is_some_and(|b| b.force.here()) {
            f.beside_flush(now);
            back(f, None, Place::Top(now), 6);
        }
        return;
    }
    f.beside_flush(now);
    let Some(b) = f.beside_mut() else { return };
    (b.air, b.audio, b.mic) = (air, audio, mic);
    b.hears = sound;
    wait(f, now, now);
    let Some(b) = f.beside_mut() else { return };
    if heard.is_some() && b.next() == heard {
        b.n += 1;
        if why != 8 {
            back(f, None, Place::Top(now), why);
        }
    } else {
        back(f, heard, Place::Top(now), why);
    }
}

/// The DSP home at the top of step `step`, the records taken behind it.
fn home_at<N: NearNode>(n: &mut N, step: u64, why: usize) {
    n.bus_mut().beside_memory(step, why);
    n.beside_in();
}

/// Counts its core's instructions since the last look where they were done: `there`, or at home.
fn did<N: NearNode>(n: &mut N, there: bool) {
    let Some(done) = n.dsp_done() else { return };
    if let Some(b) = n.bus_mut().beside_mut() {
        let from = b.did.replace(done).unwrap_or(done);
        b.count.insns[usize::from(!there)] += done.saturating_sub(from);
    }
}
