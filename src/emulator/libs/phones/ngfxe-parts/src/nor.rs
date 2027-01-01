// SPDX-License-Identifier: MPL-2.0

//! NOR flash dies (L6): identity, sector map and timing.
//!
//! No die's JEDEC triple is proven: no datasheet is public and no id has been read. Each build's accept table is
//! measured: the triple must match one of its rows exactly (no row carries the `ext = FFFF` wildcard), which leaves a
//! few candidates per die.

use ngfxe_desc::{Ev, Fact, JedecId, MemPackage, NorDie, NorGeometry, NorRegion, NorTiming};

/// The 128 Mbit ×16 top-boot sector map: 255 × 64 KiB main sectors, then 8 × 8 KiB parameter sectors at the top;
/// sixteen read-while-write banks of 8 Mbit. Shared by every die below.
///
/// The top 6 MiB are measured on the firmware's PMM page table, whose page is the erase sector (04.08 flash
/// `0x016CE4BC`; the size-class tables at `0x016CEDBC`/`0x016CEE8C` agree). The same table serves all three HWIDs of
/// one product, and the v2.2 build 03.10's puts its 8 KiB pages at the same top 64 KiB. The bottom is modelled uniform;
/// whether it has parameter sectors is unknown. The size is the service manual's and every 128 Mbit `.fia` row's; the
/// bank size is Samsung's K8S2815E's, the fitted dies' architecture.
pub static GEOM_128M_TOP_BOOT: NorGeometry = NorGeometry {
    title: "128 Mbit x16 boot-block NOR (top parameter block)",
    regions: Fact::d(
        &[
            NorRegion {
                first_off: 0x00_0000,
                sector_bytes: 0x1_0000,
                count: 255,
            },
            NorRegion {
                first_off: 0xFF_0000,
                sector_bytes: 0x2000,
                count: 8,
            },
        ],
        "survey:boards (0xA00000..0xFFFFFF measured on the PMM page table 0x016CE4BC, survey:boards; \
         the rest modelled uniform)",
    ),
    total_bytes: Fact::c(
        0x0100_0000,
        "survey:boards (\"Size of the flash is 128Mbit (8192 x 16bit)\": the service manual p.36; every \
         128 Mbit .fia row)",
    ),
    bank_bytes: Fact::d(
        0x0010_0000,
        "survey:boards (K8S2815E: \"16 Banks (8Mb Partition)\"; read-while-write [C])",
    ),
};

/// Program and erase times: the typical column of Samsung's K8S2815E datasheet, the fitted dies' 128 Mbit 1.8 V
/// muxed-burst multi-bank architecture (their own figures are not public). Shared by every die below. Zero is not
/// neutral: the firmware waits for the die, and an always-ready die spins the erase-start routine forever.
pub static TIMING_1V8_BURST_128M: NorTiming = NorTiming {
    program_ns: Fact::d(11_500, "survey:boards (K8S2815E Rev 1.2 §11.0, typ; max 210 us)"),
    erase_us: Fact::d(700_000, "survey:boards (32 Kword block, typ; max 14 s)"),
    erase_small_us: Fact::d(200_000, "survey:boards (4 Kword block, typ; max 4 s)"),
    suspend_ns: Fact::d(
        20_000,
        "survey:boards (K8S2815E Rev 1.2 §5.22: a maximum of 20 us to suspend)",
    ),
};

const EARLY_UPP_NOR: &str = "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up";

/// The early UPP board's 64 Mbit NOR. The provisional erase map follows the reference model's 64 KiB command units.
/// The physical parameter sectors and write timing have not been measured.
pub static NOR_4341207: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_207, EARLY_UPP_NOR),
    desc: Fact::c("FLASH NMP DCT4 64MBIT", EARLY_UPP_NOR),
    vendor_die: Fact::Unknown("the 64 Mbit part's vendor marking has not been read"),
    nor: Some(&NorDie {
        title: "64 Mbit x16 burst NOR (4341207)",
        jedec: Fact::s(
            JedecId {
                mfr: 0x0001,
                dev: 0x227E,
                ext: 0x0010,
            },
            EARLY_UPP_NOR,
        ),
        geometry: &NorGeometry {
            title: "64 Mbit x16 burst NOR",
            regions: Fact::s(
                &[NorRegion {
                    first_off: 0,
                    sector_bytes: 0x1_0000,
                    count: 128,
                }],
                EARLY_UPP_NOR,
            ),
            total_bytes: Fact::c(0x0080_0000, EARLY_UPP_NOR),
            bank_bytes: Fact::s(0x0010_0000, EARLY_UPP_NOR),
        },
        timing: &NorTiming {
            program_ns: Fact::s(11_500, EARLY_UPP_NOR),
            erase_us: Fact::s(700_000, EARLY_UPP_NOR),
            erase_small_us: Fact::s(200_000, EARLY_UPP_NOR),
            suspend_ns: Fact::s(20_000, EARLY_UPP_NOR),
        },
    }),
    ram: None,
};

/// The NOR die of the K5U28818TM combo (the "M-die").
///
/// Its triple is 00EC/22F0/00E4 \[S\]. Every build of its product accepts 00EC/22F0/00E4, 00EC/22F8/7011 and
/// 00EC/22F8/701D (all Samsung, all 128 Mbit). 04.08 carries seven 22F0 rows and 05.15 keeps only this one while still
/// serving the M-die boards, so if the M-die answers 22F0 it answers 00E4 \[D\].
pub static NOR_K5U28818TM: NorDie = NorDie {
    title: "128 Mbit 1.8 V muxed-burst NOR die (K5U28818TM combo)",
    jedec: Fact::s(
        JedecId {
            mfr: 0x00EC,
            dev: 0x22F0,
            ext: 0x00E4,
        },
        "survey:boards (the accept tables; no datasheet, no id read)",
    ),
    geometry: &GEOM_128M_TOP_BOOT,
    timing: &TIMING_1V8_BURST_128M,
};

