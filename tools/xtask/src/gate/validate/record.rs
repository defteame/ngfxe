// SPDX-License-Identifier: MPL-2.0

//! **The gate's record, and the run key that lets a cut run resume.**
//!
//! **The record** is `target/validate/steps.json` (schema [`SCHEMA`]), written whole after every step ([`write()`]:
//! a temporary sibling written, synced and renamed over it), so a cut leaves the last whole record, never half of one. It
//! says the run — its tier, family and builds, its run key with HEAD and the hash of the tree's changes beside it, when
//! it started, when it was last written (`written_unix`), whether it ran to its end (`complete`), the steps it was
//! asked for (`selection`: `--from`, `--only`), why it stopped short (`stopped`) and why its tree is not its key's
//! (`tree_moved`: the tree changed during the run) — and per step its key, name, outcome and clocks, the run key it ran
//! under, when it ended (`ended_unix`), whether this run took it from the record (`from_record`) and the tests it ran
//! (`tests`; `tests_fell_from`, the row's last count, where it ran fewer).
//!
//! **`--resume`** takes from the record each step it holds as a pass under this run's key ([`read`]): not run, its line
//! and the run's last line saying so. A failure, a skip of any kind and a pass under another key run again; a record
//! cut mid-write, empty, of another schema or of another tier is no record, and the run says so in one line; and so is
//! the record of a run whose tree changed while it ran (HEAD or its changes, read again when the heavy-gate slot is
//! taken and at the run's end): its passes vouch for no one tree.
//!
//! **The run key** ([`run_key`]) is a SHA-256 over what can change a step's verdict:
//! 1. HEAD;
//! 2. the tree's changes ([`tree`]): the index against HEAD and the working tree against the index (binary diffs), and
//!    each untracked file that is not ignored (its path and the SHA-256 of its bytes), in the repository and in each
//!    submodule checked out (its own HEAD too), down every level — a clean tree's are none, whatever its HEAD;
//! 3. the base the branch is judged against (`NGFXE_PARITY_BASE` resolved, else the merge base with `main`:
//!    `crate::parity::inputs::default_range`), which `gui-path`, `parity-path` and the A/B judge by, and which can move while
//!    the rest stays;
//! 4. the tier, `--family` and the builds the per-build rows run on;
//! 5. the environment ([`keyed`]): every `NGFXE_` variable but the slot's two (`NGFXE_SLOT`, `NGFXE_SLOT_HELD`: its
//!    holder's bookkeeping, another in each process), and `RUSTFLAGS`, `RUSTDOCFLAGS`, `CARGO_ENCODED_RUSTFLAGS` and
//!    every `CARGO_PROFILE_*` and `CARGO_BUILD_*`. **The values are hashed, never written** (`NGFXE_REGISTRY_KEY` is a
//!    secret): the record holds the key alone;
//! 6. this program's build ([`this_build`]: its file's length and time), so a gate built again never vouches for the
//!    passes of the one before.
//!
//! **The variables the gate's own sources name** (a test holds this list to `validate.rs` and `validate/`), all under
//! the `NGFXE_` rule, which is wider on purpose — a step starts cargo and test binaries that inherit the whole
//! environment and read more than these:
//! - validate itself: `NGFXE_ALLOW_SKIPS`, `NGFXE_GUI_PATH`, `NGFXE_PARITY_AB`, `NGFXE_PARITY_BASE`,
//!   `NGFXE_PARITY_MOVES`, `NGFXE_PARITY_SCENARIO_MODE`, `NGFXE_REQUIRE_CORPUS` (the firmware profile), `NGFXE_GATE_TMP`
//!   (its temporary folder, handed to what it starts), and `NGFXE_BUILDS`, which it sets for the per-build rows from
//!   `--builds`;
//! - the steps' rows: `NGFXE_JOBS`, `NGFXE_CACHE`, `NGFXE_FIRMWARES`, `NGFXE_BB5_FIRMWARES`, `NGFXE_DCT3_FIRMWARES`,
//!   `NGFXE_CORPUS`, `NGFXE_LIBRARY`, `NGFXE_CHROME`, `NGFXE_FIREFOX`, `NGFXE_WEB_DIST`, `NGFXE_GATEWAY_EXE`,
//!   `NGFXE_DESKTOP_EXE`, `NGFXE_STUDIO_EXE`, `NGFXE_DESKTOP_APP`, `NGFXE_UPDATE_ZIPS`, `NGFXE_RELEASE`,
//!   `NGFXE_SAME_CLI`, `NGFXE_GOLDEN_TRIALS`, `NGFXE_XLAT_LOCKSTEP`, `NGFXE_ARM_REF`, `NGFXE_AUDIT_STEPS`,
//!   `NGFXE_AUDIT_FULL_STEPS`, `NGFXE_SINGLESTEP_MAX`, `NGFXE_SNAPSHOT_PLANS`, `NGFXE_POC_LINK`, `NGFXE_ORACLE_AMR`,
//!   `NGFXE_DIFF_SCALE`, `NGFXE_BB5_FULL`, `NGFXE_NOR_DUMP`, `NGFXE_WD2_KMEM`.
//!
//! **The tests each row ran** (`tests` in the record, where its output says them: nextest's summary, else libtest's
//! result lines, [`super::runner::tests_counted`]) are also kept apart, a row's last count in `counts.json` beside the
//! record ([`Count`]), whatever later runs select. A row that runs fewer tests than its last count under the same
//! conditions says so in a loud line (`FEWER`), and the run's end names it again: a test removed, or one a change to
//! what selects the row's tests no longer reaches (a renamed program, a filter, a row split into processes). It is a
//! line, not a failure: a change that removes tests on purpose is seen once, and the count it leaves is the next run's.
//!
//! **A step taken from the record vouches for its verdict, never for its outputs.** A cut can zero output files
//! written up to about two minutes before it, also outside the step in flight, and a zero-filled file compresses to
//! almost nothing, so `web-app-size` and `studio-size` could pass falsely. Hence **the window**: in the record of a run
//! that did not end, a pass that ended within [`RECENT_S`] of the record's last write runs again (as does a step with
//! no end time). As a backstop, `web-app-size` and `studio-size` refuse a file of all NUL bytes and an empty module
//! before they measure (`crate::ship::web_app`).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ngfxe_digest::{Hex, Sha256};
use ngfxe_host::files::{sha256_file, sibling, write_atomic};

