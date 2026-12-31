// SPDX-License-Identifier: MPL-2.0

//! The machine's node with its DSP on a processor core of its own: the common half of it, for every node whose DSP can go
//! out. The core runs ahead in a second node ([`crate::ahead`]) on copies of the blocks it reaches; this node stays the
//! whole machine. While the DSP is out, its gate is shown closed here, and what it did outside its own memory comes as
//! records. Each step that has any becomes a due of the device phase: before the phase, in the DSP's place of the step,
//! this node performs the accesses on the real blocks and the real memory, compares every value read with the one the
//! core took, and does what follows a run (the MDI's bracket, the sampling). The DSP's lines, worked out here where every
//! sampling works them out, are compared with those it was given.
//!
//! An access from which nothing follows that anyone looks at at a step's end ([`Rec::quiet`]: most are) needs no step of
//! its own. It waits, and many are performed at once, each as of its step ([`Near::beside_flush`]): before a device phase
//! that acts, before the MCU's access to a block or memory the DSP reaches, before a save. That is as good as in its
//! step where nobody else moved what it reads, and of that this node keeps count: a word of the API RAM the MCU wrote
//! ([`ApiRam`]) makes the DSP's next read of it one that needs its step, and a block the MCU wrote is copied to the
//! second node again at the step's end.
//!
//! So up to the first difference the core has run as it runs by turns: it is given the same values and the same lines
//! at the same places. At a difference this node keeps what is right, the second node goes back to it and on from the
//! true value. A wrong guess costs time only.
//!
//! What the second node cannot carry (a hold, the DSP's clock, a port of a block that is not with it, a save) brings the
//! DSP home at a step's top ([`NearNode::beside_home`]), and it runs here by turns until it goes out again. So does an
//! access of the MCU's to the DSP's own memory, before it acts: a node says which those are, and asks
//! ([`Near::beside_memory`]).
//!
//! The microphone's sound goes with the DSP. A live one's comes from the host while the DSP is out: the second node is
//! told each push ([`Near::beside_hears`]).
//!
//! A node answers for its bus in [`Near`] and for the rest of it in [`NearNode`]; both bring what is common with them.
//! What of it all is a node's own: its blocks and their copies, its memories, what makes an access quiet, what must
//! stand still before the DSP goes out, and the second node itself.

pub mod bytes;
mod count;
mod force;
mod near;
mod node;
pub mod parts;
mod written;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_core::IrqInputs;
use ngfxe_emu_core::build::{Accel, Spawner};
use ngfxe_emu_core::line::{FIRST, Lines, NearLine};

use crate::agent::AgentSave;
use crate::ahead::{Kind, Rec, Runner};
use crate::gain::{Load, Stretch};
use crate::peer::Peer;

pub use count::{Loud, TwoCoresStats};
pub use near::Near;
pub use node::{Maker, NearNode};
pub use written::ApiRam;

use count::{Differs, Late};
use force::Force;
use written::Written;

/// How far the second node runs ahead, in steps: 40 codec frames. Further ahead the machine's node waits for it less;
/// what a set-back throws away grows with it only where the DSP has run that far.
const LEAD: u64 = 130_000;
/// Steps between its kept points: 4 codec frames.
const EVERY: u64 = 13_000;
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
const IDLE: (u64, u64) = (260_000, 16_250);
/// Steps until it is asked again whether the second node is made, or a processor core is there to be lent.
const ASK: u64 = 26_000;
/// The most quiet records that wait: a part of what the second node's ring holds.
const WAITING: u64 = 4_096;

/// What a live microphone has queued (`ngfxe_part_audio::Mic::live_queued`); `None` where none is live.
pub type Ears = Option<(u64, Vec<i16>)>;

