// SPDX-License-Identifier: MPL-2.0

//! The `camera` section's layout (`impl Visit`), with its refusal.

use super::*;

/// A refusal (FORMAT); `why` gets the section's name.
fn fail(v: &mut dyn Visitor, why: impl FnOnce(&str) -> alloc::string::String) {
    let why = why(v.section());
    v.fail(ResultCode::ErrFormat, why);
}

/// The `camera` section: the sensor and the timing as build facts; power, the parser, all 64 KiB of registers, the
/// viewfinder, the still's `st_len` bytes, the transfer (its data saved as which buffer and where), and `out` as far as
/// a frame transfer reaches (whole while it holds a frame for a restarted transfer); the interrupt, the scene's frame
/// clock and the counters. A load is refused, with a reason, when a count would take the model outside its buffers; a
/// value is stored only once it is known to fit. Two refusals keep their exact words with no section name: a still
/// larger than its buffer (on save and load) and a transfer out of range.
impl Visit for CamHwa {
    fn visit(&mut self, v: &mut dyn Visitor) {
        // the buffers' sizes, set by the sensor (its facts come first): the bounds every count is held to
        let (frame_cap, st_cap) = (self.out.len(), self.st_img.len());
        v.field("c->sensor_w");
        v.fact(u64::from(self.sensor_w), "the sensor's width");
        v.field("c->sensor_h");
        v.fact(u64::from(self.sensor_h), "the sensor's height");
        v.field("c->frame_ticks");
        v.fact(u64::from(self.frame_ticks), "the sensor's frame period");
        v.field("c->still_ticks");
        v.fact(u64::from(self.still_ticks), "the still's exposure time");
        v.field("c->attn_ticks");
        v.fact(u64::from(self.attn_ticks), "the interrupt delay");
        v.field("c->powered");
        v.bool(&mut self.powered);
        v.field("c->frame");
        v.bytes(&mut self.frame);
        let mut nframe = self.nframe;
        v.field("c->nframe");
        v.u8(&mut nframe);
        if v.loading() && v.ok() && nframe > 3 {
            fail(v, |sec| {
                alloc::format!("section {sec}: the register frame reads {nframe} bytes of 4")
            });
            return;
        }
        self.nframe = nframe;
        v.field("c->blk_open");
        v.bool(&mut self.blk_open);
        v.field("c->blk_ctx");
        v.u8(&mut self.blk_ctx);
        v.field("c->blk_size");
        v.u8(&mut self.blk_size);
        v.field("c->blk_fmt");
        v.u8(&mut self.blk_fmt);
        v.field("c->blk_regfmt");
        v.bool(&mut self.blk_regfmt);
        v.field("c->reg");
        v.bytes(&mut self.reg);
        v.field("c->vf_on");
        v.bool(&mut self.vf_on);
        let (mut vf_w, mut vf_h) = (self.vf_w, self.vf_h);
        v.field("c->vf_w");
        v.u16(&mut vf_w);
        v.field("c->vf_h");
        v.u16(&mut vf_h);
        if v.loading() && v.ok() && usize::from(vf_w) * usize::from(vf_h) * 3 > frame_cap {
            fail(v, |sec| alloc::format!("section {sec}: a viewfinder of {vf_w}x{vf_h}"));
            return;
        }
        (self.vf_w, self.vf_h) = (vf_w, vf_h);
        v.field("c->vf_fmt");
        v.u8(&mut self.vf_fmt);
        let mut vf_bytes = self.vf_bytes;
        v.field("c->vf_bytes");
        v.u32(&mut vf_bytes);
        if v.loading() && v.ok() && vf_bytes as usize > frame_cap {
            fail(v, |sec| {
                alloc::format!("section {sec}: a viewfinder frame of {vf_bytes} bytes")
            });
            return;
        }
        self.vf_bytes = vf_bytes;
        v.field("c->vf_asked");
        v.bool(&mut self.vf_asked);
        v.field("c->vf_ready");
        v.bool(&mut self.vf_ready);
        v.field("c->next_frame_at");
        v.u64(&mut self.next_frame_at);
        v.field("c->st_set");
        v.bool(&mut self.st_set);
        let (mut st_w, mut st_h) = (self.st_w, self.st_h);
        v.field("c->st_w");
        v.u16(&mut st_w);
        v.field("c->st_h");
        v.u16(&mut st_h);
        if v.loading() && v.ok() && (usize::from(st_w) * usize::from(st_h) * 3 > frame_cap) {
            fail(v, |sec| alloc::format!("section {sec}: a still of {st_w}x{st_h}"));
            return;
        }
        (self.st_w, self.st_h) = (st_w, st_h);
        v.field("c->st_fmt");
        v.u8(&mut self.st_fmt);
        v.field("c->st_taking");
        v.bool(&mut self.st_taking);
        v.field("c->st_ready_at");
        v.u64(&mut self.st_ready_at);
        v.field("c->st_have");
        v.bool(&mut self.st_have);
        let mut st_len = self.st_len;
        v.field("c->st_len");
        v.u32(&mut st_len);
        v.field("c->st_pos");
        v.u32(&mut self.st_pos);
        v.field("c->st_block_asked");
        v.bool(&mut self.st_block_asked);
        if v.ok() && st_len as usize > st_cap {
            // on save and load, its words kept
            fail(v, |_| alloc::format!("a still of {st_len} bytes"));
            return;
        }
        self.st_len = st_len;
        if self.st_len != 0 {
            v.field("c->st_img");
            v.bytes(&mut self.st_img[..self.st_len as usize]);
        }

        // The transfer: its data saved as which buffer and where.
        let mut xfer = self.xfer as u32;
        v.field("c->xfer");
        v.enum_bits(&mut xfer, 4);
        let Some(xfer) = CamXfer::from_u32(xfer).or_else(|| (!v.ok()).then_some(self.xfer)) else {
            fail(v, |sec| alloc::format!("section {sec}: a transfer of kind {xfer}"));
            return;
        };
        let (mut xfer_len, mut xfer_pos) = (self.xfer_len, self.xfer_pos);
        v.field("c->xfer_len");
        v.u32(&mut xfer_len);
        v.field("c->xfer_pos");
        v.u32(&mut xfer_pos);
        v.skip(ngfxe_emu_state::Skip::Derived); // xfer_data
        let (mut which, mut at): (u8, u32) = match self.xfer_data {
            XferData::None => (0, 0),
            XferData::Out(a) => (1, a),
            XferData::Still(a) => (2, a),
        };
        v.field("which");
        v.u8(&mut which);
        v.field("at");
        v.u32(&mut at);
        let mut frame_n: u32 = if which == 1 && self.xfer_len != 0 {
            at.wrapping_add(self.xfer_len).wrapping_sub(1)
        } else if self.vf_ready {
            self.vf_bytes
        } else {
            0
        };
        v.field("frame_n");
        v.u32(&mut frame_n);
        if v.ok()
            && (which > 2
                || frame_n as usize > frame_cap
                || (which == 2 && at as usize > st_cap)
                || (which == 1 && at as usize > frame_cap))
        {
            // its words kept
            fail(v, |_| "a camera transfer out of range".into());
            return;
        }
        if v.loading() && v.ok() {
            // every data byte the transfer can still send must have a buffer and lie inside it (else a read past
            // `out`/`st_img`, or of no buffer)
            let last = u64::from(at) + u64::from(xfer_len.saturating_sub(1));
            let sends_data = xfer_len > 1 && xfer_pos < xfer_len;
            let renders_first = xfer == CamXfer::Frame && xfer_pos == 0 && !self.vf_ready;
            let bad = match which {
                1 => last > frame_cap as u64,
                2 => last > st_cap as u64,
                _ => sends_data && !renders_first,
            } || (renders_first && vf_bytes as usize > frame_cap);
            if bad {
                fail(v, |sec| {
                    alloc::format!("section {sec}: the camera transfer's data lies outside its buffer")
                });
                return;
            }
        }
        if frame_n != 0 {
            v.field("c->out");
            v.bytes(&mut self.out[..frame_n as usize]);
        }
        if v.loading() && v.ok() {
            self.xfer = xfer;
            self.xfer_len = xfer_len;
            self.xfer_pos = xfer_pos;
            self.xfer_data = match which {
                2 => XferData::Still(at),
                1 => XferData::Out(at),
                _ => XferData::None,
            };
        }
        v.field("c->xfer_end_is_image_end");
        v.bool(&mut self.xfer_end_is_image_end);

        v.field("c->attn_pending");
        v.bool(&mut self.attn_pending);
        v.field("c->attn_at");
        v.u64(&mut self.attn_at);
        v.field("c->frames");
        v.u32(&mut self.frames);
        v.skip(ngfxe_emu_state::Skip::Wiring); // the render scratch: rgb, out, vf_rgb, st_img; the scene and its reads
        v.field("c->n_cmd");
        v.u64(&mut self.n_cmd);
        v.field("c->n_regw");
        v.u64(&mut self.n_regw);
        v.field("c->n_unknown_cmd");
        v.u64(&mut self.n_unknown_cmd);
        v.field("c->n_ignored_unpowered");
        v.u64(&mut self.n_ignored_unpowered);
        v.field("c->n_vf_start");
        v.u64(&mut self.n_vf_start);
        v.field("c->n_vf_next");
        v.u64(&mut self.n_vf_next);
        v.field("c->n_stills");
        v.u64(&mut self.n_stills);
        v.field("c->n_blocks");
        v.u64(&mut self.n_blocks);
        v.field("c->n_status");
        v.u64(&mut self.n_status);
        v.field("c->n_vf_frames");
        v.u64(&mut self.n_vf_frames);
        v.field("c->n_frames_sent");
        v.u64(&mut self.n_frames_sent);
        v.field("c->n_vf_restart");
        v.u64(&mut self.n_vf_restart);
        v.field("c->n_bytes");
        v.u64(&mut self.n_bytes);
        v.field("c->n_attn");
        v.u64(&mut self.n_attn);
        v.field("c->n_xfer_start");
        v.u64(&mut self.n_xfer_start);
        v.field("c->n_xfer_abort");
        v.u64(&mut self.n_xfer_abort);
        v.field("c->last_unknown");
        v.u8(&mut self.last_unknown);
    }
}
