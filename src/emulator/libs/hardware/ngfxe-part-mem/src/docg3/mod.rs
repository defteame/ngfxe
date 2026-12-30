// SPDX-License-Identifier: MPL-2.0

//! M-Systems' Mobile DiskOnChip G3: NAND flash behind a controller, in an 8 KiB window of a processor's bus. The
//! DCT-4 communicators keep everything the application processor runs in one of 1 Gbit, two dies ("floors") of 64 MB.
//!
//! \[C:doc: M-Systems, Mobile DiskOnChip G3 512Mbit/1Gbit, preliminary data sheet 1.1\] is the source of the window,
//! the modes and the registers it describes. It leaves out the flash registers, whose use here is the phone's own
//! driver's \[C:fw: 05.22 `DiskOnChip.dll`, `0x50068D08`-`0x5006CA98`\]; their names are those of Linux's `docg3`
//! driver, which agrees with it \[R\].
//!
//! | Offset | Normal mode | Reset mode |
//! |---|---|---|
//! | `+0x0000` | the boot block, floor 0's | the same |
//! | `+0x0800` | the flash data port, any address | 0 |
//! | `+0x1000` | the registers ([`REGS`]) | 0, but for the mode |
//! | `+0x1800` | the boot block, the highest floor's | the same |
//!
//! **Modes.** A write of `ASICMODE` with its write-enable bit, then its complement to the confirmation register,
//! changes the mode; an access between the two, other than a boot block read, voids it. Four reads of the window's
//! last byte end a power-down.
//!
//! **In a power-down** a write has no effect, but for the mode's two, and the chip does not drive the bus: what a read
//! gives is indeterminate \[C:doc: §6.3\]. Here it gives what last passed over the window, as a bus keeps it that
//! nobody drives \[S\]; what other chips pass over the same bus is not told to this one. The driver depends on it
//! \[C:fw: `0x5006C16C`\]: it lays the chip to sleep after each request, also one that asked nothing of the flash and
//! found the chip asleep. Before that it writes [`reg::POWER`]'s address to [`reg::READ_ADDRESS`] and reads
//! [`reg::POWER`] until it is not 0, 30,000 times at most, for each floor: some 40 ms if it only ever reads 0. A search
//! through the 9500's 80 MB drive lays the chip to sleep like that 1,302 times \[C:run\] and takes the real phone 9.2 s
//! \[C:hw\], so what the driver reads there is not 0.
//!
//! **The flash.** The software writes a sequence number, commands and address bytes:
//!
//! | Sequence | Commands | What |
//! |---|---|---|
//! | `0x00` | `0xFF` | reset the flash: every choice below back to normal, the errors cleared |
//! | `0x0E`, `0x10` | `0x00`, `0x50` | the column's half: from 0, from 1,024 |
//! | `0x05`, `0x09` | `0xA2`, `0x22` | the fast mode, the reliable mode: a page and its neighbour hold the same |
//! | `0x03` | `0x3C` | pages with their extra bytes: a block's erase mark and count |
//! | `0x12` | `0x60` and a page, twice; `0x30`; `0x05` and a column; `0xE0` | read two pages |
//! | `0x1D` | `0x80`, a column and a page; `0x11`; `0x80`, a column and a page; the data; `0x10` | program two pages |
//! | `0x27` | `0x60` and a page, once or twice; `0xD0` | erase one or two blocks |
//! | `0x31` | `0x71` | the outcome: a byte at the data port |
//!
//! A page's address is 3 bytes, the block's number above 6 bits of page; a column's is one, in units of 4 bytes. The
//! two pages lie one after the other in the chip's buffer, 528 bytes each, then 4 extra bytes of each.
//!
//! **The codes.** `ECCCONF0` starts the two codes ([`ecc`]) for the bytes that pass next. On a write the parities are
//! read once the bytes they cover have passed; on a read they are what the stored parities differ by, 0 on a good
//! page, and `ECCCONF1` says so. An erased page's do not fit its bytes either: it is told as in error and not written.
//! The driver knows an erased page by that: its search for the last page a block pair holds takes an error it cannot
//! correct, with at most 2 bits fallen, for an erased page, and a page without one for a damaged one
//! \[C:fw: `0x5006FB88`, `0x5006FB00`; Linux's driver tells the two apart by the same bits, R\].
//!
//! **A new chip** is not all erased: the maker has written two pages on each floor (`shipped`).
//!
//! **What is not here.** The protection of partitions and its keys, the DMA request, the real-time clock: their
//! registers are kept words or read 0. The boot block is blank unless the machine's build gives it
//! ([`DocG3::set_boot`]): its bytes are in no package, and where the chip takes them from in the flash is not known.
//! Times are [`READ_US`], [`PROGRAM_US`] and [`ERASE_US`].

pub mod array;
pub mod ecc;

use alloc::boxed::Box;
use alloc::vec;

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Stream, Time, Timed, Width};

use array::{Array, BLOCKS, CELL, ERASED, PAGE, PAGES};
use ecc::{BCH_BYTES, Bch, HAMMING_BYTES, HAMMING_END, hamming_step};

/// The model's key in the descriptors.
pub const MODEL_KEY: &str = "docg3";

/// The window's bytes.
pub const SPAN: u32 = 0x2000;
/// Where the data port starts.
pub const DATA: u32 = 0x0800;
/// Where the registers start.
pub const REG_BASE: u32 = 0x1000;
/// Where the boot block shows again.
pub const BOOT_TOP: u32 = 0x1800;
/// One floor's boot block.
pub const BOOT: usize = 0x800;

