// SPDX-License-Identifier: MPL-2.0

//! The WD2 boards' panel controller ([`Dcs16`]) behind the 8080 transport: the 7610's boot's panel start and frame, the
//! display driver's row update as its DMA sends it, the window, the modes, the declared vendor commands, the read-back
//! (the id and the status) and the section.
//!
//! The streams below are the ones the 7610's 4.0421.4 sends, as the display port's set-up words and FIFO words carry
//! them \[C:run: the trial `wd2_boot`'s stream; C:fw: `lcd.ldd`'s port routines (`0x5040BB74`, `0x5040BBD8`) for the
//! set-up words\]; they are not part of the model.

use ngfxe_emu_core::surface::PixelFormat;
use ngfxe_emu_core::{Effects, FrameSource, ResetKind, Rung};
use ngfxe_emu_state::{load, save};
use ngfxe_part_display::Parallel8080;
use ngfxe_part_display::dcs16::{
    self, COMMANDS, DCS16_PANELS, Dcs16, LEVELS, NARGS_STREAM, READ_QUEUE, command, dcs16_panel_by_name, op, status,
};

/// A command's set-up word: one byte, the D/C line low (`lcd.ldd` `0x5040BB84`).
const SETUP_CMD: u32 = 0x0228_0000;
/// An operand chunk's set-up word, its count below (`lcd.ldd` `0x5040BBA0`).
const SETUP_DATA: u32 = 0x022C_0000;
/// A long data chunk's set-up word, as the display driver's DMA chunk carries it (`0x092C1B7F` for 7,040 bytes).
const SETUP_ROWS: u32 = 0x092C_0000;
/// The set-up words of 12-bit pixels: the 7610's driver's two (`0x5040BC58`, `0x5040BC68`) and the 6600's (`0x503F2D4C`).
const SETUPS_12: [u32; 3] = [0x8E24_0000, 0x8434_0000, 0x8C24_0000];

/// The colour table the 6600's driver sends (`0x503FB0DC`): each level twice, or four times for green.
fn table_of_the_6600() -> Vec<u8> {
    let of = |by: u8| (0..16u8).map(move |k| k * by);
    of(2).chain(of(4)).chain(of(2)).collect()
}

/// A picture in the three colours, its pixels of 12 bits, red highest: a red, a green and a blue third, each through its
/// sixteen levels, one pixel in seven with something of all three.
fn picture() -> Vec<u16> {
    (0..176 * 208)
        .map(|k| {
            let (row, level) = (k / 176, (k % 16) as u16);
            match (k % 7, row / 70) {
                (3, _) => (k as u16).wrapping_mul(0x9E37) & 0xFFF,
                (_, 0) => level << 8,
                (_, 1) => level << 4,
                _ => level,
            }
        })
        .collect()
}

/// The panel behind the port, the transport, and the context a read takes its fault value from.
struct Port {
    d: Dcs16,
    bus: Parallel8080,
    fx: Effects,
}

impl Port {
    fn new() -> Port {
        let p = dcs16_panel_by_name("4850831").expect("the 7610's panel");
        Port {
            d: Dcs16::new(p).unwrap(),
            bus: Parallel8080::new(),
            fx: Effects::default(),
        }
    }

    /// A command and its operands, as `lcd.ldd`'s command routine sends them: the command's word, then the operands in
    /// one chunk, four to a word, the first in bits 0–7.
    fn cmd(&mut self, op: u8, args: &[u8]) {
        self.bus.write_word(&mut self.d, SETUP_CMD, u32::from(op));
        if args.is_empty() {
            return;
        }
        let setup = SETUP_DATA | (args.len() as u32 - 1);
        for w in args.chunks(4) {
            let word = w.iter().rev().fold(0u32, |a, &x| (a << 8) | u32::from(x));
            self.bus.write_word(&mut self.d, setup, word);
        }
    }

    /// Bytes in chunks of up to 7,040 under the long chunk's set-up word, four a word.
    fn bytes(&mut self, b: &[u8]) {
        for chunk in b.chunks(7040) {
            let setup = SETUP_ROWS | (chunk.len() as u32 - 1);
            for w in chunk.chunks(4) {
                let word = w.iter().rev().fold(0u32, |a, &x| (a << 8) | u32::from(x));
                self.bus.write_word(&mut self.d, setup, word);
            }
        }
    }

    /// Pixels of 12 bits in one chunk under `setup`, two to a word as the screen buffer holds them; the count is the
    /// bytes on the lines, three for two.
    fn pixels_12(&mut self, setup: u32, px: &[u16]) {
        let setup = setup | ((px.len() as u32 * 3).div_ceil(2) - 1);
        for w in px.chunks(2) {
            let word = u32::from(w[0]) | u32::from(*w.get(1).unwrap_or(&0)) << 16;
            self.bus.write_word(&mut self.d, setup, word);
        }
    }

