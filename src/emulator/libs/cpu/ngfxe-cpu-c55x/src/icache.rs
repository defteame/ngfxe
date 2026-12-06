// SPDX-License-Identifier: MPL-2.0

//! The Lead3's instruction cache, for time only: the memory's side of the cost model. It decides what a fetch from the
//! memory behind the megacell's memory interface costs, and changes no register, value or flow. The N-version
//! reference has none.
//!
//! The cache \[R: TI US 6,658,578 §14, the Lead3 megacell's\] holds 2 K words (4 KB), direct-mapped: 256 blocks of 16
//! bytes, each block four 32-bit lines with a validity bit per line and one tag (program address bits 23–12); the
//! block index is bits 11–4, the line bits 3–2 (§14.3, Table 96). It is a read-only instruction cache over the
//! external memory: "the internal SARAM … is not cacheable" (§14.8). A hit returns in the fetch cycle (§14.1). A miss
//! goes to the memory interface, and "the Cache will return an ready back to the CPU when the entire fetch (block) is
//! completed", one clock after the data (§14.6: [`MISS_RETURN_CYCLES`]). The fill is a line, a half block or the whole
//! block from its first word, as the cache's burst configuration register says (§14.5, §14.17; Table 110,
//! `BURST_LEN`: `00` a line, `10` a 64-bit burst, `11` a 128-bit burst; reset `00`); the bus answers it
//! ([`C55xBus::cache_burst`]). The status register's three bits (§14.9.1.1; SPRU371F §2.10.4): CAEN clear, "the Cache
//! Controller will never receive a program request" and the contents stay; CAFRZ set, a miss is served but "its
//! contents are not updated"; CACLR "flushes only the validation bits".
//!
//! The firmware's use \[C, the six builds\]: `init` sets CAEN and writes port `0x0801` (the word at offset 1 of the
//! megacell's private page `0x0800`, where the patent puts `BURST_LEN` in the cache's slot) with the code of a 128-bit
//! burst, the whole block \[D\]. It then sets CACLR and polls MMR `0x37` bit 13 until the clear is done (A 04.08
//! `0x01E943`– `0x01E955`, B 03.10 `0x01B478`–`0x01B489`). CAFRZ is never written (the delta register's
//! `L3-CACLR-ACK`). The fill policy is read at each miss ([`C55xBus::cache_burst`]): the patent asks that the register
//! be written with the cache disabled; the firmware writes it just after CAEN, before any fill \[S\].
//!
//! Not modelled \[S\]: the clear's duration (256 cycles, one a block, §14.9.1.1); the core completes CACLR at once, so
//! its poll passes at once, as `L3-CACLR-ACK` reads it. The sequential core fetches only what it executes, so there is
//! no instruction-buffer fetch advance and no dismissed fill of a false path (§14.11–§14.12). The emulation's
//! breakpoint writes and the miss counter are left out. Which memory is cacheable, and what a fill costs, are the
//! bus's ([`C55xBus::cacheable`], [`C55xBus::fill_wait`]): the UPP's board facts, not the megacell's.

use crate::bus::C55xBus;

/// Blocks in the cache (§14.3: 2 K words in 16-byte blocks) \[R\].
pub const BLOCKS: usize = 256;
/// Bytes a block (8 words: four 32-bit lines) \[R\].
pub const BLOCK_BYTES: u32 = 16;
/// Bytes a line (32 bits: the program bus's width, one validity bit) \[R\].
pub const LINE_BYTES: u32 = 4;
/// The cycles a miss adds after its fill: the data latched in the cache and returned the next cycle (§14.6) \[R\].
pub const MISS_RETURN_CYCLES: u64 = 1;
/// A tag no block holds (the tags are 12 bits).
const NO_TAG: u16 = 0xFFFF;

/// Program byte `a`'s block index, tag and line in the block \[R\].
#[inline(always)]
const fn slot(a: u32) -> (usize, u16, u32) {
    (((a >> 4) as usize) % BLOCKS, ((a >> 12) & 0xFFF) as u16, (a >> 2) & 3)
}

/// Whether a block's `tag` and validity bits `v` are a state no cache leaves: a tag past 12 bits, a validity bit past
/// the fourth line, a valid line under no tag.
const fn impossible(tag: u16, v: u8) -> bool {
    (tag != NO_TAG && tag > 0xFFF) || v > 0xF || (tag == NO_TAG && v != 0)
}

