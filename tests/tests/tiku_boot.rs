// SPDX-License-Identifier: MPL-2.0

//! The 6230's firmware on its node, to its scheduler: 05.50's MCU image decrypted from its package
//! (`NGFXE_FIRMWARES`), laid raw on the NOR, its two DSP cores held in reset. Needs `--features tiku`. Without
//! `NGFXE_FIRMWARES` the firmware legs are ignored (`[absent: ...]`), or fail under `NGFXE_REQUIRE_CORPUS`. The fast
//! tier runs the legs that need no firmware, the default tier the whole file.
//!
//! The run ends before step 140 M, where the firmware resets itself (`reset(0x18)`): its power-state task waits for
//! devices `0x7C` and `0x78`, read as the two DSPs \[D: on the UPP boards the first device is the DSP; both DSPs on
//! their own code would confirm it\], and neither reports while held.
//!
//! No firmware byte is kept, only addresses, counts, register values and trace digests.

use ngfxe_cpu_arm::{Ack, Arm, ArmBus, Data, FetchRegion, SourceBuf, StepResult, Ti925tLe};
use ngfxe_desc::ResolvedNode;
use ngfxe_digest::Hex;
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{AgentId, Diag, DiagEvent, Node, Origin, StepNode, Time};
use ngfxe_emu_instruments::probe::ProbeConfig;
use ngfxe_emu_session::open::tiku::{self, DieBoard, ImageFlag, Nor};
use ngfxe_emu_state::d4sn::SnapId;
use ngfxe_ip_wd2::timer::{COUNT, MODE};
use ngfxe_node_tiku::fabric::Fab;
use ngfxe_node_tiku::map::BLOCKS;
use ngfxe_node_tiku::{ENTRY_WORD_AT, TIME_BASE, TikuBuilder, TikuNode, TikuOptions};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{CPSR_AT_ENTRY, EARLY, ENTRY, MEMORIES, NOR, REGISTERS, Reference, V05_50, ZIP, decrypted};
use serde_json::{Value, json};

#[path = "tiku_boot/instruments.rs"]
mod instruments;
#[path = "tiku_boot/options.rs"]
mod options;

/// The instructions run in step with the reference.
const IN_STEP: u64 = 3_600;
/// The instruction after which the MMU is on, as on the test bus.
const MMU_ON_AT: u64 = 3_383;
/// The steps a whole run takes: past the idle task's first sleep, its deep path (about step 128.7 M), before the
/// firmware resets itself (step 148.9 M) \[C:run\].
const STEPS: u64 = 140_000_000;
/// The pcs the run watches (`--watch`); `WATCH_MAX` is the hits reported for each.
const WATCHED: [u32; 7] = [
    at::REASON,
    at::MEDIAN,
    at::DIE_ID,
    at::DSPS[0],
    at::DSPS[1],
    at::IDLE_LOOP,
    at::DEEP_PATH,
];
const WATCH_MAX: u32 = 32;

/// The firmware's addresses the run watches \[C:fw\].
mod at {
    /// The power-up reason's routine, its return: `r4` the reason.
    pub(super) const REASON: u32 = 0x2002;
    /// ... with the battery line's median in `r0`, as it tests it.
    pub(super) const MEDIAN: u32 = 0x1FA2;
    /// The read of `DMIFIDR`, done: `r0` the id.
    pub(super) const DIE_ID: u32 = 0x02BA;
    /// The DSP starts' first stores: the C-DSP's, the A-DSP's.
    pub(super) const DSPS: [u32; 2] = [0x905A, 0x90F4];
    /// The idle task's loop.
    pub(super) const IDLE_LOOP: u32 = 0x0015_2B04;
    /// The idle task's deep path, which it takes when nothing holds the phone from its deepest sleep: the copy
    /// driver's busy word clear and the keep-awake count at 0 (called from `0x152B10`).
    pub(super) const DEEP_PATH: u32 = 0x0028_1BD6;
}

/// The battery line's windows: the service's and the test's resistors, as the routine tests them \[C:fw\].
const BSI_WINDOWS: [(u32, u32); 2] = [(0x0D, 0x2D), (0x2E, 0x5D)];
/// The word the reason's routine returns on a normal start: its first bit alone.
const REASON_NORMAL: u32 = 1;
/// What the die answers at `DMIFIDR`.
const DIE_ID: u32 = 0x1052;

