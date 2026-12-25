// SPDX-License-Identifier: MPL-2.0

//! The 7610's (WD2, `RH-51`) boot code from reset past the write that turns its MMU on to its power-on check's first
//! CBUS transfer, on the architecture core alone. Needs `--features wd2`. The core of the first build's installer
//! (`NGFXE_FIRMWARES`), 4.0421.4, is laid as the session lays it (`open::wd2`) with the variant the measured unit runs
//! ([`UNIT_VARIANT`]), and each NOR bank of the board's facts (`ngfxe-node-wd2`) is a die of `ngfxe-part-mem`'s NOR
//! model on a test bus, beside the SDRAM (16 MiB at `0x0A000000`) and the on-chip RAM the boot copies its flash
//! routines to. Every other address is a register that logs its accesses and reads zero, but for the six the boot
//! polls, each a declared stand-in ([`stand_in`]). The core (`Ti915tLe`, the die's identity, its two-level MMU) starts
//! at the reset vector in Supervisor mode, interrupts masked, the MMU off.
//!
//! - The boot: the NOR dies identified as the board's parts and set to burst, the SDRAM probed, the PLL set and
//!   locked, the clock switch's waits passed, the display started, the page directory written, then the MMU on; the
//!   register writes on the way, in order; the directory's entries counted, first level and second, as it comes on.
//!   Then the boot at virtual addresses on its own tables: its coprocessor operations, the MMU's walks and the TLB's
//!   work, its register writes, to the store that starts its power-on check's first CBUS transfer ([`CBUS_START`]),
//!   the boot's first with a start bit, where the run stops: the check needs the power chip, Timer0 and its interrupt,
//!   which a test bus does not give honestly. The node's trial (`wd2_boot`) runs on to the kernel's entry.
//! - With `NGFXE_ARM_REF` naming an isolated Python with Unicorn 2, the reference TI925T (`ngfxe_tests::tiku`) keeps
//!   step ([`Lockstep`]): each register and flash read answered the same, the path, every write and the registers
//!   compared, a check at the instruction that turns the MMU on among them. Its identity is answered with the die's:
//!   Unicorn's TI925T reads the main id `0x54029252`, the die `0x54029152`. Unicorn walks the same tables in its own
//!   memory, which takes every write the run makes; its memory hooks see physical addresses, as the test bus does.
//!   The core runs the two instructions after the MMU's switch as fetched before it (its regime lag), Unicorn under
//!   the new translation: the boot maps the megabyte they lie in onto itself for the switch, so both fetch the same
//!   words, and the trial checks that it does. Without the reference that leg is skipped.
//! - The boot's NOR parts list as the image holds it, and each part of it answered by a die of the NOR model on every
//!   chip select: the boot's own identification finds the part's row and goes on as the part's type takes it. The six
//!   Spansion parts the list tells apart by their extended id (autoselect words `0x0E` and `0x0F`) answer it as the
//!   list gives it (`NorConfig::device_words`); of those six only S29NS064J's ids are published ([`S29NS064J`]), so
//!   the other five are identified by the boot's own table alone.
//!
//! The trials are ignored: the default tier runs them. No firmware byte is kept.

use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Data, FetchRegion, StepResult, Ti915tIds, Ti915tLe, TiIds, WaitStates};
use ngfxe_desc::{ImageRole, ResolvedNode};
use ngfxe_device_bench::NullSink;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Ctx, FaultPolicy, Origin, Time, Width};
use ngfxe_emu_session::open::wd2::{Form, Named, named};
use ngfxe_node_wd2::{NorBank, RamWindow, board_facts};
use ngfxe_part_mem::nor::{CellOrder, Nor, NorConfig, NorGeometry, NorJedec, NorRegion, cmdset_for_mfr};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::loose::members;
use ngfxe_tests::tiku::Reference;
use ngfxe_tests::wd2::{
    BOOT_DIF, BOOT_FRAME, BOOT_WRITES, BUILD, CBUS_ADC, CBUS_CBAR, CBUS_CBDLR, CBUS_READY, CBUS_START, CBUS_START_BITS,
    CLOCK_STATUS, CLOCK_STATUS_READY, CP15_AFTER_MMU, CPSR_AT_RESET, CTR, DIE_ID, DIF, DIF_DRAINED, DIF_INIT2,
    DSPMIF_ID, ENTRY, FIRST_LEVEL, IDENTIFIED, INSTALLER, MCUPLL, MCUPLL_LOCK, MIDR, MMU_ON, NO_PART, NorPart, PARTS,
    PARTS_AT, S29NS064J, SDRAM_PROBED, SECOND_LEVEL, SRAM, TC_CTRL, TIMED, TLB_TO_CBUS, TTB, UNIT_VARIANT,
    UNKNOWN_PART, UNTIMED_PART, WALKS_TO_CBUS, WRITES_AFTER_MMU,
};
use serde_json::{Value, json};

/// The instructions run to the write that turns the MMU on, that one the last.
const STEPS: u64 = 46_324_583;
/// The instructions run to the store that starts the power-on check's CBUS transfer, that one the last.
const STEPS_TO_CBUS: u64 = 46_325_016;
/// A bound past which the run is taken for lost.
const STEPS_MAX: u64 = 50_000_000;
/// The instructions the reference runs between two checks, at most.
const BATCH: u64 = 1 << 16;

/// The ids the board's dies answer, by bank \[S\]: the parts list's Samsung rows are the dies' class, the unit's
/// `FLASH_config` words holding the Samsung timing's low bits (`0x2136`) on all three chip selects \[C:hw\]; D460, a
/// stack of two 128 Mbit dies, answers the 128 Mbit A-die's device id `22F8` on each (`ngfxe-parts`' `K8S2815ETA`
/// \[D\]), and D462, the 64 Mbit K8S6415ETA, `22FA`, as a flashing chart quotes for the same Nokia part \[D\]. No row
/// compares a Samsung part's word 3, which no one has read: zero.
const BOARD_IDS: [NorJedec; 3] = [
    NorJedec {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0,
    },
    NorJedec {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0,
    },
    NorJedec {
        mfr: 0x00EC,
        dev: 0x22FA,
        ext: 0,
    },
];

/// Each die's sector map: no datasheet of the board's dies is read, so the model takes 64 KiB sectors over the die,
/// one bank \[S\]. No command of the run programs or erases (checked), so the map reaches nothing.
const SECTOR: u32 = 0x1_0000;

/// The word that holds `UIFCBAR`.
const CBUS_WORD: u32 = CBUS_CBAR & !3;

/// The fetch handles of the SDRAM and the on-chip RAM (the dies take their bank's index).
const SDRAM_ID: u32 = 8;
const SRAM_ID: u32 = 9;

/// One register access in the test bus's log.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Rec {
    step: u64,
    pc: u32,
    write: bool,
    size: u8,
    addr: u32,
    value: u32,
}

/// A die on its bank.
struct Die {
    bank: NorBank,
    nor: Nor,
}

/// Where an address falls.
enum At {
    Nor(usize, u32),
    Sdram(usize),
    Sram(usize),
    Register,
}

