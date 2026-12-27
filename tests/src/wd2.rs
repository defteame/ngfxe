// SPDX-License-Identifier: MPL-2.0

//! The 7610 (WD2, `RH-51`) as its boot trials read it: its first build's installer, the boot code's places, the
//! NOR parts list it identifies its dies against, the registers it polls and the die's identity.
//!
//! Addresses are the boot code's (flash 0 of the first build's core, 4.0421.4, read with the MMU off) \[C:fw\].

#[cfg(feature = "wd2")]
pub mod cabled;
#[cfg(feature = "wd2")]
pub mod pc;
#[cfg(feature = "wd2")]
pub mod phone;
#[cfg(feature = "wd2")]
pub mod program;

/// The first build.
pub const BUILD: &str = "rh51-v4.0421.4";
/// The family's phones that the trials start again from a finished die: each one's build and its marketing name.
pub const PHONES: [(&str, &str); 2] = [(BUILD, "7610"), ("nhl10-v5.53.0", "6600")];
/// The variant the measured unit runs, Russia's, which the trials from reset lay beside the core, so that what they
/// count holds against the unit's tables and trace \[C:hw: run E0006\]. The build's reference variant is Euro-A's.
pub const UNIT_VARIANT: &str = "RH51PE404214.26";
/// The die the trials run the node on from reset: the WD2 procedure's lay alone (`dct4_wd2::lay`), the core and the
/// unit's variant ([`UNIT_VARIANT`]) laid into the boot slot, both of Nokia's ROM digests matching \[C:run: `dct4-wd2`
/// r1's die\].
pub const LAID_DIE: &str = "686185555ec1d8c9a2a76f97e7337da80794a5d54cf4e949c0d136d5e69e32cd";
/// Its EA 1.0 installer, under the firmware root.
pub const INSTALLER: &str = "7610 RH-51/RH-51_dp_EA_v_1_0_MCU4_0421_4-Jun03-115058.exe";

/// The reset vector: the boot code runs from flash 0, with no boot stage before it \[C:fw\].
pub const ENTRY: u32 = 0;
/// Supervisor mode, IRQ and FIQ masked, ARM state: the core out of reset.
pub const CPSR_AT_RESET: u32 = 0xD3;

/// The die's main id register: TI, ARMv4T, part `0x915`, revision 2 \[C:hw: `MRC` on a retail RH-51\].
pub const MIDR: u32 = 0x5402_9152;
/// The die's cache type register \[C:hw\].
pub const CTR: u32 = 0x0510_9149;

/// The on-chip RAM the boot copies its flash routines into (`0x5E68`, `0x63EC`): the system RAM block, `0x800`
/// bytes \[C:fw: the census reaches nothing past `0x0C0047FF`\].
pub const SRAM: (u32, u32) = (0x0C00_4000, 0x800);

/// `TC_ctrl`, the memory controller's control word: written `0x7037F800` at the cold set-up (`0x794`), read back
/// before each of the first two clock changes, which hang while its bit 11 is clear (`0x3F88`, `0x4020`) \[C:fw\].
pub const TC_CTRL: u32 = 0x0800_0000;
/// MCUPLL's control word: written by the PLL set-up (`0x40AC`), which then polls its bit 0, the lock, until it reads
/// one \[C:fw\].
pub const MCUPLL: u32 = 0x0C14_9000;
/// MCUPLL's lock bit.
pub const MCUPLL_LOCK: u32 = 1;
/// The system controller's clock status word (its `+0x20`): the clock switch waits for bit 26 after a request at
/// `+0x04` (`0x4000`) and for bit 27 after the PLL's (`0x40E4`) \[C:fw\].
pub const CLOCK_STATUS: u32 = 0x0C12_0020;
/// The two bits the clock switch waits for.
pub const CLOCK_STATUS_READY: u32 = (1 << 26) | (1 << 27);
/// UIF's CBUS address register (`UIFCBAR`, the halfword at its `+0x22`): a CBUS transfer to the UEM writes it with a
/// start bit, then waits for its bit 10, READY (`0x3E38`) \[C:fw\].
pub const CBUS_CBAR: u32 = 0x0C15_0422;
/// `UIFCBAR`'s READY bit.
pub const CBUS_READY: u32 = 1 << 10;
/// UIF's CBUS length register (`UIFCBDLR`, the halfword at its `+0x20`), which a transfer writes before its address
/// \[C:fw\].
pub const CBUS_CBDLR: u32 = 0x0C15_0420;
/// `UIFCBAR`'s start bits as the UPP's CBUS master takes them: bit 8 starts a read, bit 9 a write \[C: `ngfxe-ip-upp`'s
/// `uif/cbus.rs`\].
pub const CBUS_START_BITS: u32 = 0x300;
/// DIF, the display port: `INIT1` at `+0`, `INIT2` at `+4`, the FIFO at `+8` \[D: `ngfxe-ip-wd2`'s `dif.rs`\].
pub const DIF: u32 = 0x0C12_1200;
/// DIF's `INIT2`, the display port's control word: the display start writes it 2, then 1, and waits for its bit 2,
/// the FIFO drained, after its words (`0x77D0`) \[C:fw\].
pub const DIF_INIT2: u32 = DIF + 4;
/// `INIT2`'s drained bit.
pub const DIF_DRAINED: u32 = 1 << 2;
/// DSPMIF's id register (`DMIFIDR`, its `+0`): the die id, read as a word by `0x5C34`, whose bit 0 picks the PLL's
/// setting \[C:fw\].
pub const DSPMIF_ID: u32 = 0x0C14_B000;
/// The die id taken for the 7610's v3.2E die: `0x1081`, UPP_WD2 v3.1 in Phoenix's die-id table, the only v3 id the
/// 7610's containers accept \[S: the table's last WD2 entry; no unit's id is read\].
pub const DIE_ID: u32 = 0x1081;

/// Where the boot code's NOR parts list lies: 16-byte rows walked by `0x6004`, an all-zero row last \[C:fw\].
pub const PARTS_AT: u32 = 0x785C;

/// One row of the boot code's NOR parts list. The identification (`0x6150`) reads a part's words 0 and 1 in Intel's
/// read-identifier mode, then, with no match, words 0, 1, `0x0E`, `0x0F` and 3 in AMD's autoselect; a row matches when
/// each of its fields is zero or equal to the word read \[C:fw\].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NorPart {
    /// The manufacturer (word 0).
    pub mfr: u16,
    /// The device (word 1).
    pub dev: u16,
    /// The extended device id (autoselect words `0x0E` and `0x0F`); zero for any.
    pub ext: [u16; 2],
    /// Autoselect word 3; zero for any.
    pub word3: u16,
    /// The part's type, which the flash timing table (`0x796C`) is looked up by.
    pub kind: u32,
}

const fn part(mfr: u16, dev: u16, ext: [u16; 2], word3: u16, kind: u32) -> NorPart {
    NorPart {
        mfr,
        dev,
        ext,
        word3,
        kind,
    }
}

/// Spansion's S29NS064J, as its data sheet gives its ids: manufacturer `0001`, then the device id's three words `277E`,
/// `2702` and `2700`, the last two at autoselect words `0x0E` and `0x0F` \[D: Spansion's data sheet "S29NS-J, 128
/// Megabit (8 M x 16-Bit), 64 Megabit (4 M x 16-Bit), 32 Megabit (2 M x 16-Bit), and 16 Megabit (1 M x 16 Bit), 110 nm
/// CMOS 1.8-Volt only Simultaneous Read/Write, Burst Mode Flash Memories", publication S29NS-J_00, revision A,
/// eleventh amendment (7 February 2007), table 8.11 "Autoselect Device ID"\]. Its word 3, the revision id, is
/// "TBD, based on Nokia spec" there. The list's row compares none. The boot's list holds it as type `0xF`.
pub const S29NS064J: (u16, u16, [u16; 2]) = (0x0001, 0x277E, [0x2702, 0x2700]);

/// The boot code's NOR parts list in walk order, the terminator apart: 16 rows, 15 (manufacturer, device) pairs of
/// four makers (AMD/Spansion `0x0001`, Intel `0x0089`, Samsung `0x00EC`, ST `0x0020`) \[C:fw: 4.0421.4's list at
/// [`PARTS_AT`]\]. A trial's die answers a row as it stands here, its extended id too where the row compares one: the
/// dies are the trials' fixtures, not parts of a board.
pub const PARTS: [NorPart; 16] = [
    part(0x0001, 0x22D1, [0, 0], 0, 0x3),
    // the next five rows' extended ids: what the boot accepts [C:fw]; as real parts, no published part found [U]
    part(0x0001, 0x247E, [0x2424, 0x2400], 0x20, 0x9),
    part(0x0001, 0x227E, [0x2202, 0x2200], 0x11, 0x0),
    part(0x0001, 0x227E, [0x2202, 0x2200], 0x10, 0x1),
    part(0x0001, 0x257E, [0x2502, 0x2500], 0x40, 0x2),
    part(0x0001, 0x267E, [0x2602, 0x2600], 0x110, 0xA),
    // S29NS064J's published ids, [`S29NS064J`] [D]
    part(0x0001, 0x277E, [0x2702, 0x2700], 0, 0xF),
    part(0x0089, 0x8872, [0, 0], 0, 0x6),
    part(0x0089, 0x8874, [0, 0], 0, 0x4),
    part(0x0089, 0x8876, [0, 0], 0, 0x5),
    part(0x00EC, 0x22F0, [0, 0], 0, 0x8),
    part(0x00EC, 0x22F8, [0, 0], 0, 0xD),
    part(0x00EC, 0x22FA, [0, 0], 0, 0xE),
    part(0x0020, 0x00A4, [0, 0], 0, 0x7),
    part(0x0020, 0x88C0, [0, 0], 0, 0xB),
    part(0x0020, 0x88BE, [0, 0], 0, 0xC),
];

/// What the lookup (`0x6004`) returns for a part no row matches \[C:fw\].
pub const NO_PART: u32 = 0x10;

/// The types the flash timing table (`0x796C`) holds, the same in both die classes: Spansion's `0x257E`, `0x267E` and
/// `0x277E` take `FLASH_config` `0x10202026`, Samsung's three `0x20202136`. A die of any other type ends in the loop at
/// `0x6378` \[C:fw\].
pub const TIMED: [u32; 6] = [0x2, 0xA, 0xF, 0x8, 0xD, 0xE];

/// The return from the SDRAM probe (`0x2C48`) in the search for the first RAM row of the boot memory map (`0x2BAC`),
/// the probe's result in r0: zero for a RAM that failed, else the row's width class \[C:fw\].
pub const SDRAM_PROBED: u32 = 0x2BE4;

