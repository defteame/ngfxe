// SPDX-License-Identifier: MPL-2.0

//! The serial panels: the boot's panel detection (both builds' LDS172 probes, X4's three reads with no dummy, the
//! silent Epson fallback flagged), the 128 × 128 window painted into the 132 × 132 RAM at +2/+2, the glass, and the
//! state.
//!
//! The probe drivers reconstruct the firmware and are not part of the model: `hw_lcd_detect` (0x0134DAD0),
//! `lds172_read_id` (0x0134F13A), `x4_read_id` (0x0135110E). The measured firmware tables they use (the X4 accept
//! lists, the LCD-type id list) live here with them.

use ngfxe_device_bench::round_trip_bytes;
use ngfxe_emu_core::{Effects, ResetKind, ResultCode};
use ngfxe_emu_state::{load, save};
use ngfxe_part_display::cmds::{NARGS_STREAM, cmd_spec_in, op};
use ngfxe_part_display::geometry::{
    COLMOD_8BPP, COLMOD_12BPP, COLMOD_16BPP, FB_H, FB_W, ORG_COL, ORG_ROW, PIXEL_OFF, RAM_CELLS, RAM_H, RAM_W,
};
use ngfxe_part_display::panel::{CmdSet, PANELS, PageRam, panel_by_name};
use ngfxe_part_display::{Lcd, LcdView, state};

// The firmware's and the module's facts, not the model's.

/// The whole glass of the 84 × 48 monochrome panel.
const MONO_84X48: LcdView = LcdView {
    org_row: 0,
    org_col: 0,
    rows: 48,
    cols: 84,
};
/// The whole glass of the 96 × 65 monochrome panel: 64 rows and one of the last page.
const MONO_96X65: LcdView = LcdView {
    org_row: 0,
    org_col: 0,
    rows: 65,
    cols: 96,
};
/// The glass's columns (the service manual): the UPP boards' view, and the four layers' arithmetic below.
const GLASS_W: u16 = 130;
/// The glass's rows.
const GLASS_H: u16 = 130;
/// The painted window's last cell on each axis: 2 + 128 − 1 = 129 = 0x81, the literal the firmware sends \[C\].
const WIN_LAST: u16 = ORG_ROW + FB_H - 1;
/// The id `hw_lcd_init` installs when detection answers nothing: the Epson fallback \[C\].
const FALLBACK_DRIVER_ID: u8 = 0x14;

/// One of the firmware's X4 accept-set pairs.
struct AcceptSet {
    mcusw: &'static str,
    flash_va: u32,
    id3: &'static [u8],
    id1: &'static [u8],
}

/// The X4 accept lists per build, byte-exact: 04.08's at flash 0x016BD754, `00 03 ff ff | 00 fe 00 29 ff ff`; 05.15 and
/// later widen ID3 to {0x03, 0x13} \[C\].
const ACCEPTS: [AcceptSet; 2] = [
    AcceptSet {
        mcusw: "04.08",
        flash_va: 0x016B_D754,
        id3: &[0x03],
        id1: &[0xFE, 0x29],
    },
    AcceptSet {
        mcusw: "05.15+",
        flash_va: 0,
        id3: &[0x03, 0x13],
        id1: &[0xFE, 0x29],
    },
];

/// 04.08's LCD-type id list, 0x00-terminated in the image at flash 0x016BB724 \[C\].
const TYPEIDS_0408: [u8; 14] = [
    0x0D, 0x14, 0x17, 0x0B, 0x0E, 0x0F, 0x10, 0x11, 0x16, 0x13, 0x18, 0x19, 0x1A, 0x1B,
];

fn has(list: &[u8], v: u8) -> bool {
    list.contains(&v)
}

/// The panel on the 9-bit link, and the context its reads take the fault value from.
struct Rig {
    lcd: Lcd,
    fx: Effects,
}

impl Rig {
    fn new(panel: &str) -> Rig {
        let p = panel_by_name(panel).expect("the panel catalogue must carry this panel");
        Rig {
            lcd: Lcd::new(p, &LcdView::CENTRED).unwrap(),
            fx: Effects::default(),
        }
    }

    fn bind(&mut self, panel: &str) {
        let p = panel_by_name(panel).expect("the panel catalogue must carry this panel");
        self.lcd = Lcd::new(p, &LcdView::CENTRED).unwrap();
    }

    fn cmd(&mut self, op: u8) {
        self.lcd.write(false, op);
    }

    fn dat(&mut self, v: u8) {
        self.lcd.write(true, v);
    }

    fn rd(&mut self) -> u8 {
        self.lcd.read(&self.fx).1
    }

    // --- the firmware, reconstructed ---

    /// `lds172_read_id` as 04.08 has it (0x0134F13A): two reads into one byte; the caller compares the second.
    fn fw_probe_lds172_0408(&mut self) -> (bool, u8, u8) {
        self.cmd(op::SLPOUT);
        self.cmd(op::RDDID1);
        let first = self.rd();
        let second = self.rd();
        (second == 0x45, first, second)
    }

    /// The same probe as 06.34 has it (0x010F10B0): one read after each of 0xDA, 0xDB, 0xDC; the caller
    /// (0x011C36D0) compares the byte after 0xDA.
    fn fw_probe_lds172_0634(&mut self) -> (bool, u8, u8, u8) {
        self.cmd(op::SLPOUT);
        self.cmd(op::RDDID1);
        let id1 = self.rd();
        self.cmd(op::RDDID2);
        let id2 = self.rd();
        self.cmd(op::RDDID3);
        let id3 = self.rd();
        (id1 == 0x45, id1, id2, id3)
    }

    /// `x4_read_id` (0x0135110E) and the two accept passes: three reads, no dummy.
    fn fw_probe_x4(&mut self, a: &AcceptSet) -> (bool, u8, u8, u8) {
        self.cmd(op::SLPOUT);
        self.cmd(op::RDDID1);
        let id1 = self.rd();
        self.cmd(op::RDDID2);
        let id2 = self.rd();
        self.cmd(op::RDDID3);
        let id3 = self.rd();
        (has(a.id3, id3) && has(a.id1, id1), id1, id2, id3)
    }

    /// `hw_lcd_detect` (0x0134DAD0) and `hw_lcd_init`'s fallback. `flagged` is the test's own: answering nothing must
    /// be flagged, never passed.
    fn fw_lcd_detect(&mut self, a: &AcceptSet) -> (u8, bool) {
        for id in TYPEIDS_0408 {
            if id == 0x16 && self.fw_probe_lds172_0408().0 {
                return (0x16, false);
            }
            if id == 0x1A && self.fw_probe_x4(a).0 {
                return (0x1A, false);
            }
        }
        (FALLBACK_DRIVER_ID, true)
    }

    /// The firmware's window-set (`lcd_set_area`, LDS172 0x0134DEFC): PASET with the first pair (the rows), CASET with
    /// the second (the columns), then RAMWR \[C\].
    fn fw_set_area(&mut self, row_first: u8, row_last: u8, col_first: u8, col_last: u8) {
        self.cmd(op::PASET);
        self.dat(row_first);
        self.dat(row_last);
        self.cmd(op::CASET);
        self.dat(col_first);
        self.dat(col_last);
        self.cmd(op::RAMWR);
    }

    /// One pixel pair as the three wire bytes \[C\].
    fn send_pair(&mut self, p1: u16, p2: u16) {
        let (r1, g1, b1) = ((p1 >> 8) & 0xF, (p1 >> 4) & 0xF, p1 & 0xF);
        let (r2, g2, b2) = ((p2 >> 8) & 0xF, (p2 >> 4) & 0xF, p2 & 0xF);
        self.dat(((r1 << 4) | g1) as u8);
        self.dat(((b1 << 4) | r2) as u8);
        self.dat(((g2 << 4) | b2) as u8);
    }

    fn paint_all(&mut self, px: u16) {
        self.fw_set_area(ORG_ROW as u8, WIN_LAST as u8, ORG_COL as u8, WIN_LAST as u8);
        for _ in 0..(usize::from(FB_W) * usize::from(FB_H) / 2) {
            self.send_pair(px, px);
        }
    }

