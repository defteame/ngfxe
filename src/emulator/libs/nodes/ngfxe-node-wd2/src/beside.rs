// SPDX-License-Identifier: MPL-2.0

//! The DSP on a processor core of its own (the switch [`crate::levers::TWO_CORES`], off as built, on in the apps). The
//! core runs ahead in a second node ([`crate::second`]) on copies of the blocks it reaches; this node stays the whole
//! machine. While the DSP is out, its gate is shown closed here, and what it did outside its own memory comes as records
//! (`ngfxe_subsys_lead3::ahead`). Each step that has any becomes a due of the device phase: before the phase, in the
//! DSP's place of the step, this node performs the accesses on the real blocks and the real memory, compares every value
//! read with the one the core took, and does what follows a run (the MDI's bracket, the sampling). The DSP's lines,
//! worked out here where every sampling works them out, are compared with those it was given.
//!
//! An access from which nothing follows that anyone looks at at a step's end ([`Rec::quiet`]: most are) needs no step of
//! its own. It waits, and many are performed at once, each as of its step ([`Fab::beside_flush`]): before a device phase
//! that acts, before the MCU's access to a block or memory the DSP reaches, before a save. That is as good as in its
//! step where nobody else moved what it reads, and of that this node keeps count: a word of the API RAM the MCU wrote
//! ([`Written`]) makes the DSP's next read of it one that needs its step, and a block the MCU wrote is copied to the
//! second node again at the step's end.
//!
//! So up to the first difference the core has run as it runs by turns: it is given the same values and the same lines
//! at the same places. At a difference this node keeps what is right, the second node goes back to it and on from the
//! true value. A wrong guess costs time only.
//!
//! What the second node cannot carry (a hold, the DSP's clock, a port of a block that is not with it, a read of the
//! flash, a save) brings the DSP home at a step's top ([`Wd2Node::beside_home`]), and it runs here by turns until it
//! goes out again. So does the MCU's access to the window onto the DSP's large RAM, before it acts
//! ([`Fab::beside_meets`]).
//!
//! The microphone's sound goes with the DSP. A live one's comes from the host while the DSP is out: the second node is
//! told each push ([`Wd2Node::beside_hears`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_desc::DspWindow;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, NodeBuildOptions, Spawner};
use ngfxe_emu_core::line::{Lines, NearLine};
use ngfxe_emu_core::{GateReasons, IrqInputs, Origin, PowerMode, Time};
use ngfxe_part_audio::{MIC_RATE, Mic};
use ngfxe_subsys_lead3::agent::AgentSave;
use ngfxe_subsys_lead3::ahead::{self, Kind, Pace, Place, Rec, Second};
use ngfxe_subsys_lead3::instance::RINGS_READY;
use ngfxe_subsys_lead3::line::Lined;
use ngfxe_subsys_lead3::peer;

use crate::config::Wd2Options;
use crate::dsp_views::{LARGE_RAM_BYTES, MCU_RAM_WINDOW, MCU_WINDOW_AT, SDRAM_WINDOW_AT, SDRAM_WINDOW_BYTES};
use crate::dsp_xlat::blocks_in;
use crate::fabric::{Fab, ticks};
use crate::node::Wd2Node;
use crate::room::{PLACES, Room};
use crate::second::{Body, Ears, Start, Truth, Twin, goes_along, is_dma, mcu_alone, seen_at};
use crate::wire::{Make, Wire};

/// How far the second node runs ahead, in steps: 40 codec frames. Further ahead the machine's node waits for it less;
/// what a set-back throws away grows with it only where the DSP has run that far.
pub(crate) const LEAD: u64 = 130_000;
/// Steps between its kept points: 4 codec frames.
pub(crate) const EVERY: u64 = 13_000;
/// The first pause at home after a reason that may come again, in steps.
const PAUSE: u64 = 4_096;
/// The longest.
const PAUSE_MAX: u64 = 1 << 20;
/// Steps between two looks whether the DSP works at home, half a millisecond of the phone's time; and it does where its
/// instructions are one part in so many of them. In a call it runs 1.2 a step, ringing 1.0, idle 0.02 \[I: counted in
/// the 7610's scenes\].
const LOOK: u64 = 13_000;
const WORKS: u64 = 4;
/// The steps in which a core that ran fewer than so many instructions has nothing to do, ten milliseconds of the phone's
/// time \[I: as the look's\].
pub(crate) const IDLE: (u64, u64) = (260_000, 16_250);

/// Steps until it is asked again whether the second node is made, or a processor core is there to be lent.
const ASK: u64 = 26_000;
/// The most quiet records that wait: a part of what the second node's ring holds.
const WAITING: u64 = 4_096;

/// DSPPLL's facts the DSP's clock follows.
type PllMarks = (bool, u16, Option<(u64, u64, u32)>);

