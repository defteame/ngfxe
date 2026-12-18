// SPDX-License-Identifier: MPL-2.0

//! Trace replay: the core's LSD1 traces of the tested builds (`docs/formats/lsd1.md`) replayed on the independent
//! reference (`ngfxe-c55x-ref`, which shares no decoder and no semantics with the core) in its Lead3 page model, with
//! the recorded reads injected. The traces run from the reset vector to `main`'s first idle and, from that idle, each
//! live vector's handler to its `RETI` or its stop.
//!
//! The reference starts from the trace's first register file (`docs/formats/lsd1.md#replaying-a-trace`). Before each
//! record it gets the step's reads (`inject`, the bare peripherals' answers included) and the interrupt requests that
//! rose at the step's boundary. It steps (twice for an entry: the interrupt, then the handler's first bundle); then its
//! outcome, its state field by field and each word the core wrote are compared. A wrong write shows when a later step
//! reads it, since reads of written words are not injected unless the core read another value than it last wrote
//! (another master's write: the MCU's, in the machine traces). After a divergence the reference takes the core's state
//! and the replay goes on, so one defect does not hide the next. Each divergence is counted by class (the differing
//! fields and the instruction's row); a class not in `TRIAGED` fails the trial. The golden
//! (`tests/golden/lle/trace-replay.tsv`) pins each trace's records, steps and classes (hash-only).
//!
//! The traces stay in memory. The reference is a naive specification and slow, so the full boot replay runs in the
//! long tier (`--ignored`); the ISR traces and the boot's first [`BOOT_PREFIX`] records run in the default tier.
//!
//! The boot and handler traces hold no soft-dual packets, so the traces of `dsp_soft_dual.rs`'s three deciding calls
//! from `main`'s first idle (`soft_dual`: v2's discard path, the weighted-distance search on its first draw, the
//! decimating FIR) are replayed too, on the builds whose row names those kernels (`lead3::kernel_builds`).
//!
//! The machine traces follow the LLE machine's DSP from power-on to `main`'s first idle (`replay machine`) and on to
//! the MFI's first RX window (`replay machine sync`). Each replays with 0 divergences in the default tier, and each
//! checks that the traced machine is byte-identical to an untraced one where the trace ends.

#![allow(clippy::print_stderr)]

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::dsp_trace;
use ngfxe_tests::lead3;
use ngfxe_tests::soft_dual;

use std::collections::BTreeMap;

use lead3::{LIVE, SOFTWARE, kernel_builds};
use ngfxe_c55x_ref::model::{Config as RefConfig, Reference};
use ngfxe_c55x_ref::shared::{Lines, MachineState, Memory, Outcome as RefOutcome, PageModel as RefPage};
use ngfxe_cpu_c55x::trace::{Kind, NREGS, Outcome, Reader, Record, id};
use ngfxe_cpu_c55x::{VectorReturn, vector_address};
use ngfxe_fw_mcu::dsp::dsp_image;
use ngfxe_isa_c55x::decode::decode;
use ngfxe_testkit::golden;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{builds, runner, upp};
use ngfxe_tests::sha16;

const GOLDEN: &str = include_str!("../golden/lle/trace-replay.tsv");
const RECORD: &str = "trace-replay.tsv";

/// The boot's records the default tier replays (its first quarter: the reset handler's tables and `init`).
const BOOT_PREFIX: u64 = 100_000;

/// The divergences each trace's report keeps in full.
const KEEP: usize = 12;

// ---------------------------------------------------------------------------------------------------------------
// The mapping between the two sides' states

