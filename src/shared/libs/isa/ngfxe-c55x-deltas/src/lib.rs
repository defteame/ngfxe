// SPDX-License-Identifier: MPL-2.0

//! The Lead3 delta register: where the Lead3 departs from TI's revision-2 C55x documents, with evidence, tests and
//! knobs. The Lead3 is the early C55x core inside the UPP; a row may also
//! settle what the documents leave open.
//!
//! Facts, not code: the core (`ngfxe-isa-c55x`, `ngfxe-cpu-c55x`) and the independent reference (`ngfxe-c55x-ref`)
//! both read the register, so it holds no decoder and no semantics, and it is a crate of its own so the reference never
//! sees the core's code. Bit patterns are written in TI's opcode notation (the manuals' letters, four bits a group);
//! every fact names its source ([`SOURCES`]) and tag, and a hypothesis says how it will be decided. The core cites a
//! row by its id ([`Entry::id`], `ngfxe-isa-c55x`'s `Cite::Delta`); the reference implements a row from its text.
//!
//! The rows are `const` data with a citation each, not a document, so both sides' tests hold their code to them
//! (every delta row the core decodes has a register row; every stop an ISR meets is a register row with a hypothesis),
//! and no row changes without the tests seeing it.
//!
//! | Module | Holds |
//! |---|---|
//! | [`sources`] | the documents and records the rows cite, pinned (TI's by URL and SHA-256) |
//! | [`entries`] | the rows: encodings, hypotheses, stops, the revision-2 rows void on the Lead3, the overlapping pairs, the retired candidates, the MMRs, the behaviours, the memory |
//! | [`status`] | the per-bit status-register table, `ST0_55`–`ST3_55` and their aliases `0x06`/`0x07`/`0x1D`: revision 2's facts and the Lead3's reading of each bit, which the core and the disassembler both read |
//!
//! The builds a row cites are the six target dies, by family and version: family A is the pair 04.08 and 06.34,
//! family B the four builds 03.10, 04.10, 04.20 and 04.40 (the README names their products). "The vector reach" is the
//! Lead3 descent from the 32 vectors (the image census, `tests/golden/lle/dsp-image-census.tsv`); "the table reach"
//! adds the switch and function tables `ngfxe-fw-analyze::c55x::tables` resolves. Counts are sites, not executions.
//!
//! The 2024 analysis, which some rows cite, is an earlier prototype decoder of the Lead3 code; `ngfxe-fw-analyze` keeps
//! its classifier as `Rules::EARLIER`. Those rows correct or confirm its readings.
//!
//! The evidence tags are the repository's (`CONTRIBUTING.md#evidence-tags`); a row uses five of them ([`Tag`]). R
//! here is a GPL/LGPL tool's output, a patent or a proprietary tool's release notes.

#![no_std]

pub mod entries;
pub mod sources;
pub mod status;

pub use entries::ENTRIES;
pub use sources::SOURCES;
pub use status::STATUS_BITS;

/// An evidence tag (`CONTRIBUTING.md#evidence-tags`): a copy of `ngfxe_emu_core::evidence::Tag` for this crate, which
/// depends on nothing; `ngfxe-cpu-c55x`'s tests hold the two equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tag {
    /// Measured or read directly.
    C,
    /// Derived, the reasoning stated.
    D,
    /// Plausible, chosen.
    S,
    /// Unknown.
    U,
    /// Read in a facts-only source.
    R,
}

/// What a row is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// An encoding the firmware uses that Table 6-1 does not assign, decoded as the evidence says.
    Encoding,
    /// An encoding the firmware uses whose decode is a hypothesis under test.
    Hypothesis,
    /// An encoding whose Lead3 decode is unknown: the ISS stops and reports it.
    Stop,
    /// Table 6-1 rows that mean nothing under the Lead3's page model.
    VoidRow,
    /// Table 6-1 rows that match one byte string.
    Overlap,
    /// A candidate an earlier reading raised (the 2024 analysis, a first delta list) that the evidence shows is not a
    /// delta (a decode error, an artefact).
    Retired,
    /// A memory-mapped register the firmware uses outside revision 2's map or meaning.
    Mmr,
    /// A behaviour of the core the documents leave open or the firmware contradicts.
    Behaviour,
    /// The memory the core sees.
    Memory,
    /// A reading of the manuals the firmware settles where their text leaves it open.
    Clarification,
}

