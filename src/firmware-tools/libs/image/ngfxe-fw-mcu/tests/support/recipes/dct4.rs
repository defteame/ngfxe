// SPDX-License-Identifier: MPL-2.0

//! The recipe of the DCT-4 landmark set: where each variant is cut, how long it is, and which bytes are forced wild or
//! kept beyond the derived mask (every donor, address, length, isa, wild/keep index, addend and lit_off as recorded);
//! the set it derives is the RH-20 landmark set of record without its bytes, variant
//! for variant (`tests/corpus.rs`). Donors are paths relative to the corpus root.

use ngfxe_fw_mcu::sig::{Isa, Kind};

use crate::recipe::{Cut, RecipeSig, SigRecipe};

/// The DCT-4 set's recipe.
pub(crate) const DCT4: SigRecipe<'static> = SigRecipe {
    name: "dct4",
    what: "The DCT-4 S40 landmarks: the addresses the emulator intercepts (`assert_fail`, `hw_reset_generate`) and \
           the ones its tests need (`hw_cbus_ready`, `delay`, `delay_k`, `cp15_veneer`), resolved in every build.",
    flash_base: 0x0100_0000,
    sigs: &[
        RecipeSig {
            name: "assert_fail",
            kind: Kind::Code,
            what: "assert(expr,file,line) handler; r0=expr r1=file r2=line, ends in reset(0x0D). Anchor 0x0135C00E in \
                   04.08, 0x012A8CB2 in 06.34.",
            variants: &[
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                    donor_va: 0x0135_C00E,
                    len: 30,
                    wild: &[3, 7, 9, 11, 17, 19, 21, 22, 23],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "ADS/RVCT form: 5x mov, call, 3x mov, adr|ldr fmt, printf, movs r0,#0x0D. 16 images. Byte \
                          22-23 is wild because 6610/7210-05.52 use `ldr r0,[pc]` where the rest use `adr r0`.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/6610-04.74.bin",
                    donor_va: 0x012E_EE86,
                    len: 24,
                    wild: &[21],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "assertlib.c form with `subs r7,#8`. 3 images (6610/7210-04.74, 7250-03.62).",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/7250-03.12.bin",
                    donor_va: 0x011B_49EC,
                    len: 22,
                    wild: &[19],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "assertlib.c form WITHOUT `subs r7,#8`. 1 image.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/6200-03.11.bin",
                    donor_va: 0x0138_07EC,
                    len: 24,
                    wild: &[9],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "early form, `ldr r6,[pc]` + in-place counter. 1 image.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh30-03.08.bin",
                    donor_va: 0x0133_27E0,
                    len: 26,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "'%s, file %s, line %d' form; prints and RETURNS (pop;bx r3). 3 images \
                          (rh30-03.08/03.12/03.13).",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh30-04.16.bin",
                    donor_va: 0x013E_E914,
                    len: 28,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "piecewise-string form: 'assertion failed: ' / ', file ' / ', line '. 3 images \
                          (rh30-04.16/04.17/04.18).",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh30-05.34.bin",
                    donor_va: 0x0114_1DF0,
                    len: 24,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "'Assertion failed @ LR = 0x%08X' form. NO prologue: it reads lr directly (`mov r1,lr; subs \
                          r1,#5`) and never returns. 3 images (rh30-05.29/05.31/05.34).",
                },
            ],
        },
        RecipeSig {
            name: "hw_reset_generate",
            kind: Kind::Code,
            what: "reset(reason): stashes reason in retained RAM, drains the STI FIFO, writes CTSI+0x00 = \
                   (reason==0x0C ? 8 : 4), then spins. Anchor 0x0134CF3C in 04.08.",
            variants: &[Cut {
                isa: Isa::Thumb,
                donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                donor_va: 0x0134_CF3C,
                len: 22,
                wild: &[16],
                keep: &[],
                addend: 0,
                lit_off: None,
                why: "One shape in 30/30. Byte 16-17 is wild because 7250-03.12 uses `ldr r0,[pc]` where the rest use \
                      `adr r0`.",
            }],
        },
        RecipeSig {
            name: "hw_cbus_ready",
            kind: Kind::Code,
            what: "CBUS ready poll: 1024-iteration timeout around `ldrh r0,[cbus,#0x22]; lsls r0,#21`. Anchor \
                   0x0134B37C in 04.08.",
            variants: &[
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                    donor_va: 0x0134_B37C,
                    len: 44,
                    wild: &[3, 9, 12, 13, 14, 15, 43],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "29 images. Bytes 12-15 are wild as a unit: from 05.15 on, the compiler emits `ldr r5,[pc]` \
                          BEFORE `lsls r4,r4,#10` instead of after -- a reorder, not an immediate, so only a hole spans \
                          both orders.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/6020-RM30-03.52.bin",
                    donor_va: 0x0109_3244,
                    len: 36,
                    wild: &[1, 4, 5, 6, 7, 35],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "1 image: RM-30 drops the leading fast-path `ldrh/lsls/bmi`, so the function is 8 bytes \
                          shorter at the front. Same tail.",
                },
            ],
        },
        RecipeSig {
            name: "delay",
            kind: Kind::Code,
            what: "the PDRAM busy-wait body. In 04.08 it lands at RAM 0x24F8, in 06.34 at RAM 0x24A8.",
            variants: &[
                Cut {
                    isa: Isa::Arm,
                    donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                    donor_va: 0x016E_4CAC,
                    len: 16,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "ARM/umull form, 20 images. CP15 veneer at body+0x30.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/3100-RH19-03.10.bin",
                    donor_va: 0x0153_466C,
                    len: 14,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "Thumb/muls form, the ten short-stub images. CP15 veneer at body+0x14.",
                },
            ],
        },
        RecipeSig {
            name: "delay_k",
            kind: Kind::Literal,
            what: "the RAM address of delay's calibration word K, read from the routine's literal pool: 0x00035078 in \
                   04.08 and 0x0005F644 in 06.34, with neither number in the set.",
            variants: &[
                Cut {
                    isa: Isa::Arm,
                    donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                    donor_va: 0x016E_4CAC,
                    len: 16,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: Some(0x2C),
                    why: "same ARM body; the pointer sits at body+0x2C, loaded by the `ldr r1,[pc,#0x30]` eight bytes \
                          before the body.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/3100-RH19-03.10.bin",
                    donor_va: 0x0153_466C,
                    len: 14,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: Some(0x10),
                    why: "same Thumb body; the pointer sits at body+0x10.",
                },
            ],
        },
        RecipeSig {
            name: "cp15_veneer",
            kind: Kind::Code,
            what: "Thumb->ARM veneer that drains the write buffer: `bx pc; nop; mcr p15,0,r0,c7,c10,1; mcr \
                   p15,0,r0,c7,c10,4; bx lr`.",
            variants: &[Cut {
                isa: Isa::Arm,
                donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                donor_va: 0x016E_4CDC,
                len: 16,
                wild: &[],
                keep: &[],
                addend: 0,
                lit_off: None,
                why: "Literal, unmasked, 30/30 -- the one landmark that needs no mask at all.",
            }],
        },
    ],
};
