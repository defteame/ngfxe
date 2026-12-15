// SPDX-License-Identifier: MPL-2.0

//! The indirect transfers of the reached code, resolved statically: the compiler's switch jump tables, the tables of
//! functions a state variable indexes, and what stays open (a kernel harness and a call mix need the code behind
//! them).
//!
//! Switch tables \[D: the idiom, read on every build\]: a `B ACx` whose accumulator was loaded with a 32-bit entry
//! `MOV dbl(*ARn), ACx` from the table address `(K16 << 16) | k16` the code builds with `MOV #K16 << #16, ACx` and
//! `OR #k16, ACx, ACx`, plus twice the case index; the case count is the constant `MOV #n, ARk` that a `CMPU ARk >=
//! ARm` compares the index against before the bounds branch (`n + 1` entries). The table lies in the flash data view
//! and each entry's low 24 bits are a program address.
//!
//! Function tables: a `CALL ACx` whose accumulator was loaded `MOV dbl(*ARn(T0)), ACx` after a `MOV #K16` into the
//! base register (an `ARn` in one family's builds, `T0` in the other's): a table of function pointers in RAM, indexed
//! by a variable. Its entries are the C runtime's initial values: an initialisation record
//! ([`ngfxe_fw_mcu::dsp::boot::Cinit`]) that fills the table from the constant's word.
//!
//! An entry is kept only if it is a program address a store holds, and a function table's zero entry is an empty slot,
//! skipped (the zeros a C table of function pointers leaves for slots nothing fills: RH-20's builds, the 5140's and the
//! 3100's each have such a table); a table the code does not bound is read until the first entry that is not, the next
//! table's base (the compiler lays the tables end to end) or an entry more than 32 KiB from the switch, and marked
//! unbounded. What the resolver does not recognise stays an open site.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_fw_mcu::dsp::Program;
use ngfxe_fw_mcu::dsp::boot::Cinit;
use ngfxe_isa_c55x::decode::Insn;
use ngfxe_isa_c55x::table::Flow;

use super::descent::{Options, Reach, descend};

/// What a table holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableKind {
    /// Jump targets of one switch (`B ACx`).
    Switch,
    /// Functions a state variable selects (`CALL ACx`).
    Functions,
}

/// One resolved table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// The indirect transfer that reads it.
    pub site: u32,
    /// Switch or function table.
    pub kind: TableKind,
    /// Its first data word.
    pub base: u32,
    /// The program addresses it holds, in index order.
    pub entries: Vec<u32>,
    /// Whether the count came from the code's own bound (or from the initialisation record) rather than from reading to
    /// the first entry that is no program address.
    pub bounded: bool,
}

/// An indirect transfer the resolver did not turn into a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Open {
    /// The `B ACx` or `CALL ACx`.
    pub site: u32,
    /// Whether it is a call.
    pub call: bool,
}

/// The tables and the open sites of one reach.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Indirect {
    /// The resolved tables.
    pub tables: Vec<Table>,
    /// The indirect transfers left open.
    pub open: Vec<Open>,
}

/// The most instructions the resolver looks back from an indirect transfer.
const WINDOW: usize = 28;
/// The most entries an unbounded table is read to.
const UNBOUNDED_MAX: u32 = 256;
/// The farthest an unbounded table's entry may lie from its switch.
const UNBOUNDED_REACH: u32 = 0x8000;

/// The straight-line predecessors of site `k` in `sites` (address order, each ending where the next starts), nearest
/// first.
fn window(sites: &[(u32, Insn)], k: usize) -> Vec<(u32, Insn)> {
    let mut out = Vec::new();
    let mut next = sites.get(k).map_or(0, |s| s.0);
    for j in (k.saturating_sub(WINDOW)..k).rev() {
        let Some(&(a, i)) = sites.get(j) else { break };
        if a.wrapping_add(u32::from(i.len)) != next {
            break;
        }
        out.push((a, i));
        next = a;
    }
    out
}

fn syntax(i: &Insn) -> &'static str {
    i.row().map_or("", |r| r.syntax)
}

fn field(i: &Insn, letter: u8) -> Option<u32> {
    i.field(letter).map(|f| f.0)
}

/// The 32-bit big-endian value at data word `w` of the flash data view.
fn dword(program: &Program<'_>, w: u32) -> Option<u32> {
    let f = program.flash();
    Some(u32::from(f.word(w)?) << 16 | u32::from(f.word(w.wrapping_add(1))?))
}

/// Whether `a` is a program address a store holds.
fn is_code(program: &Program<'_>, a: u32) -> bool {
    program.code(a).is_some()
}

/// The base a switch at `sites[k]` builds, its count register's relop and its bound, if the idiom is there.
fn switch_shape(sites: &[(u32, Insn)], k: usize) -> Option<(u32, Option<u32>)> {
    let back = window(sites, k);
    let (mut hi, mut lo) = (None, None);
    let mut cmp: Option<(u32, u32)> = None; // (the bound's register, relop)
    let mut bound = None;
    for (_, i) in &back {
        match syntax(i) {
            "MOV {K} << #16, {d}" => hi = hi.or_else(|| field(i, b'K')),
            "OR {k}, {S}, {D}" => lo = lo.or_else(|| field(i, b'k')),
            s if s.starts_with("CMP[u:U] {S} {R} {D}") && cmp.is_none() && hi.is_some() => {
                cmp = field(i, b'S').zip(field(i, b'R'));
            }
            "MOV {k}, {D}" | "MOV {K}, {D}" if bound.is_none() => {
                if let (Some((reg, _)), Some(d)) = (cmp, field(i, b'D'))
                    && d == reg
                {
                    bound = field(i, b'k').or_else(|| field(i, b'K'));
                }
            }
            _ => {}
        }
    }
    let base = (hi? & 0xFF) << 16 | lo?;
    // RELOPS: 0 ==, 1 <, 2 >=, 3 !=; `n >= index` holds for n + 1 cases
    let count = match (cmp, bound) {
        (Some((_, 2)), Some(n)) => Some(n.wrapping_add(1)),
        _ => None,
    };
    Some((base, count))
}

