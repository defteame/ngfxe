// SPDX-License-Identifier: MPL-2.0

//! RAP parts (the BB5 sketches): the dies of three lines (RAPGSM v1.1; RAP3G V2.20E, the modem beside a HELEN3; RAPIDO
//! YAWE V1.13, one node on MuxOneNAND), the Retu and Tahvo lineages with their revisions AVILMAS and BETTY, and the
//! memories, panel and display buffer their boards fit.
//!
//! RAPGSM is read on one product's parts list (the matrix row whose main ASIC is "RAPGSM V1.1 PA uBGA289"; like most
//! BB5 lists it prints no Nokia part codes), the family survey and the product catalog's RAPGSM v1.1 folders; the
//! others on the catalog's folders. A fact cites the folder's main ASICs and the cell it is read in.
//!
//! No security fact is written (`scope:bb5-security`): the secure modules stay unknown, and no identity, lock or
//! certificate fact is recorded.
//!
//! What the types could not say: an ARMv6 core (the RAPIDO YAWE's ARM1136); a DSP core no `DspKind` names (the
//! RAP3G's; the RAPIDO's "UMA 2.5" megacell); a package of a NAND-class die and a RAM die (the MuxOneNAND + DDR combo:
//! `MemPackage` holds NOR and RAM, `NandPart` no RAM, so it is two records).

use ngfxe_desc::companion::retu::RetuFacts;
use ngfxe_desc::companion::tahvo::TahvoFacts;
use ngfxe_desc::soc::rap::{RapDieLine, RapRevFacts};
use ngfxe_desc::{
    CompanionFacts, CompanionPart, CoreFacts, CoreIds, CoreKind, DspBody, DspFacts, DspKind, DspProgramHome, DspRole,
    Endian, Ev, Fact, MemPackage, NandKind, NandPart, NorDie, NorGeometry, PanelPart, RamDie, RamKind, SiliconRev,
    SocFacts, SocKind,
};

use super::TIMING_UNREAD;

/// The matrix row the facts below are read from.
const ROW: &str = "survey:boards (the matrix row whose main ASIC is RAPGSM V1.1: the \
                   component parts list pp.27-40, ICs pp.33-34, 36)";

/// Why a BB5 part has no code.
const NO_CODE: &str = "its parts list prints no Nokia part codes, as most BB5 lists (prior:work, which holds one \
                       of the few BB5 rows with codes)";

/// A citation of the product catalog's folders whose main ASIC is RAPGSM v1.1, at the cell `$cell`.
macro_rules! rapgsm {
    ($cell:literal) => {
        concat!(
            "the product catalog, the bb5/ folders whose main ASIC is RAPGSM v1.1: ",
            $cell
        )
    };
}

/// Why the DSP's memory map and interface are not recorded (`DspFacts`).
const UNREAD_DSP: &str = "the RAP's DSP map is not read: a manual names its core, no document its memories, its \
                          interface's shape or its clock (prior:work)";

/// No companion model exists for the BB5 pair.
const NO_MODEL: Fact<ngfxe_desc::ModelKey> =
    Fact::Unknown("no BB5 companion model exists yet (ngfxe-pmic-retu and ngfxe-pmic-tahvo, design:architecture)");

