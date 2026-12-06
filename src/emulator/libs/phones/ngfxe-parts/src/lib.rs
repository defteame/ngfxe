// SPDX-License-Identifier: MPL-2.0

//! The part catalogue: dies, companions, memories, panels, cameras and the other parts boards fit — never products.
//!
//! Each literal is an `ngfxe-desc` descriptor whose hardware facts are `Fact`s citing their source by its id in the
//! product catalog's `sources.yaml`. A literal shared between parts (two companions answered by one register model, one
//! sector map for three NOR dies) says why, with the measurement.
//!
//! No product is named in code (the model-names rule; a comment may name one as provenance). The boards that fit these
//! parts are in `ngfxe-products-*`.
//!
//! Feature `sketches` adds the parts only the descriptor sketches fit.

#![no_std]

pub mod audio;
pub mod camera;
pub mod combo;
pub mod fm;
pub mod ir;
pub mod nand;
pub mod nor;
pub mod panels;
pub mod power;
pub mod ram;
pub mod rf;
pub mod sensor;
#[cfg(feature = "sketches")]
pub mod sketches;
pub mod tiku;
pub mod uem;
pub mod upp;
pub mod usb;
pub mod wireless;
