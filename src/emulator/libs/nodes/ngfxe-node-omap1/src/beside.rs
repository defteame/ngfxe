// SPDX-License-Identifier: MPL-2.0

//! The DSP beside the machine: it runs ahead on a second fabric ([`crate::ahead`]), and this one takes what the chip
//! sees of it at the time it would have run it to ([`Out`]). A run-time switch ([`crate::levers::TWO_CORES`]), off as
//! built, never state.
//!
//! **The same machine.** What the DSP does inside its subsystem nobody else sees. What it does outside is noted there: a
//! word read or written in the chip's memories, an access to a block of the chip's, the moves of its DMA for an event.
//! Here each note is carried out where the DSP's run would have come to it: a read is held against what stands there now,
//! a write made, an access made on the block itself and its answer held against the one the DSP went on with. The lines
//! the DSP saw are held against the real ones, and the events its DMA had against those that came.
//!
//! **Where one differs** the DSP went on with something that was not so. Where that lies between two phases, or at the end
//! of one, it goes back to that place there and on from it with what the chip has now ([`Fab::out_back`]). Else it comes
//! home as it was before that place ([`Ahead::home`]) and runs here from there on, as it always does; at the next phase's
//! end it may go out again.
//!
//! **It comes home** as well before anything reaches what is out with it: the MPU's window on its memory and on its
//! ports, its clocks, its reset, the memory management unit's registers, a save.
//!
//! **How far ahead.** A frame of the voice bus brings a word nobody knows before. While its frames come the DSP runs to
//! the next one's time at most, and on once that one is late.
//!
//! **Where** ([`Ways`]): on a processor core the host lends ([`crate::far`]), or, for the tests, by turns on this thread.
//! Over a line the DSP goes out awake only, and one that sleeps on comes home, so that nobody waits for it: a phone whose
//! DSP is at rest has nothing of all this. Nor has one whose DSP makes a short sound: it goes out only once it has been at
//! work for half a second ([`Stretch`]), and the second fabric's translator has made the blocks that work ran
//! ([`Lined::makes`]), so that nobody waits for those either. It stays there for as long as the work goes on where the
//! host's clock shows that this saves time ([`Cost`]), else it stays home. So it does for a time where the core is not
//! free any more.
//!
//! **What is not held against the chip.** Code outside the subsystem is, when the core takes it in, not each time it
//! runs: were the MPU to write other code over it and nobody to clear the DSP's instruction cache, one that is out might
//! run on with other bytes than one here. Who looks at the node without moving it ([`Omap1Node::fab`], the LCD's
//! picture) finds the subsystem's memory as it was when the DSP went out. And the log's line on a register that is
//! asked again and again may count an answer twice that was taken back.
//!
//! [`Omap1Node::fab`]: crate::Omap1Node::fab

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Le, SpaceCounters, Stores, View, kind};
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_core::line::{ENGINE, Lines, NearLine};
use ngfxe_emu_core::{AddrSpace, Counters, Ctx, FaultPolicy, RegionKind, StoreId, Time, ViewId};
use ngfxe_ip_omap::omap1::clocks::Clkm;
use ngfxe_ip_omap::omap1::dsp;
use ngfxe_ip_omap::omap1::dsp::intc::DspIntc;
use ngfxe_ip_omap::omap1::intc::Intc;
use ngfxe_ip_omap::omap1::latches::Latches;
use ngfxe_ip_omap::omap1::mailbox::Mailbox;
use ngfxe_ip_omap::omap1::mcbsp::Mcbsp;
use ngfxe_ip_omap::omap1::mcsi::Mcsi;
use ngfxe_subsys_lead3::gain::{Cost, SLICE, Stretch};

use crate::ahead::{self, Ahead, Nothing, Place, lines, note, place, placed};
use crate::boot::Boot;
use crate::builder::{GEOMETRY, map};
use crate::devs::Asked;
use crate::dsp_run::{BEAT, Core};
use crate::dsp_xlat::{blocks_anew, blocks_ran};
use crate::fabric::{Fab, Needs};
use crate::far::{Far, LineWork, Lined, Meets, made_of};
use crate::links::VOICE;
use crate::map::{DSP_CLKM, DSP_MEMORY, KEPT, MEMORIES, MPUI, TRAFFIC};

/// A microsecond of the phone's time.
const US: u64 = crate::TIME_BASE.master_hz() / 1_000_000;
/// How far ahead the DSP runs as built.
const LEAD: u64 = 1000 * US;
/// How long it stays after the second fabric could not go on.
const RESTS: u64 = 200 * US;
/// The longest time between two frames of the voice bus that is one.
const FRAMES: u64 = 1000 * US;
/// How late such a frame may come, for an instruction of the MPU's that is under way: so long, and so many phases. Beside
/// an MPU that sleeps each phase takes a tick further and asks over the line for it.
const LATE: u64 = 2 * US;
const LATE_PHASES: u32 = 16;
/// How long the DSP stays after the MPU reached what is out with it.
const SHY: u64 = 20 * US;
/// How long the DSP is at work before it goes out, and the longest pause that counts as work. It makes sound a frame of
/// 20 ms at a time. A ring, a song or a film goes on for seconds. The camera's own sound at a press takes 0.36 s on the
/// 7710 and 0.40 s on the 9500; a tap, a scroll, a key and a call under way give it nothing to do \[I: counted in five
/// scenes of the two\].
const AT_WORK: u64 = 500_000 * US;
const PAUSES: u64 = 40_000 * US;
/// How long before the node asks again for a line, for a second fabric that is being made, and for a core.
const LENDS: u64 = 10_000 * US;
const MAKES: u64 = 1000 * US;
const FREES: u64 = 250_000 * US;
/// ... and for a host whose processors have no time to spare.
const ROOMS: u64 = 1_000_000 * US;
/// How long a DSP that is out at a line's far end may sleep, and how long it stays out at a time: what it takes to make
/// it again from where it went out, should that end be gone, is so much at most.
const SLEEPS: u64 = 3000 * US;
const LONG: u64 = 100_000 * US;
/// The phone's time between two looks at whether a slice of the DSP's work is over ([`Cost`]).
const LOOKS: u64 = 250 * US;
/// How long the DSP is at work before the blocks that run count as its work's; how many of them keep it home until the
/// second one's translator has made them too, and how many times that is asked for them at most before the DSP goes out.
const COUNTS: u64 = 100_000 * US;
const BLOCKS: usize = 64;
const TELLS: u32 = 3;
/// The items a line on a thread of this process has room for, as many as a page's.
#[cfg(not(target_arch = "wasm32"))]
const ITEMS: usize = 1 << 14;

/// Why the DSP came home.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Why {
    /// A word or a register it read was another one.
    Read,
    /// An event for its DMA that it did not have, or not there.
    Event,
    /// Its lines were others.
    Line,
    /// An access of the MPU's between it and what it did after a phase.
    Order,
    /// The second fabric could not go on.
    Halt,
    /// What was asked for is out with it.
    Shy,
    /// The voice bus' frame came at another time.
    Voice,
    /// The whole machine was wanted.
    Whole,
    /// A test's.
    Test,
    /// It sleeps.
    Sleeps,
    /// It was out for long.
    Long,
    /// The host has no core for it, or the split cost more than it saved.
    Cost,
}

/// The causes' names, in their order.
const WHY: [&str; 12] = [
    "read", "event", "line", "order", "halt", "asked", "voice", "whole", "test", "sleep", "long", "cost",
];

/// A group of notes: its kind and flags, its time, when what it tells was due and the core's last bundle before it
/// started, where its words are and how many.
#[derive(Copy, Clone, Debug)]
struct Head {
    what: u32,
    t: Time,
    asked: Time,
    last: Time,
    at: usize,
    len: usize,
}

impl Head {
    const fn kind(self) -> u32 {
        self.what & 0xFF
    }

    /// When the machine comes to it, the core brought to its very time at `met` last: the end of the beat its bundle
    /// starts in, or when it was due. One core comes to a beat at its end, so that what its own blocks do in the beat it
    /// went to wait in is done there too, but not where it was met after that.
    const fn due(self, met: Time) -> Time {
        let end = Time((self.last.0 / BEAT + 1) * BEAT);
        match self.kind() {
            note::RUN => end,
            note::OWN if self.last.0 >= met.0 && self.asked.0 < end.0 => end,
            _ => self.asked,
        }
    }
}

