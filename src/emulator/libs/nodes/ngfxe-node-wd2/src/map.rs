// SPDX-License-Identifier: MPL-2.0

//! The UPP_WD2 v3.2E die's map as its first product's retail build reaches it, block by block ([`BLOCKS`]).
//!
//! The rows tile every span of the boot code's memory map: the NOR dies, the USB device controller, the memory
//! controller, the SDRAM, the 2 MiB on-chip page and the trace window. Each row has its place with the census's
//! evidence, what it is, how its name is known, the access widths the code uses and the units that reach it with their
//! sites. The census read every register access of the retail build's 27 kernel-side modules and its cellular software,
//! computed offsets and tables followed; it did not read the boot code, whose accesses are its own reading.
//!
//! Names: a WD2 measurement only where WD2's code or documents name the block. A register block's name is TIKU's
//! register rows' name for the block at the same offset, of the same shape, or the UPP's (its block table, `ngfxe-regs`,
//! whose 2G body and DSP-side blocks the die keeps `0x06140000` higher): inferred \[D\], never a WD2 measurement
//! ([`NameBasis`]).
//!
//! Catch-all blocks ([`Kind::CatchAll`]): the blocks at the UPP's offsets no code of the build reaches (RHEA, EBUSC,
//! CODER, RXMODEM, SCU, MFI, BODYIF), the DSP's own DMA, which its program alone reaches, and the spans between blocks
//! no code reaches \[C:fw negative\]. The blocks whose interrupt sources the kernel names but whose registers no code
//! reaches have no place ([`UNPLACED`]). The registers code reaches that no table names are [`UNNAMED`] \[U\].
//!
//! Which rows a model answers is in [`crate::answer`]; every other row logs its accesses ([`crate::catchall`]).

use ngfxe_desc::{Ev, Fact, FactValue};
use ngfxe_emu_bus::widths::{ALL, W8, W16, W32};

/// Cites the register census of the first WD2 product's retail build (a `survey:` id of the catalog's sources):
/// `$rest` names the part read.
macro_rules! census {
    ($($rest:expr),+ $(,)?) => {
        concat!("survey:wd2-7610 ", $($rest),+) // not-a-model-name: the source's id
    };
}

/// Cites the measurements of a retail unit of that product with a probe (a `survey:` id of the catalog's sources).
macro_rules! unit {
    ($($rest:expr),+ $(,)?) => {
        concat!("survey:rh51-handset ", $($rest),+) // not-a-model-name: the source's id
    };
}

/// A span of the MCU's bus.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Span {
    /// Its first address.
    pub base: u32,
    /// Its size in bytes.
    pub size: u32,
}

impl FactValue for Span {}

impl Span {
    /// The first address past it.
    #[must_use]
    pub const fn end(&self) -> u64 {
        self.base as u64 + self.size as u64
    }

    /// Whether `addr` lies in it.
    #[must_use]
    pub const fn holds(&self, addr: u32) -> bool {
        addr >= self.base && (addr as u64) < self.end()
    }
}

/// What a row is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// Memory: a NOR die, the SDRAM, the on-chip ROM or RAM, the RAM the MCU shares with the DSP.
    Memory,
    /// A register block code reaches, or whose place the cellular software's tables name.
    Block,
    /// A window onto another agent's memory or a port array: the DSP's side, the trace window.
    Window,
    /// A chip on a chip select: the USB device controller.
    Chip,
    /// A declared catch-all: a block at the UPP's offsets no code of the build reaches, or a span between blocks no
    /// code reaches.
    CatchAll,
}

/// How a row's name is known.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NameBasis {
    /// WD2's own: its documents, its boot code's memory map or its code name it \[C:fw\].
    Wd2,
    /// TIKU's register rows' name for the block at the same offset, of the same shape: inferred, never a WD2
    /// measurement \[D\].
    Tiku,
    /// The UPP's name for the block at the same offset (its block table) or of the same layout: inferred \[D\].
    Upp,
    /// Named here for its use: no table names it \[D\].
    Use,
    /// No name: a span no code reaches, or a place no table names \[U\].
    None,
}

/// One row of the SoC table.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    /// Its name: WD2's own where measured, else as [`Block::basis`] gives it; a catch-all between blocks is named by
    /// its neighbours.
    pub name: &'static str,
    /// What it is, and how its extent is known.
    pub what: &'static str,
    /// Where it sits on the MCU's bus, with the evidence.
    pub place: Fact<Span>,
    /// What it is, as a kind.
    pub kind: Kind,
    /// How its name is known.
    pub basis: NameBasis,
    /// The access widths the build's code uses (`ngfxe_emu_bus::widths`): every width for memory; none where no code
    /// reaches it.
    pub widths: u8,
    /// The units of the build whose code reaches it, each with its distinct sites, as the census counts them; empty
    /// for memory, which every unit reads, and where no code reaches it.
    pub reach: &'static [(&'static str, u16)],
}

impl Block {
    /// Its span; `None` where its place is not known (no row of [`BLOCKS`]).
    #[must_use]
    pub const fn span(&self) -> Option<Span> {
        self.place.value()
    }
}

/// A row.
#[expect(clippy::too_many_arguments, reason = "a row's columns, in the table's order")]
const fn row(
    name: &'static str,
    base: u32,
    size: u32,
    kind: Kind,
    basis: NameBasis,
    widths: u8,
    reach: &'static [(&'static str, u16)],
    what: &'static str,
    ev: Ev,
) -> Block {
    Block {
        name,
        what,
        place: Fact::Known(Span { base, size }, ev),
        kind,
        basis,
        widths,
        reach,
    }
}

