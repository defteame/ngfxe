// SPDX-License-Identifier: MPL-2.0

//! The poll-loop detector. An MMIO read at one `(pc, addr)` repeated `K` times with no new instruction address executed
//! since its run began is a spin (D1), named on stderr by a `POLL` line. The D2 escalation (equal register folds) is
//! unreachable: every caller passes a fold of 0.
//!
//! "No new instruction" is exact: a two-level bitmap of executed halfword addresses, in 64 KiB pages allocated as code
//! first runs. A full site table evicts the least recently read site below D1, and counts it. A sleep (the MCU
//! stopped) restarts every run once. The detector is state (`polldet` v2).
//!
//! # Where the node calls it
//!
//! | Step item | Call |
//! |---|---|
//! | 8 | MCU clock running: [`PollDet::block`] with the exec pc; stopped: [`PollDet::sleep`] |
//! | 5 | each plain step: [`PollDet::block`] |
//! | 14 | every MMIO read, after the device, its drain and the trace record: [`PollDet::read`] ([`crate::observer`]) |
//! | 21 | [`PollDet::awake`] keeps the sleep skip off |
//! | UPP reset | [`PollDet::reset`], after the DSP's and before the CPU's (power-on and CTSIARR) |
//! | end of run | [`PollDet::report`], stdout, not under `--quiet` |

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::{Diag, ResultCode, Skip, Stream, Visit, Visitor};

use crate::observer::Lines;

/// Distinct `(pc, addr)` sites tracked.
pub const SLOTS: usize = 64;
/// The default threshold, unmeasured \[S\].
pub const DEFAULT_K: u32 = 1000;
/// A seen-set page covers 64 KiB of addresses.
pub const PAGE_SHIFT: u32 = 16;
/// Pages over the 32-bit space.
pub const PAGES: usize = 1 << (32 - PAGE_SHIFT);
/// A page's bytes: a bit per halfword.
pub const PAGE_BYTES: usize = (1 << PAGE_SHIFT) / 16;
/// The `polldet` section's version.
pub const STATE_VERSION: u32 = 2;
/// The detector's section leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("polldet", STATE_VERSION);

/// A level reached.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(u8)]
pub enum PollLevel {
    /// Nothing.
    #[default]
    None = 0,
    /// The same site read `K` times with no new instruction executed.
    D1 = 1,
    /// … with identical register folds (unreachable).
    D2 = 2,
}

impl PollLevel {
    const fn from_u8(v: u8) -> PollLevel {
        match v {
            1 => PollLevel::D1,
            2 => PollLevel::D2,
            _ => PollLevel::None,
        }
    }
}

/// One tracked site.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct PollSite {
    /// The reading instruction's pc.
    pub pc: u32,
    /// The address read.
    pub addr: u32,
    /// Reads in the current run.
    pub reads: u32,
    /// Distinct consecutive values seen.
    pub distinct_values: u32,
    /// The run's first value.
    pub first_value: u32,
    /// The last value.
    pub last_value: u32,
    /// D2: the fold at the previous read.
    pub reg_fold: u64,
    /// D2: consecutive equal folds.
    pub reg_fold_matches: u32,
    /// The read sequence at its last read (eviction).
    pub last_seq: u64,
    /// The last read's size.
    pub size: u8,
    /// The level reached, as a `u8`.
    pub level: u8,
    /// Its line was printed.
    pub reported: bool,
}

impl PollSite {
    /// The level reached.
    #[must_use]
    pub const fn level(&self) -> PollLevel {
        PollLevel::from_u8(self.level)
    }
}

/// Where each site is, by its key: a chain a bucket, each link a slot plus one (0: its end). Derived from the sites.
#[derive(Clone)]
struct Slots {
    first: [u8; BUCKETS],
    next: [u8; SLOTS],
}

/// [`Slots`]' chains.
const BUCKETS: usize = 128;

impl Slots {
    const fn new() -> Slots {
        Slots {
            first: [0; BUCKETS],
            next: [0; SLOTS],
        }
    }

    /// The chain of `(pc, addr)`.
    const fn bucket(pc: u32, addr: u32) -> usize {
        ((pc.rotate_left(16) ^ addr).wrapping_mul(0x9E37_79B1) >> 25) as usize
    }

    /// Those of `site`; of two at one key the first is found.
    fn of(site: &[PollSite]) -> Slots {
        let mut s = Slots::new();
        for (i, p) in site.iter().enumerate().rev() {
            s.put(i, p.pc, p.addr);
        }
        s
    }

    /// Slot `i` holds `(pc, addr)` from now on.
    fn put(&mut self, i: usize, pc: u32, addr: u32) {
        let b = Slots::bucket(pc, addr);
        self.next[i] = self.first[b];
        self.first[b] = i as u8 + 1;
    }

    /// Slot `i` no longer holds `(pc, addr)`.
    fn take(&mut self, i: usize, pc: u32, addr: u32) {
        let b = Slots::bucket(pc, addr);
        let gone = i as u8 + 1;
        if self.first[b] == gone {
            self.first[b] = self.next[i];
            return;
        }
        let mut at = self.first[b];
        while at != 0 {
            let k = usize::from(at) - 1;
            if self.next[k] == gone {
                self.next[k] = self.next[i];
                return;
            }
            at = self.next[k];
        }
    }

    /// The slot of `site` that holds `(pc, addr)`.
    #[inline]
    fn find(&self, site: &[PollSite], pc: u32, addr: u32) -> Option<usize> {
        let mut at = self.first[Slots::bucket(pc, addr)];
        while at != 0 {
            let k = usize::from(at) - 1;
            if site.get(k).is_some_and(|s| s.pc == pc && s.addr == addr) {
                return Some(k);
            }
            at = self.next[k];
        }
        None
    }
}

/// The slots in use from the least to the most recently read one. Derived from the sites' read sequence.
#[derive(Clone, Debug, Default)]
struct Order {
    /// Each slot's neighbours, the one read before it and the one read after it, as a slot plus one (0: none).
    links: Vec<[u8; 2]>,
    oldest: u8,
    newest: u8,
}