/// The reference's machine state for the core's register file `r`.
fn state_of(r: &[u64; NREGS]) -> MachineState {
    let g = |i: u8| r[usize::from(i)];
    let mut st = MachineState::default();
    for i in 0..4u8 {
        st.ac[usize::from(i)] = g(id::AC0 + i);
        st.t[usize::from(i)] = g(id::T0 + i) as u16;
        st.st[usize::from(i)] = g(id::ST0 + i) as u16;
    }
    for i in 0..8u8 {
        st.ar[usize::from(i)] = g(id::AR0 + i) as u16;
        st.arh[usize::from(i)] = g(id::AR0H + i) as u8;
    }
    st.cdp = g(id::CDP) as u16;
    st.cdph = g(id::CDPH) as u8;
    st.dp = g(id::DP) as u16;
    st.dph = g(id::DPH) as u8;
    st.mdp05 = g(id::MDP05) as u8;
    st.mdp67 = g(id::MDP67) as u8;
    st.pdp = g(id::PDP) as u16;
    st.sp = g(id::SP) as u16;
    st.ssp = g(id::SSP) as u16;
    st.sph = g(id::SPH) as u8;
    for i in 0..3u8 {
        st.bk[usize::from(i)] = g(id::BK03 + i) as u16;
    }
    for i in 0..5u8 {
        st.bsa[usize::from(i)] = g(id::BSA01 + i) as u16;
    }
    for i in 0..2u8 {
        st.trn[usize::from(i)] = g(id::TRN0 + i) as u16;
        st.rsa[usize::from(i)] = g(id::RSA0 + i) as u32;
        st.rea[usize::from(i)] = g(id::REA0 + i) as u32;
        st.ier[usize::from(i)] = g(id::IER0 + i) as u16;
        st.ifr[usize::from(i)] = g(id::IFR0 + i) as u16;
        st.dbier[usize::from(i)] = g(id::DBIER0 + i) as u16;
    }
    st.brc0 = g(id::BRC0) as u16;
    st.brc1 = g(id::BRC0 + 1) as u16;
    st.brs1 = g(id::BRS1) as u16;
    st.csr = g(id::CSR) as u16;
    st.rptc = g(id::RPTC) as u16;
    st.ivpd = g(id::IVPD) as u16;
    st.ivph = g(id::IVPH) as u16;
    st.pc = g(id::PC) as u32;
    st.reta = g(id::RETA) as u32;
    st.cfct = g(id::CFCT) as u8;
    st.dbstat = g(id::DBSTAT) as u16;
    st.loop_ctx = g(id::LOOPCTX) as u8;
    st.stack_mode = g(id::STACK) as u8;
    st.stack_init = g(id::STACKINIT) as u8;
    st.idle = g(id::IDLE) != 0;
    // INTM in flight: the core keeps the boundary i + 1 on at bit i, the reference the packet i + 1 back -- the same
    // five differences from INTM, in the opposite order
    st.intm_lag = (g(id::INTMWIN) as u8 & 0x1F).reverse_bits() >> 3;
    // a standalone XCC's verdict: the core's 1 runs, 2 skipped, 3 address phase only; the reference's bit 7 pending,
    // bit 0 the address phase runs, bit 1 the execute phase
    st.xcc = match g(id::XCC) {
        1 => 0x83,
        2 => 0x80,
        3 => 0x81,
        _ => 0,
    };
    st.idle_ack = (st.st[3] & 3) as u8;
    st
}

/// The fields in which the reference's state `st` differs from the core's register file `r`. The reference's own
/// bookkeeping (the handshake's acknowledgement, revision 2's latch) is left out; INTM in flight is compared.
fn differ(r: &[u64; NREGS], st: &MachineState) -> Vec<&'static str> {
    let want = state_of(r);
    let mut d = Vec::new();
    macro_rules! f {
        ($($name:ident),*) => {
            $(if want.$name != st.$name { d.push(stringify!($name)); })*
        };
    }
    f!(
        ac, t, ar, arh, cdp, cdph, dp, dph, mdp05, mdp67, pdp, sp, ssp, sph, bk, bsa, trn, brc0, brc1, brs1, rsa, rea,
        rptc, csr, st, ier, ifr, dbier, ivpd, ivph, pc, reta, cfct, dbstat, loop_ctx, stack_mode, stack_init, idle,
        intm_lag, xcc
    );
    d
}

// ---------------------------------------------------------------------------------------------------------------
// The replay

/// One divergence.
#[derive(Clone, Debug)]
struct Divergence {
    /// The record's index.
    record: u64,
    /// The bundle's address.
    pc: u32,
    /// The class: what differs, and the instruction's row.
    class: String,
    /// The detail: each differing field, the core's value first (private when it is memory: kept out of the golden).
    detail: String,
}

/// A trace's replay.
#[derive(Clone, Debug, Default)]
struct Report {
    records: u64,
    steps: u64,
    divergences: u64,
    classes: BTreeMap<String, u64>,
    first: Vec<Divergence>,
    /// Each class's first divergence.
    examples: BTreeMap<String, Divergence>,
}

