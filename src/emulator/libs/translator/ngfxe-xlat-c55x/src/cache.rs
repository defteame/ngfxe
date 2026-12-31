// SPDX-License-Identifier: MPL-2.0

//! **The translation cache**: blocks by (pc, variant key), each with the program bytes it was made from and their hash
//! (its content key), and the profile of the variants made (the warm start).
//!
//! - **By content**: a block stays valid while its bytes do. After the core's code epoch moves
//!   (`ngfxe_cpu_c55x::Lead3::code_epoch`), a block's bytes are hashed again at its next entry: kept if the same (an
//!   overlay reloaded 100 times a guest second in an AMR call), else dropped. A dropped block's code is **parked**
//!   under its content key, so the same bytes back at the same pc reuse it.
//! - **Variants**: up to [`Limits::variants`] blocks per pc, one per key; a block's own entry checks can still refuse
//!   a state its key admits.
//! - **Negative**: a pc whose first bundle failed [`Limits::give_up`] times, or whose block mostly leaves at its first
//!   bundle, is given up in a direct-mapped table the dispatcher reads first.
//! - **The profile**: every (pc, key, entry checks) made, in order, with the registers its translation consulted
//!   (`front::HINT_FIELDS`); translating them again at load is the warm start.

use alloc::vec::Vec;

use ngfxe_cpu_c55x::regs::Regs;

use crate::field::{C55xFields, Field};
use crate::frame::Frame;
use crate::front::{Block, Key, ResumeSite};
use ngfxe_bytes::endian::Cursor;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
use ngfxe_xlat::blocks::Blocks;
use ngfxe_xlat::build::{ExitKind, ExitSite};
use ngfxe_xlat::util::FxMap;

/// How much the cache keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most variants a pc keeps.
    pub variants: usize,
    /// A pc whose first bundle failed this many times is given up.
    pub give_up: u32,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            variants: 32,
            give_up: 4,
        }
    }
}

/// An exit site as the dispatcher reads it after every run, one cache line per site; what only the slow paths read is
/// kept apart ([`Variant::link_checks`], [`Variant::exit_keys`], [`Variant::exit_whys`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, align(64))]
pub struct Exit {
    /// The counters' straight-line part there ([`ngfxe_xlat::build::ExitSite::counts`]): the dispatcher adds it.
    pub counts: [u32; ngfxe_xlat::frame::NCTR],
    /// The pc, when a constant.
    pub pc: Option<u32>,
    /// How the block leaves there.
    pub kind: ExitKind,
    /// Whether [`Variant::link_checks`] has any here.
    pub checked: bool,
    /// The site's successor, linked when first taken: a variant and its entry (0 its start, `n` its `n`-th resume
    /// point).
    pub link: Option<(Ref, u16)>,
    /// The site's last lookup that found nothing (the variants and resume points placed at its pc and the code epoch
    /// then, a hash of the key and the pc: `dispatch::miss_mark`; 0 none): not repeated while it holds.
    pub miss: u64,
}

const _: () = assert!(size_of::<Exit>() == 64);

impl Exit {
    fn of(s: &ExitSite) -> Exit {
        Exit {
            counts: s.counts.map(|c| u32::try_from(c).unwrap_or(u32::MAX)),
            pc: s.pc,
            kind: s.kind,
            checked: false,
            link: None,
            miss: 0,
        }
    }
}

/// A variant's slot and generation in the engine's block table: a link holds only while the generation matches. **A
/// live variant's generation is never 0** (0 is "none" in the frame and the entry records).
pub(crate) use ngfxe_xlat::blocks::Ref;