/// The NOR die of the K5N28168TA combo (the "A-die").
///
/// Its triple is 00EC/22F8/701D \[S\]. The 22F8 pair {701D, 7011} is in 04.07, six months before the A-die's bulletin;
/// 05.15 adds {701E, 702C, 7021}. Both sets stay candidates. The bulletin's silence on software favours the first:
/// with an id from the second, 04.07/04.08 would assert on an A-die board. `--flash-id` presents any row.
pub static NOR_K5N28168TA: NorDie = NorDie {
    title: "128 Mbit 1.8 V muxed-burst NOR die (K5N28168TA combo)",
    jedec: Fact::Candidates {
        values: &[
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x701D,
                },
                Ev::s("survey:boards (chosen)"),
            ),
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x7011,
                },
                Ev::s("survey:boards (the 04.07 pair)"),
            ),
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x701E,
                },
                Ev::s("survey:boards (the 05.15 set: 04.07/04.08 would assert)"),
            ),
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x702C,
                },
                Ev::s("survey:boards (the 05.15 set: 04.07/04.08 would assert)"),
            ),
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x7021,
                },
                Ev::s("survey:boards (the 05.15 set: 04.07/04.08 would assert)"),
            ),
        ],
        chosen: 0,
    },
    geometry: &GEOM_128M_TOP_BOOT,
    timing: &TIMING_1V8_BURST_128M,
};

/// The NOR die of combo 4341445, vendor not recorded. Its triple is 00EC/22F0/00E4 \[S\], a 128 Mbit row of the 03.10
/// build's accept table (`0x015E3CE8`, 45 rows); which die the combo carries is not established. The geometry and
/// timing are the 128 Mbit ones: the combo is a 128 Mbit ×16 NOR, and its build's PMM page table matches this map.
pub static NOR_COMBO_4341445: NorDie = NorDie {
    title: "128 Mbit NOR die (combo 4341445; vendor not recorded)",
    jedec: Fact::s(
        JedecId {
            mfr: 0x00EC,
            dev: 0x22F0,
            ext: 0x00E4,
        },
        "survey:boards (a row of 03.10's accept table 0x015E3CE8)",
    ),
    geometry: &GEOM_128M_TOP_BOOT,
    timing: &TIMING_1V8_BURST_128M,
};

/// The 64 Mbit ×16 top-boot sector map: 127 × 64 KiB main sectors, then 8 × 8 KiB parameter sectors at the top.
///
/// The top 1.5 MiB are measured on its product's permanent-memory page table, whose page is the erase sector: 64 KiB
/// pages from offset `0x680000`, 8 KiB pages in the top 64 KiB (the 05.02 and 06.31 builds, `ngfxe-fw pm import`), as
/// on [`GEOM_128M_TOP_BOOT`]'s die. The bottom is modelled uniform. The size is the baseband chapter's "64 Mbit (4M x
/// 16) muxed burst multi-bank NOR". No source gives the bank size: it is the 128 Mbit family's 8 Mbit partition
/// \[S\], with which the builds fetch from one bank while another programs.
pub static GEOM_64M_TOP_BOOT: NorGeometry = NorGeometry {
    title: "64 Mbit x16 boot-block NOR (top parameter block)",
    regions: Fact::d(
        &[
            NorRegion {
                first_off: 0x00_0000,
                sector_bytes: 0x1_0000,
                count: 127,
            },
            NorRegion {
                first_off: 0x7F_0000,
                sector_bytes: 0x2000,
                count: 8,
            },
        ],
        "survey:boards (0x680000..0x7FFFFF measured on the permanent-memory page table of two builds, ngfxe-fw pm \
         import; the rest modelled uniform)",
    ),
    total_bytes: Fact::c(
        0x0080_0000,
        "survey:boards (\"64 Mbit (4Mx16) muxed burst multi-bank NOR flash\": the baseband chapter p.9; the \
         flash table's size class 5 of every row its builds keep for the part)",
    ),
    bank_bytes: Fact::s(
        0x0010_0000,
        "survey:boards (no source gives it: the 128 Mbit family's 8 Mbit partition, K8S2815E's, taken for its 64 \
         Mbit member; the builds fetch from one bank while another programs, as on the 128 Mbit die)",
    ),
};

/// The NOR die of combo 4341531, the "M-die" of its bulletin SB-015 (Samsung's die letter), 64 Mbit.
///
/// Its triple is 00EC/22FA/0002 or 00EC/22F2/00E2 \[S\]: the combo was fitted from the first boards, so every build
/// of its product accepts it, and those two are the only rows every build read lists in the 64 Mbit size class
/// (03.10, 03.51, 05.02, 06.11, 06.31); in 03.10 they are also the only 64 Mbit rows with the burst parts' set-up
/// word, which every row of the later builds carries. The later A-die combo 4347037 needs MCU SW 5.02 or later
/// (SB-015), so its triple is among the rows 05.02 adds (22FA/701D, 22FA/7011) \[D\]. With 00EC/22F0/00E4 (a 128 Mbit
/// row) 06.31 asserts in its hardware configuration and resets; with 00EC/22FA/0002 both 03.10 and 06.31 start
/// \[C:run\]. A unit's id read would settle it.
pub static NOR_COMBO_4341531: NorDie = NorDie {
    title: "64 Mbit 1.8 V muxed-burst NOR die (combo 4341531)",
    jedec: Fact::Candidates {
        values: &[
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22FA,
                    ext: 0x0002,
                },
                Ev::s(
                    "survey:boards (a 64 Mbit row of every build's flash table, 03.10 0x0152BED4 to 06.31 \
                     0x01534F44; chosen: the first builds start with it)",
                ),
            ),
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F2,
                    ext: 0x00E2,
                },
                Ev::s(
                    "survey:boards (a 64 Mbit row of every build's flash table, 03.10 0x0152BEBC to 06.31 0x01534F2C)",
                ),
            ),
        ],
        chosen: 0,
    },
    geometry: &GEOM_64M_TOP_BOOT,
    // the 128 Mbit 1.8 V muxed-burst family's times, taken for its 64 Mbit member [S]
    timing: &TIMING_1V8_BURST_128M,
};