/// The test bus: the NOR dies, the SDRAM, the on-chip RAM, and registers that log their accesses and read zero but
/// for the stand-ins.
struct Wd2Bus {
    ctx: Ctx,
    stores: Stores,
    dies: Vec<Die>,
    sdram_base: u32,
    sdram: Vec<u8>,
    sram: Vec<u8>,
    /// `TC_ctrl` as last written.
    tc_ctrl: u32,
    /// MCUPLL's control word as last written.
    pll: u32,
    /// DIF's `INIT2` as last written.
    init2: u32,
    /// The word of UIF's CBUS registers that holds `UIFCBAR`, as last written.
    cbus: u32,
    /// Every register access.
    log: Vec<Rec>,
    /// The register and flash reads since the reference's last check, for it to answer the same.
    reads: Vec<(u32, u8, u32)>,
    /// The writes since its last check, memory, flash and registers alike.
    writes: Vec<(u32, u8, u32)>,
    /// Translation-table reads: the instruction, the entry's physical address, its value.
    walks: Vec<(u64, u32, u32)>,
    /// The instruction running: its number and address.
    step: u64,
    pc: u32,
    /// The first CBUS transfer the boot starts (a write to `UIFCBAR` with a start bit): its instruction's number and
    /// address, the address register's value and the length register's.
    cbus_start: Option<CbusStart>,
    /// The CBUS length register (`UIFCBDLR`, the other half of `UIFCBAR`'s word) as last written.
    cbdlr: u16,
    /// The MMU's start, once seen.
    mmu_on: Option<MmuOn>,
    /// Each coprocessor 15 instruction run after the MMU's start: its number, address and opcode.
    cp15: Vec<(u64, u32, u32)>,
}

/// The first CBUS transfer a run starts.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct CbusStart {
    step: u64,
    pc: u32,
    cbar: u16,
    cbdlr: u16,
}

/// A width of `size` bytes.
fn width(size: u8) -> Width {
    match size {
        1 => Width::W8,
        2 => Width::W16,
        _ => Width::W32,
    }
}

/// The bits a `size`-byte access carries.
fn mask(size: u8) -> u32 {
    if size >= 4 { u32::MAX } else { (1 << (8 * size)) - 1 }
}

impl Wd2Bus {
    /// The bus with `slot` (the boot slot, the banks end to end) laid in a die per bank, each answering `ids`, and
    /// `words` as its device id's words 2 and 3 where given.
    fn new(
        slot: &[u8],
        banks: &[NorBank],
        ids: &[NorJedec],
        words: Option<[u16; 2]>,
        sdram: RamWindow,
    ) -> Result<Self, Failed> {
        let mut ctx = Ctx::new("wd2-test-bus");
        // an identifier word the model does not declare reads zero, counted (the runner's policy)
        ctx.fx.set_fault_policy(FaultPolicy::Zero);
        let mut stores = Stores::new();
        let mut dies = Vec::new();
        let mut at = 0usize;
        for (bank, id) in banks.iter().zip(ids) {
            let cmdset = cmdset_for_mfr(id.mfr).ok_or_else(|| fail(format!("no command set for {:04X}", id.mfr)))?;
            let store = stores.add_zeroed("nor", bank.bytes as usize);
            let map = [NorRegion {
                first_off: 0,
                sector_bytes: SECTOR,
                count: bank.bytes / SECTOR,
            }];
            let cfg = NorConfig {
                name: "nor",
                geom: NorGeometry::new("the board's die (sector map not read)", &map, bank.bytes, bank.bytes),
                cmdset,
                jedec: *id,
                device_words: words,
                order: CellOrder::Le,
                ..NorConfig::default()
            };
            let nor = Nor::new(cfg, &mut stores, store).map_err(|e| fail(format!("{:?}: {e:?}", bank.refdes)))?;
            let n = bank.bytes as usize;
            stores.bytes_mut(store).copy_from_slice(&slot[at..at + n]);
            at += n;
            dies.push(Die { bank: *bank, nor });
        }
        Ok(Self {
            ctx,
            stores,
            dies,
            sdram_base: sdram.base,
            sdram: vec![0; sdram.bytes as usize],
            sram: vec![0; SRAM.1 as usize],
            tc_ctrl: 0,
            pll: 0,
            init2: 0,
            cbus: 0,
            log: Vec::new(),
            reads: Vec::new(),
            writes: Vec::new(),
            walks: Vec::new(),
            step: 0,
            pc: 0,
            cbus_start: None,
            cbdlr: 0,
            mmu_on: None,
            cp15: Vec::new(),
        })
    }

    fn at(&self, pa: u32) -> At {
        if let Some(i) = self
            .dies
            .iter()
            .position(|d| pa.wrapping_sub(d.bank.base) < d.bank.bytes)
        {
            return At::Nor(i, pa - self.dies[i].bank.base);
        }
        if (pa.wrapping_sub(self.sdram_base) as usize) < self.sdram.len() {
            return At::Sdram((pa - self.sdram_base) as usize);
        }
        if pa.wrapping_sub(SRAM.0) < SRAM.1 {
            return At::Sram((pa - SRAM.0) as usize);
        }
        At::Register
    }

    /// The bytes behind fetch handle `id`.
    fn backing(&self, id: u32) -> &[u8] {
        match id {
            SDRAM_ID => &self.sdram,
            SRAM_ID => &self.sram,
            i => self.stores.bytes(self.dies[i as usize].nor.store()),
        }
    }

    /// One access to die `i` through its own path, in the device bracket.
    fn die_access(&mut self, i: usize, off: u32, size: u8, write: Option<u32>, origin: &Origin) -> u32 {
        let ac = AccessCtx {
            origin: *origin,
            ..AccessCtx::harness(Time(self.step))
        };
        let kind = if write.is_some() {
            AccessKind::Write
        } else {
            AccessKind::Read
        };
        let a = Access::new(&ac, AddrSpace::Data, off, width(size), kind);
        let cb = self.ctx.fx.enter_callback(write.is_some());
        let nor = &mut self.dies[i].nor;
        let v = match write {
            Some(v) => {
                nor.write(&a, v, &mut self.stores, &mut self.ctx.fx);
                0
            }
            None => nor.read(&a, &self.stores, &mut self.ctx.fx),
        };
        if self.ctx.fx.leave_callback(cb) {
            self.ctx.drain(&mut NullSink);
        }
        v
    }

    fn record(&mut self, write: bool, size: u8, addr: u32, value: u32) {
        self.log.push(Rec {
            step: self.step,
            pc: self.pc,
            write,
            size,
            addr,
            value,
        });
    }

    fn read(&mut self, pa: u32, size: u8, origin: &Origin) -> u32 {
        let a = pa & !(u32::from(size) - 1);
        let plain =
            |m: &[u8], off: usize| (0..usize::from(size)).fold(0, |v, k| v | (u32::from(m[off + k]) << (8 * k)));
        match self.at(a) {
            At::Nor(i, off) => {
                let v = self.die_access(i, off, size, None, origin);
                self.reads.push((pa, size, v));
                v
            }
            At::Sdram(off) => plain(&self.sdram, off),
            At::Sram(off) => plain(&self.sram, off),
            At::Register => {
                let v = (stand_in(self, a & !3).unwrap_or(0) >> (8 * (a & 3))) & mask(size);
                self.record(false, size, pa, v);
                self.reads.push((pa, size, v));
                v
            }
        }
    }

