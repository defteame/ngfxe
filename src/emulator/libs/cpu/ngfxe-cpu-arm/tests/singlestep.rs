// SPDX-License-Identifier: MPL-2.0

//! SingleStepTests/ARM7TDMI (MIT, "EXPERIMENTAL", generated from a GBA emulator), the ARM core's conformance check.
//! The mGBA core reproduces the reference leg, recorded on mGBA's own C core built little-endian
//! (`tests/golden/singlestep/`): the same per-file results, and the same failing vectors with the same first mismatch,
//! down to the SHA-256 of the reference leg's dump.
//!
//! The harness reads the dataset through `ngfxe_testkit::singlestep`. It keeps the user-bank quirk of `R[8..14]`,
//! `gprs[15] = R15 − width`, reads and writes matched in order, the LE read rules, and the comparison order with two
//! normalisations (fetch transactions ignored; R15's low bits masked, counted per file). Three bus modes:
//!
//! - LE: `Arm7tdmiLe`, values from the transactions: the reference leg, its dump hashing to the reference's.
//! - BE: `Arm7tdmiBe32` on the same value bus. The data path passes values, so any difference from the reference is an
//!   endianness leak in the core.
//! - BE image: `Arm7tdmiBe32` on a sparse BE-32 memory image laid from the vector, the opcode fetched from its address.
//!   Vectors the image cannot express are skipped and counted: a halfword read at an odd address (its BE-32 result is
//!   `\[U\]`, the tripwire's `BUS_ODD_HALF`) and bytes laid twice with different values. Every other vector must fail
//!   exactly as in the reference leg.
//!
//! The architecture core (`ngfxe_cpu_arm::Arm`) runs the same vectors on the LE leg's transactions
//! (`arch_core_singlestep`).
//!
//! `NGFXE_SINGLESTEP_MAX` caps the vectors per file (default 2,000, the 90 k tier; `0` runs all 2.25 M, the long
//! tier, whose dump is pinned by hash too: `NGFXE_SINGLESTEP_MAX=0 cargo test --profile gate -p ngfxe-cpu-arm
//! --test singlestep`, ~5 s). `NGFXE_SINGLESTEP_DUMP=<dir>` keeps each mode's dump in the reference's format. Without
//! the dataset the tests skip loudly (a failure under `NGFXE_REQUIRE_CORPUS`).

mod support;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use ngfxe_cpu_arm::mgba::{Arm7tdmi, MgbaBus};
use ngfxe_cpu_arm::{Ack, Arm7tdmiBe32, Arm7tdmiLe, ArmBus, CoreVariant, Data, FetchRegion, WaitStates, select_bank};
use ngfxe_cpu_arm::{Arm, Ti925tLe};
use ngfxe_emu_core::Origin;
use ngfxe_testkit::singlestep::{
    self, FILES, STATE_WORDS, Test, Txn, V_CPSR, V_PIPE, V_R_FIQ, V_SPSR, bank_index, cap, dataset, spsr_index,
};
use ngfxe_testkit::trial::say;

// ---------------------------------------------------------------------------------------------------------------
// the reference

/// The reference leg's per-file results: excluded or not, vectors run, failed and R15 low bits normalised, at 90 k and
/// at 2.25 M.
const REF_LEG_FILES: &str = include_str!("golden/singlestep/ref-leg-files.tsv");
/// The reference leg's 5,279 failing vectors at 90 k: `file index reason`.
const REF_LEG_90K_FAILING: &str = include_str!("golden/singlestep/ref-leg-90k-failing.tsv");
/// Size, lines and SHA-256 of the reference files kept outside git: the raw dumps (the reference test's bytes, CRLF,
/// with `opcode got want`) and the 2.25 M failing ids.
const MANIFEST: &str = include_str!("golden/singlestep/MANIFEST.tsv");

/// The SHA-256 the manifest pins for `file`.
fn manifest_sha256(file: &str) -> &'static str {
    MANIFEST
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|f| f.first() == Some(&file))
        .and_then(|f| f.get(3).copied())
        .unwrap_or_else(|| panic!("MANIFEST.tsv has no {file}"))
}

// ---------------------------------------------------------------------------------------------------------------
// the failure taxonomy (the reference's reasons)

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    Ok,
    Gpr,
    Pc,
    Cpsr,
    Spsr,
    Banked,
    TxnKind,
    TxnAddr,
    TxnData,
    TxnShort,
    TxnLeft,
}

impl Reason {
    fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Gpr => "gpr",
            Self::Pc => "r15",
            Self::Cpsr => "cpsr",
            Self::Spsr => "spsr",
            Self::Banked => "banked",
            Self::TxnKind => "txn-kind",
            Self::TxnAddr => "txn-addr",
            Self::TxnData => "txn-data",
            Self::TxnShort => "txn-short",
            Self::TxnLeft => "txn-left",
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the bus

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Mode {
    Le,
    Be,
    BeImage,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Le => "LE",
            Self::Be => "BE",
            Self::BeImage => "BE image",
        }
    }
}

/// The transaction matcher over one file's vectors, and in image mode the sparse BE-32 memory of the current vector.
struct SsBus {
    tests: Vec<Test>,
    cur: usize,
    cursor: usize,
    reason: Reason,
    fail_a: u32,
    fail_b: u32,
    /// Image mode: the laid bytes.
    image: Option<BTreeMap<u32, u8>>,
    /// The fetch window's contents outside image mode ("the halfword at X reads back X") in big-endian order.
    big: bool,
    /// The vectors run through the decoded block cache: the window's code may be cached.
    cached: bool,
}

impl SsBus {
    fn test(&self) -> &Test {
        &self.tests[self.cur]
    }

    fn flag(&mut self, why: Reason, a: u32, b: u32) {
        if self.reason == Reason::Ok {
            self.reason = why;
            self.fail_a = a;
            self.fail_b = b;
        }
    }

