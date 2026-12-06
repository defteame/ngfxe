// SPDX-License-Identifier: MPL-2.0

//! The DSP's I/O-port and MMR census, and its join with the MCU's block map.
//!
//! Ports: an instruction reaches I/O space through `port(#k16)` (the port is the constant) or through a `port()`
//! qualifier on an AR-indirect operand, whose port is the AR's value, resolved as the earlier analysis did (the crate's
//! README): the last `MOV #K16, ARn` before it in address order, forgotten at every branch, call, return and undecoded
//! site. An approximation, so an unresolved access is counted, never guessed. Reads and writes are the operand's role
//! (the qualifier's byte, or a `port(#k16)` operand's place: last in the syntax is written).
//!
//! MMRs. A direct operand under `mmap` addresses the MMR of its offset (SPRU374G p. 5-237); the census counts
//! them by address and by the row that uses them (its template: `PSH {M}`, `MOV {S}, {M}`, …).
//!
//! Status registers ([`status_census`]): every `BSET`/`BCLR k4, STx_55` by register and bit, with the `NOP`s that
//! follow each (the pre-2.2 `INTM` window's padding), and every access through the status registers' MMRs (`ST0_55`
//! `0x02`, `ST1_55` `0x03`, `ST3_55` `0x04`, `ST2_55` `0x4B` and the aliases `ST0` `0x06`, `ST1` `0x07`, `PMST` `0x1D`)
//! by row, with the bits an `AND`/`OR`/`XOR` constant sets, clears or toggles.
//!
//! The join ([D, strong]): DSP I/O word `p` is MCU byte `0x06000000 + 2p`, looked up in the UPP8M's 22-block
//! access-control table (`ngfxe-regs`' [`upp8m::BLOCKS`], the one copy the node decodes too).

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_isa_c55x::decode::{Form, Insn};
use ngfxe_isa_c55x::mmr::{ST_ALIAS_MMRS, ST_MMRS};
use ngfxe_isa_c55x::operand::{MemMode, mem_mode};
use ngfxe_isa_c55x::table::{Flow, Qual};
use ngfxe_regs::upp8m;

use super::descent::Reach;

/// The MCU byte address of DSP I/O word `p` (the `o = 2p` rule over the RHEA bus base).
#[must_use]
pub const fn mcu_of_port(p: u16) -> u32 {
    0x0600_0000 + 2 * p as u32
}

/// The block and offset an MCU byte address falls in ([`upp8m::BLOCKS`]).
#[must_use]
pub fn block_of(mcu: u32) -> Option<(&'static str, u32)> {
    upp8m::BLOCKS
        .iter()
        .find(|(b, s, _)| mcu >= *b && mcu - *b < *s)
        .map(|(b, _, n)| (*n, mcu - *b))
}

/// How one port is used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PortUse {
    /// Read sites.
    pub reads: u32,
    /// Write sites.
    pub writes: u32,
    /// The sites (program addresses).
    pub sites: BTreeSet<u32>,
}

/// A census over a set of instructions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Census {
    /// Resolved ports.
    pub ports: BTreeMap<u16, PortUse>,
    /// AR-indirect port accesses whose AR the census could not resolve: reads, writes.
    pub unresolved: (u32, u32),
    /// `mmap` accesses by MMR address.
    pub mmrs: BTreeMap<u8, u32>,
    /// `mmap` accesses by MMR address and by the row's template.
    pub mmr_uses: BTreeMap<u8, BTreeMap<&'static str, u32>>,
}

impl Census {
    /// The ports inside a declared MCU block, and those outside every block.
    #[must_use]
    pub fn joined(&self) -> (Vec<u16>, Vec<u16>) {
        let (mut inside, mut outside) = (Vec::new(), Vec::new());
        for &p in self.ports.keys() {
            if block_of(mcu_of_port(p)).is_some() {
                inside.push(p);
            } else {
                outside.push(p);
            }
        }
        (inside, outside)
    }
}

/// Whether the memory operand of `insn`'s template is written (its last operand) rather than read; a push reads its
/// operands, wherever they stand.
pub(crate) fn mem_written(insn: &Insn) -> bool {
    let Some(row) = insn.row() else { return false };
    if row.syntax.starts_with("PSH ") {
        return false;
    }
    match row.syntax.find("{M}") {
        Some(i) => !row.syntax.get(i..).unwrap_or("").contains(','),
        None => false,
    }
}

