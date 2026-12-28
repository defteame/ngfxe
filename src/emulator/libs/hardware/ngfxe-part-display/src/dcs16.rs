// SPDX-License-Identifier: MPL-2.0

//! A display controller on a DCS command set with 16-bit column and page addresses, its RAM the size of its panel
//! ([`Dcs16`]): the panel of the WD2 boards' display port, which the PDA generation's 8080 transport
//! ([`crate::parallel`]) feeds.
//!
//! The 7610's drivers speak to it in the MIPI DCS form (`CASET` and `PASET` take four operands each, a 16-bit start and
//! end, high byte first) where [`crate::Lcd`]'s controllers take two \[C:fw: the boot's and `lcd.ldd`'s window
//! routines on 4.0421.4 (`lcd.ldd` `0x5040DC24`, `0x5040DBE0`) pack both values high byte first; C:run: the boot sends
//! `2A 00 00 00 AF` and `2B 00 00 00 CF`\]. So it is its own model, with its own section (`lcd.dcs16`), and
//! [`crate::Lcd`] and its panels stay as they are. The names are the DCS set's \[R: MIPI DCS\], read against what the
//! drivers send.
//!
//! What it models ([`Dcs16Panel`] gives the panel's RAM and id):
//!
//! - `RDDID` (`0x04`): the dummy byte, then the panel's three id bytes \[C:fw: the boot and `lcd.ldd` (`0x5040DF7C`)
//!   read four bytes after it and keep the last three\];
//! - `RDDST` (`0x09`): the dummy byte, then the display's status, 32 bits from the controller's own state, the most
//!   significant byte first ([`Dcs16::status`]) \[C:fw: `lcd.ldd` (`0x5040DEE8`) reads five bytes after it and keeps the
//!   last four so\];
//! - `CASET`, `PASET`, `RAMWR`: the window and the pixels into it, columns fastest; past the window's last page the
//!   cursor goes back to its first \[S: no driver writes past its window\];
//! - `COLMOD`: at `0x05`, 16 bits a pixel (RGB565), two bytes each, the high byte first \[C:run: the boot's frame and
//!   the screen buffer `lcd.ldd` sends render right only so\]; at `0x03`, 12 bits a pixel (RGB444), two pixels in three
//!   bytes, red highest \[R: ST7735S V1.1 §9.8.2\], each widened by the colour table as it is stored. Both phones'
//!   `lcd.ldd` sets it while the screen is in 4,096 colours, which a program's window may ask for, and the 6600's boot
//!   draws its first frame so \[C:fw: 5.53.0 `0x503F2F44`, 4.0421.4 `0x5040DDDC`; C:run\]. At any other value `RAMWR`'s
//!   bytes are dropped and counted \[S: neither driver sets one\];
//! - `RGBSET` (`0x2D`): the colour table, sixteen levels each of red, green and blue, a byte a level \[C:fw: 5.53.0 sends
//!   48 operands from `0x503FB0DC`, 4.0421.4 has 48 at `0x50411AB0`; the greens are the sixteen that reach past five
//!   bits\]. It widens the pixels written after it and leaves the RAM as it is \[R: ST7735S V1.1 §10.1.23\];
//! - `SLPIN`/`SLPOUT`, `DISPOFF`/`DISPON`, `IDMOFF`/`IDMON` (eight colours, the top bit of each channel), `TEOFF`/`TEON`
//!   (stored); `MADCTL` stored and not applied;
//! - `PTLAR` (`0x30`), `PTLON` (`0x12`) and `NORON`: the partial area's first and last row, sixteen bits each, the high
//!   byte first, and the mode that shows those rows alone \[C:fw: 5.53.0 `0x503F3020`; R: ST7735S V1.1 §10.1.25\]; the
//!   others are off as an unlit glass is \[S\], the RAM as it was;
//! - `RAMRD` (`0x2E`): a dummy byte, then the window's pixels from its first, two bytes each: RGB565, the high byte
//!   first, or at 12 bits as the panel does it ([`Dcs16Panel::reads_565`]) \[C:fw: `lcd.ldd` writes a row, reads it
//!   back and compares, 5.53.0 `0x503F372C`, 4.0421.4 `0x504076D4`; `0x503F332C` and `0x504072E8` read one pixel so\];
//! - `NOP` (`0x00`), which ends a memory write as any command does \[C:run: `lcd.ldd` sends it after each of its
//!   transfers to the panel; C:fw: its routine at `0x5040BB24` writes the port's set-up word `0x42200000`, then a
//!   `FIFO` word of 0\].
//!
//! Four commands are declared and do nothing. The contrast, `0x25`, and the gamma curve, `0x26`, change the panel's
//! voltages and no pixel: the 6600's `lcd.ldd` sends `0x25` with `0x3F` behind its colour table, and `0x26` with 1 or 2
//! beside `NORON` \[C:fw: 5.53.0 `0x503F3088`, `0x503F3108`, `0x503F3124`\]. The two others are the 7610's panel's,
//! `0x24` with one operand and `0xD0` with none. Its drivers send them only for the panel classes 1, 2 and 4 (Sharp's
//! id byte `0x83` and an unknown panel), `0x24` with `0x1E` beside `NORON`, `0x0F` in a second mode and `0x05` beside
//! `IDMON` \[C:fw: `lcd.ldd` `0x50406AF0`–`0x50406B40`, `0x5040A70C`, `0x5040B7F4`\]; what they set is not read \[U\]
//! (known-limitations row `ngfxe-part-display::lcd.dcs16`).
//! Any other command is unknown: counted, its operands absorbed.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::surface::PixelFormat;
use ngfxe_emu_core::{Effects, Fidelity, FrameSource, ResetKind, ResultCode, Rung};
use ngfxe_emu_state::{Skip, Visit, Visitor};

