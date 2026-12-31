// SPDX-License-Identifier: MPL-2.0

//! The caches a core variant carries, for the time they cost alone: which lines are held, never what is in them.
//!
//! The architecture core asks a variant's [`Caches`] at each fetch from a new line and at each data access; what they do
//! not serve goes outside, and the bus says what that costs ([`ArmBus::outside`](crate::ArmBus::outside)). The data of
//! every access is the bus's own, so software that leaves out a cache operation sees memory as it is, where the part
//! would show it a stale line.
//!
//! [`Ti925tCaches`] is the TI925T's \[C:doc: SPRU671 §3 to §5, its tables 1, 2 and 10\]:
//!
//! - An instruction cache of 16 KiB and a data cache of 8 KiB, both two-way with 16-byte lines, indexed and tagged by the
//!   modified virtual address, the least recently used way replaced. The data cache needs the MMU on, the instruction
//!   cache does not. Switching one off keeps its lines.
//! - A read miss loads its line where the page is cacheable (C), else it is a single read. A write never loads a line: one
//!   that hits a line of a copy-back page (C and B) stays in it and makes it dirty, every other one goes outside.
//! - A dirty line replaced or cleaned goes outside as its four words.
//! - A write buffer of 17 words: a write to a page that is bufferable or cacheable, with the buffer on, costs nothing
//!   until the buffer is full; any other waits until it is made.
//!
//! The parts work on one interface: a read waits for the writes before it. That and the four single words of a dirty line
//! are readings \[D\]; a copy on a retail RA-2 costs a line's load and four words' writes together \[C:hw\]. The swap's
//! locked write is an ordinary one.
//!
//! - Two TLBs of 64 entries, one for fetches and one for data (`tlb.rs`): an access whose page neither names waits for
//!   the walk's one or two words, also where the cache then serves it \[D\].

mod ready;
mod tlb;

pub use ready::{NONE as NO_LINE_READY, Use, WORDS as READY_WORDS};

use alloc::boxed::Box;
use alloc::vec;

use ngfxe_emu_core::Visitor;
use ngfxe_emu_state::Visit;

use crate::cp::CpReg;
use crate::mmu::PageBits;
use crate::mmu::section::C1_M;

/// An access the caches do not serve.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Outside {
    /// A cache line's load: four words.
    Line,
    /// One read of at most a word.
    Read,
    /// One write of at most a word.
    Write,
    /// A word of a translation table, for a walk.
    Table,
}

/// What an access outside costs, in eighths of the core's cycle.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    /// Before the first word, where the memory has another row open.
    pub opens: u32,
    /// The access itself.
    pub takes: u32,
}

impl Cost {
    /// Nothing.
    pub const NONE: Self = Self { opens: 0, takes: 0 };

    /// The whole of it.
    #[must_use]
    pub const fn whole(self) -> u32 {
        self.opens + self.takes
    }
}

/// One of a part's two TLBs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Side {
    /// The fetches'.
    Code,
    /// The data accesses'.
    Data,
}

/// What a data read does.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Load {
    /// It loads its line, in the place of the dirty line whose physical address is given, if of one.
    Line(Option<u32>),
    /// It is a single read outside.
    Single,
}

/// What a data write does.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Store {
    /// It stays in its line.
    Held,
    /// It goes outside, through the write buffer or not.
    Out {
        /// Through the write buffer.
        buffered: bool,
    },
}

