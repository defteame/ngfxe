// SPDX-License-Identifier: MPL-2.0

//! Where the DSP's second fabric ([`crate::ahead`]) runs: by turns on the machine's own thread, or at the far end of a
//! line ([`ngfxe_emu_core::line`]) on a processor core the host lends, in memory of its own.
//!
//! **The line.** The notes come down as they are made, words in groups. What the machine asks goes up as orders, one at
//! a time ([`START`] and on); how far the second fabric may run goes up as a word it looks at between two strides. It
//! runs on by itself up to there; the machine waits where it needs a note that is not there yet.
//!
//! **Its memory.** It has the pages outside the subsystem that its DSP reached, no others. For one it has not it goes
//! back to where its notes end and asks. The machine keeps each page as the second fabric has it ([`Lined::pages`]), and
//! tells it at each start what stands otherwise now. What changes while the DSP is out it does not hear: the read's note
//! shows it.
//!
//! **A far end that is gone** takes the DSP with it. The machine has what it went out with, and what the pages and the
//! voice bus had since: from there it is made again on the machine's own thread ([`Lined::again`]).

use alloc::boxed::Box;
use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::Time;
use ngfxe_emu_core::build::Spawner;
use ngfxe_emu_core::line::{FarLine, Look, NearLine, Until};

use crate::ahead::{Ahead, PAGE, Place, note, placed};
use crate::dsp_run::BEAT;

/// The first byte of the order that has a second fabric made; the others of `ngfxe_assembly`'s service are its
/// neighbours.
pub const MAKE: u8 = 9;
/// The DSP goes out: how far it may run, the pieces of its pages that stand otherwise, what it goes out with.
const START: u8 = 1;
/// It comes home as it was at a place: its bytes are awaited.
const HOME: u8 = 2;
/// A frame of the voice bus begins, its time and its word.
const VOICE: u8 = 3;
/// Every bundle that starts before a time.
const NEEDS: u8 = 4;
/// A page it asked for.
const HERE: u8 = 5;
/// The service ends.
const END: u8 = 6;
/// It goes on from a place it is past: the place, how far it may run, the machine's phase under way there, the pieces, the
/// chip's blocks.
const BACK: u8 = 7;
/// The translator is to make its blocks, for a DSP that stays home as yet: the pieces that moved, and what it would go out
/// with.
const BLOCKS: u8 = 8;

/// Words an item takes on the ring.
const ITEM: usize = ngfxe_subsys_lead3::line::ITEM_WORDS;
/// Words taken from it at a time.
const TAKE: usize = ITEM << 10;
/// A piece of a page that goes over when a byte of it moved.
const PIECE: usize = 256;
/// The phone's time the second fabric runs between two looks at the line.
const STRIDE: u64 = 20 * BEAT;
/// Times the machine says how far it is between two questions whether the far end's core is still free.
const TELLS: u32 = 64;
/// The most pages of code that go there ahead of the DSP at a time.
const CODE: u32 = 256;
/// The work that is told of at a time, in the host's nanoseconds.
const TOLD: u64 = 20_000;
/// How long the far end looks for something to do before it sleeps: a frame of the voice bus comes every 125 us, and the
/// host takes some tens of microseconds to wake a core.
const LOOKS: u64 = 200_000;

/// The second fabric, where it runs.
pub(crate) enum Far {
    /// By turns, on the machine's thread.
    Turns(Box<Ahead>),
    /// At the far end of a line.
    Line(Box<Lined>),
}