/// RAPGSM V1.1 PA: an ARM926 MCU and a Lead3 PH3 DSP, by a manual of the die.
pub static RAPGSM_V1_1: SiliconRev = SiliconRev {
    id: "rapgsm-v1.1",
    title: "RAPGSM V1.1 PA uBGA289",
    soc: SocKind::Rap,
    marking: Fact::c("RAPGSM V1.1 PA uBGA289", ROW),
    nokia_code: Fact::Unknown(NO_CODE),
    process: Fact::Unknown("the parts list prints no process"),
    package: Fact::c("uBGA289", ROW),
    cores: &[CoreFacts {
        kind: Fact::d(
            CoreKind::Arm926ejs,
            rapgsm!(
                "silicon.arm_core, 'an ARM926 MCU as main processor' (an L3/L4 manual's system chapter) [C:fw]; \
                 firmware.core, the cellular software sets up an MMU and uses the TCM region registers, nothing of \
                 ARM11's: the ARM926 class (census:bb5) [D]; the class's one core, the ARM926EJ-S, little-endian \
                 [D]"
            ),
        ),
        endian: Fact::s(
            Endian::Le,
            "design:cores: the byte order the sketch's former core variant (ARM926EJ-S, LE) carried [S]",
        ),
        ids: CoreIds::Cp15 {
            midr: Fact::Unknown("no MIDR is read on a RAPGSM image"),
            ctr: Fact::Unknown("no CTR is read on a RAPGSM image"),
        },
    }],
    dsps: &[DspFacts {
        id: "dsp",
        kind: Fact::c(
            DspKind::Lead3Ph3,
            rapgsm!(
                "silicon.dsp, 'Lead3 PH3 DSP inside the RAPGSM, with the speech codec among its peripherals' (an L3/L4 \
                 manual's system chapter) [C:fw]"
            ),
        ),
        revision: Fact::Unknown("no source gives it"),
        role: Fact::Unknown(UNREAD_DSP),
        interface: Fact::Unknown(UNREAD_DSP),
        accelerators: Fact::Unknown(UNREAD_DSP),
        program: Fact::c(
            DspProgramHome::Partition("DSP0"),
            "prior:work: the DSP image is the table of contents' DSP0 partition, 888 KB at flash \
             0x20000 (prior:work)",
        ),
        rom: Fact::Unknown(UNREAD_DSP),
        pll: Fact::Unknown(UNREAD_DSP),
        body: DspBody::Unread(Ev::u(UNREAD_DSP)),
    }],
    facts: SocFacts::Rap(RapRevFacts {
        line: RapDieLine::RapGsm,
        secure_modules: Fact::Unknown(
            "named for RAP3G only (ROM, single-port SRAM, eFUSE, prior:work); RAPGSM's are not described",
        ),
    }),
};

/// Retu 3.02: start-up and reset, the RTC, the ADC, the watchdog; CBUS device 1, as the DCT-4 UEM.
pub static RETU_3_02: CompanionPart = CompanionPart {
    id: "retu-3.02",
    title: "RETU 3.02 TSA1GJWE TFBGA108",
    nokia_code: Fact::c(
        4_396_177,
        "prior:work: 'RETU 3.02 (4396177)', one of the few BB5 parts-list rows with codes (s07 L114-118)",
    ),
    model: NO_MODEL,
    facts: CompanionFacts::Retu(RetuFacts {
        cbus_device: Fact::d(
            1,
            "prior:work: 'Retu at device address 1, the same as the DCT-4 UEM' [C]/[D]",
        ),
        cbus_data_bits: Fact::d(
            16,
            "prior:work: a CBUS frame of 3-bit device, R/W, 5-bit register and 16-bit data",
        ),
    }),
};

/// Tahvo V5.2 LF: the core supply, charging, the USB/FBUS level shifters.
pub static TAHVO_5_2_LF: CompanionPart = CompanionPart {
    id: "tahvo-5.2-lf",
    title: "TAHVO V5.2 LF TFBGA84",
    nokia_code: Fact::Unknown(NO_CODE),
    model: NO_MODEL,
    facts: CompanionFacts::Tahvo(TahvoFacts {
        cbus_device: Fact::Unknown("Tahvo's CBUS address is not in the corpus (prior:work, the open questions)"),
        cbus_data_bits: Fact::d(16, "prior:work: BB5's CBUS frame has a 16-bit data phase"),
    }),
};

/// The package's NOR: two 256 Mbit dies ("2x256MNOR") folded into one record, as [`MemPackage`] holds one NOR die.
/// Whether they are two chip selects or one array is not read.
pub static NOR_2X256M_GEOMETRY: NorGeometry = NorGeometry {
    title: "two 256 Mbit NOR dies folded into one record (sector maps not read)",
    regions: Fact::Unknown("no datasheet of the dies is read; whether they are one array or two is not read"),
    total_bytes: Fact::c(0x0400_0000, "survey:boards (the value column: '2x256MNOR +256MDDR')"),
    bank_bytes: Fact::Unknown("no datasheet of the dies is read"),
};