/// The return from a chip select's identification in the loop over chip selects 0 to 2 (`0x6200`), the type in r0.
pub const IDENTIFIED: u32 = 0x6238;
/// The loop a part no row matches ends in, bit 3 of the flag byte `0x0C0047FD` set.
pub const UNKNOWN_PART: u32 = 0x6258;
/// The loop a part of a type the timing table lacks ends in.
pub const UNTIMED_PART: u32 = 0x6378;

/// The write that turns the MMU on \[C:fw\].
pub const MMU_ON: u32 = 0x3664;

/// The power-on check (`0x393C`, run at its virtual address `0x5000393C`): its first CBUS transfer, the write to the
/// UEM's A/D converter (device 1, register `0x19`, data `0x6800`), in WD2's form: the length register `0x8F`, whose bit
/// 7 alone marks the write, then the address register `0x239`, its start bit 9 set \[C:fw\]. (UIFCBDLR, UIFCBAR, the
/// data.)
pub const CBUS_ADC: (u16, u16, u16) = (0x8F, 0x239, 0x6800);
/// The store that starts that transfer: the address register's write in the CBUS routine at virtual `0x50003E7C`
/// (`0x3E7C` in flash) \[C:fw\]. It is the boot's first CBUS transfer with a start bit, the first point of its run
/// that needs WD2's CBUS form.
pub const CBUS_START: u32 = 0x5000_3E88;

/// The routine that checks one ROM digest at its virtual address (`0x3A9C`): MD5 over the entry's range read through
/// the MMU, the result at on-chip RAM `0x0C004748`, compared with the stored digest \[C:fw\].
pub const DIGEST_CHECK: u32 = 0x5000_3A9C;
/// The endless loop a digest that does not match ends in (`0x3A94`) \[C:fw\].
pub const DIGEST_HANG: u32 = 0x5000_3A94;
/// The instruction after the boot's second digest check returns (`0x3DF0`, after entry 0's at `0x3DEC`; entry 1's is
/// at `0x3DE0`), at its virtual address: the run past the digests \[C:fw\].
pub const DIGESTS_DONE: u32 = 0x5000_3DF0;
/// The on-chip RAM the digest routine leaves its last MD5 in (`0x58004748` at its virtual address) \[C:fw\].
pub const DIGEST_RESULT: u32 = 0x0C00_4748;
/// The super page's field the power-on check's outcome lands in (`0x39DC`): 1 when the boot's handler found the power
/// key held, 0 otherwise \[C:fw\]; read at its virtual address.
pub const OUTCOME: u32 = 0x4000_101C;
/// The cellular software's view of flash `0` to `0x4FFFFF`, five sections from this virtual address, which the boot
/// maps before it hands over (`0x3B3C`) \[C:fw\].
pub const NOS_VIEW: u32 = 0x5280_0000;

/// The coprocessor operations the boot makes from the MMU's start to that transfer, in order: (a write, CRn, CRm,
/// opcode 2) \[C:run\]. Each is answered as the TI925T's model in `ngfxe-cpu-arm` (`cp/ti925t.rs`) documents it, or
/// declared there:
///
/// - c1 read, then written with its V bit clear (`0x3D8C`): the exception vectors low; M, A, S and R as they were, so
///   no regime lag;
/// - `c7, c10, 0` and `c7, c10, 4` (`0x3B24`): TI's D-cache clean and the write buffer's drain, which a model without
///   caches takes as no-ops;
/// - `c8, c6, 0`: the data TLB invalidated, after the boot rewrites the first-level entry it borrowed for the switch
///   (megabyte 0) through the directory's alias at virtual `0x41000000`. The model's one TLB empties whole, where the
///   part's instruction TLB would keep its entries: declared, and no instruction is fetched through megabyte 0 after
///   the MMU's start, the two after its write being fetched before it.
pub const CP15_AFTER_MMU: [(bool, u8, u8, u8); 5] = [
    (false, 1, 0, 0),
    (true, 1, 0, 0),
    (true, 7, 10, 0),
    (true, 7, 10, 4),
    (true, 8, 6, 0),
];

/// The boot's register writes from the MMU's start to the power-on check's CBUS transfer, in order: (size, physical
/// address, value) \[C:run\]. The CBUS write `0x379C` makes to the UEM's register `0x1B` (device 1: UIFCBAR `0x3B`; its
/// shadow's value with bit 3 set), with no start bit, as the two early ones, a write started by its data's store in
/// WD2's form; then the power-on check's length and address.
pub const WRITES_AFTER_MMU: [(u8, u32, u32); 5] = [
    (2, 0x0C15_0420, 0xF),
    (2, 0x0C15_0422, 0x3B),
    (2, 0x0C15_0426, 0x29),
    (2, 0x0C15_0420, 0x8F),
    (2, 0x0C15_0422, 0x239),
];

/// The TLB's work from reset to the power-on check's CBUS transfer: first-level walks, second-level walks, entries
/// filled, emptyings whole and single-entry invalidations \[C:run\]. The same on the core alone and on the node.
pub const TLB_TO_CBUS: [u64; 5] = [12, 7, 12, 2, 0];

/// The boot's register writes from reset to the MMU on, the display port's apart, in order: (size, address)
/// \[C:run: `wd2_mcu_boot`\]. Values are not kept: the test bus's registers read zero, so where the boot reads a
/// register, changes it and writes it back, the value is the bus's, not the phone's.
pub const BOOT_WRITES: [(u8, u32); 82] = [
    // the cold set-up (`0x794`): `TC_ctrl`, `SDRAM_cfg`, `SDRAM_mode`, `FLASH_config` of chip selects 0 to 3; UIF
    (4, 0x0800_0000),
    (4, 0x0800_0004),
    (4, 0x0800_0008),
    (4, 0x0800_0010),
    (4, 0x0800_0014),
    (4, 0x0800_0018),
    (4, 0x0800_001C),
    (2, 0x0C15_0004),
    // the first clock change (`0x3FD4`): the SDRAM's commands, the request at the system controller's `+0x04`
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0C12_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    // the clock switch (`0x3F08`): `TC_ctrl`, `SDRAM_cfg`, `SDRAM_mode`, the system controller's `+0x08` twice
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0000),
    (4, 0x0800_0004),
    (4, 0x0800_0008),
    (4, 0x0C12_0008),
    (4, 0x0C12_0008),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    // the SDRAM's set-up (`0x419C`): its commands, `SDRAM_cfg`, `SDRAM_mode`
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0008),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    // the system controller's `+0x18`, `+0x14`, `+0x38`, `+0x34` (`0x4140`)
    (4, 0x0C12_0018),
    (4, 0x0C12_0014),
    (4, 0x0C12_0038),
    (4, 0x0C12_0034),
    (4, 0x0C12_0034),
    // the flash timing (`0x63A8`): `FLASH_config` of chip selects 3 to 0
    (4, 0x0800_001C),
    (4, 0x0800_0018),
    (4, 0x0800_0014),
    (4, 0x0800_0010),
    // the PLL (`0x4060`): the SDRAM's commands, MCUPLL, the switch to it at the system controller's `+0x04`; the SDRAM's
    // set-up again (`0x41F4`)
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0C14_9000),
    (4, 0x0C12_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    (4, 0x0800_0004),
    // each die set to burst (`0x5D34`, its command from the on-chip RAM): `FLASH_config` of chip selects 0 to 2, before,
    // during and after
    (4, 0x0800_0010),
    (4, 0x0800_0010),
    (4, 0x0800_0010),
    (4, 0x0800_0014),
    (4, 0x0800_0014),
    (4, 0x0800_0014),
    (4, 0x0800_0018),
    (4, 0x0800_0018),
    (4, 0x0800_0018),
    // the display's start (`0x6C78`, `0x6CB8`), around its waits
    (2, 0x0C14_F008),
    (2, 0x0C15_020E),
    (2, 0x0C14_F010),
    (2, 0x0C15_0204),
    (2, 0x0C15_0202),
    (2, 0x0C15_0204),
    (2, 0x0C14_F008),
    (2, 0x0C15_020E),
    (2, 0x0C14_F010),
    (2, 0x0C15_0202),
    // UIF (`0x42DC`), then two CBUS transfers to the UEM (`0x3E38`)
    (2, 0x0C15_020E),
    (2, 0x0C15_0204),
    (2, 0x0C15_0212),
    (2, 0x0C15_0034),
    (2, 0x0C15_0034),
    (2, 0x0C15_0420),
    (2, 0x0C15_0422),
    (2, 0x0C15_0426),
    (2, 0x0C15_0420),
    (2, 0x0C15_0422),
    (2, 0x0C15_0426),
    // `0x0C14F00A`, then the GPIO (`0x4338`)
    (2, 0x0C14_F00A),
    (4, 0x0C12_0C14),
    (4, 0x0C12_0C10),
    (4, 0x0C12_0C18),
];

/// The screen: the panel's glass, columns by rows \[C:fw: the boot fills 176 by 208\].
pub const SCREEN: (u16, u16) = (176, 208);
/// S60's frame buffer in the SDRAM, its first pixel: a hardware chunk at physical `0x0A100000` (virtual `0x5B1A2000`),
/// its 32-byte header first, then 176 by 208 RGB565 halfwords, little-endian \[C:run: the RAM of sessions on the pinned
/// die, read at 0.5 to 16 G node ticks\].
pub const SCREEN_BUFFER: u32 = 0x0A10_0020;
/// S60's frame buffer on each of [`PHONES`], its first pixel: the 6600's lies in a chunk of its own too, at physical
/// `0x0A097000`, its header first \[C:run: the RAM of a kept session on the pinned die, found by the glass's rows\].
pub const SCREEN_BUFFERS: [u32; 2] = [SCREEN_BUFFER, 0x0A09_7020];
/// The screen's RGB888 SHA-256 at the session's end: the start-up note on white \[C:run: `wd2_boot`\].
pub const SCREEN_SHA256: &str = "bd7cf8b0d7ee7f7d092e783982c23b03c66600133721e6bed02084a94cfa2cda";
/// S60's first question at the die's first start, the session's frame as its RGB888 SHA-256: "Time:", 09:00 am. It
/// stands by 580 M steps \[C:run: the first build's die under the WD2 node's behaviour 31, no cell on the air\]. The
/// trials that walk S60's views wait for it, and for the two after it, before their keys.
pub const TIME_ASKED_SHA256: &str = "cc96ec3c57307816627d87eac9f24636d46a5e54b3eef59a64ef816c91dbe035";
/// Its second question, after the first's OK: "Date:", 01/01/2004 \[C:run: as [`TIME_ASKED_SHA256`]\].
pub const DATE_ASKED_SHA256: &str = "64dbb004a951ff0b8cc0c51674e50e59e5eccadb3f579c76e0a9bcf7a4070f19";
/// The two questions, the time and the date, of each of [`PHONES`] with a cell on the air. The 6600's stand by 726 M and
/// 789 M steps, each half a second old, the first's OK at 740 M \[C:run: `nhl10-v5.53.0`'s die under the WD2 node's
/// behaviour 35\].
pub const ASKED_SHA256: [[&str; 2]; 2] = [
    [TIME_ASKED_SHA256, DATE_ASKED_SHA256],
    [
        "63e2abbf3ceaad0a8ca66f34e97116e1f37bb99f94ade6d309c709c0cbf7bf99",
        "f47f7e2e0b4bdb46c25d7f52d61d7fe9749fe5cfd622e285982273c20cca9840",
    ],
];
/// The idle screen after the second's OK: the wallpaper, the clock at 9:00, Th 01/01/2004 \[C:run: as
/// [`TIME_ASKED_SHA256`]\].
pub const IDLE_SHA256: &str = "cc0ed1240a86aae3a95b50a1e072ee84bb75cfef81987e3e59c8110a98bb16ab";
/// The panel's commands at the session's end, and those of them declared (`0x24`, `0xD0`) \[C:run: `wd2_boot`\].
pub const SCREEN_COMMANDS: (u64, u64) = (133, 4);
/// The display transfers the DMA moved by the session's end, by channel \[C:run: `wd2_boot`\].
pub const SCREEN_TRANSFERS: [u64; 8] = [0, 35, 0, 0, 0, 0, 0, 0];

