// SPDX-License-Identifier: MPL-2.0

//! The packet's rules: the qualifier rules (`mmap()`, `readport()` and `writeport()`, `linear()` and
//! `circular()`), an MMR through a soft-dual's operand (`L3-SD-UNDECIDED`, `L3-SD-XMEM-MMR`, `L3-SD-YMEM-MMR`), the
//! reserved bits a later manual uses (`R2-LATER-FORMS`), the writers of SP and SSP (§2.2's pairing rule), a decode's
//! stop; a packet's members, a qualifier row's qualifier, a field.

use super::*;
use crate::table::ROWS;

impl Reference {
    /// The qualifier rules (SPRU375G pp. 5-87, 5-175, 5-213, 5-328): `mmap()` qualifies an Smem or Lmem operand,
    /// not a byte load or store; `readport()`/`writeport()` a word Smem or a dual operand, not `delay()` and not an
    /// instruction with an addressing extension ("because of the extension ... cannot be executed with these operand
    /// qualifiers"); `linear()`/`circular()` an indirect operand (checked again when the operands resolve).
    pub(super) fn qualifier_legal(&self, a: &RawInsn, q: u16, pc: u32) -> Result<(), Stop> {
        let row = a.row.0;
        let plan = sem::plan(row);
        let illegal = |what: &'static str| Err(Stop::Illegal { pc, what });
        match q {
            220 if plan.smem.is_none() => illegal("mmap() on an instruction with no Smem or Lmem operand"),
            220 if matches!(row, 292 | 293 | 300 | 301 | 313 | 314) => illegal("mmap() on a byte load or store"),
            221 | 222 if plan.smem.is_none() && plan.dual.is_none() => {
                illegal("readport()/writeport() on an instruction with no Smem, Xmem or Ymem operand")
            }
            221 | 222 if matches!(row, 233 | 239) => illegal("readport()/writeport() on delay()"),
            221 | 222 if a.len > self.dec.layout(row).len => {
                illegal("readport()/writeport() on an instruction with an addressing extension")
            }
            223 | 224 if plan.smem.is_none() && plan.dual.is_none() && plan.cmem.is_none() => {
                illegal("linear() or circular() on an instruction with no memory operand")
            }
            _ => Ok(()),
        }
    }
}

/// `L3-SD-UNDECIDED` (8), `L3-SD-XMEM-MMR` and `L3-SD-YMEM-MMR`: an MMR reached through a soft-dual packet's Xmem or
/// Ymem (a memory second's packet). Which buses a Lead3 soft-dual's operands take is open -- the register reads US
/// 6,658,578 §5.7 and Table 47 as assigning them by the pair's classes, not as revision 2's dual instructions \[R\] --
/// and revision 2's buses that carry a dual read's Ymem and a dual write's Xmem cannot reach the MMRs (SPRU371F Table
/// 6-20 \[C\]). Both readings give the first member's Xmem read the D bus, which reaches them: its word read goes
/// through (`L3-SD-XMEM-MMR`) \[D\], its write stops once the member ran ([`soft_mmr_done`]). Both give the second
/// member's Ymem read the C bus, which reaches none: its word read is a bus error, which the packet goes on from
/// (`L3-SD-YMEM-MMR`) \[D\], its write stops too. A long word stops \[U\]. An operand reaches a word when its member
/// accesses it: a word or long-word operand, when the member's execute stage runs; `mar(Smem)`'s address alone reaches
/// nothing \[S\]. A MAR second's first reads its operand as the row alone does, MMRs included (`L3-SD-MAR`).
pub(super) fn soft_mmr(cfg: &Config, first: bool, m: &Member, ops: &mut Ops, pc: u32) -> Result<(), Stop> {
    let access = sem::plan(m.insn.row.0).smem;
    if m.soft.is_none() || !matches!(access, Some(Access::Word | Access::Long)) || !soft_at_mmr(cfg, m, ops) {
        return Ok(());
    }
    if access == Some(Access::Word) {
        ops.bus_error = !first;
        return Ok(());
    }
    // a long word's two words are both MMRs or neither: the block's bounds (00h, 60h) are even
    Err(Stop::Unspecified {
        pc,
        what: "an MMR's long word reached through a soft-dual packet's Xmem or Ymem: which buses its operands take \
               is open (L3-SD-UNDECIDED (8))",
    })
}

/// After a soft-dual's member ran with its Xmem or Ymem at an MMR: a write there stops, its bus open (the Xmem's: the E
/// bus by US 6,658,578, the F bus, which reaches none, by revision 2's dual writes) \[U\]; a Ymem's word read, a
/// soft-dual's or a dual instruction's, raises the bus-error interrupt, IFR1's bit 8 (SPRU371F Figure 2-13), and sets
/// ST3_55's CBERR where the model has it (§2.10.4.4).
pub(super) fn soft_mmr_done(cfg: &Config, m: &Member, ops: &Ops, log: &mut Log, pc: u32) -> Result<(), Stop> {
    if m.soft.is_some() && log.mmr_write && soft_at_mmr(cfg, m, ops) {
        return Err(Stop::Unspecified {
            pc,
            what: "an MMR written through a soft-dual packet's Xmem or Ymem: the bus it takes is open (L3-SD-UNDECIDED \
                   (8))",
        });
    }
    if log.bus_error.get() {
        log.regs.push(Wr {
            reg: Reg::Ifr(1),
            mask: BERRINTF,
            value: BERRINTF,
            phase: Phase::X,
        });
        if let Some((r, b)) = place(cfg.model, Flag::Cberr) {
            log.regs.push(Wr {
                reg: Reg::St(r as u8),
                mask: 1 << b,
                value: 1 << b,
                phase: Phase::X,
            });
        }
    }
    Ok(())
}