/// The folded NOR of [`COMBO_2X256M_NOR_256M_DDR`].
pub static NOR_2X256M: NorDie = NorDie {
    title: "2 x 256 Mbit NOR (one record for two dies)",
    jedec: Fact::Unknown("no identity read"),
    geometry: &NOR_2X256M_GEOMETRY,
    timing: &TIMING_UNREAD,
};

/// The package's 256 Mbit DDR DRAM die.
pub static DDR_256M: RamDie = RamDie {
    title: "256 Mbit DDR DRAM die",
    bytes: Fact::c(0x0200_0000, ROW),
    kind: Fact::c(RamKind::Ddr, ROW),
};

/// The NOR + DDR combo; the NOR holds the build's TOC-partitioned image.
pub static COMBO_2X256M_NOR_256M_DDR: MemPackage = MemPackage {
    nokia_code: Fact::Unknown(NO_CODE),
    desc: Fact::c("T COMBO 256M+256M NOR +256M DDR DRAM, FBGA133_11.1X10.1_H1.3", ROW),
    vendor_die: Fact::Unknown("the parts list names no vendor part"),
    nor: Some(&NOR_2X256M),
    ram: Some(&DDR_256M),
};

// --- RAP3G: the modem beside a HELEN3 -------------------------------------------------------------------------------

/// A citation of the product catalog's bb5/ folder whose main ASICs are RAP3G V2.20E and HELEN3 PS1.1E, at the cell
/// `$cell`.
macro_rules! rap3g {
    ($cell:literal) => {
        concat!(
            "the product catalog, the bb5/ folder whose main ASICs are RAP3G V2.20E and HELEN3 PS1.1E: ",
            $cell
        )
    };
}

/// A citation of the product catalog's bb5/ folder whose main ASIC is RAPIDO YAWE V1.13 with AVILMAS and BETTY, at
/// the cell `$cell`.
macro_rules! yawe {
    ($cell:literal) => {
        concat!(
            "the product catalog, the bb5/ folder whose main ASIC is RAPIDO YAWE V1.13, with AVILMAS and \
             BETTY: ",
            $cell
        )
    };
}

/// Why the new dies' secure modules are not recorded.
const NO_SECURITY: &str = "not read for the sketches: BB5's security model is out of scope (scope:bb5-security), \
                           and no security fact of a die is written";

/// Why a RAP DSP's interface has no `DspInterface` value.
const RAP_DSP_INTERFACE: &str = "the cores name the interface MDI and its driver mdi_rap3g or mdi_rap (census:bb5) \
                                 [C:fw]; whether it has the UPP's MDI shape -- DspInterface::Mdi, its rings \
                                 and CTSI interrupts -- is not read on a RAP die";

