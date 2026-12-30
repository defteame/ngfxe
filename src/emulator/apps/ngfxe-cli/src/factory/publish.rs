// SPDX-License-Identifier: MPL-2.0

//! `ngfxe factory publish --out DIR [BUILD…]`: the cache's flash images made ready for a registry: per image its gzip
//! member and factory stamp, and `manifest.json` (`ngfxe.images/1`, `ngfxe_images::manifest`), in a folder to upload as
//! it is. `ngfxe images fetch` (on any machine) puts each image where the factory would have put it. With `--s3` and
//! `--index` ([`objects`](super::objects)) the images go straight to an object store; `--upload LINKS` after
//! `--out DIR` sends the folder through presigned links.
//!
//! - Each build's image of this ngfxe (this factory revision and machine behaviour) comes from the cache when its key
//!   matches, else is built (`ngfxe factory build`'s `ensure`, `--jobs` at a time). Without the inputs (or with
//!   `--no-build`) the cached image is published when its stamp is this ngfxe's and its bytes match the stamp; a build
//!   with none is skipped.
//! - A bring-up image laid with nothing booted is never published: an image whose stamp marks it one and records no
//!   factory state, first boot nor first start (the TIKU procedure's first revision's lay) fails ([`bringup_refusal`]).
//!   One whose phone was booted (the WD2 procedure's, `ngfxe_emu_factory::procedure::dct4_wd2`) is published, its stamp
//!   saying what its lay leaves out.
//! - A die laid by a procedure with a pair of its own ([`own_lay`]: the TIKU and WD2 procedures'), or one with other
//!   media, goes into its own registry part (flash-image/2) with its lay and those media, never into `manifest.json`. A
//!   folder can be staged through links when its media match the board. Direct publication from cache to the store
//!   still takes a die judged by the one pair, of one medium, alone.
//! - The translator's profile beside such a die goes with it where its procedure's images bring one
//!   (`ngfxe_emu_proto::factory::brings_profile`), as a file its entry marks optional. Where the cache has none that
//!   checks, a session of the finished die makes it (`ngfxe_emu_factory::profile`; not with `--no-build`), of a die
//!   that can't be built here too. An image without one is published all the same, and its line says so; with
//!   `--require-profile` it fails instead, and nothing is sent.
//! - The facts each entry shows come from the machine's own identification of the image (`ngfxe identify`'s: the
//!   identity block's product, version and date; the catalogue's board, HWID and marketing name), never from a table.
//! - The folder is added to (one entry per id, replaced when published again) and never inside a git work tree.
//!
//! Exit 0 when every build asked for was published (or found the same), 1 when one failed, 77 when none could be for
//! want of an input, 3 when the folder is refused, 2 for a usage error (no key in the environment, a URL that names no
//! store, an unknown build, an image without a product file).

use std::path::Path;
use std::time::Instant;

use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_emu_factory::{BuildRecipe, FactoryError, Stamp};
use ngfxe_emu_session::open::entry_only;
use ngfxe_host::console::{Console, To};
use ngfxe_images::manifest::Producer;
use ngfxe_images::offer::size_text;
use ngfxe_images_publish::publish::{Facts, Others, Publisher};
use ngfxe_images_publish::s3::Bucket;
use serde_json::{Value, json};

use super::objects::Stored;
use crate::exit;
use crate::factory::{self, Resolved, Roots};