/// Set-backs where nothing differs, and homes nothing asks for: what they put back must be what was there. For the
/// tests.
#[derive(Copy, Clone, Debug, Default)]
struct Force {
    /// At every so many places a set-back may go to; 0: none.
    every: u64,
    /// At one place in 64, chosen by this seed; 0: none.
    random: u64,
    /// Home at every so many steps' ends; 0: never.
    home: u64,
    /// At home for so many steps more each time, whatever there is to do; 0: none. What the counts must show.
    park: u64,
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

/// Why it came home, for [`TwoCoresStats::homes`]; the second node's own reasons are between `Settle` and `Input`
/// (`crate::second::Why`).
#[derive(Copy, Clone)]
enum For {
    Settle = 0,
    Input = 5,
    Window = 6,
    Stop = 7,
    Idle = 8,
    Still = 9,
    Busy = 10,
}

/// What the DSP on a core of its own did ([`crate::levers::TWO_CORES`]), for the report.
#[derive(Copy, Clone, Debug, Default)]
pub struct TwoCoresStats {
    /// Times it went out.
    pub outs: u64,
    /// Times it came home: asked for (a save, a switch), then the second node's own reasons (code it does not hold, a
    /// read of the flash, a port it does not hold, an access refused), an input of the machine's, the MCU at its large
    /// RAM, a stop, nothing for it to do, neither side moving, a computer with no core to spare.
    pub homes: [u64; 11],
    /// Set-backs: a value read of a port, of the API RAM, of the SDRAM, lines given, lines that never came; then forced:
    /// after a read, at a step's top, after the run in a step; then a frame heard otherwise, the power chip's converters
    /// switched, a block the MCU wrote, another sound at the microphone.
    pub backs: [u64; 12],
    /// Steps of the machine's that were the DSP's too: its accesses there performed in their step.
    pub slots: u64,
    /// The accesses performed, late ones among them.
    pub accesses: u64,
    /// Times the second node was told what a live microphone has queued while the DSP was out.
    pub ears: u64,
    /// Those that needed their step: ports read, ports written, source words read and masks written, the MDI's cursors
    /// written, the API RAM read where the MCU wrote, the SDRAM read, the SDRAM written.
    pub eager: [u64; 7],
    /// Times accesses that had waited were performed together.
    pub batches: u64,
    /// Accesses performed late whose value or effect was not the one the DSP had: none, or the rule is wrong.
    pub late: u64,
    /// Steps it was out.
    pub steps_out: u64,
    /// Instructions of its there, and at home, by the core's own count.
    pub insns: [u64; 2],
    /// Steps at home between two device phases that both found its core in its own `IDLE`, and that both found it held.
    pub shut: [u64; 2],
    /// Blocks the phone had kept from earlier sessions that its translator out there was told of, and those made out there
    /// that came home, for the phone to keep.
    pub blocks: [u64; 2],
    /// The most places its translator out there had taken at once, and the times it began anew for them, as it last came
    /// home.
    pub places: [u64; 2],
}

/// The second node, by turns on the machine's own thread or on one of its own.
type Peer = peer::Peer<Twin>;

/// The DSP's core as it comes home, and the pages of its memory that changed while it was out.
struct Came {
    agent: AgentSave,
    pages: Vec<(usize, u32)>,
    blocks: Vec<u8>,
}

/// What the second node is built of.
pub(crate) type MadeOf = (ResolvedNode, NodeBuildOptions, Wd2Options);

/// The API RAM's words the MCU wrote and the DSP has not been seen to take, and up to which record the DSP read each.
struct Written {
    /// The API RAM's place on both sides.
    api: DspWindow,
    words: Vec<u64>,
    any: bool,
    read: Vec<u64>,
}

impl Written {
    fn new(api: DspWindow) -> Written {
        let n = api.bytes as usize / 2;
        Written {
            api,
            words: alloc::vec![0; n.div_ceil(64)],
            any: false,
            read: alloc::vec![0; n],
        }
    }

    /// The word's number of the DSP's data word `word`.
    #[inline]
    fn of(&self, word: u32) -> usize {
        (word.wrapping_sub(self.api.dsp.unwrap_or(0) / 2)) as usize
    }

    #[inline]
    fn has(&self, k: usize) -> bool {
        self.any && self.words.get(k / 64).is_some_and(|w| w >> (k % 64) & 1 != 0)
    }

    fn set(&mut self, k: usize) {
        if let Some(w) = self.words.get_mut(k / 64) {
            *w |= 1 << (k % 64);
            self.any = true;
        }
    }

    #[inline]
    fn take(&mut self, k: usize) {
        if self.any
            && let Some(w) = self.words.get_mut(k / 64)
        {
            *w &= !(1 << (k % 64));
        }
    }

    /// The second node has the API RAM as it is.
    fn clear(&mut self) {
        if self.any {
            self.words.fill(0);
            self.any = false;
        }
    }
}

/// Accesses to one place that came out otherwise late.
struct Late {
    n: u64,
    first: Rec,
    at: u64,
    value: u64,
    loud: Option<Loud>,
}

/// What made a port's access no quiet one, for the report: its marks moved, a line's words lowered, its due and the
/// quiet window's end, something left pending.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Loud {
    pub(crate) moved: bool,
    pub(crate) due: u64,
    pub(crate) until: u64,
    pub(crate) pending: bool,
}

/// The machine's node's side.
pub(crate) struct Beside {
    peer: Option<Peer>,
    /// The host's way to lend a thread for the second node.
    pub(crate) core: Option<Spawner>,
    /// The host's way to lend a line to one in memory of its own, and the line while no peer has it.
    pub(crate) lender: Option<Lines>,
    line: Option<Box<dyn NearLine>>,
    /// The second node runs by turns on the machine's own thread; it stays out on a host with no core to spare (the
    /// tests').
    turns: bool,
    stay: bool,
    /// What came home with the DSP's memory and its core still has to take ([`Wd2Node::beside_in`]).
    came: Option<Came>,
    /// The second node's translator has not been told yet of the blocks the phone kept ([`Wd2Node::second_list`]).
    untold: bool,
    made_of: MadeOf,
    on: bool,
    /// The next record.
    n: u64,
    /// The records looked at for one that needs its step, and the first of those, with its step.
    seen: u64,
    asks: Option<(u64, u64)>,
    written: Written,
    /// The MCU wrote a block that is with the DSP: the second node takes them all again at the step's end.
    moved: bool,
    /// The frame the receiver heard last, and the power chip's converters, as the second node has them.
    air: Option<u64>,
    audio: u16,
    /// The samples of the microphone's sound there: the host gives one once, whenever it has it.
    mic: usize,
    /// ... and it is another now, or a live one's next samples are: the next set-back takes it along.
    hears: bool,
    /// ... which is not looked at, and of a live one's nothing is told: a fault, for the tests to see.
    deaf: bool,
    /// The DSP stays home ([`Wd2Node::beside_stays`]).
    whole: bool,
    /// The lines the DSP has, by the records taken.
    lines: IrqInputs,
    /// The sampling in progress follows the DSP's place in the step.
    after: bool,
    pll: PllMarks,
    /// The step and the DSP's instructions at the last look whether it works ([`Wd2Node::beside_works`]); `None` where
    /// what it did before says nothing.
    look: Option<(u64, u64)>,
    /// The step the device phase must come to for the DSP.
    due: u64,
    rest: u64,
    pause: u64,
    since: u64,
    /// Its core's instructions counted so far ([`TwoCoresStats::insns`]); `None`: counted from the next phase on.
    did: Option<u64>,
    /// At home, the step of the last device phase that left its core shut and the reason's place in [`TwoCoresStats::shut`].
    shut: Option<(u64, usize)>,
    lead: u64,
    every: u64,
    /// The places the second node's translator may take ([`crate::room`]).
    places: u32,
    /// It goes out wherever it can and stays there, idle or not (a test's).
    idle: bool,
    force: Force,
    count: TwoCoresStats,
    /// The accesses that came out otherwise late, by their kind and place: how many, the first, the step that was
    /// performed at, the value there and what was no longer quiet.
    late: Vec<Late>,
    pub(crate) loud: Option<Loud>,
}