/// One block variant in the cache. `repr(C)`: **its first cache line holds what a chain's start and a run's end read**;
/// the rest is read on the dispatcher's slow paths.
#[repr(C, align(64))]
pub struct Variant<C> {
    /// Its compiled code (the executor's handle).
    pub code: C,
    /// The budget it needs to be entered.
    pub need: u32,
    /// The code epoch's writes at which its bytes were last found unchanged ([`UNVERIFIED`]: at none).
    pub verified: u64,
    /// Its runs, and those that left at its first bundle.
    pub runs: u64,
    /// Its exit sites (one line each, [`Exit`]).
    pub exits: Vec<Exit>,
    /// Runs that ran no bundle (a guard at the first).
    pub zero: u32,
    /// Its first bundle's address.
    pub pc: u32,
    /// It reaches the I/O space.
    pub io: bool,
    /// Whether its trial is on, every pass counted (`dispatch::close`).
    pub trial: bool,
    /// The trials it passed.
    pub passed: u8,
    /// The key it is made under.
    pub key: Key,
    /// The key bits its code depends on ([`crate::front::Block::mask`]): it runs any state whose key matches there.
    pub mask: Key,
    /// The entry values it takes as constants beyond its key (its site 0's checks).
    pub checks: Vec<(Field, i64)>,
    /// Each end's key as far as the exit determines it, with its mask ([`crate::front::Key::partial`]); `None` for any
    /// other exit.
    pub exit_keys: Vec<Option<(Key, Key)>>,
    /// Where each side exit's guard was made ([`ngfxe_xlat::build::ExitSite::why`]: a diagnostic).
    pub exit_whys: Vec<Option<&'static core::panic::Location<'static>>>,
    /// Each link's checks of the key bits the exit leaves open, made as it is followed.
    pub link_checks: Vec<Vec<crate::front::KeyCheck>>,
    /// The exits' other successors: links checked at run time that a newer one replaced, taken back without a lookup
    /// when their checks hold.
    pub alt_links: Vec<(u16, (Ref, u16), Vec<crate::front::KeyCheck>)>,
    /// Its chain points ([`ngfxe_xlat::ir::Func::chains`]), ascending.
    pub chains: Vec<u16>,
    /// Each chain point's links in the code ([`CodeLinks`]).
    pub code_links: Vec<CodeLinks>,
    /// Its resume points ([`crate::front::Block::resumes`]): entry `n` the `n`-th.
    pub resumes: Vec<Option<ResumeSite>>,
    /// Each resume point's runs, and those that left at its first bundle.
    pub resume_runs: Vec<(u32, u32)>,
    /// The program bytes it was made from, and their hash.
    pub span: Vec<(u32, u32)>,
    /// The hash of [`Variant::span`]'s bytes.
    pub hash: u64,
    /// Its bundles, each counted once.
    pub bundles: u32,
    /// The instructions of its bundles, each counted once.
    pub instrs: u64,
    /// Its rows, in order (diagnostics).
    pub rows: Vec<u16>,
    /// Why its translation ended (diagnostics).
    pub end: &'static str,
    /// Its IR, when the dispatcher keeps it (diagnostics).
    pub func: Option<ngfxe_xlat::ir::Func>,
    /// Its place in the order the run first used its blocks: made here, or found unchanged at its first entry where it
    /// came from a store (`u32::MAX`: not used yet). A store loads in this order.
    pub first: u32,
    /// The block as the wire carries it, while its dispatcher keeps records for a store.
    pub wire: Option<alloc::boxed::Box<[u8]>>,
    /// How often a chain had begun in it when [`Cache::ran`] last began again.
    pub before: u64,
}

// the first line's fields fit in it for a 32-bit code handle (the desktop and browser executors)
const _: () = assert!(core::mem::offset_of!(Variant<u32>, io) < 64);

impl<C> Variant<C> {
    /// How often a chain began in it, at its start or at a resume point.
    fn entered(&self) -> u64 {
        self.runs + self.resume_runs.iter().map(|r| u64::from(r.0)).sum::<u64>()
    }

    /// The blocks its links lead to.
    fn leads_to(&self) -> impl Iterator<Item = Ref> + '_ {
        let exits = self.exits.iter().filter_map(|e| e.link);
        let ways = self.code_links.iter().flat_map(|l| l.ways).filter_map(|w| w.1);
        exits
            .chain(ways)
            .chain(self.alt_links.iter().map(|l| l.1))
            .map(|(r, _)| r)
    }

    /// The budget it needs entered at `at` (0 its start, `n` its `n`-th resume point); `None` for no such entry.
    #[must_use]
    pub fn need_at(&self, at: u16) -> Option<u32> {
        match at {
            0 => Some(self.need),
            _ => self.resumes.get(usize::from(at) - 1)?.as_ref().map(|p| p.need),
        }
    }
}

/// A chain point's links in the code (`Caps::link_ways`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodeLinks {
    /// Each way's generation and target.
    pub ways: [(u64, Option<(Ref, u16)>); 2],
    /// The generation and target of a link the code could not hold (not tried again at that generation).
    pub tried: (u64, Option<(Ref, u16)>),
    /// The way set next where both are set at the generation (the older).
    pub next: u8,
}

/// A program-bytes reader: the bus's fetch (`ngfxe_cpu_c55x::C55xBus::fetch`), for the content hash.
pub trait Bytes {
    /// Fills `buf` from program byte `addr`; returns how many bytes a store backs.
    fn bytes(&mut self, addr: u32, buf: &mut [u8]) -> usize;
}

impl<B: ngfxe_cpu_c55x::C55xBus> Bytes for B {
    fn bytes(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.fetch(addr, buf)
    }
}

/// The hash of the program bytes of `span` (FNV-1a, in spans of at most 64 bytes a fetch).
pub fn span_hash(bus: &mut impl Bytes, span: &[(u32, u32)]) -> u64 {
    let mut h = FNV1A64_OFFSET;
    let mut buf = [0u8; 64];
    for &(lo, hi) in span {
        let mut a = lo;
        while a < hi {
            let n = ((hi - a) as usize).min(buf.len());
            let got = bus.bytes(a & 0xFF_FFFF, &mut buf[..n]);
            h = fnv1a64(h, &buf[..got.min(n)]);
            // a short read hashes what is there and its length
            h = fnv1a64(h, &[(n - got.min(n)) as u8]);
            a += n as u32;
        }
    }
    h
}

