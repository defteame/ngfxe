// SPDX-License-Identifier: MPL-2.0

//! `gen crates`: the repository's map, what each folder and crate is for — the generated blocks of [`DOC`]: the layer
//! table, the kinds, the family index, the top-level tree and a block for each folder the map's data file describes,
//! every crate by group (its layer, size, purpose, main modules and what it depends on). The prose around the blocks is
//! hand-written; xtask's commands are its own help's (`cargo xtask help`).
//!
//! **What a crate depends on, of every kind**: the normal dependencies first, then the ones its tests alone take
//! (`(dev)`) and its build script's (`(build)`). Who uses a crate is not written (cargo metadata answers it). **A
//! crate's lines** are the Rust under its `src/`; where that is under a tenth of its Rust (the tests' package), the
//! Rust under `tests/`, `benches/` and `examples/` is a second figure.
//!
//! **What `--check` holds**: every block equal to what the manifests ([`crate::util::workspace`]), `repo-policy.toml`,
//! the working tree and the map's words ([`layout`]: `docs/architecture/repo-layout.toml`) give, so any crate, group,
//! layer, dependency, or described folder or file added, removed or renamed fails it until the document follows. Each
//! group, folder and file is described in that data file: one in the tree without a text, a text of one that is gone,
//! a described folder without its block and a block nothing writes are findings.
//!
//! **A crate's purpose is its Cargo `description`**, and the description is the first sentence of the crate's own
//! header ([`describe`]): a crate whose manifest and `src/lib.rs` say two things fails the generation, with or without
//! `--check`. **Every crate has a README** beside its manifest, or the generation fails the same way. `gen crates
//! --self-test` proves both rules on planted crates.
//!
//! **Sizes move with every edit**, so they are held loosely: a crate's lines (each of its two figures) and its main
//! modules stay as last generated while the crate is within a quarter of that size (or 500 lines) and every module named
//! still exists; past it the check asks for a regeneration. `gen crates --fresh` rewrites every size.
//!
//! **Parts**: here the run, the map's vocabulary and the helpers the tests reach; beside [`describe`]
//! and `layout`, the blocks' makers in parts: `scan` (the crates as the map shows them), `rules` (the
//! kinds and the layers), `families` (the family index), `tables` (the crates', the folders' and the dependencies'
//! tables), `controls` (the columns' self-test).

mod controls;
mod describe;
mod families;
mod layout;
mod rules;
mod scan;
mod tables;

use controls::columns_self_test;
use families::block_families;
use rules::{block_kinds, block_layers};
use scan::crates;
use tables::{block_crates, block_folder, dependencies};

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};

use super::emulation::FamilyRow;
use crate::util::generated::{Block, FileState, write_or_check};
use crate::util::policy::{self, Policy};
use crate::util::report::Print as _;
use crate::util::repos::Repos;
use crate::util::workspace::{DepKind, Workspace};
use crate::util::{self, report::Report, tree::Source};
use layout::{DATA, Folder, Layout};

/// The document the blocks live in.
pub(crate) const DOC: &str = "docs/architecture/repo-layout.md";

/// The command, as a block's begin marker names it.
const COMMAND: &str = "gen crates";

/// The blocks that are no folder's: the layers, the kinds, the families, the crates.
const OWN_BLOCKS: [&str; 4] = ["layers", "kinds", "families", "crates"];

/// The layers the family index reads the crates of, each by its name in `repo-policy.toml` (`check-scopes` holds
/// every one to a layer of the table: a layer renamed there would empty a column of the index, and `--check` would
/// agree with the empty column).
pub(crate) mod family_layers {
    /// The products crates: a family's products.
    pub(crate) const PRODUCTS: &str = "products";
    /// The catalogue, whose features name the families.
    pub(crate) const CATALOGUE: &str = "catalogue";
    /// The assembly, whose features bundle a family's node crates.
    pub(crate) const ASSEMBLY: &str = "assembly";
    /// The node crates.
    pub(crate) const NODES: &str = "nodes";
    /// The factory crates.
    pub(crate) const RUNTIME: &str = "runtime";
    /// What a node links of the models: the IP blocks, the PMICs and the parts (the `subsystems` layer joins them with
    /// its first crate).
    pub(crate) const MODELS: [&str; 2] = ["models-ip", "models-part"];
    /// The DSP crates a node links.
    pub(crate) const DSP: &str = "dsp";

