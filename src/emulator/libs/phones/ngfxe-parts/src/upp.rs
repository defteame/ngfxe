// SPDX-License-Identifier: MPL-2.0

//! Silicon revisions of the UPP line (L4), by die marking, with their core, DSP and self-test facts: UPP8M v3.01B2,
//! v3.5 (in the 144-ball and the 173-ball package), v4.3, v2.2 and v1.1, and UPP2M v1.0 and v2, the same blocks with
//! less RAM.
//!
//! The literals name no handset; a board picks one by reference. Facts equal on every die are still written per die:
//! each is measured per die, with its own evidence, and is not a rule of the family.

use ngfxe_desc::soc::upp::{EntryRule, MemWindow, TestifLine, UppRevFacts};
use ngfxe_desc::{
    BankMove, CoreFacts, CoreIds, CoreKind, DmaLocalMap, DspBank, DspBody, DspFacts, DspFlash, DspInterface, DspKind,
    DspProgramHome, DspRamGeometry, DspRole, DspRom, DspWindow, Endian, Ev, Fact, Hwa, Lead3MegacellFacts, PllFormula,
    RheaMap, SiliconRev, SocFacts, SocKind,
};

/// The ARM core of every UPP8M: an ARM7TDMI (rev 4), big-endian BE-32, with no MMU and no CP15 (so no MIDR or cache
/// type register). Measured: 30 images run with no undefined instruction; the service manuals name "ARM7TDMI rev4".
const ARM7TDMI_BE32: CoreFacts = CoreFacts {
    kind: Fact::c(CoreKind::Arm7tdmi, "prior:work (30 images executed)"),
    endian: Fact::c(Endian::Be32, "prior:work (30 images executed)"),
    ids: CoreIds::None,
};

// --- the Lead3: the DSP of every UPP8M --------------------------------------------------------
//
// Measured on six builds: RH-20's 04.08 and 06.34 (v3.01B2 and v3.5) and RM-37's 03.10, 04.10, 04.20 and 04.40 (v2.2).

/// One shared bank: its number (its `DSP_DMIfCtrlR2` ownership bit), the DSP's program byte, the MCU's byte, its size.
const fn bank(number: u8, dsp: u32, mcu: u32, bytes: u32) -> DspBank {
    DspBank {
        number,
        window: DspWindow {
            dsp: Some(dsp),
            mcu,
            bytes,
        },
    }
}

/// The seven banks the MCU and the Lead3 share, from `hw_mdi`'s bank table (rows of MCU window, DSP address and
/// ownership mask for banks 2..8; 0 and 1 are empty). Each bank runs to the next bank in the DSP's space (bank 2 to the
/// end of data page `0x21`, bank 6 to the end of the 32 KiB aperture whose top 256 bytes are the boot window). The
/// table points 256 bytes into banks 3 and 8.
const UPP8M_BANKS: [DspBank; 7] = [
    bank(2, 0x0042_0000, 0x000C_0000, 0x2_0000),
    bank(3, 0x0004_0100, 0x007F_8100, 0x1F00),
    bank(4, 0x0004_2000, 0x007F_A000, 0x2000),
    bank(5, 0x0004_4000, 0x007F_C000, 0x2000),
    bank(6, 0x0004_6000, 0x007F_E000, 0x2000),
    bank(7, 0x0041_0000, 0x000E_0000, 0x1_0000),
    bank(8, 0x0040_0100, 0x000F_0100, 0xFF00),
];

/// The API RAM as the MCU maps it: the MDI's window, showing the DSP's words `0x6000`–`0x63F7` (program bytes
/// `0xC000`–`0xC7EF`) in the first layout, and the second window the firmware declares, whose relation to the first is
/// \[S\]. The machine sizes the MDI's window to the build's DSP program's layout (`ngfxe_desc::DspProgram::mailbox`).
const UPP8M_API_RAM: [DspWindow; 2] = [
    DspWindow {
        dsp: Some(0xC000),
        mcu: 0x0500_0000,
        bytes: 0x7F0,
    },
    DspWindow {
        dsp: None,
        mcu: 0x0510_0000,
        bytes: 0x1000,
    },
];

/// The MCU's bank decode moves bank 8 to bank 2's window while banks 2 and 7 are both the DSP's.
const UPP8M_BANK_MOVES: [BankMove; 1] = [BankMove {
    bank: 8,
    to: 2,
    while_dsp_holds: &[2, 7],
}];

/// The bank move's evidence, every die.
const BANK_MOVES_EV: &str = "survey:dsp: hw_mdi's bank function returns bank 8's MCU window at 0x000C0100, \
                             bank 2's, instead of 0x000F0100 while banks 2 and 7 are both the DSP's [C: its own \
                             branch]; survey:dsp: the MIDI player writes its song there for the DSP to read \
                             from bank 8 [C]; the silicon shows bank 8 there [D: bank 2 holds the DSP's relocated \
                             vectors at MCU 0x000C0100 and its largest code section, survey:dsp, which a song \
                             would overwrite]; what the rest of bank 2's window and bank 8's own show meanwhile [U] \
                             (survey:dsp)";

/// The API RAM's evidence, every die.
const API_RAM_EV: &str = "the delta register's L3-MEM-API (survey:dsp): the MDI's 250-word rings are circular \
                          buffers at DSP words 0x6000 and 0x60FA, the DSP writes exactly the two cursors the MCU's \
                          layout gives it and its frame counter where the MCU reads it, on all six builds [D: DSP word \
                          0x6000 + w is MCU byte 0x05000000 + 2w]; the Lead3 running in the machine (survey:dsp) posts its first d2m record through the ring at word 0x60FA and moves its \
                          head at word 0x61F6, the MCU's 0x050003EC, past it on all six builds [C: its writes, a whole \
                          record as the MDI tap decodes it; the MCU taking one is another trial's]; the MCU's window 0x7F0 \
                          bytes (survey:boards) [D] in the first layout -- a DSP program's MDI layout sizes it \
                          (the later DSP generation's cells reach +0x898, its window 0x9E4: survey:dossiers; the window is the layout's), the silicon's size [U]; the second \
                          window 0x05100000 declared by 30 of 30 images (survey:boards) [C], 4 KiB as modelled \
                          [S], the same RAM as the first [S] (design:architecture, survey:dsp), what the DSP sees \
                          there [U]";

