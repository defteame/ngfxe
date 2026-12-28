// SPDX-License-Identifier: MPL-2.0

//! The memory-mapped registers: word offsets 0x00-0x5F of main data page 0 (SPRU371F Table 2-2, pp. 2-4..2-8 \[C\]),
//! or of every main data page under the `mmr_every_page` knob (US 6,658,578 §1.5.12 \[R\], the `Lead3Mdp` default).
//!
//! **`Lead3Mdp`** takes revision 2's map with the delta register's rows: 0x2B is MDP (DPH's address), 0x2C MDP05 and
//! 0x2D MDP67 (`L3-MMR-2C`, `L3-MMR-2D`; SPRS076O Table 3-9 \[C\]); 0x37 a read-only word whose bits 0, 1 and 13 follow
//! ST3's once the UPP has acted on them (`L3-MMR-37`: the idle handshake and the cache clear, acted on at once,
//! `Lead3Acks::Immediate` \[S\]; its other bits read 0 \[S\]; a write changes nothing \[S\] — the firmware does write
//! it: the compiled handlers that save the MMRs 0x20–0x43 with `PSH dbl(*AR0-)` restore them with `POP dbl(*AR0+)`,
//! 0x36/0x37 among them (A 04.08 vectors 2, 10 and 13, every build; found by the trace replay), so a write does not
//! stop); the aliases 0x06, 0x07 and 0x1D plain views of ST0, ST1 and ST3 (`L3-ALIAS-OPEN`, `AliasProtect::None`). ST2
//! is at 0x4B: the firmware writes it there 32 times with a constant, the circular-mode words among them \[C\], which
//! the patent's Table 13 (SSP at 0x4B, ST2 at 0x4C) contradicts. The Lead3 has no SPH and no CDPH (its stacks are in
//! page 0 and CDP pages through MDP), so 0x4E and 0x4F name no register: they read 0 and a write stops, with revision
//! 2's reserved block 0x50-0x5F (`L3-MMR-RSVD` \[S\]: the adaptive multi-rate's channel activation walks data words
//! 0x00-0x70 through a table pointer not yet set \[C\]). 0x05, which the patent's Table 13 reserves for test (US
//! 6,658,578 \[R\]; SPRU371F Table 2-2 reserves it too \[C\]), reads 0 and a write stops as an unknown MMR (`L3-MMR-05`
//! \[S\]): the speech encoder's reset copies words 0x00-0x09 through a table pointer still 0, and the value it reads
//! there is overwritten before anything uses it \[D\]; no reached code writes it. 0x1F, which Table 2-2 reserves
//! (SPRU371F \[C\]), reads 0 and a write stops alike (`L3-MMR-1F` \[S\]): the enhanced full rate's speech code moves a
//! pointer a row down with a multiply whose product it never uses, its reads walking MMRs 0x25-0x00 \[D\].
//!
//! **`Rev2`**'s reserved words, 0x05, 0x1F, 0x2C, 0x2D and 0x50-0x5F (SPRU371F Table 2-2 \[C\]), read 0 and a write
//! stops as `UnknownMmr` (`R2-MMR-RSVD` \[S\]): the rate converter of an OMAP phone's sound moves CDP with a multiply
//! whose product it never uses, its other operand a pointer that holds a small number \[C\].
//!
//! 0x1E is XPC in both, a byte stored for C54x code (SPRU371F Table 2-2 \[C\]).

use crate::model::regs::Reg;
use crate::model::status::{self, ASM_MASK};
use crate::shared::{MachineState, PageModel};

/// A memory-mapped register: which register (part) an offset reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mmr {
    /// A whole 16-bit (or narrower) register.
    Whole(Reg),
    /// A 16-bit field of a wider register: the register and the field's first bit.
    Part(Reg, u8),
    /// ST`n` at its native address.
    St(u8),
    /// ST`n` at its protected alias (`Rev2`: 0x06, 0x07, 0x1D).
    StProtected(u8),
    /// `Lead3Mdp` 0x37: the acknowledgement word (read-only).
    IdleAck,
    /// `Lead3Mdp` 0x05: a word reserved for test, with no register behind it: a read returns 0 and a write stops as
    /// an unknown MMR (`L3-MMR-05` \[S\]).
    ReservedForTest,
    /// `Lead3Mdp` 0x1F and 0x4E-0x5F, `Rev2` 0x05, 0x1F, 0x2C, 0x2D and 0x50-0x5F: a reserved word, with no register
    /// behind it: a read returns 0 and a write stops as an unknown MMR (`L3-MMR-1F`, `L3-MMR-RSVD`, `R2-MMR-RSVD`
    /// \[S\]).
    Reserved,
}