    /// Every one of them.
    pub(crate) fn all() -> Vec<&'static str> {
        let mut v = vec![PRODUCTS, CATALOGUE, ASSEMBLY, NODES, RUNTIME, DSP];
        v.extend(MODELS);
        v
    }
}

/// One crate of the workspace, as the map shows it.
struct Krate {
    name: String,
    /// Its directory, relative to the root (`src/emulator/libs/dsp/ngfxe-dsp`, `tests`, `xtask`).
    dir: String,
    /// Its group: the folder that holds it (`src/<product>/apps`, `src/<product>/libs/<group>`, `tools/<kit>`), empty
    /// for the trials and xtask.
    group: String,
    layer: String,
    class: String,
    description: String,
    /// Its normal dependencies inside the workspace.
    deps: BTreeSet<String>,
    /// Those of them that are optional (behind a feature).
    optional: BTreeSet<String>,
    /// What its tests alone depend on, and its build script (a crate also among the normal ones is not repeated).
    dev: BTreeSet<String>,
    build: BTreeSet<String>,
    /// Lines of Rust under `src/`.
    lines: usize,
    /// Lines of Rust under `tests/`, `benches/` and `examples/`.
    beside: usize,
    /// Its largest top-level modules (with their lines), for a large crate.
    modules: Vec<(String, usize)>,
    /// Every top-level module's name (a recorded main-modules cell may name only these).
    all_modules: BTreeSet<String>,
    /// Its Cargo features (name → what each turns on).
    features: BTreeMap<String, Vec<String>>,
}

/// The names a text of the map may give a crate: the workspace's crates and their programs.
fn names(ws: &Workspace) -> BTreeSet<String> {
    let programs = ws.members.iter().flat_map(|m| {
        m.targets
            .iter()
            .filter(|t| t.kinds.iter().any(|k| k == "bin"))
            .map(|t| t.name.clone())
    });
    ws.members.iter().map(|m| m.name.clone()).chain(programs).collect()
}

/// The folders of a package whose Rust is beside its `src/`: its second figure.
const BESIDE: [&str; 3] = ["tests", "benches", "examples"];

/// The word that names the second figure in a lines cell (`68 + 59.5k tests`).
const BESIDE_WORD: &str = "tests";

/// Whether a crate's lines cell carries the second figure: its `src/` is under a tenth of its Rust.
fn two_figures(src: usize, beside: usize) -> bool {
    src * 9 < beside
}

/// A crate's lines cell: `4.2k`, or `68 + 59.5k tests` where the `src/` is under a tenth of the whole.
fn lines_cell(src: usize, beside: usize) -> String {
    if two_figures(src, beside) {
        format!("{} + {} {BESIDE_WORD}", size(src), size(beside))
    } else {
        size(src)
    }
}

/// [`lines_cell`]'s text back to its figures: the `src/`'s, and the second where the cell carries one (`None` for
/// anything else).
fn unlines(cell: &str) -> Option<(usize, Option<usize>)> {
    match cell.trim().split_once(" + ") {
        Some((src, rest)) => Some((unsize(src)?, Some(unsize(rest.strip_suffix(BESIDE_WORD)?)?))),
        None => Some((unsize(cell)?, None)),
    }
}

/// A size as the map shows it: `850`, `4.2k`, `18.3k`, `120k`.
fn size(n: usize) -> String {
    let k = n as f64 / 1000.0;
    match n {
        0..1000 => n.to_string(),
        1000..100_000 => format!("{k:.1}k"),
        _ => format!("{k:.0}k"),
    }
}

