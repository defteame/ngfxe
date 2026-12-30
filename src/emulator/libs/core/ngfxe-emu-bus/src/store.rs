// SPDX-License-Identifier: MPL-2.0

//! Stores: memory the node holds once (RAM, ROM and device-owned arrays such as the NOR array and the MDI API RAM). A
//! store has one owner and any number of views. Code reaches it through `&mut Stores`, a split borrow (no `Rc`, no
//! `RefCell`: the Send rule); a device that owns a store gets it from the dispatch.
//!
//! An arena ([`Stores::make_arena`]) puts a master's memories (the UPP MCU's NOR, PDRAM and SRAM) in one power-of-two
//! allocation, so a translator's soft TLB reaches each as one offset from one base. Each store keeps its id, length,
//! bytes, dirty map and watches, so no reader, saved byte or medium sees the difference.
//!
//! Two optional trackers ride on a store's writes, each one branch per bus write when off: a dirty-chunk map (large
//! stores serialise as a base image plus the changed chunks) and write watches (an executable store's writes reach
//! `Processor::invalidate_code`). A device's own write, marked with [`Stores::mark_dirty`], passes the watches too.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::StoreId;
use ngfxe_emu_core::surface::{IoError, ReadAt};

/// Which chunks of a store changed since the last clear: one bit per `1 << shift` bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DirtyMap {
    shift: u8,
    bits: Vec<u64>,
}

impl DirtyMap {
    /// A clean map over `len` bytes.
    #[must_use]
    pub fn new(len: usize, shift: u8) -> DirtyMap {
        let chunks = len.div_ceil(1usize << shift);
        DirtyMap {
            shift,
            bits: vec![0; chunks.div_ceil(64)],
        }
    }

    /// The chunk shift.
    #[must_use]
    pub const fn shift(&self) -> u8 {
        self.shift
    }

    /// Marks the chunks that `[off, off + len)` touches.
    #[inline]
    pub fn mark(&mut self, off: u32, len: u32) {
        if len == 0 {
            return;
        }
        let first = (off >> self.shift) as usize;
        let last = (off.saturating_add(len - 1) >> self.shift) as usize;
        for c in first..=last {
            if let Some(w) = self.bits.get_mut(c / 64) {
                *w |= 1 << (c % 64);
            }
        }
    }

    /// Whether chunk `c` changed.
    #[must_use]
    pub fn is_dirty(&self, c: usize) -> bool {
        self.bits.get(c / 64).is_some_and(|w| w & (1 << (c % 64)) != 0)
    }

    /// The changed chunks, ascending.
    pub fn chunks(&self) -> impl Iterator<Item = usize> + '_ {
        // a map is mostly clean, and one processor asks before each of its runs beside another
        let words = self.bits.iter().enumerate().filter(|(_, w)| **w != 0);
        words.flat_map(|(i, &w)| {
            let mut left = w;
            core::iter::from_fn(move || {
                let b = (left != 0).then(|| left.trailing_zeros() as usize)?;
                left &= left - 1;
                Some(i * 64 + b)
            })
        })
    }

    /// Forgets every change.
    pub fn clear(&mut self) {
        self.bits.fill(0);
    }
}

/// The pages of a store [`Watches`] tells apart, as a shift: 4 KiB, by which the nodes watch their processors' code.
const WATCH_PAGE: u32 = 12;

/// A store's watched ranges, and which of its pages hold one: a write to another page meets none, however many there
/// are. A phone whose program lies in its RAM watches many, and each of its writes there asks.
#[derive(Clone, Debug)]
struct Watches {
    /// `(offset, length)`, in registration order.
    ranges: Vec<(u32, u32)>,
    /// A bit for each page a range reaches into, up to the last such page.
    pages: Vec<u64>,
}

impl Watches {
    const fn new() -> Watches {
        Watches {
            ranges: Vec::new(),
            pages: Vec::new(),
        }
    }

    fn clear(&mut self) {
        self.ranges.clear();
        self.pages.clear();
    }

    fn add(&mut self, off: u32, len: u32) {
        self.ranges.push((off, len));
        let first = (off >> WATCH_PAGE) as usize;
        let last = (off.saturating_add(len.saturating_sub(1)) >> WATCH_PAGE) as usize;
        let (from, to) = (first / 64, last / 64);
        if self.pages.len() <= to {
            self.pages.resize(to + 1, 0);
        }
        for (i, w) in self.pages.iter_mut().enumerate().take(to + 1).skip(from) {
            let low = if i == from { first % 64 } else { 0 };
            let high = if i == to { last % 64 } else { 63 };
            *w |= u64::MAX >> (63 - (high - low)) << low;
        }
    }

    /// Whether `[off, off + len)` overlaps a range.
    #[inline(always)]
    fn meet(&self, off: u32, len: u32) -> bool {
        if self.ranges.is_empty() {
            return false;
        }
        let page = off >> WATCH_PAGE;
        let within = off.saturating_add(len.saturating_sub(1)) >> WATCH_PAGE == page;
        if within
            && self
                .pages
                .get(page as usize / 64)
                .is_none_or(|w| w >> (page % 64) & 1 == 0)
        {
            return false;
        }
        let end = u64::from(off) + u64::from(len);
        self.ranges
            .iter()
            .any(|&(o, l)| u64::from(o) < end && u64::from(off) < u64::from(o) + u64::from(l))
    }
}

/// Where a store's bytes lie.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Home {
    /// Its own box, alone.
    Own,
    /// An arena's owner: its own box holds its bytes, then its members'.
    Owner,
    /// An arena's member: in its owner's box, from `at`.
    Member {
        /// The owning store's index.
        owner: u16,
        /// Its offset in the owning store's box.
        at: usize,
    },
}

