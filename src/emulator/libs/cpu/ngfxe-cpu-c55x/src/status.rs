// SPDX-License-Identifier: MPL-2.0

//! The status registers bit by bit, from the delta register's per-bit table ([`ngfxe_c55x_deltas::STATUS_BITS`]): for
//! each bit, revision 2's name, reset value, access and C54x-alias protection (SPRU371F Figure 2-16) \[C:doc\], and
//! the Lead3's reading (its [`Role`], name, tag and evidence). This module keeps no copy; its tables are computed from
//! those rows at compile time.
//!
//! The layouts ([`place`]) say where a [`Mode`] lives; the semantics ask for modes, never for bit numbers.
//!
//! - [`StatusLayout::Rev2`]: every mode at revision 2's position, the row whose revision-2 name is the mode's
//!   ([`Mode::name`]) \[C:doc\].
//! - [`StatusLayout::Lead3`]: the register's reading. A mode the firmware's use places (a row whose Lead3 name is the
//!   mode's) is there: `ST1_55`'s SXMD at bit 0, CPL 8, ARMS 9 and INTM 10 (`L3-ST1-LAYOUT`, `L3-INTM-BIT10`) \[D\];
//!   `ST0_55`'s TC1 at bit 9, TC2 10, ACOV0 12 and ACOV1 13 (`L3-ST0-LAYOUT`) \[D\], ACOV2 and ACOV3 at 15 and 14
//!   \[S\]; `ST2_55`'s ARnLC and CDPLC \[D/R\]; `ST3_55`'s CACLR \[D\] and CAEN \[S\]. A mode whose revision-2 row the
//!   register leaves as revision 2's ([`Role::Rev2`]) stays at revision 2's position with that row's tag, \[U\] where
//!   the firmware has not confirmed it (CARRY, C16, HM, XF, BRAF, EALLOW, DBGM, CLKOFF, MPNMC, HINT, CAFRZ). The
//!   arithmetic modes of `ST1_55` bits 1–6 are the register's \[S\] reading in US 6,658,578's order: SATD 1, M40 2,
//!   FRCT 3, RDM 4, SMUL 5, SATA 6 (`L3-ST1-LAYOUT`; the codec's known answers decide it). A mode with no known Lead3
//!   position ([`LEAD3_UNPLACED`]: C54CM, SST, CBERR) reads a fixed, tagged value and drops writes: its revision-2
//!   reset value \[S\], but C54CM reads 0 (`L3-ST1-BIT5`) \[D\].
//!
//! The positions no mode has on the Lead3 are stored and read back, with no effect: revision 2's vacated INTM and
//! CPL (`ST1_55` bits 11 and 14), ARMS (`ST2_55` bit 15), RDM (`ST2_55` bit 10) and SATA (`ST3_55` bit 5)
//! ([`Role::Vacated`]), `ST3_55` bits 7–8 ([`Role::Latched`]), and the idle handshake's requests in `ST3_55` bits 0–1
//! ([`Role::IdleRequest`], acknowledged in MMR `0x37`: [`IDLE_REQUESTS`]).
//!
//! Reset values ([`reset_value`]) are revision 2's, SPRU371F Table 5-6 \[C:doc\]. On the Lead3 a moved mode keeps its
//! revision-2 reset value at its new position \[S\]: INTM 1 at bit 10 (as every revision resets INTM), SXMD 1 at bit 0,
//! CPL 0 at bit 8, ARMS 0 at bit 9, TC1 and TC2 1 at `ST0_55` bits 9 and 10, ACOV0 and ACOV1 0 at bits 12 and 13. Every
//! other position keeps revision 2's value \[S\], so `ST1_55` bit 11, revision 2's INTM, resets to 1: also the value
//! US 6,658,578 gives the bit it names there, XCND (§4.1.2: "XCND is set at reset") \[R\] (`L3-ST1-LAYOUT`; the
//! N-version reference agrees).
//!
//! The C54x aliases `0x06`/`0x07`/`0x1D` ([`protected`]): revision 2 protects each register's highlighted bits; a
//! write there leaves them and a read there shows 0 \[C:doc\]. The Lead3's protect nothing: the firmware's
//! any-overflow test reads `ST0_55` bits 12–15 through `0x06` and clears them there (`L3-ALIAS-OPEN`) \[D\]; `0x07`
//! and `0x1D` follow the same row's hypothesis \[S\] (whether the firmware's `ST1` words through `0x07` take is \[U\]).
//! The status layout selects the protection, not the row's proposed `AliasProtect` knob.