impl Order {
    const fn new() -> Order {
        Order {
            links: Vec::new(),
            oldest: 0,
            newest: 0,
        }
    }

    /// This one as `o` is, in the memory it has.
    fn set(&mut self, o: &Order) {
        self.links.clone_from(&o.links);
        (self.oldest, self.newest) = (o.oldest, o.newest);
    }

    /// That of `site`; of two at one read the first counts as the older.
    fn of(site: &[PollSite]) -> Order {
        let mut by: Vec<usize> = (0..site.len()).collect();
        by.sort_by_key(|&i| site[i].last_seq);
        let mut o = Order::new();
        o.links.resize(site.len(), [0; 2]);
        for i in by {
            o.add(i);
        }
        o
    }

    /// Slot `i`, which has no place yet, becomes the last read.
    fn add(&mut self, i: usize) {
        let me = i as u8 + 1;
        self.links[i] = [self.newest, 0];
        match usize::from(self.newest) {
            0 => self.oldest = me,
            was => self.links[was - 1][1] = me,
        }
        self.newest = me;
    }

    /// Slot `i`, which has a place, is read.
    #[inline]
    fn read(&mut self, i: usize) {
        if usize::from(self.newest) == i + 1 {
            return;
        }
        // not the newest, so one is newer
        let [older, newer] = self.links[i];
        self.links[usize::from(newer) - 1][0] = older;
        match usize::from(older) {
            0 => self.oldest = newer,
            o => self.links[o - 1][1] = newer,
        }
        self.add(i);
    }

    /// The slots, the least recently read first.
    fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        let slot = |n: u8| usize::from(n).checked_sub(1);
        core::iter::successors(slot(self.oldest), move |&i| slot(self.links[i][1]))
    }
}

/// A read of a loop's round, as the detector is told of it ([`PollDet::room`], [`PollDet::again`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PollRead {
    /// The reading instruction's pc.
    pub pc: u32,
    /// The address read.
    pub addr: u32,
    /// The value.
    pub value: u32,
    /// Its size.
    pub size: u8,
}

/// What reads move in a detector, to be put back ([`PollDet::mark_reads`]).
#[derive(Clone, Debug, Default)]
pub struct ReadsMark {
    site: Vec<PollSite>,
    order: Order,
    last_site: u32,
    seq: u64,
}

/// The detector. Equality compares the state (sites, pages, counters), not the `last_site` hint.
#[derive(Clone)]
pub struct PollDet {
    site: Vec<PollSite>,
    /// The last read's site, tried first (a derived hint).
    last_site: u32,
    /// Where each site is.
    slots: Slots,
    /// Which site was read longest ago.
    order: Order,
    /// The threshold `K` (`--poll-k`).
    pub k: u32,
    /// Executed halfword addresses since the last reset, a page per 64 KiB; `None` until the first block.
    seen: Option<Vec<Option<Box<[u8; PAGE_BYTES]>>>>,
    n_pages: u32,
    /// Instructions reported since the reset.
    pub n_blocks_seen: u64,
    /// … of which never seen before.
    pub n_new_blocks: u64,
    /// Sites that reached D1.
    pub n_d1: u64,
    /// Sites that reached D2.
    pub n_d2: u64,
    /// Sites pushed out of a full table.
    pub n_evicted: u64,
    /// Reads with no slot (every slot holds a finding).
    pub n_dropped: u64,
    /// Runs restarted by the MCU stopping.
    pub n_sleeps: u64,
    /// The MCU clock is stopped now (a sleep is counted once, on its first step).
    pub asleep: bool,
    /// Pages that could not be allocated (kept for the state; an allocation failure aborts, so always 0).
    pub n_alloc_fail: u64,
    /// The read sequence (eviction).
    pub seq: u64,
    /// Detection is on.
    pub enabled: bool,
    /// The `POLL` line is suppressed; the counts still accumulate (tests).
    pub quiet: bool,
}

impl Default for PollDet {
    fn default() -> Self {
        PollDet::new()
    }
}

impl PartialEq for PollDet {
    fn eq(&self, o: &Self) -> bool {
        let pages = |d: &PollDet| {
            d.seen.as_ref().map(|t| {
                t.iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.as_ref().map(|p| (i, p.clone())))
                    .collect::<Vec<_>>()
            })
        };
        self.site == o.site
            && self.k == o.k
            && self.n_pages == o.n_pages
            && pages(self).unwrap_or_default() == pages(o).unwrap_or_default()
            && (
                self.n_blocks_seen,
                self.n_new_blocks,
                self.n_d1,
                self.n_d2,
                self.n_evicted,
                self.n_dropped,
            ) == (
                o.n_blocks_seen,
                o.n_new_blocks,
                o.n_d1,
                o.n_d2,
                o.n_evicted,
                o.n_dropped,
            )
            && (
                self.n_sleeps,
                self.asleep,
                self.n_alloc_fail,
                self.seq,
                self.enabled,
                self.quiet,
            ) == (o.n_sleeps, o.asleep, o.n_alloc_fail, o.seq, o.enabled, o.quiet)
    }
}

impl Eq for PollDet {}

impl fmt::Debug for PollDet {
    /// The seen-set shows as its page numbers.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pages: Vec<usize> = self
            .seen
            .as_ref()
            .map(|t| {
                t.iter()
                    .enumerate()
                    .filter(|(_, p)| p.is_some())
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default();
        f.debug_struct("PollDet")
            .field("site", &self.site)
            .field("k", &self.k)
            .field("pages", &pages)
            .field("n_blocks_seen", &self.n_blocks_seen)
            .field("n_new_blocks", &self.n_new_blocks)
            .field("n_d1", &self.n_d1)
            .field("n_d2", &self.n_d2)
            .field("n_evicted", &self.n_evicted)
            .field("n_dropped", &self.n_dropped)
            .field("n_sleeps", &self.n_sleeps)
            .field("asleep", &self.asleep)
            .field("seq", &self.seq)
            .field("enabled", &self.enabled)
            .field("quiet", &self.quiet)
            .finish_non_exhaustive()
    }
}

impl PollDet {
    /// A fresh detector: `K` = [`DEFAULT_K`], enabled, nothing allocated.
    #[must_use]
    pub const fn new() -> PollDet {
        PollDet {
            site: Vec::new(),
            last_site: 0,
            slots: Slots::new(),
            order: Order::new(),
            k: DEFAULT_K,
            seen: None,
            n_pages: 0,
            n_blocks_seen: 0,
            n_new_blocks: 0,
            n_d1: 0,
            n_d2: 0,
            n_evicted: 0,
            n_dropped: 0,
            n_sleeps: 0,
            asleep: false,
            n_alloc_fail: 0,
            seq: 0,
            enabled: true,
            quiet: false,
        }
    }

