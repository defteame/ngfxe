// SPDX-License-Identifier: MPL-2.0

//! The memory a snapshot holds, as the files a phone's `media/` folder keeps, both hosts' rule: what is left of a
//! snapshot another version of ngfxe took, which the machine cannot go on from. A phone of its own is made from it
//! (`copy_phone` with a snapshot), and the start that was refused says so ([`refused`]), as the load into a running phone
//! does ([`not_loaded`]); the phone whose snapshot it is stays as it is.

use ngfxe_app_model::command::{Notice, OldSnapshot, PhoneState};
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
        (Some(by), Some(m)) => PhoneState::OldSnapshot(old(by, e.lines, key, file, &m)),
        _ => PhoneState::Refused(e.lines),
    }
}

/// What the running phone `key` says of the snapshot `file` that did not load (`e`: `Phone::load`'s): which version of
/// ngfxe took it, and a phone from its memory on offer where that can be read (`memory`).
pub(crate) fn not_loaded(e: NotOpened, key: &str, file: &str, memory: Option<Memory>) -> Notice {
    let Some(by) = e.taken_by else {
        let why = e.lines.last().map_or("the machine refused it", String::as_str);
        return Notice::error(format!("Snapshot not loaded: {why}"));
    };
    let old = memory.map(|m| old(by, e.lines, key, file, &m));
    Notice::old_snapshot(by == TakenBy::Later, old)
}

fn old(by: TakenBy, lines: Vec<String>, key: &str, file: &str, memory: &Memory) -> OldSnapshot {
    OldSnapshot {
        key: key.to_owned(),
        file: file.to_owned(),
        later: by == TakenBy::Later,
        without_card: memory.without_card,
        lines,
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

    #[test]
    fn a_load_refused_for_another_version_offers_a_phone_where_the_memory_reads() {
        let e = |taken_by| NotOpened {
            lines: vec!["first".to_owned(), "why".to_owned()],
            taken_by,
        };
        let memory = || {
            Some(Memory {
                files: Vec::new(),
                without_card: true,
            })
        };
        let n = not_loaded(e(Some(TakenBy::Earlier)), "phone:a", "a.snap", memory());
        let old = *n.old_snapshot.clone().unwrap();
        assert_eq!((old.key.as_str(), old.file.as_str()), ("phone:a", "a.snap"));
        assert_eq!((old.later, old.without_card, old.lines.len()), (false, true, 2));
        assert_eq!(n, Notice::old_snapshot(false, Some(old)));
        assert_eq!(
            not_loaded(e(Some(TakenBy::Later)), "phone:a", "a.snap", None),
            Notice::old_snapshot(true, None)
        );
        assert_eq!(
            not_loaded(e(None), "phone:a", "a.snap", memory()),
            Notice::error("Snapshot not loaded: why")
        );
    }

    fn memory_of_nothing() -> Result<Memory, String> {
        memory(b"no snapshot", &[], None, false)
    }
}
