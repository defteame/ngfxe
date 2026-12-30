// SPDX-License-Identifier: MPL-2.0

//! The board's camera module (a [`Sensor`]): its registers on the I²C, its picture on the chip's camera interface
//! (`ngfxe_ip_omap::omap1::camera`).
//!
//! **Its pins.** `CAM.RSTZ` low keeps the module in reset, and so does a supply that is off, on a board that switches
//! them ([`crate::CameraFacts`]). It gives pictures while `CAM.EXCLK` clocks it; its registers answer without \[S\].
//!
//! **The pictures' time.** Pictures follow each other at the module's rate, whichever rate its clock has \[S: the 9500's
//! driver takes 12 MHz alone, `0x501099A4`\]. A tenth of each turn is the gap between two pictures' bytes, longer
//! before a longer exposure. The picture's signal rises in the middle of a usual gap \[S; D that there is a while: the
//! 7710's driver sets its DMA channel up between that rise's interrupt and the first bytes, and takes a FIFO that filled
//! up meanwhile for an error, `0x502DF020`\]. A picture's lines share the rest evenly; a tenth of each passes before its
//! bytes, and as much after the last line, before the picture's end \[S: no sheet of the modules is public; both drivers
//! wait for a picture's end alone\]. A header comes with the first line, and a JPEG stream in lines as long as the
//! pixels' \[S\]. A line's bytes come in pieces as the interface asks (`Camera::at_once`). What the module's registers
//! change counts from the next picture on; without its clock or with its output off, the one under way ends at once.
//!
//! **The DMA's part.** Both drivers have a channel lay the words in memory, the 9500's one a request, the 7710's four.
//! A piece's words came one after the other in its time, each request served as it was made, so with the piece they are
//! in memory, and only the last request's transfer is still under way ([`Fab::camera_words`]).
//!
//! **The converter.** The 7710's module sends its pictures on a serial line, and a converter without registers puts them
//! on the interface's eight. It is not modelled by itself: the same bytes come.
//!
//! A picture is made when it starts, and only if the interface takes it.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::surface::Camera;
use ngfxe_emu_core::{Effects, ResultCode, Time, Width};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_omap::omap1::camera::{BASE, CAMDATA, Camera as Port, FIFO};
use ngfxe_ip_omap::omap1::dma::Burst;
use ngfxe_ip_omap::omap1::gpio::Gpio;
use ngfxe_part_camera::{Scene, Sensor, Tcm8100, TsbMx, tcm8100};

use crate::fabric::{Fab, memory};
use crate::{CameraFacts, CameraSensor};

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
const STATE_VERSION: u32 = 2;
/// The section of the pictures' time and of the one under way. It reads version 1 ([`FirstPictures`]).
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("camera", STATE_VERSION).reading_from(1);

/// One part in this many of a picture's turn passes between it and the next, as on the other nodes \[S\].
const GAP_PARTS: u64 = 10;
/// One part in this many of a line's time passes before its bytes \[S\].
const BLANK_PARTS: u64 = 10;

/// No picture due.
const NEVER: u64 = u64::MAX;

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
    /// ... its bytes ...
    #[state]
    size: u32,
    /// ... those of its header, which come with the first line ...
    #[state]
    header: u32,
    /// ... a line's ...
    #[state]
    line_bytes: u32,
    /// ... the lines that came ...
    #[state]
    came: u32,
    /// ... all the bytes that did ...
    #[state]
    sent: u32,
    /// ... and what the module's registers say of it at its end.
    #[state]
    told: [u8; 4],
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

    /// The lines of the picture under way, the last perhaps shorter.
    const fn lines(&self) -> u32 {
        let bytes = self.size.saturating_sub(self.header);
        if self.line_bytes == 0 {
            0
        } else {
            bytes.div_ceil(self.line_bytes)
        }
    }

    /// The bytes the picture has by the end of its line `n`, counted from 0.
    const fn end_of(&self, n: u32) -> u32 {
        let end = self
            .header
            .saturating_add(self.line_bytes.saturating_mul(n.saturating_add(1)));
        if end < self.size { end } else { self.size }
    }

    /// The bytes the picture has before the line that comes next or is under way.
    const fn start(&self) -> u32 {
        if self.came == 0 { 0 } else { self.end_of(self.came - 1) }
    }

    /// The bytes of the line under way.
    const fn line(&self) -> u32 {
        self.end_of(self.came) - self.start()
    }

    /// The next piece of the line under way, in bytes: to the line's end where the interface takes none or loses it.
    fn piece(&self, port: &Port) -> u32 {
        let left = self.end_of(self.came).saturating_sub(self.sent);
        if port.taking() && !port.full() {
            left.min(port.at_once() as u32 * 4)
        } else {
            left
        }
    }

    /// The time the next piece takes.
    fn piece_time(&self, port: &Port) -> u64 {
        let bytes = u64::from(self.piece(port));
        (self.line_time - self.blank()) * bytes / u64::from(self.line().max(1))
    }
}

