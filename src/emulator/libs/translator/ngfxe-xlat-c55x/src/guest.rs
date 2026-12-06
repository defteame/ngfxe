// SPDX-License-Identifier: MPL-2.0

//! **The C55x guest**: the Lead3's side of the engine's guest ABI ([`Guest`]), over its field table ([`field`]) and
//! frame part ([`frame`](crate::frame)), with the helpers its blocks call out of line: the bus's ports ([`Ports`],
//! [`NoPorts`]), a fetch's fill through the cache ([`fill`]), the machine's step crossed in a run ([`cross`],
//! [`cross_past`]).

use core::marker::PhantomData;
use core::mem::offset_of;

use ngfxe_cpu_c55x::regs::Regs;

use ngfxe_xlat::exec::{Access, HeldLink};
use ngfxe_xlat::guest::{Guest, Table, Tag};
use ngfxe_xlat::mem::Mem;

use crate::field::{self, C55xFields, Field, FieldInfo};
use crate::frame::{CACHE_BLOCKS, Cells, Frame, Geometry, Part, Ram64K};
use crate::wire;

/// The engine's [`ngfxe_xlat::exec::Ctx`] for this guest.
pub type Ctx<'a, R = Ram64K> = ngfxe_xlat::exec::Ctx<'a, C55x<R>>;

/// The engine's [`ngfxe_xlat::exec::Made`] for this guest.
pub type Made = ngfxe_xlat::exec::Made<crate::front::Block>;

/// The engine's [`ngfxe_xlat::exec::Job`] for this guest.
pub type Job = ngfxe_xlat::exec::Job<crate::front::Block>;

/// The C55x guest, over an internal RAM of geometry `R`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct C55x<R = Ram64K>(PhantomData<R>);

impl<R: Geometry> Guest for C55x<R> {
    const TAG: Tag = R::TAG;

    type Regs = Regs;
    type Part = Part<R>;
    type Ports<'a> = dyn Ports + 'a;
    type Block = crate::front::Block;
    type Copied = wire::Copied;

    const FIELDS: &'static [FieldInfo] = &field::FIELDS;
    const PC: Field = Field::PC;
    const BUDGET: Field = Field::BUDGET;
    const COUNTERS: [Field; ngfxe_xlat::frame::NCTR] = Field::COUNTERS;
    const AGES: &'static [Field] = &[Field::BRC_AGE0, Field::BRC_AGE1, Field::MPNMC_AGE];
    const MEM: Mem = R::MEM;
    const ATTR: Table = Table {
        offset: offset_of!(Part<R>, attr),
        len: R::GRANULES,
    };
    const MIRROR: Table = Table {
        offset: offset_of!(Part<R>, cline),
        len: CACHE_BLOCKS,
    };

    #[inline]
    fn get(r: &Regs, fr: &Frame<R>, f: Field) -> i64 {
        field::get(r, fr, f)
    }

    #[inline]
    fn set(r: &mut Regs, fr: &mut Frame<R>, f: Field, v: i64) {
        field::set(r, fr, f, v);
    }

    #[inline]
    fn attr(fr: &Frame<R>, i: usize) -> u8 {
        fr.guest.attr.cells()[i]
    }

    #[inline]
    fn fetched(fr: &Frame<R>, block: u8, tag: u16, lines: u8) -> bool {
        let i = usize::from(block);
        fr.guest.ctag.get(i) == Some(&tag) && fr.guest.cvalid.get(i).is_some_and(|v| v & lines == lines)
    }