/// The rows a window's bundle decodes to, as syntax templates without field values: the first instruction, and the
/// next when it pairs with it (its parallel-enable bit, or the 9Eh `XCCPART`, which the core pairs with the instruction
/// before it). A 4-bit `D` field adds whether the destination is an A-unit register (T0-T3, AR0-AR7) or an
/// accumulator.
fn row_of(window: &[u8]) -> String {
    let i = decode(window);
    let Some(r) = i.row() else {
        return format!("unknown head {:02X}", i.head());
    };
    let mut t = r.syntax.to_owned();
    if let Some((d, 4)) = i.field(b'D') {
        t.push_str(if d >= 4 { " (A unit)" } else { " (D unit)" });
    }
    let next = decode(window.get(usize::from(i.len)..).unwrap_or(&[]));
    if let Some(n) = next.row()
        && (next.parallel() || n.bits.starts_with("10011110"))
    {
        t.push_str(" || ");
        t.push_str(n.syntax);
    }
    t
}

fn outcome_text(o: RefOutcome) -> String {
    match o {
        RefOutcome::Retired => "retired".to_owned(),
        RefOutcome::Interrupt { vector } => format!("interrupt v{vector}"),
        RefOutcome::Idle => "idle".to_owned(),
        RefOutcome::Stop(s) => format!("stop {s:?}"),
    }
}

/// Replays the LSD1 `trace` (its first `limit` records) on the reference, as `build`'s die reads its reset vector
/// (`lead3::vector_return`).
fn replay(build: &str, trace: &[u8], limit: u64) -> Result<Report, Failed> {
    let (h, reader) = Reader::open(trace).map_err(|e| fail(format!("{e:?}")))?;
    let mut regs = h.regs;
    let mut cfg = RefConfig::new(RefPage::Lead3Mdp);
    cfg.knobs.intm_window = 5;
    cfg.knobs.lead3_fast_return = lead3::vector_return(build) == VectorReturn::Fast;
    let mut r = Reference::new(cfg, state_of(&regs), Memory::new(0x4C53_4431));
    // each data word the core wrote, with its last value (`inject`)
    let mut written: BTreeMap<u32, u16> = BTreeMap::new();
    let mut rep = Report::default();
    for (n, rec) in reader.enumerate() {
        let n = n as u64;
        if n >= limit {
            break;
        }
        let rec = rec.map_err(|e| fail(format!("record {n}: {e:?}")))?;
        rep.records += 1;
        let before = regs;
        for &(i, v) in &rec.regs {
            regs[usize::from(i)] = v;
        }
        inject(&mut r, &rec, &before, &written);
        let lines = lines_of(&before, &regs, &rec);
        let mut outcomes = Vec::new();
        let o = r.step(&lines);
        rep.steps += 1;
        outcomes.push(o);
        if let Some(e) = rec.entry
            && o == (RefOutcome::Interrupt { vector: e.vector })
            && rec.outcome != Some(Outcome::Idle)
        {
            // the handler's first bundle, which the core ran in the same step
            outcomes.push(r.step(&Lines::default()));
            rep.steps += 1;
        }
        // the comparison
        let mut what: Vec<String> = Vec::new();
        let want = expected(&rec);
        if !same_outcomes(&outcomes, &want) {
            what.push(format!(
                "outcome [{}] vs the core's [{}]",
                outcomes.iter().map(|o| outcome_text(*o)).collect::<Vec<_>>().join(", "),
                want.iter().map(|e| expect_text(*e)).collect::<Vec<_>>().join(", ")
            ));
        }
        let stopped = rec.outcome == Some(Outcome::Stopped);
        let fields: Vec<String> = if stopped {
            Vec::new()
        } else {
            let want = state_of(&regs);
            differ(&regs, &r.st)
                .into_iter()
                .flat_map(|f| {
                    if f == "st" {
                        // the status registers' differing bits, per register
                        (0..4)
                            .filter(|&i| want.st[i] != r.st.st[i])
                            .map(|i| format!("st{i}^{:04X}", want.st[i] ^ r.st.st[i]))
                            .collect::<Vec<_>>()
                    } else {
                        vec![f.to_owned()]
                    }
                })
                .collect()
        };
        let mut detail = String::new();
        for f in &fields {
            detail.push_str(&field_detail(f.split('^').next().unwrap_or(f), &regs, &r.st));
        }
        let mut mem = 0;
        for a in &rec.accesses {
            match a.kind {
                Kind::DataWrite => {
                    if r.mem.data_word(a.addr) != a.value {
                        mem += 1;
                    }
                    written.insert(a.addr, a.value);
                }
                Kind::IoWrite if r.mem.io_word(a.addr) != a.value => mem += 1,
                _ => {}
            }
        }
        if !fields.is_empty() {
            what.push(format!("state: {}", fields.join(" ")));
        }
        if mem > 0 {
            what.push("memory".to_owned());
        }
        if !what.is_empty() {
            let pc = rec.bundle.map_or(0, |b| b.pc);
            let row = rec
                .bundle
                .map_or_else(|| "(no bundle)".to_owned(), |b| row_of(&b.window));
            let class = format!("{} | {row}", what.join("; "));
            *rep.classes.entry(class.clone()).or_default() += 1;
            rep.divergences += 1;
            let d = Divergence {
                record: n,
                pc,
                class: class.clone(),
                detail,
            };
            rep.examples.entry(class).or_insert_with(|| d.clone());
            if rep.first.len() < KEEP {
                rep.first.push(d);
            }
            // resynchronise: the reference takes the core's state and writes
            r.st = state_of(&regs);
            for a in &rec.accesses {
                match a.kind {
                    Kind::DataWrite => r.mem.set_data(a.addr, a.value),
                    Kind::IoWrite => r.mem.set_io(a.addr, a.value),
                    _ => {}
                }
            }
        }
        if stopped {
            break;
        }
    }
    Ok(rep)
}

