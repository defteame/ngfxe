// SPDX-License-Identifier: MPL-2.0

//! The DSP on a second fabric that runs ahead of the machine's ([`Ahead`]), as beside a sleeping MPU, and notes what the
//! rest of the chip sees of it ([`Log`]). The machine's fabric ([`crate::beside`]) takes each note at the time it would
//! have run the DSP to, and holds what the DSP read against what stands there then.
//!
//! **The second fabric** is the machine's own type, built with the same memories and none of the board's parts. Its DSP
//! runs by the same code ([`crate::dsp_run`], [`crate::late_words`]); of the chip's blocks it has copies of those the
//! DSP reaches: the mailboxes, the serial and voice ports, the DSP's clock manager. A page of the memories outside the
//! subsystem is the machine's as it stood when the DSP first asked for it.
//!
//! **A note** ([`note`]) belongs to a group: what the core did from a time on, up to the next group's; what the DSP's own
//! blocks did while the core waited; what its DMA moved for an event of the chip's; how a device phase left the lines.
//!
//! **Back.** The machine asks for the DSP as it was at a place it has come to ([`Place`]). The second fabric keeps copies
//! of itself at some times ([`Point`]) and what the DSP wrote outside since; it goes back to the last one before the
//! place and runs on to it, noting nothing.

use alloc::boxed::Box;
use alloc::collections::{BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::{C55xSave, Lead3};
use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{BusChange, ClockDomain, Counters, EffectSink, NetId, Processor, StoreId, Time, Timed as _};
use ngfxe_emu_state::{Loader, Saver, Visit, Visitor};
use ngfxe_ip_omap::omap1::dsp::port;
use ngfxe_ip_omap::omap1::latches::Latches;
use ngfxe_ip_omap::omap1::mailbox::Mailbox;
use ngfxe_ip_omap::omap1::mcbsp::Mcbsp;
use ngfxe_ip_omap::omap1::mcsi::Mcsi;

use crate::devs::Devs;
use crate::dsp::{Side, clock_registers};
use crate::dsp_run::{BEAT, Core};
use crate::dsp_xlat::{blocks_since, blocks_told};
use crate::fabric::Fab;
use crate::links::VOICE;
use crate::map::DSP_CLKM;

/// The notes' words. A group is a head of [`HEAD`](note::HEAD) words, the group's kind with its flags, its length, its
/// time's low and high word and its number in the order made, then its notes.
pub(crate) mod note {
    /// The words of a group's head.
    pub(crate) const HEAD: usize = 5;
    /// A group: the core's, from its time on.
    pub(crate) const RUN: u32 = 1;
    /// ... the DSP's own blocks' while the core waits: how long before the group's time that was due and how long before it
    /// the core's last bundle started, then its notes. The core may go to wait in a bundle that ends after such a time.
    pub(crate) const OWN: u32 = 2;
    /// ... the DMA's, for events of the chip's blocks: the start of the first bundle that ran after it, the events and
    /// those that came twice, then its notes.
    pub(crate) const MOVES: u32 = 3;
    /// ... how a phase left the lines, where they moved: the start of the first bundle that ran after it, the lines.
    pub(crate) const ENDS: u32 = 4;
    /// How far the notes go: every phase up to the group's time, and in its words the bundles that start before a time
    /// and how many words of the voice bus had their phase; the flag [`HALTED`], the second fabric goes no further.
    pub(crate) const FRONT: u32 = 5;
    /// Over a line ([`crate::far`]): the second fabric goes on with a page it has not, the group's one word.
    pub(crate) const WANTS: u32 = 6;
    /// ... how long its core ran, in the phone's ticks, and the nanoseconds it took, where a group has its time.
    pub(crate) const WORTH: u32 = 7;
    /// ... it is made.
    pub(crate) const MADE: u32 = 8;
    /// ... its translator made the blocks it was told of.
    pub(crate) const READY: u32 = 9;
    /// ... the groups before it are of a way the DSP does not go ([`Ahead::returns`](super::Ahead::returns)).
    pub(crate) const BACK: u32 = 10;

    /// A flag of a group: a block of the chip's was reached.
    pub(crate) const MOVED: u32 = 1 << 8;
    /// ... and an answer of one was taken.
    pub(crate) const ASKED: u32 = 1 << 9;
    /// ... words of the codec's that tell nobody ([`crate::late_words`]).
    pub(crate) const LATE: u32 = 1 << 10;
    /// ... of [`FRONT`].
    pub(crate) const HALTED: u32 = 1 << 11;
    /// ... of [`FRONT`]: the DSP sleeps there.
    pub(crate) const SLEEPS: u32 = 1 << 12;

    /// A note: a word read outside, its bytes above; then its place.
    pub(crate) const READ: u32 = 1;
    /// ... written.
    pub(crate) const WRITE: u32 = 2;
    /// Bytes read outside, their count above; their place, then they.
    pub(crate) const READS: u32 = 3;
    /// ... written.
    pub(crate) const WRITES: u32 = 4;
    /// An access to a block of the chip's: [`WRITES_IT`], the word above; the port, the bundle, the time since the
    /// group's.
    pub(crate) const PORT: u32 = 5;
    /// The access is a write.
    pub(crate) const WRITES_IT: u32 = 1 << 4;
    /// The blocks' effects go where they lead; above, the lines they leave.
    pub(crate) const DRAIN: u32 = 6;
    /// The DSP idles whole, or no more, above.
    pub(crate) const IDLE: u32 = 7;
    /// The events that came for the DMA, and those that came twice.
    pub(crate) const ASKS: u32 = 8;
    /// The DSP's clock manager's registers were taken in.
    pub(crate) const TAKEN: u32 = 9;
}

/// A page of the memories outside the subsystem.
pub(crate) const PAGE: usize = 1 << 12;
/// A piece of the subsystem's RAM that goes from one fabric to the other when a byte of it moved.
const PIECE: usize = 256;
/// The most bytes of the translated blocks' places that go with the DSP one way, and ahead of it, to be made there.
const BLOCKS: usize = 1 << 14;
pub(crate) const BLOCKS_AHEAD: usize = 1 << 18;
/// The phone's time between two looks at how far the second fabric is.
const STRIDE: u64 = 50 * BEAT;
/// The core's own time between two points, and any time.
const AWAKE: u64 = 150 * BEAT;
const APART: u64 = 1000 * BEAT;
/// ... where the core went to wait: what it waits for most often sends it back to there.
const WAITS: u64 = 10 * BEAT;

/// A store and an offset there as one word.
pub(crate) const fn place(store: StoreId, at: u32) -> u32 {
    (store.0 as u32) << 28 | at
}

/// The store and the offset of such a word.
pub(crate) const fn placed(w: u32) -> (StoreId, u32) {
    (StoreId((w >> 28) as u16), w & 0x0FFF_FFFF)
}

/// The piece ([`PIECE`]) that `at` lies in.
const fn piece(at: u32) -> u32 {
    at / PIECE as u32
}

/// Whether the DSP's `port` is of a block of the chip's, not of the subsystem's own.
pub(crate) fn shares(p: u16) -> bool {
    let own = matches!(
        p & !(port::WINDOW - 1),
        port::BRIDGE | port::EMIF | port::ICACHE | port::INTERFACE | port::UART_SWITCH | port::WATCHDOG | port::DMA
    );
    !own && !port::TIMERS.contains(&(p & !(port::WINDOW - 1)))
}

/// The DSP's lines that others move too, as one word: the second-level handler's output and the mailboxes' two flags.
pub(crate) fn lines(d: &Devs) -> u32 {
    u32::from(d.side.level2.out()) | u32::from(d.mailbox.flags & 3) << 1
}

/// What a note belongs to.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct Key {
    kind: u32,
    t: Time,
}

