// SPDX-License-Identifier: MPL-2.0

//! **The machine laid out by counts**: the desktop app and the Android app's library are compiled with how often each
//! part of their code ran in a trial of every phone (LLVM's profile-guided optimisation), so that the busy parts lie
//! together and the rest out of their way. What a program does is the same by the byte; only how fast it does it changes.
//!
//! The counts lie in the repository, a file a system ([`SYSTEMS`]), made by `cargo xtask counts make` ([`make`]) and read
//! by the builds of the desktop programs for others (`ship::desktop`) and of the Android app (`ship::android`). The web
//! modules go without: a browser compiles and lays out their code itself, and measured the counts gain nothing there.
//!
//! - **The system.** The compiler gives the same source another shape on each system: of counts made on Linux 73 % fits
//!   a build for Windows and 84 % one for Android. So each system a program is released for has counts of its own, made
//!   on it, and a build for any other goes without and says so ([`Laid::new`]).
//! - **The names.** The compiler finds a function's counts by its name, and a name carries its crate's number, which
//!   Cargo makes of the target, the profile, the features and the version. A build laid out by the counts starts the
//!   compiler through this program ([`compiler`], Cargo's `RUSTC_WRAPPER`), which numbers each crate by its package
//!   alone: the same number everywhere. The standard library's crates come compiled, with numbers of their own: the file
//!   has them as `0`, and a build puts them in ([`names`]).
//! - **The forms.** Counts fit a function while the shape of its code is the one that was counted, which the compiler
//!   knows by a hash. A panic that unwinds gives it another shape than one that ends the program: these counts are of
//!   programs whose panics unwind. A function changed or renamed since has no counts and is compiled as without them; a
//!   build says how much of the counted work still fits, and names the busiest functions that lost theirs ([`Fit`]). A
//!   function no trial reached is left out of the file: nothing is laid aside as cold because a trial missed it.
//!
//! **When to make them anew**: when the pinned toolchain moves (the build refuses the old ones: the numbers and shapes
//! are the compiler's), and when they are stale ([`Fit::stale`]). The release's workflow asks for the counts by a switch
//! (`--counts-required`): such a build ends where it would go without them or they are stale. Any other says so and goes
//! on ([`Laid::or_without`]). The gate's long tier looks before it, where a program for the system can be built
//! ([`built`]). A tree without a system's file ([`System::absent`]) has nothing to hold to its source, and only that
//! switch fails for it.

mod device;
mod make;
mod names;
mod profdata;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use anyhow::{Context, Result, bail};

use crate::util::report::Report;
use crate::util::tree::{Source, files_where};
use profdata::Records;

pub(crate) use make::command;

/// A system that programs laid out by the counts are released for.
pub(crate) struct System {
    /// The compiler's name of it.
    target: &'static str,
    /// Its counts, from the repository's root.
    file: &'static str,
    /// Cargo's profile of what is counted and of what is laid out: a panic unwinds in it.
    profile: &'static str,
    /// The command that makes its counts, and where.
    anew: &'static str,
}

const WINDOWS: System = System {
    target: "x86_64-pc-windows-msvc",
    file: "data/counts/machine.counts",
    profile: "desktop",
    anew: "Make them anew on Windows: `cargo xtask counts make`",
};

const ANDROID: System = System {
    target: crate::ship::android::setup::TARGET,
    file: "data/counts/android.counts",
    profile: "android",
    anew: "Make them anew on a Mac, in its virtual Android device: `cargo xtask counts make --android DEVICE`",
};

const SYSTEMS: [&System; 2] = [&WINDOWS, &ANDROID];

impl System {
    /// The one of `target`, or why a program for it goes without counts.
    fn of(target: &str) -> std::result::Result<&'static System, String> {
        let one = SYSTEMS.into_iter().find(|s| s.target == target);
        one.ok_or_else(|| {
            format!(
                "there are none for {target}, only for {}",
                SYSTEMS.map(|s| s.target).join(" and ")
            )
        })
    }

    /// What a check says where the repository has no counts for it: every program is built as without them, and only a
    /// build that asks for them (`--counts-required`) ends for it.
    fn absent(&self, root: &Path) -> Option<String> {
        let none = !root.join(self.file).exists();
        none.then(|| {
            format!(
                "no {}: programs for {} are built without counts",
                self.file, self.target
            )
        })
    }
}

/// How much of the counted work, in thousandths, must fit a build's source at the least ([`Fit::stale`]).
const FITS: u64 = 950;

/// How much of the counted work, in thousandths, makes a function a busy one, which may not be without its counts.
const BUSY: u64 = 10;

/// How many of the functions without their counts a build names.
const NAMED: usize = 5;

/// The variable that makes this program the compiler's ([`compiler`]): the folder it keeps what did not fit in.
const APART: &str = "NGFXE_COUNTS_APART";

/// What stands in the environment for the compiler's flag of a build with counters (`-Cprofile-generate`) and of one laid
/// out by a file of counts (`-Cprofile-use=FILE`): the wrapper puts the flag in its place ([`meant`]). Under its own name
/// it would reach the C compilers of a crate's build too, whose counts are others.
const COUNTING: &str = "--cfg=ngfxe_counting";
const COUNTED: &str = "--cfg=ngfxe_counted=";

