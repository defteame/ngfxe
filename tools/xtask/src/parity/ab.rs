// SPDX-License-Identifier: MPL-2.0

//! `parity ab`: a branch's proof. A = `ngfxe` built from `--base` in a temporary
//! worktree of its own; B = the candidate — the working tree (with its changes), or `--head` built likewise; both in
//! the `gate` profile (the scenario tiers' binary). Then `ngfxe-ab` (`ngfxe-parity`'s binary for it, built from the
//! working tree) runs both on the same dies with the same command lines and compares everything they write; its report
//! is the step's, its exit code the command's (0 the proof holds — the same, or different only where the named moves
//! say — 1 not, 2 usage, 3 unavailable). The worktrees and the scratch directory (the test kit's `TempDir`) are removed
//! after, whatever happened short of a panic, which leaves the scratch directory and says where (`--keep DIR` keeps the
//! runs' files, outside every git tree).
//!
//! **Each side's built-in sounds**: a side built here has its tree's `modules/ngfxe-assets/sounds/` copied
//! beside its binary (`sounds/`, [`crate::parity::worktree::sounds_beside`]) and kept with it in the cache, and `ngfxe-ab`
//! copies it beside the binary it runs — so the base, whose worktree is gone once it is built, hears its own tree's
//! sounds as the head hears its, never silence for want of a repository. A binary given (`--base-exe`, `--head-exe`)
//! takes the `sounds/` beside it, if any, else what it finds itself.
//!
//! `--base-exe`/`--head-exe` take binaries already built instead. Every other argument is `ngfxe-ab`'s (`--long`,
//! `--build`, `--leg`, `--expect`, `--allow`, `--moves`, `--scenario-mode`, `--bisect`, `--plant`, `--json`,
//! `--keep`, …).
//!
//! **The base, cached** ([`crate::parity::ab_cache`]): the base's `ngfxe` and its pass A are kept in `<cache>/ab`, each keyed
//! by everything that decides it, and a second A/B on the same base takes both from there and runs only B and the
//! comparison — B in the same paths the kept pass ran in (`<cache>/ab/work`). The run's first line says which: "base
//! from the cache (key …)" or "base built (…)". `--no-cache` neither reads nor writes the cache; a key that cannot be
//! computed is a miss, and nothing is kept; `--keep DIR` keeps the runs' trees, so its
//! pass is not cached (the base's build still is). An A/B that does not hold with a kept pass runs again with pass A
//! afresh, and the kept pass is dropped: a verdict other than the proof's is never a kept pass's.
//!
//! **The heavy-gate slot** ([`crate::util::slot`]): the A/B runs in the machine's one slot, waiting in line behind its
//! holder — within `validate`'s default or long tier, in the tier's. **Before it joins the line** ([`preflight`],
//! [`crate::util::preflight`]) it checks what it will need — the data roots, the revisions and binaries it is given, its
//! moves files, the die of every build it takes — and refuses at once, naming every missing input, rather than stop
//! at its first step after the wait.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use ngfxe_testkit::scratch::TempDir;

use crate::parity::ab_cache::{self, Cache, Entry, Key, Kind};
use crate::parity::inputs::Range;
use crate::parity::path;
use crate::parity::worktree::{self, Built};
use crate::util::slot;

/// The binary compared: the CLI's `ngfxe run`, in the scenario tiers' profile (the program the bench makes its held
/// states with too, `crate::bench::ngfxe`).
pub(crate) const NGFXE: (&str, &str, &str) = ("ngfxe-cli", "ngfxe", "gate");
/// The tool that runs and compares the two: `ngfxe-parity`'s `ngfxe-ab`, from the working tree, in the same profile.
const TOOL: (&str, &str, &str) = ("ngfxe-parity", "ngfxe-ab", "gate");

/// What the command was asked.
struct Ask {
    base: Option<String>,
    head: Option<String>,
    base_exe: Option<PathBuf>,
    head_exe: Option<PathBuf>,
    no_cache: bool,
    rest: Vec<String>,
}