/// One store.
#[derive(Clone, Debug)]
pub struct Store {
    name: &'static str,
    /// Its box: an arena owner's also holds its members' bytes; a member's is empty.
    bytes: Box<[u8]>,
    /// Its length, whatever its box holds.
    len: usize,
    home: Home,
    /// The store whose box holds its bytes (itself, or a member's arena owner) and their offset there. Accesses read
    /// these, never `home`: a member costs one more load, not a branch.
    boxed: u16,
    at: usize,
    dirty: Option<DirtyMap>,
    watches: Watches,
}

impl Store {
    /// Its name (diagnostics).
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Its own bytes: none for an arena's member or a lent store.
    #[inline]
    fn own(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or(&[])
    }
}

/// A store as a byte source (a node's medium, such as the NOR's array). It is read between steps, while nothing writes
/// it, so its bytes hold still while the source is held, as `ReadAt` requires. An arena's owner reads as its own part;
/// a member reads as empty.
impl ReadAt for Store {
    fn len(&self) -> u64 {
        self.own().len() as u64
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let Some(rest) = usize::try_from(off).ok().and_then(|at| self.own().get(at..)) else {
            return Ok(0);
        };
        let n = rest.len().min(buf.len());
        if let (Some(dst), Some(src)) = (buf.get_mut(..n), rest.get(..n)) {
            dst.copy_from_slice(src);
        }
        Ok(n)
    }

    fn as_slice(&self) -> Option<&[u8]> {
        Some(self.own())
    }
}

/// A write that landed in a watched range: `(store, offset, length)`.
pub type WatchHit = (StoreId, u32, u32);

/// An arena member's alignment in its owner's box, so a soft TLB's 4 KiB page never straddles two stores.
pub const ARENA_ALIGN: usize = 0x1_0000;

/// A page of zeros, which an arena's maker need not copy.
const ZEROS: [u8; 4096] = [0; 4096];

/// An arena's layout ([`Stores::make_arena`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Arena {
    /// The owning store: its box is the arena.
    pub owner: StoreId,
    /// Every part, the owning store first: id, offset in the box, length.
    pub parts: Vec<(StoreId, usize, usize)>,
    /// The box's length: a power of two, at least every part's end.
    pub span: usize,
}

/// Why [`Stores::make_arena`] refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArenaError {
    /// No store has this id.
    Unknown(StoreId),
    /// The store is in an arena already, named twice, or lent ([`Stores::lend`]).
    Taken(StoreId),
    /// The span overflows the host's address space.
    TooLarge,
}

/// The node's stores, indexed by [`StoreId`].
#[derive(Clone, Debug, Default)]
pub struct Stores {
    stores: Vec<Store>,
    hits: Vec<WatchHit>,
    arenas: Vec<Arena>,
}

impl Stores {
    /// No stores.
    #[must_use]
    pub const fn new() -> Stores {
        Stores {
            stores: Vec::new(),
            hits: Vec::new(),
            arenas: Vec::new(),
        }
    }

    /// Adds a store holding `bytes`.
    pub fn add(&mut self, name: &'static str, bytes: Box<[u8]>) -> StoreId {
        let len = bytes.len();
        let boxed = self.stores.len() as u16;
        self.stores.push(Store {
            name,
            bytes,
            len,
            home: Home::Own,
            boxed,
            at: 0,
            dirty: None,
            watches: Watches::new(),
        });
        StoreId((self.stores.len() - 1) as u16)
    }

    /// Makes an arena at the node's build: `owner`'s box grows to the layout's next power of two and holds `owner`'s
    /// bytes, then each of `members`' in the order given at an [`ARENA_ALIGN`] boundary, the rest zero. A store in an
    /// arena is never lent or split off.
    ///
    /// # Errors
    ///
    /// [`ArenaError`]; nothing changes.
    pub fn make_arena(&mut self, owner: StoreId, members: &[StoreId]) -> Result<&Arena, ArenaError> {
        self.arena_made(owner, members, true, 1)
    }

    /// [`Stores::make_arena`] with no byte copied, for parts added by [`Stores::add_zeroed`] and never written (a debug
    /// build checks). The UPP's NOR image arrives at attach, after the arena: copying 19 MiB of zeros would only slow
    /// the start.
    ///
    /// # Errors
    ///
    /// As [`Stores::make_arena`]'s.
    ///
    /// # Panics
    ///
    /// In a debug build, when a part holds a nonzero byte.
    pub fn make_arena_zeroed(&mut self, owner: StoreId, members: &[StoreId]) -> Result<&Arena, ArenaError> {
        self.arena_made(owner, members, false, 1)
    }

    /// [`Stores::make_arena_zeroed`] spanning `least` bytes at least: for a reader of the arena that takes one span
    /// only (the MCU's translator), whatever the parts' own layout comes to.
    ///
    /// # Errors
    ///
    /// As [`Stores::make_arena`]'s.
    ///
    /// # Panics
    ///
    /// As [`Stores::make_arena_zeroed`]'s.
    pub fn make_arena_zeroed_spanning(
        &mut self,
        owner: StoreId,
        members: &[StoreId],
        least: usize,
    ) -> Result<&Arena, ArenaError> {
        self.arena_made(owner, members, false, least)
    }

    /// [`Stores::make_arena`] spanning `least` bytes at least, as [`Stores::make_arena_zeroed_spanning`]: for a reader
    /// of the arena that comes while the machine runs. A view that has the parts' places finds them anew
    /// ([`View::region_mut`](crate::View::region_mut)).
    ///
    /// # Errors
    ///
    /// As [`Stores::make_arena`]'s.
    pub fn make_arena_spanning(
        &mut self,
        owner: StoreId,
        members: &[StoreId],
        least: usize,
    ) -> Result<&Arena, ArenaError> {
        self.arena_made(owner, members, true, least)
    }

