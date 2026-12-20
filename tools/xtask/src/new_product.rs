// SPDX-License-Identifier: MPL-2.0

//! `new-product` (`docs/guide/adding-a-phone.md#ask-the-tool-then-write-the-skeleton`): **the add-a-phone tool**. It
//! writes a product's folder in its family's products crate —
//! `src/emulator/libs/phones/ngfxe-products-<family>/src/products/<slug>/` with its `mod.rs`, its `content.rs` and its
//! `machine-digests.tsv` — from the product catalog's folder of the designator, then runs the generators a product
//! touches (`gen products`, `gen crates`, `gen ts`).
//!
//! **The skeleton** states what the catalog's folder states and nothing it does not: the designator, the names (the
//! folder's, `Nokia ` before each), the aliases, the label (a token of the folder's `identity.label` cell), the radio
//! systems (`summary.radio`), and the pairing the images spell — its MCU image's designator, the image platform's
//! landmark set by its key alone (no printed path), the DSP rule `All(Lle)` (a build nobody verified runs the DSP's
//! own code) and no package rule yet. It has **no board**: a board is the parts list's and the
//! bulletins' to write, one per HWID range, and its id is a revision key the tool names in the module's docs
//! (`<slug>-<HWID>` for each HWID the folder's `boards.hwid` cell names, `<slug>-r1` where it names none). A product
//! with no board resolves no image ("no board") and is judged by no test until its boards are written; the module's
//! docs name the connectors its boards take (`charger-jack`, `pop-port`, `sim`, as its folder's
//! `parts.connector` cell names them — ids final once given, the lines and accessories the family's). It has **no
//! build** (a `Build` row is a build this project verifies; the census holds every other). And the tool says,
//! kind by kind, what the folder names that this build does not model: the node lines and the die, against the enabled
//! families' capabilities.
//!
//! **`--build <version>`**, on a product that is written and has its boards (a build's die is laid on one), adds the
//! build to its file: `Unverified` — registered, resolvable, laid by the factory, run by no trial (the status default)
//! —, its identity and its DSP program the product catalog's row of it (the lists the product catalog test holds it to),
//! its id by its identity form's grammar after the builds the product lists (`ngfxe_catalogue::ids::build_ids`, the
//! collision rule included); its pins, content caps, the trials' row, its `builds.toml` table and its status `Verified`
//! come with its verification.
//!
//! **`--parent <designator>`** writes a regional twin: a product of its own that **shares its parent's builds** and
//! inherits nothing else — `parent: Some(&<parent>::PRODUCT)`, no build, its own pairing whose MCU image spells the
//! parent's designator (`NPM-6X`'s pairing accepts the images `NPM-6` spells). **`--synthetic`** writes a product no
//! catalog folder holds (a designator `XX-<n>`): for a scratch tree, the scale probe or a test — never registered on
//! `main`, whose catalog test refuses a product without its folder.
//!
//! **`--pin`** records the machine digests of a product's boards in its folder's `machine-digests.tsv`
//! (`docs/guide/adding-a-phone.md#pin-the-boards`): every board with no row gets its row, computed by the catalogue
//! this xtask is built with (`ngfxe_catalogue::machine_digest`), and a row that differs is refused unless `--repin`
//! names the move (a value that reaches the machine moved: the commit says which). A family in no default bundle needs
//! its feature on this xtask, `cargo run -p xtask --features tiku -- new-product RH-12 --pin`.
//!
//! **Parts**: here the arguments, the folder's and the builds' vocabulary, the run, the generators and
//! the pins; in parts `folder` (the folder read, the SoC, the modelled words), `text` (the Rust text's helpers),
//! `skeleton` (the product module's skeleton), `builds` (the builds' text added), `tests`.

mod builds;
mod folder;

pub(crate) use folder::{LINES, find_folder};
mod skeleton;
mod text;

use builds::{add_builds, build_static, build_text};
use folder::modelled_words;
use text::{call_field, call_field_2, doc, lit, str_list};

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use ngfxe_catalog_facts::yaml::Value;

