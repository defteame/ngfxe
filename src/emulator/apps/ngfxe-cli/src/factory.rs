// SPDX-License-Identifier: MPL-2.0

//! `ngfxe factory build|variants|list|verify|publish|presign`: the in-process flash image factory
//! (`ngfxe-emu-factory`) over the host. The flags and what each command does: `--help`.
//!
//! - Roots: `--firmwares`, else `NGFXE_FIRMWARES`, else `_firmware/Nokia_DCT4_firmwares` beside the repository this
//!   binary was built in; likewise `--corpus` / `NGFXE_CORPUS` (the sibling `ngfxe-corpus`); `--cache` / `NGFXE_CACHE`,
//!   else the user's cache folder. The images live in the cache's `dies/` (`--dies DIR` names another tree of the same
//!   layout). A root set but missing is an error; a cache inside a git work tree is refused (the images are Nokia's
//!   content).
//! - build: `--jobs` at a time, each from the cache when its key matches; one result line per build. Exit 0 when every
//!   image is ready, 1 when a build failed, 77 when nothing could be built for want of an input. An image built without
//!   a product file (`<build>-bare`) or from a variant ([`variants`](mod@variants): `<build>-<lowest product
//!   code>[-bare]`, an untested variant) is held to its own recorded digest, and its id is taken wherever a BUILD is.
//!   `--installer` builds from a person's own files: the installer is identified by its bytes (opened, never run),
//!   also for a version no build registers (by its product's package rule; an untested version).
//! - verify: each cached image against the one its goldens were recorded on (their shard's `_dies`,
//!   `tests/golden/scenarios/`), or for an image without a product file the digest its build pins. Exit 0 when all are
//!   equal, 1 when one differs, 3 when one is missing.
//! - publish ([`publish`]): a folder of gzip members, stamps and `manifest.json` (`ngfxe.images/1`) that
//!   `ngfxe images fetch` takes on another machine, or straight to an object store (`--s3`, `--index`; [`objects`]),
//!   from the cache or from a published folder (`--from`).
//! - presign ([`objects`]): presigned links for a machine that holds no key (a build server), which publishes its
//!   folder through them (`publish --out DIR --upload LINKS`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use ngfxe_emu_factory::personal::{self, Built};
use ngfxe_emu_factory::{BuildRecipe, FactoryError, FileError, Host, Library, Ready, Stamp, Status};
use ngfxe_host::console::{Console, To};
use ngfxe_host::files::{self, under};
use ngfxe_host::{clock, roots};
use serde_json::{Value, json};

use crate::exit;
use crate::scenario::dies::{DieSource, DieState};

mod objects;
mod publish;
mod variants;

/// The options every factory command takes.
#[derive(clap::Args, Debug, Clone, Default)]
pub(crate) struct Roots {
    /// The data package installers' folder (default: NGFXE_FIRMWARES, else ../_firmware/Nokia_DCT4_firmwares)
    #[arg(long, value_name = "DIR")]
    pub(crate) firmwares: Option<PathBuf>,
    /// The corpus folder (default: NGFXE_CORPUS, else ../ngfxe-corpus)
    #[arg(long, value_name = "DIR")]
    pub(crate) corpus: Option<PathBuf>,
    /// The cache folder; flash images go in its dies/ (default: NGFXE_CACHE, else the user's cache folder)
    #[arg(long, value_name = "DIR")]
    pub(crate) cache: Option<PathBuf>,
    /// The flash images' folder itself, holding <build>/r<N>/final.nor (default: the cache's dies/)
    #[arg(long, value_name = "DIR")]
    pub(crate) dies: Option<PathBuf>,
    /// One JSON document on stdout instead of text
    #[arg(long)]
    pub(crate) json: bool,
}

impl Roots {
    /// The roots the flags name (`ngfxe_host::roots::Given`: the factory's, the runner's and the dies' one spelling).
    pub(crate) fn given(&self) -> roots::Given {
        roots::Given {
            firmwares: self.firmwares.clone(),
            corpus: self.corpus.clone(),
            cache: self.cache.clone(),
            dies: self.dies.clone(),
        }
    }
}

