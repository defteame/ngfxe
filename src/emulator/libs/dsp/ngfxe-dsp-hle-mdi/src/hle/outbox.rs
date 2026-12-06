// SPDX-License-Identifier: MPL-2.0

//! **The outbox**: a record the DSP has ready, its slot and its due tick ([`HleDsp`]'s `out`), the header written in
//! its slot (`isi::write_header`); layer 1's records on the objects of PH's requests; the `--dsp-log` line; the boot's
//! time and the earliest work.

use super::*;

impl HleDsp {
    pub(super) fn boot_at(&self) -> u64 {
        self.armed_at.wrapping_add(BOOT_MS.wrapping_mul(self.ticks_per_ms))
    }

    pub(super) fn recompute_next_due(&mut self) {
        let mut nd = u64::MAX;
        for o in &self.out {
            if o.len != 0 && o.due < nd {
                nd = o.due;
            }
        }
        if self.booted && self.frame_next < nd {
            nd = self.frame_next;
        }
        if self.armed && !self.booted {
            let b = self.boot_at();
            if b < nd {
                nd = b;
            }
        }
        self.next_due = nd;
    }

    /// A record from the DSP to `peer`: `[media 0x12][rdev][sdev 7C][res][len][robj][sobj][tid][msgid]` payload, into a
    /// free slot of the outbox, ready at `due`. The peer's `rdev` carries the receiving object's bits 8..9 in its low
    /// two.
    pub(super) fn post_dev_at(&mut self, due: u64, res: u8, peer: Peer, msgid: u8, payload: &[u8]) {
        let len = 4 + payload.len();
        if isi::HDR_BYTES + len > MSG_MAX {
            self.dropped = self.dropped.wrapping_add(1);
            return;
        }
        let Some(slot) = self.out.iter_mut().find(|o| o.len == 0) else {
            self.dropped = self.dropped.wrapping_add(1);
            return;
        };
        let m = &mut slot.msg;
        let h = isi::Header {
            rdev: peer.rdev,
            sdev: isi::DEV_DSP,
            res,
            robj: peer.robj,
            sobj: peer.sobj,
            tid: peer.tid,
            id: msgid,
        };
        isi::write_header(m, &h, payload.len());
        m[10..10 + payload.len()].copy_from_slice(payload);
        slot.len = (isi::HDR_BYTES + len) as u32;
        slot.due = due;
        slot.seq = self.out_seq;
        self.out_seq = self.out_seq.wrapping_add(1);
        if due < self.next_due {
            self.next_due = due;
        }
    }

    #[allow(clippy::too_many_arguments, reason = "the record's header, field by field")]
    pub(super) fn post_at(&mut self, due: u64, res: u8, robj: u8, sobj: u8, tid: u8, msgid: u8, payload: &[u8]) {
        let peer = Peer {
            rdev: 0x00,
            robj,
            sobj,
            tid,
        };
        self.post_dev_at(due, res, peer, msgid, payload);
    }

    /// A layer-1 indication or confirm to PH, on the objects of its requests.
    pub(super) fn post_l1(&mut self, due: u64, msgid: u8, payload: &[u8]) {
        let (robj, sobj) = (self.l1_obj_mcu, self.l1_obj_dsp);
        self.post_at(due, res::GSM_DSP_CS, robj, sobj, 0x00, msgid, payload);
    }

    /// One `--dsp-log` line.
    pub(super) fn log_rec(&self, fx: &mut ngfxe_emu_core::Effects, dir: ngfxe_mdi::Dir, m: &[u8], now: u64) {
        if !self.log || m.len() < 10 {
            return;
        }
        let e = ngfxe_mdi::Entry { dir, at: now, bytes: m };
        fx.print(Stream::Stdout, format_args!("{e}"));
    }
}
