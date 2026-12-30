// SPDX-License-Identifier: MPL-2.0

//! The A-DSP on a processor core of its own (the switch [`crate::levers::TWO_CORES`], off as built, on in the
//! apps). The core runs ahead in a second node ([`crate::second`]) on copies of the blocks it reaches; this node stays
//! the whole machine. While the A-DSP is out, its gate is shown closed here, and what it did outside its own memory
//! comes as records.
//! Each step that has any becomes a due of the device phase: before the phase, in the A-DSP's place of the step, this
//! node performs the accesses on the real blocks and the real memory, compares every value read with the one the core
//! took, and does what follows a run (the mail's lines, the sampling). The A-DSP's lines, worked out here where every
//! sampling works them out, are compared with those it was given.
//!
//! So up to the first difference the core has run as it runs by turns: it is given the same values and the same lines
//! at the same places. At a difference this node keeps what is right, the second node goes back to it and on from the
//! true value ([`crate::second::Second::back`]). A wrong guess costs time only.
//!
//! What the second node cannot carry (a hold, a reset, the clock, the NOR's commands, its transfer block, code another
//! master writes, a save) brings the A-DSP home at a step's top ([`TikuNode::beside_home`]), and it runs here by turns
//! until it goes out again. So does another master's access to its block, before it acts ([`Fab::meets_block`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{LaidMedia, NodeBuildOptions, Spawner};
use ngfxe_emu_core::line::{FIRST, Lines, NearLine};
use ngfxe_emu_core::{GateReasons, IrqInputs, Origin, PowerMode, StoreId, Time};
use ngfxe_ip_upp::dspmif::tiku::held;
use ngfxe_subsys_lead3::agent::AgentSave;
use ngfxe_subsys_lead3::instance::PROGRAM_SPACE;

use crate::config::TikuOptions;
use crate::dsp_bus::RINGS_BIT;
use crate::dsp_xlat::blocks_in;
use crate::ears::{Ears, STRETCH};
use crate::fabric::{Fab, ticks};
use crate::line::{Lined, Watch};
use crate::map;
use crate::node::TikuNode;
use crate::second::{
    BLOCKS_OUT, Body, How, Kind, NoNet, PLACES, Place, Rec, Second, Start, Truth, Why, flash_window, put, seen_at,
};

/// The A-DSP's index.
const A: usize = 1;
/// How far the second node runs ahead, in steps: 20 codec frames.
pub(crate) const LEAD: u64 = 65_000;
/// Steps between its kept points: 4 codec frames.
pub(crate) const EVERY: u64 = 13_000;
/// Steps between two looks for a processor core to be lent, or for the second node to be made there.
const ASK: u64 = 4_096;
/// The first pause at home after a reason that may come again, in steps.
const PAUSE: u64 = 4_096;
/// The longest.
const PAUSE_MAX: u64 = 1 << 20;
/// Steps between two looks whether the A-DSP works at home, half a millisecond of the phone's time; and it does where
/// its instructions are one part in so many of them. In a call it runs 1.3 a step \[I: counted in the 6230's scenes\],
/// with a key's tone 0.5, idle 0.01.
const LOOK: u64 = 13_000;
const WORKS: u64 = 4;
/// How long a burst sent counts, one second of the phone's time. A phone with a channel of its own, which it has while
/// it rings and in a call, sends on it every 480 ms at least, silent or not \[S: 05.02, the slow associated channel\].
const SENDING: u64 = 26_000_000;

/// Steps between two looks whether one processor core is enough for a phone that sends nothing, 250 ms of the phone's
/// time, and the instructions a step of its three cores from which it is not. While a game with sound is loaded or
/// played they run 3.1 to 3.7 a step; as the phone starts 2.8 but for two moments, in a menu, with a tune or the
/// camera's picture 2.4 at most \[I: counted over the 6230's day, 250 ms at a time\].
const LOAD_LOOK: u64 = 6_500_000;
const LOAD: u64 = 3;
/// How long such a look counts, one second of the phone's time.
const LOADED: u64 = 26_000_000;
/// The same for the A-DSP's own instructions, looked at every 31 ms of the phone's time: a film's decoder runs 4 to 5 a
/// step from its first frame on, the A-DSP in a call 1.3. What it runs before it goes out is made into blocks here and
/// then again there, so the sooner the better.
const ALONE: (u64, u64) = (812_500, 3);

/// Whether the phone sends, by its bursts.
#[derive(Copy, Clone, Debug, Default)]
struct Sends {
    /// The bursts at the last look; `None` before the first.
    bursts: Option<u64>,
    /// The step up to which the last one counts.
    until: u64,
}

impl Sends {
    /// The look at step `now`, `bursts` sent so far.
    fn at(&mut self, now: u64, bursts: u64) -> bool {
        if self.bursts.replace(bursts).is_some_and(|b| b != bursts) {
            self.until = now + SENDING;
        }
        now < self.until
    }
}

/// Whether the phone's three cores together have more work than one of the host's does in the phone's time.
#[derive(Copy, Clone, Debug, Default)]
struct Loaded {
    /// The step and the instructions at the last look; `None` before the first.
    look: Option<(u64, u64)>,
    /// The step up to which the last look with that much work counts.
    until: u64,
}

impl Loaded {
    /// The look at step `now`, `done` instructions run so far: whether there were `least` a step over `every` steps.
    fn at(&mut self, now: u64, done: u64, (every, least): (u64, u64)) -> bool {
        let (at, from) = *self.look.get_or_insert((now, done));
        let steps = now.saturating_sub(at);
        if steps >= every {
            self.look = Some((now, done));
            if done.saturating_sub(from) >= steps.saturating_mul(least) {
                self.until = now + LOADED;
            }
        }
        now < self.until
    }
}

/// The DSP PLL's facts the A-DSP's clock follows.
type PllMarks = (bool, u16, Option<(u64, u64, u32)>);

/// Set-backs where nothing differs, and homes nothing asks for: what they put back must be what was there.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct Force {
    /// At every so many places a set-back may go to; 0: none.
    pub(crate) every: u64,
    /// At one place in 64, chosen by this seed; 0: none.
    pub(crate) random: u64,
    /// Home at every so many steps' ends; 0: never.
    pub(crate) home: u64,
    /// Home as on a full host once it was out so many steps, for a rest as long; 0: never.
    pub(crate) rest: u64,
    places: u64,
    ends: u64,
}

impl Force {
    /// Whether the place come to now is one.
    fn here(&mut self) -> bool {
        self.places += 1;
        let mut hit = self.every != 0 && self.places.is_multiple_of(self.every);
        if self.random != 0 {
            // xorshift64
            self.random ^= self.random << 13;
            self.random ^= self.random >> 7;
            self.random ^= self.random << 17;
            hit |= self.random >> 58 == 0;
        }
        hit
    }

