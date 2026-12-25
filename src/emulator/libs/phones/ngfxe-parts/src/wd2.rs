// SPDX-License-Identifier: MPL-2.0

//! The WD2 line's dies (L4): UPP_WD2 v3.2E, TI's TI915T and one Lead3 on one die.
//!
//! Read on the parts list of the product type whose main ASIC is 4377007 (its D370), on that type's builds (the boot
//! code, the cellular software's MDI and DSP start, the register census of the retail build's kernel-side modules and
//! cellular software), and on a retail unit with a probe (the core's identification registers). The v3.2 die and the
//! parts only a sketch fits are the sketches' (`crate::sketches::wd2`). The parts beside the die are in the modules of
//! their kinds.

use ngfxe_desc::soc::upp::TestifLine;
use ngfxe_desc::soc::wd2::Wd2RevFacts;
use ngfxe_desc::{
    CoreFacts, CoreIds, CoreKind, DmaLocalMap, DspBody, DspFacts, DspFlash, DspInterface, DspKind, DspProgramHome,
    DspRamGeometry, DspRole, DspWindow, Endian, Ev, Fact, Lead3MegacellFacts, MaskedU32, PllFormula, RheaMap,
    SiliconRev, SocFacts, SocKind,
};

/// The parts list's row of the die.
const D370: &str = wd2_manual!(
    "02",
    "partslist p. 19: D370 'UPP_WD2-V3.2E F751748B UBGA240', 4377007, footprint PBGA_N241, the only die listed"
);

/// Why the Lead3's shared banks are not recorded.
const BANKS_UNREAD: &str = "no table of banks the MCU and the DSP share is read on this die: the MCU loads the DSP's \
                            large RAM through a window of its own, and DSPMIF's control bits here are not the UPP8M's \
                            bank bits";

/// The Lead3's API RAM: data word `0x6000` (program byte `0xC000`), MCU `0x0C100000`, a 4 KiB page.
const API_RAM: [DspWindow; 1] = [DspWindow {
    dsp: Some(0xC000),
    mcu: 0x0C10_0000,
    bytes: 0x1000,
}];

/// The Lead3's I/O space on the MCU's bus: port `p` at MCU byte `0x0C140000 + 2p`, the UPP8M's rule at this die's
/// base.
const RHEA: RheaMap = RheaMap {
    mcu_base: 0x0C14_0000,
    scale: 2,
    ports: 0x1_0000,
};

/// The flash as the Lead3 reads it: program byte `0xC00000` (data word `0x600000`) is flash 0, MCU `0x00000000`, up to
/// the top of the program space.
const FLASH: DspFlash = DspFlash::Window(DspWindow {
    dsp: Some(0x00C0_0000),
    mcu: 0,
    bytes: 0x0040_0000,
});

/// The DSP's clock from DSPPLL: `13 MHz × mult / (div + 1)`, the UPP8M's formula.
const PLL: PllFormula = PllFormula::RefTimesMultOverDivPlusOne { ref_hz: 13_000_000 };

/// One TESTIF line: (line, GenIO bit, whether the board drives it into the die, the die's pin).
const fn line(line: u8, genio: u8, upp_in: bool, pin: &'static str) -> TestifLine {
    TestifLine {
        line,
        genio,
        upp_in,
        pin,
    }
}