/// The notes that wait for their time.
#[derive(Default)]
struct Notes {
    words: Vec<u32>,
    /// The first word that is not read yet, and the groups read that no [`note::FRONT`] came after.
    read: usize,
    fresh: Vec<Head>,
    /// The core's and its own blocks'.
    run: VecDeque<Head>,
    /// The phases'.
    phases: VecDeque<Head>,
}

impl Notes {
    fn clear(&mut self) {
        self.words.clear();
        self.read = 0;
        self.fresh.clear();
        self.run.clear();
        self.phases.clear();
    }

    /// Those that were read count for nothing.
    fn drops(&mut self) {
        self.fresh.clear();
        self.run.clear();
        self.phases.clear();
    }

    /// Room for more: what was used up goes.
    fn makes_room(&mut self) {
        let first = |h: Option<&Head>| h.map_or(usize::MAX, |h| h.at);
        let used = first(self.run.front())
            .min(first(self.phases.front()))
            .min(first(self.fresh.first()))
            .min(self.read);
        if used == self.words.len() {
            self.words.clear();
            self.read = 0;
        } else if used > 1 << 16 {
            self.words.drain(..used);
            self.read -= used;
            for h in self.run.iter_mut().chain(&mut self.phases).chain(&mut self.fresh) {
                h.at -= used;
            }
        }
    }

    /// The next group, once all its words are here. Between two there may be words of 0.
    fn next(&mut self) -> Option<Head> {
        while self.words.get(self.read) == Some(&0) {
            self.read += 1;
        }
        let &[what, len, lo, hi, _] = self.words.get(self.read..)?.first_chunk::<{ note::HEAD }>()?;
        let t = Time(u64::from(lo) | u64::from(hi) << 32);
        let mut h = Head {
            what,
            t,
            asked: t,
            last: t,
            at: self.read + note::HEAD,
            len: len as usize,
        };
        (h.at + h.len <= self.words.len()).then(|| {
            self.read = h.at + h.len;
            if h.kind() == note::OWN {
                let before = |n: usize| Time(t.0.saturating_sub(u64::from(self.words[h.at + n])));
                (h.asked, h.last) = (before(0), before(1));
                (h.at, h.len) = (h.at + 2, h.len - 2);
            }
            h
        })
    }
}

/// What a group's notes changed, to take it back.
#[derive(Default)]
struct Undo {
    places: Vec<(u32, u32)>,
    bytes: Vec<u8>,
    blocks: Option<Box<Blocks>>,
}

/// The chip's blocks as they were.
struct Blocks {
    counts: Counters,
    space: SpaceCounters,
    mailbox: Mailbox,
    clkm: Clkm,
    level1: Intc,
    level2: Intc,
    second: DspIntc,
    clocks: Latches,
    mcbsps: [Mcbsp; 3],
    mcsis: Box<[Mcsi; 2]>,
    asks: (u32, u32),
    asked: Asked,
}

impl Undo {
    fn clear(&mut self) {
        self.places.clear();
        self.bytes.clear();
        self.blocks = None;
    }

    /// The blocks stand as they are.
    fn keeps(&mut self, f: &Fab) {
        if self.blocks.is_none() {
            let d = &*f.d;
            self.blocks = Some(Box::new(Blocks {
                counts: *f.cx.fx.counters(),
                space: *f.view.counters(),
                mailbox: d.mailbox.clone(),
                clkm: d.clkm.clone(),
                level1: d.level1.clone(),
                level2: d.level2.clone(),
                second: d.side.level2.clone(),
                clocks: d.kept[DSP_CLKM].clone(),
                mcbsps: d.mcbsps.clone(),
                mcsis: d.mcsis.clone(),
                asks: (d.side.asks, d.side.twice),
                asked: d.asked.clone(),
            }));
        }
    }

    /// Everything is as it was, at the line's far end `far` too.
    fn back(&mut self, f: &mut Fab, far: &mut Option<Far>) {
        let mut end = self.bytes.len();
        for &(at, len) in self.places.iter().rev() {
            let ((store, at), len) = (placed(at), len as usize);
            end -= len;
            if let Some(to) = f.stores.bytes_mut(store).get_mut(at as usize..at as usize + len) {
                to.copy_from_slice(&self.bytes[end..end + len]);
            }
            f.stores.mark_dirty(store, at, len as u32);
            if let Some(Far::Line(l)) = far {
                l.lays(place(store, at), &self.bytes[end..end + len]);
            }
        }
        if let Some(b) = self.blocks.take() {
            f.cx.drain(&mut Nothing);
            *f.cx.fx.counters_mut() = b.counts;
            *f.view.counters_mut() = b.space;
            let d = &mut *f.d;
            d.mailbox = b.mailbox;
            d.clkm = b.clkm;
            d.level1 = b.level1;
            d.level2 = b.level2;
            d.side.level2 = b.second;
            d.kept[DSP_CLKM] = b.clocks;
            d.mcbsps = b.mcbsps;
            d.mcsis = b.mcsis;
            (d.side.asks, d.side.twice) = b.asks;
            d.asked = b.asked;
        }
        self.clear();
    }
}

/// What a test has it do now and then, though nothing differs.
#[derive(Copy, Clone, Debug, Default)]
struct Force {
    /// Every so many groups one counts as another one after it was carried out.
    back: u32,
    /// Every so many phases it comes home.
    home: u32,
    /// Both at places a number picks.
    seed: u64,
    n: (u32, u32),
    /// One that counts as another one brings it home, the next one sends it back.
    homes: bool,
    /// The machine waits until the second fabric is made.
    made: bool,
    /// The DSP is out whatever it costs.
    pays: bool,
}

impl Force {
    /// Whether the next of `every` is one, or a number picks it.
    fn picks(&mut self, back: bool) -> bool {
        let (every, n) = if back {
            (self.back, &mut self.n.0)
        } else {
            (self.home, &mut self.n.1)
        };
        *n += 1;
        if every != 0 && *n >= every {
            *n = 0;
            return true;
        }
        if self.seed != 0 {
            // xorshift64
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            return self.seed.is_multiple_of(if back { 61 } else { 97 });
        }
        false
    }
}

/// What it did, for the report.
#[derive(Clone, Debug, Default)]
pub struct TwoCoresStats {
    /// How often the DSP went out.
    pub outs: u64,
    /// How often it came home, by cause.
    pub homes: [u64; WHY.len()],
    /// How often it was sent back and stayed out, by cause.
    pub backs: [u64; WHY.len()],
    /// The phone's time it was out, in the time base's ticks.
    pub away: u64,
    /// The time its core ran awake there and on the machine's own fabric, in ticks too.
    pub awake: (u64, u64),
    /// The groups of notes carried out, and their words.
    pub groups: (u64, u64),
    /// How often the second fabric was asked to go on.
    pub asks: u64,
    /// The copies it kept of itself, and the phone's time it ran again.
    pub points: u64,
    /// See `points`.
    pub again: u64,
    /// Over a line: how often the machine waited, how long in nanoseconds, and how long of it for the DSP to come home.
    pub waits: (u64, u64, u64),
    /// ... the second fabric's own time, in nanoseconds.
    pub ran: u64,
    /// ... what a microsecond of its core's takes there, in nanoseconds.
    pub pace: u64,
    /// ... the times it came home as the dearer way ([`Cost`]), and what a microsecond of the phone's took in nanoseconds
    /// when that was last looked at, at home and out.
    pub shown: (u64, [u64; 2]),
    /// ... the times the second fabric's translator was asked to make blocks before the DSP went out, how many the last
    /// time, and how many it had then.
    pub told: (u64, u64, u64),
    /// ... the times it stayed home as the host's processors had no time to spare.
    pub full: u64,
    /// ... the orders, their bytes and the pages that went over.
    pub orders: (u64, u64, u64),
    /// ... the far end is gone, and the DSP stays.
    pub lost: bool,
}

