// SPDX-License-Identifier: MPL-2.0

//! The harness: a vector is assembled at its program address, loaded into the bare harness ([`BareBus`]), run in the
//! revision-2 page model ([`Config::rev2`], the manuals' machine: `XARn = ARnH:ARn`, revision 2's status layout and MMR
//! map) and compared field by field.
//!
//! The state before is a fixed baseline \[S\] ([`baseline`]), then the vector's chosen state, then TI's before column.
//! The baseline's dual 16-bit stacks with the slow return are the default (SPRU374G's CALL page; SPRU371F Table 4-2),
//! so a data-stack example moves SP alone. An example that depends on a mode bit it does not list gets the bit its own
//! values need, as chosen state \[D\] (`XCC`'s `ADD *AR2+, AC0` gives `00 0000 EF0Ch` only with SXMD = 0); elsewhere
//! the baseline's 0 stands, and C54CM = 0 is the native mode TI's examples are written in.
//!
//! The run takes bundles until the pc leaves the example's code, at most [`MAX_BUNDLES`]. The comparison checks every
//! row of TI's after column (`*ARn` at the address the pointer held before the run). Unlisted registers and data words
//! must not change, except the flags an instruction may set unlisted (ACOV0–ACOV3, CARRY, TC1, TC2) and BRS1 with BRC1
//! (a load of BRC1 loads BRS1, SPRU371F Table 2-2 note 3); unlisted ports must not be written; an unlisted pc must
//! end at the code's end.
//!
//! A run that stops at a row no unit implements, an operand form the address engine lacks, or bytes the Lead3's rows
//! list as a stop (`ngfxe-isa-c55x`'s `L3-XAR`: `Unknown::Listed`) is `not implemented`. The revision-2 page model
//! decodes with `Rows::Rev2`, so a core in it never reports that last one.

use std::collections::BTreeMap;

use ngfxe_cpu_c55x::regs::AC_MASK;
use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Regs, StackMode, Step, Stop};
use ngfxe_emu_core::{IrqInputs, Origin};
use ngfxe_isa_c55x::decode::Unknown;
use ngfxe_isa_c55x::table::ROWS;

use super::asm::{self, Ctx};
use super::{L, Ptr, Vector};
use super::{rev2, units};

/// Where an example's code goes when its table gives no PC: program byte `01F000h` (data word `0F800h`), above every
/// address an example touches.
pub const CODE: u32 = 0x01_F000;

/// The most bundles a run takes (the longest example is `RPTCC`'s eight repetitions).
pub const MAX_BUNDLES: usize = 64;

/// A vector's verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every compared field is right.
    Pass,
    /// The named differences, or the stop the run met.
    Fail(Vec<String>),
    /// The run stopped at a row or operand form no unit implements.
    NotImplemented {
        /// The unit it falls to ([`crate::worked::units`]).
        unit: &'static str,
        /// What.
        what: String,
    },
    /// TI's text did not assemble.
    NotAssembled(String),
}

/// What one run found.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// The verdict.
    pub verdict: Verdict,
    /// The rows the vector assembled to (in [`ROWS`]).
    pub rows: Vec<usize>,
    /// The unit the vector counts under: its first instruction's (the page's) owner, or the unit the row falls to when
    /// none owns it; for `not implemented`, the unit the stop names.
    pub unit: &'static str,
    /// Bundles run.
    pub bundles: usize,
}

// ---- the recording bus ---------------------------------------------------------------------------------------------

/// The bare harness, recording the data words (with their first value) and ports the run writes.
struct Rec {
    inner: BareBus,
    written: BTreeMap<u32, u16>,
    ports: BTreeMap<u16, u16>,
    armed: bool,
}

impl C55xBus for Rec {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.armed && !self.written.contains_key(&word) {
            let old = self.inner.word(word).unwrap_or(0);
            self.written.insert(word, old);
        }
        self.inner.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.armed {
            self.ports.insert(port, value);
        }
        self.inner.io_write(port, value, at)
    }
    fn irq_inputs(&mut self) -> Option<IrqInputs> {
        None
    }
}

