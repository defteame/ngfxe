// SPDX-License-Identifier: MPL-2.0

//! The 7610's camera module (Nokia's 4858045): a sensor with its own JPEG coder, its pictures sent on the chip's serial
//! camera port and its registers on an I²C bus. Its driver names the maker "TSB" and the model "M-X" \[C:fw: 4.0421.4's
//! `camxpdd.pdd`, `0x503E4F00`–`0x503E4F18`\]; the part's own number is not on record \[U\].
//!
//! What the driver does with it \[C:fw: `camxpdd.pdd`\]:
//!
//! - The part answers I²C address `0x3C`. A write names a register, then fills it and the ones after it. A read names
//!   its register in a write that a stop ends, then reads from there on: the part keeps the register across the stop
//!   (`0x503E3DE4`).
//! - Register `0x01` is the part's identity, read once at power-up. The driver takes every value; it chooses its tables
//!   by it, the first to `0x52` and the second above (`0x503E22DC`). [`IDENTITY`] is the model's.
//! - Register `0x04` names the picture: bit 6 the JPEG coder, bits 2–0 the size ([`size`]), bits 5–4 how much of the
//!   sensor is the full one ([`full`]). Every value the driver writes there has them at 2 (its tables from
//!   `0x503E5574`). The 7710's driver leaves them at 0 for every size and for the JPEG format its camera server uses, 2
//!   for its other one, and lets five pictures pass when it changes them \[C:fw: 4.10.0's `campdd.pdd`, the start values
//!   at `0x502E0104`, the formats at `0x502E1154`, `0x502DE5B8`\]. The register is 0 at the start, a value neither
//!   driver writes, and the model gives pictures once it is another \[S\].
//! - A picture is a header of [`HEADER`] bytes, then the pixels, two bytes each, or the JPEG coder's stream (`0x503E36BC`,
//!   the lengths the driver wants: [`HEADER`] + width × height × 2). The header's bytes 1 to 3 count the pictures, seven
//!   bits a byte, the lowest first (`0x503E375C`); the model's other header bytes are 0 \[S\].
//! - After a JPEG picture the driver reads registers `0xF6`–`0xFA` in one read (`0x503E3780`): the stream's length in
//!   the first three, the highest byte first, and in `0xFA` two bits that must both be set.
//! - The JPEG stream comes with `0xA5` after each `00` the driver's scan takes for the end of a marker's escape, and
//!   with `0xA5` filling its last word (`0x503E3BB8`, [`stuffed`]).
//! - Registers `0xE4`–`0xE6` take one of the driver's formats, its pixels `0xA5`, `0xA5` and bit 7 of `0xE6` set: a test
//!   picture \[S\], whose two bytes the model repeats.
//! - Register `0xE0`'s bits 5–0 are the zoom's step: the driver has a list of the percentages the steps give for each
//!   size (from `0x503E5C78`) and writes the place in it of the one asked for (`0x503E2044`). Each list is a power of
//!   two every twenty steps, to within 1.2 % (2.6 % at 128 × 96), and ends where the picture's pixels are the sensor's
//!   own ([`magnified`]). The 7710's lists are the same and end at 960 lines, not 864 (from `0x502E062C`); its last
//!   three steps at 128 × 96 go beyond the power of two, to 1000 % where it is 888 %.
//! - The night setting writes registers `0x1D`, `0x58`, `0x5A` and `0x8C` (`0x503E5548`; `0x503E5558` at the smaller
//!   sizes; back again from `0x503E5564`). `0x1D`'s bits 5–0 go from 0 to 3, or to 2 at the smaller sizes: the
//!   pictures' times an exposure goes on for beyond its own \[D: the 6600's driver, with the setting on, waits four
//!   times as long for a picture\].
//! - The 7710's driver has no night setting. At the start of any pictures but a film's (`0x502DD648`) it writes the 3
//!   and sets bit 6 of register `0x48`, which the 7610's leaves at 0 (its start tables' `0x88` and `0x8D`). With that
//!   bit the pictures take only as long as the scene's light asks for, up to `0x1D`'s times \[D: the part's own sheet
//!   is not on record, but the maker's TCM8240MD has the same registers: `0x1D` "F_COUNT", `0x48` bit 6 "F_AUTO_SW",
//!   the light control's own choice of it, and `0x58` bits 7–4 "LSESLIM", the longest exposure, which has to be
//!   shorter than a picture's time, W: its data sheet Ver. 1.2, pages 7 and 8, and its application note of 14 December
//!   2004, pages 1 and 2; both drivers' pairs keep to that: 3 with 1/4 s or 4/20 s, 2 with 4/20 s, 0 with 1/20 s\].
//!   `0x58` and the registers beside it are the light control's own; the model stores them.
//!
//! The model is the register file, the sizes, the header and the two kinds of payload: the scene in front of the lens
//! ([`Scene`]), drawn at the size asked for (the middle of it where that is not 4:3 or the zoom is on), brighter with
//! the longer exposure ([`crate::exposure`]), as U, Y, V, Y for two pixels \[S: the TCM8100MD's order\] or as a
//! baseline JPEG ([`crate::jpeg`]) at a quality register `0xE9` chooses \[S: the driver raises it by one after a stream
//! too long for its buffer, `0x503E3860`\]. White balance and the other registers are stored and read back, with no
//! effect on the picture \[S\]. At the usual exposure the pictures follow each other at 15 a second \[C: the system
//! module chapter, "YUV VGA or 1Mp JPEG encoded images at 15fps"; S for the smaller sizes\].

