// SPDX-License-Identifier: MPL-2.0

//! The board's camera module ([`Tcm8100`]): its registers on the I²C, its picture on the chip's camera interface
//! (`ngfxe_ip_omap::omap1::camera`).
//!
//! **Its pins.** `CAM.RSTZ` low keeps the module in reset, and so does a supply that is off, on a board that switches
//! them ([`crate::CameraFacts`]). It gives pictures while `CAM.EXCLK` clocks it; its registers answer without \[S\].
//!
//! **The pictures' time.** Pictures follow each other at the module's rate, whichever rate its clock has \[S: the 9500's
//! driver takes 12 MHz alone, `0x501099A4`\]. A tenth of each turn is the gap before the next picture,
//! longer after a longer exposure. A picture's lines share the rest evenly; a tenth of each passes
//! before its bytes, and as much after the last line, before the picture's end \[S: no sheet of the module is public; the
//! driver waits for a picture's end alone\]. A line's bytes come in pieces as the interface asks
//! (`Camera::at_once`). What the module's registers change counts from the next picture on; without its clock or with
//! its output off, the one under way ends at once.
//!
//! A picture is made when it starts, and only if the interface takes it.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::pins::i2c::I2cTarget;
use ngfxe_emu_core::surface::{Camera, CameraScene};
use ngfxe_emu_core::{Effects, ResultCode, Time};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_omap::omap1::camera::Camera as Port;
use ngfxe_ip_omap::omap1::gpio::Gpio;
use ngfxe_part_camera::{ImageScene, Scene, Tcm8100, tcm8100};

use crate::CameraFacts;

/// The camera's known-limitations row, beside those of the module and the interface.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the pictures' time inside a turn chosen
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
/// The section of the pictures' time and of the one under way.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("camera", STATE_VERSION);

/// One part in this many of a picture's turn passes between it and the next, as on the other nodes \[S\].
const GAP_PARTS: u64 = 10;
/// One part in this many of a line's time passes before its bytes \[S\].
const BLANK_PARTS: u64 = 10;

/// No picture due.
const NEVER: u64 = u64::MAX;

/// The largest photo, by which one is told from a viewfinder's picture: the 9500's Camera takes smaller ones too, which
/// nothing tells apart.
const PHOTO: (u32, u32) = tcm8100::FULL;

/// Where the pictures are.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub(crate) struct Pictures {
    /// The time of what comes next, a picture's start or end, a line's start or a piece's end; [`NEVER`] while nothing
    /// does.
    #[state]
    next: u64,
    /// The picture under way: the time from a line's start to the next one's ...
    #[state]
    line_time: u64,
    /// ... a line's bytes ...
    #[state]
    line_bytes: u32,
    /// ... its lines ...
    #[state]
    lines: u32,
    /// ... those that came ...
    #[state]
    came: u32,
    /// ... and the bytes of the next that did.
    #[state]
    sent: u32,
    /// Pictures that ended.
    #[state]
    pub(crate) n_pictures: u64,
    /// Pictures the interface took from their start.
    #[state]
    pub(crate) n_taken: u64,
    /// The last start on the I²C was the module's, and it answered: the bytes are its own.
    #[state]
    heard: bool,
}

impl Pictures {
    /// The time before a line's bytes.
    const fn blank(&self) -> u64 {
        self.line_time / BLANK_PARTS
    }

    /// The next piece of the line under way, in bytes: to the line's end where the interface takes none or loses it.
    fn piece(&self, port: &Port) -> u32 {
        let left = self.line_bytes.saturating_sub(self.sent);
        if port.taking() && !port.full() {
            left.min(port.at_once() as u32 * 4)
        } else {
            left
        }
    }

    /// The time the next piece takes.
    fn piece_time(&self, port: &Port) -> u64 {
        let bytes = u64::from(self.piece(port));
        (self.line_time - self.blank()) * bytes / u64::from(self.line_bytes.max(1))
    }
}

/// The camera on its pins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CameraPins {
    /// The module.
    pub(crate) sensor: Tcm8100,
    /// The GPIO lines that switch its supplies on, high.
    supplies: Option<[u8; 2]>,
    /// Where its pictures are.
    pub(crate) time: Pictures,
    /// The bytes of the picture under way, where the interface takes it.
    picture: Vec<u8>,
}

impl CameraPins {
    /// The board's camera in reset, `scene` in front of it.
    pub(crate) const fn new(scene: Scene, board: CameraFacts) -> CameraPins {
        let sensor = Tcm8100::new(tcm8100::Module::M4858041, scene);
        CameraPins {
            sensor: match board.identity {
                Some(identity) => sensor.identified(identity),
                None => sensor,
            },
            supplies: board.supplies,
            time: Pictures {
                next: NEVER,
                line_time: 0,
                line_bytes: 0,
                lines: 0,
                came: 0,
                sent: 0,
                n_pictures: 0,
                n_taken: 0,
                heard: false,
            },
            picture: Vec::new(),
        }
    }

    /// The time of what comes next.
    pub(crate) const fn due(&self) -> Time {
        Time(self.time.next)
    }

    // --- the I²C -------------------------------------------------------------------------------------------------