/// `ngfxe factory`'s commands.
#[derive(clap::Subcommand, Debug)]
pub(crate) enum Cmd {
    /// Build flash images (default: every build), reusing the cache when the key matches; or, with --installer, from
    /// your own installer
    Build {
        /// The builds (`ngfxe factory list` names them; <build>-bare is the image without a product file)
        #[arg(value_name = "BUILD")]
        builds: Vec<String>,
        /// Build each image from the installer alone, without a product file (<build>-bare): its permanent memory
        /// starts empty and the phone sets itself up, as a new one does
        #[arg(long, conflicts_with = "pm")]
        no_product_file: bool,
        /// Your own data package installer to build from (identified by its bytes, never run); without --pm, no
        /// product file is used. Given twice for a version whose languages are in a second installer, or whose flash
        /// loader is in another phone's package
        #[arg(long, value_name = "FILE", conflicts_with_all = ["builds", "rebuild", "jobs"])]
        installer: Vec<PathBuf>,
        /// Your own product file (.pm), the permanent memory's starting content; needs --installer
        #[arg(long, value_name = "FILE", requires = "installer")]
        pm: Option<PathBuf>,
        /// Build this variant instead of the tested one: a product code, a group's name or a language pack's letter
        /// (`ngfxe factory variants` lists them); its id is <build>-<lowest product code>, an untested variant
        #[arg(long, value_name = "VARIANT", conflicts_with = "language")]
        variant: Option<String>,
        /// Build the variant that carries this language: its tag (uk), English or own name, or a pack's name (UK00);
        /// refused, listing the candidates, when several carry it
        #[arg(long, value_name = "LANGUAGE")]
        language: Option<String>,
        /// Ignore the cache: build even when the key matches
        #[arg(long)]
        rebuild: bool,
        /// Images built at once (default: NGFXE_JOBS, else 3)
        #[arg(long, value_name = "N")]
        jobs: Option<usize>,
        /// Keep no stage media and logs in work/
        #[arg(long)]
        no_work: bool,
        #[command(flatten)]
        roots: Roots,
    },
    /// Each build's variants: the entries its package's product codes make, their languages, the tested one marked,
    /// each one's image id
    Variants {
        /// The builds (default: every build); their packages from this computer's library
        #[arg(value_name = "BUILD", conflicts_with = "installer")]
        builds: Vec<String>,
        /// Your own data package installer instead, identified by its bytes (never run); given twice for a version of
        /// two installers
        #[arg(long, value_name = "FILE")]
        installer: Vec<PathBuf>,
        #[command(flatten)]
        roots: Roots,
    },
    /// What the cache holds, and from what
    List {
        /// The builds (default: every build)
        #[arg(value_name = "BUILD")]
        builds: Vec<String>,
        #[command(flatten)]
        roots: Roots,
    },
    /// Check each cached flash image against the one its goldens were recorded on (their shard's `_dies`)
    Verify {
        /// The builds (default: every build)
        #[arg(value_name = "BUILD")]
        builds: Vec<String>,
        #[command(flatten)]
        roots: Roots,
    },
    /// Publish flash images for a registry: gzip members, stamps and manifest.json in --out, ready to upload, or
    /// straight to an object store (--s3 and --index; the key in NGFXE_S3_ACCESS_KEY_ID and
    /// NGFXE_S3_SECRET_ACCESS_KEY). Images the cache lacks are built first, unless --no-build. They are Nokia's
    /// firmware: host them privately
    Publish {
        /// The builds (default: every build)
        #[arg(value_name = "BUILD")]
        builds: Vec<String>,
        /// The folder to publish into (made if missing, its files kept; never inside a git work tree)
        #[arg(long, value_name = "DIR", required_unless_present = "s3", conflicts_with = "s3")]
        out: Option<PathBuf>,
        /// Then send the folder through presigned links (an ngfxe.links/1 file from `ngfxe factory presign`), its
        /// manifest last, from a machine that holds no key; needs --out
        #[arg(long, value_name = "LINKS", requires = "out")]
        upload: Option<PathBuf>,
        /// The files bucket, http(s)://ENDPOINT/BUCKET (S3 API): each member and stamp written once under
        /// files/<sha256> (a key holding other bytes fails), then its index entry; never an environment's offer
        #[arg(long, value_name = "URL", requires = "index")]
        s3: Option<String>,
        /// The private index, http(s)://ENDPOINT/BUCKET/PREFIX: an entry per image; needs --s3
        #[arg(long, value_name = "URL", requires = "s3")]
        index: Option<String>,
        /// The store's region (default: NGFXE_S3_REGION, else auto); needs --s3
        #[arg(long, value_name = "REGION", requires = "s3")]
        region: Option<String>,
        /// Publish an already published folder instead of the cache: a folder, or a store's prefix
        /// (http(s)://ENDPOINT/BUCKET/PREFIX, read with the same key). Each image is checked against its build's
        /// recorded image and its entry made again; needs --s3
        #[arg(long, value_name = "DIR|URL", requires = "s3")]
        from: Option<String>,
        /// Say what would be written and write nothing; needs --s3
        #[arg(long, requires = "s3")]
        dry_run: bool,
        /// Publish only what the cache holds: build nothing
        #[arg(long)]
        no_build: bool,
        /// Fail an image that is to bring a translator's profile and has none, instead of publishing it without; with
        /// --upload nothing is then sent
        #[arg(long, conflicts_with = "from")]
        require_profile: bool,
        /// Images built at once (default: NGFXE_JOBS, else 3)
        #[arg(long, value_name = "N")]
        jobs: Option<usize>,
        #[command(flatten)]
        roots: Roots,
    },
    /// Presigned links (an ngfxe.links/1 file) for a machine that holds no key, such as a build server: each build's
    /// image member and stamp, and manifest.json. The key comes from NGFXE_S3_ACCESS_KEY_ID and
    /// NGFXE_S3_SECRET_ACCESS_KEY; a link is a bearer credential while it lasts, so the file is never printed
    Presign {
        /// The builds (default: every build, unless --name names files)
        #[arg(value_name = "BUILD")]
        builds: Vec<String>,
        /// Where the links point, http(s)://ENDPOINT/BUCKET/PREFIX (a staging prefix of the private bucket)
        #[arg(long, value_name = "URL")]
        s3: String,
        /// The file the links are written to
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
        /// Links to read (GET) instead of to write (PUT)
        #[arg(long)]
        get: bool,
        /// Seconds the links work for (at most 604800, a week)
        #[arg(long, value_name = "SECONDS", default_value_t = 3600)]
        expires: u32,
        /// A link for this file name too (repeatable)
        #[arg(long = "name", value_name = "NAME")]
        names: Vec<String>,
        /// The store's region (default: NGFXE_S3_REGION, else auto)
        #[arg(long, value_name = "REGION")]
        region: Option<String>,
    },
}

// ---------------------------------------------------------------------------------------------------------------
// the roots

/// The resolved roots.
pub(crate) struct Resolved {
    firmwares: Option<PathBuf>,
    corpus: Option<PathBuf>,
    /// The dies' tree.
    pub(crate) dies: PathBuf,
}

/// The dies' tree: `--dies`, else the cache's `dies/` (`--cache`, else `NGFXE_CACHE`, else the user's cache
/// directory); refused inside a git work tree when it is to be written.
pub(crate) fn dies_root(cache: Option<&PathBuf>, dies: Option<&PathBuf>, writing: bool) -> Result<PathBuf, String> {
    let dies = match dies {
        Some(d) => d.clone(),
        None => {
            let cache = match cache {
                Some(c) => c.clone(),
                None => roots::cache().map_err(|_| "no cache directory: set NGFXE_CACHE")?,
            };
            cache.join("dies")
        }
    };
    if writing && files::inside_git_tree(&dies) {
        return Err(format!(
            "refusing to write {}: it is inside a git work tree (a flash image is Nokia's firmware)",
            dies.display()
        ));
    }
    Ok(dies)
}