/// The NOR's identity as the firmware traces it, little-endian halfwords: the device, the manufacturer, the extended.
const NOR_ID_TRACE: [u8; 6] = [0x00, 0x22, 0xF8, 0x00, 0xEC, 0x1D];
/// Timer4's clock, in Hz \[C:fw: the image's timer table\], and a step's rate (the node's time base).
const TIMER_HZ: u64 = 20_583_333;
const STEP_HZ: u64 = TIME_BASE.step_hz();
/// The OS tick in steps (10 ms), and the slack a handler's start leaves.
const TICK: (u64, u64) = (260_000, 1_000);
/// The ticks checked in a row, and the interrupt they start at.
const TICKS: (usize, usize) = (3, 6);

/// The FNV-1a-64 of the firmware's end-of-hardware-initialisation trace.
const HW_DONE: u64 = 0x3E9B_A3F1_206D_5A20;
/// ... of its task's first trace.
const TASK_INIT: u64 = 0x361A_B5C2_DB5B_C9BF;

/// The map's rows that a run read past the image table's extent: name, the table's extent, the row's.
const LONGER: [(&str, u32, u32); 2] = [("FUNCIF", 0x28, 0x2A), ("STI", 0x18, 0x1A)];
/// The image's blocks the map holds at their extent.
const SAME: usize = 47;
/// The image's blocks the map leaves out, by base.
const NOT_MAPPED: [u32; 0] = [];

/// The run's node: 05.50 laid raw, on the first board, with `knobs`.
fn node(fw: &Corpus, knobs: &TikuOptions) -> Result<(TikuNode, u32), Failed> {
    let (plain, base) = decrypted(fw, &V05_50)?;
    if base != 0 {
        return Err(fail("05.50 does not lie at the flash's base"));
    }
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build("rh12-v0550")
        .ok_or_else(|| fail("05.50 is not registered"))?;
    let board = build.pins.ok_or_else(|| fail("05.50 has no pins"))?.board;
    let r = ResolvedNode::of(board, board.step_node.id).ok_or_else(|| fail("the board's node"))?;
    let die = DieBoard {
        id: board.id,
        nor: Nor { base: 0, size: NOR.1 },
    };
    let raw = tiku::raw("mcu.bin", &plain, ImageFlag::Firmware, &die).map_err(fail)?;
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NOR_SLOT,
        bytes: raw.die.into_boxed_slice(),
    });
    let n = TikuBuilder::build(
        &r,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        knobs,
        net_off(knobs)?,
        media,
        &Accel::default(),
    )
    .map_err(fail)?;
    Ok((n, raw.mcu_bytes))
}

/// No cell on the air (`--net off`): the network as `ngfxe run` builds it, the radio hearing the noise floor.
pub(crate) fn net_off(k: &TikuOptions) -> Result<Box<dyn ngfxe_bts::Network>, Failed> {
    let w = ngfxe_assembly::WorldOptions {
        cell: None,
        ..ngfxe_assembly::WorldOptions::default()
    };
    let net = ngfxe_assembly::world::tiku_network(&w, k, TIME_BASE.step_hz()).map_err(fail)?;
    Ok(net)
}

/// The node's fabric under a core the trial drives, logging accesses as the test bus does.
struct OnFabric<'a> {
    fab: &'a mut Fab,
    /// Every register access: `(write, size, address)`.
    log: Vec<(bool, u8, u32)>,
    /// The step's register reads, for the reference to answer the same.
    reads: Vec<(u32, u8, u32)>,
    /// The step's writes, memory and registers alike.
    writes: Vec<(u32, u8, u32)>,
    /// Table walks.
    walks: u32,
}