fn parse(rest: &[String]) -> Result<Ask> {
    let mut a = Ask {
        base: None,
        head: None,
        base_exe: None,
        head_exe: None,
        no_cache: false,
        rest: Vec::new(),
    };
    let mut it = rest.iter();
    while let Some(x) = it.next() {
        let mut value = || it.next().cloned().with_context(|| format!("{x} needs a value"));
        match x.as_str() {
            "--base" => a.base = Some(value()?),
            "--head" => a.head = Some(value()?),
            "--base-exe" => a.base_exe = Some(PathBuf::from(value()?)),
            "--head-exe" => a.head_exe = Some(PathBuf::from(value()?)),
            "--no-cache" => a.no_cache = true,
            _ => a.rest.push(x.clone()),
        }
    }
    if a.base.is_none() && a.base_exe.is_none() {
        bail!(
            "usage: cargo xtask parity ab --base REV [--head REV] [--long] [--no-cache] [ngfxe-parity ab options]\n       \
             (or --base-exe PATH [--head-exe PATH]: binaries built already)"
        );
    }
    Ok(a)
}

/// Runs `ngfxe-ab` (`tool`) with the two binaries, the cache's options `extra` and the rest; its exit code.
fn compare(
    root: &Path,
    tool: &Path,
    (a, a_label): (&Built, &str),
    (b, b_label): (&Built, &str),
    extra: &[OsString],
    rest: &[String],
) -> Result<u8> {
    let status = crate::util::process::clean(tool)
        .arg("--a")
        .arg(&a.exe)
        .arg("--b")
        .arg(&b.exe)
        .args(["--a-label", a_label, "--b-label", b_label])
        .args(extra)
        .args(rest)
        .current_dir(root)
        .status()
        .with_context(|| format!("cannot run {}", tool.display()))?;
    Ok(crate::util::process::exit_code(status))
}

/// Pass A's inputs as the tool writes them for A's binary `a`, run under `work` with `rest`; `Err` says why there are
/// none.
fn inputs(root: &Path, tool: &Path, a: &Path, work: &Path, rest: &[String], file: &Path) -> Result<String, String> {
    let out = crate::util::process::clean(tool)
        .arg("--a")
        .arg(a)
        .arg("--scratch")
        .arg(work)
        .arg("--a-inputs")
        .arg(file)
        .args(rest)
        .current_dir(root)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tool.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "ngfxe-ab could not say pass A's inputs: {}",
            err.lines().next().unwrap_or("").trim()
        ));
    }
    std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

/// The name of `ngfxe`'s binary in an entry.
fn exe_name() -> String {
    format!("ngfxe{}", std::env::consts::EXE_SUFFIX)
}

/// The base's pass in the cache: its key, and the entry when there is one.
struct PassFound {
    key: Key,
    hit: Option<Entry>,
}

/// Looks the base's pass up: its key from the tool's sources and the inputs it writes for A's binary `a`.
fn find_pass(
    cache: &Cache,
    (root, tool, sources): (&Path, &Path, &str),
    a: &Path,
    rest: &[String],
    scratch: &Path,
) -> Result<std::result::Result<PassFound, String>> {
    let text = match inputs(root, tool, a, &cache.work_dir(), rest, &scratch.join("a-inputs.txt")) {
        Ok(t) => t,
        Err(why) => return Ok(Err(why)),
    };
    let key = ab_cache::pass_key(sources, &text);
    let hit = cache.find(Kind::Pass, &key)?;
    Ok(Ok(PassFound { key, hit }))
}

/// A pass's words: its key and, when found, when it was made.
fn pass_said(p: &PassFound) -> String {
    match &p.hit {
        Some(e) => format!(
            "its pass from the cache (key {}, made {})",
            p.key.short(),
            crate::util::time::utc(e.made)
        ),
        None => format!("its pass is not (key {}): pass A runs and is kept", p.key.short()),
    }
}

/// The base's side as the cache has it: the cache (or why there is none), the build's key and entry, the cached runs'
/// scratch held, the pass's key and entry (or why there is none), A's binary once at hand, and the entries this run
/// uses (never evicted by it).
struct BaseSide {
    cache: std::result::Result<Cache, String>,
    build_key: std::result::Result<Key, String>,
    build_hit: Option<Entry>,
    work: Option<ab_cache::Work>,
    no_pass: String,
    pass: std::result::Result<PassFound, String>,
    a: Option<Built>,
    used: Vec<PathBuf>,
}

/// The tool: its binary, and its version — its sources ([`ab_cache::tool_sources`]), or why they cannot be had.
struct Tool {
    exe: PathBuf,
    sources: std::result::Result<String, String>,
}

