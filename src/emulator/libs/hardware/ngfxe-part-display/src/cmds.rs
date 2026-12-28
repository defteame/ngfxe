// SPDX-License-Identifier: MPL-2.0

//! The DCS opcodes and the command tables: one slot per opcode, an absent slot the discovery hook.
//!
//! A table is keyed by the opcode byte, not by `off >> 1` as a register table is: the panel has no MMIO block, so an
//! offset index would invent addresses. Otherwise it works as a register table: dispatch by table, an absent slot
//! counted ([`Lcd::n_unknown_cmds`](crate::Lcd::n_unknown_cmds)), each slot with the driver's name and its measured
//! operand count, to diff against the drivers' scripts.
//!
//! The serial table models 29 opcodes (L1) and decodes 47 inert (L0): the vendor banks of the LDS172 power-on and
//! resume scripts and the X4 resume program, so a wake cycle reads in the driver's names rather than as model gaps.
//! Handlers take only the panel, which enforces the deferred-action rule: nothing else of the machine is in scope, so
//! no handler can re-enter it.

use ngfxe_emu_core::Rung;

use crate::lcd::{self, Lcd};
use crate::panel::CmdSet;

/// The DCS opcode bytes: values \[C\] (`movs r0,#imm ; bl lcd_write_cmd` pairs across 21 images), names \[R\] from the
/// public MIPI-DCS / PCF8833 set, which Nokia's driver sources use.
pub mod op {
    /// Nothing but the end of the command before: the 9500's driver sends it after each picture and before the first
    /// command after a pause \[C:fw: 05.22's `Cuilcdpdd.pdd`, `0x50B32FF8`, `0x50B336B4`\].
    pub const NOP: u8 = 0x00;
    /// Software reset: the registers as after power-on, the RAM as it is \[R: MIPI DCS\]. The 9500's driver sends it
    /// after the reset line rose \[C:fw: `0x50B336B4`\].
    pub const SWRESET: u8 = 0x01;
    /// Booster off: the power-off tail.
    pub const BSTROFF: u8 = 0x02;
    /// Booster on: the first word of the X4 power-on script (`2003`, flash `0x016C1764` in 04.08) \[C\].
    pub const BSTRON: u8 = 0x03;
    /// Sleep in.
    pub const SLPIN: u8 = 0x10;
    /// Sleep out: the probe's first command \[C\].
    pub const SLPOUT: u8 = 0x11;
    /// Partial mode on.
    pub const PTLON: u8 = 0x12;
    /// Normal mode on.
    pub const NORON: u8 = 0x13;
    /// Inversion off.
    pub const INVOFF: u8 = 0x20;
    /// Inversion on.
    pub const INVON: u8 = 0x21;
    /// All pixels on.
    pub const ALLPON: u8 = 0x23;
    /// Set contrast: one operand, masked with 0x7F by the driver \[C\].
    pub const SETCON: u8 = 0x25;
    /// Gamma set: the 6020/AMAZON driver only \[C\].
    pub const GAMSET: u8 = 0x26;
    /// Display off.
    pub const DISPOFF: u8 = 0x28;
    /// Display on.
    pub const DISPON: u8 = 0x29;
    /// Column address set: start, end \[C\].
    pub const CASET: u8 = 0x2A;
    /// Page address set: start, end \[C\].
    pub const PASET: u8 = 0x2B;
    /// Memory write: streaming pixel data \[C\].
    pub const RAMWR: u8 = 0x2C;
    /// Colour set: the levels of the 8-bit pixels' red, green and blue, 16 of each \[C:fw: RH-64's 07.02,
    /// `0x0110350C`\]. They are the straight ones, so the pixels are widened without it.
    pub const RGBSET: u8 = 0x2D;
    /// Partial area: start, end \[C\].
    pub const PTLAR: u8 = 0x30;
    /// Sent as `32 01 01 82 82` by the parallel panels' power-on (05.50 `0x09595C`, 04.44 `0x469334`) \[C:fw\]. Not a
    /// DCS opcode; what it does is \[U\] (the operands are the glass's first and last cells).
    pub const VND_32: u8 = 0x32;
    /// Vertical scroll definition: three operands; RH-20 sends 00 84 00 \[C\].
    pub const VSCRDEF: u8 = 0x33;
    /// Tearing-effect line off: DCS's pair to TEON \[R\]; no build sends it \[S: the parallel panels' table carries
    /// it\].
    pub const TEOFF: u8 = 0x34;
    /// Tearing-effect line on; its operand is the mode, 0 for the vertical blanking alone \[R\]. The parallel panels'
    /// power-on sends `35 00` (05.50 `0x0959B0`) \[C:fw\].
    pub const TEON: u8 = 0x35;
    /// Memory data access control.
    pub const MADCTL: u8 = 0x36;
    /// Vertical scroll start address.
    pub const VSCRSADD: u8 = 0x37;
    /// Idle mode off: X4 only, leaves the partial power saver \[C\].
    pub const IDMOFF: u8 = 0x38;
    /// Idle mode on: X4 only, sent after PTLON (8 colours) \[C\].
    pub const IDMON: u8 = 0x39;
    /// Pixel format: 0x03 = 12 bpp (RH-20), 0x05 = 16 bpp (6020).
    pub const COLMOD: u8 = 0x3A;
    /// LDS172 vendor read register; X4 writes here.
    pub const RDVND4: u8 = 0xD4;
    /// The same, 0xD5.
    pub const RDVND5: u8 = 0xD5;
    /// Read ID1: the read the boot's panel detection decides on \[C\].
    pub const RDDID1: u8 = 0xDA;
    /// Read ID2.
    pub const RDDID2: u8 = 0xDB;
    /// Read ID3.
    pub const RDDID3: u8 = 0xDC;
    /// The monochrome controller's fourth identification bit.
    pub const RDDID4: u8 = 0xDD;
    /// The monochrome controller's voltage monitor: whether its pump works.
    pub const MONO_RDPUMP: u8 = 0xDF;

