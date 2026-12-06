// SPDX-License-Identifier: MPL-2.0

//! The worked examples' data and machinery: TI's valued worked examples (every SPRU374G example with a Before/After
//! table, and SPRU371F's examples with concrete values) as cited `const` vectors. [`asm`] assembles TI's text through
//! `ngfxe-isa-c55x`'s encoder; [`run`] runs a vector in the revision-2 page model and compares it field by field.
//!
//! The vectors are written apart from the unit packages, so no unit grades its own work. A vector changes only from
//! the manuals, never to fit what the core does. State TI leaves unsaid that a run needs (the address behind a `*AR1`
//! row, the stack behind a symbolic `SP` row) is chosen \[S\] and kept apart from TI's rows. Where TI's text is not
//! the manual's own syntax, or its values contradict the manual's operation text, the vector carries the corrected
//! form and cites the erratum.

#![allow(dead_code, unreachable_pub)]

pub mod asm;
pub mod errata;
pub mod prose;
pub mod rev2;
pub mod run;
pub mod spru371f;
pub mod spru374g_a;
pub mod spru374g_b;
pub mod units;

/// A source document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Doc {
    /// TMS320C55x DSP Mnemonic Instruction Set Reference Guide, SPRU374G (October 2002).
    Spru374g,
    /// TMS320C55x DSP CPU Reference Guide, SPRU371F (February 2004).
    Spru371f,
}

impl Doc {
    /// The literature number.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Doc::Spru374g => "SPRU374G",
            Doc::Spru371f => "SPRU371F",
        }
    }
}

/// A pointer whose target a table row names (`*AR1`, `*CDP`): the data word it addresses before the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ptr {
    /// `*ARn`: `ARnH:ARn` in the revision-2 page model.
    Ar(u8),
    /// `*CDP`: `CDPH:CDP`.
    Cdp,
}

/// Where a value lives: a table row's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum L {
    /// An accumulator, 40 bits (`guard:high:low`).
    Ac(u8),
    /// T0–T3.
    T(u8),
    /// AR0–AR7.
    Ar(u8),
    /// XAR0–XAR7, 23 bits: `ARnH:ARn` (revision 2's extended register).
    Xar(u8),
    /// CDP.
    Cdp,
    /// SP.
    Sp,
    /// SSP.
    Ssp,
    /// DP.
    Dp,
    /// DPH.
    Dph,
    /// SPH.
    Sph,
    /// PDP.
    Pdp,
    /// BK03, BK47, BKC (0–2).
    Bk(u8),
    /// BSA01, BSA23, BSA45, BSA67, BSAC (0–4).
    Bsa(u8),
    /// BRC0, BRC1.
    Brc(u8),
    /// BRS1.
    Brs1,
    /// CSR.
    Csr,
    /// RPTC.
    Rptc,
    /// TRN0, TRN1.
    Trn(u8),
    /// PC: the program address of the instruction before, of the next one after.
    Pc,
    /// A status register, 0–3 (`ST0_55`'s bits 8–0 are DP's view). Its read-only reserved bits ([`rev2::FIXED`]) are
    /// masked, since TI's tables write them as 0 \[S\].
    St(u8),
    /// One status bit, by revision 2's name (SPRU371F Figure 2-16: [`rev2::BITS`]).
    Bit(&'static str),
    /// A data word (23-bit address).
    Mem(u32),
    /// The data word a pointer addresses before the run.
    At(Ptr),
    /// A port of the I/O space.
    Io(u16),
}

/// One row of an example's table: where, the value before, the value after.
pub type Row = (L, u64, u64);