impl Tool {
    /// `ngfxe-ab` built from the working tree, and its sources read.
    fn build(root: &Path) -> Result<Tool> {
        let exe = worktree::cargo_build(root, &crate::util::workspace::target_dir(root)?, TOOL.2, TOOL.0, TOOL.1)?;
        Ok(Tool {
            sources: ab_cache::tool_sources(root).map_err(|e| format!("the tool's sources: {e}")),
            exe,
        })
    }

    /// The base's pass looked up for A's binary `a`.
    fn find_pass(
        &self,
        root: &Path,
        c: &Cache,
        a: &Path,
        ask: &Ask,
        scratch: &Path,
    ) -> Result<std::result::Result<PassFound, String>> {
        match &self.sources {
            Ok(s) => find_pass(c, (root, &self.exe, s), a, &ask.rest, scratch),
            Err(why) => Ok(Err(why.clone())),
        }
    }
}

/// The base's side before anything is built: what the cache holds of it.
fn base_side(root: &Path, ask: &Ask, scratch: &Path, tool: &Tool) -> Result<BaseSide> {
    let keep = ask.rest.iter().any(|a| a == "--keep");
    let cache: std::result::Result<Cache, String> = if ask.no_cache {
        Err(String::from("--no-cache: the cache neither read nor written"))
    } else {
        Cache::open().map_err(|e| format!("no cache: {e:#}"))
    };
    let base_commit = ask.base.as_deref().map(|r| worktree::commit(root, r)).transpose()?;
    let build_key: std::result::Result<Key, String> = match (&cache, &base_commit) {
        (Err(why), _) => Err(why.clone()),
        (Ok(_), _) if ask.base_exe.is_some() => Err(String::from("--base-exe")),
        (Ok(_), Some(commit)) => ab_cache::build_key(root, commit, scratch, NGFXE).map_err(|e| format!("no key: {e}")),
        (Ok(_), None) => Err(String::from("no base")),
    };
    let build_hit = match (&cache, &build_key) {
        (Ok(c), Ok(k)) => c.find(Kind::Build, k)?,
        _ => None,
    };
    let a: Option<Built> = match (&ask.base_exe, &build_hit) {
        (Some(p), _) => Some(Built {
            exe: p.clone(),
            commit: String::new(),
            seconds: 0.0,
        }),
        (None, Some(e)) => Some(Built {
            exe: e.dir.join(exe_name()),
            commit: base_commit.unwrap_or_default(),
            seconds: 0.0,
        }),
        (None, None) => None,
    };
    // the cached runs' scratch, held for this A/B: pass A's key holds its paths
    let work = match (&cache, keep) {
        (Ok(c), false) => c.work()?,
        _ => None,
    };
    let no_pass = match (&cache, keep, &work) {
        (Err(why), _, _) => why.clone(),
        (Ok(_), true, _) => String::from("--keep keeps the runs' trees"),
        (Ok(c), false, None) => format!("{} is another A/B's", c.work_dir().display()),
        (Ok(_), false, Some(_)) => String::new(),
    };
    let mut pass: std::result::Result<PassFound, String> = Err(no_pass.clone());
    if let (Ok(c), Some(_), Some(x)) = (&cache, &work, &a) {
        pass = tool.find_pass(root, c, &x.exe, ask, scratch)?;
    }
    let used = build_hit.iter().map(|e| e.dir.clone()).collect();
    Ok(BaseSide {
        cache,
        build_key,
        build_hit,
        work,
        no_pass,
        pass,
        a,
        used,
    })
}

/// The run's first line: where the base comes from.
fn first_line(ask: &Ask, s: &BaseSide) -> String {
    let first = match (&ask.base_exe, &s.build_key, &s.build_hit, &s.pass) {
        (Some(p), _, _, Ok(f)) => format!("base given (--base-exe {}); {}", p.display(), pass_said(f)),
        (Some(p), _, _, Err(why)) => format!("base given (--base-exe {}); its pass not cached ({why})", p.display()),
        (None, Ok(k), Some(e), Ok(f)) => format!(
            "base from the cache (key {}: {}, built {}); {}",
            k.short(),
            e.what,
            crate::util::time::utc(e.made),
            pass_said(f)
        ),
        (None, Ok(k), Some(e), Err(why)) => format!(
            "base from the cache (key {}: {}, built {}); its pass not cached ({why})",
            k.short(),
            e.what,
            crate::util::time::utc(e.made)
        ),
        (None, Ok(k), None, _) if s.no_pass.is_empty() => format!(
            "base built (key {} not in the cache: the build is kept, and its pass after it)",
            k.short()
        ),
        (None, Ok(k), None, _) => format!(
            "base built (key {} not in the cache: the build is kept; its pass not cached: {})",
            k.short(),
            s.no_pass
        ),
        (None, Err(why), _, _) => format!("base built ({why}; nothing kept)"),
    };
    let only_b = matches!(&s.pass, Ok(PassFound { hit: Some(_), .. }));
    format!("xtask: parity ab: {first}{}", if only_b { ": only B runs" } else { "" })
}

