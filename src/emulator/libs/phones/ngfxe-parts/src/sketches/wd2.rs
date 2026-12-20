// SPDX-License-Identifier: MPL-2.0

//! UPP_WD2 parts (a sketch): the v3.2 die, and the NOR and SDRAM parts a UPP_WD2 board fits.
//!
//! Read on one product's parts list and two of its bulletins (the matrix row whose main ASIC is 4370943 / 4377001) and
//! on `survey:tiku-wd2`, which measured seven cores across both die eras: the core test per build, the MDI and its API
//! RAM, where the DSP's program starts. The product's PWB NH4_055 lists D100 as v2.4 or v3.2 by two resistor straps;
//! its HWID 8214 bulletin moves to v3.2. The v3.2E die, measured on a unit, is `crate::wd2`'s.

use ngfxe_desc::soc::wd2::Wd2RevFacts;
use ngfxe_desc::{
    CoreFacts, CoreIds, CoreKind, DspBody, DspFacts, DspInterface, DspKind, DspProgramHome, DspRole, DspWindow, Endian,
    Ev, Fact, Lead3MegacellFacts, MemPackage, NorDie, NorGeometry, RamDie, RamKind, SiliconRev, SocFacts, SocKind,
};

use super::TIMING_UNREAD;

/// The matrix row the facts below are read from.
const ROW: &str = "survey:boards (the matrix row whose main ASIC is 4370943 / \
                   4377001: the parts list pp.20-21, 44-45; the HWID 8214, HWID 8414 and SDRAM bulletins)";

/// Why the Lead3's memory map is not recorded (`DspFacts`).
const UNREAD_DSP: &str = "no image of this family's DSP side is read (prior:work)";

/// The Lead3's API RAM as the MCU maps it: the MDI's window, the UPP8M's `0x7F0` bytes.
const API_RAM: [DspWindow; 1] = [DspWindow {
    dsp: None,
    mcu: 0x0C10_0000,
    bytes: 0x7F0,
}];

