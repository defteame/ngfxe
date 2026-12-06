// SPDX-License-Identifier: MPL-2.0

//! `check-layers`: the layering rules (`docs/architecture/overview.md#the-layering-rules`) over the workspace's members
//! ([`crate::util::workspace`]).
//!
//! The layer rule: a crate depends only on the layers its layer may reach, and inside one layer only along listed peer
//! edges. The descriptor rule is the layer table itself. **The products rule**: a layer's `only_from` names the only
//! layers (the `dev` layer included) whose crates may depend on its crates; `products` is reached from the catalogue
//! alone. **Apps are leaves**: `only_from = []`, so no crate depends on a program's crate and an edit of one rebuilds
//! only itself. **The tools-track rule as an allow-list**: a tools-track crate depends only on tools-track crates, the
//! crates of `[layers.tracks] tools_may`'s layers and the test support `tools_dev` names, **transitively** (its own
//! dependencies of every kind, then theirs, normal and build; optional ones counted as on).
//!
//! **What a crate must never reach** is listed in `[layers.forbidden]`, for what the layer table cannot say: the Lead3
//! reference (`ngfxe-c55x-ref`, a `dev` crate) never reaches the product's decoder, core or translator, and the app's
//! shell (`ngfxe-app-shell`) no assembly, generic machine or node crate. It is judged over the same closure as the
//! tools-track rule, a finding naming the shortest path. A row names a workspace crate, each `never` entry matches one,
//! and it says why; `except` excuses a reach through a dependency until its change, and one the crate does not reach,
//! or with nothing forbidden behind it, fails.
//!
//! **A crate's direct users by name** are listed in `[layers.users]`, narrower than the layers that may reach it: the
//! facade (`ngfxe-fw-facade`) and the host services (`ngfxe-host`). Only a listed crate may name it as a dependency of
//! any kind, each with why; a listed crate with no dependency behind it is stale and fails.
//!
//! **What the rules refuse** is listed in `[layers.exceptions]`, each edge until the change that removes it: an entry
//! with no dependency behind it is stale, and one no rule needs is spare; both fail. Every edge of `[layers.peers]`
//! must have a dependency behind it and join two crates of one layer.
//!
//! **A grant no dependency uses is stale too**: every entry of a layer's `may` and every layer of `tools_may` has a
//! dependency behind it, or is the leaf layer's (`base`), or is listed in `[layers.grants] ahead` with the change about
//! to use it; a listed grant that is used, or names none, fails. `--list-grants` prints every grant with its
//! dependencies.
//!
//! **A dependency no manifest names**: a source that compiles in a file from outside its package (`#[path = …]`,
//! `include_str!`, `include_bytes!`, `include!`). Every tracked Rust source of every package (the workspace's and
//! `tools/fuzz/ngfxe-fuzz-targets/`'s) is read, and each such file must be a row of `[layers.includes]` naming the
//! sources that take it and why, a data file only: **a module by `#[path]` from another package is refused** (its home
//! is a package both sides depend on); a row nothing needs fails. **Does not see**: a path built at compile time from
//! anything but `CARGO_MANIFEST_DIR`, a file a build script reads, a `mod` inside an inline module with its own
//! `#[path]`.
//!
//! **Kinds**: a crate's kind prefix fixes its group (the folder that holds it: `src/<product>/libs/<group>/`,
//! `src/<product>/apps/` or `tools/<kit>/`) and its default layer (`[layers.kinds]`); a crate apart from its kind's
//! default is listed with why, and its row must differ from the default. Every member has a layer and class, and each
//! class keeps its promise (`ns` crates say `#![no_std]`, `pm` crates are proc-macros, `app` crates have a binary). A
//! package's dev-dependency on itself is no edge.
//!
//! **Parts**: here the check, its policy's vocabulary and the self-test; `kinds` (the crates' rows), `edges` (the layer
//! and products rules, peers, exceptions), `reach` (the tracks and the forbidden reaches), `users`, `stale` (the
//! grants), `includes`, `controls` (the self-test's fixtures).

mod controls;
mod edges;
mod includes;
mod kinds;
mod reach;
mod stale;
mod users;

