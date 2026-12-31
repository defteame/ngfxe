// SPDX-License-Identifier: MPL-2.0

//! A second node ([`crate::ahead`]) as the machine's node holds it: by turns on the machine's own thread, on a thread the
//! host lends ([`crate::link`]), or over a line to memory of its own ([`crate::line`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use crate::ahead::{Place, Rec, Second};
use crate::line::{Lined, Wired};

/// The second node, by turns on the machine's own thread or on one of its own.
pub enum Peer<N: Wired> {
    /// By turns.
    Turns(Box<Second<N>>),
    /// On a thread of its own.
    #[cfg(not(target_arch = "wasm32"))]
    Thread(Box<crate::link::Threaded<N>>),
    /// Over a line to a processor core with memory of its own.
    Line(Box<Lined<N>>),
}

impl<N> Peer<N>
where
    N: Wired + 'static,
    N::Start: Send,
    N::Truth: Send,
    N::Body: Send,
    N::Ears: Send,
{
    /// Whether the second node is made; `None` where none will be.
    #[must_use]
    pub fn made(&mut self) -> Option<bool> {
        match self {
            Peer::Turns(_) => Some(true),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.made(),
            Peer::Line(p) => p.made(),
        }
    }

    /// Whether the host has a processor core for it now ([`ngfxe_emu_core::line::NearLine::free`]). A thread's is the
    /// system's to find.
    pub fn free(&mut self) -> bool {
        match self {
            Peer::Line(p) => p.free(),
            _ => true,
        }
    }

    /// The machine's node begins to make a start: its work for the split alone.
    pub fn begin(&mut self) {
        match self {
            Peer::Turns(_) => {}
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.begin(),
            Peer::Line(p) => p.begin(),
        }
    }

    /// The DSP goes out as `s` has it at the top of step `step`, `lead` steps ahead at most; `side`, the machine's node's
    /// blocks.
    pub fn start(&mut self, side: &N::Side, mut s: Box<N::Start>, step: u64, lead: u64) {
        match self {
            Peer::Turns(p) => {
                let _ = (step, lead);
                N::fill(side, &mut s);
                p.start(s);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => {
                N::fill(side, &mut s);
                p.start(s, step, lead);
            }
            Peer::Line(p) => p.start(side, s, step, lead),
        }
    }

    /// Sets it back ([`Second::back`]); `side`, the machine's node's blocks.
    pub fn back(&mut self, side: &N::Side, at: u64, last: Option<Rec>, place: Place, step: u64, truth: Box<N::Truth>) {
        match self {
            Peer::Turns(p) => {
                let _ = side;
                p.back(at, last, place, step, truth);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.back(at, last, place, step, truth),
            Peer::Line(p) => p.back(side, at, last, place, step, truth),
        }
    }

    /// The DSP taken home ([`Second::home`]); `side`, the machine's node's blocks.
    pub fn home(&mut self, side: &N::Side, at: u64, step: u64) -> N::Body {
        match self {
            Peer::Turns(p) => {
                let _ = side;
                p.home(at, step)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.home(at, step),
            Peer::Line(p) => p.home(side, at, step),
        }
    }

    /// The phone hears `ears` from now on ([`crate::ahead::Runner::hear`]).
    pub fn hear(&mut self, ears: N::Ears) {
        match self {
            Peer::Turns(p) => p.node.hear(ears),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.hear(ears),
            Peer::Line(p) => p.hear(ears),
        }
    }

    /// Waits until every step below `step` is done there, the records below `taken` taken and step `passed` passed here.
    /// False where it is gone with its processor core: [`Peer::ended`] says what comes in its place.
    pub fn wait(&mut self, taken: u64, passed: u64, step: u64, lead: u64) -> bool {
        match self {
            Peer::Turns(p) => {
                if p.front() < step && !p.halted() {
                    p.passed(taken, passed);
                    p.run(step + lead, |_| false);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => {
                p.passed(taken, passed);
                p.wait(step);
            }
            Peer::Line(p) => return p.wait(taken, passed, step),
        }
        true
    }

    /// It is gone with its processor core ([`Peer::wait`]): what came of it stands, and the DSP comes home after it. Returns
    /// how many of its points had come by which it is made again.
    pub fn ended(&mut self, side: &N::Side) -> u64 {
        let _ = side;
        match self {
            Peer::Line(p) => {
                p.ended(side);
                p.put_by()
            }
            _ => 0,
        }
    }

    /// The step below which every record is made; `None` while it goes back.
    #[must_use]
    pub fn front(&self) -> Option<u64> {
        match self {
            Peer::Turns(p) => Some(p.front()),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.front().map(|(f, _)| f),
            Peer::Line(p) => p.front(),
        }
    }

    /// Record `i`, where it is made and [`Peer::front`] has a step.
    #[must_use]
    pub fn get(&self, i: u64) -> Option<Rec> {
        match self {
            Peer::Turns(p) => p.get(i),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.get(i),
            Peer::Line(p) => p.get(i),
        }
    }

    /// Where the split does not pay at step `step`: the steps the DSP stays home ([`crate::gain::Gain::lost`]).
    pub fn lost(&mut self, step: u64) -> Option<u64> {
        match self {
            Peer::Turns(_) => {
                let _ = step;
                None
            }
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.lost(step),
            Peer::Line(p) => p.lost(step),
        }
    }

    /// What it did and what it cost, for the report.
    #[must_use]
    pub fn report(&self) -> String {
        match self {
            Peer::Turns(p) => format!(
                "by turns, kept {} rerun {} steps, ran in {}",
                p.work.kept, p.work.rerun_steps, p.work.ran
            ),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => {
                let (w, (saved, lost)) = (p.work(), p.sums());
                format!(
                    "on a thread, kept {} rerun {} steps; waited for it {} time(s), {} asleep, {:.3} s, {:.3} s of them \
                     after a set-back or a start; it ran {:.3} s, went back {:.3} s, started {:.3} s; saved {saved:.3} s \
                     and lost {lost:.3} s by its count",
                    w.kept,
                    w.rerun_steps,
                    p.waits,
                    p.sleeps,
                    p.waited.as_secs_f64(),
                    p.waited_back.as_secs_f64(),
                    p.busy(0),
                    p.busy(1),
                    p.busy(2),
                )
            }
            Peer::Line(p) => {
                let s = |ns: u64| ns as f64 / 1e9;
                let (saved, lost) = p.sums();
                format!(
                    "over a line, waited for it {} time(s), {:.3} s, {:.3} s of them making starts, {:.3} s after a \
                     set-back or a start; it ran {:.3} s; {} order(s) of {} byte(s) in all, the largest {}; saved \
                     {saved:.3} s and lost {lost:.3} s by its count",
                    p.waits,
                    s(p.waited),
                    s(p.starting),
                    s(p.after_back),
                    s(p.ran),
                    p.sent.0,
                    p.sent.1,
                    p.sent.2,
                )
            }
        }
    }
}