use crate::geometry::{COLMOD_12BPP, COLMOD_16BPP, PIXEL_OFF};

/// One panel of this controller: its RAM, which its glass shows whole, and its id.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Dcs16Panel {
    /// Its catalogue name.
    pub name: &'static str,
    /// The RAM's columns (`CASET`'s range): the glass's width.
    pub cols: u16,
    /// The RAM's rows (`PASET`'s range): the glass's height.
    pub rows: u16,
    /// What `RDDID` answers after its dummy byte: ID1, ID2, ID3.
    pub id: [u8; 3],
    /// `RAMRD` answers RGB565 at 12 bits a pixel as at 16; where false, red and green, then blue.
    pub reads_565: bool,
}

/// The panels of this controller.
pub static DCS16_PANELS: [Dcs16Panel; 2] = [
    // The 7610's display module 4850831, a 176 x 208 TFT, its controller named nowhere [C:fw: the service documents
    // name the module; the boot fills 176 x 208, and every window the drivers open lies inside it]. Its id is not read:
    // zero [S], which the boot and lcd.ldd sort as an unknown panel, their class 1 (lcd.ldd's table, 0x5040DA18, names
    // classes by ID1 0x29, 0x45 and 0x83 and ID3 0x01, 0x10, 0x11 and 0x14; class 1 is also Sharp's ID3 0x01). A unit
    // runs with class 1 too [C:hw: its variant object's word at +0x7C, where the kernel keeps the boot's class], so the
    // zero gives the unit's class, though not its id. With ID2 zero lcd.ldd takes RAMRD's answer for RGB565 at 12 bits
    // too [C:fw: 0x504077A0, 0x50407310].
    Dcs16Panel {
        name: "4850831",
        cols: 176,
        rows: 208,
        id: [0; 3],
        reads_565: true,
    },
    // The 6600's module also uses four-byte CASET and PASET, RAMWR and RDDST [C:fw: lcd.ldd in 5.53.0,
    // command helper at 0x503F8978]. The controller id is unknown. Return zero [S], selecting the driver's
    // fallback class (3.42.1 at 0x503F0B58 tests ID1 against 0x83), its class 8 in 5.53.0 [C:run], whose set-up is
    // RGBSET and SETCON (0x503F3088). For any class but 4 the driver takes RAMRD's answer at 12 bits for red and
    // green, then blue [C:fw: 0x503F3874].
    Dcs16Panel {
        name: "4850343",
        cols: 176,
        rows: 208,
        id: [0; 3],
        reads_565: false,
    },
];

/// The panel of this controller called `name`.
#[must_use]
pub fn dcs16_panel_by_name(name: &str) -> Option<&'static Dcs16Panel> {
    DCS16_PANELS.iter().find(|p| p.name == name)
}

/// The byte sent before a read's answer \[S\]: the drivers drop it, so nothing observes its value.
const DUMMY_BYTE: u8 = 0x00;

/// The read-back queue's length: `RDDST`'s dummy byte and its four status bytes, the longest answer.
pub const READ_QUEUE: usize = 5;

/// `RDDST`'s bits, as the DCS-class controllers lay them out \[D: the DCS status layout, Sitronix ST7735R V0.2
/// §10.1.4\]. The 7610's controller is named nowhere; `lcd.ldd` reads the bits below as such \[C:fw: 4.0421.4\].
pub mod status {
    /// `BSTON`: the booster on. Set out of sleep \[S\]; `lcd.ldd`'s panel check clears it before it compares
    /// (`0x5040AEDC`).
    pub const BSTON: u32 = 1 << 31;
    /// `MY`, `MX`, `MV`, `ML`, `RGB` and `MH`: `MADCTL`'s bits 7–2 \[C:fw: `lcd.ldd`'s panel check writes `MADCTL`
    /// `0xC0` or `0x14`, then wants `MY` and `MX`, or `ML` and `MH`, as it wrote them (`0x5040AE1C`–`0x5040AEB8`)\].
    pub const MADCTL_SHIFT: u32 = 23;
    /// The `MADCTL` bits the status carries.
    pub const MADCTL_BITS: u8 = 0xFC;
    /// `IFPF`: `COLMOD`'s interface pixel format, bits 22–20 \[C:fw: `lcd.ldd` takes 3 for 12 bits a pixel and 5 for 16
    /// (`0x50407E8C`), the values it writes to `COLMOD`\].
    pub const IFPF_SHIFT: u32 = 20;
    /// `IDMON`: idle mode.
    pub const IDMON: u32 = 1 << 19;
    /// `PTLON`: partial mode \[C:fw: `lcd.ldd` reads it (`0x50407894`; 5.53.0 `0x503F395C`)\].
    pub const PTLON: u32 = 1 << 18;
    /// `SLPOUT`: out of sleep \[C:fw: `lcd.ldd` reads it (`0x50407894`, `0x5040AEC4`)\].
    pub const SLPOUT: u32 = 1 << 17;
    /// `NORON`: normal mode, clear in partial mode \[R: ST7735S V1.1 §10.1.4\].
    pub const NORON: u32 = 1 << 16;
    /// `DISON`: the display on \[C:fw: `lcd.ldd` reads it (`0x50407894`, `0x5040AEC4`)\].
    pub const DISON: u32 = 1 << 10;
    /// `TEON`: the tearing line on.
    pub const TEON: u32 = 1 << 9;
    /// `GCS`: the gamma curve, bits 8 to 6: 0 to 3 for `GAMSET`'s bits 0 to 3 \[R: ST7735R V0.2 §10.1.4; C:fw: the
    /// 9500's driver wants there the curve it asked for (05.22's `VideoDriver.dll`, `0x5005752C`)\].
    pub const GCS_SHIFT: u32 = 6;
    /// `TEM`: the tearing line's mode, `TEON`'s operand's bit 0.
    pub const TEM: u32 = 1 << 5;
}