    /// A machine reset: every site, counter and run starts again. The allocated pages are kept but zeroed; `K` and
    /// the switches are kept.
    pub fn reset(&mut self) {
        let seen = self.seen.take();
        let (n_pages, k, quiet, enabled) = (self.n_pages, self.k, self.quiet, self.enabled);
        *self = PollDet::new();
        self.seen = seen;
        if let Some(t) = &mut self.seen {
            for p in t.iter_mut().flatten() {
                p.fill(0);
            }
        }
        self.n_pages = n_pages;
        self.k = k;
        self.quiet = quiet;
        self.enabled = enabled;
    }

    /// The tracked sites, in table order.
    #[must_use]
    pub fn sites(&self) -> &[PollSite] {
        &self.site
    }

    /// The site for `(pc, addr)`, if tracked.
    #[must_use]
    pub fn site(&self, pc: u32, addr: u32) -> Option<&PollSite> {
        self.slots.find(&self.site, pc, addr).map(|i| &self.site[i])
    }

    /// Whether a read of `(pc, addr)` moves its site's row and the sequence alone: it reaches no level, prints nothing
    /// and evicts no site. Reads only.
    #[must_use]
    pub fn read_is_quiet(&self, pc: u32, addr: u32) -> bool {
        !self.enabled
            || match self.site(pc, addr) {
                Some(s) => s.level >= PollLevel::D1 as u8 || s.reads.wrapping_add(1) < self.k,
                None => self.site.len() < SLOTS && self.k > 1,
            }
    }

    /// Whether the detector, told later of `n` reads in their order, the last of them at `(pc, addr)`, has nothing to
    /// say of that one: its site reaches no level. Reads only.
    #[must_use]
    pub fn read_may_wait(&self, pc: u32, addr: u32, n: u32) -> bool {
        !self.enabled
            || match self.site(pc, addr) {
                Some(s) if s.level >= PollLevel::D1 as u8 => true,
                // the other reads may be its site's too, or push it out: it has as many as this at most
                Some(s) => s.reads.saturating_add(n) < self.k,
                None => n < self.k,
            }
    }

    /// Notes in `m` what quiet reads ([`PollDet::read_is_quiet`]) move, for [`PollDet::set_reads`].
    pub fn mark_reads(&self, m: &mut ReadsMark) {
        m.site.clone_from(&self.site);
        m.order.set(&self.order);
        m.last_site = self.last_site;
        m.seq = self.seq;
    }

    /// Puts the detector back to `m`, only quiet reads having come since.
    pub fn set_reads(&mut self, m: &ReadsMark) {
        // quiet reads take no site out, so only those they added are to go
        for i in (m.site.len()..self.site.len()).rev() {
            self.slots.take(i, self.site[i].pc, self.site[i].addr);
        }
        self.site.clone_from(&m.site);
        self.order.set(&m.order);
        self.last_site = m.last_site;
        self.seq = m.seq;
    }

    /// Pages of the seen-set allocated.
    #[must_use]
    pub const fn pages(&self) -> u32 {
        self.n_pages
    }

    /// Whether the detector keeps the sleep skip off (item 21's `k = 0`: enabled and not asleep).
    #[must_use]
    pub const fn awake(&self) -> bool {
        self.enabled && !self.asleep
    }

    /// Restarts every site's run.
    fn restart_runs(&mut self) {
        for s in &mut self.site {
            s.reads = 0;
            s.reg_fold_matches = 0;
            s.level = PollLevel::None as u8;
        }
    }

    /// Whether `pc` was executed before, without marking it; when `true`, [`PollDet::seen_test_set`] would agree and
    /// change nothing.
    #[inline(always)]
    fn seen_already(&self, pc: u32) -> bool {
        let Some(t) = &self.seen else { return false };
        let Some(Some(pg)) = t.get((pc >> PAGE_SHIFT) as usize) else {
            return false;
        };
        let bit = ((pc & ((1 << PAGE_SHIFT) - 1)) >> 1) as usize;
        pg[bit >> 3] & (1u8 << (bit & 7)) != 0
    }

    /// Whether `pc` was executed before; marks it.
    #[inline(never)]
    fn seen_test_set(&mut self, pc: u32) -> bool {
        let t = self.seen.get_or_insert_with(|| vec![None; PAGES]);
        let pn = (pc >> PAGE_SHIFT) as usize;
        let pg = match &mut t[pn] {
            Some(p) => p,
            slot @ None => {
                self.n_pages += 1;
                slot.insert(Box::new([0u8; PAGE_BYTES]))
            }
        };
        let bit = ((pc & ((1 << PAGE_SHIFT) - 1)) >> 1) as usize;
        let m = 1u8 << (bit & 7);
        if pg[bit >> 3] & m != 0 {
            return true;
        }
        pg[bit >> 3] |= m;
        false
    }

    /// Whether [`PollDet::block`] at `pc` would only count it and restart no run: detection is off, or `pc` was
    /// executed since the reset. Reads only.
    #[must_use]
    #[inline(always)]
    pub fn counts_only(&self, pc: u32) -> bool {
        !self.enabled || self.seen_already(pc)
    }