impl Beside {
    /// A frame of its own: it is large, and [`crate::Wd2Builder::build`]'s is large already.
    #[inline(never)]
    pub(crate) fn boxed(
        (node, machine, knobs): (&ResolvedNode, &NodeBuildOptions, &Wd2Options),
        accel: &Accel,
    ) -> Box<Beside> {
        Box::new(Beside {
            peer: None,
            core: accel.core.clone(),
            lender: accel.line.clone(),
            line: None,
            turns: false,
            stay: false,
            came: None,
            untold: false,
            made_of: (
                *node,
                NodeBuildOptions {
                    trace: None,
                    ..*machine
                },
                quiet_knobs(knobs),
            ),
            on: false,
            n: 0,
            seen: 0,
            asks: None,
            written: Written::new(crate::builder::api_ram(node).unwrap_or(DspWindow {
                dsp: None,
                mcu: 0,
                bytes: 0,
            })),
            moved: false,
            air: None,
            audio: 0,
            mic: 0,
            hears: false,
            deaf: false,
            whole: false,
            lines: IrqInputs::NONE,
            after: false,
            pll: (false, 0, None),
            look: None,
            due: u64::MAX,
            rest: 0,
            pause: PAUSE,
            since: 0,
            did: None,
            shut: None,
            lead: LEAD,
            every: EVERY,
            places: PLACES,
            idle: false,
            force: Force::default(),
            count: TwoCoresStats::default(),
            late: Vec::new(),
            loud: None,
        })
    }

    /// The board's id.
    pub(crate) fn board(&self) -> &'static str {
        self.made_of.0.board.id
    }

    /// The second node goes; a line stays for the next.
    fn end_peer(&mut self) {
        if let Some(Peer::Line(mut p)) = self.peer.take() {
            self.line = p.end();
        }
    }

    /// Whether there is a processor core for a second node, or it runs by turns.
    fn has_core(&mut self) -> bool {
        if !self.turns && self.line.is_none() {
            self.line = self.lender.as_ref().and_then(Lines::lend);
        }
        self.turns || self.line.is_some() || self.core.is_some()
    }

    /// The report's line, with its counts `c` ([`Wd2Node::two_cores_stats`]).
    fn report(&self, c: &TwoCoresStats) -> String {
        let w = self.peer.as_ref().map(Peer::report).unwrap_or_default();
        let late: String = self
            .late
            .iter()
            .map(|l| {
                let r = l.first;
                let loud = l.loud.map(|q| {
                    let (moved, pending) = (
                        if q.moved { ", marks moved" } else { "" },
                        if q.pending { ", pending" } else { "" },
                    );
                    format!(", no quiet one: due {}, quiet to {}{moved}{pending}", q.due, q.until)
                });
                format!(
                    "\n  late {} at {:#X}: {}, first of step {} done at {}, pc {:#X}, {:#X} for {:#X}{}",
                    match r.kind {
                        Kind::PortRead => "read of port",
                        Kind::PortWrite => "write to port",
                        Kind::Read => "read",
                        _ => "write",
                    },
                    r.at,
                    l.n,
                    r.step,
                    l.at,
                    r.pc,
                    l.value,
                    r.value,
                    loud.unwrap_or_default()
                )
            })
            .collect();
        format!(
            "two-cores out {} time(s), {} steps; instructions there {}, at home {}; at home asleep {}, held {}; {} slots, \
             {} accesses, {} batches, late {}, live sound {}; in their step: port {} {} \
             pending {} cursor {} api {} sdram {} {}; homes: asked {} fetch {} flash {} port {} access {} input {} window \
             {} stop {} idle {} still {} busy {}; backs: port {} api {} sdram {} line {} no line {}, forced: read {} top {} tail {}, air {} \
             audio {} block {} microphone {}; its translator {} place(s) at most, anew {} time(s), told of {} block(s), {} made there came home; {w}{late}",
            c.outs,
            c.steps_out,
            c.insns[0],
            c.insns[1],
            c.shut[0],
            c.shut[1],
            c.slots,
            c.accesses,
            c.batches,
            c.late,
            c.ears,
            c.eager[0],
            c.eager[1],
            c.eager[2],
            c.eager[3],
            c.eager[4],
            c.eager[5],
            c.eager[6],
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
            c.backs[0],
            c.backs[1],
            c.backs[2],
            c.backs[3],
            c.backs[4],
            c.backs[5],
            c.backs[6],
            c.backs[7],
            c.backs[8],
            c.backs[9],
            c.backs[10],
            c.backs[11],
            c.places[0],
            c.places[1],
            c.blocks[0],
            c.blocks[1]
        )
    }

    /// Waits until every step below `step` is done there.
    fn wait(&mut self, now: u64, step: u64) {
        let (n, lead) = (self.n, self.lead);
        if let Some(p) = self.peer.as_mut() {
            p.wait(n, now.saturating_sub(1), step, lead);
        }
    }

    /// Where the split does not pay on this host: the steps the DSP stays home ([`ngfxe_subsys_lead3::gain`]).
    fn lost(&mut self, now: u64) -> Option<u64> {
        if self.stay {
            return None;
        }
        self.peer.as_mut()?.lost(now)
    }

    fn next(&self) -> Option<Rec> {
        self.peer.as_ref()?.get(self.n)
    }

    /// The step of the first record from the next on that needs its step, among those made.
    #[inline(never)]
    fn asks(&mut self) -> Option<u64> {
        if self.asks.is_some_and(|(i, _)| i < self.n) {
            self.asks = None;
        }
        self.seen = self.seen.max(self.n);
        while self.asks.is_none() {
            let r = self.peer.as_ref()?.get(self.seen)?;
            if r.kind == Kind::Read && r.quiet {
                let k = self.written.of(r.at);
                if self.written.has(k) {
                    self.asks = Some((self.seen, r.step));
                } else if let Some(at) = self.written.read.get_mut(k) {
                    *at = self.seen + 1;
                }
            } else if !r.quiet || self.seen >= self.n + WAITING {
                self.asks = Some((self.seen, r.step));
            }
            self.seen += 1;
        }
        self.asks.map(|(_, step)| step)
    }

    /// The MCU's store to `bytes` bytes at byte `off` of the API RAM; whether a read that waits needs its step now.
    fn wrote(&mut self, off: u32, bytes: u32) -> bool {
        let mut again = false;
        for k in off / 2..(off + bytes).div_ceil(2) {
            let k = k as usize;
            self.written.set(k);
            if self.written.read.get(k).is_some_and(|&i| i > self.n) {
                // a read of it waits among the records looked at
                self.seen = self.n;
                self.asks = None;
                self.due = 0;
                again = true;
            }
        }
        again
    }

    /// The second node goes on from the machine's blocks as they are, after record `n`.
    fn level(&mut self) {
        self.written.clear();
        self.seen = self.n;
        self.asks = None;
        self.moved = false;
    }

    /// The step whose phase the next record needs.
    fn due_of(&mut self, out: bool, now: u64) -> u64 {
        if !out {
            // every phase looks whether it may go: none is asked for
            return u64::MAX;
        }
        // the front first: a record made since is of a step at or past it
        let front = self.peer.as_ref().and_then(Peer::front);
        let due = match (front, self.asks()) {
            (None, _) => now + 1,
            (_, Some(step)) => step + 1,
            (Some(f), None) => f + 1,
        };
        // the second node runs so far ahead of what it is told
        due.min(now + 1 + self.lead / 4)
    }
}

