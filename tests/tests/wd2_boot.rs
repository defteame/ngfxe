// SPDX-License-Identifier: MPL-2.0

//! The 7610's (WD2, `RH-51`) boot code from reset past the write that turns its MMU on, its power-on check and its ROM
//! digests to its hand-off to the kernel, the kernel's start to its first thread switch, its DSP's boot to its idle, and
//! on past the cellular software's wait for its DSP, on its node; and the on-chip ROM's entry table. Needs `--features
//! wd2`. The die is laid by the factory from the EA 1.0 installer the first build pins, under `NGFXE_FIRMWARES`, with
//! the variant the measured unit runs, on the 7610's first board, built by the node crate (`ngfxe-node-wd2`) in LLE
//! mode: the TI915T core with the die's identity and its two-level MMU, the NOR banks as dies of the NOR model, the
//! SDRAM and on-chip RAM, the blocks the boot and the kernel's start reach as models, the on-chip ROM's entries the
//! cellular software reaches as declared stand-ins, the DSP a Lead3 on its own views of the stores, every other
//! register a catch-all; the power key held from power-on, as the assembly's run holds it.
//!
//! - The boot, the core driven over the node's fabric one instruction at a time, the node's device phase run at each of
//!   its ticks and the core's interrupts delivered from the node's lines: the register writes on the way, in order,
//!   their addresses the core-alone trial's (`wd2_mcu_boot`) and their values the models'; the display port's accesses
//!   and its frame; the NOR dies identified and set to burst; the PLL locked; the memory controller's words against the
//!   unit's; the page directory counted as the MMU comes on; then, at virtual addresses, the coprocessor operations,
//!   the MMU's walks and its TLB's work as the core-alone trial's to the power-on check's first CBUS transfer with a
//!   start bit; then the power chip's transfers in WD2's form, Timer0's interrupt and its handler's path, both digests
//!   passed on the boot's own MD5, and the hand-off: the cellular software's view of flash, the high vectors, the
//!   stack, at the kernel's first instruction, the entry of the ROM's primary file as the tools read it. Then the
//!   kernel's start to its first thread switch, shown by its own state: its current-thread word set by its
//!   initialisation, then by its reschedule routine's store of a new thread; on the way its exec calls (software
//!   interrupts), the tick's and the 2G body's interrupts and the FIQs of the cellular software's FBUS port, its tick's
//!   timer, and what it and the cellular software touched (the registers by row, the CBUS transfers with the current
//!   gauge's, the rows no model answers, the unknown accesses, the on-chip ROM's declared entries' calls). The DSP, run
//!   at each of the node's ticks once released: held by the MCU's last DSPMIF `R2` and by the rings' gate until the
//!   MDI reset, its first step the reset vector into its handler, at its `main` its vectors moved and its eight copies'
//!   destinations the image's sources, its first record in the d2m ring, its `IDLE`. At the switch the cellular
//!   software's start-up self-tests by its own table and results: the nine it runs at power-up passed on the board's
//!   nets, its MTC's start-up state not the fatal path's. Past the switch the node alone
//!   runs on to the instruction where it stopped without its DSP: no stop on the way, the cellular software past its
//!   wait by its own state (the DSP present in its router, its MTC's supervision cleared, the variant told NOS_READY),
//!   the DSP's start report in the MDI's transcript, the ISA tap's first frames. On the way, the trace window's
//!   messages as the node prints them: the kernel's debug text, the cellular software's messages by port; at the bound
//!   the window's counts and its section saved and loaded back. With
//!   `NGFXE_ARM_REF` naming an isolated Python with Unicorn 2, the reference TI925T (`ngfxe_tests::tiku`) keeps step in
//!   batches from reset to the switch, each flash and register read answered as the node answered it, its identity
//!   answered with the die's, the on-chip ROM's declared entries fetched as the node lays them, each IRQ and FIQ taken
//!   where the core takes it and its entry compared, the kernel's software interrupts taken by both. One difference is
//!   declared: past a Thumb `BX PC` at a halfword address, which ARMv4T leaves UNPREDICTABLE, the reference's PC keeps
//!   bit 1 where the core fetches the word below as the firmware needs, and the reference is set back to the core's
//!   registers there. Without it that leg is skipped. With `NGFXE_WD2_KMEM` naming the folder of a retail unit's kernel
//!   memory read on 4.0421.4, the boot's tables at the hand-off are counted against the unit's live ones; without it
//!   that comparison is skipped.
//! - The run as a session runs it (`--flash` with the die, the power key pressed for two seconds as the factory's
//!   procedure presses it): through the boot, the kernel's start and its first switch
//!   and on through its budget with no stop, its events carrying the trace window's messages and the ISA tap's frames,
//!   the accessory server's among them: nothing plugged into the board's Pop-Port, its ACI pin read high, no headset
//!   found and no hook read; at its end the self-tests' results and the MTC's state as the boot leg's, and the screen:
//!   the panel's glass, as
//!   the session's frame carries it, equal to S60's frame buffer rendered alike (the start-up note, by its digest),
//!   every command the panel took its own or declared, and the display driver's transfers by the DMA, each completion
//!   raised and served.
//! - The FBUS cable on the board's test pads, as a session attaches its scripted PC (the node's host port on ACCIF's
//!   UART): the phone's broadcast at its start received, and the PC's read of the start-up reason (the PERM server's
//!   record read, record `0xD4` sub-record 3) answered with the permanent memory's "not found", as EKIF answers the
//!   kernel; then the PC's power-off answered, and the phone's own switch-off ending the run, the phone without power.
//! - The session's keys on the laid die, as the keyboard driver scans them: at rest its object (`ekeyb.dll`'s, found
//!   by its class in the kernel's heap) holds no key; a key of each wire (the UIF's matrix, the sixth column on PDA
//!   GPIO 18, the five-way key's line) held is in its list as its position and scan code, and gone once let go.
//! - The on-chip ROM's entry table as the cellular software holds it, and the node's declared stand-ins in its column.
//!
//! The trials are ignored: the default tier runs them. No firmware byte, nor any byte of the unit's, is kept.

use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Data, FetchRegion, SourceBuf, StepResult, Ti915tIds, Ti915tLe, TiIds};
use ngfxe_cpu_c55x::Lead3;
use ngfxe_desc::ResolvedNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{Diag, GateReasons, Node, Origin};
use ngfxe_emu_factory::NoLibrary;
use ngfxe_emu_factory::inputs::Files;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_instruments::isa;
use ngfxe_emu_instruments::landmarks::{Landmark, Landmarks};
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{FbusScript, FbusSend, ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::RunEnd;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_node_wd2::dsp::DspAgent;
use ngfxe_node_wd2::fabric::Fab;
use ngfxe_node_wd2::{NOR_SLOT, TIME_BASE, Wd2Builder, Wd2Node, Wd2Options, board_facts};
use ngfxe_subsys_lead3::instance::DspAccess;
use ngfxe_subsys_lead3::run::{DspObserver, DspStep};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::factory_host::MemHost;
use ngfxe_tests::fail;
use ngfxe_tests::session::steady;
use ngfxe_tests::tiku::Reference;
use ngfxe_tests::wd2::{
    ACCESSORY_PORT, ACI_READING, API_RESET_END, FBUS_NOT_FOUND, FBUS_OFF, FBUS_OFF_AT, FBUS_OFF_STATE, FBUS_READ_AT,
    FBUS_START, FBUS_TICKS, MDI_AT_SWITCH, MTC_POWER_OFF, NOS_READY_AT, NOS_READY_TEXT, PERM_READ_REASON,
    PMM_NOT_FOUND, PN_MTC, PN_PERM, SESSION_ACCESSORY, SESSION_ISA_LINES, SESSION_TRACE, THREAD_CHANGES_TO_BOUND,
};
use ngfxe_tests::wd2::{
    AFTER_SWITCH_CATCH, AFTER_SWITCH_ROWS, AFTER_SWITCH_UNKNOWN, API_RAM, API_TO_SWITCH, BX_PCS_TO_SWITCH,
    CURRENT_THREAD, DIE_ID, DSP_BOOT, DSP_BOOT_LEN, DSP_COUNTS, DSP_PROGRAM, DSP_START, DSPMIF_R2, EXCEPTIONS_TO_STOP,
    EXCEPTIONS_TO_SWITCH, INIT_STORES, INIT_THREADS, ISA_ENTRIES, KERNEL_CATCH, KERNEL_CBUS, KERNEL_GAUGE,
    KERNEL_LINES, KERNEL_ROWS, KERNEL_TEXT, KERNEL_UNKNOWN, LEAD3MMI_AT_SWITCH, NODE_STEPS_TO_SWITCH, NOS_CODE,
    NOS_TEXT, ROM_CALL_LITERALS, ROM_CALLS_TO_SWITCH, ROM_DECLARED, ROM_ENTRIES, ROM_ROWS, ROM_TABLE, ROM_THUMB_BASE,
    ROM_VERSION, ROM_VERSION_IDS, STI_AT_SWITCH, SWITCH_STORE, SWITCH_THREAD, TRACE_AT_STOP, TRACE_OPEN, TRACE_TO_STOP,
    TRACE_TO_SWITCH,
};
use ngfxe_tests::wd2::{
    BOOT_DIF, BOOT_FRAME, BOOT_WRITES, BUILD, CBUS_ADC, CBUS_CBAR, CBUS_CBDLR, CBUS_START, CBUS_START_BITS,
    CBUS_TRANSFERS, CP15_AFTER_MMU, CP15_TO_KERNEL, CPSR_AT_RESET, CTR, Classes, DIF, DIGEST_CHECK, DIGEST_HANG,
    DIGEST_RESULT, DIGESTS_DONE, ENTRY, FIRST_LEVEL, FIRST_LEVEL_AT_KERNEL, IDENTIFIED, INSTALLER, KMEM_DIRECTORY,
    KMEM_TABLES, KMEM_VAR, Kmem, LAID_DIE, LIVE_TABLES, MCUPLL, MCUPLL_LOCK, MIDR, MMU_ON, NODE_DIF, NODE_DIGESTS,
    NODE_IRQ, NODE_STEPS, NODE_STEPS_TO_CBUS, NODE_STEPS_TO_KERNEL, NODE_STEPS_TO_STOP, NODE_WRITES, NOS_VIEW, OUTCOME,
    PARTS, SDRAM_PROBED, SECOND_LEVEL, SECOND_LEVEL_AT_KERNEL, SRAM, TICK_PERIOD, TLB_TO_CBUS, TLB_TO_KERNEL, TTB,
    UNIT_TC, UNIT_VARIANT, WALKS_TO_CBUS, WRITES_AFTER_MMU, first_level_base, second_level_base,
};
use ngfxe_tests::wd2::{
    DEVSYNC_PENDING, ISA_FRAMES, ISA_VERSION, ISA_VERSION_REQ, PRESENCE_7C, STI_AT_BOUND, VARIANT_STATE,
};
use ngfxe_tests::wd2::{
    DSP_CATCH, DSP_COPIES, DSP_FIRST_D2M, DSP_IDLES, DSP_IVP, DSP_MAIN, DSP_PAD, DSP_RESET, DSP_TAKEN, DSP_TO_IDLE,
    SYSTEM_SELECT,
};
use ngfxe_tests::wd2::{
    MTC_STATE, MTC_STATE_AT_SWITCH, NOS_BLOCKS, SELFTEST_RESULTS, SELFTEST_RESULTS_AT_SWITCH, SELFTEST_TABLE,
    SELFTESTS_AT_START,
};
use ngfxe_tests::wd2::{SCREEN, SCREEN_BUFFER, SCREEN_COMMANDS, SCREEN_SHA256, SCREEN_TRANSFERS};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, PoisonError};

/// A bound past which the run is taken for lost.
const STEPS_MAX: u64 = 1_200_000_000;
/// The instructions the reference runs between two checks, at most.
const BATCH: u64 = 1 << 16;
/// Thumb `BX PC`.
const BX_PC: u16 = 0x4778;
/// The session's budget, node ticks: past the node's stop (its 1,015 M or so instructions are under 214 M ticks of 26
/// MHz).
const SESSION_TICKS: u64 = 250_000_000;

/// One register access: an access off the memories and the NOR banks.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Rec {
    step: u64,
    pc: u32,
    write: bool,
    size: u8,
    addr: u32,
    value: u32,
}

/// The node's fabric under a core the trial drives: every register access logged, the reads the reference answers
/// from (the NOR's and the registers') and every write kept for its check, the node's time kept by the instructions
/// run (360/19 master ticks an instruction, 90 a node tick) with its device phase at each tick.
struct OnFabric<'a> {
    fab: &'a mut Fab,
    /// The DSP's agent, run on the fabric at each of the node's ticks once released (LLE mode).
    dsp: &'a mut DspAgent,
    /// What the DSP did, watched step by step from its release ([`BootWatch`]), LLE mode.
    boot: Option<Arc<Mutex<BootSeen>>>,
    /// The NOR banks: base and size.
    banks: Vec<(u32, u32)>,
    /// The memories the reference holds itself: the SDRAM and the on-chip RAM.
    memories: [(u32, u32); 2],
    log: Vec<Rec>,
    reads: Vec<(u32, u8, u32)>,
    writes: Vec<(u32, u8, u32)>,
    /// Translation-table reads: the instruction, the entry's physical address, its value.
    walks: Vec<(u64, u32, u32)>,
    step: u64,
    pc: u32,
    /// The first CBUS transfer the boot starts (a write to `UIFCBAR` with a start bit).
    cbus_start: Option<CbusStart>,
    /// The CBUS length register (`UIFCBDLR`) as last written.
    cbdlr: u16,
    /// The MMU's start, once seen.
    mmu_on: Option<MmuOn>,
    /// Each coprocessor 15 instruction run after the MMU's start: its number, address and opcode.
    cp15: Vec<(u64, u32, u32)>,
    /// The kernel's entry the run ends before, as the tools read it from the ROM.
    kernel: u32,
    /// The CBUS transfers the master retired, in order: (device, register, bits, a write, the data).
    cbus: Vec<(u8, u8, u8, bool, u32)>,
    /// The master's retired count as last seen.
    retired: u64,
    /// Each interrupt the core took: the instruction it followed and the return address.
    irqs: Vec<(u64, u32)>,
    /// Each FIQ the core took, as `irqs`.
    fiqs: Vec<(u64, u32)>,
    /// The TLB's work when the power-on check's transfer started.
    tlb_at_cbus: Option<[u64; 5]>,
    /// The lines the node's models printed, each with the instruction it followed: the trace window's messages
    /// (`OSMO …`) among them.
    lines: Vec<(u64, String)>,
}

/// The first CBUS transfer a run starts: its instruction's number and address, the address register's value and the
/// length register's.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct CbusStart {
    step: u64,
    pc: u32,
    cbar: u16,
    cbdlr: u16,
}

/// The MMU's start as the run saw it, as `wd2_mcu_boot` records it: the instruction that turned it on, the registers
/// the translation obeyed then, the directory's entries counted at that moment, and where the new translation puts the
/// two instructions after the write.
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

impl OnFabric<'_> {
    fn memory(&self, pa: u32) -> bool {
        self.memories.iter().any(|&(b, s)| pa.wrapping_sub(b) < s)
    }

    fn nor(&self, pa: u32) -> bool {
        self.banks.iter().any(|&(b, s)| pa.wrapping_sub(b) < s)
    }

    fn read(&mut self, pa: u32, size: u8, d: Data) -> Data {
        if !self.memory(pa) {
            self.reads.push((pa, size, d.value));
            if !self.nor(pa) {
                self.log.push(Rec {
                    step: self.step,
                    pc: self.pc,
                    write: false,
                    size,
                    addr: pa,
                    value: d.value,
                });
            }
        }
        d
    }

    fn write(&mut self, pa: u32, size: u8, value: u32) {
        self.writes.push((pa, size, value));
        if !self.memory(pa) && !self.nor(pa) {
            self.log.push(Rec {
                step: self.step,
                pc: self.pc,
                write: true,
                size,
                addr: pa,
                value,
            });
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
        }
    }

    /// The word at `pa` of a memory, unlogged; `None` off them.
    fn word(&self, pa: u32) -> Option<u32> {
        self.fab
            .peek(pa, 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// The node's time after `n` instructions, its device phase run at each new tick, then the DSP to that tick, as the
    /// node's item 16b runs it.
    fn time(&mut self, n: u64) {
        let now = n * 4 / 19;
        if now > self.fab.cx.now {
            self.fab.cx.now = now;
            self.fab.device_phase(false);
            let t = self.fab.now_time();
            let _ = self.dsp.run(self.fab, t);
        }
    }

    /// The transfers the CBUS master retired since last asked, kept in order.
    fn note_cbus(&mut self) {
        let c = &self.fab.devs().uif.cbus;
        if c.n_retired != self.retired {
            self.retired = c.n_retired;
            let t = c.last;
            self.cbus.push((t.device, t.reg, t.bits, t.is_write, t.data));
        }
    }

    /// The lines the models printed since last asked, kept with the instruction `n` they followed.
    fn take_lines(&mut self, n: u64) {
        if self.fab.cx.fx.has_diags() {
            let mut got = Vec::new();
            self.fab.cx.fx.drain_diags(|d| {
                if let Diag::Line { text, .. } = d {
                    got.push((n, text));
                }
            });
            self.lines.extend(got);
        }
    }

    /// The halfword at `pa` as plain memory; `None` off the memories.
    fn half(&self, pa: u32) -> Option<u16> {
        self.fab.peek(pa, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    /// Whether the halfwords at `pa` are a Thumb BL's two halves.
    fn bl_halves(&self, pa: u32) -> bool {
        matches!((self.half(pa), self.half(pa + 2)), (Some(a), Some(b)) if a >> 11 == 0x1E && b >> 11 == 0x1F)
    }
}

impl ArmBus for OnFabric<'_> {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        self.fab.fetch_region(pa)
    }
    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        self.fab.fetch32(id, off)
    }
    fn fetch16(&mut self, id: u32, off: u32) -> [u8; 2] {
        self.fab.fetch16(id, off)
    }
    fn table_read(&mut self, pa: u32) -> Data {
        let d = self.fab.table_read(pa);
        self.walks.push((self.step, pa, d.value));
        d
    }
    fn abort_source(&mut self, out: &mut SourceBuf) {
        self.fab.abort_source(out);
    }
    fn fetch_fault_source(&mut self, pa: u32, size: u8, ctx: &Origin, out: &mut SourceBuf) {
        self.fab.fetch_fault_source(pa, size, ctx, out);
    }
    fn read32(&mut self, pa: u32, ctx: &Origin) -> Data {
        let d = self.fab.read32(pa, ctx);
        self.read(pa, 4, d)
    }
    fn read16(&mut self, pa: u32, ctx: &Origin) -> Data {
        let d = self.fab.read16(pa, ctx);
        self.read(pa, 2, d)
    }
    fn read8(&mut self, pa: u32, ctx: &Origin) -> Data {
        let d = self.fab.read8(pa, ctx);
        self.read(pa, 1, d)
    }
    fn write32(&mut self, pa: u32, value: u32, ctx: &Origin) -> Ack {
        self.write(pa, 4, value);
        self.fab.write32(pa, value, ctx)
    }
    fn write16(&mut self, pa: u32, value: u16, ctx: &Origin) -> Ack {
        self.write(pa, 2, u32::from(value));
        self.fab.write16(pa, value, ctx)
    }
    fn write8(&mut self, pa: u32, value: u8, ctx: &Origin) -> Ack {
        self.write(pa, 1, u32::from(value));
        self.fab.write8(pa, value, ctx)
    }
}

