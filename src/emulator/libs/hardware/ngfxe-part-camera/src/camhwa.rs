// SPDX-License-Identifier: MPL-2.0

//! The camera accelerator at the UIF camera link, with its counters and its `camera` section.
//!
//! The board \[C\]: an STV0900 "HW ACCELERATOR" sits between the UPP and a CIF module (VV6450, 352 × 288). The HWA is
//! the sensor's master; the UPP never talks to the sensor. The UPP reaches the HWA over its UIF in "UIF mode": RxDa
//! carries a D/C bit and 8 data bits (D/C = 0: a command byte), TxDa 8 data bits and TxEnd (the last byte of an image).
//! The camera interrupts by pulling TxDa low when idle. CE is the HWA enable and the sensor's XSHUTDOWN.
//!
//! The commands, as the firmware uses them \[C\] unless marked:
//! - `D0 AH AL VV` writes a register. The 8051 patch code arrives that way, into a patch RAM window, and is kept,
//!   never executed.
//! - `A0` opens a parameter block and `B5`/`B4` name it viewfinder/still. A size code (0x2x) and a format code (0x3x)
//!   follow in either order (04.08 `A0 B4 36 27 14`, 06.34 `A0 B4 27 36 14`).
//! - `17` starts the viewfinder or asks for its next frame. `14` sets up a still, `1A` takes it, `1C` asks for its next
//!   4,096-byte block, `1B` for status.
//! - Every transfer the host arms is one byte longer than its data: a status byte leads it.
//! - The video viewfinder names no format code. It writes register `C105 = 4` inside its block (\[D\] for the
//!   register) and takes 16 bpp YCbCr 4:2:2.
//!
//! The model emulates the HWA at its host boundary: commands parsed, registers kept, pictures from a [`Scene`], stills
//! compressed by [`crate::jpeg`]. Timing \[S\]: a sensor frame every 1/15 s, a still ready 300 ms after `1A`, the
//! end-of-image interrupt 1 ms after the last byte. One frame per `17` \[D\]. A transfer started again before its frame
//! was read whole sends the frame again from its status byte \[S\].
//!
//! Night mode is a list of registers the phone writes in place of the usual one, before the viewfinder and before the
//! still (06.34 `0x017037BC`) \[C:fw\]. `C100` in it is the sensor's picture rate \[D: it picks the driver's own
//! waiting time from the table at 06.34 `0x01703600`: two pictures at 15 a second for a CIF module's usual 3, 534 ms
//! for night's `0B`\]. So night is a quarter of the usual rate, and a picture is exposed four times as long
//! ([`crate::exposure`]). The lists' other registers are stored, with no effect \[U\].
//!
//! Setting up a still, the phone writes the photo's quality to `C20D`: bit 7, and in bits 6–0 the scale of the JPEG's
//! quantisation tables in sixteenths \[C:fw for the values, D for the meaning\]. Its menu's High, Normal and Basic are
//! qualities 75, 50 and 25 (06.34 `0x0142129E`), sent as `88`, `90` and `A0`: 1/2, 1 and 2, which is the IJG rule's
//! scale for those three. For its image sequence the 5140 writes `24` there, bit 7 clear, and the quality's half as
//! `C20C` = 0 or 1 (03.17 `0x0125A6D6`) \[C:fw\]. What that asks for is not known: its photos are made at 75, and
//! coarser where one would pass [`CAMHWA_OPEN_MAX`] bytes \[U\].
//!
//! The four picture buffers are allocated at construction; no command, transfer byte or poll allocates.
//!
//! The sensor is a size, up to VGA 640 × 480 (the 3220's module behind its accelerator \[C:fw\]). Every picture is
//! taken at it, then cut and scaled to the output the host asks for. The size codes are the module's \[D\]: `27` its
//! full picture, `24`/`2C` half each way, `25`/`2D` a quarter, `26`/`2E` 128 × 96. The 6220's driver tables `27` as
//! 352 × 288 and `24`/`2C` as 176 × 144 over its CIF module, the 3220's as 640 × 480, 320 × 240 and 160 × 120 over its
//! VGA one \[C:fw\]. The 3220's builds drive it with this command set; 06.22 tries a register-level protocol first and
//! falls back to it \[C:fw, C:run\].