/// The opcodes, by the DCS set's names \[R\].
pub mod op {
    /// `NOP`: nothing but the end of a memory write.
    pub const NOP: u8 = 0x00;
    /// `RDDID`: the read of the panel's three id bytes.
    pub const RDDID: u8 = 0x04;
    /// `RDDST`: the read of the display's status, 32 bits.
    pub const RDDST: u8 = 0x09;
    /// `SLPIN`.
    pub const SLPIN: u8 = 0x10;
    /// `SLPOUT`.
    pub const SLPOUT: u8 = 0x11;
    /// `PTLON`: partial mode, the partial area's rows alone.
    pub const PTLON: u8 = 0x12;
    /// `NORON`: normal mode, every row.
    pub const NORON: u8 = 0x13;
    /// The 7610's panel's first vendor command, one operand \[U\].
    pub const VND_24: u8 = 0x24;
    /// `SETCON`: the contrast, one operand \[R: the PCF8833's, as [`crate::cmds::op::SETCON`]\].
    pub const SETCON: u8 = 0x25;
    /// `GAMSET`: the gamma curve, one operand, a bit a curve.
    pub const GAMSET: u8 = 0x26;
    /// `DISPOFF`.
    pub const DISPOFF: u8 = 0x28;
    /// `DISPON`.
    pub const DISPON: u8 = 0x29;
    /// `CASET`: the first and last columns, 16 bits each, high byte first.
    pub const CASET: u8 = 0x2A;
    /// `PASET`: the first and last rows (pages), 16 bits each.
    pub const PASET: u8 = 0x2B;
    /// `RAMWR`: pixels into the window.
    pub const RAMWR: u8 = 0x2C;
    /// `RGBSET`: the colour table of the 12-bit pixels, 48 operands.
    pub const RGBSET: u8 = 0x2D;
    /// `RAMRD`: the pixels of the window read back.
    pub const RAMRD: u8 = 0x2E;
    /// `PTLAR`: the partial area, its first and last row.
    pub const PTLAR: u8 = 0x30;
    /// `TEOFF`.
    pub const TEOFF: u8 = 0x34;
    /// `TEON`: one operand, the line's mode.
    pub const TEON: u8 = 0x35;
    /// `MADCTL`: one operand, stored.
    pub const MADCTL: u8 = 0x36;
    /// `IDMOFF`.
    pub const IDMOFF: u8 = 0x38;
    /// `IDMON`.
    pub const IDMON: u8 = 0x39;
    /// `COLMOD`: one operand, the pixel format.
    pub const COLMOD: u8 = 0x3A;
    /// The 7610's panel's second vendor command, no operand \[U\].
    pub const VND_D0: u8 = 0xD0;
}

/// A command's operand count where it streams until the next command (`RAMWR`).
pub const NARGS_STREAM: u8 = 0xFF;

/// One command of the table.
#[derive(Copy, Clone, Debug)]
pub struct Dcs16Cmd {
    /// The opcode.
    pub op: u8,
    /// The DCS set's name, or the vendor command's.
    pub name: &'static str,
    /// Its operands, or [`NARGS_STREAM`].
    pub nargs: u8,
    /// L1 modelled; L0 declared, doing nothing.
    pub rung: Rung,
}

const fn cmd(op: u8, name: &'static str, nargs: u8, rung: Rung) -> Dcs16Cmd {
    Dcs16Cmd { op, name, nargs, rung }
}

/// The commands the controller takes.
pub const COMMANDS: &[Dcs16Cmd] = &[
    cmd(op::NOP, "NOP", 0, Rung::L1),
    cmd(op::RDDID, "RDDID", 0, Rung::L1),
    cmd(op::RDDST, "RDDST", 0, Rung::L1),
    cmd(op::SLPIN, "SLPIN", 0, Rung::L1),
    cmd(op::SLPOUT, "SLPOUT", 0, Rung::L1),
    cmd(op::PTLON, "PTLON", 0, Rung::L1),
    cmd(op::NORON, "NORON", 0, Rung::L1),
    cmd(op::VND_24, "VND_24", 1, Rung::L0),
    cmd(op::SETCON, "SETCON", 1, Rung::L0),
    cmd(op::GAMSET, "GAMSET", 1, Rung::L0),
    cmd(op::DISPOFF, "DISPOFF", 0, Rung::L1),
    cmd(op::DISPON, "DISPON", 0, Rung::L1),
    cmd(op::CASET, "CASET", 4, Rung::L1),
    cmd(op::PASET, "PASET", 4, Rung::L1),
    cmd(op::RAMWR, "RAMWR", NARGS_STREAM, Rung::L1),
    cmd(op::RGBSET, "RGBSET", LEVELS as u8, Rung::L1),
    cmd(op::RAMRD, "RAMRD", 0, Rung::L1),
    cmd(op::PTLAR, "PTLAR", 4, Rung::L1),
    cmd(op::TEOFF, "TEOFF", 0, Rung::L1),
    cmd(op::TEON, "TEON", 1, Rung::L1),
    cmd(op::MADCTL, "MADCTL", 1, Rung::L1),
    cmd(op::IDMOFF, "IDMOFF", 0, Rung::L1),
    cmd(op::IDMON, "IDMON", 0, Rung::L1),
    cmd(op::COLMOD, "COLMOD", 1, Rung::L1),
    cmd(op::VND_D0, "VND_D0", 0, Rung::L0),
];

