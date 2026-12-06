// SPDX-License-Identifier: MPL-2.0

//! The section `net.poc`: the push-to-talk service ([`Service`]), registered only with `--net poc=on`. Every field in
//! order; each text, packet and list as a length and its items, the length checked against its bound on load before
//! anything is read. Version 1 (without the two-phone link) is refused by its number.

use alloc::vec::Vec;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_len, visit_list};
use ngfxe_emu_state::{Visit, Visitor};

use super::link::FRAME_MAX;
use super::{
    BURST_MAX, FAR_MAX, LINK_OUT_MAX, Member, PACKET_MAX, PLAYS_MAX, Peer, Phone, Play, SESSIONS, Service, Session,
    TEXT_MAX,
};

/// The section's leaf (`net.poc` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.poc", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 2;

fn peer(p: &mut Peer, v: &mut dyn Visitor, field: &'static str) {
    let mut x = *p as u8;
    v.field(field);
    v.u8(&mut x);
    if v.ok() && v.loading() {
        *p = match x {
            0 => Peer::Group,
            1 => Peer::Echo,
            2 => Peer::Talker,
            3 => Peer::Far,
            _ => {
                let why = alloc::format!("section {}: a session's peer {x}", v.section());
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
        };
    }
}

/// An optional item's presence flag, visited before the item; `None` once the visitor has failed.
fn there(v: &mut dyn Visitor, is: bool, field: &'static str) -> Option<bool> {
    let mut b = is;
    v.field(field);
    v.bool(&mut b);
    v.ok().then_some(b)
}

fn phone(p: &mut Phone, v: &mut dyn Visitor) {
    v.field("p.addr");
    v.bytes(&mut p.addr);
    v.field("p.sip_port");
    v.u16(&mut p.sip_port);
    v.field("p.media_port");
    v.u16(&mut p.media_port);
    visit_bytes(v, &mut p.user, TEXT_MAX, "p.user", Bound::Of("a user name"));
}

fn session(s: &mut Session, v: &mut dyn Visitor) {
    peer(&mut s.peer, v, "s.peer");
    visit_bytes(v, &mut s.uri, TEXT_MAX, "s.uri", Bound::Of("a session's address"));
    visit_bytes(v, &mut s.call_id, TEXT_MAX, "s.call_id", Bound::Of("a call's id"));
    visit_bytes(v, &mut s.remote_tag, TEXT_MAX, "s.remote_tag", Bound::Of("a tag"));
    visit_bytes(v, &mut s.local_tag, TEXT_MAX, "s.local_tag", Bound::Of("a tag"));
    v.field("s.media_port");
    v.u16(&mut s.media_port);
}

fn packets(v: &mut dyn Visitor, ps: &mut Vec<Vec<u8>>, max: usize, field: &'static str) {
    let each = |p: &mut Vec<u8>, v: &mut dyn Visitor| {
        visit_bytes(v, p, PACKET_MAX, "packet", Bound::Of("a voice packet"));
    };
    visit_list(v, ps, max, field, Bound::Of("packets"), Vec::new, each);
}

fn play(p: &mut Play, v: &mut dyn Visitor) {
    peer(&mut p.peer, v, "y.peer");
    v.field("y.session");
    v.u8(&mut p.session);
    packets(v, &mut p.payloads, BURST_MAX, "y.payloads_n");
    v.field("y.next");
    v.u16(&mut p.next);
    v.field("y.ends");
    v.u8(&mut p.ends);
    v.field("y.due");
    v.u64(&mut p.due);
    v.field("y.open");
    v.bool(&mut p.open);
    v.field("y.stall");
    v.u8(&mut p.stall);
}

fn member(m: &mut Member, v: &mut dyn Visitor) {
    visit_bytes(v, &mut m.group, TEXT_MAX, "m.group", Bound::Of("a group's address"));
    visit_bytes(v, &mut m.user, TEXT_MAX, "m.user", Bound::Of("a user name"));
}

impl Visit for Service {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let Some(is) = there(v, self.phone.is_some(), "phone") else {
            return;
        };
        if v.loading() {
            self.phone = is.then(Phone::default);
        }
        if let Some(p) = &mut self.phone {
            phone(p, v);
        }
        let Some(is) = there(v, self.sub.is_some(), "sub") else {
            return;
        };
        if v.loading() {
            self.sub = is.then(Session::default);
        }
        if let Some(s) = &mut self.sub {
            session(s, v);
        }
        v.field("notify_cseq");
        v.u32(&mut self.notify_cseq);
        if !visit_list(
            v,
            &mut self.sessions,
            SESSIONS,
            "sessions_n",
            Bound::Of("sessions"),
            Session::default,
            session,
        ) {
            return;
        }
        let Some(is) = there(v, self.current.is_some(), "current") else {
            return;
        };
        let mut c = self.current.unwrap_or(0);
        if is {
            v.field("current_i");
            v.u8(&mut c);
        }
        if v.loading() {
            self.current = is.then_some(c);
        }
        if let Some(c) = self.current
            && usize::from(c) >= self.sessions.len()
        {
            let why = alloc::format!(
                "section {}: the current session {c} of {}",
                v.section(),
                self.sessions.len()
            );
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        packets(v, &mut self.heard, BURST_MAX, "heard_n");
        let Some(n) = visit_len(v, self.plays.len(), PLAYS_MAX, "plays_n", Bound::Of("bursts waiting")) else {
            return;
        };
        if v.loading() {
            self.plays.clear();
            self.plays.resize(n, Play::default());
        }
        for p in &mut self.plays {
            play(p, v);
        }
        for (name, x) in [
            ("counter", &mut self.counter),
            ("n_sip", &mut self.n_sip),
            ("n_sip_bad", &mut self.n_sip_bad),
            ("n_bursts", &mut self.n_bursts),
            ("n_voice_in", &mut self.n_voice_in),
            ("n_voice_out", &mut self.n_voice_out),
            ("n_requests", &mut self.n_requests),
            ("n_heartbeats", &mut self.n_heartbeats),
        ] {
            v.field(name);
            v.u32(x);
        }
        if !v.ok() {
            return;
        }
        // the two-phone link
        let Some(is) = there(v, self.far_user.is_some(), "far_user") else {
            return;
        };
        if v.loading() {
            self.far_user = is.then(Vec::new);
        }
        if let Some(u) = &mut self.far_user {
            visit_bytes(v, u, TEXT_MAX, "far_user_v", Bound::Of("a user name"));
        }
        if !visit_list(
            v,
            &mut self.far,
            FAR_MAX,
            "far_n",
            Bound::Of("far users"),
            Member::default,
            member,
        ) {
            return;
        }
        let words = Bound::Of("link frames waiting");
        let Some(n) = visit_len(v, self.link_out.len(), LINK_OUT_MAX, "link_out_n", words) else {
            return;
        };
        if v.loading() {
            self.link_out.clear();
            self.link_out.resize(n, Vec::new());
        }
        for f in &mut self.link_out {
            visit_bytes(v, f, FRAME_MAX, "frame", Bound::Of("a link frame"));
            if !v.ok() {
                return;
            }
        }
        v.field("denied");
        v.bool(&mut self.denied);
        v.field("relaying");
        v.bool(&mut self.relaying);
        for (name, x) in [
            ("n_frames_in", &mut self.n_frames_in),
            ("n_frames_out", &mut self.n_frames_out),
            ("n_denied", &mut self.n_denied),
        ] {
            v.field(name);
            v.u32(x);
        }
    }
}