/// The machine's end of the line.
pub(crate) struct Lined {
    line: Box<dyn NearLine>,
    made: bool,
    /// Nothing comes from the far end any more.
    gone: bool,
    /// The pages the second fabric has, as it has them.
    pages: Pages,
    words: Vec<u32>,
    bytes: Vec<u8>,
    /// How far the second fabric may run, as it was last told.
    told: Time,
    tells: u32,
    /// The core is no longer the DSP's.
    taken: bool,
    /// The blocks the second fabric's translator was told of ahead of the DSP are made.
    ready: bool,
    /// What the DSP went out with; since then, what stood in the pages where something was written, places and lengths and
    /// the bytes, and the voice bus' words.
    start: Vec<u8>,
    was: Vec<(u32, u32)>,
    was_bytes: Vec<u8>,
    voices: Vec<(Time, u16)>,
    /// The times its core was to be brought to, each with how many of those words came before.
    brought: Vec<(u32, Time)>,
    /// ... and the orders that sent it back.
    backs: Vec<Vec<u8>>,
    pub(crate) work: LineWork,
}

/// The machine's phase that is under way where the DSP goes on, and whether the DSP was brought to its very time.
pub(crate) type Meets = Option<(Time, bool)>;

/// Pages by their places ([`crate::ahead::place`]).
type Pages = BTreeMap<u32, Box<[u8]>>;

/// `f` on each piece of `len` bytes at `at` that lies in one of `pages`, with the piece's place among them.
fn pieces(pages: &mut Pages, at: u32, len: usize, mut f: impl FnMut(&mut [u8], usize)) {
    let mut done = 0;
    while done < len {
        let to = at as usize + done;
        let n = (PAGE - to % PAGE).min(len - done);
        if let Some(page) = pages.get_mut(&((to - to % PAGE) as u32)) {
            f(&mut page[to % PAGE..to % PAGE + n], done);
        }
        done += n;
    }
}

/// Whether `a` and `b` hold the same bytes, looked at by words: on WebAssembly the slices' own comparison takes one byte
/// after another, and the machine asks this of every page the second fabric has, hundreds of times a second.
fn same(a: &[u8], b: &[u8]) -> bool {
    let ((many, rest), (as_many, others)) = (a.as_chunks::<64>(), b.as_chunks::<64>());
    many.len() == as_many.len()
        && rest == others
        && many.iter().zip(as_many).all(|(a, b)| {
            let words = a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0);
            words.fold(0, |d, (a, b)| d | (u64::from_ne_bytes(*a) ^ u64::from_ne_bytes(*b))) == 0
        })
}

/// What the line carried, for the report.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct LineWork {
    /// Times the machine waited, how long in nanoseconds, and how long of it for the DSP to come home.
    pub(crate) waits: (u64, u64, u64),
    /// The time the second fabric ran, in nanoseconds, and its core, in the phone's ticks.
    pub(crate) ran: (u64, u64),
    /// Orders, their bytes, and the pages asked for.
    pub(crate) orders: (u64, u64, u64),
    /// The second fabric's own: the copies it kept, the phone's time it ran again.
    pub(crate) points: u64,
    pub(crate) again: u64,
    /// ... and the blocks its translator had once it made those it was told of.
    pub(crate) blocks: u32,
}

impl Lined {
    /// Has a second fabric made at the far end of `line` as `make` says ([`made_of`]).
    pub(crate) fn new(mut line: Box<dyn NearLine>, make: &[u8]) -> Lined {
        // handed over once the last order of an earlier service is taken: nothing of that one's comes after
        line.order(make);
        let mut words = alloc::vec![0; TAKE];
        let mut last = [0; ITEM];
        loop {
            let n = line.take(&mut words, false);
            if n < ITEM {
                break;
            }
            last.copy_from_slice(&words[n - ITEM..n]);
        }
        Lined {
            line,
            made: last == MADE,
            gone: false,
            pages: Pages::new(),
            words,
            bytes: Vec::new(),
            told: Time::ZERO,
            tells: 0,
            taken: false,
            ready: false,
            start: Vec::new(),
            was: Vec::new(),
            was_bytes: Vec::new(),
            voices: Vec::new(),
            brought: Vec::new(),
            backs: Vec::new(),
            work: LineWork::default(),
        }
    }

