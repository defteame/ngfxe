// SPDX-License-Identifier: MPL-2.0

//! The settings of the phone's world that a person gives its sensing parts: their ids, which
//! [`Input::Sensor`](super::Input::Sensor) carries from [`PARTS_FROM`] on (below it, an id is the power chip's
//! converter channel), and what a control for each is ([`SensorSetting`]). A board's face lists the settings its parts
//! imply, and the node that fits the part maps the id to it.

/// The first id of a part's own setting; the ids below are the power chip's converter channels.
pub const PARTS_FROM: u16 = 0x100;
/// The compass's heading: the direction the phone points.
pub const HEADING: u16 = PARTS_FROM;
/// The compass's field: the magnetic field's strength in the phone's plane.
pub const FIELD: u16 = PARTS_FROM + 1;
/// The compass's turn: a rate the heading follows on the guest's clock until set to 0.
pub const TURN: u16 = PARTS_FROM + 2;
/// The thermometer's temperature.
pub const TEMPERATURE: u16 = PARTS_FROM + 3;

/// A setting of the phone's world a person may give it while it runs: its name, its id ([`Input::Sensor`]'s), its unit
/// and its range.
///
/// [`Input::Sensor`]: super::Input::Sensor
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorSetting {
    /// Its name, final once given: what an app's command names it by (`heading`, `field`, `temperature`).
    pub name: &'static str,
    /// The sensor id.
    pub id: u16,
    /// The value's unit, as text (`0.1 degree`).
    pub unit: &'static str,
    /// The least value.
    pub min: i32,
    /// The greatest value.
    pub max: i32,
    /// A control's step.
    pub step: i32,
    /// The value a control starts at.
    pub default: i32,
}

impl SensorSetting {
    /// The compass's heading: the direction the phone points, tenths of a degree clockwise from north.
    pub const HEADING: SensorSetting = SensorSetting {
        name: "heading",
        id: HEADING,
        unit: "0.1 degree",
        min: 0,
        max: 3599,
        step: 10,
        default: 0,
    };
    /// The compass's field: the magnetic field's strength in the phone's plane, milligauss. It starts at the compass
    /// model's power-on value, 200 mG (`ngfxe_part_sensor::magic::FIELD_DEFAULT_MG`: the Earth's in the phone's plane).
    pub const FIELD: SensorSetting = SensorSetting {
        name: "field",
        id: FIELD,
        unit: "milligauss",
        min: 0,
        max: 1000,
        step: 10,
        default: 200,
    };
    /// The compass's turn: a rate in tenths of a degree a second (clockwise positive) that the heading follows on the
    /// machine's clock until it is set to 0, so the phone turns smoothly for a compass calibration whatever the page's
    /// pace. A control's setting, not one a phone is left with.
    pub const TURN: SensorSetting = SensorSetting {
        name: "turn",
        id: TURN,
        unit: "0.1 degree a second",
        min: -3600,
        max: 3600,
        step: 10,
        default: 0,
    };
    /// The thermometer's temperature, tenths of a degree Celsius: −40 °C to +125 °C, the NTC's range \[S\]; 25 °C at
    /// power-on.
    pub const TEMPERATURE: SensorSetting = SensorSetting {
        name: "temperature",
        id: TEMPERATURE,
        unit: "0.1 degree Celsius",
        min: -400,
        max: 1250,
        step: 5,
        default: 250,
    };
}