/// The RHEA bus: DSP I/O port `p` is MCU byte `0x06000000 + 2p`, 64 K ports.
const UPP8M_RHEA: RheaMap = RheaMap {
    mcu_base: 0x0600_0000,
    scale: 2,
    ports: 0x1_0000,
};

/// The RHEA bus's evidence, every die.
const RHEA_EV: &str = "survey:dsp (one RHEA bus in Nokia's UPP block diagram [C]; TI's OMAP5910 maps DSP \
                       peripherals at twice their word offsets [C:doc]); survey:dsp: o = 2p joins 143 of the 151 \
                       ports the reached code addresses to the UPP8M's declared blocks on all six builds, the other 8 \
                       lie in the megacell's private pages 0x0800-0x3800 [C]";

/// The NOR as the Lead3 executes it in place, one constant window: program byte `0x800000` is MCU `0x01000000` (data
/// word `0x400000`), up to the top of the 24-bit program space.
const UPP8M_FLASH: DspFlash = DspFlash::Window(DspWindow {
    dsp: Some(0x0080_0000),
    mcu: 0x0100_0000,
    bytes: 0x0080_0000,
});

/// The flash window's evidence, every die.
const FLASH_EV: &str = "the delta register's L3-MEM-VIEWS (survey:dsp): the reset handler, the vectors and every \
                        table read through program byte 0x800000 + (flash - 0x01000000) and data word 0x400000 + \
                        (flash - 0x01000000) / 2 on all six builds [C]; its size to the top of the program space [D]; \
                        EBUSC's EBCDFPAOR and EBCDFDAOR, never written by the MCU, the likely translation [D] \
                        (survey:dsp)";

/// The DSP's clock from DSPPLL: `13 MHz × mult / (div + 1)`.
const UPP8M_PLL: PllFormula = PllFormula::RefTimesMultOverDivPlusOne { ref_hz: 13_000_000 };

/// The clock formula's evidence, every die.
const PLL_EV: &str = "survey:dsp: the one simple formula through both documented DSPPLL end points (0.25 and \
                      31) [D]; the firmware programs (10,0), 130 MHz, or (9,0), 117 MHz, for two Intel flash families \
                      [C]; which one this die's builds program is not settled";

/// The Lead3's on-chip RAM: 64 K words by the image's use \[D\]; the silicon's size and its DARAM/SARAM split \[U\].
const LEAD3_RAM: Fact<DspRamGeometry> = Fact::u(
    DspRamGeometry {
        words: 0x1_0000,
        daram_words: None,
    },
    "the delta register's L3-MEM-INTERNAL (survey:dsp): the reset handler's zero-fill and paint cover data words \
     0x80-0xFFFF of page 0 but the API RAM's words, and the code sections run at those words' program bytes, on all \
     six builds [D]; the silicon's size and its DARAM/SARAM split [U] (a later Lead3 has 32 KB DARAM + 128 KB SARAM, \
     prior:work)",
);

/// The Lead3's core, every die: TI LEAD3 phase 2+ (C55x class); its revision in TI's C55x numbering is not known.
const LEAD3_KIND: Fact<DspKind> = Fact::c(DspKind::Lead3, "prior:work");

/// The Lead3's id on a UPP8M, the die's only DSP.
const UPP8M_DSP_ID: &str = "dsp";

/// Which DSP the UPP8M's Lead3 is: the cellular one, every die.
const UPP8M_DSP_ROLE: DspRole = DspRole::Cellular;

/// The role's evidence: the radio's blocks are the Lead3's.
const UPP8M_DSP_ROLE_EV: &str = "survey:dsp: the ports the DSP's reached code addresses lie in the \
                                            UPP8M's declared blocks on all six builds, the RF interface (MFI) and the \
                                            CTSI among them [C]; survey:dsp: it answers the MCU behind the MDI \
                                            [C]; the die's only DSP, so the radio's blocks are its -- the cellular one -- \
                                            and the tones, the tunes and the speech are its too [D]";

/// The megacell's hardware accelerators: not read on any UPP8M.
const UPP8M_DSP_HWA: Fact<&'static [Hwa]> = Fact::Unknown(
    "no document lists a hardware accelerator for a UPP8M's Lead3 (prior:work), and the C55x video accelerators \
     are an option of each megacell, not of the core type (prior:work: a later die's DSPs carry two); what this \
     die's megacell carries is not read",
);

/// Where the Lead3's program lives, every die: in the MCU's image, which the DSP executes in place.
const UPP8M_DSP_PROGRAM: DspProgramHome = DspProgramHome::McuImage;

/// The program home's evidence, every die.
const PROGRAM_EV: &str = "survey:dsp: a DCT-4 MCU image holds its Lead3's program from flash 0x104, the \
                          byte after the boot ROM's branch, to the byte before the MCU's entry, and the die's one \
                          Lead3 runs that region's reset handler, on all six builds [C]; survey:dsp \
                          L3-MEM-VIEWS: it reads its vectors and tables there through its flash window [C]";

/// The ROM beside a UPP8M's Lead3: none is named.
const UPP8M_DSP_ROM: Fact<DspRom> = Fact::Unknown(
    "no document and no image names a ROM beside a UPP8M's Lead3: its reset handler, its vectors and its tables are \
     the MCU image's, read through its flash window on all six builds (survey:dsp \
     L3-MEM-VIEWS), so its program needs none [D]; whether the megacell carries one is not read",
);