    fn next(&mut self, want_kind: u32, addr: u32) -> Option<Txn> {
        let n = self.test().txn.len();
        while self.cursor < n && self.test().txn[self.cursor].kind == 0 {
            self.cursor += 1;
        }
        if self.cursor >= n {
            self.flag(Reason::TxnShort, addr, want_kind);
            return None;
        }
        let t = self.test().txn[self.cursor];
        self.cursor += 1;
        if t.kind != want_kind {
            self.flag(Reason::TxnKind, t.kind, want_kind);
        } else if t.addr != addr {
            self.flag(Reason::TxnAddr, addr, t.addr);
        }
        Some(t)
    }

    fn store(&mut self, addr: u32, v: u32, mask: u32) {
        if let Some(t) = self.next(2, addr)
            && self.reason == Reason::Ok
            && (t.data & mask) != (v & mask)
        {
            self.flag(Reason::TxnData, v & mask, t.data & mask);
        }
    }

    fn img(&self, a: u32) -> u8 {
        self.image.as_ref().and_then(|m| m.get(&a).copied()).unwrap_or(0)
    }

    fn img_word(&self, a: u32) -> u32 {
        u32::from_be_bytes([
            self.img(a),
            self.img(a.wrapping_add(1)),
            self.img(a.wrapping_add(2)),
            self.img(a.wrapping_add(3)),
        ])
    }
}

impl ArmBus for SsBus {
    fn fetch_region(&mut self, pa: u32) -> Option<FetchRegion> {
        if self.image.is_some() {
            Some(FetchRegion {
                base: 0,
                mask: u32::MAX,
                id: 0,
                waits: WaitStates::ZERO,
            })
        } else {
            Some(FetchRegion {
                base: pa & 0xFFFF_0000,
                mask: 0xFFFF,
                id: 0,
                waits: WaitStates::ZERO,
            })
        }
    }

    fn fetch32(&mut self, id: u32, off: u32) -> [u8; 4] {
        let a = self.fetch16(id, off);
        let b = self.fetch16(id, off.wrapping_add(2));
        [a[0], a[1], b[0], b[1]]
    }

    fn fetch16(&mut self, _id: u32, off: u32) -> [u8; 2] {
        if self.image.is_some() {
            return [self.img(off), self.img(off.wrapping_add(1))];
        }
        let v = (off & 0xFFFE) as u16;
        if self.big { v.to_be_bytes() } else { v.to_le_bytes() }
    }

    fn read32(&mut self, pa: u32, _ctx: &Origin) -> Data {
        match self.next(1, pa) {
            None => Data::ok(0),
            Some(_) if self.image.is_some() => Data::ok(self.img_word(pa & !3)),
            Some(t) => Data::ok(t.data),
        }
    }

    fn read16(&mut self, pa: u32, _ctx: &Origin) -> Data {
        match self.next(1, pa) {
            None => Data::ok(0),
            Some(_) if self.image.is_some() => {
                let a = pa & !1;
                Data::ok(u32::from(u16::from_be_bytes([
                    self.img(a),
                    self.img(a.wrapping_add(1)),
                ])))
            }
            Some(t) => Data::ok((t.data & 0xFFFF).rotate_right(8 * (pa & 1))),
        }
    }

    fn read8(&mut self, pa: u32, _ctx: &Origin) -> Data {
        match self.next(1, pa) {
            None => Data::ok(0),
            Some(_) if self.image.is_some() => Data::ok(u32::from(self.img(pa))),
            Some(t) => Data::ok(t.data & 0xFF),
        }
    }

    fn write32(&mut self, pa: u32, value: u32, _ctx: &Origin) -> Ack {
        self.store(pa, value, 0xFFFF_FFFF);
        Ack::OK
    }

    fn write16(&mut self, pa: u32, value: u16, _ctx: &Origin) -> Ack {
        self.store(pa, u32::from(value), 0xFFFF);
        Ack::OK
    }

    fn write8(&mut self, pa: u32, value: u8, _ctx: &Origin) -> Ack {
        self.store(pa, u32::from(value), 0xFF);
        Ack::OK
    }
}

impl ngfxe_emu_core::StepCrossing for SsBus {}

impl MgbaBus for SsBus {
    fn code_writes_reported(&self, _id: u32) -> bool {
        self.cached
    }
}

// ---------------------------------------------------------------------------------------------------------------
// state marshalling

fn bank_of(cpsr: u32) -> usize {
    select_bank(cpsr & 0x1F)
}

fn load_state<V: CoreVariant>(cpu: &mut Arm7tdmi<V, SsBus>, v: &[u32; STATE_WORDS], image: bool) {
    let cpsr = v[V_CPSR];
    let bank = bank_of(cpsr);
    let thumb = cpsr & 0x20 != 0;
    let c = cpu.core_mut();
    c.gprs[..8].copy_from_slice(&v[..8]);
    for i in 0..5 {
        c.banked_registers[0][2 + i] = v[8 + i];
        c.banked_registers[1][2 + i] = v[V_R_FIQ + i];
        c.gprs[8 + i] = if bank == 1 { v[V_R_FIQ + i] } else { v[8 + i] };
    }
    for i in 0..6 {
        let idx = bank_index(i);
        c.banked_registers[i][0] = v[idx];
        c.banked_registers[i][1] = v[idx + 1];
        c.banked_spsrs[i] = spsr_index(i).map_or(0, |s| v[s]);
    }
    c.gprs[13] = c.banked_registers[bank][0];
    c.gprs[14] = c.banked_registers[bank][1];
    c.cpsr = cpsr;
    c.spsr = c.banked_spsrs[bank];
    c.privilege_mode = cpsr & 0x1F;
    c.thumb = thumb;
    c.gprs[15] = v[15].wrapping_sub(if thumb { 2 } else { 4 });
    c.prefetch = [v[V_PIPE], v[V_PIPE + 1]];
    c.halted = 0;
    c.shifter_carry_out = 0;
    let (window, mask) = if image {
        (
            FetchRegion {
                base: 0,
                mask: u32::MAX,
                id: 0,
                waits: WaitStates::ZERO,
            },
            u32::MAX,
        )
    } else {
        (
            FetchRegion {
                base: v[15] & 0xFFFF_0000,
                mask: 0xFFFF,
                id: 0,
                waits: WaitStates::ZERO,
            },
            if thumb { 0xFFFF } else { 0xFFFD },
        )
    };
    cpu.set_fetch_window(Some(window), mask);
    cpu.binding_mut().pending_pabt = false;
}

