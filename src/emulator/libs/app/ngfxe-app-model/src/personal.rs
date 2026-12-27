// SPDX-License-Identifier: MPL-2.0

//! A running phone's personal data as a page asks for it and is told it: its contacts, text messages, calendar (with the
//! to-do list and the notes) and calls, read over the phone's cable when a person opens them or exports them, never by
//! themselves. [`PersonalView`] says how far the reads are, and [`PersonalFound`] carries a list once it is read. The
//! core keeps none of it: the page has the only copy, and drops it when the phone goes back to a snapshot or restarts.
//!
//! A Series 60 phone keeps its lists in files, which are read with its others, whether it runs or not: they come with the
//! listing, as [`PersonalKept`].

pub use ngfxe_media::personal::{NoSim, Personal};
use serde::{Deserialize, Serialize};

/// One of a phone's lists.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum PersonalList {
    /// The contacts, the phone's and the SIM card's.
    Contacts,
    /// The text messages in every folder.
    Messages,
    /// The calendar, the to-do list and the notes.
    Calendar,
    /// The missed, received and dialled calls.
    Calls,
}

impl PersonalList {
    /// Every list, the shortest reads first.
    pub const ALL: [PersonalList; 4] = [
        PersonalList::Contacts,
        PersonalList::Messages,
        PersonalList::Calendar,
        PersonalList::Calls,
    ];
}

/// Where a list's read stands.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum PersonalState {
    /// It waits: behind another list, for the cable, or for the phone to start ([`PersonalRow::why`]).
    #[default]
    Waiting,
    /// Being read.
    Reading,
    /// Read ([`PersonalFound`] carried it).
    Ready,
    /// The person stopped it.
    Stopped,
    /// It could not be read ([`PersonalRow::why`]).
    Failed,
}

/// A list's read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PersonalRow {
    /// The list.
    pub list: PersonalList,
    /// Where it stands.
    pub state: PersonalState,
    /// The entries read so far.
    pub done: u32,
    /// The entries there are; 0 until the phone has said.
    pub total: u32,
    /// What it waits for, or why it failed, for people.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<String>,
}

/// The reads asked for last, whenever one moves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PersonalView {
    /// A row a list, in the order they are read.
    pub rows: Vec<PersonalRow>,
}

impl PersonalView {
    /// `lists`, none of which can be read, and why.
    #[must_use]
    pub fn failed(lists: &[PersonalList], why: &str) -> PersonalView {
        let row = |l: &PersonalList| PersonalRow {
            list: *l,
            state: PersonalState::Failed,
            done: 0,
            total: 0,
            why: Some(why.to_owned()),
        };
        PersonalView {
            rows: lists.iter().map(row).collect(),
        }
    }
}

/// A list, read.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PersonalFound {
    /// The list.
    pub list: PersonalList,
    /// Its records; the other lists are left out.
    pub found: Personal,
    /// Why what the SIM card keeps is not here; absent where it is. What the phone itself holds is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub no_sim: Option<NoSim>,
    /// Entries the phone holds that could not be read.
    pub lost: u32,
}

/// A list as a phone's own files hold it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PersonalKept {
    /// The list: [`PersonalState::Ready`], or [`PersonalState::Failed`] and why.
    pub row: PersonalRow,
    /// What it holds, where it could be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub found: Option<PersonalFound>,
}

/// What a person exports of it ([`PersonalFound`]'s lists together).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PersonalData {
    /// The records; a list that was not asked for, or not read, is left out.
    pub found: Personal,
    /// Why what the SIM card keeps is not here ([`PersonalFound::no_sim`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub no_sim: Option<NoSim>,
    /// Entries the phone holds that could not be read.
    #[serde(default)]
    pub lost: u32,
    /// The lists that could not be read, and those read of which an entry could not: that one of them holds nothing is
    /// not known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PersonalList>>", optional))]
    pub unread: Vec<PersonalList>,
}

impl core::fmt::Debug for PersonalData {
    /// That it is there, never what it says.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PersonalData")
            .field("no_sim", &self.no_sim)
            .field("lost", &self.lost)
            .field("unread", &self.unread)
            .finish_non_exhaustive()
    }
}

impl core::fmt::Debug for PersonalFound {
    /// The list, never what it says.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PersonalFound")
            .field("list", &self.list)
            .field("no_sim", &self.no_sim)
            .field("lost", &self.lost)
            .finish_non_exhaustive()
    }
}

/// What a person is told while a read waits, and when it fails.
pub mod words {
    /// Behind an install over the cable.
    pub const INSTALL: &str = "Waiting for the cable: an install has it.";
    /// A PC tool is connected.
    pub const TOOL: &str = "A PC tool has the cable. Reading waits until it disconnects.";
    /// The phone does not answer yet.
    pub const STARTING: &str = "The phone is still starting.";
    /// It stopped answering, or never did.
    pub const SILENT: &str = "The phone didn't answer. It may be busy.";
    /// No phone runs.
    pub const NO_PHONE: &str = "Start the phone first: its contacts and messages are read while it runs.";
    /// This phone's cable carries none of it.
    pub const NO_CABLE: &str = "This phone's contacts and messages can't be read.";
    /// What is in its memory is no list of contacts.
    pub const UNREAD: &str = "This phone's contacts can't be read from its memory.";
    /// The phone is not the one that was being read.
    pub const RESTORED: &str = "The phone went back to a snapshot.";
}