/// A span between blocks no code of the build reaches, `base` to `end`.
const fn gap(name: &'static str, base: u32, end: u32) -> Block {
    row(
        name,
        base,
        end - base,
        Kind::CatchAll,
        NameBasis::None,
        0,
        &[],
        "a span between blocks no code of the build reaches",
        NO_CODE,
    )
}

/// A block at the UPP's offsets no code of the build reaches.
const fn unreached(name: &'static str, base: u32, size: u32, basis: NameBasis, what: &'static str) -> Block {
    row(name, base, size, Kind::CatchAll, basis, 0, &[], what, UPP_PLACE)
}

/// The evidence of a span no code reaches.
const NO_CODE: Ev = Ev::c(census!(
    "(no access to it by the kernel-side modules or the cellular software, computed offsets and tables followed) ",
    "[C:fw negative]"
));

/// The evidence of a block placed at the UPP8M's offset, `0x06140000` higher, with the UPP8M's size: the UPP8M's own
/// block table (ngfxe-regs) \[C\] taken to this die.
const UPP_PLACE: Ev = Ev::d(census!(
    "(the 2G body's and the DSP side's registers the build reaches sit at the UPP8M's offsets, 0x06140000 higher: ",
    "CTSI at 0x0C150000, LEAD3MMI at 0x0C142000) [C:fw]; the block's place and size are the UPP8M's block table's ",
    "(ngfxe:src/shared/libs/soc/ngfxe-regs/src/upp8m.rs) taken to this die [D]; no code reaches it [C:fw negative]"
));

/// The evidence of the megacell's DMA: the ports the DSP's own program reaches, by the RHEA bus's rule.
const DSP_PORTS: Ev = Ev::d(census!(
    "(the DSP program's DMA driver: the global registers at ports 0x1801-0x1805, a channel's every 16 ports from ",
    "0x1810, four channels) [C:fw]; port p at 0x0C140000 + 2p, the die's RHEA rule [D]; no MCU code reaches it ",
    "[C:fw negative], and whether the MCU's bus shows the private pages at all is not read"
));

/// The evidence of the megacell's serial port: the ports the DSP's own program reaches, by the RHEA bus's rule.
const SIO_PORTS: Ev = Ev::d(census!(
    "(the DSP program's handler of the codec interface's frames and its start and stop of a call's other sound path: ",
    "ports 0x3800 to 0x3802, ",
    "used as the received word, the word to send and the control) [C:fw]; port p at 0x0C140000 + 2p, the die's RHEA ",
    "rule, and the block TIKU's DSPSIO by its three registers' order [D]; no MCU code reaches it [C:fw negative]"
));

/// The evidence of a block the census places by the registers code reaches, its extent the UPP8M's for the same block.
const UPP_EXTENT: Ev = Ev::d(census!(
    "(its registers by code, each with its width, unit and sites, at the UPP8M's offsets 0x06140000 higher) ",
    "[C:fw]; its extent the UPP8M's block table's for the block at that offset ",
    "(ngfxe:src/shared/libs/soc/ngfxe-regs/src/upp8m.rs) [D]"
));

/// The evidence of a block the census places and bounds: the registers code reaches, the block's stride.
const REACHED: Ev = Ev::c(census!(
    "(its registers by code, each with its width, unit and sites; its extent the last register reached or the ",
    "stride its instances repeat by) [C:fw]"
));

/// The evidence of a block whose extent runs to the next block.
const TO_NEXT: Ev = Ev::d(census!(
    "(its registers by code, each with its width, unit and sites) [C:fw]; its extent runs to the next block's base ",
    "[D]"
));

/// The evidence of the boot code's memory map, which the unit's live tables bear out.
const BOOT_MAP: Ev = Ev::c(concat!(
    census!("(the boot code's memory map at 0x64C: 17 rows of base, size and attributes) [C:fw]; "),
    unit!("(the live page tables map the same physical spans) [C:hw]")
));

/// The memory map's row for a memory or a chip select.
const fn mapped(name: &'static str, base: u32, size: u32, kind: Kind, widths: u8, what: &'static str) -> Block {
    row(name, base, size, kind, NameBasis::Wd2, widths, &[], what, BOOT_MAP)
}

/// The SDMA's channels.
pub const SDMA_CHANNELS: u32 = 8;
/// The SDMA's channel stride.
pub const SDMA_STRIDE: u32 = 0x40;
/// The SDMA's base.
pub const SDMA_BASE: u32 = 0x0C12_0300;
/// The card port's base \[C:fw: the card driver's registers, `0x58120600` to `0x58120624` in its view\].
pub const MMC_BASE: u32 = 0x0C12_0600;
/// The camera port's base \[C:fw: the camera driver's registers, `0x121000` to `0x12103C` as the kernel's accessors take
/// them, from `0x0C000000`\].
pub const CCP_BASE: u32 = 0x0C12_1000;

