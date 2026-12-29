// SPDX-License-Identifier: MPL-2.0

//! Small peripheral parts (L6): the IrDA transceiver, the FM receiver, the compass, the Bluetooth chip, the
//! wireless network's controller, the USB transceiver, the USB device controller, the keyboard's own controller, the
//! touch screen's and the Hall switch.

use crate::digest::digest_fields;
use crate::fact::{Fact, FactValue};
use crate::part::ModelKey;

/// An IrDA transceiver.
#[derive(Clone, Copy, Debug)]
pub struct IrPart {
    /// Its name on the parts list (or, where none is read, in the firmware).
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
}

/// An FM receiver on a three-wire bus.
#[derive(Clone, Copy, Debug)]
pub struct FmPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The W/R level that selects write mode.
    pub write_level: Fact<u8>,
    /// The status bytes 3 and 4 of a read frame.
    pub status: Fact<[u8; 2]>,
}

/// A compass: a converter on the power chip's control bus reads a magnetoresistive sensor's two axes (the 5140's MagIC
/// with its HMC1052L); the phone computes the heading from the two counts.
#[derive(Clone, Copy, Debug)]
pub struct CompassPart {
    /// The parts list's name for the converter.
    pub name: &'static str,
    /// The converter's Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The parts list's name for the sensor.
    pub sensor: Fact<&'static str>,
    /// The sensor's Nokia part code.
    pub sensor_code: Fact<u32>,
    /// Its identity register's value (register 0), which the firmware's presence test reads.
    pub id: Fact<u16>,
    /// Counts per milligauss of field on an axis.
    pub counts_per_mgauss: Fact<u16>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

/// A Bluetooth chip: radio, baseband and host interface (UART, PCM) in one part.
#[derive(Clone, Copy, Debug)]
pub struct BluetoothPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The model of its host interface.
    pub model: Fact<ModelKey>,
}

/// The controller of a wireless network interface: medium access and baseband in one part, the radio beside it.
#[derive(Clone, Copy, Debug)]
pub struct WlanPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The model of its host interface.
    pub model: Fact<ModelKey>,
}

/// A USB transceiver: the line driver between a USB device block and the connector's data lines.
#[derive(Clone, Copy, Debug)]
pub struct UsbTransceiverPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

/// A USB device controller with its own transceiver, on a processor's bus.
#[derive(Clone, Copy, Debug)]
pub struct UsbControllerPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

/// The regulator that makes the supply of a processor's own USB pins out of a cable's voltage.
#[derive(Clone, Copy, Debug)]
pub struct UsbSupplyPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
}

/// A keyboard's own controller: a microcontroller whose program scans the keys and tells a processor what moved.
#[derive(Clone, Copy, Debug)]
pub struct KeyControllerPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

/// The controller of a resistive touch screen: a converter that measures where the screen is touched and how firmly.
#[derive(Clone, Copy, Debug)]
pub struct TouchControllerPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its model.
    pub model: Fact<ModelKey>,
}

/// Where a display's edges lie on the touch film over it, in counts of 4,096 across the film: what the controller reads
/// at each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TouchFilm {
    /// The left edge.
    pub left: u16,
    /// The right edge.
    pub right: u16,
    /// The top edge.
    pub top: u16,
    /// The bottom edge.
    pub bottom: u16,
}

impl FactValue for TouchFilm {}

/// How the phone's software reads its touch screen: what a touch has to keep to so that it is read whole, on a machine
/// slower than the real one too. An app lays a finger's way out by it; times are of the phone's own, distances of the
/// display's pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PenPace {
    /// The least between two places, milliseconds: the pause between two of its measurements.
    pub place_ms: u16,
    /// The farthest from one place to the next, across or down.
    pub step: u16,
    /// The least a touch stands on its last place, milliseconds.
    pub stand_ms: u16,
    /// The least between a lift and the next touch, milliseconds.
    pub lifted_ms: u16,
}

impl FactValue for PenPace {}

/// A switch without a contact: a Hall sensor that a magnet in a door or a lid turns.
#[derive(Clone, Copy, Debug)]
pub struct HallSwitchPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
}

/// A resistor that holds a line at a level while nothing drives it.
#[derive(Clone, Copy, Debug)]
pub struct ResistorPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// Its resistance in ohms.
    pub ohms: Fact<u32>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(IrPart { name => "name", nokia_code => "nokia-code" });

digest_fields!(FmPart { name => "name", nokia_code => "nokia-code", write_level => "write-level", status => "status" });

digest_fields!(CompassPart {
    name => "name",
    nokia_code => "nokia-code",
    sensor => "sensor",
    sensor_code => "sensor-code",
    id => "id",
    counts_per_mgauss => "counts-per-mgauss",
    model => "model",
});

digest_fields!(BluetoothPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(WlanPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(UsbTransceiverPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(UsbControllerPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(UsbSupplyPart { name => "name", nokia_code => "nokia-code" });

digest_fields!(KeyControllerPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(TouchControllerPart { name => "name", nokia_code => "nokia-code", model => "model" });

digest_fields!(TouchFilm { left => "left", right => "right", top => "top", bottom => "bottom" });

digest_fields!(HallSwitchPart { name => "name", nokia_code => "nokia-code" });

digest_fields!(ResistorPart { name => "name", ohms => "ohms" });