    fn read(&mut self) -> u8 {
        self.bus.read_word(&mut self.d, &self.fx) as u8
    }

    /// `RDDST` as `lcd.ldd` reads it (`0x5040DEE8`): the command, then five reads (its set-up word for them goes to
    /// the port's `INIT1` alone, `0x5040BC1C`), the first dropped and the four others the status, the most
    /// significant byte first.
    fn status(&mut self) -> u32 {
        self.cmd(op::RDDST, &[]);
        let _dummy = self.read();
        (0..4).fold(0u32, |s, _| (s << 8) | u32::from(self.read()))
    }

    /// The 7610's boot's panel start and its white frame \[C:run\]: `RDDID` and four reads, `SLPOUT`, `COLMOD` 5,
    /// `MADCTL` 0, `CASET` 0–175, `IDMOFF` and `NORON` in one command word, `CASET`, `COLMOD`, `PASET` 0–207, `RAMWR`
    /// and 73,216 bytes of `0xFF`, `DISPON`, `0x24 1E`, `0xD0`, `PASET` 0–207. Returns the id's reads.
    fn boot(&mut self) -> [u8; 4] {
        self.cmd(op::RDDID, &[]);
        let id = [self.read(), self.read(), self.read(), self.read()];
        self.cmd(op::SLPOUT, &[]);
        self.cmd(op::COLMOD, &[5]);
        self.cmd(op::MADCTL, &[0]);
        self.cmd(op::CASET, &[0, 0, 0, 0xAF]);
        // IDMOFF and NORON: one word of two command bytes (lcd.ldd 0x5040DB90)
        self.bus.write_word(&mut self.d, SETUP_CMD | 1, 0x1338);
        self.cmd(op::CASET, &[0, 0, 0, 0xAF]);
        self.cmd(op::COLMOD, &[5]);
        self.cmd(op::PASET, &[0, 0, 0, 0xCF]);
        self.cmd(op::RAMWR, &[]);
        self.bytes(&vec![0xFF; 176 * 208 * 2]);
        self.cmd(op::DISPON, &[]);
        self.cmd(op::VND_24, &[0x1E]);
        self.cmd(op::VND_D0, &[]);
        self.cmd(op::PASET, &[0, 0, 0, 0xCF]);
        id
    }
}

/// The table: twenty-one commands modelled, four declared and doing nothing (`0x24`, the contrast and the gamma curve
/// with one operand, `0xD0` with none), `CASET`, `PASET` and `PTLAR` with four operands, `RAMWR` streaming; every
/// opcode once.
#[test]
fn the_table_has_its_shape() {
    let l1 = COMMANDS.iter().filter(|c| c.rung == Rung::L1).count();
    assert_eq!((l1, COMMANDS.len() - l1), (21, 4));
    assert_eq!(
        command(op::RDDST).map(|c| (c.name, c.nargs, c.rung)),
        Some(("RDDST", 0, Rung::L1))
    );
    let declared: Vec<(u8, u8)> = COMMANDS
        .iter()
        .filter(|c| c.rung == Rung::L0)
        .map(|c| (c.op, c.nargs))
        .collect();
    assert_eq!(declared, [(0x24, 1), (0x25, 1), (0x26, 1), (0xD0, 0)]);
    for window in [op::CASET, op::PASET, op::PTLAR] {
        assert_eq!(command(window).map(|c| c.nargs), Some(4));
    }
    assert_eq!(command(op::RAMWR).map(|c| c.nargs), Some(NARGS_STREAM));
    assert_eq!(command(op::RGBSET).map(|c| usize::from(c.nargs)), Some(LEVELS));
    let mut ops: Vec<u8> = COMMANDS.iter().map(|c| c.op).collect();
    ops.sort_unstable();
    ops.dedup();
    assert_eq!(ops.len(), COMMANDS.len(), "an opcode twice");
    assert!(command(0xB0).is_none(), "a vendor's set-up is not taken");
}

/// The 7610's panel: 176 by 208, its id zero; a panel of no cell is refused.
#[test]
fn the_panel_is_the_7610_s() {
    let p = &DCS16_PANELS[0];
    assert_eq!((p.name, p.cols, p.rows, p.id), ("4850831", 176, 208, [0; 3]));
    let d = Dcs16::new(p).unwrap();
    assert_eq!((d.size(), d.format()), ((176, 208), PixelFormat::Rgb565));
    assert_eq!(d.ram().len(), 176 * 208);
    assert!(dcs16_panel_by_name("lr38860").is_none());
}

