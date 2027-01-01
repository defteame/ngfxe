// SPDX-License-Identifier: MPL-2.0

//! The Lead3 core under test: its adapter for the N-version reference's drivers, and the DCT-4 die's DSP side on a bare
//! bus.
//!
//! **The DCT-4 die's DSP side** ([`dct4`]): the layout the core's bare bus takes as data for a DCT-4 die's NOR, the
//! ports its firmware polls with their least model, and the kernel call from a trampoline in the layout's hole; the bare
//! boot, ISR and kernel runs build their bus there. It shares this crate's users and dependencies, not its subject: it
//! compares nothing.
//!
//! **The adapter** implements `ngfxe-c55x-ref`'s [`C55xUnderTest`] for `ngfxe-cpu-c55x` and its decoder,
//! `ngfxe-isa-c55x`: one home for everything that runs the drivers. A dev-dependency only; this crate depends on both the
//! reference and the core, and neither on it, so the reference stays independent of the core.
//!
//! The two sides share machine state, a row identity and raw field bits only. This module maps the core's own results
//! onto that vocabulary and nothing else: it decodes nothing and executes nothing itself.
//!
//! - **Decode** (the decode differential): `ngfxe-isa-c55x`'s decoder in the page model's reading (`Rows::Lead3` or
//!   `Rows::Rev2`); its row is Table 6-1's ordinal (its ids 0–392 are the table's rows in order) or, for a row the
//!   delta register adopts (the Lead3's, or the form TI's tools write), the reference's shared delta row
//!   (`ngfxe_c55x_ref::decode::delta_row`, numbered by `ngfxe_c55x_ref::shared::RowId`, the form found by matching the
//!   row's fixed bits against the register's pattern alternatives: [`shared_row`]); its fields are the row's letters
//!   read into SPRU375G Table 6-2's symbols by position (this crate's alphabet: `ngfxe_isa_c55x::field::ALPHABET`); the
//!   addressing extension follows as raw bits; the qualifier bytes the decoder folds into the instruction before are
//!   not part of the instruction (the reference decodes a qualifier as a row of its own, so a qualifier head is its
//!   table row). A soft-dual packet (the delta register's `L3-SD-FAMILY`) is its two members, each its row's revision-2
//!   encoding read the same way, a memory member's operand byte given as its dual operand (`XAr`/`XMod` for the first,
//!   `YAr`/`YMod` for the second, in the operand byte's place), and the packet's length.
//! - **Execution** (the row differential, the program differential, the mode matrices): the core on a bus over the
//!   shared [`Memory`] (every address mapped, the I/O space a latch over the seeded background, as the reference's),
//!   configured from the reference's [`Config`] where the core has the knob; one boundary is [`Lead3::boundary`] and,
//!   when no interrupt was taken there, [`Lead3::bundle`] — the reference counts an interrupt's entry as a boundary of
//!   its own. A request line of [`Lines`] is a pulse: every requested line rises at its boundary; a maskable request
//!   latches in IFR and an NMI in each side's pending request (`MachineState::nmi_pending`, the core's
//!   `Regs::nmi_pending`) until a boundary takes it. A stop rolls the core's registers and memory back to the
//!   boundary's start (the reference's "a step that stops changes nothing"; the core leaves a stopped instruction's
//!   partial writes, which nothing may continue from).
//! - **The verdict** ([`check`]): every mismatch fails a suite — every pair must agree (the counts at a parallel pair
//!   and at an execute-conditionally's pair are still printed).
//! - **The fast tier's runs** ([`smoke`]): the trials' smoke suites ([`smoke::Suite`]: each driver at its seed and
//!   sizes, its verdict and its floor), which the mutation tests' slice in the core's tests runs too — one home, so the
//!   slice is those suites.

pub mod dct4;

use std::collections::BTreeMap;

use ngfxe_c55x_ref::decode::{DecodeKnobs, delta_row};
use ngfxe_c55x_ref::diff::C55xUnderTest;
use ngfxe_c55x_ref::model::Config as RefConfig;
use ngfxe_c55x_ref::shared::{
    Addr, Fields, Lines, MachineState, Memory, Outcome, PageModel as RefModel, RawDecode, RawInsn, RowId,
    Stop as RefStop, Sym,
};
use ngfxe_cpu_c55x::bus::{BusFault, C55xBus};
use ngfxe_cpu_c55x::regs::{FlowState, Regs, StackMode};
use ngfxe_cpu_c55x::{Boundary, Config, IntmWindow, Lead3, Step, Stop, StopReport, Unmapped};
use ngfxe_emu_core::{IrqInputs, Origin, Processor};
use ngfxe_isa_c55x::Rows;
use ngfxe_isa_c55x::decode::{Form, Insn, Unknown, decode_with};
use ngfxe_isa_c55x::soft_dual::Member;
use ngfxe_isa_c55x::table::{Cite, N_TABLE61, ROWS, Role, Row};