/// Whether the core has the Lead3's instruction cache (a knob: [`crate::Config::icache`], recorded in the `lead3`
/// section).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ICacheModel {
    /// No cache: every fetch from memory with wait states pays them (the waits' model; the manuals' machine).
    None = 0,
    /// The Lead3's \[R\].
    Lead3 = 1,
}

/// How many 32-bit lines a miss fills, from `BURST_LEN` (Table 110): `11` the block, `10` its half, `00` the line; the
/// reserved `01` read as a line \[S\].
#[must_use]
pub const fn fill_lines(burst_len: u8) -> u32 {
    match burst_len & 3 {
        3 => 4,
        2 => 2,
        _ => 1,
    }
}

/// The cache's state (the `lead3` section's `L3C1` group, [`crate::state`]) and its counts; two caches are equal when
/// their state is (the counts of changes aside).
#[derive(Clone, Debug)]
pub struct ICache {
    /// Each block's tag (program address bits 23–12), [`NO_TAG`] for none.
    pub(crate) tags: [u16; BLOCKS],
    /// Each block's validity bits, bit `n` its line `n`.
    pub(crate) valid: [u8; BLOCKS],
    /// Lines found valid.
    pub hits: u64,
    /// Lines missed (each miss a fill).
    pub misses: u64,
    /// Lines filled.
    pub filled: u64,
    /// Master ticks the fills waited.
    pub fill_ticks: u64,
    /// Changes to the tags and validity bits so far (a fill kept, a clear): the process's count, not state, which a
    /// translator's mirror of the cache follows.
    pub changes: u64,
    /// The block the last change was to, when it was one block's (a fill); [`BLOCKS`] after a clear.
    pub last: u16,
}

impl PartialEq for ICache {
    fn eq(&self, other: &ICache) -> bool {
        self.tags == other.tags
            && self.valid == other.valid
            && self.hits == other.hits
            && self.misses == other.misses
            && self.filled == other.filled
            && self.fill_ticks == other.fill_ticks
    }
}

impl Eq for ICache {}

impl Default for ICache {
    fn default() -> ICache {
        ICache::new()
    }
}

impl ICache {
    /// Empty: every line invalid (the hardware reset's state \[S\]: the firmware clears it before it runs cached code).
    #[must_use]
    pub const fn new() -> ICache {
        ICache {
            tags: [NO_TAG; BLOCKS],
            valid: [0; BLOCKS],
            hits: 0,
            misses: 0,
            filled: 0,
            fill_ticks: 0,
            changes: 0,
            last: BLOCKS as u16,
        }
    }

    /// CACLR: every validity bit cleared (§14.9.1.1).
    pub fn clear(&mut self) {
        self.valid = [0; BLOCKS];
        self.changed_all();
    }

    /// Counts a change to the blocks not made by one fill (a clear, a translated block's fills, a load), with
    /// [`BLOCKS`] as its block.
    pub(crate) fn changed_all(&mut self) {
        self.changes += 1;
        self.last = BLOCKS as u16;
    }

    /// The counts that are state: lines hit, missed and filled, and the fills' master ticks.
    #[must_use]
    pub fn counts(&self) -> [u64; 4] {
        [self.hits, self.misses, self.filled, self.fill_ticks]
    }

    /// Each block's tag (`0xFFFF` for none) and validity bits (bit `n` its line `n`), for a translator's mirror.
    #[must_use]
    pub fn blocks(&self) -> (&[u16; BLOCKS], &[u8; BLOCKS]) {
        (&self.tags, &self.valid)
    }

    /// Lines valid now.
    #[must_use]
    pub fn valid_lines(&self) -> u32 {
        self.valid.iter().map(|v| v.count_ones()).sum()
    }

    /// The first block in a state no cache leaves (`impossible`), if any: a loaded section's check ([`crate::state`]).
    #[must_use]
    pub(crate) fn bad_block(&self) -> Option<usize> {
        (0..BLOCKS).find(|&i| impossible(self.tags[i], self.valid[i]))
    }

    /// Whether the line holding program byte `a` is valid.
    #[must_use]
    #[inline(always)]
    pub fn holds(&self, a: u32) -> bool {
        let (i, tag, line) = slot(a);
        self.tags[i] == tag && self.valid[i] & (1 << line) != 0
    }

    /// [`ICache::fetch`] with its every-line-held case inlined; a missed line hands the whole fetch to `fetch` (the
    /// look changed nothing).
    #[inline(always)]
    pub fn fetch_found<B: C55xBus>(&mut self, bus: &mut B, lo: u32, hi: u32, frozen: bool) -> (u64, u64) {
        let mut a = lo & !(LINE_BYTES - 1);
        let mut n = 0;
        while a < hi {
            if !self.holds(a) {
                return self.fetch(bus, lo, hi, frozen);
            }
            n += 1;
            a += LINE_BYTES;
        }
        self.hits += n;
        (0, 0)
    }

