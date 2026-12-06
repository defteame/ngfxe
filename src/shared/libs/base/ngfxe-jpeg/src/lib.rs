// SPDX-License-Identifier: MPL-2.0

//! What baseline JPEG encoders share: T.81 Annex K's tables, IJG quality scaling, Huffman codes and an FF-stuffing bit
//! writer.
//!
//! An encoder keeps what makes its stream its own: its forward DCT, its colour conversion, how it takes a quality off
//! the scale, its segments.
//!
//! - [`ZIGZAG`], [`LUMA_QUANT`] and [`CHROMA_QUANT`], and the four Huffman tables [`DC_LUMA`], [`AC_LUMA`],
//!   [`DC_CHROMA`] and [`AC_CHROMA`]: T.81's figure A.6 and Annex K's example tables (K.1, K.2 and K.3's four).
//! - [`Quality`]: the IJG quality scale, and a quantisation table scaled at a quality.
//! - [`Codes`]: a Huffman table's code and length by symbol (Annex C).
//! - [`BitWriter`]: the entropy-coded bits, most significant first, a `00` stuffed after each `FF`, into a [`Sink`]
//!   (a caller's buffer, [`Bounded`], or a `Vec<u8>`).
//! - [`put_block`]: a quantised block's entropy coding (T.81 F.1.2).
//!
//! `no_std` + `alloc` (the `Vec` sink alone); integer arithmetic only; nothing here panics.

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

mod bits;
mod block;
mod huffman;
mod quality;
mod tables;

pub use bits::{BitWriter, Bounded, Sink};
pub use block::put_block;
pub use huffman::Codes;
pub use quality::Quality;
pub use tables::{AC_CHROMA, AC_LUMA, CHROMA_QUANT, DC_CHROMA, DC_LUMA, HuffmanTable, LUMA_QUANT, ZIGZAG};
