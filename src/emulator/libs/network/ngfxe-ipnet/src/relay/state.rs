// SPDX-License-Identifier: MPL-2.0

//! The section `net.relay`: every field of [`Relay`] in order, each buffer and list as a bounded length and its items.

use alloc::vec::Vec;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_list};
use ngfxe_emu_state::{Skip, Visit, Visitor};

use super::{
    ASKS_MAX, Ask, CHUNK_MAX, DATAGRAM_MAX, DOWN_MAX, Kind, LINKS_MAX, Link, NAMES_MAX, Relay, SYN_MAX, State,
    TURN_MAX, WAITING_MAX,
};
use crate::dns::{Kept, NAME_MAX};

/// The section's leaf (`net.relay` on the UPP node), registered only with `--net relay=on`.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.relay", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

fn addr(v: &mut dyn Visitor, a: &mut [u8; 4], field: &'static str) {
    v.field(field);
    v.bytes(a);
}

fn link(l: &mut Link, v: &mut dyn Visitor) {
    v.field("l.id");
    v.u32(&mut l.id);
    // 0 TCP and 1 UDP; 2, a tunnel, came later in the same octet
    let mut k = l.kind as u8;
    v.field("l.udp");
    v.u8(&mut k);
    if v.loading() && v.ok() {
        l.kind = match k {
            0 => Kind::Tcp,
            1 => Kind::Udp,
            2 => Kind::Tunnel,
            _ => {
                let why = alloc::format!("section {}: a link of kind {k}", v.section());
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
        };
    }
    // the state, and in the octet's upper half, which was 0, the turns
    let mut s = l.state as u8 | l.turn << 4;
    v.field("l.state");
    v.u8(&mut s);
    if v.loading() {
        l.state = match s & 15 {
            1 => State::Open,
            2 => State::Waiting,
            _ => State::Opening,
        };
        l.turn = (s >> 4).min(TURN_MAX);
    }
    addr(v, &mut l.phone, "l.phone");
    v.field("l.phone_port");
    v.u16(&mut l.phone_port);
    addr(v, &mut l.addr, "l.addr");
    v.field("l.port");
    v.u16(&mut l.port);
    v.field("l.conn");
    v.u8(&mut l.conn);
    visit_bytes(v, &mut l.syn, SYN_MAX, "l.syn", Bound::Of("a kept SYN"));
    for (f, x) in [
        ("l.since", &mut l.since),
        ("l.last", &mut l.last),
        ("l.up", &mut l.up),
        ("l.down", &mut l.down),
    ] {
        v.field(f);
        v.u64(x);
    }
    visit_bytes(
        v,
        &mut l.down_q,
        DOWN_MAX,
        "l.down_q",
        Bound::Of("the far end's waiting octets"),
    );
    v.field("l.phone_closed");
    v.bool(&mut l.phone_closed);
    v.field("l.far_closed");
    v.bool(&mut l.far_closed);
}

fn ask(a: &mut Ask, v: &mut dyn Visitor) {
    let mut tag: u8 = match a {
        Ask::Open { .. } => 0,
        Ask::Send { .. } => 1,
        Ask::Close { .. } => 2,
        Ask::Datagram { .. } => 3,
    };
    v.field("a.kind");
    v.u8(&mut tag);
    if v.loading() {
        *a = match tag {
            0 => Ask::Open {
                id: 0,
                addr: [0; 4],
                port: 0,
            },
            1 => Ask::Send {
                id: 0,
                data: Vec::new(),
            },
            2 => Ask::Close { id: 0 },
            3 => Ask::Datagram {
                id: 0,
                addr: [0; 4],
                port: 0,
                data: Vec::new(),
            },
            k => {
                let why = alloc::format!("section {}: an ask of kind {k}", v.section());
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
        };
    }
    match a {
        Ask::Open { id, addr: x, port } => {
            v.field("a.id");
            v.u32(id);
            addr(v, x, "a.addr");
            v.field("a.port");
            v.u16(port);
        }
        Ask::Send { id, data } => {
            v.field("a.id");
            v.u32(id);
            visit_bytes(v, data, CHUNK_MAX, "a.data", Bound::Of("an ask's octets"));
        }
        Ask::Close { id } => {
            v.field("a.id");
            v.u32(id);
        }
        Ask::Datagram {
            id,
            addr: x,
            port,
            data,
        } => {
            v.field("a.id");
            v.u32(id);
            addr(v, x, "a.addr");
            v.field("a.port");
            v.u16(port);
            visit_bytes(v, data, DATAGRAM_MAX, "a.data", Bound::Of("a datagram"));
        }
    }
}

impl Visit for Relay {
    fn visit(&mut self, v: &mut dyn Visitor) {
        if !visit_list(
            v,
            &mut self.links,
            LINKS_MAX + WAITING_MAX,
            "links_n",
            Bound::Of("links"),
            Link::default,
            link,
        ) {
            return;
        }
        let fill = || Ask::Close { id: 0 };
        if !visit_list(v, &mut self.asks, ASKS_MAX, "asks_n", Bound::Of("asks"), fill, ask) {
            return;
        }
        v.field("next_id");
        v.u32(&mut self.next_id);
        let each = |nm: &mut Kept<Option<[u8; 4]>>, v: &mut dyn Visitor| {
            visit_bytes(v, &mut nm.name, NAME_MAX, "n.name", Bound::Of("a name"));
            let mut has = nm.value.is_some();
            v.field("n.found");
            v.bool(&mut has);
            let mut a = nm.value.unwrap_or([0; 4]);
            addr(v, &mut a, "n.addr");
            if v.loading() {
                nm.value = has.then_some(a);
            }
            v.field("n.until");
            v.u64(&mut nm.until);
        };
        if !visit_list(
            v,
            &mut self.names,
            NAMES_MAX,
            "names_n",
            Bound::Of("names"),
            Kept::default,
            each,
        ) {
            return;
        }
        for (name, x) in [
            ("n_links", &mut self.n_links),
            ("n_open", &mut self.n_open),
            ("n_refused", &mut self.n_refused),
            ("n_failed", &mut self.n_failed),
            ("n_limits", &mut self.n_limits),
        ] {
            v.field(name);
            v.u32(x);
        }
        v.field("n_up");
        v.u64(&mut self.n_up);
        v.field("n_down");
        v.u64(&mut self.n_down);
        v.skip(Skip::Wiring); // the links' far ends are the host's and are not saved
    }
}
