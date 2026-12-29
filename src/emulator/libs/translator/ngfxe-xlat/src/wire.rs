// SPDX-License-Identifier: MPL-2.0

//! **A block's making as bytes** (the wire with a guest tag): what a making off the machine's thread works from
//! ([`crate::exec::Job`]), as data that can cross to another worker where a decoded instruction cannot (the browser's
//! second worker), and its result ([`Made`]) back. The engine's part: the envelope (the format's version, then
//! [`Guest::TAG`]: [`header`], [`check_header`]), the writer and reader ([`Out`], [`In`]), the IR's codec
//! ([`put_func`], [`get_func`]), a block's code with its exit sites ([`put_code`], [`get_code`]), spans and counters,
//! and a result's frame ([`put_made`], [`get_made`], [`same`]). The guest's part ([`Wire`]) carries its copies
//! ([`Guest::Copied`]) and its block ([`Guest::Block`]): the C55x's in `ngfxe-xlat-c55x`'s `wire`.
//!
//! **Exact** \[D, the tests and `ngfxe-xlat-testkit`'s `sched::Scheduled`'s wire check hold it\]: the codec carries
//! every field of each type (a struct literal on the way back: a field added to a type fails to compile here until it
//! crosses). One field does not cross: [`crate::build::ExitSite::why`], a diagnostic's source line, comes back `None`.
//!
//! The format is this build's own (both ends are one module): little-endian, LEB128 lengths, a version byte first and
//! the guest's tag after it. It is hand-written rather than postcard: a read here bounds how deep the IR nests
//! (`DEPTH`), where postcard has no nesting limit, and serde's derives would spread into the cores' types.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::build::{ExitKind, ExitSite};
use crate::exec::Made;
use crate::field::{Field, W};
use crate::frame::NCTR;
use crate::guest::Guest;
use crate::ir::{Acc, Bin, Func, Inst, Order, Un, Val};

/// The format's version: the first byte of every message, raised whenever the bytes of any type change (both ends are
/// one build), or what a kept block means: 14 without the feature `copr`; 15 with it, whose IR may hold a
/// coprocessor's operation (tag 20), so that a kept making of a build without it is never taken for one of a build with
/// it (since the long far read, tag 21). Raised from 10 and 11 to 12 and 13 when the C55x's blocks for runs apart came
/// to mind the frame's `wextra` in their write guards (a kept block of an earlier build would write in such a run past
/// what it saved), then to 14 and 15 for the long far read.
pub const VERSION: u8 = if cfg!(feature = "copr") { 15 } else { 14 };

/// Why a message could not be read.
pub const BAD: &str = "a making's bytes the codec cannot read";

// ---- the writer and the reader ---------------------------------------------------------------------------------------

/// A signed number zig-zag mapped: 0, −1, 1, −2 … to 0, 1, 2, 3 … ([`Out::iv`]'s, before its LEB128).
#[must_use]
pub const fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

/// [`zigzag`]'s inverse.
#[must_use]
pub const fn unzigzag(u: u64) -> i64 {
    ((u >> 1) as i64) ^ -((u & 1) as i64)
}

/// A message being written.
pub struct Out<'a>(pub &'a mut Vec<u8>);

impl Out<'_> {
    /// A byte.
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    /// A flag, as a byte (0 or 1).
    pub fn bool(&mut self, v: bool) {
        self.0.push(u8::from(v));
    }
    /// An unsigned number, LEB128.
    pub fn uv(&mut self, mut v: u64) {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                self.0.push(b);
                return;
            }
            self.0.push(b | 0x80);
        }
    }
    /// A signed number, zig-zag LEB128.
    pub fn iv(&mut self, v: i64) {
        self.uv(zigzag(v));
    }
    /// A 16-bit number ([`Out::uv`]).
    pub fn u16(&mut self, v: u16) {
        self.uv(u64::from(v));
    }
    /// A 32-bit number ([`Out::uv`]).
    pub fn u32(&mut self, v: u32) {
        self.uv(u64::from(v));
    }
    /// A 64-bit number ([`Out::uv`]).
    pub fn u64(&mut self, v: u64) {
        self.uv(v);
    }
    /// Bytes, their length first.
    pub fn bytes(&mut self, v: &[u8]) {
        self.uv(v.len() as u64);
        self.0.extend_from_slice(v);
    }
    /// A text, as its UTF-8 bytes ([`Out::bytes`]).
    pub fn str(&mut self, v: &str) {
        self.bytes(v.as_bytes());
    }
    /// 16-bit numbers, no length (the reader knows how many).
    pub fn u16s(&mut self, v: &[u16]) {
        for x in v {
            self.u16(*x);
        }
    }
    /// A list: its length ([`Out::uv`]), then each element as `put` writes it ([`In::list`] reads it back).
    pub fn list<T>(&mut self, v: &[T], mut put: impl FnMut(&mut Self, &T)) {
        self.uv(v.len() as u64);
        for x in v {
            put(self, x);
        }
    }
}