/// What the range touches, said (information: the A/B runs whatever it says, since it was asked for).
fn say_touch(root: &Path, ask: &Ask) -> Result<()> {
    if let Some(b) = &ask.base
        && let Ok(g) = crate::util::workspace::resolved(root)
        && let Ok(base) = worktree::commit(root, b)
    {
        let head = ask.head.as_deref().map(|h| worktree::commit(root, h)).transpose()?;
        let said = format!(
            "{}..{}",
            worktree::short(&base),
            head.as_deref().map_or("the working tree", worktree::short)
        );
        let r = Range { base, head };
        if let Ok(t) = path::touch(root, &g, &r, &said) {
            println!("xtask: parity ab: {}", path::line(&t));
        }
    }
    Ok(())
}

/// A's binary: the one at hand, or the base built now — kept in the cache under its key, and its pass looked up.
fn base_binary(root: &Path, ask: &Ask, scratch: &Path, tool: &Tool, s: &mut BaseSide) -> Result<Built> {
    if let Some(a) = s.a.take() {
        return Ok(a);
    }
    let rev = ask.base.as_deref().context("no base")?;
    let built = worktree::build_at(root, rev, "base", scratch, NGFXE)?;
    let mut exe = built.exe.clone();
    if let (Ok(c), Ok(k)) = (&s.cache, &s.build_key) {
        let p = c.begin()?;
        keep_build(&built.exe, &p.dir)?;
        let e = c.commit(
            p,
            Kind::Build,
            k,
            &format!("ngfxe at {}", worktree::short(&built.commit)),
        )?;
        println!(
            "xtask: parity ab: the base's build kept: {} ({:.0} MB)",
            e.dir.display(),
            mb(e.bytes)
        );
        exe = e.dir.join(exe_name());
        s.used.push(e.dir);
        if s.work.is_some() {
            s.pass = tool.find_pass(root, c, &exe, ask, scratch)?;
            match &s.pass {
                Ok(f) => println!("xtask: parity ab: {}", pass_said(f)),
                Err(why) => println!("xtask: parity ab: its pass not cached ({why})"),
            }
        }
    }
    Ok(Built { exe, ..built })
}

/// A base's build put in the cache's entry in the making `dir`: its binary, and its built-in sounds beside it (the module
/// docs) — the entry's `ngfxe` hears its own tree's sounds wherever it runs.
fn keep_build(exe: &Path, dir: &Path) -> Result<()> {
    std::fs::copy(exe, dir.join(exe_name())).with_context(|| format!("cannot copy {}", exe.display()))?;
    if let Some(s) = exe.parent().map(|d| d.join(ngfxe_host::sounds::BESIDE))
        && s.is_dir()
    {
        crate::util::tree::copy_tree(&s, &dir.join(ngfxe_host::sounds::BESIDE))?;
    }
    Ok(())
}

/// The cache's options for the tool: pass A from its entry (`--a-tree`), or kept into one in the making (`--a-save`);
/// both in the cached runs' scratch.
fn cache_options(s: &mut BaseSide) -> Result<(Vec<OsString>, Option<ab_cache::Pending>)> {
    let (Some(w), Ok(f), Ok(c)) = (&s.work, &s.pass, &s.cache) else {
        return Ok((Vec::new(), None));
    };
    let mut extra = vec![OsString::from("--scratch"), w.dir.clone().into_os_string()];
    if let Some(e) = &f.hit {
        extra.extend([OsString::from("--a-tree"), e.dir.join("A").into_os_string()]);
        let dir = e.dir.clone();
        s.used.push(dir);
        return Ok((extra, None));
    }
    let p = c.begin()?;
    extra.extend([OsString::from("--a-save"), p.dir.join("A").into_os_string()]);
    Ok((extra, Some(p)))
}