/// The registers' offsets from [`REG_BASE`].
pub mod reg {
    /// The chip's identification, [`super::ID`].
    pub const CHIP_ID: u32 = 0x00;
    /// A byte kept and read back.
    pub const TEST: u32 = 0x04;
    /// A byte kept for processors that share the chip.
    pub const BUS_LOCK: u32 = 0x06;
    /// The data port's byte swap.
    pub const ENDIAN: u32 = 0x08;
    /// The floor that answers.
    pub const FLOOR: u32 = 0x0A;
    /// The mode.
    pub const MODE: u32 = 0x0C;
    /// The bus's width, and the highest floor.
    pub const CONFIG: u32 = 0x0E;
    /// Interrupt sources: enabled, let out, and the output's kind.
    pub const INT_CTRL: u32 = 0x10;
    /// The output signals' behaviour.
    pub const OUTPUT: u32 = 0x14;
    /// The address the software reads next, and [`super::ONE_BYTE`].
    pub const READ_ADDRESS: u32 = 0x1A;
    /// The burst mode.
    pub const BURST: u32 = 0x1C;
    /// The end of a data phase.
    pub const DATA_END: u32 = 0x1E;
    /// Interrupt sources that asked.
    pub const INT_STATUS: u32 = 0x20;
    /// A byte the driver sets bit 7 of at its start.
    pub const UNNAMED_22: u32 = 0x22;
    /// The flash sequence.
    pub const SEQUENCE: u32 = 0x32;
    /// The flash command.
    pub const COMMAND: u32 = 0x34;
    /// The flash address.
    pub const ADDRESS: u32 = 0x36;
    /// The flash's state.
    pub const CONTROL: u32 = 0x38;
    /// Nothing: a delay, by a write of the driver or a read of the maker's flash loader.
    pub const NOP: u32 = 0x3E;
    /// The codes: start, kind, and the bytes they run over.
    pub const ECC0: u32 = 0x40;
    /// The codes' outcome.
    pub const ECC1: u32 = 0x42;
    /// Written before a page's spare bytes alone.
    pub const ECC_PRESET: u32 = 0x44;
    /// The Hamming byte, or what it differs by.
    pub const HAMMING: u32 = 0x46;
    /// The BCH code's 7 bytes, or what they differ by.
    pub const BCH: u32 = 0x48;
    /// The protection's state.
    pub const PROTECTION: u32 = 0x56;
    /// A state the driver reads after its start, wanting bits 1, 3 and 6 clear.
    pub const UNNAMED_70: u32 = 0x70;
    /// The mode's confirmation.
    pub const MODE_CONFIRM: u32 = 0x72;
    /// The identification's complement.
    pub const CHIP_ID_INVERSE: u32 = 0x74;
    /// A byte the driver sets bit 7 of, after a write of `0xC3`.
    pub const UNNAMED_76: u32 = 0x76;
    /// The DMA's control.
    pub const DMA0: u32 = 0x78;
    /// The DMA's count.
    pub const DMA1: u32 = 0x7A;
    /// The power-down input's use, and whether the chip can power down.
    pub const POWER: u32 = 0x7C;
}

/// What a G3 identifies itself with \[C:doc: §7.4\].
pub const ID: u16 = 0x0200;

/// `MODE`: reset, normal, deep power-down (bits 1 and 0).
const MODES: u8 = 0x03;
const MODE_NORMAL: u8 = 0x01;
const MODE_POWER_DOWN: u8 = 0x02;
/// `MODE`: the write enable, 0 when read.
const MODE_WRITE: u8 = 0x04;
/// `MODE`: the reset mode was entered by the boot detector, by the reset input or the supply: 1 clears each.
const MODE_LATCHES: u8 = 0x18;
/// `MODE`'s latch of a reset by the input or the supply.
const MODE_BY_INPUT: u8 = 0x10;

/// `CONFIG`: the bus is 16 bits wide.
const CONFIG_WIDE: u8 = 0x80;
/// `CONFIG`: the highest floor.
const CONFIG_FLOORS: u8 = 0x30;

/// `INT_CTRL`, `INT_STATUS`: the flash became ready.
const INT_READY: u8 = 0x01;
/// `INT_CTRL`: the sources' field, its let-out field 8 bits above.
const INT_SOURCES: u16 = 0x3F;
/// `INT_CTRL`: the output pulses.
const INT_EDGE: u16 = 0x4000;
/// `INT_CTRL`: the output works at all.
const INT_ON: u16 = 0x8000;

/// `READ_ADDRESS`: an access of the data port passes one byte whatever its width \[C:fw: the maker's flash loader sets
/// it before each odd byte, which it writes with a halfword, `0x10012928`; R\].
pub const ONE_BYTE: u16 = 0x4000;

/// `CONTROL`: the flash is ready.
pub const READY: u8 = 0x01;
/// `CONTROL`: a command out of its sequence.
pub const SEQUENCE_ERROR: u8 = 0x02;
/// `CONTROL`: the bits kept as written: the chip enable, and one beside it.
const CONTROL_KEPT: u8 = 0x18;

/// `ECC0`: the bytes are read, not written.
pub const ECC_READ: u16 = 0x8000;
/// `ECC0`: the Hamming code runs.
pub const ECC_HAMMING: u16 = 0x1000;
/// `ECC0`: the BCH code runs.
pub const ECC_BCH: u16 = 0x0800;
/// `ECC0`: the bytes that pass.
const ECC_COUNT: u16 = 0x07FF;
/// `ECC1`: the BCH code found an error.
pub const ECC_ERROR: u8 = 0x80;
/// `ECC1`: the page is written.
pub const ECC_WRITTEN: u8 = 0x20;
/// `ECC1`: the bits kept as written.
const ECC1_KEPT: u8 = 0x5F;

/// `POWER`: the chip can power down now.
const POWER_OK: u8 = 0x80;

/// A page's extra bytes in the buffer.
const EXTRA: usize = 4;
/// The chip's buffer: two pages, then the extra bytes of both.
const BUFFER: usize = 2 * CELL + 2 * EXTRA;
/// What the extra bytes of an erased block carry \[C:fw: `0x50068BEC` wants it on both planes\].
const ERASE_MARK: u8 = 0xAA;

