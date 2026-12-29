// SPDX-License-Identifier: MPL-2.0

//! **The C55x's frame**: the engine's [`Frame`](ngfxe_xlat::frame::Frame) with this guest's part ([`Part`]).
//!
//! **The attributes** ([`Part::attr`]): a byte for each 32-word granule of the fast path's window (fine enough that the
//! MMRs' 96 words are three granules, so one byte answers every question of an access). A block's access takes the
//! fast path only where its granule has none of the bits the access minds:
//!
//! - [`CODE`]: pre-decoded or translated code may lie there (the core's [`ngfxe_cpu_c55x::Lead3::code_pages`], the
//!   cache's spans), or the machine watches its words ([`crate::dispatch::Dispatcher::watch`]): a write there is the
//!   interpreter's, which drops the code it changes.
//! - [`SLOW`]: not the DSP's own plain memory (shared with another master, such as the API RAM, with wait states, or
//!   absent): every access there is the interpreter's.
//! - [`MMR`]: the core's memory-mapped registers (words below [`MMR_END`] of every page; of page 0 alone on a core of
//!   revision 2, [`Part::mmrs_on_page_0`]).
//!
//! **The geometry** ([`Geometry`]): each DSP instance's internal RAM as a type, so nothing about it is read at run
//! time: the RAM's words, and the **window** the fast path's mask covers, a power of two ([`Mem::Flat`]'s mask, the
//! attribute table's index and the executors' width analyses rest on that). A smaller RAM's words past it are [`SLOW`],
//! so **the attribute byte is the bounds check**: a block compares nothing more, and the memory lent to a block is the
//! window's size, as the executors' safety argument requires. A window past 64 K words spans more than one data page
//! ([`crate::front::FrontOptions::pages`]).

use core::fmt::Debug;

use ngfxe_xlat::guest::Tag;
use ngfxe_xlat::mem::Mem;

/// The MMR window's end: words below it, in every page, are the core's registers, never memory.
pub const MMR_END: u32 = 0x60;
/// Words a pre-decode page covers (256 program bytes).
pub const PAGE_WORDS: u32 = 128;
/// Words a granule of attributes covers ([`Part::attr`]).
pub const GRANULE_WORDS: u32 = 32;
/// A page's granules.
pub const PAGE_GRANULES: usize = (PAGE_WORDS / GRANULE_WORDS) as usize;
/// Words a data page holds (an address is a page and a 16-bit offset).
pub const DATA_PAGE_WORDS: u32 = 0x1_0000;

/// Counter 3 ([`ngfxe_xlat::frame::Head::counters`]): internal RAM data words read, which the bus counts as state.
pub const READS: usize = 3;
/// Counter 4: internal RAM data words written.
pub const WRITES: usize = 4;
/// Counter 5: instruction-cache hits (32-bit lines fetched), counted as state.
pub const HITS: usize = 5;

/// A fixed table of cells ([`Geometry::Attr`], [`Geometry::CodeBits`]): an array, since stable Rust cannot size one
/// from a type's constant.
pub trait Cells<T: Copy>: Copy + Debug + Eq + Send + Sync + 'static {
    /// The table with cell `i` as `f(i)`.
    fn made(f: impl FnMut(usize) -> T) -> Self;
    /// Its cells.
    fn cells(&self) -> &[T];
    /// Its cells, to change.
    fn cells_mut(&mut self) -> &mut [T];
}

impl<T: Copy + Debug + Eq + Send + Sync + 'static, const N: usize> Cells<T> for [T; N] {
    #[inline]
    fn made(f: impl FnMut(usize) -> T) -> [T; N] {
        core::array::from_fn(f)
    }
    #[inline(always)]
    fn cells(&self) -> &[T] {
        self
    }
    #[inline(always)]
    fn cells_mut(&mut self) -> &mut [T] {
        self
    }
}

