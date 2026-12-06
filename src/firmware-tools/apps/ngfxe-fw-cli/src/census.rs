// SPDX-License-Identifier: MPL-2.0

//! `census`: a library root walked, every package opened, every image identified, decrypted in memory where a profile
//! serves it, and probed; one JSON line per package and per distinct image under the census directory. The flags are
//! in `CensusArgs`.
//!
//! The library is every file under `ROOT`, sorted. A `.zip` there is a shelf: each file inside it, at any depth, is a
//! package (`archive` = the zip's path under the root, `member` = the file's path inside it). Any other file is itself a
//! package; what it is (an installer, an archive of installers, a bare flash file) is the walk's to find
//! (`ngfxe_fw_facade::census::package`). With `--flat` (implied for DCT-3) a zip is one package too.
//!
//! Each library (`--library`) has its own root variable and census directory (`ngfxe_fw_census::jsonl::directory`);
//! its records feed its shard of `ngfxe_fw_kb::census` (`cargo xtask gen census --library`). One census directory can
//! hold several roots, each labelled: the library, a staged sample of a larger one (`--sampled`), and that larger
//! library listed from its archives' directories (`--list-only`), so a slow drive is not walked.
//!
//! The census directory holds `packages.jsonl` and `images.jsonl`, appended as packages finish. A run resumes: a package
//! whose place (archive, member, size) has a record is skipped, an image whose key has one is not probed again, and a
//! broken last line is dropped.
//!
//! Each package gets its own session (its streams spill under `TEMP` and are released when it ends), so memory stays
//! bounded by the largest package. Decrypted plaintext lives in memory only and is dropped with the package.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ngfxe_fw_census::export::{builds_jsonl, images_tsv, packages_tsv};
use ngfxe_fw_census::jsonl::{self, FileKind};
use ngfxe_fw_census::named;
use ngfxe_fw_census::record::{Depth, ImageRecord, Locator, PackageOutcome, PackageRecord};
use ngfxe_fw_census::rollup::{Library, Rollup, products_tsv, rollup};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::vocab::{count, plural};
use ngfxe_fw_core::{Generation, NodeId, OpCtx};
use ngfxe_fw_facade::census::list::archive_directory;
use ngfxe_fw_facade::census::{PackageCensus, package};
use ngfxe_fw_facade::{Config, Session};
use ngfxe_fw_kb::census::Plain;
use serde_json::json;

use crate::io;
use crate::{Ctx, exit};

/// The package records' file.
const PACKAGES: &str = FileKind::Packages.file_name();
/// The image records' file.
const IMAGES: &str = FileKind::Images.file_name();

/// Which library a census is of: its default root and its default directory.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LibraryArg {
    /// The DCT-4 library: NGFXE_FIRMWARES, <NGFXE_CORPUS>/derived/census
    Dct4,
    /// The BB5 library: NGFXE_BB5_FIRMWARES, <NGFXE_CORPUS>/derived/census-bb5
    Bb5,
    /// The DCT-3 collection: NGFXE_DCT3_FIRMWARES, <NGFXE_CORPUS>/derived/census-dct3; every file a package
    Dct3,
}

impl LibraryArg {
    /// The generation the library is kept for, which names its census directory and its shard of the tables.
    const fn generation(self) -> Generation {
        match self {
            LibraryArg::Dct4 => Generation::Dct4,
            LibraryArg::Bb5 => Generation::Bb5,
            LibraryArg::Dct3 => Generation::Dct3,
        }
    }
}