use controls::{includes_self_test, run_fixture};
use edges::{check_edges, check_exceptions, check_peers, depends_on};
use includes::{check_includes, leaving, package_dirs, package_of};
use kinds::{check_classes, check_kinds, check_membership};
use reach::{Step, Via, check_forbidden, check_tracks, walk};
use stale::{check_grants, grants};
use users::check_users;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Deserialize;

use crate::util::args::has;
use crate::util::policy::{self, Layers};
use crate::util::workspace::{self, DepKind, Workspace};
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;
use crate::util::report::Print as _;

/// `check-layers`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-layers", check, self_test);

/// One workspace member as the checks see it.
pub(crate) struct Member {
    manifest: PathBuf,
    /// Its group (the folder that holds it, as `group_of` names it), empty outside those folders.
    group: String,
    /// Its dependencies on crates of the workspace, of every kind.
    deps: Vec<(String, DepKind)>,
    target_kinds: Vec<String>,
}

/// `cargo xtask check-layers [--list-grants] | --self-test`: the report printed, whether it is clean. `--list-grants`:
/// every grant of the layer table first, with the dependencies behind it — the report a stale grant is read from.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if has(rest, "--self-test") {
        return Ok(self_test().print());
    }
    if has(rest, "--list-grants") {
        let pol = policy::load(root)?;
        let members = members(&*workspace::load(root)?);
        for g in grants(&pol.layers, &pol.crates, &members) {
            let ahead = pol.layers.grants.ahead.iter().find(|a| a.grant == g.name);
            let what = match (g.uses, ahead) {
                (0, Some(a)) => format!("no dependency (ahead, until {}: {})", a.until, a.why),
                (0, None) if g.name.ends_with(&format!(" -> {LEAF_LAYER}")) => {
                    String::from("no dependency (the leaf layer: never stale)")
                }
                (0, None) => String::from("no dependency (STALE)"),
                (n, _) => format!("{n} ({})", g.detail),
            };
            println!("check-layers: grant: {}: {what}", g.name);
        }
    }
    Ok(check(root)?.print())
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let ws = workspace::load(root)?;
    let members = members(&ws);
    let mut r = judge(&pol.layers, &pol.crates, &members);
    check_classes(&pol.crates, &members, &mut r);
    // the inclusions that leave their package: every tracked Rust source of every package
    let paths = util::tree::paths(root, Source::Worktree)?;
    let dirs = package_dirs(&paths);
    let sources: Vec<(&str, String)> = paths
        .iter()
        .filter(|p| p.ends_with(".rs") && package_of(&dirs, p).is_some())
        .filter_map(|p| Some((p.as_str(), std::fs::read_to_string(root.join(p)).ok()?)))
        .collect();
    let leaving = leaving(&dirs, sources.iter().map(|(p, t)| (*p, t.as_str())));
    check_includes(&pol.layers.includes, &dirs, &leaving, &mut r);
    r.note(format!(
        "{} sources of {} packages read: {} inclusions leave their package, of {} listed files",
        sources.len(),
        dirs.len(),
        leaving.len(),
        pol.layers.includes.files.len()
    ));
    Ok(r)
}

/// Every rule but the classes' and the inclusions' (which read the sources) over a policy's layers and crates and the
/// members.
fn judge(layers: &Layers, crates: &BTreeMap<String, Vec<String>>, members: &BTreeMap<String, Member>) -> Report {
    let mut r = Report::new("check-layers");
    let mut used = BTreeSet::new();
    check_membership(layers, crates, members, &mut r);
    check_edges(layers, crates, members, &mut used, &mut r);
    check_peers(crates, layers, members, &mut r);
    check_tracks(layers, crates, members, &mut used, &mut r);
    check_exceptions(layers, members, &used, &mut r);
    check_kinds(layers, crates, members, &mut r);
    check_forbidden(layers, members, &mut r);
    check_users(layers, members, &mut r);
    let grants = grants(layers, crates, members);
    check_grants(layers, &grants, &mut r);
    let unused = grants.iter().filter(|g| g.uses == 0).count();
    r.note(format!(
        "{} packages, {} layers, {} peer edges, {} listed exceptions, {} kinds, {} forbidden reach{}, {} crates with \
         {} direct users by name; {} grants, {} with no dependency behind them ({} ahead of their change, the others \
         the leaf layer's)",
        members.len(),
        layers.defs.len(),
        layers.peers.edges.len(),
        layers.exceptions.edges.len(),
        layers.kinds.rules.len(),
        layers.forbidden.rules.len(),
        if layers.forbidden.rules.len() == 1 { "" } else { "es" },
        layers.users.rules.len(),
        layers.users.rules.iter().map(|u| u.only_from.len()).sum::<usize>(),
        grants.len(),
        unused,
        layers.grants.ahead.len()
    ));
    r
}