/// The state out: r0-r15 and the banks in the dataset's layout, and the five SPSRs.
fn save_state<V: CoreVariant>(cpu: &Arm7tdmi<V, SsBus>) -> ([u32; 31], [u32; 5]) {
    let c = cpu.core();
    let bank = bank_of(c.cpsr);
    let mut out = [0u32; 31];
    let mut spsr = [0u32; 5];
    out[..8].copy_from_slice(&c.gprs[..8]);
    for i in 0..5 {
        out[8 + i] = if bank == 1 {
            c.banked_registers[0][2 + i]
        } else {
            c.gprs[8 + i]
        };
        out[V_R_FIQ + i] = if bank == 1 {
            c.gprs[8 + i]
        } else {
            c.banked_registers[1][2 + i]
        };
    }
    for i in 0..6 {
        let idx = bank_index(i);
        let live = i == bank;
        out[idx] = if live { c.gprs[13] } else { c.banked_registers[i][0] };
        out[idx + 1] = if live { c.gprs[14] } else { c.banked_registers[i][1] };
        if let Some(s) = spsr_index(i) {
            spsr[s - V_SPSR] = if live { c.spsr } else { c.banked_spsrs[i] };
        }
    }
    out[15] = c.gprs[15].wrapping_add(if c.cpsr & 0x20 != 0 { 2 } else { 4 });
    (out, spsr)
}

// ---------------------------------------------------------------------------------------------------------------
// one test

struct Outcome {
    reason: Reason,
    a: u32,
    b: u32,
    norm_pc: bool,
}

fn run_one<V: CoreVariant>(
    cpu: &mut Arm7tdmi<V, SsBus>,
    bus: &mut SsBus,
    i: usize,
    mode: Mode,
) -> Result<Outcome, &'static str> {
    bus.cur = i;
    bus.cursor = 0;
    bus.reason = Reason::Ok;
    bus.fail_a = 0;
    bus.fail_b = 0;
    let t = &bus.tests[i];
    let thumb = t.initial[V_CPSR] & 0x20 != 0;
    let initial = t.initial;
    let (opcode, base) = (t.opcode, t.base);
    bus.image = if mode == Mode::BeImage {
        Some(singlestep::image(t, thumb)?)
    } else {
        None
    };
    load_state(cpu, &initial, mode == Mode::BeImage);
    if mode == Mode::BeImage {
        // the opcode is fetched from the image through the BE path, not injected
        cpu.core_mut().gprs[15] = base;
        cpu.refill(bus);
    } else {
        cpu.core_mut().prefetch[0] = opcode;
    }
    if bus.cached {
        // through the decoded block cache: each vector has its own memory, so the last one's blocks are dropped (the
        // code pages drop whole, the cache with them); then the tripwire's look and the step, as the cache runs them
        cpu.drop_code();
        cpu.trip_step(bus, 0);
    } else {
        cpu.step(bus, 0);
    }
    if bus.reason == Reason::Ok {
        let n = bus.test().txn.len();
        while bus.cursor < n && bus.test().txn[bus.cursor].kind == 0 {
            bus.cursor += 1;
        }
        if bus.cursor < n {
            let x = bus.test().txn[bus.cursor];
            bus.flag(Reason::TxnLeft, x.addr, x.kind);
        }
    }
    if bus.reason != Reason::Ok {
        return Ok(Outcome {
            reason: bus.reason,
            a: bus.fail_a,
            b: bus.fail_b,
            norm_pc: false,
        });
    }
    let w = &bus.tests[i].fin;
    let (got, got_spsr) = save_state(cpu);
    for k in 0..15 {
        if got[k] != w[k] {
            return Ok(Outcome {
                reason: Reason::Gpr,
                a: got[k],
                b: w[k],
                norm_pc: false,
            });
        }
    }
    let mut norm_pc = false;
    if got[15] != w[15] {
        let keep = !(if w[V_CPSR] & 0x20 != 0 { 1u32 } else { 3 });
        if (got[15] ^ w[15]) & keep != 0 {
            return Ok(Outcome {
                reason: Reason::Pc,
                a: got[15],
                b: w[15],
                norm_pc: false,
            });
        }
        norm_pc = true;
    }
    let cpsr = cpu.core().cpsr;
    if cpsr != w[V_CPSR] {
        return Ok(Outcome {
            reason: Reason::Cpsr,
            a: cpsr,
            b: w[V_CPSR],
            norm_pc,
        });
    }
    for k in V_R_FIQ..V_CPSR {
        if got[k] != w[k] {
            return Ok(Outcome {
                reason: Reason::Banked,
                a: got[k],
                b: w[k],
                norm_pc,
            });
        }
    }
    let live = spsr_index(bank_of(w[V_CPSR]));
    for k in 0..5 {
        if got_spsr[k] != w[V_SPSR + k] {
            let reason = if live == Some(V_SPSR + k) {
                Reason::Spsr
            } else {
                Reason::Banked
            };
            return Ok(Outcome {
                reason,
                a: got_spsr[k],
                b: w[V_SPSR + k],
                norm_pc,
            });
        }
    }
    Ok(Outcome {
        reason: Reason::Ok,
        a: 0,
        b: 0,
        norm_pc,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// a run over the 45 files

#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct Tally {
    ran: u32,
    failed: u32,
    norm_pc: u32,
    skipped: u32,
}

struct Run {
    /// The dump in the reference leg's format, header included.
    dump: String,
    /// Per file, in the reference leg's order.
    tallies: Vec<(&'static str, Tally)>,
    /// Vectors a mode could not express: file, index, why.
    skipped: Vec<(&'static str, usize, &'static str)>,
    /// Vectors run.
    total: u64,
    /// Fetches refused (the core parked on its `B .` sentinel): must be 0, so the sentinel's bytes reach no result.
    parked: u64,
}

fn run_all<V: CoreVariant>(dir: &Path, cap: usize, mode: Mode) -> Run {
    run_all_through::<V>(dir, cap, mode, false)
}

/// [`run_all`], through the decoded block cache when `cached`.
fn run_all_through<V: CoreVariant>(dir: &Path, cap: usize, mode: Mode, cached: bool) -> Run {
    let mut run = Run {
        dump: String::from("file\tindex\topcode\treason\tgot\twant\n"),
        tallies: vec![],
        skipped: vec![],
        total: 0,
        parked: 0,
    };
    let mut cpu: Arm7tdmi<V, SsBus> = Arm7tdmi::new();
    cpu.set_blocks(cached);
    for name in FILES {
        let tests = singlestep::file(dir, name, cap);
        let n = tests.len();
        let mut bus = SsBus {
            tests,
            cur: 0,
            cursor: 0,
            reason: Reason::Ok,
            fail_a: 0,
            fail_b: 0,
            image: None,
            big: mode != Mode::Le,
            cached,
        };
        let mut tally = Tally::default();
        for i in 0..n {
            match run_one(&mut cpu, &mut bus, i, mode) {
                Err(why) => {
                    tally.skipped += 1;
                    run.skipped.push((name, i, why));
                }
                Ok(o) => {
                    tally.ran += 1;
                    run.total += 1;
                    tally.norm_pc += u32::from(o.norm_pc);
                    if o.reason != Reason::Ok {
                        tally.failed += 1;
                        let opcode = bus.tests[i].opcode;
                        let _ = writeln!(
                            run.dump,
                            "{name}\t{i}\t{opcode:08X}\t{}\t{:08X}\t{:08X}",
                            o.reason.name(),
                            o.a,
                            o.b
                        );
                    }
                }
            }
        }
        run.tallies.push((name, tally));
    }
    run.parked = cpu.binding().n_fetch_sentinel;
    run
}

/// The reference leg's recorded per-file results: file → (ran, failed, normalised; `u32::MAX` where the reference
/// prints none) at the 90 k tier or at the full tier.
fn golden_counts(full: bool) -> BTreeMap<String, (u32, u32, u32)> {
    let mut m = BTreeMap::new();
    for line in REF_LEG_FILES.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        let n = |i: usize| f.get(i).and_then(|s| s.parse::<u32>().ok()).unwrap_or(u32::MAX);
        let v = if full { (n(5), n(6), n(7)) } else { (n(2), n(3), n(4)) };
        m.insert(f[0].to_owned(), v);
    }
    m
}

/// The dump as the reference test writes it on Windows (a text-mode `fopen`: CRLF), for the manifest's digests.
fn ref_bytes(dump: &str) -> Vec<u8> {
    dump.replace('\n', "\r\n").into_bytes()
}

/// The failing (file, index, reason) of a dump.
fn failing_ids(dump: &str) -> Vec<(String, usize, String)> {
    dump.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Some((f.first()?.to_string(), f.get(1)?.parse().ok()?, f.get(3)?.to_string()))
        })
        .collect()
}

