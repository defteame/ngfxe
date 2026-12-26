// SPDX-License-Identifier: MPL-2.0

//! The section `net.mail`: the operator's mail service ([`Service`]). Each text, buffer and list is saved as a length
//! and its items; a load checks each length against its bound before reading the items. The clock, what the host was
//! told, the notes and the trace lines are not state.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_list};
use ngfxe_emu_state::{Skip, Visit, Visitor};

use super::{
    BOX_MAX, Held, INPUT_MAX, MESSAGE_MAX, OUT_MAX, Proto, SENT_MAX, Sent, Service, Session, Step, TEXT_MAX, TO_MAX,
};

/// The section's leaf (`net.mail`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.mail", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// A text as its UTF-8 octets; invalid UTF-8 loads lossily.
fn text(v: &mut dyn Visitor, s: &mut String, what: &str, field: &'static str) {
    let mut b = core::mem::take(s).into_bytes();
    visit_bytes(v, &mut b, TEXT_MAX, field, Bound::Of(what));
    *s = String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
}

/// An enum of one octet, by its number; a number that is none refuses the load.
fn number<T: Copy>(v: &mut dyn Visitor, x: &mut T, now: u8, of: fn(u8) -> Option<T>, field: &'static str) {
    let mut n = now;
    v.field(field);
    v.u8(&mut n);
    if v.ok() && v.loading() {
        match of(n) {
            Some(t) => *x = t,
            None => {
                let why = format!("section {}: {field} {n}", v.section());
                v.fail(ResultCode::ErrFormat, why);
            }
        }
    }
}

fn held(h: &mut Held, v: &mut dyn Visitor) {
    v.field("h.uid");
    v.u32(&mut h.uid);
    v.field("h.flags");
    v.u8(&mut h.flags);
    v.field("h.date");
    v.u64(&mut h.date);
    visit_bytes(v, &mut h.raw, MESSAGE_MAX, "h.raw", Bound::Octets("a message"));
}

fn sent(m: &mut Sent, v: &mut dyn Visitor) {
    v.field("m.id");
    v.u32(&mut m.id);
    text(v, &mut m.from, "a sender", "m.from");
    let each = |t: &mut String, v: &mut dyn Visitor| text(v, t, "a recipient", "m.to");
    let words = Bound::Of("recipients");
    if !visit_list(v, &mut m.to, TO_MAX, "m.to_n", words, String::new, each) {
        return;
    }
    v.field("m.date");
    v.u64(&mut m.date);
    visit_bytes(v, &mut m.raw, MESSAGE_MAX, "m.raw", Bound::Octets("a message sent"));
}

fn session(s: &mut Session, v: &mut dyn Visitor) {
    let (proto, step) = (s.proto as u8, s.step as u8);
    number(v, &mut s.proto, proto, Proto::from_u8, "s.proto");
    number(v, &mut s.step, step, Step::from_u8, "s.step");
    visit_bytes(
        v,
        &mut s.input,
        INPUT_MAX,
        "s.input",
        Bound::Octets("a session's input"),
    );
    visit_bytes(v, &mut s.out, OUT_MAX, "s.out", Bound::Octets("a session's answers"));
    v.field("s.closing");
    v.bool(&mut s.closing);
    v.field("s.asked");
    v.u32(&mut s.asked);
    let mut named = s.from.is_some();
    v.field("s.named");
    v.bool(&mut named);
    let mut from = s.from.take().unwrap_or_default();
    text(v, &mut from, "a sender", "s.from");
    s.from = named.then_some(from);
    let each = |t: &mut String, v: &mut dyn Visitor| text(v, t, "a recipient", "s.to");
    let words = Bound::Of("recipients");
    if !visit_list(v, &mut s.to, TO_MAX, "s.to_n", words, String::new, each) {
        return;
    }
    visit_bytes(
        v,
        &mut s.data,
        super::DATA_MAX,
        "s.data",
        Bound::Octets("a message coming"),
    );
    for (list, count, item) in [(&mut s.view, "s.view_n", "s.view"), (&mut s.gone, "s.gone_n", "s.gone")] {
        let each = |x: &mut u32, v: &mut dyn Visitor| {
            v.field(item);
            v.u32(x);
        };
        if !visit_list(v, list, BOX_MAX, count, Bound::Of("a session's messages"), || 0, each) {
            return;
        }
    }
    v.field("s.selected");
    v.bool(&mut s.selected);
    v.field("s.read_only");
    v.bool(&mut s.read_only);
}

impl Visit for Service {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("next_uid");
        v.u32(&mut self.next_uid);
        v.field("next_id");
        v.u32(&mut self.next_id);
        let words = Bound::Of("messages for the phone");
        if !visit_list(v, &mut self.inbox, BOX_MAX, "inbox_n", words, Held::default, held) {
            return;
        }
        let words = Bound::Of("messages the phone sent");
        if !visit_list(v, &mut self.sent, SENT_MAX, "sent_n", words, Sent::default, sent) {
            return;
        }
        for s in &mut self.sessions {
            session(s, v);
            if !v.ok() {
                return;
            }
        }
        for (name, x) in [
            ("n_in", &mut self.n_in),
            ("n_sent", &mut self.n_sent),
            ("n_fetched", &mut self.n_fetched),
            ("n_deleted", &mut self.n_deleted),
            ("n_sessions", &mut self.n_sessions),
        ] {
            v.field(name);
            v.u32(x);
        }
        v.skip(Skip::Wiring); // clock
        v.skip(Skip::Transient); // told, notes
        v.skip(Skip::Transient); // lines
        if v.loading() {
            // the host is told all of the loaded mailbox
            self.told = None;
        }
    }
}