/// The compiler's flags beside the counts. It names the functions it finds none for, which it passes over without a word
/// else: a counted one among them is looked for under another name than it was counted by. And it asks for no values (the
/// targets of a call, the lengths of a copy): the file holds none, and it would call each function that has some stale.
const READING: &str = "-Cllvm-args=-pgo-warn-missing-function -disable-vp";

/// The name of the file of counts made ready for a build ([`Laid::new`]).
const READY: &str = "machine.profdata";

/// What stands before the compiler's word that it can't read the file, among a crate's functions without counts.
const UNREAD: &str = "! ";

/// The crate whose number says whether the file is this compiler's.
const PROBE: (&str, &str) = ("ngfxe_node_upp", "ngfxe-node-upp");

/// A build laid out by the counts.
pub(crate) struct Laid {
    system: &'static System,
    /// The file made for the target, as the compiler reads it.
    profile: PathBuf,
    /// What did not fit, a file a crate.
    apart: PathBuf,
    /// Each counted function's work, by its name in this build.
    work: BTreeMap<String, u64>,
    /// The counted functions of ours whose name no source has any more.
    gone: BTreeSet<String>,
}

impl Laid {
    /// The counts made ready for a build for `target` (`None`: this machine) under the target directory `dir`, or why
    /// it goes without: there are none for it.
    ///
    /// # Errors
    ///
    /// No file, not this compiler's, or the standard library of the target isn't there.
    pub(crate) fn new(root: &Path, dir: &Path, target: Option<&str>) -> Result<std::result::Result<Laid, String>> {
        let rustc = Rustc::here(root)?;
        let target = target.unwrap_or(&rustc.host);
        let system = match System::of(target) {
            Ok(s) => s,
            Err(why) => return Ok(Err(why)),
        };
        let file = Counts::read(root, system)?;
        file.held_to(&rustc)?;
        let std = rustc.library(target)?;
        let put = |krate: &str, old: &str| (old == NONE).then(|| std.get(krate).cloned()).flatten();
        let mut records = Records::new();
        for (name, forms) in &file.records {
            let name = names::renumbered(name, &put).unwrap_or_else(|| name.clone());
            records.entry(name).or_default().extend(forms.iter().cloned());
        }
        let bytes = profdata::indexed(&records);
        // named by what it holds: Cargo looks at the flags alone, so another file must be another flag
        let sum = ngfxe_digest::sha256_hex(&bytes).to_string();
        let at = dir.join("counts").join(format!("{target}-{}", &sum[..16]));
        let (profile, apart) = (at.join(READY), at.join("apart"));
        std::fs::create_dir_all(&apart).with_context(|| format!("cannot create {}", apart.display()))?;
        if std::fs::read(&profile).ok().as_ref() != Some(&bytes) {
            std::fs::write(&profile, &bytes).with_context(|| format!("cannot write {}", profile.display()))?;
        }
        let work = work(&records);
        let gone = gone(root, work.keys())?;
        Ok(Ok(Laid {
            system,
            profile,
            apart,
            work,
            gone,
        }))
    }

    /// The counts made ready for the build of `what` for `target` (`None`: this machine), or none, said in a line:
    /// there are none for it, or they can't be read.
    ///
    /// # Errors
    ///
    /// None, and they are `required`.
    pub(crate) fn or_without(root: &Path, what: &str, target: Option<&str>, required: bool) -> Result<Option<Laid>> {
        let why = match Laid::new(root, &crate::util::workspace::target_dir(root)?, target) {
            Ok(Ok(laid)) => return Ok(Some(laid)),
            Ok(Err(why)) => why,
            Err(e) => format!("{e:#}"),
        };
        if required {
            bail!("{what}: no counts for this build, and --counts-required asks for them: {why}");
        }
        println!("{what}: built without the counts: {why}");
        Ok(None)
    }

    /// The flags of the compiler that a build laid out by the counts has, for the wrapper ([`Laid::wrap`]) to read.
    pub(crate) fn flags(&self) -> Vec<String> {
        vec![format!("{COUNTED}{}", self.profile.display())]
    }

    /// `cargo` made to start the compiler through this program.
    ///
    /// # Errors
    ///
    /// This program's own path isn't known.
    pub(crate) fn wrap(&self, cargo: &mut Command) -> Result<()> {
        numbered(cargo, &self.apart)
    }

    /// `cargo`, a build for this machine alone, laid out by the counts: the compiler's own flags of the environment are
    /// not read.
    ///
    /// # Errors
    ///
    /// This program's own path isn't known.
    pub(crate) fn alone(&self, cargo: &mut Command) -> Result<()> {
        cargo
            .env_remove("RUSTFLAGS")
            .env("CARGO_ENCODED_RUSTFLAGS", self.flags().join("\u{1f}"));
        self.wrap(cargo)
    }

    /// Says how much of the counted work fits the source of `what`, now built.
    ///
    /// # Errors
    ///
    /// Stale counts, and they are `required`.
    pub(crate) fn say(&self, what: &str, required: bool) -> Result<()> {
        let (line, stale) = self.said();
        if stale && required {
            let anew = self.system.anew;
            bail!("{what}: --counts-required asks for counts that fit: {line}. {anew}");
        }
        println!("{}{what}: {line}", if stale { "warning: " } else { "" });
        Ok(())
    }

