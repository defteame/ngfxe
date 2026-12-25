// SPDX-License-Identifier: MPL-2.0

//! The camera: the sensor ([`ngfxe_part_camera::Tcm8100`]) with its registers on two GENIO lines the firmware works by
//! hand (I²C) and its shutdown on a third, its pictures coming in at the camera port ([`ngfxe_ip_wd2::ccp`]) and out to
//! memory through the copy engine.
//!
//! The pins \[C: the schematics; C:fw: 05.50's `0x420C4`–`0x42414`\]: SCL on GENIO25 and SDA on GENIO26, each pulled
//! low by making it an output with its latch low and let go by making it an input; the shutdown on GENIO27, low. The
//! sensor's clock (GENIO24) is not modelled: the sensor runs while it is out of shutdown.
//!
//! The pictures' time: while the sensor gives pictures and the port's bus clock is on, one comes in after another at
//! the sensor's rate, [`GAP_PARTS`] of each turn between them \[S\]. At a picture's end a copy channel that is running
//! on the port's FIFO (BRAIN's `DRSR` routes it: request [`wiring::SDMA_CCP_REQUEST`]) has taken the words it asked
//! for, and raises its line; then the port's own event comes. The words of a picture nobody takes are not made. The
//! copy's timing inside a picture is not modelled.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_core::Effects;
use ngfxe_emu_core::pins::i2c::{I2c, Lines};
use ngfxe_emu_core::surface::{Camera, CameraScene};
use ngfxe_emu_state::Visit;
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_wd2::ccp::Ccp;
use ngfxe_part_camera::tcm8100::Module;
use ngfxe_part_camera::{ImageScene, Scene, Tcm8100};

/// The camera's name at the node.
pub(crate) const NAME: &str = "camera";

/// The section's version.
const STATE_VERSION: u32 = 1;
/// The section of the pictures' time (`tiku.camera`).
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("camera", STATE_VERSION);

/// One part in this many of a picture's turn passes between it and the next \[S\].
const GAP_PARTS: u64 = 10;

/// No picture due.
const NEVER: u64 = u64::MAX;

/// When the next picture starts or ends.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub(crate) struct Turn {
    /// The node tick of the next start or end; [`NEVER`] while none comes.
    #[state]
    next: u64,
    /// Pictures a copy took.
    #[state]
    taken: u64,
}

/// The camera on its pins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct CameraPins {
    /// The sensor.
    pub(crate) sensor: Tcm8100,
    /// Its bus.
    pub(crate) bus: I2c,
    /// The pictures' time.
    pub(crate) turn: Turn,
    /// SCL's, SDA's and the shutdown's GENIO lines.
    pins: [u32; 3],
}

/// What [`CameraPins::advance`] found.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Edge {
    /// A picture ended.
    End,
    /// A picture started, or nothing moved.
    Other,
}

impl CameraPins {
    /// The camera with SCL, SDA and the shutdown on GENIO lines `pins`, `scene` in front of it.
    pub(crate) const fn new(pins: [u32; 3], scene: Scene) -> CameraPins {
        CameraPins {
            sensor: Tcm8100::new(Module::M4858009, scene),
            bus: I2c::new(),
            turn: Turn { next: NEVER, taken: 0 },
            pins,
        }
    }

    /// The GENIO lines as `pup` leaves them: the shutdown, then the bus, SDA's level driven back.
    pub(crate) fn follow(&mut self, pup: &mut Pup, fx: &mut Effects) {
        let [scl, sda, shutdown] = self.pins;
        let was = self.sensor.picture();
        let on = pup.out(shutdown);
        if on != self.sensor.on() {
            self.sensor.shutdown(on);
            self.bus.release();
        }
        let m = Lines {
            scl: pup.driven(scl) != Some(false),
            sda: pup.driven(sda) != Some(false),
        };
        self.bus.sense(m, &mut self.sensor, fx);
        pup.set_input(scl, true, m.scl);
        pup.set_input(sda, true, self.bus.sda());
        if self.sensor.picture() != was {
            // the pictures' next edge moves
            fx.touch();
        }
    }

    /// Whether pictures come in.
    const fn giving(&self, port: &Ccp) -> bool {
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
            return (Edge::Other, false);
        }
        // a picture comes in as fast after a longer exposure, which makes the time before it longer
        let turn = hz / u64::from(self.sensor.frames_per_second());
        let coming = turn - turn / GAP_PARTS;
        let gap = turn * u64::from(self.sensor.exposure().periods()) - coming;
        if self.turn.next == NEVER {
            self.turn.next = now + gap;
            return (Edge::Other, false);
        }
        if self.turn.next > now {
            return (Edge::Other, false);
        }
        let edge = if port.receiving() {
            self.turn.next += gap;
            Edge::End
        } else {
            port.frame_start();
            self.turn.next += coming;
            Edge::Other
        };
        (edge, self.turn.next <= now)
    }

    /// The picture that just came in as the port's words, its first byte the top one; counted as taken.
    pub(crate) fn words(&mut self) -> Vec<u32> {
        self.turn.taken = self.turn.taken.wrapping_add(1);
        self.sensor
            .frame()
            .chunks_exact(4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    }

    /// The camera as a frontend sees it.
    pub(crate) const fn surface(&self) -> Camera {
        let (width, height) = ngfxe_part_camera::tcm8100::FULL;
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
        self.sensor.set_scene(scene);
        true
    }

    /// The report's lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub(crate) fn report(&self, port: &Ccp, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.sensor.report(f)?;
        writeln!(
            f,
            "camera    {} picture(s) came in, {} taken by a copy; the bus: {} transfer(s), {} unanswered",
            port.n_frames, self.turn.taken, self.bus.n_transfers, self.bus.n_unanswered
        )
    }
}

/// The boxed camera, where the board fits one.
pub(crate) type Fitted = Option<Box<CameraPins>>;