impl OnFabric<'_> {
    /// Whether `pa` is a register, not one of the memories the reference maps.
    fn register(pa: u32) -> bool {
        !MEMORIES.iter().any(|(b, s)| pa.wrapping_sub(*b) < *s)
    }

    fn read(&mut self, pa: u32, size: u8, d: Data) -> Data {
        if Self::register(pa) {
            self.log.push((false, size, pa));
            self.reads.push((pa, size, d.value));
        }
        d
    }

    fn write(&mut self, pa: u32, size: u8, value: u32) {
        self.writes.push((pa, size, value));
        if Self::register(pa) {
            self.log.push((true, size, pa));
        }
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
        self.walks += 1;
        self.fab.table_read(pa)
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

/// The halfword of the NOR at `pa`.
fn half(n: &[u8], pa: u32) -> u32 {
    let a = pa as usize;
    u32::from(u16::from_le_bytes([n[a], n[a + 1]]))
}

/// The early initialisation and the MMU on the node's fabric, one instruction at a time from `0x200`: the early
/// register accesses in order from `0x0C308004`; the MMU on at the test bus's instruction, its table walked, no abort.
/// With `NGFXE_ARM_REF`, the reference TI925T runs in step, every register read answered the same.
fn in_step(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (mut n, _) = node(fw, &TikuOptions::default())?;
    let nor = {
        let f = n.fab();
        f.stores.bytes(f.ids.nor).to_vec()
    };
    let (entry_word, stopped) = (n.fab().entry_word(), n.fab_mut().stop.take());
    c.eq("the header's entry word", (entry_word, ENTRY_WORD_AT), (ENTRY, 0x1E0))?;
    c.ok("nothing stopped at the build", stopped.is_none())?;
    let mut bus = OnFabric {
        fab: n.fab_mut(),
        log: Vec::new(),
        reads: Vec::new(),
        writes: Vec::new(),
        walks: 0,
    };
    let mut cpu: Arm<Ti925tLe, OnFabric<'_>> = Arm::new();
    cpu.reset(ENTRY);
    c.ok(
        "the core at the entry, as the boot stage leaves it",
        cpu.cpsr() == CPSR_AT_ENTRY && cpu.pc() == ENTRY,
    )?;
    let mut reference = Reference::start()?;
    match reference.as_mut() {
        Some(r) => {
            for (i, (base, size)) in MEMORIES.iter().enumerate() {
                r.ask(&json!({"op": "map", "base": base, "size": size}))?;
                if i == 0 {
                    for (k, chunk) in nor.chunks(1 << 20).enumerate() {
                        r.ask(&json!({"op": "write", "addr": base + (k as u32) * (1 << 20), "hex": Hex(chunk).to_string()}))?;
                    }
                }
            }
            for (base, size) in REGISTERS {
                r.ask(&json!({"op": "mmio", "base": base, "size": size}))?;
            }
            r.ask(&json!({"op": "regs", "r": cpu.regs().r.to_vec(), "cpsr": cpu.cpsr()}))?;
        }
        None => say("NGFXE_ARM_REF is not set: the lockstep against the reference is SKIPPED"),
    }
    let (mut mmu_on, mut k, mut steps, mut pairs) = (None, 0u64, 0u64, 0u64);
    while k < IN_STEP {
        bus.reads.clear();
        bus.writes.clear();
        let pc = cpu.pc();
        // the reference takes a Thumb BL's two halves as one instruction (the test bus's trial says why)
        let pair = cpu.is_thumb() && half(&nor, pc) & 0xF800 == 0xF000 && half(&nor, pc + 2) & 0xF800 == 0xF800;
        for _ in 0..if pair { 2 } else { 1 } {
            k += 1;
            let r = cpu.step(&mut bus);
            if r != StepResult::Ran {
                return Err(fail(format!(
                    "instruction {k} at {pc:#010x}: {r:?} ({:?})",
                    cpu.counts().last_abort
                )));
            }
            if mmu_on.is_none() && cpu.mmu().enabled() {
                mmu_on = Some(k);
            }
        }
        pairs += u64::from(pair);
        if let Some(rf) = reference.as_mut() {
            let reads: Vec<[u32; 3]> = bus.reads.iter().map(|&(a, s, v)| [a, u32::from(s), v]).collect();
            let got = rf.ask(&json!({"op": "step", "reads": reads}))?;
            compare(k, pc, &got, &cpu.regs().r, cpu.cpsr(), &bus.writes)?;
            steps += 1;
        }
    }
    if reference.is_some() {
        c.ok(
            &format!("{k} instructions in step with the reference ({steps} of its steps, {pairs} a BL pair)"),
            steps + pairs == k,
        )?;
    }
    let seq = &bus.log;
    c.eq(
        "the first access: CTSI's sleep state, through the C-DSP's window",
        seq[0],
        (true, 2, 0x0C30_8004),
    )?;
    c.ok(
        &format!("the early initialisation's {} register accesses in order", EARLY.len()),
        seq.len() >= EARLY.len() && seq[..EARLY.len()] == *EARLY,
    )?;
    c.eq("the MMU on at the test bus's instruction", mmu_on, Some(MMU_ON_AT))?;
    c.ok(&format!("the table walked ({} walks)", bus.walks), bus.walks > 0)?;
    let counts = cpu.counts();
    c.eq(
        "no abort, no undefined instruction, no SWI, no interrupt",
        counts.pabt + counts.dabt + counts.undef + counts.swi + counts.irq + counts.fiq,
        0,
    )?;
    Ok(())
}

/// The registers and the writes after step `k`, against the reference's answer `got`.
fn compare(k: u64, pc: u32, got: &Value, regs: &[u32; 16], cpsr: u32, writes: &[(u32, u8, u32)]) -> Result<(), Failed> {
    let theirs: Vec<u32> = got["r"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u32)
        .collect();
    let their_cpsr = got["cpsr"].as_u64().unwrap() as u32;
    if theirs != regs || their_cpsr != cpsr {
        return Err(fail(format!(
            "instruction {k} at {pc:#010x}: the core's r0-r15 {regs:08x?} CPSR {cpsr:#010x}, the reference's {theirs:08x?} \
             CPSR {their_cpsr:#010x}"
        )));
    }
    let wrote: Vec<(u32, u8, u32)> = got["writes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let w = w.as_array().unwrap();
            (
                w[0].as_u64().unwrap() as u32,
                w[1].as_u64().unwrap() as u8,
                w[2].as_u64().unwrap() as u32,
            )
        })
        .collect();
    if wrote != writes {
        return Err(fail(format!(
            "instruction {k} at {pc:#010x}: the core wrote {writes:x?}, the reference {wrote:x?}"
        )));
    }
    Ok(())
}

