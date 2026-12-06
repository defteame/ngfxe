// SPDX-License-Identifier: MPL-2.0

//! The TIKU line's dies (L4): TIKUEDGE v1.11, TI's TI925T and two Lead3 mega-modules on one die, with its two DSPs'
//! facts.
//!
//! Read on one product's parts list (the matrix row whose main ASIC is 4375107) and on `survey:tiku-wd2`, which
//! gathers the family's system module manuals and measures two decrypted images (the core, each DSP's API RAM and RHEA
//! window, the die's id, the CTSI's banks). The parts beside the die are in the modules of their kinds.

use ngfxe_desc::soc::tiku::TikuRevFacts;
use ngfxe_desc::{
    CoreFacts, CoreIds, CoreKind, DspBody, DspFacts, DspFlash, DspFlashSelect, DspInterface, DspKind, DspProgramHome,
    DspRamGeometry, DspRole, DspWindow, Endian, Ev, Fact, Hwa, Lead3MegacellFacts, MaskedU32, PllFormula, RheaMap,
    SiliconRev, SocFacts, SocKind,
};

/// The evidence for the hardware matrix row whose main ASIC is 4375107, cited by the TIKU EDGE parts in the other
/// modules too.
pub(crate) const ROW: &str = "survey:boards (the matrix row whose main ASIC is 4375107: the \
                   parts list p.38 D-rows, p.40 N-rows)";

/// A Lead3 mega-module's core: the documents give no phase for either.
const LEAD3_KIND: Fact<DspKind> = Fact::Candidates {
    values: &[
        (
            DspKind::Lead3,
            Ev::s("prior:work: 'C-DSP Lead3 mega-module, A-DSP Lead3 mega-module' -- phase 2+ chosen [S]"),
        ),
        (
            DspKind::Lead3Ph3,
            Ev::u("prior:work: no document gives the TIKU Lead3s' phase"),
        ),
    ],
    chosen: 0,
};

/// Each mega-module's on-chip RAM (the two are alike).
const LEAD3_RAM: Fact<DspRamGeometry> = Fact::c(
    DspRamGeometry {
        words: 0x1_4000,
        daram_words: Some(0x4000),
    },
    "prior:work: each DSP 32 KB DARAM and 128 KB SARAM (a system module manual p.16), 80 K words; a TIKU 1.21 \
     product's gives 256 KB per DSP",
);

/// Why neither DSP has a bank table: the MCU reaches each DSP's memory through a window, not through banks an ownership
/// register hands over as on the UPP.
const BANKS_UNREAD: &str = "the MCU's windows into the DSPs' memories lie at 0x0C090000 and up, the halfwords of each \
                            32-bit word swapped (survey:tiku-wd2, the map the firmware links); which \
                            window is whose, their sizes and the DSPs' own addresses are not read";

/// How either DSP reaches its flash: a region a register selects, not a constant of the die. Each build gives where its
/// two programs lie (`ngfxe_desc::Build::dsp_programs`).
const FLASH_SELECTED: Fact<DspFlash> = Fact::c(
    DspFlash::Selected(DspFlashSelect {
        register: "SCR",
        unit_bytes: 0x0020_0000,
        page_bytes: Some(0x0002_0000),
        dsp: None,
    }),
    "survey:tiku-wd2: the MCU's boot sets a nibble per DSP in the system controller's SCR to the base of that \
     DSP's flash region in 2 MB units, and hands the DSP a 14-byte descriptor of its program's 128 KB page in it, on \
     two products' boot code [C]; the programs' places differ per build -- on one product's 05.50 image the \
     A-DSP's at flash 0x800000 and the C-DSP's at 0x8A0000, on another's 03.89 at 0xA00000 and 0xAE0000 [C]; where a \
     DSP sees its region and how it fetches from it are not read",
);

/// The megacells' hardware accelerators: the same two on both DSPs.
const DSP_HWA: Fact<&'static [Hwa]> = Fact::c(
    &[Hwa::Dct, Hwa::MotionEstimation],
    "survey:tiku-wd2: 'DCT and ME coprocessors on both DSP' (a system module manual pp.5, 16)",
);