/// The DSP of the v3 dies (v3.01B2 and v3.5): measured on the two RH-20 builds, which run on both.
const LEAD3_V3: DspFacts = DspFacts {
    id: UPP8M_DSP_ID,
    kind: LEAD3_KIND,
    revision: Fact::Unknown("the Lead3 revision's mapping to a C55x core revision is not known (prior:work)"),
    role: Fact::d(UPP8M_DSP_ROLE, UPP8M_DSP_ROLE_EV),
    interface: Fact::c(
        DspInterface::Mdi,
        "survey:dsp (the MDI's rings and cursors, in the DSP's own code on the 04.08 and 06.34 builds); \
         survey:dsp (the interrupts 0x405/0x406); survey:dsp (MADI is other products')",
    ),
    accelerators: UPP8M_DSP_HWA,
    program: Fact::c(UPP8M_DSP_PROGRAM, PROGRAM_EV),
    rom: UPP8M_DSP_ROM,
    pll: Fact::d(UPP8M_PLL, PLL_EV),
    body: DspBody::Lead3Megacell(Lead3MegacellFacts {
        internal_ram: LEAD3_RAM,
        local_map: Fact::d(
            DmaLocalMap::AroundApi,
            "survey:dsp: the 04.08 build's DMA driver forms a channel's local address around the API RAM -- the \
             CPU's data words 0x4000-0x5FFF at local 0x0000-0x1FFF, 0x7000-0xFFFF at 0x2000-0xAFFF -- and refuses the \
             rest (0x4202E7-0x420319) [C]; the driver's map taken as the silicon's, on the two builds of the v3 dies, \
             which run on both [D]",
        ),
        banks: Fact::Known(
            &UPP8M_BANKS,
            Ev::c(
                "survey:dsp (hw_mdi's bank table, 04.08 flash 0x016C543C: rows of MCU window, DSP address, mask \
                 for banks 0-8, 0 and 1 empty); the same rows on 06.34 at 0x016F56D8, read on the die \
                 (survey:dsp) [C]; the DSP's own use of those pages, the delta register's L3-MEM-INTERNAL \
                 (survey:dsp) [C]; sizes to the next bank in the DSP's space [D]; bank 8's MCU window is \
                 0x000C0100 instead while banks 2 and 7 are both the DSP's (the bank function's own branch, \
                 survey:dsp) [C]; whether the silicon keeps a master out of a bank it does not own [U] \
                 (survey:boards)",
            ),
        ),
        bank_moves: Fact::Known(&UPP8M_BANK_MOVES, Ev::d(BANK_MOVES_EV)),
        api_ram: Fact::Known(&UPP8M_API_RAM, Ev::d(API_RAM_EV)),
        rhea: Fact::d(UPP8M_RHEA, RHEA_EV),
        flash: Fact::c(UPP8M_FLASH, FLASH_EV),
    }),
};

/// The DSP of the v2.2 die: measured on the four RM-37 builds.
const LEAD3_V2_2: DspFacts = DspFacts {
    id: UPP8M_DSP_ID,
    kind: LEAD3_KIND,
    revision: Fact::Unknown("the Lead3 revision's mapping to a C55x core revision is not known (prior:work)"),
    role: Fact::d(UPP8M_DSP_ROLE, UPP8M_DSP_ROLE_EV),
    interface: Fact::c(
        DspInterface::Mdi,
        "survey:dsp (the MDI's rings and cursors, in the DSP's own code on the 03.10, 04.10, 04.20 and 04.40 \
         builds); survey:dsp (the interrupts 0x405/0x406); survey:dsp (MADI is other products')",
    ),
    accelerators: UPP8M_DSP_HWA,
    program: Fact::c(UPP8M_DSP_PROGRAM, PROGRAM_EV),
    rom: UPP8M_DSP_ROM,
    pll: Fact::d(UPP8M_PLL, PLL_EV),
    body: DspBody::Lead3Megacell(Lead3MegacellFacts {
        internal_ram: LEAD3_RAM,
        local_map: Fact::d(
            DmaLocalMap::High,
            "survey:dsp: the 03.10 build's DMA driver forms the local address as w - 0x8000 with no check \
             (0x4202F1) [C]; the driver's map taken as the silicon's [D] -- read by the v3 dies' map, the enhanced \
             full rate's 5,379-word transfer to local 0x1FF0 ran over the API RAM's rings [C: the machine's runs]",
        ),
        banks: Fact::Known(
            &UPP8M_BANKS,
            Ev::c(
                "survey:dsp (hw_mdi's bank function on 03.10: the same hand-over, with 0x18FC); the table's rows \
                 read on the dies (survey:dsp): 03.10 at flash 0x015CD0CC, 04.10 0x015D1BD4, \
                 04.20 0x015D4BE8, 04.40 0x015D4B28, equal to 04.08's and 06.34's row for row [C]; the DSP's own use \
                 of pages 2, 0x20 and 0x21, the delta register's L3-MEM-INTERNAL (survey:dsp) [C]; sizes to the next \
                 bank in the DSP's space [D]; bank 8's MCU window is 0x000C0100 instead while banks 2 and 7 are both \
                 the DSP's (survey:dsp) [C]; whether the silicon keeps a master out of a bank it does not own [U] \
                 (survey:boards)",
            ),
        ),
        bank_moves: Fact::Known(&UPP8M_BANK_MOVES, Ev::d(BANK_MOVES_EV)),
        api_ram: Fact::Known(&UPP8M_API_RAM, Ev::d(API_RAM_EV)),
        rhea: Fact::d(UPP8M_RHEA, RHEA_EV),
        flash: Fact::c(UPP8M_FLASH, FLASH_EV),
    }),
};

/// One TESTIF line: (line, GenIO bit, whether the board drives it into the UPP, the UPP pin).
const fn line(line: u8, genio: u8, upp_in: bool, pin: &'static str) -> TestifLine {
    TestifLine {
        line,
        genio,
        upp_in,
        pin,
    }
}

/// The TESTIF connection-test lines: which GenIO data bit carries each line and which UPP pin it is. Shared by every
/// UPP8M die (the same table drives the same tests on v3.01B2, v3.5 and v2.2) and by TIKUEDGE v1.11.
///
/// Measured on the firmware's connection table (04.08 flash `0x016CC040` = 06.34 `0x01701DDC`, 15 rows;
/// byte-identical in the v2.2 image 03.10 at `0x015D6100`). The line ↔ GenIO pairing and the direction are derived
/// from every loop test's `LOOP(drive, sense)` call; the pin identity from the test names, Nokia's fault-finding pairs
/// and the schematic's ball list. Lines 10 and 11 are unused by this firmware and left out. Which of lines 12/13/14 is
/// which GenIO bit is \[S\] (the SIM tests set all three together).
pub static TESTIF_LINES_UPP8M: [TestifLine; 13] = [
    line(0, 0, false, "EARDATA"),
    line(1, 1, true, "MICDATA"),
    line(2, 2, false, "TXID"),
    line(3, 3, true, "RXID"),
    line(4, 4, false, "TXQD"),
    line(5, 5, true, "RXQD"),
    line(6, 6, false, "AUXDA"),
    line(7, 7, true, "UEMINT"),
    line(8, 8, false, "SLEEPX"),
    line(9, 9, true, "SLEEPCLK"),
    line(12, 16, false, "GENIO29"),
    line(13, 17, true, "GENIO31"),
    line(14, 18, false, "GENIO30"),
];