/// [`Variant::verified`] of a variant whose bytes were found unchanged at no code epoch: hashed again at its next entry
/// (the code epoch's writes never reach it).
pub const UNVERIFIED: u64 = u64::MAX;

/// The park's key: a variant's pc and key (its entry checks and its bytes' hash decide among those parked there).
type ParkKey = (u32, Key);

/// The most variants parked for one (pc, key).
const PARK_DEPTH: usize = 8;

/// A profile's entry: a variant's identity and the registers its translation consulted (`front::HINT_FIELDS`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileEntry {
    /// Its first bundle's address.
    pub pc: u32,
    /// Its key.
    pub key: Key,
    /// Its entry checks.
    pub checks: Vec<(Field, i64)>,
    /// The registers its translation consulted.
    pub hints: Vec<(Field, i64)>,
}

/// A profile entry's identity: a variant's pc, key and entry checks.
type ProfileId = (u32, Key, Vec<(Field, i64)>);

/// The cache.
pub struct Cache<C> {
    /// The variants, by pc (the engine's block table).
    blocks: Blocks<u32, Variant<C>>,
    /// The resume points by pc: each a slot and its entry (`n`: the variant's `n`-th resume point).
    by_resume: FxMap<u32, Vec<(u32, u16)>>,
    /// Pcs whose first bundle failed, how many times, and the last reason.
    failed: FxMap<u32, (u32, &'static str)>,
    /// The direct-mapped table of pcs given up.
    never: Vec<u32>,
    /// The variants and resume points placed at each pc, counted by a hash of the pc ([`Cache::placed_at`]).
    placed: Vec<u32>,
    parked: FxMap<ParkKey, Vec<Variant<C>>>,
    profile: Vec<ProfileEntry>,
    profiled: FxMap<ProfileId, ()>,
    /// A frame no block runs with, for reading register-file fields outside a run.
    blank: alloc::boxed::Box<Frame>,
    /// The limits.
    pub limits: Limits,
    /// Blocks made.
    pub made: u64,
    /// Codes taken back from the park.
    pub unparked: u64,
    /// Blocks dropped because their bytes changed.
    pub dropped_content: u64,
    /// Blocks dropped because they left at their first bundle in most runs.
    pub dropped_useless: u64,
}

/// The negative table's size (a power of two).
const NEVER: usize = 1 << 16;

const fn never_slot(pc: u32) -> usize {
    ((pc ^ (pc >> 16)) as usize) & (NEVER - 1)
}

/// [`Cache::placed_at`]'s counters (a power of two).
const PLACED: usize = 1 << 12;

/// The counter of `pc` among [`PLACED`].
const fn placed_slot(pc: u32) -> usize {
    ((pc as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - 12)) as usize
}

impl<C> Default for Cache<C> {
    fn default() -> Cache<C> {
        Cache::new(Limits::default())
    }
}

impl<C> Cache<C> {
    /// An empty cache.
    #[must_use]
    pub fn new(limits: Limits) -> Cache<C> {
        Cache {
            blocks: Blocks::new(),
            by_resume: FxMap::default(),
            failed: FxMap::default(),
            never: alloc::vec![u32::MAX; NEVER],
            placed: alloc::vec![0; PLACED],
            parked: FxMap::default(),
            profile: Vec::new(),
            profiled: FxMap::default(),
            blank: Frame::new(),
            limits,
            made: 0,
            unparked: 0,
            dropped_content: 0,
            dropped_useless: 0,
        }
    }

    /// How many variants and resume points were placed at `pc` (made, taken back from the park or from a store), counted
    /// with the other pcs of its hash: a lookup at `pc` that found nothing for a state finds nothing again for that
    /// state while the count stands (what leaves makes no lookup succeed).
    #[inline]
    #[must_use]
    pub fn placed_at(&self, pc: u32) -> u32 {
        self.placed[placed_slot(pc)]
    }

    /// Whether `pc` is given up (its first bundle untranslatable, or its block useless).
    #[inline]
    #[must_use]
    pub fn given_up(&self, pc: u32) -> bool {
        self.never[never_slot(pc)] == pc
    }

    /// The variant at `pc` for `key` whose entry checks the registers `r` pass, if there is one.
    #[must_use]
    pub fn find(&self, pc: u32, key: Key, r: &Regs) -> Option<Ref> {
        self.find_where(pc, key, |f| Some(crate::field::get(r, &self.blank, f)))
    }

    /// The variant at `pc` for `key` whose entry checks pass where `value` knows the field (an unknown field passes:
    /// the entry checks decide at run time).
    pub fn find_where(&self, pc: u32, key: Key, value: impl Fn(Field) -> Option<i64>) -> Option<Ref> {
        self.find_within(pc, key, None, value)
    }