/// The census over `insns`, `(address, instruction)` in address order.
#[must_use]
pub fn census(insns: &[(u32, Insn)]) -> Census {
    let mut c = Census::default();
    let mut last_ar: [Option<u16>; 8] = [None; 8];
    for (a, i) in insns {
        let Form::Known(k) = i.form else {
            last_ar = [None; 8];
            continue;
        };
        let Some(row) = i.row() else { continue };
        let add = |c: &mut Census, p: u16, write: bool| {
            let u = c.ports.entry(p).or_default();
            if write {
                u.writes += 1;
            } else {
                u.reads += 1;
            }
            u.sites.insert(*a);
        };
        let port_q = k.quals.has(Qual::PortRead) || k.quals.has(Qual::PortWrite);
        if let Some(m) = i.mem_byte() {
            match mem_mode(m) {
                MemMode::Port16 => add(&mut c, k.ext as u16, mem_written(i)),
                MemMode::Direct(d) if k.quals.has(Qual::Mmap) => {
                    *c.mmrs.entry(d).or_default() += 1;
                    *c.mmr_uses.entry(d).or_default().entry(row.syntax).or_default() += 1;
                }
                MemMode::Ar { n, .. } if port_q => match last_ar.get(usize::from(n)).copied().flatten() {
                    Some(p) => add(&mut c, p, k.quals.has(Qual::PortWrite)),
                    None if k.quals.has(Qual::PortWrite) => c.unresolved.1 += 1,
                    None => c.unresolved.0 += 1,
                },
                _ => {}
            }
        } else if port_q {
            // a dual-operand move with port(): the read is Xmem's, the write Ymem's
            let (field, write) = if k.quals.has(Qual::PortWrite) {
                (b'n', true)
            } else {
                (b'm', false)
            };
            match i
                .field(field)
                .and_then(|(v, _)| last_ar.get(((v >> 3) & 7) as usize).copied().flatten())
            {
                Some(p) => add(&mut c, p, write),
                None if write => c.unresolved.1 += 1,
                None => c.unresolved.0 += 1,
            }
        }
        // the AR tracking: MOV #K16, ARn sets, a flow instruction forgets
        if row.syntax == "MOV {K}, {D}"
            && let (Some((d, _)), Some((kv, _))) = (i.field(b'D'), i.field(b'K'))
            && d >= 8
            && let Some(slot) = last_ar.get_mut((d & 7) as usize)
        {
            *slot = Some(kv as u16);
        }
        if row.flow != Flow::Seq {
            last_ar = [None; 8];
        }
    }
    c
}

/// How the code sets and clears one status bit with `BSET`/`BCLR k4, STx_55`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BitUse {
    /// The sites that set it.
    pub sets: u32,
    /// The sites that clear it.
    pub clears: u32,
    /// The sets followed by exactly `n` `NOP`s: `n` → sites (`n` counted to 8).
    pub set_nops: BTreeMap<u8, u32>,
    /// The clears likewise.
    pub clear_nops: BTreeMap<u8, u32>,
}

/// The status-register census of a descent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusCensus {
    /// `BSET`/`BCLR k4, STx_55` by (register 0 to 3, bit).
    pub bits: BTreeMap<(u8, u8), BitUse>,
    /// Writes through a status MMR (`ST0_55`–`ST3_55` and the aliases `ST0`, `ST1`, `PMST`: [`ST_MMRS`],
    /// [`ST_ALIAS_MMRS`]): per MMR, per row template, the sites.
    pub writes: BTreeMap<u8, BTreeMap<&'static str, u32>>,
    /// Reads through a status MMR likewise.
    pub reads: BTreeMap<u8, BTreeMap<&'static str, u32>>,
    /// The bits a constant decides through a status MMR (an `AND`/`OR`/`XOR` constant, or a `MOV` of a constant to the
    /// whole register): per (MMR, bit), the sites that leave it set, cleared and toggled.
    pub masked: BTreeMap<(u8, u8), (u32, u32, u32)>,
}