const TESTIF_EV: Ev = Ev::d("survey:boards (table [C], line-GenIO pairing [D], lines 12-14 order [S])");

/// The GenIO pins the PUP addresses: three banks of sixteen, GenIO 0..47.
const GENIO_PINS: Fact<u8> = Fact::d(48, "survey:boards (three 16-bit banks)");

/// The level an input pad reads with nothing driving it: pulled up.
const GENIO_FLOAT_HIGH: Fact<u8> = Fact::s(1, "survey:boards");

/// The flash chip select: CS0 at `0x01000000` on every UPP8M the corpus holds.
const FLASH_CS0: Fact<u32> = Fact::c(0x0100_0000, "survey:boards (v2.2, v3.01, v3.5, v4.2E: 30 images)");

/// The boot ROM's reset branch: the always-condition ARM `B` at `0x01000100`, the PC 8 ahead.
const ENTRY: Fact<EntryRule> = Fact::c(
    EntryRule {
        branch_at: 0x0100_0100,
        pc_at_branch: 0x0100_0108,
    },
    "survey:boards (30/30 images)",
);

/// The DSP window the firmware uses as RAM: the die's \[D\]; what the DSP sees there is \[U\].
const DSP_WINDOW: Fact<MemWindow> = Fact::d(
    MemWindow {
        base: 0x007F_FF00,
        bytes: 0x100,
    },
    "survey:boards (used as RAM by the 04.08 and 06.34 builds; what the DSP sees there [U])",
);

/// The 1 MiB PDRAM at `0`.
const PDRAM_1MIB: MemWindow = MemWindow {
    base: 0,
    bytes: 0x0010_0000,
};

/// UPP8M v3.01B2.
pub static UPP8M_V3_01B2: SiliconRev = SiliconRev {
    id: "upp8m-v3.01b2",
    title: "UPP8M v3.01B2 (F751542A, C035; 4375017)",
    soc: SocKind::Upp,
    marking: Fact::c("F751542A", "prior:work (bulletins SB-012, SB-017)"),
    nokia_code: Fact::c(4_375_017, "prior:work"),
    process: Fact::c("C035", "prior:work"),
    package: Fact::c("UBGA144", "prior:work"),
    cores: &[ARM7TDMI_BE32],
    dsps: &[LEAD3_V3],
    facts: SocFacts::Upp(UppRevFacts {
        // The v3 pair is 0x1131 for v3.0 to v3.1 and 0x1130 for v3.4 and v3.5, by the releases' accepted-id lists
        // (the containers' 0xD4 token) [C:fw]: the three 2003 releases written for v3.01 dies list 0x1131 alone among
        // the v3 ids (the 6200's 3.10 of 12-05-03 and 3.11 of 16-09-03 on UPP8M V3.01 4370935, the 3300b's 3.07 of
        // 02-07-03 on this die), and 0x1130 first appears in the 6220's a4.07 of 10-10-03, as the v3.5 boards came.
        // Within each version pair the first silicon ends in 1 and its fix in 0, as 0x0121 and 0x0120 do. Both v3 ids
        // pass 04.08's family gate `(id & 0x0FF0) in {0x120, 0x130, 0x140}` (0x01357604) and its major/minor gate
        // (major 3, minor < 4 at 0x0139456E). Never 0x1120: it fails the major gate and takes the v2 errata branch.
        asic_id: Fact::c(
            0x1131,
            "census:dct4 (the three 2003 releases written for v3.01 dies list 0x1131 alone among the v3 ids, one of \
             them on this die; their products' later releases add 0x1130); survey:boards (both v3 ids pass the \
             04.08 gates)",
        ),
        pdram: Fact::c(
            PDRAM_1MIB,
            "survey:boards (\"8Mbit (512 x 16bit) PDRAM is integrated\": the service manual p36)",
        ),
        dsp_window: DSP_WINDOW,
        flash_cs0: FLASH_CS0,
        flash_raw_alias: Fact::c(
            0x0900_0000,
            "survey:boards (the 04.08 and 06.34 builds read raw header bytes through it at \
             0x0900003A; the flash driver's bank table 0x016BACE4)",
        ),
        entry: ENTRY,
        genio_pins: GENIO_PINS,
        genio_float_level: GENIO_FLOAT_HIGH,
        testif_lines: Fact::Known(&TESTIF_LINES_UPP8M, TESTIF_EV),
        boot_rom_thumb_return: None,
        boot_rom_status: None,
        timer_start_on_reload: None,
        codec_enabled_at_reset: None,
        api_ram_bytes: None,
        dsp_fast_return: None,
        mcu_sound: None,
    }),
};

/// UPP8M v3.5: the same base die as v3.01B2 (the marking's suffix letter is the revision).
pub static UPP8M_V3_5: SiliconRev = SiliconRev {
    id: "upp8m-v3.5",
    title: "UPP8M v3.5 (F751542I, C035; 4375019)",
    soc: SocKind::Upp,
    marking: Fact::c("F751542I", "prior:work (bulletin SB-012; a v3.5 product's parts list)"),
    nokia_code: Fact::c(4_375_019, "prior:work"),
    process: Fact::c("C035", "prior:work"),
    package: Fact::c("UBGA144", "prior:work (\"UPP8M V3.5 F751542I UBGA144\")"),
    cores: &[ARM7TDMI_BE32],
    dsps: &[LEAD3_V3],
    facts: SocFacts::Upp(UppRevFacts {
        // The flash files written onto v3.5 boards list only 0x1130 and 0x1131 as v3 ids in their 0xD4 token, and
        // 0x1131 is v3.0 to v3.1's (`UPP8M_V3_01B2`), so a v3.5 die answers 0x1130 [D]: the id that first appears in
        // October 2003, as the v3.5 boards came. One read of DSPMIF+0x00 on a unit would confirm it.
        asic_id: Fact::d(
            0x1130,
            "census:dct4 (0x1131 is v3.0 to v3.1's by the 2003 releases written for v3.01 dies; 0x1130 first appears \
             in a release of 10-10-03, and every later v3 release lists both); survey:boards (the 0xD4 lists of two \
             builds written onto v3.5 boards)",
        ),
        pdram: Fact::c(
            PDRAM_1MIB,
            "survey:boards (a v3.5 product's system module manual: \"8Mbit (512k x 16bit) PDRAM is \
             integrated\")",
        ),
        dsp_window: DSP_WINDOW,
        flash_cs0: Fact::c(0x0100_0000, "survey:boards (the v3.5 images of the corpus)"),
        flash_raw_alias: Fact::d(
            0x0900_0000,
            "survey:boards (the 04.08 and 06.34 builds read through it and run on this \
             die, no bulletin saying otherwise)",
        ),
        entry: Fact::c(
            EntryRule {
                branch_at: 0x0100_0100,
                pc_at_branch: 0x0100_0108,
            },
            "survey:boards (the v3.5 images of the corpus)",
        ),
        genio_pins: GENIO_PINS,
        genio_float_level: GENIO_FLOAT_HIGH,
        testif_lines: Fact::Known(&TESTIF_LINES_UPP8M, TESTIF_EV),
        boot_rom_thumb_return: None,
        boot_rom_status: None,
        timer_start_on_reload: None,
        codec_enabled_at_reset: None,
        api_ram_bytes: None,
        dsp_fast_return: None,
        mcu_sound: None,
    }),
};