/// Where a row stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Standing {
    /// Decided: the core and the reference implement it as written.
    Adopted,
    /// A hypothesis awaiting its deciding test; the default knob keeps the safe behaviour (usually a stop).
    Open,
    /// The ISS stops and reports.
    Stop,
    /// Not a delta; kept so no one re-opens it without new evidence.
    Retired,
}

/// A document or record a row cites.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    /// The id rows cite.
    pub id: &'static str,
    /// What it is.
    pub title: &'static str,
    /// Where it is: a URL, a record key, or the cache path the firmware is read from.
    pub at: &'static str,
    /// The SHA-256 of the copy read (lower-case hex), or empty for an unpinned source (a patent page, release notes, a
    /// record, the firmware).
    pub sha256: &'static str,
    /// How it was used, and its limits.
    pub note: &'static str,
}

/// One fact behind a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Evidence {
    /// Its tag.
    pub tag: Tag,
    /// The [`Source::id`] it comes from.
    pub source: &'static str,
    /// The fact, in this register's words.
    pub fact: &'static str,
}

/// One row of the register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    /// The id the core and the reference cite (`L3-…` for a delta, `X-…` for a retired candidate, `R2-…` for a fact of
    /// the revision-2 cores themselves).
    pub id: &'static str,
    /// What the row is about.
    pub kind: Kind,
    /// Where it stands.
    pub standing: Standing,
    /// The row's overall tag: the weakest of what the ISS would rely on.
    pub tag: Tag,
    /// A short name.
    pub title: &'static str,
    /// The bit pattern in TI's opcode notation (`0001 011E xxxx xkkk kkkk 0001`), or empty.
    pub pattern: &'static str,
    /// The facts behind it.
    pub evidence: &'static [Evidence],
    /// What the row claims, or proposes to be tested.
    pub hypothesis: &'static str,
    /// The test that decides it (a suite, a gate or an experiment).
    pub test: &'static str,
    /// The knob that selects it and its default, or empty.
    pub knob: &'static str,
}

/// What a status bit is on the Lead3: the core models the bit by it, the disassembler names the bit by
/// [`StatusBit::lead3`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// Revision 2's bit at revision 2's position. The tag says how far the firmware's use bears it out: D or R
    /// confirmed (the Lead3 name is then revision 2's), S plausible, U only not contradicted.
    Rev2,
    /// A revision-2 bit placed here, away from revision 2's position; [`StatusBit::lead3`] names it. The tag says on
    /// what: D where the firmware's use places it, S where a delta source's layout does and the firmware's use fits it
    /// (US 6,658,578's mode order in `ST1_55` bits 1-6, `L3-ST1-LAYOUT`).
    Moved,
    /// The idle handshake's request `n`, which MMR `0x37` bit `n` acknowledges.
    IdleRequest(u8),
    /// An arithmetic mode the firmware sets and clears around arithmetic; which one is unknown (no bit holds this role
    /// since the register took US 6,658,578's mode order for `ST1_55` bits 1-6).
    Mode,
    /// Written by the firmware with no effect the evidence shows: stored and read back.
    Latched,
    /// Revision 2's bit lives elsewhere on the Lead3, and nothing uses this position.
    Vacated,
}

/// Revision 2's access to a bit (SPRU371F Figure 2-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    /// Read and write.
    ReadWrite,
    /// Read only: a write has no effect.
    ReadOnly,
}