/// The rows, by base, tiling every span of the boot code's memory map.
pub const BLOCKS: &[Block] = &[
    mapped(
        "NOR.CS0",
        0x0000_0000,
        0x0100_0000,
        Kind::Memory,
        ALL,
        "the first die of the NOR stack on chip select 0: the core's boot code, its enciphered window (the DSP \
         program, then the cellular software) and the Symbian ROM; six rows of the map",
    ),
    mapped(
        "NOR.CS1",
        0x0200_0000,
        0x0100_0000,
        Kind::Memory,
        ALL,
        "the second die of the NOR stack on chip select 1: the ROM's rest and the variant's extension ROM; three rows of \
         the map end at 0x02FBFFFF, and the area from 0x02FC0000, which no package writes, is reached through the \
         cellular software's own mapping",
    ),
    mapped(
        "NOR.CS2",
        0x0400_0000,
        0x0080_0000,
        Kind::Memory,
        ALL,
        "the 64 Mbit die on chip select 2, the C: drive, mapped twice (uncached and cached) by two rows",
    ),
    row(
        "USB",
        0x0600_0000,
        0x0004_0000,
        Kind::Chip,
        NameBasis::Wd2,
        W8,
        &[("eusbcc.dll", 145), ("eusbc_ts.ldd", 4)],
        "the USB device controller on chip select 3 (the parts list's D440): a data port with A0 low at the base and a \
         command port with A0 high at 0x06020000, byte accesses only; its row maps 256 KiB",
        BOOT_MAP,
    ),
    row(
        "TC",
        0x0800_0000,
        0x1000,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("ekern.exe", 20), ("NOS", 15), ("ecust.dll", 3), ("eusbcc.dll", 1)],
        "the memory controller in TIKU's layout (TC_ctrl, SDRAM_cfg, FLASH_config_0-3, the frame and LCD registers): \
         registers to +0x58 reached; its 4 KiB page the map's row",
        BOOT_MAP,
    ),
    mapped(
        "SDRAM",
        0x0A00_0000,
        0x0100_0000,
        Kind::Memory,
        ALL,
        "the 128 Mbit SDRAM: the boot's stack and its copy of the map at the base, the page directory at 0x0A124000, the \
         kernel's data at the top",
    ),
    row(
        "ROM",
        0x0C00_0000,
        0x4000,
        Kind::Memory,
        NameBasis::Use,
        0,
        &[("NOS", 17)],
        "the on-chip mask ROM: the cellular software calls into it through 17 literal words (the base plus a table's \
         offsets, Thumb); read as data on the unit, its 16 KiB are all 0xFF; no dump",
        Ev::c(concat!(
            census!("(17 literals 0x58000001 in the cellular software, each called with a table's offset) [C:fw]; "),
            unit!("(every byte of 0x0C000000-0x0C003FFF reads 0xFF, on-chip memory holds data from 0x0C004000) [C:hw]")
        )),
    ),
    row(
        "SRAM",
        0x0C00_4000,
        0x800,
        Kind::Memory,
        NameBasis::Use,
        ALL,
        &[("NOS", 781), ("ecust.dll", 15), ("ekern.exe", 4), ("rtc.dll", 1)],
        "on-chip RAM as the build uses it: the boot's flags, the power chip's register shadow, the flash routines and \
         the interrupt save area; 0x0C004200-0x0C00420F the boot flags a warm start keeps; its own extent is not read",
        Ev::c(concat!(
            census!("(801 sites in 0x0C004000-0x0C0047FF, none past it) [C:fw]; "),
            unit!("(it holds data on the unit from 0x0C004000) [C:hw]")
        )),
    ),
    gap("SRAM..DSP.MEM", 0x0C00_4800, 0x0C03_0000),
    row(
        "DSP.MEM",
        0x0C03_0000,
        0x0004_0000,
        Kind::Window,
        NameBasis::Use,
        0,
        &[],
        "the DSP's large RAM as the MCU sees it, program bytes 0x820000-0x85FFFF: the cellular software's DSP start \
         copies the program's vector table (256 bytes) to 0x0C06FF00 and the start of its main code section (19,208 \
         bytes on 4.0421.4) to 0x0C030100, program byte 0x820100, in loops the census counts among its computed \
         stores; the rest of the RAM the DSP's own reset handler fills",
        Ev::d(census!(
            "(the DSP start at 0x528AFD48 on 4.0421.4: the two copies' destinations) [C:fw]; the DSP's addresses, by ",
            "the code the boot block holds linked at 0x820100 [C:fw]; the span the RAM's top 256 KiB [D]"
        )),
    ),
    gap("DSP.MEM..0x0C0C0000", 0x0C07_0000, 0x0C0C_0000),
    row(
        "0x0C0C0000",
        0x0C0C_0000,
        0x1000,
        Kind::Window,
        NameBasis::None,
        W8,
        &[("NOS", 2)],
        "a place the cellular software clears with a byte store beside its DSP start, through its identity map; what \
         it is is not read; its 4 KiB page",
        Ev::d(census!(
            "(two byte stores of 0 at 0x528AF51E and 0x528AF546) [C:fw]; what it is [U]; the page [D]"
        )),
    ),
    gap("0x0C0C0000..API", 0x0C0C_1000, 0x0C10_0000),
    row(
        "API",
        0x0C10_0000,
        0x1000,
        Kind::Memory,
        NameBasis::Upp,
        W8 | W16,
        &[("NOS", 4)],
        "the MDI's API RAM in the UPP8M's layout: the cellular software's pointer table names 15 places in it, and its \
         code reaches an indexed area from +0xFE0 with bytes and halfwords; the MDI's window is 0x7F0 bytes, the page \
         4 KiB",
        Ev::d(census!(
            "(the pointer table's 15 words, from +0x000 to +0xFE0; four sites at +0xFE0 and up, indexed) [C:fw]; the 4 ",
            "KiB page [D]"
        )),
    ),
    gap("API..DOORBELL", 0x0C10_1000, 0x0C11_0000),
    row(
        "DOORBELL",
        0x0C11_0000,
        0x1000,
        Kind::Block,
        NameBasis::Use,
        0,
        &[],
        "the MDI's doorbell: a word of the cellular software's pointer table names its base, and no code reaches it \
         at a constant address; its 4 KiB page",
        Ev::d(census!(
            "(the pointer table's word 0x0C110000) [C:fw]; a doorbell by the MDI's shape [D]"
        )),
    ),
    gap("DOORBELL..BRAIN", 0x0C11_1000, 0x0C12_0000),
    row(
        "BRAIN",
        0x0C12_0000,
        0x100,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("NOS", 46), ("ekern.exe", 11), ("EPBUSM.DLL", 4)],
        "the system controller: TIKU's BRAIN names fit its set and clear pairs (+0x04/+0x08, +0x14/+0x18, +0x34, \
         +0x44, +0x64/+0x68 the DMA request select, +0x74/+0x78), not +0x20 (a polled status here) nor +0x50 (a \
         write-one-to-clear status here)",
        TO_NEXT,
    ),
    row(
        "ICV",
        0x0C12_0100,
        0xC0,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("NOS", 18), ("ekern.exe", 15)],
        "the interrupt controller on the IRQ line: three banks of 0x40, each with enable (+0x08), disable (+0x0C), \
         pending (+0x10) and the pending source's number plus one (+0x14)",
        REACHED,
    ),
    row(
        "FICV",
        0x0C12_01C0,
        0xC0,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("ekern.exe", 12), ("NOS", 9), ("medint.pdd", 1)],
        "the interrupt controller on the FIQ line: three banks of 0x40, as the IRQ line's",
        REACHED,
    ),
    gap("FICV..SDMA", 0x0C12_0280, 0x0C12_0300),
    row(
        "SDMA",
        SDMA_BASE,
        SDMA_CHANNELS * SDMA_STRIDE,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("ekern.exe", 16), ("NOS", 8), ("camxpdd.pdd", 1)],
        "the DMA: eight channels of 0x40, registers +0x04 (MODE) to +0x2C (COUNT), TIKU's IOCV layout 11 of 11; the \
         kernel's pool is channels 0 to 6, its 16 sites at a channel known at run time, on behalf of lcd.ldd, \
         EPBUSM.DLL and camxpdd.pdd; the cellular software reads all eight channels' MODE",
        Ev::c(census!(
            "(the kernel's DMA helpers add 0x120300-0x12032C to the channel times 0x40; the cellular software reads ",
            "MODE at 0x120304 plus 0x40 times 0 to 7) [C:fw]"
        )),
    ),
    gap("SDMA..MMC", 0x0C12_0500, 0x0C12_0600),
    row(
        "MMC",
        MMC_BASE,
        ngfxe_ip_wd2::mmc::SPAN,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("EPBUSM.DLL", 30)],
        "the card host in TIKU's MMC001 layout: CONTROL (+0x04) to DATA (+0x24); bulk data by DMA request 5",
        REACHED,
    ),
    gap("MMC..TIMER", 0x0C12_0628, 0x0C12_0A00),
    row(
        "TIMER",
        0x0C12_0A00,
        0xC0,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("NOS", 60), ("ekern.exe", 30), ("medint.pdd", 12)],
        "six timers of 0x20 (MODE, STATE, PRESCALER, COUNT, DELTA, PERIOD), TIKU's TIMERV by stride; Timer0 the \
         kernel's tick, Timer3 the media driver's, Timer5 the cellular software's sleep timer",
        REACHED,
    ),
    gap("TIMER..GPIO", 0x0C12_0AC0, 0x0C12_0C00),
    row(
        "GPIO",
        0x0C12_0C00,
        0x1C,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[
            ("ekeyb.dll", 10),
            ("EPBUSM.DLL", 5),
            ("camxpdd.pdd", 3),
            ("ekern.exe", 3),
            ("NOS", 3),
            ("lcd.ldd", 3),
            ("ecust.dll", 2),
        ],
        "one bank of 32 lines, TIKU's GIO: DATAIN (+0x04), DATASET (+0x0C), DATACLEAR (+0x10), DATADIR (+0x14), \
         PWRDNCTRL (+0x18)",
        REACHED,
    ),
    gap("GPIO..CCP", 0x0C12_0C1C, 0x0C12_1000),
    row(
        "CCP",
        CCP_BASE,
        0x40,
        Kind::Block,
        NameBasis::Tiku,
        W16 | W32,
        &[("camxpdd.pdd", 46)],
        "the camera port: TIKU's 16 CCP names fit one for one; STATUSR (+0x30) read with halfwords only, FIFODATAR \
         (+0x2C) DMA request 3's source",
        REACHED,
    ),
    gap("CCP..DIF", 0x0C12_1040, 0x0C12_1200),
    row(
        "DIF",
        0x0C12_1200,
        0xC,
        Kind::Block,
        NameBasis::Tiku,
        W32,
        &[("lcd.ldd", 109)],
        "the display port: DIFINIT1, DIFINIT2 and DIFFIFO, the FIFO written from 88 sites and read once (the panel's \
         id), DMA request 4's destination",
        REACHED,
    ),
    gap("DIF..RHEA", 0x0C12_120C, 0x0C14_0000),
    unreached(
        "RHEA",
        0x0C14_0000,
        0xE,
        NameBasis::Upp,
        "the DSP's peripheral-bus bridge at the UPP's offset: no code reaches it",
    ),
    gap("RHEA..LEAD3MMI", 0x0C14_000E, 0x0C14_2000),
    row(
        "LEAD3MMI",
        0x0C14_2000,
        0xE,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[("NOS", 5)],
        "the Lead3's memory interface: its control and four address-control registers, written by the DSP start",
        UPP_EXTENT,
    ),
    gap("LEAD3MMI..DSPDMA", 0x0C14_200E, 0x0C14_3000),
    row(
        "DSPDMA",
        0x0C14_3000,
        0xA0,
        Kind::CatchAll,
        NameBasis::Use,
        0,
        &[],
        "the DSP's own DMA, four channels in the megacell's private pages (the DSP's ports 0x1800-0x184F): no MCU code \
         reaches it",
        DSP_PORTS,
    ),
    gap("DSPDMA..DSPSIO", 0x0C14_30A0, 0x0C14_7000),
    row(
        "DSPSIO",
        0x0C14_7000,
        6,
        Kind::CatchAll,
        NameBasis::Tiku,
        0,
        &[],
        "the DSP's own serial port in the megacell's private pages (the DSP's ports 0x3800-0x3802), a Bluetooth headset's \
         voice: no MCU code reaches it",
        SIO_PORTS,
    ),
    gap("DSPSIO..DSPPLL", 0x0C14_7006, 0x0C14_8000),
    row(
        "DSPPLL",
        0x0C14_8000,
        0x28,
        Kind::Block,
        NameBasis::Tiku,
        0,
        &[],
        "the DSP's PLL: a word of the cellular software's tables names it, no code reaches it at a constant address",
        UPP_EXTENT,
    ),
    gap("DSPPLL..MCUPLL", 0x0C14_8028, 0x0C14_9000),
    row(
        "MCUPLL",
        0x0C14_9000,
        0x28,
        Kind::Block,
        NameBasis::Tiku,
        W16 | W32,
        &[("NOS", 1)],
        "the MCU's PLL: the cellular software reads PLLCR with a halfword; the boot code writes it with a word (its \
         own reading)",
        UPP_EXTENT,
    ),
    gap("MCUPLL..ACCPLL", 0x0C14_9028, 0x0C14_A000),
    row(
        "ACCPLL",
        0x0C14_A000,
        0x28,
        Kind::Block,
        NameBasis::Tiku,
        0,
        &[],
        "the accessory interfaces' PLL: a word of the cellular software's tables names it, no code reaches it at a \
         constant address",
        UPP_EXTENT,
    ),
    gap("ACCPLL..DSPMIF", 0x0C14_A028, 0x0C14_B000),
    row(
        "DSPMIF",
        0x0C14_B000,
        0x8,
        Kind::Block,
        NameBasis::Tiku,
        W16 | W32,
        &[("NOS", 4), ("ecust.dll", 1)],
        "the DSP's memory interface: the die's id at +0x00 (read with a halfword here, a word in the boot code), and \
         +0x04, whose 0x500 starts the DSP",
        UPP_EXTENT,
    ),
    gap("DSPMIF..EBUSC", 0x0C14_B008, 0x0C14_C000),
    unreached(
        "EBUSC",
        0x0C14_C000,
        0x1A,
        NameBasis::Upp,
        "the external bus controller at the UPP's offset: no code reaches it",
    ),
    gap("EBUSC..STI", 0x0C14_C01A, 0x0C14_D000),
    row(
        "STI",
        0x0C14_D000,
        0x16,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[("NOS", 32), ("ekern.exe", 13)],
        "the serial trace interface: STICR0 polled, the enables written, +0x06 the kernel's second debug port and the \
         cellular software's data",
        UPP_EXTENT,
    ),
    gap("STI..TESTIF", 0x0C14_D016, 0x0C14_F000),
    row(
        "TESTIF",
        0x0C14_F000,
        0x1E,
        Kind::Block,
        NameBasis::Upp,
        W16,
        &[
            ("lcd.ldd", 9),
            ("BC02_UART1.pdd", 7),
            ("ecust.dll", 7),
            ("camxpdd.pdd", 6),
            ("NOS", 6),
            ("EPBUSM.DLL", 1),
        ],
        "the pin functions: the UPP's names cover +0x00 to +0x10; +0x18 is reached and +0x1A and +0x1C named by \
         tables, none of them named, the two the connection-test lines the self-tests switch (the cellular \
         software's hw_st table); read-modify-written with halfwords; wider than the UPP8M's 0x14 to the last \
         register named",
        Ev::d(census!(
            "(its registers by code to +0x18, and table words at +0x1A and +0x1C) [C:fw]; its base the UPP8M's offset, ",
            "its extent to the last register named [D]"
        )),
    ),
    gap("TESTIF..CTSI", 0x0C14_F01E, 0x0C15_0000),
    row(
        "CTSI",
        0x0C15_0000,
        0x12E,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[
            ("NOS", 147),
            ("BC02_UART1.pdd", 47),
            ("eusbcc.dll", 8),
            ("cbus.dll", 7),
            ("ekern.exe", 6),
            ("camxpdd.pdd", 4),
            ("ekeyb.dll", 3),
            ("eusbc_ts.ldd", 2),
            ("ecust.dll", 1),
        ],
        "the 2G body's clocking, timing, sleep and interrupt block: seven mask set and clear pairs, the status \
         registers, the master masks, the OS timer",
        UPP_EXTENT,
    ),
    gap("CTSI..PUP", 0x0C15_012E, 0x0C15_0200),
    row(
        "PUP",
        0x0C15_0200,
        0x50,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[
            ("NOS", 63),
            ("BC02_UART1.pdd", 26),
            ("eusbcc.dll", 23),
            ("camxpdd.pdd", 22),
            ("ecust.dll", 6),
            ("eusbc_ts.ldd", 5),
            ("lcd.ldd", 4),
            ("cbus.dll", 3),
            ("ekern.exe", 1),
            ("BC02.ldd", 1),
        ],
        "the GenIO pins (two banks of 16 in the cellular software's pin table) and the MBUS USART",
        UPP_EXTENT,
    ),
    gap("PUP..CODER", 0x0C15_0250, 0x0C15_0300),
    unreached(
        "CODER",
        0x0C15_0300,
        0xC,
        NameBasis::Tiku,
        "the burst coder at the UPP's offset: no code reaches it; on the UPP the DSP's",
    ),
    gap("CODER..UIF", 0x0C15_030C, 0x0C15_0400),
    row(
        "UIF",
        0x0C15_0400,
        0x42,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[("ekeyb.dll", 38), ("cbus.dll", 17), ("camxpdd.pdd", 3), ("NOS", 1)],
        "the keyboard ports P0 and P1 and the CBUS master (DLR, AR, hDR, LDR)",
        UPP_EXTENT,
    ),
    gap("UIF..ACCIF", 0x0C15_0442, 0x0C15_0500),
    row(
        "ACCIF",
        0x0C15_0500,
        0x8E,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[("NOS", 43), ("BC02_UART1.pdd", 21), ("ekern.exe", 16)],
        "the accessory interface's three ports: F (FBUS), RB, and L (the Bluetooth chip's UART); RB's data register \
         DMA requests 6 and 8's",
        UPP_EXTENT,
    ),
    gap("ACCIF..RXMODEM", 0x0C15_058E, 0x0C15_0600),
    unreached(
        "RXMODEM",
        0x0C15_0600,
        0x16,
        NameBasis::Tiku,
        "the receive modem at TIKU's offset for it (the UPP8M's table names this offset SCU by elimination): no code \
         reaches it; on the UPP the DSP's",
    ),
    gap("RXMODEM..SCU", 0x0C15_0616, 0x0C15_0700),
    unreached(
        "SCU",
        0x0C15_0700,
        0x16,
        NameBasis::Tiku,
        "the sequencer at TIKU's offset for it: no code reaches it; on the UPP the DSP's",
    ),
    gap("SCU..SIMIF", 0x0C15_0716, 0x0C15_0800),
    row(
        "SIMIF",
        0x0C15_0800,
        0x16,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[("NOS", 38)],
        "the SIM interface",
        UPP_EXTENT,
    ),
    gap("SIMIF..MFI", 0x0C15_0816, 0x0C15_0900),
    unreached(
        "MFI",
        0x0C15_0900,
        0x5C,
        NameBasis::Tiku,
        "the modem front end at the UPP's offset: no code reaches it; on the UPP the DSP's",
    ),
    gap("MFI..BODYIF", 0x0C15_095C, 0x0C15_0A00),
    unreached(
        "BODYIF",
        0x0C15_0A00,
        0x2,
        NameBasis::Tiku,
        "the body interface (TIKU's BIF) at the UPP's offset: no code reaches it",
    ),
    gap("BODYIF..GPRSCIP", 0x0C15_0A02, 0x0C15_0B00),
    row(
        "GPRSCIP",
        0x0C15_0B00,
        0x12,
        Kind::Block,
        NameBasis::Tiku,
        W16,
        &[("NOS", 16)],
        "the GPRS cipher: TIKU's eight names fit +0x00 to +0x0E; +0x10 is read and has none",
        UPP_EXTENT,
    ),
    gap("GPRSCIP..", 0x0C15_0B12, 0x0C20_0000),
    row(
        "TRACE",
        0x0D00_0000,
        0x0100_0000,
        Kind::Window,
        NameBasis::Use,
        W8 | W16 | W32,
        &[("NOS", 788), ("ekern.exe", 15)],
        "the trace window: stores only, at 64 KiB per port (ports 0 and 1 the cellular software's, 0xE0 on the \
         kernel's text, 0xFD a marker); never read",
        Ev::c(concat!(
            census!("(803 store sites, none a load) [C:fw]; "),
            "the map's row, 16 MiB"
        )),
    ),
];

