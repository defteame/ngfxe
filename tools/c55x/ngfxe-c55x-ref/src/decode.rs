// SPDX-License-Identifier: MPL-2.0

//! The reference's own decoder: SPRU375G Table 6-1 (re-typed in [`crate::table`], read by [`crate::pattern`]) plus
//! the page model's delta rules.
//!
//! - **One instruction** ([`Decoder::decode`]): every row whose fixed bits match; none is `Unknown`; two is one of the
//!   table's two overlapping pairs (rows 357/364 and 362/363, p. 6-13). Under `Rev2` the more specific row of a pair
//!   wins [S: a decoder built from the table matches its most specific row; the reserved bit `x` of rows 357 and 362 is
//!   where the extended-register rows put their `1`], or the decode stops as `Ambiguous` when the knob says so. Under
//!   `Lead3Mdp` the six extended-register rows are delta rows: a match on one of them, alone or in a pair, stops as
//!   `Delta`.
//! - **The addressing extension**: a row with an addressing byte grows by 2 or 3 bytes as the byte says
//!   ([`crate::pattern::smem_ext_len`]); SPRU371F §1.2.2 and Table 1-1 put the extension after the opcode, so a
//!   4-byte opcode with `*(#k23)` is 7 bytes \[C:doc\].
//! - **Execution packets** ([`Decoder::decode_packet`]): an instruction is paired with the one after it when that one
//!   carries a set parallel enable bit, or is a qualifier (`mmap()`, `readport()`, `writeport()`, `linear()`,
//!   `circular()`). The enable bit belongs to the **second** member [R: US 6,658,578, "the hardware disables the
//!   parallel enable field of the second instruction if the opcode of the first instruction is idle"]; the
//!   qualifiers, which carry no enable bit, are written after the instruction they qualify (`instr || mmap()`,
//!   SPRU375G pp. 5-213, 5-328) and so mark the pair themselves \[D\]; so does the paired `if (cond) execute(...)`
//!   head the knob names, which has no enable bit either (`xcc_second_head`, the delta register's `L3-XCC-9E`). The
//!   first member's own enable bit is not read.
//! - **Soft-dual packets** ([`Decoder::decode`] returns them whole, [`RawDecode::SoftDual`]): two instructions in one
//!   encoding, run as a parallel pair (SPRU375G §2.4 \[C\]: instructions with a memory operand have no enable bit and
//!   pair by soft-dual parallelism; Table 6-1 gives the form no opcode). The delta register adopts the heads
//!   0x8A..0x8F, for the Lead3 and for a revision-2 core alike (`R2-SOFT-DUAL`, `L3-SD-FAMILY`, `L3-SD-LAYOUT`,
//!   `L3-SD-MEM`, `L3-SD-MAR`, `L3-SD-8A`, `L3-SD-8D`, `L3-SD-8F` \[D\]; the tag and the merged operand field are US
//!   6,658,578 FIG. 47's \[R\]): byte 0 is `1000 1` and the first opcode's bits 6-4, byte 2's bits 3-0 its bits 3-0, so
//!   the first opcode is `1ooo oooo` -- a row of A0h..FFh with its operand byte second (2, 3 or 4 bytes by its high
//!   nibble); byte 3 is the second's opcode byte and selects the class; then the first's bytes after its operand byte,
//!   then the second's. A **memory second** (A0h..FFh) makes the two operands one `XXXMMMYYYMMM` field in bytes 1-2
//!   (the first's the Xmem, the second's the Ymem, SPRU375G §3.4.2 \[C\]); a **MAR second** (`0001 cccc`) is Table
//!   6-1's `mar()` row of code `cccc` with its FDDD in byte 2's bits 7-4 and its byte 1 last, and the first keeps its
//!   whole operand byte. The forms the register does not decide (`L3-SD-UNDECIDED` (1)-(7): a byte 3 of neither class,
//!   a MAR code `xx11`, a member with no row (under the Lead3 an extended-register row is none), more than six bytes,
//!   [`SOFT_DUAL_MEM_EXCLUDED`], [`SOFT_DUAL_MAR_EXCLUDED`] and an extension under a MAR second, [`SOFT_DUAL_FLOW`])
//!   and the heads 0x88/0x89 (`L3-SD-88`) are the head's `Unknown`; the execution's refusal, (8), is the machine's. The
//!   `soft_dual` knob (default on) turns the form off.
//! - **The form TI's tools write**: under `Rev2`, `dbl(Lmem) = XAsrc` under the head 0xEB, in the reserved bits of
//!   `dbl(Lmem) = RETA` (`R2-XA-STORE`): the more specific row, as in the table's own pairs. A packet takes it as it
//!   takes the table's rows of an extended register (`R2-SOFT-DUAL`).
//! - **The Lead3's own encodings**: under `Lead3Mdp`, where Table 6-1 finds no row, the encodings the delta register
//!   adopts ([`DELTA_FORMS`]: `MDP05 = k7`, `MDP67 = k7`, their loads and stores, `nop_16`, and TI's hardware
//!   extensions' three, `copr()`, `copr(k6)` and `dbl(Lmem) = ACx, copr()`) decode as delta rows. The `copr()`
//!   qualifier (0x9B, `L3-COPR-QUAL`) pairs with the instruction before it as the other qualifiers do; this reference
//!   models no coprocessor, so a packet holding any of the three stops ([`is_copr`]). `Rev2` has the extensions' three
//!   (`R2-COPR`), `nop_16` (`R2-NOP16`) and the loads of MDP05 and MDP67, which set the pointers' page parts there
//!   (`R2-MDP-LOAD`).

