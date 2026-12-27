// SPDX-License-Identifier: MPL-2.0

//! `check-scopes`: no scoped check is vacuous.
//!
//! A check scoped by a glob, a crate-name pattern, a file, a crate, a layer or a test binary passes trivially once a
//! rename empties its scope. This check holds every declared scope to something that exists:
//!
//! | Kind | Holds when |
//! |---|---|
//! | glob | at least one file of the working tree (tracked or untracked, not ignored) matches it |
//! | file | that path is a file of the working tree |
//! | crate pattern | **each** alternative of an `a|b*|c-*` pattern matches a workspace crate |
//! | crate | it is a workspace crate |
//! | layer | `repo-policy.toml` defines it (or it is `*`; `fw-*`: one layer of the family) |
//! | test binary | a workspace test target's name matches it (a glob over the name) |
//! | feature | a workspace crate's manifest declares it |
//! | npm package | a package of `package-lock.json` matches it |
//! | test filter | a nextest filterset: every program it names is a test program of the workspace, and each of its parts joined by `|` selects one (`crate::gate::filters`) |
//!
//! **The scopes** are [`declared`]'s: every scope `repo-policy.toml` declares and every scope a check holds in code
//! (the generators' inputs, the parity and GUI paths' roots, the web graph's crates, the tiers' test targets and the
//! filters validate passes nextest among them), and the filters of the test runner's settings, `.config/nextest.toml`
//! ([`nextest_settings_filters`]). A new scoped check registers its scopes there; `--self-test` proves each kind fails
//! on a scope that matches nothing and passes on one that matches.
//!
//! The `[layers.peers]` and `[layers.exceptions]` edges' dependencies and the `[crates]` table are `check-layers`' own
//! (a crate it does not know, an edge with no dependency behind it, an exception no rule needs).
//!
//! **And every ignored test is run by something**: each `#[ignore` test of a workspace test target is run by a row of
//! `validate`'s table (`--ignored` with filters that select it, `crate::gate::validate::covers`), by the firmware and
//! archive filters (`--run-ignored all`), as a generator's writer (`gen::pairs`), as the phone tools' test (`cargo
//! xtask phonetools`), or its target is listed in `validate`'s `ON_DEMAND` with why; each row there names such a
//! target. A target whose tests are named at run time (libtest-mimic's `with_ignored_flag(`, the test kit's
//! `trial::on_die(name, build, ignored, body)` with an `ignored` other than `false`) or by a macro is judged whole.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use ngfxe_testkit::glob::glob_match;
use serde_json::Value;

use crate::util::policy::{self, Policy};
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;

/// `check-scopes`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-scopes", check, self_test);

/// What a scope names, and so what must exist for it to hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// A glob over the working tree's paths.
    Glob,
    /// One path of the working tree.
    File,
    /// An `a|b*|c-*` pattern over crate names: each alternative must match a crate.
    CratePattern,
    /// One workspace crate.
    Crate,
    /// One layer of `repo-policy.toml` (or `*`).
    Layer,
    /// A glob over the workspace's test targets' names.
    TestBinary,
    /// A glob over the names of `package-lock.json`'s packages.
    NpmPackage,
    /// A Cargo feature some workspace crate declares.
    Feature,
    /// A nextest filterset over the workspace's test programs (`crate::gate::filters`).
    Filter,
}

/// One declared scope: the check (or policy key) that holds it, what it is, and its pattern.
#[derive(Debug)]
pub(crate) struct Scope {
    pub(crate) check: String,
    pub(crate) kind: Kind,
    pub(crate) pattern: String,
}

fn scope(check: impl Into<String>, kind: Kind, pattern: impl Into<String>) -> Scope {
    Scope {
        check: check.into(),
        kind,
        pattern: pattern.into(),
    }
}

/// What exists: the working tree's paths, the workspace's crates and test targets, the policy's layers, the npm
/// packages.
#[derive(Default)]
pub(crate) struct Tree {
    pub(crate) files: BTreeSet<String>,
    pub(crate) crates: BTreeSet<String>,
    pub(crate) tests: BTreeSet<String>,
    pub(crate) layers: BTreeSet<String>,
    pub(crate) npm: BTreeSet<String>,
    /// Every feature a workspace crate's manifest declares.
    pub(crate) features: BTreeSet<String>,
    /// The test programs nextest can run, from the workspace's targets.
    pub(crate) programs: Vec<crate::gate::filters::Program>,
    /// The test targets whose source registers an ignored test, (package, target), each with its ignored tests' names
    /// ([`ignored_tests`]: none for a target judged whole).
    pub(crate) ignoring: BTreeMap<(String, String), Vec<String>>,
}

