// SPDX-License-Identifier: MPL-2.0

//! Checksums and hashes both tracks share: FNV-1a and named folds, sums, CRCs, MD5, SHA-1, SHA-256, HMAC, SplitMix64,
//! `CodeId`. A crate that needs one of these uses it from here.
//!
//! Every named fold of the emulator is here, each specified to the byte in
//! [`docs/formats/hash-folds.md`](../../../../../../docs/formats/hash-folds.md):
//!
//! | Fold | Here | `hash-folds.md` |
//! |---|---|---|
//! | FNV-1a-64 over bytes | [`fnv::fnv1a64`] | `#fnv-1a-64-over-bytes` |
//! | FNV-1a-64 over 32-bit words, least-significant byte first | [`fnv::fnv1a64_u32_le`] | `#fnv-1a-64-over-little-endian-words` |
//! | FNV-1a-64 over 16-bit words, least-significant byte first (the HLE's layout digest) | [`fnv::fnv1a64_u16_le`] | `#fnv-1a-64-over-little-endian-words` |
//! | the boot-guard fold (words most-significant byte first) | [`fold::boot_guard`] | `#the-boot-guard-fold` |
//! | the LST1 `S`-record fold (FNV-1 order over words) | [`fold::lst1`] | `#the-lst1-step-fold` |
//! | the boot-order trace fold over MMIO records, one record a step | [`fold::boot_order_record`] | `#the-boot-order-trace-fold` |
//! | the screen hash over an RGB888 region | [`fold::screen_hash`] | `#the-screen-hash` |
//!
//! The test vectors in `tests/fold_vectors.rs` were recorded on the reference implementation
//! (`docs/architecture/overview.md#the-reference-implementation`) over synthetic inputs; the format document gives the
//! inputs (`#test-vectors`).
//!
//! - [`sum`]: the DCT-4 MCU checksum's arithmetic ([`sum::be16_sum`]) and a zlib stream's Adler-32.
//! - [`crc`]: CRC-32 for inputs held in memory (the formats' streams keep `crc32fast`), IrLAP's CRC-16/X.25 and the
//!   phone's file CRC (the FileManager CRC).
//! - [`hash`]: MD5, SHA-1 and SHA-256 behind facades, a SHA-256 in hex ([`sha256_hex`]) and HMAC over SHA-256 and
//!   SHA-1. Hexadecimal and Base64 are `ngfxe-bytes`', re-exported here.
//! - [`mix`]: SplitMix64, the seeded randomness of the emulator's far ends and the test fixtures.
//! - [`CodeId`]: a program's identity, the SHA-256 of its bytes.
//!
//! A sum one format alone uses stays with that format (`ngfxe-fmt-phoenix`'s `sum`). Test oracles keep independent
//! copies, written from the specifications and never from this code: `ngfxe-testkit`'s `reference` (CRC-32, the
//! FileManager CRC and the MCU checksum, bit by bit) and its ZipCrypto step, and `ngfxe-c55x-ref`'s SplitMix64.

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

mod code_id;
pub mod crc;
pub mod fnv;
pub mod fold;
pub mod hash;
pub mod mix;
pub mod sum;

pub use code_id::CodeId;
pub use crc::{Crc32, crc32};
pub use hash::{
    Hex, HexDigits, HexSpaced, HexUpper, Md5, Sha1, Sha256, hmac_sha1, hmac_sha256, is_lower_hex, md5, sha1, sha256,
    sha256_hex, unhex, unhex_lower, unhex_vec,
};
pub use ngfxe_bytes::base64::{base64, unbase64};