/// The 6600 driver's four-byte addresses reach the last cell after a vendor setup command.
#[test]
fn the_second_panel_opens_a_full_width_window() {
    let panel = dcs16_panel_by_name("4850343").unwrap();
    assert_eq!((panel.cols, panel.rows), (176, 208));
    let mut d = Dcs16::new(panel).unwrap();
    let mut command = |op, args: &[u8]| {
        d.write(false, op);
        for &b in args {
            d.write(true, b);
        }
    };
    command(0xB0, &[0; 8]);
    command(op::COLMOD, &[5]);
    command(op::CASET, &[0, 0, 0, 175]);
    command(op::PASET, &[0, 207, 0, 207]);
    command(op::RAMWR, &[0xFF; 352]);
    assert!(d.ram()[176 * 207..].iter().all(|&x| x == 0xFFFF));
    assert_eq!(d.n_unknown_cmds, 1, "only the vendor command");
}

/// The boot's start: the id reads give the dummy byte and the three id bytes (all zero); every command is modelled or
/// declared, the two vendor commands counted; the frame fills the RAM white, 36,608 pixels, none dropped; the glass is
/// lit and shows it.
#[test]
fn the_boot_s_start_fills_the_panel_white() {
    let mut p = Port::new();
    let id = p.boot();
    assert_eq!(id, [0; 4]);
    let d = &p.d;
    assert_eq!(
        (
            d.n_unknown_cmds,
            d.n_declared_cmds,
            d.n_orphan_params,
            d.n_param_overrun
        ),
        (0, 2, 0, 0)
    );
    assert_eq!((d.n_cmds, d.n_starved_reads), (15, 0));
    assert_eq!((d.n_pixels, d.n_pixels_dropped), (176 * 208, 0));
    assert!(d.ram().iter().all(|&c| c == 0xFFFF));
    assert_eq!((d.col_start, d.col_end, d.page_start, d.page_end), (0, 175, 0, 207));
    assert!(d.lit() && !d.idle_mode);
    assert_eq!((d.colmod, d.madctl), (5, 0));
    assert!(d.rgb888_frame().iter().all(|&b| b == 0xFF));
    assert_eq!(p.bus.n_cut, 0);
}

/// The display driver's update of rows 188–207 by DMA: `PASET` 188–207, `RAMWR`, then 1,760 words from its screen
/// buffer's copy, whose bytes hold each pixel high byte first: the rows take the pixels in order, the rows above keep
/// the frame.
#[test]
fn a_row_update_lands_in_its_rows() {
    let mut p = Port::new();
    p.boot();
    p.cmd(op::PASET, &[0, 188, 0, 207]);
    p.cmd(op::RAMWR, &[]);
    let px = |k: usize| (k as u16).wrapping_mul(0x9E37);
    let bytes: Vec<u8> = (0..176 * 20).flat_map(|k| px(k).to_be_bytes()).collect();
    assert_eq!(bytes.len(), 7040);
    p.bytes(&bytes);
    let d = &p.d;
    assert_eq!(d.ram_cell(188, 0), px(0));
    assert_eq!(d.ram_cell(188, 175), px(175));
    assert_eq!(d.ram_cell(189, 0), px(176));
    assert_eq!(d.ram_cell(207, 175), px(176 * 20 - 1));
    assert_eq!(d.ram_cell(187, 175), 0xFFFF, "the row above keeps the frame");
    assert_eq!((d.n_pixels, d.n_pixels_dropped), (176 * 208 + 176 * 20, 0));
    assert_eq!((d.wr_col, d.wr_page), (0, 188), "the cursor back at the window's start");
    // the driver's NOP after the transfer: a command of the panel's, ending the write; a byte after it is no pixel
    p.cmd(op::NOP, &[]);
    let d = &p.d;
    assert_eq!((d.n_unknown_cmds, d.cur_op), (0, op::NOP));
    p.bus.write_word(&mut p.d, SETUP_DATA | 1, 0x1234);
    assert_eq!(
        (p.d.n_pixels, p.d.n_param_overrun),
        (176 * 208 + 176 * 20, 2),
        "two bytes past NOP's none"
    );
}

/// A window's cursor: columns fastest, then rows, past the last row back to the first; a window past the RAM drops
/// its pixels; a `COLMOD` other than 16 or 12 bits drops them too; a `RAMWR` byte left alone at a command makes no
/// pixel.
#[test]
fn the_window_and_its_cursor() {
    let mut p = Port::new();
    p.boot();
    p.cmd(op::CASET, &[0, 10, 0, 11]);
    p.cmd(op::PASET, &[0, 20, 0, 20]);
    p.cmd(op::RAMWR, &[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]);
    assert_eq!(
        (p.d.ram_cell(20, 10), p.d.ram_cell(20, 11)),
        (0x9ABC, 0x5678),
        "the third pixel back at the window's first cell"
    );
    // a window starting past the RAM's last column: 0x00B0 = 176
    let dropped = p.d.n_pixels_dropped;
    p.cmd(op::CASET, &[0, 0xB0, 0, 0xB1]);
    p.cmd(op::RAMWR, &[1, 2, 3, 4]);
    assert_eq!(p.d.n_pixels_dropped, dropped + 2);
    // a 16-bit address's high byte is kept: 0x0100 = 256, past the RAM
    p.cmd(op::CASET, &[1, 0, 1, 1]);
    assert_eq!((p.d.col_start, p.d.col_end), (256, 257));
    p.cmd(op::RAMWR, &[1, 2]);
    assert_eq!(p.d.n_pixels_dropped, dropped + 3);
    // COLMOD 6: every byte dropped
    p.cmd(op::CASET, &[0, 0, 0, 175]);
    p.cmd(op::COLMOD, &[6]);
    p.cmd(op::RAMWR, &[7, 7, 7]);
    assert_eq!(p.d.n_pixels_dropped, dropped + 6);
    p.cmd(op::COLMOD, &[5]);
    // a lone byte then a command: no pixel
    let n = p.d.n_pixels;
    p.cmd(op::RAMWR, &[0x55]);
    p.cmd(op::NORON, &[]);
    assert_eq!((p.d.n_pixels, p.d.pix_n), (n, 0));
}