    fn home(&mut self) -> bool {
        self.ends += 1;
        self.home != 0 && self.ends.is_multiple_of(self.home)
    }
}

/// What the A-DSP on a core of its own did (`crate::levers::TWO_CORES`), for the report.
#[derive(Copy, Clone, Debug, Default)]
pub struct TwoCoresStats {
    /// Times it went out.
    pub outs: u64,
    /// Times it came home: asked for (a save, a switch), then the second node's own reasons (a new page of code, code
    /// in the SDRAM, its transfer block, an access refused, a stop), an input of the machine's, code written by others,
    /// a host with no processor core to spare (`crate::gain`), its block met by another master, a standstill between
    /// the two nodes, nothing for it to do.
    pub homes: [u64; 12],
    /// Set-backs: a value read, lines given, lines that never came; then forced: after a read, at a step's top, after
    /// the run in a step.
    pub backs: [u64; 6],
    /// Times the second node was sent what the microphone will be heard as while it ran, and the set-backs at a word of
    /// the microphone's.
    pub ears: [u64; 2],
    /// Blocks its translator was told of as it went out, and those made out there that this node's was told of as it
    /// came home: each is made at its first meeting then.
    pub blocks: [u64; 2],
    /// The most places its translator out there had taken, and the times it began anew for them.
    pub places: [u64; 2],
    /// Steps with accesses of its own performed on the machine's blocks.
    pub slots: u64,
    /// Those accesses.
    pub accesses: u64,
    /// Steps it was out.
    pub steps_out: u64,
    /// Times records had to wait for room on the ring from its thread.
    pub full: u64,
}

/// The DSP core's and its translator's switches as the machine's node has them, for the second one's.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct XlatAsk {
    pub(crate) on: bool,
    pub(crate) plain_fetch: bool,
    pub(crate) close_trial: bool,
    pub(crate) failing_pass: bool,
    pub(crate) wide_checks: bool,
    pub(crate) look: bool,
    pub(crate) moves: bool,
    pub(crate) stands: u32,
    pub(crate) makings: u32,
}

/// The second node, by turns on the machine's own thread or on one of its own.
enum Peer {
    Turns(Box<Second>, Watch),
    #[cfg(not(target_arch = "wasm32"))]
    Thread(Box<crate::link::Threaded>),
    /// On a processor core the host lends, at the far end of a line ([`crate::line`]).
    Line(Box<Lined>),
}

impl Peer {
    /// Whether the second node is made; `None` where none will be.
    fn made(&mut self) -> Option<bool> {
        match self {
            Peer::Line(p) => Some(p.made()),
            Peer::Turns(..) => Some(true),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.made(),
        }
    }

    /// The machine's node begins to make a start: its work for the split alone.
    fn begin(&mut self) {
        match self {
            Peer::Line(p) => p.begin(),
            Peer::Turns(..) => {}
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.begin(),
        }
    }