/// The facts an entry shows of the die of `build` (module docs): what the machine makes of it, identified as `ngfxe
/// identify --json` does — its identity block's product, version and date; the board the catalogue resolves it to, its
/// title and HWID (`first`, or `first..last`, where the catalogue knows it); the product's marketing name (the
/// designator when it has none) — with the factory revision and machine behaviour it was made by and when it was
/// `made`.
///
/// # Errors
/// The die has no identity block, does not decode, or resolves to no board.
pub(crate) fn describe(
    die: &[u8],
    name: &str,
    build: &str,
    factory: u32,
    machine: u32,
    made: String,
) -> Result<Facts, String> {
    let e = entry_only(name, &Ok(die.to_vec()), true);
    let id = e.identity.ok_or("the die carries no identity block")?;
    if e.entry.is_none() {
        return Err("the die does not decode as an MCU image".to_owned());
    }
    let fi = FirmwareIdentity {
        product: Some(id.product.as_str()),
        version: Some(id.version.as_str()),
        product_type: None,
        key: None,
    };
    let m = ngfxe_catalogue::resolve(&fi, None).map_err(|r| r.why)?;
    let model = m
        .product
        .and_then(|p| p.names.first().copied())
        .map_or_else(|| id.product.clone(), str::to_owned);
    let hwid = m.board.hwid.value().map(|h| h.to_string());
    Ok(Facts {
        build: build.to_owned(),
        product: id.product,
        model,
        firmware: id.version,
        firmware_date: id.date,
        board: m.board.id.to_owned(),
        board_title: m.board.title.to_owned(),
        hwid,
        factory,
        machine_behaviour: machine,
        made,
    })
}

/// A die to publish: its bytes, its other media beside it (each file's name and bytes), the translator's profile its
/// image brings, its stamp's bytes and the stamp, and whether it was built now.
struct Die {
    die: Vec<u8>,
    media: Vec<(String, Vec<u8>)>,
    profile: Option<Vec<u8>>,
    stamp_bytes: Vec<u8>,
    stamp: Stamp,
    built: bool,
}

