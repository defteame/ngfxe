// SPDX-License-Identifier: MPL-2.0

//! The battery cell and the charger scenario; the battery-current gauge.
//!
//! The battery is a scenario: the charging algorithm is a closed loop around VBAT, and only a cell whose voltage rises
//! as it charges lets the firmware's own loop taper and finish. The open-circuit curve and the internal resistance are
//! \[S\]; the count-to-volt and count-to-amp scales are the phone's ROM calibration \[C\], and that the UEM's
//! channels are scaled so is \[D\]. A phone whose software reads other lines brings its own ([`Scale`]) and takes the
//! pack whole ([`Pack`]).
//!
//! Time is the node's ticks (`Ctx::now`: 26 MHz on a UPP board). `no_std` + `alloc`; no floating point, no host access.

#![no_std]

extern crate alloc;

pub mod battery;
mod pack;
mod scale;
mod wire;
pub mod zocus;

pub use battery::{
    Battery, BatteryConfig, ICHAR_UA_PER_LSB, VBAT_OFFSET_MV, VBAT_UV_PER_LSB, ichar_ma, vbat_mv, vbat_raw,
};
pub use pack::Pack;
pub use scale::Scale;
pub use wire::{BatteryWire, ChargeSwitch};
pub use zocus::{Zocus, ZocusConfig};
