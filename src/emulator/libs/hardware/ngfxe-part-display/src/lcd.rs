// SPDX-License-Identifier: MPL-2.0

//! The panel and its controller: the command decoder, the RAMWR pixel path, the read-back FIFO, the reset line, and
//! what the glass shows.

use alloc::boxed::Box;
use alloc::vec;

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64_of};
use ngfxe_emu_core::surface::PixelFormat;
use ngfxe_emu_core::{Effects, Fidelity, FrameSource, ResetKind, ResultCode, Rung};

use crate::cmds::{CmdSpec, NARGS_STREAM, cmd_spec_in};
use crate::geometry::{COLMOD_8BPP, COLMOD_12BPP, COLMOD_16BPP, LcdView, PIXEL_OFF, RAM_CELLS, RAM_H, RAM_W};
use crate::panel::{CmdSet, PageRam, PanelDesc};

/// The byte a panel with `dummy_read` sends before its answer \[S\]: the parallel panels' driver drops it, so nothing
/// observes its value.
const DUMMY_BYTE: u8 = 0x00;

/// The panel and its controller.
///
/// [`crate::state`] saves every field in a fixed order: keep each field's width and update rules. The fields are public
/// for the device tests and the runner's reports.
#[derive(Clone, Debug)]
pub struct Lcd {
    /// The panel's behaviour (wiring: the board's choice).
    panel: &'static PanelDesc,
    /// The visible window (build facts).
    view: LcdView,

    /// Controller RAM, one cell per pixel: RGB444 in the low 12 bits at COLMOD 0x03, RGB565 at 0x05 and, widened, at
    /// 0x02. Power-on content is 0, so a painted cell can be told apart \[S\].
    ram: Box<[u16; RAM_CELLS]>,
    /// The "did the glass change" probe: bumped by every painted cell, every mode that changes which rows are lit, and
    /// every reset.
    pub fb_generation: u64,

    /// The current command's table entry, `None` when unmodelled (derived: found again from `cur_op`).
    cur: Option<&'static CmdSpec>,
    /// The current opcode.
    pub cur_op: u8,
    /// Whether a command word has been seen since the last reset.
    pub have_cmd: bool,
    /// The next operand's index.
    pub param_ix: u16,

    /// CASET's start.
    pub col_start: u8,
    /// CASET's end.
    pub col_end: u8,
    /// PASET's start.
    pub page_start: u8,
    /// PASET's end.
    pub page_end: u8,
    /// The RAMWR cursor's page.
    pub wr_page: u16,
    /// The RAMWR cursor's column.
    pub wr_col: u16,
    /// A pixel pair's bytes on their way (stale past `pix_n`).
    pub pix_buf: [u8; 3],
    /// How many of `pix_buf` are live.
    pub pix_n: u8,

    /// The read-back FIFO (stale past `rd_tail`).
    pub rd_q: [u8; 4],
    /// The FIFO's head.
    pub rd_head: u8,
    /// The FIFO's tail.
    pub rd_tail: u8,
    /// The current command was a read and it was answered: with `read_repeats` an empty FIFO yields `rd_last` again.
    pub rd_open: bool,
    /// The last answer.
    pub rd_last: u8,

    /// COLMOD.
    pub colmod: u8,
    /// MADCTL (stored, not applied).
    pub madctl: u8,
    /// SETCON's 7-bit contrast (stored, not applied).
    pub contrast: u8,
    /// GAMSET (stored, not applied).
    pub gamma: u8,
    /// VSCRDEF's top fixed area.
    pub vscr_tfa: u8,
    /// VSCRDEF's scroll area.
    pub vscr_vsa: u8,
    /// VSCRDEF's bottom fixed area.
    pub vscr_bfa: u8,
    /// Out of sleep.
    pub sleep_out: bool,
    /// The display is on.
    pub display_on: bool,
    /// The booster is on.
    pub booster_on: bool,
    /// INVON (stored, not applied: the glass is normally inverted).
    pub inverted: bool,
    /// ALLPON (stored, not drawn).
    pub all_pixels_on: bool,
    /// Partial mode: only the partial area is lit.
    pub partial_mode: bool,
    /// Idle mode: 8 colours, each channel's MSB.
    pub idle_mode: bool,
    /// PTLAR's start, as sent.
    pub ptl_start: u8,
    /// PTLAR's end, as sent.
    pub ptl_end: u8,
    /// The board's panel-reset line, active low.
    pub reset_pin: bool,
    /// TEON: the tearing-effect line is on (only the parallel panels' table has it; saved in `lcd.te`, not `lcd`).
    pub te_on: bool,
    /// TEON's operand, the line's mode (stored, not applied).
    pub te_mode: u8,

