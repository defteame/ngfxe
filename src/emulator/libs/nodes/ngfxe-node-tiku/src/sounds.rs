// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds the host gives (the node's [`SoundStore`](ngfxe_emu_core::surface::SoundStore), never state): the
//! call's far end, by its number's plan, as frames for the call's codec given to the network for the burst front end,
//! as the UPP node does in LLE mode. The C-DSP decodes them from the traffic channel; what the phone plays is its own.
//! Nothing here is state: a restore asks again ([`TikuNode::sounds_called_for`]).

use alloc::vec::Vec;

use ngfxe_bts::speech::FarForm;
use ngfxe_emu_core::surface::SoundContent;

use crate::TikuNode;
use crate::devs::Devs;

/// The form the far end is asked for in: frames for the call's codec with a cell on the air, else none.
fn far_form(d: &Devs) -> Option<FarForm> {
    d.radio.cell.as_deref().map(|c| FarForm::Frames(c.bts.config().codec))
}

/// Hands a sound the host has just given to its listener at once (a call's item to the network's far end), so the next
/// step hears it in a restored run as in an unbroken one.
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
}

impl TikuNode {
    /// Asks the store for the far end's sounds the state calls for now, giving nothing. Called after a load, so the host
    /// answers before the first step.
    pub(crate) fn sounds_called_for(&mut self) {
        let d = &mut self.fab_mut().d;
        if let Some(form) = far_form(d) {
            let mut wants = Vec::new();
            d.net.far_wants(form, &mut wants);
            for w in wants {
                let _ = d.sounds.content(&w);
            }
        }
    }

    /// The far end at the outputs' cadence: what the network wants for the call, from the store, given to it.
    pub(crate) fn sounds_tick(&mut self) {
        let d = &mut self.fab_mut().d;
        if let Some(form) = far_form(d) {
            let mut wants = Vec::new();
            d.net.far_wants(form, &mut wants);
            for w in wants {
                if let Some(c) = d.sounds.content(&w) {
                    d.net.far_give(w, &c);
                }
            }
        }
    }
}