/// Every scope a check of this repository holds: `repo-policy.toml`'s, then the ones xtask's checks hold in code.
pub(crate) fn declared(pol: &Policy) -> Vec<Scope> {
    use Kind::{Crate, CratePattern, Feature, File, Filter, Glob, Layer, NpmPackage, TestBinary};
    let mut v = Vec::new();
    // repo-policy.toml
    v.push(scope(
        "[layers.tracks] tools (the tools-track rule)",
        CratePattern,
        &pol.layers.tracks.tools,
    ));
    v.extend(
        pol.layers
            .tracks
            .tools_may
            .iter()
            .map(|l| scope("[layers.tracks] tools_may (the tools-track rule)", Layer, l)),
    );
    v.extend(
        pol.layers
            .tracks
            .tools_dev
            .iter()
            .map(|c| scope("[layers.tracks] tools_dev (the tools-track rule)", Crate, c)),
    );
    // The kinds, the listed exceptions and the products rule's layers
    for k in &pol.layers.kinds.rules {
        let at = format!("[layers.kinds] `{}`", k.kind);
        v.push(scope(at.clone(), CratePattern, &k.crates));
        v.push(scope(at.clone(), Glob, format!("{}/*/Cargo.toml", k.group)));
        v.extend(k.layer.iter().map(|l| scope(at.clone(), Layer, l)));
    }
    for x in &pol.layers.kinds.exceptions {
        v.push(scope("[layers.kinds] exceptions", Crate, &x.krate));
        v.extend(
            x.group
                .iter()
                .map(|g| scope("[layers.kinds] exceptions", Glob, format!("{g}/*/Cargo.toml"))),
        );
        v.extend(x.layer.iter().map(|l| scope("[layers.kinds] exceptions", Layer, l)));
    }
    for x in &pol.layers.exceptions.edges {
        if let Some((a, b)) = x.edge.split_once(" -> ") {
            v.push(scope("[layers.exceptions]", Crate, a));
            v.push(scope("[layers.exceptions]", Crate, b));
        }
    }
    for (layer, def) in &pol.layers.defs {
        v.extend(def.may.iter().map(|m| scope(format!("[layers] {layer}.may"), Layer, m)));
        v.extend(
            def.only_from
                .iter()
                .flatten()
                .map(|m| scope(format!("[layers] {layer}.only_from"), Layer, m)),
        );
    }
    v.extend(
        pol.size
            .zones
            .iter()
            .map(|z| scope("[size].zones (check-size)", Glob, &z.path)),
    );
    v.extend(
        pol.size
            .allow
            .iter()
            .map(|a| scope("[size].allow (check-size)", File, &a.path)),
    );
    v.extend(
        pol.guard
            .allow
            .iter()
            .map(|a| scope("[guard].allow (guard)", File, &a.path)),
    );
    v.extend(
        pol.clippy
            .lift
            .keys()
            .map(|k| scope("[clippy.lift] (clippy-conf)", Crate, k)),
    );
    v.extend(
        pol.clippy
            .alone
            .iter()
            .map(|a| scope("[clippy].alone (validate's clippy-alone)", Crate, &a.krate)),
    );
    v.extend(
        pol.globals
            .allow
            .iter()
            .map(|g| scope("[globals].allow (check-no-globals)", Glob, g)),
    );
    v.extend(
        pol.unsafe_code
            .allow
            .iter()
            .map(|g| scope("[unsafe].allow (check-unsafe)", Glob, g)),
    );
    v.extend(
        pol.spdx
            .exempt
            .iter()
            .map(|g| scope("[spdx].exempt (check-spdx)", Glob, g)),
    );
    v.extend(
        pol.model_names
            .scope
            .iter()
            .map(|g| scope("[model_names].scope (check-no-model-names)", Glob, g)),
    );
    v.extend(
        pol.model_names
            .exempt
            .iter()
            .map(|g| scope("[model_names].exempt (check-no-model-names)", Glob, g)),
    );
    v.extend(
        pol.model_names
            .unit_tests
            .iter()
            .map(|g| scope("[model_names].unit_tests (check-no-model-names)", Glob, g)),
    );
    v.extend(
        pol.model_names
            .files
            .iter()
            .map(|x| scope("[model_names].files (check-no-model-names)", File, &x.path)),
    );
    v.extend(
        pol.compositions
            .scope
            .iter()
            .chain(&pol.compositions.allow)
            .map(|g| scope("[compositions] (check-compositions)", Glob, g)),
    );
    v.extend(
        pol.compositions
            .sites
            .iter()
            .map(|x| scope("[compositions].sites (check-compositions)", File, &x.path)),
    );
    v.extend(
        crate::checks::copies::scopes(&pol.copies)
            .into_iter()
            .map(|(p, glob)| scope("[copies] (check-copies)", if glob { Glob } else { File }, p)),
    );
    v.extend(
        crate::checks::homes::scopes(&pol.homes)
            .into_iter()
            .map(|(p, glob)| scope("[homes] (check-homes)", if glob { Glob } else { File }, p)),
    );
    v.extend(
        crate::checks::twins::scopes(&pol.twins)
            .into_iter()
            .map(|(p, glob)| scope("[twins] (check-twins)", if glob { Glob } else { File }, p)),
    );
    v.extend(
        pol.fuzz_or_lint
            .readers
            .iter()
            .map(|x| scope("[fuzz_or_lint] (check-fuzz-or-lint)", Crate, &x.krate)),
    );
    v.push(scope(
        "[reexports].crate (check-reexports)",
        File,
        format!("{}/Cargo.toml", pol.reexports.krate),
    ));
    v.extend(
        crate::checks::chip_names::scopes(&pol.chip_names)
            .into_iter()
            .map(|(p, glob)| {
                scope(
                    "[chip_names] and its vocabulary's sources (check-no-chip-names)",
                    if glob { Glob } else { File },
                    p,
                )
            }),
    );
    v.extend(
        pol.wasm
            .native_only
            .iter()
            .map(|c| scope("[wasm].native_only (validate's clippy for wasm32)", Crate, c)),
    );
    v.extend(
        pol.npm
            .exceptions
            .iter()
            .map(|x| scope("[npm].exceptions (npm licences)", NpmPackage, &x.package)),
    );
    // xtask's checks
    v.extend(
        crate::checks::facts::SCOPE
            .iter()
            .map(|g| scope("check-facts' scope", Glob, *g)),
    );
    v.extend(
        crate::checks::facts::MACHINERY
            .iter()
            .map(|f| scope("check-facts' machinery", File, *f)),
    );
    v.push(scope(
        "check-no-globals' scope",
        Glob,
        crate::checks::globals::GLOBALS_SCOPE,
    ));
    v.extend(
        crate::checks::globals::GLOBALS_EXEMPT
            .iter()
            .map(|g| scope("check-no-globals' exemptions", Glob, *g)),
    );
    v.push(scope(
        "check-view-orders' scope",
        Glob,
        crate::checks::view_orders::SCOPE,
    ));
    v.push(scope("check-debt's register", File, crate::checks::debt::REGISTER));
    v.push(scope(
        "check-layers' leaf layer (a grant of it is never stale)",
        Layer,
        crate::checks::layers::LEAF_LAYER,
    ));
    v.extend(
        crate::checks::send::OUTSIDE_A_SESSION
            .iter()
            .map(|l| scope("check-send's layers outside a session (the Send rule)", Layer, *l)),
    );
    v.extend(
        crate::checks::send::OUTSIDE
            .iter()
            .map(|c| scope("check-send's crates outside a session (the Send rule)", Crate, *c)),
    );
    v.extend(
        crate::checks::headless::GUI_LAYERS
            .iter()
            .map(|l| scope("check-headless' GUI layers (the headless rule)", Layer, *l)),
    );
    v.extend(
        crate::checks::headless::HEADLESS_APPS
            .iter()
            .map(|c| scope("check-headless' headless apps (the headless rule)", Crate, *c)),
    );
    v.extend(
        crate::parity::path::ROOTS
            .iter()
            .map(|c| scope("parity-path's roots", Crate, *c)),
    );
    v.extend(
        crate::ship::affected::scopes()
            .into_iter()
            .map(|(p, glob)| scope("affected's deployables' own files", if glob { Glob } else { File }, p)),
    );
    v.extend(
        crate::parity::gui_path::FILES
            .iter()
            .map(|g| scope("gui-path's files named whole", Glob, *g)),
    );
    v.extend(
        crate::checks::docs::NAMES_OF_RECORD
            .iter()
            .map(|f| scope("check-docs' documents that define names", File, *f)),
    );
    v.extend(crate::checks::residue::scopes().into_iter().map(|(p, glob)| {
        scope(
            "check-residue's documents of record and TI's C paths",
            if glob { Glob } else { File },
            p,
        )
    }));
    v.push(scope(
        "gen products' crates",
        Glob,
        format!(
            "{}/{}*/src/lib.rs",
            crate::r#gen::products::PRODUCTS_DIR,
            crate::r#gen::products::PRODUCTS_PREFIX
        ),
    ));
    // the generators that are their crates' pairs of tests: each pair's package and test target
    for g in crate::r#gen::pairs::ALL {
        for p in g.pairs {
            let check = format!("gen {}' pair of tests", g.what);
            v.push(scope(&check, Crate, p.package));
            v.push(scope(&check, TestBinary, p.target));
        }
    }
    v.push(scope("gen crates' document", File, crate::r#gen::crates::DOC));
    v.extend(
        crate::r#gen::crates::family_layers::all()
            .into_iter()
            .map(|l| scope("gen crates' family index: the layers it reads", Layer, l)),
    );
    let (web_crates, web_features) = crate::ship::web::graph::scopes();
    v.extend(
        web_crates
            .into_iter()
            .map(|c| scope("web's graph checks and modules", Crate, c)),
    );
    v.extend(
        web_features
            .into_iter()
            .map(|f| scope("web's graph checks: the features a module leaves out", Feature, f)),
    );
    v.push(scope(
        "the product catalog's facts",
        Glob,
        "src/product-catalog/data/*/*/facts.yaml",
    ));
    for doc in [
        "README.md",
        "OVERVIEW.md",
        "SCHEMA.md",
        "hardware.yaml",
        "corrections.yaml",
        "index.yaml",
    ] {
        v.push(scope(
            "catalog check's documents",
            File,
            format!("{}/{doc}", crate::r#gen::emulation::FACTS),
        ));
    }
    for table in [
        crate::r#gen::emulation::kb::TABLE_PATH,
        crate::r#gen::emulation::kb::VOCABULARY_PATH,
        crate::r#gen::emulation::kb::FAMILIES_PATH,
        crate::r#gen::emulation::lists::BUILDS_PATH,
    ] {
        v.push(scope("catalog gen's tables", File, table));
    }
    for generation in crate::r#gen::emulation::GENERATIONS {
        v.push(scope(
            "catalog gen's tables",
            File,
            crate::r#gen::emulation::lists::products_path(generation),
        ));
        v.push(scope(
            "gen emulation's data",
            File,
            crate::r#gen::emulation::products_path(generation),
        ));
    }
    for file in [
        crate::r#gen::emulation::HARDWARE,
        crate::r#gen::emulation::DESIGNED,
        crate::r#gen::emulation::SOURCES,
        crate::r#gen::emulation::lists::PRODUCT_FILE_PATH,
        crate::r#gen::emulation::COVERAGE,
    ] {
        v.push(scope("gen emulation's data", File, file));
    }
    v.push(scope(
        "skins check's packages",
        Glob,
        format!("{}/*/{}", crate::checks::skins::DIR, ngfxe_skin::v5::MANIFEST),
    ));
    v.extend(
        crate::gate::validate::FIRMWARE_TRIAL_BINARIES
            .iter()
            .map(|b| scope("validate's firmware trials (left to the default tier)", TestBinary, *b)),
    );
    v.extend(
        crate::gate::validate::test_targets()
            .into_iter()
            .map(|b| scope("validate's steps' test targets", TestBinary, b)),
    );
    v.extend(
        crate::gate::validate::nextest_filters()
            .into_iter()
            .map(|(what, f)| scope(what, Filter, f)),
    );
    v
}

/// The settings file of the test runner, whose filters name test programs.
pub(crate) const NEXTEST_SETTINGS: &str = ".config/nextest.toml";

/// The filters of the test runner's settings `text` (`.config/nextest.toml`), each with where it is: every profile's
/// `default-filter`, and the `filter` of each of its overrides and scripts (`profile.default.overrides[0]`).
///
/// # Errors
/// The text is not TOML.
pub(crate) fn nextest_settings_filters(text: &str) -> Result<Vec<(String, String)>> {
    let doc: toml::Table = text.parse().context("it is not TOML")?;
    let mut out = Vec::new();
    for (name, profile) in doc.get("profile").and_then(toml::Value::as_table).into_iter().flatten() {
        if let Some(f) = profile.get("default-filter").and_then(toml::Value::as_str) {
            out.push((format!("profile.{name}.default-filter"), f.to_owned()));
        }
        for list in ["overrides", "scripts"] {
            let entries = profile.get(list).and_then(toml::Value::as_array).into_iter().flatten();
            for (i, entry) in entries.enumerate() {
                if let Some(f) = entry.get("filter").and_then(toml::Value::as_str) {
                    out.push((format!("profile.{name}.{list}[{i}]"), f.to_owned()));
                }
            }
        }
    }
    Ok(out)
}

/// The scopes of the test runner's settings at `root` ([`NEXTEST_SETTINGS`]): each filter it holds; none without the
/// file.
fn nextest_scopes(root: &Path) -> Result<Vec<Scope>> {
    let path = root.join(NEXTEST_SETTINGS);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    let filters = nextest_settings_filters(&text).context(NEXTEST_SETTINGS)?;
    Ok(filters
        .into_iter()
        .map(|(at, f)| {
            scope(
                format!("the test runner's settings ({NEXTEST_SETTINGS}) {at}"),
                Kind::Filter,
                f,
            )
        })
        .collect())
}

/// Whether one alternative-free glob or name matches.
fn any_match<'a>(mut names: impl Iterator<Item = &'a String>, pattern: &str) -> bool {
    names.any(|n| glob_match(pattern, n))
}