use alloc::vec::Vec;

use crate::pattern::{Layout, layout, smem_ext_len};
use crate::shared::{Fields, PageModel, RawDecode, RawInsn, RowId, Sym};
use crate::table::{ROW_COUNT, ROWS};

/// Decoder options that change what decodes (not how instructions execute).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeKnobs {
    /// `Rev2` only: decode the two overlapping pairs to their more specific row (true) or stop as `Ambiguous`.
    pub rev2_most_specific: bool,
    /// Decode the soft-dual packets under the tag `10001` (heads 0x8A..0x8F), as the delta register adopts them
    /// (`L3-SD-FAMILY`, adopted \[D\]: every soft-dual packet on the six builds' reached paths decodes so;
    /// `R2-SOFT-DUAL` for a revision-2 core). Default on. Off: those heads are `Unknown` (Table 6-1 leaves them
    /// unassigned \[C\]).
    pub soft_dual: bool,
    /// Which of the two paired `if (cond) execute(...)` opcodes (0x9E, 0x9F) is the second member of a pair: it pairs
    /// with the instruction before it and decides for that instruction. SPRU375G pp. 5-160 and 5-163 say only that "the
    /// assembler selects the opcode depending on the instruction position in a paralleled pair". Default 0x9E \[D\],
    /// the delta register's `L3-XCC-9E`: on the six builds each 0x9E follows an instruction it can make conditional and
    /// makes a legal pair with (never a program-control one), while the instruction after it is some 500 times a
    /// branch, call, return, repeat or execute-conditionally, which no execute-conditionally may control. The other
    /// head's reading is [`DecodeKnobs::xcc_after_previous`]'s (this reference's first reading, 0x9F the second member
    /// deciding for the packet after the pair and 0x9E a first member deciding for its partner, was an \[S\] from the
    /// enable bit's position).
    pub xcc_second_head: u8,
    /// Whether the paired head the knob above does not name (0x9F by default) is a pair's second too: its partner is
    /// the instruction before it, which runs whatever the condition, and its condition, read on the state before the
    /// packet, decides for the packet after the pair as a lone 0x96's does (the delta register's `L3-XCC-9F`). SPRU375G
    /// pp. 5-160, 5-161 and 5-163 name five uses, among them "with a previous instruction" (`previous_instruction ||
    /// if (cond) execute(...)`, then the conditional instruction or pair), and no opcode for any. This reading is
    /// adopted from the firmware's evidence, not from TI's text (\[D\]: the register's sites), so this crate's
    /// agreement with the core on it confirms nothing independently. Default on; off, a packet holding that head stops
    /// \[U\], as before the evidence.
    pub xcc_after_previous: bool,
}

impl Default for DecodeKnobs {
    fn default() -> Self {
        DecodeKnobs {
            rev2_most_specific: true,
            soft_dual: true,
            xcc_second_head: 0x9E,
            xcc_after_previous: true,
        }
    }
}

/// The rows that name an extended register (a field `XSSS` or `XDDD`: `popboth`, `pshboth`, `xdst = xsrc`,
/// `XAdst = mar(Smem)`, `XAdst = dbl(Lmem)`, `dbl(Lmem) = XAsrc`): delta rows under `Lead3Mdp`. The table test derives
/// the same six from the patterns.
pub const EXTENDED_REGISTER_ROWS: [u16; 6] = [106, 107, 212, 354, 363, 364];

/// Whether shared row `row` names an extended register: Table 6-1's six ([`EXTENDED_REGISTER_ROWS`]) or the tools' form
/// of the store (`R2-XA-STORE`).
#[must_use]
pub fn names_extended_register(row: RowId) -> bool {
    EXTENDED_REGISTER_ROWS.contains(&row.0) || is_tools_store(row)
}

/// Whether shared row `row` is the tools' form of the store of an extended register (`R2-XA-STORE`).
#[must_use]
pub fn is_tools_store(row: RowId) -> bool {
    delta_form(row).is_some_and(|f| f.id == "R2-XA-STORE")
}

/// The qualifier rows: `mmap()`, `readport()`, `writeport()`, `linear()`, `circular()`.
pub const QUALIFIER_ROWS: [u16; 5] = [220, 221, 222, 223, 224];

/// The paired forms of `if (cond) execute(...)` (heads 0x9E and 0x9F).
pub const XCC_PAIRED_ROWS: [u16; 4] = [225, 226, 227, 228];

/// The head of a paired `if (cond) execute(...)` row: 0x9E for rows 225 and 226, 0x9F for rows 227 and 228 (SPRU375G
/// Table 6-1, p. 6-9).
#[must_use]
pub fn xcc_paired_head(row: u16) -> Option<u8> {
    match row {
        225 | 226 => Some(0x9E),
        227 | 228 => Some(0x9F),
        _ => None,
    }
}

