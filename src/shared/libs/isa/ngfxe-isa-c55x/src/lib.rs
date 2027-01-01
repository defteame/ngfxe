// SPDX-License-Identifier: MPL-2.0

//! The Lead3 (TI C55x) encoding table, length engine, encoder and disassembler, with no emulator dependency. The Lead3
//! is TI's early C55x inside the UPP. The encoder serves tests; the disassembler writes TI's mnemonic syntax. Without
//! an emulator dependency, the firmware tools decode as the core does.
//!
//! | Module | Holds | From |
//! |---|---|---|
//! | [`table`] | one [`table::Row`] per opcode row of SPRU374G Table 6-1 (393) and per Lead3 delta, each cited and tagged | SPRU374G pp. 6-2 to 6-14; the firmware's use |
//! | [`field`] | this crate's field alphabet and field extraction | SPRU374G Table 6-2 |
//! | [`operand`] | registers, conditions, memory operands and their extensions, their pointer modifiers, swap codes | SPRU374G Table 6-2, §3.2; SPRU371F §6.4 |
//! | [`mmr`] | the memory-mapped registers and the Lead3's reserved-address use | SPRU371F Table 2-2 |
//! | [`decode`](mod@decode) | one instruction from bytes: opcode, extension, qualifiers; unknown heads explicit | SPRU374G §2.2, §3.2, pp. 5-149, 5-161, 5-237, 5-363 |
//! | [`encode`] | bytes from a row and field values (round trips, synthetic fixtures) | — |
//! | [`disasm`] | TI mnemonic syntax | SPRU374G |
//! | [`soft_dual`] | the soft-dual packets: two instructions in one encoding under the heads `0x8A`–`0x8F`, decoded to their two members, and their encoder | SPRU374G §2.4; US 6,658,578 FIG. 47 \[R\]; the delta register's `L3-SD-*` |
//! | [`later`] | the rows whose reserved bits a later manual gives a meaning, and whether an instruction has one set | SWPU067E pp. 6-3, 6-9 to 6-11; the delta register's `R2-LATER-FORMS` |
//! | [`copr`] | TI's hardware extensions' instructions (`copr()`): the three encodings and how a bundle's instructions make one operation | SPRU098; EP 0 992 895 A1 \[R\]; the delta register's `L3-COPR-*` |
//!
//! Every Table 6-1 row is here with its length and fields. The operand templates follow the manual's syntax; where the
//! manual names two fields of one kind without saying which is which, the order was chosen \[S\]: the `MAXDIFF`
//! family's accumulators, the two-accumulator rows' `DD` fields (the dual MACs' `uuDD DDg%`, `FIRSADD`/`FIRSSUB`,
//! `MACM`/`MASM :: MOV`, `LMS`, `SQDST`, `ABDST`: the first `ACx`, `d` here) and the dual MACs' `uu` bits (`u` the data
//! operands', `w` the coefficient's). radare2's reading settled the last two: SPRU374G §1.4.2.7 ties `uns` to the data
//! pair and to the coefficient pair \[C\], and the firmware reads them as here (the decimating FIR's seeded outputs,
//! the AMR codec against 3GPP TS 26.074, `SQDST`/`ABDST`/`LMS`'s dataflow, a gain and its inverse as unsigned
//! coefficients \[D\]); radare2 reads the `MAXDIFF` family's as here \[R\]. The Lead3 rows are
//! the six `MDP05`/`MDP67` moves and `NOP_16`, which decode; the six extended-register rows, listed stops in the
//! Lead3's reading ([`decode::Unknown::Listed`]); the soft-dual packet under the heads `8A`–`8F` ([`soft_dual`]: a
//! form the delta register leaves undecided decodes as the head's unknown form); and the hardware extensions' three
//! encodings ([`copr`]): the qualifier `9B`, `copr(k6)` and the `EB` store. The other heads Table 6-1 leaves unassigned
//! (`0A 0B 6B 88 89 93 97 B9 BA FD FE FF`) decode as [`decode::Unknown::Head`].
//!
//! The manuals are TI's public documentation, read for facts; the bit patterns are re-typed in this crate's own
//! notation and no table or text of theirs is copied (`LICENSING.md#facts-only-sources`). No decoder of another
//! project was read or mined: radare2 and gDSPsim are facts-only sources, run as separate programs and never linked
//! (radare2 by `cargo xtask dsp r2-compare`).

#![no_std]

pub mod copr;
pub mod decode;
pub mod disasm;
pub mod encode;
pub mod field;
pub mod later;
pub mod mmr;
pub mod operand;
pub mod soft_dual;
pub mod table;

pub use decode::{Form, Insn, Known, Quals, RowId, Rows, Unknown, decode, decode_with};
pub use disasm::Disasm;
pub use operand::Modes;
pub use soft_dual::SoftDual;
pub use table::{Flow, Qual, ROWS, Role, Row, Tag};
