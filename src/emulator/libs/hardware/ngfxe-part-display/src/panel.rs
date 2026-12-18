// SPDX-License-Identifier: MPL-2.0

//! The panel behaviours: what a controller answers on the link, keyed by the name a board's part list gives it (a
//! `PanelPart`'s `model`). Which panel is fitted is a board fact, and which driver ids a firmware tries is a firmware
//! fact; neither belongs here.
//!
//! The firmware only compares the id bytes a panel sends, so only its accept set is measured: every byte below is in
//! the set the 04.08 image tests, and each inferred byte carries its constraint and its tag.
//!
//! Nokia's LCD-TYPE id in an entry's comment selects a driver and is never sent by the panel \[C\]. The model takes the
//! pixel format from the driver's COLMOD command, not from the panel.

use crate::geometry::{LcdView, RAM_H, RAM_W};

/// The command table a panel's controller answers ([`crate::cmds`]): one for the four DCS controllers and one for the
/// page-addressed monochrome controllers on the 9-bit serial link, another for the 8-bit parallel port's. An opcode of
/// one family is an unknown command to the other.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum CmdSet {
    /// The serial link's controllers: [`PANELS`].
    Serial,
    /// The parallel port's controllers: [`PARALLEL_PANELS`].
    Parallel,
    /// The DCT4 page-addressed monochrome controllers: on the UPP's 9-bit serial link too, but not speaking the DCS
    /// command family of the colour panels. Each with the picture RAM its panel uses.
    Mono(PageRam),
}

/// A page-addressed monochrome controller's picture RAM, as far as its panel uses it: one byte is eight dots of a
/// column, bit 0 the topmost.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PageRam {
    /// The columns, and so the bytes of a page: past the last one the address counter goes to the next page's first.
    pub cols: u16,
    /// The pages of eight rows, past the last one back to the first. The glass may end inside the last page.
    pub pages: u16,
}

impl PageRam {
    /// Its rows: eight a page.
    #[must_use]
    pub const fn rows(self) -> u16 {
        self.pages * 8
    }
}

/// How a page-addressed controller answers when it's asked for one bit: the bit in the byte's upper half, its inverse
/// in the lower. Bit 7 is undefined, and follows the bit here \[C:doc: PCF8814 data sheet, 2003, table 2\].
const fn read_bit(bit: bool) -> u8 {
    if bit { 0xF0 } else { 0x0F }
}

/// One panel's behaviour on the link.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PanelDesc {
    /// Its catalogue name, what a board's part list and `--lcd` use.
    pub name: &'static str,
    /// Whether the panel drives the read line at all.
    pub id_readable: bool,
    /// One dummy byte before the real one.
    pub dummy_read: bool,
    /// After a read command is answered, a further read before the next command returns the same byte again instead
    /// of starving \[D\].
    pub read_repeats: bool,
    /// Answered to RDDID1 0xDA.
    pub id1: u8,
    /// Answered to RDDID2 0xDB.
    pub id2: u8,
    /// Answered to RDDID3 0xDC.
    pub id3: u8,
    /// Answered to 0xDD, which only the page-addressed controllers have.
    pub id4: u8,
    /// Answered to 0xDF, which only they have: whether the voltage pump works.
    pub pump: u8,
    /// LDS172-class vendor read registers 0xD4/0xD5, probed by the resume path.
    pub vendor_read_d4d5: bool,
    /// Answered to 0xD4 when `vendor_read_d4d5`.
    pub reg_d4: u8,
    /// Answered to 0xD5 when `vendor_read_d4d5`.
    pub reg_d5: u8,
    /// Which RAM rows the partial area shows: PTLAR's `(start, end)` moved down by this many rows.
    pub ptl_row_offset: u8,
    /// The end operand is read as AA1E + 1 (the band is one row shorter at its end).
    pub ptl_end_exclusive: bool,
    /// The command table its controller answers.
    pub cmds: CmdSet,
    /// The controller cells the firmware's frame fills, which its glass shows with a little more round them
    /// ([`LcdView::frame_rect`]).
    pub frame: LcdView,
}