/// [`size`]'s text back to a number (`None` for anything else).
fn unsize(s: &str) -> Option<usize> {
    let s = s.trim();
    match s.strip_suffix('k') {
        Some(k) => k
            .parse::<f64>()
            .ok()
            .filter(|v| *v >= 0.0)
            .map(|v| (v * 1000.0).round() as usize),
        None => s.parse().ok(),
    }
}

/// Whether a size recorded as `was` still describes `now`: within a quarter of it, or 500 lines.
fn still(was: usize, now: usize) -> bool {
    was.abs_diff(now) <= (now / 4).max(500)
}

/// Whether a recorded lines cell's figures still describe a crate: the same figures shown, each within its tolerance.
fn lines_still(was: (usize, Option<usize>), k: &Krate) -> bool {
    still(was.0, k.lines)
        && match was.1 {
            Some(beside) => two_figures(k.lines, k.beside) && still(beside, k.beside),
            None => !two_figures(k.lines, k.beside),
        }
}

/// Whether a recorded main-modules cell names only modules the crate still has (its `` `name` `` spans).
fn names_only(cell: &str, modules: &BTreeSet<String>) -> bool {
    cell.split('`').skip(1).step_by(2).all(|m| modules.contains(m))
}

/// The short name a table uses (`ngfxe-` dropped).
fn short(name: &str) -> &str {
    name.strip_prefix("ngfxe-").unwrap_or(name)
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|")
}

/// Where ngfxe writes of a family it builds: `docs/architecture/families/<slug>.md`.
const FAMILY_PAGES: &str = "docs/architecture/families";

/// A family's documentation: ngfxe's page of it ([`FAMILY_PAGES`]) where one is written, then the product catalog's
/// (`src/product-catalog/data/<generation>/family-<slug>.md`) in each generation folder that has one; until the catalog
/// has one, the page of the generation it files the family's product types under (`generation`: `None` for a family
/// with none there). Each as a link's (text, target), both paths from the repository's root.
fn family_docs(slug: &str, paths: &[String], generation: Option<&str>) -> Vec<(String, String)> {
    let ours = format!("{FAMILY_PAGES}/{slug}.md");
    let mut out: Vec<(String, String)> = paths
        .iter()
        .filter(|p| **p == ours)
        .map(|p| (p.clone(), p.clone()))
        .collect();
    out.extend(catalog_docs(slug, paths, generation));
    out
}

/// The product catalog's documentation of a family ([`family_docs`]).
fn catalog_docs(slug: &str, paths: &[String], generation: Option<&str>) -> Vec<(String, String)> {
    let root = super::emulation::FACTS;
    let page = format!("family-{slug}.md");
    let pages: Vec<(String, String)> = paths
        .iter()
        .filter(|p| {
            p.strip_prefix(root)
                .and_then(|rest| rest.strip_prefix('/'))
                .and_then(|rest| rest.split_once('/'))
                .is_some_and(|(_, file)| file == page)
        })
        .map(|p| (p.clone(), p.clone()))
        .collect();
    if !pages.is_empty() {
        return pages;
    }
    generation
        .into_iter()
        .map(|g| (format!("{root}/{g}/"), format!("{root}/{g}/README.md")))
        .filter(|(_, target)| paths.contains(target))
        .collect()
}

/// The immediate children of `dir` in the tree (`""`: the top level): files by name, folders with a `/`.
fn children(paths: &[String], dir: &str) -> BTreeSet<String> {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    paths
        .iter()
        .filter_map(|p| p.strip_prefix(&prefix))
        .map(|rest| match rest.split_once('/') {
            Some((first, _)) => format!("{first}/"),
            None => rest.to_owned(),
        })
        .collect()
}

/// What the document recorded of a crate's size: its lines cell, its modules cell, the lines cell's figures.
type Recorded = (String, String, (usize, Option<usize>));

