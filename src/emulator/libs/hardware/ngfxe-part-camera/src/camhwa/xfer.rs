// SPDX-License-Identifier: MPL-2.0

//! The transfers, their bytes and when they are due, and the attention line.

use super::*;

impl CamHwa {
    /// The host starts a transfer (UIFUICR bit 1): the next TxDa words are a status byte, then data if any. The data
    /// is the first of: a still's block, when one was asked for; a raw still being exposed, whole, once it is ready
    /// (the host takes a raw still that fits its buffer in one transfer started right after `1A`); the frame a `17`
    /// asked for, rendered when the sensor has one, or the same frame again when restarted before it was read whole
    /// \[S\]. With nothing asked for, the transfer carries nothing.
    pub fn xfer_start(&mut self, _now: u64) {
        self.n_xfer_start = self.n_xfer_start.wrapping_add(1);
        self.end_xfer();
        if !self.powered {
            return;
        }
        if self.st_have && self.st_block_asked && self.st_pos < self.st_len {
            let left = self.st_len - self.st_pos;
            let n = left.min(self.part.block_bytes);
            self.xfer = CamXfer::Block;
            self.xfer_data = XferData::Still(self.st_pos);
            self.xfer_len = 1 + n;
            self.xfer_end_is_image_end = n == left;
            self.st_block_asked = false;
        } else if self.st_taking && self.st_fmt != FMT_JPEG {
            // the raw still in one transfer, sent once it is ready (`tx`), with no interrupt when ready or ended
            // (06.22 0x011A9B60, 0x011A912A) [C:fw]
            self.xfer = CamXfer::Block;
            self.xfer_data = XferData::Still(0);
            self.xfer_len = 1u32.wrapping_add(self.st_len);
            self.xfer_end_is_image_end = true;
        } else if self.vf_on && self.vf_asked {
            self.xfer = CamXfer::Frame;
            self.xfer_len = 1u32.wrapping_add(self.vf_bytes);
            self.xfer_end_is_image_end = true;
            if self.vf_ready {
                self.xfer_data = XferData::Out(0);
                self.n_vf_restart = self.n_vf_restart.wrapping_add(1);
            }
        }
    }

    /// The host abandons the transfer in progress (UIFUICR bit 9).
    pub fn xfer_abort(&mut self, _now: u64) {
        self.n_xfer_abort = self.n_xfer_abort.wrapping_add(1);
        if matches!(self.xfer, CamXfer::Frame | CamXfer::Block) {
            self.end_xfer();
        }
    }

    fn finish_xfer(&mut self, now: u64) {
        match self.xfer {
            CamXfer::Frame => {
                self.n_frames_sent = self.n_frames_sent.wrapping_add(1);
                self.vf_asked = false;
                self.vf_ready = false;
            }
            CamXfer::Block => {
                self.st_pos = self.st_pos.wrapping_add(self.xfer_len.wrapping_sub(1));
                self.n_blocks = self.n_blocks.wrapping_add(1);
                // The host cannot know a JPEG still's length: it waits for the camera's interrupt (04.08
                // 0x013938DC) [C]. A raw still ends on a known count, so only a JPEG raises it [D].
                if self.st_pos >= self.st_len && self.st_fmt == FMT_JPEG {
                    self.attn_pending = true;
                    self.attn_at = now.wrapping_add(u64::from(self.attn_ticks));
                }
            }
            _ => {}
        }
        self.end_xfer();
    }