impl ngfxe_emu_core::StepCrossing for Rec {}

// ---- the state -----------------------------------------------------------------------------------------------------

/// The baseline: every register 0, the read-only reserved status bits at their fixed value, the dual stacks with the
/// slow return.
fn baseline() -> Regs {
    let mut r = Regs::zero();
    r.st = rev2::FIXED;
    r.stack = StackMode::DualSlow;
    r
}

/// Where revision 2 puts the status bit `name` (SPRU371F Figure 2-16).
fn place(name: &str) -> (u8, u8) {
    rev2::bit(name).unwrap_or_else(|| panic!("{name} is no status bit of revision 2"))
}

/// Status register `i`'s bits a write can change (the read-only reserved ones masked).
fn st_mask(i: u8) -> u16 {
    !rev2::READ_ONLY[usize::from(i)]
}

fn set_reg(r: &mut Regs, l: L, v: u64) {
    let w = v as u16;
    match l {
        L::Ac(n) => r.ac[usize::from(n)] = v & AC_MASK,
        L::T(n) => r.t[usize::from(n)] = w,
        L::Ar(n) => r.ar[usize::from(n)] = w,
        L::Xar(n) => {
            r.ar[usize::from(n)] = w;
            r.arh[usize::from(n)] = ((v >> 16) & 0x7F) as u8;
        }
        L::Cdp => r.cdp = w,
        L::Sp => r.sp = w,
        L::Ssp => r.ssp = w,
        L::Dp => r.dp = w,
        L::Dph => r.dph = (v & 0x7F) as u8,
        L::Sph => r.sph = (v & 0x7F) as u8,
        L::Pdp => r.pdp = w & 0x1FF,
        L::Bk(n) => r.bk[usize::from(n)] = w,
        L::Bsa(n) => r.bsa[usize::from(n)] = w,
        L::Brc(n) => r.brc[usize::from(n)] = w,
        L::Brs1 => r.brs1 = w,
        L::Csr => r.csr = w,
        L::Rptc => r.rptc = w,
        L::Trn(n) => r.trn[usize::from(n)] = w,
        L::St(i) => {
            let keep = rev2::READ_ONLY[usize::from(i)];
            let v = (w & !keep) | (r.status(i) & keep);
            if i == 0 {
                r.set_st0(v);
            } else {
                r.st[usize::from(i)] = v;
            }
        }
        L::Bit(m) => {
            let (reg, bit) = place(m);
            r.put_status_bit(reg, bit, v != 0);
        }
        L::Pc | L::Mem(_) | L::At(_) | L::Io(_) => {}
    }
}

fn get_reg(r: &Regs, l: L) -> u64 {
    match l {
        L::Ac(n) => r.ac[usize::from(n)],
        L::T(n) => u64::from(r.t[usize::from(n)]),
        L::Ar(n) => u64::from(r.ar[usize::from(n)]),
        L::Xar(n) => u64::from(r.arh[usize::from(n)]) << 16 | u64::from(r.ar[usize::from(n)]),
        L::Cdp => u64::from(r.cdp),
        L::Sp => u64::from(r.sp),
        L::Ssp => u64::from(r.ssp),
        L::Dp => u64::from(r.dp),
        L::Dph => u64::from(r.dph),
        L::Sph => u64::from(r.sph),
        L::Pdp => u64::from(r.pdp),
        L::Bk(n) => u64::from(r.bk[usize::from(n)]),
        L::Bsa(n) => u64::from(r.bsa[usize::from(n)]),
        L::Brc(n) => u64::from(r.brc[usize::from(n)]),
        L::Brs1 => u64::from(r.brs1),
        L::Csr => u64::from(r.csr),
        L::Rptc => u64::from(r.rptc),
        L::Trn(n) => u64::from(r.trn[usize::from(n)]),
        L::Pc => u64::from(r.pc),
        L::St(i) => u64::from(r.status(i) & st_mask(i)),
        L::Bit(m) => {
            let (reg, bit) = place(m);
            u64::from(r.status(reg) >> bit & 1)
        }
        L::Mem(_) | L::At(_) | L::Io(_) => 0,
    }
}

