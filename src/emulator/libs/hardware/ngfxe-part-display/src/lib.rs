// SPDX-License-Identifier: MPL-2.0

//! LCD controllers and panels: command sets, panel RAM, the glass and its RGB888 rendering.
//!
//! [`Lcd`] is a DCS command decoder into a 132 × 132 controller RAM for the colour panels, with the read-back handshake
//! the boot's panel detection uses and the glass rules that decide which RAM rows are lit. The DCT4 page-addressed
//! monochrome panels use the same link and fixed state backing but interpret their page/column commands as a packed bit
//! raster, as large as the panel says ([`panel::PageRam`]). It sits past the package pins on the UIF's 9-bit serial
//! link and is addressed by opcode, never by an MMIO offset. What crosses the link is `(dc_data, byte)`; the UIF
//! register the firmware writes selects the D/C bit (`UIFLCDCR` a command, `UIFLCDTDR` a parameter) \[C\]. Its surface
//! is the UIF-9 target seam (`docs/architecture/machine.md#ports`); the UIF engine and the board wiring own the rest.
//!
//! The `lcd` section holds the whole state ([`state`]). MADCTL, INVON, ALLPON, contrast, gamma and the scroll area are
//! stored and never applied to the glass [`Lcd::render_rgb888`] renders. The four display layers are in [`geometry`];
//! the view the glass shows is a board fact ([`LcdView`]).
//!
//! Panels are data ([`panel`]), keyed by the name a board's part list uses. The parallel port's panels
//! ([`panel::PARALLEL_PANELS`]) reach the same decoder through an 8-bit 8080-style transport ([`parallel`]), fed with
//! the PDA display port's words, and answer another command table ([`panel::CmdSet`]). The WD2 boards' panel speaks a
//! DCS set with 16-bit addresses into a RAM of its own size: its controller is [`Dcs16`] ([`dcs16`]), with its own
//! section, behind the same transport. A panel with no RAM, whose pixels a display controller of the chip sends, has a
//! port for its commands alone: [`RgbPanel`] ([`rgb`]), or [`RegisterPanel`] ([`register`]) where a word of the port is a
//! register and its value.
//!
//! `no_std` + `alloc`; no host access, no global mutable state, no floating point, no allocation per access.

#![no_std]

extern crate alloc;

pub mod cmds;
pub mod dcs16;
pub mod geometry;
mod lcd;
pub mod panel;
pub mod parallel;
pub mod register;
pub mod rgb;
pub mod state;

pub use cmds::CmdSpec;
pub use dcs16::Dcs16;
pub use geometry::LcdView;
pub use lcd::Lcd;
pub use panel::PanelDesc;
pub use parallel::{LinkTarget, Parallel8080};
pub use register::RegisterPanel;
pub use rgb::RgbPanel;
pub use state::LcdTe;