/// One encoding the delta register adopts beside Table 6-1's: its register row, its form (the order of the forms in the
/// row's `pattern`), its bit pattern in this crate's letters (the register's, spaced by bytes) and its algebraic
/// syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeltaForm {
    /// The register row's id (`ngfxe_c55x_deltas::Entry::id`).
    pub id: &'static str,
    /// The form's index within the row.
    pub form: u8,
    /// The bit pattern.
    pub pat: &'static str,
    /// The algebraic syntax.
    pub syn: &'static str,
}

/// The delta register's adopted encodings: the Lead3's (`L3-MDP-K7`, `L3-MDP-LOAD`, `L3-MDP-STORE`, `L3-NOP16`): the
/// DPH families' free codes carry MDP05 and MDP67, and 5Eh/5Fh 80h is `nop_16` (SPRU375G p. 5-315 lists `nop_16`
/// without an opcode) \[D, through the register\]; and TI's hardware extensions' (`L3-COPR-QUAL`, `L3-COPR-STORE`,
/// `L3-COPR-K6`) \[S, through the register\]; and the store of a 23-bit register as TI's tools write it for a
/// revision-2 core (`R2-XA-STORE`) \[D, through the register\]. A test holds each pattern to the register's own.
#[rustfmt::skip]
pub const DELTA_FORMS: [DeltaForm; 11] = [
    DeltaForm { id: "L3-MDP-K7", form: 0, pat: "0001011E xxxxxkkk kkkk0001", syn: "MDP05 = k7" },
    DeltaForm { id: "L3-MDP-K7", form: 1, pat: "0001011E xxxxxkkk kkkk0010", syn: "MDP67 = k7" },
    DeltaForm { id: "L3-MDP-LOAD", form: 0, pat: "11011100 AAAAAAAI 1101xx10", syn: "MDP05 = Smem" }, // not-a-model-name: opcode bit patterns
    DeltaForm { id: "L3-MDP-LOAD", form: 1, pat: "11011100 AAAAAAAI 1110xx10", syn: "MDP67 = Smem" }, // not-a-model-name: opcode bit patterns
    DeltaForm { id: "L3-MDP-STORE", form: 0, pat: "11100101 AAAAAAAI 110110xx", syn: "Smem = MDP05" },
    DeltaForm { id: "L3-MDP-STORE", form: 1, pat: "11100101 AAAAAAAI 111010xx", syn: "Smem = MDP67" },
    DeltaForm { id: "L3-NOP16", form: 0, pat: "0101111E 10000000", syn: "nop_16" },
    DeltaForm { id: "L3-COPR-QUAL", form: 0, pat: "10011011", syn: "copr()" },
    DeltaForm { id: "L3-COPR-STORE", form: 0, pat: "11101011 AAAAAAAI kkSS00kk", syn: "dbl(Lmem) = ACx, copr()" },
    DeltaForm { id: "L3-COPR-K6", form: 0, pat: "0101111E 01kkkkkk", syn: "copr(k6)" },
    DeltaForm { id: "R2-XA-STORE", form: 0, pat: "11101011 AAAAAAAI XSSS0101", syn: "dbl(Lmem) = XAsrc" }, // not-a-model-name: an opcode bit pattern
];

impl DeltaForm {
    /// Whether `model`'s decoder has this form: the Lead3's own (`L3-…`) under `Lead3Mdp`, the tools' (`R2-…`) under
    /// `Rev2`, `nop_16` (`L3-NOP16`, `R2-NOP16`), the page registers' loads (`L3-MDP-LOAD`, `R2-MDP-LOAD`) and the
    /// hardware extensions' three (`L3-COPR-…`, `R2-COPR`) under both.
    #[must_use]
    pub fn is_in(&self, model: PageModel) -> bool {
        matches!(self.id, "L3-NOP16" | "L3-MDP-LOAD")
            || self.id.starts_with("L3-COPR-")
            || self.id.starts_with("R2-") == (model == PageModel::Rev2)
    }
}

/// Whether shared row `row` is one of TI's hardware extensions' encodings (`L3-COPR-QUAL`, `L3-COPR-STORE`,
/// `L3-COPR-K6`): this reference models no coprocessor, and a packet holding one stops.
#[must_use]
pub fn is_copr(row: RowId) -> bool {
    delta_form(row).is_some_and(|f| f.id.starts_with("L3-COPR-"))
}

/// Whether shared row `row` is a qualifier: Table 6-1's five ([`QUALIFIER_ROWS`]) or the hardware extensions'
/// `copr()` (`L3-COPR-QUAL`), which pairs with the instruction before it as they do.
#[must_use]
pub fn is_qualifier(row: RowId) -> bool {
    QUALIFIER_ROWS.contains(&row.0) || delta_form(row).is_some_and(|f| f.id == "L3-COPR-QUAL")
}

/// The shared row number of a delta form: [`RowId::delta`] of the register row's index in
/// `ngfxe_c55x_deltas::ENTRIES` and the form \[S: the shared surface's own numbering, which the core's adapter takes
/// from here; the register names its rows, it does not number them\].
///
/// # Panics
/// When the register has no row `id` (a register change the test catches).
#[must_use]
pub fn delta_row(id: &str, form: u8) -> RowId {
    let i = ngfxe_c55x_deltas::ENTRIES
        .iter()
        .position(|e| e.id == id)
        .unwrap_or_else(|| panic!("the delta register has no row {id}"));
    RowId::delta(i, form)
}