/// A whole screen in 12 bits, under each set-up word the two drivers have for it, is the same screen in 16 bits but for
/// the lost low bits: every pixel lands, none is dropped, no chunk is cut, and each channel's four bits are its cell's
/// top four, with the table the panel starts with and with the 6600's.
#[test]
fn a_screen_in_4096_colours_is_the_screen_in_65536_but_for_its_low_bits() {
    let px = picture();
    let full = |v: u16| (v >> 8 & 0xF) << 12 | (v >> 4 & 0xF) << 7 | (v & 0xF) << 1;
    for setup in SETUPS_12 {
        for table in [None, Some(table_of_the_6600())] {
            let mut p = Port::new();
            p.boot();
            let before = p.d.n_pixels;
            if let Some(t) = &table {
                p.cmd(op::RGBSET, t);
            }
            p.cmd(op::COLMOD, &[3]);
            p.cmd(op::RAMWR, &[]);
            // eleven chunks of the driver's: 20 rows, 5,280 bytes, at most
            for rows in px.chunks(176 * 20) {
                p.pixels_12(setup, rows);
            }
            let mut q = Port::new();
            q.boot();
            q.cmd(op::RAMWR, &[]);
            q.bytes(&px.iter().flat_map(|&v| full(v).to_be_bytes()).collect::<Vec<u8>>());
            let kept = 0xF000 | 0x0780 | 0x001E;
            for (k, (a, b)) in p.d.ram().iter().zip(q.d.ram()).enumerate() {
                assert_eq!(a & kept, b & kept, "{setup:#x}: pixel {k}, {:#05x}", px[k]);
            }
            if table.is_some() {
                assert_eq!(p.d.ram(), q.d.ram(), "{setup:#x}: the 6600's table adds nothing below");
            }
            assert_eq!((p.d.n_pixels - before, p.d.n_pixels_dropped), (176 * 208, 0));
            assert_eq!((p.d.n_unknown_cmds, p.d.n_param_overrun, p.bus.n_cut), (0, 0, 0));
        }
    }
}

/// The colours one by one: with the table the panel starts with black is black, white white, and full red, green and blue
/// are theirs; with the 6600's, white is each channel's highest even level. A table changes the pixels written after it
/// and none before, and a reset brings the first one back.
#[test]
fn the_colour_table_widens_what_is_written_after_it() {
    let colours = [0x000, 0xFFF, 0xF00, 0x0F0, 0x00F, 0x800, 0x080, 0x008];
    let shown = |p: &Port, row: u16| -> Vec<u16> { (0..8).map(|c| p.d.ram_cell(row, c)).collect() };
    let mut p = Port::new();
    p.boot();
    p.cmd(op::COLMOD, &[3]);
    p.cmd(op::CASET, &[0, 0, 0, 7]);
    p.cmd(op::RAMWR, &[]);
    p.pixels_12(SETUPS_12[0], &colours);
    let first = [0x0000, 0xFFFF, 0xF800, 0x07E0, 0x001F, 0x8800, 0x0440, 0x0011];
    assert_eq!(shown(&p, 0), first);
    p.cmd(op::RGBSET, &table_of_the_6600());
    assert_eq!(shown(&p, 0), first, "what is there stays");
    p.cmd(op::PASET, &[0, 1, 0, 1]);
    p.cmd(op::RAMWR, &[]);
    p.pixels_12(SETUPS_12[0], &colours);
    let second = [0x0000, 0xF79E, 0xF000, 0x0780, 0x001E, 0x8000, 0x0400, 0x0010];
    assert_eq!(shown(&p, 1), second);
    assert_eq!((p.d.n_unknown_cmds, p.d.n_param_overrun), (0, 0));
    p.d.reset_pin(false);
    p.d.reset_pin(true);
    p.cmd(op::COLMOD, &[3]);
    p.cmd(op::RAMWR, &[]);
    p.pixels_12(SETUPS_12[0], &colours);
    assert_eq!(shown(&p, 0), first);
}

