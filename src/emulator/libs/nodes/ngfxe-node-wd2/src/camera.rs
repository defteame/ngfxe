// SPDX-License-Identifier: MPL-2.0

//! The camera module ([`TsbMx`] or [`Tcm8100`]) has its registers on two GenIO lines the driver works by hand
//! (I²C). A PDA GPIO line enables the module. Pictures come in at the camera port ([`ngfxe_ip_wd2::ccp`]) and out to
//! memory through a DMA channel on the port's request.
//!
//! The pins \[C:fw: 4.0421.4's `camxpdd.pdd`; C: the schematics\]: SCL on GenIO 23 and SDA on GenIO 24 (PUP's second
//! port, bits 7 and 8, `0x503E3EC0`–`0x503E42E0`; the schematics' test points 15 and 16 at R424, "SCLK", and R425,
//! "SDA"), each pulled low by making it an output with its latch low and let go by making it an input; the module's
//! enable on GPIO 10, set at the driver's power-up and cleared at its power-down (`0x503E2498`, `0x503E25B0`) \[S: its
//! name; the connector's `Vctrl`\]. Its clock (GenIO 3 \[S\]) and its supplies (the power chip's core supply, the
//! panel's regulator) are not modelled: the module runs while it is enabled.
//!
//! The pictures' time: while the module gives pictures and the port's bus clock is on, one comes in after another at
//! the module's rate, [`GAP_PARTS`] of each turn between them \[S\]. Each picture's start is the port's event, and so is
//! its end \[C:fw: the driver unmasks both, `0x503E4548`\]. At a picture's end a channel running on the port's FIFO
//! (the system controller routes it: request [`wiring::SDMA_CCP_REQUEST`]) takes the picture's words, as many as it
//! still asks for, and is left with the words it did not get in `COUNT` less one, all ones when it got all it asked
//! \[D: the driver stops the channel at the picture's end and takes `(COUNT + 1) × 4`, in 22 bits, as the bytes not
//! moved, `0x503E4840`\]; then the port's own event comes. The words of a picture nobody takes are not made. The copy's
//! timing inside a picture is not modelled.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Bus, DeviceSet, Fidelity, Rung};
use ngfxe_emu_core::pins::i2c::{I2c, I2cTarget, Lines};
use ngfxe_emu_core::surface::{Camera, CameraScene};
use ngfxe_emu_core::{AccessAttrs, AccessCtx, Effects, Origin, Time};
use ngfxe_emu_state::Visit;
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_wd2::ccp::{self, Ccp};
use ngfxe_ip_wd2::gpio::Gpio;
use ngfxe_ip_wd2::sdma::{self, Sdma, reg};
use ngfxe_part_camera::{ImageScene, Scene, Tcm8100, TsbMx, tcm8100, tsb_mx};

use crate::fabric::{Fab, ticks};
use crate::wiring;

/// The camera's known-limitations row beside those of the sensors and the port.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the pictures' time chosen; a picture's words given to the channel together at its end
    Fidelity {
        device: "camera",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The camera's name at the node.
pub(crate) const NAME: &str = "camera";

/// The section's version.
const STATE_VERSION: u32 = 1;
/// The section of the pictures' time (`wd2.camera`).
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("camera", STATE_VERSION);

/// One part in this many of a picture's turn passes between it and the next \[S\].
const GAP_PARTS: u64 = 10;

/// No picture due.
const NEVER: u64 = u64::MAX;

/// The smallest photo either phone's Camera takes \[C:run: the 7610's pictures are 1152 × 864 and the 6600's 640 × 480,
/// both viewfinders' 160 × 120\].
const PHOTO: (u32, u32) = (640, 480);

/// When the next picture starts or ends.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub(crate) struct Turn {
    /// The node tick of the next start or end; [`NEVER`] while none comes.
    #[state]
    next: u64,
    /// Pictures a channel took.
    #[state]
    taken: u64,
}

/// The two sensors have different register files and output formats. The bus, enable and DMA path are shared.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Sensor {
    Mx(TsbMx),
    Vga(Tcm8100),
}

