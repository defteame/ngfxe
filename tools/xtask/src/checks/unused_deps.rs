// SPDX-License-Identifier: MPL-2.0

//! `check-unused-deps`: **a manifest declares what its package's code names, once.** A dependency no source names is
//! built and linked for nothing, holds up a layer grant nothing else uses, and tells a reader that one crate needs
//! another when it does not; nothing else in the gate sees one (the compiler's `unused_crate_dependencies` judges a
//! target at a time, so a dependency of the tests alone is unused in every other target).
//!
//! **What it reads**: each workspace member's manifest lines as cargo reads them ([`crate::util::workspace`]: the kind, the
//! platform, whether optional, the features, a rename), each dependency's name in code (the rename's, else its library
//! target's: `md-5` is written `md5`), and every Rust source of the member's folder (a member inside another's folder
//! has its own) — comments left out, but a doc comment's links read (an intra-doc link needs the crate it names:
//! rustdoc refuses a broken one), and strings read (`#[serde(with = "serde_bytes")]` names a crate).
//!
//! **A finding** is
//!
//! - a dependency whose name in code no source of its package writes as a word, whatever its kind; or
//! - a dev-dependency that repeats one of the package's normal dependencies — one for every platform, not optional —
//!   and turns on no feature that one does not: the tests have the normal one.
//!
//! **Not a finding**: a package's dev-dependency on itself (its own features turned on for its tests; `check-layers`
//! counts no edge for it either), and a dependency the package's own features forward a feature to (`dep/feature`,
//! `dep?/feature`): an edge kept to turn a feature on below, as `ngfxe-web-factory`'s `dsp-lle` turns on the
//! session's. Both are noted.
//!
//! **Does not see**: a name used without being written (a macro's expansion from another crate), and a word written
//! for something else of the same spelling (a local `bytes`): it counts as a use, so a lead can be missed, never a
//! finding made up. `--self-test` runs it over planted packages.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;

use crate::util::lex::without_comments;
use crate::util::workspace::{self, Dep, DepKind, Member};
use crate::util::{report::Check, report::Report, tree::Source, tree::files_where};

/// `check-unused-deps`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-unused-deps", check, self_test);

pub(crate) fn check(root: &Path) -> Result<Report> {
    let ws = workspace::load(root)?;
    let graph = workspace::resolved(root)?;
    let libs: BTreeMap<&str, &str> = graph
        .packages
        .iter()
        .filter_map(|p| Some((p.name.as_str(), p.lib.as_deref()?)))
        .collect();
    let dirs: Vec<&str> = ws.members.iter().map(|m| m.dir.as_str()).collect();
    let files = files_where(root, Source::Worktree, |p| {
        p.ends_with(".rs") && member_of(&dirs, p).is_some()
    })?;
    let sources: Vec<(&str, String)> = files
        .iter()
        .map(|f| (f.path.as_str(), String::from_utf8_lossy(&f.data).into_owned()))
        .collect();
    let code = gather(&dirs, sources.iter().map(|(p, t)| (*p, t.as_str())));
    let mut r = judge(&ws.members, |name| libs.get(name).copied(), &code);
    r.note(format!(
        "{} packages, {} manifest lines, {} sources read",
        ws.members.len(),
        ws.members.iter().map(|m| m.deps.len()).sum::<usize>(),
        sources.len()
    ));
    Ok(r)
}

/// The member whose folder holds `path`: the deepest (a member inside another's folder has its own sources).
fn member_of<'a>(dirs: &[&'a str], path: &str) -> Option<&'a str> {
    dirs.iter()
        .copied()
        .filter(|d| d.is_empty() || path.strip_prefix(d).is_some_and(|rest| rest.starts_with('/')))
        .max_by_key(|d| d.len())
}

/// Each member's sources (path, text) as one searchable text, by the member's folder ([`searchable`]).
fn gather<'a>(dirs: &[&'a str], sources: impl Iterator<Item = (&'a str, &'a str)>) -> BTreeMap<&'a str, String> {
    let mut code: BTreeMap<&str, String> = BTreeMap::new();
    for (path, text) in sources {
        if let Some(dir) = member_of(dirs, path) {
            let all = code.entry(dir).or_default();
            all.push_str(&searchable(text));
            all.push('\n');
        }
    }
    code
}

/// What of a source can name a crate: its code and strings, and its doc comments' links.
fn searchable(src: &str) -> String {
    let mut out = without_comments(src);
    for line in src.lines() {
        let t = line.trim_start();
        if let Some(doc) = t.strip_prefix("///").or_else(|| t.strip_prefix("//!")) {
            for link in links(doc) {
                out.push('\n');
                out.push_str(link);
            }
        }
    }
    out
}