/// Each opcode's place in [`COMMANDS`], past its end for one the controller does not take: every byte of a picture asks
/// for its command, so the list's length must not count.
const PLACES: [u8; 256] = {
    let mut t = [u8::MAX; 256];
    let mut k = 0;
    while k < COMMANDS.len() {
        t[COMMANDS[k].op as usize] = k as u8;
        k += 1;
    }
    t
};

/// The command `op`, if the controller takes it.
#[must_use]
pub fn command(op: u8) -> Option<&'static Dcs16Cmd> {
    PLACES.get(usize::from(op)).and_then(|&k| COMMANDS.get(usize::from(k)))
}

/// The colour table's levels: sixteen of red, sixteen of green, sixteen of blue.
pub const LEVELS: usize = 48;

/// The colour table at power-on: each level's top bits repeated below, so that black stays black and white white
/// \[D: the table 4.0421.4's `lcd.ldd` has for the panels it sends one (`0x50411AB0`); a controller of the class starts
/// with none to rely on, R: ST7735S V1.1 §10.1.23, and the 7610's panel class gets none\].
const POWER_ON_LEVELS: [u8; LEVELS] = {
    let mut t = [0; LEVELS];
    let mut k = 0;
    while k < 16 {
        let v = k as u8;
        t[k] = v << 1 | v >> 3;
        t[16 + k] = v << 2 | v >> 2;
        t[32 + k] = v << 1 | v >> 3;
        k += 1;
    }
    t
};

/// The section's version: 3 since it holds the colour table, the partial area and a 12-bit pixel's second byte.
pub const STATE_VERSION: u32 = 3;
/// The controller's section leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lcd.dcs16", STATE_VERSION);

/// The controller and its panel's glass. [`Visit`] saves every field but the panel, in the order below.
#[derive(Clone, Debug)]
pub struct Dcs16 {
    /// The panel (wiring: the board's).
    panel: &'static Dcs16Panel,
    /// The RAM, row-major, one RGB565 cell a pixel; 0 at power-on \[S\].
    ram: Box<[u16]>,
    /// Bumped by every painted cell, every change of what the glass shows, and every reset.
    pub fb_generation: u64,
    /// The current command's opcode.
    pub cur_op: u8,
    /// A command has been seen since the reset.
    pub have_cmd: bool,
    /// The next operand's index.
    pub param_ix: u16,
    /// The operands of the current command so far, past its fourth not kept (stale past `param_ix`).
    pub args: [u8; 4],
    /// `CASET`'s first column.
    pub col_start: u16,
    /// `CASET`'s last column.
    pub col_end: u16,
    /// `PASET`'s first row.
    pub page_start: u16,
    /// `PASET`'s last row.
    pub page_end: u16,
    /// The cursor's column.
    pub wr_col: u16,
    /// The cursor's row.
    pub wr_page: u16,
    /// The byte before in a pixel on its way (stale when `pix_n` is 0).
    pub pix_hi: u8,
    /// The bytes since the last whole pixel or pair: at 16 bits 0 or 1, at 12 bits 0, 1 or 2.
    pub pix_n: u8,
    /// The read-back queue (stale past `rd_tail`).
    pub rd_q: [u8; READ_QUEUE],
    /// The queue's head.
    pub rd_head: u8,
    /// The queue's tail.
    pub rd_tail: u8,
    /// `COLMOD`.
    pub colmod: u8,
    /// The colour table (`RGBSET`): what each level of a 12-bit pixel's red, green and blue is stored as.
    pub levels: [u8; LEVELS],
    /// Partial mode: only the partial area is lit.
    pub partial_mode: bool,
    /// `PTLAR`'s first row.
    pub ptl_start: u16,
    /// `PTLAR`'s last row.
    pub ptl_end: u16,
    /// `MADCTL` (stored, not applied).
    pub madctl: u8,
    /// Out of sleep.
    pub sleep_out: bool,
    /// The display is on.
    pub display_on: bool,
    /// Idle mode: eight colours.
    pub idle_mode: bool,
    /// `TEON`: the tearing line is on (stored).
    pub te_on: bool,
    /// `TEON`'s operand (stored).
    pub te_mode: u8,
    /// The panel's reset line, active low.
    pub reset_pin: bool,
    /// Command bytes.
    pub n_cmds: u64,
    /// Operand bytes.
    pub n_params: u64,
    /// Commands the table does not carry.
    pub n_unknown_cmds: u64,
    /// Commands declared and doing nothing ([`Rung::L0`] in [`COMMANDS`]).
    pub n_declared_cmds: u64,
    /// Operand bytes with no command before them.
    pub n_orphan_params: u64,
    /// Operands past a command's count (counted, never refused).
    pub n_param_overrun: u64,
    /// Reads with nothing queued.
    pub n_starved_reads: u64,
    /// Pixels stored.
    pub n_pixels: u64,
    /// Pixels dropped outside the window or the RAM, and `RAMWR` bytes at a `COLMOD` other than 16 or 12 bits.
    pub n_pixels_dropped: u64,
}