/// A register code reaches that no table names.
#[derive(Clone, Copy, Debug)]
pub struct Unnamed {
    /// Where it sits.
    pub at: u32,
    /// The row it lies in.
    pub block: &'static str,
    /// The access widths code uses.
    pub widths: u8,
    /// The units that reach it, each with its distinct sites.
    pub reach: &'static [(&'static str, u16)],
    /// How code uses it, with the census's evidence.
    pub used: Fact<&'static str>,
    /// Its name: not known, and why.
    pub name: Fact<&'static str>,
}

/// The four registers code reaches that neither TIKU's rows nor the UPP's name \[U\].
pub const UNNAMED: [Unnamed; 4] = [
    Unnamed {
        at: 0x0600_0000,
        block: "USB",
        widths: W8,
        reach: &[("eusbcc.dll", 136), ("eusbc_ts.ldd", 2)],
        used: Fact::c(
            "read and written with bytes: the data port",
            census!("(69 reads and 69 writes at the chip's A0-low port) [C:fw]"),
        ),
        name: Fact::Unknown("the controller's own port names are not read: no datasheet of the part is read"),
    },
    Unnamed {
        at: 0x0602_0000,
        block: "USB",
        widths: W8,
        reach: &[("eusbcc.dll", 9), ("eusbc_ts.ldd", 2)],
        used: Fact::c(
            "written with bytes: the command port",
            census!("(writes only at the chip's A0-high port, A0 on address line 16) [C:fw]"),
        ),
        name: Fact::Unknown("the controller's own port names are not read: no datasheet of the part is read"),
    },
    Unnamed {
        at: 0x0C14_F018,
        block: "TESTIF",
        widths: W16,
        reach: &[("camxpdd.pdd", 2), ("lcd.ldd", 2), ("NOS", 1)],
        used: Fact::c(
            "read-modify-written with halfwords, pin-function style",
            census!("(TESTIF +0x18, set and clear masks from three units) [C:fw]"),
        ),
        name: Fact::Unknown("the UPP's names of TESTIF end at +0x10, and TIKU's rows name none here"),
    },
    Unnamed {
        at: 0x0C15_0B10,
        block: "GPRSCIP",
        widths: W16,
        reach: &[("NOS", 1)],
        used: Fact::c(
            "read with a halfword",
            census!("(GPRSCIP +0x10, one read by the cellular software) [C:fw]"),
        ),
        name: Fact::Unknown("TIKU's eight names of GPRSCIP end at +0x0E"),
    },
];