/// The display port's accesses on the way, by register (`INIT1`, `INIT2`, the FIFO): (writes, reads) \[C:run\].
pub const BOOT_DIF: [(u32, u32); 3] = [(70, 224), (36, 18_305), (18_326, 4)];
/// The FIFO's longest run of white words, one frame: 176 by 208 pixels at 16 bits \[C:run\].
pub const BOOT_FRAME: u32 = 176 * 208 / 2;

/// Where the boot writes its page directory, in the SDRAM \[C:run\].
pub const TTB: u32 = 0x0A12_4000;
/// The directory's first-level entries by kind as the MMU is turned on: fault, coarse, section, fine \[C:run\].
pub const FIRST_LEVEL: [u32; 4] = [4022, 12, 62, 0];
/// The entries of its coarse tables by kind: fault, large, small, tiny \[C:run\].
pub const SECOND_LEVEL: [u32; 4] = [2298, 0, 774, 0];

/// The instructions the node runs from reset to the write that turns the MMU on, the core driven over its fabric with
/// the node's time kept by the instructions \[C:run: `wd2_boot`\]. More than the core-alone trial's: the PLL's model
/// locks after its settle time, where the test bus's stand-in read locked at once, and the boot's two early CBUS
/// writes reach the power chip in WD2's form, the boot polling READY through their bits, where the test bus's READY
/// read set at once.
pub const NODE_STEPS: u64 = 46_299_305;
/// The instructions the node runs from reset to the store that starts the power-on check's CBUS transfer \[C:run:
/// `wd2_boot`\]: 2,409 after the MMU's start, where the core alone runs 433: the write `0x379C` makes to the UEM's
/// register `0x1B` takes its 16 bits' time on the node.
pub const NODE_STEPS_TO_CBUS: u64 = 46_301_714;

/// The boot's register writes from reset to the MMU on, the display port's apart, as the node's models answer:
/// (size, address, value) \[C:run: `wd2_boot`\]. Their addresses are [`BOOT_WRITES`]; where the boot reads a register,
/// changes it and writes it back, the value is the model's: PUP's `PUPGENIODCR1` at the UIF's set-up (`0x42DC`) reads
/// back the display's start's bit 4, so its write is `0x90`; the GPIO's `DATADIR` (`0x4340`) reads its reset value,
/// every line an input, and is written back as read.
pub const NODE_WRITES: [(u8, u32, u32); 82] = [
    (4, 0x0800_0000, 0x7037_F800),
    (4, 0x0800_0004, 0x7618_0409),
    (4, 0x0800_0008, 0x37),
    (4, 0x0800_0010, 0x2020_2112),
    (4, 0x0800_0014, 0x2020_2112),
    (4, 0x0800_0018, 0x2020_2112),
    (4, 0x0800_001C, 0x2020_2112),
    (2, 0x0C15_0004, 0x80),
    (4, 0x0800_0004, 0x7618_0209),
    (4, 0x0800_0004, 0x7618_0249),
    (4, 0x0C12_0004, 0xC),
    (4, 0x0800_0004, 0x7618_0209),
    (4, 0x0800_0004, 0x7618_0C09),
    (4, 0x0800_0004, 0x7618_0209),
    (4, 0x0800_0004, 0x7618_0249),
    (4, 0x0800_0000, 0x7037_F800),
    (4, 0x0800_0004, 0x760B_0249),
    (4, 0x0800_0008, 0x27),
    (4, 0x0C12_0008, 0x1),
    (4, 0x0C12_0008, 0x2),
    (4, 0x0800_0004, 0x760B_0209),
    (4, 0x0800_0004, 0x760B_0C09),
    (4, 0x0800_0004, 0x760B_0209),
    (4, 0x0800_0004, 0x760B_0249),
    (4, 0x0800_0004, 0xDB00_06C9),
    (4, 0x0800_0008, 0x37),
    (4, 0x0800_0004, 0xDB00_0689),
    (4, 0x0800_0004, 0xDB00_0C89),
    (4, 0x0C12_0018, 0x180F_8000),
    (4, 0x0C12_0014, 0x0801_8000),
    (4, 0x0C12_0038, 0xC),
    (4, 0x0C12_0034, 0x8),
    (4, 0x0C12_0034, 0x3),
    (4, 0x0800_001C, 0x0110_0000),
    (4, 0x0800_0018, 0x2020_2136),
    (4, 0x0800_0014, 0x2020_2136),
    (4, 0x0800_0010, 0x2020_2136),
    (4, 0x0800_0004, 0xDB00_0289),
    (4, 0x0800_0004, 0xDB00_02C9),
    (4, 0x0C14_9000, 0x69F0),
    (4, 0x0C12_0004, 0x3),
    (4, 0x0800_0004, 0xDB00_0289),
    (4, 0x0800_0004, 0xDB00_0C89),
    (4, 0x0800_0004, 0xDB00_0289),
    (4, 0x0800_0004, 0xDB00_02C9),
    (4, 0x0800_0004, 0xDB3C_06C9),
    (4, 0x0800_0004, 0xDB3C_0689),
    (4, 0x0800_0004, 0xDB3C_0C89),
    (4, 0x0800_0010, 0x2020_2136),
    (4, 0x0800_0010, 0x2023_2136),
    (4, 0x0800_0010, 0x2023_2136),
    (4, 0x0800_0014, 0x2020_2136),
    (4, 0x0800_0014, 0x2023_2136),
    (4, 0x0800_0014, 0x2023_2136),
    (4, 0x0800_0018, 0x2020_2136),
    (4, 0x0800_0018, 0x2023_2136),
    (4, 0x0800_0018, 0x2023_2136),
    (2, 0x0C14_F008, 0x2),
    (2, 0x0C15_020E, 0x10),
    (2, 0x0C14_F010, 0x50),
    (2, 0x0C15_0204, 0x10),
    (2, 0x0C15_0202, 0x10),
    (2, 0x0C15_0204, 0x10),
    (2, 0x0C14_F008, 0x2),
    (2, 0x0C15_020E, 0x10),
    (2, 0x0C14_F010, 0x50),
    (2, 0x0C15_0202, 0x10),
    (2, 0x0C15_020E, 0x90),
    (2, 0x0C15_0204, 0x80),
    (2, 0x0C15_0212, 0x80),
    (2, 0x0C15_0034, 0x20),
    (2, 0x0C15_0034, 0x4),
    (2, 0x0C15_0420, 0x10),
    (2, 0x0C15_0422, 0x3B),
    (2, 0x0C15_0426, 0x61),
    (2, 0x0C15_0420, 0x8),
    (2, 0x0C15_0422, 0x2B),
    (2, 0x0C15_0426, 0x81),
    (2, 0x0C14_F00A, 0x0),
    (4, 0x0C12_0C14, 0xFFFF_FFFF),
    (4, 0x0C12_0C10, 0x6),
    (4, 0x0C12_0C18, 0x6),
];

/// The display port's accesses on the way on the node, by register (`INIT1`, `INIT2`, the FIFO): (writes, reads)
/// \[C:run: `wd2_boot`\]. Fewer than the core-alone trial's ([`BOOT_DIF`]) on `INIT1` and `INIT2`: the port's model
/// reads `INIT1` back as written, where the test bus read zero, so the boot's waits on it end at their first read; the
/// FIFO's are the same.
pub const NODE_DIF: [(u32, u32); 3] = [(56, 14), (8, 18_305), (18_326, 4)];

/// The memory controller's words on a retail unit running 4.0421.4, read through the kernel's debugger interface:
/// `TC_ctrl`, `SDRAM_cfg`, `SDRAM_mode`, `+0x0C`, `FLASH_config_0` to `3` \[C:hw\]. The boot code sets them; the
/// cellular software changes some later (`TC_ctrl` is `0x7037F800` after the boot's cold set-up \[C:fw\]).
pub const UNIT_TC: [u32; 8] = [
    0x7037_1040,
    0xDB3C_0589,
    0x0000_0037,
    0xDB3D_6FFF,
    0x2023_2136,
    0x0023_2136,
    0x0003_2136,
    0x0021_0012,
];

/// The table entries the MMU's walks read from reset to the power-on check's CBUS transfer, in order: (physical
/// address, entry) \[C:run\]. All after the MMU's start, the same on the core alone and on the node. The ROM's
/// megabyte at virtual `0x50000000` is a coarse table of small pages, the code's page (`0x50003000`) onto flash
/// `0x3000` with AP 00 (read-only under ROM protection); the stack's megabyte (`0x80300000`) a coarse table as well;
/// megabyte 0 the section the boot borrows for the switch (AP 00), then, after the data TLB's invalidation, the one it
/// writes through the directory's alias (AP 01); the on-chip RAM's and the registers' megabytes (`0x58000000` on)
/// sections; the super page's (`0x40001000`) and the directory's alias's (`0x41000000`, onto the directory itself)
/// small pages.
pub const WALKS_TO_CBUS: [(u32, u32); 19] = [
    // the code, the stack, megabyte 0, the on-chip RAM, the super page, the directory's alias
    (0x0A12_5400, 0x0A12_8C31),
    (0x0A12_8C0C, 0x0000_300E),
    (0x0A12_600C, 0x0A12_9431),
    (0x0A12_948C, 0x0AFF_F55E),
    (0x0A12_600C, 0x0A12_9431),
    (0x0A12_9488, 0x0AFF_E55E),
    (0x0A12_4000, 0x0000_002E),
    (0x0A12_5600, 0x0C00_0432),
    (0x0A12_5000, 0x0A12_8431),
    (0x0A12_8404, 0x0A12_255E),
    (0x0A12_5040, 0x0A12_8051),
    (0x0A12_8000, 0x0A12_4552),
    // after the data TLB's invalidation: the code, the stack, megabyte 0's new entry, the on-chip RAM, UIF's megabyte
    (0x0A12_5400, 0x0A12_8C31),
    (0x0A12_8C0C, 0x0000_300E),
    (0x0A12_600C, 0x0A12_9431),
    (0x0A12_9488, 0x0AFF_E55E),
    (0x0A12_4000, 0x0000_043E),
    (0x0A12_5600, 0x0C00_0432),
    (0x0A12_5604, 0x0C10_0432),
];