/// UPP_WD2 v3.2.
///
/// Its ARM9 is not measured. The builds for boards that can carry a v3.2 die test MIDR for part `0x926` (an
/// ARM926EJ-S) and the v2.x-only builds do not, which once read as "v3.2 and v3.2E carry an ARM926EJ-S" \[D\]. The
/// measured main id of a v3.2E unit refutes that reading: its boards' builds carry the same test, and the die is TI's
/// TI915T \[C:hw\] (`crate::wd2::UPP_WD2_V3_2E`). So the test shows what a build allows for, not the die's core; the
/// v3.2E's core is chosen for v3.2 \[S\], the ARM926EJ-S the other candidate. Its core supply is 1.5 V (R264); another
/// UPP_WD2 product's bulletin prints the reverse, against its own schematics.
pub static UPP_WD2_V3_2: SiliconRev = SiliconRev {
    id: "upp-wd2-v3.2",
    title: "UPP_WD2 v3.2 (F751748A; 4377001)",
    soc: SocKind::Wd2,
    marking: Fact::c(
        "F751748A",
        "survey:boards (the matrix row whose main ASIC is 4370943 / 4377001); prior:work",
    ),
    nokia_code: Fact::c(
        4_377_001,
        "survey:boards (the parts list and the HWID 8214 bulletin both print 4377001 against \
         v3.2; prior:work records a source printing it against v2.4)",
    ),
    process: Fact::Unknown("the parts list row prints no process"),
    package: Fact::c("UBGA240", "prior:work (every UPP_WD2 die is UBGA240)"),
    cores: &[CoreFacts {
        kind: Fact::Candidates {
            values: &[
                (
                    CoreKind::Ti915t,
                    Ev::s(concat!(
                        "survey:tiku-wd2: the boot code tests the MIDR's part field for 0x926 (twice, before and \
                         after the MMU) and loads the ARM926EJ-S's or the TI925T's control value -- in every build made \
                         for a board that can carry a v3.2 die, and in none of the v2.x-only builds, on seven cores [C]; ",
                        wd2_unit!(
                            "(the main id of a v3.2E unit, read whole: TI's part 0x915, ARMv4T) [C:hw]: a die whose ",
                            "boards' builds carry the same test is a TI915T, so the test does not show a die's core; ",
                            "v3.2's core is not measured, and v3.2E's, the same design's later revision, is chosen [S]"
                        )
                    )),
                ),
                (
                    CoreKind::Arm926ejs,
                    Ev::s(
                        "survey:tiku-wd2: the builds made for boards that can carry a v3.2 die allow for an ARM926EJ-S \
                         (part 0x926) and load its control value only for it [C]; prior:work (the two MIDR paths); \
                         that a v3.2 die carries one is not measured [S]",
                    ),
                ),
            ],
            chosen: 0,
        },
        endian: Fact::s(
            Endian::Le,
            "design:cores: the byte order the sketch's former core variant (ARM926EJ-S, LE) carried [S]",
        ),
        ids: CoreIds::Cp15 {
            midr: Fact::Unknown(
                "the boot code tests the part field (0x926) on one path; no v3.2 unit's register is read, and a fact \
                 holds the whole register (prior:work); a v3.2E unit's reads 0x54029152, which is that die's",
            ),
            ctr: Fact::Unknown(
                "the kernel reads the cache type register for its set/way loops (survey:tiku-wd2), but its value \
                 on this die is on record nowhere (prior:work)",
            ),
        },
    }],
    dsps: &[DspFacts {
        id: "dsp",
        kind: Fact::Candidates {
            values: &[
                (
                    DspKind::Lead3,
                    Ev::s("prior:work: 'one Lead3' -- the UPP's phase 2+, chosen [S]"),
                ),
                (
                    DspKind::Lead3Ph3,
                    Ev::u("prior:work: the documents give no phase for this die's Lead3"),
                ),
            ],
            chosen: 0,
        },
        revision: Fact::Unknown("the Lead3 revision's mapping to a C55x core revision is not known (prior:work)"),
        role: Fact::d(
            DspRole::Cellular,
            "survey:tiku-wd2: the cellular software's MDI, the UPP's unchanged, is answered by this die's one \
             Lead3 [C]; survey:dsp: the UPP's 2G body is its [D]; the die's only DSP, so the cellular one",
        ),
        interface: Fact::c(
            DspInterface::Mdi,
            "survey:tiku-wd2: the MCU<->DSP interface is the UPP's MDI, unchanged -- the cellular software's MDI \
             descriptor with the UPP8M's layout, on three products' images",
        ),
        accelerators: Fact::Unknown(
            "no document lists a hardware accelerator for this die's Lead3 (prior:work); not read",
        ),
        program: Fact::c(
            DspProgramHome::CoreWindow,
            "survey:tiku-wd2: a build's DSP program starts at flash 0xA000, the start of the window the \
             hardware deciphers, with the C55x vector signature at 0xA006, on three products' images [C]",
        ),
        rom: Fact::Unknown("no document gives this die's Lead3 a ROM of its own (prior:work); not read"),
        pll: Fact::Unknown(
            "117 MHz is Nokia's printed maximum for this die's Lead3 (survey:dsp); its PLL's programming is \
             not read",
        ),
        body: DspBody::Lead3Megacell(Lead3MegacellFacts {
            internal_ram: Fact::Unknown(UNREAD_DSP),
            local_map: Fact::Unknown(UNREAD_DSP),
            banks: Fact::Unknown(UNREAD_DSP),
            bank_moves: Fact::Unknown(UNREAD_DSP),
            api_ram: Fact::Known(
                &API_RAM,
                Ev::c(
                    "survey:tiku-wd2: the MDI descriptor in the cellular software names the API RAM at \
                     MCU 0x0C100000, window 0x7F0, the rings and the frame counter at the UPP8M's offsets, on three \
                     products' images [C]; where the DSP sees it is not read",
                ),
            ),
            rhea: Fact::Unknown("the same UPP 2G body at a new base (survey:dsp); the base is not read"),
            flash: Fact::Unknown(
                "how the DSP reaches its flash and where it sees it are not read; a build's program starts at flash \
                 0xA000, the start of the window the hardware deciphers, with the C55x vector signature at 0xA006, on \
                 three products' images (survey:tiku-wd2) [C] -- a place of the build's, written with \
                 its first build (its `dsp_programs`), its extent unbounded by the image",
            ),
        }),
    }],
    facts: SocFacts::Wd2(Wd2RevFacts {
        asic_id: Fact::Unknown(
            "the flashing engine names 0x1080 'UPP_WD2 v3.0' and no v3.2 id; no die has been read (prior:work)",
        ),
        core_mv: Fact::Candidates {
            values: &[
                (
                    1500,
                    Ev::c(
                        "survey:boards (the HWID 8214 bulletin: 'R263 removed and R264 added to set \
                         UPP core 1.5V (v2.x needs 1.8V core, v3.x needs 1.5V)'; the parts list agrees)",
                    ),
                ),
                (
                    1800,
                    Ev::c(
                        "prior:work: another UPP_WD2 product's SB-027 gives the reverse (v2.x at 1.5 V, v3.x \
                         at 1.8 V) -- the odd one: that product's own schematics annotate 1.8 V with the v2.x \
                         strap, and the v3.2E boards run the core rail at 1.5 V [D] (the product catalog's corrections)",
                    ),
                ),
            ],
            chosen: 0,
        },
        testif_lines: Fact::Unknown("no image of a v3.2 product's self-tests is read"),
        genio_float_level: Fact::Unknown("no image of a v3.2 product's self-tests is read"),
    }),
};

