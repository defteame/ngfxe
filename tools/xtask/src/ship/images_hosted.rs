// SPDX-License-Identifier: MPL-2.0

//! **The hosted pre-built images' pipeline** (`cargo xtask images seed|due|links|catalogue`): what ngfxe's `images`
//! workflow and its build server do with the private buckets, and what a maintainer does once from his own machine. The
//! builds are those `deploy/images/listings.toml` lists (prod lists only what dev does); a build's inputs are the files
//! its pins name (its data package installer, its product file and its decrypted MCU image where it has a product
//! file), each by its SHA-256.
//!
//! - **`images seed --s3 URL [--dry-run] [BUILD…]`**: the inputs into the private installers' bucket from this
//!   machine's library. Each file is found by its SHA-256 through the library index (`ngfxe-library.tsv` beside the
//!   corpus root, or `NGFXE_LIBRARY`) under its data root (`NGFXE_FIRMWARES`, `NGFXE_CORPUS` or their defaults),
//!   checked against its pin and written once as `inputs/<root>/<path>` (the library's path, which a build server's
//!   recipes name), with `If-None-Match` and its SHA-256 in its metadata; then `inputs/library.tsv`, the index of what
//!   the bucket holds: every listed build's inputs, or, of the builds named, their rows laid over those it has. A rerun
//!   writes nothing new. No copy anywhere but the bucket, no log of a file's bytes.
//! - **`images due --index URL [--profiles LIST] [--outputs]`**: the listed builds without an image of this ngfxe in
//!   the private index (`<build>-r<N>-m<M>.json`, the build's pair: [`pair_of`]). A die is due when it was never made, or when its
//!   procedure's revision of record or its board's machine-behaviour number moved: a change to one SoC line's machines
//!   makes that line's builds due alone. So is one whose images bring a translator's profile
//!   (`ngfxe_emu_proto::factory::brings_profile`) and that has none there (`<id>.profile.json`): its image is made again
//!   and found the same, and the profile goes up. One per line, or `builds=<list>` for a workflow.
//!   With `--profiles`, the builds of LIST and no other, so that their profiles are made again while their images stand:
//!   each must bring a profile and have its image in the index. For a workflow it says `only=profiles` too, and the
//!   publish step then lets nothing else be written (`deploy/images/profiles-only.mjs`).
//! - **`images links --installers URL --staging URL --source KEY --builds LIST --out FILE [--expires S]`**: the links a
//!   build server is given and nothing else (it holds no key): a GET for the source archive and each input of the
//!   builds (with the library rows that place it), a PUT for each file its published folder will hold (`<id>.nor.gz`,
//!   `<id>.stamp.json`, `<id>.xlp.gz` where it may bring one, `manifest.json`), the program it built and its log, and
//!   each build's image id, written to FILE
//!   (`ngfxe.build-links/2`). Bearer credentials for their time, never printed.
//! - **`images catalogue --env dev|prod --files URL --index URL [--dry-run]`**: the environment's catalogue, its listed
//!   builds' index entries (this ngfxe's image of each, else the newest of its factory revision, named as older) with
//!   their notes and their profiles (which the registry's index alone names), written once as `offer-<sha256>.json`; then the environment's pointer (`manifest.json` prod's,
//!   `manifest-dev.json` dev's, no-cache), which the app's Worker answers at `/images/manifest.json`; and the same
//!   images as the environment's registry index (`registry.json` / `registry-dev.json`, `ngfxe.registry/1`, its
//!   `sequence` the publish time in seconds), signed with the key in `NGFXE_REGISTRY_KEY` (the workflow's secret), its
//!   signature beside it (`.sig`).
//!
//! The key, for every command that touches a bucket: `NGFXE_S3_ACCESS_KEY_ID` and `NGFXE_S3_SECRET_ACCESS_KEY` (or the
//! file `NGFXE_S3_SECRET_ACCESS_KEY_FILE` names) from the environment, never a flag; the region `NGFXE_S3_REGION`'s,
//! else `auto` (R2's).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::checks::listings::Listings;
use anyhow::{Context, Result, bail};
use ngfxe_catalogue::catalogue::IMAGE_CATALOGUE;
use ngfxe_desc::FilePin;
use ngfxe_host::clock::{Utc, unix_now};
use ngfxe_host::library::{Entry, Index};
use ngfxe_images::manifest::{Image, Manifest, Producer, Profile, image_id};
use ngfxe_images_publish::objects::{index_key, profile_index_key};
use ngfxe_images_publish::s3::{Bucket, Credentials, Put, Wrote};

/// Where each node crate declares its machine-behaviour number, `pub const BEHAVIOUR: u32 = N;` in its `lib.rs` — the
/// node crate of a SoC line being `ngfxe-node-<line>`, by the line's name in `ngfxe_catalogue` (read as text: a node
/// crate is the machine, xtask builds none).
fn node_lib(line: &str) -> String {
    format!("src/emulator/libs/nodes/ngfxe-node-{line}/src/lib.rs")
}

/// The inputs' prefix in the installers' bucket, and its index.
const INPUTS: &str = "inputs";
const INPUTS_INDEX: &str = "inputs/library.tsv";

/// The links' file schema.
const LINKS_SCHEMA: &str = "ngfxe.build-links/2";

/// The values of `text`'s lines `pub const <name>: u32 = N;`.
fn consts_u32(text: &str, name: &str) -> Vec<u32> {
    let prefix = format!("pub const {name}: u32 = ");
    text.lines()
        .filter_map(|l| l.strip_prefix(prefix.as_str()))
        .filter_map(|v| v.trim_end_matches(';').trim().parse().ok())
        .collect()
}

/// The machine-behaviour number the node crate of the SoC line `line` (`upp`) declares in this tree.
pub(crate) fn line_behaviour(root: &Path, line: &str) -> Result<u32> {
    let file = node_lib(line);
    let text = std::fs::read_to_string(root.join(&file)).with_context(|| format!("cannot read {file}"))?;
    match consts_u32(&text, "BEHAVIOUR").as_slice() {
        [m] => Ok(*m),
        _ => bail!("{file}: not one `pub const BEHAVIOUR: u32 = N;`"),
    }
}

/// The revision of record of the lay procedure `p` (`ngfxe-emu-factory`'s `revision_of_record`): the factory's revision
/// for the procedures `ngfxe_emu_proto::OF_FACTORY_REV` names, else the procedure's own, which
/// `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS` holds for hosts that do not link the factory.
pub(crate) fn revision_of_record(p: &str) -> Result<u32> {
    if ngfxe_emu_proto::OF_FACTORY_REV.contains(&p) {
        return Ok(ngfxe_emu_proto::FACTORY_REV);
    }
    ngfxe_emu_proto::factory::procedure_revision(p).with_context(|| {
        format!("the factory has no lay procedure {p} (`ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`)")
    })
}

