// SPDX-License-Identifier: MPL-2.0

//! Firmware trials on the machine `ngfxe run --firmware <image>` builds: two firmwares interleaved, the timer
//! calibration's leg B, and the boot checkpoints' ordered boots and fault legs, against numbers recorded on the
//! reference implementation. The checkpoints, in 04.08's order: the boot ROM's vectors, the reset stub's MCUPLL lock
//! poll, the first memory-control write (`MIfMemCtlR <- 0x2800`), the external SRAM probe, CBUS init, the semihosting
//! calls and the timer calibration's first read.
//!
//! Inputs come from the corpus (`NGFXE_CORPUS`), each checked against its `SHA256SUMS`; an absent input is ignored
//! with the reason in the trial's name, or fails under `NGFXE_REQUIRE_CORPUS`.
//!
//! Observed boots step one instruction at a time: the instruction is read before the step (`exec_pc`) and the step's
//! DR4T records are attributed to it (no pipeline-lead constant). The fault legs lie through the node's slot (`Wrap`).

#![allow(clippy::print_stderr, reason = "the trials' measured lines, printed for the record")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_emu_bus::{DevId, kind};
use ngfxe_emu_core::Access;
use ngfxe_emu_instruments::trace::{RECORD_BYTES, TraceRec, decode};
use ngfxe_emu_machine::RunStop;
use ngfxe_emu_session::open::dct4::{self, Signatures, Spec};
use ngfxe_fw_mcu::sig::{DCT4, Isa, Kind, SetDef, SigDef, SigSet, Status, VariantDef, hex};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::devs::id;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::{Inject, Insides as _};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;

const IMG_0408: &str = "2-firmware/decrypted/dec_0408.bin";
const IMG_0634: &str = "2-firmware/decrypted/dec_0634.bin";

/// A machine for an MCU image from the corpus, as `ngfxe run --firmware <image>` builds it.
struct Boot {
    a: Box<Assembled>,
    r: BasicRunner,
    /// The DR4T header was taken (the trace's first bytes).
    header_taken: bool,
}

impl Boot {
    /// A machine for `image`, boxed (the trials hold three: `clippy::large_stack_frames`). With `trace`, the DR4T
    /// trace from power-on (`--trace`).
    fn new(name: &str, image: &[u8], signatures: bool, trace: bool) -> Result<Box<Boot>, Failed> {
        Boot::with(name, image, signatures, trace, 0)
    }

    /// [`Boot::new`] with `--poll-k` (0: the default).
    fn with(name: &str, image: &[u8], signatures: bool, trace: bool, poll_k: u32) -> Result<Box<Boot>, Failed> {
        let mut options = UppOptions::default();
        if poll_k != 0 {
            options.run.poll_k = poll_k;
        }
        // opened as the session opens it, boxed where made
        let signatures = Signatures {
            file: None,
            builtin: signatures,
        };
        let a = dct4::machine(&Spec::firmware(name, image), None, signatures, |req| {
            req.knobs = options.into();
            req.trace = trace;
        })
        .map_err(fail)?;
        Ok(Box::new(Boot {
            a,
            r: BasicRunner::default(),
            header_taken: false,
        }))
    }

    /// The DR4T records made since the last call (the header, the first time, left out).
    fn records(&mut self) -> Vec<TraceRec> {
        let mut buf = Vec::new();
        self.node_mut().drain_trace(|b| buf.extend_from_slice(b));
        let body = if !self.header_taken && !buf.is_empty() {
            self.header_taken = true;
            &buf[RECORD_BYTES..]
        } else {
            &buf[..]
        };
        body.chunks_exact(RECORD_BYTES).filter_map(decode).collect()
    }

    fn node(&self) -> &UppNode {
        self.a.machine.nodes()[0].upp().expect("a UPP node")
    }

    fn node_mut(&mut self) -> &mut UppNode {
        self.a.machine.node_mut(0).upp_mut().expect("a UPP node")
    }

    fn steps(&self) -> u64 {
        self.a.machine.steps()
    }

    /// One step; the DR4T records it made.
    fn step(&mut self) -> Vec<TraceRec> {
        let (stop, recs) = self.try_step();
        assert_eq!(stop, RunStop::Reached, "one step");
        recs
    }

    /// One step, which may halt (the panic interception at an assert); the records it made.
    fn try_step(&mut self) -> (RunStop, Vec<TraceRec>) {
        let at = self.steps() + 1;
        let stop = self.a.machine.run(&mut self.r, at);
        (stop, self.records())
    }

    /// `{exec pc, r0-r15, CPSR}` folded as the boot guard folds it.
    fn fold(&self) -> u64 {
        let cpu = self.node().cpu();
        ngfxe_digest::fold::boot_guard(cpu.exec_pc(), &cpu.core().gprs, cpu.cpsr())
    }

    fn exec_pc(&self) -> u32 {
        self.node().cpu().exec_pc()
    }

    fn gpr(&self, i: usize) -> u32 {
        self.node().cpu().gpr(i)
    }

    /// A big-endian word of guest memory, side-effect free.
    fn peek32(&self, addr: u32) -> u32 {
        let mut b = [0u8; 4];
        if !self.node().fab().peek(addr, &mut b) {
            return 0xDEAD_BEEF;
        }
        u32::from_be_bytes(b)
    }

    /// Reads and writes counted by the space's view.
    fn space_accesses(&self) -> u64 {
        let c = self.node().fab().view().counters();
        c.n_reads + c.n_writes
    }
}

// --- two firmwares --------------------------------------------------------------------------------------------------