/// What the second fabric is asked for.
#[derive(Copy, Clone)]
enum Ask {
    /// To run on to the first time at most; the notes up to the second one are awaited.
    Runs(Time, Time),
    /// Every bundle that starts before the time.
    Needs(Time),
    /// The phase of the voice bus' word that comes at the first time, and to run on to the second one.
    Voice(Time, u16, Time),
}

/// Where a second fabric may run, and how.
pub(crate) struct Ways {
    /// By turns on the machine's own thread.
    pub(crate) turns: bool,
    /// Its DSP's code is translated: whether its blocks go straight on ([`crate::levers::XLAT_JUMPS`]).
    pub(crate) xlat: Option<bool>,
    /// The host's threads for the translator's making, its core for a part of the machine, its lines to one.
    pub(crate) spawn: Option<Spawner>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) core: Option<Spawner>,
    pub(crate) line: Option<Lines>,
}

impl Ways {
    /// A line to a core the host lends now.
    fn lent(&self) -> Option<Box<dyn NearLine>> {
        let line = self.line.as_ref().and_then(|l| l.lend(ENGINE));
        #[cfg(not(target_arch = "wasm32"))]
        let line = line.or_else(|| {
            let spawn = self.spawn.clone();
            let serve = move |l: &mut dyn ngfxe_emu_core::line::FarLine| {
                let mut order = Vec::new();
                l.order(&mut order);
                crate::far::serve(l, &order, spawn.as_ref())
            };
            Some(ngfxe_subsys_lead3::pipe::line_that_looks(
                self.core.as_ref()?,
                ITEMS,
                serve,
            ))
        });
        line
    }
}

/// A second fabric beside `sdram` bytes of memory, its DSP at rest: the machine's memories and nothing of the board's.
/// `quiet` and `late` are the machine's own ([`crate::levers`]).
pub(crate) fn second(sdram: u32, quiet: bool, late: bool) -> Option<Box<Ahead>> {
    let mut cx = Ctx::new(crate::NODE);
    cx.fx.set_fault_policy(FaultPolicy::Zero);
    let mut stores = Stores::new();
    let mut view = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, GEOMETRY);
    map(&mut view, &mut stores, sdram).ok()?;
    let mut far = Fab::boxed(view, stores, cx, Box::default(), Boot::Unknown, false);
    (far.quiet, far.late.on) = (quiet, late);
    Some(Box::new(Ahead::new(far)))
}

/// The machine's side of a DSP that may run on a second fabric.
pub(crate) struct Out {
    /// Whether the DSP may go out.
    pub(crate) on: bool,
    /// It stays at home whatever that says (the machine's audit).
    pub(crate) whole: bool,
    pub(crate) ways: Ways,
    pub(crate) far: Option<Far>,
    notes: Notes,
    undo: Undo,
    /// Where the machine is.
    at: Place,
    /// The phase under way began with the DSP brought to its time.
    hard: bool,
    /// Every bundle that starts before this ran as a phase or an access brought the DSP to its time, or at home.
    met: Time,
    /// How far the notes go: the phases, and the bundles that start before.
    front: (Time, Time),
    /// ... how many of the voice bus' words have had their phase there, and since when the DSP sleeps.
    heard: u32,
    asleep: Option<Time>,
    /// The second fabric goes no further.
    halted: bool,
    /// How many times it was sent back whose [`note::BACK`] has not come: the groups before are of ways it left.
    skips: u32,
    /// Where it was sent back to last.
    backed: Option<Place>,
    /// The lines the DSP has.
    told: u32,
    /// The core's cache as it was when the DSP came home; the second one's has older code.
    flushes: u64,
    pub(crate) stale: bool,
    /// The translated blocks the second one's translator has been told of.
    blocks: Option<usize>,
    /// The DSP stays until then.
    rests: Time,
    /// How long it has been at work, and how long it has to be to go out.
    stretch: Stretch,
    after: u64,
    /// What it costs there and at home, whether it is there by that, and when to look again.
    cost: Cost,
    stays: bool,
    looks: Time,
    /// Whether the blocks that run are those of the work under way, how many of them the second one's translator was last
    /// asked to make, and the times it was before the DSP goes out.
    counts: bool,
    had: usize,
    tells: u32,
    /// Whether they are made, and what the work costs at home is seen once more.
    sees: bool,
    /// The voice bus' last frame, and the time between two; the phases since the next one was due.
    voice: (Time, u64),
    late: u32,
    went: Time,
    lead: u64,
    force: Force,
    agreed: Vec<u8>,
    blank: Box<Core>,
    bytes: Vec<u8>,
    pub(crate) stats: TwoCoresStats,
}

impl Out {
    /// The machine's side of a second fabric where `ways` say, beside a subsystem of `ram` bytes.
    pub(crate) fn new(ways: Ways, ram: usize) -> Box<Out> {
        Box::new(Out {
            on: true,
            whole: false,
            ways,
            far: None,
            notes: Notes::default(),
            undo: Undo::default(),
            at: Place::default(),
            hard: false,
            met: Time::ZERO,
            front: (Time::ZERO, Time::ZERO),
            heard: 0,
            asleep: None,
            halted: false,
            skips: 0,
            backed: None,
            told: 0,
            flushes: 0,
            stale: true,
            blocks: None,
            rests: Time::ZERO,
            stretch: Stretch::default(),
            after: AT_WORK,
            cost: Cost::new(SLICE),
            stays: false,
            looks: Time::ZERO,
            counts: false,
            had: 0,
            tells: 0,
            sees: false,
            voice: (Time::ZERO, 0),
            late: 0,
            went: Time::ZERO,
            lead: LEAD,
            force: Force::default(),
            agreed: alloc::vec![0; ram],
            blank: crate::dsp_run::core(),
            bytes: Vec::new(),
            stats: TwoCoresStats::default(),
        })
    }

    /// Whether the DSP at home, which is `awake` at `now`, has been at work long enough to go out.
    fn works(&mut self, now: Time, awake: bool) -> Option<u64> {
        let long = self.stretch.look(now.0, awake, PAUSES);
        long.or_else(|| (self.after == 0).then_some(0))
    }

    /// Whether the work's cost at home is seen anew first: what it took while blocks were made for it says too much.
    fn first(&mut self, now: Time) -> bool {
        if self.tells != 0 && !core::mem::replace(&mut self.sees, true) {
            self.cost.anew();
        }
        !self.cost.may(now.0 / US)
    }

    /// With the word for it, the machine waits until the blocks it asked for are made.
    fn waits(&mut self) -> bool {
        match &mut self.far {
            Some(Far::Line(l)) if self.force.made => l.ready(true),
            _ => false,
        }
    }

    /// Sets what `word` names; `false` where it names nothing.
    pub(crate) fn sets(&mut self, word: &str) -> bool {
        let (name, n) = word.split_once('.').unwrap_or((word, ""));
        if name == "turns" {
            (self.ways.turns, self.far, self.after) = (true, None, 0);
            self.cost = Cost::new(0);
            return n.is_empty();
        }
        if name == "made" {
            self.force.made = true;
            return n.is_empty();
        }
        if name == "pays" {
            (self.force.pays, self.after, self.cost) = (true, 0, Cost::new(0));
            return n.is_empty();
        }
        let Ok(n) = n.parse::<u32>() else { return false };
        match name {
            "lead" => self.lead = u64::from(n.max(1)) * US,
            "tries" => self.cost = Cost::new(u64::from(n)),
            "after" => self.after = u64::from(n) * 1000 * US,
            "back" => self.force.back = n,
            "home" => self.force.home = n,
            "random" => self.force.seed = u64::from(n),
            _ => return false,
        }
        true
    }

    /// Takes in the groups that have come, up to the last [`note::FRONT`]. The page the second fabric waits for.
    fn reads(&mut self) -> Option<u32> {
        let mut wants = None;
        while let Some(h) = self.notes.next() {
            match h.kind() {
                note::BACK => self.skips = self.skips.saturating_sub(1),
                kind if self.skips != 0 && kind != note::WORTH => {}
                note::FRONT => {
                    let body = &self.notes.words[h.at..];
                    (self.front, self.heard) = ((h.t, time(body)), body[2]);
                    self.halted |= h.what & note::HALTED != 0;
                    self.asleep = (h.what & note::SLEEPS != 0).then(|| self.asleep.unwrap_or(h.t));
                    for h in self.notes.fresh.drain(..) {
                        match h.kind() {
                            note::RUN | note::OWN => self.notes.run.push_back(h),
                            _ => self.notes.phases.push_back(h),
                        }
                    }
                }
                note::WANTS => wants = Some(self.notes.words[h.at]),
                note::WORTH => {
                    if let Some(Far::Line(l)) = &mut self.far {
                        l.worth(h.t.0 as u32, (h.t.0 >> 32) as u32);
                    }
                }
                note::MADE | note::READY => {}
                _ => self.notes.fresh.push(h),
            }
        }
        wants
    }