/// The machine-behaviour number of a board whose nodes are of the lines `socs` in this tree, as the assembly gives it
/// (`ngfxe_assembly::board_behaviour`): its line's, or the sum of its lines' where it has two.
fn board_behaviour(root: &Path, socs: impl IntoIterator<Item = ngfxe_desc::SocKind>) -> Result<u32> {
    let mut lines: Vec<ngfxe_desc::SocKind> = Vec::new();
    for soc in socs {
        if !lines.contains(&soc) {
            lines.push(soc);
        }
    }
    if lines.is_empty() {
        bail!("it has no node");
    }
    let mut sum = 0;
    for soc in lines {
        let line = crate::new_product::LINES.iter().find(|(_, s)| *s == soc);
        let (line, _) = line.with_context(|| format!("its SoC line {soc:?} has no name"))?;
        sum += line_behaviour(root, line)?;
    }
    Ok(sum)
}

/// **A listed build's pair**, as the factory names its image (`ngfxe_emu_factory::pair_of`): its package rule's
/// procedure's revision of record and its board's machine-behaviour number (its node crates') — its image id's
/// `r<N>-m<M>`.
pub(crate) fn pair_of(root: &Path, die: &str) -> Result<(u32, u32)> {
    let (_, b) = registered(die)?;
    let pins = b
        .pins
        .with_context(|| format!("{die}: its build has no pins: the factory makes no die of it"))?;
    let procedure = procedure_of(die)?;
    let socs = pins.board.nodes.iter().map(|n| n.silicon.soc);
    let machine = board_behaviour(root, socs).with_context(|| format!("{die}: its board {}", pins.board.id))?;
    Ok((revision_of_record(procedure)?, machine))
}

/// The registered build of the die `die` and its product.
fn registered(die: &str) -> Result<(&'static ngfxe_desc::Product, &'static ngfxe_desc::Build)> {
    let id = ngfxe_catalogue::ids::read_die_id(die);
    IMAGE_CATALOGUE
        .build(id.build)
        .with_context(|| format!("{die}: no registered build {}", id.build))
}

/// The lay procedure of the die `die`: its build's package rule's.
fn procedure_of(die: &str) -> Result<&'static str> {
    let (product, b) = registered(die)?;
    let designator = b
        .mcu_designator()
        .with_context(|| format!("{die}: its build names no MCU designator"))?;
    let rule = product
        .pairings
        .iter()
        .find(|p| p.designator(ngfxe_desc::ImageRole::Mcu) == Some(designator))
        .and_then(|p| p.package)
        .with_context(|| format!("{die}: no package rule reads its build"))?;
    Ok(rule.procedure.0)
}

/// Whether the images of the die `die` bring a translator's profile.
fn brings_profile(die: &str) -> Result<bool> {
    Ok(ngfxe_emu_proto::factory::brings_profile(procedure_of(die)?))
}

/// The listed builds (dev's listing), or `given` where it names some (each must be listed).
fn builds(root: &Path, given: &[String]) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(root.join(crate::checks::listings::LISTINGS))?;
    let l = Listings::parse(&text).map_err(|e| anyhow::anyhow!("{}: {e}", crate::checks::listings::LISTINGS))?;
    let listed: Vec<String> = l.listed("dev").map(|(id, _)| id.to_owned()).collect();
    if given.is_empty() {
        return Ok(listed);
    }
    for g in given {
        if !listed.contains(g) {
            bail!("{g}: not a build {} lists", crate::checks::listings::LISTINGS);
        }
    }
    Ok(given.to_vec())
}

/// One of a build's inputs: what it is, its SHA-256 and size, and whether the factory needs it (a decrypted MCU image
/// it uses where a library holds one, and otherwise decrypts from the package itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Input0 {
    pub(crate) role: &'static str,
    pub(crate) sha256: &'static str,
    pub(crate) size: u64,
    pub(crate) needed: bool,
}

/// A build's inputs: its package, the variant's own package where it has one, the package its flash loader is taken from
/// where its own has none (of those that hold it, the one a person is asked for first), its product file, and its
/// decrypted MCU image where it has a product file (wanted, not needed).
pub(crate) fn inputs_of(die: &str) -> Result<Vec<Input0>> {
    let id = ngfxe_catalogue::ids::read_die_id(die);
    let (product, b) = IMAGE_CATALOGUE
        .build(id.build)
        .with_context(|| format!("{die}: no registered build {}", id.build))?;
    let pins = b
        .pins
        .with_context(|| format!("{die}: its build has no pins: the factory makes no die of it"))?;
    let package = |role, f: &FilePin| Input0 {
        role,
        sha256: f.digest.sha256,
        size: f.digest.size,
        needed: true,
    };
    let mut out = vec![package("package", &pins.package)];
    out.extend(pins.variant_package.as_ref().map(|f| package("variant package", f)));
    let rule = product.package_of(b).map(|(_, rule)| rule);
    let loader = rule.and_then(|r| r.loader.as_ref()).and_then(ngfxe_desc::Fact::value);
    out.extend(
        loader
            .and_then(|l| l.packages.first())
            .filter(|f| f.digest != pins.package.digest)
            .map(|f| package("flash loader's package", f)),
    );
    if let Some(pm) = pins.product_file {
        out.push(Input0 {
            role: "product file",
            sha256: pm.digest.sha256,
            size: pm.digest.size,
            needed: true,
        });
        if let Some(mcu) = pins.mcu {
            out.push(Input0 {
                role: "decrypted MCU image",
                sha256: mcu.sha256,
                size: mcu.size,
                needed: false,
            });
        }
    }
    Ok(out)
}

/// A bucket at `url`, the environment's key (`Credentials::from_env`), the clock now.
fn bucket(url: &str) -> Result<Bucket> {
    let clock: ngfxe_images_publish::s3::Clock = Box::new(|| unix_now().unwrap_or(0));
    let creds = Credentials::from_env().map_err(anyhow::Error::msg)?;
    Bucket::new(url, &ngfxe_images_publish::s3::region(None), creds, clock).map_err(|e| anyhow::anyhow!("{url}: {e}"))
}

/// The inputs' index after a seed of `rows`: they alone where it was of every listed build (none `named`), else laid
/// over the rows of the index the bucket has (`there`, its bytes), which go on naming the other builds' inputs. One that
/// does not read is an error: written over, the bucket would seem to hold these rows alone.
fn index_after(named: bool, there: Option<&[u8]>, rows: Vec<Entry>) -> Result<Index> {
    let mut all = match there {
        Some(bytes) if named => {
            let text = std::str::from_utf8(bytes).map_err(|e| e.to_string());
            let index = text.and_then(Index::parse).map_err(|e| {
                anyhow::anyhow!("{INPUTS_INDEX} does not read ({e}): nothing written; seed without naming builds")
            })?;
            index.entries().to_vec()
        }
        _ => Vec::new(),
    };
    all.retain(|e| !rows.iter().any(|r| r.root == e.root && r.path == e.path));
    all.extend(rows);
    Ok(Index::new(all))
}

