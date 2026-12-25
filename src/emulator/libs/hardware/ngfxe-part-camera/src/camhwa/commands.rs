// SPDX-License-Identifier: MPL-2.0

//! Rendering into the picture buffers, and the host's commands and their parser.

use super::*;

impl CamHwa {
    // --- pictures -------------------------------------------------------------------------------------------------

    /// How long the sensor exposes a picture, by the rate the host last wrote.
    #[must_use]
    pub fn exposure(&self) -> Exposure {
        match self.reg[REG_RATE] {
            RATE_NIGHT => Exposure::Long(4),
            _ => Exposure::Usual,
        }
    }

    /// The still's quality, 1 to 100 as [`jpeg::encode`] takes it, by the scale the host last wrote:
    /// [`CAMHWA_QUALITY`] while it has written none.
    #[must_use]
    pub fn quality(&self) -> u32 {
        let r = self.reg[REG_QUALITY];
        match u32::from(r & 0x7F) {
            _ if r & 0x80 == 0 => CAMHWA_QUALITY,
            // the IJG rule turned round: a scale of 200 - 2q per cent from quality 50 up, 5000 / q below
            n @ 0..=16 => 100 - n * 25 / 8,
            n => 800 / n,
        }
    }

    /// Whether the host left the scale open: it wrote [`REG_QUALITY`] with bit 7 clear.
    fn scale_is_open(&self) -> bool {
        (1..0x80).contains(&self.reg[REG_QUALITY])
    }

    /// The `w × h` picture in `out` as the still's JPEG: its length, 0 when it does not fit. With the scale left open,
    /// one of more than [`CAMHWA_OPEN_MAX`] bytes is made again, each time at four fifths of the quality, until it fits
    /// \[S\].
    fn encode_still(&mut self, w: u32, h: u32) -> usize {
        let open = self.scale_is_open();
        let most = if open { CAMHWA_OPEN_MAX } else { CAMHWA_JPEG_MAX };
        let mut quality = self.quality();
        loop {
            // two bytes stay free for the fill bytes
            let still = &mut self.st_img[..most - 2];
            let n = jpeg::encode(&self.out, w, h, quality, Layout::Half, still);
            if n != 0 || !open || quality == 1 {
                return n;
            }
            quality = (quality * 4 / 5).max(1);
        }
    }

    /// The time of one picture of the sensor, in ticks.
    pub(super) fn picture_ticks(&self) -> u64 {
        u64::from(self.frame_ticks) * u64::from(self.exposure().periods())
    }

    /// The scene at the sensor's size, exposed, then cut and scaled to `w × h` into `which`.
    pub(super) fn render_into(&mut self, w: u32, h: u32, which: Buf) {
        let (sw, sh) = (u32::from(self.sensor_w), u32::from(self.sensor_h));
        self.scene.render(self.frames, sw, sh, &mut self.rgb);
        self.exposure().expose(&mut self.rgb[..sw as usize * sh as usize * 3]);
        self.scene_reads = self.scene_reads.wrapping_add(1);
        let dst = match which {
            Buf::Out => &mut self.out,
            Buf::VfRgb => &mut self.vf_rgb,
        };
        fit(&self.rgb, sw, sh, dst, w, h);
    }

    // --- commands -------------------------------------------------------------------------------------------------

    pub(super) fn end_xfer(&mut self) {
        self.xfer = CamXfer::None;
        self.xfer_len = 0;
        self.xfer_pos = 0;
        self.xfer_data = XferData::None;
        self.xfer_end_is_image_end = false;
    }

    pub(super) fn reset_state(&mut self) {
        self.nframe = 0;
        self.blk_open = false;
        self.blk_ctx = 0;
        self.blk_size = 0;
        self.blk_fmt = 0;
        self.blk_regfmt = false;
        self.reg.fill(0);
        self.vf_on = false;
        self.vf_asked = false;
        self.vf_ready = false;
        self.vf_bytes = 0;
        self.st_set = false;
        self.st_taking = false;
        self.st_have = false;
        self.st_block_asked = false;
        self.st_len = 0;
        self.st_pos = 0;
        self.attn_pending = false;
        self.end_xfer();
    }

    /// `1A`: the scene is taken now and the still is ready `still_ticks` later, a longer exposure's extra time after
    /// that \[S\]. A JPEG gets fill bytes before its EOI so its last block is never 0 or 1 byte: the host finds the end
    /// by looking for `FF D9` in the last block (04.08 `0x0139416C`; T.81 B.1.1.2 allows fill bytes).
    fn take_still(&mut self, now: u64) {
        let bpp = fmt_bpp(self.st_fmt);
        let (w, h) = (u32::from(self.st_w), u32::from(self.st_h));
        self.render_into(w, h, Buf::Out); // RGB888 scratch at still size
        self.frames = self.frames.wrapping_add(1);
        if self.st_fmt == FMT_JPEG {
            let mut n = self.encode_still(w, h);
            if n >= 2 {
                let r = (n as u32) % self.part.block_bytes;
                let pad = match r {
                    0 => 2,
                    1 => 1,
                    _ => 0,
                };
                if pad != 0 {
                    self.st_img.copy_within(n - 2..n, n - 2 + pad);
                    self.st_img[n - 2..n - 2 + pad].fill(0xFF);
                    n += pad;
                }
            }
            self.st_len = n as u32;
        } else {
            let need = w as usize * h as usize * bpp as usize / 8;
            self.st_len = if need <= CAMHWA_JPEG_MAX {
                pack(&self.out, w, h, bpp, &mut self.st_img)
            } else {
                0
            };
        }
        self.st_pos = 0;
        self.st_have = false;
        self.st_taking = self.st_len != 0;
        let longer = self.picture_ticks() - u64::from(self.frame_ticks);
        self.st_ready_at = now.wrapping_add(u64::from(self.still_ticks) + longer);
        self.n_stills = self.n_stills.wrapping_add(1);
    }

