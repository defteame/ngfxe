// SPDX-License-Identifier: MPL-2.0

//! **The differential drivers**: a machine under test and this reference start from the same state
//! and memory, and every boundary's outcome, state and memory are compared.
//!
//! - **the decode differential**: every row encoded with random fields in both page models,
//!   and random bytes; the two decoders must agree on the [`RawDecode`] (row, length, raw fields; or the same kind of
//!   refusal). Under `Lead3Mdp` with the soft-dual decode, soft-dual packets of both classes too ([`synth::soft_dual`]:
//!   random member rows and fields, and forms the delta register refuses, [`synth::soft_dual_any`]).
//! - **the row differential**: one random instruction per row (the finest class) from a random, edge-biased state, in
//!   both page models; under `Lead3Mdp`, one random soft-dual packet per case of each class too, reported under the
//!   class's number ([`crate::decode::SoftForm::row`]).
//! - **the program differential**: random short programs: nested block repeats, single and conditional repeats, legal
//!   pairs (and soft-dual packets of both classes under `Lead3Mdp`), calls, execute conditionally, the three stack
//!   configurations, and interrupts requested at random boundaries.
//! - **the mode matrices**: M40 × SXMD × SATD × FRCT × RDM × SMUL × C16 × C54CM over the D-unit
//!   rows, and ARMS × CPL × circular over the rows with a memory operand and (under `Lead3Mdp`) the soft-dual packets.
//!
//! The machine under test is anything that implements [`C55xUnderTest`]. The reference implements it
//! ([`RefUnderTest`]), so the drivers run without the core — reference against reference (a smoke test of the
//! drivers) and against deliberately broken wrappers (a test that they catch a difference): `tests/drivers.rs`. The
//! core joins through its own adapter, `ngfxe-c55x-kit`, which implements the trait
//! for `ngfxe-cpu-c55x` and its decoder.
//!
//! Every case has its own seed ([`rng::case_seed`] of the run's seed and the case's coordinates), printed with a
//! mismatch, so any case replays alone. Nothing here reads the host: no clock, no entropy, no files.

pub mod drivers;
pub mod rng;
pub mod synth;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::decode::{DecodeKnobs, Decoder};
use crate::model::{Config, Reference};
use crate::shared::{Addr, Lines, MachineState, Memory, Outcome, PageModel, RawDecode, Stop};

/// A C55x/Lead3 machine the drivers can run: the core through its adapter, or this reference.
pub trait C55xUnderTest {
    /// A short name for reports.
    fn name(&self) -> &str;
    /// What the bytes at `bytes[0]` decode to under `model` and the decoder `knobs`: one instruction, or a soft-dual
    /// packet ([`RawDecode::SoftDual`], `Lead3Mdp`: two instructions in one encoding, the one packet a decode returns
    /// whole); no other packet.
    fn decode(&mut self, model: PageModel, knobs: DecodeKnobs, bytes: &[u8]) -> RawDecode;
    /// Puts the machine in state `st` over memory `mem`, configured by `cfg` (its page model and knobs).
    fn load(&mut self, cfg: &Config, st: &MachineState, mem: &Memory);
    /// Runs one boundary with `lines` asserted.
    fn step(&mut self, lines: &Lines) -> Outcome;
    /// The architectural state now.
    fn state(&self) -> MachineState;
    /// The data-word and I/O-word addresses written since the load (a superset is allowed).
    fn written(&self) -> (Vec<Addr>, Vec<Addr>);
    /// A data word as memory holds it (not through the MMR map).
    fn data_word(&self, addr: Addr) -> u16;
    /// An I/O word.
    fn io_word(&self, addr: Addr) -> u16;
}

/// The reference as a machine under test.
#[derive(Clone, Debug, Default)]
pub struct RefUnderTest {
    decoders: Vec<(PageModel, DecodeKnobs, Decoder)>,
    machine: Option<Reference>,
}

impl RefUnderTest {
    /// An unloaded reference.
    #[must_use]
    pub fn new() -> Self {
        RefUnderTest::default()
    }

    /// The loaded machine.
    ///
    /// # Panics
    /// Before the first [`C55xUnderTest::load`].
    #[must_use]
    pub fn machine(&self) -> &Reference {
        self.machine.as_ref().expect("load before use")
    }
}

impl C55xUnderTest for RefUnderTest {
    fn name(&self) -> &str {
        "reference"
    }

    fn decode(&mut self, model: PageModel, knobs: DecodeKnobs, bytes: &[u8]) -> RawDecode {
        if let Some((_, _, d)) = self.decoders.iter().find(|(m, k, _)| *m == model && *k == knobs) {
            return d.decode(bytes);
        }
        let d = Decoder::with_knobs(model, knobs);
        let r = d.decode(bytes);
        self.decoders.push((model, knobs, d));
        r
    }