    /// [`PollDet::counts_only`] for every halfword of a 4 KiB page at once: bit `j` of word `w` answers for the
    /// halfword at `base + 2 (64 w + j)`, `base` rounded down to 4 KiB. Every bit is set with detection off; otherwise
    /// the bits are the seen table's 256 bytes there (all clear for a page never executed).
    #[must_use]
    pub fn counts_only_page(&self, base: u32) -> [u64; 32] {
        if !self.enabled {
            return [u64::MAX; 32];
        }
        let mut out = [0u64; 32];
        let base = base & !0xFFF;
        if let Some(t) = &self.seen
            && let Some(Some(pg)) = t.get((base >> PAGE_SHIFT) as usize)
        {
            // halfword i of the page is bit i % 8 of byte i / 8 from the page's first: little-endian words of 64
            let at = ((base & ((1 << PAGE_SHIFT) - 1)) >> 4) as usize;
            for (w, b) in out.iter_mut().zip(pg[at..at + 256].chunks_exact(8)) {
                *w = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            }
        }
        out
    }

    /// An executed instruction at `pc`. One not executed since the reset restarts every site's run; any instruction
    /// ends a sleep.
    #[inline]
    pub fn block(&mut self, pc: u32) {
        if !self.enabled {
            return;
        }
        self.asleep = false;
        self.n_blocks_seen = self.n_blocks_seen.wrapping_add(1);
        // an address seen before stays inline; a new one is marked out of line
        if self.seen_already(pc) || self.seen_test_set(pc) {
            return;
        }
        self.n_new_blocks = self.n_new_blocks.wrapping_add(1);
        self.restart_runs();
    }

    /// A step the MCU spends stopped: every run restarts, once per sleep.
    pub fn sleep(&mut self) {
        if !self.enabled || self.asleep {
            return;
        }
        self.asleep = true;
        self.n_sleeps = self.n_sleeps.wrapping_add(1);
        self.restart_runs();
    }

    /// Whether slot `i` holds a finding, which stays in a full table.
    fn finding(&self, i: usize) -> bool {
        self.site[i].level != PollLevel::None as u8 || self.site[i].reported
    }

    /// The slot for `(pc, addr)`, making room if the table is full.
    fn find_or_add(&mut self, pc: u32, addr: u32) -> Option<usize> {
        let last = self.last_site as usize;
        if last < self.site.len() && self.site[last].pc == pc && self.site[last].addr == addr {
            return Some(last);
        }
        if let Some(i) = self.slots.find(&self.site, pc, addr) {
            self.last_site = i as u32;
            return Some(i);
        }
        let i = if self.site.len() < SLOTS {
            self.site.push(PollSite::default());
            self.order.links.push([0; 2]);
            self.order.add(self.site.len() - 1);
            self.site.len() - 1
        } else {
            // the least recently read site below D1; a finding stays
            let Some(i) = self.order.slots().find(|&i| !self.finding(i)) else {
                self.n_dropped = self.n_dropped.wrapping_add(1);
                return None;
            };
            self.n_evicted = self.n_evicted.wrapping_add(1);
            self.slots.take(i, self.site[i].pc, self.site[i].addr);
            i
        };
        self.site[i] = PollSite {
            pc,
            addr,
            ..PollSite::default()
        };
        self.slots.put(i, pc, addr);
        self.last_site = i as u32;
        Some(i)
    }

    /// An MMIO read; `reg_fold` is the register fold, or 0 for none (D2 then cannot fire). Returns the level newly
    /// reached. A site's first finding pushes its `POLL` line onto `out` (stderr) unless [`PollDet::quiet`].
    pub fn read(&mut self, out: &mut dyn Lines, pc: u32, addr: u32, value: u32, size: u8, reg_fold: u64) -> PollLevel {
        if !self.enabled {
            return PollLevel::None;
        }
        let Some(i) = self.find_or_add(pc, addr) else {
            return PollLevel::None;
        };
        self.order.read(i);
        self.seq = self.seq.wrapping_add(1);
        let (k, seq, quiet) = (self.k, self.seq, self.quiet);
        let s = &mut self.site[i];
        s.last_seq = seq;
        if s.reads == 0 {
            s.first_value = value;
            s.distinct_values = 1;
        } else if value != s.last_value {
            s.distinct_values = s.distinct_values.wrapping_add(1);
        }
        s.last_value = value;
        s.size = size;
        if reg_fold != 0 {
            if s.reads > 0 && reg_fold == s.reg_fold {
                s.reg_fold_matches = s.reg_fold_matches.wrapping_add(1);
            } else {
                s.reg_fold_matches = 0;
            }
            s.reg_fold = reg_fold;
        }
        s.reads = s.reads.wrapping_add(1);

        let mut reached = PollLevel::None;
        let (mut d1, mut d2) = (false, false);
        if s.reads >= k && s.level < PollLevel::D1 as u8 {
            s.level = PollLevel::D1 as u8;
            d1 = true;
            reached = PollLevel::D1;
        }
        if s.level >= PollLevel::D1 as u8
            && s.level < PollLevel::D2 as u8
            && reg_fold != 0
            && s.reg_fold_matches.wrapping_add(1) >= k
        {
            s.level = PollLevel::D2 as u8;
            d2 = true;
            reached = PollLevel::D2;
        }
        let line = (reached != PollLevel::None && !s.reported && !quiet).then(|| {
            s.reported = true;
            // the mask the loop tests is not derived, so it prints as unknown; `want` is the last value read
            format!(
                "POLL pc={:08x} addr={:08x} mask=???????? want={:08x} after={} reads  [{}, {} distinct value(s)]",
                pc,
                addr,
                s.last_value,
                s.reads,
                if reached == PollLevel::D2 {
                    "D2 registers identical"
                } else {
                    "D1"
                },
                s.distinct_values
            )
        });
        if d1 {
            self.n_d1 = self.n_d1.wrapping_add(1);
        }
        if d2 {
            self.n_d2 = self.n_d2.wrapping_add(1);
        }
        if let Some(text) = line {
            out.line(Diag::Line {
                stream: Stream::Stderr,
                text,
            });
        }
        reached
    }