use crate::util::{process::git_in, tree::validate_dir};

/// The record's schema.
pub(super) const SCHEMA: &str = "ngfxe.validate.steps/2";

/// The window: in the record of a run that did not end, a pass that ended less than this many seconds
/// before the record's last write is not taken — a cut can zero what was written about two minutes before it.
pub(super) const RECENT_S: u64 = 180;

/// The record's path in the checkout at `root`.
pub(super) fn path(root: &Path) -> PathBuf {
    validate_dir(root).join("steps.json")
}

/// The schema of the rows' last counts ([`counts_path`]).
pub(super) const COUNTS_SCHEMA: &str = "ngfxe.validate.counts/1";

/// The rows' last counts of tests in the checkout at `root`: `counts.json` beside the record.
pub(super) fn counts_path(root: &Path) -> PathBuf {
    validate_dir(root).join("counts.json")
}

/// A row's last count of the tests it ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Count {
    /// The tests it ran.
    pub(super) tests: u64,
    /// What the count depends on beyond the tree: the builds a per-build row ran on and whether the firmware profile
    /// was on. Two counts compare only under the same.
    pub(super) under: String,
    /// HEAD when it ran.
    pub(super) head: String,
}

/// The rows' last counts the text of `counts.json` holds, by row key; none where it is no such file (cut, empty, of
/// another schema).
pub(super) fn read_counts(text: &str) -> BTreeMap<String, Count> {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(text) else {
        return BTreeMap::new();
    };
    if doc["schema"].as_str() != Some(COUNTS_SCHEMA) {
        return BTreeMap::new();
    }
    doc["rows"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| {
            Some((
                k.clone(),
                Count {
                    tests: v["tests"].as_u64()?,
                    under: v["under"].as_str()?.to_owned(),
                    head: v["head"].as_str().unwrap_or_default().to_owned(),
                },
            ))
        })
        .collect()
}

