// SPDX-License-Identifier: MPL-2.0

//! The recipe of the 3220's 06.22 landmark set: the two landmarks the emulator intercepts, cut from 06.22 itself, where
//! the DCT-4 set's windows match neither, and the DCT-4 set's other four as they are (they resolve on 06.22). The
//! 06.22 build names it (`ngfxe_products_upp`'s RH-37 rows), and the 6020's 05.22 does too (its RM-30 rows): the set's
//! windows match the 6020's builds from 04.50 to 05.22, the two once each (05.22: `0x0138B898`, `0x010CA7A8`), where
//! the DCT-4 set's match neither, and neither 03.52 nor 03.92, where the DCT-4 set resolves all six. Every other build
//! keeps the DCT-4 set, so the replay logs recorded with it still replay. The donor is the decrypted MCU image the
//! factory's die of 06.22 holds, cut from the die and held to the die stamp's SHA-256 of it; it lies in the corpus
//! beside the decrypted siblings, not among them.

use ngfxe_fw_mcu::sig::{Isa, Kind};

use super::dct4;
use crate::recipe::{Cut, RecipeSig, SigRecipe};

/// The donor: 06.22's decrypted MCU image.
const DONOR: &str = "2-firmware/donors/3220-RH37-06.22.bin";

/// The 3220's 06.22 set's recipe.
pub(crate) const DCT4_0622: SigRecipe<'static> = SigRecipe {
    name: "dct4_0622",
    what: "The DCT-4 landmarks of the 3220's 06.22: the assert handler and the reset routine cut from 06.22 itself \
           (the DCT-4 set matches neither there), the DCT-4 set's other four as they are.",
    flash_base: 0x0100_0000,
    sigs: &[
        RecipeSig {
            name: "assert_fail",
            kind: Kind::Code,
            what: "06.22's assert handler, by inference: it saves its return address, prints its one \"assertion\" \
                   text with that address (the call site: the 'Assertion failed @ LR' form three RH-30 builds have), \
                   then passes the assertion-failed reset code 0x0D to a reset routine and never returns; 3,112 calls \
                   (5140 03.17's handler has 2,887), none taken in a boot to idle. No run has reached it yet. Anchor \
                   0x013500A0.",
            variants: &[Cut {
                isa: Isa::Thumb,
                donor: DONOR,
                donor_va: 0x0135_00A0,
                len: 28,
                wild: &[],
                keep: &[],
                addend: 0,
                lit_off: None,
                why: "its entry to its branch away: the push, its own return address read, the text, two calls, the \
                      reset code and its call.",
            }],
        },
        RecipeSig {
            name: "hw_reset_generate",
            kind: Kind::Code,
            what: "06.22's reset routine, measured: the legacy boot ROM's run enters it with the undefined \
                   instruction's code 0x0E, just before its own trace text and the reset's write, five times in 10 M \
                   steps. Anchor 0x010CA768.",
            variants: &[Cut {
                isa: Isa::Thumb,
                donor: DONOR,
                donor_va: 0x010C_A768,
                len: 36,
                wild: &[],
                keep: &[],
                addend: 0,
                lit_off: None,
                why: "its entry to its third call: the push, a call, the retained word stored, its trace text and \
                      its call.",
            }],
        },
        dct4::HW_CBUS_READY,
        dct4::DELAY,
        dct4::DELAY_K,
        dct4::CP15_VENEER,
    ],
};