// ---- decode ------------------------------------------------------------------------------------------------------

/// The ISA crate's reading for a page model.
fn rows_of(model: RefModel) -> Rows {
    match model {
        RefModel::Rev2 => Rows::Rev2,
        RefModel::Lead3Mdp => Rows::Lead3,
    }
}

/// A field letter's symbol group: letters that make one field when adjacent share a group (`tt`, `vv`, `uu`).
fn group(c: u8) -> Option<u8> {
    Some(match c {
        b'q' | b'p' => b'q',
        b'o' | b'i' => b'o',
        b'u' | b'w' => b'u',
        b'0' | b'1' | b'x' => return None,
        c => c,
    })
}

/// The symbol of a field group (`m`/`n` are split by the caller).
fn sym_of(g: u8) -> Sym {
    match g {
        b'E' => Sym::E,
        b'C' => Sym::Cond,
        b'R' => Sym::Relop,
        b'k' | b'z' => Sym::KUns,
        b'K' => Sym::KSig,
        b'L' => Sym::LSig,
        b'l' => Sym::LUns,
        b'P' => Sym::PAbs,
        b'A' => Sym::DAbs,
        b'S' => Sym::Fsss,
        b'D' => Sym::Fddd,
        b'X' => Sym::Xsss,
        b'Y' => Sym::Xddd,
        b's' | b'a' => Sym::AccSrc,
        b'd' | b'b' => Sym::AccDst,
        b't' => Sym::TSrc,
        b'T' => Sym::TDst,
        b'M' => Sym::Smem,
        b'c' => Sym::Cmem,
        b'q' => Sym::Tc,
        b'o' => Sym::Vv,
        b'u' => Sym::Uns,
        b'U' => Sym::T3,
        b'r' => Sym::Rnd,
        b'g' => Sym::M40,
        b'j' => Sym::Trn,
        b'h' => Sym::ShiftW,
        b'f' => Sym::Shift4,
        other => panic!(
            "the ISA alphabet grew a letter the adapter does not map: {}",
            char::from(other)
        ),
    }
}

/// Row `row`'s fields in pattern order, read from the opcode word `word` (first byte in bits 63..56): the runs of one
/// field group, as SPRU375G Table 6-2's symbols.
pub fn fields_of(row: &Row, word: u64) -> Vec<(Sym, u32, u8)> {
    let bits: Vec<u8> = row.bits.bytes().filter(|c| *c != b' ').collect();
    let bit = |i: usize| ((word >> (63 - i)) & 1) as u32;
    let mut out: Vec<(Sym, u32, u8)> = Vec::new();
    let mut i = 0;
    while i < bits.len() {
        let Some(g) = group(bits[i]) else {
            i += 1;
            continue;
        };
        let mut v = 0u32;
        let mut w = 0u8;
        while i < bits.len() && group(bits[i]) == Some(g) {
            v = v << 1 | bit(i);
            w += 1;
            i += 1;
        }
        match g {
            // XXXMMM and YYYMMM: the register and its modifier
            b'm' | b'n' => {
                assert_eq!(w, 6, "a dual operand is six bits");
                let (ar, md) = if g == b'm' {
                    (Sym::XAr, Sym::XMod)
                } else {
                    (Sym::YAr, Sym::YMod)
                };
                out.push((ar, v >> 3, 3));
                out.push((md, v & 7, 3));
            }
            _ => out.push((sym_of(g), v, w)),
        }
    }
    out
}

/// The register's pattern alternatives of a row (`"… (MDP05); … (MDP67)"`): each without its note and spaces.
fn alternatives(pattern: &str) -> Vec<Vec<u8>> {
    pattern
        .split(';')
        .map(|alt| {
            alt.split('(')
                .next()
                .unwrap_or("")
                .bytes()
                .filter(|b| !b.is_ascii_whitespace())
                .collect()
        })
        .collect()
}

/// The shared row of an ISA row: a Table 6-1 row's ordinal ([`RowId::table`]); an adopted row's the reference's
/// ([`delta_row`]) for its register row and form, the form being the register pattern's alternative whose fixed bits
/// the row's fixed bits equal; `None` for one the register has no row or form for.
pub fn shared_row(isa_row: usize) -> Option<RowId> {
    if isa_row < N_TABLE61 {
        return Some(RowId::table(isa_row));
    }
    let row = &ROWS[isa_row];
    let (Cite::Delta(d) | Cite::Tools(d)) = row.cite else {
        return None;
    };
    let entry = ngfxe_c55x_deltas::entry(d)?;
    let ours: Vec<u8> = row.bits.bytes().filter(|c| *c != b' ').collect();
    let form = alternatives(entry.pattern).iter().position(|alt| {
        alt.len() == ours.len() && alt.iter().zip(&ours).all(|(r, o)| !matches!(r, b'0' | b'1') || r == o)
    })?;
    Some(delta_row(d, form as u8))
}