/// A core variant's caches and write buffer. Addresses are modified virtual ones ([`Mmu::modified`](crate::Mmu::modified)).
pub trait Caches: Clone + Default + Visit + 'static {
    /// Whether there are any: `false` (only [`NoCaches`]) lets a core leave every call out at compile time.
    const PRESENT: bool = true;
    /// A line's bytes.
    const LINE: u32 = 16;
    /// The write buffer's words.
    const BUFFER: u32 = 0;

    /// Whether the access `what` at `mva` costs nothing and moves nothing the caches hold: where it does, none of the
    /// calls below is made for it.
    #[inline(always)]
    fn ready(&self, what: Use, mva: u32) -> bool {
        let _ = (what, mva);
        false
    }

    /// The words of what is ready, each at its place ([`Use::word`]): for a copy of them beside translated code.
    fn ready_words(&self) -> &[u32] {
        &[]
    }

    /// Whether one of them changed since the last call of [`Caches::changes`].
    #[inline(always)]
    fn changed(&self) -> bool {
        false
    }

    /// Tells `f` each of them that changed since the last call, with its place.
    fn changes(&mut self, f: &mut dyn FnMut(usize, u32)) {
        let _ = f;
    }

    /// The fetch or read `what` at `mva`, made here where all it moves is which of its set's lines was used last: it
    /// costs nothing, and is ready from here on. `false`: nothing is made, and the calls below are for it.
    #[inline(always)]
    fn turned(&mut self, what: Use, mva: u32) -> bool {
        let _ = (what, mva);
        false
    }

    /// An instruction's fetch from the line of `mva`: what it asks outside, or `None` where the line is held.
    fn fetch(&mut self, mva: u32) -> Option<Outside>;

    /// Whether the data cache serves a read at `mva`.
    fn serves(&mut self, mva: u32) -> bool;

    /// A read the data cache does not serve, at `mva` in a page of `bits`, its physical address `pa`.
    fn load(&mut self, mva: u32, pa: u32, bits: PageBits) -> Load;

    /// A write at `mva` in a page of `bits`.
    fn store(&mut self, mva: u32, bits: PageBits) -> Store;

    /// Whether TLB `side` holds the translation of `mva`, or none is needed.
    fn translated(&mut self, side: Side, mva: u32) -> bool;

    /// A walk for `mva` found the entry of a page or section of `mask` and one bytes: TLB `side` takes it.
    fn walked(&mut self, side: Side, mva: u32, mask: u32);

    /// A coprocessor's register written, one the coprocessor answers to: the control register, a cache operation or a
    /// TLB's.
    /// `out` is told the physical address of each dirty line that goes outside. Whether the core waits until the write
    /// buffer is empty.
    fn written(&mut self, reg: CpReg, value: u32, out: &mut dyn FnMut(u32)) -> bool;

    /// A reset of the part.
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// No caches: every access is the core's own cycles and the fold of the memory it fetches from.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NoCaches;

impl Visit for NoCaches {
    /// Nothing.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let _ = v;
    }
}

impl Caches for NoCaches {
    const PRESENT: bool = false;

    #[inline(always)]
    fn fetch(&mut self, mva: u32) -> Option<Outside> {
        let _ = mva;
        None
    }

    #[inline(always)]
    fn serves(&mut self, mva: u32) -> bool {
        let _ = mva;
        true
    }

    #[inline(always)]
    fn load(&mut self, mva: u32, pa: u32, bits: PageBits) -> Load {
        let _ = (mva, pa, bits);
        Load::Single
    }

    #[inline(always)]
    fn store(&mut self, mva: u32, bits: PageBits) -> Store {
        let _ = (mva, bits);
        Store::Held
    }

    #[inline(always)]
    fn translated(&mut self, side: Side, mva: u32) -> bool {
        let _ = (side, mva);
        true
    }

    #[inline(always)]
    fn walked(&mut self, side: Side, mva: u32, mask: u32) {
        let _ = (side, mva, mask);
    }

    #[inline(always)]
    fn written(&mut self, reg: CpReg, value: u32, out: &mut dyn FnMut(u32)) -> bool {
        let _ = (reg, value, out);
        false
    }
}

/// The TI925T's line in bytes.
const LINE: u32 = 16;
/// The instruction cache's sets: 16 KiB, two ways.
const CODE_SETS: usize = 512;
/// The data cache's: 8 KiB, two ways.
const DATA_SETS: usize = 256;

/// A tag's low bits: the line is held.
const HELD: u32 = 1;
/// The line is dirty: the memory has not what it has.
const DIRTY: u32 = 2;

/// The control register's bits that switch the caches and the buffer: C, W and I.
const C1_C: u32 = 1 << 2;
const C1_W: u32 = 1 << 3;
const C1_I: u32 = 1 << 12;

/// A two-way cache's lines.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lines<const SETS: usize> {
    /// Each set's two tags: the line's modified virtual address and its bits, 0 for none.
    tags: Box<[[u32; 2]; SETS]>,
    /// The way each set used last.
    recent: Box<[u8; SETS]>,
}

/// An array of `N` in a box, never on the stack.
fn boxed<T: Clone, const N: usize>(x: T) -> Box<[T; N]> {
    match vec![x; N].into_boxed_slice().try_into() {
        Ok(b) => b,
        Err(_) => unreachable!("the vector has N entries"),
    }
}

