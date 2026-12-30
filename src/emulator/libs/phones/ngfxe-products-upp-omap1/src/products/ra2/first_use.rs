// SPDX-License-Identifier: MPL-2.0

//! What a person does with a new 9500 in its first minutes (`FirstStartRule::first_use`): closed, a photo and a film
//! taken; opened, the film played, the desk gone through and four applications shown. The translators' profile of its
//! published image names the blocks of code of such a session.
//!
//! The times leave room as the first start's do ([`super::first_start`]). A key that comes too soon costs the profile a
//! few blocks and nothing else.

use ngfxe_desc::{FirstUse, UseOf};

const fn at(at_ms: u32, what: UseOf) -> FirstUse {
    FirstUse { at_ms, what }
}

/// The 9500's.
pub(super) static RA2: [FirstUse; 25] = [
    // closed, as a person has it first; the telephone switched on
    at(1_000, UseOf::Pose("closed")),
    at(60_000, UseOf::Key("power", 3_000)),
    // the cover's list, and its camera
    at(126_000, UseOf::Key("up", 120)),
    at(136_000, UseOf::Key("select", 120)),
    // a photo
    at(143_000, UseOf::Key("rsk", 120)),
    at(150_000, UseOf::Key("lsk", 120)),
    at(151_600, UseOf::Key("select", 120)),
    // a film of fifteen seconds
    at(153_200, UseOf::Key("up", 120)),
    at(154_400, UseOf::Key("select", 120)),
    at(163_000, UseOf::Key("select", 120)),
    at(178_000, UseOf::Key("rsk", 120)),
    at(186_000, UseOf::Key("lsk", 120)),
    at(187_600, UseOf::Key("select", 120)),
    // opened: the film is played there
    at(190_700, UseOf::Pose("open")),
    at(205_000, UseOf::Key("cba1", 120)),
    // the desk, its icons gone through
    at(222_000, UseOf::Key("kb-desk", 120)),
    at(230_000, UseOf::Key("kb-right", 120)),
    at(231_500, UseOf::Key("kb-down", 120)),
    at(233_000, UseOf::Key("kb-down", 120)),
    at(234_500, UseOf::Key("kb-left", 120)),
    at(236_000, UseOf::Key("kb-up", 120)),
    // four of its applications
    at(240_000, UseOf::Key("kb-documents", 120)),
    at(252_000, UseOf::Key("kb-messaging", 120)),
    at(264_000, UseOf::Key("kb-contacts", 120)),
    at(276_000, UseOf::Key("kb-calendar", 120)),
];