/// What the second fabric notes, and what it needs to go back.
pub(crate) struct Log {
    /// The core's groups and its own blocks', and the phases', in the order made.
    run: Vec<u32>,
    phases: Vec<u32>,
    /// The group of `run` under way and its head's place.
    open: Option<(Key, usize)>,
    /// The group the notes belong to where that is not the bundle's that runs.
    fixed: Option<Key>,
    /// ... and how long before its time what it tells was due, and the core's last bundle started.
    since: [u32; 2],
    /// The head's place of the DMA's group under way in `phases`.
    moves: Option<usize>,
    /// The groups made.
    made: u32,
    /// Nothing is noted: the fabric goes a way it has gone.
    pub(crate) muted: bool,
    /// A block of the chip's was reached since its effects last went where they lead.
    reached: bool,
    /// The lines last told.
    told: u32,
    /// The machine's memories, while it waits for this fabric on its own thread.
    pub(crate) lent: Option<Stores>,
    /// Which pages of each store are here.
    here: Vec<Vec<bool>>,
    /// The machine's memories are at a line's other end; the page the DSP reached that is not here.
    far: bool,
    wants: Option<u32>,
    /// The DSP's own places of such pages: what it took from them was nothing's.
    missed: Vec<u32>,
    held: Vec<(StoreId, u32)>,
    /// What stood where the DSP wrote outside: places and lengths, and the bytes; how many of both are gone.
    old: Vec<(u32, u32)>,
    old_bytes: Vec<u8>,
    gone: (u64, u64),
    /// The program's bytes were taken from outside since the DSP came.
    pub(crate) fetched: bool,
    /// ... the last ones, by the notes' time: when the core's run began in which they were.
    took: Option<Time>,
    /// The pieces outside that the decoded code came from ([`PIECE`]), and whether one stands otherwise since.
    code: BTreeSet<u32>,
    turned: bool,
}

impl Log {
    fn new() -> Log {
        Log {
            run: Vec::new(),
            phases: Vec::new(),
            open: None,
            fixed: None,
            since: [0; 2],
            moves: None,
            made: 0,
            muted: false,
            reached: false,
            told: 0,
            lent: None,
            here: Vec::new(),
            far: false,
            wants: None,
            missed: Vec::new(),
            held: Vec::new(),
            old: Vec::new(),
            old_bytes: Vec::new(),
            gone: (0, 0),
            fetched: false,
            took: None,
            code: BTreeSet::new(),
            turned: false,
        }
    }

    /// Whether `page` of `store` is here.
    fn here(&mut self, store: StoreId, page: usize) -> &mut bool {
        let s = usize::from(store.0);
        if self.here.len() <= s {
            self.here.resize_with(s + 1, Vec::new);
        }
        let here = &mut self.here[s];
        if here.len() <= page {
            here.resize(page + 1, false);
        }
        &mut here[page]
    }

    fn head(out: &mut Vec<u32>, key: Key) -> usize {
        let at = out.len();
        out.extend_from_slice(&[key.kind, 0, key.t.0 as u32, (key.t.0 >> 32) as u32, 0]);
        at
    }

    fn ends(out: &mut [u32], at: usize, made: &mut u32) {
        out[at + 1] = (out.len() - at - note::HEAD) as u32;
        out[at + 4] = *made;
        *made = made.wrapping_add(1);
    }

    /// The group of the DMA's under way, or that of the bundle at `t`: where its notes go, and its head's place.
    fn to(&mut self, t: Time) -> (&mut Vec<u32>, usize) {
        if let Some(at) = self.moves {
            return (&mut self.phases, at);
        }
        let key = self.fixed.unwrap_or(Key { kind: note::RUN, t });
        let at = match self.open {
            Some((k, at)) if k == key => at,
            _ => {
                self.close();
                let at = Log::head(&mut self.run, key);
                if key.kind == note::OWN {
                    self.run.extend_from_slice(&self.since);
                }
                self.open = Some((key, at));
                at
            }
        };
        (&mut self.run, at)
    }

    /// The group under way ends.
    pub(crate) fn close(&mut self) {
        if let Some((_, at)) = self.open.take() {
            Log::ends(&mut self.run, at, &mut self.made);
        }
    }

    fn words(&mut self, t: Time, flags: u32, words: &[u32]) {
        if !self.muted {
            let (out, at) = self.to(t);
            out[at] |= flags;
            out.extend_from_slice(words);
        }
    }

    fn bytes(&mut self, t: Time, kind: u32, from: u32, bytes: &[u8]) {
        if self.muted {
            return;
        }
        let (out, _) = self.to(t);
        out.extend_from_slice(&[kind | (bytes.len() as u32) << 4, from]);
        out.extend(bytes.chunks(4).map(|c| {
            let mut w = [0; 4];
            w[..c.len()].copy_from_slice(c);
            u32::from_le_bytes(w)
        }));
    }

    /// `was` stood at `at`, where the DSP writes now.
    fn stood(&mut self, at: u32, was: &[u8]) {
        self.old.push((at, was.len() as u32));
        self.old_bytes.extend_from_slice(was);
    }

    fn olds(&self) -> (u64, u64) {
        (
            self.gone.0 + self.old.len() as u64,
            self.gone.1 + self.old_bytes.len() as u64,
        )
    }

    /// `bytes` go to `at`, where `was` stands, by another hand than the core's.
    fn lays(&mut self, at: u32, was: &[u8], bytes: &[u8]) {
        let of = |n: usize| piece(at + n as u32);
        self.turned |= was
            .iter()
            .zip(bytes)
            .enumerate()
            .any(|(n, (a, b))| a != b && self.code.contains(&of(n)));
    }

    /// Nobody goes back past `to`, a place [`Log::olds`] gave.
    fn forget(&mut self, to: (u64, u64)) {
        let (n, b) = ((to.0 - self.gone.0) as usize, (to.1 - self.gone.1) as usize);
        if b > self.old_bytes.len() / 2 {
            self.old.drain(..n);
            self.old_bytes.drain(..b);
            self.gone = to;
        }
    }
}

/// What the fabric that notes does at the places the DSP's code has for it; nothing on the machine's.
impl Fab {
    /// The notes from here on belong to the work of the DSP's own blocks at `t`, or to the bundles from there (`due`: the
    /// core waits, and the work was due then), or, without one, to the bundle that runs.
    #[inline]
    pub(crate) fn notes_for(&mut self, of: Option<(Option<Time>, Time)>) {
        if let Some(l) = self.log.as_deref_mut() {
            let began = &mut self.d.side.began;
            l.fixed = of.map(|(due, t)| {
                if let Some(due) = due {
                    l.since = [due, *began].map(|from| (t.0 - from.0).min(u64::from(u32::MAX)) as u32);
                    return Key { kind: note::OWN, t };
                }
                *began = t;
                Key { kind: note::RUN, t }
            });
        }
    }

    /// The DMA's moves for the events that came, at `t`, belong together from here on.
    #[inline]
    pub(crate) fn moves_begin(&mut self, t: Time, late: bool) {
        if self.log.is_some() && self.d.side.asks != 0 {
            let before = match self.dsp.as_deref() {
                Some(_) if self.d.side.s.asleep => t,
                Some(core) if !late => core.local(),
                // a late word goes before the bundles of its beat
                _ => Time(t.0 / BEAT * BEAT),
            };
            let (asks, twice) = (self.d.side.asks, self.d.side.twice);
            if let Some(l) = self.log.as_deref_mut().filter(|l| !l.muted) {
                let at = Log::head(&mut l.phases, Key { kind: note::MOVES, t });
                if late {
                    l.phases[at] |= note::LATE;
                }
                l.phases
                    .extend_from_slice(&[before.0 as u32, (before.0 >> 32) as u32, asks, twice]);
                l.moves = Some(at);
            }
        }
    }