    /// Command words.
    pub n_cmds: u64,
    /// Parameter words.
    pub n_params: u64,
    /// Commands the table does not carry: the discovery hook fired.
    pub n_unknown_cmds: u64,
    /// Data words with no command in front of them.
    pub n_orphan_params: u64,
    /// More operands than the measured count (reported, never enforced).
    pub n_param_overrun: u64,
    /// Host reads with nothing queued: what the boot's panel detection observes.
    pub n_starved_reads: u64,
    /// Reads answered by `read_repeats`.
    pub n_repeat_reads: u64,
    /// Pixels stored.
    pub n_pixels: u64,
    /// Pixels dropped: outside the window or outside RAM.
    pub n_pixels_dropped: u64,
}

impl Lcd {
    /// The model's fidelity: L1, its target (a command/data decoder into a framebuffer; the firmware times every panel
    /// delay).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "lcd",
        rung: Rung::L1,
        target: Rung::L1,
    };

    /// The tearing line's fidelity: high while TEON is on, never pulsed per frame; its known-limitations row
    /// (`ngfxe-part-display::lcd.te`).
    pub const TE_FIDELITY: Fidelity = Fidelity {
        device: "lcd.te",
        rung: Rung::L0,
        target: Rung::L2,
    };

    /// Binds a panel and a view: the power-on state, the reset line released.
    ///
    /// # Errors
    ///
    /// [`ResultCode::ErrInval`] when the view does not fit the controller RAM (`org + size > 132` on either axis; a
    /// monochrome panel's own columns and rows).
    pub fn new(panel: &'static PanelDesc, view: &LcdView) -> Result<Lcd, ResultCode> {
        let (rows, cols) = match panel.cmds {
            CmdSet::Mono(ram) => (ram.rows(), ram.cols),
            CmdSet::Serial | CmdSet::Parallel => (RAM_H, RAM_W),
        };
        if u32::from(view.org_row) + u32::from(view.rows) > u32::from(rows)
            || u32::from(view.org_col) + u32::from(view.cols) > u32::from(cols)
        {
            return Err(ResultCode::ErrInval);
        }
        let ram: Box<[u16; RAM_CELLS]> = match vec![0u16; RAM_CELLS].into_boxed_slice().try_into() {
            Ok(b) => b,
            Err(_) => return Err(ResultCode::ErrNomem),
        };
        let mut l = Lcd {
            panel,
            view: *view,
            ram,
            fb_generation: 0,
            cur: None,
            cur_op: 0,
            have_cmd: false,
            param_ix: 0,
            col_start: 0,
            col_end: 0,
            page_start: 0,
            page_end: 0,
            wr_page: 0,
            wr_col: 0,
            pix_buf: [0; 3],
            pix_n: 0,
            rd_q: [0; 4],
            rd_head: 0,
            rd_tail: 0,
            rd_open: false,
            rd_last: 0,
            colmod: 0,
            madctl: 0,
            contrast: 0,
            gamma: 0,
            vscr_tfa: 0,
            vscr_vsa: 0,
            vscr_bfa: 0,
            sleep_out: false,
            display_on: false,
            booster_on: false,
            inverted: false,
            all_pixels_on: false,
            partial_mode: false,
            idle_mode: false,
            ptl_start: 0,
            ptl_end: 0,
            reset_pin: false,
            te_on: false,
            te_mode: 0,
            n_cmds: 0,
            n_params: 0,
            n_unknown_cmds: 0,
            n_orphan_params: 0,
            n_param_overrun: 0,
            n_starved_reads: 0,
            n_repeat_reads: 0,
            n_pixels: 0,
            n_pixels_dropped: 0,
        };
        l.power_on_state();
        l.reset_pin = true; // not held in reset
        Ok(l)
    }

    /// The panel's behaviour.
    #[must_use]
    pub const fn panel(&self) -> &'static PanelDesc {
        self.panel
    }

    /// The visible window.
    #[must_use]
    pub const fn view(&self) -> &LcdView {
        &self.view
    }

    /// Where the firmware's frame, the panel's ([`PanelDesc::frame`]), lies in the visible window
    /// ([`LcdView::frame_rect`]): at (1, 1) on a colour phone's glass; the whole window on a monochrome panel.
    #[must_use]
    pub const fn frame_rect(&self) -> [u16; 4] {
        self.view.frame_rect(&self.panel.frame)
    }

    /// The controller RAM, row-major (`page * 132 + col`).
    #[must_use]
    pub fn ram(&self) -> &[u16; RAM_CELLS] {
        &self.ram
    }

    /// The current command's table entry.
    #[must_use]
    pub const fn current(&self) -> Option<&'static CmdSpec> {
        self.cur
    }

    pub(crate) fn set_current(&mut self, cur: Option<&'static CmdSpec>) {
        self.cur = cur;
    }

    pub(crate) fn ram_mut(&mut self) -> &mut [u16; RAM_CELLS] {
        &mut self.ram
    }

    // --- the read-back FIFO ------------------------------------------------------------------------------------

    fn rq_clear(&mut self) {
        self.rd_head = 0;
        self.rd_tail = 0;
        self.rd_open = false;
    }

    fn rq_push(&mut self, v: u8) {
        if usize::from(self.rd_tail) < self.rd_q.len() {
            self.rd_q[usize::from(self.rd_tail)] = v;
            self.rd_tail += 1;
        }
    }

    /// Queues the answer to a read command: the dummy byte first if the panel has one, then the byte. A panel that
    /// answers nothing sends the boot's panel detection to the Epson fallback.
    fn rq_answer(&mut self, value: u8) {
        if !self.panel.id_readable {
            return;
        }
        if self.panel.dummy_read {
            self.rq_push(DUMMY_BYTE);
        }
        self.rq_push(value);
        self.rd_open = true;
        self.rd_last = value;
    }

    // --- the pixel path ------------------------------------------------------------------------------------------

    fn ramwr_rewind(&mut self) {
        self.wr_page = u16::from(self.page_start);
        self.wr_col = u16::from(self.col_start);
        self.pix_n = 0;
    }

    /// Stores one pixel at the cursor and advances it: columns fastest, the page stepping at the CASET range's end, and
    /// past the window's end back to its start (\[S\]: no driver overruns a window; an overrun must only never paint
    /// outside it).
    fn store_pixel(&mut self, v: u16) {
        if self.page_start > self.page_end
            || self.col_start > self.col_end
            || self.wr_page >= RAM_H
            || self.wr_col >= RAM_W
        {
            self.n_pixels_dropped = self.n_pixels_dropped.wrapping_add(1);
            return;
        }
        self.ram[usize::from(self.wr_page) * usize::from(RAM_W) + usize::from(self.wr_col)] = v;
        self.n_pixels = self.n_pixels.wrapping_add(1);
        self.fb_generation = self.fb_generation.wrapping_add(1);
        if self.wr_col >= u16::from(self.col_end) {
            self.wr_col = u16::from(self.col_start);
            self.wr_page = if self.wr_page >= u16::from(self.page_end) {
                u16::from(self.page_start)
            } else {
                self.wr_page + 1
            };
        } else {
            self.wr_col += 1;
        }
    }

    /// One RAMWR payload byte: at 12 bpp two pixels in three bytes, RGB444, the PCF8833 packing
    /// `byte0 = R1<<4|G1, byte1 = B1<<4|R2, byte2 = G2<<4|B2` (\[C\]: the firmware's test pattern); at 16 bpp two bytes
    /// a pixel, MSB first (\[C:fw\] on the parallel panels: 05.50's test pattern swaps each pixel's bytes so its high
    /// byte leaves first; on the serial link nothing measures it \[S\]); at 8 bpp one byte, RGB332, stored as RGB565
    /// by the straight levels the 98 × 70 module's start-up sends as its colour set \[C:fw\].
    fn ramwr_byte(&mut self, b: u8) {
        if self.colmod == COLMOD_8BPP {
            self.store_pixel(rgb565_of_332(b));
            return;
        }
        if self.colmod == COLMOD_16BPP {
            self.pix_buf[usize::from(self.pix_n)] = b;
            self.pix_n += 1;
            if self.pix_n == 2 {
                self.store_pixel((u16::from(self.pix_buf[0]) << 8) | u16::from(self.pix_buf[1]));
                self.pix_n = 0;
            }
            return;
        }
        self.pix_buf[usize::from(self.pix_n)] = b;
        self.pix_n += 1;
        if self.pix_n == 3 {
            let [b0, b1, b2] = self.pix_buf;
            let p1 = (u16::from(b0 >> 4) << 8) | (u16::from(b0 & 0x0F) << 4) | u16::from(b1 >> 4);
            let p2 = (u16::from(b1 & 0x0F) << 8) | (u16::from(b2 >> 4) << 4) | u16::from(b2 & 0x0F);
            self.store_pixel(p1);
            self.store_pixel(p2);
            self.pix_n = 0;
        }
    }

    /// COLMOD: how the pixels written from now on come. What the RAM shows stays as it is: the chip's cells have 16 bits
    /// at any format, and here, where they hold the format's own, they go over to it.
    fn set_colmod(&mut self, v: u8) {
        let was = self.wide();
        self.colmod = v;
        if self.wide() != was && self.page_ram().is_none() {
            let over = if was { rgb444_of_565 } else { rgb565_of_444 };
            for px in self.ram.iter_mut() {
                *px = over(*px);
            }
        }
    }

    /// Whether the cells hold RGB565: at 16 bpp, and at 8 bpp, whose pixels are widened as they are stored.
    const fn wide(&self) -> bool {
        matches!(self.colmod, COLMOD_16BPP | COLMOD_8BPP)
    }

    /// The picture RAM of a DCT4 page-addressed monochrome controller; `None` on a colour panel.
    #[must_use]
    const fn page_ram(&self) -> Option<PageRam> {
        match self.panel.cmds {
            CmdSet::Mono(ram) => Some(ram),
            CmdSet::Serial | CmdSet::Parallel => None,
        }
    }

    /// The packed byte behind a monochrome page and column; 0 on a colour panel and outside the page RAM. The existing
    /// controller RAM remains the backing store so colour snapshots retain their exact section layout: a page is the
    /// first cells of one of its rows.
    #[must_use]
    pub fn mono_page_byte(&self, page: u16, col: u16) -> u8 {
        match self.page_ram() {
            Some(ram) if page < ram.pages && col < ram.cols => {
                self.ram[usize::from(page) * usize::from(RAM_W) + usize::from(col)] as u8
            }
            _ => 0,
        }
    }

    /// The glass may show something else now without a pixel written.
    fn glass_changed(&mut self) {
        self.fb_generation = self.fb_generation.wrapping_add(1);
    }

    /// All points of a monochrome glass on, or its RAM shown again. The firmware repeats the second every few seconds,
    /// which changes nothing.
    fn mono_all_points(&mut self, on: bool) {
        if self.all_pixels_on != on {
            self.all_pixels_on = on;
            self.glass_changed();
        }
    }

    /// The page-addressed controller's software reset: its registers as after power-on, the display off among them, and
    /// its RAM kept \[C:doc: PCF8814 data sheet, 2003, table 10 and 11.2\]. All points on, which is that chip's reset
    /// value too, stays off here: nothing shows it while the display is off, and each driver sets it before display on.
    fn mono_reset(&mut self) {
        self.display_on = false;
        self.inverted = false;
        self.all_pixels_on = false;
        self.wr_page = 0;
        self.wr_col = 0;
        self.glass_changed();
    }

    // --- lifecycle -----------------------------------------------------------------------------------------------

    /// Everything a controller reset restores, RAM included. The read FIFO's bytes, the last answer, the pixel buffer's
    /// bytes and the counters stay as they are (stale), and the state saves them.
    fn power_on_state(&mut self) {
        self.ram.fill(0);
        self.cur = None;
        self.cur_op = 0;
        self.have_cmd = false;
        self.param_ix = 0;
        self.power_on_registers();
    }

    /// The registers of [`Lcd::power_on_state`], which a software reset restores too.
    fn power_on_registers(&mut self) {
        self.glass_changed();
        // The power-on window is the whole RAM [D]: the DCS default; RH-20's clear opens 0..0x83 itself.
        self.col_start = 0;
        self.col_end = (RAM_W - 1) as u8;
        self.page_start = 0;
        self.page_end = (RAM_H - 1) as u8;
        self.ramwr_rewind();
        self.rq_clear();
        // COLMOD at power-on [S]: every driver sets it explicitly.
        self.set_colmod(COLMOD_12BPP);
        self.madctl = 0;
        self.contrast = 0;
        self.gamma = 0;
        self.vscr_tfa = 0;
        self.vscr_vsa = 0;
        self.vscr_bfa = 0;
        self.sleep_out = false;
        self.display_on = false;
        self.booster_on = false;
        self.inverted = false;
        self.all_pixels_on = false;
        self.partial_mode = false;
        self.idle_mode = false;
        // PTLAR's reset value, a 32-line area at the top (PCF8833 table 9, AA1S 00H / AA1E 1FH) [R].
        self.ptl_start = 0;
        self.ptl_end = 0x1F;
        // The tearing line off at power-on [R: DCS].
        self.te_on = false;
        self.te_mode = 0;
    }

    /// A reset of `kind`. A power-on reset restores the power-on state and releases the reset line. PURX does not reach
    /// the panel (it resets the UPP and the UEM; the panel hangs off a discrete GenIO line), and neither does a block
    /// or software reset.
    pub fn reset(&mut self, kind: ResetKind) {
        match kind {
            ResetKind::PowerOn => {
                self.power_on_state();
                self.reset_pin = true;
            }
            ResetKind::Purx | ResetKind::Block | ResetKind::Software => {}
        }
    }

    /// The board's panel-reset line, active low: the rising edge resets the controller, RAM lost (\[C\] for the
    /// sequence, \[D\] that RAM is lost); a line held low darkens the glass.
    pub fn reset_pin(&mut self, level_high: bool) {
        let was = self.reset_pin;
        self.reset_pin = level_high;
        if !was && level_high {
            self.power_on_state();
        } else if was != level_high {
            self.glass_changed();
        }
    }

    /// The tearing-effect line the panel drives (GPIO21 on the TIKU EDGE boards): high while TEON is on \[S: never
    /// pulsed per frame, [`Lcd::TE_FIDELITY`]\], low otherwise and while the reset line holds the panel.
    #[must_use]
    pub const fn tearing(&self) -> bool {
        self.te_on && self.reset_pin
    }

    // --- the 9-bit link ------------------------------------------------------------------------------------------

    /// One 9-bit word: `dc_data` false is a command (`UIFLCDCR`), true a parameter (`UIFLCDTDR`) \[C\]. A command ends
    /// the previous parameter run and starts a new read sequence; an unknown opcode is counted and its parameters
    /// absorbed, so it cannot desynchronise the decoder.
    pub fn write(&mut self, dc_data: bool, byte: u8) {
        if !dc_data {
            self.n_cmds = self.n_cmds.wrapping_add(1);
            self.param_ix = 0;
            self.pix_n = 0;
            self.rq_clear();
            self.cur_op = byte;
            self.cur = cmd_spec_in(self.panel.cmds, byte);
            self.have_cmd = true;
            let Some(cur) = self.cur else {
                self.n_unknown_cmds = self.n_unknown_cmds.wrapping_add(1);
                return;
            };
            if let Some(f) = cur.on_cmd {
                f(self);
            }
            return;
        }
        self.n_params = self.n_params.wrapping_add(1);
        if !self.have_cmd {
            self.n_orphan_params = self.n_orphan_params.wrapping_add(1);
            return;
        }
        let Some(cur) = self.cur else {
            self.param_ix = self.param_ix.wrapping_add(1); // absorbed by the unknown opcode
            return;
        };
        if cur.nargs != NARGS_STREAM && self.param_ix >= u16::from(cur.nargs) {
            self.n_param_overrun = self.n_param_overrun.wrapping_add(1); // reported, never enforced
        }
        if let Some(f) = cur.on_param {
            f(self, self.param_ix, byte);
        }
        self.param_ix = self.param_ix.wrapping_add(1);
    }

    /// Pops one read-back byte: `(true, byte)` when one is queued. With nothing queued, `read_repeats` re-delivers the
    /// last answer of an open read; otherwise the read is starved: counted, and the byte is the machine's fault-policy
    /// value, never a plausible constant (the boot's panel detection depends on it).
    pub fn read(&mut self, fx: &Effects) -> (bool, u8) {
        if self.rd_head < self.rd_tail {
            let b = self.rd_q[usize::from(self.rd_head)];
            self.rd_head += 1;
            return (true, b);
        }
        if self.rd_open && self.panel.read_repeats {
            self.n_repeat_reads = self.n_repeat_reads.wrapping_add(1);
            return (true, self.rd_last);
        }
        self.n_starved_reads = self.n_starved_reads.wrapping_add(1);
        (false, fx.fault_value(1) as u8)
    }

    /// Whether a read would return a byte, and which, without popping it (the UIF's status register polls this).
    #[must_use]
    pub fn peek(&self) -> (bool, u8) {
        if self.rd_head < self.rd_tail {
            return (true, self.rd_q[usize::from(self.rd_head)]);
        }
        if self.rd_open && self.panel.read_repeats {
            return (true, self.rd_last);
        }
        (false, 0)
    }

    // --- the framebuffer surface ---------------------------------------------------------------------------------

    /// One controller cell; 0 for an address outside the RAM.
    #[must_use]
    pub fn ram_cell(&self, page: u16, col: u16) -> u16 {
        if page >= RAM_H || col >= RAM_W {
            return 0;
        }
        self.ram[usize::from(page) * usize::from(RAM_W) + usize::from(col)]
    }

    /// The RAM cell behind one visible pixel (row and column, never x and y); 0 outside the view.
    #[must_use]
    pub fn view_pixel(&self, row: u16, col: u16) -> u16 {
        if row >= self.view.rows || col >= self.view.cols {
            return 0;
        }
        let row = self.view.org_row + row;
        let col = self.view.org_col + col;
        if self.page_ram().is_some() {
            let page = row / 8;
            let bit = row & 7;
            return u16::from((self.mono_page_byte(page, col) >> bit) & 1);
        }
        self.ram_cell(row, col)
    }

    /// Whether RAM row `ram_row` is in the partial area: PTLAR's operands moved by the panel's offset, the end pulled
    /// in by one where the panel reads it as AA1E + 1; a start past the end wraps around the bottom (\[S\], no driver
    /// sends one), in signed arithmetic.
    fn ptl_row_lit(&self, ram_row: u16) -> bool {
        let off = i32::from(self.panel.ptl_row_offset);
        let s = i32::from(self.ptl_start) + off;
        let e = i32::from(self.ptl_end) + off - i32::from(self.panel.ptl_end_exclusive);
        let r = i32::from(ram_row);
        if s <= e { r >= s && r <= e } else { r >= s || r <= e }
    }

    /// Whether RAM row `ram_row` is on the glass now: out of reset, out of sleep, display on, and in partial mode only
    /// the partial area.
    #[must_use]
    pub fn row_driven(&self, ram_row: u16) -> bool {
        if let Some(ram) = self.page_ram() {
            return self.reset_pin && self.display_on && ram_row < ram.rows();
        }
        if !self.reset_pin || !self.sleep_out || !self.display_on {
            return false;
        }
        !self.partial_mode || self.ptl_row_lit(ram_row)
    }

    /// Idle mode keeps the MSB of each channel (PCF8833 table 9 \[R\]): RGB444 channels become 0 or 0xF, RGB565 keeps
    /// the top bit of its 5/6/5.
    fn idle_colours(&self, px: u16) -> u16 {
        if self.wide() {
            return (if px & 0x8000 != 0 { 0xF800 } else { 0 })
                | (if px & 0x0400 != 0 { 0x07E0 } else { 0 })
                | (if px & 0x0010 != 0 { 0x001F } else { 0 });
        }
        (if px & 0x0800 != 0 { 0x0F00 } else { 0 })
            | (if px & 0x0080 != 0 { 0x00F0 } else { 0 })
            | (if px & 0x0008 != 0 { 0x000F } else { 0 })
    }

    /// One visible pixel as the glass shows it: the RAM cell on a driven row (reduced to 8 colours in idle mode),
    /// [`PIXEL_OFF`](crate::geometry::PIXEL_OFF) elsewhere.
    #[must_use]
    pub fn glass_pixel(&self, row: u16, col: u16) -> u16 {
        if row >= self.view.rows || col >= self.view.cols {
            return PIXEL_OFF;
        }
        if self.page_ram().is_some() {
            // A set bit is a dark dot. INVON swaps the two, and an undriven row exposes the white background;
            if !self.row_driven(self.view.org_row + row) {
                return 0x0FFF;
            }
            // all points on goes before the inversion [C:doc: PCF8814 data sheet, 2003, table 11]
            let on = self.all_pixels_on || (self.view_pixel(row, col) != 0) ^ self.inverted;
            return if on { 0x0000 } else { 0x0FFF };
        }
        if !self.row_driven(self.view.org_row + row) {
            return PIXEL_OFF;
        }
        let px = self.view_pixel(row, col);
        if self.idle_mode { self.idle_colours(px) } else { px }
    }

    /// The visible rows × cols as the glass shows them, row-major, for a host surface (the board's view: 130 × 130 on
    /// a UPP board).
    ///
    /// # Errors
    ///
    /// [`ResultCode::ErrInval`] when `dst` is shorter than the view; nothing is written.
    pub fn copy_view(&self, dst: &mut [u16]) -> Result<(), ResultCode> {
        if dst.len() < self.view.cells() {
            return Err(ResultCode::ErrInval);
        }
        let cols = usize::from(self.view.cols);
        for r in 0..self.view.rows {
            for c in 0..self.view.cols {
                dst[usize::from(r) * cols + usize::from(c)] = self.glass_pixel(r, c);
            }
        }
        Ok(())
    }

    /// The visible screen as RGB888, row-major, three bytes a pixel; the screen hash is FNV-1a-64 over these bytes
    /// (`docs/formats/hash-folds.md#the-screen-hash`). RGB565 cells (COLMOD 0x05 and 0x02) are scaled `× 255 / 31` and
    /// `× 255 / 63` (truncating), RGB444 `× 17`. Inversion is not applied (INVON restores true colour on a
    /// normally-inverted glass \[D\]), and an undriven row is black.
    ///
    /// # Errors
    ///
    /// [`ResultCode::ErrInval`] when `out` is shorter than rows × cols × 3.
    pub fn render_rgb888(&self, out: &mut [u8]) -> Result<(), ResultCode> {
        let cols = usize::from(self.view.cols);
        if out.len() < self.view.cells() * 3 {
            return Err(ResultCode::ErrInval);
        }
        let wide = self.wide();
        for r in 0..self.view.rows {
            for c in 0..self.view.cols {
                let px = u32::from(self.glass_pixel(r, c));
                let at = (usize::from(r) * cols + usize::from(c)) * 3;
                let rgb = if wide {
                    [
                        ((px >> 11) & 0x1F) * 255 / 31,
                        ((px >> 5) & 0x3F) * 255 / 63,
                        (px & 0x1F) * 255 / 31,
                    ]
                } else {
                    [((px >> 8) & 0xF) * 17, ((px >> 4) & 0xF) * 17, (px & 0xF) * 17]
                };
                out[at] = rgb[0] as u8;
                out[at + 1] = rgb[1] as u8;
                out[at + 2] = rgb[2] as u8;
            }
        }
        Ok(())
    }

    /// The FNV-1a-64 of the whole visible screen's RGB888 ([`Lcd::render_rgb888`]): the scenario engine's hash of the
    /// full-view rectangle. Allocates the frame; for tools and tests, not for the step.
    #[must_use]
    pub fn screen_hash(&self) -> u64 {
        let mut rgb = vec![0u8; self.view.cells() * 3];
        match self.render_rgb888(&mut rgb) {
            Ok(()) => fnv1a64_of(&rgb),
            Err(_) => FNV1A64_OFFSET,
        }
    }
}