/// `images seed`.
fn seed(root: &Path, url: &str, dry_run: bool, given: &[String]) -> Result<bool> {
    let repo = root.to_path_buf();
    let (index, at) = ngfxe_host::library::load_with(&ngfxe_host::roots::process_env, &repo)
        .map_err(|e| anyhow::anyhow!("the library index: {e}"))?
        .context("no library index here (`ngfxe library index` writes it beside the corpus root, or NGFXE_LIBRARY names one): nothing to seed from")?;
    println!("images seed: the library index {}", at.display());
    let mut wanted: BTreeMap<String, Input0> = BTreeMap::new();
    for b in builds(root, given)? {
        for i in inputs_of(&b)? {
            wanted.entry(i.sha256.to_owned()).or_insert(i);
        }
    }
    let mut rows = Vec::new();
    let mut missing = Vec::new();
    for (sha, i) in &wanted {
        let size = &i.size;
        // where the library holds it, under whichever root: the recipes name the path it gives
        match index.locate(sha) {
            Some(e) => {
                if e.size != *size {
                    bail!(
                        "{}/{}: the index says {} bytes, its pin {size}",
                        e.root.name(),
                        e.path,
                        e.size
                    );
                }
                rows.push(e.clone());
            }
            None if i.needed => missing.push(format!("{} {sha}", i.role)),
            None => println!(
                "images seed: note: a {} ({sha}) is not in this library: the factory decrypts it from its package",
                i.role
            ),
        }
    }
    if !missing.is_empty() {
        bail!(
            "{} input(s) not in this machine's library ({}): index the data roots again (`ngfxe library index`), or \
             add the files",
            missing.len(),
            missing.join(", ")
        );
    }
    let files = if dry_run { None } else { Some(bucket(url)?) };
    // read before the first write, so an index that does not read stops the seed with the bucket as it was
    let had = match &files {
        Some(b) if !given.is_empty() => b.get(INPUTS_INDEX).map_err(|x| anyhow::anyhow!("{x}"))?,
        _ => None,
    };
    let inputs = index_after(!given.is_empty(), had.as_deref(), rows.clone())?;
    let (mut written, mut there) = (0usize, 0usize);
    for e in &rows {
        let key = format!("{INPUTS}/{}/{}", e.root.name(), e.path);
        let dir = ngfxe_host::roots::resolve(e.root.root())
            .map_err(|x| anyhow::anyhow!("the data root {}: {x}", e.root.name()))?
            .with_context(|| format!("the data root {} is not here", e.root.name()))?
            .0;
        let file = dir.join(&e.path);
        let Some(b) = &files else {
            println!("images seed: would write {key} ({} B) from {}", e.size, file.display());
            continue;
        };
        if let Some(h) = b.head(&key).map_err(|x| anyhow::anyhow!("{x}"))? {
            if h.sha256.as_deref() == Some(e.sha256.as_str()) && h.size == e.size {
                there += 1;
                continue;
            }
            bail!(
                "{key}: the bucket holds other bytes there ({} B, SHA-256 {:?}): nothing more written",
                h.size,
                h.sha256
            );
        }
        let bytes = std::fs::read(&file).with_context(|| format!("cannot read {}", file.display()))?;
        let got = ngfxe_digest::sha256_hex(&bytes).to_string();
        if got != e.sha256 {
            bail!(
                "{}: its bytes are SHA-256 {got}, not its pin's {}: nothing more written",
                file.display(),
                e.sha256
            );
        }
        let how = Put {
            content_type: "application/octet-stream",
            cache_control: None,
            if_absent: true,
        };
        match b.put(&key, &bytes, how).map_err(|x| anyhow::anyhow!("{x}"))? {
            Wrote::Written => written += 1,
            Wrote::Exists => there += 1,
        }
        println!("images seed: {key} ({} B)", e.size);
    }
    if let Some(b) = &files {
        let how = Put {
            content_type: "text/tab-separated-values",
            cache_control: Some("no-cache"),
            if_absent: false,
        };
        b.put(INPUTS_INDEX, inputs.text().as_bytes(), how)
            .map_err(|x| anyhow::anyhow!("{x}"))?;
        println!(
            "images seed: ok -- {} input(s) of {} build(s): {written} written, {there} there already; {INPUTS_INDEX} written, {} row(s)",
            rows.len(),
            builds(root, given)?.len(),
            inputs.entries().len()
        );
    } else {
        println!("images seed: dry run -- {} input(s), nothing written", rows.len());
    }
    Ok(true)
}

/// The builds of `listed` the index has no image of — each build's of its pair (`pair`: [`pair_of`]) — or no profile of
/// one that brings one (`brings`: [`brings_profile`]); `present` answers whether an entry exists.
pub(crate) fn due_of(
    listed: &[String],
    pair: &dyn Fn(&str) -> Result<(u32, u32)>,
    brings: &dyn Fn(&str) -> Result<bool>,
    present: &dyn Fn(&str) -> Result<bool>,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for b in listed {
        let (factory, machine) = pair(b)?;
        let id = image_id(b, factory, machine);
        if !present(&index_key(&id))? || (brings(b)? && !present(&profile_index_key(&id))?) {
            out.push(b.clone());
        }
    }
    Ok(out)
}

/// The builds `named` (each a listed one) whose profiles are to be made again while their images stand, each once: one
/// whose images bring none (`brings`) is refused, and one without an image of its pair (`pair`) in the index
/// (`present`), since making it would publish an image.
pub(crate) fn profiles_again_of(
    named: &[String],
    pair: &dyn Fn(&str) -> Result<(u32, u32)>,
    brings: &dyn Fn(&str) -> Result<bool>,
    present: &dyn Fn(&str) -> Result<bool>,
) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for b in named {
        if !brings(b)? {
            bail!("{b}: its images bring no translator's profile");
        }
        let (factory, machine) = pair(b)?;
        let id = image_id(b, factory, machine);
        if !present(&index_key(&id))? {
            bail!("{b}: the index has no image {id}: a run for what is due makes it, with its profile");
        }
        if !out.contains(b) {
            out.push(b.clone());
        }
    }
    Ok(out)
}

