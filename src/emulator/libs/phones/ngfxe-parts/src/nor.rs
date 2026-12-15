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
