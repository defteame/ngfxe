// SPDX-License-Identifier: MPL-2.0

//! The memory a snapshot holds, as the files a phone's `media/` folder keeps, both hosts' rule: what is left of a
//! snapshot the machine cannot go on from, taken by another version of ngfxe, or with the phone's other DSP or other
//! settings. A phone of its own is made from it (`copy_phone` with a snapshot), and the start that was refused says so
//! ([`refused`]), as the load into a running phone does ([`not_loaded`]); the phone whose snapshot it is stays as it is.
//! A snapshot of another phone, or of another run of this one, is said to be that, by the phones' names ([`Whose`]).

use ngfxe_app_model::command::{Notice, OldSnapshot, PhoneState};
use ngfxe_app_model::folder::{CARD_FILE, NOR_FILE};
use ngfxe_emu_session::{Apart, TakenBy, snapshot};

use crate::driver::NotOpened;

/// The memory a snapshot holds.
pub(crate) struct Memory {
    /// The files, by their names in the phone's `media/` folder: the die first.
    pub(crate) files: Vec<(String, Vec<u8>)>,
    /// There was a memory card in the phone then, or there is one now, and none is among the files.
    pub(crate) without_card: bool,
    /// The phone has a SIM card, which a phone made from this gets as it is now (`cards::taken_beside_a_snapshot`).
    pub(crate) with_sim: bool,
}

/// The memory in the snapshot `snap`, taken on the die `laid` with the memory card `card` beside it, as its file;
/// `has_card`: the phone has one in now, `with_sim`: and a SIM card of its own.
///
/// # Errors
/// In words: no snapshot this build reads, or not taken on `laid`.
pub(crate) fn memory(
    snap: &[u8],
    laid: &[u8],
    card: Option<&[u8]>,
    has_card: bool,
    with_sim: bool,
) -> Result<Memory, String> {
    let mut files = crate::image_export::of_media(NOR_FILE, snapshot::media(snap, laid)?);
    let its = snapshot::memory_card(snap, card);
    let without_card = its.is_none() && (has_card || snapshot::card_of(snap).is_some());
    files.extend(its.map(|c| (CARD_FILE.to_owned(), c)));
    Ok(Memory {
        files,
        without_card,
        with_sim,
    })
}

/// The state of a phone that did not open: from the snapshot `file` of the phone `key`, where another version of ngfxe
/// took it, or the phone with its other DSP or other settings, and its memory can be read (`memory`), else refused in the
/// session's words.
pub(crate) fn refused(e: NotOpened, key: &str, file: &str, memory: Option<Memory>) -> PhoneState {
    match (e.taken_by, memory) {
        (Some(by), Some(m)) => PhoneState::OldSnapshot(old(by, e.lines, key, file, &m)),
        _ => PhoneState::Refused(e.lines),
    }
}

/// The phone that took a snapshot, as a host finds it by the die the snapshot names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Owner {
    /// None of the phones here.
    #[default]
    Unknown,
    /// The running phone, in an earlier run; `listed`: the snapshot is among its own, which start from there.
    This { listed: bool },
    /// Another phone, by its name.
    Other(String),
}

/// Whose a snapshot is that the running phone, `this` by its name, did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Whose {
    pub(crate) this: String,
    pub(crate) owner: Owner,
}

impl Whose {
    /// Why the snapshot does not load, where its identities say `apart` of it.
    fn words(&self, apart: Apart) -> String {
        let this = if self.this.is_empty() { "this phone" } else { &self.this };
        match (apart, &self.owner) {
            (Apart::Options, _) => format!("{this} had other settings when it was taken"),
            (_, Owner::Other(other)) => format!("it belongs to {other}, not to {this}"),
            (Apart::Phone | Apart::Die, Owner::This { listed }) => {
                let start = if *listed { ". Restore it from Snapshots" } else { "" };
                format!("it is from an earlier run of {this}{start}")
            }
            _ => format!("it belongs to another phone, not to {this}"),
        }
    }
}