/// UPP8M v3.5 LF in the 144-ball package: [`UPP8M_V3_5`] made without lead, with its marking and its ball count, under a
/// code of its own. The 7710's modem has it; its images are written for the same ids as other v3.5 boards'.
pub static UPP8M_V3_5_LF: SiliconRev = SiliconRev {
    id: "upp8m-v3.5-lf",
    title: "UPP8M v3.5 LF (F751542I, C035, UBGA144; 4377009)",
    marking: Fact::c("F751542I", ape_touch_manual!("02", "partslist p. 17")),
    nokia_code: Fact::c(4_377_009, UPP8M_V3_5_LF_SPARE),
    process: Fact::c("C035", UPP8M_V3_5_LF_SPARE),
    package: Fact::c("UBGA144", UPP8M_V3_5_LF_SPARE),
    ..UPP8M_V3_5
};
const UPP8M_V3_5_LF_SPARE: &str = ape_touch_spares!("('UPP8M V3.5 LF C035 12x12 UBGA144')");

/// UPP8M v3.5 LF in the 173-ball package (PBGA_N173): the die of [`UPP8M_V3_5`] in another package, under its own code;
/// the boards that fit the two are measured apart. Its id names the package, as `upp8m-v3.5` is the UBGA144 literal's
/// (hashed and frozen). The 9500 Communicator's modem die is the same part, so its sketch fits this literal too.
///
/// What the package changes, as read: nothing in the GenIO map. The GenIO pin table (46 rows) and its five bank tables
/// have one digest on both packages' builds (RH-20 04.08, 06.34; RH-37 04.94, 06.22, NPL-5 3.17, RM-30 03.52), and
/// RH-37's `hw_st` connection table is the 6220's byte for byte. The floating level is v3.5's, borrowed.
pub static UPP8M_V3_5_PBGA173: SiliconRev = SiliconRev {
    id: "upp8m-v3.5-pbga173",
    title: "UPP8M v3.5 LF (F751542I, C035, PBGA173; 4371105)",
    soc: SocKind::Upp,
    marking: Fact::d(
        "F751542I",
        "prior:work: v3.5 and v3.5 LF share F751542I; the parts lists of the boards that fit 4371105 print a \
         description, no marking (survey:dossiers)",
    ),
    nokia_code: Fact::c(
        4_371_105,
        "survey:dossiers (the catalog's silicon.main_asic cells: D2800, the parts list p.15)",
    ),
    process: Fact::c("C035", "survey:dossiers (\"UPP8M V3.5 LF C035 173GPH\")"),
    package: Fact::c("PBGA173", "survey:dossiers (the parts list's PBGA_N173, \"173GPH\")"),
    cores: &[ARM7TDMI_BE32],
    // v3.5's Lead3: the later DSP generation's programs (RH-37 03.30, 04.94, 06.22) run on these facts to registration
    // [C:run]
    dsps: &[LEAD3_V3],
    facts: SocFacts::Upp(UppRevFacts {
        // v3.5's id, the same die in another package. RH-37's containers accept 1130 1131 2140-2143 (06.22 also 3160
        // 3161, 03.30 also 0120 1120) [C:fw]; 06.22's own id table lists 0x1131 and not 0x1130, so on 0x1130 it
        // skips the one supply write it makes for its id, which its walk allows [C:fw].
        asic_id: Fact::d(
            0x1130,
            "the 144-ball v3.5's (survey:boards), the same die; survey:dossiers (the 0xD4 lists of the builds \
             written onto these boards accept both v3 ids)",
        ),
        pdram: Fact::d(
            PDRAM_1MIB,
            "survey:boards (v3.5's 1 MiB), the same die; survey:dossiers (the system module chapter: \"8 Mbit \
             SRAM (PDRAM) inside UPP\", the catalog's memory.ram cell)",
        ),
        dsp_window: DSP_WINDOW,
        flash_cs0: Fact::c(
            0x0100_0000,
            "survey:dossiers (the board's images, their window and permanent memory read at their flash \
             addresses from 0x01000000)",
        ),
        flash_raw_alias: Fact::c(
            0x0900_0000,
            "survey:dossiers (the board's firmware read its permanent memory at 982 offsets through the raw \
             alias in the run)",
        ),
        entry: ENTRY,
        genio_pins: Fact::d(
            48,
            "survey:dossiers: the firmware's GenIO pin table and its five bank tables, one digest on the 144-ball \
             and the 173-ball builds, address the PUP's three 16-bit banks (survey:boards) as on the \
             UBGA144 part [C:run, D]",
        ),
        genio_float_level: Fact::s(
            1,
            "survey:boards (v3.5's pull-up), borrowed: the same die; the board's builds run to their idle \
             screen and register on it (survey:dossiers), which contradicts nothing and measures nothing",
        ),
        testif_lines: Fact::Known(
            &TESTIF_LINES_UPP8M,
            Ev::d(
                "survey:dossiers (the board's hw_st connection table, 15 rows, and the function table after \
                 it byte-identical to the 144-ball reference build's in the four builds the note reads); \
                 survey:boards (the pairing [D], lines 12-14's order [S])",
            ),
        ),
        boot_rom_thumb_return: None,
        boot_rom_status: None,
        timer_start_on_reload: None,
        codec_enabled_at_reset: None,
        api_ram_bytes: None,
        dsp_fast_return: None,
        mcu_sound: None,
    }),
};