/// Gives the reference the step's reads: the program bytes it fetches (the window, an entry's or a software interrupt's
/// vector record) at words no step has written, each data read at such a word or reading another value than the core
/// last wrote there, and every port read.
fn inject(r: &mut Reference, rec: &Record, before: &[u64; NREGS], written: &BTreeMap<u32, u16>) {
    let mut prog = |at: u32, bytes: &[u8]| {
        for (i, b) in bytes.iter().enumerate() {
            let a = (at + i as u32) & 0xFF_FFFF;
            if !written.contains_key(&(a >> 1)) {
                r.mem.put_prog(a, &[*b]);
            }
        }
    };
    if let Some(b) = rec.bundle {
        prog(b.pc, &b.window);
    }
    let pointers = (
        before[usize::from(id::IVPD)] as u16,
        before[usize::from(id::IVPH)] as u16,
    );
    if let Some(e) = rec.entry {
        let (ivpd, ivph) = if e.vector == 0 { (0xFFFF, 0xFFFF) } else { pointers };
        prog(vector_address(ivpd, ivph, e.vector), &e.record);
    }
    if let Some(f) = rec.fetch {
        prog(vector_address(pointers.0, pointers.1, f.vector), &f.record);
    }
    for a in &rec.accesses {
        match a.kind {
            Kind::DataRead if written.get(&a.addr) != Some(&a.value) => r.mem.set_data(a.addr, a.value),
            Kind::IoRead => r.mem.set_io(a.addr, a.value),
            _ => {}
        }
    }
}

/// The requests that rose at the step's boundary (the core latches rising edges), the reset for a reset vector's
/// fetch.
fn lines_of(before: &[u64; NREGS], after: &[u64; NREGS], rec: &Record) -> Lines {
    let rise = after[usize::from(id::LINES)] & !before[usize::from(id::LINES)];
    let mut l = Lines::default();
    for n in 2..=26u32 {
        if rise & 1 << n != 0 {
            if n < 16 {
                l.request[0] |= 1 << n;
            } else {
                l.request[1] |= 1 << (n - 16);
            }
        }
    }
    l.nmi = rise & 2 != 0;
    l.reset = rec.entry.is_some_and(|e| e.vector == 0);
    l
}

/// What the reference should report for `rec`: an exact outcome, or any stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    Exactly(RefOutcome),
    AnyStop,
}

fn expected(rec: &Record) -> Vec<Expect> {
    let mut v = Vec::new();
    if let Some(e) = rec.entry {
        v.push(Expect::Exactly(RefOutcome::Interrupt { vector: e.vector }));
    }
    match rec.outcome {
        Some(Outcome::Ran) => v.push(Expect::Exactly(RefOutcome::Retired)),
        Some(Outcome::Idle) => v.push(Expect::Exactly(RefOutcome::Idle)),
        Some(Outcome::Stopped) | None => v.push(Expect::AnyStop),
    }
    v
}