/// The findings for `scopes` against `tree`: one per scope (or per pattern alternative) that matches nothing.
pub(crate) fn judge(scopes: &[Scope], tree: &Tree, r: &mut Report) {
    for s in scopes {
        let p = s.pattern.as_str();
        let empty = |what: &str| format!("{}: `{p}` matches no {what} (a vacuous scope: fix or drop it)", s.check);
        match s.kind {
            Kind::Glob => {
                if !any_match(tree.files.iter(), p) {
                    r.fail(empty("file"));
                }
            }
            Kind::File => {
                if !tree.files.contains(p) {
                    r.fail(format!(
                        "{}: `{p}` is not a file of the tree (a vacuous scope: fix or drop it)",
                        s.check
                    ));
                }
            }
            Kind::CratePattern => {
                for alt in p.split('|') {
                    if !tree.crates.iter().any(|c| policy::name_matches(alt, c)) {
                        r.fail(format!(
                            "{}: the alternative `{alt}` of `{p}` matches no workspace crate (a vacuous scope: fix or \
                             drop it)",
                            s.check
                        ));
                    }
                }
            }
            Kind::Crate => {
                if !tree.crates.contains(p) {
                    r.fail(format!(
                        "{}: `{p}` is not a workspace crate (a vacuous scope: fix or drop it)",
                        s.check
                    ));
                }
            }
            Kind::Layer => {
                if p != "*" && !tree.layers.iter().any(|l| policy::layer_matches(p, l)) {
                    r.fail(format!(
                        "{}: `{p}` is not a layer of repo-policy.toml (fix or drop it)",
                        s.check
                    ));
                }
            }
            Kind::TestBinary => {
                if !any_match(tree.tests.iter(), p) {
                    r.fail(empty("test target"));
                }
            }
            Kind::NpmPackage => {
                if !any_match(tree.npm.iter(), p) {
                    r.fail(empty("package of the npm locks"));
                }
            }
            Kind::Feature => {
                if !tree.features.contains(p) {
                    r.fail(format!(
                        "{}: `{p}` is a feature of no workspace crate (a vacuous scope: fix or drop it)",
                        s.check
                    ));
                }
            }
            Kind::Filter => {
                for why in crate::gate::filters::vacant(p, &tree.programs) {
                    r.fail(format!("{}: `{p}`: {why} (a vacuous scope: fix or drop it)", s.check));
                }
            }
        }
    }
}