/// The geometry of [`NOR_64M_DIE`], four of which are the board's flash; only the size is read.
pub static NOR_64M_GEOMETRY: NorGeometry = NorGeometry {
    title: "64 Mbit NOR (sector map not read)",
    regions: Fact::Unknown("no datasheet of the die is read"),
    total_bytes: Fact::c(0x0080_0000, ROW),
    bank_bytes: Fact::Unknown("no datasheet of the die is read"),
};

/// The NOR die of the parts below.
pub static NOR_64M_DIE: NorDie = NorDie {
    title: "64 Mbit NOR flash die",
    jedec: Fact::Unknown(
        "no identity read yet: the firmware's accept table is in the ISA window, which decrypts (census:dct4 decryption), and is \
         not read",
    ),
    geometry: &NOR_64M_GEOMETRY,
    timing: &TIMING_UNREAD,
};

/// The 64 Mbit NOR part before HWID 8414, whose bulletin says "ST flashes 4347161 replaced by AMD flashes 4347287 …
/// NOT interchangeable".
pub static NOR_64M_ST: MemPackage = MemPackage {
    nokia_code: Fact::Candidates {
        values: &[
            (4_341_569, Ev::c("survey:boards (the parts list, PWB NH4_055)")),
            (
                4_347_161,
                Ev::c("survey:boards (the HWID 8414 bulletin: 'ST flashes 4347161 replaced')"),
            ),
        ],
        chosen: 0,
    },
    desc: Fact::c("64 Mbit NOR flash", ROW),
    vendor_die: Fact::Unknown("the parts list names no vendor part; the HWID 8414 bulletin calls the dies ST's"),
    nor: Some(&NOR_64M_DIE),
    ram: None,
};

/// The 128 Mbit (8M × 16) SDRAM die.
pub static SDRAM_128M: RamDie = RamDie {
    title: "128 Mbit SDRAM die (8M x 16)",
    bytes: Fact::c(0x0100_0000, ROW),
    kind: Fact::c(RamKind::Sdram, ROW),
};

/// SDRAM 4341605, as the parts list fits it.
pub static SDRAM_4341605: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_605, ROW),
    desc: Fact::c("128 Mbit (8Mx16) SDRAM", ROW),
    vendor_die: Fact::Unknown("the parts list names no vendor part"),
    nor: None,
    ram: Some(&SDRAM_128M),
};

/// SDRAM 4347185: the "SDRAM changed" bulletin's replacement for 4341605, "interchangeable".
pub static SDRAM_4347185: MemPackage = MemPackage {
    nokia_code: Fact::c(
        4_347_185,
        "survey:boards (the SDRAM bulletin: 4341605 superseded by 4347185, interchangeable)",
    ),
    desc: Fact::c("128 Mbit (8Mx16) SDRAM", ROW),
    vendor_die: Fact::Unknown("the bulletin names no vendor part"),
    nor: None,
    ram: Some(&SDRAM_128M),
};