/// Why neither DSP's DMA map is known: each family's driver forms its own local addresses.
const DMA_MAP_UNREAD: &str = "the DSPs' DMA drivers are not read: a Lead3 megacell's DMA reaches the core's data words \
                              by the die's map, which each family's driver forms its local addresses by (the UPP8M v3 \
                              around the API RAM, v2.2 from 0x8000: survey:dsp); the images decrypt \
                              (census:dct4 decryption)";

/// The DSPs' clock from the DSP PLL, over the 26 MHz reference.
const DSP_PLL: Fact<PllFormula> = Fact::s(
    PllFormula::RefTimesMultOverDivPlusOne { ref_hz: 26_000_000 },
    "survey:tiku-wd2: the image programs the DSP PLL with (19, 2) for every flash part it lists [C]; the PLLs \
     are the UPP's registers, on the C-DSP's RHEA page (0x0C305000-0x0C305200), one DSP PLL for both DSPs [D]; the \
     UPP's formula over the 26 MHz reference would make (19, 2) 164.67 MHz -- no document states the DSPs' clock, and \
     a TIKU 1.21 product's run at 148 MHz (prior:work) [S]",
);

/// The C-DSP's API RAM as the MCU maps it.
const C_DSP_API_RAM: [DspWindow; 1] = [DspWindow {
    dsp: None,
    mcu: 0x0C20_0000,
    bytes: 0x1000,
}];

/// The A-DSP's API RAM as the MCU maps it.
const A_DSP_API_RAM: [DspWindow; 1] = [DspWindow {
    dsp: None,
    mcu: 0x0C21_0000,
    bytes: 0x1000,
}];

/// Where either DSP's program lives: a region of the build's image the MCU's boot selects.
const PROGRAM: Fact<DspProgramHome> = Fact::c(
    DspProgramHome::McuImage,
    "survey:tiku-wd2: each DSP's program lies in the build's flash image, in a region the MCU's boot \
     selects through SCR -- on one product's 05.50 image the A-DSP's at flash 0x800000 and the C-DSP's 640 KB above \
     [C]",
);

/// The ROM beside either DSP: none is named.
const ROM_UNREAD: &str = "no document gives a Lead3 mega-module of this die a ROM of its own; the die's boot ROM, 2 KB \
                          or 4 KB by two manuals (prior:work), is the MCU's (its vector table at 0)";

/// The C-DSP, the die's first Lead3 mega-module: the "low level tasks", the cellular layer 1.
const C_DSP: DspFacts = DspFacts {
    id: "cdsp",
    kind: LEAD3_KIND,
    revision: Fact::Unknown("the Lead3 revision's mapping to a C55x core revision is not known (prior:work)"),
    role: Fact::d(
        DspRole::Cellular,
        "survey:tiku-wd2: the 'low level tasks', the cellular layer 1 -- it drives the coder, the receive modem, \
         the sequencer and the RF interface (CODER, RXM, SCU, MFI), which the MCU never touches [C]; so the radio's \
         blocks are its, and it is the cellular DSP [D]",
    ),
    interface: Fact::d(
        DspInterface::Mdi,
        "survey:tiku-wd2: the image runs its MDI tasks against the C-DSP, whose API RAM holds MDI-shaped \
         descriptors [C]; MDI <-> C-DSP [D]; its message set is not read",
    ),
    accelerators: DSP_HWA,
    program: PROGRAM,
    rom: Fact::Unknown(ROM_UNREAD),
    pll: DSP_PLL,
    body: DspBody::Lead3Megacell(Lead3MegacellFacts {
        internal_ram: LEAD3_RAM,
        local_map: Fact::Unknown(DMA_MAP_UNREAD),
        banks: Fact::Unknown(BANKS_UNREAD),
        bank_moves: Fact::Unknown(BANKS_UNREAD),
        api_ram: Fact::Known(
            &C_DSP_API_RAM,
            Ev::c(
                "survey:tiku-wd2 and the map the firmware links: the C-DSP's API RAM at MCU 0x0C200000 in the \
                 image's linker region table, holding the MDI-shaped descriptors, its doorbell at 0x0C380004 [C]; 4 KB \
                 (a system module manual p.16); where the DSP sees it is not read",
            ),
        ),
        rhea: Fact::d(
            RheaMap {
                mcu_base: 0x0C30_0000,
                scale: 2,
                ports: 0x1_0000,
            },
            "survey:tiku-wd2: the C-DSP's RHEA window at MCU 0x0C300000 in the image's linker \
             region table, with its own MMI, DSPMIF and STI pages, DSPTIM and DSPSIO, the PLLs and the pin function \
             select [C]; the UPP's 2G body, which Nokia's register database lists at 0x0C308000, is DSP I/O port \
             0x4000 of this window, so a port is two MCU bytes as on the UPP [D]; 64 K ports, the C55x's I/O space, \
             the A-DSP's window following 0x40000 above [D]",
        ),
        flash: FLASH_SELECTED,
    }),
};