/// **A DSP instance's internal RAM**: data words from 0 up, and the window the fast path reaches.
pub trait Geometry: Copy + Debug + Default + Eq + Send + Sync + 'static {
    /// The guest's tag: a maker refuses a job of another geometry, whose blocks lower differently.
    const TAG: Tag;
    /// The RAM's data words.
    const RAM_WORDS: u32;
    /// The window's data words: a power of two, at least [`Geometry::RAM_WORDS`].
    const WINDOW_WORDS: u32;
    /// The attributes ([`Part::attr`]): `[u8; WINDOW_WORDS / GRANULE_WORDS]`.
    type Attr: Cells<u8>;
    /// The code pages' bits: `[u64; WINDOW_WORDS / PAGE_WORDS / 64]`.
    type CodeBits: Cells<u64>;

    /// The window's pre-decode pages.
    const PAGES: usize = (Self::WINDOW_WORDS / PAGE_WORDS) as usize;
    /// The granules of [`Part::attr`].
    const GRANULES: usize = (Self::WINDOW_WORDS / GRANULE_WORDS) as usize;
    /// The memory lent to a block, in bytes (big-endian words).
    const WINDOW_BYTES: usize = (Self::WINDOW_WORDS as usize) * 2;
    /// The data pages the window holds.
    const DATA_PAGES: u32 = Self::WINDOW_WORDS / DATA_PAGE_WORDS;
    /// The window as the fast path reaches it ([`ngfxe_xlat::mem::Mem`]): word `w` at bytes `2w` and `2w + 1`. An
    /// inconsistent geometry fails here at compile time.
    const MEM: Mem = {
        assert!(Self::WINDOW_WORDS.is_power_of_two(), "the window a power of two");
        assert!(Self::RAM_WORDS <= Self::WINDOW_WORDS, "the RAM inside its window");
        assert!(
            Self::WINDOW_WORDS.is_multiple_of(DATA_PAGE_WORDS),
            "the window whole pages"
        );
        assert!(size_of::<Self::Attr>() == Self::GRANULES, "a byte a granule");
        assert!(size_of::<Self::CodeBits>() == Self::PAGES / 8, "a bit a page");
        Mem::Flat {
            mask: (Self::WINDOW_WORDS - 1) as u64,
            shift: 1,
            bytes: Self::WINDOW_BYTES,
        }
    };
}

/// 64 K data words: all of page 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ram64K;

impl Geometry for Ram64K {
    const TAG: Tag = Tag { id: 1, name: "c55x" };
    const RAM_WORDS: u32 = 0x1_0000;
    const WINDOW_WORDS: u32 = 0x1_0000;
    type Attr = [u8; 2048];
    type CodeBits = [u64; 8];
}

/// 80 K data words: all of page 0 and 16 K words of page 1, in a window of 128 K words, the rest [`SLOW`]. Not a
/// measured DSP's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ram80K;

impl Geometry for Ram80K {
    const TAG: Tag = Tag {
        id: 2,
        name: "c55x-80k",
    };
    const RAM_WORDS: u32 = 0x1_4000;
    const WINDOW_WORDS: u32 = 0x2_0000;
    type Attr = [u8; 4096];
    type CodeBits = [u64; 16];
}

/// The data words the fast path reaches in the 64 K preset: `[0x60, RAM_WORDS)` of page 0 (the MMRs are below).
pub const RAM_WORDS: u32 = Ram64K::RAM_WORDS;
/// The memory lent to a block in the 64 K preset, in bytes.
pub const RAM_BYTES: usize = Ram64K::WINDOW_BYTES;

/// [`Part::attr`]: code may lie in the page, or the granule is watched; a block's write there is the interpreter's.
pub const CODE: u8 = 1;
/// [`Part::attr`]: not the DSP's own plain memory; every access there is the interpreter's.
pub const SLOW: u8 = 2;
/// [`Part::attr`]: the core's memory-mapped registers (below [`MMR_END`]); every access there is the interpreter's.
pub const MMR: u8 = 4;
/// [`Part::attr`]: in a run apart (`ngfxe_cpu_c55x::xlat::Blocks::private_run`), a write here is the interpreter's,
/// whose bus saves the granule before the run first writes it (`ngfxe_cpu_c55x::C55xBus::take_saved`). A translator
/// that makes blocks for such runs ([`crate::front::BusRules::PRIVATE_RUNS`]) holds it on every granule but those
/// the run in progress has saved; its blocks' write guards mind it while [`Part::wextra`] holds it, in such a run alone.
pub const SAVE: u8 = 8;

