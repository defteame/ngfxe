// SPDX-License-Identifier: MPL-2.0

//! The board's displays: the pins they are on, what goes to them over the MicroWire, and what they show.
//!
//! **The scanned one** ([`Scanned`]) gets its picture from the LCD controller, which reads it through the system DMA's
//! LCD channel, and its commands over the MicroWire, in one of two ways ([`Port`]). What the glass shows is what the
//! picture's memory holds when somebody looks: [`Fab`] is its [`FrameSource`].
//!
//! **The serial one** ([`Serial`]) has a RAM of its own, which the MicroWire alone writes and nothing reads back
//! ([`ngfxe_part_display::Lcd`]).
//!
//! A word is nine bits, the first of them 1 before an operand, but for a port of registers, whose word is sixteen; a
//! transfer of another length does nothing \[S\]. A reset line the chip does not drive holds its display in reset
//! \[S\].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::FrameSource;
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::PixelFormat;
use ngfxe_ip_omap::omap1::dma::Dma;
use ngfxe_ip_omap::omap1::gpio::Gpio;
use ngfxe_ip_omap::omap1::lcd::{self, Layout, Line};
use ngfxe_ip_omap::omap1::uwire::Frame;
use ngfxe_part_display::panel::panel_by_name;
use ngfxe_part_display::register::register_panel_by_name;
use ngfxe_part_display::rgb::rgb_panel_by_name;
use ngfxe_part_display::{Lcd, LcdView, RegisterPanel, RgbPanel};

use crate::board::err;
use crate::fabric::Fab;

/// The displays' known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the scanned picture is the memory's when it is looked at, and one of 16 bits a pixel alone
    Fidelity {
        device: "scan-out",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The bits of a word.
const WORD: u8 = 9;
/// Those of a word to a port of registers.
const REGISTER_WORD: u8 = 16;
/// A word's first bit: an operand.
const OPERAND: u16 = 1 << 8;
/// The bytes of the palette before a picture of 12 or 16 bits a pixel, which it does not use \[C:doc: SPRU675 table 2\].
const PALETTE: u32 = 32;
/// The bit of the palette's first entry that says 12 or 16 bits a pixel \[C:doc: SPRU675 table 2\].
const DEEP: u16 = 1 << 14;

/// A display as the board has it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ScreenFacts {
    /// Its model's key.
    pub model: &'static str,
    /// Its chip select on the MicroWire.
    pub cs: u8,
    /// The GPIO line its reset input is on.
    pub reset_gpio: u8,
    /// What its glass shows, of the controller's picture or of its own RAM.
    pub view: LcdView,
}

/// The panel on the LCD controller, by its port on the MicroWire.
#[derive(Clone, Debug)]
pub enum Port {
    /// It takes commands and operands.
    Commands(RgbPanel),
    /// It takes registers and their values.
    Registers(RegisterPanel),
}

impl Port {
    /// The panel of the model `name`, whichever port it has.
    fn by_name(name: &str) -> Option<Port> {
        let commands = rgb_panel_by_name(name).map(|p| Port::Commands(RgbPanel::new(p)));
        commands.or_else(|| register_panel_by_name(name).map(|p| Port::Registers(RegisterPanel::new(p))))
    }

    fn reset_pin(&mut self, high: bool) {
        match self {
            Port::Commands(p) => p.reset_pin(high),
            Port::Registers(p) => p.reset_pin(high),
        }
    }

    /// The transfer `f`, and the answer's bits. `first` gives the picture's first pixel.
    fn transfer(&mut self, f: Frame, first: impl FnOnce() -> u16) -> u16 {
        match self {
            Port::Commands(p) => {
                if f.sent == WORD {
                    p.write(f.data & OPERAND != 0, f.data as u8, first());
                }
                p.read(f.wanted)
            }
            Port::Registers(p) => {
                if f.sent == REGISTER_WORD {
                    p.write(f.data);
                }
                p.read(f.wanted)
            }
        }
    }

    /// Whether the glass shows the controller's picture.
    const fn lit(&self) -> bool {
        match self {
            Port::Commands(p) => p.lit(),
            Port::Registers(p) => p.lit(),
        }
    }

    const fn generation(&self) -> u64 {
        match self {
            Port::Commands(p) => p.generation,
            Port::Registers(p) => p.generation,
        }
    }