    /// They end.
    #[inline]
    pub(crate) fn moves_end(&mut self) {
        if let Some(l) = self.log.as_deref_mut()
            && let Some(at) = l.moves.take()
        {
            Log::ends(&mut l.phases, at, &mut l.made);
        }
    }

    /// The DMA took events that came while the core ran.
    #[inline]
    pub(crate) fn note_asks(&mut self, asks: u32, twice: u32) {
        let t = self.d.side.at;
        if let Some(l) = self.log.as_deref_mut().filter(|l| l.moves.is_none()) {
            l.words(t, note::ASKED, &[note::ASKS, asks, twice]);
        }
    }

    /// The DSP reads the word at `at` of `store`, outside the subsystem.
    pub(crate) fn note_read(&mut self, store: StoreId, at: u32) {
        let t = self.d.side.at;
        if let Some(l) = self.log.as_deref_mut()
            && store != self.dsp_ram
            && let Some(&[a, b]) = self.stores.bytes(store).get(at as usize..at as usize + 2)
        {
            let raw = [a, b];
            let w = note::READ | u32::from(u16::from_le_bytes(raw)) << 16;
            l.words(t, 0, &[w, place(store, at)]);
        }
    }

    /// It writes `raw` there now.
    pub(crate) fn note_write(&mut self, store: StoreId, at: u32, raw: [u8; 2]) {
        let t = self.d.side.at;
        if let Some(l) = self.log.as_deref_mut()
            && store != self.dsp_ram
        {
            if let Some(was) = self.stores.bytes(store).get(at as usize..at as usize + 2) {
                l.stood(place(store, at), was);
            }
            let w = note::WRITE | u32::from(u16::from_le_bytes(raw)) << 16;
            l.words(t, 0, &[w, place(store, at)]);
        }
    }

    /// `len` bytes from `at` of `store` were read in one go.
    pub(crate) fn note_reads(&mut self, store: StoreId, at: u32, len: usize) {
        let t = self.d.side.at;
        if let Some(l) = self.log.as_deref_mut()
            && store != self.dsp_ram
            && let Some(bytes) = self.stores.bytes(store).get(at as usize..at as usize + len)
        {
            l.bytes(t, note::READS, place(store, at), bytes);
        }
    }

    /// The program's `len` bytes about `at` of `store` were taken in.
    pub(crate) fn note_fetch(&mut self, store: StoreId, lo: u32, hi: u32) {
        let t = self.d.side.at;
        if store != self.dsp_ram
            && let Some(l) = self.log.as_deref_mut()
        {
            l.fetched = true;
            l.took = l.took.max(Some(t));
            l.code.extend(
                (lo..hi)
                    .step_by(PIECE)
                    .chain([hi - 1])
                    .map(|at| piece(place(store, at))),
            );
            let lo = lo & !3;
            self.note_reads(store, lo, (hi.next_multiple_of(4) - lo) as usize);
        }
    }

    /// `bytes` go to `at` of `store` in one go now.
    pub(crate) fn note_writes(&mut self, store: StoreId, at: u32, bytes: &[u8]) {
        let t = self.d.side.at;
        if let Some(l) = self.log.as_deref_mut()
            && store != self.dsp_ram
        {
            if let Some(was) = self.stores.bytes(store).get(at as usize..at as usize + bytes.len()) {
                l.stood(place(store, at), was);
            }
            l.bytes(t, note::WRITES, place(store, at), bytes);
        }
    }

    /// The access to a block of the chip's at `port`, made on the copy here and noted.
    pub(crate) fn port_noted(&mut self, port: u16, value: Option<u16>, pc: u32) -> u16 {
        let t = self.d.side.at;
        let counts = *self.cx.fx.counters();
        let mut from = t;
        if let Some(l) = self.log.as_deref_mut().filter(|l| !l.muted) {
            // the group before it ends as the lines were
            let (out, at) = l.to(t);
            from = Time(u64::from(out[at + 2]) | u64::from(out[at + 3]) << 32);
        }
        let v = self.port_access(port, value, pc);
        *self.cx.fx.counters_mut() = counts;
        self.cx.drain_diags(|_| ());
        if let Some(l) = self.log.as_deref_mut() {
            let (flags, write) = match value {
                Some(_) => (note::MOVED, note::WRITES_IT),
                None => (note::MOVED | note::ASKED, 0),
            };
            let w = note::PORT | write | u32::from(value.unwrap_or(v)) << 16;
            l.words(t, flags, &[w, u32::from(port), pc, (t.0 - from.0) as u32]);
            l.reached = true;
        }
        v
    }

    /// The effects went where they lead.
    #[cold]
    pub(crate) fn drained(&mut self) {
        let (t, now) = (self.d.side.at, lines(&self.d));
        if let Some(l) = self.log.as_deref_mut()
            && core::mem::take(&mut l.reached)
        {
            l.told = now;
            l.words(t, 0, &[note::DRAIN | now << 4]);
        }
    }

    /// The DSP idles whole, or no more.
    #[inline]
    pub(crate) fn note_idle(&mut self) {
        let (t, on) = (self.d.side.at, u32::from(self.d.clkm.dsp_idle));
        if let Some(l) = self.log.as_deref_mut() {
            l.words(t, note::MOVED, &[note::IDLE | on << 4]);
        }
    }

    /// The program's change of the DSP's clocks was taken in.
    #[inline]
    pub(crate) fn note_taken(&mut self) {
        let t = self.d.side.at;
        if let Some(l) = self.log.as_deref_mut() {
            l.words(t, 0, &[note::TAKEN]);
        }
    }

    /// Whether this fabric notes, and so goes no further than here: what comes is the machine's own to do.
    pub(crate) fn halts(&mut self) -> bool {
        if self.log.is_none() {
            return false;
        }
        self.stop.get_or_insert_with(String::new);
        true
    }

    /// The page of `at` in `store`, the DSP's at its own `from`, is here, or comes from the machine's memories.
    pub(crate) fn page_here(&mut self, store: StoreId, at: u32, from: u32) {
        let Some(l) = self.log.as_deref_mut() else { return };
        let page = at as usize / PAGE;
        if l.far {
            if !*l.here(store, page) {
                l.missed.push(from / PAGE as u32 * PAGE as u32);
                // on a way it has gone only what lies past its end is missed: the bytes count for nothing
                if !l.muted {
                    l.wants.get_or_insert(place(store, (page * PAGE) as u32));
                    let _ = self.halts();
                }
                self.places.forgets();
            }
            return;
        }
        if core::mem::replace(l.here(store, page), true) {
            return;
        }
        l.held.push((store, page as u32));
        let all = page * PAGE..(page + 1) * PAGE;
        if let Some(from) = l.lent.as_ref()
            && let Some(from) = from.bytes(store).get(all.clone())
            && let Some(to) = self.stores.bytes_mut(store).get_mut(all)
        {
            to.copy_from_slice(from);
        }
    }

    /// A device phase at `now` of the blocks the DSP reaches, as [`Fab::device_phase`] has it for them.
    fn ahead_phase(&mut self, now: Time) {
        self.cx.now = now.0;
        self.cx.steps = now.0 / crate::TIME_BASE.ticks_per_step();
        let touched = self.cx.fx.touched();
        if now < self.due && !touched {
            return;
        }
        if touched || now >= self.dsp_due() {
            self.run_dsp(now);
            if self.stop.is_some() {
                return;
            }
            if !touched && now < self.devs_due && !core::mem::take(&mut self.dsp_moved) {
                self.due = self.devs_due.min(self.dsp_due());
                return;
            }
        }
        self.ahead_turns(now, u32::MAX);
        self.dsp_after_phase(now);
        self.ahead_dues();
    }