/// **The C55x's frame**.
pub type Frame<R = Ram64K> = ngfxe_xlat::frame::Frame<Part<R>>;

/// The frame's C55x part, beside the engine's head ([`ngfxe_xlat::frame::Head`]; a block that loads BRCx sets its age
/// base to minus the count there, so the age is 0 after that bundle). What a run sets, reads back and a hop writes lies
/// in the frame's first lines: past the 4 KB of attributes and mirror, a run's end read it from an evicted line.
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Part<R: Geometry = Ram64K> {
    /// The core's clock, master ticks per cycle as `clock.0 / clock.1` (set by the dispatcher), for a fill's wait in
    /// cycles.
    pub clock: (u64, u64),
    /// The run's step crossing ([`Cross`]; set by the dispatcher before each run).
    pub cross: Cross,
    /// The fills a run's blocks made ([`ngfxe_xlat::ir::Inst::Fill`]), handed back to the core after the run
    /// (`Lead3::take_fills`) and zeroed.
    pub fills: ngfxe_cpu_c55x::xlat::Fetch,
    /// The mirror's blocks a run's fills changed: bit `i % 64` of word `i / 64` for block `i`.
    pub filled_blocks: [u64; CACHE_BLOCKS / 64],
    /// The granules' attributes ([`CODE`], [`SLOW`], [`MMR`]): 32 words each ([`GRANULE_WORDS`]).
    pub attr: R::Attr,
    /// The instruction cache's mirror: each block's tag as the core holds it, synced by the dispatcher; a block's fetch
    /// checks read it ([`ngfxe_xlat::ir::Inst::Fetched`]).
    pub ctag: [u16; CACHE_BLOCKS],
    /// Each block's validity bits (bit `n` its line `n`).
    pub cvalid: [u8; CACHE_BLOCKS],
    /// The mirror as one word per block (tag above bit 8, validity bits below; [`Part::line_word`]), so a fetch check
    /// is one load, a mask and a comparison.
    pub cline: [u32; CACHE_BLOCKS],
    /// The coprocessor's second result, where its call leaves it for the block's code (`Guest::copr`, the hardware
    /// extensions' operation: ACy's final value). Last, so that no other offset moves.
    #[cfg(feature = "copr")]
    pub copr: u64,
    /// The attribute bits a write guard minds beside [`CODE`], [`SLOW`] and [`MMR`] (the blocks of a translator for runs
    /// apart, [`crate::front::BusRules::PRIVATE_RUNS`]): [`SAVE`] in a run apart, else none (set by the dispatcher).
    /// Before the far pages' fields: no other block's offset moves.
    pub wextra: u64,
    /// **The far pages' decoded code** (`front::BusRules::FAR_WRITES`, [`Part::far_code_near`]): the data page each
    /// slot holds, page `p` in slot `p % FAR_SLOTS` (0 for none: page 0 is never far).
    pub far_pages: [u32; FAR_SLOTS],
    /// The wait of a program word fetched plainly (`ngfxe_cpu_c55x::C55xBus::PLAIN_FETCH`), master ticks, which
    /// [`Part::fetch_cycles`] was made for, with [`Part::clock`].
    pub fetch_word_ticks: u32,
    /// The cycles such a fetch of one to four words waits, 16 bits each, a word's lowest; 0 where they do not fit 16
    /// bits.
    pub fetch_cycles: u64,
    /// Each slot's page's decoded-code bits over its 128 KB: `Lead3::code_pages`' eight words there (a bit a 256-byte
    /// program page), synced by the dispatcher with the window's code pages ([`Part::far_sync`]).
    pub far_code: [[u64; 8]; FAR_SLOTS],
    /// A page a block's far write found no slot for (its write refused), given one by the dispatcher after the run
    /// ([`Part::far_page`]); 0 for none.
    pub far_wanted: u64,
}

