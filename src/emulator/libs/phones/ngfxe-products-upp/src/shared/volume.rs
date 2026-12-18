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

use ngfxe_desc::Fact;
use ngfxe_desc::companion::uem::{SoundOutput, VolumeRef};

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