/// The members as the checks see them: each with its path dependencies (the workspace's crates) and its targets'
/// kinds.
fn members(ws: &Workspace) -> BTreeMap<String, Member> {
    ws.members
        .iter()
        .map(|m| {
            let seen = Member {
                manifest: m.manifest.clone(),
                group: m.group.clone(),
                deps: m
                    .deps
                    .iter()
                    .filter(|d| d.path)
                    .map(|d| (d.name.clone(), d.kind))
                    .collect(),
                target_kinds: m.targets.iter().flat_map(|t| t.kinds.iter().cloned()).collect(),
            };
            (m.name.clone(), seen)
        })
        .collect()
}

fn layer_of<'a>(crates: &'a BTreeMap<String, Vec<String>>, name: &str) -> Option<&'a str> {
    crates.get(name).and_then(|v| v.first()).map(String::as_str)
}

/// Whether `[layers.exceptions]` lists the edge `a -> b`.
fn excepted(layers: &Layers, edge: &str) -> bool {
    layers.exceptions.edges.iter().any(|e| e.edge == edge)
}

/// The layer every layer may be granted without a dependency behind it: the leaves shared by both tracks (bytes,
/// digests). A grant of it is never stale.
pub(crate) const LEAF_LAYER: &str = "base";

/// A grant of the layer table (a layer's `may` entry, or a layer of the tools-track rule's `tools_may`) and what uses
/// it.
#[derive(Debug)]
pub(crate) struct Grant {
    /// `layer -> layer`; `tools -> layer` for the tools-track rule's allow-list.
    pub(crate) name: String,
    /// The dependencies it allows (for the tools-track rule: the crates of the layer the tools track reaches).
    pub(crate) uses: usize,
    /// How they divide, in words, with one of them.
    pub(crate) detail: String,
}

/// Where a `Cargo.toml` is no package of the tree: the documents keep frozen copies of scratch projects (salvaged
/// evidence), which nothing builds.
pub(crate) const NOT_PACKAGES: &str = "docs/";

/// An inclusion that leaves its source's package.
#[derive(Debug)]
pub(crate) struct Leaving {
    source: String,
    line: usize,
    target: String,
    /// A module by `#[path]` (code), not a file by one of the `include` macros.
    module: bool,
}

/// The self-test's policy: a small layer table with each rule in play, clean against [`FIXTURE_MEMBERS`].
const FIXTURE_POLICY: &str = r#"
[layers]
base = { may = [] }
fw-foundation = { may = ["base"] }
isa = { may = ["base"] }
cores = { may = ["base", "isa"] }
emu-framework = { may = ["base"] }
models-ip = { may = ["base", "emu-framework"] }
descriptors = { may = ["base"] }
products = { may = ["descriptors"], only_from = ["catalogue"] }
catalogue = { may = ["descriptors", "products"] }
nodes = { may = ["base", "emu-framework", "models-ip", "descriptors", "catalogue"] }
apps = { may = ["base", "fw-foundation", "catalogue"], only_from = [] }
dev = { may = ["*"] }

[layers.peers]
edges = ["ngfxe-parts -> ngfxe-desc"]

[layers.tracks]
tools = "ngfxe-fw*"
tools_may = ["base"]
tools_dev = ["ngfxe-testkit"]