/// Two pages from the flash into the buffer, µs \[D: a 9500 reads 23,292 KiB of one of its drives, and hashes most of
/// them, in 1,271 of its ticks of 1/64 s \[C:hw\]; the model takes 1,187 with 50 here and 1,325 with 100, the bus's own
/// time counted in both \[C:run\]. It is 57 to 103 if the processor's speed in the model is off by 6 %\].
pub const READ_US: u64 = 80;
/// Two pages programmed, µs \[D: the data sheet's 1.1 MB/s sustained, less the bytes' own time\].
pub const PROGRAM_US: u64 = 800;
/// Two blocks erased, µs \[D: the data sheet's 30 MB/s\].
pub const ERASE_US: u64 = 2100;
/// A reset of the flash, and the first half of a program, µs \[S\].
pub const SHORT_US: u64 = 5;

/// The page of a floor's first block that tells the good blocks.
const GOOD_BLOCKS: usize = 4;
/// The bytes of a floor's first page that stand under a code of their own.
const LABEL: usize = 32;

/// The array of a new chip: erased, but for two pages in the first block of each floor, each with its neighbour, as the
/// fast mode reads them. The driver refuses a chip on which the code of either does not fit.
///
/// - Page 4: the good blocks, a bit each, 1 for good \[C:fw: `0x5006BDBC`; Linux's driver reads them there too, R\].
///   Here all are.
/// - Page 0: 32 bytes and their BCH code. The third is `0xFF` on a chip that keeps two bits in a cell
///   \[C:fw: `0x5006C334`, `0x50069578`\]; what the others say is not known, and they are `0xFF` too \[S\].
fn shipped(floors: u8) -> Array {
    let mut label = [ERASED; CELL];
    let code = ecc::bch(&label[..LABEL]);
    label[LABEL..LABEL + BCH_BYTES].copy_from_slice(&code);

    let mut good = [ERASED; CELL];
    let info = PAGE + HAMMING_BYTES;
    good[info] = ecc::hamming(&[ERASED; HAMMING_BYTES]);
    let code = ecc::bch(&good[..=info]);
    good[info + 1..][..BCH_BYTES].copy_from_slice(&code);

    let mut array = Array::new(floors);
    for floor in 0..usize::from(floors) {
        let first = floor * BLOCKS * PAGES;
        for (page, cell) in [(0, &label), (GOOD_BLOCKS, &good)] {
            array.program(first + page, cell);
            array.program(first + page + 1, cell);
        }
    }
    array
}

/// How one chip is built and wired.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DocG3Config {
    /// Its name in every message.
    pub name: &'static str,
    /// Its floors, 1 to 4 of 64 MB.
    pub floors: u8,
    /// The master's ticks in a microsecond.
    pub ticks_per_us: u64,
}

/// What the next address bytes are.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
enum Wants {
    /// Nothing: an address byte is ignored.
    #[default]
    None = 0,
    /// A page, 3 bytes.
    Page = 1,
    /// A column, 1 byte.
    Column = 2,
    /// A column, then a page.
    Both = 3,
}

impl ngfxe_emu_state::Wire<u32> for Wants {
    fn to_wire(&self) -> u32 {
        *self as u32
    }
    fn from_wire(w: u32) -> Option<Wants> {
        [Wants::None, Wants::Page, Wants::Column, Wants::Both]
            .get(w as usize)
            .copied()
    }
}

/// What the data port gives or takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
enum Port {
    /// Nothing.
    #[default]
    Closed = 0,
    /// The buffer's bytes.
    Reads = 1,
    /// The bytes to program.
    Writes = 2,
    /// The last operation's outcome.
    Outcome = 3,
}

impl ngfxe_emu_state::Wire<u32> for Port {
    fn to_wire(&self) -> u32 {
        *self as u32
    }
    fn from_wire(w: u32) -> Option<Port> {
        [Port::Closed, Port::Reads, Port::Writes, Port::Outcome]
            .get(w as usize)
            .copied()
    }
}

/// What the flash is at.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
enum Work {
    /// Nothing: ready.
    #[default]
    Idle = 0,
    /// Busy with something that ends without a report.
    Quiet = 1,
    /// Busy with a program or an erase, whose end the interrupt tells.
    Told = 2,
}

impl ngfxe_emu_state::Wire<u32> for Work {
    fn to_wire(&self) -> u32 {
        *self as u32
    }
    fn from_wire(w: u32) -> Option<Work> {
        [Work::Idle, Work::Quiet, Work::Told].get(w as usize).copied()
    }
}

/// The two codes at work.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
struct Codes {
    /// The bytes passed.
    at: u16,
    bch: Bch,
    /// The parity read back.
    stored: [u8; BCH_BYTES],
    hamming: u8,
    /// The Hamming byte read back.
    stored_hamming: u8,
    /// A byte other than `0xFF` passed.
    written: bool,
}

/// The chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocG3 {
    /// How it is built.
    pub cfg: DocG3Config,
    /// The flash itself: the medium, which the node saves in a section of its own.
    pub array: Array,
    /// The boot blocks, [`BOOT`] bytes a floor.
    boot: Box<[u8]>,
    mode: u8,
    /// A mode written with its write-enable bit and not yet confirmed; 0 for none.
    asked: u8,
    /// Reads of the window's last byte in a power-down.
    wakes: u8,
    /// The two bytes that last passed over the window's 16 lines, the lower first.
    passed: [u8; 2],
    floor: u8,
    test: u8,
    bus_lock: u8,
    endian: u16,
    config: u8,
    int_ctrl: u16,
    int_status: u8,
    output: u8,
    read_address: u16,
    burst: u8,
    unnamed: [u8; 2],
    protection: u8,
    dma: [u16; 2],
    power: u8,
    control: u8,
    error: bool,
    sequence: u8,
    wants: Wants,
    /// The address bytes taken of what is wanted.
    taken: u8,
    /// The pages named, in their order, and how many.
    pages: [u32; 2],
    named: u8,
    /// The page number so far.
    partial: u32,
    /// The column's half: 0 or 1,024.
    half: u16,
    /// The buffer's next byte.
    column: u16,
    extra: bool,
    paired: bool,
    port: Port,
    work: Work,
    /// The end of the work, master ticks.
    end: u64,
    /// The last program's or erase's outcome: 0 is good.
    outcome: u8,
    buffer: Box<[u8]>,
    ecc0: u16,
    ecc1: u8,
    codes: Codes,
    /// The interrupt output pulsed since it was last asked. Never set between accesses, so not state.
    pulsed: bool,
    /// Reads of pages, programs and erases.
    pub n_reads: u64,
    /// Programs.
    pub n_programs: u64,
    /// Erases.
    pub n_erases: u64,
    /// Commands the model does not carry.
    pub n_unmodelled: u64,
}