use crate::r#gen::emulation::{kb, lists, statements};
use crate::r#gen::products::{PINS_FILE, PRODUCTS_DIR, PRODUCTS_PREFIX};
use crate::util::report::Print as _;
use crate::util::report::Report;

/// The command's options.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Args {
    /// The designator (`NHL-4JX`).
    pub(crate) designator: String,
    /// `--family <slug>`: the family's products crate (default: the catalog folder's family).
    pub(crate) family: Option<String>,
    /// `--parent <designator>`: a twin of that product, which shares its builds.
    pub(crate) parent: Option<String>,
    /// `--build <version>`: a build to bring up, as the catalog's row spells its version.
    pub(crate) builds: Vec<String>,
    /// `--synthetic`: no catalog folder.
    pub(crate) synthetic: bool,
    /// `--dry-run`: print what would be written, write nothing.
    pub(crate) dry_run: bool,
    /// `--no-gen`: write the folder, run no generator.
    pub(crate) no_gen: bool,
    /// `--pin`: record the product's boards' machine digests.
    pub(crate) pin: bool,
    /// `--repin`: with `--pin`, move a row that differs.
    pub(crate) repin: bool,
}

/// Reads the command line (`rest`: what follows `new-product`).
///
/// # Errors
/// An unknown option, or no designator.
pub(crate) fn parse(rest: &[String]) -> Result<Args> {
    let mut a = Args::default();
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .with_context(|| format!("new-product: {name} takes a value"))
        };
        match arg.as_str() {
            "--family" => a.family = Some(value("--family")?),
            "--parent" => a.parent = Some(value("--parent")?),
            "--build" => a.builds.push(value("--build")?),
            "--synthetic" => a.synthetic = true,
            "--dry-run" => a.dry_run = true,
            "--no-gen" => a.no_gen = true,
            "--pin" => a.pin = true,
            "--repin" => a.repin = true,
            s if s.starts_with("--") => bail!("new-product: unknown option `{s}`"),
            s if a.designator.is_empty() => a.designator = s.to_owned(),
            s => bail!("new-product: one designator (`{}`, then `{s}`)", a.designator),
        }
    }
    if a.designator.is_empty() {
        bail!(
            "new-product: name the designator (`cargo xtask new-product <designator> [--family F] [--parent D] \
             [--synthetic] [--dry-run] [--no-gen]`, or `... --pin [--repin]`, or `... --build V...`)"
        );
    }
    if a.repin && !a.pin {
        bail!("new-product: --repin goes with --pin");
    }
    Ok(a)
}

/// One build of the catalog's folder, as `builds.yaml` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderBuild {
    /// Its key: the decrypted main image's SHA-256.
    pub(crate) key: String,
    /// Its version as the image spells it.
    pub(crate) version: Option<String>,
    /// Its DSP programs: `(slot, length in bytes, CodeId)`.
    pub(crate) dsp: Vec<(String, i64, String)>,
}

/// What the catalog's folder of a product type says that the skeleton writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Folder {
    /// Its folder under the catalog's root (`dct4/7250i-nhl4jx`).
    pub(crate) path: String,
    pub(crate) designator: String,
    pub(crate) aliases: Vec<String>,
    /// Its names, the model first.
    pub(crate) names: Vec<String>,
    pub(crate) family: String,
    pub(crate) generation: String,
    /// Its nodes, the cellular node first (`upp`, `omap1`).
    pub(crate) nodes: Vec<String>,
    /// Its radio systems as the summary names them (`gsm`, `wcdma`).
    pub(crate) radio: Vec<String>,
    /// Its main ASIC as the summary names it (`UPP8M v2.2`).
    pub(crate) main_asic: Vec<String>,
    /// Its PMIC as the summary names it.
    pub(crate) pmic: Vec<String>,
    /// `in`, or `out`.
    pub(crate) scope: String,
    pub(crate) scope_reason: String,
    /// The label tokens of its `identity.label` cell (`DCT-4`).
    pub(crate) labels: Vec<String>,
    /// The HWIDs its `boards.hwid` cell names, in order, each once.
    pub(crate) hwids: Vec<String>,
    /// What its `parts.connector` cell says, each statement's value (the connectors its boards are written with).
    pub(crate) connector: Vec<String>,
    /// Its builds, in the catalog's order.
    pub(crate) builds: Vec<FolderBuild>,
}