use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::{Effects, Fidelity, Rung};
use ngfxe_emu_state::Visit;

use crate::exposure::Exposure;
use crate::jpeg::{self, Layout};
use crate::scene::{Part, Scene};

/// The model's name, as a board's part gives it (`ngfxe_desc::CameraModulePart::sensor`): the driver's for it.
pub const NAME: &str = "M-X";
/// Its I²C address \[C:fw\].
pub const ADDRESS: u8 = 0x3C;
/// The 7610's full picture \[C: the system module chapter, "1M Pixel (1152 x 864 pixels)"; C:fw the size the driver's
/// JPEG format names\].
pub const FULL: (u32, u32) = (1152, 864);
/// The 7710's full picture, all of the sensor \[C:fw: its camera server has the JPEG decoder take a window of this size
/// out of the module's stream (`0x502C9D14`), and the decoder refuses a stream that is smaller (`0x502D29EA`); its
/// driver's zooms end at 960 lines; D: the maker's TCM8240MD has the same register with "4VGA(1280x960)" for bits 5–4
/// at 0, W: its application note of 14 December 2004, page 2; Nokia's troubleshooting guide for the phone names 1152 x
/// 864, which its own software can't take\].
pub const WHOLE: (u32, u32) = (1280, 960);
/// Its registers: one byte's worth of numbers.
pub const REGS: usize = 0x100;
/// What its identity register reads: the highest value the driver's first table takes \[S: no unit's is on record\].
pub const IDENTITY: u8 = 0x52;
/// A picture's header in bytes \[C:fw\].
pub const HEADER: usize = 44;
/// The byte the part puts after an escaped `00` and in a stream's last word \[C:fw: the driver drops it\].
pub const FILL: u8 = 0xA5;
/// The pictures it gives a second \[C\].
pub const FRAMES_PER_SECOND: u32 = 15;
/// The longest picture the driver takes, its buffer's bytes \[C:fw: its JPEG format's\].
pub const LONGEST: usize = 0xE_D82C;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The part's section leaf (`wd2.tsb_mx` on the 7610's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tsb_mx", STATE_VERSION);