/// The roots of `r`; the dies' tree refused inside a git work tree when it is to be written.
pub(crate) fn resolve(r: &roots::Given, writing: bool) -> Result<Resolved, String> {
    let firmwares = roots::flag_or_resolve(r.firmwares.as_deref(), roots::Root::Firmwares)?;
    let corpus = roots::flag_or_resolve(r.corpus.as_deref(), roots::Root::Corpus)?;
    let dies = dies_root(r.cache.as_ref(), r.dies.as_ref(), writing)?;
    Ok(Resolved {
        firmwares,
        corpus,
        dies,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// the host

enum Msg {
    Line(String),
    Done(usize, Result<Ready, FactoryError>),
}

/// The factory's host over the file system: the roots read, the dies' tree written (atomically: a temporary sibling,
/// then a rename).
struct FsHost<'a> {
    roots: &'a Resolved,
    t0: Instant,
    tx: Option<mpsc::Sender<Msg>>,
}

fn read_root(root: Option<&PathBuf>, what: &str, rel: &str) -> Result<Vec<u8>, FileError> {
    let Some(dir) = root else {
        return Err(FileError::Absent(format!("no {what} root")));
    };
    let p = under(dir, rel);
    if !p.is_file() {
        return Err(FileError::Absent(p.display().to_string()));
    }
    std::fs::read(&p).map_err(|e| FileError::Unreadable(format!("{}: {e}", p.display())))
}

impl FsHost<'_> {
    fn path(&self, rel: &str) -> PathBuf {
        under(&self.roots.dies, rel)
    }
}

/// The time now, `YYYY-MM-DDTHH:MM:SSZ` ([`ngfxe_host::clock::Utc`]); empty while the clock reads before 1970.
pub(crate) fn now_utc() -> String {
    clock::unix_now().map(|t| clock::Utc(t).to_string()).unwrap_or_default()
}

impl Host for FsHost<'_> {
    fn firmware(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        read_root(self.roots.firmwares.as_ref(), "firmwares", rel)
    }

    fn corpus(&self, rel: &str) -> Result<Vec<u8>, FileError> {
        read_root(self.roots.corpus.as_ref(), "corpus", rel)
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(rel)).ok()
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let p = self.path(rel);
        files::write_atomic(&p, &files::process_tmp(&p), bytes).map_err(|e| e.to_string())
    }

    fn remove(&self, rel: &str) {
        let _ = std::fs::remove_file(self.path(rel));
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.t0.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn timestamp(&self) -> String {
        now_utc()
    }

    fn say(&self, line: &str) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Line(line.to_owned()));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the commands

/// This computer's library (`ngfxe_host::library`'s index beside the data roots: where the registered builds' files
/// sit under the two roots, by digest), as the factory reads it ([`crate::library::this_computer`]).
fn this_computer() -> &'static dyn Library {
    crate::library::this_computer()
}

/// The recipe the image id `name` names (a registered build's id: its reference recipe; `<build>-bare`: its recipe
/// without a product file), with its files where this computer's library keeps them. A variant's id names none here:
/// its recipe comes from its package's table (`build` and `list` read it, [`variants`]).
pub(crate) fn recipe(name: &str) -> Option<BuildRecipe> {
    ngfxe_emu_factory::recipe(name, this_computer())
}

/// The recipes named (every registered build's reference recipe when none is), or the unknown names.
pub(crate) fn recipes(names: &[String]) -> Result<Vec<BuildRecipe>, Vec<String>> {
    if names.is_empty() {
        return Ok(ngfxe_emu_factory::recipes(this_computer()));
    }
    let unknown: Vec<String> = names.iter().filter(|n| recipe(n).is_none()).cloned().collect();
    if !unknown.is_empty() {
        return Err(unknown);
    }
    Ok(names.iter().filter_map(|n| recipe(n)).collect())
}

/// The id of the die of `name` laid without a product file: `<build>-bare` (a name that is one already, itself).
pub(crate) fn bare_id(name: &str) -> String {
    use ngfxe_catalogue::ids::{die_id, parse_die_id};
    die_id(parse_die_id(name).0, ngfxe_desc::PmSource::Bare)
}

/// The recipes without a product file of the builds named (of every registered build that has one, when none is
/// named), or the names that have none: an unknown name, or a build whose phone is not known to start without its
/// product file.
pub(crate) fn recipes_bare(names: &[String]) -> Result<Vec<BuildRecipe>, Vec<String>> {
    if names.is_empty() {
        return Ok(ngfxe_emu_factory::recipes_bare(this_computer()));
    }
    let unknown: Vec<String> = names
        .iter()
        .filter(|n| recipe(&bare_id(n)).is_none())
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(unknown);
    }
    Ok(names.iter().filter_map(|n| recipe(&bare_id(n))).collect())
}

/// What an image's digest is checked against: a reference image against the goldens' image, one without a product
/// file against its own recorded digest.
fn of_record(r: &BuildRecipe) -> &'static str {
    if r.pm.is_some() {
        "the goldens'"
    } else {
        "its digest of record"
    }
}

/// The names build, list and verify take when none is given: every registered build's reference recipe, each followed
/// by its recipe without a product file where the cache holds that image's stamp.
fn recipes_held(host: &dyn Host) -> Vec<BuildRecipe> {
    let mut out = Vec::new();
    for r in ngfxe_emu_factory::recipes(this_computer()) {
        let bare = recipe(&bare_id(&r.build));
        let one = bare.as_ref().is_some_and(|b| b.build == r.build);
        out.push(r);
        // a build laid without a product file has one die, its bare id naming it too: listed once
        if let Some(b) = bare
            && !one
            && ngfxe_emu_factory::read_stamp(host, &b.build).is_some()
        {
            out.push(b);
        }
    }
    out
}

/// Dies built at once by default: `NGFXE_JOBS`, else 3.
pub(crate) fn jobs_default() -> usize {
    roots::jobs().ok().flatten().unwrap_or(3)
}

fn short(sha: &str) -> &str {
    sha.get(..16).unwrap_or(sha)
}

/// One stamp's JSON summary: stage A and FINAL for the S40 lay's die, the lay for the image lay's.
fn stamp_json(s: &Stamp, path: &Path) -> Value {
    let mut v = json!({
        "die": {"path": path.display().to_string(), "sha256": s.die.image.sha256, "golden": s.die.golden},
        "stage_a": s.stage_a.as_ref().map(|a| json!({"send_at": a.send_at,
                    "before_extract_from": a.before_extract_from, "step_0x45": a.step_0x45, "result": a.result,
                    "files": a.files, "sha256": a.sha256})),
        "final": s.final_lay.as_ref().map(|f| json!({"sha256": f.sha256})),
        "stage_c": s.stage_c.as_ref().map(|c| json!({"off_at": c.off_at, "sha256": c.sha256})),
        "mcu": s.mcu.how,
        "recipe_digest": s.recipe_digest,
        "millis": s.host.millis,
    });
    if let Some(l) = &s.lay {
        v["lay"] = json!({"procedure": l.procedure, "window": l.window, "content": l.content, "pmm_area": l.pmm_area,
                          "sha256": l.sha256});
    }
    if let Some(b) = &s.bringup {
        v["bringup"] = json!({"lacks": b.lacks, "nand": b.nand});
    }
    v
}

