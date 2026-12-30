// SPDX-License-Identifier: MPL-2.0

//! A view: one master's address map, a region table rather than a flat buffer.
//!
//! * Regions may not overlap or reach past the view's decode limit ([`DecodeGeometry`]); an executable backed region
//!   must be power-of-two sized and size-aligned (mGBA's fetch computes `activeRegion + (pc & activeMask)`).
//! * Lookup: a byte per 64 KiB page over the whole 32-bit space ([`DECODE_SPAN`]), plus up to [`FINE_PAGES`] 256-byte
//!   tables for pages several regions share, else a bounded scan.
//! * Halfwords and words are assembled from the backing's bytes in the view's order `B` ([`crate::order`]), with no
//!   address swizzle.
//! * The regions, their mGBA wait states (kept as they are), the counters and the 16-entry table of unmapped 64 KiB
//!   windows are the `space` section's ([`crate::SpaceState`]).
//!
//! Every region change bumps the view's generation, so a cached fast path (a fetch window, a soft TLB, a decode cache)
//! can revalidate. The ARM core keeps mGBA's rule instead: its fetch window is re-derived only on PC writes.
//!
//! A word master's views are byte views by [`crate::words`]' rule; [`View::space`] tells a device reached through one
//! which space (data or I/O) the access is in.

use alloc::boxed::Box;
use core::fmt;
use core::marker::PhantomData;

use ngfxe_emu_core::{AddrSpace, BusChange, RegionKind, ResultCode, StoreId, ViewId, Width};

use crate::device::DevId;
use crate::order::{Be32, ByteOrder, Order};
use crate::store::Stores;

/// The most regions any view's geometry may hold ([`DecodeGeometry`]). TIKU's MCU image's tables list 61 regions on
/// its newest software and 69 on its oldest, besides its windows. The UPP's MCU view fills 32 (OSMO's included); its
/// DSP I/O view (the 21 UPP blocks the RHEA space reaches, BRAIN's `0x06100000`, the megacell's four private pages,
/// gaps a log-and-latch device fills) fits in 64. A region's index is a byte (`0xFE` and `0xFF` mark the page index).
/// The bus's lookups compare against this constant, never a view's capacity. Raising it moves no saved byte: the
/// `space` section writes only `nregions` regions.
pub const MAX_REGIONS: usize = 128;
/// The page index's granularity: 64 KiB.
pub const PAGE_SHIFT: u32 = 16;
/// Pages over the page index's span.
pub const PAGE_COUNT: usize = (DECODE_SPAN >> PAGE_SHIFT) as usize;
/// The page index's span: the whole 32-bit space, 4 GiB, so every address has its page and a lookup compares against
/// nothing. The UPP's maps lie below 256 MiB; TIKU's DMA engine sees the on-chip memory `0x04000000` above where its
/// MCU does, up to `0x102FFFFF`; WD2's physical map ends at `0x0E000000`; the OMAP1510's MPU reaches its internal SRAM
/// at `0x20000000`, the DSP's memory at `0xE0000000` and its peripherals at `0xFFFB0000`-`0xFFFEFFFF` \[R: TI's
/// OMAP5910 data manual, the OMAP1510's public twin, its MPU memory map\]. A byte a page: the page index and the
/// pages' fine-table index are 64 KiB each. Wiring, not state.
pub const DECODE_SPAN: u64 = 1 << 32;
// the page index covers every `u32` address, so `addr >> PAGE_SHIFT` always indexes it
const _: () = assert!(PAGE_COUNT == 1 << (32 - PAGE_SHIFT));
/// A page or fine slot with no region.
pub const NO_REGION: u8 = 0xFF;
/// Shared pages that get a finer table.
pub const FINE_PAGES: usize = 8;
/// A fine table's granularity: 256 bytes.
pub const FINE_SHIFT: u32 = 8;
/// A fine slot two regions share: scan.
pub const FINE_SCAN: u8 = 0xFE;
const FINE_SLOTS: usize = 1 << (PAGE_SHIFT - FINE_SHIFT);
/// Distinct unmapped 64 KiB windows remembered.
pub const UNMAPPED_SITES: usize = 16;

/// A view's capacities, as the node names them ([`View::with_geometry`]): how many regions it holds and where its
/// decode ends. [`View::add`] enforces both; the bus's lookups never read them. Wiring, not state.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DecodeGeometry {
    regions: u8,
    limit: u64,
}

