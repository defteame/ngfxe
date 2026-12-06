// SPDX-License-Identifier: MPL-2.0

//! The D unit's tests.
//!
//! - The vectors ([`V`], one file per module): single instructions on the bare harness, each expectation a literal
//!   hand-derived from the cited page's operation text in SPRU374G, never from its worked example (tested apart, so
//!   the two share no expectation). Every vector runs on [`Config::rev2`] and [`Config::lead3`]; modes are set through
//!   [`Exec::set_mode`], never by bit number, so a mode the Lead3's layout does not place skips the vector there.
//! - The coverage check: every row the D unit registers has a vector.
//! - The mode matrices (`modes`): the arithmetic classes across the mode bits that apply to them.
//!
//! The harness: 128 KiB of RAM (data words `0x0000`–`0xFFFF`, the MMRs below `0x60`), the instruction at [`CODE`],
//! the operands at data words `0x0200` up, through `*abs16(#k16)` (DPH or MDP 0 at reset) or an auxiliary register
//! (page 0 at reset in both page models).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_isa_c55x::decode::RowId;
use ngfxe_isa_c55x::encode::{encode_bits, row_of};
use ngfxe_isa_c55x::table::{ROWS, Role};

use crate::config::Config;
use crate::exec::Exec;
use crate::fault::{Fault, Faults};
use crate::harness::BareBus;
use crate::status::Mode;
use crate::unit::{Table, UNITS};
use crate::{Lead3, Step, Trip};

mod acc;
mod alu;
mod mac;
mod mem;
mod modes;
mod shift;
mod special;

/// Where the code sits (program byte).
pub(super) const CODE: u32 = 0x1000;

/// One vector: a row with its fields, the state before, the state it must leave.
#[derive(Clone, Copy, Debug)]
pub(super) struct V {
    /// The page the expectation comes from.
    pub(super) cite: &'static str,
    /// The row's pattern (`ngfxe-isa-c55x`'s table).
    pub(super) row: &'static str,
    /// Its fields.
    pub(super) f: &'static [(u8, u32)],
    /// The memory operand's extension.
    pub(super) ext: Option<u32>,
    /// Modes and flags before (after the baseline [`BASE`]).
    pub(super) modes: &'static [(Mode, bool)],
    /// Accumulators before.
    pub(super) ac: &'static [(u8, u64)],
    /// T registers before.
    pub(super) t: &'static [(u8, u16)],
    /// Auxiliary registers before.
    pub(super) ar: &'static [(u8, u16)],
    /// CDP before.
    pub(super) cdp: Option<u16>,
    /// TRN0, TRN1 before.
    pub(super) trn: &'static [(u8, u16)],
    /// Data words before.
    pub(super) mem: &'static [(u32, u16)],
    /// Accumulators after.
    pub(super) want_ac: &'static [(u8, u64)],
    /// T registers after.
    pub(super) want_t: &'static [(u8, u16)],
    /// Auxiliary registers after.
    pub(super) want_ar: &'static [(u8, u16)],
    /// TRN0, TRN1 after.
    pub(super) want_trn: &'static [(u8, u16)],
    /// Data words after.
    pub(super) want_mem: &'static [(u32, u16)],
    /// Flags after.
    pub(super) want: &'static [(Mode, bool)],
    /// The instruction must stop, its report containing this text.
    pub(super) stops: Option<&'static str>,
}

impl V {
    /// Nothing set, nothing checked.
    pub(super) const E: V = V {
        cite: "",
        row: "",
        f: &[],
        ext: None,
        modes: &[],
        ac: &[],
        t: &[],
        ar: &[],
        cdp: None,
        trn: &[],
        mem: &[],
        want_ac: &[],
        want_t: &[],
        want_ar: &[],
        want_trn: &[],
        want_mem: &[],
        want: &[],
        stops: None,
    };
}

/// The modes every vector starts from.
pub(super) const BASE: [(Mode, bool); 10] = [
    (Mode::C54cm, false),
    (Mode::M40, false),
    (Mode::Sxmd, true),
    (Mode::Satd, false),
    (Mode::Sata, false),
    (Mode::Frct, false),
    (Mode::Rdm, false),
    (Mode::Smul, false),
    (Mode::C16, false),
    (Mode::Sst, false),
];

