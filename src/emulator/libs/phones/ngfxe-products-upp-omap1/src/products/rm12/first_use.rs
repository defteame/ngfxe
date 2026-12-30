// SPDX-License-Identifier: MPL-2.0

//! What a person does with a new 7710 in its first minutes (`FirstStartRule::first_use`): the desk and the File manager
//! scrolled, a photo and a film taken, the film played. The translators' profile of its published image names the
//! blocks of code of such a session.
//!
//! The times leave room as the first start's do ([`super::first_start`]): the desk stands 110 s after the start, the
//! Camera's picture 20 s after its second touch, the film on the display 6 s after the last \[C:run\]. A touch that
//! comes too soon costs the profile a few blocks and nothing else.

use ngfxe_desc::{FirstUse, UseOf};

const fn at(at_ms: u32, what: UseOf) -> FirstUse {
    FirstUse { at_ms, what }
}

const fn draw(x: u16, y: u16, to: u16) -> UseOf {
    UseOf::Draw { x, y, to }
}

/// The 7710's.
pub(super) static RM12: [FirstUse; 25] = [
    // the desk, to its foot and back, twice
    at(118_000, UseOf::Touch(430, 20)),
    at(126_000, draw(614, 100, 230)),
    at(129_000, draw(614, 230, 60)),
    at(132_000, draw(614, 100, 230)),
    at(135_000, draw(614, 230, 60)),
    // the File manager, its list scrolled
    at(139_000, UseOf::Touch(60, 212)),
    at(140_200, UseOf::Touch(60, 212)),
    at(160_000, draw(487, 100, 230)),
    at(163_000, draw(487, 230, 60)),
    at(166_000, draw(487, 100, 230)),
    at(169_000, draw(487, 230, 60)),
    // the desk again, and the Camera
    at(173_000, UseOf::Key("home", 120)),
    at(180_000, UseOf::Touch(465, 116)),
    at(181_500, UseOf::Touch(465, 116)),
    // a photo, kept
    at(212_000, UseOf::Touch(565, 85)),
    at(219_000, UseOf::Touch(565, 85)),
    // a film of fifteen seconds
    at(226_000, UseOf::Touch(48, 139)),
    at(240_000, UseOf::Touch(565, 85)),
    at(255_000, UseOf::Touch(565, 166)),
    // RealPlayer, the film found and played
    at(262_000, UseOf::Touch(565, 247)),
    at(288_000, UseOf::Touch(215, 20)),
    at(290_500, UseOf::Touch(231, 125)),
    at(294_500, UseOf::Touch(132, 88)),
    at(297_000, UseOf::Touch(138, 268)),
    at(304_000, UseOf::Touch(565, 85)),
];
