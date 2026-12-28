// SPDX-License-Identifier: MPL-2.0

//! The encoding table as data: one [`Row`] per opcode row of SPRU374G Table 6-1 ("Instruction Set Opcodes", pp. 6-2 to
//! 6-14, 393 rows), one per Lead3 delta, and one for the form TI's tools write that the table prints otherwise, each
//! with its citation and evidence tag.
//!
//! The bit notation is this crate's own, not the manual's: TI's field letters are ambiguous across rows (`D` is
//! an accumulator, a register nibble or a data address; `S` a source, a shift or part of `SHIFTW`), so each field
//! kind has one letter here (the alphabet is [`crate::field::ALPHABET`]). A pattern lists the opcode bytes most
//! significant bit first, eight characters a byte, bytes separated by one space: `0`/`1` a fixed bit, `E` the
//! parallel-enable bit, `x` a bit the decoder ignores (the manual's reserved `x` and `n`), a letter a field bit (the
//! letters of one field concatenate, most significant first, even across bytes). The facts (which bits are fixed,
//! which carry which operand) are SPRU374G's; the notation and the operand templates are ours.
//!
//! What a row does not hold: the Smem/Lmem/Baddr extension (`*abs16(#k16)`, `*(#k23)`, `port(#k16)`,
//! `*ARn(#K16)`, `*+ARn(#K16)`, `*CDP(#K16)`, `*+CDP(#K16)`: 2 or 3 bytes after the opcode, SPRU374G Table 6-2 and
//! §3.2) and the qualifier bytes that follow an instruction (`mmap`, `port`, `.LR`, `.CR`) belong to the length
//! engine ([`crate::decode`](mod@crate::decode)); the qualifiers are rows here too (role [`Role::Qualifier`]), so the table is the
//! manual's whole Table 6-1.
//!
//! Overlaps: two pairs of SPRU374G rows can match one byte string, both through a reserved `x` bit of the `0xED`
//! family: `SUB ACx, dbl(Lmem), ACy` (`… SSDD 010x`) and `MOV XAsrc, dbl(Lmem)` (`… XSSS 0101`) on a low nibble
//! `0101`; `MOV dbl(Lmem), pair(TAx)` (`… FDDD 111x`) and `MOV dbl(Lmem), XAdst` (`… XDDD 1111`) on `1111` (SPRU374G
//! Table 6-1 p. 6-13, and each instruction's own page). The decoder takes the row with more fixed bits (the `XA…` one)
//! \[S\]: the assembler writes a reserved `x` as 0. The tools' form of `MOV XAsrc, dbl(Lmem)` ([`Cite::Tools`]) lies
//! the same way in the reserved bits of `MOV RETA, dbl(Lmem)` (`0xEB`, `… xxxx 01xx`), and wins the same way.
//! `tests/table.rs` holds that these three are the only overlaps.
//!
//! Row ids are stable: a row's index in [`ROWS`] ([`crate::decode::RowId`]) is its id, and it never changes.
//! Table 6-1's 393 rows keep the manual's order (ids 0–392, pp. 6-2 to 6-14), the others follow in the order they were
//! adopted (393 on), a new row is only ever appended, and a corrected pattern or template keeps its row's id.
//! Claim a row by its id, not by its pattern. `tests/table.rs` pins every row's id, pattern and template to a digest, so
//! no change to a row lands unannounced.

/// What an instruction does to the flow of control, for recursive descent and the disassembler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flow {
    /// Falls through (repeats, `XCC` and `IDLE` included: control continues at the next instruction).
    Seq,
    /// An unconditional branch to a static target.
    Jump,
    /// A conditional branch to a static target; falls through otherwise.
    CondJump,
    /// A call to a static target; returns to the next instruction.
    Call,
    /// A conditional call.
    CondCall,
    /// A return.
    Ret,
    /// A conditional return; falls through otherwise.
    CondRet,
    /// The return from an interrupt.
    Reti,
    /// A branch to an accumulator's content (no static target).
    JumpInd,
    /// A call to an accumulator's content.
    CallInd,
    /// `INTR`/`TRAP`: a software interrupt through the vector table; returns to the next instruction.
    Trap,
    /// `RESET`: a software reset; control does not come back.
    Reset,
    /// `IDLE`: stops until an interrupt, then continues at the next instruction.
    Idle,
    /// `XCC`/`XCCPART`: executes what follows conditionally; control continues at the next instruction.
    CondExec,
}

impl Flow {
    /// Whether control can reach the next instruction.
    #[must_use]
    pub const fn falls_through(self) -> bool {
        !matches!(self, Flow::Jump | Flow::Ret | Flow::Reti | Flow::JumpInd | Flow::Reset)
    }

    /// Whether the instruction names a static target (a branch or call with a label or an absolute address).
    #[must_use]
    pub const fn has_target(self) -> bool {
        matches!(self, Flow::Jump | Flow::CondJump | Flow::Call | Flow::CondCall)
    }
}

/// An operand qualifier: a one-byte row that modifies the instruction it follows (SPRU374G Table 6-1, p. 6-9;
/// pp. 5-149, 5-161, 5-237, 5-363).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Qual {
    /// `mmap` (`0x98`): a direct (`@dma`) access goes to the memory-mapped registers.
    Mmap,
    /// `port()` read (`0x99`): the read memory operand is in I/O space. SPRU374G lists `0x99` and `0x9A` both as
    /// `port(Smem)`; which is the read and which the write is \[D\]: the order of its page (read operands first) and
    /// the firmware's use (`0x99` after loads, `0x9A` after stores).
    PortRead,
    /// `port()` write (`0x9A`): the written memory operand is in I/O space.
    PortWrite,
    /// `.LR` (`0x9C`): linear addressing for this instruction whatever `ST2_55` says.
    Lr,
    /// `.CR` (`0x9D`): circular addressing for this instruction.
    Cr,
    /// `copr()` (`0x9B`), a Lead3 delta (the delta register's `L3-COPR-QUAL`): the instruction is one of TI's hardware
    /// extensions', its operation the coprocessor's ([`crate::copr`]). Revision 2's reading has no such qualifier: there
    /// `0x9B` is an unassigned head.
    Copr,
}

impl Qual {
    /// The byte.
    #[must_use]
    pub const fn byte(self) -> u8 {
        match self {
            Qual::Mmap => 0x98,
            Qual::PortRead => 0x99,
            Qual::PortWrite => 0x9A,
            Qual::Lr => 0x9C,
            Qual::Cr => 0x9D,
            Qual::Copr => 0x9B,
        }
    }

    /// The qualifier a byte is in either reading, if it is one (`copr()` only in the Lead3's: [`Qual::of_in`]).
    #[must_use]
    pub const fn of(byte: u8) -> Option<Qual> {
        match byte {
            0x98 => Some(Qual::Mmap),
            0x99 => Some(Qual::PortRead),
            0x9A => Some(Qual::PortWrite),
            0x9B => Some(Qual::Copr),
            0x9C => Some(Qual::Lr),
            0x9D => Some(Qual::Cr),
            _ => None,
        }
    }

    /// The qualifier a byte is in the reading `rows`: revision 2's has Table 6-1's five, the Lead3's `copr()` too.
    #[must_use]
    pub const fn of_in(byte: u8, rows: crate::decode::Rows) -> Option<Qual> {
        match Qual::of(byte) {
            Some(Qual::Copr) if matches!(rows, crate::decode::Rows::Rev2) => None,
            q => q,
        }
    }

    /// Its bit in a qualifier set.
    #[must_use]
    pub const fn bit(self) -> u8 {
        match self {
            Qual::Mmap => 1,
            Qual::PortRead => 2,
            Qual::PortWrite => 4,
            Qual::Lr => 8,
            Qual::Cr => 16,
            Qual::Copr => 32,
        }
    }
}

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// An instruction.
    Insn,
    /// An operand qualifier: never an instruction of its own ("cannot be executed as a stand-alone instruction",
    /// SPRU374G pp. 5-149, 5-237, 5-363).
    Qualifier(Qual),
    /// A Lead3 form whose decode is unknown: the decoder stops there and reports the row
    /// ([`crate::decode::Unknown::Listed`]), never guessing a length or an effect.
    Stop,
    /// A soft-dual packet (the delta register's `L3-SD-FAMILY`, `R2-SOFT-DUAL`): two instructions in one encoding,
    /// which the decoder reads itself ([`crate::soft_dual`]), never through the first-byte index. The row names the
    /// packet; [`crate::Insn::soft_dual`] its members.
    SoftDual,
}

/// An evidence tag (`CONTRIBUTING.md#evidence-tags`): the delta register's, which the rows of both tables carry.
pub use ngfxe_c55x_deltas::Tag;