/// Machines in one process share no state: 04.08, 06.34 and 04.08 again, interleaved one instruction at a time for
/// 20,000 steps each. The two images fold differently, the two 04.08 machines identically.
fn two_firmwares(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    const STEPS: u64 = 20_000;
    let sums = c.sums().map_err(fail)?;
    let i8 = c.read_verified(IMG_0408, &sums).map_err(fail)?;
    let i6 = c.read_verified(IMG_0634, &sums).map_err(fail)?;
    let mut a = Boot::new("dec_0408.bin", &i8, false, false)?;
    let mut b = Boot::new("dec_0634.bin", &i6, false, false)?;
    let mut cc = Boot::new("dec_0408.bin", &i8, false, false)?;
    // both enter at the same VA on RH-20: equal folds at reset
    k.eq("04.08's entry", a.a.entry, 0x0109_0000)?;
    k.eq("06.34's entry", b.a.entry, 0x0109_0000)?;
    k.eq("the folds at reset", a.fold(), b.fold())?;
    for _ in 0..STEPS {
        let _ = a.step();
        let _ = b.step();
        let _ = cc.step();
    }
    let (fa, fb, fc) = (a.fold(), b.fold(), cc.fold());
    k.ok(
        "two different images fold differently after 20,000 interleaved steps",
        fa != fb,
    )?;
    k.eq("the same image in two machines folds identically", fa, fc)?;
    k.eq("04.08's steps", a.steps(), STEPS)?;
    k.eq("06.34's steps", b.steps(), STEPS)?;
    k.eq(
        "identical machines' space accesses",
        a.space_accesses(),
        cc.space_accesses(),
    )?;
    k.ok("06.34 touched its space", b.space_accesses() > 0)?;
    k.ok("04.08 touched its space", a.space_accesses() > 0)?;
    eprintln!(
        "two_firmwares: 04.08 fold 0x{fa:016X} ({} space accesses), 06.34 fold 0x{fb:016X} ({}), 04.08-again \
         identical",
        a.space_accesses(),
        b.space_accesses()
    );
    Ok(())
}

// --- the timer calibration, leg B ------------------------------------------------------------------------------------

/// The calibration's two loops as a landmark (`ngfxe.emu.signatures/2` as code: a mask and the SHA-256 of the masked
/// window, no firmware byte): the recorded 28-byte scan from `ldrh r0,[r5,#0x14]` through the `bhi`, the `bl delay`
/// halves wildcarded. Digest and tag derived from `dec_0408.bin` at `0x0134C1A6`, the scan's hit on the reference
/// implementation.
const CAL_LOOPS: SetDef<'static> = SetDef {
    flash_base: 0x0100_0000,
    sigs: &[SigDef {
        name: "calibration_loops",
        kind: Kind::Code,
        variants: &[VariantDef {
            isa: Isa::Thumb,
            mask: &hex::<28>("FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF F8 00 F8 00 FF FF FF FF FF FF"),
            sha256: hex::<32>("e2eadf7e7119c9a4c8681ec46c40d26c7cda86f4995de75f3dc1ca343488b299"),
            tag: 0x4113,
            addend: 0,
            lit_off: None,
            donor: "2-firmware/decrypted/dec_0408.bin",
            donor_va: 0x0134_C1A6,
        }],
    }],
};
/// Machine ticks per timer input edge: 26 MHz over 32,768 Hz, 793.
const TICKS_PER_EDGE: u64 = 26_000_000 / 32_768;
/// The prescaler the firmware's `wos_upp.c` writes, and CTSIMTPLR's power-on value \[C\]/\[D\].
const PLR: u32 = 0x9F;
/// Input edges loop 2 must consume: `0x9F - (0x9F >> 1)` = 80.
const EDGES_LOOP2: u64 = (PLR - (PLR >> 1)) as u64;
/// CTSI's prescale load register.
const CTSI_MTPLR: u32 = 0x0601_0114;

/// One trip to the calibration's store.
#[derive(Default, Debug)]
struct GtRun {
    reached: bool,
    stored: bool,
    step_entry: u64,
    step_store: u64,
    mtplr_at_entry: u16,
    period: u32,
    n_l1: u32,
    n_l2: u32,
    t_l2_first: u64,
    t_l2_last: u64,
    r3_at_entry: u32,
    r0_at_store: u32,
    r4_at_store: u32,
    r5_at_store: u32,
    k_before: u32,
    k_after: u32,
}

/// The routine's addresses (`loop1`, `loop2`: each loop's test).
#[derive(Clone, Copy)]
struct Cal {
    entry: u32,
    loop1: u32,
    loop2: u32,
    store: u32,
}

/// Runs from reset to the calibration's store, observing before each step. `inject_plr` writes `CTSI+0x0114 <- 0x9F`
/// as the guest enters the routine: `wos_upp.c`'s write at flash `0x013512FE` done early (a lie about order, never
/// about value).
fn boot_to_store(b: &mut Boot, cal: Cal, k_addr: u32, budget: u64, inject_plr: bool) -> GtRun {
    let mut o = GtRun {
        k_before: b.peek32(k_addr),
        ..GtRun::default()
    };
    for _ in 0..budget {
        let pc = b.exec_pc();
        if pc == cal.entry && !o.reached {
            o.reached = true;
            o.step_entry = b.steps();
            let f = b.node().fab();
            o.mtplr_at_entry = f.devs().ctsi().mtplr;
            o.period = f.devs().ctsi().input_period;
            o.r3_at_entry = b.gpr(3);
            if inject_plr {
                b.node_mut()
                    .fab_mut()
                    .write(By::Runner(0x0135_12FE), 2, CTSI_MTPLR, PLR);
                o.mtplr_at_entry = b.node().fab().devs().ctsi().mtplr;
            }
        }
        let now = b.node().fab().ctx().now;
        if o.reached && pc == cal.loop1 {
            o.n_l1 += 1;
        }
        if o.reached && pc == cal.loop2 {
            if o.n_l2 == 0 {
                o.t_l2_first = now;
            }
            o.t_l2_last = now;
            o.n_l2 += 1;
        }
        if o.reached && pc == cal.store {
            // before the step: r0 the quotient, r4 loop 2's count, r5 S
            o.r0_at_store = b.gpr(0);
            o.r4_at_store = b.gpr(4);
            o.r5_at_store = b.gpr(5);
        }
        let _ = b.step();
        if o.reached && pc == cal.store {
            o.stored = true;
            o.step_store = b.steps();
            break;
        }
    }
    o.k_after = b.peek32(k_addr);
    o
}

