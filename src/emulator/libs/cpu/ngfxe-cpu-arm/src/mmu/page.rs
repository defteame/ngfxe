// SPDX-License-Identifier: MPL-2.0

//! The page MMU: ARMv4's two-level translation as the TI925T runs it and the 7610's software uses it (its boot code
//! builds sections and coarse tables of small pages).
//!
//! - The first level: 4,096 entries at the table base (c2, bits 31:14), one per megabyte of the modified virtual
//!   address. An entry is a fault (bits 1:0 = `00`), a section (`10`: its base in bits 31:20, its access bits in
//!   11:10), a coarse table (`01`: 256 second-level entries from bits 31:10, one per 4 KiB) or a fine table (`11`: 1,024
//!   from bits 31:12, one per 1 KiB); its domain is in bits 8:5.
//! - The second level: a fault (`00`), a large page (`01`: 64 KiB from bits 31:16, the entry repeated over its 64 KiB),
//!   a small page (`10`: 4 KiB from bits 31:12) or, in a fine table, a tiny page (`11`: 1 KiB from bits 31:10). A large
//!   or small page holds four pairs of access bits in bits 11:4, one per quarter of the page (its sub-pages of 16 KiB
//!   and 1 KiB), the first quarter's in bits 5:4; a tiny page one pair, in bits 5:4. A tiny page's entry in a coarse
//!   table is UNPREDICTABLE in ARMv4 and ARMv5: it is taken as a page translation fault, as QEMU's model takes it \[S\].
//! - The checks, in the architecture's order (the ARM920T's, ARM DDI 0151C §3.7): alignment (c1's A, whether or not the
//!   MMU is on); the first-level entry (an external abort on its walk; a fault entry is a section translation fault);
//!   for a page, the second-level entry (an external abort on its walk; a fault entry is a page translation fault); the
//!   domain (c3: "no access" and the reserved value fault, "client" checks the access bits, "manager" does not); the
//!   access bits with c1's S and R, as the section MMU ([`SectionMmu`](crate::mmu::SectionMmu)) reads them. A fault
//!   reports the section's or the page's status, with the first-level entry's domain where the architecture holds the
//!   domain valid and 0 where it does not (alignment, a first-level walk's abort, a section translation fault).
//! - The fault registers: a data access's fault writes the fault status (c5) and the fault address (c6); a fetch's
//!   writes neither. An external abort the bus answers to an access is recorded with the status of the translation that
//!   gave its address, a section's or a page's, and its domain.
//! - FCSE (c13): a virtual address in the low 32 MiB is modified by the process id (bits 31:25) before translation.
//! - The TLB keeps what the walks find: a section's entry by modified megabyte, a page's two entries over each KiB of
//!   the page. A miss walks the table through the bus's [`ArmBus::table_read`]. A table base write or an "invalidate the
//!   TLB" empties it whole; a single-entry invalidation drops the entry that translates its address, the whole section
//!   or page. It never evicts on its own, so a run sees the tables as they stood when each entry was walked. The part
//!   has two TLBs, one for fetches and one for data, each with its invalidations and its lockdown; one TLB serves both
//!   here and every invalidation reaches it, and c10's lockdown is the coprocessor's registers alone
//!   ([`Ti925tCp15`](crate::cp::Ti925tCp15)). It is not state: a load empties it.
//!
//! Every change that can move a translation a core keeps moves [`Mmu::generation`].

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use crate::bus::ArmBus;
use crate::mmu::section::{C1_A, C1_M, C1_MMU_BITS, C1_R, C1_S, FCSE_PID, allowed};
use crate::mmu::{Access, Fault, Mmu, MmuRegisters, Page, PageBits, Walk};

/// A section's base.
const SECTION_BASE: u32 = 0xFFF0_0000;
/// A section's size less one.
const SECTION_MASK: u32 = 0x000F_FFFF;
/// The TLB's "nothing cached": no entry it keeps has bits 1:0 = `00`.
const NONE: u32 = 0;
/// The TLB's slots in a megabyte: one per KiB, a tiny page's size.
const SLOTS: usize = 1024;

/// What the TLB or a walk gives for an address.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Entry {
    /// A section's first-level entry.
    Section(u32),
    /// A page's first-level entry (a coarse or fine table's) and its second-level entry.
    Page(u32, u32),
}

/// A page's two entries as the TLB keeps them over one KiB; `l2` is [`NONE`] where nothing is cached.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Pair {
    l1: u32,
    l2: u32,
}

/// A slot that caches nothing.
const EMPTY: Pair = Pair { l1: 0, l2: NONE };

/// The slots one bit of [`Pages::filled`] stands for: a small page's.
const GROUP: usize = 4;

/// A megabyte's pages in the TLB.
#[allow(
    clippy::large_stack_frames,
    reason = "a copy holds the 16 KiB of slots; one is made only where a whole core is copied"
)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pages {
    /// A slot per KiB.
    slots: [Pair; SLOTS],
    /// The groups of [`GROUP`] slots filled since the TLB was last emptied, a bit each: every other slot is [`EMPTY`].
    filled: [u64; SLOTS / GROUP / 64],
}

impl Pages {
    const NEW: Self = Self {
        slots: [EMPTY; SLOTS],
        filled: [0; SLOTS / GROUP / 64],
    };

    /// Notes a fill of `n` slots from `first`, a page's ([`span`]): its groups lie in one word.
    #[inline]
    fn note(&mut self, first: usize, n: usize) {
        let group = first / GROUP;
        if let Some(w) = self.filled.get_mut(group / 64) {
            *w |= ((1 << n.div_ceil(GROUP)) - 1) << (group % 64);
        }
    }

    /// Empties the slots filled since the last time.
    fn empty(&mut self) {
        each_bit(&mut self.filled, |group| {
            let first = group * GROUP;
            if let Some(s) = self.slots.get_mut(first..first + GROUP) {
                s.fill(EMPTY);
            }
        });
    }
}

/// Calls `f` with the number of each bit set in `words`, and clears them all.
#[inline]
fn each_bit(words: &mut [u64], mut f: impl FnMut(usize)) {
    for (k, w) in words.iter_mut().enumerate() {
        let mut bits = core::mem::take(w);
        while bits != 0 {
            f(k * 64 + bits.trailing_zeros() as usize);
            bits &= bits - 1;
        }
    }
}

/// An entry checked for an access: the physical page's base and the page's size less one (a section's megabyte, a
/// page's), and what an external abort on the access records (a page's status, else a section's; the domain).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Checked {
    base: u32,
    mask: u32,
    page: bool,
    domain: u8,
}

/// A data access's translation kept for the next ones like it: what the checks of [`PageMmu::check`] gave for one KiB,
/// the smallest piece of memory with one answer. It holds while [`PageMmu::standing`] does.
#[derive(Copy, Clone, Debug)]
struct Kept {
    /// The virtual KiB, with bit 1 for a privileged access and bit 0 set; 0 for none.
    key: u32,
    /// The physical KiB.
    pa: u32,
    /// [`PageMmu`]'s `last` and `bits` after the access.
    last: (bool, u8),
    bits: PageBits,
}

/// The kept translations. Not state: they say what the TLB does.
#[derive(Copy, Clone, Debug)]
struct Keeps {
    /// A read's and a write's.
    data: [Kept; 2],
    /// The page last fetched from by User, and with privilege: one of an address in no page for none.
    code: [Page; 2],
}

impl Keeps {
    const NONE: Self = Self {
        data: [Kept {
            key: 0,
            pa: 0,
            last: (false, 0),
            bits: PageBits {
                cacheable: false,
                bufferable: false,
            },
        }; 2],
        code: [Page {
            va: 1,
            pa: 0,
            mask: KIB_MASK,
        }; 2],
    };
}

impl PartialEq for Keeps {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Keeps {}

/// The offset in a KiB.
const KIB_MASK: u32 = 0x3FF;

/// The TLB's work since the MMU was made: not state.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TlbCounts {
    /// First-level entries read: one each time the TLB misses.
    pub first: u64,
    /// Second-level entries read.
    pub second: u64,
    /// Entries cached, a section's or a page's.
    pub fills: u64,
    /// Times the TLB was emptied whole: an invalidation of every entry, a table base write, a load.
    pub flushes: u64,
    /// Single-entry invalidations.
    pub invalidations: u64,
    /// Fills that took the place of another translation still cached: a page's slots over others, a section over its
    /// megabyte's pages.
    pub replaced: u64,
}

/// What the TLB holds for the 4 KiB around an address ([`PageMmu::held_page`]): one mapping for the four of its KiB, and
/// whether the regime lets the asked privilege read and write there.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HeldPage {
    /// The physical address of the page's first byte.
    pub pa: u32,
    /// Reads pass.
    pub read: bool,
    /// Writes pass.
    pub write: bool,
}

/// What the tables say of the 4 KiB around an address ([`PageMmu::table_page`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TablePage {
    /// The physical address of the page's first byte.
    pub pa: u32,
    /// Its domain.
    pub domain: u8,
    /// Whether its access bits let it be read, and so fetched from, where its domain is a client: by User, then with
    /// privilege.
    pub reads: [bool; 2],
    /// Whether they let it be written there, likewise.
    pub writes: [bool; 2],
}

