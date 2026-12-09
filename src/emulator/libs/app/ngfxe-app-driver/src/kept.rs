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

/// The SIM card's contents, with the file they are kept in beside the kept die `die_path` by the session's rule for what
/// lies beside a die (`ngfxe_emu_session::open::media::beside`: `upp.sim` beside `upp.nor`); `None` with no card. They are
/// small, and go into each write of the kept state whole, with the clock.
#[must_use]
pub(crate) fn card(s: &ngfxe_emu_session::Session, die_path: &str) -> Option<(String, Vec<u8>)> {
    use ngfxe_emu_session::open::media::{SIM, beside};
    s.sim_card().map(|c| (beside(die_path, SIM), c))
}

/// What a phone that keeps its state is refused for when nothing says whether it has a memory of its own: it would start
/// from its image and write that over it.
pub(crate) const MEMORY_UNREAD: &str = "This phone's memory can't be read now, so it wasn't started and nothing was \
                                        changed. Start it again in a moment.";

/// What a phone that keeps its state is refused for when its card's file is there and cannot be read: its first kept state
/// would write a new card over it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const CARD_UNREAD: &str = "This phone's SIM card can't be read now, so it wasn't started and nothing was \
                                      changed. Another program may have its file open. Start it again in a moment.";
#[cfg(target_arch = "wasm32")]
pub(crate) const CARD_UNREAD: &str = "This phone's SIM card can't be read now, so it wasn't started and nothing was \
                                      changed. Start it again in a moment.";

/// The name a card's file that holds no card is kept under, the `n`th of them from 1 (`upp.sim.bad`, `upp.sim.bad2`): the
/// phone starts with a new one, and no later one takes its place.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub(crate) fn card_aside(file: &str, n: u32) -> String {
    if n < 2 {
        format!("{file}.bad")
    } else {
        format!("{file}.bad{n}")
    }
}

/// What a person is told then (`aside`: that name).
#[must_use]
pub(crate) fn card_is_new(aside: &str) -> ngfxe_app_model::command::Notice {
    ngfxe_app_model::command::Notice::error(format!(
        "This phone's SIM card could not be understood, so it starts with a new one; the old one is kept with the phone as \
         {aside}."
    ))
}

/// The die's other media (the 6230's NAND beside its NOR), each as last written: written whole into the file beside the
/// kept die (`upp.nand`) with the kept state, whenever it changed since. Whole, not block by block: the firmware writes
/// its NAND seldom, and a whole file is never left half old and half new.
#[derive(Debug, Default)]
pub(crate) struct Beside {
    /// Each by its slot (`tiku.nand`), as last written.
    last: Vec<(String, Vec<u8>)>,
}

impl Beside {
    /// The other media of `s` that changed since they were last written (all of them the first time), each with the file
    /// it is kept in beside the kept die `die_path`, taken as written.
    pub(crate) fn changed(&mut self, s: &ngfxe_emu_session::Session, die_path: &str) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for (slot, m) in s.media().into_iter().skip(1) {
            let Ok(now) = m.whole() else { continue };
            self.write(&slot.0, &now, die_path, &mut out);
        }
        out
    }

    /// Takes `now` as what `slot` holds, and adds it to `out` with its file where it is not what was last written.
    fn write(&mut self, slot: &str, now: &[u8], die_path: &str, out: &mut Vec<(String, Vec<u8>)>) {
        match self.last.iter_mut().find(|(n, _)| n == slot) {
            Some((_, last)) if *last == now => return,
            Some((_, last)) => *last = now.to_vec(),
            None => self.last.push((slot.to_owned(), now.to_vec())),
        }
        let own = slot.rsplit_once('.').map_or(slot, |(_, s)| s);
        out.push((ngfxe_emu_session::open::media::beside(die_path, own), now.to_vec()));
    }

    /// Nothing written yet: each is written whole at the next [`Beside::changed`] (a keep opened late, a write refused).
    pub(crate) fn forget(&mut self) {
        self.last.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::Beside;

    /// Each is written the first time, again only when it changed, and again after a keep opened late.
    #[test]
    fn what_lies_beside_the_die_is_written_when_it_changed() {
        let mut b = Beside::default();
        let mut put = |slot: &str, now: &[u8], forget: bool| {
            if forget {
                b.forget();
            }
            let mut out = Vec::new();
            b.write(slot, now, "p/media/die.nor", &mut out);
            out
        };
        assert_eq!(
            put("nand", b"a", false),
            [("p/media/die.nand".to_owned(), b"a".to_vec())]
        );
        assert_eq!(put("tiku.nand2", b"a", false)[0].0, "p/media/die.nand2");
        assert!(put("nand", b"a", false).is_empty());
        assert_eq!(put("nand", b"b", false)[0].1, b"b");
        assert_eq!(put("nand", b"b", true).len(), 1);
    }
}