/// The instructions the node runs from reset to the boot's Timer0 interrupt, taken after that many \[C:run: `wd2_boot`\]:
/// the power-on check's wait of 21,000,000 counts at 30.875 MHz, 84 M instructions after it starts, in the middle of the
/// first digest.
pub const NODE_IRQ: u64 = 130_306_831;
/// The instructions from reset to the first digest check's first instruction, and to the instruction past the second:
/// 280,548,359 instructions, the interrupt's handler among them \[C:run: `wd2_boot`\].
pub const NODE_DIGESTS: (u64, u64) = (46_306_846, 326_855_205);
/// The instructions the node runs from reset to the kernel's entry \[C:run: `wd2_boot`\].
pub const NODE_STEPS_TO_KERNEL: u64 = 326_890_577;

/// The kernel's scheduler (`TheScheduler`) in its data, and its current-thread word at `+0xC0`: the reschedule routine
/// stores the thread it picks there, and the dispatcher then loads that thread's saved context from the thread's
/// `+0x124` \[C:fw: 4.0421.4's `0x50320B74`, its store at `0x50320C1C`, the dispatcher at `0x5031E108`; the IRQ path's
/// return through `0x5031EA70` and `0x5031EA84`\].
pub const SCHEDULER: u32 = 0x8000_1714;
/// The current-thread word.
pub const CURRENT_THREAD: u32 = SCHEDULER + 0xC0;
/// The reschedule routine's store of the thread it picks: the kernel's thread switch \[C:fw\].
pub const SWITCH_STORE: u32 = 0x5032_0C1C;
/// The kernel's initialisation (`0x50327DD4`) sets the current-thread word itself, twice, before its first switch: to a
/// thread record it builds on its stack (the store at `0x50327DEC`), then to the initial thread, the one that runs the
/// kernel's start (`0x50327E9C`) \[C:fw\].
pub const INIT_STORES: [u32; 2] = [0x5032_7DEC, 0x5032_7E9C];
/// The kernel's walk of the ROM header's extension list, calling each extension's entry (`0x50327CF4`), after its
/// variant's start (`0x50319AD0`) and before it returns to its server's loop, where its first wait lets the scheduler
/// switch \[C:fw\]: the kernel-side extensions start, the cellular software's included, before the first switch.
pub const EXTENSIONS_WALK: u32 = 0x5032_7CF4;
/// The kernel's tick: Timer0 in `MODE` 2, its `PERIOD` 482,421 counts, 15,625 us at 30.875 MHz \[C:fw: the kernel's
/// writes; D: report 2026-12-10 §4.2\].
pub const TICK_PERIOD: u32 = 0x75C75;
/// The instructions the node runs from reset to the kernel's first thread switch, its reschedule routine's store of a
/// new thread \[C:run: `wd2_boot`\]: 87,902,383 into the kernel's start, called from the cellular software's start; 50
/// more before the USB controller was modelled ([`KERNEL_CATCH`]). No TLB lockdown access comes before it: the cellular
/// software's pair at `0x528A3AC4`, which Unicorn's TI925T takes as a no-op where the core reads back its lockdown, is
/// not reached on the way, nor on to the node's stop \[C:run\].
pub const NODE_STEPS_TO_SWITCH: u64 = 414_792_960;
/// The thread the kernel switches to first, its reschedule routine's choice \[C:run: `wd2_boot`\].
pub const SWITCH_THREAD: u32 = 0x8030_9890;
/// Where a Thumb `BX PC` at a halfword address runs from reset to the kernel's first thread switch, in order, none in
/// the boot \[C:run: `wd2_boot`\]: the way into the ARM code of the two helpers around the cellular software's call of
/// the on-chip ROM's deciphering (row 6, from `0x528AE41A`), `0x528AE348` (cache and TLB maintenance, then the low
/// vectors) and `0x528AE3B0` (the high vectors again, then the maintenance) \[C:fw\]. ARMv4T leaves a branch into ARM
/// state at an address with bit 1 set UNPREDICTABLE; the core fetches the word below, as a pre-v6 core does, and the
/// firmware relies on it: the helpers' way back (`add r0, pc, #1` and `bx r0`) lands on the `pop {r0}` that balances
/// their `push {r0}` only from a word-aligned PC \[C:fw\]. Unicorn keeps bit 1 there, its PC the core's plus 2, and its
/// run then fails on an invalid instruction: the one difference the trial declares, the reference set back to the
/// core's registers after each.
pub const BX_PCS_TO_SWITCH: [u32; 3] = [0x528A_E35E, 0x528A_E3BE, 0x528A_E3E2];
/// The kernel's software interrupts (exec calls), IRQs and FIQs from its entry to its first thread switch, taken by
/// the core and the reference alike \[C:run: `wd2_boot`\]: the tick's and the 2G body's interrupts, the MDI's among
/// them, and the FIQs of the cellular software's FBUS port through the CTSI.
pub const EXCEPTIONS_TO_SWITCH: (u64, u64, u64) = (1079, 50, 7);
/// The calls of the on-chip ROM's declared entries from the kernel's entry to its first switch, in the order the node
/// declares them (`ngfxe_node_wd2::rom::ENTRIES`: the preparation, the deciphering, the status) \[C:run: `wd2_boot`\].
pub const ROM_CALLS_TO_SWITCH: [u64; 3] = [1, 1, 1];
/// The instructions the node ran from reset to where, past the switch without its DSP, the cellular software asked a
/// reset of the chip (its reset routine, reason `0x18`, DSP_STARTUP_FAILED) \[C:run: `wd2_boot` at behaviour 7\]: with
/// its DSP the trial runs past the switch to there, and finds the cellular software past its wait, no stop on the way.
pub const NODE_STEPS_TO_STOP: u64 = 1_015_201_214;
/// The EKIF task's line for the MTC server's state announcement, which carries NOS_READY \[C:fw: its dispatcher's case
/// for `0x15C0`, `MTC_STATE_INFO_IND`, whose action byte `0x0C` calls the variant's setter with 3, `0x52A420CC`\].
pub const NOS_READY_TEXT: &str = "EKIFTask_RecvMessage: MTC_STATE_INFO_IND";
/// The instruction its close followed \[C:run: `wd2_boot`\].
pub const NOS_READY_AT: u64 = 414_399_317;
/// The ISA tap's frame lines a session prints in its budget, the last at 206.1 M node ticks \[C:run: `wd2_boot`, behaviour
/// 31; the CLI on the laid die, 14 alike to 330 M\]. Under behaviour 30 there were 16, the last at 157.7 M: the same
/// lines in the same order, and two more, resource `0x09`'s indications (message `0xEF`) to the Symbian side's object
/// `0x52` at 107.7 M. Those come at that time whatever the build (two builds' runs, 107,692,793 and 107,692,635); the
/// object subscribed at 103.6 M then, and at 115.7 M now that its instructions take the ARM9TDMI's cycles, past them,
/// so they no longer cross \[C:run\]. The real 7610 may miss them too \[U\]: a game run on it took 2.38 times the guest
/// time it took under behaviour 30, whose instructions took one MCU clock each \[C:hw: run A-0559\], so the slower
/// start moves the Symbian side toward the phone's own. 92 before the radio and the SIM card were modelled, the trace
/// window's messages ([`SESSION_TRACE`]) the same.
pub const SESSION_ISA_LINES: usize = 14;
/// The trace window's messages a session's events carry in its budget, by port \[C:run: `wd2_boot`\].
pub const SESSION_TRACE: [(u8, u64); 5] = [(0x4C, 7), (0x60, 15), (0x6B, 3), (0xE0, 14), (0xEF, 4)];
/// The accessory server's port: its task's, `0x40` plus its id \[C:run: `wd2_boot`; C:fw: the port choice at
/// `0x529137A4` on 4.0421.4\].
pub const ACCESSORY_PORT: u8 = 0x4C;
/// The accessory server's text messages in a session's budget, with nothing plugged into the Pop-Port (the board's A/D
/// inputs): its connection timer started and run out, its check of the ACI pin, no accessory found, its mode sent; no
/// headset found and no hook read \[C:run: `wd2_boot`\].
pub const SESSION_ACCESSORY: [&str; 5] = [
    "ACC_MAIN: Start Connect timer.",
    "ACC_MAIN: THWK Connection timer expired.",
    "ACC_THWK: Check ACI pin",
    "ACC_THWK: Accessory disconnected.",
    "ACC_LOCAL: Sending ACC_MODE_CHANGED_IND:",
];
/// The ACI pin's reading as the accessory server traces it, the binary block after its check (`0x1C`, then the value
/// least significant byte first): the board's HeadInt with nothing plugged in \[C:run: `wd2_boot`; C:fw: the check at
/// `0x52A2999C` on 4.0421.4 traces its reading so\].
pub const ACI_READING: u16 = 0x03FF;
/// The cellular software's PERM server's PhoNet resource, the FBUS message type it answers \[C:fw: its dispatch at
/// `0x5297BB4C` on 4.0421.4 takes messages `0x2300` to `0x23F0`\].
pub const PN_PERM: u8 = 0x23;
/// A PC's read of the start-up reason, the permanent memory's record `0xD4`, sub-record 3, 2 bytes, as an FBUS
/// message's payload: the PC's header (`00 01 00`), the read, the record and sub-record big-endian, two bytes the
/// server does not read, the offset and the length big-endian \[C:fw: the read at `0x5297C3A0` takes them at the
/// message's bytes 2, 4, 8 and 12\].
pub const PERM_READ_REASON: [u8; 18] = [
    0x00, 0x01, 0x00, 0x04, 0x00, 0xD4, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02,
];
/// The permanent memory's "not found", the status `pmm_read` gives a record it does not hold \[C:fw: EKIF's read of the
/// start-up reason at `0x52A42054` prints its trace line on it\].
pub const PMM_NOT_FOUND: u8 = 0x11;
/// When a session's PC reads the start-up reason over FBUS: past the cellular software's NOS_READY and its first
/// answer that the record is not there (`0x60`'s line at 103 M node ticks, 96 M under behaviour 30) \[C:run:
/// `wd2_boot`\].
pub const FBUS_READ_AT: u64 = 150_000_000;
/// The phone's broadcast on its FBUS port at its start, as the PC end receives it: type `0xD0`, one byte \[C:run:
/// `wd2_boot`, at 85,859,584 node ticks under behaviour 31, 81,980,928 under behaviour 30\].
pub const FBUS_START: (u8, [u8; 1], u64) = (0xD0, [0x01], 85_859_584);
/// The PERM server's answer to the read, as the PC end receives it (its objects, the transaction, the answer's id, the
/// status, a pad), and its node tick \[C:run: `wd2_boot`, behaviour 31\].
pub const FBUS_NOT_FOUND: ([u8; 6], u64) = ([0x01, 0x1C, 0x00, 0x05, PMM_NOT_FOUND, 0x00], 150_161_152);
/// The cellular software's MTC server's PhoNet resource, the FBUS message type it answers \[C:run: `wd2_boot`\].
pub const PN_MTC: u8 = 0x15;
/// A PC's power-off request on PN_MTC as an FBUS message's payload: the PC's header, message `0x05`, two zeros, as the
/// UPP's factory sends it (`ngfxe_emu_factory::procedure::dct4::MTC_POWER_OFF`).
pub const MTC_POWER_OFF: [u8; 6] = [0x00, 0x01, 0x00, 0x05, 0x00, 0x00];
/// When a session's PC asks the phone to power off: past its read of the start-up reason, and past the Symbian side's
/// own reads of it at its start (`0x60`'s fourth line, at 208.7 M node ticks), after which it answers EKIF's stop with
/// its death rattle \[C:run: `wd2_boot`, behaviour 31\]. At 160 M, as under behaviour 30 (those reads at 154.2 M and
/// 159.5 M, its instructions one MCU clock each), the stop came before them: no death rattle, and the cellular
/// software's 10 s shutdown timer switched the phone off \[C:run: 413.9 M node ticks\].
pub const FBUS_OFF_AT: u64 = 240_000_000;
/// The FBUS leg's budget: the phone is off well before \[C:run: `wd2_boot`\].
pub const FBUS_TICKS: u64 = 700_000_000;
/// The power-off's answer as the PC end receives it (`68 00`, as the UPP's cellular software answers it) and its node
/// tick; then the phone's switch-off, its node tick and the power chip's reason: the cellular software's
/// `hw_uem_poweroff`, 14.5 M node ticks after the request, after the MTC server's broadcast ([`FBUS_OFF_STATE`])
/// \[C:run: `wd2_boot`, behaviour 41\]; its shutdown timer's 10 s, which ended the run before the SIM card, the power
/// chip's interrupt line and the battery were modelled, no longer comes into it.
pub const FBUS_OFF: ([u8; 6], u64, u64, &str) = (
    [0x01, 0x24, 0x00, 0x68, 0x00, 0x00],
    240_133_888,
    254_547_147,
    "the firmware wrote WDR = 0 (hw_uem_poweroff) -- the run ends here",
);
/// The MTC server's broadcast between the power-off's answer and the switch-off, as the PC end receives it (message
/// `0xC0`, `00 04`), and its node tick \[C:run: `wd2_boot`, behaviour 41\].
pub const FBUS_OFF_STATE: ([u8; 6], u64) = ([0x00, 0x24, 0x00, 0xC0, 0x00, 0x04], 252_622_848);
/// The router's presence byte for PhoNet device `0x7C`, the DSP: `0x8000AB38` + (device >> 2), which the MTC server's
/// device sync asks \[C:fw: 4.0421.4's `0x528AA00C`\].
pub const PRESENCE_7C: u32 = 0x8000_AB57;
/// The cellular software's self-test table and its length: records of 16 bytes, each its function, its name, its id at
/// byte 10, its kind at byte 11 (1 a start-up test) and its severity at byte 12 \[C:fw: 4.0421.4's runner at
/// `0x52A1FD8C`\].
pub const SELFTEST_TABLE: (u32, u32) = (0x52AE_B918, 21);
/// The self-tests' results, a byte each in the table's order, which the runner stores \[C:fw\].
pub const SELFTEST_RESULTS: u32 = 0x8002_0110;
/// The nine self-tests Phoenix runs at power-up \[C:fw: report 2026-12-10 §2.13, the baseband self-tests' list\].
pub const SELFTESTS_AT_START: [&str; 9] = [
    "ST_UPP_REGISTER_VER_TEST",
    "ST_UEM_CBUS_IF_TEST",
    "ST_EAR_DATA_LOOP_TEST",
    "ST_TX_IDP_LOOP_TEST",
    "ST_SIM_CLK_LOOP_TEST",
    "ST_SIM_IO_CTRL_LOOP_TEST",
    "ST_MBUS_RX_TX_LOOP_TEST",
    "ST_BACKUP_BATT_TEST",
    "ST_ZOCUS_CBUS_IF_TEST",
];
/// The results at the kernel's first switch, in the table's order \[C:run: `wd2_boot`\]: 0, passed, for each start-up
/// test; 3 for each test a PC asks for, which the start does not run.
pub const SELFTEST_RESULTS_AT_SWITCH: [u8; 21] = [0, 0, 3, 3, 0, 0, 3, 0, 0, 0, 0, 3, 3, 3, 3, 3, 3, 3, 3, 3, 0];
/// The MTC's start-up state byte, which its start-up sets to 8 where its self-tests fail fatally \[C:fw: `0x528B0240`
/// on 4.0421.4\].
pub const MTC_STATE: u32 = 0x8000_ABE0;
/// Its value at the kernel's first switch \[C:run: `wd2_boot`\].
pub const MTC_STATE_AT_SWITCH: u8 = 1;
/// The MTC server's supervision byte, set while a device of its sync list is missing and cleared once all are there
/// \[C:fw: its init `0x5297D4FC` and re-check `0x5297E600`\].
pub const DEVSYNC_PENDING: u32 = 0x8001_CEB9;
/// The variant's state word (its object `0x80304080`, `+0x94`), which EKIF's setter writes: 1 at its activation, 3 when
/// the MTC announces NOS_READY \[C:fw: the setter's call at `0x52A420CC`; the variant's thread waits on bit 1\].
pub const VARIANT_STATE: u32 = 0x8030_4114;
/// The ISA tap's frames to the bound, down then up \[C:run: `wd2_boot`\]: the version request and its reply first, the
/// SIM server's answer to its client (resource `0x09`) among them. 44 and 41 before the SIM card was modelled, as a
/// session's lines ([`SESSION_ISA_LINES`]).
pub const ISA_FRAMES: [u64; 2] = [9, 7];
/// The message id of EStart's ISA version request, the first frame down \[C:run: `wd2_boot`\].
pub const ISA_VERSION_REQ: u8 = 0x01;
/// The version byte of the cellular software's reply, its byte 11 \[C:fw: the reply built at `0x528AF144`\].
pub const ISA_VERSION: u8 = 0x5B;
/// STI at the bound: `STICR0`'s reads and the halfwords \[C:run: `wd2_boot`\].
pub const STI_AT_BOUND: (u64, [u16; 11]) = (1, [2, 0x300, 0x205, 0, 0, 0, 0, 0, 0, 0, 0]);
/// The kernel's software interrupts, IRQs and FIQs past the switch to that bound \[C:run: `wd2_boot`, behaviour 45\].
pub const EXCEPTIONS_TO_STOP: (u64, u64, u64) = (773_098, 686, 133);
/// The register accesses past the switch to the bound, by row, (row, reads, writes) \[C:run: `wd2_boot`,
/// behaviour 45\]: Symbian's start among them, the display port's driver and the card's; the display driver's DMA
/// transfers (`SDMA`), each completion served, and what its driver does after them (`TESTIF`, `GPIO`); the cellular
/// software's SIM server (`SIMIF`).
pub const AFTER_SWITCH_ROWS: [(&str, u64, u64); 17] = [
    ("CTSI", 251_214, 984),
    ("ICV", 2_529_225, 440),
    ("TIMER", 637_127, 832_611),
    ("TRACE", 0, 1889),
    ("TESTIF", 246, 246),
    ("PUP", 2, 4),
    ("DIF", 18_424, 18_905),
    ("UIF", 144_005, 3558),
    ("API", 19, 19),
    ("SIMIF", 880, 720),
    ("BRAIN", 133, 97_962),
    ("FICV", 2_526_937, 4),
    ("GPIO", 177, 119),
    ("TC", 13, 13),
    ("MMC", 64, 108),
    ("SDMA", 140, 525),
    ("ACCIF", 1, 0),
];
/// The rows no model answers that the run reaches past the switch to the bound: (row, reads, writes) \[C:run:
/// `wd2_boot`\]: none. SDMA, TESTIF, PUP, the GPIO, SIMIF and MMC are no longer among them: their models take the
/// display driver's transfers, the pin functions' selects, the GenIO pins, the GPIO's 177 reads and 119 writes, the SIM
/// card's traffic, SIMIF's 880 and 720, and the card driver's start with the slot empty, MMC's 64 and 108 (20 and 44
/// while the empty slot gave `CMD0` a time-out too, 28 and 60 while its zeros read as answers).
pub const AFTER_SWITCH_CATCH: [(&str, u64, u64); 0] = [];
/// The unknown accesses past the switch to the bound, (reads, writes) \[C:run: `wd2_boot`\]; a row no model answers
/// counts among them too, as MMC's 28 and 60 did.
pub const AFTER_SWITCH_UNKNOWN: (u64, u64) = (133, 0);
/// The trace window's messages from reset to the kernel's first thread switch, by port, `(port, messages)` \[C:run:
/// `wd2_boot`\]: the kernel's debug text on port `0xE0`; the cellular software's on `0xEF`, its port outside its tasks,
/// and on its tasks' ports, `0x40` plus the task's id (`0x60` the task whose text names it `EKIFTask`, `0x6B` its
/// start-up task's) \[C:fw: its port choice at `0x529137A4` on 4.0421.4\].
pub const TRACE_TO_SWITCH: [(u8, u64); 5] = [(0x4C, 1), (0x60, 5), (0x6B, 3), (0xE0, 14), (0xEF, 4)];
/// The trace window's messages past the switch to the bound, by port \[C:run: `wd2_boot`\]: the EKIF task's on `0x60`,
/// the accessory server's on `0x4C`; no undelivered message, no reset routine's name.
pub const TRACE_TO_STOP: [(u8, u64); 2] = [(0x4C, 6), (0x60, 10)];
/// The kernel's debug text to its first switch: the lines of the trace window's port `0xE0`, one message a line of its
/// character sink's (type `0xC0`) \[C:fw: `0x5031BD00`\], as many as reach the switch \[C:run: `wd2_boot`\].
pub const KERNEL_LINES: usize = 14;
/// Three of them, each with the instruction its close followed \[C:run: `wd2_boot`\]: `rtc.dll`'s first, the last of
/// the twelve on the permanent memory's mapping, and `rtc.dll`'s second, just before the switch.
pub const KERNEL_TEXT: [(u64, &str); 3] = [
    (329_068_402, "TRtcQueue::Add: 2"),
    (329_231_645, "PMM memory mapping end -----------------------"),
    (408_290_480, "TRtcQueue::Add: 4"),
];
/// Four of the cellular software's messages, its text type `0xC3`, each with the instruction its close followed and
/// its port \[C:run: `wd2_boot`\]: its first, its MTC server's start (`MTC:SU` its start-up's); its start-up task's
/// last, its self-tests' run, no failure after it; the line of the task the variant's state comes from just before its
/// setter's call with 1; and the MTC server's state announcement.
pub const NOS_TEXT: [(u64, u8, &str); 4] = [
    (329_595_490, 0xEF, "MTC:SU:main()"),
    (355_815_190, 0x6B, "MTC:SU:RUN_SELFTESTS"),
    (408_295_394, 0x60, "EKIFTask_Activate: No midnight alarm"),
    (414_399_317, 0x60, "EKIFTask_RecvMessage: MTC_STATE_INFO_IND"),
];
/// The cellular software's binary blocks to the bound, each with the instruction its close followed and its port
/// \[C:run: `wd2_boot`\]: the accessory server's (its task's port `0x4C`), each after its own text line, its ACI pin's
/// check and its mode change's indication.
pub const NOS_BLOCKS: [(u64, u8); 2] = [(414_923_714, 0x4C), (414_943_134, 0x4C)];
/// The trace window at the bound: the bytes it took, the messages it closed, the messages cut at 256 bytes, the closes
/// of a port with nothing open, the reads \[C:run: `wd2_boot`, behaviour 41\].
pub const TRACE_AT_STOP: [u64; 5] = [6095, 43, 2, 0, 0];
/// The ports open at the bound, with the bytes each holds: the cellular software's event log, which it writes to ports 0
/// and 1 and never closes through OSMOCMD (both cut at 256) \[C:run: `wd2_boot`; C:fw: 751 store sites\].
pub const TRACE_OPEN: [(u8, u16); 2] = [(0, 256), (1, 256)];
/// The ISA boundary's two entries, down then up, as the tools resolve them from the ROM's tables (`ngfxe-fw-facade`'s
/// `wd2::isa_boundary`): the unlisted image's export 1, and `enosdriver.ldd`'s export 2 \[C:fw\].
pub const ISA_ENTRIES: (u32, u32) = (0x5289_8FDC, 0x5042_6E74);
/// STI at the kernel's first switch: its eleven halfwords as the kernel's debug set-up and the cellular software's start
/// left them (`STICR0` 2, `STITER0` `0x300`, `STITER1` `0x205`, the rest 0), and its reads of `STICR0`, its reads of the
/// others and its writes \[C:run: `wd2_boot`\].
pub const STI_AT_SWITCH: ([u16; 11], [u64; 3]) = ([2, 0x300, 0x205, 0, 0, 0, 0, 0, 0, 0, 0], [1, 2, 7]);
/// The kernel's current-thread word as its initialisation sets it, in order: the thread record on its stack, then the
/// initial thread \[C:run: `wd2_boot`\].
pub const INIT_THREADS: [u32; 2] = [0x8030_3CF0, 0x8030_4FC0];
/// The register accesses from the kernel's entry to its first switch, by row of the die's SoC table in the order first
/// reached, (row, reads, writes) \[C:run: `wd2_boot`\].
pub const KERNEL_ROWS: [(&str, u64, u64); 19] = [
    ("TIMER", 115, 140),
    ("BRAIN", 9, 12),
    ("CTSI", 6847, 145),
    ("UIF", 41_731, 1043),
    ("ICV", 2137, 43),
    ("PUP", 60, 76),
    ("TESTIF", 117, 75),
    ("GPIO", 9, 11),
    ("DSPMIF", 6, 3),
    ("FICV", 28, 8),
    ("TC", 1709, 1710),
    ("STI", 3, 7),
    ("TRACE", 0, 1527),
    ("DSPPLL", 1, 2),
    ("LEAD3MMI", 0, 5),
    ("DSP.MEM", 0, 9732),
    ("SIMIF", 4, 30),
    ("ACCIF", 9, 12),
    ("API", 381, 206),
];
/// The rows no model answers that the kernel's start reaches to its first switch: (row, reads, writes) \[C:run:
/// `wd2_boot`\]: none. The trace window, STI, the DSP memory window, LEAD3MMI, the API RAM, TESTIF and PUP are no
/// longer among them: the OSMO part takes the window's stores, the UPP's STI window STI's 3 reads and 7 writes, the
/// DSP's large RAM the DSP start's 9,732 halfwords, the UPP's latches LEAD3MMI's 5 writes, the API RAM's store the
/// MDI's accesses, WD2's TESTIF its 117 reads and 75 writes, the UPP's PUP its 60 and 76, TIKU's GPIO bank its 9 and 11
/// and the UPP's SIMIF its 4 and 30. The USB controller is not among them either: no cable is in, its `VBUSDET_N`
/// (GenIO 2) is high, and `eusbcc.dll` then leaves its registers alone \[C:fw: 4.0421.4's `0x503F57DC` and
/// `0x503F58A8`\]. While nothing drove that pin it read low, a cable in, and the driver read the chip's mode and wrote
/// it back without its pull-up bit (`0x503F4C28`): 1 read and 3 writes \[C:run: `wd2_boot`\].
pub const KERNEL_CATCH: [(&str, u64, u64); 0] = [];
/// The unknown accesses of the kernel's start to its first switch, (reads, writes) \[C:run: `wd2_boot`\].
pub const KERNEL_UNKNOWN: (u64, u64) = (10, 5);
/// The DSP program in flash: its first count, the halfword before its first boot block \[C:fw: report 2026-12-10 §5.6;
/// C:run: `wd2_boot`\].
pub const DSP_PROGRAM: usize = 0xA000;
/// The DSP memory window, the SoC table's `DSP.MEM` row: its base and size, the top 256 KiB of the DSP's large RAM
/// (`ngfxe_node_wd2::dsp_views`), whose store a peek reads in the DSP's order.
pub const DSP_WINDOW: (u32, u32) = (0x0C03_0000, 0x0004_0000);
/// DSPMIF's `DSP_DMIfCtrlR2` (`+4`), which the cellular software's DSP start writes `0x2A` and, its last store, `0x500`
/// \[C:fw: `0x528AFD48` on 4.0421.4\].
pub const DSPMIF_R2: u32 = 0x0C14_B004;
/// The instructions from reset to those two stores \[C:run: `wd2_boot`\]: the park, then the release, 48,686 instructions
/// apart (the two copies between).
pub const DSP_START: [u64; 2] = [329_529_514, 329_578_200];
/// The DSP's reset handler: the vector table's reset target, program byte `0x820101` in the boot block \[C:fw: the
/// table's first record\].
pub const DSP_RESET: u32 = 0x0082_0101;
/// The DSP's `main`, the handler's last call before its terminal branch \[C:fw: `0x82028C`\].
pub const DSP_MAIN: u32 = 0x0082_028C;
/// What the handler writes to `IVPD` and `IVPH` before `main`: the vectors at `0x800100`, its copy table's first
/// record's destination \[C:fw\].
pub const DSP_IVP: u16 = 0x8001;
/// The handler's copy table, `(flash source, program byte destination, bytes)`, its sources read through the DSP's
/// flash window (program byte `0xC00000` + flash) \[C:fw: 4.0421.4's table at data word `0x60BD7E`, flash `0x17AFC`\].
pub const DSP_COPIES: [(u32, u32, u32); 8] = [
    (0xA002, 0x80_0100, 254),
    (0xEC0C, 0x1_9778, 9_232),
    (0x2_0100, 0x80_0200, 126_260),
    (0x6_0100, 0x82_4C08, 102_112),
    (0x1_7BC2, 0x4_0100, 10_864),
    (0x1_A632, 0x4_4000, 15_049),
    (0x5_50D8, 0x85_50D8, 34_148),
    (0x4_0100, 0x84_0100, 85_974),
];
/// The pad of an odd record's last word, its low byte, as the copy routine writes it \[C: the UPP's copy routine's,
/// `ngfxe-fw-mcu`'s `dsp::boot`; C:fw: the same routine here\].
pub const DSP_PAD: u8 = 0x20;
/// The CTSI's system select as the MCU writes it to the switch, (instruction, register, value) \[C:run: `wd2_boot`\]:
/// the boot's `CTSISSCR` ← `0x80`, then `CTSISSSR` bits 6 and 1, and bit 0, the rings' gate's, as the MDI reset's last
/// write \[D: the UPP's `hw_mdi_reset`, whose last write it is there\].
pub const SYSTEM_SELECT: [(u64, u32, u32); 4] = [
    (0x2E, 0x0C15_0004, 0x80),
    (329_528_282, 0x0C15_0002, 0x40),
    (352_608_283, 0x0C15_0002, 2),
    (356_111_847, 0x0C15_0002, 1),
];
/// The rows no model answers the DSP reaches through its I/O view, (row, reads, writes) \[C:run: `wd2_boot`\]: the
/// megacell's private pages (the spans between RHEA and LEAD3MMI, DSPDMA and DSPSIO: ports `0x0801`, `0x2802`).
/// TESTIF, PUP, the DSP's serial port (`0x3802`) and its own DMA are no longer among them: their models take the DSP's
/// pin selects, its direction register's write, the port's write and the DMA's set-up.
pub const DSP_CATCH: [(&str, u64, u64); 2] = [("RHEA..LEAD3MMI", 0, 1), ("DSPDMA..DSPSIO", 0, 1)];
/// The DSP's first record, its words as it lays them in the d2m ring \[C:run: `wd2_boot`\]: the sender, device `0x7C`,
/// in its second word's high byte, the resource `0xD0` in its low byte, the length 1 \[C: the UPP's Lead3 announces
/// itself so, `ngfxe-dsp-hle-mdi`'s evidence\].
pub const DSP_FIRST_D2M: [u16; 4] = [0x1200, 0x7CD0, 0x0001, 0x0400];
/// The DSP's instructions from its reset to its idle at the kernel's first switch \[C:run: `wd2_boot`, behaviour 45\].
pub const DSP_TO_IDLE: u64 = 501_152;
/// Its `IDLE`s to then: its first, and one after each of the interrupts it takes \[C:run: `wd2_boot`, behaviour 45\].
pub const DSP_IDLES: u64 = 18;
/// The interrupts it takes to then, through the routes its handlers serve: the step the trial's watch counts and the
/// vector, the frame timing's (10, group 6), the MCU's mail's (14, the MDI's m2d source) and the codec interface's (4)
/// \[C:run: `wd2_boot`, behaviour 45\]. The codec's frames come as the cellular software powers the sound's converter
/// to check for accessories; it has switched the interface's clock on right before (`ngfxe_node_wd2`'s `codec`). There
/// are two since the DSP holds that clock on while its handler serves the first.
pub const DSP_TAKEN: &[(u64, u8)] = &[
    (464_043, 10),
    (471_049, 14),
    (471_518, 10),
    (478_524, 14),
    (481_659, 14),
    (481_715, 10),
    (482_655, 14),
    (482_711, 10),
    (483_983, 14),
    (484_039, 10),
    (485_477, 14),
    (485_533, 10),
    (486_141, 10),
    (493_147, 14),
    (494_275, 4),
    (495_009, 4),
    (495_743, 10),
];
/// The API RAM, the SoC table's `API` row: its base and size, the MDI's memory in the DSP's order
/// (`ngfxe_node_wd2::api`).
pub const API_RAM: (u32, u32) = (0x0C10_0000, 0x1000);
/// The cellular software's API RAM accesses from reset to the kernel's first switch, by cell in the order first
/// reached, as runs of cells with the same counts at a constant stride (first offset, cells, stride, reads, writes; a
/// run of one cell has stride 0) \[C:run: `wd2_boot`\]: its MDI reset's (`hw_mdi_reset`, `0x5299DDCC` on 4.0421.4
/// \[C:fw\]) four cursors, the 30 semaphore bytes from `+0xFE0`, each read and written once, and the cells `+0x3F0` and
/// `+0x3F2`, all zeroed; then its receive task's read of the DSP's first record, the d2m ring's four words, and its own
/// first posts, 12 words of the m2d ring; then the DSP's 16 further records, 185 words read, and the MCU's 17 further
/// posts, 106 words written, the cursors read and moved throughout.
pub const API_TO_SWITCH: [(u32, u32, u32, u64, u64); 11] = [
    (0x3EA, 1, 0, 19, 1),
    (0x3E8, 1, 0, 54, 19),
    (0x3EE, 1, 0, 79, 35),
    (0x3EC, 1, 0, 10, 1),
    (0xFE0, 30, 1, 1, 1),
    (0x3F0, 2, 2, 0, 1),
    (0x1F4, 4, 2, 1, 0),
    (0x000, 12, 2, 0, 1),
    (0x1FC, 180, 2, 1, 0),
    (0x018, 106, 2, 0, 1),
    (0x364, 5, 2, 1, 0),
];
/// The instruction of the MDI reset's last API RAM access, right before its write of the system select's bit 0 \[C:run:
/// `wd2_boot`\].
pub const API_RESET_END: u64 = 356_109_890;
/// The MDI's four cursors at the switch (m2d head, m2d tail, d2m head, d2m tail) \[C:run: `wd2_boot`\]: the MCU's 17
/// records taken by the DSP (118 words), the DSP's 17 taken by the MCU (189 words).
pub const MDI_AT_SWITCH: [u16; 4] = [118, 118, 189, 189];
/// The kernel's current-thread word's changes past the switch to the bound, each its reschedule routine's store
/// \[C:run: `wd2_boot`, behaviour 41\].
pub const THREAD_CHANGES_TO_BOUND: usize = 26_406;
/// Where the DSP start copies the two boot blocks \[C:fw: report 2026-12-10 §5.6\].
pub const DSP_BOOT: [u32; 2] = [0x0C06_FF00, 0x0C03_0100];
/// The blocks' lengths: the 256 bytes after the first count, then as many as the second count gives, its block after
/// it \[C:run: `wd2_boot`, 9,732 halfword stores\].
pub const DSP_BOOT_LEN: [u32; 2] = [256, 19_208];
/// The two counts as the image holds them, the first at [`DSP_PROGRAM`], the second after the first block \[C:run\].
pub const DSP_COUNTS: (u16, u16) = (254, 19_208);
/// LEAD3MMI at the switch: its seven halfwords (`MMI_CR` 0, `MMI_ACR0` and `MMI_ACR1` `0x1000`, `MMI_ACR2` and
/// `MMI_ACR3` 0) and each one's writes, the DSP start's five \[C:run: `wd2_boot`\].
pub const LEAD3MMI_AT_SWITCH: ([u16; 7], [u64; 7]) = ([0, 0, 0, 0x1000, 0x1000, 0, 0], [0, 1, 0, 1, 1, 1, 1]);
/// The CBUS transfers of the kernel's start to its first switch by device, (device, transfers) \[C:run: `wd2_boot`\].
pub const KERNEL_CBUS: [(u8, u64); 3] = [(1, 287), (4, 61), (2, 50)];
/// Those to the current gauge (device 4), in order as the master retires them: (register, bits, a write, the data)
/// \[C:run: `wd2_boot`\].
pub const KERNEL_GAUGE: [(u8, u8, bool, u32); 61] = [
    (2, 16, true, 0xFFFF),
    (2, 16, false, 0xFFFF),
    (0, 16, false, 0x400),
    (0x0D, 8, false, 0),
    (0x0D, 8, true, 0x55),
    (0x0D, 8, false, 0x55),
    (0x0D, 8, true, 0),
    (0x0D, 8, false, 0),
    (0x0D, 8, true, 0xAA),
    (0x0D, 8, false, 0xAA),
    (0x0D, 8, true, 0),
    (0x17, 16, false, 0),
    (0x16, 2, true, 2),
    (0x17, 16, true, 0x8000),
    (0x17, 16, false, 0x8000),
    (0x17, 16, false, 0x8000),
    (5, 16, false, 0),
    (5, 16, true, 0),
    (5, 16, false, 0),
    (5, 16, true, 4),
    (0x17, 16, false, 0x8000),
    (0, 16, false, 0x400),
    (0x0D, 8, false, 0),
    (0x0D, 8, false, 0),
    (0x0D, 8, true, 0x55),
    (0x0D, 8, false, 0x55),
    (0x0D, 8, false, 0x55),
    (0x0D, 8, true, 0xAA),
    (0x0D, 8, false, 0xAA),
    (0x0D, 8, false, 0xAA),
    (0x0D, 8, true, 0),
    (0x0D, 8, false, 0),
    (0x0D, 8, true, 0x13),
    (0x0D, 8, false, 0x13),
    (0x17, 16, false, 0x8000),
    (5, 16, false, 4),
    (5, 16, true, 0),
    (5, 16, false, 0),
    (5, 16, true, 4),
    (0x17, 16, false, 0x8000),
    (5, 16, false, 4),
    (2, 16, false, 0xFFFF),
    (2, 16, true, 0xFFFF),
    (1, 16, false, 0x40),
    (1, 16, true, 0x40),
    (2, 16, false, 0xFFFF),
    (2, 16, true, 0xFFBF),
    (0x0D, 8, false, 0x13),
    (0x0D, 8, true, 0),
    (0x0D, 8, false, 0),
    (0x17, 16, false, 0x8000),
    (5, 16, false, 4),
    (5, 16, true, 0),
    (5, 16, false, 0),
    (5, 16, true, 4),
    (0x17, 16, false, 0x8000),
    (1, 16, false, 0x40),
    (1, 16, false, 0x40),
    (1, 16, false, 0x40),
    (1, 16, true, 0x40),
    (1, 16, false, 0),
];