impl DecodeGeometry {
    /// The default geometry: 64 regions below 256 MiB (the UPP's views).
    pub const DEFAULT: DecodeGeometry = DecodeGeometry {
        regions: 64,
        limit: 0x1000_0000,
    };

    /// A geometry of `regions` regions whose decode ends at `limit` (exclusive); `None` for no region, more than
    /// [`MAX_REGIONS`], an empty decode, or one past [`DECODE_SPAN`].
    #[must_use]
    pub const fn new(regions: usize, limit: u64) -> Option<DecodeGeometry> {
        if regions == 0 || regions > MAX_REGIONS || limit == 0 || limit > DECODE_SPAN {
            return None;
        }
        Some(DecodeGeometry {
            regions: regions as u8,
            limit,
        })
    }

    /// How many regions the view holds.
    #[must_use]
    pub const fn regions(self) -> usize {
        self.regions as usize
    }

    /// Where its decode ends: every region lies below it.
    #[must_use]
    pub const fn limit(self) -> u64 {
        self.limit
    }
}

impl Default for DecodeGeometry {
    fn default() -> DecodeGeometry {
        DecodeGeometry::DEFAULT
    }
}

/// A table of `N` entries of `fill`, built on the heap (a view's tables are several KiB: never a stack temporary).
fn table<T: Clone, const N: usize>(fill: T) -> Box<[T; N]> {
    match alloc::vec![fill; N].into_boxed_slice().try_into() {
        Ok(t) => t,
        Err(_) => unreachable!("a vector of N entries is a table of N"),
    }
}

/// [`RegionKind`]'s kinds by short name, for laying out regions.
pub mod kind {
    use ngfxe_emu_core::RegionKind;

    /// [`RegionKind::UNMAPPED`].
    pub const UNMAPPED: RegionKind = RegionKind::UNMAPPED;
    /// [`RegionKind::RAM`].
    pub const RAM: RegionKind = RegionKind::RAM;
    /// [`RegionKind::ROM`].
    pub const ROM: RegionKind = RegionKind::ROM;
    /// [`RegionKind::FLASH`].
    pub const FLASH: RegionKind = RegionKind::FLASH;
    /// [`RegionKind::MMIO`].
    pub const MMIO: RegionKind = RegionKind::MMIO;
}

/// Accepted access widths (the UPP peripheral window is halfword-only).
pub mod widths {
    /// Bytes.
    pub const W8: u8 = 1 << 0;
    /// Halfwords.
    pub const W16: u8 = 1 << 1;
    /// Words.
    pub const W32: u8 = 1 << 2;
    /// All three.
    pub const ALL: u8 = W8 | W16 | W32;
}

/// Where a region's bytes live: an offset in a store.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Backing {
    /// The store.
    pub store: StoreId,
    /// The region's base maps to this offset.
    pub offset: u32,
}

/// One region.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Region {
    /// The first address.
    pub base: u32,
    /// Its size in bytes.
    pub size: u32,
    /// Its kind ([`kind`]).
    pub kind: RegionKind,
    /// The widths it accepts ([`widths`]).
    pub widths: u8,
    /// Whether the processor may fetch here.
    pub exec_ok: bool,
    /// Whether it may be written.
    pub writable: bool,
    /// A write here ends the quiet window, as a device access does (a device reads this memory on its tick).
    pub notify: bool,
    /// Its bytes (RAM, ROM, FLASH; a NOR in command mode keeps them for fetches).
    pub backing: Option<Backing>,
    /// Its device: an MMIO region's reads, and every write whatever the kind.
    pub dev: Option<DevId>,
    /// Wait states, `[16-bit, 32-bit][sequential, non-sequential]`, as the EBUSC configuration sets them.
    pub ws: [[u8; 2]; 2],
    /// A window onto another region: the address delta (the flash bypass alias `0x09…` → `0x01…`); 0 for none.
    pub alias_delta: i32,
    /// Its name.
    pub name: &'static str,
    /// The order of its backing's cells where it differs from the view's: a crossed window ([`crate::order`]), such as
    /// a little-endian processor's window onto big-endian 16-bit words. `None` means the view's order.
    /// Wiring, not state: the `space` section saves the backing's bytes as they are.
    pub layout: Option<Order>,
}

