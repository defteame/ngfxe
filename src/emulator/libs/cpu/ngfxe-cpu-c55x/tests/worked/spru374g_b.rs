// SPDX-License-Identifier: MPL-2.0

//! SPRU374G's valued examples, pages 5-255 to 5-515 (`MOV Smem, dst` to XOR), in page order; the conventions are
//! [`super::spru374g_a`]'s.

use super::*;

/// Where a `*ARn` or `*CDP` row's word is put when TI gives the pointer no value \[S\].
const P0: u64 = 0x0300;
const P1: u64 = 0x0400;

/// The memory the two `RPT` examples' `MACM` reads.
const RPT_MEM: [Row; 8] = [
    (Mem(0x0200), 0xAC03, 0xAC03),
    (Mem(0x0201), 0x3468, 0x3468),
    (Mem(0x0202), 0xFE00, 0xFE00),
    (Mem(0x0203), 0x23DC, 0x23DC),
    (Mem(0x0400), 0xD768, 0xD768),
    (Mem(0x0401), 0x6987, 0x6987),
    (Mem(0x0402), 0x3400, 0x3400),
    (Mem(0x0403), 0x7900, 0x7900),
];

/// The vectors.
pub const V: &[Vector] = &[
    Vector {
        page: "5-255",
        mnemonic: "MOV",
        ti: "MOV *AR3+, AR1",
        rows: &[
            (Ar(1), 0xFC00, 0x3400),
            (Ar(3), 0x0200, 0x0201),
            (Mem(0x0200), 0x3400, 0x3400),
        ],
        ..V374
    },
    Vector {
        page: "5-263",
        mnemonic: "MOV",
        ti: "MOV #248, AC1",
        rows: &[(Ac(1), 0x00_0200_FC00, 0x00_0000_00F8)],
        ..V374
    },
    Vector {
        page: "5-270",
        mnemonic: "MOV",
        ti: "MOV dbl(*AR3), XAR1",
        rows: &[
            (Xar(1), 0x00_0000, 0x12_0FD3),
            (Ar(3), 0x0200, 0x0200),
            (Mem(0x0200), 0x3492, 0x3492),
            (Mem(0x0201), 0x0FD3, 0x0FD3),
        ],
        ..V374
    },
    Vector {
        page: "5-271",
        mnemonic: "MOV",
        ti: "MOV #248, *(#0501h)",
        rows: &[(Mem(0x0501), 0xFC00, 0x00F8)],
        errata: &["E374-5-271"],
        note: "248 does not fit K8 (-128 to 127): the form is MOV K16, Smem.",
        ..V374
    },
    Vector {
        page: "5-272",
        mnemonic: "MOV",
        ti: "MOV HI(AC0), AR2",
        rows: &[(Ac(0), 0x01_E500_0030, 0x01_E500_0030), (Ar(2), 0x0200, 0xE500)],
        ..V374
    },
    Vector {
        page: "5-274",
        mnemonic: "MOV",
        ti: "MOV AC0, AC1",
        rows: &[
            (Ac(0), 0x01_E500_0030, 0x01_E500_0030),
            (Ac(1), 0x00_2800_0200, 0x01_E500_0030),
            (M40, 0, 0),
            (SATD, 0, 0),
            (ACOV1, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-277",
        mnemonic: "MOV",
        ti: "MOV T1, BRC1",
        rows: &[(T(1), 0x0034, 0x0034), (Brc(1), 0x00EA, 0x0034), (Brs1, 0x00EA, 0x0034)],
        ..V374
    },
    Vector {
        page: "5-279",
        mnemonic: "MOV",
        ti: "MOV BRC1, T1",
        rows: &[(T(1), 0x0034, 0x00EA), (Brc(1), 0x00EA, 0x00EA)],
        ..V374
    },
    Vector {
        page: "5-282",
        mnemonic: "MOV",
        ti: "MOV *CDP, *(#0500h)",
        rows: &[(AT_CDP, 0x3400, 0x3400), (Mem(0x0500), 0x0000, 0x3400)],
        chosen: &[(Cdp, P0)],
        note: "*CDP names no address: CDP = 0300h chosen.",
        ..V374
    },
    Vector {
        page: "5-284",
        mnemonic: "MOV",
        ti: "MOV *(CDP + T0), dbl(*AR1)",
        rows: &[
            (T(0), 0x0005, 0x0005),
            (Cdp, 0x0200, 0x0205),
            (Ar(1), 0x0300, 0x0300),
            (Mem(0x0200), 0x3400, 0x3400),
            (Mem(0x0201), 0x0FD3, 0x0FD3),
            (Mem(0x0300), 0x0000, 0x3400),
            (Mem(0x0301), 0x0000, 0x0FD3),
        ],
        ..V374
    },
    Vector {
        page: "5-286",
        mnemonic: "MOV",
        ti: "MOV dbl(*AR0), dbl(*AR1)",
        rows: &[
            (Ar(0), 0x0300, 0x0300),
            (Ar(1), 0x0400, 0x0400),
            (Mem(0x0300), 0x3400, 0x3400),
            (Mem(0x0301), 0x0FD3, 0x0FD3),
            (Mem(0x0400), 0x0000, 0x3400),
            (Mem(0x0401), 0x0000, 0x0FD3),
        ],
        ..V374
    },
    Vector {
        page: "5-307",
        mnemonic: "MOV",
        ti: "MOV AC0, *AR1, *AR2",
        rows: &[
            (Ac(0), 0x01_4500_0030, 0x01_4500_0030),
            (Ar(1), 0x0200, 0x0200),
            (Ar(2), 0x0201, 0x0201),
            (Mem(0x0200), 0x3400, 0x0030),
            (Mem(0x0201), 0x0FD3, 0x4500),
        ],
        ..V374
    },
    Vector {
        page: "5-309",
        mnemonic: "MOV",
        ti: "MOV pair(HI(AC0)), dbl(*AR1+)",
        rows: &[
            (Ac(0), 0x01_4500_0030, 0x01_4500_0030),
            (Ac(1), 0x03_5644_F800, 0x03_5644_F800),
            (Ar(1), 0x0200, 0x0202),
            (Mem(0x0200), 0x3400, 0x4500),
            (Mem(0x0201), 0x0FD3, 0x5644),
        ],
        ..V374
    },
    Vector {
        page: "5-312",
        mnemonic: "MOV",
        ti: "MOV AC0, *(#0E10h)",
        rows: &[(Ac(0), 0x23_0400_6500, 0x23_0400_6500), (Mem(0x0E10), 0x0000, 0x6500)],
        ..V374
    },
    Vector {
        page: "5-313",
        mnemonic: "MOV",
        ti: "MOV AC1, high_byte(*AR1)",
        rows: &[
            (Ac(1), 0x20_FC00_6788, 0x20_FC00_6788),
            (Ar(1), 0x0200, 0x0200),
            (Mem(0x0200), 0x6903, 0x8803),
        ],
        ..V374
    },
    Vector {
        page: "5-317",
        mnemonic: "MOV",
        ex: 1,
        ti: "MOV SP, *AR1+",
        rows: &[
            (Ar(1), 0x0200, 0x0201),
            (Sp, 0x0200, 0x0200),
            (Mem(0x0200), 0x0000, 0x0200),
        ],
        ..V374
    },
    Vector {
        page: "5-318",
        mnemonic: "MOV",
        ex: 2,
        ti: "MOV SSP, *AR1+",
        rows: &[
            (Ar(1), 0x0201, 0x0202),
            (Ssp, 0x0000, 0x0000),
            (Mem(0x0201), 0x00FF, 0x0000),
        ],
        ..V374
    },
    Vector {
        page: "5-318",
        mnemonic: "MOV",
        ex: 3,
        ti: "MOV TRN0, *AR1+",
        rows: &[
            (Ar(1), 0x0202, 0x0203),
            (Trn(0), 0x3490, 0x3490),
            (Mem(0x0202), 0x0000, 0x3490),
        ],
        ..V374
    },
    Vector {
        page: "5-318",
        mnemonic: "MOV",
        ex: 4,
        ti: "MOV TRN1, *AR1+",
        rows: &[
            (Ar(1), 0x0203, 0x0204),
            (Trn(1), 0x0020, 0x0020),
            (Mem(0x0203), 0x0000, 0x0020),
        ],
        ..V374
    },
    Vector {
        page: "5-320",
        mnemonic: "MOV",
        ti: "MOV XAR1, dbl(*AR3)",
        rows: &[
            (Xar(1), 0x7F_3492, 0x7F_3492),
            (Ar(3), 0x0200, 0x0200),
            (Mem(0x0200), 0x3765, 0x007F),
            (Mem(0x0201), 0x0FD3, 0x3492),
        ],
        ..V374
    },
    Vector {
        page: "5-325",
        mnemonic: "MPY",
        ti: "MPY AC1, AC0",
        rows: &[
            (Ac(0), 0x02_6000_3400, 0x00_4800_0000),
            (Ac(1), 0x00_C000_0000, 0x00_C000_0000),
            (M40, 1, 1),
            (FRCT, 0, 0),
            (ACOV1, 0, 0),
        ],
        errata: &["E374-5-325"],
        ..V374
    },
    Vector {
        page: "5-341",
        mnemonic: "MPYM::MOV",
        ti: "MPYMR *AR0+, T0, AC1\n:: MOV HI(AC0 << T2), *AR1+",
        rows: &[
            (Ac(0), 0xFF_8421_1234, 0xFF_8421_1234),
            (Ac(1), 0x00_0000_0000, 0x00_2000_0000),
            (Ar(0), 0x0200, 0x0201),
            (Ar(1), 0x0300, 0x0301),
            (T(0), 0x4000, 0x4000),
            (T(2), 0x0004, 0x0004),
            (Mem(0x0200), 0x4000, 0x4000),
            (Mem(0x0300), 0x1111, 0x4211),
            (FRCT, 1, 1),
            (ACOV1, 0, 0),
            (CARRY, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-345",
        mnemonic: "NOT",
        ti: "NOT AC0, AC1",
        rows: &[
            (Ac(0), 0x7E_2355_4FC0, 0x7E_2355_4FC0),
            (Ac(1), 0x00_2300_5678, 0x81_DCAA_B03F),
        ],
        ..V374
    },
    Vector {
        page: "5-351",
        mnemonic: "OR",
        ti: "OR AC0 << #4, AC1",
        rows: &[
            (Ac(0), 0x7E_2355_4FC0, 0x7E_2355_4FC0),
            (Ac(1), 0x0F_E340_5678, 0x0F_F754_FE78),
        ],
        ..V374
    },
    Vector {
        page: "5-354",
        mnemonic: "OR",
        ti: "OR #0FC0h, *AR1",
        rows: &[(at_ar(1), 0x5678, 0x5FF8)],
        chosen: &[(Ar(1), P0)],
        note: "*AR1 names no address: AR1 = 0300h chosen.",
        ..V374
    },
    Vector {
        page: "5-356",
        mnemonic: "POP",
        ti: "POP AC0, AC1",
        rows: &[
            (Ac(0), 0x00_4500_0000, 0x00_4500_4890),
            (Ac(1), 0xF7_5678_9432, 0xF7_5678_2300),
            (Sp, 0x0300, 0x0302),
            (Mem(0x0300), 0x4890, 0x4890),
            (Mem(0x0301), 0x2300, 0x2300),
        ],
        ..V374
    },
    Vector {
        page: "5-359",
        mnemonic: "POP",
        ti: "POP dbl(AC1)",
        rows: &[
            (Ac(1), 0x03_3800_FC00, 0x03_5644_F800),
            (Sp, 0x0304, 0x0306),
            (Mem(0x0304), 0x5644, 0x5644),
            (Mem(0x0305), 0xF800, 0xF800),
        ],
        ..V374
    },
    Vector {
        page: "5-360",
        mnemonic: "POP",
        ti: "POP *AR1",
        rows: &[
            (Ar(1), 0x0200, 0x0200),
            (Sp, 0x0300, 0x0301),
            (Mem(0x0200), 0x3400, 0x6903),
            (Mem(0x0300), 0x6903, 0x6903),
        ],
        ..V374
    },
    Vector {
        page: "5-366",
        mnemonic: "PSH",
        ti: "PSH AR0, AC1",
        rows: &[
            (Ar(0), 0x0300, 0x0300),
            (Ac(1), 0x03_5644_F800, 0x03_5644_F800),
            (Sp, 0x0300, 0x02FE),
            (Mem(0x02FE), 0x0000, 0x0300),
            (Mem(0x02FF), 0x0000, 0xF800),
            (Mem(0x0300), 0x5890, 0x5890),
        ],
        ..V374
    },
    Vector {
        page: "5-370",
        mnemonic: "PSH",
        ti: "PSH *AR1",
        rows: &[
            (at_ar(1), 0x6903, 0x6903),
            (Sp, 0x0305, 0x0304),
            (Mem(0x0304), 0x0000, 0x6903),
            (Mem(0x0305), 0x0300, 0x0300),
        ],
        chosen: &[(Ar(1), P1)],
        note: "*AR1 names no address: AR1 = 0400h chosen, clear of the stack's words.",
        ..V374
    },
    Vector {
        page: "5-380",
        mnemonic: "RETCC",
        ti: "RETCC ACOV0 = #0",
        asm: Some("RETCC !overflow(AC0)"),
        rows: &[(ACOV0, 0, 0)],
        chosen: &[
            (Sp, 0x02FF),
            (Ssp, 0x03FF),
            (Mem(0x02FF), 0x4000),
            (Mem(0x03FF), 0x0000),
        ],
        derived: &[(Pc, 0x004000), (Sp, 0x0300), (Ssp, 0x0400)],
        errata: &["E374-5-380"],
        note: "TI's PC and SP rows carry no values ('(return address)'): a slow return (the dual stacks, the page's \
               default) from stacks chosen [S] -- SP = 02FFh holding PC(15-0) = 4000h, SSP = 03FFh holding the loop \
               bits and PC(23-16) = 0 -- returns to 004000h with SP = 0300h and SSP = 0400h (p. 5-379's figure) [D].",
        ..V374
    },
    Vector {
        page: "5-384",
        mnemonic: "ROL",
        ti: "ROL CARRY, AC1, TC2, AC1",
        rows: &[
            (Ac(1), 0x0F_E340_5678, 0x00_C680_ACF1),
            (TC2, 1, 1),
            (CARRY, 1, 1),
            (M40, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-386",
        mnemonic: "ROR",
        ti: "ROR TC2, AC0, TC2, AC1",
        rows: &[
            (Ac(0), 0x5F_B000_1234, 0x5F_B000_1234),
            (Ac(1), 0x00_C680_ACF1, 0x00_D800_091A),
            (TC2, 1, 0),
            (M40, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-388",
        mnemonic: "ROUND",
        ti: "ROUND AC0, AC1",
        fields: &[(b'r', 1)],
        rows: &[
            (Ac(0), 0xEF_0FF0_8023, 0xEF_0FF0_8023),
            (Ac(1), 0x00_0000_0000, 0xEF_0FF1_0000),
            (RDM, 1, 1),
            (M40, 0, 0),
            (SATD, 0, 0),
            (ACOV1, 0, 1),
        ],
        note: "ROUND always rounds, but its row carries the rounding bit %, which its syntax cannot spell: the vector \
               encodes % = 1, rounding enabled (SPRU374G Table 6-2) [S].",
        ..V374
    },
    Vector {
        page: "5-391",
        mnemonic: "RPT",
        ex: 1,
        ti: "RPT #3\nMACM *AR3+, *AR4+, AC1",
        asm: Some("RPT #3\nMACM *AR3+, *AR4+, AC1, AC1"),
        rows: &[
            (Ac(1), 0x00_0000_0000, 0x00_3376_AD10),
            (Ar(3), 0x0200, 0x0204),
            (Ar(4), 0x0400, 0x0404),
            RPT_MEM[0],
            RPT_MEM[1],
            RPT_MEM[2],
            RPT_MEM[3],
            RPT_MEM[4],
            RPT_MEM[5],
            RPT_MEM[6],
            RPT_MEM[7],
        ],
        chosen: &[(SXMD, 1)],
        note: "TI omits MACM's optional [ACx,] (= ACy) that the row's template always spells. SXMD is not listed; \
               the sum of the four signed products is 00 3376 AD10h with SXMD = 1 only [D]. The run is the repeat \
               and the four MACMs.",
        ..V374
    },
    Vector {
        page: "5-393",
        mnemonic: "RPT",
        ti: "RPT CSR\nMACM *AR3+, *AR4+, AC1",
        asm: Some("RPT CSR\nMACM *AR3+, *AR4+, AC1, AC1"),
        rows: &[
            (Ac(1), 0x00_0000_0000, 0x00_3376_AD10),
            (Csr, 0x0003, 0x0003),
            (Ar(3), 0x0200, 0x0204),
            (Ar(4), 0x0400, 0x0404),
            RPT_MEM[0],
            RPT_MEM[1],
            RPT_MEM[2],
            RPT_MEM[3],
            RPT_MEM[4],
            RPT_MEM[5],
            RPT_MEM[6],
            RPT_MEM[7],
        ],
        chosen: &[(SXMD, 1)],
        note: "As p. 5-391's example 1, the count from CSR.",
        ..V374
    },
    Vector {
        page: "5-410",
        mnemonic: "RPTCC",
        ti: "RPTCC #7, AC1 > #0",
        asm: Some("RPTCC #7, AC1 > #0\nMASM *AR1, T0, AC1, AC1"),
        rows: &[
            (Ac(1), 0x00_2359_0340, 0x00_1FC2_7B40),
            (T(0), 0x0340, 0x0340),
            (at_ar(1), 0x2354, 0x2354),
            (Rptc, 0x4106, 0x4100),
        ],
        chosen: &[(Ar(1), P0)],
        errata: &["E374-5-410a", "E374-5-410b"],
        note: "The listing leaves the repeated instruction blank; the table determines it: AC1 falls by 0396 8800h = \
               8 x (2354h x 0340h), so it is MASM *AR1, T0, AC1 (3 bytes, 004008h to 00400Bh as the listing's \
               addresses say), repeated k8 + 1 = 8 times while AC1 > 0 [D]. *AR1 names no address: AR1 = 0300h \
               chosen. TI's RPTC before (4106h) is the value during the repeat; RPTCC loads RPTC itself.",
        ..V374
    },
    Vector {
        page: "5-414",
        mnemonic: "SAT",
        ex: 1,
        ti: "SAT AC0, AC1",
        rows: &[
            (Ac(0), 0xEF_0FF0_8023, 0xEF_0FF0_8023),
            (Ac(1), 0x00_0000_0000, 0xFF_8000_0000),
            (ACOV1, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-414",
        mnemonic: "SAT",
        ex: 2,
        ti: "SATR AC0, AC1",
        rows: &[
            (Ac(0), 0x00_7FFF_8000, 0x00_7FFF_8000),
            (Ac(1), 0x00_0000_0000, 0x00_7FFF_0000),
            (RDM, 0, 0),
            (ACOV1, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-416",
        mnemonic: "SFTCC",
        ex: 1,
        ti: "SFTCC AC0, TC1",
        rows: &[(Ac(0), 0xFF_8765_0055, 0xFF_8765_0055), (TC1, 0, 1)],
        ..V374
    },
    Vector {
        page: "5-416",
        mnemonic: "SFTCC",
        ex: 2,
        ti: "SFTCC AC0, TC2",
        rows: &[(Ac(0), 0x00_1234_0000, 0x00_2468_0000), (TC2, 0, 0)],
        ..V374
    },
    Vector {
        page: "5-418",
        mnemonic: "SFTL",
        ti: "SFTL AC0, T0, AC1",
        rows: &[
            (Ac(0), 0x5F_B000_1234, 0x5F_B000_1234),
            (Ac(1), 0x00_C680_ACF0, 0x00_02C0_0048),
            (T(0), 0xFFFA, 0xFFFA),
            (M40, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-421",
        mnemonic: "SFTL",
        ti: "SFTL AC1, #1",
        rows: &[(Ac(1), 0x8F_E340_5678, 0x00_C680_ACF0), (CARRY, 0, 1), (M40, 0, 0)],
        ..V374
    },
    Vector {
        page: "5-427",
        mnemonic: "SFTS",
        ti: "SFTSC AC2, T1",
        asm: Some("SFTSC AC2, T1, AC2"),
        rows: &[
            (Ac(2), 0x80_AA00_1234, 0xFF_8000_0000),
            (T(1), 0x0005, 0x0005),
            (CARRY, 0, 1),
            (M40, 0, 0),
            (ACOV2, 0, 1),
            (SXMD, 1, 1),
            (SATD, 1, 1),
        ],
        note: "TI omits the optional [, ACy] (= ACx) that the row's template always spells.",
        ..V374
    },
    Vector {
        page: "5-431",
        mnemonic: "SFTS",
        ti: "SFTSC AC0, #-5, AC1",
        rows: &[
            (Ac(0), 0xFF_8765_0055, 0xFF_8765_0055),
            (Ac(1), 0x00_4321_1234, 0xFF_FC3B_2802),
            (CARRY, 0, 1),
            (SXMD, 1, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-436",
        mnemonic: "SFTS",
        ti: "SFTS T2, #1",
        rows: &[(T(2), 0xEF27, 0xDE4E), (SATA, 1, 1)],
        ..V374
    },
    Vector {
        page: "5-441",
        mnemonic: "SQDST",
        ti: "SQDST *AR0, *AR1, AC0, AC1",
        rows: &[
            (Ac(0), 0xFF_ABCD_0000, 0xFF_FFAB_0000),
            (Ac(1), 0x00_0000_0000, 0x00_1BB1_8229),
            (at_ar(0), 0x0055, 0x0055),
            (at_ar(1), 0x00AA, 0x00AA),
            (ACOV0, 0, 0),
            (ACOV1, 0, 0),
            (CARRY, 0, 0),
            (FRCT, 0, 0),
        ],
        chosen: &[(Ar(0), P0), (Ar(1), P1)],
        note: "*AR0 and *AR1 name no address: AR0 = 0300h, AR1 = 0400h chosen.",
        ..V374
    },
    Vector {
        page: "5-476",
        mnemonic: "SUB",
        ti: "SUB uns(*AR1), BORROW, AC0, AC1",
        rows: &[
            (Ac(0), 0x00_EC00_0000, 0x00_EC00_0000),
            (Ac(1), 0x00_0000_0000, 0x00_EBFF_0FFF),
            (Ar(1), 0x0302, 0x0302),
            (Mem(0x0302), 0xF000, 0xF000),
            (CARRY, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-491",
        mnemonic: "SUBC",
        ex: 1,
        ti: "SUBC *AR1, AC0, AC1",
        rows: &[
            (Ac(0), 0x23_4300_0000, 0x23_4300_0000),
            (Ac(1), 0x00_0000_0000, 0x46_8400_0001),
            (Ar(1), 0x0300, 0x0300),
            (Mem(0x0300), 0x0200, 0x0200),
            (SXMD, 0, 0),
            (ACOV1, 0, 1),
            (CARRY, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-492",
        mnemonic: "SUBC",
        ex: 2,
        ti: "repeat (CSR)\nSUBC *AR1, AC1",
        asm: Some("RPT CSR\nSUBC *AR1, AC1, AC1"),
        rows: &[
            (Ac(1), 0x00_0746_0000, 0x00_1A18_0003),
            (Ar(1), 0x0200, 0x0200),
            (Mem(0x0200), 0x0100, 0x0100),
            (Csr, 0x0001, 0x0001),
            (ACOV1, 0, 0),
            (CARRY, 0, 1),
        ],
        errata: &["E374-5-492a", "E374-5-492b"],
        note: "TI omits SUBC's optional [ACx,] (= ACy) that the row's template always spells.",
        ..V374
    },
    Vector {
        page: "5-493",
        mnemonic: "SWAP",
        ti: "SWAP AC0, AC2",
        rows: &[
            (Ac(0), 0x01_E500_0030, 0x00_2800_0200),
            (Ac(2), 0x00_2800_0200, 0x01_E500_0030),
        ],
        ..V374
    },
    Vector {
        page: "5-494",
        mnemonic: "SWAP",
        ti: "SWAP AR0, AR2",
        rows: &[(Ar(0), 0x6500, 0x0300), (Ar(2), 0x0300, 0x6500)],
        ..V374
    },
    Vector {
        page: "5-496",
        mnemonic: "SWAP",
        ti: "SWAP AR4, T0",
        rows: &[(T(0), 0x6500, 0x0300), (Ar(4), 0x0300, 0x6500)],
        ..V374
    },
    Vector {
        page: "5-497",
        mnemonic: "SWAP",
        ti: "SWAP T0, T2",
        rows: &[(T(0), 0x6500, 0x0300), (T(2), 0x0300, 0x6500)],
        ..V374
    },
    Vector {
        page: "5-498",
        mnemonic: "SWAPP",
        ti: "SWAPP AC0, AC2",
        rows: &[
            (Ac(0), 0x01_E500_0030, 0x00_2800_0200),
            (Ac(1), 0x00_FFFF_0000, 0x00_8800_0800),
            (Ac(2), 0x00_2800_0200, 0x01_E500_0030),
            (Ac(3), 0x00_8800_0800, 0x00_FFFF_0000),
        ],
        ..V374
    },
    Vector {
        page: "5-499",
        mnemonic: "SWAPP",
        ti: "SWAPP AR0, AR2",
        rows: &[
            (Ar(0), 0x0200, 0x6788),
            (Ar(1), 0x0300, 0x0200),
            (Ar(2), 0x6788, 0x0200),
            (Ar(3), 0x0200, 0x0300),
        ],
        ..V374
    },
    Vector {
        page: "5-501",
        mnemonic: "SWAPP",
        ti: "SWAPP AR4, T0",
        rows: &[
            (Ar(4), 0x0200, 0x6788),
            (Ar(5), 0x0300, 0x0200),
            (T(0), 0x6788, 0x0200),
            (T(1), 0x0200, 0x0300),
        ],
        ..V374
    },
    Vector {
        page: "5-502",
        mnemonic: "SWAPP",
        ti: "SWAPP T0, T2",
        rows: &[
            (T(0), 0x0200, 0x6788),
            (T(1), 0x0300, 0x0200),
            (T(2), 0x6788, 0x0200),
            (T(3), 0x0200, 0x0300),
        ],
        ..V374
    },
    Vector {
        page: "5-504",
        mnemonic: "SWAP4",
        ti: "SWAP4 AR4, T0",
        rows: &[
            (Ar(4), 0x0200, 0x0030),
            (Ar(5), 0x0300, 0x0200),
            (Ar(6), 0x0240, 0x3400),
            (Ar(7), 0x0400, 0x0FD3),
            (T(0), 0x0030, 0x0200),
            (T(1), 0x0200, 0x0300),
            (T(2), 0x3400, 0x0240),
            (T(3), 0x0FD3, 0x0400),
        ],
        ..V374
    },
    Vector {
        page: "5-509",
        mnemonic: "XCC",
        ex: 1,
        ti: "XCC branch, AR0 != #0\nADD *AR2+, AC0",
        asm: Some("XCC branch, AR0 != #0\nADD *AR2+, AC0, AC0"),
        rows: &[
            (Ar(0), 0x3000, 0x3000),
            (Ar(2), 0x0405, 0x0406),
            (Mem(0x0405), 0xEF00, 0xEF00),
            (Ac(0), 0x00_0000_000C, 0x00_0000_EF0C),
        ],
        chosen: &[(SXMD, 0)],
        note: "TI omits ADD's optional [src,] (= dst) that the row's template always spells; the label of XCC \
               [label, ]cond is the assembler's. SXMD is not listed; 00 0000 EF0Ch needs SXMD = 0 [D]. The run is \
               XCC and the ADD it governs.",
        ..V374
    },
    Vector {
        page: "5-510",
        mnemonic: "XCC",
        ex: 2,
        ti: "XCC AR0 != #0\nADD *AR2+, AC0",
        asm: Some("XCC AR0 != #0\nADD *AR2+, AC0, AC0"),
        rows: &[
            (Ar(0), 0x0000, 0x0000),
            (Ar(2), 0x0405, 0x0405),
            (Mem(0x0405), 0xEF00, 0xEF00),
            (Ac(0), 0x00_0000_000C, 0x00_0000_000C),
        ],
        note: "TI omits ADD's optional [src,] (= dst) that the row's template always spells.",
        ..V374
    },
    Vector {
        page: "5-512",
        mnemonic: "XCC",
        ex: 1,
        ti: "XCCPART branch, AR0 != #0\nADD *AR2+, AC0",
        asm: Some("XCCPART branch, AR0 != #0\nADD *AR2+, AC0, AC0"),
        rows: &[
            (Ar(0), 0x3000, 0x3000),
            (Ar(2), 0x0405, 0x0406),
            (Mem(0x0405), 0xEF00, 0xEF00),
            (Ac(0), 0x00_0000_000C, 0x00_0000_EF0C),
        ],
        chosen: &[(SXMD, 0)],
        note: "As p. 5-509's example 1, with XCCPART.",
        ..V374
    },
    Vector {
        page: "5-513",
        mnemonic: "XCC",
        ex: 2,
        ti: "XCCPART AR0 != #0\nADD *AR2+, AC0",
        asm: Some("XCCPART AR0 != #0\nADD *AR2+, AC0, AC0"),
        rows: &[
            (Ar(0), 0x0000, 0x0000),
            (Ar(2), 0x0405, 0x0406),
            (Mem(0x0405), 0xEF00, 0xEF00),
            (Ac(0), 0x00_0000_000C, 0x00_0000_000C),
        ],
        note: "TI omits ADD's optional [src,] (= dst); XCCPART makes the address phase (AR2's post-increment) \
               happen with the condition false.",
        ..V374
    },
    Vector {
        page: "5-515",
        mnemonic: "XOR",
        ti: "XOR AC0, AC1",
        rows: &[
            (Ac(0), 0x7E_2355_4FC0, 0x7E_2355_4FC0),
            (Ac(1), 0x0F_E340_5678, 0x71_C015_19B8),
        ],
        ..V374
    },
];