    /// Whether the second fabric is made, awaited with `wait`; `None` where the far end is gone.
    pub(crate) fn made(&mut self, wait: bool) -> Option<bool> {
        if !self.made && !self.gone {
            let mut words = Vec::new();
            let _ = self.pull(&mut words, wait);
            self.made = words.chunks_exact(ITEM).any(|w| w == MADE);
        }
        (!self.gone).then_some(self.made)
    }

    /// The host's time.
    pub(crate) fn clock(&mut self) -> u64 {
        self.line.clock()
    }

    /// Whether the far end is there.
    pub(crate) const fn lives(&self) -> bool {
        !self.gone
    }

    /// The second fabric's core ran for `ticks`, which took `took` nanoseconds.
    pub(crate) fn worth(&mut self, ticks: u32, took: u32) {
        let ran = &mut self.work.ran;
        *ran = (ran.0 + u64::from(took), ran.1 + u64::from(ticks));
    }

    /// Whether the core is no longer the DSP's, as last asked.
    pub(crate) const fn taken(&self) -> bool {
        self.taken
    }

    /// Whether the host has a core for the DSP now.
    pub(crate) fn free(&mut self) -> bool {
        (self.tells, self.taken) = (0, false);
        self.line.free()
    }

    /// Whether the host's processors have time to spare for the DSP's work, as far as that is known.
    pub(crate) fn room(&mut self) -> Option<bool> {
        self.line.room()
    }

    fn orders(&mut self) {
        let o = &mut self.work.orders;
        (o.0, o.1) = (o.0 + 1, o.1 + self.bytes.len() as u64);
        self.line.order(&self.bytes);
    }

    fn order(&mut self, kind: u8) -> &mut Vec<u8> {
        self.bytes.clear();
        self.bytes.push(kind);
        &mut self.bytes
    }

    /// The DSP goes out as `start` has it, the machine's memories as they stand, to `to` at most.
    pub(crate) fn starts(&mut self, stores: &Stores, start: &[u8], now: Time, to: Time) {
        let mut b = core::mem::take(&mut self.bytes);
        b.clear();
        b.push(START);
        b.extend_from_slice(&to.0.to_le_bytes());
        self.moved(stores, &mut b);
        b.extend_from_slice(start);
        self.bytes = b;
        self.start.clear();
        self.start.extend_from_slice(start);
        self.was.clear();
        self.was_bytes.clear();
        self.voices.clear();
        self.brought.clear();
        self.backs.clear();
        self.told = to;
        self.line.passed(now.0 as u32, to.0 as u32);
        self.orders();
    }

    /// The second fabric's translator makes the blocks it is told of in `start`, the DSP as it goes out, which stays here;
    /// the machine's memories as they stand in `stores`, with the pages `code` of them, which it has from now on.
    pub(crate) fn makes(&mut self, stores: &Stores, start: &[u8], code: &BTreeSet<u32>) {
        let mut b = core::mem::take(&mut self.bytes);
        b.clear();
        b.push(BLOCKS);
        self.moved(stores, &mut b);
        let (n, mut pages) = (b.len(), 0u32);
        b.extend_from_slice(&[0; 4]);
        for &at in code {
            let (store, from) = placed(at);
            let from = from as usize;
            if pages < CODE
                && let Entry::Vacant(e) = self.pages.entry(at)
                && let Some(page) = stores.bytes(store).get(from..from + PAGE)
            {
                e.insert(page.into());
                b.extend_from_slice(&at.to_le_bytes());
                b.extend_from_slice(page);
                pages += 1;
            }
        }
        b[n..n + 4].copy_from_slice(&pages.to_le_bytes());
        b.extend_from_slice(start);
        self.bytes = b;
        self.ready = false;
        self.orders();
    }

    /// Whether it made them, awaited with `wait`.
    pub(crate) fn ready(&mut self, wait: bool) -> bool {
        if !self.ready && !self.gone {
            let mut words = Vec::new();
            let _ = self.pull(&mut words, wait);
            let last = ITEM - 1;
            if let Some(w) = words.chunks_exact(ITEM).find(|w| w[..last] == READY[..last]) {
                (self.ready, self.work.blocks) = (true, w[last]);
            }
        }
        self.ready
    }

