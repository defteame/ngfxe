// SPDX-License-Identifier: MPL-2.0

//! The TCM8100MD, Toshiba's VGA camera module (the TIKU EDGE boards', the 6600's and the 9500's camera): a sensor that
//! gives whole pictures on a serial camera port, or on eight parallel lines, its registers on an I²C bus.
//!
//! What the firmware does with it \[C:fw: the 6230's 05.50, its driver at `0x24B24`–`0x25600`\]:
//!
//! - The part answers I²C address `0x3C` (`0x78` written, `0x79` read). Register `0x01`'s low four bits read 2, or the
//!   driver takes the sensor for absent. A write sets a register; a read names it in a write first.
//! - The picture is chosen by register `0x03`: bit 7 holds the output off, bits 5–2 the size, bits 1–0 the format
//!   ([`size`], [`Format`]). The driver writes it whole to start a picture.
//! - Register `0x1C` bit 2 puts a test picture in the sensor's place, whose bytes registers `0x1D` and `0x1E` give: the
//!   interface's self-test asks for `0xA5` in every one.
//! - A picture has one line more than its size says (`0x25506`: width × (height + 1)); the driver uses the lines from
//!   the first and none of the last, but for a raw picture's, which tells the exposure and the gain ([`told`]).
//! - In the YUV format the four bytes of two pixels come in the order U, Y, V, Y: the port's word holds the first
//!   in its top byte, and the driver's JPEG input takes bytes 2, 3, 0, 1 of the word in memory as Y, U, Y, V
//!   (`0x417B4`).
//!
//! What the 6600's does \[C:fw: 5.53.0's `campdd.pdd`, its fields' tables at `0x503E20E4` and `0x503E21C0`\]: it
//! writes `0x40` to register `0x1F`, reads every register, lays the picture's fields over that copy and writes the
//! registers that differ. Three things are not as on the 6230 ([`Module`]):
//!
//! - it sets register `0x03`'s bit 7 with every picture it takes (`0x00804003` in the table), so there the bit does not
//!   hold the pictures off \[D\];
//! - it has a second code for three of the sizes, chosen by the zoom (`0x503E21E8`): the middle of the picture at twice
//!   the scale ([`zoomed`]) \[D\];
//! - register `0x02`'s bit 7, which it sets for every picture, asks for 15 a second and not 30 \[W: the sheet below;
//!   D: the driver waits 70 ms for a picture, `0x503E1388`\].
//!
//! What the 9500's does \[C:fw: 05.22's `CamPdd.pdd`, its fields' order at `0x501093B4`\]: it starts the module as the
//! 6600's does (`0x501099A4`), and its fields, sizes, zoomed ones too, formats, test picture and rate are in the same
//! registers. Its module is on eight parallel lines, so it takes every picture with register `0x03`'s bit 7 clear, and
//! a picture has the lines its size says and no more (`0x5010A648`).
//!
//! No data sheet of the part is public. The same maker's TCM8210MD has one (its Ver. 2.07 of June 2003, page 8): the
//! same address, the reset and sleep in register `0x1F`, in registers `0x02` and `0x03` the same bits, and every size
//! code but 7 the same, named full or zoomed as here. Bit 7 of `0x03` is there "DOUTSW", the switch of its
//! parallel output: 0 on, 1 off, 1 after a reset \[W\].
//!
//! The phones' night setting is register `0x04`'s bits 5–4 at 1 \[C:fw: the 6230's list at `0x744B30`, the 6600's at
//! `0x503E2454`\], "ESRLSW" on the sheet's page 8: 0 a short exposure, 1 a long one, 2 and 3 an extra long one \[W\]. A
//! picture of a long exposure takes several pictures' times (its page 15): [`NIGHT`]'s. With it the drivers change
//! registers `0x4A`, `0x52` and `0x60`, whose meaning is not known \[U\].
//!
//! The model is the register file, the sizes and formats the driver uses, and the pictures: the scene in front of the
//! lens ([`Scene`]), rendered at the sensor's 640 × 480, cut and scaled to the size asked for, and brighter with the
//! long exposure ([`crate::exposure`]). White balance, the colour effects and the other registers are stored and read
//! back, with no effect on the picture \[S\]. The colours are BT.601's at full range, as a JPEG file has them \[S: the
//! driver hands the bytes to its JPEG encoder as they come\]. The pictures follow each other at
//! [`Tcm8100::frames_per_second`], a long exposure's as many times slower as it is longer.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::{Effects, Fidelity, Rung};
use ngfxe_emu_state::Visit;

use crate::exposure::{Exposure, ONE};
use crate::scene::{Scene, fit};