/// Whether a test target's source registers an ignored test: `#[ignore` in its code, or a trial ignored at run time
/// ([`ignores_at_run_time`]).
pub(crate) fn ignores(src: &str) -> bool {
    let code = util::lex::code_only(src);
    code.contains("#[ignore") || ignores_at_run_time(&code)
}

/// Whether `code` (comments and strings blanked) registers a libtest-mimic trial that may be ignored at run time:
/// `with_ignored_flag(`, or the test kit's die-backed trial, `on_die(name, build, ignored, body)`, whose third argument
/// is not the literal `false` (it sets the flag on the trial it makes).
fn ignores_at_run_time(code: &str) -> bool {
    code.contains("with_ignored_flag(")
        || code.match_indices("on_die(").any(|(at, call)| {
            let named = !code
                .get(..at)
                .and_then(|before| before.chars().next_back())
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
            named
                && code
                    .get(at + call.len()..)
                    .and_then(third_argument)
                    .is_some_and(|a| a != "false")
        })
}

/// The third argument of a call whose arguments start `args` (just after its opening parenthesis), trimmed: the text
/// between its second and third commas outside any bracket; `None` where the call has fewer.
fn third_argument(args: &str) -> Option<&str> {
    let (mut depth, mut commas, mut from) = (0usize, 0usize, 0usize);
    for (i, c) in args.char_indices() {
        match c {
            '(' | '[' | '{' => depth = depth.saturating_add(1),
            ')' | ']' | '}' if depth > 0 => depth = depth.saturating_sub(1),
            ')' | ']' | '}' | ',' if depth == 0 && commas == 2 => return args.get(from..i).map(str::trim),
            ')' | ']' | '}' => return None,
            ',' if depth == 0 => {
                commas = commas.saturating_add(1);
                from = i.saturating_add(1);
            }
            _ => {}
        }
    }
    None
}