/// How an image's making ended: its first start's power-off, or its first boot's, where it had one (the WD2
/// procedure's), else the factory set answered and the phone off at its step, or (a bring-up image) nothing booted.
pub(crate) fn ended(s: &Stamp) -> String {
    if let Some(f) = &s.first_start {
        return format!("its first start's questions answered, off at step {}", f.off_at);
    }
    if let Some(f) = &s.first_boot {
        return format!("the first boot formatted its C: drive, off at step {}", f.off_at);
    }
    match &s.stage_c {
        Some(c) => format!("the factory set answered, off at step {}", c.off_at),
        None if s.is_bringup() => String::from("nothing booted: a bring-up die, never published"),
        None => String::from("no stage C recorded"),
    }
}

/// Where the phone went off, in a result line: `off at <step>` (its first start's or first boot's where it had one), or
/// a bring-up die's word.
fn off_short(s: &Stamp) -> String {
    if let Some(f) = &s.first_start {
        return format!("off at {}", f.off_at);
    }
    if let Some(f) = &s.first_boot {
        return format!("off at {}", f.off_at);
    }
    match &s.stage_c {
        Some(c) => format!("off at {}", c.off_at),
        None if s.is_bringup() => String::from("bring-up"),
        None => String::from("no stage C"),
    }
}

/// What an image's first stage left: the S40 lay's extraction (`0x45 result 1 at <step>; <n> files`, or in a listing
/// `0x45 result 1 at step <step>, <n> files`), or the image lay's single laying (`laid at once by dct4-image r1`).
fn first_stage(s: &Stamp, listing: bool) -> String {
    match (&s.stage_a, &s.lay) {
        (Some(a), _) if listing => format!("0x45 result {} at step {}, {} files", a.result, a.step_0x45, a.files),
        (Some(a), _) => format!("0x45 result {} at {}; {} files", a.result, a.step_0x45, a.files),
        (None, Some(l)) => format!("laid at once by {}", l.procedure),
        (None, None) => String::from("no first stage recorded"),
    }
}

/// Each recipe of `list` cached or made, `jobs` at a time; the stages' lines to `say` as they come. Per recipe, its
/// result and when it finished (ms since the start).
pub(crate) fn ensure_many(
    list: &[BuildRecipe],
    r: &Resolved,
    opts: &ngfxe_emu_factory::Options,
    jobs: usize,
    say: &mut dyn FnMut(&str),
) -> (Vec<Option<Result<Ready, FactoryError>>>, Vec<u128>) {
    let n = list.len();
    let t0 = Instant::now();
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<Result<Ready, FactoryError>>> = (0..n).map(|_| None).collect();
    let mut finished_ms: Vec<u128> = vec![0; n];
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel::<Msg>();
        for _ in 0..jobs.clamp(1, n.max(1)) {
            let tx = tx.clone();
            let next = &next;
            s.spawn(move || {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(recipe) = list.get(i) else { break };
                    let host = FsHost {
                        roots: r,
                        t0: Instant::now(),
                        tx: Some(tx.clone()),
                    };
                    let res = ngfxe_emu_factory::ensure(recipe, &host, opts);
                    let _ = tx.send(Msg::Done(i, res));
                }
            });
        }
        drop(tx);
        for m in rx {
            match m {
                Msg::Line(l) => say(&l),
                Msg::Done(i, res) => {
                    if let (Some(slot), Some(ms)) = (results.get_mut(i), finished_ms.get_mut(i)) {
                        *slot = Some(res);
                        *ms = t0.elapsed().as_millis();
                    }
                }
            }
        }
    });
    (results, finished_ms)
}

/// The translator's profile the image of `recipe` brings ([`ngfxe_emu_factory::profile`]), made where the cache has none
/// of its die. Why there is none is said, and the image is published without it.
pub(crate) fn bring_profile(recipe: &BuildRecipe, r: &Resolved, say: &mut dyn FnMut(&str)) {
    use ngfxe_emu_factory::{profile, profile_path};
    let host = FsHost {
        roots: r,
        t0: Instant::now(),
        tx: None,
    };
    let b = &recipe.build;
    let there = host.read(&profile_path(b)).zip(profile::image(recipe, &host));
    if there.is_some_and(|(p, image)| {
        let media: Vec<&[u8]> = image.iter().map(Vec::as_slice).collect();
        profile::check(recipe.board, &media, &p).is_ok()
    }) {
        return;
    }
    say(&format!(
        "[{b}] the translator's profile: a session of the finished die, as a person's first"
    ));
    match profile::make(recipe, &host) {
        Ok(p) => say(&format!(
            "[{b}] the translator's profile: {} bytes in {} s",
            p.len(),
            host.now_ms() / 1000
        )),
        Err(why) => say(&format!("[{b}] no translator's profile: {why}")),
    }
}

/// The scenario command's dies ([`DieSource`]): this program's die factory and its cache.
pub(crate) struct FactoryDies;

impl DieSource for FactoryDies {
    fn ensure(
        &self,
        builds: &[String],
        source: ngfxe_desc::PmSource,
        roots: &roots::Given,
        jobs: usize,
        say: &mut dyn FnMut(&str),
    ) -> Result<(PathBuf, Vec<(String, DieState)>), String> {
        ensure_dies(builds, source, roots, jobs, say)
    }

    fn behaviour(&self, build: &str) -> Option<u32> {
        let id = ngfxe_catalogue::ids::read_die_id(build);
        let (_, b) = ngfxe_catalogue::CATALOGUE.build(id.build)?;
        ngfxe_emu_factory::behaviour_of_board(b.pins?.board.id)
    }
}

