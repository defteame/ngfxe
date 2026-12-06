// SPDX-License-Identifier: MPL-2.0

//! TC's device tests, against Nokia's register tool's rows ("Tiku v1.1") and the 6230's 05.50.

use ngfxe_device_bench::{Bench, assert_tool_rows};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_tiku::tc::{self, REGS, Tc};

/// TC as the register tool lists the "Tiku v1.1" device's: `(offset, name, access code)`.
const TOOL_ROWS: [(u32, &str, u32); 21] = [
    (0x000, "TC_ctrl", 3),
    (0x004, "SDRAM_cfg", 3),
    (0x008, "SDRAM_mode", 3),
    (0x00C, "dummy", 3),
    (0x010, "FLASH_config_0", 3),
    (0x014, "FLASH_config_1", 3),
    (0x018, "FLASH_config_2", 3),
    (0x01C, "FLASH_config_3", 3),
    (0x020, "Frame_start_addr", 3),
    (0x024, "Frame_end_addr", 3),
    (0x028, "Frame_read_ptr", 1),
    (0x02C, "SCR_stop", 3),
    (0x030, "SDRAM_start_addr", 3),
    (0x034, "FLASH_start_addr", 3),
    (0x038, "Transfer_size", 3),
    (0x03C, "SCR_start", 3),
    (0x040, "LCD_ctrl", 3),
    (0x044, "LCD_status", 3),
    (0x050, "LCD_Timing_0", 3),
    (0x054, "LCD_Timing_1", 3),
    (0x058, "LCD_Timing_2", 3),
];

const TC_CTRL: u32 = 0x00;
const SDRAM_CFG: u32 = 0x04;
const FLASH_CONFIG_0: u32 = 0x10;
const FLASH_CONFIG_1: u32 = 0x14;
const FRAME_READ_PTR: u32 = 0x28;

/// The table is the tool's: each row is a register of that name, reading and writing as its code says; the three
/// words the tool leaves unnamed hold none.
#[test]
fn the_table_is_the_tools() {
    assert_tool_rows(&REGS, &TOOL_ROWS);
    for off in [0x48, 0x4C, 0x5C] {
        assert!(REGS.slot(off).is_none(), "+0x{off:02X}");
    }
    assert_eq!((tc::BASE, tc::SIZE), (0x0800_0000, 0x60));
}

/// The 6230's read-modify-writes (05.50): `FLASH_config_0`/`1` bits 20–21 replaced, `SDRAM_cfg` with `0x140` or'd in,
/// and the clock switch's save, change and restore of `TC_ctrl` and `SDRAM_cfg`. Every access is answered and the
/// words read as the software leaves them; `Frame_read_ptr` is read-only.
#[test]
fn the_6230s_read_modify_writes() {
    let mut b = Bench::new("tc-rmw").strict();
    let mut d = Tc::new();
    for (off, bits) in [(FLASH_CONFIG_0, 0x0010_0000), (FLASH_CONFIG_1, 0x0020_0000)] {
        b.wr32(&mut d, off, 0x1234_5678);
        let v = b.rd32(&mut d, off);
        b.wr32(&mut d, off, (v & !0x0030_0000) | bits);
        assert_eq!(b.rd32(&mut d, off), (0x1234_5678 & !0x0030_0000) | bits);
    }
    let v = b.rd32(&mut d, SDRAM_CFG);
    b.wr32(&mut d, SDRAM_CFG, v | 0x140);
    // the clock switch
    b.wr32(&mut d, TC_CTRL, 0x3000_0101);
    let (ctrl, cfg) = (b.rd32(&mut d, TC_CTRL), b.rd32(&mut d, SDRAM_CFG));
    b.wr32(&mut d, TC_CTRL, ctrl & 0xCFFF_FEFE);
    b.wr32(&mut d, SDRAM_CFG, (cfg & !0xD00) | 0x240);
    assert_eq!((d.word(TC_CTRL), d.word(SDRAM_CFG)), (0, 0x240));
    b.wr32(&mut d, SDRAM_CFG, cfg);
    b.wr32(&mut d, TC_CTRL, ctrl);
    assert_eq!((d.word(TC_CTRL), d.word(SDRAM_CFG)), (0x3000_0101, 0x140));
    assert_eq!(b.refused(), (0, 0, 0, 0, 0));
    b.wr32(&mut d, FRAME_READ_PTR, 1);
    assert_eq!(b.refused(), (0, 0, 0, 0, 1), "Frame_read_ptr is read-only");
    assert!(b.said().is_empty());
}

/// The display port's start on every power-up (05.50 `0x0AE694`–`0x0AE69E`): `LCD_ctrl` ← `0x80`, `LCD_Timing_2` ←
/// `0x00900000`: both kept, nothing refused, nothing printed.
#[test]
fn the_display_ports_start_is_kept() {
    let mut b = Bench::new("tc-display-port").strict();
    let mut d = Tc::new();
    b.wr32(&mut d, tc::LCD_CTRL, 0x80);
    b.wr32(&mut d, tc::LCD_TIMING_2, 0x0090_0000);
    assert_eq!(
        (b.rd32(&mut d, tc::LCD_CTRL), b.rd32(&mut d, tc::LCD_TIMING_2)),
        (0x80, 0x0090_0000)
    );
    assert_eq!((d.n_refused, b.refused()), (0, (0, 0, 0, 0, 0)));
    assert!(b.said().is_empty());
}

/// A write that would start the copy engine (`SCR_start`) is refused: not kept, counted, reported once. A 0 there is
/// kept.
#[test]
fn the_copy_engine_refused_in_words() {
    let mut b = Bench::new("tc-refused").strict();
    let mut d = Tc::new();
    b.wr32(&mut d, tc::SCR_START, 0);
    b.wr32(&mut d, tc::SCR_START, 1);
    b.wr32(&mut d, tc::SCR_START, 0x8000_0001);
    assert_eq!((d.word(tc::SCR_START), d.n_refused), (0, 2));
    let lines = b.said();
    assert_eq!(
        lines,
        ["TC  the flash-to-SDRAM copy engine is not modelled: a write of 0x00000001 at +0x3C refused"]
    );
}

/// The section round-trips (`tc`: 24 words and a count); the reset clears the words.
#[test]
fn the_section_round_trips() {
    let mut b = Bench::new("tc-section").strict();
    let mut d = Tc::new();
    b.wr32(&mut d, FLASH_CONFIG_0, 0x0010_0000);
    b.wr32(&mut d, tc::LCD_CTRL, 1);
    let bytes = save(tc::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), 24 * 4 + 8);
    let mut back = Tc::new();
    load(tc::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    back.reset_state();
    assert_eq!(back.word(FLASH_CONFIG_0), 0);
}