[layers.kinds]
rules = [
  { kind = "IP blocks", crates = "ngfxe-ip-*", group = "hw", layer = "models-ip" },
  { kind = "node", crates = "ngfxe-node-*", group = "nodes", layer = "nodes" },
  { kind = "products", crates = "ngfxe-products-*", group = "catalogue", layer = "products" },
  { kind = "tools area", crates = "ngfxe-fw-*", group = "fw", layer = "fw-*" },
]
exceptions = [{ crate = "ngfxe-fw-cli", group = "apps", layer = "apps", why = "a binary" }]

[layers.exceptions]
edges = [{ edge = "ngfxe-app -> ngfxe-node-x", until = "ZZ.16", why = "the app reads the node" }]

[layers.forbidden]
rules = [{ crate = "ngfxe-ref", never = ["ngfxe-isa-x", "ngfxe-cpu-*"], why = "the reference is independent" }]

[layers.users]
rules = [{ crate = "ngfxe-fw-core", why = "named users", only_from = [
  { crate = "ngfxe-fw-cli", why = "the program" },
  { crate = "ngfxe-testkit", why = "the test support" },
] }]

[layers.grants]
ahead = []

[layers.includes]
files = []

[crates]
ngfxe-bytes = ["base", "ns"]
ngfxe-fw-core = ["fw-foundation", "ns"]
ngfxe-fw-cli = ["apps", "app"]
ngfxe-testkit = ["dev", "dev"]
ngfxe-emu-core = ["emu-framework", "ns"]
ngfxe-ip-x = ["models-ip", "ns"]
ngfxe-desc = ["descriptors", "ns"]
ngfxe-parts = ["descriptors", "ns"]
ngfxe-products-x = ["products", "ns"]
ngfxe-catalogue = ["catalogue", "ns"]
ngfxe-node-x = ["nodes", "ns"]
ngfxe-app = ["apps", "app"]
ngfxe-tests = ["dev", "dev"]
ngfxe-isa-x = ["isa", "ns"]
ngfxe-cpu-x = ["cores", "ns"]
ngfxe-ref = ["dev", "dev"]
"#;

/// The self-test's members: (name, group, dependencies as `name` or `name:dev`).
const FIXTURE_MEMBERS: &[(&str, &str, &[&str])] = &[
    ("ngfxe-bytes", "base", &[]),
    ("ngfxe-fw-core", "fw", &["ngfxe-bytes", "ngfxe-testkit:dev"]),
    ("ngfxe-fw-cli", "apps", &["ngfxe-fw-core"]),
    ("ngfxe-testkit", "dev", &["ngfxe-fw-core"]),
    ("ngfxe-emu-core", "emu", &[]),
    ("ngfxe-ip-x", "hw", &["ngfxe-emu-core"]),
    ("ngfxe-desc", "catalogue", &[]),
    ("ngfxe-parts", "catalogue", &["ngfxe-desc"]),
    ("ngfxe-products-x", "catalogue", &["ngfxe-desc", "ngfxe-parts"]),
    ("ngfxe-catalogue", "catalogue", &["ngfxe-products-x", "ngfxe-desc"]),
    (
        "ngfxe-node-x",
        "nodes",
        &["ngfxe-ip-x", "ngfxe-catalogue", "ngfxe-emu-core", "ngfxe-desc"],
    ),
    ("ngfxe-app", "apps", &["ngfxe-catalogue", "ngfxe-node-x"]),
    ("ngfxe-tests", "", &["ngfxe-catalogue:dev"]),
    ("ngfxe-isa-x", "isa", &["ngfxe-bytes"]),
    ("ngfxe-cpu-x", "isa", &["ngfxe-isa-x"]),
    ("ngfxe-ref", "dev", &["ngfxe-bytes", "ngfxe-testkit:dev"]),
];

#[derive(Deserialize)]
struct Fixture {
    layers: Layers,
    crates: BTreeMap<String, Vec<String>>,
}

/// One control: what it plants, the policy, the dependencies added (`a -> b[:dev|:build]`) and dropped, the crates
/// regrouped (crate, group), and the findings it should give.
type Case<'a> = (
    &'a str,
    String,
    Vec<&'a str>,
    Vec<&'a str>,
    Vec<(&'a str, &'a str)>,
    Vec<&'a str>,
);