/// The CBUS transfers the power chip takes from reset to the hand-off, in order, as the master retires them: (device,
/// register, bits, a write, the data) \[C:run: `wd2_boot`\]. Register values only: the early pair (17 and 9 bits, as
/// their length fields say), `0x379C`'s write to register `0x1B`, the power-on check's conversion on channel 6 and its
/// reading (the battery's BSI as the board gives it, `0x01B6`: the BL-5C's resistor), then the interrupt handler's:
/// `UEMStatusR` (the power key held, bit 1, the SIM card in its holder, bit 2, and the board's charged backup cell,
/// bit 11), `UEMID1R`'s acknowledge of the power key, and with the key held `CBCRegR`, `DriverR` and device 2's
/// `DriverPWM3R` (the display's light).
pub const CBUS_TRANSFERS: [(u8, u8, u8, bool, u32); 10] = [
    (1, 0x1B, 17, true, 0x61),
    (1, 0x0B, 9, true, 0x81),
    (1, 0x1B, 16, true, 0x29),
    (1, 0x19, 16, true, 0x6800),
    (1, 0x1A, 16, false, 0x01B6),
    (1, 0x1F, 16, false, 0x0806),
    (1, 0x15, 16, true, 0x0200),
    (1, 0x0B, 8, true, 0x20),
    (1, 0x10, 8, true, 0x04),
    (2, 0x09, 8, true, 0xFF),
];