mod commands;
mod life;
mod state;
mod xfer;

use alloc::boxed::Box;
use alloc::vec;
use core::fmt;

use ngfxe_emu_core::{Fidelity, ResultCode, Rung};
use ngfxe_emu_state::{Visit, Visitor};

use crate::exposure::Exposure;
use crate::jpeg::{self, Layout};
use crate::scene::{Scene, fit};

/// The `D0` register space.
pub const CAMHWA_REGS: usize = 0x10000;
/// The largest still the encoder may produce.
pub const CAMHWA_JPEG_MAX: usize = 256 * 1024;
/// The largest frame: a VGA RGB888 picture, the 3220's 640 × 480 module \[C:fw\]. That the model takes no larger
/// sensor is \[S\].
pub const CAMHWA_FRAME_MAX: usize = 640 * 480 * 3;
/// The still's JPEG quality while the host has set none \[S\].
pub const CAMHWA_QUALITY: u32 = 75;
/// The most bytes of a photo whose scale the host left open, as the 5140 does for its image sequence: 29 of the host's
/// blocks of 4,096, a chosen number \[S\]. The phone puts such a photo into a buffer of 120,000 bytes (03.17
/// `0x01246B66`) \[C:fw\] and restarts after a larger one \[C:run\], so the part itself must keep it down \[D\]. How
/// the real part does that is not known.
pub const CAMHWA_OPEN_MAX: usize = 29 * 4096;
/// The `camera` section's version: version 2 carries the video mode.
pub const STATE_VERSION: u32 = 2;
/// The camera's section leaf (`camera` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("camera", STATE_VERSION);

/// A CIF RGB888 picture: the least a frame buffer holds.
const CIF_FRAME: usize = 352 * 288 * 3;

/// The bytes of each frame buffer for a `sw × sh` sensor: a CIF RGB888 picture, or the sensor's when larger (921,600
/// for VGA). `const` for the size codes' check below.
const fn frame_bytes(sw: u16, sh: u16) -> usize {
    let sensor = sw as usize * sh as usize * 3;
    if sensor > CIF_FRAME { sensor } else { CIF_FRAME }
}

/// The still buffer beside frame buffers of `frame` bytes: the larger of the two limits.
fn still_bytes(frame: usize) -> usize {
    CAMHWA_JPEG_MAX.max(frame)
}

/// The JPEG format code.
const FMT_JPEG: u8 = 0x36;
/// The 16-bpp YCbCr format code (the video mode).
const FMT_YUV: u8 = 0x34;
/// The HWA's output format register \[D\].
const REG_OUT_FORMAT: usize = 0xC105;
/// The sensor's picture rate \[D\].
const REG_RATE: usize = 0xC100;
/// Night mode's rate: a quarter of the usual one \[D\].
const RATE_NIGHT: u8 = 0x0B;
/// The still's quality: bit 7, and the scale of the quantisation tables in sixteenths \[D\].
const REG_QUALITY: usize = 0xC20D;

/// An accelerator part: what the model answers for the part a board names by its model key
/// (`ngfxe-parts`' `ModelKey("stv0900-3")`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CamPart {
    /// The model key, e.g. `stv0900-3`.
    pub id: &'static str,
    /// Its description.
    pub title: &'static str,
    /// The byte every transfer starts with.
    pub status: u8,
    /// Still data per `1C`.
    pub block_bytes: u32,
}