impl ngfxe_emu_core::StepCrossing for OnFabric<'_> {}

/// The first build's core with the measured unit's variant, laid by the factory from the installer under the firmware
/// root.
fn die(fw: &Corpus) -> Result<Vec<u8>, Failed> {
    let installer = fw.read(INSTALLER).map_err(fail)?;
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD}: not registered (the wd2 family)")))?;
    let pins = build.pins.ok_or_else(|| fail(format!("{BUILD}: no pins")))?;
    if (installer.len() as u64, sha256_hex(&installer).to_string())
        != (pins.package.digest.size, pins.package.digest.sha256.to_owned())
    {
        return Err(fail(format!("{INSTALLER}: not the installer {BUILD}'s pins name")));
    }
    let mut r = ngfxe_emu_factory::recipe(BUILD, &NoLibrary).ok_or_else(|| fail(format!("{BUILD}: no recipe")))?;
    r.ppm = String::from(UNIT_VARIANT);
    let mut host = MemHost::default();
    host.firmwares.insert(r.installer.clone(), installer);
    let files = Files::read(&r, &host).map_err(|e| fail(format!("its files: {e}")))?;
    let die = dct4_wd2::lay(&r, &host, &files).map_err(|e| fail(format!("the die laid: {e}")))?;
    if sha256_hex(&die) != LAID_DIE {
        return Err(fail("the procedure's lay is not the one recorded"));
    }
    Ok(die)
}

/// The ISA boundary of `die` as the tools resolve it from the ROM's tables, read at flash addresses over the board's
/// banks, as the landmarks a session hands the node.
fn isa_landmarks(die: &[u8]) -> Result<Landmarks, Failed> {
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD}: not registered")))?;
    let board = build.pins.ok_or_else(|| fail("no pins"))?.board;
    let dies = ngfxe_emu_session::open::wd2::banks(board).map_err(fail)?;
    let view = ngfxe_emu_session::open::wd2::FlashView::over(die, &dies);
    let b = ngfxe_fw_facade::wd2::isa_boundary(&view)
        .map_err(|e| fail(format!("{e}")))?
        .map_err(fail)?;
    Ok(Landmarks {
        entries: vec![
            Landmark {
                name: isa::DOWN.into(),
                value: Some(b.down),
            },
            Landmark {
                name: isa::UP.into(),
                value: Some(b.up),
            },
        ],
    })
}

/// The node of the first board with `die` laid in its boot slot, the power key held from power-on as a session's run
/// holds it (unless `--power-hold 0`; built without the assembly, nothing lets it go): the boot's power-on check reads
/// it held when its wait ends. Its ISA tap is armed at the boundary the tools resolve.
fn node(die: &[u8]) -> Result<Box<Wd2Node>, Failed> {
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail(format!("{BUILD}: not registered")))?;
    let board = build.pins.ok_or_else(|| fail("no pins"))?.board;
    let r = ResolvedNode::of(board, ngfxe_node_wd2::NODE).ok_or_else(|| fail("no wd2 node"))?;
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.to_vec().into_boxed_slice(),
    });
    let knobs = Wd2Options {
        landmarks: Some(isa_landmarks(die)?),
        ..Wd2Options::default()
    };
    Wd2Builder::build(
        &r,
        &NodeBuildOptions {
            power_key_held: true,
            ..NodeBuildOptions::default()
        },
        &knobs,
        net_off(&knobs)?,
        media,
        &Accel::default(),
    )
    .map(Box::new)
    .map_err(fail)
}

/// No cell on the air (`--net off`): the network as `ngfxe run` builds it, the radio hearing the noise floor.
fn net_off(k: &Wd2Options) -> Result<Box<dyn ngfxe_bts::Network>, Failed> {
    let w = ngfxe_assembly::WorldOptions {
        cell: None,
        ..ngfxe_assembly::WorldOptions::default()
    };
    let net = ngfxe_assembly::world::wd2_network(&w, k, TIME_BASE.step_hz()).map_err(fail)?;
    Ok(net)
}

/// The NOR banks of the first board: base and size.
fn banks() -> Result<Vec<(u32, u32)>, Failed> {
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail("no build"))?;
    let board = build.pins.ok_or_else(|| fail("no pins"))?.board;
    let r = ResolvedNode::of(board, ngfxe_node_wd2::NODE).ok_or_else(|| fail("no wd2 node"))?;
    let f = board_facts(&r).map_err(fail)?;
    Ok(f.banks.iter().map(|b| (b.base, b.bytes)).collect())
}

/// The core out of reset as the die's. Boxed: the trials' frames stay small.
fn core_at_reset<'a>() -> Box<Arm<Ti915tLe, OnFabric<'a>>> {
    let mut cpu: Box<Arm<Ti915tLe, OnFabric<'a>>> = Box::new(Arm::new());
    cpu.reset(ENTRY);
    cpu
}

/// The numbers of a JSON array, nested arrays flattened.
fn words(v: &Value) -> Vec<u32> {
    match v {
        Value::Array(a) => a.iter().flat_map(words).collect(),
        v => vec![v.as_u64().unwrap_or_default() as u32],
    }
}

/// The reference keeping step with the core, in batches of [`BATCH`] at most (from `alone_from` on, one at a time):
/// each flash and register read answered as the node answered it; then the path, every write and the registers
/// compared.
struct Lockstep {
    rf: Reference,
    alone_from: u64,
    since: u64,
    pcs: Vec<u32>,
    checks: u64,
    pairs: u64,
    irqs: u64,
    fiqs: u64,
    /// The reference set back to the core at the declared difference ([`BX_PCS_TO_SWITCH`]).
    resyncs: u64,
    lost: Option<(u64, u64)>,
}

impl Lockstep {
    /// The reference started and set up as the node's memories and the core stand; `None` without `NGFXE_ARM_REF`.
    fn start<'a>(
        bus: &OnFabric<'a>,
        cpu: &Arm<Ti915tLe, OnFabric<'a>>,
        alone_from: u64,
    ) -> Result<Option<Self>, Failed> {
        let Some(mut rf) = Reference::start()? else {
            return Ok(None);
        };
        for (i, &(base, size)) in bus.banks.iter().enumerate() {
            rf.ask(&json!({"op": "map", "base": base, "size": size}))?;
            let store = bus.fab.mem.banks[i].0;
            for (k, chunk) in bus.fab.mem.stores.bytes(store).chunks(1 << 20).enumerate() {
                rf.ask(&json!({"op": "write", "addr": base + (k as u32) * (1 << 20), "hex": ngfxe_digest::Hex(chunk).to_string()}))?;
            }
            rf.ask(&json!({"op": "rom", "base": base, "size": size}))?;
        }
        for (base, size) in bus.memories {
            rf.ask(&json!({"op": "map", "base": base, "size": size}))?;
        }
        // the on-chip ROM as the node holds it: its declared entries' code fetched as the node lays it, its reads
        // answered as the node answered them (`rom`, as a NOR die's in a command mode)
        let rom = ngfxe_node_wd2::rom::span().ok_or_else(|| fail("the SoC table has no on-chip ROM"))?;
        let mut code = vec![0u8; rom.size as usize];
        ngfxe_node_wd2::rom::lay(&mut code);
        rf.ask(&json!({"op": "map", "base": rom.base, "size": rom.size}))?;
        rf.ask(&json!({"op": "write", "addr": rom.base, "hex": ngfxe_digest::Hex(&code).to_string()}))?;
        rf.ask(&json!({"op": "rom", "base": rom.base, "size": rom.size}))?;
        let mut mem: Vec<(u32, u32)> = bus
            .banks
            .iter()
            .copied()
            .chain(bus.memories)
            .chain([(rom.base, rom.size)])
            .collect();
        mem.sort_unstable();
        let mut at = 0u32;
        for (b, s) in mem {
            if b > at {
                rf.ask(&json!({"op": "mmio", "base": at, "size": b - at}))?;
            }
            at = b + s;
        }
        rf.ask(&json!({"op": "mmio", "base": at, "size": 0x1000_0000 - at}))?;
        let ids = rf.ask(&json!({"op": "cp15", "set": [[0, 0, 0, 0, MIDR], [0, 0, 0, 1, CTR]]}))?;
        if words(&ids["now"]) != [MIDR, CTR] {
            return Err(fail("the reference's identity is not the die's"));
        }
        rf.ask(&json!({"op": "regs", "r": cpu.regs().r.to_vec(), "cpsr": cpu.cpsr()}))?;
        Ok(Some(Self {
            rf,
            alone_from,
            since: 0,
            pcs: Vec::new(),
            checks: 0,
            pairs: 0,
            irqs: 0,
            fiqs: 0,
            resyncs: 0,
            lost: None,
        }))
    }

    /// The interrupt the core has just taken, taken by the reference at the same boundary (the reference's entry the
    /// script's, as ARMv4 makes it: Unicorn has no interrupt input), then the registers compared, the SPSR among them;
    /// `fiq` an FIQ, else an IRQ.
    fn take<'a>(&mut self, cpu: &Arm<Ti915tLe, OnFabric<'a>>, n: u64, fiq: bool) -> Result<(), Failed> {
        let got = self.rf.ask(&json!({"op": if fiq { "fiq" } else { "irq" }}))?;
        let regs = words(&got["r"]);
        let cpsr = got["cpsr"].as_u64().unwrap_or_default() as u32;
        let spsr = got["spsr"].as_u64().unwrap_or_default() as u32;
        if regs != cpu.regs().r || cpsr != cpu.cpsr() || spsr != cpu.regs().spsr {
            self.lost = Some((n, n));
            return Err(fail(format!(
                "the {} after instruction {n}: the core's r0-r15 {:08x?} CPSR {:#010x} SPSR {:#010x}, the reference's \
                 {regs:08x?} CPSR {cpsr:#010x} SPSR {spsr:#010x}",
                if fiq { "FIQ" } else { "IRQ" },
                cpu.regs().r,
                cpu.cpsr(),
                cpu.regs().spsr
            )));
        }
        if fiq {
            self.fiqs += 1;
        } else {
            self.irqs += 1;
        }
        Ok(())
    }

    fn due(&self, n: u64) -> bool {
        n >= self.alone_from || n - self.since >= BATCH
    }

    /// The reference run to instruction `n` and compared; `bx_pc` when that instruction is a Thumb `BX PC` at a
    /// halfword address, where the reference's PC may be the core's plus 2, nothing else apart ([`BX_PCS_TO_SWITCH`]).
    fn check<'a>(
        &mut self,
        cpu: &Arm<Ti915tLe, OnFabric<'a>>,
        bus: &mut OnFabric<'a>,
        n: u64,
        bx_pc: bool,
    ) -> Result<(), Failed> {
        if self.pcs.is_empty() {
            return Ok(());
        }
        if let Err(e) = self.compare(cpu, bus, n, bx_pc) {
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

    fn compare<'a>(
        &mut self,
        cpu: &Arm<Ti915tLe, OnFabric<'a>>,
        bus: &OnFabric<'a>,
        n: u64,
        bx_pc: bool,
    ) -> Result<(), Failed> {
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
                "{at}: write {k} differs: the node's {:x?} of {}, the reference's {:x?} of {}",
                bus.writes.get(k),
                bus.writes.len(),
                theirs.get(k),
                theirs.len()
            )));
        }
        let regs = words(&got["r"]);
        let cpsr = got["cpsr"].as_u64().unwrap_or_default() as u32;
        let ours = cpu.regs().r;
        // the declared difference: past a Thumb `BX PC` at a halfword address the reference's PC keeps bit 1, the
        // core's is word-aligned; the reference set back to the core's registers
        if bx_pc
            && cpsr == cpu.cpsr()
            && regs.len() == ours.len()
            && regs[..15] == ours[..15]
            && regs[15] == ours[15].wrapping_add(2)
        {
            self.rf
                .ask(&json!({"op": "regs", "r": ours.to_vec(), "cpsr": cpu.cpsr()}))?;
            self.resyncs += 1;
            return Ok(());
        }
        if regs != ours || cpsr != cpu.cpsr() {
            return Err(fail(format!(
                "{at}: the core's r0-r15 {:08x?} CPSR {:#010x}, the reference's {regs:08x?} CPSR {cpsr:#010x}",
                cpu.regs().r,
                cpu.cpsr()
            )));
        }
        Ok(())
    }
}

/// What the run saw on the way: the NOR types identified, the SDRAM probe's result, the instructions at which the first
/// digest check began and the run went past the second, and whether a digest's mismatch loop was reached; in the
/// kernel's start, each change of its current-thread word (the instruction, its address, the new value), the runs of
/// its reschedule routine's store, and the instruction whose store made the first thread switch; and the address of
/// each run of a Thumb `BX PC` at a halfword address.
#[derive(Default)]
struct Seen {
    kinds: Vec<u32>,
    probed: Vec<u32>,
    digests_from: Option<u64>,
    digests_done: Option<u64>,
    hung: bool,
    current: Vec<(u64, u32, u32)>,
    switch_stores: u64,
    switch_at: Option<u64>,
    bx_pcs: Vec<u32>,
}

/// Where a run ends: before the kernel's first instruction; after the instruction whose store makes the kernel's first
/// thread switch; or after the instruction that halts the node: a stop of its own, or a reset of the chip asked.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum End {
    Kernel,
    Switch,
    /// Instruction `n`, before which the node must not stop.
    At(u64),
}

/// The physical address of the instruction or datum at `va`, as the core's MMU translates it now (the tables as they
/// stand, not its TLB); `None` where they map nothing.
fn pa_of<'a>(cpu: &Arm<Ti915tLe, OnFabric<'a>>, bus: &OnFabric<'a>, va: u32) -> Option<u32> {
    cpu.mmu().peek_pa(va, |at| bus.word(at))
}

/// Whether `op` is an `MCR` or `MRC` to coprocessor 15 (in the ARM state).
const fn is_cp15(op: u32) -> bool {
    op & 0x0F00_0F10 == 0x0E00_0F10 && op >> 28 != 0xF
}

/// The MMU's start as the run sees it after the instruction that turned it on, the `n`th, at `pc`.
fn mmu_on<'a>(cpu: &Arm<Ti915tLe, OnFabric<'a>>, bus: &OnFabric<'a>, n: u64, pc: u32) -> Result<MmuOn, Failed> {
    let m = cpu.mmu();
    let (first, second) = directory(bus.fab, m.ttb())?;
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

