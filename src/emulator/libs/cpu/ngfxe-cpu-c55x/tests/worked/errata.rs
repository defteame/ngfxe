// SPDX-License-Identifier: MPL-2.0

//! The errata. Where a worked example disagrees with its manual's operation text, or is not the manual's own syntax,
//! the text decides (checked against a second example or SPRU375G's wording where one exists). The vector keeps the
//! corrected value and the erratum records both sides. A vector is never tuned to what the core does.

use super::Doc;

/// What kind of mistake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A value of the Before/After table contradicts the operation text.
    Value,
    /// A row of the table names the wrong register or location.
    Name,
    /// The instruction's text is not the manual's own syntax.
    Syntax,
    /// The listing around the example (addresses, the instructions it shows) contradicts the instruction's size or
    /// the table; the vector's rows do not depend on it.
    Listing,
}

/// One erratum.
#[derive(Clone, Copy, Debug)]
pub struct Erratum {
    /// A stable id: `E374-<page>[letter]`, or a name for one mistake repeated on several pages.
    pub id: &'static str,
    /// The document.
    pub doc: Doc,
    /// The page (the first, for a repeated one).
    pub page: &'static str,
    /// The kind.
    pub kind: Kind,
    /// What the example shows.
    pub shows: &'static str,
    /// What the manual's text says, with the evidence, and so what the vector keeps.
    pub text: &'static str,
    /// For an erratum no vector cites (a prose-only example's, or one no vector can use): why.
    pub vector: &'static str,
}

use Doc::{Spru371f, Spru374g};
use Kind::{Listing, Name, Syntax, Value};

