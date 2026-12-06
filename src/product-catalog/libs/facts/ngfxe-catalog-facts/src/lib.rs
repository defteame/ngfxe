// SPDX-License-Identifier: MPL-2.0

//! The product catalog's facts: read, checked against schema 7 and written canonically, with page blocks and picture
//! records. `cargo xtask catalog gen` writes; `cargo xtask catalog check` writes nothing and fails on any finding or
//! stale file.
//!
//! The facts are [`ROOT`]`/<generation>/<model>-<designator>/`: `facts.yaml` and `builds.yaml` describe a product type
//! (a folder holds no page); [`ROOT`]`/hardware.yaml` is the hardware inventory. [`run`]
//!
//! - reads the inventory, every `facts.yaml` and every `builds.yaml` in the YAML subset of `yaml` and holds them to
//!   schema 7 (every key known, typed and in place; every fact with an evidence tag; an unknown a `null` with `[U]`),
//!   then to the checks between files (the folder's name against the model and the designator, a designator in one
//!   folder only, a family and a node the inventory knows, every `hardware` entry an item of the inventory read from a
//!   cell that exists, the builds against the summary, the pictures against their records);
//! - writes the YAML back in its canonical form, the inventory with every item's `products` list;
//! - writes `index.yaml`, the generated blocks of `README.md`, `OVERVIEW.md`, `SCHEMA.md` and each generation's
//!   `README.md`, and the catalog browser's schema as TypeScript (`schema::export`) with the cases its ports of the
//!   schema check and the YAML reader are held to (`schema::cases`, `yaml::cases`).

#![forbid(unsafe_code)]

mod account;
mod dates;
mod generated;
mod hardware;
pub mod originals;
mod overview;
mod photos;
mod render;
pub mod report;
mod schema;
mod sources;
pub mod withdraw;
pub mod yaml;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};

use generated::{Block, FileState, write_or_check};
use hardware::Inventory;
pub use photos::{Picture, RecordedFile, recorded_files};
use render::Product;
pub(crate) use render::statements;
use report::Report;
use yaml::Value;

/// A path of the catalog's facts, from the repository's root.
macro_rules! data {
    ($rest:literal) => {
        concat!("src/product-catalog/data", $rest)
    };
}

/// The facts' root, from the repository's root.
pub const ROOT: &str = data!("");
/// The data's front page: what it is, how a folder is read, the counts, the coverage, the corrections.
pub(crate) const INDEX_DOC: &str = data!("/README.md");
/// The overview: every chip and part, their combinations.
pub(crate) const OVERVIEW_DOC: &str = data!("/OVERVIEW.md");
/// The schema's document.
pub(crate) const SCHEMA_DOC: &str = data!("/SCHEMA.md");
/// The index as data: every product type with its summary and what its cells give.
pub(crate) const INDEX: &str = data!("/index.yaml");
/// The hardware inventory: every chip, part and class.
pub(crate) const HARDWARE: &str = data!("/hardware.yaml");
/// The corrections no product folder holds.
pub(crate) const CORRECTIONS: &str = data!("/corrections.yaml");
/// The sources every statement cites by id.
pub(crate) const SOURCES: &str = data!("/sources.yaml");
/// The generation folders, in the catalog's order.
pub const GENERATIONS: &[&str] = schema::GENERATIONS;

/// The command a generated block's begin marker names.
const MARKER: &str = "cargo xtask catalog gen";
/// What a product folder never holds: a page.
const PAGE: &str = "README.md";