/// `file index reason` rows (a header line first).
fn id_rows(text: &str) -> Vec<(String, usize, String)> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Some((f.first()?.to_string(), f.get(1)?.parse().ok()?, f.get(2)?.to_string()))
        })
        .collect()
}

/// The reference leg's failing (file, index, reason) at 90 k.
fn golden_failing_90k() -> Vec<(String, usize, String)> {
    id_rows(REF_LEG_90K_FAILING)
}

/// The reference leg's failing (file, index, reason) at the run's tier: none where the full tier's list is missing
/// ([`full_reference_ids`]).
fn reference_ids(full: bool) -> Option<Vec<(String, usize, String)>> {
    if full {
        full_reference_ids()
    } else {
        Some(golden_failing_90k())
    }
}

/// The comparison table: file, the reference's failures, ours, and the vector-set difference. Without the reference's
/// list (`ref_ids` none) the vectors are not compared, and a file some of whose vectors were skipped has no count to
/// meet.
fn table(
    run: &Run,
    ref_counts: &BTreeMap<String, (u32, u32, u32)>,
    ref_ids: Option<&[(String, usize, String)]>,
) -> (String, u32) {
    let ours = failing_ids(&run.dump);
    let skipped: std::collections::BTreeSet<(String, usize)> =
        run.skipped.iter().map(|(f, i, _)| ((*f).to_owned(), *i)).collect();
    let mut out = String::new();
    let mut bad = 0u32;
    let _ = writeln!(
        out,
        "{:<32} {:>8} {:>8} {:>8} {:>8} {:>8}  vector-set diff",
        "file", "ran", "ref fail", "ngfxe", "norm ref", "norm"
    );
    for (name, t) in &run.tallies {
        let (_, ref_fail, ref_norm) = ref_counts.get(*name).copied().unwrap_or((0, u32::MAX, u32::MAX));
        let theirs: Option<std::collections::BTreeSet<(usize, String)>> = ref_ids.map(|ids| {
            ids.iter()
                .filter(|(f, i, _)| f == name && !skipped.contains(&(f.clone(), *i)))
                .map(|(_, i, r)| (*i, r.clone()))
                .collect()
        });
        let mine: std::collections::BTreeSet<(usize, String)> = ours
            .iter()
            .filter(|(f, _, _)| f == name)
            .map(|(_, i, r)| (*i, r.clone()))
            .collect();
        let only = theirs
            .as_ref()
            .map(|theirs| (theirs.difference(&mine).count(), mine.difference(theirs).count()));
        let expect_fail = if t.skipped == 0 {
            Some(ref_fail)
        } else {
            theirs.as_ref().map(|theirs| theirs.len() as u32)
        };
        let same = only.is_none_or(|only| only == (0, 0))
            && expect_fail.is_none_or(|n| t.failed == n)
            && (t.skipped > 0 || ref_norm == u32::MAX || t.norm_pc == ref_norm);
        if !same {
            bad += 1;
        }
        let diff = match only {
            None => "not compared".to_owned(),
            Some((0, 0)) => "=".to_owned(),
            Some((only_ref, only_us)) => format!("ref only {only_ref}, ngfxe only {only_us}"),
        };
        let skip = if t.skipped > 0 {
            format!("  ({} skipped)", t.skipped)
        } else {
            String::new()
        };
        let ref_norm_s = if ref_norm == u32::MAX {
            "-".to_owned()
        } else {
            ref_norm.to_string()
        };
        let _ = writeln!(
            out,
            "{:<32} {:>8} {:>8} {:>8} {:>8} {:>8}  {diff}{skip}",
            name, t.ran, ref_fail, t.failed, ref_norm_s, t.norm_pc
        );
    }
    (out, bad)
}