    /// The monochrome controller's page-select command, the page in its low four bits: `MONO_PAGE..=MONO_PAGE + 0x0F`.
    pub const MONO_PAGE: u8 = 0xB0;
    /// The monochrome controller's high-column command base: `MONO_COL_HI..MONO_COL_HI + 0x0F` select column bits 4..7.
    pub const MONO_COL_HI: u8 = 0x10;
    /// The monochrome controller's low-column command base: `MONO_COL_LO..MONO_COL_LO + 0x0F` select column bits 0..3.
    pub const MONO_COL_LO: u8 = 0x00;
    /// Monochrome display off.
    pub const MONO_DISPOFF: u8 = 0xAE;
    /// Monochrome display on.
    pub const MONO_DISPON: u8 = 0xAF;
    /// Monochrome normal display mode.
    pub const MONO_INVOFF: u8 = 0xA6;
    /// Monochrome inverse display mode.
    pub const MONO_INVON: u8 = 0xA7;
    /// The monochrome controller shows its RAM.
    pub const MONO_ALLPOFF: u8 = 0xA4;
    /// Every point of the monochrome glass on, whatever the RAM holds.
    pub const MONO_ALLPON: u8 = 0xA5;
    /// The monochrome controller's software reset.
    pub const MONO_RESET: u8 = 0xE2;
    /// The monochrome controller's contrast, coarse: `MONO_RATIO..MONO_RATIO + 7` set its voltage regulator's resistor
    /// ratio.
    pub const MONO_RATIO: u8 = 0x20;
    /// The monochrome controller's contrast, fine: `MONO_VOLUME..MONO_VOLUME + 0x1F` set its electronic volume.
    pub const MONO_VOLUME: u8 = 0x80;
}

/// The operand count of a command that streams until the next command word. Only a D/C = 0 word ends a parameter run,
/// so this count describes and never limits.
pub const NARGS_STREAM: u8 = 0xFF;

/// A command's first action, on its command word.
pub type OnCmd = fn(&mut Lcd);
/// A command's action on its `ix`-th operand byte.
pub type OnParam = fn(&mut Lcd, u16, u8);