/// The section's version. 1 lacks what last passed over the window.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf; the node composes the name.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("docg3", STATE_VERSION).reading_from(1);

impl ngfxe_emu_state::Visit for DocG3 {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        v.field("floors");
        v.fact(u64::from(self.cfg.floors), "a DiskOnChip's floors");
        v.field("boot");
        v.bytes(&mut self.boot);
        v.field("mode");
        v.u8(&mut self.mode);
        v.field("asked");
        v.u8(&mut self.asked);
        v.field("wakes");
        v.u8(&mut self.wakes);
        if v.saved_version() == Some(1) {
            // what a chip asleep read as then
            self.passed = [0; 2];
        } else {
            v.field("passed");
            v.bytes(&mut self.passed);
        }
        for (name, r) in [
            ("floor", &mut self.floor),
            ("test", &mut self.test),
            ("bus_lock", &mut self.bus_lock),
            ("config", &mut self.config),
            ("int_status", &mut self.int_status),
            ("output", &mut self.output),
            ("burst", &mut self.burst),
            ("protection", &mut self.protection),
            ("power", &mut self.power),
            ("control", &mut self.control),
            ("sequence", &mut self.sequence),
            ("taken", &mut self.taken),
            ("named", &mut self.named),
            ("outcome", &mut self.outcome),
            ("ecc1", &mut self.ecc1),
        ] {
            v.field(name);
            v.u8(r);
        }
        v.field("unnamed");
        v.bytes(&mut self.unnamed);
        for (name, r) in [
            ("endian", &mut self.endian),
            ("int_ctrl", &mut self.int_ctrl),
            ("read_address", &mut self.read_address),
            ("half", &mut self.half),
            ("column", &mut self.column),
            ("ecc0", &mut self.ecc0),
            ("codes.at", &mut self.codes.at),
        ] {
            v.field(name);
            v.u16(r);
        }
        v.field("dma");
        v.u16s(&mut self.dma);
        v.field("pages");
        v.u32s(&mut self.pages);
        v.field("partial");
        v.u32(&mut self.partial);
        for (name, r) in [
            ("error", &mut self.error),
            ("extra", &mut self.extra),
            ("paired", &mut self.paired),
            ("codes.written", &mut self.codes.written),
        ] {
            v.field(name);
            v.bool(r);
        }
        v.field("wants");
        ngfxe_emu_core::visit::visit_enum(v, &mut self.wants, 1, "wants");
        v.field("port");
        ngfxe_emu_core::visit::visit_enum(v, &mut self.port, 1, "port");
        v.field("work");
        ngfxe_emu_core::visit::visit_enum(v, &mut self.work, 1, "work");
        v.field("end");
        v.u64(&mut self.end);
        v.field("buffer");
        v.bytes(&mut self.buffer);
        v.field("codes.bch");
        v.u64(&mut self.codes.bch.0);
        v.field("codes.stored");
        v.bytes(&mut self.codes.stored);
        v.field("codes.hamming");
        v.u8(&mut self.codes.hamming);
        v.field("codes.stored_hamming");
        v.u8(&mut self.codes.stored_hamming);
        for (name, r) in [
            ("n_reads", &mut self.n_reads),
            ("n_programs", &mut self.n_programs),
            ("n_erases", &mut self.n_erases),
            ("n_unmodelled", &mut self.n_unmodelled),
        ] {
            v.field(name);
            v.u64(r);
        }
    }
}

impl DocG3 {
    /// A new chip at its power-on, in the reset mode, its flash as the maker leaves it and its boot blocks blank.
    #[must_use]
    pub fn new(cfg: DocG3Config) -> DocG3 {
        let boot = vec![ERASED; usize::from(cfg.floors) * BOOT].into_boxed_slice();
        DocG3::around(cfg, shipped(cfg.floors), boot)
    }

    /// The registers at their power-on around a flash.
    fn around(cfg: DocG3Config, array: Array, boot: Box<[u8]>) -> DocG3 {
        DocG3 {
            cfg,
            array,
            boot,
            mode: MODE_BY_INPUT,
            asked: 0,
            wakes: 0,
            passed: [0; 2],
            floor: 0,
            test: 0,
            bus_lock: 0,
            endian: 0,
            config: CONFIG_WIDE,
            int_ctrl: 0,
            int_status: 0,
            output: 1,
            read_address: 0,
            burst: 0,
            unnamed: [0; 2],
            protection: 0,
            dma: [0; 2],
            power: 0,
            control: 0,
            error: false,
            sequence: 0,
            wants: Wants::None,
            taken: 0,
            pages: [0; 2],
            named: 0,
            partial: 0,
            half: 0,
            column: 0,
            extra: false,
            paired: false,
            port: Port::Closed,
            work: Work::Idle,
            end: 0,
            outcome: 0,
            buffer: vec![ERASED; BUFFER].into_boxed_slice(),
            ecc0: 0,
            ecc1: 0,
            codes: Codes::default(),
            pulsed: false,
            n_reads: 0,
            n_programs: 0,
            n_erases: 0,
            n_unmodelled: 0,
        }
    }