/// The sensor's name, as a board's part gives it (`ngfxe_desc::CameraModulePart::sensor`).
pub const NAME: &str = "TCM8100MD";
/// Its I²C address \[C:fw\].
pub const ADDRESS: u8 = 0x3C;
/// The sensor's picture.
pub const FULL: (u32, u32) = (640, 480);
/// Its registers: the driver takes numbers to `0x9F` \[C:fw: `0x2541E`\].
pub const REGS: usize = 0xA0;

/// The long exposure of the night setting: four pictures' times \[C:fw: with it the 6600's driver waits for a picture
/// four times as long, `0x503E13CC`; S: the 6230's module likewise\].
pub const NIGHT: Exposure = Exposure::Long(4);

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The sensor's section leaf (`tiku.tcm8100` on the TIKU node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("tcm8100", STATE_VERSION);

/// The registers the model reads.
pub mod reg {
    /// The part's identity: 2 in the low four bits \[C:fw\], all the drivers ask for; 0 in the others \[S\], unless the
    /// board knows its module's whole ([`super::Tcm8100::identified`]).
    pub const ID: usize = 0x01;
    /// The pictures' rate, in bit 7 (not [`super::Module::M4858009`]'s); the flicker's.
    pub const RATE: usize = 0x02;
    /// The picture: the output's switch, the size, the format.
    pub const PICTURE: usize = 0x03;
    /// The exposure, in bits 5–4.
    pub const EXPOSURE: usize = 0x04;
    /// The test picture's switch.
    pub const TEST: usize = 0x1C;
    /// The test picture's byte.
    pub const TEST_BYTE: usize = 0x1D;
}

/// [`reg::ID`] where the board does not know better.
const IDENTITY: u8 = 0x02;
/// [`reg::PICTURE`]'s bit that holds the output off, but on [`Module::M4858025`].
const OUTPUT_OFF: u8 = 0x80;
/// [`reg::PICTURE`]'s size code that no driver writes: [`Module::M4858025`]'s before a picture is named \[S\].
const NO_SIZE: u8 = 0xE << 2;
/// [`reg::RATE`]'s bit for 15 pictures a second.
const SLOW: u8 = 0x80;
/// [`reg::EXPOSURE`]'s bits for a long exposure and an extra long one.
const LONG: u8 = 0x30;
/// [`reg::TEST`]'s bit for the test picture.
const TEST_PICTURE: u8 = 0x04;

/// What a pixel comes as: [`reg::PICTURE`]'s bits 1–0, two bytes a pixel in each \[C:fw: the driver's format table\].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Format {
    /// U, Y, V, Y for two pixels.
    Yuv422,
    /// RGB 5:6:5, the high byte first.
    Rgb565,
    /// The sensor's cells as they are, ten bits each in two bytes, one colour a cell ([`cell`]).
    Raw,
}

/// Which module it is, by Nokia's part number: the drivers read say different things of [`reg::PICTURE`]'s bit 7.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Module {
    /// 4858009, the 6230's: its driver sets the bit while it prepares the sensor and starts a picture without it, so
    /// the bit holds the output off, from the reset on \[C:fw; W: the reset\].
    M4858009,
    /// 4858025, the 6600's: its driver takes every picture with the bit set. The sensor gives pictures once the driver
    /// has named one; what it gives before that is not known \[S: nothing\].
    M4858025,
    /// 4858041, the 9500's: on eight parallel lines, which the bit switches off, from the reset on \[C:fw; W: the
    /// reset\].
    M4858041,
}

impl Module {
    /// Whether [`reg::PICTURE`]'s bit 7 holds the output off.
    const fn switched(self) -> bool {
        !matches!(self, Module::M4858025)
    }

    /// Whether [`reg::RATE`]'s bit 7 asks for 15 pictures a second.
    const fn slows(self) -> bool {
        !matches!(self, Module::M4858009)
    }

    /// The lines after a picture's own: one on the serial port.
    const fn lines_after(self) -> usize {
        match self {
            Module::M4858009 | Module::M4858025 => 1,
            Module::M4858041 => 0,
        }
    }
}

/// The size [`reg::PICTURE`]'s bits 5–2 name, as the drivers' tables pair them \[C:fw: the 6230's `0x744AD3` and
/// `0x744B7E`; the 6600's `0x503E20E4`, the [`zoomed`] codes' `0x503E21E8`\]. `None` for a code they have not.
#[must_use]
pub const fn size(code: u8) -> Option<(u32, u32)> {
    Some(match code {
        // 0xF: the raw picture, at the full size
        0x0 | 0xF => FULL,
        0x1 | 0x2 => (320, 240),
        0x3 | 0x4 => (160, 120),
        0x6 => (176, 144),
        0x7 => (352, 288),
        0x8 | 0x9 => (128, 96),
        _ => return None,
    })
}