    /// The voice bus' word that came has not had its phase on the second fabric.
    const fn deaf(&self) -> bool {
        self.at.hears && self.heard <= self.at.voices
    }

    /// What it did, for the report; `here`: the time its core ran awake on the machine's fabric.
    pub(crate) fn stats(&self, here: u64) -> TwoCoresStats {
        let mut s = self.stats.clone();
        s.awake.1 = here;
        match &self.far {
            Some(Far::Turns(a)) => {
                (s.points, s.again, s.awake.0) = (a.work.points, a.work.again, a.fab.dsp_woke);
            }
            Some(Far::Line(l)) => {
                let LineWork {
                    waits,
                    ran,
                    orders,
                    points,
                    again,
                    blocks,
                } = l.work;
                (s.waits, s.ran, s.orders, s.points, s.again) = (waits, ran.0, orders, points, again);
                (s.pace, s.shown) = (ran.0 * US / ran.1.max(1), self.cost.shown);
                (s.awake.0, s.told.2) = (ran.1, u64::from(blocks));
            }
            None => {}
        }
        s
    }

    /// The first thing the machine has to stop for.
    fn due(&self) -> Time {
        let of = |q: &VecDeque<Head>| q.front().map_or(Time::NEVER, |h| h.due(self.met));
        of(&self.notes.run).min(of(&self.notes.phases)).min(self.front.0)
    }

    /// The latest time the second fabric may run to from `now`; `now` itself while a frame of the voice bus is late.
    fn limit(&self, now: Time) -> Time {
        let to = Time(now.0 + self.lead);
        let next = self.voice.0.0 + self.voice.1;
        if self.voice.1 != 0 && now.0 <= next + LATE {
            to.min(Time(next.max(now.0)))
        } else {
            to
        }
    }

    /// The machine's place before anything of its phase at `now`, as every bundle that starts before `ran` ran: the
    /// phases before `now` are over, those of the beat `ran` lies in at most and none that the machine had not.
    fn before(&self, now: Time, ran: Time) -> Place {
        let mut last = (now.0.max(1) - 1).min((ran.0 / BEAT + 1) * BEAT - 1);
        if let Some(h) = self.notes.phases.front() {
            last = last.min(h.t.0.max(1) - 1);
        }
        Place {
            done: self.at.done.max(Time(last)),
            ran,
            phase: None,
            ..self.at
        }
    }

    /// Its place at `t` with no phase under way: every whole beat up to there ran.
    fn stands(&self, t: Time) -> Place {
        self.before(Time(t.0 + 1), self.ran_by(t))
    }

    /// The bundles that start before this ran by the phase at `t`.
    fn ran_by(&self, t: Time) -> Time {
        self.at.ran.max(Time(t.0 / BEAT * BEAT))
    }

    /// Its place inside the phase at `now`.
    fn within(&self, now: Time) -> Place {
        let phase = Some((now, self.at.phase.map_or(0, |p| p.1)));
        if self.hard {
            Place { phase, ..self.at }
        } else {
            Place {
                phase,
                ..self.before(now, self.ran_by(now))
            }
        }
    }

    /// `at`, a place the machine names, no further than what the DSP's own blocks did next, which it has not carried
    /// out: neither the bundles nor the phases it had none of reach that, and where it is past it (a phase within the
    /// beat the core went to sleep in, whose bundles go at its end) the place says so.
    fn owing(&self, at: Place) -> Place {
        let by = at.phase.map_or(at.done, |p| p.0).max(at.ran);
        let mut run = self.notes.run.iter().take_while(|h| h.asked <= by);
        let Some(h) = run.find(|h| h.kind() == note::OWN) else {
            return at;
        };
        if h.last >= at.ran {
            // the core has yet to go to wait there, and comes to it by itself
            return at;
        }
        let (t, before) = (h.t, Time(h.t.0.max(1) - 1));
        Place {
            done: at.done.min(before).max(self.at.done),
            ran: at.ran.min(before),
            owed: Some(t),
            ..at
        }
    }

    /// The machine was loaded: what was seen of the time before does not count.
    pub(crate) fn loaded(&mut self) {
        (self.stale, self.rests, self.voice) = (true, Time::ZERO, (Time::ZERO, 0));
        (self.stretch, self.looks) = (Stretch::default(), Time::ZERO);
        self.ends();
    }

    /// The DSP's work is over.
    const fn ends(&mut self) {
        self.cost.ends();
        (self.stays, self.tells, self.sees) = (false, 0, false);
        (self.counts, self.had) = (false, 0);
    }

    /// The report's lines; `here` as for [`Out::stats`].
    pub(crate) fn lines(&self, here: u64) -> Vec<String> {
        let s = self.stats(here);
        if s.outs == 0 {
            return Vec::new();
        }
        let mut causes = String::new();
        for (n, why) in s.homes.iter().zip(WHY).filter(|(n, _)| **n != 0) {
            causes.push_str(&format!(" {why} {n}"));
        }
        let ms = |t: u64| t / (1000 * US);
        let mut backs = String::new();
        for (n, why) in s.backs.iter().zip(WHY).filter(|(n, _)| **n != 0) {
            backs.push_str(&format!(" {why} {n}"));
        }
        let mut lines = alloc::vec![
            format!(
                "two-cores the DSP was out {} time(s), {} ms of the phone's, {} % of its work; home for{causes}; sent back \
                 for{backs}",
                s.outs,
                ms(s.away),
                s.awake.0 * 100 / (s.awake.0 + s.awake.1).max(1)
            ),
            format!(
                "two-cores {} group(s) of {} word(s) in {} asking(s); {} copies, {} ms run again",
                s.groups.0,
                s.groups.1,
                s.asks,
                s.points,
                ms(s.again)
            ),
        ];
        if s.orders.0 != 0 {
            let ms = |ns: u64| ns / 1_000_000;
            lines.push(format!(
                "two-cores on a core of its own {} ms, {} ns for a microsecond of its work; {} wait(s), {} ms, {} of them \
                 for its way home; {} order(s), {} KiB, {} page(s)",
                ms(s.ran),
                s.pace,
                s.waits.0,
                ms(s.waits.1),
                ms(s.waits.2),
                s.orders.0,
                s.orders.1 >> 10,
                s.orders.2
            ));
            let (dearer, [here, there]) = s.shown;
            lines.push(format!(
                "two-cores its blocks made ahead {} time(s); home as the dearer way {dearer} time(s), a microsecond last took \
                 {here} ns with the DSP here and {there} with it out; of {} blocks told last {} were there; the \
                 computer had no time to spare {} time(s)",
                s.told.0, s.told.1, s.told.2, s.full
            ));
        }
        lines
    }
}

/// Whether an access of the MPU's at `pa` reaches what is out with the DSP.
fn shy(pa: u32, write: bool) -> bool {
    let of = |n: usize| pa & !0xFF == KEPT[n].base & !0xFF;
    // the window on its memory, that on its ports
    matches!(pa >> 24, 0xE0 | 0xE1) || write && (of(MPUI) || of(TRAFFIC) || pa & !0xFF == dsp::mmu::BASE)
}

impl Fab {
    /// The second fabric made where the ways have it, or asked for at a line's far end; none where the host lends nothing.
    fn out_makes(&self, o: &mut Out) {
        let sdram = self.stores.bytes(StoreId(0)).len() as u32;
        let (quiet, late, w) = (self.quiet, self.late.on, &o.ways);
        o.far = if w.turns {
            second(sdram, quiet, late).map(|mut a| {
                if let Some(jumps) = w.xlat {
                    crate::dsp_xlat::second_xlat(&mut a.fab, w.spawn.as_ref(), jumps);
                }
                Far::Turns(a)
            })
        } else {
            let make = made_of(sdram, quiet, late, w.xlat);
            w.lent().map(|l| Far::Line(Box::new(Lined::new(l, &make))))
        };
        o.agreed.fill(0);
        (o.stale, o.blocks) = (true, None);
    }