impl Region {
    /// A region of `kind` at `[base, base + size)`: every width, not executable, writable, no backing or device.
    #[must_use]
    pub const fn new(name: &'static str, base: u32, size: u32, kind: RegionKind) -> Region {
        Region {
            base,
            size,
            kind,
            widths: widths::ALL,
            exec_ok: false,
            writable: true,
            notify: false,
            backing: None,
            dev: None,
            ws: [[0; 2]; 2],
            alias_delta: 0,
            name,
            layout: None,
        }
    }

    const EMPTY: Region = Region::new("", 0, 0, kind::UNMAPPED);

    /// Whether `addr` falls inside (`addr - base < size`, wrapping).
    #[inline]
    #[must_use]
    pub const fn contains(&self, addr: u32) -> bool {
        addr.wrapping_sub(self.base) < self.size
    }

    /// Whether it accepts `w`.
    #[inline]
    #[must_use]
    pub const fn accepts(&self, w: Width) -> bool {
        self.widths & w.mask_bit() != 0
    }

    /// The order of its backing's cells where a view of order `B` reads them across (a crossed window,
    /// [`Region::layout`]), else `None`. Always `None` when `B` crosses nothing ([`ByteOrder::CROSSES`]).
    #[inline(always)]
    #[must_use]
    pub fn crossed<B: ByteOrder>(&self) -> Option<Order> {
        if !B::CROSSES {
            return None;
        }
        self.layout.filter(|&o| o != B::ORDER)
    }
}

/// Why a region was refused (each with its result code, [`AddError::code`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum AddError {
    /// The view holds its capacity of regions already (`ERR_NOMEM`; [`DecodeGeometry::regions`]).
    Full,
    /// Size zero (`ERR_INVAL`).
    ZeroSize,
    /// It reaches past the view's decode limit (`ERR_INVAL`; [`DecodeGeometry::limit`]).
    OutOfRange,
    /// It overlaps region `with` (`ERR_INVAL`).
    Overlap {
        /// The region it overlaps.
        with: u8,
    },
    /// Executable and backed, but not power-of-two sized and size-aligned (`ERR_INVAL`).
    ExecGeometry,
    /// Its backing lies outside its store, or an MMIO region has no device (`ERR_INVAL`): either would be dereferenced
    /// unchecked.
    Wiring,
    /// A crossed layout ([`Region::layout`]) the view cannot read across (`ERR_INVAL`): in a view whose order crosses
    /// nothing ([`ByteOrder::CROSSES`]); executable (a fetch reads the backing's bytes as they lie); an alias; a
    /// device's; or not whole 32-bit cells (its base, size or backing offset).
    Layout,
}

impl AddError {
    /// The result code.
    #[must_use]
    pub const fn code(self) -> ResultCode {
        match self {
            AddError::Full => ResultCode::ErrNomem,
            _ => ResultCode::ErrInval,
        }
    }
}

/// A space's counters.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SpaceCounters {
    /// Accesses that decoded, read.
    pub n_reads: u64,
    /// Accesses that decoded, written.
    pub n_writes: u64,
    /// Faulting accesses (unmapped, width, read-only).
    pub n_unmapped: u64,
    /// Accesses at a width the region refuses.
    pub n_width_violations: u64,
}

/// One unmapped 64 KiB window the guest touched.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct UnmappedSite {
    /// `addr & 0xFFFF0000`.
    pub window: u32,
    /// The first address.
    pub first_addr: u32,
    /// The first accessor's pc.
    pub first_pc: u32,
    /// Reads.
    pub n_read: u64,
    /// Writes.
    pub n_write: u64,
}

