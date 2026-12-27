// SPDX-License-Identifier: MPL-2.0

//! The operator's Sync service, `http://sync.operator/`: a phone's Sync program keeps its contacts, and its calendar
//! with the tasks, the same as the service's (SyncML 1.1 over HTTP, `ngfxe-syncml`), and its notes where it has them.
//!
//! The phone posts each of its messages in WBXML and reads the service's in the answer, over the gateway or without it.
//! The service takes any user name and password. Entries for the phone come from the host ([`Sync::put`]); what the
//! service keeps and what a synchronisation does goes to it ([`Sync::take_report`]). Nothing leaves the machine. The
//! stores and the session are state ([`state`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::sync::{SyncCounts, SyncEntry, SyncReport, SyncStage, SyncStore};
pub use ngfxe_syncml::OCTETS_MAX;
pub use ngfxe_syncml::Service;
use ngfxe_syncml::{Refused, Stage, TYPE_WBXML, Unput};

use crate::gate;

pub mod state;
pub use state::{SECTION, STATE_VERSION};

/// The service's host name.
pub const HOST: &str = "sync.operator";
/// Its address as a phone's settings give it.
pub const URL: &str = "http://sync.operator/";
/// The contacts' store at it, as a phone's settings name it.
pub const CONTACTS: &str = "contacts";
/// The calendar's, the tasks in it.
pub const CALENDAR: &str = "calendar";
/// The notes'.
pub const NOTES: &str = "notes";
/// The stores' addresses, in the engine's order.
const ALL: [&str; ngfxe_syncml::STORES] = [CONTACTS, CALENDAR, NOTES];
/// The user name in the settings the operator sends.
pub const LOGIN: &str = "phone";
/// The password in them.
pub const PASSWORD: &str = "phone";

/// How long a phone in the middle of a synchronisation may say nothing before the host hears that it stopped, ms \[S\]:
/// a slow phone writes a message's contacts for tens of seconds. It may still go on after that.
const SILENT_MS: u64 = 120_000;

/// What the host has to hear.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
enum News {
    #[default]
    Nothing,
    /// How far the synchronisation is.
    Progress,
    /// That, and the entries.
    Entries,
}

/// Whether the service still waits for the phone in the middle of a synchronisation. The phone's next message makes it
/// [`Wait::Yes`] again.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Wait {
    #[default]
    Yes = 0,
    /// The phone has said nothing for [`SILENT_MS`].
    Silent = 1,
    /// The phone closed its data connection.
    Left = 2,
}

/// The service.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Sync {
    /// The stores, and the session with the phone.
    pub service: Service,
    /// A computer beside the phone alone uses it: a phone's own Sync program is turned away, its message unread, for one
    /// that would harm itself. Wiring, not state.
    pub by_pc: bool,
    /// Messages answered.
    pub n_answered: u32,
    /// Requests that were no SyncML message.
    pub n_refused: u32,
    /// The tick the phone was last heard at, once [`Sync::poll`] has seen its message.
    heard: Option<u64>,
    /// Whether it waits for the phone in the middle of a synchronisation.
    wait: Wait,
    /// What it did, for the network's notes.
    notes: Vec<String>,
    /// What the host has to hear.
    news: News,
}