    fn write(&mut self, pa: u32, size: u8, value: u32, origin: &Origin) {
        let a = pa & !(u32::from(size) - 1);
        self.writes.push((pa, size, value));
        let plain = |m: &mut [u8], off: usize| {
            for k in 0..usize::from(size) {
                m[off + k] = (value >> (8 * k)) as u8;
            }
        };
        match self.at(a) {
            At::Nor(i, off) => {
                self.die_access(i, off, size, Some(value), origin);
            }
            At::Sdram(off) => plain(&mut self.sdram, off),
            At::Sram(off) => plain(&mut self.sram, off),
            At::Register => {
                let shift = 8 * (a & 3);
                let lanes = mask(size) << shift;
                let merge = |old: u32| (old & !lanes) | ((value << shift) & lanes);
                match a & !3 {
                    TC_CTRL => self.tc_ctrl = merge(self.tc_ctrl),
                    MCUPLL => self.pll = merge(self.pll),
                    DIF_INIT2 => self.init2 = merge(self.init2),
                    CBUS_WORD => self.cbus = merge(self.cbus),
                    _ => {}
                }
                if (pa, size) == (CBUS_CBDLR, 2) {
                    self.cbdlr = value as u16;
                }
                if (pa, size) == (CBUS_CBAR, 2) && value & CBUS_START_BITS != 0 && self.cbus_start.is_none() {
                    self.cbus_start = Some(CbusStart {
                        step: self.step,
                        pc: self.pc,
                        cbar: value as u16,
                        cbdlr: self.cbdlr,
                    });
                }
                self.record(true, size, pa, value);
            }
        }
    }

    /// The word at `pa` of a memory (a NOR die's array, the SDRAM, the on-chip RAM), unlogged; `None` off them.
    fn word(&self, pa: u32) -> Option<u32> {
        let (m, o) = match self.at(pa) {
            At::Nor(i, o) => (self.backing(i as u32), o as usize),
            At::Sdram(o) => (&self.sdram[..], o),
            At::Sram(o) => (&self.sram[..], o),
            At::Register => return None,
        };
        let b = m.get(o..o + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// The word at `pa` of the SDRAM, unlogged; `None` off it.
    fn sdram_word(&self, pa: u32) -> Option<u32> {
        let o = pa.checked_sub(self.sdram_base)? as usize;
        let b = self.sdram.get(o..o + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// The halfword at `pa` of a memory, unlogged; `None` off them.
    fn half(&self, pa: u32) -> Option<u16> {
        let (m, o) = match self.at(pa) {
            At::Nor(i, o) => (self.backing(i as u32), o as usize),
            At::Sdram(o) => (&self.sdram[..], o),
            At::Sram(o) => (&self.sram[..], o),
            At::Register => return None,
        };
        Some(u16::from_le_bytes([*m.get(o)?, *m.get(o + 1)?]))
    }

    /// Whether the halfwords at `pa` are a Thumb BL's two halves.
    fn bl_halves(&self, pa: u32) -> bool {
        matches!((self.half(pa), self.half(pa + 2)), (Some(a), Some(b)) if a >> 11 == 0x1E && b >> 11 == 0x1F)
    }

    /// The die the instruction at `pa` is fetched from, when that die is not answering its array.
    fn fetch_off_array(&self, pa: u32) -> Option<usize> {
        match self.at(pa) {
            At::Nor(i, off) if !self.dies[i].nor.reads_array(off, self.step) => Some(i),
            _ => None,
        }
    }
}

/// The registers that answer other than zero, each a stand-in for a model the node will give, with its basis:
///
/// - `TC_ctrl` reads the word last written to it, as TIKU's memory controller keeps what is written (`ngfxe-ip-tiku`'s
///   `tc.rs`) \[S\]: the boot reads its own bit 11 back.
/// - MCUPLL reads the word last written to it with its lock bit set: the UPP's PLL sets the bit once its settle time
///   has passed (`ngfxe-ip-upp`'s `pll.rs`) \[S\], and this bus keeps no time.
/// - The system controller's clock status reads both bits the clock switch waits for: the phone passes both waits
///   \[S\].
/// - UIF's `UIFCBAR` reads the halfword last written to it with READY set, as the UPP's CBUS master answers once its
///   transfer's bit time has passed (`ngfxe-ip-upp`'s `uif/cbus.rs`: READY is never stored) \[S\]: this bus keeps no
///   time, and no UEM answers. The other half of its word, `UIFCBDLR`, reads zero.
/// - DIF's `INIT2` reads the word last written to it with its drained bit set, as `ngfxe-ip-wd2`'s DIF does, the
///   PDA generation's display port with the same three registers and the same start \[D\]: no panel drains it here.
/// - DSPMIF's id reads the die id taken for the 7610 ([`DIE_ID`]) \[S\].
fn stand_in(bus: &Wd2Bus, word: u32) -> Option<u32> {
    match word {
        TC_CTRL => Some(bus.tc_ctrl),
        MCUPLL => Some(bus.pll | MCUPLL_LOCK),
        CLOCK_STATUS => Some(CLOCK_STATUS_READY),
        DIF_INIT2 => Some(bus.init2 | DIF_DRAINED),
        CBUS_WORD => Some((bus.cbus & !(0xFFFF | CBUS_READY << 16)) | CBUS_READY << 16),
        DSPMIF_ID => Some(DIE_ID),
        _ => None,
    }
}

impl ArmBus for Wd2Bus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        let (base, size, id) = match self.at(pa) {
            At::Nor(i, _) => (self.dies[i].bank.base, self.dies[i].bank.bytes, i as u32),
            At::Sdram(_) => (self.sdram_base, self.sdram.len() as u32, SDRAM_ID),
            At::Sram(_) => (SRAM.0, SRAM.1, SRAM_ID),
            At::Register => return None,
        };
        Some(FetchRegion {
            base,
            mask: size - 1,
            id,
            waits: WaitStates::ZERO,
        })
    }
    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        let m = self.backing(id);
        let a = off as usize;
        [m[a], m[a + 1], m[a + 2], m[a + 3]]
    }
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        let m = self.backing(id);
        let a = off as usize;
        [m[a], m[a + 1]]
    }
    fn table_read(&mut self, pa: u32) -> Data {
        let v = self.read(pa, 4, &Origin::default());
        self.walks.push((self.step, pa, v));
        Data::ok(v)
    }
    fn read32(&mut self, pa: u32, origin: &Origin) -> Data {
        Data::ok(self.read(pa, 4, origin))
    }
    fn read16(&mut self, pa: u32, origin: &Origin) -> Data {
        Data::ok(self.read(pa, 2, origin))
    }
    fn read8(&mut self, pa: u32, origin: &Origin) -> Data {
        Data::ok(self.read(pa, 1, origin))
    }
    fn write32(&mut self, pa: u32, value: u32, origin: &Origin) -> Ack {
        self.write(pa, 4, value, origin);
        Ack::OK
    }
    fn write16(&mut self, pa: u32, value: u16, origin: &Origin) -> Ack {
        self.write(pa, 2, u32::from(value), origin);
        Ack::OK
    }
    fn write8(&mut self, pa: u32, value: u8, origin: &Origin) -> Ack {
        self.write(pa, 1, u32::from(value), origin);
        Ack::OK
    }
}

