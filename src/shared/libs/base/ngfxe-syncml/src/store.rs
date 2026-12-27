// SPDX-License-Identifier: MPL-2.0

//! A store of the service: its entries, and what is known of the phone's.
//!
//! A session may break off anywhere, and what a phone says it has afterwards may be less than it has: one switched off
//! in the middle of a session forgets when each of its contacts changed, and answers a comparison of everything with
//! two of them \[C:run: the 6220, the 6610i, the 7250i, the 5140, the 3220, the 6020 and the 6230\]. So an entry isn't
//! deleted here because the phone's list lacks it, and one that was added at the phone without a word of it since isn't
//! sent again by itself ([`Entry::sent`]).
//!
//! Such a phone also counts its contacts anew: a number it once gave is another contact's now, or nobody's, and it
//! writes over that other one when it is told to change it \[C:run\]. So none of the old numbers is used again
//! ([`Store::forget`]).
//!
//! It still says how many more contacts it has room for, and so how many it has. Where the service has heard of fewer,
//! as one that begins anew after such a session has, an entry that is new here may be there already: it is held back
//! too ([`Store::strangers`]).

use alloc::string::String;
use alloc::vec::Vec;

use crate::alike::{Alike, alike, called, joined, said, same_day};

/// An entry of a store.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Entry {
    /// The service's id for it.
    pub id: u32,
    /// The store's count at its last change.
    pub changed: u64,
    /// The same of the state the phone confirmed; 0: none.
    pub there: u64,
    /// The phone may have it, though it hasn't said so: it went there as a new one and no word of it came back, or the
    /// phone has entries the service has never heard of.
    pub sent: bool,
    /// It was deleted: kept until the phone has heard.
    pub gone: bool,
    /// Its media type.
    pub kind: String,
    /// Its content.
    pub data: Vec<u8>,
}

/// Its content's length alone: somebody's contact has no place in a log.
impl core::fmt::Debug for Entry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("changed", &self.changed)
            .field("there", &self.there)
            .field("sent", &self.sent)
            .field("gone", &self.gone)
            .field("kind", &self.kind)
            .field("octets", &self.data.len())
            .finish()
    }
}

/// An entry whose number at the phone is void (`Store::forget`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Old {
    /// The service's id of it.
    pub id: u32,
    /// The number it had.
    pub was: u32,
    /// The highest one it can have where the phone has numbered its entries anew.
    pub most: u32,
}

/// A store: its entries, and what the phone and the service know of each other's.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Store {
    /// The entries.
    pub entries: Vec<Entry>,
    /// The changes so far.
    pub count: u64,
    /// The last id given.
    pub ids: u32,
    /// The phone's anchor of the last synchronisation that came to its end; empty: there was none.
    pub anchor: String,
    /// The one before it, for a phone that didn't hear the last one's end.
    pub before: String,
    /// The phone's id of each entry it has. An entry the phone has twice has both.
    pub map: Vec<(String, u32)>,
    /// The entries it had when it lost its record (`Store::forget`), until it gives each a number again.
    pub old: Vec<Old>,
    /// The phone has lost its record of what changed when (module head), and has not named more than `NAMED` entries
    /// since: its list of everything is short.
    pub short: bool,
    /// The service has known of all the phone has, or a person has said to go on without that (`Store::strangers`).
    pub seen: bool,
}

/// The most entries that a phone without a record names of all it has: its first and its middle one \[C:run\].
const NAMED: usize = 2;

/// Whether neither of two entries that are the same has anything the other has not.
fn equal(a: &[u8], b: &[u8]) -> bool {
    joined(a, b).is_none() && joined(b, a).is_none()
}

/// What the phone gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gives {
    /// What it changed.
    Changes,
    /// What it has, for a comparison. `same`: the phone and the service remember the same last time, so its ids are
    /// those it had then.
    All { same: bool },
}

impl Store {
    fn change(&mut self) -> u64 {
        self.count = self.count.saturating_add(1);
        self.count
    }