pub use ngfxe_c55x_deltas::{Role, StatusBit, Tag};

use ngfxe_c55x_deltas::{Access, ST_MMRS, lead3_bit, rev2_bit, status_index};

use crate::config::StatusLayout;
use crate::regs::Regs;

/// The register's row for bit `bit` of status register `reg` (0–3 for `ST0_55`–`ST3_55`).
#[must_use]
pub const fn row(reg: u8, bit: u8) -> &'static StatusBit {
    match ngfxe_c55x_deltas::status_bit(ST_MMRS[(reg & 3) as usize], bit & 15) {
        Some(r) => r,
        None => panic!("the delta register covers the 64 status bits"),
    }
}

/// How many modes.
pub const N_MODES: usize = 41;

/// A mode or flag the semantics read or write, never a bit number, named as revision 2 names it (SPRU371F §2.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // SPRU371F §2.10's names
pub enum Mode {
    Acov0,
    Acov1,
    Acov2,
    Acov3,
    Carry,
    Tc1,
    Tc2,
    C54cm,
    Frct,
    C16,
    Sxmd,
    Satd,
    M40,
    Intm,
    Hm,
    Xf,
    Cpl,
    Braf,
    Ar0lc,
    Ar1lc,
    Ar2lc,
    Ar3lc,
    Ar4lc,
    Ar5lc,
    Ar6lc,
    Ar7lc,
    Cdplc,
    Rdm,
    Eallow,
    Dbgm,
    Arms,
    Sst,
    Smul,
    Clkoff,
    Sata,
    Mpnmc,
    Cberr,
    Hint,
    Caclr,
    Caen,
    Cafrz,
}

impl Mode {
    /// Every mode, in declaration order (`Mode::ALL[m as usize] == m`).
    pub const ALL: [Mode; N_MODES] = [
        Mode::Acov0,
        Mode::Acov1,
        Mode::Acov2,
        Mode::Acov3,
        Mode::Carry,
        Mode::Tc1,
        Mode::Tc2,
        Mode::C54cm,
        Mode::Frct,
        Mode::C16,
        Mode::Sxmd,
        Mode::Satd,
        Mode::M40,
        Mode::Intm,
        Mode::Hm,
        Mode::Xf,
        Mode::Cpl,
        Mode::Braf,
        Mode::Ar0lc,
        Mode::Ar1lc,
        Mode::Ar2lc,
        Mode::Ar3lc,
        Mode::Ar4lc,
        Mode::Ar5lc,
        Mode::Ar6lc,
        Mode::Ar7lc,
        Mode::Cdplc,
        Mode::Rdm,
        Mode::Eallow,
        Mode::Dbgm,
        Mode::Arms,
        Mode::Sst,
        Mode::Smul,
        Mode::Clkoff,
        Mode::Sata,
        Mode::Mpnmc,
        Mode::Cberr,
        Mode::Hint,
        Mode::Caclr,
        Mode::Caen,
        Mode::Cafrz,
    ];

    /// ACOVx of accumulator `n`.
    #[must_use]
    pub const fn acov(n: u8) -> Mode {
        match n & 3 {
            0 => Mode::Acov0,
            1 => Mode::Acov1,
            2 => Mode::Acov2,
            _ => Mode::Acov3,
        }
    }

    /// ARnLC of auxiliary register `n`.
    #[must_use]
    pub const fn arlc(n: u8) -> Mode {
        match n & 7 {
            0 => Mode::Ar0lc,
            1 => Mode::Ar1lc,
            2 => Mode::Ar2lc,
            3 => Mode::Ar3lc,
            4 => Mode::Ar4lc,
            5 => Mode::Ar5lc,
            6 => Mode::Ar6lc,
            _ => Mode::Ar7lc,
        }
    }