impl ngfxe_emu_core::StepCrossing for Wd2Bus {}

/// The first build's installer under the firmware root, checked against its pins.
fn installer(fw: &Corpus) -> Result<Vec<u8>, Failed> {
    let bytes = fw.read(INSTALLER).map_err(fail)?;
    let pins = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .and_then(|(_, b)| b.pins)
        .ok_or_else(|| fail(format!("{BUILD}: no pins (the wd2 family)")))?;
    if (bytes.len() as u64, sha256_hex(&bytes).to_string())
        != (pins.package.digest.size, pins.package.digest.sha256.to_owned())
    {
        return Err(fail(format!("{INSTALLER}: not the installer {BUILD}'s pins name")));
    }
    Ok(bytes)
}

/// The installer's core and the unit's variant named and laid as the session lays them, in the board's boot slot.
fn laid(fw: &Corpus, c: &mut Checks) -> Result<(Box<Named>, Vec<NorBank>, RamWindow), Failed> {
    let core = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .and_then(|(_, b)| b.pins)
        .and_then(|p| p.member(ImageRole::Mcu))
        .expect("its core's file");
    let files = members(&installer(fw)?, None, &[core, UNIT_VARIANT]).map_err(fail)?;
    let n = named(core, &files[0].1, Some((UNIT_VARIANT, &files[1].1)), None)
        .map_err(|e| fail(format!("{:?}", e.lines)))?;
    c.ok(
        &format!("the installer's core {core} with {UNIT_VARIANT}, laid as the session lays them"),
        matches!(&n.read.form, Form::Core { variant: Some(v) } if v == UNIT_VARIANT),
    )?;
    let board = n.resolution.resolved.board;
    let node = ResolvedNode::of(board, ngfxe_node_wd2::NODE).ok_or_else(|| fail("no wd2 node"))?;
    let facts = board_facts(&node).map_err(fail)?;
    let banks: Vec<(u32, u32)> = facts.banks.iter().map(|b| (b.base, b.bytes)).collect();
    let dies: Vec<(u32, u32)> = n.dies.iter().map(|d| (d.base, d.bytes)).collect();
    c.ok(
        &format!(
            "{}'s NOR banks from its facts, the dies the slot is laid on: {banks:x?}",
            board.id
        ),
        banks == dies && n.media.media[0].bytes.len() == facts.nor_bytes(),
    )?;
    Ok((n, facts.banks, facts.sdram))
}

/// How a run from reset ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum End {
    /// The write that turned the MMU on, after this many instructions.
    MmuOn(u64),
    /// The first CBUS transfer started, after this many instructions.
    Cbus(u64),
    /// The stop address reached, after this many instructions.
    At(u32, u64),
}

/// The MMU's start as a run saw it: the instruction that turned it on, the registers the translation obeyed then, the
/// directory's entries counted at that moment, and where the new translation puts the two instructions after the
/// write, which the core runs as fetched before it (its regime lag).
#[derive(Clone, Debug, PartialEq, Eq)]
struct MmuOn {
    step: u64,
    pc: u32,
    ttb: u32,
    dacr: u32,
    control: u32,
    first: [u32; 4],
    second: [u32; 4],
    lag: [(u32, Option<u32>); 2],
}

/// The physical address of the instruction or datum at `va`, as the core's MMU translates it now (the tables as they
/// stand, not its TLB); `None` where they map nothing.
fn pa_of(cpu: &Arm<Ti915tLe, Wd2Bus>, bus: &Wd2Bus, va: u32) -> Option<u32> {
    cpu.mmu().peek_pa(va, |at| bus.word(at))
}

/// Whether `op` is an `MCR` or `MRC` to coprocessor 15 (in the ARM state).
const fn is_cp15(op: u32) -> bool {
    op & 0x0F00_0F10 == 0x0E00_0F10 && op >> 28 != 0xF
}

/// The core out of reset as the die's: vector 0, Supervisor mode, interrupts masked, the MMU off. Boxed: the trials'
/// frames stay small.
fn core_at_reset() -> Box<Arm<Ti915tLe, Wd2Bus>> {
    let mut cpu: Box<Arm<Ti915tLe, Wd2Bus>> = Box::new(Arm::new());
    cpu.reset(ENTRY);
    cpu
}

/// The reference keeping step with the core. The instructions since the last check run on it at once, [`BATCH`] at
/// most, each register and flash read answered as the core's was, in order; then the path they took (each one's
/// address), every write in order and the registers after the last are compared with the core's. From the core's
/// instruction `alone_from` on, each instruction is checked alone, as TIKU's trial checks each.
struct Lockstep {
    rf: Reference,
    alone_from: u64,
    /// The core's count of instructions at the last check.
    since: u64,
    /// The address of each instruction since, as the reference counts them: a Thumb BL pair once.
    pcs: Vec<u32>,
    /// The checks passed.
    checks: u64,
    /// The Thumb BL pairs run.
    pairs: u64,
    /// The check that failed: the core's counts at its start and its end.
    lost: Option<(u64, u64)>,
}

impl Lockstep {
    /// The reference started and set up as `bus` and `cpu` stand; `None` without `NGFXE_ARM_REF`.
    fn start(
        bus: &Wd2Bus,
        cpu: &Arm<Ti915tLe, Wd2Bus>,
        alone_from: u64,
        c: &mut Checks,
    ) -> Result<Option<Self>, Failed> {
        let Some(mut rf) = Reference::start()? else {
            return Ok(None);
        };
        reference_up(&mut rf, bus, cpu, c)?;
        Ok(Some(Self {
            rf,
            alone_from,
            since: 0,
            pcs: Vec::new(),
            checks: 0,
            pairs: 0,
            lost: None,
        }))
    }

    /// Whether the instructions since the last check are checked now, after the core's `n`th.
    fn due(&self, n: u64) -> bool {
        n >= self.alone_from || n - self.since >= BATCH
    }

    /// The instructions since the last check, to the core's `n`th, run on the reference and compared.
    fn check(&mut self, cpu: &Arm<Ti915tLe, Wd2Bus>, bus: &mut Wd2Bus, n: u64) -> Result<(), Failed> {
        if self.pcs.is_empty() {
            return Ok(());
        }
        if let Err(e) = self.compare(cpu, bus, n) {
            self.lost = Some((self.since, n));
            return Err(e);
        }
        self.checks += 1;
        self.since = n;
        self.pcs.clear();
        bus.reads.clear();
        bus.writes.clear();
        Ok(())
    }

