// SPDX-License-Identifier: MPL-2.0

//! `cargo fmt` over the workspace in batches of packages — the gate's fmt step, the pre-commit hook's and `cargo
//! xtask fmt`.
//!
//! `cargo fmt --all` hands rustfmt every target's root file on one command line, each as an absolute path (on Windows
//! a verbatim `\\?\` one). At 397 files under a worktree's path that line was 33,132 characters, past Windows' limit
//! of 32,767 ("The filename or extension is too long", os error 206), and every commit was
//! refused there. Here each `cargo fmt -p … -p …` gets packages up to [`LINE_BUDGET`] characters of those paths, so
//! the line stays far below the limit however the workspace grows; a package over the budget alone gets a batch of
//! its own.

use std::path::Path;

use anyhow::{Context, Result};

use crate::util::{process::cargo, process::merged};

/// The characters a batch's rustfmt line may spend on its files' paths: half of Windows' 32,767, leaving room for a
/// longer checkout path than the one measured and for rustfmt's own arguments.
const LINE_BUDGET: usize = 16_000;

/// A workspace package and what its files add to rustfmt's command line.
#[derive(Debug)]
struct Package {
    name: String,
    /// Each target's root file as cargo fmt passes it: the path, the verbatim prefix `\\?\` and a separator.
    line: usize,
}

/// The workspace's packages in cargo's order ([`crate::util::workspace`]).
fn packages(root: &Path) -> Result<Vec<Package>> {
    let ws = crate::util::workspace::load(root)?;
    Ok(ws
        .members
        .iter()
        .map(|m| Package {
            name: m.name.clone(),
            line: m.targets.iter().map(|t| t.src_path.len() + 5).sum(),
        })
        .collect())
}

/// The packages cut into batches of at most [`LINE_BUDGET`] characters, in order, each package once.
fn batches(packages: &[Package]) -> Vec<Vec<&str>> {
    let mut out = Vec::new();
    let mut batch = Vec::new();
    let mut line = 0;
    for p in packages {
        if !batch.is_empty() && line + p.line > LINE_BUDGET {
            out.push(std::mem::take(&mut batch));
            line = 0;
        }
        batch.push(p.name.as_str());
        line += p.line;
    }
    if !batch.is_empty() {
        out.push(batch);
    }
    out
}

/// `cargo xtask fmt [--check]`: [`run`]'s output and its line, `fmt[ --check]: ok|FAILED`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let check = crate::util::args::has(rest, "--check");
    let (ok, text) = run(root, check)?;
    print!("{text}");
    println!(
        "fmt{}: {}",
        if check { " --check" } else { "" },
        if ok { "ok" } else { "FAILED" }
    );
    Ok(ok)
}

/// `cargo fmt` (with `--check`: `cargo fmt --check`) over every workspace package, a batch at a time: whether every
/// batch succeeded, and the output of all of them.
pub(crate) fn run(root: &Path, check: bool) -> Result<(bool, String)> {
    let packages = packages(root)?;
    let mut ok = true;
    let mut text = String::new();
    for batch in batches(&packages) {
        let mut c = cargo();
        c.arg("fmt").current_dir(root);
        if check {
            c.arg("--check");
        }
        for name in batch {
            c.args(["-p", name]);
        }
        let out = c.output().context("cannot run `cargo fmt`")?;
        text.push_str(&merged(&out));
        ok &= out.status.success();
    }
    Ok((ok, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(name: &str, line: usize) -> Package {
        Package {
            name: name.to_owned(),
            line,
        }
    }

    #[test]
    fn packages_fill_a_batch_up_to_the_budget_and_no_further() {
        let ps: Vec<Package> = (0..10).map(|i| pkg(&format!("p{i}"), LINE_BUDGET / 4)).collect();
        let b = batches(&ps);
        assert_eq!(b.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4, 2]);
        assert_eq!(
            b.concat(),
            ps.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            "every package once, in order"
        );
    }

    #[test]
    fn a_package_over_the_budget_gets_a_batch_of_its_own() {
        let ps = [pkg("a", 10), pkg("huge", LINE_BUDGET + 1), pkg("b", 10)];
        assert_eq!(batches(&ps), [vec!["a"], vec!["huge"], vec!["b"]]);
    }

    #[test]
    fn no_packages_no_batches() {
        assert!(batches(&[]).is_empty());
    }
}