/// [`Pictures`] as version 1 saved them: without a header, every line as long as the first.
#[derive(Default, Visit)]
struct FirstPictures {
    #[state]
    next: u64,
    #[state]
    line_time: u64,
    #[state]
    line_bytes: u32,
    #[state]
    lines: u32,
    #[state]
    came: u32,
    /// The bytes that came of the line under way. Before a line they are still the last one's, which the line's start
    /// sets right.
    #[state]
    sent: u32,
    #[state]
    n_pictures: u64,
    #[state]
    n_taken: u64,
    #[state]
    heard: bool,
}

impl From<FirstPictures> for Pictures {
    fn from(then: FirstPictures) -> Pictures {
        Pictures {
            next: then.next,
            line_time: then.line_time,
            size: then.line_bytes.saturating_mul(then.lines),
            header: 0,
            line_bytes: then.line_bytes,
            came: then.came,
            sent: then.line_bytes.saturating_mul(then.came).saturating_add(then.sent),
            told: [0; 4],
            n_pictures: then.n_pictures,
            n_taken: then.n_taken,
            heard: then.heard,
        }
    }
}

/// The camera on its pins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CameraPins {
    /// The module.
    pub(crate) sensor: Sensor,
    /// The GPIO lines that switch its supplies on, high.
    supplies: Option<[u8; 2]>,
    /// Where its pictures are.
    pub(crate) time: Pictures,
    /// The bytes of the picture under way, where the interface takes it.
    picture: Vec<u8>,
}

impl CameraPins {
    /// The board's camera in reset, `scene` in front of it.
    pub(crate) fn new(scene: Scene, board: CameraFacts) -> CameraPins {
        CameraPins {
            sensor: match board.sensor {
                CameraSensor::Vga { identity } => {
                    let sensor = Tcm8100::new(tcm8100::Module::M4858041, scene);
                    Sensor::Vga(match identity {
                        Some(identity) => sensor.identified(identity),
                        None => sensor,
                    })
                }
                CameraSensor::Mx => Sensor::Mx(TsbMx::new(scene)),
            },
            supplies: board.supplies,
            time: Pictures {
                next: NEVER,
                line_time: 0,
                size: 0,
                header: 0,
                line_bytes: 0,
                came: 0,
                sent: 0,
                told: [0; 4],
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
        self.time.heard = self.sensor.target().addressed(address, read, fx);
        self.time.heard
    }

    /// Whether the bytes on the I²C are the module's.
    pub(crate) const fn heard(&self) -> bool {
        self.time.heard
    }

    /// A byte to the module: whether it acknowledges.
    pub(crate) fn written(&mut self, byte: u8, fx: &mut Effects) -> bool {
        self.sensor.on() && self.sensor.target().written(byte, fx)
    }

    /// A byte from the module; an open line's from one in reset.
    pub(crate) fn read(&mut self) -> u8 {
        if self.sensor.on() {
            self.sensor.target().read()
        } else {
            0xFF
        }
    }

    // --- the pictures --------------------------------------------------------------------------------------------

    /// The time before a picture's start, from its start to its first line, and from there to its end.
    fn turn_times(&self) -> [u64; 3] {
        let turn = crate::TIME_BASE.master_hz() / u64::from(self.sensor.frames_per_second());
        let gap = turn / GAP_PARTS;
        let (coming, front) = (turn - gap, gap / 2);
        // a picture comes in as fast after a longer exposure, which makes the time before it longer
        let whole = turn * u64::from(self.sensor.periods());
        [whole - coming - front, front, coming]
    }

    /// The module's pins as `port` and `gpio` leave them, then the next thing due by `now`. Whether anything happened.
    pub(crate) fn turn(&mut self, port: &mut Port, gpio: &Gpio, now: Time, fx: &mut Effects) -> bool {
        let on = |line: &u8| gpio.driven(u32::from(*line)) == Some(true);
        let supplied = self.supplies.is_none_or(|lines| lines.iter().all(on));
        self.sensor.enable(supplied && port.reset_out());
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
        } else if self.time.came < self.time.lines() {
            port.horizontal(true, fx);
            self.time.sent = self.time.start();
            self.time.next += self.time.piece_time(port);
        } else {
            port.vertical(false, fx);
            if !self.picture.is_empty() {
                self.sensor.ended(self.time.told);
            }
            self.sensor.pass_frame();
            self.picture = Vec::new();
            self.time.n_pictures += 1;
            self.time.next += self.turn_times()[0];
        }
        true
    }

    /// A picture of `width` × `height` starts.
    fn starts(&mut self, width: u32, height: u32, port: &mut Port, fx: &mut Effects) {
        let [_, front, coming] = self.turn_times();
        port.vertical(true, fx);
        let t = &mut self.time;
        t.line_bytes = width * 2;
        t.header = self.sensor.header() as u32;
        // nobody sees how long a stream is that the interface doesn't take
        t.size = t.header + t.line_bytes * height;
        if port.taking() {
            t.n_taken += 1;
            (self.picture, t.told) = self.sensor.started();
            t.size = self.picture.len() as u32;
        }
        t.came = 0;
        t.sent = 0;
        // the lines, and the blank after the last
        t.line_time = coming * BLANK_PARTS / (u64::from(t.lines()) * BLANK_PARTS + 1);
        t.next += front + t.blank();
    }

    /// A piece of the line under way comes in, and the line ends with its last.
    fn piece(&mut self, port: &mut Port, fx: &mut Effects) {
        let t = &mut self.time;
        let at = t.sent as usize;
        t.sent += t.piece(port);
        if let Some(bytes) = self.picture.get(at..t.sent as usize) {
            port.bytes(bytes, fx);
        }
        if t.sent < t.end_of(t.came) {
            t.next += t.piece_time(port);
        } else {
            port.horizontal(false, fx);
            t.came += 1;
            t.next += t.blank();
        }
    }

    /// The state of the section [`SECTION`].
    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        if v.saved_version() == Some(1) {
            let mut then = FirstPictures::default();
            then.visit(v);
            self.time = then.into();
        } else {
            self.time.visit(v);
        }
        v.rest(&mut self.picture);
        let whole = self.time.size as usize;
        if v.loading() && !self.picture.is_empty() && self.picture.len() != whole {
            let why = format!(
                "a picture of {} bytes, where its lines have {whole}",
                self.picture.len()
            );
            v.fail(ResultCode::ErrFormat, why);
        }
    }