/// The registers the model reads or sets.
pub mod reg {
    /// The part's identity \[C:fw\].
    pub const ID: usize = 0x01;
    /// The picture: the JPEG coder, the output and the size \[C:fw\].
    pub const PICTURE: usize = 0x04;
    /// The night setting's longer exposure, in bits 5–0 \[C:fw; D for the meaning\].
    pub const EXPOSURE: usize = 0x1D;
    /// The light control's switches: bit 6 lets it choose how much of [`EXPOSURE`] to take \[C:fw; D for the
    /// meaning\].
    pub const LIGHT: usize = 0x48;
    /// The zoom's step, in bits 5–0 \[C:fw\].
    pub const ZOOM: usize = 0xE0;
    /// The test picture's first byte \[S\].
    pub const TEST_FIRST: usize = 0xE4;
    /// The test picture's second byte \[S\].
    pub const TEST_SECOND: usize = 0xE5;
    /// The test picture's switch, bit 7 \[S\].
    pub const TEST: usize = 0xE6;
    /// The JPEG coder's step: 1 at power-up, raised by one by the driver after a stream too long \[C:fw\].
    pub const QUALITY: usize = 0xE9;
    /// The JPEG stream's length, its highest byte, then the next two \[C:fw\].
    pub const LENGTH: usize = 0xF6;
    /// The JPEG stream's state: bits 7 and 6 \[C:fw\].
    pub const STATE: usize = 0xFA;
}

/// [`reg::PICTURE`]'s bit for the JPEG coder \[C:fw\].
const JPEG: u8 = 0x40;
/// [`reg::PICTURE`]'s bits for how much of the sensor a full picture is \[C:fw\].
const FULL_PICTURE: u8 = 0x30;
/// [`reg::LIGHT`]'s bit for pictures only as long as the light asks for \[D\].
const AS_LIGHT_ASKS: u8 = 0x40;
/// [`reg::TEST`]'s bit for the test picture \[S\].
const TEST_PICTURE: u8 = 0x80;
/// [`reg::STATE`]'s two bits: the stream whole (bit 7, clear after one too long for the buffer \[C:fw: the driver then
/// raises [`reg::QUALITY`]\]) and ready (bit 6) \[S for the names\].
const STREAM_WHOLE: u8 = 0x80;
/// See [`STREAM_WHOLE`].
const STREAM_READY: u8 = 0x40;

/// The full picture that `picture`, a value of [`reg::PICTURE`], names: [`WHOLE`] with bits 5–4 at 0, else [`FULL`]
/// \[C:fw for 0 and 2, S for 1 and 3, which no driver writes\].
#[must_use]
pub const fn full(picture: u8) -> (u32, u32) {
    if picture != 0 && picture & FULL_PICTURE == 0 {
        WHOLE
    } else {
        FULL
    }
}

/// The size `picture`, a value of [`reg::PICTURE`], names in its bits 2–0, as the driver's formats pair them with their
/// lengths \[C:fw: its tables from `0x503E5574` and `0x503E57F4`, each length [`HEADER`] + width × height × 2\].
/// `None` for 7.
#[must_use]
pub const fn size(picture: u8) -> Option<(u32, u32)> {
    Some(match picture & 7 {
        0 => full(picture),
        1 => (640, 480),
        2 => (320, 240),
        3 => (160, 120),
        4 => (128, 96),
        5 => (352, 288),
        6 => (176, 144),
        _ => return None,
    })
}

/// The size at which the scene is drawn for a picture `h` lines high with the zoom at `step`, whose middle the picture
/// then is: 4:3, larger by a power of two every twenty steps, never higher than `most`, the full picture's lines
/// \[C:fw: the driver's lists of percentages, by this formula within 1.2 %, 2.6 % at 128 × 96\].
#[must_use]
pub const fn magnified(h: u32, step: u8, most: u32) -> (u32, u32) {
    // 2^(k / 20) in 16 fractional bits
    const PART: [u32; 20] = [
        65_536, 67_847, 70_240, 72_717, 75_281, 77_936, 80_684, 83_530, 86_475, 89_525, 92_682, 95_950, 99_334,
        102_837, 106_464, 110_218, 114_105, 118_129, 122_295, 126_607,
    ];
    let step = step as usize & 0x3F;
    let lines = ((h as u64 * PART[step % 20] as u64) << (step / 20)) >> 16;
    let lines = if lines > most as u64 { most } else { lines as u32 };
    (lines * 4 / 3, lines)
}

/// What a picture's payload is.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Format {
    /// U, Y, V, Y for two pixels.
    Yuv422,
    /// The JPEG coder's stream.
    Jpeg,
}