/// A trace line's port and its bytes: `port=0xEF ... bin len=N HEX`.
fn trace(text: &str) -> Option<(u8, Vec<u8>)> {
    let port = u8::from_str_radix(text.split("port=0x").nth(1)?.get(..2)?, 16).ok()?;
    let bin = text.split("bin len=").nth(1)?.split(' ').nth(1)?;
    let bytes: Option<Vec<u8>> = (0..bin.len() / 2)
        .map(|i| u8::from_str_radix(bin.get(2 * i..2 * i + 2)?, 16).ok())
        .collect();
    Some((port, bytes?))
}

/// What the run saw.
#[derive(Default)]
struct Seen {
    /// The reasons' words, and the battery line's medians.
    reasons: Vec<u32>,
    medians: Vec<u32>,
    /// `DMIFIDR`'s reads.
    die_ids: Vec<u32>,
    /// The DSP starts' steps.
    dsps: [Option<u64>; 2],
    /// The idle task's passes, its deep path's entries and the first one's step.
    idle_passes: u64,
    deep_entries: u64,
    deep_at: Option<u64>,
    /// The traces: the NOR's identity, the two by their digests.
    nor_id: Option<u64>,
    hw_done: Option<u64>,
    task_init: Option<u64>,
    /// The lines the node printed: a stop or a reset would end the run.
    lines: u64,
    /// Timer4's starts and stops: the step, `MODE`, the count. A start's count is set by its `COUNT` write, which may
    /// land a step after `MODE ← 1`.
    timer4: Vec<(u64, u32, u32)>,
    /// Timer4's `COUNT` writes by the last step, and whether the last start waits for its count.
    timer4_counts: u64,
    timer4_count_due: bool,
    /// Each interrupt's step.
    irqs: Vec<u64>,
}