/// `census`'s arguments.
#[derive(clap::Args, Debug)]
pub(crate) struct CensusArgs {
    /// The library root to walk (default: the library's own, when no other action is asked)
    #[arg(value_name = "ROOT")]
    root: Option<PathBuf>,
    /// The census directory (default: the library's own under <NGFXE_CORPUS>/derived)
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// The library whose defaults apply
    #[arg(long, value_enum, default_value = "dct4")]
    library: LibraryArg,
    /// Treat each file under ROOT as one package, zips included (implied by --library dct3)
    #[arg(long)]
    flat: bool,
    /// A label for ROOT, stored in each record (one census directory can hold several roots)
    #[arg(long, value_name = "NAME")]
    root_label: Option<String>,
    /// Record this run's packages as a sample of a larger library (depth `sampled`)
    #[arg(long)]
    sampled: bool,
    /// List packages from their archives' directories only (depth `listed`); nothing is opened or decompressed
    #[arg(long)]
    list_only: bool,
    /// Also roll up and export another census directory's records (repeatable)
    #[arg(long, value_name = "DIR")]
    with: Vec<PathBuf>,
    /// Worker threads (default: NGFXE_JOBS, else 1)
    #[arg(long, value_name = "N")]
    jobs: Option<usize>,
    /// Only packages whose place contains TEXT (repeatable)
    #[arg(long, value_name = "TEXT")]
    only: Vec<String>,
    /// At most N packages this run
    #[arg(long, value_name = "N")]
    limit: Option<usize>,
    /// Retry the packages recorded as failed
    #[arg(long)]
    retry_failed: bool,
    /// Print the per-product-type roll-up of the records
    #[arg(long)]
    summary: bool,
    /// Verify the record files against their schema
    #[arg(long)]
    check: bool,
    /// Write the per-product-type export (tab-separated, every cell with its evidence tag) to FILE
    #[arg(long, value_name = "FILE")]
    export: Option<PathBuf>,
    /// Write the catalog's four exports into DIR: products.tsv, builds.jsonl, packages.tsv, images.tsv
    #[arg(long, value_name = "DIR")]
    export_all: Option<PathBuf>,
    /// Replace an existing export
    #[arg(long)]
    replace: bool,
}

/// One package to process.
#[derive(Clone, Debug)]
struct Item {
    host: PathBuf,
    locator: Locator,
    /// The package's position among the files of its shelf (depth first); `None` when the host file is the package.
    index: Option<usize>,
    /// What the archive's directory states of a listed member: its CRC-32.
    crc32: Option<u32>,
}

/// The library's firmware root: the flag, else its data root (`ngfxe_fw_host::library_root`, by its generation).
fn firmwares_root(flag: Option<&Path>, library: LibraryArg) -> Result<Option<PathBuf>, String> {
    ngfxe_fw_host::roots::flag_or_resolve(flag, ngfxe_fw_host::library_root(library.generation()))
}

fn out_dir(flag: Option<&Path>, library: LibraryArg) -> Result<PathBuf, String> {
    if let Some(p) = flag {
        return Ok(p.to_path_buf());
    }
    io::corpus_root(None)?
        .map(|c| c.join("derived").join(jsonl::directory(library.generation())))
        .ok_or_else(|| "no census directory: give --out, or set NGFXE_CORPUS".to_owned())
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let Ok(ty) = e.file_type() else { continue };
        if ty.is_dir() {
            files_under(&e.path(), out)?;
        } else if ty.is_file() {
            out.push(e.path());
        }
    }
    Ok(())
}

/// The files of a shelf, depth first in the container's order: `(path inside, node, length)`.
fn shelf_files(s: &Session, root: NodeId, ctx: &OpCtx<'_>) -> Vec<(String, NodeId, u64)> {
    let mut out = Vec::new();
    let mut stack: Vec<(NodeId, String)> = vec![(root, String::new())];
    while let Some((n, prefix)) = stack.pop() {
        let Ok(kids) = s.children(n, ctx) else { continue };
        // a stack pops the last pushed first: push in reverse to keep the container's order
        for k in kids.iter().rev() {
            let Ok(path) = s.path_of(*k) else { continue };
            let name = ngfxe_fw_facade::package::last_segment(path.as_str());
            let inner = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix}/{name}")
            };
            match s.node(*k).map(|x| x.source.as_ref().map(|src| src.len())) {
                Ok(Some(len)) => out.push((inner, *k, len)),
                Ok(None) => stack.push((*k, inner)),
                Err(_) => {}
            }
        }
    }
    // the directories were visited last-pushed first: restore one stable order
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The census's limits: the desktop's, with room for a late Care package, whose solid archive unpacks to more than the
/// default 4 GiB per node (the stream is decoded once and spilled under `TEMP`, never held in memory).
fn limits() -> ngfxe_fw_core::Limits {
    const GIB: u64 = 1 << 30;
    ngfxe_fw_core::Limits {
        node_bytes: 24 * GIB,
        session_bytes: 96 * GIB,
        ..ngfxe_fw_core::Limits::desktop()
    }
}

fn session(spill: &Path) -> Result<Session, String> {
    let cfg = Config {
        limits: limits(),
        ..Config::default()
    };
    Session::new(cfg, ngfxe_fw_host::services(spill.to_path_buf())).map_err(|e| e.to_string())
}

