// SPDX-License-Identifier: MPL-2.0

//! The status registers ST0..ST3, one per-bit table per page model.
//!
//! - **`Rev2`** — SPRU371F Figure 2-16 (p. 2-38) and §§2.10.1-2.10.4 \[C\]: ST0_55, ST1_55, ST2_55, ST3_55.
//! - **`Lead3Mdp`** — the delta register's per-bit table (`ngfxe_c55x_deltas::STATUS_BITS`), the single home both sides
//!   take the Lead3's layout from. Where the firmware places a bit, the register names it \[D\]: ST0 TC1 9, TC2 10,
//!   ACOV0 12, ACOV1 13 (`L3-ST0-LAYOUT`); ST1 SXMD 0, CPL 8, ARMS 9, INTM 10 (`L3-ST1-LAYOUT`, `L3-INTM-BIT10`); ST3
//!   bits 0-1 the idle handshake's requests (`L3-IDLE-HANDSHAKE`); CDPLC and ARnLC in ST2. Where the firmware is
//!   silent the register reads revision 2's bit at revision 2's position \[U\] (ACOV2/ACOV3 \[S\]), and this table
//!   follows it. ST1 bits 1-6 are the arithmetic modes in US 6,658,578 Table 22's order (SATD 1, M40 2, FRCT 3, RDM 4,
//!   SMUL 5, SATA 6) \[R\] — this reference's reading first, the register's own \[S\] (`L3-ST1-LAYOUT`): the patent's
//!   layout agrees with every position the firmware fixes, and each of its mode names fits the firmware's use of the
//!   bit. RDM's and SATA's revision-2 positions (ST2 bit 10, ST3 bit 5), which the register calls vacated, are plain
//!   storage, as are its other vacated (ST1 14 and 11, ST2 15) and latched (ST3 8 and 7) positions \[S: a latch
//!   returns what it wrote\].
//!
//! A flag a layout lacks reads as 0 and ignores writes: `Lead3Mdp` has no C54CM (ST1 bit 5 "is not C54CM",
//! `L3-ST1-BIT5`), no ASM, SST, SMUL's revision-2 place, CBERR; `Rev2` has no idle requests.

use crate::shared::{MachineState, PageModel};

/// A named status flag (or field) of either layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // the manuals' names
pub enum Flag {
    /// ACOV0..ACOV3.
    Acov(u8),
    Carry,
    Tc1,
    Tc2,
    Braf,
    Cpl,
    Xf,
    Hm,
    Intm,
    M40,
    Satd,
    Sxmd,
    C16,
    Frct,
    C54cm,
    Arms,
    Dbgm,
    Eallow,
    Rdm,
    Cdplc,
    /// AR0LC..AR7LC.
    Arlc(u8),
    Cafrz,
    Caen,
    Caclr,
    Hint,
    Cberr,
    Mpnmc,
    Sata,
    Clkoff,
    Smul,
    Sst,
    /// `Lead3Mdp` only: the idle handshake's requests 0 and 1 (ST3 bits 0-1, `L3-IDLE-HANDSHAKE`), which MMR 0x37
    /// acknowledges.
    IdleReq(u8),
}

/// Where `flag` lives under `model`: (register 0..=3, bit), or `None` when the layout has no such bit.
#[must_use]
pub fn place(model: PageModel, flag: Flag) -> Option<(usize, u8)> {
    match model {
        PageModel::Rev2 => rev2(flag),
        PageModel::Lead3Mdp => lead3(flag),
    }
}

/// A status flag of `st` under `model` (0 when the layout lacks it).
#[must_use]
pub fn flag(model: PageModel, st: &MachineState, f: Flag) -> bool {
    place(model, f).is_some_and(|(r, b)| st.st[r] >> b & 1 == 1)
}

/// Sets a status flag of `st` under `model` (no effect when the layout lacks it).
pub fn set_flag(model: PageModel, st: &mut MachineState, f: Flag, on: bool) {
    if let Some((r, b)) = place(model, f) {
        if on {
            st.st[r] |= 1 << b;
        } else {
            st.st[r] &= !(1 << b);
        }
    }
}