/// Outcomes agree: equal, a stop against a stop (a stop's kind is each side's own).
fn same_outcomes(got: &[RefOutcome], want: &[Expect]) -> bool {
    got.len() == want.len()
        && got.iter().zip(want).all(|(g, w)| match w {
            Expect::Exactly(o) => g == o,
            Expect::AnyStop => matches!(g, RefOutcome::Stop(_)),
        })
}

fn expect_text(e: Expect) -> String {
    match e {
        Expect::Exactly(o) => outcome_text(o),
        Expect::AnyStop => "a stop".to_owned(),
    }
}

fn field_detail(f: &str, regs: &[u64; NREGS], st: &MachineState) -> String {
    let f = if f.len() == 3 && f.starts_with("st") { "st" } else { f };
    let want = state_of(regs);
    macro_rules! show {
        ($($name:ident),*) => {
            match f {
                $(stringify!($name) => format!(" {}: core {:X?} ref {:X?};", f, want.$name, st.$name),)*
                _ => String::new(),
            }
        };
    }
    show!(
        ac, t, ar, arh, cdp, cdph, dp, dph, mdp05, mdp67, pdp, sp, ssp, sph, bk, bsa, trn, brc0, brc1, brs1, rsa, rea,
        rptc, csr, st, ier, ifr, dbier, ivpd, ivph, pc, reta, cfct, dbstat, loop_ctx, stack_mode, stack_init, idle,
        xcc
    )
}

// ---------------------------------------------------------------------------------------------------------------
// The triage: every class of divergence, decided against the manuals and the firmware

/// The triaged classes: the texts a class contains (all of them), and the verdict. Empty: every class found on the
/// tested builds' boots and ISR traces is settled on both sides against the manuals, the delta sources and the
/// firmware (the core: the Lead3's `AADD K8, SP` and DBGM; the reference: MMR 37h's write, the Lead3's
/// `AADD K8, SP`, an INTM clear).
/// T1: ST1_55 bit 5 by the register's SMUL placement, bit 11 by the patent's XCND \[R\], its stack gate by a shared
/// \[S\] (a load opens it); T2 by the Lead3's ICR CPU domain \[D\]; T3 by SPRU371F §2.10.1.2 (the A unit leaves CARRY;
/// the examples are errata); T4 by the register's mode order; T5 by `L3-XCC-9E` \[D\]; T6 by the frame's pair model (a
/// pair's second member reads the registers its address phase leaves, SPRU371F Figure 1-7, Table 1-4); T7 by the delta
/// register's `L3-DUAL-ONE-MOD`, on both sides. Every divergence fails the trial.
const TRIAGED: &[(&[&str], &str)] = &[];

fn triaged(class: &str) -> Option<&'static str> {
    TRIAGED
        .iter()
        .find(|(ps, _)| ps.iter().all(|p| class.contains(p)))
        .map(|(_, v)| *v)
}

// ---------------------------------------------------------------------------------------------------------------

fn judge(c: &mut Checks, build: &str, what: &str, trace: &[u8], rep: &Report) -> Result<(String, String), Failed> {
    eprintln!(
        "{build} {what}: {} records, {} reference steps, {} divergences in {} classes",
        rep.records,
        rep.steps,
        rep.divergences,
        rep.classes.len()
    );
    for (class, n) in &rep.classes {
        eprintln!("    {n:>6} x {class} -- {}", triaged(class).unwrap_or("NOT TRIAGED"));
    }
    for d in rep.examples.values() {
        eprintln!(
            "    first: record {} at {:06X}: {}{}",
            d.record, d.pc, d.class, d.detail
        );
    }
    let untriaged: Vec<&String> = rep.classes.keys().filter(|k| triaged(k).is_none()).collect();
    c.eq(
        &format!("{what}: classes not triaged"),
        untriaged,
        Vec::<&String>::new(),
    )?;
    let classes: Vec<String> = rep.classes.iter().map(|(k, n)| format!("{n}x {k}")).collect();
    Ok((
        format!("replay {what}"),
        format!(
            "records {} steps {} divergences {} classes {} trace {}",
            rep.records,
            rep.steps,
            rep.divergences,
            if classes.is_empty() {
                "-".to_owned()
            } else {
                sha16(classes.join("\n").as_bytes())
            },
            sha16(trace)
        ),
    ))
}