/// One status-register bit: revision 2's facts (SPRU371F Figure 2-16), then the Lead3's reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StatusBit {
    /// The register: `ST0_55` to `ST3_55`.
    pub register: &'static str,
    /// Its MMR address (`ST0_55` `0x02`, `ST1_55` `0x03`, `ST2_55` `0x4B`, `ST3_55` `0x04`).
    pub mmr: u8,
    /// The bit.
    pub bit: u8,
    /// Its revision-2 name, or the field it belongs to.
    pub rev2: &'static str,
    /// Its revision-2 value after a hardware reset (`MPNMC`'s depends on pins: 0 here \[S\]).
    pub rev2_reset: bool,
    /// Its revision-2 access.
    pub rev2_access: Access,
    /// Whether revision 2 protects it at the register's C54x alias (`0x06`, `0x07`, `0x1D`): a write there leaves it,
    /// a read there shows 0 (the Lead3's aliases: `L3-ALIAS-OPEN`).
    pub rev2_protected: bool,
    /// What it is on the Lead3.
    pub role: Role,
    /// Its Lead3 name where the firmware's use gives one (a moved bit's name, `IDLE_REQn`, a revision-2 name the use
    /// bears out), else empty.
    pub lead3: &'static str,
    /// The tag of the Lead3 reading.
    pub tag: Tag,
    /// What the firmware does with it: `BSET`/`BCLR` counts (sets/clears) per family in the vector and table reaches,
    /// and the reading.
    pub evidence: &'static str,
}

/// The register row with `id`.
#[must_use]
pub fn entry(id: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.id == id)
}

/// The source with `id`.
#[must_use]
pub fn source(id: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.id == id)
}

/// The status registers' MMR addresses, `ST0_55`–`ST3_55` in order (SPRU371F Table 2-2) \[C\]: the key of
/// [`StatusBit::mmr`].
pub const ST_MMRS: [u8; 4] = [0x02, 0x03, 0x4B, 0x04];

/// The C54x aliases' MMR addresses (`ST0` `0x06`, `ST1` `0x07`, `PMST` `0x1D`): views of `ST0_55`, `ST1_55` and
/// `ST3_55` (SPRU371F Table 2-2) \[C\], which [`status_register`] maps to their registers.
pub const ST_ALIAS_MMRS: [u8; 3] = [0x06, 0x07, 0x1D];

/// The MMR address of the status register an address names: an alias ([`ST_ALIAS_MMRS`]) maps to its register.
#[must_use]
pub const fn status_register(mmr: u8) -> u8 {
    match mmr {
        0x06 => 0x02,
        0x07 => 0x03,
        0x1D => 0x04,
        m => m,
    }
}

/// The status register (0–3 for `ST0_55`–`ST3_55`, its place in [`ST_MMRS`]) that MMR `mmr` names, directly or
/// through its alias; `None` for any other address.
#[must_use]
pub const fn status_index(mmr: u8) -> Option<u8> {
    let reg = status_register(mmr);
    let mut i = 0;
    while i < ST_MMRS.len() {
        if ST_MMRS[i] == reg {
            return Some(i as u8);
        }
        i += 1;
    }
    None
}

/// The status bit `bit` of the register at MMR `mmr` (an alias address maps to its register).
#[must_use]
pub const fn status_bit(mmr: u8, bit: u8) -> Option<&'static StatusBit> {
    let all: &'static [StatusBit; 64] = &STATUS_BITS;
    let mmr = status_register(mmr);
    let mut i = 0;
    while i < all.len() {
        if all[i].mmr == mmr && all[i].bit == bit {
            return Some(&all[i]);
        }
        i += 1;
    }
    None
}

/// The status bit whose Lead3 name is `name` (`SXMD`, `CPL`, `ARMS`, `INTM`, `TC1`, `IDLE_REQ0`, …), if the firmware's
/// use places one (usable in a `const` context: the core builds its layout from it).
#[must_use]
pub const fn lead3_bit(name: &str) -> Option<&'static StatusBit> {
    let all: &'static [StatusBit; 64] = &STATUS_BITS;
    let mut i = 0;
    while i < all.len() {
        if !all[i].lead3.is_empty() && same(all[i].lead3, name) {
            return Some(&all[i]);
        }
        i += 1;
    }
    None
}

/// The status bit whose revision-2 name is `name` (`INTM`, `C54CM`, `ASM bit 0`, …), the first of the register's rows
/// that bears it (usable in a `const` context, as [`lead3_bit`]).
#[must_use]
pub const fn rev2_bit(name: &str) -> Option<&'static StatusBit> {
    let all: &'static [StatusBit; 64] = &STATUS_BITS;
    let mut i = 0;
    while i < all.len() {
        if same(all[i].rev2, name) {
            return Some(&all[i]);
        }
        i += 1;
    }
    None
}

/// Whether two names are the same (`==` on `str` is not `const`).
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}