/// Rows of an odd number of pixels: the pairs run on over the row's end, so a window of 5 by 3 takes its fifteen pixels
/// in 23 bytes. The driver's write of one pixel: a window of two, two bytes, the second pixel's red alone, which
/// makes no pixel, and neither does a pair broken off by a command.
#[test]
fn an_odd_number_of_pixels_in_12_bits() {
    let mut p = Port::new();
    p.boot();
    p.cmd(op::RGBSET, &table_of_the_6600());
    p.cmd(op::COLMOD, &[3]);
    p.cmd(op::CASET, &[0, 100, 0, 104]);
    p.cmd(op::PASET, &[0, 50, 0, 52]);
    p.cmd(op::RAMWR, &[]);
    let px: Vec<u16> = (1..=15u16).map(|k| k << 8 | (15 - k) << 4 | k).collect();
    p.pixels_12(SETUPS_12[2], &px);
    for (k, &v) in px.iter().enumerate() {
        let (row, col) = (50 + k as u16 / 5, 100 + k as u16 % 5);
        let want = (v >> 8) << 12 | (v >> 4 & 0xF) << 7 | (v & 0xF) << 1;
        assert_eq!(p.d.ram_cell(row, col), want, "pixel {k}");
    }
    assert_eq!(p.d.ram_cell(50, 105), 0xFFFF, "beside the window");
    assert_eq!((p.d.wr_col, p.d.wr_page, p.bus.left), (100, 50, 0));
    // lcd.ldd 0x503F35F8: the pixel in bits 0-11, the next one's red in bits 24-27, two bytes
    let (n, beside) = (p.d.n_pixels, p.d.ram_cell(60, 11));
    p.cmd(op::CASET, &[0, 10, 0, 11]);
    p.cmd(op::PASET, &[0, 60, 0, 60]);
    p.cmd(op::RAMWR, &[]);
    p.bus.write_word(&mut p.d, 0x8C24_0001, 0x0F00_0A5C);
    p.cmd(op::CASET, &[0, 0, 0, 175]);
    assert_eq!((p.d.ram_cell(60, 10), p.d.ram_cell(60, 11)), (0xA298, beside));
    p.cmd(op::RAMWR, &[]);
    p.bus.write_word(&mut p.d, 0x8C24_0000, 0x0FFF_0FFF);
    p.cmd(op::NOP, &[]);
    assert_eq!((p.d.n_pixels, p.d.n_pixels_dropped, p.d.pix_n), (n + 1, 0, 0));
}

/// A window in 4,096 colours, a note over it in 65,536 and the window again: a change of the pixel format leaves what the
/// glass shows as it is, and each part is drawn in its own form.
#[test]
fn the_format_changes_between_two_pictures() {
    let mut p = Port::new();
    p.boot();
    p.cmd(op::RGBSET, &table_of_the_6600());
    let whole = vec![0x0F0u16; 176 * 208];
    let rows = |p: &Port, r: core::ops::Range<u16>, v: u16| r.into_iter().all(|k| p.d.ram_cell(k, 88) == v);
    p.cmd(op::COLMOD, &[3]);
    p.cmd(op::RAMWR, &[]);
    p.pixels_12(SETUPS_12[2], &whole);
    p.cmd(op::COLMOD, &[5]);
    assert!(
        rows(&p, 0..208, 0x0780),
        "the format alone changes nothing on the glass"
    );
    p.cmd(op::PASET, &[0, 140, 0, 207]);
    p.cmd(op::RAMWR, &[]);
    p.bytes(&[0xF8, 0x1F].repeat(176 * 68));
    assert!(rows(&p, 0..140, 0x0780) && rows(&p, 140..208, 0xF81F));
    p.cmd(op::COLMOD, &[3]);
    p.cmd(op::PASET, &[0, 0, 0, 207]);
    p.cmd(op::RAMWR, &[]);
    p.pixels_12(SETUPS_12[2], &whole);
    assert!(rows(&p, 0..208, 0x0780));
    assert_eq!((p.d.n_pixels_dropped, p.d.n_unknown_cmds, p.bus.n_cut), (0, 0, 0));
}

/// A state saved in the middle of a picture in 12 bits, after each of a pair's bytes, goes on to the same picture, the
/// table with it.
#[test]
fn a_picture_in_12_bits_goes_on_from_its_state() {
    let px = picture();
    let bytes: Vec<u8> = px
        .chunks(2)
        .flat_map(|w| [(w[0] >> 4) as u8, (w[0] << 4 | w[1] >> 8) as u8, w[1] as u8])
        .collect();
    let start = || {
        let mut p = Port::new();
        p.boot();
        p.cmd(op::RGBSET, &table_of_the_6600());
        p.cmd(op::COLMOD, &[3]);
        p.cmd(op::RAMWR, &[]);
        p.d
    };
    let mut whole = start();
    bytes.iter().for_each(|&b| whole.write(true, b));
    for cut in [30_000, 30_001, 30_002] {
        let mut d = start();
        bytes[..cut].iter().for_each(|&b| d.write(true, b));
        assert_eq!(usize::from(d.pix_n), cut % 3);
        let saved = save(dcs16::SECTION.name, &mut d).unwrap();
        let mut twin = Dcs16::new(&DCS16_PANELS[0]).unwrap();
        load(dcs16::SECTION.name, &mut twin, &saved).unwrap();
        bytes[cut..].iter().for_each(|&b| twin.write(true, b));
        assert_eq!(twin.ram(), whole.ram(), "cut at byte {cut}");
    }
}

