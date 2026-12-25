// SPDX-License-Identifier: MPL-2.0

//! The lists of a person's that a Series 60 phone keeps in its files, as the listing carries them: its contacts, its
//! text messages, its calendar and its calls. They are read with the files and change with them. What the SIM card keeps is not in the
//! phone's memory: it joins them from the card's own file ([`Sim`]), and where there is none, each list with a part there
//! says so.

use ngfxe_app_proto::protocol::{PersonalFound, PersonalKept, PersonalList, PersonalRow, PersonalState};
use ngfxe_card::sim;
use ngfxe_fw_media::{Media, Refusal};
use ngfxe_media::personal::{Contact, NoSim, Personal, TextMessage};

/// A list whose file does not read.
const NOT_READ: &str = "This list can't be read from the phone's memory.";

/// What the phone calls the texts on its SIM card.
const ON_SIM: &str = "SIM messages";

/// What is known of the phone's SIM card.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Sim {
    /// Nothing, or a file that holds no card.
    #[default]
    Unread,
    /// There is none in the phone.
    Out,
    /// What a person has on it, and how many more of each could not be read.
    Card {
        contacts: (Vec<Contact>, u32),
        messages: (Vec<TextMessage>, u32),
    },
}

impl Sim {
    /// The card in `kept`, its file's bytes, or none in the phone.
    pub(crate) fn of(kept: Option<&[u8]>) -> Sim {
        let Some(kept) = kept else { return Sim::Out };
        let Ok(Ok(files)) = sim::files(kept).map(|f| f.collect::<Result<Vec<_>, _>>()) else {
            return Sim::Unread;
        };
        let file = |id| files.iter().find(|f| f.id == id).map(|f| (f.bytes, f.record));
        Sim::Card {
            contacts: file(sim::CONTACTS).map_or_else(Default::default, |(b, n)| ngfxe_phonet::sim::contacts(b, n)),
            messages: file(sim::MESSAGES)
                .map_or_else(Default::default, |(b, n)| ngfxe_phonet::sim::messages(b, n, ON_SIM)),
        }
    }

    /// `kept`, a list of the phone's own, with what the card has for it after it.
    pub(crate) fn beside(&self, kept: &PersonalKept) -> PersonalKept {
        let mut kept = kept.clone();
        let Some(f) = kept.found.as_mut() else { return kept };
        let (more, lost) = match (self, &mut f.found) {
            (
                _,
                Personal {
                    contacts: None,
                    messages: None,
                    ..
                },
            ) => return kept,
            (Sim::Unread, _) => {
                f.no_sim = Some(NoSim::Unread);
                return kept;
            }
            (Sim::Out, _) => {
                f.no_sim = Some(NoSim::Out);
                return kept;
            }
            (
                Sim::Card {
                    contacts: (more, lost), ..
                },
                Personal { contacts: Some(c), .. },
            ) => {
                c.extend(more.iter().cloned());
                (more.len(), *lost)
            }
            (
                Sim::Card {
                    messages: (more, lost), ..
                },
                Personal { messages: Some(m), .. },
            ) => {
                m.extend(more.iter().cloned());
                (more.len(), *lost)
            }
        };
        f.lost = f.lost.saturating_add(lost);
        kept.row.done = kept.row.done.saturating_add(more as u32);
        kept.row.total = kept.row.done;
        kept
    }
}

/// The list of `read`: its records, how many they are, and how many more could not be read.
fn list(list: PersonalList, read: Result<(Personal, usize, u32), Refusal>) -> PersonalKept {
    let row = |state, n, why| PersonalRow {
        list,
        state,
        done: n,
        total: n,
        why,
    };
    let Ok((found, n, lost)) = read else {
        let why = Some(NOT_READ.to_owned());
        return PersonalKept {
            row: row(PersonalState::Failed, 0, why),
            found: None,
        };
    };
    PersonalKept {
        row: row(PersonalState::Ready, n as u32, None),
        found: Some(PersonalFound {
            list,
            found,
            no_sim: None,
            lost,
        }),
    }
}

/// The lists in `media`, a Series 60 phone's, without the SIM card's; `lost`: how many multimedia messages could not be
/// read, which are not in the lists; `before`: as they were last read. A running phone may be changing one: it stays as it
/// was until it reads again.
pub(crate) fn lists(media: &Media<'_>, lost: u32, before: &[PersonalKept], running: bool) -> Vec<PersonalKept> {
    let none = Personal::default;
    let contacts = media.contacts().map(|k| {
        let n = k.records.len();
        let contacts = Some(k.records);
        (Personal { contacts, ..none() }, n, k.lost)
    });
    let messages = media.messages().map(|k| {
        let n = k.records.len();
        let messages = Some(k.records);
        (Personal { messages, ..none() }, n, k.lost.saturating_add(lost))
    });
    let calendar = media.calendar().map(|(c, lost)| {
        let n = c.events.len() + c.todos.len() + c.notes.len();
        let calendar = Some(c);
        (Personal { calendar, ..none() }, n, lost)
    });
    let calls = media.calls().map(|k| {
        let n = k.records.len();
        let calls = Some(k.records);
        (Personal { calls, ..none() }, n, k.lost)
    });
    let mut lists = vec![
        list(PersonalList::Contacts, contacts),
        list(PersonalList::Messages, messages),
        list(PersonalList::Calendar, calendar),
        list(PersonalList::Calls, calls),
    ];
    for l in lists.iter_mut().filter(|l| running && l.found.is_none()) {
        if let Some(b) = before.iter().find(|b| b.row.list == l.row.list) {
            *l = b.clone();
        }
    }
    lists
}