impl<const SETS: usize> Default for Lines<SETS> {
    fn default() -> Self {
        Self {
            tags: boxed([0; 2]),
            recent: boxed(0),
        }
    }
}

impl<const SETS: usize> Lines<SETS> {
    /// The set of `mva`.
    #[inline(always)]
    const fn set(mva: u32) -> usize {
        (mva / LINE) as usize % SETS
    }

    /// The way that holds the line of `mva`.
    #[inline(always)]
    fn way(&self, mva: u32) -> Option<usize> {
        let want = (mva & !(LINE - 1)) | HELD;
        let [a, b] = self.tags[Self::set(mva)];
        if a & !DIRTY == want {
            Some(0)
        } else if b & !DIRTY == want {
            Some(1)
        } else {
            None
        }
    }

    /// Whether the line of `mva` is held, used now if so.
    #[inline(always)]
    fn hit(&mut self, mva: u32) -> bool {
        match self.way(mva) {
            Some(w) => {
                self.recent[Self::set(mva)] = w as u8;
                true
            }
            None => false,
        }
    }

    /// Takes the line of `mva` in the place of its set's least recently used one: its way, and that one's tag.
    fn take(&mut self, mva: u32) -> (usize, u32) {
        let set = Self::set(mva);
        let way = usize::from(self.recent[set] == 0);
        self.recent[set] = way as u8;
        let old = core::mem::replace(&mut self.tags[set][way], (mva & !(LINE - 1)) | HELD);
        (way, old)
    }

    /// Drops the line of `mva`.
    fn drop_line(&mut self, mva: u32) {
        if let Some(w) = self.way(mva) {
            self.tags[Self::set(mva)][w] = 0;
        }
    }

    /// Drops every line.
    fn drop_all(&mut self) {
        self.tags.fill([0; 2]);
    }

    fn visit(&mut self, v: &mut dyn Visitor, tags: &'static str, recent: &'static str) {
        for set in self.tags.iter_mut() {
            v.field(tags);
            v.u32s(set);
        }
        v.field(recent);
        v.bytes(&mut self.recent[..]);
        if v.ok() && v.loading() {
            for r in self.recent.iter_mut() {
                *r &= 1;
            }
        }
    }
}

/// The TI925T's caches and write buffer (the module's text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ti925tCaches {
    /// The control register, as the coprocessor's was written.
    control: u32,
    code: Lines<CODE_SETS>,
    data: Lines<DATA_SETS>,
    /// Each data line's physical address, which it goes back to.
    frames: Box<[[u32; 2]; DATA_SETS]>,
    /// The TLBs, by [`Side`].
    tlbs: [tlb::Tlb; 2],
    /// What asks for nothing.
    ready: ready::Ready,
}

impl Default for Ti925tCaches {
    fn default() -> Self {
        Self {
            control: 0,
            code: Lines::default(),
            data: Lines::default(),
            frames: boxed([0; 2]),
            tlbs: Default::default(),
            ready: ready::Ready::default(),
        }
    }
}

impl Ti925tCaches {
    /// Whether an instruction's fetch asks for its line alone: the instruction cache is on, and the MMU.
    #[must_use]
    pub const fn fetches_lines(&self) -> bool {
        self.control & (C1_I | C1_M) == C1_I | C1_M
    }

    /// Whether the data cache is on: C, with the MMU on.
    #[inline(always)]
    const fn data_on(&self) -> bool {
        self.control & (C1_C | C1_M) == C1_C | C1_M
    }

    /// Whether the write buffer is on: W, with the MMU on.
    #[inline(always)]
    const fn buffer_on(&self) -> bool {
        self.control & (C1_W | C1_M) == C1_W | C1_M
    }

    /// The line of set `set`'s way `way` goes outside where it is dirty, and is kept clean, or dropped.
    fn clean(&mut self, set: usize, way: usize, dropped: bool, out: &mut dyn FnMut(u32)) {
        let tag = &mut self.data.tags[set % DATA_SETS][way & 1];
        if *tag & DIRTY != 0 {
            *tag &= !DIRTY;
            out(self.frames[set % DATA_SETS][way & 1]);
        }
        if dropped {
            *tag = 0;
        }
        let at = set as u32 * LINE;
        self.ready.unset(Use::Store, at);
        if dropped {
            self.ready.unset(Use::Load, at);
        }
    }