impl Sensor {
    pub(crate) const fn section(&self) -> ngfxe_emu_core::Leaf {
        match self {
            Self::Mx(_) => tsb_mx::SECTION,
            Self::Vga(_) => tcm8100::SECTION,
        }
    }

    fn on(&self) -> bool {
        match self {
            Self::Mx(s) => s.on(),
            Self::Vga(s) => s.on(),
        }
    }

    fn enable(&mut self, on: bool) {
        match self {
            Self::Mx(s) => s.enable(on),
            Self::Vga(s) => s.shutdown(on),
        }
    }

    fn target(&mut self) -> &mut dyn I2cTarget {
        match self {
            Self::Mx(s) => s,
            Self::Vga(s) => s,
        }
    }

    /// The output size and format used to detect whether a bus write can change the next picture edge.
    fn picture(&self) -> Option<((u32, u32), u8)> {
        match self {
            Self::Mx(s) => s.picture().map(|(size, format)| (size, format as u8)),
            Self::Vga(s) => s.picture().map(|(size, format)| (size, format as u8)),
        }
    }

    /// Whether it gives pictures of [`PHOTO`]'s size or larger.
    pub(crate) fn large(&self) -> bool {
        self.picture().is_some_and(|((w, h), _)| w >= PHOTO.0 && h >= PHOTO.1)
    }

    pub(crate) fn scene_reads(&self) -> u64 {
        match self {
            Self::Mx(s) => s.scene_reads(),
            Self::Vga(s) => s.scene_reads(),
        }
    }

    pub(crate) fn preview(&self, w: u32, h: u32, rgb: &mut [u8]) {
        match self {
            Self::Mx(s) => s.preview(w, h, rgb),
            Self::Vga(s) => s.preview(w, h, rgb),
        }
    }
}

impl Visit for Sensor {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        match self {
            Self::Mx(s) => s.visit(v),
            Self::Vga(s) => s.visit(v),
        }
    }
}

/// The camera on its pins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct CameraPins {
    /// The module.
    pub(crate) sensor: Sensor,
    /// Its bus.
    pub(crate) bus: I2c,
    /// The pictures' time.
    pub(crate) turn: Turn,
    /// SCL's and SDA's GenIO lines.
    pins: [u32; 2],
    /// The enable's GPIO line.
    enable: u32,
}

/// What [`CameraPins::advance`] found.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Edge {
    /// A picture started.
    Start,
    /// A picture ended.
    End,
    /// Nothing moved.
    None,
}

impl CameraPins {
    /// The camera with SCL and SDA on GenIO lines `pins`, its enable on GPIO line `enable`.
    pub(crate) fn new(pins: [u32; 2], enable: u32, sensor: Sensor) -> CameraPins {
        CameraPins {
            sensor,
            bus: I2c::new(),
            turn: Turn { next: NEVER, taken: 0 },
            pins,
            enable,
        }
    }

    /// The enable as `gpio` leaves it: the module switched on or off, its bus let go; `true` where it changed.
    pub(crate) fn follow_enable(&mut self, gpio: &Gpio, fx: &mut Effects) -> bool {
        let on = gpio.driven(self.enable) == Some(true);
        if on == self.sensor.on() {
            return false;
        }
        self.sensor.enable(on);
        self.bus.release();
        // the pictures' next edge moves
        fx.touch();
        true
    }

    /// The module's supplies gone with the phone's: off, its bus let go.
    pub(crate) fn unpowered(&mut self) {
        self.sensor.enable(false);
        self.bus.release();
    }

    /// The bus's lines as `pup` leaves them, SDA's level driven back.
    pub(crate) fn follow(&mut self, pup: &mut Pup, fx: &mut Effects) {
        let [scl, sda] = self.pins;
        let was = self.sensor.picture();
        let m = Lines {
            scl: pup.driven(scl) != Some(false),
            sda: pup.driven(sda) != Some(false),
        };
        self.bus.sense(m, self.sensor.target(), fx);
        pup.set_input(scl, true, m.scl);
        pup.set_input(sda, true, self.bus.sda());
        if self.sensor.picture() != was {
            // the pictures' next edge moves
            fx.touch();
        }
    }