/// SPRU371F Figure 2-16 (p. 2-38) \[C\].
fn rev2(flag: Flag) -> Option<(usize, u8)> {
    Some(match flag {
        Flag::Acov(2) => (0, 15),
        Flag::Acov(3) => (0, 14),
        Flag::Tc1 => (0, 13),
        Flag::Tc2 => (0, 12),
        Flag::Carry => (0, 11),
        Flag::Acov(0) => (0, 10),
        Flag::Acov(1) => (0, 9),
        Flag::Braf => (1, 15),
        Flag::Cpl => (1, 14),
        Flag::Xf => (1, 13),
        Flag::Hm => (1, 12),
        Flag::Intm => (1, 11),
        Flag::M40 => (1, 10),
        Flag::Satd => (1, 9),
        Flag::Sxmd => (1, 8),
        Flag::C16 => (1, 7),
        Flag::Frct => (1, 6),
        Flag::C54cm => (1, 5),
        Flag::Arms => (2, 15),
        Flag::Dbgm => (2, 12),
        Flag::Eallow => (2, 11),
        Flag::Rdm => (2, 10),
        Flag::Cdplc => (2, 8),
        Flag::Arlc(n) if n < 8 => (2, n),
        Flag::Cafrz => (3, 15),
        Flag::Caen => (3, 14),
        Flag::Caclr => (3, 13),
        Flag::Hint => (3, 12),
        Flag::Cberr => (3, 7),
        Flag::Mpnmc => (3, 6),
        Flag::Sata => (3, 5),
        Flag::Clkoff => (3, 2),
        Flag::Smul => (3, 1),
        Flag::Sst => (3, 0),
        _ => return None,
    })
}

/// The Lead3's layout: the delta register's table, the mode bits in the patent's order (see the module notes).
fn lead3(flag: Flag) -> Option<(usize, u8)> {
    Some(match flag {
        // ST0_55 (L3-ST0-LAYOUT)
        Flag::Acov(2) => (0, 15),
        Flag::Acov(3) => (0, 14),
        Flag::Acov(1) => (0, 13),
        Flag::Acov(0) => (0, 12),
        Flag::Carry => (0, 11),
        Flag::Tc2 => (0, 10),
        Flag::Tc1 => (0, 9),
        // ST1_55 (L3-ST1-LAYOUT, L3-INTM-BIT10)
        Flag::Braf => (1, 15),
        Flag::Xf => (1, 13),
        Flag::Hm => (1, 12),
        Flag::Intm => (1, 10),
        Flag::Arms => (1, 9),
        Flag::Cpl => (1, 8),
        Flag::C16 => (1, 7),
        Flag::Sata => (1, 6),
        Flag::Smul => (1, 5),
        Flag::Rdm => (1, 4),
        Flag::Frct => (1, 3),
        Flag::M40 => (1, 2),
        Flag::Satd => (1, 1),
        Flag::Sxmd => (1, 0),
        // ST2_55
        Flag::Dbgm => (2, 12),
        Flag::Eallow => (2, 11),
        Flag::Cdplc => (2, 8),
        Flag::Arlc(n) if n < 8 => (2, n),
        // ST3_55 (L3-IDLE-HANDSHAKE, L3-CACLR-ACK)
        Flag::Cafrz => (3, 15),
        Flag::Caen => (3, 14),
        Flag::Caclr => (3, 13),
        Flag::Hint => (3, 12),
        Flag::Mpnmc => (3, 6),
        Flag::Clkoff => (3, 2),
        Flag::IdleReq(n) if n < 2 => (3, n),
        _ => return None,
    })
}