/// [`shared_row`] of a row the core decoded, which has one.
fn shared(isa_row: usize) -> RowId {
    shared_row(isa_row).expect("every adopted row of the ISA table has a register row and form")
}

/// The Table 6-1 row an ISA stop row (a listed Lead3 form) shadows: the one with the same fixed bits.
fn shadowed(isa_row: usize) -> Option<usize> {
    let r = &ROWS[isa_row];
    ROWS[..N_TABLE61]
        .iter()
        .position(|t| t.len == r.len && t.mask == r.mask && t.value == r.value)
}

/// The first 16 bits at `bytes` (the second byte 0 when absent).
fn first16(bytes: &[u8]) -> u16 {
    u16::from(bytes[0]) << 8 | u16::from(bytes.get(1).copied().unwrap_or(0))
}

/// A soft-dual packet's member as the shared vocabulary says it: its row, its row's length, its fields with its dual
/// operand (if any) in its operand byte's place — `second` naming the Ymem.
fn raw_member(m: &Member, second: bool) -> RawInsn {
    let id = usize::from(m.insn.known().expect("a member decodes").row);
    let row = &ROWS[id];
    let mut fields = Fields::new();
    for (sym, v, _) in fields_of(row, m.insn.word) {
        match (sym, m.dual) {
            (Sym::Smem, Some(code)) => {
                let (ar, md) = if second {
                    (Sym::YAr, Sym::YMod)
                } else {
                    (Sym::XAr, Sym::XMod)
                };
                fields.push(ar, u32::from(code >> 3));
                fields.push(md, u32::from(code & 7));
            }
            _ => fields.push(sym, v),
        }
    }
    RawInsn {
        row: shared(id),
        len: row.len,
        fields,
    }
}

/// One ISA decode as the shared vocabulary says it.
pub fn raw_of(insn: &Insn, bytes: &[u8]) -> RawDecode {
    if let Some(p) = insn.soft_dual() {
        return RawDecode::SoftDual {
            first: raw_member(&p.first, false),
            second: raw_member(&p.second, true),
            len: p.len,
        };
    }
    match insn.form {
        Form::Unknown(u) => match u {
            Unknown::Truncated(_) => RawDecode::Truncated,
            Unknown::Listed(_, id) => match shadowed(usize::from(id)) {
                Some(t) => RawDecode::Delta { row: RowId::table(t) },
                None => RawDecode::Unknown {
                    head: bytes[0],
                    first16: first16(bytes),
                },
            },
            Unknown::StrayQualifier(h) => {
                // the reference decodes a qualifier as its own one-byte row: the ISA table's row for the byte (Table
                // 6-1's, or the hardware extensions' copr(), L3-COPR-QUAL)
                let i = ROWS
                    .iter()
                    .position(|r| matches!(r.role, Role::Qualifier(q) if q.byte() == h))
                    .expect("a qualifier byte has its row");
                RawDecode::Insn(RawInsn {
                    row: shared(i),
                    len: 1,
                    fields: Fields::new(),
                })
            }
            Unknown::Head(_) | Unknown::Code(_) => RawDecode::Unknown {
                head: bytes[0],
                first16: first16(bytes),
            },
        },
        Form::Known(k) => {
            let id = usize::from(k.row);
            let row = &ROWS[id];
            let mut fields = Fields::new();
            for (s, v, _) in fields_of(row, insn.word) {
                fields.push(s, v);
            }
            let n = usize::from(row.len);
            match k.ext_len {
                2 => fields.push(Sym::Ext16, u32::from(bytes[n]) << 8 | u32::from(bytes[n + 1])),
                3 => fields.push(
                    Sym::Ext24,
                    u32::from(bytes[n]) << 16 | u32::from(bytes[n + 1]) << 8 | u32::from(bytes[n + 2]),
                ),
                _ => {}
            }
            RawDecode::Insn(RawInsn {
                row: shared(id),
                len: row.len + k.ext_len,
                fields,
            })
        }
    }
}

/// What the core's decoder reads at `bytes[0]` under `model` (the qualifiers after it not included).
pub fn core_decode(model: RefModel, bytes: &[u8]) -> RawDecode {
    if bytes.is_empty() {
        return RawDecode::Truncated;
    }
    raw_of(&decode_with(bytes, rows_of(model)), bytes)
}

// ---- the bus -------------------------------------------------------------------------------------------------------

/// The core's bus over the shared memory: every address mapped, writes logged so a stop can be undone.
#[derive(Clone, Debug, Default)]
pub struct MemBus {
    /// The memory.
    pub mem: Memory,
    undo: Vec<(bool, u32, Option<u16>)>,
}

impl MemBus {
    fn new(mem: Memory) -> MemBus {
        MemBus { mem, undo: Vec::new() }
    }