/// The builds a list names, apart by spaces or commas.
fn list_of(s: &str) -> Vec<String> {
    s.split([' ', ','])
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `images due`: with `profiles` naming builds, those ([`profiles_again_of`]) instead of the ones due.
fn due(root: &Path, index: &str, profiles: &str, outputs: bool) -> Result<bool> {
    let at = bucket(index)?;
    let named = list_of(profiles);
    if !named.is_empty() {
        let again = profiles_again_of(&builds(root, &named)?, &|b| pair_of(root, b), &brings_profile, &|key| {
            Ok(at.head(key).map_err(|x| anyhow::anyhow!("{x}"))?.is_some())
        })?;
        if outputs {
            println!("builds={}\nonly=profiles", again.join(" "));
        } else {
            println!("{}", again.join("\n"));
            eprintln!(
                "images due: the profiles of {} build(s) again, their images as they are",
                again.len()
            );
        }
        return Ok(true);
    }
    let listed = builds(root, &[])?;
    let due = due_of(&listed, &|b| pair_of(root, b), &brings_profile, &|key| {
        Ok(at.head(key).map_err(|x| anyhow::anyhow!("{x}"))?.is_some())
    })?;
    if outputs {
        println!("builds={}", due.join(" "));
    } else {
        for b in &due {
            println!("{b}");
        }
        eprintln!(
            "images due: {} of {} listed build(s) without an image of this ngfxe (its build's r<N>-m<M>) or the \
             profile it brings",
            due.len(),
            listed.len()
        );
    }
    Ok(true)
}

/// A link of the build server's.
#[derive(serde::Serialize)]
struct Input {
    root: &'static str,
    path: String,
    sha256: String,
    size: u64,
    url: String,
}

/// What the factory stages for this build. Only factory-laid media accompany the main image, and the translator's
/// profile where its images bring one.
fn image_files(build: &str, id: &str) -> Result<Vec<String>> {
    use ngfxe_images::manifest::{file_name, medium_file_name, profile_name, stamp_name};
    let pins = registered(build)?
        .1
        .pins
        .with_context(|| format!("{build}: no build with pins"))?;
    let mut names = vec![file_name(id), stamp_name(id)];
    names.extend(ngfxe_desc::media::laid_on(pins.board).map(|slot| medium_file_name(id, slot)));
    names.extend(brings_profile(build)?.then(|| profile_name(id)));
    Ok(names)
}

/// `images links`.
fn links(root: &Path, a: &BTreeMap<&str, String>) -> Result<bool> {
    let need = |k: &str| a.get(k).cloned().with_context(|| format!("images links: {k}"));
    let (installers, staging, source, out) = (
        need("--installers")?,
        need("--staging")?,
        need("--source")?,
        need("--out")?,
    );
    let expires: u32 = a
        .get("--expires")
        .map_or(Ok(3 * 3600), |s| s.parse())
        .context("--expires: seconds")?;
    let builds = builds(root, &list_of(&need("--builds")?))?;
    let inst = bucket(&installers)?;
    let text = inst
        .get(INPUTS_INDEX)
        .map_err(|x| anyhow::anyhow!("{x}"))?
        .with_context(|| format!("{installers}: no {INPUTS_INDEX}: the installers were never seeded"))?;
    let index = Index::parse(&String::from_utf8_lossy(&text)).map_err(|e| anyhow::anyhow!("{INPUTS_INDEX}: {e}"))?;
    let mut inputs = Vec::new();
    let mut seen = BTreeSet::new();
    for b in &builds {
        for i in inputs_of(b)? {
            if !seen.insert(i.sha256) {
                continue;
            }
            let Some(e) = index.locate(i.sha256) else {
                if i.needed {
                    bail!(
                        "{b}: its {} {} is not in the installers' bucket: seed it again",
                        i.role,
                        i.sha256
                    );
                }
                continue;
            };
            let e: &Entry = e;
            inputs.push(Input {
                root: e.root.name(),
                path: e.path.clone(),
                sha256: e.sha256.clone(),
                size: e.size,
                url: inst.presigned("GET", &format!("{INPUTS}/{}/{}", e.root.name(), e.path), expires),
            });
        }
    }
    let stage = bucket(&staging)?;
    let mut puts = BTreeMap::new();
    let mut images = BTreeMap::new();
    for b in &builds {
        let (r, m) = pair_of(root, b)?;
        let id = image_id(b, r, m);
        images.insert(b.clone(), id.clone());
        for name in image_files(b, &id)? {
            puts.insert(name.clone(), stage.presigned("PUT", &name, expires));
        }
    }
    for name in ["manifest.json", "ngfxe", "build.log", "done.json"] {
        puts.insert(name.to_owned(), stage.presigned("PUT", name, expires));
    }
    let doc = serde_json::json!({
        "schema": LINKS_SCHEMA,
        "builds": builds,
        "images": images,
        "source": stage.presigned("GET", &source, expires),
        "inputs": inputs,
        "put": puts,
    });
    std::fs::write(&out, serde_json::to_vec_pretty(&doc)?).with_context(|| format!("cannot write {out}"))?;
    println!(
        "images links: {} build(s), {} input(s), {} upload(s), for {expires} s, in {out} (bearer credentials: never print it)",
        builds.len(),
        inputs.len(),
        puts.len()
    );
    Ok(true)
}

/// An environment's catalogue from its listed builds' entries: each build's image of its pair `(r, m)`
/// (`pair`: [`pair_of`]), else the newest of revision `r` that `entry` finds by its id; with the listing's notes. The
/// builds that have none.
pub(crate) fn catalogue_of(
    listed: &[(String, String)],
    pair: &dyn Fn(&str) -> Result<(u32, u32)>,
    entry: &dyn Fn(&str) -> Result<Option<Image>>,
    made: &str,
) -> Result<(Manifest, Vec<String>)> {
    let mut man = Manifest::new(
        made,
        Producer {
            name: "ngfxe".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        },
    );
    let mut none = Vec::new();
    for (build, notes) in listed {
        let (r, m) = pair(build)?;
        let mut found = None;
        for mm in (1..=m).rev() {
            if let Some(img) = entry(&image_id(build, r, mm))? {
                found = Some(img);
                break;
            }
        }
        match found {
            Some(mut img) => {
                img.notes = notes.clone();
                man.upsert(img);
            }
            None => none.push(build.clone()),
        }
    }
    man.check().map_err(|e| anyhow::anyhow!("the catalogue: {e:?}"))?;
    Ok((man, none))
}

/// The profile of `img` its entry `there` in the index gives: of an image of a lay of its own, where the entry reads
/// and checks. It is worth speed alone, so one that doesn't is left out and never ends the catalogue.
fn profile_in(img: &Image, there: Option<&[u8]>) -> Option<Profile> {
    let p: Profile = serde_json::from_slice(there.filter(|_| img.of_own_lay())?).ok()?;
    p.check().is_ok().then_some(p)
}

/// ngfxe's registry's own words: its name per environment, who publishes it, its terms and its takedown (the
/// repository's *Takedown request* form).
fn ngfxe_index(
    env: &str,
    man: &Manifest,
    made: &str,
    sequence: u64,
    key: &ngfxe_signing::PublicKey,
) -> ngfxe_registry::Index {
    let name = if env == "prod" {
        "ngfxe's registry"
    } else {
        "ngfxe's registry (dev)"
    };
    let mut i = ngfxe_registry::Index::new(name, made, sequence);
    i.description = "Flash images made by ngfxe's factory, for the phones ngfxe runs.".to_owned();
    i.publisher = Some(ngfxe_registry::Publisher {
        name: "ngfxe".to_owned(),
        url: "https://ngfxe.com".to_owned(),
    });
    i.homepage = "https://ngfxe.com".to_owned();
    i.terms = "https://github.com/defteame/ngfxe/blob/main/SECURITY.md#takedown-requests".to_owned();
    i.takedown = "https://github.com/defteame/ngfxe/issues/new?template=takedown.yml".to_owned();
    i.producer = Some(man.producer.clone());
    i.signing = Some(ngfxe_registry::Signing {
        scheme: "ed25519".to_owned(),
        key: key.hex(),
    });
    for img in man.images.iter().filter(|img| !img.of_own_lay()) {
        i.upsert(ngfxe_images::listing::entry_of(img, made));
    }
    i
}

/// The signed registry and the immutable part its index covers, when it has images of a lay of its own.
struct Offer {
    index: String,
    signature: String,
    part: Option<(ngfxe_registry::PartRef, String)>,
}

fn signed_index(env: &str, man: &Manifest, made: &str, sequence: u64, seed: &ngfxe_signing::Seed) -> Offer {
    let mut i = ngfxe_index(env, man, made, sequence, &seed.public());
    let entries: Vec<_> = man
        .images
        .iter()
        .filter(|img| img.of_own_lay())
        .map(|img| ngfxe_images::listing::entry_of(img, made))
        .collect();
    let part = ngfxe_images::listing::media_part(&entries);
    if let Some((p, _)) = &part {
        i.parts.push(p.clone());
    }
    let index = i.to_json();
    let signature = seed.sign(index.as_bytes()).to_json();
    Offer { index, signature, part }
}

/// The registry's index's name in the files' bucket, per environment (its signature: the same with `.sig`).
pub(crate) fn index_name(env: &str) -> &'static str {
    if env == "prod" {
        "registry.json"
    } else {
        "registry-dev.json"
    }
}

