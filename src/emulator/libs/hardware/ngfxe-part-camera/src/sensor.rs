// SPDX-License-Identifier: MPL-2.0

//! The module of a board that has no accelerator before its camera port: either sensor behind one face. Their register
//! files and what they send differ; the bus, the enable, the pictures' turn and the scene are used alike.

use alloc::vec::Vec;

use ngfxe_emu_core::Leaf;
use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::surface::CameraScene;
use ngfxe_emu_state::{Visit, Visitor};

use crate::{ImageScene, Scene, Tcm8100, TsbMx, tcm8100, tsb_mx};

/// The smallest photo a phone's Camera program takes by itself \[C:run: the 7610's pictures are 1152 × 864 and the
/// 6600's 640 × 480, both viewfinders' 160 × 120\].
const PHOTO: (u32, u32) = (640, 480);

/// A module's sensor.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Sensor {
    /// The one with a JPEG coder of its own.
    Mx(TsbMx),
    /// The VGA one.
    Vga(Tcm8100),
}

/// The same call to either.
macro_rules! either {
    ($sensor:expr, $s:ident => $body:expr) => {
        match $sensor {
            Sensor::Mx($s) => $body,
            Sensor::Vga($s) => $body,
        }
    };
}

impl Sensor {
    /// The section its state has.
    #[must_use]
    pub const fn section(&self) -> Leaf {
        match self {
            Self::Mx(_) => tsb_mx::SECTION,
            Self::Vga(_) => tcm8100::SECTION,
        }
    }

    /// Its largest picture.
    #[must_use]
    pub const fn full(&self) -> (u32, u32) {
        match self {
            Self::Mx(_) => tsb_mx::FULL,
            Self::Vga(_) => tcm8100::FULL,
        }
    }

    /// The bytes before a picture's first line.
    #[must_use]
    pub const fn header(&self) -> usize {
        match self {
            Self::Mx(_) => tsb_mx::HEADER,
            Self::Vga(_) => 0,
        }
    }

    /// Whether it is on.
    #[must_use]
    pub const fn on(&self) -> bool {
        either!(self, s => s.on())
    }

    /// Its enable, or its reset let go: high starts it.
    pub fn enable(&mut self, high: bool) {
        match self {
            Self::Mx(s) => s.enable(high),
            Self::Vga(s) => s.shutdown(high),
        }
    }

    /// Its registers on the I²C.
    pub const fn target(&mut self) -> &mut dyn I2cTarget {
        match self {
            Self::Mx(s) => s,
            Self::Vga(s) => s,
        }
    }

    /// The picture it is giving, its size and its format's number: whether a write changed what comes next.
    #[must_use]
    pub const fn picture(&self) -> Option<((u32, u32), u8)> {
        match self {
            Self::Mx(s) => match s.picture() {
                Some((size, format)) => Some((size, format as u8)),
                None => None,
            },
            Self::Vga(s) => match s.picture() {
                Some((size, format)) => Some((size, format as u8)),
                None => None,
            },
        }
    }

    /// Whether it gives pictures of a photo's size.
    #[must_use]
    pub const fn large(&self) -> bool {
        match self.picture() {
            Some(((w, h), _)) => w >= PHOTO.0 && h >= PHOTO.1,
            None => false,
        }
    }

    /// The pictures it gives a second at the usual exposure.
    #[must_use]
    pub const fn frames_per_second(&self) -> u32 {
        either!(self, s => s.frames_per_second())
    }

    /// The times of a usual picture that the next one takes.
    #[must_use]
    pub fn periods(&self) -> u32 {
        match self {
            Self::Mx(s) => s.periods(),
            Self::Vga(s) => s.exposure().periods(),
        }
    }

    /// A picture's time has passed, whether anyone took it or not.
    pub const fn pass_frame(&mut self) {
        either!(self, s => s.pass_frame());
    }

    /// The picture as the port receives it, its bytes in the order sent; empty while it gives none.
    pub fn frame(&mut self) -> Vec<u8> {
        either!(self, s => s.frame())
    }

    /// The picture that starts now, for a port that takes it while it is sent, with what the registers say of it at its
    /// end ([`Sensor::ended`]): until then they are about the one before.
    pub fn started(&mut self) -> (Vec<u8>, [u8; 4]) {
        match self {
            Self::Mx(s) => {
                let before = s.told();
                let picture = s.frame();
                let told = s.told();
                s.tell(before);
                (picture, told)
            }
            Self::Vga(s) => (s.frame(), [0; 4]),
        }
    }

    /// The end of a picture that [`Sensor::started`] gave with `told`.
    pub const fn ended(&mut self, told: [u8; 4]) {
        if let Self::Mx(s) = self {
            s.tell(told);
        }
    }

    /// Puts `scene` in front of the lens; `false` for a picture whose pixels do not fill it.
    pub fn show(&mut self, scene: CameraScene) -> bool {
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
        either!(self, s => s.set_scene(scene));
        true
    }

    /// Pictures taken of the scene since the build. Not state.
    #[must_use]
    pub const fn scene_reads(&self) -> u64 {
        either!(self, s => s.scene_reads())
    }

    /// The scene as the next picture would show it at `w × h` into `rgb` (RGB888), for a host's preview.
    pub fn preview(&self, w: u32, h: u32, rgb: &mut [u8]) {
        either!(self, s => s.preview(w, h, rgb));
    }

    /// The sensor's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        either!(self, s => s.report(f))
    }
}

impl Visit for Sensor {
    fn visit(&mut self, v: &mut dyn Visitor) {
        either!(self, s => s.visit(v));
    }
}