/// A message being read: the bytes left.
pub struct In<'a>(pub &'a [u8]);

/// What reading a message gives: the value, or [`BAD`].
pub type Got<T> = Result<T, &'static str>;

impl<'a> In<'a> {
    /// A byte.
    pub fn u8(&mut self) -> Got<u8> {
        let (&b, rest) = self.0.split_first().ok_or(BAD)?;
        self.0 = rest;
        Ok(b)
    }
    /// A flag (a byte, 0 or 1).
    pub fn bool(&mut self) -> Got<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(BAD),
        }
    }
    /// An unsigned number, LEB128.
    pub fn uv(&mut self) -> Got<u64> {
        let mut v = 0u64;
        let mut shift = 0u32;
        loop {
            let b = self.u8()?;
            if shift >= 64 {
                return Err(BAD);
            }
            v |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
        }
    }
    /// A signed number, zig-zag LEB128.
    pub fn iv(&mut self) -> Got<i64> {
        Ok(unzigzag(self.uv()?))
    }
    /// A 16-bit number.
    pub fn u16(&mut self) -> Got<u16> {
        u16::try_from(self.uv()?).map_err(|_| BAD)
    }
    /// A 32-bit number.
    pub fn u32(&mut self) -> Got<u32> {
        u32::try_from(self.uv()?).map_err(|_| BAD)
    }
    /// A 64-bit number.
    pub fn u64(&mut self) -> Got<u64> {
        self.uv()
    }
    /// A length, a count of what follows: no longer than the bytes left (each element takes a byte at least).
    pub fn count(&mut self) -> Got<usize> {
        let n = usize::try_from(self.uv()?).map_err(|_| BAD)?;
        // no length longer than what is left (each element takes a byte at least)
        if n > self.0.len() {
            return Err(BAD);
        }
        Ok(n)
    }
    /// Bytes, their length first.
    pub fn bytes(&mut self) -> Got<&'a [u8]> {
        let n = self.count()?;
        let (b, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(b)
    }
    /// `N` 16-bit numbers.
    pub fn u16s<const N: usize>(&mut self) -> Got<[u16; N]> {
        let mut out = [0u16; N];
        for x in &mut out {
            *x = self.u16()?;
        }
        Ok(out)
    }
    /// A list ([`Out::list`]'s): its length ([`In::count`]), then each element as `get` reads it.
    pub fn list<T>(&mut self, mut get: impl FnMut(&mut Self) -> Got<T>) -> Got<Vec<T>> {
        let n = self.count()?;
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            v.push(get(self)?);
        }
        Ok(v)
    }
}

/// Reasons read from messages, kept as `&'static str`s: each text is leaked once and reused, since the dispatcher
/// also tells reasons apart by address. At most [`Reasons::MAX`] (any further one reads as [`BAD`]).
#[derive(Default)]
pub struct Reasons(Vec<&'static str>);

impl Reasons {
    /// The most texts kept.
    pub const MAX: usize = 256;

    /// `s` as a kept `&'static str`.
    pub fn get(&mut self, s: &str) -> &'static str {
        if let Some(k) = self.0.iter().find(|k| **k == s) {
            return k;
        }
        if self.0.len() >= Self::MAX {
            return BAD;
        }
        let k: &'static str = Box::leak(String::from(s).into_boxed_str());
        self.0.push(k);
        k
    }
}

// ---- the envelope and the guest's part -------------------------------------------------------------------------------

/// A message's first bytes: the format's version, then guest `G`'s tag.
pub fn header<G: Guest>(o: &mut Out<'_>) {
    o.u8(VERSION);
    o.u8(G::TAG.id);
}

/// A message's first bytes read: the format's version and guest `G`'s tag, or [`BAD`].
///
/// # Errors
/// [`BAD`] where the bytes are another version's or another guest's.
pub fn check_header<G: Guest>(i: &mut In<'_>) -> Got<()> {
    if i.u8()? != VERSION || i.u8()? != G::TAG.id {
        return Err(BAD);
    }
    Ok(())
}