/// The page MMU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMmu {
    /// c1's [`C1_MMU_BITS`] as last written.
    control: u32,
    /// c2 as written (the walk reads bits 31:14).
    ttb: u32,
    /// c3: sixteen domains, two bits each.
    dacr: u32,
    /// c5: the fault status.
    fsr: u32,
    /// c6: the fault address.
    far: u32,
    /// c13: the FCSE process id, bits 31:25.
    fcse: u32,
    /// The TLB's sections, by modified megabyte; [`NONE`] where none is cached. Not state.
    sections: Box<[u32]>,
    /// The TLB's pages, by modified megabyte: `None` for a megabyte no page of has been cached in. Not state.
    pages: Box<[Option<Box<Pages>>]>,
    /// The megabytes a section or a page was cached in since the TLB was last emptied, a bit each, so emptying it visits
    /// those alone: a system that empties it at each switch of processes fills little of it in between. Not state.
    held: [u64; 64],
    /// The last data access's translation: through a page (else a section), and its domain; for an external abort on
    /// the access. Not state: an abort is taken in the instruction that made the access.
    last: (bool, u8),
    /// Its table entry's bits for the caches. Not state, likewise.
    bits: PageBits,
    /// The last data accesses' translations.
    kept: Keeps,
    /// Moves whenever a translation given may be stale. Not state.
    generation: u32,
    /// The TLB's counts. Not state.
    counts: TlbCounts,
}

impl Default for PageMmu {
    fn default() -> Self {
        Self {
            control: 0,
            ttb: 0,
            dacr: 0,
            fsr: 0,
            far: 0,
            fcse: 0,
            sections: vec![NONE; 4096].into_boxed_slice(),
            pages: (0..4096).map(|_| None).collect::<Vec<_>>().into_boxed_slice(),
            held: [0; 64],
            last: (false, 0),
            bits: PageBits::default(),
            kept: Keeps::NONE,
            generation: 0,
            counts: TlbCounts::default(),
        }
    }
}

/// An entry's domain (bits 8:5 of a first-level entry).
#[inline(always)]
const fn domain_of(l1: u32) -> u8 {
    ((l1 >> 5) & 0xF) as u8
}

/// The TLB slot of modified address `mva` in its megabyte.
#[inline(always)]
const fn slot(mva: u32) -> usize {
    ((mva >> 10) & 0x3FF) as usize
}

/// The slots a page's second-level entry `l2` spans, under first-level entry `l1`: a large page 64, a small page 4, a
/// tiny page 1; `None` for a fault entry, or a tiny page's entry in a coarse table.
#[inline]
const fn span(l1: u32, l2: u32) -> Option<usize> {
    match l2 & 3 {
        0b01 => Some(64),
        0b10 => Some(4),
        0b11 if l1 & 3 == 0b11 => Some(1),
        _ => None,
    }
}

/// A page's base and size less one, from its second-level entry (valid: [`span`] gave it slots).
#[inline]
const fn page_of(l2: u32) -> (u32, u32) {
    match l2 & 3 {
        0b01 => (l2 & 0xFFFF_0000, 0xFFFF),
        0b10 => (l2 & 0xFFFF_F000, 0xFFF),
        _ => (l2 & 0xFFFF_FC00, 0x3FF),
    }
}

/// The access bits a page's entry `l2` gives modified address `mva`: its sub-page's pair (a large page's quarter of 16
/// KiB, a small page's of 1 KiB), a tiny page's one pair.
#[inline]
const fn page_ap(l2: u32, mva: u32) -> u32 {
    let quarter = match l2 & 3 {
        0b01 => (mva >> 14) & 3,
        0b10 => (mva >> 10) & 3,
        _ => 0,
    };
    (l2 >> (4 + 2 * quarter)) & 3
}

/// Whether a large or small page's four sub-pages share their access bits (a tiny page has one sub-page).
#[inline]
const fn one_ap(l2: u32) -> bool {
    let aps = (l2 >> 4) & 0xFF;
    l2 & 3 == 0b11 || aps == (aps & 3) * 0x55
}

impl PageMmu {
    /// A reset MMU: off, every register 0, the TLB empty.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// c1's bits the translation obeys ([`C1_MMU_BITS`]).
    #[must_use]
    pub fn control(&self) -> u32 {
        self.control
    }

    /// Takes c1's [`C1_MMU_BITS`] from a write of the control register. The regime changes when M, S or R move.
    pub fn set_control(&mut self, c1: u32) {
        let v = c1 & C1_MMU_BITS;
        if (v ^ self.control) & (C1_M | C1_S | C1_R) != 0 {
            self.bump();
        }
        self.control = v;
    }

