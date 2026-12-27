// SPDX-License-Identifier: MPL-2.0

//! A making's copies, for blocks made off the machine's thread (the engine's `make_away`): what the front end reads,
//! copied at the hot count. An address the copies lack reads as not translatable and is remembered
//! ([`Copies::missing`]), so the block ends short but exact; the dispatcher keeps it or makes it again with the page.
//! The content is checked when the block comes back ([`Copies::hash`]).
//!
//! [`Copied`] carries a making as data, for the browser's second worker (`crate::wire`).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::Cell;
use core::marker::PhantomData;

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64_u32_le};
use ngfxe_xlat::exec::Made;

use crate::front::{Block, FrontOptions, Src, Window};
use crate::guest::Arm7;
use crate::guests::ArmGuest;

/// A code page's bytes: 4 KiB.
pub const CODE_PAGE: u32 = 0x1000;
/// The bytes from a making's pc the first copies hold at least (a block's longest straight line).
pub const COPIED: u32 = 256;
/// A page's translatable bits, one per halfword.
pub(crate) const OK_WORDS: usize = (CODE_PAGE / 2 / 64) as usize;

/// A page of code as copied.
#[derive(Clone, Debug)]
pub struct CodePage {
    /// Its first address (a multiple of [`CODE_PAGE`]).
    pub base: u32,
    /// Its bytes, in memory order.
    pub bytes: Box<[u8]>,
    /// Bit `i`: the instruction at `base + 2 i` may be translated ([`Src::ok`]).
    pub ok: [u64; OK_WORDS],
}

/// What a source copies for a making away.
pub trait Copier: Src {
    /// The page holding `a`, copied: `None` where no executable window holds it.
    fn page(&self, a: u32) -> Option<CodePage>;
    /// Every stop ([`Src::stop`]) as its key (`pc | thumb`).
    fn stops(&self) -> Vec<u32>;
}

/// The page holding `a` of the ARM7TDMI's code, copied through `src`'s [`Src`] reads.
pub fn page_of(src: &dyn Src, a: u32) -> Option<CodePage> {
    page_as::<Arm7>(src, a)
}

/// The page holding `a` of guest `G`'s code, copied through `src`'s [`Src`] reads.
pub fn page_as<G: ArmGuest>(src: &dyn Src, a: u32) -> Option<CodePage> {
    let base = a & !(CODE_PAGE - 1);
    src.window(base)?;
    let mut bytes = alloc::vec![0u8; CODE_PAGE as usize].into_boxed_slice();
    for (k, w) in bytes.chunks_exact_mut(4).enumerate() {
        w.copy_from_slice(&G::bytes(src.code32(base + 4 * k as u32)));
    }
    let mut ok = [0u64; OK_WORDS];
    for i in 0..(CODE_PAGE / 2) as usize {
        if src.ok(base + 2 * i as u32) {
            ok[i / 64] |= 1 << (i % 64);
        }
    }
    Some(CodePage { base, bytes, ok })
}

/// A making's copies: a [`Src`] over what was copied of guest `G`'s code.
#[derive(Clone, Debug)]
pub struct Copies<G: ArmGuest = Arm7> {
    windows: Vec<Window>,
    pages: Vec<CodePage>,
    stops: Vec<u32>,
    /// Other blocks' entries in the copied pages, as keys, ascending ([`Src::entry`]).
    entries: Vec<u32>,
    /// The places whose loads are asked of the run's devices, ascending ([`Src::far`]).
    far: Vec<u32>,
    /// The first address read that the copies lack.
    missing: Cell<Option<u32>>,
    guest: PhantomData<G>,
}

impl<G: ArmGuest> Copies<G> {
    /// Copies the windows, the stops and the pages holding `[pc, pc + 256)` from `c`.
    #[must_use]
    pub fn take(c: &dyn Copier, pc: u32) -> Copies<G> {
        let mut x = Copies {
            windows: c.windows(),
            pages: Vec::new(),
            stops: c.stops(),
            entries: Vec::new(),
            far: Vec::new(),
            missing: Cell::new(None),
            guest: PhantomData,
        };
        x.add(c, &[pc, pc.wrapping_add(COPIED - 1)]);
        x
    }