    /// The line a build says of it once it is done, and whether the counts are stale.
    fn said(&self) -> (String, bool) {
        let mut crates = Vec::new();
        for f in std::fs::read_dir(&self.apart).into_iter().flatten().flatten() {
            let text = std::fs::read_to_string(f.path()).unwrap_or_default();
            crates.push((f.file_name().to_string_lossy().into_owned(), text));
        }
        if let Some(why) = crates
            .iter()
            .flat_map(|(_, t)| t.lines())
            .find_map(|l| l.strip_prefix(UNREAD))
        {
            return (
                format!("not laid out by the counts: the compiler can't read them: {why}"),
                true,
            );
        }
        if crates.is_empty() {
            // the compiler passes over counts under other numbers without a word
            return (
                "not laid out by the counts: the compiler was not started through xtask".to_owned(),
                true,
            );
        }
        let mut lost = without(&self.work, &crates);
        lost.extend(self.gone.iter().cloned());
        let fit = Fit::of(&self.work, &lost);
        let file = self.system.file;
        (format!("laid out by the counts of {file}: {fit}"), fit.stale())
    }
}

/// The counted functions of `work` that the compiler had no counts for in one of the `crates`, each with the names it
/// gave there. It gives a function's own name; the file has a function kept to its module under the module's file, which
/// begins with the crate's name (`CRATE.….;NAME`).
fn without(work: &BTreeMap<String, u64>, crates: &[(String, String)]) -> BTreeSet<String> {
    let mut by: BTreeMap<(&str, &str), Vec<&String>> = BTreeMap::new();
    for name in work.keys() {
        let (file, own) = name.rsplit_once(';').unwrap_or(("", name));
        let krate = file.split('.').next().unwrap_or_default();
        by.entry((krate, own)).or_default().push(name);
    }
    let mut out = BTreeSet::new();
    for (of, text) in crates {
        // the file is named CRATE-PACKAGE
        let krate = of.split('-').next().unwrap_or_default();
        for own in text.lines() {
            let counted = ["", krate].into_iter().filter_map(|k| by.get(&(k, own)));
            out.extend(counted.flatten().map(|n| (*n).clone()));
        }
    }
    out
}

/// How much of the counted work fits a build's source.
struct Fit {
    /// In thousandths of the whole.
    fits: u64,
    /// The functions without their counts, the busiest first, each with its thousandths of the whole.
    lost: Vec<(String, u64)>,
}

impl Fit {
    /// Of the counted `work`, the functions `lost` taken off it.
    fn of(work: &BTreeMap<String, u64>, lost: &BTreeSet<String>) -> Fit {
        let whole = work.values().map(|&w| u128::from(w)).sum::<u128>().max(1);
        let share = |w: u128| u64::try_from(w * 1_000 / whole).unwrap_or(0);
        // a function of many types is one to its reader
        let mut by: BTreeMap<String, u128> = BTreeMap::new();
        for name in lost {
            if let Some(&w) = work.get(name) {
                let called = names::function(name).map_or_else(|| name.clone(), |(krate, f)| format!("{krate}::{f}"));
                *by.entry(called).or_default() += u128::from(w);
            }
        }
        let fits = share(whole - by.values().sum::<u128>());
        let mut lost: Vec<(String, u64)> = by.into_iter().map(|(name, w)| (name, share(w))).collect();
        lost.retain(|(_, w)| *w > 0);
        lost.sort_by_key(|(_, w)| std::cmp::Reverse(*w));
        Fit { fits, lost }
    }

    /// Whether the counts are to be made anew: too little of the work fits ([`FITS`]), or a busy function ([`BUSY`]) is
    /// without its counts.
    fn stale(&self) -> bool {
        self.fits < FITS || self.lost.first().is_some_and(|(_, w)| *w >= BUSY)
    }
}

impl std::fmt::Display for Fit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hundredths = |w: u64| format!("{}.{} %", w / 10, w % 10);
        write!(f, "{} of the counted work fits this source", hundredths(self.fits))?;
        for (n, (name, w)) in self.lost.iter().take(NAMED).enumerate() {
            write!(
                f,
                "{}{name} {}",
                if n == 0 { "; without counts: " } else { ", " },
                hundredths(*w)
            )?;
        }
        if self.stale() {
            write!(f, "; the counts are stale")?;
        }
        Ok(())
    }
}

/// `counts check --built`, the gate's row `counts-fit`: the phones of each system's app, compiled as the release's are
/// and never linked, so that stale counts show before a release's build refuses them. A system's row is left out where
/// this machine builds no program for it, and where it has no counts there is nothing to hold to it.
///
/// # Errors
///
/// Cargo can't be run.
pub(crate) fn built(root: &Path) -> Result<Report> {
    let mut r = Report::new("counts check --built");
    for system in SYSTEMS {
        if let Some(why) = system.absent(root) {
            r.note(why);
            continue;
        }
        match not_built_here(root, system)? {
            Some(why) => r.note(format!("{}: not looked at here: {why}", system.file)),
            None => built_for(root, system, &mut r)?,
        }
    }
    Ok(r)
}

/// Why no program for `system` is built on this machine, or none where it can be.
fn not_built_here(root: &Path, system: &System) -> Result<Option<String>> {
    if system.target == ANDROID.target {
        return crate::ship::android::not_built_here(root);
    }
    let host = Rustc::here(root)?.host;
    Ok((host != system.target).then(|| format!("it is of {}, this is {host}", system.target)))
}