/// One master's address map, of byte order `B` ([`crate::order`]). The bus-fault hook is the node's
/// [`DeviceSet`](crate::DeviceSet), the observers its [`BusObserver`](crate::BusObserver).
///
/// Each table is boxed (the page index and its fine-table index 64 KiB each, the others under 8 KiB), so a view stays
/// small enough for a node built on a function's stack (`clippy::large_stack_frames`), at one pointer load per lookup.
#[derive(Clone)]
pub struct View<B: ByteOrder = Be32> {
    id: ViewId,
    /// Wiring, not state.
    space: AddrSpace,
    /// Wiring, not state.
    geometry: DecodeGeometry,
    pub(crate) region: Box<[Region; MAX_REGIONS]>,
    page: Box<[u8; PAGE_COUNT]>,
    fine_of: Box<[u8; PAGE_COUNT]>,
    fine: Box<[[u8; FINE_SLOTS]; FINE_PAGES]>,
    pub(crate) nregions: u8,
    nfine: u8,
    pub(crate) counters: SpaceCounters,
    pub(crate) unmapped: Box<[UnmappedSite; UNMAPPED_SITES]>,
    pub(crate) n_unmapped_sites: u32,
    pub(crate) n_unmapped_sites_dropped: u32,
    generation: u64,
    /// Each region's backing located in its box (`Stores::locate`), so the plain path reaches the box directly; a byte
    /// past the store reads 0, as on the full path. Set when the region is added; a wiring change
    /// ([`View::region_mut`], a remap) leaves it [`UNRESOLVED`] until the next plain access. Wiring, not state.
    resolved: Box<[Resolved; MAX_REGIONS]>,
    /// Its order: a type, no field read.
    order: PhantomData<B>,
}

/// A region's backing located in its box: the box's store, the region base's offset there, and the store's end there
/// (`u32::MAX` for a store outside an arena, whose own length bounds each access).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Resolved {
    pub(crate) boxed: u16,
    pub(crate) base: u32,
    pub(crate) end: u32,
}

/// Not resolved, or no backing: the plain path resolves it at its next access.
const UNRESOLVED: Resolved = Resolved {
    boxed: u16::MAX,
    base: 0,
    end: 0,
};

/// The page a bad fetch parks on in a big-endian view: `B .` in big-endian ARM (`0xEAFFFFFE`), so the fetch spins at a
/// defined pc ([`Be32`]'s [`ByteOrder::SENTINEL`]).
pub const SENTINEL: [u8; 256] = Be32::SENTINEL;

impl<B: ByteOrder> fmt::Debug for View<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("View")
            .field("id", &self.id)
            .field("space", &self.space)
            .field("regions", &self.regions())
            .field("counters", &self.counters)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl View<Be32> {
    /// An empty big-endian view of the data space ([`AddrSpace::Data`]) with the default geometry.
    #[must_use]
    pub fn new(id: ViewId) -> View {
        View::with_space(id, AddrSpace::Data)
    }

    /// An empty big-endian view of `space` (a DSP's I/O view: [`AddrSpace::Io`]) with the default geometry.
    #[must_use]
    pub fn with_space(id: ViewId, space: AddrSpace) -> View {
        View::with_geometry(id, space, DecodeGeometry::DEFAULT)
    }
}

impl<B: ByteOrder> View<B> {
    /// An empty view of order `B` (`View::<Le>::with_geometry`) over `space`, with `geometry`.
    #[must_use]
    pub fn with_geometry(id: ViewId, space: AddrSpace, geometry: DecodeGeometry) -> View<B> {
        View {
            id,
            space,
            geometry,
            region: table(Region::EMPTY),
            page: table(NO_REGION),
            fine_of: table(NO_REGION),
            fine: table([0; FINE_SLOTS]),
            nregions: 0,
            nfine: 0,
            counters: SpaceCounters::default(),
            unmapped: Box::new([UnmappedSite::default(); UNMAPPED_SITES]),
            n_unmapped_sites: 0,
            n_unmapped_sites_dropped: 0,
            generation: 0,
            resolved: table(UNRESOLVED),
            order: PhantomData,
        }
    }

    /// Its id among the node's views.
    #[must_use]
    pub const fn id(&self) -> ViewId {
        self.id
    }

    /// Its byte order, as a value.
    #[must_use]
    pub const fn order(&self) -> Order {
        B::ORDER
    }

    /// Its capacities: how many regions it holds, where its decode ends.
    #[must_use]
    pub const fn geometry(&self) -> DecodeGeometry {
        self.geometry
    }

    /// The address space of its accesses, which a device reached through it sees in
    /// [`ngfxe_emu_core::Access::space`].
    #[must_use]
    pub const fn space(&self) -> AddrSpace {
        self.space
    }

    /// The regions, in registration order.
    #[must_use]
    pub fn regions(&self) -> &[Region] {
        &self.region[..usize::from(self.nregions)]
    }