/// A block whose interrupt sources the kernel names but whose registers no code of the build reaches: declared, with
/// no place.
#[derive(Clone, Copy, Debug)]
pub struct Unplaced {
    /// Its name.
    pub name: &'static str,
    /// What it is.
    pub what: &'static str,
    /// Why it has no place, with the evidence.
    pub ev: Ev,
}

/// The evidence of an unplaced block.
const UNPLACED_EV: Ev = Ev::c(census!(
    "(the kernel names the block's interrupt sources; no code reaches the PDA page's spans +0x280-+0x2FF, ",
    "+0x500-+0x5FF, +0x628-+0x9FF, +0xAC0-+0xBFF or +0xC1C-+0xFFF, where it may lie) [C:fw negative]"
));

/// The blocks the kernel names by their interrupt sources and no code of the build places.
pub const UNPLACED: [Unplaced; 4] = [
    Unplaced {
        name: "IR4M",
        what: "the fast infrared block: five sources; a board's infrared is slow, ACCIF's alone",
        ev: UNPLACED_EV,
    },
    Unplaced {
        name: "PIPO",
        what: "three sources",
        ev: UNPLACED_EV,
    },
    Unplaced {
        name: "WBCDMA",
        what: "a status source",
        ev: UNPLACED_EV,
    },
    Unplaced {
        name: "RTC",
        what: "a status source",
        ev: UNPLACED_EV,
    },
];