/// The data pages whose decoded code the frame holds for blocks' far writes ([`Part::far_pages`]).
pub const FAR_SLOTS: usize = 4;

// what a run sets and reads back in the frame's first three lines, the block that left in the second (the head's,
// `ngfxe_xlat::frame::Head::last`)
const _: () = assert!(ngfxe_xlat::frame::part_offset::<Part>() == 128);
const _: () = assert!(core::mem::offset_of!(Frame, guest.cross) + size_of::<Cross>() <= 192);
const _: () = assert!(ngfxe_xlat::frame::part_offset::<Part<Ram80K>>() == 128);
const _: () = assert!(core::mem::offset_of!(Frame<Ram80K>, guest.cross) + size_of::<Cross>() <= 192);

// the 64 K preset's frame, field by field: a change here moves every block's offsets and the run's cache lines
const _: () = {
    use core::mem::offset_of;
    let copr = if cfg!(feature = "copr") { 8 } else { 0 };
    assert!(offset_of!(Frame, guest.fetch_cycles) == 4136 + copr);
    assert!(offset_of!(Frame, guest.far_code) == 4144 + copr);
    assert!(offset_of!(Frame, guest.far_wanted) == 4400 + copr);
    assert!(size_of::<Frame>() == 4408 + copr);
    assert!(offset_of!(Part, attr) == 136);
    assert!(offset_of!(Part, ctag) == 2184);
    assert!(offset_of!(Part, cvalid) == 2696);
    assert!(offset_of!(Part, cline) == 2952);
};

/// Sets `bits` on page `p`'s granules of `attr` ([`Part::mark_page`]). Keep it not generic: as a call it keeps the
/// dispatcher's loop over the code pages (`Dispatcher::sync`) small enough to unroll.
fn mark_page(attr: &mut [u8], p: usize, bits: u8) {
    for a in attr.iter_mut().skip(p * PAGE_GRANULES).take(PAGE_GRANULES) {
        *a |= bits;
    }
}

/// What an executor needs to cross the machine's step itself at a chain point past the step's edge (`Guest::cross`),
/// as the dispatcher does between runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Cross {
    /// The run's limit, the core's local time in master ticks; 0 for a run that crosses no step.
    pub limit: u64,
    /// The core's local time at the run's start (master ticks), and its remainder (`1/den` ticks).
    pub local: u64,
    /// The remainder.
    pub frac: u64,
    /// The budget counter at the run's start (the counter less it is the run's).
    pub base: u64,
    /// The steps the run crossed (the dispatcher counts them and takes its edge from the frame).
    pub crossed: u64,
}

/// The instruction cache's blocks (`ngfxe_cpu_c55x::xlat::BLOCKS`).
pub const CACHE_BLOCKS: usize = 256;

impl<R: Geometry> Default for Part<R> {
    /// Nothing marked but each page's MMRs and the window's words past the RAM; the mirror empty.
    fn default() -> Part<R> {
        Part {
            attr: R::Attr::made(|g| {
                let w = (g as u32) * GRANULE_WORDS;
                if w % DATA_PAGE_WORDS < MMR_END {
                    MMR
                } else if w >= R::RAM_WORDS {
                    SLOW
                } else {
                    0
                }
            }),
            ctag: [0xFFFF; CACHE_BLOCKS],
            cvalid: [0; CACHE_BLOCKS],
            cline: [0xFFFF << 8; CACHE_BLOCKS],
            fills: ngfxe_cpu_c55x::xlat::Fetch::default(),
            filled_blocks: [0; CACHE_BLOCKS / 64],
            clock: (18, 1),
            fetch_word_ticks: 0,
            fetch_cycles: 0,
            cross: Cross::default(),
            #[cfg(feature = "copr")]
            copr: 0,
            wextra: 0,
            far_pages: [0; FAR_SLOTS],
            far_code: [[0; 8]; FAR_SLOTS],
            far_wanted: 0,
        }
    }
}

impl<R: Geometry> Part<R> {
    /// Block `i`'s word of the mirror made again from its tag and validity bits ([`Part::cline`]).
    pub fn line_word(&mut self, i: usize) {
        if let (Some(w), Some(&t), Some(&v)) = (self.cline.get_mut(i), self.ctag.get(i), self.cvalid.get(i)) {
            *w = u32::from(t) << 8 | u32::from(v);
        }
    }