/// The coprocessor operations from the power-on check's CBUS transfer to the hand-off, in order: (a write, CRn, CRm,
/// opcode 2) \[C:run: `wd2_boot`\]: the D-cache clean, the write buffer's drain and the data TLB's invalidation after
/// megabyte 0's entry is put back (`0x3CD8`); c1 read and written with its V bit set (`0x3E08`), the high vectors;
/// the same three after the cellular software's view is mapped (`0x3B3C`) and after the ROM's pages below its root
/// directory move 5 MiB on (`0x3BE8`); the TLB's and the I-cache's invalidation before the jump (`0x360C`).
pub const CP15_TO_KERNEL: [(bool, u8, u8, u8); 13] = [
    (true, 7, 10, 0),
    (true, 7, 10, 4),
    (true, 8, 6, 0),
    (false, 1, 0, 0),
    (true, 1, 0, 0),
    (true, 7, 10, 0),
    (true, 7, 10, 4),
    (true, 8, 6, 0),
    (true, 7, 10, 0),
    (true, 7, 10, 4),
    (true, 8, 6, 0),
    (true, 8, 7, 0),
    (true, 7, 5, 0),
];
/// The TLB's work from reset to the hand-off: first-level walks, second-level walks, entries filled, emptyings whole and
/// single-entry invalidations \[C:run: `wd2_boot`\].
pub const TLB_TO_KERNEL: [u64; 5] = [562, 531, 562, 6, 0];
/// The directory's first-level entries by kind at the hand-off: fault, coarse, section, fine \[C:run: `wd2_boot`\].
pub const FIRST_LEVEL_AT_KERNEL: [u32; 4] = [4018, 12, 66, 0];
/// Its coarse tables' entries by kind at the hand-off: fault, large, small, tiny \[C:run: `wd2_boot`\].
pub const SECOND_LEVEL_AT_KERNEL: [u32; 4] = [2298, 0, 774, 0];