/// RAP3G V2.20E-PA: the WCDMA modem (the CMT) of the first two-node BB5 boards, with RAM on the die ("RAM memory is
/// integrated into RAP3G", size not given).
pub static RAP3G_V2_20E: SiliconRev = SiliconRev {
    id: "rap3g-v2.20e",
    title: "RAP3G V2.20E-PA UMC8D F761800F 12C027 uBGA289",
    soc: SocKind::Rap,
    marking: Fact::Candidates {
        values: &[
            (
                "RAP3G V2.20E-PA UMC8D F761800F 12C027",
                Ev::c(rap3g!(
                    "silicon.main_asic, the parts list's D2800 (an L3/L4 manual's parts chapter p. 15)"
                )),
            ),
            (
                "RAP3G_V2.11",
                Ev::c(rap3g!(
                    "silicon.main_asic, the schematic symbol's label (schematics 1.0 p. 6)"
                )),
            ),
        ],
        chosen: 0,
    },
    nokia_code: Fact::Unknown(
        "the parts list has no code column; the inventory's 4377061 is the die line's, from another board's list",
    ),
    process: Fact::Unknown("the marking's 'UMC8D' is not read as a process"),
    package: Fact::c("uBGA_289", rap3g!("silicon.main_asic, the parts list's D2800")),
    cores: &[CoreFacts {
        kind: Fact::d(
            CoreKind::Arm926ejs,
            rap3g!(
                "firmware.core, the cellular software sets up an MMU and uses the TCM region registers, nothing of \
                 ARM11's: the ARM926 class, v5t or later by the instruction forms (census:bb5) [D]; \
                 silicon.arm_core, the core type not stated [U]; the class's one core, the ARM926EJ-S, little-endian [D]"
            ),
        ),
        endian: Fact::s(
            Endian::Le,
            "design:cores: the byte order the sketch's former core variant (ARM926EJ-S, LE) carried [S]",
        ),
        ids: CoreIds::Cp15 {
            midr: Fact::Unknown("no MIDR is read on a RAP3G image"),
            ctr: Fact::Unknown("no CTR is read on a RAP3G image"),
        },
    }],
    dsps: &[DspFacts {
        id: "dsp",
        kind: Fact::Unknown(
            "'DSP core type, DSP memory and the MCU-DSP interface of the RAP3G: not stated' (the folder's silicon.dsp); \
             the Lead3 PH3 of the RAPGSM's manual is another die line's",
        ),
        revision: Fact::Unknown("no source gives it"),
        role: Fact::c(
            DspRole::Cellular,
            rap3g!(
                "silicon.dsp, 'a cellular DSP inside the RAP3G ... it generates the AFC value', the RF self-tests named \
                 ST_CDSP_ (the system chapter pp. 30, 57; the RF chapter p. 60)"
            ),
        ),
        interface: Fact::Unknown(RAP_DSP_INTERFACE),
        accelerators: Fact::Unknown("the RAP3G's DSP megacell is not described"),
        program: Fact::c(
            DspProgramHome::Partition("DSP0"),
            rap3g!(
                "firmware.dsp, 'one DSP partition a build (DSP0): 7 distinct programs'; firmware.layout, the modem's \
                 DSP0 written on its NOR beside MCUSW (census:bb5); silicon.dsp, 'the CDSP SW code stored \
                 in the CMT NOR'"
            ),
        ),
        rom: Fact::Unknown("the RAP3G's DSP megacell is not described"),
        pll: Fact::Unknown("the RAP3G's DSP clock is not described"),
        body: DspBody::Unread(Ev::u(
            "nothing of the RAP3G's DSP megacell is described: its memories, its windows, its interface's registers \
             (the folder's silicon.dsp; prior:work: Phoenix's register tool names a dspcpu_ad001 block)",
        )),
    }],
    facts: SocFacts::Rap(RapRevFacts {
        line: RapDieLine::Rap3g,
        secure_modules: Fact::Unknown(NO_SECURITY),
    }),
};

/// TAHVO V4.1 LF, Retu's partner on the RAP3G boards: the core supply, charging, the USB/FBUS level shifter and
/// regulator, the current gauge, the external LED driver's control.
pub static TAHVO_4_1: CompanionPart = CompanionPart {
    id: "tahvo-4.1",
    title: "TAHVO V4.1 LEADFREE TFBGA84 6X6",
    nokia_code: Fact::c(
        4_376_383,
        rap3g!(
            "silicon.pmic, 'N2300 TAHVO V4.1 LEADFREE TFBGA84 6X6, code 4376383' (a service bulletin); prior:work, \
             the same code on another board's parts list"
        ),
    ),
    model: NO_MODEL,
    facts: CompanionFacts::Tahvo(TahvoFacts {
        cbus_device: Fact::Unknown("Tahvo's CBUS address is not in the corpus (prior:work, the open questions)"),
        cbus_data_bits: Fact::d(16, "prior:work: BB5's CBUS frame has a 16-bit data phase"),
    }),
};