/// The delta form a shared row number stands for.
#[must_use]
pub fn delta_form(row: RowId) -> Option<&'static DeltaForm> {
    DELTA_FORMS.iter().find(|f| delta_row(f.id, f.form) == row)
}

/// The rows a soft-dual packet with a memory second may not hold as either member -- the delta register's
/// `L3-SD-UNDECIDED` (5), whose names are SPRU374G's; each is identified here by its SPRU375G syntax:
///
/// - the six loads and stores of a byte, `dst = uns(high_byte(Smem))`, `dst = uns(low_byte(Smem))`, `ACx =
///   low_byte(Smem) << #SHIFTW`, `ACx = high_byte(Smem) << #SHIFTW`, `high_byte(Smem) = src`, `low_byte(Smem) = src`
///   (SPRU375G §2.4 p. 2-5 \[C\]);
/// - the instructions that read and write one memory location, `bit(Smem, src) = #1`, `= #0`, `cbit(Smem, src)` and
///   the `TCx = bit(Smem, k4)` forms that set, clear or complement the bit (p. 2-6 \[C\]);
/// - `delay(Smem)` (p. 5-212) and `ACx = rnd(ACx + (Smem * coef(Cmem))) [, T3 = Smem], delay(Smem)` (p. 5-285): "the
///   soft dual memory addressing mode mechanism cannot be applied" \[C\];
/// - the register-bit rows, whose addressing byte is a `Baddr` (`bit(src, Baddr) = #1`, `= #0`, `bit(src,
///   pair(Baddr))`, `cbit(src, Baddr)`, `TCx = bit(src, Baddr)`);
/// - the stack rows with a memory operand, `push(Smem)`, `push(dbl(Lmem))`, `dbl(Lmem) = pop()`, `Smem = pop()`,
///   `push(src, Smem)`, `dst, Smem = pop()`;
/// - the memory-to-memory moves through `coef(Cmem)`: `Smem = coef(Cmem)`, `coef(Cmem) = Smem`, `Lmem =
///   dbl(coef(Cmem))`, `dbl(coef(Cmem)) = Lmem`.
///
/// The last three groups are the patent's address-generator classes outside its soft-dual subset (US 6,658,578 §5.7.4,
/// Tables 43-44 \[R\]), which the register takes as stops \[U\].
#[rustfmt::skip]
pub const SOFT_DUAL_MEM_EXCLUDED: [u16; 32] = [
    292, 293, 300, 301, 313, 314,
    302, 303, 304, 305, 306, 307, 308, 309, 310,
    233, 239,
    349, 350, 351, 352, 353,
    232, 234, 235, 236, 311, 312,
    373, 374, 375, 376,
];

/// The rows a soft-dual packet with a MAR second may not hold as its first member (`L3-SD-UNDECIDED` (6)):
/// `delay(Smem)` and the MAC with a parallel `delay(Smem)` (SPRU375G pp. 5-212, 5-285 \[C\]).
pub const SOFT_DUAL_MAR_EXCLUDED: [u16; 2] = [233, 239];

/// The one row with an operand byte second that changes the flow, `if (ARn_mod != #0) goto L16`: no soft-dual member
/// (`L3-SD-UNDECIDED` (7); the patent's `P_MOD` class, US 6,658,578 Table 43 \[R\]).
pub const SOFT_DUAL_FLOW: u16 = 393;

/// The `mar()` rows a MAR second can be, by the code nibble `cccc` of its last byte (SPRU375G Table 6-1 p. 6-3:
/// `mar(TAy + TAx)` 0000/1000, `mar(TAy = TAx)` 0001/1001, `mar(TAy - TAx)` 0010/1010, `mar(TAx + P8)` 0100/1100,
/// `mar(TAx = P8)` 0101/1101, `mar(TAx - P8)` 0110/1110); the codes `xx11` have none (`L3-SD-UNDECIDED` (2)).
#[must_use]
pub const fn soft_dual_mar_row(code: u8) -> Option<u16> {
    match code & 0x0F {
        c if c & 3 == 3 => None,
        c => Some(30 + (c >> 2 & 1) as u16 * 3 + (c >> 3) as u16 * 6 + (c & 3) as u16),
    }
}

/// The two soft-dual classes (`L3-SD-FAMILY`: byte 3 selects).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoftForm {
    /// A memory second, byte 3 in A0h..FFh (`L3-SD-MEM`).
    Mem,
    /// A MAR second, byte 3 = `0001 cccc` (`L3-SD-MAR`).
    Mar,
}

impl SoftForm {
    /// Both, in order.
    pub const ALL: [SoftForm; 2] = [SoftForm::Mem, SoftForm::Mar];

    /// The register row that adopts the class.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            SoftForm::Mem => "L3-SD-MEM",
            SoftForm::Mar => "L3-SD-MAR",
        }
    }

    /// The shared row number the drivers report the class under: its register row's form 0 ([`delta_row`]) \[S\].
    #[must_use]
    pub fn row(self) -> RowId {
        delta_row(self.id(), 0)
    }

    /// The class a shared row number stands for, if it is one of the two.
    #[must_use]
    pub fn of_row(row: RowId) -> Option<SoftForm> {
        SoftForm::ALL.into_iter().find(|f| f.row() == row)
    }
}