    /// Copies the pages holding `addrs` too (for a further round).
    pub fn add(&mut self, c: &dyn Copier, addrs: &[u32]) {
        for &a in addrs {
            let base = a & !(CODE_PAGE - 1);
            if !self.pages.iter().any(|p| p.base == base)
                && let Some(p) = c.page(base)
            {
                self.pages.push(p);
            }
        }
        self.missing.set(None);
    }

    /// The first address of each page copied.
    pub fn pages(&self) -> impl Iterator<Item = u32> + '_ {
        self.pages.iter().map(|p| p.base)
    }

    /// What they hold: the windows, the pages, the stops, the other blocks' entries and the places that ask the run's
    /// devices (for `crate::wire`).
    pub(crate) fn parts(&self) -> (&[Window], &[CodePage], [&[u32]; 3]) {
        (&self.windows, &self.pages, [&self.stops, &self.entries, &self.far])
    }

    /// The copies of these parts ([`Copies::parts`]).
    pub(crate) fn of_parts(
        windows: Vec<Window>,
        pages: Vec<CodePage>,
        [stops, mut entries, mut far]: [Vec<u32>; 3],
    ) -> Copies<G> {
        entries.sort_unstable();
        far.sort_unstable();
        Copies {
            windows,
            pages,
            stops,
            entries,
            far,
            missing: Cell::new(None),
            guest: PhantomData,
        }
    }

    /// Other blocks' entries (keys) the making may end at ([`Src::entry`]).
    pub fn set_entries(&mut self, mut keys: Vec<u32>) {
        keys.sort_unstable();
        self.entries = keys;
    }

    /// The places whose loads are asked of the run's devices ([`Src::far`]).
    pub fn set_far(&mut self, mut places: Vec<u32>) {
        places.sort_unstable();
        self.far = places;
    }

    /// The first address read that the copies lack, if any.
    #[must_use]
    pub fn missing(&self) -> Option<u32> {
        self.missing.get()
    }

    fn at(&self, a: u32) -> Option<(&CodePage, usize)> {
        let base = a & !(CODE_PAGE - 1);
        match self.pages.iter().find(|p| p.base == base) {
            Some(p) => Some((p, (a - base) as usize)),
            None => {
                if self.missing.get().is_none() {
                    self.missing.set(Some(a));
                }
                None
            }
        }
    }

    fn bytes<const N: usize>(&self, a: u32) -> Option<[u8; N]> {
        let (p, o) = self.at(a)?;
        p.bytes.get(o..o + N)?.try_into().ok()
    }

    /// The content hash of `spans` as these copies hold them, or as `src` holds them now where given.
    #[must_use]
    pub fn hash(spans: &[(u32, u32)], src: &dyn Src) -> u64 {
        let mut h = FNV1A64_OFFSET;
        for &(lo, hi) in spans {
            let mut a = lo & !1;
            while a < hi {
                h = fnv1a64_u32_le(h, u32::from(src.code16(a)));
                a = a.wrapping_add(2);
            }
        }
        h
    }
}

/// A making as data: the copies, the key and the options, so the block can be made where no closure goes.
#[derive(Clone, Debug)]
pub struct Copied<G: ArmGuest = Arm7> {
    /// Where the block begins.
    pub pc: u32,
    /// Its state: Thumb.
    pub thumb: bool,
    /// How it is made.
    pub opts: FrontOptions,
    /// Ask for a further round where the copies lack a page ([`Made::More`]), else keep the block.
    pub rounds: bool,
    /// The copies.
    pub copies: Copies<G>,
}