/// Runs from instruction `n` (0: reset) to `end`, `lock` keeping step: from reset past the MMU's start to the kernel's
/// entry, stopping before its instruction; or on from there through the kernel's start until the node halts, stopping
/// after that instruction. The instructions after the MMU's start are fetched at their virtual addresses: the
/// trial's checks read them where the tables place them. The core's interrupt is delivered after each instruction from
/// the node's lines, as the node's run delivers it; where it is taken the reference is checked first, then takes it
/// too. In the kernel's start each change of its current-thread word is kept.
#[inline(never)]
fn run<'a>(
    cpu: &mut Arm<Ti915tLe, OnFabric<'a>>,
    bus: &mut OnFabric<'a>,
    mut lock: Option<&mut Lockstep>,
    seen: &mut Seen,
    (end, mut n): (End, u64),
) -> Result<u64, Failed> {
    let mut current = if end == End::Kernel {
        None
    } else {
        virt_word(cpu, bus, CURRENT_THREAD)
    };
    loop {
        let pc = cpu.pc();
        if end == End::Kernel && pc == bus.kernel && cpu.mmu().enabled() {
            if let Some(l) = lock.as_deref_mut() {
                l.check(cpu, bus, n, false)?;
            }
            return Ok(n);
        }
        if end == End::At(n) || (end == End::Switch && seen.switch_at.is_some()) {
            if let Some(l) = lock.as_deref_mut() {
                l.check(cpu, bus, n, false)?;
            }
            return Ok(n);
        }
        if end != End::Kernel && bus.fab.halted() {
            return Err(fail(format!(
                "the node stopped after instruction {n}, before {}: {:?}, {:?}",
                match end {
                    End::At(at) => format!("instruction {at}"),
                    _ => String::from("the kernel's first thread switch"),
                },
                bus.fab.stop,
                bus.fab.devs().chip_reset
            )));
        }
        if n >= STEPS_MAX {
            let last: Vec<String> = bus.log.iter().rev().take(12).map(|r| format!("{r:x?}")).collect();
            return Err(fail(format!(
                "no {} after {n} instructions: at {pc:#010x}; the last register accesses {last:?}",
                match end {
                    End::Kernel => "hand-off to the kernel",
                    End::Switch => "first thread switch",
                    End::At(_) => "instruction bound",
                }
            )));
        }
        if end != End::Kernel && pc == SWITCH_STORE {
            seen.switch_stores += 1;
        }
        match pc {
            DIGEST_CHECK if seen.digests_from.is_none() => seen.digests_from = Some(n),
            DIGESTS_DONE if seen.digests_done.is_none() => seen.digests_done = Some(n),
            DIGEST_HANG => seen.hung = true,
            _ => {}
        }
        let on = cpu.mmu().enabled();
        let pa = if on { pa_of(cpu, bus, pc) } else { Some(pc) };
        if on
            && !cpu.is_thumb()
            && let Some(op) = pa.and_then(|pa| bus.word(pa))
            && is_cp15(op)
        {
            bus.cp15.push((n + 1, pc, op));
        }
        // the reference runs a Thumb BL's two halves as one instruction, the core two (`wd2_mcu_boot` says why)
        let pair = cpu.is_thumb() && pc & 0x3FF != 0x3FE && pa.is_some_and(|pa| bus.bl_halves(pa));
        // a Thumb `BX PC` at a halfword address: the reference is checked after it
        let bx_pc = cpu.is_thumb() && pc & 3 == 2 && pa.and_then(|pa| bus.half(pa)) == Some(BX_PC);
        if bx_pc {
            seen.bx_pcs.push(pc);
        }
        for _ in 0..=u8::from(pair) {
            let at = cpu.pc();
            match at {
                IDENTIFIED => seen.kinds.push(cpu.gpr(0)),
                SDRAM_PROBED => seen.probed.push(cpu.gpr(0)),
                _ => {}
            }
            // the ISA tap, before the instruction at either entry, as the node's breakpoints take it
            if bus.fab.isa.as_ref().is_some_and(|t| t.at(at).is_some()) {
                isa_capture(cpu, bus, at, n);
            }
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
            bus.time(n);
        }
        if bx_pc && (cpu.is_thumb() || cpu.pc() != pc.wrapping_add(2)) {
            return Err(fail(format!(
                "instruction {n} at {pc:#010x}, a Thumb BX PC: the core went on at {:#010x}, not the word below in ARM \
                 state",
                cpu.pc()
            )));
        }
        bus.note_cbus();
        bus.take_lines(n);
        if bus.cbus_start.is_some() && bus.tlb_at_cbus.is_none() {
            let t = cpu.mmu().counts();
            bus.tlb_at_cbus = Some([t.first, t.second, t.fills, t.flushes, t.invalidations]);
        }
        if end != End::Kernel {
            let now = virt_word(cpu, bus, CURRENT_THREAD);
            if now != current {
                current = now;
                seen.current.push((n, pc, now.unwrap_or_default()));
                if pc == SWITCH_STORE && seen.switch_at.is_none() {
                    seen.switch_at = Some(n);
                }
            }
        }
        // the MMU turned on or off by this instruction: the reference is checked there
        let switched = cpu.mmu().enabled() != on;
        if switched && !on && bus.mmu_on.is_none() {
            bus.mmu_on = Some(mmu_on(cpu, bus, n, pc)?);
        }
        // the interrupt the core takes after this instruction, an FIQ before an IRQ: the reference is checked before it
        let lines = bus.fab.lines();
        let irq = lines.any(ngfxe_cpu_arm::IRQ_LINE) && cpu.cpsr() & 0x80 == 0;
        let fiq = lines.any(ngfxe_cpu_arm::FIQ_LINE) && cpu.cpsr() & 0x40 == 0;
        match lock.as_deref_mut() {
            Some(l) => {
                l.pcs.push(pc);
                l.pairs += u64::from(pair);
                if l.due(n) || switched || irq || fiq || bx_pc {
                    l.check(cpu, bus, n, bx_pc)?;
                }
            }
            None => {
                bus.reads.clear();
                bus.writes.clear();
            }
        }
        if irq || fiq {
            let next = cpu.pc();
            let (fiq_taken, irq_taken) = cpu.deliver(lines);
            if fiq_taken {
                bus.fiqs.push((n, next));
            } else if irq_taken {
                bus.irqs.push((n, next));
            }
            if (fiq_taken || irq_taken)
                && let Some(l) = lock.as_deref_mut()
            {
                l.take(cpu, n, fiq_taken)?;
            }
        }
    }
}

/// The ISA tap's capture before the instruction at `pc`, the `n`th done: the frame read through the core's tables and the
/// fabric's memories, its line kept with the node's lines.
#[cold]
#[inline(never)]
fn isa_capture<'a>(cpu: &Arm<Ti915tLe, OnFabric<'a>>, bus: &mut OnFabric<'a>, pc: u32, n: u64) {
    struct Peek<'p, 'a>(&'p Arm<Ti915tLe, OnFabric<'a>>, &'p OnFabric<'a>);
    impl ngfxe_emu_instruments::panic::GuestPeek for Peek<'_, '_> {
        fn peek8(&self, va: u32) -> Option<u8> {
            let pa = pa_of(self.0, self.1, va)?;
            self.1.fab.peek(pa, 1).and_then(|b| b.first().copied())
        }
    }
    let Some(mut tap) = bus.fab.isa.take() else {
        return;
    };
    let line = tap.capture(pc, &cpu.regs().r, bus.fab.cx.now, &Peek(cpu, bus));
    bus.fab.isa = Some(tap);
    if let Some(l) = line {
        bus.lines.push((n, l));
    }
}

/// The run again from reset, each instruction after the `from`th checked alone: the one a check of many found a
/// difference in (`e`).
fn again(die: &[u8], from: u64, e: &Failed) -> Failed {
    let alone = (|| {
        let k = kernel_entry(die)?;
        let mut n = node(die)?;
        let mut bus = on_fabric(&mut n, k.entry)?;
        let mut cpu = core_at_reset();
        let mut lock = Lockstep::start(&bus, &cpu, from)?.ok_or_else(|| fail("the reference did not start again"))?;
        let mut seen = Seen::default();
        let n = run(&mut cpu, &mut bus, Some(&mut lock), &mut seen, (End::Kernel, 0))?;
        run(&mut cpu, &mut bus, Some(&mut lock), &mut seen, (End::Switch, n))
    })();
    let e = e.message().unwrap_or_default();
    match alone {
        Err(alone) => fail(format!(
            "{e}; from reset again, each instruction after {from} checked alone: {}",
            alone.message().unwrap_or_default()
        )),
        Ok(n) => fail(format!(
            "{e}; from reset again, each instruction after {from} checked alone, none differed ({n})"
        )),
    }
}

/// A DSP step as the watch keeps it: the vector entered at its boundary with the pc it left, and the bundle it ran.
type StepSeen = (Option<(u8, u32)>, Option<u32>);

/// What the DSP's boot did, as [`BootWatch`] saw it.
#[derive(Default, Debug)]
struct BootSeen {
    /// The first step.
    first: Option<StepSeen>,
    /// The steps watched.
    steps: u64,
    /// At `main`'s first bundle: the step's count, IVPD and IVPH, and each copy record's destination as the DSP's memory
    /// holds it then (its bytes, an odd record's pad word whole).
    main: Option<(u64, u16, u16, Vec<Vec<u8>>)>,
    /// The interrupts it took after its reset: the step watched and the vector entered.
    taken: Vec<(u64, u8)>,
}

/// A lock of the watch's record (a panicked trial's poison taken as the record).
fn lock(w: &Mutex<BootSeen>) -> std::sync::MutexGuard<'_, BootSeen> {
    w.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The DSP's memory as its view holds it: `len` program bytes from `prog` (empty where a byte is off the view).
fn dsp_bytes(fab: &Fab, prog: u32, len: u32) -> Vec<u8> {
    let Some(d) = fab.dsp.as_deref() else {
        return Vec::new();
    };
    let v = d.mem();
    (0..len)
        .map_while(|k| {
            let a = prog + k;
            let r = v.region(v.region_at(a)?)?;
            let b = r.backing?;
            fab.mem
                .stores
                .bytes(b.store)
                .get((b.offset + (a - r.base)) as usize)
                .copied()
        })
        .collect()
}

/// The DSP watched step by step: its first step, at `main`'s first bundle its vector pointers and the copy records'
/// destinations, and the interrupts it takes.
struct BootWatch(Arc<Mutex<BootSeen>>);

impl DspObserver<Fab> for BootWatch {
    fn step(&mut self, core: &Lead3<Fab>, fab: &Fab, _: &[DspAccess], how: DspStep) {
        if how != DspStep::Ran {
            return;
        }
        let mut s = lock(&self.0);
        let last = core.last();
        s.steps += 1;
        if s.first.is_none() {
            s.first = Some((last.entry, last.bundle));
        } else if let Some((vector, _)) = last.entry {
            let at = s.steps;
            s.taken.push((at, vector));
        }
        if s.main.is_none() && last.bundle == Some(DSP_MAIN) {
            let r = core.regs();
            let dst = DSP_COPIES
                .iter()
                .map(|&(_, dst, len)| dsp_bytes(fab, dst, len + (len & 1)))
                .collect();
            s.main = Some((s.steps, r.ivpd, r.ivph, dst));
        }
    }
}

/// The DSP's report as the node writes it: its agent's lines (gate, pc, counts, release) and its views'.
fn dsp_report(bus: &OnFabric<'_>) -> String {
    let mut s = String::new();
    if let Some(a) = bus.dsp.lead3() {
        let _ = a.report(&mut s);
    }
    if let Some(d) = bus.fab.dsp.as_deref() {
        let _ = d.report(&mut s);
    }
    let api = bus.fab.mem.stores.bytes(bus.fab.devs().api_ram);
    let cell = |o: usize| api.get(o..o + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
    s.push_str(&format!(
        "the MDI's cursors (m2d head, m2d tail, d2m head, d2m tail): {:?}; the d2m ring's first words {:04X?}\n",
        [cell(0x3E8), cell(0x3EA), cell(0x3EC), cell(0x3EE)],
        (0..8).map(|k| cell(0x1F4 + 2 * k)).collect::<Vec<_>>()
    ));
    if let Some(t) = bus.fab.tap.as_deref() {
        s.push_str(&format!(
            "the MDI tap: {:?} records (m2d, d2m), {} wipe(s), {} desync(s); the first: {:02X?}\n",
            t.tap.records, t.tap.wipes, t.tap.desyncs, t.first
        ));
    }
    if let Some(l) = bus.fab.devs().lle.as_deref() {
        let _ = l.irq.report(&mut s);
    }
    let c = &bus.fab.devs().catch;
    let rows: Vec<_> = c.reached_dsp().collect();
    s.push_str(&format!(
        "the DSP's accesses to rows no model answers (reads, writes): {rows:?}\n"
    ));
    let mut seen: Vec<(u32, bool, u32)> = Vec::new();
    for r in c.log.iter().filter(|r| r.dsp) {
        if !seen.iter().any(|x| (x.0, x.1, x.2) == (r.addr, r.write, r.pc)) && seen.len() < 48 {
            seen.push((r.addr, r.write, r.pc));
            s.push_str(&format!(
                "  dsp {} 0x{:08X} {} 0x{:04X} at pc 0x{:06X}\n",
                ngfxe_node_wd2::map::BLOCKS
                    .get(usize::from(r.row))
                    .map_or("?", |b| b.name),
                r.addr,
                if r.write { "write" } else { "read" },
                r.value,
                r.pc
            ));
        }
    }
    s
}

/// The trial's bus over the node's fabric (boxed: the trials' frames stay small).
fn on_fabric(n: &mut Wd2Node, kernel: u32) -> Result<Box<OnFabric<'_>>, Failed> {
    let banks = banks()?;
    let sdram = (0x0A00_0000, 0x0100_0000);
    let (fab, dsp) = n.parts_mut();
    // the DSP's boot watched from its release (LLE mode)
    let boot = dsp.lead3_mut().map(|a| {
        let w = Arc::new(Mutex::new(BootSeen::default()));
        a.observer = Some(Box::new(BootWatch(Arc::clone(&w))));
        w
    });
    if boot.is_some()
        && let Some(d) = fab.dsp.as_deref_mut()
    {
        d.steps = Some(Vec::new());
    }
    Ok(Box::new(OnFabric {
        fab,
        dsp,
        boot,
        banks,
        memories: [sdram, SRAM],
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
        kernel,
        cbus: Vec::new(),
        retired: 0,
        irqs: Vec::new(),
        fiqs: Vec::new(),
        tlb_at_cbus: None,
        lines: Vec::new(),
    }))
}

/// The page directory at `ttb` counted, as `wd2_mcu_boot` counts it.
fn directory(fab: &Fab, ttb: u32) -> Result<([u32; 4], [u32; 4]), Failed> {
    let word = |pa: u32| {
        fab.peek(pa, 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| fail(format!("the directory at {pa:#010x}: off the memories")))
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
    let die = die(fw)?;
    c.ok(
        "the first build's core with the unit's variant, laid by the factory from its installer",
        true,
    )?;
    let kernel = kernel_entry(&die)?;
    let mut n = node(&die)?;
    let mut bus = on_fabric(&mut n, kernel.entry)?;
    let mut cpu = core_at_reset();
    c.ok(
        "the core at the reset vector, Supervisor, interrupts masked, the MMU off; its identity the die's",
        cpu.cpsr() == CPSR_AT_RESET
            && cpu.pc() == ENTRY
            && !cpu.mmu().enabled()
            && cpu.cp15().midr() == MIDR
            && <Ti915tIds as TiIds>::CTR == CTR,
    )?;
    let mut lock = Lockstep::start(&bus, &cpu, u64::MAX)?;
    if lock.is_none() {
        say("NGFXE_ARM_REF is not set: the lockstep against the reference is SKIPPED");
    }
    let started = std::time::Instant::now();
    let mut seen = Seen::default();
    let steps = match run(&mut cpu, &mut bus, lock.as_mut(), &mut seen, (End::Kernel, 0)) {
        Ok(steps) => steps,
        Err(e) => {
            return Err(match lock.and_then(|l| l.lost) {
                Some((from, to)) if to - from > 1 => again(&die, from, &e),
                _ => e,
            });
        }
    };
    let took = started.elapsed();
    let t = cpu.mmu().counts();
    say(&format!(
        "the node from reset: {steps} instructions to the kernel's entry 0x{:08X} in {took:.1?}, {} register \
         accesses, {} table reads ({} first-level, {} second-level), {} TLB fills, {} emptied whole, {} single \
         invalidations",
        kernel.entry,
        bus.log.len(),
        bus.walks.len(),
        t.first,
        t.second,
        t.fills,
        t.flushes,
        t.invalidations
    ));
    let mmu = mmu_and_transfer(c, &bus)?;
    if let Some(l) = &lock {
        say(&format!(
            "in step with the reference: {} checks of {BATCH} instructions at most, {} Thumb BL pairs, {} interrupt \
             taken by both, {} set back",
            l.checks, l.pairs, l.irqs, l.resyncs
        ));
        c.ok(
            &format!(
                "{steps} instructions in step with the reference, {} checks of {BATCH} at most ({} Thumb BL pairs), \
                 one of them at the MMU's start, {} interrupt taken by both: every read answered the same, the path, \
                 every write and the registers alike",
                l.checks, l.pairs, l.irqs
            ),
            l.since == steps && l.irqs == 1 && l.resyncs == 0,
        )?;
    }
    let k = cpu.counts();
    c.ok(
        &format!(
            "no abort, no undefined instruction, no SWI, no FIQ; one IRQ: {:?}",
            bus.irqs
        ),
        k.pabt + k.dabt + k.undef + k.swi + k.fiq == 0 && k.irq == 1,
    )?;
    // the NOR dies, the SDRAM, the PLL
    let rows: Vec<u32> = [(0x00EC, 0x22F8), (0x00EC, 0x22F8), (0x00EC, 0x22FA)]
        .iter()
        .map(|&(m, d)| PARTS.iter().find(|p| (p.mfr, p.dev) == (m, d)).map_or(0x10, |p| p.kind))
        .collect();
    c.ok(
        &format!(
            "chip selects 0 to 2 identified as types {:x?}, the rows of the board's dies' ids",
            seen.kinds
        ),
        seen.kinds == rows,
    )?;
    for (i, a) in bus.fab.devs().nor.iter().enumerate() {
        let x = &a.nor;
        c.ok(
            &format!(
                "NOR die {i}: set to burst once (word {:#06x}), nothing programmed or erased",
                x.cfgreg_word
            ),
            x.burst_configured
                && x.n_cfgreg_writes == 1
                && x.cfgreg_word == 0x2AAA >> 1
                && x.n_program == 0
                && x.n_erase == 0,
        )?;
    }
    c.ok(&format!("the SDRAM probed: {:x?}", seen.probed), seen.probed == [0x20])?;
    let pll: Vec<(bool, u32)> = bus
        .log
        .iter()
        .filter(|r| r.addr == MCUPLL)
        .map(|r| (r.write, r.value))
        .collect();
    let polls = pll.iter().filter(|p| !p.0).count();
    c.ok(
        &format!(
            "MCUPLL written 0x69F0 and polled {polls} times until locked: {:x?}",
            pll.last()
        ),
        pll.first() == Some(&(true, 0x69F0)) && pll.last() == Some(&(false, 0x69F0 | MCUPLL_LOCK)),
    )?;
    writes_and_ports(c, &bus, &mmu)?;
    page_directory_and_after(c, &cpu, &bus, &mmu)?;
    hand_off(c, &cpu, &bus, &seen, &die, kernel, steps)?;
    live_tables(c, &cpu, &bus)?;
    // on through the kernel's start to its first thread switch, the reference still in step
    let at_entry = Entry::of(&cpu, &bus);
    let started = std::time::Instant::now();
    let switch = match run(&mut cpu, &mut bus, lock.as_mut(), &mut seen, (End::Switch, steps)) {
        Ok(switch) => switch,
        Err(e) => {
            return Err(match lock.and_then(|l| l.lost) {
                Some((from, to)) if to - from > 1 => again(&die, from, &e),
                _ => e,
            });
        }
    };
    say(&format!(
        "the kernel's start: {} instructions from its entry to its first thread switch in {:.1?}",
        switch - steps,
        started.elapsed()
    ));
    let k = cpu.counts();
    if let Some(l) = &lock {
        say(&format!(
            "in step with the reference to the switch: {} checks, {} Thumb BL pairs, {} IRQs and {} FIQs taken by \
             both, the reference set back {} times past a Thumb BX PC at a halfword address",
            l.checks, l.pairs, l.irqs, l.fiqs, l.resyncs
        ));
        c.ok(
            &format!(
                "on in step with the reference through the kernel's start to its first thread switch, {switch} \
                 instructions in all, {} checks, the kernel's {} software interrupts and {} IRQs and {} FIQs taken by \
                 both; one difference declared, the reference's PC past each of the {} runs of a Thumb BX PC at a \
                 halfword address (bit 1 kept, the core's word-aligned), set back to the core's",
                l.checks, k.swi, l.irqs, l.fiqs, l.resyncs
            ),
            l.since == switch && l.irqs == k.irq && l.fiqs == k.fiq && l.resyncs == seen.bx_pcs.len() as u64,
        )?;
    }
    kernel_start(c, &cpu, &bus, &seen, &at_entry, (steps, switch))?;
    self_tests(c, &cpu, &bus, &die)?;
    dsp_side(c, &bus, &die)?;
    // past the switch the node alone
    drop(lock);
    past_switch(c, &mut cpu, &mut bus, &mut seen, switch)?;
    drop(cpu);
    drop(bus);
    trace_section(c, &mut n)
}

/// Past the kernel's first thread switch, the node alone to [`NODE_STEPS_TO_STOP`]: no reset of the chip asked, nothing
/// it lacks met, what was touched on the way, the trace window's messages, the ISA tap's frames, and the rows no model
/// answers.
#[inline(never)]
fn past_switch<'a>(
    c: &mut Checks,
    cpu: &mut Arm<Ti915tLe, OnFabric<'a>>,
    bus: &mut OnFabric<'a>,
    seen: &mut Seen,
    switch: u64,
) -> Result<(), Failed> {
    let at_switch = Entry::of(cpu, bus);
    say(&format!("the DSP at the switch:\n{}", dsp_report(bus)));
    let started = std::time::Instant::now();
    let stop = run(cpu, bus, None, seen, (End::At(NODE_STEPS_TO_STOP), switch))?;
    say(&format!("the DSP at instruction {stop}:\n{}", dsp_report(bus)));
    say(&format!(
        "past the switch: {} instructions to instruction {stop}, where the node stopped without its DSP, in {:.1?}",
        stop - switch,
        started.elapsed()
    ));
    after_switch(c, cpu, bus, seen, &at_switch, (switch, stop))?;
    nos_past_wait(c, cpu, bus)?;
    trace_window(c, bus, switch)?;
    isa_tap(c, bus)?;
    let reached: Vec<String> = bus
        .fab
        .devs()
        .catch
        .reached()
        .map(|(name, r, w)| format!("{name} {r}/{w}"))
        .collect();
    say(&format!(
        "the rows no model answers, reached (reads/writes): {reached:?}; unknown accesses {} read, {} written",
        bus.fab.cx.fx.counters().n_unknown_reads,
        bus.fab.cx.fx.counters().n_unknown_writes
    ));
    Ok(())
}