/// One modelled or decoded opcode.
#[derive(Copy, Clone, Debug)]
pub struct CmdSpec {
    /// The opcode.
    pub op: u8,
    /// The name the driver sources use.
    pub name: &'static str,
    /// The measured operand count, or [`NARGS_STREAM`].
    pub nargs: u8,
    /// L0: decoded and inert; L1: modelled.
    pub rung: Rung,
    /// The action on the command word.
    pub on_cmd: Option<OnCmd>,
    /// The action on each operand.
    pub on_param: Option<OnParam>,
}

const fn l1(op: u8, name: &'static str, nargs: u8, on_cmd: Option<OnCmd>, on_param: Option<OnParam>) -> CmdSpec {
    CmdSpec {
        op,
        name,
        nargs,
        rung: Rung::L1,
        on_cmd,
        on_param,
    }
}

/// An opcode decoded, named and measured, with no behaviour: none of these affects where a pixel lands.
const fn inert(op: u8, name: &'static str, nargs: u8) -> CmdSpec {
    CmdSpec {
        op,
        name,
        nargs,
        rung: Rung::L0,
        on_cmd: None,
        on_param: None,
    }
}

/// The modelled and decoded opcodes.
const ENTRIES: &[CmdSpec] = &[
    inert(op::NOP, "NOP", 0),
    // --- modelled, L1 ---
    l1(op::SWRESET, "SWRESET", 0, Some(lcd::h_swreset), None),
    l1(op::BSTROFF, "BSTROFF", 0, Some(lcd::h_bstroff), None),
    l1(op::BSTRON, "BSTRON", 0, Some(lcd::h_bstron), None),
    l1(op::SLPIN, "SLPIN", 0, Some(lcd::h_slpin), None),
    l1(op::SLPOUT, "SLPOUT", 0, Some(lcd::h_slpout), None),
    l1(op::PTLON, "PTLON", 0, Some(lcd::h_ptlon), None),
    l1(op::NORON, "NORON", 0, Some(lcd::h_noron), None),
    l1(op::INVOFF, "INVOFF", 0, Some(lcd::h_invoff), None),
    l1(op::INVON, "INVON", 0, Some(lcd::h_invon), None),
    l1(op::ALLPON, "ALLPON", 0, Some(lcd::h_allpon), None),
    l1(op::SETCON, "SETCON", 1, None, Some(lcd::h_setcon)),
    l1(op::GAMSET, "GAMSET", 1, None, Some(lcd::h_gamset)),
    l1(op::DISPOFF, "DISPOFF", 0, Some(lcd::h_dispoff), None),
    l1(op::DISPON, "DISPON", 0, Some(lcd::h_dispon), None),
    l1(op::CASET, "CASET", 2, None, Some(lcd::h_caset)),
    l1(op::PASET, "PASET", 2, None, Some(lcd::h_paset)),
    l1(
        op::RAMWR,
        "RAMWR",
        NARGS_STREAM,
        Some(lcd::h_ramwr_cmd),
        Some(lcd::h_ramwr_dat),
    ),
    l1(op::PTLAR, "PTLAR", 2, None, Some(lcd::h_ptlar)),
    l1(op::VSCRDEF, "VSCRDEF", 3, None, Some(lcd::h_vscrdef)),
    l1(op::MADCTL, "MADCTL", 1, None, Some(lcd::h_madctl)),
    l1(op::VSCRSADD, "VSCRSADD", 1, None, None),
    l1(op::IDMOFF, "IDMOFF", 0, Some(lcd::h_idmoff), None),
    l1(op::IDMON, "IDMON", 0, Some(lcd::h_idmon), None),
    l1(op::COLMOD, "COLMOD", 1, None, Some(lcd::h_colmod)),
    // --- the read-back path: the boot's panel detection ---
    l1(op::RDVND4, "RD_VENDOR_D4", 0, Some(lcd::h_rdvnd4), None),
    l1(op::RDVND5, "RD_VENDOR_D5", 0, Some(lcd::h_rdvnd5), None),
    l1(op::RDDID1, "RDDID1", 0, Some(lcd::h_rddid1), None),
    l1(op::RDDID2, "RDDID2", 0, Some(lcd::h_rddid2), None),
    l1(op::RDDID3, "RDDID3", 0, Some(lcd::h_rddid3), None),
    // --- the 98 × 70 module's power-on ---
    inert(op::RGBSET, "RGBSET", 48), // 0 4 9 .. 31 twice, 0 9 18 .. 63 twice, 0 10 21 31 four times
    // --- LDS172 straight-line driver, power-on ---
    inert(0x0E, "LDS172_VND_0E", 0), // always precedes 0xBA
    inert(0xB0, "LDS172_VND_B0", 0),
    inert(0xB4, "LDS172_VND_B4", 6), // tbl[2..7] = 00 15 15 15 15 15
    inert(0xB5, "LDS172_VND_B5", 6), // tbl[8..13]
    inert(0xB6, "LDS172_VND_B6", 5), // 32 7F 7F 7F 7F (power-on) / 38 ... (resume)
    inert(0xB7, "LDS172_VND_B7", 1), // 05
    inert(0xBA, "LDS172_VND_BA", 2), // tbl[0..1] = 07 15
    inert(0xE2, "LDS172_VND_E2", 4), // C9 9C C9 9C
    inert(0xF8, "LDS172_VND_F8", 1), // 08
    // --- LDS172 resume vendor bank: the 0xC6/0xC7 26-command block ---
    inert(0xE0, "LDS172_VND_E0", 5), // 00 08 0C 0E 0F
    inert(0xE1, "LDS172_VND_E1", 4), // A9 90 A4 40
    inert(0xE3, "LDS172_VND_E3", 6), // 50 50 5A 5A FA FA
    inert(0xE4, "LDS172_VND_E4", 0),
    inert(0xE7, "LDS172_VND_E7", 1), // 05
    inert(0xE9, "LDS172_VND_E9", 0),
    inert(0xEB, "LDS172_VND_EB", 1), // 00
    inert(0xEC, "LDS172_VND_EC", 1), // 02
    inert(0xED, "LDS172_VND_ED", 1), // 04
    inert(0xEF, "LDS172_VND_EF", 1), // 20
    inert(0xF0, "LDS172_VND_F0", 1), // 41
    inert(0xF1, "LDS172_VND_F1", 1), // 3C
    inert(0xF2, "LDS172_VND_F2", 1), // 00
    inert(0xF6, "LDS172_VND_F6", 7), // 04 3F 01 08 08 04 08
    inert(0xF7, "LDS172_VND_F7", 1), // 00
    inert(0xF9, "LDS172_VND_F9", 2), // 00 00
    inert(0xFB, "LDS172_VND_FB", 2), // 7B DE
    inert(0xFC, "LDS172_VND_FC", 2), // 9A 14
    // --- X4 vendor bank, resume slot [0]: 88 words, identical in every X4-bearing image ---
    inert(0xB1, "X4_VND_B1", 1),
    inert(0xB3, "X4_VND_B3", 1),
    inert(0xB8, "X4_VND_B8", 0),
    inert(0xC0, "X4_VND_C0", 1),
    inert(0xC1, "X4_VND_C1", 1),
    inert(0xC2, "X4_VND_C2", 1),
    inert(0xC3, "X4_VND_C3", 0),  // 6020 resume, ID1 == 0x29
    inert(0xC4, "X4_VND_C4", 14), // the 14-entry gamma ramp
    inert(0xD0, "X4_VND_D0", 1),
    inert(0xD1, "X4_VND_D1", 1),
    inert(0xD2, "X4_VND_D2", 1),
    inert(0xD3, "X4_VND_D3", 1),
    inert(0xD6, "X4_VND_D6", 2),
    inert(0xE5, "X4_VND_E5", 1),
    inert(0xE6, "X4_VND_E6", 1),
    inert(0xF3, "X4_VND_F3", 1),
    inert(0xF4, "X4_VND_F4", 1),
    inert(0xF5, "X4_VND_F5", 1),
];