/// The geometry of the RAP3G board's NOR die (64 Mbit, 4M × 16, multiplexed burst); only the size is read.
pub static NOR_64M_GEOMETRY: NorGeometry = NorGeometry {
    title: "64 Mbit burst NOR (sector map not read)",
    regions: Fact::Unknown("no datasheet of the die is read"),
    total_bytes: Fact::c(
        0x0080_0000,
        rap3g!("memory.flash, 'FLASH 4MX16 1.8/1.8V FBGA44, 4Mx16 = 64 Mbit' (the parts chapter p. 15)"),
    ),
    bank_bytes: Fact::Unknown("no datasheet of the die is read"),
};

/// The NOR die of [`NOR_4347113`].
pub static NOR_64M: NorDie = NorDie {
    title: "K8S6415ETA-DI7B, 64 Mbit NOR",
    jedec: Fact::Unknown(
        "the flashing chart quotes the manufacturer 00ec and the device 22fa (the folder's memory.flash); the extended \
         code is not quoted",
    ),
    geometry: &NOR_64M_GEOMETRY,
    timing: &TIMING_UNREAD,
};

/// Flash 4347113, the modem's NOR, on the RAP3G's multiplexed address/data bus at chip select FlsCSX.
pub static NOR_4347113: MemPackage = MemPackage {
    nokia_code: Fact::c(
        4_347_113,
        rap3g!("memory.flash, 'on the schematic K8S6415ETA-DI7B, Nokia code 4347113' (schematics 1.0 p. 6)"),
    ),
    desc: Fact::c(
        "FLASH 4MX16 1.8/1.8V FBGA44",
        rap3g!("memory.flash, the parts list's D3000 (the parts chapter p. 15)"),
    ),
    vendor_die: Fact::c(
        "K8S6415ETA-DI7B",
        rap3g!("memory.flash, the schematic's part (schematics 1.0 p. 6)"),
    ),
    nor: Some(&NOR_64M),
    ram: None,
};

/// The RAP3G board's SDRAM die: 64 Mbit (4M × 16).
pub static SDRAM_64M: RamDie = RamDie {
    title: "64 Mbit SDRAM die (4M x 16)",
    bytes: Fact::c(
        0x0080_0000,
        rap3g!("memory.ram, 'SDRAM 4MX16 1.8V/1.8V WBGA60, 4Mx16 = 64 Mbit' (the parts chapter p. 15)"),
    ),
    kind: Fact::c(
        RamKind::Sdram,
        rap3g!("memory.ram, 'SDRAM_110MHZ_64MBIT_BGA60' on the RAP3G's SDRAM pins (schematics 1.0 p. 6)"),
    ),
};

/// The modem's SDRAM package, beside the RAM on the die.
pub static SDRAM_4MX16_WBGA60: MemPackage = MemPackage {
    nokia_code: Fact::Unknown("the parts list has no code column, and no bulletin read gives one"),
    desc: Fact::c(
        "SDRAM 4MX16 1.8V/1.8V WBGA60",
        rap3g!("memory.ram, the parts list's D3001 (the parts chapter p. 15)"),
    ),
    vendor_die: Fact::c(
        "K4M64163PH-VG1L",
        rap3g!("memory.ram, the schematic's part (schematics 1.0 p. 6)"),
    ),
    nor: None,
    ram: Some(&SDRAM_64M),
};

// --- RAPIDO YAWE: one node on MuxOneNAND ----------------------------------------------------------------------------