    pub(crate) fn entry(&mut self, id: u32) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// The service's id of the entry the phone calls `phone`.
    pub(crate) fn known(&self, phone: &str) -> Option<u32> {
        self.map.iter().find(|m| m.0 == phone).map(|m| m.1)
    }

    /// The phone's ids of the entry `id`.
    pub(crate) fn names(&self, id: u32) -> impl Iterator<Item = &str> {
        self.map.iter().filter(move |m| m.1 == id).map(|m| m.0.as_str())
    }

    /// Whether the phone has the entry `id`, by an id of its own.
    fn tied(&self, id: u32) -> bool {
        self.names(id).next().is_some()
    }

    /// The phone calls the entry `id` `phone`.
    pub(crate) fn tie(&mut self, phone: &str, id: u32) {
        self.map.retain(|m| m.0 != phone);
        self.map.push((String::from(phone), id));
        self.old.retain(|o| o.id != id);
    }

    /// Whether the entry goes to the phone: it isn't as the phone confirmed it, and may not be there already.
    pub(crate) fn owed(&self, e: &Entry) -> bool {
        !e.sent && e.changed != e.there && (self.tied(e.id) || (!e.gone && e.there == 0))
    }

    /// Whether the phone has an older state of the entry, or still has it, and can't be told: it has forgotten its number.
    /// `i`: the store's number.
    pub(crate) fn stuck(&self, i: usize, e: &Entry) -> bool {
        let there = if e.gone {
            e.sent && self.after(i, e.id).is_none()
        } else {
            !e.sent && e.there != 0
        };
        there && e.changed != e.there && !self.tied(e.id)
    }

    /// The entry deleted here in whose place `id`, a new one of the same content, is ([`Store::renew`]): while the phone
    /// has it, it would have both. `i`: the store's number.
    pub(crate) fn before(&self, i: usize, id: u32) -> Option<u32> {
        self.twin(i, id, true)
    }

    /// The new entry in the place of `id`, one deleted here.
    fn after(&self, i: usize, id: u32) -> Option<u32> {
        self.twin(i, id, false).filter(|id| !self.tied(*id))
    }

    /// The entry of the same content as `id` that is deleted here (`gone`), or isn't.
    fn twin(&self, i: usize, id: u32, gone: bool) -> Option<u32> {
        let one = self.entries.iter().find(|e| e.id == id)?;
        let mut all = self.entries.iter().filter(|e| e.gone == gone && e.id != id);
        all.find(|e| alike(i, &e.data, &one.data) == Alike::Same).map(|e| e.id)
    }

    /// The phone has lost its record: the numbers it gave its entries are void. Those that were there still are; it hears
    /// of no change to one before it has given it a number again.
    ///
    /// It numbers them anew from 1 in their old order \[C:run\], and may have deleted some unheard: none has a higher
    /// number than its place in that order. One that synchronises over a cable for the first time says the same of
    /// itself, and has its old numbers still \[C:run: the 6230\]; so does every phone the first time of all.
    pub(crate) fn forget(&mut self) {
        if self.map.is_empty() {
            return;
        }
        self.short = true;
        let map = core::mem::take(&mut self.map);
        for e in self.entries.iter_mut().filter(|e| map.iter().any(|m| m.1 == e.id)) {
            e.there = e.there.max(1);
            // deleted here, it may turn up in the phone's list
            e.sent |= e.gone;
        }
        let mut all: Vec<(u32, u32)> = map.iter().filter_map(|m| Some((m.0.parse().ok()?, m.1))).collect();
        all.sort_unstable();
        // the place is known where all of them have a number
        let first = self.old.is_empty();
        let old = (1..).zip(all).map(|(n, (was, id))| Old {
            id,
            was,
            most: if first { n } else { was },
        });
        self.old.extend(old);
    }