/// The modes: asleep or off the glass is black; idle mode keeps each channel's top bit; the reset line held low darks
/// the glass and its rising edge resets the controller, RAM lost; an unknown command is counted and its operands
/// absorbed; a read with nothing queued is starved.
#[test]
fn the_modes_and_the_reset_line() {
    let mut p = Port::new();
    p.boot();
    p.cmd(op::CASET, &[0, 0, 0, 0]);
    p.cmd(op::PASET, &[0, 0, 0, 0]);
    p.cmd(op::RAMWR, &[0x84, 0x10]);
    assert_eq!(p.d.glass_pixel(0, 0), 0x8410);
    p.cmd(op::IDMON, &[]);
    assert_eq!(p.d.glass_pixel(0, 0), 0xFFFF, "each channel's top bit set: white");
    p.cmd(op::IDMOFF, &[]);
    let g = p.d.generation();
    p.cmd(op::DISPOFF, &[]);
    assert!(p.d.generation() > g);
    assert_eq!(p.d.glass_pixel(0, 0), 0);
    p.cmd(op::DISPON, &[]);
    p.cmd(op::SLPIN, &[]);
    assert!(!p.d.lit());
    p.cmd(op::SLPOUT, &[]);
    p.cmd(op::TEON, &[0]);
    assert!(p.d.te_on);
    p.cmd(op::TEOFF, &[]);
    assert!(!p.d.te_on);
    // unknown: a vendor's set-up, its operands absorbed
    let unknown = p.d.n_unknown_cmds;
    p.cmd(0xB0, &[1, 2, 3]);
    assert_eq!(p.d.n_unknown_cmds, unknown + 1);
    assert_eq!(p.d.ram_cell(0, 0), 0x8410);
    let starved = p.d.n_starved_reads;
    let _ = p.read();
    assert_eq!(p.d.n_starved_reads, starved + 1);
    p.d.reset_pin(false);
    assert!(!p.d.lit());
    assert_eq!(p.d.ram_cell(0, 0), 0x8410, "held low, the RAM kept");
    p.d.reset_pin(true);
    assert_eq!((p.d.ram_cell(0, 0), p.d.lit(), p.d.colmod), (0, false, 5));
    p.d.reset(ResetKind::Software);
    p.d.reset(ResetKind::PowerOn);
    assert_eq!(p.d.ram_cell(5, 5), 0);
}

/// Partial mode as the 6600's driver sets it (`0x503F3020`): `PTLAR` with the first and the last row, then `PTLON`. The
/// area's rows alone show the RAM, in idle mode too, the others are black; an area whose last row comes before its
/// first goes round the end; `NORON` shows every row again, and the RAM was never touched. The status follows.
#[test]
fn partial_mode_shows_its_area_alone() {
    let mut p = Port::new();
    p.boot();
    let rows = |p: &Port| -> Vec<u16> { (0..208).filter(|&r| p.d.glass_pixel(r, 9) == 0xFFFF).collect() };
    let every: Vec<u16> = (0..208).collect();
    let g = p.d.generation();
    p.bus.write_word(&mut p.d, SETUP_CMD, u32::from(op::PTLAR));
    p.bus.write_word(&mut p.d, SETUP_DATA | 3, 0x7700_6400);
    assert_eq!((p.d.ptl_start, p.d.ptl_end), (100, 119));
    assert_eq!(rows(&p), every, "an area alone changes nothing");
    p.cmd(op::PTLON, &[]);
    assert!(p.d.generation() > g);
    assert_eq!(rows(&p), (100..120).collect::<Vec<u16>>());
    assert_eq!(p.status() & (status::PTLON | status::NORON), status::PTLON);
    p.cmd(op::IDMON, &[]);
    assert_eq!(rows(&p), (100..120).collect::<Vec<u16>>());
    p.cmd(op::PTLAR, &[0, 200, 0, 3]);
    assert_eq!(rows(&p), (0..4).chain(200..208).collect::<Vec<u16>>());
    p.cmd(op::PTLAR, &[0, 7, 0, 7]);
    assert_eq!(rows(&p), [7]);
    p.cmd(op::NORON, &[]);
    assert_eq!(rows(&p), every);
    assert_eq!(p.status() & (status::PTLON | status::NORON), status::NORON);
    assert!(p.d.ram().iter().all(|&c| c == 0xFFFF));
    assert_eq!((p.d.n_unknown_cmds, p.d.n_param_overrun), (0, 0));
    p.cmd(op::PTLON, &[]);
    p.d.reset_pin(false);
    p.d.reset_pin(true);
    assert_eq!((p.d.partial_mode, p.d.ptl_start, p.d.ptl_end), (false, 0, 207));
}