/// The die's TESTIF connection-test lines: which GenIO data bit carries each line, which way, and the die's pin, by its
/// name on the schematics' symbol of D370.
///
/// The cellular software's connection table (`hw_st`, 15 rows) switches lines 0 to 11 at TESTIF `+0x1A` bits 0 to 11
/// and lines 12 to 14 at `+0x1C` bits 0 to 2, where the UPP8M's names `TIFCTLPC` and `TIFCTHPC`; each loop test's
/// `LOOP(drive, sense)` call, through the pin table (PUP's banks, the UPP8M's), drives and senses the UPP8M's GenIO
/// bits: EAR_DATA 0 to 1, TX_IDP 2 to 3, TX_IQ_DP 4 to 5, AUX_DA 6 to 7, SLEEP_X 8 to 9, SIM_CLK and SIM_IO_CTRL 16 to 17
/// with 18 driven. The pins are named by the tests and the symbol; which of lines 12 to 14 carries which of bits 16 to 18
/// is chosen, as on the UPP8M (the SIM tests switch all three together). Lines 10 and 11 are no test's and are left out.
pub static TESTIF_LINES_WD2: [TestifLine; 13] = [
    line(0, 0, false, "EarData"),
    line(1, 1, true, "MicData"),
    line(2, 2, false, "TxID"),
    line(3, 3, true, "RxID"),
    line(4, 4, false, "TxQD"),
    line(5, 5, true, "RxQD"),
    line(6, 6, false, "AuxDa"),
    line(7, 7, true, "UEMInt"),
    line(8, 8, false, "SleepX"),
    line(9, 9, true, "SleepClk"),
    line(12, 16, false, "SIMCLK"),
    line(13, 17, true, "SIMIODa"),
    line(14, 18, false, "SIMIOCTRL"),
];

/// The evidence of [`TESTIF_LINES_WD2`].
const TESTIF_EV: Ev = Ev::d(concat!(
    wd2_builds!(
        "(4.0421.4's hw_st connection table at 0x52AFC71C, 15 rows of TESTIF +0x1A bits 0-11 and +0x1C bits 0-2; the ",
        "loop tests' LOOP(drive, sense) calls at 0x52A874CC-0x52A87CC6 and their pins in the pin table at 0x52AD0054, ",
        "PUP's banks at the UPP8M's offsets) [C:fw]; "
    ),
    wd2_schematics!("sheet A-5"),
    " (D370's pins EarData W10, MicData Y10, TxID W18, RxID W19, TxQD Y21, RxQD W20, AuxDa W21, UEMInt AA21, SleepX ",
    "R14, SleepClk R12, SIMCLK Y15, SIMIODa AA15, SIMIOCTRL Y16) [C:fw]; the pins by the tests' names and the symbol ",
    "[D]; lines 12-14's order among bits 16-18 [S], as the UPP8M's"
));