/// A machine's name and its configuration.
pub(super) type Machine = (&'static str, fn() -> Config);

/// The two machines, by name.
pub(super) const MACHINES: [Machine; 2] = [("rev2", Config::rev2), ("lead3", Config::lead3)];

/// The bytes of row `bits` with `fields` and `ext`.
pub(super) fn asm(bits: &str, fields: &[(u8, u32)], ext: Option<u32>) -> Vec<u8> {
    let e = encode_bits(bits, fields, false, ext, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
    e.bytes().to_vec()
}

/// A core running `code` at [`CODE`] on 128 KiB of RAM.
pub(super) fn machine(cfg: Config, code: &[u8]) -> (Lead3<BareBus>, BareBus) {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.load(CODE, code);
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    (c, bus)
}

/// Sets mode `m` through the frame's accessor; whether the layout holds it at `v` afterwards.
pub(super) fn set(c: &mut Lead3<BareBus>, bus: &mut BareBus, m: Mode, v: bool) -> bool {
    Exec::new(&mut c.core, bus, CODE, CODE).set_mode(m, v);
    c.mode(m) == v
}

/// Writes data word `w`.
pub(super) fn poke(bus: &mut BareBus, w: u32, v: u16) {
    bus.load(w << 1, &v.to_be_bytes());
}

/// Why a vector did not run on a machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skip {
    /// The layout does not hold this mode at the value the vector needs.
    Mode(Mode),
}

/// Runs vector `v` on `cfg`: the failures as text, or the skip.
pub(super) fn run(v: &V, cfg: Config) -> Result<Vec<String>, Skip> {
    run_with(v, cfg, Faults::NONE)
}

/// [`run`] with the mutation tests' `faults` planted.
pub(super) fn run_with(v: &V, cfg: Config, faults: Faults) -> Result<Vec<String>, Skip> {
    let (mut c, mut bus) = machine(cfg, &asm(v.row, v.f, v.ext));
    c.set_faults(faults);
    for &(m, b) in BASE.iter().chain(v.modes) {
        if !set(&mut c, &mut bus, m, b) {
            return Err(Skip::Mode(m));
        }
    }
    {
        let r = c.regs_mut();
        for &(n, x) in v.ac {
            r.ac[usize::from(n)] = x;
        }
        for &(n, x) in v.t {
            r.t[usize::from(n)] = x;
        }
        for &(n, x) in v.ar {
            r.ar[usize::from(n)] = x;
        }
        for &(n, x) in v.trn {
            r.trn[usize::from(n)] = x;
        }
        if let Some(x) = v.cdp {
            r.cdp = x;
        }
    }
    for &(w, x) in v.mem {
        poke(&mut bus, w, x);
    }
    let mut bad = Vec::new();
    let s = c.step(&mut bus);
    match (v.stops, s) {
        (Some(text), Step::Stopped) => {
            let rep = c.stopped().map(|r| format!("{r}")).unwrap_or_default();
            if !rep.contains(text) {
                bad.push(format!("stopped with {rep:?}, expected {text:?}"));
            }
            return Ok(bad);
        }
        (Some(text), s) => {
            bad.push(format!("{s:?}, expected a stop with {text:?}"));
            return Ok(bad);
        }
        (None, Step::Ran) => {}
        (None, s) => {
            bad.push(format!("{s:?}: {:?}", c.stopped()));
            return Ok(bad);
        }
    }
    let r = *c.regs();
    for &(n, x) in v.want_ac {
        if r.ac[usize::from(n)] != x {
            bad.push(format!("AC{n} = {:010X}h, expected {x:010X}h", r.ac[usize::from(n)]));
        }
    }
    for &(n, x) in v.want_t {
        if r.t[usize::from(n)] != x {
            bad.push(format!("T{n} = {:04X}h, expected {x:04X}h", r.t[usize::from(n)]));
        }
    }
    for &(n, x) in v.want_ar {
        if r.ar[usize::from(n)] != x {
            bad.push(format!("AR{n} = {:04X}h, expected {x:04X}h", r.ar[usize::from(n)]));
        }
    }
    for &(n, x) in v.want_trn {
        if r.trn[usize::from(n)] != x {
            bad.push(format!("TRN{n} = {:04X}h, expected {x:04X}h", r.trn[usize::from(n)]));
        }
    }
    for &(w, x) in v.want_mem {
        let got = bus.word(w).unwrap_or(0);
        if got != x {
            bad.push(format!("word {w:04X}h = {got:04X}h, expected {x:04X}h"));
        }
    }
    for &(m, b) in v.want {
        if c.mode(m) != b {
            bad.push(format!("{m:?} = {}, expected {b}", c.mode(m)));
        }
    }
    Ok(bad)
}

/// Every vector of every module.
fn all() -> Vec<&'static V> {
    [alu::V, shift::V, mac::V, mem::V, acc::V, special::V]
        .iter()
        .flat_map(|vs| vs.iter())
        .collect()
}