/// The data word a pointer addresses in `r` (revision 2: the pointer's own high part).
fn target(r: &Regs, p: Ptr) -> u32 {
    match p {
        Ptr::Ar(n) => u32::from(r.arh[usize::from(n)]) << 16 | u32::from(r.ar[usize::from(n)]),
        Ptr::Cdp => u32::from(r.cdph) << 16 | u32::from(r.cdp),
    }
}

/// A value as TI's tables print it.
fn show(l: L, v: u64) -> String {
    match l {
        L::Ac(_) => format!("{:02X} {:04X} {:04X}", v >> 32 & 0xFF, v >> 16 & 0xFFFF, v & 0xFFFF),
        L::Xar(_) => format!("{:02X} {:04X}", v >> 16 & 0x7F, v & 0xFFFF),
        L::Pc => format!("{v:06X}"),
        L::Bit(_) => format!("{v}"),
        _ => format!("{v:04X}"),
    }
}

fn name(l: L) -> String {
    match l {
        L::Ac(n) => format!("AC{n}"),
        L::T(n) => format!("T{n}"),
        L::Ar(n) => format!("AR{n}"),
        L::Xar(n) => format!("XAR{n}"),
        L::Bk(n) => ["BK03", "BK47", "BKC"][usize::from(n)].to_owned(),
        L::Bsa(n) => ["BSA01", "BSA23", "BSA45", "BSA67", "BSAC"][usize::from(n)].to_owned(),
        L::Brc(n) => format!("BRC{n}"),
        L::Trn(n) => format!("TRN{n}"),
        L::St(i) => format!("ST{i}_55"),
        L::Bit(m) => m.to_owned(),
        L::Mem(a) => format!("data word {a:06X}h"),
        L::At(Ptr::Ar(n)) => format!("*AR{n}"),
        L::At(Ptr::Cdp) => String::from("*CDP"),
        L::Io(p) => format!("port {p:04X}h"),
        other => format!("{other:?}").to_ascii_uppercase(),
    }
}

/// Every register the unchanged check covers: its name, its value.
fn fields(r: &Regs) -> Vec<(String, u64)> {
    let mut f = Vec::new();
    for n in 0..4 {
        f.push((format!("AC{n}"), r.ac[n]));
        f.push((format!("T{n}"), u64::from(r.t[n])));
    }
    for n in 0..8 {
        f.push((format!("AR{n}"), u64::from(r.ar[n])));
        f.push((format!("AR{n}H"), u64::from(r.arh[n])));
    }
    let one = |n: &str, v: u64| (n.to_owned(), v);
    f.extend([
        one("CDP", u64::from(r.cdp)),
        one("CDPH", u64::from(r.cdph)),
        one("DP", u64::from(r.dp)),
        one("DPH", u64::from(r.dph)),
        one("PDP", u64::from(r.pdp)),
        one("SP", u64::from(r.sp)),
        one("SSP", u64::from(r.ssp)),
        one("SPH", u64::from(r.sph)),
        one("BK03", u64::from(r.bk[0])),
        one("BK47", u64::from(r.bk[1])),
        one("BKC", u64::from(r.bk[2])),
        one("BSA01", u64::from(r.bsa[0])),
        one("BSA23", u64::from(r.bsa[1])),
        one("BSA45", u64::from(r.bsa[2])),
        one("BSA67", u64::from(r.bsa[3])),
        one("BSAC", u64::from(r.bsa[4])),
        one("TRN0", u64::from(r.trn[0])),
        one("TRN1", u64::from(r.trn[1])),
        one("BRC0", u64::from(r.brc[0])),
        one("BRC1", u64::from(r.brc[1])),
        one("BRS1", u64::from(r.brs1)),
        one("RSA0", u64::from(r.rsa[0])),
        one("RSA1", u64::from(r.rsa[1])),
        one("REA0", u64::from(r.rea[0])),
        one("REA1", u64::from(r.rea[1])),
        one("CSR", u64::from(r.csr)),
        one("RPTC", u64::from(r.rptc)),
        one("IER0", u64::from(r.ier[0])),
        one("IER1", u64::from(r.ier[1])),
        one("IFR0", u64::from(r.ifr[0])),
        one("IFR1", u64::from(r.ifr[1])),
        one("DBIER0", u64::from(r.dbier[0])),
        one("DBIER1", u64::from(r.dbier[1])),
        one("IVPD", u64::from(r.ivpd)),
        one("IVPH", u64::from(r.ivph)),
        one("RETA", u64::from(r.reta)),
        one("CFCT", u64::from(r.cfct)),
        one("XPC", u64::from(r.xpc)),
        one("MMR37", u64::from(r.mmr37)),
    ]);
    f
}