/// The cellular software's start-up self-tests by its own table and results, at the kernel's first switch: the table's
/// records read from the die (each its name, its kind, its severity), the results in RAM through the core's tables, and
/// the MTC's start-up state \[C:fw: 4.0421.4's runner at `0x52A1FD8C` walks the table, stores each record's result and
/// raises the overall result to a failing record's severity; the MTC's start-up at `0x528B01C2` stores state 8 on a
/// fatal overall\]. The nine the table marks start-up tests are the nine Phoenix runs at power-up \[C:fw: report
/// 2026-12-10 §2.13\]; each passes on the board's own nets, its result 0, and the tests a PC asks for are not run.
#[inline(never)]
fn self_tests<'a>(
    c: &mut Checks,
    cpu: &Arm<Ti915tLe, OnFabric<'a>>,
    bus: &OnFabric<'a>,
    die: &[u8],
) -> Result<(), Failed> {
    let at = |va: u32| va.wrapping_sub(NOS_VIEW) as usize;
    let word = |va: u32| {
        die.get(at(va)..at(va) + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let name = |va: u32| -> Option<String> {
        let s = die.get(at(va)..)?;
        let end = s.iter().take(64).position(|&b| b == 0)?;
        std::str::from_utf8(&s[..end]).ok().map(String::from)
    };
    let (table, n) = SELFTEST_TABLE;
    let mut rows: Vec<(String, u8, u8)> = Vec::new();
    for k in 0..n {
        let r = table + 16 * k;
        let label = word(r + 4)
            .and_then(name)
            .ok_or_else(|| fail("a self-test record's name lies off the die"))?;
        let kind = die
            .get(at(r + 11))
            .copied()
            .ok_or_else(|| fail("a self-test record off the die"))?;
        let severity = die
            .get(at(r + 12))
            .copied()
            .ok_or_else(|| fail("a self-test record off the die"))?;
        rows.push((label, kind, severity));
    }
    let byte = |va: u32| virt_word(cpu, bus, va & !3).map(|w| (w >> (8 * (va & 3))) as u8);
    let results: Vec<u8> = (0..n)
        .map(|k| byte(SELFTEST_RESULTS + k).ok_or_else(|| fail("the self-tests' results lie off the RAM")))
        .collect::<Result<_, _>>()?;
    for ((label, kind, severity), r) in rows.iter().zip(&results) {
        say(&format!(
            "self-test {label}: kind {kind}, severity 0x{severity:02X}, result 0x{r:02X}"
        ));
    }
    let mut at_start: Vec<&str> = rows.iter().filter(|r| r.1 == 1).map(|r| r.0.as_str()).collect();
    at_start.sort_unstable();
    let mut want = SELFTESTS_AT_START.to_vec();
    want.sort_unstable();
    c.ok(
        &format!(
            "the cellular software's self-test table at {table:#x}, {n} records: the nine it runs at start-up the nine              Phoenix lists ({at_start:?})"
        ),
        at_start == want,
    )?;
    let passed = rows
        .iter()
        .zip(&results)
        .filter(|(r, _)| r.1 == 1)
        .all(|(_, &v)| v == 0);
    c.ok(
        &format!(
            "its results at {SELFTEST_RESULTS:#x} by its own store, as recorded ({results:02x?}): every start-up test \
             passed (0), none forced; the tests a PC asks for not run (3)"
        ),
        passed && results == SELFTEST_RESULTS_AT_SWITCH,
    )?;
    let state = byte(MTC_STATE);
    c.ok(
        &format!(
            "the MTC's start-up state at {MTC_STATE:#x} {state:02x?}, as recorded: not 8, the fatal self-test path's"
        ),
        state == Some(MTC_STATE_AT_SWITCH) && state != Some(8),
    )?;
    Ok(())
}

/// The ISA tap at the bound: armed at the two entries the tools resolve from the ROM's tables, its first frames once
/// the cellular software is ready (its DSP present): EStart's ISA version request down and the reply up, whose byte 11
/// is the version \[D: report 2026-12-10 §6.7; C:fw: the reply built at `0x528AF144`\].
#[inline(never)]
fn isa_tap(c: &mut Checks, bus: &OnFabric<'_>) -> Result<(), Failed> {
    use ngfxe_emu_instruments::isa::Way;
    let t = bus.fab.isa.as_ref().ok_or_else(|| fail("the ISA tap is not armed"))?;
    let lines = bus.lines.iter().filter(|(_, l)| l.starts_with("ISA  ")).count();
    say(&t.line());
    for f in t.log.iter().take(8) {
        say(&f.line());
    }
    let first = |w: Way| t.log.iter().find(|f| f.way == w);
    let (down, up) = (first(Way::Down), first(Way::Up));
    c.ok(
        &format!(
            "the ISA tap armed at the entries the ROM's tables name, down 0x{:08X} and up 0x{:08X}, its frames to the \
             bound as recorded ({} down, {} up, {lines} lines): the first down a version request (message 0x{:02X?}), \
             the first up its reply (version byte 0x{:02X?})",
            t.down,
            t.up,
            t.frames[0],
            t.frames[1],
            down.and_then(|f| f.bytes.get(9)),
            up.and_then(|f| f.bytes.get(11))
        ),
        (t.down, t.up) == ISA_ENTRIES
            && t.frames == ISA_FRAMES
            && down.and_then(|f| f.bytes.get(9)) == Some(&ISA_VERSION_REQ)
            && up.and_then(|f| f.bytes.get(11)) == Some(&ISA_VERSION),
    )?;
    Ok(())
}

/// The cellular software past its wait for its DSP at the bound, by its own state (peeks, \[C:fw: 4.0421.4's MTC
/// server and EKIF task\]): the router's presence byte for device `0x7C` set, the MTC's supervision byte
/// cleared, the variant's state 3 (EKIF's setter's call for NOS_READY); and the MDI's side of it: the DSP's first record
/// from device `0x7C` in the tap's transcript, `0x405` raised for it, the MCU's d2m tail at the DSP's head (taken).
#[inline(never)]
fn nos_past_wait<'a>(c: &mut Checks, cpu: &Arm<Ti915tLe, OnFabric<'a>>, bus: &OnFabric<'a>) -> Result<(), Failed> {
    let byte = |va: u32| virt_word(cpu, bus, va & !3).map(|w| (w >> (8 * (va & 3))) as u8);
    let (present, pending, state) = (
        byte(PRESENCE_7C),
        byte(DEVSYNC_PENDING),
        virt_word(cpu, bus, VARIANT_STATE),
    );
    c.ok(
        &format!(
            "the cellular software past its wait: the router's presence byte for device 0x7C (0x{PRESENCE_7C:08X}) \
             {present:x?}, the MTC's supervision byte (0x{DEVSYNC_PENDING:08X}) {pending:x?}, the variant's state \
             (0x{VARIANT_STATE:08X}) {state:x?}, no chip reset"
        ),
        present.is_some_and(|b| b != 0) && pending == Some(0) && state == Some(3) && !bus.fab.halted(),
    )?;
    let t = bus
        .fab
        .tap
        .as_deref()
        .ok_or_else(|| fail("the MDI's tap is not armed"))?;
    let first = t.first.iter().find(|r| r.0 == ngfxe_mdi::transcript::Dir::D2m);
    let api = bus.fab.mem.stores.bytes(bus.fab.devs().api_ram);
    let cell = |o: usize| api.get(o..o + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
    let irq = bus.fab.devs().lle.as_deref().map(|l| (l.irq.n_d2m, l.irq.n_m2d));
    say(&format!(
        "the MDI at the bound: {:?} records (m2d, d2m), {} wipe(s); the first {:02X?}; the cursors {:?}; 0x405 and \
         0x406 raised {irq:?}",
        t.tap.records,
        t.tap.wipes,
        t.first,
        [cell(0x3E8), cell(0x3EA), cell(0x3EC), cell(0x3EE)]
    ));
    c.ok(
        &format!(
            "the DSP's start report in the MDI's transcript: its first d2m record {first:02X?}, from device 0x{:02X?} on \
             resource 0x{:02X?}; 0x405 raised for it and the record taken (the d2m tail {} at the head {})",
            first.and_then(|r| r.2.get(2)),
            first.and_then(|r| r.2.get(3)),
            cell(0x3EE),
            cell(0x3EC)
        ),
        first.is_some_and(|r| r.2.get(2) == Some(&0x7C) && r.2.get(3) == Some(&0xD0))
            && irq.is_some_and(|i| i.0 >= 1)
            && cell(0x3EE) == cell(0x3EC),
    )?;
    Ok(())
}

/// A section of a node as a model to save and load ([`Node::visit_section`]).
struct NodeSection<'a>(&'a mut Wd2Node, usize);

impl ngfxe_emu_state::Visit for NodeSection<'_> {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        self.0.visit_section(self.1, v);
    }
}

/// The trace window's section at the stop, as the node saves it: the part's state (its open ports' bytes among it), and
/// the same bytes again once loaded back.
#[inline(never)]
fn trace_section(c: &mut Checks, n: &mut Wd2Node) -> Result<(), Failed> {
    let name = ngfxe_part_trace::osmo::SECTION.name;
    let k = n
        .sections()
        .iter()
        .position(|d| d.name == name)
        .ok_or_else(|| fail("the node registers no trace window section"))?;
    let saved = ngfxe_emu_state::save(name, &mut NodeSection(n, k)).map_err(|e| fail(format!("{e:?}")))?;
    let part = n
        .fab_mut()
        .d
        .osmo
        .as_mut()
        .ok_or_else(|| fail("no trace window"))
        .and_then(|o| ngfxe_emu_state::save(name, o).map_err(|e| fail(format!("{e:?}"))))?;
    ngfxe_emu_state::load(name, &mut NodeSection(n, k), &saved).map_err(|e| fail(format!("{e:?}")))?;
    let again = ngfxe_emu_state::save(name, &mut NodeSection(n, k)).map_err(|e| fail(format!("{e:?}")))?;
    c.ok(
        &format!(
            "the trace window's section `{name}` at the stop, {} bytes: the part's state as the node saves it, and the \
             same bytes once loaded back",
            saved.len()
        ),
        saved == part && again == saved,
    )?;
    Ok(())
}

/// The trace window's messages, as the node printed them: the kernel's debug text on port `0xE0` (its lines and three
/// of them as recorded), the cellular software's messages on its ports, each its text type `0xC3` read as its C string
/// (four of them as recorded), the reset routine's name the last before the stop; and the part's counts at the stop,
/// with the two ports the cellular software's event log fills and never closes.
#[inline(never)]
fn trace_window(c: &mut Checks, bus: &OnFabric<'_>, switch: u64) -> Result<(), Failed> {
    let t = traced(&bus.lines);
    let (to_switch, after): (Vec<Traced>, Vec<Traced>) = t.into_iter().partition(|m| m.at <= switch);
    let kernel: Vec<&Traced> = to_switch.iter().filter(|m| m.port == 0xE0).collect();
    for m in &kernel {
        say(&format!("the kernel's text, after instruction {}: {}", m.at, m.body));
    }
    let text = |m: &Traced| {
        m.body
            .strip_prefix("text \"")
            .and_then(|b| b.strip_suffix('"'))
            .map(String::from)
    };
    let recorded = KERNEL_TEXT
        .iter()
        .all(|&(at, want)| kernel.iter().any(|m| m.at == at && text(m).as_deref() == Some(want)));
    c.ok(
        &format!(
            "the kernel's debug text on the trace window's port 0xE0, {} lines to its first thread switch, each its \
             sink's one message, the ones recorded among them ({KERNEL_TEXT:?})",
            kernel.len()
        ),
        kernel.len() == KERNEL_LINES && kernel.iter().all(|m| text(m).is_some()) && recorded,
    )?;
    let nos: Vec<&Traced> = to_switch.iter().chain(&after).filter(|m| m.port != 0xE0).collect();
    for m in &nos {
        say(&format!(
            "the cellular software, port 0x{:02X}, after instruction {}: {}",
            m.port, m.at, m.body
        ));
    }
    c.ok(
        &format!(
            "the trace window's messages by port, to the switch {:x?} and past it to the bound {:x?}, as recorded: the \
             cellular software's first on port 0x{:02X} after instruction {}, no reset routine's name, no self-test \
             failure",
            by_port(&to_switch),
            by_port(&after),
            NOS_TEXT[0].1,
            NOS_TEXT[0].0
        ),
        by_port(&to_switch) == TRACE_TO_SWITCH
            && by_port(&after) == TRACE_TO_STOP
            && nos.first().map(|m| (m.at, m.port)) == Some((NOS_TEXT[0].0, NOS_TEXT[0].1))
            && !nos.iter().any(|m| m.body.contains("hw_reset_generate"))
            && !nos.iter().any(|m| m.body.contains("SELFTEST_FAIL")),
    )?;
    let ready = nos
        .iter()
        .find(|m| m.port == 0x60 && text(m).as_deref() == Some(NOS_READY_TEXT))
        .map(|m| m.at);
    c.ok(
        &format!(
            "the EKIF task's port (0x60) carries the MTC server's state announcement ({NOS_READY_TEXT:?}) after \
             instruction {ready:?}: the cellular software ready, its DSP present"
        ),
        ready == Some(NOS_READY_AT),
    )?;
    let recorded = NOS_TEXT.iter().all(|&(at, port, want)| {
        nos.iter()
            .any(|m| (m.at, m.port) == (at, port) && text(m).as_deref() == Some(want))
    });
    let blocks: Vec<(u64, u8)> = nos
        .iter()
        .filter(|m| m.body.starts_with("bin "))
        .map(|m| (m.at, m.port))
        .collect();
    c.ok(
        &format!(
            "each of the cellular software's messages its text type 0xC3, read as its C string with nothing past its \
             NUL, but the accessory server's binary blocks {blocks:?}, as recorded; the ones recorded among them \
             ({NOS_TEXT:?})"
        ),
        nos.iter().all(|m| text(m).is_some() || m.body.starts_with("bin ")) && blocks == NOS_BLOCKS && recorded,
    )?;
    let o = bus.fab.devs().osmo.as_ref().ok_or_else(|| fail("no trace window"))?;
    let counts = [o.n_bytes, o.n_messages, o.n_truncated, o.n_close_empty, o.n_reads];
    let open: Vec<(u8, u16)> = o
        .stream
        .iter()
        .enumerate()
        .filter(|(_, s)| s.open)
        .map(|(p, s)| (p as u8, s.len))
        .collect();
    c.ok(
        &format!(
            "the trace window at the stop as recorded: {} bytes taken, {} messages closed, {} cut at 256 bytes, {} \
             closes of an empty port, {} reads; open ports with their bytes {open:x?}, the cellular software's event log",
            counts[0], counts[1], counts[2], counts[3], counts[4]
        ),
        counts == TRACE_AT_STOP && open == TRACE_OPEN && o.n_messages as usize == to_switch.len() + after.len(),
    )?;
    Ok(())
}

