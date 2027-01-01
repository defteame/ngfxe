// SPDX-License-Identifier: MPL-2.0

//! MCU image facts for the tools and the emulator: header, identity, entry, checksum, landmarks, the PM directory, the
//! DSP image.
//!
//! Each fact is parsed from the images, one implementation for the tools and the emulator. Most modules read DCT-4
//! images; [`dct3`] reads DCT-3's, [`tiku`] TIKU's, [`wd2`] WD2 cores', and [`ident`] has BB5's rule too.
//!
//! | Module | Facts |
//! |---|---|
//! | [`header`] | the header fields at their fixed offsets, the PPM base at `+0x8C` |
//! | [`span`] | the MCU span from the end pointer |
//! | [`ident`] | the identity block (version, date, type designator) |
//! | [`entry`] | the entry word and its decode |
//! | [`facts`] | what is derived from an image before a machine is built |
//! | [`checksum`] | the closed-interval MCU checksum |
//! | [`scatter`] | the RW scatter record: one row of the linker's region table |
//! | [`sig`] | landmark signatures (`docs/formats/signatures.md`): the built-in sets as code ([`sig::DCT4`], [`sig::DCT4_UEM`]), a `--signatures` file read |
//! | [`thumb`] | the Thumb idioms tables are found by: the literal load, the compare with an immediate, the branch if lower |
//! | [`uem`] | the UEM driver's `uem_bits[]` and power-on table, located by landmark and read from each build |
//! | [`flash`] | whether the image's table of flash parts lists a part |
//! | [`hwversion`] | whether the permanent memory on a flash has the phone's hardware version |
//! | [`pmdir`] | the PM record-type directory, the PMM geometry read from it, the SW type the image's validity test expects |
//! | [`regions`] | the linker's region table (either byte order): the RAM areas, flash windows and hardware blocks' bases, and the initialised regions before them |
//! | [`verify`] | a decrypt's image oracles: end pointer, checksum, banner, a WD2 core's ROM digests |
//! | [`dct3`] | DCT-3 images: the version block, the fw id, the language pack's header |
//! | [`dsp`] | the DSP image: region, vector table and classes, the reset handler's tables, `IVPD`/`IVPH`, `main` |
//! | [`tiku`] | TIKU images (little-endian, two DSPs): the header, the two DSP programs and what loads them, the chip's own tables |
//! | [`wd2`] | WD2 cores (Symbian on EKA1): the boot memory maps, the ROM's virtual space, Nokia's ROM digests and their check, the DSP program as its own reset handler reads it |
//!
//! Each refusal is an error variant named by its result code (`ERR_*`). The corpus tests (`tests/corpus.rs`) hold the
//! facts of every corpus image and the six dies to the values recorded on the reference implementation.
//!
//! The machine takes these as plain facts (numbers, strings, byte ranges): no tools type crosses into an emulator
//! crate; the node crate converts. Depends only on the base crates, `ngfxe-isa-c55x`, `ngfxe-isa-arm` (the entry
//! branch) and `ngfxe-fw-core`. It never depends on the kb, so regenerating the census rebuilds no session or app shell
//! (`repo-policy.toml`'s `[layers.forbidden]`).

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

extern crate alloc;

pub mod checksum;
pub mod dct3;
pub mod dsp;
pub mod entry;
pub mod facts;
pub mod flash;
pub mod header;
pub mod hwversion;
pub mod ident;
pub mod pmdir;
pub mod regions;
pub mod scatter;
pub mod sig;
pub mod span;
pub mod thumb;
pub mod tiku;
pub mod uem;
pub mod verify;
pub mod wd2;

pub use facts::{DCT4_LINK_BASE, ImageFacts, LITTLE_ENDIAN_MARKS, image_facts, little_endian_identity};