/// The A-DSP, the die's second Lead3 mega-module: the "high level tasks" — speech codecs, enhancement, tones, the
/// mixer, the video encoder.
const A_DSP: DspFacts = DspFacts {
    id: "adsp",
    kind: LEAD3_KIND,
    revision: Fact::Unknown("the Lead3 revision's mapping to a C55x core revision is not known (prior:work)"),
    role: Fact::d(
        DspRole::Application,
        "survey:tiku-wd2: the 'high level tasks' -- its signal map names the speech codecs, the enhancement, the \
         tones, the mixer and the video encoder [C]; no block of the radio is its (the C-DSP drives them), so an \
         application DSP [D]",
    ),
    interface: Fact::d(
        DspInterface::Mdi,
        "survey:tiku-wd2: the A-DSP's interface is the MDI's shape -- shared memory, a doorbell, an \
         MDI-like descriptor [C] --; Nokia's driver for it is named MADI, the name the catalogue keeps for the UART \
         to an external DSP (prior:work), so this one is the MDI [D]; its message set is not read",
    ),
    accelerators: DSP_HWA,
    program: PROGRAM,
    rom: Fact::Unknown(ROM_UNREAD),
    pll: DSP_PLL,
    body: DspBody::Lead3Megacell(Lead3MegacellFacts {
        internal_ram: LEAD3_RAM,
        local_map: Fact::Unknown(DMA_MAP_UNREAD),
        banks: Fact::Unknown(BANKS_UNREAD),
        bank_moves: Fact::Unknown(BANKS_UNREAD),
        api_ram: Fact::Known(
            &A_DSP_API_RAM,
            Ev::c(
                "survey:tiku-wd2 and the map the firmware links: the A-DSP's API RAM at MCU 0x0C210000 in the \
                 image's linker region table, its doorbell at 0x0C390004 [C]; 4 KB (a system module manual \
                 p.16); where the DSP sees it is not read",
            ),
        ),
        rhea: Fact::d(
            RheaMap {
                mcu_base: 0x0C34_0000,
                scale: 2,
                ports: 0x1_0000,
            },
            "survey:tiku-wd2: the A-DSP's RHEA window at MCU 0x0C340000 in the image's linker \
             region table, with its own MMI, DSPMIF and STI pages [C]; the UPP's 2G body as the firmware uses it, at \
             0x0C348000 (406 code sites), is DSP I/O port 0x4000 of this window -- one body seen through both DSPs' \
             windows, the C-DSP's at 0x0C308000 [D]; a port two MCU bytes and 64 K ports, as the C-DSP's [D]",
        ),
        flash: FLASH_SELECTED,
    }),
};