/// The second node of bus `F`, as the machine's node holds it.
pub type PeerOf<F> = Peer<<F as Near>::Far>;
/// The machine's blocks as `F`'s DSP finds them.
pub type TruthOf<F> = <<F as Near>::Far as Runner>::Truth;
/// What `F`'s DSP goes out with.
pub type StartOf<F> = <<F as Near>::Far as Runner>::Start;
/// `F`'s DSP as it comes home.
pub type BodyOf<F> = <<F as Near>::Far as Runner>::Body;

/// Why the DSP came home, for [`TwoCoresStats::homes`]; the second node's own reasons are between `Settle` and `Input`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum For {
    /// Asked for: a save, a switch.
    Settle = 0,
    /// An input of the machine's that it cannot take out there.
    Input = 5,
    /// The MCU at its memory.
    Window = 6,
    /// A stop.
    Stop = 7,
    /// Nothing for it to do.
    Idle = 8,
    /// Neither side moved.
    Still = 9,
    /// A computer with no core to spare.
    Busy = 10,
    /// Its processor core gone, with the second node.
    Lost = 11,
}

/// The DSP as it comes home: its core, which still has to follow its memory, and what is known of it.
pub struct Came {
    /// The core.
    pub agent: AgentSave,
    /// The pages of its memory that changed while it was out: the store's place among the DSP's own, the offset.
    pub pages: Vec<(usize, u32)>,
    /// The blocks its translator made out there, as the node's profile has them.
    pub blocks: Vec<u8>,
    /// How many those are.
    pub made: u64,
    /// What its translator took out there.
    pub taken: parts::Taken,
}

/// The machine's node's side. Nothing of it is state.
pub struct Beside<F: Near> {
    peer: Option<PeerOf<F>>,
    /// What the node keeps beside it: what a second node is built of.
    pub own: F::Own,
    /// The host's way to lend a thread for the second node.
    core: Option<Spawner>,
    /// The host's way to lend a line to one in memory of its own, and the line while no peer has it.
    lender: Option<Lines>,
    line: Option<Box<dyn NearLine>>,
    /// The second node runs by turns on the machine's own thread; it stays out on a host with no core to spare (the
    /// tests').
    turns: bool,
    stay: bool,
    /// What came home with the DSP's memory and its core still has to take ([`NearNode::beside_in`]).
    came: Option<Came>,
    /// The second node's translator has not been told yet of the blocks the phone kept.
    untold: bool,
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
    /// The DSP stays home ([`NearNode::beside_stays`]).
    whole: bool,
    /// The lines the DSP has, by the records taken.
    lines: IrqInputs,
    /// The sampling in progress follows the DSP's place in the step.
    after: bool,
    /// What its clock follows, as it went out.
    marks: Option<F::Marks>,
    /// The step and the DSP's instructions at the last look whether it works (half a millisecond apart); `None` where
    /// what it did before says nothing.
    look: Option<(u64, u64)>,
    /// How long it has been at work, and how long it has to be to go out, in steps ([`Near::AT_WORK_US`]).
    stretch: Stretch,
    after_steps: u64,
    /// Whether it has much to do meanwhile.
    load: Load,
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
    /// The places the second node's translator may take.
    places: u32,
    /// It goes out wherever it can and stays there, idle or not (a test's).
    idle: bool,
    force: Force,
    count: TwoCoresStats,
    /// The accesses that came out otherwise late, by their kind and place.
    late: Vec<Late>,
    /// What the DSP was set back for, by kind and place.
    differs: Vec<Differs>,
    /// What made the last port's access no quiet one ([`Loud`]).
    pub loud: Option<Loud>,
}

/// What a second node is to be made with, beside what the node knows itself ([`NearNode::second_order`],
/// [`NearNode::second_maker`]).
#[derive(Copy, Clone, Debug)]
pub struct Making {
    /// The places its translator may take before it begins anew.
    pub places: u32,
    /// Steps between its kept points.
    pub every: u64,
    /// It stays out where the DSP has nothing to do too.
    pub idle: bool,
}