    /// The pieces of the pages that stand otherwise in the machine's `stores` now go to the end of `b`.
    fn moved(&mut self, stores: &Stores, b: &mut Vec<u8>) {
        let n = b.len();
        b.extend_from_slice(&[0; 4]);
        let mut pieces = 0u32;
        for (&at, has) in &mut self.pages {
            let (store, from) = placed(at);
            let is = stores.bytes(store).get(from as usize..from as usize + has.len());
            let Some(is) = is.filter(|is| !same(is, has)) else {
                continue;
            };
            for (k, (is, has)) in is.chunks(PIECE).zip(has.chunks_mut(PIECE)).enumerate() {
                if !same(is, has) {
                    let at = at + (k * PIECE) as u32;
                    self.was.push((at, PIECE as u32));
                    self.was_bytes.extend_from_slice(has);
                    b.extend_from_slice(&at.to_le_bytes());
                    b.extend_from_slice(is);
                    has.copy_from_slice(is);
                    pieces += 1;
                }
            }
        }
        b[n..n + 4].copy_from_slice(&pieces.to_le_bytes());
    }

    /// The DSP goes on from `at`, the machine's memories as they stand and the chip's blocks as in `blocks`, to `to` at
    /// most. What the line has up to the next [`note::BACK`] is of the way it left.
    pub(crate) fn goes_back(&mut self, stores: &Stores, at: Place, meets: Meets, blocks: &[u8], to: Time) {
        let mut b = core::mem::take(&mut self.bytes);
        b.clear();
        b.push(BACK);
        place_goes(&mut b, at);
        b.extend_from_slice(&to.0.to_le_bytes());
        let (now, hard) = meets.unwrap_or((Time::NEVER, false));
        b.extend_from_slice(&now.0.to_le_bytes());
        b.push(u8::from(hard));
        self.moved(stores, &mut b);
        b.extend_from_slice(blocks);
        self.backs.push(b.clone());
        self.bytes = b;
        self.told = to;
        self.line.passed(at.done.0 as u32, to.0 as u32);
        self.orders();
    }