    /// The port's word (16 bits).
    #[inline]
    fn port_read(p: &mut (dyn Ports + '_), port: i64, at: u32) -> (i64, Access) {
        let (v, a) = p.read(port as u16, at);
        (i64::from(v), a)
    }

    #[inline]
    fn port_write(p: &mut (dyn Ports + '_), port: i64, value: i64, at: u32) -> Access {
        p.write(port as u16, value as u16, at)
    }

    /// Another page's data word: the address's 23 bits.
    #[inline]
    fn far_read(p: &mut (dyn Ports + '_), word: i64, at: u32) -> (i64, Access) {
        let (v, a) = p.data_read(word as u32 & 0x7F_FFFF, at);
        (i64::from(v), a)
    }

    #[inline]
    fn fill(fr: &mut Frame<R>, p: &mut (dyn Ports + '_), lo: u32, hi: u32, frozen: bool) -> i64 {
        fill(fr, p, lo, hi, frozen)
    }

    #[inline]
    fn cross_past(fr: &mut Frame<R>, p: &mut (dyn Ports + '_), now: u64, cycles: bool) -> i64 {
        cross_past(fr, p, now, cycles)
    }

    #[inline]
    fn may_cross(fr: &Frame<R>) -> bool {
        fr.guest.cross.limit != 0
    }

    #[inline]
    fn cross(fr: &mut Frame<R>, p: &mut (dyn Ports + '_), l: &HeldLink, unit: u8) -> bool {
        cross(fr, p, l, unit)
    }
}

/// The I/O space a block reaches through its executor (the bus's ports); `at` is the instruction's address. A refused
/// access must change nothing, the bus's counts included: the interpreter makes it again.
pub trait Ports {
    /// The word at `port` (0 when refused) and what the access did.
    fn read(&mut self, port: u16, at: u32) -> (u16, Access);
    /// Writes `value` to `port`: what the access did.
    fn write(&mut self, port: u16, value: u16, at: u32) -> Access;
    /// The master ticks the accesses since the last call kept the core waiting (`C55xBus::take_wait`); 0 by default.
    fn take_wait(&mut self) -> u64 {
        0
    }
    /// The data word at `word` outside the internal RAM, as the bus serves the core's read; refused by default.
    fn data_read(&mut self, word: u32, at: u32) -> (u16, Access) {
        let _ = (word, at);
        (0, Access::Refused)
    }
    /// The instruction cache's burst configuration (`C55xBus::cache_burst`); 0 by default.
    fn cache_burst(&mut self) -> u8 {
        0
    }
    /// A cache fill ([`Guest::fill`]): the master ticks a fill of `bytes` at `addr` keeps the core waiting
    /// (`C55xBus::fill_wait`), or `None`, with nothing done, where the fill would report something at the bus (the
    /// interpreter's fill then reports it). `None` by default.
    fn fill(&mut self, addr: u32, bytes: u32) -> Option<u64> {
        let _ = (addr, bytes);
        None
    }
    /// Whether the bus wants the core back after the step (`yield_after_step`; [`Guest::cross`]). True by default.
    fn yield_after_step(&mut self) -> bool {
        true
    }
    /// Crosses to the machine's step holding local time `local`, when it may, and returns its end (`cross_step`);
    /// `None` by default.
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        let _ = local;
        None
    }
}

/// Crosses the machine's step in an executor's run ([`crate::frame::Cross`]), as the dispatcher does between runs: at
/// a chain point whose link `l` leads into a block that reaches the I/O space past the step's edge, when the bus does
/// not want the core back, the local time is before the run's limit and the bus crosses. The frame's edge becomes the
/// new step's end (or the limit). Returns whether it crossed. Budget in cycles only (`unit`); out of the hot path.
#[cold]
#[inline(never)]
fn cross<R: Geometry>(frame: &mut Frame<R>, ports: &mut dyn Ports, l: &HeldLink, unit: u8) -> bool {
    let c = &frame.guest.cross;
    if c.limit == 0 || l.edge_need == 0 || usize::from(unit) != ngfxe_xlat::frame::CYCLES {
        return false;
    }
    // the cycles run to the chain point (the counter includes the entry's own part)
    let ran = frame
        .head
        .counter(ngfxe_xlat::frame::CYCLES)
        .wrapping_add(u64::from(l.edge_need) - 1)
        .wrapping_sub(c.base);
    let mut clock = ngfxe_cpu_c55x::Clock {
        num: frame.guest.clock.0,
        den: frame.guest.clock.1,
        local: c.local,
        frac: c.frac,
    };
    clock.advance(ran);
    let limit = c.limit;
    if ports.yield_after_step() || clock.local >= limit {
        return false;
    }
    let Some(e) = ports.cross_step(clock.local) else {
        return false;
    };
    let base = frame.guest.cross.base;
    frame.head.edge = base.wrapping_add(ran).wrapping_add(clock.cycles_until(e.min(limit)));
    frame.guest.cross.crossed += 1;
    true
}

/// Crosses the machine's step inside a block ([`Guest::cross_past`], for [`ngfxe_xlat::exec::cross_in`] at an
/// [`ngfxe_xlat::ir::Inst::Cross`] whose budget counter `now` is at or past the edge), as [`cross`] does at a link.
/// Returns 1 when the bundle then starts before the new edge; else 0 with nothing done (the block leaves there).
#[cold]
#[inline(never)]
fn cross_past<R: Geometry>(frame: &mut Frame<R>, ports: &mut dyn Ports, now: u64, cycles: bool) -> i64 {
    let c = &frame.guest.cross;
    if c.limit == 0 || !cycles {
        return 0;
    }
    let ran = now.wrapping_sub(c.base);
    let mut clock = ngfxe_cpu_c55x::Clock {
        num: frame.guest.clock.0,
        den: frame.guest.clock.1,
        local: c.local,
        frac: c.frac,
    };
    clock.advance(ran);
    let limit = c.limit;
    if ports.yield_after_step() || clock.local >= limit {
        return 0;
    }
    let Some(e) = ports.cross_step(clock.local) else {
        return 0;
    };
    let base = frame.guest.cross.base;
    frame.head.edge = base.wrapping_add(ran).wrapping_add(clock.cycles_until(e.min(limit)));
    frame.guest.cross.crossed += 1;
    i64::from(now < frame.head.edge)
}

/// A bundle's fetch through the instruction cache ([`ngfxe_xlat::ir::Inst::Fill`]): program bytes `[lo, hi)` by the
/// cache's own rule (`ngfxe_cpu_c55x::xlat::fetch_lines`) over the frame's mirror, each miss filled through `ports` and
/// kept unless `frozen` (CAFRZ). Returns the cycles it adds to its bundle (the fills' ticks rounded as the core rounds
/// a bundle's waits, plus `MISS_RETURN_CYCLES` per miss), or −1 where the ports refused a fill (nothing changed).
fn fill<R: Geometry>(frame: &mut Frame<R>, ports: &mut dyn Ports, lo: u32, hi: u32, frozen: bool) -> i64 {
    let frame = &mut frame.guest;
    use ngfxe_cpu_c55x::xlat::{BLOCKS, FillMemory, MISS_RETURN_CYCLES, fetch_lines};
    struct Mem<'a, 'b>(&'a mut (dyn Ports + 'b));
    impl FillMemory for Mem<'_, '_> {
        fn burst(&mut self) -> u8 {
            self.0.cache_burst()
        }
        fn fill(&mut self, addr: u32, bytes: u32) -> Option<u64> {
            self.0.fill(addr, bytes)
        }
    }
    if hi <= lo {
        return 0;
    }
    // the mirror's blocks the fetch may change (a few), kept to put back if a fill is refused
    let (first, last) = (lo >> 4, (hi - 1) >> 4);
    let n = (last - first + 1) as usize;
    let mut saved = [(0usize, 0u16, 0u8); 4];
    if n > saved.len() {
        return -1;
    }
    for (k, s) in saved.iter_mut().take(n).enumerate() {
        let i = (first as usize + k) % BLOCKS;
        *s = (i, frame.ctag[i], frame.cvalid[i]);
    }
    let got = fetch_lines(&mut frame.ctag, &mut frame.cvalid, &mut Mem(ports), lo, hi, frozen);
    let Some(f) = got else {
        for &(i, t, v) in saved.iter().take(n) {
            frame.ctag[i] = t;
            frame.cvalid[i] = v;
        }
        return -1;
    };
    // the mirror's words of the blocks the fetch took (`Part::cline`)
    for &(i, _, _) in saved.iter().take(n) {
        frame.line_word(i);
    }
    if f.kept != 0 {
        for &(i, _, _) in saved.iter().take(n) {
            frame.filled_blocks[i / 64] |= 1 << (i % 64);
        }
    }
    let s = &mut frame.fills;
    s.hits += f.hits;
    s.misses += f.misses;
    s.filled += f.filled;
    s.ticks += f.ticks;
    s.kept += f.kept;
    let clock = ngfxe_cpu_c55x::Clock {
        num: frame.clock.0,
        den: frame.clock.1,
        local: 0,
        frac: 0,
    };
    (clock.cycles_of(f.ticks) + f.misses * MISS_RETURN_CYCLES) as i64
}

/// No ports: every access refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPorts;

impl Ports for NoPorts {
    fn read(&mut self, _: u16, _: u32) -> (u16, Access) {
        (0, Access::Refused)
    }
    fn write(&mut self, _: u16, _: u16, _: u32) -> Access {
        Access::Refused
    }
}

/// The origin an access at instruction address `at` carries (`lr` and `mode` zero).
#[must_use]
pub fn origin(at: u32) -> ngfxe_emu_core::Origin {
    ngfxe_emu_core::Origin {
        pc: at,
        ..ngfxe_emu_core::Origin::default()
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_xlat::exec::cross_in;

    use crate::C55x;
    use crate::frame::Frame;

    /// The ports of [`cross_the_step_as_the_dispatcher_would`], recording the local times asked.
    struct Steps {
        yields: bool,
        end: Option<u64>,
        asked: Vec<u64>,
    }

    impl super::Ports for Steps {
        fn read(&mut self, _: u16, _: u32) -> (u16, ngfxe_xlat::exec::Access) {
            (0, ngfxe_xlat::exec::Access::Refused)
        }
        fn write(&mut self, _: u16, _: u16, _: u32) -> ngfxe_xlat::exec::Access {
            ngfxe_xlat::exec::Access::Refused
        }
        fn yield_after_step(&mut self) -> bool {
            self.yields
        }
        fn cross_step(&mut self, local: u64) -> Option<u64> {
            self.asked.push(local);
            self.end
        }
    }

    /// [`super::cross`] asks the bus at the local time the run has made (start clock plus the counter less its base
    /// plus the exit's part, with the remainder) and moves the edge to the new step's end, or the nearer limit; it
    /// asks nothing when the bus wants the core back, at or past the limit, or with no limit.
    #[test]
    fn cross_the_step_as_the_dispatcher_would() {
        let mut f = Frame::<crate::frame::Ram64K>::new();
        // 7/3 master ticks a cycle, a remainder of 2/3 at the run's start
        f.guest.clock = (7, 3);
        f.guest.cross = crate::frame::Cross {
            limit: 10_000,
            local: 1_000,
            frac: 2,
            base: 5,
            crossed: 0,
        };
        f.head.counters[ngfxe_xlat::frame::CYCLES] = 5 + 100;
        f.head.edge = 5 + 90;
        let l = ngfxe_xlat::exec::HeldLink {
            edge_need: 4,
            ..ngfxe_xlat::exec::HeldLink::default()
        };
        // the run's cycles to the chain point: 100 + 3 (the exit's part); the local time 1000 + (103 * 7 + 2) / 3
        let mut p = Steps {
            yields: false,
            end: Some(1_300),
            asked: Vec::new(),
        };
        assert!(super::cross(&mut f, &mut p, &l, ngfxe_xlat::frame::CYCLES as u8));
        let mut c = ngfxe_cpu_c55x::Clock {
            num: 7,
            den: 3,
            local: 1_000,
            frac: 2,
        };
        c.advance(103);
        assert_eq!(p.asked, vec![c.local]);
        assert_eq!(f.head.edge, 5 + 103 + c.cycles_until(1_300));
        assert_eq!(f.guest.cross.crossed, 1);
        // the limit nearer than the step's end
        f.head.edge = 5 + 90;
        p.end = Some(1_000_000);
        assert!(super::cross(&mut f, &mut p, &l, ngfxe_xlat::frame::CYCLES as u8));
        assert_eq!(f.head.edge, 5 + 103 + c.cycles_until(10_000));
        // the bus wants the core back; the limit passed; no limit; a budget in bundles: nothing asked
        p.asked.clear();
        p.yields = true;
        assert!(!super::cross(&mut f, &mut p, &l, ngfxe_xlat::frame::CYCLES as u8));
        p.yields = false;
        f.guest.cross.limit = c.local;
        assert!(!super::cross(&mut f, &mut p, &l, ngfxe_xlat::frame::CYCLES as u8));
        f.guest.cross.limit = 0;
        assert!(!super::cross(&mut f, &mut p, &l, ngfxe_xlat::frame::CYCLES as u8));
        f.guest.cross.limit = 10_000;
        assert!(!super::cross(&mut f, &mut p, &l, ngfxe_xlat::frame::STEPS as u8));
        assert!(p.asked.is_empty());
        // the bus refusing to cross (the step not pure): nothing changed
        p.end = None;
        f.head.edge = 5 + 90;
        assert!(!super::cross(&mut f, &mut p, &l, ngfxe_xlat::frame::CYCLES as u8));
        assert_eq!((f.head.edge, f.guest.cross.crossed), (5 + 90, 2));
    }

    /// `cross_in` over [`super::cross_past`]: 1 below the edge with nothing asked; past it, the bus is asked and the
    /// edge moves, 1 when the bundle then starts before it; 0 with nothing changed when the bus wants the core back,
    /// at the limit, with no limit, with a budget in bundles, or when the bus refuses.
    #[test]
    fn cross_inside_a_block_as_the_dispatcher_would() {
        let mut f = Frame::<crate::frame::Ram64K>::new();
        f.guest.clock = (7, 3);
        f.guest.cross = crate::frame::Cross {
            limit: 10_000,
            local: 1_000,
            frac: 2,
            base: 5,
            crossed: 0,
        };
        f.head.edge = 5 + 90;
        let mut p = Steps {
            yields: false,
            end: Some(1_300),
            asked: Vec::new(),
        };
        // before the edge: on, nothing asked
        assert_eq!(cross_in::<C55x>(&mut f, &mut p, 5 + 89, true), 1);
        assert!(p.asked.is_empty());
        // at it: the step crossed at the run's 90th cycle
        assert_eq!(cross_in::<C55x>(&mut f, &mut p, 5 + 90, true), 1);
        let mut c = ngfxe_cpu_c55x::Clock {
            num: 7,
            den: 3,
            local: 1_000,
            frac: 2,
        };
        c.advance(90);
        assert_eq!(p.asked, vec![c.local]);
        assert_eq!(f.head.edge, 5 + 90 + c.cycles_until(1_300));
        assert_eq!(f.guest.cross.crossed, 1);
        // the bus wants the core back; the limit reached; no limit; a budget in bundles; the bus refusing: 0, the edge
        // as it was
        let edge = f.head.edge;
        let past = edge + 1;
        p.asked.clear();
        p.yields = true;
        assert_eq!(cross_in::<C55x>(&mut f, &mut p, past, true), 0);
        p.yields = false;
        let lim = f.guest.cross.limit;
        f.guest.cross.limit = 1_000;
        assert_eq!(cross_in::<C55x>(&mut f, &mut p, past, true), 0);
        f.guest.cross.limit = 0;
        assert_eq!(cross_in::<C55x>(&mut f, &mut p, past, true), 0);
        f.guest.cross.limit = lim;
        assert_eq!(cross_in::<C55x>(&mut f, &mut p, past, false), 0);
        assert!(p.asked.is_empty());
        p.end = None;
        assert_eq!(cross_in::<C55x>(&mut f, &mut p, past, true), 0);
        assert_eq!((f.head.edge, f.guest.cross.crossed), (edge, 1));
    }
}