impl Making {
    /// How it runs.
    #[must_use]
    pub const fn pace(&self) -> crate::ahead::Pace {
        crate::ahead::Pace {
            every: self.every,
            idle: if self.idle { None } else { Some(IDLE) },
        }
    }
}

impl<F: Near> Beside<F> {
    /// The side of a node whose API RAM is at `api`, with `own` kept beside it; its second node's translator may take
    /// `places`.
    ///
    /// A frame of its own: it is large, and a node's builder has a large one already.
    #[inline(never)]
    #[must_use]
    pub fn boxed(own: F::Own, api: ApiRam, places: u32, accel: &Accel) -> Box<Beside<F>> {
        Box::new(Beside {
            peer: None,
            own,
            core: accel.core.clone(),
            lender: accel.line.clone(),
            line: None,
            turns: false,
            stay: false,
            came: None,
            untold: false,
            on: false,
            n: 0,
            seen: 0,
            asks: None,
            written: Written::new(api),
            moved: false,
            air: None,
            audio: 0,
            mic: 0,
            hears: false,
            deaf: false,
            whole: false,
            lines: IrqInputs::NONE,
            after: false,
            marks: None,
            look: None,
            stretch: Stretch::default(),
            after_steps: F::AT_WORK_US * (F::STEP_HZ / 1_000_000),
            load: Load::default(),
            due: u64::MAX,
            rest: 0,
            pause: PAUSE,
            since: 0,
            did: None,
            shut: None,
            lead: LEAD,
            every: EVERY,
            places,
            idle: false,
            force: Force::default(),
            count: TwoCoresStats::default(),
            late: Vec::new(),
            differs: Vec::new(),
            loud: None,
        })
    }

    /// Where the API RAM lies on both sides.
    #[must_use]
    pub const fn api(&self) -> ApiRam {
        self.written.api
    }

    /// The host lends `lines` to a core with memory of its own.
    pub fn lend(&mut self, lines: Lines) {
        self.lender = Some(lines);
    }

    /// The MCU wrote a block that is with the DSP.
    pub const fn moved(&mut self) {
        self.moved = true;
    }

    /// What a second node is made with.
    const fn making(&self) -> Making {
        Making {
            places: self.places,
            every: self.every,
            idle: self.idle,
        }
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
            self.line = self.lender.as_ref().and_then(|l| l.lend(FIRST));
        }
        self.turns || self.line.is_some() || self.core.is_some()
    }

    /// Waits until every step below `step` is done there; false where the second node is gone ([`Peer::wait`]).
    fn wait(&mut self, now: u64, step: u64) -> bool {
        let (n, lead) = (self.n, self.lead);
        self.peer
            .as_mut()
            .is_none_or(|p| p.wait(n, now.saturating_sub(1), step, lead))
    }

    /// Where the split does not pay on this host: the steps the DSP stays home ([`crate::gain`]).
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
                } else {
                    self.written.looked(k, self.seen + 1);
                }
            } else if !r.quiet || self.seen >= self.n + WAITING {
                self.asks = Some((self.seen, r.step));
            }
            self.seen += 1;
        }
        self.asks.map(|(_, step)| step)
    }

    /// The MCU's store to `bytes` bytes at byte `off` of the API RAM; whether a read that waits needs its step now.
    pub fn wrote(&mut self, off: u32, bytes: u32) -> bool {
        let again = self.written.wrote(off, bytes, self.n);
        if again {
            // a read of it waits among the records looked at
            self.seen = self.n;
            self.asks = None;
            self.due = 0;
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

    /// Record `r`, which needed its step, into its count.
    fn count_eager(&mut self, r: &Rec) {
        let unseen = F::unseen(r.at);
        let k = match r.kind {
            Kind::PortRead => 0,
            Kind::PortWrite => 1,
            Kind::Read if unseen => 5,
            Kind::Write if unseen => 6,
            Kind::Read if !self.written.has(self.written.of(r.at)) => return,
            Kind::Read => 4,
            _ => 3,
        };
        self.count.eager[k] += 1;
    }
}
