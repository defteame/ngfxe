// SPDX-License-Identifier: MPL-2.0

//! UEM-family companion parts (L5), each naming the register model that answers for it, with the part-side facts of
//! the self-tests.
//!
//! A part needs a new model only when its register map differs: the two UEMK parts share one, the UEMEK and the UEME
//! another, and the UEMCLite has its own. Each sharing literal says why.

use ngfxe_desc::companion::uem::{UemCond, UemFacts, UemLoop};
use ngfxe_desc::{CompanionFacts, CompanionPart, Ev, Fact, ModelKey};

/// The loops inside the UEM that the power-up self-tests close, in the firmware's order: which pin echoes which,
/// under which write-port register bits. Shared by both UEMK parts: every loop test the v2.2 build 03.10 runs passes
/// against them unforced (the result bytes at `0x48068..` all 0).
///
/// Derived from the register each loop test writes around its `LOOP()` call; a negative phase (the loop switched off
/// must fail) proves an enable where a row says so. Which TX line is I and which Q is \[S\]; the idle levels are \[U\]
/// (any constant passes).
pub static SELFTEST_LOOPS_UEMK: [UemLoop; 7] = [
    // AudioBiasR (0x0A) bit 3; the negative phase proves it
    UemLoop {
        from: "EARDATA",
        to: "MICDATA",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[UemCond {
            reg: 0x0A,
            mask: 0x0008,
            eq: 0x0008,
            device: None,
        }],
    },
    // CBCtrl3R (the write port of 0x1B) bit 10; no negative phase
    UemLoop {
        from: "TXID",
        to: "RXID",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[UemCond {
            reg: 0x1B,
            mask: 0x0400,
            eq: 0x0400,
            device: None,
        }],
    },
    UemLoop {
        from: "TXQD",
        to: "RXQD",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[UemCond {
            reg: 0x1B,
            mask: 0x0400,
            eq: 0x0400,
            device: None,
        }],
    },
    // CBCtrl2R (0x0C) bit 5 (hw_uem 0x0134D746); the negative phase proves it
    UemLoop {
        from: "AUXD",
        to: "UEMINT",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[UemCond {
            reg: 0x0C,
            mask: 0x0020,
            eq: 0x0020,
            device: None,
        }],
    },
    UemLoop {
        from: "SLEEPX",
        to: "SLEEPCLK",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[UemCond {
            reg: 0x0C,
            mask: 0x0020,
            eq: 0x0020,
            device: None,
        }],
    },
    // both negatives (CBCtrl2R.5 = 0; SIMIOCTRL = 0) must break it
    UemLoop {
        from: "SIMCLKI",
        to: "SIMIODAI",
        gate: Some("SIMIOCTRL"),
        gate_level: 1,
        idle: 1,
        conds: &[UemCond {
            reg: 0x0C,
            mask: 0x0020,
            eq: 0x0020,
            device: None,
        }],
    },
    // ungated: the MBUS pad (UEM M6) is one open-drain line with a 4k7 internal pull-up
    UemLoop {
        from: "MBUSTX",
        to: "MBUSRX",
        gate: None,
        gate_level: 1,
        idle: 1,
        conds: &[],
    },
];

/// What every UEMK-class part answers: CBUS device 1, a 10-bit ADC over 14 multiplexer slots, and the self-test
/// loops. Measured on the firmware: the device number at both `hw_cbus_*` call sites (30/30 images), the slot count
/// from the `channel <= HW_AD_HOOK` assert, the width from the mask `hw_ad_read` applies.
const UEMK_FACTS: UemFacts = UemFacts {
    cbus_device: Fact::c(1, "survey:boards (30/30 images)"),
    adc_channels: Fact::c(14, "survey:boards (the HW_AD_HOOK assert at 04.08 0x0134B294)"),
    adc_bits: Fact::c(10, "survey:boards (the literal 0x002303FF at 04.08 flash 0x0134B338)"),
    loops: Fact::Known(
        &SELFTEST_LOOPS_UEMK,
        Ev::d("survey:boards (enables [D], the TX pair [S], idle levels [U])"),
    ),
};