/// The phones of `system`'s app compiled, and what is wrong with its counts for them.
fn built_for(root: &Path, system: &System, r: &mut Report) -> Result<()> {
    let dir = crate::util::workspace::target_dir(root)?;
    let laid = match Laid::new(root, &dir, Some(system.target)).map(|l| l.map_err(anyhow::Error::msg)) {
        Ok(Ok(l)) => l,
        Ok(Err(e)) | Err(e) => {
            r.fail(format!("{e:#}"));
            return Ok(());
        }
    };
    let android = system.target == ANDROID.target;
    let mut c = match android {
        true => crate::ship::android::build::cargo_for(root)?,
        false => crate::util::process::cargo(),
    };
    c.current_dir(root)
        .args(["build", "--locked", "--profile", system.profile])
        .args(["-p", "ngfxe-app-driver", "--lib"])
        .args(["--features", &format!("native,{}", super::desktop::FAMILIES)]);
    if android {
        c.args(["--target", system.target]);
    }
    crate::checks::host_paths::remap(&mut c, root, false, laid.flags());
    laid.wrap(&mut c)?;
    if !c.status().context("cannot run cargo")?.success() {
        r.fail(format!("the phones of the app for {} did not build", system.target));
        return Ok(());
    }
    match laid.said() {
        (line, true) => r.fail(format!("{line}. {}", system.anew)),
        (line, false) => r.note(line),
    }
    Ok(())
}

/// `counts check`: each system's file is read, is the pinned compiler's, and how much of its work lies in functions the
/// sources still name (a build says it to the function's shape: [`built`]). Without a file there is nothing to check.
///
/// # Errors
///
/// The compiler or the sources can't be read.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("counts check");
    for system in SYSTEMS {
        if let Some(why) = system.absent(root) {
            r.note(why);
            continue;
        }
        match Counts::here(root, system) {
            Ok(file) => {
                let work = work(&file.records);
                let fit = Fit::of(&work, &gone(root, work.keys())?);
                r.note(format!("{}: {fit}", system.file));
            }
            Err(e) => r.fail(format!("{e:#}")),
        }
    }
    Ok(r)
}

/// Of the functions `counted`, ours that the sources have no more: no function has the name, or the crate's own sources
/// (`…/CRATE/…`, its folder named as it is) don't hold the word, as after a move to another crate.
fn gone<'a>(root: &Path, counted: impl Iterator<Item = &'a String>) -> Result<BTreeSet<String>> {
    let ours: Vec<(&String, &str, &str)> = counted
        .filter_map(|n| names::function(n).map(|(krate, f)| (n, krate, f)))
        .filter(|(_, krate, _)| krate.starts_with("ngfxe_"))
        .collect();
    let mut functions = BTreeSet::new();
    let mut away: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (_, krate, f) in &ours {
        away.entry(krate).or_default().insert(f);
    }
    for file in files_where(root, Source::Worktree, |p| p.ends_with(".rs"))? {
        let text = String::from_utf8_lossy(&file.data);
        functions.extend(named(&text).map(str::to_owned));
        let krate = file
            .path
            .rsplit('/')
            .find(|d| d.starts_with("ngfxe-"))
            .unwrap_or_default();
        if let Some(away) = away.get_mut(krate.replace('-', "_").as_str()) {
            for word in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                away.remove(word);
            }
        }
    }
    let is_gone = |krate: &str, f: &str| !functions.contains(f) || away.get(krate).is_some_and(|a| a.contains(f));
    Ok(ours
        .into_iter()
        .filter(|(_, krate, f)| is_gone(krate, f))
        .map(|(n, ..)| n.clone())
        .collect())
}

/// The names of the functions in a source (`fn NAME`).
fn named(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("fn ").filter_map(|(at, _)| {
        let t = &text[at + 3..];
        let end = t.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
        (end > 0).then(|| &t[..end])
    })
}

/// `cargo` made to start the compiler through this program, which numbers the crates by their packages and keeps what
/// did not fit in `apart`.
fn numbered(cargo: &mut Command, apart: &Path) -> Result<()> {
    let me = std::env::current_exe().context("cannot locate the xtask binary")?;
    cargo.env("RUSTC_WRAPPER", me).env(APART, apart);
    Ok(())
}

/// This program as the compiler's wrapper ([`APART`]): the compiler with the crate numbered by its package, and what it
/// says of counts that do not fit kept instead of printed. `None`: it was not started as one.
pub(crate) fn compiler() -> Option<ExitCode> {
    let apart = PathBuf::from(std::env::var_os(APART)?);
    let mut args = std::env::args_os().skip(1);
    let rustc = args.next()?;
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let (package, version) = (var("CARGO_PKG_NAME"), var("CARGO_PKG_VERSION"));
    let args: Vec<_> = args.collect();
    let counts = optimised(&args);
    let mut krate = None;
    let mut last = std::ffi::OsString::new();
    let mut given = Vec::new();
    for a in args {
        let text = a.to_str().unwrap_or_default();
        if last == "--crate-name" {
            krate = Some(text.to_owned());
        }
        last.clone_from(&a);
        let ours = text.starts_with("metadata=") && !package.is_empty();
        if ours {
            given.push(format!("metadata={}", metadata(&package, &version)).into());
        } else if let Some(flags) = meant(text) {
            given.extend(flags.into_iter().filter(|_| counts).map(Into::into));
        } else {
            given.push(a);
        }
    }
    let mut c = Command::new(&rustc);
    c.args(&given).env_remove(APART);
    let Some(krate) = krate.filter(|_| counts) else {
        // a question to the compiler, or a crate without counts
        return Some(ended(c.status()));
    };
    let mut child = match c.stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return Some(ended(Err(e))),
    };
    let mut apart_here = String::new();
    if let Some(err) = child.stderr.take() {
        for line in std::io::BufRead::split(std::io::BufReader::new(err), b'\n').map_while(Result::ok) {
            let text = String::from_utf8_lossy(&line);
            if let Some(name) = unfit(&text) {
                apart_here.push_str(name);
                apart_here.push('\n');
                continue;
            }
            if let Some(why) = unread(&text) {
                apart_here.push_str(&format!("{UNREAD}{why}\n"));
            }
            eprintln!("{text}");
        }
    }
    let file = apart.join(format!("{krate}-{package}"));
    if let Err(e) = std::fs::write(&file, apart_here) {
        eprintln!("xtask: counts: cannot write {}: {e}", file.display());
    }
    Some(ended(child.wait()))
}

