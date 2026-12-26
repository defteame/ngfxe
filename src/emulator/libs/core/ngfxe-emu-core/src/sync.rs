// SPDX-License-Identifier: MPL-2.0

//! What the operator's Sync service tells the host, as plain data: the entries it keeps, and what a synchronisation
//! with the phone is doing and did. The service holds them (`ngfxe-ipnet`'s `sync`); the assembly that owns the network
//! passes them to and from the host (`ngfxe-assembly`'s `World`), and the session carries them in its protocol.

use alloc::string::String;
use alloc::vec::Vec;

/// An entry: a contact, an appointment, a task or a note.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SyncEntry {
    /// Its media type (`text/x-vcard`, `text/x-vcalendar`, `text/plain`).
    pub content_type: String,
    /// The card or the calendar that holds it alone, or a note's text.
    pub data: Vec<u8>,
}

/// Which of the service's stores.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SyncStore {
    /// The contacts.
    Contacts,
    /// The calendar, with the tasks.
    Calendar,
    /// The notes.
    Notes,
}

/// What a synchronisation did to one store so far.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SyncCounts {
    /// The store.
    pub store: SyncStore,
    /// Entries that came from the phone.
    pub added: u32,
    /// Entries the phone changed.
    pub changed: u32,
    /// Entries the phone deleted.
    pub deleted: u32,
    /// Changes the phone took.
    pub sent: u32,
    /// Changes it refused.
    pub refused: u32,
}

/// Where a synchronisation stands.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum SyncStage {
    /// The phone has not synchronised.
    #[default]
    None,
    /// It is at it.
    Running,
    /// It finished.
    Done,
    /// It stopped before the end: it said so, or closed its connection.
    Ended,
    /// It fell silent before the end, its connection still open.
    Silent,
}

/// The service's report to the host.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SyncReport {
    /// Where the last synchronisation stands.
    pub stage: SyncStage,
    /// What it did, for each store it is about.
    pub counts: Vec<SyncCounts>,
    /// The entries the service keeps, contacts first, where they may have changed; `None` while the phone is at it.
    pub entries: Option<Vec<SyncEntry>>,
    /// Those of `entries` that went to the phone without a word of it since, by their places there: it may have them.
    pub unsure: Vec<u32>,
    /// What the phone didn't take in the last synchronisation: it hasn't it, or not as it is here.
    pub refused: Vec<SyncEntry>,
    /// The phone went off in the middle of a synchronisation and no longer knows what is new or changed on it: what is here
    /// may lack some of its entries.
    pub short: bool,
}