    fn load(&mut self, cfg: &Config, st: &MachineState, mem: &Memory) {
        match &mut self.machine {
            Some(m) if m.cfg == *cfg => m.reload(st.clone(), mem.clone()),
            _ => self.machine = Some(Reference::new(*cfg, st.clone(), mem.clone())),
        }
    }

    fn step(&mut self, lines: &Lines) -> Outcome {
        self.machine.as_mut().expect("load before step").step(lines)
    }

    fn state(&self) -> MachineState {
        self.machine().st.clone()
    }

    fn written(&self) -> (Vec<Addr>, Vec<Addr>) {
        let m = &self.machine().mem;
        (m.data.keys().copied().collect(), m.io.keys().copied().collect())
    }

    fn data_word(&self, addr: Addr) -> u16 {
        self.machine().mem.data_word(addr)
    }

    fn io_word(&self, addr: Addr) -> u16 {
        self.machine().mem.io_word(addr)
    }
}

/// Do two outcomes agree? Equal, or stops of the same kind at the same address with the same structured facts (a
/// stop's text is each side's own; an unknown MMR's by its offset in the page). An illegal form and an unspecified
/// behaviour are one kind here: both are what no source defines and the ISS refuses, and a machine may file a form
/// the pages forbid under either (the core has one kind for both). So is an unknown MMR against either, at one
/// address: an instruction with two faults at once -- an operand on a bus that cannot reach the MMRs beside an
/// operand in an MMR no map declares, read in one cycle -- stops, and which fault each side names first is its own.
#[must_use]
pub fn same_outcome(a: &Outcome, b: &Outcome) -> bool {
    match (a, b) {
        (Outcome::Stop(x), Outcome::Stop(y)) => match (x, y) {
            (
                Stop::Unspecified { pc: p, .. } | Stop::Illegal { pc: p, .. },
                Stop::Unspecified { pc: q, .. } | Stop::Illegal { pc: q, .. },
            )
            | (Stop::UnknownMmr { pc: p, .. }, Stop::Unspecified { pc: q, .. } | Stop::Illegal { pc: q, .. })
            | (Stop::Unspecified { pc: p, .. } | Stop::Illegal { pc: p, .. }, Stop::UnknownMmr { pc: q, .. }) => p == q,
            // an unknown MMR by its offset: under `Lead3Mdp` the MMRs are in every main data page, and a machine may name
            // the register (the core) or the data address (this reference) -- the page is no part of the MMR
            (Stop::UnknownMmr { pc: p, addr: a }, Stop::UnknownMmr { pc: q, addr: b }) => {
                p == q && a & 0xFFFF == b & 0xFFFF
            }
            _ => x == y,
        },
        _ => a == b,
    }
}

macro_rules! diff_fields {
    ($a:expr, $b:expr, $out:expr; $($f:ident),* $(,)?) => {
        $(
            if $a.$f != $b.$f {
                $out.push(format!("{}: {:x?} vs {:x?}", stringify!($f), $a.$f, $b.$f));
            }
        )*
    };
}

/// The fields of two states that differ, as `name: a vs b` (hex).
#[must_use]
pub fn state_diff(a: &MachineState, b: &MachineState) -> Vec<String> {
    let mut out = Vec::new();
    diff_fields!(a, b, out;
        ac, t, ar, arh, cdp, cdph, dp, dph, mdp05, mdp67, sp, ssp, sph, pdp, bk, bsa, trn, brc0, brc1, brs1, rsa, rea,
        rptc, csr, st, ier, ifr, dbier, ivpd, ivph, pc, reta, cfct, dbstat, loop_ctx, stack_mode, stack_init, intm_lag,
        xcc, idle, idle_ack, mmr_latch, xpc, nmi_pending,
    );
    out
}

/// The words two machines' memories disagree on, over both sides' written addresses.
#[must_use]
pub fn memory_diff<A: C55xUnderTest + ?Sized, B: C55xUnderTest + ?Sized>(a: &A, b: &B) -> Vec<String> {
    let (ad, ai) = a.written();
    let (bd, bi) = b.written();
    let data: BTreeSet<Addr> = ad.into_iter().chain(bd).collect();
    let io: BTreeSet<Addr> = ai.into_iter().chain(bi).collect();
    let mut out = Vec::new();
    for x in data {
        let (u, v) = (a.data_word(x), b.data_word(x));
        if u != v {
            out.push(format!("data {x:06x}: {u:04x} vs {v:04x}"));
        }
    }
    for x in io {
        let (u, v) = (a.io_word(x), b.io_word(x));
        if u != v {
            out.push(format!("io {x:04x}: {u:04x} vs {v:04x}"));
        }
    }
    out
}