/// What the running phone `key` says of the snapshot `file` that did not load (`e`: `Phone::load`'s): which version of
/// ngfxe or which DSP took it, and a phone from its memory on offer where that can be read (`memory`); or `whose` it is,
/// which is all that is said of another phone's.
pub(crate) fn not_loaded(e: NotOpened, key: &str, file: &str, memory: Option<Memory>, whose: &Whose) -> Notice {
    let another = e.apart == Some(Apart::Phone) && !matches!(whose.owner, Owner::This { .. });
    let Some(by) = e.taken_by.filter(|_| !another) else {
        let why = e.lines.last().map_or("the machine refused it", String::as_str);
        let why = why.strip_prefix("refusing snapshot: ").unwrap_or(why);
        let why = e.apart.map_or_else(|| why.to_owned(), |a| whose.words(a));
        return Notice::error(format!("Snapshot not loaded: {why}"));
    };
    let old = memory.map(|m| old(by, e.lines, key, file, &m));
    match by {
        TakenBy::Mode(mode) => Notice::other_dsp(mode == LLE, old),
        TakenBy::Settings(_) => Notice {
            old_snapshot: old.map(Box::new),
            ..Notice::error(format!("Snapshot not loaded: {}", whose.words(Apart::Options)))
        },
        TakenBy::Earlier | TakenBy::Later => Notice::old_snapshot(by == TakenBy::Later, old),
    }
}

/// The `--dsp` mode of the phone's own DSP code.
const LLE: &str = "lle";