/// A doc comment's links: each `[…]` (`[`a::B`]`, `[text][a::B]`), each `](…)` destination, and a reference
/// definition's (`[name]: a::B`).
fn links(doc: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = doc;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else { break };
        out.push(&after[..close]);
        let tail = &after[close + 1..];
        if let Some(dest) = tail.strip_prefix('(') {
            out.push(dest.split(')').next().unwrap_or(dest));
        } else if let Some(dest) = tail.strip_prefix(':') {
            out.push(dest);
        }
        rest = tail;
    }
    out
}

/// Whether `text` holds `word` as a word: neither side touching a letter, a digit or `_`.
fn names(text: &str, word: &str) -> bool {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = text.as_bytes();
    text.match_indices(word).any(|(at, _)| {
        let before = at.checked_sub(1).and_then(|i| bytes.get(i)).copied();
        let after = bytes.get(at + word.len()).copied();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

/// The name a dependency is written by in code: its rename's, else its package's library's (`lib_of`), else its
/// name's, `-` as `_`.
fn written<'a>(d: &Dep, lib_of: &impl Fn(&str) -> Option<&'a str>) -> String {
    match (&d.rename, lib_of(&d.name)) {
        (Some(key), _) => key.replace('-', "_"),
        (None, Some(lib)) => lib.to_owned(),
        (None, None) => d.name.replace('-', "_"),
    }
}

/// The dependency's line in words: its kind, and whether it is optional or for some platforms.
fn line(d: &Dep) -> String {
    let kind = match d.kind {
        DepKind::Normal => "dependency",
        DepKind::Dev => "dev-dependency",
        DepKind::Build => "build-dependency",
    };
    let optional = if d.optional { " (optional)" } else { "" };
    let target = d.target.as_ref().map_or_else(String::new, |t| format!(" (for `{t}`)"));
    format!(
        "the {kind} `{}`{optional}{target}",
        d.rename.as_deref().unwrap_or(&d.name)
    )
}

/// Whether the normal dependency `n` gives the tests all the dev-dependency `d` does: the same package under the same
/// name, for every platform and not optional, with every feature `d` turns on (and its default ones, if `d` keeps
/// them).
fn covers(n: &Dep, d: &Dep) -> bool {
    n.kind == DepKind::Normal
        && n.name == d.name
        && n.rename == d.rename
        && n.target.is_none()
        && !n.optional
        && (n.default_features || !d.default_features)
        && d.features.iter().all(|f| n.features.contains(f))
}

/// The findings over `members`, each member's searchable sources by its folder in `code` ([`gather`]); `lib_of`: a
/// package's library name, where the graph knows it.
fn judge<'a>(members: &[Member], lib_of: impl Fn(&str) -> Option<&'a str>, code: &BTreeMap<&str, String>) -> Report {
    let mut r = Report::new("check-unused-deps");
    let mut kept = Vec::new();
    for m in members {
        let text = code.get(m.dir.as_str()).map_or("", String::as_str);
        let shown = if m.dir.is_empty() { "the root" } else { m.dir.as_str() };
        for d in &m.deps {
            let word = written(d, &lib_of);
            if names(text, &word) {
                continue;
            }
            let key = d.rename.as_deref().unwrap_or(&d.name);
            let forwarded = m.features.values().flatten().any(|f| {
                f.strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('/') || rest.starts_with("?/"))
            });
            if d.name == m.name {
                kept.push(format!("{} -> itself (its tests' features)", m.name));
            } else if forwarded {
                kept.push(format!("{} -> {key} (a feature forwarded)", m.name));
            } else {
                r.fail(format!(
                    "{}: {} is named by no source of `{shown}/` (`{word}`) -- drop it from the manifest (a \
                     dependency kept to turn a feature on below is one the package's features forward to)",
                    m.name,
                    line(d)
                ));
            }
        }
        for d in m.deps.iter().filter(|d| d.kind == DepKind::Dev && d.name != m.name) {
            if m.deps.iter().any(|n| covers(n, d)) {
                r.fail(format!(
                    "{}: {} repeats the normal one and turns on no feature of its own -- drop it (the tests have the \
                     normal one)",
                    m.name,
                    line(d)
                ));
            }
        }
    }
    if !kept.is_empty() {
        r.note(format!("named by no source, kept for features: {}", kept.join(", ")));
    }
    r
}