/// How a root is enumerated.
#[derive(Clone, Debug, Default)]
struct Shelving {
    /// Every file is a package: a zip is not a shelf.
    flat: bool,
    /// The root's label.
    label: String,
    /// A shelf's members are read from its directory (with their CRC-32s), not from the session's nodes.
    list_only: bool,
}

/// Every package of the library under `root`.
fn enumerate(root: &Path, spill: &Path, keys: &std::sync::Arc<io::Keys>, how: &Shelving) -> Result<Vec<Item>, String> {
    let mut hosts = Vec::new();
    files_under(root, &mut hosts)?;
    let d = DefaultCtx {
        limits: limits(),
        ..io::ctx(keys)
    };
    let ctx = d.ctx();
    let mut items = Vec::new();
    for host in hosts {
        let rel = host
            .strip_prefix(root)
            .unwrap_or(&host)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let size = std::fs::metadata(&host).map(|m| m.len()).unwrap_or(0);
        let shelf = !how.flat && host.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"));
        // a shelf's members: `(path inside, length, CRC-32 when the directory was read for it)`
        let members: Vec<(String, u64, Option<u32>)> = if shelf {
            let s = session(spill)?;
            match ngfxe_fw_host::open_path(&s, &host, &ctx) {
                Ok(n) if how.list_only => archive_directory(&s, n, ctx.limits)
                    .map(|l| l.into_iter().map(|m| (m.name, m.size, Some(m.crc32))).collect())
                    .unwrap_or_default(),
                Ok(n) => shelf_files(&s, n, &ctx)
                    .into_iter()
                    .map(|(member, _, len)| (member, len, None))
                    .collect(),
                Err(_) => Vec::new(),
            }
        } else {
            Vec::new()
        };
        if members.is_empty() {
            items.push(Item {
                host,
                locator: Locator {
                    archive: rel,
                    member: String::new(),
                    size,
                    root: how.label.clone(),
                },
                index: None,
                crc32: None,
            });
            continue;
        }
        for (index, (member, len, crc32)) in members.into_iter().enumerate() {
            items.push(Item {
                host: host.clone(),
                locator: Locator {
                    archive: rel.clone(),
                    member,
                    size: len,
                    root: how.label.clone(),
                },
                index: Some(index),
                crc32,
            });
        }
    }
    Ok(items)
}

/// The record of a package that was listed and not opened: its place, its size, the CRC-32 its archive's
/// directory states, and what its own name spells.
fn listed(item: &Item) -> PackageCensus {
    let name = if item.locator.member.is_empty() {
        &item.locator.archive
    } else {
        &item.locator.member
    };
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut record = PackageRecord::new(String::new(), item.locator.clone(), PackageOutcome::Listed);
    record.depth = Depth::Listed;
    record.crc32 = item.crc32.map(|c| format!("{c:08X}"));
    record.named = Some(named::of_name(name));
    PackageCensus {
        record,
        images: Vec::new(),
    }
}

fn failed(locator: Locator, why: String) -> PackageCensus {
    let mut record = PackageRecord::new("0".repeat(64), locator, PackageOutcome::Failed);
    record.error = Some(why);
    PackageCensus {
        record,
        images: Vec::new(),
    }
}

/// One package's census, in a session of its own.
fn one(item: &Item, spill: &Path, keys: &std::sync::Arc<io::Keys>, known: &Mutex<BTreeSet<String>>) -> PackageCensus {
    let d = DefaultCtx {
        limits: limits(),
        ..io::ctx(keys)
    };
    let ctx = d.ctx();
    let s = match session(spill) {
        Ok(s) => s,
        Err(e) => return failed(item.locator.clone(), e),
    };
    let root = match ngfxe_fw_host::open_path(&s, &item.host, &ctx) {
        Ok(n) => n,
        Err(e) => return failed(item.locator.clone(), keys.explain(&e)),
    };
    let node = match item.index {
        None => root,
        Some(k) => match shelf_files(&s, root, &ctx).get(k) {
            Some((member, n, _)) if *member == item.locator.member => *n,
            _ => return failed(item.locator.clone(), "the shelf no longer holds this member".to_owned()),
        },
    };
    let mut claimed: Vec<String> = Vec::new();
    let mut is_known = |key: &str| {
        let mut set = known.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let fresh = set.insert(key.to_owned());
        if fresh {
            claimed.push(key.to_owned());
        }
        !fresh
    };
    // a probe that panics must not take the run with it: the package is recorded as failed and its claims released
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        package(&s, node, item.locator.clone(), &mut is_known, &ctx)
    }));
    match done {
        Ok(c) => c,
        Err(p) => {
            let mut set = known.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            for k in &claimed {
                set.remove(k);
            }
            let what = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a panic".to_owned());
            failed(item.locator.clone(), format!("the census stopped: {what}"))
        }
    }
}

