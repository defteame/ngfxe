// SPDX-License-Identifier: MPL-2.0

//! The self-test's negative controls run: a fixture's policy and members judged with a mutation
//! applied (`run_fixture`), and the inclusions' controls over planted sources (`includes_self_test`).

use super::*;

/// The findings of [`judge`] over a policy text and members (with `drop`'s dependencies removed, then `extra`'s `a ->
/// b[:dev|:build]` added, and `regroup` (crate, group) applied).
pub(super) fn run_fixture(policy: &str, extra: &[&str], drop: &[&str], regroup: &[(&str, &str)]) -> Vec<String> {
    let fx: Fixture = match toml::from_str(policy) {
        Ok(f) => f,
        Err(e) => return vec![format!("the fixture does not parse: {e}")],
    };
    let mut members: BTreeMap<String, Member> = BTreeMap::new();
    for (name, group, deps) in FIXTURE_MEMBERS {
        let deps = deps
            .iter()
            .map(|d| match d.strip_suffix(":dev") {
                Some(n) => (n.to_owned(), DepKind::Dev),
                None => ((*d).to_owned(), DepKind::Normal),
            })
            .collect();
        members.insert(
            (*name).to_owned(),
            Member {
                manifest: PathBuf::new(),
                group: (*group).to_owned(),
                deps,
                target_kinds: Vec::new(),
            },
        );
    }
    for e in drop {
        let (a, b) = e.split_once(" -> ").expect("an edge");
        if let Some(m) = members.get_mut(a) {
            m.deps.retain(|(d, _)| d != b);
        }
    }
    for e in extra {
        let (a, b) = e.split_once(" -> ").expect("an edge");
        let (b, kind) = match (b.strip_suffix(":dev"), b.strip_suffix(":build")) {
            (Some(b), _) => (b, DepKind::Dev),
            (None, Some(b)) => (b, DepKind::Build),
            (None, None) => (b, DepKind::Normal),
        };
        if let Some(m) = members.get_mut(a) {
            m.deps.push((b.to_owned(), kind));
        }
    }
    for (c, g) in regroup {
        if let Some(m) = members.get_mut(*c) {
            (*g).clone_into(&mut m.group);
        }
    }
    judge(&fx.layers, &fx.crates, &members).failures
}