impl Sync {
    /// Puts entries (vCards, vCalendars of one event or task each, and notes as plain text) into the stores of their
    /// media types, for the phone's next synchronisation: all of them or none. Returns how many the service had not
    /// yet. `again`: what may be at the phone already ([`SyncReport::unsure`]) goes to it too.
    ///
    /// # Errors
    ///
    /// Why it took none.
    pub fn put(&mut self, entries: &[SyncEntry], again: bool) -> Result<u32, String> {
        let all: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|e| (e.content_type.as_str(), e.data.as_slice()))
            .collect();
        let n = self.service.put(&all).map_err(|why| match why {
            Unput::Kind => String::from("the Sync service keeps vCards, vCalendars and plain texts alone"),
            Unput::Full => format!(
                "the Sync service has no room for them: it keeps at most {} contacts, as many calendar entries and as \
                 many notes",
                ngfxe_syncml::ITEMS_MAX
            ),
        })?;
        // in the middle of a synchronisation nobody knows yet which these are
        if again && self.stage() != SyncStage::Running {
            self.service.send_unsure();
        }
        self.news = News::Entries;
        Ok(n)
    }

    /// Puts the service a computer synchronised the phone with, as its octets, in place of this one. The host hears of it
    /// where its entries or its last session differ.
    ///
    /// # Errors
    ///
    /// The octets are no service's: this one stays as it is.
    pub fn put_back(&mut self, octets: &[u8]) -> Result<(), String> {
        let s = Service::of_octets(octets).ok_or_else(|| String::from("it is no service this build knows"))?;
        let had = core::mem::replace(&mut self.service, s);
        (self.heard, self.wait) = (None, Wait::Yes);
        let mut stores = had.stores.iter().zip(&self.service.stores);
        if had.session != self.service.session || stores.any(|(a, b)| a.entries != b.entries) {
            self.news = News::Entries;
        }
        Ok(())
    }

    /// Where the last synchronisation stands.
    #[must_use]
    pub fn stage(&self) -> SyncStage {
        let session = &self.service.session;
        match session.stage {
            _ if session.messages == 0 => SyncStage::None,
            Stage::Over => SyncStage::Done,
            Stage::Ended => SyncStage::Ended,
            Stage::Alerts | Stage::Changes | Stage::Results => match self.wait {
                Wait::Yes => SyncStage::Running,
                Wait::Silent => SyncStage::Silent,
                Wait::Left => SyncStage::Ended,
            },
        }
    }

    /// What the host has to hear since the last call: how the synchronisation goes, and the entries where they may have
    /// changed.
    pub fn take_report(&mut self) -> Option<SyncReport> {
        let news = core::mem::take(&mut self.news);
        if news == News::Nothing {
            return None;
        }
        let counts = self.service.session.stores.iter().map(|s| {
            let [added, changed, deleted, sent, refused] = s.counts;
            SyncCounts {
                store: match s.store {
                    0 => SyncStore::Contacts,
                    1 => SyncStore::Calendar,
                    _ => SyncStore::Notes,
                },
                added,
                changed,
                deleted,
                sent,
                refused,
            }
        });
        let entry = |(kind, data): (&str, &[u8])| SyncEntry {
            content_type: String::from(kind),
            data: data.to_vec(),
        };
        let told = news == News::Entries;
        // what is on its way in the middle of a synchronisation is no question yet
        let unsure = (0..).zip(self.service.stores.iter().flat_map(|s| &s.entries).filter(|e| !e.gone));
        let over = told && self.stage() != SyncStage::Running;
        let unsure = unsure.filter(|(_, e)| over && e.sent);
        let stores = self.service.session.stores.iter().filter(|_| over);
        let refused = stores.flat_map(|s| {
            let i = usize::try_from(s.store).ok();
            let all = i
                .and_then(|i| self.service.stores.get(i))
                .into_iter()
                .flat_map(|x| &x.entries);
            all.filter(|e| s.refused.contains(&e.id))
        });
        Some(SyncReport {
            stage: self.stage(),
            counts: counts.collect(),
            unsure: unsure.map(|(i, _)| i).collect(),
            refused: refused.map(|e| entry((&e.kind, &e.data))).collect(),
            short: over && self.service.stores.iter().any(|s| s.short),
            entries: told.then(|| ALL.iter().flat_map(|u| self.entries(u)).map(entry).collect()),
        })
    }

    /// When [`Sync::poll`] is due, with `ms` ticks a millisecond: only in the middle of a synchronisation.
    #[must_use]
    pub fn next_due(&self, ms: u64) -> Option<u64> {
        (self.stage() == SyncStage::Running).then(|| match self.heard {
            Some(t) => t.saturating_add(SILENT_MS.saturating_mul(ms)),
            None => 0,
        })
    }

    /// Watches at tick `now` whether the phone goes on.
    pub fn poll(&mut self, now: u64, ms: u64) {
        if self.stage() != SyncStage::Running {
            return;
        }
        let since = *self.heard.get_or_insert(now);
        if now.saturating_sub(since) >= SILENT_MS.saturating_mul(ms) {
            self.stops(
                Wait::Silent,
                "the phone has stopped in the middle of its synchronisation",
            );
        }
    }

    /// The phone has closed its data connection, as it does when its person cancels a synchronisation: one it was in the
    /// middle of has ended.
    pub fn phone_left(&mut self) {
        if matches!(self.stage(), SyncStage::Running | SyncStage::Silent) {
            self.stops(
                Wait::Left,
                "the phone closed its connection in the middle of its synchronisation",
            );
        }
    }

    /// Waits no more for the phone, as `wait` says; the host hears `why`, and what the service has by now.
    fn stops(&mut self, wait: Wait, why: &str) {
        self.wait = wait;
        self.news = News::Entries;
        self.notes.push(format!("the operator's Sync service: {why}"));
    }

    /// The entries of the store `uri` ([`CONTACTS`], [`CALENDAR`], [`NOTES`]): each with its media type and its content.
    pub fn entries(&self, uri: &str) -> impl Iterator<Item = (&str, &[u8])> {
        let i = ALL.iter().position(|u| *u == uri);
        let store = i.and_then(|i| self.service.stores.get(i)).into_iter();
        store
            .flat_map(|s| &s.entries)
            .filter(|e| !e.gone)
            .map(|e| (e.kind.as_str(), e.data.as_slice()))
    }

    /// The notes since the last call.
    pub fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// Answers the phone's request `r` to [`HOST`].
    pub fn serve(&mut self, r: &gate::Req) -> gate::Resp {
        let plain = |status, text: &str| {
            let mut a = gate::Resp::ok("text/plain", Vec::from(text.as_bytes()));
            a.status = status;
            a
        };
        if r.method != "POST" {
            return plain(405, "a phone's Sync program posts here\n");
        }
        if self.by_pc {
            self.notes.push(String::from(
                "the operator's Sync service: the phone's own Sync program is turned away: this version is not to use it",
            ));
            return plain(403, "not for this phone\n");
        }
        match self.service.answer(&r.body) {
            Ok(body) => {
                self.n_answered = self.n_answered.wrapping_add(1);
                (self.heard, self.wait) = (None, Wait::Yes);
                self.news = self.news.max(if self.service.session.running() {
                    News::Progress
                } else {
                    News::Entries
                });
                for t in self.service.take_told() {
                    self.notes.push(format!(
                        "the operator's Sync service: {} synchronised: from the phone {} new, {} changed, {} deleted; \
                         {} to it, {} it refused",
                        t.store, t.added, t.changed, t.deleted, t.sent, t.refused
                    ));
                }
                let mut a = gate::Resp::ok(TYPE_WBXML, body);
                a.what = format!("SyncML message {}", self.service.session.messages);
                a
            }
            Err(Refused::Endless) => {
                self.n_refused = self.n_refused.wrapping_add(1);
                self.news = News::Entries;
                self.notes.push(String::from(
                    "the operator's Sync service: the phone sends the same entry without end: the synchronisation is over",
                ));
                plain(500, "the same entry without end\n")
            }
            Err(Refused::NotSyncml) => {
                self.n_refused = self.n_refused.wrapping_add(1);
                self.notes.push(format!(
                    "the operator's Sync service: the phone posted {} octets of {} that are no SyncML 1.1 message",
                    r.body.len(),
                    if r.content_type.is_empty() {
                        "no type"
                    } else {
                        &r.content_type
                    }
                ));
                plain(400, "not a SyncML 1.1 message\n")
            }
        }
    }
}