/// The serial link's panels, in the order `--lcd` lists them.
pub static PANELS: [PanelDesc; 7] = [
    // LDS172. Driver hw_lcd_color_lds172.c, LCD-TYPE id 0x16, 12 bpp (COLMOD 0x03) [C].
    PanelDesc {
        name: "lds172",
        id_readable: true,
        // No dummy byte, and a repeated read re-delivers: 04.08 reads twice after 0xDA and compares the second byte
        // with 0x45 (0x0134F16A / 0x0134DB04), 06.34 reads once and compares the first (0x010F10E2 / 0x011C36D0).
        // Only this satisfies both builds of the same panel [D].
        dummy_read: false,
        read_repeats: true,
        // The caller accepts only 0x45 and traces "LDS172 LCD recognized" [C].
        id1: 0x45,
        // ID2 picks MADCTL, (id2 <= 0xC0) ? 0x48 : 0x00, and the resume path rejects 0x00 and 0xFF [C]; this byte
        // [S] takes the 0x48 branch.
        id2: 0x40,
        // The resume path forces a full hardware reset when RDDID3 != 0x03 [D].
        id3: 0x03,
        id4: 0x00,
        pump: 0x00,
        // 0xD4 / 0xD5 are read here, with ID2's rejection rule: any byte outside {0x00, 0xFF} [S].
        vendor_read_d4d5: true,
        reg_d4: 0x01,
        reg_d5: 0x01,
        // The partial area four rows down, end exclusive: every LDS172 driver sends PTLAR(s, s + 0x20) and DMAs its
        // 32-row band to s + 4 .. s + 0x23 (04.08 0x0134E58A, 6610i 04.40 0x0134ED58, 06.34 0x010F0484) [C]; the offset
        // is the panel's [D].
        ptl_row_offset: 4,
        ptl_end_exclusive: true,
        cmds: CmdSet::Serial,
        frame: LcdView::CENTRED,
    },
    // Samsung X4. Driver hw_lcd_color_x4.c, LCD-TYPE id 0x1A, 12 bpp [C].
    PanelDesc {
        name: "x4",
        id_readable: true,
        // No dummy: x4_read_id (0x0135110E) issues 0xDA, 0xDB, 0xDC and reads one byte after each [C].
        dummy_read: false,
        read_repeats: false,
        // ID1 in {0xFE, 0x29}: the accept list at flash 0x016BD758 [C]; 0xFE also matches resume slot [0] in every
        // X4-bearing image [D].
        id1: 0xFE,
        // ID2 is latched but never compared: the resume matchers wildcard it [S].
        id2: 0x00,
        // ID3 = 0x03: the accept list at 0x016BD754; 05.15+ widen it to {0x03, 0x13} [C].
        id3: 0x03,
        id4: 0x00,
        pump: 0x00,
        // X4 writes 0xD4/0xD5 (resume slot [0] sends them with operands), so they must not answer a read [C].
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        // PTLAR(s, s + 0x20), the band DMA'd to s + 1 .. s + 0x20 (04.08 0x01350A9C, 06.34 0x010F1BB0) [C]: one row
        // down, end exclusive [D].
        ptl_row_offset: 1,
        ptl_end_exclusive: true,
        cmds: CmdSet::Serial,
        frame: LcdView::CENTRED,
    },
    // SED15G10ITO / Epson S1D15G-class, LCD-TYPE id 0x14 [C], 12 bpp [C]. It lacks the DCS 0xDA..0xDC reads and
    // answers nothing on this link, so hw_lcd_detect falls through to 0x14 [D]. Its Epson opcode set is not modelled;
    // only a failed probe reaches it.
    PanelDesc {
        name: "sed15g10ito",
        id_readable: false,
        dummy_read: false,
        read_repeats: false,
        id1: 0x00,
        id2: 0x00,
        id3: 0x00,
        id4: 0x00,
        pump: 0x00,
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        ptl_row_offset: 0,
        ptl_end_exclusive: false,
        cmds: CmdSet::Serial,
        frame: LcdView::CENTRED,
    },
    // AMAZON, hw_lcd_color_amazon.c, the 6020 only, 16 bpp (COLMOD 0x05) [C]. Its LCD-TYPE id 0x1B is a driver-type
    // id, not an ID3 value. Its probe accepts unconditionally and its resume matchers key on ID1 in {0x10, 0x45, 0x29};
    // 0x10 is chosen [S].
    PanelDesc {
        name: "amazon",
        id_readable: true,
        dummy_read: false,
        read_repeats: false,
        id1: 0x10,
        id2: 0x00,
        id3: 0x00,
        id4: 0x00,
        pump: 0x00,
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        ptl_row_offset: 0,
        ptl_end_exclusive: false,
        cmds: CmdSet::Serial,
        frame: LcdView::CENTRED,
    },
    // NAXOS, the 96 × 68 phones' module (spare part "LCD PM 98x70 RGB CSTN COG Naxos"): 98 × 70 cells, 16 bpp
    // (COLMOD 0x05) [C:fw], every one of them painted [C:run]. RH-64's 07.02 tries two makers' drivers by the id bytes: Seiko's S31 and S6B33BD (ID1
    // 0x29) and those of TPO (0x45) and SDI (0xFE), ID3 0x0E, and its own words name the chips; LDS184 under an ID2 of
    // 0xD6 and ST7628 from there [C:fw]. Which a phone has is not known: the ST7628 is chosen [S], a published chip.
    PanelDesc {
        name: "st7628",
        id_readable: true,
        // No dummy byte, and a repeated read answers again: the probe reads each id twice and takes the second
        // (0x01103394) [C:fw].
        dummy_read: false,
        read_repeats: true,
        id1: 0x45,
        // the first value of the range the probe calls ST7628 [S]; 0xF0 takes a scroll line and a contrast of its own
        id2: 0xD6,
        id3: 0x0E,
        id4: 0x00,
        pump: 0x00,
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        ptl_row_offset: 0,
        ptl_end_exclusive: false,
        cmds: CmdSet::Serial,
        frame: LcdView::NAXOS,
    },
    // Nokia's 84 × 48 page-addressed monochrome module (the DCT4 8310 family). Its controller has no useful read-back
    // in the measured stream [C:run]; commands select one of six 8-row pages and a 7-bit column, while data bytes carry
    // one vertical bank of pixels. A refresh is one run of 504 bytes, 84 × 6 [C:run].
    PanelDesc {
        name: "display-mono-84x48",
        id_readable: false,
        dummy_read: false,
        read_repeats: false,
        id1: 0x00,
        id2: 0x00,
        id3: 0x00,
        id4: 0x00,
        pump: 0x00,
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        ptl_row_offset: 0,
        ptl_end_exclusive: false,
        cmds: CmdSet::Mono(PageRam { cols: 84, pages: 6 }),
        frame: LcdView::at_origin(48, 84),
    },
    // Samsung S6B0727 on Nokia's 96 × 65 glass: a page-addressed controller of the same command family. The firmware
    // that drives it knows three controllers of the family and asks for four bits, ID1 to ID4; bits 1 and 0 choose the
    // driver: 01 this one, 10 Philips' OM6218, 11 the STE6596 [C:fw: 2300 8.11, 0x010E0FD4]. ID3 and ID4 are the
    // module maker's, and nothing read here acts on them [S]. Before the set-up the driver asks whether the pump works,
    // and waits longer where it doesn't. A refresh is 864 bytes, 96 × 9; of the last page the glass shows one row.
    PanelDesc {
        name: "s6b0727",
        id_readable: true,
        dummy_read: false,
        read_repeats: false,
        id1: read_bit(true),
        id2: read_bit(false),
        id3: read_bit(false),
        id4: read_bit(false),
        pump: read_bit(true),
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        ptl_row_offset: 0,
        ptl_end_exclusive: false,
        cmds: CmdSet::Mono(PageRam { cols: 96, pages: 9 }),
        frame: LcdView::at_origin(65, 96),
    },
];