/// UPP8M v4.3 in the 173-ball package: the die after v3.5 on boards of the same build, on v3.5's blocks and Lead3.
///
/// What is the same, as read: the firmware written for it holds v3.5's GenIO pin table, self-test connection table and
/// hardware block table byte for byte, and its releases list both v3 ids beside the v4 ones, so one image serves both
/// dies \[C:fw\]. What differs, as read: the id. The wiring of a block no build reads differently is v3.5's, borrowed.
pub static UPP8M_V4_3_PBGA173: SiliconRev = SiliconRev {
    id: "upp8m-v4.3-pbga173",
    title: "UPP8M v4.3 (UPP8430E, PBGA173)",
    soc: SocKind::Upp,
    marking: Fact::c(
        "UPP8430E",
        "doc:Service Schematics 2.0 (2005-02-11), p.9: the board's photo, D2800",
    ),
    nokia_code: Fact::Unknown("the parts list that fits it prints no code column"),
    process: Fact::Unknown("no document read names it"),
    package: Fact::c(
        "PBGA173",
        "doc:L3 L4 Issue 1 2005-01, parts list p.18: D2800 UPP8M V4.3, PBGA_N173",
    ),
    cores: &[ARM7TDMI_BE32],
    // v3.5's Lead3: the later DSP generation's program runs on these facts
    dsps: &[LEAD3_V3],
    facts: SocFacts::Upp(UppRevFacts {
        // Every build written for the die holds one table of ids, each with the core's supply setting it wants: 0x2141,
        // 0x2140 and 0x2142 are its v4 ids, all on one setting that no v3 id has [C:fw]. Nokia's service software names
        // them v4.0, v4.1, and v4.2 or v4.3. 0x2143 stands in the containers' lists alone. A read of DSPMIF+0x00 on a
        // unit would settle it.
        asic_id: Fact::d(
            0x2142,
            "census:dct4 (the releases for boards that fit the v4 dies list 2140 to 2143 beside the v3 ids); \
             survey:boards (the builds' own table of ids knows three v4 ids, 2141, 2140 and 2142, and Nokia's service \
             software names the third v4.2 or v4.3); the parts list and the board's photo name this die v4.3",
        ),
        pdram: Fact::c(
            PDRAM_1MIB,
            "doc:L3 L4 Issue 1 2005-01, system module p.16: 8 Mbit of SRAM inside the UPP",
        ),
        dsp_window: DSP_WINDOW,
        flash_cs0: FLASH_CS0,
        flash_raw_alias: Fact::d(
            0x0900_0000,
            "survey:boards (v3.5's: its images read through it, and one image serves both dies)",
        ),
        entry: ENTRY,
        genio_pins: Fact::d(
            48,
            "survey:boards (the firmware's GenIO pin table and its five bank tables are v3.5's, one digest on both \
             dies' builds)",
        ),
        genio_float_level: Fact::s(1, "survey:boards (v3.5's pull-up), borrowed"),
        testif_lines: Fact::Known(
            &TESTIF_LINES_UPP8M,
            Ev::d(
                "survey:boards (the self-test's connection table and function table, 288 bytes, byte-identical to the \
                 v3.5 builds' in the seven images read that were written for this die)",
            ),
        ),
        boot_rom_thumb_return: None,
        boot_rom_status: None,
        timer_start_on_reload: None,
        codec_enabled_at_reset: None,
        api_ram_bytes: None,
        dsp_fast_return: None,
        mcu_sound: None,
    }),
};

/// UPP8M v2.2 (it also ships as 4370931, a code printed against both v2.2 and v2.6).
pub static UPP8M_V2_2: SiliconRev = SiliconRev {
    id: "upp8m-v2.2",
    title: "UPP8M v2.2 (F751986B, C035; 4370873)",
    soc: SocKind::Upp,
    marking: Fact::c("F751986B", "prior:work (a v2.2 product's parts list, A90 p9)"),
    nokia_code: Fact::c(4_370_873, "prior:work"),
    process: Fact::c("C035", "prior:work"),
    package: Fact::c("UBGA144", "prior:work"),
    cores: &[ARM7TDMI_BE32],
    dsps: &[LEAD3_V2_2],
    facts: SocFacts::Upp(UppRevFacts {
        // The .fls containers of the corpus's two v2.2 products list only 0120 1120 in their 0xD4 token, and the 03.10
        // image keeps the family gate with no major/minor gate [C]. 0x0120 is the v1 dies' id, the fix of the pair
        // whose first silicon is 0x0121 (each version pair's first silicon ends in 1, as v3's 0x1131 does), and the
        // v1.1 phone's 2002 releases list 0121 0120 1120 [C:fw]; so v2.2 answers 0x1120 [D]. Nothing 03.10 executes
        // tells them apart.
        asic_id: Fact::d(
            0x1120,
            "survey:boards (the v2 class: 0x0121 and 0x0120 are the v1 pair, 0x1131 and 0x1130 the v3 pair, by the \
             releases' 0xD4 lists, census:dct4)",
        ),
        pdram: Fact::s(
            PDRAM_1MIB,
            "survey:boards (the service manual gives no figure; \"UPP8M\" names the 8 Mbit; 03.10 runs in it \
             touching nothing outside)",
        ),
        dsp_window: DSP_WINDOW,
        flash_cs0: FLASH_CS0,
        flash_raw_alias: Fact::d(
            0x0900_0000,
            "survey:boards (the memory map is the v3 one: 03.10 boots and runs its self-tests with it)",
        ),
        entry: ENTRY,
        genio_pins: GENIO_PINS,
        genio_float_level: GENIO_FLOAT_HIGH,
        testif_lines: Fact::Known(&TESTIF_LINES_UPP8M, TESTIF_EV),
        boot_rom_thumb_return: None,
        boot_rom_status: None,
        timer_start_on_reload: None,
        codec_enabled_at_reset: None,
        api_ram_bytes: None,
        dsp_fast_return: None,
        mcu_sound: None,
    }),
};

