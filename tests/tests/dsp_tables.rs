// SPDX-License-Identifier: MPL-2.0

//! The table reach on the tested builds' dies. The reached code's indirect transfers are resolved statically
//! (`ngfxe-fw-analyze::c55x::tables`): the compiler's switch jump tables, and the function tables a state variable
//! indexes, whose entries come from the C runtime's initialisation records. The descent repeats through them until no
//! new table appears. Checked:
//!
//! - every switch (`B ACx`) of the table reach resolves to a table; only calls through an accumulator (`CALL ACx`,
//!   callbacks the code reads from structures) stay open;
//! - the table reach is as self-consistent as the vector reach: no branch target inside another instruction, no two
//!   decodes sharing a byte, no target on a pair's second half and none in no store, and every stop at a head SPRU374G
//!   leaves unassigned or at a listed delta;
//! - the table reach holds the vector reach, and every table's entries;
//! - each build's tables and table reach match the hash-only golden (`tests/golden/lle/table-reach.tsv`).
//!   `NGFXE_TRIAL_RECORD` re-records it.
//!
//! An absent die (`ngfxe factory`'s, in `NGFXE_CACHE`) is a loud skip.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ngfxe_fw_analyze::c55x::{Indirect, Options, Reach, TableKind, descend, descend_with_tables};
use ngfxe_fw_mcu::dsp::{Flash, Program, dsp_image};
use ngfxe_isa_c55x::decode::Unknown;
use ngfxe_isa_c55x::table::{Cite, ROWS};
use ngfxe_testkit::golden;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::fail;
use ngfxe_tests::lead3::stop_key;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::builds;
use ngfxe_tests::sha16;

const GOLDEN: &str = include_str!("../golden/lle/table-reach.tsv");
const RECORD: &str = "table-reach.tsv";

/// The heads SPRU374G Table 6-1 leaves unassigned.
const UNASSIGNED: [u8; 19] = [
    0x0A, 0x0B, 0x6B, 0x88, 0x89, 0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0x8F, 0x93, 0x97, 0x9B, 0xB9, 0xBA, 0xFD, 0xFE, 0xFF,
];

/// The tables and the open sites, canonically: one line each, in site order.
fn tables_text(ind: &Indirect) -> String {
    let mut s = String::new();
    for t in &ind.tables {
        let kind = match t.kind {
            TableKind::Switch => "switch",
            TableKind::Functions => "functions",
        };
        let _ = write!(
            s,
            "{:06X} {kind} {:06X} {}",
            t.site,
            t.base,
            if t.bounded { "bounded" } else { "open-ended" }
        );
        for e in &t.entries {
            let _ = write!(s, " {e:06X}");
        }
        s.push('\n');
    }
    for o in &ind.open {
        let _ = writeln!(s, "{:06X} open {}", o.site, if o.call { "call" } else { "jump" });
    }
    s
}

fn tables_row(ind: &Indirect) -> String {
    let of = |k: TableKind| ind.tables.iter().filter(move |t| t.kind == k);
    let mut bases: Vec<u32> = ind.tables.iter().map(|t| t.base).collect();
    bases.sort_unstable();
    bases.dedup();
    format!(
        "switch {} bounded {} entries {} functions {} entries {} distinct {} open-calls {} open-jumps {} sha {}",
        of(TableKind::Switch).count(),
        of(TableKind::Switch).filter(|t| t.bounded).count(),
        of(TableKind::Switch).map(|t| t.entries.len()).sum::<usize>(),
        of(TableKind::Functions).count(),
        of(TableKind::Functions).map(|t| t.entries.len()).sum::<usize>(),
        bases.len(),
        ind.open.iter().filter(|o| o.call).count(),
        ind.open.iter().filter(|o| !o.call).count(),
        sha16(tables_text(ind))
    )
}

fn reach_row(r: &Reach) -> String {
    let mut stops: BTreeMap<String, u32> = BTreeMap::new();
    for (_, u) in r.stops() {
        *stops.entry(stop_key(u)).or_default() += 1;
    }
    let text = r.sites.iter().fold(String::new(), |mut s, (a, x)| {
        let _ = writeln!(s, "{a:06X} {:06X} {}", x.flash, x.insn.len);
        s
    });
    format!(
        "insns {} bytes {} covered {} stops {} [{}] sha {}",
        r.instructions(),
        r.bytes(),
        r.covered().len(),
        r.stops().len(),
        stops
            .iter()
            .map(|(k, v)| format!("{k}:{v}"))
            .collect::<Vec<_>>()
            .join(" "),
        sha16(&text)
    )
}

fn check(c: &mut Checks, vectors: &Reach, reach: &Reach, ind: &Indirect) -> Result<(), Failed> {
    c.eq(
        "switches left open",
        ind.open.iter().filter(|o| !o.call).map(|o| o.site).collect::<Vec<_>>(),
        vec![],
    )?;
    c.eq("branch targets inside another instruction", reach.overlaps(), vec![])?;
    c.eq("decodes sharing a byte", reach.shared_starts(), vec![])?;
    c.eq("targets on a pair's second half", reach.into_pairs(), vec![])?;
    c.eq("targets in no store", reach.unmapped.len(), 0)?;
    for (at, u) in reach.stops() {
        let listed = matches!(u, Unknown::Listed(_, r) if matches!(ROWS[r as usize].cite, Cite::Delta(_)));
        c.ok(
            &format!("the stop at {at:06X} is at an unassigned head or a listed delta ({u:?})"),
            matches!(u, Unknown::Head(h) if UNASSIGNED.contains(&h)) || listed,
        )?;
    }
    c.ok(
        "the table reach holds the vector reach",
        vectors.sites.keys().all(|a| reach.sites.contains_key(a)),
    )?;
    c.ok(
        "the table reach holds every table's entries",
        ind.tables
            .iter()
            .flat_map(|t| &t.entries)
            .all(|e| reach.sites.contains_key(e)),
    )?;
    c.ok(
        "a function table resolved",
        ind.tables.iter().any(|t| t.kind == TableKind::Functions),
    )?;
    Ok(())
}

fn table_reach(build: &'static str, name: String) -> Trial {
    trial::on_die(&name, build, false, move |c| {
        let img = read_image(build)?;
        let d = dsp_image(&img).map_err(|e| fail(format!("{build}: {e}")))?;
        let program = Program::new(Flash::of(&img).map_err(fail)?, &d.boot.sections);
        let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
        let vectors = descend(&program, &seeds, &Options::LEAD3);
        let (reach, ind) = descend_with_tables(&program, &seeds, &Options::LEAD3, d.boot.cinit.as_ref());
        check(c, &vectors, &reach, &ind)?;
        let rows = [("tables", tables_row(&ind)), ("table-reach", reach_row(&reach))];
        if golden::recording() {
            for (k, v) in &rows {
                golden::record_line(RECORD, &format!("{build}\t{k}\t{v}")).map_err(fail)?;
            }
            c.ok("recorded", true)?;
        } else {
            let want = golden::rows(GOLDEN, build, "");
            for (k, v) in &rows {
                c.eq(&format!("golden {k}"), Some(v), want.get(*k))?;
            }
            c.eq("golden rows", want.len(), rows.len())?;
        }
        Ok(())
    })
}

fn main() {
    trial::run_within_jobs(
        builds()
            .into_iter()
            .map(|b| table_reach(b, format!("table reach {b}")))
            .collect(),
    );
}