/// RAPIDO YAWE V1.13: RAPIDO with the YAWE HSDPA logic stacked on it, the only processor of its boards (WCDMA,
/// GSM/EDGE and S60 on one core).
pub static RAPIDO_YAWE_V1_13: SiliconRev = SiliconRev {
    id: "rapido-yawe-v1.13",
    title: "RAPIDOYAWE_V1.13_PA",
    soc: SocKind::Rap,
    marking: Fact::c(
        "RAPIDOYAWE_V1.13_PA",
        yawe!("silicon.main_asic, D2800 RapidoYawe: the schematic label (schematics 1.0, 2.0)"),
    ),
    nokia_code: Fact::Unknown("not printed in the documents read (the folder's silicon.main_asic)"),
    process: Fact::Unknown("not printed in the documents read"),
    package: Fact::Unknown("not printed in the documents read"),
    cores: &[CoreFacts {
        kind: Fact::Unknown(
            "the ARM11 class by the code -- the cellular software reads the ARM11 performance monitor and writes its \
             remap registers (census:bb5) [D] --, an ARM1136 with a 256 KB level-2 cache by a manual of the same \
             die [C:fw] (the folder's silicon.arm_core): no CoreKind names an ARMv6 core before design:cores (ARMv6) \
             (Arm1136jfsLe)",
        ),
        endian: Fact::Unknown("the core is not one a kind names, and its byte order is not stated with it"),
        ids: CoreIds::Cp15 {
            midr: Fact::Unknown("no MIDR is read on a RAPIDO YAWE image"),
            ctr: Fact::Unknown("no CTR is read on a RAPIDO YAWE image"),
        },
    }],
    dsps: &[DspFacts {
        id: "dsp",
        kind: Fact::Unknown(
            "'one UMA 2.5 DSP megacell' by a manual of the same die (the folder's silicon.dsp) [C:fw]: no DspKind names \
             its core, and no document calls it a Lead3",
        ),
        revision: Fact::Unknown("no source gives it"),
        role: Fact::d(
            DspRole::Cellular,
            yawe!(
                "silicon.family, the main digital baseband ASIC with WCDMA and GSM/EDGE, its one DSP beside the radio's \
                 blocks -- the cellular one by DspRole's rule [D]"
            ),
        ),
        interface: Fact::Unknown(RAP_DSP_INTERFACE),
        accelerators: Fact::Unknown("the UMA 2.5 megacell is not described"),
        program: Fact::c(
            DspProgramHome::Partition("SOS*DSP0"),
            yawe!(
                "firmware.dsp, 'one DSP partition a build (SOS*DSP0): 10 distinct programs' ('*': compressed in place); \
                 firmware.layout, written on the CMT's MuxOneNAND (census:bb5)"
            ),
        ),
        rom: Fact::Unknown("the UMA 2.5 megacell is not described"),
        pll: Fact::Unknown("the DSP's clock is not described"),
        body: DspBody::Unread(Ev::u(
            "nothing of the UMA 2.5 megacell is described but its name (the folder's silicon.dsp, a manual of the same \
             die): its memories, its windows, its interface's registers (design:architecture)",
        )),
    }],
    facts: SocFacts::Rap(RapRevFacts {
        line: RapDieLine::RapidoYawe,
        secure_modules: Fact::Unknown(NO_SECURITY),
    }),
};

/// AVILMAS 1.x: VILMA with an EMC part stacked on it, on the late boards, a revision of Retu's lineage
/// (`ngfxe_desc::companion::retu`) beside BETTY: start-up and reset, the 32.768 kHz clock and the RTC, the SIM
/// interface, the audio codecs and amplifiers, the ADC, the vibra, the power key.
pub static AVILMAS_1: CompanionPart = CompanionPart {
    id: "avilmas-1.x",
    title: "AVILMAS_1.x (the schematic label of N2200)",
    nokia_code: Fact::Unknown("not printed in the documents read"),
    model: NO_MODEL,
    facts: CompanionFacts::Retu(RetuFacts {
        cbus_device: Fact::d(
            1,
            "a revision of Retu's lineage answers where Retu does: a public driver reads VILMA through Retu's register \
             file, told apart by one bit of its revision register [W] (the product catalog's data/hardware.yaml, vilma); Retu \
             at device address 1 (prior:work) [D]",
        ),
        cbus_data_bits: Fact::d(16, "prior:work: BB5's CBUS frame has a 16-bit data phase"),
    }),
};