    /// The arena makers: each part copied into the box when `copy`, else asserted zero (debug builds); the span the next
    /// power of two of the layout and of `least`.
    fn arena_made(
        &mut self,
        owner: StoreId,
        members: &[StoreId],
        copy: bool,
        least: usize,
    ) -> Result<&Arena, ArenaError> {
        let mut parts: Vec<(StoreId, usize, usize)> = Vec::with_capacity(members.len() + 1);
        let mut end = 0usize;
        for &id in core::iter::once(&owner).chain(members) {
            let s = self.stores.get(usize::from(id.0)).ok_or(ArenaError::Unknown(id))?;
            if s.home != Home::Own || s.bytes.len() != s.len || parts.iter().any(|p| p.0 == id) {
                return Err(ArenaError::Taken(id));
            }
            let at = if parts.is_empty() {
                0
            } else {
                end.checked_next_multiple_of(ARENA_ALIGN).ok_or(ArenaError::TooLarge)?
            };
            end = at.checked_add(s.len).ok_or(ArenaError::TooLarge)?;
            parts.push((id, at, s.len));
        }
        let span = end
            .max(least)
            .max(1)
            .checked_next_power_of_two()
            .ok_or(ArenaError::TooLarge)?;
        let mut arena = vec![0u8; span].into_boxed_slice();
        for &(id, at, len) in &parts {
            let s = &mut self.stores[usize::from(id.0)];
            if copy {
                // the pages of zeros stay untouched: the host gives an untouched page no memory
                let to = arena[at..at + len].chunks_mut(ZEROS.len());
                for (to, from) in to.zip(s.bytes.chunks(ZEROS.len())) {
                    if *from != ZEROS[..from.len()] {
                        to.copy_from_slice(from);
                    }
                }
            } else {
                debug_assert!(
                    s.bytes.iter().all(|&b| b == 0),
                    "store {} was written before its zeroed arena",
                    s.name
                );
            }
            s.bytes = Box::default();
            s.home = Home::Member { owner: owner.0, at };
            (s.boxed, s.at) = (owner.0, at);
        }
        let o = &mut self.stores[usize::from(owner.0)];
        o.bytes = arena;
        o.home = Home::Owner;
        self.arenas.push(Arena { owner, parts, span });
        Ok(&self.arenas[self.arenas.len() - 1])
    }

    /// The arena store `id` belongs to, as owner or member.
    #[must_use]
    pub fn arena_of(&self, id: StoreId) -> Option<&Arena> {
        self.arenas.iter().find(|a| a.parts.iter().any(|p| p.0 == id))
    }

    /// The whole box of `owner`'s arena; empty for a store that owns none.
    #[must_use]
    pub fn arena(&self, owner: StoreId) -> &[u8] {
        match self.stores.get(usize::from(owner.0)) {
            Some(s) if s.home == Home::Owner => &s.bytes,
            _ => &[],
        }
    }

    /// [`Stores::arena`], to change directly; like [`Stores::bytes_mut`], no dirty mark and no watch.
    pub fn arena_mut(&mut self, owner: StoreId) -> &mut [u8] {
        match self.stores.get_mut(usize::from(owner.0)) {
            Some(s) if s.home == Home::Owner => &mut s.bytes,
            _ => &mut [],
        }
    }

    /// Store `id` as a byte source; `None` for an arena's member and an unknown id.
    #[must_use]
    pub fn source(&self, id: StoreId) -> Option<&Store> {
        self.stores
            .get(usize::from(id.0))
            .filter(|s| !matches!(s.home, Home::Member { .. }))
    }

    /// Store `i`'s box index and byte range there.
    #[inline(always)]
    fn place(&self, i: usize) -> Option<(usize, usize, usize)> {
        let s = self.stores.get(i)?;
        Some((usize::from(s.boxed), s.at, s.at + s.len))
    }

    /// The store whose box holds store `id`'s bytes (a member's arena owner, else itself) and their offset there. A
    /// reader that resolves this once must keep within the store's range itself ([`Stores::boxed_bytes`]).
    #[must_use]
    pub fn locate(&self, id: StoreId) -> Option<(StoreId, usize)> {
        self.stores.get(usize::from(id.0)).map(|s| (StoreId(s.boxed), s.at))
    }

    /// The length of an arena's owner or member (never lent or resized); `None` for any other id.
    #[must_use]
    pub fn arena_len(&self, id: StoreId) -> Option<usize> {
        self.stores
            .get(usize::from(id.0))
            .filter(|s| s.home != Home::Own)
            .map(|s| s.len)
    }

    /// Everything store `id`'s box holds: the whole arena for its owner, nothing for a member, else its bytes. Empty
    /// for an unknown id and a lent store.
    #[inline(always)]
    #[must_use]
    pub fn boxed_bytes(&self, id: StoreId) -> &[u8] {
        self.stores.get(usize::from(id.0)).map_or(&[], |s| &s.bytes)
    }

    /// Adds a zeroed store of `len` bytes.
    pub fn add_zeroed(&mut self, name: &'static str, len: usize) -> StoreId {
        self.add(name, vec![0u8; len].into_boxed_slice())
    }