impl Dcs16 {
    /// The controller's fidelity: the commands its panel's drivers send, decoded into its RAM; four declared, doing
    /// nothing (row `ngfxe-part-display::lcd.dcs16`).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "lcd.dcs16",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The controller of `panel` at power-on, its reset line released.
    ///
    /// # Errors
    ///
    /// [`ResultCode::ErrInval`] for a panel of no cell; [`ResultCode::ErrNomem`] where the RAM cannot be had.
    pub fn new(panel: &'static Dcs16Panel) -> Result<Dcs16, ResultCode> {
        let cells = usize::from(panel.cols) * usize::from(panel.rows);
        if cells == 0 {
            return Err(ResultCode::ErrInval);
        }
        let mut ram = Vec::new();
        ram.try_reserve_exact(cells).map_err(|_| ResultCode::ErrNomem)?;
        ram.resize(cells, 0u16);
        let mut d = Dcs16 {
            panel,
            ram: ram.into_boxed_slice(),
            fb_generation: 0,
            cur_op: 0,
            have_cmd: false,
            param_ix: 0,
            args: [0; 4],
            col_start: 0,
            col_end: 0,
            page_start: 0,
            page_end: 0,
            wr_col: 0,
            wr_page: 0,
            pix_hi: 0,
            pix_n: 0,
            rd_q: [0; READ_QUEUE],
            rd_head: 0,
            rd_tail: 0,
            colmod: COLMOD_16BPP,
            levels: POWER_ON_LEVELS,
            partial_mode: false,
            ptl_start: 0,
            ptl_end: 0,
            madctl: 0,
            sleep_out: false,
            display_on: false,
            idle_mode: false,
            te_on: false,
            te_mode: 0,
            reset_pin: true,
            n_cmds: 0,
            n_params: 0,
            n_unknown_cmds: 0,
            n_declared_cmds: 0,
            n_orphan_params: 0,
            n_param_overrun: 0,
            n_starved_reads: 0,
            n_pixels: 0,
            n_pixels_dropped: 0,
        };
        d.power_on_state();
        Ok(d)
    }