    /// A start with `address`: whether the module answers. The bytes that follow are its own then.
    pub(crate) fn addressed(&mut self, address: u8, read: bool, fx: &mut Effects) -> bool {
        self.time.heard = self.sensor.addressed(address, read, fx);
        self.time.heard
    }

    /// Whether the bytes on the I²C are the module's.
    pub(crate) const fn heard(&self) -> bool {
        self.time.heard
    }

    /// A byte to the module: whether it acknowledges.
    pub(crate) fn written(&mut self, byte: u8, fx: &mut Effects) -> bool {
        self.sensor.on() && self.sensor.written(byte, fx)
    }

    /// A byte from the module; an open line's from one in reset.
    pub(crate) fn read(&mut self) -> u8 {
        if self.sensor.on() { self.sensor.read() } else { 0xFF }
    }

    // --- the pictures --------------------------------------------------------------------------------------------

    /// The gap before a picture and the time it takes to come in.
    fn turn_times(&self) -> [u64; 2] {
        let turn = crate::TIME_BASE.master_hz() / u64::from(self.sensor.frames_per_second());
        let coming = turn - turn / GAP_PARTS;
        // a picture comes in as fast after a longer exposure, which makes the time before it longer
        [turn * u64::from(self.sensor.exposure().periods()) - coming, coming]
    }

    /// The module's pins as `port` and `gpio` leave them, then the next thing due by `now`. Whether anything happened.
    pub(crate) fn turn(&mut self, port: &mut Port, gpio: &Gpio, now: Time, fx: &mut Effects) -> bool {
        let on = |line: &u8| gpio.driven(u32::from(*line)) == Some(true);
        let supplied = self.supplies.is_none_or(|lines| lines.iter().all(on));
        self.sensor.shutdown(supplied && port.reset_out());
        let giving = self.sensor.picture().filter(|_| port.clock_out().is_some());
        let Some(((width, height), _)) = giving else {
            let stops = port.in_picture() || port.in_line();
            port.horizontal(false, fx);
            port.vertical(false, fx);
            self.time.next = NEVER;
            self.picture = Vec::new();
            return stops;
        };
        if self.time.next == NEVER {
            self.time.next = now.0 + self.turn_times()[0];
        }
        if self.time.next > now.0 {
            return false;
        }
        if !port.in_picture() {
            self.starts(width, height, port, fx);
        } else if port.in_line() {
            self.piece(port, fx);
        } else if self.time.came < self.time.lines {
            port.horizontal(true, fx);
            self.time.sent = 0;
            self.time.next += self.time.piece_time(port);
        } else {
            port.vertical(false, fx);
            self.sensor.pass_frame();
            self.picture = Vec::new();
            self.time.n_pictures += 1;
            self.time.next += self.turn_times()[0];
        }
        true
    }

    /// A picture of `width` × `height` starts.
    fn starts(&mut self, width: u32, height: u32, port: &mut Port, fx: &mut Effects) {
        let [_, coming] = self.turn_times();
        port.vertical(true, fx);
        if port.taking() {
            self.time.n_taken += 1;
            self.picture = self.sensor.frame();
        }
        let t = &mut self.time;
        t.line_bytes = width * 2;
        t.lines = height;
        t.came = 0;
        // the lines, and the blank after the last
        t.line_time = coming * BLANK_PARTS / (u64::from(height) * BLANK_PARTS + 1);
        t.next += t.blank();
    }

    /// A piece of the line under way comes in, and the line ends with its last.
    fn piece(&mut self, port: &mut Port, fx: &mut Effects) {
        let t = &mut self.time;
        let n = t.piece(port);
        let at = t.came as usize * t.line_bytes as usize + t.sent as usize;
        if let Some(bytes) = self.picture.get(at..at + n as usize) {
            port.bytes(bytes, fx);
        }
        t.sent += n;
        if t.sent < t.line_bytes {
            t.next += t.piece_time(port);
        } else {
            port.horizontal(false, fx);
            t.came += 1;
            t.next += t.blank();
        }
    }

    /// The state of the section [`SECTION`].
    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        self.time.visit(v);
        v.rest(&mut self.picture);
        let whole = u64::from(self.time.line_bytes) * u64::from(self.time.lines);
        if v.loading() && !self.picture.is_empty() && self.picture.len() as u64 != whole {
            let why = format!(
                "a picture of {} bytes, where its lines have {whole}",
                self.picture.len()
            );
            v.fail(ResultCode::ErrFormat, why);
        }
    }

    // --- a frontend's side ---------------------------------------------------------------------------------------

    /// The camera as a frontend sees it.
    pub(crate) const fn surface() -> Camera {
        Camera {
            name: NAME,
            width: tcm8100::FULL.0 as u16,
            height: tcm8100::FULL.1 as u16,
        }
    }

    /// Whether it gives pictures of a photo's size.
    pub(crate) fn large(&self) -> bool {
        self.sensor.picture().is_some_and(|(size, _)| size == PHOTO)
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
    pub(crate) fn report(&self, port: &Port, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.sensor.report(f)?;
        writeln!(
            f,
            "camera    {} picture(s) came in, {} taken; {} word(s), {} lost",
            self.time.n_pictures, self.time.n_taken, port.n_words, port.n_lost
        )
    }
}

/// The boxed camera, where the board fits one.
pub type Fitted = Option<Box<CameraPins>>;