    /// Its revision-2 name, the key of its rows in the register ([`StatusBit::rev2`], and [`StatusBit::lead3`] where
    /// the firmware's use places it).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Mode::Acov0 => "ACOV0",
            Mode::Acov1 => "ACOV1",
            Mode::Acov2 => "ACOV2",
            Mode::Acov3 => "ACOV3",
            Mode::Carry => "CARRY",
            Mode::Tc1 => "TC1",
            Mode::Tc2 => "TC2",
            Mode::C54cm => "C54CM",
            Mode::Frct => "FRCT",
            Mode::C16 => "C16",
            Mode::Sxmd => "SXMD",
            Mode::Satd => "SATD",
            Mode::M40 => "M40",
            Mode::Intm => "INTM",
            Mode::Hm => "HM",
            Mode::Xf => "XF",
            Mode::Cpl => "CPL",
            Mode::Braf => "BRAF",
            Mode::Ar0lc => "AR0LC",
            Mode::Ar1lc => "AR1LC",
            Mode::Ar2lc => "AR2LC",
            Mode::Ar3lc => "AR3LC",
            Mode::Ar4lc => "AR4LC",
            Mode::Ar5lc => "AR5LC",
            Mode::Ar6lc => "AR6LC",
            Mode::Ar7lc => "AR7LC",
            Mode::Cdplc => "CDPLC",
            Mode::Rdm => "RDM",
            Mode::Eallow => "EALLOW",
            Mode::Dbgm => "DBGM",
            Mode::Arms => "ARMS",
            Mode::Sst => "SST",
            Mode::Smul => "SMUL",
            Mode::Clkoff => "CLKOFF",
            Mode::Sata => "SATA",
            Mode::Mpnmc => "MPNMC",
            Mode::Cberr => "CBERR",
            Mode::Hint => "HINT",
            Mode::Caclr => "CACLR",
            Mode::Caen => "CAEN",
            Mode::Cafrz => "CAFRZ",
        }
    }

    /// Revision 2's position, register (0–3) and bit (SPRU371F Figure 2-16) \[C:doc\].
    #[must_use]
    pub const fn rev2(self) -> (u8, u8) {
        match PLACES[StatusLayout::Rev2 as usize][self as usize] {
            Place::At { reg, bit } => (reg, bit),
            Place::Fixed(_) => panic!("every mode has a revision-2 position"),
        }
    }
}

/// Where a mode lives in a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// Bit `bit` of status register `reg`.
    At {
        /// The register, 0–3.
        reg: u8,
        /// The bit.
        bit: u8,
    },
    /// No known place: the mode reads this value and writes to it are dropped ([`LEAD3_UNPLACED`] says why).
    Fixed(bool),
}

/// A mode the Lead3 layout gives no known position: what it reads, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unplaced {
    /// The mode.
    pub mode: Mode,
    /// What it reads (a write to it is dropped).
    pub value: bool,
    /// The tag of that reading.
    pub tag: Tag,
    /// The register rows it rests on ([`ngfxe_c55x_deltas::entry`] ids).
    pub rows: &'static [&'static str],
    /// Why.
    pub why: &'static str,
}

const fn unplaced_mode(
    mode: Mode,
    value: bool,
    tag: Tag,
    rows: &'static [&'static str],
    why: &'static str,
) -> Unplaced {
    Unplaced {
        mode,
        value,
        tag,
        rows,
        why,
    }
}

/// The modes the Lead3 layout gives no known position, in [`Mode`] order.
pub const LEAD3_UNPLACED: [Unplaced; 3] = [
    unplaced_mode(
        Mode::C54cm,
        false,
        Tag::D,
        &["L3-ST1-BIT5"],
        "ST1_55 bit 5 is not C54CM, and the compiled code indexes *ARn(T0) with T0 just loaded, as C54CM = 0 does: \
         revision 2's reset value 1 would make that load dead",
    ),
    unplaced_mode(
        Mode::Sst,
        false,
        Tag::S,
        &["L3-IDLE-HANDSHAKE"],
        "ST3_55 bit 0 is the idle handshake's request, where revision 2's SST does not apply: its revision-2 reset \
         value",
    ),
    unplaced_mode(
        Mode::Cberr,
        false,
        Tag::S,
        &[],
        "ST3_55 bit 7 is latched on the Lead3 (the register's status row: the reset handler sets it once, to no effect \
         the evidence shows) and the bus-error flag's place is unknown: its revision-2 reset value, and BERR sets \
         nothing",
    ),
];

/// The Lead3's reading of mode `m`, if the Lead3 layout gives it no known position.
#[must_use]
pub const fn unplaced(m: Mode) -> Option<&'static Unplaced> {
    let all: &'static [Unplaced; 3] = &LEAD3_UNPLACED;
    let mut i = 0;
    while i < all.len() {
        if all[i].mode as usize == m as usize {
            return Some(&all[i]);
        }
        i += 1;
    }
    None
}