    /// Fetches program bytes `[lo, hi)` through the cache ([`fetch_lines`]), fills kept unless `frozen` (CAFRZ).
    /// Returns the master ticks waited and the cycles the misses add ([`MISS_RETURN_CYCLES`] each).
    #[inline]
    pub fn fetch<B: C55xBus>(&mut self, bus: &mut B, lo: u32, hi: u32, frozen: bool) -> (u64, u64) {
        let Some(f) = fetch_lines(&mut self.tags, &mut self.valid, &mut BusFill(bus), lo, hi, frozen) else {
            unreachable!("the bus's fills are never refused");
        };
        self.hits += f.hits;
        self.misses += f.misses;
        self.filled += f.filled;
        self.fill_ticks += f.ticks;
        if f.kept != 0 {
            self.changes += f.kept;
            self.last = f.last;
        }
        (f.ticks, f.misses * MISS_RETURN_CYCLES)
    }

    /// Takes back a translated block's fills, made over a mirror of the cache by [`fetch_lines`]: `blocks` holds each
    /// block's index, tag and validity bits after the block's run, `f` the fetches' counts. The count of changes moves
    /// once, with no last block ([`BLOCKS`]: a mirror that follows the cache copies it whole). A block in a state no
    /// cache leaves is not taken.
    pub fn take_fills(&mut self, f: &Fetch, blocks: &[(u8, u16, u8)]) {
        self.hits += f.hits;
        self.misses += f.misses;
        self.filled += f.filled;
        self.fill_ticks += f.ticks;
        let mut changed = false;
        for &(i, tag, v) in blocks {
            if impossible(tag, v) {
                continue;
            }
            let i = usize::from(i);
            self.tags[i] = tag;
            self.valid[i] = v;
            changed = true;
        }
        if changed {
            self.changed_all();
        }
    }
}

/// The memory behind the cache, as [`fetch_lines`] asks it: the core's bus, or a translated block's ports, which may
/// refuse a fill.
pub trait FillMemory {
    /// The burst configuration, `BURST_LEN` ([`C55xBus::cache_burst`]): asked at each miss.
    fn burst(&mut self) -> u8;
    /// A fill of `bytes` program bytes at `addr`: the master ticks it keeps the core waiting ([`C55xBus::fill_wait`]),
    /// or `None` when refused, the memory untouched (a fill that would report something at the bus is left to the
    /// interpreter).
    fn fill(&mut self, addr: u32, bytes: u32) -> Option<u64>;
}

/// The core's bus as the memory behind the cache: never refuses a fill.
struct BusFill<'a, B: C55xBus>(&'a mut B);

impl<B: C55xBus> FillMemory for BusFill<'_, B> {
    #[inline]
    fn burst(&mut self) -> u8 {
        self.0.cache_burst()
    }
    #[inline]
    fn fill(&mut self, addr: u32, bytes: u32) -> Option<u64> {
        Some(self.0.fill_wait(addr, bytes))
    }
}

/// What one fetch through the cache did ([`fetch_lines`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fetch {
    /// The master ticks its fills waited.
    pub ticks: u64,
    /// Lines found valid.
    pub hits: u64,
    /// Lines missed (each a fill, each [`MISS_RETURN_CYCLES`] more).
    pub misses: u64,
    /// Lines filled.
    pub filled: u64,
    /// Fills kept (the tags and validity bits changed: not frozen).
    pub kept: u64,
    /// The block of the last fill kept.
    pub last: u16,
}