    fn out_asks(&mut self, o: &mut Out, ask: Ask) {
        o.stats.asks += 1;
        o.notes.makes_room();
        let (at, lead) = (o.at, o.lead);
        match &mut o.far {
            None => o.halted = true,
            Some(Far::Turns(a)) => {
                a.passed(at);
                *a.lent() = Some(core::mem::take(&mut self.stores));
                let words = &mut o.notes.words;
                match ask {
                    Ask::Runs(to, _) => a.runs(to, words),
                    Ask::Needs(to) => a.needs(to, words),
                    Ask::Voice(now, word, _) => {
                        a.runs(now, words);
                        a.voice(now, word, words);
                    }
                }
                self.stores = a.lent().take().unwrap_or_default();
                let _ = o.reads();
            }
            Some(Far::Line(l)) => match ask {
                Ask::Runs(to, there) => {
                    let told = l.told();
                    if told < there || to.0 >= told.0 + lead / 8 {
                        l.tells(at.done, to);
                    }
                    self.out_waits(o, |o| o.front.0 >= there);
                }
                Ask::Needs(to) => {
                    if l.told().0 / BEAT * BEAT < to.0 {
                        l.needs(to);
                    }
                    self.out_waits(o, |o| o.front.1 >= to);
                }
                Ask::Voice(now, word, to) => l.voice(at.done, now, word, to),
            },
        }
    }

    /// Takes in the notes that have come over the line; the page the second fabric waits for goes there.
    fn out_reads(&self, o: &mut Out) {
        if let Some(at) = o.reads()
            && let Some(Far::Line(l)) = &mut o.far
        {
            l.here(&self.stores, at);
        }
    }

    /// Waits for the notes until `there` has enough of them, or none come any more.
    fn out_waits(&self, o: &mut Out, there: impl Fn(&Out) -> bool) {
        let mut wait = false;
        loop {
            self.out_reads(o);
            if there(o) || o.halted {
                return;
            }
            let Some(Far::Line(l)) = &mut o.far else { return };
            let had = o.notes.words.len();
            if !l.pull(&mut o.notes.words, wait) {
                o.halted = true;
            }
            wait = o.notes.words.len() == had;
        }
    }

    /// The region of the subsystem's RAM is plain memory for the MPU, or nothing.
    fn out_window(&mut self, kind: RegionKind) {
        if let Some(i) = self.view.region_at(MEMORIES[DSP_MEMORY].base) {
            self.view.lend_kind(i, kind);
        }
    }

    // --- there and home ------------------------------------------------------------------------------------------

    /// Whether the DSP at home could go out as it is.
    fn out_may(&self, o: &Out, now: Time) -> bool {
        let side = &self.d.side;
        o.on && !o.whole
            && now >= o.rests
            && side.runs()
            && !side.mmu.held()
            && side.asks == 0
            && (o.ways.turns || !side.s.asleep)
            && self.stop.is_none()
            && !self.held()
            && self.dsp.is_some()
    }

    /// Whether a second fabric is there with a core to run on, its translator with the work's blocks made; where not, the DSP
    /// stays for a time.
    fn out_there(&mut self, o: &mut Out, now: Time) -> bool {
        if o.far.is_none() {
            self.out_makes(o);
        }
        let rests = match &mut o.far {
            None => LENDS,
            Some(Far::Turns(_)) => return true,
            Some(Far::Line(l)) => match l.made(o.force.made) {
                None => {
                    (o.far, o.on, o.stats.lost) = (None, false, true);
                    return false;
                }
                Some(true) if o.force.pays => return true,
                Some(true) if o.cost.may(now.0 / US) && (o.tells == 0 || l.ready(o.force.made)) => {
                    let new = !o.stays && !o.cost.tried();
                    let asks = new && o.tells == 0 && o.cost.looks();
                    let room = if asks { l.room() } else { Some(true) };
                    if !l.free() || room.is_none() {
                        FREES
                    } else if room == Some(false) {
                        o.stats.full += 1;
                        ROOMS
                    } else if new && !o.sees && o.tells < TELLS && self.out_names(o) && !o.waits() || o.first(now) {
                        MAKES
                    } else {
                        return true;
                    }
                }
                Some(_) => MAKES,
            },
        };
        o.rests = Time(now.0 + rests);
        false
    }

    /// The second one's translator is asked for the blocks of the DSP's work where it was not for so many of them.
    /// Whether it was now.
    fn out_names(&mut self, o: &mut Out) -> bool {
        let ran = blocks_ran(self, ahead::BLOCKS_AHEAD);
        if ran.blocks <= o.had + if o.force.made { 0 } else { BLOCKS } {
            return false;
        }
        o.had = ran.blocks;
        (o.stats.told.0, o.stats.told.1) = (o.stats.told.0 + 1, ran.named as u64);
        self.out_gives(o, Some(&ran.profile));
        let code = self.code_pages(&ran.code);
        if let Some(Far::Line(l)) = &mut o.far {
            l.makes(&self.stores, &o.bytes, &code);
        }
        o.tells += 1;
        true
    }

    /// The DSP as it goes out is in `o.bytes`; with `ahead`, to have these blocks made there.
    fn out_gives(&mut self, o: &mut Out, ahead: Option<&[u8]>) {
        let flushes = self.dsp.as_deref().map_or(0, |c| c.code_epoch().flushes);
        let cleared = core::mem::take(&mut o.stale) || flushes != o.flushes;
        o.flushes = flushes;
        let to = (&mut o.blank, &mut o.agreed, &mut o.blocks, &mut o.bytes);
        ahead::gives(self, (cleared, ahead), to.0, to.1, to.2, to.3);
    }

    /// The DSP goes out at `now`, a phase's end.
    fn out_starts(&mut self, o: &mut Out, now: Time) {
        let Some(core) = self.dsp.as_deref() else { return };
        let asleep = self.d.side.s.asleep;
        let ran = if asleep { now } else { core.local() };
        self.out_gives(o, None);
        let to = o.limit(now);
        match &mut o.far {
            Some(Far::Turns(a)) => a.comes(&o.bytes),
            Some(Far::Line(l)) => l.starts(&self.stores, &o.bytes, now, to),
            None => return,
        }
        self.dsp_out = true;
        (o.stays, o.tells, o.sees, o.met) = (true, 0, false, ran);
        self.out_window(kind::UNMAPPED);
        o.notes.clear();
        o.at = Place {
            done: now,
            ran,
            ..Place::default()
        };
        (o.front, o.heard, o.halted) = ((now, ran), 0, false);
        (o.skips, o.backed) = (0, None);
        o.asleep = asleep.then_some(now);
        (o.told, o.went) = (lines(&self.d), now);
        o.stats.outs += 1;
    }

    /// A look at what the DSP's work, which has come to `now`, costs: whether it has to come home for that.
    fn out_looks(&self, o: &mut Out, now: Time) -> bool {
        o.looks = Time(now.0 + LOOKS);
        if self.dsp_out && o.asleep.is_none() {
            o.stretch.worked(now.0);
        }
        if o.stretch.over(now.0, PAUSES) {
            o.ends();
            return false;
        }
        let us = now.0 / US;
        match &mut o.far {
            Some(Far::Line(l)) if o.cost.due(us, o.stays) => o.cost.look(us, l.clock(), o.stays),
            _ => false,
        }
    }

    /// The end of a device phase at `now`: a DSP at home goes out where it may, one that is out runs on.
    pub(crate) fn out_goes(&mut self, now: Time) {
        let Some(mut o) = self.out.take() else { return };
        let dear = now >= o.looks && self.out_looks(&mut o, now);
        o.stays &= !dear;
        let long = (!self.dsp_out).then(|| o.works(now, !self.d.side.s.asleep)).flatten();
        if long.is_some_and(|n| n >= COUNTS) && !core::mem::replace(&mut o.counts, true) {
            blocks_anew(self);
        }
        if long.is_some_and(|n| n >= o.after) && self.out_may(&o, now) && self.out_there(&mut o, now) {
            self.out_starts(&mut o, now);
        }
        if self.dsp_out {
            if dear || o.force.picks(false) {
                let at = o.stands(now);
                self.out_home(&mut o, at, if dear { Why::Cost } else { Why::Test });
            } else {
                self.out_on(&mut o, now);
            }
        }
        self.out = Some(o);
    }