/// The sizes the document recorded, by crate.
fn recorded(doc_block: &str) -> BTreeMap<String, Recorded> {
    let mut out = BTreeMap::new();
    for line in doc_block.lines().filter(|l| l.starts_with("| [`")) {
        let cells: Vec<&str> = split_cells(line);
        // | crate | layer | lines | purpose | depends on | main modules |
        if cells.len() < 6 {
            continue;
        }
        let name = cells[0]
            .trim()
            .trim_start_matches("[`")
            .split('`')
            .next()
            .unwrap_or_default()
            .to_owned();
        if let Some(n) = unlines(cells[2]) {
            out.insert(name, (cells[2].trim().to_owned(), cells[5].trim().to_owned(), n));
        }
    }
    out
}

/// A table row's cells (between the outer pipes; `\|` is not a separator).
fn split_cells(line: &str) -> Vec<&str> {
    let inner = line.trim().trim_start_matches('|').trim_end_matches('|');
    let mut cells = Vec::new();
    let (mut start, mut prev) = (0, '\0');
    for (i, c) in inner.char_indices() {
        if c == '|' && prev != '\\' {
            cells.push(&inner[start..i]);
            start = i + 1;
        }
        prev = c;
    }
    cells.push(&inner[start..]);
    cells
}

/// The block `name` of [`DOC`].
fn block(name: &str) -> Block {
    Block::markdown(name, COMMAND)
}

/// The names of the blocks the document says this command writes: its begin markers.
fn blocks_marked(doc: &str) -> Vec<&str> {
    let note = format!(": `cargo xtask {COMMAND}` -->");
    doc.lines()
        .filter_map(|line| line.strip_prefix("<!-- @generated begin ")?.strip_suffix(note.as_str()))
        .collect()
}

/// Where the block `name`'s text is in the document.
fn find_block(doc: &str, name: &str) -> Result<std::ops::Range<usize>> {
    block(name).find(doc).map_err(|e| anyhow::anyhow!("{DOC}: {e}"))
}

/// A web module as the family index names it: its package, its files' name and the features it is built with (the
/// web build's table, `crate::ship::web::modules::MODULES`, which the caller hands over: `ship::web::for_the_layout`).
pub(crate) struct WebModule {
    pub(crate) package: &'static str,
    pub(crate) out_name: &'static str,
    pub(crate) features: &'static [&'static str],
}