/// UEMK_EDGE, the part the `uemk-edge` register model was written against from the firmware's descriptor tables (the
/// 37-entry and the 66-entry variants): 32 CBUS registers behind device 1, seven power modes, a backup cell.
pub static UEMK_EDGE: CompanionPart = CompanionPart {
    id: "uemk-edge",
    title: "UEMK_EDGE (4370959)",
    nokia_code: Fact::c(4_370_959, "survey:boards (two products' parts lists)"),
    model: Fact::c(
        ModelKey("uemk-edge"),
        "survey:boards (the model written against this part's firmware tables)",
    ),
    facts: CompanionFacts::Uem(UEMK_FACTS),
};

/// The matrix row [`UEMK_EDGE_LF`]'s code and package are read from.
const LF_ROW: &str = "survey:boards (the matrix row whose main ASIC is 4371105: the parts list p. 27, the CMT side)";

/// UEMK_EDGE LF: the lead-free respin of [`UEMK_EDGE`] (the same WDENA name and TO25 package), so the same register
/// model and part facts, borrowed \[D\]. The modem software of the board that fits it reads the same tables: 66
/// register rows and a power-on table of 15.
pub static UEMK_EDGE_LF: CompanionPart = CompanionPart {
    id: "uemk-edge-lf",
    title: "UEMK_EDGE LF (4377029)",
    nokia_code: Fact::c(4_377_029, LF_ROW),
    model: Fact::d(
        ModelKey("uemk-edge"),
        ape_cmt_builds!(
            "(the modem's register table of 66 rows and its power-on table of 15); survey:boards (the lead-free respin \
             of 4370959: WDENA, TO25, TFBGA168)"
        ),
    ),
    facts: CompanionFacts::Uem(UemFacts {
        cbus_device: Fact::d(1, "survey:boards (4370959's, borrowed: the same part)"),
        adc_channels: Fact::d(14, "survey:boards (4370959's, borrowed: the same part)"),
        adc_bits: Fact::d(10, "survey:boards (4370959's, borrowed: the same part)"),
        loops: Fact::d(
            &SELFTEST_LOOPS_UEMK,
            "survey:boards (4370959's, borrowed: the same part)",
        ),
    }),
};

/// UEMK 4.4 "W-DOG ENA" (21 products fit it).
///
/// Answered by the UEMK_EDGE register model, measured: the v2.2 build 03.10 drives this part through CBUS device 1 and
/// a 37-entry `uem_bits[]` table at `0x015C2CC4`, byte-identical to the 04.08 table the model holds (`0x016BB428`) in
/// every register, width and access class. Its UEM power-up tests (ST_UEM_CBUS_IF_TEST, the UEM-loop tests,
/// BACKUP_BATT) pass unforced and the ADC, watchdog and RTC paths run, so the part's facts are the UEMK_EDGE's too.
/// It would need a new model for a register 03.10 uses that UEMK_EDGE lacks, a width or access-class conflict, or a
/// version value the firmware branches on (`VersionR` and the `0x1A` field read 0 for both parts, \[S\]).
pub static UEMK_4_4: CompanionPart = CompanionPart {
    id: "uemk-4.4",
    title: "UEMK 4.4 (4370825)",
    nokia_code: Fact::c(4_370_825, "survey:boards (a parts list, A90 p9, D200)"),
    model: Fact::c(
        ModelKey("uemk-edge"),
        "survey:boards (03.10's 37-entry uem_bits[] at 0x015C2CC4 byte-identical to 04.08's 0x016BB428; its \
         UEM power-up tests pass unforced)",
    ),
    facts: CompanionFacts::Uem(UEMK_FACTS),
};