    /// **The MMRs on page 0 alone** (a core of revision 2, SPRU371F §3.1): the first words of the pages past it are
    /// memory like the rest of their page, or past the RAM.
    pub fn mmrs_on_page_0(&mut self) {
        let page = (DATA_PAGE_WORDS / GRANULE_WORDS) as usize;
        for (g, a) in self.attr.cells_mut().iter_mut().enumerate().skip(page) {
            if *a & MMR != 0 {
                *a &= !MMR;
                if g as u32 * GRANULE_WORDS >= R::RAM_WORDS {
                    *a |= SLOW;
                }
            }
        }
    }

    /// Every block's word of the mirror made again ([`Part::cline`]).
    pub fn line_words(&mut self) {
        for i in 0..CACHE_BLOCKS {
            self.line_word(i);
        }
    }

    /// Sets `bits` on the granules of the program bytes `[lo, hi)` that fall in the internal RAM.
    pub fn mark_bytes(&mut self, lo: u32, hi: u32, bits: u8) {
        if hi <= lo {
            return;
        }
        let (first, last) = (lo / (2 * GRANULE_WORDS), (hi - 1) / (2 * GRANULE_WORDS));
        for g in first..=last {
            if let Some(a) = self.attr.cells_mut().get_mut(g as usize) {
                *a |= bits;
            }
        }
    }

    /// Sets `bits` on page `p`'s granules (a code page of the core's).
    pub fn mark_page(&mut self, p: usize, bits: u8) {
        mark_page(self.attr.cells_mut(), p, bits);
    }

    /// Sets `bits` on the pages of the data words `[lo, hi)`.
    pub fn mark_words(&mut self, lo: u32, hi: u32, bits: u8) {
        self.mark_bytes(lo.saturating_mul(2), hi.saturating_mul(2), bits);
    }

    /// Whether a block's write of far data word `w` (23 bits) may meet the core's decoded code, the write then the
    /// interpreter's: its bytes, or the `FETCHED_WINDOW` bytes before them (a fetching bundle's reach, where the
    /// interpreter trips), in a page its slot's bits mark ([`Part::far_code`]). True where the word's page holds no
    /// slot here, the page then asked for ([`Part::far_wanted`]); and for page 0, never far.
    pub fn far_code_near(&mut self, w: u32) -> bool {
        let page = w >> 16;
        if page == 0 {
            return true;
        }
        let s = page as usize % FAR_SLOTS;
        if self.far_pages.get(s) != Some(&page) {
            self.far_wanted = u64::from(page);
            return true;
        }
        // the word's first byte in its page; a reach back past the page's start is refused (the front's MMR guard keeps
        // a far write's offset clear of it)
        let b = (w & 0xFFFF) << 1;
        let Some(from) = b.checked_sub(ngfxe_cpu_c55x::tripwire::FETCHED_WINDOW) else {
            return true;
        };
        let Some(bits) = self.far_code.get(s) else {
            return true;
        };
        (from >> 8..=(b + 1) >> 8).any(|q| bits.get((q / 64) as usize).is_none_or(|x| x >> (q % 64) & 1 != 0))
    }

    /// Gives data page `p` its slot ([`Part::far_pages`]), the page there before dropped, with the core's decoded-code
    /// bits (`pages`: `Lead3::code_pages`).
    pub fn far_page(&mut self, p: u64, pages: &[u64]) {
        if let Some(slot) = self.far_pages.get_mut((p % FAR_SLOTS as u64) as usize) {
            // no address has a page past 16 bits: such a one leaves the slot empty
            *slot = u32::from(u16::try_from(p).unwrap_or(0));
        }
        self.far_sync(pages);
    }

