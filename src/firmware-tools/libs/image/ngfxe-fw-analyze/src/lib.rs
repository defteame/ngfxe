// SPDX-License-Identifier: MPL-2.0

//! The Lead3 DSP image analysed: descent, coverage, port and MMR census, call graph, jump and function tables, TIKU's
//! programs.
//!
//! | Module | Does | Origin |
//! |---|---|---|
//! | [`c55x`] | the Lead3 DSP image analysed: recursive descent, per-KiB coverage, the port and MMR census joined to the MCU's block map; TIKU's two programs over the view their loaders leave, every byte classed | the DSP image as measured |
//! | [`audio`] | compressed audio found by its framing: chains of MPEG audio or ADTS frames | the formats' published framing (ISO/IEC 11172-3, 13818-3, 13818-7) |
//! | [`stats`] | byte statistics in integers: fixed-point `log2`, entropy, chi-square against uniform | the textbook measures |

#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod audio;
pub mod c55x;
pub mod stats;