/// The cache's die of `recipe`, when it is this ngfxe's (its stamp's factory revision and machine behaviour are its
/// build's, `ngfxe_emu_factory::pair_of`: its procedure's revision of record, its board's number) and its bytes are its
/// stamp's.
fn cached(r: &Resolved, recipe: &BuildRecipe) -> Result<Die, String> {
    let stamp_path = ngfxe_host::files::under(&r.dies, &ngfxe_emu_factory::stamp_path(&recipe.build));
    let die_path = ngfxe_host::files::under(&r.dies, &ngfxe_emu_factory::die_path(&recipe.build));
    let stamp_bytes = std::fs::read(&stamp_path).map_err(|_| "no die in the cache".to_owned())?;
    let stamp = Stamp::from_json(&stamp_bytes).ok_or("the cache's stamp is not one this ngfxe reads")?;
    let (factory, machine) = ngfxe_emu_factory::pair_of(recipe)
        .ok_or("this ngfxe makes no die of this build (its procedure or its board's line is not in this build)")?;
    if (stamp.key.factory, stamp.key.machine) != (factory, machine) {
        return Err(format!(
            "the cache's die was made by factory revision {} and machine behaviour {}; this ngfxe's are {factory} and \
             {machine}",
            stamp.key.factory, stamp.key.machine
        ));
    }
    let die = std::fs::read(&die_path).map_err(|e| format!("{}: {e}", die_path.display()))?;
    if ngfxe_digest::sha256_hex(&die).to_string() != stamp.die.image.sha256 {
        return Err("the cache's die is not the one its stamp names".to_owned());
    }
    let mut media = Vec::with_capacity(stamp.die.media.len());
    for m in &stamp.die.media {
        let rel = ngfxe_emu_factory::medium_path(&recipe.build, &m.slot);
        let at = ngfxe_host::files::under(&r.dies, &rel);
        let bytes = std::fs::read(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        if ngfxe_digest::sha256_hex(&bytes).to_string() != m.image.sha256 {
            return Err(format!("the cache's {} is not the one its stamp names", m.slot));
        }
        let name = rel.rsplit('/').next().unwrap_or_default().to_owned();
        media.push((name, bytes));
    }
    let profile = brings_profile(recipe)
        .then(|| ngfxe_host::files::under(&r.dies, &ngfxe_emu_factory::profile_path(&recipe.build)))
        .and_then(|at| std::fs::read(at).ok())
        .filter(|p| ngfxe_emu_factory::profile::check(recipe.board, &whole(&die, &media), p).is_ok());
    Ok(Die {
        die,
        media,
        profile,
        stamp_bytes,
        stamp,
        built: false,
    })
}

/// An image's media: its die, then the others, by their files.
pub(super) fn whole<'a>(die: &'a [u8], media: &'a [(String, Vec<u8>)]) -> Vec<&'a [u8]> {
    std::iter::once(die).chain(media.iter().map(|(_, b)| &b[..])).collect()
}

/// Per recipe of `list`, its die (module docs), or why not: `Err((absent, why))`.
fn dies(
    list: &[BuildRecipe],
    r: &Resolved,
    no_build: bool,
    jobs: usize,
    say: &mut dyn FnMut(&str),
) -> Vec<Result<Die, (bool, String)>> {
    if no_build {
        return list.iter().map(|rec| cached(r, rec).map_err(|w| (true, w))).collect();
    }
    let opts = ngfxe_emu_factory::Options {
        rebuild: false,
        keep_work: false,
    };
    let (mut results, _) = factory::ensure_many(list, r, &opts, jobs, say);
    for (rec, made) in list.iter().zip(&results).filter(|(rec, _)| brings_profile(rec)) {
        let there = match made {
            Some(Ok(_)) => true,
            // published from the cache where its inputs are missing
            Some(Err(FactoryError::Absent(_))) => cached(r, rec).is_ok(),
            _ => false,
        };
        if there {
            factory::bring_profile(rec, r, say);
        }
    }
    list.iter()
        .enumerate()
        .map(|(i, rec)| match results.get_mut(i).and_then(Option::take) {
            Some(Ok(ready)) => {
                let built = ready.status == ngfxe_emu_factory::Status::Built;
                cached(r, rec).map(|d| Die { built, ..d }).map_err(|w| (false, w))
            }
            Some(Err(FactoryError::Absent(why))) => {
                cached(r, rec).map_err(|w| (true, format!("{w}, and it cannot be built: {why}")))
            }
            Some(Err(e)) => Err((false, e.to_string())),
            None => Err((false, "the worker stopped".to_owned())),
        })
        .collect()
}

/// Where the dies go.
pub(crate) enum Dest<'a> {
    /// A folder (`--out`).
    Folder(&'a Path),
    /// An object store (`--s3`, `--index`; [`objects`](super::objects)).
    Store {
        /// The public files' bucket.
        files: &'a str,
        /// The private index's place.
        index: &'a str,
        /// `--region`.
        region: Option<&'a str>,
        /// Write nothing.
        dry_run: bool,
    },
}

/// Where the dies go, opened: the folder's publisher, or the store's buckets.
enum Sink {
    Folder(Publisher),
    Store {
        files: Box<Bucket>,
        index: Box<Bucket>,
        dry_run: bool,
    },
}

/// The sink of `dest`, its notes and its name for the lines; or the exit code.
fn open_sink(dest: &Dest<'_>, con: &mut Console) -> Result<(Sink, Vec<String>, String), u8> {
    match dest {
        Dest::Folder(out) => {
            if ngfxe_host::files::inside_git_tree(out) {
                con.line(
                    To::Err,
                    &format!(
                        "ngfxe factory publish: refusing to publish into {}: it is inside a git work tree (images \
                         never go into git)",
                        out.display()
                    ),
                );
                return Err(exit::REJECTED);
            }
            let producer = Producer {
                name: "ngfxe".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            };
            match Publisher::open(out, &factory::now_utc(), producer) {
                Ok((p, notes)) => Ok((Sink::Folder(p), notes, out.display().to_string())),
                Err(e) => {
                    con.line(To::Err, &format!("ngfxe factory publish: {e}"));
                    Err(exit::REJECTED)
                }
            }
        }
        Dest::Store {
            files,
            index,
            region,
            dry_run,
        } => {
            let (f, i) = super::objects::open(files, index, *region, con)?;
            let target = f.url();
            Ok((
                Sink::Store {
                    files: Box::new(f),
                    index: Box::new(i),
                    dry_run: *dry_run,
                },
                Vec::new(),
                target,
            ))
        }
    }
}

/// How the images are had, and which are refused.
pub(crate) struct How {
    /// Only what the cache holds (`--no-build`).
    pub(crate) no_build: bool,
    /// An image without the profile it is to bring fails (`--require-profile`).
    pub(crate) require_profile: bool,
    /// Images built at once (`--jobs`).
    pub(crate) jobs: Option<usize>,
}

/// The command (module docs): `upload`, with a folder, the presigned links it is then sent through.
pub(crate) fn main(
    builds: &[String],
    dest: &Dest<'_>,
    upload: Option<&Path>,
    how: &How,
    roots: &Roots,
    con: &mut Console,
) -> u8 {
    let list = match factory::recipes(builds) {
        Ok(l) => l,
        Err(u) => {
            con.line(To::Err, &format!("ngfxe factory: unknown build(s) {}", u.join(", ")));
            return exit::USAGE;
        }
    };
    // the pre-built images are the builds' reference dies: an image's id names a build, and has no place for a
    // second die of it (a build whose pins name no product file has one die, its reference die, laid without one)
    if let Some(r) = list
        .iter()
        .find(|r| ngfxe_catalogue::ids::parse_die_id(&r.build).1 == ngfxe_desc::PmSource::Bare)
    {
        con.line(
            To::Err,
            &format!(
                "ngfxe factory publish: {} is a die laid without a product file; the images published are the \
                 builds' reference dies",
                r.build
            ),
        );
        return exit::USAGE;
    }
    let (mut sink, notes, target) = match open_sink(dest, con) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let r = match factory::resolve(&roots.given(), !how.no_build) {
        Ok(r) => r,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe factory publish: {e}"));
            return exit::REJECTED;
        }
    };
    let t0 = Instant::now();
    let (kept_before, place) = match &sink {
        Sink::Folder(p) => (p.held(), Place::Folder),
        Sink::Store { index, dry_run, .. } => (
            0,
            Place::Store {
                index: index.url(),
                dry_run: *dry_run,
            },
        ),
    };
    if !roots.json {
        con.line(To::Out, &format!("dies      {}", r.dies.display()));
        let to = match &place {
            Place::Folder => format!("out       {target}"),
            Place::Store { index, dry_run } => format!(
                "to        {target}  (index {index}){}",
                if *dry_run { "  (a dry run: nothing is sent)" } else { "" }
            ),
        };
        con.line(To::Out, &to);
        for n in &notes {
            con.line(To::Out, &format!("  {n}"));
        }
        con.flush();
    }
    let n = list.len();
    let jobs = how.jobs.unwrap_or_else(factory::jobs_default).clamp(1, n.max(1));
    let found = dies(&list, &r, how.no_build, jobs, &mut |l| {
        if !roots.json {
            con.line(To::Out, l);
            con.flush();
        }
    });
    let (mut failed, mut skipped, mut same, mut rows): (usize, usize, usize, Vec<Value>) = (0, 0, 0, Vec::new());
    let alone = upload.is_none() && matches!(sink, Sink::Folder(_));
    for (rec, got) in list.iter().zip(found) {
        let got = if how.require_profile {
            got.and_then(|d| with_profile(rec, d))
        } else {
            got
        };
        match publish_one(rec, got, &mut sink, alone, roots.json, con, &mut rows) {
            Outcome::Published => {}
            Outcome::Same => same += 1,
            Outcome::Skipped => skipped += 1,
            Outcome::Failed => failed += 1,
        }
    }
    let published = n - failed - skipped - same;
    let entries = match sink {
        Sink::Folder(publisher) if published > 0 || !notes.is_empty() => {
            let held = publisher.held();
            if let Err(e) = publisher.finish() {
                con.line(To::Err, &format!("ngfxe factory publish: {e}"));
                return exit::FAILURE;
            }
            held
        }
        Sink::Folder(_) => kept_before,
        Sink::Store { .. } => 0,
    };
    let uploaded = match (dest, upload) {
        (Dest::Folder(dir), Some(links)) if failed == 0 => {
            match super::objects::upload_after(dir, links, roots.json, con) {
                Ok(rows) => Some(rows),
                Err(code) => return code,
            }
        }
        (Dest::Folder(_), Some(_)) => {
            con.line(
                To::Err,
                "ngfxe factory publish --upload: a build failed: nothing is sent (the folder stays as it is)",
            );
            None
        }
        _ => None,
    };
    let code = if failed > 0 {
        exit::FAILURE
    } else if published == 0 && same == 0 && skipped > 0 {
        exit::SKIPPED
    } else {
        exit::OK
    };
    let summary = Summary {
        target: &target,
        place: &place,
        dies: &r.dies,
        published,
        same,
        failed,
        skipped,
        entries,
        millis: t0.elapsed().as_millis(),
        code,
    };
    report(&summary, rows, uploaded, &notes, roots.json, con);
    code
}