    /// Undoes the writes since the log was last cleared.
    fn rollback(&mut self) {
        while let Some((io, a, old)) = self.undo.pop() {
            let map = if io { &mut self.mem.io } else { &mut self.mem.data };
            match old {
                Some(v) => {
                    map.insert(a, v);
                }
                None => {
                    map.remove(&a);
                }
            }
        }
    }
}

impl C55xBus for MemBus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.mem.prog_byte((addr + i as u32) & 0xFF_FFFF);
        }
        buf.len()
    }

    fn read(&mut self, word: u32, _at: Origin) -> Result<u16, BusFault> {
        Ok(self.mem.data_word(word))
    }

    fn write(&mut self, word: u32, value: u16, _at: Origin) -> Result<(), BusFault> {
        let a = word & 0x7F_FFFF;
        self.undo.push((false, a, self.mem.data.get(&a).copied()));
        self.mem.set_data(a, value);
        Ok(())
    }

    fn io_read(&mut self, port: u16, _at: Origin) -> Result<u16, BusFault> {
        Ok(self.mem.io_word(u32::from(port)))
    }

    fn io_write(&mut self, port: u16, value: u16, _at: Origin) -> Result<(), BusFault> {
        let a = u32::from(port);
        self.undo.push((true, a, self.mem.io.get(&a).copied()));
        self.mem.set_io(a, value);
        Ok(())
    }
}

impl ngfxe_emu_core::StepCrossing for MemBus {}

// ---- the state -------------------------------------------------------------------------------------------------------

/// The core's configuration for a reference configuration: the page model, its status layout, the INTM window.
pub fn core_config(cfg: &RefConfig) -> Config {
    let base = match cfg.model {
        RefModel::Rev2 => Config::rev2(),
        RefModel::Lead3Mdp => Config::lead3(),
    };
    Config {
        intm: if cfg.knobs.intm_window > 0 {
            IntmWindow::Pre22
        } else {
            IntmWindow::Rev22
        },
        unmapped: Unmapped::Stop,
        ..base
    }
}

/// The five low bits of `v` in the opposite order (the INTM in flight: [`regs_of`]).
fn reversed5(v: u8) -> u8 {
    (v & 0x1F).reverse_bits() >> 3
}

/// The core's registers for a shared state.
pub fn regs_of(st: &MachineState, model: RefModel) -> Regs {
    let mut r = Regs::zero();
    r.ac = st.ac;
    r.t = st.t;
    r.ar = st.ar;
    r.arh = st.arh;
    r.cdp = st.cdp;
    r.cdph = st.cdph;
    r.dp = st.dp;
    r.dph = st.dph;
    r.mdp05 = st.mdp05;
    r.mdp67 = st.mdp67;
    r.pdp = st.pdp;
    r.sp = st.sp;
    r.ssp = st.ssp;
    r.sph = st.sph;
    r.bk = st.bk;
    r.bsa = st.bsa;
    r.trn = st.trn;
    r.brc = [st.brc0, st.brc1];
    r.brs1 = st.brs1;
    r.rsa = st.rsa;
    r.rea = st.rea;
    r.csr = st.csr;
    r.rptc = st.rptc;
    r.ier = st.ier;
    r.ifr = st.ifr;
    r.dbier = st.dbier;
    r.ivpd = st.ivpd;
    r.ivph = st.ivph;
    r.st = st.st;
    r.st[0] &= 0xFE00;
    r.mmr37 = st.mmr_latch;
    r.xpc = u16::from(st.xpc);
    r.nmi_pending = st.nmi_pending;
    r.pc = st.pc;
    r.reta = st.reta;
    r.cfct = st.cfct;
    r.dbstat = st.dbstat;
    r.loop_ctx = st.loop_ctx;
    r.stack = match st.stack_mode {
        0 => StackMode::DualFast,
        1 => StackMode::DualSlow,
        _ => StackMode::Single32,
    };
    r.sp_init = st.stack_init & 1 != 0;
    r.ssp_init = st.stack_init & 2 != 0;
    r.idle = st.idle;
    // INTM in flight: the reference keeps the packet i + 1 back at bit i, the core the boundary i + 1 on at bit i --
    // the same five differences from INTM, in the opposite order
    r.intm_window = reversed5(st.intm_lag);
    let mut flow = FlowState::ZERO;
    flow.xcc = match st.xcc {
        0x83 => 1,
        0x80 => 2,
        0x81 => 3,
        _ => 0,
    };
    flow.brc_seen = r.brc;
    r.flow = flow;
    let _ = model;
    r.mask();
    r
}