impl Beside {
    /// Record `r`, which needed its step, into its count.
    fn count_eager(&mut self, r: &Rec) {
        let sdram = crate::dsp_views::in_sdram(ngfxe_emu_bus::words::byte_of(r.at));
        let k = match r.kind {
            Kind::PortRead => 0,
            Kind::PortWrite => 1,
            Kind::Read if sdram => 5,
            Kind::Write if sdram => 6,
            Kind::Read if !self.written.has(self.written.of(r.at)) => return,
            Kind::Read => 4,
            _ => 3,
        };
        self.count.eager[k] += 1;
    }
}

/// `knobs` for the second node: nothing printed, no part of the phone's that only the machine's node needs.
pub(crate) fn quiet_knobs(knobs: &Wd2Options) -> Wd2Options {
    let mut k = Wd2Options {
        dsp_log: false,
        landmarks: None,
        mic: None,
        mic_sample: false,
        camera: None,
        xlat_profile: None,
        ..knobs.clone()
    };
    k.run.quiet = true;
    k
}

fn pll_marks(f: &Fab) -> PllMarks {
    let p = &f.d.dsppll;
    (
        p.locked,
        p.pllcr,
        p.lle.as_deref().map(|l| (l.rate_num, l.rate_den, l.ref_hz)),
    )
}

/// Whether `bytes` bytes at `pa` meet the window onto the DSP's large RAM in the MCU's space.
#[inline(always)]
const fn in_window(pa: u32, bytes: u32) -> bool {
    pa.wrapping_sub(MCU_RAM_WINDOW) < LARGE_RAM_BYTES - MCU_WINDOW_AT || MCU_RAM_WINDOW.wrapping_sub(pa) < bytes
}

impl Fab {
    /// The quiet window's end by the blocks alone, without the DSP's due.
    fn window(&self) -> u64 {
        if self.quiet_until == self.cut.0 {
            self.cut.1
        } else {
            self.quiet_until
        }
    }

    /// The blocks are due at `due`, which may be sooner than they were: the quiet window ends there at the latest.
    pub(crate) fn window_ends_by(&mut self, due: u64) {
        let own = self.window().min(due);
        self.cut.1 = own;
        self.quiet_until = self.quiet_until.min(own);
    }

    /// Whether the MCU's plain access at `pa` has to take the full path, for the DSP is out ([`Fab::meets_window`]).
    #[inline(always)]
    pub(crate) fn window_away(&self, pa: u32) -> bool {
        self.away && in_window(pa, 1)
    }

    /// Before the MCU's access through the bus to `bytes` bytes at `pa`, a `write` or a read, while the DSP is out. Its
    /// part of this step is still to come, so the access finds what it did in the steps before, as by turns. Where it
    /// meets the DSP's large RAM the DSP comes home first, for its memory is as it was when it left; before a block or
    /// memory the DSP reaches, what waited is performed.
    #[inline(never)]
    pub(crate) fn beside_meets(&mut self, pa: u32, bytes: u32, write: bool) {
        let now = self.cx.now;
        if in_window(pa, bytes) {
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
            return;
        }
        let Some(api) = self.beside.as_deref().map(|b| b.written.api) else {
            return;
        };
        let off = pa.wrapping_sub(api.mcu);
        if off < api.bytes {
            self.beside_flush(now);
            if write && self.beside.as_deref_mut().is_some_and(|b| b.wrote(off, bytes)) {
                self.cx.fx.touch();
            }
            return;
        }
        let Some(r) = self.dsp.as_deref().map(|d| d.rhea) else {
            return;
        };
        let at = pa.wrapping_sub(r.mcu_base);
        if at >= r.ports * u32::from(r.scale) {
            return;
        }
        let Some((dev, off)) = self.dsp_io(at) else { return };
        if is_dma(dev) {
            // a transfer started from here moves words of the memory the DSP is out with
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
        } else if goes_along(dev, off) {
            self.beside_flush(now);
            if write
                && !mcu_alone(dev, off)
                && let Some(b) = self.beside.as_deref_mut()
            {
                b.moved = true;
            }
        }
    }

    /// Before a DMA channel moves `n` elements from or to `at` on, `step` bytes apart in the MCU's space, while the DSP is
    /// out: home first where one meets its large RAM or the API RAM. The SDRAM's words are each read in their step.
    pub(crate) fn beside_dma(&mut self, at: u32, step: u32, n: u64) {
        let Some(api) = self.beside.as_deref().filter(|_| self.away).map(|b| b.written.api) else {
            return;
        };
        let last = at.wrapping_add(step.wrapping_mul(n.saturating_sub(1) as u32));
        let (lo, hi) = (at.min(last), at.max(last).saturating_add(4));
        if in_window(lo, hi - lo) || (lo < api.mcu + api.bytes && api.mcu < hi) {
            let now = self.cx.now;
            self.beside_memory(now, For::Window as usize);
            self.cx.fx.touch();
        }
    }

    /// Performs the DSP's accesses below step `step`, all of which could wait, each as of its step.
    #[inline(never)]
    pub(crate) fn beside_flush(&mut self, step: u64) {
        let now = self.cx.now;
        let Some(b) = self.beside.as_deref_mut() else { return };
        b.wait(now, step);
        if b.next().is_none_or(|r| r.step >= step) {
            return;
        }
        b.count.batches += 1;
        while let Some(r) = self
            .beside
            .as_deref()
            .and_then(Beside::next)
            .filter(|r| r.step < step && r.quiet)
        {
            self.cx.now = r.step;
            if let Some(b) = self.beside.as_deref_mut() {
                b.loud = None;
            }
            self.beside_perform(&r, Some(now));
        }
        self.cx.now = now;
    }