/// The parallel panels' table ([`CmdSet::Parallel`]): the opcodes the 6230's driver sends (05.50 and 04.44, the same
/// stream) \[C:fw\], with the serial table's handlers where an opcode is shared.
const PARALLEL_ENTRIES: &[CmdSpec] = &[
    l1(op::SLPIN, "SLPIN", 0, Some(lcd::h_slpin), None),
    l1(op::SLPOUT, "SLPOUT", 0, Some(lcd::h_slpout), None),
    l1(op::PTLON, "PTLON", 0, Some(lcd::h_ptlon), None),
    l1(op::NORON, "NORON", 0, Some(lcd::h_noron), None),
    l1(op::DISPOFF, "DISPOFF", 0, Some(lcd::h_dispoff), None),
    l1(op::DISPON, "DISPON", 0, Some(lcd::h_dispon), None),
    l1(op::CASET, "CASET", 2, None, Some(lcd::h_caset)),
    l1(op::PASET, "PASET", 2, None, Some(lcd::h_paset)),
    l1(
        op::RAMWR,
        "RAMWR",
        NARGS_STREAM,
        Some(lcd::h_ramwr_cmd),
        Some(lcd::h_ramwr_dat),
    ),
    l1(op::PTLAR, "PTLAR", 2, None, Some(lcd::h_ptlar)),
    l1(op::TEOFF, "TEOFF", 0, Some(lcd::h_teoff), None),
    l1(op::TEON, "TEON", 1, Some(lcd::h_teon), Some(lcd::h_teon_mode)),
    l1(op::MADCTL, "MADCTL", 1, None, Some(lcd::h_madctl)),
    l1(op::IDMOFF, "IDMOFF", 0, Some(lcd::h_idmoff), None),
    l1(op::IDMON, "IDMON", 0, Some(lcd::h_idmon), None),
    l1(op::COLMOD, "COLMOD", 1, None, Some(lcd::h_colmod)),
    l1(op::RDDID1, "RDDID1", 0, Some(lcd::h_rddid1), None),
    l1(op::RDDID2, "RDDID2", 0, Some(lcd::h_rddid2), None),
    l1(op::RDDID3, "RDDID3", 0, Some(lcd::h_rddid3), None),
    inert(op::VND_32, "VND_32", 4), // 01 01 82 82 [C:fw]
];