    fn compare(&mut self, cpu: &Arm<Ti915tLe, Wd2Bus>, bus: &Wd2Bus, n: u64) -> Result<(), Failed> {
        let at = match self.pcs[..] {
            [pc] => format!("instruction {n} at {pc:#010x}"),
            _ => format!("instructions {} to {n}", self.since + 1),
        };
        let reads: Vec<[u32; 3]> = bus.reads.iter().map(|&(a, s, v)| [a, u32::from(s), v]).collect();
        let got = self
            .rf
            .ask(&json!({"op": "run", "count": self.pcs.len(), "reads": reads}))
            .map_err(|e| fail(format!("{at}: {}", e.message().unwrap_or_default())))?;
        let path: Vec<u8> = self.pcs.iter().flat_map(|pc| pc.to_le_bytes()).collect();
        if got["ran"].as_u64() != Some(self.pcs.len() as u64)
            || got["path"].as_str() != Some(sha256_hex(&path).to_string().as_str())
        {
            return Err(fail(format!(
                "{at}: the reference ran {} instructions by another path",
                got["ran"]
            )));
        }
        let theirs: Vec<(u32, u8, u32)> = words(&got["writes"])
            .chunks(3)
            .map(|w| (w[0], w[1] as u8, w[2]))
            .collect();
        if theirs != bus.writes {
            let k = theirs.iter().zip(&bus.writes).take_while(|(a, b)| a == b).count();
            return Err(fail(format!(
                "{at}: write {k} differs: the core's {:x?} of {}, the reference's {:x?} of {}",
                bus.writes.get(k),
                bus.writes.len(),
                theirs.get(k),
                theirs.len()
            )));
        }
        let regs = words(&got["r"]);
        let cpsr = got["cpsr"].as_u64().unwrap_or_default() as u32;
        if regs != cpu.regs().r || cpsr != cpu.cpsr() {
            return Err(fail(format!(
                "{at}: the core's r0-r15 {:08x?} CPSR {:#010x}, the reference's {regs:08x?} CPSR {cpsr:#010x}",
                cpu.regs().r,
                cpu.cpsr()
            )));
        }
        Ok(())
    }
}

/// The numbers of a JSON array, nested arrays flattened.
fn words(v: &Value) -> Vec<u32> {
    match v {
        Value::Array(a) => a.iter().flat_map(words).collect(),
        v => vec![v.as_u64().unwrap_or_default() as u32],
    }
}

/// The MMU's start as the run sees it after the instruction that turned it on, the `n`th, at `pc`.
fn mmu_on(cpu: &Arm<Ti915tLe, Wd2Bus>, bus: &Wd2Bus, n: u64, pc: u32) -> Result<MmuOn, Failed> {
    let m = cpu.mmu();
    let (first, second) = directory(bus, m.ttb())?;
    // the two instructions after the write
    let lag = [4, 8].map(|k| (pc + k, pa_of(cpu, bus, pc + k)));
    Ok(MmuOn {
        step: n,
        pc,
        ttb: m.ttb(),
        dacr: m.dacr(),
        control: ngfxe_cpu_arm::cp::Ti925tCp15::control(cpu.cp15()),
        first,
        second,
        lag,
    })
}

/// Runs from reset until the PC reaches `stop`, or the MMU is on (`past_mmu` false), or the first CBUS transfer starts
/// (`past_mmu` true), `lock` keeping step; `on_step` sees the core before each instruction. The instructions after the
/// MMU's start are fetched at their virtual addresses: the trial's checks read them where the tables place them.
fn run(
    cpu: &mut Arm<Ti915tLe, Wd2Bus>,
    bus: &mut Wd2Bus,
    mut lock: Option<&mut Lockstep>,
    stop: &[u32],
    past_mmu: bool,
    mut on_step: impl FnMut(&Arm<Ti915tLe, Wd2Bus>),
) -> Result<End, Failed> {
    let mut n = 0u64;
    let mut ring = [0u32; 64];
    loop {
        let pc = cpu.pc();
        if stop.contains(&pc) {
            if let Some(l) = lock.as_deref_mut() {
                l.check(cpu, bus, n)?;
            }
            return Ok(End::At(pc, n));
        }
        if n >= STEPS_MAX {
            let last: Vec<String> = bus.log.iter().rev().take(12).map(|r| format!("{r:x?}")).collect();
            return Err(fail(format!(
                "not done after {n} instructions: at {pc:#010x}; the last PCs {ring:08x?}; the last register accesses \
                 {last:?}"
            )));
        }
        let on = cpu.mmu().enabled();
        let pa = if on { pa_of(cpu, bus, pc) } else { Some(pc) };
        if let Some(i) = pa.and_then(|pa| bus.fetch_off_array(pa)) {
            return Err(fail(format!(
                "instruction {}: fetched at {pc:#010x} from {:?}, which is not answering its array",
                n + 1,
                bus.dies[i].bank.refdes
            )));
        }
        if on
            && !cpu.is_thumb()
            && let Some(op) = pa.and_then(|pa| bus.word(pa))
            && is_cp15(op)
        {
            bus.cp15.push((n + 1, pc, op));
        }
        // the reference runs a Thumb BL's two halves as one instruction (QEMU's Thumb-1 decoder takes the pair whole
        // unless the first half ends a page, 1 KiB of virtual addresses on the model); the core runs two, as the ARM9
        // does
        let pair = cpu.is_thumb() && pc & 0x3FF != 0x3FE && pa.is_some_and(|pa| bus.bl_halves(pa));
        let (reads, writes) = (bus.reads.len(), bus.writes.len());
        for _ in 0..=u8::from(pair) {
            let at = cpu.pc();
            ring[(n % 64) as usize] = at;
            on_step(cpu);
            n += 1;
            bus.step = n;
            bus.pc = at;
            let r = cpu.step(bus);
            if r != StepResult::Ran {
                return Err(fail(format!(
                    "instruction {n} at {at:#010x}: {r:?} ({:?})",
                    cpu.counts().last_abort
                )));
            }
        }
        let quiet = bus.reads.len() == reads && bus.writes.len() == writes;
        // the MMU turned on or off by this instruction: the reference is checked there
        let switched = cpu.mmu().enabled() != on;
        if switched && !on && bus.mmu_on.is_none() {
            bus.mmu_on = Some(mmu_on(cpu, bus, n, pc)?);
        }
        let ended = past_mmu && bus.cbus_start.is_some();
        match lock.as_deref_mut() {
            Some(l) => {
                l.pcs.push(pc);
                l.pairs += u64::from(pair);
                if l.due(n) || switched || ended {
                    l.check(cpu, bus, n)?;
                }
            }
            None => {
                bus.reads.clear();
                bus.writes.clear();
            }
        }
        if !past_mmu && cpu.mmu().enabled() {
            return Ok(End::MmuOn(n));
        }
        if ended {
            return Ok(End::Cbus(n));
        }
        if quiet && cpu.pc() == pc {
            return Err(fail(format!("instruction {n}: the loop at {pc:#010x}")));
        }
    }
}

/// The spans between the bus's memories below `0x10000000`: the reference's register spaces.
fn register_spans(bus: &Wd2Bus) -> Vec<(u32, u32)> {
    let mut mem: Vec<(u32, u32)> = bus.dies.iter().map(|d| (d.bank.base, d.bank.bytes)).collect();
    mem.push((bus.sdram_base, bus.sdram.len() as u32));
    mem.push(SRAM);
    mem.sort_unstable();
    let mut out = Vec::new();
    let mut at = 0u32;
    for (b, s) in mem {
        if b > at {
            out.push((at, b - at));
        }
        at = b + s;
    }
    out.push((at, 0x1000_0000 - at));
    out
}