/// What publishing one build came to.
enum Outcome {
    Published,
    /// The store has it with these files: nothing written.
    Same,
    Skipped,
    Failed,
}

/// One build: its die (or why not) identified and published; a line said, a row kept. `alone`: into a folder that is
/// sent nowhere, where a die of a lay of its own may go.
#[inline(never)]
fn publish_one(
    rec: &BuildRecipe,
    got: Result<Die, (bool, String)>,
    sink: &mut Sink,
    alone: bool,
    json_out: bool,
    con: &mut Console,
    rows: &mut Vec<Value>,
) -> Outcome {
    let refused = |outcome: Outcome, why: String, con: &mut Console, rows: &mut Vec<Value>| {
        let (word, status) = match outcome {
            Outcome::Skipped => ("SKIP", "skipped"),
            _ => ("FAIL", "failed"),
        };
        if !json_out {
            con.line(To::Out, &format!("  {word:<9} {:<10} {why}", rec.build));
        }
        rows.push(json!({"build": rec.build, "status": status, "why": why}));
        outcome
    };
    let d = match got {
        Ok(d) => d,
        Err((true, why)) => return refused(Outcome::Skipped, why, con, rows),
        Err((false, why)) => return refused(Outcome::Failed, why, con, rows),
    };
    let refusal = bringup_refusal(&d.stamp).or_else(|| {
        if alone {
            return None;
        }
        if matches!(sink, Sink::Store { .. }) && of_part(rec, &d) {
            return Some(
                "publish a die of a lay of its own or of more than one medium through a folder and --from".to_owned(),
            );
        }
        let slots = ngfxe_desc::media::laid_on(rec.board);
        let names = d
            .media
            .iter()
            .map(|(name, _)| ngfxe_images::manifest::medium_ext(name).unwrap_or_default());
        (!slots.eq(names)).then(|| format!("the cache's other media do not match board {}", rec.board.id))
    });
    if let Some(why) = refusal {
        return refused(Outcome::Failed, why, con, rows);
    }
    let made = if d.stamp.host.built.is_empty() {
        factory::now_utc()
    } else {
        d.stamp.host.built.clone()
    };
    let named = format!("{} (the cache's die)", rec.build);
    let facts = match describe(
        &d.die,
        &named,
        &rec.build,
        d.stamp.key.factory,
        d.stamp.key.machine,
        made,
    ) {
        Ok(x) => x,
        Err(why) => return refused(Outcome::Failed, why, con, rows),
    };
    match sink {
        Sink::Store { files, index, dry_run } => {
            match to_store(files, index, *dry_run, &facts, &d, json_out, con, rows) {
                Ok(o) => o,
                Err(why) => refused(Outcome::Failed, why, con, rows),
            }
        }
        Sink::Folder(publisher) => match to_folder(publisher, rec, &facts, &d) {
            Ok(img) => {
                if !json_out {
                    con.line(
                        To::Out,
                        &format!(
                            "  PUBLISHED {}{}{}",
                            line_of(&img),
                            profile_note(&img, brings_profile(rec)),
                            built_note(d.built)
                        ),
                    );
                }
                let mut v = serde_json::to_value(&img).unwrap_or(Value::Null);
                v["status"] = json!(if d.built { "built" } else { "cached" });
                rows.push(v);
                Outcome::Published
            }
            Err(why) => refused(Outcome::Failed, why, con, rows),
        },
    }
}