/// The rows of the fitted board, in device id order. NOR windows take their addresses and lengths from the
/// board's flash banks. Where those windows match the reference map, keep its evidence and text in full.
/// Otherwise the four chip selects have their own uses (the last can carry a NOR instead of USB).
pub fn blocks_for(board: &crate::BoardFacts) -> impl Iterator<Item = Block> + '_ {
    let different = board.banks.iter().any(|bank| {
        !row_at(bank.base).is_some_and(|b| {
            b.kind == Kind::Memory
                && b.span()
                    == Some(Span {
                        base: bank.base,
                        size: bank.bytes,
                    })
        })
    });
    BLOCKS.iter().copied().map(move |b| {
        if !different {
            return b;
        }
        let name = match b.name {
            "NOR.CS0" | "NOR.CS1" | "NOR.CS2" => b.name,
            "USB" => "NOR.CS3",
            _ => return b,
        };
        let Some(bank) = board
            .banks
            .iter()
            .find(|bank| b.span().is_some_and(|s| s.base == bank.base))
        else {
            return b;
        };
        row(
            name,
            bank.base,
            bank.bytes,
            Kind::Memory,
            NameBasis::Use,
            ALL,
            &[],
            "a NOR die on the board's flash bus, one die per chip select",
            Ev::d("ngfxe:board_facts (the flash bank's base and the fitted NOR die's capacity)"),
        )
    })
}