/// The register at word offset `off` (0x00..=0x5F) under `model`, or `None` (stop: an unknown MMR).
#[must_use]
pub fn lookup(model: PageModel, off: u8) -> Option<Mmr> {
    use Mmr::{Part, St, StProtected, Whole};
    let common = match off {
        0x00 => Some(Whole(Reg::Ier(0))),
        0x01 => Some(Whole(Reg::Ifr(0))),
        0x08 => Some(Part(Reg::Ac(0), 0)),
        0x09 => Some(Part(Reg::Ac(0), 16)),
        0x0A => Some(Part(Reg::Ac(0), 32)),
        0x0B => Some(Part(Reg::Ac(1), 0)),
        0x0C => Some(Part(Reg::Ac(1), 16)),
        0x0D => Some(Part(Reg::Ac(1), 32)),
        0x0E => Some(Whole(Reg::T(3))),
        0x0F => Some(Whole(Reg::Trn(0))),
        0x10..=0x17 => Some(Whole(Reg::Ar(off - 0x10))),
        0x18 => Some(Whole(Reg::Sp)),
        0x19 => Some(Whole(Reg::Bk(0))),
        0x1A => Some(Whole(Reg::Brc0)),
        0x1B => Some(Part(Reg::Rsa(0), 0)),
        0x1C => Some(Part(Reg::Rea(0), 0)),
        // XPC, kept for C54x code's program counter extension (SPRU371F Table 2-2) [C]: a stored byte, as the core
        // keeps it
        0x1E => Some(Whole(Reg::Xpc)),
        0x20..=0x23 => Some(Whole(Reg::T(off - 0x20))),
        0x24 => Some(Part(Reg::Ac(2), 0)),
        0x25 => Some(Part(Reg::Ac(2), 16)),
        0x26 => Some(Part(Reg::Ac(2), 32)),
        0x27 => Some(Whole(Reg::Cdp)),
        0x28 => Some(Part(Reg::Ac(3), 0)),
        0x29 => Some(Part(Reg::Ac(3), 16)),
        0x2A => Some(Part(Reg::Ac(3), 32)),
        0x2B => Some(Whole(Reg::Dph)),
        0x2E => Some(Whole(Reg::Dp)),
        0x2F => Some(Whole(Reg::Pdp)),
        0x30 => Some(Whole(Reg::Bk(1))),
        0x31 => Some(Whole(Reg::Bk(2))),
        0x32..=0x36 => Some(Whole(Reg::Bsa(off - 0x32))),
        0x38 => Some(Whole(Reg::Trn(1))),
        0x39 => Some(Whole(Reg::Brc1)),
        0x3A => Some(Whole(Reg::Brs1)),
        0x3B => Some(Whole(Reg::Csr)),
        0x3C => Some(Part(Reg::Rsa(0), 16)),
        0x3D => Some(Part(Reg::Rsa(0), 0)),
        0x3E => Some(Part(Reg::Rea(0), 16)),
        0x3F => Some(Part(Reg::Rea(0), 0)),
        0x40 => Some(Part(Reg::Rsa(1), 16)),
        0x41 => Some(Part(Reg::Rsa(1), 0)),
        0x42 => Some(Part(Reg::Rea(1), 16)),
        0x43 => Some(Part(Reg::Rea(1), 0)),
        0x44 => Some(Whole(Reg::Rptc)),
        0x45 => Some(Whole(Reg::Ier(1))),
        0x46 => Some(Whole(Reg::Ifr(1))),
        0x47 => Some(Whole(Reg::Dbier(0))),
        0x48 => Some(Whole(Reg::Dbier(1))),
        0x49 => Some(Whole(Reg::Ivpd)),
        0x4A => Some(Whole(Reg::Ivph)),
        _ => None,
    };
    if common.is_some() {
        return common;
    }
    match model {
        PageModel::Rev2 => match off {
            0x02 => Some(St(0)),
            0x03 => Some(St(1)),
            0x04 => Some(St(3)),
            0x06 => Some(StProtected(0)),
            0x07 => Some(StProtected(1)),
            0x1D => Some(StProtected(3)),
            0x37 => Some(Whole(Reg::Latch)),
            0x4B => Some(St(2)),
            0x4C => Some(Whole(Reg::Ssp)),
            0x4D => Some(Whole(Reg::Sp)),
            0x4E => Some(Whole(Reg::Sph)),
            0x4F => Some(Whole(Reg::Cdph)),
            // reserved (SPRU371F Table 2-2) [C]: they read 0 [S], a write stops (`R2-MMR-RSVD`)
            0x05 | 0x1F | 0x2C | 0x2D | 0x50..=0x5F => Some(Mmr::Reserved),
            _ => None,
        },
        PageModel::Lead3Mdp => match off {
            // revision 2's addresses, which the register's table gives [U] and the firmware never uses
            0x02 | 0x06 => Some(St(0)),
            0x03 | 0x07 => Some(St(1)),
            0x04 | 0x1D => Some(St(3)),
            // reserved for test (US 6,658,578 Table 13) [R]: it reads 0 [S], a write stops (`L3-MMR-05`)
            0x05 => Some(Mmr::ReservedForTest),
            // reserved (SPRU371F Table 2-2) [C]; no SPH, no CDPH: they read 0 [S], a write stops (`L3-MMR-1F`,
            // `L3-MMR-RSVD`)
            0x1F | 0x4E | 0x4F | 0x50..=0x5F => Some(Mmr::Reserved),
            0x2C => Some(Whole(Reg::Mdp05)),
            0x2D => Some(Whole(Reg::Mdp67)),
            0x37 => Some(Mmr::IdleAck),
            0x4B => Some(St(2)),
            0x4C => Some(Whole(Reg::Ssp)),
            0x4D => Some(Whole(Reg::Sp)),
            _ => None,
        },
    }
}