/// Whether the lay procedure `procedure` has a pair of its own (`ngfxe_emu_factory::own_pairs`): its dies are judged
/// by that pair, so each is published with its lay, as a `flash-image/2` entry.
pub(crate) fn own_lay(procedure: &str) -> bool {
    ngfxe_emu_factory::own_pairs().iter().any(|(p, _)| *p == procedure)
}

/// Whether a die goes into the registry's part (module docs): of a lay of its own, or with other media, which a reader
/// of `manifest.json` would leave out.
fn of_part(rec: &BuildRecipe, d: &Die) -> bool {
    own_lay(rec.procedure.0) || !d.media.is_empty()
}

/// One die to the folder, with its lay and its other media where it goes into the part ([`of_part`]).
fn to_folder(
    publisher: &mut Publisher,
    rec: &BuildRecipe,
    facts: &Facts,
    d: &Die,
) -> Result<ngfxe_images::manifest::Image, String> {
    if !of_part(rec, d) {
        return publisher.add(facts, &d.die, Some(&d.stamp_bytes));
    }
    let others = Others {
        procedure: rec.procedure.0,
        media: &d.media,
        profile: d.profile.as_deref(),
    };
    publisher.add_media(facts, &d.die, others, &d.stamp_bytes)
}

/// Why the image a stamp `s` describes is not published, when it is a bring-up image laid with nothing booted (no
/// factory state, no first boot, no first start): its lay and what the lay leaves out. A bring-up image whose phone was
/// booted is published, its stamp naming what it lacks.
pub(crate) fn bringup_refusal(s: &Stamp) -> Option<String> {
    if s.stage_c.is_some() || s.first_boot.is_some() || s.first_start.is_some() {
        return None;
    }
    let b = s.bringup.as_ref()?;
    let by = s.lay.as_ref().map_or("its procedure", |l| l.procedure.as_str());
    Some(format!(
        "a bring-up die ({by}: {}; the NAND {}): laid for its node's bring-up, never published",
        b.lacks, b.nand
    ))
}

