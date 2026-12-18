// SPDX-License-Identifier: MPL-2.0

//! The four display layers, and the view: the controller cells the glass shows, a board fact.
//!
//! | layer | size | evidence |
//! |---|---|---|
//! | glass | 130 × 130 at +1/+1 | the service manual, spare part 4850291 \[C\] ×2; its edge written apart \[C:run\] |
//! | controller RAM | 132 × 132 | the init clear writes 0x2208 × 3 bytes = 17,424 px = 132²; VSCRDEF {00,84,00} \[C\] ×2 |
//! | painted window | 128 × 128 at +2/+2 | the refresh's window literals 2..0x81 \[C\] ×2 |
//! | firmware raster | 128 × 128 | `LCD_WIDTH == LCD_HEIGHT == 0x80` \[C\] ×2 |
//!
//! 2 + 128 = 130 ≤ 132 closes the arithmetic: the frame sits in the middle of the glass, cells 1–130, and the glass's
//! edge rows and columns (1 and 130) are a one-pixel border the frame never paints. The firmware writes the border
//! itself, so a UPP board shows the whole glass ([`LcdView::GLASS`]): the 12-bit panels' power-on clear writes every
//! cell white and the border stays white, but on the 6220's 04.08 and the 6610i the camera's photo screen paints it
//! black and the screens after keep it; the 3220's Amazon clears all 132 × 132 cells in each screen's background
//! colour, so its border is black at the idle screen and white on light screens \[C:run\]. The parallel port's panels
//! have the same four layers \[C:fw: the 6230's display drivers (05.50, 04.44) open windows to cell 130 on both axes,
//! write the glass's cells 1–130 and paint the frame on 2–129\]. Their controller RAM is never read; it is 132 × 132
//! like the serial panels' \[S\].

/// Controller RAM columns.
pub const RAM_W: u16 = 132;
/// Controller RAM rows.
pub const RAM_H: u16 = 132;
/// Controller RAM cells.
pub const RAM_CELLS: usize = RAM_W as usize * RAM_H as usize;

/// Firmware raster columns: `LCD_WIDTH == 0x80` and the blit's asserts \[C\] ×2.
pub const FB_W: u16 = 128;
/// Firmware raster rows.
pub const FB_H: u16 = 128;

/// The painted window's first row in controller cells: the refresh sends dirty+2 / 2 / 0x81 and Nokia's build calls
/// `lcd_set_window(2,129,2,129)` \[C\] ×2.
pub const ORG_ROW: u16 = 2;
/// The painted window's first column.
pub const ORG_COL: u16 = 2;

/// The pixel value of a line the controller does not drive: black, what RAM data 0000 shows ("0000 ... OFF (minimum
/// voltages) Black") \[C\].
pub const PIXEL_OFF: u16 = 0x0000;

/// COLMOD's 8-bit operand (RGB332): the NAXOS module's clearing at its start, before it goes to 16 bits \[C:fw\].
pub const COLMOD_8BPP: u8 = 0x02;
/// COLMOD's 12-bit operand (RGB444), every RH-20 panel's \[C\].
pub const COLMOD_12BPP: u8 = 0x03;
/// COLMOD's 16-bit operand (RGB565), the 6020 panel's \[C\].
pub const COLMOD_16BPP: u8 = 0x05;

/// The controller cells the glass shows: visible `(0, 0)` is cell `(org_row, org_col)`. A board fact, supplied and
/// never defaulted.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LcdView {
    /// The controller row of visible row 0.
    pub org_row: u16,
    /// The controller column of visible column 0.
    pub org_col: u16,
    /// Visible rows.
    pub rows: u16,
    /// Visible columns.
    pub cols: u16,
}

impl LcdView {
    /// The centred window, cells 2..129 on both axes: the firmware's frame \[C\] ×2 and the 6230's \[C:fw\], without
    /// the glass's edge.
    pub const CENTRED: LcdView = LcdView {
        org_row: ORG_ROW,
        org_col: ORG_COL,
        rows: FB_H,
        cols: FB_W,
    };

    /// The whole glass, cells 1..130 on both axes: the frame and the one-pixel border round it, every registered UPP
    /// board's view \[C:run\].
    pub const GLASS: LcdView = LcdView {
        org_row: ORG_ROW - 1,
        org_col: ORG_COL - 1,
        rows: FB_H + 2,
        cols: FB_W + 2,
    };

    /// The NAXOS module's frame: all its 98 × 70 cells \[D\], as RH-64's 07.02 opens the whole memory for every picture
    /// (columns 0 to 97, rows 0 to 69, in 30 of 30 pictures over 36 screens) and its pictures reach every edge: a
    /// list's highlight from column 0, the battery's outline and the scroll bar in column 97, the soft keys' bar in
    /// row 69 \[C:run\]. Nokia gives the display as 96 × 68; whether the cover's window hides the outer cells is not
    /// known.
    pub const NAXOS: LcdView = LcdView::at_origin(70, 98);

    /// A window of `rows` × `cols` from the controller's first cell on: a monochrome module's frame and its view.
    #[must_use]
    pub const fn at_origin(rows: u16, cols: u16) -> LcdView {
        LcdView {
            org_row: 0,
            org_col: 0,
            rows,
            cols,
        }
    }

    /// Visible cells.
    #[must_use]
    pub const fn cells(&self) -> usize {
        self.rows as usize * self.cols as usize
    }

    /// Where the firmware's frame, the cells `frame` ([`PanelDesc::frame`](crate::PanelDesc::frame)), lies in this
    /// view: its first column and row in the view, its columns and rows; the whole view where the view does not hold
    /// the frame whole. On the 130 × 130 glass the 128 × 128 frame is at (1, 1); on the frame window it is the view.
    #[must_use]
    pub const fn frame_rect(&self, frame: &LcdView) -> [u16; 4] {
        let f = frame;
        let holds = self.org_row <= f.org_row
            && self.org_col <= f.org_col
            && f.org_row + f.rows <= self.org_row + self.rows
            && f.org_col + f.cols <= self.org_col + self.cols;
        if holds {
            [f.org_col - self.org_col, f.org_row - self.org_row, f.cols, f.rows]
        } else {
            [0, 0, self.cols, self.rows]
        }
    }
}