/// The names of the tests a libtest target's source marks `#[ignore`: the `fn` after each such attribute, in order —
/// an empty name where it is not an identifier (a macro's `fn $name`) — and nothing for a libtest-mimic target, whose
/// trials are named at run time ([`ignores_at_run_time`]): such a target is judged whole.
pub(crate) fn ignored_tests(src: &str) -> Vec<String> {
    let code = util::lex::code_only(src);
    if ignores_at_run_time(&code) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = code.get(from..).and_then(|c| c.find("#[ignore")) {
        let at = from + i;
        from = at + "#[ignore".len();
        let Some(j) = code.get(from..).and_then(|c| c.find("fn ")) else {
            break;
        };
        let name: String = code
            .get(from + j + 3..)
            .unwrap_or_default()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        out.push(name);
    }
    out
}

/// Whether something runs the ignored test `name` of `package`'s test target `test` (`None`: the target whole): a row
/// of `validate`'s table that runs it ([`crate::gate::validate::covers`]: by trial), the firmware trials' and the archive
/// tier's filters (their binaries walked with `--run-ignored all`), a generator's pair, whose ignored half `cargo
/// xtask gen` runs, or the phone tools' leg, whose trial `cargo xtask phonetools` runs ([`crate::phonetools::TRIAL`]).
fn run_by_a_step(package: &str, test: &str, name: Option<&str>) -> bool {
    crate::gate::validate::covers(package, test, name)
        || crate::gate::validate::walked(test)
        || crate::r#gen::pairs::names(package, test)
        || (package, test) == crate::phonetools::TRIAL
}