/// Where a row comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cite {
    /// SPRU374G Table 6-1, on page `6-<page>`.
    Table61 {
        /// The page within chapter 6 (2 to 14).
        page: u8,
    },
    /// A Lead3 delta, a form the firmware uses that SPRU374G does not assign: the id (`L3-…`) of the delta register's
    /// row that holds its evidence (`ngfxe_c55x_deltas::entry`).
    Delta(&'static str),
    /// A form TI's own tools write for a revision-2 core where Table 6-1 prints another: the id (`R2-…`) of the delta
    /// register's row that holds its evidence. A row of revision 2's reading alone ([`crate::decode::Rows::Rev2`]).
    Tools(&'static str),
}

/// The longest opcode a row has (the `BCC P24`/`CALLCC P24` rows: 5 bytes).
pub const MAX_OPCODE: usize = 5;

/// One encoding row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The opcode bits in this crate's notation.
    pub bits: &'static str,
    /// The operand template the disassembler prints ([`crate::disasm`]); for a qualifier, its own name.
    pub syntax: &'static str,
    /// Its flow class.
    pub flow: Flow,
    /// Instruction or qualifier.
    pub role: Role,
    /// Its source.
    pub cite: Cite,
    /// Its evidence tag.
    pub tag: Tag,
    /// The opcode's length in bytes (1 to [`MAX_OPCODE`]), before any extension or qualifier.
    pub len: u8,
    /// The fixed bits, the opcode's first byte in bits 63..56 of the word.
    pub mask: u64,
    /// Their values, aligned as [`Row::mask`].
    pub value: u64,
    /// The bit (counted from bit 63 down) of the parallel-enable bit, if the row has one.
    pub e_bit: Option<u8>,
    /// The byte index of the Smem/Lmem/Baddr field (`M`), if the row has one.
    pub mem: Option<u8>,
    /// Whether the opcode itself makes the instruction the second of a pair, executing with the instruction before it
    /// although the row has no parallel-enable bit: the `0x9E` and `0x9F` `XCC`/`XCCPART` (SPRU374G p. 5-508 has the
    /// assembler select the opcode by the position in a paralleled pair; the delta register's `L3-XCC-9E` \[D\]: each
    /// `0x9E` follows the instruction it makes conditional; `L3-XCC-9F` \[D\]: each `0x9F` follows an instruction that
    /// runs whatever its condition, and decides for the bundle after the pair). [`crate::Insn::pairs_with_previous`]
    /// reads it.
    pub second: bool,
}

/// The delta rows a revision-2 core has too, by its own firmware's evidence: the soft-dual packets (`R2-SOFT-DUAL`) and
/// `NOP_16` (`R2-NOP16`), both of which SPRU374G describes without an opcode, and the loads `MOV Smem, MDP05/MDP67`
/// (`R2-MDP-LOAD`), which set the pointers' own page parts there.
const REV2_TOO: [&str; 3] = [L3_SD, L3_NOP16, L3_MDP_LOAD];

impl Row {
    /// Whether the reading `rows` has this row: Table 6-1's in both, the Lead3's own in its own but for the three
    /// deltas a revision-2 core has too, and the tools' form in revision 2's.
    #[must_use]
    pub fn is_in(&self, rows: crate::decode::Rows) -> bool {
        match (rows, self.cite) {
            (crate::decode::Rows::Rev2, Cite::Delta(d)) => REV2_TOO.contains(&d),
            (crate::decode::Rows::Lead3, Cite::Tools(_)) => false,
            _ => true,
        }
    }
}

/// Compiles a pattern into a row. Panics (at compile time: every row is a `const`) on a malformed pattern.
const fn compile(bits: &'static str, syntax: &'static str, flow: Flow, role: Role, cite: Cite, tag: Tag) -> Row {
    let b = bits.as_bytes();
    let mut i = 0;
    let mut bit: u32 = 0; // bits consumed
    let mut mask: u64 = 0;
    let mut value: u64 = 0;
    let mut e_bit: Option<u8> = None;
    let mut mem: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        i += 1;
        if c == b' ' {
            assert!(bit.is_multiple_of(8), "a space inside a byte");
            continue;
        }
        assert!(bit < 64, "a pattern longer than eight bytes");
        let pos = 63 - bit;
        match c {
            b'0' => mask |= 1 << pos,
            b'1' => {
                mask |= 1 << pos;
                value |= 1 << pos;
            }
            b'E' => {
                assert!(e_bit.is_none(), "two E bits");
                e_bit = Some(bit as u8);
            }
            b'M' => {
                let byte = (bit / 8) as u8;
                match mem {
                    None => mem = Some(byte),
                    Some(m) => assert!(m == byte, "the M field spans two bytes"),
                }
            }
            _ => assert!(crate::field::is_field_letter(c), "a character outside the alphabet"),
        }
        bit += 1;
    }
    assert!(bit.is_multiple_of(8) && bit > 0, "a pattern of whole bytes");
    let len = (bit / 8) as u8;
    assert!(len as usize <= MAX_OPCODE, "an opcode longer than the longest row");
    Row {
        bits,
        syntax,
        flow,
        role,
        cite,
        tag,
        len,
        mask,
        value,
        e_bit,
        mem,
        second: false,
    }
}

/// A SPRU374G Table 6-1 instruction row on page `6-<page>` \[C\].
const fn row(bits: &'static str, syntax: &'static str, flow: Flow, page: u8) -> Row {
    compile(bits, syntax, flow, Role::Insn, Cite::Table61 { page }, Tag::C)
}

/// A SPRU374G Table 6-1 instruction row \[C\] whose opcode pairs it with the instruction before it ([`Row::second`]:
/// the `0x9E` and `0x9F` `XCC`/`XCCPART`, `L3-XCC-9E` and `L3-XCC-9F` \[D\]).
const fn second(bits: &'static str, syntax: &'static str, flow: Flow, page: u8) -> Row {
    let mut r = row(bits, syntax, flow, page);
    r.second = true;
    r
}

/// A SPRU374G Table 6-1 qualifier row \[C\].
const fn qual(bits: &'static str, q: Qual, page: u8) -> Row {
    let name = match q {
        Qual::Mmap => "mmap",
        Qual::PortRead | Qual::PortWrite => "port",
        Qual::Lr => ".LR",
        Qual::Cr => ".CR",
        Qual::Copr => "copr()",
    };
    compile(
        bits,
        name,
        Flow::Seq,
        Role::Qualifier(q),
        Cite::Table61 { page },
        Tag::C,
    )
}

/// A Lead3 form whose decode is unknown: a stop row.
const fn stop(bits: &'static str, syntax: &'static str, d: &'static str) -> Row {
    compile(bits, syntax, Flow::Seq, Role::Stop, Cite::Delta(d), Tag::U)
}

/// A Lead3 delta qualifier row (`copr()`'s).
const fn delta_qual(bits: &'static str, q: Qual, d: &'static str, tag: Tag) -> Row {
    compile(bits, "copr()", Flow::Seq, Role::Qualifier(q), Cite::Delta(d), tag)
}

/// A Lead3 delta row.
const fn delta(bits: &'static str, syntax: &'static str, flow: Flow, d: &'static str, tag: Tag) -> Row {
    compile(bits, syntax, flow, Role::Insn, Cite::Delta(d), tag)
}

/// A form TI's tools write for a revision-2 core that Table 6-1 prints otherwise ([`Cite::Tools`]).
const fn tools(bits: &'static str, syntax: &'static str, flow: Flow, d: &'static str, tag: Tag) -> Row {
    compile(bits, syntax, flow, Role::Insn, Cite::Tools(d), tag)
}

/// The soft-dual packet row ([`Role::SoftDual`]): its three leading bytes (the head, the two operand-field
/// bytes); the packet's length is its two instructions' ([`crate::soft_dual`]).
const fn packet(bits: &'static str, syntax: &'static str, d: &'static str) -> Row {
    compile(bits, syntax, Flow::Seq, Role::SoftDual, Cite::Delta(d), Tag::D)
}

/// The soft-dual packet (heads `0x8A`–`0x8F`): two instructions in one encoding, run as a parallel pair.
/// Its delta-register row.
pub const L3_SD: &str = "L3-SD-FAMILY";

/// `MOV XAsrc, dbl(Lmem)` under the head `0xEB`, as TI's assembler writes it for a revision-2 core.
/// Its delta-register row.
pub const R2_XA_STORE: &str = "R2-XA-STORE";

/// `MOV k7, MDP05/MDP67`: the `MOV k7, DPH` family's codes `0001`/`0010`, which SPRU374G leaves out (it assigns `0000`
/// DPH, `0011` PDP, `0100`–`0110` BKxx, `1000`–`1010` CSR/BRCx).
/// Its delta-register row.
pub const L3_MDP_K7: &str = "L3-MDP-K7";

/// `MOV Smem, MDP05/MDP67`: the `MOV Smem, DPH` family's codes `1101`/`1110`, between DPH (`1100`) and PDP (`1111`).
/// Its delta-register row; `R2-MDP-LOAD` holds what a revision-2 core does with them.
pub const L3_MDP_LOAD: &str = "L3-MDP-LOAD";

/// `MOV MDP05/MDP67, Smem`: the `MOV DPH, Smem` family's codes `1101`/`1110`.
/// Its delta-register row.
pub const L3_MDP_STORE: &str = "L3-MDP-STORE";

/// `NOP_16`, the two-byte no-operation SPRU374G documents without an opcode (p. 5-344: "Instruction \[2\]
/// increments the PC by 2 bytes").
/// Its delta-register row; `R2-NOP16` holds revision 2's evidence.
pub const L3_NOP16: &str = "L3-NOP16";