const EARLY_UPP: &str = "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up";

const LEAD3_V1_1: DspFacts = DspFacts {
    interface: Fact::c(DspInterface::Mdi, EARLY_UPP),
    ..LEAD3_V2_2
};

/// UPP8M v1.1, the early 144-ball revision.
pub static UPP8M_V1_1: SiliconRev = SiliconRev {
    id: "upp8m-v1.1",
    title: "UPP8M v1.1 (F741987A C05; 4370815)",
    soc: SocKind::Upp,
    marking: Fact::c("F741987A C05", EARLY_UPP),
    nokia_code: Fact::c(4_370_815, EARLY_UPP),
    process: Fact::Unknown("the parts list specifies the marking, not the process"),
    package: Fact::c("UBGA144", EARLY_UPP),
    cores: &[ARM7TDMI_BE32],
    dsps: &[LEAD3_V1_1],
    facts: SocFacts::Upp(UppRevFacts {
        asic_id: Fact::s(0x0120, EARLY_UPP),
        pdram: Fact::d(PDRAM_1MIB, EARLY_UPP),
        dsp_window: Fact::s(
            MemWindow {
                base: 0x007F_FF00,
                bytes: 0x100,
            },
            EARLY_UPP,
        ),
        flash_cs0: Fact::c(0x0100_0000, EARLY_UPP),
        flash_raw_alias: Fact::c(0x0900_0000, EARLY_UPP),
        entry: Fact::c(
            EntryRule {
                branch_at: 0x0100_0100,
                pc_at_branch: 0x0100_0108,
            },
            EARLY_UPP,
        ),
        genio_pins: Fact::s(48, EARLY_UPP),
        genio_float_level: Fact::s(1, EARLY_UPP),
        testif_lines: Fact::s(&TESTIF_LINES_UPP8M, EARLY_UPP),
        boot_rom_thumb_return: Some(Fact::d(true, EARLY_UPP)),
        boot_rom_status: None,
        timer_start_on_reload: Some(Fact::s(true, EARLY_UPP)),
        codec_enabled_at_reset: Some(Fact::d(
            true,
            "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up (UIF audio frames in the 06.04 startup tone)",
        )),
        api_ram_bytes: Some(Fact::d(0x1000, EARLY_UPP)),
        dsp_fast_return: None,
        mcu_sound: None,
    }),
};

// --- the UPP2M: the UPP8M's blocks with less RAM -------------------------------------------------
//
// Read in the 2300's builds (05.60, 06.64, 08.11; 07.36 of its sister type) and in Nokia's documents. One build serves
// both dies: the product's later boards fit v2, from 06.64 on.

/// The UPP2M's ARM core, as [`ARM7TDMI_BE32`]: no document names it, so it is derived from the images.
const UPP2M_CORE: CoreFacts = CoreFacts {
    kind: Fact::d(
        CoreKind::Arm7tdmi,
        "census:dct4 (the builds are ARMv4T code and set up no MMU, as the UPP8M's)",
    ),
    endian: Fact::c(Endian::Be32, "census:dct4 (the builds' code and words are big-endian)"),
    ids: CoreIds::None,
};

/// The NOR as the UPP2M's Lead3 executes it in place: the UPP8M's window, its first 2 MiB.
const UPP2M_FLASH: DspFlash = DspFlash::Window(DspWindow {
    dsp: Some(0x0080_0000),
    mcu: 0x0100_0000,
    bytes: 0x0020_0000,
});

/// The UPP2M's DSP. Its windows are the UPP8M's: the firmware's own table of them has the same addresses, row for row.
/// The MCU unpacks two sections of its program before it releases it; the rest runs from the flash.
const LEAD3_UPP2M: DspFacts = DspFacts {
    id: UPP8M_DSP_ID,
    kind: Fact::d(
        DspKind::Lead3,
        "ngfxe:docs/architecture/families/upp.md#the-upp2m (the MCU starts it as a UPP8M's Lead3, by the same \
         registers, and its program is the same instruction set)",
    ),
    revision: Fact::Unknown("no document names the revision of a UPP2M's Lead3"),
    role: Fact::d(
        UPP8M_DSP_ROLE,
        "census:dct4 (the image holds one DSP program), so the radio's blocks are its",
    ),
    interface: Fact::c(
        DspInterface::Mdi,
        "census:dct4 (the builds' tasks and names are the MDI's)",
    ),
    accelerators: Fact::Unknown("no document lists a hardware accelerator for a UPP2M's Lead3"),
    program: Fact::c(
        UPP8M_DSP_PROGRAM,
        "ngfxe:docs/architecture/families/upp.md#the-upp2m (the program is in the MCU's image; the MCU unpacks two of \
         its sections into the shared banks first)",
    ),
    rom: Fact::Unknown("no document and no image names a ROM beside a UPP2M's Lead3"),
    pll: Fact::s(
        UPP8M_PLL,
        "survey:dsp (the UPP8M's formula; the firmware sets DSPPLL at the same address)",
    ),
    body: DspBody::Lead3Megacell(Lead3MegacellFacts {
        internal_ram: Fact::s(
            DspRamGeometry {
                words: 0x1_0000,
                daram_words: None,
            },
            "survey:dsp (the UPP8M's, by its programs' use; no build of the UPP2M was run when this was written)",
        ),
        local_map: Fact::s(
            DmaLocalMap::High,
            "survey:dsp (the v2.2 die's; the DMA driver of a UPP2M's program is not read)",
        ),
        banks: Fact::Known(&UPP8M_BANKS, Ev::c(UPP2M_BANKS_EV)),
        bank_moves: Fact::Known(
            &UPP8M_BANK_MOVES,
            Ev::s("survey:dsp (the UPP8M's; a UPP2M's build is not read for it)"),
        ),
        api_ram: Fact::Known(
            &UPP8M_API_RAM,
            Ev::d(
                "census:dct4 (the linker's table declares the windows 0x05000000 and 0x05100000; their layout is the \
                 UPP8M's, survey:dsp)",
            ),
        ),
        rhea: Fact::d(
            UPP8M_RHEA,
            "census:dct4 (the linker's table of the hardware blocks is the UPP8M v2.2 builds', row for row)",
        ),
        flash: Fact::c(
            UPP2M_FLASH,
            "ngfxe:docs/architecture/families/upp.md#the-upp2m (the last row of the firmware's window table)",
        ),
    }),
};