    /// [`Cache::find_where`] for a key known only on the bits `fixed` (a link's): a variant whose mask is within them.
    pub fn find_within(
        &self,
        pc: u32,
        key: Key,
        fixed: Option<Key>,
        value: impl Fn(Field) -> Option<i64>,
    ) -> Option<Ref> {
        self.blocks.slots_of(&pc).iter().find_map(|&s| {
            let v = self.blocks.at(s)?;
            let pass = fixed.is_none_or(|m| v.mask.within(m))
                && v.key.matches(key, v.mask)
                && v.checks.iter().all(|&(f, x)| value(f).is_none_or(|y| y == x));
            pass.then(|| self.blocks.current(s))
        })
    }

    /// A resume point at `pc` for `key` (its mask within `fixed` when given) whose checks pass where `value` knows the
    /// field (an unknown field passes: the dispatcher checks it again as it enters): its variant and entry.
    pub fn find_resume(
        &self,
        pc: u32,
        key: Key,
        fixed: Option<Key>,
        value: impl Fn(Field) -> Option<i64>,
        held: impl Fn(&[(u8, u16, u8)]) -> bool,
    ) -> Option<(Ref, u16)> {
        let list = self.by_resume.get(&pc)?;
        list.iter().find_map(|&(s, e)| {
            let v = self.blocks.at(s)?;
            let r = v.resumes.get(usize::from(e).checked_sub(1)?)?.as_ref()?;
            let pass = fixed.is_none_or(|m| r.mask.within(m))
                && r.key.matches(key, r.mask)
                && r.checks.iter().all(|&(f, x)| value(f).is_none_or(|y| y == x))
                && held(&r.fetched);
            pass.then(|| (self.blocks.current(s), e))
        })
    }

    /// The variant in slot `slot` now, if one lives there ([`Ref`]'s slot: a link's token).
    #[must_use]
    pub fn at_slot(&self, slot: u32) -> Option<Ref> {
        self.blocks.at_slot(slot)
    }

    /// How many variants `pc` has.
    #[must_use]
    pub fn variants_at(&self, pc: u32) -> usize {
        self.blocks.slots_of(&pc).len()
    }

    /// The variant `r` names, while it is the one it named.
    #[inline]
    #[must_use]
    pub fn get(&self, r: Ref) -> Option<&Variant<C>> {
        self.blocks.get(r)
    }

    /// [`Cache::get`], mutable.
    #[inline]
    pub fn get_mut(&mut self, r: Ref) -> Option<&mut Variant<C>> {
        self.blocks.get_mut(r)
    }

    /// Every live variant.
    pub fn variants(&self) -> impl Iterator<Item = &Variant<C>> + '_ {
        self.blocks.iter()
    }

    /// How many live variants.
    #[must_use]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Whether none lives.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Notes that `pc`'s first bundle failed for `why`; gives the pc up after [`Limits::give_up`] failures.
    pub fn note_failure(&mut self, pc: u32, why: &'static str) {
        let e = self.failed.entry(pc).or_insert((0, why));
        e.1 = why;
        e.0 += 1;
        if e.0 >= self.limits.give_up && !self.blocks.has(&pc) {
            self.never[never_slot(pc)] = pc;
        }
    }