/// The controller as a frame source for `PhoneIo`'s read side: the glass ([`Lcd::render_rgb888`]) at the view's size,
/// its generation [`Lcd::fb_generation`], its format the current COLMOD's.
impl FrameSource for Lcd {
    fn size(&self) -> (u16, u16) {
        (self.view.cols, self.view.rows)
    }
    fn generation(&self) -> u64 {
        self.fb_generation
    }
    fn format(&self) -> PixelFormat {
        if self.wide() {
            PixelFormat::Rgb565
        } else {
            PixelFormat::Rgb444
        }
    }
    fn rgb888(&self, out: &mut [u8]) -> bool {
        self.render_rgb888(out).is_ok()
    }
    fn frame_rect(&self) -> [u16; 4] {
        Lcd::frame_rect(self)
    }
}

/// An 8-bit pixel (RGB332) as RGB565, each colour's levels spread evenly: red and green 0, 9 .. 63, blue 0, 21, 42, 63
/// in 6 bits, red and blue halved to 5 \[C:fw: the colour set's tables\].
const fn rgb565_of_332(b: u8) -> u16 {
    let (r, g, bl) = ((b >> 5) as u16, ((b >> 2) & 7) as u16, (b & 3) as u16);
    ((r * 9 / 2) << 11) | ((g * 9) << 5) | (bl * 21 / 2)
}