/// The images of `builds` (`build_images.ensure_many`), each laid from `source` (its reference image from its product
/// file, or `<build>-bare` without one): from the cache when its key matches, else made by the in-process factory,
/// `jobs` at a time, the stages' lines to `say`. Returns the images' root and each build's state, under the build's
/// own name.
///
/// # Errors
/// The roots do not resolve.
fn ensure_dies(
    builds: &[String],
    source: ngfxe_desc::PmSource,
    roots: &roots::Given,
    jobs: usize,
    say: &mut dyn FnMut(&str),
) -> Result<(PathBuf, Vec<(String, DieState)>), String> {
    let r = resolve(roots, true)?;
    let mut out: Vec<(String, DieState)> = Vec::new();
    let mut names: Vec<&String> = Vec::new();
    let mut list: Vec<BuildRecipe> = Vec::new();
    for b in builds {
        match recipe(&ngfxe_catalogue::ids::die_id(b, source)) {
            Some(rec) => {
                names.push(b);
                list.push(rec);
            }
            // a build whose product's package rule does not list the source: its dies take a product file
            None if recipe(b).is_some() => out.push((
                b.clone(),
                DieState::Failed(format!(
                    "{b} is not built without a product file: the phone is not known to start without one"
                )),
            )),
            None => out.push((b.clone(), DieState::Failed(format!("{b} is not a factory recipe")))),
        }
    }
    let opts = ngfxe_emu_factory::Options {
        rebuild: false,
        keep_work: false,
    };
    let (mut results, _) = ensure_many(&list, &r, &opts, jobs, say);
    for (i, rec) in list.iter().enumerate() {
        let state = match results.get_mut(i).and_then(Option::take) {
            Some(Ok(ready)) => DieState::Ready {
                path: under(&r.dies, &ngfxe_emu_factory::die_path(&rec.build)),
                sha256: ready.stamp.die.image.sha256.clone(),
            },
            Some(Err(FactoryError::Absent(why))) => DieState::Absent(why),
            Some(Err(e)) => DieState::Failed(e.to_string()),
            None => DieState::Failed(String::from("the worker stopped")),
        };
        out.push((names.get(i).map_or_else(|| rec.build.clone(), |b| (*b).clone()), state));
    }
    Ok((r.dies, out))
}

/// The notes of an image that does not run fully with a DSP implementation a run may choose (`--dsp hle`, `--dsp
/// lle`), from its product's package rule (`ngfxe_catalogue::dsp::limit_note`): printed once, after its result line.
fn limit_notes(die: &str) -> Vec<String> {
    [ngfxe_desc::DspImpl::Hle, ngfxe_desc::DspImpl::Lle]
        .into_iter()
        .filter_map(|d| ngfxe_catalogue::dsp::limit_note(die, d))
        .map(|n| format!("  note   {n}"))
        .collect()
}

/// The mark of the image `build` as the result line spells it (`ngfxe_emu_factory::variant::mark`, upper case), where
/// its stamp's word against a recorded digest would be `UNVERIFIED`.
fn mark_word(build: &str) -> Option<String> {
    ngfxe_emu_factory::variant::mark(build).map(str::to_uppercase)
}

/// What an image's mark means, in the factory's words (`ngfxe_emu_factory::variant::not_trialled`, `not_tested`,
/// `not_fully_tested`).
fn mark_words(r: &BuildRecipe) -> Option<String> {
    let m = ngfxe_emu_factory::variant::mark(&r.build)?;
    let build = ngfxe_catalogue::ids::parse_die_id(&r.build).0;
    Some(if m == ngfxe_emu_factory::NOT_TESTED {
        let model = ngfxe_emu_factory::unlisted::Unlisted::by_id(build)
            .map_or_else(|| r.product.clone(), |u| String::from(u.model()));
        ngfxe_emu_factory::variant::not_tested(&model, &r.firmware)
    } else if m == ngfxe_emu_factory::NOT_FULLY_TESTED {
        // the model as the unlisted version's words name it (`6020`)
        let model = ngfxe_catalogue::CATALOGUE
            .build(build)
            .and_then(|(p, _)| p.names.first())
            .map_or_else(|| r.product.clone(), |n| String::from(n.trim_start_matches("Nokia ")));
        ngfxe_emu_factory::variant::not_fully_tested(&model, &r.firmware)
    } else {
        ngfxe_emu_factory::variant::not_trialled(&r.firmware)
    })
}

/// One ready die's result line.
fn ready_line(status: &str, build: &str, path: &Path, s: &Stamp) -> String {
    format!(
        "  {:<6} {:<10} {}  ({}; {}; die {} {})",
        status.to_uppercase(),
        build,
        path.display(),
        first_stage(s, false),
        off_short(s),
        short(&s.die.image.sha256),
        match s.die.golden.as_str() {
            "equal" => String::from("EQUAL"),
            // an unverified recipe has no recorded digest to differ from: its mark says how far it is known
            "unverified" => mark_word(build).unwrap_or_else(|| String::from("UNVERIFIED")),
            _ => String::from("DIFFERS"),
        },
    )
}

/// A person's files for a build: the installer (or a version's two) and, when they have one, the product file, each
/// with its name.
struct Given {
    installers: Vec<variants::Installer>,
    pm: Option<(String, Vec<u8>)>,
}

/// The recipe a person's files make of `build` (a name [`personal::identify`] gave): a registered build's, else a
/// version no build registers (`ngfxe_emu_factory::unlisted::from_installer`, the reference variant's entry of its
/// package's table); without a product file, its recipe without one where its product's rule lays one.
fn recipe_from_files(build: &str, given: &Given) -> Result<BuildRecipe, FactoryError> {
    let rec = match ngfxe_emu_factory::find(build) {
        Some(rec) => rec,
        None => variants::holding(build, &given.installers)
            .and_then(|(name, bytes)| {
                let pm = given.pm.as_ref().map(|(_, b)| b.as_slice());
                ngfxe_emu_factory::unlisted::from_installer(name, bytes, build, pm, None)
            })
            .map_err(|e| FactoryError::failed(ngfxe_emu_factory::Stage::Inputs, e))?,
    };
    match &given.pm {
        Some(_) => Ok(rec),
        None => personal::without_product_file(&rec),
    }
}

/// One build from a person's files into the dies' tree, the stages' lines to `say` as they come.
fn build_one_from_files(
    rec: &BuildRecipe,
    given: &Given,
    r: &Resolved,
    say: &mut dyn FnMut(&str),
) -> Result<Built, FactoryError> {
    let (rec, packages) = personal::packages(rec, &given.installers)
        .map_err(|e| FactoryError::failed(ngfxe_emu_factory::Stage::Inputs, e))?;
    let (tx, rx) = mpsc::channel::<Msg>();
    std::thread::scope(|s| {
        let job = s.spawn(move || {
            // the host lives as long as the build: its end closes the lines
            let host = FsHost {
                roots: r,
                t0: Instant::now(),
                tx: Some(tx),
            };
            personal::build_package(&rec, packages, given.pm.as_ref().map(|(_, b)| b.clone()), &host)
        });
        for m in rx {
            if let Msg::Line(l) = m {
                say(&l);
            }
        }
        job.join().unwrap_or_else(|_| {
            Err(FactoryError::failed(
                ngfxe_emu_factory::Stage::Cache,
                "the build stopped",
            ))
        })
    })
}