    /// The set and way of an operation on one line: by its virtual address (`opc2` 1), where it is held, or by its set
    /// and way (`opc2` 2: the way in bit 31, the set in bits 11:4).
    fn named(&self, reg: CpReg, value: u32) -> Option<(usize, usize)> {
        let set = Lines::<DATA_SETS>::set(value);
        match reg.opc2 {
            1 => Some((set, self.data.way(value)?)),
            2 => Some((set, (value >> 31) as usize)),
            _ => None,
        }
    }
}

impl Ti925tCaches {
    /// The data line of `mva` is held and the last one its set used.
    fn used(&mut self, mva: u32) {
        if self.translated(Side::Data, mva) {
            self.ready.used(mva);
        } else {
            self.ready.unset(Use::Load, mva);
            self.ready.unset(Use::Store, mva);
        }
    }
}

impl Caches for Ti925tCaches {
    const BUFFER: u32 = 17;

    #[inline(always)]
    fn ready(&self, what: Use, mva: u32) -> bool {
        self.ready.is(what, mva)
    }

    fn ready_words(&self) -> &[u32] {
        self.ready.words()
    }

    #[inline(always)]
    fn changed(&self) -> bool {
        self.ready.changed()
    }

    #[inline]
    fn changes(&mut self, f: &mut dyn FnMut(usize, u32)) {
        self.ready.changes(f);
    }

    #[inline]
    fn turned(&mut self, what: Use, mva: u32) -> bool {
        match what {
            Use::Fetch => {
                let held = self.fetches_lines() && self.tlbs[Side::Code as usize].holds(mva) && self.code.hit(mva);
                if held {
                    self.ready.set(Use::Fetch, mva);
                }
                held
            }
            Use::Load => {
                let held = self.data_on() && self.tlbs[Side::Data as usize].holds(mva) && self.data.hit(mva);
                if held {
                    self.ready.used(mva);
                }
                held
            }
            // whether the line keeps a write is its page's to say
            Use::Store => false,
        }
    }

    #[inline]
    fn fetch(&mut self, mva: u32) -> Option<Outside> {
        if self.control & C1_I == 0 {
            return Some(Outside::Read);
        }
        if self.translated(Side::Code, mva) {
            self.ready.set(Use::Fetch, mva);
        } else {
            self.ready.unset(Use::Fetch, mva);
        }
        if self.code.hit(mva) {
            return None;
        }
        self.code.take(mva);
        Some(Outside::Line)
    }

    #[inline]
    fn serves(&mut self, mva: u32) -> bool {
        let held = self.data_on() && self.data.hit(mva);
        if held {
            self.used(mva);
        }
        held
    }

    fn load(&mut self, mva: u32, pa: u32, bits: PageBits) -> Load {
        if !(self.data_on() && bits.cacheable) {
            return Load::Single;
        }
        let set = Lines::<DATA_SETS>::set(mva);
        let (way, old) = self.data.take(mva);
        let frame = core::mem::replace(&mut self.frames[set][way], pa & !(LINE - 1));
        self.used(mva);
        Load::Line((old & DIRTY != 0).then_some(frame))
    }

    #[inline]
    fn store(&mut self, mva: u32, bits: PageBits) -> Store {
        let on = self.data_on();
        if on && let Some(way) = self.data.way(mva) {
            let set = Lines::<DATA_SETS>::set(mva);
            self.data.recent[set] = way as u8;
            self.used(mva);
            if bits.cacheable && bits.bufferable {
                self.data.tags[set][way] |= DIRTY;
                if self.ready.is(Use::Load, mva) {
                    self.ready.set(Use::Store, mva);
                }
                return Store::Held;
            }
            self.ready.unset(Use::Store, mva);
        }
        Store::Out {
            buffered: self.buffer_on() && (bits.bufferable || (on && bits.cacheable)),
        }
    }

    #[inline(always)]
    fn translated(&mut self, side: Side, mva: u32) -> bool {
        self.control & C1_M == 0 || self.tlbs[side as usize].holds(mva)
    }

    fn walked(&mut self, side: Side, mva: u32, mask: u32) {
        let [base, mask] = self.tlbs[side as usize].take(mva, mask);
        if mask != 0 {
            self.ready.leaves(side, base, mask);
        }
    }