/// The quality the coder takes at step `step` ([`reg::QUALITY`]) \[S\].
const fn quality(step: u8) -> u32 {
    match step {
        2 => 70,
        3 => 55,
        4 => 40,
        _ => 85,
    }
}

/// The part. Its scene is the host's, not state: a restore keeps the one there.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct TsbMx {
    /// The registers as written, and those the part sets.
    #[state]
    reg: [u8; REGS],
    /// Powered and enabled.
    #[state]
    on: bool,
    /// The register the next byte reads or writes.
    #[state]
    at: u8,
    /// A write has named its register.
    #[state]
    named: bool,
    /// Pictures whose time has passed since the build: the header's count and the test card's time.
    #[state]
    frames: u32,
    /// What is in front of the lens.
    #[skip(input)]
    scene: Scene,
    /// Pictures taken of the scene since the build.
    #[skip(transient)]
    scene_reads: u64,
}

impl TsbMx {
    /// Its known-limitations row (`ngfxe-part-camera::tsb-mx`): most registers have no effect on the picture.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "tsb-mx",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The part switched off, `scene` in front of it.
    #[must_use]
    pub fn new(scene: Scene) -> TsbMx {
        TsbMx {
            reg: TsbMx::RESET,
            on: false,
            at: 0,
            named: false,
            frames: 0,
            scene,
            scene_reads: 0,
        }
    }

    /// The registers as it starts: its identity, the coder's first step, the rest 0 \[S\].
    const RESET: [u8; REGS] = {
        let mut r = [0; REGS];
        r[reg::ID] = IDENTITY;
        r[reg::QUALITY] = 1;
        r
    };

    /// Its enable: high starts it, its registers as it starts.
    pub fn enable(&mut self, high: bool) {
        if high && !self.on {
            self.reg = TsbMx::RESET;
            self.named = false;
            self.at = 0;
        }
        self.on = high;
    }

    /// Whether it is on.
    #[must_use]
    pub const fn on(&self) -> bool {
        self.on
    }

    /// A register as it stands.
    #[must_use]
    pub fn register(&self, r: u8) -> u8 {
        self.reg.get(usize::from(r)).copied().unwrap_or(0)
    }

    /// Its full picture, as the driver names it.
    #[must_use]
    pub const fn full(&self) -> (u32, u32) {
        full(self.reg[reg::PICTURE])
    }

    /// The picture it is giving, its size and payload; `None` while it is off, no picture is named or its size is one it
    /// has not.
    #[must_use]
    pub const fn picture(&self) -> Option<((u32, u32), Format)> {
        let r = self.reg[reg::PICTURE];
        if !self.on || r == 0 {
            return None;
        }
        let format = if r & JPEG != 0 { Format::Jpeg } else { Format::Yuv422 };
        match size(r) {
            Some(s) => Some((s, format)),
            None => None,
        }
    }

    /// How long it exposes.
    #[must_use]
    pub const fn exposure(&self) -> Exposure {
        match self.reg[reg::EXPOSURE] & 0x3F {
            0 => Exposure::Usual,
            // the maker's TCM8210MD goes to 15 pictures' times [W: its Ver. 2.07, page 1]
            n if n < 15 => Exposure::Long(n as u32 + 1),
            _ => Exposure::Long(15),
        }
    }

    /// The times of a usual picture that the next one takes: [`TsbMx::exposure`]'s, or with [`reg::LIGHT`]'s bit 6 no
    /// more of them than the scene's light asks for.
    #[must_use]
    pub fn periods(&self) -> u32 {
        /// The light is a mean, which a picture this much smaller has too.
        const SMALLER: u32 = 8;
        let exposure = self.exposure();
        match self.picture() {
            Some(((w, h), _)) if exposure != Exposure::Usual && self.reg[reg::LIGHT] & AS_LIGHT_ASKS != 0 => {
                exposure.taken(&self.seen(w / SMALLER, h / SMALLER))
            }
            _ => exposure.periods(),
        }
    }

    /// The pictures it gives a second at the usual exposure.
    #[must_use]
    pub const fn frames_per_second(&self) -> u32 {
        FRAMES_PER_SECOND
    }