impl Seen {
    /// A `--watch` line's hit: the pc, the step, `r0`-`r7`.
    fn watched(&mut self, text: &str) {
        let mut w = text.split_whitespace();
        let (Some("WATCH"), Some(pc), Some(_), Some(at)) = (w.next(), w.next(), w.next(), w.next()) else {
            return;
        };
        let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16).ok();
        let (Some(pc), Some(step)) = (hex(pc), at.strip_prefix('@').and_then(|t| t.parse::<u64>().ok())) else {
            return;
        };
        let mut r = [0u32; 8];
        for (k, t) in w.take(8).enumerate() {
            r[k] = t.split_once('=').and_then(|(_, v)| hex(v)).unwrap_or(0);
        }
        match pc {
            at::REASON => self.reasons.push(r[4]),
            at::MEDIAN => self.medians.push(r[0]),
            at::DIE_ID => self.die_ids.push(r[0]),
            at::DEEP_PATH => {
                self.deep_at.get_or_insert(step);
            }
            _ => {
                if let Some(k) = at::DSPS.iter().position(|a| *a == pc) {
                    self.dsps[k].get_or_insert(step);
                }
            }
        }
    }

    /// Records a step's Timer4 `MODE` write (the count taken where its `COUNT` lands) and interrupt.
    fn step(&mut self, n: &TikuNode, s: u64) {
        let c4 = &n.fab().d.counters[4];
        let counts = c4.n_wr[(COUNT >> 2) as usize];
        if c4.n_wr[(MODE >> 2) as usize] != self.timer4.len() as u64 {
            self.timer4.push((s, c4.mode, c4.at_epoch));
            self.timer4_count_due = c4.mode == 1 && counts == self.timer4_counts;
        } else if self.timer4_count_due && counts != self.timer4_counts {
            if let Some(last) = self.timer4.last_mut() {
                *last = (s, last.1, c4.at_epoch);
            }
            self.timer4_count_due = false;
        }
        self.timer4_counts = counts;
        if n.core().counts().irq != self.irqs.len() as u64 {
            self.irqs.push(s);
        }
    }

    /// The node's lines since the last look.
    fn lines(&mut self, n: &mut TikuNode, out: &mut Vec<DiagEvent>, s: u64) {
        n.take_diags(out);
        for d in out.drain(..) {
            self.lines += 1;
            let Diag::Line { text, .. } = &d.diag else {
                continue;
            };
            self.watched(text);
            let Some((_, bytes)) = trace(text) else {
                continue;
            };
            if bytes.windows(NOR_ID_TRACE.len()).any(|w| w == NOR_ID_TRACE) {
                self.nor_id.get_or_insert(s);
            }
            let words = bytes.get(1..).unwrap_or_default();
            let words = &words[..words.iter().position(|b| *b == 0).unwrap_or(words.len())];
            let digest = fnv1a64_of(words);
            if digest == HW_DONE {
                self.hw_done.get_or_insert(s);
            } else if digest == TASK_INIT {
                self.task_init.get_or_insert(s);
            }
        }
    }
}

impl ngfxe_emu_core::StepCrossing for OnFabric<'_> {}

/// The node's map against the image's block table: each block it maps sits at its base with the table's extent,
/// except the rows in `LONGER`; the blocks it leaves out have no driver a boot reaches.
fn the_map_is_the_image_s(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (plain, _) = decrypted(fw, &V05_50)?;
    let blocks = ngfxe_fw_mcu::tiku::chip::tables(&plain)
        .blocks
        .ok_or_else(|| fail("no block table"))?;
    let (mut same, mut longer, mut other, mut unmapped) = (0, Vec::new(), Vec::new(), Vec::new());
    for b in &blocks.blocks {
        match BLOCKS.iter().find(|r| r.base == b.base) {
            Some(r) if r.size == b.extent => same += 1,
            Some(r) if r.size > b.extent => longer.push((r.name, b.extent, r.size)),
            Some(r) => other.push((r.name, b.extent, r.size)),
            None => unmapped.push(b.base),
        }
    }
    say(&format!(
        "the image's {} blocks: {same} the same, longer {longer:x?}, other {other:x?}, not mapped {unmapped:x?}",
        blocks.blocks.len()
    ));
    c.ok("every block of the table the node maps is held", other.is_empty())?;
    c.eq("the rows a run read past the table's extent", longer, LONGER.to_vec())?;
    c.eq("the blocks the same", same, SAME)?;
    c.eq("the table's blocks the node leaves out", unmapped, NOT_MAPPED.to_vec())?;
    Ok(())
}