/// The mask of the bits of ST`reg` a write instruction (an MMR store, a load, a pop) may change under `model`; the
/// other bits keep their value. Read-only and reserved bits, INTM (only `bit(ST1, k4)`, interrupts, `intr`, `reset`
/// and `return_int` change it, SPRU371F §2.10.2.8 \[C\]) and DBGM ("writes to ST2_55 do not affect DBGM", §2.10.3.4
/// \[C\]) are excluded; CBERR (clear-only) is the caller's. Both page models share revision 2's reserved bits (the
/// register reads them so, \[U\] for the Lead3).
#[must_use]
pub fn writable(model: PageModel, reg: usize) -> u16 {
    let mut m: u16 = match reg {
        // ST0 and ST1: every bit (ST0's DP field aliases DP 15-7)
        0 | 1 => 0xFFFF,
        // ST2_55: 14-13 read as 11b, 9 reads 0
        2 => !0x6200,
        // ST3_55: bit 3 reads 0 (R-0); bit 4 "always write 0" is R/W
        3 => !0x0008,
        _ => 0,
    };
    for f in [Flag::Intm, Flag::Dbgm] {
        if let Some((r, b)) = place(model, f)
            && r == reg
        {
            m &= !(1 << b);
        }
    }
    m
}

/// The bits a reading instruction sees as fixed values (reserved bits): (mask, value) for ST`reg`.
#[must_use]
pub fn fixed_read(_model: PageModel, reg: usize) -> (u16, u16) {
    match reg {
        2 => (0x6200, 0x6000),
        3 => (0x0008, 0),
        _ => (0, 0),
    }
}

/// ST0..ST3 after a hardware reset.
///
/// - `Rev2`: SPRU371F Figure 2-16 / Table 5-6: ST0 = TC1, TC2, CARRY; ST1 = XF, INTM, SXMD, C54CM; ST2 = DBGM and
///   the reserved 11b; ST3 = HINT, bits 11-8 = 1100b, MPNMC from the pins.
/// - `Lead3Mdp`: each flag's revision-2 reset value at its Lead3 position \[S: the register gives the positions, not
///   the values\]: ST0 = TC1, TC2, CARRY; ST1 = XF, INTM, SXMD; ST2 and ST3 as revision 2's. ST1 bit 11, which no Lead3
///   flag of the register holds, is set: US 6,658,578 names it XCND, "Conditional execution control Data", and "XCND is
///   set at reset" (§4.1.2, Table 22) \[R\], as the core sets it.
#[must_use]
pub fn hw_reset(model: PageModel, mpnmc: bool) -> [u16; 4] {
    let mut st = match model {
        PageModel::Rev2 => [0x3800, 0x2920, 0x7000, 0x1C00],
        PageModel::Lead3Mdp => [0x0E00, 0x2C01, 0x7000, 0x1C00],
    };
    if mpnmc && let Some((r, b)) = place(model, Flag::Mpnmc) {
        st[r] |= 1 << b;
    }
    st
}

/// The ST0..ST2 values the `reset` instruction forces (SPRU375G Table 5-5, pp. 5-414..5-416): the hardware-reset
/// values (under `Lead3Mdp`, Table 5-5's values at the Lead3 positions, which are the same words).
#[must_use]
pub fn sw_reset(model: PageModel) -> [u16; 3] {
    let h = hw_reset(model, false);
    [h[0], h[1], h[2]]
}

/// The bits of each ST register that read as 0 and ignore writes at a protected alias (SPRU371F Figure 2-16's
/// highlighted bits): ST0 ACOV2, ACOV3, TC1; ST1 M40, C54CM; ST3 CAFRZ, CAEN, CACLR, HINT, CBERR, SATA. `Rev2` only:
/// the Lead3's aliases are plain views (`L3-ALIAS-OPEN`, the register's default `AliasProtect::None`).
#[must_use]
pub fn protected_mask(model: PageModel, reg: usize) -> u16 {
    if model == PageModel::Lead3Mdp {
        return 0;
    }
    match reg {
        0 => 0xE000,
        1 => 0x0420,
        3 => 0xF0A0,
        _ => 0,
    }
}

/// The ASM field of ST1_55 (bits 4-0, `Rev2` only).
pub const ASM_MASK: u16 = 0x001F;

/// The DP field of ST0 (bits 8-0), the image of DP bits 15-7 (both layouts).
pub const DP_FIELD: u16 = 0x01FF;