/// The connectors' ids (`ngfxe_desc::connector`) a folder's `parts.connector` cell names, in a board's order:
/// `charger-jack` for a charging plug, `pop-port` for a Pop-Port (the schematics' "Tomahawk"), and `sim`, which every
/// GSM phone has and no cell lists. The ids are final; their lines and accessories are the family's.
pub(crate) fn connector_ids(cell: &[String]) -> Vec<&'static str> {
    let text = cell.join("; ").to_ascii_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let mut ids = Vec::new();
    if any(&[
        "charging plug",
        "charger plug",
        "charging socket",
        "charger socket",
        "charging jack",
        "charger jack",
        "dc jack",
        "dc plug",
        "dc port",
        "dc connector",
        "charging connector",
        "charger connector",
    ]) {
        ids.push("charger-jack");
    }
    if any(&["pop-port", "pop port", "tomahawk"]) {
        ids.push("pop-port");
    }
    ids.push("sim");
    ids
}

/// The die a catalog's ASIC text names, as a `SiliconRev` id spells it (`UPP8M V2.2, marking …` → `upp8m-v2.2`): the
/// text before its first comma, lower case, its first space a `-`, its other spaces gone.
pub(crate) fn die_id(asic: &str) -> String {
    let head = asic.split(',').next().unwrap_or_default().trim().to_ascii_lowercase();
    match head.split_once(' ') {
        Some((line, rest)) => format!("{line}-{}", rest.replace(' ', "")),
        None => head,
    }
}

/// The board ids the product's boards take: a revision key each — `<slug>-<HWID>` for each HWID the folder names,
/// else `<slug>-r1` (`docs/architecture/overview.md#words`; `ngfxe-catalogue`'s `tests/ids.rs`).
pub(crate) fn board_ids(designator: &str, hwids: &[String]) -> Vec<String> {
    let slug = ngfxe_catalogue::ids::slug(designator);
    if hwids.is_empty() {
        vec![format!("{slug}-r1")]
    } else {
        hwids.iter().map(|h| format!("{slug}-{h}")).collect()
    }
}

/// One `--build` to write: its id, its version (in its identity form), its key and its DSP programs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NewBuild {
    pub(crate) id: String,
    pub(crate) version: ngfxe_desc::SwVersion,
    pub(crate) key: String,
    pub(crate) dsp: Vec<(String, i64, String)>,
}

/// The builds `--build` names, each the folder's one row of that version, read in either identity form (`MM.mm`, or
/// the dotted form a WD2 core's `sw.txt` spells: `ngfxe_catalogue::catalogue::version_spelled`), their ids by the
/// form's grammar and the collision rule, after the builds the product lists already (`listed`).
///
/// # Errors
/// A version the folder lists no build of, or two builds of (a build named by its version names one build), or one the
/// product lists already.
pub(crate) fn new_builds(
    f: &Folder,
    versions: &[String],
    listed: &[(Option<String>, String)],
) -> Result<Vec<NewBuild>> {
    let mut picked = Vec::new();
    let spelled = ngfxe_catalogue::catalogue::version_spelled;
    for v in versions {
        let Some(want) = spelled(v) else {
            bail!("--build {v}: not a version of the `MM.mm` form or the dotted form");
        };
        let rows: Vec<&FolderBuild> = f
            .builds
            .iter()
            .filter(|b| b.version.as_deref().and_then(spelled) == Some(want))
            .collect();
        match rows.as_slice() {
            [one] if listed.iter().any(|(_, k)| *k == one.key) => {
                bail!("--build {v}: {} lists the build already", f.designator)
            }
            [one] => picked.push((want, *one)),
            [] => bail!("--build {v}: the folder `{}` lists no build of version {v}", f.path),
            _ => bail!(
                "--build {v}: the folder `{}` lists {} builds of version {v}: a build named by its version names one",
                f.path,
                rows.len()
            ),
        }
    }
    let fragments: Vec<(Option<String>, &str)> = listed
        .iter()
        .map(|(fr, k)| (fr.clone(), k.as_str()))
        .chain(
            picked
                .iter()
                .map(|(sw, b)| (Some(sw.id_fragment().to_string()), b.key.as_str())),
        )
        .collect();
    let ids = ngfxe_catalogue::ids::build_ids(&f.designator, fragments.iter().map(|(fr, d)| (fr.as_deref(), *d)))
        .context("the builds named take no distinct ids")?;
    let ids = ids.into_iter().skip(listed.len());
    Ok(picked
        .into_iter()
        .zip(ids)
        .map(|((version, b), id)| NewBuild {
            id,
            version,
            key: b.key.clone(),
            dsp: b.dsp.clone(),
        })
        .collect())
}