/// Every board of the family assembles on blank media, its sections under the node's id, and a snapshot of it loads
/// back and saves the same bytes.
fn no_firmware() -> Result<(), Failed> {
    let mut c = Checks::new("no firmware");
    let (product, _) = ngfxe_catalogue::CATALOGUE
        .build("rh12-v0550")
        .ok_or_else(|| fail("05.50 is not registered"))?;
    for b in product.boards {
        let (mut m, _) = ngfxe_assembly::blank_machine(b.id).map_err(fail)?;
        let names = m.registry().entries();
        c.ok(
            &format!("{}: the node's {} sections under its id", b.id, names.len()),
            names
                .iter()
                .filter(|e| e.name != "machine" && e.name != "runner")
                .all(|e| e.name.starts_with("tiku.")),
        )?;
        let id = SnapId::default();
        let file = m.snapshot(id).map_err(|e| fail(e.why))?;
        m.restore(&file, &id, "the blank snapshot").map_err(fail)?;
        c.ok(
            &format!("{}: a snapshot of {} bytes loads back the same", b.id, file.len()),
            m.snapshot(id).map_err(|e| fail(e.why))? == file,
        )?;
    }
    c.finish()
}

/// 05.50 to the scheduler, stepped as the machine steps it: the NOR identity (one of the firmware's seven) and
/// end-of-initialisation traces, Timer4 at 20.5833 MHz under the deadline queue, the CTSI's 10 ms OS tick, a task's
/// trace and the idle loop, a normal power-up reason, the die's id, both DSPs started, and the idle task's deep path:
/// once the Bluetooth chip sleeps after its start, nothing holds the phone from its deepest sleep \[C:run\]. The idle
/// gate's store at `CCR.CLEAR`, which the idle task's other path makes, is `tiku_idle`'s, on a machine whose DSPs run.
/// `--watch` finds the pcs wherever the firmware reaches them, so a longer boot moves only steps.
fn to_the_scheduler(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut knobs = TikuOptions::default();
    knobs.run.probes = ProbeConfig {
        watch: WATCHED.to_vec(),
        watch_max: WATCH_MAX,
        ..ProbeConfig::default()
    };
    let (mut n, _) = node(fw, &knobs)?;
    c.eq(
        "the core at the entry",
        (n.core().pc(), n.core().cpsr()),
        (ENTRY, CPSR_AT_ENTRY),
    )?;
    let tps = TIME_BASE.master_hz() / TIME_BASE.step_hz();
    let (mut seen, mut out) = (Seen::default(), Vec::new());
    for s in 0..STEPS {
        let end = (s + 1) * tps;
        let _ = n.run_agent(AgentId(0), Time(end));
        n.device_phase(Time(end));
        seen.step(&n, s);
        seen.lines(&mut n, &mut out, s);
        if let Some(stop) = n.take_stop() {
            return Err(fail(format!("step {s}: {stop}")));
        }
        if let Some(r) = n.sw_reset() {
            return Err(fail(format!(
                "step {s}: the firmware reset itself: {} at {:#x} (the idle task's deep path first at step {:?})",
                r.what, r.pc, seen.deep_at
            )));
        }
    }
    let k = n.core().counts();
    let probe = n.fab().obs.probe.get().ok_or_else(|| fail("the run's probe"))?;
    for (pc, hits) in probe.watches() {
        match pc {
            at::IDLE_LOOP => seen.idle_passes = hits,
            at::DEEP_PATH => seen.deep_entries = hits,
            _ => {}
        }
    }
    c.eq(
        "no abort, no undefined instruction, no SWI",
        k.pabt + k.dabt + k.undef + k.swi,
        0,
    )?;
    c.ok("the NOR's identity traced", seen.nor_id.is_some())?;
    c.ok(
        "the end of the hardware's initialisation traced",
        seen.hw_done.is_some(),
    )?;
    c.ok("a task's own trace", seen.task_init.is_some())?;
    c.ok(
        &format!("the idle task's loop ({} passes)", seen.idle_passes),
        seen.idle_passes > 0,
    )?;
    let &[(a, 1, armed), (b, 0, left)] = &seen.timer4[..] else {
        return Err(fail(format!("Timer4 armed and stopped once: {:x?}", seen.timer4)));
    };
    // the count falls modulo its width: a count that passed zero before the stop wrapped once
    let turn = 1u64 << ngfxe_ip_wd2::timer::WIDTH;
    let fell = (u64::from(armed) + turn - u64::from(left)) % turn;
    let hz = fell * STEP_HZ / (b - a);
    c.ok(
        &format!("Timer4 armed at step {a}, stopped at {b}, its count falling at {hz} Hz"),
        hz.abs_diff(TIMER_HZ) * 10_000 < TIMER_HZ,
    )?;
    let ticks = seen.irqs.get(TICKS.1..=TICKS.1 + TICKS.0).unwrap_or_default();
    c.ok(
        &format!("the operating system's tick: interrupts at {ticks:?}"),
        ticks.len() == TICKS.0 + 1 && ticks.windows(2).all(|w| (w[1] - w[0]).abs_diff(TICK.0) < TICK.1),
    )?;
    c.ok(
        &format!(
            "the power-up reason read {} times, the normal start's",
            seen.reasons.len()
        ),
        !seen.reasons.is_empty() && seen.reasons.iter().all(|r| *r == REASON_NORMAL),
    )?;
    c.ok(
        &format!(
            "the battery line's median {:#x?}: neither the service's resistor nor the test's",
            seen.medians.first()
        ),
        !seen.medians.is_empty()
            && seen
                .medians
                .iter()
                .all(|m| !BSI_WINDOWS.iter().any(|(a, b)| (*a..=*b).contains(m))),
    )?;
    c.eq(
        "the die's id read at DMIFIDR",
        seen.die_ids.first().copied(),
        Some(DIE_ID),
    )?;
    c.ok("both DSPs started", seen.dsps.iter().all(Option::is_some))?;
    let bt = n
        .fab()
        .d
        .bt
        .as_deref()
        .ok_or_else(|| fail("the board fits no Bluetooth chip"))?;
    c.ok(
        "the Bluetooth chip started, and asleep",
        bt.chip.started() && !bt.chip.awake(),
    )?;
    c.ok(
        &format!("the idle task's deep path, first at step {:?}", seen.deep_at),
        seen.deep_at.is_some(),
    )?;
    say(&format!(
        "05.50 on the node: {STEPS} steps, {} instructions, irq {} fiq {}; the NOR's identity at step {:?}, the \
         hardware's end at {:?}, a task's trace at {:?}; {} NAND commands; the idle task's deep path {} time(s) in {} \
         passes, the first at step {:?}",
        k.steps,
        k.irq,
        k.fiq,
        seen.nor_id,
        seen.hw_done,
        seen.task_init,
        n.fab().d.nand.n_commands,
        seen.deep_entries,
        seen.idle_passes,
        seen.deep_at,
    ));
    Ok(())
}