/// The data sheet of ST's 1.8 V muxed-burst parts of 16 to 64 Mbit, whose ids the UPP2M's firmware lists.
const M58WR: &str = "doc:Numonyx M58WR016KU M58WR032KU M58WR064KU, Rev 4, February 2011";

/// The 16 Mbit ×16 top-boot sector map: 31 × 64 KiB main sectors, then 8 × 8 KiB parameter sectors at the top; four
/// banks of 4 Mbit.
///
/// The map is the data sheet's of the family the fitted part is taken for ([`NOR_4341373`]). The firmware's permanent
/// memory agrees: its areas are 8 KiB pages in the top 64 KiB (the area table of 08.11 at `0x01175CAC`).
pub static GEOM_16M_TOP_BOOT: NorGeometry = NorGeometry {
    title: "16 Mbit x16 boot-block NOR (top parameter block)",
    regions: Fact::d(
        &[
            NorRegion {
                first_off: 0x00_0000,
                sector_bytes: 0x1_0000,
                count: 31,
            },
            NorRegion {
                first_off: 0x1F_0000,
                sector_bytes: 0x2000,
                count: 8,
            },
        ],
        "doc:Numonyx M58WR016KU, Rev 4, February 2011, p.9 and p.13 (39 blocks, the parameter blocks at the top); \
         ngfxe:docs/architecture/families/upp.md#the-upp2m (the permanent memory's 8 KiB pages in the top 64 KiB)",
    ),
    total_bytes: Fact::c(
        0x0020_0000,
        "doc:L3 L4 Issue 1 2004-02, engine chapter p.8 and p.29 (\"16 Mbit\"); parts list p.14 (D450, \"1MX16\")",
    ),
    bank_bytes: Fact::d(0x0008_0000, M58WR),
};

/// The 32 Mbit ×16 top-boot sector map: [`GEOM_16M_TOP_BOOT`]'s with 63 main sectors and eight banks.
pub static GEOM_32M_TOP_BOOT: NorGeometry = NorGeometry {
    title: "32 Mbit x16 boot-block NOR (top parameter block)",
    regions: Fact::d(
        &[
            NorRegion {
                first_off: 0x00_0000,
                sector_bytes: 0x1_0000,
                count: 63,
            },
            NorRegion {
                first_off: 0x3F_0000,
                sector_bytes: 0x2000,
                count: 8,
            },
        ],
        "doc:Numonyx M58WR032KU, Rev 4, February 2011, p.9 and p.13 (71 blocks, the parameter blocks at the top)",
    ),
    total_bytes: Fact::c(
        0x0040_0000,
        "doc:L3 L4 Issue 1 2005-07, parts list p.33 (D3000, \"2MX16\")",
    ),
    bank_bytes: Fact::d(0x0008_0000, M58WR),
};

/// Program and erase times of the 16 and 32 Mbit parts: the word program time is the data sheet's, the rest the 128
/// Mbit family's ([`TIMING_1V8_BURST_128M`]), because the pages read of the sheet don't give them.
pub static TIMING_1V8_BURST_32M: NorTiming = NorTiming {
    program_ns: Fact::d(
        10_000,
        "doc:Numonyx M58WR032KU, Rev 4, February 2011, p.1 (\"10 us by word typical\")",
    ),
    erase_us: Fact::s(700_000, "survey:boards (the 128 Mbit family's 32 Kword block)"),
    erase_small_us: Fact::s(200_000, "survey:boards (the 128 Mbit family's 4 Kword block)"),
    suspend_ns: Fact::s(20_000, "survey:boards (the 128 Mbit family's maximum)"),
};

/// The NOR die of [`NOR_4341373`].
///
/// The firmware's flash table and its driver list two parts of 16 Mbit that take Intel's command set: 0020/8823 and
/// 0020/88DE, ST's M58WR016KU and M58MR016C by their data sheets. The first comes in the VFBGA44 this code names, the
/// second in a TFBGA, as the code 4341439 that the spare parts list gives for the same position. No build compares a
/// third id: every row's is the wildcard. So the die answers 0020/8823 \[D\], and a unit's id read would settle it.
pub static NOR_16M_VFBGA44: NorDie = NorDie {
    title: "16 Mbit 1.8 V muxed-burst NOR die (VFBGA44)",
    jedec: Fact::Candidates {
        values: &[
            (
                JedecId {
                    mfr: 0x0020,
                    dev: 0x8823,
                    ext: 0x0000,
                },
                Ev::d(
                    "ngfxe:docs/architecture/families/upp.md#the-upp2m (a 16 Mbit row of every build's flash table); \
                     doc:Numonyx M58WR016KU, Rev 4, February 2011, p.1 (8823h, VFBGA44)",
                ),
            ),
            (
                JedecId {
                    mfr: 0x0020,
                    dev: 0x88DE,
                    ext: 0x0000,
                },
                Ev::s(
                    "ngfxe:docs/architecture/families/upp.md#the-upp2m (the other 16 Mbit row; ST's M58MR016C, which \
                     comes in a TFBGA48)",
                ),
            ),
        ],
        chosen: 0,
    },
    geometry: &GEOM_16M_TOP_BOOT,
    timing: &TIMING_1V8_BURST_32M,
};

/// Flash package 4341373, 16 Mbit: the NOR of UPP2M v1.0's boards.
pub static NOR_4341373: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_373, "doc:L3 L4 Issue 1 2004-02, parts list p.14 (D450)"),
    desc: Fact::c(
        "FLASH 1MX16 1.8/1.8V VFBGA44",
        "doc:L3 L4 Issue 1 2004-02, parts list p.14 (D450)",
    ),
    vendor_die: Fact::Unknown("the parts list names no maker"),
    nor: Some(&NOR_16M_VFBGA44),
    ram: None,
};