    // --- a frontend's side ---------------------------------------------------------------------------------------

    /// The camera as a frontend sees it.
    pub(crate) const fn surface(&self) -> Camera {
        let (width, height) = self.sensor.full();
        Camera {
            name: NAME,
            width: width as u16,
            height: height as u16,
        }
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

impl Fab {
    /// The words the interface holds, moved by the channel that takes them, `b` its next piece: every request they make,
    /// each served by a piece like `b`. `false`, with nothing done, where that is no more than `b` alone, the words don't
    /// go to a plain memory, or a trace wants to see each access.
    pub(crate) fn camera_words(&mut self, b: &mut Burst, now: Time) -> bool {
        let (from, to, width) = b.element();
        if from != BASE + CAMDATA
            || b.line() != u16::from(crate::wiring::dma::CAMERA)
            || width != Width::W32
            || self.cx.fx.tracing()
        {
            return false;
        }
        let pieces = self.d.dma.pieces(b, self.d.camera_port.requests(b.count));
        let n = usize::from(pieces) * usize::from(b.count);
        let mut held = [0; FIFO];
        let Some(words) = held.get_mut(..n).filter(|_| pieces > 1) else {
            return false;
        };
        let region = self.view.region_at(to).and_then(|i| self.view.region(i));
        let plain = region.is_some_and(|r| r.writable && r.dev.is_none() && !r.notify && r.alias_delta == 0);
        if !plain || memory(&self.view, &self.stores, to, 4 * n as u32).is_none() {
            return false;
        }
        self.d.camera_port.read_out(words, &mut self.cx.fx);
        self.view.counters_mut().n_reads += n as u64;
        for (at, v) in (to..).step_by(4).zip(words) {
            let _ = self.view.write_plain(&mut self.stores, at, Width::W32, *v);
        }
        self.d.dma.moved(b, pieces - 1);
        while b.count != 0 {
            b.step();
        }
        self.d.dma.done(b, false, now, &mut self.cx.fx);
        self.drain();
        true
    }
}