/// An RGB444 pixel as RGB565, each colour's high bits again below it, so black and white stay what they are.
const fn rgb565_of_444(px: u16) -> u16 {
    let (r, g, b) = (px >> 8 & 0xF, px >> 4 & 0xF, px & 0xF);
    (r << 1 | r >> 3) << 11 | (g << 2 | g >> 2) << 5 | (b << 1 | b >> 3)
}

/// An RGB565 pixel as RGB444, the high bits of each colour.
const fn rgb444_of_565(px: u16) -> u16 {
    (px >> 12) << 8 | (px >> 7 & 0xF) << 4 | (px >> 1 & 0xF)
}

// --- the command handlers: they take only the panel ------------------------------------------------------------------

pub(crate) fn h_swreset(s: &mut Lcd) {
    s.power_on_registers();
}
pub(crate) fn h_bstron(s: &mut Lcd) {
    s.booster_on = true;
}
pub(crate) fn h_bstroff(s: &mut Lcd) {
    s.booster_on = false;
}
pub(crate) fn h_slpin(s: &mut Lcd) {
    s.sleep_out = false;
    s.glass_changed();
}
pub(crate) fn h_slpout(s: &mut Lcd) {
    s.sleep_out = true;
    s.glass_changed();
}
/// PTLON / NORON: the partial area alone, or every row (PCF8833 §6.2.10/§6.2.11 \[R\]; the power saver \[C\]).
pub(crate) fn h_ptlon(s: &mut Lcd) {
    s.partial_mode = true;
    s.glass_changed();
}
pub(crate) fn h_noron(s: &mut Lcd) {
    s.partial_mode = false;
    s.glass_changed();
}
pub(crate) fn h_invoff(s: &mut Lcd) {
    s.inverted = false;
}
pub(crate) fn h_invon(s: &mut Lcd) {
    s.inverted = true;
}
/// ALLPON is stored, not drawn: an LDS172 resume holds it for ~2,400 steps, which an STN's response time hides, and
/// drawing it would flash the glass white in any frame landing there (its meaning to an LDS172 is \[U\]).
pub(crate) fn h_allpon(s: &mut Lcd) {
    s.all_pixels_on = true;
}
pub(crate) fn h_dispoff(s: &mut Lcd) {
    s.display_on = false;
    s.glass_changed();
}
pub(crate) fn h_dispon(s: &mut Lcd) {
    s.display_on = true;
    s.glass_changed();
}
/// IDMON / IDMOFF: "the MSB of data stored in RAM is evaluated only" (PCF8833 table 9 \[R\]); 06.34's X4 driver
/// enters it right after PTLON and leaves it right after NORON \[C\].
pub(crate) fn h_idmoff(s: &mut Lcd) {
    s.idle_mode = false;
    s.glass_changed();
}
pub(crate) fn h_idmon(s: &mut Lcd) {
    s.idle_mode = true;
    s.glass_changed();
}
/// SETCON: the driver masks the operand with 0x7F, and the panel masks again since the field is the panel's.
pub(crate) fn h_setcon(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.contrast = v & 0x7F;
    }
}
pub(crate) fn h_gamset(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.gamma = v;
    }
}
pub(crate) fn h_madctl(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.madctl = v;
    }
}
pub(crate) fn h_caset(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.col_start = v;
    } else if ix == 1 {
        s.col_end = v;
    }
}
pub(crate) fn h_paset(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.page_start = v;
    } else if ix == 1 {
        s.page_end = v;
    }
}
pub(crate) fn h_ramwr_cmd(s: &mut Lcd) {
    s.ramwr_rewind();
}
pub(crate) fn h_ramwr_dat(s: &mut Lcd, _ix: u16, v: u8) {
    s.ramwr_byte(v);
}
/// PTLAR: in partial mode a new area moves the lit band at once; the power saver moves it each minute without leaving
/// the mode (04.08 0x0134EE1E, 06.34 0x010F0E28) \[C\].
pub(crate) fn h_ptlar(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.ptl_start = v;
    } else if ix == 1 {
        s.ptl_end = v;
    }
    if s.partial_mode {
        s.glass_changed();
    }
}
/// VSCRDEF: RH-20 sends 00 84 00 (TFA 0, VSA 0x84 = 132, BFA 0), the second witness to 132 RAM lines \[C\].
pub(crate) fn h_vscrdef(s: &mut Lcd, ix: u16, v: u8) {
    match ix {
        0 => s.vscr_tfa = v,
        1 => s.vscr_vsa = v,
        2 => s.vscr_bfa = v,
        _ => {}
    }
}
/// TEOFF / TEON: the tearing-effect line off and on; TEON's operand is the line's mode (stored).
pub(crate) fn h_teoff(s: &mut Lcd) {
    s.te_on = false;
}
pub(crate) fn h_teon(s: &mut Lcd) {
    s.te_on = true;
}
pub(crate) fn h_teon_mode(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.te_mode = v;
    }
}
pub(crate) fn h_colmod(s: &mut Lcd, ix: u16, v: u8) {
    if ix == 0 {
        s.set_colmod(v);
    }
}