    /// Whether the MMU is on.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.control & C1_M != 0
    }

    /// c2, as written.
    #[must_use]
    pub fn ttb(&self) -> u32 {
        self.ttb
    }

    /// Writes c2: the TLB empties.
    pub fn set_ttb(&mut self, v: u32) {
        self.ttb = v;
        self.flush();
    }

    /// c3.
    #[must_use]
    pub fn dacr(&self) -> u32 {
        self.dacr
    }

    /// Writes c3: the regime changes (the TLB keeps its entries: they are the tables', not the permissions').
    pub fn set_dacr(&mut self, v: u32) {
        self.dacr = v;
        self.bump();
    }

    /// c5.
    #[must_use]
    pub fn fsr(&self) -> u32 {
        self.fsr
    }

    /// Writes c5.
    pub fn set_fsr(&mut self, v: u32) {
        self.fsr = v;
    }

    /// c6.
    #[must_use]
    pub fn far(&self) -> u32 {
        self.far
    }

    /// Writes c6.
    pub fn set_far(&mut self, v: u32) {
        self.far = v;
    }

    /// c13: the FCSE process id (bits 31:25).
    #[must_use]
    pub fn fcse(&self) -> u32 {
        self.fcse
    }

    /// Writes c13: the virtual addresses of the low 32 MiB move, so the regime changes.
    pub fn set_fcse(&mut self, v: u32) {
        self.fcse = v & FCSE_PID;
        self.bump();
    }

    /// Invalidates the whole TLB.
    pub fn flush(&mut self) {
        each_bit(&mut self.held, |mb| {
            if let Some(e) = self.sections.get_mut(mb) {
                *e = NONE;
            }
            if let Some(Some(p)) = self.pages.get_mut(mb) {
                p.empty();
            }
        });
        self.counts.flushes += 1;
        self.bump();
    }

    /// Invalidates the TLB's entry that translates virtual address `va`, the whole section or page (the single-entry
    /// invalidations: c8, c5, 1 and c8, c6, 1).
    pub fn invalidate(&mut self, va: u32) {
        let mva = self.modify(va);
        let mb = (mva >> 20) as usize;
        if let Some(e) = self.sections.get_mut(mb) {
            *e = NONE;
        }
        if let Some(Some(p)) = self.pages.get_mut(mb) {
            let i = slot(mva);
            let held = p.slots.get(i).copied().unwrap_or(EMPTY);
            if let Some(n) = span(held.l1, held.l2) {
                let first = i & !(n - 1);
                if let Some(s) = p.slots.get_mut(first..first + n) {
                    s.fill(EMPTY);
                }
            }
        }
        self.counts.invalidations += 1;
        self.bump();
    }

    /// While this stands, so does every answer [`PageMmu::held_page`] has given: it moves with the regime (c1's M, S and
    /// R among it), with each entry the TLB drops and with each it replaces, not with one it adds.
    #[must_use]
    #[inline]
    pub fn standing(&self) -> (u32, u64) {
        (self.generation, self.counts.replaced)
    }

    /// The TLB's counts since the MMU was made.
    #[must_use]
    pub fn counts(&self) -> TlbCounts {
        self.counts
    }

    /// The physical address of `va` for an instrument: `read` reads a table entry (its physical address in, the entry or
    /// `None` out), first level then second, never the TLB, and nothing is cached, counted or checked. With the MMU off
    /// it answers `va`; a fault entry or an unreadable table answers `None`.
    #[must_use]
    pub fn peek_pa(&self, va: u32, mut read: impl FnMut(u32) -> Option<u32>) -> Option<u32> {
        if !self.enabled() {
            return Some(va);
        }
        let mva = self.modify(va);
        let l1 = read((self.ttb & 0xFFFF_C000) | ((mva >> 20) << 2))?;
        match l1 & 3 {
            0b00 => None,
            0b10 => Some((l1 & SECTION_BASE) | (mva & SECTION_MASK)),
            _ => {
                let l2 = read(Self::second(l1, mva))?;
                span(l1, l2)?;
                let (base, mask) = page_of(l2);
                Some(base | (mva & mask))
            }
        }
    }

    /// What the TLB holds for the 4 KiB around `va`, checked with the regime as it stands for `privileged`; `None` with
    /// the MMU off, or where the TLB does not hold one mapping and one answer for all of its four KiB. Nothing is walked,
    /// cached, counted or recorded.
    #[must_use]
    pub fn held_page(&self, va: u32, privileged: bool) -> Option<HeldPage> {
        if !self.enabled() {
            return None;
        }
        let first = self.modify(va & !0xFFF);
        let at = |mva: u32| {
            let e = self.cached(mva)?;
            let ask = |write| self.check(e, mva, write, privileged);
            let (read, write) = (ask(false).ok(), ask(true).ok());
            let c = read.or(write)?;
            Some(HeldPage {
                pa: c.base | (mva & c.mask),
                read: read.is_some(),
                write: write.is_some(),
            })
        };
        let held = at(first)?;
        for k in 1..4u32 {
            let off = k << 10;
            let same = HeldPage {
                pa: held.pa.wrapping_add(off),
                ..held
            };
            if at(first + off)? != same {
                return None;
            }
        }
        Some(held)
    }

    /// What the TLB holds for the 4 KiB around `va` as the tables said it, whatever the domains' register lets through
    /// ([`PageMmu::lets`]); `None` as for [`PageMmu::held_page`], and where its four KiB differ for either privilege. It
    /// stands while the TLB drops and replaces no entry ([`PageMmu::counts`]) and c1 stays as it is.
    #[must_use]
    pub fn held_entry(&self, va: u32) -> Option<TablePage> {
        if !self.enabled() {
            return None;
        }
        let first = self.modify(va & !0xFFF);
        let page = self.says(self.cached(first)?, first);
        (1..4u32)
            .map(|k| k << 10)
            .all(|off| {
                let want = TablePage {
                    pa: page.pa.wrapping_add(off),
                    ..page
                };
                self.cached(first + off)
                    .is_some_and(|e| self.says(e, first + off) == want)
            })
            .then_some(page)
    }

    /// `page` ([`PageMmu::held_entry`]) checked with the domains' register as it stands for `privileged`: what
    /// [`PageMmu::held_page`] answers for it.
    #[must_use]
    #[inline]
    pub fn lets(&self, page: &TablePage, privileged: bool) -> Option<HeldPage> {
        let (read, write) = match (self.dacr >> (2 * u32::from(page.domain))) & 3 {
            // manager: no permission check
            3 => (true, true),
            1 if privileged => (page.reads[1], page.writes[1]),
            1 => (page.reads[0], page.writes[0]),
            _ => return None,
        };
        (read || write).then_some(HeldPage {
            pa: page.pa,
            read,
            write,
        })
    }

    /// What the tables say of the 4 KiB around `va`, read through `read` as [`PageMmu::peek_pa`] reads them (never the
    /// TLB), and the entries' physical addresses; `None` with the MMU off, for a fault entry, and for a page whose
    /// sub-pages differ or that is smaller than 4 KiB.
    #[must_use]
    pub fn table_page(
        &self,
        va: u32,
        mut read: impl FnMut(u32) -> Option<u32>,
    ) -> Option<(TablePage, (u32, Option<u32>))> {
        if !self.enabled() {
            return None;
        }
        let mva = self.modify(va & !0xFFF);
        let at1 = (self.ttb & 0xFFFF_C000) | ((mva >> 20) << 2);
        let l1 = read(at1)?;
        let (e, at2) = match l1 & 3 {
            0b00 => return None,
            0b10 => (Entry::Section(l1), None),
            _ => {
                let at2 = Self::second(l1, mva);
                let l2 = read(at2)?;
                if span(l1, l2)? < 4 || (l2 & 3 == 0b10 && !one_ap(l2)) {
                    return None;
                }
                (Entry::Page(l1, l2), Some(at2))
            }
        };
        Some((self.says(e, mva), (at1, at2)))
    }

    /// Whether the TLB holds, for any of the 4 KiB around `va`, another translation than the tables' `page`
    /// ([`PageMmu::table_page`]): another place, domain or access bits. What it does not hold is walked when it is met,
    /// and is the tables' then. Nothing is walked, cached or counted.
    #[must_use]
    pub fn holds_other(&self, va: u32, page: &TablePage) -> bool {
        let first = self.modify(va & !0xFFF);
        (0..4u32).map(|k| k << 10).any(|off| {
            let want = TablePage {
                pa: page.pa.wrapping_add(off),
                ..*page
            };
            self.cached(first + off)
                .is_some_and(|e| self.says(e, first + off) != want)
        })
    }

    /// What entry `e` says of modified address `mva`.
    fn says(&self, e: Entry, mva: u32) -> TablePage {
        let (l1, ap, pa) = match e {
            Entry::Section(l1) => (l1, (l1 >> 10) & 3, (l1 & SECTION_BASE) | (mva & SECTION_MASK)),
            Entry::Page(l1, l2) => {
                let (base, mask) = page_of(l2);
                (l1, page_ap(l2, mva), base | (mva & mask))
            }
        };
        TablePage {
            pa,
            domain: domain_of(l1),
            reads: [false, true].map(|privileged| allowed(ap, self.control, false, privileged)),
            writes: [false, true].map(|privileged| allowed(ap, self.control, true, privileged)),
        }
    }

    /// Every register at once, as a state load sets them: the TLB empties.
    pub fn load(&mut self, control: u32, ttb: u32, dacr: u32, fsr: u32, far: u32, fcse: u32) {
        self.control = control & C1_MMU_BITS;
        self.ttb = ttb;
        self.dacr = dacr;
        self.fsr = fsr;
        self.far = far;
        self.fcse = fcse & FCSE_PID;
        self.flush();
    }

    #[inline]
    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.keep_none();
    }

    /// A translation still cached gives way to another one.
    fn replaces(&mut self) {
        self.counts.replaced += 1;
        self.keep_none();
    }

    /// Drops the translations that accesses keep. Whatever makes one stale does it, so a call from elsewhere changes
    /// no answer: a check asks for it, to have a core beside one that keeps them.
    pub fn keep_none(&mut self) {
        self.kept = Keeps::NONE;
    }

    /// The modified virtual address: FCSE's process id added below 32 MiB.
    #[inline(always)]
    fn modify(&self, va: u32) -> u32 {
        if va < 0x0200_0000 { va | self.fcse } else { va }
    }

    /// The physical address of the second-level entry for modified address `mva` under first-level entry `l1`, a
    /// coarse table's (`01`) or a fine table's (`11`).
    #[inline]
    const fn second(l1: u32, mva: u32) -> u32 {
        if l1 & 3 == 0b01 {
            (l1 & 0xFFFF_FC00) | ((mva >> 10) & 0x3FC)
        } else {
            (l1 & 0xFFFF_F000) | ((mva >> 8) & 0xFFC)
        }
    }

    /// The TLB's entry for modified address `mva`, if one is cached.
    #[inline(always)]
    fn cached(&self, mva: u32) -> Option<Entry> {
        let mb = (mva >> 20) as usize;
        let s = self.sections.get(mb).copied().unwrap_or(NONE);
        if s != NONE {
            return Some(Entry::Section(s));
        }
        let p = self.pages.get(mb)?.as_ref()?.slots.get(slot(mva)).copied()?;
        (p.l2 != NONE).then_some(Entry::Page(p.l1, p.l2))
    }

    /// Notes that megabyte `mb` holds an entry.
    #[inline]
    fn hold(&mut self, mb: usize) {
        if let Some(w) = self.held.get_mut(mb / 64) {
            *w |= 1 << (mb % 64);
        }
    }

    /// The entry for modified address `mva`: the TLB's, or walked and cached.
    #[inline]
    fn entry<B: ArmBus>(&mut self, bus: &mut B, mva: u32) -> Result<Entry, Fault> {
        match self.cached(mva) {
            Some(e) => Ok(e),
            None => self.walk(bus, mva),
        }
    }

    /// Walks the tables for modified address `mva`, caching what it finds.
    #[cold]
    #[inline(never)]
    fn walk<B: ArmBus>(&mut self, bus: &mut B, mva: u32) -> Result<Entry, Fault> {
        let mb = (mva >> 20) as usize;
        self.counts.first += 1;
        let d = bus.table_read((self.ttb & 0xFFFF_C000) | ((mva >> 20) << 2));
        if d.abort {
            return Err(Fault {
                status: Fault::WALK_FIRST,
                domain: 0,
            });
        }
        let l1 = d.value;
        match l1 & 3 {
            0b00 => {
                return Err(Fault {
                    status: Fault::TRANSLATION_SECTION,
                    domain: 0,
                });
            }
            0b10 => {
                if let Some(e) = self.sections.get_mut(mb) {
                    *e = l1;
                }
                self.hold(mb);
                if let Some(Some(p)) = self.pages.get(mb)
                    && p.slots.iter().any(|s| s.l2 != NONE)
                {
                    self.replaces();
                }
                self.counts.fills += 1;
                return Ok(Entry::Section(l1));
            }
            _ => {}
        }
        let domain = domain_of(l1);
        self.counts.second += 1;
        let d = bus.table_read(Self::second(l1, mva));
        if d.abort {
            return Err(Fault {
                status: Fault::WALK_SECOND,
                domain,
            });
        }
        let l2 = d.value;
        let Some(n) = span(l1, l2) else {
            return Err(Fault {
                status: Fault::TRANSLATION_PAGE,
                domain,
            });
        };
        self.hold(mb);
        let mut over = false;
        if let Some(cell) = self.pages.get_mut(mb) {
            let p = cell.get_or_insert_with(|| Box::new(Pages::NEW));
            let first = slot(mva) & !(n - 1);
            p.note(first, n);
            if let Some(s) = p.slots.get_mut(first..first + n) {
                over = s.iter().any(|h| h.l2 != NONE && *h != (Pair { l1, l2 }));
                s.fill(Pair { l1, l2 });
            }
        }
        if over {
            self.replaces();
        }
        self.counts.fills += 1;
        Ok(Entry::Page(l1, l2))
    }

    /// An entry's checks for an access at modified address `mva`: the domain, then the access bits.
    #[inline]
    fn check(&self, e: Entry, mva: u32, write: bool, privileged: bool) -> Result<Checked, Fault> {
        let (l1, ap, page, base, mask) = match e {
            Entry::Section(l1) => (l1, (l1 >> 10) & 3, false, l1 & SECTION_BASE, SECTION_MASK),
            Entry::Page(l1, l2) => {
                let (base, mask) = page_of(l2);
                (l1, page_ap(l2, mva), true, base, mask)
            }
        };
        let domain = domain_of(l1);
        let (permission, no_domain) = if page {
            (Fault::PERMISSION_PAGE, Fault::DOMAIN_PAGE)
        } else {
            (Fault::PERMISSION_SECTION, Fault::DOMAIN_SECTION)
        };
        match (self.dacr >> (2 * u32::from(domain))) & 3 {
            // manager: no permission check
            3 => {}
            // client: the access bits
            1 => {
                if !allowed(ap, self.control, write, privileged) {
                    return Err(Fault {
                        status: permission,
                        domain,
                    });
                }
            }
            // no access, and the reserved value
            _ => {
                return Err(Fault {
                    status: no_domain,
                    domain,
                });
            }
        }
        Ok(Checked {
            base,
            mask,
            page,
            domain,
        })
    }

    /// [`Mmu::data`] without the recording.
    #[inline]
    fn data_unrecorded<B: ArmBus>(&mut self, bus: &mut B, va: u32, acc: Access) -> Result<u32, Fault> {
        if self.control & C1_A != 0 && va & u32::from(acc.size.max(1) - 1) != 0 {
            return Err(Fault {
                status: Fault::ALIGNMENT,
                domain: 0,
            });
        }
        // none is kept with the MMU off
        let key = (va & !KIB_MASK) | u32::from(acc.privileged) << 1 | 1;
        let k = self.kept.data[usize::from(acc.write)];
        if k.key == key {
            (self.last, self.bits) = (k.last, k.bits);
            return Ok(k.pa | (va & KIB_MASK));
        }
        if self.control & C1_M == 0 {
            self.bits = PageBits::default();
            return Ok(va);
        }
        self.data_checked(bus, va, acc, key)
    }

    /// [`PageMmu::data_unrecorded`] where the translation is not the one kept: it is kept under `key` from here on.
    fn data_checked<B: ArmBus>(&mut self, bus: &mut B, va: u32, acc: Access, key: u32) -> Result<u32, Fault> {
        let mva = self.modify(va);
        let e = self.entry(bus, mva)?;
        let c = self.check(e, mva, acc.write, acc.privileged)?;
        self.last = (c.page, c.domain);
        self.bits = PageBits::of(match e {
            Entry::Section(l1) => l1,
            Entry::Page(_, l2) => l2,
        });
        let pa = c.base | (mva & c.mask);
        self.kept.data[usize::from(acc.write)] = Kept {
            key,
            pa: pa & !KIB_MASK,
            last: self.last,
            bits: self.bits,
        };
        Ok(pa)
    }
}