/// The coverage rule: a finding for each ignored test of `tree.ignoring` that `named` does not run — by
/// trial where the source names its tests, else by target — unless its target is in `on_demand`; and for each row of
/// `on_demand` that names no such target or gives no reason.
pub(crate) fn judge_coverage(
    tree: &Tree,
    named: &dyn Fn(&str, &str, Option<&str>) -> bool,
    on_demand: &[(&str, &str)],
    r: &mut Report,
) {
    for ((pkg, test), tests) in &tree.ignoring {
        let row = format!("{pkg}/{test}");
        if on_demand.iter().any(|(t, _)| *t == row) {
            continue;
        }
        let whole = tests.is_empty() || tests.iter().any(String::is_empty);
        if whole {
            if !named(pkg, test, None) {
                r.fail(format!(
                    "{pkg}'s test target `{test}` has ignored tests and no step runs it: name it in a tier's row \
                     (validate's table, tools/xtask/src/gate/validate/steps.rs) or list it in validate's ON_DEMAND with why it is \
                     run by hand"
                ));
            }
            continue;
        }
        for t in tests {
            if !named(pkg, test, Some(t)) {
                r.fail(format!(
                    "{pkg}'s test target `{test}`: its ignored test `{t}` is run by no step: run it in a tier's row \
                     (validate's table, tools/xtask/src/gate/validate/steps.rs: `--ignored`, and filters that select it) or list \
                     the target in validate's ON_DEMAND with why it is run by hand"
                ));
            }
        }
    }
    for (row, why) in on_demand {
        let known = row
            .split_once('/')
            .is_some_and(|(p, t)| tree.ignoring.contains_key(&(p.to_owned(), t.to_owned())));
        if !known {
            r.fail(format!(
                "validate's ON_DEMAND: `{row}` is no package/test target with an ignored test (fix or drop the row)"
            ));
        }
        if why.trim().is_empty() {
            r.fail(format!("validate's ON_DEMAND: `{row}` says no reason"));
        }
    }
}

