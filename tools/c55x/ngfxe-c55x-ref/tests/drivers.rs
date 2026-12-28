// SPDX-License-Identifier: MPL-2.0

//! The differential drivers in the fast tier: each runs the reference against itself (no mismatch may appear, and
//! enough boundaries must run rather than stop for the driver to test anything), against wrappers broken on purpose
//! (each break must be caught), and twice from one seed (the same report).

use ngfxe_c55x_ref::decode::{DELTA_FORMS, DecodeKnobs, SoftForm, is_copr};
use ngfxe_c55x_ref::diff::drivers::{
    SOFT_DUAL_WEIGHT, both_models, decode_differential, mode_matrices, program_differential, row_differential,
};
use ngfxe_c55x_ref::diff::{C55xUnderTest, RefUnderTest, Report};
use ngfxe_c55x_ref::model::Config;
use ngfxe_c55x_ref::model::status::{Flag, place};
use ngfxe_c55x_ref::shared::{Addr, Lines, MachineState, Memory, Outcome, PageModel, RawDecode, RowId};

/// The drivers' default seed; `NGFXE_TEST_SEED` replaces it, and a failure prints it.
const SEED: u64 = 0x0D17_0000_5EED;

fn seed() -> u64 {
    ngfxe_testkit::Rng::seed_from_env(SEED)
}

fn clean(r: &Report, what: &str) {
    assert_eq!(r.mismatches, 0, "{what} (seed {:#x}): {:#?}", seed(), r.first);
}

/// A wrapper that breaks one thing on purpose.
struct Broken {
    inner: RefUnderTest,
    fault: Fault,
    model: PageModel,
}

#[derive(Clone, Copy)]
enum Fault {
    /// Decodes row 57 as row 58.
    Decode,
    /// Flips CARRY after every retired packet.
    Carry,
    /// Drops every memory write to an odd address.
    OddWrites,
    /// Takes no interrupt: steps with the request lines cleared.
    NoInterrupts,
    /// Has no soft-dual form: decodes and runs with the `soft_dual` knob off.
    NoSoftDual,
}

impl C55xUnderTest for Broken {
    fn name(&self) -> &str {
        "broken"
    }
    fn decode(&mut self, model: PageModel, mut knobs: DecodeKnobs, bytes: &[u8]) -> RawDecode {
        if matches!(self.fault, Fault::NoSoftDual) {
            knobs.soft_dual = false;
        }
        let d = self.inner.decode(model, knobs, bytes);
        match (self.fault, d) {
            (Fault::Decode, RawDecode::Insn(mut i)) if i.row == RowId(57) => {
                i.row = RowId(58);
                RawDecode::Insn(i)
            }
            _ => d,
        }
    }
    fn load(&mut self, cfg: &Config, st: &MachineState, mem: &Memory) {
        self.model = cfg.model;
        let mut cfg = *cfg;
        if matches!(self.fault, Fault::NoSoftDual) {
            cfg.decode.soft_dual = false;
        }
        self.inner.load(&cfg, st, mem);
    }
    fn step(&mut self, lines: &Lines) -> Outcome {
        let l = match self.fault {
            Fault::NoInterrupts => Lines {
                request: [0, 0],
                nmi: false,
                ..*lines
            },
            _ => *lines,
        };
        self.inner.step(&l)
    }
    fn state(&self) -> MachineState {
        let mut s = self.inner.state();
        if matches!(self.fault, Fault::Carry) {
            let (r, b) = place(self.model, Flag::Carry).expect("CARRY");
            s.st[r] ^= 1 << b;
        }
        s
    }
    fn written(&self) -> (Vec<Addr>, Vec<Addr>) {
        self.inner.written()
    }
    fn data_word(&self, addr: Addr) -> u16 {
        let m = &self.inner.machine().mem;
        if matches!(self.fault, Fault::OddWrites) && addr & 1 == 1 && m.data.contains_key(&addr) {
            return ngfxe_c55x_ref::shared::background_word(m.seed, ngfxe_c55x_ref::shared::Space::Data, addr);
        }
        self.inner.data_word(addr)
    }
    fn io_word(&self, addr: Addr) -> u16 {
        self.inner.io_word(addr)
    }
}

fn broken(fault: Fault) -> Broken {
    Broken {
        inner: RefUnderTest::new(),
        fault,
        model: PageModel::Rev2,
    }
}

/// The decode differential: every row of both page models decodes the same on both sides, and the soft-dual packets of
/// both classes; random bytes too.
#[test]
fn decode_reference_against_itself() {
    let mut ut = RefUnderTest::new();
    let r = decode_differential(&mut ut, &both_models(), seed(), 8, 2000);
    clean(&r, "decode");
    // Table 6-1's rows and the two soft-dual classes in both models, the register's adopted encodings in those that have
    // them
    assert_eq!(r.rows.len(), 393 + DELTA_FORMS.len() + 2);
    let has = |m: PageModel| DELTA_FORMS.iter().filter(|f| f.is_in(m)).count();
    let rows = 2 * 393 + has(PageModel::Rev2) + has(PageModel::Lead3Mdp);
    let soft = 2 * 2 * 8 * SOFT_DUAL_WEIGHT as usize;
    assert_eq!(r.cases as usize, rows * 8 + soft + 2 * 2000);
    for f in SoftForm::ALL {
        assert_eq!(r.rows[&f.row().0].0 as usize, soft / 2, "{f:?}");
    }
    // every row's generated encodings decode (the reference's own round trip; a delta row stops under Lead3)
    assert!(r.ran * 10 > r.cases * 8, "{}", r.summary());
}