/// Leg B: the firmware's delay-loop calibration as it boots (B1) and with the prescaler programmed early (B2). A scan
/// finds the routine, the `delay_k` landmark K's word.
fn timer_leg_b(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    const BUDGET: u64 = 4_000_000;
    let sums = c.sums().map_err(fail)?;
    let img = c.read_verified(IMG_0408, &sums).map_err(fail)?;
    // found by the scan, never written down; the address below cross-checks it
    let loops = SigSet::from_def(&CAL_LOOPS).map_err(fail)?;
    let found = loops.resolve_all(&img);
    k.eq(
        "the calibration's two loops appear exactly once in the image",
        found[0].status,
        Status::Resolved,
    )?;
    let m = found[0].value;
    let cal = Cal {
        entry: m - 0x12,
        loop1: m + 0x04,
        loop2: m + 0x16,
        store: m + 0x48,
    };
    k.eq(
        "the scan lands on the calibration routine's address in 04.08",
        cal.entry,
        0x0134_C194,
    )?;
    // K's word
    let set = SigSet::from_def(&DCT4).map_err(fail)?;
    let res = set.resolve_all(&img);
    let k_addr = set.value(&res, "delay_k").unwrap_or(0);
    k.eq(
        "delay_k resolves to the address of K in 04.08 (its delay word)",
        k_addr,
        0x0003_5078,
    )?;
    // B1: as it boots, no override
    let mut b1 = Boot::new("dec_0408.bin", &img, true, false)?;
    let boot = boot_to_store(&mut b1, cal, k_addr, BUDGET, false);
    eprintln!("timer calibration leg B1 (as it boots): {boot:?}");
    k.ok("leg B reaches the store (B1)", boot.reached && boot.stored)?;
    k.eq(
        "CTSIMTPLR at entry: its power-on value",
        u32::from(boot.mtplr_at_entry),
        PLR,
    )?;
    k.eq("the timer's input period", u64::from(boot.period), TICKS_PER_EDGE)?;
    k.ok("loop 1 iterates on the boot path", boot.n_l1 > 1)?;
    k.ok("loop 2 iterates on the boot path", boot.n_l2 > 1)?;
    k.ok(
        "the boot path stores a real K, not 1 / 0 / the pre-seeded 0x20",
        ![0, 1, 0x20].contains(&boot.k_after),
    )?;
    // B2: the prescaler programmed at entry
    let mut b2 = Boot::new("dec_0408.bin", &img, true, false)?;
    let prog = boot_to_store(&mut b2, cal, k_addr, BUDGET, true);
    eprintln!("timer calibration leg B2 (CTSIMTPLR = 0x9F at entry, declared): {prog:?}");
    k.ok("leg B2 reaches the store", prog.stored)?;
    k.eq("CTSIMTPLR at entry", u32::from(prog.mtplr_at_entry), PLR)?;
    k.ok("loop 1 leaves after more than one iteration", prog.n_l1 > 2)?;
    k.ok("loop 2 leaves after more than one iteration", prog.n_l2 > 2)?;
    k.eq("r4 at the store is loop 2's count", prog.r4_at_store, prog.n_l2 - 1)?;
    k.ok(
        "S is a live reading, not the spilled r3",
        prog.r5_at_store != prog.r3_at_entry,
    )?;
    k.ok("1 <= S <= 0x9F", (1..=PLR).contains(&prog.r5_at_store))?;
    // loop 2's duration is the declared rate's prediction: 80 edges, whatever delay() costs
    let span = prog.t_l2_last - prog.t_l2_first;
    let predicted = EDGES_LOOP2 * TICKS_PER_EDGE;
    let per_iter = span / u64::from(prog.n_l2.max(1));
    let slack = per_iter + TICKS_PER_EDGE;
    eprintln!(
        "  loop 2: {span} ticks measured vs {EDGES_LOOP2} edges * {TICKS_PER_EDGE} = {predicted} predicted (slack \
         {slack}); {per_iter} ticks per iteration"
    );
    k.ok(
        "loop 2's duration matches 80 input edges",
        span.abs_diff(predicted) <= slack,
    )?;
    k.ok(
        "K's word held 0 or the pre-seed before",
        prog.k_before == 0 || prog.k_before == 0x20,
    )?;
    k.ok("K is not 0, 1 or 0x20", ![0, 1, 0x20].contains(&prog.k_after))?;
    k.eq("K is the routine's r0", prog.k_after, prog.r0_at_store)?;
    k.eq(
        "K against the routine's own arithmetic",
        prog.k_after,
        ((prog.r4_at_store << 5) + prog.r5_at_store) / prog.r5_at_store,
    )?;
    let n2 = prog.r4_at_store;
    let (k_lo, k_hi) = ((n2 * 32 + 1) / PLR, n2 * 32 + 1);
    k.ok(
        "K inside the band its own loop counters imply",
        (k_lo..=k_hi).contains(&prog.k_after),
    )?;
    k.ok("the band excludes 0, 1 and the pre-seed", k_lo > 0x20)?;
    k.eq(
        "the override is a no-op: the boot path is already live",
        prog.k_after,
        boot.k_after,
    )?;
    Ok(())
}

// --- the boot checkpoints: the ordered boots -------------------------------------------------------------------------

const VECTORS: usize = 0;
const PLL_LOCK: usize = 1;
const MEM_CTL: usize = 2;
const SRAM_PROBE: usize = 3;
const SEMIHOSTING: usize = 4;
const CBUS_INIT: usize = 5;
const TIMER_CAL: usize = 6;
const CHECKPOINT_NAMES: [&str; 7] = [
    "the vectors",
    "the PLL lock",
    "the memory-control write",
    "the SRAM probe",
    "semihosting",
    "CBUS init",
    "the timer calibration",
];

/// A checkpoint's first hit.
#[derive(Clone, Copy, Debug, Default)]
struct Hit {
    step: u64,
    ipc: u32,
    addr: u32,
    val: u32,
}

/// What an ordered boot observed.
#[derive(Default, Debug)]
struct Checkpoints {
    hit: [Option<Hit>; 7],
    order: Vec<usize>,
    entry: u32,
    vec: [u32; 8],
    vec_end: [u32; 8],
    mcupll_reads: u64,
    mcupll_first_val: u32,
    mcupll_ac_pc: u32,
    mcupll_reads_to_lock: u64,
    mcupll_locked: bool,
    brain0_writes: u64,
    probe: Vec<(u32, u32, u32)>,
    ebusc08: Vec<(u32, u32, u64)>,
    swi_total: u64,
    swi_ab: u64,
    timer_reads: u64,
    timer_pc: BTreeMap<u32, u64>,
    k_first: u32,
    k_value: u32,
    k_preseed_seen: bool,
    k_latched: bool,
    n_assert: u64,
    landmarks_ok: bool,
    /// The poll detector's D1 spins.
    poll_d1: u64,
    /// The MCUPLL poll's site: its level and distinct values.
    mcupll_site: Option<(u8, u32)>,
}

impl Checkpoints {
    fn seen(&mut self, g: usize, step: u64, ipc: u32, addr: u32, val: u32) {
        if self.hit[g].is_none() {
            self.hit[g] = Some(Hit { step, ipc, addr, val });
            self.order.push(g);
        }
    }

    fn hit(&self, g: usize) -> Hit {
        self.hit[g].unwrap_or_default()
    }