fn main() {
    // started again as `ngfxe` by the instruments' leg (ngfxe_tests::cli_runs)
    ngfxe_tests::cli_runs::serve();
    trial::run(vec![
        Trial::test("tiku: the 6230's boards, no firmware", no_firmware),
        Trial::test(
            "tiku: every option of `ngfxe run` taken or refused in words, no firmware",
            options::every_option,
        ),
        Trial::test(
            "tiku: --swi-log, --watch, --watch-pc and --fold-at on a hand-made die, no firmware",
            instruments::on_a_hand_made_die,
        ),
        trial::root_trial(
            "tiku: the 6230's 05.50 on the node's blocks, in step with the reference (the early initialisation, the MMU)",
            Root::Firmwares,
            &[ZIP],
            in_step,
        ),
        trial::root_trial(
            "tiku: the node's map against the 6230's 05.50's own block table",
            Root::Firmwares,
            &[ZIP],
            the_map_is_the_image_s,
        ),
        trial::root_trial(
            "tiku: the 6230's 05.50 on its node, to its scheduler with its DSPs held",
            Root::Firmwares,
            &[ZIP],
            to_the_scheduler,
        ),
        trial::root_trial(
            "tiku: the run's instruments on the 6230's 05.50 through `ngfxe run`, --watch 0x200 hit",
            Root::Firmwares,
            &[ZIP],
            instruments::on_05_50,
        ),
    ]);
}
