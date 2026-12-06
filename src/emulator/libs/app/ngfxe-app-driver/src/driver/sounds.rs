// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds through the host: the machine's requests to the host (natively the sounds' folder beside the
//! program; in the browser the worker's sounds layer, which fetches, checks, keeps and decodes) and their answers to
//! the session at a slice's top. A request the host cannot answer is silence, reported once.

use ngfxe_emu_proto::api::Command;
use ngfxe_hostlink::Endpoint;

use super::Phone;
use super::host::Host;

impl<E: Endpoint> Phone<E> {
    /// The machine wants the built-in sound `sha256`: the host is asked.
    pub(super) fn sound_ask<H: Host>(&mut self, h: &mut H, sha256: [u8; 32]) {
        if let Err(why) = h.sound(sha256)
            && self.net.first_silence()
        {
            self.log(h, vec![format!("ngfxe: a built-in sound is silent: {why}")]);
        }
    }

    /// The host's answers since the last slice, to the session (at the top of this one's first step).
    pub(super) fn feed_sounds<H: Host>(&mut self, h: &mut H) {
        let mut answers = Vec::new();
        h.sound_answers(&mut answers);
        for a in answers {
            self.s.command(Command::SoundAnswer(Box::new(a)));
        }
    }
}