    /// The EBUSC+0x08 store at `ipc` (keyed on the store's pc, never on the value).
    fn ebusc08_at(&self, ipc: u32) -> Option<u32> {
        self.ebusc08.iter().find(|e| e.0 == ipc).map(|e| e.1)
    }
}

const SRAM_BASE: u32 = 0x0300_0000;

/// [`boot_with`] with no lies or overrides.
fn ordered_boot(name: &str, img: &[u8], steps: u64, k_addr: u32) -> Result<Checkpoints, Failed> {
    boot_with(name, img, steps, k_addr, &Cfg::default()).map(|(g, _)| g)
}

/// A checked boot's lies and overrides.
#[derive(Clone, Copy, Debug, Default)]
struct Cfg {
    faults: Faults,
    /// The CTSI timer's input, hertz (0: the board's 32,768).
    ctsi_timer_hz: u32,
    /// CTSIMTPLR written before the first step (0: not).
    seed_mtplr: u32,
    /// `--poll-k` (0: the default); the recorded PLL leg ran its detector at K = 50.
    poll_k: u32,
    /// Stop once K is latched.
    stop_at_k: bool,
}

/// The lies, each about one register.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// MCUPLL+0x00 reads with bit 0 (lock) forced 0.
    pll_never_locks: bool,
    /// BRAIN+0x00 swallows its writes and reads 0.
    mem_ctl_rejected: bool,
    /// No external SRAM: reads float to 0, writes land nowhere.
    no_sram: bool,
    /// UIF+0x22 reads with bit 10 (CBUS ready) forced 0.
    cbus_never_ready: bool,
    /// CTSI+0x112 and +0x114 read 0.
    timer_zero: bool,
}

/// What the wrapper counts.
#[derive(Debug, Default)]
struct Seen {
    brain0_writes: u64,
    brain0_reads: u64,
    /// Writes the wrapper forwarded to BRAIN.
    brain0_passed: u64,
    /// Reads of UIF+0x22.
    cbus_busy_reads: u64,
}

/// The lies, in the node's slot (`ngfxe_node_upp::inspect::Inject`): it sees each read after the model answers and each
/// write before it lands. An absent SRAM is its region re-pointed at the slot alone (`id::INJECT`), where nothing
/// answers and nothing latches.
struct Wrap {
    f: Faults,
    seen: Arc<Mutex<Seen>>,
}

impl Inject for Wrap {
    fn read(&mut self, dev: DevId, a: &Access, v: u32) -> u32 {
        let mut s = self.seen.lock().expect("the counts");
        if dev == id::PLL[1] && a.off == 0x00 && self.f.pll_never_locks {
            return v & !1;
        }
        if dev == id::BRAIN && a.off == 0x00 {
            s.brain0_reads += 1; // recorded: zero, in both builds
            return if self.f.mem_ctl_rejected { 0 } else { v };
        }
        if dev == id::UIF && a.off == 0x22 {
            s.cbus_busy_reads += 1;
            return if self.f.cbus_never_ready { v & !0x400 } else { v };
        }
        if dev == id::CTSI && (a.off == 0x112 || a.off == 0x114) && self.f.timer_zero {
            return 0;
        }
        if dev == id::INJECT {
            return 0; // reads float to 0
        }
        v
    }

    fn write(&mut self, dev: DevId, a: &Access, _: u32) -> bool {
        let mut s = self.seen.lock().expect("the counts");
        if dev == id::BRAIN && a.off == 0x00 {
            s.brain0_writes += 1;
            if self.f.mem_ctl_rejected {
                return false; // the block refuses the write
            }
            s.brain0_passed += 1; // witness: this one reached the block
        }
        dev != id::INJECT
    }
}

/// How a checked boot ended.
#[derive(Debug, Default)]
struct End {
    /// The step it stopped at.
    steps: u64,
    /// The panic interception halted it at an assert.
    halted_assert: bool,
    /// The assert's file and expression.
    assert: (String, String),
    /// Why the run stopped before its steps, and the runner's last line then.
    stop: String,
}