    /// Region `i`.
    #[inline]
    #[must_use]
    pub fn region(&self, i: u8) -> Option<&Region> {
        self.regions().get(usize::from(i))
    }

    /// Region `i`, to change its wiring at build time (a run changes it through [`BusChange`]s).
    pub fn region_mut(&mut self, i: u8) -> Option<&mut Region> {
        self.generation += 1;
        if let Some(e) = self.resolved.get_mut(usize::from(i)) {
            *e = UNRESOLVED;
        }
        self.region[..usize::from(self.nregions)].get_mut(usize::from(i))
    }

    /// Region `i`'s located backing, if resolved (for the bus's full path; an unresolved one goes through the store).
    #[inline(always)]
    pub(crate) fn resolved(&self, i: u8) -> Option<Resolved> {
        self.resolved
            .get(usize::from(i))
            .copied()
            .filter(|e| e.boxed != UNRESOLVED.boxed)
    }

    /// Resolves region `i`'s backing to its box (out of line: once per region and after a wiring change).
    #[cold]
    #[inline(never)]
    fn resolve(&mut self, i: usize, stores: &Stores) -> Resolved {
        let e = self
            .region
            .get(i)
            .and_then(|r| r.backing)
            .and_then(|b| {
                let (boxed, at) = stores.locate(b.store)?;
                let at = u32::try_from(at).ok()?;
                // an arena's store ends inside its box (never lent or resized); any other store is bounded by its
                // own length at each access (a lent store reads as empty)
                let end = match stores.arena_len(b.store) {
                    Some(len) => at.checked_add(u32::try_from(len).ok()?)?,
                    None => u32::MAX,
                };
                Some(Resolved {
                    boxed: boxed.0,
                    base: at.wrapping_add(b.offset),
                    end,
                })
            })
            .unwrap_or(UNRESOLVED);
        if let Some(slot) = self.resolved.get_mut(i) {
            *slot = e;
        }
        e
    }

    /// The region called `name`.
    #[must_use]
    pub fn region_named(&self, name: &str) -> Option<u8> {
        self.regions().iter().position(|r| r.name == name).map(|i| i as u8)
    }

    /// The counters.
    #[must_use]
    pub const fn counters(&self) -> &SpaceCounters {
        &self.counters
    }

    /// The counters, for a codec or a test.
    pub fn counters_mut(&mut self) -> &mut SpaceCounters {
        &mut self.counters
    }

    /// The unmapped windows recorded, and how many more were dropped.
    #[must_use]
    pub fn unmapped_sites(&self) -> (&[UnmappedSite], u32) {
        (
            &self.unmapped[..(self.n_unmapped_sites as usize).min(UNMAPPED_SITES)],
            self.n_unmapped_sites_dropped,
        )
    }

    /// The generation: bumped by every region change.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Adds a region and returns its index.
    ///
    /// # Errors
    ///
    /// [`AddError`], each with its result code.
    pub fn add(&mut self, r: Region, stores: &Stores) -> Result<u8, AddError> {
        if usize::from(self.nregions) >= self.geometry.regions() {
            return Err(AddError::Full);
        }
        if r.size == 0 {
            return Err(AddError::ZeroSize);
        }
        if u64::from(r.base) + u64::from(r.size) > self.geometry.limit() {
            return Err(AddError::OutOfRange);
        }
        for (i, o) in self.regions().iter().enumerate() {
            let overlaps = u64::from(r.base) < u64::from(o.base) + u64::from(o.size)
                && u64::from(o.base) < u64::from(r.base) + u64::from(r.size);
            if overlaps {
                return Err(AddError::Overlap { with: i as u8 });
            }
        }
        if r.exec_ok && r.backing.is_some() && (!r.size.is_power_of_two() || r.base & (r.size - 1) != 0) {
            return Err(AddError::ExecGeometry);
        }
        if let Some(b) = r.backing
            && u64::from(b.offset) + u64::from(r.size) > stores.bytes(b.store).len() as u64
        {
            return Err(AddError::Wiring);
        }
        if r.kind == kind::MMIO && r.dev.is_none() {
            return Err(AddError::Wiring);
        }
        if r.layout.is_some_and(|o| o != B::ORDER)
            && (!B::CROSSES
                || r.exec_ok
                || r.alias_delta != 0
                || r.kind == kind::MMIO
                || r.dev.is_some()
                || (r.base | r.size | r.backing.map_or(0, |b| b.offset)) & 3 != 0)
        {
            return Err(AddError::Layout);
        }
        let idx = self.nregions;
        self.region[usize::from(idx)] = r;
        self.nregions += 1;
        self.resolve(usize::from(idx), stores);
        let first = r.base >> PAGE_SHIFT;
        let last = (r.base + (r.size - 1)) >> PAGE_SHIFT;
        for p in first..=last {
            // Regions may share a page without overlapping: the page names the first, its finer table which is which.
            if self.page[p as usize] == NO_REGION {
                self.page[p as usize] = idx;
            } else {
                self.fine_page(p);
            }
        }
        self.generation += 1;
        Ok(idx)
    }

