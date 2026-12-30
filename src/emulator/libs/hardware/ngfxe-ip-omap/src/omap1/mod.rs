// SPDX-License-Identifier: MPL-2.0

//! The first OMAP line's blocks \[C:doc: TI's OMAP5910 reference guides, SPRU671 to SPRU689 and SPRU890, and its data
//! manual, SPRS197\].

pub mod camera;
pub mod clocks;
pub mod dma;
pub mod down;
pub mod dsp;
pub mod gpio;
pub mod i2c;
pub mod intc;
pub mod latches;
pub mod lcd;
pub mod mailbox;
mod marks;
pub mod mcbsp;
pub mod mcsi;
pub mod mmc;
pub mod mpuio;
pub mod rtc;
pub mod since;
pub mod timer;
pub mod timer32k;
pub mod uart;
pub mod ulpd;
pub mod uwire;
pub mod watchdog;