    /// The panel.
    #[must_use]
    pub const fn panel(&self) -> &'static Dcs16Panel {
        self.panel
    }

    /// The RAM, row-major (`page * cols + col`).
    #[must_use]
    pub fn ram(&self) -> &[u16] {
        &self.ram
    }

    /// One cell; 0 outside the RAM.
    #[must_use]
    pub fn ram_cell(&self, page: u16, col: u16) -> u16 {
        if page >= self.panel.rows || col >= self.panel.cols {
            return 0;
        }
        self.ram
            .get(usize::from(page) * usize::from(self.panel.cols) + usize::from(col))
            .copied()
            .unwrap_or(0)
    }

    /// Everything a controller reset restores, RAM included; the counters and the stale bytes stay.
    fn power_on_state(&mut self) {
        self.ram.fill(0);
        self.fb_generation = self.fb_generation.wrapping_add(1);
        self.cur_op = 0;
        self.have_cmd = false;
        self.param_ix = 0;
        // the whole RAM [S: DCS's default]
        self.col_start = 0;
        self.col_end = self.panel.cols - 1;
        self.page_start = 0;
        self.page_end = self.panel.rows - 1;
        self.wr_col = 0;
        self.wr_page = 0;
        self.pix_n = 0;
        self.rd_head = 0;
        self.rd_tail = 0;
        self.colmod = COLMOD_16BPP;
        self.levels = POWER_ON_LEVELS;
        // the partial area every row [R: ST7735S V1.1 §10.1.25]
        self.partial_mode = false;
        self.ptl_start = 0;
        self.ptl_end = self.panel.rows - 1;
        self.madctl = 0;
        self.sleep_out = false;
        self.display_on = false;
        self.idle_mode = false;
        self.te_on = false;
        self.te_mode = 0;
    }

    /// A reset of `kind`: a power-on reset restores the power-on state and releases the reset line; no other reset
    /// reaches the panel.
    pub fn reset(&mut self, kind: ResetKind) {
        match kind {
            ResetKind::PowerOn => {
                self.power_on_state();
                self.reset_pin = true;
            }
            ResetKind::Purx | ResetKind::Block | ResetKind::Software => {}
        }
    }

    /// The panel's reset line, active low: its rising edge resets the controller, RAM lost \[D\]; held low the glass is
    /// dark.
    pub fn reset_pin(&mut self, level_high: bool) {
        let was = self.reset_pin;
        self.reset_pin = level_high;
        if !was && level_high {
            self.power_on_state();
        } else if was != level_high {
            self.glass_changed();
        }
    }

    fn glass_changed(&mut self) {
        self.fb_generation = self.fb_generation.wrapping_add(1);
    }

    // --- the link ------------------------------------------------------------------------------------------------

    /// One byte from the link: `dc_data` false a command, true an operand. A command ends the last one's operands and
    /// any read; an unknown command is counted and its operands absorbed.
    pub fn write(&mut self, dc_data: bool, byte: u8) {
        if !dc_data {
            self.n_cmds = self.n_cmds.wrapping_add(1);
            self.cur_op = byte;
            self.have_cmd = true;
            self.param_ix = 0;
            self.pix_n = 0;
            self.rd_head = 0;
            self.rd_tail = 0;
            match command(byte) {
                None => self.n_unknown_cmds = self.n_unknown_cmds.wrapping_add(1),
                Some(c) if c.rung == Rung::L0 => self.n_declared_cmds = self.n_declared_cmds.wrapping_add(1),
                Some(_) => self.on_command(byte),
            }
            return;
        }
        self.n_params = self.n_params.wrapping_add(1);
        if !self.have_cmd {
            self.n_orphan_params = self.n_orphan_params.wrapping_add(1);
            return;
        }
        let ix = self.param_ix;
        self.param_ix = self.param_ix.wrapping_add(1);
        let Some(c) = command(self.cur_op) else {
            return;
        };
        if c.nargs != NARGS_STREAM && ix >= u16::from(c.nargs) {
            self.n_param_overrun = self.n_param_overrun.wrapping_add(1);
            return;
        }
        if let Some(a) = self.args.get_mut(usize::from(ix)) {
            *a = byte;
        }
        if c.rung == Rung::L1 {
            self.on_operand(ix, byte);
        }
    }

    /// The next read-back byte: `(true, byte)` when one is queued; otherwise the read is starved, counted, and the byte
    /// is the machine's fault value.
    pub fn read(&mut self, fx: &Effects) -> (bool, u8) {
        if self.rd_head >= self.rd_tail && self.have_cmd && self.cur_op == op::RAMRD {
            self.queue_pixel();
        }
        if self.rd_head < self.rd_tail {
            let b = self.rd_q.get(usize::from(self.rd_head)).copied().unwrap_or(0);
            self.rd_head += 1;
            return (true, b);
        }
        self.n_starved_reads = self.n_starved_reads.wrapping_add(1);
        (false, fx.fault_value(1) as u8)
    }

    /// A modelled command's word.
    fn on_command(&mut self, op: u8) {
        match op {
            op::RDDID => {
                let [a, b, c] = self.panel.id;
                self.rd_q = [DUMMY_BYTE, a, b, c, 0];
                self.rd_tail = 4;
            }
            op::RDDST => {
                let [a, b, c, d] = self.status().to_be_bytes();
                self.rd_q = [DUMMY_BYTE, a, b, c, d];
                self.rd_tail = READ_QUEUE as u8;
            }
            op::SLPIN => self.set_glass(|d| d.sleep_out = false),
            op::SLPOUT => self.set_glass(|d| d.sleep_out = true),
            op::DISPOFF => self.set_glass(|d| d.display_on = false),
            op::DISPON => self.set_glass(|d| d.display_on = true),
            op::PTLON => self.set_glass(|d| d.partial_mode = true),
            op::NORON => self.set_glass(|d| d.partial_mode = false),
            op::IDMOFF => self.set_glass(|d| d.idle_mode = false),
            op::IDMON => self.set_glass(|d| d.idle_mode = true),
            op::TEOFF => self.te_on = false,
            op::TEON => self.te_on = true,
            op::RAMWR => {
                self.wr_col = self.col_start;
                self.wr_page = self.page_start;
            }
            op::RAMRD => {
                self.wr_col = self.col_start;
                self.wr_page = self.page_start;
                self.rd_q = [DUMMY_BYTE, 0, 0, 0, 0];
                self.rd_tail = 1;
            }
            // NOP: the memory write ended above, as by any command; CASET, PASET, MADCTL, COLMOD, RGBSET, PTLAR act on
            // their operands
            _ => {}
        }
    }

    fn set_glass(&mut self, f: impl FnOnce(&mut Dcs16)) {
        f(self);
        self.glass_changed();
    }

    /// A modelled command's operand `ix`.
    fn on_operand(&mut self, ix: u16, byte: u8) {
        let pair = |args: [u8; 4], k: usize| u16::from_be_bytes([args[k], args[k + 1]]);
        match (self.cur_op, ix) {
            (op::CASET, 1) => self.col_start = pair(self.args, 0),
            (op::CASET, 3) => self.col_end = pair(self.args, 2),
            (op::PASET, 1) => self.page_start = pair(self.args, 0),
            (op::PASET, 3) => self.page_end = pair(self.args, 2),
            (op::RAMWR, _) => self.ramwr_byte(byte),
            (op::PTLAR, 3) => {
                let [a, b, c, d] = self.args;
                self.ptl_start = u16::from_be_bytes([a, b]);
                self.ptl_end = u16::from_be_bytes([c, d]);
                self.glass_changed();
            }
            (op::TEON, 0) => self.te_mode = byte,
            (op::MADCTL, 0) => self.madctl = byte,
            (op::COLMOD, 0) => self.colmod = byte,
            (op::RGBSET, _) => {
                if let Some(level) = self.levels.get_mut(usize::from(ix)) {
                    *level = byte;
                }
            }
            _ => {}
        }
    }

    /// A `RAMWR` byte: at 16 bits, two a pixel, the high byte first; at another `COLMOD`, [`Dcs16::ramwr_byte_else`]'s.
    #[inline]
    fn ramwr_byte(&mut self, b: u8) {
        if self.colmod != COLMOD_16BPP {
            self.ramwr_byte_else(b);
            return;
        }
        if self.pix_n == 0 {
            self.pix_hi = b;
            self.pix_n = 1;
            return;
        }
        self.pix_n = 0;
        self.store_pixel(u16::from_be_bytes([self.pix_hi, b]));
    }

    /// A `RAMWR` byte not at 16 bits: at 12, three a pair of pixels, the first pixel whole at the second byte; at
    /// another `COLMOD`, dropped and counted.
    #[inline(never)]
    fn ramwr_byte_else(&mut self, b: u8) {
        if self.colmod != COLMOD_12BPP {
            self.n_pixels_dropped = self.n_pixels_dropped.wrapping_add(1);
            return;
        }
        let pair = u16::from_be_bytes([self.pix_hi, b]);
        self.pix_hi = b;
        let n = self.pix_n;
        self.pix_n = if n >= 2 { 0 } else { n + 1 };
        match n {
            0 => {}
            1 => self.store_pixel(self.widened(pair >> 4)),
            _ => self.store_pixel(self.widened(pair & 0x0FFF)),
        }
    }

    /// The RAM's cell of the 12-bit pixel `v`, red highest, by the colour table.
    fn widened(&self, v: u16) -> u16 {
        let level = |base: usize, shift: u32| {
            let at = base + usize::from((v >> shift) & 0xF);
            u16::from(self.levels.get(at).copied().unwrap_or(0))
        };
        (level(0, 8) & 0x1F) << 11 | (level(16, 4) & 0x3F) << 5 | level(32, 0) & 0x1F
    }

    /// Queues the two bytes `RAMRD` answers for the pixel at the cursor, and moves the cursor on: at 16 bits RGB565,
    /// the high byte first; at 12, the same or red and green, then blue in the high half, each the top four bits of its
    /// cell's ([`Dcs16Panel::reads_565`]). Outside the RAM, under an empty window or at another `COLMOD` nothing is
    /// queued, and the read is starved.
    fn queue_pixel(&mut self) {
        if self.page_start > self.page_end
            || self.col_start > self.col_end
            || self.wr_page >= self.panel.rows
            || self.wr_col >= self.panel.cols
        {
            return;
        }
        let v = self.ram_cell(self.wr_page, self.wr_col);
        let bytes = match self.colmod {
            COLMOD_16BPP => v,
            COLMOD_12BPP if self.panel.reads_565 => v,
            COLMOD_12BPP => v & 0xF000 | (v & 0x0780) << 1 | (v & 0x001E) << 3,
            _ => return,
        };
        let [a, b] = bytes.to_be_bytes();
        self.rd_q = [a, b, 0, 0, 0];
        self.rd_head = 0;
        self.rd_tail = 2;
        self.advance();
    }

    /// Stores a pixel at the cursor and moves it on. A pixel outside the RAM or under an empty window is dropped.
    fn store_pixel(&mut self, v: u16) {
        let (cols, rows) = (self.panel.cols, self.panel.rows);
        if self.page_start > self.page_end || self.col_start > self.col_end {
            self.n_pixels_dropped = self.n_pixels_dropped.wrapping_add(1);
            return;
        }
        let at = usize::from(self.wr_page) * usize::from(cols) + usize::from(self.wr_col);
        match self.ram.get_mut(at) {
            Some(cell) if self.wr_page < rows && self.wr_col < cols => {
                *cell = v;
                self.n_pixels = self.n_pixels.wrapping_add(1);
                self.fb_generation = self.fb_generation.wrapping_add(1);
            }
            _ => self.n_pixels_dropped = self.n_pixels_dropped.wrapping_add(1),
        }
        self.advance();
    }

    /// Moves the cursor on: columns fastest, then the next row, past the window's last row back to its first \[S\].
    #[inline]
    fn advance(&mut self) {
        if self.wr_col >= self.col_end {
            self.wr_col = self.col_start;
            self.wr_page = if self.wr_page >= self.page_end {
                self.page_start
            } else {
                self.wr_page + 1
            };
        } else {
            self.wr_col += 1;
        }
    }

    // --- the glass -----------------------------------------------------------------------------------------------

    /// Whether the glass shows the RAM: out of reset, out of sleep, display on.
    #[must_use]
    pub const fn lit(&self) -> bool {
        self.reset_pin && self.sleep_out && self.display_on
    }

    /// Whether `row` is lit in the display mode: every row in normal mode; in partial mode the partial area's, which
    /// goes round the RAM's end where its last row is before its first \[R: ST7735S V1.1 §10.1.25\].
    const fn row_lit(&self, row: u16) -> bool {
        let (from, to) = (self.ptl_start <= row, row <= self.ptl_end);
        !self.partial_mode
            || if self.ptl_start <= self.ptl_end {
                from && to
            } else {
                from || to
            }
    }

    /// What `RDDST` answers: the controller's state in the status's bits ([`status`]): the booster and `SLPOUT` out of
    /// sleep, `MADCTL`'s bits 7–2, `COLMOD`'s pixel format, idle mode, partial or normal mode, the display on, the
    /// tearing line and its mode. Scrolling, inversion and the all-pixels modes are not modelled, and the gamma curve
    /// reads its first, so their bits are clear.
    #[must_use]
    pub const fn status(&self) -> u32 {
        let mut s = ((self.madctl & status::MADCTL_BITS) as u32) << status::MADCTL_SHIFT
            | ((self.colmod & 0x07) as u32) << status::IFPF_SHIFT;
        if self.sleep_out {
            s |= status::BSTON | status::SLPOUT;
        }
        s |= if self.partial_mode {
            status::PTLON
        } else {
            status::NORON
        };
        if self.idle_mode {
            s |= status::IDMON;
        }
        if self.display_on {
            s |= status::DISON;
        }
        if self.te_on {
            s |= status::TEON;
        }
        if self.te_mode & 1 != 0 {
            s |= status::TEM;
        }
        s
    }

    /// One pixel as the glass shows it: the RAM's cell, reduced to eight colours in idle mode; black when unlit, and in
    /// partial mode outside the partial area \[S: as an unlit glass; R: the area is not displayed, its colour the
    /// panel's\].
    #[must_use]
    pub fn glass_pixel(&self, row: u16, col: u16) -> u16 {
        if !self.lit() || !self.row_lit(row) {
            return PIXEL_OFF;
        }
        let px = self.ram_cell(row, col);
        if self.idle_mode {
            (if px & 0x8000 != 0 { 0xF800 } else { 0 })
                | (if px & 0x0400 != 0 { 0x07E0 } else { 0 })
                | (if px & 0x0010 != 0 { 0x001F } else { 0 })
        } else {
            px
        }
    }

    /// The glass as RGB888, row-major, three bytes a pixel: RGB565 scaled `× 255 / 31` and `× 255 / 63` (truncating),
    /// as [`crate::Lcd::render_rgb888`] scales it.
    ///
    /// # Errors
    ///
    /// [`ResultCode::ErrInval`] when `out` is shorter than the glass's cells × 3; nothing is written.
    pub fn render_rgb888(&self, out: &mut [u8]) -> Result<(), ResultCode> {
        let (cols, rows) = (usize::from(self.panel.cols), usize::from(self.panel.rows));
        if out.len() < cols * rows * 3 {
            return Err(ResultCode::ErrInval);
        }
        for (k, px) in out.chunks_exact_mut(3).take(cols * rows).enumerate() {
            let p = u32::from(self.glass_pixel((k / cols) as u16, (k % cols) as u16));
            px[0] = (((p >> 11) & 0x1F) * 255 / 31) as u8;
            px[1] = (((p >> 5) & 0x3F) * 255 / 63) as u8;
            px[2] = ((p & 0x1F) * 255 / 31) as u8;
        }
        Ok(())
    }

    /// The glass as RGB888 in a new buffer (for tools and tests, not the step).
    #[must_use]
    pub fn rgb888_frame(&self) -> Vec<u8> {
        let mut out = vec![0u8; usize::from(self.panel.cols) * usize::from(self.panel.rows) * 3];
        let _ = self.render_rgb888(&mut out);
        out
    }
}