/// Whether a size's code is the one for the picture's middle at twice the scale.
#[must_use]
pub const fn zoomed(code: u8) -> bool {
    matches!(code, 0x2 | 0x4 | 0x9)
}

/// The sensor. Its scene is the host's, not state: a restore keeps the one there.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct Tcm8100 {
    /// The module: fitted, not state.
    #[skip(wiring)]
    module: Module,
    /// What its identity register reads: the part's, not state.
    #[skip(wiring)]
    identity: u8,
    /// The registers as written.
    #[state]
    reg: [u8; REGS],
    /// Out of shutdown.
    #[state]
    on: bool,
    /// The register the next byte reads or writes; none named yet in this write.
    #[state]
    at: u8,
    /// A write has named its register.
    #[state]
    named: bool,
    /// Pictures finished since the build, the test card's time.
    #[state]
    frames: u32,
    /// What is in front of the lens.
    #[skip(input)]
    scene: Scene,
    /// Pictures taken of the scene since the build.
    #[skip(transient)]
    scene_reads: u64,
}

impl Tcm8100 {
    /// Its known-limitations row (`ngfxe-part-camera::tcm8100`): most registers have no effect on the picture.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "tcm8100",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The sensor of `module` in shutdown, `scene` in front of it.
    #[must_use]
    pub const fn new(module: Module, scene: Scene) -> Tcm8100 {
        Tcm8100 {
            module,
            identity: IDENTITY,
            reg: Tcm8100::reset(module, IDENTITY),
            on: false,
            at: 0,
            named: false,
            frames: 0,
            scene,
            scene_reads: 0,
        }
    }

    /// The same sensor, its identity register read whole on a unit: `identity`.
    #[must_use]
    pub const fn identified(mut self, identity: u8) -> Tcm8100 {
        self.identity = identity;
        self.reg[reg::ID] = identity;
        self
    }

    /// The registers out of shutdown: the identity, and no picture until the driver names one \[S\].
    const fn reset(module: Module, identity: u8) -> [u8; REGS] {
        let mut r = [0; REGS];
        r[reg::ID] = identity;
        r[reg::PICTURE] = if module.switched() { OUTPUT_OFF } else { NO_SIZE };
        r
    }

    /// The shutdown line: high takes the sensor out of shutdown, its registers as they start.
    pub const fn shutdown(&mut self, high: bool) {
        if high && !self.on {
            self.reg = Tcm8100::reset(self.module, self.identity);
            self.named = false;
        }
        self.on = high;
    }

    /// Whether it is out of shutdown.
    #[must_use]
    pub const fn on(&self) -> bool {
        self.on
    }

    /// A register as it stands.
    #[must_use]
    pub fn register(&self, r: u8) -> u8 {
        self.reg.get(usize::from(r)).copied().unwrap_or(0)
    }

    /// The picture it is giving, its size and format; `None` in shutdown, with the output off or at a size it has not.
    #[must_use]
    pub const fn picture(&self) -> Option<((u32, u32), Format)> {
        let r = self.reg[reg::PICTURE];
        if !self.on || self.module.switched() && r & OUTPUT_OFF != 0 {
            return None;
        }
        let code = (r >> 2) & 0xF;
        let format = if code == 0xF {
            Format::Raw
        } else if r & 2 != 0 {
            Format::Rgb565
        } else {
            Format::Yuv422
        };
        match size(code) {
            Some(s) => Some((s, format)),
            None => None,
        }
    }

    /// How long it exposes.
    #[must_use]
    pub const fn exposure(&self) -> Exposure {
        if self.reg[reg::EXPOSURE] & LONG != 0 {
            NIGHT
        } else {
            Exposure::Usual
        }
    }

    /// The pictures it gives a second at the usual exposure: 15 at the full size, 30 at the smaller ones \[C: the
    /// 6230's system module chapter p.23\]; on the modules but the 6230's 15 at every size where [`reg::RATE`]'s bit 7
    /// asks for it.
    #[must_use]
    pub const fn frames_per_second(&self) -> u32 {
        match self.picture() {
            Some(((640, _), _)) => 15,
            _ if self.module.slows() && self.reg[reg::RATE] & SLOW != 0 => 15,
            _ => 30,
        }
    }

    /// A picture's time has passed, whether anyone took it or not.
    pub const fn pass_frame(&mut self) {
        self.frames = self.frames.wrapping_add(1);
    }