    /// Rebuilds page `p`'s finer table: each 256-byte slot names its region, none, or [`FINE_SCAN`] for two. With every
    /// table taken, the page keeps the scan.
    fn fine_page(&mut self, p: u32) {
        let mut f = self.fine_of[p as usize];
        if f == NO_REGION {
            if usize::from(self.nfine) >= FINE_PAGES {
                return;
            }
            f = self.nfine;
            self.nfine += 1;
            self.fine_of[p as usize] = f;
        }
        let t = &mut self.fine[usize::from(f)];
        t.fill(NO_REGION);
        let p0 = u64::from(p) << PAGE_SHIFT;
        let p1 = p0 + (1 << PAGE_SHIFT);
        for (i, r) in self.region[..usize::from(self.nregions)].iter().enumerate() {
            let lo = u64::from(r.base);
            let hi = lo + u64::from(r.size);
            if hi <= p0 || lo >= p1 {
                continue;
            }
            let g0 = ((lo.max(p0) - p0) >> FINE_SHIFT) as usize;
            let g1 = (((hi.min(p1) - p0) - 1) >> FINE_SHIFT) as usize;
            for slot in &mut t[g0..=g1] {
                *slot = if *slot == NO_REGION { i as u8 } else { FINE_SCAN };
            }
        }
    }

    /// The region `addr` falls in, or `None`.
    #[must_use]
    pub fn region_at(&self, addr: u32) -> Option<u8> {
        let idx = self.page[(addr >> PAGE_SHIFT) as usize];
        if idx == NO_REGION {
            return None;
        }
        if self.region[usize::from(idx)].contains(addr) {
            return Some(idx);
        }
        // A shared page: its finer table names the region that can hold the address, or none. Where two share a
        // 256-byte slot, or the page has no table, the scan decides.
        let f = self.fine_of[(addr >> PAGE_SHIFT) as usize];
        if f != NO_REGION {
            let j = self.fine[usize::from(f)][((addr >> FINE_SHIFT) as usize) & (FINE_SLOTS - 1)];
            if j == NO_REGION {
                return None;
            }
            if j != FINE_SCAN {
                return self.region[usize::from(j)].contains(addr).then_some(j);
            }
        }
        self.regions().iter().position(|c| c.contains(addr)).map(|i| i as u8)
    }

    /// [`View::region_at`] with its commonest case (the region the page names) inline; the same answer always.
    #[inline]
    #[must_use]
    pub fn region_fast(&self, addr: u32) -> Option<u8> {
        let idx = self.page[(addr >> PAGE_SHIFT) as usize];
        if idx != NO_REGION && self.region[usize::from(idx)].contains(addr) {
            return Some(idx);
        }
        self.region_at(addr)
    }