/// The glass as a frame source: the RAM whole at the panel's size, RGB565.
impl FrameSource for Dcs16 {
    fn size(&self) -> (u16, u16) {
        (self.panel.cols, self.panel.rows)
    }
    fn generation(&self) -> u64 {
        self.fb_generation
    }
    fn format(&self) -> PixelFormat {
        PixelFormat::Rgb565
    }
    fn rgb888(&self, out: &mut [u8]) -> bool {
        self.render_rgb888(out).is_ok()
    }
}

/// The `lcd.dcs16` section: the panel's size as facts, the RAM whole, then the decoder, the window and the cursor, the
/// read-back queue, the modes, the reset line and the counters. A loaded pixel or queue count that would index past
/// its buffer is refused.
impl Visit for Dcs16 {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.skip(Skip::Wiring); // panel
        v.field("d->panel.cols");
        v.fact(u64::from(self.panel.cols), "the panel's columns");
        v.field("d->panel.rows");
        v.fact(u64::from(self.panel.rows), "the panel's rows");
        v.field("d->ram");
        v.u16s(&mut self.ram);
        v.field("d->fb_generation");
        v.u64(&mut self.fb_generation);
        v.field("d->cur_op");
        v.u8(&mut self.cur_op);
        v.field("d->have_cmd");
        v.bool(&mut self.have_cmd);
        v.field("d->param_ix");
        v.u16(&mut self.param_ix);
        v.field("d->args");
        v.bytes(&mut self.args);
        v.field("d->col_start");
        v.u16(&mut self.col_start);
        v.field("d->col_end");
        v.u16(&mut self.col_end);
        v.field("d->page_start");
        v.u16(&mut self.page_start);
        v.field("d->page_end");
        v.u16(&mut self.page_end);
        v.field("d->wr_col");
        v.u16(&mut self.wr_col);
        v.field("d->wr_page");
        v.u16(&mut self.wr_page);
        v.field("d->pix_hi");
        v.u8(&mut self.pix_hi);
        v.field("d->pix_n");
        v.u8(&mut self.pix_n);
        v.field("d->rd_q");
        v.bytes(&mut self.rd_q);
        v.field("d->rd_head");
        v.u8(&mut self.rd_head);
        v.field("d->rd_tail");
        v.u8(&mut self.rd_tail);
        v.field("d->colmod");
        v.u8(&mut self.colmod);
        v.field("d->levels");
        v.bytes(&mut self.levels);
        v.field("d->partial_mode");
        v.bool(&mut self.partial_mode);
        v.field("d->ptl_start");
        v.u16(&mut self.ptl_start);
        v.field("d->ptl_end");
        v.u16(&mut self.ptl_end);
        v.field("d->madctl");
        v.u8(&mut self.madctl);
        v.field("d->sleep_out");
        v.bool(&mut self.sleep_out);
        v.field("d->display_on");
        v.bool(&mut self.display_on);
        v.field("d->idle_mode");
        v.bool(&mut self.idle_mode);
        v.field("d->te_on");
        v.bool(&mut self.te_on);
        v.field("d->te_mode");
        v.u8(&mut self.te_mode);
        v.field("d->reset_pin");
        v.bool(&mut self.reset_pin);
        v.field("d->n_cmds");
        v.u64(&mut self.n_cmds);
        v.field("d->n_params");
        v.u64(&mut self.n_params);
        v.field("d->n_unknown_cmds");
        v.u64(&mut self.n_unknown_cmds);
        v.field("d->n_declared_cmds");
        v.u64(&mut self.n_declared_cmds);
        v.field("d->n_orphan_params");
        v.u64(&mut self.n_orphan_params);
        v.field("d->n_param_overrun");
        v.u64(&mut self.n_param_overrun);
        v.field("d->n_starved_reads");
        v.u64(&mut self.n_starved_reads);
        v.field("d->n_pixels");
        v.u64(&mut self.n_pixels);
        v.field("d->n_pixels_dropped");
        v.u64(&mut self.n_pixels_dropped);
        if v.loading()
            && v.ok()
            && (self.pix_n > 2 || usize::from(self.rd_tail) > READ_QUEUE || self.rd_head > self.rd_tail)
        {
            let why = format!(
                "section {}: pix_n {}, rd_head {} or rd_tail {} indexes past its buffer",
                v.section(),
                self.pix_n,
                self.rd_head,
                self.rd_tail
            );
            v.fail(ResultCode::ErrFormat, why);
        }
    }
}
