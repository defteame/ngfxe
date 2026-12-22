// SPDX-License-Identifier: MPL-2.0

//! `check-debt`: every model below its target rung has a row in the fidelity-debt register, and the register says what
//! the code says.
//!
//! A model declares its rung in code as a literal, `const FIDELITY: Fidelity = Fidelity { device: "cbus", rung:
//! Rung::L1, target: Rung::L2, … }`. The shape is fixed and anything else is a finding, so the check cannot be
//! vacuous. **A debt row that is not a model's own `FIDELITY`** (a node's seam, a stand-in, a shortcut no device
//! answers for) is an entry of its module's list, beside the code it describes: `const DEBT: &[Fidelity] =
//! &[Fidelity { … }, …];`, private and `#[expect(dead_code)]` with its reason (only this check reads it). The register
//! is the table between `<!-- DEBT-TABLE-BEGIN -->` and
//! `-END -->` in [`REGISTER`]; its `device` column's first code span is the row's key, **`<crate>::<device>`**: the
//! crate is read from the declaration's path, so two crates may each declare a device of one name, and each has its own
//! row.
//!
//! Findings: a declaration that is not the literal shape; a model below its target without a row; a row whose rung or
//! target disagrees with the code; a row not keyed `<crate>::<device>`; a row marked ported where that crate declares no
//! such device; **a DSP slot a registered build declares `Null`** (its core held in reset:
//! `ngfxe_catalogue::dsp::null_slots`) while the register has no [`DSP_NULL`] row, or a row that does not name the
//! slot (its build and path, `rh20-v0515 upp.dsp`);
//! - a node a pairing declares absent (`ngfxe_catalogue::dsp::absent_nodes`) that the [`NODE_ABSENT`] row does not name
//!   (its board and id, `ra2-r1 ape`).
//!
//! **Does not see**: a model that declares no `FIDELITY` at all. (The register's table is held to its two markers and
//! its `ported` column: a table without them fails.)

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};

use crate::util::{report::Report, tree::Source, tree::files_where};

use crate::util::report::Check;

/// `check-debt`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-debt", check, self_test);

pub(crate) const REGISTER: &str = "docs/reference/known-limitations.md";

/// The row a declared `Null` DSP slot owes: what a phone loses with a DSP's core held in reset.
pub(crate) const DSP_NULL: &str = "dsp-null";

/// The row a node declared absent owes: what a phone loses without it.
pub(crate) const NODE_ABSENT: &str = "node-absent";

/// One `Fidelity { … }` literal found in code.
#[derive(Debug, PartialEq, Eq)]
struct Decl {
    path: String,
    line: usize,
    device: String,
    rung: u8,
    target: u8,
}

impl Decl {
    /// The declaration's row in the register.
    fn key(&self) -> String {
        format!("{}::{}", crate_of(&self.path), self.device)
    }
}

/// The crate a source file is in: the directory that holds the file's `src/`.
fn crate_of(path: &str) -> &str {
    let tree = path.strip_prefix("src/").unwrap_or(path);
    tree.split_once("/src/")
        .map_or("", |(dir, _)| dir.rsplit('/').next().unwrap_or(dir))
}

/// One register row.
#[derive(Debug)]
struct Row {
    /// Its key: `<crate>::<device>`, or the name of a row that is no model's ([`DSP_NULL`], [`NODE_ABSENT`]).
    key: String,
    rung: Option<u8>,
    target: Option<u8>,
    ported: String,
    /// The whole row's text, for what a [`DSP_NULL`] or [`NODE_ABSENT`] row names.
    text: String,
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-debt");
    let reg = std::fs::read_to_string(root.join(REGISTER)).with_context(|| format!("cannot read {REGISTER}"))?;
    let rows = parse_register(&reg, &mut r);
    let mut decls = Vec::new();
    for f in files_where(root, Source::Worktree, |p| {
        p.starts_with("src/") && p.contains("/src/") && p.ends_with(".rs")
    })? {
        let text = String::from_utf8_lossy(&f.data);
        decls.extend(scan(&f.path, &text, &mut r));
    }
    judge(&decls, &rows, &mut r);
    let nulls = ngfxe_catalogue::dsp::null_slots(&ngfxe_catalogue::CATALOGUE);
    judge_null(&nulls, &rows, &mut r);
    let absent = ngfxe_catalogue::dsp::absent_nodes(&ngfxe_catalogue::CATALOGUE);
    judge_absent(&absent, &rows, &mut r);
    r.note(format!(
        "{} model declarations, {} register rows, {} DSP slot(s) a build declares Null, {} node(s) declared absent",
        decls.len(),
        rows.len(),
        nulls.len(),
        absent.len()
    ));
    Ok(r)
}