/// The reference set up as the test bus: the dies' bytes as memory whose reads the core's dies answer, the SDRAM and
/// on-chip RAM, the register spaces, the die's identity, the core's registers.
fn reference_up(r: &mut Reference, bus: &Wd2Bus, cpu: &Arm<Ti915tLe, Wd2Bus>, c: &mut Checks) -> Result<(), Failed> {
    for (i, d) in bus.dies.iter().enumerate() {
        let (base, size) = (d.bank.base, d.bank.bytes);
        r.ask(&json!({"op": "map", "base": base, "size": size}))?;
        for (k, chunk) in bus.backing(i as u32).chunks(1 << 20).enumerate() {
            r.ask(&json!({"op": "write", "addr": base + (k as u32) * (1 << 20), "hex": ngfxe_digest::Hex(chunk).to_string()}))?;
        }
        r.ask(&json!({"op": "rom", "base": base, "size": size}))?;
    }
    r.ask(&json!({"op": "map", "base": bus.sdram_base, "size": bus.sdram.len()}))?;
    r.ask(&json!({"op": "map", "base": SRAM.0, "size": SRAM.1}))?;
    for (base, size) in register_spans(bus) {
        r.ask(&json!({"op": "mmio", "base": base, "size": size}))?;
    }
    // the identity: MIDR and CTR (c0, c0, opcode 2 0 and 1)
    let ids = r.ask(&json!({"op": "cp15", "set": [[0, 0, 0, 0, MIDR], [0, 0, 0, 1, CTR]]}))?;
    let (was, now) = (words(&ids["was"]), words(&ids["now"]));
    c.ok(
        &format!(
            "the reference's identity answered with the die's: its main id {:#010x} read as {MIDR:#010x}, its cache \
             type {:#010x} as {CTR:#010x}",
            was[0], was[1]
        ),
        now == [MIDR, CTR],
    )?;
    r.ask(&json!({"op": "regs", "r": cpu.regs().r.to_vec(), "cpsr": cpu.cpsr()}))?;
    Ok(())
}

/// The run again from reset, each instruction after the core's `from`th checked alone: the one a check of many found
/// a difference in (`e`).
fn again(slot: &[u8], banks: &[NorBank], sdram: RamWindow, from: u64, e: &Failed, c: &mut Checks) -> Failed {
    let alone = (|| {
        let mut bus = Wd2Bus::new(slot, banks, &BOARD_IDS, None, sdram)?;
        let mut cpu = core_at_reset();
        let mut lock =
            Lockstep::start(&bus, &cpu, from, c)?.ok_or_else(|| fail("the reference did not start again"))?;
        run(&mut cpu, &mut bus, Some(&mut lock), &[], true, |_| {})
    })();
    let e = e.message().unwrap_or_default();
    match alone {
        Err(alone) => fail(format!(
            "{e}; from reset again, each instruction after {from} checked alone: {}",
            alone.message().unwrap_or_default()
        )),
        Ok(end) => fail(format!(
            "{e}; from reset again, each instruction after {from} checked alone, none differed ({end:?})"
        )),
    }
}

/// The page directory at `ttb` counted: its first-level entries by kind (fault, coarse, section, fine), and the
/// entries of its coarse tables by kind (fault, large, small, tiny).
fn directory(bus: &Wd2Bus, ttb: u32) -> Result<([u32; 4], [u32; 4]), Failed> {
    let word = |pa: u32| {
        bus.sdram_word(pa)
            .ok_or_else(|| fail(format!("the directory at {pa:#010x}: off the SDRAM")))
    };
    let mut first = [0; 4];
    let mut second = [0; 4];
    for i in 0..4096 {
        let e = word(ttb + 4 * i)?;
        first[(e & 3) as usize] += 1;
        if e & 3 == 1 {
            for k in 0..256 {
                second[(word((e & !0x3FF) + 4 * k)? & 3) as usize] += 1;
            }
        }
    }
    Ok((first, second))
}

fn boot(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (n, banks, sdram) = laid(fw, c)?;
    let slot = n.media.media[0].bytes.to_vec();
    drop(n);
    let mut bus = Wd2Bus::new(&slot, &banks, &BOARD_IDS, None, sdram)?;
    let mut cpu = core_at_reset();
    c.ok(
        "the core at the reset vector, Supervisor, interrupts masked, the MMU off",
        cpu.cpsr() == CPSR_AT_RESET && cpu.pc() == ENTRY && !cpu.mmu().enabled(),
    )?;
    c.ok(
        &format!("the core's identity the die's: main id {MIDR:#010x}, cache type {CTR:#010x}"),
        cpu.cp15().midr() == MIDR && <Ti915tIds as TiIds>::CTR == CTR,
    )?;
    let mut lock = Lockstep::start(&bus, &cpu, u64::MAX, c)?;
    if lock.is_none() {
        say("NGFXE_ARM_REF is not set: the lockstep against the reference is SKIPPED");
    }
    let started = std::time::Instant::now();
    let mut kinds = Vec::new();
    let mut probed = Vec::new();
    let ran = run(&mut cpu, &mut bus, lock.as_mut(), &[], true, |cpu| match cpu.pc() {
        IDENTIFIED => kinds.push(cpu.gpr(0)),
        SDRAM_PROBED => probed.push(cpu.gpr(0)),
        _ => {}
    });
    let end = match ran {
        Ok(end) => end,
        Err(e) => {
            return Err(match lock.and_then(|l| l.lost) {
                Some((from, to)) if to - from > 1 => again(&slot, &banks, sdram, from, &e, c),
                _ => e,
            });
        }
    };
    let took = started.elapsed();
    let mmu = bus.mmu_on.clone().ok_or_else(|| fail("the MMU never turned on"))?;
    c.ok(
        &format!(
            "the MMU on by the write at {MMU_ON:#x}, instruction {STEPS} (the run's {})",
            mmu.step
        ),
        mmu.step == STEPS && mmu.pc == MMU_ON,
    )?;
    c.ok(
        &format!(
            "the two instructions after it, which the core runs as fetched before the write (its regime lag), lie in \
             the section the boot maps onto itself for the switch: the new translation fetches the same words \
             ({:x?}), so the reference, which takes it at the next fetch, keeps step there by the boot's own mapping",
            mmu.lag
        ),
        mmu.lag.iter().all(|&(va, pa)| pa == Some(va)),
    )?;
    let start = bus.cbus_start.ok_or_else(|| fail("no CBUS transfer started"))?;
    let (len, adr, _) = CBUS_ADC;
    c.ok(
        &format!(
            "on at virtual addresses to the power-on check's first CBUS transfer, the A/D conversion's write in WD2's \
             form (UIFCBDLR {:#06x}, UIFCBAR {:#06x}), started by the store at {:#010x}: instruction {STEPS_TO_CBUS} \
             (the run's {:?})",
            start.cbdlr, start.cbar, start.pc, end
        ),
        end == End::Cbus(STEPS_TO_CBUS) && start.pc == CBUS_START && (start.cbdlr, start.cbar) == (len, adr),
    )?;
    if let Some(l) = &lock {
        c.ok(
            &format!(
                "{STEPS_TO_CBUS} instructions in step with the reference, {} checks of {BATCH} at most ({} Thumb BL \
                 pairs), one of them at the MMU's start: every read answered the same, the path, every write and the \
                 registers alike",
                l.checks, l.pairs
            ),
            l.since == STEPS_TO_CBUS,
        )?;
    }
    let k = cpu.counts();
    c.ok(
        "no abort, no undefined instruction, no SWI, no interrupt",
        k.steps == STEPS_TO_CBUS && k.pabt + k.dabt + k.undef + k.swi + k.irq + k.fiq == 0,
    )?;
    dies_and_clocks(c, &bus, &kinds, &probed)?;
    register_writes(c, &bus, mmu.step)?;
    page_directory(c, &mmu)?;
    after_the_mmu(c, &cpu, &bus)?;
    let t = cpu.mmu().counts();
    say(&format!(
        "4.0421.4 from reset: {STEPS} instructions to the MMU on, {STEPS_TO_CBUS} to the power-on check's CBUS \
         transfer, in {took:.1?}; {} register accesses, {} table reads ({} first-level, {} second-level), {} TLB \
         fills, {} emptied whole, {} single invalidations; the reference: {}",
        bus.log.len(),
        bus.walks.len(),
        t.first,
        t.second,
        t.fills,
        t.flushes,
        t.invalidations,
        match &lock {
            Some(l) => format!("{} checks in step ({} BL pairs)", l.checks, l.pairs),
            None => "skipped".to_owned(),
        }
    ));
    for &(n, pa, v) in &bus.walks {
        say(&format!(
            "  walk at instruction {n}: {} {pa:#010x} = {v:#010x}",
            level(pa, TTB)
        ));
    }
    Ok(())
}