/// The parts. Status byte: 03.10's status read (`0x01394192`) takes bit 3 set to mean the part whose ROM patches go to
/// the page-4 unit, and clear the page-2 unit that 04.08 always loads (\[C\] for the branch, \[D\] for "v3.x = bit 3
/// clear"). The other seven bits are \[U\] and read 0. Block size: every build arms 4,096 bytes per `1C` (\[C\] for
/// the host, \[S\] as a property of the part).
pub const CAM_PARTS: [CamPart; 1] = [CamPart {
    id: "stv0900-3",
    title: "STV0900 v3.x camera hardware accelerator, UIF mode",
    status: 0x00,
    block_bytes: 4096,
}];

/// The part a model key names.
#[must_use]
pub fn cam_part(id: &str) -> Option<&'static CamPart> {
    CAM_PARTS.iter().find(|p| p.id == id)
}

/// What the transfer on TxDa carries (stored as a `u32`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u32)]
pub enum CamXfer {
    /// None.
    #[default]
    None = 0,
    /// `1B`: the status byte only.
    Status = 1,
    /// A viewfinder frame.
    Frame = 2,
    /// One block of a still.
    Block = 3,
}

impl CamXfer {
    const fn from_u32(v: u32) -> Option<CamXfer> {
        match v {
            0 => Some(CamXfer::None),
            1 => Some(CamXfer::Status),
            2 => Some(CamXfer::Frame),
            3 => Some(CamXfer::Block),
            _ => None,
        }
    }
}

/// Where the transfer's data comes from, saved as "which buffer and where".
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
enum XferData {
    /// No data yet.
    #[default]
    None,
    /// The packed viewfinder frame in `out`, from this offset.
    Out(u32),
    /// The still in `st_img`, from this offset.
    Still(u32),
}

/// How the board builds the camera.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CamConfig {
    /// The accelerator part.
    pub part: CamPart,
    /// The sensor's width in pixels.
    pub sensor_w: u16,
    /// The sensor's height in pixels.
    pub sensor_h: u16,
    /// Machine ticks per second (the board's system clock).
    pub machine_hz: u32,
}

/// The camera accelerator.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct CamHwa {
    part: CamPart,
    scene: Scene,
    sensor_w: u16,
    sensor_h: u16,
    frame_ticks: u32,
    still_ticks: u32,
    attn_ticks: u32,

    powered: bool,

    // The command parser.
    frame: [u8; 4],
    nframe: u8,
    blk_open: bool,
    blk_ctx: u8,
    blk_size: u8,
    blk_fmt: u8,
    blk_regfmt: bool,
    reg: Box<[u8]>,

    // The viewfinder.
    vf_on: bool,
    vf_w: u16,
    vf_h: u16,
    vf_fmt: u8,
    vf_bytes: u32,
    vf_asked: bool,
    vf_ready: bool,
    next_frame_at: u64,

    // The still.
    st_set: bool,
    st_w: u16,
    st_h: u16,
    st_fmt: u8,
    st_taking: bool,
    st_ready_at: u64,
    st_have: bool,
    st_len: u32,
    st_pos: u32,
    st_block_asked: bool,

    // The transfer on TxDa.
    xfer: CamXfer,
    xfer_len: u32,
    xfer_pos: u32,
    xfer_data: XferData,
    xfer_end_is_image_end: bool,

    // The interrupt (TxDa pulled low while idle).
    attn_pending: bool,
    attn_at: u64,

    frames: u32,
    /// Pictures taken of the scene since the build: not state.
    scene_reads: u64,
    rgb: Box<[u8]>,
    out: Box<[u8]>,
    vf_rgb: Box<[u8]>,
    st_img: Box<[u8]>,

    n_cmd: u64,
    n_regw: u64,
    n_unknown_cmd: u64,
    n_ignored_unpowered: u64,
    n_vf_start: u64,
    n_vf_next: u64,
    n_stills: u64,
    n_blocks: u64,
    n_status: u64,
    n_vf_frames: u64,
    n_frames_sent: u64,
    n_vf_restart: u64,
    n_bytes: u64,
    n_attn: u64,
    n_xfer_start: u64,
    n_xfer_abort: u64,
    last_unknown: u8,
}