    /// The end of a phase at `now` that had nothing to do beyond the DSP's.
    pub(crate) fn out_rests(&mut self, now: Time) {
        if self.dsp_out
            && let Some(mut o) = self.out.take()
        {
            let at = o.stands(now);
            if o.notes.phases.front().is_some_and(|h| h.t <= now) {
                // the second fabric had one with more to do
                self.out_home(&mut o, at, Why::Event);
            } else {
                o.at = at;
            }
            self.out = Some(o);
        }
        self.out_goes(now);
    }

    /// The end of a phase at `now` with the DSP out: it is told how far it may run, the machine has notes beyond `now`, or
    /// the DSP comes home.
    fn out_on(&mut self, o: &mut Out, now: Time) {
        if o.voice.1 != 0 && now.0 >= o.voice.0.0 + o.voice.1 {
            o.late += 1;
            if o.late == LATE_PHASES {
                // the frames have ended, or have another rhythm: nobody waits for the next one
                o.voice.1 = 0;
            }
        }
        let to = o.limit(now);
        let mut why = None;
        if let Some(Far::Line(l)) = &mut o.far {
            if to.0 >= l.told().0 + o.lead / 8 {
                l.tells(o.at.done, to);
                if l.taken() && !o.force.pays {
                    (why, o.stays) = (Some((Why::Cost, FREES)), false);
                }
            }
            if o.front.0.0 < now.0 + o.lead / 4 && !o.halted {
                o.halted |= !l.pull(&mut o.notes.words, false);
                self.out_reads(o);
            }
            if o.asleep.is_some_and(|t| now.0 > t.0 + SLEEPS) {
                why = why.or(Some((Why::Sleeps, 0)));
            } else if now.0 > o.went.0 + LONG {
                why = why.or(Some((Why::Long, 0)));
            }
        }
        if why.is_none() && o.front.0 <= now && !o.halted && to > now {
            self.out_asks(o, Ask::Runs(to, Time(now.0 + 1)));
        }
        if why.is_none() && o.front.0 <= now && o.halted {
            why = Some((Why::Halt, RESTS));
        }
        if let Some((why, rests)) = why {
            let at = o.stands(now);
            self.out_home(o, at, why);
            o.rests = Time(self.cx.now + rests);
        }
    }

    fn out_home(&mut self, o: &mut Out, at: Place, why: Why) {
        let at = o.owing(at);
        match &mut o.far {
            Some(Far::Turns(a)) => {
                *a.lent() = Some(core::mem::take(&mut self.stores));
                a.home(at, &mut o.bytes);
                self.stores = a.lent().take().unwrap_or_default();
            }
            Some(Far::Line(l)) => {
                if !l.home(at, &mut o.bytes) {
                    self.out_again(o, at);
                }
            }
            None => {}
        }
        self.dsp_out = false;
        self.out_window(kind::RAM);
        ahead::takes(self, &mut o.blank, &mut o.agreed, &o.bytes);
        self.late.unwatched();
        self.rows_forget();
        o.flushes = self.dsp.as_deref().map_or(0, |c| c.code_epoch().flushes);
        o.notes.clear();
        o.at.phase = None;
        let rests = match why {
            Why::Halt => RESTS,
            Why::Shy => SHY,
            _ => 0,
        };
        o.rests = Time(self.cx.now + rests);
        o.stretch.worked(self.cx.now);
        o.stats.homes[why as usize] += 1;
        o.stats.away += self.cx.now.saturating_sub(o.went.0);
    }

    /// The DSP stays out and goes on from `at`, a place the second fabric is past, with what the chip has now; a phase under
    /// way there is over, one that comes after it (`meets`) is next. False where it has to come home.
    fn out_back(&mut self, o: &mut Out, at: Place, why: Why, meets: Meets) -> bool {
        let at = o.owing(at);
        let may = match why {
            Why::Line | Why::Read => true,
            Why::Order => meets.is_some(),
            Why::Test => {
                o.force.homes = !o.force.homes;
                !o.force.homes
            }
            _ => false,
        };
        // a second time at one place it would be no other way
        if !may || at.hears || self.d.side.asks != 0 || self.stop.is_some() || o.backed == Some(at) {
            return false;
        }
        o.bytes.clear();
        ahead::tells_blocks(self, &mut o.bytes);
        let over = at.phase.map(|p| p.0);
        let to = o.limit(self.now());
        match &mut o.far {
            Some(Far::Turns(a)) => {
                *a.lent() = Some(core::mem::take(&mut self.stores));
                a.returns(at);
                a.goes_from(over, &o.bytes);
                o.notes.drops();
                if let Some((now, hard)) = meets {
                    a.meets(now, hard, &mut o.notes.words);
                }
                self.stores = a.lent().take().unwrap_or_default();
            }
            Some(Far::Line(l)) if l.lives() => {
                l.goes_back(&self.stores, at, meets, &o.bytes, to);
                o.skips += 1;
                o.notes.drops();
            }
            _ => return false,
        }
        o.at = Place {
            done: over.unwrap_or(at.done),
            phase: None,
            owed: None,
            ..at
        };
        (o.front, o.heard, o.halted) = ((o.at.done, at.ran), at.voices, false);
        (o.asleep, o.backed) = (None, Some(at));
        o.told = lines(&self.d);
        o.stats.backs[why as usize] += 1;
        if o.ways.turns {
            let _ = o.reads();
        }
        true
    }

    /// The line's far end is gone with the DSP: it is made here as it was at `at`, from where it went out, and stays.
    #[cold]
    #[inline(never)]
    fn out_again(&mut self, o: &mut Out, at: Place) {
        let sdram = self.stores.bytes(StoreId(0)).len() as u32;
        if let Some(Far::Line(l)) = o.far.take()
            && let Some(mut a) = second(sdram, self.quiet, self.late.on)
        {
            l.again(&mut a, &o.agreed, at, &mut o.bytes);
        } else {
            self.cx.fx.invariant("the DSP that ran beside the machine is gone");
        }
        (o.on, o.stats.lost) = (false, true);
    }

    /// The DSP comes home as it is at the machine's time, before something that needs it there: `why`.
    #[cold]
    #[inline(never)]
    pub(crate) fn out_whole(&mut self, why: Why) {
        if !self.dsp_out {
            return;
        }
        if let Some(mut o) = self.out.take() {
            let at = o.stands(self.now());
            self.out_home(&mut o, at, why);
            self.out = Some(o);
            self.due = self.devs_due.min(self.dsp_due());
        }
    }

    /// Before the MPU's access at `pa`, a `write` or a read, the DSP brought to it where it has to be: whether it came
    /// home for it.
    #[cold]
    #[inline(never)]
    pub(crate) fn out_meets(&mut self, pa: u32, write: bool) -> bool {
        if !shy(pa, write) {
            return false;
        }
        let Some(mut o) = self.out.take() else { return false };
        // its memory as it is at the end of the last beat before the instruction's; a register at the access's time
        let at = if pa >> 24 == 0xE0 {
            o.stands(Time(self.reached().0.max(1) - 1))
        } else {
            Place { phase: None, ..o.at }
        };
        self.out_home(&mut o, at, Why::Shy);
        self.out = Some(o);
        self.due = self.devs_due.min(self.dsp_due());
        // the MPU's run may go on past the DSP's next beat
        self.needs = self.needs.max(Needs::Look);
        true
    }

    // --- the machine's run ---------------------------------------------------------------------------------------

    /// When the machine next needs a phase for the DSP that is out.
    pub(crate) fn out_due(&self) -> Time {
        self.out.as_deref().map_or(Time::NEVER, Out::due)
    }

