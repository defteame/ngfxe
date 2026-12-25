// SPDX-License-Identifier: MPL-2.0

//! The lists of a person's that a Series 60 phone keeps in its files, as the listing carries them: its contacts, its
//! text messages and its calls. They are read with the files and change with them. What the SIM card keeps is not in the
//! phone's memory, which each list with a part there says.

use ngfxe_app_proto::protocol::{PersonalFound, PersonalKept, PersonalList, PersonalRow, PersonalState};
use ngfxe_fw_media::{Kept, Media, Refusal};
use ngfxe_media::personal::{NoSim, Personal};

/// A list whose file does not read.
const NOT_READ: &str = "This list can't be read from the phone's memory.";

/// The list of `read`, its records as `found` puts them.
fn list<T>(list: PersonalList, read: Result<Kept<T>, Refusal>, found: impl FnOnce(Vec<T>) -> Personal) -> PersonalKept {
    let row = |state, n, why| PersonalRow {
        list,
        state,
        done: n,
        total: n,
        why,
    };
    let Ok(kept) = read else {
        let why = Some(NOT_READ.to_owned());
        return PersonalKept {
            row: row(PersonalState::Failed, 0, why),
            found: None,
        };
    };
    PersonalKept {
        row: row(PersonalState::Ready, kept.records.len() as u32, None),
        found: Some(PersonalFound {
            list,
            found: found(kept.records),
            no_sim: (list != PersonalList::Calls).then_some(NoSim::Unread),
            lost: kept.lost,
        }),
    }
}

/// The lists in `media`, a Series 60 phone's; `before`: as they were last read. A running phone may be changing one: it
/// stays as it was until it reads again.
pub(crate) fn lists(media: &Media<'_>, before: &[PersonalKept], running: bool) -> Vec<PersonalKept> {
    let contacts = |c| Personal {
        contacts: Some(c),
        ..Personal::default()
    };
    let messages = |m| Personal {
        messages: Some(m),
        ..Personal::default()
    };
    let calls = |c| Personal {
        calls: Some(c),
        ..Personal::default()
    };
    let mut lists = vec![
        list(PersonalList::Contacts, media.contacts(), contacts),
        list(PersonalList::Messages, media.messages(), messages),
        list(PersonalList::Calls, media.calls(), calls),
    ];
    for l in lists.iter_mut().filter(|l| running && l.found.is_none()) {
        if let Some(b) = before.iter().find(|b| b.row.list == l.row.list) {
            *l = b.clone();
        }
    }
    lists
}