    fn written(&mut self, reg: CpReg, value: u32, out: &mut dyn FnMut(u32)) -> bool {
        if reg == CpReg::p15(0, 1, 0, 0) {
            self.control = value;
            self.ready.clear_all();
            return false;
        }
        if (reg.cp, reg.opc1, reg.crn) == (15, 0, 8) {
            // an entry's going takes its whole side's
            if matches!(reg.crm, 5 | 7) {
                self.ready.clear(Use::Fetch);
            }
            if matches!(reg.crm, 6 | 7) {
                self.ready.clear(Use::Load);
                self.ready.clear(Use::Store);
            }
            let [code, data] = &mut self.tlbs;
            match (reg.crm, reg.opc2) {
                (7, 0) => {
                    code.drop_all();
                    data.drop_all();
                }
                (5, 0) => code.drop_all(),
                (6, 0) => data.drop_all(),
                (5, 1) => code.drop_entry(value),
                (6, 1) => data.drop_entry(value),
                _ => {}
            }
            return false;
        }
        if (reg.cp, reg.opc1, reg.crn) != (15, 0, 7) {
            return false;
        }
        match (reg.crm, reg.opc2) {
            // both caches, or one, invalidated: what was dirty is lost
            (7, 0) => {
                self.code.drop_all();
                self.data.drop_all();
                self.ready.clear_all();
            }
            (5, 0) => {
                self.code.drop_all();
                self.ready.clear(Use::Fetch);
            }
            (5, 1) => {
                self.code.drop_line(value);
                self.ready.unset(Use::Fetch, value);
            }
            (6, 0) => {
                self.data.drop_all();
                self.ready.clear(Use::Load);
                self.ready.clear(Use::Store);
            }
            (6, 1 | 2) => {
                if let Some((set, way)) = self.named(reg, value) {
                    self.data.tags[set][way & 1] = 0;
                    self.ready.unset(Use::Load, value);
                    self.ready.unset(Use::Store, value);
                }
            }
            // cleaned, whole or a line
            (10, 0) => {
                for set in 0..DATA_SETS {
                    self.clean(set, 0, false, out);
                    self.clean(set, 1, false, out);
                }
            }
            (10, 1 | 2) | (14, 1 | 2) => {
                if let Some((set, way)) = self.named(reg, value) {
                    self.clean(set, way, reg.crm == 14, out);
                }
            }
            (10, 4) => return true,
            _ => {}
        }
        false
    }
}

