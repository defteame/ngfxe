// SPDX-License-Identifier: MPL-2.0

//! `[layers.includes]`: the folders that hold a package (`package_dirs`), the inclusions of their Rust
//! sources that leave their package (`leaving`), and each one listed with its sources, no module by
//! `#[path]` across packages, every row needed (`check_includes`).

use super::*;

/// The folders that hold a package: every tracked `Cargo.toml`'s but the workspace root's and the documents'
/// ([`NOT_PACKAGES`]) — the workspace's members, and the packages outside it (`tools/fuzz/ngfxe-fuzz-targets/`).
pub(crate) fn package_dirs(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|p| !p.starts_with(NOT_PACKAGES))
        .filter_map(|p| p.strip_suffix("/Cargo.toml"))
        .map(str::to_owned)
        .collect()
}

/// The package a file belongs to: the deepest package folder that holds it.
pub(super) fn package_of<'a>(dirs: &'a [String], path: &str) -> Option<&'a str> {
    dirs.iter()
        .filter(|d| path.strip_prefix(d.as_str()).is_some_and(|r| r.starts_with('/')))
        .max_by_key(|d| d.len())
        .map(String::as_str)
}

/// The inclusions of the packages' Rust sources (path, text) whose target is outside the including source's package
/// ([`crate::util::lex::inclusions`]: `#[path = …]`, `include_str!`, `include_bytes!`, `include!` with a literal
/// path).
pub(crate) fn leaving<'a>(dirs: &[String], sources: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Leaving> {
    let mut out = Vec::new();
    for (path, text) in sources {
        let Some(own) = package_of(dirs, path) else { continue };
        for i in util::lex::inclusions(path, own, text) {
            if package_of(dirs, &i.target) != Some(own) {
                out.push(Leaving {
                    source: path.to_owned(),
                    line: i.line,
                    target: i.target,
                    module: i.module,
                });
            }
        }
    }
    out
}

/// `[layers.includes]`: every inclusion that leaves its package is of a listed file by a listed source; no module by
/// `#[path]` leaves its package at all (give it a home both packages depend on); and every row is needed (a file
/// listed once, with why, each source still taking it).
pub(super) fn check_includes(inc: &policy::Includes, dirs: &[String], leaving: &[Leaving], r: &mut Report) {
    let owner = |path: &str| match package_of(dirs, path) {
        Some(d) => format!("a file of the package at `{d}/`"),
        None => String::from("a file of no package"),
    };
    for l in leaving {
        let how = if l.module {
            "takes its module from"
        } else {
            "compiles in"
        };
        let at = format!("{}:{}: {how} `{}`", l.source, l.line, l.target);
        if l.module {
            r.fail(format!(
                "{at}, {} — a module shared by `#[path]` across packages: give it a home both packages depend on (the \
                 trials' library, a test kit, a crate's test feature); no row can list it",
                owner(&l.target)
            ));
            continue;
        }
        match inc.files.iter().find(|f| f.file == l.target) {
            None => r.fail(format!(
                "{at}, {} — a dependency no manifest names: give the file a home both packages depend on, or list it \
                 in [layers.includes] with why",
                owner(&l.target)
            )),
            Some(f) if !f.by.iter().any(|b| b == &l.source) => r.fail(format!(
                "{at}: [layers.includes] lists the file, and not this source among those that take it (`by`)"
            )),
            Some(_) => {}
        }
    }
    let mut seen = BTreeSet::new();
    for f in &inc.files {
        let at = format!("[layers.includes] `{}`", f.file);
        if !seen.insert(f.file.as_str()) {
            r.fail(format!("{at}: listed twice"));
            continue;
        }
        if f.why.trim().is_empty() {
            r.fail(format!("{at}: say why"));
        }
        if f.by.is_empty() {
            r.fail(format!("{at}: names no source that takes it (drop the row)"));
        }
        for b in &f.by {
            if !leaving.iter().any(|l| l.target == f.file && &l.source == b) {
                r.fail(format!(
                    "{at}: `{b}` does not compile it in from outside its package (a stale row: drop the source)"
                ));
            }
        }
        if leaving.iter().any(|l| l.target == f.file && l.module) {
            r.fail(format!(
                "{at}: a module shared by `#[path]`, which no row lists (give it a home both packages depend on)"
            ));
        }
    }
}