/// Flash package 4341321, 16 Mbit: the 1100's D450. No document names its maker, and its builds accept other makers'
/// 16 Mbit ids too, so its die is [`NOR_4341373`]'s, which those builds list and take \[S\], until a unit's id is read.
/// The spare parts list gives 4341439 for the same position, the TFBGA48 form. Its source: the parts list
/// (`doc:rh18/L3 L4 Issue 2 2004-07 RH-18 RH-36 RH-38/02-rh18-parts` p.14).
pub static NOR_4341321: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_321, "doc:L3 L4 Issue 2 2004-07, parts list p.14 (D450)"),
    desc: Fact::c(
        "NOR FLASH NMP DCT4 16MBIT 40MHZ",
        "doc:L3 L4 Issue 2 2004-07, parts list p.14 (D450)",
    ),
    vendor_die: Fact::Unknown("the parts list names no maker"),
    nor: Some(&NOR_16M_VFBGA44),
    ram: None,
};

/// The NOR die of [`NOR_2MX16_VFBGA44`]: the 32 Mbit member of [`NOR_16M_VFBGA44`]'s family, 0020/8828, which comes in
/// the VFBGA44 the parts list names \[D\]. The other 32 Mbit part the builds know of that maker, 0020/88DA, is ST's
/// M58MR032C.
pub static NOR_32M_VFBGA44: NorDie = NorDie {
    title: "32 Mbit 1.8 V muxed-burst NOR die (VFBGA44)",
    jedec: Fact::Candidates {
        values: &[
            (
                JedecId {
                    mfr: 0x0020,
                    dev: 0x8828,
                    ext: 0x0000,
                },
                Ev::d(
                    "census:dct4 (a part every build's flash driver lists); doc:Numonyx M58WR032KU, Rev 4, February \
                     2011, p.1 (8828h, VFBGA44)",
                ),
            ),
            (
                JedecId {
                    mfr: 0x0020,
                    dev: 0x88DA,
                    ext: 0x0000,
                },
                Ev::s("census:dct4 (the other 32 Mbit part of the maker the flash driver lists)"),
            ),
        ],
        chosen: 0,
    },
    geometry: &GEOM_32M_TOP_BOOT,
    timing: &TIMING_1V8_BURST_32M,
};

/// The 32 Mbit flash of UPP2M v2's boards. Its parts list prints no code.
pub static NOR_2MX16_VFBGA44: MemPackage = MemPackage {
    nokia_code: Fact::Unknown("the parts list prints no code"),
    desc: Fact::c(
        "FLASH 2MX16 1.8/1.8V VFBGA44 PBFREE",
        "doc:L3 L4 Issue 1 2005-07, parts list p.33 (D3000)",
    ),
    vendor_die: Fact::Unknown("the parts list names no maker"),
    nor: Some(&NOR_32M_VFBGA44),
    ram: None,
};

/// The matrix row [`NOR_4341575`] is read from.
const CMT_ROW: &str = "survey:boards (the matrix row whose main ASIC is 4371105: the parts list p. 27, the CMT side)";

/// The NOR die of [`NOR_4341575`]: AMD's by the marking on a photographed board, and by the modem software's part
/// table, which lists four 32 Mbit parts of its maker beside four of ST's.
///
/// Its triple is 0001/2A7E/0111 \[S\]: with any of the maker's four rows the modem software starts, enters its main
/// program and begins its power-up self-tests \[C:run\]. A unit's id read would settle it.
///
/// Its sectors and times follow from that id. The maker's sheet gives 0001/2A7E to the S29NS032J
/// ([`GEOM_32M_S29NS032J`]), whose top 64 KiB are four sectors of 16 KiB, and the modem software erases them so: its
/// permanent memory takes a part of this id for class 0x0C, the device record with four pages of 16 KiB there
/// \[C:fw: 06.27's modem, 0x011A034C and 0x011A040E; the 7710's V2.300 alike\]. Its record with eight pages of 8 KiB is
/// another class's.
pub static NOR_32M_4341575: NorDie = NorDie {
    title: "32 Mbit 54 MHz burst NOR die (2M x 16)",
    jedec: Fact::Candidates {
        values: &[
            (
                JedecId {
                    mfr: 0x0001,
                    dev: 0x2A7E,
                    ext: 0x0111,
                },
                Ev::s(ape_cmt_builds!("(a row of 05.22's part table, 0x01246178; chosen)")),
            ),
            (
                JedecId {
                    mfr: 0x0001,
                    dev: 0x2A7E,
                    ext: 0x011E,
                },
                Ev::s(ape_cmt_builds!("(a row of 05.22's part table, 0x01246190)")),
            ),
            (
                JedecId {
                    mfr: 0x0001,
                    dev: 0x247E,
                    ext: 0x0020,
                },
                Ev::s(ape_cmt_builds!("(a row of 05.22's part table, 0x01246160)")),
            ),
            (
                JedecId {
                    mfr: 0x0001,
                    dev: 0x257E,
                    ext: 0x0040,
                },
                Ev::s(ape_cmt_builds!("(a row of 05.22's part table, 0x01246208)")),
            ),
        ],
        chosen: 0,
    },
    geometry: &GEOM_32M_S29NS032J,
    timing: &TIMING_S29NS_J,
};

/// Flash 4341575, the NOR of a two-node board's modem, laid from the modem's image.
pub static NOR_4341575: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_575, CMT_ROW),
    desc: Fact::c("FLASH NMP DCT4 32MBIT 54MHZ PBFREE, 2Mx16", CMT_ROW),
    vendor_die: Fact::Unknown("the parts list names no vendor part"),
    nor: Some(&NOR_32M_4341575),
    ram: None,
};

/// The data sheet of the 7710's modem flash, and of the part whose id the 9500's answers.
const S29NS_J: &str = "doc:Spansion S29NS-J, 7 February 2007";

