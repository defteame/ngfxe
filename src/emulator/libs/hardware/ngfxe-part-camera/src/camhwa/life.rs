// SPDX-License-Identifier: MPL-2.0

//! The chip enable, the report, and what the node and the tests read.

use super::*;

impl CamHwa {
    // --- life -----------------------------------------------------------------------------------------------------

    /// CE, the HWA enable and the sensor's XSHUTDOWN (the PUP pin the node wires to it). An edge resets everything the
    /// host uploaded: the HWA's reset is an RC on the supply CE gates.
    pub fn ce(&mut self, level: bool) {
        if level == self.powered {
            return;
        }
        self.powered = level;
        self.reset_state();
    }

    /// The runner's report, its two or three lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        writeln!(
            f,
            "camera    {}, sensor {}x{}, scene {}: {}; commands={} (register writes {}, unknown {}{}, unpowered {})",
            self.part.id,
            self.sensor_w,
            self.sensor_h,
            self.scene.name(),
            if self.powered { "powered" } else { "off" },
            self.n_cmd,
            self.n_regw,
            self.n_unknown_cmd,
            if self.n_unknown_cmd != 0 {
                " -- see last_unknown"
            } else {
                ""
            },
            self.n_ignored_unpowered
        )?;
        writeln!(
            f,
            "camera    viewfinder starts={} next={} frames={} (read whole {}, restarted {}; {}x{} fmt 0x{:02X})  \
             stills={} blocks={}  status={}  interrupts={}  transfers={} aborted={}  bytes={}",
            self.n_vf_start,
            self.n_vf_next,
            self.n_vf_frames,
            self.n_frames_sent,
            self.n_vf_restart,
            self.vf_w,
            self.vf_h,
            self.vf_fmt,
            self.n_stills,
            self.n_blocks,
            self.n_status,
            self.n_attn,
            self.n_xfer_start,
            self.n_xfer_abort,
            self.n_bytes
        )?;
        if self.n_unknown_cmd != 0 {
            writeln!(f, "camera    last unknown command 0x{:02X}", self.last_unknown)?;
        }
        Ok(())
    }

    // --- what the node and the tests read -------------------------------------------------------------------------

    /// The part.
    #[must_use]
    pub const fn part(&self) -> &CamPart {
        &self.part
    }

    /// Renders the scene as the camera's next picture would show it, at `w × h` into `rgb` (RGB888), for a host's
    /// preview. Read only: nothing is counted or moved.
    pub fn preview(&self, w: u32, h: u32, rgb: &mut [u8]) {
        self.scene.render(self.frames, w, h, rgb);
    }

    /// Puts `scene` in front of the lens: the next viewfinder frame or still is of it. A live camera's latest frame
    /// arrives this way, between steps. The scene is a host input, not state: a restore keeps the current one.
    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
    }

    /// How many pictures (viewfinder frames and stills) the camera has taken of its scene since it was built; it tells
    /// that a live scene's frame was read. Not state: a restore keeps counting.
    #[must_use]
    pub const fn scene_reads(&self) -> u64 {
        self.scene_reads
    }

    /// The sensor's size in pixels.
    #[must_use]
    pub const fn sensor(&self) -> (u16, u16) {
        (self.sensor_w, self.sensor_h)
    }

    /// Register `r` as the host last wrote it.
    #[must_use]
    pub fn reg(&self, r: u16) -> u8 {
        self.reg[usize::from(r)]
    }

    /// The timing, viewfinder, still and counters as they stand.
    #[must_use]
    pub const fn probe(&self) -> CamProbe {
        CamProbe {
            frame_ticks: self.frame_ticks,
            still_ticks: self.still_ticks,
            attn_ticks: self.attn_ticks,
            vf_on: self.vf_on,
            vf_w: self.vf_w,
            vf_h: self.vf_h,
            vf_fmt: self.vf_fmt,
            vf_bytes: self.vf_bytes,
            st_set: self.st_set,
            st_w: self.st_w,
            st_h: self.st_h,
            st_fmt: self.st_fmt,
            st_have: self.st_have,
            st_len: self.st_len,
            st_pos: self.st_pos,
            counters: CamCounters {
                n_cmd: self.n_cmd,
                n_regw: self.n_regw,
                n_unknown_cmd: self.n_unknown_cmd,
                n_ignored_unpowered: self.n_ignored_unpowered,
                n_vf_start: self.n_vf_start,
                n_vf_next: self.n_vf_next,
                n_stills: self.n_stills,
                n_blocks: self.n_blocks,
                n_status: self.n_status,
                n_vf_frames: self.n_vf_frames,
                n_frames_sent: self.n_frames_sent,
                n_vf_restart: self.n_vf_restart,
                n_bytes: self.n_bytes,
                n_attn: self.n_attn,
                n_xfer_start: self.n_xfer_start,
                n_xfer_abort: self.n_xfer_abort,
            },
        }
    }

    /// A frame is held for a restarted transfer.
    #[must_use]
    pub const fn vf_ready(&self) -> bool {
        self.vf_ready
    }

    /// When the sensor's next frame is due.
    #[must_use]
    pub const fn next_frame_at(&self) -> u64 {
        self.next_frame_at
    }
}