/// An ordered boot with `cfg`'s lies and overrides. The wrapper always sits in the node's slot (the baseline counts
/// what it forwards). Checkpoints are observed one instruction at a time until K is latched (every checkpoint comes
/// before it), then the rest of `steps` runs in batches for the SWI totals (unless `stop_at_k`), stopping where the
/// interception halts.
fn boot_with(name: &str, img: &[u8], steps: u64, k_addr: u32, cfg: &Cfg) -> Result<(Checkpoints, (Seen, End)), Failed> {
    let mut b = Boot::with(name, img, true, true, cfg.poll_k)?;
    let seen = Arc::new(Mutex::new(Seen::default()));
    {
        let f = b.node_mut().fab_mut();
        f.devs_mut().set_inject(Some(Box::new(Wrap {
            f: cfg.faults,
            seen: Arc::clone(&seen),
        })));
        if cfg.faults.no_sram {
            let i = f.view().region_named("sram").ok_or_else(|| fail("no SRAM region"))?;
            let r = f.view_mut().region_mut(i).ok_or_else(|| fail("no SRAM region"))?;
            r.kind = kind::MMIO;
            r.dev = Some(id::INJECT);
            r.backing = None;
        }
        if cfg.ctsi_timer_hz != 0 {
            let hz = f.devs().ctsi().edge_ratio().0;
            f.devs_mut()
                .ctsi_mut()
                .set_clock(hz, cfg.ctsi_timer_hz)
                .map_err(|_| fail("the timer's input"))?;
            let ratio = f.devs().ctsi().edge_ratio();
            if let Some(h) = f.devs_mut().dsp_mut().hle_mut() {
                h.attach_sleep(Some(ratio));
            }
        }
        if cfg.seed_mtplr != 0 {
            f.write(By::Runner(0), 2, CTSI_MTPLR, cfg.seed_mtplr);
        }
    }
    let mut g = Checkpoints {
        entry: b.a.entry,
        // the interception bound to an assert_fail the signatures resolved
        landmarks_ok: b.node().fab().panic().assert_va != 0,
        ..Checkpoints::default()
    };
    for i in 0..8 {
        g.vec[i] = b.peek32(i as u32 * 4);
    }
    g.seen(VECTORS, 0, 0, 0, g.vec[0]);
    let mut swi = b.node().cpu().binding().n_swi;
    let mut end = End::default();
    while b.steps() < steps && !(g.k_latched && g.hit[TIMER_CAL].is_some()) {
        let ipc = b.exec_pc();
        let thumb = b.node().cpu().is_thumb();
        let (stop, recs) = b.try_step();
        if stop != RunStop::Reached {
            end.halted_assert = b.node().fab().panic().n_assert != 0;
            break;
        }
        let step = b.steps();
        for r in recs {
            match (r.addr, r.is_write) {
                (0x0600_9000, false) => {
                    g.mcupll_reads += 1;
                    if g.mcupll_reads == 1 {
                        g.mcupll_first_val = r.value;
                        g.mcupll_ac_pc = r.pc;
                    }
                    if !g.mcupll_locked {
                        g.mcupll_reads_to_lock = g.mcupll_reads;
                        g.mcupll_locked = r.value & 1 != 0;
                    }
                    g.seen(PLL_LOCK, step, ipc, r.addr, r.value);
                }
                (0x0610_0000, true) => {
                    g.brain0_writes += 1;
                    if r.value & 0xFFFF == 0x2800 {
                        g.seen(MEM_CTL, step, ipc, r.addr, r.value);
                    }
                }
                (0x0600_C008, true) => g.ebusc08.push((ipc, r.value, step)),
                (0x0601_0430, true) => g.seen(CBUS_INIT, step, ipc, r.addr, r.value),
                (0x0601_0112 | 0x0601_0114, false) => {
                    g.timer_reads += 1;
                    *g.timer_pc.entry(ipc).or_default() += 1;
                    g.seen(TIMER_CAL, step, ipc, r.addr, r.value);
                }
                // the SRAM probe: the first two halfword stores to +0 or +2; every write is traced
                (SRAM_BASE | SRAM_PROBE2, true) if r.size == 2 && g.probe.len() < 2 => {
                    if g.probe.is_empty() {
                        g.seen(SRAM_PROBE, step, ipc, r.addr, r.value);
                    }
                    g.probe.push((ipc, r.addr, r.value));
                }
                _ => {}
            }
        }
        // a SWI: decoded at the address captured before the step
        let n_swi = b.node().cpu().binding().n_swi;
        if n_swi != swi {
            swi = n_swi;
            g.swi_total += 1;
            let w = b.peek32(ipc & !3);
            let imm = if thumb {
                (if ipc & 2 == 0 { w >> 16 } else { w }) & 0xFF
            } else {
                w & 0x00FF_FFFF
            };
            if imm == 0xAB {
                g.swi_ab += 1;
                g.seen(SEMIHOSTING, step, ipc, ipc, imm);
            }
        }
        // the first K the calibration stores, after the pre-seed
        if !g.k_latched && g.hit[TIMER_CAL].is_some() {
            let kv = b.peek32(k_addr);
            if kv == 0x20 {
                g.k_preseed_seen = true;
            } else if g.k_preseed_seen {
                g.k_first = kv;
                g.k_latched = true;
            }
        }
    }
    if !end.halted_assert && !cfg.stop_at_k && b.steps() < steps {
        let stop = b.a.machine.run(&mut b.r, steps);
        let _ = b.records();
        end.halted_assert = stop != RunStop::Reached && b.node().fab().panic().n_assert != 0;
        if stop != RunStop::Reached {
            let p = b.node().fab().panic();
            end.stop = format!(
                "{stop:?} at step {}: {} assert(s), {} reset(s), the last reason 0x{:02X}",
                b.steps(),
                p.n_assert,
                p.n_reset,
                p.last.reason
            );
        }
    }
    end.steps = b.steps();
    if end.halted_assert {
        let last = &b.node().fab().panic().last;
        end.assert = (cstr(&last.file), cstr(&last.expr));
    }
    let cpu = b.node().cpu().binding();
    let ab = cpu
        .swi_imm
        .iter()
        .zip(&cpu.swi_imm_n)
        .find(|(imm, _)| **imm == 0xAB)
        .map_or(0, |(_, n)| *n);
    g.swi_total = cpu.n_swi;
    g.swi_ab = ab;
    g.k_value = b.peek32(k_addr);
    g.n_assert = b.node().fab().panic().n_assert;
    for i in 0..8 {
        g.vec_end[i] = b.peek32(i as u32 * 4);
    }
    g.poll_d1 = b.node().fab().observer().poll.n_d1;
    g.mcupll_site = b
        .node()
        .fab()
        .observer()
        .poll
        .site(g.mcupll_ac_pc, 0x0600_9000)
        .map(|s| (s.level, s.distinct_values));
    let order: Vec<&str> = g.order.iter().map(|&i| CHECKPOINT_NAMES[i]).collect();
    b.node_mut().fab_mut().devs_mut().set_inject(None);
    let seen = Arc::try_unwrap(seen)
        .map_err(|_| fail("the wrapper outlived its machine"))?
        .into_inner()
        .map_err(|_| fail("the counts"))?;
    eprintln!(
        "checkpoints {name}: order {} ; hits {:?}; swi {} (0xAB x{}); K first {:#x} last {:#x}; timer pcs {:x?}; wrapper \
         {seen:?}; end {end:?}",
        order.join(" -> "),
        g.hit,
        g.swi_total,
        g.swi_ab,
        g.k_first,
        g.k_value,
        g.timer_pc
    );
    Ok((g, (seen, end)))
}

/// The second probe store's address.
const SRAM_PROBE2: u32 = SRAM_BASE + 2;

/// A C string out of a fixed buffer.
fn cstr(b: &[u8]) -> String {
    let n = b.iter().position(|&x| x == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..n]).into_owned()
}