    /// The DSP comes home as it was at `at`: its bytes in `out`. False where they never come.
    pub(crate) fn home(&mut self, at: Place, out: &mut Vec<u8>) -> bool {
        place_goes(self.order(HOME), at);
        let from = self.line.clock();
        self.orders();
        self.line.body(out);
        self.waited(from, true);
        self.gone |= out.len() < 16;
        if self.gone {
            return false;
        }
        // what is on the ring has no taker any more
        while self.line.take(&mut self.words, false) != 0 {}
        let end = out.len() - 16;
        let n = |b: &[u8]| b.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b));
        (self.work.points, self.work.again) = (n(&out[end..end + 8]), n(&out[end + 8..]));
        out.truncate(end);
        true
    }

    fn waited(&mut self, from: u64, home: bool) {
        let ns = self.line.clock().saturating_sub(from);
        let w = &mut self.work.waits;
        *w = (w.0 + 1, w.1 + ns, w.2 + if home { ns } else { 0 });
    }

    /// The DSP as it was at `at`, the far end gone: made again on `a` from where it went out, the subsystem's memory
    /// `ram` then. What [`Lined::home`] has in `out`.
    pub(crate) fn again(mut self, a: &mut Ahead, ram: &[u8], at: Place, out: &mut Vec<u8>) {
        a.by_line();
        let mut end = self.was_bytes.len();
        for &(at, len) in self.was.iter().rev() {
            let len = len as usize;
            end -= len;
            let was = &self.was_bytes[end..end + len];
            pieces(&mut self.pages, at, len, |page, n| {
                page.copy_from_slice(&was[n..n + page.len()])
            });
        }
        for (&at, page) in &self.pages {
            a.page(at, page);
        }
        a.comes_again(ram, &self.start);
        for back in &self.backs {
            a.heard_all(&self.voices, &self.brought);
            let _ = goes_back(a, &mut Read(&back[1..]), &mut Vec::new());
        }
        a.heard_all(&self.voices, &self.brought);
        a.home(at, out);
    }

    /// A frame of the voice bus begins at `now` with `word`, every phase up to `done` over; from there the second fabric
    /// may run to `to`.
    pub(crate) fn voice(&mut self, done: Time, now: Time, word: u16, to: Time) {
        self.voices.push((now, word));
        let b = self.order(VOICE);
        b.extend_from_slice(&now.0.to_le_bytes());
        b.extend_from_slice(&word.to_le_bytes());
        self.orders();
        self.tells(done, to);
    }

    /// Every bundle that starts before `to` is to run.
    pub(crate) fn needs(&mut self, to: Time) {
        self.brought.push((self.voices.len() as u32, to));
        self.order(NEEDS).extend_from_slice(&to.0.to_le_bytes());
        self.orders();
    }

    /// The second fabric's page `at`, which it asked for, as it stands in the machine's `stores`.
    pub(crate) fn here(&mut self, stores: &Stores, at: u32) {
        let (store, from) = placed(at);
        let from = from as usize;
        let page = stores.bytes(store).get(from..from + PAGE).unwrap_or(&[]);
        let b = self.order(HERE);
        b.extend_from_slice(&at.to_le_bytes());
        b.extend_from_slice(page);
        if !page.is_empty() {
            self.pages.insert(at, page.into());
        }
        self.work.orders.2 += 1;
        self.orders();
    }

    /// `bytes` stand at `at` on both sides now, by a note carried out or taken back.
    pub(crate) fn lays(&mut self, at: u32, bytes: &[u8]) {
        let (was, was_bytes) = (&mut self.was, &mut self.was_bytes);
        pieces(&mut self.pages, at, bytes.len(), |page, n| {
            was.push((at + n as u32, page.len() as u32));
            was_bytes.extend_from_slice(page);
            page.copy_from_slice(&bytes[n..n + page.len()]);
        });
    }

    /// The `len` bytes at `at` may be others there than is known here: they go over at the next start.
    pub(crate) fn doubts(&mut self, at: u32, len: usize) {
        let (was, was_bytes) = (&mut self.was, &mut self.was_bytes);
        pieces(&mut self.pages, at, len, |page, n| {
            was.push((at + n as u32, page.len() as u32));
            was_bytes.extend_from_slice(page);
            page.iter_mut().for_each(|b| *b = !*b);
        });
    }

    /// Every phase up to `done` is over, and the second fabric may run to `to`.
    pub(crate) fn tells(&mut self, done: Time, to: Time) {
        self.told = to;
        self.line.passed(done.0 as u32, to.0 as u32);
        self.tells += 1;
        if self.tells >= TELLS && !self.free() {
            self.taken = true;
        }
    }

    /// How far the second fabric may run, as it was last told.
    pub(crate) const fn told(&self) -> Time {
        self.told
    }

    /// The words that have come go to the end of `out`; with `wait`, some. False where none come any more.
    pub(crate) fn pull(&mut self, out: &mut Vec<u32>, wait: bool) -> bool {
        let from = if wait { self.line.clock() } else { 0 };
        let mut n = self.line.take(&mut self.words, wait);
        if wait {
            self.waited(from, false);
            self.gone |= n == 0;
        }
        while n != 0 {
            out.extend_from_slice(&self.words[..n]);
            if n < self.words.len() {
                break;
            }
            n = self.line.take(&mut self.words, false);
        }
        !self.gone
    }
}

impl Drop for Lined {
    fn drop(&mut self) {
        if !self.gone {
            self.order(END);
            // nobody waits for a far end that stands still
            let _ = self.line.last(&self.bytes);
        }
    }
}

/// The item that says the second fabric is made.
const MADE: [u32; ITEM] = [note::MADE, 1, 0x6E67_6678, 0x6F6D_6170, 0, 0];