/// The on-chip ROM's Thumb base as the cellular software holds it: its base, virtual `0x58000000` (physical
/// `0x0C000000`), plus 1 \[C:fw\].
pub const ROM_THUMB_BASE: u32 = 0x5800_0001;
/// Where the cellular software holds that word as a literal of its code, 17 times, each loaded beside a 16-bit offset
/// from its entry table, added to it and called through a register veneer \[C:fw: 4.0421.4; report 2026-12-10 §5.5
/// read 17 at other addresses on another build\].
pub const ROM_CALL_LITERALS: [u32; 17] = [
    0x528A_E49C,
    0x528A_E4DC,
    0x528A_E564,
    0x528A_E5A4,
    0x528A_E5DC,
    0x528A_E608,
    0x528A_E678,
    0x528A_E6AC,
    0x528A_E6E4,
    0x528A_E714,
    0x528A_E75C,
    0x528A_E788,
    0x528A_E7F8,
    0x528A_E828,
    0x528A_E860,
    0x528A_E890,
    0x528A_E8C8,
];
/// The span of the cellular software's code where those literals are counted: its window and the ARM code past it, to
/// the kernel stubs' end \[C:fw: report 2026-12-10 §6.4; the register census\].
pub const NOS_CODE: (u32, u32) = (0x5280_A000, 0x52AB_5000);
/// The cellular software's entry table of the on-chip ROM \[C:fw: 4.0421.4, its view's `0x52ABBB80`\]: rows 6 bytes
/// apart, one per service, each holding a 16-bit offset per die version (three); an offset of 0 means no call for that
/// version.
pub const ROM_TABLE: u32 = 0x52AB_BB80;
/// Its rows.
pub const ROM_ROWS: usize = 15;
/// The table's entries other than 0, each (its row's byte offset, the version, the entry's offset in the ROM) \[C:fw\]: version 0's two services, version 1's eight at consecutive halfwords from `0xCF4`,
/// version 2's eight from `0xF28` and its ninth, row `0x54` at `0x908`, alone; version 1's and 2's runs look like a branch
/// table in the ROM \[D\].
pub const ROM_ENTRIES: [(u8, u8, u16); 19] = [
    (0x06, 0, 0x03DE),
    (0x06, 1, 0x0CF4),
    (0x06, 2, 0x0F28),
    (0x0C, 0, 0x0260),
    (0x0C, 1, 0x0CF6),
    (0x0C, 2, 0x0F2A),
    (0x24, 1, 0x0CFA),
    (0x24, 2, 0x0F2E),
    (0x2A, 1, 0x0CFC),
    (0x2A, 2, 0x0F30),
    (0x30, 1, 0x0CFE),
    (0x30, 2, 0x0F32),
    (0x36, 1, 0x0D00),
    (0x36, 2, 0x0F34),
    (0x3C, 1, 0x0D02),
    (0x3C, 2, 0x0F36),
    (0x42, 1, 0x0D04),
    (0x42, 2, 0x0F38),
    (0x54, 2, 0x0908),
];
/// How the cellular software picks the die version from the die id it reads (`0x528AE8CC`): above `0x107F` version 2,
/// with the EBUSC page's virtual address passed to the ROM as a fifth argument and row `0x54` called before rows 6, `0xC`
/// and `0x2A`; above `0x81` version 1; else version 0 \[C:fw\].
pub const ROM_VERSION_IDS: [u16; 2] = [0x107F, 0x0081];
/// The version the node's die id ([`DIE_ID`], a choice of two) picks: 2 \[S: the id is unread on a unit\].
pub const ROM_VERSION: u8 = 2;
/// The node's declared stand-ins in that version's column, (row, offset): the preparation (`0x54`), the deciphering
/// (6) and the status (`0x30`), the entries a run reaches \[C:run; the rows' roles C:fw, as [`ROM_WRAPPERS`]\].
pub const ROM_DECLARED: [(u8, u16); 3] = [(0x54, 0x0908), (0x06, 0x0F28), (0x30, 0x0F32)];
/// The cellular software's functions around each service, by row \[C:fw\]: the cipher's two block operations over a
/// buffer of 8-byte blocks with a context (rows 6 and `0xC`, as TIKU's boot ROM's pair), a number (`0x24`), the
/// cipher's set-up from two contexts (`0x2A`), a status word whose bits 0, 1, 4, 7 and 8 its callers test (`0x30`),
/// three more (`0x36`, `0x3C`, `0x42`) and version 2's preparation (`0x54`). Their roles are read from their callers
/// \[D\]; what the ROM does is unread \[U\].
pub const ROM_WRAPPERS: [(u8, u32); 9] = [
    (0x06, 0x528A_E418),
    (0x0C, 0x528A_E4E0),
    (0x24, 0x528A_E5A8),
    (0x2A, 0x528A_E60C),
    (0x30, 0x528A_E6B0),
    (0x36, 0x528A_E718),
    (0x3C, 0x528A_E78C),
    (0x42, 0x528A_E82C),
    (0x54, 0x528A_E894),
];