    /// The turns of such a phase, up to the DMA's `most`th work for events.
    fn ahead_turns(&mut self, now: Time, most: u32) {
        let mut moves = 0;
        // a phase of the machine's that finds no end stops there too
        for _ in 0..256 {
            let counts = *self.cx.fx.counters();
            macro_rules! turn {
                ($m:expr) => {
                    if $m.next_due() <= now {
                        $m.advance(now, &mut self.cx);
                        self.drain();
                    }
                };
            }
            for n in 0..self.d.mcbsps.len() {
                turn!(self.d.mcbsps[n]);
            }
            for n in 0..self.d.mcsis.len() {
                turn!(self.d.mcsis[n]);
            }
            *self.cx.fx.counters_mut() = counts;
            let mut more = self.codec_words();
            if self.d.mcbsps[0].take_frame() {
                more = true;
                self.d.mcbsps[0].line(0);
            }
            for m in &mut self.d.mcbsps[1..] {
                while m.take_out().is_some() {
                    more = true;
                }
            }
            for m in self.d.mcsis.iter_mut() {
                let _ = m.take_frame();
            }
            more |= !core::mem::take(&mut self.d.asked.requests).is_empty();
            if core::mem::take(&mut self.d.asked.dsp_bite) {
                let _ = self.halts();
                return;
            }
            if self.dsp_dma_moves(now) {
                more = true;
                moves += 1;
                if moves == most {
                    return;
                }
            }
            if !more || self.stop.is_some() {
                return;
            }
        }
        let _ = self.halts();
    }

    /// When the blocks the DSP reaches, and the DSP, are next due.
    fn ahead_dues(&mut self) {
        let _ = self.cx.fx.take_touched();
        self.dsp_moved = false;
        let d = &self.d;
        let ports = d.mcbsps[1..].iter().map(|m| m.next_due());
        self.rest_due = ports
            .chain(d.mcsis.iter().map(|m| m.next_due()))
            .fold(Time::NEVER, Time::min);
        self.devs_due = self.rest_due.min(d.mcbsps[0].next_due());
        self.due = self.devs_due.min(self.dsp_due());
    }
}

/// Where the machine has come to, as [`Ahead::home`] is asked for it.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Place {
    /// Every phase up to this time is over ...
    pub(crate) done: Time,
    /// ... and every bundle that starts before this one ran.
    pub(crate) ran: Time,
    /// The voice bus' words whose phase is over, since the DSP came.
    pub(crate) voices: u32,
    /// The next one has come and its phase is not over.
    pub(crate) hears: bool,
    /// A phase is under way at this time, and the DMA has worked for events so often in it.
    pub(crate) phase: Option<(Time, u32)>,
    /// What the DSP's own blocks do at this time is still to come, though a phase after it may be over.
    pub(crate) owed: Option<Time>,
}

/// The second fabric at one time.
struct Point {
    now: Time,
    ran: Time,
    voices: u32,
    core: C55xSave,
    side: Side,
    mailbox: Mailbox,
    idle: bool,
    clocks: Latches,
    mcbsps: [Mcbsp; 3],
    mcsis: [Mcsi; 2],
    counts: Counters,
    has_rom: bool,
    wrote: Vec<(u32, u32)>,
    ram: Vec<u8>,
    olds: (u64, u64),
}

/// What it has done, for the report.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct Work {
    pub(crate) points: u64,
    pub(crate) homes: u64,
    /// The phone's time run again with the core awake, in ticks.
    pub(crate) again: u64,
}

/// The second fabric and its way back.
pub(crate) struct Ahead {
    pub(crate) fab: Box<Fab>,
    points: VecDeque<Point>,
    /// The RAM's copies that are free again.
    spare: Vec<Vec<u8>>,
    /// The voice bus' words since the DSP came, and how many have had their phase.
    voices: Vec<(Time, u16)>,
    heard: u32,
    /// The times the machine's MPU had the core brought to ([`Ahead::needs`]), each with how many of those words had their
    /// phase before.
    brought: Vec<(u32, Time)>,
    /// The RAM as both fabrics have it.
    agreed: Vec<u8>,
    /// The core whose visit is the DSP's.
    blank: Box<Core>,
    /// The context's counts as the DSP came, and the code cache's clears.
    counts: Counters,
    flushes: u64,
    /// The translated blocks the machine's translator has been told of.
    blocks: Option<usize>,
    /// The core's own time since the last point.
    awake: u64,
    /// How far the notes go, and how many of the voice bus' words are in them.
    front: (Time, Time),
    told: u32,
    /// What the DSP's own blocks had yet to do there ([`Place::owed`]).
    owes: Option<Time>,
    /// Every bundle that starts before this ran, and none that starts later.
    upto: Time,
    halted: bool,
    /// It waits for a page.
    misses: bool,
    pub(crate) work: Work,
}

impl Ahead {
    /// One over `fab`, a fabric with the machine's memories and nothing of the board's.
    pub(crate) fn new(mut fab: Box<Fab>) -> Ahead {
        fab.log = Some(Box::new(Log::new()));
        fab.prints = false;
        let ram = fab.stores.bytes(fab.dsp_ram).len();
        Ahead {
            fab,
            points: VecDeque::new(),
            spare: Vec::new(),
            voices: Vec::new(),
            heard: 0,
            brought: Vec::new(),
            agreed: alloc::vec![0; ram],
            blank: crate::dsp_run::core(),
            counts: Counters::default(),
            flushes: 0,
            blocks: None,
            awake: 0,
            front: (Time::ZERO, Time::ZERO),
            told: 0,
            owes: None,
            upto: Time::ZERO,
            halted: false,
            misses: false,
            work: Work::default(),
        }
    }

    fn log(&mut self) -> &mut Log {
        self.fab.log.get_or_insert_with(|| Box::new(Log::new()))
    }

    /// The machine's memories, lent or given back.
    pub(crate) fn lent(&mut self) -> &mut Option<Stores> {
        &mut self.log().lent
    }

    // --- there and back ------------------------------------------------------------------------------------------

    /// The DSP comes as `bytes` have it ([`gives`]), at a phase's end.
    pub(crate) fn comes(&mut self, bytes: &[u8]) {
        let mut v = Loader::new("two-cores", bytes);
        let f = &mut *self.fab;
        let (mut now, mut cleared) = (0, false);
        v.u64(&mut now);
        v.bool(&mut cleared);
        (f.cx.now, f.cx.steps) = (now, now / crate::TIME_BASE.ticks_per_step());
        v.bool(&mut f.dsp_leaves_out);
        let (mmu, order) = (f.d.side.mmu.clone(), f.d.kept[crate::map::TRAFFIC].clone());
        Visit::visit(&mut f.d.side.mmu, &mut v);
        Visit::visit(&mut f.d.kept[crate::map::TRAFFIC], &mut v);
        // what the entries were asked for does not count
        let same = f.d.side.mmu == mmu && f.d.kept[crate::map::TRAFFIC] == order;
        blocks(&mut v, &mut f.d);
        let wrote = home_bytes(&mut v, f, &mut self.blank, &mut self.agreed);
        blocks_come(&mut v, f);
        debug_assert!(v.remaining() == 0 && v.into_error().is_none(), "a DSP's bytes");
        f.stop = None;
        // what it ran at home the machine knows
        f.d.side.began = Time::ZERO;
        f.late.unwatched();
        f.rows_forget();
        f.places.forgets();
        f.dsp_dma_wrote.clear();
        f.cx.drain(&mut Nothing);
        f.cx.drain_diags(|_| ());
        if let Some(core) = f.dsp.as_deref_mut() {
            for (lo, hi) in wrote {
                core.invalidate(lo, hi);
            }
            if !same || cleared {
                core.flush_code();
            }
        }
        self.decodes_anew();
        self.flushes = self.fab.dsp.as_deref().map_or(0, |c| c.code_epoch().flushes);
        let f = &mut *self.fab;
        f.d.asked.requests.clear();
        f.d.asked.dsp_bite = false;
        self.counts = *f.cx.fx.counters();
        f.ahead_dues();
        self.voices.clear();
        self.brought.clear();
        self.heard = 0;
        (self.halted, self.misses) = (false, false);
        while let Some(p) = self.points.pop_front() {
            self.spare.push(p.ram);
        }
        let told = lines(&self.fab.d);
        let l = self.log();
        l.told = told;
        for (s, page) in core::mem::take(&mut l.held) {
            *l.here(s, page as usize) = false;
        }
        l.old.clear();
        l.old_bytes.clear();
        l.run.clear();
        l.phases.clear();
        (l.open, l.fixed, l.moves, l.reached) = (None, None, None, false);
        l.muted = false;
        l.fetched = false;
        self.upto = self.ran();
        (self.front, self.told, self.owes) = ((Time(now), self.upto), 0, self.owing());
        self.point();
    }