/// The item that says its translator made the blocks it was told of, but for how many it has.
const READY: [u32; ITEM] = [note::READY, 1, 0x6E67_6678, 0x6F6D_6170, 0, 0];

/// The order that has a second fabric made beside `sdram` bytes of memory, its DSP's code translated or not
/// ([`crate::beside::Ways::xlat`]).
pub(crate) fn made_of(sdram: u32, quiet: bool, late: bool, xlat: Option<bool>) -> Vec<u8> {
    let mut b = alloc::vec![MAKE];
    b.extend_from_slice(&sdram.to_le_bytes());
    b.extend_from_slice(&[quiet, late, xlat.is_some(), xlat == Some(true)].map(u8::from));
    b
}

/// The far end's reader of an order's bytes.
struct Read<'b>(&'b [u8]);

impl<'b> Read<'b> {
    fn take(&mut self, n: usize) -> &'b [u8] {
        let (a, b) = self.0.split_at(n.min(self.0.len()));
        self.0 = b;
        a
    }
    fn n(&mut self, bytes: usize) -> u64 {
        self.take(bytes).iter().rev().fold(0, |n, b| n << 8 | u64::from(*b))
    }
}

/// `at` in an order's bytes.
fn place_goes(b: &mut Vec<u8>, at: Place) {
    b.extend_from_slice(&at.done.0.to_le_bytes());
    b.extend_from_slice(&at.ran.0.to_le_bytes());
    b.extend_from_slice(&at.voices.to_le_bytes());
    let (t, n) = at.phase.unwrap_or((Time::NEVER, 0));
    b.push(u8::from(at.hears));
    b.extend_from_slice(&t.0.to_le_bytes());
    b.extend_from_slice(&n.to_le_bytes());
    b.extend_from_slice(&at.owed.unwrap_or(Time::NEVER).0.to_le_bytes());
}

/// The place there.
fn place_comes(b: &mut Read<'_>) -> Place {
    let (done, ran, voices) = (Time(b.n(8)), Time(b.n(8)), b.n(4) as u32);
    let (hears, t, n) = (b.n(1) != 0, Time(b.n(8)), b.n(4) as u32);
    let owed = Time(b.n(8));
    Place {
        done,
        ran,
        voices,
        hears,
        phase: (t != Time::NEVER).then_some((t, n)),
        owed: (owed != Time::NEVER).then_some(owed),
    }
}

/// The pieces of the machine's memories in an order's bytes are laid.
fn lays(a: &mut Ahead, b: &mut Read<'_>) {
    for _ in 0..b.n(4) {
        let at = b.n(4) as u32;
        a.lays(at, b.take(PIECE));
    }
}

/// The DSP goes on from a place it is past, as [`BACK`]'s bytes have it: how far it may run.
fn goes_back(a: &mut Ahead, b: &mut Read<'_>, words: &mut Vec<u32>) -> Time {
    let at = place_comes(b);
    let to = Time(b.n(8));
    let (now, hard) = (Time(b.n(8)), b.n(1) != 0);
    a.returns(at);
    lays(a, b);
    a.goes_from(at.phase.map(|p| p.0), b.0);
    if now != Time::NEVER {
        a.meets(now, hard, words);
    }
    to
}

/// An order that waits, or whose work a page that is not here cut short.
#[derive(Copy, Clone)]
enum Todo {
    Needs(Time),
    Voice(Time, u16),
}

/// The far end.
struct Service {
    ahead: Box<Ahead>,
    /// The DSP is here.
    out: bool,
    /// Its translator makes blocks for a DSP that is not here yet.
    makes: bool,
    limit: Time,
    /// The words made and not yet on the line, from `sent` on.
    words: Vec<u32>,
    sent: usize,
    todo: VecDeque<Todo>,
    /// The time the core ran since the last word about it, in the phone's ticks, and the host's time it took.
    worth: (u64, u64),
}