/// A copy of the camera's timing, viewfinder, still and counters at one moment ([`CamHwa::probe`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CamProbe {
    /// The sensor's frame period, in ticks.
    pub frame_ticks: u32,
    /// The still's exposure, in ticks.
    pub still_ticks: u32,
    /// The end-of-image interrupt's delay, in ticks.
    pub attn_ticks: u32,
    /// The viewfinder is on.
    pub vf_on: bool,
    /// The viewfinder's width.
    pub vf_w: u16,
    /// Its height.
    pub vf_h: u16,
    /// Its format code.
    pub vf_fmt: u8,
    /// Its frame's bytes.
    pub vf_bytes: u32,
    /// A still is set up.
    pub st_set: bool,
    /// The still's width.
    pub st_w: u16,
    /// Its height.
    pub st_h: u16,
    /// Its format code.
    pub st_fmt: u8,
    /// An image waits to be read.
    pub st_have: bool,
    /// The image's length.
    pub st_len: u32,
    /// How much of it was sent.
    pub st_pos: u32,
    /// The counters.
    pub counters: CamCounters,
}

/// The camera's counters, in the `camera` section's order.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct CamCounters {
    /// Command bytes.
    pub n_cmd: u64,
    /// Register writes (`D0 AH AL VV`).
    pub n_regw: u64,
    /// Unknown commands.
    pub n_unknown_cmd: u64,
    /// Command bytes ignored while unpowered.
    pub n_ignored_unpowered: u64,
    /// Viewfinder starts.
    pub n_vf_start: u64,
    /// Viewfinder nexts.
    pub n_vf_next: u64,
    /// Stills.
    pub n_stills: u64,
    /// Still blocks.
    pub n_blocks: u64,
    /// Status requests (`1B`).
    pub n_status: u64,
    /// Viewfinder frames begun.
    pub n_vf_frames: u64,
    /// Frames read whole.
    pub n_frames_sent: u64,
    /// Frame transfers restarted.
    pub n_vf_restart: u64,
    /// Bytes.
    pub n_bytes: u64,
    /// Interrupts.
    pub n_attn: u64,
    /// Transfers started.
    pub n_xfer_start: u64,
    /// Transfers aborted.
    pub n_xfer_abort: u64,
}

/// Bits per pixel of a format code; 0: not a raw format.
const fn fmt_bpp(f: u8) -> u32 {
    match f {
        0x39 | 0x38 | 0x31 | 0x30 => 12,
        0x34 => 16,
        0x35 => 24,
        _ => 0,
    }
}

/// A size code's picture from a `sw × sh` sensor (the module doc lists the codes), fractions rounded down. `None` for a
/// code unknown to that camera, including a fraction of no pixels (a sensor narrower or lower than 4).
const fn size_of(code: u8, sw: u16, sh: u16) -> Option<(u16, u16)> {
    let (w, h) = match code {
        0x2E | 0x26 => (128, 96),
        0x2C | 0x24 => (sw / 2, sh / 2),
        0x2D | 0x25 => (sw / 4, sh / 4),
        0x27 => (sw, sh),
        _ => return None,
    };
    if w == 0 || h == 0 { None } else { Some((w, h)) }
}

// Every size code's picture fits the camera's frame buffers: a fraction of the sensor is no larger than the sensor,
// and 128 × 96 fits a CIF picture. Checked for the CIF and the VGA module.
const _: () = {
    let sensors = [(352u16, 288u16), (640, 480)];
    let mut s = 0;
    while s < sensors.len() {
        let (sw, sh) = sensors[s];
        let buf = frame_bytes(sw, sh);
        let mut code = 0x20;
        while code <= 0x2F {
            if let Some((w, h)) = size_of(code, sw, sh) {
                assert!(w as usize * h as usize * 3 <= buf);
            }
            code += 1;
        }
        s += 1;
    }
};