/// A command on the page-addressed monochrome controller. The controller's command byte carries the selected page or
/// one nibble of the column; the values are ranges rather than a DCS register with operands.
pub(crate) fn h_mono_command(s: &mut Lcd) {
    match s.cur_op {
        op @ 0xB0..=0xBF => {
            s.wr_page = u16::from(op - 0xB0);
        }
        op @ 0x10..=0x1F => {
            s.wr_col = (s.wr_col & 0x000F) | (u16::from(op & 0x0F) << 4);
        }
        op @ 0x00..=0x0F => {
            s.wr_col = (s.wr_col & 0x00F0) | u16::from(op & 0x0F);
        }
        0xAF => {
            s.display_on = true;
            s.glass_changed();
        }
        0xAE => {
            s.display_on = false;
            s.glass_changed();
        }
        0xA6 => {
            s.inverted = false;
            s.glass_changed();
        }
        0xA7 => {
            s.inverted = true;
            s.glass_changed();
        }
        op @ 0xA4..=0xA5 => s.mono_all_points(op == 0xA5),
        0xE2 => s.mono_reset(),
        _ => {}
    }
}

/// One packed 1bpp byte on the page-addressed monochrome controller. Bit 0 is the first (top) row in the selected 8-row
/// page. Bytes advance across the page's columns and then to the next page, as in the measured continuous 504-byte
/// refresh of the 84 × 48 panel \[C:run\].
pub(crate) fn h_mono_data(s: &mut Lcd, _ix: u16, v: u8) {
    let Some(ram) = s.page_ram() else { return };
    let page = s.wr_page;
    let col = s.wr_col;
    if page < ram.pages && col < ram.cols {
        s.ram[usize::from(page) * usize::from(RAM_W) + usize::from(col)] = u16::from(v);
        s.n_pixels = s.n_pixels.wrapping_add(1);
        s.fb_generation = s.fb_generation.wrapping_add(1);
    } else {
        s.n_pixels_dropped = s.n_pixels_dropped.wrapping_add(1);
    }
    s.wr_col = col + 1;
    if s.wr_col >= ram.cols {
        s.wr_col = 0;
        s.wr_page = (page + 1) % ram.pages;
    }
}
// The read commands: the dispatcher cleared the FIFO on the command word, so a read sequence never returns a leftover.
pub(crate) fn h_rddid1(s: &mut Lcd) {
    let v = s.panel.id1;
    s.rq_answer(v);
}
pub(crate) fn h_rddid2(s: &mut Lcd) {
    let v = s.panel.id2;
    s.rq_answer(v);
}
pub(crate) fn h_rddid3(s: &mut Lcd) {
    let v = s.panel.id3;
    s.rq_answer(v);
}
pub(crate) fn h_rddid4(s: &mut Lcd) {
    let v = s.panel.id4;
    s.rq_answer(v);
}
/// The voltage monitor: the pump works whenever it is asked \[S\].
pub(crate) fn h_rdpump(s: &mut Lcd) {
    let v = s.panel.pump;
    s.rq_answer(v);
}
/// 0xD4 / 0xD5: LDS172-class vendor read registers. The X4 script writes the same opcodes, so the panel decides.
pub(crate) fn h_rdvnd4(s: &mut Lcd) {
    if s.panel.vendor_read_d4d5 {
        let v = s.panel.reg_d4;
        s.rq_answer(v);
    }
}
pub(crate) fn h_rdvnd5(s: &mut Lcd) {
    if s.panel.vendor_read_d4d5 {
        let v = s.panel.reg_d5;
        s.rq_answer(v);
    }
}