/// The drivers check their panel by a row: they write the first, a pattern of their own, read it back with `RAMRD` and
/// compare each pixel (5.53.0 `0x503F372C`, 4.0421.4 `0x504076D4`). After one byte that says nothing the panel answers
/// two bytes a pixel: at 16 bits RGB565, at 12 the 7610's panel the same and the 6600's red and green, then blue. The
/// cursor goes on over the window, and the next command ends the read. A read of a window outside the RAM is starved.
#[test]
fn a_row_reads_back_as_it_was_written() {
    for panel in &DCS16_PANELS {
        let mut p = Port::new();
        p.d = Dcs16::new(panel).unwrap();
        p.boot();
        p.cmd(op::PASET, &[0, 0, 0, 1]);
        p.cmd(op::RAMWR, &[]);
        let row: Vec<u8> = (0..176u16)
            .flat_map(|k| [(k % 255) as u8, ((k + 1) % 255) as u8])
            .collect();
        p.bytes(&row);
        p.cmd(op::RAMRD, &[]);
        let _ = p.read();
        let back: Vec<u8> = (0..352).map(|_| p.read()).collect();
        assert_eq!(back, row);
        assert_eq!([p.read(), p.read()], [0xFF; 2], "the second row");
        assert_eq!(p.d.n_starved_reads, 0);
        // at 12 bits, through the 6600's driver's table or the one the panel starts with
        if !panel.reads_565 {
            p.cmd(op::RGBSET, &table_of_the_6600());
        }
        p.cmd(op::COLMOD, &[3]);
        p.cmd(op::PASET, &[0, 0, 0, 0]);
        p.cmd(op::RAMWR, &[]);
        let row: Vec<u16> = (0..176u16).map(|k| k.wrapping_mul(0x9E37) & 0xFFF).collect();
        p.pixels_12(SETUPS_12[2], &row);
        p.cmd(op::RAMRD, &[]);
        let _ = p.read();
        // the drivers' own arithmetic: 0x504077A0 for the 7610's panel, 0x503F3874 for the 6600's
        let back: Vec<u16> = (0..176)
            .map(|_| {
                let (a, b) = (u16::from(p.read()), u16::from(p.read()));
                if panel.reads_565 {
                    let v = a << 8 | b;
                    (v & 0xF000) >> 4 | (v & 0x0700) >> 3 | (v & 0x0080) >> 3 | (v & 0x001E) >> 1
                } else {
                    a << 4 | (b & 0xF0) >> 4
                }
            })
            .collect();
        assert_eq!(back, row, "{}", panel.name);
        p.cmd(op::NOP, &[]);
        assert_eq!(p.d.n_starved_reads, 0);
        let _ = p.read();
        assert_eq!(p.d.n_starved_reads, 1, "ended by the command");
        p.cmd(op::PASET, &[0, 208, 0, 209]);
        p.cmd(op::RAMRD, &[]);
        let _ = (p.read(), p.read());
        assert_eq!(p.d.n_starved_reads, 2, "no such row");
        assert_eq!((p.d.n_unknown_cmds, p.d.n_pixels_dropped), (0, 0));
    }
}

/// `RDDST` answers the controller's own state, as `lcd.ldd` reads it: after the boot's start (out of sleep, the
/// display on, `COLMOD` 5, `MADCTL` 0) the booster, `SLPOUT`, `NORON`, `DISON` and 16 bits a pixel; `MADCTL`'s bits
/// 7–2 at bits 30–25; sleep, the display off, idle mode, the tearing line and another pixel format each in its bit. No
/// read is starved, and the queue is empty after the five.
#[test]
fn the_status_is_the_controller_s_state() {
    let mut p = Port::new();
    p.boot();
    let s = p.status();
    assert_eq!(
        s,
        status::BSTON | status::SLPOUT | status::NORON | status::DISON | 5 << status::IFPF_SHIFT
    );
    assert_eq!(s, 0x8053_0400);
    p.cmd(op::MADCTL, &[0xC0]);
    assert_eq!(p.status() >> 25 & 0x3F, 0x30, "MY and MX");
    p.cmd(op::MADCTL, &[0x14]);
    assert_eq!(p.status() >> 25 & 0x3F, 0x05, "ML and MH");
    p.cmd(op::MADCTL, &[0]);
    p.cmd(op::SLPIN, &[]);
    assert_eq!(p.status() & (status::BSTON | status::SLPOUT), 0, "asleep");
    p.cmd(op::SLPOUT, &[]);
    p.cmd(op::DISPOFF, &[]);
    assert_eq!(p.status() & status::DISON, 0, "the display off");
    p.cmd(op::DISPON, &[]);
    p.cmd(op::IDMON, &[]);
    p.cmd(op::TEON, &[1]);
    p.cmd(op::COLMOD, &[3]);
    let s = p.status();
    let modes = status::IDMON | status::TEON | status::TEM;
    assert_eq!(s & modes, modes);
    assert_eq!(s >> status::IFPF_SHIFT & 7, 3, "12 bits a pixel");
    assert_eq!(p.d.n_starved_reads, 0);
    let _ = p.read();
    assert_eq!(p.d.n_starved_reads, 1, "the queue empty after the five");
    assert_eq!((p.d.n_unknown_cmds, usize::from(p.d.rd_tail)), (0, READ_QUEUE));
}