/// The 32 Mbit x16 sector map of [`NOR_S29NS032J`]: 63 x 64 KiB main sectors, then four of 16 KiB at the top. The sheet's
/// table counts words, so each offset and length here is twice the printed value \[D\].
pub static GEOM_32M_S29NS032J: NorGeometry = NorGeometry {
    title: "32 Mbit x16 burst NOR, top boot (S29NS032J)",
    regions: Fact::c(
        &[
            NorRegion {
                first_off: 0x00_0000,
                sector_bytes: 0x1_0000,
                count: 63,
            },
            NorRegion {
                first_off: 0x3F_0000,
                sector_bytes: 0x4000,
                count: 4,
            },
        ],
        concat!(
            "doc:Spansion S29NS-J, 7 February 2007, table 8.7 pp. 34-35 (SA0 to SA66); ",
            ape_touch_builds!(
                "(the modem software, V2.300: the pages it erases for the id compared at 0x0119FF4C, their table at \
                 0x0123ED90) [C:fw]"
            )
        ),
    ),
    total_bytes: Fact::c(0x0040_0000, S29NS_J),
    bank_bytes: Fact::c(
        0x0010_0000,
        "doc:Spansion S29NS-J, 7 February 2007, pp. 3-4 (four banks of 8 Mbit)",
    ),
};

/// The typical program and erase times and the maximum suspend latency of [`NOR_S29NS032J`].
pub static TIMING_S29NS_J: NorTiming = NorTiming {
    program_ns: Fact::c(9_000, S29NS_J_TIMES),
    erase_us: Fact::c(400_000, S29NS_J_TIMES),
    erase_small_us: Fact::c(200_000, S29NS_J_TIMES),
    suspend_ns: Fact::c(35_000, S29NS_J_TIMES),
};
const S29NS_J_TIMES: &str = "doc:Spansion S29NS-J, 7 February 2007, p. 63 (typical) and p. 57 (the suspend's maximum)";

/// Why the die answers this triple: the sheet gives its maker and its device, and leaves the third word to Nokia; the
/// modem software's part table has two rows of that device, which are then two revisions of it \[D\].
macro_rules! s29ns032j_row {
    ($row:literal) => {
        concat!(
            "doc:Spansion S29NS-J, 7 February 2007, table 8.11 p. 38 (0001h, 2A7Eh; the revision id 'Based on Nokia \
             spec'); ",
            ape_touch_builds!("(the modem software, V2.300, its part table: "),
            $row,
            ") [C:fw]"
        )
    };
}

/// The NOR die of [`NOR_S29NS032J`]. Which of its two revisions a board has is not known; the software treats them
/// alike.
pub static NOR_32M_S29NS032J: NorDie = NorDie {
    title: "32 Mbit 54 MHz burst NOR die (S29NS032J)",
    jedec: Fact::Candidates {
        values: &[
            (
                JedecId {
                    mfr: 0x0001,
                    dev: 0x2A7E,
                    ext: 0x0111,
                },
                Ev::d(s29ns032j_row!("0x01243644, chosen")),
            ),
            (
                JedecId {
                    mfr: 0x0001,
                    dev: 0x2A7E,
                    ext: 0x011E,
                },
                Ev::d(s29ns032j_row!("0x0124365C")),
            ),
        ],
        chosen: 0,
    },
    geometry: &GEOM_32M_S29NS032J,
    timing: &TIMING_S29NS_J,
};

/// The NOR of the 7710's modem, laid from the modem's image.
pub static NOR_S29NS032J: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_153, ape_touch_spares!("(D3000)")),
    desc: Fact::c(
        "FLASH 2MX16 1.8/1.8V VFBGA44 PBFREE",
        ape_touch_manual!("02", "partslist p. 17"),
    ),
    vendor_die: Fact::c("S29NS032J0LBFW003", ape_touch_schematics!("p. 5")),
    nor: Some(&NOR_32M_S29NS032J),
    ram: None,
};

/// The TIKU EDGE firmware's flash-part table, which `ngfxe-part-mem`'s test replays.
const TIKU_TABLE: &str = "ngfxe:src/emulator/libs/hardware/ngfxe-part-mem/tests/support/tiku.rs (05.50's \
                          flash-part table at 0x75247C and its identification routine, read in the image) [C:fw]";

/// The NOR die of [`NOR_4347041`]: Samsung's K8S2815ETA by the TIKU EDGE schematics, the A-die of the 128 Mbit 1.8 V
/// muxed-burst family. Its own sheet is not read; it takes the family's sector map and times.
///
/// Its triple is 00EC/22F8/001D \[S\]. The device id is the A-die's \[D\] (the family's 256 Mbit A-die sheet corrects
/// its own id away from 22F8, its 128 Mbit sibling's). The firmware's table carries three third ids for it (001E, 001D,
/// 0011) and no sheet names the A-die's; 001D matches the UPP A-die's choice ([`NOR_K5N28168TA`]'s 701D), and the
/// other two stay candidates.
pub static NOR_K8S2815ETA: NorDie = NorDie {
    title: "128 Mbit 1.8 V NOR flash die (8M x 16), multiplexed burst (K8S2815ETA)",
    jedec: Fact::Candidates {
        values: &[
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x001D,
                },
                Ev::s(
                    "survey:boards (the A-die's device id 22F8 [D]; the third id chosen among the table's three, as \
                     the UPP A-die's) and the firmware's table (ngfxe:src/emulator/libs/hardware/ngfxe-part-mem/tests/\
                     support/tiku.rs)",
                ),
            ),
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x001E,
                },
                Ev::s(TIKU_TABLE),
            ),
            (
                JedecId {
                    mfr: 0x00EC,
                    dev: 0x22F8,
                    ext: 0x0011,
                },
                Ev::s(TIKU_TABLE),
            ),
        ],
        chosen: 0,
    },
    geometry: &GEOM_128M_TOP_BOOT,
    timing: &TIMING_1V8_BURST_128M,
};