    /// How many stores there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.stores.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.stores.is_empty()
    }

    /// A store's description.
    #[must_use]
    pub fn store(&self, id: StoreId) -> Option<&Store> {
        self.stores.get(usize::from(id.0))
    }

    /// A store's bytes; empty for an unknown id and a lent store.
    #[inline]
    #[must_use]
    pub fn bytes(&self, id: StoreId) -> &[u8] {
        // kept small so callers inline it (a larger accessor lost the inlining: ~4 % on Phantom Spider)
        match self.stores.get(usize::from(id.0)) {
            Some(s) if s.home == Home::Own => &s.bytes,
            Some(_) => self.arena_bytes(id),
            None => &[],
        }
    }

    /// [`Stores::bytes`] of an arena's owner or member.
    #[inline]
    fn arena_bytes(&self, id: StoreId) -> &[u8] {
        match self.place(usize::from(id.0)) {
            Some((b, lo, hi)) => self.stores[b].bytes.get(lo..hi).unwrap_or(&[]),
            None => &[],
        }
    }

    /// A store's bytes, to change directly, with no dirty mark and no watch: a device marks its change with
    /// [`Stores::mark_dirty`].
    #[inline]
    pub fn bytes_mut(&mut self, id: StoreId) -> &mut [u8] {
        let i = usize::from(id.0);
        if self.stores.get(i).is_some_and(|s| s.home == Home::Own) {
            return &mut self.stores[i].bytes;
        }
        self.arena_bytes_mut(id)
    }

    /// [`Stores::bytes_mut`] of an arena's owner or member.
    #[inline]
    fn arena_bytes_mut(&mut self, id: StoreId) -> &mut [u8] {
        match self.place(usize::from(id.0)) {
            Some((b, lo, hi)) => self.stores[b].bytes.get_mut(lo..hi).unwrap_or(&mut []),
            None => &mut [],
        }
    }

    /// Takes store `id`'s bytes out until [`Stores::put_back`], so one master's fast path holds them alone while the
    /// other stores stay reachable. The store reads as empty meanwhile. No dirty mark, no watch. An unknown id or a
    /// store in an arena lends an empty buffer.
    pub fn lend(&mut self, id: StoreId) -> Box<[u8]> {
        self.stores
            .get_mut(usize::from(id.0))
            .filter(|s| s.home == Home::Own)
            .map(|s| core::mem::take(&mut s.bytes))
            .unwrap_or_default()
    }

    /// Returns the bytes [`Stores::lend`] took from store `id` (its length becomes theirs). A store in an arena takes
    /// nothing back.
    pub fn put_back(&mut self, id: StoreId, bytes: Box<[u8]>) {
        if let Some(s) = self.stores.get_mut(usize::from(id.0))
            && s.home == Home::Own
        {
            s.len = bytes.len();
            s.bytes = bytes;
        }
    }

    /// Takes the whole box of `owner`'s arena out until [`Stores::arena_back`], as [`Stores::lend`] takes a store's
    /// bytes: the arena's stores read as empty meanwhile. Empty for a store that owns none.
    pub fn lend_arena(&mut self, owner: StoreId) -> Box<[u8]> {
        self.stores
            .get_mut(usize::from(owner.0))
            .filter(|s| s.home == Home::Owner)
            .map(|s| core::mem::take(&mut s.bytes))
            .unwrap_or_default()
    }

    /// Returns the box [`Stores::lend_arena`] took from `owner`. A store that owns no arena takes nothing back.
    pub fn arena_back(&mut self, owner: StoreId, bytes: Box<[u8]>) {
        if let Some(s) = self.stores.get_mut(usize::from(owner.0))
            && s.home == Home::Owner
        {
            s.bytes = bytes;
        }
    }

    /// Store `id`'s bytes, mutably, beside a shared view of every other store (two ports of one call that must not
    /// alias). `None` for an unknown id and a store in an arena.
    pub fn split_mut(&mut self, id: StoreId) -> Option<(&mut [u8], StoresExcept<'_>)> {
        let i = usize::from(id.0);
        if self.stores.get(i)?.home != Home::Own {
            return None;
        }
        let (before, rest) = self.stores.split_at_mut(i);
        let (this, after) = rest.split_first_mut()?;
        Some((
            &mut this.bytes,
            StoresExcept {
                before,
                after,
                split: id,
            },
        ))
    }

    /// Starts tracking changed chunks of `1 << shift` bytes.
    pub fn track_dirty(&mut self, id: StoreId, shift: u8) {
        if let Some(s) = self.stores.get_mut(usize::from(id.0)) {
            s.dirty = Some(DirtyMap::new(s.len, shift));
        }
    }

    /// The changed-chunk map, when tracked.
    #[must_use]
    pub fn dirty(&self, id: StoreId) -> Option<&DirtyMap> {
        self.stores.get(usize::from(id.0)).and_then(|s| s.dirty.as_ref())
    }

    /// The changed-chunk map, when tracked, to clear.
    pub fn dirty_mut(&mut self, id: StoreId) -> Option<&mut DirtyMap> {
        self.stores.get_mut(usize::from(id.0)).and_then(|s| s.dirty.as_mut())
    }

    /// Marks `[off, off + len)` changed by a device's own write, in the dirty map and the write watches as a bus write
    /// does: pre-decoded code there must go. An unwatched store pays one branch.
    pub fn mark_dirty(&mut self, id: StoreId, off: u32, len: u32) {
        let Some(s) = self.stores.get_mut(usize::from(id.0)) else {
            return;
        };
        if len != 0 {
            note(s, &mut self.hits, id, off, len);
        }
    }

    /// Whether any store is watched.
    #[must_use]
    pub fn any_watched(&self) -> bool {
        self.stores.iter().any(|s| !s.watches.ranges.is_empty())
    }

    /// The watched ranges of a store, `(offset, length)`, in registration order (empty for an unknown id).
    #[must_use]
    pub fn watches(&self, id: StoreId) -> &[(u32, u32)] {
        self.stores.get(usize::from(id.0)).map_or(&[], |s| &s.watches.ranges)
    }

    /// Whether a watch hit waits to be taken.
    #[must_use]
    pub fn has_hits(&self) -> bool {
        !self.hits.is_empty()
    }

    /// Watches `[off, off + len)` of a store: a bus write or a marked device write there is recorded
    /// ([`Stores::take_hits`]).
    pub fn watch(&mut self, id: StoreId, off: u32, len: u32) {
        if let Some(s) = self.stores.get_mut(usize::from(id.0)) {
            s.watches.add(off, len);
        }
    }

    /// Watches `ranges` of a store, `(offset, length)` each, in place of what it watched.
    pub fn set_watches(&mut self, id: StoreId, ranges: &[(u32, u32)]) {
        if let Some(s) = self.stores.get_mut(usize::from(id.0)) {
            s.watches.clear();
            for &(off, len) in ranges {
                s.watches.add(off, len);
            }
        }
    }

    /// Hands every recorded watch hit to `f`, oldest first, keeping the buffer's capacity.
    pub fn take_hits(&mut self, mut f: impl FnMut(WatchHit)) {
        for h in self.hits.drain(..) {
            f(h);
        }
    }

    /// The bus's write into a store: the bytes, the dirty map, the watches. `false` (nothing written) when the
    /// range is outside the store.
    #[inline]
    pub(crate) fn write(&mut self, id: StoreId, off: u32, src: &[u8]) -> bool {
        if self.stores.get(usize::from(id.0)).is_some_and(|s| s.home == Home::Own) {
            return self.write_own(id, off, src);
        }
        self.write_arena(id, off, src)
    }

    /// [`Stores::write`] of a store outside any arena.
    #[inline]
    fn write_own(&mut self, id: StoreId, off: u32, src: &[u8]) -> bool {
        let Some(s) = self.stores.get_mut(usize::from(id.0)) else {
            return false;
        };
        let at = off as usize;
        let Some(dst) = s.bytes.get_mut(at..at + src.len()) else {
            return false;
        };
        put(dst, src);
        note(s, &mut self.hits, id, off, src.len() as u32);
        true
    }

    /// [`Stores::write`] of an arena's owner or member.
    #[inline(never)]
    fn write_arena(&mut self, id: StoreId, off: u32, src: &[u8]) -> bool {
        let Some((b, lo, hi)) = self.place(usize::from(id.0)) else {
            return false;
        };
        let Some((at, end)) = lo
            .checked_add(off as usize)
            .and_then(|at| Some((at, at.checked_add(src.len())?)))
            .filter(|&(_, end)| end <= hi)
        else {
            return false;
        };
        let Some(dst) = self.stores[b].bytes.get_mut(at..end) else {
            return false;
        };
        put(dst, src);
        let s = &mut self.stores[usize::from(id.0)];
        note(s, &mut self.hits, id, off, src.len() as u32);
        true
    }

    /// `n` bytes at offset `at` of box `boxed`; `None` past `end` (the store's end there).
    #[inline(always)]
    pub(crate) fn read_boxed(&self, boxed: StoreId, at: u32, end: u32, n: usize) -> Option<&[u8]> {
        let at = at as usize;
        let stop = at.checked_add(n).filter(|&e| e <= end as usize)?;
        self.stores.get(usize::from(boxed.0))?.bytes.get(at..stop)
    }

    /// Writes at offset `at` of box `boxed` (nothing past `end`, the store's end there) and notes store `id`'s dirty
    /// map and watches at `off`, as [`Stores::write`].
    #[inline]
    pub(crate) fn write_boxed(&mut self, id: StoreId, off: u32, boxed: StoreId, at: u32, end: u32, src: &[u8]) -> bool {
        let at = at as usize;
        let Some(stop) = at.checked_add(src.len()).filter(|&e| e <= end as usize) else {
            return false;
        };
        let Some(dst) = self
            .stores
            .get_mut(usize::from(boxed.0))
            .and_then(|b| b.bytes.get_mut(at..stop))
        else {
            return false;
        };
        put(dst, src);
        let Some(s) = self.stores.get_mut(usize::from(id.0)) else {
            return true;
        };
        note(s, &mut self.hits, id, off, src.len() as u32);
        true
    }

    /// The bus's read from a store: `n` bytes at `off`, or `None` outside it.
    #[inline(always)]
    pub(crate) fn read(&self, id: StoreId, off: u32, n: usize) -> Option<&[u8]> {
        let at = off as usize;
        match self.stores.get(usize::from(id.0)) {
            Some(s) if s.home == Home::Own => s.bytes.get(at..at + n),
            Some(_) => self.arena_bytes(id).get(at..at + n),
            None => None,
        }
    }
}