    /// The power saver's refresh as the LDS172 driver does it: a window of 0x21 rows from `first` and a DMA of 32
    /// rows into it (04.08 0x0134E58A; 06.34 0x010F0484) \[C\].
    fn paint_band(&mut self, first: u8, px: u16) {
        self.fw_set_area(first, first + 0x20, ORG_COL as u8, WIN_LAST as u8);
        for _ in 0..(32 * usize::from(FB_W) / 2) {
            self.send_pair(px, px);
        }
    }

    fn glass_row_is(&self, row: u16, px: u16) -> bool {
        (0..FB_W).all(|c| self.lcd.glass_pixel(row, c) == px)
    }

    /// Visible rows the controller drives, and the first and last of them (`0xFFFF` for none).
    fn driven_rows(&self) -> (u16, u16, u16) {
        let (mut n, mut first, mut last) = (0u16, 0xFFFFu16, 0xFFFFu16);
        for r in 0..FB_H {
            if self.lcd.row_driven(ORG_ROW + r) {
                if n == 0 {
                    first = r;
                }
                last = r;
                n += 1;
            }
        }
        (n, first, last)
    }
}

/// A 12-bit RGB444 cell as the panel stores it.
fn rgb444(r: u16, g: u16, b: u16) -> u16 {
    ((r & 0xF) << 8) | ((g & 0xF) << 4) | (b & 0xF)
}

/// The colour a visible pixel gets: a transposed or offset-by-one paint cannot pass.
fn expected_px(row: u16, col: u16) -> u16 {
    rgb444(row & 0xF, col & 0xF, (row * 3 + col) & 0xF)
}

#[test]
fn test_lcd_state_roundtrip() {
    let mut g = Rig::new("lds172");
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.paint_all(rgb444(15, 15, 15));
    g.cmd(op::PTLAR);
    g.dat(0x04);
    g.dat(0x24);
    g.cmd(op::PTLON);
    g.fw_set_area(8, 0x28, ORG_COL as u8, WIN_LAST as u8);
    for i in 0..100u16 {
        g.send_pair(expected_px(0, i), expected_px(1, i));
    }
    g.dat(0x5A); // one byte of the next pair
    let mut twin = Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::CENTRED).unwrap();
    let bytes = round_trip_bytes("lcd", &mut g.lcd, &mut twin);
    assert_eq!(
        bytes.len(),
        4 * 8 + RAM_CELLS * 2 + 8 + 4 + 4 + 4 + 3 + 1 + 4 + 4 + 7 + 7 + 3 + 9 * 8,
        "the section's size is the recorded one"
    );
    assert_eq!(state::STATE_VERSION, 1);
    for b in [0xA5, 0x3C, 0x12, 0x34, 0x56] {
        g.lcd.write(true, b);
        twin.write(true, b);
    }
    g.lcd.write(false, op::CASET);
    twin.write(false, op::CASET);
    let mut diff = 0u32;
    for r in 0..FB_H {
        for c in 0..FB_W {
            if g.lcd.glass_pixel(r, c) != twin.glass_pixel(r, c) {
                diff += 1;
            }
        }
    }
    assert_eq!(diff, 0);
    assert!(g.lcd.ram() == twin.ram());
    assert!(twin.partial_mode);
    assert_eq!(twin.fb_generation, g.lcd.fb_generation);
    // the derived current command came back from its opcode
    assert_eq!(twin.current().map(|c| c.name), Some("CASET"));
}

#[test]
fn test_lcd_detect() {
    let a0408 = &ACCEPTS[0];
    assert_eq!(a0408.mcusw, "04.08");
    assert_eq!(a0408.flash_va, 0x016B_D754);
    assert_eq!(a0408.id3.len(), 1);
    assert_eq!(a0408.id3[0], 0x03);
    assert_eq!(a0408.id1.len(), 2);
    assert_eq!(a0408.id1[0], 0xFE);
    assert_eq!(a0408.id1[1], 0x29);
    let a0515 = &ACCEPTS[1];
    assert_eq!(a0515.id3.len(), 2);
    assert!(has(a0515.id3, 0x03));
    assert!(has(a0515.id3, 0x13));

    let ids = TYPEIDS_0408;
    assert_eq!(ids.len(), 14);
    assert_eq!(ids[0], 0x0D);
    assert_eq!(ids[1], 0x14);
    assert_eq!(ids[8], 0x16); // LDS172 is probed before X4 ...
    assert_eq!(ids[12], 0x1A); // ... because it comes first in the list
    assert_eq!(ids[13], 0x1B); // 0x1B is listed but has no driver here
    assert!(has(&ids, FALLBACK_DRIVER_ID), "the fallback must itself be in the list");

    // --- LDS172: both builds' probes against one panel ---
    let mut g = Rig::new("lds172");
    let (got, flagged) = g.fw_lcd_detect(a0408);
    assert_eq!(got, 0x16);
    assert!(!flagged, "LDS172 must be recognised, not fall back");

    g.bind("lds172");
    let (ok, first, second) = g.fw_probe_lds172_0408();
    assert!(ok);
    assert_eq!(second, 0x45);
    assert_eq!(first, 0x45, "no dummy: 06.34 depends on it");
    assert_eq!(g.lcd.n_starved_reads, 0);

    g.bind("lds172");
    let (ok, _l1, l2, l3) = g.fw_probe_lds172_0634();
    assert!(
        ok,
        "06.34 reads ONE byte after 0xDA; a dummy there sends it to the Epson fallback"
    );
    assert_eq!(l2, panel_by_name("lds172").unwrap().id2);
    assert_eq!(l3, 0x03);

    // --- X4: ID1 in {0xFE, 0x29}, ID3 == 0x03, no dummy ---
    g.bind("x4");
    let (got, flagged) = g.fw_lcd_detect(a0408);
    assert_eq!(got, 0x1A);
    assert!(!flagged);
    g.bind("x4");
    let (ok, i1, _i2, i3) = g.fw_probe_x4(a0408);
    assert!(ok);
    assert!(has(a0408.id1, i1));
    assert_eq!(i3, 0x03);
    assert_eq!(i1, panel_by_name("x4").unwrap().id1, "the first byte after 0xDA is ID1");
    assert!(has(a0515.id3, i3));
    assert!(has(a0515.id1, i1));

    // --- no answer => the Epson fallback, and the harness flags it ---
    g.bind("sed15g10ito");
    let (got, flagged) = g.fw_lcd_detect(a0408);
    assert_eq!(got, FALLBACK_DRIVER_ID);
    assert!(
        flagged,
        "answering nothing must be flagged (the boot's panel detection)"
    );
    assert!(g.lcd.n_starved_reads > 0, "a starved read is counted");
    g.cmd(op::RDDID1);
    let (answered, nothing) = g.lcd.read(&g.fx);
    assert!(!answered);
    assert_eq!(nothing, 0, "the fault-policy value: ABORT and ZERO both yield 0");

    // --- the read FIFO does not leak across commands ---
    g.bind("lds172");
    g.cmd(op::RDDID1); // answered, never read
    g.cmd(op::RDDID2); // a new read sequence starts
    let d2 = g.rd();
    let v2 = g.rd();
    assert!(d2 != 0x45 && v2 != 0x45, "a leftover 0x45 must not leak");
    assert_eq!(d2, panel_by_name("lds172").unwrap().id2);
    assert_eq!(v2, d2, "the repeat re-delivers id2");
    g.cmd(op::NORON); // a non-read command closes the read
    assert!(
        !g.lcd.read(&g.fx).0,
        "a repeat after a non-read command would be invented"
    );

    // --- the LDS172 resume validity rule ---
    let lds = panel_by_name("lds172").unwrap();
    assert!(lds.id2 != 0x00 && lds.id2 != 0xFF);
    assert!(lds.reg_d4 != 0x00 && lds.reg_d4 != 0xFF);
    assert!(lds.reg_d5 != 0x00 && lds.reg_d5 != 0xFF);
    assert_eq!(lds.id3, 0x03);
    assert!(lds.id2 <= 0xC0, "the power-on script then writes MADCTL 0x48");

    // 0xD4/0xD5 answer on LDS172 and must not on X4, which writes them
    g.bind("lds172");
    g.cmd(op::RDVND4);
    assert!(g.lcd.read(&g.fx).0);
    g.bind("x4");
    g.cmd(op::RDVND4);
    assert!(!g.lcd.read(&g.fx).0, "X4 writes 0xD4");

    // --- the panel array is data, and AMAZON's LCD-TYPE id, 0x1B, is a driver id ---
    assert!(PANELS.len() >= 4);
    let amz = panel_by_name("amazon").unwrap();
    assert_ne!(amz.id3, 0x1B, "0x1B is a driver-type id, never an ID3 value");
    assert!(!panel_by_name("lds172").unwrap().dummy_read);
    assert!(panel_by_name("lds172").unwrap().read_repeats);
    assert!(!panel_by_name("x4").unwrap().dummy_read);
    assert!(!amz.dummy_read);

    // --- the deferred-action rule: called from inside the UIF's register write, the panel queues nothing ---
    let mut g = Rig::new("lds172");
    let cb = g.fx.enter_callback(true);
    let (got, _) = g.fw_lcd_detect(a0408);
    assert!(g.fx.leave_callback(cb));
    assert_eq!(got, 0x16);
    assert_eq!(g.fx.counters().n_defer_posted, 0);
    assert_eq!(g.fx.counters().n_defer_drained, 0);
    assert!(g.fx.pending_abort().is_none(), "the panel must not raise an abort");
    assert!(!g.fx.is_live());

    // --- the discovery hook: an absent slot ---
    g.bind("lds172");
    let serial = |o| cmd_spec_in(CmdSet::Serial, o);
    assert!(serial(0x99).is_none());
    g.cmd(0x99);
    g.dat(0x11);
    g.dat(0x22);
    assert_eq!(g.lcd.n_unknown_cmds, 1);
    assert_eq!(g.lcd.n_orphan_params, 0, "absorbed, not lost");
    g.cmd(op::CASET);
    g.dat(2);
    g.dat(129);
    assert_eq!(g.lcd.col_start, 2);
    assert_eq!(g.lcd.col_end, 129);

    assert_eq!(serial(op::CASET).unwrap().name, "CASET");
    assert_eq!(serial(op::PASET).unwrap().name, "PASET");
    assert_eq!(serial(op::RAMWR).unwrap().name, "RAMWR");
    assert_eq!(serial(op::RDDID1).unwrap().name, "RDDID1");
    assert_eq!(serial(op::BSTRON).unwrap().name, "BSTRON");
    assert_eq!(serial(op::BSTROFF).unwrap().name, "BSTROFF");
    assert_eq!(serial(op::CASET).unwrap().nargs, 2);
    assert_eq!(serial(op::VSCRDEF).unwrap().nargs, 3);
    assert_eq!(serial(op::RAMWR).unwrap().nargs, NARGS_STREAM);
    assert_eq!(serial(0xC4).unwrap().nargs, 14);
    assert_eq!(serial(0xF6).unwrap().nargs, 7);

    // the whole LDS172 resume vendor bank decodes
    let resume_bank = [
        0xE0, 0xE1, 0xE3, 0xE4, 0xE7, 0xE9, 0xEB, 0xEC, 0xED, 0xEF, 0xF0, 0xF1, 0xF2, 0xF6, 0xF7, 0xF9, 0xFB, 0xFC,
    ];
    let before = g.lcd.n_unknown_cmds;
    for c in resume_bank {
        g.cmd(c);
    }
    assert_eq!(g.lcd.n_unknown_cmds, before);

    // and the X4 resume bank, slot [0]
    g.bind("x4");
    let x4_bank = [
        0xB0, 0xB1, 0xB3, 0xB4, 0xB5, 0xC0, 0xC1, 0xC2, 0xC4, 0xD0, 0xD1, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xE0, 0xE1,
        0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xB8, 0xC3,
    ];
    let before = g.lcd.n_unknown_cmds;
    for c in x4_bank {
        g.cmd(c);
    }
    assert_eq!(g.lcd.n_unknown_cmds, before);

    // a data word with no command in front of it
    g.bind("lds172");
    g.dat(0x55);
    assert_eq!(g.lcd.n_orphan_params, 1);

    // more operands than measured: reported, never enforced
    g.bind("lds172");
    g.cmd(op::CASET);
    g.dat(2);
    g.dat(129);
    g.dat(77);
    assert_eq!(g.lcd.n_param_overrun, 1);
    assert_eq!(g.lcd.col_end, 129, "the third operand changed nothing");
}