/// After the comparison: the pass kept when the tool kept its tree (every unit of pass A ran), then the cap.
fn after(s: &mut BaseSide, pending: Option<ab_cache::Pending>, label_a: &str) -> Result<()> {
    let Ok(c) = &s.cache else {
        return Ok(());
    };
    if let (Some(p), Ok(f)) = (pending, &s.pass)
        && p.dir.join("A").is_dir()
    {
        let legs = f.key.text.lines().find_map(|l| l.strip_prefix("legs ")).unwrap_or("?");
        let e = c.commit(p, Kind::Pass, &f.key, &format!("pass A of {label_a}: legs {legs}"))?;
        println!(
            "xtask: parity ab: the base's pass kept: {} ({:.2} GB)",
            e.dir.display(),
            gb(e.bytes)
        );
        s.used.push(e.dir);
    }
    let keep: Vec<&Path> = s.used.iter().map(PathBuf::as_path).collect();
    let ev = c.evict(&keep)?;
    let removed: Vec<String> = ev
        .removed
        .iter()
        .map(|(w, n)| format!("{w} ({:.2} GB)", gb(*n)))
        .collect();
    println!(
        "xtask: parity ab: the cache ({}): {} entr{}, {:.2} GB of its cap {:.0} GB ({}){}",
        c.root().display(),
        ev.left.0,
        if ev.left.0 == 1 { "y" } else { "ies" },
        gb(ev.left.1),
        gb(c.cap()),
        ab_cache::CAP_VAR,
        if removed.is_empty() {
            String::new()
        } else {
            format!("; evicted, the least recently used first: {}", removed.join(", "))
        }
    );
    Ok(())
}

/// An A/B that did not hold with a kept pass: the kept pass dropped (removed from the cache), so that the A/B runs
/// again with pass A afresh and keeps it — the verdict that stands is the fresh one (module docs of
/// [`crate::parity::ab_cache`]). `false` when no kept pass was used.
fn drop_kept_pass(s: &mut BaseSide) -> bool {
    let Ok(f) = &mut s.pass else {
        return false;
    };
    let Some(e) = f.hit.take() else {
        return false;
    };
    println!(
        "xtask: parity ab: the A/B did not hold with the kept pass (key {}): again with pass A afresh; the kept pass is \
         dropped",
        f.key.short()
    );
    s.used.retain(|d| *d != e.dir);
    let _ = std::fs::remove_dir_all(&e.dir);
    true
}

/// A side's label: `base 1234567`, `head 89abcde + the working tree's changes`, or the binary given.
fn label(who: &str, x: &Built, dirty: bool) -> String {
    if x.commit.is_empty() {
        format!("{who} {}", x.exe.display())
    } else {
        format!(
            "{who} {}{}",
            worktree::short(&x.commit),
            if dirty { " + the working tree's changes" } else { "" }
        )
    }
}

/// The head's binary: given, built at `--head`, or built from the working tree.
fn head_binary(root: &Path, ask: &Ask, scratch: &Path) -> Result<Built> {
    match (&ask.head_exe, &ask.head) {
        (Some(p), _) => Ok(Built {
            exe: p.clone(),
            commit: String::new(),
            seconds: 0.0,
        }),
        (None, Some(rev)) => worktree::build_at(root, rev, "head", scratch, NGFXE),
        (None, None) => worktree::build_here(root, "head", scratch, NGFXE),
    }
}