fn clamp8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// `(a + b) * k / 512`, rounded half away from zero.
fn chroma(a: i32, b: i32, k: i32) -> i32 {
    let v = (a + b) * k;
    if v >= 0 { (v + 256) >> 9 } else { -((-v + 256) >> 9) }
}

/// RGB888 to the wire format; returns the bytes written. 12 bpp is the display's packing, two pixels in three bytes,
/// `(R1<<4|G1) (B1<<4|R2) (G2<<4|B2)` \[D\]. 16 bpp (the video mode) is YCbCr 4:2:2, `Y0 Cb Y1 Cr`: the inverse of
/// the phone's converter over the full range, a pair's chroma their mean \[D\]/\[S\]. 24 bpp is R, G, B \[S\].
fn pack(rgb: &[u8], w: u32, h: u32, bpp: u32, out: &mut [u8]) -> u32 {
    let n = w as usize * h as usize;
    let mut k = 0usize;
    if bpp == 12 {
        let mut i = 0;
        while i + 1 < n {
            let (a, b) = (&rgb[i * 3..i * 3 + 3], &rgb[i * 3 + 3..i * 3 + 6]);
            out[k] = (a[0] & 0xF0) | (a[1] >> 4);
            out[k + 1] = (a[2] & 0xF0) | (b[0] >> 4);
            out[k + 2] = (b[1] & 0xF0) | (b[2] >> 4);
            k += 3;
            i += 2;
        }
    } else if bpp == 16 {
        let mut i = 0;
        while i + 1 < n {
            let (a, b) = (&rgb[i * 3..i * 3 + 3], &rgb[i * 3 + 3..i * 3 + 6]);
            let [ar, ag, ab] = [i32::from(a[0]), i32::from(a[1]), i32::from(a[2])];
            let [br, bg, bb] = [i32::from(b[0]), i32::from(b[1]), i32::from(b[2])];
            // Y = (77 R + 150 G + 29 B) / 256: 0.299, 0.587, 0.114
            let ya = (77 * ar + 150 * ag + 29 * ab + 128) >> 8;
            let yb = (77 * br + 150 * bg + 29 * bb + 128) >> 8;
            // 256 / 2.016 = 127, 256 / 1.609 = 159; halved again for the mean
            out[k] = clamp8(ya);
            out[k + 1] = clamp8(128 + chroma(ab - ya, bb - yb, 127));
            out[k + 2] = clamp8(yb);
            out[k + 3] = clamp8(128 + chroma(ar - ya, br - yb, 159));
            k += 4;
            i += 2;
        }
    } else {
        out[..n * 3].copy_from_slice(&rgb[..n * 3]);
        k = n * 3;
    }
    k as u32
}