/// IFR1's bus-error flag, vector 24's (SPRU371F Figure 2-13).
pub(super) const BERRINTF: u64 = 1 << 8;

/// Whether a soft-dual member's operand is at an MMR.
fn soft_at_mmr(cfg: &Config, m: &Member, ops: &Ops) -> bool {
    m.soft.is_some()
        && matches!(ops.smem.map(|o| o.target),
            Some(Target::Data(a)) if crate::model::ctx::mmr_offset(cfg, a).is_some())
}

pub(super) fn member(i: RawInsn, soft: Option<(u8, u8)>) -> Member {
    Member {
        insn: i,
        soft,
        ad: true,
        x: true,
    }
}

pub(super) fn vec_of(i: RawInsn, soft: Option<(u8, u8)>) -> Vec<Member> {
    alloc::vec![member(i, soft)]
}

/// The qualifier a qualifier row sets.
pub(super) fn qualifier(row: u16) -> Qual {
    let mut q = Qual::default();
    match row {
        220 => q.mmap = true,
        221 => q.port = true,
        222 => {
            q.port = true;
            q.port_write = true;
        }
        223 => q.linear = true,
        _ => q.circular = true,
    }
    q
}

/// The reserved bits of `row`'s byte `i`: the `x` of its pattern.
#[must_use]
pub fn reserved_bits(row: u16, i: usize) -> u8 {
    let pattern = ROWS[usize::from(row) - 1].pat.split(' ').nth(i).unwrap_or("");
    pattern.bytes().fold(0, |m, c| m << 1 | u8::from(c == b'x'))
}

/// Does a packet, whose bytes are `bytes`, hold an instruction of [`LATER_FORMS`] with a reserved bit set? Of a
/// soft-dual packet only the MAR row can be one (the MAC with a `delay(Smem)` is no member of either class): its byte 1
/// is the packet's last byte, and its last byte has no reserved bit.
pub(super) fn later_form(packet: &Packet, bytes: &[u8]) -> bool {
    let set = |i: &RawInsn, b: &[u8]| {
        LATER_FORMS.contains(&i.row.0) && b.iter().enumerate().any(|(n, b)| b & reserved_bits(i.row.0, n) != 0)
    };
    match packet {
        Packet::One(a) => set(a, bytes),
        Packet::Two(a, b, _) => set(a, bytes) || set(b, &bytes[usize::from(a.len)..]),
        Packet::SoftDual(a, b, SoftClass::Mar) => set(b, &[0, bytes[usize::from(a.len) + 2]]),
        Packet::SoftDual(..) | Packet::Stop(_) | Packet::Illegal(_) => false,
    }
}

/// A field's value (0 when absent).
pub(super) fn field(i: &RawInsn, s: Sym) -> u32 {
    i.fields.as_slice().iter().find(|(x, _)| *x == s).map_or(0, |(_, v)| *v)
}

/// Does `i` write SP or SSP (the pairing rule of §2.2)? The rows that name SP or SSP, and the extended-register rows
/// whose xdst field (XDDD) names XSP or XSSP -- `xdst = popboth()`, `xdst = xsrc`, `XAdst = mar(Smem)`, `XAdst =
/// dbl(Lmem)`: XSP is SPH:SP and XSSP SPH:SSP (SPRU371F Table 2-8), so their load modifies SP or SSP (the pair
/// differential at scale 2 pairs `xdst = xsrc` into XSP with a pop).
pub(super) fn writes_sp(i: &RawInsn) -> bool {
    matches!(i.row.0, 99 | 109 | 110 | 152 | 159 | 267 | 268)
        || (matches!(i.row.0, 106 | 212 | 354 | 363)
            && matches!(regs::xcode(field(i, Sym::Xddd)), regs::XReg::Xsp | regs::XReg::Xssp))
}

pub(super) fn decode_stop(pc: u32, d: RawDecode) -> Stop {
    match d {
        RawDecode::Unknown { head, first16 } => Stop::Unknown { pc, head, first16 },
        RawDecode::Ambiguous { rows } => Stop::Ambiguous { pc, rows },
        RawDecode::Delta { row } => Stop::Delta { pc, row },
        RawDecode::Truncated | RawDecode::Insn(_) | RawDecode::SoftDual { .. } => Stop::Unspecified {
            pc,
            what: "a packet that does not decode",
        },
    }
}