    /// Every slot's bits again from the core's decoded-code pages (`pages`: `Lead3::code_pages`); a word past them
    /// marks all its pages (the writes there refused).
    pub fn far_sync(&mut self, pages: &[u64]) {
        for (&p, bits) in self.far_pages.iter().zip(self.far_code.iter_mut()) {
            if p != 0 {
                let at = p as usize * 8;
                for (i, w) in bits.iter_mut().enumerate() {
                    *w = pages.get(at + i).copied().unwrap_or(u64::MAX);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_xlat::guest::Guest;
    use ngfxe_xlat::mem::Mem;

    use super::{CODE, Frame, GRANULE_WORDS, Geometry, MMR, PAGE_GRANULES, Part, Ram64K, Ram80K, SLOW};
    use crate::C55x;

    /// **The 64 K preset's constants, as literals**: the executors lower every block from these.
    #[test]
    fn the_64k_preset_is_the_frame_it_always_was() {
        let (tag, mem, attr, mirror) = (
            <C55x as Guest>::TAG,
            <C55x as Guest>::MEM,
            <C55x as Guest>::ATTR,
            <C55x as Guest>::MIRROR,
        );
        assert_eq!((tag.id, tag.name), (1, "c55x"));
        assert_eq!(
            mem,
            Mem::Flat {
                mask: 0xFFFF,
                shift: 1,
                bytes: 0x2_0000
            }
        );
        assert_eq!((attr.offset, attr.len), (136, 2048));
        assert_eq!((mirror.offset, mirror.len), (2952, 256));
        assert_eq!((Ram64K::PAGES, Ram64K::GRANULES, Ram64K::DATA_PAGES), (512, 2048, 1));
    }

    /// The 64 K preset's attributes at the frame's making: its three MMR granules, nothing else.
    #[test]
    fn the_64k_preset_marks_the_mmrs_alone() {
        let p = Part::<Ram64K>::default();
        let (mmr, rest) = p.attr.split_at(3);
        assert_eq!(mmr, [MMR; 3]);
        assert!(rest.iter().all(|&a| a == 0));
    }

    /// The 80 K preset's layout holds: a contiguous mask, a 16-bit access inside the lent bytes, a power-of-two table,
    /// the mirror past it, a distinct tag.
    #[test]
    fn the_80k_preset_holds_together() {
        let mem = <C55x<Ram80K> as Guest>::MEM;
        assert_eq!(
            mem,
            Mem::Flat {
                mask: 0x1_FFFF,
                shift: 1,
                bytes: 0x4_0000
            }
        );
        assert!(mem.fits(2) && !mem.fits(4));
        let attr = <C55x<Ram80K> as Guest>::ATTR;
        assert_eq!((attr.offset, attr.len), (136, 4096));
        assert!(attr.len.is_power_of_two());
        assert_eq!(<C55x<Ram80K> as Guest>::MIRROR.offset, 2952 + 2048);
        assert_ne!(<C55x<Ram80K> as Guest>::TAG.id, <C55x as Guest>::TAG.id);
        assert_eq!((Ram80K::PAGES, Ram80K::GRANULES, Ram80K::DATA_PAGES), (1024, 4096, 2));
    }

    /// The 80 K preset's attributes at the frame's making: the MMRs of both pages, the words past the RAM slow, every
    /// word between plain.
    #[test]
    fn the_80k_preset_guards_the_words_past_its_ram() {
        let p = Part::<Ram80K>::default();
        let at = |w: u32| p.attr[(w / GRANULE_WORDS) as usize];
        for w in [0, 0x5F, 0x1_0000, 0x1_005F] {
            assert_eq!(at(w), MMR, "{w:#x}");
        }
        for w in [0x60, 0xFFFF, 0x1_0060, 0x1_3FFF] {
            assert_eq!(at(w), 0, "{w:#x}");
        }
        for w in [0x1_4000, 0x1_8000, 0x1_FFFF] {
            assert_eq!(at(w), SLOW, "{w:#x}");
        }
        assert_eq!(
            p.attr.iter().filter(|&&a| a == SLOW).count(),
            (0xC000 / GRANULE_WORDS) as usize
        );
    }

    /// A page of code past page 0 is marked in its own granules.
    #[test]
    fn a_code_page_past_page_0_is_marked() {
        let mut p = Part::<Ram80K>::default();
        p.mark_page(0x200, CODE);
        assert_eq!(
            p.attr[0x800..0x800 + PAGE_GRANULES],
            [MMR | CODE, MMR | CODE, MMR | CODE, CODE]
        );
        assert_eq!(p.attr[0x800 + PAGE_GRANULES], 0);
    }

    /// **A far write's code check**: refused where the page holds no slot (and the page asked for), where the word's
    /// bytes or the 64 before them meet a marked 256-byte page of its slot, where that reach would start in the page
    /// before, and on page 0; let through elsewhere; the bits as the core's after a sync.
    #[test]
    fn a_far_write_is_checked_against_its_page_s_decoded_code() {
        let mut p = Part::<Ram64K>::default();
        // the core's map: program page 0x8204 (bytes 820400-8204FF: words 410200-41027F) decoded
        let mut pages = alloc::vec![0u64; 1024];
        let mark = |pages: &mut [u64], q: usize| pages[q / 64] |= 1 << (q % 64);
        mark(&mut pages, 0x8204);
        assert!(p.far_code_near(0x41_0100), "no slot yet");
        assert_eq!(p.far_wanted, 0x41);
        p.far_wanted = 0;
        p.far_page(0x41, &pages);
        assert_eq!(p.far_pages[0x41 % super::FAR_SLOTS], 0x41);
        assert!(
            !p.far_code_near(0x41_0100),
            "page 0x8202, 64 bytes after 0x8201: none decoded"
        );
        assert!(p.far_code_near(0x41_0200), "in the decoded page");
        assert!(p.far_code_near(0x41_027F), "its last word");
        assert!(
            p.far_code_near(0x41_0280),
            "the next page's first word, in the fetch window's reach"
        );
        assert!(p.far_code_near(0x41_029F), "the window's last word");
        assert!(!p.far_code_near(0x41_02A0), "past the window's reach");
        assert!(
            p.far_code_near(0x41_001F),
            "a reach that would start in the page before"
        );
        assert!(!p.far_code_near(0x41_0020), "its first byte 64 past the page's start");
        assert!(p.far_code_near(0x0100), "page 0: never far");
        assert_eq!(p.far_wanted, 0, "nothing asked for while the slot held its page");
        // another page of the slot: refused and asked for, the slot's page kept until the dispatcher gives it
        assert!(p.far_code_near(0x45_0100));
        assert_eq!(p.far_wanted, 0x45);
        assert!(!p.far_code_near(0x41_0100));
        // the core decodes page 0x8202 later: the sync brings it
        mark(&mut pages, 0x8202);
        assert!(!p.far_code_near(0x41_0100), "not synced yet");
        p.far_sync(&pages);
        assert!(p.far_code_near(0x41_0100));
        // a page given another slot's page drops it
        p.far_page(0x45, &pages);
        assert!(p.far_code_near(0x41_0300));
        assert_eq!(p.far_wanted, 0x41);
    }

    #[test]
    fn a_page_outside_the_address_space_cannot_alias_a_lower_page() {
        let mut p = Part::<Ram64K>::default();
        p.far_page(0x1_0000_0001, &[0; 16]);
        assert!(p.far_code_near(0x1_0100));
        assert_eq!(p.far_wanted, 1);
        assert_eq!(p.far_pages[1], 0);
        p.far_page(u64::from(u16::MAX), &[]);
        assert!(p.far_code_near(0xffff_0100));
        assert_eq!(p.far_wanted, 1);
    }

    /// Each preset's frame: the 80 K table's growth is the 80 K frame's alone; the coprocessor's word (the feature
    /// `copr`) is eight bytes more in both, as is the write guards' extra bits' word (`wextra`) in every build; the far
    /// pages' slots 296 more in both.
    #[test]
    fn each_preset_has_its_frame() {
        let copr = if cfg!(feature = "copr") { 8 } else { 0 };
        assert_eq!(size_of::<Frame>(), 4104 + 8 + 296 + copr);
        assert_eq!(size_of::<Frame<Ram80K>>(), 4104 + 8 + 296 + 2048 + copr);
    }
}
