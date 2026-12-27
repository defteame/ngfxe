// SPDX-License-Identifier: MPL-2.0

//! The section `net.ip`: the user plane ([`UserPlane`]), each count and enum checked against its bound on a load.

use alloc::format;
use alloc::vec::Vec;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::{Bound, visit_bytes, visit_len};
use ngfxe_emu_state::{Visit, Visitor};

use super::UserPlane;
use crate::gprs::dlassign::DlAssign;
use crate::gprs::sm::{ACCEPT_MAX, APN_MAX, Pdp, Sm};
use crate::gprs::sndcp::{NPDU_MAX, QUEUE_MAX, Rx, Sndcp};

/// The section's leaf (`net.ip` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.ip", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 3;

fn pdp(p: &mut Pdp, v: &mut dyn Visitor) {
    v.field("p.active");
    v.bool(&mut p.active);
    v.field("p.ti");
    v.u8(&mut p.ti);
    v.field("p.sapi");
    v.u8(&mut p.sapi);
    v.field("p.addr");
    v.bytes(&mut p.addr);
    v.field("p.apn_len");
    v.u8(&mut p.apn_len);
    v.field("p.apn");
    v.bytes(&mut p.apn);
    v.field("p.accept_len");
    v.u8(&mut p.accept_len);
    v.field("p.accept");
    v.bytes(&mut p.accept);
    if v.loading() && v.ok() && (usize::from(p.apn_len) > APN_MAX || usize::from(p.accept_len) > ACCEPT_MAX) {
        let why = format!("section {}: a PDP context's APN or accept past its buffer", v.section());
        v.fail(ResultCode::ErrFormat, why);
    }
}

fn sm(s: &mut Sm, v: &mut dyn Visitor) {
    for p in &mut s.pdp {
        pdp(p, v);
    }
    for (name, x) in [
        ("s.n_activate", &mut s.n_activate),
        ("s.n_activate_again", &mut s.n_activate_again),
        ("s.n_deactivate", &mut s.n_deactivate),
        ("s.n_modify", &mut s.n_modify),
        ("s.n_sm_other", &mut s.n_sm_other),
    ] {
        v.field(name);
        v.u32(x);
    }
}

fn sndcp(s: &mut Sndcp, v: &mut dyn Visitor) {
    for e in &mut s.ent {
        v.field("e.active");
        v.bool(&mut e.active);
        v.field("e.sapi");
        v.u8(&mut e.sapi);
        v.field("e.send_npdu");
        v.u16(&mut e.send_npdu);
        let mut rx = e.rx as u8;
        v.field("e.rx");
        v.u8(&mut rx);
        if v.loading() && v.ok() {
            match Rx::from_u8(rx) {
                Some(r) => e.rx = r,
                None => {
                    let why = format!("section {}: SNDCP receive state {rx}", v.section());
                    v.fail(ResultCode::ErrFormat, why);
                    return;
                }
            }
        }
        v.field("e.rx_npdu");
        v.u16(&mut e.rx_npdu);
        v.field("e.rx_seg");
        v.u8(&mut e.rx_seg);
        visit_bytes(
            v,
            &mut e.rx_buf,
            NPDU_MAX,
            "e.rx_buf",
            Bound::Octets("an N-PDU being put together"),
        );
    }
    let Some(n) = visit_len(v, s.queue.len(), QUEUE_MAX, "queue_n", Bound::Count("N-PDUs queued")) else {
        return;
    };
    if v.loading() {
        s.queue.clear();
        s.queue.resize(n, (0, Vec::new()));
    }
    for (nsapi, p) in &mut s.queue {
        v.field("q.nsapi");
        v.u8(nsapi);
        visit_bytes(v, p, NPDU_MAX, "q.npdu", Bound::Octets("an N-PDU queued"));
    }
    v.field("s.head_off");
    v.u32(&mut s.head_off);
    v.field("s.head_npdu");
    v.u16(&mut s.head_npdu);
    v.field("s.head_seg");
    v.u8(&mut s.head_seg);
    let head = s.queue.front().map_or(0, |q| q.1.len());
    if v.loading() && v.ok() && s.head_off as usize > head {
        let why = format!(
            "section {}: {} octets of an N-PDU of {head} sent",
            v.section(),
            s.head_off
        );
        v.fail(ResultCode::ErrFormat, why);
        return;
    }
    for (name, x) in [
        ("s.n_ul_pdu", &mut s.n_ul_pdu),
        ("s.n_ul_bad", &mut s.n_ul_bad),
        ("s.n_ul_npdu", &mut s.n_ul_npdu),
        ("s.n_dl_npdu", &mut s.n_dl_npdu),
        ("s.n_dl_pdu", &mut s.n_dl_pdu),
        ("s.n_dl_drop", &mut s.n_dl_drop),
    ] {
        v.field(name);
        v.u32(x);
    }
}

fn dl(d: &mut DlAssign, v: &mut dyn Visitor) {
    v.field("d.want");
    v.bool(&mut d.want);
    v.field("d.ended_at");
    v.u64(&mut d.ended_at);
    v.field("d.ia_at");
    v.u64(&mut d.ia_at);
    v.field("d.heard_at");
    v.u64(&mut d.heard_at);
    v.field("d.tries");
    v.u8(&mut d.tries);
    v.field("d.n_ia");
    v.u32(&mut d.n_ia);
    v.field("d.n_unanswered");
    v.u32(&mut d.n_unanswered);
    v.field("d.idle_at");
    v.u64(&mut d.idle_at);
}

/// The `net.ip` section.
impl Visit for UserPlane {
    fn visit(&mut self, v: &mut dyn Visitor) {
        sm(&mut self.sm, v);
        v.mark(0x4950_0001);
        sndcp(&mut self.sndcp, v);
        v.mark(0x4950_0002);
        dl(&mut self.dl, v);
        for (name, x) in [
            ("u.n_ul", &mut self.n_ul),
            ("u.n_spoofed", &mut self.n_spoofed),
            ("u.n_dl", &mut self.n_dl),
            ("u.n_no_context", &mut self.n_no_context),
            ("u.n_single_block", &mut self.n_single_block),
        ] {
            v.field(name);
            v.u32(x);
        }
        v.field("u.pua_wait");
        v.u8(&mut self.pua_wait);
        v.field("u.pua_tlli");
        v.u32(&mut self.pua_tlli);
        v.field("u.ul_resolved");
        v.bool(&mut self.ul_resolved);
        v.field("u.chreq_wait");
        v.u8(&mut self.chreq_wait);
        // only a cell with more than one PDCH has it, and the `net` section before this one says which cell it is
        if let Some(m) = &mut self.multi {
            v.field("u.multi.class");
            v.u8(&mut m.class);
            v.field("u.multi.slots");
            v.u8(&mut m.slots);
            v.field("u.multi.wait");
            v.u8(&mut m.wait);
            v.field("u.multi.n_blocks");
            v.u32(&mut m.n_blocks);
        }
        v.mark(0x4950_0003);
        self.ip.visit(v);
    }
}