/// Planted packages: every way a dependency is named (a path, a `use` group, a rename, a library named apart from its
/// package, a doc link, a string), every way it is not (a plain comment, a nested package's source, a word's part),
/// the two kept kinds and the repeats.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-unused-deps --self-test");
    let dep = |name: &str, kind: DepKind| Dep {
        name: name.to_owned(),
        rename: None,
        kind,
        optional: false,
        path: name.starts_with("ngfxe-"),
        target: None,
        features: Vec::new(),
        default_features: true,
    };
    let normal = |name: &str| dep(name, DepKind::Normal);
    let dev = |name: &str| dep(name, DepKind::Dev);
    let a = Member {
        name: "ngfxe-a".to_owned(),
        dir: "src/x/libs/g/ngfxe-a".to_owned(),
        deps: vec![
            normal("ngfxe-path"),
            normal("ngfxe-group"),
            Dep {
                rename: Some("toml-nostd".to_owned()),
                ..normal("toml")
            },
            normal("md-5"),
            normal("ngfxe-doc-link"),
            normal("serde_bytes"),
            normal("ngfxe-comment"),
            normal("ngfxe-nested"),
            normal("ngfxe-part"),
            normal("ngfxe-forwarded"),
            Dep {
                features: vec!["fixture".to_owned()],
                ..dev("ngfxe-a")
            },
            // repeats ngfxe-path: a finding; turns a feature on: none
            dev("ngfxe-path"),
            Dep {
                features: vec!["trial".to_owned()],
                ..dev("ngfxe-group")
            },
            // a normal one behind a feature: the tests need their own
            Dep {
                optional: true,
                ..normal("ngfxe-opt")
            },
            dev("ngfxe-opt"),
            // the normal one for some platforms only
            Dep {
                target: Some("cfg(unix)".to_owned()),
                ..normal("ngfxe-unix")
            },
            dev("ngfxe-unix"),
        ],
        features: BTreeMap::from([("lle".to_owned(), vec!["ngfxe-forwarded?/lle".to_owned()])]),
        ..Member::default()
    };
    let nested = Member {
        name: "ngfxe-a-derive".to_owned(),
        dir: "src/x/libs/g/ngfxe-a/derive".to_owned(),
        ..Member::default()
    };
    let lib = "\
//! [`ngfxe_doc_link::Thing`] is linked; `ngfxe_comment` is only a code span
// ngfxe_comment::Gone
use ngfxe_path::X;
use {ngfxe_group::Y, std::fmt};
fn f() -> u8 { toml_nostd::from_str(\"\").unwrap_or(md5::compute(b\"\")[0]) }
#[serde(with = \"serde_bytes\")]
struct S;
const NGFXE_PART_SIZE: usize = ngfxe_partly::N;
/* ngfxe_comment again */
";
    let tests = "#[test]\nfn t() { let _ = ngfxe_opt::Z; let _ = ngfxe_unix::W; }\n";
    let derive = "use ngfxe_nested::Inner;\n";
    let members = [a, nested];
    let dirs: Vec<&str> = members.iter().map(|m| m.dir.as_str()).collect();
    let code = gather(
        &dirs,
        [
            ("src/x/libs/g/ngfxe-a/src/lib.rs", lib),
            ("src/x/libs/g/ngfxe-a/tests/t.rs", tests),
            ("src/x/libs/g/ngfxe-a/derive/src/lib.rs", derive),
            ("src/x/libs/g/ngfxe-ab/src/lib.rs", "use ngfxe_comment::Here;\n"),
        ]
        .into_iter(),
    );
    let got = judge(&members, |name| (name == "md-5").then_some("md5"), &code);
    let mut want = vec![
        "the dependency `ngfxe-comment` is named by no source",
        "the dependency `ngfxe-nested` is named by no source",
        "the dependency `ngfxe-part` is named by no source",
        "the dev-dependency `ngfxe-path` repeats the normal one",
    ];
    for f in &got.failures {
        match want.iter().position(|w| f.contains(w)) {
            Some(i) => {
                want.remove(i);
            }
            None => r.fail(format!("a finding not planted: {f}")),
        }
    }
    for w in want {
        r.fail(format!("not found: {w} ({:?})", got.failures));
    }
    let kept = got.notes.join(" ");
    for k in ["ngfxe-a -> itself", "ngfxe-a -> ngfxe-forwarded (a feature forwarded)"] {
        if !kept.contains(k) {
            r.fail(format!("not noted as kept: {k} ({kept})"));
        }
    }
    let first = links("see [`a::B`], [the c](c::D) and [e][f::G]");
    if first != ["`a::B`", "the c", "c::D", "e", "f::G"] {
        r.fail(format!("a doc comment's links: {first:?}"));
    }
    if links(" [g]: h::I") != ["g", " h::I"] {
        r.fail(format!("a reference definition: {:?}", links(" [g]: h::I")));
    }
    r
}