fn check_mode<V: CoreVariant>(mode: Mode) {
    check_mode_through::<V>(mode, false);
}

/// [`check_mode`], through the decoded block cache when `cached`: the same results vector for vector.
fn check_mode_through<V: CoreVariant>(mode: Mode, cached: bool) {
    let through = if cached { " through the block cache" } else { "" };
    let Some(dir) = dataset(&format!("singlestep, the {} bus{through}", mode.name())) else {
        return;
    };
    let cap = cap();
    let full = cap == 0;
    let run = run_all_through::<V>(&dir, cap, mode, cached);
    let ref_counts = golden_counts(full);
    let ref_ids = reference_ids(full);
    let (tab, bad) = table(&run, &ref_counts, ref_ids.as_deref());
    let tier = if full {
        "all 2.25 M".to_owned()
    } else {
        format!("{cap} per file")
    };
    say(&format!(
        "SingleStepTests, the mGBA core, {} bus, {tier}: {} vectors run, {} fetch(es) refused",
        mode.name(),
        run.total,
        run.parked
    ));
    assert_eq!(
        run.parked,
        0,
        "{} bus: a vector's fetch was refused, so the sentinel's bytes could reach a result",
        mode.name()
    );
    say(&tab);
    // for a human, never read back
    if let Some(dir) = support::env("NGFXE_SINGLESTEP_DUMP") {
        let tag = mode.name().replace(' ', "-");
        let tier = if full { "full" } else { "90k" };
        support::write_text(&Path::new(&dir).join(format!("ngfxe-{tag}-{tier}.dump.tsv")), &run.dump);
    }
    assert_eq!(
        bad,
        0,
        "{} bus: the per-file results differ from the reference leg's",
        mode.name()
    );
    if mode == Mode::BeImage {
        let odd = run.skipped.iter().filter(|s| s.2 == "odd-halfword").count();
        let coll = run.skipped.iter().filter(|s| s.2 == "collision").count();
        say(&format!(
            "BE image: {odd} odd-halfword and {coll} collision vectors skipped"
        ));
        // every expressible vector's dump line (reason, got, want) equals the LE (reference leg) line
        let le = run_all::<Arm7tdmiLe>(&dir, cap, Mode::Le);
        let skipped: std::collections::BTreeSet<(&str, usize)> = run.skipped.iter().map(|(f, i, _)| (*f, *i)).collect();
        let keep = |l: &&str| {
            let f: Vec<&str> = l.split('\t').collect();
            !skipped.contains(&(f[0], f[1].parse().unwrap_or(usize::MAX)))
        };
        let le_lines: Vec<&str> = le.dump.lines().skip(1).filter(keep).collect();
        let img_lines: Vec<&str> = run.dump.lines().skip(1).collect();
        assert_eq!(img_lines, le_lines, "BE image: a dump line differs from the LE leg's");
        say(&format!(
            "BE image: {} failing lines equal the LE leg's",
            img_lines.len()
        ));
    } else if cap == 2000 || full {
        // the whole dump, byte for byte as the reference test writes it
        let digest = ngfxe_digest::sha256_hex(&ref_bytes(&run.dump)).to_string();
        let want = manifest_sha256(if full {
            "ref-leg-full.dump.tsv"
        } else {
            "ref-leg-90k.dump.tsv"
        });
        assert_eq!(
            digest,
            want,
            "{} bus: the dump differs from the reference leg's (got/want columns)",
            mode.name()
        );
        say(&format!(
            "{} bus: dump sha256 {digest} = the reference leg's (MANIFEST.tsv)",
            mode.name()
        ));
    }
}

/// The reference leg's failing ids at the full tier, from `<cache>/golden/singlestep/ref-leg-full-failing.tsv` checked
/// against the manifest; without that file the counts and the dump digest decide.
fn full_reference_ids() -> Option<Vec<(String, usize, String)>> {
    let cache = ngfxe_testkit::corpus::cache_root().ok()?;
    let path = cache.join("golden/singlestep/ref-leg-full-failing.tsv");
    let Ok(bytes) = ngfxe_testkit::files::read(&path) else {
        say(
            "(no <cache>/golden/singlestep/ref-leg-full-failing.tsv: the full tier compares counts and the dump digest)",
        );
        return None;
    };
    assert_eq!(
        ngfxe_digest::sha256_hex(&bytes).to_string(),
        manifest_sha256("ref-leg-full-failing.tsv"),
        "{} is not the file MANIFEST.tsv pins",
        path.display()
    );
    Some(id_rows(&String::from_utf8_lossy(&bytes)))
}

#[test]
fn le_bus_reproduces_the_c_leg() {
    check_mode::<Arm7tdmiLe>(Mode::Le);
}

#[test]
fn be_bus_reproduces_the_c_leg() {
    check_mode::<Arm7tdmiBe32>(Mode::Be);
}

#[test]
fn be_image_reproduces_the_c_leg_where_it_can_be_expressed() {
    check_mode::<Arm7tdmiBe32>(Mode::BeImage);
}