impl Mmu for PageMmu {
    const TRANSLATES: bool = true;

    #[inline]
    fn data<B: ArmBus>(&mut self, bus: &mut B, va: u32, acc: Access) -> Result<u32, Fault> {
        let r = self.data_unrecorded(bus, va, acc);
        if let Err(f) = r {
            self.record(f, va);
        }
        r
    }

    /// The fetch's page: a section's megabyte, or a page; a large or small page whose sub-pages differ in their access
    /// bits gives the sub-page alone, so a fetch from another sub-page is checked again.
    fn fetch<B: ArmBus>(&mut self, bus: &mut B, va: u32, privileged: bool) -> Result<Page, Fault> {
        // none is kept with the MMU off
        let k = self.kept.code[usize::from(privileged)];
        if va & !k.mask == k.va {
            return Ok(k);
        }
        if self.control & C1_M == 0 {
            return Ok(Page::FLAT);
        }
        let mva = self.modify(va);
        let e = self.entry(bus, mva)?;
        let c = self.check(e, mva, false, privileged)?;
        let sub = match e {
            Entry::Page(_, l2) if !one_ap(l2) => {
                if l2 & 3 == 0b01 {
                    0x3FFF
                } else {
                    0x3FF
                }
            }
            _ => c.mask,
        };
        let page = Page {
            va: va & !sub,
            pa: c.base | (mva & c.mask & !sub),
            mask: sub,
        };
        self.kept.code[usize::from(privileged)] = page;
        Ok(page)
    }

    /// Records a fault. An external abort the bus answered to an access, which the core reports as a section's with no
    /// domain, is recorded with the status and domain of the translation that gave the access's address.
    #[inline]
    fn record(&mut self, fault: Fault, far: u32) {
        let fault = if fault.status == Fault::EXTERNAL_SECTION && self.enabled() {
            let (page, domain) = self.last;
            Fault {
                status: if page {
                    Fault::EXTERNAL_PAGE
                } else {
                    Fault::EXTERNAL_SECTION
                },
                domain,
            }
        } else {
            fault
        };
        self.fsr = fault.fsr();
        self.far = far;
    }

    #[inline(always)]
    fn page_bits(&self) -> PageBits {
        self.bits
    }

    #[inline(always)]
    fn modified(&self, va: u32) -> u32 {
        self.modify(va)
    }

    fn walk_of(&self, va: u32) -> Option<Walk> {
        if !self.enabled() {
            return None;
        }
        let mva = self.modify(va);
        let first = (self.ttb & 0xFFFF_C000) | ((mva >> 20) << 2);
        Some(match self.cached(mva)? {
            Entry::Section(_) => Walk {
                first,
                second: None,
                mask: SECTION_MASK,
            },
            Entry::Page(l1, l2) => Walk {
                first,
                second: Some(Self::second(l1, mva)),
                mask: page_of(l2).1,
            },
        })
    }

    #[inline(always)]
    fn generation(&self) -> u32 {
        self.generation
    }
}