/// D200 on NHM-7 PWB issue 13.2, with the early UEM's keypad PWM.
pub static UEM_4370805: CompanionPart = CompanionPart {
    id: "uem-4370805",
    title: "UEM v4.4 TFBGA168 (4370805)",
    nokia_code: Fact::c(4_370_805, "doc:LA5 parts list issue 13.2, p.26"),
    model: Fact::d(
        ModelKey("uem-4.4"),
        "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up",
    ),
    facts: CompanionFacts::Uem(UEMK_FACTS),
};

/// UEMCLite's loops, in the firmware's order: the UEMK's, except that EARDATA → MICDATA needs a second bit, `CBCtrl4R`
/// (the write port of `0x1C`) bit 7, beside `AudioBiasR` bit 3. The loop test of the Nokia 1600's 7.02 (`0x01105CF6`)
/// clears `AudioCtrlR` bits 10-13, sets both bits for the phase that must pass, clears both for the one that must fail
/// and restores them all; the others touch the UEMK's bits \[C:fw\].
pub static SELFTEST_LOOPS_UEMCLITE: [UemLoop; 7] = [
    UemLoop {
        from: "EARDATA",
        to: "MICDATA",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[
            UemCond {
                reg: 0x0A,
                mask: 0x0008,
                eq: 0x0008,
                device: None,
            },
            UemCond {
                reg: 0x1C,
                mask: 0x0080,
                eq: 0x0080,
                device: None,
            },
        ],
    },
    SELFTEST_LOOPS_UEMK[1],
    SELFTEST_LOOPS_UEMK[2],
    SELFTEST_LOOPS_UEMK[3],
    SELFTEST_LOOPS_UEMK[4],
    SELFTEST_LOOPS_UEMK[5],
    SELFTEST_LOOPS_UEMK[6],
];

/// UEMCLite V2.2, the low-cost UEM of the late small phones: five power modes, no backup cell, one light output and the
/// UEM's other blocks (the charger, the A/D, the audio codec, the vibra's and the buzzer's PWM). The Nokia 1600's board
/// fits it. Answered by the `uemclite` register model, written against that phone's 7.02.
pub static UEMCLITE_2_2: CompanionPart = CompanionPart {
    id: "uemclite-2.2",
    title: "UEMCLite V2.2 WD ENA (TFBGA120)",
    nokia_code: Fact::Unknown("the parts list prints no code"),
    model: Fact::c(
        ModelKey("uemclite"),
        "survey:firmware (7.02: its power chip's field words, the register, the width and the bits of \
         each field)",
    ),
    facts: CompanionFacts::Uem(UemFacts {
        cbus_device: Fact::c(1, "survey:firmware (7.02: the device its register routines address)"),
        adc_channels: Fact::c(14, "survey:firmware (7.02: the read routine's bound 13, 0x01101748)"),
        adc_bits: Fact::c(10, "survey:firmware (7.02: CBusADCR and ADCSmpR read under 0x03FF)"),
        loops: Fact::Known(
            &SELFTEST_LOOPS_UEMCLITE,
            Ev::d("survey:firmware (7.02: the enables its loop tests set and clear; the pairs are the UEMK's)"),
        ),
    }),
};

/// The UEMEK's loops, in the firmware's order: the UEMK's seven, except that EARDATA → MICDATA is enabled by the second
/// device's `0x18` bit 3 set and its `0x16` bits 13–15 cleared (the UEMK uses `AudioBiasR` bit 3). The UEMEK builds'
/// loop test saves `0x15` bits 6–7, `0x16` bits 13–15 and `0x18` bit 3, sets `0x16`'s three to 0 and `0x18` bit 3 to 1,
/// closes the loop and restores them; the other loops touch the UEMK's device-1 bits, and the MBUS loop none
/// \[C:fw\]. Whether each test passes against the model is not read \[U\].
pub static SELFTEST_LOOPS_UEMEK: [UemLoop; 7] = [
    UemLoop {
        from: "EARDATA",
        to: "MICDATA",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[
            UemCond {
                reg: 0x18,
                mask: 0x0008,
                eq: 0x0008,
                device: Some(2),
            },
            UemCond {
                reg: 0x16,
                mask: 0xE000,
                eq: 0x0000,
                device: Some(2),
            },
        ],
    },
    SELFTEST_LOOPS_UEMK[1],
    SELFTEST_LOOPS_UEMK[2],
    SELFTEST_LOOPS_UEMK[3],
    SELFTEST_LOOPS_UEMK[4],
    SELFTEST_LOOPS_UEMK[5],
    SELFTEST_LOOPS_UEMK[6],
];