/// The two files' text (an absent file is empty).
fn read_files(dir: &Path) -> (String, String) {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    (read(IMAGES), read(PACKAGES))
}

/// Rewrites `path` as `lines` with the tools' export write (the run has already refused a git tree unless allowed).
fn rewrite(path: &Path, lines: &[&str], allow_git_tree: bool) -> Result<(), String> {
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    io::write_file(path, text.as_bytes(), true, allow_git_tree)
}

fn run(cx: &mut Ctx<'_>, a: &CensusArgs, root: &Path, dir: &Path) -> Result<(), String> {
    if !cx.allow_git_tree && io::in_git_tree(dir) {
        return Err(format!(
            "refusing to write under {}: it is inside a git work tree (--allow-git-tree)",
            dir.display()
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let spill = std::env::temp_dir().join(format!("ngfxe-census-{}", std::process::id()));
    let (images_text, packages_text) = read_files(dir);
    // drop a broken last line, and the failed packages when they are to be tried again
    let image_lines = jsonl::complete_lines(&images_text);
    let mut package_lines = jsonl::complete_lines(&packages_text);
    if a.retry_failed {
        package_lines
            .retain(|l| jsonl::from_line::<PackageRecord>(l).is_ok_and(|r| r.outcome != PackageOutcome::Failed));
    }
    if image_lines.iter().map(|l| l.len().saturating_add(1)).sum::<usize>() != images_text.len() {
        rewrite(&dir.join(IMAGES), &image_lines, cx.allow_git_tree)?;
    }
    if package_lines.iter().map(|l| l.len().saturating_add(1)).sum::<usize>() != packages_text.len() {
        rewrite(&dir.join(PACKAGES), &package_lines, cx.allow_git_tree)?;
    }
    let done: BTreeSet<Locator> = package_lines
        .iter()
        .filter_map(|l| jsonl::from_line::<PackageRecord>(l).ok())
        .map(|r| r.locator)
        .collect();
    let known: BTreeSet<String> = image_lines
        .iter()
        .filter_map(|l| jsonl::from_line::<ImageRecord>(l).ok())
        .map(|r| r.key)
        .collect();

    let how = Shelving {
        flat: a.flat || a.library == LibraryArg::Dct3,
        label: a.root_label.clone().unwrap_or_default(),
        list_only: a.list_only,
    };
    let all = enumerate(root, &spill, &cx.keys, &how)?;
    let total = all.len();
    let mut todo: Vec<Item> = all
        .into_iter()
        .filter(|i| !done.contains(&i.locator))
        .filter(|i| {
            let place = format!("{}!/{}", i.locator.archive, i.locator.member);
            a.only.is_empty() || a.only.iter().any(|t| place.contains(t.as_str()))
        })
        .collect();
    if let Some(n) = a.limit {
        todo.truncate(n);
    }
    let jobs = a
        .jobs
        .or_else(|| ngfxe_fw_host::roots::jobs().ok().flatten())
        .unwrap_or(1)
        .clamp(1, 64);
    cx.eline(&format!(
        "census: {} under {}, {} recorded, {} to do, {}{} -> {}",
        count(total, "package"),
        root.display(),
        done.len(),
        todo.len(),
        count(jobs, "worker"),
        if a.list_only { ", listed only" } else { "" },
        dir.display()
    ));
    let (list_only, sampled, flat) = (a.list_only, a.sampled, how.flat);

    let open = |name: &str| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(name))
            .map_err(|e| format!("{}: {e}", dir.join(name).display()))
    };
    let files = Mutex::new((open(IMAGES)?, open(PACKAGES)?));
    let known = Mutex::new(known);
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let tally: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());
    let new_images = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let started = std::time::Instant::now();
    let keys = std::sync::Arc::clone(&cx.keys);
    // the workers' progress lines reach the terminal through the calling thread, which owns the streams
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::scope(|scope| {
        for worker in 0..jobs {
            let (todo, files, known, next, finished, tally, new_images, errors, keys, spill) = (
                &todo,
                &files,
                &known,
                &next,
                &finished,
                &tally,
                &new_images,
                &errors,
                &keys,
                &spill,
            );
            let tx = tx.clone();
            scope.spawn(move || {
                let spill = spill.join(format!("w{worker}"));
                while let Some(item) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let t0 = std::time::Instant::now();
                    let mut c = if list_only {
                        listed(item)
                    } else {
                        one(item, &spill, keys, known)
                    };
                    if sampled && !list_only {
                        c.record.depth = Depth::Sampled;
                    }
                    // loose packages have no shelf to place them: keep the name of a package that names nothing
                    if flat && c.record.named.is_none() {
                        let name = &item.locator.archive;
                        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
                        c.record.named = Some(named::of_name(name));
                    }
                    let mut lines = String::new();
                    let mut bad: Option<String> = None;
                    for r in &c.images {
                        match jsonl::to_line(r) {
                            Ok(l) => {
                                lines.push_str(&l);
                                lines.push('\n');
                            }
                            Err(e) => bad = Some(e),
                        }
                    }
                    let package_line = jsonl::to_line(&c.record).unwrap_or_default();
                    {
                        let mut f = files.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        let w =
                            f.0.write_all(lines.as_bytes())
                                .and_then(|()| f.0.flush())
                                .and_then(|()| writeln!(f.1, "{package_line}"))
                                .and_then(|()| f.1.flush());
                        if let Err(e) = w {
                            bad = Some(e.to_string());
                        }
                    }
                    if let Some(e) = bad {
                        errors.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(e);
                    }
                    *tally
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .entry(c.record.outcome.name().to_owned())
                        .or_insert(0) += 1;
                    new_images.fetch_add(c.images.len(), Ordering::Relaxed);
                    let n = finished.fetch_add(1, Ordering::Relaxed) + 1;
                    let _ = tx.send(format!(
                        "[{n}/{}] {:<7} {:>4} {:<6} {:>3} new {:>5.1} s  {}{}{}{}",
                        todo.len(),
                        c.record.outcome.name(),
                        c.record.images.len(),
                        plural(&c.record.images.len(), "image"),
                        c.images.len(),
                        t0.elapsed().as_secs_f32(),
                        item.locator.archive,
                        if item.locator.member.is_empty() { "" } else { "!/" },
                        item.locator.member,
                        c.record.error.as_ref().map_or_else(String::new, |e| format!("  ({e})")),
                    ));
                }
            });
        }
        drop(tx);
        for line in rx {
            cx.eline(&line);
        }
    });
    let _ = std::fs::remove_dir_all(&spill);
    let tally = tally.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    let errors = errors.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.eline(&format!(
        "census: {} this run ({}), {}, {:.0} s",
        count(finished.load(Ordering::Relaxed), "package"),
        tally
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", "),
        count(new_images.load(Ordering::Relaxed), "new image"),
        started.elapsed().as_secs_f32()
    ));
    match errors.first() {
        Some(e) => Err(format!("{} could not be written: {e}", count(errors.len(), "record"))),
        None => Ok(()),
    }
}