/// The environment's pointer's name in the files' bucket: the catalogue's live copy, which the app's Worker answers at
/// `/images/manifest.json`.
pub(crate) fn pointer_name(env: &str) -> &'static str {
    if env == "prod" {
        "manifest.json"
    } else {
        "manifest-dev.json"
    }
}

/// The name of the offer's copy written once, by its SHA-256.
pub(crate) fn offer_name(sha256: &str) -> String {
    format!("offer-{sha256}.json")
}

/// The name such a copy was written under before [`offer_name`] (`catalogue-<sha256>.json`): the files' bucket keeps
/// those copies, and the app's Worker answers them as it answers the new ones.
pub(crate) fn former_offer_name(sha256: &str) -> String {
    format!("catalogue-{sha256}.json")
}

/// `images catalogue`.
fn catalogue(root: &Path, env: &str, files: &str, index: &str, dry_run: bool) -> Result<bool> {
    if !crate::checks::listings::ENVIRONMENTS.contains(&env) {
        bail!("--env {env}: dev or prod");
    }
    let text = std::fs::read_to_string(root.join(crate::checks::listings::LISTINGS))?;
    let l = Listings::parse(&text).map_err(|e| anyhow::anyhow!("{}: {e}", crate::checks::listings::LISTINGS))?;
    let listed: Vec<(String, String)> = l.listed(env).map(|(id, x)| (id.to_owned(), x.notes.clone())).collect();
    let at = bucket(index)?;
    let read = |key: &str| at.get(key).map_err(|x| anyhow::anyhow!("{x}"));
    let entry = |id: &str| -> Result<Option<Image>> {
        let key = index_key(id);
        let Some(bytes) = read(&key)? else { return Ok(None) };
        let mut img: Image = serde_json::from_slice(&bytes).with_context(|| format!("the index entry {key}"))?;
        img.profile = profile_in(&img, read(&profile_index_key(id))?.as_deref());
        Ok(Some(img))
    };
    let now = unix_now().unwrap_or(0);
    let made = Utc(now).to_string();
    let (man, none) = catalogue_of(&listed, &|b| pair_of(root, b), &entry, &made)?;
    for b in &none {
        println!("images catalogue: warning: {b} has no image yet (the images workflow makes it): not listed");
    }
    for img in man.images.iter().filter(|i| i.profile.is_none()) {
        if brings_profile(&img.build)? {
            println!(
                "images catalogue: warning: {} is listed without a translator's profile: the index has none that reads",
                img.id
            );
        }
    }
    let legacy = man.images.iter().filter(|i| !i.of_own_lay()).count();
    let json = man.to_json();
    let sha = ngfxe_digest::sha256_hex(json.as_bytes()).to_string();
    let name = offer_name(&sha);
    let pointer = pointer_name(env);
    let index_at = index_name(env);
    let sig_at = format!("{index_at}{}", ngfxe_signing::SUFFIX);
    if dry_run {
        println!(
            "images catalogue: {env}: would write {name} ({} image(s)), {pointer}, {index_at} and {sig_at}",
            legacy
        );
        return Ok(true);
    }
    let out = bucket(files)?;
    let immutable = Put {
        content_type: "application/json",
        cache_control: Some(ngfxe_images_publish::objects::IMMUTABLE),
        if_absent: true,
    };
    out.put(&name, json.as_bytes(), immutable)
        .map_err(|x| anyhow::anyhow!("{x}"))?;
    let live = Put {
        content_type: "application/json",
        cache_control: Some("no-cache"),
        if_absent: false,
    };
    out.put(pointer, json.as_bytes(), live)
        .map_err(|x| anyhow::anyhow!("{x}"))?;
    println!(
        "images catalogue: {env}: {name} ({} image(s)), {pointer} its copy",
        legacy
    );
    // the registry's index, signed: the key from the workflow's secret, never a flag; never printed
    let Some(key) = std::env::var(crate::ship::registry::SECRET)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    else {
        bail!(
            "images catalogue: {env}: {} is not set, so {index_at} was not written (the index is signed by the \
             publishing workflow: ngfxe's key is filed in its environments by its hosting, a \
             fork's set up by `cargo xtask registry keys --repo ACCOUNT/NAME`)",
            crate::ship::registry::SECRET
        );
    };
    let seed = ngfxe_signing::Seed::parse(&key).map_err(|_| {
        anyhow::anyhow!(
            "images catalogue: {}: not a key (64 lower-case hex digits)",
            crate::ship::registry::SECRET
        )
    })?;
    let Offer {
        index,
        signature: sig,
        part,
    } = signed_index(env, &man, &made, now, &seed);
    drop(seed);
    if let Some((p, body)) = part {
        let wrote = out
            .put(&p.url, body.as_bytes(), immutable)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if wrote == Wrote::Exists
            && out.get(&p.url).map_err(|e| anyhow::anyhow!("{e}"))?.as_deref() != Some(body.as_bytes())
        {
            bail!("{}: the registry part already there holds other bytes", p.url);
        }
    }
    out.put(index_at, index.as_bytes(), live)
        .map_err(|x| anyhow::anyhow!("{x}"))?;
    out.put(&sig_at, sig.as_bytes(), live)
        .map_err(|x| anyhow::anyhow!("{x}"))?;
    println!("images catalogue: {env}: {index_at} (sequence {now}) and {sig_at}, signed");
    Ok(true)
}