    /// The plain-memory shortcut of a load: where the address's page names a region that holds it, takes the width, is
    /// neither MMIO nor unmapped, and has a backing, no alias and no crossed layout, counts and answers as the bus's
    /// full path does (0 past the store's end). `None` otherwise, counting nothing: the caller takes the full path
    /// ([`Bus`](crate::Bus)). No observer sees a memory read on either path.
    #[inline(always)]
    pub fn read_plain(&mut self, stores: &Stores, addr: u32, w: Width) -> Option<u32> {
        let idx = self.page[(addr >> PAGE_SHIFT) as usize];
        let i = usize::from(idx);
        let r = self.region.get(i)?;
        if !r.contains(addr) || r.kind == kind::MMIO || r.kind == kind::UNMAPPED || !r.accepts(w) || r.alias_delta != 0
        {
            return None;
        }
        if r.crossed::<B>().is_some() {
            return None;
        }
        r.backing?;
        let base = r.base;
        let n = w.bytes();
        let a = addr & !(u32::from(n) - 1);
        let mut e = self.resolved[i];
        if e.boxed == UNRESOLVED.boxed {
            e = self.resolve(i, stores);
        }
        let at = e.base.wrapping_add(a.wrapping_sub(base));
        let v = match stores.read_boxed(StoreId(e.boxed), at, e.end, usize::from(n)) {
            None => 0,
            Some(bytes) => B::load(bytes),
        };
        self.counters.n_reads += 1;
        Some(v)
    }

    /// A span's byte loads at once: where `[addr, addr + out.len())` lies in one region that [`View::read_plain`] would
    /// serve for each byte, fills `out`, counts as those loads would and returns `true`. Otherwise `false`, nothing
    /// read or counted. The two agree: a memory load reaches no device or observer, and the stores watch only writes.
    pub fn read_plain_span(&mut self, stores: &Stores, addr: u32, out: &mut [u8]) -> bool {
        let n = out.len();
        let end = u64::from(addr) + n as u64;
        if n == 0 || end > DECODE_SPAN {
            return false;
        }
        let Some(idx) = self.region_at(addr) else {
            return false;
        };
        let i = usize::from(idx);
        let r = &self.region[i];
        if end > u64::from(r.base) + u64::from(r.size)
            || r.kind == kind::MMIO
            || r.kind == kind::UNMAPPED
            || !r.accepts(Width::W8)
            || r.alias_delta != 0
            || r.backing.is_none()
            || r.crossed::<B>().is_some()
        {
            return false;
        }
        let base = r.base;
        let mut e = self.resolved[i];
        if e.boxed == UNRESOLVED.boxed {
            e = self.resolve(i, stores);
        }
        // byte k: the box's byte at `at + k` while before the store's end and inside the box, else 0
        let at = e.base.wrapping_add(addr.wrapping_sub(base)) as usize;
        let src = stores.boxed_bytes(StoreId(e.boxed));
        let lim = (e.end as usize).min(src.len());
        let have = lim.saturating_sub(at).min(n);
        if have != 0 {
            out[..have].copy_from_slice(&src[at..at + have]);
        }
        out[have..].fill(0);
        self.counters.n_reads += n as u64;
        true
    }

    /// The plain-memory shortcut of a store, where the region holds the address, takes the width, is not unmapped, is
    /// writable, and has a backing and no device, alias, `notify` or crossed layout. Counts and writes through the
    /// store (its dirty map and watches) as the full path does; `false` otherwise, having done nothing. The full path
    /// shows every write to the observer (the DR4T record when tracing): a caller whose observer would see this write
    /// must take it.
    #[inline(always)]
    pub fn write_plain(&mut self, stores: &mut Stores, addr: u32, w: Width, value: u32) -> bool {
        let idx = self.page[(addr >> PAGE_SHIFT) as usize];
        let Some(r) = self.region.get(usize::from(idx)) else {
            return false;
        };
        if !r.contains(addr)
            || r.kind == kind::UNMAPPED
            || !r.accepts(w)
            || r.dev.is_some()
            || !r.writable
            || r.alias_delta != 0
            || r.notify
            || r.crossed::<B>().is_some()
        {
            return false;
        }
        let Some(b) = r.backing else { return false };
        let base = r.base;
        let i = usize::from(idx);
        let n = usize::from(w.bytes());
        let a = addr & !(n as u32 - 1);
        let off = b.offset.wrapping_add(a.wrapping_sub(base));
        self.counters.n_writes += 1;
        let laid = B::lay(value & w.value_mask());
        // the bytes into the box; the dirty map and watches stay the store's
        let mut e = self.resolved[i];
        if e.boxed == UNRESOLVED.boxed {
            e = self.resolve(i, stores);
        }
        let at = e.base.wrapping_add(a.wrapping_sub(base));
        let _ = stores.write_boxed(b.store, off, StoreId(e.boxed), at, e.end, B::lanes(&laid, n));
        true
    }