/// `build --installer FILE… [--pm FILE] [--variant V | --language L]`: builds what a person's own installer (or a
/// version's two) holds into the images' tree, as the variant `wanted` where one is named.
fn build_from_files(
    installers: &[PathBuf],
    pm: Option<&Path>,
    wanted: Option<variants::Wanted<'_>>,
    roots: &Roots,
    con: &mut Console,
) -> u8 {
    let fail = |con: &mut Console, why: &str, code: u8| {
        con.line(To::Err, &format!("ngfxe factory: {why}"));
        code
    };
    let r = match resolve(&roots.given(), true) {
        Ok(r) => r,
        Err(e) => return fail(con, &e, exit::REJECTED),
    };
    let read = |p: &Path| variants::read(p);
    let all = installers.iter().map(|p| read(p)).collect::<Result<Vec<_>, _>>();
    let given = match all.and_then(|i| Ok((i, pm.map(read).transpose()?))) {
        Ok((installers, pm)) => Given { installers, pm },
        Err(e) => return fail(con, &e, exit::REJECTED),
    };
    // each identified, and the builds they are installers of
    let mut builds: Vec<String> = Vec::new();
    let mut lines = Vec::new();
    for (path, (name, bytes)) in installers.iter().zip(&given.installers) {
        use ngfxe_emu_factory::support::FileRole;
        let what = personal::identify(name, bytes);
        lines.push(format!("installer {} -- {}", path.display(), what.what));
        match what.role {
            Some(FileRole::Installer | FileRole::VariantInstaller) => {}
            // another phone's package goes beside the phone's own, which names the build
            Some(FileRole::LoaderPackage) => continue,
            _ => return fail(con, &format!("{}: {}", path.display(), what.what), exit::USAGE),
        }
        let new: Vec<String> = what.builds.into_iter().filter(|b| !builds.contains(b)).collect();
        builds.extend(new);
    }
    if builds.is_empty() {
        return fail(con, &lines.join("; "), exit::USAGE);
    }
    if !roots.json {
        for l in &lines {
            con.line(To::Out, l);
        }
        con.line(To::Out, &format!("dies      {}", r.dies.display()));
        con.flush();
    }
    let reader = FsHost {
        roots: &r,
        t0: Instant::now(),
        tx: None,
    };
    let t0 = Instant::now();
    let (mut failed, mut rows) = (0usize, Vec::new());
    for build in &builds {
        let built = recipe_from_files(build, &given)
            .and_then(|rec| match wanted {
                None => Ok(rec),
                Some(w) => variants::chosen_in(&rec, w, &given.installers, &ngfxe_emu_factory::NoLibrary)
                    .map_err(|e| FactoryError::failed(ngfxe_emu_factory::Stage::Inputs, e)),
            })
            .and_then(|rec| {
                let b = build_one_from_files(&rec, &given, &r, &mut |l| {
                    if !roots.json {
                        con.line(To::Out, l);
                        con.flush();
                    }
                })?;
                Ok((rec, b))
            });
        match built {
            Ok((rec, b)) => {
                let path = under(&r.dies, &b.die);
                let status = if b.cached { "cached" } else { "built" };
                let stamp = ngfxe_emu_factory::read_stamp(&reader, &rec.build);
                if !roots.json {
                    con.line(
                        To::Out,
                        &match &stamp {
                            Some(s) => ready_line(status, &rec.build, &path, s),
                            None => format!(
                                "  {:<6} {:<10} {}  (die {})",
                                status.to_uppercase(),
                                rec.build,
                                path.display(),
                                short(&b.sha256)
                            ),
                        },
                    );
                    con.line(
                        To::Out,
                        &match (rec.die(), b.reference, mark_words(&rec)) {
                            (Some(_), true, _) => format!("         byte for byte {}", die_of_record(&rec)),
                            (Some(d), false, _) => format!("         NOT {} ({})", die_of_record(&rec), short(d)),
                            // how far it is known: an untested variant or version
                            (None, _, Some(words)) => format!("         {words}"),
                            (None, _, None) => {
                                String::from("         a build nobody verified: no digest of record to hold it to")
                            }
                        },
                    );
                    for n in limit_notes(&rec.build) {
                        con.line(To::Out, &n);
                    }
                }
                if rec.die().is_some() && !b.reference {
                    failed += 1;
                }
                let mut v = stamp.as_ref().map_or_else(|| json!({}), |s| stamp_json(s, &path));
                v["build"] = json!(rec.build);
                v["status"] = json!(status);
                v["sha256"] = json!(b.sha256);
                v["of_record"] = json!(b.reference);
                if let Some(m) = ngfxe_emu_factory::variant::mark(&rec.build) {
                    v["trial"] = json!(m);
                }
                rows.push(v);
            }
            Err(e) => {
                failed += 1;
                if !roots.json {
                    con.line(To::Out, &format!("  FAIL   {build:<10} {e}"));
                }
                rows.push(json!({"build": build, "status": "failed", "why": e.to_string()}));
            }
        }
    }
    let code = if failed > 0 { exit::FAILURE } else { exit::OK };
    if roots.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.factory/1", "command": "build", "installer": paths(installers),
                    "millis": t0.elapsed().as_millis(), "builds": rows, "exit": code}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "factory: {} ready, {failed} failed in {:.1} s (from {})",
                builds.len().saturating_sub(failed),
                t0.elapsed().as_secs_f64(),
                variants::names(&given.installers)
            ),
        );
    }
    code
}

/// The paths `installers`, as one value.
fn paths(installers: &[PathBuf]) -> String {
    let all: Vec<String> = installers.iter().map(|p| p.display().to_string()).collect();
    all.join("; ")
}

/// The image a recipe's recorded digest names: for a reference recipe, the image the goldens were recorded on; for a
/// recipe without a product file, the image the tests run for that.
fn die_of_record(r: &BuildRecipe) -> &'static str {
    if r.pm.is_some() {
        "the reference image"
    } else {
        "the image the tests run for a build without a product file"
    }
}