/// `cargo xtask images seed|due|links|catalogue …`; `None` for another subcommand.
pub(crate) fn run(root: &Path, args: &[String]) -> Option<Result<bool>> {
    let (c, rest) = args.split_first()?;
    let mut named: BTreeMap<&str, String> = BTreeMap::new();
    let mut flags = BTreeSet::new();
    let mut plain = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let a = rest[i].as_str();
        if matches!(a, "--dry-run" | "--outputs") {
            flags.insert(a);
            i += 1;
        } else if a.starts_with("--") {
            named.insert(a, rest.get(i + 1).cloned().unwrap_or_default());
            i += 2;
        } else {
            plain.push(rest[i].clone());
            i += 1;
        }
    }
    let get = |k: &str| named.get(k).cloned();
    Some(match c.as_str() {
        "seed" => match get("--s3") {
            Some(url) => seed(root, &url, flags.contains("--dry-run"), &plain),
            None => Err(anyhow::anyhow!(
                "usage: cargo xtask images seed --s3 URL [--dry-run] [BUILD…]"
            )),
        },
        "due" => match get("--index") {
            Some(url) => {
                let profiles = get("--profiles").unwrap_or_default();
                due(root, &url, &profiles, flags.contains("--outputs"))
            }
            None => Err(anyhow::anyhow!(
                "usage: cargo xtask images due --index URL [--profiles LIST] [--outputs]"
            )),
        },
        "links" => links(root, &named),
        "catalogue" => match (get("--env"), get("--files"), get("--index")) {
            (Some(env), Some(files), Some(index)) => catalogue(root, &env, &files, &index, flags.contains("--dry-run")),
            _ => Err(anyhow::anyhow!(
                "usage: cargo xtask images catalogue --env dev|prod --files URL --index URL [--dry-run]"
            )),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_host::library::LibraryRoot;
    use ngfxe_testkit::scratch::TempDir;

    fn soc_of(die: &str) -> ngfxe_desc::SocKind {
        let (_, build) = IMAGE_CATALOGUE
            .build(ngfxe_catalogue::ids::read_die_id(die).build)
            .unwrap();
        build.pins.unwrap().board.nodes[0].silicon.soc
    }

    fn is_tiku(die: &str) -> bool {
        soc_of(die) == ngfxe_desc::SocKind::Tiku
    }

    /// Whether its board has an application engine beside its modem.
    fn has_engine(die: &str) -> bool {
        let board = registered(die).unwrap().1.pins.unwrap().board;
        board.nodes.iter().any(|n| n.silicon.soc == ngfxe_desc::SocKind::Omap1)
    }

    #[test]
    fn a_tiku_image_is_offered_on_dev_and_on_prod() {
        let root = crate::util::tree::repo_root();
        let file = root.join(crate::checks::listings::LISTINGS);
        let listings = Listings::parse(&std::fs::read_to_string(file).unwrap()).unwrap();
        for env in ["dev", "prod"] {
            assert!(listings.listed(env).any(|(name, _)| is_tiku(name)), "{env}");
        }
    }

    #[test]
    fn the_registry_index_is_the_catalogues_images_signed() {
        let example =
            std::fs::read_to_string(crate::util::tree::repo_root().join(crate::ship::registry::EXAMPLE)).unwrap();
        let l = ngfxe_images::listing::read(example.as_bytes(), ngfxe_images::listing::Reads::ONE).unwrap();
        let seed = ngfxe_signing::Seed::from_bytes([9; 32]);
        let Offer {
            index,
            signature: sig,
            part,
        } = signed_index("prod", &l.manifest, "2026-11-04T09:00:00Z", 1_793_793_600, &seed);
        assert!(part.is_none());
        let read = ngfxe_images::listing::read(index.as_bytes(), ngfxe_images::listing::Reads::ONE).unwrap();
        assert!(read.skipped.is_empty(), "{:?}", read.skipped);
        assert_eq!(read.manifest.images, l.manifest.images);
        let i = read.index.unwrap();
        assert_eq!((i.name.as_str(), i.sequence), ("ngfxe's registry", 1_793_793_600));
        assert_eq!(ngfxe_registry::signed::first_key(&i), Some(seed.public()));
        let v = ngfxe_registry::signed::check(
            index.as_bytes(),
            &i,
            Some(sig.as_bytes()),
            ngfxe_registry::signed::Trust {
                keys: &[seed.public()],
                required: true,
                last: Some(1_793_793_599),
            },
        );
        assert_eq!(v, Ok(ngfxe_registry::signed::Verdict::Signed(seed.public())));
        assert_eq!(
            (index_name("prod"), index_name("dev")),
            ("registry.json", "registry-dev.json")
        );
    }

    #[test]
    fn the_signed_offer_covers_the_media_part_and_the_legacy_list_omits_it() {
        use ngfxe_images::listing::{self, Reads};
        use ngfxe_images::offer::{Lay, This};
        let example = std::fs::read(crate::util::tree::repo_root().join(crate::ship::registry::EXAMPLE)).unwrap();
        let mut man = listing::read(&example, Reads::ONE).unwrap().manifest;
        let original = man.to_json();
        let mut two = man.images[0].clone();
        two.id = "test-r3-m2".to_owned();
        two.build = "test".to_owned();
        two.machine_behaviour = 2;
        two.procedure = "test-lay".to_owned();
        two.media.push(ngfxe_images::manifest::Medium {
            name: "final.nand".to_owned(),
            image: two.image.clone(),
            file: ngfxe_images::manifest::Remote {
                url: "test.nand.gz".to_owned(),
                ..two.file.clone()
            },
        });
        man.upsert(two.clone());
        // a die of one medium of a lay of its own: in the part too, never in the list
        let mut own = man.images[0].clone();
        own.id = "own-r3-m2".to_owned();
        own.build = "own".to_owned();
        own.machine_behaviour = 2;
        own.procedure = "test-lay".to_owned();
        man.upsert(own.clone());
        assert_eq!(man.to_json(), original);
        let seed = ngfxe_signing::Seed::from_bytes([9; 32]);
        let offer = signed_index("dev", &man, &man.made, 1_793_793_600, &seed);
        let (part, body) = offer.part.unwrap();
        let lays = [Lay {
            procedure: two.procedure.clone(),
            by: This {
                factory: 3,
                machine_behaviour: 2,
            },
        }];
        let reads = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let mut l = listing::read(offer.index.as_bytes(), reads).unwrap();
        assert_eq!(l.manifest.to_json(), original);
        assert!(l.parts(Reads::ONE).is_empty());
        assert_eq!(l.parts(reads).as_slice(), std::slice::from_ref(&part));
        let trust = ngfxe_registry::signed::Trust {
            keys: &[seed.public()],
            required: true,
            last: None,
        };
        assert!(
            ngfxe_registry::signed::check(
                offer.index.as_bytes(),
                l.index.as_ref().unwrap(),
                Some(offer.signature.as_bytes()),
                trust
            )
            .is_ok()
        );
        assert!(listing::add_part(&mut l, &part, b"changed", reads).is_err());
        listing::add_part(&mut l, &part, body.as_bytes(), reads).unwrap();
        assert!(l.skipped.is_empty(), "{:?}", l.skipped);
        assert_eq!(l.manifest.find(&two.id), Some(&two));
        assert_eq!(l.manifest.find(&own.id), Some(&own));
    }

    #[test]
    fn the_links_name_only_the_media_the_factory_lays() {
        let root = crate::util::tree::repo_root();
        for b in builds(&root, &[]).unwrap() {
            let names = image_files(&b, "img").unwrap();
            let mut want = vec!["img.nor.gz", "img.stamp.json"];
            if is_tiku(&b) || has_engine(&b) {
                want.push("img.nand.gz");
            }
            if soc_of(&b) == ngfxe_desc::SocKind::Wd2 || has_engine(&b) {
                want.push("img.xlp.gz");
            }
            assert_eq!(names, want, "{b}");
        }
    }

    #[test]
    fn the_trees_numbers_are_read() {
        let root = crate::util::tree::repo_root();
        for line in ["upp", "tiku", "wd2", "omap1"] {
            assert!(line_behaviour(&root, line).unwrap() > 0, "{line}");
        }
        assert!(line_behaviour(&root, "rap").is_err(), "no node crate of the line yet");
        for p in ngfxe_emu_proto::OF_FACTORY_REV {
            assert_eq!(revision_of_record(p).unwrap(), ngfxe_emu_proto::FACTORY_REV, "{p}");
        }
        assert!(revision_of_record("dct4-tiku").unwrap() > 0);
        assert!(revision_of_record("dct4-wd2").unwrap() > 0);
        assert!(revision_of_record("no-such-lay").is_err());
        // every listed build has its pair, of the boards of record's line
        let pair_at = |p: &str, line: &str| (revision_of_record(p).unwrap(), line_behaviour(&root, line).unwrap());
        for b in builds(&root, &[]).unwrap() {
            let expected = match soc_of(&b) {
                _ if has_engine(&b) => {
                    let (revision, modem) = pair_at("dct4-ape", "upp");
                    (revision, modem + line_behaviour(&root, "omap1").unwrap())
                }
                ngfxe_desc::SocKind::Tiku => pair_at("dct4-tiku", "tiku"),
                ngfxe_desc::SocKind::Wd2 => pair_at("dct4-wd2", "wd2"),
                _ => (ngfxe_emu_proto::FACTORY_REV, line_behaviour(&root, "upp").unwrap()),
            };
            assert_eq!(pair_of(&root, &b).unwrap(), expected, "{b}");
        }
    }

    /// A board of two lines has the sum of their numbers, in either order and once for a line that is there twice.
    #[test]
    fn a_board_of_two_lines_has_the_sum_of_their_numbers() {
        use ngfxe_desc::SocKind::{Omap1, Upp};
        let root = crate::util::tree::repo_root();
        let one = |line: &str| line_behaviour(&root, line).unwrap();
        assert_eq!(board_behaviour(&root, [Upp]).unwrap(), one("upp"));
        for socs in [&[Upp, Omap1][..], &[Omap1, Upp], &[Upp, Omap1, Upp]] {
            let sum = board_behaviour(&root, socs.iter().copied()).unwrap();
            assert_eq!(sum, one("upp") + one("omap1"), "{socs:?}");
        }
        assert!(board_behaviour(&root, []).is_err(), "no node");
    }

    #[test]
    fn a_listed_builds_inputs_are_its_pins() {
        let root = crate::util::tree::repo_root();
        for b in builds(&root, &[]).unwrap() {
            let i = inputs_of(&b).unwrap();
            assert_eq!((i[0].role, i[0].needed), ("package", true), "{b}: its package first");
            assert!(i.iter().all(|x| x.sha256.len() == 64 && x.size > 0), "{b}");
        }
        assert!(inputs_of("zz99-0101").is_err());
    }

    /// A build whose flash loader comes from another phone's package needs that package too, once, whichever of those that
    /// hold it is asked for first.
    #[test]
    fn a_builds_inputs_have_its_flash_loaders_package() {
        let mut found = 0;
        for (p, b) in IMAGE_CATALOGUE.builds() {
            let loader = p.package_of(b).and_then(|(_, r)| r.loader.as_ref()?.value());
            let (Some(l), Some(pins)) = (loader, b.pins) else {
                continue;
            };
            if l.packages[0].digest == pins.package.digest {
                continue;
            }
            found += 1;
            let inputs = inputs_of(b.id).unwrap();
            let of_loader: Vec<&Input0> = inputs.iter().filter(|i| i.role == "flash loader's package").collect();
            assert_eq!(of_loader.len(), 1, "{}", b.id);
            assert_eq!(of_loader[0].sha256, l.packages[0].digest.sha256, "{}", b.id);
        }
        assert!(found > 0, "a build whose loader is another phone's");
    }

    #[test]
    fn a_seed_of_named_builds_keeps_the_others_rows() {
        let row = |path: &str, sha: char| Entry {
            root: LibraryRoot::Firmwares,
            path: path.to_owned(),
            size: 7,
            modified: 1_700_000_000,
            sha256: sha.to_string().repeat(64),
        };
        let paths = |i: &Index| -> Vec<String> { i.entries().iter().map(|e| e.path.clone()).collect() };
        let there = Index::new(vec![row("a.exe", 'a'), row("b.exe", 'b')]).text();
        let there = Some(there.as_bytes());
        // a named build's rows join those there, the one it has already once, and all of them are found
        let after = index_after(true, there, vec![row("b.exe", 'b'), row("c.exe", 'c')]).unwrap();
        assert_eq!(paths(&after), ["a.exe", "b.exe", "c.exe"]);
        for sha in ['a', 'b', 'c'] {
            assert!(after.locate(&sha.to_string().repeat(64)).is_some(), "{sha}");
        }
        assert_eq!(Index::parse(&after.text()).unwrap().text(), after.text());
        // a seed of every listed build writes its own rows alone; a bucket without an index has none to keep
        assert_eq!(
            paths(&index_after(false, there, vec![row("c.exe", 'c')]).unwrap()),
            ["c.exe"]
        );
        assert_eq!(
            paths(&index_after(true, None, vec![row("c.exe", 'c')]).unwrap()),
            ["c.exe"]
        );
        // an index that does not read is never written over
        for bad in [&b"not an index"[..], &[0xff, 0xfe][..], &b""[..]] {
            let e = index_after(true, Some(bad), vec![row("c.exe", 'c')])
                .unwrap_err()
                .to_string();
            assert!(e.contains("does not read") && e.contains("nothing written"), "{e}");
        }
    }

    #[test]
    fn a_build_is_due_without_this_trees_image() {
        let listed = vec!["a-1".to_owned(), "b-2".to_owned()];
        let have = |key: &str| Ok(key == "a-1-r3-m17.json");
        let none = |_: &str| Ok(false);
        assert_eq!(due_of(&listed, &|_| Ok((3, 17)), &none, &have).unwrap(), ["b-2"]);
        assert_eq!(
            due_of(&listed, &|_| Ok((3, 18)), &none, &have).unwrap(),
            ["a-1", "b-2"],
            "the behaviour moved"
        );
        // an image that brings a profile is due until the index has both
        let brings = |b: &str| Ok(b == "a-1");
        assert_eq!(
            due_of(&listed, &|_| Ok((3, 17)), &brings, &have).unwrap(),
            ["a-1", "b-2"]
        );
        let both = |key: &str| Ok(key.starts_with("a-1-r3-m17."));
        assert_eq!(due_of(&listed, &|_| Ok((3, 17)), &brings, &both).unwrap(), ["b-2"]);
    }

    /// Profiles are made again only of builds that bring one and whose image of this tree stands, in the order named,
    /// each once.
    #[test]
    fn a_profile_is_made_again_only_where_its_image_stands() {
        let named = |l: &str| list_of(l);
        let have = |key: &str| Ok(["a-1-r3-m17.json", "b-2-r3-m17.json", "c-3-r3-m16.json"].contains(&key));
        let brings = |b: &str| Ok(b != "b-2");
        let again = |l: &str| profiles_again_of(&named(l), &|_| Ok((3, 17)), &brings, &have);
        assert_eq!(again("a-1").unwrap(), ["a-1"]);
        assert_eq!(again(" a-1, a-1 ").unwrap(), ["a-1"], "named twice");
        let why = |l: &str| again(l).unwrap_err().to_string();
        assert!(why("a-1 b-2").contains("b-2: its images bring no translator's profile"));
        let e = why("a-1 c-3");
        assert!(
            e.contains("the index has no image c-3-r3-m17"),
            "an older number's image is not this tree's: {e}"
        );
        assert!(named(" , ").is_empty());
        // a build that is not listed is refused before anything is asked for
        let root = crate::util::tree::repo_root();
        assert!(builds(&root, &named("zz99-0100")).is_err());
    }

    /// The index's entry for a profile is taken for an image of a lay of its own, and the signed index's part then names
    /// the file; one that doesn't read or check costs the image nothing.
    #[test]
    fn a_profile_in_the_index_is_listed_with_its_image() {
        use ngfxe_images::listing::{self, Reads};
        use ngfxe_images::offer::{Lay, This};
        let example = std::fs::read(crate::util::tree::repo_root().join(crate::ship::registry::EXAMPLE)).unwrap();
        let mut man = listing::read(&example, Reads::ONE).unwrap().manifest;
        let plain = man.images[0].clone();
        let mut own = plain.clone();
        (own.id, own.build, own.procedure) = ("own-r3-m2".to_owned(), "own".to_owned(), "test-lay".to_owned());
        own.machine_behaviour = 2;
        let list = [7u8; 300];
        let mut named = own.clone();
        ngfxe_images_publish::publish::add_profile(&mut named, &list).unwrap();
        let entry = ngfxe_images_publish::objects::indexed_profile(named.profile.as_ref().unwrap());
        let json = serde_json::to_vec(&entry).unwrap();
        assert_eq!(profile_in(&own, Some(&json)), Some(entry.clone()));
        assert_eq!(
            profile_in(&plain, Some(&json)),
            None,
            "the list of the one pair names none"
        );
        let mut long = entry.clone();
        long.image.size = ngfxe_images::manifest::PROFILE_MAX + 1;
        for bad in [None, Some(&b"{"[..]), Some(&serde_json::to_vec(&long).unwrap()[..])] {
            assert_eq!(profile_in(&own, bad), None);
        }
        own.profile = Some(entry);
        man.upsert(own.clone());
        let offer = signed_index("dev", &man, &man.made, 1, &ngfxe_signing::Seed::from_bytes([9; 32]));
        let (part, body) = offer.part.unwrap();
        let lays = [Lay {
            procedure: own.procedure.clone(),
            by: This {
                factory: own.factory,
                machine_behaviour: 2,
            },
        }];
        let reads = Reads {
            lays: &lays,
            ..Reads::ONE
        };
        let mut l = listing::read(offer.index.as_bytes(), reads).unwrap();
        listing::add_part(&mut l, &part, body.as_bytes(), reads).unwrap();
        assert_eq!(l.manifest.find(&own.id), Some(&own));
        assert!(!man.to_json().contains(".xlp.gz") && !offer.index.contains(".xlp.gz"));
    }

    /// With every listed image in the index, raising the TIKU behaviour number changes only that line's
    /// image ids. Only those images are due again.
    #[test]
    fn moving_one_lines_number_makes_its_builds_due_alone() {
        let root = crate::util::tree::repo_root();
        let listed = builds(&root, &[]).unwrap();
        let tiku: Vec<_> = listed.iter().filter(|b| is_tiku(b)).cloned().collect();
        assert!(!tiku.is_empty() && tiku.len() < listed.len());
        let ids = |at: &Path| -> BTreeMap<String, String> {
            listed
                .iter()
                .map(|b| {
                    let (r, m) = pair_of(at, b).unwrap();
                    (b.clone(), image_id(b, r, m))
                })
                .collect()
        };
        let index: BTreeSet<String> = ids(&root).values().map(|id| format!("{id}.json")).collect();
        let present = |key: &str| Ok(index.contains(key));
        let none = |_: &str| Ok(false);
        assert!(
            due_of(&listed, &|b| pair_of(&root, b), &none, &present)
                .unwrap()
                .is_empty()
        );
        // the tree with the TIKU node crate's number moved: its lib.rs and each other line's
        let scratch = TempDir::new("xtask-due").unwrap();
        let moved = scratch.path();
        for line in ["upp", "tiku", "wd2", "omap1"] {
            let file = node_lib(line);
            let mut text = std::fs::read_to_string(root.join(&file)).unwrap();
            if line == "tiku" {
                let n = line_behaviour(&root, "tiku").unwrap();
                text = text.replace(
                    &format!("pub const BEHAVIOUR: u32 = {n};"),
                    &format!("pub const BEHAVIOUR: u32 = {};", n + 1),
                );
            }
            std::fs::create_dir_all(moved.join(&file).parent().unwrap()).unwrap();
            std::fs::write(moved.join(&file), text).unwrap();
        }
        let due = due_of(&listed, &|b| pair_of(moved, b), &none, &present).unwrap();
        let (before, after) = (ids(&root), ids(moved));
        assert_eq!(due, tiku, "only the TIKU builds are due");
        for b in &listed {
            if is_tiku(b) {
                assert_ne!(before[b], after[b], "{b}: its image id changed");
            } else {
                assert_eq!(before[b], after[b], "{b}: its image id unchanged");
            }
        }
    }
}