/// One die to an object store (`--s3`): its entry made, its objects written; a line said, a row kept.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn to_store(
    files: &Bucket,
    index: &Bucket,
    dry_run: bool,
    facts: &Facts,
    d: &Die,
    json_out: bool,
    con: &mut Console,
    rows: &mut Vec<Value>,
) -> Result<Outcome, String> {
    let (img, gz) = ngfxe_images_publish::publish::entry(facts, &d.die, Some(&d.stamp_bytes))?;
    let p = ngfxe_images_publish::objects::publish(files, index, &img, &gz, Some(&d.stamp_bytes), dry_run)?;
    let (stored, note) = super::objects::fates(&p, dry_run);
    if !json_out {
        con.line(
            To::Out,
            &format!("  {} {}  ({note}){}", stored.word(), line_of(&img), built_note(d.built)),
        );
    }
    let mut v = serde_json::to_value(ngfxe_images_publish::objects::indexed(&img)).unwrap_or(Value::Null);
    v["status"] = json!(stored.status());
    rows.push(v);
    Ok(if stored == Stored::Same {
        Outcome::Same
    } else {
        Outcome::Published
    })
}

/// An image in a line: its id, model, product, firmware, revision and sizes.
pub(crate) fn line_of(img: &ngfxe_images::manifest::Image) -> String {
    format!(
        "{}  {} ({}) V {}, {}  {} -> {}",
        img.id,
        img.model,
        img.product,
        img.firmware,
        img.revision(),
        size_text(img.size()),
        size_text(img.download()),
    )
}