/// `counts.json`'s document for `counts`.
pub(super) fn counts_doc(counts: &BTreeMap<String, Count>) -> serde_json::Value {
    let rows: serde_json::Map<String, serde_json::Value> = counts
        .iter()
        .map(|(k, c)| {
            (
                k.clone(),
                serde_json::json!({ "tests": c.tests, "under": c.under, "head": c.head }),
            )
        })
        .collect();
    serde_json::json!({ "schema": COUNTS_SCHEMA, "rows": rows })
}

/// Writes `doc` as the whole record at `path` (`steps.json.tmp` written and synced, then renamed over it): the record
/// as it was, or all new.
pub(super) fn write(path: &Path, doc: &serde_json::Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(doc).map_err(|e| e.to_string())?;
    write_atomic(path, &sibling(path, ".tmp"), format!("{text}\n").as_bytes()).map_err(|e| e.to_string())
}

/// What the run key is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Inputs {
    /// `git rev-parse HEAD`.
    pub(super) head: String,
    /// The SHA-256 of the tree's changes ([`tree`]).
    pub(super) diff_hash: String,
    /// The commit the branch is judged against, where there is one.
    pub(super) base: Option<String>,
    /// The tier.
    pub(super) tier: String,
    /// `--family`.
    pub(super) family: Option<String>,
    /// The builds the per-build rows run on (`None`: every build).
    pub(super) builds: Option<String>,
    /// The variables the key takes ([`keyed`]), sorted by name.
    pub(super) env: Vec<(String, String)>,
    /// This program's build ([`this_build`]).
    pub(super) build: String,
}

/// One input into `h`: its name, then its value's length and bytes (`None`: a byte of its own), so no two sets of
/// inputs spell alike.
fn put(h: &mut Sha256, name: &str, value: Option<&[u8]>) {
    h.update(name.as_bytes());
    match value {
        None => h.update(&[0]),
        Some(v) => {
            h.update(&[1]);
            h.update(&(v.len() as u64).to_le_bytes());
            h.update(v);
        }
    }
}

/// The run key of `i`: the SHA-256 of its inputs, in hex.
pub(super) fn run_key(i: &Inputs) -> String {
    let mut h = Sha256::new();
    put(&mut h, "schema", Some(SCHEMA.as_bytes()));
    put(&mut h, "head", Some(i.head.as_bytes()));
    put(&mut h, "diff", Some(i.diff_hash.as_bytes()));
    put(&mut h, "base", i.base.as_deref().map(str::as_bytes));
    put(&mut h, "tier", Some(i.tier.as_bytes()));
    put(&mut h, "family", i.family.as_deref().map(str::as_bytes));
    put(&mut h, "builds", i.builds.as_deref().map(str::as_bytes));
    for (name, value) in &i.env {
        put(&mut h, "variable", Some(name.as_bytes()));
        put(&mut h, "value", Some(value.as_bytes()));
    }
    put(&mut h, "build", Some(i.build.as_bytes()));
    Hex(&h.finalize()).to_string()
}

/// Whether the variable `name` goes into the run key.
pub(super) fn keyed(name: &str) -> bool {
    if name == crate::util::env::SLOT || name == crate::util::env::SLOT_HELD {
        return false;
    }
    name.starts_with("NGFXE_")
        || matches!(name, "RUSTFLAGS" | "RUSTDOCFLAGS" | "CARGO_ENCODED_RUSTFLAGS")
        || name.starts_with("CARGO_PROFILE_")
        || name.starts_with("CARGO_BUILD_")
}