fn isr_replays(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let mut b = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
    c.ok("the boot reached its first idle", b.gate.is_some())?;
    let mut rows = Vec::new();
    let mut failed = Vec::new();
    let rep = replay(build, &b.trace, BOOT_PREFIX)?;
    match judge(c, build, "boot-prefix", &b.trace, &rep) {
        Ok(row) => rows.push(row),
        Err(e) => failed.push(e),
    }
    let snap = lead3::snapshot(&mut b.core);
    for v in LIVE.iter().copied().chain([SOFTWARE]) {
        let r = if v == SOFTWARE {
            lead3::soft(build, &snap, &b.bus, v)
        } else {
            lead3::isr(build, &snap, &b.bus, v)
        };
        let rep = replay(build, &r.trace, u64::MAX)?;
        match judge(c, build, &format!("isr v{v:02}"), &r.trace, &rep) {
            Ok(row) => rows.push(row),
            Err(e) => failed.push(e),
        }
    }
    if let Some(e) = failed.into_iter().next() {
        return Err(e);
    }
    golden::pin(c, GOLDEN, RECORD, build, &rows[..1], Some("replay boot-prefix"))?;
    golden::pin(c, GOLDEN, RECORD, build, &rows[1..], Some("replay isr "))
}

fn boot_replay(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let b = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
    c.ok("the boot reached its first idle", b.gate.is_some())?;
    let rep = replay(build, &b.trace, u64::MAX)?;
    let row = judge(c, build, "full-boot", &b.trace, &rep)?;
    golden::pin(c, GOLDEN, RECORD, build, &[row], Some("replay full-boot"))
}

/// The soft-dual deciding calls' traces from `main`'s first idle, replayed on the reference.
fn soft_dual_replays(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let mut b = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
    c.ok("the boot reached its first idle", b.gate.is_some())?;
    let snap = lead3::snapshot(&mut b.core);
    let mut rows = Vec::new();
    for (what, trace) in soft_dual::traced(build, &snap, &b.bus.inner).map_err(fail)? {
        let rep = replay(build, &trace, u64::MAX)?;
        rows.push(judge(c, build, what, &trace, &rep)?);
    }
    golden::pin(c, GOLDEN, RECORD, build, &rows, Some("replay soft-dual"))
}

/// The machine boot's step budget, past both DSP generations' first idle. The first generation's DSP is released at
/// `hw_mdi_reset`'s rings ready (8.3–13.7 M steps, the rings' gate's reading (a)) and idles ~0.57 M steps later; the
/// later generation's MCU releases its DSP at 39.8 M steps (06.22 \[C:run\]).
const MACHINE_BUDGET: u64 = 60_000_000;
/// The machine run's chunk, in steps.
const MACHINE_CHUNK: u64 = 1_000_000;
/// DSPPLL's `PLLCR`, the DSP's port (bit 0 the lock the boot polls).
const PLLCR: u32 = 0x4000;

/// The LLE machine's DSP from power-on to `main`'s first idle, replayed on the reference with 0 divergences. Agent 1 is
/// released by the MCU's unmodified boot at the rings ready, runs in item 16b and is traced by `dsp_trace`, a step
/// observer. The traced machine must be byte-identical to an untraced one where the trace ends; its instruction count
/// is reported beside `dsp_bare_boot`'s bare boot.
fn machine_boot_replay(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    machine_replay(build, c, dsp_trace::Until::FirstIdle, "machine-boot")
}

/// `machine_boot_replay`'s trace carried on through the device sync and the power-on dialogue (the DSP woken by the
/// MCU's m2d posts on v14 and the timing engine's compares on v10) to the step after the MFI opens its first RX window,
/// replayed with 0 divergences.
fn machine_sync_replay(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    machine_replay(build, c, dsp_trace::Until::FirstRxWindow, "machine-sync")
}

