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
    self, COMMANDS, DCS16_PANELS, Dcs16, NARGS_STREAM, READ_QUEUE, command, dcs16_panel_by_name, op, status,
};

/// A command's set-up word: one byte, the D/C line low (`lcd.ldd` `0x5040BB84`).
const SETUP_CMD: u32 = 0x0228_0000;
/// An operand chunk's set-up word, its count below (`lcd.ldd` `0x5040BBA0`).
const SETUP_DATA: u32 = 0x022C_0000;
/// A long data chunk's set-up word, as the display driver's DMA chunk carries it (`0x092C1B7F` for 7,040 bytes).
const SETUP_ROWS: u32 = 0x092C_0000;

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

/// The table: seventeen commands modelled, two declared and doing nothing (`0x24` with one operand, `0xD0` with none),
/// `CASET` and `PASET` with four operands, `RAMWR` streaming; every opcode once.
#[test]
fn the_table_has_its_shape() {
    let l1 = COMMANDS.iter().filter(|c| c.rung == Rung::L1).count();
    assert_eq!((l1, COMMANDS.len() - l1), (17, 2));
    assert_eq!(
        command(op::RDDST).map(|c| (c.name, c.nargs, c.rung)),
        Some(("RDDST", 0, Rung::L1))
    );
    let declared: Vec<(u8, u8)> = COMMANDS
        .iter()
        .filter(|c| c.rung == Rung::L0)
        .map(|c| (c.op, c.nargs))
        .collect();
    assert_eq!(declared, [(0x24, 1), (0xD0, 0)]);
    assert_eq!(command(op::CASET).map(|c| c.nargs), Some(4));
    assert_eq!(command(op::PASET).map(|c| c.nargs), Some(4));
    assert_eq!(command(op::RAMWR).map(|c| c.nargs), Some(NARGS_STREAM));
    let mut ops: Vec<u8> = COMMANDS.iter().map(|c| c.op).collect();
    ops.sort_unstable();
    ops.dedup();
    assert_eq!(ops.len(), COMMANDS.len(), "an opcode twice");
    assert!(command(0x2E).is_none(), "RAMRD is not taken");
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
/// its pixels; a `COLMOD` other than 16 bits drops them too; a `RAMWR` byte left alone at a command makes no pixel.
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
    // COLMOD 3: every byte dropped
    p.cmd(op::CASET, &[0, 0, 0, 175]);
    p.cmd(op::COLMOD, &[3]);
    p.cmd(op::RAMWR, &[7, 7, 7]);
    assert_eq!(p.d.n_pixels_dropped, dropped + 6);
    p.cmd(op::COLMOD, &[5]);
    // a lone byte then a command: no pixel
    let n = p.d.n_pixels;
    p.cmd(op::RAMWR, &[0x55]);
    p.cmd(op::NORON, &[]);
    assert_eq!((p.d.n_pixels, p.d.pix_n), (n, 0));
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
    // unknown: RAMRD, its operands absorbed
    let unknown = p.d.n_unknown_cmds;
    p.cmd(0x2E, &[1, 2, 3]);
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
    // and tail, colmod and madctl, four modes and te_mode, reset_pin, nine counters
    assert_eq!(
        bytes.len(),
        2 * 8 + 176 * 208 * 2 + 8 + 1 + 1 + 2 + 4 + 6 * 2 + 2 + READ_QUEUE + 2 + 2 + 5 + 1 + 9 * 8
    );
    let mut twin = Dcs16::new(&DCS16_PANELS[0]).unwrap();
    load(dcs16::SECTION.name, &mut twin, &bytes).unwrap();
    assert_eq!(save(dcs16::SECTION.name, &mut twin).unwrap(), bytes);
    assert_eq!((twin.pix_n, twin.pix_hi, twin.n_pixels), (1, 0xAB, 176 * 208));
    assert_eq!(twin.ram(), p.d.ram());
    // pix_n is saved after 2 facts, the RAM, fb_generation, cur_op, have_cmd, param_ix, args, six u16s and pix_hi
    let at = 2 * 8 + 176 * 208 * 2 + 8 + 1 + 1 + 2 + 4 + 6 * 2 + 1;
    let mut bad = bytes.clone();
    bad[at] = 2;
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
    };
    let mut other = Dcs16::new(&SMALL).unwrap();
    assert!(
        load(dcs16::SECTION.name, &mut other, &bytes).is_err(),
        "another panel's size"
    );
}