impl MmuRegisters for PageMmu {
    fn control(&self) -> u32 {
        PageMmu::control(self)
    }
    fn set_control(&mut self, c1: u32) {
        PageMmu::set_control(self, c1);
    }
    fn ttb(&self) -> u32 {
        PageMmu::ttb(self)
    }
    fn set_ttb(&mut self, v: u32) {
        PageMmu::set_ttb(self, v);
    }
    fn dacr(&self) -> u32 {
        PageMmu::dacr(self)
    }
    fn set_dacr(&mut self, v: u32) {
        PageMmu::set_dacr(self, v);
    }
    fn fsr(&self) -> u32 {
        PageMmu::fsr(self)
    }
    fn set_fsr(&mut self, v: u32) {
        PageMmu::set_fsr(self, v);
    }
    fn far(&self) -> u32 {
        PageMmu::far(self)
    }
    fn set_far(&mut self, v: u32) {
        PageMmu::set_far(self, v);
    }
    fn fcse(&self) -> u32 {
        PageMmu::fcse(self)
    }
    fn set_fcse(&mut self, v: u32) {
        PageMmu::set_fcse(self, v);
    }
    fn flush(&mut self) {
        PageMmu::flush(self);
    }
    fn invalidate(&mut self, va: u32) {
        PageMmu::invalidate(self, va);
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use ngfxe_emu_core::Origin;

    use crate::bus::{Ack, Data, FetchRegion};

    /// Translation tables in 64 KiB of RAM at 0x0A00_0000, reads counted; everything else refused. The first level sits
    /// at the RAM's base, its second-level tables above it.
    struct Tables {
        ram: Vec<u8>,
        walks: u32,
    }

    const TABLE: u32 = 0x0A00_0000;
    /// A coarse table's place (1 KiB aligned).
    const COARSE: u32 = TABLE + 0x4000;
    /// A second coarse table's.
    const COARSE2: u32 = TABLE + 0x4400;
    /// A fine table's (4 KiB aligned).
    const FINE: u32 = TABLE + 0x5000;

    impl Tables {
        fn new() -> Self {
            Self {
                ram: vec![0; 0x1_0000],
                walks: 0,
            }
        }
        fn put(&mut self, pa: u32, entry: u32) {
            let at = (pa - TABLE) as usize;
            self.ram[at..at + 4].copy_from_slice(&entry.to_le_bytes());
        }
        /// First-level entry `mb`.
        fn set(&mut self, mb: u32, entry: u32) {
            self.put(TABLE + 4 * mb, entry);
        }
        /// Entry `i` of the second-level table at `table`.
        fn set2(&mut self, table: u32, i: u32, entry: u32) {
            self.put(table + 4 * i, entry);
        }
        fn word(&self, pa: u32) -> Option<u32> {
            let at = pa.wrapping_sub(TABLE) as usize;
            self.ram
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
    }

    impl ArmBus for Tables {
        fn fetch_region(&mut self, _pa: u32) -> Option<FetchRegion> {
            None
        }
        fn fetch32(&mut self, _id: u32, _off: u32) -> [u8; 4] {
            [0; 4]
        }
        fn fetch16(&mut self, _id: u32, _off: u32) -> [u8; 2] {
            [0; 2]
        }
        fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
            self.walks += 1;
            match self.word(pa) {
                Some(v) => Data::ok(v),
                None => Data::aborted(0),
            }
        }
        fn read16(&mut self, _pa: u32, _ctx: &Origin) -> Data {
            Data::aborted(0)
        }
        fn read8(&mut self, _pa: u32, _ctx: &Origin) -> Data {
            Data::aborted(0)
        }
        fn write32(&mut self, _pa: u32, _value: u32, _ctx: &Origin) -> Ack {
            Ack::ABORT
        }
        fn write16(&mut self, _pa: u32, _value: u16, _ctx: &Origin) -> Ack {
            Ack::ABORT
        }
        fn write8(&mut self, _pa: u32, _value: u8, _ctx: &Origin) -> Ack {
            Ack::ABORT
        }
    }

    impl ngfxe_emu_core::StepCrossing for Tables {}

    /// A section entry: base `mb` MiB, access bits `ap`, domain `d`.
    const fn section(mb: u32, ap: u32, d: u32) -> u32 {
        (mb << 20) | (ap << 10) | (d << 5) | 0b1_0010
    }
    /// A coarse table's first-level entry: the table at `at`, domain `d`.
    const fn coarse(at: u32, d: u32) -> u32 {
        at | (d << 5) | 0b1_0001
    }
    /// A fine table's first-level entry.
    const fn fine(at: u32, d: u32) -> u32 {
        at | (d << 5) | 0b1_0011
    }
    /// The four sub-pages' access bits, the first quarter's lowest.
    const fn aps(a: [u32; 4]) -> u32 {
        (a[0] << 4) | (a[1] << 6) | (a[2] << 8) | (a[3] << 10)
    }
    /// A large page's second-level entry: base `pa`, sub-page access bits `a`.
    const fn large(pa: u32, a: [u32; 4]) -> u32 {
        pa | aps(a) | 0b01
    }
    /// A small page's.
    const fn small(pa: u32, a: [u32; 4]) -> u32 {
        pa | aps(a) | 0b10
    }
    /// A tiny page's: base `pa`, access bits `ap`.
    const fn tiny(pa: u32, ap: u32) -> u32 {
        pa | (ap << 4) | 0b11
    }

    const R: Access = Access {
        write: false,
        privileged: true,
        size: 4,
    };
    const W: Access = Access {
        write: true,
        privileged: true,
        size: 4,
    };
    const UR: Access = Access {
        write: false,
        privileged: false,
        size: 4,
    };
    const UW: Access = Access {
        write: true,
        privileged: false,
        size: 4,
    };

    /// The MMU on over the tables, every domain a client, c1's other MMU bits `c1`.
    fn on(c1: u32) -> PageMmu {
        let mut m = PageMmu::new();
        m.set_ttb(TABLE);
        m.set_dacr(0x5555_5555);
        m.set_control(c1 | C1_M);
        m
    }

    #[test]
    fn off_is_the_identity_and_walks_nothing() {
        let mut t = Tables::new();
        let mut m = PageMmu::new();
        assert_eq!(m.data(&mut t, 0x0123_4567, R), Ok(0x0123_4567));
        assert_eq!(m.fetch(&mut t, 0x0123_4566, true), Ok(Page::FLAT));
        assert_eq!((t.walks, m.counts().first), (0, 0));
    }

    #[test]
    fn a_section_maps_its_megabyte_and_the_tlb_keeps_it() {
        let mut t = Tables::new();
        t.set(0x001, section(0x123, 3, 0));
        let mut m = on(0);
        assert_eq!(m.data(&mut t, 0x001F_FFFC, R), Ok(0x123F_FFFC));
        let p = m.fetch(&mut t, 0x0012_3456, true).unwrap();
        assert_eq!((p.va, p.pa, p.mask), (0x0010_0000, 0x1230_0000, 0xF_FFFF));
        assert_eq!(t.walks, 1, "one walk for the megabyte, then the TLB");
        // the table rewritten: the TLB keeps the old entry until it is invalidated
        t.set(0x001, section(0x456, 3, 0));
        assert_eq!(m.data(&mut t, 0x0010_0000, R), Ok(0x1230_0000));
        m.invalidate(0x001A_BCDE);
        assert_eq!(m.data(&mut t, 0x0010_0000, R), Ok(0x4560_0000));
        assert_eq!(
            m.counts(),
            TlbCounts {
                first: 2,
                second: 0,
                fills: 2,
                flushes: 1,
                invalidations: 1,
                replaced: 0,
            },
            "the table base's write emptied it once"
        );
    }

    #[test]
    fn a_coarse_table_maps_small_pages_by_sub_page() {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 2));
        // 0x4000_0000 onto 0x0A01_0000, every quarter AP 11; 0x4000_1000 onto 0x0A01_7000, its quarters 11, 01, 10, 00
        t.set2(COARSE, 0, small(0x0A01_0000, [3; 4]));
        t.set2(COARSE, 1, small(0x0A01_7000, [3, 1, 2, 0]));
        let mut m = on(0);
        assert_eq!(m.data(&mut t, 0x4000_0FFC, UW), Ok(0x0A01_0FFC));
        assert_eq!(m.data(&mut t, 0x4000_1004, UW), Ok(0x0A01_7004));
        // each 1 KiB quarter of the second page by its own access bits: (privileged write, user read, user write)
        for (q, want) in [
            (1, [true, false, false]),
            (2, [true, true, false]),
            (3, [false, false, false]),
        ] {
            let va = 0x4000_1000 + q * 0x400;
            let got = [W, UR, UW].map(|a| m.data(&mut t, va, a).is_ok());
            assert_eq!(got, want, "quarter {q}");
        }
        let f = m.data(&mut t, 0x4000_1C00, R).unwrap_err();
        assert_eq!(
            (f.status, f.domain, m.fsr(), m.far()),
            (Fault::PERMISSION_PAGE, 2, 0x2F, 0x4000_1C00)
        );
        assert_eq!(
            (m.counts().first, m.counts().second, m.counts().fills),
            (2, 2, 2),
            "a walk of both levels per page, then the TLB"
        );
    }

    #[test]
    fn the_tlb_keeps_a_page_until_its_own_entry_is_invalidated() {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 0));
        t.set2(COARSE, 0, small(0x0A01_0000, [3; 4]));
        t.set2(COARSE, 1, small(0x0A01_1000, [3; 4]));
        let mut m = on(0);
        assert_eq!(m.data(&mut t, 0x4000_0000, R), Ok(0x0A01_0000));
        assert_eq!(m.data(&mut t, 0x4000_1000, R), Ok(0x0A01_1000));
        // both pages remapped, the first-level entry too (another table): the TLB keeps what it walked
        t.set2(COARSE, 0, small(0x0A02_0000, [3; 4]));
        t.set2(COARSE, 1, small(0x0A02_1000, [3; 4]));
        t.set(0x400, coarse(COARSE2, 0));
        t.set2(COARSE2, 1, small(0x0A03_1000, [3; 4]));
        assert_eq!(m.data(&mut t, 0x4000_0004, R), Ok(0x0A01_0004));
        // one page's entry invalidated: that page walks again (through the new first-level entry), the other is kept
        let g = m.generation();
        m.invalidate(0x4000_1FFC);
        assert_ne!(m.generation(), g);
        assert_eq!(m.data(&mut t, 0x4000_1008, R), Ok(0x0A03_1008));
        assert_eq!(m.data(&mut t, 0x4000_0008, R), Ok(0x0A01_0008));
        // the table base written: every entry walks again
        m.set_ttb(TABLE);
        t.set2(COARSE2, 0, small(0x0A04_0000, [3; 4]));
        assert_eq!(m.data(&mut t, 0x4000_0008, R), Ok(0x0A04_0008));
    }

    #[test]
    fn a_large_page_spans_64_kib_its_quarters_16_kib_each() {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 1));
        // 0x4001_0000 onto 0x0A03_0000: its entry repeated in the 16 entries of its 64 KiB; quarters 11, 10, 01, 11
        for i in 16..32 {
            t.set2(COARSE, i, large(0x0A03_0000, [3, 2, 1, 3]));
        }
        let mut m = on(0);
        assert_eq!(m.data(&mut t, 0x4001_0000, UW), Ok(0x0A03_0000));
        assert_eq!(m.data(&mut t, 0x4001_FFFC, UW), Ok(0x0A03_FFFC));
        assert_eq!(m.data(&mut t, 0x4001_4000, UR), Ok(0x0A03_4000));
        assert!(
            m.data(&mut t, 0x4001_4000, UW).is_err(),
            "the second quarter: user read-only"
        );
        assert!(
            m.data(&mut t, 0x4001_8000, UR).is_err(),
            "the third quarter: privileged only"
        );
        assert_eq!(m.data(&mut t, 0x4001_8000, W), Ok(0x0A03_8000));
        assert_eq!((t.walks, m.counts().fills), (2, 1), "one walk for the whole 64 KiB");
        // any address of the page drops it all
        m.invalidate(0x4001_C000);
        assert_eq!(m.data(&mut t, 0x4001_0000, R), Ok(0x0A03_0000));
        assert_eq!(t.walks, 4);
    }

    #[test]
    fn a_fine_table_maps_tiny_small_and_large_pages() {
        let mut t = Tables::new();
        t.set(0x500, fine(FINE, 3));
        // a tiny page at 0x5000_0400, a small page (its entry four times) at 0x5000_1000, a large page (64 times) at
        // 0x5001_0000
        t.set2(FINE, 1, tiny(0x0A05_0C00, 3));
        for i in 4..8 {
            t.set2(FINE, i, small(0x0A06_0000, [3; 4]));
        }
        for i in 64..128 {
            t.set2(FINE, i, large(0x0A07_0000, [3; 4]));
        }
        let mut m = on(0);
        assert_eq!(m.data(&mut t, 0x5000_07FC, R), Ok(0x0A05_0FFC));
        assert_eq!(m.data(&mut t, 0x5000_1F00, R), Ok(0x0A06_0F00));
        assert_eq!(m.data(&mut t, 0x5001_ABCC, R), Ok(0x0A07_ABCC));
        // the tiny page alone: its neighbours are fault entries, page translation faults in the fine table's domain
        let f = m.data(&mut t, 0x5000_0800, R).unwrap_err();
        assert_eq!((f.status, f.domain, m.fsr()), (Fault::TRANSLATION_PAGE, 3, 0x37));
        let p = m.fetch(&mut t, 0x5000_0404, true).unwrap();
        assert_eq!((p.va, p.pa, p.mask), (0x5000_0400, 0x0A05_0C00, 0x3FF));
    }

    #[test]
    fn a_tiny_page_s_entry_in_a_coarse_table_is_a_translation_fault() {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 4));
        t.set2(COARSE, 0, tiny(0x0A05_0000, 3));
        let mut m = on(0);
        let f = m.data(&mut t, 0x4000_0000, R).unwrap_err();
        assert_eq!((f.status, f.domain), (Fault::TRANSLATION_PAGE, 4));
        assert_eq!(m.counts().fills, 0, "nothing cached");
    }

    #[test]
    fn the_translation_faults() {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 6));
        let mut m = on(0);
        // a section's: the first-level entry is a fault entry; no domain
        let f = m.data(&mut t, 0x0030_0000, W).unwrap_err();
        assert_eq!((f.status, f.domain), (Fault::TRANSLATION_SECTION, 0));
        assert_eq!((m.fsr(), m.far()), (0x05, 0x0030_0000));
        // a page's: the second-level entry is; the coarse table's domain
        let f = m.data(&mut t, 0x4000_2000, R).unwrap_err();
        assert_eq!(
            (f.status, m.fsr(), m.far()),
            (Fault::TRANSLATION_PAGE, 0x67, 0x4000_2000)
        );
        // a page's translation fault comes before its domain's check: domain 6 no access, the same fault
        m.set_dacr(0);
        assert_eq!(
            m.data(&mut t, 0x4000_2000, R).unwrap_err().status,
            Fault::TRANSLATION_PAGE
        );
        // a fetch's fault records nothing
        m.set_fsr(0);
        m.set_far(0);
        assert!(m.fetch(&mut t, 0x4000_2000, true).is_err());
        assert!(m.fetch(&mut t, 0x0030_0000, true).is_err());
        assert_eq!((m.fsr(), m.far()), (0, 0));
    }

    #[test]
    fn the_domains_on_sections_and_pages() {
        let mut t = Tables::new();
        t.set(0x000, section(0, 0, 3)); // AP 00: no access for a client
        t.set(0x400, coarse(COARSE, 5));
        t.set2(COARSE, 0, small(0x0A01_0000, [0; 4]));
        let mut m = on(0);
        // client: the access bits refuse
        let f = m.data(&mut t, 0x10, R).unwrap_err();
        assert_eq!((f.status, m.fsr()), (Fault::PERMISSION_SECTION, 0x3D));
        let f = m.data(&mut t, 0x4000_0010, R).unwrap_err();
        assert_eq!((f.status, m.fsr()), (Fault::PERMISSION_PAGE, 0x5F));
        // manager: no check
        m.set_dacr((3 << 6) | (3 << 10));
        assert_eq!(m.data(&mut t, 0x10, UW), Ok(0x10));
        assert_eq!(m.data(&mut t, 0x4000_0010, UW), Ok(0x0A01_0010));
        // no access, and the reserved value
        for d in [0, 2] {
            m.set_dacr((d << 6) | (d << 10));
            let f = m.data(&mut t, 0x10, R).unwrap_err();
            assert_eq!((f.status, f.domain, m.fsr()), (Fault::DOMAIN_SECTION, 3, 0x39));
            let f = m.data(&mut t, 0x4000_0010, R).unwrap_err();
            assert_eq!((f.status, f.domain, m.fsr()), (Fault::DOMAIN_PAGE, 5, 0x5B));
        }
    }

    #[test]
    fn a_page_s_access_bits_with_s_and_r() {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 0));
        for ap in 0..4 {
            t.set2(COARSE, ap, small(0x0A01_0000 + (ap << 12), [ap; 4]));
        }
        // (ap, S, R) -> (privileged read, privileged write, user read, user write)
        let rows: [(u32, u32, [bool; 4]); 7] = [
            (0, 0, [false, false, false, false]),
            (0, C1_S, [true, false, false, false]),
            (0, C1_R, [true, false, true, false]),
            (0, C1_S | C1_R, [false, false, false, false]),
            (1, 0, [true, true, false, false]),
            (2, 0, [true, true, true, false]),
            (3, 0, [true, true, true, true]),
        ];
        for (ap, sr, want) in rows {
            let mut m = on(sr);
            let va = 0x4000_0000 + (ap << 12);
            let got = [R, W, UR, UW].map(|a| m.data(&mut t, va, a).is_ok());
            assert_eq!(got, want, "AP {ap}, c1 {sr:#x}");
        }
        // ROM protection: AP 00 with R is read and fetched, never written, in either mode
        let mut m = on(C1_R);
        assert!(m.fetch(&mut t, 0x4000_0100, false).is_ok());
    }

    #[test]
    fn a_fetch_takes_the_page_or_the_sub_page_its_access_bits_allow() {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 0));
        t.set2(COARSE, 0, small(0x0A01_0000, [3; 4]));
        t.set2(COARSE, 1, small(0x0A01_7000, [3, 1, 3, 3]));
        for i in 16..32 {
            t.set2(COARSE, i, large(0x0A03_0000, [3, 3, 1, 3]));
        }
        let mut m = on(0);
        let p = m.fetch(&mut t, 0x4000_0124, false).unwrap();
        assert_eq!(
            (p.va, p.pa, p.mask),
            (0x4000_0000, 0x0A01_0000, 0xFFF),
            "a small page whole"
        );
        let p = m.fetch(&mut t, 0x4000_1C08, false).unwrap();
        assert_eq!(
            (p.va, p.pa, p.mask),
            (0x4000_1C00, 0x0A01_7C00, 0x3FF),
            "its last quarter alone"
        );
        assert!(
            m.fetch(&mut t, 0x4000_1400, false).is_err(),
            "its second quarter: privileged only"
        );
        let p = m.fetch(&mut t, 0x4001_4008, false).unwrap();
        assert_eq!(
            (p.va, p.pa, p.mask),
            (0x4001_4000, 0x0A03_4000, 0x3FFF),
            "a large page's quarter alone"
        );
        let p = m.fetch(&mut t, 0x4001_8000, true).unwrap();
        assert_eq!(p.pa_of(0x4001_8ABC), 0x0A03_8ABC);
    }

    #[test]
    fn alignment_faults_with_a_on_or_off() {
        let mut t = Tables::new();
        let mut m = PageMmu::new();
        let half = Access {
            write: false,
            privileged: true,
            size: 2,
        };
        assert_eq!(m.data(&mut t, 0x1001, half), Ok(0x1001), "A clear: no check");
        m.set_control(C1_A);
        let f = m.data(&mut t, 0x1001, half).unwrap_err();
        assert_eq!((f.status, m.fsr(), m.far()), (Fault::ALIGNMENT, 0x01, 0x1001));
        assert!(m.data(&mut t, 0x1002, W).is_err(), "a word at a halfword");
        assert_eq!(
            m.data(&mut t, 0x1003, Access { size: 1, ..R }),
            Ok(0x1003),
            "a byte anywhere"
        );
        // on: alignment before the walk
        let mut m = on(C1_A);
        assert_eq!(m.data(&mut t, 0x4000_0002, W).unwrap_err().status, Fault::ALIGNMENT);
        assert_eq!(t.walks, 0, "alignment alone");
    }

    #[test]
    fn a_walk_refused_is_an_external_abort_on_its_level() {
        let mut t = Tables::new();
        let mut m = on(0);
        // the second level: its table outside the RAM; the coarse table's domain
        t.set(0x400, coarse(0x2000_0000, 7));
        let f = m.data(&mut t, 0x4000_0000, R).unwrap_err();
        assert_eq!((f.status, f.domain, m.fsr()), (Fault::WALK_SECOND, 7, 0x7E));
        // the first level: the table base outside the RAM; no domain
        m.set_ttb(0x2000_0000);
        let f = m.data(&mut t, 0x10, R).unwrap_err();
        assert_eq!((f.status, f.domain, m.fsr()), (Fault::WALK_FIRST, 0, 0x0C));
    }

    #[test]
    fn an_external_abort_on_an_access_takes_its_translation_s_status() {
        let mut t = Tables::new();
        t.set(0x001, section(0x001, 3, 9));
        t.set(0x400, coarse(COARSE, 10));
        t.set2(COARSE, 0, small(0x0A01_0000, [3; 4]));
        let mut m = on(0);
        let bus = Fault {
            status: Fault::EXTERNAL_SECTION,
            domain: 0,
        };
        // as the core records the bus's refusal of the access just translated
        assert!(m.data(&mut t, 0x0010_0000, R).is_ok());
        m.record(bus, 0x0010_0000);
        assert_eq!(m.fsr(), 0x98, "a section's, domain 9");
        assert!(m.data(&mut t, 0x4000_0000, R).is_ok());
        m.record(bus, 0x4000_0000);
        assert_eq!((m.fsr(), m.far()), (0xAA, 0x4000_0000), "a page's, domain 10");
        // the MMU off: a section's, no domain
        m.set_control(0);
        assert!(m.data(&mut t, 0x10, R).is_ok());
        m.record(bus, 0x10);
        assert_eq!(m.fsr(), 0x08);
    }

    #[test]
    fn fcse_moves_the_low_32_mib_for_pages_too() {
        let mut t = Tables::new();
        // process 2's 0x0000_0000 is modified megabyte 0x040
        t.set(0x040, coarse(COARSE, 0));
        t.set2(COARSE, 0, small(0x0A01_0000, [3; 4]));
        let mut m = on(0);
        m.set_fcse(0x0400_0000 | 0x1234);
        assert_eq!(m.fcse(), 0x0400_0000);
        assert_eq!(m.data(&mut t, 0x0000_0010, R), Ok(0x0A01_0010));
        let p = m.fetch(&mut t, 0x0000_0010, true).unwrap();
        assert_eq!((p.va, p.pa), (0, 0x0A01_0000), "the page's virtual base unmodified");
        // an invalidation by the unmodified address reaches the modified entry
        m.invalidate(0x0000_0FFC);
        t.set2(COARSE, 0, small(0x0A02_0000, [3; 4]));
        assert_eq!(m.data(&mut t, 0x0000_0010, R), Ok(0x0A02_0010));
        let g = m.generation();
        m.set_fcse(0);
        assert_ne!(m.generation(), g);
    }

    #[test]
    fn regime_changes_move_the_generation() {
        let mut m = PageMmu::new();
        let g = m.generation();
        m.set_control(C1_A); // A alone: no fetch moves
        assert_eq!(m.generation(), g);
        m.set_control(C1_A | C1_M);
        assert_ne!(m.generation(), g);
        let changes: [fn(&mut PageMmu); 6] = [
            |m| m.set_ttb(TABLE),
            |m| m.set_dacr(1),
            |m| m.set_control(C1_A | C1_M | C1_S),
            |m| m.set_fcse(1 << 25),
            |m| m.flush(),
            |m| m.invalidate(0x4000_0000),
        ];
        for change in changes {
            let g = m.generation();
            change(&mut m);
            assert_ne!(m.generation(), g);
        }
        // the fault registers move nothing
        let g = m.generation();
        m.set_fsr(1);
        m.set_far(2);
        assert_eq!(m.generation(), g);
    }

    #[test]
    fn a_peek_reads_the_tables_as_they_stand_and_leaves_the_tlb() {
        let mut t = Tables::new();
        t.set(0x001, section(0x123, 0, 0));
        t.set(0x400, coarse(COARSE, 0));
        t.set2(COARSE, 1, small(0x0A01_7000, [0; 4]));
        t.set(0x500, fine(FINE, 0));
        t.set2(FINE, 1, tiny(0x0A05_0C00, 0));
        let off = PageMmu::new();
        assert_eq!(
            off.peek_pa(0x0012_3456, |_| None),
            Some(0x0012_3456),
            "off: the address itself"
        );
        let m = on(0);
        let read = |at: u32| t.word(at);
        // whatever the access bits; a fault entry and an unreadable table answer nothing
        assert_eq!(m.peek_pa(0x001F_FFFC, read), Some(0x123F_FFFC));
        assert_eq!(m.peek_pa(0x4000_1234, read), Some(0x0A01_7234));
        assert_eq!(m.peek_pa(0x5000_0404, read), Some(0x0A05_0C04));
        assert_eq!(m.peek_pa(0x4000_2000, read), None);
        assert_eq!(m.peek_pa(0x0020_0000, read), None);
        assert_eq!(m.peek_pa(0x4000_1234, |_| None), None);
        let counts = TlbCounts {
            flushes: 1,
            ..TlbCounts::default()
        };
        assert_eq!(
            (t.walks, m.counts()),
            (0, counts),
            "nothing walked or counted (the table base's write emptied it)"
        );
    }

    #[test]
    fn a_load_empties_the_tlb() {
        let mut t = Tables::new();
        t.set(0x001, section(0x123, 3, 0));
        let mut m = on(0);
        assert_eq!(m.data(&mut t, 0x0010_0000, R), Ok(0x1230_0000));
        t.set(0x001, section(0x456, 3, 0));
        let (control, ttb, dacr) = (m.control(), m.ttb(), m.dacr());
        let g = m.generation();
        m.load(control, ttb, dacr, 0, 0, 0);
        assert_ne!(m.generation(), g);
        assert_eq!(m.data(&mut t, 0x0010_0000, R), Ok(0x4560_0000));
    }

    /// Tables of every kind of page: 0x4000_0000 a small page, all may write; 0x4000_1000 one that privileged code
    /// alone reaches; 0x4000_2000 one User reads; 0x4000_3000 one whose quarters differ; 0x4001_0000 a large page, its
    /// quarters 11, 10, 01, 11; 0x5000_0000 tiny pages; 0x4010_0000 a section.
    fn every_kind() -> Tables {
        let mut t = Tables::new();
        t.set(0x400, coarse(COARSE, 2));
        for (i, a) in [[3; 4], [1; 4], [2; 4], [3, 1, 2, 0]].into_iter().enumerate() {
            t.set2(COARSE, i as u32, small(0x0A01_0000 + (i as u32) * 0x1000, a));
        }
        for i in 16..32 {
            t.set2(COARSE, i, large(0x0A03_0000, [3, 2, 1, 3]));
        }
        t.set(0x500, fine(FINE, 3));
        for i in 0..4 {
            t.set2(FINE, i, tiny(0x0A05_0000 + i * 0x400, 3));
        }
        t.set(0x401, section(0x123, 1, 4));
        t
    }

    #[test]
    fn a_held_entry_is_the_held_page_of_every_regime() {
        let mut t = every_kind();
        let mut m = on(0);
        let pages = [
            0x4000_0000,
            0x4000_1000,
            0x4000_2000,
            0x4000_3000,
            0x4001_0000,
            0x4001_4000,
            0x401F_F000,
            0x5000_0000,
        ];
        assert_eq!(m.held_entry(0x4000_0000), None, "nothing walked yet");
        m.set_dacr(u32::MAX);
        for va in pages {
            for k in 0..4 {
                assert!(m.data(&mut t, va + k * 0x400, R).is_ok(), "{va:#x}");
            }
        }
        let held = pages.map(|va| m.held_entry(va).is_some());
        assert_eq!(
            held,
            [true, true, true, false, true, true, true, true],
            "one's quarters differ"
        );
        let plain = m.control();
        // no access, a client, the reserved value, a manager
        for dacr in [0, 0x5555_5555, 0xAAAA_AAAA, u32::MAX] {
            for bits in [0, C1_S, C1_R] {
                m.set_dacr(dacr);
                m.set_control(plain | bits);
                for (va, privileged) in pages.into_iter().flat_map(|va| [(va, false), (va, true)]) {
                    if let Some(p) = m.held_entry(va) {
                        let want = m.held_page(va, privileged);
                        assert_eq!(m.lets(&p, privileged), want, "{va:#x} {dacr:#x} {bits:#x} {privileged}");
                    }
                }
            }
        }
        m.invalidate(0x4000_1000);
        assert_eq!(m.held_entry(0x4000_1000), None, "dropped");
    }

    #[test]
    fn a_held_page_is_what_the_tlb_holds() {
        let mut t = every_kind();
        let mut m = on(0);
        let page = |pa, read, write| Some(HeldPage { pa, read, write });
        assert_eq!(m.held_page(0x4000_0000, true), None, "nothing walked yet");
        // the address asked for, its page, and what privileged code and User may do there
        let cases = [
            (
                0x4000_0FFC,
                page(0x0A01_0000, true, true),
                page(0x0A01_0000, true, true),
            ),
            (0x4000_1404, page(0x0A01_1000, true, true), None),
            (
                0x4000_2008,
                page(0x0A01_2000, true, true),
                page(0x0A01_2000, true, false),
            ),
            // no one answer for its four quarters
            (0x4000_3000, None, None),
            (
                0x4001_3000,
                page(0x0A03_3000, true, true),
                page(0x0A03_3000, true, true),
            ),
            (
                0x4001_7FFC,
                page(0x0A03_7000, true, true),
                page(0x0A03_7000, true, false),
            ),
            (0x4001_8000, page(0x0A03_8000, true, true), None),
            // each of the four a mapping of its own
            (0x5000_0400, None, None),
            (0x401F_F123, page(0x123F_F000, true, true), None),
        ];
        for (va, privileged, user) in cases {
            assert!(m.data(&mut t, va & !3, R).is_ok());
            let left = (t.walks, m.counts(), m.fsr(), m.far(), m.generation());
            let got = [true, false].map(|p| m.held_page(va, p));
            assert_eq!(got, [privileged, user], "{va:#x}");
            assert_eq!((t.walks, m.counts(), m.fsr(), m.far(), m.generation()), left);
        }
        // the table rewritten: held as walked, until its entry is invalidated
        t.set2(COARSE, 0, small(0x0A02_0000, [3; 4]));
        assert_eq!(m.held_page(0x4000_0000, true), page(0x0A01_0000, true, true));
        m.invalidate(0x4000_0000);
        assert_eq!(m.held_page(0x4000_0000, true), None);
        // the regime as it stands: a manager's domain, one without access, the MMU off
        m.set_dacr(0x5555_5555 | 3 << 4);
        assert_eq!(m.held_page(0x4000_1000, false), page(0x0A01_1000, true, true));
        m.set_dacr(0x5555_5555 & !(3 << 4));
        assert_eq!(m.held_page(0x4000_1000, true), None);
        m.set_control(0);
        assert_eq!(m.held_page(0x401F_F000, true), None);
    }

    #[test]
    fn a_table_page_is_what_the_tables_say() {
        let t = every_kind();
        let m = on(0);
        let page = |pa, domain, reads, writes| TablePage {
            pa,
            domain,
            reads,
            writes,
        };
        let l1 = |mb: u32| TABLE + 4 * mb;
        let cases = [
            (
                0x4000_0FFC,
                page(0x0A01_0000, 2, [true; 2], [true; 2]),
                (l1(0x400), Some(COARSE)),
            ),
            (
                0x4000_1404,
                page(0x0A01_1000, 2, [false, true], [false, true]),
                (l1(0x400), Some(COARSE + 4)),
            ),
            (
                0x4001_7FFC,
                page(0x0A03_7000, 2, [true; 2], [false, true]),
                (l1(0x400), Some(COARSE + 4 * 23)),
            ),
            (
                0x401F_F123,
                page(0x123F_F000, 4, [false, true], [false, true]),
                (l1(0x401), None),
            ),
        ];
        for (va, want, at) in cases {
            assert_eq!(m.table_page(va, |pa| t.word(pa)), Some((want, at)), "{va:#x}");
            let pa = m.peek_pa(va, |pa| t.word(pa));
            assert_eq!(pa, Some(want.pa | (va & 0xFFF)), "{va:#x}, as a single address");
        }
        // quarters that differ, tiny pages, fault entries of both levels, a table that cannot be read
        for va in [0x4000_3000, 0x5000_0400, 0x4000_4000, 0x6000_0000] {
            assert_eq!(m.table_page(va, |pa| t.word(pa)), None, "{va:#x}");
        }
        assert_eq!(m.table_page(0x4000_0000, |_| None), None);
        assert_eq!(
            PageMmu::new().table_page(0x4000_0000, |pa| t.word(pa)),
            None,
            "the MMU off"
        );
        assert_eq!((t.walks, m.counts()), (0, on(0).counts()), "nothing walked or cached");
    }

    /// The TLB's translation against the tables' after each kind of change: none is another where nothing is held.
    #[test]
    fn a_translation_the_tables_no_longer_say_is_held_until_it_is_dropped() {
        let mut t = every_kind();
        let mut m = on(0);
        let (va, other) = (0x4000_1000, 0x4000_2000);
        let changes = [
            (small(0x0A01_9000, [1; 4]), "elsewhere"),
            (small(0x0A01_1000, [2; 4]), "other access bits"),
        ];
        let said = |m: &PageMmu, t: &Tables, va: u32| m.table_page(va, |pa| t.word(pa)).unwrap().0;
        for (now, what) in changes {
            let was = small(0x0A01_1000, [1; 4]);
            t.set2(COARSE, 1, was);
            m.flush();
            t.set2(COARSE, 1, now);
            assert!(!m.holds_other(va, &said(&m, &t, va)), "{what}: nothing held");
            t.set2(COARSE, 1, was);
            for at in [va + 0xC00, other] {
                assert!(m.data(&mut t, at, R).is_ok());
            }
            assert!(!m.holds_other(va, &said(&m, &t, va)), "{what}: the tables as they were");
            t.set2(COARSE, 1, now);
            // whatever the regime lets through
            for dacr in [m.dacr(), 0] {
                m.set_dacr(dacr);
                assert!(m.holds_other(va, &said(&m, &t, va)), "{what}");
                assert!(!m.holds_other(other, &said(&m, &t, other)), "{what}: its neighbour");
            }
            m.set_dacr(on(0).dacr());
            m.invalidate(va);
            assert!(!m.holds_other(va, &said(&m, &t, va)), "{what}: dropped");
        }
        // the megabyte in another domain, its pages as they were
        assert!(m.data(&mut t, other, R).is_ok());
        t.set(0x400, coarse(COARSE, 3));
        assert!(m.holds_other(other, &said(&m, &t, other)));
    }

    #[test]
    fn what_a_held_page_answers_stands_until_one_goes_or_gives_way() {
        let mut t = every_kind();
        let mut m = on(0);
        let mut was = m.standing();
        let mut moved = |m: &PageMmu| core::mem::replace(&mut was, m.standing()) != m.standing();
        for va in [0x4000_0000, 0x4000_1000, 0x4001_0000, 0x4010_0000] {
            assert!(m.data(&mut t, va, R).is_ok());
        }
        assert!(!moved(&m), "entries added");
        let held = m.held_page(0x4000_1000, true);
        // a large page's walk, from another of its addresses, covers a small one
        for i in 0..16 {
            t.set2(COARSE, i, large(0x0A08_0000, [3; 4]));
        }
        assert!(m.data(&mut t, 0x4000_8000, R).is_ok());
        assert_ne!(m.held_page(0x4000_1000, true), held);
        assert!(moved(&m), "a page in a page's place");
        let held = m.held_page(0x4000_1000, true);
        t.set(0x400, section(0x456, 3, 0));
        assert!(m.data(&mut t, 0x4008_0000, R).is_ok());
        assert_ne!(m.held_page(0x4000_1000, true), held);
        assert!(moved(&m), "a section in its pages' place");
        m.invalidate(0x4000_1000);
        assert!(moved(&m), "an entry dropped");
        m.flush();
        assert!(moved(&m), "the TLB emptied");
        // R in c1: the access bits say something else
        m.set_control(m.control() ^ C1_R);
        assert!(moved(&m), "another regime");
        assert!(!moved(&m));
    }

    /// Emptying the TLB visits what was filled alone, so each kind of entry is tried in each word of the marks and
    /// wherever it can lie in its megabyte.
    #[test]
    fn emptying_the_tlb_leaves_nothing_wherever_it_was_filled() {
        let mut t = Tables::new();
        for i in 0..256 {
            let pa = 0x0A10_0000;
            let e = if i < 128 {
                large(pa + ((i / 16) << 16), [3; 4])
            } else {
                small(pa + (i << 12), [3; 4])
            };
            t.set2(COARSE, i, e);
        }
        for i in 0..1024 {
            t.set2(FINE, i, tiny(0x0A20_0000 + (i << 10), 3));
        }
        let mut m = on(0);
        let left = |m: &PageMmu, mb: u32| {
            let pages = m.pages[mb as usize].as_ref();
            let slots = pages.map_or(0, |p| p.slots.iter().filter(|s| **s != EMPTY).count());
            let marks = pages.map_or(0, |p| p.filled.iter().map(|w| w.count_ones()).sum());
            (usize::from(m.sections[mb as usize] != NONE), slots, marks)
        };
        let held = |m: &PageMmu| m.held.iter().map(|w| w.count_ones()).sum::<u32>();
        // an entry's kind, where it is looked up, the slots it fills and the groups they lie in
        let (s, c, f) = (section(0x456, 3, 0), coarse(COARSE, 0), fine(FINE, 0));
        let kinds = [
            (s, 0x1_2345 & !3, (1, 0, 0)),
            (c, 0x0_0000, (0, 64, 16)),
            (c, 0x7_FC00, (0, 64, 16)),
            (c, 0x8_0000, (0, 4, 1)),
            (c, 0xF_F000, (0, 4, 1)),
            (f, 0x0_0000, (0, 1, 1)),
            (f, 0x4_0400, (0, 1, 1)),
            (f, 0xF_FC00, (0, 1, 1)),
        ];
        for mb in [0, 63, 64, 0x400, 4095] {
            for (l1, off, fills) in kinds {
                t.set(mb, l1);
                assert!(m.data(&mut t, (mb << 20) + off, R).is_ok());
                assert_eq!((left(&m, mb), held(&m)), (fills, 1), "{mb:#x} + {off:#x}");
                m.flush();
                assert_eq!((left(&m, mb), held(&m)), ((0, 0, 0), 0), "{mb:#x} + {off:#x}");
            }
            // a whole megabyte of pages, one of them dropped and walked again, and a section over them
            for (l1, groups) in [(c, 256), (f, 256)] {
                t.set(mb, l1);
                for k in 0..1024 {
                    assert!(m.data(&mut t, (mb << 20) + (k << 10), R).is_ok());
                }
                m.invalidate((mb << 20) + 0x1_0000);
                assert!(m.data(&mut t, (mb << 20) + 0x1_0000, R).is_ok());
                assert_eq!(left(&m, mb), (0, 1024, groups));
                m.invalidate((mb << 20) + 0x1_0000);
                t.set(mb, s);
                assert!(m.data(&mut t, (mb << 20) + 0x1_0000, R).is_ok());
                assert_eq!(left(&m, mb).0, 1);
                m.flush();
                assert_eq!((left(&m, mb), held(&m)), ((0, 0, 0), 0), "{mb:#x}, whole");
            }
        }
        // megabytes together, each emptied
        for mb in [0, 63, 64, 0x400, 4095] {
            t.set(mb, if mb % 2 == 0 { c } else { s });
            assert!(m.data(&mut t, mb << 20, R).is_ok());
        }
        assert_eq!(held(&m), 5);
        let walks = t.walks;
        m.flush();
        for mb in [0, 63, 64, 0x400, 4095] {
            assert_eq!(left(&m, mb), (0, 0, 0), "{mb:#x}, together");
            assert!(m.data(&mut t, mb << 20, R).is_ok());
        }
        assert_eq!(t.walks - walks, 3 * 2 + 2, "each is walked again");
    }

    #[test]
    fn a_fill_over_a_translation_still_cached_is_counted() {
        let mut t = every_kind();
        let mut m = on(0);
        for va in [0x4000_0000, 0x4000_1000, 0x4001_0000, 0x4010_0000] {
            assert!(m.data(&mut t, va, R).is_ok());
        }
        m.invalidate(0x4000_0000);
        assert!(m.data(&mut t, 0x4000_0000, R).is_ok());
        assert_eq!(m.counts().replaced, 0, "each in a place of its own, or one emptied");
        // a small page made part of a large one: the large page's walk, from another of its addresses, covers it
        for i in 0..16 {
            t.set2(COARSE, i, large(0x0A08_0000, [3; 4]));
        }
        assert_eq!(m.data(&mut t, 0x4000_1000, R), Ok(0x0A01_1000), "cached");
        assert_eq!(m.data(&mut t, 0x4000_8000, R), Ok(0x0A08_8000));
        assert_eq!(
            (m.data(&mut t, 0x4000_1000, R), m.counts().replaced),
            (Ok(0x0A08_1000), 1)
        );
        // the megabyte made a section: its walk, from an address no page is cached at, covers the pages
        t.set(0x400, section(0x456, 3, 0));
        assert_eq!(m.data(&mut t, 0x4008_0000, R), Ok(0x4568_0000));
        assert_eq!(
            (m.data(&mut t, 0x4000_1000, R), m.counts().replaced),
            (Ok(0x4560_1000), 2)
        );
    }
}