/// Where `m` lives in `layout`. A mode the Lead3 layout neither places nor lists in [`LEAD3_UNPLACED`] would read its
/// revision-2 reset value \[S\]; the tests refuse one. The layout is matched first, so with `m` constant at the call
/// the lookup is a bit test, not a table index.
#[must_use]
#[inline]
pub const fn place(layout: StatusLayout, m: Mode) -> Place {
    match layout {
        StatusLayout::Rev2 => PLACES[StatusLayout::Rev2 as usize][m as usize],
        StatusLayout::Lead3 => PLACES[StatusLayout::Lead3 as usize][m as usize],
    }
}

/// Mode `m` in `r` as `layout` places it (a mode with no place reads its fixed value).
#[must_use]
#[inline]
pub const fn get(layout: StatusLayout, r: &Regs, m: Mode) -> bool {
    match place(layout, m) {
        Place::At { reg, bit } => r.status(reg) & (1 << bit) != 0,
        Place::Fixed(v) => v,
    }
}

/// Sets mode `m` in `r` where `layout` places it (a test's or a debugger's write); `false`, writing nothing, where it
/// has no place.
pub fn set(layout: StatusLayout, r: &mut Regs, m: Mode, v: bool) -> bool {
    let Place::At { reg, bit } = place(layout, m) else {
        return false;
    };
    r.put_status_bit(reg, bit, v);
    true
}

/// Status register `reg`'s value after a hardware reset in `layout`.
#[must_use]
pub const fn reset_value(layout: StatusLayout, reg: u8) -> u16 {
    RESET[layout as usize][(reg & 3) as usize]
}

/// The bits of `reg` a write cannot change: revision 2's read-only reserved bits (`ST2_55` bits 14–13 and 9, `ST3_55`
/// bit 3) \[C:doc\], kept on the Lead3 \[U\].
#[must_use]
pub const fn read_only(reg: u8) -> u16 {
    READ_ONLY[(reg & 3) as usize]
}

/// The bits of `reg` its C54x alias protects in `layout`: revision 2's highlighted bits (SPRU371F Figure 2-16)
/// \[C:doc\]; none on the Lead3.
#[must_use]
pub const fn protected(layout: StatusLayout, reg: u8) -> u16 {
    match layout {
        StatusLayout::Rev2 => PROTECTED_REV2[(reg & 3) as usize],
        StatusLayout::Lead3 => 0,
    }
}

/// The Lead3's idle-handshake request bits of `ST3_55` ([`Role::IdleRequest`], bits 0–1), which MMR `0x37`
/// acknowledges bit for bit.
pub const IDLE_REQUESTS: u16 = idle_requests();

/// Where the ASM field lives in `layout`: its register and lowest bit (revision 2's `ST1_55` bits 4–0, SPRU371F
/// §2.10.2.1 \[C:doc\]), or `None` on the Lead3, whose bits 4–0 hold SXMD and arithmetic modes (`L3-ST1-LAYOUT`)
/// \[D\]; the field then reads 0, its revision-2 reset value \[S\].
#[must_use]
pub const fn asm_field(layout: StatusLayout) -> Option<(u8, u8)> {
    ASM[layout as usize]
}

// ---- the tables, built from the register when the crate is built --------------------------------------------------

/// The frame's index (0–3) of a row's register.
const fn reg_of(r: &StatusBit) -> u8 {
    match status_index(r.mmr) {
        Some(i) => i,
        None => panic!("a status row outside ST0_55-ST3_55"),
    }
}

const fn at(r: &StatusBit) -> Place {
    Place::At {
        reg: reg_of(r),
        bit: r.bit,
    }
}

/// The row whose revision-2 name is `name` (`ngfxe_c55x_deltas::rev2_bit`), which the register holds.
const fn by_rev2(name: &str) -> &'static StatusBit {
    match rev2_bit(name) {
        Some(r) => r,
        None => panic!("a revision-2 name the register does not hold"),
    }
}

/// Where `m` lives on the Lead3.
const fn lead3_place(m: Mode) -> Place {
    if let Some(r) = lead3_bit(m.name()) {
        return at(r);
    }
    let r = by_rev2(m.name());
    if matches!(r.role, Role::Rev2) {
        return at(r);
    }
    match unplaced(m) {
        Some(u) => Place::Fixed(u.value),
        None => Place::Fixed(r.rev2_reset),
    }
}