    /// A picture's time has passed, whether anyone took it or not.
    pub const fn pass_frame(&mut self) {
        self.frames = self.frames.wrapping_add(1);
    }

    /// The picture as the port receives it, its bytes in the order sent: the header, then the pixels or the stream,
    /// filled to a whole word. A JPEG picture sets the stream's length and state. Empty while it gives none.
    pub fn frame(&mut self) -> Vec<u8> {
        let Some(((w, h), format)) = self.picture() else {
            return Vec::new();
        };
        let n = self.frames;
        let mut out = vec![0u8; HEADER];
        out[1..4].copy_from_slice(&[(n & 0x7F) as u8, ((n >> 7) & 0x7F) as u8, ((n >> 14) & 0x7F) as u8]);
        if self.reg[reg::TEST] & TEST_PICTURE != 0 && format == Format::Yuv422 {
            let pair = [self.reg[reg::TEST_FIRST], self.reg[reg::TEST_SECOND]];
            out.extend(pair.iter().copied().cycle().take(w as usize * h as usize * 2));
            return out;
        }
        let mut rgb = self.seen(w, h);
        self.exposure().expose(&mut rgb);
        self.scene_reads = self.scene_reads.wrapping_add(1);
        match format {
            Format::Yuv422 => yuv422(&rgb, &mut out),
            Format::Jpeg => self.jpeg(&rgb, w, h, &mut out),
        }
        out
    }

    /// What its registers say of the last stream: its length, the highest byte first, and its state.
    #[must_use]
    pub const fn told(&self) -> [u8; 4] {
        let r = &self.reg;
        [r[reg::LENGTH], r[reg::LENGTH + 1], r[reg::LENGTH + 2], r[reg::STATE]]
    }

    /// Makes its registers say `told` of the last stream, for a port that takes a picture while it is sent.
    pub const fn tell(&mut self, told: [u8; 4]) {
        [
            self.reg[reg::LENGTH],
            self.reg[reg::LENGTH + 1],
            self.reg[reg::LENGTH + 2],
            self.reg[reg::STATE],
        ] = told;
    }

    /// The JPEG coder: the stream of `rgb` (`w` × `h`) after the header in `out`, its length and state told.
    fn jpeg(&mut self, rgb: &[u8], w: u32, h: u32, out: &mut Vec<u8>) {
        let mut stream = vec![0u8; LONGEST];
        let len = jpeg::encode(rgb, w, h, quality(self.reg[reg::QUALITY]), Layout::Quarter, &mut stream);
        let start = out.len();
        stuffed(&stream[..len], out);
        if len == 0 || out.len() > LONGEST {
            // too long for the driver's buffer: no stream, and the state says so
            out.truncate(start);
            self.reg[reg::LENGTH..reg::LENGTH + 3].copy_from_slice(&[0; 3]);
            self.reg[reg::STATE] = STREAM_READY;
            return;
        }
        let n = len as u32;
        self.reg[reg::LENGTH..reg::LENGTH + 3].copy_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8]);
        self.reg[reg::STATE] = STREAM_WHOLE | STREAM_READY;
    }

    /// The scene through the lens at `w × h` (RGB888): the middle of the 4:3 scene as high as the picture, or larger by
    /// the zoom ([`magnified`]). None of [`size`]'s is wider than 4:3.
    fn seen(&self, w: u32, h: u32) -> Vec<u8> {
        let whole = magnified(h, self.reg[reg::ZOOM], self.full().1);
        let mut out = vec![0u8; (w * h * 3) as usize];
        self.scene
            .render_part(self.frames, whole, Part::middle(whole, w, h), &mut out);
        out
    }

    /// The scene as the next picture would show it at `w × h` into `rgb` (RGB888), for a host's preview.
    pub fn preview(&self, w: u32, h: u32, rgb: &mut [u8]) {
        self.scene.render(self.frames, w, h, rgb);
    }

    /// Puts `scene` in front of the lens: the next picture is of it.
    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
    }

    /// Pictures taken of the scene since the build: it tells that a live scene's frame was read. Not state.
    #[must_use]
    pub const fn scene_reads(&self) -> u64 {
        self.scene_reads
    }

    /// The part's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(
            f,
            "tsb-mx: {}, {} picture(s) passed, {} taken, scene {}",
            if self.on { "on" } else { "off" },
            self.frames,
            self.scene_reads,
            self.scene.name()
        )?;
        match self.picture() {
            Some(((w, h), format)) => writeln!(f, ", giving {w}x{h} {format:?}"),
            None => writeln!(f, ", giving none"),
        }
    }
}