/// The DCT4 84 x 48 panel is a page-addressed 1bpp stream, not a DCS controller: commands select a page and column
/// nibbles, then each data byte supplies eight vertical pixels (bit 0 at the top).
#[test]
fn mono_page_stream_is_rendered_without_changing_colour_state() {
    let panel = panel_by_name("display-mono-84x48").unwrap();
    let (cols, pages) = (84, 6);
    assert_eq!(panel.cmds, CmdSet::Mono(PageRam { cols, pages }));
    assert!(cmd_spec_in(panel.cmds, 0xB0).is_some());
    assert!(cmd_spec_in(panel.cmds, 0xBF).is_some());
    assert!(cmd_spec_in(panel.cmds, 0x39).is_none());

    let view = MONO_84X48;
    let mut lcd = Lcd::new(panel, &view).unwrap();

    // Power-on is a white, display-off glass. The first refresh selects page 0, column 0x44, and puts one dark dot at
    // its top row.
    assert_eq!(lcd.glass_pixel(0, 0), 0x0FFF);
    lcd.write(false, 0xB0);
    lcd.write(false, 0x14);
    lcd.write(false, 0x04);
    lcd.write(true, 0x01);
    assert_eq!(lcd.mono_page_byte(0, 0x44), 0x01);
    assert_eq!(lcd.mono_page_byte(0, 0x45), 0x00);

    lcd.write(false, 0xAF);
    assert_eq!(lcd.glass_pixel(0, 0x44), 0x0000);
    assert_eq!(lcd.glass_pixel(1, 0x44), 0x0FFF);
    assert_eq!(lcd.glass_pixel(0, 0x45), 0x0FFF);
    assert_eq!(lcd.view_pixel(0, 0x44), 1);
    assert!(lcd.row_driven(0));

    // A native refresh is a continuous six-page, 504-byte transfer. It advances across 84 columns and wraps to the next
    // page (and back).
    lcd.write(false, 0xB1);
    lcd.write(false, 0x10);
    lcd.write(false, 0x00);
    for value in 0..(cols * pages) {
        lcd.write(true, value as u8);
    }
    assert_eq!(lcd.mono_page_byte(0, cols - 1), 0xF7);
    assert_eq!((lcd.wr_page, lcd.wr_col), (1, 0));
    // A page its RAM does not have keeps nothing.
    lcd.write(false, 0xB6);
    lcd.write(true, 0xFF);
    assert_eq!((lcd.mono_page_byte(6, 0), lcd.n_pixels_dropped), (0, 1));
    // Restore the witness byte after the full wrap so inversion can be checked against a known set bit.
    lcd.write(false, 0xB0);
    lcd.write(false, 0x14);
    lcd.write(false, 0x04);
    lcd.write(true, 0x01);

    // INVON swaps the two glass levels; display-off returns the white background. Neither operation loses the packed
    // RAM byte.
    lcd.write(false, 0xA7);
    assert_eq!(lcd.glass_pixel(0, 0x44), 0x0FFF);
    lcd.write(false, 0xAE);
    assert_eq!(lcd.glass_pixel(0, 0x44), 0x0FFF);
    assert_eq!(lcd.mono_page_byte(0, 0x44), 0x01);

    // The packed page bytes, cursor and display state all travel through the existing lcd section without adding
    // fields to the colour snapshot.
    let bytes = save("lcd", &mut lcd).unwrap();
    let mut twin = Lcd::new(panel, &view).unwrap();
    load("lcd", &mut twin, &bytes).unwrap();
    assert_eq!(twin.mono_page_byte(0, 0x44), 0x01);
    assert_eq!(twin.mono_page_byte(0, cols - 1), 0xF7);
    assert_eq!(twin.glass_pixel(0, 0x44), lcd.glass_pixel(0, 0x44));
    assert_eq!(twin.wr_page, lcd.wr_page);
    assert_eq!(twin.wr_col, lcd.wr_col);

    // The colour controller's command table remains the original path.
    assert_eq!(cmd_spec_in(CmdSet::Serial, op::RAMWR).unwrap().nargs, NARGS_STREAM);
}

