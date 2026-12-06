// SPDX-License-Identifier: MPL-2.0

//! Nokia flash files: Phoenix TLV containers (.fls/.fia) with records, sums and address spaces, BB5 partitions, DCT-3
//! FIASCO.
//!
//! Re-implemented from measurements; TriX and the reference tools' parser are descriptions and a black-box oracle
//! only. One Phoenix container parser for every type the archive holds and, beside it, what BB5's partitions hold, the
//! DCT-3 FIASCO block stream and the enciphered TDMA/CDMA images, recognised only. `no_std + alloc`, bounded and typed,
//! never panicking on hostile input.
//!
//! | module | what |
//! |---|---|
//! | [`header`] | the shared header, the sniff, the token walk with the kb's `(type, id)` width table |
//! | [`record`] | the `A2`/`B2` record stream: `0x14`, `0x2E`, `0x20`/`0x21`/`0x25`/`0x26`, `0x28`, `0x54`/`0x5D` |
//! | [`sum`] | one's- and two's-complement sums, XOR16 (BE), XOR32 (LE) |
//! | [`space`] | records → address spaces (`Cpu`, `MassMemory`, `Bt`, `Disk28`, `Bb5Dev`), flattened with fill `0xFF` |
//! | [`bb5`] | `B2`'s tokens, block and certificate headers, the common header and its SHA-1, the TOC, the partitions |
//! | [`model`] | a parsed container: what its payload is ([`FlashContent`]), checks, diagnostics |
//! | [`format`] | the registry handlers `phoenix.a0` … `phoenix.b3` and their container (`@flash:<space>` views) |
//! | [`fiasco`] | `phoenix.fiasco`: the DCT-3 FIASCO block stream, both sums, streams, the `@flash` image at `address − 0x200000` |
//! | [`crypted`] | `raw.tdma-crypted`: the enciphered TDMA/CDMA flash images, recognised and reported `Encrypted` |
//!
//! The container never decrypts: an MCU image's `@flash:cpu` is ciphertext, which `ngfxe-fw-crypt` decrypts with
//! `ngfxe-fw-mcu`'s image facts.
//!
//! The reference parser's defects are not reproduced: `0x21` is six bytes with no payload; `E4`/`E5`/`EA` of
//! `B0`/`B1`/`B3` are `u16`; `N = 0` is a container; the walk counts `N` tokens.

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
#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

extern crate alloc;

pub mod bb5;
pub mod crypted;
pub mod fiasco;
pub mod format;
pub mod header;
pub mod model;
pub mod record;
pub mod space;
pub mod sum;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::format::Format;

pub use format::PhoenixFormat;
pub use header::{Header, Kind, sniff};
pub use model::{FlashContent, Phoenix};
pub use record::{Body, Record};
pub use space::{SpaceId, SpaceView, Spaces};

/// This family's FormatIds in one place: what a caller compares a node's format with. A container type's id is its
/// [`Kind::format_id`](crate::Kind::format_id) (`phoenix.a0` … `phoenix.b3`).
pub mod ids {
    /// The family prefix of every id here but [`CRYPTED`]'s, which is `raw.`: the container types' and FIASCO's.
    pub const FAMILY: &str = "phoenix";

    pub use crate::crypted::CRYPTED;
    pub use crate::fiasco::FIASCO;
}

/// This family's formats: the Phoenix container types in type-byte order, then the DCT-3 FIASCO stream and the
/// enciphered TDMA/CDMA images.
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    Kind::ALL
        .into_iter()
        .map(|k| Box::new(PhoenixFormat(k)) as Box<dyn Format>)
        .chain([
            Box::new(fiasco::FiascoFormat) as Box<dyn Format>,
            Box::new(crypted::CryptedFormat),
        ])
        .collect()
}