/// Every DSP slot a registered build declares `Null` — `(build id, slot path)` — is named by the [`DSP_NULL`] row.
fn judge_null(nulls: &[(&str, String)], rows: &[Row], r: &mut Report) {
    if nulls.is_empty() {
        return;
    }
    let Some(row) = rows.iter().find(|row| row.key == DSP_NULL) else {
        r.fail(format!(
            "{} DSP slot(s) a registered build declares Null ({}), and {REGISTER} has no `{DSP_NULL}` row",
            nulls.len(),
            nulls
                .iter()
                .map(|(b, p)| format!("{b} {p}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        return;
    };
    for (build, path) in nulls {
        if !row.text.contains(&format!("{build} {path}")) {
            r.fail(format!(
                "{REGISTER}: the `{DSP_NULL}` row does not name `{build} {path}`, a slot its build declares Null"
            ));
        }
    }
}

/// Every node a pairing declares absent — `(board id, node id)` — is named by the [`NODE_ABSENT`] row.
fn judge_absent(absent: &[(&str, &str)], rows: &[Row], r: &mut Report) {
    let row = rows.iter().find(|row| row.key == NODE_ABSENT);
    for (board, node) in absent {
        if !row.is_some_and(|row| row.text.contains(&format!("{board} {node}"))) {
            r.fail(format!(
                "{REGISTER}: no `{NODE_ABSENT}` row names `{board} {node}`, a node its pairing declares absent"
            ));
        }
    }
}

fn rung(s: &str) -> Option<u8> {
    match s.trim().trim_start_matches("Rung::") {
        "L0" => Some(0),
        "L1" => Some(1),
        "L2" => Some(2),
        "L3" => Some(3),
        _ => None,
    }
}

/// The `Fidelity { … }` literals of one file (comments blanked; the type's own `struct Fidelity {` is skipped).
fn scan(path: &str, text: &str, r: &mut Report) -> Vec<Decl> {
    let code = crate::util::lex::without_comments(text);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("Fidelity {").map(|i| i + from) {
        from = at + 1;
        let before = code[..at].trim_end();
        let prev_ident_char = code[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if before.ends_with("struct") || before.ends_with("impl") || prev_ident_char {
            continue;
        }
        let line = code[..at].bytes().filter(|&c| c == b'\n').count() + 1;
        let body_start = at + "Fidelity {".len();
        let Some(close) = code[body_start..].find('}') else {
            r.fail(format!("{path}:{line}: unterminated `Fidelity {{`"));
            break;
        };
        let body = &code[body_start..body_start + close];
        let mut fields: BTreeMap<&str, &str> = BTreeMap::new();
        for part in body.split(',') {
            if let Some((k, v)) = part.split_once(':') {
                fields.insert(k.trim(), v.trim());
            }
        }
        let device = fields
            .get("device")
            .and_then(|v| v.strip_prefix('"').and_then(|v| v.strip_suffix('"')))
            .filter(|v| !v.is_empty() && !v.contains('"'));
        let (rn, tg) = (
            fields.get("rung").and_then(|v| rung(v)),
            fields.get("target").and_then(|v| rung(v)),
        );
        match (device, rn, tg) {
            (Some(d), Some(rn), Some(tg)) => out.push(Decl {
                path: path.to_owned(),
                line,
                device: d.to_owned(),
                rung: rn,
                target: tg,
            }),
            _ => r.fail(format!(
                "{path}:{line}: `Fidelity {{ … }}` must be a literal with `device: \"name\"`, `rung: Rung::Ln` and \
                 `target: Rung::Ln` (the checker refuses any other shape so that it cannot pass vacuously)"
            )),
        }
    }
    out
}

fn parse_register(text: &str, r: &mut Report) -> Vec<Row> {
    let begin = "<!-- DEBT-TABLE-BEGIN -->";
    let end = "<!-- DEBT-TABLE-END -->";
    let Some(table) = text
        .split_once(begin)
        .and_then(|(_, rest)| rest.split_once(end))
        .map(|(t, _)| t)
    else {
        r.fail(format!("{REGISTER}: the table markers are missing"));
        return Vec::new();
    };
    let mut header: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    for line in table.lines().map(str::trim).filter(|l| l.starts_with('|')) {
        let cells: Vec<String> = line.trim_matches('|').split('|').map(|c| c.trim().to_owned()).collect();
        if header.is_empty() {
            header = cells;
            continue;
        }
        if cells.iter().all(|c| c.chars().all(|ch| ch == '-' || ch == ':')) {
            continue;
        }
        let col = |name: &str| {
            header
                .iter()
                .position(|h| h == name)
                .and_then(|i| cells.get(i))
                .cloned()
        };
        let device_cell = col("device").unwrap_or_default();
        let key = device_cell
            .split('`')
            .nth(1)
            .map_or_else(|| device_cell.clone(), str::to_owned);
        if key != DSP_NULL && key != NODE_ABSENT && !key.contains("::") {
            r.fail(format!("{REGISTER}: row `{key}` is not keyed `<crate>::<device>`"));
        }
        rows.push(Row {
            key,
            rung: col("rung").as_deref().and_then(rung),
            target: col("target").as_deref().and_then(rung),
            ported: col("ported").unwrap_or_default(),
            text: line.to_owned(),
        });
    }
    if !header.iter().any(|h| h == "ported") {
        r.fail(format!("{REGISTER}: the table has no `ported` column"));
    }
    rows
}

fn judge(decls: &[Decl], rows: &[Row], r: &mut Report) {
    for d in decls {
        let key = d.key();
        let row = rows.iter().find(|row| row.key == key);
        if d.rung < d.target {
            match row {
                None => r.fail(format!(
                    "{}:{}: `{key}` is at L{} below its target L{} and has no row in {REGISTER}",
                    d.path, d.line, d.rung, d.target
                )),
                Some(row) if row.rung != Some(d.rung) || row.target != Some(d.target) => r.fail(format!(
                    "{}:{}: `{key}` is L{} → L{} in code but the register row says {:?} → {:?}",
                    d.path, d.line, d.rung, d.target, row.rung, row.target
                )),
                Some(_) => {}
            }
        } else if let Some(row) = row
            && row.ported.to_ascii_lowercase().starts_with("yes")
        {
            r.note(format!(
                "`{key}` has reached its target (L{}) in code: its register row can be closed",
                d.target
            ));
        }
    }
    for row in rows {
        let ported = row.ported.to_ascii_lowercase();
        if ported.starts_with("yes") && !decls.iter().any(|d| d.key() == row.key) {
            r.fail(format!(
                "{REGISTER}: row `{}` says `{}` but that crate declares no `Fidelity` of that device",
                row.key, row.ported
            ));
        }
    }
}

/// Negative controls: a model below target without a row, a disagreeing row, a stale `ported` row, a row that names
/// another crate's device, a row with no crate in its key and a non-literal declaration are each found; a model with a
/// matching row, one at its target and two crates' devices of one name pass; each entry of a module's `DEBT` list is a
/// declaration (one without its row is found, one with its row passes).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-debt --self-test");
    let register = "<!-- DEBT-TABLE-BEGIN -->\n\
        | device | rung | target | faking | ported |\n|---|---|---|---|---|\n\
        | `ngfxe-a::cbus` | L1 | L2 | x | yes |\n\
        | `ngfxe-a::uem` | L1 | L3 | x | no |\n\
        | `ngfxe-a::ghost` | L0 | L1 | x | yes |\n\
        | `ngfxe-a::tc` | L1 | L2 | x | yes |\n\
        | `ngfxe-a::irq` | L0 | L1 | x | yes |\n\
        | `ngfxe-b::tc` | L0 | L1 | x | yes |\n\
        | `ngfxe-b::cbus` | L1 | L2 | x | yes |\n\
        | `nokey` | L1 | L2 | x | no |\n\
        <!-- DEBT-TABLE-END -->\n";
    const A: &str = "src/emulator/libs/hardware/ngfxe-a/src/a.rs";
    let code = "pub struct Fidelity { pub device: &'static str }\n\
        const A: Fidelity = Fidelity { device: \"cbus\", rung: Rung::L1, target: Rung::L2 };\n\
        const B: Fidelity = Fidelity { device: \"uem\", rung: Rung::L1, target: Rung::L2 };\n\
        const C: Fidelity = Fidelity { device: \"brain\", rung: Rung::L1, target: Rung::L2 };\n\
        const D: Fidelity = Fidelity { device: \"pll\", rung: Rung::L2, target: Rung::L2 };\n\
        const E: Fidelity = Fidelity { device: NAME, rung: Rung::L1, target: Rung::L2 };\n\
        const F: Fidelity = Fidelity { device: \"tc\", rung: Rung::L1, target: Rung::L2 };\n\
        const DEBT: &[Fidelity] = &[\n\
            Fidelity { device: \"dma\", rung: Rung::L1, target: Rung::L2 },\n\
            Fidelity { device: \"irq\", rung: Rung::L0, target: Rung::L1 },\n\
        ];\n";
    let mut got = Report::new("inner");
    let rows = parse_register(register, &mut got);
    let mut decls = scan(A, code, &mut got);
    decls.extend(scan(
        "src/emulator/libs/hardware/ngfxe-b/src/tc.rs",
        "const T: Fidelity = Fidelity { device: \"tc\", rung: Rung::L0, target: Rung::L1 };\n",
        &mut got,
    ));
    judge(&decls, &rows, &mut got);
    let expect = [
        ("a.rs:3: `ngfxe-a::uem` is L1 → L2 in code", "a disagreeing row"),
        ("a.rs:4: `ngfxe-a::brain` is at L1 below its target L2", "a missing row"),
        (
            "a.rs:9: `ngfxe-a::dma` is at L1 below its target L2",
            "a DEBT list's entry without its row",
        ),
        ("row `ngfxe-a::ghost` says", "a stale ported row"),
        (
            "row `ngfxe-b::cbus` says",
            "a row naming a crate that does not declare it",
        ),
        ("row `nokey` is not keyed", "a row with no crate in its key"),
        (
            "a.rs:6: `Fidelity { … }` must be a literal",
            "a non-literal declaration",
        ),
    ];
    for (needle, what) in expect {
        if !got.failures.iter().any(|f| f.contains(needle)) {
            r.fail(format!("missed {what}: {needle}"));
        }
    }
    if got.failures.len() != expect.len() {
        r.fail(format!("expected {} findings, got {:?}", expect.len(), got.failures));
    }
    // a declared Null slot: none is quiet; one needs the row, and the row must name it
    let nulls = [("xx9-v0100", String::from("upp.dsp"))];
    let row = "<!-- DEBT-TABLE-BEGIN -->\n| device | rung | target | faking | ported |\n|---|---|---|---|---|\n\
        | `dsp-null` | L0 | L3 | the core held in reset: `xx9-v0100 upp.dsp` | n/a |\n<!-- DEBT-TABLE-END -->\n";
    let other = row.replace("xx9-v0100 upp.dsp", "xx9-v0101 upp.dsp");
    for (rows_text, nulls, want, what) in [
        (register, &[][..], 0, "no declared slot, no row needed"),
        (register, &nulls[..], 1, "a declared slot without the row"),
        (row, &nulls[..], 0, "a declared slot the row names"),
        (other.as_str(), &nulls[..], 1, "a declared slot the row does not name"),
    ] {
        let mut inner = Report::new("inner");
        let rows = parse_register(rows_text, &mut inner);
        let before = inner.failures.len();
        judge_null(nulls, &rows, &mut inner);
        if inner.failures.len() - before != want {
            r.fail(format!("{what}: expected {want} finding(s), got {:?}", inner.failures));
        }
    }
    // a node declared absent likewise
    let absent = [("xx9-r1", "ape")];
    let row = row
        .replace("dsp-null", NODE_ABSENT)
        .replace("xx9-v0100 upp.dsp", "xx9-r1 ape");
    let other = row.replace("xx9-r1 ape", "xx9-r2 ape");
    for (rows_text, absent, want, what) in [
        (register, &[][..], 0, "no absent node, no row needed"),
        (register, &absent[..], 1, "an absent node without the row"),
        (row.as_str(), &absent[..], 0, "an absent node the row names"),
        (other.as_str(), &absent[..], 1, "an absent node the row does not name"),
    ] {
        let mut inner = Report::new("inner");
        let rows = parse_register(rows_text, &mut inner);
        let before = inner.failures.len();
        judge_absent(absent, &rows, &mut inner);
        if inner.failures.len() - before != want {
            r.fail(format!("{what}: expected {want} finding(s), got {:?}", inner.failures));
        }
    }
    r
}