/// A table read's level: the first, where it falls in the page directory at `ttb`, with the megabyte it maps; else the
/// second.
fn level(pa: u32, ttb: u32) -> String {
    match pa.wrapping_sub(ttb) {
        o if o < 0x4000 => format!("first level, megabyte {:#05x},", o / 4),
        _ => "second level,".to_owned(),
    }
}

/// After the MMU's start: the coprocessor operations the boot makes, each answered as the TI925T's documented
/// behaviour or declared ([`CP15_AFTER_MMU`]), and the TLB's work to the CBUS transfer ([`TLB_TO_CBUS`]).
fn after_the_mmu(c: &mut Checks, cpu: &Arm<Ti915tLe, Wd2Bus>, bus: &Wd2Bus) -> Result<(), Failed> {
    let ops: Vec<(bool, u8, u8, u8)> = bus
        .cp15
        .iter()
        .map(|&(_, _, op)| {
            let r = ngfxe_cpu_arm::CpReg::of(op);
            (op & (1 << 20) == 0, r.crn, r.crm, r.opc2)
        })
        .collect();
    let at: Vec<String> = bus
        .cp15
        .iter()
        .map(|&(n, pc, op)| format!("{n} {pc:#010x} {op:#010x}"))
        .collect();
    c.ok(
        &format!(
            "the coprocessor operations after the MMU's start, as listed: (write, CRn, CRm, opcode 2) {ops:?} at {at:?}"
        ),
        bus.cp15.iter().all(|&(_, _, op)| op >> 28 == 0xE) && ops == CP15_AFTER_MMU,
    )?;
    let t = cpu.mmu().counts();
    let got = [t.first, t.second, t.fills, t.flushes, t.invalidations];
    c.ok(
        &format!(
            "the TLB's work from reset: first-level and second-level walks, fills, emptyings whole and single \
             invalidations {got:?}; the bus's table reads {}",
            bus.walks.len()
        ),
        got == TLB_TO_CBUS && bus.walks.len() as u64 == t.first + t.second,
    )?;
    let walked: Vec<(u32, u32)> = bus.walks.iter().map(|&(_, pa, v)| (pa, v)).collect();
    c.ok(
        &format!(
            "the entries the walks read, in order, all after the MMU's start: (physical address, entry) {walked:x?}"
        ),
        walked == WALKS_TO_CBUS && bus.walks.iter().all(|&(n, _, _)| n > STEPS),
    )
}

/// The NOR dies identified as the rows of the ids they answer, set to burst and back in their arrays; the SDRAM
/// probed; the PLL set and locked.
fn dies_and_clocks(c: &mut Checks, bus: &Wd2Bus, kinds: &[u32], probed: &[u32]) -> Result<(), Failed> {
    let rows: Vec<u32> = BOARD_IDS
        .iter()
        .map(|id| {
            PARTS
                .iter()
                .find(|p| (p.mfr, p.dev) == (id.mfr, id.dev))
                .map_or(NO_PART, |p| p.kind)
        })
        .collect();
    c.ok(
        &format!("chip selects 0 to 2 identified as types {kinds:x?}, the rows of the ids the board's dies answer"),
        kinds == rows,
    )?;
    for d in &bus.dies {
        let x = &d.nor;
        c.ok(
            &format!(
                "{:?}: set to burst once (the configuration address 0x2AAA the timing table gives Samsung's types: \
                 word {:#06x}), back in its array, nothing programmed or erased",
                d.bank.refdes, x.cfgreg_word
            ),
            x.burst_configured
                && x.n_cfgreg_writes == 1
                && x.cfgreg_word == 0x2AAA >> 1
                && x.reads_array(0, bus.step)
                && x.n_program == 0
                && x.n_erase == 0
                && x.n_bad_width == 0,
        )?;
    }
    c.ok(
        "each die's extended id (autoselect words 0x0E and 0x0F) read as zero, the model answering words 0 to 3 alone",
        bus.ctx.fx.counters().n_unknown_reads == 2 * BOARD_IDS.len() as u64,
    )?;
    // the SDRAM, the PLL
    c.ok(
        &format!(
            "the SDRAM probed (0x2C48: patterns written and read back on each half of the bus): {probed:x?}, not zero"
        ),
        probed == [0x20],
    )?;
    let pll: Vec<(bool, u32)> = bus
        .log
        .iter()
        .filter(|r| r.addr == MCUPLL)
        .map(|r| (r.write, r.value))
        .collect();
    c.ok(
        &format!("MCUPLL set for the die id's bit 0 and read locked: {pll:x?}"),
        pll == [(true, 0x69F0), (false, 0x69F0 | MCUPLL_LOCK)],
    )?;
    Ok(())
}

