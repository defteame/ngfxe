// SPDX-License-Identifier: MPL-2.0

//! The recipe of the 8310's 06.20 landmark set: the reset routine and the wait for the CBUS, cut from 06.20 itself,
//! where the DCT-4 set's windows match neither, and the DCT-4 set's other four as they are. The busy-wait loop and its
//! calibration word resolve on 06.20. Its assert handler is left out on purpose (`assert_fail` below says why). The
//! write buffer's veneer doesn't resolve either: this software reaches the ARM's CP15 through a table of single
//! accesses (`0x012D99E4` is the write buffer's) and has no routine of that shape. The 06.20 build names the set
//! (`ngfxe_products_upp`'s NHM-7 row); each window it adds matches 06.20 once and none of the 33 decrypted images of
//! other phones beside it. The donor is the decrypted MCU image the factory's die of 06.20 holds, cut from the die and
//! held to the die stamp's SHA-256 of it; it lies in the corpus beside the decrypted siblings, not among them.

use ngfxe_fw_mcu::sig::{Isa, Kind};

use super::dct4;
use crate::recipe::{Cut, RecipeSig, SigRecipe};

/// The donor: 06.20's decrypted MCU image.
const DONOR: &str = "2-firmware/donors/8310-NHM7-06.20.bin";

/// The 8310's 06.20 set's recipe.
pub(crate) const DCT4_0620: SigRecipe<'static> = SigRecipe {
    name: "dct4_0620",
    what: "The DCT-4 landmarks of the 8310's 06.20: the reset routine and the wait for the CBUS cut from 06.20 itself \
           (the DCT-4 set matches neither there), the DCT-4 set's other four as they are.",
    flash_base: 0x0100_0000,
    sigs: &[
        RecipeSig {
            what: "The DCT-4 set's windows, which match nothing in 06.20: its own handler (0x012F4758) is left out, \
                   since every assertion that ends this software goes through the reset routine with the code 0x0D, \
                   and the handler returns without a reset while the word at 0x0004389C is 1, 2 or 3, where a stop at \
                   it would end a run that goes on.",
            ..dct4::DCT4.sigs[0]
        },
        RecipeSig {
            name: "hw_reset_generate",
            kind: Kind::Code,
            what: "06.20's reset routine, read: it keeps the reason, traces its own name, waits for the serial link \
                   and writes 8 (reason 0x0C) or 4 (any other) to the reset register 0x06010000, then spins. 26 calls. \
                   Anchor 0x012D7454.",
            variants: &[Cut {
                isa: Isa::Thumb,
                donor: DONOR,
                donor_va: 0x012D_7454,
                len: 42,
                wild: &[],
                keep: &[],
                addend: 0,
                lit_off: None,
                why: "its entry to its third call: the reason kept on the stack and in RAM, its name's text and the \
                      two trace calls.",
            }],
        },
        RecipeSig {
            name: "hw_cbus_ready",
            kind: Kind::Code,
            what: "06.20's wait for the CBUS, read: at most 1,024 looks at bit 10 of 0x06010422. Anchor 0x012D6C48.",
            variants: &[Cut {
                isa: Isa::Thumb,
                donor: DONOR,
                donor_va: 0x012D_6C48,
                len: 34,
                wild: &[],
                keep: &[],
                addend: 0,
                lit_off: None,
                why: "its entry to its first return, the counting loop within.",
            }],
        },
        dct4::DELAY,
        dct4::DELAY_K,
        dct4::CP15_VENEER,
    ],
};