/// A monochrome panel's packed bytes live in the controller RAM the colour panels have: they must fit it.
const _: () = {
    let mut i = 0;
    while i < PANELS.len() {
        if let CmdSet::Mono(ram) = PANELS[i].cmds {
            assert!(
                ram.cols <= RAM_W && ram.pages <= RAM_H,
                "a page RAM larger than the controller RAM"
            );
        }
        i += 1;
    }
};

/// The parallel port's panels: the TIKU EDGE boards' display module 4850339, by its two makers. From the drivers of
/// 05.50 (`0x095804`…) and 04.44 (`hw_lcd_color_lr38860.c`) \[C:fw\]: one command stream for both, 16 bits a pixel,
/// each read's answer after a dummy byte (the driver reads twice and keeps the second). The probe reads RDDID1–3 and
/// names the maker by ID1 alone (`0x83` Sharp, `0x29` Seiko). Not in [`PANELS`]: a serial-link board cannot take one.
pub static PARALLEL_PANELS: [PanelDesc; 2] = [
    // Sharp's LR38860 (the 04.44 driver's name). No LCD-TYPE id: the driver selects by ID1.
    PanelDesc {
        name: "lr38860",
        id_readable: true,
        dummy_read: true,
        read_repeats: false,
        // ID1 0x83: the probe names "SHARP" [C:fw]. ID2 and ID3 [S]: never compared.
        id1: 0x83,
        id2: 0x00,
        id3: 0x00,
        id4: 0x00,
        pump: 0x00,
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        // PTLAR(s, s + 0x1E) with the band written to rows s .. s + 0x1F [C:fw]; which rows the glass lights [S].
        ptl_row_offset: 0,
        ptl_end_exclusive: false,
        cmds: CmdSet::Parallel,
        frame: LcdView::CENTRED,
    },
    // Seiko's, whose controller no document or driver names. No LCD-TYPE id either.
    PanelDesc {
        name: "seiko-4850339",
        id_readable: true,
        dummy_read: true,
        read_repeats: false,
        // ID1 0x29: the probe names "SEIKO" [C:fw]. ID2 and ID3 [S].
        id1: 0x29,
        id2: 0x00,
        id3: 0x00,
        id4: 0x00,
        pump: 0x00,
        vendor_read_d4d5: false,
        reg_d4: 0x00,
        reg_d5: 0x00,
        ptl_row_offset: 0,
        ptl_end_exclusive: false,
        cmds: CmdSet::Parallel,
        frame: LcdView::CENTRED,
    },
];

/// The parallel port's panel called `name`.
#[must_use]
pub fn parallel_panel_by_name(name: &str) -> Option<&'static PanelDesc> {
    PARALLEL_PANELS.iter().find(|p| p.name == name)
}

/// The serial link's panel called `name`.
#[must_use]
pub fn panel_by_name(name: &str) -> Option<&'static PanelDesc> {
    PANELS.iter().find(|p| p.name == name)
}