/// One service at the far end of `l`, whose first order `make` is read already: a second fabric made and run until the
/// machine ends it. False where none can be made. Its translator's blocks are made on `spawn`'s threads.
pub fn serve(l: &mut dyn FarLine, make: &[u8], spawn: Option<&Spawner>) -> bool {
    let Some((&MAKE, make)) = make.split_first() else {
        return false;
    };
    let mut b = Read(make);
    let sdram = b.n(4) as u32;
    let [quiet, late, xlat, jumps] = [(); 4].map(|()| b.n(1) != 0);
    let Some(mut ahead) = crate::beside::second(sdram, quiet, late) else {
        return false;
    };
    ahead.by_line();
    if xlat {
        crate::dsp_xlat::second_xlat(&mut ahead.fab, spawn, jumps);
    }
    let mut s = Service {
        ahead,
        out: false,
        makes: false,
        limit: Time::ZERO,
        words: MADE.to_vec(),
        sent: 0,
        todo: VecDeque::new(),
        worth: (0, 0),
    };
    let mut order = Vec::new();
    let mut idle = None;
    loop {
        s.puts(l);
        // what the machine says after an order is for after it
        let k = l.look();
        if k.order {
            l.order(&mut order);
            if !s.takes(l, &order) {
                return true;
            }
        } else if !s.goes(l, k) {
            let now = l.clock();
            if now.saturating_sub(*idle.get_or_insert(now)) > LOOKS {
                l.rest(s.until());
            } else {
                (0..8).for_each(|_| core::hint::spin_loop());
            }
            continue;
        }
        idle = None;
    }
}

/// The time nearest to `near` whose low word is `low`.
const fn whole(near: Time, low: u32) -> Time {
    Time(
        near.0
            .wrapping_add_signed(low.wrapping_sub(near.0 as u32) as i32 as i64),
    )
}

impl Service {
    /// What it rests for.
    fn until(&self) -> Until {
        if self.sent < self.words.len() {
            Until::Room
        } else if self.out && self.ahead.goes_on() {
            Until::Step((self.limit.0 as u32).wrapping_add(1))
        } else {
            Until::Order
        }
    }

    fn puts(&mut self, l: &mut dyn FarLine) {
        if self.sent < self.words.len() {
            // whole items
            self.words.resize(self.words.len().next_multiple_of(ITEM), 0);
            self.sent += l.put(&self.words[self.sent..]);
        }
        if self.sent == self.words.len() {
            self.words.clear();
            self.sent = 0;
        }
    }

    /// Runs a stride where it may: whether it did.
    fn goes(&mut self, l: &mut dyn FarLine, k: Look) -> bool {
        if self.makes {
            self.makes = self.ahead.makes();
            if !self.makes {
                self.words.extend_from_slice(&READY[..ITEM - 1]);
                self.words.push(crate::dsp_xlat::blocks_here(&self.ahead.fab));
            }
            return true;
        }
        if !self.out || !self.ahead.goes_on() || !self.todo.is_empty() || self.sent < self.words.len() {
            return false;
        }
        self.limit = whole(self.limit, k.step);
        let now = self.ahead.now();
        if now >= self.limit {
            return false;
        }
        self.ahead.passed_by(whole(now, k.taken));
        let to = Time((now.0 + STRIDE).min(self.limit.0));
        self.works(l, |a, words| a.runs(to, words));
        true
    }

    /// Does what the orders ask for, as far as its pages go.
    fn does(&mut self, l: &mut dyn FarLine) {
        while !self.ahead.misses()
            && let Some(&next) = self.todo.front()
        {
            self.works(l, |a, words| match next {
                Todo::Needs(to) => a.needs(to, words),
                Todo::Voice(now, word) => {
                    a.runs(now, words);
                    a.voice(now, word, words);
                }
            });
            if !self.ahead.misses() {
                self.todo.pop_front();
            }
        }
    }