    /// How many more rounds of `round`, whose reads the detector was just told of, move counts alone: no site reaches a
    /// level, so no line is due, and none is pushed out.
    #[must_use]
    pub fn room(&self, round: &[PollRead]) -> u64 {
        if !self.enabled {
            return u64::MAX;
        }
        let mut room = u64::MAX;
        let mut full = None;
        for r in round {
            match self.site(r.pc, r.addr) {
                Some(s) if s.level < PollLevel::D1 as u8 => {
                    let times = round.iter().filter(|o| (o.pc, o.addr) == (r.pc, r.addr)).count() as u64;
                    let left = u64::from(self.k).saturating_sub(u64::from(s.reads) + 1);
                    room = room.min(left / times);
                }
                Some(_) => {}
                // a table full of findings drops it, and drops it again
                None if *full.get_or_insert_with(|| self.order.slots().all(|i| self.finding(i))) => {}
                None => return 0,
            }
        }
        room
    }

    /// Told of `n` more rounds of `round`, whose reads it was just told of, within [`PollDet::room`]: as
    /// [`PollDet::read`] of each would leave it.
    pub fn again(&mut self, round: &[PollRead], n: u64) {
        if !self.enabled {
            return;
        }
        let at = |d: &PollDet, r: &PollRead| d.slots.find(&d.site, r.pc, r.addr);
        let told = round.iter().filter(|r| at(self, r).is_some()).count() as u64;
        self.n_dropped = self.n_dropped.wrapping_add(n.wrapping_mul(round.len() as u64 - told));
        self.seq = self.seq.wrapping_add(n.wrapping_mul(told));
        for (k, r) in round.iter().enumerate() {
            let Some(i) = at(self, r) else { continue };
            let same = |o: &&PollRead| (o.pc, o.addr) == (r.pc, r.addr);
            // the read of this site before it, in this round or the one before
            let before = round[..k].iter().rev().find(same).or(round.iter().rev().find(same));
            let s = &mut self.site[i];
            s.reads = s.reads.wrapping_add(n as u32);
            if before.is_some_and(|o| o.value != r.value) {
                s.distinct_values = s.distinct_values.wrapping_add(n as u32);
            }
            if !round[k + 1..].iter().any(|o| same(&o)) {
                s.last_seq = s.last_seq.wrapping_add(n.wrapping_mul(told));
            }
        }
    }

    /// The end-of-run summary: the header and a row per site, or `poll: no MMIO reads observed`.
    #[must_use]
    pub fn report(&self) -> Vec<String> {
        if self.site.is_empty() {
            return vec![String::from("poll: no MMIO reads observed")];
        }
        let mut out = Vec::with_capacity(self.site.len() + 1);
        out.push(format!(
            "poll: {} site(s), {} D1, {} D2, threshold K={}  ({} evicted, {} read(s) dropped; {} distinct pc(s) over \
             {} page(s); {} sleep(s){})",
            self.site.len(),
            self.n_d1,
            self.n_d2,
            self.k,
            self.n_evicted,
            self.n_dropped,
            self.n_new_blocks,
            self.n_pages,
            self.n_sleeps,
            if self.n_alloc_fail != 0 {
                "; PAGES NOT ALLOCATED"
            } else {
                ""
            }
        ));
        for s in &self.site {
            out.push(format!(
                "  pc={:08x} addr={:08x} reads={:<6} distinct={:<3} {}",
                s.pc,
                s.addr,
                s.reads,
                s.distinct_values,
                match s.level() {
                    PollLevel::D2 => "D2",
                    PollLevel::D1 => "D1",
                    PollLevel::None => "",
                }
            ));
        }
        out
    }
}

impl Visit for PollDet {
    /// The `polldet` section, v2: the live sites, the threshold as a fact, each allocated page of the seen-set by
    /// number with its bytes (in page order), the counters, the switches as facts.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut n = self.site.len() as u32;
        v.field("n");
        v.u32(&mut n);
        if !v.ok() {
            return;
        }
        if n as usize > SLOTS {
            v.fail(ResultCode::ErrFormat, format!("{n} poll sites"));
            return;
        }
        if v.loading() {
            self.site.resize(n as usize, PollSite::default());
        }
        for p in self.site.iter_mut() {
            v.field("p->pc");
            v.u32(&mut p.pc);
            v.field("p->addr");
            v.u32(&mut p.addr);
            v.field("p->reads");
            v.u32(&mut p.reads);
            v.field("p->distinct_values");
            v.u32(&mut p.distinct_values);
            v.field("p->first_value");
            v.u32(&mut p.first_value);
            v.field("p->last_value");
            v.u32(&mut p.last_value);
            v.field("p->reg_fold");
            v.u64(&mut p.reg_fold);
            v.field("p->reg_fold_matches");
            v.u32(&mut p.reg_fold_matches);
            v.field("p->last_seq");
            v.u64(&mut p.last_seq);
            v.field("p->size");
            v.u8(&mut p.size);
            v.field("p->level");
            v.u8(&mut p.level);
            v.field("p->reported");
            v.bool(&mut p.reported);
        }
        if v.loading() {
            self.slots = Slots::of(&self.site);
            self.order = Order::of(&self.site);
        }
        v.skip(Skip::Unused);
        v.skip(Skip::Derived); // last_site, slots, order
        v.field("d->k");
        v.fact(u64::from(self.k), "the poll threshold (--poll-k)");

        let mut np = self.n_pages;
        v.field("np");
        v.u32(&mut np);
        v.skip(Skip::Derived); // the page table
        if !v.loading() {
            let mut put = 0u32;
            if let Some(t) = &mut self.seen {
                for (pn, pg) in t.iter_mut().enumerate() {
                    let Some(pg) = pg else { continue };
                    let mut w = pn as u32;
                    v.field("v");
                    v.u32(&mut w);
                    v.field("d->seen[pn]");
                    v.bytes(&mut pg[..]);
                    put += 1;
                }
            }
            if put != np {
                v.fail(
                    ResultCode::ErrState,
                    format!("{put} seen-set page(s) allocated, {np} counted"),
                );
            }
        } else if v.ok() {
            self.seen = None;
            self.n_pages = 0;
            if np as usize > PAGES {
                v.fail(ResultCode::ErrFormat, format!("{np} seen-set pages"));
                return;
            }
            if np != 0 {
                self.seen = Some(vec![None; PAGES]);
            }
            for _ in 0..np {
                if !v.ok() {
                    break;
                }
                let mut pn = 0u32;
                v.field("pn");
                v.u32(&mut pn);
                if !v.ok() {
                    break;
                }
                let t = self.seen.as_mut().expect("allocated for np > 0");
                if pn as usize >= PAGES || t[pn as usize].is_some() {
                    v.fail(
                        ResultCode::ErrFormat,
                        format!("seen-set page {pn} (twice, or past the space)"),
                    );
                    break;
                }
                let pg = t[pn as usize].insert(Box::new([0u8; PAGE_BYTES]));
                self.n_pages += 1;
                v.field("pg");
                v.bytes(&mut pg[..]);
            }
        }