/// The register writes, the display port apart, to the MMU's start and after it to the power-on check's transfer; the
/// display port's accesses and the panel's frame; the memory controller's words against the unit's.
#[inline(never)]
fn writes_and_ports(c: &mut Checks, bus: &OnFabric<'_>, mmu: &MmuOn) -> Result<(), Failed> {
    // the register writes, the display port apart, to the MMU's start and after it to the power-on check's transfer
    let dif = |a: u32| a.wrapping_sub(DIF) < 0x10;
    let to_cbus = bus.cbus_start.map_or(0, |t| t.step);
    let (set_up, after): (Vec<&Rec>, Vec<&Rec>) = bus
        .log
        .iter()
        .filter(|r| r.write && !dif(r.addr) && r.step <= to_cbus)
        .partition(|r| r.step <= mmu.step);
    let got: Vec<(u8, u32, u32)> = set_up.iter().map(|r| (r.size, r.addr, r.value)).collect();
    if got != NODE_WRITES {
        for r in &set_up {
            say(&format!(
                "{:>9} {:#010x} {} {:#010x} {:#x}",
                r.step, r.pc, r.size, r.addr, r.value
            ));
        }
    }
    c.ok(
        &format!(
            "the boot's {} register writes, the display port's apart, at the core-alone trial's addresses in order",
            BOOT_WRITES.len()
        ),
        set_up.iter().map(|r| (r.size, r.addr)).eq(BOOT_WRITES),
    )?;
    c.ok("their values, the node's models' as recorded", got == NODE_WRITES)?;
    let after: Vec<(u8, u32, u32)> = after.iter().map(|r| (r.size, r.addr, r.value)).collect();
    c.ok(
        &format!("its register writes from the MMU's start to the CBUS transfer, the core-alone trial's: {after:x?}"),
        after == WRITES_AFTER_MMU,
    )?;
    let count = |addr: u32, write: bool| bus.log.iter().filter(|r| r.addr == addr && r.write == write).count() as u32;
    let by_reg: Vec<(u32, u32)> = (0..3)
        .map(|k| (count(DIF + 4 * k, true), count(DIF + 4 * k, false)))
        .collect();
    c.ok(
        &format!(
            "the display port's writes and reads, INIT1, INIT2 and the FIFO: {by_reg:?} (the core-alone trial's \
             {BOOT_DIF:?}: its INIT1 read zero)"
        ),
        by_reg == NODE_DIF && by_reg[2] == BOOT_DIF[2],
    )?;
    // the panel at the hand-off: the boot's frame whole in its RAM, its commands all the panel's
    let panel = &bus.fab.devs().panel;
    let lcd = &panel.lcd;
    let white = lcd.ram().iter().filter(|&&p| p == 0xFFFF).count();
    c.ok(
        &format!(
            "the panel's frame: {} pixels at 16 bits, {white} of its 176 by 208 white, lit; its id read {} times; \
             {} commands, {} unknown, {} declared (0x24 and 0xD0)",
            lcd.n_pixels, panel.bus.n_reads, lcd.n_cmds, lcd.n_unknown_cmds, lcd.n_declared_cmds
        ),
        lcd.n_pixels == 2 * u64::from(BOOT_FRAME)
            && white == lcd.ram().len()
            && lcd.lit()
            && panel.bus.n_reads == u64::from(BOOT_DIF[2].1)
            && (lcd.n_unknown_cmds, lcd.n_declared_cmds, lcd.n_pixels_dropped) == (0, 2, 0),
    )?;
    // the memory controller at the end against the unit's: what holds with a basis, the rest said
    let tc = &bus.fab.devs().tc;
    let ours: Vec<u32> = (0..8).map(|k| tc.word(4 * k)).collect();
    say(&format!(
        "the memory controller's words at the hand-off: {ours:08x?}; the unit's: {UNIT_TC:08x?}"
    ));
    c.ok(
        "SDRAM_mode 0x37, as the unit's: 4.0421.4 writes 0x37, then 0x27 at the clock switch, then 0x37 again",
        ours[2] == UNIT_TC[2],
    )?;
    c.ok(
        "FLASH_config of chip selects 0 to 2: the Samsung timing's low bits 0x2136, as the unit's; chip select 0's \
         whole word the unit's",
        (0..3).all(|k| ours[4 + k] & 0xFFFF == UNIT_TC[4 + k] & 0xFFFF && ours[4 + k] & 0xFFFF == 0x2136)
            && ours[4] == UNIT_TC[4],
    )?;
    Ok(())
}

/// The MMU's start (the instruction, the regime lag's two instructions) and the power-on check's first CBUS transfer.
#[inline(never)]
fn mmu_and_transfer(c: &mut Checks, bus: &OnFabric<'_>) -> Result<MmuOn, Failed> {
    let mmu = bus.mmu_on.clone().ok_or_else(|| fail("the MMU never turned on"))?;
    c.ok(
        &format!(
            "the MMU on by the write at {MMU_ON:#x}, instruction {} (the node's count {NODE_STEPS})",
            mmu.step
        ),
        mmu.pc == MMU_ON && mmu.step == NODE_STEPS,
    )?;
    c.ok(
        &format!(
            "the two instructions after it, which the core runs as fetched before the write (its regime lag), \
             mapped onto themselves by the new translation: {:x?}",
            mmu.lag
        ),
        mmu.lag.iter().all(|&(va, pa)| pa == Some(va)),
    )?;
    let start = bus.cbus_start.ok_or_else(|| fail("no CBUS transfer started"))?;
    let (len, adr, _) = CBUS_ADC;
    c.ok(
        &format!(
            "on at virtual addresses to the power-on check's first CBUS transfer with a start bit (UIFCBDLR {:#06x}, \
             UIFCBAR {:#06x}), started by the store at {:#010x}: instruction {} (the node's count \
             {NODE_STEPS_TO_CBUS}, {} after the MMU's start)",
            start.cbdlr,
            start.cbar,
            start.pc,
            start.step,
            start.step - mmu.step
        ),
        start.step == NODE_STEPS_TO_CBUS && start.pc == CBUS_START && (start.cbdlr, start.cbar) == (len, adr),
    )?;
    Ok(mmu)
}

/// The page directory as the MMU came on, then the coprocessor operations, the TLB's work and the entries walked from
/// there to the power-on check's transfer, as on the core alone.
#[inline(never)]
fn page_directory_and_after<'a>(
    c: &mut Checks,
    _cpu: &Arm<Ti915tLe, OnFabric<'a>>,
    bus: &OnFabric<'a>,
    mmu: &MmuOn,
) -> Result<(), Failed> {
    // the page directory as the MMU came on
    c.ok(&format!("the page directory at {TTB:#x}, in the SDRAM"), mmu.ttb == TTB)?;
    c.ok("domain 0 a manager, the others clients", mmu.dacr == 0x5555_5557)?;
    c.ok(
        "the control register: MMU, alignment, caches, write buffer, ROM protection, high vectors",
        mmu.control == 0x0000_327F,
    )?;
    c.ok(
        &format!(
            "the directory's first-level entries, fault, coarse, section and fine: {:?}",
            mmu.first
        ),
        mmu.first == FIRST_LEVEL,
    )?;
    c.ok(
        &format!(
            "its coarse tables' entries, fault, large, small and tiny: {:?}",
            mmu.second
        ),
        mmu.second == SECOND_LEVEL,
    )?;
    // after the MMU's start to the power-on check's transfer, as on the core alone
    let to_cbus = bus.cbus_start.map_or(0, |t| t.step);
    let ops: Vec<(bool, u8, u8, u8)> = ops_of(bus.cp15.iter().filter(|&&(n, _, _)| n <= to_cbus));
    c.ok(
        &format!("the coprocessor operations after the MMU's start, the core-alone trial's: {ops:?}"),
        bus.cp15.iter().all(|&(_, _, op)| op >> 28 == 0xE) && ops == CP15_AFTER_MMU,
    )?;
    let got = bus.tlb_at_cbus.unwrap_or_default();
    let walked: Vec<(u32, u32)> = bus
        .walks
        .iter()
        .filter(|&&(n, _, _)| n <= to_cbus)
        .map(|&(_, pa, v)| (pa, v))
        .collect();
    c.ok(
        &format!(
            "the TLB's work from reset to the power-on check's transfer, the core-alone trial's: walks, fills, \
             emptyings whole and single invalidations {got:?}; the entries walked, all after the MMU's start, as listed"
        ),
        got == TLB_TO_CBUS && walked == WALKS_TO_CBUS && bus.walks.iter().all(|&(n, _, _)| n > NODE_STEPS),
    )?;
    Ok(())
}

/// The coprocessor operations of `cp15`'s records: (a write, CRn, CRm, opcode 2).
fn ops_of<'a>(cp15: impl Iterator<Item = &'a (u64, u32, u32)>) -> Vec<(bool, u8, u8, u8)> {
    cp15.map(|&(_, _, op)| {
        let r = ngfxe_cpu_arm::CpReg::of(op);
        (op & (1 << 20) == 0, r.crn, r.crm, r.opc2)
    })
    .collect()
}

/// The word at virtual address `va` as the core's MMU translates it now; `None` where nothing maps it.
fn virt_word<'a>(cpu: &Arm<Ti915tLe, OnFabric<'a>>, bus: &OnFabric<'a>, va: u32) -> Option<u32> {
    pa_of(cpu, bus, va).and_then(|pa| bus.word(pa))
}

/// From the power-on check to the kernel's entry: the power chip's transfers, the interrupt and its handler's path, the
/// digests passed on the boot's own MD5, the hand-off (the cellular software's view of flash mapped, the high vectors
/// on, the stack the ROM's header gives), and what the MMU did on the way, after `steps` instructions.
#[inline(never)]
fn hand_off<'a>(
    c: &mut Checks,
    cpu: &Arm<Ti915tLe, OnFabric<'a>>,
    bus: &OnFabric<'a>,
    seen: &Seen,
    die: &[u8],
    kernel: ngfxe_node_wd2::node::KernelEntry,
    steps: u64,
) -> Result<(), Failed> {
    let d = bus.fab.devs();
    let m = &d.uif.cbus;
    say(&format!("the CBUS transfers the power chip took: {:x?}", bus.cbus));
    say(&format!(
        "the interrupt after instruction {:?}; the digests from {:?} to {:?}; the hand-off after {steps}",
        bus.irqs, seen.digests_from, seen.digests_done
    ));
    c.ok(
        &format!(
            "the power chip took the boot's {} CBUS transfers in WD2's form, in order, as recorded; the master counted \
             no direction mismatch, overrun or transfer to no device",
            bus.cbus.len()
        ),
        bus.cbus == CBUS_TRANSFERS && m.n_dir_mismatch + m.n_overrun + m.n_no_target == 0,
    )?;
    c.ok(
        &format!(
            "the power chip converted channel 6 once, its input the model's own ({:#06x}), and counted {} reads and {} \
             writes",
            d.uem.adc_read(6),
            d.uem.n_cbus_reads,
            d.uem.n_cbus_writes
        ),
        d.uem.adc_channel == 6 && d.uem.n_adc_conversions == 1,
    )?;
    let outcome = virt_word(cpu, bus, OUTCOME);
    say(&format!(
        "the interrupt after instruction {:?}; Timer0's zeros {}; the power-on check's outcome {outcome:?}",
        bus.irqs, d.timers.t[0].zeros
    ));
    c.ok(
        &format!(
            "one interrupt, Timer0's, after instruction {NODE_IRQ}, its handler finding the power key held: the \
             outcome 1 at {OUTCOME:#x}"
        ),
        bus.irqs.len() == 1
            && bus.irqs.first().map(|i| i.0) == Some(NODE_IRQ)
            && d.timers.t[0].zeros == 1
            && outcome == Some(1),
    )?;
    // the digests, passed on the boot's own MD5
    let (from, done) = (
        seen.digests_from.unwrap_or_default(),
        seen.digests_done.unwrap_or_default(),
    );
    say(&format!(
        "the digests from instruction {from} to {done}: {} instructions, the interrupt's handler among them",
        done.saturating_sub(from)
    ));
    let digests = ngfxe_fw_mcu::wd2::digests(die).ok_or_else(|| fail("no digest table"))?;
    let entry0 = digests
        .iter()
        .find(|e| e.entry == ngfxe_fw_mcu::wd2::EXTENSION_ENTRY)
        .ok_or_else(|| fail("no digest entry 0"))?;
    let result = bus
        .fab
        .peek(DIGEST_RESULT, 16)
        .ok_or_else(|| fail("the digest's result"))?;
    c.ok(
        &format!(
            "past the digests ({}): both checked, entry 1's and entry 0's, the loop at {DIGEST_HANG:#x} never \
             reached, the MD5 left at {DIGEST_RESULT:#x} entry 0's as the tools read it",
            done.saturating_sub(from)
        ),
        (from, done) == NODE_DIGESTS && !seen.hung && result == entry0.md5.as_slice(),
    )?;
    // the hand-off
    let stack = u32::from_le_bytes(die.get(0x9C..0xA0).and_then(|b| b.try_into().ok()).unwrap_or_default());
    let size = virt_word(cpu, bus, kernel.image + 0x34).unwrap_or_default();
    let control = ngfxe_cpu_arm::cp::Ti925tCp15::control(cpu.cp15());
    let view: Vec<Option<u32>> = (0..5).map(|k| pa_of(cpu, bus, NOS_VIEW + k * 0x10_0000)).collect();
    say(&format!(
        "the hand-off after instruction {steps}: pc 0x{:08X}, sp 0x{:08X}, control 0x{control:08X}; the cellular \
         software's view {view:x?}",
        cpu.pc(),
        cpu.gpr(13)
    ));
    let read = ngfxe_node_wd2::node::KernelEntry::read(|pa| bus.word(pa), |va| pa_of(cpu, bus, va));
    c.ok(
        &format!(
            "the node reads the kernel's entry as the boot does, through the boot's own tables: {read:x?}, the tools' \
             reading of the ROM"
        ),
        read == Some(kernel),
    )?;
    c.ok(
        &format!(
            "the boot hands over to the kernel's entry 0x{:08X} after {steps} instructions (the node's count \
             {NODE_STEPS_TO_KERNEL}): the stack the ROM's header gives (0x{:08X}), the high vectors on, the cellular \
             software's view of flash 0 to 0x4FFFFF mapped at {NOS_VIEW:#x}",
            kernel.entry,
            stack.wrapping_add(size).wrapping_sub(16)
        ),
        steps == NODE_STEPS_TO_KERNEL
            && cpu.pc() == kernel.entry
            && cpu.gpr(13) == stack.wrapping_add(size).wrapping_sub(16)
            && control & (1 << 13) != 0
            && view == (0..5).map(|k| Some(k * 0x10_0000)).collect::<Vec<_>>(),
    )?;
    let ops = ops_of(
        bus.cp15
            .iter()
            .filter(|&&(n, _, _)| n > bus.cbus_start.map_or(0, |t| t.step)),
    );
    let t = cpu.mmu().counts();
    let got = [t.first, t.second, t.fills, t.flushes, t.invalidations];
    let (first, second) = directory(bus.fab, cpu.mmu().ttb())?;
    say(&format!(
        "after the power-on check: coprocessor operations {ops:?}; the TLB's work from reset {got:?}; the directory \
         at the hand-off {first:?}, its coarse tables {second:?}"
    ));
    c.ok(
        "the coprocessor operations from the power-on check to the hand-off, the TLB's work and the directory's \
         entries at the hand-off, as recorded",
        ops == CP15_TO_KERNEL
            && got == TLB_TO_KERNEL
            && first == FIRST_LEVEL_AT_KERNEL
            && second == SECOND_LEVEL_AT_KERNEL,
    )?;
    Ok(())
}

/// What the run had seen when the kernel's first instruction was next: the register accesses and CBUS transfers kept so
/// far, the rows no model answers by their counts, the core's exception counts, and the kernel's current-thread word.
struct Entry {
    log: usize,
    cbus: usize,
    reached: Vec<(&'static str, u64, u64)>,
    unknown: (u64, u64),
    swi: u64,
    irq: u64,
    fiq: u64,
    rom_calls: [u64; ngfxe_node_wd2::rom::ENTRIES.len()],
    current: Option<u32>,
}

impl Entry {
    fn of<'a>(cpu: &Arm<Ti915tLe, OnFabric<'a>>, bus: &OnFabric<'a>) -> Entry {
        let k = bus.fab.cx.fx.counters();
        Entry {
            log: bus.log.len(),
            cbus: bus.cbus.len(),
            reached: bus.fab.devs().catch.reached().collect(),
            unknown: (k.n_unknown_reads, k.n_unknown_writes),
            swi: cpu.counts().swi,
            irq: cpu.counts().irq,
            fiq: cpu.counts().fiq,
            rom_calls: bus.fab.rom_calls,
            current: virt_word(cpu, bus, CURRENT_THREAD),
        }
    }
}