fn count_by<T>(items: impl Iterator<Item = T>, key: impl Fn(&T) -> String) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for i in items {
        *m.entry(key(&i)).or_insert(0usize) += 1;
    }
    m
}

fn spread(m: &BTreeMap<String, usize>) -> String {
    m.iter()
        .map(|(k, n)| format!("{k} {n}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The coverage of a census: packages by outcome and by why they failed, images by kind, software images by cipher
/// profile and outcome, what was probed.
fn coverage(lib: &Library) -> serde_json::Value {
    let packages = count_by(lib.packages.iter(), |p| p.outcome.name().to_owned());
    let why = count_by(
        lib.packages.iter().filter(|p| p.outcome == PackageOutcome::Failed),
        |p| p.error.clone().unwrap_or_default(),
    );
    let unopened = count_by(lib.packages.iter().flat_map(|p| p.unopened.iter()), |u| u.why.clone());
    let kinds = count_by(lib.images.values(), |r| r.kind.name().to_owned());
    let platforms = count_by(lib.images.values().filter(|r| r.kind.is_software()), |r| {
        r.platform.name().to_owned()
    });
    let decrypt = count_by(lib.images.values().filter_map(|r| r.decrypt.as_ref()), |d| {
        format!("{} {}", d.profile, d.outcome.name())
    });
    let decrypt_why = count_by(
        lib.images
            .values()
            .filter_map(|r| r.decrypt.as_ref())
            .filter(|d| d.outcome == Plain::Failed),
        |d| d.error.clone().unwrap_or_default(),
    );
    let probed = lib.images.values().filter(|r| r.silicon.is_some()).count();
    let depths = count_by(lib.packages.iter(), |p| {
        format!(
            "{}{}",
            if p.locator.root.is_empty() {
                String::new()
            } else {
                format!("{}:", p.locator.root)
            },
            p.depth.name()
        )
    });
    let by_platform = count_by(lib.images.values(), |r| r.platform.name().to_owned());
    let forms = count_by(lib.packages.iter().filter_map(|p| p.form.as_deref()), |f| {
        (*f).to_owned()
    });
    json!({
        "packages": {
            "total": lib.packages.len(), "by_outcome": packages, "failed_why": why, "unopened_why": unopened,
            "by_root_and_depth": depths, "by_form": forms,
        },
        "images": {
            "distinct": lib.images.len(), "by_kind": kinds, "software_by_platform": platforms,
            "by_platform": by_platform,
        },
        "decrypt": {"by_profile_and_outcome": decrypt, "failed_why": decrypt_why},
        "probed": probed,
    })
}

fn summary(cx: &mut Ctx<'_>, dir: &Path, lib: &Library, r: &Rollup) {
    let cov = coverage(lib);
    if cx.json {
        let products: Vec<serde_json::Value> = r
            .products
            .iter()
            .map(|p| {
                json!({
                    "product_type": p.designator,
                    "models": p.models,
                    "platforms": p.platforms,
                    "generations": p.generations,
                    "depth": p.depth.map_or("", Depth::name),
                    "listed": p.listed,
                    "listed_scanned": p.listed_scanned,
                    "packages": p.packages,
                    "packages_by_shelf": p.shelf_packages,
                    "builds": p.builds.len(),
                    "versions": p.versions,
                    "decrypt": p.decrypt,
                    "silicon_sets": p.silicon.len(),
                    "dsp_programs": p.programs.iter().map(|(s, v)| (s.clone(), v.len())).collect::<BTreeMap<_, _>>(),
                    "dsp_interfaces": p.dsp_interfaces,
                    "selftests": p.selftest_counts,
                })
            })
            .collect();
        cx.doc(&json!({
            "schema": "ngfxe.fw.census/1",
            "dir": dir.display().to_string(),
            "coverage": cov,
            "builds": r.builds.len(),
            "dsp_programs": r.programs.len(),
            "silicon_sets": r.silicon.len(),
            "products": products,
        }));
        return;
    }
    let map = |v: &serde_json::Value| {
        v.as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, n)| format!("{k} {n}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .unwrap_or_default()
    };
    cx.line(&format!("census    {}", dir.display()));
    cx.line(&format!(
        "packages  {}: {}",
        cov["packages"]["total"],
        map(&cov["packages"]["by_outcome"])
    ));
    cx.line(&format!(
        "  by root and depth: {}",
        map(&cov["packages"]["by_root_and_depth"])
    ));
    if cov["packages"]["by_form"].as_object().is_some_and(|o| !o.is_empty()) {
        cx.line(&format!("  by form: {}", map(&cov["packages"]["by_form"])));
    }
    for (what, v) in [
        ("failed", &cov["packages"]["failed_why"]),
        ("unopened", &cov["packages"]["unopened_why"]),
    ] {
        if let Some(o) = v.as_object() {
            for (why, n) in o {
                cx.line(&format!("  {what:<8} {n:>5}  {why}"));
            }
        }
    }
    cx.line(&format!(
        "images    {} distinct: {}",
        cov["images"]["distinct"],
        map(&cov["images"]["by_kind"])
    ));
    cx.line(&format!("  by platform: {}", map(&cov["images"]["by_platform"])));
    cx.line(&format!(
        "software  by platform: {}; probed {}",
        map(&cov["images"]["software_by_platform"]),
        cov["probed"]
    ));
    cx.line(&format!("decrypt   {}", map(&cov["decrypt"]["by_profile_and_outcome"])));
    if let Some(o) = cov["decrypt"]["failed_why"].as_object() {
        for (why, n) in o {
            cx.line(&format!("  failed   {n:>5}  {why}"));
        }
    }
    let slots = count_by(r.programs.iter(), |p| p.slot.name().to_owned());
    cx.line(&format!(
        "builds    {} distinct plaintexts; DSP programs {} distinct ({}); silicon sets {}",
        r.builds.len(),
        r.programs.len(),
        spread(&slots),
        r.silicon.len()
    ));
    let cores = count_by(r.silicon.iter(), |s| {
        format!("{}/{}/{}", s.platform.name(), s.core, s.arch)
    });
    cx.line(&format!("cores     {}", spread(&cores)));
    let tables: BTreeSet<String> = r.silicon.iter().filter_map(|s| s.blocks_digest()).collect();
    let asics: BTreeSet<Vec<String>> = r.silicon.iter().map(|s| s.asic_ids.clone()).collect();
    cx.line(&format!(
        "hardware  {} distinct block tables; {} distinct ASIC-id lists",
        tables.len(),
        asics.len()
    ));
    if !r.unattributed.is_empty() {
        let u: BTreeMap<String, usize> = r.unattributed.iter().map(|(k, n)| (k.clone(), *n as usize)).collect();
        cx.line(&format!("no product type named, on no product's shelf: {}", spread(&u)));
    }
    cx.line(&format!(
        "product types {} (pkgs: the packages that name the type + those that only lie on its shelf)",
        r.products.len()
    ));
    let by_generation = count_by(r.products.iter(), |p| {
        format!(
            "{}/{}",
            if p.generations.is_empty() {
                "?".to_owned()
            } else {
                p.generations.join("+")
            },
            p.depth.map_or("?", Depth::name)
        )
    });
    cx.line(&format!("  by generation and depth: {}", spread(&by_generation)));
    cx.line("type      gen   depth   platform     pkgs builds versions                 ASIC ids             core          blocks  DSP programs        models");
    for p in &r.products {
        let sets: Vec<_> = p.silicon.iter().filter_map(|i| r.silicon.get(*i)).collect();
        let mut asic: Vec<String> = sets.iter().flat_map(|s| s.asic_ids.iter().cloned()).collect();
        asic.sort();
        asic.dedup();
        let mut cores: Vec<String> = sets.iter().map(|s| s.core.clone()).filter(|c| !c.is_empty()).collect();
        cores.sort();
        cores.dedup();
        let mut blocks: Vec<String> = sets
            .iter()
            .map(|s| s.blocks.len())
            .filter(|n| *n > 0)
            .map(|n| n.to_string())
            .collect();
        blocks.sort();
        blocks.dedup();
        let versions = match (p.versions.first(), p.versions.last()) {
            (Some(a), Some(z)) if a != z => format!("{a}..{z} ({})", p.versions.len()),
            (Some(a), _) => a.clone(),
            _ => "-".to_owned(),
        };
        let dsp = p
            .programs
            .iter()
            .map(|(s, v)| format!("{s}:{}", v.len()))
            .collect::<Vec<_>>()
            .join(" ");
        let on_shelf: u32 = p.shelf_packages.values().sum();
        let packages = if on_shelf == 0 {
            p.packages.values().sum::<u32>().to_string()
        } else {
            format!("{}+{on_shelf}", p.packages.values().sum::<u32>())
        };
        cx.line(&format!(
            "{:<9} {:<5} {:<7} {:<9} {:>7} {:>6} {:<24} {:<20} {:<13} {:<7} {:<19} {}",
            p.designator,
            p.generations.join("+"),
            p.depth.map_or("", Depth::name),
            p.platforms.join(","),
            packages,
            p.builds.len(),
            versions,
            asic.join(" "),
            cores.join(","),
            blocks.join(","),
            dsp,
            p.models.join("; ")
        ));
    }
}

/// `census --check`: both files against their schema, and the packages' images against the image file.
fn check(cx: &mut Ctx<'_>, dir: &Path) -> u8 {
    let (images, packages) = read_files(dir);
    let ri = jsonl::check(&images, FileKind::Images);
    let mut rp = jsonl::check(&packages, FileKind::Packages);
    if let Ok(lib) = Library::read(&images, &packages) {
        let mut missing = 0usize;
        for p in &lib.packages {
            for im in &p.images {
                if !lib.images.contains_key(&im.key) {
                    missing += 1;
                    if rp.findings.len() < jsonl::MAX_FINDINGS {
                        rp.findings.push(format!(
                            "{}!/{}: its image {} has no record in {IMAGES}",
                            p.locator.archive, p.locator.member, im.name
                        ));
                    }
                }
            }
        }
        let _ = missing;
    }
    let ok = ri.ok() && rp.ok();
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.census-check/1",
            "dir": dir.display().to_string(),
            "images": {"records": ri.records, "findings": ri.findings},
            "packages": {"records": rp.records, "findings": rp.findings},
            "ok": ok,
        }));
    } else {
        for (name, r) in [(IMAGES, &ri), (PACKAGES, &rp)] {
            cx.line(&format!(
                "{name}: {}, {}",
                count(r.records, "record"),
                if r.ok() {
                    "as the schema says".to_owned()
                } else {
                    count(r.findings.len(), "finding")
                }
            ));
            for f in &r.findings {
                cx.eline(&format!("  {name}: {f}"));
            }
        }
    }
    if ok { exit::OK } else { exit::FAILURE }
}