    /// Lays `bytes` from the boot blocks' start.
    pub fn set_boot(&mut self, bytes: &[u8]) {
        for (to, from) in self.boot.iter_mut().zip(bytes) {
            *to = *from;
        }
    }

    /// Whether the interrupt output pulsed since the last call: the board's line falls and rises again.
    pub fn take_pulse(&mut self) -> bool {
        core::mem::take(&mut self.pulsed)
    }

    /// Whether [`DocG3::take_pulse`] has a pulse to take.
    #[must_use]
    pub const fn pulsed(&self) -> bool {
        self.pulsed
    }

    /// Whether the interrupt output is held, as its level kind holds it until the source is cleared.
    #[must_use]
    pub fn asks(&self) -> bool {
        self.int_ctrl & INT_ON != 0 && self.int_ctrl & INT_EDGE == 0 && self.let_out() != 0
    }

    /// The sources that asked and are let out.
    fn let_out(&self) -> u8 {
        self.int_status & (self.int_ctrl >> 8 & INT_SOURCES) as u8
    }

    fn normal(&self) -> bool {
        self.mode & MODES == MODE_NORMAL
    }

    /// In a power-down: the chip does not drive the bus.
    fn asleep(&self) -> bool {
        self.mode & MODES == MODE_POWER_DOWN
    }

    /// What access `a` gives with nobody on the bus: the bytes that last passed over its lines.
    fn undriven(&self, a: &Access) -> u32 {
        let both = u16::from_le_bytes(self.passed);
        match a.width {
            Width::W8 => self.passed[(a.off & 1) as usize].into(),
            Width::W16 => both.into(),
            Width::W32 => u32::from(both) << 16 | u32::from(both),
        }
    }

    /// `v` has passed over the window with access `a`, a word as two halfwords.
    fn on_bus(&mut self, a: &Access, v: u32) {
        let [b0, b1, b2, b3] = v.to_le_bytes();
        match a.width {
            Width::W8 => self.passed[(a.off & 1) as usize] = b0,
            Width::W16 => self.passed = [b0, b1],
            Width::W32 => self.passed = [b2, b3],
        }
    }

    /// Whether the floor chosen exists: the registers of one that does not read 0.
    fn floor_there(&self) -> bool {
        self.floor < self.cfg.floors
    }

    /// The registers as an entry to the reset mode leaves them; the output control and the configuration stand.
    fn clear(&mut self) {
        let flash = (core::mem::take(&mut self.array), core::mem::take(&mut self.boot));
        *self = DocG3 {
            mode: self.mode,
            passed: self.passed,
            config: self.config,
            output: self.output,
            n_reads: self.n_reads,
            n_programs: self.n_programs,
            n_erases: self.n_erases,
            n_unmodelled: self.n_unmodelled,
            ..DocG3::around(self.cfg, flash.0, flash.1)
        };
    }

    /// The mode confirmed.
    fn enter(&mut self, asked: u8) {
        let latches = self.mode & MODE_LATCHES & !asked;
        if asked & MODES == 0 {
            self.clear();
        }
        self.mode = latches | asked & MODES;
        self.wakes = 0;
    }

    /// Ends the work due by `now`.
    fn catch_up(&mut self, now: Time) {
        if self.work == Work::Idle || now.0 < self.end {
            return;
        }
        let told = self.work == Work::Told;
        self.work = Work::Idle;
        if told && self.int_ctrl as u8 & INT_READY != 0 {
            self.int_status |= INT_READY;
            // the edge kind pulses for each end, the status latched or not
            self.pulsed |= self.int_ctrl & (INT_ON | INT_EDGE) == INT_ON | INT_EDGE && self.let_out() != 0;
        }
    }

    fn work(&mut self, now: Time, us: u64, work: Work) {
        self.work = work;
        self.end = now.0.saturating_add(us.saturating_mul(self.cfg.ticks_per_us));
    }

    /// The flash back to its start: no choice made, nothing named, no error.
    fn flash_reset(&mut self) {
        self.error = false;
        self.wants = Wants::None;
        self.named = 0;
        self.half = 0;
        self.column = 0;
        self.extra = false;
        self.paired = false;
        self.port = Port::Closed;
    }

    fn want(&mut self, wants: Wants) {
        self.wants = wants;
        self.taken = 0;
        self.partial = 0;
    }

    /// The pages named, as the array numbers them.
    fn named_pages(&self) -> impl Iterator<Item = (usize, usize)> + use<> {
        let floor = usize::from(self.floor) * BLOCKS * PAGES;
        let (pages, n) = (self.pages, usize::from(self.named).min(2));
        (0..n).map(move |k| (k, floor + pages[k] as usize % (BLOCKS * PAGES)))
    }

    fn load(&mut self) {
        self.buffer.fill(ERASED);
        for (k, page) in self.named_pages() {
            self.array.read(page, &mut self.buffer[k * CELL..(k + 1) * CELL]);
            // a plane's extra bytes: the mark and the count's lowest byte, then its next two
            let n = !self.array.erases(page / PAGES);
            let at = 2 * CELL + 2 * k;
            self.buffer[at..at + 2].copy_from_slice(&[ERASE_MARK, n as u8]);
            self.buffer[at + 4..at + 6].copy_from_slice(&[(n >> 8) as u8, (n >> 16) as u8]);
        }
        self.n_reads += 1;
    }

    fn program(&mut self) {
        self.outcome = 0;
        for (k, page) in self.named_pages() {
            let cell = &self.buffer[k * CELL..(k + 1) * CELL];
            let mut good = self.array.program(page, cell);
            if self.paired {
                good &= self.array.program(page ^ 1, cell);
            }
            self.fail_unless(good, k);
        }
        self.n_programs += 1;
    }