    /// Which entry the phone calls `phone` since it lost its record, where `data` is no entry's content: the only one
    /// that may have this number now and has the same name, or else a number in common.
    fn renumbered(&self, i: usize, phone: &str, data: &[u8]) -> Option<u32> {
        let now: u32 = phone.parse().ok()?;
        let may = self.old.iter().filter(|o| o.most >= now || o.was == now);
        let kin: Vec<&Entry> = may
            .filter_map(|o| self.entries.iter().find(|e| e.id == o.id))
            .filter(|e| alike(i, &e.data, data) == Alike::Kin)
            .collect();
        let only = |all: &[&Entry]| match all {
            [one] => Some(one.id),
            _ => None,
        };
        let named: Vec<&Entry> = kin.iter().copied().filter(|e| called(i, &e.data, data)).collect();
        only(if named.is_empty() { &kin } else { &named })
    }

    /// The phone's change of an entry that a new one is to take the place of is one of the new one: it takes over what the
    /// phone calls the old one.
    fn taken_over(&mut self, i: usize, phone: &str, data: &[u8], gives: Gives) {
        let Some(old) = self.known(phone) else {
            return;
        };
        if !self.entries.iter().any(|e| e.id == old && e.gone) {
            return;
        }
        let Some(new) = self.after(i, old) else {
            return;
        };
        let is = self.entries.iter().any(|e| e.id == new && equal(&e.data, data));
        if gives == Gives::Changes || is {
            self.map.iter_mut().filter(|m| m.1 == old).for_each(|m| m.1 = new);
            self.entries.retain(|e| e.id != old);
        }
    }

    /// Whether the phone names the last synchronisation, or the one before it, as the service remembers them.
    pub(crate) fn met(&self, last: &str) -> bool {
        !last.is_empty() && (self.anchor == last || self.before == last)
    }

    /// Whether an entry may be at the phone though it hasn't said so.
    pub(crate) fn unsure(&self) -> bool {
        self.entries.iter().any(|e| e.sent)
    }

    pub(crate) fn put(&mut self, kind: &str, data: &[u8]) -> u32 {
        let changed = self.change();
        self.ids = self.ids.saturating_add(1);
        self.entries.push(Entry {
            id: self.ids,
            changed,
            kind: String::from(kind),
            data: data.to_vec(),
            ..Entry::default()
        });
        self.ids
    }

    /// The phone has deleted what it calls `phone`; whether an entry is gone by it: not one it has a second time.
    pub(crate) fn dropped(&mut self, phone: &str) -> bool {
        let Some(id) = self.known(phone) else {
            return false;
        };
        self.map.retain(|m| m.0 != phone);
        if self.tied(id) {
            return false;
        }
        let was = self.entry(id).is_some_and(|e| !e.gone);
        self.entries.retain(|e| e.id != id);
        self.change();
        was
    }

    /// The phone has the entry `id` as it is here, or no longer where it was deleted here.
    pub(crate) fn confirmed(&mut self, id: u32) {
        match self.entry(id) {
            Some(e) if e.gone => {
                self.entries.retain(|e| e.id != id);
                self.map.retain(|m| m.1 != id);
            }
            Some(e) => (e.there, e.sent) = (e.changed, false),
            None => {}
        }
    }

    /// The entry that is the same as `data`, one the phone isn't known to have, or a to-do of those that is due on that
    /// day; else the one it has already, where neither has anything besides. `i`: the store's number.
    fn same(&self, i: usize, data: &[u8]) -> Option<u32> {
        let may = || self.entries.iter().filter(|e| !e.gone || e.sent);
        let all = || may().filter(|e| alike(i, &e.data, data) == Alike::Same);
        all()
            .find(|e| !self.tied(e.id))
            .or_else(|| may().find(|e| !self.tied(e.id) && same_day(i, &e.data, data)))
            .or_else(|| all().find(|e| equal(&e.data, data)))
            .map(|e| e.id)
    }