/// Whether a register is the part's own to set: the identity and the stream's length and state \[S\].
const fn read_only(r: usize) -> bool {
    r == reg::ID || (r >= reg::LENGTH && r < reg::LENGTH + 3) || r == reg::STATE
}

impl I2cTarget for TsbMx {
    fn addressed(&mut self, address: u8, read: bool, _: &mut Effects) -> bool {
        if !read {
            self.named = false;
        }
        self.on && address == ADDRESS
    }

    fn written(&mut self, byte: u8, _: &mut Effects) -> bool {
        if self.named {
            let i = usize::from(self.at);
            if !read_only(i) {
                self.reg[i] = byte;
            }
            self.at = self.at.wrapping_add(1);
        } else {
            self.at = byte;
            self.named = true;
        }
        true
    }

    fn read(&mut self) -> u8 {
        let v = self.register(self.at);
        self.at = self.at.wrapping_add(1);
        v
    }
}

/// Whether a `00` after `p2` and `p1` is one the driver's scan takes for an escape's end, the byte after it dropped
/// where it is [`FILL`] \[C:fw: `0x503E3BB8`: `p1` not 0 and `p2 | p1 | p1 << 8` one less than a power of two; `FF 00`
/// is one, and so are a few others such as `FE 01 00`\].
#[must_use]
pub const fn escape(p2: u8, p1: u8) -> bool {
    let q = p2 as u32 | p1 as u32 | (p1 as u32) << 8;
    p1 != 0 && (q + 1) & q == 0
}

/// JPEG stream `jpeg` as the part sends it, after what is in `out`: [`FILL`] after each `00` that is an escape's end by
/// the driver's scan ([`escape`]), counted on the bytes sent, the fills among them, and [`FILL`] to the end of the last
/// word. The driver's scan takes the fills out and finds `jpeg`'s length again \[C:fw\].
pub fn stuffed(jpeg: &[u8], out: &mut Vec<u8>) {
    let start = out.len();
    let (mut p2, mut p1) = (0u8, 0u8);
    for &b in jpeg {
        out.push(b);
        let fill = b == 0 && escape(p2, p1);
        (p2, p1) = (p1, b);
        if fill {
            out.push(FILL);
            (p2, p1) = (p1, FILL);
        }
    }
    while !(out.len() - start).is_multiple_of(4) {
        out.push(FILL);
    }
}

/// A pixel's Y, Cb and Cr, BT.601 at full range, in 16 fractional bits rounded to the nearest.
const fn ycc(p: [i32; 3]) -> [i32; 3] {
    let [r, g, b] = p;
    [
        (19_595 * r + 38_470 * g + 7_471 * b + 32_768) >> 16,
        ((-11_059 * r - 21_709 * g + 32_768 * b + 32_768) >> 16) + 128,
        ((32_768 * r - 27_439 * g - 5_329 * b + 32_768) >> 16) + 128,
    ]
}

/// U, Y, V, Y for each two pixels of `rgb`, their chroma the two's mean, after what is in `out`.
fn yuv422(rgb: &[u8], out: &mut Vec<u8>) {
    let px = |p: &[u8]| [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])];
    let byte = |v: i32| v.clamp(0, 255) as u8;
    for two in rgb.chunks_exact(6) {
        let (a, b) = (ycc(px(&two[..3])), ycc(px(&two[3..])));
        out.extend([
            byte((a[1] + b[1] + 1) >> 1),
            byte(a[0]),
            byte((a[2] + b[2] + 1) >> 1),
            byte(b[0]),
        ]);
    }
}