/// The set-up the firmware sends the monochrome controller, at power-on and every four seconds: every command of it is
/// known, at any contrast, and none but the display's switch moves the picture. A setting of theirs the picture isn't
/// drawn by is still counted.
#[test]
fn the_monochrome_set_up_is_decoded() {
    let mut lcd = Lcd::new(panel_by_name("display-mono-84x48").unwrap(), &MONO_84X48).unwrap();
    for op in [0xB0, 0x10, 0x00] {
        lcd.write(false, op);
    }
    lcd.write(true, 0x05);
    for op in [0xAF, 0xA6, 0xA4, 0x40, 0xC0, 0xEE, 0x2F, 0x21, 0x92, 0xA3] {
        lcd.write(false, op);
    }
    for contrast in (0x20..=0x27).chain(0x80..=0x9F) {
        lcd.write(false, contrast);
    }
    assert_eq!(lcd.n_unknown_cmds, 0);
    let column: Vec<_> = (0..4).map(|row| lcd.glass_pixel(row, 0)).collect();
    assert_eq!(column, [0x0000, 0x0FFF, 0x0000, 0x0FFF]);

    for other in [0x41, 0xC8, 0x28] {
        lcd.write(false, other);
    }
    assert_eq!(lcd.n_unknown_cmds, 3);
}

/// The 96 × 65 panel answers the questions its firmware asks: four identification bits and whether its pump works, each
/// a byte with the bit in its upper half and the inverse in its lower. The firmware reads 1 where bits 3 to 1 are 0 and
/// bits 7 to 5 are not, and the lowest two bits choose the driver: 01 the S6B0727's. The 84 × 48 panel answers nothing.
#[test]
fn the_96_x_65_panel_says_which_controller_it_is() {
    let fx = Effects::default();
    let mut lcd = Lcd::new(panel_by_name("s6b0727").unwrap(), &MONO_96X65).unwrap();
    let mut ask = |op: u8| {
        lcd.write(false, op);
        assert!(lcd.peek().0, "{op:#04X}: a byte waits");
        let (answered, byte) = lcd.read(&fx);
        assert!(answered, "{op:#04X}");
        assert_eq!(byte >> 4, !byte & 0x0F, "{op:#04X}: the bit and its inverse");
        byte & 0x0E == 0 && byte & 0xE0 != 0
    };
    let id = [op::RDDID1, op::RDDID2, op::RDDID3, op::RDDID4].map(&mut ask);
    assert_eq!(id, [true, false, false, false]);
    assert!(ask(op::MONO_RDPUMP), "the pump works");
    assert_eq!((lcd.n_unknown_cmds, lcd.n_starved_reads), (0, 0));

    let mut mute = Lcd::new(panel_by_name("display-mono-84x48").unwrap(), &MONO_84X48).unwrap();
    mute.write(false, op::RDDID1);
    assert!(!mute.read(&fx).0);
}

/// All points on darkens the whole glass whatever the RAM and the inversion say, and leaves the RAM; the software reset
/// puts the registers back and leaves the RAM too. A repeated "show the RAM" is no change of the glass.
#[test]
fn all_points_on_and_the_software_reset_leave_the_ram() {
    let mut lcd = Lcd::new(panel_by_name("s6b0727").unwrap(), &MONO_96X65).unwrap();
    // the last page's one row, the last column
    for op in [0xB8, 0x15, 0x0F] {
        lcd.write(false, op);
    }
    lcd.write(true, 0x01);
    assert_eq!((lcd.wr_page, lcd.wr_col), (0, 0), "past the last page, the first");
    lcd.write(false, 0xAF);
    let corners = |lcd: &Lcd| [(0, 0), (64, 95)].map(|(r, c)| lcd.glass_pixel(r, c));
    assert_eq!(corners(&lcd), [0x0FFF, 0x0000]);

    let before = lcd.fb_generation;
    lcd.write(false, 0xA4);
    assert_eq!(lcd.fb_generation, before);
    lcd.write(false, 0xA5);
    assert_ne!(lcd.fb_generation, before);
    assert_eq!(corners(&lcd), [0x0000; 2]);
    lcd.write(false, 0xA7);
    assert_eq!(corners(&lcd), [0x0000; 2], "before the inversion");
    lcd.write(false, 0xA4);
    assert_eq!(corners(&lcd), [0x0000, 0x0FFF]);

    lcd.write(false, 0xB3);
    lcd.write(false, 0x05);
    lcd.write(false, 0xE2);
    assert_eq!((lcd.wr_page, lcd.wr_col), (0, 0));
    assert!(!lcd.display_on && !lcd.inverted && !lcd.all_pixels_on);
    assert_eq!(lcd.mono_page_byte(8, 95), 0x01, "the RAM stays");
    assert_eq!(corners(&lcd), [0x0FFF; 2], "the display is off");
    assert_eq!(lcd.n_unknown_cmds, 0);
}

/// A view has to fit the panel it is of: a monochrome panel's own columns and rows, not the colour controllers' RAM.
#[test]
fn a_view_past_a_monochrome_panel_is_refused() {
    let panel = panel_by_name("display-mono-84x48").unwrap();
    let past = [
        LcdView { rows: 49, ..MONO_84X48 },
        LcdView {
            org_col: 1,
            ..MONO_84X48
        },
    ];
    assert_eq!(
        past.map(|v| Lcd::new(panel, &v).unwrap_err()),
        [ResultCode::ErrInval; 2]
    );
    assert!(Lcd::new(panel, &MONO_84X48).is_ok());
}