/// Leg 1: 04.08's ordered boot, each checkpoint with its witness (CBUS init before semihosting); 171 semihosting calls
/// (165 Thumb `SWI 0xAB`), a live calibration, no assert.
fn checkpoints_0408(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let sums = c.sums().map_err(fail)?;
    let img = c.read_verified(IMG_0408, &sums).map_err(fail)?;
    let b = ordered_boot("dec_0408.bin", &img, 3_000_000, 0x0003_5078)?;
    k.ok("assert_fail resolved from byte signatures", b.landmarks_ok)?;
    k.eq(
        "the order",
        b.order.clone(),
        vec![
            VECTORS,
            PLL_LOCK,
            MEM_CTL,
            SRAM_PROBE,
            CBUS_INIT,
            SEMIHOSTING,
            TIMER_CAL,
        ],
    )?;
    k.eq("vectors: never written", b.vec, b.vec_end)?;
    k.eq("vectors: LDR PC,[PC,#0x18] placed", b.vec[2], 0xE59F_F018)?;
    let pll = b.hit(PLL_LOCK);
    k.eq("PLL lock: the poll at entry+0x52", pll.ipc, b.entry + 0x52)?;
    k.eq("PLL lock: MCUPLL+0x00", pll.addr, 0x0600_9000)?;
    k.eq("PLL lock: not locked on the first read", b.mcupll_first_val & 1, 0)?;
    k.ok("PLL lock: locks", b.mcupll_locked)?;
    k.ok("PLL lock: polled more than once", b.mcupll_reads_to_lock > 1)?;
    k.eq(
        "the lead, measured: the bus saw ac.pc four ahead of the Thumb instruction",
        b.mcupll_ac_pc - pll.ipc,
        4,
    )?;
    let mem = b.hit(MEM_CTL);
    k.eq("memory control: the instruction's own address", mem.ipc, 0x013F_1160)?;
    k.eq("memory control: BRAIN+0x00", mem.addr, 0x0610_0000)?;
    k.eq("memory control: 0x2800", mem.val, 0x2800)?;
    k.eq("SRAM probe: two probe writes", b.probe.len(), 2)?;
    k.eq(
        "SRAM probe: the first probe",
        (b.probe[0].1, b.probe[0].2),
        (0x0300_0000, 0xAAAA),
    )?;
    k.eq(
        "SRAM probe: the second probe",
        (b.probe[1].1, b.probe[1].2),
        (0x0300_0002, 0x5555),
    )?;
    k.ok(
        "SRAM probe: the probe's pc",
        (0x013F_1162..=0x013F_1182).contains(&b.probe[0].0),
    )?;
    k.eq(
        "SRAM probe: the verdict at the store that carries it",
        b.ebusc08_at(0x013F_1182),
        Some(0x0003),
    )?;
    k.eq("04.08 has one EBUSC+0x08 store", b.ebusc08.len(), 1)?;
    let (cbus, semi) = (b.hit(CBUS_INIT), b.hit(SEMIHOSTING));
    k.eq("CBUS init: CBUS_CLK_SPEED", cbus.addr, 0x0601_0430)?;
    k.eq("CBUS init: system type 1, HW_GSM", cbus.val, 0x4B)?;
    k.ok("CBUS init before semihosting", cbus.step < semi.step)?;
    k.eq("semihosting: 171 calls", b.swi_total, 171)?;
    k.eq("semihosting: 165 of them Thumb SWI 0xAB", b.swi_ab, 165)?;
    k.ok("semihosting after the SRAM probe", semi.step > b.hit(SRAM_PROBE).step)?;
    let gt = b.hit(TIMER_CAL);
    k.eq("timer calibration: CTSI+0x114", gt.addr, 0x0601_0114)?;
    k.eq("timer calibration: at its own first read", gt.ipc, 0x0134_C1A6)?;
    k.eq("no assert on a clean boot", b.n_assert, 0)?;
    k.ok("the baseline is not the all-zero silent-wrong case", b.k_first != 1)?;
    k.ok(
        "K is neither zero nor the pre-seed",
        b.k_first != 0 && b.k_first != 0x20,
    )?;
    let l1 = b.timer_pc.get(&0x0134_C1AA).copied().unwrap_or(0);
    let l2 = b.timer_pc.get(&0x0134_C1BC).copied().unwrap_or(0);
    k.ok("loop 1 iterates, not falls through", l1 > 1)?;
    k.ok("loop 2 iterates, not falls through", l2 > 1)?;
    Ok(())
}

/// Leg 7's baseline: 06.34's probe and its two EBUSC+0x08 stores, keyed on pc (`checkpoints_faults_0634`).
fn checkpoints_0634(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let sums = c.sums().map_err(fail)?;
    let img = c.read_verified(IMG_0634, &sums).map_err(fail)?;
    let p = ordered_boot("dec_0634.bin", &img, 3000, 0x0005_F644)?;
    k.eq(
        "the memory-control write's instruction",
        p.hit(MEM_CTL).ipc,
        0x011B_7470,
    )?;
    k.eq("two probe writes", p.probe.len(), 2)?;
    k.eq("the probe values", (p.probe[0].2, p.probe[1].2), (0xAAAA, 0x5555))?;
    k.eq(
        "the probes' pcs",
        (p.probe[0].0, p.probe[1].0),
        (0x011B_7478, 0x011B_747C),
    )?;
    k.ok("06.34 writes EBUSC+0x08 at least twice", p.ebusc08.len() >= 2)?;
    k.eq(
        "the first, unconditional store",
        (p.ebusc08[0].0, p.ebusc08[0].1),
        (0x011B_7494, 0x0003),
    )?;
    k.eq(
        "the decisive store, keyed on its pc",
        p.ebusc08_at(0x011B_74A0),
        Some(0x0003),
    )?;
    Ok(())
}

// --- the boot checkpoints: the fault-injection legs ------------------------------------------------------------------

/// K's address per build (a firmware global, not code).
const K_0408: u32 = 0x0003_5078;
const K_0634: u32 = 0x0005_F644;

/// The baseline the fault legs compare against: 04.08's ordered boot with the wrapper counting.
fn baseline_0408(img: &[u8]) -> Result<(Checkpoints, Seen), Failed> {
    let (g, (s, _)) = boot_with("dec_0408.bin", img, 3_000_000, K_0408, &Cfg::default())?;
    Ok((g, s))
}

/// Legs 2–6 on 04.08, one lie about one register each, against the reference implementation's recorded assertions,
/// and its report's numbers where its harness machine runs the same instructions.
fn checkpoints_faults_0408(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let sums = c.sums().map_err(fail)?;
    let img = c.read_verified(IMG_0408, &sums).map_err(fail)?;
    let (b, bs) = baseline_0408(&img)?;
    leg_pll(&img, k)?;
    leg_mem_ctl(&img, &b, &bs, k)?;
    leg_sram(&img, &b, k)?;
    leg_cbus(&img, k)?;
    leg_timer(&img, &b, k)
}

/// One lie, the rest of the machine as it boots.
fn fault(f: Faults) -> Cfg {
    Cfg {
        faults: f,
        ..Cfg::default()
    }
}