/// What the UEMEK answers: the UEM's register file at CBUS device 1 (the second device is the `uemek` model's), a
/// 10-bit A/D over sixteen channels, and its loops.
const UEMEK_FACTS: UemFacts = UemFacts {
    cbus_device: Fact::c(
        1,
        "survey:dossiers (the 66-row descriptor table's rows 1-40 at device 1, the UEM's file index for index; its \
         rows 48-65 at device 2)",
    ),
    adc_channels: Fact::c(
        16,
        "survey:dossiers (the read routine's bound 15: channels 0-14 on the wire, 15 as slot 8 behind the second \
         device's selector)",
    ),
    adc_bits: Fact::c(
        10,
        "survey:dossiers (CBusADCR read for the 10-bit result, as on the UEMK)",
    ),
    loops: Fact::Known(
        &SELFTEST_LOOPS_UEMEK,
        Ev::d("survey:dossiers (the loop test's saves and sets; the other loops the UEMK's, survey:boards)"),
    ),
};

/// UEMEK v2.0, the UEM's next generation: seven power modes, the charger, the A/D, the audio codec with the hands-free
/// amplifier, the vibra's and the buzzer's PWM, and a third light output. The 3220's board fits it. Answered by the
/// `uemek` register model: the UEM's file at CBUS device 1 (addressed by the descriptor table the 6220's late builds
/// carry), eighteen more registers at device 2, and `VersionR` answering type 8 version 2.0, which the firmware
/// requires. The v1.1 part (4371701) would take the same model with another version \[S\].
pub static UEMEK_2_0: CompanionPart = CompanionPart {
    id: "uemek-2.0",
    title: "UEMEK v2.0 (4376371)",
    nokia_code: Fact::c(4_376_371, "survey:dossiers (the catalog's silicon.pmic cells)"),
    model: Fact::c(
        ModelKey("uemek"),
        "survey:dossiers (the model written against this part's driver)",
    ),
    facts: CompanionFacts::Uem(UEMEK_FACTS),
};

/// UEME v2.0, the TIKU boards' companion: a 244-ball UEM with VAUX1-3 in place of VFLASH2, a second bank at CBUS
/// device 2, a stereo codec path and level shifters for a card. Only the schematics name it; its chip is marked
/// 4370945. Answered by the `uemek` model: its first board's build addresses it through the 66-row slot table that
/// model was written against, byte for byte.
pub static UEME: CompanionPart = CompanionPart {
    id: "ueme",
    title: "UEME v2.0 (TFBGA244, marked 4370945)",
    nokia_code: Fact::c(
        4_370_945,
        "survey:tiku-wd2: the TIKU EDGE schematics' symbol UEME_V2.0_TFBGA244, its chip marked 4370945; the parts list \
         has no line item for it",
    ),
    model: Fact::c(
        ModelKey("uemek"),
        "survey:boards (the TIKU EDGE board's build of record: its slot table, 66 rows, 58 with a register -- 40 at \
         device 1, 18 at device 2 -- byte for byte the table the UEMEK's model was written against)",
    ),
    facts: CompanionFacts::Uem(UemFacts {
        cbus_device: Fact::c(
            1,
            "survey:tiku-wd2: Nokia's x86 build of a TIKU EDGE product addresses the UEM at CBUS device \
             1 and its extended bank at device 2 (this fact holds the first; the pair is the UEMEK model's), \
             and ZOCUS, the current gauge, at device 4; prior:work: the UEM family answers device 1. The \
             record's 'device 6' (prior:work, from a third-party tool) is retired",
        ),
        adc_channels: Fact::c(
            16,
            "survey:boards (the build of record's read routine bounds the channel at 15: 0-14 on the wire, 15 as slot 8 \
             behind the second device's selector, as the UEMEK's)",
        ),
        adc_bits: Fact::d(10, "prior:work: the family's 10-bit slow ADC"),
        loops: Fact::Known(
            &SELFTEST_LOOPS_UEMEK,
            Ev::d(
                "survey:boards (the build of record's class 1 loop tests touch the slots these conditions name -- 0x0C, \
                 0x24 (the write port of 0x1B), device 2's 0x15, 0x16 and 0x18 -- through the UEMEK's table)",
            ),
        ),
    }),
};