#[test]
fn test_lcd_window() {
    // --- the four layers, and the arithmetic that closes them ---
    assert_eq!(RAM_W, 132);
    assert_eq!(RAM_H, 132);
    assert_eq!(FB_W, 128);
    assert_eq!(FB_H, 128);
    assert_eq!(ORG_ROW, 2);
    assert_eq!(ORG_COL, 2);
    assert_eq!(WIN_LAST, 0x81);
    assert_eq!(ORG_ROW + FB_H, GLASS_H);
    const { assert!(GLASS_H <= RAM_H) };
    assert_eq!(RAM_CELLS, 132 * 132);
    assert_eq!(GLASS_W, 130);

    // `Lcd::new` checks that arithmetic: a 130 x 130 view at +2 fits (2 + 130 == 132), anything larger is refused
    let p = panel_by_name("lds172").unwrap();
    let glass_at_org = LcdView {
        org_row: ORG_ROW,
        org_col: ORG_COL,
        rows: GLASS_H,
        cols: GLASS_W,
    };
    let too_tall = LcdView {
        rows: RAM_H,
        cols: FB_W,
        ..glass_at_org
    };
    let too_wide = LcdView {
        rows: FB_H,
        cols: RAM_W,
        ..glass_at_org
    };
    assert_eq!(ORG_ROW + GLASS_H, RAM_H);
    assert!(Lcd::new(p, &glass_at_org).is_ok());
    assert_eq!(Lcd::new(p, &too_tall).unwrap_err(), ResultCode::ErrInval);
    assert_eq!(Lcd::new(p, &too_wide).unwrap_err(), ResultCode::ErrInval);
    assert!(Lcd::new(p, &LcdView::CENTRED).is_ok());

    let mut g = Rig::new("lds172");

    // --- the power-on clear is 132 x 132: 0x2208 three-byte groups [C] ---
    g.fw_set_area(0, 0x83, 0, 0x83);
    let fill = rgb444(1, 2, 3);
    for _ in 0..0x2208 {
        g.send_pair(fill, fill);
    }
    assert_eq!(g.lcd.n_pixels, 17424);
    assert_eq!(g.lcd.n_pixels, 132 * 132);
    assert_eq!(g.lcd.n_pixels_dropped, 0);
    let not_filled = (0..RAM_H)
        .flat_map(|p| (0..RAM_W).map(move |c| (p, c)))
        .filter(|&(p, c)| g.lcd.ram_cell(p, c) != fill)
        .count();
    assert_eq!(not_filled, 0);

    // --- VSCRDEF 00 84 00: the second witness to 132 ---
    g.cmd(op::VSCRDEF);
    g.dat(0x00);
    g.dat(0x84);
    g.dat(0x00);
    assert_eq!(g.lcd.vscr_vsa, 0x84);
    assert_eq!(u16::from(g.lcd.vscr_vsa), RAM_H);

    // --- PASET and CASET are distinct, and the column axis is the fast one: a 3 x 4 window ---
    g.bind("lds172");
    g.cmd(op::PASET);
    g.dat(4);
    g.dat(6);
    g.cmd(op::CASET);
    g.dat(10);
    g.dat(13);
    g.cmd(op::RAMWR);
    assert_eq!((g.lcd.page_start, g.lcd.page_end), (4, 6));
    assert_eq!((g.lcd.col_start, g.lcd.col_end), (10, 13));
    for k in 0..3u16 {
        g.send_pair(rgb444(0, 0, 2 * k + 1), rgb444(0, 0, 2 * k + 2));
    }
    assert_eq!(g.lcd.ram_cell(4, 10), rgb444(0, 0, 1));
    assert_eq!(g.lcd.ram_cell(4, 11), rgb444(0, 0, 2));
    assert_eq!(g.lcd.ram_cell(4, 12), rgb444(0, 0, 3));
    assert_eq!(g.lcd.ram_cell(4, 13), rgb444(0, 0, 4));
    assert_eq!(g.lcd.ram_cell(5, 10), rgb444(0, 0, 5));
    assert_eq!(g.lcd.ram_cell(5, 11), rgb444(0, 0, 6));
    assert_eq!(g.lcd.ram_cell(5, 12), 0);
    assert_eq!(g.lcd.ram_cell(6, 10), 0);
    assert_eq!(g.lcd.ram_cell(4, 14), 0);
    assert_eq!(g.lcd.ram_cell(3, 10), 0);
    assert_eq!(g.lcd.n_pixels, 6);

    // --- the painted window: 128 x 128 at +2/+2, cells 2..129 ---
    g.bind("lds172");
    g.cmd(op::COLMOD);
    g.dat(COLMOD_12BPP);
    assert_eq!(g.lcd.colmod, COLMOD_12BPP);
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    let gen_before = g.lcd.fb_generation;
    g.fw_set_area(ORG_ROW as u8, WIN_LAST as u8, ORG_COL as u8, WIN_LAST as u8);
    assert_eq!((g.lcd.page_start, g.lcd.page_end), (2, 129));
    assert_eq!((g.lcd.col_start, g.lcd.col_end), (2, 129));
    for row in 0..FB_H {
        for col in (0..FB_W).step_by(2) {
            g.send_pair(expected_px(row, col), expected_px(row, col + 1));
        }
    }
    assert_eq!(g.lcd.n_pixels, 128 * 128);
    assert_eq!(g.lcd.n_pixels_dropped, 0);
    assert!(g.lcd.fb_generation > gen_before);
    let wrong = (0..FB_H)
        .flat_map(|r| (0..FB_W).map(move |c| (r, c)))
        .filter(|&(r, c)| g.lcd.view_pixel(r, c) != expected_px(r, c))
        .count();
    assert_eq!(wrong, 0);
    assert_eq!(g.lcd.ram_cell(2, 2), expected_px(0, 0));
    assert_eq!(g.lcd.ram_cell(2, 129), expected_px(0, 127));
    assert_eq!(g.lcd.ram_cell(129, 2), expected_px(127, 0));
    assert_eq!(g.lcd.ram_cell(129, 129), expected_px(127, 127));
    assert!(g.lcd.ram_cell(129, 2) != expected_px(0, 127), "a transposed paint");

    // the two-cell border is never touched: 132*132 - 128*128 = 1040 cells
    let border_dirty = |l: &Lcd| {
        (0..RAM_H)
            .flat_map(|p| (0..RAM_W).map(move |c| (p, c)))
            .filter(|&(p, c)| (!(2..=129).contains(&p) || !(2..=129).contains(&c)) && l.ram_cell(p, c) != 0)
            .count()
    };
    assert_eq!(border_dirty(&g.lcd), 0);
    assert_eq!(132 * 132 - 128 * 128, 1040);
    assert_eq!(17424 - 16384, 1040);

    // --- the exported surface is 128 x 128 ---
    let mut view = vec![0u16; usize::from(FB_W) * usize::from(FB_H)];
    assert_eq!(g.lcd.copy_view(&mut view), Ok(()));
    assert_eq!(view[0], expected_px(0, 0));
    assert_eq!(view[127 * 128 + 127], expected_px(127, 127));
    assert_eq!(
        g.lcd.copy_view(&mut view[..128 * 128 - 1]),
        Err(ResultCode::ErrInval),
        "a short buffer is refused, not half-filled"
    );

    // --- an overrun never paints outside the window ---
    let dropped_before = g.lcd.n_pixels_dropped;
    g.send_pair(rgb444(15, 15, 15), rgb444(15, 15, 15));
    assert_eq!(border_dirty(&g.lcd), 0);
    assert_eq!(g.lcd.n_pixels_dropped, dropped_before);

    // --- a degenerate window paints nothing, loudly ---
    g.bind("lds172");
    g.cmd(op::PASET);
    g.dat(100);
    g.dat(10); // start > end
    g.cmd(op::CASET);
    g.dat(2);
    g.dat(129);
    g.cmd(op::RAMWR);
    g.send_pair(rgb444(7, 7, 7), rgb444(7, 7, 7));
    assert_eq!(g.lcd.n_pixels, 0);
    assert_eq!(g.lcd.n_pixels_dropped, 2);

    // --- 16 bpp is what COLMOD says: AMAZON's driver sets it ---
    g.bind("amazon");
    g.cmd(op::COLMOD);
    g.dat(COLMOD_16BPP);
    g.fw_set_area(2, 3, 2, 3);
    g.dat(0x12);
    g.dat(0x34);
    g.dat(0x56);
    g.dat(0x78);
    assert_eq!(g.lcd.n_pixels, 2);
    assert_eq!(g.lcd.ram_cell(2, 2), 0x1234);
    assert_eq!(g.lcd.ram_cell(2, 3), 0x5678);

    // --- reset behaviour ---
    g.bind("lds172");
    g.fw_set_area(2, 3, 2, 3);
    g.send_pair(rgb444(9, 9, 9), rgb444(9, 9, 9));
    assert!(g.lcd.ram_cell(2, 2) != 0);
    g.lcd.reset(ResetKind::Purx);
    assert!(
        g.lcd.ram_cell(2, 2) != 0,
        "PURX resets the UPP and the UEM, not the panel"
    );
    g.lcd.reset_pin(false);
    assert!(g.lcd.ram_cell(2, 2) != 0, "still held low");
    g.lcd.reset_pin(true);
    assert_eq!(g.lcd.ram_cell(2, 2), 0, "the rising edge resets");

    // --- the state a boot sets, BSTRON to DISPON [C] ---
    g.bind("lds172");
    g.cmd(op::BSTRON);
    g.cmd(op::SLPOUT);
    g.cmd(op::NORON);
    g.cmd(op::COLMOD);
    g.dat(COLMOD_12BPP);
    g.cmd(op::SETCON);
    g.dat(0x3F);
    g.cmd(op::DISPON);
    assert!(g.lcd.booster_on);
    assert!(g.lcd.sleep_out);
    assert!(!g.lcd.partial_mode);
    assert!(g.lcd.display_on);
    assert_eq!(g.lcd.colmod, COLMOD_12BPP);
    assert_eq!(g.lcd.contrast, 0x3F);
    g.cmd(op::SETCON);
    g.dat(0xFF);
    assert_eq!(g.lcd.contrast, 0x7F, "a 7-bit field");
    g.cmd(op::BSTROFF);
    assert!(!g.lcd.booster_on);

    // --- peek never pops ---
    g.bind("lds172");
    g.cmd(op::RDDID1);
    let pk1 = g.lcd.peek();
    let pk2 = g.lcd.peek();
    assert!(pk1.0 && pk2.0);
    assert_eq!(pk1.1, pk2.1);
    assert_eq!(g.lcd.n_starved_reads, 0);

    // --- the target seam: write, read, the panel's name ---
    assert_eq!(g.lcd.panel().name, "lds172");
    g.lcd.write(false, op::DISPON);
    assert!(g.lcd.display_on);
    g.lcd.write(false, op::DISPOFF);
    assert!(!g.lcd.display_on);
    g.lcd.write(false, op::RDDID1);
    assert!(g.lcd.read(&g.fx).0);
    let (ok, tb) = g.lcd.read(&g.fx);
    assert!(ok);
    assert_eq!(tb, 0x45, "the same handshake, through the seam");
}