    /// The open parameter block's picture, when it is complete for context `ctx`: the size and format codes in either
    /// order, or `C105 = 4` written inside the block in place of a format code.
    fn block_params(&self, ctx: u8) -> Option<(u16, u16, u8)> {
        let f = if self.blk_fmt != 0 {
            self.blk_fmt
        } else if self.blk_regfmt && self.reg[REG_OUT_FORMAT] == 0x04 {
            FMT_YUV
        } else {
            0
        };
        if !(self.blk_open && self.blk_ctx == ctx && self.blk_size != 0 && f != 0) {
            return None;
        }
        size_of(self.blk_size, self.sensor_w, self.sensor_h).map(|(w, h)| (w, h, f))
    }

    fn unknown(&mut self, b: u8) {
        self.n_unknown_cmd = self.n_unknown_cmd.wrapping_add(1);
        self.last_unknown = b;
    }

    fn one_byte_command(&mut self, now: u64, b: u8) {
        match b {
            0x17 => {
                // `A0 B5 <size> <format> 17` sets the viewfinder up and asks for a frame; a bare `17` asks for the next
                // one (04.08 0x01394202) [C]. The frame it asks for replaces one not read whole and ends one in flight.
                match self.block_params(0xB5).filter(|&(_, _, f)| fmt_bpp(f) != 0) {
                    Some((w, h, f)) => {
                        if !self.vf_on {
                            self.next_frame_at = now.wrapping_add(self.picture_ticks()); // the sensor starts
                        }
                        self.vf_on = true;
                        self.vf_w = w;
                        self.vf_h = h;
                        self.vf_fmt = f;
                        self.vf_bytes = u32::from(w) * u32::from(h) * fmt_bpp(f) / 8;
                        self.vf_asked = true;
                        self.vf_ready = false;
                        if self.xfer == CamXfer::Frame {
                            self.end_xfer();
                        }
                        self.n_vf_start = self.n_vf_start.wrapping_add(1);
                    }
                    None if !self.blk_open && self.vf_bytes != 0 => {
                        self.vf_on = true;
                        self.vf_asked = true;
                        self.vf_ready = false;
                        if self.xfer == CamXfer::Frame {
                            self.end_xfer();
                        }
                        self.n_vf_next = self.n_vf_next.wrapping_add(1);
                    }
                    None => self.unknown(b),
                }
                self.blk_open = false;
            }
            0x14 => {
                // A0 B4 <format> <size> 14
                match self
                    .block_params(0xB4)
                    .filter(|&(_, _, f)| f == FMT_JPEG || fmt_bpp(f) != 0)
                {
                    Some((w, h, f)) => {
                        self.st_set = true;
                        self.st_w = w;
                        self.st_h = h;
                        self.st_fmt = f;
                    }
                    None => self.unknown(b),
                }
                self.blk_open = false;
            }
            0xA0 => {
                // a parameter block begins
                self.blk_open = true;
                self.blk_ctx = 0;
                self.blk_size = 0;
                self.blk_fmt = 0;
                self.blk_regfmt = false;
            }
            0xB4 | 0xB5 => {
                if self.blk_open {
                    self.blk_ctx = b;
                }
            }
            0x1A => {
                // take the still
                if self.st_set {
                    self.vf_on = false;
                    self.vf_asked = false;
                    self.vf_ready = false; // `out` is the still's scratch
                    self.end_xfer();
                    self.take_still(now);
                }
            }
            0x1B => {
                // status: the byte, alone
                self.end_xfer();
                self.xfer = CamXfer::Status;
                self.xfer_len = 1;
                if self.st_have && self.st_pos >= self.st_len {
                    self.st_have = false; // a still read out
                }
                self.n_status = self.n_status.wrapping_add(1);
            }
            0x1C => self.st_block_asked = true, // the next block of the still
            // Accepted and ignored: the clock set-up (40/46), the viewfinder set-up's alternatives (6D/6E), the
            // power-up pair (11; 80 C1). [U] what each does inside the HWA.
            0x40 | 0x46 | 0x6D | 0x6E | 0x11 | 0x80 | 0xC1 => {}
            _ => {
                if b & 0xF0 == 0x20 && self.blk_open {
                    self.blk_size = b;
                } else if b & 0xF0 == 0x30 && self.blk_open {
                    self.blk_fmt = b;
                } else {
                    self.unknown(b);
                }
            }
        }
    }

    /// A D/C = 0 word on RxDa: one byte the host wrote to UIFCAMCR (a signal port). A `1A` renders and encodes the
    /// still inside the access.
    pub fn command(&mut self, now: u64, b: u8) {
        self.n_cmd = self.n_cmd.wrapping_add(1);
        if !self.powered {
            self.n_ignored_unpowered = self.n_ignored_unpowered.wrapping_add(1);
            return;
        }
        if self.nframe != 0 {
            // inside D0 AH AL VV
            self.frame[usize::from(self.nframe)] = b;
            self.nframe += 1;
            if self.nframe == 4 {
                let r = (usize::from(self.frame[1]) << 8) | usize::from(self.frame[2]);
                self.reg[r] = self.frame[3];
                if r == REG_OUT_FORMAT && self.blk_open {
                    self.blk_regfmt = true;
                }
                self.n_regw = self.n_regw.wrapping_add(1);
                self.nframe = 0;
            }
            return;
        }
        if b == 0xD0 {
            self.frame[0] = b;
            self.nframe = 1;
            return;
        }
        self.one_byte_command(now, b);
    }
}