    /// The commands, or the registers' words, and those of them that are unknown.
    const fn counts(&self) -> (u64, u64) {
        match self {
            Port::Commands(p) => (p.n_cmds, p.n_unknown_cmds),
            Port::Registers(p) => (p.n_words, p.n_unknown),
        }
    }
}

/// The display the LCD controller sends its picture to.
#[derive(Clone, Debug)]
pub struct Scanned {
    /// Where it is.
    pub facts: ScreenFacts,
    /// The panel.
    pub panel: Port,
}

/// The display with a RAM of its own.
#[derive(Clone, Debug)]
pub struct Serial {
    /// Where it is.
    pub facts: ScreenFacts,
    /// Its controller and glass.
    pub lcd: Lcd,
}

/// The board's displays, as the surface lists them: the scanned one first.
#[derive(Clone, Debug, Default)]
pub struct Screens {
    /// The one on the LCD controller.
    pub scanned: Option<Scanned>,
    /// The one on the MicroWire alone.
    pub serial: Option<Serial>,
}

impl Screens {
    /// The displays `scanned` and `serial` say.
    ///
    /// # Errors
    ///
    /// A model this build does not have, or a view that its controller's RAM does not hold.
    pub(crate) fn new(scanned: Option<ScreenFacts>, serial: Option<ScreenFacts>) -> Result<Screens, NodeRefusal> {
        let no_model = |f: &ScreenFacts| err(format!("no model for the display '{}' in this build", f.model));
        let mut screens = Screens::default();
        if let Some(facts) = scanned {
            let panel = Port::by_name(facts.model).ok_or_else(|| no_model(&facts))?;
            screens.scanned = Some(Scanned { facts, panel });
        }
        if let Some(facts) = serial {
            let panel = panel_by_name(facts.model).ok_or_else(|| no_model(&facts))?;
            let no_ram = |_| {
                err(format!(
                    "the display '{}' has no RAM behind its whole glass",
                    facts.model
                ))
            };
            let lcd = Lcd::new(panel, &facts.view).map_err(no_ram)?;
            screens.serial = Some(Serial { facts, lcd });
        }
        Ok(screens)
    }

    /// Whether the software has put the scanned display to sleep. `None` where its port takes commands: such a panel
    /// sleeps after its reset too ([`RgbPanel::sleep_out`]), so its sleep tells nothing of the software.
    pub(crate) fn asleep(&self) -> Option<bool> {
        match &self.scanned.as_ref()?.panel {
            Port::Commands(_) => None,
            Port::Registers(p) => Some(p.asleep),
        }
    }

    /// The reset lines as the chip drives them.
    pub(crate) fn resets(&mut self, gpio: &Gpio) {
        let released = |f: &ScreenFacts| gpio.driven(u32::from(f.reset_gpio)) == Some(true);
        if let Some(s) = &mut self.scanned {
            s.panel.reset_pin(released(&s.facts));
        }
        if let Some(s) = &mut self.serial {
            s.lcd.reset_pin(released(&s.facts));
        }
    }

    /// The transfer `f` on the MicroWire, and the answer of the display that gives one. `first` gives the scanned
    /// picture's first pixel.
    pub(crate) fn transfer(&mut self, f: Frame, first: impl FnOnce() -> u16) -> Option<u16> {
        if let Some(s) = &mut self.scanned
            && s.facts.cs == f.select
        {
            return Some(s.panel.transfer(f, first));
        }
        if let Some(s) = &mut self.serial
            && s.facts.cs == f.select
            && f.sent == WORD
            && s.lcd.reset_pin
        {
            s.lcd.write(f.data & OPERAND != 0, f.data as u8);
        }
        None
    }

    /// The report's lines, where the displays were told anything.
    pub(crate) fn lines(&self, out: &mut Vec<String>) {
        let mut line = |f: &ScreenFacts, commands: u64, unknown: u64, on: bool| {
            if commands != 0 {
                out.push(format!(
                    "display   {} x {}: {}, {commands} command(s), {unknown} unknown",
                    f.view.cols,
                    f.view.rows,
                    if on { "on" } else { "off" }
                ));
            }
        };
        if let Some(s) = &self.scanned {
            let (commands, unknown) = s.panel.counts();
            line(&s.facts, commands, unknown, s.panel.lit());
        }
        if let Some(s) = &self.serial {
            let on = s.lcd.reset_pin && s.lcd.sleep_out && s.lcd.display_on;
            line(&s.facts, s.lcd.n_cmds, s.lcd.n_unknown_cmds, on);
        }
    }
}