/// What the A/B with `rest` needs and does not have, checked before it joins the slot's line ([`crate::util::preflight`]):
/// the data roots the environment names; `--base` and `--head` commits of `root`'s repository, `--base-exe` and
/// `--head-exe` files; `ngfxe-ab`'s `--moves` files; and the die of every build it takes — its `--build`s, else the
/// scenario builds of its `--repo` (`root` by default), as `ngfxe-ab` plans them — in the cache. `Err` for a usage
/// error.
pub(crate) fn preflight(
    root: &Path,
    rest: &[String],
    env: crate::util::preflight::Env,
) -> Result<crate::util::preflight::Missing> {
    use crate::util::preflight as pre;
    let ask = parse(rest)?;
    let mut m = pre::Missing::default();
    pre::roots(env, &mut m);
    for (flag, rev) in [("--base", &ask.base), ("--head", &ask.head)] {
        if let Some(rev) = rev {
            pre::revision(root, flag, rev, &mut m);
        }
    }
    for (flag, exe) in [("--base-exe", &ask.base_exe), ("--head-exe", &ask.head_exe)] {
        if let Some(exe) = exe {
            pre::file(flag, exe, &mut m);
        }
    }
    let (mut builds, mut repo) = (Vec::new(), root.to_path_buf());
    let mut it = ask.rest.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.clone().next()) {
            ("--build", Some(b)) => builds.push(b.clone()),
            ("--moves", Some(f)) => pre::file("--moves", Path::new(f), &mut m),
            ("--repo", Some(r)) => repo = PathBuf::from(r),
            _ => continue,
        }
        it.next();
    }
    if builds.is_empty() {
        builds = pre::scenario_builds(&repo, &mut m);
    }
    let cache = pre::cache(env, &mut m);
    pre::dies(cache.as_deref(), &builds, &mut m);
    Ok(m)
}

/// The `parity ab` arguments of a command line `slot -- …` runs, when it is one: `cargo xtask parity ab …`, or an
/// xtask binary's `parity ab …`.
fn wrapped(cmd: &[String]) -> Option<&[String]> {
    let at = cmd.windows(2).position(|w| w[0] == "parity" && w[1] == "ab")?;
    let xtask = |a: &String| Path::new(a).file_stem().is_some_and(|s| s == "xtask");
    cmd[..at].iter().any(xtask).then(|| &cmd[at + 2..])
}

/// `slot -- …`'s check before its line ([`crate::util::slot::Before`]): a `parity ab` it wraps ([`wrapped`]) refuses now
/// what its first step would ([`preflight`]), not after the wait; any other command passes.
pub(crate) fn before_the_line(root: &Path, cmd: &[String]) -> Result<()> {
    before_the_line_in(root, cmd, &ngfxe_host::roots::process_env)
}

/// [`before_the_line`] with the preflight reading `env`.
fn before_the_line_in(root: &Path, cmd: &[String], env: crate::util::preflight::Env) -> Result<()> {
    if let Some(ab) = wrapped(cmd) {
        let missing = preflight(root, ab, env)?;
        if !missing.is_empty() {
            bail!("the parity ab it runs: {}", missing.refusal());
        }
    }
    Ok(())
}

/// The command; `Err` for what stops it before the comparison.
pub(crate) fn ab(root: &Path, rest: &[String]) -> Result<u8> {
    ab_in(root, rest, &ngfxe_host::roots::process_env)
}

/// [`ab`] with its preflight reading `env`; the run after it reads the process's environment.
fn ab_in(root: &Path, rest: &[String], env: crate::util::preflight::Env) -> Result<u8> {
    let missing = preflight(root, rest, env)?;
    if !missing.is_empty() {
        bail!("{}", missing.refusal());
    }
    let ask = parse(rest)?;
    if let Some(w) = crate::util::space::cache_low() {
        println!("xtask: parity ab: warning: {w}");
    }
    let t0 = Instant::now();
    let _slot = slot::take_here(root, &format!("parity ab {}", rest.join(" ")))?;
    let scratch = TempDir::new("ab")
        .map_err(anyhow::Error::msg)
        .context("the A/B's scratch directory")?;
    let tool = Tool::build(root)?;
    let mut s = base_side(root, &ask, scratch.path(), &tool)?;
    println!("{}", first_line(&ask, &s));
    say_touch(root, &ask)?;
    let a = base_binary(root, &ask, scratch.path(), &tool, &mut s)?;
    let b = head_binary(root, &ask, scratch.path())?;
    let dirty = ask.head.is_none() && ask.head_exe.is_none() && worktree::dirty(root);
    let (la, lb) = (label("base", &a, false), label("head", &b, dirty));
    let (extra, pending) = cache_options(&mut s)?;
    let a_said = if a.seconds > 0.0 {
        format!("built A in {:.0} s", a.seconds)
    } else if ask.base_exe.is_some() {
        String::from("A given")
    } else {
        String::from("A's build from the cache")
    };
    println!("xtask: parity ab: {a_said}, B in {:.0} s; comparing", b.seconds);
    let mut code = compare(root, &tool.exe, (&a, &la), (&b, &lb), &extra, &ask.rest)?;
    if code != 0 && drop_kept_pass(&mut s) {
        let (extra, pending) = cache_options(&mut s)?;
        code = compare(root, &tool.exe, (&a, &la), (&b, &lb), &extra, &ask.rest)?;
        after(&mut s, pending, &la)?;
    } else {
        after(&mut s, pending, &la)?;
    }
    // the worktrees in it are removed by theirs first
    drop(s);
    drop(scratch);
    println!(
        "xtask: parity ab: {:.0} s in all (the builds, both passes and the comparison)",
        t0.elapsed().as_secs_f64()
    );
    Ok(code)
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}

