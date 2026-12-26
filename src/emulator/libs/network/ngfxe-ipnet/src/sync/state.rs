// SPDX-License-Identifier: MPL-2.0

//! The section `net.sync`: the operator's Sync service ([`Sync`]): its stores and the session with the phone. Each
//! text, buffer and list is saved as a length and its items; a load checks each length against its bound before reading
//! the items. The notes and the host's news are not
//! state.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_list};
use ngfxe_emu_state::{Skip, Visit, Visitor};
use ngfxe_syncml::message::WORD_MAX;
use ngfxe_syncml::{Entry, ITEMS_MAX, OCTETS_MAX, Old, STORES, Session, Stage, Store, Syncing, Waited};

use super::{News, Sync, Wait};

/// The section's leaf (`net.sync`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.sync", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// A text as its UTF-8 octets; invalid UTF-8 loads lossily.
fn text(v: &mut dyn Visitor, s: &mut String, what: &str, field: &'static str) {
    let mut b = core::mem::take(s).into_bytes();
    visit_bytes(v, &mut b, WORD_MAX, field, Bound::Of(what));
    *s = String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
}

fn number(v: &mut dyn Visitor, x: &mut u32, field: &'static str) {
    v.field(field);
    v.u32(x);
}

/// A list of entries' numbers.
fn numbers(
    v: &mut dyn Visitor,
    list: &mut alloc::vec::Vec<u32>,
    count: &'static str,
    item: &'static str,
    what: &str,
) -> bool {
    let each = |x: &mut u32, v: &mut dyn Visitor| number(v, x, item);
    visit_list(v, list, ITEMS_MAX, count, Bound::Of(what), || 0, each)
}

fn entry(e: &mut Entry, v: &mut dyn Visitor) {
    number(v, &mut e.id, "e.id");
    v.field("e.changed");
    v.u64(&mut e.changed);
    v.field("e.there");
    v.u64(&mut e.there);
    v.field("e.sent");
    v.bool(&mut e.sent);
    v.field("e.gone");
    v.bool(&mut e.gone);
    text(v, &mut e.kind, "an entry's type", "e.kind");
    visit_bytes(v, &mut e.data, OCTETS_MAX, "e.data", Bound::Octets("an entry"));
}

fn store(s: &mut Store, v: &mut dyn Visitor) {
    let words = Bound::Of("a store's entries");
    if !visit_list(
        v,
        &mut s.entries,
        ITEMS_MAX,
        "s.entries_n",
        words,
        Entry::default,
        entry,
    ) {
        return;
    }
    v.field("s.count");
    v.u64(&mut s.count);
    number(v, &mut s.ids, "s.ids");
    text(v, &mut s.anchor, "an anchor", "s.anchor");
    text(v, &mut s.before, "an anchor", "s.before");
    let each = |m: &mut (String, u32), v: &mut dyn Visitor| {
        text(v, &mut m.0, "a phone's id", "m.phone");
        number(v, &mut m.1, "m.id");
    };
    let words = Bound::Of("a store's ids");
    if !visit_list(
        v,
        &mut s.map,
        ITEMS_MAX,
        "s.map_n",
        words,
        <(String, u32)>::default,
        each,
    ) {
        return;
    }
    if !visit_list(
        v,
        &mut s.old,
        ITEMS_MAX,
        "s.old_n",
        Bound::Of("a store's old entries"),
        Old::default,
        |o, v| {
            number(v, &mut o.id, "o.id");
            number(v, &mut o.was, "o.was");
            number(v, &mut o.most, "o.most");
        },
    ) {
        return;
    }
    v.field("s.short");
    v.bool(&mut s.short);
    v.field("s.seen");
    v.bool(&mut s.seen);
}

