// SPDX-License-Identifier: MPL-2.0

//! The recipe of the UEM driver's table loads: the PC-relative load of `uem_bits[]`'s address in `hw_uem_read` and
//! the one of the power-on table's address in `hw_uem_init`. Each landmark resolves to the load's own address;
//! [`ngfxe_fw_mcu::uem`] decodes the load, reads the table at the address it loads, and the row count the driver's
//! bound check states.
//!
//! The tables are the firmware's, read from each build: this set finds each build's own. Cut by hand from the donors'
//! disassembly; `addend` is the load's offset in the window.

use ngfxe_fw_mcu::sig::{Isa, Kind};

use crate::recipe::{Cut, RecipeSig, SigRecipe};

/// The UEM set's recipe.
pub(crate) const DCT4_UEM: SigRecipe<'static> = SigRecipe {
    name: "dct4_uem",
    what: "The UEM driver's table loads, which `ngfxe_fw_mcu::uem::locate` resolves to read each build's \
           `uem_bits[]` and power-on table.",
    flash_base: 0x0100_0000,
    sigs: &[
        RecipeSig {
            name: "uem_bits_ldr_word",
            kind: Kind::Code,
            what: "The load of uem_bits[]'s address in hw_uem_read, in a build whose rows are packed words (per \
                   descriptor index one big-endian word: width minus one, access class, shadow slot, wire register). \
                   04.08: the load at 0x0134D610, the table at 0x016BB428.",
            variants: &[
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                    donor_va: 0x0134_D610,
                    len: 16,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "The asserting form: the load, the index times four, the row's word, the access class by two \
                          shifts, the shadow test; the bound check and its assert sit before the load. 17 images.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh30-03.08.bin",
                    donor_va: 0x012C_513C,
                    len: 16,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "The release form with the index already extracted: no bound check. 3 images \
                          (rh30-03.08/03.12/03.13).",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh30-04.16.bin",
                    donor_va: 0x012E_37AA,
                    len: 16,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "The release form with the load scheduled before the index extraction: no bound check. 3 \
                          images (rh30-04.16/04.17/04.18).",
                },
            ],
        },
        RecipeSig {
            name: "uem_bits_ldr_byte",
            kind: Kind::Code,
            what: "The load of uem_bits[]'s address in hw_uem_read, in a build whose rows are four bytes (width minus \
                   one, access class, shadow slot, wire register) and whose descriptor index takes seven bits. 06.34: \
                   the load at 0x0122DFC0, the table at 0x016EB820.",
            variants: &[
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh20-06.34.bin",
                    donor_va: 0x0122_DFC0,
                    len: 16,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "The asserting form: the load, the index times four added to the table, the access-class \
                          byte, the shadow test, the shadow-slot byte. 3 images (6020-RM30-03.52, rh20-06.29, \
                          rh20-06.34).",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh30-05.34.bin",
                    donor_va: 0x012E_B79A,
                    len: 16,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "The release form: no bound check. 3 images (rh30-05.29/05.31/05.34).",
                },
            ],
        },
        RecipeSig {
            name: "uem_boot_ldr",
            kind: Kind::Code,
            what: "The load of the power-on table's address in hw_uem_init, whose loop walks eight-byte entries \
                   {descriptor, value, pad} until the descriptor reads zero and writes each through hw_uem_write. \
                   04.08: the load at 0x0134D724, the table at 0x016E0DAC.",
            variants: &[
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh20-04.08.bin",
                    donor_va: 0x0134_D722,
                    len: 24,
                    wild: &[],
                    keep: &[],
                    addend: 2,
                    lit_off: None,
                    why: "The counter cleared before the load; the loop's entry stride and value offset are in the \
                          window. 20 images.",
                },
                Cut {
                    isa: Isa::Thumb,
                    donor: "2-firmware/decrypted-siblings/rh20-05.15.bin",
                    donor_va: 0x013A_133E,
                    len: 24,
                    wild: &[],
                    keep: &[],
                    addend: 0,
                    lit_off: None,
                    why: "The load before the counter is cleared. 10 images.",
                },
            ],
        },
    ],
};