/// The shared banks' evidence on a UPP2M.
const UPP2M_BANKS_EV: &str = "ngfxe:docs/architecture/families/upp.md#the-upp2m (the firmware's window table: the \
                              same DSP and MCU addresses; the ownership word the start writes gives the DSP banks 2 to \
                              6 and 8); the banks' numbers and sizes are the UPP8M's, survey:dsp";

/// The facts of a UPP2M die: its ASIC id, the rest alike on both.
const fn upp2m(asic_id: Fact<u16>) -> UppRevFacts {
    UppRevFacts {
        asic_id,
        // The part holds 2 Mbit. 08.11 uses 0x00000-0x21FFF and 0xE0000-0xEFFFF and hands 0xF0000 (bank 8) to the DSP:
        // 264 KiB, so some of it repeats somewhere. Where is not known, so the model backs the whole window, in which a
        // build that stays within its areas can't tell the difference [S].
        pdram: Fact::s(
            PDRAM_1MIB,
            "doc:L3 L4 Issue 1 2004-02, engine chapter p.29 (2 Mbit of SRAM inside the part); \
             ngfxe:docs/architecture/families/upp.md#the-upp2m (the window is the UPP8M's, all of it backed, because \
             where the silicon repeats its RAM is unknown)",
        ),
        dsp_window: Fact::c(
            MemWindow {
                base: 0x007F_FF00,
                bytes: 0x100,
            },
            "ngfxe:docs/architecture/families/upp.md#the-upp2m (the firmware writes the DSP's vectors there)",
        ),
        flash_cs0: Fact::c(0x0100_0000, "census:dct4 (the builds' link address)"),
        flash_raw_alias: Fact::c(
            0x0900_0000,
            "ngfxe:docs/architecture/families/upp.md#the-upp2m (05.60 and 08.11 read their raw header through \
             0x0900003A)",
        ),
        entry: Fact::c(
            EntryRule {
                branch_at: 0x0100_0100,
                pc_at_branch: 0x0100_0108,
            },
            "census:dct4 (the builds' entry, the target of the ARM branch at 0x01000100)",
        ),
        genio_pins: Fact::s(48, "survey:boards (the UPP8M's three 16-bit banks; the board wires 32)"),
        genio_float_level: Fact::s(1, "survey:boards (the UPP8M's)"),
        testif_lines: Fact::s(&TESTIF_LINES_UPP8M, "survey:boards (the UPP8M's)"),
        boot_rom_thumb_return: None,
        boot_rom_status: Some(Fact::d(
            0x0080,
            "ngfxe:docs/architecture/families/upp.md#the-boot-roms-status (the net monitor of the firmware turns itself \
             off only without bits 0, 1 and 4, and the phones were sold without one; their SIM lock asks for bit 7)",
        )),
        timer_start_on_reload: None,
        codec_enabled_at_reset: None,
        api_ram_bytes: Some(Fact::d(
            0x1000,
            "ngfxe:docs/architecture/families/upp.md#the-upp2m (the firmware clears 30 bytes at 0x05000FE0)",
        )),
        dsp_fast_return: Some(Fact::d(
            true,
            "ngfxe:docs/architecture/families/upp.md#the-dsps-stacks (the reset handler of four of the five builds read \
             copies 16 K words over both its stacks inside a call, and returns)",
        )),
        mcu_sound: Some(Fact::d(
            true,
            "ngfxe:docs/architecture/families/upp.md#the-main-processors-sound (the firmware makes its ringing tones on \
             the main processor and sends their words to UIFCRDB by DMA; its driver's registers are written on no other \
             die)",
        )),
    }
}

/// UPP2M v1.0.
pub static UPP2M_V1_0: SiliconRev = SiliconRev {
    id: "upp2m-v1.0",
    title: "UPP2M v1.0 (F751627, C035; 4377005)",
    soc: SocKind::Upp,
    marking: Fact::c("F751627", "doc:L3 L4 Issue 1 2004-02, parts list p.14 (D400)"),
    nokia_code: Fact::c(4_377_005, "doc:L3 L4 Issue 1 2004-02, parts list p.14 (D400)"),
    process: Fact::c("C035", "doc:L3 L4 Issue 1 2004-02, parts list p.14 (D400)"),
    package: Fact::c("UBGA144", "doc:L3 L4 Issue 1 2004-02, parts list p.14 (D400)"),
    cores: &[UPP2M_CORE],
    dsps: &[LEAD3_UPP2M],
    facts: SocFacts::Upp(upp2m(Fact::c(
        0x1201,
        "ngfxe:docs/architecture/families/upp.md#the-upp2m (Nokia's service software names the id; the firmware's own \
         table lists it)",
    ))),
};

/// UPP2M v2: what differs from v1.0 is not read. The software of v1.0's boards runs on it from 06.64 on, and no older
/// build does (`doc:Service Bulletin, New UPP version supported in MCU SW 6.64`). It comes in two outlines, 10x10 and
/// 12x12; the die-id tables read give v2 one id, 0x2201, so the outline is a package's difference \[D\]. The 12x12
/// is the 1101's (`doc:rh18/Service Bulletins/Spare parts list & SWAP packages (levels 3&4) version 5`).
pub static UPP2M_V2: SiliconRev = SiliconRev {
    id: "upp2m-v2",
    title: "UPP2M v2",
    soc: SocKind::Upp,
    marking: Fact::Unknown("no document read prints the marking"),
    nokia_code: Fact::Unknown("no document read prints the code"),
    process: Fact::Unknown("no document read names the process"),
    package: Fact::Unknown(
        "the parts lists print the outline alone: 10X10 on one phone's, against v1.0's 12X12, and 12X12 on a later \
         phone's (UPP2M V2.0 LF 12x12 C027 144UBGA: doc:Spare parts list & SWAP packages (levels 3&4) version 5)",
    ),
    cores: &[UPP2M_CORE],
    dsps: &[LEAD3_UPP2M],
    facts: SocFacts::Upp(upp2m(Fact::c(
        0x2201,
        "ngfxe:docs/architecture/families/upp.md#the-upp2m (Nokia's service software names the id; the firmware's own \
         table lists it)",
    ))),
};
