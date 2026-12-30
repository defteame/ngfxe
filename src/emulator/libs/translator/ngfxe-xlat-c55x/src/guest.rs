// SPDX-License-Identifier: MPL-2.0

//! **The C55x guest**: the Lead3's side of the engine's guest ABI ([`Guest`]), over its field table ([`field`]) and
//! frame part ([`frame`](crate::frame)), with the helpers its blocks call out of line: the bus's ports ([`Ports`],
//! [`NoPorts`]), a fetch's fill through the cache ([`fill`]), the machine's step crossed in a run ([`cross`],
//! [`cross_past`]) and, with the feature `copr`, TI's hardware extensions' operation on the bus's coprocessor (`copr`,
//! its operation word `copr_op`).

use core::marker::PhantomData;
use core::mem::offset_of;

use ngfxe_cpu_c55x::regs::Regs;

use ngfxe_xlat::exec::{Access, Compare, HeldLink, KeyCheck};
use ngfxe_xlat::guest::{Guest, Table, Tag};
use ngfxe_xlat::mem::Mem;

use crate::field::{self, C55xFields, Field, FieldInfo};
use crate::frame::{CACHE_BLOCKS, Cells, Frame, Geometry, Part, Ram64K};
use crate::wire;
use crate::words;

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

    const FIELDS: &'static [FieldInfo] = &field::fields(offset_of!(Frame<R>, guest.wextra));
    /// An accumulator has 40 bits.
    fn bits(f: Field) -> u8 {
        if Field::AC.contains(&f) {
            40
        } else {
            Self::FIELDS.get(f.index()).map_or(64, |i| i.w.bits())
        }
    }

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
    #[cfg(feature = "copr")]
    const COPR: Table = Table {
        offset: offset_of!(Part<R>, copr),
        len: 1,
    };

    /// The frame's write extra is read here, where the geometry that places it is known ([`field::fields`]).
    #[inline]
    fn get(r: &Regs, fr: &Frame<R>, f: Field) -> i64 {
        if f == Field::WEXTRA {
            return fr.guest.wextra as i64;
        }
        if f == Field::FETCH_CYCLES {
            return fr.guest.fetch_cycles as i64;
        }
        field::get(r, fr, f)
    }

    #[inline]
    fn set(r: &mut Regs, fr: &mut Frame<R>, f: Field, v: i64) {
        field::set(r, fr, f, v);
    }

    #[inline]
    fn state_check(c: &KeyCheck) -> Option<(u8, Compare)> {
        words::check(c)
    }

    #[inline(always)]
    fn state_word(r: &Regs, fr: &Frame<R>, k: u8, mask: u64, instr: &u64) -> u64 {
        words::word(r, &fr.head, k, mask, instr)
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

    /// Another page's long word: its most significant word at the address's 23 bits, its least at bit 0 flipped.
    #[inline]
    fn far_read2(p: &mut (dyn Ports + '_), word: i64, at: u32) -> (i64, Access) {
        let (v, a) = p.data_read2(word as u32 & 0x7F_FFFF, at);
        (i64::from(v), a)
    }

    #[inline]
    fn fill(fr: &mut Frame<R>, p: &mut (dyn Ports + '_), lo: u32, hi: u32, frozen: bool) -> i64 {
        fill(fr, p, lo, hi, frozen)
    }

    #[inline]
    fn waits(fr: &mut Frame<R>, p: &mut (dyn Ports + '_)) -> i64 {
        waits(fr, p)
    }

    /// Another page's word written where neither its bytes nor the 64 before them meet the core's decoded code (the
    /// frame's slots of it, `Part::far_code_near`), then by the ports' plain store.
    #[inline]
    fn far_write(fr: &mut Frame<R>, p: &mut (dyn Ports + '_), word: i64, value: i64, at: u32) -> Access {
        let w = word as u32 & 0x7F_FFFF;
        let long = at & LONG_WORD != 0;
        let pc = at & !(READ_BESIDE | LONG_WORD);
        let done = if fr.guest.far_code_near(w) || (long && fr.guest.far_code_near(w ^ 1)) {
            Access::Refused
        } else if long {
            p.data_write2(w, value as u32, pc)
        } else {
            p.data_write(w, value as u16, pc)
        };
        if at & READ_BESIDE != 0 && done == Access::Refused {
            p.take_back();
        }
        done
    }

    #[inline]
    fn cross_past(fr: &mut Frame<R>, p: &mut (dyn Ports + '_), now: u64, cycles: bool) -> i64 {
        cross_past(fr, p, now, cycles)
    }

    #[cfg(feature = "copr")]
    #[inline]
    fn copr(fr: &mut Frame<R>, p: &mut (dyn Ports + '_), op: u32, a: i64, b: i64, c: i64) -> (i64, i64, Access) {
        copr(fr, p, op, a, b, c)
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

/// In a write's `at`: its bundle read another page's word just before. A port's write is given it ([`Ports::write`]); a
/// far word's is not, the guest takes the read back itself ([`Ports::take_back`]). An instruction's address has 24 bits.
pub const READ_BESIDE: u32 = 1 << 31;

/// In a far write's `at` ([`Guest::far_write`]): a long word's, its value's high half for the word at the address and its
/// low for the one at bit 0 flipped ([`Ports::data_write2`]).
pub const LONG_WORD: u32 = 1 << 30;

/// The I/O space a block reaches through its executor (the bus's ports); `at` is the instruction's address. A refused
/// access must change nothing, the bus's counts included: the interpreter makes it again.
pub trait Ports {
    /// The word at `port` (0 when refused) and what the access did.
    fn read(&mut self, port: u16, at: u32) -> (u16, Access);
    /// Writes `value` to `port`: what the access did. With [`READ_BESIDE`] in `at`, its bundle read another page's word
    /// just before; refused, the write takes that read back too ([`crate::front::BusRules::PORT_BESIDE_READ`]).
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
    /// The long word at `word` outside the internal RAM, as the bus serves the core's two reads (`Exec::read32`): its
    /// most significant word at `word` read first, its least at `word ^ 1`, the first in the high half. Refused with
    /// nothing read where either read would be refused, stall or fault; refused by default.
    fn data_read2(&mut self, word: u32, at: u32) -> (u32, Access) {
        let _ = (word, at);
        (0, Access::Refused)
    }
    /// Writes `value` to the data word at `word` outside the internal RAM, as the bus serves the core's write, where
    /// the write is a plain store (no event, no stall, nobody else reading it); refused with nothing written otherwise,
    /// and by default.
    fn data_write(&mut self, word: u32, value: u16, at: u32) -> Access {
        let _ = (word, value, at);
        Access::Refused
    }
    /// Writes the long word at `word` outside the internal RAM, as the bus serves the core's two writes
    /// (`Exec::write32`): `value`'s high half at `word` first, its low at `word ^ 1`. Refused with nothing written where
    /// either would be ([`Ports::data_write`]), and by default.
    fn data_write2(&mut self, word: u32, value: u32, at: u32) -> Access {
        let _ = (word, value, at);
        Access::Refused
    }
    /// The last data read taken back, its count and its wait, as if it had not been made: a far word's write refused
    /// beside it ([`crate::front::BusRules::WORD_BESIDE_READ`]), the interpreter making the bundle again. A bus under
    /// that rule has it; nothing by default.
    fn take_back(&mut self) {}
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
    /// TI's hardware extensions (`copr()`): the bus's coprocessor runs `op` and gives back the accumulators it writes
    /// (`C55xBus::copr`, the interpreter's own call). `None` (the default): the bus carries none, and the block leaves
    /// at the bundle with nothing done, where the interpreter stops.
    #[cfg(feature = "copr")]
    fn copr(&mut self, op: &ngfxe_cpu_c55x::copr::CoprOp) -> Option<ngfxe_cpu_c55x::copr::CoprResult> {
        let _ = op;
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

/// A waited bundle's waits taken in its block ([`ngfxe_xlat::ir::Inst::Waits`]), as the dispatcher takes a run's last
/// bundle's: −1 with nothing taken where the bus wants the core back (the block leaves; the dispatcher asks the bus
/// after the run); else the master ticks the accesses waited since the last take (`Ports::take_wait`, which holds
/// every access's: the bus's own count is drained into it at each access), as whole cycles at the core's clock
/// (`Clock::cycles_of`: the rate alone, the run's clock).
fn waits<R: Geometry>(frame: &mut Frame<R>, ports: &mut dyn Ports) -> i64 {
    if ports.yield_after_step() {
        return -1;
    }
    let w = ports.take_wait();
    let clock = ngfxe_cpu_c55x::Clock {
        num: frame.guest.clock.0,
        den: frame.guest.clock.1,
        local: 0,
        frac: 0,
    };
    i64::try_from(clock.cycles_of(w)).unwrap_or(i64::MAX)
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

/// The operation word of a `copr()` bundle (`Inst::Copr`'s constant, [`copr`]'s): the code in bits 7-0, the data flow
/// in bits 10-8 (0 an arrangement outside the data flows, then `Xy`, `Dual`, `Acc`, `Long`), and in bit 11 whether
/// ACx and ACy are one accumulator.
#[cfg(feature = "copr")]
#[must_use]
pub(crate) const fn copr_op(code: u8, shape: Option<ngfxe_cpu_c55x::copr::Shape>, same: bool) -> u32 {
    use ngfxe_cpu_c55x::copr::Shape;
    let flow = match shape {
        None => 0,
        Some(Shape::Xy) => 1,
        Some(Shape::Dual) => 2,
        Some(Shape::Acc) => 3,
        Some(Shape::Long) => 4,
    };
    code as u32 | flow << 8 | (same as u32) << 11
}

/// TI's hardware extensions' operation from a block (`Inst::Copr`, the operation word [`copr_op`]): ACx in `a`, ACy
/// in `b`, the words read in `c` (16 bits each from bit 0), handed to the bus's coprocessor as the interpreter hands
/// them (`ngfxe_cpu_c55x::copr`; an arrangement outside the data flows with nothing in them). Returns ACx's and ACy's
/// final values, each the old one where the coprocessor writes none (one accumulator for both: as the interpreter's
/// two writes leave it), the second left in the frame too (`Part::copr`); refused with nothing done where the bus
/// carries no coprocessor.
#[cfg(feature = "copr")]
fn copr<R: Geometry>(
    frame: &mut Frame<R>,
    ports: &mut dyn Ports,
    op: u32,
    a: i64,
    b: i64,
    c: i64,
) -> (i64, i64, Access) {
    use ngfxe_cpu_c55x::copr::{CoprOp, Shape};
    use ngfxe_cpu_c55x::regs::AC_MASK;
    let shape = match op >> 8 & 7 {
        1 => Some(Shape::Xy),
        2 => Some(Shape::Dual),
        3 => Some(Shape::Acc),
        4 => Some(Shape::Long),
        _ => None,
    };
    let (acx, acy) = (a as u64 & AC_MASK, b as u64 & AC_MASK);
    let o = CoprOp {
        code: op as u8,
        shape,
        acx,
        acy,
        mem: [c as u16, (c >> 16) as u16, (c >> 32) as u16],
    };
    let Some(r) = ports.copr(&o) else {
        return (0, 0, Access::Refused);
    };
    let x = r.acx.map_or(acx, |v| v & AC_MASK);
    let y = r.acy.map_or(if op >> 11 & 1 != 0 { x } else { acy }, |v| v & AC_MASK);
    frame.guest.copr = y;
    (x as i64, y as i64, Access::Done)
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

    /// **A long far read's value whole** (`Inst::FarRead2`, `Ports::data_read2`), read straight from the
    /// instruction's result after the clean-up the builder runs (its width rules: the result two units wide, so the
    /// low half's mask stays) on each executor: the high half, not zero, and the low half under its mask.
    #[test]
    fn a_long_far_read_keeps_both_halves_through_the_clean_up_and_the_executors() {
        use ngfxe_xlat::exec::{Access, Ctx, Executor, Safe};
        use ngfxe_xlat::guest::Guest as _;
        use ngfxe_xlat::ir::{Bin, Func, Inst, Val};
        use ngfxe_xlat_native::{Native, NativeOptions};

        use crate::field::C55xFields as _;
        use ngfxe_xlat::field::Field;

        /// Ports whose long word at one address is two units with a high half.
        struct Long;
        impl super::Ports for Long {
            fn read(&mut self, _: u16, _: u32) -> (u16, Access) {
                (0, Access::Refused)
            }
            fn write(&mut self, _: u16, _: u16, _: u32) -> Access {
                Access::Refused
            }
            fn data_read2(&mut self, word: u32, _: u32) -> (u32, Access) {
                assert_eq!(word, 0x41_0201, "the first word's address");
                (0xABCD_1234, Access::Done)
            }
        }
        let (mut pro, mut epi) = (Vec::new(), Vec::new());
        let mut body = vec![
            Inst::FarRead2 {
                dst: 0,
                ok: 1,
                word: Val::C(0x41_0201),
                at: 0,
            },
            Inst::Bin(2, Bin::And, Val::V(0), Val::C(0xFFFF)),
            Inst::Bin(3, Bin::ShrU, Val::V(0), Val::C(16)),
            Inst::Store(Field::AC0, Val::V(2)),
            Inst::Store(Field::AC1, Val::V(3)),
            Inst::Store(Field::AC2, Val::V(0)),
            Inst::Exit(0),
        ];
        let _ = ngfxe_xlat::opt::clean(
            &mut pro,
            &mut body,
            &mut epi,
            4,
            &[],
            ngfxe_xlat::opt::Tidy {
                widths: true,
                ..ngfxe_xlat::opt::Tidy::default()
            },
            <C55x>::FIELDS,
        );
        let f = Func {
            nvars: 4,
            prologue: pro,
            body,
            epilogue: epi,
            ..Func::default()
        };
        /// The three accumulators after `f` on `exec`.
        fn halves<E: Executor<C55x>>(exec: &mut E, f: &Func) -> [i64; 3] {
            let (mut r, mut fr) = (ngfxe_cpu_c55x::Regs::zero(), Frame::<crate::frame::Ram64K>::new());
            let mut mem = vec![0u8; <C55x>::MEM.bytes()];
            let mut ports = Long;
            let code = exec.compile(f);
            let mut ctx = Ctx::<C55x> {
                regs: &mut r,
                mem: &mut mem,
                frame: &mut fr,
                ports: &mut ports,
                writes: None,
                lookup: None,
            };
            assert_eq!(exec.run(&code, &mut ctx), 0, "the block's exit");
            [Field::AC0, Field::AC1, Field::AC2].map(|x| <C55x>::get(&r, &fr, x))
        }
        let want = [0x1234, 0xABCD, 0xABCD_1234];
        assert_eq!(
            halves(&mut Safe::new(), &f),
            want,
            "the safe executor: the low half, the high half, the whole"
        );
        let mut native = Native::<C55x>::new(NativeOptions::default()).expect("the desktop executor");
        assert_eq!(
            halves(&mut native, &f),
            want,
            "the desktop executor: the low half, the high half, the whole"
        );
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

    /// The frame's write extra, which blocks for runs apart load in their write guards, is read where each geometry's
    /// frame holds it: at the table's offset (a native executor's load) and by the guest's getter (the safe executor's).
    #[test]
    fn the_write_extra_is_read_where_each_geometry_s_frame_holds_it() {
        use ngfxe_xlat::guest::Guest;

        use crate::field::{C55xFields, Field};
        use crate::frame::{Geometry, Ram64K, Ram80K, SAVE};

        fn check<R: Geometry>() {
            let name = R::TAG.name;
            let mut f = Frame::<R>::new();
            f.guest.wextra = u64::from(SAVE);
            let i = C55x::<R>::info(Field::WEXTRA);
            assert!(i.frame && !i.writable, "{name}: {i:?}");
            assert_eq!(i.offset, core::mem::offset_of!(Frame<R>, guest.wextra), "{name}");
            let r = ngfxe_cpu_c55x::regs::Regs::zero();
            assert_eq!(C55x::<R>::get(&r, &f, Field::WEXTRA), i64::from(SAVE), "{name}");
            f.guest.fetch_cycles = 0x0a00_0700_0400_0001;
            let i = C55x::<R>::info(Field::FETCH_CYCLES);
            assert!(i.frame && !i.writable, "{name}: {i:?}");
            assert_eq!(i.offset, core::mem::offset_of!(Frame<R>, guest.fetch_cycles), "{name}");
            assert_eq!(C55x::<R>::get(&r, &f, Field::FETCH_CYCLES), f.guest.fetch_cycles as i64);
        }
        check::<Ram64K>();
        check::<Ram80K>();
    }
}