/// `census`.
pub(crate) fn census(cx: &mut Ctx<'_>, a: &CensusArgs) -> u8 {
    let dir = match out_dir(a.out.as_deref(), a.library) {
        Ok(d) => d,
        Err(e) => return cx.fail(exit::USAGE, &e),
    };
    let other = a.summary || a.check || a.export.is_some() || a.export_all.is_some();
    let root = match firmwares_root(a.root.as_deref(), a.library) {
        Ok(r) if a.root.is_some() || !other => r,
        Ok(_) => None,
        Err(e) => return cx.fail(exit::USAGE, &e),
    };
    if root.is_none() && !other {
        return cx.fail(
            exit::SKIPPED,
            "no library root: give ROOT, or set the library's variable (NGFXE_FIRMWARES, NGFXE_BB5_FIRMWARES, \
             NGFXE_DCT3_FIRMWARES), or ask for --summary, --check, --export or --export-all",
        );
    }
    if let Some(root) = &root
        && let Err(e) = run(cx, a, root, &dir)
    {
        return cx.fail(exit::FAILURE, &e);
    }
    let mut code = exit::OK;
    if a.check {
        code = check(cx, &dir);
    }
    if a.summary || a.export.is_some() || a.export_all.is_some() {
        let (mut images, mut packages) = read_files(&dir);
        // another library's records beside this one's: one roll-up over both (an image two libraries hold is one
        // record; a package is one place, and the roots' labels keep two libraries' places apart)
        for other in &a.with {
            let (more_images, more_packages) = read_files(other);
            let have: BTreeSet<String> = jsonl::complete_lines(&images)
                .iter()
                .filter_map(|l| jsonl::from_line::<ImageRecord>(l).ok())
                .map(|r| r.key)
                .collect();
            for line in jsonl::complete_lines(&more_images) {
                if jsonl::from_line::<ImageRecord>(line).is_ok_and(|r| !have.contains(&r.key)) {
                    images.push_str(line);
                    images.push('\n');
                }
            }
            for line in jsonl::complete_lines(&more_packages) {
                packages.push_str(line);
                packages.push('\n');
            }
        }
        let lib = match Library::read(&images, &packages) {
            Ok(l) => l,
            Err(e) => return cx.fail(exit::FAILURE, &format!("{}: {e}", dir.display())),
        };
        let r = rollup(&lib);
        if a.summary {
            summary(cx, &dir, &lib, &r);
        }
        if let Some(file) = &a.export {
            if let Err(e) = io::write_file(file, products_tsv(&r).as_bytes(), a.replace, cx.allow_git_tree) {
                return cx.fail(exit::FAILURE, &e);
            }
            cx.eline(&format!(
                "census: {} -> {}",
                count(r.products.len(), "product type"),
                file.display()
            ));
        }
        if let Some(out) = &a.export_all {
            let files: [(&str, String); 4] = [
                ("products.tsv", products_tsv(&r)),
                ("builds.jsonl", builds_jsonl(&lib, &r)),
                ("packages.tsv", packages_tsv(&lib, &r)),
                ("images.tsv", images_tsv(&lib, &r)),
            ];
            for (name, text) in &files {
                let file = out.join(name);
                if let Err(e) = io::write_file(&file, text.as_bytes(), a.replace, cx.allow_git_tree) {
                    return cx.fail(exit::FAILURE, &e);
                }
                cx.eline(&format!(
                    "census: {} -> {}",
                    count(text.lines().count(), "line"),
                    file.display()
                ));
            }
        }
    }
    code
}