#[allow(clippy::too_many_arguments)] // the command's flags, as clap gives them
fn build(
    builds: &[String],
    no_product_file: bool,
    wanted: Option<variants::Wanted<'_>>,
    rebuild: bool,
    jobs: Option<usize>,
    no_work: bool,
    roots: &Roots,
    con: &mut Console,
) -> u8 {
    // a variant's die id (`<build>-<code>[-bare]`): its build's recipe of the source, the variant named by its slug
    // once the roots are known
    let (bases, slugs): (Vec<String>, Vec<Option<String>>) = builds
        .iter()
        .map(|n| {
            let d = ngfxe_catalogue::ids::read_die_id(n);
            match d.variant {
                Some(v) => (ngfxe_catalogue::ids::die_id(d.build, d.source), Some(String::from(v))),
                None => (n.clone(), None),
            }
        })
        .unzip();
    let builds = &bases;
    let list = match if no_product_file {
        recipes_bare(builds)
    } else {
        recipes(builds)
    } {
        Ok(l) => l,
        Err(u)
            if no_product_file
                && u.iter()
                    .all(|n| recipe(ngfxe_catalogue::ids::parse_die_id(n).0).is_some()) =>
        {
            con.line(
                To::Err,
                &format!(
                    "ngfxe factory: {} cannot be built without a product file: the phone is not known to start \
                     without one",
                    u.join(", ")
                ),
            );
            return exit::USAGE;
        }
        Err(u) => {
            con.line(To::Err, &format!("ngfxe factory: unknown build(s) {}", u.join(", ")));
            return exit::USAGE;
        }
    };
    let r = match resolve(&roots.given(), true) {
        Ok(r) => r,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe factory: {e}"));
            return exit::REJECTED;
        }
    };
    // another variant of a build: named by its die id's slug, or by --variant/--language for each; its package's table
    // read, the entry named, its recipe
    let mut chosen = Vec::new();
    for (i, rec) in list.into_iter().enumerate() {
        let slug = slugs.get(i).cloned().flatten();
        let w = slug.as_deref().map(variants::Wanted::Named).or(wanted);
        match w {
            None => chosen.push(rec),
            Some(w) => match variants::chosen(&rec, w, r.firmwares.as_deref()) {
                Ok(v) => chosen.push(v),
                Err(e) => {
                    con.line(To::Err, &format!("ngfxe factory: {}: {e}", rec.build));
                    return exit::USAGE;
                }
            },
        }
    }
    let list = chosen;
    let show = |p: &Option<PathBuf>| {
        p.as_ref()
            .map_or_else(|| String::from("(absent)"), |p| p.display().to_string())
    };
    let lib = crate::library::this_computer();
    if lib.broken {
        con.line(
            To::Err,
            &format!("ngfxe factory: {}", lib.absent.clone().unwrap_or_default()),
        );
        return exit::REJECTED;
    }
    if !roots.json {
        con.line(To::Out, &format!("firmwares {}", show(&r.firmwares)));
        con.line(To::Out, &format!("corpus    {}", show(&r.corpus)));
        con.line(To::Out, &format!("dies      {}", r.dies.display()));
        if let Some(why) = &lib.absent {
            con.line(
                To::Out,
                &format!(
                    "library   {why}: without it, builds are looked up by file name and those not found are skipped"
                ),
            );
        }
        con.flush();
    }
    let opts = ngfxe_emu_factory::Options {
        rebuild,
        keep_work: !no_work,
    };
    let n = list.len();
    let jobs = jobs.unwrap_or_else(jobs_default).clamp(1, n.max(1));
    let t0 = Instant::now();
    let (mut results, finished_ms) = ensure_many(&list, &r, &opts, jobs, &mut |l| {
        if !roots.json {
            con.line(To::Out, l);
            con.flush();
        }
    });
    let (mut failed, mut skipped, mut rows) = (0usize, 0usize, Vec::new());
    for (i, recipe) in list.iter().enumerate() {
        let path = under(&r.dies, &ngfxe_emu_factory::die_path(&recipe.build));
        match results.get_mut(i).and_then(Option::take) {
            Some(Ok(ready)) => {
                let s = &ready.stamp;
                let status = match ready.status {
                    Status::Cached => "cached",
                    Status::Built => "built",
                };
                if !roots.json {
                    con.line(To::Out, &ready_line(status, &recipe.build, &path, s));
                    for n in limit_notes(&recipe.build) {
                        con.line(To::Out, &n);
                    }
                }
                let mut v = stamp_json(s, &path);
                v["build"] = json!(recipe.build);
                v["status"] = json!(status);
                v["finished_ms"] = json!(finished_ms.get(i).copied().unwrap_or(0));
                rows.push(v);
            }
            Some(Err(FactoryError::Absent(why))) => {
                skipped += 1;
                if !roots.json {
                    con.line(To::Out, &format!("  SKIP   {:<10} {why}", recipe.build));
                }
                rows.push(json!({"build": recipe.build, "status": "skipped", "why": why}));
            }
            Some(Err(e)) => {
                failed += 1;
                if !roots.json {
                    con.line(To::Out, &format!("  FAIL   {:<10} {e}", recipe.build));
                }
                rows.push(json!({"build": recipe.build, "status": "failed", "why": e.to_string()}));
            }
            None => {
                failed += 1;
                rows.push(json!({"build": recipe.build, "status": "failed", "why": "the worker stopped"}));
            }
        }
    }
    let code = if failed > 0 {
        exit::FAILURE
    } else if skipped == n {
        exit::SKIPPED
    } else {
        exit::OK
    };
    if roots.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.factory/1", "command": "build", "jobs": jobs,
                    "millis": t0.elapsed().as_millis(), "builds": rows, "exit": code}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "factory: {} ready, {failed} failed, {skipped} skipped in {:.1} s ({jobs} at a time)",
                n - failed - skipped,
                t0.elapsed().as_secs_f64()
            ),
        );
    }
    code
}