    fn erase(&mut self) {
        self.outcome = 0;
        for (k, page) in self.named_pages() {
            let good = self.array.erase(page / PAGES);
            self.fail_unless(good, k);
        }
        self.n_erases += 1;
    }

    /// The outcome's bits: a failure, and its plane's.
    fn fail_unless(&mut self, good: bool, plane: usize) {
        if !good {
            self.outcome |= 1 | 2 << plane;
        }
    }

    fn command(&mut self, a: &Access, fx: &mut Effects, c: u8) {
        if self.work != Work::Idle && c != 0xFF {
            self.error = true;
            return;
        }
        match (self.sequence, c) {
            (_, 0xFF) => {
                self.flash_reset();
                self.work(a.time, SHORT_US, Work::Quiet);
            }
            (0x0E, 0x00) => self.half = 0,
            (0x10, 0x50) => self.half = 1024,
            (0x05 | 0x09, 0xA2) | (0x09, 0x22) => self.paired = true,
            (0x03, 0x3C) => self.extra = true,
            (0x12, 0x60) | (0x27, 0x60) => self.want(Wants::Page),
            (0x12, 0x30) if self.named != 0 => {
                self.load();
                self.work(a.time, READ_US, Work::Quiet);
            }
            (0x12, 0x05) => self.want(Wants::Column),
            (0x12, 0xE0) if self.named != 0 => self.port = Port::Reads,
            (0x1D, 0x80) => {
                if self.named == 0 {
                    self.buffer.fill(ERASED);
                }
                self.want(Wants::Both);
                self.port = Port::Writes;
            }
            (0x1D, 0x11) if self.named != 0 => self.work(a.time, SHORT_US, Work::Quiet),
            (0x1D, 0x10) if self.named != 0 => {
                self.program();
                self.port = Port::Closed;
                self.named = 0;
                self.work(a.time, PROGRAM_US, Work::Told);
            }
            (0x27, 0xD0) if self.named != 0 => {
                self.erase();
                self.named = 0;
                self.work(a.time, ERASE_US, Work::Told);
            }
            (0x31, 0x71) => self.port = Port::Outcome,
            (s, _) => {
                self.error = true;
                self.n_unmodelled += 1;
                if self.n_unmodelled == 1 {
                    fx.print(
                        Stream::Stderr,
                        format_args!(
                            "{}: command 0x{c:02X} in sequence 0x{s:02X} at pc=0x{:08X} is not modelled",
                            self.cfg.name, a.origin.pc
                        ),
                    );
                }
            }
        }
    }

    fn address(&mut self, b: u8) {
        let n = self.taken;
        self.taken = n.saturating_add(1);
        let page_byte = match (self.wants, n) {
            (Wants::Column | Wants::Both, 0) => {
                self.column = self.half + 4 * u16::from(b);
                return;
            }
            (Wants::Both, 1..=3) => n - 1,
            (Wants::Page, 0..=2) => n,
            _ => return,
        };
        self.partial |= u32::from(b) << (8 * page_byte);
        if page_byte == 2
            && let Some(p) = self.pages.get_mut(usize::from(self.named))
        {
            *p = self.partial;
            self.named += 1;
        }
    }

    /// The bytes the BCH code covers, and where the Hamming code's 7 start, of the bytes that pass.
    fn covered(&self) -> (Option<u16>, Option<u16>) {
        let n = self.ecc0 & ECC_COUNT;
        let bch = (self.ecc0 & ECC_BCH != 0)
            .then(|| n.checked_sub(BCH_BYTES as u16))
            .flatten();
        let hamming = (self.ecc0 & ECC_HAMMING != 0)
            .then(|| bch.unwrap_or(n).checked_sub(HAMMING_BYTES as u16 + 1))
            .flatten();
        (bch, hamming)
    }

    /// One byte past the codes.
    fn pass(&mut self, b: u8) {
        let at = self.codes.at;
        self.codes.at = at.saturating_add(1);
        self.codes.written |= b != ERASED;
        let (bch, hamming) = self.covered();
        if let Some(n) = bch {
            if at < n {
                self.codes.bch.take(b);
            } else if let Some(s) = self.codes.stored.get_mut(usize::from(at - n)) {
                *s = b;
            }
        }
        if let Some(i) = hamming.and_then(|h| at.checked_sub(h)) {
            if usize::from(i) < HAMMING_BYTES {
                self.codes.hamming = hamming_step(self.codes.hamming, b);
            } else if usize::from(i) == HAMMING_BYTES {
                self.codes.stored_hamming = b;
            }
        }
    }

    fn reading(&self) -> bool {
        self.ecc0 & ECC_READ != 0
    }

    fn bch_byte(&self, k: usize) -> u8 {
        let p = self.codes.bch.parity().get(k).copied().unwrap_or(0);
        if self.reading() {
            p ^ self.codes.stored.get(k).copied().unwrap_or(0)
        } else {
            p
        }
    }

    fn hamming_byte(&self) -> u8 {
        let h = self.codes.hamming ^ HAMMING_END;
        if self.reading() {
            h ^ self.codes.stored_hamming
        } else {
            h
        }
    }

    fn ecc_outcome(&self) -> u8 {
        let mut v = self.ecc1 & ECC1_KEPT;
        if self.codes.written {
            v |= ECC_WRITTEN;
        }
        if self.reading() && self.covered().0.is_some() && (0..BCH_BYTES).any(|k| self.bch_byte(k) != 0) {
            v |= ECC_ERROR;
        }
        v
    }

    /// The bytes an access of the data port passes.
    fn passes(&self, a: &Access) -> u32 {
        if self.read_address & ONE_BYTE != 0 {
            1
        } else {
            a.width.bytes().into()
        }
    }