/// The cache's rule, shared by [`ICache::fetch`] and a translated block's fills over the translator's mirror of the
/// cache (never a copy). Each 32-bit line of `[lo, hi)` is a hit, or a miss that fills [`fill_lines`] of the memory's
/// burst from the burst's first line, kept unless `frozen` (CAFRZ); a kept fill under a different tag first empties
/// the block. `None` when the memory refused a fill: the lines before it have then changed, and the caller puts them
/// back.
#[inline]
pub fn fetch_lines<M: FillMemory>(
    tags: &mut [u16; BLOCKS],
    valid: &mut [u8; BLOCKS],
    mem: &mut M,
    lo: u32,
    hi: u32,
    frozen: bool,
) -> Option<Fetch> {
    let mut f = Fetch::default();
    let mut a = lo & !(LINE_BYTES - 1);
    while a < hi {
        let (i, tag, line) = slot(a);
        if tags[i] == tag && valid[i] & (1 << line) != 0 {
            f.hits += 1;
        } else {
            let n = fill_lines(mem.burst());
            // the fill: its first line (the block's, the half's, or this one) and its lines
            let first = line & !(n - 1);
            let block = a & !(BLOCK_BYTES - 1);
            let t = mem.fill(block + first * LINE_BYTES, n * LINE_BYTES)?;
            f.misses += 1;
            f.ticks += t;
            f.filled += u64::from(n);
            if !frozen {
                if tags[i] != tag {
                    tags[i] = tag;
                    valid[i] = 0;
                }
                valid[i] |= (((1u16 << n) - 1) << first) as u8;
                f.kept += 1;
                f.last = i as u16;
            }
        }
        a += LINE_BYTES;
    }
    Some(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::BusFault;
    use ngfxe_emu_core::Origin;

    /// A bus whose fills cost 10 ticks a byte, its burst code settable, every fill recorded.
    struct Fill {
        burst: u8,
        fills: alloc::vec::Vec<(u32, u32)>,
    }

    impl C55xBus for Fill {
        fn fetch(&mut self, _: u32, buf: &mut [u8]) -> usize {
            buf.len()
        }
        fn read(&mut self, _: u32, _: Origin) -> Result<u16, BusFault> {
            Ok(0)
        }
        fn write(&mut self, _: u32, _: u16, _: Origin) -> Result<(), BusFault> {
            Ok(())
        }
        fn io_read(&mut self, _: u16, _: Origin) -> Result<u16, BusFault> {
            Ok(0)
        }
        fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
            Ok(())
        }
        fn cache_burst(&mut self) -> u8 {
            self.burst
        }
        fn fill_wait(&mut self, addr: u32, bytes: u32) -> u64 {
            self.fills.push((addr, bytes));
            10 * u64::from(bytes)
        }
    }

    impl ngfxe_emu_core::StepCrossing for Fill {}

    fn bus(burst: u8) -> Fill {
        Fill {
            burst,
            fills: alloc::vec::Vec::new(),
        }
    }

    /// [`ICache::fetch_found`] answers and leaves the cache, its counts and the bus's fills as [`ICache::fetch`] does,
    /// over nearby fetches, frozen or not, at every burst.
    #[test]
    fn the_found_path_is_the_fetch() {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for burst in 0..4 {
            let (mut a, mut ba) = (ICache::new(), bus(burst));
            let (mut b, mut bb) = (ICache::new(), bus(burst));
            for _ in 0..20_000 {
                let lo = 0x80_0000 + (next() % 3) as u32 * 0x1000 + (next() % 0x60) as u32;
                let hi = lo + 1 + (next() % 9) as u32;
                let frozen = next() % 8 == 0;
                assert_eq!(a.fetch(&mut ba, lo, hi, frozen), b.fetch_found(&mut bb, lo, hi, frozen));
                assert_eq!(
                    (
                        a.hits,
                        a.misses,
                        a.filled,
                        a.fill_ticks,
                        a.changes,
                        a.last,
                        a.tags,
                        a.valid
                    ),
                    (
                        b.hits,
                        b.misses,
                        b.filled,
                        b.fill_ticks,
                        b.changes,
                        b.last,
                        b.tags,
                        b.valid
                    )
                );
            }
            assert_eq!(ba.fills, bb.fills);
            assert!(a.hits > 1_000 && a.misses > 100, "{} {}", a.hits, a.misses);
        }
    }

    #[test]
    fn a_block_fill_serves_the_block_and_a_second_pass_hits() {
        let (mut c, mut b) = (ICache::new(), bus(3));
        // an instruction at 0x800006..0x80000A: lines 1 and 2 of block 0x80000; one miss fills the whole block
        assert_eq!(c.fetch(&mut b, 0x80_0006, 0x80_000A, false), (160, 1));
        assert_eq!(b.fills, [(0x80_0000, 16)]);
        assert_eq!((c.hits, c.misses, c.filled), (1, 1, 4));
        // the rest of the block hits, the next block misses
        assert_eq!(c.fetch(&mut b, 0x80_000A, 0x80_0012, false), (160, 1));
        assert_eq!(b.fills, [(0x80_0000, 16), (0x80_0010, 16)]);
        assert_eq!(
            c.fetch(&mut b, 0x80_0000, 0x80_0020, false),
            (0, 0),
            "all eight lines held"
        );
        assert_eq!(c.valid_lines(), 8);
    }

    #[test]
    fn the_burst_code_sets_the_fill() {
        // a line: only the missed lines; a half block: its half
        let (mut c, mut b) = (ICache::new(), bus(0));
        assert_eq!(c.fetch(&mut b, 0x80_0006, 0x80_000A, false), (80, 2));
        assert_eq!(b.fills, [(0x80_0004, 4), (0x80_0008, 4)]);
        let (mut c, mut b) = (ICache::new(), bus(2));
        assert_eq!(c.fetch(&mut b, 0x80_0006, 0x80_000A, false), (160, 2));
        assert_eq!(b.fills, [(0x80_0000, 8), (0x80_0008, 8)]);
        assert_eq!(c.valid_lines(), 4);
        // the reserved code reads as a line
        assert_eq!(fill_lines(1), 1);
    }

    #[test]
    fn direct_mapping_replaces_the_block_4_kib_apart() {
        let (mut c, mut b) = (ICache::new(), bus(3));
        let _ = c.fetch(&mut b, 0x80_0100, 0x80_0104, false);
        assert!(c.holds(0x80_0100));
        // 0x801100 maps onto the same block (index bits 11-4) with another tag: it replaces it
        let _ = c.fetch(&mut b, 0x80_1100, 0x80_1104, false);
        assert!(c.holds(0x80_1100) && !c.holds(0x80_0100));
        assert_eq!(c.misses, 2);
    }

    /// A memory that refuses its `n`-th fill (and every later one), its fills at 10 ticks a byte, the burst settable.
    struct Refuser {
        burst: u8,
        left: u32,
    }

    impl FillMemory for Refuser {
        fn burst(&mut self) -> u8 {
            self.burst
        }
        fn fill(&mut self, _: u32, bytes: u32) -> Option<u64> {
            if self.left == 0 {
                return None;
            }
            self.left -= 1;
            Some(10 * u64::from(bytes))
        }
    }

    /// [`fetch_lines`] over a copy of the lines decides as [`ICache::fetch`] does, and [`ICache::take_fills`] turns
    /// another cache into the one those fetches made; a refused fill gives `None`.
    #[test]
    fn the_rule_over_a_mirror_is_the_cache_s_own() {
        let mut x: u64 = 0x5EED_1CAC_E000_0001;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let (mut c, mut b) = (ICache::new(), bus(3));
        let (mut tags, mut valid) = (c.tags, c.valid);
        let mut other = ICache::new();
        for k in 0..20_000u32 {
            b.burst = (next() % 4) as u8;
            let lo = 0x80_0000 + (next() % 0x3000) as u32;
            let hi = lo + 1 + (next() % 12) as u32;
            let frozen = k % 97 == 0;
            let want = c.fetch(&mut b, lo, hi, frozen);
            let mut m = Refuser {
                burst: b.burst,
                left: u32::MAX,
            };
            let f = fetch_lines(&mut tags, &mut valid, &mut m, lo, hi, frozen).unwrap();
            assert_eq!((f.ticks, f.misses * MISS_RETURN_CYCLES), want, "fetch {k}");
            assert_eq!((tags, valid), (c.tags, c.valid), "fetch {k}'s lines");
            let blocks: alloc::vec::Vec<(u8, u16, u8)> = (0..BLOCKS).map(|i| (i as u8, tags[i], valid[i])).collect();
            other.take_fills(&f, &blocks);
        }
        assert_eq!(other, c, "the fills taken back: the same cache, the same counts");
        // a refusal: none, the caller puts the lines back
        let (mut t, mut v) = ([NO_TAG; BLOCKS], [0u8; BLOCKS]);
        let mut m = Refuser { burst: 0, left: 1 };
        assert_eq!(fetch_lines(&mut t, &mut v, &mut m, 0x80_0000, 0x80_0008, false), None);
    }

    #[test]
    fn frozen_a_miss_is_served_and_not_kept_and_the_clear_empties_it() {
        let (mut c, mut b) = (ICache::new(), bus(3));
        let _ = c.fetch(&mut b, 0x80_0000, 0x80_0004, false);
        assert_eq!(c.fetch(&mut b, 0x80_0040, 0x80_0044, true), (160, 1));
        assert!(
            !c.holds(0x80_0040) && c.holds(0x80_0000),
            "frozen: kept what it had, took nothing"
        );
        assert_eq!(
            c.fetch(&mut b, 0x80_0000, 0x80_0004, true),
            (0, 0),
            "frozen: hits served"
        );
        c.clear();
        assert_eq!(c.valid_lines(), 0);
        assert_eq!(c.fetch(&mut b, 0x80_0000, 0x80_0004, false), (160, 1));
    }
}