/// SingleStepTests through the decoded block cache. On the BE bus the opcode is the pipeline's word, not the window's,
/// so the table's decode runs; on the BE image the opcode is fetched from the image, so the block's decode runs.
#[test]
fn through_the_block_cache_as_without() {
    check_mode_through::<Arm7tdmiBe32>(Mode::Be, true);
    check_mode_through::<Arm7tdmiBe32>(Mode::BeImage, true);
}

/// Without the reference's list its counts decide, file by file; with one, the vectors too.
#[test]
fn a_missing_list_leaves_the_counts_to_decide() {
    let counts = BTreeMap::from([("arm_x".to_owned(), (10, 1, 0))]);
    let run = |failed: u32| Run {
        dump: String::from("file\tindex\topcode\treason\tgot\twant\narm_x\t3\t00000000\tgpr\t0\t1\n"),
        tallies: vec![(
            "arm_x",
            Tally {
                ran: 10,
                failed,
                ..Tally::default()
            },
        )],
        skipped: vec![],
        total: 10,
        parked: 0,
    };
    assert_eq!(table(&run(1), &counts, None).1, 0);
    assert_eq!(table(&run(2), &counts, None).1, 1);
    let ids = |i| [("arm_x".to_owned(), i, "gpr".to_owned())];
    assert_eq!(table(&run(1), &counts, Some(&ids(3))).1, 0);
    assert_eq!(table(&run(1), &counts, Some(&ids(4))).1, 1);
    assert_eq!(table(&run(1), &counts, Some(&[])).1, 1);
}

/// The recorded files agree with each other and with the recorded counts.
#[test]
fn reference_is_self_consistent() {
    let ids = golden_failing_90k();
    let counts = golden_counts(false);
    let mut per: BTreeMap<String, u32> = BTreeMap::new();
    for (f, _, _) in &ids {
        *per.entry(f.clone()).or_default() += 1;
    }
    for (f, (_, failed, _)) in &counts {
        assert_eq!(per.get(f).copied().unwrap_or(0), *failed, "{f}");
    }
    assert_eq!(ids.len(), 5279);
    let full_failed: u32 = golden_counts(true).values().map(|v| v.1).sum();
    assert_eq!(full_failed, 130_867);
}

// ---------------------------------------------------------------------------------------------------------------
// the architecture core (`ngfxe_cpu_arm::Arm`): the same vectors, the LE leg's transactions, the same comparison

/// The architecture core's bus: it fetches each instruction as it executes it, so every fetch reads the vector's
/// opcode; the data transactions are the LE leg's ([`SsBus`]'s matcher).
struct ArchBus {
    ss: SsBus,
}

impl ArmBus for ArchBus {
    fn fetch_region(&mut self, _pa: u32) -> Option<FetchRegion> {
        Some(FetchRegion {
            base: 0,
            mask: u32::MAX,
            id: 0,
            waits: WaitStates::ZERO,
        })
    }

    fn fetch32(&mut self, _id: u32, _off: u32) -> [u8; 4] {
        self.ss.test().opcode.to_le_bytes()
    }

    fn fetch16(&mut self, _id: u32, _off: u32) -> [u8; 2] {
        (self.ss.test().opcode as u16).to_le_bytes()
    }

    fn read32(&mut self, pa: u32, ctx: &Origin) -> Data {
        ArmBus::read32(&mut self.ss, pa, ctx)
    }

    fn read16(&mut self, pa: u32, ctx: &Origin) -> Data {
        ArmBus::read16(&mut self.ss, pa, ctx)
    }

    fn read8(&mut self, pa: u32, ctx: &Origin) -> Data {
        ArmBus::read8(&mut self.ss, pa, ctx)
    }

    fn write32(&mut self, pa: u32, value: u32, ctx: &Origin) -> Ack {
        ArmBus::write32(&mut self.ss, pa, value, ctx)
    }

    fn write16(&mut self, pa: u32, value: u16, ctx: &Origin) -> Ack {
        ArmBus::write16(&mut self.ss, pa, value, ctx)
    }

    fn write8(&mut self, pa: u32, value: u8, ctx: &Origin) -> Ack {
        ArmBus::write8(&mut self.ss, pa, value, ctx)
    }
}

impl ngfxe_emu_core::StepCrossing for ArchBus {}

/// The dataset's state into the architecture core: the banks as the mGBA core's leg lays them, r15 the
/// instruction's address (the dataset's R15 less two widths).
fn arch_load<V: CoreVariant>(cpu: &mut Arm<V, ArchBus>, v: &[u32; STATE_WORDS]) {
    let cpsr = v[V_CPSR];
    let bank = bank_of(cpsr);
    let thumb = cpsr & 0x20 != 0;
    let r = cpu.regs_mut();
    r.r[..8].copy_from_slice(&v[..8]);
    for i in 0..5 {
        r.banked[0][2 + i] = v[8 + i];
        r.banked[1][2 + i] = v[V_R_FIQ + i];
        r.r[8 + i] = if bank == 1 { v[V_R_FIQ + i] } else { v[8 + i] };
    }
    for i in 0..6 {
        let idx = bank_index(i);
        r.banked[i][0] = v[idx];
        r.banked[i][1] = v[idx + 1];
        r.banked_spsr[i] = spsr_index(i).map_or(0, |s| v[s]);
    }
    r.r[13] = r.banked[bank][0];
    r.r[14] = r.banked[bank][1];
    r.cpsr = cpsr;
    r.spsr = r.banked_spsr[bank];
    r.bank_mode = cpsr & 0x1F;
    r.r[15] = v[15].wrapping_sub(if thumb { 4 } else { 8 });
}