/// A marketing model as a folder name's first half: lower case, every run of other characters one `-`.
pub(crate) fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// A designator as a folder name's second half, and the key two spellings of one product type share: lower case, `-`
/// and `_` dropped. The emulator spells product ids the same way (`grammar.tsv`, held by both).
pub fn designator_slug(designator: &str) -> String {
    designator
        .chars()
        .filter(|c| !matches!(c, '-' | '_'))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The folder a product type lives in: `slug(model)-designator_slug(designator)`.
pub(crate) fn folder_name(model: &str, designator: &str) -> String {
    format!("{}-{}", slug(model), designator_slug(designator))
}

/// A product type's folder as [`read`] gives it: its generation, its name and its two files.
#[derive(Clone, Debug)]
pub struct Folder {
    /// The generation folder (`dct4`).
    pub generation: String,
    /// The product's folder (`<model>-<designator>`).
    pub folder: String,
    /// `facts.yaml`.
    pub facts: Value,
    /// `builds.yaml`.
    pub builds: Value,
}

/// The facts as [`read`] gives them: the hardware inventory, every product type's folder in the catalog's order, and
/// the sources.
#[derive(Clone, Debug)]
pub struct Facts {
    /// `hardware.yaml`.
    pub hardware: Value,
    /// Every product type, by generation in [`GENERATIONS`]' order, then by folder.
    pub folders: Vec<Folder>,
    /// `sources.yaml`.
    pub sources: Value,
}

impl Facts {
    /// Every picture the facts record, by folder in the catalog's order.
    #[must_use]
    pub fn pictures(&self) -> Vec<Picture> {
        photos::pictures(self)
    }

    /// The product type a designator or one of its aliases names, compared by [`designator_slug`].
    #[must_use]
    pub fn folder_of(&self, designator: &str) -> Option<&Folder> {
        let want = designator_slug(designator);
        self.folders.iter().find(|f| {
            let s = f.facts.get("summary");
            let mut names: Vec<&str> = s.map(|s| s.texts("aliases")).unwrap_or_default();
            names.push(s.map(|s| s.text("designator")).unwrap_or_default());
            names.iter().any(|d| designator_slug(d) == want)
        })
    }
}

/// Reads the facts under `root` as they are: parsed, not held to the schema ([`run`] holds them).
///
/// # Errors
/// A folder cannot be listed, or a file cannot be read or does not parse.
pub fn read(root: &Path) -> Result<Facts> {
    let parse = |rel: &str| -> Result<Value> {
        let text = std::fs::read_to_string(root.join(rel)).with_context(|| format!("cannot read {rel}"))?;
        yaml::parse(&text).map_err(|e| anyhow::anyhow!("{rel}: {e}"))
    };
    let mut folders = Vec::new();
    for generation in GENERATIONS {
        let dir = root.join(ROOT).join(generation);
        if !dir.is_dir() {
            continue;
        }
        for folder in sub_dirs(&dir)? {
            let at = format!("{ROOT}/{generation}/{folder}");
            folders.push(Folder {
                generation: (*generation).to_owned(),
                facts: parse(&format!("{at}/facts.yaml"))?,
                builds: parse(&format!("{at}/builds.yaml"))?,
                folder,
            });
        }
    }
    Ok(Facts {
        hardware: parse(HARDWARE)?,
        folders,
        sources: parse(SOURCES)?,
    })
}

/// What the generator would write: paths from the repository root, in the order they are met.
#[derive(Default)]
struct Outputs {
    files: Vec<(String, String)>,
}

impl Outputs {
    fn put(&mut self, path: String, text: String) {
        self.files.push((path, text));
    }
}

fn sub_dirs(dir: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).with_context(|| format!("cannot list {}", dir.display()))? {
        let e = e?;
        if e.file_type()?.is_dir() {
            out.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    out.sort();
    Ok(out)
}

/// Reads one YAML file of the catalog: parsed, put in the schema's order and held to the schema.
fn parse_file(root: &Path, rel: &str, fields: &'static [schema::Field], r: &mut Report) -> Result<Option<Value>> {
    let path = root.join(rel);
    let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {rel}"))?;
    let parsed = match yaml::parse(&text) {
        Ok(v) => v,
        Err(e) => {
            r.fail(format!("{rel}: {e}"));
            return Ok(None);
        }
    };
    let v = schema::canonical(&parsed, fields);
    let errs = schema::check(&v, fields);
    if !errs.is_empty() {
        for e in errs.iter().take(12) {
            r.fail(format!("{rel}: {e}"));
        }
        if errs.len() > 12 {
            r.fail(format!("{rel}: and {} more", errs.len() - 12));
        }
        return Ok(None);
    }
    Ok(Some(v))
}

/// As [`parse_file`], with the file's canonical text queued with the other outputs.
fn load(
    root: &Path,
    rel: &str,
    fields: &'static [schema::Field],
    r: &mut Report,
    outputs: &mut Outputs,
) -> Result<Option<Value>> {
    let v = parse_file(root, rel, fields, r)?;
    if let Some(v) = &v {
        outputs.put(rel.to_owned(), yaml::emit(v));
    }
    Ok(v)
}

/// The checks a schema cannot make: one file against another, a product against its folder and the inventory.
fn cross_check(p: &Product, rel: &str, images: &Path, inv: &Inventory, r: &mut Report) {
    let s = p.summary();
    let mut fail = |m: String| r.fail(format!("{rel}: {m}"));
    if p.facts.int("schema") != Some(schema::VERSION) || p.builds.int("schema") != Some(schema::VERSION) {
        fail(format!("schema: this tool reads schema {}", schema::VERSION));
    }
    if s.text("generation") != p.generation {
        fail(format!(
            "summary.generation `{}` in the folder `{}/`",
            s.text("generation"),
            p.generation
        ));
    }
    let expect = folder_name(p.model(), p.designator());
    if expect != p.folder {
        fail(format!(
            "the folder is `{}`; the model and the designator make `{expect}`",
            p.folder
        ));
    }
    if s.texts("names").first().copied() != Some(p.model()) {
        fail("summary.names: the model comes first".to_owned());
    }
    let family = s.text("family");
    if family != schema::UNKNOWN_FAMILY && inv.family(&p.generation, family).is_none() {
        fail(format!(
            "summary.family: `{family}` is not a family of `{}` in {HARDWARE} (or `{}`)",
            p.generation,
            schema::UNKNOWN_FAMILY
        ));
    }
    let nodes = s.texts("nodes");
    for node in &nodes {
        if inv.node(node).is_none() {
            fail(format!("summary.nodes: `{node}` is not a node of {HARDWARE}"));
        }
    }
    match (family, nodes.first()) {
        (schema::UNKNOWN_FAMILY, Some(_)) => fail("summary.nodes: empty while the family is unknown".to_owned()),
        (schema::UNKNOWN_FAMILY, None) => {}
        (family, first) if first != Some(&family) => {
            fail(format!("summary.nodes: the cellular node `{family}` comes first"));
        }
        _ => {}
    }
    let printed: Vec<&str> = p
        .facts
        .at(&["identity", "designator"])
        .map(statements)
        .unwrap_or_default()
        .iter()
        .filter_map(|st| st.get("value").and_then(Value::as_str))
        .collect();
    if printed.first().copied() != Some(p.designator()) {
        fail("identity.designator: its first statement is the summary's designator".to_owned());
    }
    for alias in s.texts("aliases") {
        if !printed.contains(&alias) {
            fail(format!("identity.designator: no statement for the alias `{alias}`"));
        }
    }
    if p.builds.text("designator") != p.designator() {
        fail("builds.yaml: another designator than facts.yaml's".to_owned());
    }
    let rows = p.builds.get("library").map(Value::items).unwrap_or_default();
    let packages: i64 = rows.iter().filter_map(|x| x.int("packages")).sum();
    if Some(packages) != s.int("packages") {
        fail(format!(
            "summary.packages is {:?}; builds.yaml's library rows sum to {packages}",
            s.int("packages")
        ));
    }
    let record: Vec<Option<i64>> = p
        .facts
        .at(&["sources", "record"])
        .map(Value::items)
        .unwrap_or_default()
        .iter()
        .map(|x| x.int("row"))
        .collect();
    // a library row without a row number counts another library's packages: it has no record row
    let numbered: Vec<Option<i64>> = rows.iter().filter_map(|x| x.int("row")).map(Some).collect();
    if record != numbered {
        fail("sources.record and builds.yaml's library name different rows of the record".to_owned());
    }
    // the census: one state in both files, and the builds it stands for
    let census = s.text("census");
    if p.builds.text("census") != census {
        fail(format!(
            "summary.census is `{census}`; builds.yaml's census is `{}`",
            p.builds.text("census")
        ));
    }
    let n = i64::try_from(p.build_list().len()).unwrap_or(i64::MAX);
    match (s.int("builds"), n) {
        (None, 0) => {}
        (Some(k), n) if k == n && n > 0 => {}
        (k, n) => fail(format!(
            "summary.builds is {k:?}; builds.yaml lists {n} (null where none)"
        )),
    }
    if (census == "joined") != (n > 0) {
        fail(format!("summary.census is `{census}` with {n} builds listed"));
    }
    let mut seen = Vec::new();
    for b in p.build_list() {
        if seen.contains(&b.text("build")) {
            fail(format!("builds.yaml: the build `{}` is listed twice", b.text("build")));
        }
        seen.push(b.text("build"));
    }
    // the hardware list against the inventory and the cells
    let cells = schema::cell_keys();
    let mut items: Vec<&str> = Vec::new();
    for h in p.hardware() {
        let id = h.text("item");
        if inv.item(id).is_none() {
            fail(format!("hardware: `{id}` is not an item of {HARDWARE}"));
        }
        if items.contains(&id) {
            fail(format!("hardware: the item `{id}` is listed twice"));
        }
        items.push(id);
        let from = h.texts("from");
        if from.is_empty() {
            fail(format!("hardware: `{id}` names no cell it is read from"));
        }
        for cell in from {
            let (section, key) = cell.split_once('.').unwrap_or((cell, ""));
            if !cells.iter().any(|k| k == cell) {
                fail(format!(
                    "hardware: `{id}` is read from `{cell}`, which is not a cell (`section.key`)"
                ));
            } else if p.facts.at(&[section, key]).is_none() {
                fail(format!(
                    "hardware: `{id}` is read from `{cell}`, which this product does not have"
                ));
            }
        }
    }
    for c in p
        .facts
        .at(&["open_questions", "conflicts"])
        .map(Value::items)
        .unwrap_or_default()
    {
        if !cells.iter().any(|k| k == c.text("about")) {
            fail(format!(
                "open_questions.conflicts: `{}` is not a cell (`section.key`)",
                c.text("about")
            ));
        }
        if c.text("kind") == "record" && c.text("record").is_empty() {
            fail(format!(
                "open_questions.conflicts: a conflict with the record says what the record says ({})",
                c.text("about")
            ));
        }
    }
    for q in p.questions() {
        if q.text("closes_by") == "answered" && q.text("answer").is_empty() {
            fail("open_questions.questions: an answered question carries its `answer`".to_owned());
        }
    }
    for finding in dates::check(p) {
        fail(finding);
    }
    for finding in account::check(p) {
        fail(finding);
    }
    photos::check(p, images, &mut fail);
}

/// Whether a product folder may hold the file `name`: its two files, never a page.
fn folder_file(name: &str) -> bool {
    matches!(name, "facts.yaml" | "builds.yaml")
}

/// The findings of a product folder's files: anything it may not hold, a page above all.
fn folder_files(root: &Path, dir: &str, r: &mut Report) -> Result<()> {
    for e in std::fs::read_dir(root.join(dir))? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let known = !e.file_type()?.is_dir() && folder_file(&name);
        if name == PAGE {
            r.fail(format!(
                "{dir}/{PAGE}: a product type has no page: its facts.yaml and builds.yaml describe it — delete the file"
            ));
        } else if !known {
            r.fail(format!(
                "{dir}/{name}: a product folder holds facts.yaml and builds.yaml; its pictures are in the pictures' folder"
            ));
        }
    }
    Ok(())
}

/// Reads the catalog: every product of every generation folder, with the files' canonical texts queued.
fn read_held(
    root: &Path,
    images: &Path,
    inv: &Inventory,
    r: &mut Report,
    outputs: &mut Outputs,
) -> Result<Vec<Product>> {
    let mut products = Vec::new();
    for generation in sub_dirs(&root.join(ROOT))? {
        if !schema::GENERATIONS.contains(&generation.as_str()) {
            r.fail(format!(
                "{ROOT}/{generation}/: not a generation folder ({})",
                schema::GENERATIONS.join(", ")
            ));
            continue;
        }
        for folder in sub_dirs(&root.join(ROOT).join(&generation))? {
            let dir = format!("{ROOT}/{generation}/{folder}");
            folder_files(root, &dir, r)?;
            if !root.join(&dir).join("facts.yaml").is_file() || !root.join(&dir).join("builds.yaml").is_file() {
                r.fail(format!("{dir}: no facts.yaml or no builds.yaml"));
                continue;
            }
            // facts.yaml is queued once the summary's keys are derived from the cells (they need every product)
            let facts = parse_file(root, &format!("{dir}/facts.yaml"), schema::FACTS, r)?;
            let builds = load(root, &format!("{dir}/builds.yaml"), schema::BUILDS, r, outputs)?;
            if let (Some(facts), Some(builds)) = (facts, builds) {
                let p = Product {
                    generation: generation.clone(),
                    folder,
                    facts,
                    builds,
                };
                cross_check(&p, &dir, images, inv, r);
                products.push(p);
            }
        }
    }
    // a designator, under any spelling, names one folder: compared by its slug, so an alias never spells another
    // product's ids
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for p in &products {
        let here = format!("{}/{}", p.generation, p.folder);
        let mut names = vec![p.designator()];
        names.extend(p.summary().texts("aliases"));
        for name in names {
            let slug = designator_slug(name);
            if let Some(other) = seen.insert(slug.clone(), here.clone()) {
                r.fail(format!(
                    "the designator `{name}` (slug `{slug}`) is in `{other}` and in `{here}`"
                ));
            }
        }
    }
    for (designator, finding) in dates::check_inherited(&products) {
        if let Some(p) = products.iter().find(|p| p.designator() == designator) {
            r.fail(format!("{ROOT}/{}/{}: {finding}", p.generation, p.folder));
        }
    }
    for (designator, finding) in photos::check_same_as(&products)
        .into_iter()
        .chain(account::check_across(&products))
    {
        if let Some(p) = products.iter().find(|p| p.designator() == designator) {
            r.fail(format!("{ROOT}/{}/{}: {finding}", p.generation, p.folder));
        }
    }
    // the summary's keys the cells give, through `same_as`: written, so a summary that disagrees is a stale file
    let keys: Vec<_> = products.iter().map(|p| account::summary(p, &products)).collect();
    for (p, keys) in products.iter_mut().zip(keys) {
        p.facts = schema::canonical(&account::with_summary(&p.facts, &keys), schema::FACTS);
        outputs.put(
            format!("{ROOT}/{}/{}/facts.yaml", p.generation, p.folder),
            yaml::emit(&p.facts),
        );
    }
    // an item nothing carries is a stale row
    for item in inv.items() {
        if !products.is_empty() && !products.iter().any(|p| p.carries(item.text("id"))) {
            r.fail(format!(
                "{HARDWARE}: no product carries the item `{}` (name it in a product's `hardware` list, or remove it)",
                item.text("id")
            ));
        }
    }
    Ok(products)
}

/// A document's text with its generated blocks replaced.
fn blocks(root: &Path, rel: &str, list: &[(&str, String)], r: &mut Report, outputs: &mut Outputs) -> Result<()> {
    let path = root.join(rel);
    if !path.is_file() {
        r.fail(format!(
            "{rel}: missing (its prose is written by hand; its blocks are generated)"
        ));
        return Ok(());
    }
    let mut doc = std::fs::read_to_string(&path).with_context(|| format!("cannot read {rel}"))?;
    for (name, body) in list {
        if let Err(e) = Block::markdown(name, MARKER)
            .splice(&doc, body)
            .map(|fresh| doc = fresh)
        {
            r.fail(format!("{rel}: {e}"));
            return Ok(());
        }
    }
    outputs.put(rel.to_owned(), doc);
    Ok(())
}

/// `catalog gen`, or with `check` `catalog check`: every file the facts make, written or held to what would be
/// written. `root` is the repository's root; `images`, the pictures' folder, holds each display copy at its record's
/// `<generation>/<folder>/`, each at its record's `file`.
///
/// # Errors
/// A file cannot be read or written.
pub fn run(root: &Path, images: &Path, check: bool) -> Result<Report> {
    let mut r = Report::new(if check { "catalog check" } else { "catalog gen" });
    let mut outputs = Outputs::default();
    let Some(doc) = parse_file(root, HARDWARE, schema::HARDWARE, &mut r)? else {
        return Ok(r);
    };
    let inv = Inventory { doc };
    inv.check(HARDWARE, &mut r);
    let products = read_held(root, images, &inv, &mut r, &mut outputs)?;
    photos::check_folder(images, &products, &mut |m| r.fail(m));
    let corrections = load(root, CORRECTIONS, schema::CORRECTIONS, &mut r, &mut outputs)?;
    // the sources: every id a string cites is listed, every entry is cited
    if let Some(list) = load(root, SOURCES, schema::SOURCES_FILE, &mut r, &mut outputs)? {
        let mut texts = Vec::new();
        for p in &products {
            let at = format!("{ROOT}/{}/{}", p.generation, p.folder);
            sources::strings(&format!("{at}/facts.yaml"), &p.facts, &mut texts);
            sources::strings(&format!("{at}/builds.yaml"), &p.builds, &mut texts);
        }
        sources::strings(HARDWARE, &inv.doc, &mut texts);
        if let Some(c) = &corrections {
            sources::strings(CORRECTIONS, c, &mut texts);
        }
        for finding in sources::check(SOURCES, &list, &texts) {
            r.fail(finding);
        }
    }
    for (rel, doc) in [(HARDWARE, Some(&inv.doc)), (CORRECTIONS, corrections.as_ref())] {
        if doc.is_some_and(|d| *d != Value::Null && d.int("schema") != Some(schema::VERSION)) {
            r.fail(format!("{rel}: schema: this tool reads schema {}", schema::VERSION));
        }
    }
    if !r.ok() {
        return Ok(r);
    }
    let corrections = corrections.unwrap_or(Value::Null);
    outputs.put(HARDWARE.to_owned(), yaml::emit(&inv.with_products(&products)));
    outputs.put(INDEX.to_owned(), yaml::emit(&render::index_yaml(&products, &inv)));
    blocks(
        root,
        INDEX_DOC,
        &[
            ("products-counts", render::counts_block(&products, &inv, None)),
            ("products-coverage", render::coverage_block(&products)),
            (
                "products-corrections",
                render::corrections_block(&products, &inv, &corrections),
            ),
        ],
        &mut r,
        &mut outputs,
    )?;
    blocks(
        root,
        OVERVIEW_DOC,
        &overview::blocks(&products, &inv, &corrections),
        &mut r,
        &mut outputs,
    )?;
    blocks(
        root,
        SCHEMA_DOC,
        &[("products-schema", render::schema_block())],
        &mut r,
        &mut outputs,
    )?;
    let mut generations: Vec<&str> = products.iter().map(|p| p.generation.as_str()).collect();
    generations.dedup();
    for generation in generations {
        blocks(
            root,
            &format!("{ROOT}/{generation}/README.md"),
            &[(
                "products-counts",
                render::counts_block(&products, &inv, Some(generation)),
            )],
            &mut r,
            &mut outputs,
        )?;
    }
    outputs.put(schema::cases::FILE.to_owned(), schema::cases::json());
    outputs.put(schema::export::FILE.to_owned(), schema::export::ts());
    outputs.put(yaml::cases::FILE.to_owned(), yaml::cases::json());
    if !r.ok() {
        return Ok(r);
    }
    let mut stale = Vec::new();
    for (rel, text) in &outputs.files {
        if write_or_check(&root.join(rel), text, check)? != FileState::Current {
            stale.push(rel.as_str());
        }
    }
    let statements: usize = products
        .iter()
        .flat_map(|p| {
            schema::SECTIONS
                .iter()
                .flat_map(move |s| schema::cells(s).filter_map(move |f| p.facts.at(&[s, f.key])))
        })
        .map(|cell| statements(cell).len())
        .sum();
    let builds: usize = products.iter().map(|p| p.build_list().len()).sum();
    let summary = format!(
        "{} product types, {} inventory items, {builds} build rows, {} files, {statements} statements",
        products.len(),
        inv.items().len(),
        outputs.files.len()
    );
    if stale.is_empty() {
        r.note(format!("{summary}, up to date"));
    } else if check {
        for rel in stale.iter().take(10) {
            r.fail(format!(
                "{rel} is stale or not in the canonical form: run `cargo xtask catalog gen`"
            ));
        }
        if stale.len() > 10 {
            r.fail(format!("and {} more stale files", stale.len() - 10));
        }
    } else {
        r.note(format!("{summary}; {} written", stale.len()));
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::{designator_slug, folder_file, folder_name, slug};

    #[test]
    fn folders_are_named_by_model_and_designator() {
        assert_eq!(slug("Abc 12 slide"), "abc-12-slide");
        assert_eq!(slug("X-Ray  QD "), "x-ray-qd");
        assert_eq!(folder_name("Abc 12 slide", "ZZ-12"), "abc-12-slide-zz12");
        assert_eq!(folder_name("Abc 12", "ZZ_12AB"), "abc-12-zz12ab");
        assert_eq!(designator_slug("ZZ-9_x"), "zz9x");
    }

    /// The grammars ngfxe shares (`grammar.tsv`): every case holds.
    #[test]
    fn the_shared_grammars_hold() {
        let mut n = 0;
        for line in include_str!("../grammar.tsv")
            .lines()
            .skip_while(|l| l.starts_with('#'))
            .skip(1)
        {
            let [grammar, input, output] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("a case of three cells: `{line}`");
            };
            let got = match grammar {
                "source-id" => (if crate::sources::is_id(input) { "ok" } else { "refused" }).to_owned(),
                "designator-slug" => designator_slug(input),
                "folder" => {
                    let (model, designator) = input.split_once('|').expect("model|designator");
                    folder_name(model, designator)
                }
                other => panic!("no grammar `{other}`"),
            };
            assert_eq!(got, output, "{grammar} `{input}`");
            n += 1;
        }
        assert!(n >= 15, "{n} cases");
    }

    /// A product folder holds its two files and no page.
    #[test]
    fn a_product_folder_holds_its_two_files_and_no_page() {
        for ok in ["facts.yaml", "builds.yaml"] {
            assert!(folder_file(ok), "{ok}");
        }
        for bad in [super::PAGE, "notes.md", "photo.jpg", "photo-original.tif", "x.yaml"] {
            assert!(!folder_file(bad), "{bad}");
        }
    }
}