/// What the skeleton is written for.
pub(crate) struct Skeleton<'a> {
    pub(crate) folder: &'a Folder,
    /// The parent's designator, for a twin.
    pub(crate) parent: Option<&'a str>,
    pub(crate) synthetic: bool,
}

/// A product's file with `builds` added: each static before the product's, each listed last in its `builds`.
///
/// # Errors
/// A file whose `PRODUCT` or `builds` list is not found as rustfmt writes them.
pub(crate) fn with_builds(src: &str, f: &Folder, builds: &[NewBuild]) -> Result<String> {
    let at = src
        .find("pub static PRODUCT: Product = Product {")
        .context("no `pub static PRODUCT: Product = Product {`")?;
    // the product's doc comment stays with it
    let head = &src[..at];
    let doc_start = head.trim_end_matches('\n').rfind("\n\n").map_or(at, |i| {
        if head[i + 2..].lines().all(|l| l.starts_with("///")) {
            i + 2
        } else {
            at
        }
    });
    let mut out = String::from(&src[..doc_start]);
    for b in builds {
        out.push_str(build_text(f, b, src).trim_start_matches('\n'));
        out.push('\n');
    }
    let rest = &src[doc_start..];
    let list_at = rest.find("\n    builds: &[").context("no `builds: &[` in `PRODUCT`")? + 1;
    let close = rest[list_at..].find("],").context("an unclosed `builds` list")? + list_at;
    let inner = rest[list_at + "    builds: &[".len()..close]
        .trim()
        .trim_end_matches(',');
    let mut items: Vec<String> = inner
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect();
    items.extend(builds.iter().map(|b| format!("&{}", build_static(&b.id))));
    out.push_str(&rest[..list_at]);
    let _ = write!(out, "    builds: &[{}]", items.join(", "));
    out.push_str(&rest[close + 1..]);
    Ok(out)
}

/// The width of a line of the repository's Rust (`rustfmt.toml`).
const WIDTH: usize = 120;

/// Runs the toolchain's rustfmt over a written source, with the repository's settings.
fn rustfmt(root: &Path, file: &Path) -> Result<()> {
    let status = std::process::Command::new("rustfmt")
        .arg("--config-path")
        .arg(root.join("rustfmt.toml"))
        .arg("--edition")
        .arg("2024")
        .arg(file)
        .status()
        .context("cannot run rustfmt")?;
    anyhow::ensure!(status.success(), "rustfmt refused {}", file.display());
    Ok(())
}