/// The architecture core's state in the dataset's layout: R15 the next instruction + two widths.
fn arch_save<V: CoreVariant>(cpu: &Arm<V, ArchBus>) -> ([u32; 31], [u32; 5]) {
    let r = cpu.regs();
    let bank = bank_of(r.cpsr);
    let mut out = [0u32; 31];
    let mut spsr = [0u32; 5];
    out[..8].copy_from_slice(&r.r[..8]);
    for i in 0..5 {
        out[8 + i] = if bank == 1 { r.banked[0][2 + i] } else { r.r[8 + i] };
        out[V_R_FIQ + i] = if bank == 1 { r.r[8 + i] } else { r.banked[1][2 + i] };
    }
    for i in 0..6 {
        let idx = bank_index(i);
        let live = i == bank;
        out[idx] = if live { r.r[13] } else { r.banked[i][0] };
        out[idx + 1] = if live { r.r[14] } else { r.banked[i][1] };
        if let Some(s) = spsr_index(i) {
            spsr[s - V_SPSR] = if live { r.spsr } else { r.banked_spsr[i] };
        }
    }
    out[15] = r.r[15].wrapping_add(if r.cpsr & 0x20 != 0 { 4 } else { 8 });
    (out, spsr)
}

/// One vector on the architecture core, compared as [`run_one`] compares the mGBA core's.
fn arch_run_one<V: CoreVariant>(cpu: &mut Arm<V, ArchBus>, bus: &mut ArchBus, i: usize) -> Outcome {
    let ss = &mut bus.ss;
    ss.cur = i;
    ss.cursor = 0;
    ss.reason = Reason::Ok;
    ss.fail_a = 0;
    ss.fail_b = 0;
    let initial = ss.tests[i].initial;
    arch_load(cpu, &initial);
    cpu.step(bus);
    let ss = &mut bus.ss;
    if ss.reason == Reason::Ok {
        let n = ss.test().txn.len();
        while ss.cursor < n && ss.test().txn[ss.cursor].kind == 0 {
            ss.cursor += 1;
        }
        if ss.cursor < n {
            let x = ss.test().txn[ss.cursor];
            ss.flag(Reason::TxnLeft, x.addr, x.kind);
        }
    }
    if ss.reason != Reason::Ok {
        return Outcome {
            reason: ss.reason,
            a: ss.fail_a,
            b: ss.fail_b,
            norm_pc: false,
        };
    }
    let w = ss.tests[i].fin;
    let (got, got_spsr) = arch_save(cpu);
    compare(&got, &got_spsr, cpu.cpsr(), &w)
}

/// A final state against the vector's, in the reference test's order.
fn compare(got: &[u32; 31], got_spsr: &[u32; 5], cpsr: u32, w: &[u32; STATE_WORDS]) -> Outcome {
    let out = |reason, a, b, norm_pc| Outcome { reason, a, b, norm_pc };
    for k in 0..15 {
        if got[k] != w[k] {
            return out(Reason::Gpr, got[k], w[k], false);
        }
    }
    let mut norm_pc = false;
    if got[15] != w[15] {
        let keep = !(if w[V_CPSR] & 0x20 != 0 { 1u32 } else { 3 });
        if (got[15] ^ w[15]) & keep != 0 {
            return out(Reason::Pc, got[15], w[15], false);
        }
        norm_pc = true;
    }
    if cpsr != w[V_CPSR] {
        return out(Reason::Cpsr, cpsr, w[V_CPSR], norm_pc);
    }
    for k in V_R_FIQ..V_CPSR {
        if got[k] != w[k] {
            return out(Reason::Banked, got[k], w[k], norm_pc);
        }
    }
    let live = spsr_index(bank_of(w[V_CPSR]));
    for k in 0..5 {
        if got_spsr[k] != w[V_SPSR + k] {
            let reason = if live == Some(V_SPSR + k) {
                Reason::Spsr
            } else {
                Reason::Banked
            };
            return out(reason, got_spsr[k], w[V_SPSR + k], norm_pc);
        }
    }
    out(Reason::Ok, 0, 0, norm_pc)
}

/// The 45 files on the architecture core of variant `V`, as [`run_all`] runs them.
fn arch_run_all<V: CoreVariant>(dir: &Path, cap: usize) -> Run {
    let mut run = Run {
        dump: String::from("file\tindex\topcode\treason\tgot\twant\n"),
        tallies: vec![],
        skipped: vec![],
        total: 0,
        parked: 0,
    };
    let mut cpu: Arm<V, ArchBus> = Arm::new();
    for name in FILES {
        let tests = singlestep::file(dir, name, cap);
        let n = tests.len();
        let mut bus = ArchBus {
            ss: SsBus {
                tests,
                cur: 0,
                cursor: 0,
                reason: Reason::Ok,
                fail_a: 0,
                fail_b: 0,
                image: None,
                big: false,
                cached: false,
            },
        };
        let mut tally = Tally::default();
        for i in 0..n {
            let o = arch_run_one(&mut cpu, &mut bus, i);
            tally.ran += 1;
            run.total += 1;
            tally.norm_pc += u32::from(o.norm_pc);
            if o.reason != Reason::Ok {
                tally.failed += 1;
                let opcode = bus.ss.tests[i].opcode;
                let _ = writeln!(
                    run.dump,
                    "{name}\t{i}\t{opcode:08x}\t{}\t{:08x}\t{:08x}",
                    o.reason.name(),
                    o.a,
                    o.b
                );
            }
        }
        run.tallies.push((name, tally));
    }
    run
}

/// The architecture core against the reference leg, file by file: vectors both fail, only it fails, only the
/// reference leg fails.
fn arch_report(run: &Run, full: bool) -> String {
    let ours = failing_ids(&run.dump);
    let theirs = reference_ids(full).unwrap_or_default();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<32} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "file", "ran", "arch", "mGBA", "both", "arch only"
    );
    for (name, t) in &run.tallies {
        let mine: std::collections::BTreeSet<usize> =
            ours.iter().filter(|(f, _, _)| f == name).map(|(_, i, _)| *i).collect();
        let refs: std::collections::BTreeSet<usize> = theirs
            .iter()
            .filter(|(f, _, _)| f == name)
            .map(|(_, i, _)| *i)
            .collect();
        if mine.is_empty() && refs.is_empty() {
            continue;
        }
        let both = mine.intersection(&refs).count();
        let _ = writeln!(
            out,
            "{:<32} {:>8} {:>8} {:>8} {:>8} {:>8}",
            name,
            t.ran,
            mine.len(),
            refs.len(),
            both,
            mine.len() - both
        );
    }
    out
}