fn machine_replay(build: &'static str, c: &mut Checks, until: dsp_trace::Until, what: &str) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let mut t =
        dsp_trace::traced_boot(&format!("{build} {what}"), &nor, until, MACHINE_CHUNK, MACHINE_BUDGET).map_err(fail)?;
    let at = upp(&mut t.machine).fab().ctx().steps;
    let (h, reader) = Reader::open(&t.trace).map_err(|e| fail(format!("{e:?}")))?;
    // the interrupts the trace took, by vector (the reset vector's fetch apart)
    let mut entries: BTreeMap<u8, u64> = BTreeMap::new();
    for rec in reader {
        if let Some(e) = rec.map_err(|e| fail(format!("{e:?}")))?.entry
            && e.vector != 0
        {
            *entries.entry(e.vector).or_default() += 1;
        }
    }
    eprintln!(
        "{build} {what}: {} records ({} ran, {} idle, {} stalled, {} stopped) from step {} to step {}, {} \
         instructions; interrupts taken {entries:?}; the core's instructions at the trace's start {}; the run stopped \
         at step {at} ({:?})",
        t.records,
        t.steps[0],
        t.steps[1],
        t.steps[2],
        t.steps[3],
        t.span.map_or(0, |s| s.0),
        t.span.map_or(0, |s| s.1),
        t.instret,
        h.instret,
        t.stop,
    );
    c.ok("the trace reached its end", t.done)?;
    if until == dsp_trace::Until::FirstIdle {
        c.eq("main's first idle, the trace's one idle", t.steps[1], 1)?;
    }
    c.eq("no stall, no stop on the way", (t.steps[2], t.steps[3]), (0, 0))?;
    c.eq("the trace begins at the core's power-on", h.instret, 0)?;
    // the observer changes nothing
    let mut u = dsp_trace::machine(&nor).map_err(fail)?;
    let mut ru = runner();
    let _ = u.machine.run(&mut ru, at);
    c.eq(
        "an untraced machine stands at the same step",
        upp(&mut u).fab().ctx().steps,
        at,
    )?;
    let (st, su) = (t.machine.machine.save().map_err(fail)?, u.machine.save().map_err(fail)?);
    c.ok("the traced machine and the untraced one byte-identical there", st == su)?;
    // for the report: the bare boot's instructions to the same idle, and each boot's PLLCR reads (the lock poll, which
    // the machine's PLL answers after its settle and the bare rule after one read)
    if until == dsp_trace::Until::FirstIdle {
        let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
        let b = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
        let pllcr = |trace: &[u8]| -> Result<(u64, u64), Failed> {
            let (_, r) = Reader::open(trace).map_err(|e| fail(format!("{e:?}")))?;
            let (mut reads, mut records) = (0, 0);
            for rec in r {
                let rec = rec.map_err(|e| fail(format!("{e:?}")))?;
                records += 1;
                reads += rec
                    .accesses
                    .iter()
                    .filter(|a| a.kind == Kind::IoRead && a.addr == PLLCR)
                    .count() as u64;
            }
            Ok((reads, records))
        };
        let ((mr, mn), (br, bn)) = (pllcr(&t.trace)?, pllcr(&b.trace)?);
        eprintln!(
            "{build} {what}: {} instructions to main's first idle ({mn} records), {mr} PLLCR read(s); the bare boot's {} \
             ({bn} records), {br} PLLCR read(s)",
            t.instret,
            b.core.instret()
        );
    }
    let rep = replay(build, &t.trace, u64::MAX)?;
    let _ = judge(c, build, what, &t.trace, &rep)?;
    c.eq("the machine's DSP replays with 0 divergences", rep.divergences, 0)
}

type Body = fn(&'static str, &mut Checks) -> Result<(), Failed>;

fn per_build(what: &str, f: Body, long: bool) -> Vec<Trial> {
    on_builds(builds(), what, f, long)
}

/// One trial per build of `builds`.
fn on_builds(builds: Vec<&'static str>, what: &str, f: Body, long: bool) -> Vec<Trial> {
    builds
        .into_iter()
        .map(|build| trial::on_die(&format!("{what} {build}"), build, long, move |c| f(build, c)))
        .collect()
}

fn main() {
    let mut trials = per_build(
        "replay: the boot's first records and every ISR trace replayed on the reference",
        isr_replays,
        false,
    );
    trials.extend(per_build(
        "replay long: the whole boot to main's first idle replayed on the reference",
        boot_replay,
        true,
    ));
    trials.extend(on_builds(
        kernel_builds(),
        "replay soft-dual: the deciding calls' traces replayed on the reference",
        soft_dual_replays,
        false,
    ));
    trials.extend(per_build(
        "replay machine: the LLE machine's DSP from power-on to main's first idle replayed on the reference",
        machine_boot_replay,
        false,
    ));
    trials.extend(per_build(
        "replay machine sync: the LLE machine's DSP from power-on through the device sync to its first RX window replayed \
         on the reference",
        machine_sync_replay,
        false,
    ));
    trial::run_within_jobs(trials);
}