/// The shared state of the core's registers.
pub fn state_of(r: &Regs, model: RefModel) -> MachineState {
    MachineState {
        ac: r.ac,
        t: r.t,
        ar: r.ar,
        arh: r.arh,
        cdp: r.cdp,
        cdph: r.cdph,
        dp: r.dp,
        dph: r.dph,
        mdp05: r.mdp05,
        mdp67: r.mdp67,
        sp: r.sp,
        ssp: r.ssp,
        sph: r.sph,
        pdp: r.pdp,
        bk: r.bk,
        bsa: r.bsa,
        trn: r.trn,
        brc0: r.brc[0],
        brc1: r.brc[1],
        brs1: r.brs1,
        rsa: r.rsa,
        rea: r.rea,
        rptc: r.rptc,
        csr: r.csr,
        st: [r.st0(), r.st[1], r.st[2], r.st[3]],
        ier: r.ier,
        ifr: r.ifr,
        dbier: r.dbier,
        ivpd: r.ivpd,
        ivph: r.ivph,
        pc: r.pc,
        reta: r.reta,
        cfct: r.cfct,
        dbstat: r.dbstat,
        loop_ctx: r.loop_ctx,
        stack_mode: r.stack as u8,
        stack_init: u8::from(r.sp_init) | u8::from(r.ssp_init) << 1,
        intm_lag: reversed5(r.intm_window),
        xcc: match r.flow.xcc {
            1 => 0x83,
            2 => 0x80,
            3 => 0x81,
            _ => 0,
        },
        idle: r.idle,
        idle_ack: match model {
            RefModel::Lead3Mdp => (r.st[3] & 0x3) as u8,
            RefModel::Rev2 => 0,
        },
        mmr_latch: r.mmr37,
        xpc: r.xpc as u8,
        nmi_pending: r.nmi_pending,
    }
}

// ---- stops -----------------------------------------------------------------------------------------------------------

/// A core stop as the shared vocabulary says it, at the boundary's pc `pc` (the reference reports a packet's stop at the
/// packet's address).
pub fn stop_of(rep: &StopReport, pc: u32, mem: &Memory) -> RefStop {
    let bytes = [mem.prog_byte(pc), mem.prog_byte((pc + 1) & 0xFF_FFFF)];
    let unknown = || RefStop::Unknown {
        pc,
        head: bytes[0],
        first16: first16(&bytes),
    };
    match rep.stop {
        Stop::Unknown(u) => match u {
            Unknown::Listed(_, id) => match shadowed(usize::from(id)) {
                Some(t) => RefStop::Delta {
                    pc,
                    row: RowId::table(t),
                },
                None => unknown(),
            },
            Unknown::StrayQualifier(_) => RefStop::Illegal {
                pc,
                what: "a qualifier with no instruction before it",
            },
            Unknown::Truncated(_) => RefStop::Unspecified {
                pc,
                what: "a packet that does not decode",
            },
            Unknown::Head(_) | Unknown::Code(_) => unknown(),
        },
        // a Lead3 row in the revision-2 page model: no row there
        Stop::NotInModel(_) => unknown(),
        Stop::Unimplemented(row) => RefStop::Unimplemented {
            pc,
            row: RowId::table(usize::from(row)),
        },
        Stop::Operand(_) => RefStop::Unimplemented { pc, row: RowId(0) },
        Stop::UnknownMmr { addr, .. } => RefStop::UnknownMmr {
            pc,
            addr: u32::from(addr),
        },
        Stop::Pair(what) => RefStop::Illegal { pc, what },
        Stop::Invalid(what) => RefStop::Unspecified { pc, what },
        // the hardware extensions (L3-COPR-*): the adapter's bus has no coprocessor, nor does the reference
        Stop::Copr(what) => RefStop::Unspecified { pc, what },
        Stop::Later(_) => RefStop::Unspecified {
            pc,
            what: "a reserved bit set in which a later core's manual has another instruction",
        },
        Stop::Condition(_) => RefStop::Unspecified {
            pc,
            what: "a reserved condition code",
        },
        Stop::StackConfig => RefStop::Unspecified {
            pc,
            what: "the reserved stack configuration",
        },
        Stop::Unmapped { .. } => RefStop::Unspecified {
            pc,
            what: "an access nothing decodes",
        },
    }
}

// ---- the adapter -----------------------------------------------------------------------------------------------------

/// A hook on the core at every load ([`CoreUnderTest::on_load`]).
pub type OnLoad = Box<dyn FnMut(&mut Lead3<MemBus>)>;

/// `ngfxe-cpu-c55x` as a machine under the reference's drivers.
#[derive(Default)]
pub struct CoreUnderTest {
    cores: Vec<(Config, Lead3<MemBus>)>,
    current: Option<usize>,
    model: Option<RefModel>,
    bus: MemBus,
    /// Stops the core raised that the case then compared, by kind (for the triage's counts).
    pub stops: BTreeMap<String, u64>,
    /// Called on the core at every load, after its state is set: the fault driver plants its defect here (the core's
    /// `tests/faults.rs`); none by default.
    pub on_load: Option<OnLoad>,
}