    /// The DSP as it was at `at`, for the machine to go on with: what is its own ([`takes`]).
    pub(crate) fn home(&mut self, at: Place, out: &mut Vec<u8>) {
        self.back(at);
        self.work.homes += 1;
        out.clear();
        let mut v = Saver::appending("two-cores", core::mem::take(out));
        let f = &mut *self.fab;
        let mut flushed = f.dsp.as_deref().is_some_and(|c| c.code_epoch().flushes != self.flushes);
        v.bool(&mut flushed);
        let (is, was) = (counts(f.cx.fx.counters()), counts(&self.counts));
        for n in 0..is.len() {
            // at a phase's end all that was posted is drained; of the drained here some were the chip's blocks'
            let of = if n == 1 { 0 } else { n };
            v.u64(&mut is[of].wrapping_sub(was[of]));
        }
        let _ = home_bytes(&mut v, f, &mut self.blank, &mut self.agreed);
        blocks_go(&mut v, f, &mut self.blocks, BLOCKS);
        *out = v.finish().unwrap_or_default();
        self.unreads();
    }

    /// What it decoded past the place it went back to may not stand.
    fn unreads(&mut self) {
        let l = self.log();
        // the machine's memories themselves are read there
        l.turned |= core::mem::take(&mut l.fetched) && !l.far;
        let missed = core::mem::take(&mut l.missed);
        if let Some(core) = self.fab.dsp.as_deref_mut() {
            for lo in missed {
                core.invalidate(lo, lo + PAGE as u32);
            }
        }
    }

    /// The DSP is as it was at `at` again, and stays: what the machine's memories have now comes next, then
    /// [`Ahead::goes_from`].
    pub(crate) fn returns(&mut self, at: Place) {
        self.back(at);
        self.upto = self.upto.max(at.ran);
        self.voices.truncate(at.voices as usize);
        self.brought.truncate(self.brought.partition_point(|b| b.1 <= at.ran));
        self.unreads();
        self.fab.places.forgets();
        let l = self.log();
        for (s, page) in core::mem::take(&mut l.held) {
            *l.here(s, page as usize) = false;
        }
    }

    /// Makes some of the blocks it was told of, with nothing run and nothing noted: whether there are more. One whose
    /// code is not all here does not stand.
    pub(crate) fn makes(&mut self) -> bool {
        self.log().muted = true;
        let more = crate::dsp_xlat::blocks_made(&mut self.fab);
        let l = self.log();
        l.muted = false;
        // nobody was told of their code: it is taken in again when they run
        l.turned |= l.took.take().is_some();
        self.unreads();
        more
    }

    /// It goes on from there, the chip's blocks as `bytes` have them ([`tells_blocks`]); with `over` the phase under way
    /// there ends.
    pub(crate) fn goes_from(&mut self, over: Option<Time>, bytes: &[u8]) {
        let mut v = Loader::new("two-cores", bytes);
        let f = &mut *self.fab;
        blocks(&mut v, &mut f.d);
        debug_assert!(v.remaining() == 0 && v.into_error().is_none(), "the blocks' bytes");
        let (ckctl, idlect2) = clock_registers(&f.d);
        let its = f.d.side.clock;
        f.d.side.wire_clocks(its, ckctl, idlect2);
        (f.d.side.asks, f.d.side.twice) = (0, 0);
        f.cx.drain(&mut Nothing);
        if let Some(t) = over {
            f.dsp_beat(t);
            f.dsp_after_phase(t);
        }
        self.decodes_anew();
        let f = &mut *self.fab;
        f.ahead_dues();
        while let Some(p) = self.points.pop_front() {
            self.spare.push(p.ram);
        }
        let told = lines(&self.fab.d);
        let l = self.log();
        l.told = told;
        l.old.clear();
        l.old_bytes.clear();
        l.run.clear();
        l.phases.clear();
        (l.open, l.fixed, l.moves, l.reached) = (None, None, None, false);
        l.muted = false;
        (self.front, self.told, self.owes) = ((Time(self.fab.cx.now), self.upto), self.heard, self.owing());
        self.point();
    }

    /// The decoded code goes where a piece it came from stands otherwise now.
    fn decodes_anew(&mut self) {
        let l = self.log();
        if core::mem::take(&mut l.turned) {
            l.code.clear();
            if let Some(core) = self.fab.dsp.as_deref_mut() {
                core.flush_code();
                self.flushes += 1;
            }
        }
    }

    /// Goes back to the last point before `at` and on to it.
    fn back(&mut self, at: Place) {
        while self
            .points
            .back()
            .is_some_and(|p| p.now > at.done || p.ran > at.ran || p.voices > at.voices)
            && self.points.len() > 1
        {
            if let Some(p) = self.points.pop_back() {
                self.spare.push(p.ram);
            }
        }
        // the machine has not carried that out: it comes, and is noted, after this way
        self.fab.holds = at.owed.unwrap_or(Time::NEVER);
        // the notes of what it took in past there go: that is taken in, and noted, again. A run is a stride at most
        let l = self.log();
        l.turned |= l.took.take_if(|t| t.0 + STRIDE > at.ran.0).is_some();
        self.restore();
        let l = self.log();
        (l.muted, l.wants) = (true, None);
        (self.halted, self.misses) = (false, false);
        loop {
            let voice = (self.heard < at.voices).then(|| self.voices[self.heard as usize]);
            // the core had been brought to there before that word came: it may have changed what the word met
            let next = self.brought.partition_point(|b| b.1 <= self.upto);
            let brought = self.brought.get(next).filter(|b| b.0 <= self.heard && b.1 <= at.ran);
            let brought = brought.map(|b| b.1);
            let to = match brought {
                Some(t) => at.done.min(Time(t.0 - 1)),
                None => voice.map_or(at.done, |v| v.0),
            };
            while self.fab.cx.now < to.0 && self.fab.stop.is_none() {
                let from = self.fab.cx.now;
                self.stride(to);
                if !self.fab.d.side.s.asleep {
                    self.work.again += self.fab.cx.now - from;
                }
            }
            if let Some(t) = brought {
                self.fab.run_dsp(t);
                self.upto = t;
                self.fab.ahead_dues();
                continue;
            }
            let Some((t, word)) = voice else { break };
            self.hears(word);
            self.fab.ahead_phase(t);
            self.heard += 1;
        }
        if at.hears
            && let Some(&(_, word)) = self.voices.get(self.heard as usize)
        {
            self.hears(word);
            let _ = self.fab.cx.fx.take_touched();
        }
        self.fab.run_dsp(at.ran);
        if self.fab.d.side.s.asleep {
            // an event of its own blocks had its phase in time, also one the machine has no note of
            let to = at.phase.map_or(at.done, |p| p.0);
            self.fab
                .dsp_catches_up(at.owed.map_or(to, |t| to.min(Time(t.0.max(1) - 1))));
        }
        if let Some((t, n @ 1..)) = at.phase {
            self.fab.cx.now = t.0;
            self.fab.ahead_turns(t, n);
        }
        self.fab.holds = Time::NEVER;
        debug_assert!(self.fab.stop.is_none(), "the way back ends where the machine is");
    }

