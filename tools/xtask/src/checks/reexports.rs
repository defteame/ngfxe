// SPDX-License-Identifier: MPL-2.0

//! `check-reexports` (`docs/architecture/overview.md#generic-machine-rule`): **the assembly's public API re-exports no
//! node or model item**: the runtime and the apps reach a concrete machine through `ngfxe-assembly` alone, and through
//! it only the framework's seams (`PhoneIo`, `Inspect`, `BoardSurface`).
//!
//! Scanned: the `src/` of `[reexports] crate`, comments and strings left out. A **hit** is a `pub use` (or a `pub type`
//! alias) whose path starts at a crate `[reexports] forbidden` names by prefix (`ngfxe_node_`, `ngfxe_ip_`,
//! `ngfxe_pmic_`, `ngfxe_part_`, `ngfxe_vnet`), read through its module's imports: a path that starts at a name a
//! `use` brought in (a `use` of any visibility but `pub`, braced or under a `cfg`, renamed with `as` or not) starts
//! where that import's does, so `use ngfxe_node_upp::board::BoardFacts;` makes `pub type MachineFacts = BoardFacts;`
//! a hit, and `use ngfxe_node_tiku as tiku;` makes `pub use tiku::TikuOptions;` one. Each is filed under its module:
//! an inline `pub mod NAME { … }` it sits in, else its file's (`config`, `lib`); an import counts in the same module,
//! one inside a function or a private inline module counting as its enclosing one's. `[reexports] allow` lists the
//! modules that may hold hits, each until the change that empties it (the node's knobs, `config`, until per-node
//! knob tables): **the list only shrinks**. A hit in a module the list does not hold fails, and so does a
//! row whose module holds none (drop it).
//!
//! **Does not see**: a public signature that names a node's type without re-exporting it (a field of `Assembled`, a
//! variant of `AnyNode`): those are the assembly's own types; a re-export made under another name through a macro; a
//! name a glob import (`use ngfxe_node_upp::config::*;`) brought in, whose names the scan cannot list; and a node's
//! type an alias names only inside its generic arguments or behind a reference (`pub type T = Vec<BoardFacts>;`).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;

use crate::util::lex::code_only;
use crate::util::policy::{self, Reexports};
use crate::util::{report::Check, report::Report, tree::Source, tree::files_where};

/// `check-reexports`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-reexports", check, self_test);

/// What the scan found: each module with its hits, as `file:line: path`.
type Hits = BTreeMap<String, Vec<String>>;

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let rules = &pol.reexports;
    let prefix = format!("{}/src/", rules.krate.trim_end_matches('/'));
    let mut sources = Vec::new();
    for f in files_where(root, Source::Worktree, |p| p.starts_with(&prefix) && p.ends_with(".rs"))? {
        sources.push((f.path.clone(), String::from_utf8_lossy(&f.data).into_owned()));
    }
    let mut r = judge(rules, &scan(&sources, &rules.forbidden));
    r.note(format!(
        "{} source(s) of {}; {} module(s) allowed today",
        sources.len(),
        rules.krate,
        rules.allow.len()
    ));
    Ok(r)
}

/// Every forbidden re-export of `sources` (path, text), filed under its module.
fn scan(sources: &[(String, String)], forbidden: &[String]) -> Hits {
    let mut hits = Hits::new();
    for (path, text) in sources {
        let file_module = Path::new(path)
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let all = statements(&code_only(text), &file_module);
        // each module's imports: the name in scope, the path it names
        let mut imports: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
        for s in all.iter().filter(|s| !s.export) {
            let tree = s.text.split_once("use ").map_or("", |x| x.1);
            imported("", tree, imports.entry(s.module.as_str()).or_default());
        }
        let none = BTreeMap::new();
        for s in all.iter().filter(|s| s.export) {
            let opener = if s.text.starts_with("pub use ") {
                "pub use "
            } else {
                "="
            };
            let body = s.text.split_once(opener).map_or("", |x| x.1);
            let scope = imports.get(s.module.as_str()).unwrap_or(&none);
            if let Some((root, full)) = roots(body)
                .into_iter()
                .map(|r| {
                    let full = resolved(&r, scope);
                    (r, full)
                })
                .find(|(_, full)| forbidden.iter().any(|f| full.starts_with(f.as_str())))
            {
                let shown = if full == root {
                    root
                } else {
                    format!("{root} (use {full})")
                };
                hits.entry(s.module.clone())
                    .or_default()
                    .push(format!("{path}:{}: {shown}", s.at));
            }
        }
    }
    hits
}