impl CamHwa {
    /// Its known-limitations row (`ngfxe-part-camera::camhwa`): the timing is \[S\].
    pub const FIDELITY: Fidelity = Fidelity {
        device: "camhwa",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// A camera: unpowered, the timing from the machine clock, the picture buffers allocated.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a sensor smaller than 2 × 2 or larger than a VGA frame ([`CAMHWA_FRAME_MAX`]), no machine
    /// clock, or a part whose block size is 0 (the block count divides by it).
    pub fn new(cfg: &CamConfig, scene: Scene) -> Result<CamHwa, ResultCode> {
        let (sw, sh) = (cfg.sensor_w, cfg.sensor_h);
        if sw < 2
            || sh < 2
            || cfg.machine_hz == 0
            || cfg.part.block_bytes == 0
            || usize::from(sw) * usize::from(sh) * 3 > CAMHWA_FRAME_MAX
        {
            return Err(ResultCode::ErrInval);
        }
        let hz = cfg.machine_hz;
        let frame = frame_bytes(sw, sh);
        Ok(CamHwa {
            part: cfg.part,
            scene,
            sensor_w: sw,
            sensor_h: sh,
            frame_ticks: hz / 15,     // [S] 15 frames/s
            still_ticks: hz / 10 * 3, // [S] 300 ms
            attn_ticks: hz / 1000,    // [S] 1 ms
            powered: false,
            frame: [0; 4],
            nframe: 0,
            blk_open: false,
            blk_ctx: 0,
            blk_size: 0,
            blk_fmt: 0,
            blk_regfmt: false,
            reg: vec![0u8; CAMHWA_REGS].into_boxed_slice(),
            vf_on: false,
            vf_w: 0,
            vf_h: 0,
            vf_fmt: 0,
            vf_bytes: 0,
            vf_asked: false,
            vf_ready: false,
            next_frame_at: 0,
            st_set: false,
            st_w: 0,
            st_h: 0,
            st_fmt: 0,
            st_taking: false,
            st_ready_at: 0,
            st_have: false,
            st_len: 0,
            st_pos: 0,
            st_block_asked: false,
            xfer: CamXfer::None,
            xfer_len: 0,
            xfer_pos: 0,
            xfer_data: XferData::None,
            xfer_end_is_image_end: false,
            attn_pending: false,
            attn_at: 0,
            frames: 0,
            scene_reads: 0,
            rgb: vec![0u8; frame].into_boxed_slice(),
            out: vec![0u8; frame].into_boxed_slice(),
            vf_rgb: vec![0u8; frame].into_boxed_slice(),
            st_img: vec![0u8; still_bytes(frame)].into_boxed_slice(),
            n_cmd: 0,
            n_regw: 0,
            n_unknown_cmd: 0,
            n_ignored_unpowered: 0,
            n_vf_start: 0,
            n_vf_next: 0,
            n_stills: 0,
            n_blocks: 0,
            n_status: 0,
            n_vf_frames: 0,
            n_frames_sent: 0,
            n_vf_restart: 0,
            n_bytes: 0,
            n_attn: 0,
            n_xfer_start: 0,
            n_xfer_abort: 0,
            last_unknown: 0,
        })
    }
}

/// Which render buffer (`render`'s destination).
#[derive(Copy, Clone)]
enum Buf {
    Out,
    VfRgb,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_formats_and_sizes_are_cs() {
        assert_eq!(
            [fmt_bpp(0x39), fmt_bpp(0x34), fmt_bpp(0x35), fmt_bpp(0x36)],
            [12, 16, 24, 0]
        );
        // the CIF module's codes, and its quarter (no CIF build asks for it)
        assert_eq!(size_of(0x2E, 352, 288), Some((128, 96)));
        assert_eq!(size_of(0x24, 352, 288), Some((176, 144)));
        assert_eq!(size_of(0x27, 352, 288), Some((352, 288)));
        assert_eq!(size_of(0x25, 352, 288), Some((88, 72)));
        // the VGA module's: the 3220's size table (03.30 0x017AB960, 04.94 0x017D15F8)
        assert_eq!(size_of(0x27, 640, 480), Some((640, 480)));
        assert_eq!(size_of(0x2C, 640, 480), Some((320, 240)));
        assert_eq!(size_of(0x2D, 640, 480), Some((160, 120)));
        assert_eq!(size_of(0x26, 640, 480), Some((128, 96)));
        assert_eq!(size_of(0x28, 640, 480), None);
        // a fraction of no pixels is no picture
        assert_eq!(size_of(0x25, 3, 3), None);
        assert_eq!(size_of(0x24, 3, 3), Some((1, 1)));
        assert_eq!(chroma(-3, -2, 127), -1); // -635/512 = -1.24 -> -1
        assert_eq!(chroma(2, 2, 159), 1); // 636/512 = 1.24 -> 1
        assert_eq!(cam_part("stv0900-3").map(|p| p.block_bytes), Some(4096));
    }
}