    /// Applies a device's change to this view; a change for another view or an unknown region is ignored.
    pub fn apply(&mut self, change: &BusChange) {
        let (view, region) = match *change {
            BusChange::RegionKind { view, region, .. }
            | BusChange::RegionWritable { view, region, .. }
            | BusChange::RegionWaitStates { view, region, .. }
            | BusChange::Remap { view, region, .. } => (view, region),
        };
        if view != self.id || region.0 >= self.nregions {
            return;
        }
        let r = &mut self.region[usize::from(region.0)];
        match *change {
            BusChange::RegionKind { kind, .. } => r.kind = kind,
            BusChange::RegionWritable { writable, .. } => r.writable = writable,
            BusChange::RegionWaitStates { ws, .. } => r.ws = ws,
            BusChange::Remap { store, offset, .. } => {
                r.backing = Some(Backing { store, offset });
                self.resolved[usize::from(region.0)] = UNRESOLVED;
            }
        }
        self.generation += 1;
    }

    /// Puts region `i`'s kind to `kind` for a while and leaves the generation: for a region no fast path keeps, neither
    /// fetched from nor mapped, whose loads are to take the full path meanwhile ([`View::read_plain`] looks at the kind
    /// each time).
    pub fn lend_kind(&mut self, i: u8, kind: RegionKind) {
        if i < self.nregions {
            self.region[usize::from(i)].kind = kind;
        }
    }

    /// Records a fault a master's own bus found (a word master that reaches its stores without [`crate::Bus`]): counted
    /// and its 64 KiB window recorded, as on the bus's fault path.
    pub fn note_fault(&mut self, pc: u32, addr: u32, is_write: bool) {
        self.counters.n_unmapped += 1;
        self.record_unmapped(pc, addr, is_write);
    }

    /// Remembers which 64 KiB window was touched, not merely how many times.
    fn record_unmapped(&mut self, pc: u32, addr: u32, is_write: bool) {
        let win = addr & 0xFFFF_0000;
        let n = (self.n_unmapped_sites as usize).min(UNMAPPED_SITES);
        if let Some(s) = self.unmapped[..n].iter_mut().find(|s| s.window == win) {
            if is_write {
                s.n_write += 1;
            } else {
                s.n_read += 1;
            }
            return;
        }
        if n >= UNMAPPED_SITES {
            // counted, never silently dropped: a full table would report 16 windows for a machine touching fifty
            self.n_unmapped_sites_dropped += 1;
            return;
        }
        self.unmapped[n] = UnmappedSite {
            window: win,
            first_addr: addr,
            first_pc: pc,
            n_read: u64::from(!is_write),
            n_write: u64::from(is_write),
        };
        self.n_unmapped_sites += 1;
    }

    /// The unmapped report; its [`Display`](fmt::Display) prints the report's fixed lines.
    #[must_use]
    pub fn unmapped_report(&self) -> UnmappedReport<'_, B> {
        UnmappedReport(self)
    }
}

/// The unmapped report, as text (see [`View::unmapped_report`]).
#[derive(Clone, Copy, Debug)]
pub struct UnmappedReport<'a, B: ByteOrder = Be32>(&'a View<B>);

impl<B: ByteOrder> fmt::Display for UnmappedReport<'_, B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = self.0;
        // printed even when zero: "unmapped none" is the evidence that nothing was discarded
        if v.counters.n_unmapped == 0 {
            return writeln!(f, "unmapped  none");
        }
        writeln!(
            f,
            "unmapped  {} access(es) over {} window(s)  -- NO TRACE RECORD IS WRITTEN FOR THESE",
            v.counters.n_unmapped, v.n_unmapped_sites
        )?;
        for s in &v.unmapped[..(v.n_unmapped_sites as usize).min(UNMAPPED_SITES)] {
            writeln!(
                f,
                "          0x{:08X}  {:6} rd  {:6} wr   first 0x{:08X} at pc 0x{:08X}",
                s.window, s.n_read, s.n_write, s.first_addr, s.first_pc
            )?;
        }
        if v.n_unmapped_sites_dropped != 0 {
            writeln!(
                f,
                "          (+{} further distinct window(s) NOT recorded -- the table holds 16)",
                v.n_unmapped_sites_dropped
            )?;
        }
        Ok(())
    }
}