/// A guest's part of the wire: its copies and its block as bytes.
pub trait Wire: Guest {
    /// The copies' message, appended to `out` (its [`header`] first).
    fn put_copied(c: &Self::Copied, out: &mut Vec<u8>);

    /// The copies a message holds ([`Wire::put_copied`]); the rest of the bytes after it.
    ///
    /// # Errors
    /// [`BAD`] where the bytes are not one.
    fn get_copied(bytes: &[u8]) -> Got<(Self::Copied, &[u8])>;

    /// A block's message, appended to `o`.
    fn put_block(o: &mut Out<'_>, b: &Self::Block);

    /// A block from its message ([`Wire::put_block`]), its reasons kept in `reasons`.
    ///
    /// # Errors
    /// [`BAD`] where the bytes are not one.
    fn get_block(i: &mut In<'_>, reasons: &mut Reasons) -> Got<Self::Block>;

    /// Whether two blocks are the same, what does not cross apart ([`crate::build::ExitSite::why`]).
    fn same_block(a: &Self::Block, b: &Self::Block) -> bool;
}

/// A guest's maker (the browser's second worker, the C55x's scheduled executor's wire check): a block made from its
/// copies, as the dispatcher's job makes it.
pub trait Make<G: Guest> {
    /// The block `c`'s copies make.
    fn make(&mut self, c: &G::Copied) -> Made<G::Block>;
}

// ---- the IR ------------------------------------------------------------------------------------------------------------

fn put_val(o: &mut Out<'_>, v: Val) {
    match v {
        Val::C(c) => {
            o.u8(0);
            o.iv(c);
        }
        Val::V(x) => {
            o.u8(1);
            o.u32(x);
        }
    }
}

fn get_val(i: &mut In<'_>) -> Got<Val> {
    match i.u8()? {
        0 => Ok(Val::C(i.iv()?)),
        1 => Ok(Val::V(i.u32()?)),
        _ => Err(BAD),
    }
}

fn put_bin(o: &mut Out<'_>, b: Bin) {
    o.u8(match b {
        Bin::Add => 0,
        Bin::Sub => 1,
        Bin::Mul => 2,
        Bin::And => 3,
        Bin::Or => 4,
        Bin::Xor => 5,
        Bin::Shl => 6,
        Bin::ShrU => 7,
        Bin::ShrS => 8,
        Bin::Eq => 9,
        Bin::Ne => 10,
        Bin::LtS => 11,
        Bin::LtU => 12,
        Bin::LeS => 13,
        Bin::LeU => 14,
        Bin::GtS => 15,
        Bin::GtU => 16,
        Bin::GeS => 17,
        Bin::GeU => 18,
    });
}

fn get_bin(i: &mut In<'_>) -> Got<Bin> {
    Ok(match i.u8()? {
        0 => Bin::Add,
        1 => Bin::Sub,
        2 => Bin::Mul,
        3 => Bin::And,
        4 => Bin::Or,
        5 => Bin::Xor,
        6 => Bin::Shl,
        7 => Bin::ShrU,
        8 => Bin::ShrS,
        9 => Bin::Eq,
        10 => Bin::Ne,
        11 => Bin::LtS,
        12 => Bin::LtU,
        13 => Bin::LeS,
        14 => Bin::LeU,
        15 => Bin::GtS,
        16 => Bin::GtU,
        17 => Bin::GeS,
        18 => Bin::GeU,
        _ => return Err(BAD),
    })
}

fn put_un(o: &mut Out<'_>, u: Un) {
    match u {
        Un::Sext(n) => {
            o.u8(0);
            o.u8(n);
        }
        Un::Zext(n) => {
            o.u8(1);
            o.u8(n);
        }
        Un::Eqz => o.u8(2),
        Un::Rev16 => o.u8(3),
        Un::Clz => o.u8(4),
        Un::Popcnt => o.u8(5),
    }
}

fn get_un(i: &mut In<'_>) -> Got<Un> {
    Ok(match i.u8()? {
        0 => Un::Sext(i.u8()?),
        1 => Un::Zext(i.u8()?),
        2 => Un::Eqz,
        3 => Un::Rev16,
        4 => Un::Clz,
        5 => Un::Popcnt,
        _ => return Err(BAD),
    })
}

fn put_field(o: &mut Out<'_>, f: Field) {
    o.u8(f.index() as u8);
}

/// A field of a table of `n` fields (one outside it: [`BAD`]).
fn get_field(i: &mut In<'_>, n: usize) -> Got<Field> {
    let k = i.u8()?;
    if usize::from(k) < n {
        Ok(Field::new(k))
    } else {
        Err(BAD)
    }
}

/// A memory access: its width's bits, its byte order (0 big-endian, 1 little-endian), its miss's exit site.
fn put_acc(o: &mut Out<'_>, a: Acc) {
    o.u8(a.w.bits());
    o.u8(match a.order {
        Order::Be => 0,
        Order::Le => 1,
    });
    o.u16(a.miss);
}

fn get_acc(i: &mut In<'_>) -> Got<Acc> {
    let w = match i.u8()? {
        8 => W::B8,
        16 => W::B16,
        32 => W::B32,
        64 => W::B64,
        _ => return Err(BAD),
    };
    let order = match i.u8()? {
        0 => Order::Be,
        1 => Order::Le,
        _ => return Err(BAD),
    };
    Ok(Acc::new(w, order, i.u16()?))
}

fn put_insts(o: &mut Out<'_>, v: &[Inst]) {
    o.list(v, put_inst);
}

fn put_inst(o: &mut Out<'_>, x: &Inst) {
    match x {
        Inst::Set(d, a) => {
            o.u8(0);
            o.u32(*d);
            put_val(o, *a);
        }
        Inst::Bin(d, op, a, b) => {
            o.u8(1);
            o.u32(*d);
            put_bin(o, *op);
            put_val(o, *a);
            put_val(o, *b);
        }
        Inst::Un(d, op, a) => {
            o.u8(2);
            o.u32(*d);
            put_un(o, *op);
            put_val(o, *a);
        }
        Inst::Select(d, c, a, b) => {
            o.u8(3);
            o.u32(*d);
            put_val(o, *c);
            put_val(o, *a);
            put_val(o, *b);
        }
        Inst::Load(d, f) => {
            o.u8(4);
            o.u32(*d);
            put_field(o, *f);
        }
        Inst::Store(f, a) => {
            o.u8(5);
            put_field(o, *f);
            put_val(o, *a);
        }
        Inst::Read(d, a, acc) => {
            o.u8(6);
            o.u32(*d);
            put_val(o, *a);
            put_acc(o, *acc);
        }
        Inst::Write(a, v, acc) => {
            o.u8(7);
            put_val(o, *a);
            put_val(o, *v);
            put_acc(o, *acc);
        }
        Inst::Attr(d, a) => {
            o.u8(8);
            o.u32(*d);
            put_val(o, *a);
        }
        Inst::PortRead { dst, ok, port, at } => {
            o.u8(9);
            o.u32(*dst);
            o.u32(*ok);
            put_val(o, *port);
            o.u32(*at);
        }
        Inst::FarRead { dst, ok, word, at } => {
            o.u8(10);
            o.u32(*dst);
            o.u32(*ok);
            put_val(o, *word);
            o.u32(*at);
        }
        Inst::FarRead2 { dst, ok, word, at } => {
            o.u8(21);
            o.u32(*dst);
            o.u32(*ok);
            put_val(o, *word);
            o.u32(*at);
        }
        Inst::FarWrite { ok, word, value, at } => {
            o.u8(23);
            o.u32(*ok);
            put_val(o, *word);
            put_val(o, *value);
            o.u32(*at);
        }
        Inst::PortWrite { ok, port, value, at } => {
            o.u8(11);
            o.u32(*ok);
            put_val(o, *port);
            put_val(o, *value);
            o.u32(*at);
        }
        Inst::Fetched { dst, block, tag, lines } => {
            o.u8(12);
            o.u32(*dst);
            o.u8(*block);
            o.u16(*tag);
            o.u8(*lines);
        }
        Inst::If(c, a, b) => {
            o.u8(13);
            put_val(o, *c);
            put_insts(o, a);
            put_insts(o, b);
        }
        Inst::Loop(b) => {
            o.u8(14);
            put_insts(o, b);
        }
        Inst::Continue(d) => {
            o.u8(15);
            o.u32(*d);
        }
        Inst::Break(d) => {
            o.u8(16);
            o.u32(*d);
        }
        Inst::Exit(n) => {
            o.u8(17);
            o.u16(*n);
        }
        Inst::Fill { dst, lo, hi, frozen } => {
            o.u8(18);
            o.u32(*dst);
            o.u32(*lo);
            o.u32(*hi);
            o.bool(*frozen);
        }
        Inst::Cross { dst, now, cycles } => {
            o.u8(19);
            o.u32(*dst);
            put_val(o, *now);
            o.bool(*cycles);
        }
        Inst::Waits { dst } => {
            o.u8(22);
            o.u32(*dst);
        }
        Inst::Mirrored { dst, index, word } => {
            o.u8(24);
            o.u32(*dst);
            put_val(o, *index);
            put_val(o, *word);
        }
        Inst::Ask { dst, a, b, what } => {
            o.u8(25);
            o.u32(*dst);
            put_val(o, *a);
            put_val(o, *b);
            o.u32(*what);
        }
        #[cfg(feature = "copr")]
        Inst::Copr {
            dst,
            dst2,
            ok,
            op,
            a,
            b,
            c,
        } => {
            o.u8(20);
            o.u32(*dst);
            o.u32(*dst2);
            o.u32(*ok);
            o.u32(*op);
            put_val(o, *a);
            put_val(o, *b);
            put_val(o, *c);
        }
    }
}

/// How deep a read nests `If` arms and `Loop` bodies at most (a message's depth bounded: the reader recurses).
const DEPTH: u32 = 64;

fn get_insts(i: &mut In<'_>, depth: u32, fields: usize) -> Got<Vec<Inst>> {
    if depth > DEPTH {
        return Err(BAD);
    }
    i.list(|i| get_inst(i, depth, fields))
}

fn get_inst(i: &mut In<'_>, depth: u32, fields: usize) -> Got<Inst> {
    Ok(match i.u8()? {
        0 => Inst::Set(i.u32()?, get_val(i)?),
        1 => Inst::Bin(i.u32()?, get_bin(i)?, get_val(i)?, get_val(i)?),
        2 => Inst::Un(i.u32()?, get_un(i)?, get_val(i)?),
        3 => Inst::Select(i.u32()?, get_val(i)?, get_val(i)?, get_val(i)?),
        4 => Inst::Load(i.u32()?, get_field(i, fields)?),
        5 => Inst::Store(get_field(i, fields)?, get_val(i)?),
        6 => Inst::Read(i.u32()?, get_val(i)?, get_acc(i)?),
        7 => Inst::Write(get_val(i)?, get_val(i)?, get_acc(i)?),
        8 => Inst::Attr(i.u32()?, get_val(i)?),
        9 => Inst::PortRead {
            dst: i.u32()?,
            ok: i.u32()?,
            port: get_val(i)?,
            at: i.u32()?,
        },
        10 => Inst::FarRead {
            dst: i.u32()?,
            ok: i.u32()?,
            word: get_val(i)?,
            at: i.u32()?,
        },
        11 => Inst::PortWrite {
            ok: i.u32()?,
            port: get_val(i)?,
            value: get_val(i)?,
            at: i.u32()?,
        },
        12 => Inst::Fetched {
            dst: i.u32()?,
            block: i.u8()?,
            tag: i.u16()?,
            lines: i.u8()?,
        },
        13 => Inst::If(
            get_val(i)?,
            get_insts(i, depth + 1, fields)?,
            get_insts(i, depth + 1, fields)?,
        ),
        14 => Inst::Loop(get_insts(i, depth + 1, fields)?),
        15 => Inst::Continue(i.u32()?),
        16 => Inst::Break(i.u32()?),
        17 => Inst::Exit(i.u16()?),
        18 => Inst::Fill {
            dst: i.u32()?,
            lo: i.u32()?,
            hi: i.u32()?,
            frozen: i.bool()?,
        },
        19 => Inst::Cross {
            dst: i.u32()?,
            now: get_val(i)?,
            cycles: i.bool()?,
        },
        22 => Inst::Waits { dst: i.u32()? },
        24 => Inst::Mirrored {
            dst: i.u32()?,
            index: get_val(i)?,
            word: get_val(i)?,
        },
        25 => Inst::Ask {
            dst: i.u32()?,
            a: get_val(i)?,
            b: get_val(i)?,
            what: i.u32()?,
        },
        23 => Inst::FarWrite {
            ok: i.u32()?,
            word: get_val(i)?,
            value: get_val(i)?,
            at: i.u32()?,
        },
        #[cfg(feature = "copr")]
        20 => Inst::Copr {
            dst: i.u32()?,
            dst2: i.u32()?,
            ok: i.u32()?,
            op: i.u32()?,
            a: get_val(i)?,
            b: get_val(i)?,
            c: get_val(i)?,
        },
        21 => Inst::FarRead2 {
            dst: i.u32()?,
            ok: i.u32()?,
            word: get_val(i)?,
            at: i.u32()?,
        },
        _ => return Err(BAD),
    })
}

/// Block code `f`'s message, appended to `o` (a bare block's [`Func::left`] does not cross).
pub fn put_func(o: &mut Out<'_>, f: &Func) {
    o.u32(f.nvars);
    put_insts(o, &f.prologue);
    put_insts(o, &f.body);
    put_insts(o, &f.epilogue);
    o.list(&f.resumes, |o, r| o.u32(*r));
    o.list(&f.chains, |o, c| o.u16(*c));
    o.u8(f.unit);
}

/// Block code from its message ([`put_func`]), its fields of a table of `fields`.
///
/// # Errors
/// [`BAD`] where the bytes are not one.
pub fn get_func(i: &mut In<'_>, fields: usize) -> Got<Func> {
    let nvars = i.u32()?;
    let prologue = get_insts(i, 0, fields)?;
    let body = get_insts(i, 0, fields)?;
    let epilogue = get_insts(i, 0, fields)?;
    let resumes = i.list(In::u32)?;
    let chains = i.list(In::u16)?;
    Ok(Func {
        nvars,
        prologue,
        body,
        epilogue,
        resumes,
        chains,
        unit: i.u8()?,
        left: 0,
    })
}

/// Fields' values (an entry's checks, a block's hints).
pub fn put_checks(o: &mut Out<'_>, v: &[(Field, i64)]) {
    o.list(v, |o, (f, x)| {
        put_field(o, *f);
        o.iv(*x);
    });
}

/// Fields' values from their message ([`put_checks`]), the fields of a table of `fields`.
///
/// # Errors
/// [`BAD`] where the bytes are not one.
pub fn get_checks(i: &mut In<'_>, fields: usize) -> Got<Vec<(Field, i64)>> {
    i.list(|i| Ok((get_field(i, fields)?, i.iv()?)))
}

/// The counters' straight-line parts.
pub fn put_counts(o: &mut Out<'_>, c: &[i64; NCTR]) {
    for x in c {
        o.iv(*x);
    }
}

/// The counters' straight-line parts from their message ([`put_counts`]).
///
/// # Errors
/// [`BAD`] where the bytes are not one.
pub fn get_counts(i: &mut In<'_>) -> Got<[i64; NCTR]> {
    let mut c = [0i64; NCTR];
    for x in &mut c {
        *x = i.iv()?;
    }
    Ok(c)
}

/// An exit site ([`ExitSite`]: its diagnostic's source line does not cross).
pub fn put_exit(o: &mut Out<'_>, e: &ExitSite) {
    o.u8(match e.kind {
        ExitKind::Variant => 0,
        ExitKind::End => 1,
        ExitKind::Recheck => 2,
        ExitKind::Side => 3,
    });
    match e.pc {
        Some(pc) => {
            o.u8(1);
            o.u32(pc);
        }
        None => o.u8(0),
    }
    o.list(&e.known, |o, k| match k {
        Some(v) => {
            o.u8(1);
            o.iv(*v);
        }
        None => o.u8(0),
    });
    put_counts(o, &e.counts);
    o.u32(e.written);
}

/// An exit site from its message ([`put_exit`]).
///
/// # Errors
/// [`BAD`] where the bytes are not one.
pub fn get_exit(i: &mut In<'_>) -> Got<ExitSite> {
    let kind = match i.u8()? {
        0 => ExitKind::Variant,
        1 => ExitKind::End,
        2 => ExitKind::Recheck,
        3 => ExitKind::Side,
        _ => return Err(BAD),
    };
    let pc = match i.u8()? {
        0 => None,
        1 => Some(i.u32()?),
        _ => return Err(BAD),
    };
    let known = i.list(|i| match i.u8()? {
        0 => Ok(None),
        1 => Ok(Some(i.iv()?)),
        _ => Err(BAD),
    })?;
    Ok(ExitSite {
        kind,
        pc,
        known,
        counts: get_counts(i)?,
        // a diagnostic's source line does not cross
        why: None,
        written: i.u32()?,
    })
}

/// A block's code and its exit sites ([`put_func`], each exit as [`put_exit`]): what every guest's block message
/// opens with ([`Wire::put_block`]).
pub fn put_code(o: &mut Out<'_>, f: &Func, exits: &[ExitSite]) {
    put_func(o, f);
    o.list(exits, put_exit);
}

/// A block's code and its exit sites from their message ([`put_code`]), its fields of a table of `fields`.
///
/// # Errors
/// [`BAD`] where the bytes are not one.
pub fn get_code(i: &mut In<'_>, fields: usize) -> Got<(Func, Vec<ExitSite>)> {
    let f = get_func(i, fields)?;
    Ok((f, i.list(get_exit)?))
}

/// Spans of addresses (each a pair, its first and its end), as a list of 32-bit pairs.
pub fn put_spans(o: &mut Out<'_>, v: &[(u32, u32)]) {
    o.list(v, |o, &(lo, hi)| {
        o.u32(lo);
        o.u32(hi);
    });
}

/// Spans of addresses from their message ([`put_spans`]).
///
/// # Errors
/// [`BAD`] where the bytes are not one.
pub fn get_spans(i: &mut In<'_>) -> Got<Vec<(u32, u32)>> {
    i.list(|i| Ok((i.u32()?, i.u32()?)))
}

/// Block code as bytes, a few bytes an instruction (the dispatcher's DUMP report prints a hot block's code this
/// way): `f`'s message, the format's version first.
#[must_use]
pub fn func_bytes(f: &Func) -> Vec<u8> {
    let mut out = Vec::new();
    let o = &mut Out(&mut out);
    o.u8(VERSION);
    put_func(o, f);
    out
}

/// Block code from its message ([`func_bytes`]).
///
/// # Errors
/// [`BAD`] where the bytes are not one.
pub fn func_of(bytes: &[u8]) -> Got<Func> {
    let i = &mut In(bytes);
    if i.u8()? != VERSION {
        return Err(BAD);
    }
    // the code's own message: any field a byte can name
    get_func(i, 256)
}

/// What a making came to ([`Made`]), its message appended to `out`: the [`header`], then the block whole (its hash, the
/// guest's [`Wire::put_block`]), a failure's reason, the addresses a further round asks for, or nothing for a making
/// lost.
pub fn put_made<G: Wire>(m: &Made<G::Block>, out: &mut Vec<u8>) {
    let o = &mut Out(out);
    header::<G>(o);
    match m {
        Made::Block(b, hash) => {
            o.u8(0);
            o.u64(*hash);
            G::put_block(o, b);
        }
        Made::Failed(why) => {
            o.u8(1);
            o.str(why);
        }
        Made::More(pcs) => {
            o.u8(2);
            o.list(pcs, |o, p| o.u32(*p));
        }
        Made::Lost => o.u8(3),
    }
}

/// What a making came to, from its message ([`put_made`]) — its reasons kept in `reasons` — and the rest of the bytes
/// after it.
///
/// # Errors
/// [`BAD`] where the bytes are not one (another version's, another guest's).
pub fn get_made<'a, G: Wire>(bytes: &'a [u8], reasons: &mut Reasons) -> Got<(Made<G::Block>, &'a [u8])> {
    let i = &mut In(bytes);
    check_header::<G>(i)?;
    let m = match i.u8()? {
        0 => {
            let hash = i.u64()?;
            Made::Block(Box::new(G::get_block(i, reasons)?), hash)
        }
        1 => Made::Failed(reasons.get(core::str::from_utf8(i.bytes()?).map_err(|_| BAD)?)),
        2 => Made::More(i.list(In::u32)?),
        3 => Made::Lost,
        _ => return Err(BAD),
    };
    Ok((m, i.0))
}

/// Whether two makings came to the same (a block whole, its hash; the same reason; the same bundles asked for) —
/// [`crate::build::ExitSite::why`] apart, which does not cross.
#[must_use]
pub fn same<G: Wire>(a: &Made<G::Block>, b: &Made<G::Block>) -> bool {
    match (a, b) {
        (Made::Block(x, hx), Made::Block(y, hy)) => hx == hy && G::same_block(x, y),
        (Made::Failed(x), Made::Failed(y)) => x == y,
        (Made::More(x), Made::More(y)) => x == y,
        (Made::Lost, Made::Lost) => true,
        _ => false,
    }
}

/// Whether two exit sites are the same, their diagnostic apart (it does not cross).
#[must_use]
pub fn same_exits(a: &[ExitSite], b: &[ExitSite]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(p, q)| {
            p.kind == q.kind && p.pc == q.pc && p.known == q.known && p.counts == q.counts && p.written == q.written
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Block code crosses whole as bytes (the desktop executor's kept IR), every kind of instruction and every part of
    /// the function; a truncation is refused.
    #[test]
    fn block_code_crosses_whole() {
        let f = Func {
            nvars: 9,
            prologue: alloc::vec![Inst::Load(0, Field::new(4)), Inst::Set(1, Val::C(-5))],
            body: alloc::vec![
                Inst::Loop(alloc::vec![
                    Inst::Bin(2, Bin::GeU, Val::V(0), Val::C(0x60)),
                    Inst::If(Val::V(2), alloc::vec![Inst::Break(0)], alloc::vec![Inst::Continue(0)]),
                ]),
                Inst::Un(3, Un::Sext(40), Val::V(1)),
                Inst::Select(4, Val::V(2), Val::V(3), Val::C(7)),
                Inst::Read(5, Val::V(0), Acc::BE16),
                Inst::Write(Val::V(0), Val::V(5), Acc::new(W::B32, Order::Le, 3)),
                Inst::Attr(6, Val::C(3)),
                Inst::PortRead {
                    dst: 7,
                    ok: 8,
                    port: Val::C(0x1234),
                    at: 0x10_2030,
                },
                Inst::FarRead2 {
                    dst: 7,
                    ok: 8,
                    word: Val::V(0),
                    at: 0x84_7504,
                },
                Inst::Fetched {
                    dst: 6,
                    block: 3,
                    tag: 0x123,
                    lines: 0xF,
                },
                Inst::Fill {
                    dst: 6,
                    lo: 0x2000,
                    hi: 0x2004,
                    frozen: true,
                },
                Inst::Cross {
                    dst: 6,
                    now: Val::V(1),
                    cycles: true,
                },
                Inst::Waits { dst: 9 },
                Inst::Mirrored {
                    dst: 8,
                    index: Val::V(1),
                    word: Val::C(0xFFFF_FFF1),
                },
                Inst::Ask {
                    dst: 9,
                    a: Val::V(1),
                    b: Val::C(7),
                    what: 0x102,
                },
                Inst::FarWrite {
                    ok: 8,
                    word: Val::C(0x41_2345),
                    value: Val::V(0),
                    at: 0x84_478A,
                },
                Inst::Exit(3),
            ],
            epilogue: alloc::vec![Inst::Store(Field::new(4), Val::V(0))],
            resumes: alloc::vec![3],
            chains: alloc::vec![1, 3],
            unit: 2,
            left: 0,
        };
        let out = func_bytes(&f);
        assert_eq!(func_of(&out), Ok(f));
        for n in 0..out.len() - 1 {
            assert!(func_of(&out[..n]).is_err(), "{n} bytes read as block code");
        }
    }

    /// A coprocessor's operation crosses whole, its operands constants and variables alike; the version names the
    /// feature.
    #[cfg(feature = "copr")]
    #[test]
    fn a_coprocessor_operation_crosses_whole() {
        let f = Func {
            nvars: 7,
            prologue: alloc::vec![Inst::Load(0, Field::new(4))],
            body: alloc::vec![
                Inst::Copr {
                    dst: 1,
                    dst2: 2,
                    ok: 3,
                    op: 0x0B2D,
                    a: Val::V(0),
                    b: Val::C(-1),
                    c: Val::C(0x3300_2200_1100),
                },
                Inst::Exit(1),
            ],
            ..Func::default()
        };
        let out = func_bytes(&f);
        assert_eq!(func_of(&out), Ok(f));
        for n in 0..out.len() - 1 {
            assert!(func_of(&out[..n]).is_err(), "{n} bytes read as block code");
        }
        assert_eq!(VERSION, 15);
    }

    /// The zig-zag map: small magnitudes to small numbers, both ends of the range to the top, each undone.
    #[test]
    fn zigzag_maps_and_back() {
        let v = [0, -1, 1, -2, 2, i64::MIN, i64::MAX];
        let u = [0, 1, 2, 3, 4, u64::MAX, u64::MAX - 1];
        assert_eq!(v.map(zigzag), u);
        assert_eq!(u.map(unzigzag), v);
    }
}