/// The row differential: one instruction per row from a random state, both page models; most rows must run (not stop)
/// for some case.
#[test]
fn rows_reference_against_itself() {
    let mut ut = RefUnderTest::new();
    let r = row_differential(&mut ut, &both_models(), seed(), 6);
    clean(&r, "rows");
    assert_eq!(r.rows.len(), 393 + DELTA_FORMS.len() + 2);
    // the soft-dual classes run from edge-biased states too (their packets reported under the classes' numbers)
    for f in SoftForm::ALL {
        let (cases, ran) = r.rows[&f.row().0];
        assert_eq!(cases, u64::from(2 * 6 * SOFT_DUAL_WEIGHT), "{f:?}");
        assert!(ran > 0, "{f:?} never ran ({})", r.summary());
    }
    let never_ran: Vec<u16> = r
        .rows
        .iter()
        .filter(|(row, (_, ran))| *ran == 0 && !is_copr(RowId(**row)))
        .map(|(row, _)| *row)
        .collect();
    // a row that never runs in either model (the Lead3 deltas run under Rev2) is a generator or model gap; the
    // coverage test holds every row to running on its own fixed seed, this one allows a few under another seed (TI's
    // hardware extensions' encodings stop here: a coprocessor this reference does not model)
    assert!(
        never_ran.len() <= 4,
        "rows that never ran: {never_ran:?} ({})",
        r.summary()
    );
}

/// The program differential: random programs; they must run for a while on average.
#[test]
fn programs_reference_against_itself() {
    let mut ut = RefUnderTest::new();
    let r = program_differential(&mut ut, &both_models(), seed(), 24, 12, 150);
    clean(&r, "programs");
    assert!(r.ran > r.cases * 60, "programs stop too early: {}", r.summary());
}

/// The program differential under `Lead3Mdp`, whose programs carry soft-dual packets of both classes by default (the
/// delta register adopts them; `tests/soft_dual.rs` counts the packets they run): more programs than the mixed run, the
/// same bar.
#[test]
fn programs_with_soft_dual_packets() {
    let cfg = Config::new(PageModel::Lead3Mdp);
    assert!(cfg.decode.soft_dual);
    let mut ut = RefUnderTest::new();
    let r = program_differential(&mut ut, &[cfg], seed(), 48, 12, 150);
    clean(&r, "programs soft-dual");
    assert!(r.ran > r.cases * 60, "programs stop too early: {}", r.summary());
}

/// The mode matrices: both matrices, a sample of rows.
#[test]
fn modes_reference_against_itself() {
    let mut ut = RefUnderTest::new();
    let r = mode_matrices(&mut ut, &both_models(), seed(), 1, 25);
    clean(&r, "modes");
    assert!(r.ran * 10 > r.cases * 8, "{}", r.summary());
}

/// Each driver catches a machine broken on purpose.
#[test]
fn drivers_catch_broken_machines() {
    let cfgs = both_models();
    let r = decode_differential(&mut broken(Fault::Decode), &cfgs, seed(), 4, 0);
    assert!(
        r.mismatches > 0 && r.first[0].row == 57,
        "the decode differential missed a wrong row"
    );
    let r = row_differential(&mut broken(Fault::Carry), &cfgs[..1], seed(), 1);
    assert!(r.mismatches > 0, "the row differential missed a flipped CARRY");
    let r = row_differential(&mut broken(Fault::OddWrites), &cfgs[..1], seed(), 2);
    assert!(r.mismatches > 0, "the row differential missed dropped writes");
    let r = program_differential(&mut broken(Fault::NoInterrupts), &cfgs[..1], seed(), 12, 10, 150);
    assert!(
        r.mismatches > 0,
        "the program differential missed a machine that takes no interrupt"
    );
    let r = mode_matrices(&mut broken(Fault::Carry), &cfgs[1..], seed(), 1, 60);
    assert!(r.mismatches > 0, "the mode matrices missed a flipped CARRY");
    // a machine without the soft-dual form: each driver finds it under the Lead3, the decode's under revision 2 too
    let r = decode_differential(&mut broken(Fault::NoSoftDual), &cfgs[1..], seed(), 1, 0);
    assert!(r.mismatches > 0 && r.first.iter().all(|m| SoftForm::of_row(RowId(m.row)).is_some()));
    let r = row_differential(&mut broken(Fault::NoSoftDual), &cfgs[1..], seed(), 1);
    assert!(
        r.mismatches > 0,
        "the row differential missed a machine without soft-dual packets"
    );
    let r = program_differential(&mut broken(Fault::NoSoftDual), &cfgs[1..], seed(), 12, 12, 150);
    assert!(
        r.mismatches > 0,
        "the program differential missed a machine without soft-dual packets"
    );
    let r = mode_matrices(&mut broken(Fault::NoSoftDual), &cfgs[1..], seed(), 1, 1000);
    assert!(
        r.mismatches > 0,
        "the mode matrices missed a machine without soft-dual packets"
    );
    let r = decode_differential(&mut broken(Fault::NoSoftDual), &cfgs[..1], seed(), 1, 0);
    assert!(
        r.mismatches > 0,
        "revision 2 has the packets of Table 6-1's rows (R2-SOFT-DUAL)"
    );
}

/// The drivers are deterministic: one seed, one report; another seed, other cases.
#[test]
fn drivers_are_deterministic() {
    let cfgs = both_models();
    let run = |seed| {
        let mut ut = RefUnderTest::new();
        let mut r = row_differential(&mut ut, &cfgs, seed, 1);
        r.merge(program_differential(&mut ut, &cfgs, seed, 4, 8, 60));
        r
    };
    let (x, y, z) = (run(seed()), run(seed()), run(seed() ^ 1));
    assert_eq!(x, y);
    assert_ne!((x.steps, x.ran, &x.rows), (z.steps, z.ran, &z.rows));
}