const fn places(layout: StatusLayout) -> [Place; N_MODES] {
    let mut out = [Place::Fixed(false); N_MODES];
    let mut i = 0;
    while i < N_MODES {
        let m = Mode::ALL[i];
        if m as usize != i {
            panic!("Mode::ALL is out of declaration order");
        }
        out[i] = match layout {
            StatusLayout::Rev2 => at(by_rev2(m.name())),
            StatusLayout::Lead3 => lead3_place(m),
        };
        i += 1;
    }
    out
}

/// Every mode's place, per layout ([`StatusLayout`] as the index).
static PLACES: [[Place; N_MODES]; 2] = [places(StatusLayout::Rev2), places(StatusLayout::Lead3)];

const fn reset_word(layout: StatusLayout, reg: u8) -> u16 {
    let mut v = 0u16;
    let mut bit = 0;
    while bit < 16 {
        if row(reg, bit).rev2_reset {
            v |= 1 << bit;
        }
        bit += 1;
    }
    if matches!(layout, StatusLayout::Lead3) {
        // a moved mode keeps its revision-2 reset value at its Lead3 position [S]
        let mut i = 0;
        while i < N_MODES {
            let (r2, b2) = Mode::ALL[i].rev2();
            if let Place::At { reg: r, bit: b } = PLACES[StatusLayout::Lead3 as usize][i]
                && r == reg
                && (r != r2 || b != b2)
            {
                if row(r2, b2).rev2_reset {
                    v |= 1 << b;
                } else {
                    v &= !(1 << b);
                }
            }
            i += 1;
        }
    }
    v
}

const RESET: [[u16; 4]; 2] = [
    [
        reset_word(StatusLayout::Rev2, 0),
        reset_word(StatusLayout::Rev2, 1),
        reset_word(StatusLayout::Rev2, 2),
        reset_word(StatusLayout::Rev2, 3),
    ],
    [
        reset_word(StatusLayout::Lead3, 0),
        reset_word(StatusLayout::Lead3, 1),
        reset_word(StatusLayout::Lead3, 2),
        reset_word(StatusLayout::Lead3, 3),
    ],
];

const fn read_only_word(reg: u8) -> u16 {
    let mut m = 0u16;
    let mut bit = 0;
    while bit < 16 {
        if matches!(row(reg, bit).rev2_access, Access::ReadOnly) {
            m |= 1 << bit;
        }
        bit += 1;
    }
    m
}

const READ_ONLY: [u16; 4] = [
    read_only_word(0),
    read_only_word(1),
    read_only_word(2),
    read_only_word(3),
];

const fn protected_word(reg: u8) -> u16 {
    let mut m = 0u16;
    let mut bit = 0;
    while bit < 16 {
        if row(reg, bit).rev2_protected {
            m |= 1 << bit;
        }
        bit += 1;
    }
    m
}

const PROTECTED_REV2: [u16; 4] = [
    protected_word(0),
    protected_word(1),
    protected_word(2),
    protected_word(3),
];

const fn idle_requests() -> u16 {
    let mut m = 0u16;
    let mut bit = 0;
    while bit < 16 {
        if let Role::IdleRequest(n) = row(3, bit).role {
            if n != bit {
                panic!("an idle request MMR 0x37 would acknowledge at another bit");
            }
            m |= 1 << bit;
        }
        bit += 1;
    }
    m
}

/// The ASM field's bits, as the register names them.
const ASM_BITS: [&str; 5] = ["ASM bit 0", "ASM bit 1", "ASM bit 2", "ASM bit 3", "ASM bit 4"];

const fn asm_place(layout: StatusLayout) -> Option<(u8, u8)> {
    let base = by_rev2(ASM_BITS[0]);
    let (reg, lsb) = (reg_of(base), base.bit);
    let mut i = 0;
    while i < ASM_BITS.len() {
        let r = by_rev2(ASM_BITS[i]);
        if reg_of(r) != reg || r.bit as usize != lsb as usize + i {
            panic!("the ASM field is five adjacent bits");
        }
        if matches!(layout, StatusLayout::Lead3) && !matches!(r.role, Role::Rev2) {
            return None;
        }
        i += 1;
    }
    Some((reg, lsb))
}

const ASM: [Option<(u8, u8)>; 2] = [asm_place(StatusLayout::Rev2), asm_place(StatusLayout::Lead3)];
