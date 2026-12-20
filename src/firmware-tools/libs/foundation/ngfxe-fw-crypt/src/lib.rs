// SPDX-License-Identifier: MPL-2.0

//! Cipher profiles, DCT4Crypt and the TIKU/WD2 cipher: dispatch, key recovery and verification ladders, the
//! plaintext guard.
//!
//! Re-implemented from measurements and published descriptions, never ported from `decr.c`, TriX or the reference
//! tools' decryptor, which are facts and a black-box oracle only. `no_std + alloc`, no I/O, no global state.
//!
//! | module | what |
//! |---|---|
//! | [`lqc`] | the linear–quadratic halfword cipher both are instances of |
//! | [`dct4crypt`] | DCT4Crypt's bases (big-endian halfwords), the key type |
//! | [`tiku`] | the TIKU/WD2 cipher's bases (little-endian halfwords), the window descriptor, Nokia's stored checksum and the keys it admits |
//! | [`profile`] | dispatch on `(C2, C3)` against the kb's profile table (`ngfxe_fw_kb::ciphers::CIPHER_PROFILES`) |
//! | [`region`] | the regions a ladder works over; which bytes are ciphertext |
//! | [`guard`] | the plaintext guard: no cipher over plaintext |
//! | [`ladder`] | the key-recovery and verification ladders: no output unless a key verifies |
//! | [`data`] | a build's data file (a pack) under the key of the build's own MCU image |
//!
//! DCT4Crypt and the TIKU/WD2 transform are decrypted (TIKU's key from Nokia's own checksum at `+0x170`, verified on
//! every TIKU MCU image; a WD2 core's key by the statistical mode, proven by Nokia's ROM digests at `0x8F00`). The
//! `.fia` loader cipher and the others have no cipher id (`Encrypted{cipher: None}` belongs to the format that finds
//! them); the identity ("Claudia") cipher is out of scope. No key value is in this crate: every key is recovered per
//! image from the image's own bytes, and the constants are the algorithm's bases, facts.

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

pub mod data;
pub mod dct4crypt;
pub mod guard;
pub mod ladder;
pub mod lqc;
pub mod profile;
pub mod region;
pub mod tiku;

pub use dct4crypt::Key;
pub use ladder::{Candidates, Decrypted, ImageOracles, Refused, Report, decrypt};
pub use profile::{Chosen, Dispatch, dispatch, dispatch_flat_mcu};
pub use region::Region;