/// A decoded soft-dual packet's class and what its execution needs besides its members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftClass {
    /// A memory second (`L3-SD-MEM`): the Xmem, the first's operand, and the Ymem, the second's, each an auxiliary
    /// register and a dual modifier code `MMM` (SPRU375G Table 6-2 p. 6-21).
    Mem {
        /// The Xmem's (AR, MMM).
        x: (u8, u8),
        /// The Ymem's (AR, MMM).
        y: (u8, u8),
    },
    /// A MAR second (`L3-SD-MAR`): the first reads its own operand byte, the second is a `mar()` row.
    Mar,
}

impl SoftClass {
    /// The class's form.
    #[must_use]
    pub fn form(self) -> SoftForm {
        match self {
            SoftClass::Mem { .. } => SoftForm::Mem,
            SoftClass::Mar => SoftForm::Mar,
        }
    }
}

/// The length of a row with its operand byte second, from its opcode byte (SPRU375G Table 6-1: A0h-CFh two bytes,
/// D0h-EFh three, F0h-FFh four \[C\]; the delta register's `L3-SD-8A`, `L3-SD-8D`, `L3-SD-8F`).
#[must_use]
pub const fn memory_row_len(opcode: u8) -> u8 {
    match opcode >> 4 {
        0xA..=0xC => 2,
        0xD | 0xE => 3,
        _ => 4,
    }
}

/// How the second member of a packet joined the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// Its parallel enable bit is set.
    EnableBit,
    /// It is a qualifier.
    Qualifier,
    /// It is the paired `if (cond) execute` head the knob names: a pair's second, deciding for the instruction
    /// before it.
    XccSecond,
    /// It is the other paired `if (cond) execute` head, under [`DecodeKnobs::xcc_after_previous`]: a pair's second
    /// deciding for the packet after the pair (`L3-XCC-9F`, adopted from the firmware's evidence).
    XccAfter,
}

/// One execution packet: an instruction, or two executed in parallel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packet {
    /// One instruction.
    One(RawInsn),
    /// Two instructions, and how they joined.
    Two(RawInsn, RawInsn, Join),
    /// A soft-dual packet (`L3-SD-FAMILY`): its two instructions as [`RawDecode::SoftDual`] gives them, and its class
    /// with the Xmem/Ymem codes a memory second carries.
    SoftDual(RawInsn, RawInsn, SoftClass),
    /// The first instruction does not decode.
    Stop(RawDecode),
    /// The bytes decode, but not to a packet the rules allow: a qualifier with no instruction before it, a pair
    /// longer than 6 bytes (SPRU375G §2.2), a qualifier after a paired instruction.
    Illegal(&'static str),
}

/// The decoder of one page model.
#[derive(Clone, Debug)]
pub struct Decoder {
    model: PageModel,
    knobs: DecodeKnobs,
    layouts: Vec<Layout>,
    by_head: Vec<Vec<u16>>,
    /// `Lead3Mdp`: the adopted delta forms, by shared row number.
    deltas: Vec<(u16, Layout)>,
}

impl Decoder {
    /// The decoder of `model` with the default knobs.
    #[must_use]
    pub fn new(model: PageModel) -> Self {
        Self::with_knobs(model, DecodeKnobs::default())
    }

    /// The decoder of `model` with `knobs`.
    #[must_use]
    pub fn with_knobs(model: PageModel, knobs: DecodeKnobs) -> Self {
        let layouts: Vec<Layout> = ROWS.iter().map(|r| layout(r.pat)).collect();
        let mut by_head = alloc::vec![Vec::new(); 256];
        for (i, l) in layouts.iter().enumerate() {
            let shift = u32::from(l.len - 1) * 8;
            let (m, v) = ((l.mask >> shift) as u8, (l.value >> shift) as u8);
            for (h, rows) in by_head.iter_mut().enumerate() {
                if (h as u8) & m == v {
                    rows.push((i + 1) as u16);
                }
            }
        }
        let deltas = DELTA_FORMS
            .iter()
            .filter(|f| f.is_in(model))
            .map(|f| (delta_row(f.id, f.form).0, layout(f.pat)))
            .collect();
        Decoder {
            model,
            knobs,
            layouts,
            by_head,
            deltas,
        }
    }

    /// The page model.
    #[must_use]
    pub fn model(&self) -> PageModel {
        self.model
    }

    /// The knobs.
    #[must_use]
    pub fn knobs(&self) -> DecodeKnobs {
        self.knobs
    }

    /// Row `id`'s layout (1..=393, or a delta row this decoder decodes).
    ///
    /// # Panics
    /// On a row this decoder does not have.
    #[must_use]
    pub fn layout(&self, id: u16) -> &Layout {
        if RowId(id).is_delta() {
            return self
                .deltas
                .iter()
                .find(|(r, _)| *r == id)
                .map(|(_, l)| l)
                .unwrap_or_else(|| panic!("no delta row {id} under {:?}", self.model));
        }
        &self.layouts[usize::from(id) - 1]
    }