/// The page-addressed monochrome table. The column, page and contrast commands are ranges, so one entry represents each
/// range and the handler reads the original opcode from `Lcd::cur_op`. A selected page/column leaves the controller
/// accepting the following D/C=1 bytes as packed display data.
const MONO_ENTRIES: &[CmdSpec] = &[
    l1(
        op::MONO_COL_LO,
        "MONO_COL_LO",
        NARGS_STREAM,
        Some(lcd::h_mono_command),
        Some(lcd::h_mono_data),
    ),
    l1(
        op::MONO_COL_HI,
        "MONO_COL_HI",
        NARGS_STREAM,
        Some(lcd::h_mono_command),
        Some(lcd::h_mono_data),
    ),
    l1(
        op::MONO_PAGE,
        "MONO_PAGE",
        NARGS_STREAM,
        Some(lcd::h_mono_command),
        Some(lcd::h_mono_data),
    ),
    l1(op::MONO_DISPOFF, "MONO_DISPOFF", 0, Some(lcd::h_mono_command), None),
    l1(op::MONO_DISPON, "MONO_DISPON", 0, Some(lcd::h_mono_command), None),
    l1(op::MONO_INVOFF, "MONO_INVOFF", 0, Some(lcd::h_mono_command), None),
    l1(op::MONO_INVON, "MONO_INVON", 0, Some(lcd::h_mono_command), None),
    l1(op::MONO_ALLPOFF, "MONO_ALLPOFF", 0, Some(lcd::h_mono_command), None),
    l1(op::MONO_ALLPON, "MONO_ALLPON", 0, Some(lcd::h_mono_command), None),
    l1(op::MONO_RESET, "MONO_RESET", 0, Some(lcd::h_mono_command), None),
    // one bit a read; a panel that doesn't drive the read line answers none
    l1(op::RDDID1, "RDDID1", 0, Some(lcd::h_rddid1), None),
    l1(op::RDDID2, "RDDID2", 0, Some(lcd::h_rddid2), None),
    l1(op::RDDID3, "RDDID3", 0, Some(lcd::h_rddid3), None),
    l1(op::RDDID4, "RDDID4", 0, Some(lcd::h_rddid4), None),
    l1(op::MONO_RDPUMP, "MONO_RDPUMP", 0, Some(lcd::h_rdpump), None),
    // The rest of the set-up the 84 × 48 panel's firmware sends at power-on and every four seconds, always the same
    // bytes [C:run]: `AF A6 A4 40 C0 EE 2F 21 92 A3`. The names are the public command set's of the controllers with
    // these codes [R]. Each here is the setting the picture is drawn by already; another value of the same command (a
    // start line, the reversed scan) stays absent, and is counted.
    inert(0x40, "MONO_LINE0", 0),
    inert(0xC0, "MONO_SCAN", 0),
    inert(0xEE, "MONO_RMWEND", 0),
    inert(0x2F, "MONO_PWRON", 0),
    // the contrast, which no value of these moves here
    inert(op::MONO_RATIO, "MONO_RATIO", 0),
    inert(op::MONO_VOLUME, "MONO_VOLUME", 0),
    inert(0xA3, "MONO_BIAS", 0),
];