/// Copies a write's bytes: 1, 2 or 4 without a `memcpy` call (every store instruction takes this path), others by
/// `copy_from_slice`.
#[inline(always)]
fn put(dst: &mut [u8], src: &[u8]) {
    match (dst, src) {
        ([d], [x]) => *d = *x,
        ([d0, d1], [x0, x1]) => (*d0, *d1) = (*x0, *x1),
        ([d0, d1, d2, d3], [x0, x1, x2, x3]) => (*d0, *d1, *d2, *d3) = (*x0, *x1, *x2, *x3),
        (dst, src) => dst.copy_from_slice(src),
    }
}

/// Notes a write in store `s` (id `id`): its dirty map, and a hit when it lands in a watch. A free function, so a
/// writer holding its store need not index the stores again.
#[inline(always)]
fn note(s: &mut Store, hits: &mut Vec<WatchHit>, id: StoreId, off: u32, len: u32) {
    if let Some(d) = &mut s.dirty {
        d.mark(off, len);
    }
    if s.watches.meet(off, len) {
        hits.push((id, off, len));
    }
}

/// Every store but one, read-only ([`Stores::split_mut`]); an arena's members read through their owner.
#[derive(Debug)]
pub struct StoresExcept<'a> {
    before: &'a [Store],
    after: &'a [Store],
    split: StoreId,
}