fn list(builds: &[String], roots: &Roots, con: &mut Console) -> u8 {
    // a variant's die id: listed by `variants::list` with the build's other variants' dies
    let reference: Vec<String> = builds
        .iter()
        .filter(|n| ngfxe_catalogue::ids::read_die_id(n).variant.is_none())
        .cloned()
        .collect();
    let named = match recipes(&reference) {
        Ok(l) => l,
        Err(u) => {
            con.line(To::Err, &format!("ngfxe factory: unknown build(s) {}", u.join(", ")));
            return exit::USAGE;
        }
    };
    let r = match resolve(&roots.given(), false) {
        Ok(r) => r,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe factory: {e}"));
            return exit::REJECTED;
        }
    };
    let host = FsHost {
        roots: &r,
        t0: Instant::now(),
        tx: None,
    };
    // with no name: every build, and after it its die laid without a product file where the cache holds one
    let list = if builds.is_empty() {
        recipes_held(&host)
    } else if reference.is_empty() {
        Vec::new()
    } else {
        named
    };
    let mut rows = Vec::new();
    if !roots.json {
        con.line(To::Out, &format!("dies      {}", r.dies.display()));
    }
    for recipe in list {
        let path = under(&r.dies, &ngfxe_emu_factory::die_path(&recipe.build));
        match ngfxe_emu_factory::read_stamp(&host, &recipe.build) {
            None => {
                if !roots.json {
                    con.line(
                        To::Out,
                        &format!("  {:<10} -- not built ({})", recipe.build, recipe.title),
                    );
                }
                rows.push(json!({"build": recipe.build, "title": recipe.title, "built": false}));
            }
            Some(s) => {
                if !roots.json {
                    con.line(To::Out, &format!("  {:<10} {}", recipe.build, path.display()));
                    con.line(
                        To::Out,
                        &format!(
                            "  {:<10} built {} in {:.1} s by {} {}; {}; {}; MCU {}; die {} ({} to {})",
                            "",
                            s.host.built,
                            s.host.millis as f64 / 1000.0,
                            s.producer.name,
                            s.producer.version,
                            first_stage(&s, true),
                            ended(&s),
                            s.mcu.how,
                            short(&s.die.image.sha256),
                            s.die.golden,
                            of_record(&recipe),
                        ),
                    );
                }
                let mut v = stamp_json(&s, &path);
                v["build"] = json!(recipe.build);
                v["title"] = json!(recipe.title);
                v["built"] = json!(true);
                rows.push(v);
            }
        }
    }
    variants::list(builds, &r, &host, roots, con, &mut rows);
    if roots.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.factory/1", "command": "list", "builds": rows}),
        );
    }
    exit::OK
}

fn verify(builds: &[String], roots: &Roots, con: &mut Console) -> u8 {
    let named = match recipes(builds) {
        Ok(l) => l,
        Err(u) => {
            con.line(To::Err, &format!("ngfxe factory: unknown build(s) {}", u.join(", ")));
            return exit::USAGE;
        }
    };
    let r = match resolve(&roots.given(), false) {
        Ok(r) => r,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe factory: {e}"));
            return exit::REJECTED;
        }
    };
    // with no name: every build, and its die laid without a product file where the cache holds one
    let list = if builds.is_empty() {
        recipes_held(&FsHost {
            roots: &r,
            t0: Instant::now(),
            tx: None,
        })
    } else {
        named
    };
    let (mut differ, mut missing, mut rows) = (0usize, 0usize, Vec::new());
    for recipe in list {
        let path = under(&r.dies, &ngfxe_emu_factory::die_path(&recipe.build));
        let (verdict, got) = match std::fs::read(&path) {
            Ok(b) => {
                let got = ngfxe_digest::sha256_hex(&b).to_string();
                if recipe.die() == Some(got.as_str()) {
                    ("EQUAL", Some(got))
                } else {
                    differ += 1;
                    ("DIFFERS", Some(got))
                }
            }
            Err(_) => {
                missing += 1;
                ("MISSING", None)
            }
        };
        if !roots.json {
            let tail = match &got {
                Some(g) if verdict == "EQUAL" => g.clone(),
                Some(g) => format!(
                    "{g} ({} {})",
                    of_record(&recipe),
                    recipe.die().unwrap_or("none: unverified")
                ),
                None => path.display().to_string(),
            };
            con.line(To::Out, &format!("  {verdict:<7} {:<10} {tail}", recipe.build));
        }
        rows.push(
            json!({"build": recipe.build, "verdict": verdict.to_lowercase(), "sha256": got,
                         "golden": recipe.die(), "path": path.display().to_string()}),
        );
    }
    let code = if differ > 0 {
        exit::FAILURE
    } else if missing > 0 {
        exit::REJECTED
    } else {
        exit::OK
    };
    if roots.json {
        crate::json::line(
            con,
            &json!({"schema": "ngfxe.factory/1", "command": "verify", "builds": rows, "exit": code}),
        );
    }
    code
}

/// The command.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    match cmd {
        Cmd::Build {
            builds,
            no_product_file,
            installer,
            pm,
            variant,
            language,
            rebuild,
            jobs,
            no_work,
            roots,
        } => {
            let wanted = variant
                .as_deref()
                .map(variants::Wanted::Named)
                .or_else(|| language.as_deref().map(variants::Wanted::Language));
            if installer.is_empty() {
                build(builds, *no_product_file, wanted, *rebuild, *jobs, *no_work, roots, con)
            } else {
                build_from_files(installer, pm.as_deref(), wanted, roots, con)
            }
        }
        Cmd::Variants {
            builds,
            installer,
            roots,
        } => variants::main(builds, installer, roots, con),
        Cmd::List { builds, roots } => list(builds, roots, con),
        Cmd::Verify { builds, roots } => verify(builds, roots, con),
        Cmd::Presign {
            builds,
            s3,
            out,
            get,
            expires,
            names,
            region,
        } => objects::presign_main(builds, s3, *get, *expires, names, region.as_deref(), out, con),
        Cmd::Publish {
            builds,
            out,
            upload,
            s3,
            index,
            region,
            from,
            dry_run,
            no_build,
            require_profile,
            jobs,
            roots,
        } => {
            // clap waives --upload's need of --out when --s3, which --out conflicts with, is given
            if upload.is_some() && out.is_none() {
                con.line(To::Err, "ngfxe factory publish: --upload goes with --out DIR");
                return exit::USAGE;
            }
            if let (Some(from), Some(files), Some(index)) = (from, s3, index) {
                if !builds.is_empty() || *no_build {
                    con.line(
                        To::Err,
                        "ngfxe factory publish --from: the folder's images are published; name no build, no --no-build",
                    );
                    return exit::USAGE;
                }
                return objects::from_main(from, files, index, region.as_deref(), *dry_run, roots.json, con);
            }
            let dest = match (out, s3, index) {
                (Some(dir), ..) => publish::Dest::Folder(dir),
                (None, Some(files), Some(index)) => publish::Dest::Store {
                    files,
                    index,
                    region: region.as_deref(),
                    dry_run: *dry_run,
                },
                // clap refuses a run with neither --out nor --s3, and --s3 without --index
                _ => unreachable!("clap: --out DIR, or --s3 URL with --index URL"),
            };
            let how = publish::How {
                no_build: *no_build,
                require_profile: *require_profile,
                jobs: *jobs,
            };
            publish::main(builds, &dest, upload.as_deref(), &how, roots, con)
        }
    }
}