/// Leg 2, the PLL lock: MCUPLL+0x00's lock bit forced 0. The spin at entry+0x52, one D1 at K = 50, never past the
/// poll, no assert.
fn leg_pll(img: &[u8], k: &mut Checks) -> Result<(), Failed> {
    let never = Cfg {
        poll_k: 50,
        ..fault(Faults {
            pll_never_locks: true,
            ..Faults::default()
        })
    };
    let (r, _) = boot_with("dec_0408.bin", img, 6000, K_0408, &never)?;
    k.eq("PLL fault: the order", r.order.clone(), vec![VECTORS, PLL_LOCK])?;
    k.ok(
        "PLL fault: never past the poll (no memory-control write)",
        r.hit[MEM_CTL].is_none(),
    )?;
    k.ok("PLL fault: never locks", !r.mcupll_locked)?;
    k.ok("PLL fault: more than 1,000 polls", r.mcupll_reads > 1000)?;
    let (level, distinct) = r
        .mcupll_site
        .ok_or_else(|| fail("the poll detector saw the MCUPLL site"))?;
    k.ok("PLL fault: the site reached D1", level >= 1)?;
    k.eq("PLL fault: one distinct value", distinct, 1)?;
    k.eq("PLL fault: exactly one spin", r.poll_d1, 1)?;
    k.eq("PLL fault: a spin, not an assert", r.n_assert, 0)?;
    // the recorded harness read MCUPLL 1,982 times in its 6,000 steps
    k.eq("PLL fault: the recorded 1,982 polls", r.mcupll_reads, 1982)
}

/// Leg 3, the memory-control write: BRAIN+0x00 swallows its writes and reads 0. Silent, since the firmware never reads
/// MIfMemCtlR back: checkpoints, steps, asserts and K match the baseline, and no write reaches the block.
fn leg_mem_ctl(img: &[u8], b: &Checkpoints, bs: &Seen, k: &mut Checks) -> Result<(), Failed> {
    let (r, (rs, _)) = boot_with(
        "dec_0408.bin",
        img,
        3_000_000,
        K_0408,
        &fault(Faults {
            mem_ctl_rejected: true,
            ..Faults::default()
        }),
    )?;
    k.eq(
        "memory control: every write landed in the baseline",
        bs.brain0_passed,
        bs.brain0_writes,
    )?;
    k.eq("memory-control fault: none landed", rs.brain0_passed, 0)?;
    k.ok("memory control: the firmware writes it", bs.brain0_writes > 0)?;
    k.eq(
        "memory-control fault: the same writes",
        rs.brain0_writes,
        bs.brain0_writes,
    )?;
    k.eq("memory control: never read back (baseline)", bs.brain0_reads, 0)?;
    k.eq("memory control: never read back (fault)", rs.brain0_reads, 0)?;
    k.eq(
        "memory-control fault: the baseline's order",
        r.order.clone(),
        b.order.clone(),
    )?;
    for &g in &b.order {
        k.eq(
            &format!("memory-control fault: {} at the baseline's step", CHECKPOINT_NAMES[g]),
            r.hit(g).step,
            b.hit(g).step,
        )?;
    }
    k.eq("memory-control fault: the baseline's asserts", r.n_assert, b.n_assert)?;
    k.eq("memory-control fault: the baseline's K", r.k_first, b.k_first)
}

/// Leg 4, the SRAM probe: no external SRAM. The probe runs and the verdict is the degraded 0x0023, silently.
fn leg_sram(img: &[u8], b: &Checkpoints, k: &mut Checks) -> Result<(), Failed> {
    let (r, (_, end)) = boot_with(
        "dec_0408.bin",
        img,
        3_000_000,
        K_0408,
        &fault(Faults {
            no_sram: true,
            ..Faults::default()
        }),
    )?;
    k.eq("SRAM fault: it still probes", r.probe.len(), 2)?;
    k.eq(
        "SRAM fault: the verdict at 0x013F1182 is the degraded 0x0023",
        r.ebusc08_at(0x013F_1182),
        Some(0x0023),
    )?;
    k.eq("SRAM fault: the degraded path is silent", r.n_assert, 0)?;
    k.ok("SRAM fault: no assert halts it", !end.halted_assert)?;
    // the recorded leg checks nothing further; here the degraded boot goes on to a reset (the OS's fatal handler,
    // reason 0x16, at step 1,700,571), where the interception stops it
    eprintln!(
        "  (the SRAM probe without SRAM: {})",
        if end.stop.is_empty() {
            "ran to the end"
        } else {
            &end.stop
        }
    );
    k.eq(
        "SRAM probe: the baseline's verdict at the same pc",
        b.ebusc08_at(0x013F_1182),
        Some(0x0003),
    )
}

/// Leg 5, CBUS never ready: the bounded poll (1,024 reads) ends in the `CBUS Busy!` assert, after the timer
/// calibration.
fn leg_cbus(img: &[u8], k: &mut Checks) -> Result<(), Failed> {
    let (r, (rs, end)) = boot_with(
        "dec_0408.bin",
        img,
        3_000_000,
        K_0408,
        &fault(Faults {
            cbus_never_ready: true,
            ..Faults::default()
        }),
    )?;
    k.ok("CBUS fault: a never-ready CBUS asserts", end.halted_assert)?;
    k.eq("CBUS fault: one assert", r.n_assert, 1)?;
    k.ok(
        "CBUS fault: the assert's file names cbus",
        end.assert.0.contains("cbus"),
    )?;
    k.ok(
        "CBUS fault: the assert's expression names CBUS",
        end.assert.1.contains("CBUS"),
    )?;
    k.ok(
        "CBUS fault: the poll is bounded (1,024 reads)",
        (1024..=1030).contains(&rs.cbus_busy_reads),
    )?;
    k.ok("CBUS fault: hw_cbus_init ran", r.hit[CBUS_INIT].is_some())?;
    k.ok(
        "CBUS fault: the assert is late, after the timer calibration",
        end.steps > r.hit(TIMER_CAL).step,
    )?;
    // the recorded report: "CBUS 1024 busy-read(s)", the assert "fired at step 257795"
    k.eq("CBUS fault: the recorded 1,024 busy reads", rs.cbus_busy_reads, 1024)?;
    k.eq("CBUS fault: the assert at the recorded step", end.steps, 257_795)
}