/// Generates (or with `check`, verifies) the blocks of [`DOC`]; `fresh` rewrites every size; `web`, the web build's
/// modules, for the family index.
pub(crate) fn run(root: &Path, check: bool, fresh: bool, web: &[WebModule]) -> Result<Report> {
    let mut r = Report::new(if check { "gen crates --check" } else { "gen crates" });
    let pol = policy::load(root)?;
    let paths = util::tree::paths(root, Source::Worktree)?;
    let ws = util::workspace::load(root)?;
    let layout = Layout::read(root)?;
    layout.check(&names(&ws), &mut r);
    describe::check(root, &ws, &paths, &mut r)?;
    let ks = crates(root, &ws, &pol, &paths);
    let path = root.join(DOC);
    let doc = std::fs::read_to_string(&path).with_context(|| format!("cannot read {DOC}"))?;
    let was = recorded(&doc[find_block(&doc, "crates")?]);
    let repos = Repos::of(root);
    let families = super::emulation::family_rows(root)?;
    let mut blocks: Vec<(String, String)> = vec![
        (String::from("layers"), block_layers(&pol, &ks)),
        (String::from("kinds"), block_kinds(&pol, &ks)),
        (
            String::from("families"),
            block_families(&ks, &paths, &families, &repos, web),
        ),
    ];
    // a described folder is a block of the map: a folder more is a table of the data and two markers
    for folder in layout.folders() {
        let body = block_folder(&paths, &folder, &repos, &mut r);
        if OWN_BLOCKS.contains(&folder.block.as_str()) {
            r.fail(format!(
                "{DATA}: {} would be the map's block `{}`, which is not a folder's",
                folder.table(),
                folder.block
            ));
        } else if let Err(e) = block(&folder.block).find(&doc) {
            r.fail(format!(
                "{DOC}: {e}: {} of {DATA} has no block in the map (write its two markers where its table goes)",
                folder.table()
            ));
        } else {
            blocks.push((folder.block, body));
        }
    }
    blocks.push((
        String::from("crates"),
        block_crates(&ks, &layout.groups, &was, fresh, &mut r),
    ));
    for name in blocks_marked(&doc) {
        if !blocks.iter().any(|(b, _)| b == name) {
            r.fail(format!(
                "{DOC}: nothing writes its block `{name}` (a folder's block has its table in {DATA})"
            ));
        }
    }
    let mut fresh_doc = doc.clone();
    for (name, body) in &blocks {
        let at = find_block(&fresh_doc, name)?;
        fresh_doc.replace_range(at, body);
    }
    if !r.failures.is_empty() {
        return Ok(r);
    }
    let past: Vec<&str> = ks
        .iter()
        .filter(|k| {
            was.get(&k.name)
                .is_some_and(|(_, m, n)| !lines_still(*n, k) || !names_only(m, &k.all_modules))
        })
        .map(|k| k.name.as_str())
        .collect();
    match write_or_check(&path, &fresh_doc, check)? {
        FileState::Current => r.note(format!("{DOC}: {} crates, up to date", ks.len())),
        FileState::Stale | FileState::Missing => {
            let first = doc
                .lines()
                .zip(fresh_doc.lines())
                .position(|(a, b)| a != b)
                .map_or(doc.lines().count().min(fresh_doc.lines().count()), |i| i)
                + 1;
            r.fail(format!(
                "{DOC} is stale (first difference at line {first}{}): run `cargo xtask gen crates`",
                if past.is_empty() {
                    String::new()
                } else {
                    format!("; sizes past their tolerance or modules gone: {}", past.join(", "))
                }
            ));
        }
        FileState::Written => r.note(format!("{DOC}: {} crates, written", ks.len())),
    }
    Ok(r)
}

/// `cargo xtask gen crates [--check] [--fresh]`, or `--self-test` alone: the report printed, whether it is clean.
pub(crate) fn command(root: &Path, rest: &[String], web: &[WebModule]) -> Result<bool> {
    if rest.iter().skip(1).map(String::as_str).eq(["--self-test"]) {
        return Ok(self_test().print());
    }
    let (check, fresh) = args(rest)?;
    Ok(run(root, check, fresh, web)?.print())
}

/// `gen crates`' options after the word `crates`: `--check`, `--fresh`.
fn args(rest: &[String]) -> Result<(bool, bool)> {
    let mut check = false;
    let mut fresh = false;
    for a in rest.iter().skip(1) {
        match a.as_str() {
            "--check" => check = true,
            "--fresh" => fresh = true,
            other => bail!("gen crates: unknown option `{other}` (--check, --fresh; or --self-test alone)"),
        }
    }
    Ok((check, fresh))
}