/// The variables of `vars` (the process's) the key takes ([`keyed`]), sorted by name.
pub(super) fn key_vars(vars: impl IntoIterator<Item = (OsString, OsString)>) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vars
        .into_iter()
        .map(|(n, x)| (n.to_string_lossy().into_owned(), x.to_string_lossy().into_owned()))
        .filter(|(n, _)| keyed(n))
        .collect();
    v.sort();
    v
}

/// `git ARGS` in `dir` ([`git_in`]): its output's bytes.
fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = git_in(dir).args(args).output().context("cannot run git")?;
    if !out.status.success() {
        bail!(
            "`git {}` failed in {}: {}",
            args.join(" "),
            dir.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}

/// What `git diff` is asked, so that neither a setting nor a helper changes the bytes hashed.
const DIFF: [&str; 7] = [
    "--binary",
    "--full-index",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-renames",
    "--ignore-submodules=none",
];

/// HEAD and the SHA-256 of the tree's changes at `root`.
///
/// # Errors
/// Git could not be run, or answered with an error (not a repository).
pub(super) fn tree(root: &Path) -> Result<(String, String)> {
    let head = String::from_utf8_lossy(&git(root, &["rev-parse", "HEAD"])?)
        .trim()
        .to_owned();
    let mut h = Sha256::new();
    changes(root, ".", &mut h)?;
    Ok((head, Hex(&h.finalize()).to_string()))
}

/// The changes of the repository checked out at `dir` (`rel` from the root) into `h`, then its submodules'.
fn changes(dir: &Path, rel: &str, h: &mut Sha256) -> Result<()> {
    put(h, "repository", Some(rel.as_bytes()));
    if rel != "." {
        // a submodule's own HEAD (the root's is the key's input of its own)
        put(h, "head", Some(&git(dir, &["rev-parse", "HEAD"])?));
    }
    let index: Vec<&str> = ["diff", "--cached"].into_iter().chain(DIFF).collect();
    put(h, "index", Some(&git(dir, &index)?));
    let worktree: Vec<&str> = ["diff"].into_iter().chain(DIFF).collect();
    put(h, "worktree", Some(&git(dir, &worktree)?));
    let untracked = git(dir, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    for path in untracked.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let p = String::from_utf8_lossy(path);
        put(h, "untracked", Some(path));
        put(
            h,
            "bytes",
            sha256_file(&dir.join(&*p)).ok().as_ref().map(<[u8; 32]>::as_slice),
        );
    }
    // a submodule: a gitlink of the index (`160000 <object> <stage>\t<path>`), checked out or not
    let staged = git(dir, &["ls-files", "-z", "--stage"])?;
    for entry in staged.split(|b| *b == 0).filter(|e| e.starts_with(b"160000 ")) {
        let e = String::from_utf8_lossy(entry);
        let Some((_, sub)) = e.split_once('\t') else {
            continue;
        };
        let at = format!("{rel}/{sub}");
        if dir.join(sub).join(".git").exists() {
            changes(&dir.join(sub), &at, h)?;
        } else {
            put(h, "not checked out", Some(at.as_bytes()));
        }
    }
    Ok(())
}

/// This program's build as the key takes it: its file's length and modification time; `None` where either cannot be
/// read.
pub(super) fn this_build() -> Option<String> {
    let m = std::env::current_exe().ok()?.metadata().ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{} bytes, modified {} ns after 1970", m.len(), t.as_nanos()))
}

/// A run key, with the two inputs the record says beside it (to tell why a record's passes are not this run's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Key {
    /// The key ([`run_key`]).
    pub(super) key: String,
    /// HEAD.
    pub(super) head: String,
    /// The SHA-256 of the tree's changes.
    pub(super) diff_hash: String,
}

impl Key {
    /// The key of `i`.
    pub(super) fn of(i: &Inputs) -> Key {
        Key {
            key: run_key(i),
            head: i.head.clone(),
            diff_hash: i.diff_hash.clone(),
        }
    }
}