    /// Why `pc` failed last, if it did.
    #[must_use]
    pub fn failure(&self, pc: u32) -> Option<&'static str> {
        self.failed.get(&pc).map(|f| f.1)
    }

    /// **The content key**: takes back from the park a variant at `pc` under `key` whose entry checks pass on `r` and
    /// whose bytes still hash (`hash_of`) to what it was made from, verified at code epoch `epoch`. Unchanged bytes
    /// are never translated again.
    pub fn unpark(
        &mut self,
        pc: u32,
        key: Key,
        r: &Regs,
        epoch: u64,
        mut hash_of: impl FnMut(&[(u32, u32)]) -> u64,
    ) -> Option<Ref> {
        let list = self.parked.get_mut(&(pc, key))?;
        let blank = &self.blank;
        let i = list.iter().position(|v| {
            v.checks.iter().all(|&(f, x)| crate::field::get(r, blank, f) == x) && hash_of(&v.span) == v.hash
        })?;
        let mut v = list.swap_remove(i);
        if list.is_empty() {
            self.parked.remove(&(pc, key));
        }
        v.verified = epoch;
        self.unparked += 1;
        Some(self.place(v))
    }

    /// Puts variant `v` in a slot and returns its reference.
    fn place(&mut self, v: Variant<C>) -> Ref {
        for pc in core::iter::once(v.pc).chain(v.resumes.iter().flatten().map(|p| p.pc)) {
            let c = &mut self.placed[placed_slot(pc)];
            *c = c.wrapping_add(1);
        }
        let r = self.blocks.insert(v.pc, v);
        let slot = r.slot();
        if let Some(v) = self.blocks.at(slot) {
            for (i, r) in v.resumes.iter().enumerate() {
                if let (Some(r), Ok(e)) = (r, u16::try_from(i + 1)) {
                    self.by_resume.entry(r.pc).or_default().push((slot, e));
                }
            }
        }
        r
    }

    /// Inserts the block `b` made under `key` (its code `code`, its bytes' `hash`, at code epoch `epoch`) and returns
    /// its reference.
    pub fn insert(&mut self, b: Block, key: Key, code: C, hash: u64, epoch: u64, keep_ir: bool) -> Ref {
        self.made += 1;
        if self.profiled.insert((b.pc, key, b.checks.clone()), ()).is_none() {
            self.profile.push(ProfileEntry {
                pc: b.pc,
                key,
                checks: b.checks.clone(),
                hints: b.hints,
            });
        }
        let v = Variant {
            code,
            need: b.need,
            verified: epoch,
            runs: 0,
            exits: b.exits.iter().map(Exit::of).collect(),
            zero: 0,
            trial: false,
            passed: 0,
            pc: b.pc,
            io: b.io,
            key,
            mask: b.mask,
            checks: b.checks,
            link_checks: alloc::vec![Vec::new(); b.exits.len()],
            alt_links: Vec::new(),
            code_links: alloc::vec![CodeLinks::default(); b.func.chains.len()],
            chains: b.func.chains.clone(),
            exit_keys: b
                .exits
                .iter()
                .zip(b.exit_keys.iter().map(Some).chain(core::iter::repeat(None)))
                .map(|(e, k)| k.copied().filter(|_| e.kind == ExitKind::End))
                .collect(),
            exit_whys: b.exits.iter().map(|e| e.why).collect(),
            resume_runs: alloc::vec![(0, 0); b.resumes.len()],
            resumes: b.resumes,
            span: b.span,
            hash,
            bundles: b.bundles,
            instrs: b.instrs,
            rows: b.rows,
            end: b.end,
            func: keep_ir.then_some(b.func),
            first: u32::MAX,
            wire: None,
            before: 0,
        };
        self.place(v)
    }

    /// Whether a live variant at `pc` was made under `key` with the entry checks `checks` (a block the cache holds
    /// already, as a store's record would add it again).
    #[must_use]
    pub fn holds(&self, pc: u32, key: Key, checks: &[(Field, i64)]) -> bool {
        self.blocks
            .slots_of(&pc)
            .iter()
            .filter_map(|&s| self.blocks.at(s))
            .any(|v| v.key == key && v.checks == checks)
    }

    /// Drops every variant, parked ones too, whose bytes meet program bytes `[lo, hi)`, and parks none (a poll's head
    /// left to the core). Returns how many live ones it dropped.
    pub fn drop_over(&mut self, lo: u32, hi: u32) -> usize {
        let meets = |span: &[(u32, u32)]| span.iter().any(|&(a, b)| a < hi && lo < b);
        let pcs: Vec<u32> = self.blocks.iter().filter(|v| meets(&v.span)).map(|v| v.pc).collect();
        let mut n = 0;
        for pc in pcs {
            let slots: Vec<u32> = self.blocks.slots_of(&pc).to_vec();
            for s in slots {
                if let Some(r) = self.blocks.at_slot(s)
                    && self.blocks.get(r).is_some_and(|v| meets(&v.span))
                {
                    self.drop_variant(r, false);
                    n += 1;
                }
            }
        }
        for list in self.parked.values_mut() {
            list.retain(|v| !meets(&v.span));
        }
        self.parked.retain(|_, list| !list.is_empty());
        n
    }

    /// Drops the variant `r` names; when `park`, its code is parked under its content key.
    pub fn drop_variant(&mut self, r: Ref, park: bool) {
        let Some(v) = self.blocks.remove(r, |v| v.pc) else {
            return;
        };
        for site in v.resumes.iter().flatten() {
            if let Some(list) = self.by_resume.get_mut(&site.pc) {
                list.retain(|&(s, _)| s != r.slot());
                if list.is_empty() {
                    self.by_resume.remove(&site.pc);
                }
            }
        }
        if park {
            self.park(v);
        }
    }

    /// Parks variant `v` (its links forgotten: their targets may be gone when it comes back).
    fn park(&mut self, mut v: Variant<C>) {
        for e in &mut v.exits {
            e.link = None;
            e.checked = false;
        }
        for c in &mut v.link_checks {
            c.clear();
        }
        v.alt_links.clear();
        let list = self.parked.entry((v.pc, v.key)).or_default();
        if list.len() >= PARK_DEPTH {
            list.remove(0);
        }
        list.push(v);
    }

    /// Closes resume point `at` of the variant `r` names (it left at its first bundle in most of its runs), so lookups
    /// no longer find it.
    pub fn close_resume(&mut self, r: Ref, at: u16) {
        let Some(i) = usize::from(at).checked_sub(1) else {
            return;
        };
        let Some(v) = self.get_mut(r) else { return };
        let Some(site) = v.resumes.get_mut(i).and_then(Option::take) else {
            return;
        };
        if let Some(list) = self.by_resume.get_mut(&site.pc) {
            list.retain(|&(s, e)| !(s == r.slot() && e == at));
            if list.is_empty() {
                self.by_resume.remove(&site.pc);
            }
        }
    }

    /// Drops a variant that leaves at its first bundle in most of its runs and gives its pc up (while no other variant
    /// lives there); the profile forgets it, so a warm start does not make it again.
    pub fn drop_useless(&mut self, r: Ref) {
        let Some((pc, id)) = self.get(r).map(|v| (v.pc, (v.pc, v.key, v.checks.clone()))) else {
            return;
        };
        if self.profiled.remove(&id).is_some() {
            self.profile
                .retain(|e| !(e.pc == id.0 && e.key == id.1 && e.checks == id.2));
        }
        self.drop_variant(r, false);
        self.dropped_useless += 1;
        if !self.blocks.has(&pc) {
            self.never[never_slot(pc)] = pc;
        }
    }

    /// Keeps every live block, each checked by content at its next entry: its bytes found unchanged at no code epoch
    /// (the pre-decode cache was flushed: a restore, a reset, the blocks carried to another core).
    pub fn unverify_all(&mut self) {
        for v in self.blocks.iter_mut() {
            v.verified = UNVERIFIED;
        }
    }

    /// Drops every block into the park (the pre-decode cache was flushed, clearing the pages that guard code); each
    /// comes back when its bytes are found unchanged. The profile stays.
    pub fn clear(&mut self) {
        let out = self.blocks.clear();
        self.by_resume.clear();
        for v in out {
            self.park(v);
        }
    }

    /// The profile: every (pc, key, entry checks) made, in the order first made.
    #[must_use]
    pub fn profile(&self) -> &[ProfileEntry] {
        &self.profile
    }

    /// The profile as bytes ([`profile_bytes`]).
    #[must_use]
    pub fn profile_bytes(&self) -> Vec<u8> {
        profile_bytes(&self.profile)
    }

    /// [`Cache::ran`] begins again: the blocks entered up to now are not among them.
    pub fn runs_anew(&mut self) {
        for v in self.blocks.iter_mut() {
            v.before = v.entered();
        }
    }

    /// The profile's entries of the blocks that ran since ([`Cache::runs_anew`]): those entered, most often first, then
    /// those their links lead to, which are entered in the code.
    #[must_use]
    pub fn ran(&self) -> Vec<(&Variant<C>, &ProfileEntry)> {
        let mut first: Vec<(u64, &Variant<C>)> = self
            .blocks
            .iter()
            .map(|v| (v.entered().saturating_sub(v.before), v))
            .filter(|v| v.0 != 0)
            .collect();
        first.sort_by_key(|v| core::cmp::Reverse(v.0));
        let mut all: Vec<&Variant<C>> = first.into_iter().map(|v| v.1).collect();
        let mut at = FxMap::default();
        let mut next = 0;
        while let Some(&v) = all.get(next) {
            next += 1;
            let n = at.len();
            at.entry((v.pc, v.key, v.checks.as_slice())).or_insert((n, v));
            if at.len() > n {
                all.extend(v.leads_to().filter_map(|r| self.get(r)));
            }
        }
        let mut ran: Vec<_> = self
            .profile
            .iter()
            .filter_map(|e| Some((*at.get(&(e.pc, e.key, e.checks.as_slice()))?, e)))
            .collect();
        ran.sort_by_key(|r| r.0.0);
        ran.into_iter().map(|((_, v), e)| (v, e)).collect()
    }
}