/// Flash package 4347041, the TIKU EDGE boards' NOR on chip select 0.
pub static NOR_4347041: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_041, crate::tiku::ROW),
    desc: Fact::c("FLASH 8MX16 1.8/1.8V FBGA44", crate::tiku::ROW),
    vendor_die: Fact::c(
        "K8S2815ETA",
        "survey:tiku-wd2: the TIKU EDGE schematics name the NOR on chip select 0 Samsung K8S2815ETA",
    ),
    nor: Some(&NOR_K8S2815ETA),
    ram: None,
};

// --- the NOR of the first UPP_WD2 v3.2E board ----------------------------------------------------------------------
//
// No die of the board has answered its ids on a unit, so they are chosen [S]. The boot code reads each chip select's
// ids and finds them in its build's NOR parts list, whose rows are per build (4.0421.4's: 16 rows, 15 manufacturer and
// device pairs); the flash driver's ids across the builds, which the product catalog lists, are another table.

/// The C: die's sector map, its media driver's own: 64 KiB sectors, then eight of 8 KiB in the die's top 64 KiB.
const WD2_MAP_C: &str = wd2_builds!(
    "(the C: drive's media driver medint.pdd: its sector size at 0x5036C678 is 64 KiB below the die's size less 64 KiB ",
    "and 8 KiB above, the bound set at 0x5036C714; it takes a die of at most 8 MiB in whole 2 MiB, 0x5036C6F4) [C:fw]"
);

/// The stack's sector map: 64 KiB sectors, then eight of 8 KiB in the die's top 64 KiB, where the second die keeps the
/// cellular software's protected permanent memory in 8 KiB blocks.
const WD2_MAP_STACK: &str = concat!(
    wd2_builds!(
        "(the cellular software's permanent memory, its mapping at 0x5289AEC0: 192 KiB at 0x02FC0000 in 64 KiB blocks, ",
        "then its protected part at 0x02FF0000, the second die's top 64 KiB, in 8 KiB blocks, as it prints them) ",
        "[C:fw]; "
    ),
    "a block the sector it erases as one, as the UEM family's boards' permanent memory pages are (survey:boards) [D]; ",
    "the stack's first die the same part, one literal for both (",
    wd2_manual!("02", "partslist p. 19: 'NOR 128M+128M'"),
    ") [D]"
);

/// Cites the data sheet of the C: die's part, of its next generation: the fitted part is the A-die, the sheet the
/// B-die's.
macro_rules! k8s6415e {
    ($rest:literal) => {
        concat!("doc:Samsung K8S6415ET(B)B, Rev 1.1, January 2006, ", $rest)
    };
}

/// The banks of the C: die: sixteen of 4 Mbit, which its media driver relies on.
const WD2_64M_BANKS: &str = concat!(
    k8s6415e!("p.2 (\"16 Banks (4Mb Partition)\") and p.4, table 2, the B-die's sheet for the A-die fitted [D]; "),
    wd2_builds!(
        "(the media driver medint.pdd reads on while a sector is erased, and suspends the erase only for a read in the ",
        "same 1 MiB, 0x5036CAFC, asked at 0x5036E074: its parts have banks of at most 1 MiB) [C:fw]"
    )
);

/// The banks of each die of the stack: sixteen of 8 Mbit.
const WD2_128M_BANKS: &str = "doc:Samsung K8S2815ET(B)B, Rev 1.2, September 2006, p.3 (\"16 Banks (8Mb Partition)\") and \
                              p.5: the family's 128 Mbit part, taken for the stack's dies [D]";

/// The 128 Mbit die's sectors: 255 of 64 KiB, then eight of 8 KiB at its top (see [`WD2_MAP_STACK`]).
const WD2_128M_SECTORS: [NorRegion; 2] = [
    NorRegion {
        first_off: 0,
        sector_bytes: 0x1_0000,
        count: 255,
    },
    NorRegion {
        first_off: 0xFF_0000,
        sector_bytes: 0x2000,
        count: 8,
    },
];

/// The 64 Mbit die's sectors: 127 of 64 KiB, then eight of 8 KiB at its top (see [`WD2_MAP_C`]).
const WD2_64M_SECTORS: [NorRegion; 2] = [
    NorRegion {
        first_off: 0,
        sector_bytes: 0x1_0000,
        count: 127,
    },
    NorRegion {
        first_off: 0x7F_0000,
        sector_bytes: 0x2000,
        count: 8,
    },
];

/// The program and erase times of the WD2 board's NOR dies: the typical column of the C: die's sheet and its longest
/// suspend, the same figures as the family's 128 Mbit sheet's ([`TIMING_1V8_BURST_128M`]).
pub static TIMING_WD2: NorTiming = NorTiming {
    program_ns: Fact::d(11_500, k8s6415e!("p.29 (word, typ; max 210 us)")),
    erase_us: Fact::d(700_000, k8s6415e!("p.29 (32 Kword block, typ; max 14 s)")),
    erase_small_us: Fact::d(200_000, k8s6415e!("p.29 (4 Kword block, typ; max 4 s)")),
    suspend_ns: Fact::d(20_000, k8s6415e!("p.16 (\"a maximum of 20 us\" to suspend)")),
};

/// The geometry of each die of [`NOR_4347173`]'s stack: its size read, top boot by the cellular software's permanent
/// memory in the second die's top 64 KiB.
pub static GEOM_WD2_128M: NorGeometry = NorGeometry {
    title: "128 Mbit x16 burst NOR, top boot (eight 8 KiB sectors in its top 64 KiB)",
    regions: Fact::d(&WD2_128M_SECTORS, WD2_MAP_STACK),
    total_bytes: Fact::c(
        0x0100_0000,
        wd2_manual!(
            "02",
            "partslist p. 19: D460 'NOR 128M+128M 1.8/1.8V FBGA44', two dies of 128 Mbit"
        ),
    ),
    bank_bytes: Fact::d(0x0010_0000, WD2_128M_BANKS),
};