impl CoreUnderTest {
    /// An unloaded adapter.
    #[must_use]
    pub fn new() -> CoreUnderTest {
        CoreUnderTest::default()
    }

    fn core(&mut self) -> &mut Lead3<MemBus> {
        let i = self.current.expect("load before use");
        &mut self.cores[i].1
    }

    fn core_ref(&self) -> &Lead3<MemBus> {
        let i = self.current.expect("load before use");
        &self.cores[i].1
    }

    fn model(&self) -> RefModel {
        self.model.expect("load before use")
    }
}

impl C55xUnderTest for CoreUnderTest {
    fn name(&self) -> &str {
        "core"
    }

    fn decode(&mut self, model: RefModel, knobs: DecodeKnobs, bytes: &[u8]) -> RawDecode {
        assert!(
            knobs.rev2_most_specific && knobs.soft_dual,
            "the core's decoder has no knobs: the most specific row, the soft-dual form (L3-SD-FAMILY)"
        );
        core_decode(model, bytes)
    }

    fn load(&mut self, cfg: &RefConfig, st: &MachineState, mem: &Memory) {
        let cc = core_config(cfg);
        let i = match self.cores.iter().position(|(c, _)| *c == cc) {
            Some(i) => i,
            None => {
                self.cores.push((cc, Lead3::new(cc)));
                self.cores.len() - 1
            }
        };
        self.current = Some(i);
        self.model = Some(cfg.model);
        let regs = regs_of(st, cfg.model);
        let core = &mut self.cores[i].1;
        let _ = core.take_stop();
        core.flush_code();
        *core.regs_mut() = regs;
        core.force_pc(st.pc);
        core.set_irq_inputs(IrqInputs::NONE);
        if let Some(f) = &mut self.on_load {
            f(core);
        }
        self.bus = MemBus::new(mem.clone());
    }

    fn step(&mut self, lines: &Lines) -> Outcome {
        assert!(!lines.reset, "the adapter drives no reset line");
        let mut bus = std::mem::take(&mut self.bus);
        bus.undo.clear();
        let mask = u64::from(lines.request[0] & 0xFFFC)
            | u64::from(lines.request[1] & 0x07FF) << 16
            | u64::from(lines.nmi) << 1;
        let core = self.core();
        let before = *core.regs();
        let pc = before.pc;
        // a pulse: every requested line rises at this boundary
        core.regs_mut().lines = 0;
        core.set_irq_inputs(IrqInputs(mask));
        let out = match core.boundary(&mut bus) {
            Boundary::Taken(n) => Ok(Outcome::Interrupt { vector: n }),
            Boundary::Idle => Ok(Outcome::Idle),
            Boundary::Stopped => Err(()),
            Boundary::Open => match core.bundle(&mut bus) {
                Step::Ran => Ok(Outcome::Retired),
                Step::Stopped => Err(()),
                Step::Idle => unreachable!("a bundle does not idle"),
            },
        };
        core.set_irq_inputs(IrqInputs::NONE);
        let out = match out {
            Ok(o) => o,
            Err(()) => {
                let rep = core.take_stop().expect("a stopped core holds its report");
                *core.regs_mut() = before;
                bus.rollback();
                let s = stop_of(&rep, pc, &bus.mem);
                *self
                    .stops
                    .entry(
                        format!("{:?}", rep.stop)
                            .split(['(', ' ', '{'])
                            .next()
                            .unwrap_or("")
                            .to_owned(),
                    )
                    .or_default() += 1;
                Outcome::Stop(s)
            }
        };
        self.bus = bus;
        out
    }

    fn state(&self) -> MachineState {
        state_of(self.core_ref().regs(), self.model())
    }

    fn written(&self) -> (Vec<Addr>, Vec<Addr>) {
        (
            self.bus.mem.data.keys().copied().collect(),
            self.bus.mem.io.keys().copied().collect(),
        )
    }

    fn data_word(&self, addr: Addr) -> u16 {
        self.bus.mem.data_word(addr)
    }

    fn io_word(&self, addr: Addr) -> u16 {
        self.bus.mem.io_word(addr)
    }
}

// ---- the suites' verdict -------------------------------------------------------------------------------------------