/// The glass's view (`LcdView::GLASS`): cells 1..130 on both axes, the frame window's 128 x 128 and the one-cell edge
/// round it, which the frame never paints. With the 12-bit panels' power-on clear (every cell white) and a black frame,
/// the glass shows a white ring round the frame; the frame window shows the frame alone.
#[test]
fn the_glass_view_shows_the_edge_round_the_frame() {
    assert_eq!(
        LcdView::GLASS,
        LcdView {
            org_row: ORG_ROW - 1,
            org_col: ORG_COL - 1,
            rows: GLASS_H,
            cols: GLASS_W,
        }
    );
    // one cell of RAM is left outside the glass on each side: 1 + 130 + 1 = 132
    assert_eq!(LcdView::GLASS.org_row + LcdView::GLASS.rows + 1, RAM_H);
    assert_eq!(LcdView::GLASS.org_col + LcdView::GLASS.cols + 1, RAM_W);

    let white = rgb444(15, 15, 15);
    let mut g = Rig::new("lds172");
    g.lcd = Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::GLASS).unwrap();
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    // the power-on clear: 0x2208 three-byte groups over the whole RAM [C]
    g.fw_set_area(0, 0x83, 0, 0x83);
    for _ in 0..0x2208 {
        g.send_pair(white, white);
    }
    g.paint_all(0);
    let edge = |r: u16, c: u16| r == 0 || c == 0 || r == GLASS_H - 1 || c == GLASS_W - 1;
    let wrong = (0..GLASS_H)
        .flat_map(|r| (0..GLASS_W).map(move |c| (r, c)))
        .filter(|&(r, c)| g.lcd.glass_pixel(r, c) != if edge(r, c) { white } else { 0 })
        .count();
    assert_eq!(wrong, 0, "a white ring round a black frame");
    // visible (0, 0) is cell (1, 1); visible (1, 1) the frame's first cell, (2, 2)
    assert_eq!(g.lcd.view_pixel(0, 0), g.lcd.ram_cell(1, 1));
    assert_eq!(g.lcd.view_pixel(1, 1), g.lcd.ram_cell(ORG_ROW, ORG_COL));
    assert_eq!(g.lcd.view_pixel(GLASS_H - 1, GLASS_W - 1), g.lcd.ram_cell(130, 130));

    // the surface a host takes is the glass's 130 x 130; a frame-sized buffer is refused
    let mut surface = vec![0u16; usize::from(GLASS_W) * usize::from(GLASS_H)];
    assert_eq!(g.lcd.copy_view(&mut surface), Ok(()));
    assert_eq!((surface[0], surface[usize::from(GLASS_W) + 1]), (white, 0));
    assert_eq!(
        g.lcd.copy_view(&mut surface[..usize::from(FB_W) * usize::from(FB_H)]),
        Err(ResultCode::ErrInval)
    );

    // the frame window over the same writes shows the frame alone
    let mut framed = Rig::new("lds172");
    framed.cmd(op::SLPOUT);
    framed.cmd(op::DISPON);
    framed.fw_set_area(0, 0x83, 0, 0x83);
    for _ in 0..0x2208 {
        framed.send_pair(white, white);
    }
    framed.paint_all(0);
    assert!(framed.lcd.ram() == g.lcd.ram(), "the same RAM");
    assert!((0..FB_H).all(|r| (0..FB_W).all(|c| framed.lcd.glass_pixel(r, c) == 0)));
}

/// Where the firmware's frame lies in a view (`LcdView::frame_rect`, `Lcd::frame_rect`): at (1, 1) on the glass, the
/// whole view on the frame window, a monochrome panel's whole view, and the whole view where a view does not hold the
/// frame whole.
#[test]
fn the_frame_lies_at_one_one_on_the_glass() {
    let frame = &panel_by_name("lds172").unwrap().frame;
    assert_eq!(*frame, LcdView::CENTRED);
    assert_eq!(LcdView::GLASS.frame_rect(frame), [1, 1, FB_W, FB_H]);
    assert_eq!(LcdView::CENTRED.frame_rect(frame), [0, 0, FB_W, FB_H]);
    let inside = LcdView {
        org_row: 3,
        org_col: 3,
        rows: 100,
        cols: 100,
    };
    assert_eq!(inside.frame_rect(frame), [0, 0, 100, 100]);
    let glass = Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::GLASS).unwrap();
    assert_eq!(glass.frame_rect(), [1, 1, FB_W, FB_H]);
    let mono = Lcd::new(panel_by_name("display-mono-84x48").unwrap(), &MONO_84X48).unwrap();
    assert_eq!(mono.frame_rect(), [0, 0, 84, 48]);
}

/// The 9500's cover display, an Amazon module: its driver's start and the first two pixels of a picture in 4,096 colours,
/// which the driver puts at the controller's row 1 and column 1, the glass's first cell \[C:fw: 05.22's
/// `Cuilcdpdd.pdd`, `0x50B336B4`, `0x50B32FF8`\]. The software reset in it gives the registers their first values and
/// keeps the RAM.
#[test]
fn a_software_reset_keeps_the_picture() {
    let mut g = Rig::new("amazon");
    g.lcd = Lcd::new(panel_by_name("amazon").unwrap(), &LcdView::GLASS).unwrap();
    let start = |g: &mut Rig| {
        for op in [op::NOP, op::SWRESET, op::NOP, op::SLPOUT, op::NORON, op::INVOFF] {
            g.cmd(op);
        }
        for (op, v) in [(op::MADCTL, 0), (op::GAMSET, 4), (op::COLMOD, COLMOD_12BPP)] {
            g.cmd(op);
            g.dat(v);
        }
        g.cmd(op::RGBSET);
        for _ in 0..48 {
            g.dat(0);
        }
        g.cmd(op::DISPON);
    };
    let glass = |g: &Rig| [0, 1, 2].map(|c| g.lcd.glass_pixel(0, c));
    start(&mut g);
    for (op, bytes) in [
        (op::PASET, &[1, 1][..]),
        (op::CASET, &[1, 2]),
        (op::RAMWR, &[0xF0, 0x0A, 0xBC]),
    ] {
        g.cmd(op);
        for &b in bytes {
            g.dat(b);
        }
    }
    g.cmd(op::NOP);
    assert_eq!(glass(&g), [0xF00, 0xABC, 0]);
    let painted = g.lcd.fb_generation;
    g.cmd(op::SWRESET);
    assert_eq!((g.lcd.sleep_out, g.lcd.display_on, g.lcd.col_end), (false, false, 131));
    assert_eq!((glass(&g), g.lcd.ram_cell(1, 1)), ([PIXEL_OFF; 3], 0xF00));
    assert_ne!(g.lcd.fb_generation, painted);
    start(&mut g);
    assert_eq!(glass(&g), [0xF00, 0xABC, 0]);
    assert_eq!((g.lcd.n_unknown_cmds, g.lcd.n_param_overrun), (0, 0));
}

/// The chip's cells have 16 bits at any COLMOD, so a picture stays what it is where the format of the next one changes,
/// and where a software reset takes the format back: the 9500's cover goes from 12 to 16 bits with a picture on it.
#[test]
fn a_picture_stays_as_it_is_where_the_pixel_format_changes() {
    let mut g = Rig::new("amazon");
    for op in [op::BSTRON, op::SLPOUT, op::NORON, op::DISPON] {
        g.cmd(op);
    }
    let format = |g: &mut Rig, v: u8| {
        g.cmd(op::COLMOD);
        g.dat(v);
    };
    let shown = |g: &Rig| {
        let mut rgb = vec![0u8; usize::from(GLASS_W) * usize::from(GLASS_H) * 3];
        g.lcd.render_rgb888(&mut rgb).unwrap();
        rgb
    };
    // one of each: white, the three colours, a grey and two mixed ones
    format(&mut g, COLMOD_12BPP);
    g.fw_set_area(2, 2, 2, 9);
    for (a, b) in [(0xFFF, 0xF00), (0x0F0, 0x00F), (0x888, 0x3A7), (0xC41, 0x000)] {
        g.send_pair(a, b);
    }
    let before = shown(&g);
    format(&mut g, COLMOD_16BPP);
    assert_eq!(g.lcd.ram_cell(2, 2), 0xFFFF);
    assert_eq!(g.lcd.ram_cell(2, 3), 0xF800);
    let near = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 4);
    assert!(near(&before, &shown(&g)), "the picture changed with the format");
    // back, and nothing is lost
    format(&mut g, COLMOD_12BPP);
    assert_eq!(shown(&g), before);
    format(&mut g, COLMOD_16BPP);
    g.cmd(op::SWRESET);
    for op in [op::BSTRON, op::SLPOUT, op::NORON, op::DISPON] {
        g.cmd(op);
    }
    assert_eq!(g.lcd.colmod, COLMOD_12BPP);
    assert_eq!(shown(&g), before);
}