    fn data_read(&mut self) -> u8 {
        let b = match self.port {
            Port::Reads => {
                let last = if self.extra { BUFFER } else { 2 * CELL };
                let b = self
                    .buffer
                    .get(usize::from(self.column))
                    .filter(|_| usize::from(self.column) < last)
                    .copied();
                self.column = self.column.saturating_add(1);
                b.unwrap_or(ERASED)
            }
            Port::Outcome => self.outcome,
            Port::Closed | Port::Writes => 0,
        };
        self.pass(b);
        b
    }

    fn data_write(&mut self, b: u8) {
        self.pass(b);
        if self.port == Port::Writes {
            if let Some(c) = self.buffer[..2 * CELL].get_mut(usize::from(self.column)) {
                *c = b;
            }
            self.column = self.column.saturating_add(1);
        }
    }

    /// The boot block's byte at `off`: the window's bottom shows floor 0's, its top the highest floor's.
    fn boot_byte(&self, off: u32) -> u8 {
        let floor = if off >= BOOT_TOP {
            usize::from((self.config & CONFIG_FLOORS) >> 4)
        } else {
            0
        };
        self.boot
            .get(floor * BOOT + off as usize % BOOT)
            .copied()
            .unwrap_or(ERASED)
    }

    /// A register as it reads.
    fn value(&self, off: u32) -> u16 {
        if off == reg::MODE {
            return u16::from(self.mode);
        }
        if !self.normal() || !self.floor_there() {
            return 0;
        }
        match off {
            reg::CHIP_ID => ID,
            reg::CHIP_ID_INVERSE => !ID,
            reg::TEST => self.test.into(),
            reg::BUS_LOCK => self.bus_lock.into(),
            reg::ENDIAN => self.endian,
            reg::FLOOR => self.floor.into(),
            reg::CONFIG => self.config.into(),
            reg::INT_CTRL => self.int_ctrl,
            reg::INT_STATUS => self.int_status.into(),
            reg::OUTPUT => self.output.into(),
            reg::READ_ADDRESS => self.read_address,
            reg::BURST => self.burst.into(),
            reg::UNNAMED_22 => self.unnamed[0].into(),
            reg::UNNAMED_76 => self.unnamed[1].into(),
            reg::SEQUENCE => self.sequence.into(),
            reg::CONTROL => {
                let ready = if self.work == Work::Idle { READY } else { 0 };
                let error = if self.error { SEQUENCE_ERROR } else { 0 };
                (self.control | ready | error).into()
            }
            reg::ECC0 => self.ecc0,
            reg::ECC1 => self.ecc_outcome().into(),
            reg::HAMMING => self.hamming_byte().into(),
            reg::PROTECTION => self.protection.into(),
            reg::DMA0 => self.dma[0],
            reg::DMA1 => self.dma[1],
            reg::POWER => (self.power | POWER_OK).into(),
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let v = self.value(a.off & !1);
        if a.width == Width::W8 {
            u32::from(v.to_le_bytes()[(a.off & 1) as usize])
        } else {
            v.into()
        }
    }

    /// One of the BCH code's bytes: byte registers side by side.
    fn rd_bch(&mut self, a: &Access, _: &mut Effects) -> u32 {
        if !self.normal() || !self.floor_there() {
            return 0;
        }
        let at = (a.off - reg::BCH) as usize;
        let byte = |k: usize| if k < BCH_BYTES { u32::from(self.bch_byte(k)) } else { 0 };
        if a.width == Width::W8 {
            byte(at)
        } else {
            byte(at) | byte(at + 1) << 8
        }
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let (b, h) = (v as u8, v as u16);
        match a.off {
            reg::MODE => {
                self.asked = if b & MODE_WRITE != 0 { b } else { 0 };
                // the latches clear by a 1 whatever the mode does
                self.mode &= !(b & MODE_LATCHES);
                return;
            }
            reg::MODE_CONFIRM => {
                let asked = core::mem::take(&mut self.asked);
                if asked != 0 && asked == !b {
                    self.enter(asked);
                }
                return;
            }
            _ => {}
        }
        if !self.normal() {
            return;
        }
        match a.off {
            reg::FLOOR => self.floor = b & 3,
            reg::OUTPUT => self.output = b & 7,
            _ if !self.floor_there() => {}
            reg::TEST => self.test = b,
            reg::BUS_LOCK => self.bus_lock = b,
            reg::ENDIAN => self.endian = h & 0x0101,
            reg::CONFIG => self.config = self.config & !CONFIG_FLOORS | b & CONFIG_FLOORS,
            reg::INT_CTRL => {
                self.int_ctrl = if a.width == Width::W8 {
                    self.int_ctrl & 0xFF00 | h & 0x3F
                } else {
                    h & 0xFF3F
                };
                // a source held off reads as not asking
                self.int_status &= self.int_ctrl as u8;
            }
            reg::READ_ADDRESS => self.read_address = h,
            reg::BURST => self.burst = b,
            reg::UNNAMED_22 => self.unnamed[0] = b,
            reg::UNNAMED_76 => self.unnamed[1] = b,
            reg::DATA_END => {
                if self.port != Port::Writes {
                    self.port = Port::Closed;
                }
            }
            reg::SEQUENCE => {
                self.sequence = b;
                self.named = 0;
                self.want(Wants::None);
            }
            reg::COMMAND => self.command(a, fx, b),
            reg::ADDRESS => self.address(b),
            reg::CONTROL => self.control = b & CONTROL_KEPT,
            reg::ECC0 => {
                self.ecc0 = h;
                self.codes = Codes::default();
            }
            reg::ECC1 => self.ecc1 = b & ECC1_KEPT,
            reg::PROTECTION => self.protection = b & 0x08 | self.protection & 0x08,
            reg::DMA0 => self.dma[0] = h & 0xF07F,
            reg::DMA1 => self.dma[1] = h & 0x03FF,
            reg::POWER => self.power = b & 0x0F,
            // the delay, the presets and the read-only registers
            _ => {}
        }
    }
}

regs! {
    /// The registers, offsets from [`REG_BASE`]; one neither the data sheet nor the driver names reaches the discovery
    /// hook.
    pub const REGS: RegTable<DocG3> = "DiskOnChip G3" {
        0x00 CHIP_ID          L1 off r(DocG3::rd);
        0x04 TEST             L1 off rw(DocG3::rd, DocG3::wr);
        0x06 BUS_LOCK         L1 off rw(DocG3::rd, DocG3::wr);
        0x08 ENDIAN           L0 off rw(DocG3::rd, DocG3::wr);
        0x0A FLOOR            L1 off rw(DocG3::rd, DocG3::wr);
        0x0C MODE             L1 off rw(DocG3::rd, DocG3::wr);
        0x0E CONFIG           L1 off rw(DocG3::rd, DocG3::wr);
        0x10 INT_CTRL         L1 off rw(DocG3::rd, DocG3::wr);
        0x14 OUTPUT           L0 off rw(DocG3::rd, DocG3::wr);
        0x1A READ_ADDRESS     L1 off rw(DocG3::rd, DocG3::wr);
        0x1C BURST            L0 off rw(DocG3::rd, DocG3::wr);
        0x1E DATA_END         L1 off w(DocG3::wr);
        0x20 INT_STATUS       L1 off r(DocG3::rd);
        0x22 UNNAMED_22       L0 off rw(DocG3::rd, DocG3::wr);
        0x32 SEQUENCE         L1 off rw(DocG3::rd, DocG3::wr);
        0x34 COMMAND          L1 off w(DocG3::wr);
        0x36 ADDRESS          L1 off w(DocG3::wr);
        0x38 CONTROL          L1 off rw(DocG3::rd, DocG3::wr);
        0x3E NOP              L1 off rw(DocG3::rd, DocG3::wr);
        0x40 ECC0             L1 off rw(DocG3::rd, DocG3::wr);
        0x42 ECC1             L1 off rw(DocG3::rd, DocG3::wr);
        0x44 ECC_PRESET       L0 off w(DocG3::wr);
        0x46 HAMMING          L1 off r(DocG3::rd);
        0x48 BCH_0            L1 off r(DocG3::rd_bch);
        0x4A BCH_2            L1 off r(DocG3::rd_bch);
        0x4C BCH_4            L1 off r(DocG3::rd_bch);
        0x4E BCH_6            L1 off r(DocG3::rd_bch);
        0x56 PROTECTION       L0 off rw(DocG3::rd, DocG3::wr);
        0x70 UNNAMED_70       L0 off r(DocG3::rd);
        0x72 MODE_CONFIRM     L1 off w(DocG3::wr);
        0x74 CHIP_ID_INVERSE  L1 off r(DocG3::rd);
        0x76 UNNAMED_76       L0 off rw(DocG3::rd, DocG3::wr);
        0x78 DMA0             L0 off rw(DocG3::rd, DocG3::wr);
        0x7A DMA1             L0 off rw(DocG3::rd, DocG3::wr);
        0x7C POWER            L0 off rw(DocG3::rd, DocG3::wr);
    }
}

/// The part of the window an offset is in.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Part {
    Boot,
    Data,
    Regs,
}

