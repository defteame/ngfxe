// SPDX-License-Identifier: MPL-2.0

//! The phones' own sounds at their default settings (`ngfxe_desc::companion::uem::VolumeRef`), for the boards to list.
//!
//! Each build was run from power-on at the settings it comes with, a key tone pressed and a call rung for some seconds
//! and answered, with the power chip's audio registers logged (`ngfxe run --uem-log`) \[C:run\]. On the UEM boards a
//! sound's way out is `AudioCtrlR` bits 9:8 and its code bits 3:0; on the UEMEK boards the IHF amplifier (device 2's
//! `0x17`, its gain in bits 5:1) or device 2's `0x16` output select and left attenuator. The builds of a product write
//! the same codes, but for the 6020's 03.52 in a call; the rows are the board's, and a build that writes another code
//! plays by it. A ringing tone's first 0.3 to 0.4 s go out at a quieter code while its words are silence \[C:run\];
//! the row is the code it then holds.
//!
//! The FM radio on the loudspeaker ([`RadioRef`]) goes through the power chip: the receiver's left is wired to MIC3P
//! beside the headset's amplifier (6220 level 3/4 system module, figures 11 and 17, as the 6610i's and the 7250i's) or
//! the two channels to MIC3P and MIC3PR (5140 system module, figure 7) \[C\]. Options > Loudspeaker selects that input,
//! both converters and the loudspeaker's output, and the volume keys set two amplifiers at once: ten settings, 3.5 dB
//! apart by the parts' steps \[C:run\]. On the three boards with the LM4855 the radio starts at the fourth, 21 dB under
//! the loudest, so there it plays 12 dB under its file and the last settings are the ones that reach full scale \[S\];
//! the 5140 starts at the loudest, which plays the file as it is \[S\].
//!
//! With a headset the receiver's sound goes past the converters. On the 5140 the UEMEK's attenuator sets its volume, ten
//! settings from 22 to 7, 2 dB a code, and it starts at the loudest \[C:run\]; on the three boards with the LM4855 that
//! amplifier does (`super::audio::HEADSET_AMP`).

use ngfxe_desc::Fact;
use ngfxe_desc::companion::uem::{RadioRef, SoundOutput, VolumeRef};

/// Where the rows were read.
const RUN: &str = "ngfxe:tests/tests/volume_trial.rs (each build from power-on at its defaults: a key tone, a ringing \
                   tone and a call answered, the power chip's audio registers logged) [C:run]";

/// The key tones: on `output` at `code`, the microphone's converter off.
pub const fn key_tones(output: SoundOutput, code: u8) -> VolumeRef {
    VolumeRef {
        name: "key tones",
        output,
        mic: Fact::c(false, RUN),
        code: Fact::c(code, RUN),
    }
}

/// The ringing tone: on `output` at `code`, the microphone's converter off.
pub const fn ringing(output: SoundOutput, code: u8) -> VolumeRef {
    VolumeRef {
        name: "ringing tone",
        output,
        mic: Fact::c(false, RUN),
        code: Fact::c(code, RUN),
    }
}

/// A call: the far end on the earpiece's output at `code`, the microphone's converter on.
pub const fn call(code: u8) -> VolumeRef {
    VolumeRef {
        name: "a call",
        output: SoundOutput::Ear,
        mic: Fact::c(true, RUN),
        code: Fact::c(code, RUN),
    }
}

/// Where the radio's rows were read.
const RADIO_RUN: &str = "ngfxe:tests/tests/headset_trial.rs (the radio at its ten volumes, the power chip's audio \
                         registers logged) [C:run]";
/// How loud a station starts.
const RADIO_LEVEL: &str = "ngfxe:docs/architecture/sound.md (the room the louder settings have under full scale) [S]";

/// The FM radio on the loudspeaker as it starts: through the microphone input's second amplifier at `input` and out on
/// `output` at `code`, `below_db` dB under its file.
pub const fn radio_loudspeaker(output: SoundOutput, input: u8, code: u8, below_db: u8) -> RadioRef {
    RadioRef {
        name: "the radio on the loudspeaker",
        output,
        input: Some(Fact::c(input, RADIO_RUN)),
        code: Fact::c(code, RADIO_RUN),
        below_db: Fact::s(below_db, RADIO_LEVEL),
    }
}

/// The FM radio on a headset as it starts, through the receiver's own input: out on HF, the attenuator at `code`,
/// `below_db` dB under its file.
pub const fn radio_headset(code: u8, below_db: u8) -> RadioRef {
    RadioRef {
        name: "the radio on a headset",
        output: SoundOutput::Hf,
        input: None,
        code: Fact::c(code, RADIO_RUN),
        below_db: Fact::s(below_db, RADIO_LEVEL),
    }
}

/// The FM radio on the loudspeaker of the boards with the LM4855, which plays XEAR there: `AudioCtrlR` 0x737C.
pub static RADIO_BY_XEAR: [RadioRef; 1] = [radio_loudspeaker(SoundOutput::Xear, 7, 12, 12)];