/// Leg 6, the timer calibration: a live timer ([`leg_timer_live`]) stores a real K; the same machine with
/// CTSI+0x112/+0x114 reading 0 stores K = 1, silent-wrong and not stable within one boot.
fn leg_timer(img: &[u8], b: &Checkpoints, k: &mut Checks) -> Result<(), Failed> {
    let live = Cfg {
        ctsi_timer_hz: 26_000_000 / 100,
        seed_mtplr: 0x009F,
        ..Cfg::default()
    };
    let k_live = leg_timer_live(img, &live, k)?;
    let zero = Cfg {
        faults: Faults {
            timer_zero: true,
            ..Faults::default()
        },
        ..live
    };
    let (r, (_, end)) = boot_with("dec_0408.bin", img, 3_000_000, K_0408, &zero)?;
    k.eq("timer fault: an all-zero timer stores K = 1", r.k_first, 1)?;
    k.ok("timer fault: it differs from the baseline", r.k_first != b.k_first)?;
    k.ok("timer fault: it differs from the live K", r.k_first != k_live)?;
    k.ok(
        "timer fault: the same boot stores two different garbage Ks",
        r.k_value != r.k_first,
    )?;
    k.eq("timer fault: silent-wrong, no assert", r.n_assert, 0)?;
    k.ok("timer fault: no halt", !end.halted_assert)?;
    k.ok("timer fault: reached", r.hit[TIMER_CAL].is_some())?;
    // the recorded report over the same 3,000,000 steps: "K first 0x00000001 ... last 0xFFFFFFFF", "SWI 210 total,
    // 203 of them 0xAB"
    k.eq("timer fault: the recorded last K", r.k_value, 0xFFFF_FFFF)?;
    k.eq("timer fault: the recorded SWIs", (r.swi_total, r.swi_ab), (210, 203))
}

/// Leg 6b: a live timer (input divided by 100, CTSIMTPLR seeded) stores a real K after both loops iterate; returns K.
fn leg_timer_live(img: &[u8], live: &Cfg, k: &mut Checks) -> Result<u32, Failed> {
    let (r, _) = boot_with("dec_0408.bin", img, 3_000_000, K_0408, live)?;
    k.ok("live timer: reached", r.hit[TIMER_CAL].is_some())?;
    k.ok("live timer: the calibration stored a K", r.k_latched)?;
    k.ok("live timer: K is not 0, 1 or 0x20", ![0, 1, 0x20].contains(&r.k_first))?;
    k.ok("live timer: more than two timer reads", r.timer_reads > 2)?;
    let l1 = r.timer_pc.get(&0x0134_C1AA).copied().unwrap_or(0);
    let l2 = r.timer_pc.get(&0x0134_C1BC).copied().unwrap_or(0);
    k.ok("live timer: calibration loop 1 iterated", l1 > 1)?;
    k.ok("live timer: calibration loop 2 iterated", l2 > 1)?;
    // the recorded report: "K [0x00035078] first 0x00000036"
    k.eq("live timer: the recorded K", r.k_first, 0x36)?;
    Ok(r.k_first)
}

/// Leg 7 on 06.34: a value-keyed filter passes a broken model. With and without SRAM the runs reach the same
/// checkpoints and probe alike. 06.34 writes EBUSC+0x08 twice: 0x0003 at 0x011B7494 on both branches, then the
/// decisive store at 0x011B74A0 (0x0003 pass, 0x0023 fail). A filter keyed on the first value sees 0x0003 in both runs;
/// only the pc key tells them apart.
fn checkpoints_faults_0634(c: &Corpus, k: &mut Checks) -> Result<(), Failed> {
    let sums = c.sums().map_err(fail)?;
    let img = c.read_verified(IMG_0634, &sums).map_err(fail)?;
    let (p, _) = boot_with("dec_0634.bin", &img, 3000, K_0634, &Cfg::default())?;
    let (r, _) = boot_with(
        "dec_0634.bin",
        &img,
        3000,
        K_0634,
        &Cfg {
            faults: Faults {
                no_sram: true,
                ..Faults::default()
            },
            ..Cfg::default()
        },
    )?;
    k.eq(
        "the memory-control write's instruction",
        p.hit(MEM_CTL).ipc,
        0x011B_7470,
    )?;
    k.eq("the baseline's two probe writes", p.probe.len(), 2)?;
    k.eq("the probe values", (p.probe[0].2, p.probe[1].2), (0xAAAA, 0x5555))?;
    k.eq(
        "the probes' pcs",
        (p.probe[0].0, p.probe[1].0),
        (0x011B_7478, 0x011B_747C),
    )?;
    k.eq("the same checkpoints without SRAM", r.order.clone(), p.order.clone())?;
    k.ok("the baseline writes EBUSC+0x08 twice", p.ebusc08.len() >= 2)?;
    k.ok("the fault writes EBUSC+0x08 twice", r.ebusc08.len() >= 2)?;
    k.eq(
        "the baseline's unconditional store",
        (p.ebusc08[0].0, p.ebusc08[0].1),
        (0x011B_7494, 0x0003),
    )?;
    k.eq(
        "the unconditional store writes 0x0003 on the fail branch too -- the trap",
        (r.ebusc08[0].0, r.ebusc08[0].1),
        (0x011B_7494, 0x0003),
    )?;
    k.eq("the decisive store, passing", p.ebusc08_at(0x011B_74A0), Some(0x0003))?;
    k.eq("the decisive store, failing", r.ebusc08_at(0x011B_74A0), Some(0x0023))?;
    k.eq(
        "a value-keyed filter sees 0x0003 first in both runs: it passes a broken model",
        (p.ebusc08[0].1, r.ebusc08[0].1),
        (0x0003, 0x0003),
    )?;
    Ok(())
}

fn main() {
    let both = [IMG_0408, IMG_0634, "SHA256SUMS"];
    trial::run(vec![
        trial::root_trial(
            "two_firmwares: 04.08, 06.34 and 04.08 again, interleaved, fold independently",
            Root::Corpus,
            &both,
            two_firmwares,
        ),
        trial::root_trial(
            "timer_leg_b: the calibration on the machine as it boots and with the prescaler early (leg B)",
            Root::Corpus,
            &[IMG_0408, "SHA256SUMS"],
            timer_leg_b,
        ),
        trial::root_trial(
            "checkpoints_0408: the ordered boot, each checkpoint's witness (leg 1)",
            Root::Corpus,
            &[IMG_0408, "SHA256SUMS"],
            checkpoints_0408,
        ),
        trial::root_trial(
            "checkpoints_0634: the probe and the two EBUSC+0x08 stores (leg 7, the baseline)",
            Root::Corpus,
            &[IMG_0634, "SHA256SUMS"],
            checkpoints_0634,
        ),
        trial::root_trial(
            "checkpoints_faults_0408: one lie about one register per checkpoint, the PLL, BRAIN, the SRAM, CBUS, the timer \
             (legs 2-6)",
            Root::Corpus,
            &[IMG_0408, "SHA256SUMS"],
            checkpoints_faults_0408,
        ),
        trial::root_trial(
            "checkpoints_faults_0634: no SRAM, and the value-keyed filter fooled (leg 7)",
            Root::Corpus,
            &[IMG_0634, "SHA256SUMS"],
            checkpoints_faults_0634,
        ),
    ]);
}