/// The picture the LCD controller sends: its layout, and its pixels in memory.
pub(crate) struct Picture<'a> {
    layout: Layout,
    pixels: &'a [u8],
}

impl<'a> Picture<'a> {
    /// The picture as `memory` holds it, which gives the bytes at a physical address; `None` while the controller sends
    /// none, or one that is not of 16 bits a pixel for an active panel. Without a palette the pixels are taken as such
    /// \[S\].
    pub(crate) fn of(lcd: &lcd::Lcd, dma: &Dma, memory: impl Fn(u32, u32) -> Option<&'a [u8]>) -> Option<Picture<'a>> {
        let layout = lcd.layout();
        if !lcd.running || !layout.active {
            return None;
        }
        let (mut at, _) = dma.lcd_frame(0);
        if layout.palette {
            let &[low, high] = memory(at, 2)? else { return None };
            if u16::from_le_bytes([low, high]) & DEEP == 0 {
                return None;
            }
            at = at.wrapping_add(PALETTE);
        }
        let pixels = memory(at, layout.width * layout.height * 2)?;
        Some(Picture { layout, pixels })
    }

    /// Its first pixel.
    pub(crate) fn first(&self) -> u16 {
        self.line(0).next().unwrap_or(0)
    }

    /// Line `y`'s pixels; none past the last line.
    fn line(&self, y: usize) -> impl Iterator<Item = u16> + '_ {
        let bytes = self.layout.width as usize * 2;
        let line = self.pixels.chunks_exact(bytes).nth(y).unwrap_or_default();
        line.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]]))
    }
}

/// The scanned display's glass: black where the panel shows nothing or gets no picture. A panel that shows a small
/// picture of its own shows that.
impl FrameSource for Fab {
    fn size(&self) -> (u16, u16) {
        let view = self.d.screens.scanned.as_ref().map(|s| s.facts.view);
        view.map_or((0, 0), |v| (v.cols, v.rows))
    }

    /// The panel's changes, and while it is lit the controller's: each frame may show another picture.
    fn generation(&self) -> u64 {
        let Some(s) = &self.d.screens.scanned else { return 0 };
        let lcd = &self.d.lcd;
        let frames = lcd.n_frames.wrapping_mul(2) | u64::from(lcd.running);
        s.panel.generation().wrapping_shl(40) ^ if s.panel.lit() { frames } else { 0 }
    }

    fn format(&self) -> PixelFormat {
        PixelFormat::Rgb565
    }

    /// Each colour scaled as [`Lcd::render_rgb888`] scales it.
    fn rgb888(&self, out: &mut [u8]) -> bool {
        let (cols, rows) = self.size();
        let (cols, rows) = (usize::from(cols), usize::from(rows));
        let Some(out) = out.get_mut(..cols * rows * 3) else {
            return false;
        };
        out.fill(0);
        let Some(s) = &self.d.screens.scanned else { return true };
        let (row, col) = (usize::from(s.facts.view.org_row), usize::from(s.facts.view.org_col));
        if let Port::Registers(panel) = &s.panel
            && panel.shows_small()
        {
            for (y, to) in out.chunks_exact_mut(cols * 3).enumerate() {
                for (px, colours) in to.chunks_exact_mut(3).zip(panel.small_row(row + y).skip(col)) {
                    px.copy_from_slice(&colours.map(|there| if there { 0xFF } else { 0 }));
                }
            }
            return true;
        }
        let Some(p) = self.picture().filter(|_| s.panel.lit()) else {
            return true;
        };
        for (y, to) in out.chunks_exact_mut(cols * 3).enumerate() {
            let fixed = match self.d.lcd.shows((row + y) as u32) {
                Line::Memory => None,
                Line::Fixed(v) => Some(v),
            };
            for (px, v) in to.chunks_exact_mut(3).zip(p.line(row + y).skip(col)) {
                let v = u32::from(fixed.unwrap_or(v));
                px[0] = ((v >> 11) * 255 / 31) as u8;
                px[1] = ((v >> 5 & 0x3F) * 255 / 63) as u8;
                px[2] = ((v & 0x1F) * 255 / 31) as u8;
            }
        }
        true
    }
}