impl StoresExcept<'_> {
    /// A store's bytes; empty for the store split off and for an unknown id.
    #[must_use]
    pub fn bytes(&self, id: StoreId) -> &[u8] {
        let Some(s) = self.get(usize::from(id.0)) else {
            return &[];
        };
        match s.home {
            Home::Member { owner, at } => self
                .get(usize::from(owner))
                .and_then(|o| o.bytes.get(at..at + s.len))
                .unwrap_or(&[]),
            Home::Own | Home::Owner => s.own(),
        }
    }

    /// Store `i`, but the one split off.
    fn get(&self, i: usize) -> Option<&Store> {
        let s = usize::from(self.split.0);
        match i.cmp(&s) {
            core::cmp::Ordering::Less => self.before.get(i),
            core::cmp::Ordering::Equal => None,
            core::cmp::Ordering::Greater => self.after.get(i - s - 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store is a byte source over its bytes: a range, its end, the slice.
    #[test]
    fn a_store_reads_as_a_byte_source() {
        let mut s = Stores::new();
        let die = s.add("die", alloc::vec![1u8, 2, 3, 4, 5].into_boxed_slice());
        s.bytes_mut(die)[4] = 9;
        let src: &dyn ReadAt = s.store(die).expect("the die");
        assert_eq!((src.len(), src.as_slice()), (5, Some(&[1u8, 2, 3, 4, 9][..])));
        let mut buf = [0u8; 4];
        assert_eq!(src.read_at(3, &mut buf), Ok(2));
        assert_eq!(buf[..2], [4, 9]);
        assert_eq!(src.read_at(5, &mut buf), Ok(0));
        assert_eq!(src.read_at(u64::MAX, &mut buf), Ok(0));
        assert!(src.read_exact_at(2, &mut buf).is_err(), "past its end");
    }

    #[test]
    fn a_lent_store_reads_empty_until_its_bytes_come_back() {
        let mut s = Stores::new();
        let a = s.add("a", alloc::vec![1u8, 2, 3].into_boxed_slice());
        let b = s.add_zeroed("b", 2);
        let mut lent = s.lend(a);
        assert!(s.bytes(a).is_empty());
        lent[0] = 9;
        s.bytes_mut(b)[1] = 5;
        s.put_back(a, lent);
        assert_eq!(s.bytes(a), [9, 2, 3]);
        assert_eq!(s.bytes(b), [0, 5]);
        assert!(s.lend(StoreId(7)).is_empty());
    }

    #[test]
    fn split_lends_one_store_mutably_beside_the_others() {
        let mut s = Stores::new();
        let a = s.add_zeroed("a", 4);
        let b = s.add("b", alloc::vec![7u8; 2].into_boxed_slice());
        let c = s.add("c", alloc::vec![9u8; 3].into_boxed_slice());
        let (bm, rest) = s.split_mut(b).unwrap();
        bm[0] = 1;
        assert_eq!(
            (rest.bytes(a).len(), rest.bytes(b).len(), rest.bytes(c)),
            (4, 0, &[9u8, 9, 9][..])
        );
        assert_eq!(s.bytes(b), &[1, 7]);
        assert!(s.split_mut(StoreId(3)).is_none());
    }

    #[test]
    fn dirty_chunks_and_watches() {
        let mut s = Stores::new();
        let ram = s.add_zeroed("ram", 0x4000);
        s.track_dirty(ram, 12);
        s.watch(ram, 0x2000, 0x10);
        assert!(s.write(ram, 0x0FFE, &[1, 2, 3, 4]), "straddles chunks 0 and 1");
        assert!(s.write(ram, 0x2008, &[5]));
        assert!(!s.write(ram, 0x3FFF, &[1, 2]), "past the end: nothing written");
        let chunks: Vec<usize> = s.dirty(ram).unwrap().chunks().collect();
        assert_eq!(chunks, [0, 1, 2]);
        let mut hits = Vec::new();
        s.take_hits(|h| hits.push(h));
        assert_eq!(hits, [(ram, 0x2008, 1)]);
        assert_eq!(s.read(ram, 0x0FFE, 4), Some(&[1u8, 2, 3, 4][..]));
        s.dirty_mut(ram).unwrap().clear();
        assert_eq!(s.dirty(ram).unwrap().chunks().count(), 0);
        assert!(s.bytes(StoreId(9)).is_empty());
    }

    /// A device's own write, marked, passes the watches as a bus write does; an unwatched store and a mark outside the
    /// watch record nothing, and neither does an empty mark.
    #[test]
    fn a_device_s_own_write_passes_the_watches() {
        let mut s = Stores::new();
        let die = s.add_zeroed("die", 0x1000);
        let other = s.add_zeroed("other", 0x100);
        assert!(!s.any_watched());
        s.bytes_mut(die)[0x10] = 0; // a device's own write
        s.mark_dirty(die, 0x10, 2);
        s.mark_dirty(other, 0, 4);
        assert!(!s.has_hits(), "nothing is watched: nothing recorded");
        s.watch(die, 0x800, 0x100);
        assert!(s.any_watched());
        assert_eq!(s.watches(die), &[(0x800, 0x100)]);
        s.mark_dirty(die, 0x7FF, 2); // straddles the watch's start
        s.mark_dirty(die, 0x900, 0x10); // past it
        s.mark_dirty(die, 0x880, 0); // empty
        s.mark_dirty(StoreId(7), 0, 1); // no such store
        assert!(s.write(die, 0x8FE, &[1, 2]));
        let mut hits = Vec::new();
        s.take_hits(|h| hits.push(h));
        assert_eq!(hits, [(die, 0x7FF, 2), (die, 0x8FE, 2)]);
        assert!(!s.has_hits());
    }

    /// However many ranges are watched and wherever they lie, a write is noted where it overlaps one and nowhere else:
    /// each compared with every range.
    #[test]
    fn a_write_is_noted_where_it_meets_a_watch_alone() {
        const LEN: u32 = 0x9_0000;
        let mut r = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = |n: u32| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r >> 20) as u32 % n
        };
        let mut s = Stores::new();
        let ram = s.add_zeroed("ram", LEN as usize);
        let (mut met, mut missed) = (0, 0);
        for round in 0..60u32 {
            let mut ranges: Vec<(u32, u32)> = (0..round % 20)
                .map(|_| match next(3) {
                    0 => (next(LEN >> 12) << 12, (1 + next(70)) << 12),
                    1 => (next(LEN), 1 + next(64)),
                    _ => (next(LEN), next(0x3000)),
                })
                .collect();
            s.set_watches(ram, &ranges);
            if round % 3 == 0 {
                let one = (next(LEN), 1 + next(0x2000));
                s.watch(ram, one.0, one.1);
                ranges.push(one);
            }
            assert_eq!(s.watches(ram), ranges);
            for _ in 0..400 {
                // most writes at a range's edge
                let near = match ranges.get(next(24) as usize) {
                    Some(&(o, l)) => {
                        let edge = if next(2) == 0 { o } else { o + l };
                        (edge + next(12)).saturating_sub(6)
                    }
                    None => next(LEN),
                };
                let len = [1, 2, 4, 32, 0x1001][next(5) as usize];
                s.mark_dirty(ram, near, len);
                let want = ranges.iter().any(|&(o, l)| o < near + len && near < o + l);
                let mut hits = Vec::new();
                s.take_hits(|h| hits.push(h));
                let noted: &[WatchHit] = if want { &[(ram, near, len)] } else { &[] };
                assert_eq!(hits, noted, "{near:#x}, {len}: {ranges:x?}");
                if want {
                    met += 1;
                } else {
                    missed += 1;
                }
            }
        }
        assert!(met > 1_000 && missed > 1_000, "{met} and {missed}");
    }

    /// Four stores: `nor` to own an arena, `a` and `c` its members (out of id order; `c` with a dirty map and a
    /// watch), and `alone`.
    fn an_arena() -> (Stores, [StoreId; 4]) {
        let mut s = Stores::new();
        let a = s.add("a", alloc::vec![1u8, 2, 3].into_boxed_slice());
        let nor = s.add("nor", (0..0x1_0003u32).map(|i| i as u8).collect());
        let c = s.add_zeroed("c", 0x2000);
        let alone = s.add("alone", alloc::vec![7u8; 4].into_boxed_slice());
        s.track_dirty(c, 12);
        s.watch(c, 0x1000, 0x10);
        s.bytes_mut(c)[0x1FFF] = 9;
        (s, [a, nor, c, alone])
    }

    /// An arena made to span a given size at least takes it, its parts where the layout puts them; a size below the
    /// layout's leaves the span the layout's.
    #[test]
    fn an_arena_spans_the_size_asked_at_least() {
        let mut s = Stores::new();
        let owner = s.add_zeroed("owner", 0x1_0003);
        let member = s.add_zeroed("member", 0x2000);
        let ar = s
            .make_arena_zeroed_spanning(owner, &[member], 0x10_0000)
            .expect("an arena")
            .clone();
        assert_eq!(ar.parts, [(owner, 0, 0x1_0003), (member, 0x2_0000, 0x2000)]);
        assert_eq!((ar.span, s.arena(owner).len()), (0x10_0000, 0x10_0000));
        let mut s = Stores::new();
        let alone = s.add_zeroed("alone", 0x1_0003);
        let span = s.make_arena_zeroed_spanning(alone, &[], 0x1000).expect("an arena").span;
        assert_eq!(span, 0x2_0000, "the layout's own span, the size asked smaller");
        let (mut s, [_, nor, c, _]) = an_arena();
        let before = [nor, c].map(|i| s.bytes(i).to_vec());
        let span = s.make_arena_spanning(nor, &[c], 0x10_0000).expect("an arena").span;
        assert_eq!((span, [nor, c].map(|i| s.bytes(i).to_vec())), (0x10_0000, before));
    }

    /// The owning store's bytes first, each member at a 64 KiB boundary in the order given, the span the next power of
    /// two. Each store keeps its bytes, length, dirty map and watches; reads, writes and marks through either name
    /// land in the shared box.
    #[test]
    fn an_arena_keeps_every_store_as_it_was() {
        let (mut s, [a, nor, c, alone]) = an_arena();
        let before: Vec<Vec<u8>> = [a, nor, c, alone].iter().map(|&i| s.bytes(i).to_vec()).collect();
        let ar = s.make_arena(nor, &[c, a]).expect("an arena").clone();
        assert_eq!(ar.owner, nor);
        assert_eq!(ar.parts, [(nor, 0, 0x1_0003), (c, 0x2_0000, 0x2000), (a, 0x3_0000, 3)]);
        assert_eq!(ar.span, 0x4_0000);
        for (k, &i) in [a, nor, c, alone].iter().enumerate() {
            assert_eq!(s.bytes(i), &before[k][..], "store {k}'s bytes");
        }
        let box_ = s.arena(nor);
        assert_eq!(box_.len(), 0x4_0000);
        assert_eq!(
            (box_[0x1_0002], box_[0x2_1FFF], &box_[0x3_0000..0x3_0003]),
            (2, 9, &[1u8, 2, 3][..])
        );
        assert!(box_[0x1_0003..0x2_0000].iter().all(|&b| b == 0), "the gap is zero");
        // the bus's writes and reads, the dirty map and the watch through the member's name
        assert!(s.write(c, 0x1008, &[5, 6]));
        assert!(
            !s.write(c, 0x1FFF, &[1, 2]),
            "past the member's end, though not its owner's box's: nothing written"
        );
        assert!(!s.write(a, u32::MAX, &[1]), "far past");
        assert_eq!(s.read(c, 0x1008, 2), Some(&[5u8, 6][..]));
        assert_eq!(s.read(c, 0x1FFF, 2), None, "past the member's end");
        assert_eq!(s.arena(nor)[0x2_1008], 5);
        let chunks: Vec<usize> = s.dirty(c).unwrap().chunks().collect();
        assert_eq!(chunks, [1]);
        let mut hits = Vec::new();
        s.take_hits(|h| hits.push(h));
        assert_eq!(hits, [(c, 0x1008, 2)]);
        // a write into the box lands in the member; a device's own write through it too
        s.arena_mut(nor)[0x3_0001] = 0x42;
        s.bytes_mut(a)[2] = 0x43;
        assert_eq!(s.bytes(a), [1, 0x42, 0x43]);
        assert_eq!(s.bytes(nor).len(), 0x1_0003, "the owning store is its own length");
        // the others: no box, no arena
        assert!(s.arena(c).is_empty() && s.arena(alone).is_empty() && s.arena(StoreId(9)).is_empty());
        assert_eq!(s.arena_of(a), Some(&ar));
        assert_eq!(s.arena_of(alone), None);
        // where each store's bytes lie (the fetch window's place, resolved once): the box and the offset there
        assert_eq!(s.locate(c), Some((nor, 0x2_0000)));
        assert_eq!(s.locate(nor), Some((nor, 0)));
        assert_eq!(s.locate(alone), Some((alone, 0)));
        assert_eq!(s.locate(StoreId(9)), None);
        assert_eq!(s.boxed_bytes(nor).len(), 0x4_0000, "the owning store's box whole");
        assert!(s.boxed_bytes(c).is_empty(), "a member's own box holds nothing");
        assert_eq!(s.boxed_bytes(alone), [7u8; 4]);
        assert_eq!(s.read(nor, 0x1_0002, 1), Some(&[2u8][..]));
        assert_eq!(
            s.read(nor, 0x1_0002, 2),
            None,
            "past the owning store's own part, though not its box's"
        );
    }

    /// The owning store's byte source is its own part; a member is none ([`Stores::source`]); neither is lent or split
    /// off, and a store beside them still is.
    #[test]
    fn an_arena_s_stores_are_neither_lent_nor_split() {
        let (mut s, [a, nor, c, alone]) = an_arena();
        s.make_arena(nor, &[c, a]).expect("an arena");
        let src: &dyn ReadAt = s.source(nor).expect("the owning store");
        assert_eq!(src.len(), 0x1_0003);
        assert_eq!(src.as_slice().map(<[u8]>::len), Some(0x1_0003));
        let mut buf = [0u8; 4];
        assert_eq!(
            src.read_at(0x1_0001, &mut buf),
            Ok(2),
            "its own part's end, not its box's"
        );
        assert!(s.source(c).is_none() && s.source(a).is_none());
        assert_eq!(
            s.store(c).map(ReadAt::len),
            Some(0),
            "a member's description holds no bytes"
        );
        for i in [nor, c, a] {
            assert!(s.lend(i).is_empty(), "nothing lent");
            assert!(s.split_mut(i).is_none(), "nothing split off");
        }
        s.put_back(c, alloc::vec![0u8; 3].into_boxed_slice());
        assert_eq!(s.bytes(c).len(), 0x2000, "nothing taken back");
        let (am, rest) = s.split_mut(alone).expect("a store beside the arena");
        am[0] = 1;
        assert_eq!(
            (rest.bytes(a), rest.bytes(c)[0x1FFF], rest.bytes(nor).len()),
            (&[1u8, 2, 3][..], 9, 0x1_0003)
        );
        assert!(rest.bytes(alone).is_empty());
    }

    /// Made once: an unknown id, a store already placed, named twice or lent is refused, and nothing changes.
    #[test]
    fn an_arena_is_made_once() {
        let (mut s, [a, nor, c, alone]) = an_arena();
        assert_eq!(s.make_arena(nor, &[StoreId(9)]), Err(ArenaError::Unknown(StoreId(9))));
        assert_eq!(s.make_arena(nor, &[c, c]), Err(ArenaError::Taken(c)));
        assert_eq!(s.make_arena(nor, &[nor]), Err(ArenaError::Taken(nor)));
        let lent = s.lend(alone);
        assert_eq!(s.make_arena(nor, &[alone]), Err(ArenaError::Taken(alone)));
        s.put_back(alone, lent);
        assert!(s.arena(nor).is_empty(), "nothing made");
        s.make_arena(nor, &[c]).expect("an arena");
        assert_eq!(s.make_arena(a, &[c]), Err(ArenaError::Taken(c)));
        assert_eq!(s.make_arena(nor, &[a]), Err(ArenaError::Taken(nor)));
        assert_eq!(s.arena(nor).len(), 0x4_0000, "not grown");
        let solo = s.make_arena(alone, &[]).expect("an owner alone").span;
        assert_eq!((solo, s.bytes(alone)), (4, &[7u8; 4][..]));
    }

    /// An arena of stores just added zeroed: the layout, refusals and stores of [`Stores::make_arena`], the box zero,
    /// and the parts read and written as in a copied arena.
    #[test]
    fn a_zeroed_arena_is_the_copied_one_with_no_copy() {
        let zeroed = |s: &mut Stores| {
            let a = s.add_zeroed("a", 3);
            let nor = s.add_zeroed("nor", 0x1_0003);
            let c = s.add_zeroed("c", 0x2000);
            [a, nor, c]
        };
        let (mut s, mut t) = (Stores::new(), Stores::new());
        let [a, nor, c] = zeroed(&mut s);
        let _ = zeroed(&mut t);
        let made = s.make_arena_zeroed(nor, &[c, a]).expect("an arena").clone();
        assert_eq!(&made, t.make_arena(nor, &[c, a]).expect("an arena"));
        assert_eq!(s.arena(nor), t.arena(nor));
        assert!(s.arena(nor).iter().all(|&b| b == 0));
        for i in [a, nor, c] {
            assert_eq!(s.bytes(i), t.bytes(i));
            assert!(s.write(i, 1, &[7, 8]) && t.write(i, 1, &[7, 8]));
        }
        assert_eq!(s.arena(nor), t.arena(nor));
        assert_eq!(s.make_arena_zeroed(nor, &[c]), Err(ArenaError::Taken(nor)));
        assert_eq!(
            s.make_arena_zeroed(StoreId(9), &[]),
            Err(ArenaError::Unknown(StoreId(9)))
        );
    }

    /// A part written before its zeroed arena fails a debug build.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "store c was written before its zeroed arena")]
    fn a_zeroed_arena_over_a_written_store_fails_a_debug_build() {
        let mut s = Stores::new();
        let nor = s.add_zeroed("nor", 0x100);
        let c = s.add_zeroed("c", 0x100);
        s.bytes_mut(c)[0x80] = 1;
        let _ = s.make_arena_zeroed(nor, &[c]);
    }
}