    /// A copy of the fabric as it is.
    fn point(&mut self) {
        let f = &mut *self.fab;
        let Some(core) = f.dsp.as_deref() else { return };
        let mut ram = self.spare.pop().unwrap_or_default();
        ram.clear();
        ram.extend_from_slice(f.stores.bytes(f.dsp_ram));
        self.points.push_back(Point {
            now: Time(f.cx.now),
            ran: self.upto,
            voices: self.heard,
            core: core.save(),
            side: f.d.side.as_ref().clone(),
            mailbox: f.d.mailbox.clone(),
            idle: f.d.clkm.dsp_idle,
            clocks: f.d.kept[DSP_CLKM].clone(),
            mcbsps: f.d.mcbsps.clone(),
            mcsis: f.d.mcsis.as_ref().clone(),
            counts: *f.cx.fx.counters(),
            has_rom: f.dsp_has_rom,
            wrote: f.dsp_dma_wrote.clone(),
            ram,
            olds: f.log.as_deref().map_or((0, 0), Log::olds),
        });
        self.awake = 0;
        self.work.points += 1;
    }

    /// The fabric is as the last point has it.
    fn restore(&mut self) {
        let Some(p) = self.points.back() else { return };
        let f = &mut *self.fab;
        if let Some(l) = f.log.as_deref_mut() {
            (l.open, l.fixed, l.moves, l.reached) = (None, None, None, false);
            l.run.clear();
            l.phases.clear();
            let (n, bytes) = ((p.olds.0 - l.gone.0) as usize, (p.olds.1 - l.gone.1) as usize);
            let mut end = l.old_bytes.len();
            for &(at, len) in l.old[n..].iter().rev() {
                let ((store, at), len) = (placed(at), len as usize);
                end -= len;
                if let Some(to) = f.stores.bytes_mut(store).get_mut(at as usize..at as usize + len) {
                    let was = &l.old_bytes[end..end + len];
                    let of = |n: usize| piece(place(store, at + n as u32));
                    l.turned |= was != to && (l.code.contains(&of(0)) || l.code.contains(&of(len - 1)));
                    to.copy_from_slice(was);
                }
            }
            l.old.truncate(n);
            l.old_bytes.truncate(bytes);
        }
        let mut wrote = Vec::new();
        let ram = f.stores.bytes_mut(f.dsp_ram);
        for (n, (to, from)) in ram.chunks_mut(PIECE).zip(p.ram.chunks(PIECE)).enumerate() {
            if to != from {
                to.copy_from_slice(from);
                wrote.push((n * PIECE) as u32);
            }
        }
        if let Some(core) = f.dsp.as_deref_mut() {
            core.restore(&p.core);
            for lo in wrote {
                core.invalidate(lo, lo + PIECE as u32);
            }
        }
        *f.d.side = p.side.clone();
        f.d.mailbox = p.mailbox.clone();
        f.d.clkm.dsp_idle = p.idle;
        f.d.kept[DSP_CLKM] = p.clocks.clone();
        f.d.mcbsps.clone_from(&p.mcbsps);
        (*f.d.mcsis).clone_from(&p.mcsis);
        f.d.asked.requests.clear();
        f.d.asked.dsp_bite = false;
        f.cx.drain(&mut Nothing);
        f.cx.drain_diags(|_| ());
        *f.cx.fx.counters_mut() = p.counts;
        f.dsp_has_rom = p.has_rom;
        f.dsp_dma_wrote.extend_from_slice(&p.wrote);
        f.dsp_missed = None;
        f.stop = None;
        f.late.unwatched();
        f.rows_forget();
        (f.cx.now, f.cx.steps) = (p.now.0, p.now.0 / crate::TIME_BASE.ticks_per_step());
        (self.heard, self.upto) = (p.voices, p.ran);
        f.ahead_dues();
        self.decodes_anew();
    }

    // --- on ------------------------------------------------------------------------------------------------------

    /// Runs on to `to`, as beside a sleeping MPU.
    pub(crate) fn runs(&mut self, to: Time, out: &mut Vec<u32>) {
        while self.goes_on() && self.fab.cx.now < to.0 {
            let from = self.fab.cx.now;
            self.stride(to);
            if !self.fab.d.side.s.asleep {
                self.awake += self.fab.cx.now - from;
            }
            self.tells(out);
            let last = self.points.back().map_or(Time::ZERO, |p| p.now);
            let most = if self.fab.d.side.s.asleep { WAITS } else { AWAKE };
            if self.goes_on() && (self.awake > most || self.fab.cx.now - last.0 > APART) {
                self.point();
            }
        }
    }

    /// The machine's MPU is at `to` with an access to a block both reach: every bundle that starts before it runs.
    pub(crate) fn needs(&mut self, to: Time, out: &mut Vec<u32>) {
        if to.0 > self.fab.cx.now + 1 {
            self.runs(Time(to.0 - 1), out);
        }
        if self.goes_on() {
            self.brought.push((self.heard, to));
            self.fab.run_dsp(to);
            // the phases may be past that: beside a core that went to wait, its blocks' work up to there is next
            self.fab.dsp_catches_up(Time(self.fab.cx.now));
            self.upto = self.upto.max(to);
            if let Some(l) = self.fab.log.as_deref_mut() {
                l.close();
            }
            self.fab.ahead_dues();
            self.tells(out);
        }
    }

    /// A frame of the voice bus begins at `now` with `word`, the machine's time this fabric's.
    pub(crate) fn voice(&mut self, now: Time, word: u16, out: &mut Vec<u32>) {
        if self.misses {
            return;
        }
        self.voices.push((now, word));
        if self.halted {
            return;
        }
        self.hears(word);
        self.fab.ahead_phase(now);
        if let Some(l) = self.fab.log.as_deref_mut() {
            l.close();
        }
        self.upto = self.upto.max(now);
        self.heard += 1;
        self.tells(out);
    }

    /// The machine's phase at `now` comes later than one here would, or its DSP was brought to its very time (`hard`): the
    /// bundles before it run with no other phase, then it does.
    pub(crate) fn meets(&mut self, now: Time, hard: bool, out: &mut Vec<u32>) {
        let f = &mut *self.fab;
        if hard {
            f.run_dsp(now);
        } else {
            f.dsp_catches_up(now);
        }
        if let Some(l) = f.log.as_deref_mut() {
            l.close();
        }
        if f.stop.is_none() {
            f.ahead_phase(now);
            if let Some(l) = f.log.as_deref_mut() {
                l.close();
            }
        }
        self.upto = self.upto.max(if hard { now } else { Time(now.0 / BEAT * BEAT) });
        self.tells(out);
        if self.goes_on() {
            // a way back to after this phase cannot go by the dues alone: they have it at another time
            self.point();
        }
    }