    /// The picture as the port receives it, its bytes in the order sent: the size's lines and, on the serial port, the
    /// one after them, black or a raw picture's own ([`told`]). Empty while it gives none.
    pub fn frame(&mut self) -> Vec<u8> {
        let Some(((w, h), format)) = self.picture() else {
            return Vec::new();
        };
        let line = w as usize * 2;
        let after = self.module.lines_after();
        let whole = line * (h as usize + after);
        if self.reg[reg::TEST] & TEST_PICTURE != 0 {
            return vec![self.reg[reg::TEST_BYTE]; whole];
        }
        let mut rgb = self.seen(w, h);
        let light = self.exposure().expose(&mut rgb);
        self.scene_reads = self.scene_reads.wrapping_add(1);
        let mut out = Vec::with_capacity(whole);
        match format {
            Format::Yuv422 => yuv422(&rgb, &mut out),
            Format::Rgb565 => rgb565(&rgb, &mut out),
            Format::Raw => raw(&rgb, w, &mut out),
        }
        if after == 0 {
            return out;
        }
        // the line after the picture
        let black: [u8; 4] = if format == Format::Yuv422 {
            [128, 0, 128, 0]
        } else {
            [0; 4]
        };
        let end = out.len();
        out.extend(black.iter().copied().cycle().take(line));
        if format == Format::Raw {
            out[end + 4..end + 8].copy_from_slice(&told((u32::from(EXPOSURE) * light / ONE) as u16, GAIN));
        }
        out
    }