/// Profile entries as bytes (`XLP3`, then each entry: pc, the key's five words, the checks' count and each check's
/// field index and value, the hints' the same way; little-endian) — [`parse_profile`] reads them back.
#[must_use]
pub fn profile_bytes(entries: &[ProfileEntry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + entries.len() * 235);
    out.extend_from_slice(b"XLP3");
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    let pairs = |out: &mut Vec<u8>, xs: &[(Field, i64)]| {
        out.push(xs.len().min(255) as u8);
        for (f, v) in xs.iter().take(255) {
            out.push(f.index() as u8);
            out.extend_from_slice(&v.to_le_bytes());
        }
    };
    for e in entries {
        out.extend_from_slice(&e.pc.to_le_bytes());
        for w in e.key.words() {
            out.extend_from_slice(&w.to_le_bytes());
        }
        pairs(&mut out, &e.checks);
        pairs(&mut out, &e.hints);
    }
    out
}

/// The first of `entries` that take at most `most` bytes as a profile ([`profile_bytes`]).
#[must_use]
pub fn profile_within(entries: &[ProfileEntry], most: usize) -> &[ProfileEntry] {
    let mut left = most.saturating_sub(8);
    let n = entries
        .iter()
        .take_while(|e| {
            let took = ENTRY_MIN + PAIR * (e.checks.len().min(255) + e.hints.len().min(255));
            let fits = took <= left;
            left = left.saturating_sub(took);
            fits
        })
        .count();
    &entries[..n]
}