/// The errata, in page order.
pub const ERRATA: &[Erratum] = &[
    Erratum {
        id: "E374-AUNIT-CARRY",
        doc: Spru374g,
        page: "5-19",
        kind: Value,
        shows: "ADD *AR3+, T0, T1 (p. 5-19): CARRY 0 before, 1 after (3300h + EF00h, a carry out of bit 15); MIN AC1, \
                T1 (p. 5-230): CARRY 0 before, 1 after ('the CARRY status bit is set to 1')",
        text: "with a T or AR destination these run in the A-unit ALU, and neither page's A-unit case mentions CARRY \
               (it lists CARRY under the accumulator case only); SPRU371F §2.10.1.2 ties CARRY to additions and \
               subtractions in the D-unit ALU and to MIN, MAX, ABS and NEG 'when the destination register (dst) is \
               an accumulator'. The vectors keep CARRY unchanged [S: the texts decide; the examples read the other \
               way, and MAX's p. 5-221 example 3 is consistent with both].",
        vector: "",
    },
    Erratum {
        id: "E374-5-25",
        doc: Spru374g,
        page: "5-25",
        kind: Value,
        shows: "ADD *AR1 << T0, AC1, AC0: CARRY 0 before, 1 after",
        text: "an addition in the D-unit ALU sets CARRY on a carry out of bit 31 when M40 = 0 and clears it otherwise \
               (SPRU371F §2.10.1.2); 00 2300 0000h + (0300h << 12) = 00 2330 0000h, the example's own AC0, has no \
               carry out of bit 31; the ADDSUB2CC example (p. 5-51: EC00 0000h + CC00h) shows CARRY 0 for the like \
               case. The vector keeps CARRY 0.",
        vector: "",
    },
    Erratum {
        id: "E374-5-80",
        doc: Spru374g,
        page: "5-80",
        kind: Syntax,
        shows: "AND #0FC0, *AR1",
        text: "a hexadecimal constant carries the h suffix (SPRU374G §1.4.2): the description reads the constant as \
               FC0h, and the like OR example (p. 5-354) writes OR #0FC0h, *AR1. The vector assembles AND #0FC0h, *AR1.",
        vector: "",
    },
    Erratum {
        id: "E374-5-87a",
        doc: Spru374g,
        page: "5-87",
        kind: Value,
        shows: "B branch: AC0 00 0000 0001h before, 00 0000 0000h after",
        text: "B changes the PC alone (p. 5-87: it branches to the label; Status Bits: Affects none); AC0 = 0 is the \
               listing's MOV #0, AC0 after the label, which the PC after (006047h) has not reached. The vector keeps \
               AC0 unchanged.",
        vector: "",
    },
    Erratum {
        id: "E374-5-87b",
        doc: Spru374g,
        page: "5-87",
        kind: Listing,
        shows: "B branch at 004042h with the next instruction (MOV #1, AC0) at 004044h",
        text: "a 2-byte B is B L7, whose offset (-64 to 63 bytes from the next instruction) cannot reach 006047h; B \
               L16, the form that reaches it, is 3 bytes (the page's size column), so the next instruction is at \
               004045h.",
        vector: "",
    },
    Erratum {
        id: "E374-5-88a",
        doc: Spru374g,
        page: "5-88",
        kind: Value,
        shows: "B branch (B P24): AC0 00 0000 0001h before, 00 0000 0000h after",
        text: "as E374-5-87a: B P24 changes the PC alone (p. 5-88: Affects none). The vector keeps AC0 unchanged.",
        vector: "",
    },
    Erratum {
        id: "E374-5-88b",
        doc: Spru374g,
        page: "5-88",
        kind: Listing,
        shows: "B P24 at 004042h with the next instruction at 004044h",
        text: "B P24 is 4 bytes (the page's size column): the next instruction is at 004046h; the listing is p. \
               5-87's.",
        vector: "",
    },
    Erratum {
        id: "E374-5-92",
        doc: Spru374g,
        page: "5-92",
        kind: Listing,
        shows: "BCC branch, AC0 != #0 at 004055h with the next instruction at 004057h, branching to 00305Ah",
        text: "L8 cannot reach 00305Ah and BCC L16 is 4 bytes (the page's size column): the next instruction is at \
               004059h; the listing is p. 5-91's (BCC l4).",
        vector: "",
    },
    Erratum {
        id: "E374-5-93",
        doc: Spru374g,
        page: "5-93",
        kind: Listing,
        shows: "BCC branch, AC0 != #0 (BCC P24) at 004055h with the next instruction at 004057h",
        text: "BCC P24 is 5 bytes (the page's size column): the next instruction is at 00405Ah.",
        vector: "",
    },
    Erratum {
        id: "E374-5-99",
        doc: Spru374g,
        page: "5-99",
        kind: Value,
        shows: "BCC branch, T1 != #1 with T1 = 0000h: PC 4079h before, 407Dh after ('the branch is not taken')",
        text: "BCC L8, src RELOP K8 branches when the comparison is true (p. 5-97: 'If the result of the comparison is \
               true, a branch occurs'); 0 != 1 is true, as the description's own premise ('the content of T1 is not \
               equal to 1') says, so the branch is taken. The vector keeps T1 = 0 and expects the PC at the \
               listing's label, 004080h.",
        vector: "",
    },
    Erratum {
        id: "E374-5-153",
        doc: Spru374g,
        page: "5-153",
        kind: Value,
        shows: "FIRSADD *AR0, *AR1, *CDP, AC0, AC1 with SXMD 0: AC0 00 2300 0000h after, ACOV0 0",
        text: "Xmem and Ymem are sign extended according to SXMD (p. 5-152); with SXMD = 0, EF00h is zero extended \
               and (3400h << 16) + (EF00h << 16) = 01 2300 0000h, whose bits 39-31 differ: an overflow at bit 31 \
               (M40 = 0), ACOV0 = 1, no saturation (SATD = 0). TI's values follow SXMD = 1 -- ABDST's example \
               (p. 5-8), with the same two memory operands, lists SXMD = 1 -- so the likelier slip is the SXMD row; \
               SPRU375G p. 5-171 repeats the example as is. The vector keeps TI's before column and expects AC0 = \
               01 2300 0000h, ACOV0 = 1.",
        vector: "",
    },
    Erratum {
        id: "E374-5-155",
        doc: Spru374g,
        page: "5-155",
        kind: Value,
        shows: "FIRSSUB *AR0, *AR1, *CDP, AC0, AC1 with SXMD 0: AC0 00 4500 0000h after, ACOV0 0",
        text: "as E374-5-153: with SXMD = 0, (3400h << 16) - (EF00h << 16) = FF 4500 0000h, an overflow at bit 31, \
               ACOV0 = 1 (CARRY 0, the borrow, as TI shows). TI's AC0 follows SXMD = 1 (ABDST p. 5-8 again). The \
               vector expects AC0 = FF 4500 0000h, ACOV0 = 1.",
        vector: "",
    },
    Erratum {
        id: "E374-5-169",
        doc: Spru374g,
        page: "5-169",
        kind: Name,
        shows: "MACMR *AR1, *CDP, AC2: the row 'AR1 0302' before is 'AR2 0302' after",
        text: "the instruction reads and leaves AR1 (*AR1: no modification); AR2 appears nowhere else. The vector \
               names AR1 in both columns.",
        vector: "",
    },
    Erratum {
        id: "E374-5-199",
        doc: Spru374g,
        page: "5-199",
        kind: Name,
        shows: "MASMR *AR1, *CDP, AC2: the row 'AR1 0302' before is 'AR2 0302' after",
        text: "as E374-5-169. The vector names AR1 in both columns.",
        vector: "",
    },
    Erratum {
        id: "E374-5-221",
        doc: Spru374g,
        page: "5-221",
        kind: Value,
        shows: "MAX AC2, AC1 with M40 0, AC2 = 00 0000 0000h, AC1 = 00 8500 0000h: AC1 unchanged, CARRY 1 ('AC2 is \
                less than AC1')",
        text: "with M40 = 0 the comparison is src(31-0) > dst(31-0), signed (p. 5-219: 'If M40 = 0, src(31-0) \
               content is compared to dst(31-0) content'; CMP's p. 5-137 table: 32-bit signed); 8500 0000h is \
               negative in 32 bits, so AC2's 0 is the maximum: AC1 = 00 0000 0000h, CARRY = 0. TI's values are the \
               40-bit comparison (M40 = 1); SPRU375G p. 5-107 repeats the example. The vector keeps M40 = 0.",
        vector: "",
    },
    Erratum {
        id: "E374-5-249",
        doc: Spru374g,
        page: "5-249",
        kind: Value,
        shows: "MOV dbl(*AR3+), pair(HI(AC2)): AR3 0200h before, 0201h after ('AR3 is incremented by 1')",
        text: "*ARn+ steps a pointer by 2 for a 32-bit (Lmem) access (SPRU371F Table 6-4 notes); the store twin \
               MOV pair(HI(AC0)), dbl(*AR1+) (p. 5-309) shows 'AR1 is incremented by 2'. The vector expects AR3 = \
               0202h.",
        vector: "",
    },
    Erratum {
        id: "E374-5-271",
        doc: Spru374g,
        page: "5-271",
        kind: Value,
        shows: "MOV #248, *(#0501h): the word at 0501h F800h after",
        text: "the description says 'the signed 16-bit value (248) is loaded to address 501h': 248 is 00F8h (K16; K8 \
               cannot hold it). The vector expects 00F8h.",
        vector: "",
    },
    Erratum {
        id: "E374-5-325",
        doc: Spru374g,
        page: "5-325",
        kind: Value,
        shows: "MPY AC1, AC0: the product in AC1 (00 4800 0000h), AC0 unchanged ('the result is stored in AC1')",
        text: "MPY[R] [ACx,] ACy computes ACy = ACy * ACx (p. 5-325): the destination is the last operand, AC0. The \
               product of the two 17-bit fields is the same either way (06000h x 0C000h = 4800 0000h). The vector \
               keeps TI's instruction and expects AC0 = 00 4800 0000h, AC1 unchanged.",
        vector: "",
    },
    Erratum {
        id: "E374-5-380",
        doc: Spru374g,
        page: "5-380",
        kind: Syntax,
        shows: "RETCC ACOV0 = #0",
        text: "no condition of Table 1-3 is spelled so; 'the AC0 overflow bit is equal to 0' is !overflow(AC0). The \
               vector assembles RETCC !overflow(AC0).",
        vector: "",
    },
    Erratum {
        id: "E374-5-410a",
        doc: Spru374g,
        page: "5-410",
        kind: Listing,
        shows: "RPTCC #7, AC1 > #0 at 004004h, the repeated instruction's line blank at 004008h, the next at 00400Bh",
        text: "RPTCC is 3 bytes (the page's size column), so the repeated instruction starts at 004007h; the table \
               determines the blank instruction as MASM *AR1, T0, AC1 (8 x 2354h x 0340h = 0396 8800h, AC1's fall).",
        vector: "",
    },
    Erratum {
        id: "E374-5-410b",
        doc: Spru374g,
        page: "5-410",
        kind: Value,
        shows: "RPTC 0000h after the repeat",
        text: "RPTCC loads RPTC's 8 MSBs with the condition code and leaves them 'untouched during the instruction \
               execution'; its 8 LSBs end at 0 when the condition never fails (pp. 5-408, 5-409, and TI's own \
               4107h/4106h note: condition 41h, count 07h). The vector expects RPTC = 4100h.",
        vector: "",
    },
    Erratum {
        id: "E374-5-492a",
        doc: Spru374g,
        page: "5-492",
        kind: Syntax,
        shows: "repeat (CSR)",
        text: "that is the algebraic syntax (SPRU375G); the mnemonic instruction is RPT CSR (p. 5-393). The vector \
               assembles RPT CSR.",
        vector: "",
    },
    Erratum {
        id: "E374-5-492b",
        doc: Spru374g,
        page: "5-492",
        kind: Value,
        shows: "RPT CSR with CSR = 1 over SUBC *AR1, AC1: AC1 00 0746 0000h to 00 1A18 0007h, CSR 1 to 0",
        text: "two SUBC steps (CSR + 1) give 0746 0000h - (0100h << 15) = 06C6 0000h >= 0, so 0D8C 0001h; then 0D0C \
               0001h, so 1A18 0003h -- the description's own two steps; RPT CSR reads CSR and does not change it \
               (p. 5-393's example shows CSR 3 before and after). The vector expects AC1 = 00 1A18 0003h, CSR = 1.",
        vector: "",
    },
    Erratum {
        id: "E374-BADDR",
        doc: Spru374g,
        page: "5-108",
        kind: Syntax,
        shows: "BNOT AR1, T0 (p. 5-108); BTSTP AR1(T0), AC0 (p. 5-123); the prose examples BCLR AR3, AC0 (p. 5-100) \
                and BSET AR3, AC0 (p. 5-110)",
        text: "a register-bit indirect operand (Baddr) is an AR indirect operand and is written with its * (SPRU371F \
               Figure 6-15; its own examples BSET *+AR2, AC3 and BTSTP *+AR5, AC3); the descriptions read 'the content \
               of AR1(3-0)' and 'the content of AR1(T0)'. The vectors assemble *AR1 and *AR1(T0).",
        vector: "",
    },
    Erratum {
        id: "E371-6-83",
        doc: Spru371f,
        page: "6-83",
        kind: Name,
        shows: "Table 6-21, BTSTP @30, AC3: 'The CPU tests bits 30 and 31 of AC3. It copies the content of AC0(30) \
                into the TC1 bit ... and the content of AC0(31) into the TC2 bit'",
        text: "BTSTP Baddr, src tests the source register's bits (SPRU374G p. 5-122); the instruction and the \
               description's first sentence name AC3. The vector tests AC3's bits.",
        vector: "",
    },
    Erratum {
        id: "E371-6-112",
        doc: Spru371f,
        page: "6-112",
        kind: Listing,
        shows: "Example 6-3: 'BSET AR1LC ; AR0 is configured to be modified circularly'",
        text: "the instruction sets AR1LC and the program's pointer is AR1 (Example 6-2's comment on the same line: \
               'AR1 is configured'). The vectors run AR1 circularly.",
        vector: "",
    },
];