/// Negative controls: the fixture is clean, and each mutation (a refused edge of each rule, listed or not; an exception
/// stale or spare; a crate apart from its kind; a forbidden reach, direct or down a chain; a forbidden row over
/// nothing; the direct users' cases, [`users_cases`]; an unused grant, and the three that pass; a row ahead of a used
/// grant or of none) gives its finding and only that; then the inclusions' ([`includes_self_test`]).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-layers --self-test");
    let p = FIXTURE_POLICY;
    let spare_exception = p.replace(
        "edges = [{ edge = \"ngfxe-app",
        "edges = [{ edge = \"ngfxe-catalogue -> ngfxe-desc\", until = \"ZZ.0\", why = \"x\" }, { edge = \"ngfxe-app",
    );
    let leaf_excepted = p.replace(
        "edges = [{ edge = \"ngfxe-app",
        "edges = [{ edge = \"ngfxe-tests -> ngfxe-app\", until = \"ZZ.0\", why = \"x\" }, { edge = \"ngfxe-app",
    );
    let fw_cli_default_group = p.replace(
        "crate = \"ngfxe-fw-cli\", group = \"apps\"",
        "crate = \"ngfxe-fw-cli\", group = \"fw\"",
    );
    let ip_in_wrong_layer = p.replace("ngfxe-ip-x = [\"models-ip\"", "ngfxe-ip-x = [\"emu-framework\"");
    let stale_peer = p.replace(
        "edges = [\"ngfxe-parts -> ngfxe-desc\"]",
        "edges = [\"ngfxe-parts -> ngfxe-desc\", \"ngfxe-desc -> ngfxe-parts\"]",
    );
    let forbidden_over_nothing = p.replace("\"ngfxe-cpu-*\"]", "\"ngfxe-cpu-y\"]");
    // a row with an exception (the shell's kind: it reaches no machine, but for what cannot move yet)
    let excused = p.replace(
        "why = \"the reference is independent\" }]",
        "why = \"the reference is independent\", except = [{ through = \"ngfxe-tests\", until = \"ZZ.0\", why = \"x\" \
         }] }]",
    );
    let forbidden_for_nothing = p.replace("crate = \"ngfxe-ref\"", "crate = \"ngfxe-reff\"");
    let ahead = |grant: &str| format!("ahead = [{{ grant = \"{grant}\", until = \"ZZ.0\", why = \"x\" }}]");
    let grant_ahead = p.replace("ahead = []", &ahead("nodes -> descriptors"));
    let tools_may_more = p.replace("tools_may = [\"base\"]", "tools_may = [\"base\", \"emu-framework\"]");
    let mut cases: Vec<Case<'_>> = vec![
        ("clean", p.to_owned(), vec![], vec![], vec![], vec![]),
        (
            "a dev crate reaches a products crate",
            p.to_owned(),
            vec!["ngfxe-tests -> ngfxe-products-x:dev"],
            vec![],
            vec![],
            vec![
                "ngfxe-tests -> ngfxe-products-x (dev): a `products` crate is reached only from the layer `catalogue`",
            ],
        ),
        (
            "a node reaches a products crate",
            p.to_owned(),
            vec!["ngfxe-node-x -> ngfxe-products-x"],
            vec![],
            vec![],
            vec!["ngfxe-node-x -> ngfxe-products-x: a `products` crate is reached only from"],
        ),
        (
            "an IP block reaches a descriptor",
            p.to_owned(),
            vec!["ngfxe-ip-x -> ngfxe-desc"],
            vec![],
            vec![],
            vec!["ngfxe-ip-x -> ngfxe-desc: layer `models-ip` may not depend on layer `descriptors` (the layer rule)"],
        ),
        (
            "a trial links a program",
            p.to_owned(),
            vec!["ngfxe-tests -> ngfxe-app:dev"],
            vec![],
            vec![],
            vec!["ngfxe-tests -> ngfxe-app (dev): a `apps` crate is a leaf, reached from no crate"],
        ),
        (
            "a program is built on another",
            p.to_owned(),
            vec!["ngfxe-app -> ngfxe-fw-cli"],
            vec![],
            vec![],
            vec!["ngfxe-app -> ngfxe-fw-cli: a `apps` crate is a leaf, reached from no crate"],
        ),
        (
            "a trial links a program, and the edge is listed",
            leaf_excepted,
            vec!["ngfxe-tests -> ngfxe-app:dev"],
            vec![],
            vec![],
            vec![],
        ),
        (
            "an exception gone stale",
            p.to_owned(),
            vec![],
            vec!["ngfxe-app -> ngfxe-node-x"],
            vec![],
            vec!["[layers.exceptions] `ngfxe-app -> ngfxe-node-x`: `ngfxe-app` does not depend on `ngfxe-node-x`"],
        ),
        (
            "a spare exception",
            spare_exception,
            vec![],
            vec![],
            vec![],
            vec!["[layers.exceptions] `ngfxe-catalogue -> ngfxe-desc`: no rule refuses the edge"],
        ),
        (
            "a tools crate reaches an emulator crate",
            p.to_owned(),
            vec!["ngfxe-fw-core -> ngfxe-emu-core"],
            vec![],
            vec![],
            // the direct edge (the layer rule and the tools-track rule), and every tools crate whose closure holds it
            vec![
                "ngfxe-fw-core -> ngfxe-emu-core: layer `fw-foundation` may not depend on layer `emu-framework`",
                "ngfxe-fw-core -> ngfxe-emu-core: a tools-track crate reaches `ngfxe-emu-core`",
                "ngfxe-fw-cli -> ngfxe-fw-core -> ngfxe-emu-core: a tools-track crate reaches `ngfxe-emu-core`",
            ],
        ),
        (
            "a tools crate reaches an IP block through its test support",
            p.to_owned(),
            vec!["ngfxe-testkit -> ngfxe-ip-x"],
            vec![],
            vec![],
            // the test support's user only: a dependency's dev-dependencies are not built for its users
            vec!["ngfxe-fw-core -> ngfxe-testkit -> ngfxe-ip-x: a tools-track crate reaches `ngfxe-ip-x`"],
        ),
        (
            "a crate outside its kind's group",
            p.to_owned(),
            vec![],
            vec![],
            vec![("ngfxe-ip-x", "nodes")],
            vec!["ngfxe-ip-x (IP blocks: `ngfxe-ip-*`): lives in `nodes/`"],
        ),
        (
            "a crate outside its kind's layer",
            ip_in_wrong_layer,
            vec![],
            vec![],
            vec![],
            // and the layer it left has no crate: its grant, and the node layer's grant of it, have nothing behind them
            vec![
                "ngfxe-ip-x (IP blocks: `ngfxe-ip-*`): layer `emu-framework`, its kind's default is `models-ip`",
                "ngfxe-ip-x -> ngfxe-emu-core: same layer `emu-framework`",
                "[layers] `models-ip` may `emu-framework`: no crate of `models-ip` depends on one of `emu-framework`",
                "[layers] `nodes` may `models-ip`: no crate of `nodes` depends on one of `models-ip`",
            ],
        ),
        (
            "a kind exception that misstates its group",
            fw_cli_default_group,
            vec![],
            vec![],
            vec![],
            vec!["[layers.kinds] exception `ngfxe-fw-cli`: says group `fw`, the crate is in `apps/`"],
        ),
        (
            "a stale peer edge",
            stale_peer,
            vec![],
            vec![],
            vec![],
            vec!["[layers.peers] `ngfxe-desc -> ngfxe-parts`: `ngfxe-desc` does not depend on `ngfxe-parts`"],
        ),
        // the Lead3 reference's kind of rule: a planted edge from the reference to what it must never reach is refused,
        // directly and through any chain its own dependencies of every kind open
        (
            "the reference reaches the decoder",
            p.to_owned(),
            vec!["ngfxe-ref -> ngfxe-isa-x"],
            vec![],
            vec![],
            vec!["ngfxe-ref -> ngfxe-isa-x: `ngfxe-ref` reaches `ngfxe-isa-x`, which [layers.forbidden] refuses"],
        ),
        (
            "the reference reaches the core through a dev-dependency's chain",
            p.to_owned(),
            vec!["ngfxe-ref -> ngfxe-tests:dev", "ngfxe-tests -> ngfxe-cpu-x"],
            vec![],
            vec![],
            // the walk stops at the first forbidden crate: the core, not the decoder behind it
            vec![
                "ngfxe-ref -> ngfxe-tests -> ngfxe-cpu-x: `ngfxe-ref` reaches `ngfxe-cpu-x`, which [layers.forbidden] \
                 refuses",
            ],
        ),
        (
            "a dependency's dev-dependency is not built for the reference",
            p.to_owned(),
            vec!["ngfxe-ref -> ngfxe-tests", "ngfxe-tests -> ngfxe-isa-x:dev"],
            vec![],
            vec![],
            vec![],
        ),
        (
            "a reach through an excused crate is not refused",
            excused.clone(),
            vec!["ngfxe-ref -> ngfxe-tests", "ngfxe-tests -> ngfxe-cpu-x"],
            vec![],
            vec![],
            vec![],
        ),
        (
            "an excuse does not cover another way to the same crate",
            excused.clone(),
            vec![
                "ngfxe-ref -> ngfxe-tests",
                "ngfxe-tests -> ngfxe-cpu-x",
                "ngfxe-ref -> ngfxe-isa-x",
            ],
            vec![],
            vec![],
            vec!["ngfxe-ref -> ngfxe-isa-x: `ngfxe-ref` reaches `ngfxe-isa-x`, which [layers.forbidden] refuses"],
        ),
        (
            "an exception the crate does not reach is spare",
            excused.clone(),
            vec![],
            vec![],
            vec![],
            vec![
                "[layers.forbidden] `ngfxe-ref`, except through `ngfxe-tests`: `ngfxe-ref` does not reach `ngfxe-tests`",
            ],
        ),
        (
            "an exception with nothing forbidden behind it is spare",
            excused,
            vec!["ngfxe-ref -> ngfxe-tests"],
            vec![],
            vec![],
            vec![
                "[layers.forbidden] `ngfxe-ref`, except through `ngfxe-tests`: nothing the row refuses is behind \
                 `ngfxe-tests` any more",
            ],
        ),
        (
            "a forbidden reach that names no crate",
            forbidden_over_nothing,
            vec![],
            vec![],
            vec![],
            vec!["[layers.forbidden] `ngfxe-ref`: `ngfxe-cpu-y` names no workspace crate"],
        ),
        (
            "a forbidden reach for no crate",
            forbidden_for_nothing,
            vec![],
            vec![],
            vec![],
            vec!["[layers.forbidden] `ngfxe-reff`: not a workspace crate"],
        ),
        // a grant of the table is held to a dependency, as a peer edge is
        (
            "a grant no dependency uses",
            p.to_owned(),
            vec![],
            vec!["ngfxe-node-x -> ngfxe-desc"],
            vec![],
            vec![
                "[layers] `nodes` may `descriptors`: no crate of `nodes` depends on one of `descriptors` (a stale grant",
            ],
        ),
        (
            "a grant a dev-dependency alone uses is used",
            p.to_owned(),
            vec!["ngfxe-node-x -> ngfxe-desc:dev"],
            vec!["ngfxe-node-x -> ngfxe-desc"],
            vec![],
            vec![],
        ),
        (
            "a grant held ahead of its change",
            grant_ahead.clone(),
            vec![],
            vec!["ngfxe-node-x -> ngfxe-desc"],
            vec![],
            vec![],
        ),
        (
            "a grant held ahead that has become used",
            grant_ahead,
            vec![],
            vec![],
            vec![],
            vec![
                "[layers.grants] ahead `nodes -> descriptors`: the grant is used (1 normal; `ngfxe-node-x -> ngfxe-desc`",
            ],
        ),
        (
            "a row ahead of no grant",
            p.replace("ahead = []", &ahead("nodes -> wire")),
            vec![],
            vec![],
            vec![],
            vec!["[layers.grants] ahead `nodes -> wire`: not a grant of the layer table"],
        ),
        (
            "the leaf layer's grant is never stale",
            p.to_owned(),
            vec![],
            vec!["ngfxe-isa-x -> ngfxe-bytes"],
            vec![],
            vec![],
        ),
        (
            "a layer the tools track is granted and does not reach",
            tools_may_more.clone(),
            vec![],
            vec![],
            vec![],
            vec![
                "[layers.tracks] tools_may `emu-framework`: no tools-track crate reaches a crate of `emu-framework` (a \
                 stale grant",
            ],
        ),
        (
            "a layer the tools track reaches through its test support",
            tools_may_more,
            vec!["ngfxe-testkit -> ngfxe-emu-core"],
            vec![],
            vec![],
            vec![],
        ),
    ];
    cases.extend(users_cases(p));
    for (what, policy, extra, drop, regroup, want) in cases {
        let got = run_fixture(&policy, &extra, &drop, &regroup);
        let missed: Vec<&&str> = want.iter().filter(|w| !got.iter().any(|g| g.contains(**w))).collect();
        if !missed.is_empty() || got.len() != want.len() {
            r.fail(format!("{what}: expected {want:?}, got {got:?}"));
        }
    }
    includes_self_test(&mut r);
    r
}