    /// The scene through the lens at `w × h` (RGB888): at the full size, then cut and scaled.
    fn seen(&self, w: u32, h: u32) -> Box<[u8]> {
        let (fw, fh) = FULL;
        let mut full = vec![0u8; (fw * fh * 3) as usize];
        self.scene.render(self.frames, fw, fh, &mut full);
        if (w, h) == FULL {
            return full.into_boxed_slice();
        }
        let mut out = vec![0u8; (w * h * 3) as usize];
        if zoomed((self.reg[reg::PICTURE] >> 2) & 0xF) {
            let (mw, mh) = (fw / 2, fh / 2);
            let line = (fw * 3) as usize;
            let left = (mw / 2 * 3) as usize;
            let middle: Vec<u8> = full
                .chunks_exact(line)
                .skip((mh / 2) as usize)
                .take(mh as usize)
                .flat_map(|l| &l[left..left + (mw * 3) as usize])
                .copied()
                .collect();
            fit(&middle, mw, mh, &mut out, w, h);
        } else {
            fit(&full, fw, fh, &mut out, w, h);
        }
        out.into_boxed_slice()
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

    /// The sensor's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(
            f,
            "tcm8100: {}, {} picture(s) passed, {} taken, scene {}",
            if self.on { "on" } else { "in shutdown" },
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

impl I2cTarget for Tcm8100 {
    fn addressed(&mut self, address: u8, read: bool, _: &mut Effects) -> bool {
        if !read {
            self.named = false;
        }
        self.on && address == ADDRESS
    }

    fn written(&mut self, byte: u8, _: &mut Effects) -> bool {
        if self.named {
            let i = usize::from(self.at);
            // the identity is the part's own
            if i != reg::ID
                && let Some(r) = self.reg.get_mut(i)
            {
                *r = byte;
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

/// A pixel's Y, Cb and Cr, BT.601 at full range, in 16 fractional bits rounded to the nearest.
const fn ycc(p: [i32; 3]) -> [i32; 3] {
    let [r, g, b] = p;
    [
        (19_595 * r + 38_470 * g + 7_471 * b + 32_768) >> 16,
        ((-11_059 * r - 21_709 * g + 32_768 * b + 32_768) >> 16) + 128,
        ((32_768 * r - 27_439 * g - 5_329 * b + 32_768) >> 16) + 128,
    ]
}

/// The pixels as integers.
fn pixels(rgb: &[u8]) -> impl Iterator<Item = [i32; 3]> + '_ {
    rgb.chunks_exact(3)
        .map(|p| [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])])
}

/// U, Y, V, Y for each two pixels, their chroma the two's mean.
fn yuv422(rgb: &[u8], out: &mut Vec<u8>) {
    let mut it = pixels(rgb);
    while let (Some(a), Some(b)) = (it.next(), it.next()) {
        let (a, b) = (ycc(a), ycc(b));
        let byte = |v: i32| v.clamp(0, 255) as u8;
        out.extend([
            byte((a[1] + b[1] + 1) >> 1),
            byte(a[0]),
            byte((a[2] + b[2] + 1) >> 1),
            byte(b[0]),
        ]);
    }
}

/// RGB 5:6:5, the high byte first.
fn rgb565(rgb: &[u8], out: &mut Vec<u8>) {
    for p in rgb.chunks_exact(3) {
        let v = (u16::from(p[0] >> 3) << 11) | (u16::from(p[1] >> 2) << 5) | u16::from(p[2] >> 3);
        out.extend(v.to_be_bytes());
    }
}

/// What a cell reads in the dark \[C:fw: the driver takes it off every cell, `0x7D0CE` and `0x7406E`\].
pub const DARK: u16 = 0x41;

/// A cell's ten bits in its two bytes, the first sent first \[C:fw: the driver's unpacking, `0x42A8A`–`0x42AE2`\]: bits
/// 3–0 in the first byte's bits 4–1, bit 4 in its bit 7, bits 7–5 in the second's bits 2–0 and bits 9–8 in its bits
/// 5–4.
#[must_use]
pub const fn cell(v: u16) -> [u8; 2] {
    [
        (((v & 0xF) << 1) | ((v & 0x10) << 3)) as u8,
        (((v >> 5) & 7) | ((v >> 4) & 0x30)) as u8,
    ]
}

/// The exposure a raw picture tells, in lines of 640 clocks at 5.04 MHz \[C:fw: the driver's own figures, `0x763AC`\]:
/// 33 ms \[S: the scene has no light of its own to time\].
pub const EXPOSURE: u16 = 262;
/// The gain it tells, as 192 over this \[C:fw: `0x76398`; a 0 there stops the phone\]: one \[S\].
pub const GAIN: u8 = 192;

/// Bytes 4 to 7 of the line after a raw picture: the exposure's twelve bits and the gain's eight above two
/// zeros, seven bits in each first byte and the rest in the second \[C:fw: `0x7D962`–`0x7D99A`\].
#[must_use]
pub const fn told(exposure: u16, gain: u8) -> [u8; 4] {
    let gain = (gain as u16) << 2;
    [
        (exposure & 0x7F) as u8,
        ((exposure >> 7) & 0x1F) as u8,
        (gain & 0x7F) as u8,
        (gain >> 7) as u8,
    ]
}

/// How much less light the lens gives a cell at (`x`, `y`) than the middle's, as the driver's correction makes good:
/// what it multiplies by, in parts of [`LENS_ONE`] \[C:fw: `0x7D482`–`0x7D4AE`, the weight of each colour at `0x7D87C`;
/// D: the table of 625 distances at `0x74174`, by a formula within 8 of its 4814\].
fn lens(x: usize, y: usize, colour: usize) -> u32 {
    const WEIGHT: [u32; 3] = [183, 128, 137];
    let from = |at: usize, middle: u32| ((at & !1) as u32).abs_diff(middle).pow(2);
    let d = (from(x, 319) + from(y, 239)) >> 8;
    LENS_ONE + ((1342 * 256 * d + 261 * d * d) >> 16) * WEIGHT[colour]
}

/// [`lens`]'s whole.
const LENS_ONE: u32 = 1 << 19;

/// What the driver raises each colour by to make white, red, green and blue to the same scale \[C:fw: the middle of the
/// white balance it allows, from three quarters of each ratio to green to one and a half, `0x77262` and `0x7D8CC`\]: a
/// red and a blue cell give that much less than a green one.
const WHITE: [u32; 3] = [21, 15, 27];

/// One colour a cell, green and red in turn on the even lines, blue and green on the odd ones \[C:fw: the driver sorts
/// the cells so, `0x7BF4A`, and sums its three histograms from them, `0x7D43E`\]. A cell measures light, so a pixel's
/// value is squared, as near a display's curve as whole numbers need \[S\], then lessened by its colour ([`WHITE`]) and
/// by the [`lens`], above [`DARK`].
fn raw(rgb: &[u8], w: u32, out: &mut Vec<u8>) {
    const RANGE: u32 = 0x3FF - DARK as u32;
    for (i, p) in rgb.chunks_exact(3).enumerate() {
        let (x, y) = (i % w as usize, i / w as usize);
        let c = match (y & 1, x & 1) {
            (0, 1) => 0,
            (1, 0) => 2,
            _ => 1,
        };
        let v = u32::from(p[c]);
        let light = u64::from(v * v * RANGE / (255 * 255) * WHITE[1] / WHITE[c]) * u64::from(LENS_ONE);
        out.extend(cell(DARK + (light / u64::from(lens(x, y, c))) as u16));
    }
}