    /// The DSP brought to the device phase at `now`: `hard`, to its very time, for an access or something from outside.
    pub(crate) fn dsp_to_phase(&mut self, now: Time, hard: bool) {
        if self.dsp_out {
            self.out_run(now, hard);
        } else if hard || self.out.is_none() {
            self.run_dsp(now);
        } else {
            self.dsp_catches_up(now);
        }
    }

    /// The DSP at home brought to `to` as the phases due up to there would have.
    pub(crate) fn dsp_catches_up(&mut self, to: Time) {
        while self.stop.is_none() {
            let due = self.dsp_due();
            if due > to {
                break;
            }
            self.run_dsp(due);
        }
    }

    /// A device phase begins at `now`; `hard` as [`Fab::dsp_to_phase`] has it.
    pub(crate) fn out_begins(&mut self, now: Time, hard: bool) {
        let Some(mut o) = self.out.take() else { return };
        o.hard = hard;
        if !self.out_reaches(&mut o, now) {
            let at = Place { phase: None, ..o.at };
            self.out_home(&mut o, at, Why::Halt);
        }
        self.out = Some(o);
    }

    /// The second fabric has the phase at `now`, which begins; false where it could not go on so far.
    fn out_reaches(&mut self, o: &mut Out, now: Time) -> bool {
        if o.front.0 < now && !o.halted && o.hard {
            self.out_asks(o, Ask::Needs(now));
        }
        if o.front.0 < now && !o.halted {
            self.out_asks(o, Ask::Runs(now, now));
        }
        if o.deaf() {
            self.out_waits(o, |o| !o.deaf());
        }
        let there = o.front.0 >= now && !o.deaf();
        if there {
            o.at.phase = Some((now, 0));
        }
        there
    }

    /// The DSP that is out brought to `to`, as [`Fab::run_dsp`] brings one at home: `hard`, to an access, else to the
    /// phase that is due at that time.
    pub(crate) fn out_run(&mut self, to: Time, hard: bool) {
        let Some(mut o) = self.out.take() else { return };
        let (touched, needs) = (self.cx.fx.take_touched(), core::mem::take(&mut self.needs));
        let at = self.d.side.at;
        let mut home = None;
        while let Err((place, why)) = self.out_applies(&mut o, to, hard) {
            let phase = o.at.phase;
            let meets = phase.filter(|_| why == Why::Order).map(|p| (p.0, hard));
            if !self.out_back(&mut o, place, why, meets) {
                home = Some((place, why));
                break;
            }
            if let Some((now, _)) = phase
                && !self.out_reaches(&mut o, now)
            {
                home = Some((Place { phase: None, ..o.at }, Why::Halt));
                break;
            }
        }
        self.d.side.at = at;
        self.dsp_moved |= self.cx.fx.take_touched();
        self.needs = needs;
        if touched {
            self.cx.fx.touch();
        }
        if let Some((at, why)) = home {
            self.out_home(&mut o, at, why);
        }
        self.out = Some(o);
        if home.is_some() {
            if hard {
                self.run_dsp(to);
            } else {
                self.dsp_catches_up(to);
            }
        }
    }

    /// The notes up to `to` carried out. `Err`: where the DSP comes home, and why.
    fn out_applies(&mut self, o: &mut Out, to: Time, hard: bool) -> Result<(), (Place, Why)> {
        let whole = Time(to.0 / BEAT * BEAT);
        let mut bound = if hard { to } else { whole };
        // what came for the DSP since it went on
        let came = if self.d.side.asks != 0 {
            Some(Why::Event)
        } else if lines(&self.d) != o.told && to > o.at.ran {
            Some(Why::Line)
        } else {
            None
        };
        if let Some(why) = came {
            return Err((Place { phase: None, ..o.at }, why));
        }
        if o.front.1 < bound && !o.halted {
            self.out_asks(o, Ask::Needs(bound));
        }
        let mut end = None;
        if o.front.1 < bound {
            (bound, end) = (o.front.1, Some(Why::Halt));
        }
        // a phase the machine had not, or that lies before bundles which now go first
        if let Some(h) = o.notes.phases.front() {
            let before = time(&o.notes.words[h.at..]);
            if h.t < self.now() || before < bound {
                (bound, end) = (bound.min(before), Some(Why::Order));
            }
        }
        let last = if end.is_some() { bound } else { to };
        let place = |o: &Out, ran: Time| {
            let ran = ran.max(o.at.ran);
            if hard {
                Place {
                    ran,
                    phase: None,
                    ..o.at
                }
            } else {
                o.before(to, ran)
            }
        };
        while let Some(&h) = o.notes.run.front() {
            let own = h.kind() == note::OWN;
            let due = if hard { h.asked } else { h.due(o.met) };
            if if own { due > last } else { h.t >= bound } {
                break;
            }
            let (from, ran) = if own {
                (Time(h.t.0 - 1), h.t)
            } else {
                (h.t, Time(h.t.0 + 1))
            };
            match self.out_does(o, h, 0) {
                Err(why) => return Err((place(o, from), why)),
                Ok(same) => {
                    self.dsp_moved |= own;
                    o.notes.run.pop_front();
                    o.at.ran = o.at.ran.max(ran);
                    if !same {
                        return Err((place(o, ran), Why::Line));
                    }
                }
            }
        }
        o.at.ran = o.at.ran.max(bound);
        if hard && end.is_none() {
            o.met = to;
        }
        end.map_or(Ok(()), |why| Err((place(o, bound), why)))
    }

    /// The notes of `h` from the `skip`th word on carried out, all or, where one differs, none. Whether the lines are the
    /// ones the DSP went on with.
    fn out_does(&mut self, o: &mut Out, h: Head, skip: usize) -> Result<bool, Why> {
        let body = &o.notes.words[h.at + skip..h.at + h.len];
        let mut same = true;
        let done = self.out_notes(body, h.t, &mut o.undo, &mut o.far, &mut o.told, &mut same);
        o.stats.groups.0 += 1;
        o.stats.groups.1 += body.len() as u64;
        let done = done.and_then(|()| if o.force.picks(true) { Err(Why::Test) } else { Ok(()) });
        if let Err(why) = done {
            o.undo.back(self, &mut o.far);
            return Err(why);
        }
        o.undo.clear();
        Ok(same)
    }

    fn out_notes(
        &mut self,
        body: &[u32],
        t: Time,
        undo: &mut Undo,
        far: &mut Option<Far>,
        told: &mut u32,
        same: &mut bool,
    ) -> Result<(), Why> {
        let mut n = 0;
        while let Some(&w) = body.get(n) {
            match w & 0xF {
                note::READ => {
                    let (store, at) = placed(body[n + 1]);
                    let at = at as usize;
                    let is = self.stores.bytes(store).get(at..at + 2);
                    if is != Some(&((w >> 16) as u16).to_le_bytes()) {
                        return Err(differs(far, body[n + 1], 2));
                    }
                    n += 2;
                }
                note::WRITE => {
                    self.out_lays(body[n + 1], &((w >> 16) as u16).to_le_bytes(), undo, far);
                    n += 2;
                }
                what @ (note::READS | note::WRITES) => {
                    let len = (w >> 4) as usize;
                    let words = &body[n + 2..n + 2 + len.div_ceil(4)];
                    if what == note::READS {
                        let (store, at) = placed(body[n + 1]);
                        let at = at as usize;
                        let is = self.stores.bytes(store).get(at..at + len).unwrap_or(&[]);
                        let was = words.iter().flat_map(|w| w.to_le_bytes()).take(len);
                        if !is.iter().copied().eq(was) {
                            return Err(differs(far, body[n + 1], len));
                        }
                    } else {
                        let mut row = [0; crate::dsp_bus::ROW];
                        let row = &mut row[..len];
                        for (to, w) in row.chunks_mut(4).zip(words) {
                            to.copy_from_slice(&w.to_le_bytes()[..to.len()]);
                        }
                        self.out_lays(body[n + 1], row, undo, far);
                    }
                    n += 2 + words.len();
                }
                note::PORT => {
                    undo.keeps(self);
                    let (value, write) = ((w >> 16) as u16, w & note::WRITES_IT != 0);
                    self.d.side.at = Time(t.0 + u64::from(body[n + 3]));
                    let v = self.dsp_port(body[n + 1] as u16, write.then_some(value), body[n + 2]);
                    if !write && v != value {
                        return Err(Why::Read);
                    }
                    n += 4;
                }
                note::DRAIN => {
                    self.drain();
                    *told = w >> 4;
                    *same = lines(&self.d) == *told;
                    n += 1;
                }
                note::IDLE => {
                    undo.keeps(self);
                    self.d.clkm.dsp_idle = w >> 4 != 0;
                    self.cx.fx.touch();
                    n += 1;
                }
                note::ASKS => {
                    undo.keeps(self);
                    let side = &mut self.d.side;
                    if (side.asks, side.twice) != (body[n + 1], body[n + 2]) {
                        return Err(Why::Event);
                    }
                    (side.asks, side.twice) = (0, 0);
                    n += 3;
                }
                _ => {
                    // the DSP's clock manager's registers were taken in there
                    undo.keeps(self);
                    let _ = self.d.kept[DSP_CLKM].take_any_written();
                    self.d.give_dsp_clocks(self.d.side.at);
                    n += 1;
                }
            }
        }
        Ok(())
    }