/// What a run touched from the moment `at` was taken.
struct Touched {
    /// Its register accesses by row of the die's SoC table in the order first reached: (row, reads, writes).
    rows: Vec<(&'static str, u64, u64)>,
    /// Its CBUS transfers by device: (device, transfers).
    cbus: Vec<(u8, u64)>,
    /// Its CBUS transfers to the current gauge (device 4), in order: (register, bits, a write, the data).
    gauge: Vec<(u8, u8, bool, u32)>,
    /// The rows no model answers, by their reads and writes.
    catch: Vec<(&'static str, u64, u64)>,
    /// The unknown accesses, (reads, writes).
    unknown: (u64, u64),
    /// The calls of each declared entry of the on-chip ROM.
    rom: Vec<u64>,
}

/// What a run touched from the moment `at` was taken.
fn touched<'a>(bus: &OnFabric<'a>, at: &Entry) -> Touched {
    let row_of = |a: u32| {
        ngfxe_node_wd2::map::BLOCKS
            .iter()
            .find(|b| b.span().is_some_and(|s| s.holds(a)))
            .map_or("?", |b| b.name)
    };
    let mut rows: Vec<(&str, u64, u64)> = Vec::new();
    for r in &bus.log[at.log..] {
        let name = row_of(r.addr);
        match rows.iter_mut().find(|x| x.0 == name) {
            Some(x) if r.write => x.2 += 1,
            Some(x) => x.1 += 1,
            None => rows.push((name, u64::from(!r.write), u64::from(r.write))),
        }
    }
    let mut cbus: Vec<(u8, u64)> = Vec::new();
    let mut gauge = Vec::new();
    for &(device, reg, bits, write, data) in &bus.cbus[at.cbus..] {
        match cbus.iter_mut().find(|x| x.0 == device) {
            Some(x) => x.1 += 1,
            None => cbus.push((device, 1)),
        }
        if device == 4 {
            gauge.push((reg, bits, write, data));
        }
    }
    let catch: Vec<(&str, u64, u64)> = bus
        .fab
        .devs()
        .catch
        .reached()
        .map(|(name, r, w)| {
            let before = at.reached.iter().find(|x| x.0 == name).map_or((0, 0), |x| (x.1, x.2));
            (name, r - before.0, w - before.1)
        })
        .filter(|x| x.1 + x.2 != 0)
        .collect();
    let k = bus.fab.cx.fx.counters();
    Touched {
        rows,
        cbus,
        gauge,
        catch,
        unknown: (k.n_unknown_reads - at.unknown.0, k.n_unknown_writes - at.unknown.1),
        rom: bus.fab.rom_calls.iter().zip(at.rom_calls).map(|(n, b)| n - b).collect(),
    }
}

/// One message of the trace window as the node printed it: the instruction its close followed, its port, and what
/// follows the port's channel (` text "…"`, ` bin len=… …`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Traced {
    at: u64,
    port: u8,
    body: String,
}

/// The trace window's messages among `lines` (`OSMO ts=… port=0x… ch=…(…) …`), in order.
fn traced(lines: &[(u64, String)]) -> Vec<Traced> {
    lines
        .iter()
        .filter(|(_, l)| l.starts_with("OSMO "))
        .filter_map(|(at, l)| {
            let p = l.find("port=0x")? + 7;
            let port = u8::from_str_radix(l.get(p..p + 2)?, 16).ok()?;
            let ch = l.find(" ch=")?;
            let body = l.get(ch..)?.split_once(") ")?.1.to_owned();
            Some(Traced { at: *at, port, body })
        })
        .collect()
}

/// The messages of `t` by port, `(port, messages)`, in port order.
fn by_port(t: &[Traced]) -> Vec<(u8, u64)> {
    let mut out: Vec<(u8, u64)> = Vec::new();
    for m in t {
        match out.iter_mut().find(|x| x.0 == m.port) {
            Some(x) => x.1 += 1,
            None => out.push((m.port, 1)),
        }
    }
    out.sort_unstable();
    out
}

/// The kernel's start, from its entry (`steps`) to its first thread switch (`switch`): the switch shown by the kernel's
/// own state, its reschedule routine's store of a new thread in its current-thread word, after its initialisation's two
/// stores; the exceptions on the way (the kernel's software interrupts, the tick's and the 2G body's interrupts, the
/// FIQs of the cellular software's FBUS port) and no abort or undefined instruction; the runs of a Thumb `BX PC` at a
/// halfword address; its tick's timer as the timer model holds it; and what the kernel and the cellular software
/// touched: their register accesses by row, CBUS transfers, the rows no model answers, the unknown accesses and the
/// on-chip ROM's declared entries' calls.
#[inline(never)]
fn kernel_start<'a>(
    c: &mut Checks,
    cpu: &Arm<Ti915tLe, OnFabric<'a>>,
    bus: &OnFabric<'a>,
    seen: &Seen,
    at: &Entry,
    (steps, switch): (u64, u64),
) -> Result<(), Failed> {
    // the kernel's own state: its current-thread word
    say(&format!(
        "the kernel's current-thread word at {CURRENT_THREAD:#x}: {:x?} at its entry, then {:x?} (instruction, store, \
         value); its reschedule routine's store at {SWITCH_STORE:#x} run {} times",
        at.current, seen.current, seen.switch_stores
    ));
    let changes: Vec<(u32, u32)> = seen.current.iter().map(|&(_, pc, v)| (pc, v)).collect();
    c.ok(
        &format!(
            "the kernel's first thread switch {} instructions into its start (the node's count \
             {NODE_STEPS_TO_SWITCH}): its current-thread word 0 at its entry, set by its initialisation's own stores \
             at {INIT_STORES:x?} to {INIT_THREADS:x?} (a thread record on its stack, then the initial thread), then by \
             its reschedule routine's store at {SWITCH_STORE:#x} to the thread {SWITCH_THREAD:#x}, its first switch \
             ({:x?})",
            switch - steps,
            changes
        ),
        switch == NODE_STEPS_TO_SWITCH
            && seen.switch_at == Some(switch)
            && at.current == Some(0)
            && changes
                == [
                    (INIT_STORES[0], INIT_THREADS[0]),
                    (INIT_STORES[1], INIT_THREADS[1]),
                    (SWITCH_STORE, SWITCH_THREAD),
                ]
            && seen.switch_stores == 1,
    )?;
    let k = cpu.counts();
    say(&format!(
        "from the kernel's entry to its first switch: {} software interrupts, {} IRQs, {} FIQs (after instructions \
         {:?})",
        k.swi - at.swi,
        k.irq - at.irq,
        k.fiq - at.fiq,
        bus.fiqs.iter().map(|f| f.0).collect::<Vec<_>>()
    ));
    c.ok(
        &format!(
            "on the way the kernel's {} software interrupts (exec calls), {} IRQs and {} FIQs, as recorded, and no \
             abort or undefined instruction",
            k.swi - at.swi,
            k.irq - at.irq,
            k.fiq - at.fiq
        ),
        at.swi == 0
            && (k.swi - at.swi, k.irq - at.irq, k.fiq - at.fiq) == EXCEPTIONS_TO_SWITCH
            && k.pabt + k.dabt + k.undef == 0,
    )?;
    c.ok(
        &format!(
            "on the way a Thumb BX PC at a halfword address run at {:x?}, as recorded: the way into the ARM code of \
             the helpers around the cellular software's call of the on-chip ROM's deciphering, each into the word \
             below",
            seen.bx_pcs
        ),
        seen.bx_pcs == BX_PCS_TO_SWITCH,
    )?;
    // the tick's timer
    let after = &bus.log[at.log..];
    let t0 = &bus.fab.devs().timers.t[0];
    let wrote = |addr: u32, v: u32| after.iter().any(|r| r.write && r.addr == addr && r.value == v);
    let (num, den) = t0.clock.ratio();
    let us = f64::from(TICK_PERIOD) * 1e6 * num as f64 / den as f64 / TIME_BASE.master_hz() as f64;
    c.ok(
        &format!(
            "Timer0 set up as the kernel's tick, MODE 2 and PERIOD {TICK_PERIOD} counts, which the timer model holds: \
             {us:.1} us at 30.875 MHz, 1/64 s"
        ),
        wrote(0x0C12_0A04, 2)
            && wrote(0x0C12_0A18, TICK_PERIOD)
            && t0.mode == 2
            && t0.period == TICK_PERIOD
            && (us - 15_625.0).abs() < 1.0,
    )?;
    // STI, the UPP's window: what the kernel's debug set-up and the cellular software's start wrote
    let st = &bus.fab.devs().sti;
    let sti = (st.store, [st.n_sti_reads, st.n_sti_reads_other, st.n_sti_writes]);
    c.ok(
        &format!(
            "STI at the switch, its halfwords {:#06x?} and its reads of STICR0, of the others and its writes {:?}, as \
             the kernel's debug set-up and the cellular software's start left it, as recorded",
            sti.0, sti.1
        ),
        sti == STI_AT_SWITCH,
    )?;
    // what the kernel's start touched
    let t = touched(bus, at);
    say(&format!(
        "the kernel's start's register accesses by row (reads, writes): {:?}",
        t.rows
    ));
    say(&format!(
        "its CBUS transfers by device {:?}, the current gauge's {:x?}",
        t.cbus, t.gauge
    ));
    say(&format!(
        "the rows no model answers, reached in the kernel's start (reads, writes): {:?}; unknown accesses {:?}; the \
         on-chip ROM's declared entries called {:?} times",
        t.catch, t.unknown, t.rom
    ));
    c.ok(
        "what the kernel's start touched to its first switch, as recorded: its register accesses by row, its CBUS \
         transfers by device and the current gauge's in order (cbus.dll's checks of it, then the cellular software's \
         gauge driver), the rows no model answers, its unknown accesses, and the calls of the on-chip ROM's three \
         declared entries",
        t.rows == KERNEL_ROWS
            && t.cbus == KERNEL_CBUS
            && t.gauge == KERNEL_GAUGE
            && t.catch == KERNEL_CATCH
            && t.unknown == KERNEL_UNKNOWN
            && t.rom == ROM_CALLS_TO_SWITCH,
    )?;
    Ok(())
}

/// The DSP's side at the switch, as the cellular software's DSP start left it: LEAD3MMI's latches, and the DSP memory
/// window holding the program's two boot blocks, each the image's bytes after its count with the two halfwords of each
/// word swapped, at its place, and nothing else.
#[inline(never)]
fn dsp_side(c: &mut Checks, bus: &OnFabric<'_>, die: &[u8]) -> Result<(), Failed> {
    let l = &bus.fab.devs().lead3mmi;
    c.ok(
        &format!(
            "LEAD3MMI's latches {:#06x?}, each written {:?} times, as the DSP start left them, as recorded",
            l.reg, l.n_wr
        ),
        (l.reg, l.n_wr) == LEAD3MMI_AT_SWITCH,
    )?;
    let half = |at: usize| die.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    // the DSP's order: each of the image's halfwords a DSP word, most significant byte first
    let swapped = |b: &[u8]| -> Vec<u8> { b.chunks(2).flat_map(|h| [h[1], h[0]]).collect() };
    let first = DSP_PROGRAM + 2;
    let second = first + DSP_BOOT_LEN[0] as usize + 2;
    let counts = (half(DSP_PROGRAM), half(second - 2));
    let mut held = true;
    for (k, from) in [first, second].into_iter().enumerate() {
        let n = DSP_BOOT_LEN[k] as usize;
        let block = die
            .get(from..from + n)
            .ok_or_else(|| fail("the DSP program's block off the die"))?;
        held &= bus.fab.peek(DSP_BOOT[k], DSP_BOOT_LEN[k]) == Some(swapped(block).as_slice());
    }
    c.ok(
        &format!(
            "the DSP's large RAM holds the program's two boot blocks in the DSP's order, each the image's bytes after \
             its count (counts {counts:?}) as DSP words, most significant byte first: {} bytes at MCU 0x{:08X} \
             (program byte 0x85FF00) and {} at 0x{:08X} (0x820100), as the DSP start copies them through its lanes",
            DSP_BOOT_LEN[0], DSP_BOOT[0], DSP_BOOT_LEN[1], DSP_BOOT[1]
        ),
        counts == (Some(DSP_COUNTS.0), Some(DSP_COUNTS.1)) && held,
    )?;
    dsp_boot(c, bus, die)?;
    // DSPMIF's R2 as the MCU writes it: the park, then the release, the DSP start's last store
    let r2: Vec<(u64, u32)> = bus
        .log
        .iter()
        .filter(|r| r.write && r.addr == DSPMIF_R2)
        .map(|r| (r.step, r.value))
        .collect();
    let h = bus.fab.devs().dsp_hold;
    say(&format!(
        "DSPMIF's R2 from the MCU (instruction, value): {r2:x?}; the hold's {} write(s), {} release(s), {} hold(s)",
        h.writes, h.releases, h.holds
    ));
    c.ok(
        &format!(
            "the DSP held by the MCU's last R2 alone: parked with 0x2A, released once by 0x500, the DSP start's last \
             store, after instruction {}",
            r2.last().map_or(0, |w| w.0)
        ),
        r2 == [(DSP_START[0], 0x2A), (DSP_START[1], 0x500)]
            && (h.value, h.writes, h.releases, h.holds) == (0x500, 2, 1, 0)
            && !h.held(),
    )?;
    // the system select's set and clear (CTSISSSR, CTSISSCR) and the API RAM's first and last access, by instruction
    let ss: Vec<(u64, u32, u32)> = bus
        .log
        .iter()
        .filter(|r| r.write && (r.addr == 0x0C15_0002 || r.addr == 0x0C15_0004))
        .map(|r| (r.step, r.addr, r.value))
        .collect();
    let api_at: Vec<u64> = bus
        .log
        .iter()
        .filter(|r| r.addr.wrapping_sub(API_RAM.0) < API_RAM.1)
        .map(|r| r.step)
        .collect();
    c.ok(
        &format!(
            "the system select's writes (instruction, register, value) as recorded, its bit 0 set last by the MDI \
             reset right after its API RAM accesses (from instruction {:?}, the last before the bit {:?}): {ss:x?}",
            api_at.first(),
            api_at.iter().rfind(|&&n| n < SYSTEM_SELECT[3].0)
        ),
        ss == SYSTEM_SELECT && api_at.iter().rfind(|&&n| n < SYSTEM_SELECT[3].0) == Some(&API_RESET_END),
    )?;
    // the cellular software's MDI side to the switch, by cell of the API RAM: (offset, reads, writes)
    let mut cells: Vec<(u32, u64, u64)> = Vec::new();
    for r in bus.log.iter().filter(|r| r.addr.wrapping_sub(API_RAM.0) < API_RAM.1) {
        let off = r.addr - API_RAM.0;
        let at = match cells.iter().position(|c| c.0 == off) {
            Some(k) => k,
            None => {
                cells.push((off, 0, 0));
                cells.len() - 1
            }
        };
        if r.write {
            cells[at].2 += 1;
        } else {
            cells[at].1 += 1;
        }
    }
    say(&format!(
        "the cellular software's API RAM accesses to the switch, by cell in the order first reached (offset, reads, \
         writes): {cells:x?}"
    ));
    // the cells as runs at a constant stride with the same counts: (first offset, cells, stride, reads, writes)
    let mut runs: Vec<(u32, u32, u32, u64, u64)> = Vec::new();
    for &(off, r, w) in &cells {
        if let Some(last) = runs.last_mut() {
            let end = last.0 + (last.1 - 1) * last.2;
            let step = off.wrapping_sub(end);
            if (last.3, last.4) == (r, w)
                && ((last.1 == 1 && (step == 1 || step == 2)) || (last.1 > 1 && step == last.2))
            {
                if last.1 == 1 {
                    last.2 = step;
                }
                last.1 += 1;
                continue;
            }
        }
        runs.push((off, 1, 0, r, w));
    }
    c.ok(
        &format!(
            "the cellular software's MDI reaches the API RAM's store by its descriptor's cells, as recorded: its reset's \
             four cursors, the 30 semaphore bytes from +0xFE0 and +0x3F0/+0x3F2, then the rings' words both ways, {} \
             cells in all, in runs {runs:x?}",
            cells.len()
        ),
        runs == API_TO_SWITCH,
    )?;
    Ok(())
}