const fn part(off: u32) -> Part {
    match off % SPAN {
        o if o < DATA => Part::Boot,
        o if o < REG_BASE => Part::Data,
        o if o < BOOT_TOP => Part::Regs,
        _ => Part::Boot,
    }
}

impl Device for DocG3 {
    // Its known-limitations row is `ngfxe-part-mem::docg3`.
    const FIDELITY: Fidelity = Fidelity {
        device: "docg3",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time);
        let a = &Access {
            off: a.off % SPAN,
            ..*a
        };
        let part = part(a.off);
        if part != Part::Boot {
            self.asked = 0;
        }
        if self.asleep() {
            if a.off + u32::from(a.width.bytes()) == SPAN {
                self.wakes += 1;
                if self.wakes == 4 {
                    self.enter(MODE_NORMAL);
                }
            }
            return self.undriven(a);
        }
        let v = match part {
            Part::Boot => self.peek(a.off, a.width).unwrap_or(0),
            Part::Data if self.normal() && self.floor_there() => {
                (0..self.passes(a)).fold(0, |v, k| v | u32::from(self.data_read()) << (8 * k))
            }
            Part::Data => 0,
            Part::Regs => {
                let a = &Access {
                    off: a.off - REG_BASE,
                    ..*a
                };
                REGS.read(self, a, fx)
            }
        };
        self.on_bus(a, v);
        v
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        self.catch_up(a.time);
        let a = &Access {
            off: a.off % SPAN,
            ..*a
        };
        let part = part(a.off);
        if part != Part::Regs || a.off != REG_BASE + reg::MODE_CONFIRM {
            self.asked = 0;
        }
        self.on_bus(a, v);
        match part {
            Part::Boot => {}
            Part::Data if self.normal() && self.floor_there() => {
                for k in 0..self.passes(a) {
                    self.data_write((v >> (8 * k)) as u8);
                }
            }
            Part::Data => {}
            Part::Regs => {
                let a = &Access {
                    off: a.off - REG_BASE,
                    ..*a
                };
                REGS.write(self, a, v, fx);
            }
        }
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        let off = off % SPAN;
        match part(off) {
            Part::Boot => {
                Some((0..u32::from(w.bytes())).fold(0, |v, k| v | u32::from(self.boot_byte(off + k)) << (8 * k)))
            }
            Part::Data => None,
            Part::Regs => Some(self.value((off - REG_BASE) & !1).into()),
        }
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.clear();
        self.output = 1;
        self.config = CONFIG_WIDE;
        self.mode = MODE_BY_INPUT;
    }
}

impl Timed for DocG3 {
    fn next_due(&self) -> Time {
        if self.work == Work::Idle {
            Time::NEVER
        } else {
            Time(self.end)
        }
    }

    fn advance(&mut self, now: Time, _: &mut Ctx) {
        self.catch_up(now);
    }
}
