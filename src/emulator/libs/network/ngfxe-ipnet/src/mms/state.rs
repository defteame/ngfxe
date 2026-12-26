// SPDX-License-Identifier: MPL-2.0

//! The section `net.mms`: the operator's MMSC ([`Mmsc`]). Each text, buffer and list is saved as a length and its
//! items; a load checks each length against its bound before reading the items. The clock and the notes are not state.

use alloc::string::String;

use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_list};
use ngfxe_emu_state::{Skip, Visit, Visitor};

use super::{
    INBOX_MAX, MESSAGE_MAX, Message, Mmsc, PARTS_MAX, PUSH_MAX, PUSH_PDU_MAX, Part, Push, SENT_MAX, TEXT_MAX, TO_MAX,
    Waiting,
};

/// The section's leaf (`net.mms` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.mms", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// A text as its UTF-8 octets; invalid UTF-8 loads lossily.
fn text(v: &mut dyn Visitor, s: &mut String, what: &str, field: &'static str) {
    let mut b = core::mem::take(s).into_bytes();
    visit_bytes(v, &mut b, TEXT_MAX, field, Bound::Of(what));
    *s = String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
}

fn part(p: &mut Part, v: &mut dyn Visitor) {
    text(v, &mut p.content_type, "a part's content type", "p.content_type");
    text(v, &mut p.name, "a part's name", "p.name");
    text(v, &mut p.content_id, "a part's id", "p.content_id");
    visit_bytes(v, &mut p.data, MESSAGE_MAX, "p.data", Bound::Of("a part's octets"));
}

fn message(m: &mut Message, v: &mut dyn Visitor) {
    v.field("m.id");
    v.u32(&mut m.id);
    text(v, &mut m.from, "a sender", "m.from");
    let each = |t: &mut String, v: &mut dyn Visitor| text(v, t, "a recipient", "m.to");
    if !visit_list(
        v,
        &mut m.to,
        TO_MAX,
        "m.to_n",
        Bound::Of("recipients"),
        String::new,
        each,
    ) {
        return;
    }
    text(v, &mut m.subject, "a subject", "m.subject");
    v.field("m.date");
    v.u64(&mut m.date);
    visit_list(
        v,
        &mut m.parts,
        PARTS_MAX,
        "m.parts_n",
        Bound::Of("parts"),
        Part::default,
        part,
    );
}

impl Visit for Mmsc {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("echo");
        v.bool(&mut self.echo);
        v.field("next_id");
        v.u32(&mut self.next_id);
        let each = |w: &mut Waiting, v: &mut dyn Visitor| {
            message(&mut w.msg, v);
            v.field("w.fetched");
            v.u32(&mut w.fetched);
        };
        let words = Bound::Of("messages for the phone");
        if !visit_list(v, &mut self.inbox, INBOX_MAX, "inbox_n", words, Waiting::default, each) {
            return;
        }
        let words = Bound::Of("messages the phone sent");
        if !visit_list(v, &mut self.sent, SENT_MAX, "sent_n", words, Message::default, message) {
            return;
        }
        let each = |p: &mut Push, v: &mut dyn Visitor| {
            v.field("push.due");
            v.u64(&mut p.due);
            visit_bytes(v, &mut p.pdu, PUSH_PDU_MAX, "push", Bound::Of("a notification"));
        };
        if !visit_list(
            v,
            &mut self.pushes,
            PUSH_MAX,
            "pushes_n",
            Bound::Of("notifications"),
            Push::default,
            each,
        ) {
            return;
        }
        for (name, x) in [
            ("n_in", &mut self.n_in),
            ("n_sent", &mut self.n_sent),
            ("n_fetched", &mut self.n_fetched),
            ("n_retrieved", &mut self.n_retrieved),
            ("n_rejected", &mut self.n_rejected),
        ] {
            v.field(name);
            v.u32(x);
        }
        v.skip(Skip::Wiring); // clock
        v.skip(Skip::Wiring); // clock_given
        v.skip(Skip::Transient); // refused
        v.skip(Skip::Transient); // notes
    }
}
