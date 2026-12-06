// SPDX-License-Identifier: MPL-2.0

//! The library census: a fact record per DCT-4, BB5 and DCT-3 image and package, read from the firmware, and its
//! roll-up. The records are read from the firmware itself: an inventory for emulator engineering.
//!
//! | Module | Does |
//! |---|---|
//! | [`record`] | the two records ([`ImageRecord`], [`PackageRecord`]) and their parts: what one JSON line holds |
//! | [`jsonl`] | a record as one JSON line and back; a record file checked against its schema |
//! | [`probe`] | the probes over a plaintext image: identity, silicon evidence, DSP programs, drivers and parts, platform; each a small module with its rule, its evidence class and a test on bytes synthesised in code |
//! | [`rollup`] | the records rolled up per product type: builds, image digests, DSP programs, silicon evidence, the BB5 and DCT-3 cells ([`rollup::cells`]) |
//! | [`export`] | the exports the product catalog is filled from: a record per build of each product type, a row per package, a row per image of a package |
//! | [`named`] | what a package's own name spells, for the packages that are listed and not opened (`[D]`) |
//!
//! What a record holds: addresses, sizes, counts, digests (SHA-256 of an image or a program), register-block bases,
//! JEDEC ids, and short identifiers as the image spells them (a driver's source name, an OS task's name, a self-test's
//! name, a version string). Never a passage, a byte range of firmware or a key. No per-handset security area is read:
//! a probe sees an image's code and tables, and the header fields it reads are the image's own layout (entry, end
//! pointer, the enciphered window's bounds).
//!
//! Evidence: every probe's rule is structural (a table found by its shape, an instruction by its encoding) and
//! says so in its module; what it returns is `[C:fw]` (read from the image) except where the module says `[D]` (a
//! boundary derived by a density rule). The census never reads a fact off a file's name; a package that names no
//! product is counted apart, under the designators its shelf (the folder it lies in) is named for, and the roll-up says
//! so (`[D]`).
//!
//! The crate takes bytes and returns records. Walking a library, opening packages and decrypting are the facade's
//! (`ngfxe_fw_facade::census`); files and threads are the command line's (`ngfxe-fw census`).

#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]
// the probes take the code ranges of an image as a slice of ranges; a test's image is one range
#![cfg_attr(test, allow(clippy::single_range_in_vec_init))]

pub mod export;
pub mod jsonl;
pub mod named;
pub mod probe;
pub mod record;
pub mod rollup;

pub use record::{ImageRecord, PackageRecord};

/// Appends `x` to `v` unless `v` holds it already: a list of each value once, in the order first met (the probes',
/// the roll-up's and a product's cells').
pub(crate) fn push_unique<T: PartialEq>(v: &mut Vec<T>, x: T) {
    if !v.contains(&x) {
        v.push(x);
    }
}