/// One die of the 2 x 128 Mbit burst NOR stack [`NOR_4347173`]: each answers its own chip select.
///
/// Its ids are 00EC/22F8 \[S\]: Samsung's by the stack's marking, with which the unit's flash timing agrees, and the
/// family's 128 Mbit A-die's ([`NOR_K8S2815ETA`]'s), a row of the boot code's parts list. Its times are the family's
/// \[D\].
pub static NOR_WD2_128M: NorDie = NorDie {
    title: "128 Mbit 1.8 V burst NOR die, multiplexed address and data (one of a stack's two)",
    jedec: Fact::s(
        JedecId {
            mfr: 0x00EC,
            dev: 0x22F8,
            ext: 0x0000,
        },
        concat!(
            "no die has answered its ids, so they are chosen: Samsung by the stack's marking K875615ETA (",
            wd2_schematics!("sheet A-5"),
            "), with which the unit's flash timing agrees (",
            wd2_unit!(
                "FLASH_config of chip selects 0 to 2 holds 0x2136 in its low bits) [C:hw], the value a run of the ",
                "boot code writes for its parts list's Samsung types (ngfxe:tests/tests/wd2_mcu_boot.rs) [C:run]; ",
                "22F8, the family's 128 Mbit A-die's (survey:boards) [D] and a row of the list ("
            ),
            wd2_builds!(
                "the boot code: 4.0421.4's list at flash 0x785C, 16 rows of 15 manufacturer and device pairs) [C:fw]; ",
                "word 3, which the list compares for no Samsung part, reads zero"
            )
        ),
    ),
    geometry: &GEOM_WD2_128M,
    timing: &TIMING_WD2,
};

/// Flash package 4347173, the 2 x 128 Mbit stack on chip selects 0 and 1. The package holds two 128 Mbit dies, which
/// one literal describes; a board fits the package once and attaches its die at both chip selects.
pub static NOR_4347173: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_173, wd2_manual!("02", "partslist p. 19 (D460)")),
    desc: Fact::c(
        "NOR 128M+128M 1.8/1.8V FBGA44",
        wd2_manual!("02", "partslist p. 19 (D460)"),
    ),
    vendor_die: Fact::c(
        "K875615ETA",
        wd2_schematics!("sheet A-5: D460 printed K875615ETA, its two dies' enables on chip selects 0 and 1"),
    ),
    nor: Some(&NOR_WD2_128M),
    ram: None,
};

/// The geometry of [`NOR_WD2_64M`]: its size read, top boot by its media driver.
pub static GEOM_WD2_64M: NorGeometry = NorGeometry {
    title: "64 Mbit x16 burst NOR, top boot (eight 8 KiB sectors in its top 64 KiB)",
    regions: Fact::c(&WD2_64M_SECTORS, WD2_MAP_C),
    total_bytes: Fact::c(
        0x0080_0000,
        wd2_manual!("02", "partslist p. 19: D462 'FLASH 4MX16 1.8/1.8V FBGA44'"),
    ),
    bank_bytes: Fact::d(0x0008_0000, WD2_64M_BANKS),
};

/// The 64 Mbit burst NOR die of [`NOR_4347113`], on chip select 2: the user's C: drive, which no package writes.
///
/// Its ids are 00EC/22FA \[S\]: Samsung's, as the stack's, and the device id the service manuals of boards fitting the
/// same package quote, a row of the boot code's parts list. Its banks and times are its next generation's, by the data
/// sheet \[D\].
pub static NOR_WD2_64M: NorDie = NorDie {
    title: "64 Mbit 1.8 V burst NOR die (4M x 16), multiplexed address and data",
    jedec: Fact::s(
        JedecId {
            mfr: 0x00EC,
            dev: 0x22FA,
            ext: 0x0000,
        },
        concat!(
            "no die has answered its ids, so they are chosen: Samsung by the part's marking K8S6415ETA (",
            wd2_schematics!("sheet A-5"),
            "), with which the unit's flash timing agrees (",
            wd2_unit!(
                "FLASH_config of chip select 2 holds 0x2136 in its low bits, as those of 0 and 1) [C:hw]; 22FA, the ",
                "device id the service manuals of BB5 boards fitting the same package, 4347113 printed ",
                "K8S6415ETA-DI7B, quote for their NOR (the product catalog, those boards' memory.flash) [D], and a ",
                "row of the boot code's parts list ("
            ),
            wd2_builds!(
                "the boot code: 4.0421.4's list at flash 0x785C) [C:fw]; word 3, which the list compares for no ",
                "Samsung part, reads zero"
            )
        ),
    ),
    geometry: &GEOM_WD2_64M,
    timing: &TIMING_WD2,
};

/// Flash package 4347113, the 64 Mbit NOR on chip select 2.
pub static NOR_4347113: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_113, wd2_manual!("02", "partslist p. 19 (D462)")),
    desc: Fact::c(
        "FLASH 4MX16 1.8/1.8V FBGA44",
        wd2_manual!("02", "partslist p. 19 (D462)"),
    ),
    vendor_die: Fact::c(
        "K8S6415ETA",
        wd2_schematics!("sheet A-5: D462 printed K8S6415ETA, its enable on chip select 2"),
    ),
    nor: Some(&NOR_WD2_64M),
    ram: None,
};

/// The four replacement parts, all of one make.
const AMD_REPLACEMENT: &str = "doc:nhl10/SB/HWID_version_8414 p. 1 (D314 to D317)"; // not-a-model-name: the bulletin's id

/// The stand-in's four 2 MiB banks in address order, D to A. Only A ends in four 8 Kword sectors.
/// The manufacturer's tables count words, so each offset and length here is twice the printed value \[D\].
const AMD_64M_MAP: &str =
    "doc:Spansion S29NS-J_00_A10, table 8 pp. 27–30 [C:doc], SA0 through SA130. The board's die is unconfirmed";
const AMD_64M_SECTORS: [NorRegion; 2] = [
    NorRegion {
        first_off: 0,
        sector_bytes: 0x1_0000,
        count: 127,
    },
    NorRegion {
        first_off: 0x7F_0000,
        sector_bytes: 0x4000,
        count: 4,
    },
];