/// BETTY V2.x, VILMA's partner and a revision of Tahvo's lineage (`ngfxe_desc::companion::tahvo`): the core supply,
/// charging, the USB/FBUS level shifter and regulator, the current gauge, the LED driver.
pub static BETTY_2: CompanionPart = CompanionPart {
    id: "betty-2.x",
    title: "BETTY_V2.x (the schematic label of N2300)",
    nokia_code: Fact::Unknown("not printed in the documents read"),
    model: NO_MODEL,
    facts: CompanionFacts::Tahvo(TahvoFacts {
        cbus_device: Fact::Unknown(
            "Tahvo's CBUS address is not in the corpus, so neither is its revision's (prior:work, the open questions)",
        ),
        cbus_data_bits: Fact::d(16, "prior:work: BB5's CBUS frame has a 16-bit data phase"),
    }),
};

/// The combo D3000's NAND die: a 2 Gbit "M3", a MuxOneNAND (a OneNAND on the multiplexed bus the die boots from). Its
/// DDR die is [`COMBO_K5W2G1GACD_DDR`]'s.
pub static ONENAND_2G_K5W2G1GACD: NandPart = NandPart {
    title: "K5W2G1GACD-SL60: its 2 Gbit M3 (MuxOneNAND) die",
    nokia_code: Fact::Unknown("not printed in the documents read"),
    kind: Fact::c(
        NandKind::OneNand,
        yawe!(
            "memory.flash, '2 Gbit M3 (MuxedMassMemory, NAND) inside the combo D3000 ... no NOR'; firmware.layout, the \
             builds write the cellular engine's MuxOneNAND (census:bb5)"
        ),
    ),
    bytes: Fact::c(
        0x1000_0000,
        yawe!("memory.flash, '2 Gbit' (the system chapter pp. 211, 233)"),
    ),
    model: Fact::Unknown(
        "no OneNAND model exists yet: ngfxe-part-mem::onenand, with its boot RAM and buffers (design:media)",
    ),
};

/// The combo D3000's DDR die: 1 Gbit by this board's manual, 768 Mbit by another's for the same part number.
pub static DDR_1G: RamDie = RamDie {
    title: "K5W2G1GACD-SL60: its DDR die",
    bytes: Fact::Candidates {
        values: &[
            (
                0x0800_0000,
                Ev::c(yawe!(
                    "memory.ram, '1 Gbit DDR SDRAM inside the same combo D3000' (the system chapter pp. 211, 233)"
                )),
            ),
            (
                0x0600_0000,
                Ev::c(yawe!(
                    "memory.ram, another manual of the same die gives 768 Mbit for the same schematic part number"
                )),
            ),
        ],
        chosen: 0,
    },
    kind: Fact::c(RamKind::Ddr, yawe!("memory.ram, '1 Gbit DDR SDRAM'")),
};

/// The combo D3000 (1 Gbit DDR + 2 Gbit M3) as its DDR die.
pub static COMBO_K5W2G1GACD_DDR: MemPackage = MemPackage {
    nokia_code: Fact::Unknown("not printed in the documents read"),
    desc: Fact::Unknown("no parts list is read: the documents name the combo by its schematic part"),
    vendor_die: Fact::c(
        "K5W2G1GACD-SL60",
        yawe!("memory.flash, 'Samsung K5W2G1GACD-SL60 on the schematic' (schematics 1.0)"),
    ),
    nor: None,
    ram: Some(&DDR_1G),
};

/// The 3.2-inch nHD panel, 640 × 360 and 16 M colours, behind an external display buffer whose chip is unnamed. The die
/// feeds the buffer's 8 Mbit display RAM over ViSSI (image data) and LoSSI (commands); the buffer feeds the panel over
/// CDP.
pub static NHD_640X360: PanelPart = PanelPart {
    id: "nhd-640x360",
    title: "3.2 inch nHD 640 x 360 display, behind its display buffer",
    model: Fact::Unknown(
        "no model of the display buffer or of its panel exists yet: ngfxe-part-display, sized from the panel's facts \
         (design:displays); the buffer's chip is not named",
    ),
    ram: Fact::Unknown("the buffer's 8 Mbit display RAM is read (the folder's memory.ram), not its geometry in cells"),
    glass: None,
};