    /// Performs the access of record `r`, the next, on the machine's blocks at the context's time, `waited` until that step
    /// where it was quiet and its own is past; where the value it reads is another than the DSP's, the DSP is set back to it.
    fn beside_perform(&mut self, r: &Rec, until: Option<u64>) {
        let waited = until.is_some();
        let touched = self.cx.fx.touched();
        let clean = self.nothing_pending();
        let v = u64::from(self.beside_access(r));
        let write = matches!(r.kind, Kind::PortWrite | Kind::Write);
        if waited && r.kind == Kind::Write && !touched {
            // a word of the API RAM no one looks at
            let _ = self.cx.fx.take_touched();
        }
        let differs = !write && v != r.value;
        let moved = self.cx.fx.touched() != touched;
        let Some(b) = self.beside.as_deref_mut() else { return };
        // while something of the MCU's step still waits no access shows itself quiet: only what this one did counts then
        let own = clean || b.loud.is_none_or(|q| q.moved || q.due < q.until);
        let late = waited && (differs || moved && own);
        b.n += 1;
        b.count.accesses += 1;
        if let Some(at) = until.filter(|_| late) {
            b.count.late += 1;
            let known = b.late.iter().position(|l| (l.first.kind, l.first.at) == (r.kind, r.at));
            if let Some(l) = known.and_then(|k| b.late.get_mut(k)) {
                l.n += 1;
            } else if b.late.len() < 64 {
                b.late.push(Late {
                    n: 1,
                    first: *r,
                    at,
                    value: v,
                    loud: b.loud,
                });
            }
        }
        let sdram = crate::dsp_views::in_sdram(ngfxe_emu_bus::words::byte_of(r.at));
        let api = matches!(r.kind, Kind::Read | Kind::Write) && !sdram;
        if api {
            // both have it now
            let k = b.written.of(r.at);
            b.written.take(k);
        }
        // one that waited is the DSP's own business, or the rule is wrong: nothing here says what the blocks were at its
        // step, so the DSP keeps the value it had
        let forced = !waited && !write && b.force.here();
        if !waited && (differs || forced) {
            let why = match r.kind {
                _ if !differs => 5,
                Kind::PortRead => 0,
                _ if sdram => 2,
                _ => 1,
            };
            let truth = self.truth((r.kind == Kind::Read).then_some(r.at));
            self.beside_put_back(1, Some(Rec { value: v, ..*r }), Place::Access, why, truth);
        }
    }

    /// Sets the second node back to the records taken, the last `less` replaced by `last`, to go on at `place` with
    /// `truth`.
    fn beside_put_back(&mut self, less: u64, last: Option<Rec>, place: Place, why: usize, truth: Option<Box<Truth>>) {
        let step = self.cx.now;
        let Some(b) = self.beside.as_deref_mut() else {
            return;
        };
        b.count.backs[why] += 1;
        if less == 0
            && let Some(r) = b.next()
        {
            assert!(
                r.step >= step,
                "record {} left behind at step {step}, to {place:?} for {why}, due {}, asks {:?}: {r:?}",
                b.n,
                b.due,
                b.asks
            );
        }
        if let (Some(p), Some(t)) = (b.peer.as_mut(), truth) {
            p.back(b.n - less, last, place, step, t);
        }
        b.level();
    }

    /// The DSP out no more, its memory as at the top of step `step`, the records taken behind it. Its core follows before
    /// the node looks at it again ([`Wd2Node::beside_in`]).
    #[cold]
    #[inline(never)]
    fn beside_memory(&mut self, step: u64, why: usize) {
        self.beside_flush(step);
        let Some(mut b) = self.beside.take() else { return };
        self.away = false;
        b.count.homes[why] += 1;
        b.count.steps_out += step.saturating_sub(b.since);
        // a save asks nothing of the DSP, and one with nothing to do is out again when it works; the rest may come again
        // at once
        if why == For::Settle as usize || why == For::Idle as usize {
            b.rest = step + 1;
        } else {
            if step.saturating_sub(b.since) > 16 * b.pause {
                b.pause = PAUSE;
            } else {
                b.pause = (2 * b.pause).min(PAUSE_MAX);
            }
            b.rest = step + b.pause;
        }
        b.rest = b.rest.max(step + b.force.park);
        if why == For::Idle as usize {
            b.look = None;
        }
        let n = b.n;
        if let Some(p) = b.peer.as_mut() {
            let h: Body = p.home(self, n, step);
            let pages = self.second_memory(&h);
            b.count.places = [h.taken.most, h.taken.anew].map(u64::from);
            b.count.blocks[1] += blocks_in(&h.blocks);
            b.came = Some(Came {
                agent: h.agent,
                pages,
                blocks: h.blocks,
            });
        }
        self.beside = Some(b);
    }

    /// Takes the DSP's due out of the quiet window.
    fn uncut(&mut self) {
        self.quiet_until = self.window();
        self.cut = (u64::MAX, u64::MAX);
    }
}

impl Wd2Node {
    /// What the DSP on a core of its own did, for the report: nothing where it never went out.
    #[must_use]
    pub fn two_cores_lines(&self) -> Vec<String> {
        let Some(b) = self.fab.beside.as_deref().filter(|b| b.count.outs != 0) else {
            return Vec::new();
        };
        alloc::vec![b.report(&self.two_cores_stats())]
    }

    /// What the DSP on a core of its own did so far.
    #[must_use]
    pub fn two_cores_stats(&self) -> TwoCoresStats {
        let Some(b) = self.fab.beside.as_deref() else {
            return TwoCoresStats::default();
        };
        let mut c = b.count;
        if self.fab.away {
            c.steps_out += self.fab.cx.now.saturating_sub(b.since);
        } else if let (Some(from), Some(a)) = (b.did, self.dsp.lead3()) {
            c.insns[1] += a.agent.core().instret().saturating_sub(from);
        }
        if let Some((from, k)) = b.shut.filter(|s| self.beside_shut() == Some(s.1)) {
            c.shut[k] += self.fab.cx.now.saturating_sub(from);
        }
        c
    }