    /// Whether pictures come in.
    fn giving(&self, port: &Ccp) -> bool {
        port.clocked() && self.sensor.picture().is_some()
    }

    /// The node tick of the next edge.
    pub(crate) const fn due(&self) -> u64 {
        self.turn.next
    }

    /// Takes the pictures' time to `now` at `hz` node ticks a second, one edge a call; `true` while there is another
    /// due.
    pub(crate) fn advance(&mut self, port: &mut Ccp, now: u64, hz: u64) -> (Edge, bool) {
        if !self.giving(port) {
            self.turn.next = NEVER;
            port.lost();
            return (Edge::None, false);
        }
        let (rate, exposure) = match &self.sensor {
            Sensor::Mx(s) => (s.frames_per_second(), s.exposure()),
            Sensor::Vga(s) => (s.frames_per_second(), s.exposure()),
        };
        // a picture comes in as fast after a longer exposure, which makes the time before it longer
        let turn = hz / u64::from(rate);
        let coming = turn - turn / GAP_PARTS;
        let gap = turn * u64::from(exposure.periods()) - coming;
        if self.turn.next == NEVER {
            self.turn.next = now + gap;
            return (Edge::None, false);
        }
        if self.turn.next > now {
            return (Edge::None, false);
        }
        let edge = if port.receiving() {
            self.turn.next += gap;
            Edge::End
        } else {
            port.frame_start();
            self.turn.next += coming;
            Edge::Start
        };
        (edge, self.turn.next <= now)
    }

    /// The picture that just came in as the port's words, its first byte the top one; counted as taken.
    pub(crate) fn words(&mut self) -> Vec<u32> {
        self.turn.taken = self.turn.taken.wrapping_add(1);
        match &mut self.sensor {
            Sensor::Mx(s) => s.frame(),
            Sensor::Vga(s) => s.frame(),
        }
        .chunks_exact(4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
    }

    /// The camera as a frontend sees it.
    pub(crate) const fn surface(&self) -> Camera {
        let (width, height) = match &self.sensor {
            Sensor::Mx(_) => tsb_mx::FULL,
            Sensor::Vga(_) => tcm8100::FULL,
        };
        Camera {
            name: NAME,
            width: width as u16,
            height: height as u16,
        }
    }

    /// Puts `scene` in front of the lens; `false` for a picture whose pixels do not fill it.
    pub(crate) fn show(&mut self, scene: CameraScene) -> bool {
        let scene = match scene {
            CameraScene::Pattern => Scene::Pattern,
            CameraScene::Picture {
                name,
                width,
                height,
                rgb,
            } => match ImageScene::new(&name, width, height, rgb.into_boxed_slice()) {
                Some(im) => Scene::Image(im),
                None => return false,
            },
        };
        match &mut self.sensor {
            Sensor::Mx(s) => s.set_scene(scene),
            Sensor::Vga(s) => s.set_scene(scene),
        }
        true
    }

    /// The report's lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub(crate) fn report(&self, port: &Ccp, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        match &self.sensor {
            Sensor::Mx(s) => s.report(f)?,
            Sensor::Vga(s) => s.report(f)?,
        }
        writeln!(
            f,
            "camera    {} picture(s) came in, {} taken by a channel; the bus: {} transfer(s), {} unanswered",
            port.n_frames, self.turn.taken, self.bus.n_transfers, self.bus.n_unanswered
        )
    }
}

/// The boxed camera, where the board fits one.
pub(crate) type Fitted = Option<Box<CameraPins>>;

impl Fab {
    /// The camera's pictures at `now`: a picture's start is the port's event; at its end its words go to the channel
    /// running on the port's FIFO, then the port's event comes.
    pub(crate) fn camera_tick(&mut self, now: u64) {
        let hz = crate::TIME_BASE.step_hz();
        loop {
            let d = &mut *self.d;
            let Some(c) = d.camera.as_deref_mut() else { return };
            let (edge, more) = c.advance(&mut d.ccp, now, hz);
            if edge == Edge::End {
                self.camera_copy();
                let d = &mut *self.d;
                if let Some(c) = d.camera.as_deref_mut() {
                    match &mut c.sensor {
                        Sensor::Mx(s) => s.pass_frame(),
                        Sensor::Vga(s) => s.pass_frame(),
                    }
                }
                d.ccp.frame_end();
            }
            if edge != Edge::None {
                self.d.camera_line(&mut self.cx.fx);
                self.drain();
            }
            if !more {
                return;
            }
        }
    }