        v.field("d->n_blocks_seen");
        v.u64(&mut self.n_blocks_seen);
        v.field("d->n_new_blocks");
        v.u64(&mut self.n_new_blocks);
        v.field("d->n_d1");
        v.u64(&mut self.n_d1);
        v.field("d->n_d2");
        v.u64(&mut self.n_d2);
        v.field("d->n_evicted");
        v.u64(&mut self.n_evicted);
        v.field("d->n_dropped");
        v.u64(&mut self.n_dropped);
        v.field("d->n_sleeps");
        v.u64(&mut self.n_sleeps);
        v.field("d->asleep");
        v.bool(&mut self.asleep);
        v.field("d->n_alloc_fail");
        v.u64(&mut self.n_alloc_fail);
        v.field("d->seq");
        v.u64(&mut self.seq);
        v.field("d->enabled");
        v.fact(u64::from(self.enabled), "whether poll detection is on");
        v.field("d->quiet");
        v.fact(u64::from(self.quiet), "whether poll detection is quiet");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(d: &[Diag]) -> Vec<String> {
        d.iter().map(|x| format!("{x}")).collect()
    }

    #[test]
    fn quiet_reads_are_put_back() {
        let mut d = PollDet::new();
        d.k = 4;
        let mut out = Vec::new();
        let (pc, addr) = (0x0109_005A, 0x0600_9000);
        d.block(0x0109_0052);
        d.read(&mut out, pc, addr, 0, 2, 0);
        let (mut m, before) = (ReadsMark::default(), d.clone());
        d.mark_reads(&mut m);
        for pc in [pc, pc + 4, pc] {
            assert!(d.read_is_quiet(pc, addr));
            d.read(&mut out, pc, addr, 0, 2, 0);
        }
        assert!(out.is_empty() && d != before);
        assert!(!d.read_is_quiet(pc, addr), "the next reaches a level");
        d.set_reads(&m);
        assert!(d == before);
    }

    /// Reads told later in their order, each asked after beforehand ([`PollDet::read_may_wait`]), say nothing then and
    /// leave the detector as if each had been told at once: over sites that fill the table and push others out, a few of
    /// them read often. A site's own read that brings its line is never one of them.
    #[test]
    fn reads_that_may_wait_say_nothing_when_told_later() {
        let (mut at_once, mut later) = (PollDet::new(), PollDet::new());
        (at_once.k, later.k) = (9, 9);
        let (mut said, mut none) = (Vec::new(), Vec::new());
        let mut waiting: Vec<(u32, u32)> = Vec::new();
        let (mut waited, mut longest, mut x) = (0, 0, 1_u32);
        for _ in 0..60_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let site = if x & 7 < 5 { (x >> 8) % 6 } else { (x >> 8) % 400 };
            // the sites change with time, so that more come to their line
            let (pc, value) = (0x1000 + 4 * site + ((waited / 400) << 12), x >> 30);
            let quiet = later.read_may_wait(pc, 0x0600_9000, waiting.len() as u32 + 1);
            if quiet {
                waiting.push((pc, value));
                waited += 1;
                longest = longest.max(waiting.len());
            } else {
                for (pc, value) in waiting.drain(..) {
                    assert_eq!(later.read(&mut none, pc, 0x0600_9000, value, 2, 0), PollLevel::None);
                }
                assert!(none.is_empty(), "{:?}", lines(&none));
            }
            let level = at_once.read(&mut said, pc, 0x0600_9000, value, 2, 0);
            if quiet {
                assert_eq!(level, PollLevel::None);
            } else {
                later.read(&mut Vec::new(), pc, 0x0600_9000, value, 2, 0);
                assert!(at_once == later);
            }
        }
        assert!(waited > 30_000 && longest > 15, "{waited} waited, {longest} at once");
        assert!(
            said.len() > 20 && at_once.n_evicted > 1_000,
            "{} lines, {} pushed out",
            said.len(),
            at_once.n_evicted
        );
    }

    /// Every site is found by its key and none that is gone, as a look through the table finds them: over reads that
    /// fill the table and push sites out, quiet reads put back, a load and a reset.
    #[test]
    fn a_site_is_found_where_a_look_through_the_table_finds_it() {
        fn holds(d: &PollDet) {
            for pc in (0..96).map(|k| 0x0109_0000 + 2 * k) {
                for addr in [0x0600_9000, 0x0600_9002, 0x0C34_8000] {
                    let want = d.sites().iter().position(|s| s.pc == pc && s.addr == addr);
                    assert_eq!(d.slots.find(&d.site, pc, addr), want, "{pc:#x} {addr:#x}");
                }
            }
        }
        let mut d = PollDet::new();
        d.k = 1_000_000;
        let (mut out, mut x) = (Vec::new(), 1u32);
        let mut key = |among: u32| {
            x = x.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            let k = x >> 16;
            let addr = [0x0600_9000, 0x0600_9002, 0x0C34_8000][(k % 3) as usize];
            (0x0109_0000 + 2 * (k / 3 % among), addr)
        };
        for among in [8, 96] {
            for _ in 0..200 {
                let (mut m, before) = (ReadsMark::default(), d.clone());
                d.mark_reads(&mut m);
                for _ in 0..3 {
                    let (pc, addr) = key(among);
                    if d.read_is_quiet(pc, addr) {
                        d.read(&mut out, pc, addr, 0, 2, 0);
                    }
                }
                holds(&d);
                d.set_reads(&m);
                assert!(d == before);
                holds(&d);
                let (pc, addr) = key(among);
                d.read(&mut out, pc, addr, 0, 2, 0);
                holds(&d);
            }
        }
        assert!(d.n_evicted > 50 && out.is_empty());
        let mut again = PollDet::new();
        again.k = d.k;
        let bytes = ngfxe_emu_state::save("test", &mut d).unwrap();
        ngfxe_emu_state::load("test", &mut again, &bytes).unwrap();
        assert!(again == d);
        holds(&again);
        again.reset();
        holds(&again);
    }

