// SPDX-License-Identifier: MPL-2.0

//! `parity-path`: **the parity path**, the normal-dependency closure of [`ROOTS`] (`ngfxe-emu-session`,
//! `ngfxe-emu-factory`, `ngfxe-cli`) from cargo's resolved graph ([`crate::util::workspace::resolved`]), and whether a
//! range of commits touches it. A branch that touches it owes the A/B of its base and head (`cargo xtask parity ab
//! --base <base>`).
//!
//! **The closure** follows normal edges only (`dep_kinds` with no `kind`: not dev, not build), on every target (a
//! dependency on any platform counts) and with the workspace's features unified (`cargo metadata` resolves them for
//! every member at once): a superset of what `cargo tree -e normal -p` over the roots lists for the host, by the other
//! targets' dependencies (wasm, Linux, macOS) and what a feature another member turns on brings in (the TIKU node and
//! its blocks behind `ngfxe-assembly`, `ts-rs`) [C:run: `cargo xtask parity-path --list` against `cargo tree -e normal
//! -p` over the roots, with `--target all` and without: every crate the host's lists is in the closure, the other
//! targets' are those `--target all` adds, and the rest are those features'].
//!
//! **Touching it** is the rules of [`crate::parity::inputs`] over that closure. The closure is the working tree's (the
//! candidate's): a crate the range adds to the path is in it.

use std::path::Path;

use anyhow::Result;

use crate::parity::inputs::{Asked, Range, Touch, default_range, includes, touch_with};
use crate::util::workspace::{self, DepKind, Package, Resolved};

/// The roots of the parity path.
pub(crate) const ROOTS: [&str; 3] = ["ngfxe-emu-session", "ngfxe-emu-factory", "ngfxe-cli"];