/// The architecture core's per-file vectors run and failed, at 90 k and at 2.25 M.
const ARCH_FILES: &str = include_str!("golden/singlestep/arch-files.tsv");
/// The digests of its failing vectors at each tier.
const ARCH_DIGESTS: &str = include_str!("golden/singlestep/arch-digests.tsv");

/// A vector the architecture core fails and the mGBA core passes, when it is one of the architecture core's listed
/// differences. Each is an UNPREDICTABLE form where the core follows the architecture, not the ARM7TDMI's pipeline.
fn arch_difference(file: &str, opcode: u32, reason: &str, got: u32, want: u32) -> Option<&'static str> {
    match (file, reason) {
        ("arm_mrs", "r15") if (opcode >> 12) & 0xF == 15 => Some("MRS to r15: a branch to the PSR's value"),
        ("arm_msr_reg", "r15") if opcode & (1 << 16) != 0 => {
            Some("MSR to the CPSR's control field changing T: the next instruction in the new state")
        }
        ("arm_mul_mla", "cpsr") if got ^ want == 1 << 29 => Some("MULS/MLAS leave C as it was"),
        _ => None,
    }
}

/// The failing vectors of a dump as `file index reason` lines, sorted, and their SHA-256.
fn arch_digest(dump: &str) -> String {
    let mut lines: Vec<String> = dump
        .lines()
        .skip(1)
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            format!("{}\t{}\t{}\n", f[0], f[1], f[3])
        })
        .collect();
    lines.sort();
    ngfxe_digest::sha256_hex(lines.concat().as_bytes()).to_string()
}

/// SingleStepTests on the architecture core (ARMv4T, no MMU, no coprocessor), held to its recorded results. Every
/// vector it fails that the mGBA core passes is a listed difference ([`arch_difference`]); mGBA's quirks it does not
/// have are counted. The TI925T variant differs only on the coprocessor file's `p15` vectors (its CP15 answers them; no
/// MMU is on at its reset).
#[test]
fn arch_core_singlestep() {
    let Some(dir) = dataset("singlestep::arch_core_singlestep") else {
        return;
    };
    let cap = cap();
    let full = cap == 0;
    let run = arch_run_all::<Arm7tdmiLe>(&dir, cap);
    say(&format!(
        "SingleStepTests, the architecture core (no MMU, no coprocessor), LE bus: {} vectors run",
        run.total
    ));
    say(&arch_report(&run, full));
    if let Some(d) = support::env("NGFXE_SINGLESTEP_DUMP") {
        let tier = if full { "full" } else { "90k" };
        support::write_text(&Path::new(&d).join(format!("ngfxe-arch-{tier}.dump.tsv")), &run.dump);
    }
    // the per-file results and the failing vectors as recorded, at the two tiers
    if cap == 2000 || full {
        for line in ARCH_FILES.lines().skip(1) {
            let f: Vec<&str> = line.split('\t').collect();
            let (ran, failed) = if full { (f[3], f[4]) } else { (f[1], f[2]) };
            let t = run
                .tallies
                .iter()
                .find(|(n, _)| *n == f[0])
                .map(|(_, t)| t.clone())
                .unwrap_or_default();
            assert_eq!(
                (t.ran.to_string(), t.failed.to_string()),
                (ran.to_owned(), failed.to_owned()),
                "{}",
                f[0]
            );
        }
        let tier = if full { "full" } else { "90k" };
        let want = ARCH_DIGESTS
            .lines()
            .map(|l| l.split('\t').collect::<Vec<_>>())
            .find(|f| f[0] == tier)
            .map(|f| f[1].to_owned())
            .unwrap_or_default();
        assert_eq!(arch_digest(&run.dump), want, "the failing vectors at {tier}");
    }
    // every vector it alone fails is a listed difference
    if let Some(theirs) = reference_ids(full) {
        let refs: std::collections::BTreeSet<(String, usize)> =
            theirs.iter().map(|(f, i, _)| (f.clone(), *i)).collect();
        let mut by: BTreeMap<&str, u32> = BTreeMap::new();
        let mut mine = std::collections::BTreeSet::new();
        for l in run.dump.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            let i: usize = f[1].parse().unwrap();
            mine.insert((f[0].to_owned(), i));
            if refs.contains(&(f[0].to_owned(), i)) {
                continue;
            }
            let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
            let why = arch_difference(f[0], hex(f[2]), f[3], hex(f[4]), hex(f[5]))
                .unwrap_or_else(|| panic!("{l}: the architecture core fails it, the mGBA core does not"));
            *by.entry(why).or_default() += 1;
        }
        let quirks = refs.difference(&mine).count();
        let mut out = String::from("the architecture core's differences from the mGBA core (vectors):\n");
        for (why, n) in &by {
            let _ = writeln!(out, "  {n:>6}  {why}");
        }
        let _ = writeln!(
            out,
            "  {quirks:>6}  the reference leg's failures it passes (mGBA's quirks)"
        );
        say(&out);
    }
    // the TI925T variant: the same, but the p15 vectors
    let ti = arch_run_all::<Ti925tLe>(&dir, cap);
    let a: std::collections::BTreeSet<&str> = run.dump.lines().skip(1).collect();
    let b: std::collections::BTreeSet<&str> = ti.dump.lines().skip(1).collect();
    let mut p15 = 0;
    for l in a.symmetric_difference(&b) {
        let f: Vec<&str> = l.split('\t').collect();
        let op = u32::from_str_radix(f[2], 16).unwrap();
        assert!(
            f[0] == "arm_mcr_mrc" && (op >> 8) & 0xF == 15,
            "{l}: the TI925T variant differs off p15"
        );
        p15 += 1;
    }
    say(&format!(
        "the TI925T variant: {p15} line(s) of p15 vectors differ, nothing else"
    ));
}