/// A profile's entries from its bytes ([`Cache::profile_bytes`]: `XLP3`); `None` for bytes that are not one.
#[must_use]
pub fn parse_profile(bytes: &[u8]) -> Option<Vec<ProfileEntry>> {
    read_profile(&mut Cursor::new(bytes))
}

/// **Profiles back to back** (a phone's own, its DSP program's, its factory's): the entries of every whole profile in
/// `bytes`, each (pc, key, entry checks) once. Reading stops at bytes that are not a whole profile and keeps what came
/// before (a stale or cut file costs time, never exactness); `None` when the first is not one.
#[must_use]
pub fn parse_profiles(bytes: &[u8]) -> Option<Vec<ProfileEntry>> {
    let mut r = Cursor::new(bytes);
    let mut out = read_profile(&mut r)?;
    while r.remaining() != 0 {
        match read_profile(&mut r) {
            Some(more) => out.extend(more),
            None => break,
        }
    }
    let mut seen: FxMap<ProfileId, ()> = FxMap::default();
    out.retain(|e| seen.insert((e.pc, e.key, e.checks.clone()), ()).is_none());
    Some(out)
}

/// `profile` ([`parse_profiles`]) written again with plain values for the registers its blocks' translation consulted
/// ([`crate::front::plain_hints`]): the form a flash image brings one in. `None` for bytes that are not one.
#[must_use]
pub fn plain_profile(profile: &[u8]) -> Option<Vec<u8>> {
    let mut entries = parse_profiles(profile)?;
    for e in &mut entries {
        e.hints = crate::front::plain_hints();
    }
    Some(profile_bytes(&entries))
}

/// The fewest bytes a profile's entry takes: its pc (4), its key's five words (40) and the counts of two empty lists
/// (1 each).
const ENTRY_MIN: usize = 4 + 40 + 1 + 1;

/// The bytes of a pair in an entry's lists: the field's index and its value.
const PAIR: usize = 1 + 8;

/// One profile's entries from where `r` stands; room is reserved for what the bytes left can hold, not what the count
/// says.
fn read_profile(r: &mut Cursor<'_>) -> Option<Vec<ProfileEntry>> {
    if r.take(4)? != b"XLP3" {
        return None;
    }
    let n = r.le_u32()? as usize;
    let mut out = Vec::with_capacity(n.min(r.remaining() / ENTRY_MIN));
    for _ in 0..n {
        let pc = r.le_u32()?;
        let mut w = [0u64; 5];
        for x in &mut w {
            *x = r.le_u64()?;
        }
        let checks = pairs(r)?;
        let hints = pairs(r)?;
        out.push(ProfileEntry {
            pc,
            key: Key::from_words(w),
            checks,
            hints,
        });
    }
    Some(out)
}

/// A count, then each (field index, value).
fn pairs(r: &mut Cursor<'_>) -> Option<Vec<(Field, i64)>> {
    let k = usize::from(r.u8()?);
    let mut xs = Vec::with_capacity(k);
    for _ in 0..k {
        let f = Field::from_index(usize::from(r.u8()?))?;
        let v = i64::from_le_bytes(r.array()?);
        xs.push((f, v));
    }
    Some(xs)
}

#[cfg(test)]
mod tests {
    use super::{Cache, Field, Key, ProfileEntry, Ref, parse_profile, plain_profile, profile_bytes};
    use crate::field::C55xFields as _;
    use alloc::vec;

    /// No live variant's reference is the bits 0, the "none" of the frame, an entry record and the browser executor
    /// (the engine's block table never gives a slot the generation 0).
    #[test]
    fn no_live_variants_reference_is_the_bits_0() {
        let c: Cache<()> = Cache::default();
        assert!(c.get(Ref::from_bits(0)).is_none());
        assert_eq!(Ref::from_bits(1 << 32).bits(), 1 << 32);
    }