    /// Takes the entry `data`, of the type `kind`, that the phone calls `phone`: which one it is here, and what that did
    /// here (0: added, 1: changed). It is the one the phone called so before, or else one of the same content. `i`: the
    /// store's number.
    pub(crate) fn take(
        &mut self,
        i: usize,
        phone: &str,
        kind: &str,
        data: Vec<u8>,
        gives: Gives,
    ) -> (u32, Option<usize>) {
        if self.known(phone).is_none()
            && self.same(i, &data).is_none()
            && let Some(id) = self.renumbered(i, phone, &data)
        {
            self.tie(phone, id);
            self.entry(id).into_iter().for_each(|e| e.sent = false);
        }
        self.taken_over(i, phone, &data, gives);
        let old = self.known(phone).and_then(|id| self.entry(id).map(|e| e.clone()));
        let changes = gives == Gives::Changes;
        let mut to = None;
        if let Some(e) = old {
            let owed = e.changed != e.there && !e.sent;
            // changed here since the phone had it: in a comparison that stands
            let stands = !changes && owed && e.there != 0;
            match alike(i, &e.data, &data) {
                // deleted here: another one is in its place, or the phone has changed it since and it stays
                Alike::No if e.gone => self.confirmed(e.id),
                Alike::Kin if e.gone && changes => to = Some(e.id),
                _ if e.gone => return (e.id, None),
                Alike::Same if !stands || equal(&e.data, &data) => {
                    // a date comes back in the phone's own words after a session broken off, though nobody changed it
                    let other = changes && i == 0 && e.data != data;
                    self.agree(e.id, kind, data, owed);
                    return (e.id, other.then_some(1));
                }
                Alike::Same | Alike::Kin if stands => return (e.id, None),
                Alike::Same | Alike::Kin => to = Some(e.id),
                // the phone's ids are another set's
                Alike::No if gives == (Gives::All { same: false }) => {}
                Alike::No => to = Some(e.id),
            }
            // one of two at the phone that were the same
            to = to.filter(|id| self.names(*id).count() < 2);
        }
        if let Some(id) = to {
            let changed = self.change();
            if let Some(e) = self.entry(id) {
                e.data = said(&e.data, &data).unwrap_or(data);
                (e.changed, e.there, e.gone) = (changed, changed, false);
                e.kind = String::from(kind);
            }
            return (id, Some(1));
        }
        if let Some(id) = self.same(i, &data) {
            let second = self.tied(id);
            self.tie(phone, id);
            let as_there = |e: &Entry| e.there != 0 && e.there == e.changed;
            let e = self.entry(id).map(|e| {
                let day = alike(i, &e.data, &data) != Alike::Same;
                (e.gone, core::mem::take(&mut e.sent) || as_there(e), day)
            });
            match e.filter(|_| !second) {
                // the hour stays here: another to-do of that day isn't this one
                Some((false, _, true)) => self.confirmed(id),
                Some((false, had, false)) => self.agree(id, kind, data, !had),
                _ => {}
            }
            return (id, None);
        }
        let id = self.put(kind, &data);
        self.tie(phone, id);
        self.confirmed(id);
        (id, Some(0))
    }

    /// The phone's `data` is the entry `id`. `join`: what the phone's lacks goes to it, for an entry it had not from
    /// here, or that has changed here since.
    fn agree(&mut self, id: u32, kind: &str, data: Vec<u8>, join: bool) {
        let count = self.count.saturating_add(1);
        let Some(e) = self.entry(id) else {
            return;
        };
        let data = said(&e.data, &data).unwrap_or(data);
        let both = (join && e.kind == kind).then(|| joined(&e.data, &data)).flatten();
        if let Some(both) = both {
            (e.data, e.changed) = (both, count);
            self.count = count;
        } else {
            (e.data, e.there, e.sent) = (data, e.changed, false);
        }
    }

    /// The phone has nothing it calls `phone`. Changed here since, the entry goes to it as a new one.
    pub(crate) fn nameless(&mut self, phone: &str) {
        let Some(id) = self.known(phone) else {
            return;
        };
        self.map.retain(|m| m.0 != phone);
        if !self.tied(id)
            && let Some(e) = self.entry(id)
        {
            e.there = 0;
        }
    }