    fn start(&mut self, s: Box<Start>, lead: u64) {
        match self {
            Peer::Line(p) => p.start(s, lead),
            Peer::Turns(p, _) => {
                let _ = lead;
                p.start(s);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.start(s, lead),
        }
    }

    /// What the microphone will be heard as from now.
    pub(crate) fn hear(&mut self, e: Ears) {
        match self {
            Peer::Line(p) => p.hear(e),
            Peer::Turns(p, _) => p.hear(e),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.hear(e),
        }
    }

    fn back(&mut self, at: u64, last: Option<Rec>, place: Place, truth: Truth) {
        match self {
            Peer::Line(p) => p.back(at, last, place, truth),
            Peer::Turns(p, _) => p.back(at, last, place, truth),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.back(at, last, place, truth),
        }
    }

    fn home(&mut self, f: &Fab, at: u64, step: u64) -> Body {
        match self {
            Peer::Line(p) => p.home(f, at, step),
            Peer::Turns(p, _) => p.home(at, step),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.home(at, step),
        }
    }

    /// Waits until every step below `step` is done there, the records below `taken` taken and step `passed` passed here.
    fn wait(&mut self, taken: u64, passed: u64, step: u64, lead: u64) {
        match self {
            Peer::Line(p) => p.wait(taken, passed, step),
            Peer::Turns(p, w) => {
                if p.front() < step && !p.halted() {
                    let from = w.clock();
                    p.passed(taken, passed);
                    p.run(step + lead, |_| false);
                    w.ran += w.clock().saturating_sub(from);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => {
                p.passed(taken, passed);
                p.wait(step);
            }
        }
    }

    /// The step below which every record is made; `None` while it goes back.
    fn front(&self) -> Option<u64> {
        match self {
            Peer::Line(p) => p.front(),
            Peer::Turns(p, _) => Some(p.front()),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.front().map(|(f, _)| f),
        }
    }

    /// Times records had to wait for room: only the ring to a thread can be full.
    fn full(&self) -> u64 {
        match self {
            Peer::Line(_) | Peer::Turns(..) => 0,
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.full(),
        }
    }

    fn get(&self, i: u64) -> Option<Rec> {
        match self {
            Peer::Line(p) => p.get(i),
            Peer::Turns(p, _) => p.get(i),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.get(i),
        }
    }

    fn report(&self) -> String {
        match self {
            Peer::Line(p) => format!(
                "on a line, waited for it {} time(s), {:.3} s, {:.3} s of them for starts and {:.3} s after a start or a \
                 set-back; it ran {:.3} s; saved {:.3} s and lost {:.3} s by its count",
                p.waits,
                p.waited as f64 / 1e9,
                p.starting as f64 / 1e9,
                p.after_back as f64 / 1e9,
                p.ran as f64 / 1e9,
                p.sums().0,
                p.sums().1
            ),
            Peer::Turns(p, w) => format!(
                "by turns, kept {} rerun {} steps; it ran {:.3} s",
                p.work.kept,
                p.work.rerun_steps,
                w.ran as f64 / 1e9
            ),
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => format!(
                "on a thread, kept {} rerun {} steps; waited for it {} time(s), {} asleep, {:.3} s, {:.3} s of them after a \
                 set-back or a start; it ran {:.3} s, went back {:.3} s, started {:.3} s; saved {:.3} s and lost {:.3} s \
                 by its count",
                p.work().kept,
                p.work().rerun_steps,
                p.waits,
                p.sleeps,
                p.waited.as_secs_f64(),
                p.waited_back.as_secs_f64(),
                p.busy(0),
                p.busy(1),
                p.busy(2),
                p.sums().0,
                p.sums().1,
            ),
        }
    }
}

/// The A-DSP's core as it comes home, and the places of its memory that changed while it was out.
struct Came {
    agent: AgentSave,
    moved: Vec<(StoreId, u32)>,
    blocks: Vec<u8>,
}

/// The machine's node's side.
pub(crate) struct Beside {
    peer: Option<Peer>,
    /// The blocks this node's translator made that the peer's has been told of; `None`: of none, nor of its warm start.
    told: Option<usize>,
    /// What came home with the A-DSP's memory and its core still has to take ([`TikuNode::beside_in`]).
    came: Option<Came>,
    /// The second node by turns on the machine's own thread.
    pub(crate) turns: bool,
    /// The host's way to lend a thread for the second node.
    pub(crate) core: Option<Spawner>,
    /// The line to a second node on a processor core the host lends.
    pub(crate) line: Option<Box<dyn NearLine>>,
    /// The host's way to lend one.
    pub(crate) lender: Option<Lines>,
    made_of: (ResolvedNode, NodeBuildOptions, TikuOptions),
    pub(crate) on: bool,
    pub(crate) out: bool,
    /// The next record.
    n: u64,
    /// The lines the A-DSP has, by the records taken.
    lines: IrqInputs,
    /// The sampling in progress follows the A-DSP's place in the step.
    after: bool,
    pll: PllMarks,
    nor: (u64, u64),
    /// The flash window the second node holds: its offset, the NOR's changes at its copy.
    flash: Option<(u32, (u64, u64))>,
    /// The microphone's samples at which the second node needs no others yet.
    pub(crate) hears: Option<Range<u64>>,
    /// Samples sent at a time.
    pub(crate) stretch: u64,
    /// The A-DSP stays home while the phone listens to its microphone.
    pub(crate) deaf: bool,
    /// The step and the A-DSP's instructions at the last look whether it works ([`TikuNode::beside_works`]); `None`
    /// where what it did before says nothing.
    look: Option<(u64, u64)>,
    /// The step the device phase must come to for the A-DSP.
    due: u64,
    sends: Sends,
    loaded: Loaded,
    /// The A-DSP's own work ([`ALONE`]).
    alone: Loaded,
    /// The A-DSP goes out for its own work at once ([`ALONE`]).
    early: bool,
    /// How often [`Loaded`] looks, and the instructions a step it looks for.
    load: (u64, u64),
    /// It goes out for its work though the phone sends nothing and has little to do (a test's).
    silent: bool,
    /// It goes out wherever it can and stays there, idle or not (a test's).
    idle: bool,
    /// [`How::transfers`].
    transfers: bool,
    /// [`How::moves_in`].
    moves_in: bool,
    /// The data words its transfer block's last move read: the first, and how many. A set-back at one of them gives the
    /// second node all that follow.
    pub(crate) moves: (u32, u32),
    /// [`How::heavy`].
    heavy: bool,
    rest: u64,
    pause: u64,
    since: u64,
    pages: Vec<u32>,
    pub(crate) lead: u64,
    pub(crate) every: u64,
    /// The places the second node's translator may take.
    pub(crate) places: u32,
    /// Set-backs and homes nothing asked for (for the tests).
    pub(crate) force: Force,
    /// It stays out however long the waits are (for the tests).
    pub(crate) stay: bool,
    /// The A-DSP stays home ([`TikuNode::beside_stays`]).
    whole: bool,
    pub(crate) count: TwoCoresStats,
}

/// Why it came home, for [`TwoCoresStats::homes`]; the second node's own reasons are `Why`'s numbers.
#[derive(Copy, Clone)]
enum For {
    Settle = 0,
    Input = 6,
    Code = 7,
    Busy = 8,
    Block = 9,
}

impl Beside {
    pub(crate) fn new(made_of: (ResolvedNode, NodeBuildOptions, TikuOptions)) -> Beside {
        Beside {
            peer: None,
            told: None,
            came: None,
            turns: false,
            core: None,
            line: None,
            lender: None,
            made_of,
            on: false,
            out: false,
            n: 0,
            lines: IrqInputs::NONE,
            after: false,
            pll: (false, 0, None),
            nor: (0, 0),
            flash: None,
            hears: None,
            stretch: STRETCH,
            deaf: false,
            look: None,
            sends: Sends::default(),
            loaded: Loaded::default(),
            alone: Loaded::default(),
            early: true,
            load: (LOAD_LOOK, LOAD),
            silent: false,
            idle: false,
            transfers: true,
            moves_in: true,
            moves: (0, 0),
            heavy: true,
            due: u64::MAX,
            rest: 0,
            pause: PAUSE,
            since: 0,
            pages: Vec::new(),
            lead: LEAD,
            every: EVERY,
            places: PLACES,
            force: Force::default(),
            stay: false,
            whole: false,
            count: TwoCoresStats::default(),
        }
    }

    /// How the second node is driven.
    const fn how(&self) -> How {
        How {
            every: self.every,
            idle: self.idle,
            transfers: self.transfers,
            moves_in: self.moves_in,
            heavy: self.heavy,
            places: self.places,
        }
    }

    /// The second node hears `e` from now on, while the A-DSP is out.
    pub(crate) fn hear(&mut self, e: Ears) {
        self.hears = e.good_for();
        self.count.ears[0] += 1;
        if let Some(p) = self.peer.as_mut() {
            p.hear(e);
        }
    }

    /// The second node given up, its thread with it: the next time out makes another. The A-DSP is home.
    pub(crate) fn part(&mut self) {
        debug_assert!(!self.out, "the A-DSP is out");
        match self.peer.take() {
            Some(Peer::Line(mut p)) => self.line = p.end(),
            Some(Peer::Turns(_, w)) => self.line = w.line,
            _ => {}
        }
        self.flash = None;
    }

    /// Whether there is a second node, or a processor core for one.
    fn has_core(&mut self) -> bool {
        if self.peer.is_none() && self.line.is_none() {
            self.line = self.lender.as_ref().and_then(|l| l.lend(FIRST));
        }
        self.peer.is_some() || self.turns || self.line.is_some() || self.core.is_some()
    }

    /// The counts at step `now`, those of the trip under way among them.
    fn counted(&self, now: u64) -> TwoCoresStats {
        let mut c = self.count;
        if self.out {
            c.steps_out += now.saturating_sub(self.since);
        }
        c
    }

    /// The report's line at step `now`.
    pub(crate) fn report(&self, now: u64) -> String {
        let c = self.counted(now);
        let w = self.peer.as_ref().map(Peer::report).unwrap_or_default();
        format!(
            "two-cores out {} time(s), {} steps; {} slots, {} accesses; heard {}, set back at a word heard {}; \
             blocks told {}, made there {}, its translator {} place(s) at most, anew {} time(s); \
             homes: asked {} page {} sdram {} transfer {} \
             access {} stop {} input {} code {} busy {} block {} still {} idle {}; backs: value {} line {} no line {}, forced: read {} top {} \
             tail {}; {w}",
            c.outs,
            c.steps_out,
            c.slots,
            c.accesses,
            c.ears[0],
            c.ears[1],
            c.blocks[0],
            c.blocks[1],
            c.places[0],
            c.places[1],
            c.homes[0],
            c.homes[1],
            c.homes[2],
            c.homes[3],
            c.homes[4],
            c.homes[5],
            c.homes[6],
            c.homes[7],
            c.homes[8],
            c.homes[9],
            c.homes[10],
            c.homes[11],
            c.backs[0],
            c.backs[1],
            c.backs[2],
            c.backs[3],
            c.backs[4],
            c.backs[5]
        )
    }

    /// Where the split does not pay on this host: the steps the A-DSP stays home ([`crate::gain`]).
    fn lost(&mut self, now: u64) -> Option<u64> {
        if !self.out {
            return None;
        }
        if self.force.rest != 0 && now >= self.since + self.force.rest {
            return Some(self.force.rest);
        }
        if self.stay {
            return None;
        }
        match self.peer.as_mut()? {
            Peer::Line(p) => p.lost(now),
            Peer::Turns(..) => None,
            #[cfg(not(target_arch = "wasm32"))]
            Peer::Thread(p) => p.lost(now),
        }
    }

    /// Waits until every step below `step` is done there.
    fn wait(&mut self, now: u64, step: u64) {
        let (n, lead) = (self.n, self.lead);
        if let Some(p) = self.peer.as_mut() {
            p.wait(n, now.saturating_sub(1), step, lead);
        }
    }

    fn next(&self) -> Option<Rec> {
        self.peer.as_ref()?.get(self.n)
    }

    /// The step whose phase the next record needs.
    fn due_of(&self, now: u64) -> u64 {
        if !self.out {
            // past its rest every phase looks whether it may go: none is asked for
            return if self.on && now < self.rest {
                self.rest
            } else {
                u64::MAX
            };
        }
        // the front first: a record made since is of a step at or past it
        let front = self.peer.as_ref().and_then(Peer::front);
        match (front, self.next()) {
            (None, _) => now + 1,
            (_, Some(r)) => r.step + 1,
            (Some(f), None) => f + 1,
        }
    }
}

fn pll_marks(f: &Fab) -> PllMarks {
    let p = &f.d.pll[0];
    (
        p.locked,
        p.pllcr,
        p.lle.as_deref().map(|l| (l.rate_num, l.rate_den, l.ref_hz)),
    )
}

fn nor_marks(f: &Fab) -> (u64, u64) {
    (f.d.nor.nor.n_program, f.d.nor.nor.n_erase)
}

/// The machine's blocks as the A-DSP starts out with them, the SDRAM it reads among them.
#[inline(never)]
fn start_truth(f: &Fab) -> Truth {
    let mut truth = f.truth(None);
    let at = crate::dsp_views::SDRAM_WINDOW_AT;
    truth.sdram = (
        at,
        f.stores.bytes(f.ids.sdram)[at as usize..(at + crate::dsp_views::SDRAM_WINDOW_BYTES) as usize].to_vec(),
    );
    truth
}

/// The A-DSP itself as it starts out: its core `agent`, its memory, its coprocessor, its counts.
#[inline(never)]
fn start_body(f: &Fab, agent: AgentSave, blocks: Vec<u8>) -> Body {
    Body {
        agent,
        iram: f.stores.bytes(f.ids.adsp_iram).to_vec(),
        block: f.stores.bytes(f.ids.adsp).to_vec(),
        counts: f.a_counts(),
        hwe: f.d.hwe.clone(),
        blocks,
        places: (0, 0),
    }
}

/// Whether `bytes` bytes at `pa` meet the A-DSP's block in the MCU's space.
#[inline(always)]
pub(crate) fn in_block(pa: u32, bytes: u32) -> bool {
    [map::ADSP_LO, map::ADSP_HI]
        .into_iter()
        .any(|at| pa.wrapping_sub(at) < map::ADSP_PIECE || at.wrapping_sub(pa) < bytes)
}

impl Fab {
    /// The quiet window's end by the blocks alone, without the A-DSP's due.
    pub(crate) fn window(&self) -> u64 {
        if self.quiet_until == self.cut.0 {
            self.cut.1
        } else {
            self.quiet_until
        }
    }

    /// The A-DSP out no more, its memory as at the top of step `step`, the records taken behind it. Its core follows
    /// before the node looks at it again ([`TikuNode::beside_in`]).
    #[cold]
    #[inline(never)]
    fn beside_memory(&mut self, step: u64, why: usize) {
        let Some(mut b) = self.beside.take() else { return };
        self.a_out = false;
        b.out = false;
        b.count.homes[why] += 1;
        b.count.steps_out += step.saturating_sub(b.since);
        // a page is met once, a save asks nothing of the A-DSP, and one with nothing to do is out again when it works;
        // the rest may come again at once
        if [For::Settle as usize, Why::Page as usize, Why::Idle as usize].contains(&why) {
            b.rest = step + 1;
        } else {
            if step.saturating_sub(b.since) > 16 * b.pause {
                b.pause = PAUSE;
            } else {
                b.pause = (2 * b.pause).min(PAUSE_MAX);
            }
            b.rest = step + b.pause;
        }
        if why == Why::Idle as usize {
            b.look = None;
        }
        let n = b.n;
        if let Some(h) = b.peer.as_mut().map(|p| p.home(self, n, step)) {
            let mut moved = Vec::new();
            for (id, bytes) in [(self.ids.adsp_iram, &h.iram), (self.ids.adsp, &h.block)] {
                put(self, id, bytes, |off| moved.push((id, off)));
            }
            self.set_a_counts(&h.counts);
            self.d.hwe = h.hwe;
            b.count.blocks[1] += blocks_in(&h.blocks);
            b.count.places[0] = b.count.places[0].max(u64::from(h.places.0));
            b.count.places[1] += u64::from(h.places.1);
            b.came = Some(Came {
                agent: h.agent,
                moved,
                blocks: h.blocks,
            });
        }
        self.beside = Some(b);
    }

    /// Before another master's access to `bytes` bytes at `pa` that acts now: where they meet the A-DSP's block while the
    /// A-DSP is out, it comes home first, for its block is as it was when it left. Its part of this step is still to
    /// come, so the access finds what it did in the steps before, as by turns.
    #[inline(always)]
    pub(crate) fn meets_block(&mut self, pa: u32, bytes: u32) {
        if self.a_out && in_block(pa, bytes) {
            self.beside_memory(self.cx.now, For::Block as usize);
            // the core follows at the sampling these ask for
            self.lines_stale = true;
            self.levers.dsp_stale = true;
        }
    }

    /// Before DMA channel `ch` moves: [`Fab::meets_block`] for all it may reach from either of its pointers. Home too
    /// early costs time only.
    pub(crate) fn channel_meets(&mut self, ch: usize) {
        use ngfxe_ip_wd2::sdma::{Sdma, reg};
        if !self.a_out {
            return;
        }
        let word = |r| self.d.sdma.word(ch, r);
        let n = word(reg::COUNT).saturating_add(1);
        let ways = [(reg::SRCP, reg::SRCI), (reg::DSTP, reg::DSTI)].map(|(at, by)| {
            let (at, by) = (Sdma::mcu_address(word(at)), word(by));
            // one that goes down: all of the space
            if by >> 31 == 0 {
                (at, by.saturating_mul(n).max(4))
            } else {
                (0, u32::MAX)
            }
        });
        for (at, bytes) in ways {
            self.meets_block(at, bytes);
        }
    }

    /// Takes the A-DSP's due out of the quiet window.
    fn uncut(&mut self) {
        self.quiet_until = self.window();
        self.cut = (u64::MAX, u64::MAX);
    }
}

impl TikuNode {
    /// What the A-DSP on a core of its own did, for the report: nothing where it never went out.
    #[must_use]
    pub fn two_cores_lines(&self) -> Vec<String> {
        let Some(b) = self.fab.beside.as_deref().filter(|b| b.count.outs != 0) else {
            return Vec::new();
        };
        alloc::vec![b.report(self.fab.cx.now)]
    }

    /// What the A-DSP on a core of its own did so far.
    #[must_use]
    pub fn two_cores_stats(&self) -> TwoCoresStats {
        let Some(b) = self.fab.beside.as_deref() else {
            return TwoCoresStats::default();
        };
        TwoCoresStats {
            full: b.peer.as_ref().map_or(0, Peer::full),
            ..b.counted(self.fab.cx.now)
        }
    }

    /// Whether the A-DSP is out.
    pub(crate) fn beside_out(&self) -> bool {
        self.fab.beside.as_deref().is_some_and(|b| b.out)
    }

    /// The A-DSP's due put into the quiet window's end.
    fn beside_cut(&mut self) {
        let (own, now) = (self.fab.window(), self.fab.cx.now);
        let due = match self.fab.beside.as_deref_mut() {
            Some(b) => {
                b.due = b.due_of(now);
                b.due
            }
            None => u64::MAX,
        };
        if due < own {
            self.fab.cut = (due, own);
            self.fab.quiet_until = due;
        } else {
            self.fab.cut = (u64::MAX, u64::MAX);
            self.fab.quiet_until = own;
        }
    }

    /// The window's end set by a caller: the A-DSP's due put into it again.
    pub(crate) fn beside_recut(&mut self) {
        self.fab.cut = (u64::MAX, u64::MAX);
        if self.fab.beside.is_some() {
            self.beside_cut();
        }
    }

    /// The device phase at the context's time, the A-DSP's place in the step before it.
    pub(crate) fn beside_phase(&mut self, forced: bool) {
        let Some(b) = self.fab.beside.as_deref().filter(|b| b.on || b.out) else {
            self.fab.device_phase(forced);
            return;
        };
        let (due, out) = (b.due, b.out);
        self.fab.uncut();
        let now = self.fab.cx.now;
        if out && now >= due {
            self.beside_slot(now);
            // a sampling in there put its due in again; the phase works the window's end out by the blocks alone, and one
            // that falls on that due would be taken for it
            self.fab.uncut();
        }
        self.fab.device_phase(forced);
        if out && self.fab.beside.as_deref_mut().is_some_and(|b| b.out && b.force.home()) {
            let now = self.fab.cx.now;
            self.beside_home_at(now, For::Settle as usize);
        }
        let now = self.fab.cx.now;
        if out && let Some(rest) = self.fab.beside.as_deref_mut().and_then(|b| b.lost(now)) {
            self.beside_home_at(now, For::Busy as usize);
            if let Some(b) = self.fab.beside.as_deref_mut() {
                b.rest = now + rest;
            }
        }
        if !self.beside_out() && self.beside_works() && self.beside_may_go() {
            if self.fab.levers.dsp_stale {
                self.sample_dsps();
            }
            if self.beside_may_go() && self.beside_made() {
                self.beside_go();
            }
        }
        self.beside_cut();
    }

    /// Whether the A-DSP can run on a core of its own as the machine's blocks are: with power, its rings on, not held,
    /// the NOR read as plain memory, and, where the split is given up for a phone that listens, no microphone heard.
    fn beside_fits(&self, b: &Beside) -> bool {
        let d = &self.fab.d;
        self.on
            && d.uem.power_state() == PowerMode::On
            && (d.ctsi.ctsi.system_select() >> RINGS_BIT[A]) & 1 != 0
            && !held(&d.dspmif[A])
            && d.nor.transparent()
            && !(b.deaf && (d.codec.mic_path() || d.headset_listens()))
    }

    /// Whether the A-DSP has work enough to go out for, at home: by its instructions over the last [`LOOK`] steps, and
    /// only where one processor core is not enough: while the phone sends, for it rings and is in a call then, and
    /// where its three cores have much to do at once ([`LOAD`]) or the A-DSP alone has ([`ALONE`]). A tone, a tune or
    /// the camera's picture would cost the host more on two cores and gain nothing, and so would an idle core.
    fn beside_works(&mut self) -> bool {
        let bursts = self.fab.d.radio.net.n_tx_bursts;
        let mcu = self.cpu.counts().steps;
        let (Some(b), Some(d)) = (self.fab.beside.as_deref_mut(), self.dsps.as_deref()) else {
            return false;
        };
        let (now, done) = (self.fab.cx.now, d[A].agent.core().instret());
        if b.idle {
            return true;
        }
        let (at, from) = *b.look.get_or_insert((now, done));
        let steps = now.saturating_sub(at);
        if steps < LOOK {
            return false;
        }
        b.look = Some((now, done));
        let all = mcu.wrapping_add(d[0].agent.core().instret()).wrapping_add(done);
        let (sends, loaded) = (b.sends.at(now, bursts), b.loaded.at(now, all, b.load));
        let alone = b.alone.at(now, done, ALONE) && b.early;
        (sends || loaded || alone || b.silent) && done.saturating_sub(from).saturating_mul(WORKS) >= steps
    }

    /// Whether the A-DSP may go out now, at a step's top.
    fn beside_may_go(&self) -> bool {
        let f = &*self.fab;
        let (Some(b), Some(d)) = (self.fab.beside.as_deref(), self.dsps.as_deref()) else {
            return false;
        };
        let gate = d[A].agent.gate();
        b.on && !b.whole
            && f.cx.now >= b.rest
            && self.beside_fits(b)
            && (gate.is_open() || gate == GateReasons::IDLE)
            && f.d.pll[0].locked
            && f.d.nor.nor.next_edge(f.cx.now).is_none()
            && !f.cx.fx.tracing()
            && !f.run.per_insn
            && f.dsps[A].steps.is_none()
            && d[A].observer.is_none()
            && !d[A].agent.core().stalled()
            && f.stop.is_none()
            && !f.d.latch.pending
    }

    /// The second node of `made_of`, just built, its flash of `nor` bytes; `None` where none can be.
    pub(crate) fn twin(
        made_of: &(ResolvedNode, NodeBuildOptions, TikuOptions),
        nor: usize,
        xlat: XlatAsk,
        spawn: Option<&Spawner>,
        how: How,
    ) -> Option<Second> {
        let (n, m, o) = made_of;
        let nor = LaidMedia::one(crate::NOR_SLOT, alloc::vec![0u8; nor].into_boxed_slice());
        let mut twin = TikuNode::build(n, m, o, Box::new(NoNet), nor).ok()?;
        twin.fab.beside = None;
        #[cfg(dsp_xlat)]
        {
            twin.spawn = spawn.cloned();
        }
        #[cfg(not(dsp_xlat))]
        let _ = spawn;
        twin.fab.levers.dsp_plain_fetch = xlat.plain_fetch;
        twin.fab.levers.dsp_close_trial = xlat.close_trial;
        twin.fab.levers.dsp_failing_pass = xlat.failing_pass;
        twin.fab.levers.dsp_wide_checks = xlat.wide_checks;
        twin.fab.levers.dsp_look = xlat.look;
        twin.fab.levers.dsp_moves = xlat.moves;
        twin.fab.levers.xlat_stands.dsps = xlat.stands;
        twin.fab.levers.xlat_makings.dsps = xlat.makings;
        if xlat.on {
            let _ = twin.set_dsp_xlat(true);
        }
        Some(Second::new(Box::new(twin), how))
    }

    /// The other end of the A-DSP's work, made where there is none.
    fn beside_peer(&self, b: &mut Beside) -> Option<Peer> {
        let xlat = XlatAsk {
            on: self.dsps.as_deref().is_some_and(|d| d[A].xlat.is_some()),
            plain_fetch: self.fab.levers.dsp_plain_fetch,
            close_trial: self.fab.levers.dsp_close_trial,
            failing_pass: self.fab.levers.dsp_failing_pass,
            wide_checks: self.fab.levers.dsp_wide_checks,
            look: self.fab.levers.dsp_look,
            moves: self.fab.levers.dsp_moves,
            stands: self.fab.levers.xlat_stands.dsps,
            makings: self.fab.levers.xlat_makings.dsps,
        };
        let nor = self.fab.stores.bytes(self.fab.ids.nor).len();
        if !b.turns
            && let Some(l) = b.line.take()
        {
            let cfg = *self.dsps.as_deref()?[A].agent.core().config();
            let board = b.made_of.0.board.id;
            return Some(Peer::Line(Box::new(Lined::new(l, cfg, board, nor, xlat, b.how()))));
        }
        #[cfg(dsp_xlat)]
        let spawn = self.spawn.as_ref();
        #[cfg(not(dsp_xlat))]
        let spawn: Option<&Spawner> = None;
        #[cfg(not(target_arch = "wasm32"))]
        if !b.turns {
            let core = b.core.as_ref()?;
            let (made_of, spawn, how) = (b.made_of.clone(), spawn.cloned(), b.how());
            let make = move || TikuNode::twin(&made_of, nor, xlat, spawn.as_ref(), how);
            return Some(Peer::Thread(Box::new(crate::link::Threaded::new(make, core))));
        }
        let s = TikuNode::twin(&b.made_of, nor, xlat, spawn, b.how())?;
        Some(Peer::Turns(Box::new(s), Watch::new(b.line.take())))
    }

    /// Whether the second node is there to go out to. It is made on the core it is to run on while the A-DSP runs on
    /// here; where it is not made yet, or no core is lent, that is asked again after a while.
    fn beside_made(&mut self) -> bool {
        let Some(mut b) = self.fab.beside.take() else {
            return false;
        };
        if b.peer.is_none() && b.has_core() {
            b.peer = self.beside_peer(&mut b);
            b.told = None;
            b.on = b.peer.is_some();
        }
        let made = match b.peer.as_mut().map(Peer::made) {
            Some(Some(made)) => made || b.stay,
            Some(None) => {
                (b.peer, b.on) = (None, false);
                false
            }
            None => false,
        };
        if !made {
            b.rest = self.fab.cx.now + ASK;
        }
        self.fab.beside = Some(b);
        made
    }

    /// Sends the A-DSP out at the step's top.
    fn beside_go(&mut self) {
        let Some(mut b) = self.fab.beside.take() else { return };
        if let Some(p) = b.peer.as_mut() {
            p.begin();
        }
        let s = self.beside_start(&mut b);
        let f = &mut *self.fab;
        b.n = 0;
        b.after = false;
        b.out = true;
        b.since = f.cx.now;
        b.count.outs += 1;
        f.a_out = true;
        let lead = b.lead;
        if let Some(p) = b.peer.as_mut() {
            p.start(s, lead);
        }
        self.agents[1 + A].domain.gate.hold(GateReasons::IDLE);
        self.agents[1 + A].local = Time(ticks(f.cx.now));
        self.fab.beside = Some(b);
    }

    /// What the A-DSP starts out with at the step's top, `b`'s marks of it set.
    #[inline(never)]
    fn beside_start(&mut self, b: &mut Beside) -> Box<Start> {
        self.fab.sync_flash();
        let blocks = self.dsp_profile_since(A, &mut b.told, BLOCKS_OUT);
        b.count.blocks[0] += blocks_in(&blocks);
        let f = &mut *self.fab;
        let agent = &mut self.dsps.as_deref_mut().expect("the DSPs")[A];
        f.hand_code(A, &mut agent.agent);
        let nor = nor_marks(f);
        let off = f.dsps[A].flash.1;
        let flash = if b.flash == Some((off, nor)) {
            None
        } else {
            b.flash = Some((off, nor));
            Some((off, flash_window(f, off)))
        };
        let truth = start_truth(f);
        let ears = f.ears(b.stretch);
        b.hears = ears.good_for();
        b.lines = agent.agent.lines();
        b.pll = pll_marks(f);
        b.nor = nor;
        Box::new(Start {
            body: start_body(f, agent.agent.save(), blocks),
            truth,
            scr: [f.d.brain.out[ngfxe_ip_wd2::brain::Row::Scr as usize]],
            steps: f.cx.steps,
            pll: f.d.pll[0].clone(),
            dspmif: f.d.dspmif[A].clone(),
            ears,
            flash,
        })
    }

    /// The A-DSP's place in the step before `now`: its accesses there performed and compared, then what follows a run.
    fn beside_slot(&mut self, now: u64) {
        let s = now - 1;
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
        b.wait(now, now);
        let Some(r) = b.next().filter(|r| r.step <= s) else {
            return;
        };
        debug_assert_eq!(r.step, s, "a record left behind: {r:?}");
        self.fab.cx.now = s;
        self.beside_step(now, s);
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.after = false;
        }
        self.fab.cx.now = now;
    }

    fn beside_step(&mut self, now: u64, s: u64) {
        let stale = self.fab.levers.dsp_stale;
        // lines it was given at the step's top that never came
        if self.beside_next().is_some_and(|r| r.kind == Kind::Lines && !r.after) {
            self.beside_back(None, Place::Top(s), 2);
        }
        let seen = crate::dsp::mail_seen(&self.fab, A);
        let mut any = false;
        loop {
            let Some(b) = self.fab.beside.as_deref_mut() else {
                return;
            };
            b.wait(now, now);
            let Some(r) = b.next().filter(|r| r.step == s) else {
                break;
            };
            let write = match r.kind {
                Kind::Lines => break,
                Kind::Home => {
                    debug_assert!(!any, "a step taken in part");
                    let why = r.value as usize;
                    if r.value == Why::Page as u64 {
                        b.pages.push(r.at);
                    }
                    self.beside_home_at(s, why);
                    if let Some(b) = self.fab.beside.as_deref_mut().filter(|_| why == Why::Still as usize) {
                        // each takes the host some time: seconds of the phone's until the next, twice as many each time
                        b.rest = s + (crate::TIME_BASE.step_hz() << b.count.homes[why].min(12));
                    }
                    let end = Time(ticks(s + 1));
                    let _ = self.run_dsp_to(A, end, end);
                    return;
                }
                Kind::PortWrite | Kind::Write => true,
                Kind::PortRead | Kind::Read => false,
            };
            any = true;
            b.n += 1;
            b.count.accesses += 1;
            let forced = !write && b.force.here();
            let f = &mut *self.fab;
            f.running = 1 + A as u8;
            f.d.running = f.running;
            let at = Origin {
                pc: r.pc,
                lr: 0,
                mode: 0,
            };
            let v = match r.kind {
                Kind::PortRead | Kind::PortWrite => f
                    .dsp_port(r.at as u16, write.then_some(r.value as u16), r.pc)
                    .unwrap_or(0),
                Kind::Read => C55xBus::read(f, r.at, at).expect("a read the core made"),
                _ => {
                    C55xBus::write(f, r.at, r.value as u16, at).expect("a write the core made");
                    0
                }
            };
            f.dsps[A].wait = 0;
            f.running = 0;
            f.d.running = 0;
            if !write && (u64::from(v) != r.value || forced) {
                let why = if u64::from(v) == r.value { 3 } else { 0 };
                let (from, n) = f.beside.as_deref().map_or((0, 0), |b| b.moves);
                let more = r.at.checked_sub(from).filter(|&i| i < n).map_or(1, |i| n - i);
                let truth = f.truth((r.kind == Kind::Read).then_some((r.at, more)));
                let b = self.fab.beside.as_deref_mut().expect("the A-DSP is out");
                b.count.backs[why] += 1;
                b.count.ears[1] += u64::from(why == 0 && r.kind == Kind::PortRead && r.at == crate::ears::WORD);
                let last = Rec {
                    value: u64::from(v),
                    ..r
                };
                let n = b.n;
                if let Some(p) = b.peer.as_mut() {
                    p.back(n - 1, Some(last), Place::Access, truth);
                }
            }
        }
        if any {
            if let Some(b) = self.fab.beside.as_deref_mut() {
                b.count.slots += 1;
                b.after = true;
            }
            crate::dsp::mail_rang(&mut self.fab, A, seen);
            self.fab.drain();
            self.fab.take_trace();
            if self.fab.cx.fx.touched() || (self.fab.levers.dsp_stale && !stale) {
                self.sample_dsps();
            }
        }
        if self
            .beside_next()
            .is_some_and(|r| r.step == s && r.kind == Kind::Lines && r.after)
        {
            self.beside_back(None, Place::Tail(s), 2);
        } else if any && self.fab.beside.as_deref_mut().is_some_and(|b| b.out && b.force.here()) {
            self.beside_back(None, Place::Tail(s), 5);
        }
    }

    fn beside_next(&self) -> Option<Rec> {
        self.fab.beside.as_deref().filter(|b| b.out)?.next()
    }

    /// Sets the second node back to the records taken, with `last` after them, to go on at `place`.
    fn beside_back(&mut self, last: Option<Rec>, place: Place, why: usize) {
        let truth = self.fab.truth(None);
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
        b.count.backs[why] += 1;
        if let Some(p) = b.peer.as_mut() {
            p.back(b.n, last, place, truth);
        }
        b.n += u64::from(last.is_some());
    }

    /// The A-DSP's part of a sampling while it is out: its lines compared with those it was given, or home where an
    /// input moved that it cannot take out there.
    pub(crate) fn beside_sample(&mut self) {
        let f = &*self.fab;
        let Some(b) = self.fab.beside.as_deref().filter(|b| b.out) else {
            return;
        };
        let (now, after) = (f.cx.now, b.after);
        let input = !self.beside_fits(b)
            || pll_marks(f) != b.pll
            || nor_marks(f) != b.nor
            || crate::dsp_views::flash_offset(f.d.brain.out[ngfxe_ip_wd2::brain::Row::Scr as usize], A)
                != f.dsps[A].flash.1;
        if input {
            self.beside_home_at(now + u64::from(after), For::Input as usize);
            return;
        }
        if self.beside_code() {
            self.beside_home_at(now + u64::from(after), For::Code as usize);
            return;
        }
        let lines = crate::dsp::lines(&self.fab.d, A);
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
        if lines == b.lines {
            return;
        }
        b.wait(now + 1, now + u64::from(after));
        b.lines = lines;
        let r = Rec {
            step: now,
            pc: 0,
            kind: Kind::Lines,
            after,
            at: 0,
            value: lines.0,
        };
        if b.next() == Some(r) {
            b.n += 1;
            if b.force.here() {
                let (place, why) = if after {
                    (Place::Tail(now), 5)
                } else {
                    (Place::Top(now), 4)
                };
                self.beside_back(None, place, why);
            }
        } else {
            let place = if after { Place::Tail(now) } else { Place::Top(now) };
            self.beside_back(Some(r), place, 1);
        }
        self.beside_cut();
    }

    /// Other masters' writes since the last look into memory the A-DSP runs code in: whether one met a page it runs.
    /// This node's own core drops its decoded code over them.
    pub(crate) fn beside_code(&mut self) -> bool {
        let f = &mut *self.fab;
        if !f.dsps[A].code_owed() && !f.peer_code[A].owed() {
            return false;
        }
        let Fab {
            beside,
            dsps,
            peer_code,
            ..
        } = f;
        let (Some(b), Some(d)) = (beside.as_deref(), self.dsps.as_deref_mut()) else {
            return false;
        };
        let agent = &mut d[A].agent;
        let mut met = false;
        let mut take = |r: ngfxe_emu_core::AddrRange| {
            met |= b
                .pages
                .iter()
                .any(|&p| r.start < u64::from(p) + 256 && u64::from(p) < r.end);
            agent.invalidate_code(r);
        };
        dsps[A].dsp_code.take(PROGRAM_SPACE, &mut take);
        peer_code[A].take(PROGRAM_SPACE, &mut take);
        met
    }

    /// The A-DSP home, at the node's time: before a save, a reset, a switch.
    pub(crate) fn beside_home(&mut self) {
        self.beside_in();
        if self.beside_out() {
            let now = self.fab.cx.now;
            self.beside_home_at(now, For::Settle as usize);
            self.beside_cut();
        }
    }

    /// The A-DSP home at the top of step `step`, the records taken behind it.
    fn beside_home_at(&mut self, step: u64, why: usize) {
        self.fab.beside_memory(step, why);
        self.beside_in();
    }

    /// The A-DSP's core home after its memory ([`Fab::beside_memory`]), where it waits to be.
    pub(crate) fn beside_in(&mut self) {
        let f = &mut *self.fab;
        let Some(h) = f.beside.as_deref_mut().and_then(|b| b.came.take()) else {
            return;
        };
        let agent = &mut self.dsps.as_deref_mut().expect("the DSPs")[A];
        for (id, off) in h.moved {
            for r in seen_at(f, id, off).into_iter().flatten() {
                agent.agent.invalidate_code(r);
            }
        }
        // what it wrote outside its own memory was performed here, past this core's decoded code
        for (at, n) in [
            (crate::dsp_views::API_RAM, map::API_BYTES),
            (crate::dsp_views::SHARED_RAM, crate::dsp_views::SHARED_BYTES),
            (crate::dsp_views::SDRAM_WINDOW, crate::dsp_views::SDRAM_WINDOW_BYTES),
        ] {
            agent.agent.invalidate_code(ngfxe_emu_core::AddrRange {
                start: u64::from(at),
                end: u64::from(at + n),
            });
        }
        agent.agent.restore(&h.agent);
        let t = Time(ticks(f.cx.now));
        agent.follow(&mut self.agents[1 + A], t);
        let _ = self.warm_dsp(A, &h.blocks);
    }

    /// With `on` the A-DSP is at home and stays there, whatever the switch says (the machine's audit).
    pub(crate) fn beside_stays(&mut self, on: bool) {
        if on {
            self.beside_home();
        }
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.whole = on;
        }
    }

    /// Turns the switch.
    pub(crate) fn set_beside(&mut self, on: bool) -> bool {
        self.beside_home();
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return false;
        };
        b.on = on;
        b.rest = 0;
        b.part();
        self.fab.quiet_until = 0;
        self.fab.cut = (u64::MAX, u64::MAX);
        true
    }