    /// The plain form keeps what a block is found by and its checks, and nothing of the registers it was made from; it is
    /// its own plain form.
    #[test]
    fn a_plain_profile_says_nothing_of_the_registers() {
        let e = |sp| ProfileEntry {
            pc: 0x01_D3E9,
            key: Key::from_words([1, 2, 3, 4, 5]),
            checks: vec![(Field::AR[2], 0x1234)],
            hints: vec![(Field::AR[2], 0x1234), (Field::SP, sp)],
        };
        let form = plain_profile(&profile_bytes(&[e(0x0F00)])).expect("a profile");
        assert_eq!(plain_profile(&profile_bytes(&[e(0x7654)])).as_ref(), Some(&form));
        assert_eq!(plain_profile(&form).as_ref(), Some(&form));
        let back = parse_profile(&form).expect("a profile");
        assert_eq!(
            (back[0].pc, back[0].key, &back[0].checks),
            (0x01_D3E9, e(0).key, &e(0).checks)
        );
        assert_eq!(back[0].hints, crate::front::plain_hints());
        assert!(
            back[0]
                .hints
                .iter()
                .any(|h| h.0 == Field::SP && ![0x0F00, 0x7654].contains(&h.1))
        );
        assert_eq!(plain_profile(b"XLP2"), None);
    }

    /// A profile goes to bytes and back whole, hints included; `XLP2` bytes (no hints) are refused.
    #[test]
    fn a_profile_goes_to_bytes_and_back() {
        let mut c: Cache<()> = Cache::default();
        let e = ProfileEntry {
            pc: 0x01_D3E9,
            key: Key::from_words([1, 2, 3, 4, 5]),
            checks: vec![(Field::BK[0], 5), (Field::BK[1], 6)],
            hints: vec![(Field::AR[2], 0x1234), (Field::SP, 0x0F00)],
        };
        c.profile.push(e.clone());
        let back = parse_profile(&c.profile_bytes()).expect("a profile");
        assert_eq!(back, vec![e.clone()]);
        // the same entry as `XLP2`: refused
        let mut old = b"XLP2".to_vec();
        old.extend_from_slice(&1u32.to_le_bytes());
        old.extend_from_slice(&e.pc.to_le_bytes());
        for w in e.key.words() {
            old.extend_from_slice(&w.to_le_bytes());
        }
        old.push(2);
        for (f, v) in &e.checks {
            old.push(f.index() as u8);
            old.extend_from_slice(&v.to_le_bytes());
        }
        assert!(parse_profile(&old).is_none());
        assert!(parse_profile(b"XLP9\0\0\0\0").is_none());
        assert!(parse_profile(&c.profile_bytes()[..20]).is_none());
    }

    /// A header counting 2^32 - 1 entries with none behind it is refused.
    #[test]
    fn a_count_past_the_bytes_is_refused() {
        assert_eq!(parse_profile(b"XLP3\xff\xff\xff\xff"), None);
    }

    /// The entries that fit into so many bytes are those whose profile is no longer.
    #[test]
    fn a_profile_is_cut_to_the_room_there_is() {
        let entry = |pairs: usize| ProfileEntry {
            pc: 0x100,
            key: Key::from_words([0; 5]),
            checks: vec![(Field::SP, 1); pairs],
            hints: vec![(Field::SP, 2); 2 * pairs],
        };
        let all = [entry(0), entry(3), entry(1)];
        for k in 0..=all.len() {
            let room = profile_bytes(&all[..k]).len();
            assert_eq!(super::profile_within(&all, room).len(), k);
            assert_eq!(super::profile_within(&all, room - 1).len(), k.saturating_sub(1));
        }
    }

    /// Profiles back to back are their union, each (pc, key, entry checks) once where first met, whatever its hints;
    /// reading stops at bytes that are not a whole profile, keeping what came before; a first that is not a profile is
    /// none.
    #[test]
    fn profiles_back_to_back_are_their_union() {
        let entry = |pc: u32, bk: i64, hint: i64| ProfileEntry {
            pc,
            key: Key::from_words([u64::from(pc), 0, 0, 0, 0]),
            checks: vec![(Field::BK[0], bk)],
            hints: vec![(Field::SP, hint)],
        };
        let (a, b, c, d) = (
            entry(0x100, 1, 7),
            entry(0x200, 1, 7),
            entry(0x100, 2, 7),
            entry(0x300, 1, 7),
        );
        let own = profile_bytes(&[a.clone(), b.clone()]);
        // the program's: `b` again (other hints: the same identity), `c` (the same pc and key, other checks), `d`
        let program = profile_bytes(&[entry(0x200, 1, 9), c.clone(), d.clone()]);
        let both = [own.as_slice(), program.as_slice()].concat();
        assert_eq!(
            super::parse_profiles(&both).expect("profiles"),
            vec![a.clone(), b.clone(), c.clone(), d.clone()]
        );
        // one alone
        assert_eq!(
            super::parse_profiles(&own).expect("a profile"),
            vec![a.clone(), b.clone()]
        );
        // a cut second: the first's entries
        let cut = [own.as_slice(), &program[..program.len() - 3]].concat();
        assert_eq!(super::parse_profiles(&cut).expect("the first"), vec![a, b]);
        assert!(super::parse_profiles(b"D4SN").is_none());
        assert!(super::parse_profiles(&[b"XLP9".as_slice(), &own].concat()).is_none());
    }
}