    /// Rounds of a loop's reads told at once leave what each read told leaves, up to the round before a line is due or a
    /// site is pushed out, and that round is the next: over tables with findings, with room, full, and full of findings,
    /// and rounds that read a site more than once, its value changing or not.
    #[test]
    fn rounds_told_at_once_are_their_reads_one_by_one() {
        let mut x = 1u32;
        let mut any = |below: u32| {
            x = x.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            (x >> 16) % below
        };
        let read = |d: &mut PollDet, out: &mut Vec<Diag>, r: &PollRead| {
            d.read(out, r.pc, r.addr, r.value, r.size, 0);
        };
        let (mut told, mut full) = (0, 0);
        for case in 0..600 {
            let mut d = PollDet::new();
            d.k = 2 + any(50);
            d.enabled = case % 50 != 0;
            let mut said = Vec::new();
            for _ in 0..[0, 400, 8_000, 40_000][any(4) as usize] {
                let r = PollRead {
                    pc: 0x100 + 2 * any(70),
                    addr: 0x0600_9000,
                    value: any(2),
                    size: 2,
                };
                read(&mut d, &mut said, &r);
            }
            let round: Vec<PollRead> = (0..1 + any(6))
                .map(|_| PollRead {
                    pc: 0x180 + 2 * any(4),
                    addr: 0x0600_9000 + 2 * any(2),
                    value: any(3),
                    size: 2,
                })
                .collect();
            for r in &round {
                read(&mut d, &mut said, r);
            }
            let room = d.room(&round);
            let mut one = d.clone();
            let mut done = 0;
            for n in [0, 1, room / 2, room].map(|n| n.min(room).min(300)) {
                let mut out = Vec::new();
                while done < n {
                    round.iter().for_each(|r| read(&mut one, &mut out, r));
                    done += 1;
                }
                let mut at_once = d.clone();
                at_once.again(&round, done);
                assert!(
                    at_once == one && out.is_empty(),
                    "case {case}: {done} round(s) of {round:?}"
                );
                assert_eq!(at_once.last_site, one.last_site);
            }
            if room < 300 {
                told += u32::from(room > 0);
                let (before, mut out) = (one.clone(), Vec::new());
                round.iter().for_each(|r| read(&mut one, &mut out, r));
                assert!(
                    !out.is_empty() || one.n_evicted != before.n_evicted || one.n_d1 != before.n_d1,
                    "case {case}: a round more than {room} of {round:?} says nothing"
                );
            }
            full += u32::from(d.enabled && d.n_dropped > 0);
        }
        assert!(told > 100 && full > 20, "{told} {full}");
    }

    /// The site a full table gives up is the one a look through it finds, the least recently read that is no finding:
    /// over reads among more keys than slots, some sites reaching a level, some of those begun again by new code, quiet
    /// reads put back, and a load.
    #[test]
    fn the_site_pushed_out_is_the_one_a_look_through_the_table_finds() {
        let gone = |d: &PollDet| {
            let mut pick: Option<usize> = None;
            for (i, c) in d.site.iter().enumerate() {
                if c.level == PollLevel::None as u8
                    && !c.reported
                    && pick.is_none_or(|p| c.last_seq < d.site[p].last_seq)
                {
                    pick = Some(i);
                }
            }
            pick.map(|i| (i, d.site[i].pc))
        };
        let in_order = |d: &PollDet| {
            let mut by: Vec<usize> = (0..d.site.len()).collect();
            by.sort_by_key(|&i| d.site[i].last_seq);
            assert_eq!(d.order.slots().collect::<Vec<_>>(), by);
        };
        let mut d = PollDet::new();
        d.k = 40;
        let (mut out, mut x, mut m) = (Vec::new(), 7u32, ReadsMark::default());
        let mut next = |among: u32| {
            x = x.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            (x >> 16) % among
        };
        let (mut pushed, mut kept) = (0, 0);
        for turn in 0..6_000u32 {
            // now and then one key again and again, so that sites reach their level
            let k = if turn % 512 < 48 { turn / 512 } else { next(80) };
            let pc = 0x0109_0000 + 2 * k;
            if turn % 7 == 0 && d.read_is_quiet(pc, 4) {
                d.mark_reads(&mut m);
                d.read(&mut out, pc, 4, 0, 2, 0);
                in_order(&d);
                d.set_reads(&m);
            }
            let (full, was, n) = (d.site.len() == SLOTS && d.site(pc, 4).is_none(), gone(&d), d.n_evicted);
            d.read(&mut out, pc, 4, 0, 2, 0);
            in_order(&d);
            if full {
                assert_eq!(d.n_evicted - n, u64::from(was.is_some()));
                if let Some((i, old)) = was {
                    assert!(d.site[i].pc == pc && d.site(old, 4).is_none(), "turn {turn}");
                    pushed += 1;
                }
                kept += d.site.iter().filter(|s| s.reported).count();
            }
            if turn % 640 == 639 {
                d.block(turn); // new code: every run begins again
            }
            if turn % 1_500 == 1_499 {
                let mut again = PollDet::new();
                again.k = d.k;
                let bytes = ngfxe_emu_state::save("test", &mut d).unwrap();
                ngfxe_emu_state::load("test", &mut again, &bytes).unwrap();
                in_order(&again);
                d = again;
            }
        }
        assert!(pushed > 200 && kept > 200, "{pushed} pushed out, {kept} kept");
    }