    /// The host lends the DSP `lines` to a core with memory of its own, as `Accel`'s at the build. False in a node whose DSP
    /// has no core of its own.
    pub fn lend_line(&mut self, lines: Lines) -> bool {
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return false;
        };
        b.lender = Some(lines);
        true
    }

    /// The DSP's due put into the quiet window's end.
    fn beside_cut(&mut self) {
        let (own, now, out) = (self.fab.window(), self.fab.cx.now, self.fab.away);
        let due = match self.fab.beside.as_deref_mut() {
            Some(b) => {
                b.due = b.due_of(out, now);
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

    /// The device phase at the context's time, the DSP's place in the step before it.
    pub(crate) fn beside_phase(&mut self) {
        let Some(b) = self.fab.beside.as_deref().filter(|b| b.on || self.fab.away) else {
            self.fab.device_phase(false);
            return;
        };
        let (due, out) = (b.due, self.fab.away);
        let moved = b.moved;
        self.fab.uncut();
        let now = self.fab.cx.now;
        let shut = self.beside_shut();
        if let Some(b) = self.fab.beside.as_deref_mut()
            && let Some((from, k)) = b.shut.take().filter(|s| shut == Some(s.1))
        {
            b.count.shut[k] += now.saturating_sub(from);
        }
        if out && (now >= due || moved) {
            self.beside_slot(now);
            // a sampling in there put its due in again; the phase works the window's end out by the blocks alone
            self.fab.uncut();
        }
        if self.fab.away && (now >= self.fab.quiet_until || self.fab.cx.fx.touched()) {
            self.fab.beside_flush(now);
        }
        self.fab.device_phase(false);
        self.beside_in();
        if self.fab.away {
            self.beside_blocks(now);
        }
        if self.fab.away && self.fab.beside.as_deref_mut().is_some_and(|b| b.force.home()) {
            let now = self.fab.cx.now;
            self.beside_home_at(now, For::Settle as usize);
        }
        let now = self.fab.cx.now;
        if self.fab.away
            && let Some(rest) = self.fab.beside.as_deref_mut().and_then(|b| b.lost(now))
        {
            self.beside_home_at(now, For::Busy as usize);
            if let Some(b) = self.fab.beside.as_deref_mut() {
                b.rest = now + rest;
            }
        }
        if self.fab.beside.as_deref().is_some_and(|b| b.did.is_none()) {
            self.beside_did(false);
        }
        if !self.fab.away && self.beside_works() && self.beside_may_go() {
            // its lines at this step's top first
            self.dsp.sample(&self.fab);
            self.dsp.follow(&mut self.agents[1], Time(ticks(self.fab.cx.now)));
            if self.beside_may_go() && self.beside_made() {
                self.beside_go();
            }
        }
        if !self.fab.away {
            let (now, shut) = (self.fab.cx.now, self.beside_shut());
            if let Some(b) = self.fab.beside.as_deref_mut() {
                b.shut = shut.map(|k| (now, k));
            }
        }
        self.beside_cut();
    }

    /// Why its core does not run, as its place in [`TwoCoresStats::shut`]: `None` where it does.
    fn beside_shut(&self) -> Option<usize> {
        let gate = self.dsp.lead3()?.agent.gate();
        (!gate.is_open()).then_some(usize::from(gate != GateReasons::IDLE))
    }

    /// Whether the DSP can run on a core of its own as the machine's blocks are: with power, its rings on, not held, no
    /// reset of the chip asked.
    fn beside_fits(&self) -> bool {
        let d = &self.fab.d;
        d.uem.power_state() == PowerMode::On
            && !d.chip_reset.asked
            && d.ctsi.system_select() & RINGS_READY != 0
            && !d.dsp_hold.held()
    }

    /// Whether the DSP has work enough to go out for, at home: by its instructions over the last [`LOOK`] steps.
    fn beside_works(&mut self) -> bool {
        let Some(done) = self.dsp.lead3().map(|a| a.agent.core().instret()) else {
            return false;
        };
        let now = self.fab.cx.now;
        let Some(b) = self.fab.beside.as_deref_mut() else {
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
        done.saturating_sub(from).saturating_mul(WORKS) >= steps
    }

    /// Whether the DSP may go out now, at a step's top. Its own DMA is the machine's node's (`crate::dma`), which moves
    /// words of the memory it goes out with: a port of the DMA's brings it home, and there it stays while a transfer runs.
    fn beside_may_go(&self) -> bool {
        let f = &*self.fab;
        let (Some(b), Some(a), Some(d)) = (f.beside.as_deref(), self.dsp.lead3(), f.dsp.as_deref()) else {
            return false;
        };
        let gate = a.agent.gate();
        b.on && !b.whole
            && f.cx.now >= b.rest
            && !f.lead.busy
            && self.beside_fits()
            && f.d.lle.as_deref().is_some_and(|l| l.dma.due() == u64::MAX)
            && (gate.is_open() || gate == GateReasons::IDLE)
            && f.d.dsppll.locked
            && !f.cx.fx.tracing()
            && d.steps.is_none()
            && d.reg_log.is_none()
            && !d.code_owed()
            && a.observer.is_none()
            && !a.agent.core().stalled()
            && f.stop.is_none()
            && f.tap.as_deref().is_none_or(|t| t.file.is_none())
    }

    /// The second node of `made_of`, just built, with `net` for its network; `None` where none can be.
    pub(crate) fn twin(
        (node, machine, knobs): &MadeOf,
        net: Box<dyn ngfxe_bts::Network>,
        levers: crate::levers::Levers,
        (xlat, spawn, places): (bool, Option<Spawner>, u32),
        pace: Pace,
    ) -> Option<Second<Twin>> {
        let mut twin = crate::Wd2Builder::second(node, machine, knobs, net).ok()?;
        twin.fab.beside = None;
        twin.fab.second = Some(Box::default());
        twin.spawn = spawn;
        twin.fab.levers = levers;
        twin.room = Room::new(places);
        if xlat {
            let _ = twin.set_dsp_xlat(true);
        }
        Some(Second::new(Box::new(Twin(twin)), pace))
    }

    /// The second node, made on the core it is to run on, or by turns.
    fn beside_peer(&self, b: &mut Beside) -> Option<Peer> {
        let xlat = self.dsp.lead3().is_some_and(|a| a.xlat.is_some());
        let pace = Pace {
            every: b.every,
            idle: if b.idle { None } else { Some(IDLE) },
        };
        if !b.turns && b.line.is_some() {
            let made = Make {
                board: String::from(b.board()),
                xlat,
                levers: self.fab.levers,
                places: b.places,
                every: b.every,
                idle: b.idle,
                mailbox: b.made_of.2.mailbox,
                air: b.made_of.2.air,
                net: self.fab.d.net.facts()?,
            }
            .bytes();
            let mhz = crate::TIME_BASE.step_hz() / 1_000_000;
            return Some(Peer::Line(Box::new(Lined::new(
                b.line.take()?,
                Wire::new(),
                &made,
                mhz,
            ))));
        }
        let (made_of, net) = (b.made_of.clone(), self.fab.d.net.twin()?);
        let (levers, spawn, places) = (self.fab.levers, self.spawn.clone(), b.places);
        let make = move || Wd2Node::twin(&made_of, net, levers, (xlat, spawn, places), pace);
        #[cfg(not(target_arch = "wasm32"))]
        if !b.turns {
            let mhz = crate::TIME_BASE.step_hz() / 1_000_000;
            let core = b.core.as_ref()?;
            return Some(Peer::Thread(Box::new(ngfxe_subsys_lead3::link::Threaded::new(
                make, core, mhz,
            ))));
        }
        Some(Peer::Turns(Box::new(make()?)))
    }

    /// Whether the second node is there to go out to. It is made on the core it is to run on while the DSP runs on here;
    /// where it is not made yet that is asked again after a while.
    fn beside_made(&mut self) -> bool {
        let Some(mut b) = self.fab.beside.take() else {
            return false;
        };
        if b.peer.is_none() && b.has_core() {
            b.peer = self.beside_peer(&mut b);
            b.untold = true;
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

    /// Sends the DSP out at the step's top.
    fn beside_go(&mut self) {
        self.beside_did(false);
        let Some(mut b) = self.fab.beside.take() else { return };
        if let Some(p) = b.peer.as_mut() {
            p.begin();
        }
        if let Some(s) = self.beside_start(&mut b) {
            b.n = 0;
            b.level();
            b.written.read.fill(0);
            let f = &mut *self.fab;
            b.air = f.air();
            b.audio = f.d.uem.codec_control();
            b.mic = f.d.mic.samples().len();
            b.hears = false;
            b.after = false;
            b.since = f.cx.now;
            b.count.outs += 1;
            f.away = true;
            let lead = b.lead;
            if let Some(p) = b.peer.as_mut() {
                p.start(s, f.cx.now, lead);
            }
            self.agents[1].domain.gate.hold(GateReasons::IDLE);
            self.agents[1].local = Time(ticks(f.cx.now));
        }
        self.fab.beside = Some(b);
    }

    /// What the DSP starts out with at the step's top, `b`'s marks of it set.
    #[inline(never)]
    fn beside_start(&mut self, b: &mut Beside) -> Option<Box<Start>> {
        let f = &*self.fab;
        let agent = &self.dsp.lead3()?.agent;
        let mut truth = f.truth(None)?;
        truth.mic = Some(f.d.mic.clone());
        let at = SDRAM_WINDOW_AT as usize;
        truth.sdram = (
            SDRAM_WINDOW_AT,
            f.mem.stores.bytes(f.sdram_store())[at..at + SDRAM_WINDOW_BYTES as usize].to_vec(),
        );
        b.lines = agent.lines();
        b.pll = pll_marks(f);
        let blocks = if core::mem::take(&mut b.untold) {
            self.second_list()
        } else {
            Vec::new()
        };
        b.count.blocks[0] += blocks_in(&blocks);
        Some(Box::new(Start {
            body: Body {
                blocks,
                ..self.second_body()
            },
            truth,
            steps: f.cx.steps,
        }))
    }

    /// The DSP's place in the step before `now`: its accesses there performed and compared, then what follows a run.
    #[inline(never)]
    fn beside_slot(&mut self, now: u64) {
        let s = now - 1;
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
        b.wait(now, now);
        if b.asks().is_none_or(|step| step > s) && !b.moved {
            return;
        }
        self.fab.beside_flush(s);
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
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
        // lines it was given at the step's top, or a frame it heard, that never came
        if self.beside_next().is_some_and(|r| r.top()) {
            self.beside_back(None, Place::Top(s), 4);
        }
        let mut before = None;
        let mut any = false;
        loop {
            let Some(b) = self.fab.beside.as_deref_mut() else {
                return;
            };
            b.wait(now, now);
            let Some(r) = b.next().filter(|r| r.step == s) else {
                break;
            };
            match r.kind {
                Kind::Lines | Kind::Heard => break,
                Kind::Home => {
                    debug_assert!(!any, "a step taken in part");
                    let why = match r.value as u8 {
                        ahead::STOP => For::Stop as usize,
                        ahead::IDLE => For::Idle as usize,
                        ahead::STILL => For::Still as usize,
                        why => usize::from(why),
                    };
                    self.beside_home_at(s, why);
                    let end = Time(ticks(s + 1));
                    let _ = self.dsp.run_to(&mut self.fab, end, end);
                    self.refresh_agents();
                    return;
                }
                _ => {}
            }
            if !r.quiet || r.kind == Kind::Read {
                b.count_eager(&r);
            }
            if !any {
                before = self.fab.mdi_before();
                any = true;
            }
            self.fab.beside_perform(&r, None);
        }
        if any {
            if let Some(b) = self.fab.beside.as_deref_mut() {
                b.count.slots += 1;
                b.after = true;
            }
            self.fab.mdi_after(before);
            self.fab.drain();
            self.refresh_agents();
        }
        if self
            .beside_next()
            .is_some_and(|r| r.step == s && r.kind == Kind::Lines && r.after)
        {
            self.beside_back(None, Place::Tail(s), 4);
        } else if any && self.fab.away && self.fab.beside.as_deref_mut().is_some_and(|b| b.force.here()) {
            self.beside_back(None, Place::Tail(s), 7);
        }
    }

    fn beside_next(&self) -> Option<Rec> {
        self.fab.beside.as_deref().filter(|_| self.fab.away)?.next()
    }

    /// Sets the second node back to the records taken, with `last` after them, to go on at `place`.
    fn beside_back(&mut self, last: Option<Rec>, place: Place, why: usize) {
        let mut truth = self.fab.truth(None);
        let hears = self
            .fab
            .beside
            .as_deref_mut()
            .is_some_and(|b| core::mem::take(&mut b.hears));
        if let Some(t) = truth.as_deref_mut().filter(|_| hears) {
            t.mic = Some(self.fab.d.mic.clone());
        }
        let more = u64::from(last.is_some());
        self.fab.beside_put_back(0, last, place, why, truth);
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.n += more;
        }
    }

    /// After the device phase of step `now`: a frame the receiver heard compared with the second node's, and the blocks
    /// copied there again where something else moved them than the DSP and their own time.
    fn beside_blocks(&mut self, now: u64) {
        let f = &*self.fab;
        let (air, audio, mic) = (f.air(), f.d.uem.codec_control(), f.d.mic.samples().len());
        let Some(b) = f.beside.as_deref() else { return };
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
            if self.fab.beside.as_deref_mut().is_some_and(|b| b.force.here()) {
                self.fab.beside_flush(now);
                self.beside_back(None, Place::Top(now), 6);
            }
            return;
        }
        self.fab.beside_flush(now);
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
        (b.air, b.audio, b.mic) = (air, audio, mic);
        b.hears = sound;
        b.wait(now, now);
        if heard.is_some() && b.next() == heard {
            b.n += 1;
            if why != 8 {
                self.beside_back(None, Place::Top(now), why);
            }
        } else {
            self.beside_back(heard, Place::Top(now), why);
        }
    }

    /// The DSP's part of a sampling while it is out: its lines compared with those it was given, or home where an input
    /// moved that it cannot take out there.
    pub(crate) fn beside_sample(&mut self) {
        let f = &*self.fab;
        let Some(b) = f.beside.as_deref().filter(|_| f.away) else {
            return;
        };
        let (now, after) = (f.cx.now, b.after);
        if !self.beside_fits() || pll_marks(f) != b.pll {
            self.beside_home_at(now + u64::from(after), For::Input as usize);
            return;
        }
        let lines = crate::dsp::lines(f);
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
        if lines == b.lines {
            return;
        }
        self.fab.beside_flush(now);
        let Some(b) = self.fab.beside.as_deref_mut() else {
            return;
        };
        b.wait(now + 1, now + u64::from(after));
        b.lines = lines;
        let r = Rec::lines(now, after, lines);
        let place = if after { Place::Tail(now) } else { Place::Top(now) };
        if b.next() == Some(r) {
            b.n += 1;
            if b.force.here() {
                self.beside_back(None, place, if after { 7 } else { 6 });
            }
        } else {
            self.beside_back(Some(r), place, 3);
        }
        self.beside_cut();
    }

    /// The DSP home, at the node's time: before a save, a reset, a switch.
    pub(crate) fn beside_home(&mut self) {
        self.beside_in();
        if self.fab.away {
            let now = self.fab.cx.now;
            self.beside_home_at(now, For::Settle as usize);
            self.beside_cut();
        }
    }

    /// With `on` the DSP is at home and stays there, whatever the switch says (the machine's audit).
    pub(crate) fn beside_stays(&mut self, on: bool) {
        if on {
            self.beside_home();
        }
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.whole = on;
        }
    }

    /// The DSP home at the top of step `step`, the records taken behind it.
    fn beside_home_at(&mut self, step: u64, why: usize) {
        self.fab.beside_memory(step, why);
        self.beside_in();
    }

    /// The DSP's core home after its memory ([`Fab::beside_memory`]), where it waits to be.
    pub(crate) fn beside_in(&mut self) {
        let Some(h) = self.fab.beside.as_deref_mut().and_then(|b| b.came.take()) else {
            return;
        };
        let Some(a) = self.dsp.lead3_mut() else { return };
        for (k, off) in h.pages {
            for r in seen_at(k, off).into_iter().flatten() {
                a.agent.invalidate_code(r);
            }
        }
        a.agent.restore(&h.agent);
        self.keep_second(&h.blocks);
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.wait = 0;
        }
        let t = Time(ticks(self.fab.cx.now));
        self.dsp.follow(&mut self.agents[1], t);
        self.beside_did(true);
    }

    /// Counts its core's instructions since the last look where they were done: `there`, or at home.
    fn beside_did(&mut self, there: bool) {
        let Some(n) = self.dsp.lead3().map(|a| a.agent.core().instret()) else {
            return;
        };
        if let Some(b) = self.fab.beside.as_deref_mut() {
            let from = b.did.replace(n).unwrap_or(n);
            b.count.insns[usize::from(!there)] += n.saturating_sub(from);
        }
    }

    /// The host does `deed` to a live microphone at the context's step: where the DSP is out, the second node hears the
    /// same from here on. It has ended some of the next frames already: where the deed changes a sample of those, the
    /// next look at the blocks sets it back ([`Wd2Node::beside_blocks`]). A host pushes further ahead than that, so in a
    /// call that runs well none does.
    pub(crate) fn beside_hears<R>(&mut self, deed: impl FnOnce(&mut Mic, u64) -> R) -> R {
        let f = &mut *self.fab;
        let now = f.cx.now;
        let was = f.away.then(|| f.d.mic.live_queued(now));
        let done = deed(&mut f.d.mic, now);
        if let Some(was) = was
            && let Some(b) = f.beside.as_deref_mut().filter(|b| !b.deaf)
        {
            let ears = f.d.mic.live_queued(now);
            // the samples of its lead, twice: no frame it has ended is past them
            let n = (2 * b.lead * u64::from(MIC_RATE)).div_ceil(crate::TIME_BASE.step_hz()) as usize;
            let next = |e: &Ears| {
                e.as_ref().map(|(from, pcm)| {
                    let mut pcm = pcm[..n.min(pcm.len())].to_vec();
                    pcm.resize(n, 0);
                    (*from, pcm)
                })
            };
            b.hears |= next(&was) != next(&ears);
            b.count.ears += 1;
            if let Some(p) = b.peer.as_mut() {
                p.hear(ears);
            }
        }
        done
    }

    /// The DSP home, and its second node made again when it next goes out: a switch both have is turned.
    pub(crate) fn beside_anew(&mut self) {
        self.beside_home();
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.end_peer();
        }
    }

    /// Turns the switch, or a part of it for the tests: `part` is the name's rest, nothing or `.back.3`.
    pub(crate) fn set_beside(&mut self, part: &str, on: bool) -> bool {
        self.beside_home();
        if self.fab.beside.as_deref().is_some_and(|b| b.on) {
            self.beside_did(false);
        }
        let Some(b) = self.fab.beside.as_deref_mut() else {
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
            ("places", Some(n)) => b.places = u32::try_from(n).unwrap_or(u32::MAX),
            ("idle", None) => b.idle = on,
            ("deaf", None) => b.deaf = on,
            _ => return false,
        }
        b.rest = 0;
        b.end_peer();
        self.fab.quiet_until = 0;
        self.fab.cut = (u64::MAX, u64::MAX);
        true
    }

    /// The DSP's place given up with nothing taken home: the state it had goes (a load).
    pub(crate) fn beside_forget(&mut self) {
        self.fab.away = false;
        if let Some(b) = self.fab.beside.as_deref_mut() {
            b.came = None;
            b.rest = 0;
            // the steps may be earlier ones, and its core another
            (b.look, b.did, b.shut) = (None, None, None);
        }
        self.fab.cut = (u64::MAX, u64::MAX);
    }
}

impl Fab {
    /// Performs the access of record `r` on the machine's blocks and memory, as the DSP's; returns the value read.
    fn beside_access(&mut self, r: &Rec) -> u16 {
        let at = Origin {
            pc: r.pc,
            lr: 0,
            mode: 0,
        };
        self.running = true;
        let v = match r.kind {
            Kind::PortRead => self.dsp_port(r.at as u16, None, r.pc),
            Kind::PortWrite => self.dsp_port(r.at as u16, Some(r.value as u16), r.pc),
            Kind::Read => C55xBus::read(self, r.at, at).ok(),
            _ => C55xBus::write(self, r.at, r.value as u16, at).ok().map(|()| 0),
        };
        if let Some(d) = self.dsp.as_deref_mut() {
            d.wait = 0;
        }
        self.running = false;
        v.expect("an access the core made")
    }
}
