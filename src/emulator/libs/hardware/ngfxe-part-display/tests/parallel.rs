// SPDX-License-Identifier: MPL-2.0

//! The parallel port's panels: 05.50's panel initialisation through the 8080 transport, the set-up word's chunks, the
//! parallel command table, the tearing line and the sections.
//!
//! The port routines and driver steps below reconstruct 05.50's at the addresses their docs give \[C:fw\]; they are not
//! part of the model.

use ngfxe_emu_core::Effects;
use ngfxe_emu_state::{load, save};
use ngfxe_part_display::cmds::{cmd_spec_in, counts_in, op};
use ngfxe_part_display::geometry::{FB_H, FB_W, ORG_COL, ORG_ROW};
use ngfxe_part_display::panel::{CmdSet, PANELS, PARALLEL_PANELS, panel_by_name, parallel_panel_by_name};
use ngfxe_part_display::parallel::{COUNT, DC_DATA, MORE, READ};
use ngfxe_part_display::{Lcd, LcdTe, LcdView, Parallel8080, state};

/// The set-up word of a command (05.50 `0x0AE626`).
const SETUP_CMD: u32 = 0x0B38_0000;
/// The set-up word of a data chunk's first part (05.50 `0x0AE5A4`, `0x0AE6B6`), its count below.
const SETUP_DATA: u32 = 0x0B3C_0000;
/// The set-up word of a data chunk's later parts.
const SETUP_MORE: u32 = 0x8B3C_0000;

/// The panel behind the port, the transport, and the context its reads take the fault value from.
struct Port {
    lcd: Lcd,
    bus: Parallel8080,
    fx: Effects,
}

impl Port {
    fn new(panel: &str) -> Port {
        let p = parallel_panel_by_name(panel).expect("the parallel panels carry this panel");
        Port {
            lcd: Lcd::new(p, &LcdView::CENTRED).unwrap(),
            bus: Parallel8080::new(),
            fx: Effects::default(),
        }
    }

    // --- the firmware's port routines, reconstructed ---

    /// `0x0AE626`: one command byte.
    fn cmd(&mut self, op: u8) {
        self.bus.write_word(&mut self.lcd, SETUP_CMD, u32::from(op));
    }

    /// `0x0AE5A4`: data bytes, sixteen a chunk, four a word, the first in bits 0–7.
    fn bytes(&mut self, b: &[u8]) {
        for (k, chunk) in b.chunks(16).enumerate() {
            let setup = if k == 0 { SETUP_DATA } else { SETUP_MORE } + (chunk.len() as u32 - 1);
            for w in chunk.chunks(4) {
                let word = w.iter().rev().fold(0u32, |a, &x| (a << 8) | u32::from(x));
                self.bus.write_word(&mut self.lcd, setup, word);
            }
        }
    }

    /// `0x0AE6B6`: data words, four a chunk.
    fn words(&mut self, w: &[u32]) {
        for chunk in w.chunks(4) {
            let setup = SETUP_DATA + (4 * chunk.len() as u32 - 1);
            for &x in chunk {
                self.bus.write_word(&mut self.lcd, setup, x);
            }
        }
    }

    /// `0x0AE64E`: a read under the set-up word `0x08BC0000`, two FIFO reads with the first dropped.
    fn read(&mut self) -> u8 {
        let _ = self.bus.read_word(&mut self.lcd, &self.fx);
        self.bus.read_word(&mut self.lcd, &self.fx) as u8
    }

    // --- the driver, reconstructed ---

    /// `0x0958F2`: the window, rows then columns, and RAMWR.
    fn window(&mut self, r0: u8, r1: u8, c0: u8, c1: u8) {
        self.cmd(op::PASET);
        self.bytes(&[r0, r1]);
        self.cmd(op::CASET);
        self.bytes(&[c0, c1]);
        self.cmd(op::RAMWR);
    }

    /// The probe `0x095804` after the reset line and the port's start: RDDID1–3, the maker named by ID1.
    fn probe(&mut self) -> (&'static str, [u8; 3]) {
        // the reset line on GenIO 4: held, then released
        self.lcd.reset_pin(false);
        self.lcd.reset_pin(true);
        let mut id = [0u8; 3];
        for (k, rd) in [op::RDDID1, op::RDDID2, op::RDDID3].into_iter().enumerate() {
            self.cmd(rd);
            id[k] = self.read();
        }
        let maker = match id[0] {
            0x83 => "SHARP",
            0x29 => "SEIKO",
            _ => "UNKNOWN",
        };
        (maker, id)
    }