/// UPP_WD2 v3.2E (D370): TI's TI915T, measured on a retail unit, and one Lead3.
///
/// The die's main id and cache type were read on the unit with `MRC`, whole: TI's part `0x915`, ARMv4T, with the
/// TI925T's caches (16 KiB and 8 KiB, two-way, 16-byte lines). The builds' boot code tests the main id for an
/// ARM926EJ-S's part (`0x926`) and loads that core's control value only for it; this die takes the other branch.
/// Its ASIC id is not read whole: the unit's cellular software finds it above `0x107F` \[C:hw\], so of the two the
/// containers accept the v3 id is chosen \[S\].
pub static UPP_WD2_V3_2E: SiliconRev = SiliconRev {
    id: "upp-wd2-v3.2e",
    title: "UPP_WD2 v3.2E (F751748B; 4377007)",
    soc: SocKind::Wd2,
    marking: Fact::c("F751748B", D370),
    nokia_code: Fact::c(4_377_007, D370),
    process: Fact::Unknown("the parts list's row prints no process"),
    package: Fact::c("UBGA240", D370),
    cores: &[CoreFacts {
        kind: Fact::c(
            CoreKind::Ti915t,
            wd2_unit!(
                "(the main id register read with MRC on the unit: 0x54029152, implementer 0x54 Texas Instruments, ",
                "architecture 2 ARMv4T, part 0x915, revision 2; the unit's CLZ and QADD fault, its ARM and Thumb run) ",
                "[C:hw]; the boot code's core test sends any part but 0x926 down the TI925T's branch (",
                wd2_builds!("the boot code at 0x35D0) [C:fw]")
            ),
        ),
        endian: Fact::c(
            Endian::Le,
            wd2_unit!(
                "(the control register read on the unit, 0x0000327F: B clear, little-endian) [C:hw]; the builds are ",
                "little-endian, the vector table at flash 0 (",
                wd2_builds!("the boot code) [C:fw]")
            ),
        ),
        ids: CoreIds::Cp15 {
            midr: Fact::c(
                MaskedU32::whole(0x5402_9152),
                wd2_unit!("(c0's main id register, read whole with MRC on the unit) [C:hw]"),
            ),
            ctr: Fact::c(
                Some(0x0510_9149),
                wd2_unit!(
                    "(c0's cache type register, read whole with MRC on the unit: I 16 KiB and D 8 KiB, both two-way ",
                    "with 16-byte lines, as the unit's load timings showed) [C:hw]"
                ),
            ),
        },
    }],
    dsps: &[DspFacts {
        id: "dsp",
        kind: Fact::Candidates {
            values: &[
                (
                    DspKind::Lead3,
                    Ev::s(
                        "census:dct4 DSP programs: the program's head (count, first byte, fill) is the UPP builds' \
                         form, not the TIKU builds'; with the MDI in the UPP8M's layout, phase 2+ is chosen [S]",
                    ),
                ),
                (
                    DspKind::Lead3Ph3,
                    Ev::u("prior:work: no document gives this die's Lead3 a phase"),
                ),
            ],
            chosen: 0,
        },
        revision: Fact::Unknown("the Lead3 revision's mapping to a C55x core revision is not known (prior:work)"),
        role: Fact::d(
            DspRole::Cellular,
            wd2_builds!(
                "(the cellular software starts the die's one DSP and runs its MDI against it) [C:fw]; the die's ",
                "only DSP, so the cellular one [D]"
            ),
        ),
        interface: Fact::c(
            DspInterface::Mdi,
            wd2_builds!(
                "(the cellular software's MDI pointer table, in its constant data: the API RAM at 0x0C100000 with the ",
                "UPP8M's offsets, and the doorbell at 0x0C110000) [C:fw]; census:dct4 DSP programs (the interface names ",
                "MDI)"
            ),
        ),
        accelerators: Fact::Unknown("no document lists a hardware accelerator for this die's Lead3; not read"),
        program: Fact::c(
            DspProgramHome::CoreWindow,
            wd2_builds!(
                "(the program at flash 0xA000, the start of the core's enciphered window, 454,624 bytes on the first ",
                "build by the census's rule) [C:fw]; the cellular software copies the program's vector table (256 ",
                "bytes) and the start of its main code section (19,208 bytes on the first build, 19,212 on the last) ",
                "to the DSP's side at 0x0C06FF00 and 0x0C030100 and starts the DSP through DSPMIF; the DSP's own reset ",
                "handler copies the rest from the flash through its own window, by the program's copy table of eight ",
                "records [C:fw]"
            ),
        ),
        rom: Fact::Unknown("no document gives this die's Lead3 a ROM of its own; not read"),
        pll: Fact::d(
            PLL,
            concat!(
                wd2_builds!(
                    "(the cellular software's PLL routine programs DSPPLL with multiplier 12 and divider 0 from every ",
                    "record of its PLL table, through the UPP's field widths) [C:fw]; "
                ),
                wd2_manual!("07", "sysmod p. 10: the DSP at up to 156 MHz from its own DPLL"),
                "; 13 MHz times 12 is 156 MHz by the UPP8M's formula, where a 26 MHz reference would give 312 MHz, past \
                 the part [D]"
            ),
        ),
        body: DspBody::Lead3Megacell(Lead3MegacellFacts {
            internal_ram: Fact::d(
                DspRamGeometry {
                    words: 0x1_0000,
                    daram_words: None,
                },
                wd2_builds!(
                    "(the DSP's reset handler zero-fills and paints data words 0x80-0x3FFF and 0x8000-0xDFFF of page ",
                    "0, skipping the API RAM's, and its copy table places code at words 0xCBBC-0xDDC3) [C:fw]; 64 K ",
                    "words as the UPP8M's Lead3 [D]; the DARAM/SARAM split is not read"
                ),
            ),
            local_map: Fact::d(
                DmaLocalMap::High,
                concat!(
                    wd2_builds!(
                        "(the DSP's DMA driver, its start at program byte 0x800202, takes 0x8000 from the CPU's data ",
                        "word for the local address, with no check) [C:fw]; "
                    ),
                    "survey:wd2-6600 (the next product's program: the same driver at the same place) [C:fw]; ", // not-a-model-name: the survey's id
                    "the driver's map taken as the silicon's, the UPP8M v2.2's [D]"
                ),
            ),
            banks: Fact::Unknown(BANKS_UNREAD),
            bank_moves: Fact::Unknown(BANKS_UNREAD),
            api_ram: Fact::Known(
                &API_RAM,
                Ev::d(wd2_builds!(
                    "(the cellular software's MDI pointer table names the API RAM at MCU 0x0C100000 and the MDI's ",
                    "rings and frame counter at the UPP8M's offsets, within the UPP8M's 0x7F0-byte window, and reaches ",
                    "an indexed area from +0xFE0; the DSP's code writes the m2d tail and d2m head at data words 0x61F5 ",
                    "and 0x61F6 and keeps its frame counter at 0x6328-0x6329, the UPP8M's API words) [C:fw]; ",
                    "survey:tiku-wd2 (the same MDI descriptor on three products' images); the 4 KiB page from the ",
                    "+0xFE0 area, the DSP's data word 0x6000 by the UPP8M's rule (word 0x6000 + byte / 2) [D]"
                )),
            ),
            rhea: Fact::d(
                RHEA,
                wd2_builds!(
                    "(every port the DSP's code reaches outside the megacell's private pages lands on a block of the ",
                    "die's table at 0x0C140000 + 2p: RHEA, DSPMIF, STI, TESTIF, the CTSI and the 2G body's blocks) ",
                    "[C:fw]; the UPP8M's rule at this die's base [D]"
                ),
            ),
            flash: Fact::c(
                FLASH,
                wd2_builds!(
                    "(the DSP's reset handler reads its copy, fill and C runtime tables through data word 0x600000 + ",
                    "flash / 2, and its eight copy records name their sources at program byte 0xC00000 + flash: the ",
                    "first the vector table at flash 0xA002) [C:fw]; its size to the top of the program space, as the ",
                    "UPP8M's window [D]; the register that places it, if any, is not read"
                ),
            ),
        }),
    }],
    facts: SocFacts::Wd2(Wd2RevFacts {
        asic_id: Fact::Candidates {
            values: &[
                (
                    0x1081,
                    Ev::s(concat!(
                        "census:dct4 accepted ASIC ids: the containers of the die's product accept 0x0082 and 0x1081 \
                         [C:fw]; the flashing engine names 0x0082 a v2.x die and 0x1080 a v3.0 die (prior:work), and \
                         this die is v3.2E, so the v3 id is chosen; ",
                        wd2_unit!(
                            "(the cellular software's ROM version byte reads 2 on the unit, which its die-id rule ",
                            "gives only for an id above 0x107F) [C:hw]: the id is above 0x107F and not 0x0082; its ",
                            "exact value, whose bit 0 picks the boot's PLL value, is not read"
                        )
                    )),
                ),
                (
                    0x0082,
                    Ev::s(concat!(
                        "census:dct4 accepted ASIC ids: the other id the containers accept, a v2.x die's \
                         (prior:work); ",
                        wd2_unit!("(the unit's cellular software reads an id above 0x107F) [C:hw]: excluded on a unit")
                    )),
                ),
            ],
            chosen: 0,
        },
        core_mv: Fact::c(
            1500,
            concat!(
                wd2_manual!(
                    "06a",
                    "bb-trouble p. 12: VCOREA 1.5 V measured in service, from N230, the core's own regulator"
                ),
                "; ",
                wd2_manual!("07", "sysmod p. 11: the core fed by a discrete SMPS, no strap")
            ),
        ),
        testif_lines: Fact::Known(&TESTIF_LINES_WD2, TESTIF_EV),
        genio_float_level: Fact::s(1, "survey:boards (the UPP8M's pads pulled up; the same 2G body)"),
    }),
};