/// The boot's register writes in order, the display port's apart, to the MMU's start (its `mmu_on`th instruction) and
/// after it; the display port's accesses counted.
fn register_writes(c: &mut Checks, bus: &Wd2Bus, mmu_on: u64) -> Result<(), Failed> {
    c.ok(
        "every register access to the memory controller's words or the peripherals' (0x0C000000 on): none to an \
         alias of a memory or past them",
        bus.log
            .iter()
            .all(|r| (0x0800_0000..0x0800_0100).contains(&r.addr) || (0x0C00_0000..0x0D00_0000).contains(&r.addr)),
    )?;
    let dif = |a: u32| a.wrapping_sub(DIF) < 0x10;
    let (set_up, after): (Vec<&Rec>, Vec<&Rec>) = bus
        .log
        .iter()
        .filter(|r| r.write && !dif(r.addr))
        .partition(|r| r.step <= mmu_on);
    if set_up.iter().map(|r| (r.size, r.addr)).ne(BOOT_WRITES) {
        for r in &set_up {
            say(&format!(
                "{:>9} {:#010x} {} {:#010x} {:#x}",
                r.step, r.pc, r.size, r.addr, r.value
            ));
        }
    }
    c.ok(
        &format!(
            "the boot's {} register writes to the MMU's start, the display port's apart, in order",
            BOOT_WRITES.len()
        ),
        set_up.iter().map(|r| (r.size, r.addr)).eq(BOOT_WRITES),
    )?;
    let after: Vec<(u8, u32, u32)> = after.iter().map(|r| (r.size, r.addr, r.value)).collect();
    c.ok(
        &format!(
            "its register writes from the MMU's start to the CBUS transfer, as physical addresses, in order: \
             {after:x?}"
        ),
        after == WRITES_AFTER_MMU,
    )?;
    let count = |addr: u32, write: bool| bus.log.iter().filter(|r| r.addr == addr && r.write == write).count() as u32;
    let by_reg: Vec<(u32, u32)> = (0..3)
        .map(|k| (count(DIF + 4 * k, true), count(DIF + 4 * k, false)))
        .collect();
    c.ok(
        &format!("the display port's writes and reads, INIT1, INIT2 and the FIFO: {by_reg:?}"),
        by_reg == BOOT_DIF,
    )?;
    let mut frame = (0u32, 0u32);
    for r in bus.log.iter().filter(|r| r.write && r.addr == DIF + 8) {
        frame.0 = if r.value == u32::MAX { frame.0 + 1 } else { 0 };
        frame.1 = frame.1.max(frame.0);
    }
    c.ok(
        &format!(
            "the display start's frame: {} white words, 176 by 208 pixels at 16 bits",
            frame.1
        ),
        frame.1 == BOOT_FRAME,
    )?;
    Ok(())
}

/// The page directory as the MMU is turned on: its place, the domains, the control register, its entries counted.
fn page_directory(c: &mut Checks, m: &MmuOn) -> Result<(), Failed> {
    c.ok(&format!("the page directory at {TTB:#x}, in the SDRAM"), m.ttb == TTB)?;
    c.ok("domain 0 a manager, the others clients", m.dacr == 0x5555_5557)?;
    // M, A, the D-cache, the write buffer (and bits 6:4, which read as one), ROM protection, the I-cache, high vectors
    c.ok(
        "the control register: MMU, alignment, caches, write buffer, ROM protection, high vectors",
        m.control == 0x0000_327F,
    )?;
    c.ok(
        &format!(
            "the directory's first-level entries, fault, coarse, section and fine: {:?}",
            m.first
        ),
        m.first == FIRST_LEVEL,
    )?;
    c.ok(
        &format!(
            "its coarse tables' entries, fault, large, small and tiny: {:?}",
            m.second
        ),
        m.second == SECOND_LEVEL,
    )?;
    Ok(())
}

/// The boot's NOR parts list as the image holds it: the rows listed, then the all-zero terminator.
fn list(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (n, _, _) = laid(fw, c)?;
    let slot = &n.media.media[0].bytes;
    let row = |i: usize| {
        let o = PARTS_AT as usize + 16 * i;
        let h = |k: usize| u16::from_le_bytes([slot[o + k], slot[o + k + 1]]);
        let kind = u32::from_le_bytes([slot[o + 12], slot[o + 13], slot[o + 14], slot[o + 15]]);
        NorPart {
            mfr: h(0),
            dev: h(2),
            ext: [h(4), h(6)],
            word3: h(8),
            kind,
        }
    };
    let held: Vec<NorPart> = (0..PARTS.len()).map(row).collect();
    let end = row(PARTS.len());
    c.ok(
        &format!(
            "the boot's NOR parts list at {PARTS_AT:#x}: {} rows as listed, then the terminator",
            PARTS.len()
        ),
        held == PARTS && (end.mfr, end.dev, end.kind) == (0, 0, 0),
    )?;
    let (mfr, dev, words) = S29NS064J;
    c.ok(
        &format!("its row of {mfr:04X}:{dev:04X} compares the extended id S29NS064J's datasheet gives: {words:04X?}"),
        held.iter().any(|p| (p.mfr, p.dev, p.ext) == S29NS064J),
    )
}

/// Part `p` on every chip select, each die of the NOR model answering its id as the list gives it (its extended id
/// too, where the row compares one), from reset until the boot has identified the dies and gone on as the part's type
/// takes it.
fn part(fw: &Corpus, c: &mut Checks, p: NorPart) -> Result<(), Failed> {
    let (n, banks, sdram) = laid(fw, c)?;
    let id = NorJedec {
        mfr: p.mfr,
        dev: p.dev,
        ext: p.word3,
    };
    let words = (p.ext != [0, 0]).then_some(p.ext);
    let mut bus = Wd2Bus::new(&n.media.media[0].bytes, &banks, &[id; 3], words, sdram)?;
    drop(n);
    let mut cpu = core_at_reset();
    let mut kinds = Vec::new();
    // a part found by no row would stop at the loop for an unknown part
    let end = run(&mut cpu, &mut bus, None, &[UNKNOWN_PART, UNTIMED_PART], false, |cpu| {
        if cpu.pc() == IDENTIFIED {
            kinds.push(cpu.gpr(0));
        }
    })?;
    let name = format!("{:04X}:{:04X}, word 3 {:#x}", p.mfr, p.dev, p.word3);
    say(&format!(
        "{name}: types {kinds:x?}, {}",
        match end {
            End::MmuOn(n) => format!("the MMU on after {n} instructions"),
            End::Cbus(n) => format!("a CBUS transfer started after {n} instructions"),
            End::At(pc, n) => format!("at {pc:#x} after {n} instructions"),
        }
    ));
    c.ok(
        &format!("{name}: chip selects 0 to 2 identified as type {:#x}", p.kind),
        kinds == [p.kind; 3],
    )?;
    if TIMED.contains(&p.kind) {
        c.ok(
            &format!("{name}: a type the timing table holds, on to the MMU on"),
            matches!(end, End::MmuOn(_)),
        )
    } else {
        c.ok(
            &format!("{name}: a type the timing table lacks, the loop at {UNTIMED_PART:#x}"),
            matches!(end, End::At(UNTIMED_PART, _)),
        )
    }
}

fn main() {
    let mut trials = vec![
        trial::root_trial(
            "wd2: the 7610's 4.0421.4 boot code from reset past its MMU on to its power-on check, on the architecture \
             core (the NOR dies, the SDRAM probe, the PLL, the page directory, the walks at virtual addresses)",
            Root::Firmwares,
            &[INSTALLER],
            boot,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "wd2: the 7610's boot NOR parts list as the image holds it",
            Root::Firmwares,
            &[INSTALLER],
            list,
        )
        .with_ignored_flag(true),
    ];
    for p in PARTS {
        trials.push(
            trial::root_trial(
                &format!(
                    "wd2: NOR part {:04X}:{:04X} (word 3 {:#x}, type {:#x}) on the NOR model, identified by the 7610's \
                     boot code",
                    p.mfr, p.dev, p.word3, p.kind
                ),
                Root::Firmwares,
                &[INSTALLER],
                move |fw, c| part(fw, c, p),
            )
            .with_ignored_flag(true),
        );
    }
    trial::run(trials);
}