/// This run's key: the tree at `root`, the options, the base, the process's environment and this program's build; why
/// not, where git or this program's file cannot be read.
pub(super) fn this_run(root: &Path, tier: &str, family: Option<&str>, builds: Option<&str>) -> Result<Key, String> {
    let (head, diff_hash) = tree(root).map_err(|e| format!("{e:#}"))?;
    let build = this_build().ok_or("this program's file could not be read")?;
    Ok(Key::of(&Inputs {
        head,
        diff_hash,
        base: crate::parity::inputs::default_range(root).map(|(r, _)| r.base),
        tier: tier.to_owned(),
        family: family.map(str::to_owned),
        builds: builds.map(str::to_owned),
        env: key_vars(std::env::vars_os()),
        build,
    }))
}

/// A pass the record holds under this run's key, as a resumed run takes it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Kept {
    /// What the step noted (`None`: a plain pass).
    pub(super) note: Option<String>,
    /// Its wall-clock seconds when it ran.
    pub(super) secs: f64,
    /// Its CPU seconds when it ran.
    pub(super) cpu: Option<f64>,
    /// The host's busy share when it ran.
    pub(super) load: Option<f64>,
    /// When it ended (seconds since 1970).
    pub(super) ended: Option<u64>,
    /// The tests it ran, where its output said them.
    pub(super) tests: Option<u64>,
}