/// One disagreement: where it was found and what differed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// The driver (`the decode differential`, `the row differential`, `the program differential`, `the mode matrices`).
    pub driver: &'static str,
    /// The page model.
    pub model: PageModel,
    /// The case's own seed: the case replays alone from it.
    pub seed: u64,
    /// The row (0 for a program or random bytes).
    pub row: u16,
    /// The boundary within the case (0-based).
    pub step: u32,
    /// What differed (the machine under test's value first).
    pub what: Vec<String>,
    /// What the reference ran at that boundary ([`Boundary`]): a triage's first sort.
    pub at: Boundary,
    /// The reference stopped on its one-write-a-phase rule ([`crate::model::machine::WRITTEN_TWICE`]; SPRU375G §2.2)
    /// where the machine under test ran on.
    pub twice: bool,
}

/// What the reference ran at a boundary where the two machines disagreed: a single instruction, a pair (by an enable
/// bit or the soft-dual form), an instruction and its paired execute-conditionally, one with a qualifier, an interrupt's
/// entry or an idle boundary, or bytes that do not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Boundary {
    /// One instruction.
    One,
    /// Two instructions in parallel: an enable bit, or the soft-dual form.
    Pair,
    /// An instruction and the paired execute-conditionally after it.
    XccPair,
    /// An instruction with its qualifier.
    Qualified,
    /// An interrupt taken, or a boundary spent in IDLE.
    Interrupt,
    /// Bytes that do not decode.
    NoPacket,
    /// A decode (the decode differential).
    Decode,
}

impl Boundary {
    /// The packet at `pc` in the reference `m`'s memory (read after the boundary: a packet that rewrote its own bytes
    /// is sorted by what it left).
    #[must_use]
    pub fn at(m: &Reference, pc: u32) -> Boundary {
        let bytes: Vec<u8> = (0..16).map(|i| m.mem.prog_byte((pc + i) & 0xFF_FFFF)).collect();
        match m.decoder().decode_packet(&bytes) {
            crate::decode::Packet::One(_) => Boundary::One,
            crate::decode::Packet::Two(_, _, crate::decode::Join::EnableBit) | crate::decode::Packet::SoftDual(..) => {
                Boundary::Pair
            }
            crate::decode::Packet::Two(_, _, crate::decode::Join::XccSecond | crate::decode::Join::XccAfter) => {
                Boundary::XccPair
            }
            crate::decode::Packet::Two(_, _, crate::decode::Join::Qualifier) => Boundary::Qualified,
            crate::decode::Packet::Stop(_) | crate::decode::Packet::Illegal(_) => Boundary::NoPacket,
        }
    }
}

/// How many mismatches a report keeps in full, of each [`Boundary`] class.
pub const KEEP: usize = 16;

/// A driver's result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Cases run (a state and an instruction, a program, or a byte string).
    pub cases: u64,
    /// Boundaries (or decodes) compared.
    pub steps: u64,
    /// Boundaries at which the reference ran (retired, took an interrupt, idled) rather than stopped.
    pub ran: u64,
    /// Mismatches, all counted.
    pub mismatches: u64,
    /// The first [`KEEP`] mismatches of each [`Boundary`] class in full (so a common class hides no rare one), in
    /// the order found.
    pub first: Vec<Mismatch>,
    /// Per row: the cases, and the boundaries at which the reference ran.
    pub rows: BTreeMap<u16, (u64, u64)>,
    /// The mismatches, all counted, by what the reference ran there.
    pub by_boundary: BTreeMap<Boundary, u64>,
    /// Of those, the ones [`Mismatch::twice`] marks, by what the reference ran there.
    pub twice: BTreeMap<Boundary, u64>,
}

impl Report {
    fn mismatch(&mut self, m: Mismatch) {
        self.mismatches += 1;
        *self.by_boundary.entry(m.at).or_default() += 1;
        if m.twice {
            *self.twice.entry(m.at).or_default() += 1;
        }
        self.keep(m);
    }

    /// Keeps `m` in full while its class has fewer than [`KEEP`].
    fn keep(&mut self, m: Mismatch) {
        if self.first.iter().filter(|k| k.at == m.at).count() < KEEP {
            self.first.push(m);
        }
    }

    /// Adds another report's counts and mismatches.
    pub fn merge(&mut self, o: Report) {
        self.cases += o.cases;
        self.steps += o.steps;
        self.ran += o.ran;
        self.mismatches += o.mismatches;
        for m in o.first {
            self.keep(m);
        }
        for (r, (c, n)) in o.rows {
            let e = self.rows.entry(r).or_insert((0, 0));
            e.0 += c;
            e.1 += n;
        }
        for (b, n) in o.by_boundary {
            *self.by_boundary.entry(b).or_default() += n;
        }
        for (b, n) in o.twice {
            *self.twice.entry(b).or_default() += n;
        }
    }

    /// One line: `cases, boundaries, ran, mismatches`.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "{} cases, {} boundaries compared, {} ran, {} mismatches",
            self.cases, self.steps, self.ran, self.mismatches
        )
    }
}