    /// Does this decoder have row `id` (a Table 6-1 row, or a delta row of its page model)?
    #[must_use]
    pub fn has_row(&self, id: u16) -> bool {
        (1..=ROW_COUNT).contains(&usize::from(id)) || self.deltas.iter().any(|(r, _)| *r == id)
    }

    /// The delta rows this decoder decodes: its page model's ([`DeltaForm::is_in`]).
    pub fn delta_rows(&self) -> impl Iterator<Item = u16> + '_ {
        self.deltas.iter().map(|(r, _)| *r)
    }

    /// The rows whose first byte matches `head`.
    #[must_use]
    pub fn rows_for_head(&self, head: u8) -> &[u16] {
        &self.by_head[usize::from(head)]
    }

    /// The heads no row matches: Table 6-1 leaves them unassigned. 0x88..0x8F are among them; with the `soft_dual`
    /// knob, 0x8A..0x8F carry soft-dual packets ([`Decoder::soft_dual_head`]), which are no row.
    #[must_use]
    pub fn unassigned_heads(&self) -> Vec<u8> {
        (0..=255u8)
            .filter(|h| self.by_head[usize::from(*h)].is_empty())
            .collect()
    }

    fn matches(&self, id: u16, bytes: &[u8]) -> Option<bool> {
        let l = self.layout(id);
        let n = usize::from(l.len);
        if bytes.len() < n {
            return None;
        }
        let w = be(&bytes[..n]);
        Some(w & l.mask == l.value)
    }

    /// Does this decoder read `head` as a soft-dual packet's (with the `soft_dual` knob, heads 0x88..0x8F; 0x88 and
    /// 0x89 then stop, `L3-SD-88`)?
    #[must_use]
    pub fn soft_dual_head(&self, head: u8) -> bool {
        head & 0xF8 == 0x88 && self.knobs.soft_dual
    }

    /// Decodes the instruction at `bytes[0]`: one row, or a whole soft-dual packet.
    #[must_use]
    pub fn decode(&self, bytes: &[u8]) -> RawDecode {
        let Some(&head) = bytes.first() else {
            return RawDecode::Truncated;
        };
        if self.soft_dual_head(head) {
            return match self.soft_dual(bytes) {
                Ok((first, second, _)) => RawDecode::SoftDual {
                    first,
                    second,
                    len: first.len + second.len,
                },
                Err(no) => no.report(bytes),
            };
        }
        let first16 = (u16::from(head) << 8) | u16::from(bytes.get(1).copied().unwrap_or(0));
        if self.model == PageModel::Rev2
            && let Some(row) = self.delta_at(bytes)
        {
            // the tools' form lies in a Table 6-1 row's reserved bits and has more fixed bits than that row
            return self.extract(row, bytes);
        }
        let mut hits: Vec<u16> = Vec::new();
        for &id in self.rows_for_head(head) {
            match self.matches(id, bytes) {
                Some(true) => hits.push(id),
                Some(false) => {}
                None => return RawDecode::Truncated,
            }
        }
        let id = match hits.as_slice() {
            [] => {
                // the Lead3's adopted encodings, where Table 6-1 has no row
                return match self.delta_at(bytes) {
                    Some(row) => self.extract(row, bytes),
                    None => RawDecode::Unknown { head, first16 },
                };
            }
            [one] => *one,
            [a, b] => {
                let pair = [RowId(*a), RowId(*b)];
                let ext_a = EXTENDED_REGISTER_ROWS.contains(a);
                let ext_b = EXTENDED_REGISTER_ROWS.contains(b);
                match self.model {
                    PageModel::Lead3Mdp if ext_a || ext_b => {
                        return RawDecode::Delta {
                            row: RowId(if ext_a { *a } else { *b }),
                        };
                    }
                    PageModel::Rev2 if self.knobs.rev2_most_specific => {
                        let (fa, fb) = (self.layout(*a).fixed_bits(), self.layout(*b).fixed_bits());
                        if fa == fb {
                            return RawDecode::Ambiguous { rows: pair };
                        }
                        if fa > fb { *a } else { *b }
                    }
                    _ => return RawDecode::Ambiguous { rows: pair },
                }
            }
            _ => panic!("more than two rows match {first16:04x}: the overlap test would have failed"),
        };
        if self.model == PageModel::Lead3Mdp && EXTENDED_REGISTER_ROWS.contains(&id) {
            return RawDecode::Delta { row: RowId(id) };
        }
        self.extract(id, bytes)
    }

    /// The delta row of this decoder's page model `bytes` match, if one.
    fn delta_at(&self, bytes: &[u8]) -> Option<u16> {
        self.deltas
            .iter()
            .find(|(_, l)| {
                let n = usize::from(l.len);
                bytes.len() >= n && be(&bytes[..n]) & l.mask == l.value
            })
            .map(|(row, _)| *row)
    }

    /// Extracts row `id`'s fields from `bytes` (which match it), the addressing extension included.
    #[must_use]
    pub fn extract(&self, id: u16, bytes: &[u8]) -> RawDecode {
        let l = self.layout(id);
        let n = usize::from(l.len);
        let w = be(&bytes[..n]);
        let mut fields = Fields::new();
        let mut ext = 0usize;
        for f in &l.fields {
            let v = field_value(w, l.len, f.pos, f.width);
            fields.push(f.sym, v);
            if f.sym == Sym::Smem {
                ext = usize::from(smem_ext_len(v as u8));
            }
        }
        if bytes.len() < n + ext {
            return RawDecode::Truncated;
        }
        match ext {
            2 => fields.push(Sym::Ext16, be(&bytes[n..n + 2]) as u32),
            3 => fields.push(Sym::Ext24, be(&bytes[n..n + 3]) as u32),
            _ => {}
        }
        RawDecode::Insn(RawInsn {
            row: RowId(id),
            len: (n + ext) as u8,
            fields,
        })
    }

    /// Decodes the execution packet at `bytes[0]`.
    #[must_use]
    pub fn decode_packet(&self, bytes: &[u8]) -> Packet {
        // a soft-dual packet is whole in its own bytes and pairs with nothing before or after it (`L3-SD-FAMILY`)
        if bytes.first().is_some_and(|h| self.soft_dual_head(*h)) {
            return match self.soft_dual(bytes) {
                Ok((a, b, class)) => Packet::SoftDual(a, b, class),
                Err(no) => Packet::Stop(no.report(bytes)),
            };
        }
        let a = match self.decode(bytes) {
            RawDecode::Insn(a) => a,
            other => return Packet::Stop(other),
        };
        if is_qualifier(a.row) {
            return Packet::Illegal("a qualifier with no instruction before it");
        }
        let la = usize::from(a.len);
        let b = match self.decode(&bytes[la..]) {
            RawDecode::Insn(b) => b,
            _ => return Packet::One(a),
        };
        let join = if is_qualifier(b.row) {
            Some(Join::Qualifier)
        } else if XCC_PAIRED_ROWS.contains(&b.row.0) && bytes[la] == self.knobs.xcc_second_head {
            Some(Join::XccSecond)
        } else if XCC_PAIRED_ROWS.contains(&b.row.0) && self.knobs.xcc_after_previous {
            Some(Join::XccAfter)
        } else if b.fields.as_slice().iter().any(|(s, v)| *s == Sym::E && *v == 1) {
            Some(Join::EnableBit)
        } else {
            None
        };
        let Some(join) = join else {
            return Packet::One(a);
        };
        if la + usize::from(b.len) > 6 {
            return Packet::Illegal("a parallel pair longer than 6 bytes");
        }
        if join != Join::Qualifier {
            // a qualifier right after a pair would qualify an instruction that is already paired
            if let RawDecode::Insn(c) = self.decode(&bytes[la + usize::from(b.len)..])
                && is_qualifier(c.row)
            {
                return Packet::Illegal("a qualifier after a parallel pair");
            }
        }
        Packet::Two(a, b, join)
    }

    /// A soft-dual packet at `bytes[0]` (the caller has checked the head, [`Decoder::soft_dual_head`]): its two members
    /// and its class, or what the head reports instead -- `Unknown` for the heads 0x88/0x89 (`L3-SD-88`) and for the
    /// forms the delta register does not decide (`L3-SD-UNDECIDED` (1)-(7)), `Truncated` when the bytes end inside the
    /// packet (whose length bytes 0-3 give).
    ///
    /// The layout (`L3-SD-LAYOUT`, `L3-SD-MEM`, `L3-SD-MAR` \[D\]): byte 0 is `1000 1` and the first opcode's bits 6-4,
    /// byte 2's bits 3-0 are its bits 3-0, and its bit 7 is 1 (US 6,658,578 §5.7.2: the memory instructions lie in
    /// 80h-FFh, so the tag drops it \[R\]); byte 3 is the second's opcode byte; then come the first's bytes after its
    /// operand byte, then the second's. Each member is decoded as revision 2 writes it -- its opcode byte, an operand
    /// byte, its bytes after it -- by this decoder's own table, so a member is a Table 6-1 row or an adopted Lead3 row
    /// ([`DELTA_FORMS`]); a member that does not decode to one is refusal (3), and so is a row of an extended register
    /// under the Lead3 (`L3-XAR`), where revision 2 has it as a member (`R2-SOFT-DUAL`). With a memory second the
    /// packet carries no operand byte, and the members are found with an operand byte of no extension standing in (a
    /// row's operand byte holds no fixed bit).
    fn soft_dual(&self, bytes: &[u8]) -> Result<(RawInsn, RawInsn, SoftClass), NoPacket> {
        let head = bytes[0];
        let refused = NoPacket::Refused;
        // 0x88 and 0x89 would carry a first opcode 80h-9Fh, where no row has its operand byte second (`L3-SD-88`)
        if head & 0x06 == 0 {
            return Err(refused);
        }
        if bytes.len() < 4 {
            return Err(NoPacket::Truncated);
        }
        let (b1, b2, op2) = (bytes[1], bytes[2], bytes[3]);
        let op1 = 0x80 | ((head & 7) << 4) | (b2 & 0x0F);
        let form = match op2 {
            0xA0..=0xFF => SoftForm::Mem,
            0x10..=0x1F => SoftForm::Mar,
            // (1) a second opcode byte that is neither a memory row's nor a MAR row's
            _ => return Err(refused),
        };
        let code = op2 & 0x0F;
        if form == SoftForm::Mar && soft_dual_mar_row(code).is_none() {
            // (2) a MAR code 0011, 0111, 1011 or 1111
            return Err(refused);
        }
        let len1 = memory_row_len(op1);
        let len2 = match form {
            SoftForm::Mem => memory_row_len(op2),
            SoftForm::Mar => 3,
        };
        let total = usize::from(len1 + len2);
        if total > 6 {
            // (4) more than six bytes (SPRU375G §2.2: "total size of both instructions may not exceed 6 bytes" [C])
            return Err(refused);
        }
        if bytes.len() < total {
            return Err(NoPacket::Truncated);
        }
        let split = 4 + usize::from(len1) - 2;
        let (after1, after2) = (&bytes[4..split], &bytes[split..total]);
        let stand_in = 0x01; // *AR0: no extension
        let first_operand = match form {
            SoftForm::Mem => stand_in,
            // (6) a MAR second's first keeps its operand byte, which may not ask for an extension (SPRU375G §2.2: no
            // 16- or 23-bit addressing constant in a pair [C])
            SoftForm::Mar if smem_ext_len(b1) != 0 => return Err(refused),
            SoftForm::Mar => b1,
        };
        let mut e1 = alloc::vec![op1, first_operand];
        e1.extend_from_slice(after1);
        let e2 = match form {
            SoftForm::Mem => {
                let mut e = alloc::vec![op2, stand_in];
                e.extend_from_slice(after2);
                e
            }
            // the MAR row as revision 2 writes it: `0001 010E` with E clear, its byte 1, `FDDD cccc`
            SoftForm::Mar => alloc::vec![0x14, after2[0], (b2 & 0xF0) | code],
        };
        let (RawDecode::Insn(mut a), RawDecode::Insn(mut b)) = (self.decode(&e1), self.decode(&e2)) else {
            // (3) a member with no row, or a Lead3 stop row (`L3-XAR`, alone or in its overlapping pair)
            return Err(refused);
        };
        if a.len != len1 || b.len != len2 {
            return Err(refused);
        }
        let (r1, r2) = (a.row.0, b.row.0);
        let excluded = match form {
            // (5)
            SoftForm::Mem => SOFT_DUAL_MEM_EXCLUDED.contains(&r1) || SOFT_DUAL_MEM_EXCLUDED.contains(&r2),
            // (6)
            SoftForm::Mar => SOFT_DUAL_MAR_EXCLUDED.contains(&r1),
        };
        // (7) a member that changes the flow
        if excluded || r1 == SOFT_DUAL_FLOW || r2 == SOFT_DUAL_FLOW {
            return Err(refused);
        }
        let class = match form {
            SoftForm::Mem => {
                // byte 1 `XXXMMMYY`, byte 2 `YMMM oooo` (US 6,658,578 FIG. 47's merged field [R]; SPRU375G §3.4.2: the
                // first's operand is the Xmem, the second's the Ymem [C])
                let x = (b1 >> 5, (b1 >> 2) & 7);
                let y = (((b1 & 3) << 1) | (b2 >> 7), (b2 >> 4) & 7);
                a.fields = with_dual_operand(&a.fields, (Sym::XAr, Sym::XMod), x);
                b.fields = with_dual_operand(&b.fields, (Sym::YAr, Sym::YMod), y);
                SoftClass::Mem { x, y }
            }
            SoftForm::Mar => SoftClass::Mar,
        };
        Ok((a, b, class))
    }
}