/// UEME v2.0 "WDENA", lead-free, in its TFBGA244 (4376347): the power chip of the first UPP_WD2 v3.2E board (D250),
/// which a later board revision replaces with the UEMEK v2.0, "backwards compatible". The same UEME v2.0 as [`UEME`]
/// under its own code, answered by the same model; what its builds read of it beyond the CBUS device is not read.
pub static UEME_4376347: CompanionPart = CompanionPart {
    id: "ueme-4376347",
    title: "UEME v2.0 WDENA, lead-free (TFBGA244, 4376347)",
    nokia_code: Fact::c(
        4_376_347,
        wd2_manual!("02", "partslist p. 19: D250 'UEME v2.0 WDENA' lead-free TFBGA244"),
    ),
    model: Fact::d(
        ModelKey("uemek"),
        wd2_builds!(
            "(the retail build's cbus.dll addresses its registers at CBUS device 1 through UIF's CBUS port) [C:fw]; ",
            "UEME v2.0 by its parts list row, the die the TIKU EDGE boards' builds drive through the UEMEK model's ",
            "slot table byte for byte (survey:boards) [D]"
        ),
    ),
    facts: CompanionFacts::Uem(UemFacts {
        cbus_device: Fact::d(
            1,
            wd2_builds!(
                "(cbus.dll's one constant address word, 0x136 at 0x5036A660: register 0x16 of device 1, read, by the ",
                "UPP's CBUS address layout of register, device and read bit) [C:fw, D]"
            ),
        ),
        adc_channels: Fact::Candidates {
            values: &[
                (
                    16,
                    Ev::d(
                        "survey:boards (the UEME v2.0's builds on the TIKU EDGE boards bound the channel at 15: 0-14 on \
                         the wire, 15 behind the second device's selector, as the UEMEK's) [D]",
                    ),
                ),
                (11, Ev::c(wd2_manual!("07", "sysmod p. 7: 'an 11-channel 10-bit ADC'"))),
            ],
            chosen: 0,
        },
        adc_bits: Fact::c(10, wd2_manual!("07", "sysmod p. 7, p. 11-12: the 10-bit ADC")),
        loops: Fact::Known(
            &SELFTEST_LOOPS_UEMEK,
            Ev::d(concat!(
                "survey:boards (the UEME v2.0's loops on the TIKU EDGE boards' builds) [D]; census:dct4 flash, names ",
                "and platform: the builds name the loop self-tests (ST_EAR_DATA_LOOP_TEST, ST_MBUS_RX_TX_LOOP_TEST, ",
                "ST_SIM_CLK_LOOP_TEST, ST_SIM_IO_CTRL_LOOP_TEST, ST_TX_IDP_LOOP_TEST) [C:fw]; ",
                wd2_builds!(
                    "(4.0421.4's loop tests at 0x52A874CC-0x52A87CC6 set and restore the UEMEK builds' registers around ",
                    "LOOP(): device 2's 0x15 bits 6-7, 0x16 bits 13-15 and 0x18 bit 3 around EAR_DATA, the write port ",
                    "of 0x1B bit 10 around the TX loops (cbus.dll's row 0x24 at 0x5036B174: device 1, register 0x1B, ",
                    "written), 0x0C bit 5 around the SIM, AUX and SLEEP loops, none around MBUS) [C:fw]"
                )
            )),
        ),
    }),
};