/// The inclusions' negative controls over planted sources: an inclusion inside its package is no finding; a file by
/// `include_str!` that leaves it is found until listed with its source; a module by `#[path]` that leaves it is found
/// whatever the rows say, and a row listing it fails too; a row whose source no longer takes the file, a row with no
/// source and a file listed twice each fail.
pub(super) fn includes_self_test(r: &mut Report) {
    let tree = [
        "Cargo.toml",
        "crates/x/ngfxe-x-one/Cargo.toml",
        "crates/x/ngfxe-x-two/Cargo.toml",
        "crates/x/ngfxe-x-two/src/lib.rs",
        "docs/x/scratch/Cargo.toml",
        "fuzz/Cargo.toml",
        "tests/Cargo.toml",
    ]
    .map(str::to_owned);
    let dirs = package_dirs(&tree);
    if dirs != ["crates/x/ngfxe-x-one", "crates/x/ngfxe-x-two", "fuzz", "tests"] {
        r.fail(format!("the packages' folders: {dirs:?}"));
    }
    let sources = [
        (
            "crates/x/ngfxe-x-one/src/lib.rs",
            "const A: &str = include_str!(\"../tests/golden/a.tsv\");\n#[path = \"inner.rs\"]\nmod inner;\n",
        ),
        (
            "crates/x/ngfxe-x-one/tests/t.rs",
            "// a test\n#[path = \"../../ngfxe-x-two/tests/support/mod.rs\"]\nmod support;\n",
        ),
        (
            "tests/tests/trial.rs",
            "const G: &str = include_str!(\"../../crates/x/ngfxe-x-two/tests/golden/g.tsv\");\n",
        ),
        (
            "crates/x/ngfxe-x-two/src/keys.rs",
            "pub const K: &str = include_str!(\"../../../../data/keys.ini\");\n",
        ),
        (
            "fuzz/fuzz_targets/f.rs",
            "#[path = \"../../crates/x/ngfxe-x-two/tests/support/mod.rs\"]\nmod support;\n",
        ),
    ];
    let left = leaving(&dirs, sources.iter().copied());
    let support = "crates/x/ngfxe-x-two/tests/support/mod.rs";
    let golden = "crates/x/ngfxe-x-two/tests/golden/g.tsv";
    let row = |file: &str, by: &[&str]| policy::IncludedFile {
        file: file.to_owned(),
        by: by.iter().map(|s| (*s).to_owned()).collect(),
        why: String::from("planted"),
    };
    let both = ["crates/x/ngfxe-x-one/tests/t.rs", "fuzz/fuzz_targets/f.rs"];
    let listed = || {
        vec![
            row(golden, &["tests/tests/trial.rs"]),
            row("data/keys.ini", &["crates/x/ngfxe-x-two/src/keys.rs"]),
        ]
    };
    // the two modules by `#[path]` across packages: found whatever the rows say
    let modules = [
        "crates/x/ngfxe-x-one/tests/t.rs:2: takes its module from `crates/x/ngfxe-x-two/tests/support/mod.rs`, a file of \
         the package at `crates/x/ngfxe-x-two/` — a module shared by `#[path]` across packages",
        "fuzz/fuzz_targets/f.rs:1: takes its module from `crates/x/ngfxe-x-two/tests/support/mod.rs`, a file of the \
         package at `crates/x/ngfxe-x-two/` — a module shared by `#[path]` across packages",
    ];
    let and_modules = |v: &[&'static str]| modules.iter().copied().chain(v.iter().copied()).collect::<Vec<_>>();
    let with = |change: &dyn Fn(&mut Vec<policy::IncludedFile>)| {
        let mut rows = listed();
        change(&mut rows);
        rows
    };
    type Case<'a> = (&'a str, Vec<policy::IncludedFile>, Vec<&'a str>);
    let cases: Vec<Case<'_>> = vec![
        ("every data file listed", listed(), and_modules(&[])),
        (
            "nothing listed",
            vec![],
            and_modules(&[
                "tests/tests/trial.rs:1: compiles in `crates/x/ngfxe-x-two/tests/golden/g.tsv`, a file of the package",
                "crates/x/ngfxe-x-two/src/keys.rs:1: compiles in `data/keys.ini`, a file of no package",
            ]),
        ),
        (
            "a module's row",
            with(&|rows| rows.push(row(support, &both))),
            and_modules(&[
                "[layers.includes] `crates/x/ngfxe-x-two/tests/support/mod.rs`: a module shared by `#[path]`, which no \
                 row lists",
            ]),
        ),
        (
            "a source the row does not name",
            with(&|rows| rows[0].by = vec![String::from("tests/tests/other.rs")]),
            and_modules(&[
                "tests/tests/trial.rs:1: compiles in `crates/x/ngfxe-x-two/tests/golden/g.tsv`: [layers.includes] lists \
                 the file, and not this source",
                "[layers.includes] `crates/x/ngfxe-x-two/tests/golden/g.tsv`: `tests/tests/other.rs` does not compile it in",
            ]),
        ),
        (
            "a source that no longer takes the file",
            with(&|rows| rows[0].by.push(String::from("tests/tests/other.rs"))),
            and_modules(&[
                "[layers.includes] `crates/x/ngfxe-x-two/tests/golden/g.tsv`: `tests/tests/other.rs` does not compile it in",
            ]),
        ),
        (
            "a row with no source",
            with(&|rows| rows.push(row("data/gone.ini", &[]))),
            and_modules(&["[layers.includes] `data/gone.ini`: names no source that takes it"]),
        ),
        (
            "a file listed twice",
            with(&|rows| rows.push(row(golden, &["tests/tests/trial.rs"]))),
            and_modules(&["[layers.includes] `crates/x/ngfxe-x-two/tests/golden/g.tsv`: listed twice"]),
        ),
    ];
    for (what, rows, want) in cases {
        let mut got = Report::new("x");
        check_includes(&policy::Includes { files: rows }, &dirs, &left, &mut got);
        let got = got.failures;
        let missed = want.iter().any(|w| !got.iter().any(|g| g.contains(w)));
        if missed || got.len() != want.len() {
            r.fail(format!("inclusions, {what}: expected {want:?}, got {got:?}"));
        }
    }
}