    /// The next TxDa word, if one is due at `now`: its byte, and whether it ends an image (TxEnd). The UIF asks on a
    /// UIFCAMRDR read or a DMA request. A frame's first byte renders the viewfinder from the scene and packs it.
    pub fn tx(&mut self, now: u64) -> Option<(u8, bool)> {
        if !self.powered || self.xfer == CamXfer::None || self.xfer_pos >= self.xfer_len {
            return None;
        }
        if self.xfer == CamXfer::Block && self.st_taking {
            // a raw still's single transfer waits for the exposure
            if now < self.st_ready_at {
                return None;
            }
            self.still_ready(now);
        }
        if self.xfer_pos == 0 && self.xfer == CamXfer::Frame && !self.vf_ready {
            if now < self.next_frame_at {
                return None; // the sensor is not there yet
            }
            let (w, h) = (u32::from(self.vf_w), u32::from(self.vf_h));
            self.render_into(w, h, Buf::VfRgb);
            self.frames = self.frames.wrapping_add(1);
            pack(&self.vf_rgb, w, h, fmt_bpp(self.vf_fmt), &mut self.out);
            self.n_vf_frames = self.n_vf_frames.wrapping_add(1);
            self.vf_ready = true;
            self.xfer_data = XferData::Out(0);
            self.next_frame_at = now.wrapping_add(u64::from(self.frame_ticks));
        }
        let byte = if self.xfer_pos == 0 {
            self.part.status
        } else {
            let i = self.xfer_pos as usize - 1;
            match self.xfer_data {
                XferData::Out(at) => self.out[at as usize + i],
                XferData::Still(at) => self.st_img[at as usize + i],
                // No data behind a data byte: unreachable from the model's own states, and refused on load.
                XferData::None => 0,
            }
        };
        self.xfer_pos += 1;
        self.n_bytes = self.n_bytes.wrapping_add(1);
        let end = self.xfer_pos == self.xfer_len && self.xfer_end_is_image_end;
        if self.xfer_pos == self.xfer_len {
            self.finish_xfer(now);
        }
        Some((byte, end))
    }

    /// The earliest `now` at which [`CamHwa::tx`] may answer a byte or change anything: `u64::MAX` with nothing to
    /// send, the sensor's next frame before a frame's first byte (not for a held frame, which a restart sends at once),
    /// the exposure's end for a raw still being taken, and 0 otherwise. Side-effect free.
    #[must_use]
    pub fn tx_due(&self) -> u64 {
        if !self.powered || self.xfer == CamXfer::None || self.xfer_pos >= self.xfer_len {
            return u64::MAX;
        }
        if self.xfer_pos == 0 && self.xfer == CamXfer::Frame && !self.vf_ready {
            return self.next_frame_at;
        }
        if self.xfer == CamXfer::Block && self.st_taking {
            return self.st_ready_at;
        }
        0
    }

    /// Whether the camera has pulled TxDa low (an interrupt) by `now`; the UIF asks at its tick. Consumes it: one
    /// falling edge, one `true`. A still whose exposure has ended becomes available here.
    pub fn attention(&mut self, now: u64) -> bool {
        if !self.powered {
            return false;
        }
        if self.st_taking && now >= self.st_ready_at {
            self.still_ready(now);
        }
        if self.attn_pending && now >= self.attn_at {
            self.attn_pending = false;
            self.n_attn = self.n_attn.wrapping_add(1);
            return true;
        }
        false
    }

    /// The still's exposure has ended and its bytes wait to be read. It interrupts (the host then asks for its
    /// blocks), unless a transfer already waits for it (a raw still taken in one transfer).
    fn still_ready(&mut self, now: u64) {
        self.st_taking = false;
        self.st_have = true;
        self.st_pos = 0;
        if self.xfer != CamXfer::Block {
            self.attn_pending = true;
            self.attn_at = now;
        }
    }

    /// The earliest `now` at which [`CamHwa::attention`] may answer true or change anything; `u64::MAX` with nothing
    /// pending or unpowered. Side-effect free.
    #[must_use]
    pub fn attention_due(&self) -> u64 {
        let mut due = u64::MAX;
        if !self.powered {
            return due;
        }
        if self.st_taking {
            due = self.st_ready_at;
        }
        if self.attn_pending && self.attn_at < due {
            due = self.attn_at;
        }
        due
    }
}