/// The heavy runs' multiplier, `NGFXE_DIFF_SCALE` (default 1): the long tier's sizes times it.
#[must_use]
pub fn scale() -> u32 {
    std::env::var("NGFXE_DIFF_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(1)
}

/// A driver's verdict: every mismatch fails the run — every pair must agree; the counts are printed (`what`: the run's
/// name), those at a parallel pair and at an execute-conditionally's pair written twice among them.
///
/// # Panics
/// On a mismatch, with the first kept ones in full.
#[allow(
    clippy::print_stdout,
    reason = "a suite's counts beside its verdict, in the test's output"
)]
pub fn check(what: &str, rep: &ngfxe_c55x_ref::diff::Report) {
    use ngfxe_c55x_ref::diff::Boundary as At;
    let pairs = rep.by_boundary.get(&At::Pair).copied().unwrap_or(0);
    let xcc_twice = rep.twice.get(&At::XccPair).copied().unwrap_or(0);
    println!(
        "{what}: {}; by boundary {:?}; {pairs} at a parallel pair and {xcc_twice} at an execute-conditionally's pair written twice (the frame's pair model)",
        rep.summary(),
        rep.by_boundary
    );
    assert!(
        rep.mismatches == 0,
        "{what}: {} mismatches; the first kept:
{:#?}",
        rep.mismatches,
        rep.first
    );
}

/// **The fast tier's runs**: the trials' smoke suites (`ngfxe-tests`' `c55x_decode.rs`, `c55x_rows.rs`,
/// `c55x_sequences.rs`, `c55x_modes.rs`), each a [`Suite`](smoke::Suite) — the reference's driver at the seed and sizes
/// below, its verdict and its floor — which the mutation tests' slice and fault driver in the core's own tests
/// (`tests/n_version.rs`, `tests/faults.rs`) run too, so that the mutation slice is those suites. A heavy run (the long
/// tier's, the mutation tests' second slice) takes the smoke's seed `^` [`HEAVY`](smoke::HEAVY), at its own sizes.
pub mod smoke {
    use ngfxe_c55x_ref::diff::Report;
    use ngfxe_c55x_ref::diff::drivers::{
        Sequences, both_models, decode_differential, mode_matrices, pair_differential, program_differential,
        program_differential_with, row_differential,
    };
    use ngfxe_c55x_ref::model::Config as RefConfig;

    use crate::{CoreUnderTest, by_class, check};

    /// The decode differential's seed (the decode differential).
    pub const DECODE_SEED: u64 = 0xD17B_00A3;
    /// The decode differential's cases a row.
    pub const DECODE_PER_ROW: u32 = 16;
    /// The decode differential's random byte strings.
    pub const DECODE_RANDOM: u32 = 4_000;
    /// The row differential's seed (a row's execution).
    pub const ROWS_SEED: u64 = 0xD17B_00B2;
    /// The row differential's cases a row.
    pub const ROWS_PER_ROW: u32 = 32;
    /// The pair differential's seed (the parallel pairs).
    pub const PAIRS_SEED: u64 = 0xD19B_00B2;
    /// The pair differential's cases a row.
    pub const PAIRS_PER_ROW: u32 = 64;
    /// The program differential's seed (the sequences).
    pub const PROGRAMS_SEED: u64 = 0xD17B_0B25;
    /// The program differential's seed with interrupts everywhere (`Sequences::INTERRUPTS`).
    pub const PROGRAMS_IRQ_SEED: u64 = 0xD19B_0B25;
    /// The program differential's seed with soft-dual pairs (`Sequences::SOFT_DUAL`).
    pub const PROGRAMS_SOFT_DUAL_SEED: u64 = 0xD19B_50F7;
    /// The program differential's seed with the other paired execute-conditionally head (`Sequences::XCC_AFTER`).
    pub const PROGRAMS_XCC_AFTER_SEED: u64 = 0xD19B_9F25;
    /// The program differential's programs.
    pub const PROGRAMS_COUNT: u32 = 60;
    /// The program differential's items a program.
    pub const PROGRAMS_ITEMS: usize = 6;
    /// The program differential's steps a program.
    pub const PROGRAMS_STEPS: u32 = 200;
    /// The mode matrices' seed (the modes).
    pub const MODES_SEED: u64 = 0xD17B_00B3;
    /// The mode matrices' cases a cell.
    pub const MODES_PER_CELL: u32 = 1;
    /// The mode matrices' stride over the rows.
    pub const MODES_STRIDE: usize = 8;
    /// What a heavy run's seed is the smoke's `^`.
    pub const HEAVY: u64 = 0x5EED;

    /// A suite of the fast tier: a driver of the reference at its seed and sizes above.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Suite {
        /// The decode differential, the decode differential.
        Decode,
        /// The row differential, a row's execution.
        Rows,
        /// The pair differential, the parallel pairs.
        Pairs,
        /// The program differential, the sequences.
        Programs,
        /// The program differential with interrupts everywhere (`Sequences::INTERRUPTS`).
        ProgramsInterrupts,
        /// The program differential with soft-dual pairs (`Sequences::SOFT_DUAL`).
        ProgramsSoftDual,
        /// The program differential with the other paired execute-conditionally head (`Sequences::XCC_AFTER`).
        ProgramsXccAfter,
        /// The mode matrices, the mode matrices.
        Modes,
    }

    impl Suite {
        /// The suite's name in its counts' lines.
        #[must_use]
        pub const fn name(self) -> &'static str {
            match self {
                Suite::Decode => "decode",
                Suite::Rows => "rows",
                Suite::Pairs => "pairs",
                Suite::Programs => "programs",
                Suite::ProgramsInterrupts => "programs interrupts everywhere",
                Suite::ProgramsSoftDual => "programs soft-dual",
                Suite::ProgramsXccAfter => "programs xcc after",
                Suite::Modes => "modes",
            }
        }

        /// The suite's driver at its seed and sizes: `ut` against the reference configured by `cfgs`.
        pub fn run(self, ut: &mut CoreUnderTest, cfgs: &[RefConfig]) -> Report {
            match self {
                Suite::Decode => decode_differential(ut, cfgs, DECODE_SEED, DECODE_PER_ROW, DECODE_RANDOM),
                Suite::Rows => row_differential(ut, cfgs, ROWS_SEED, ROWS_PER_ROW),
                Suite::Pairs => pair_differential(ut, cfgs, PAIRS_SEED, PAIRS_PER_ROW),
                Suite::Programs => {
                    program_differential(ut, cfgs, PROGRAMS_SEED, PROGRAMS_COUNT, PROGRAMS_ITEMS, PROGRAMS_STEPS)
                }
                Suite::ProgramsInterrupts => program_differential_with(
                    ut,
                    cfgs,
                    PROGRAMS_IRQ_SEED,
                    PROGRAMS_COUNT,
                    PROGRAMS_ITEMS,
                    PROGRAMS_STEPS,
                    &Sequences::INTERRUPTS,
                ),
                Suite::ProgramsSoftDual => program_differential_with(
                    ut,
                    cfgs,
                    PROGRAMS_SOFT_DUAL_SEED,
                    PROGRAMS_COUNT,
                    PROGRAMS_ITEMS,
                    PROGRAMS_STEPS,
                    &Sequences::SOFT_DUAL,
                ),
                Suite::ProgramsXccAfter => program_differential_with(
                    ut,
                    cfgs,
                    PROGRAMS_XCC_AFTER_SEED,
                    PROGRAMS_COUNT,
                    PROGRAMS_ITEMS,
                    PROGRAMS_STEPS,
                    &Sequences::XCC_AFTER,
                ),
                Suite::Modes => mode_matrices(ut, cfgs, MODES_SEED, MODES_PER_CELL, MODES_STRIDE),
            }
        }

        /// What a clean run reaches, so that it tests something: (the count, the floor it must pass) -- the decode
        /// differential's cases, the others' boundaries run.
        fn floor(self, rep: &Report) -> (u64, u64) {
            match self {
                Suite::Decode => (rep.cases, 20_000),
                Suite::Rows => (rep.ran, 16_000),
                Suite::Pairs => (rep.ran, 15_000),
                Suite::Programs | Suite::ProgramsInterrupts => (rep.ran, 10_000),
                Suite::ProgramsSoftDual | Suite::ProgramsXccAfter | Suite::Modes => (rep.ran, 5_000),
            }
        }

        /// A run's verdict ([`check`]) under the name `what`, after its counts by the reference's
        /// semantic class for a suite driven by rows (the row differential, the pair differential, the mode matrices).
        ///
        /// # Panics
        /// On a mismatch.
        #[allow(
            clippy::print_stdout,
            reason = "a suite's counts beside its verdict, in the test's output"
        )]
        pub fn verdict(self, what: &str, rep: &Report) {
            if matches!(self, Suite::Rows | Suite::Pairs | Suite::Modes) {
                for (class, (rows, cases, ran)) in by_class(rep) {
                    println!("{what}: {class:5} {rows:4} rows, {cases:9} cases, {ran:9} ran");
                }
            }
            check(what, rep);
        }

        /// The suite as the fast tier runs it: the core against the reference in both page models, its verdict and its
        /// floor.
        ///
        /// # Panics
        /// On a mismatch, or a run short of its floor.
        pub fn smoke(self) -> Report {
            let rep = self.run(&mut CoreUnderTest::new(), &both_models());
            self.verdict(&format!("{} smoke", self.name()), &rep);
            let (got, floor) = self.floor(&rep);
            assert!(got > floor, "{} smoke: {}", self.name(), rep.summary());
            rep
        }
    }
}

/// The per-class counts of a row-driven report (the row differential, the mode matrices): class → (rows, cases,
/// boundaries that ran), the class being the reference's semantic class of the row
/// (`ngfxe_c55x_ref::model::sem::class`).
#[must_use]
pub fn by_class(rep: &ngfxe_c55x_ref::diff::Report) -> BTreeMap<&'static str, (u64, u64, u64)> {
    let mut out: BTreeMap<&'static str, (u64, u64, u64)> = BTreeMap::new();
    for (row, (cases, ran)) in &rep.rows {
        let e = out.entry(ngfxe_c55x_ref::model::sem::class(*row)).or_default();
        e.0 += 1;
        e.1 += cases;
        e.2 += ran;
    }
    out
}
