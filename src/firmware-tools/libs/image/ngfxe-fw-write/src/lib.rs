// SPDX-License-Identifier: MPL-2.0

//! Writers: the die layout, the laid die with its recorded lines and refusals, the PMM writer, the static die builder.
//!
//! | Module | What | From |
//! |---|---|---|
//! | [`layout`] | the die's layout: where the language pack's window, a content image and the permanent memory lie on the NOR, from the image's header and its containers' erase areas, else the reference implementation's constants | the image's header, the containers |
//! | [`lay`](mod@lay) | the laid die: `ngfxe run --firmware\|--flash [--pmm] [--ppm]` on the board's NOR, with the recorded lines and refusals | the reference implementation's laying |
//! | [`pmm`] | the PMM writer: `.pm` records or the virgin set → the flat PMM (device 0, the SW-type record) | the recorded PMMs |
//! | [`again`] | a record written again on a store a phone has kept: the new copy at a page's free end, the old one retired | the phones' own writes, run |
//! | [`pmmcat`] | the same on the older store (`PMMCAT` pages: the 2300's, the 1600's, the 8310's), inside the permanent memory's area only | the phones' own writes, run |
//! | [`die`] | the static die: MCU runs, window, PMM, unit data, blobs, with the die checks | what a Phoenix flash leaves, held to the laid die |
//!
//! Host-free: bytes in, bytes out. What the host found in place of a file's bytes is data ([`lay::Content`]), so each
//! refusal lands at its point in the sequence with the recorded words and exit status ([`lay::Refusal`]). Depends only
//! on the base crates, `ngfxe-fw-mcu` (for the image facts) and `ngfxe-fw-core`; never on the kb (`repo-policy.toml`'s
//! `[layers.forbidden]`), a format crate, `ngfxe-fmt-pm` (the PMM reader shares no code with the writer) or an emulator
//! crate: the machine takes the die as bytes.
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

pub mod again;
pub mod die;
pub mod lay;
pub mod layout;
pub mod pmm;
pub mod pmmcat;