/// Runs `vs` on both machines: every vector must pass wherever it runs, and run on the revision-2 machine.
pub(super) fn check(vs: &[&V]) {
    let mut bad = Vec::new();
    for v in vs {
        for (name, cfg) in MACHINES {
            match run(v, cfg()) {
                Ok(f) if f.is_empty() => {}
                Ok(f) => bad.push(format!("{} [{}] on {name}: {}", v.cite, v.row, f.join("; "))),
                Err(Skip::Mode(m)) if name == "rev2" => {
                    bad.push(format!("{} [{}]: revision 2 cannot hold {m:?}", v.cite, v.row));
                }
                Err(_) => {}
            }
        }
    }
    assert!(bad.is_empty(), "{} failing:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn the_vectors_pass_on_both_machines() {
    check(&all());
}

#[test]
fn every_d_unit_row_has_a_vector() {
    let t: Table<BareBus> = Table::new();
    let covered: Vec<RowId> = all().iter().filter_map(|v| row_of(v.row).map(|i| i as RowId)).collect();
    let missing: Vec<&str> = (0..ROWS.len())
        .filter(|&i| ROWS[i].role == Role::Insn && t.owner(i as RowId) == Some(UNITS[0]))
        .filter(|&i| !covered.contains(&(i as RowId)))
        .map(|i| ROWS[i].bits)
        .collect();
    assert!(
        missing.is_empty(),
        "{} D-unit rows without a vector: {missing:#?}",
        missing.len()
    );
}

#[test]
fn the_lead3_layout_places_the_d_unit_modes() {
    // the D-unit modes with no place in the Lead3's layout (the delta register's per-bit table, `L3-ST1-BIT5`,
    // `L3-IDLE-HANDSHAKE`) read 0 there; M40, SATD, FRCT and SMUL are ST1_55 bits 2, 1, 3 and 5, in US 6,658,578's mode
    // order (`L3-ST1-LAYOUT`)
    let unplaced: Vec<Mode> = BASE
        .iter()
        .map(|&(m, _)| m)
        .filter(|&m| {
            let (mut c, mut bus) = machine(Config::lead3(), &[]);
            !(set(&mut c, &mut bus, m, true) && set(&mut c, &mut bus, m, false))
        })
        .collect();
    assert_eq!(
        unplaced,
        [Mode::C54cm, Mode::Sst],
        "the Lead3 layout changed: re-mark the vectors"
    );
    for m in unplaced {
        let (c, _) = machine(Config::lead3(), &[]);
        assert!(!c.mode(m), "{m:?} reads 0 on the Lead3");
    }
}

#[test]
fn a_coefficient_access_trips_where_mdp05_would_differ() {
    // MPYM *abs16(#210h), *CDP, AC1 (p. 5-329): CDP addresses in MDP's page on the Lead3 (`L3-CDP-PAGE`); the tripwire
    // counts the access where MDP05, the other reading, holds another page; revision 2 pages CDP by CDPH
    for (cfg, mdp05, trips) in [(Config::lead3(), 1, 1), (Config::lead3(), 0, 0), (Config::rev2(), 1, 0)] {
        let code = asm(
            "11010001 MMMMMMMM Urdd00cc",
            &[(b'M', 0x11), (b'd', 1), (b'c', 0)],
            Some(0x210),
        );
        let (mut c, mut bus) = machine(cfg, &code);
        c.regs_mut().cdp = 0x211;
        c.regs_mut().mdp05 = mdp05;
        poke(&mut bus, 0x210, 3);
        poke(&mut bus, 0x211, 4);
        assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
        assert_eq!(c.regs().ac[1], 12);
        assert_eq!(c.tripwires().count(Trip::CdpPage), trips, "{cfg:?}, MDP05 = {mdp05}");
    }
}

#[test]
fn the_d_unit_mutants_are_killed_by_the_vectors() {
    // the mutation tests' domain mutants at the D unit's sites, planted one at a time: each must fail a vector
    for f in [
        Fault::SatBound,
        Fault::SignExtend,
        Fault::AcovIndex,
        Fault::CarryBit,
        Fault::ShiftCount,
        Fault::RoundConst,
    ] {
        let killed = all().iter().any(|v| {
            MACHINES
                .iter()
                .any(|(_, cfg)| matches!(run_with(v, cfg(), Faults::NONE.with(f)), Ok(bad) if !bad.is_empty()))
        });
        assert!(killed, "{f:?} survives the vectors");
    }
}