/// Whether the images of `recipe`'s procedure bring a translator's profile.
fn brings_profile(recipe: &BuildRecipe) -> bool {
    ngfxe_emu_proto::factory::brings_profile(recipe.procedure.0)
}

/// `d`, the die of `recipe`, with the profile its procedure's images bring; one without fails (`--require-profile`).
fn with_profile(recipe: &BuildRecipe, d: Die) -> Result<Die, (bool, String)> {
    if brings_profile(recipe) && d.profile.is_none() {
        return Err((
            false,
            "its translator's profile is missing (--require-profile)".to_owned(),
        ));
    }
    Ok(d)
}

/// What an image's line says of its translator's profile: its size as it is sent, or that there is none where its
/// procedure's images bring one (`brings`).
fn profile_note(img: &ngfxe_images::manifest::Image, brings: bool) -> String {
    match &img.profile {
        Some(p) => format!(", with a translator's profile ({})", size_text(p.file.size)),
        None if brings => ", without its translator's profile".to_owned(),
        None => String::new(),
    }
}

fn built_note(built: bool) -> &'static str {
    if built { "  (built now)" } else { "" }
}

/// Where a publish's dies went, as its lines say it ([`Sink`]'s two places).
enum Place {
    /// A folder (`--out`).
    Folder,
    /// An object store (`--s3`).
    Store {
        /// The index's place.
        index: String,
        /// `--dry-run`: nothing is sent.
        dry_run: bool,
    },
}

/// The numbers of a publish, for its last lines.
struct Summary<'a> {
    /// The folder, or the files' bucket.
    target: &'a str,
    place: &'a Place,
    dies: &'a Path,
    published: usize,
    same: usize,
    failed: usize,
    skipped: usize,
    entries: usize,
    millis: u128,
    code: u8,
}

/// The last lines: the summary, or the JSON document.
#[inline(never)]
fn report(
    s: &Summary<'_>,
    rows: Vec<Value>,
    uploaded: Option<Vec<Value>>,
    notes: &[String],
    json_out: bool,
    con: &mut Console,
) {
    if json_out {
        let mut doc = json!({"schema": "ngfxe.factory/1", "command": "publish",
                "dies": s.dies.display().to_string(), "images": rows, "notes": notes,
                "entries": s.entries, "millis": s.millis, "exit": s.code});
        match s.place {
            Place::Folder => {
                doc["out"] = json!(s.target);
                if let Some(u) = uploaded {
                    doc["uploaded"] = json!(u);
                }
            }
            Place::Store { index, dry_run } => {
                doc["s3"] = json!(s.target);
                doc["index"] = json!(index);
                doc["dry_run"] = json!(dry_run);
                doc["same"] = json!(s.same);
            }
        }
        crate::json::line(con, &doc);
        return;
    }
    let plural = if s.entries == 1 { "" } else { "s" };
    let (holds, same, dry_run) = match s.place {
        Place::Folder => (
            format!("{} holds {} image{plural}", s.target, s.entries),
            String::new(),
            false,
        ),
        Place::Store { index, dry_run } => (
            format!("files in {}, the index in {index}", s.target),
            format!("{} the same, ", s.same),
            *dry_run,
        ),
    };
    con.line(
        To::Out,
        &format!(
            "publish{}: {} {}, {same}{} failed, {} skipped in {:.1} s; {holds}",
            if dry_run { " (a dry run)" } else { "" },
            s.published,
            if dry_run { "would be sent" } else { "published" },
            s.failed,
            s.skipped,
            s.millis as f64 / 1000.0,
        ),
    );
    if s.published > 0 && matches!(s.place, Place::Folder) && uploaded.is_none() {
        con.line(
            To::Out,
            "publish: upload the folder as it is (a static server, an object store), or publish with --s3 to an \
             object store; the dies are Nokia's firmware -- keep the server private or unlisted",
        );
    }
}