    /// The machine has come to `at`: nobody goes back further.
    pub(crate) fn passed(&mut self, at: Place) {
        while let Some(p) = self.points.get(1)
            && p.now <= at.done
            && p.ran <= at.ran
            && p.voices <= at.voices
        {
            if let Some(p) = self.points.pop_front() {
                self.spare.push(p.ram);
            }
        }
        if let Some((olds, ran)) = self.points.front().map(|p| (p.olds, p.ran)) {
            self.log().forget(olds);
            let gone = self.brought.partition_point(|b| b.1 <= ran);
            self.brought.drain(..gone);
        }
    }

    fn hears(&mut self, word: u16) {
        let f = &mut *self.fab;
        let mut words = [0; ngfxe_ip_omap::omap1::mcsi::CHANNELS];
        words[0] = word;
        let counts = *f.cx.fx.counters();
        let _ = f.d.mcsis[VOICE].come(Time(f.cx.now), crate::REFERENCE, words, &mut f.cx.fx);
        f.cx.fx.touch();
        f.drain();
        *f.cx.fx.counters_mut() = counts;
    }

    fn stride(&mut self, to: Time) {
        let f = &mut *self.fab;
        let t = f.dsp_alone(to.min(Time(f.cx.now + STRIDE)));
        if let Some(l) = f.log.as_deref_mut() {
            l.close();
        }
        if f.stop.is_none() {
            f.ahead_phase(t);
            if let Some(l) = f.log.as_deref_mut() {
                l.close();
            }
        }
        self.upto = self.upto.max(Time(t.0 / BEAT * BEAT));
    }

    /// Every bundle that starts before this ran; the next one starts then, where one does.
    fn ran(&self) -> Time {
        let f = &*self.fab;
        let side = &f.d.side;
        if !side.runs() || side.s.asleep || side.mmu.held() {
            return Time(f.cx.now);
        }
        f.dsp.as_deref().map_or(Time::ZERO, Lead3::local)
    }

    /// When its own blocks are next to work beside a core that waits, where a phase at that time is over already.
    fn owing(&self) -> Option<Time> {
        let f = &*self.fab;
        let side = &f.d.side;
        let core = f
            .dsp
            .as_deref()
            .filter(|_| side.runs() && (side.s.asleep || side.mmu.held()))?;
        Some(side.next_due().max(core.local())).filter(|t| t.0 <= f.cx.now)
    }

    /// The groups made since the last time, and how far they go. What a stop cut short is not told.
    fn tells(&mut self, out: &mut Vec<u32>) {
        let wants = self.log().wants;
        self.misses = wants.is_some();
        // a line for the log is the machine's to print
        self.halted = !self.misses && (self.fab.stop.is_some() || self.fab.cx.fx.has_diags());
        let (now, ran) = (Time(self.fab.cx.now), self.ran().max(self.upto));
        let lines = lines(&self.fab.d);
        let (halted, on) = (self.halted, self.goes_on());
        let l = self.log();
        l.close();
        if on {
            if core::mem::replace(&mut l.told, lines) != lines {
                let at = Log::head(
                    &mut l.phases,
                    Key {
                        kind: note::ENDS,
                        t: now,
                    },
                );
                l.phases.extend_from_slice(&[ran.0 as u32, (ran.0 >> 32) as u32, lines]);
                Log::ends(&mut l.phases, at, &mut l.made);
            }
            out.append(&mut l.run);
            out.append(&mut l.phases);
        }
        l.run.clear();
        l.phases.clear();
        if on {
            (self.front, self.told, self.owes) = ((now, ran), self.heard, self.owing());
        }
        if let Some(at) = wants {
            out.extend_from_slice(&[note::WANTS, 1, 0, 0, 0, at]);
            return;
        }
        let (now, ran) = self.front;
        let of = |on, flag| if on { flag } else { 0 };
        let sleeps = of(self.fab.d.side.s.asleep, note::SLEEPS);
        let at = Log::head(
            out,
            Key {
                kind: note::FRONT | of(halted, note::HALTED) | sleeps,
                t: now,
            },
        );
        out[at + 1] = 3;
        out.extend_from_slice(&[ran.0 as u32, (ran.0 >> 32) as u32, self.told]);
    }

    // --- over a line ---------------------------------------------------------------------------------------------

    /// The machine's memories are at the other end of a line.
    pub(crate) fn by_line(&mut self) {
        self.log().far = true;
    }

    /// Whether it may go on: it did not halt, and waits for nothing.
    pub(crate) const fn goes_on(&self) -> bool {
        !self.halted && !self.misses
    }

    /// Whether it waits for a page.
    pub(crate) const fn misses(&self) -> bool {
        self.misses
    }

    /// The voice bus' words since the DSP came are `voices`, and its core was `brought` forward among them.
    pub(crate) fn heard_all(&mut self, voices: &[(Time, u16)], brought: &[(u32, Time)]) {
        self.voices.clear();
        self.voices.extend_from_slice(voices);
        self.brought.clear();
        self.brought.extend_from_slice(brought);
    }

    /// The voice bus' words after those whose notes went out are `words`; one without a word is a time its core was to be
    /// brought to.
    pub(crate) fn hears_of(&mut self, words: impl Iterator<Item = (Time, Option<u16>)>) {
        self.voices.truncate(self.told as usize);
        for (t, word) in words {
            match word {
                Some(word) => self.voices.push((t, word)),
                None => self.brought.push((self.voices.len() as u32, t)),
            }
        }
    }

    /// Its time.
    pub(crate) fn now(&self) -> Time {
        Time(self.fab.cx.now)
    }

    /// The machine is past the phase at `done`: nobody goes back further.
    pub(crate) fn passed_by(&mut self, done: Time) {
        if self.points.get(1).is_some_and(|p| p.now <= done) {
            let voices = self.voices.partition_point(|v| v.0 < done) as u32;
            self.passed(Place {
                done,
                ran: Time(done.0 / BEAT * BEAT),
                voices,
                ..Place::default()
            });
        }
    }

    /// `bytes` of the machine's memories at `at`, in a page that is here.
    pub(crate) fn lays(&mut self, at: u32, bytes: &[u8]) {
        let (store, from) = placed(at);
        let from = from as usize;
        let f = &mut *self.fab;
        if let Some(to) = f.stores.bytes_mut(store).get_mut(from..from + bytes.len()) {
            if let Some(l) = f.log.as_deref_mut() {
                l.lays(at, to, bytes);
            }
            to.copy_from_slice(bytes);
        }
    }

    /// A page of theirs is here.
    pub(crate) fn page(&mut self, at: u32, page: &[u8]) {
        self.lays(at, page);
        let (store, at) = placed(at);
        *self.log().here(store, at as usize / PAGE) = true;
    }

    /// The DSP comes as it came to the far end of a line that is gone: `ram` as both had it then, the bytes it went out
    /// with and the voice bus' words since.
    pub(crate) fn comes_again(&mut self, ram: &[u8], bytes: &[u8]) {
        self.agreed.copy_from_slice(ram);
        self.fab.stores.bytes_mut(self.fab.dsp_ram).copy_from_slice(ram);
        self.comes(bytes);
    }

    /// The page at `at` it asked for is here: it goes back to where its notes end.
    pub(crate) fn has(&mut self, at: u32, page: &[u8]) {
        self.page(at, page);
        let ((done, ran), voices) = (self.front, self.told);
        self.voices.truncate(voices as usize);
        self.back(Place {
            done,
            ran,
            voices,
            owed: self.owes,
            ..Place::default()
        });
        self.upto = self.upto.max(ran);
        self.fab.ahead_dues();
        let told = lines(&self.fab.d);
        let l = self.log();
        (l.told, l.muted) = (told, false);
        self.unreads();
    }
}