fn ended(status: std::io::Result<std::process::ExitStatus>) -> ExitCode {
    match status {
        Ok(s) => ExitCode::from(crate::util::process::exit_code(s)),
        Err(e) => {
            eprintln!("xtask: counts: cannot run the compiler: {e}");
            ExitCode::from(2)
        }
    }
}

/// The compiler's flags that `arg` stands for, where it is one of ours.
fn meant(arg: &str) -> Option<Vec<String>> {
    if arg == COUNTING {
        return Some(vec!["-Cprofile-generate".to_owned()]);
    }
    let file = arg.strip_prefix(COUNTED)?;
    Some(vec![format!("-Cprofile-use={file}"), READING.to_owned()])
}

/// Whether `args` ask the compiler for a fast crate. A build script and the crates it is made of are not: they have no
/// counts, and one of them that is in the program too would be kept in the same file as it, in another form.
fn optimised(args: &[std::ffi::OsString]) -> bool {
    let level = |a: &std::ffi::OsString| {
        let a = a.to_str()?;
        a.strip_prefix("-C")
            .unwrap_or(a)
            .strip_prefix("opt-level=")
            .map(|l| l != "0")
    };
    args.iter().filter_map(level).next_back().unwrap_or(false)
}

/// What a crate of `package` is numbered by: a package of the workspace by its name alone, so that a new version of
/// ngfxe keeps its numbers; another with its version, as a program can hold two.
fn metadata(package: &str, version: &str) -> String {
    if package.starts_with("ngfxe-") {
        package.to_owned()
    } else {
        format!("{package}-{version}")
    }
}