    /// The picture that just ended, word by word from the port's FIFO to the memory of the channel running on it: as
    /// many as it still asks for. The channel is left with the words it was still to move in `COUNT` less one, all ones
    /// once it has them all, when it is done, as [`Fab::sdma_move`] leaves one, its line raised (the module's text).
    fn camera_copy(&mut self) {
        let d = &*self.d;
        let s = &d.sdma;
        let Some(ch) = (0..sdma::CHANNELS).find(|&ch| {
            d.sysctl.dma_request(ch) == wiring::SDMA_CCP_REQUEST
                && s.word(ch, reg::COMMAND) & sdma::START != 0
                && Sdma::mcu_address(s.word(ch, reg::SRCP)) == crate::map::CCP_BASE + ccp::FIFODATAR
        }) else {
            return;
        };
        let (mut dst, step) = (s.word(ch, reg::DSTP), s.word(ch, reg::DSTI));
        let asked = u64::from(s.word(ch, reg::COUNT)) + 1;
        let Some(words) = self.d.camera.as_deref_mut().map(CameraPins::words) else {
            return;
        };
        let n = (words.len() as u64).min(asked);
        self.beside_dma(Sdma::mcu_address(dst), step, n);
        let ac = AccessCtx {
            master: crate::masters::SDMA,
            origin: Origin::default(),
            attrs: AccessAttrs::DMA,
            time: Time(ticks(self.cx.now)),
        };
        {
            let mut bus = Bus {
                views: core::slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.mem.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            for &w in words.iter().take(n as usize) {
                bus.write32(&ac, Sdma::mcu_address(dst), w);
                dst = dst.wrapping_add(step);
            }
        }
        let s = &mut self.d.sdma;
        s.set_word(ch, reg::DSTP, dst);
        // the words it was still to move, less one [D]
        s.set_word(ch, reg::COUNT, ((asked - n) as u32).wrapping_sub(1));
        if n == asked {
            s.set_word(ch, reg::COMMAND, 0);
            self.d.raise(wiring::sdma_line(ch));
        }
        self.drain();
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_part_camera::tsb_mx::{ADDRESS, HEADER, reg};

    use super::*;

    /// Node ticks a second here: a picture's turn is 1,000 ticks at 15 a second, its gap 100.
    const HZ: u64 = 15_000;

    /// The camera with its module on, giving YUV pictures of 160 × 120 (the picture register's output bit and size 3,
    /// as the driver writes them), and the port with its bus clock on.
    fn giving() -> (CameraPins, Ccp) {
        let mut c = CameraPins::new([23, 24], 10, Sensor::Mx(TsbMx::new(Scene::Pattern)));
        assert_eq!(c.sensor.section(), tsb_mx::SECTION);
        c.sensor.enable(true);
        let fx = &mut Effects::default();
        let bus = c.sensor.target();
        assert!(bus.addressed(ADDRESS, false, fx));
        assert!(bus.written(reg::PICTURE as u8, fx) && bus.written(0x20 | 3, fx));
        let mut port = Ccp::new();
        port.reg[(ccp::BUSCLKENR >> 2) as usize] = 1;
        (c, port)
    }

    #[test]
    fn a_picture_starts_a_gap_after_the_clock_and_ends_a_gap_before_the_next() {
        let (mut c, mut port) = giving();
        assert_eq!(c.advance(&mut port, 0, HZ), (Edge::None, false), "the first start set");
        assert_eq!(c.due(), 100);
        assert_eq!(c.advance(&mut port, 99, HZ), (Edge::None, false));
        assert_eq!(c.advance(&mut port, 100, HZ), (Edge::Start, false));
        assert!(port.receiving(), "a picture coming in");
        assert_eq!(port.value(ccp::STATUSR), ccp::FRAME_START, "its start the port's event");
        assert_eq!(c.due(), 1_000, "its end a gap before the next start");
        assert_eq!(c.advance(&mut port, 1_000, HZ), (Edge::End, false));
        // the fabric's part at an end: the words taken, then the port's event
        port.frame_end();
        assert_eq!(c.due(), 1_100);
        // a late tick takes the edges one a call
        assert_eq!(c.advance(&mut port, 2_000, HZ), (Edge::Start, true));
        assert_eq!(c.advance(&mut port, 2_000, HZ), (Edge::End, false));
        assert_eq!(c.due(), 2_100);
    }

    #[test]
    fn no_picture_comes_without_the_port_s_clock_or_the_module_s_output() {
        let (mut c, mut port) = giving();
        port.reg[(ccp::BUSCLKENR >> 2) as usize] = 0;
        assert_eq!(c.advance(&mut port, 0, HZ), (Edge::None, false));
        assert_eq!(c.due(), NEVER, "none due");
        port.reg[(ccp::BUSCLKENR >> 2) as usize] = 1;
        c.advance(&mut port, 0, HZ);
        assert_eq!(c.advance(&mut port, 100, HZ), (Edge::Start, false));
        c.sensor.enable(false);
        assert_eq!(c.advance(&mut port, 1_000, HZ), (Edge::None, false));
        assert!(!port.receiving(), "the picture coming in is lost");
        assert_eq!(c.due(), NEVER);
    }

    #[test]
    fn the_vga_module_uses_its_own_registers_frame_and_section() {
        let mut c = CameraPins::new(
            [23, 24],
            10,
            Sensor::Vga(Tcm8100::new(tcm8100::Module::M4858025, Scene::Pattern)),
        );
        assert_eq!(c.sensor.section(), tcm8100::SECTION);
        let fx = &mut Effects::default();
        assert!(!c.sensor.target().addressed(tcm8100::ADDRESS, false, fx));
        c.sensor.enable(true);
        let bus = c.sensor.target();
        assert!(bus.addressed(tcm8100::ADDRESS, false, fx));
        assert!(bus.written(tcm8100::reg::PICTURE as u8, fx));
        assert!(bus.written(2, fx));
        let surface = c.surface();
        assert_eq!((surface.width, surface.height), (640, 480));
        assert_eq!(c.words().len(), 640 * (480 + 1) * 2 / 4);
        assert_eq!(c.sensor.scene_reads(), 1);
        let bytes = ngfxe_emu_state::save(tcm8100::SECTION.name, &mut c.sensor).unwrap();
        c.sensor.enable(false);
        assert!(c.sensor.picture().is_none());
        ngfxe_emu_state::load(tcm8100::SECTION.name, &mut c.sensor, &bytes).unwrap();
        assert_eq!(c.sensor.picture().unwrap().0, (640, 480));
    }

    #[test]
    fn a_photo_s_picture_is_large_and_a_viewfinder_s_is_not() {
        let (mut c, _) = giving();
        assert!(!c.sensor.large(), "160 × 120");
        for (code, large) in [(0, true), (1, true), (2, false), (5, false)] {
            let fx = &mut Effects::default();
            let bus = c.sensor.target();
            assert!(bus.addressed(ADDRESS, false, fx));
            assert!(bus.written(reg::PICTURE as u8, fx) && bus.written(0x20 | code, fx));
            assert_eq!(c.sensor.large(), large, "{:?}", c.sensor.picture());
        }
        c.sensor.enable(false);
        assert!(!c.sensor.large(), "it gives none");
    }

    #[test]
    fn a_picture_s_words_are_its_bytes_and_counted_taken() {
        let (mut c, _) = giving();
        assert_eq!(c.words().len(), (HEADER + 160 * 120 * 2) / 4);
        assert_eq!(c.turn.taken, 1);
        let s = c.surface();
        assert_eq!(
            (s.name, s.width, s.height),
            (NAME, 1152, 864),
            "the module's largest picture"
        );
    }
}