/// The stand-in's typical program and erase times and maximum suspend latency.
const AMD_64M_TIME: &str =
    "doc:Spansion S29NS-J_00_A10 pp. 60, 68 [C:doc]. The model uses the typical durations and the maximum tESL";

/// The Am29BDS643G's four 2 MiB banks in address order, D to A: B and A each end in four 8 Kword sectors. The
/// manufacturer's tables count words, so each offset and length here is twice the printed value \[D\].
const AMD_64M_G_MAP: &str = "doc:AMD Am29BDS643G, publication 25692 rev. A amendment 2, pp. 15–19 [C:doc]";
const AMD_64M_G_SECTORS: [NorRegion; 4] = [
    NorRegion {
        first_off: 0,
        sector_bytes: 0x1_0000,
        count: 95,
    },
    NorRegion {
        first_off: 0x5F_0000,
        sector_bytes: 0x4000,
        count: 4,
    },
    NorRegion {
        first_off: 0x60_0000,
        sector_bytes: 0x1_0000,
        count: 31,
    },
    NorRegion {
        first_off: 0x7F_0000,
        sector_bytes: 0x4000,
        count: 4,
    },
];

/// AMD 4341607, one 64 Mbit die per chip select: the AM29N643HT70MVAI of the schematic and of boards made in 2003. The
/// Am29BDS643G, its type with a public sheet, stands in for its sectors, its times the successor's
/// (known-limitations row `ngfxe-node-wd2::amd-nor`).
pub static NOR_4341607: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_607, "doc:nhl10/SB/Use_of_flash_memories p. 1"), // not-a-model-name: the bulletin's id
    desc: Fact::c("AM29N643HT70MVAI", "doc:nhl10/Schematics_4.0 p. 4"),        // not-a-model-name: the schematic's id
    vendor_die: Fact::d(
        "AMD Am29BDS643, top boot",
        "the order code (N643, T, 70 ns, M, VA) is that family's [C:doc: publication 25692]; its H revision has no sheet",
    ),
    nor: Some(&NorDie {
        title: "64 Mbit AMD burst NOR, Am29BDS643G stand-in",
        jedec: Fact::d(
            JedecId {
                mfr: 0x0001,
                dev: 0x257E,
                ext: 0x0040,
            },
            "the phone's software [C:fw]: of the 64 Mbit AMD ids every version lists (4.09.1 at 0x74CC), its flash \
             driver takes this one and 267Eh alone with the 6 MiB drive of this board (4.09.1 at 0x50369784), and this \
             one is the older. The Am29BDS643G, a process before it, answers 227Eh [C:doc: publication 25692 p. 22]",
        ),
        geometry: &NorGeometry {
            title: "64 Mbit x16 burst NOR, top and middle boot",
            regions: Fact::c(&AMD_64M_G_SECTORS, AMD_64M_G_MAP),
            total_bytes: Fact::c(0x0080_0000, AMD_64M_G_MAP),
            bank_bytes: Fact::c(0x0020_0000, AMD_64M_G_MAP),
        },
        timing: &NorTiming {
            program_ns: Fact::s(9_000, AMD_64M_TIME),
            erase_us: Fact::s(400_000, AMD_64M_TIME),
            erase_small_us: Fact::s(200_000, AMD_64M_TIME),
            suspend_ns: Fact::s(35_000, AMD_64M_TIME),
        },
    }),
    ram: None,
};

/// The part that stood at the position of `package` on its phone's earlier boards, where the phone's first software
/// knows that one alone. A board's descriptor names the part of its own HWID; a phone that runs such software is an
/// earlier one. The 6600's: 4341607, which 4347287 replaced from HWID 8414 on by way of an ST part \[C:
/// `doc:nhl10/SB/Use_of_flash_memories` p. 1, `doc:nhl10/SB/HWID_version_8414` p. 1\]; its versions up to 4.17.0 list
/// the first alone, from 5.27.0 on both \[C:fw\].
#[must_use]
pub fn fitted_before(package: &MemPackage) -> Option<&'static MemPackage> {
    (package.nokia_code.value() == NOR_4347287.nokia_code.value()).then_some(&NOR_4341607)
}

/// AMD 4347287, one 64 Mbit die per chip select. The bulletin gives no marking. The S29NS064J stands in
/// (known-limitations row `ngfxe-node-wd2::amd-nor`).
pub static NOR_4347287: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_287, AMD_REPLACEMENT),
    desc: Fact::d(
        "AMD 64 Mbit NOR",
        "doc:SB-073 replaces four 64 Mbit dies with four AMD dies, retaining the four 8 MiB windows of the flash map",
    ),
    vendor_die: Fact::Unknown("SB-073 gives AMD and the Nokia part number only"),
    nor: Some(&NorDie {
        title: "64 Mbit AMD burst NOR, S29NS064J stand-in",
        jedec: Fact::s(
            JedecId {
                mfr: 0x0001,
                dev: 0x277E,
                ext: 0,
            },
            "doc:Spansion S29NS-J revision A11 table 8.11 (three device words starting with 0x277E). The 5.53.0 parts \
             list at 0x74E0 includes this die [C:fw]. With it the build programs the MCU clock [C:run]. \
             The actual part fitted under this code is unknown",
        ),
        geometry: &NorGeometry {
            title: "64 Mbit x16 burst NOR, top boot",
            regions: Fact::s(&AMD_64M_SECTORS, AMD_64M_MAP),
            total_bytes: Fact::d(
                0x0080_0000,
                "survey:wd2-6600: the four flash windows in the boot map of 5.53.0 at 0x64C [C:fw], 8 MiB per chip select", // not-a-model-name: the survey's id
            ),
            bank_bytes: Fact::s(0x0020_0000, AMD_64M_MAP),
        },
        timing: &NorTiming {
            program_ns: Fact::s(9_000, AMD_64M_TIME),
            erase_us: Fact::s(400_000, AMD_64M_TIME),
            erase_small_us: Fact::s(200_000, AMD_64M_TIME),
            suspend_ns: Fact::s(35_000, AMD_64M_TIME),
        },
    }),
    ram: None,
};