fn old(by: TakenBy, lines: Vec<String>, key: &str, file: &str, memory: &Memory) -> OldSnapshot {
    OldSnapshot {
        key: key.to_owned(),
        file: file.to_owned(),
        later: by == TakenBy::Later,
        lle: match by {
            TakenBy::Mode(mode) => Some(mode == LLE),
            TakenBy::Earlier | TakenBy::Later | TakenBy::Settings(_) => None,
        },
        settings: match by {
            TakenBy::Settings(s) => Some(s.iter().map(|s| s.name().to_owned()).collect()),
            TakenBy::Mode(_) | TakenBy::Earlier | TakenBy::Later => None,
        },
        without_card: memory.without_card,
        with_sim: memory.with_sim,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_session::{Setting, Settings};

    use super::*;

    #[test]
    fn only_another_ngfxe_s_snapshot_whose_memory_reads_offers_a_phone() {
        let e = |taken_by| NotOpened {
            lines: vec!["why".to_owned()],
            taken_by,
            apart: None,
        };
        let memory = |without_card| {
            Some(Memory {
                files: Vec::new(),
                without_card,
                with_sim: !without_card,
            })
        };
        let refusal = PhoneState::Refused(vec!["why".to_owned()]);
        assert_eq!(refused(e(None), "phone:a", "a.snap", memory(false)), refusal);
        assert_eq!(refused(e(Some(TakenBy::Earlier)), "phone:a", "a.snap", None), refusal);
        for (by, later, lle, without_card) in [
            (TakenBy::Earlier, false, None, true),
            (TakenBy::Later, true, None, false),
            (TakenBy::Mode("hle"), false, Some(false), false),
            (TakenBy::Mode("lle"), false, Some(true), true),
        ] {
            let state = refused(e(Some(by)), "phone:a", "a.snap", memory(without_card));
            let PhoneState::OldSnapshot(s) = state else {
                panic!("{state:?}")
            };
            assert_eq!((s.key.as_str(), s.file.as_str()), ("phone:a", "a.snap"));
            assert_eq!(
                (s.later, s.lle, s.without_card, s.with_sim, s.lines),
                (later, lle, without_card, !without_card, vec!["why".to_owned()])
            );
        }
        assert!(memory_of_nothing().is_err());
        // the phone with other settings, named where the snapshot tells them
        let two = Settings::default().with(Setting::Sim).with(Setting::Network);
        for (which, names) in [(two, &["network", "sim"][..]), (Settings::default(), &[])] {
            let state = refused(e(Some(TakenBy::Settings(which))), "phone:a", "a.snap", memory(false));
            let PhoneState::OldSnapshot(s) = state else {
                panic!("{state:?}")
            };
            let said: Vec<&str> = s.settings.iter().flatten().map(String::as_str).collect();
            assert_eq!((s.settings.is_some(), said.as_slice()), (true, names));
            assert_eq!((s.later, s.lle), (false, None));
        }
    }

    #[test]
    fn a_load_refused_for_another_version_offers_a_phone_where_the_memory_reads() {
        let e = |taken_by| NotOpened {
            lines: vec!["first".to_owned(), "refusing snapshot: why".to_owned()],
            taken_by,
            apart: Some(Apart::Die),
        };
        let whose = Whose::default();
        let memory = || {
            Some(Memory {
                files: Vec::new(),
                without_card: true,
                with_sim: true,
            })
        };
        let n = not_loaded(e(Some(TakenBy::Earlier)), "phone:a", "a.snap", memory(), &whose);
        let old = *n.old_snapshot.clone().unwrap();
        assert_eq!((old.key.as_str(), old.file.as_str()), ("phone:a", "a.snap"));
        assert_eq!(
            (old.later, old.without_card, old.with_sim, old.lines.len()),
            (false, true, true, 2)
        );
        assert_eq!(n, Notice::old_snapshot(false, Some(old)));
        assert_eq!(
            not_loaded(e(Some(TakenBy::Later)), "phone:a", "a.snap", None, &whose),
            Notice::old_snapshot(true, None)
        );
        let n = not_loaded(e(Some(TakenBy::Mode("hle"))), "phone:a", "a.snap", memory(), &whose);
        let old = *n.old_snapshot.clone().unwrap();
        assert_eq!((old.later, old.lle), (false, Some(false)));
        assert_eq!(n, Notice::other_dsp(false, Some(old)));
        // a firmware that isn't the running phone's: the phone's own by the flash its runs started on, or another phone's
        let first = |owner| {
            let e = NotOpened {
                apart: Some(Apart::Phone),
                ..e(Some(TakenBy::Earlier))
            };
            assert!(e.asks_whose());
            let this = "Everyday phone".to_owned();
            not_loaded(e, "phone:a", "a.snap", memory(), &Whose { this, owner })
        };
        let n = first(Owner::This { listed: true });
        let old = n.old_snapshot.clone().map(|o| *o);
        assert!(old.is_some());
        assert_eq!(n, Notice::old_snapshot(false, old));
        for (owner, words) in [
            (Owner::Unknown, "it belongs to another phone, not to Everyday phone"),
            (
                Owner::Other("My phone".to_owned()),
                "it belongs to My phone, not to Everyday phone",
            ),
        ] {
            assert_eq!(first(owner), Notice::error(format!("Snapshot not loaded: {words}")));
        }
        let damaged = NotOpened { apart: None, ..e(None) };
        assert_eq!(
            not_loaded(damaged, "phone:a", "a.snap", memory(), &whose),
            Notice::error("Snapshot not loaded: why")
        );
    }

    #[test]
    fn a_snapshot_of_another_phone_or_run_is_said_to_be_that_by_the_phones_names() {
        let says = |apart, owner| {
            let e = NotOpened {
                lines: vec!["refusing snapshot: the snapshot was taken on a different die (--flash)".to_owned()],
                taken_by: None,
                apart: Some(apart),
            };
            let this = "Everyday phone".to_owned();
            not_loaded(e, "phone:a", "a.snap", None, &Whose { this, owner }).text
        };
        let other = || Owner::Other("My phone".to_owned());
        for (apart, owner, words) in [
            (Apart::Phone, other(), "it belongs to My phone, not to Everyday phone"),
            (Apart::Die, other(), "it belongs to My phone, not to Everyday phone"),
            (
                Apart::Phone,
                Owner::Unknown,
                "it belongs to another phone, not to Everyday phone",
            ),
            (
                Apart::Die,
                Owner::Unknown,
                "it belongs to another phone, not to Everyday phone",
            ),
            (
                Apart::Phone,
                Owner::This { listed: true },
                "it is from an earlier run of Everyday phone. Restore it from Snapshots",
            ),
            (
                Apart::Die,
                Owner::This { listed: true },
                "it is from an earlier run of Everyday phone. Restore it from Snapshots",
            ),
            (
                Apart::Die,
                Owner::This { listed: false },
                "it is from an earlier run of Everyday phone",
            ),
            (
                Apart::Options,
                Owner::Unknown,
                "Everyday phone had other settings when it was taken",
            ),
        ] {
            assert_eq!(says(apart, owner), format!("Snapshot not loaded: {words}"));
        }
    }

    fn memory_of_nothing() -> Result<Memory, String> {
        memory(b"no snapshot", &[], None, false, false)
    }
}