/// TIKUEDGE v1.11: TI's TI925T (the manuals' "ARM925 mega-module") and two Lead3 mega-modules (the C-DSP, then the
/// A-DSP: the node crate's order) with 4 Mbit of PDRAM. The parts lists mark it "TIKUEDGE 1.1" and the spare-parts list
/// "TIKUEDGE v1.11" under one code; "1.1" is the marking's short form \[D\].
pub static TIKUEDGE_V1_11: SiliconRev = SiliconRev {
    id: "tikuedge-v1.11",
    title: "TIKUEDGE v1.11 (marked TIKUEDGE 1.1; F751728A, C035, 288UBGA; 4375107)",
    soc: SocKind::Tiku,
    marking: Fact::c("F751728A", ROW),
    nokia_code: Fact::c(4_375_107, ROW),
    process: Fact::c("C035", ROW),
    package: Fact::c(
        "288UBGA",
        "survey:boards (the matrix row whose main ASIC is 4375107); prior:work (288-pin uBGA, 0.5 \
         mm, 12x12 mm)",
    ),
    cores: &[CoreFacts {
        kind: Fact::c(
            CoreKind::Ti925t,
            "survey:tiku-wd2: TI's TI925T, ARMv4T, measured on a decrypted image -- its D-cache clean is TI's \
             (c7, c10, 0, then the c15 I_max/I_min pair), its crash dump reads TI's c15 configuration, thread-id and \
             status registers, its code is ARMv4T-shaped; prior:work: 'ARM925 mega-module' (a system module \
             manual pp.16-17); little-endian, the vector table at flash 0",
        ),
        endian: Fact::c(
            Endian::Le,
            "survey:tiku-wd2: the decrypted images are little-endian, the vector table at flash 0",
        ),
        ids: CoreIds::Cp15 {
            midr: Fact::s(
                MaskedU32::whole(0x5402_9252),
                "survey:tiku-wd2: TI's published value for the TI925T (TI's SPRU671; QEMU's ti925t answers the \
                 same); the image's crash dump reads MIDR, but no value of a unit is on record [S]",
            ),
            ctr: Fact::s(
                Some(0x0510_9149),
                "survey:tiku-wd2: TI's published value for the TI925T -- a 16 KB I-cache and an 8 KB D-cache, \
                 2-way, 16-byte lines; the image's crash dump reads CTR, but no value of a unit is on record [S]",
            ),
        },
    }],
    dsps: &[C_DSP, A_DSP],
    facts: SocFacts::Tiku(TikuRevFacts {
        pdram_bytes: Fact::c(0x0008_0000, "prior:work: 4 Mbit PDRAM (256K x 16, 8 banks)"),
        boot_rom_bytes: Fact::Candidates {
            values: &[
                (
                    0x800,
                    Ev::c("prior:work: 'ROM 2 kbytes' in two TIKU products' manuals -- possibly boilerplate"),
                ),
                (0x1000, Ev::c("prior:work: 4 KB in a TIKU 1.21 product's manual")),
            ],
            chosen: 0,
        },
        dsp_dpram_bytes: Fact::d(
            0x1000,
            "prior:work: a 4 KB dual-port RAM shared by both DSPs on a TIKU 1.21 product [C]; this die's is \
             that one's [D]",
        ),
        asic_id: Fact::d(
            0x1052,
            "census:dct4 accepted ASIC ids: the flash files of this die's product accept 1051 and 1052 up to 04.28 and \
             1052 alone from 04.43 -- the id this die answers [D]; whether units answering 1051 shipped is not known",
        ),
        ctsi_mcu_banks: Fact::d(
            9,
            "prior:work: a 2004 build widens the CTSI interrupt banks from 7 to 9, so the die has nine [D]",
        ),
        ctsi_adsp_bank: Fact::d(
            true,
            "prior:work: the same build adds the CTSIADSPIMSR/IMCR pair, the A-DSP's mask half [D]",
        ),
        testif_lines: Fact::Known(
            &crate::upp::TESTIF_LINES_UPP8M,
            Ev::d(
                "survey:firmware: 05.50's per-pin tables of the pin-function block (0x74309C: FIFCTLR's bit by the \
                 firmware's pin, 15 rows, rows 10 and 11 empty, rows 12-14 its bits 10-12 -- the UPP8M's TESTIF lines \
                 0-9 and 12-14 in one register) and its loop tests' drive and sense pins (SLEEP_X drives pin 8 and \
                 senses 9, SIM_CLK drives 16 and senses 17 with 18 set), the UPP8M's lines by GenIO bit; the pins' \
                 identity the interface's, as on the UPP8M [D]",
            ),
        ),
        genio_float_level: Fact::s(1, "survey:boards (the UPP8M's pads pulled up; the same 2G body)"),
    }),
};