    #[test]
    fn a_spin_is_named_once_and_new_code_restarts_it() {
        let mut d = PollDet::new();
        d.k = 3;
        let mut out = Vec::new();
        d.block(0x0109_0052);
        assert_eq!(d.read(&mut out, 0x0109_005A, 0x0600_9000, 0, 2, 0), PollLevel::None);
        d.block(0x0109_0056); // new code: the run restarts
        assert_eq!(d.site(0x0109_005A, 0x0600_9000).unwrap().reads, 0);
        for _ in 0..2 {
            d.block(0x0109_0052); // seen: the spin continues
            assert_eq!(d.read(&mut out, 0x0109_005A, 0x0600_9000, 0, 2, 0), PollLevel::None);
        }
        d.block(0x0109_0052);
        assert_eq!(d.read(&mut out, 0x0109_005A, 0x0600_9000, 0, 2, 0), PollLevel::D1);
        assert_eq!(
            lines(&out),
            ["POLL pc=0109005a addr=06009000 mask=???????? want=00000000 after=3 reads  [D1, 1 distinct value(s)]"]
        );
        d.block(0x0109_0052);
        assert_eq!(
            d.read(&mut out, 0x0109_005A, 0x0600_9000, 1, 2, 0),
            PollLevel::None,
            "reached once"
        );
        assert_eq!(out.len(), 1, "reported once");
        assert_eq!(d.n_d1, 1);
        assert_eq!(d.site(0x0109_005A, 0x0600_9000).unwrap().distinct_values, 2);
    }

    #[test]
    fn a_sleep_restarts_every_run_once() {
        let mut d = PollDet::new();
        d.k = 2;
        let mut out = Vec::new();
        d.block(0x100);
        d.read(&mut out, 0x100, 0x0600_0000, 7, 4, 0);
        d.sleep();
        d.sleep();
        assert_eq!(d.n_sleeps, 1, "one sleep however many steps");
        assert!(!d.awake());
        assert_eq!(d.site(0x100, 0x0600_0000).unwrap().reads, 0);
        d.block(0x100);
        assert!(d.awake(), "an instruction ends the sleep");
        assert_eq!(d.n_new_blocks, 1, "0x100 was seen before the sleep");
    }

    #[test]
    fn a_full_table_evicts_the_least_recently_read_below_d1() {
        let mut d = PollDet::new();
        d.k = 1_000_000;
        d.quiet = true;
        let mut out = Vec::new();
        for i in 0..SLOTS as u32 {
            d.read(&mut out, 0x1000 + 4 * i, 0x0600_0000, 0, 2, 0);
        }
        // site 0 read again: site 1 is now the least recently read
        d.read(&mut out, 0x1000, 0x0600_0000, 0, 2, 0);
        d.read(&mut out, 0x9000, 0x0600_0000, 0, 2, 0);
        assert_eq!(d.n_evicted, 1);
        assert!(d.site(0x1004, 0x0600_0000).is_none(), "site 1 went");
        assert_eq!(d.sites()[1].pc, 0x9000, "into its slot");
        // every slot a finding: a read is dropped, counted
        let mut e = PollDet::new();
        e.k = 1;
        e.quiet = true;
        for i in 0..SLOTS as u32 {
            assert_eq!(e.read(&mut out, i, 0x0600_0000, 0, 2, 0), PollLevel::D1);
        }
        assert_eq!(e.read(&mut out, 0xFFFF, 0x0600_0000, 0, 2, 0), PollLevel::None);
        assert_eq!(e.n_dropped, 1);
        assert!(out.is_empty(), "quiet prints nothing");
    }

    #[test]
    fn a_reset_keeps_k_and_the_pages() {
        let mut d = PollDet::new();
        d.k = 7;
        d.block(0x0100_0000);
        d.block(0x0200_0000);
        let mut out = Vec::new();
        d.read(&mut out, 1, 2, 3, 4, 0);
        d.reset();
        assert_eq!((d.k, d.pages(), d.sites().len(), d.n_blocks_seen), (7, 2, 0, 0));
        d.block(0x0100_0000);
        assert_eq!(d.n_new_blocks, 1, "the pages are zeroed: new again");
        assert_eq!(d.pages(), 2, "and no page is allocated twice");
    }

    #[test]
    fn the_report_is_the_recorded_one() {
        let mut d = PollDet::new();
        assert_eq!(d.report(), ["poll: no MMIO reads observed"]);
        d.k = 2;
        d.quiet = true;
        let mut out = Vec::new();
        d.block(0x10);
        d.read(&mut out, 0x10, 0x20, 5, 2, 0);
        d.read(&mut out, 0x10, 0x20, 5, 2, 0);
        d.read(&mut out, 0x14, 0x24, 5, 2, 0);
        assert_eq!(
            d.report(),
            [
                "poll: 2 site(s), 1 D1, 0 D2, threshold K=2  (0 evicted, 0 read(s) dropped; 1 distinct pc(s) over 1 \
                 page(s); 0 sleep(s))",
                "  pc=00000010 addr=00000020 reads=2      distinct=1   D1",
                "  pc=00000014 addr=00000024 reads=1      distinct=1   ",
            ]
        );
    }

    /// `counts_only_page` agrees with `counts_only` per halfword: a page never executed, a page partly executed (and
    /// its neighbour), detection off.
    #[test]
    fn a_page_s_answers_are_each_halfword_s() {
        let mut d = PollDet::new();
        let each = |d: &PollDet, base: u32| -> [u64; 32] {
            let mut w = [0u64; 32];
            for i in 0..2048u32 {
                if d.counts_only(base + 2 * i) {
                    w[(i / 64) as usize] |= 1 << (i % 64);
                }
            }
            w
        };
        assert_eq!(d.counts_only_page(0x0109_3000), [0; 32], "nothing executed");
        for pc in [
            0x0109_3000,
            0x0109_3002,
            0x0109_307E,
            0x0109_3FFE,
            0x0109_2FFE,
            0x0109_4000,
            0x0109_3804,
        ] {
            d.block(pc);
        }
        for base in [0x0109_2000, 0x0109_3000, 0x0109_4000, 0x0200_0000] {
            assert_eq!(d.counts_only_page(base), each(&d, base), "page {base:#x}");
        }
        assert_eq!(
            d.counts_only_page(0x0109_3804),
            d.counts_only_page(0x0109_3000),
            "its 4 KiB page"
        );
        d.enabled = false;
        assert_eq!(
            d.counts_only_page(0x0200_0000),
            [u64::MAX; 32],
            "off: every instruction counts only"
        );
    }
}