/// The function without counts, where `line` is the compiler's word for one: its counts are of another form of it, or
/// the file has none under its name.
fn unfit(line: &str) -> Option<&str> {
    let after = |words: &str| line.split_once(words).map(|(_, rest)| rest);
    let rest = after("(hash mismatch) ").or_else(|| after("no profile data available for function "))?;
    let end = rest.find([' ', '"', '\\']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Why the compiler can't read the counts, where `line` is its word for it, which is no more than a warning.
fn unread(line: &str) -> Option<&str> {
    let why = line.split_once(READY)?.1.strip_prefix(": ")?;
    Some(&why[..why.find(['"', '\\']).unwrap_or(why.len())])
}

/// The number of a crate the file leaves to the target.
const NONE: &str = "0";

/// The counts as the repository holds them: a line `target T` (the system they were made on), a line `compiler VERSION`,
/// a line `number N` (the number of [`PROBE`]), then a line a form of a function: its name, the form's hash in
/// hexadecimal, its counts, `N*M` for `M` times `N`.
struct Counts {
    system: &'static System,
    compiler: String,
    number: String,
    records: Records,
}

/// Each function's work: its counts' sum, in the form that has the most.
fn work(records: &Records) -> BTreeMap<String, u64> {
    let of = |forms: &[(u64, Vec<u64>)]| forms.iter().map(|(_, c)| c.iter().sum::<u64>()).max().unwrap_or(0);
    records.iter().map(|(name, forms)| (name.clone(), of(forms))).collect()
}

impl Counts {
    /// The repository's for `system`, held to the compiler found there.
    fn here(root: &Path, system: &'static System) -> Result<Counts> {
        let file = Counts::read(root, system)?;
        file.held_to(&Rustc::here(root)?)?;
        Ok(file)
    }

    fn read(root: &Path, system: &'static System) -> Result<Counts> {
        let (file, anew) = (system.file, system.anew);
        let text = std::fs::read_to_string(root.join(file)).with_context(|| format!("cannot read {file}. {anew}"))?;
        Counts::parse(&text, system)
    }

    fn held_to(&self, rustc: &Rustc) -> Result<()> {
        if self.number != rustc.number(PROBE.0, PROBE.1)? {
            bail!(
                "{} names the functions another way than this compiler (it is from {}; this is {}). {}",
                self.system.file,
                self.compiler,
                rustc.version,
                self.system.anew
            );
        }
        Ok(())
    }

    /// A name is the compiler's and nothing else ([`is_a_name`]): a file that the repository shows to anyone holds no
    /// path of the computer that made it.
    fn parse(text: &str, system: &'static System) -> Result<Counts> {
        let file = system.file;
        let mut lines = text.lines().filter(|l| !l.starts_with('#')).enumerate();
        let mut head = |key: &str| -> Result<String> {
            lines
                .next()
                .and_then(|(_, l)| l.strip_prefix(key)?.strip_prefix(' '))
                .map(str::to_owned)
                .with_context(|| format!("{file}: no `{key}` line"))
        };
        let (target, compiler, number) = (head("target")?, head("compiler")?, head("number")?);
        if target != system.target {
            bail!("{file} holds the counts of {target}, not of {}", system.target);
        }
        let mut records = Records::new();
        for (n, line) in lines {
            let mut w = line.split(' ');
            let read = (|| {
                let (name, form) = (w.next()?, u64::from_str_radix(w.next()?, 16).ok()?);
                let mut counts = Vec::new();
                for c in w {
                    let (c, times) = c.split_once('*').unwrap_or((c, "1"));
                    let (c, times) = (c.parse().ok()?, times.parse::<usize>().ok()?);
                    counts.resize(counts.len() + times, c);
                }
                Some((name.to_owned(), form, counts))
            })();
            let (name, form, counts) = read.with_context(|| format!("{file}: entry {n} is not read"))?;
            if !is_a_name(&name) {
                bail!("{file}: entry {n} is under no name the compiler gives");
            }
            records.entry(name).or_default().push((form, counts));
        }
        if records.is_empty() {
            bail!("{file} holds no counts");
        }
        Ok(Counts {
            system,
            compiler,
            number,
            records,
        })
    }

    fn text(&self) -> String {
        let mut out = format!(
            "# SPDX-License-Identifier: MPL-2.0\n# How often each part of the machine's code ran in a trial of every \
             phone: `cargo xtask counts make`.\ntarget {}\ncompiler {}\nnumber {}\n",
            self.system.target, self.compiler, self.number
        );
        for (name, forms) in &self.records {
            for (form, counts) in forms {
                out.push_str(&format!("{name} {form:x}"));
                let mut rest = counts.as_slice();
                while let Some(&c) = rest.first() {
                    let times = rest.iter().take_while(|&&x| x == c).count();
                    rest = &rest[times..];
                    match times {
                        1 => out.push_str(&format!(" {c}")),
                        _ => out.push_str(&format!(" {c}*{times}")),
                    }
                }
                out.push('\n');
            }
        }
        out
    }
}

/// Whether `name` is one the compiler gives a function: letters, digits, `_`, `.` and `$`, before it the module's file
/// (`CRATE.NUMBER-cgu.N;`) where the function is kept to it.
fn is_a_name(name: &str) -> bool {
    let (file, own) = name.split_once(';').unwrap_or(("", name));
    let of = |word: &str, more: &[char]| word.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(&c));
    !own.is_empty() && of(own, &['_', '.', '$']) && of(file, &['_', '.', '-'])
}

/// The pinned compiler, as the repository's builds find it.
struct Rustc {
    program: std::ffi::OsString,
    root: PathBuf,
    sysroot: PathBuf,
    host: String,
    version: String,
}

impl Rustc {
    fn here(root: &Path) -> Result<Rustc> {
        let program = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let ask = |args: &[&str]| -> Result<String> {
            let out = Command::new(&program)
                .args(args)
                .current_dir(root)
                .output()
                .context("cannot run rustc")?;
            if !out.status.success() {
                bail!(
                    "rustc {}: {}",
                    args.join(" "),
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
        };
        let about = ask(&["-vV"])?;
        let host = about
            .lines()
            .find_map(|l| l.strip_prefix("host: "))
            .context("rustc names no host")?;
        Ok(Rustc {
            host: host.to_owned(),
            version: about.lines().next().unwrap_or_default().to_owned(),
            sysroot: PathBuf::from(ask(&["--print", "sysroot"])?),
            root: root.to_path_buf(),
            program,
        })
    }

    /// The number this compiler gives the crate `krate` of `package`: read from the one name of a crate made of a line.
    fn number(&self, krate: &str, package: &str) -> Result<String> {
        let scratch = ngfxe_testkit::scratch::TempDir::new("counts-number").map_err(anyhow::Error::msg)?;
        let (from, to) = (scratch.path().join("lib.rs"), scratch.path().join("lib.ll"));
        std::fs::write(&from, "pub fn one() {}\n").context("cannot write a crate of a line")?;
        let out = Command::new(&self.program)
            .args([
                "--crate-type",
                "lib",
                "--edition",
                "2024",
                "--emit",
                "llvm-ir",
                "--crate-name",
                krate,
                "-C",
            ])
            .arg(format!("metadata={}", metadata(package, "")))
            .arg("-o")
            .args([&to, &from])
            .current_dir(&self.root)
            .output()
            .context("cannot run rustc")?;
        let text = std::fs::read_to_string(&to)
            .with_context(|| format!("no code of a crate of a line: {}", String::from_utf8_lossy(&out.stderr)))?;
        let after = format!("_{}{krate}", krate.len());
        numbers(text.as_bytes(), &after)
            .into_iter()
            .next()
            .map(|(n, _)| n)
            .context("the compiler names a crate in a way not read here")
    }

    /// `llvm-profdata` of this compiler (`rustup component add llvm-tools`), or the one `LLVM_PROFDATA` names.
    fn profdata(&self) -> Result<PathBuf> {
        let own = || {
            let at = self.sysroot.join("lib").join("rustlib").join(&self.host).join("bin");
            at.join(crate::util::tools::exe("llvm-profdata"))
        };
        let at = std::env::var_os("LLVM_PROFDATA").map_or_else(own, PathBuf::from);
        if !at.is_file() {
            bail!("no {}: `rustup component add llvm-tools`", at.display());
        }
        Ok(at)
    }

    /// The standard library's crates for `target`, each with its number: the one its own compiled code names it by.
    fn library(&self, target: &str) -> Result<BTreeMap<String, String>> {
        let dir = self.sysroot.join("lib").join("rustlib").join(target).join("lib");
        let mut out = BTreeMap::new();
        for f in std::fs::read_dir(&dir).with_context(|| format!("no standard library for {target}"))? {
            let path = f?.path();
            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            // lib<crate>-<hash>.rlib
            let Some(krate) = file
                .strip_suffix(".rlib")
                .and_then(|n| n.strip_prefix("lib")?.rsplit_once('-'))
                .map(|(k, _)| k)
            else {
                continue;
            };
            let bytes = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
            let found = numbers(&bytes, &format!("_{}{krate}", krate.len()));
            if let Some((n, _)) = found.into_iter().max_by_key(|(_, times)| *times) {
                out.insert(krate.to_owned(), n);
            }
        }
        Ok(out)
    }
}

/// The numbers that stand before `after` (`_`, a crate's name's length and the name) among the names in `bytes`, and how
/// often each does.
fn numbers(bytes: &[u8], after: &str) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for at in memchr::memmem::find_iter(bytes, after) {
        let digits = bytes[..at]
            .iter()
            .rev()
            .take(12)
            .take_while(|b| b.is_ascii_alphanumeric())
            .count();
        // `Cs`, then the number, which may hold the two letters itself: the longest that begins behind them
        let word = &bytes[at - digits..at];
        let Some(cs) = memchr::memmem::find(word, b"Cs") else {
            continue;
        };
        if let Ok(n) = std::str::from_utf8(&word[cs + 2..]) {
            *out.entry(n.to_owned()).or_default() += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{
        ANDROID, COUNTED, COUNTING, Counts, Fit, Laid, READING, SYSTEMS, WINDOWS, is_a_name, meant, named, optimised,
        unfit, unread, without,
    };

    /// Counted work: a function of a thousand parts in all, `run` for two types, `one` and `rest`.
    fn work(run: [u64; 2], one: u64) -> BTreeMap<String, u64> {
        BTreeMap::from([
            ("_RINvCs1_9ngfxe_one3runhECs1_9ngfxe_one".to_owned(), run[0]),
            ("_RINvCs1_9ngfxe_one3runtECs1_9ngfxe_one".to_owned(), run[1]),
            ("_RNvCs1_9ngfxe_one3one".to_owned(), one),
            ("_RNvCs1_9ngfxe_one4rest".to_owned(), 1_000 - run[0] - run[1] - one),
        ])
    }

    fn lacking(work: &BTreeMap<String, u64>, part: &str) -> Fit {
        Fit::of(
            work,
            &work
                .keys()
                .filter(|n| n.contains(part))
                .cloned()
                .collect::<BTreeSet<_>>(),
        )
    }

    #[test]
    fn counts_that_all_fit_are_not_stale() {
        let fit = lacking(&work([5, 4], 1), "none");
        assert_eq!(fit.to_string(), "100.0 % of the counted work fits this source");
        assert!(!fit.stale());
    }

    #[test]
    fn a_small_function_without_counts_is_named_and_a_busy_one_makes_them_stale() {
        let fit = lacking(&work([5, 4], 1), "3run");
        assert_eq!(
            fit.to_string(),
            "99.1 % of the counted work fits this source; without counts: ngfxe_one::run 0.9 %"
        );
        assert!(!fit.stale());
        // the function of two types is one function
        let fit = lacking(&work([5, 5], 1), "3run");
        assert_eq!(
            fit.to_string(),
            "99.0 % of the counted work fits this source; without counts: ngfxe_one::run 1.0 %; the counts are stale"
        );
        assert!(fit.stale());
    }

    #[test]
    fn many_small_functions_without_counts_make_them_stale() {
        let many: BTreeMap<String, u64> = (0..1_000).map(|n| (format!("_RNvCs1_9ngfxe_one4f{n:03}"), 1)).collect();
        let of = |n: usize| Fit::of(&many, &many.keys().take(n).cloned().collect());
        assert!(!of(50).stale());
        assert!(of(51).stale());
    }

    #[test]
    fn a_file_is_read_as_it_is_written_and_refused_without_counts() {
        let head = "target aarch64-linux-android\ncompiler rustc 1\nnumber abc\n";
        for none in [
            "",
            "# only a comment\n",
            "compiler rustc 1\nnumber abc\n_Rone 1f 5\n",
            head,
        ] {
            assert!(Counts::parse(none, &ANDROID).is_err(), "{none:?}");
        }
        let text = format!("{head}_Rone 1f 5 0*3 7\n");
        let file = Counts::parse(&text, &ANDROID).unwrap();
        assert_eq!(file.records["_Rone"], [(0x1f, vec![5, 0, 0, 0, 7])]);
        assert_eq!(Counts::parse(&file.text(), &ANDROID).unwrap().records, file.records);
        // another system's counts under this one's name
        let why = Counts::parse(&text, &WINDOWS).err().unwrap().to_string();
        assert!(why.contains("holds the counts of aarch64-linux-android"), "{why}");
    }

    #[test]
    fn a_name_is_the_compilers_and_no_path() {
        for name in [
            "_RNvCs1_9ngfxe_one3one",
            "main",
            "one.1f-cgu.0;_RNvCs1_3one3two.llvm.77",
        ] {
            assert!(is_a_name(name), "{name}");
        }
        for name in [
            "",
            "/home/a/one.c;two",
            "C:\\Users\\a;two",
            "one.c;",
            "one;two;three",
            "a\u{e9}",
        ] {
            assert!(!is_a_name(name), "{name}");
        }
        let text = "target aarch64-linux-android\ncompiler rustc 1\nnumber abc\n/home/a/one.c;two 1f 5\n";
        assert!(Counts::parse(text, &ANDROID).is_err());
    }

    #[test]
    fn a_tree_without_counts_has_nothing_to_check() {
        let root = ngfxe_testkit::scratch::TempDir::new("counts-absent").unwrap();
        for r in [super::check(root.path()).unwrap(), super::built(root.path()).unwrap()] {
            assert!(r.ok(), "{r}");
            for system in SYSTEMS {
                assert!(r.to_string().contains(&format!("no {}", system.file)), "{r}");
            }
        }
    }

    /// The compiler gives the same source another shape on each system.
    #[test]
    fn a_build_for_a_system_without_counts_goes_without_and_says_so() {
        let root = ngfxe_testkit::scratch::TempDir::new("counts-system").unwrap();
        let of = |target: &str| Laid::new(root.path(), root.path(), Some(target));
        let why = of("another-system").unwrap().err().unwrap();
        assert!(why.contains("there are none for another-system"), "{why}");
        for system in SYSTEMS {
            // one that should have some, and the command that makes them
            let why = format!("{:#}", of(system.target).err().unwrap());
            assert!(why.contains(system.file) && why.contains(system.anew), "{why}");
        }
        // a system's own are held to the compiler
        let file = root.path().join(ANDROID.file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "target aarch64-linux-android\ncompiler rustc 1\nnumber abc\n_Rone 1f 5\n",
        )
        .unwrap();
        let why = format!("{:#}", of(ANDROID.target).err().unwrap());
        assert!(why.contains("another way than this compiler"), "{why}");
    }

    #[test]
    fn a_function_without_counts_is_known_by_its_own_name_and_its_crate() {
        let work = BTreeMap::from(["_Rfar", "one.1f-cgu.0;_Rnear", "two.2f-cgu.0;_Rnear"].map(|n| (n.to_owned(), 1)));
        let of = |krate: &str, names: &str| without(&work, &[(krate.to_owned(), names.to_owned())]);
        assert_eq!(
            of("one-a-package", "_Rnear\n"),
            BTreeSet::from(["one.1f-cgu.0;_Rnear".to_owned()])
        );
        assert_eq!(of("three-three", "_Rnear\n_Rnew\n"), BTreeSet::new());
        assert_eq!(of("three-three", "_Rfar\n"), BTreeSet::from(["_Rfar".to_owned()]));
    }

    #[test]
    fn the_compilers_words_about_counts_are_read() {
        let of = |what: &str| format!(r#"{{"message":"a.1-cgu.0: {what} _Rone Hash = 5 up to 3 count discarded"}}"#);
        let (changed, none) = (
            of("function control flow change detected (hash mismatch)"),
            of("no profile data available for function"),
        );
        assert_eq!((unfit(&changed), unfit(&none)), (Some("_Rone"), Some("_Rone")));
        let bad = r#"{"message":"/t/machine.profdata: invalid instrumentation profile data (bad magic)","code":null}"#;
        assert_eq!(
            (unfit(bad), unread(bad)),
            (None, Some("invalid instrumentation profile data (bad magic)"))
        );
        assert_eq!((unfit("unused variable"), unread("unused variable")), (None, None));
    }

    #[test]
    fn a_sources_functions_are_read_by_name() {
        let text = "impl A {\n    pub(crate) fn run<T>(&self) {}\n}\nconst fn one() {}\ntype F = fn (u8);\n";
        assert_eq!(named(text).collect::<Vec<_>>(), ["run", "one"]);
    }

    #[test]
    fn a_build_scripts_crate_goes_without_counts() {
        let of = |args: &[&str]| optimised(&args.iter().map(Into::into).collect::<Vec<_>>());
        assert!(of(&["--crate-name", "one", "-C", "opt-level=3"]));
        assert!(of(&["-Copt-level=z"]));
        assert!(!of(&["--crate-name", "one", "-C", "embed-bitcode=no"]));
        assert!(!of(&["-C", "opt-level=0"]));
    }

    #[test]
    fn the_wrapper_reads_its_two_flags_and_no_other() {
        assert_eq!(meant(COUNTING), Some(vec!["-Cprofile-generate".to_owned()]));
        let file = r"D:\target\counts\machine.profdata";
        assert_eq!(
            meant(&format!("{COUNTED}{file}")),
            Some(vec![format!("-Cprofile-use={file}"), READING.to_owned()])
        );
        assert_eq!(meant("--cfg=feature=\"dsp-lle\""), None);
        assert_eq!(meant("-Cprofile-use=x"), None);
    }
}