/// The status-register census of `reach` (its sites in run-time address order, so the `NOP`s after a `BSET`/`BCLR`
/// are the instructions that follow it).
#[must_use]
pub fn status_census(reach: &Reach) -> StatusCensus {
    let mut c = StatusCensus::default();
    for (&a, site) in &reach.sites {
        let i = site.insn;
        let (Some(row), Some(k)) = (i.row(), i.known()) else {
            continue;
        };
        // BSET/BCLR k4, STx_55
        let st = row
            .syntax
            .strip_prefix("BSET {k}, ST")
            .map(|r| (r, true))
            .or_else(|| row.syntax.strip_prefix("BCLR {k}, ST").map(|r| (r, false)));
        if let Some((r, set)) = st
            && let Some(reg) = r.strip_suffix("_55").and_then(|d| d.parse::<u8>().ok())
            && let Some((bit, _)) = i.field(b'k')
        {
            let nops = nops_after(reach, a.wrapping_add(u32::from(i.len)));
            let u = c.bits.entry((reg, bit as u8)).or_default();
            if set {
                u.sets += 1;
                *u.set_nops.entry(nops).or_default() += 1;
            } else {
                u.clears += 1;
                *u.clear_nops.entry(nops).or_default() += 1;
            }
            continue;
        }
        // an access through a status MMR
        let Some(m) = i.mem_byte() else { continue };
        let MemMode::Direct(d) = mem_mode(m) else { continue };
        if !k.quals.has(Qual::Mmap) || !(ST_MMRS.contains(&d) || ST_ALIAS_MMRS.contains(&d)) {
            continue;
        }
        let written = mem_written(&i);
        let map = if written { &mut c.writes } else { &mut c.reads };
        *map.entry(d).or_default().entry(row.syntax).or_default() += 1;
        // the constant's bits: AND clears its zeros, OR sets its ones, XOR toggles its ones, MOV writes them all
        let op = [
            "AND {k}, {M}",
            "OR {k}, {M}",
            "XOR {k}, {M}",
            "MOV {K}, {M}",
            "MOV {k}, {M}",
        ]
        .iter()
        .position(|t| *t == row.syntax);
        let value = i
            .field(b'k')
            .map(|(v, _)| v)
            .or_else(|| i.field(b'K').map(|(v, w)| ngfxe_isa_c55x::field::sext(v, w) as u32));
        if let (Some(op), Some(v)) = (op, value) {
            for bit in 0..16u8 {
                let one = v >> bit & 1 == 1;
                let e = c.masked.entry((d, bit));
                match (op, one) {
                    (0 | 3 | 4, false) => e.or_default().1 += 1,
                    (1 | 3 | 4, true) => e.or_default().0 += 1,
                    (2, true) => e.or_default().2 += 1,
                    _ => {}
                }
            }
        }
    }
    c
}

/// The `NOP`s that follow at `a`, in a row (at most 8).
fn nops_after(reach: &Reach, mut a: u32) -> u8 {
    let mut n = 0u8;
    while n < 8
        && let Some(s) = reach.sites.get(&a)
        && s.insn.row().is_some_and(|r| r.syntax == "NOP")
    {
        n += 1;
        a = a.wrapping_add(u32::from(s.insn.len));
    }
    n
}

/// Whether DSP I/O word `p` is one of the CTSI's ports: its MCU address ([`mcu_of_port`]) falls in the block map's
/// CTSI ([`block_of`]), `0x8000`–`0x8096` as the DSP sees them.
fn is_ctsi(p: u16) -> bool {
    block_of(mcu_of_port(p)).is_some_and(|(name, _)| name == "CTSI")
}

/// What one live vector's handler touches in the CTSI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsrCtsi {
    /// The vector.
    pub vector: u8,
    /// Its handler.
    pub target: u32,
    /// The instructions of the handler and its callees `depth` deep.
    pub sites: usize,
    /// The CTSI ports among their accesses.
    pub ports: BTreeMap<u16, PortUse>,
    /// Port accesses among them the census could not resolve: reads, writes.
    pub unresolved: (u32, u32),
}

/// For each live vector (`ngfxe-fw-mcu::dsp::VectorClass::Live`), the CTSI ports its handler's code and its callees
/// `depth` calls deep read and write (the open question: which CTSI group feeds which vector).
#[must_use]
pub fn isr_ctsi(
    program: &ngfxe_fw_mcu::dsp::Program<'_>,
    vectors: &[ngfxe_fw_mcu::dsp::Vector],
    depth: usize,
) -> Vec<IsrCtsi> {
    vectors
        .iter()
        .filter(|v| v.class == ngfxe_fw_mcu::dsp::VectorClass::Live)
        .map(|v| {
            let reach = super::descent::descend_calls(program, &[v.target], &super::descent::Options::LEAD3, depth);
            let c = census(&reach.in_flash_order());
            IsrCtsi {
                vector: v.index,
                target: v.target,
                sites: reach.instructions(),
                ports: c.ports.into_iter().filter(|(p, _)| is_ctsi(*p)).collect(),
                unresolved: c.unresolved,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::is_ctsi;

    /// The CTSI's ports as the block map gives them are the DSP's `0x8000`–`0x8096`, every port tried.
    #[test]
    fn the_ctsi_ports_are_the_block_maps() {
        for p in 0..=u16::MAX {
            assert_eq!(is_ctsi(p), (0x8000..0x8097).contains(&p), "{p:#06X}");
        }
    }
}