/// One valued example.
#[derive(Clone, Copy, Debug)]
pub struct Vector {
    /// The document.
    pub doc: Doc,
    /// The page (`"5-4"`).
    pub page: &'static str,
    /// The mnemonic the page describes (its heading).
    pub mnemonic: &'static str,
    /// The example's number on its page (0 for an unnumbered one).
    pub ex: u8,
    /// SPRU371F: which table or example, and which row or step (`"Table 6-11 row 1"`); empty for SPRU374G.
    pub what: &'static str,
    /// The instruction(s) as TI writes them: one per line, a parallel pair joined by `||`, a `::` line continuing the
    /// instruction before it.
    pub ti: &'static str,
    /// The assembler's text when TI's is not the manual's own syntax (an erratum) or omits an optional operand the
    /// template spells (`[ACx,]`).
    pub asm: Option<&'static str>,
    /// The form the page documents, when TI's text alone does not choose it (`B branch` on the `B P24` page): its row
    /// id in `ngfxe-isa-c55x`'s `ROWS` (stable by contract).
    pub form: Option<u16>,
    /// Field values of the first instruction that TI's syntax cannot spell: a bit its row's template leaves out
    /// (`ROUND`'s and `LMS`'s rounding bit `%`, SPRU374G Table 6-2) \[S\].
    pub fields: &'static [(u8, u32)],
    /// The symbols TI's text names (a label's program address; a `.dp` directive's value as `".dp"`).
    pub labels: &'static [(&'static str, u32)],
    /// TI's table: before and after, row by row.
    pub rows: &'static [Row],
    /// State TI leaves unsaid that the run needs \[S\].
    pub chosen: &'static [(L, u64)],
    /// Expected values TI's table lacks (a chosen location's, derived from the operation text) \[D\].
    pub derived: &'static [(L, u64)],
    /// The errata this vector's values or text depend on ([`errata::ERRATA`] ids).
    pub errata: &'static [&'static str],
    /// Why the chosen state and fields are what they are, and anything else the reader must know.
    pub note: &'static str,
}

impl Vector {
    /// A stable id: `374g-5-4-1`, `371f-6-36-1`.
    #[must_use]
    pub fn id(&self) -> String {
        let d = match self.doc {
            Doc::Spru374g => "374g",
            Doc::Spru371f => "371f",
        };
        format!("{d}-{}-{}", self.page, self.ex)
    }

    /// The citation: `SPRU374G p. 5-4, AADD, example 1`.
    #[must_use]
    pub fn cite(&self) -> String {
        let ex = if self.ex == 0 {
            String::from("the example")
        } else {
            format!("example {}", self.ex)
        };
        if self.what.is_empty() {
            format!("{} p. {}, {}, {ex}", self.doc.name(), self.page, self.mnemonic)
        } else {
            format!("{} p. {}, {}, {}", self.doc.name(), self.page, self.mnemonic, self.what)
        }
    }

    /// The text the assembler is given.
    #[must_use]
    pub fn text(&self) -> &'static str {
        self.asm.unwrap_or(self.ti)
    }
}

/// Every vector: SPRU374G's then SPRU371F's.
#[must_use]
pub fn all() -> Vec<&'static Vector> {
    spru374g_a::V
        .iter()
        .chain(spru374g_b::V.iter())
        .chain(spru371f::V.iter())
        .collect()
}

// ---- short names for the data files ------------------------------------------------------------------------------

pub use L::{Ac, Ar, Bk, Brc, Brs1, Bsa, Cdp, Csr, Dp, Dph, Io, Mem, Pc, Pdp, Rptc, Sp, Sph, Ssp, St, T, Trn, Xar};

/// A SPRU374G vector with every optional part empty: the data files fill it with `..V374`.
pub const V374: Vector = Vector {
    doc: Doc::Spru374g,
    page: "",
    mnemonic: "",
    ex: 0,
    what: "",
    ti: "",
    asm: None,
    form: None,
    fields: &[],
    labels: &[],
    rows: &[],
    chosen: &[],
    derived: &[],
    errata: &[],
    note: "",
};

/// A SPRU371F vector, likewise.
pub const V371: Vector = Vector {
    doc: Doc::Spru371f,
    ..V374
};

/// `*ARn` as a table row names it.
pub const fn at_ar(n: u8) -> L {
    L::At(Ptr::Ar(n))
}

/// `*CDP` as a table row names it.
pub const AT_CDP: L = L::At(Ptr::Cdp);

pub const ACOV0: L = L::Bit("ACOV0");
pub const ACOV1: L = L::Bit("ACOV1");
pub const ACOV2: L = L::Bit("ACOV2");
pub const ACOV3: L = L::Bit("ACOV3");
pub const CARRY: L = L::Bit("CARRY");
pub const TC1: L = L::Bit("TC1");
pub const TC2: L = L::Bit("TC2");
pub const M40: L = L::Bit("M40");
pub const SXMD: L = L::Bit("SXMD");
pub const SATD: L = L::Bit("SATD");
pub const SATA: L = L::Bit("SATA");
pub const FRCT: L = L::Bit("FRCT");
pub const RDM: L = L::Bit("RDM");
pub const C54CM: L = L::Bit("C54CM");
pub const C16: L = L::Bit("C16");
pub const SMUL: L = L::Bit("SMUL");
pub const AR1LC: L = L::Bit("AR1LC");
pub const CPL: L = L::Bit("CPL");
