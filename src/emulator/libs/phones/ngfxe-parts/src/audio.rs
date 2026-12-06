// SPDX-License-Identifier: MPL-2.0

//! Audio parts (L6) beside the power companion's codec: loudspeaker amplifiers.

use ngfxe_desc::{AmplifierPart, Fact};

/// National's LM4890, the TIKU EDGE boards' loudspeaker amplifier (N150), fed by the power companion's amplifier
/// outputs; a die pin drives its shutdown.
pub static LM4890: AmplifierPart = AmplifierPart {
    name: "LM4890",
    nokia_code: Fact::c(
        4_341_429,
        "survey:boards (the TIKU EDGE boards' level 3/4 parts list, Issue 1 p.19: N150 4341429, 'AF AMP \
         0.4W/2.6V(LM4890ITLX)USMD9')",
    ),
    model: Fact::Unknown("its shutdown is the board's pin: no model of its own is designed yet"),
};