    /// The power-on `0x09592E` (mode `0x6F`): the waits and the call `0x22D5F8(2)` left out.
    fn power_on(&mut self) {
        self.cmd(op::SLPOUT);
        self.cmd(op::COLMOD);
        self.bytes(&[0x05]);
        self.cmd(op::VND_32);
        self.bytes(&[0x01, 0x01, 0x82, 0x82]);
        self.cmd(op::MADCTL);
        self.bytes(&[0x00]);
        self.window(0x01, 0x82, 0x01, 0x82);
        for _ in 0..0x2184 {
            self.words(&[0]);
        }
        self.cmd(op::TEON);
        self.bytes(&[0x00]);
        self.cmd(op::DISPON);
    }
}

/// A frame's pixel at visible (`row`, `col`): RGB565, every bit position exercised.
fn frame_px(row: u16, col: u16) -> u16 {
    (row << 9) ^ (col << 2) ^ (row * 5 + col)
}

/// Two pixels as the driver's word holds them: each pixel's bytes swapped so its high byte leaves first (the test
/// pattern at 05.50 `0x095A9E`).
fn pixel_word(a: u16, b: u16) -> u32 {
    u32::from(a.swap_bytes()) | (u32::from(b.swap_bytes()) << 16)
}

/// Both makers' panels answer the probe as 05.50 reads it: each read's answer after its dummy byte, ID1 naming the
/// maker.
#[test]
fn the_probe_names_each_maker() {
    for (panel, maker, id1) in [("lr38860", "SHARP", 0x83), ("seiko-4850339", "SEIKO", 0x29)] {
        let mut p = Port::new(panel);
        let (named, id) = p.probe();
        assert_eq!((named, id[0]), (maker, id1), "{panel}");
        assert_eq!(p.bus.n_reads, 6, "two reads an id byte");
        assert_eq!(p.lcd.n_starved_reads, 0, "{panel}: a dummy byte, then the answer");
        assert_eq!(p.lcd.n_unknown_cmds, 0);
    }
    assert_eq!(PARALLEL_PANELS.len(), 2);
    assert!(panel_by_name("lr38860").is_none(), "not a serial-link panel");
}

/// 05.50's panel initialisation completes: the power-on stream decoded with nothing unknown, overrun or orphaned, the
/// controller out of sleep, 16 bits a pixel, the display and the tearing line on, and its RAM written: the clear's
/// 17,160 pixels (130 × 132 into the 130 × 130 window 1–130, wrapping), then a frame's 128 × 128 into the view.
#[test]
fn the_power_on_completes_with_the_ram_written() {
    let mut p = Port::new("lr38860");
    p.probe();
    // a pixel painted at cell (0, 0) before the power-on, outside the window it clears
    p.cmd(op::COLMOD);
    p.bytes(&[0x05]);
    p.cmd(op::RAMWR);
    p.bytes(&[0xFF, 0xFF]);
    assert_eq!(p.lcd.ram_cell(0, 0), 0xFFFF);
    p.power_on();
    let l = &p.lcd;
    assert_eq!(
        (
            l.n_unknown_cmds,
            l.n_param_overrun,
            l.n_orphan_params,
            l.n_pixels_dropped
        ),
        (0, 0, 0, 0)
    );
    assert!(l.sleep_out && l.display_on && l.te_on && l.tearing());
    assert_eq!((l.colmod, l.madctl, l.te_mode), (0x05, 0x00, 0x00));
    assert_eq!(l.n_pixels, 1 + 17_160);
    assert_eq!(l.ram_cell(0, 0), 0xFFFF, "cell (0, 0) is outside the window 1-130");
    assert_eq!(l.ram_cell(1, 1), 0x0000, "the clear wrote the window");

    // a frame: the window 2-129 (05.50 0x095DE8) and 128 x 128 pixels, two a word
    p.window(0x02, 0x81, 0x02, 0x81);
    let mut w = Vec::new();
    for row in 0..FB_H {
        for col in (0..FB_W).step_by(2) {
            w.push(pixel_word(frame_px(row, col), frame_px(row, col + 1)));
        }
    }
    p.words(&w);
    let l = &p.lcd;
    assert_eq!(l.n_pixels, 1 + 17_160 + 16_384);
    for (row, col) in [(0, 0), (0, 127), (63, 64), (127, 0), (127, 127)] {
        assert_eq!(
            l.ram_cell(ORG_ROW + row, ORG_COL + col),
            frame_px(row, col),
            "({row}, {col})"
        );
        assert_eq!(l.view_pixel(row, col), frame_px(row, col));
    }
    assert_eq!(l.ram_cell(1, 1), 0x0000, "the border cell untouched by the frame");
    let mut rgb = vec![0u8; usize::from(FB_W) * usize::from(FB_H) * 3];
    l.render_rgb888(&mut rgb).unwrap();
    assert!(rgb.iter().any(|&b| b != 0), "the glass shows the frame");
    assert_eq!(p.bus.n_cut, 0);
}