fn syncing(s: &mut Syncing, v: &mut dyn Visitor) {
    number(v, &mut s.store, "y.store");
    number(v, &mut s.how, "y.how");
    text(v, &mut s.theirs, "a store's name", "y.theirs");
    text(v, &mut s.next, "an anchor", "y.next");
    v.field("y.met");
    v.bool(&mut s.met);
    number(v, &mut s.known, "y.known");
    let (mut says, mut free) = (s.free.is_some(), s.free.unwrap_or(0));
    v.field("y.free_said");
    v.bool(&mut says);
    number(v, &mut free, "y.free");
    s.free = says.then_some(free);
    number(v, &mut s.again, "y.again");
    if !(numbers(v, &mut s.had, "y.had_n", "y.had", "the entries the phone sent")
        && numbers(v, &mut s.left, "y.left_n", "y.left", "the entries to send")
        && numbers(v, &mut s.refused, "y.refused_n", "y.refused", "the entries refused"))
    {
        return;
    }
    for n in &mut s.counts {
        number(v, n, "y.count");
    }
}

fn waited(w: &mut Waited, v: &mut dyn Visitor) {
    number(v, &mut w.message, "w.message");
    number(v, &mut w.command, "w.command");
    number(v, &mut w.store, "w.store");
    number(v, &mut w.entry, "w.entry");
    text(v, &mut w.phone, "a phone's id", "w.phone");
}

fn session(s: &mut Session, v: &mut dyn Visitor) {
    text(v, &mut s.id, "a session's id", "n.id");
    text(v, &mut s.phone, "a phone's id", "n.phone");
    number(v, &mut s.messages, "n.messages");
    let mut stage = s.stage as u8;
    v.field("n.stage");
    v.u8(&mut stage);
    if v.ok() && v.loading() {
        match Stage::from_u8(stage) {
            Some(x) => s.stage = x,
            None => {
                let why = format!("section {}: a session's stage {stage}", v.section());
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
        }
    }
    number(v, &mut s.largest, "n.largest");
    let words = Bound::Of("the stores synchronised");
    if !visit_list(v, &mut s.stores, STORES, "n.stores_n", words, Syncing::default, syncing) {
        return;
    }
    let words = Bound::Of("the commands waited for");
    if !visit_list(
        v,
        &mut s.waited,
        STORES * ITEMS_MAX,
        "n.waited_n",
        words,
        Waited::default,
        waited,
    ) {
        return;
    }
    let mut comes = s.part.is_some();
    v.field("n.part");
    v.bool(&mut comes);
    let (mut to, mut phone, mut begun) = s.part.take().unwrap_or_default();
    number(v, &mut to, "n.part_store");
    text(v, &mut phone, "a phone's id", "n.part_id");
    visit_bytes(
        v,
        &mut begun,
        OCTETS_MAX,
        "n.part_data",
        Bound::Octets("an entry coming"),
    );
    s.part = comes.then_some((to, phone, begun));
}

impl Visit for Sync {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for s in &mut self.service.stores {
            store(s, v);
            if !v.ok() {
                return;
            }
        }
        session(&mut self.service.session, v);
        if !v.ok() {
            return;
        }
        number(v, &mut self.n_answered, "n_answered");
        number(v, &mut self.n_refused, "n_refused");
        let mut heard = self.heard.is_some();
        v.field("heard");
        v.bool(&mut heard);
        let mut at = self.heard.unwrap_or(0);
        v.field("heard_at");
        v.u64(&mut at);
        self.heard = heard.then_some(at);
        let mut wait = self.wait as u8;
        v.field("wait");
        v.u8(&mut wait);
        if v.ok() && v.loading() {
            self.wait = match wait {
                0 => Wait::Yes,
                1 => Wait::Silent,
                2 => Wait::Left,
                _ => {
                    let why = format!("section {}: a wait for the phone {wait}", v.section());
                    v.fail(ResultCode::ErrFormat, why);
                    return;
                }
            };
        }
        v.skip(Skip::Transient); // told, notes, news
        if v.ok()
            && v.loading()
            && (self.service.session.messages > 0 || self.service.stores.iter().any(|s| s.count > 0))
        {
            // the host hears what the phone it goes on with has
            self.news = News::Entries;
        }
    }
}