/// Where effects that count for nobody go.
pub(crate) struct Nothing;

impl EffectSink for Nothing {
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
    fn bus_change(&mut self, _: BusChange) {}
}

/// The counts one by one.
pub(crate) const fn counts(c: &Counters) -> [u64; 8] {
    [
        c.n_defer_posted,
        c.n_defer_drained,
        c.n_unknown_reads,
        c.n_unknown_writes,
        c.n_ro_writes,
        c.n_wo_reads,
        c.n_reserved_access,
        c.n_invariant_fail,
    ]
}

// --- what crosses ------------------------------------------------------------------------------------------------

fn clock(v: &mut dyn Visitor, c: &mut Option<ClockDomain>) {
    let (mut num, mut den) = c.map_or((0, 0), |c| c.ratio());
    v.u64(&mut num);
    v.u64(&mut den);
    if v.loading() {
        *c = ClockDomain::new(num, den);
    }
}

/// The chip's blocks the DSP reaches, as bytes or from them, with their clocks.
fn blocks(v: &mut dyn Visitor, d: &mut Devs) {
    Visit::visit(&mut d.mailbox, v);
    Visit::visit(&mut d.kept[DSP_CLKM], v);
    v.bool(&mut d.clkm.dsp_idle);
    Visit::visit(&mut d.side.level2.handler, v);
    for m in &mut d.mcbsps {
        Visit::visit(m, v);
        clock(v, &mut m.clock);
        for c in [&mut m.far.bit, &mut m.far.tx, &mut m.far.rx] {
            clock(v, c);
        }
    }
    for m in &mut *d.mcsis {
        Visit::visit(m, v);
        clock(v, &mut m.clock);
    }
}

/// The DSP's own, as bytes or from them: its blocks, its core, its RAM as far as the other fabric has another one; where
/// that was laid.
fn home_bytes(v: &mut dyn Visitor, f: &mut Fab, blank: &mut Core, agreed: &mut [u8]) -> Vec<(u32, u32)> {
    let side = &mut *f.d.side;
    Visit::visit(&mut side.s, v);
    for m in &mut side.timers {
        Visit::visit(m, v);
    }
    Visit::visit(&mut side.watchdog, v);
    Visit::visit(&mut side.dma, v);
    Visit::visit(&mut side.hwe, v);
    for m in &mut side.kept {
        Visit::visit(m, v);
    }
    let mut its = side.clock;
    clock(v, &mut its);
    v.bool(&mut f.dsp_has_rom);
    if v.loading() {
        let (ckctl, idlect2) = clock_registers(&f.d);
        f.d.side.wire_clocks(its, ckctl, idlect2);
        (f.d.side.asks, f.d.side.twice) = (0, 0);
    }
    if let Some(core) = f.dsp.as_deref_mut() {
        if v.loading() {
            Processor::visit(blank, v);
            core.restore(&blank.save());
        } else {
            Processor::visit(core, v);
        }
    }
    let ram = f.stores.bytes_mut(f.dsp_ram);
    let mut wrote = Vec::new();
    if v.loading() {
        loop {
            let mut n = 0u32;
            v.u32(&mut n);
            let at = n as usize * PIECE;
            if n == u32::MAX || !v.ok() || at + PIECE > ram.len() {
                break;
            }
            v.raw(&mut ram[at..at + PIECE]);
            agreed[at..at + PIECE].copy_from_slice(&ram[at..at + PIECE]);
            wrote.push((at as u32, (at + PIECE) as u32));
        }
    } else {
        for (n, (is, was)) in ram.chunks_mut(PIECE).zip(agreed.chunks_mut(PIECE)).enumerate() {
            if is != was {
                v.u32(&mut (n as u32));
                v.raw(is);
                was.copy_from_slice(is);
            }
        }
        v.u32(&mut { u32::MAX });
    }
    wrote
}

/// The places of the blocks `f`'s translator made since `told` go along, those of its work where that has none.
fn blocks_go(v: &mut Saver, f: &Fab, told: &mut Option<usize>, most: usize) {
    let mut blocks = blocks_since(f, told, most);
    v.u32(&mut (blocks.len() as u32));
    v.raw(&mut blocks);
}

/// Those of the other fabric's come.
fn blocks_come(v: &mut Loader<'_>, f: &mut Fab) {
    let mut len = 0;
    v.u32(&mut len);
    let mut blocks = alloc::vec![0; (len as usize).min(v.remaining())];
    v.raw(&mut blocks);
    blocks_told(f, &blocks);
}

/// The DSP of the machine's fabric `f` as it goes to the second one, at a phase's end.
/// `cleared`: its core's decoded code was dropped since the second one last had it. `told`: the blocks it knows of. With
/// `ahead` it only makes these there.
pub(crate) fn gives(
    f: &mut Fab,
    (cleared, ahead): (bool, Option<&[u8]>),
    blank: &mut Core,
    agreed: &mut [u8],
    told: &mut Option<usize>,
    out: &mut Vec<u8>,
) {
    out.clear();
    let mut v = Saver::appending("two-cores", core::mem::take(out));
    v.u64(&mut { f.cx.now });
    v.bool(&mut { cleared });
    v.bool(&mut { f.dsp_leaves_out });
    Visit::visit(&mut f.d.side.mmu, &mut v);
    Visit::visit(&mut f.d.kept[crate::map::TRAFFIC], &mut v);
    blocks(&mut v, &mut f.d);
    let _ = home_bytes(&mut v, f, blank, agreed);
    if let Some(names) = ahead {
        // counts them
        *told = None;
        let _ = blocks_since(f, told, 0);
        v.u32(&mut (names.len() as u32));
        v.raw(&mut names.to_vec());
    } else {
        blocks_go(&mut v, f, told, BLOCKS);
    }
    *out = v.finish().unwrap_or_default();
}

/// The chip's blocks as the machine's fabric `f` has them, for [`Ahead::goes_from`].
pub(crate) fn tells_blocks(f: &mut Fab, out: &mut Vec<u8>) {
    let mut v = Saver::appending("two-cores", core::mem::take(out));
    blocks(&mut v, &mut f.d);
    *out = v.finish().unwrap_or_default();
}

/// The DSP as [`Ahead::home`] gave it, taken into the machine's fabric.
pub(crate) fn takes(f: &mut Fab, blank: &mut Core, agreed: &mut [u8], bytes: &[u8]) {
    let mut v = Loader::new("two-cores", bytes);
    let mut flushed = false;
    v.bool(&mut flushed);
    let mut more = [0; 8];
    for n in &mut more {
        v.u64(n);
    }
    let (asks, twice) = (f.d.side.asks, f.d.side.twice);
    let swapped = f.d.side.s.swapped;
    let wrote = home_bytes(&mut v, f, blank, agreed);
    blocks_come(&mut v, f);
    debug_assert!(v.remaining() == 0 && v.into_error().is_none(), "a DSP's bytes");
    (f.d.side.asks, f.d.side.twice) = (asks, twice);
    f.d.side.s.swapped = swapped;
    let c = f.cx.fx.counters_mut();
    for (n, more) in [
        &mut c.n_defer_posted,
        &mut c.n_defer_drained,
        &mut c.n_unknown_reads,
        &mut c.n_unknown_writes,
        &mut c.n_ro_writes,
        &mut c.n_wo_reads,
        &mut c.n_reserved_access,
        &mut c.n_invariant_fail,
    ]
    .into_iter()
    .zip(more)
    {
        *n = n.wrapping_add(more);
    }
    if let Some(core) = f.dsp.as_deref_mut() {
        for (lo, hi) in wrote {
            core.invalidate(lo, hi);
        }
        if flushed {
            core.flush_code();
        }
    }
}