/// The working tree, the workspace ([`crate::util::workspace`]), the policy's layers and the npm lock's packages.
fn tree(root: &Path, pol: &Policy) -> Result<Tree> {
    let mut t = Tree {
        files: util::tree::paths(root, Source::Worktree)?.into_iter().collect(),
        layers: pol.layers.defs.keys().cloned().collect(),
        ..Tree::default()
    };
    for m in &util::workspace::load(root)?.members {
        for target in m.targets.iter().filter(|t| t.kinds.iter().any(|k| k == "test")) {
            if let Ok(text) = std::fs::read_to_string(&target.src_path)
                && ignores(&text)
            {
                t.ignoring
                    .insert((m.name.clone(), target.name.clone()), ignored_tests(&text));
            }
            t.tests.insert(target.name.clone());
        }
        t.programs.extend(
            m.targets
                .iter()
                .filter_map(|target| crate::gate::filters::Program::of(&m.name, &target.name, &target.kinds)),
        );
        t.crates.insert(m.name.clone());
        t.features.extend(m.features.keys().cloned());
    }
    for name in crate::ship::npm::LOCKS {
        let lock = root.join(name);
        let text = std::fs::read_to_string(&lock).with_context(|| format!("cannot read {}", lock.display()))?;
        let lock: Value = serde_json::from_str(&text).with_context(|| format!("{name} does not parse"))?;
        for path in lock["packages"].as_object().into_iter().flat_map(|o| o.keys()) {
            if path.contains("node_modules/") {
                t.npm.insert(crate::ship::npm::package_of(path).to_owned());
            }
        }
    }
    Ok(t)
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-scopes");
    let pol = policy::load(root)?;
    let mut scopes = declared(&pol);
    scopes.extend(nextest_scopes(root)?);
    let t = tree(root, &pol)?;
    judge(&scopes, &t, &mut r);
    judge_coverage(&t, &run_by_a_step, &crate::gate::validate::ON_DEMAND, &mut r);
    let by_trial: Vec<&Vec<String>> = t
        .ignoring
        .values()
        .filter(|n| !n.is_empty() && n.iter().all(|x| !x.is_empty()))
        .collect();
    r.note(format!(
        "{} scopes over {} files, {} crates, {} test targets ({} with ignored tests: {} judged by trial, {} ignored tests \
         by name, the rest whole; {} run by hand), {} test programs, {} layers, {} npm packages",
        scopes.len(),
        t.files.len(),
        t.crates.len(),
        t.tests.len(),
        t.ignoring.len(),
        by_trial.len(),
        by_trial.iter().map(|n| n.len()).sum::<usize>(),
        crate::gate::validate::ON_DEMAND.len(),
        t.programs.len(),
        t.layers.len(),
        t.npm.len()
    ));
    Ok(r)
}

/// The self-test's cases: a scope of each kind that matches and one that does not; for a test filter, the programs
/// it names as they are, then one renamed (`golden_trials` for `golden_trial`), an alternative of a regular expression
/// or of its group that matches nothing, a conjunction no one program meets, a filter that does not parse. Each: the
/// kind, the pattern, the findings expected.
static SELF_TEST_CASES: [(Kind, &str, usize); 28] = {
    use Kind::{Crate, CratePattern, Feature, File, Filter, Glob, Layer, NpmPackage, TestBinary};
    [
        (Glob, "crates/x/ngfxe-x-*/src/**", 0),
        (Glob, "crates/y/ngfxe-y-*/src/**", 1),
        (File, "docs/x/a-register.md", 0),
        (File, "docs/x/a-register.txt", 1),
        (CratePattern, "ngfxe-y-*|ngfxe-x-*|ngfxe-z*", 0),
        (CratePattern, "ngfxe-y-*|ngfxe-w-*|ngfxe-z*", 1),
        (CratePattern, "ngfxe-w-*|ngfxe-v-*", 2),
        (Crate, "ngfxe-x-one", 0),
        (Crate, "ngfxe-x-two", 1),
        (Layer, "mid-a", 0),
        (Layer, "*", 0),
        (Layer, "mid-b", 1),
        (Layer, "mid-*", 0),
        (Layer, "top-*", 1),
        (TestBinary, "*corpus", 0),
        (TestBinary, "session_landmarks", 1),
        (NpmPackage, "lightningcss*", 0),
        (NpmPackage, "@fontsource-variable/geist*", 0),
        (NpmPackage, "caniuse-lite", 1),
        (Feature, "wide-screen", 0),
        (Feature, "wide-screens", 1),
        (Glob, "**", 0),
        (
            Filter,
            "binary_id(ngfxe-x-one::golden_trials) | package(ngfxe-y-core) & binary(event_order)",
            0,
        ),
        (
            Filter,
            "binary_id(ngfxe-x-one::golden_trial) | package(ngfxe-y-core) & binary(event_order)",
            1,
        ),
        (Filter, "binary(/corpus|parity/)", 1),
        (
            Filter,
            r"test(/^\[NGFXE_/) | binary_id(/::(corpus|session_landmarks)$/)",
            1,
        ),
        (Filter, "package(ngfxe-x-one) & binary(event_order)", 1),
        (Filter, "binary(corpus", 1),
    ]
};