    /// `f`, its time taken.
    fn works(&mut self, l: &mut dyn FarLine, f: impl FnOnce(&mut Ahead, &mut Vec<u32>)) {
        let (from, woke) = (l.clock(), self.ahead.fab.dsp_woke);
        f(&mut self.ahead, &mut self.words);
        self.worth.0 += self.ahead.fab.dsp_woke - woke;
        self.worth.1 += l.clock().saturating_sub(from);
        if self.worth.1 > TOLD {
            let of = |n: u64| n.min(u64::from(u32::MAX)) as u32;
            let (worth, took) = core::mem::take(&mut self.worth);
            self.words.extend_from_slice(&[note::WORTH, 0, of(worth), of(took), 0]);
        }
    }

    /// Does what `order` says; false at the service's end.
    fn takes(&mut self, l: &mut dyn FarLine, order: &[u8]) -> bool {
        let mut b = Read(order);
        match b.n(1) as u8 {
            START => {
                self.limit = Time(b.n(8));
                lays(&mut self.ahead, &mut b);
                self.words.clear();
                self.todo.clear();
                (self.sent, self.out, self.makes) = (0, true, false);
                self.ahead.comes(b.0);
            }
            BLOCKS => {
                lays(&mut self.ahead, &mut b);
                for _ in 0..b.n(4) {
                    let at = b.n(4) as u32;
                    self.ahead.page(at, b.take(PAGE));
                }
                self.words.clear();
                (self.sent, self.makes) = (0, true);
                self.ahead.comes(b.0);
            }
            HOME => {
                let mut body = Vec::new();
                self.leaves_off();
                self.ahead.home(place_comes(&mut b), &mut body);
                body.extend_from_slice(&self.ahead.work.points.to_le_bytes());
                body.extend_from_slice(&self.ahead.work.again.to_le_bytes());
                self.words.clear();
                (self.sent, self.out) = (0, false);
                l.body(&body);
            }
            VOICE => {
                self.todo.push_back(Todo::Voice(Time(b.n(8)), b.n(2) as u16));
                self.does(l);
            }
            NEEDS => {
                self.todo.push_back(Todo::Needs(Time(b.n(8))));
                self.does(l);
            }
            HERE => {
                self.ahead.has(b.n(4) as u32, b.0);
                self.does(l);
            }
            BACK => {
                self.leaves_off();
                let from = l.clock();
                self.words.extend_from_slice(&[note::BACK, 0, 0, 0, 0]);
                self.limit = goes_back(&mut self.ahead, &mut b, &mut self.words);
                self.worth.1 += l.clock().saturating_sub(from);
            }
            _ => return false,
        }
        true
    }

    /// What the orders before asked for is not wanted any more.
    fn leaves_off(&mut self) {
        if self.ahead.misses() {
            self.ahead.hears_of(self.todo.iter().map(|t| match *t {
                Todo::Voice(now, word) => (now, Some(word)),
                Todo::Needs(to) => (to, None),
            }));
        }
        self.todo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One bit moved anywhere in a page or in a piece of one is seen, on either side; so is another length.
    #[test]
    fn a_byte_that_moved_is_seen_wherever_it_lies() {
        let page: Vec<u8> = (0..PAGE).map(|i| (i * 7 + i / 256) as u8).collect();
        let mut other = page.clone();
        assert!(same(&page, &other));
        for i in 0..PAGE {
            other[i] ^= 1 << (i % 8);
            assert!(!same(&page, &other) && !same(&other, &page), "byte {i} of a page");
            other[i] = page[i];
        }
        for len in 0..200 {
            let (a, b) = (&page[..len], &mut other[..len]);
            assert!(same(a, b), "{len} bytes");
            for i in 0..len {
                b[i] ^= 0x80;
                assert!(!same(a, b), "byte {i} of {len}");
                b[i] ^= 0x80;
            }
            assert!(
                !same(a, &page[..len + 1]) && !same(&page[..len + 1], a),
                "{len} bytes and one more"
            );
        }
    }
}