/// A switch table read by the `B ACx` at `sites[k]`; `next` is the first known table base above it.
fn switch_table(program: &Program<'_>, sites: &[(u32, Insn)], k: usize, next: Option<u32>) -> Option<Table> {
    let site = sites.get(k)?.0;
    let (base, count) = switch_shape(sites, k)?;
    let mut entries = Vec::new();
    let max = count.unwrap_or_else(|| {
        let room = next.map_or(UNBOUNDED_MAX, |n| n.saturating_sub(base) / 2);
        room.min(UNBOUNDED_MAX)
    });
    for n in 0..max {
        let Some(v) = dword(program, base.wrapping_add(2 * n)) else {
            break;
        };
        let t = v & 0x00FF_FFFF;
        let far = count.is_none() && t.abs_diff(site) > UNBOUNDED_REACH;
        if v >> 24 != 0 || !is_code(program, t) || far {
            if count.is_some() {
                return None;
            }
            break;
        }
        entries.push(t);
    }
    (!entries.is_empty()).then_some(Table {
        site,
        kind: TableKind::Switch,
        base,
        entries,
        bounded: count.is_some(),
    })
}

/// A function table read by the `CALL ACx` at `sites[k]`, with its entries from the initialisation records.
fn function_table(program: &Program<'_>, sites: &[(u32, Insn)], k: usize, cinit: Option<&Cinit>) -> Option<Table> {
    let site = sites.get(k)?.0;
    let back = window(sites, k);
    // MOV dbl(*ARn(T0)), ACx after a MOV #K16 into ARn or T0: the constant an initialisation record fills from
    let cinit = cinit?;
    let rec = back
        .iter()
        .filter(|(_, i)| syntax(i) == "MOV {K}, {D}")
        .filter_map(|(_, i)| field(i, b'K'))
        .find_map(|kv| cinit.records.iter().find(|r| r.dst == kv & 0xFFFF && !r.io))?;
    let base = rec.dst;
    let mut entries = Vec::new();
    for n in 0..rec.words / 2 {
        let v = dword(program, rec.src.wrapping_add(2 * n))?;
        if v == 0 {
            // an empty slot
            continue;
        }
        let t = v & 0x00FF_FFFF;
        if v >> 24 != 0 || !is_code(program, t) {
            return None;
        }
        entries.push(t);
    }
    (!entries.is_empty()).then_some(Table {
        site,
        kind: TableKind::Functions,
        base,
        entries,
        bounded: true,
    })
}

/// The indirect transfers of `reach`: the tables they read, and the rest.
#[must_use]
pub fn indirect(program: &Program<'_>, reach: &Reach, cinit: Option<&Cinit>) -> Indirect {
    let sites: Vec<(u32, Insn)> = reach.sites.iter().map(|(a, s)| (*a, s.insn)).collect();
    // every switch's table base first: an unbounded table ends where the next begins
    let bases: BTreeSet<u32> = sites
        .iter()
        .enumerate()
        .filter(|(_, (_, i))| i.row().is_some_and(|r| r.flow == Flow::JumpInd))
        .filter_map(|(k, _)| switch_shape(&sites, k).map(|(b, _)| b))
        .collect();
    let mut out = Indirect::default();
    for (k, (a, i)) in sites.iter().enumerate() {
        let Some(row) = i.row() else { continue };
        let found = match row.flow {
            Flow::JumpInd => {
                let next = switch_shape(&sites, k).and_then(|(b, _)| bases.range(b + 1..).next().copied());
                switch_table(program, &sites, k, next)
            }
            Flow::CallInd => function_table(program, &sites, k, cinit),
            _ => continue,
        };
        match found {
            Some(t) => out.tables.push(t),
            None => out.open.push(Open {
                site: *a,
                call: row.flow == Flow::CallInd,
            }),
        }
    }
    out
}

/// The descent from `seeds` with every table's entries seeded in turn, until no new table appears: the reach, the
/// tables and the open sites of the last round.
#[must_use]
pub fn descend_with_tables(
    program: &Program<'_>,
    seeds: &[u32],
    opts: &Options,
    cinit: Option<&Cinit>,
) -> (Reach, Indirect) {
    let mut all: BTreeSet<u32> = seeds.iter().copied().collect();
    let mut known: BTreeMap<u32, usize> = BTreeMap::new();
    loop {
        let list: Vec<u32> = all.iter().copied().collect();
        let reach = descend(program, &list, opts);
        let ind = indirect(program, &reach, cinit);
        let mut grew = false;
        for t in &ind.tables {
            if known.insert(t.site, t.entries.len()) != Some(t.entries.len()) {
                grew = true;
            }
            for e in &t.entries {
                grew |= all.insert(*e);
            }
        }
        if !grew {
            return (reach, ind);
        }
    }
}