/// `gen crates --self-test`: a crate's description held to its header, and its README to its folder, on planted crates
/// ([`describe`]), then the columns' controls.
pub(crate) fn self_test() -> Report {
    let mut r = describe::self_test();
    columns_self_test(&mut r);
    r
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        blocks_marked, catalog_docs, children, family_docs, names_only, self_test, size, split_cells, still, unsize,
    };

    /// `gen crates --self-test`'s two halves: the descriptions' and the columns'.
    #[test]
    fn the_self_test_passes() {
        let r = self_test();
        assert!(r.failures.is_empty(), "{:#?}", r.failures);
    }

    #[test]
    fn sizes_round_trip_and_hold_loosely() {
        for n in [0, 7, 999, 1000, 1049, 4_217, 18_311, 99_949, 120_400] {
            let s = size(n);
            let back = unsize(&s).expect("a size");
            assert!(back.abs_diff(n) <= 500, "{n} -> {s} -> {back}");
        }
        assert_eq!(size(18_311), "18.3k");
        assert_eq!(size(850), "850");
        assert!(still(18_300, 18_311) && still(18_300, 22_000) && !still(18_300, 26_000));
        assert!(still(100, 590) && !still(100, 700));
    }

    #[test]
    fn cells_and_children() {
        assert_eq!(split_cells("| a | b \\| c | d |"), [" a ", " b \\| c ", " d "]);
        let modules: BTreeSet<String> = ["synth", "toy"].map(str::to_owned).into();
        assert!(names_only("`synth` 5.1k, `toy` 1.0k", &modules) && names_only("—", &modules));
        assert!(!names_only("`synth` 5.1k, `gone` 1.0k", &modules));
        let paths = ["a/b.rs", "a/c/d.rs", "e.md", "f/g"].map(str::to_owned);
        assert_eq!(
            children(&paths, "").into_iter().collect::<Vec<_>>(),
            ["a/", "e.md", "f/"]
        );
        assert_eq!(children(&paths, "a").into_iter().collect::<Vec<_>>(), ["b.rs", "c/"]);
    }

    /// The blocks the map says `gen crates` writes are its begin markers, whole lines: another command's block and a
    /// marker inside a line are not among them (each is held to what the command does write).
    #[test]
    fn the_map_s_blocks_are_the_markers_of_this_command() {
        let doc = concat!(
            "# t\n",
            "<!-- @generated begin top: `cargo xtask gen crates` -->\n| a |\n<!-- @generated end top -->\n",
            "<!-- @generated begin web-packages: `cargo xtask gen crates` -->\n<!-- @generated end web-packages -->\n",
            "<!-- @generated begin counts: `cargo xtask catalog gen` -->\n<!-- @generated end counts -->\n",
            "see `<!-- @generated begin quoted: `cargo xtask gen crates` -->` in the text\n",
        );
        assert_eq!(blocks_marked(doc), ["top", "web-packages"]);
    }

    /// A family's documentation is its family page in the catalog; until one is written, the page of its generation
    /// — never a product's folder, and nothing for a family the catalog holds no product type of.
    #[test]
    fn a_family_is_documented_by_its_page_or_its_generation() {
        let paths = [
            "src/product-catalog/data/README.md",
            "src/product-catalog/data/dct4/README.md",
            "src/product-catalog/data/dct4/family-tiku.md",
            "src/product-catalog/data/dct4/a-x1/facts.yaml",
            "src/product-catalog/data/dct4/a-x1/family-upp.md",
            "docs/architecture/families/tiku.md",
        ]
        .map(str::to_owned);
        let link = |text: &str, target: &str| (text.to_owned(), target.to_owned());
        assert_eq!(
            family_docs("upp", &paths, Some("dct4")),
            [link(
                "src/product-catalog/data/dct4/",
                "src/product-catalog/data/dct4/README.md"
            )],
            "no family page yet (one inside a product's folder is not one): its generation's page"
        );
        assert_eq!(
            family_docs("tiku", &paths, Some("dct4")),
            [
                link(
                    "docs/architecture/families/tiku.md",
                    "docs/architecture/families/tiku.md"
                ),
                link(
                    "src/product-catalog/data/dct4/family-tiku.md",
                    "src/product-catalog/data/dct4/family-tiku.md"
                )
            ],
            "ngfxe's page, then the catalog's"
        );
        assert_eq!(
            catalog_docs("tiku", &paths, None),
            [link(
                "src/product-catalog/data/dct4/family-tiku.md",
                "src/product-catalog/data/dct4/family-tiku.md"
            )],
            "its page, whatever the catalog holds of it"
        );
        assert_eq!(
            family_docs("rap", &paths, Some("bb5")),
            [],
            "its generation has no page in the tree"
        );
        assert_eq!(
            family_docs("wd2", &paths, None),
            [],
            "no product type of the family in the catalog"
        );
    }
}