impl Visit for Ti925tCaches {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("cache.control");
        v.u32(&mut self.control);
        self.code.visit(v, "cache.code[s]", "cache.code_recent");
        self.data.visit(v, "cache.data[s]", "cache.data_recent");
        for f in self.frames.iter_mut() {
            v.field("cache.frames[s]");
            v.u32s(f);
        }
        let [code, data] = &mut self.tlbs;
        code.visit(v, "cache.code_tlb[e]", "cache.code_victim");
        data.visit(v, "cache.data_tlb[e]", "cache.data_victim");
        if v.loading() {
            self.ready.clear_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    const ON: u32 = C1_M | C1_C | C1_W | C1_I;
    const COPY_BACK: PageBits = PageBits {
        cacheable: true,
        bufferable: true,
    };
    const THROUGH: PageBits = PageBits {
        cacheable: true,
        bufferable: false,
    };
    const PLAIN: PageBits = PageBits {
        cacheable: false,
        bufferable: false,
    };

    fn on(control: u32) -> Ti925tCaches {
        let mut c = Ti925tCaches::default();
        assert!(order(&mut c, (1, 0, 0), control).0.is_empty());
        c
    }

    /// The register `p15, 0, c<crn>, c<crm>, opc2` written: the lines that went outside, and whether the core waits.
    fn order(c: &mut Ti925tCaches, (crn, crm, opc2): (u8, u8, u8), value: u32) -> (Vec<u32>, bool) {
        let mut out = Vec::new();
        let waits = c.written(CpReg::p15(0, crn, crm, opc2), value, &mut |pa| out.push(pa));
        (out, waits)
    }

    #[test]
    fn a_line_is_loaded_once_and_the_least_recently_used_way_goes() {
        let mut c = on(ON);
        assert_eq!(c.fetch(0x100), Some(Outside::Line));
        assert_eq!((c.fetch(0x10C), c.fetch(0x110)), (None, Some(Outside::Line)));
        // 8 KiB apart is one set of the instruction cache: the third line takes the place of the older of the two
        assert_eq!(c.fetch(0x2100), Some(Outside::Line));
        assert_eq!(c.fetch(0x100), None);
        assert_eq!(c.fetch(0x4100), Some(Outside::Line));
        assert_eq!((c.fetch(0x100), c.fetch(0x2100)), (None, Some(Outside::Line)));
        // the data cache's sets are 4 KiB apart
        for (va, held) in [
            (0, false),
            (0x1000, false),
            (4, true),
            (0x2000, false),
            (0, true),
            (0x1000, false),
        ] {
            assert_eq!(c.serves(va), held, "{va:#x}");
            if !held {
                assert_eq!(c.load(va, va, THROUGH), Load::Line(None));
            }
        }
    }

    #[test]
    fn a_page_s_bits_say_what_a_miss_and_a_write_do() {
        let mut c = on(ON);
        assert_eq!(c.load(0x40, 0x40, PLAIN), Load::Single);
        assert!(!c.serves(0x40), "a page that is not cacheable loads no line");
        assert_eq!(c.store(0x40, PLAIN), Store::Out { buffered: false });
        assert_eq!(c.store(0x40, THROUGH), Store::Out { buffered: true });
        assert_eq!(c.store(0x40, COPY_BACK), Store::Out { buffered: true });
        assert!(!c.serves(0x40), "a write loads no line");
        assert_eq!(c.load(0x40, 0x1040, COPY_BACK), Load::Line(None));
        assert_eq!(c.store(0x44, THROUGH), Store::Out { buffered: true });
        assert_eq!(c.store(0x48, COPY_BACK), Store::Held);
        // two more lines of the set: the dirty one goes back to where it came from
        assert_eq!(c.load(0x1040, 0x5040, COPY_BACK), Load::Line(None));
        assert_eq!(c.load(0x2040, 0x6040, COPY_BACK), Load::Line(Some(0x1040)));
    }

    #[test]
    fn the_control_register_switches_the_parts() {
        let mut c = Ti925tCaches::default();
        assert_eq!(
            c.fetch(0),
            Some(Outside::Read),
            "a reset leaves the instruction cache off"
        );
        order(&mut c, (1, 0, 0), C1_I | C1_C | C1_W);
        assert_eq!(c.fetch(0), Some(Outside::Line), "it needs no MMU");
        assert_eq!(c.load(0, 0, COPY_BACK), Load::Single, "the data cache does");
        assert_eq!(c.store(0, COPY_BACK), Store::Out { buffered: false }, "and the buffer");
        // off and on again: the lines are kept
        order(&mut c, (1, 0, 0), 0);
        assert_eq!(c.fetch(0), Some(Outside::Read));
        order(&mut c, (1, 0, 0), ON);
        assert_eq!(c.fetch(0), None);
        assert_eq!(c.store(0, COPY_BACK), Store::Out { buffered: true });
        // the data cache off: a bufferable page's writes alone take the buffer
        order(&mut c, (1, 0, 0), ON & !C1_C);
        assert_eq!(c.store(0, COPY_BACK), Store::Out { buffered: true });
        assert_eq!(c.store(0, THROUGH), Store::Out { buffered: false });
    }

    #[test]
    fn the_cache_operations_clean_and_drop() {
        let mut c = on(ON);
        let dirty = |c: &mut Ti925tCaches, va: u32| {
            if !c.serves(va) {
                c.load(va, va + 0x1_0000, COPY_BACK);
            }
            assert_eq!(c.store(va, COPY_BACK), Store::Held);
        };
        dirty(&mut c, 0x20);
        // cleaned by its address: written once, still held
        assert_eq!(order(&mut c, (7, 10, 1), 0x2C), (vec![0x1_0020], false));
        assert_eq!(order(&mut c, (7, 10, 1), 0x2C), (vec![], false));
        assert!(c.serves(0x20));
        // cleaned and dropped
        dirty(&mut c, 0x20);
        assert_eq!(order(&mut c, (7, 14, 1), 0x20), (vec![0x1_0020], false));
        assert!(!c.serves(0x20));
        // by set and way: the line taken first lies in way 1
        dirty(&mut c, 0x30);
        assert_eq!(order(&mut c, (7, 10, 2), 0x30), (vec![], false));
        assert_eq!(order(&mut c, (7, 10, 2), 0x8000_0030), (vec![0x1_0030], false));
        // the whole cache cleaned
        dirty(&mut c, 0x40);
        dirty(&mut c, 0x1040);
        assert_eq!(order(&mut c, (7, 10, 0), 0).0.len(), 2);
        assert!(c.serves(0x40) && c.serves(0x1040));
        // dropped dirty: nothing goes outside
        dirty(&mut c, 0x40);
        assert_eq!(order(&mut c, (7, 6, 1), 0x40), (vec![], false));
        assert!(!c.serves(0x40));
        c.fetch(0x80);
        assert_eq!(order(&mut c, (7, 6, 0), 0), (vec![], false));
        assert!(!c.serves(0x1040));
        assert_eq!(c.fetch(0x80), None, "the instruction cache is another");
        order(&mut c, (7, 5, 1), 0x80);
        assert_eq!(c.fetch(0x80), Some(Outside::Line));
        order(&mut c, (7, 7, 0), 0);
        assert_eq!(c.fetch(0x80), Some(Outside::Line));
        assert!(order(&mut c, (7, 10, 4), 0).1, "the drain waits");
    }

    /// An access the words call ready asks for nothing and moves nothing, whatever came before; one made is ready the
    /// next time, where its line stays; and a copy kept by the changes is the words.
    #[test]
    fn what_is_ready_asks_for_nothing() {
        let mut seed = 1u32;
        let mut any = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % n
        };
        // the bits go with the page, as an MMU's do
        let bits = |mva: u32| [COPY_BACK, COPY_BACK, THROUGH, PLAIN][(mva >> 12) as usize % 4];
        // so does its size: of five times 64 KiB one is a large page, and one is of tiny pages
        let mask = |mva: u32| [0xFFF, 0xFFFF, 0x3FF, 0xFFF, 0xFFF][(mva >> 16) as usize % 5];
        let mut c = on(ON);
        let (mut copy, mut hits, mut last) = (vec![0; READY_WORDS], [0u32; 3], 0);
        let mut turns = [0u32; 3];
        for turn in 0..200_000u32 {
            // the line met last, or one of eighty small pages, a few lines of each, some of one set
            let line = match any(2) {
                0 => last,
                _ => any(80) << 12 | any(2) << 10 | any(6) << 4,
            };
            last = line;
            let mva = line | any(4) << 2;
            let what = [Use::Fetch, Use::Load, Use::Store][any(3) as usize];
            let ready = c.ready(what, mva);
            let before = ready.then(|| c.clone());
            let mut short = c.clone();
            let turned = short.turned(what, mva);
            assert!(turned || short == c, "{turn}: {what:?} at {mva:#x}");
            let side = if what == Use::Fetch { Side::Code } else { Side::Data };
            if !c.translated(side, mva) {
                c.walked(side, mva, mask(mva));
            }
            let held = match what {
                Use::Fetch => c.fetch(mva).is_none(),
                Use::Load => c.serves(mva) || c.load(mva, mva, bits(mva)) == Load::Single,
                Use::Store => c.store(mva, bits(mva)) == Store::Held,
            };
            if turned {
                assert!(held && short == c, "{turn}: {what:?} at {mva:#x}");
                assert_eq!(short.ready_words(), c.ready_words(), "{turn}: {what:?} at {mva:#x}");
                turns[what as usize] += u32::from(!ready);
            }
            if let Some(b) = before {
                assert!(held && b == c, "{turn}: {what:?} at {mva:#x}");
                hits[what as usize] += 1;
            } else {
                let stays = match what {
                    Use::Fetch => true,
                    Use::Load => bits(mva).cacheable,
                    Use::Store => held,
                };
                assert_eq!(c.ready(what, mva), stays, "{turn}: {what:?} at {mva:#x}");
            }
            if any(64) == 0 {
                let ops = [
                    (1, 0, 0),
                    (7, 5, 1),
                    (7, 6, 1),
                    (7, 6, 2),
                    (7, 10, 1),
                    (7, 10, 2),
                    (7, 14, 1),
                    (8, 5, 1),
                    (8, 6, 1),
                    (8, 7, 0),
                    (7, 10, 0),
                ];
                let op = ops[any(ops.len() as u32) as usize];
                let value = if op.0 == 1 { ON } else { mva | any(2) << 31 };
                order(&mut c, op, value);
            }
            if any(16) == 0 {
                c.changes(&mut |at, w| copy[at] = w);
                assert_eq!(copy[what.word(mva)] == mva / LINE, c.ready(what, mva));
                assert!(copy[..] == *c.ready_words(), "{turn}: the copy");
            }
        }
        assert!(hits.iter().all(|h| *h > 1000), "{hits:?}");
        assert!(turns[..2].iter().all(|t| *t > 500) && turns[2] == 0, "{turns:?}");
    }
}
