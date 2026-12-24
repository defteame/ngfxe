// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds the host gives (the node's [`SoundStore`](ngfxe_emu_core::surface::SoundStore), never state), as
//! the UPP node takes them in LLE mode:
//!
//! - the FM radio's station (`crate::fm`);
//! - the call's far end, by its number's plan, as frames for the call's codec given to the network for the burst front
//!   end. The C-DSP decodes them from the traffic channel; what the phone plays is its own;
//! - the microphone's default (no `--mic`): the built-in "Test phrase", repeated after [`MIC_PAUSE`], asked for from the
//!   machine's start so it is loaded before the phone first listens, in an unbroken run as in a restored one.
//!
//! Nothing here is state: a restore asks again ([`TikuNode::sounds_called_for`]).

use alloc::vec::Vec;

use ngfxe_bts::speech::FarForm;
use ngfxe_emu_core::surface::SoundContent;

use crate::TikuNode;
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

/// The form the far end is asked for in: frames for the call's codec with a cell on the air, else none.
fn far_form(d: &Devs) -> Option<FarForm> {
    d.radio.cell.as_deref().map(|c| FarForm::Frames(c.bts.config().codec))
}

/// Hands a sound the host has just given to its listener at once (a call's item to the network's far end, the
/// microphone's sample to a waiting microphone), so the next step hears it in a restored run as in an unbroken one.
pub(crate) fn given_now(d: &mut Devs, sha256: [u8; 32], content: &SoundContent) {
    let Some(want) = ngfxe_sounds::find(&sha256) else {
        return;
    };
    let item = match want {
        ngfxe_sounds::Want::Pcm { item, .. } | ngfxe_sounds::Want::Frames { item, .. } => item,
    };
    if item.id.starts_with("calls/") {
        d.net.far_give(sha256, content);
    }
    if wants_mic_sample(d)
        && mic_sample().is_some_and(|f| f.sha256 == sha256)
        && let SoundContent::Pcm(p) = content
    {
        d.mic.load_looped(p, MIC_PAUSE);
    }
}

impl TikuNode {
    /// Asks the store for the sounds the state calls for now (the station's, the far end's, the microphone's sample),
    /// giving nothing. Called after a load, so the host answers before the first step.
    pub(crate) fn sounds_called_for(&mut self) {
        let f = self.fab_mut();
        let now = f.cx.now;
        let d = &mut f.d;
        crate::fm::wants(d, now);
        if let Some(form) = far_form(d) {
            let mut wants = Vec::new();
            d.net.far_wants(form, &mut wants);
            for w in wants {
                let _ = d.sounds.content(&w);
            }
        }
        if wants_mic_sample(d)
            && let Some(form) = mic_sample()
        {
            let _ = d.sounds.pcm(&form.sha256);
        }
    }

    /// The built-in sounds at the outputs' cadence: the FM station, what the network wants for the call (from the store,
    /// given to it), and the microphone's default, loaded once given.
    pub(crate) fn sounds_tick(&mut self) {
        let f = self.fab_mut();
        let now = f.cx.now;
        let d = &mut f.d;
        crate::fm::tick(d, now);
        if let Some(form) = far_form(d) {
            let mut wants = Vec::new();
            d.net.far_wants(form, &mut wants);
            for w in wants {
                if let Some(c) = d.sounds.content(&w) {
                    d.net.far_give(w, &c);
                }
            }
        }
        if wants_mic_sample(d)
            && let Some(form) = mic_sample()
            && let Some(p) = d.sounds.pcm(&form.sha256)
        {
            d.mic.load_looped(&p, MIC_PAUSE);
            f.beside_hears();
        }
    }
}