/// The set-up word's chunks: a count spans words, the last word carries what is left, D/C follows bit 18, and a word
/// under another set-up word than its chunk's cuts the chunk short, counted.
#[test]
fn the_set_up_words_chunks() {
    assert_eq!((COUNT, DC_DATA, READ, MORE), (0x3FFFF, 1 << 18, 1 << 23, 1 << 31));
    let mut p = Port::new("seiko-4850339");
    p.cmd(op::PASET);
    // seven bytes in two words: PASET takes two, the rest overrun it
    p.bus.write_word(&mut p.lcd, SETUP_DATA + 6, 0x0403_0201);
    p.bus.write_word(&mut p.lcd, SETUP_DATA + 6, 0xAA07_0605);
    assert_eq!((p.lcd.page_start, p.lcd.page_end), (0x01, 0x02));
    assert_eq!((p.lcd.n_params, p.lcd.n_param_overrun, p.bus.n_bytes), (7, 5, 1 + 7));
    // a chunk of eight bytes cut after one word by a command
    p.bus.write_word(&mut p.lcd, SETUP_DATA + 7, 0x0000_0000);
    p.cmd(op::NORON);
    assert_eq!(p.bus.n_cut, 1);
    assert_eq!(p.lcd.cur_op, op::NORON);
    // a read ends a chunk
    p.bus.write_word(&mut p.lcd, SETUP_DATA + 7, 0);
    let _ = p.bus.read_word(&mut p.lcd, &p.fx);
    assert_eq!(p.bus.left, 0);
}

/// The parallel table is separate: `0x32` and the tearing pair are unknown to the serial panels, and the serial table
/// keeps its shape.
#[test]
fn the_parallel_table_is_apart() {
    assert_eq!(counts_in(CmdSet::Serial), (28, 46), "the serial table as recorded");
    assert_eq!(counts_in(CmdSet::Parallel), (19, 1));
    for o in [op::VND_32, op::TEOFF, op::TEON] {
        assert!(
            cmd_spec_in(CmdSet::Serial, o).is_none(),
            "0x{o:02X} unknown on the serial link"
        );
        assert!(cmd_spec_in(CmdSet::Parallel, o).is_some());
    }
    assert_eq!(cmd_spec_in(CmdSet::Parallel, op::VND_32).unwrap().nargs, 4);
    for o in [op::INVON, op::SETCON, op::BSTRON, 0xB0, 0xC4] {
        assert!(
            cmd_spec_in(CmdSet::Parallel, o).is_none(),
            "0x{o:02X} is no parallel panel's"
        );
    }
    for p in &PANELS {
        assert!(matches!(p.cmds, CmdSet::Serial | CmdSet::Mono(_)), "{}", p.name);
    }
    for p in &PARALLEL_PANELS {
        assert_eq!(p.cmds, CmdSet::Parallel, "{}", p.name);
    }
}

/// The tearing line: off at power-on and through the reset line, TEOFF its pair; the `lcd.te` section round-trips and
/// the `lcd` section's length is the serial panels' whatever TEON says.
#[test]
fn the_tearing_line_and_the_sections() {
    let mut p = Port::new("lr38860");
    assert!(!p.lcd.tearing());
    p.cmd(op::TEON);
    p.bytes(&[0x01]);
    assert!(p.lcd.tearing());
    p.lcd.reset_pin(false);
    assert!(!p.lcd.tearing(), "low while the reset line holds the panel");
    p.lcd.reset_pin(true);
    assert!(!p.lcd.tearing(), "the reset's rising edge turns it off");
    p.cmd(op::TEON);
    p.bytes(&[0x01]);
    p.cmd(op::TEOFF);
    assert!(!p.lcd.tearing());
    p.cmd(op::TEON);
    p.bytes(&[0x01]);

    let te = save(state::TE_SECTION.name, &mut LcdTe(&mut p.lcd)).unwrap();
    assert_eq!(te.len(), 2);
    let mut twin = Lcd::new(parallel_panel_by_name("lr38860").unwrap(), &LcdView::CENTRED).unwrap();
    load(state::TE_SECTION.name, &mut LcdTe(&mut twin), &te).unwrap();
    assert_eq!((twin.te_on, twin.te_mode), (true, 0x01));

    let serial = save(
        "lcd",
        &mut Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::CENTRED).unwrap(),
    )
    .unwrap();
    let parallel = save("lcd", &mut p.lcd).unwrap();
    assert_eq!(parallel.len(), serial.len(), "TEON is not in the lcd section");

    let bus = save("lcd.bus", &mut p.bus).unwrap();
    let mut back = Parallel8080::new();
    load("lcd.bus", &mut back, &bus).unwrap();
    assert_eq!(back, p.bus);
}
