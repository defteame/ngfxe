// SPDX-License-Identifier: MPL-2.0

//! SPRU371F's valued examples: the chapter 6 tables whose rows give a concrete register state and the address(es) an
//! instruction generates (Tables 6-11 to 6-14, 6-16 to 6-18, 6-21 to 6-23: two rows each), the two DP-direct
//! examples of §6.3.1.1, and the circular-buffer programs of Examples 6-1 to 6-3, each `MOV *AR1+, AC0` a step with
//! the address and the pointer its comment gives.
//!
//! A table gives the state ("for DPH = 3") and the address generated, not the data there. Each vector puts a chosen
//! word at that address and a different one at the address a wrong page would reach \[S\], so the loaded register
//! names the address the core generated (`derived`): `1111h`/`2222h` where TI's address points, `BADxh` where a wrong
//! one would.

use super::*;

/// The circular buffer's words of Examples 6-1 to 6-3: data words `010A00h`–`010A04h` holding their own offsets.
const RING: [(L, u64); 5] = [
    (Mem(0x01_0A00), 0x0A00),
    (Mem(0x01_0A01), 0x0A01),
    (Mem(0x01_0A02), 0x0A02),
    (Mem(0x01_0A03), 0x0A03),
    (Mem(0x01_0A04), 0x0A04),
];

const RING_NOTE: &str = "The program's setup instructions (MOV #3, BK03; BSET AR1LC; AMOV #010000h, XAR1; BSA01 and \
                         AR1) are the before state; the buffer's words 010A00h-010A04h hold their own offsets [S], so \
                         AC0 names the word the step read (the comment's address). SXMD is irrelevant (positive \
                         words).";