/// `n` and `one`, plural (`many`) unless `n` is 1.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What a resumed run takes from the record `text` of the tier `tier`: the passes it holds under `key`, by step key,
/// but those the window leaves out; and a line saying what it held, or why it is no record of this run.
pub(super) fn read(text: &str, tier: &str, key: &Key) -> (BTreeMap<String, Kept>, String) {
    let none = |why: String| {
        (
            BTreeMap::new(),
            format!("nothing taken from the record: {why}; every step runs"),
        )
    };
    let doc: serde_json::Value = match serde_json::from_str(text) {
        Ok(d) => d,
        Err(e) => return none(format!("it is not a whole record ({e})")),
    };
    let schema = doc["schema"].as_str().unwrap_or("none");
    if schema != SCHEMA {
        return none(format!("its schema is `{schema}`, not `{SCHEMA}`"));
    }
    let of = doc["tier"].as_str().unwrap_or("none");
    if of != tier {
        return none(format!("it is tier `{of}`'s, not `{tier}`'s"));
    }
    if let Some(why) = doc["tree_moved"].as_str() {
        return none(format!(
            "the tree changed while that run ran ({why}): its passes vouch for no one tree"
        ));
    }
    if doc["run_key"].as_str() != Some(key.key.as_str()) {
        let short = |s: &str| s.chars().take(12).collect::<String>();
        let why = match (doc["head"].as_str(), doc["diff_hash"].as_str()) {
            (h, _) if h != Some(key.head.as_str()) => format!(
                "HEAD is {}, the record's {}",
                short(&key.head),
                h.map_or_else(|| String::from("none"), short)
            ),
            (_, d) if d != Some(key.diff_hash.as_str()) => String::from("the tree's changes are not the record's"),
            _ => String::from("its run key is another: the options, the base, the environment or this program's build"),
        };
        return none(why);
    }
    let Some(steps) = doc["steps"].as_array() else {
        return none(String::from("it holds no steps"));
    };
    let complete = doc["complete"].as_bool().unwrap_or(false);
    let written = doc["written_unix"].as_u64();
    let (mut kept, mut recent) = (BTreeMap::new(), Vec::new());
    for s in steps {
        let (Some(k), Some("pass")) = (s["key"].as_str(), s["outcome"].as_str()) else {
            continue;
        };
        if s["run_key"].as_str() != Some(key.key.as_str()) {
            continue;
        }
        let ended = s["ended_unix"].as_u64();
        if !complete && !matches!((ended, written), (Some(e), Some(w)) if e.saturating_add(RECENT_S) <= w) {
            recent.push(k);
            continue;
        }
        kept.insert(
            k.to_owned(),
            Kept {
                note: s["note"].as_str().map(str::to_owned),
                secs: s["wall_s"].as_f64().unwrap_or(0.0),
                cpu: s["cpu_s"].as_f64(),
                load: s["host_busy"].as_f64(),
                ended,
                tests: s["tests"].as_u64(),
            },
        );
    }
    let mut said = format!(
        "the record of the run started {} ({}) holds {} under this run's key: taken, not run",
        doc["started"].as_str().unwrap_or("at an unknown time"),
        if complete {
            String::from("it ran to its end")
        } else {
            format!("cut after {}", count(steps.len(), "step", "steps"))
        },
        count(kept.len(), "pass", "passes")
    );
    if !recent.is_empty() {
        said.push_str(&format!(
            "; {} that ended within {RECENT_S} s of its last write {} again (a cut can zero what was written just \
             before it): {}",
            count(recent.len(), "pass", "passes more"),
            if recent.len() == 1 { "runs" } else { "run" },
            recent.join(", ")
        ));
    }
    (kept, said)
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;

    use ngfxe_testkit::scratch::TempDir;

    use super::{Inputs, Key, RECENT_S, SCHEMA, key_vars, keyed, read, run_key, tree};

    /// The inputs of a run of the tier `stub` (the runner's tests' too).
    pub(in crate::gate::validate) fn inputs() -> Inputs {
        Inputs {
            head: "1".repeat(40),
            diff_hash: "2".repeat(64),
            base: Some("3".repeat(40)),
            tier: String::from("stub"),
            family: None,
            builds: None,
            env: vec![(String::from(crate::util::env::PARITY_BASE), String::from("main"))],
            build: String::from("1 bytes, modified 1 ns after 1970"),
        }
    }

    /// An input of the key changed: what changes, and how.
    type Change = (&'static str, fn(&mut Inputs));

    /// The key moves with each input — HEAD, the tree's changes, the base, the tier, the family, the builds, a variable
    /// changed, added or taken away, this program's build — and with nothing else.
    #[test]
    fn the_run_key_moves_with_each_input() {
        let k = run_key(&inputs());
        assert_eq!(k.len(), 64);
        assert_eq!(run_key(&inputs()), k, "the same inputs, the same key");
        let changed: [Change; 11] = [
            ("HEAD", |i| i.head = "4".repeat(40)),
            ("the diff hash", |i| i.diff_hash = "5".repeat(64)),
            ("the base", |i| i.base = Some("6".repeat(40))),
            ("no base", |i| i.base = None),
            ("the tier", |i| i.tier = String::from("other")),
            ("the family", |i| i.family = Some(String::from("upp"))),
            ("the builds", |i| i.builds = Some(String::from("ab12-0100"))),
            ("a variable changed", |i| i.env[0].1 = String::from("v1.0")),
            ("a variable added", |i| {
                i.env.push((String::from(crate::util::env::ALLOW_SKIPS), String::new()));
            }),
            ("a variable taken away", |i| i.env.clear()),
            ("this program's build", |i| i.build = String::from("2 bytes")),
        ];
        let mut seen = BTreeSet::from([k.clone()]);
        for (what, change) in changed {
            let mut i = inputs();
            change(&mut i);
            assert!(seen.insert(run_key(&i)), "{what}: the key did not move");
        }
        // an empty family is not no family
        let (mut a, mut b) = (inputs(), inputs());
        a.family = Some(String::new());
        b.family = None;
        assert_ne!(run_key(&a), run_key(&b));
    }

    /// The key takes every `NGFXE_` variable but the slot's two, and the build's flags; nothing else, sorted.
    #[test]
    fn the_key_takes_the_gates_variables_and_the_builds_flags() {
        for name in [
            crate::util::env::PARITY_BASE,
            crate::util::env::REGISTRY_KEY,
            crate::util::env::ALLOW_SKIPS,
            "RUSTFLAGS",
            "RUSTDOCFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_PROFILE_DEV_DEBUG",
            "CARGO_BUILD_JOBS",
        ] {
            assert!(keyed(name), "{name}");
        }
        for name in [
            crate::util::env::SLOT,
            crate::util::env::SLOT_HELD,
            "PATH",
            "CARGO_TARGET_DIR",
            "CARGO_INCREMENTAL",
            "ngfxe_lower",
        ] {
            assert!(!keyed(name), "{name}");
        }
        let vars = [
            ("PATH", "/bin"),
            (crate::util::env::SLOT_HELD, "1"),
            (crate::util::env::PARITY_BASE, "main"),
            ("RUSTFLAGS", "-C x"),
            (crate::util::env::ALLOW_SKIPS, "a::b"),
        ]
        .map(|(n, v)| (n.into(), v.into()));
        let got: Vec<String> = key_vars(vars).into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            got,
            [
                crate::util::env::ALLOW_SKIPS,
                crate::util::env::PARITY_BASE,
                "RUSTFLAGS"
            ]
        );
    }

    /// `git ARGS` in `dir`, a repository of the test's own.
    fn git(dir: &Path, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.hooksPath="])
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git runs");
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }

    /// The tree's hash moves with a change unstaged, the same change staged, an untracked file and its bytes; not with
    /// an ignored file; and it is HEAD's own once the change is committed and the untracked file gone.
    #[test]
    fn the_tree_hash_moves_with_staged_unstaged_and_untracked_changes() {
        let scratch = TempDir::new("xtask-record-tree").unwrap();
        let dir = scratch.path();
        git(dir, &["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.join(".gitignore"), "ignored/\n").unwrap();
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "base"]);
        let (head, clean) = tree(dir).unwrap();
        assert_eq!(head.len(), 40);
        let mut seen = BTreeSet::from([clean.clone()]);
        let mut moved = |what: &str| {
            let (h, d) = tree(dir).unwrap();
            assert_eq!(h, head, "{what}: HEAD");
            assert!(seen.insert(d), "{what}: the hash did not move");
        };
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        moved("unstaged");
        git(dir, &["add", "a.txt"]);
        moved("the same change staged");
        std::fs::write(dir.join("new.txt"), "x\n").unwrap();
        moved("an untracked file");
        std::fs::write(dir.join("new.txt"), "y\n").unwrap();
        moved("the untracked file's bytes");
        let before = tree(dir).unwrap().1;
        std::fs::create_dir_all(dir.join("ignored")).unwrap();
        std::fs::write(dir.join("ignored").join("out.bin"), "z").unwrap();
        assert_eq!(tree(dir).unwrap().1, before, "an ignored file moved it");
        std::fs::remove_file(dir.join("new.txt")).unwrap();
        git(dir, &["commit", "-q", "-m", "two"]);
        let (h2, d2) = tree(dir).unwrap();
        assert_ne!(h2, head);
        assert_eq!(d2, clean, "a clean tree's changes are none, whatever its HEAD");
    }

    /// A record whose run did not end: a pass that ended `ago` seconds before its last write, for each of `a`, `b`, `c`
    /// (`None`: no end time).
    fn record(complete: bool, key: &Key, ago: [Option<u64>; 3]) -> String {
        let written = 1_000_000_u64;
        let steps: Vec<serde_json::Value> = ["a", "b", "c"]
            .iter()
            .zip(ago)
            .map(|(k, ago)| {
                serde_json::json!({
                    "key": k, "name": format!("step {k}"), "outcome": "pass", "note": null, "wall_s": 1.5,
                    "cpu_s": null, "host_busy": null, "run_key": key.key, "from_record": false,
                    "ended_unix": ago.map(|a| written - a),
                })
            })
            .collect();
        serde_json::json!({
            "schema": SCHEMA, "tier": "stub", "run_key": key.key, "head": key.head, "diff_hash": key.diff_hash,
            "started": "2026-11-15T18:00:00Z", "complete": complete, "written_unix": written, "steps": steps,
        })
        .to_string()
    }

    /// The window: in the record of a run that did not end, a pass that ended within `RECENT_S` of its last write runs
    /// again, and so does one with no end time; one that ended before it is taken. A run that ended has no window.
    #[test]
    fn a_pass_that_ended_just_before_a_cut_runs_again() {
        let key = Key::of(&inputs());
        let ago = [Some(RECENT_S + 600), Some(RECENT_S - 60), None];
        let (kept, said) = read(&record(false, &key, ago), "stub", &key);
        assert_eq!(kept.keys().collect::<Vec<_>>(), ["a"], "{said}");
        assert!(
            said.contains("cut after 3 steps")
                && said.ends_with(
                    "2 passes more that ended within 180 s of its last write run again (a cut can zero what was \
                     written just before it): b, c"
                ),
            "{said}"
        );
        assert_eq!(kept["a"].secs, 1.5);
        let (kept, said) = read(&record(true, &key, ago), "stub", &key);
        assert_eq!(kept.len(), 3, "{said}");
        assert!(said.contains("it ran to its end"), "{said}");
    }

    /// The rows' last counts are read back as written; a file cut, empty or of another schema holds none, and an entry
    /// without its count or its conditions is no count.
    #[test]
    fn the_rows_last_counts_are_read_back() {
        use std::collections::BTreeMap;

        use super::{COUNTS_SCHEMA, Count, counts_doc, read_counts};

        let counts: BTreeMap<String, Count> = [
            ("tests", 5999, "builds all; firmware profile off"),
            ("features-tiku-boot", 33, "builds all; firmware profile on"),
        ]
        .into_iter()
        .map(|(k, n, under)| {
            (
                k.to_owned(),
                Count {
                    tests: n,
                    under: under.to_owned(),
                    head: "1".repeat(40),
                },
            )
        })
        .collect();
        let text = serde_json::to_string_pretty(&counts_doc(&counts)).unwrap();
        assert_eq!(read_counts(&text), counts);
        for bad in [
            &text[..text.len() / 2],
            "",
            &text.replace(COUNTS_SCHEMA, "ngfxe.validate.counts/0"),
        ] {
            assert!(read_counts(bad).is_empty(), "{bad}");
        }
        let partial = format!(
            "{{\"schema\": \"{COUNTS_SCHEMA}\", \"rows\": {{\"a\": {{\"tests\": 3}}, \"b\": {{\"under\": \"x\"}}}}}}"
        );
        assert!(read_counts(&partial).is_empty(), "{partial}");
    }

    /// The variables the gate's own sources name are each in this module's list (its docs), the slot's two apart.
    #[test]
    fn the_docs_list_every_variable_the_gate_names() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("gate");
        let mut files = vec![src.join("validate.rs")];
        for e in std::fs::read_dir(src.join("validate")).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("record.rs") {
                files.push(p);
            }
        }
        assert!(files.len() > 5, "{files:?}");
        let docs: String = std::fs::read_to_string(src.join("validate").join("record.rs"))
            .unwrap()
            .lines()
            .filter_map(|l| l.strip_prefix("//!"))
            .collect::<Vec<_>>()
            .join("\n");
        let named = regex::Regex::new(r"NGFXE_[A-Z0-9_]+|env::([A-Z][A-Z0-9_]+)").unwrap();
        let mut missing = BTreeSet::new();
        for f in &files {
            let text = std::fs::read_to_string(f).unwrap();
            for c in named.captures_iter(&text) {
                let var = c
                    .get(1)
                    .map_or_else(|| c[0].to_owned(), |m| format!("NGFXE_{}", m.as_str()));
                if !docs.contains(&format!("`{var}`"))
                    && var != crate::util::env::SLOT
                    && var != crate::util::env::SLOT_HELD
                {
                    missing.insert(var);
                }
            }
        }
        assert!(
            missing.is_empty(),
            "named by the gate, not in record.rs's list: {missing:?}"
        );
    }
}