/// One line for a touch, in the parity path's words.
pub(crate) fn line(t: &Touch) -> String {
    if !t.touches() {
        return format!(
            "{}: {} file(s) changed, none in the parity path's crates or their build inputs{}",
            t.range,
            t.files,
            if t.not_built > 0 {
                format!(" ({} in their tests or docs)", t.not_built)
            } else {
                String::new()
            }
        );
    }
    let mut parts: Vec<String> = Vec::new();
    if !t.crates.is_empty() {
        parts.push(format!(
            "{} file(s) in {} crate(s): {}",
            t.crates.values().map(Vec::len).sum::<usize>(),
            t.crates.len(),
            t.crates
                .iter()
                .map(|(c, f)| format!("{c} ({})", f.len()))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !t.inputs.is_empty() {
        parts.push(format!("build inputs {}", t.inputs.join(", ")));
    }
    if !t.lock.is_empty() {
        parts.push(format!("Cargo.lock for {}", t.lock.join(", ")));
    }
    format!("{}: TOUCHES the parity path: {}", t.range, parts.join("; "))
}

/// What `r` changes of the parity path, by `g`'s graph (the working tree's at `root`).
pub(crate) fn touch(root: &Path, g: &Resolved, r: &Range, said: &str) -> Result<Touch> {
    touch_with(root, g, &ROOTS, &|_| false, r, said)
}

/// The closure's one line: its counts and roots.
pub(crate) fn summary(closure: &[&Package]) -> String {
    let ws = closure.iter().filter(|p| p.member).count();
    format!(
        "{ws} workspace crate(s) and {} third-party package(s) (any target): the normal-dependency closure of {}",
        closure.len() - ws,
        ROOTS.join(", ")
    )
}

/// The fast tier's step: the closure's counts, and whether the branch (its default range) touches it — what the branch
/// owes then. Informational: it never fails on a touch.
pub(crate) fn gate(root: &Path) -> Result<String> {
    let g = workspace::resolved(root)?;
    let ws = g.closure(&ROOTS, DepKind::normal)?.iter().filter(|p| p.member).count();
    let mut note = format!("{ws} crates");
    match default_range(root) {
        None => note.push_str("; no base to judge the branch against (set NGFXE_PARITY_BASE)"),
        Some((r, said)) => {
            let t = touch(root, &g, &r, &said)?;
            if t.touches() {
                note.push_str(&format!(
                    "; {} -- the branch's A/B is due: cargo xtask parity ab --base {}",
                    line(&t),
                    crate::parity::worktree::short(&r.base)
                ));
            } else {
                note.push_str(&format!("; {}", line(&t)));
            }
        }
    }
    Ok(note)
}

/// `cargo xtask parity-path [RANGE | --base REV [--head REV]] [--list] [--json]`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let asked = Asked::parse("parity-path", true, rest)?;
    let g = workspace::resolved(root)?;
    let closure = g.closure(&ROOTS, DepKind::normal)?;
    let r = asked.range(root, true)?;
    let t = match &r {
        Some((r, said)) => Some(touch(root, &g, r, said)?),
        None => None,
    };
    let members: Vec<(&str, &str)> = closure
        .iter()
        .filter(|p| p.member)
        .map(|p| (p.name.as_str(), p.dir.as_str()))
        .collect();
    let included = includes(root, &members)?;
    if asked.json {
        let v = serde_json::json!({
            "roots": ROOTS,
            "included": included,
            "workspace": closure.iter().filter(|p| p.member).map(|p| serde_json::json!({"name": p.name, "dir": p.dir})).collect::<Vec<_>>(),
            "third_party": closure.iter().filter(|p| !p.member).map(|p| serde_json::json!({"name": p.name, "version": p.version})).collect::<Vec<_>>(),
            "range": t.as_ref().map(|t| serde_json::json!({
                "said": t.range, "files": t.files, "touches": t.touches(), "crates": t.crates,
                "build_inputs": t.inputs, "lock": t.lock, "not_built": t.not_built,
            })),
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(true);
    }
    println!("parity-path: {}", summary(&closure));
    if asked.list {
        for p in &closure {
            if p.member {
                println!("  {:<24} {}", p.name, p.dir);
            } else {
                println!("  {:<24} {} (third-party)", p.name, p.version);
            }
        }
        for (file, member) in &included {
            println!("  {file} (compiled in by {member})");
        }
    }
    match (&r, &t) {
        (Some((r, _)), Some(t)) => {
            println!("parity-path: {}", line(t));
            for (c, files) in &t.crates {
                for f in files {
                    println!("  {c}: {f}");
                }
            }
            if t.touches() {
                println!(
                    "parity-path: the branch's A/B is due: cargo xtask parity ab --base {}{}",
                    crate::parity::worktree::short(&r.base),
                    r.head.as_ref().map_or_else(String::new, |h| format!(
                        " --head {}",
                        crate::parity::worktree::short(h)
                    ))
                );
            }
        }
        _ => println!("parity-path: no range to judge (no `main` to take a merge base from; give A..B or --base REV)"),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// A small synthetic workspace: `app` -> `session` -> `core`; `session` has a dev-dependency on `testkit` and a
    /// build-dependency on `gen`; `factory` -> `fmt`; `core` -> `libc` (third-party, a target-specific edge); `tools`
    /// depends on `core` but nothing in the path depends on it; `testkit` -> `core` (a cycle through a dev edge).
    fn graph() -> Resolved {
        Resolved::from_json(&meta().to_string()).unwrap()
    }

    fn meta() -> Value {
        let pkg = |name: &str, dir: Option<&str>| {
            serde_json::json!({
                "id": format!("{name} 0.1.0"),
                "name": name,
                "version": "0.1.0",
                "manifest_path": dir.map_or_else(|| format!("C:/registry/{name}/Cargo.toml"), |d| format!("C:\\ws\\{d}\\Cargo.toml")),
            })
        };
        let dep = |pkg: &str, kinds: &[Option<&str>]| {
            serde_json::json!({
                "pkg": format!("{pkg} 0.1.0"),
                "dep_kinds": kinds.iter().map(|k| serde_json::json!({"kind": k, "target": if k.is_none() && pkg == "libc" { Value::from("cfg(unix)") } else { Value::Null }})).collect::<Vec<_>>(),
            })
        };
        let node = |name: &str, deps: Vec<Value>| serde_json::json!({"id": format!("{name} 0.1.0"), "deps": deps});
        serde_json::json!({
            "workspace_root": "C:\\ws",
            "workspace_members": ["ngfxe-cli 0.1.0", "ngfxe-emu-session 0.1.0", "ngfxe-emu-factory 0.1.0", "core 0.1.0",
                                  "fmt 0.1.0", "testkit 0.1.0", "gen 0.1.0", "tools 0.1.0", "core-derive 0.1.0"],
            "packages": [
                pkg("ngfxe-cli", Some("src\\apps\\ngfxe-cli")), pkg("ngfxe-emu-session", Some("src\\emu\\ngfxe-emu-session")),
                pkg("ngfxe-emu-factory", Some("src\\emu\\ngfxe-emu-factory")), pkg("core", Some("src\\emu\\core")),
                pkg("core-derive", Some("src\\emu\\core\\derive")),
                pkg("fmt", Some("src\\fw\\fmt")), pkg("testkit", Some("src\\dev\\testkit")), pkg("gen", Some("src\\dev\\gen")),
                pkg("tools", Some("src\\fw\\tools")), pkg("libc", None), pkg("serde", None),
            ],
            "resolve": {"nodes": [
                node("ngfxe-cli", vec![dep("ngfxe-emu-session", &[None])]),
                node("ngfxe-emu-session", vec![dep("core", &[None]), dep("testkit", &[Some("dev")]), dep("gen", &[Some("build")])]),
                node("ngfxe-emu-factory", vec![dep("fmt", &[None, Some("dev")])]),
                node("core", vec![dep("libc", &[None]), dep("core-derive", &[None])]),
                node("core-derive", vec![]),
                node("fmt", vec![]),
                node("testkit", vec![dep("core", &[None]), dep("serde", &[None])]),
                node("gen", vec![dep("serde", &[None])]),
                node("tools", vec![dep("core", &[None]), dep("serde", &[None])]),
                node("libc", vec![]),
                node("serde", vec![]),
            ]},
        })
    }

    #[test]
    fn the_closure_follows_normal_edges_only() {
        let g = graph();
        let c = g.closure(&ROOTS, DepKind::normal).unwrap();
        let names: Vec<&str> = c.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "core",
                "core-derive",
                "fmt",
                "ngfxe-cli",
                "ngfxe-emu-factory",
                "ngfxe-emu-session",
                "libc"
            ],
            "members first, then third-party; no dev (testkit), build (gen) or unrelated (tools) crate, and serde only \
             through them"
        );
        let core = c.iter().find(|p| p.name == "core").unwrap();
        assert_eq!(core.dir, "src/emu/core");
        assert!(
            g.closure(&["nope"], DepKind::normal).is_err(),
            "a root that is not a member"
        );
        assert_eq!(
            summary(&c).split(':').next().unwrap(),
            "6 workspace crate(s) and 1 third-party package(s) (any target)"
        );
    }

    #[test]
    fn a_touch_says_what_it_touched() {
        let mut t = Touch {
            range: String::from("main..x"),
            files: 3,
            ..Touch::default()
        };
        assert!(!t.touches());
        assert!(
            line(&t).ends_with("none in the parity path's crates or their build inputs"),
            "{}",
            line(&t)
        );
        t.crates
            .insert(String::from("ngfxe-gsm"), vec![String::from("a"), String::from("b")]);
        t.lock.push(String::from("libc"));
        assert!(t.touches());
        assert_eq!(
            line(&t),
            "main..x: TOUCHES the parity path: 2 file(s) in 1 crate(s): ngfxe-gsm (2); Cargo.lock for libc"
        );
    }
}