    /// Turns a part of the switch (`crate::levers::TWO_CORES`): `part` is the name's rest, `.turns` or `.back.3`.
    pub(crate) fn set_beside_part(&mut self, part: &str, on: bool) -> bool {
        self.beside_home();
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return false;
        };
        let mut words = part.split('.').skip(1);
        let what = words.next().unwrap_or_default();
        let n = words.next().and_then(|n| n.parse::<u64>().ok());
        let set = |of: u64| if on { of } else { 0 };
        match (what, n) {
            ("turns", None) => b.turns = on,
            ("stay", None) => b.stay = on,
            ("back", Some(n)) => b.force.every = set(n),
            ("random", Some(n)) => b.force.random = set(n),
            ("home", Some(n)) => b.force.home = set(n),
            ("rest", Some(n)) => b.force.rest = set(n),
            ("lead", Some(n)) => b.lead = n,
            ("every", Some(n)) => b.every = n,
            ("places", Some(n)) => b.places = u32::try_from(n).unwrap_or(u32::MAX),
            ("hear", Some(n)) => b.stretch = n,
            ("load", Some(n)) => b.load = if on { (2 * LOOK, n) } else { (LOAD_LOOK, LOAD) },
            ("deaf", None) => b.deaf = on,
            ("silent", None) => b.silent = on,
            ("idle", None) => b.idle = on,
            ("transfers", None) => b.transfers = on,
            ("moves-in", None) => b.moves_in = on,
            ("heavy", None) => b.heavy = on,
            ("early", None) => b.early = on,
            _ => return false,
        }
        b.part();
        true
    }

    /// The A-DSP's place given up with nothing taken home: the state it had goes (a load).
    pub(crate) fn beside_forget(&mut self) {
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.out = false;
            b.came = None;
            b.rest = 0;
            // the steps may be earlier ones
            b.look = None;
            b.sends = Sends::default();
            b.loaded = Loaded::default();
            b.alone = Loaded::default();
            self.fab.a_out = false;
            // the NOR may be another
            b.flash = None;
        }
        self.fab.cut = (u64::MAX, u64::MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_sends_for_a_second_after_a_burst() {
        let mut s = Sends::default();
        assert!(!s.at(100, 7), "bursts of before the first look say nothing");
        assert!(!s.at(13_100, 7));
        assert!(s.at(26_100, 8));
        // the slow associated channel's next burst is 480 ms later
        assert!(s.at(26_100 + 12_480_000, 8));
        assert!(s.at(26_100 + 12_480_001, 9));
        assert!(s.at(26_100 + 12_480_000 + SENDING, 9));
        assert!(!s.at(26_101 + 12_480_000 + SENDING, 9));
    }

    #[test]
    fn a_phone_is_loaded_for_a_second_after_a_look_with_much_work() {
        let mut l = Loaded::default();
        let mut done = 1_000_000_000;
        let mut now = 0;
        let mut on = |a_step: u64, steps: u64| {
            for _ in 0..steps / LOOK {
                (now, done) = (now + LOOK, done + LOOK * a_step);
                l.at(now, done, (LOAD_LOOK, LOAD));
            }
            l.at(now, done, (LOAD_LOOK, LOAD))
        };
        assert!(!on(LOAD - 1, 10 * LOAD_LOOK), "less work than that");
        assert!(!on(LOAD, LOAD_LOOK / 2), "and that much for a moment");
        assert!(on(LOAD, 2 * LOAD_LOOK));
        assert!(on(0, LOADED - LOAD_LOOK), "a second of it");
        assert!(!on(0, 2 * LOAD_LOOK));
    }
}
