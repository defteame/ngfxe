// SPDX-License-Identifier: MPL-2.0

//! SPRU374G's valued examples, pages 5-4 to 5-249 (AADD to `MOV dbl(Lmem), pair(HI(ACx))`), in page order. Rows are
//! TI's Before/After tables as printed, values in TI's grouping (`0x00_2330_0000` is `00 2330 0000`).

use super::*;

/// Where a `*ARn` or `*CDP` row's word is put when TI gives the pointer no value: page 0, clear of every address the
/// examples name \[S\].
const P0: u64 = 0x0300;
const P1: u64 = 0x0400;
const P2: u64 = 0x0500;

/// The vectors.
pub const V: &[Vector] = &[
    Vector {
        page: "5-4",
        mnemonic: "AADD",
        ex: 1,
        ti: "AADD T0, AR0",
        rows: &[(Xar(0), 0x01_0000, 0x01_8000), (T(0), 0x8000, 0x8000)],
        ..V374
    },
    Vector {
        page: "5-8",
        mnemonic: "ABDST",
        ti: "ABDST *AR0+, *AR1, AC0, AC1",
        rows: &[
            (Ac(0), 0x00_0000_0000, 0x00_4500_0000),
            (Ac(1), 0x00_E800_0000, 0x00_E800_0000),
            (Ar(0), 0x0202, 0x0203),
            (Ar(1), 0x0302, 0x0302),
            (Mem(0x0202), 0x3400, 0x3400),
            (Mem(0x0302), 0xEF00, 0xEF00),
            (ACOV0, 0, 0),
            (ACOV1, 0, 0),
            (CARRY, 0, 0),
            (M40, 1, 1),
            (SXMD, 1, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-10",
        mnemonic: "ABS",
        ex: 1,
        ti: "ABS AC0, AC1",
        rows: &[
            (Ac(1), 0x00_0000_2000, 0x7D_FFFF_EDCC),
            (Ac(0), 0x82_0000_1234, 0x82_0000_1234),
            (M40, 1, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-10",
        mnemonic: "ABS",
        ex: 2,
        ti: "ABS AR1, AC1",
        rows: &[
            (Ac(1), 0x00_0000_2000, 0x00_0000_0000),
            (Ar(1), 0x0000, 0x0000),
            (CARRY, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-10",
        mnemonic: "ABS",
        ex: 3,
        ti: "ABS AR1, AC1",
        rows: &[
            (Ac(1), 0x00_0000_2000, 0x00_0000_7900),
            (Ar(1), 0x8700, 0x8700),
            (M40, 0, 0),
            (SXMD, 1, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-11",
        mnemonic: "ABS",
        ex: 4,
        ti: "ABS AC0, T1",
        rows: &[(T(1), 0x2000, 0x1234), (Ac(0), 0x80_0002_1234, 0x80_0002_1234)],
        ..V374
    },
    Vector {
        page: "5-11",
        mnemonic: "ABS",
        ex: 5,
        ti: "ABS AC0, T1",
        rows: &[(T(1), 0x2000, 0x6DCC), (Ac(0), 0x80_0002_9234, 0x80_0002_9234)],
        ..V374
    },
    Vector {
        page: "5-19",
        mnemonic: "ADD",
        ti: "ADD *AR3+, T0, T1",
        rows: &[
            (Ar(3), 0x0302, 0x0303),
            (Mem(0x0302), 0xEF00, 0xEF00),
            (T(0), 0x3300, 0x3300),
            (T(1), 0x0000, 0x2200),
            (CARRY, 0, 0),
        ],
        errata: &["E374-AUNIT-CARRY"],
        note: "A T-register destination: the A-unit ALU's 16-bit addition, which reports no carry (the erratum).",
        ..V374
    },
    Vector {
        page: "5-25",
        mnemonic: "ADD",
        ti: "ADD *AR1 << T0, AC1, AC0",
        rows: &[
            (Ac(0), 0x00_0000_0000, 0x00_2330_0000),
            (Ac(1), 0x00_2300_0000, 0x00_2300_0000),
            (T(0), 0x000C, 0x000C),
            (Ar(1), 0x0200, 0x0200),
            (Mem(0x0200), 0x0300, 0x0300),
            (SXMD, 0, 0),
            (M40, 0, 0),
            (ACOV0, 0, 0),
            (CARRY, 0, 0),
        ],
        errata: &["E374-5-25"],
        ..V374
    },
    Vector {
        page: "5-42",
        mnemonic: "ADDSUB",
        ti: "ADDSUB T1, *AR1, AC1",
        rows: &[
            (Ac(1), 0x00_2300_0000, 0x00_2300_A300),
            (T(1), 0x4000, 0x4000),
            (Ar(1), 0x0201, 0x0201),
            (Mem(0x0201), 0xE300, 0xE300),
            (SXMD, 1, 1),
            (M40, 1, 1),
            (ACOV0, 0, 0),
            (CARRY, 0, 1),
        ],
        note: "TI lists ACOV0, which the instruction does not touch; the destination's flag, ACOV1, stays 0 too (both \
               halves in range: 2300h and A300h).",
        ..V374
    },
    Vector {
        page: "5-46",
        mnemonic: "ADDSUBCC",
        ex: 2,
        ti: "ADDSUBCC *AR1, AC0, TC2, AC1",
        rows: &[
            (Ac(0), 0x00_EC00_0000, 0x00_EC00_0000),
            (Ac(1), 0x00_0000_0000, 0x01_1F00_0000),
            (Ar(1), 0x0200, 0x0200),
            (Mem(0x0200), 0x3300, 0x3300),
            (TC2, 1, 1),
            (SXMD, 0, 0),
            (M40, 0, 0),
            (ACOV1, 0, 1),
            (CARRY, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-51",
        mnemonic: "ADDSUB2CC",
        ti: "ADDSUB2CC *AR2, AC0, T1, TC1, TC2, AC2",
        rows: &[
            (Ac(0), 0x00_EC00_0000, 0x00_EC00_0000),
            (Ac(2), 0x00_0000_0000, 0x00_EC00_CC00),
            (Ar(2), 0x0201, 0x0201),
            (Mem(0x0201), 0x3300, 0x3300),
            (T(1), 0x0002, 0x0002),
            (TC1, 1, 1),
            (TC2, 0, 0),
            (M40, 0, 0),
            (ACOV2, 0, 1),
            (CARRY, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-62",
        mnemonic: "AMAR::MAC",
        ti: "AMAR *AR2+\n:: MAC uns(*AR1), uns(*CDP), AC0 >> #16",
        rows: &[
            (Ac(0), 0x00_6900_0000, 0x00_95C0_9200),
            (Ac(1), 0x00_0023_0000, 0x00_0023_0000),
            (at_ar(1), 0xEF00, 0xEF00),
            (Ar(2), 0x0201, 0x0202),
            (AT_CDP, 0xA067, 0xA067),
            (ACOV0, 0, 1),
            (ACOV1, 0, 0),
            (CARRY, 0, 0),
            (M40, 0, 0),
            (FRCT, 0, 0),
            (SATD, 0, 0),
        ],
        chosen: &[(Ar(1), P0), (Cdp, P1)],
        note: "*AR1 and *CDP name no address: AR1 = 0300h, CDP = 0400h chosen. The product of two uns() operands is \
               non-negative (EF00h x A067h = 95C0 2900h, a 17-bit x 17-bit product), which the example's AC0 and its \
               overflow show.",
        ..V374
    },
    Vector {
        page: "5-73",
        mnemonic: "AND",
        ti: "AND AC0, AC1",
        rows: &[
            (Ac(0), 0x7E_2355_4FC0, 0x7E_2355_4FC0),
            (Ac(1), 0x0F_E340_5678, 0x0E_2340_4640),
        ],
        ..V374
    },
    Vector {
        page: "5-80",
        mnemonic: "AND",
        ti: "AND #0FC0, *AR1",
        asm: Some("AND #0FC0h, *AR1"),
        rows: &[(at_ar(1), 0x5678, 0x0640)],
        chosen: &[(Ar(1), P0)],
        errata: &["E374-5-80"],
        note: "*AR1 names no address: AR1 = 0300h chosen.",
        ..V374
    },
    Vector {
        page: "5-83",
        mnemonic: "ASUB",
        ex: 1,
        ti: "ASUB T0, AR0",
        rows: &[(Xar(0), 0x01_8000, 0x01_0000), (T(0), 0x8000, 0x8000)],
        ..V374
    },
    Vector {
        page: "5-86",
        mnemonic: "B",
        ti: "B AC0",
        rows: &[(Ac(0), 0x00_0000_403D, 0x00_0000_403D), (Pc, 0x001F0A, 0x00403D)],
        ..V374
    },
    Vector {
        page: "5-87",
        mnemonic: "B",
        ti: "B branch",
        labels: &[("branch", 0x006047)],
        rows: &[(Pc, 0x004042, 0x006047), (Ac(0), 0x00_0000_0001, 0x00_0000_0001)],
        errata: &["E374-5-87a", "E374-5-87b"],
        note: "The page documents B L7 and B L16; 006047h is out of L7's reach, so the form is B L16.",
        ..V374
    },
    Vector {
        page: "5-88",
        mnemonic: "B",
        ti: "B branch",
        form: Some(135), // B P24
        labels: &[("branch", 0x006047)],
        rows: &[(Pc, 0x004042, 0x006047), (Ac(0), 0x00_0000_0001, 0x00_0000_0001)],
        errata: &["E374-5-88a", "E374-5-88b"],
        note: "The page documents B P24.",
        ..V374
    },
    Vector {
        page: "5-89",
        mnemonic: "BAND",
        ti: "BAND *AR0, #0060h, TC1",
        rows: &[(at_ar(0), 0x0040, 0x0040), (TC1, 0, 1)],
        chosen: &[(Ar(0), P0)],
        note: "*AR0 names no address: AR0 = 0300h chosen.",
        ..V374
    },
    Vector {
        page: "5-91",
        mnemonic: "BCC",
        ti: "BCC branch, AC0 != #0",
        labels: &[("branch", 0x00405A)],
        rows: &[(Ac(0), 0x00_0000_3000, 0x00_0000_3000), (Pc, 0x004055, 0x00405A)],
        note: "The page documents BCC l4: 2 bytes, the next instruction at 004057h as the listing says.",
        ..V374
    },
    Vector {
        page: "5-92",
        mnemonic: "BCC",
        ti: "BCC branch, AC0 != #0",
        labels: &[("branch", 0x00305A)],
        rows: &[(Ac(0), 0x00_0000_3000, 0x00_0000_3000), (Pc, 0x004055, 0x00305A)],
        errata: &["E374-5-92"],
        note: "The page documents BCC L8 and BCC L16; 00305Ah is out of L8's reach, so the form is BCC L16.",
        ..V374
    },
    Vector {
        page: "5-93",
        mnemonic: "BCC",
        ti: "BCC branch, AC0 != #0",
        labels: &[("branch", 0x00F05A)],
        rows: &[(Ac(0), 0x00_0000_3000, 0x00_0000_3000), (Pc, 0x004055, 0x00F05A)],
        errata: &["E374-5-93"],
        note: "The page documents BCC P24; 00F05Ah is out of L16's reach from 004055h, so the form is BCC P24.",
        ..V374
    },
    Vector {
        page: "5-95",
        mnemonic: "BCC",
        ex: 1,
        ti: "BCC branch, *AR1(#6) != #0",
        labels: &[("branch", 0x00400C)],
        rows: &[(Ar(1), 0x0005, 0x0005), (Pc, 0x004004, 0x00400C)],
        note: "BCC L16, ARn_mod != #0 with *AR1(#6): 6 bytes (the offset's 2-byte extension), the next instruction at \
               00400Ah as the listing says; AR1 is not modified.",
        ..V374
    },
    Vector {
        page: "5-96",
        mnemonic: "BCC",
        ex: 2,
        ti: "BCC branch, *AR3- != #0",
        labels: &[("branch", 0x004015)],
        rows: &[(Ar(3), 0x0000, 0xFFFF), (Pc, 0x00400F, 0x004013)],
        ..V374
    },
    Vector {
        page: "5-98",
        mnemonic: "BCC",
        ex: 1,
        ti: "BCC branch, AC0 >= #12",
        labels: &[("branch", 0x004078)],
        rows: &[(Ac(0), 0x00_0000_3000, 0x00_0000_3000), (Pc, 0x004071, 0x004078)],
        ..V374
    },
    Vector {
        page: "5-99",
        mnemonic: "BCC",
        ex: 2,
        ti: "BCC branch, T1 != #1",
        labels: &[("branch", 0x004080)],
        rows: &[(T(1), 0x0000, 0x0000), (Pc, 0x004079, 0x004080)],
        errata: &["E374-5-99"],
        ..V374
    },
    Vector {
        page: "5-103",
        mnemonic: "BCLR",
        ex: 1,
        ti: "BCLR AR2LC, ST2_55",
        rows: &[(St(2), 0x0006, 0x0002)],
        ..V374
    },
    Vector {
        page: "5-103",
        mnemonic: "BCLR",
        ex: 2,
        ti: "BCLR AR2LC",
        rows: &[(St(2), 0x0006, 0x0002)],
        note: "BCLR f-name is the page's syntax [5].",
        ..V374
    },
    Vector {
        page: "5-105",
        mnemonic: "BCNT",
        ti: "BCNT AC1, AC2, TC1, T1",
        rows: &[
            (Ac(1), 0x7E_2355_4FC0, 0x7E_2355_4FC0),
            (Ac(2), 0x0F_E340_5678, 0x0F_E340_5678),
            (T(1), 0x0000, 0x000B),
            (TC1, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-106",
        mnemonic: "BFXPA",
        ti: "BFXPA #8024h, AC0, T2",
        rows: &[(Ac(0), 0x00_2300_2B65, 0x00_2300_2B65), (T(2), 0x0000, 0x8004)],
        ..V374
    },
    Vector {
        page: "5-107",
        mnemonic: "BFXTR",
        ti: "BFXTR #8024h, AC0, T2",
        rows: &[(Ac(0), 0x00_2300_55AA, 0x00_2300_55AA), (T(2), 0x0000, 0x0002)],
        ..V374
    },
    Vector {
        page: "5-108",
        mnemonic: "BNOT",
        ti: "BNOT AR1, T0",
        asm: Some("BNOT *AR1, T0"),
        rows: &[(T(0), 0xE000, 0xF000), (Ar(1), 0x000C, 0x000C)],
        errata: &["E374-BADDR"],
        ..V374
    },
    Vector {
        page: "5-113",
        mnemonic: "BSET",
        ex: 1,
        ti: "BSET CARRY, ST0_55",
        rows: &[(St(0), 0x0000, 0x0800)],
        ..V374
    },
    Vector {
        page: "5-113",
        mnemonic: "BSET",
        ex: 2,
        ti: "BSET CARRY",
        rows: &[(St(0), 0x0000, 0x0800)],
        note: "BSET f-name is the page's syntax [5].",
        ..V374
    },
    Vector {
        page: "5-116",
        mnemonic: "BTST",
        ti: "BTST @#12, T0, TC1",
        rows: &[(T(0), 0xFE00, 0xFE00), (TC1, 0, 1)],
        note: "@#12 is @12, the register-bit direct operand (SPRU374G §1.4.2 rule 2: a dma needs no leading #).",
        ..V374
    },
    Vector {
        page: "5-118",
        mnemonic: "BTST",
        ti: "BTST AC0, *AR0, TC1",
        rows: &[
            (Ac(0), 0x00_0000_0008, 0x00_0000_0008),
            (at_ar(0), 0x00C0, 0x00C0),
            (TC1, 0, 0),
        ],
        chosen: &[(Ar(0), P0)],
        note: "*AR0 names no address: AR0 = 0300h chosen.",
        ..V374
    },
    Vector {
        page: "5-121",
        mnemonic: "BTSTNOT",
        ti: "BTSTNOT #12, *AR0, TC1",
        rows: &[(at_ar(0), 0x0040, 0x1040), (TC1, 0, 0)],
        chosen: &[(Ar(0), P0)],
        note: "*AR0 names no address: AR0 = 0300h chosen.",
        ..V374
    },
    Vector {
        page: "5-123",
        mnemonic: "BTSTP",
        ti: "BTSTP AR1(T0), AC0",
        asm: Some("BTSTP *AR1(T0), AC0"),
        rows: &[
            (Ac(0), 0xE0_1234_0000, 0xE0_1234_0000),
            (Ar(1), 0x0026, 0x0026),
            (T(0), 0x0001, 0x0001),
            (TC1, 0, 1),
            (TC2, 0, 0),
        ],
        errata: &["E374-BADDR"],
        note: "The bit address AR1 + T0 = 39: bit 39 into TC1 and 0 into TC2 (p. 5-122).",
        ..V374
    },
    Vector {
        page: "5-136",
        mnemonic: "CMP",
        ex: 1,
        ti: "CMP *AR1+ == #400h, TC1",
        rows: &[(Ar(1), 0x0285, 0x0286), (Mem(0x0285), 0x0400, 0x0400), (TC1, 0, 1)],
        ..V374
    },
    Vector {
        page: "5-136",
        mnemonic: "CMP",
        ex: 2,
        ti: "CMP *AR1 == #400h, TC2",
        rows: &[(Ar(1), 0x0285, 0x0285), (Mem(0x0285), 0x0000, 0x0000), (TC2, 0, 0)],
        ..V374
    },
    Vector {
        page: "5-138",
        mnemonic: "CMP",
        ex: 1,
        ti: "CMP AC1 == T1, TC1",
        rows: &[
            (Ac(1), 0x00_0028_0400, 0x00_0028_0400),
            (T(1), 0x0400, 0x0400),
            (TC1, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-138",
        mnemonic: "CMP",
        ex: 2,
        ti: "CMP T1 >= AC1, TC1",
        rows: &[
            (T(1), 0x0500, 0x0500),
            (Ac(1), 0x80_0000_0400, 0x80_0000_0400),
            (TC1, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-141",
        mnemonic: "CMPAND",
        ti: "CMPAND AC1 == AC2, TC1, TC2",
        rows: &[
            (Ac(1), 0x80_0028_0400, 0x80_0028_0400),
            (Ac(2), 0x00_0028_0400, 0x00_0028_0400),
            (M40, 0, 0),
            (TC1, 1, 1),
            (TC2, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-143",
        mnemonic: "CMPAND",
        ti: "CMPAND AC1 == AC2, !TC1, TC2",
        rows: &[
            (Ac(1), 0x80_0028_0400, 0x80_0028_0400),
            (Ac(2), 0x00_0028_0400, 0x00_0028_0400),
            (M40, 0, 0),
            (TC1, 1, 1),
            (TC2, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-146",
        mnemonic: "CMPOR",
        ti: "CMPORU AC1 != AR1, TC1, TC2",
        rows: &[
            (Ac(1), 0x00_8028_0400, 0x00_8028_0400),
            (Ar(1), 0x0400, 0x0400),
            (TC1, 1, 1),
            (TC2, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-148",
        mnemonic: "CMPOR",
        ti: "CMPORU AC1 != AR1, !TC1, TC2",
        rows: &[
            (Ac(1), 0x00_8028_0400, 0x00_8028_0400),
            (Ar(1), 0x0400, 0x0400),
            (TC1, 1, 1),
            (TC2, 1, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-150",
        mnemonic: "DELAY",
        ti: "DELAY *AR1+",
        rows: &[
            (Ar(1), 0x0200, 0x0201),
            (Mem(0x0200), 0x3400, 0x3400),
            (Mem(0x0201), 0x0D80, 0x3400),
            (Mem(0x0202), 0x2030, 0x2030),
        ],
        ..V374
    },
    Vector {
        page: "5-151",
        mnemonic: "EXP",
        ti: "EXP AC0, T1",
        rows: &[(Ac(0), 0xFF_FFFF_FFCB, 0xFF_FFFF_FFCB), (T(1), 0x0000, 0x0019)],
        ..V374
    },
    Vector {
        page: "5-153",
        mnemonic: "FIRSADD",
        ti: "FIRSADD *AR0, *AR1, *CDP, AC0, AC1",
        rows: &[
            (Ac(0), 0x00_6900_0000, 0x01_2300_0000),
            (Ac(1), 0x00_0023_0000, 0xFF_D8ED_3F00),
            (at_ar(0), 0x3400, 0x3400),
            (at_ar(1), 0xEF00, 0xEF00),
            (AT_CDP, 0xA067, 0xA067),
            (ACOV0, 0, 1),
            (ACOV1, 0, 0),
            (CARRY, 0, 1),
            (FRCT, 0, 0),
            (SXMD, 0, 0),
        ],
        chosen: &[(Ar(0), P0), (Ar(1), P1), (Cdp, P2)],
        errata: &["E374-5-153"],
        note: "*AR0, *AR1 and *CDP name no address: AR0 = 0300h, AR1 = 0400h, CDP = 0500h chosen. M40 and SATD are \
               not listed: 0, the baseline.",
        ..V374
    },
    Vector {
        page: "5-155",
        mnemonic: "FIRSSUB",
        ti: "FIRSSUB *AR0, *AR1, *CDP, AC0, AC1",
        rows: &[
            (Ac(0), 0x00_6900_0000, 0xFF_4500_0000),
            (Ac(1), 0x00_0023_0000, 0xFF_D8ED_3F00),
            (at_ar(0), 0x3400, 0x3400),
            (at_ar(1), 0xEF00, 0xEF00),
            (AT_CDP, 0xA067, 0xA067),
            (ACOV0, 0, 1),
            (ACOV1, 0, 0),
            (CARRY, 0, 0),
            (FRCT, 0, 0),
            (SXMD, 0, 0),
        ],
        chosen: &[(Ar(0), P0), (Ar(1), P1), (Cdp, P2)],
        errata: &["E374-5-155"],
        note: "*AR0, *AR1 and *CDP name no address: AR0 = 0300h, AR1 = 0400h, CDP = 0500h chosen. M40 and SATD are \
               not listed: 0, the baseline.",
        ..V374
    },
    Vector {
        page: "5-160",
        mnemonic: "LMS",
        ti: "LMS *AR0, *AR1, AC0, AC1",
        fields: &[(b'r', 1)],
        rows: &[
            (Ac(0), 0x00_1111_2222, 0x00_2111_0000),
            (Ac(1), 0x00_1000_0000, 0x00_1200_0000),
            (at_ar(0), 0x1000, 0x1000),
            (at_ar(1), 0x2000, 0x2000),
            (ACOV0, 0, 0),
            (ACOV1, 0, 0),
            (CARRY, 0, 0),
            (FRCT, 0, 0),
        ],
        chosen: &[(Ar(0), P0), (Ar(1), P1)],
        note: "*AR0 and *AR1 name no address: AR0 = 0300h, AR1 = 0400h chosen. LMS always rounds (the operation is \
               round(ACx + (Xmem << #16))) but its row carries the rounding bit %, which its syntax cannot spell: the \
               vector encodes % = 1, rounding enabled (SPRU374G Table 6-2) [S].",
        ..V374
    },
    Vector {
        page: "5-169",
        mnemonic: "MAC",
        ti: "MACMR *AR1, *CDP, AC2",
        rows: &[
            (Ac(2), 0x00_EC00_0000, 0x00_EC00_0000),
            (Ar(1), 0x0302, 0x0302),
            (Cdp, 0x0202, 0x0202),
            (Mem(0x0302), 0xFE00, 0xFE00),
            (Mem(0x0202), 0x0040, 0x0040),
            (ACOV2, 0, 1),
        ],
        errata: &["E374-5-169"],
        note: "Smem and Cmem are sign extended to 17 bits whatever SXMD (p. 5-168): FE00h x 0040h = -8000h, and \
               EC00 0000h - 8000h rounds back to EC00 0000h; bits 39-31 unequal: an overflow (M40 = 0, the baseline), \
               not saturated (SATD = 0).",
        ..V374
    },
    Vector {
        page: "5-174",
        mnemonic: "MAC",
        ti: "MACMR uns(*AR2+), uns(*AR3+), AC3",
        asm: Some("MACMR uns(*AR2+), uns(*AR3+), AC3, AC3"),
        rows: &[
            (Ac(3), 0x00_2300_EC00, 0x00_9221_0000),
            (Ar(2), 0x0302, 0x0303),
            (Ar(3), 0x0202, 0x0203),
            (ACOV3, 0, 1),
            (Mem(0x0302), 0xFE00, 0xFE00),
            (Mem(0x0202), 0x7000, 0x7000),
            (M40, 0, 0),
            (SATD, 0, 0),
            (FRCT, 0, 0),
        ],
        note: "TI omits the optional [ACx,] (= ACy) that the row's template always spells.",
        ..V374
    },
    Vector {
        page: "5-194",
        mnemonic: "MANT::NEXP",
        ex: 1,
        ti: "MANT AC0, AC1\n:: NEXP AC0, T1",
        rows: &[
            (Ac(0), 0x21_0A0A_0A0A, 0x21_0A0A_0A0A),
            (Ac(1), 0xFF_FFFF_F001, 0x00_4214_1414),
            (T(1), 0x0000, 0x0007),
        ],
        ..V374
    },
    Vector {
        page: "5-194",
        mnemonic: "MANT::NEXP",
        ex: 2,
        ti: "MANT AC0, AC1\n:: NEXP AC0, T1",
        rows: &[
            (Ac(0), 0x00_E804_0000, 0x00_E804_0000),
            (Ac(1), 0xFF_FFFF_F001, 0x00_7402_0000),
            (T(1), 0x0000, 0x0001),
        ],
        ..V374
    },
    Vector {
        page: "5-197",
        mnemonic: "MAS",
        ti: "MASR T1, AC0, AC1",
        rows: &[
            (Ac(0), 0x00_EC00_0000, 0x00_EC00_0000),
            (Ac(1), 0x00_3400_0000, 0x00_1680_0000),
            (T(1), 0x2000, 0x2000),
            (M40, 0, 0),
            (ACOV1, 0, 0),
            (FRCT, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-199",
        mnemonic: "MAS",
        ti: "MASMR *AR1, *CDP, AC2",
        rows: &[
            (Ac(2), 0x00_EC00_0000, 0x00_EC01_0000),
            (Ar(1), 0x0302, 0x0302),
            (Cdp, 0x0202, 0x0202),
            (Mem(0x0302), 0xFE00, 0xFE00),
            (Mem(0x0202), 0x0040, 0x0040),
            (ACOV2, 0, 1),
            (SATD, 0, 0),
            (RDM, 0, 0),
            (FRCT, 0, 0),
        ],
        errata: &["E374-5-199"],
        ..V374
    },
    Vector {
        page: "5-203",
        mnemonic: "MAS",
        ti: "MASM uns(*AR2+), uns(*AR3+), AC3",
        asm: Some("MASM uns(*AR2+), uns(*AR3+), AC3, AC3"),
        rows: &[
            (Ac(3), 0x00_2300_EC00, 0xFF_B3E0_EC00),
            (Ar(2), 0x0302, 0x0303),
            (Ar(3), 0x0202, 0x0203),
            (ACOV3, 0, 0),
            (Mem(0x0302), 0xFE00, 0xFE00),
            (Mem(0x0202), 0x7000, 0x7000),
            (FRCT, 0, 0),
        ],
        note: "TI omits the optional [ACx,] (= ACy) that the row's template always spells.",
        ..V374
    },
    Vector {
        page: "5-206",
        mnemonic: "MAS::MAC",
        ti: "MASR40 uns(*AR0), uns(*CDP), AC0\n:: MACR40 uns(*AR1), uns(*CDP), AC1",
        rows: &[
            (Ac(0), 0x00_6900_0000, 0x00_486B_0000),
            (Ac(1), 0x00_0023_0000, 0x00_95E3_0000),
            (at_ar(0), 0x3400, 0x3400),
            (at_ar(1), 0xEF00, 0xEF00),
            (AT_CDP, 0xA067, 0xA067),
            (ACOV0, 0, 0),
            (ACOV1, 0, 0),
            (CARRY, 0, 0),
            (FRCT, 0, 0),
        ],
        chosen: &[(Ar(0), P0), (Ar(1), P1), (Cdp, P2)],
        note: "*AR0, *AR1 and *CDP name no address: AR0 = 0300h, AR1 = 0400h, CDP = 0500h chosen.",
        ..V374
    },
    Vector {
        page: "5-221",
        mnemonic: "MAX",
        ex: 1,
        ti: "MAX AC2, AC1",
        rows: &[
            (Ac(2), 0x00_0000_0000, 0x00_0000_0000),
            (Ac(1), 0x00_8500_0000, 0x00_0000_0000),
            (SXMD, 1, 1),
            (M40, 0, 0),
            (CARRY, 0, 0),
        ],
        errata: &["E374-5-221"],
        ..V374
    },
    Vector {
        page: "5-221",
        mnemonic: "MAX",
        ex: 2,
        ti: "MAX AR1, AC1",
        rows: &[
            (Ar(1), 0x8020, 0x8020),
            (Ac(1), 0x00_0000_0040, 0x00_0000_0040),
            (CARRY, 0, 1),
        ],
        chosen: &[(SXMD, 1)],
        note: "SXMD is not listed; the example's values hold with SXMD = 1 only (8020h sign extended is less than \
               40h) [D].",
        ..V374
    },
    Vector {
        page: "5-221",
        mnemonic: "MAX",
        ex: 3,
        ti: "MAX AC1, T1",
        rows: &[
            (Ac(1), 0x00_0000_8020, 0x00_0000_8020),
            (T(1), 0x8010, 0x8020),
            (CARRY, 0, 0),
        ],
        note: "A T-register destination: the A-unit's 16-bit comparison, which leaves CARRY (SPRU371F §2.10.1.2 ties \
               MAX's CARRY to an accumulator destination); TI's 'cleared to 0' is the same value.",
        ..V374
    },
    Vector {
        page: "5-225",
        mnemonic: "MAXDIFF",
        ti: "MAXDIFF AC0, AC1, AC2, AC1",
        rows: &[
            (Ac(0), 0x10_2400_2222, 0x10_2400_2222),
            (Ac(1), 0x90_0000_0000, 0xFF_8000_DDDE),
            (Ac(2), 0x00_0000_0000, 0x10_2400_2222),
            (SATD, 1, 1),
            (Trn(0), 0x1000, 0x0800),
            (Trn(1), 0x0100, 0x0080),
            (ACOV1, 0, 1),
            (CARRY, 1, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-227",
        mnemonic: "MAXDIFF",
        ti: "DMAXDIFF AC0, AC1, AC2, AC3, TRN1",
        rows: &[
            (Ac(0), 0x10_2400_2222, 0x10_2400_2222),
            (Ac(1), 0x00_8000_DDDE, 0x00_8000_DDDE),
            (Ac(2), 0x00_0000_0000, 0x10_2400_2222),
            (Ac(3), 0x00_0000_0000, 0xF0_5C00_BBBC),
            (M40, 1, 1),
            (SATD, 1, 1),
            (Trn(1), 0x0080, 0x0040),
            (ACOV3, 0, 0),
            (CARRY, 0, 0),
        ],
        ..V374
    },
    Vector {
        page: "5-230",
        mnemonic: "MIN",
        ti: "MIN AC1, T1",
        rows: &[
            (Ac(1), 0x00_8000_0000, 0x00_8000_0000),
            (T(1), 0x8020, 0x8020),
            (CARRY, 0, 0),
        ],
        errata: &["E374-AUNIT-CARRY"],
        ..V374
    },
    Vector {
        page: "5-234",
        mnemonic: "MINDIFF",
        ti: "MINDIFF AC0, AC1, AC2, AC1",
        rows: &[
            (Ac(0), 0x10_2400_2222, 0x10_2400_2222),
            (Ac(1), 0x00_8000_DDDE, 0xFF_8000_BBBC),
            (Ac(2), 0x10_2400_2222, 0x00_8000_DDDE),
            (SATD, 1, 1),
            (Trn(0), 0x0800, 0x8400),
            (Trn(1), 0x0040, 0x8020),
            (ACOV1, 0, 1),
            (CARRY, 0, 1),
        ],
        ..V374
    },
    Vector {
        page: "5-243",
        mnemonic: "MOV",
        ti: "MOV *AR3+ << #16, AC1",
        rows: &[
            (Ac(1), 0x00_0200_FC00, 0x00_3400_0000),
            (Ar(3), 0x0200, 0x0201),
            (Mem(0x0200), 0x3400, 0x3400),
        ],
        ..V374
    },
    Vector {
        page: "5-249",
        mnemonic: "MOV",
        ti: "MOV dbl(*AR3+), pair(HI(AC2))",
        rows: &[
            (Ac(2), 0x00_0200_FC00, 0x00_3400_0000),
            (Ac(3), 0x00_0000_0000, 0x00_0FD3_0000),
            (Ar(3), 0x0200, 0x0202),
            (Mem(0x0200), 0x3400, 0x3400),
            (Mem(0x0201), 0x0FD3, 0x0FD3),
        ],
        errata: &["E374-5-249"],
        ..V374
    },
];