/// `lcd.ldd`'s check of its panel passes on the boot's panel (`0x5040AD9C`, for the panel's class, 1, with the screen
/// upright \[C:fw: 4.0421.4\]): it writes `MADCTL` `0xC0`, reads the status and wants `MY` and `MX` set, `ML` and
/// `MH` clear, `SLPOUT` or `DISON` set, and bits 13–15, 23, 24, 26 and 28 clear, then writes `MADCTL` 0 again. Its
/// read of the pixel format (`0x50407E8C`) takes `IFPF` 5 for 16 bits. With no answer every bit read 0, so the check
/// failed and the driver set its panel up again at every second check.
#[test]
fn lcd_ldd_s_check_of_its_panel_passes() {
    let mut p = Port::new();
    p.boot();
    p.cmd(op::MADCTL, &[0xC0]);
    let s = p.status();
    p.cmd(op::MADCTL, &[0]);
    let upright = s & 0x4000_0000 != 0 && s & 0x2000_0000 != 0 && s & 0x0A00_0000 == 0;
    let awake = s & 0x0002_0400 != 0;
    let clear = s & !0x1FC0 & !0xC000_003F & !0x2A40_0000 & !0x003F_0000 == 0;
    assert!(upright && awake && clear, "{s:#010x}");
    assert_eq!(s & 0x0070_0000, 0x0050_0000, "16 bits a pixel");
    assert_eq!(p.d.madctl, 0);
}

/// The section round-trips at the boot's end (its RAM whole, 36,608 cells); a pixel or read count past its buffer is
/// refused on load, and so is another panel's size.
#[test]
fn the_section_round_trips() {
    let mut p = Port::new();
    p.boot();
    p.cmd(op::RAMWR, &[0xAB]);
    let bytes = save(dcs16::SECTION.name, &mut p.d).unwrap();
    // the facts, the RAM, fb_generation, cur_op, have_cmd, param_ix, args, six u16s, pix_hi and pix_n, rd_q, its head
    // and tail, colmod, the colour table, the partial mode and its two rows, madctl, four modes and te_mode,
    // reset_pin, nine counters
    assert_eq!(
        bytes.len(),
        2 * 8 + 176 * 208 * 2 + 8 + 1 + 1 + 2 + 4 + 6 * 2 + 2 + READ_QUEUE + 2 + 2 + LEVELS + 5 + 5 + 1 + 9 * 8
    );
    let mut twin = Dcs16::new(&DCS16_PANELS[0]).unwrap();
    load(dcs16::SECTION.name, &mut twin, &bytes).unwrap();
    assert_eq!(save(dcs16::SECTION.name, &mut twin).unwrap(), bytes);
    assert_eq!((twin.pix_n, twin.pix_hi, twin.n_pixels), (1, 0xAB, 176 * 208));
    assert_eq!(twin.ram(), p.d.ram());
    // pix_n is saved after 2 facts, the RAM, fb_generation, cur_op, have_cmd, param_ix, args, six u16s and pix_hi
    let at = 2 * 8 + 176 * 208 * 2 + 8 + 1 + 1 + 2 + 4 + 6 * 2 + 1;
    let mut bad = bytes.clone();
    bad[at] = 3;
    assert!(load(dcs16::SECTION.name, &mut twin, &bad).is_err());
    // rd_tail, after pix_n, the queue and rd_head: past the queue's five bytes
    let mut bad = bytes.clone();
    bad[at + 1 + READ_QUEUE + 1] = READ_QUEUE as u8 + 1;
    assert!(load(dcs16::SECTION.name, &mut twin, &bad).is_err());
    static SMALL: dcs16::Dcs16Panel = dcs16::Dcs16Panel {
        name: "small",
        cols: 4,
        rows: 4,
        id: [0; 3],
        reads_565: true,
    };
    let mut other = Dcs16::new(&SMALL).unwrap();
    assert!(
        load(dcs16::SECTION.name, &mut other, &bytes).is_err(),
        "another panel's size"
    );
}