/// Each opcode's entry as `1 + index` into `entries` (0: absent). Checks at compile time that no opcode appears twice
/// and that the entries fit the index.
const fn index(entries: &[CmdSpec]) -> [u8; 256] {
    assert!(
        entries.len() < 256,
        "the LCD command table has more entries than opcodes"
    );
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < entries.len() {
        let op = entries[i].op as usize;
        assert!(t[op] == 0, "the LCD command table names an opcode twice");
        t[op] = (i + 1) as u8;
        i += 1;
    }
    t
}

/// The serial table's 256 slots, indexed by opcode.
static INDEX: [u8; 256] = index(ENTRIES);
/// The parallel table's 256 slots.
static PARALLEL_INDEX: [u8; 256] = index(PARALLEL_ENTRIES);

/// The entry for `op` in table `set`, or `None` for an absent slot (the discovery hook).
#[must_use]
pub fn cmd_spec_in(set: CmdSet, op: u8) -> Option<&'static CmdSpec> {
    if matches!(set, CmdSet::Mono(_)) {
        let i = if (op::MONO_COL_LO..=0x0F).contains(&op) {
            Some(0)
        } else if (op::MONO_COL_HI..=0x1F).contains(&op) {
            Some(1)
        } else if (op::MONO_PAGE..=0xBF).contains(&op) {
            Some(2)
        } else {
            let op = match op {
                op::MONO_RATIO..=0x27 => op::MONO_RATIO,
                op::MONO_VOLUME..=0x9F => op::MONO_VOLUME,
                _ => op,
            };
            MONO_ENTRIES.iter().position(|e| e.op == op)
        }?;
        return MONO_ENTRIES.get(i);
    }
    let (index, entries) = match set {
        CmdSet::Serial => (&INDEX, ENTRIES),
        CmdSet::Parallel => (&PARALLEL_INDEX, PARALLEL_ENTRIES),
        CmdSet::Mono(_) => unreachable!("monochrome table handled above"),
    };
    match index[usize::from(op)] {
        0 => None,
        i => entries.get(usize::from(i) - 1),
    }
}

/// How many opcodes table `set` models (L1) and decodes inert (L0).
#[must_use]
pub fn counts_in(set: CmdSet) -> (usize, usize) {
    let entries = match set {
        CmdSet::Serial => ENTRIES,
        CmdSet::Parallel => PARALLEL_ENTRIES,
        CmdSet::Mono(_) => MONO_ENTRIES,
    };
    let l1 = entries.iter().filter(|e| e.rung == Rung::L1).count();
    (l1, entries.len() - l1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_its_recorded_shape() {
        let serial = |op| cmd_spec_in(CmdSet::Serial, op);
        assert_eq!(counts_in(CmdSet::Serial), (29, 47), "29 modelled and 47 inert");
        assert_eq!(serial(op::NOP).unwrap().name, "NOP");
        assert!(serial(0x99).is_none(), "an all-zero slot is absent, not opcode 0");
        let ramwr = serial(op::RAMWR).unwrap();
        assert_eq!((ramwr.name, ramwr.nargs), ("RAMWR", NARGS_STREAM));
        assert!(ramwr.on_cmd.is_some() && ramwr.on_param.is_some());
        assert_eq!(serial(0xC4).unwrap().nargs, 14);
    }
}
