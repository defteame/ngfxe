// SPDX-License-Identifier: MPL-2.0

//! Camera parts (L6): the hardware accelerator the SoC talks to, and the camera module behind it.

use crate::digest::digest_fields;
use crate::fact::Fact;
use crate::part::{CellSize, ModelKey};

/// A camera hardware accelerator.
#[derive(Clone, Copy, Debug)]
pub struct CameraHwaPart {
    /// The id a board names it by (`"stv0900-v3.2"`).
    pub id: &'static str,
    /// The parts list's words for it.
    pub title: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its camera model.
    pub model: Fact<ModelKey>,
}

/// A camera module: sensor and optics on the accelerator's sensor port.
#[derive(Clone, Copy, Debug)]
pub struct CameraModulePart {
    /// The parts list's words for it.
    pub title: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// The sensor die.
    pub sensor: Fact<&'static str>,
    /// The sensor's size in pixels.
    pub size: Fact<CellSize>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(CameraHwaPart { id => "id", nokia_code => "nokia-code", model => "model" } skip { title });

digest_fields!(CameraModulePart { nokia_code => "nokia-code", sensor => "sensor", size => "size" } skip { title });