/// A retail unit's kernel memory as read through its debugger interface (run E0011, 4.0421.4) \[C:hw\]: the folder of
/// its files, each `kmem-<virtual address>-<length>.bin` in hexadecimal, named by this variable. No byte of it is kept:
/// the trial reads it at run time, and skips its comparison, saying so, without it.
pub const KMEM_VAR: &str = "NGFXE_WD2_KMEM";
/// The page directory's virtual alias on the unit: physical `0x0A124000`, its TTBR, the boot's TTB \[C:hw; C:run\].
pub const KMEM_DIRECTORY: u32 = 0x4100_0000;
/// The page tables' virtual alias on the unit, tables 0 to 119 read, 1 KiB each \[C:hw\].
pub const KMEM_TABLES: (u32, u32) = (0x4200_0000, 120);

/// The unit's kernel memory: its files' virtual ranges and bytes.
pub struct Kmem {
    pieces: Vec<(u32, Vec<u8>)>,
}

impl Kmem {
    /// The files of the folder [`KMEM_VAR`] names; `None` when it is not set.
    ///
    /// # Errors
    /// A folder that cannot be read, a file not named `kmem-<address>-<length>.bin` or not that long.
    pub fn open() -> Result<Option<Kmem>, String> {
        let Some(dir) = std::env::var_os(KMEM_VAR) else {
            return Ok(None);
        };
        let mut pieces = Vec::new();
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("{KMEM_VAR}: {e}"))?;
        for e in entries {
            let path = e.map_err(|e| format!("{KMEM_VAR}: {e}"))?.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(stem) = name.strip_prefix("kmem-").and_then(|n| n.strip_suffix(".bin")) else {
                continue;
            };
            let (at, len) = stem
                .split_once('-')
                .ok_or_else(|| format!("{name}: no length in the name"))?;
            let at = u32::from_str_radix(at, 16).map_err(|e| format!("{name}: {e}"))?;
            let len = usize::from_str_radix(len, 16).map_err(|e| format!("{name}: {e}"))?;
            let bytes = std::fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
            if bytes.len() != len {
                return Err(format!("{name}: {} bytes", bytes.len()));
            }
            pieces.push((at, bytes));
        }
        Ok(Some(Kmem { pieces }))
    }

    /// The word at virtual address `va`, if a file holds it.
    #[must_use]
    pub fn word(&self, va: u32) -> Option<u32> {
        self.pieces.iter().find_map(|(at, b)| {
            let o = usize::try_from(va.checked_sub(*at)?).ok()?;
            b.get(o..o.checked_add(4)?)
                .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
        })
    }
}

/// How the boot's tables and the unit's compare, entry by entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Classes {
    /// The same entry.
    pub equal: u32,
    /// A fault in the boot's, mapped in the unit's.
    pub added: u32,
    /// Mapped in the boot's, a fault in the unit's.
    pub removed: u32,
    /// Both mapped, onto another place or by another kind.
    pub moved: u32,
    /// Both mapped onto the same place, with other permissions, domain or cache bits.
    pub attributes: u32,
}

impl Classes {
    /// The pair `(boot, unit)` counted: `base` the place an entry maps (its kind's base bits), 0 for a fault.
    pub fn count(&mut self, boot: u32, unit: u32, base: impl Fn(u32) -> Option<u32>) {
        let (b, u) = (base(boot), base(unit));
        match (b, u) {
            _ if boot == unit => self.equal += 1,
            (None, Some(_)) => self.added += 1,
            (Some(_), None) => self.removed += 1,
            (Some(x), Some(y)) if x == y && boot & 3 == unit & 3 => self.attributes += 1,
            _ => self.moved += 1,
        }
    }

    /// The counts in order: equal, added, removed, moved, attributes.
    #[must_use]
    pub const fn counts(&self) -> [u32; 5] {
        [self.equal, self.added, self.removed, self.moved, self.attributes]
    }
}

/// A first-level entry's place: a section's megabyte, a coarse table's address, a fine table's; `None` for a fault.
#[must_use]
pub const fn first_level_base(e: u32) -> Option<u32> {
    match e & 3 {
        0b01 => Some(e & !0x3FF),
        0b10 => Some(e & 0xFFF0_0000),
        0b11 => Some(e & !0xFFF),
        _ => None,
    }
}

/// A coarse table's entry's place: a large page's 64 KiB, a small page's 4 KiB, a tiny page's 1 KiB; `None` for a
/// fault.
#[must_use]
pub const fn second_level_base(e: u32) -> Option<u32> {
    match e & 3 {
        0b01 => Some(e & 0xFFFF_0000),
        0b10 => Some(e & 0xFFFF_F000),
        0b11 => Some(e & 0xFFFF_FC00),
        _ => None,
    }
}

/// The boot's first-level and coarse-table entries at the hand-off against the unit's, as counted: (first level,
/// second level) by [`Classes`] \[C:run: `wd2_boot` with [`KMEM_VAR`]\]. Every entry the boot wrote is the unit's; the
/// unit holds 109 megabytes more, the kernel's later mappings \[D\]: the running process's data at `0x00400000` and
/// moving processes' homes at `0x02500000`-`0x027FFFFF` (domain 0), code at `0x60000000` (domain 3), the kernel's and
/// the fixed processes' data from `0x80100000` (98 megabytes, domains 1 and 4 to 8), the cellular software's identity
/// view of on-chip memory and registers (`0x0C000000`, two uncached sections), coarse tables at `0x5B000000` and
/// `0xFFD00000`; and 128 small pages more in the boot's coarse tables, 27 in the page tables' alias (`0x42000000`) and
/// 101 in the kernel's stack megabyte (`0x80300000`).
pub const LIVE_TABLES: ([u32; 5], [u32; 5]) = ([3987, 109, 0, 0, 0], [2944, 128, 0, 0, 0]);
