// SPDX-License-Identifier: MPL-2.0

//! What a person sets on the sensor parts. Its ids are the framework's (`ngfxe_emu_core::surface::sensor`), which the
//! node that fits the part maps to these.

/// What a person sets on a sensor part (`ngfxe_emu_core::surface::Input::Sensor`, by the framework's ids).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sensor {
    /// The direction the phone points: tenths of a degree, clockwise from north.
    Heading,
    /// The field's strength in the phone's plane: milligauss.
    Field,
    /// A turn: tenths of a degree a second (clockwise positive), followed on the guest's clock until set to 0.
    Turn,
    /// The temperature a thermometer reads: tenths of a degree Celsius ([`crate::ntc`]).
    Temperature,
}