    fn out_lays(&mut self, at: u32, bytes: &[u8], undo: &mut Undo, far: &mut Option<Far>) {
        let (store, off) = placed(at);
        let to = off as usize..off as usize + bytes.len();
        if let Some(to) = self.stores.bytes_mut(store).get_mut(to) {
            undo.places.push((at, bytes.len() as u32));
            undo.bytes.extend_from_slice(to);
            to.copy_from_slice(bytes);
        }
        if let Some(Far::Line(l)) = far {
            l.lays(at, bytes);
        }
        self.stores.mark_dirty(store, off, bytes.len() as u32);
    }

    /// The DMA's part of a device phase at `now` ([`Fab::dsp_dma_moves`]), its DSP out.
    pub(crate) fn out_moves(&mut self, now: Time) -> bool {
        let asks = (self.d.side.asks, self.d.side.twice);
        if asks.0 == 0 {
            return false;
        }
        let Some(mut o) = self.out.take() else { return false };
        let at = self.d.side.at;
        let next = o.notes.phases.front().copied().filter(|h| {
            let w = &o.notes.words[h.at..];
            h.kind() == note::MOVES && h.t == now && (w[2], w[3]) == asks
        });
        (self.d.side.asks, self.d.side.twice) = (0, 0);
        let done = next.map_or(Err(Why::Event), |h| self.out_does(&mut o, h, 4));
        self.d.side.at = at;
        match done {
            Ok(_) => {
                o.notes.phases.pop_front();
                o.at.phase = Some((now, o.at.phase.map_or(0, |p| p.1) + 1));
                // served here: no bundle need stop for it
                let _ = self.cx.fx.take_touched();
            }
            Err(why) => {
                (self.d.side.asks, self.d.side.twice) = asks;
                let place = o.within(now);
                self.out_home(&mut o, place, why);
            }
        }
        self.out = Some(o);
        done.is_ok() || self.dsp_dma_moves(now)
    }

    /// The DSP comes home inside the phase at `now`, or between two, before the machine's blocks go another way.
    #[cold]
    #[inline(never)]
    pub(crate) fn out_leaves(&mut self, now: Time) {
        if !self.dsp_out {
            return;
        }
        if let Some(mut o) = self.out.take() {
            let at = if o.at.phase.is_some() {
                o.within(now)
            } else {
                o.stands(now)
            };
            self.out_home(&mut o, at, Why::Shy);
            self.out = Some(o);
        }
    }

    /// The end of a device phase at `now` for a DSP that is out ([`Fab::dsp_after_phase`]): whether it saw the phase as
    /// it was; else it is at home.
    pub(crate) fn out_after_phase(&mut self, now: Time) -> bool {
        let Some(mut o) = self.out.take() else { return false };
        let mut left = false;
        while let Some(&h) = o.notes.phases.front().filter(|h| h.t <= now) {
            if h.kind() != note::ENDS || h.t < now {
                left = true;
                break;
            }
            o.told = o.notes.words[h.at + 2];
            o.notes.phases.pop_front();
        }
        let mut same = !left && lines(&self.d) == o.told;
        if same {
            o.at.done = now;
            o.at.ran = o.ran_by(now);
            o.at.phase = None;
            o.at.voices += u32::from(core::mem::take(&mut o.at.hears));
        } else {
            let at = o.within(now);
            let why = if left { Why::Event } else { Why::Line };
            same = self.out_back(&mut o, at, why, None);
            if !same {
                self.out_home(&mut o, at, why);
            }
        }
        self.out = Some(o);
        same
    }

    /// The MPU sleeps, the DSP is out, and the node goes on to `h` ([`Fab::dsp_alone`]): the notes that need no phase
    /// carried out, the time to look at next.
    pub(crate) fn out_alone(&mut self, h: Time) -> Time {
        let now = self.cx.now;
        let Some(mut o) = self.out.take() else { return h };
        let mut home = None;
        while home.is_none() && !self.cx.fx.touched() {
            let phase = o.notes.phases.front().map_or(Time::NEVER, |g| g.t);
            let next = h.min(self.devs_due).min(phase);
            let to = next.min(o.front.0);
            let last = Time(to.0 / BEAT * BEAT);
            let (mut waits, mut back) = (false, false);
            while let Some(&g) = o.notes.run.front() {
                let own = g.kind() == note::OWN;
                let due = g.due(o.met);
                if if due == g.asked { due >= to } else { due > last } {
                    break;
                }
                if g.what & note::MOVED != 0 {
                    waits = true;
                    break;
                }
                let (from, ran) = if own {
                    (Time(g.t.0 - 1), g.t)
                } else {
                    (g.t, Time(g.t.0 + 1))
                };
                let other = match self.out_does(&mut o, g, 0) {
                    Err(why) => Some((o.before(due, from.max(o.at.ran)), why)),
                    Ok(same) => {
                        o.notes.run.pop_front();
                        o.at.ran = o.at.ran.max(ran);
                        (!same).then(|| (o.before(due, o.at.ran), Why::Line))
                    }
                };
                if let Some((at, why)) = other {
                    back = self.out_back(&mut o, at, why, None);
                    home = other.filter(|_| !back);
                    break;
                }
            }
            if back {
                continue;
            }
            if home.is_some() || waits || o.front.0 >= next || o.halted {
                break;
            }
            // it has come to the notes' end
            let front = o.front.0;
            o.at.ran = o.at.ran.max(last);
            let to = o.limit(front);
            if to > front {
                self.out_asks(&mut o, Ask::Runs(to, Time(front.0 + 1)));
            }
            if o.front.0 == front {
                break;
            }
        }
        if let Some((at, why)) = home {
            self.out_home(&mut o, at, why);
        }
        self.out = Some(o);
        self.due = self.devs_due.min(self.dsp_due());
        if home.is_some() {
            return self.dsp_alone(h);
        }
        h.min(self.due.max(Time(now + 1)))
    }

    /// A frame of the voice bus begins at `now` with `word`, before the port hears it.
    pub(crate) fn out_voice(&mut self, now: Time, word: u16) {
        let Some(mut o) = self.out.take() else { return };
        let follows = self.d.mcsis[VOICE].follows();
        let apart = now.0.saturating_sub(o.voice.0.0);
        (o.voice, o.late) = ((now, if follows && apart <= FRAMES { apart } else { 0 }), 0);
        if self.dsp_out {
            let past = match &o.far {
                Some(Far::Line(l)) => l.told() > now,
                _ => o.front.0 > now,
            };
            if past || o.halted {
                let at = o.stands(now);
                self.out_home(&mut o, at, Why::Voice);
            } else {
                let to = o.limit(now);
                o.at.hears = true;
                self.out_asks(&mut o, Ask::Voice(now, word, to));
            }
        }
        self.out = Some(o);
    }
}

/// The second fabric read `len` bytes at `at` that are others here.
#[cold]
fn differs(far: &mut Option<Far>, at: u32, len: usize) -> Why {
    if let Some(Far::Line(l)) = far {
        l.doubts(at, len);
    }
    Why::Read
}

/// The time in the first two of `words`.
fn time(words: &[u32]) -> Time {
    Time(u64::from(words[0]) | u64::from(words[1]) << 32)
}