/// The fields of [`fields`] a listed location covers.
fn covers(l: L) -> Vec<String> {
    match l {
        L::Xar(n) => vec![format!("AR{n}"), format!("AR{n}H")],
        L::Brc(1) => vec![String::from("BRC1"), String::from("BRS1")],
        L::St(0) => vec![String::from("DP")],
        L::St(_) | L::Bit(_) | L::Pc | L::Mem(_) | L::At(_) | L::Io(_) => Vec::new(),
        other => vec![name(other)],
    }
}

// ---- a run ---------------------------------------------------------------------------------------------------------

/// Where a vector's code sits: its table's PC, or [`CODE`].
#[must_use]
pub fn code_at(v: &Vector) -> u32 {
    v.rows.iter().find(|r| r.0 == L::Pc).map_or(CODE, |r| r.1 as u32)
}

/// Assembles `v` at its address.
///
/// # Errors
/// The assembler's reason.
pub fn assemble(v: &Vector) -> Result<Vec<asm::Insn>, String> {
    asm::assemble(v.text(), code_at(v), v.form, v.fields, &Ctx { symbols: v.labels })
}

/// Runs `v` and judges it.
#[must_use]
pub fn run(v: &Vector) -> Outcome {
    run_faulted(v, 0)
}

/// As [`run`], with the planted defects `faults` (a [`ngfxe_cpu_c55x::fault::Faults`] set) switched on under the
/// crate's `faults` feature; without the feature the set is ignored.
#[must_use]
pub fn run_faulted(v: &Vector, faults: u32) -> Outcome {
    let at = code_at(v);
    let insns = match assemble(v) {
        Ok(i) => i,
        Err(e) => {
            return Outcome {
                verdict: Verdict::NotAssembled(e),
                rows: Vec::new(),
                unit: "assembler",
                bundles: 0,
            };
        }
    };
    let rows: Vec<usize> = insns.iter().map(|i| i.row).collect();
    let code: Vec<u8> = insns.iter().flat_map(|i| i.bytes.iter().copied()).collect();
    let end = at + code.len() as u32;

    // the state before: the baseline, the chosen state, TI's before column
    let mut r = baseline();
    for &(l, v) in v.chosen {
        set_reg(&mut r, l, v);
    }
    for &(l, b, _) in v.rows {
        set_reg(&mut r, l, b);
    }
    r.pc = at;

    // the memory: page 0, the code's page, every page a row names
    let mut mem: Vec<(u32, u16)> = Vec::new();
    let mut ports: Vec<(u16, u16)> = Vec::new();
    let pre = v.chosen.iter().copied().chain(v.rows.iter().map(|&(l, b, _)| (l, b)));
    for (l, b) in pre {
        match l {
            L::Mem(a) => mem.push((a, b as u16)),
            L::At(p) => mem.push((target(&r, p), b as u16)),
            L::Io(p) => ports.push((p, b as u16)),
            _ => {}
        }
    }
    let mut pages: Vec<u32> = vec![0, at >> 17];
    pages.extend(mem.iter().map(|&(a, _)| a >> 16));
    for &(l, _) in v.derived {
        if let L::Mem(a) = l {
            pages.push(a >> 16);
        }
    }
    pages.sort_unstable();
    pages.dedup();
    let mut bus = BareBus::new();
    for &p in &pages {
        bus.map_ram("page", p << 17, 0x2_0000);
    }
    // a listed word inside the code's bytes would be the example's mistake or ours: refuse it
    if mem.iter().any(|&(w, _)| (w << 1) + 1 >= at && w << 1 < end) {
        return Outcome {
            verdict: Verdict::Fail(vec![format!(
                "the harness: the code at {at:06X}h overlaps a listed word"
            )]),
            rows,
            unit: "harness",
            bundles: 0,
        };
    }
    bus.load(at, &code);
    let mut bus = Rec {
        inner: bus,
        written: BTreeMap::new(),
        ports: BTreeMap::new(),
        armed: false,
    };
    let mut c: Lead3<Rec> = Lead3::new(Config::rev2());
    #[cfg(feature = "faults")]
    c.set_faults(ngfxe_cpu_c55x::fault::Faults(faults));
    #[cfg(not(feature = "faults"))]
    let _ = faults;
    c.force_pc(at);
    *c.regs_mut() = r;
    for &(w, val) in &mem {
        if let Err(s) = c.poke(&mut bus, w, val) {
            return Outcome {
                verdict: Verdict::Fail(vec![format!("the harness: cannot set data word {w:06X}h: {s}")]),
                rows,
                unit: "harness",
                bundles: 0,
            };
        }
    }
    for &(p, val) in &ports {
        let _ = bus.inner.io_write(p, val, Origin { pc: at, lr: 0, mode: 0 });
    }
    let before = *c.regs();
    bus.armed = true;

    // the unit the vector counts under
    let first = rows[0];
    let unit_of = |c: &Lead3<Rec>, row: usize| c.table().owner(row as u16).unwrap_or_else(|| units::prospective(row));
    let unit = unit_of(&c, first);

    // the run
    let mut bundles = 0;
    loop {
        let pc = c.regs().pc;
        if pc < at || pc >= end {
            break;
        }
        if bundles == MAX_BUNDLES {
            return Outcome {
                verdict: Verdict::Fail(vec![format!(
                    "the run did not leave the example's code in {MAX_BUNDLES} bundles (pc {pc:06X}h)"
                )]),
                rows,
                unit,
                bundles,
            };
        }
        match c.step(&mut bus) {
            Step::Ran => bundles += 1,
            Step::Idle => {
                return Outcome {
                    verdict: Verdict::Fail(vec![String::from("the core idles")]),
                    rows,
                    unit,
                    bundles,
                };
            }
            Step::Stopped => {
                let rep = c.take_stop().expect("a stopped core has a report");
                let (verdict, u) = match rep.stop {
                    Stop::Unimplemented(row) => (
                        Verdict::NotImplemented {
                            unit: units::prospective(usize::from(row)),
                            what: format!("row {row}, {}", ROWS[usize::from(row)].syntax),
                        },
                        units::prospective(usize::from(row)),
                    ),
                    Stop::Operand(what) => (
                        Verdict::NotImplemented {
                            unit: units::ADDRESS,
                            what: format!("the operand form: {what}"),
                        },
                        units::ADDRESS,
                    ),
                    Stop::Unknown(Unknown::Listed(_, row)) => (
                        Verdict::NotImplemented {
                            unit: units::DECODER,
                            what: format!(
                                "the decoder reads row {row}'s bytes as a Lead3 stop row ({}); revision 2 defines it",
                                ROWS[usize::from(row)].syntax
                            ),
                        },
                        units::DECODER,
                    ),
                    _ => (Verdict::Fail(vec![format!("the run stopped: {rep}")]), unit),
                };
                return Outcome {
                    verdict,
                    rows,
                    unit: u,
                    bundles,
                };
            }
        }
    }

    // the comparison
    let after = *c.regs();
    let mut diffs = Vec::new();
    let want = v.rows.iter().map(|&(l, _, a)| (l, a)).chain(v.derived.iter().copied());
    let mut listed_words: Vec<u32> = Vec::new();
    for (l, w) in want {
        let got = match l {
            L::Mem(a) => {
                listed_words.push(a);
                u64::from(c.peek(&mut bus, a).unwrap_or(0xDEAD))
            }
            L::At(p) => {
                let a = target(&before, p);
                listed_words.push(a);
                u64::from(c.peek(&mut bus, a).unwrap_or(0xDEAD))
            }
            L::Io(p) => u64::from(bus.inner.ports().get(&p).map_or(0, |x| x.value)),
            L::St(i) => {
                let m = u64::from(st_mask(i));
                if get_reg(&after, l) != w & m {
                    diffs.push(format!(
                        "{}: expected {}, got {}",
                        name(l),
                        show(l, w & m),
                        show(l, get_reg(&after, l))
                    ));
                }
                continue;
            }
            _ => get_reg(&after, l),
        };
        if got != w {
            diffs.push(format!("{}: expected {}, got {}", name(l), show(l, w), show(l, got)));
        }
    }
    // the registers TI does not list are unchanged
    let listed: Vec<L> = v
        .rows
        .iter()
        .map(|r| r.0)
        .chain(v.derived.iter().map(|d| d.0))
        .collect();
    let covered: Vec<String> = listed.iter().flat_map(|&l| covers(l)).collect();
    for ((n, b), (_, a)) in fields(&before).into_iter().zip(fields(&after)) {
        if b != a && !covered.contains(&n) {
            diffs.push(format!(
                "{n} changed ({b:X}h to {a:X}h), which the example does not list"
            ));
        }
    }
    for i in 0..4u8 {
        let mut free: u16 = if listed.contains(&L::St(i)) { 0xFFFF } else { 0 };
        for &l in &listed {
            if let L::Bit(m) = l {
                let (reg, bit) = place(m);
                if reg == i {
                    free |= 1 << bit;
                }
            }
        }
        for m in rev2::FLAGS {
            let (reg, bit) = place(m);
            if reg == i {
                free |= 1 << bit;
            }
        }
        let (b, a) = (before.st[usize::from(i)], after.st[usize::from(i)]);
        let changed = (b ^ a) & !free & if i == 0 { 0xFE00 } else { 0xFFFF };
        if changed != 0 {
            diffs.push(format!(
                "ST{i}_55 bits {changed:04X}h changed ({b:04X}h to {a:04X}h), which the example does not list"
            ));
        }
    }
    // the memory the run wrote
    for (&w, &old) in &bus.written {
        let now = bus.inner.word(w).unwrap_or(0);
        if now != old && !listed_words.contains(&w) {
            diffs.push(format!(
                "data word {w:06X}h written ({old:04X}h to {now:04X}h), which the example does not list"
            ));
        }
    }
    for (&p, &val) in &bus.ports {
        if !listed.contains(&L::Io(p)) {
            diffs.push(format!(
                "port {p:04X}h written ({val:04X}h), which the example does not list"
            ));
        }
    }
    if !listed.contains(&L::Pc) && after.pc != end {
        diffs.push(format!("PC: expected the code's end {end:06X}h, got {:06X}h", after.pc));
    }
    let verdict = if diffs.is_empty() {
        Verdict::Pass
    } else {
        Verdict::Fail(diffs)
    };
    Outcome {
        verdict,
        rows,
        unit,
        bundles,
    }
}