/// A statement the scan reads, whole across its lines: an export (`pub use`, `pub type … =`) or an import (a `use` of
/// any other visibility), with the line it starts at and the module it sits in.
struct Statement {
    at: usize,
    module: String,
    export: bool,
    text: String,
}

/// The exports and imports of a file's `code`, each under its module: the inline `pub mod NAME { … }` open where it
/// ends, else `file_module`.
fn statements(code: &str, file_module: &str) -> Vec<Statement> {
    let mut out = Vec::new();
    // the inline `pub mod NAME {` blocks open at each point: (name, the brace depth they opened at)
    let mut open: Vec<(String, i64)> = Vec::new();
    let mut depth: i64 = 0;
    let mut current: Option<Statement> = None;
    for (k, line) in code.lines().enumerate() {
        let t = after_attributes(line.trim());
        if current.is_none() {
            if let Some(rest) = t.strip_prefix("pub mod ")
                && let Some(name) = rest.strip_suffix('{').map(str::trim)
            {
                open.push((name.to_owned(), depth));
            }
            let export = t.starts_with("pub use ") || (t.starts_with("pub type ") && t.contains('='));
            if export || is_import(t) {
                current = Some(Statement {
                    at: k + 1,
                    module: String::new(),
                    export,
                    text: String::new(),
                });
            }
        }
        if let Some(s) = current.as_mut() {
            s.text.push_str(t);
            s.text.push(' ');
            if t.ends_with(';') {
                s.module = open.last().map_or_else(|| file_module.to_owned(), |(n, _)| n.clone());
                out.extend(current.take());
            }
        }
        for c in line.chars() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if open.last().is_some_and(|(_, d)| *d == depth) {
                        open.pop();
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// `t` past the outer attributes (`#[cfg(…)]`) that open it; empty when one runs on past its line.
fn after_attributes(mut t: &str) -> &str {
    while let Some(rest) = t.strip_prefix("#[") {
        let mut depth = 1;
        let Some(end) = rest.find(|c| {
            match c {
                '[' => depth += 1,
                ']' => depth -= 1,
                _ => {}
            }
            depth == 0
        }) else {
            return "";
        };
        t = rest[end + 1..].trim_start();
    }
    t
}

/// Whether `t` opens an import: `use …`, or `pub(crate) use …` and the other restricted visibilities (a `pub use`
/// is an export).
fn is_import(t: &str) -> bool {
    let t = t
        .strip_prefix("pub(")
        .map_or(t, |r| r.split_once(')').map_or("", |x| x.1).trim_start());
    t.starts_with("use ")
}

/// The names a `use` tree brings in under `prefix`, each with the path it names, into `out`: `a::{b::C, D as E, self}`
/// gives `C` = `a::b::C`, `E` = `a::D` and `a` = `a`; a glob (`a::*`) none, its names unknown here.
fn imported(prefix: &str, tree: &str, out: &mut BTreeMap<String, String>) {
    let t = tree.trim().trim_end_matches(';').trim();
    let t = t.strip_prefix("::").unwrap_or(t);
    let join = |p: &str| {
        if prefix.is_empty() {
            p.to_owned()
        } else if p.is_empty() {
            prefix.to_owned()
        } else {
            format!("{prefix}::{p}")
        }
    };
    if let Some(open) = t.find('{') {
        let base = join(t[..open].trim().trim_end_matches("::").trim());
        let inner = t[open + 1..].trim_end();
        let inner = inner.strip_suffix('}').unwrap_or(inner);
        let mut depth = 0;
        let mut from = 0;
        for (i, c) in inner.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                ',' if depth == 0 => {
                    imported(&base, &inner[from..i], out);
                    from = i + 1;
                }
                _ => {}
            }
        }
        imported(&base, &inner[from..], out);
        return;
    }
    let (path, alias) = t
        .split_once(" as ")
        .map_or((t, None), |(p, a)| (p.trim(), Some(a.trim())));
    if path.is_empty() || path.ends_with('*') {
        return;
    }
    let full = if path == "self" { join("") } else { join(path) };
    let name = alias.unwrap_or_else(|| full.rsplit("::").next().unwrap_or(""));
    if !name.is_empty() && name != "_" {
        out.insert(name.to_owned(), full);
    }
}

/// The path `root` (a `use` tree's or an alias's first segment) names through `imports`: an imported name's path, read
/// again while it starts at another (`use ngfxe_node_tiku as tiku; use tiku::X;`); `root` itself when none holds it.
fn resolved(root: &str, imports: &BTreeMap<String, String>) -> String {
    let mut path = root.to_owned();
    // a bound, against an import naming itself through another
    for _ in 0..8 {
        let (head, rest) = path.split_once("::").unwrap_or((path.as_str(), ""));
        let name = head
            .trim()
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        let Some(full) = imports.get(name).filter(|f| *f != name) else {
            break;
        };
        path = if rest.is_empty() {
            full.clone()
        } else {
            format!("{full}::{rest}")
        };
    }
    path
}

/// The crates a `use` tree's paths start at (`a::b::{C, D}` → `a`; `{a::B, c::D}` → `a`, `c`).
fn roots(tree: &str) -> Vec<String> {
    let t = tree.trim().trim_end_matches(';').trim();
    let t = t.strip_prefix("::").unwrap_or(t);
    if let Some(inner) = t.strip_prefix('{') {
        return inner
            .trim_end_matches('}')
            .split(',')
            .filter_map(|p| p.trim().split("::").next())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
    }
    t.split("::")
        .next()
        .map(|s| vec![s.trim().to_owned()])
        .unwrap_or_default()
}

/// The findings: a hit in a module the list does not hold; a listed module with none (drop the row).
fn judge(rules: &Reexports, hits: &Hits) -> Report {
    let mut r = Report::new("check-reexports");
    for (module, list) in hits {
        if rules.allow.iter().any(|a| a.module == *module) {
            r.note(format!(
                "module `{module}`: {} re-export(s), allowed until its change",
                list.len()
            ));
            continue;
        }
        for h in list {
            r.fail(format!(
                "{h}: the assembly re-exports a node's or a model's item from module `{module}` (the generic-machine rule: the runtime \
                 reaches the machine through the framework's seams)"
            ));
        }
    }
    for a in &rules.allow {
        if a.until.trim().is_empty() {
            r.fail(format!("[reexports] allow `{}`: says no `until`", a.module));
        }
        if a.why.trim().is_empty() {
            r.fail(format!("[reexports] allow `{}`: say why", a.module));
        }
        if !hits.contains_key(&a.module) {
            r.fail(format!(
                "[reexports] allow `{}`: re-exports nothing forbidden any more -- drop the row (the list only shrinks)",
                a.module
            ));
        }
    }
    r
}

/// Negative controls: a re-export at the file's top and inside an inline module, a group, an alias, a comment and a
/// string (neither a hit), a listed module, an unlisted one, a stale row and a row with no `until` and no reason; an
/// alias and a re-export of an imported name, through each form of import (plain, under a `cfg` above it or on its
/// line, braced, renamed, `self`, through a renamed crate, restricted), each a hit, and of a local type, an allowed
/// crate's item, an import of another module and a glob's name, none.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-reexports --self-test");
    let forbidden: Vec<String> = ["ngfxe_node_", "ngfxe_part_", "ngfxe_vnet"].map(String::from).to_vec();
    let lib = "\
// pub use ngfxe_node_upp::Commented;
use ngfxe_node_upp::board::Board;
pub mod any;
/// what the session fills
pub mod config {
    pub use ngfxe_node_upp::config::{A, B};
    pub use ngfxe_part_camera::Scene;
}
pub mod live {
    pub use ngfxe_emu_core::Fine;
    pub struct Board;
    pub type Here = Board;
}
pub use ngfxe_vnet::{
    Cell,
    Air,
};
pub use any::AnyNode;
pub type Opts = ngfxe_node_upp::config::Options;
const S: &str = \"pub use ngfxe_part_x::Y;\";
";
    let other = "pub use {ngfxe_emu_core::X, ngfxe_part_audio::MIC_RATE};\n";
    let imports = "\
use alloc::vec::Vec;
#[cfg(feature = \"node-upp\")]
use ngfxe_node_upp::board::BoardFacts;
#[cfg(feature = \"node-upp\")] use ngfxe_node_upp::UppNode as Node;
#[cfg(all(feature = \"node-upp\", feature = \"node-tiku\"))]
use {
    crate::checks::facts::Facts,
    ngfxe_node_tiku as tiku,
    ngfxe_node_upp::config::{self as knobs, UppOptions as Knobs},
    std::fmt,
};
use tiku::lights;
use ngfxe_node_upp::config::*;
pub(crate) use ngfxe_part_mem::nor;
pub type MachineFacts = BoardFacts;
pub type Line = Knobs;
pub type Built = Node;
pub use knobs::DspSetup;
pub use tiku::TikuOptions;
pub use lights::Light;
pub use nor::NorJedec;
pub type Mine = Facts;
pub type Shown = fmt::Result;
pub type Many = Vec<u8>;
pub type Globbed = Memory;
pub struct Local;
pub type Here = Local;
pub use self::Local as Same;
";
    let hits = scan(
        &[
            ("src/lib.rs".to_owned(), lib.to_owned()),
            ("src/drive.rs".to_owned(), other.to_owned()),
            ("src/assemble.rs".to_owned(), imports.to_owned()),
        ],
        &forbidden,
    );
    let count = |m: &str| hits.get(m).map_or(0, Vec::len);
    for (m, want) in [
        ("config", 2),
        ("lib", 2),
        ("drive", 1),
        ("live", 0),
        ("any", 0),
        ("assemble", 7),
    ] {
        if count(m) != want {
            r.fail(format!(
                "module `{m}`: expected {want} hit(s), got {} ({hits:?})",
                count(m)
            ));
        }
    }
    let said = |s: &str| hits.get("assemble").is_some_and(|l| l.iter().any(|h| h.ends_with(s)));
    for (what, s) in [
        (
            "an alias of an imported name",
            ":15: BoardFacts (use ngfxe_node_upp::board::BoardFacts)",
        ),
        (
            "a re-export through an import of an imported crate's module",
            ":20: lights (use ngfxe_node_tiku::lights)",
        ),
    ] {
        if !said(s) {
            r.fail(format!("{what}: no hit ending `{s}` in {hits:?}"));
        }
    }
    let rules = |allow: &[(&str, &str)]| Reexports {
        krate: String::from("src/nodes/x"),
        forbidden: forbidden.clone(),
        allow: allow
            .iter()
            .map(|(m, u)| policy::ReexportAllow {
                module: (*m).to_owned(),
                until: (*u).to_owned(),
                // a row with no `until` says no reason either
                why: if u.is_empty() {
                    String::new()
                } else {
                    format!("{m} until {u}")
                },
            })
            .collect(),
    };
    let all = judge(
        &rules(&[
            ("config", "ZZ.18"),
            ("lib", "ZZ.18"),
            ("drive", "ZZ.18"),
            ("assemble", "ZZ.18"),
        ]),
        &hits,
    );
    if !all.failures.is_empty() {
        r.fail(format!(
            "every hit's module listed: no finding expected, got {:?}",
            all.failures
        ));
    }
    let some = judge(
        &rules(&[
            ("config", "ZZ.18"),
            ("live", "ZZ.11"),
            ("drive", ""),
            ("assemble", "ZZ.18"),
        ]),
        &hits,
    );
    let found = |s: &str| some.failures.iter().any(|f| f.contains(s));
    for (what, s) in [
        ("an unlisted module's hits", "from module `lib`"),
        ("a stale row", "allow `live`: re-exports nothing"),
        ("a row with no `until`", "allow `drive`: says no `until`"),
        ("a row with no reason", "allow `drive`: say why"),
    ] {
        if !found(s) {
            r.fail(format!("{what}: not found in {:?}", some.failures));
        }
    }
    if some.failures.len() != 5 {
        r.fail(format!(
            "expected 5 findings (2 hits of `lib`, a stale row, a row with no `until` and no reason), got {:?}",
            some.failures
        ));
    }
    r
}