/// The DSP's boot, as the watch saw it to `main` (LLE mode): one release, at the DSP start's last store; its first step
/// the reset vector's, into the handler at the vector table's target; at `main`'s first bundle the vector pointers moved
/// to the vector table's copy and every copy record's destination the image's source in the DSP's order (an odd
/// record's last word padded with `0x20`, as the copy routine pads it).
#[inline(never)]
fn dsp_boot(c: &mut Checks, bus: &OnFabric<'_>, die: &[u8]) -> Result<(), Failed> {
    let Some(a) = bus.dsp.lead3() else {
        say("the DSP's core is not built (no LLE mode): its boot is SKIPPED");
        return Ok(());
    };
    let w = bus
        .boot
        .as_ref()
        .ok_or_else(|| fail("the DSP's boot was not watched"))?;
    let seen = lock(w);
    let s = a.agent.stats();
    c.ok(
        &format!(
            "the DSP released once, by the MCU's 0x500 (its first run at step {:?}), never held again: {} release(s), \
             {} hold(s)",
            a.released_at, s.releases, s.holds
        ),
        s.releases == 1 && s.holds == 0 && a.released_at.is_some(),
    )?;
    say(&format!(
        "the DSP's boot: its first step {:x?}; main's first bundle after {:?} steps watched",
        seen.first,
        seen.main.as_ref().map(|m| m.0)
    ));
    c.ok(
        &format!(
            "the DSP's first step enters the reset vector at program byte 0xFFFF00 and runs the handler at 0x{DSP_RESET:06X}, \
             the target of the vector table the MCU copied: {:x?}",
            seen.first
        ),
        matches!(seen.first, Some((Some((0, _)), Some(b))) if b == DSP_RESET),
    )?;
    let Some((_, ivpd, ivph, dst)) = seen.main.as_ref() else {
        return Err(fail("the DSP never reached main"));
    };
    let mut same = Vec::new();
    for (k, &(src, _, len)) in DSP_COPIES.iter().enumerate() {
        let (src, len) = (src as usize, len as usize);
        // the image's source in the DSP's order: each halfword a DSP word, most significant byte first; an odd
        // record's last word its last byte and the pad
        let whole = len & !1;
        let mut want: Vec<u8> = die
            .get(src..src + whole)
            .ok_or_else(|| fail("a copy record's source off the die"))?
            .chunks(2)
            .flat_map(|h| [h[1], h[0]])
            .collect();
        if len & 1 == 1 {
            want.extend([die.get(src + len).copied().unwrap_or(0), DSP_PAD]);
        }
        same.push(dst.get(k).is_some_and(|d| *d == want));
    }
    c.ok(
        &format!(
            "at main (0x{DSP_MAIN:06X}) the handler has moved the vectors (IVPD 0x{ivpd:04X}, IVPH 0x{ivph:04X}) and \
             copied its eight records from the flash window, each destination the image's source in the DSP's order: \
             {same:?}"
        ),
        (*ivpd, *ivph) == (DSP_IVP, DSP_IVP) && same.iter().all(|&x| x) && same.len() == DSP_COPIES.len(),
    )?;
    // main on to its idle: its port accesses, its first record, its IDLE
    let core = a.agent.core();
    let rows: Vec<(&str, u64, u64)> = bus.fab.devs().catch.reached_dsp().collect();
    c.ok(
        &format!(
            "the DSP's accesses to rows no model answers, as recorded (row, reads, writes): {rows:?}; the RHEA bridge, \
             MFI's SIO-A and SCU answered by their models"
        ),
        rows == DSP_CATCH,
    )?;
    let api = bus.fab.mem.stores.bytes(bus.fab.devs().api_ram);
    let cell = |o: usize| api.get(o..o + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
    let cursors = [cell(0x3E8), cell(0x3EA), cell(0x3EC), cell(0x3EE)];
    let first: Vec<u16> = (0..DSP_FIRST_D2M.len()).map(|k| cell(0x1F4 + 2 * k)).collect();
    c.ok(
        &format!(
            "the DSP's first record in the d2m ring, after the MDI reset: the cursors {cursors:?} (its d2m head moved \
             by its words, the MCU's tail after it, its own m2d posts waiting), the record {first:04X?}, from device \
             0x{:02X} on resource 0x{:02X}",
            first.get(1).map_or(0, |w| w >> 8),
            first.get(1).map_or(0, |w| w & 0xFF)
        ),
        cursors == MDI_AT_SWITCH && first == DSP_FIRST_D2M,
    )?;
    c.ok(
        &format!(
            "the interrupts the DSP takes to the switch, each through a route its handlers serve (step watched, \
             vector): {:?}",
            seen.taken
        ),
        seen.taken == DSP_TAKEN,
    )?;
    c.ok(
        &format!(
            "the DSP idles after {} instructions ({} idle(s)), its pc 0x{:06X}, waiting for its next interrupt",
            core.instret(),
            a.agent.stats().idles,
            core.regs().pc
        ),
        core.instret() == DSP_TO_IDLE && a.agent.stats().idles == DSP_IDLES && a.agent.gate().holds(GateReasons::IDLE),
    )?;
    Ok(())
}

/// Past the kernel's first thread switch (`switch`), the node alone to `stop`: neither a stop of its own nor a reset of
/// the chip asked; no other switch on the way; and what was touched.
#[inline(never)]
fn after_switch<'a>(
    c: &mut Checks,
    cpu: &Arm<Ti915tLe, OnFabric<'a>>,
    bus: &OnFabric<'a>,
    seen: &Seen,
    at: &Entry,
    (switch, stop): (u64, u64),
) -> Result<(), Failed> {
    c.ok(
        &format!(
            "no stop {} instructions past the switch, at instruction {stop}, where the cellular software without its DSP \
             asked a reset of the chip (reason 0x18, DSP_STARTUP_FAILED): {:?}, {:?}",
            stop - switch,
            bus.fab.stop,
            bus.fab.devs().chip_reset
        ),
        stop == NODE_STEPS_TO_STOP && !bus.fab.halted(),
    )?;
    let st = &bus.fab.devs().sti;
    c.ok(
        &format!(
            "STI as recorded at the bound: STICR0 read {} times in the run, its halfwords {:x?} (no reset routine's poll)",
            st.n_sti_reads, st.store
        ),
        (st.n_sti_reads, st.store) == STI_AT_BOUND,
    )?;
    let k = cpu.counts();
    let t = touched(bus, at);
    say(&format!(
        "past the switch: {} software interrupts, {} IRQs, {} FIQs; the current-thread word's changes, the first {:x?}; \
         register accesses by row {:?}; CBUS transfers by device {:?}; rows no model answers {:?}; unknown accesses \
         {:?}; ROM calls {:?}",
        k.swi - at.swi,
        k.irq - at.irq,
        k.fiq - at.fiq,
        seen.current.get(3..).map(|c| &c[..c.len().min(8)]),
        t.rows,
        t.cbus,
        t.catch,
        t.unknown,
        t.rom
    ));
    let changes = seen.current.get(3..).unwrap_or_default();
    c.ok(
        &format!(
            "past the switch the kernel schedules on, {} changes of its current-thread word, each its reschedule \
             routine's store; no abort or undefined instruction; and what was touched as recorded: the exceptions, the \
             register accesses by row, the rows no model answers, the unknown accesses, no ROM call",
            changes.len()
        ),
        changes.len() == THREAD_CHANGES_TO_BOUND
            && changes.iter().all(|c| c.1 == SWITCH_STORE)
            && k.pabt + k.dabt + k.undef == 0
            && (k.swi - at.swi, k.irq - at.irq, k.fiq - at.fiq) == EXCEPTIONS_TO_STOP
            && t.rows == AFTER_SWITCH_ROWS
            && t.catch == AFTER_SWITCH_CATCH
            && t.unknown == AFTER_SWITCH_UNKNOWN
            && t.rom.iter().all(|&n| n == 0),
    )?;
    Ok(())
}

/// The boot's tables at the hand-off against the unit's live ones (run E0011, read at run time from the folder
/// [`KMEM_VAR`] names): its first-level entries, then its coarse tables' entries where the unit's directory holds a
/// coarse table at the same megabyte, each found through the unit's own map of its tables' alias. Skipped, and said so,
/// without the folder.
#[inline(never)]
fn live_tables<'a>(c: &mut Checks, cpu: &Arm<Ti915tLe, OnFabric<'a>>, bus: &OnFabric<'a>) -> Result<(), Failed> {
    let Some(unit) = Kmem::open().map_err(fail)? else {
        say(&format!(
            "{KMEM_VAR} is not set: the boot's tables against the unit's live tables are SKIPPED"
        ));
        return Ok(());
    };
    let ttb = cpu.mmu().ttb();
    let boot = |i: u32| bus.word(ttb + 4 * i);
    let live = |i: u32| unit.word(KMEM_DIRECTORY + 4 * i);
    let mut first = Classes::default();
    let mut runs: Vec<(u32, u32, &str)> = Vec::new();
    for i in 0..4096 {
        let (b, u) = (
            boot(i).ok_or_else(|| fail("the boot's directory"))?,
            live(i).ok_or_else(|| fail("the unit's directory"))?,
        );
        let before = first.counts();
        first.count(b, u, first_level_base);
        let class = match first.counts().iter().zip(before).position(|(a, b)| *a != b) {
            Some(0) => "equal",
            Some(1) => "added",
            Some(2) => "removed",
            Some(3) => "moved",
            _ => "attributes",
        };
        match runs.last_mut() {
            Some(r) if r.2 == class && r.1 + 1 == i => r.1 = i,
            _ => runs.push((i, i, class)),
        }
    }
    let differing: Vec<String> = runs
        .iter()
        .filter(|r| r.2 != "equal")
        .map(|r| format!("{:03X}-{:03X} {}", r.0, r.1, r.2))
        .collect();
    say(&format!(
        "first level, the boot's against the unit's (equal, added, removed, moved, other attributes): {:?}; the \
         megabytes that differ: {differing:?}",
        first.counts()
    ));
    // the unit's tables through its own map of their alias: its table for the alias's megabyte, found where the boot's
    // map of the alias puts that table's page
    let (alias, tables) = KMEM_TABLES;
    let unit_alias = live(alias >> 20).and_then(first_level_base);
    let page_of_alias: Vec<(u32, u32)> = (0..tables / 4)
        .filter_map(|k| pa_of(cpu, bus, alias + k * 0x1000).map(|pa| (alias + k * 0x1000, pa)))
        .collect();
    let at_unit = |pa: u32, map: &[(u32, u32)]| -> Option<u32> {
        map.iter()
            .find(|&&(_, page)| pa & !0xFFF == page)
            .map(|&(va, _)| va + (pa & 0xFFF))
    };
    let unit_map: Vec<(u32, u32)> = match unit_alias.and_then(|t| at_unit(t, &page_of_alias)) {
        Some(table) => (0..256)
            .filter_map(|k| {
                let e = unit.word(table + 4 * k)?;
                second_level_base(e)
                    .filter(|_| e & 3 == 0b10)
                    .map(|pa| (alias + k * 0x1000, pa))
            })
            .collect(),
        None => Vec::new(),
    };
    let mut second = Classes::default();
    let mut gone = 0u32;
    let mut by_megabyte: Vec<String> = Vec::new();
    for i in 0..4096u32 {
        let b = boot(i).unwrap_or_default();
        if b & 3 != 0b01 {
            continue;
        }
        let u = live(i).unwrap_or_default();
        let unit_table = (u & 3 == 0b01).then(|| at_unit(u & !0x3FF, &unit_map)).flatten();
        let before = second.counts();
        for k in 0..256 {
            let be = bus.word((b & !0x3FF) + 4 * k).unwrap_or_default();
            match unit_table.and_then(|t| unit.word(t + 4 * k)) {
                Some(ue) => second.count(be, ue, second_level_base),
                None => gone += 1,
            }
        }
        let after = second.counts();
        if after[0] - before[0] != 256 {
            let d: Vec<u32> = after.iter().zip(before).map(|(a, b)| a - b).collect();
            by_megabyte.push(format!("{i:03X} {d:?}"));
        }
    }
    say(&format!(
        "second level, the boot's coarse tables against the unit's at the same megabytes (equal, added, removed, \
         moved, other attributes): {:?}, by megabyte where they differ {by_megabyte:?}; entries whose megabyte the \
         unit maps otherwise, or whose table it holds past the pages read: {gone}; the unit's alias of its tables \
         mapped by {} pages",
        second.counts(),
        unit_map.len()
    ));
    c.ok(
        "the boot's first-level and coarse-table entries against the unit's live tables, as counted",
        (first.counts(), second.counts()) == LIVE_TABLES,
    )?;
    Ok(())
}

/// The run as a session runs it: `--flash` with the die, until the node stops.
fn session(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let die = die(fw)?;
    let k = kernel_entry(&die)?;
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    // no cell on the air, as the factory's runs
    o.net.cell.on = false;
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    // the ISA tap's frames printed
    o.instruments.dsp_log = true;
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("{:?}", e.lines)))?;
    let started = std::time::Instant::now();
    let stop = s.run(GuestDuration::Steps(SESSION_TICKS));
    let took = started.elapsed();
    say(&format!("the session: {} steps in {took:.1?}; {stop:?}", s.steps()));
    c.ok(
        &format!(
            "the run goes past the MMU's start, the power-on check, the ROM digests and the hand-off to the kernel's \
             entry (0x{:08X}), through the kernel's start and its first thread switch, and on through its budget of \
             {SESSION_TICKS} steps with no stop: the chip reset the cellular software asked without its DSP gone \
             ({stop:?})",
            k.entry
        ),
        matches!(stop, RunStop::Budget) && s.steps() == SESSION_TICKS,
    )?;
    steady(&s)?;
    // the trace window's messages as the session's events carry them, and the header's lines
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let said: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(d.line.text.as_str()),
            _ => None,
        })
        .collect();
    let landmarks = format!(
        "landmarks 2/2 resolved  isa_down=0x{:08X} isa_up=0x{:08X}",
        ISA_ENTRIES.0, ISA_ENTRIES.1
    );
    let armed = format!(
        "isa       armed at the entries the image's tables name: down 0x{:08X}, up 0x{:08X}",
        ISA_ENTRIES.0, ISA_ENTRIES.1
    );
    let frames = said.iter().filter(|l| l.starts_with("ISA  ")).count();
    c.ok(
        &format!(
            "the session resolves the ISA boundary from the image's tables and arms the node's tap: {landmarks:?}, \
             {armed:?}; {frames} frame lines in the budget, as recorded"
        ),
        said.contains(&landmarks.as_str()) && said.contains(&armed.as_str()) && frames == SESSION_ISA_LINES,
    )?;
    let lines: Vec<(u64, String)> = events
        .iter()
        .filter_map(|e| match e {
            Event::Osmo(o) => Some((o.step, o.line.text.clone())),
            _ => None,
        })
        .collect();
    let t = traced(&lines);
    let accessory: Vec<(u64, &str)> = t
        .iter()
        .filter(|m| m.port == ACCESSORY_PORT)
        .map(|m| (m.at, m.body.as_str()))
        .collect();
    say(&format!("the accessory server's messages (step, text): {accessory:?}"));
    let texts: Vec<&str> = accessory
        .iter()
        .filter_map(|(_, b)| b.strip_prefix("text \"")?.strip_suffix('"'))
        .collect();
    // its check's binary block: 0x1C, then the reading least significant byte first
    let reading = accessory
        .iter()
        .find_map(|(_, b)| b.strip_prefix("bin len=3 1C"))
        .and_then(|h| {
            Some(u16::from_le_bytes([
                u8::from_str_radix(h.get(..2)?, 16).ok()?,
                u8::from_str_radix(h.get(2..4)?, 16).ok()?,
            ]))
        });
    c.ok(
        &format!(
            "with nothing plugged in, the accessory server reads the ACI pin at {reading:#06x?} and finds no accessory: \
             its messages {texts:?}, no headset found and no hook read"
        ),
        texts == SESSION_ACCESSORY
            && reading == Some(ACI_READING)
            && !accessory
                .iter()
                .any(|(_, b)| b.contains("headset") || b.contains("Hook")),
    )?;
    let kernel: Vec<&Traced> = t.iter().filter(|m| m.port == 0xE0).collect();
    let want = SESSION_TRACE.to_vec();
    let first = kernel.first().map(|m| m.body.as_str());
    let nos = t.iter().find(|m| m.port != 0xE0).map(|m| m.body.as_str());
    c.ok(
        &format!(
            "the session's events carry the trace window's {} messages, by port {:x?} as the node's run printed them, \
             the kernel's first line {first:?}, the cellular software's first {nos:?}",
            t.len(),
            by_port(&t)
        ),
        by_port(&t) == want
            && kernel.len() == KERNEL_LINES
            && first == Some(format!("text \"{}\"", KERNEL_TEXT[0].1).as_str())
            && nos == Some(format!("text \"{}\"", NOS_TEXT[0].2).as_str())
            && !t.iter().any(|m| m.body.contains("SELFTEST_FAIL")),
    )?;
    // the self-tests' results and the MTC's state as the session's run leaves them, read through the core's tables
    let n = wd2_node(&s)?;
    let (cpu, fab) = (n.core(), n.fab());
    let byte = |va: u32| -> Option<u8> {
        let pa = cpu.mmu().peek_pa(va & !3, |at| fab.word(at))?;
        fab.word(pa).map(|w| (w >> (8 * (va & 3))) as u8)
    };
    let results: Option<Vec<u8>> = (0..SELFTEST_TABLE.1).map(|k| byte(SELFTEST_RESULTS + k)).collect();
    let state = byte(MTC_STATE);
    c.ok(
        &format!(
            "the session's start-up self-tests by the cellular software's own results, as the boot leg's \
             ({results:02x?}), the MTC's start-up state {state:02x?}"
        ),
        results.as_deref() == Some(&SELFTEST_RESULTS_AT_SWITCH[..]) && state == Some(MTC_STATE_AT_SWITCH),
    )?;
    screen(c, &s)
}