/// The direct users' controls (its own frame: the self-test's stays under clippy's stack threshold): a dependency on a
/// crate whose users are named from a crate its row does not list — normal, dev and build, though the layer table
/// allows each — is refused, and a crate's dev-dependency on itself is not; a listed user gone stale, one that is not a
/// crate and one listed twice fail, and so does a row for no crate.
#[inline(never)]
fn users_cases(p: &str) -> Vec<Case<'static>> {
    let row = "{ crate = \"ngfxe-testkit\", why = \"the test support\" },";
    let one_more = |c: &str| p.replace(row, &format!("{row} {{ crate = \"{c}\", why = \"x\" }},"));
    let for_nothing = p.replace("crate = \"ngfxe-fw-core\", why", "crate = \"ngfxe-fw-cored\", why");
    vec![
        (
            "a program the users row does not list",
            p.to_owned(),
            vec!["ngfxe-app -> ngfxe-fw-core"],
            vec![],
            vec![],
            vec!["ngfxe-app -> ngfxe-fw-core: `ngfxe-fw-core`'s direct users are named, and `ngfxe-app` is not one"],
        ),
        (
            "a dev-dependency the users row does not list",
            p.to_owned(),
            vec!["ngfxe-ref -> ngfxe-fw-core:dev"],
            vec![],
            vec![],
            vec!["ngfxe-ref -> ngfxe-fw-core (dev): `ngfxe-fw-core`'s direct users are named, and `ngfxe-ref` is not"],
        ),
        (
            "a build dependency the users row does not list",
            p.to_owned(),
            vec!["ngfxe-tests -> ngfxe-fw-core:build", "ngfxe-tests -> ngfxe-fw-core:dev"],
            vec![],
            vec![],
            vec!["ngfxe-tests -> ngfxe-fw-core (build, dev): `ngfxe-fw-core`'s direct users are named"],
        ),
        (
            "a crate's dev-dependency on itself is no user",
            p.to_owned(),
            vec!["ngfxe-fw-core -> ngfxe-fw-core:dev"],
            vec![],
            vec![],
            vec![],
        ),
        (
            "a listed user with no dependency behind it",
            p.to_owned(),
            vec![],
            vec!["ngfxe-testkit -> ngfxe-fw-core"],
            vec![],
            vec![
                "[layers.users] `ngfxe-fw-core`, user `ngfxe-testkit`: `ngfxe-testkit` does not depend on \
                 `ngfxe-fw-core` in its manifest (a stale row",
            ],
        ),
        (
            "a listed user that is not a crate",
            one_more("ngfxe-gone"),
            vec![],
            vec![],
            vec![],
            vec!["[layers.users] `ngfxe-fw-core`, user `ngfxe-gone`: not a workspace crate"],
        ),
        (
            "a user listed twice",
            one_more("ngfxe-fw-cli"),
            vec![],
            vec![],
            vec![],
            vec!["[layers.users] `ngfxe-fw-core`, user `ngfxe-fw-cli`: listed twice"],
        ),
        (
            "a users row for no crate",
            for_nothing,
            vec![],
            vec![],
            vec![],
            vec!["[layers.users] `ngfxe-fw-cored`: not a workspace crate"],
        ),
    ]
}
