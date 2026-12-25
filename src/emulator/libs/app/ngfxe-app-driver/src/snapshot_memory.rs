// SPDX-License-Identifier: MPL-2.0

//! The memory a snapshot holds, as the files a phone's `media/` folder keeps, both hosts' rule: what is left of a
//! snapshot another version of ngfxe took, which the machine cannot go on from. A phone of its own is made from it
//! (`copy_phone` with a snapshot), and the start that was refused says so ([`refused`]); the phone whose snapshot it is
//! stays as it is.

use ngfxe_app_model::command::{OldSnapshot, PhoneState};
use ngfxe_app_model::folder::{CARD_FILE, NOR_FILE};
use ngfxe_emu_session::{TakenBy, snapshot};

use crate::driver::NotOpened;

/// The memory a snapshot holds.
pub(crate) struct Memory {
    /// The files, by their names in the phone's `media/` folder: the die first.
    pub(crate) files: Vec<(String, Vec<u8>)>,
    /// There was a memory card in the phone then, or there is one now, and none is among the files.
    pub(crate) without_card: bool,
}

/// The memory in the snapshot `snap`, taken on the die `laid` with the memory card `card` beside it, as its file;
/// `has_card`: the phone has one in now.
///
/// # Errors
/// In words: no snapshot this build reads, or not taken on `laid`.
pub(crate) fn memory(snap: &[u8], laid: &[u8], card: Option<&[u8]>, has_card: bool) -> Result<Memory, String> {
    let mut files = crate::image_export::of_media(NOR_FILE, snapshot::media(snap, laid)?);
    let its = snapshot::memory_card(snap, card);
    let without_card = its.is_none() && (has_card || snapshot::card_of(snap).is_some());
    files.extend(its.map(|c| (CARD_FILE.to_owned(), c)));
    Ok(Memory { files, without_card })
}

/// The state of a phone that did not open: from the snapshot `file` of the phone `key`, where another version of ngfxe
/// took it and its memory can be read (`memory`), else refused in the session's words.
pub(crate) fn refused(e: NotOpened, key: &str, file: &str, memory: Option<Memory>) -> PhoneState {
    match (e.taken_by, memory) {
        (Some(by), Some(m)) => PhoneState::OldSnapshot(OldSnapshot {
            key: key.to_owned(),
            file: file.to_owned(),
            later: by == TakenBy::Later,
            without_card: m.without_card,
            lines: e.lines,
        }),
        _ => PhoneState::Refused(e.lines),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_another_ngfxe_s_snapshot_whose_memory_reads_offers_a_phone() {
        let e = |taken_by| NotOpened {
            lines: vec!["why".to_owned()],
            taken_by,
        };
        let memory = |without_card| {
            Some(Memory {
                files: Vec::new(),
                without_card,
            })
        };
        let refusal = PhoneState::Refused(vec!["why".to_owned()]);
        assert_eq!(refused(e(None), "phone:a", "a.snap", memory(false)), refusal);
        assert_eq!(refused(e(Some(TakenBy::Earlier)), "phone:a", "a.snap", None), refusal);
        for (by, later, without_card) in [(TakenBy::Earlier, false, true), (TakenBy::Later, true, false)] {
            let state = refused(e(Some(by)), "phone:a", "a.snap", memory(without_card));
            let PhoneState::OldSnapshot(s) = state else {
                panic!("{state:?}")
            };
            assert_eq!((s.key.as_str(), s.file.as_str()), ("phone:a", "a.snap"));
            assert_eq!(
                (s.later, s.without_card, s.lines),
                (later, without_card, vec!["why".to_owned()])
            );
        }
        assert!(memory_of_nothing().is_err());
    }

    fn memory_of_nothing() -> Result<Memory, String> {
        memory(b"no snapshot", &[], None, false)
    }
}
