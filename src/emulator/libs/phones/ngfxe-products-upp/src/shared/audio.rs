// SPDX-License-Identifier: MPL-2.0

//! The amplifier's lines on the boards that fit the LM4855 (N150): the 6220's, the 6610i's and the 7250i's.
//!
//! The 6220's schematic draws them; the 6610i's and the 7250i's draw the same three on the same part. The power chip's
//! XEAR feeds the inputs of both the headset and the loudspeaker, and the FM receiver's left and right the headset's
//! pair: a radio in stereo passes the power chip by, and one on the loudspeaker goes through it.
//!
//! The phones start the radio on a headset at step 12 of the amplifier's 32, the fourth of ten volumes (0, 4, 8, 12, 14,
//! 16, 18, 20, 24 and 28), so the loudest is 24 dB above it \[C:run\]. A station plays 12 dB below its file there: four
//! presses up it plays as the file is, and only the last two volumes reach full scale \[S\].

use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{Attach, Ev, Fact, Fitment, Part, PartRef};
use ngfxe_parts::audio;

const LINES: &str = "survey:boards (the 6220's schematic 2.0 sheet 3: GENIO 14 to ENB, 15 to CLK, 16 to DATA; the \
                     6610i's and the 7250i's draw the same)";

/// N150, the LM4855 on GenIO 14 to 16. Last in a board's parts: the machine digest has nothing of it
/// ([`Part::unseen`]).
pub static HEADSET_AMP: Part = Part {
    refdes: Fact::c("N150", "survey:boards (the 6220's level 3/4 parts list)"),
    fit: Fitment::One(PartRef::Amplifier(&audio::LM4855)),
    attach: &[Attach::Upp(UppPoint::HeadsetAmp {
        enable: Fact::c(14, LINES),
        clk: Fact::c(15, LINES),
        data: Fact::c(16, LINES),
        radio_step: Fact::c(
            12,
            "ngfxe:tests/tests/headset_trial.rs (the word on the three lines when the radio opens, 0x64 on each of the \
             three boards) [C:run]",
        ),
        radio_below_db: Fact::s(
            12,
            "ngfxe:docs/architecture/sound.md (the room the louder steps have under full scale) [S]",
        ),
    })],
    ev: Ev::c(
        "survey:boards (N150, the amplifier between the power chip, the FM receiver, the loudspeaker and the headset)",
    ),
};