/// Every kind fails on a scope that matches nothing and passes on one that matches; a pattern fails per vacuous
/// alternative.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-scopes --self-test");
    let set = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<BTreeSet<_>>();
    let program = |package: &str, target: &str, kind: &str| {
        crate::gate::filters::Program::of(package, target, &[kind.to_owned()])
    };
    let tree = Tree {
        files: set(&["crates/x/ngfxe-x-one/src/lib.rs", "docs/x/a-register.md"]),
        crates: set(&["ngfxe-x-one", "ngfxe-y-core", "ngfxe-z-kb"]),
        tests: set(&["corpus", "golden_trials"]),
        layers: set(&["low", "mid-a"]),
        npm: set(&["lightningcss-win32-x64-msvc", "@fontsource-variable/geist"]),
        features: set(&["default", "wide-screen"]),
        programs: [
            program("ngfxe-x-one", "ngfxe_x_one", "lib"),
            program("ngfxe-x-one", "corpus", "test"),
            program("ngfxe-x-one", "golden_trials", "test"),
            program("ngfxe-y-core", "event_order", "test"),
        ]
        .into_iter()
        .flatten()
        .collect(),
        ignoring: [
            ("ngfxe-tests", "lle_soak", vec![]),
            ("ngfxe-tests", "lle_speed", vec![]),
            ("ngfxe-cpu-c55x", "mutation_heavy", vec![]),
            ("ngfxe-tests", "desktop_core", vec!["a_phone", "a_factory_build"]),
        ]
        .into_iter()
        .map(|(p, t, n): (&str, &str, Vec<&str>)| {
            ((p.to_owned(), t.to_owned()), n.into_iter().map(str::to_owned).collect())
        })
        .collect(),
    };
    for &(kind, pattern, want) in &SELF_TEST_CASES {
        let mut got = Report::new("x");
        judge(&[scope("case", kind, pattern)], &tree, &mut got);
        if got.failures.len() != want {
            r.fail(format!(
                "{kind:?} `{pattern}`: expected {want} finding(s), got {:?}",
                got.failures
            ));
        }
    }
    // the coverage rule: a step names lle_soak (whole) and desktop_core's first ignored test, not its second; the
    // others by hand, or not
    let named = |_package: &str, t: &str, name: Option<&str>| t == "lle_soak" || name == Some("a_phone");
    let by_hand = [
        ("ngfxe-tests/lle_speed", "a measurement"),
        ("ngfxe-cpu-c55x/mutation_heavy", "the mutation stage"),
    ];
    let coverage: [(&[(&str, &str)], usize); 7] = [
        (&by_hand, 1),
        (&by_hand[..1], 2),
        (&[], 3),
        (
            &[by_hand[0], by_hand[1], ("ngfxe-tests/lle_gone", "a renamed trial")],
            2,
        ),
        (&[by_hand[0], ("ngfxe-cpu-c55x/mutation_heavy", " ")], 2),
        (&[by_hand[0], ("mutation_heavy", "no package")], 3),
        (
            &[
                by_hand[0],
                by_hand[1],
                ("ngfxe-tests/desktop_core", "its factory build by hand"),
            ],
            0,
        ),
    ];
    for (rows, want) in coverage {
        let mut got = Report::new("x");
        judge_coverage(&tree, &named, rows, &mut got);
        if got.failures.len() != want {
            r.fail(format!(
                "the coverage rule over {} row(s): expected {want} finding(s), got {:?}",
                rows.len(),
                got.failures
            ));
        }
    }
    for (src, want) in [
        ("#[test]\n#[ignore = \"by hand\"]\nfn x() {}", true),
        ("Trial::test(n, f).with_ignored_flag(!on)", true),
        ("// #[ignore] in a comment\nlet s = \"with_ignored_flag(\";", false),
        (
            "trials.push(trial::on_die(&name, b.name, ignored, move |c| f(b, c)));",
            true,
        ),
        (
            "trial::on_die(&format!(\"{what}, {build}\"), build, !sampled(build, 2), f)",
            true,
        ),
        (
            "trial::on_die(&name, build, false, move |c| one_build(build, c))",
            false,
        ),
        ("let (die, said) = gprs::aon_die(build, true, x)?;", false),
    ] {
        if ignores(src) != want {
            r.fail(format!("ignores({src:?}) is not {want}"));
        }
    }
    // the ignored tests by name: each `fn` after an `#[ignore`; a macro's `fn $name` unnamed (its target judged
    // whole); a libtest-mimic target's none (judged whole); a comment's attribute nothing
    for (src, want) in [
        (
            "#[test]\n#[ignore = \"a\"]\nfn x() {}\n#[test]\nfn y() {}\n#[ignore]\n#[test]\nfn z_2() {}",
            &["x", "z_2"][..],
        ),
        ("#[ignore]\nfn $s() {}", &[""][..]),
        (
            "#[ignore]\nfn x() {}\nTrial::test(n, f).with_ignored_flag(!on)",
            &[][..],
        ),
        ("// #[ignore]\nfn x() {}", &[][..]),
    ] {
        if ignored_tests(src) != want {
            r.fail(format!("ignored_tests({src:?}) is not {want:?}"));
        }
    }
    r
}