/// The extended-register (`XARn`, `XSP`, `XSSP`, `XDP`, `XCDP`) rows of SPRU374G: the revision-2 page model, which the
/// Lead3's does not have.
/// Its delta-register row.
pub const L3_XAR: &str = "L3-XAR";

/// `copr()` (`0x9B`): TI's hardware-extension qualifier, after the instruction it makes one of the extensions'
/// ([`crate::copr`]).
/// Its delta-register row.
pub const L3_COPR_QUAL: &str = "L3-COPR-QUAL";

/// `copr(k6)` (`0x5E`/`0x5F` and `01kk kkkk`): the extensions' 16-bit form, the second of a parallel pair, which makes
/// the instruction before it one of the extensions' with the code `k6` ([`crate::copr`]).
/// Its delta-register row.
pub const L3_COPR_K6: &str = "L3-COPR-K6";

/// `dbl(Lmem) = ACx, copr()` (`0xEB` with bits 3-2 of its third byte `00`): the extensions' 24-bit form, a long store
/// whose partner in a parallel pair is one of the extensions' instructions; its `k` bits are the code's low four
/// ([`crate::copr`]).
/// Its delta-register row.
pub const L3_COPR_STORE: &str = "L3-COPR-STORE";

/// The table: SPRU374G Table 6-1 in its order (393 rows), then the Lead3 deltas. An index here is a row's stable id.
pub const ROWS: &[Row] = &[
    row("0000000E xCCCCCCC kkkkkkkk", "RPTCC {k}, {C}", Flow::Seq, 2),
    row("0000001E xCCCCCCC xxxxxxxx", "RETCC {C}", Flow::CondRet, 2),
    row("0000010E xCCCCCCC LLLLLLLL", "BCC {L}, {C}", Flow::CondJump, 2),
    row("0000011E LLLLLLLL LLLLLLLL", "B {L}", Flow::Jump, 2),
    row("0000100E LLLLLLLL LLLLLLLL", "CALL {L}", Flow::Call, 2),
    row("0000110E kkkkkkkk kkkkkkkk", "RPT {k}", Flow::Seq, 2),
    row("0000111E llllllll llllllll", "RPTB {l}", Flow::Seq, 2),
    row("0001000E ddss0000 xxhhhhhh", "AND {s} << {h}, {d}", Flow::Seq, 2),
    row("0001000E ddss0001 xxhhhhhh", "OR {s} << {h}, {d}", Flow::Seq, 2),
    row("0001000E ddss0010 xxhhhhhh", "XOR {s} << {h}, {d}", Flow::Seq, 2),
    row("0001000E ddss0011 xxhhhhhh", "ADD {s} << {h}, {d}", Flow::Seq, 2),
    row("0001000E ddss0100 xxhhhhhh", "SUB {s} << {h}, {d}", Flow::Seq, 2),
    row("0001000E ddss0101 xxhhhhhh", "SFTS {s}, {h}, {d}", Flow::Seq, 2),
    row("0001000E ddss0110 xxhhhhhh", "SFTSC {s}, {h}, {d}", Flow::Seq, 2),
    row("0001000E ddss0111 xxhhhhhh", "SFTL {s}, {h}, {d}", Flow::Seq, 2),
    row("0001000E xxss1000 xxTTxxxx", "EXP {s}, {T}", Flow::Seq, 2),
    row(
        "0001000E ddss1001 xxTTxxxx",
        "MANT {s}, {d} :: NEXP {s}, {T}",
        Flow::Seq,
        2,
    ),
    row("0001000E xxss1010 aaTTxxxq", "BCNT {s}, {a}, {q}, {T}", Flow::Seq, 2),
    row("0001000E ddss1100 aabbxxxx", "MAXDIFF {s}, {a}, {d}, {b}", Flow::Seq, 2), // not-a-model-name: an opcode bit pattern
    row(
        "0001000E ddss1101 aabbxxxj", // not-a-model-name: an opcode bit pattern
        "DMAXDIFF {s}, {a}, {d}, {b}, {j}",
        Flow::Seq,
        2,
    ),
    row("0001000E ddss1110 aabbxxxx", "MINDIFF {s}, {a}, {d}, {b}", Flow::Seq, 2), // not-a-model-name: an opcode bit pattern
    row(
        "0001000E ddss1111 aabbxxxj",
        "DMINDIFF {s}, {a}, {d}, {b}, {j}",
        Flow::Seq,
        2,
    ),
    row("0001001E SSSSRR00 DDDDxuxq", "CMP[u:U] {S} {R} {D}, {q}", Flow::Seq, 2),
    row(
        "0001001E SSSSRR01 DDDD0upq",
        "CMPAND[u:U] {S} {R} {D}, {p}, {q}",
        Flow::Seq,
        2,
    ),
    row(
        "0001001E SSSSRR01 DDDD1upq",
        "CMPAND[u:U] {S} {R} {D}, !{p}, {q}",
        Flow::Seq,
        2,
    ),
    row(
        "0001001E SSSSRR10 DDDD0upq",
        "CMPOR[u:U] {S} {R} {D}, {p}, {q}",
        Flow::Seq,
        2,
    ),
    row(
        "0001001E SSSSRR10 DDDD1upq",
        "CMPOR[u:U] {S} {R} {D}, !{p}, {q}",
        Flow::Seq,
        2,
    ),
    row("0001001E SSSSxx11 DDDD0xio", "ROL {o}, {S}, {i}, {D}", Flow::Seq, 3),
    row("0001001E SSSSxx11 DDDD1xio", "ROR {i}, {S}, {o}, {D}", Flow::Seq, 3),
    row("0001010E SSSSxxxx DDDD0000", "AADD {S}, {D}", Flow::Seq, 3),
    row("0001010E SSSSxxxx DDDD0001", "AMOV {S}, {D}", Flow::Seq, 3),
    row("0001010E SSSSxxxx DDDD0010", "ASUB {S}, {D}", Flow::Seq, 3),
    row("0001010E PPPPPPPP DDDD0100", "AADD {P:imm}, {D}", Flow::Seq, 3),
    row("0001010E PPPPPPPP DDDD0101", "AMOV {P:imm}, {D}", Flow::Seq, 3),
    row("0001010E PPPPPPPP DDDD0110", "ASUB {P:imm}, {D}", Flow::Seq, 3),
    row("0001010E SSSSxxxx DDDD1000", "AADD {S}, {D}", Flow::Seq, 3),
    row("0001010E SSSSxxxx DDDD1001", "AMOV {S}, {D}", Flow::Seq, 3),
    row("0001010E SSSSxxxx DDDD1010", "ASUB {S}, {D}", Flow::Seq, 3),
    row("0001010E PPPPPPPP DDDD1100", "AADD {P:imm}, {D}", Flow::Seq, 3), // not-a-model-name: an opcode bit pattern
    row("0001010E PPPPPPPP DDDD1101", "AMOV {P:imm}, {D}", Flow::Seq, 3), // not-a-model-name: an opcode bit pattern
    row("0001010E PPPPPPPP DDDD1110", "ASUB {P:imm}, {D}", Flow::Seq, 3), // not-a-model-name: an opcode bit pattern
    row("0001011E xxxxxkkk kkkk0000", "MOV {k}, DPH", Flow::Seq, 3),
    row("0001011E xxxkkkkk kkkk0011", "MOV {k}, PDP", Flow::Seq, 3),
    row("0001011E kkkkkkkk kkkk0100", "MOV {k}, BK03", Flow::Seq, 3),
    row("0001011E kkkkkkkk kkkk0101", "MOV {k}, BK47", Flow::Seq, 3),
    row("0001011E kkkkkkkk kkkk0110", "MOV {k}, BKC", Flow::Seq, 3),
    row("0001011E kkkkkkkk kkkk1000", "MOV {k}, CSR", Flow::Seq, 3),
    row("0001011E kkkkkkkk kkkk1001", "MOV {k}, BRC0", Flow::Seq, 3),
    row("0001011E kkkkkkkk kkkk1010", "MOV {k}, BRC1", Flow::Seq, 3),
    row("0001100E kkkkkkkk DDDDSSSS", "AND {k}, {S}, {D}", Flow::Seq, 3),
    row("0001101E kkkkkkkk DDDDSSSS", "OR {k}, {S}, {D}", Flow::Seq, 3),
    row("0001110E kkkkkkkk DDDDSSSS", "XOR {k}, {S}, {D}", Flow::Seq, 3),
    row("0001111E KKKKKKKK ssddxx0r", "MPYK[r:R] {K}, {s}, {d}", Flow::Seq, 3),
    row(
        "0001111E KKKKKKKK ssddtt1r",
        "MACK[r:R] {t}, {K}, {s}, {d}",
        Flow::Seq,
        3,
    ),
    row("0010000E", "NOP", Flow::Seq, 3),
    row("0010001E SSSSDDDD", "MOV {S}, {D}", Flow::Seq, 3),
    row("0010010E SSSSDDDD", "ADD {S}, {D}", Flow::Seq, 3),
    row("0010011E SSSSDDDD", "SUB {S}, {D}", Flow::Seq, 3),
    row("0010100E SSSSDDDD", "AND {S}, {D}", Flow::Seq, 3),
    row("0010101E SSSSDDDD", "OR {S}, {D}", Flow::Seq, 3),
    row("0010110E SSSSDDDD", "XOR {S}, {D}", Flow::Seq, 4),
    row("0010111E SSSSDDDD", "MAX {S}, {D}", Flow::Seq, 4),
    row("0011000E SSSSDDDD", "MIN {S}, {D}", Flow::Seq, 4),
    row("0011001E SSSSDDDD", "ABS {S}, {D}", Flow::Seq, 4),
    row("0011010E SSSSDDDD", "NEG {S}, {D}", Flow::Seq, 4),
    row("0011011E SSSSDDDD", "NOT {S}, {D}", Flow::Seq, 4),
    row("0011100E SSSSDDDD", "PSH {S}, {D}", Flow::Seq, 4),
    row("0011101E SSSSDDDD", "POP {S}, {D}", Flow::Seq, 4),
    row("0011110E kkkkDDDD", "MOV {k}, {D}", Flow::Seq, 4),
    row("0011111E kkkkDDDD", "MOV {k:neg}, {D}", Flow::Seq, 4),
    row("0100000E kkkkDDDD", "ADD {k}, {D}", Flow::Seq, 4),
    row("0100001E kkkkDDDD", "SUB {k}, {D}", Flow::Seq, 4),
    row("0100010E 00ssDDDD", "MOV HI({s}), {D}", Flow::Seq, 4),
    row("0100010E 01x0DDDD", "SFTS {D}, #-1", Flow::Seq, 4),
    row("0100010E 01x1DDDD", "SFTS {D}, #1", Flow::Seq, 4),
    row("0100010E 1000DDDD", "MOV SP, {D}", Flow::Seq, 4),
    row("0100010E 1001DDDD", "MOV SSP, {D}", Flow::Seq, 4),
    row("0100010E 1010DDDD", "MOV CDP, {D}", Flow::Seq, 4),
    row("0100010E 1100DDDD", "MOV BRC0, {D}", Flow::Seq, 4), // not-a-model-name: an opcode bit pattern
    row("0100010E 1101DDDD", "MOV BRC1, {D}", Flow::Seq, 4), // not-a-model-name: an opcode bit pattern
    row("0100010E 1110DDDD", "MOV RPTC, {D}", Flow::Seq, 4), // not-a-model-name: an opcode bit pattern
    row("0100011E kkkk0000", "BCLR {k}, ST0_55", Flow::Seq, 4),
    row("0100011E kkkk0001", "BSET {k}, ST0_55", Flow::Seq, 4),
    row("0100011E kkkk0010", "BCLR {k}, ST1_55", Flow::Seq, 4),
    row("0100011E kkkk0011", "BSET {k}, ST1_55", Flow::Seq, 4),
    row("0100011E kkkk0100", "BCLR {k}, ST2_55", Flow::Seq, 4),
    row("0100011E kkkk0101", "BSET {k}, ST2_55", Flow::Seq, 4),
    row("0100011E kkkk0110", "BCLR {k}, ST3_55", Flow::Seq, 4),
    row("0100011E kkkk0111", "BSET {k}, ST3_55", Flow::Seq, 4),
    row("0100100E xxxxx000", "RPT CSR", Flow::Seq, 4),
    row("0100100E SSSSx001", "RPTADD CSR, {S}", Flow::Seq, 4),
    row("0100100E kkkkx010", "RPTADD CSR, {k}", Flow::Seq, 5),
    row("0100100E kkkkx011", "RPTSUB CSR, {k}", Flow::Seq, 5),
    row("0100100E xxxxx100", "RET", Flow::Ret, 5),
    row("0100100E xxxxx101", "RETI", Flow::Reti, 5),
    row("0100101E 0LLLLLLL", "B {L}", Flow::Jump, 5),
    row("0100101E 1lllllll", "RPTBLOCAL {l}", Flow::Seq, 5),
    row("0100110E kkkkkkkk", "RPT {k}", Flow::Seq, 5),
    row("0100111E KKKKKKKK", "AADD {K}, SP", Flow::Seq, 5),
    row("0101000E DDDDx000", "SFTL {D}, #1", Flow::Seq, 5),
    row("0101000E DDDDx001", "SFTL {D}, #-1", Flow::Seq, 5),
    row("0101000E DDDDx010", "POP {D}", Flow::Seq, 5),
    row("0101000E xxddx011", "POP dbl({d})", Flow::Seq, 5),
    row("0101000E SSSSx110", "PSH {S}", Flow::Seq, 5),
    row("0101000E xxssx111", "PSH dbl({s})", Flow::Seq, 5),
    row("0101000E YYYY0100", "POPBOTH {Y}", Flow::Seq, 5),
    row("0101000E XXXX0101", "PSHBOTH {X}", Flow::Seq, 5),
    row("0101001E SSSS00dd", "MOV {S}, HI({d})", Flow::Seq, 5),
    row("0101001E SSSS1000", "MOV {S}, SP", Flow::Seq, 5),
    row("0101001E SSSS1001", "MOV {S}, SSP", Flow::Seq, 5),
    row("0101001E SSSS1010", "MOV {S}, CDP", Flow::Seq, 5),
    row("0101001E SSSS1100", "MOV {S}, CSR", Flow::Seq, 5), // not-a-model-name: an opcode bit pattern
    row("0101001E SSSS1101", "MOV {S}, BRC1", Flow::Seq, 5), // not-a-model-name: an opcode bit pattern
    row("0101001E SSSS1110", "MOV {S}, BRC0", Flow::Seq, 5), // not-a-model-name: an opcode bit pattern
    row("0101010E ddss000r", "ADD[r:R]V {s}, {d}", Flow::Seq, 5),
    row("0101010E ddss001r", "SQA[r:R] {s}, {d}", Flow::Seq, 5),
    row("0101010E ddss010r", "SQS[r:R] {s}, {d}", Flow::Seq, 5),
    row("0101010E ddss011r", "MPY[r:R] {s}, {d}", Flow::Seq, 5),
    row("0101010E ddss100r", "SQR[r:R] {s}, {d}", Flow::Seq, 5),
    row("0101010E ddss101r", "ROUND {s}, {d}", Flow::Seq, 5),
    row("0101010E ddss110r", "SAT[r:R] {s}, {d}", Flow::Seq, 5),
    row("0101011E ddsstt0r", "MAC[r:R] {s}, {t}, {d}", Flow::Seq, 5),
    row("0101011E ddsstt1r", "MAS[r:R] {t}, {s}, {d}", Flow::Seq, 5),
    row("0101100E ddsstt0r", "MPY[r:R] {t}, {s}, {d}", Flow::Seq, 5),
    row("0101100E ddsstt1r", "MAC[r:R] {d}, {t}, {s}, {d}", Flow::Seq, 6),
    row("0101101E ddsstt00", "ADD {s} << {t}, {d}", Flow::Seq, 6),
    row("0101101E ddsstt01", "SUB {s} << {t}, {d}", Flow::Seq, 6),
    row("0101101E ddxxxx1q", "SFTCC {d}, {q}", Flow::Seq, 6),
    row("0101110E ddsstt00", "SFTL {s}, {t}, {d}", Flow::Seq, 6),
    row("0101110E ddsstt01", "SFTS {s}, {t}, {d}", Flow::Seq, 6),
    row("0101110E ddsstt10", "SFTSC {s}, {t}, {d}", Flow::Seq, 6),
    row("0101111E 00zzzzzz", "{z}", Flow::Seq, 6),
    row("01100lll lCCCCCCC", "BCC {l}, {C}", Flow::CondJump, 6),
    row(
        "01101000 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
        "BCC {P}, {C}",
        Flow::CondJump,
        6,
    ),
    row(
        "01101001 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP",
        "CALLCC {P}, {C}",
        Flow::CondCall,
        6,
    ),
    row("01101010 PPPPPPPP PPPPPPPP PPPPPPPP", "B {P}", Flow::Jump, 6),
    row("01101100 PPPPPPPP PPPPPPPP PPPPPPPP", "CALL {P}", Flow::Call, 6),
    row("01101101 xCCCCCCC LLLLLLLL LLLLLLLL", "BCC {L}, {C}", Flow::CondJump, 6),
    row(
        "01101110 xCCCCCCC LLLLLLLL LLLLLLLL",
        "CALLCC {L}, {C}",
        Flow::CondCall,
        6,
    ),
    row(
        "01101111 SSSSRRxu KKKKKKKK LLLLLLLL",
        "BCC[u:U] {L}, {S} {R} {K}",
        Flow::CondJump,
        6,
    ),
    row(
        "01110000 KKKKKKKK KKKKKKKK ssddffff",
        "ADD {K} << {f}, {s}, {d}",
        Flow::Seq,
        6,
    ),
    row(
        "01110001 KKKKKKKK KKKKKKKK ssddffff",
        "SUB {K} << {f}, {s}, {d}",
        Flow::Seq,
        6,
    ),
    row(
        "01110010 kkkkkkkk kkkkkkkk ssddffff",
        "AND {k} << {f}, {s}, {d}",
        Flow::Seq,
        6,
    ),
    row(
        "01110011 kkkkkkkk kkkkkkkk ssddffff",
        "OR {k} << {f}, {s}, {d}",
        Flow::Seq,
        6,
    ),
    row(
        "01110100 kkkkkkkk kkkkkkkk ssddffff",
        "XOR {k} << {f}, {s}, {d}",
        Flow::Seq,
        6,
    ),
    row(
        "01110101 KKKKKKKK KKKKKKKK xxddffff",
        "MOV {K} << {f}, {d}",
        Flow::Seq,
        6,
    ),
    row(
        "01110110 kkkkkkkk kkkkkkkk DDDD00ss",
        "BFXTR {k}, {s}, {D}",
        Flow::Seq,
        6,
    ),
    row(
        "01110110 kkkkkkkk kkkkkkkk DDDD01ss",
        "BFXPA {k}, {s}, {D}",
        Flow::Seq,
        6,
    ),
    row("01110110 KKKKKKKK KKKKKKKK DDDD10xx", "MOV {K}, {D}", Flow::Seq, 6),
    row("01110111 AAAAAAAA AAAAAAAA DDDDxxxx", "AMOV {A}, {D}", Flow::Seq, 6),
    row("01111000 kkkkkkkk kkkkkkkk xxx0000x", "MOV {k}, DP", Flow::Seq, 6),
    row("01111000 kkkkkkkk kkkkkkkk xxx0001x", "MOV {k}, SSP", Flow::Seq, 6),
    row("01111000 kkkkkkkk kkkkkkkk xxx0010x", "MOV {k}, CDP", Flow::Seq, 6),
    row("01111000 kkkkkkkk kkkkkkkk xxx0011x", "MOV {k}, BSA01", Flow::Seq, 6),
    row("01111000 kkkkkkkk kkkkkkkk xxx0100x", "MOV {k}, BSA23", Flow::Seq, 6),
    row("01111000 kkkkkkkk kkkkkkkk xxx0101x", "MOV {k}, BSA45", Flow::Seq, 7),
    row("01111000 kkkkkkkk kkkkkkkk xxx0110x", "MOV {k}, BSA67", Flow::Seq, 7),
    row("01111000 kkkkkkkk kkkkkkkk xxx0111x", "MOV {k}, BSAC", Flow::Seq, 7),
    row("01111000 kkkkkkkk kkkkkkkk xxx1000x", "MOV {k}, SP", Flow::Seq, 7),
    row(
        "01111001 KKKKKKKK KKKKKKKK ssddxx0r",
        "MPYK[r:R] {K}, {s}, {d}",
        Flow::Seq,
        7,
    ),
    row(
        "01111001 KKKKKKKK KKKKKKKK ssddtt1r",
        "MACK[r:R] {t}, {K}, {s}, {d}",
        Flow::Seq,
        7,
    ),
    row(
        "01111010 KKKKKKKK KKKKKKKK ssdd000x",
        "ADD {K} << #16, {s}, {d}",
        Flow::Seq,
        7,
    ),
    row(
        "01111010 KKKKKKKK KKKKKKKK ssdd001x",
        "SUB {K} << #16, {s}, {d}",
        Flow::Seq,
        7,
    ),
    row(
        "01111010 kkkkkkkk kkkkkkkk ssdd010x",
        "AND {k} << #16, {s}, {d}",
        Flow::Seq,
        7,
    ),
    row(
        "01111010 kkkkkkkk kkkkkkkk ssdd011x",
        "OR {k} << #16, {s}, {d}",
        Flow::Seq,
        7,
    ),
    row(
        "01111010 kkkkkkkk kkkkkkkk ssdd100x",
        "XOR {k} << #16, {s}, {d}",
        Flow::Seq,
        7,
    ),
    row(
        "01111010 KKKKKKKK KKKKKKKK xxdd101x",
        "MOV {K} << #16, {d}",
        Flow::Seq,
        7,
    ),
    row("01111010 xxxxxxxx xxxxxxxx xxxx110x", "IDLE", Flow::Idle, 7),
    row("01111011 KKKKKKKK KKKKKKKK DDDDSSSS", "ADD {K}, {S}, {D}", Flow::Seq, 7),
    row("01111100 KKKKKKKK KKKKKKKK DDDDSSSS", "SUB {K}, {S}, {D}", Flow::Seq, 7),
    row("01111101 kkkkkkkk kkkkkkkk DDDDSSSS", "AND {k}, {S}, {D}", Flow::Seq, 7),
    row("01111110 kkkkkkkk kkkkkkkk DDDDSSSS", "OR {k}, {S}, {D}", Flow::Seq, 7),
    row("01111111 kkkkkkkk kkkkkkkk DDDDSSSS", "XOR {k}, {S}, {D}", Flow::Seq, 7),
    row("10000000 mmmmmmnn nnnn00xx", "MOV dbl({m}), dbl({n})", Flow::Seq, 7),
    row("10000000 mmmmmmnn nnnn01xx", "MOV {m}, {n}", Flow::Seq, 7),
    row("10000000 mmmmmmnn nnnn10ss", "MOV {s}, {m}, {n}", Flow::Seq, 7),
    row("10000001 mmmmmmnn nnnn00dd", "ADD {m}, {n}, {d}", Flow::Seq, 7),
    row("10000001 mmmmmmnn nnnn01dd", "SUB {m}, {n}, {d}", Flow::Seq, 7),
    row("10000001 mmmmmmnn nnnn10dd", "MOV {m}, {n}, {d}", Flow::Seq, 7),
    row(
        "10000010 mmmmmmnn nnnn00cc uwddbbgr",
        "MPY[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MPY[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b}",
        Flow::Seq,
        7,
    ),
    row(
        "10000010 mmmmmmnn nnnn01cc uwddbbgr",
        "MAC[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MPY[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b}",
        Flow::Seq,
        7,
    ),
    row(
        "10000010 mmmmmmnn nnnn10cc uwddbbgr",
        "MAS[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MPY[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b}",
        Flow::Seq,
        7,
    ),
    row(
        "10000010 mmmmmmnn nnnn11cc uwxxddgr",
        "AMAR {m} :: MPY[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {d}",
        Flow::Seq,
        7,
    ),
    row(
        "10000011 mmmmmmnn nnnn00cc uwddbbgr",
        "MAC[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b}",
        Flow::Seq,
        7,
    ),
    row(
        "10000011 mmmmmmnn nnnn01cc uwddbbgr",
        "MAS[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000011 mmmmmmnn nnnn10cc uwddbbgr",
        "MAC[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} >> #16 :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000011 mmmmmmnn nnnn11cc uwxxddgr",
        "AMAR {m} :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {d}",
        Flow::Seq,
        8,
    ),
    row(
        "10000100 mmmmmmnn nnnn00cc uwddbbgr",
        "MAS[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b} >> #16",
        Flow::Seq,
        8,
    ),
    row(
        "10000100 mmmmmmnn nnnn01cc uwxxddgr",
        "AMAR {m} :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {d} >> #16",
        Flow::Seq,
        8,
    ),
    row(
        "10000100 mmmmmmnn nnnn10cc uwddbbgr",
        "MPY[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b} >> #16",
        Flow::Seq,
        8,
    ),
    row(
        "10000100 mmmmmmnn nnnn11cc uwddbbgr",
        "MAC[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} >> #16 :: MAC[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b} >> #16",
        Flow::Seq,
        8,
    ),
    row(
        "10000101 mmmmmmnn nnnn00cc uwxxddgr",
        "AMAR {m} :: MAS[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {d}",
        Flow::Seq,
        8,
    ),
    row(
        "10000101 mmmmmmnn nnnn01cc uwddbbgr",
        "MAS[r:R][g:40] [u:uns(]{m}[u:)], [w:uns(]{c}[w:)], {d} :: MAS[r:R][g:40] [u:uns(]{n}[u:)], [w:uns(]{c}[w:)], {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000101 mmmmmmnn nnnn10cc xxxxxxxx",
        "AMAR {m}, {n}, {c}",
        Flow::Seq,
        8,
    ),
    row(
        "10000101 mmmmmmnn nnnn11cc ddx0bbUr",
        "FIRSADD {m}, {n}, {c}, {d}, {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000101 mmmmmmnn nnnn11cc ddx1bbUr",
        "FIRSSUB {m}, {n}, {c}, {d}, {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnxxdd 000guwUr",
        "MPYM[r:R][g:40] [U:T3 = ][u:uns(]{m}[u:)], [w:uns(]{n}[w:)], {d}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnssdd 001guwUr",
        "MACM[r:R][g:40] [U:T3 = ][u:uns(]{m}[u:)], [w:uns(]{n}[w:)], {s}, {d}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnssdd 010guwUr",
        "MACM[r:R][g:40] [U:T3 = ][u:uns(]{m}[u:)], [w:uns(]{n}[w:)], {s} >> #16, {d}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnssdd 011guwUr",
        "MASM[r:R][g:40] [U:T3 = ][u:uns(]{m}[u:)], [w:uns(]{n}[w:)], {s}, {d}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnddbb 100xttUr",
        "MASM[r:R] [U:T3 = ]{m}, {t}, {d} :: MOV {n} << #16, {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnddbb 101xttUr",
        "MACM[r:R] [U:T3 = ]{m}, {t}, {d} :: MOV {n} << #16, {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnddbb 110xxxxr",
        "LMS {m}, {n}, {d}, {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnddbb 1110xxxr", // not-a-model-name: an opcode bit pattern
        "SQDST {m}, {n}, {d}, {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000110 mmmmmmnn nnnnddbb 1111xxxr",
        "ABDST {m}, {n}, {d}, {b}",
        Flow::Seq,
        8,
    ),
    row(
        "10000111 mmmmmmnn nnnnssdd 000xttUr",
        "MPYM[r:R] [U:T3 = ]{m}, {t}, {d} :: MOV HI({s} << T2), {n}",
        Flow::Seq,
        8,
    ),
    row(
        "10000111 mmmmmmnn nnnnssdd 001xttUr",
        "MACM[r:R] [U:T3 = ]{m}, {t}, {d} :: MOV HI({s} << T2), {n}",
        Flow::Seq,
        9,
    ),
    row(
        "10000111 mmmmmmnn nnnnssdd 010xttUr",
        "MASM[r:R] [U:T3 = ]{m}, {t}, {d} :: MOV HI({s} << T2), {n}",
        Flow::Seq,
        9,
    ),
    row(
        "10000111 mmmmmmnn nnnnssdd 100xxxxx",
        "ADD {m} << #16, {s}, {d} :: MOV HI({d} << T2), {n}",
        Flow::Seq,
        9,
    ),
    row(
        "10000111 mmmmmmnn nnnnssdd 101xxxxx",
        "SUB {m} << #16, {s}, {d} :: MOV HI({d} << T2), {n}",
        Flow::Seq,
        9,
    ),
    row(
        "10000111 mmmmmmnn nnnnssdd 110xxxxx",
        "MOV {m} << #16, {d} :: MOV HI({s} << T2), {n}",
        Flow::Seq,
        9,
    ),
    row("10010000 XXXXYYYY", "MOV {X}, {Y}", Flow::Seq, 9),
    row("10010001 xxxxxxss", "B {s}", Flow::JumpInd, 9),
    row("10010010 xxxxxxss", "CALL {s}", Flow::CallInd, 9),
    row("10010100 xxxxxxxx", "RESET", Flow::Reset, 9),
    row("10010101 0xxkkkkk", "INTR {k}", Flow::Trap, 9),
    row("10010101 1xxkkkkk", "TRAP {k}", Flow::Trap, 9),
    row("10010110 0CCCCCCC", "XCC {C}", Flow::CondExec, 9),
    row("10010110 1CCCCCCC", "XCCPART {C}", Flow::CondExec, 9),
    qual("10011000", Qual::Mmap, 9),
    qual("10011001", Qual::PortRead, 9),
    qual("10011010", Qual::PortWrite, 9),
    qual("10011100", Qual::Lr, 9),
    qual("10011101", Qual::Cr, 9),
    second("10011110 0CCCCCCC", "XCC {C}", Flow::CondExec, 9),
    second("10011110 1CCCCCCC", "XCCPART {C}", Flow::CondExec, 9),
    second("10011111 0CCCCCCC", "XCC {C}", Flow::CondExec, 9),
    second("10011111 1CCCCCCC", "XCCPART {C}", Flow::CondExec, 9),
    row("1010DDDD MMMMMMMM", "MOV {M}, {D}", Flow::Seq, 9),
    row("101100dd MMMMMMMM", "MOV {M} << #16, {d}", Flow::Seq, 9),
    row("10110100 MMMMMMMM", "AMAR {M}", Flow::Seq, 9),
    row("10110101 MMMMMMMM", "PSH {M}", Flow::Seq, 9),
    row("10110110 MMMMMMMM", "DELAY {M}", Flow::Seq, 9),
    row("10110111 MMMMMMMM", "PSH dbl({M})", Flow::Seq, 9),
    row("10111000 MMMMMMMM", "POP dbl({M})", Flow::Seq, 9),
    row("10111011 MMMMMMMM", "POP {M}", Flow::Seq, 10),
    row("101111ss MMMMMMMM", "MOV HI({s}), {M}", Flow::Seq, 10),
    row("1100SSSS MMMMMMMM", "MOV {S}, {M}", Flow::Seq, 10), // not-a-model-name: an opcode bit pattern
    row(
        "11010000 MMMMMMMM Urddxxcc",
        "MACM[r:R]Z [U:T3 = ]{M}, {c}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010001 MMMMMMMM Urdd00cc",
        "MPYM[r:R] [U:T3 = ]{M}, {c}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010001 MMMMMMMM Urdd01cc",
        "MACM[r:R] [U:T3 = ]{M}, {c}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010001 MMMMMMMM Urdd10cc",
        "MASM[r:R] [U:T3 = ]{M}, {c}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010010 MMMMMMMM Urdd00ss",
        "MACM[r:R] [U:T3 = ]{M}, {s}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010010 MMMMMMMM Urdd01ss",
        "MASM[r:R] [U:T3 = ]{M}, {s}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010010 MMMMMMMM Urdd10ss",
        "SQAM[r:R] [U:T3 = ]{M}, {s}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010010 MMMMMMMM Urdd11ss",
        "SQSM[r:R] [U:T3 = ]{M}, {s}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010011 MMMMMMMM Urdd00ss",
        "MPYM[r:R] [U:T3 = ]{M}, {s}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010011 MMMMMMMM Urdd10xx",
        "SQRM[r:R] [U:T3 = ]{M}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010011 MMMMMMMM Urddu1tt",
        "MPYM[r:R][u:U] [U:T3 = ]{M}, {t}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010100 MMMMMMMM Urddttss",
        "MACM[r:R] [U:T3 = ]{M}, {t}, {s}, {d}",
        Flow::Seq,
        10,
    ),
    row(
        "11010101 MMMMMMMM Urddttss",
        "MASM[r:R] [U:T3 = ]{M}, {t}, {s}, {d}",
        Flow::Seq,
        10,
    ),
    row("11010110 MMMMMMMM DDDDSSSS", "ADD {M}, {S}, {D}", Flow::Seq, 10),
    row("11010111 MMMMMMMM DDDDSSSS", "SUB {M}, {S}, {D}", Flow::Seq, 10),
    row("11011000 MMMMMMMM DDDDSSSS", "SUB {S}, {M}, {D}", Flow::Seq, 10),
    row("11011001 MMMMMMMM DDDDSSSS", "AND {M}, {S}, {D}", Flow::Seq, 10),
    row("11011010 MMMMMMMM DDDDSSSS", "OR {M}, {S}, {D}", Flow::Seq, 10),
    row("11011011 MMMMMMMM DDDDSSSS", "XOR {M}, {S}, {D}", Flow::Seq, 10),
    row("11011100 MMMMMMMM kkkkxx00", "BTST {k}, {M}, TC1", Flow::Seq, 10),
    row("11011100 MMMMMMMM kkkkxx01", "BTST {k}, {M}, TC2", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0000xx10", "MOV {M}, DP", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0001xx10", "MOV {M}, CDP", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0010xx10", "MOV {M}, BSA01", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0011xx10", "MOV {M}, BSA23", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0100xx10", "MOV {M}, BSA45", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0101xx10", "MOV {M}, BSA67", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0110xx10", "MOV {M}, BSAC", Flow::Seq, 10),
    row("11011100 MMMMMMMM 0111xx10", "MOV {M}, SP", Flow::Seq, 10),
    row("11011100 MMMMMMMM 1000xx10", "MOV {M}, SSP", Flow::Seq, 10),
    row("11011100 MMMMMMMM 1001xx10", "MOV {M}, BK03", Flow::Seq, 11),
    row("11011100 MMMMMMMM 1010xx10", "MOV {M}, BK47", Flow::Seq, 11),
    row("11011100 MMMMMMMM 1011xx10", "MOV {M}, BKC", Flow::Seq, 11),
    row("11011100 MMMMMMMM 1100xx10", "MOV {M}, DPH", Flow::Seq, 11), // not-a-model-name: an opcode bit pattern
    row("11011100 MMMMMMMM 1111xx10", "MOV {M}, PDP", Flow::Seq, 11),
    row("11011100 MMMMMMMM x000xx11", "MOV {M}, CSR", Flow::Seq, 11),
    row("11011100 MMMMMMMM x001xx11", "MOV {M}, BRC0", Flow::Seq, 11),
    row("11011100 MMMMMMMM x010xx11", "MOV {M}, BRC1", Flow::Seq, 11),
    row("11011100 MMMMMMMM x011xx11", "MOV {M}, TRN0", Flow::Seq, 11),
    row("11011100 MMMMMMMM x100xx11", "MOV {M}, TRN1", Flow::Seq, 11),
    row("11011101 MMMMMMMM ssddtt00", "ADD {M} << {t}, {s}, {d}", Flow::Seq, 11),
    row("11011101 MMMMMMMM ssddtt01", "SUB {M} << {t}, {s}, {d}", Flow::Seq, 11),
    row(
        "11011101 MMMMMMMM ssddtt10",
        "ADDSUB2CC {M}, {s}, {t}, TC1, TC2, {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11011101 MMMMMMMM xrddtt11",
        "MOV [r:rnd(]{M} << {t}[r:)], {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11011110 MMMMMMMM ssdd0000",
        "ADDSUBCC {M}, {s}, TC1, {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11011110 MMMMMMMM ssdd0001",
        "ADDSUBCC {M}, {s}, TC2, {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11011110 MMMMMMMM ssdd0010",
        "ADDSUBCC {M}, {s}, TC1, TC2, {d}",
        Flow::Seq,
        11,
    ),
    row("11011110 MMMMMMMM ssdd0011", "SUBC {M}, {s}, {d}", Flow::Seq, 11),
    row("11011110 MMMMMMMM ssdd0100", "ADD {M} << #16, {s}, {d}", Flow::Seq, 11),
    row("11011110 MMMMMMMM ssdd0101", "SUB {M} << #16, {s}, {d}", Flow::Seq, 11),
    row("11011110 MMMMMMMM ssdd0110", "SUB {s}, {M} << #16, {d}", Flow::Seq, 11),
    row("11011110 MMMMMMMM ttdd1000", "ADDSUB {t}, {M}, {d}", Flow::Seq, 11),
    row("11011110 MMMMMMMM ttdd1001", "SUBADD {t}, {M}, {d}", Flow::Seq, 11),
    row(
        "11011111 MMMMMMMM DDDD000u",
        "MOV [u:uns(]high_byte({M})[u:)], {D}",
        Flow::Seq,
        11,
    ),
    row(
        "11011111 MMMMMMMM DDDD001u",
        "MOV [u:uns(]low_byte({M})[u:)], {D}",
        Flow::Seq,
        11,
    ),
    row("11011111 MMMMMMMM xxdd010u", "MOV [u:uns(]{M}[u:)], {d}", Flow::Seq, 11),
    row(
        "11011111 MMMMMMMM ssdd100u",
        "ADD [u:uns(]{M}[u:)], CARRY, {s}, {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11011111 MMMMMMMM ssdd101u",
        "SUB [u:uns(]{M}[u:)], BORROW, {s}, {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11011111 MMMMMMMM ssdd110u",
        "ADD [u:uns(]{M}[u:)], {s}, {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11011111 MMMMMMMM ssdd111u",
        "SUB [u:uns(]{M}[u:)], {s}, {d}",
        Flow::Seq,
        11,
    ),
    row("11100000 MMMMMMMM SSSSxxxq", "BTST {S}, {M}, {q}", Flow::Seq, 11),
    row(
        "11100001 MMMMMMMM ddhhhhhh",
        "MOV low_byte({M}) << {h}, {d}",
        Flow::Seq,
        11,
    ),
    row(
        "11100010 MMMMMMMM ddhhhhhh",
        "MOV high_byte({M}) << {h}, {d}",
        Flow::Seq,
        11,
    ),
    row("11100011 MMMMMMMM kkkk000x", "BTSTSET {k}, {M}, TC1", Flow::Seq, 12),
    row("11100011 MMMMMMMM kkkk001x", "BTSTSET {k}, {M}, TC2", Flow::Seq, 12),
    row("11100011 MMMMMMMM kkkk010x", "BTSTCLR {k}, {M}, TC1", Flow::Seq, 12),
    row("11100011 MMMMMMMM kkkk011x", "BTSTCLR {k}, {M}, TC2", Flow::Seq, 12),
    row("11100011 MMMMMMMM kkkk100x", "BTSTNOT {k}, {M}, TC1", Flow::Seq, 12),
    row("11100011 MMMMMMMM kkkk101x", "BTSTNOT {k}, {M}, TC2", Flow::Seq, 12),
    row("11100011 MMMMMMMM SSSS1100", "BSET {S}, {M}", Flow::Seq, 12), // not-a-model-name: an opcode bit pattern
    row("11100011 MMMMMMMM SSSS1101", "BCLR {S}, {M}", Flow::Seq, 12), // not-a-model-name: an opcode bit pattern
    row("11100011 MMMMMMMM SSSS111x", "BNOT {S}, {M}", Flow::Seq, 12),
    row("11100100 MMMMMMMM SSSSx0xx", "PSH {S}, {M}", Flow::Seq, 12),
    row("11100100 MMMMMMMM DDDDx1xx", "POP {D}, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM SSSS01x0", "MOV {S}, high_byte({M})", Flow::Seq, 12),
    row("11100101 MMMMMMMM SSSS01x1", "MOV {S}, low_byte({M})", Flow::Seq, 12),
    row("11100101 MMMMMMMM 000010xx", "MOV DP, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 000110xx", "MOV CDP, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 001010xx", "MOV BSA01, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 001110xx", "MOV BSA23, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 010010xx", "MOV BSA45, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 010110xx", "MOV BSA67, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 011010xx", "MOV BSAC, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 011110xx", "MOV SP, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 100010xx", "MOV SSP, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 100110xx", "MOV BK03, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 101010xx", "MOV BK47, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 101110xx", "MOV BKC, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 110010xx", "MOV DPH, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM 111110xx", "MOV PDP, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM x00011xx", "MOV CSR, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM x00111xx", "MOV BRC0, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM x01011xx", "MOV BRC1, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM x01111xx", "MOV TRN0, {M}", Flow::Seq, 12),
    row("11100101 MMMMMMMM x10011xx", "MOV TRN1, {M}", Flow::Seq, 12),
    row("11100110 MMMMMMMM KKKKKKKK", "MOV {K}, {M}", Flow::Seq, 12),
    row("11100111 MMMMMMMM sstt00xx", "MOV {s} << {t}, {M}", Flow::Seq, 13),
    row(
        "11100111 MMMMMMMM sstt10xr",
        "MOV [r:rnd(]HI({s} << {t})[r:)], {M}",
        Flow::Seq,
        13,
    ),
    row(
        "11100111 MMMMMMMM sstt11ur",
        "MOV [u:uns(][r:rnd(]HI(saturate({s} << {t}))[r:)][u:)], {M}",
        Flow::Seq,
        13,
    ),
    row(
        "11101000 MMMMMMMM ssxxx0xr",
        "MOV [r:rnd(]HI({s})[r:)], {M}",
        Flow::Seq,
        13,
    ),
    row(
        "11101000 MMMMMMMM ssxxx1ur",
        "MOV [u:uns(][r:rnd(]HI(saturate({s}))[r:)][u:)], {M}",
        Flow::Seq,
        13,
    ),
    row("11101001 MMMMMMMM sshhhhhh", "MOV {s} << {h}, {M}", Flow::Seq, 13),
    row("11101010 MMMMMMMM sshhhhhh", "MOV HI({s} << {h}), {M}", Flow::Seq, 13),
    row("11101011 MMMMMMMM xxxx01xx", "MOV RETA, dbl({M})", Flow::Seq, 13),
    row("11101011 MMMMMMMM xxss10x0", "MOV {s}, dbl({M})", Flow::Seq, 13),
    row(
        "11101011 MMMMMMMM xxss10u1",
        "MOV [u:uns(]saturate({s})[u:)], dbl({M})",
        Flow::Seq,
        13,
    ),
    row("11101011 MMMMMMMM SSSS1100", "MOV pair({S}), dbl({M})", Flow::Seq, 13), // not-a-model-name: an opcode bit pattern
    row("11101011 MMMMMMMM xxss1101", "MOV {s} >> #1, dual({M})", Flow::Seq, 13), // not-a-model-name: an opcode bit pattern
    row(
        "11101011 MMMMMMMM xxss1110", // not-a-model-name: an opcode bit pattern
        "MOV pair(HI({s})), dbl({M})",
        Flow::Seq,
        13,
    ),
    row(
        "11101011 MMMMMMMM xxss1111",
        "MOV pair(LO({s})), dbl({M})",
        Flow::Seq,
        13,
    ),
    row("11101100 MMMMMMMM SSSS000x", "BSET {M}, {S}", Flow::Seq, 13),
    row("11101100 MMMMMMMM SSSS001x", "BCLR {M}, {S}", Flow::Seq, 13),
    row("11101100 MMMMMMMM SSSS010x", "BTSTP {M}, {S}", Flow::Seq, 13),
    row("11101100 MMMMMMMM SSSS011x", "BNOT {M}, {S}", Flow::Seq, 13),
    row("11101100 MMMMMMMM SSSS100q", "BTST {M}, {S}, {q}", Flow::Seq, 13),
    row("11101100 MMMMMMMM YYYY1110", "AMAR {M}, {Y}", Flow::Seq, 13), // not-a-model-name: an opcode bit pattern
    row("11101101 MMMMMMMM ssdd000x", "ADD dbl({M}), {s}, {d}", Flow::Seq, 13),
    row("11101101 MMMMMMMM ssdd001x", "SUB dbl({M}), {s}, {d}", Flow::Seq, 13),
    row("11101101 MMMMMMMM ssdd010x", "SUB {s}, dbl({M}), {d}", Flow::Seq, 13),
    row("11101101 MMMMMMMM xxxx011x", "MOV dbl({M}), RETA", Flow::Seq, 13),
    row("11101101 MMMMMMMM xxdd100g", "MOV[g:40] dbl({M}), {d}", Flow::Seq, 13),
    row(
        "11101101 MMMMMMMM xxdd101x",
        "MOV dbl({M}), pair(HI({d}))",
        Flow::Seq,
        13,
    ),
    row(
        "11101101 MMMMMMMM xxdd110x",
        "MOV dbl({M}), pair(LO({d}))",
        Flow::Seq,
        13,
    ),
    row("11101101 MMMMMMMM DDDD111x", "MOV dbl({M}), pair({D})", Flow::Seq, 13),
    row("11101101 MMMMMMMM YYYY1111", "MOV dbl({M}), {Y}", Flow::Seq, 13),
    row("11101101 MMMMMMMM XXXX0101", "MOV {X}, dbl({M})", Flow::Seq, 13),
    row("11101110 MMMMMMMM ssdd000x", "ADD dual({M}), {s}, {d}", Flow::Seq, 13),
    row("11101110 MMMMMMMM ssdd001x", "SUB dual({M}), {s}, {d}", Flow::Seq, 13),
    row("11101110 MMMMMMMM ssdd010x", "SUB {s}, dual({M}), {d}", Flow::Seq, 13),
    row("11101110 MMMMMMMM ttdd011x", "SUB dual({M}), {t}, {d}", Flow::Seq, 14),
    row("11101110 MMMMMMMM ttdd100x", "ADD dual({M}), {t}, {d}", Flow::Seq, 14),
    row("11101110 MMMMMMMM ttdd101x", "SUB {t}, dual({M}), {d}", Flow::Seq, 14),
    row(
        "11101110 MMMMMMMM ttdd110x",
        "ADDSUB {t}, dual({M}), {d}",
        Flow::Seq,
        14,
    ),
    row(
        "11101110 MMMMMMMM ttdd111x",
        "SUBADD {t}, dual({M}), {d}",
        Flow::Seq,
        14,
    ),
    row("11101111 MMMMMMMM xxxx00cc", "MOV {c}, {M}", Flow::Seq, 14),
    row("11101111 MMMMMMMM xxxx01cc", "MOV {M}, {c}", Flow::Seq, 14),
    row("11101111 MMMMMMMM xxxx10cc", "MOV {c}, dbl({M})", Flow::Seq, 14),
    row("11101111 MMMMMMMM xxxx11cc", "MOV dbl({M}), {c}", Flow::Seq, 14),
    row(
        "11110000 MMMMMMMM KKKKKKKK KKKKKKKK",
        "CMP {M} == {K}, TC1",
        Flow::Seq,
        14,
    ),
    row(
        "11110001 MMMMMMMM KKKKKKKK KKKKKKKK",
        "CMP {M} == {K}, TC2",
        Flow::Seq,
        14,
    ),
    row(
        "11110010 MMMMMMMM kkkkkkkk kkkkkkkk",
        "BAND {M}, {k}, TC1",
        Flow::Seq,
        14,
    ),
    row(
        "11110011 MMMMMMMM kkkkkkkk kkkkkkkk",
        "BAND {M}, {k}, TC2",
        Flow::Seq,
        14,
    ),
    row("11110100 MMMMMMMM kkkkkkkk kkkkkkkk", "AND {k}, {M}", Flow::Seq, 14),
    row("11110101 MMMMMMMM kkkkkkkk kkkkkkkk", "OR {k}, {M}", Flow::Seq, 14),
    row("11110110 MMMMMMMM kkkkkkkk kkkkkkkk", "XOR {k}, {M}", Flow::Seq, 14),
    row("11110111 MMMMMMMM KKKKKKKK KKKKKKKK", "ADD {K}, {M}", Flow::Seq, 14),
    row(
        "11111000 MMMMMMMM KKKKKKKK xxddx0Ur",
        "MPYMK[r:R] [U:T3 = ]{M}, {K}, {d}",
        Flow::Seq,
        14,
    ),
    row(
        "11111000 MMMMMMMM KKKKKKKK ssddx1Ur",
        "MACMK[r:R] [U:T3 = ]{M}, {K}, {s}, {d}",
        Flow::Seq,
        14,
    ),
    row(
        "11111001 MMMMMMMM uxhhhhhh ssdd00xx",
        "ADD [u:uns(]{M}[u:)] << {h}, {s}, {d}",
        Flow::Seq,
        14,
    ),
    row(
        "11111001 MMMMMMMM uxhhhhhh ssdd01xx",
        "SUB [u:uns(]{M}[u:)] << {h}, {s}, {d}",
        Flow::Seq,
        14,
    ),
    row(
        "11111001 MMMMMMMM uxhhhhhh xxdd10xx",
        "MOV [u:uns(]{M}[u:)] << {h}, {d}",
        Flow::Seq,
        14,
    ),
    row(
        "11111010 MMMMMMMM xxhhhhhh ssxxx0xr",
        "MOV [r:rnd(]HI({s} << {h})[r:)], {M}",
        Flow::Seq,
        14,
    ),
    row(
        "11111010 MMMMMMMM uxhhhhhh ssxxx1xr",
        "MOV [u:uns(][r:rnd(]HI(saturate({s} << {h}))[r:)][u:)], {M}",
        Flow::Seq,
        14,
    ),
    row("11111011 MMMMMMMM KKKKKKKK KKKKKKKK", "MOV {K}, {M}", Flow::Seq, 14),
    row(
        "11111100 MMMMMMMM LLLLLLLL LLLLLLLL",
        "BCC {L}, {M} != #0",
        Flow::CondJump,
        14,
    ),
    // ---- Lead3 deltas ----
    delta(
        "0001011E xxxxxkkk kkkk0001",
        "MOV {k}, MDP05",
        Flow::Seq,
        L3_MDP_K7,
        Tag::D,
    ),
    delta(
        "0001011E xxxxxkkk kkkk0010",
        "MOV {k}, MDP67",
        Flow::Seq,
        L3_MDP_K7,
        Tag::D,
    ),
    delta(
        "11011100 MMMMMMMM 1101xx10", // not-a-model-name: an opcode bit pattern
        "MOV {M}, MDP05",
        Flow::Seq,
        L3_MDP_LOAD,
        Tag::D,
    ),
    delta(
        "11011100 MMMMMMMM 1110xx10", // not-a-model-name: an opcode bit pattern
        "MOV {M}, MDP67",
        Flow::Seq,
        L3_MDP_LOAD,
        Tag::D,
    ),
    delta(
        "11100101 MMMMMMMM 110110xx",
        "MOV MDP05, {M}",
        Flow::Seq,
        L3_MDP_STORE,
        Tag::D,
    ),
    delta(
        "11100101 MMMMMMMM 111010xx",
        "MOV MDP67, {M}",
        Flow::Seq,
        L3_MDP_STORE,
        Tag::D,
    ),
    delta("0101111E 10000000", "NOP_16", Flow::Seq, L3_NOP16, Tag::D),
    stop("0101000E YYYY0100", "POPBOTH {Y}", L3_XAR),
    stop("0101000E XXXX0101", "PSHBOTH {X}", L3_XAR),
    stop("10010000 XXXXYYYY", "MOV {X}, {Y}", L3_XAR),
    stop("11101100 MMMMMMMM YYYY1110", "AMAR {M}, {Y}", L3_XAR), // not-a-model-name: an opcode bit pattern
    stop("11101101 MMMMMMMM YYYY1111", "MOV dbl({M}), {Y}", L3_XAR),
    stop("11101101 MMMMMMMM XXXX0101", "MOV {X}, dbl({M})", L3_XAR),
    packet("10001xxx xxxxxxxx xxxxxxxx", "SOFT-DUAL", L3_SD),
    // TI's hardware extensions (the TIKU A-DSP's encoder): appended after the packet, so no row's id moves
    delta_qual("10011011", Qual::Copr, L3_COPR_QUAL, Tag::S),
    delta(
        "11101011 MMMMMMMM kkss00kk",
        "MOV {s}, dbl({M}), copr({k})",
        Flow::Seq,
        L3_COPR_STORE,
        Tag::S,
    ),
    delta("0101111E 01kkkkkk", "COPR {k}", Flow::Seq, L3_COPR_K6, Tag::S),
    // the store of a 23-bit register as TI's assembler writes it; Table 6-1 prints it under 0xED (row above)
    tools(
        "11101011 MMMMMMMM XXXX0101",
        "MOV {X}, dbl({M})",
        Flow::Seq,
        R2_XA_STORE,
        Tag::D,
    ),
];

/// How many rows of [`ROWS`] are SPRU374G Table 6-1's (the rest are Lead3 deltas and the tools' forms).
pub const N_TABLE61: usize = 393;

/// The soft-dual packet's row ([`Role::SoftDual`]): 406, the last row before the hardware extensions' (rows are
/// appended, never renumbered).
pub const SOFT_DUAL_ROW: crate::decode::RowId = 406;

const _: () = assert!(
    matches!(ROWS[SOFT_DUAL_ROW as usize].role, Role::SoftDual),
    "the soft-dual packet's row"
);