/// The bits of a whole register an MMR write reaches (reserved bits read 0 and ignore writes: IER0/IFR0/DBIER0 bits
/// 1-0, SPRU371F Figures 2-12..2-14).
fn write_mask(r: Reg) -> u64 {
    match r {
        Reg::Ier(0) | Reg::Ifr(0) | Reg::Dbier(0) => 0xFFFC,
        _ => r.full(),
    }
}

/// A read of offset `off` through the MMR map: the 16-bit value, or `None` for an unknown MMR.
#[must_use]
pub fn read(st: &MachineState, model: PageModel, off: u8) -> Option<u16> {
    Some(match lookup(model, off)? {
        Mmr::Whole(r) => (crate::model::regs::get(st, r) & write_mask(r)) as u16,
        Mmr::Part(r, lo) => {
            let v = crate::model::regs::get(st, r) >> lo;
            // the 8 guard bits and the 8 MSBs of a 24-bit register read in bits 7-0, 0 above [S]
            let width = r.width().saturating_sub(u32::from(lo)).min(16);
            (v & ((1u64 << width) - 1)) as u16
        }
        Mmr::St(n) => st_read(st, model, usize::from(n)),
        Mmr::StProtected(n) => st_read(st, model, usize::from(n)) & !status::protected_mask(model, usize::from(n)),
        Mmr::IdleAck => (st.st[3] & ACK_CACLR) | u16::from(st.idle_ack & 0x3),
        // `L3-MMR-05`, `L3-MMR-1F`, `L3-MMR-RSVD`, `R2-MMR-RSVD` [S]: the firmware's reads never use the value
        Mmr::ReservedForTest | Mmr::Reserved => 0,
    })
}

/// ST3's cache-clear bit (13), which 0x37 acknowledges under `Lead3Mdp` (`L3-CACLR-ACK`).
const ACK_CACLR: u16 = 0x2000;