/// `cargo xtask parity ab …`: [`ab`]'s exit code; 2 for what stopped it, or for a `parity` without `ab`.
pub(crate) fn command(root: &Path, rest: &[String]) -> ExitCode {
    let Some(("ab", rest)) = rest.split_first().map(|(c, r)| (c.as_str(), r)) else {
        eprintln!("xtask: error: parity: `parity ab` is its one command (`cargo xtask parity --help`)");
        return ExitCode::from(2);
    };
    match ab(root, rest) {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("xtask: parity ab: {e:#}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;

    use super::{TempDir, ab_in, before_the_line_in, exe_name, keep_build, preflight, wrapped};

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    /// An environment naming `cache` as `NGFXE_CACHE` and nothing else: a test's own empty cache, never the host's.
    fn only_cache(cache: &Path) -> impl Fn(&str) -> Option<OsString> {
        let cache = OsString::from(cache);
        move |name| (name == "NGFXE_CACHE").then(|| cache.clone())
    }

    /// The A/B's preflight names every missing input at once — a base that is no commit, a moves file that is not
    /// there, each build without a die (with the command that makes it) — and nothing when all are there.
    #[test]
    fn the_preflight_names_every_missing_input_at_once() {
        let scratch = TempDir::new("ab-preflight").unwrap();
        let d = scratch.path();
        let root = crate::util::tree::repo_root();
        // a scenario build of the tables', whichever comes first: a run that names no build takes them all
        let have =
            crate::util::preflight::scenario_builds(&root, &mut crate::util::preflight::Missing::default())[0].clone();
        let die = d.join("dies").join(&have).join("r3");
        std::fs::create_dir_all(&die).unwrap();
        std::fs::write(die.join("final.nor"), b"a die").unwrap();
        let cache = OsString::from(d);
        let env = |name: &str| (name == "NGFXE_CACHE").then(|| cache.clone());
        let absent = d.join("absent.moves").display().to_string();
        let m = preflight(
            &root,
            &args(&[
                "--base",
                "no-such-revision-ngfxe",
                "--build",
                &have,
                "--leg",
                "dsp",
                "--build",
                "bb20-0200",
                "--moves",
                &absent,
            ]),
            &env,
        )
        .unwrap();
        assert_eq!(m.0.len(), 3, "{m:?}");
        assert!(
            m.0[0].starts_with("--base no-such-revision-ngfxe: no such commit"),
            "{m:?}"
        );
        assert!(
            m.0[1].starts_with("--moves ") && m.0[1].contains("cannot be read"),
            "{m:?}"
        );
        assert!(
            m.0[2].starts_with("no die for bb20-0200") && m.0[2].contains("ngfxe factory build bb20-0200"),
            "{m:?}"
        );
        let refusal = m.refusal();
        assert!(refusal.starts_with("not started (the slot's line not joined): 3 input(s) missing"));
        // everything there: nothing missing
        let ok = preflight(&root, &args(&["--base", "HEAD", "--build", &have]), &env).unwrap();
        assert!(ok.is_empty(), "{ok:?}");
        // no build named: the scenario builds, each without a die here but that one's
        let all = preflight(&root, &args(&["--base", "HEAD"]), &env).unwrap();
        assert!(
            !all.is_empty() && all.0.iter().all(|w| w.starts_with("no die for ")),
            "{all:?}"
        );
        assert!(!all.0.iter().any(|w| w.contains(&format!("{have} "))), "{all:?}");
        // the cache set but missing: said once, the dies not looked for
        let gone = OsString::from(d.join("gone"));
        let env_gone = |name: &str| (name == "NGFXE_CACHE").then(|| gone.clone());
        let m = preflight(&root, &args(&["--base", "HEAD", "--build", &have]), &env_gone).unwrap();
        assert_eq!(m.0.len(), 1, "{m:?}");
        assert_eq!(
            m.0[0],
            format!(
                "`NGFXE_CACHE` is set to {} but that is not a directory",
                d.join("gone").display()
            ),
            "the host's one wording"
        );
    }

    /// The A/B refuses before it takes the slot: a run whose base is no commit returns its refusal without waiting
    /// (were the slot taken first, this test would wait in its line).
    #[test]
    fn the_ab_refuses_before_it_joins_the_line() {
        let scratch = TempDir::new("ab-refuses").unwrap();
        let e = ab_in(
            &crate::util::tree::repo_root(),
            &args(&["--base", "no-such-revision-ngfxe", "--build", "no-such-build-ngfxe"]),
            &only_cache(scratch.path()),
        )
        .unwrap_err()
        .to_string();
        assert!(
            e.starts_with("not started (the slot's line not joined): 2 input(s) missing"),
            "{e}"
        );
        assert!(
            e.contains("no-such-revision-ngfxe") && e.contains("no die for no-such-build-ngfxe"),
            "{e}"
        );
    }

    /// A command line `slot -- …` wraps is a `parity ab` when an xtask runs it: its arguments after `ab`.
    #[test]
    fn a_wrapped_ab_is_found() {
        // `cargo xtask parity ab …`, cargo named by the path cargo gave the build (the sources start no cargo of their own: util::process::cargo)
        let c = args(&[env!("CARGO"), "xtask", "parity", "ab", "--base", "HEAD"]);
        assert_eq!(wrapped(&c), Some(&c[4..]));
        let exe = Path::new("C:/target/debug/xtask.exe").display().to_string();
        let c = args(&[&exe, "parity", "ab"]);
        assert_eq!(wrapped(&c).map(<[String]>::len), Some(0));
        assert_eq!(wrapped(&args(&["bash", "C:/work/t-ab.sh"])), None);
        assert_eq!(wrapped(&args(&[env!("CARGO"), "run", "parity", "ab"])), None);
    }

    /// `slot -- … parity ab …` refuses before it waits when the A/B it wraps lacks an input, and lets any other
    /// command through.
    #[test]
    fn a_wrapped_ab_missing_an_input_is_refused_before_the_line() {
        let root = crate::util::tree::repo_root();
        let scratch = TempDir::new("ab-wrapped").unwrap();
        let env = only_cache(scratch.path());
        let cmd = args(&[
            env!("CARGO"),
            "xtask",
            "parity",
            "ab",
            "--base",
            "no-such-revision-ngfxe",
        ]);
        let e = before_the_line_in(&root, &cmd, &env).unwrap_err().to_string();
        assert!(
            e.starts_with("the parity ab it runs: not started (the slot's line not joined)"),
            "{e}"
        );
        assert!(e.contains("--base no-such-revision-ngfxe: no such commit"), "{e}");
        assert!(before_the_line_in(&root, &args(&[env!("CARGO"), "test", "--test", "web_app"]), &env).is_ok());
    }

    /// A base's build kept in the cache keeps its built-in sounds beside its binary, folders and all.
    #[test]
    fn a_kept_base_keeps_its_sounds_beside_it() {
        let scratch = TempDir::new("ab-keep-sounds").unwrap();
        let d = scratch.path();
        let (side, entry) = (d.join("base"), d.join("entry"));
        let sounds = side.join(ngfxe_host::sounds::BESIDE);
        std::fs::create_dir_all(sounds.join("calls")).unwrap();
        std::fs::create_dir_all(&entry).unwrap();
        std::fs::write(side.join(exe_name()), b"a program").unwrap();
        std::fs::write(sounds.join(ngfxe_host::sounds::MANIFEST), b"{}").unwrap();
        std::fs::write(sounds.join("calls").join("c.ogg"), b"OggS").unwrap();
        keep_build(&side.join(exe_name()), &entry).unwrap();
        std::fs::remove_dir_all(&side).unwrap();
        let kept = entry.join(ngfxe_host::sounds::BESIDE);
        assert_eq!(std::fs::read(entry.join(exe_name())).unwrap(), b"a program");
        assert!(
            kept.join(ngfxe_host::sounds::MANIFEST).is_file(),
            "the manifest beside the kept binary"
        );
        assert_eq!(std::fs::read(kept.join("calls").join("c.ogg")).unwrap(), b"OggS");
    }
}