/// A number as rustfmt's clippy wants a long literal: `524_028`.
fn group(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    if digits.len() <= 4 {
        return n.to_string();
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('_');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// A product folder's pins file with no row yet: what the rows are.
pub(crate) fn pins_header(designator: &str) -> String {
    format!(
        "# {designator}'s boards' machine digests (ngfxe_catalogue::machine_digest; \
         docs/formats/hash-folds.md#the-machine-digest),\n# pinned beside them: `board<TAB>16 hex digits`. Written \
         by `cargo xtask new-product {designator} --pin`; a row moves only with\n# a value that reaches the machine, \
         named in its commit (`--pin --repin`).\n"
    )
}

/// The products crate of a family, and the folder of a product in it.
fn product_dir(root: &Path, family: &str, designator: &str) -> (PathBuf, PathBuf) {
    let krate = root.join(PRODUCTS_DIR).join(format!("{PRODUCTS_PREFIX}{family}"));
    let folder = krate.join("src/products").join(ngfxe_catalogue::ids::slug(designator));
    (krate, folder)
}

/// A file's text, or `None` where it is not there.
fn read_opt(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

/// `new-product`; `web`, the web build's modules, for `gen crates`' family index.
///
/// # Errors
/// What the command line, the catalog or a file write refuses.
pub(crate) fn command(root: &Path, rest: &[String], web: &[crate::r#gen::crates::WebModule]) -> Result<bool> {
    let a = parse(rest)?;
    if a.pin {
        return Ok(pin(root, &a)?.print());
    }
    let mut r = Report::new("new-product");
    let folder = if a.synthetic {
        let Some(family) = a.family.clone() else {
            bail!("new-product --synthetic: name its family (`--family upp`)");
        };
        Folder {
            path: String::from("(none: --synthetic)"),
            designator: a.designator.clone(),
            family: family.clone(),
            generation: String::new(),
            nodes: vec![family],
            scope: String::from("in"),
            ..Folder::default()
        }
    } else {
        match find_folder(root, &a.designator)? {
            Some(f) => f,
            None => bail!(
                "new-product: no folder of the product catalog holds `{}` (`src/product-catalog/data/<generation>/<model>-<slug>/`): \
                 its folder comes first, or --synthetic for a product no folder holds",
                a.designator
            ),
        }
    };
    if folder.designator != a.designator && !a.synthetic {
        bail!(
            "new-product: `{}` is an alias of `{}` (its folder `{}`): name the product by its designator",
            a.designator,
            folder.designator,
            folder.path
        );
    }
    if folder.scope != "in" {
        bail!(
            "new-product: {} is out of the implementation scope ({}: its radio, family or category)",
            folder.designator,
            folder.scope_reason
        );
    }
    let family = a.family.clone().unwrap_or_else(|| folder.family.clone());
    if family != folder.family {
        bail!(
            "new-product: {} is a product of the family `{}` (its folder `{}`), not `{family}`",
            folder.designator,
            folder.family,
            folder.path
        );
    }
    let (krate, dir) = product_dir(root, &family, &folder.designator);
    if !krate.is_dir() {
        bail!(
            "new-product: the family `{family}` has no products crate (`{PRODUCTS_DIR}/{PRODUCTS_PREFIX}{family}`): its \
             start comes first — its products crate, node crate and capabilities \
             (docs/architecture/phones-as-data.md#families)"
        );
    }
    let slug = ngfxe_catalogue::ids::slug(&folder.designator);
    if !a.builds.is_empty() {
        // a build added to a product that is written: its boards first, so that its die has a board to be laid on
        return add_builds(root, &a, &folder, &dir, web);
    }
    if dir.exists() || krate.join(format!("src/products/{slug}.rs")).exists() {
        bail!(
            "new-product: {} is already a product of `{family}` (`src/products/{slug}/`); `--build <version>` adds a \
             build to it, `--pin` pins its boards",
            folder.designator
        );
    }
    if let Some(p) = &a.parent {
        let (_, pdir) = product_dir(root, &family, p);
        if !pdir.join("mod.rs").is_file() {
            bail!("new-product --parent {p}: no product `{p}` in `{PRODUCTS_PREFIX}{family}` to share the builds of");
        }
    }
    let sk = Skeleton {
        folder: &folder,
        parent: a.parent.as_deref(),
        synthetic: a.synthetic,
    };
    let files = [
        (dir.join("mod.rs"), sk.mod_rs()),
        (dir.join("content.rs"), sk.content_rs()),
        (dir.join(PINS_FILE), pins_header(&folder.designator)),
    ];
    for w in modelled_words(&folder) {
        r.note(w);
    }
    if a.dry_run {
        for (p, text) in &files {
            println!("--- {}\n{text}", p.display());
        }
        r.note("dry run: nothing written");
        return Ok(r.print());
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    for (p, text) in &files {
        std::fs::write(p, text).with_context(|| format!("cannot write {}", p.display()))?;
    }
    // rustfmt reads a module's files: all of them written first
    for (p, _) in files.iter().filter(|(p, _)| p.extension().is_some_and(|e| e == "rs")) {
        rustfmt(root, p)?;
    }
    r.note(format!(
        "{}: written {} (boards to write: {}; then --pin, then --build <version>)",
        folder.designator,
        dir.strip_prefix(root).unwrap_or(&dir).display(),
        board_ids(&folder.designator, &folder.hwids).join(", ")
    ));
    if a.synthetic {
        r.note("--synthetic: never registered on main (the catalog test refuses a product with no folder)");
    }
    let mut ok = r.print();
    if !a.no_gen {
        ok &= generators(root, web)?;
    }
    Ok(ok)
}

/// The generators a product touches: its family's list, the map's family index, the web's support table.
fn generators(root: &Path, web: &[crate::r#gen::crates::WebModule]) -> Result<bool> {
    let mut ok = crate::r#gen::products::run(root, false)?.print();
    ok &= crate::r#gen::crates::run(root, false, false, web)?.print();
    ok &= crate::r#gen::pairs::run(root, &crate::r#gen::pairs::TS, false, &[])?.print();
    Ok(ok)
}

/// `--pin [--repin]`: the product's boards' machine digests, recorded in its folder.
fn pin(root: &Path, a: &Args) -> Result<Report> {
    let mut r = Report::new("new-product --pin");
    let reg = &ngfxe_catalogue::CATALOGUE;
    let Some(product) = reg.products().find(|p| p.designator == a.designator) else {
        bail!(
            "new-product --pin: `{}` is no registered product of this build (xtask is built with the catalogue: `cargo \
             xtask` rebuilds it after a product's edit)",
            a.designator
        );
    };
    let family = reg
        .families
        .iter()
        .find(|f| f.products.iter().any(|p| core::ptr::eq(*p, product)))
        .map(|f| f.name)
        .unwrap_or_default();
    let (_, dir) = product_dir(root, family, product.designator);
    let path = dir.join(PINS_FILE);
    let old = read_opt(&path).unwrap_or_else(|| pins_header(product.designator));
    let fresh = pinned_rows(
        &old,
        product
            .boards
            .iter()
            .map(|b| (b.id, ngfxe_catalogue::machine_digest(b))),
        a.repin,
        &mut r,
    );
    if fresh != old {
        std::fs::write(&path, &fresh).with_context(|| format!("cannot write {}", path.display()))?;
        r.note(format!(
            "{}: written",
            path.strip_prefix(root).unwrap_or(&path).display()
        ));
    } else {
        r.note(format!("{}: every board pinned, up to date", product.designator));
    }
    Ok(r)
}

/// A pins file's text with each board's row: an existing equal row kept, a missing one added, one that differs moved
/// only with `repin` (else a finding naming both), every other line as it was.
pub(crate) fn pinned_rows<'a>(
    old: &str,
    boards: impl Iterator<Item = (&'a str, u64)>,
    repin: bool,
    r: &mut Report,
) -> String {
    let mut lines: Vec<String> = old.lines().map(str::to_owned).collect();
    for (id, digest) in boards {
        let row = format!("{id}\t{digest:016x}");
        let at = lines
            .iter()
            .position(|l| !l.starts_with('#') && l.split('\t').next() == Some(id));
        match at {
            Some(i) if lines[i] == row => {}
            Some(i) if repin => {
                r.note(format!("{id}: moved, {} -> {digest:016x}", lines[i].split('\t').nth(1).unwrap_or("?")));
                lines[i] = row;
            }
            Some(i) => r.fail(format!(
                "{id}: pinned {}, and its digest is {digest:016x}: a value that reaches the machine moved — name it and \
                 move the row with --repin",
                lines[i].split('\t').nth(1).unwrap_or("?")
            )),
            None => {
                r.note(format!("{id}: pinned {digest:016x}"));
                lines.push(row);
            }
        }
    }
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests;