    /// The phone has sent what it has, for a comparison: the entries `had`, `known` of them by the ids it had for them.
    /// `met`: both remember the same last time. `all`: whether these are all it has, by its own count; `None`: it is no
    /// phone that counts them.
    pub(crate) fn compared(&mut self, had: &[u32], known: usize, met: bool, all: Option<bool>) {
        let (whole, short) = match all {
            Some(all) => (all, self.short || !met),
            None => {
                // it has named all that is known here, or more than it does when it is short
                let few = had.len() == NAMED || !self.old.is_empty();
                (had.len() > NAMED, self.short && few)
            }
        };
        self.short = short && !whole;
        if met && whole {
            // a new entry that isn't in the list never came
            for e in self.entries.iter_mut().filter(|e| !had.contains(&e.id)) {
                e.sent = false;
            }
        }
        if !met && known == 0 && (had.is_empty() || !self.short) {
            // none is there as the phone called it: whether it has them is anybody's guess
            let was = |s: &Store, id: u32| s.tied(id) || (had.is_empty() && s.old.iter().any(|o| o.id == id));
            let missing = |e: &&Entry| e.there != 0 && !had.contains(&e.id) && was(self, e.id);
            let missing: Vec<u32> = self.entries.iter().filter(missing).map(|e| e.id).collect();
            self.map.retain(|m| !missing.contains(&m.1));
            for e in self.entries.iter_mut().filter(|e| missing.contains(&e.id)) {
                (e.there, e.sent) = (0, true);
            }
        }
    }

    /// How many entries the phone calls by numbers that are good now, of `had`, or of all.
    pub(crate) fn named(&self, had: Option<&[u32]>) -> usize {
        let of = |m: &&(String, u32)| had.is_none_or(|had| had.contains(&m.1));
        self.map.iter().filter(of).count()
    }

    /// Whether the phone has entries the service doesn't know of (`more`), by its count, or for want of one. Where that
    /// has always been so, one that is new here may be among them: it stays until a person asks for it.
    pub(crate) fn strangers(&mut self, more: bool) {
        self.seen |= !more;
        if !self.seen {
            let new = self.entries.iter_mut().filter(|e| e.there == 0 && !e.gone);
            new.for_each(|e| e.sent = true);
        }
    }

    /// The phone begins with nothing and gets every entry.
    pub(crate) fn afresh(&mut self) {
        (self.map, self.old) = Default::default();
        self.entries.retain(|e| !e.gone);
        self.again();
        self.entries.iter_mut().for_each(|e| e.there = 0);
    }

    /// The entries that may be at the phone already go to it with the next synchronisation.
    pub(crate) fn again(&mut self) {
        self.seen = true;
        self.entries.iter_mut().for_each(|e| e.sent = false);
    }

    /// The entry `id`, which the phone has and can't change, becomes a new one: the phone hears of a deletion and, once
    /// it has done that, of an addition.
    pub(crate) fn renew(&mut self, id: u32) {
        if !self.tied(id) || self.entries.len() >= crate::service::ITEMS_MAX {
            return;
        }
        let changed = self.change();
        let Some(e) = self.entry(id).filter(|e| !e.gone) else {
            return;
        };
        (e.gone, e.changed) = (true, changed);
        let (kind, data) = (e.kind.clone(), e.data.clone());
        self.put(&kind, &data);
    }

    /// A synchronisation came to its end, the phone's anchor of it `next`.
    pub(crate) fn over(&mut self, next: &str) {
        self.before = core::mem::replace(&mut self.anchor, String::from(next));
        let there: Vec<u32> = self.map.iter().map(|m| m.1).collect();
        self.entries.retain(|e| !e.gone || e.sent || there.contains(&e.id));
        let kept = &self.entries;
        self.old.retain(|o| kept.iter().any(|e| e.id == o.id));
    }
}