/// The 98 × 70 module of the 96 × 68 phones: its ids, the start-up's 8-bit clearing of every cell and the 16-bit frame
/// over all of them, as RH-64's 07.02 sends them.
#[test]
fn the_98_x_70_module_clears_at_8_bits_and_paints_at_16() {
    const COLS: u16 = 98;
    const ROWS: u16 = 70;
    let panel = panel_by_name("st7628").unwrap();
    let glass = LcdView {
        org_row: 0,
        org_col: 0,
        rows: ROWS,
        cols: COLS,
    };
    let mut g = Rig::new("st7628");
    g.lcd = Lcd::new(panel, &glass).unwrap();
    // the probe reads each id twice and takes the second answer
    g.cmd(op::SLPOUT);
    for (id, want) in [(op::RDDID1, 0x45), (op::RDDID3, 0x0E)] {
        g.cmd(id);
        g.rd();
        assert_eq!(g.rd(), want);
    }
    g.cmd(op::RDDID2);
    g.rd();
    assert!(g.rd() >= 0xD6, "the range the firmware calls ST7628");

    // the colour set: 48 operands, absorbed
    g.cmd(op::RGBSET);
    for _ in 0..48 {
        g.dat(0x1F);
    }
    assert_eq!((g.lcd.n_unknown_cmds, g.lcd.n_param_overrun), (0, 0));
    // the levels it names: 0, 4, 9 .. 31 and 0, 9, 18 .. 63 and 0, 10, 21, 31
    g.cmd(op::COLMOD);
    g.dat(COLMOD_8BPP);
    g.fw_set_area(0, 0, 0, 2);
    for b in [0xE0u8, 0x29, 0x7E] {
        g.dat(b);
    }
    let cells = [0, 1, 2].map(|c| g.lcd.ram_cell(0, c));
    assert_eq!(cells, [0xF800, 4 << 11 | 18 << 5 | 10, 13 << 11 | 63 << 5 | 21]);

    // the clearing, one byte a cell, then the frame at 16 bits
    g.fw_set_area(0, 0x45, 0, 0x61);
    for _ in 0..6_860 {
        g.dat(0xFF);
    }
    g.cmd(op::COLMOD);
    g.dat(COLMOD_16BPP);
    g.fw_set_area(0, 69, 0, 97);
    for _ in 0..98 * 70 {
        g.dat(0x07);
        g.dat(0xE0);
    }
    g.cmd(op::DISPON);
    assert_eq!(g.lcd.n_pixels_dropped, 0);
    let [x, y, w, h] = g.lcd.frame_rect();
    assert_eq!([x, y, w, h], [0, 0, 98, 70]);
    let wrong = (0..ROWS)
        .flat_map(|r| (0..COLS).map(move |c| (r, c)))
        .filter(|&(r, c)| {
            let inside = (y..y + h).contains(&r) && (x..x + w).contains(&c);
            g.lcd.glass_pixel(r, c) != if inside { 0x07E0 } else { 0xFFFF }
        })
        .count();
    assert_eq!(wrong, 0, "the frame over every cell");
}

#[test]
fn test_lcd_glass() {
    let white = rgb444(15, 15, 15);
    let blue = rgb444(0, 0, 15);
    let red = rgb444(15, 0, 0);
    let mut g = Rig::new("lds172");

    // --- a panel out of reset drives nothing until SLPOUT and DISPON ---
    g.paint_all(white);
    assert_eq!(g.lcd.view_pixel(0, 0), white);
    assert!(g.glass_row_is(0, PIXEL_OFF));
    assert_eq!(g.driven_rows().0, 0);
    g.cmd(op::SLPOUT);
    assert_eq!(g.driven_rows().0, 0, "display off");
    let was_gen = g.lcd.fb_generation;
    g.cmd(op::DISPON);
    assert!(
        g.lcd.fb_generation > was_gen,
        "the window redraws on DISPON with no pixel written"
    );
    assert_eq!(g.driven_rows().0, 128);
    assert!(g.glass_row_is(0, white) && g.glass_row_is(127, white));

    // --- the power saver, as 06.34 drives it ---
    let was_gen = g.lcd.fb_generation;
    g.cmd(op::PTLAR);
    g.dat(0x04);
    g.dat(0x24);
    assert_eq!(g.lcd.fb_generation, was_gen, "not partial yet: no change");
    g.cmd(op::PTLON);
    assert!(g.lcd.fb_generation > was_gen);
    assert_eq!(g.driven_rows(), (32, 6, 37));
    g.paint_band(0x08, blue);
    assert!(g.glass_row_is(6, blue) && g.glass_row_is(37, blue));
    assert!(g.glass_row_is(5, PIXEL_OFF));
    assert!(g.glass_row_is(38, PIXEL_OFF));
    assert!(g.glass_row_is(0, PIXEL_OFF), "the idle screen, gone");
    assert_eq!(g.lcd.view_pixel(0, 0), white, "only the glass changed");
    assert_eq!(g.lcd.view_pixel(38, 0), white);

    // a minute later the band moves: PTLAR alone, still partial (06.34 0x010F0E28)
    let was_gen = g.lcd.fb_generation;
    g.cmd(op::PTLAR);
    g.dat(0x20);
    g.dat(0x40);
    assert!(g.lcd.fb_generation > was_gen);
    g.paint_band(0x24, red);
    assert_eq!(g.driven_rows(), (32, 34, 65));
    assert!(g.glass_row_is(34, red) && g.glass_row_is(65, red));
    assert!(g.glass_row_is(6, PIXEL_OFF));
    assert_eq!(g.lcd.view_pixel(6, 0), blue, "still in RAM");

    // the lowest band: RAM rows 100..131, of which the view holds 100..129
    g.cmd(op::PTLAR);
    g.dat(0x60);
    g.dat(0x80);
    assert_eq!(g.driven_rows(), (30, 98, 127));

    // leaving it: NORON drives every row again
    let was_gen = g.lcd.fb_generation;
    g.cmd(op::NORON);
    assert!(g.lcd.fb_generation > was_gen);
    assert_eq!(g.driven_rows().0, 128);
    assert!(g.glass_row_is(6, blue) && g.glass_row_is(34, red) && g.glass_row_is(0, white));

    // --- the offset is the panel's: X4 one row, PCF8833's reading none ---
    g.bind("x4");
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.cmd(op::PTLAR);
    g.dat(0x04);
    g.dat(0x24);
    g.cmd(op::PTLON);
    assert_eq!(g.driven_rows(), (32, 3, 34));
    g.bind("amazon"); // offset 0, end inclusive
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.cmd(op::PTLAR);
    g.dat(0x04);
    g.dat(0x23);
    g.cmd(op::PTLON);
    assert_eq!(g.driven_rows(), (32, 2, 33));

    // --- idle mode: the MSB of each channel ---
    g.bind("x4");
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.paint_all(rgb444(9, 7, 8));
    assert_eq!(g.lcd.glass_pixel(0, 0), rgb444(9, 7, 8));
    let was_gen = g.lcd.fb_generation;
    g.cmd(op::IDMON);
    assert!(g.lcd.fb_generation > was_gen);
    assert_eq!(g.lcd.glass_pixel(0, 0), rgb444(15, 0, 15));
    assert_eq!(g.lcd.view_pixel(0, 0), rgb444(9, 7, 8));
    g.cmd(op::IDMOFF);
    assert_eq!(g.lcd.glass_pixel(0, 0), rgb444(9, 7, 8));
    assert_eq!(g.lcd.n_unknown_cmds, 0, "0x38/0x39 are decoded");
    g.bind("amazon"); // RGB565: 5/6/5 MSBs
    g.cmd(op::COLMOD);
    g.dat(COLMOD_16BPP);
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.fw_set_area(2, 2, 2, 3);
    g.dat(0x84);
    g.dat(0x10); // each channel's MSB alone
    g.dat(0x7B);
    g.dat(0xEF); // everything but the MSBs
    g.cmd(op::IDMON);
    assert_eq!(g.lcd.glass_pixel(0, 0), 0xFFFF);
    assert_eq!(g.lcd.glass_pixel(0, 1), 0x0000);

    // --- display off, sleep and the reset line all darken the glass ---
    g.bind("lds172");
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.paint_all(white);
    assert!(g.glass_row_is(64, white));
    g.cmd(op::DISPOFF);
    assert!(g.glass_row_is(64, PIXEL_OFF));
    g.cmd(op::DISPON);
    g.cmd(op::SLPIN);
    assert!(g.glass_row_is(64, PIXEL_OFF));
    g.cmd(op::SLPOUT);
    assert!(g.glass_row_is(64, white));
    let was_gen = g.lcd.fb_generation;
    g.lcd.reset_pin(false); // held in reset
    assert!(g.lcd.fb_generation > was_gen);
    assert!(g.glass_row_is(64, PIXEL_OFF));
    g.lcd.reset_pin(true); // released: reset state
    assert!(g.glass_row_is(64, PIXEL_OFF));
    assert!(!g.lcd.partial_mode && !g.lcd.idle_mode);
    assert_eq!(g.lcd.ptl_start, 0, "PCF8833 table 9");
    assert_eq!(g.lcd.ptl_end, 0x1F);

    // --- the exported surface is the glass ---
    g.bind("lds172");
    g.paint_all(white);
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.cmd(op::PTLAR);
    g.dat(0x04);
    g.dat(0x24);
    g.cmd(op::PTLON);
    let mut surf = vec![0u16; usize::from(FB_W) * usize::from(FB_H)];
    assert_eq!(g.lcd.copy_view(&mut surf), Ok(()));
    assert_eq!(surf[0], PIXEL_OFF);
    assert_eq!(surf[6 * 128 + 5], white);
    assert_eq!(surf[38 * 128 + 5], PIXEL_OFF);
}