/// The reference map row `addr` lies in, or `None` off every row. See [`blocks_for`] for a fitted board.
#[must_use]
pub fn row_at(addr: u32) -> Option<&'static Block> {
    BLOCKS.iter().find(|b| b.span().is_some_and(|s| s.holds(addr)))
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// The boot code's memory map, the 17 rows of the retail build as `(base, size)`: nine flash rows (the fourth and
    /// fifth split at the ROM's root list, which moves by build and moves no span), the on-chip page, the trace window,
    /// C:'s die twice, the memory controller, the SDRAM, the PDA page and the USB controller's chip select \[C:fw: the
    /// map at `0x64C`, read on every 7610 build\].
    const BOOT_ROWS: [(u32, u32); 17] = [
        (0x0000_0000, 0xA000),
        (0x0000_A000, 0xF_6000),
        (0x0010_0000, 0x20_0000),
        (0x0030_0000, 0x9000),
        (0x0030_9000, 0xF_7000),
        (0x0040_0000, 0xC0_0000),
        (0x0200_0000, 0x10_0000),
        (0x0210_0000, 0xE0_0000),
        (0x02F0_0000, 0xC_0000),
        (0x0C00_0000, 0x20_0000),
        (0x0D00_0000, 0x100_0000),
        (0x0400_0000, 0x80_0000),
        (0x0400_0000, 0x80_0000),
        (0x0800_0000, 0x1000),
        (0x0A00_0000, 0x100_0000),
        (0x0C12_0000, 0x1000),
        (0x0600_0000, 0x4_0000),
    ];

    /// The rows by base, none overlapping another; every row's place known, its evidence citing the census or the
    /// unit; a catch-all reached by no code and every other row by some unit or a table; the names unique.
    #[test]
    fn the_rows_lie_apart_each_with_its_evidence() {
        let spans: Vec<(&str, Span)> = BLOCKS
            .iter()
            .map(|b| (b.name, b.span().unwrap_or_else(|| panic!("{}: a place", b.name))))
            .collect();
        for w in spans.windows(2) {
            let ((a, sa), (b, sb)) = (w[0], w[1]);
            assert!(sa.end() <= u64::from(sb.base), "{a} reaches {b}");
            assert!(sa.size > 0, "{a} is empty");
        }
        for b in BLOCKS {
            let Fact::Known(_, ev) = b.place else {
                panic!("{}: a known place", b.name)
            };
            assert!(ev.cite().names_source(), "{}: {}", b.name, ev.src());
            assert!(
                ev.src().contains("survey:wd2-") || ev.src().contains("survey:rh51-"), // not-a-model-name: the ids
                "{}: the census or the unit",
                b.name
            );
            assert!(!b.what.is_empty(), "{}", b.name);
            if b.kind == Kind::CatchAll {
                assert!(
                    b.reach.is_empty() && b.widths == 0,
                    "{}: no code reaches a catch-all",
                    b.name
                );
            }
            if b.basis == NameBasis::None && b.kind != Kind::CatchAll {
                assert!(!b.reach.is_empty(), "{}: an unnamed place code reaches", b.name);
            }
            for (unit, sites) in b.reach {
                assert!(!unit.is_empty() && *sites > 0, "{}", b.name);
            }
        }
        let mut names: Vec<&str> = BLOCKS.iter().map(|b| b.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), BLOCKS.len(), "every name once");
    }

    /// Every span of the boot code's memory map lies in the rows, byte for byte: no address of the map falls off the
    /// table.
    #[test]
    fn every_span_of_the_boot_map_is_covered() {
        for (base, size) in BOOT_ROWS {
            let end = u64::from(base) + u64::from(size);
            let mut at = u64::from(base);
            while at < end {
                let a = u32::try_from(at).expect("a 32-bit address");
                let b = row_at(a).unwrap_or_else(|| panic!("0x{a:08X} of the row at 0x{base:08X}: no row"));
                at = b.span().expect("a place").end();
            }
        }
        // the map's flash rows end at 0x02FBFFFF; the die's row runs to its end
        assert_eq!(row_at(0x02FC_0000).map(|b| b.name), Some("NOR.CS1"));
        assert_eq!(
            row_at(0x0100_0000).map(|b| b.name),
            None,
            "no row of the map between the dies"
        );
    }

    /// The DMA at `0x0C120300`, eight channels of `0x40`.
    #[test]
    fn the_dma_is_eight_channels_of_0x40() {
        let sdma = BLOCKS.iter().find(|b| b.name == "SDMA").expect("the DMA");
        assert_eq!(
            sdma.span(),
            Some(Span {
                base: 0x0C12_0300,
                size: 8 * 0x40
            })
        );
        assert_eq!((SDMA_BASE, SDMA_CHANNELS, SDMA_STRIDE), (0x0C12_0300, 8, 0x40));
        for ch in 0..SDMA_CHANNELS {
            assert_eq!(
                row_at(SDMA_BASE + ch * SDMA_STRIDE + 4).map(|b| b.name),
                Some("SDMA"),
                "{ch}"
            );
        }
    }

    /// The blocks no code reaches are declared catch-all blocks, each named, the 2G body's and the DSP side's at the
    /// UPP's offsets; the four blocks the kernel names and no code places are declared without a place.
    #[test]
    fn the_blocks_no_code_reaches_are_declared() {
        let named: Vec<&str> = BLOCKS
            .iter()
            .filter(|b| b.kind == Kind::CatchAll && b.basis != NameBasis::None)
            .map(|b| b.name)
            .collect();
        assert_eq!(
            named,
            [
                "RHEA", "DSPDMA", "DSPSIO", "EBUSC", "CODER", "RXMODEM", "SCU", "MFI", "BODYIF"
            ]
        );
        let unplaced: Vec<&str> = UNPLACED.iter().map(|u| u.name).collect();
        assert_eq!(unplaced, ["IR4M", "PIPO", "WBCDMA", "RTC"]);
        for u in UNPLACED {
            assert!(u.ev.cite().names_source() && !u.what.is_empty(), "{}", u.name);
        }
    }

    /// The four registers no table names: each in its row, used as the census read, its name unknown with why.
    #[test]
    fn the_unnamed_registers_are_unknown() {
        for u in UNNAMED {
            let b = row_at(u.at).unwrap_or_else(|| panic!("0x{:08X}: a row", u.at));
            assert_eq!(b.name, u.block, "0x{:08X}", u.at);
            assert!(
                matches!(u.name, Fact::Unknown(why) if !why.is_empty()),
                "0x{:08X}",
                u.at
            );
            assert!(u.used.ev().is_some_and(|ev| ev.cite().names_source()), "0x{:08X}", u.at);
            assert!(!u.reach.is_empty() && u.widths != 0, "0x{:08X}", u.at);
        }
    }

    /// The 2G body's and the DSP side's blocks sit at the UPP8M's offsets, `0x06140000` higher, each at least the
    /// UPP8M's size; TESTIF wider, to the last register the build names. The UPP8M's own BRAIN and its DMA (`CDMA`)
    /// are not this die's.
    #[test]
    fn the_borrowed_blocks_keep_the_upp8m_s_offsets() {
        for (base, size, name) in ngfxe_regs::upp8m::BLOCKS {
            if name == "BRAIN" || name == "CDMA" {
                continue;
            }
            let at = base + 0x0614_0000;
            let b = row_at(at).unwrap_or_else(|| panic!("{name}: a row at 0x{at:08X}"));
            let s = b.span().expect("a place");
            assert_eq!(s.base, at, "{name}: a row starts there ({})", b.name);
            let want = if name == "TESTIF" { 0x1E } else { size };
            assert_eq!(s.size, want, "{name} ({})", b.name);
        }
    }
}
