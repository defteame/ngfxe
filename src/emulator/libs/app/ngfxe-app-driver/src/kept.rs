// SPDX-License-Identifier: MPL-2.0

//! What a running phone keeps: the medium its folder saves, and the machine behaviour a kept phone is judged by (which
//! machine behaviour wrote a kept state is the shell's, `ngfxe_app_shell::kept`).

use std::borrow::Cow;

/// The medium a kept phone saves (its die): the running phone's first, as the session reads it (through `PhoneIo`'s
/// read side, never a node); a phone's folder keeps one medium (`upp.nor` on the UPP boards). Whole, since the kept
/// state compares it block by block with what it wrote last: the view's slice where the medium is in memory (the NOR's
/// die), else a copy read through the view; empty when the phone has no medium or it cannot be read.
#[must_use]
pub fn medium(s: &ngfxe_emu_session::Session) -> Cow<'_, [u8]> {
    s.media()
        .into_iter()
        .next()
        .and_then(|(_, m)| m.whole().ok())
        .unwrap_or_default()
}

/// The machine-behaviour number a kept phone is judged by: its board's node kind's
/// (`ngfxe_emu_session::behaviour_of_board`), read off its image's facts; the reference boards'
/// (`ngfxe_emu_session::MACHINE_BEHAVIOUR`) where the image names no board this build registers (an unidentified image
/// cannot run here either way).
#[must_use]
pub fn behaviour_of(img: Option<&ngfxe_app_shell::image::PhoneImage>) -> u32 {
    img.and_then(|i| i.machine.as_ref())
        .and_then(|m| ngfxe_emu_session::behaviour_of_board(&m.board_id))
        .unwrap_or(ngfxe_emu_session::MACHINE_BEHAVIOUR)
}