/// The FBUS cable, the board's test pads, as a session attaches its scripted PC: the phone's broadcast at its start
/// received; the PC's read of the start-up reason (PERM's record read, record `0xD4` sub-record 3) answered by the
/// cellular software's PERM server with the permanent memory's "not found", as EKIF answers the kernel; then the PC's
/// power-off (PN_MTC `0x05`) answered `68 00`, and the phone switches itself off: its power-off ends the run with the
/// power chip's reason, the phone without power.
fn fbus(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let die = die(fw)?;
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    // no cell on the air, as the factory's runs
    o.net.cell.on = false;
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.links.fbus_script = Some(FbusScript {
        sends: vec![
            FbusSend {
                at: FBUS_READ_AT,
                msg_type: PN_PERM,
                payload: PERM_READ_REASON.to_vec(),
            },
            FbusSend {
                at: FBUS_OFF_AT,
                msg_type: PN_MTC,
                payload: MTC_POWER_OFF.to_vec(),
            },
        ],
        until: None,
        walk: None,
    });
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("{:?}", e.lines)))?;
    s.keep_fbus_received(true);
    let stop = s.run(GuestDuration::Steps(FBUS_TICKS));
    let mut rx = Vec::new();
    s.drain_fbus_received(&mut rx);
    let got: Vec<(u64, u8, &[u8], bool)> = rx
        .iter()
        .map(|r| (r.at, r.ty, r.bytes.as_slice(), r.broadcast))
        .collect();
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let off: Vec<(u64, &str)> = events
        .iter()
        .filter_map(|e| match e {
            Event::Power(p) => Some((p.step, p.reason()?)),
            _ => None,
        })
        .collect();
    say(&format!(
        "the FBUS cable: {} steps, {stop:?}; the PC received (step, type, bytes, broadcast) {got:02x?}; the power \
         events (step, reason) {off:?}",
        s.steps()
    ));
    say(&wd2_node(&s)?.accif_lines().join("\n"));
    c.ok(
        &format!(
            "the phone's broadcast at its start reaches the PC on the FBUS cable: type 0x{:02X}, {:02X?}, at step {}",
            FBUS_START.0, FBUS_START.1, FBUS_START.2
        ),
        got.first() == Some(&(FBUS_START.2, FBUS_START.0, &FBUS_START.1[..], true)),
    )?;
    c.ok(
        &format!(
            "the PC's read of the start-up reason at step {FBUS_READ_AT} ({PERM_READ_REASON:02X?}) is answered by the PERM \
             server: {:02X?} at step {}, its status 0x{PMM_NOT_FOUND:02X}, the permanent memory's \"not found\"",
            FBUS_NOT_FOUND.0, FBUS_NOT_FOUND.1
        ),
        got.get(1) == Some(&(FBUS_NOT_FOUND.1, PN_PERM, &FBUS_NOT_FOUND.0[..], false)),
    )?;
    c.ok(
        &format!(
            "the PC's power-off at step {FBUS_OFF_AT} ({MTC_POWER_OFF:02X?}) is answered {:02X?} at step {}, the MTC \
             server broadcasts {:02X?} at step {}, and the phone switches itself off at step {}, the power chip's \
             reason {:?}: its power-off ends the run, the phone without power",
            FBUS_OFF.0, FBUS_OFF.1, FBUS_OFF_STATE.0, FBUS_OFF_STATE.1, FBUS_OFF.2, FBUS_OFF.3
        ),
        got.get(2) == Some(&(FBUS_OFF.1, PN_MTC, &FBUS_OFF.0[..], false))
            && got.get(3) == Some(&(FBUS_OFF_STATE.1, PN_MTC, &FBUS_OFF_STATE.0[..], true))
            && got.len() == 4
            && off == [(FBUS_OFF.2, FBUS_OFF.3)]
            && matches!(stop, RunStop::Ended(RunEnd::NothingWakes))
            && !s.assembled().machine.powered(),
    )?;
    Ok(())
}

/// The keyboard driver's object on 4.0421.4: `ekeyb.dll`'s, its class's vtable `0x5036929C` (its constructor
/// `0x50367134` stores it), its list of the keys it holds pressed at `+0x274`, 28 words each `position << 8 | scan
/// code`, the first 0 ending it (its search `0x503680A0`) \[C:fw\].
const KEYBOARD_VTABLE: u32 = 0x5036_929C;
/// The held keys' list's offset in the driver's object.
const KEYBOARD_HELD: u32 = 0x274;
/// The kernel's data where the driver's object lies: its heap, `0x80300000` + 1 MiB \[C:run: the object at
/// `0x8030776C` on the laid and first-booted dies\].
const KERNEL_HEAP: (u32, u32) = (0x8030_0000, 0x0010_0000);
/// When the session's keys are pressed: past the driver's set-up and the kernel's first switch, before S60's start-up
/// note is drawn (about 225 M steps).
const KEYS_AT: u64 = 150_000_000;
/// How long a key is held, then let go: the driver's scan ticks every 31.25 ms, so a scan has run several times
/// (10 M steps are about 0.38 s).
const KEY_HOLD: u64 = 10_000_000;
/// Each key pressed, with the entry the driver keeps for it: its position and its scan code by the driver's tables
/// (`0x50369220`, `0x50369230`, `0x5036927C`), one key on each wire of the set: the UIF's matrix (`5`, the left soft
/// key), the sixth column on GPIO 18 (Send), the five-way key's line (up) \[C:fw\].
const KEYS_HELD: [(&str, u32); 4] = [("5", 0x2D35), ("lsk", 0x15A4), ("send", 0x50C4), ("up", 0x0110)];

/// The keys the driver holds pressed, by its own list: its object found by its vtable in the kernel's heap.
fn driver_held(s: &Session) -> Result<Vec<u32>, Failed> {
    let n = wd2_node(s)?;
    let (cpu, fab) = (n.core(), n.fab());
    let peek = |va: u32| -> Option<u32> {
        let pa = cpu.mmu().peek_pa(va, |at| fab.word(at))?;
        fab.word(pa)
    };
    let at = (KERNEL_HEAP.0..KERNEL_HEAP.0 + KERNEL_HEAP.1)
        .step_by(4)
        .find(|&va| peek(va) == Some(KEYBOARD_VTABLE))
        .ok_or_else(|| fail("the keyboard driver's object is not in the kernel's heap"))?;
    Ok((0..28u32)
        .map_while(|k| peek(at + KEYBOARD_HELD + 4 * k).filter(|&w| w != 0))
        .collect())
}

/// The session's keys reach the keyboard driver as it scans them: at rest it holds no key (the five-way key's lines
/// high through their pull-ups, where an unanswered GPIO read them low and the driver held select); a key of each wire
/// (the UIF's matrix, the sixth column on GPIO 18, the five-way key's line) held is in its list as its position and
/// scan code, and gone once let go.
fn keys(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    use ngfxe_emu_proto::api::Command;
    use ngfxe_emu_proto::common::KeyId;
    let die = die(fw)?;
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    // no cell on the air, as the factory's runs
    o.net.cell.on = false;
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("{:?}", e.lines)))?;
    let _ = s.run(GuestDuration::Steps(KEYS_AT));
    let rest = driver_held(&s)?;
    say(&format!("the keyboard driver at rest, step {}: {rest:x?}", s.steps()));
    c.ok(
        &format!("at rest the keyboard driver holds no key ({rest:x?})"),
        rest.is_empty(),
    )?;
    let pad = s.keypad().ok_or_else(|| fail("the board has no key set"))?;
    for (name, entry) in KEYS_HELD {
        let id = pad
            .keys
            .iter()
            .position(|k| k.name == name)
            .and_then(|i| u16::try_from(i).ok())
            .ok_or_else(|| fail(format!("the board has no key {name}")))?;
        s.command(Command::Key {
            key: KeyId(id),
            down: true,
        });
        let _ = s.run(GuestDuration::Steps(KEY_HOLD));
        let held = driver_held(&s)?;
        s.command(Command::Key {
            key: KeyId(id),
            down: false,
        });
        let _ = s.run(GuestDuration::Steps(KEY_HOLD));
        let after = driver_held(&s)?;
        say(&format!("key {name}: held {held:x?}, let go {after:x?}"));
        c.ok(
            &format!(
                "key {name} held is the keyboard driver's entry {entry:#06x} (its position and scan code), gone once \
                 let go: {held:x?}, then {after:x?}"
            ),
            held == [entry] && after.is_empty(),
        )?;
    }
    Ok(())
}

/// The WD2 node a session holds.
fn wd2_node(s: &Session) -> Result<&Wd2Node, Failed> {
    match s.assembled().machine.nodes().first() {
        Some(ngfxe_assembly::any::AnyNode::Wd2(n)) => Ok(n.as_ref()),
        _ => Err(fail("the session's machine holds no WD2 node")),
    }
}

/// RGB565 cells, little-endian halfwords, as RGB888 by the panel's scaling (`ngfxe_part_display::Dcs16`'s).
fn rgb888_of(cells: &[u8]) -> Vec<u8> {
    cells
        .chunks_exact(2)
        .flat_map(|c| {
            let p = u32::from(u16::from_le_bytes([c[0], c[1]]));
            [
                (((p >> 11) & 0x1F) * 255 / 31) as u8,
                (((p >> 5) & 0x3F) * 255 / 63) as u8,
                ((p & 0x1F) * 255 / 31) as u8,
            ]
        })
        .collect()
}

/// The screen at the session's end: the panel's glass as the session's frame carries it equals S60's frame buffer in
/// the SDRAM, rendered alike, digest for digest (the start-up note); every command the panel took is its own or
/// declared; the display driver's transfers moved by the DMA, each completion raised, and every one served: the
/// channel stopped and its line low.
fn screen(c: &mut Checks, s: &Session) -> Result<(), Failed> {
    let frames = s.frames();
    let f = frames.first().ok_or_else(|| fail("the session gives no frame"))?;
    let n = wd2_node(s)?;
    let fab = n.fab();
    let (cols, rows) = SCREEN;
    let fb = fab
        .peek(SCREEN_BUFFER, u32::from(cols) * u32::from(rows) * 2)
        .ok_or_else(|| fail("S60's frame buffer lies off the SDRAM"))?;
    let (shown, drawn) = (sha256_hex(f.rgb).to_string(), sha256_hex(&rgb888_of(fb)).to_string());
    let white = f.rgb.chunks_exact(3).filter(|p| *p == [0xFF; 3]).count();
    say(&format!(
        "the screen: {}x{} from the session, its RGB888 sha256 {shown}; S60's frame buffer at {SCREEN_BUFFER:#010x} \
         rendered alike {drawn}; {white} white pixels",
        f.width, f.height
    ));
    c.ok(
        &format!(
            "the panel shows the start-up note S60 drew: the session's frame, {cols} by {rows}, equals S60's frame \
             buffer at {SCREEN_BUFFER:#010x} rendered alike, sha256 {SCREEN_SHA256}"
        ),
        (f.width, f.height) == SCREEN && shown == drawn && shown == SCREEN_SHA256,
    )?;
    let p = &fab.devs().panel;
    let l = &p.lcd;
    say(&n.panel_lines().join("\n"));
    c.ok(
        &format!(
            "every command the panel took is its own or declared: {} in all, {} declared (0x24, 0xD0), none unknown, \
             no operand past its count; {} pixels drawn, none dropped, the glass lit",
            l.n_cmds, l.n_declared_cmds, l.n_pixels
        ),
        (l.n_cmds, l.n_declared_cmds) == SCREEN_COMMANDS
            && (
                l.n_unknown_cmds,
                l.n_param_overrun,
                l.n_orphan_params,
                l.n_pixels_dropped,
            ) == (0, 0, 0, 0)
            && l.lit(),
    )?;
    let sdma = &fab.devs().sdma;
    let line = fab.devs().icv.input[0] & (1 << 7);
    c.ok(
        &format!(
            "the display driver's transfers by the DMA, channel 1 to the port's FIFO: {} moved, each completion \
             raised; every one served, the channel stopped (COMMAND {}, MODE {}) and its line (IRQ source 7) low",
            fab.sdma_moved[1],
            sdma.word(1, ngfxe_ip_wd2::sdma::reg::COMMAND),
            sdma.word(1, ngfxe_ip_wd2::sdma::reg::MODE)
        ),
        fab.sdma_moved == SCREEN_TRANSFERS
            && sdma.word(1, ngfxe_ip_wd2::sdma::reg::COMMAND) == 0
            && sdma.word(1, ngfxe_ip_wd2::sdma::reg::MODE) == 0
            && line == 0,
    )?;
    Ok(())
}

/// The on-chip ROM's entry table as the cellular software holds it, read from the die: its call literals, its rows'
/// offsets by die version, and the version the node's die id picks.
fn rom_table(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let die = die(fw)?;
    // the cellular software's view: virtual NOS_VIEW onward onto flash 0, the first die's bytes
    let at = |va: u32| (va - NOS_VIEW) as usize;
    let word = |va: u32| {
        die.get(at(va)..at(va) + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let half = |va: u32| die.get(at(va)..at(va) + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let literals: Vec<u32> = (NOS_CODE.0..NOS_CODE.1)
        .step_by(4)
        .filter(|&va| word(va) == Some(ROM_THUMB_BASE))
        .collect();
    c.ok(
        &format!(
            "the cellular software's code holds the ROM's Thumb base {ROM_THUMB_BASE:#x} as a literal {} times, at the \
             addresses recorded",
            literals.len()
        ),
        literals == ROM_CALL_LITERALS,
    )?;
    let mut entries: Vec<(u8, u8, u16)> = Vec::new();
    for row in 0..ROM_ROWS as u32 {
        for version in 0..3u32 {
            let off = half(ROM_TABLE + 6 * row + 2 * version).ok_or_else(|| fail("the ROM table off the die"))?;
            if off != 0 {
                entries.push(((6 * row) as u8, version as u8, off));
            }
        }
    }
    entries.sort_unstable();
    say(&format!(
        "the ROM's entry table at {ROM_TABLE:#x}: (row, version, offset) {entries:x?}"
    ));
    c.ok(
        &format!(
            "its entry table at {ROM_TABLE:#x}: {} entries over {ROM_ROWS} rows and three die versions, as recorded",
            entries.len()
        ),
        entries == ROM_ENTRIES,
    )?;
    let version = if DIE_ID > u32::from(ROM_VERSION_IDS[0]) {
        2
    } else if DIE_ID > u32::from(ROM_VERSION_IDS[1]) {
        1
    } else {
        0
    };
    let ours: Vec<(u8, u16)> = ROM_ENTRIES
        .iter()
        .filter(|e| e.1 == version)
        .map(|e| (e.0, e.2))
        .collect();
    c.ok(
        &format!("the node's die id {DIE_ID:#x} picks version {version}: its entries (row, offset) {ours:x?}"),
        version == ROM_VERSION && ours.len() == 9,
    )?;
    // the node's declared stand-ins: each at its row's offset in that version's column, the rest undeclared (a call
    // stops the run in words)
    let declared: Vec<(u8, u16)> = ngfxe_node_wd2::rom::ENTRIES.iter().map(|e| (e.row, e.off)).collect();
    c.ok(
        &format!(
            "the node's declared stand-ins (row, offset) {declared:x?}, each its row's entry in version {version}'s \
             column; the other {} entries undeclared",
            ours.len() - declared.len()
        ),
        declared == ROM_DECLARED && declared.iter().all(|d| ours.contains(d)),
    )?;
    Ok(())
}

/// The kernel's entry in `die` as the tools read the ROM: the header's primary file (`ngfxe-fmt-symbian`), its ROM
/// entry's address and that image header's entry point, each placed in flash by the boot memory map
/// (`ngfxe-fw-mcu`'s `wd2`), and the flash in the die by the board's banks.
fn kernel_entry(die: &[u8]) -> Result<ngfxe_node_wd2::node::KernelEntry, Failed> {
    let h = ngfxe_fmt_symbian::rom::RomHeader::parse(die).ok_or_else(|| fail("no EKA1 ROM header at flash 0"))?;
    let map = ngfxe_fw_mcu::wd2::rom_map(die, die.len() as u64).ok_or_else(|| fail("no boot memory map"))?;
    let banks = banks()?;
    let word = |va: u32| -> Option<u32> {
        let r = map.rom_flash(va, va.checked_add(3)?)?;
        let fa = u32::try_from(r.first()?.start).ok()?;
        let mut at = 0usize;
        for &(base, size) in &banks {
            if fa.wrapping_sub(base) < size {
                let o = at + (fa - base) as usize;
                return die.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            }
            at += size as usize;
        }
        None
    };
    let image = word(h.primary + 4).ok_or_else(|| fail("the primary file's ROM entry"))?;
    let entry = word(image + 0x10).ok_or_else(|| fail("the primary file's image header"))?;
    Ok(ngfxe_node_wd2::node::KernelEntry { image, entry })
}

fn main() {
    trial::run(vec![
        trial::root_trial(
            "wd2: the 7610's 4.0421.4 boot code from reset to its hand-off to the kernel, the kernel's start to its \
             first thread switch and on past the cellular software's wait for its DSP, on its node (the NOR dies, the \
             SDRAM probe, the PLL, the page directory, the walks at virtual addresses, the power chip's transfers, \
             Timer0's interrupt, both ROM digests, the tables against the unit's; the kernel's exec calls, interrupts \
             and FIQs, its scheduler's state and its tick, what it and the cellular software touched; the DSP's boot to \
             its idle, its start report)",
            Root::Firmwares,
            &[INSTALLER],
            boot,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "wd2: a session on the 7610's laid die runs through its boot and the kernel's first thread switch and on \
             through its budget with no stop, its panel showing S60's screen",
            Root::Firmwares,
            &[INSTALLER],
            session,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "wd2: a session's FBUS cable on the 7610's test pads reaches its cellular software: the phone's broadcast at \
             its start, the PERM server's answer to a read of the start-up reason (not found), and the phone's own \
             power-off at the PC's request, which ends the run",
            Root::Firmwares,
            &[INSTALLER],
            fbus,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "wd2: a session's keys on the 7610's laid die reach its keyboard driver as it scans them: none held at rest, \
             a key of each wire (the UIF's matrix, the sixth column on GPIO 18, the five-way key's line) held as its \
             position and scan code, and let go",
            Root::Firmwares,
            &[INSTALLER],
            keys,
        )
        .with_ignored_flag(true),
        trial::root_trial(
            "wd2: the on-chip ROM's entry table as the 7610's cellular software holds it (its call literals, its \
             offsets by die version, the version the node's die id picks, the node's declared stand-ins in it)",
            Root::Firmwares,
            &[INSTALLER],
            rom_table,
        )
        .with_ignored_flag(true),
    ]);
}