/// Why the bytes at a soft-dual head are no packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoPacket {
    /// A form the delta register does not decide, or 0x88/0x89: the head's unknown form.
    Refused,
    /// The bytes end inside the packet.
    Truncated,
}

impl NoPacket {
    /// What the decoder reports for `bytes`.
    fn report(self, bytes: &[u8]) -> RawDecode {
        match self {
            NoPacket::Refused => RawDecode::Unknown {
                head: bytes[0],
                first16: (u16::from(bytes[0]) << 8) | u16::from(bytes.get(1).copied().unwrap_or(0)),
            },
            NoPacket::Truncated => RawDecode::Truncated,
        }
    }
}

/// `fields` with the Smem field replaced in place by a dual operand's register and modifier fields.
fn with_dual_operand(fields: &Fields, (ar, md): (Sym, Sym), (n, m): (u8, u8)) -> Fields {
    let mut out = Fields::new();
    for &(s, v) in fields.as_slice() {
        if s == Sym::Smem {
            out.push(ar, u32::from(n));
            out.push(md, u32::from(m));
        } else {
            out.push(s, v);
        }
    }
    out
}

/// `bytes` as a big-endian integer (at most 8 bytes).
#[must_use]
pub fn be(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b))
}

/// The value of the field at `pos` (0 = the first byte's most significant bit), `width` bits wide, in a `len`-byte
/// word.
#[must_use]
pub fn field_value(word: u64, len: u8, pos: u8, width: u8) -> u32 {
    let total = u32::from(len) * 8;
    let shift = total - u32::from(pos) - u32::from(width);
    ((word >> shift) & ((1u64 << width) - 1)) as u32
}