/// The RGB888 arithmetic the scenario hashes and the screenshots take: RGB444 × 17, RGB565 × 255/31 and 255/63
/// truncating, INVON not applied, undriven rows black.
#[test]
fn rgb888_is_the_runners() {
    let mut g = Rig::new("lds172");
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.cmd(op::INVON);
    g.paint_all(rgb444(0xF, 0x8, 0x1));
    let mut rgb = vec![0u8; 128 * 128 * 3];
    g.lcd.render_rgb888(&mut rgb).unwrap();
    assert_eq!(&rgb[..3], &[0xFF, 0x88, 0x11], "RGB444 x 17, INVON not applied");
    assert!(g.lcd.render_rgb888(&mut rgb[..10]).is_err());
    g.cmd(op::DISPOFF);
    g.lcd.render_rgb888(&mut rgb).unwrap();
    assert!(rgb.iter().all(|&b| b == 0), "an undriven glass is black");

    g.bind("amazon");
    g.cmd(op::COLMOD);
    g.dat(COLMOD_16BPP);
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.fw_set_area(2, 2, 2, 3);
    g.dat(0x84);
    g.dat(0x10); // R 0b10000, G 0b100000, B 0b10000
    g.dat(0xFF);
    g.dat(0xFF);
    g.lcd.render_rgb888(&mut rgb).unwrap();
    let scale = |v: u32, max: u32| (v * 255 / max) as u8;
    assert_eq!(&rgb[..6], &[scale(16, 31), scale(32, 63), scale(16, 31), 255, 255, 255]);
    // the screen hash is the FNV-1a-64 of exactly these bytes
    assert_eq!(g.lcd.screen_hash(), ngfxe_digest::fnv::fnv1a64_of(&rgb));
}

/// A snapshot keeps the window it was saved with, and a load does not hold it to the board's: the RAM is whole, so a
/// snapshot saved on the frame window (an earlier version's colour phones) restores on the glass's view, showing the
/// glass at once, and a snapshot of the glass restores on the frame window. A saved window that does not fit the RAM
/// is refused, naming it.
#[test]
fn a_snapshot_restores_on_another_view() {
    let white = rgb444(15, 15, 15);
    let mut g = Rig::new("lds172");
    g.cmd(op::SLPOUT);
    g.cmd(op::DISPON);
    g.fw_set_area(0, 0x83, 0, 0x83);
    for _ in 0..0x2208 {
        g.send_pair(white, white);
    }
    g.fw_set_area(ORG_ROW as u8, WIN_LAST as u8, ORG_COL as u8, WIN_LAST as u8);
    for row in 0..FB_H {
        for col in (0..FB_W).step_by(2) {
            g.send_pair(expected_px(row, col), expected_px(row, col + 1));
        }
    }
    let window = |b: &[u8]| -> Vec<u64> {
        b[..32]
            .chunks(8)
            .map(|c| u64::from_le_bytes(c.try_into().unwrap()))
            .collect()
    };
    let framed = save("lcd", &mut g.lcd).unwrap();
    assert_eq!(window(&framed), [2, 2, 128, 128], "the saving board's window");

    // on the glass: the board's view kept, every cell restored, the edge shown round the frame
    let mut glass = Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::GLASS).unwrap();
    load("lcd", &mut glass, &framed).unwrap();
    assert_eq!(*glass.view(), LcdView::GLASS);
    assert!(glass.ram() == g.lcd.ram());
    assert_eq!(glass.glass_pixel(0, 0), white);
    assert_eq!(glass.glass_pixel(1, 1), expected_px(0, 0));
    assert_eq!(glass.glass_pixel(GLASS_H - 2, GLASS_W - 2), expected_px(127, 127));
    assert_eq!(glass.glass_pixel(GLASS_H - 1, GLASS_W - 1), white);

    // and back: the glass's snapshot names its window and restores on the frame window
    let whole = save("lcd", &mut glass).unwrap();
    assert_eq!(window(&whole), [1, 1, 130, 130]);
    assert_eq!(whole[32..], framed[32..], "the same state");
    let mut back = Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::CENTRED).unwrap();
    load("lcd", &mut back, &whole).unwrap();
    assert_eq!(*back.view(), LcdView::CENTRED);
    assert!(back.ram() == g.lcd.ram());

    // a window past the RAM, or an empty one, is refused
    for (at, value) in [(16, 131u64), (24, 0), (0, u64::MAX)] {
        let mut bad = framed.clone();
        bad[at..at + 8].copy_from_slice(&value.to_le_bytes());
        let mut twin = Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::GLASS).unwrap();
        let err = load("lcd", &mut twin, &bad).unwrap_err();
        assert_eq!(err.code, ResultCode::ErrFormat, "{}", err.why);
        assert!(
            err.why.contains("does not fit the controller's 132 x 132 cells"),
            "{}",
            err.why
        );
    }
}

/// A loaded pixel-buffer fill that would index past its buffer, a state the model never produces, is refused.
#[test]
fn a_section_that_would_index_past_a_buffer_is_refused() {
    let mut g = Rig::new("lds172");
    let mut bytes = save("lcd", &mut g.lcd).unwrap();
    // pix_n sits after the four facts, the RAM, fb_generation, cur_op, have_cmd, param_ix, the window, the cursor
    // and pix_buf
    let at = 4 * 8 + RAM_CELLS * 2 + 8 + 1 + 1 + 2 + 4 + 4 + 3;
    assert_eq!(bytes[at], 0);
    bytes[at] = 3;
    let mut twin = Lcd::new(panel_by_name("lds172").unwrap(), &LcdView::CENTRED).unwrap();
    let err = load("lcd", &mut twin, &bytes).unwrap_err();
    assert_eq!(err.code, ResultCode::ErrFormat);
    assert!(err.why.contains("pix_n 3"), "{}", err.why);
}