/// The vectors.
pub const V: &[Vector] = &[
    Vector {
        page: "6-9",
        mnemonic: "MOV",
        ex: 1,
        what: "§6.3.1.1, the DP-direct data-memory example",
        ti: "MOV @0FFF4h, T2",
        labels: &[(".dp", 0xFFF0)],
        rows: &[(Dph, 0x03, 0x03), (Dp, 0xFFF0, 0xFFF0)],
        chosen: &[(Mem(0x03_FFF4), 0x1111), (Mem(0x00_FFF4), 0xBAD0)],
        derived: &[(T(2), 0x1111)],
        note: "AMOV #03FFF0h, XDP and .dp #0FFF0h precede it: XDP = 03 FFF0h is the before state, .dp the assembler's \
               (Doffset = (FFF4h - FFF0h) & 7Fh = 04h); the address is 03:(FFF0h + 0004h) = 03 FFF4h.",
        ..V371
    },
    Vector {
        page: "6-9",
        mnemonic: "MOV",
        ex: 2,
        what: "§6.3.1.1, the DP-direct MMR example",
        ti: "MOV mmap(@AR0), T2",
        chosen: &[(Ar(0), 0x1111)],
        derived: &[(T(2), 0x1111)],
        note: "mmap() makes the access as if DPH = DP = 0: Doffset = 0010h & 7Fh, AR0's address; AR0 = 1111h chosen.",
        ..V371
    },
    Vector {
        page: "6-36",
        mnemonic: "MOV",
        ex: 1,
        what: "Table 6-11, row 1",
        ti: "MOV *abs16(#2002h), T2",
        rows: &[(Dph, 0x03, 0x03)],
        chosen: &[(Mem(0x03_2002), 0x1111), (Mem(0x00_2002), 0xBAD0)],
        derived: &[(T(2), 0x1111)],
        note: "For DPH = 3: DPH:k16 = 03 2002h.",
        ..V371
    },
    Vector {
        page: "6-36",
        mnemonic: "MOV",
        ex: 2,
        what: "Table 6-11, row 2",
        ti: "MOV dbl(*abs16(#2002h)), pair(T2)",
        rows: &[(Dph, 0x03, 0x03)],
        chosen: &[
            (Mem(0x03_2002), 0x1111),
            (Mem(0x03_2003), 0x2222),
            (Mem(0x00_2002), 0xBAD0),
            (Mem(0x00_2003), 0xBAD1),
        ],
        derived: &[(T(2), 0x1111), (T(3), 0x2222)],
        note: "For DPH = 3: 03 2002h into T2, 03 2003h into T3.",
        ..V371
    },
    Vector {
        page: "6-37",
        mnemonic: "MOV",
        ex: 1,
        what: "Table 6-12, row 1",
        ti: "MOV *(#032002h), T2",
        chosen: &[(Mem(0x03_2002), 0x1111), (Mem(0x00_2002), 0xBAD0)],
        derived: &[(T(2), 0x1111)],
        note: "k23 = 03 2002h.",
        ..V371
    },
    Vector {
        page: "6-37",
        mnemonic: "MOV",
        ex: 2,
        what: "Table 6-12, row 2",
        ti: "MOV dbl(*(#032002h)), pair(T2)",
        chosen: &[
            (Mem(0x03_2002), 0x1111),
            (Mem(0x03_2003), 0x2222),
            (Mem(0x00_2002), 0xBAD0),
            (Mem(0x00_2003), 0xBAD1),
        ],
        derived: &[(T(2), 0x1111), (T(3), 0x2222)],
        note: "k23 = 03 2002h, k23 + 1 = 03 2003h.",
        ..V371
    },
    Vector {
        page: "6-38",
        mnemonic: "MOV",
        ex: 1,
        what: "Table 6-13, row 1",
        ti: "MOV @0005h, T2",
        rows: &[(Dph, 0x03, 0x03), (Dp, 0x0000, 0x0000)],
        chosen: &[(Mem(0x03_0005), 0x1111)],
        derived: &[(T(2), 0x1111)],
        note: "For DPH = 3, DP = .dp = 0: DPH:(DP + Doffset) = 03 0005h.",
        ..V371
    },
    Vector {
        page: "6-38",
        mnemonic: "MOV",
        ex: 2,
        what: "Table 6-13, row 2",
        ti: "MOV dbl(@0005h), pair(T2)",
        rows: &[(Dph, 0x03, 0x03), (Dp, 0x0000, 0x0000)],
        chosen: &[
            (Mem(0x03_0005), 0x1111),
            (Mem(0x03_0004), 0x2222),
            (Mem(0x03_0006), 0xBAD0),
        ],
        derived: &[(T(2), 0x1111), (T(3), 0x2222)],
        note: "For DPH = 3, DP = .dp = 0: 03 0005h into T2 and, by the long-word alignment rule, the preceding even \
               address 03 0004h into T3.",
        ..V371
    },
    Vector {
        page: "6-38",
        mnemonic: "MOV",
        ex: 3,
        what: "Table 6-14, row 1",
        ti: "MOV *SP(5), T2",
        rows: &[(Sp, 0xFF00, 0xFF00), (Sph, 0x00, 0x00)],
        chosen: &[(CPL, 1), (Mem(0x00_FF05), 0x1111)],
        derived: &[(T(2), 0x1111)],
        note: "For SP = FF00h and SPH = 0: SPH:(SP + offset) = 00 FF05h. *SP(offset) is the direct operand with CPL = \
               1 (§6.5.2): CPL = 1 chosen [D].",
        ..V371
    },
    Vector {
        page: "6-38",
        mnemonic: "MOV",
        ex: 4,
        what: "Table 6-14, row 2",
        ti: "MOV dbl(*SP(5)), pair(T2)",
        rows: &[(Sp, 0xFF00, 0xFF00), (Sph, 0x00, 0x00)],
        chosen: &[
            (CPL, 1),
            (Mem(0x00_FF05), 0x1111),
            (Mem(0x00_FF04), 0x2222),
            (Mem(0x00_FF06), 0xBAD0),
        ],
        derived: &[(T(2), 0x1111), (T(3), 0x2222)],
        note: "For SP = FF00h and SPH = 0: 00 FF05h into T2, the preceding even address 00 FF04h into T3. CPL = 1 \
               chosen [D], as row 1.",
        ..V371
    },
    Vector {
        page: "6-61",
        mnemonic: "MOV",
        ex: 1,
        what: "Table 6-16, row 1",
        ti: "MOV *abs16(#AR2), T2",
        rows: &[(Dph, 0x00, 0x00)],
        chosen: &[(Ar(2), 0x1111)],
        derived: &[(T(2), 0x1111)],
        note: "DPH must be 0: DPH:k16 = 00 0012h, AR2's address; AR2 = 1111h chosen.",
        ..V371
    },
    Vector {
        page: "6-61",
        mnemonic: "MOV",
        ex: 2,
        what: "Table 6-16, row 2",
        ti: "MOV dbl(*abs16(#AR2)), pair(T2)",
        rows: &[(Dph, 0x00, 0x00)],
        chosen: &[(Ar(2), 0x1111), (Ar(3), 0x2222)],
        derived: &[(T(2), 0x1111), (T(3), 0x2222)],
        note: "00 0012h and 00 0013h, AR2 and AR3 (1111h, 2222h chosen), into T2 and T3.",
        ..V371
    },
    Vector {
        page: "6-61",
        mnemonic: "MOV",
        ex: 3,
        what: "Table 6-17, row 1",
        ti: "MOV *(#AC0L), T2",
        chosen: &[(Ac(0), 0x00_2222_1111)],
        derived: &[(T(2), 0x1111)],
        note: "k23 = 00 0008h, AC0(15-0); AC0 = 00 2222 1111h chosen.",
        ..V371
    },
    Vector {
        page: "6-61",
        mnemonic: "MOV",
        ex: 4,
        what: "Table 6-17, row 2",
        ti: "MOV dbl(*(#AC0L)), pair(T2)",
        chosen: &[(Ac(0), 0x00_2222_1111)],
        derived: &[(T(2), 0x1111), (T(3), 0x2222)],
        note: "00 0008h and 00 0009h: AC0(15-0) into T2 and AC0(31-16) into T3, as the table's description says.",
        ..V371
    },
    Vector {
        page: "6-62",
        mnemonic: "MOV",
        ex: 1,
        what: "Table 6-18, row 1",
        ti: "MOV mmap(@AC0L), AR2",
        rows: &[(Dph, 0x00, 0x00), (Dp, 0x0000, 0x0000)],
        chosen: &[(Ac(0), 0x00_2222_1111)],
        derived: &[(Ar(2), 0x1111)],
        note: "DPH = DP = 0: 00:(0000h + 0008h) = 00 0008h, AC0(15-0).",
        ..V371
    },
    Vector {
        page: "6-62",
        mnemonic: "MOV",
        ex: 2,
        what: "Table 6-18, row 2",
        ti: "MOV dbl(mmap(@AC0L)), pair(AR2)",
        rows: &[(Dph, 0x00, 0x00), (Dp, 0x0000, 0x0000)],
        chosen: &[(Ac(0), 0x00_2222_1111)],
        derived: &[(Ar(2), 0x1111), (Ar(3), 0x2222)],
        note: "00 0008h and 00 0009h: AC0(15-0) into AR2 and AC0(31-16) into AR3.",
        ..V371
    },
    Vector {
        page: "6-83",
        mnemonic: "BSET",
        ex: 1,
        what: "Table 6-21, row 1",
        ti: "BSET @0, AC3",
        chosen: &[(Ac(3), 0x12_3456_7890)],
        derived: &[(Ac(3), 0x12_3456_7891)],
        note: "Bit address 0: bit 0 of AC3 set; AC3 = 12 3456 7890h chosen.",
        ..V371
    },
    Vector {
        page: "6-83",
        mnemonic: "BTSTP",
        ex: 2,
        what: "Table 6-21, row 2",
        ti: "BTSTP @30, AC3",
        chosen: &[(Ac(3), 0x00_4000_0000), (Ac(0), 0x00_8000_0000)],
        derived: &[(TC1, 1), (TC2, 0)],
        errata: &["E371-6-83"],
        note: "Bit addresses 30 and 31: AC3(30) into TC1, AC3(31) into TC2; AC3 = 00 4000 0000h chosen, and AC0 its \
               mirror, 00 8000 0000h, so the erratum's register would give the other answer.",
        ..V371
    },
    Vector {
        page: "6-97",
        mnemonic: "MOV",
        ex: 1,
        what: "Table 6-22, row 1",
        ti: "MOV port(#2), AR2",
        chosen: &[(Io(0x0002), 0x1111)],
        derived: &[(Ar(2), 0x1111)],
        note: "k16 = 0002h: the I/O word there (1111h, chosen) into AR2.",
        ..V371
    },
    Vector {
        page: "6-97",
        mnemonic: "MOV",
        ex: 2,
        what: "Table 6-22, row 2",
        ti: "MOV AR0, port(#0F000h)",
        chosen: &[(Ar(0), 0x2222)],
        derived: &[(Io(0xF000), 0x2222)],
        note: "k16 = F000h: AR0 (2222h, chosen) to the I/O word there.",
        ..V371
    },
    Vector {
        page: "6-98",
        mnemonic: "MOV",
        ex: 1,
        what: "Table 6-23, row 1",
        ti: "MOV port(@0), T2",
        rows: &[(Pdp, 511, 511)],
        chosen: &[(Io(0xFF80), 0x1111)],
        derived: &[(T(2), 0x1111)],
        note: "For PDP = 511: PDP:Poffset = FF80h, the top of peripheral page 511 (1111h there, chosen).",
        ..V371
    },
    Vector {
        page: "6-98",
        mnemonic: "MOV",
        ex: 2,
        what: "Table 6-23, row 2",
        ti: "MOV T2, port(@127)",
        rows: &[(Pdp, 511, 511)],
        chosen: &[(T(2), 0x2222)],
        derived: &[(Io(0xFFFF), 0x2222)],
        note: "For PDP = 511: PDP:Poffset = FFFFh, the bottom of peripheral page 511; T2 = 2222h chosen.",
        ..V371
    },
    Vector {
        page: "6-111",
        mnemonic: "MOV",
        ex: 1,
        what: "Example 6-1, the first MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0000, 0x01_0001),
            (Bsa(0), 0x0A02, 0x0A02),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A02)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-111",
        mnemonic: "MOV",
        ex: 2,
        what: "Example 6-1, the second MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0001, 0x01_0002),
            (Bsa(0), 0x0A02, 0x0A02),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A03)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-111",
        mnemonic: "MOV",
        ex: 3,
        what: "Example 6-1, the third MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0002, 0x01_0000),
            (Bsa(0), 0x0A02, 0x0A02),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A04)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-111",
        mnemonic: "MOV",
        ex: 4,
        what: "Example 6-1, the fourth MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0000, 0x01_0001),
            (Bsa(0), 0x0A02, 0x0A02),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A02)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-112",
        mnemonic: "MOV",
        ex: 1,
        what: "Example 6-2, the first MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0A01, 0x01_0A02),
            (Bsa(0), 0x0000, 0x0000),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A01)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-112",
        mnemonic: "MOV",
        ex: 2,
        what: "Example 6-2, the second MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0A02, 0x01_0A00),
            (Bsa(0), 0x0000, 0x0000),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A02)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-112",
        mnemonic: "MOV",
        ex: 3,
        what: "Example 6-2, the third MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0A00, 0x01_0A01),
            (Bsa(0), 0x0000, 0x0000),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A00)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-112",
        mnemonic: "MOV",
        ex: 1,
        what: "Example 6-3, the first MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0A01, 0x01_0A02),
            (Bsa(0), 0x0002, 0x0002),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A03)],
        errata: &["E371-6-112"],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-112",
        mnemonic: "MOV",
        ex: 2,
        what: "Example 6-3, the second MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0A02, 0x01_0A00),
            (Bsa(0), 0x0002, 0x0002),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A04)],
        note: RING_NOTE,
        ..V371
    },
    Vector {
        page: "6-112",
        mnemonic: "MOV",
        ex: 3,
        what: "Example 6-3, the third MOV *AR1+, AC0",
        ti: "MOV *AR1+, AC0",
        rows: &[
            (Bk(0), 3, 3),
            (AR1LC, 1, 1),
            (Xar(1), 0x01_0A00, 0x01_0A01),
            (Bsa(0), 0x0002, 0x0002),
        ],
        chosen: &RING,
        derived: &[(Ac(0), 0x0A02)],
        note: RING_NOTE,
        ..V371
    },
];