/// ST`n` as a reading instruction sees it.
#[must_use]
pub fn st_read(st: &MachineState, model: PageModel, n: usize) -> u16 {
    let (m, v) = status::fixed_read(model, n);
    (st.st[n] & !m) | v
}

/// One register-field write: `reg`'s bits under `mask` become `value`'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldWrite {
    /// The register.
    pub reg: Reg,
    /// The bits written.
    pub mask: u64,
    /// Their new values (under `mask`).
    pub value: u64,
}

/// Why an MMR store cannot happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// No register at the offset (a reserved word's too, which a read finds 0: `L3-MMR-05`, `R2-MMR-RSVD`).
    Unknown,
    /// A read-only word (`Lead3Mdp` 0x37).
    ReadOnly,
}

/// The register writes a 16-bit store of `v` to offset `off` makes. `st` is the state the store sees (for the
/// write-1-to-clear flags and the clear-only bits). The side effects that follow a register (T2 and ASM, BRC1 and
/// BRS1, ST0's DP field) are the caller's.
///
/// # Errors
/// An unknown MMR (`Lead3Mdp` 0x05 among them, `L3-MMR-05`); a read-only one.
pub fn write(st: &MachineState, model: PageModel, off: u8, v: u16) -> Result<alloc::vec::Vec<FieldWrite>, WriteError> {
    let v = u64::from(v);
    let mut out = alloc::vec::Vec::new();
    match lookup(model, off).ok_or(WriteError::Unknown)? {
        Mmr::Whole(r @ Reg::Ifr(_)) => {
            // write 1 to clear (SPRU371F §2.8.2)
            let m = write_mask(r);
            let old = crate::model::regs::get(st, r);
            out.push(FieldWrite {
                reg: r,
                mask: m,
                value: old & !v & m,
            });
        }
        Mmr::Whole(r) => out.push(FieldWrite {
            reg: r,
            mask: write_mask(r),
            value: v,
        }),
        Mmr::Part(r, lo) => {
            let width = r.width().saturating_sub(u32::from(lo)).min(16);
            let m = ((1u64 << width) - 1) << lo;
            out.push(FieldWrite {
                reg: r,
                mask: m,
                value: (v << lo) & m,
            });
        }
        Mmr::St(n) => out.extend(st_write(st, model, usize::from(n), v as u16, 0)),
        Mmr::StProtected(n) => {
            out.extend(st_write(
                st,
                model,
                usize::from(n),
                v as u16,
                status::protected_mask(model, usize::from(n)),
            ));
        }
        // read-only: the handlers' context restores write back what they read
        Mmr::IdleAck => {}
        // `L3-MMR-05`, `L3-MMR-1F`, `L3-MMR-RSVD`: no reached code writes them, so a write keeps the unknown-access
        // stop
        Mmr::ReservedForTest | Mmr::Reserved => return Err(WriteError::Unknown),
    }
    Ok(out)
}

/// The write of `v` into ST`n` by a data-moving instruction, sparing `spare` (a protected alias's bits): only the
/// writable bits change; CBERR can only be cleared; CACLR's flush completes at once [S: no cache is modelled] so it
/// stays 0.
#[must_use]
pub fn st_write(st: &MachineState, model: PageModel, n: usize, v: u16, spare: u16) -> alloc::vec::Vec<FieldWrite> {
    let mut mask = status::writable(model, n) & !spare;
    let mut value = v;
    if let Some((r, b)) = status::place(model, status::Flag::Cberr)
        && r == n
    {
        // clear-only (SPRU371F §2.10.4.4) [C]
        let keep = st.st[n] & (1 << b);
        value = (value & !(1 << b)) | (value & keep);
    }
    if let Some((r, b)) = status::place(model, status::Flag::Caclr)
        && r == n
    {
        value &= !(1 << b);
    }
    if model == PageModel::Rev2 && n == 1 && spare != 0 {
        // the protected alias of ST1 still writes ASM (SPRU371F §2.10.2.1)
        mask |= ASM_MASK;
    }
    alloc::vec![FieldWrite {
        reg: Reg::St(n as u8),
        mask: u64::from(mask),
        value: u64::from(value & mask),
    }]
}