impl<G: ArmGuest> Copied<G> {
    /// Makes the block, as the dispatcher's own job does: the block and its content hash, a further round, or why no
    /// instruction translates.
    #[must_use]
    pub fn make(&self) -> Made<Block> {
        let b = G::make(&self.copies, self.pc, self.thumb, &self.opts);
        if let Some(a) = self.copies.missing().filter(|_| self.rounds) {
            return Made::More(alloc::vec![a]);
        }
        match b {
            Ok(b) => {
                let h = Copies::<G>::hash(&b.spans, &self.copies);
                Made::Block(Box::new(b), h)
            }
            Err(why) => Made::Failed(why),
        }
    }
}

impl<G: ArmGuest> Src for Copies<G> {
    fn code32(&self, pc: u32) -> u32 {
        self.bytes::<4>(pc).map_or(0, G::word)
    }

    fn code16(&self, pc: u32) -> u16 {
        self.bytes::<2>(pc).map_or(0, G::half)
    }

    fn window(&self, pc: u32) -> Option<Window> {
        self.windows.iter().copied().find(|w| w.holds(pc, 1))
    }

    fn windows(&self) -> Vec<Window> {
        self.windows.clone()
    }

    /// An ARM word is aligned and a Thumb halfword too: neither crosses a page.
    fn ok(&self, pc: u32) -> bool {
        self.at(pc)
            .is_some_and(|(p, o)| p.ok[o / 2 / 64] & (1 << ((o / 2) % 64)) != 0)
    }

    fn stop(&self, pc: u32, thumb: bool) -> bool {
        self.stops.contains(&crate::dispatch::key(pc, thumb))
    }

    fn entry(&self, pc: u32, thumb: bool) -> bool {
        self.entries.binary_search(&crate::dispatch::key(pc, thumb)).is_ok()
    }

    fn far(&self, pc: u32) -> bool {
        self.far.binary_search(&pc).is_ok()
    }

    fn literal(&self, a: u32) -> Option<u32> {
        if a & 3 != 0 {
            return None;
        }
        self.bytes::<4>(a).map(G::word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::make;
    use crate::front::tests::thumb_code;

    impl Copier for crate::front::tests::Code {
        fn page(&self, a: u32) -> Option<CodePage> {
            page_of(self, a)
        }

        fn stops(&self) -> Vec<u32> {
            self.stops.iter().map(|&(pc, t)| pc | u32::from(t)).collect()
        }
    }

    /// A block made from copies is the one the source makes; an address the copies lack ends it short and is named,
    /// and with its page copied the block is whole; the content hash is the source's while nothing wrote it.
    #[test]
    fn a_block_from_copies_is_the_source_s() {
        // 0x2FF0: MOVS r0, #1 seven times; B 0x3000 (the next page: followed) / 0x3000: MOVS r1, #2; BX lr
        let mut c = thumb_code(0x2FF0, &[0x2001; 7]);
        c.windows[0].base = 0;
        c.windows[0].end = 0x1_0000;
        c.lay(0x2FFE, &0xE7FFu16.to_be_bytes());
        c.lay(0x3000, &[0x21, 0x02, 0x47, 0x70]);
        let direct = make(&c, 0x2FF0, true, false).expect("a block");
        let x: Copies = Copies::take(&c, 0x2FF0);
        let first = make(&x, 0x2FF0, true, false).expect("a block");
        assert_eq!(x.missing(), None, "both pages were copied (pc + 255 reaches the next)");
        assert_eq!((first.len, &first.spans), (direct.len, &direct.spans));
        assert_eq!(<Copies>::hash(&first.spans, &x), <Copies>::hash(&direct.spans, &c));
        // a block whose code goes on in a page not copied
        let mut x2: Copies = Copies::take(&c, 0x2FF0);
        x2.pages.retain(|p| p.base == 0x2000);
        let short = make(&x2, 0x2FF0, true, false).expect("a block");
        assert!(x2.missing().is_some() && short.len < direct.len);
        x2.add(&c, &[x2.missing().unwrap_or(0)]);
        let whole = make(&x2, 0x2FF0, true, false).expect("a block");
        assert_eq!((whole.len, x2.missing()), (direct.len, None));
    }
}
