// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds the host gives (the node's [`SoundStore`](ngfxe_emu_core::surface::SoundStore), never state), as
//! the UPP node takes them in LLE mode: the microphone's default (no `--mic`), the built-in "Test phrase", repeated
//! after [`MIC_PAUSE`], asked for from the machine's start so it is loaded before the phone first listens, in an
//! unbroken run as in a restored one.
//!
//! Nothing here is state: a restore asks again ([`Wd2Node::sounds_called_for`]).

use ngfxe_emu_core::surface::SoundContent;

use crate::Wd2Node;
use crate::devs::Devs;

/// The quiet before the microphone's built-in sample repeats: 2 s, the UPP node's.
pub(crate) const MIC_PAUSE: usize = 2 * ngfxe_part_audio::MIC_RATE as usize;

/// The microphone's built-in sample, decoded at the microphone's rate.
#[must_use]
pub(crate) fn mic_sample() -> Option<&'static ngfxe_sounds::Form> {
    ngfxe_sounds::MIC_TEST_PHRASE.form(ngfxe_part_audio::MIC_RATE, 1)
}

/// Whether the microphone defaults to its built-in sample and holds none.
fn wants_mic_sample(d: &Devs) -> bool {
    d.mic_default && d.mic.samples().is_empty()
}

/// Hands a sound the host has just given to its listener at once (the microphone's sample to a waiting microphone), so
/// the next step hears it in a restored run as in an unbroken one.
pub(crate) fn given_now(d: &mut Devs, sha256: [u8; 32], content: &SoundContent) {
    if wants_mic_sample(d)
        && mic_sample().is_some_and(|f| f.sha256 == sha256)
        && let SoundContent::Pcm(p) = content
    {
        d.mic.load_looped(p, MIC_PAUSE);
    }
}

impl Wd2Node {
    /// Asks the store for the sounds the state calls for now (the microphone's sample), giving nothing. Called after a
    /// load, so the host answers before the first step.
    pub(crate) fn sounds_called_for(&mut self) {
        let d = &mut self.fab.d;
        if wants_mic_sample(d)
            && let Some(form) = mic_sample()
        {
            let _ = d.sounds.pcm(&form.sha256);
        }
    }

    /// The microphone's default at the outputs' cadence, loaded once given.
    pub(crate) fn sounds_tick(&mut self) {
        let d = &mut self.fab.d;
        if wants_mic_sample(d)
            && let Some(form) = mic_sample()
            && let Some(p) = d.sounds.pcm(&form.sha256)
        {
            d.mic.load_looped(&p, MIC_PAUSE);
        }
    }
}
