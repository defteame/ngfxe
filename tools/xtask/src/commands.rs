// SPDX-License-Identifier: MPL-2.0

//! **The command table**: every command of `cargo xtask` is a row of [`COMMANDS`], in the usage's order: how it runs
//! ([`Run`]) and its usage entries ([`Entry`]: group, synopsis, description lines). From the table alone come:
//! - the usage ([`usage`]) and each command's help ([`usage_of`]: its entries, `cargo xtask <command> --help`);
//! - the dispatch ([`run`]): the row whose synopses name the command;
//! - the options a command takes ([`options`]): those its synopses spell (`--check`, `-o`), and `--self-test` where an
//!   entry's description ends with "(--self-test)". Any other option is refused before the command runs
//!   ([`refuse_unknown`]): a mistyped `--check` writes nothing. What follows `--` (`slot -- …`, `desktop --run -- …`),
//!   or a word whose synopsis passes `ARGS...` on (`xlat-web run ARGS...`), is another program's; a [`Run::Program`]'s
//!   whole command line is.
//!
//! A check's self-test and its check are one [`Check`] (its module's `CHECK`), which validate's rows name too
//! (`gate::validate::steps`). The README says how to add a command.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use anyhow::Result;

use crate::util::report::Check;
use crate::util::report::Print as _;
use crate::{
    assets, bench, catalog, checks, corpus, dsp, gate, r#gen, linux, metrics, midlets, new_product, parity, phonetools,
    reports, ship, util,
};

use Gap::{Column, Spaces, Under};
use Group::{
    Checks, Corpus, Dsp, Gate, Generators, Linux, Metrics, Midlets, NewProduct, Originals, Parity, Phonetools, Reports,
    Setup, Ship, Speed,
};

/// How a command runs.
pub(crate) enum Run {
    /// Another program's command line, passed on whole: its options are that program's to refuse, its exit code the
    /// command's (`parity ab`, `bench`, `metrics`, `dsp`).
    Program(fn(&Path, &[String]) -> ExitCode),
    /// xtask's own, with exit codes of its own (a skip's 77, a usage's 2).
    Exit(fn(&Path, &[String]) -> ExitCode),
    /// xtask's own: `Ok(true)` clean (exit 0), `Ok(false)` findings (1), an error a usage or internal one (2).
    Report(fn(&Path, &[String]) -> Result<bool>),
    /// A check: `--self-test` its self-test, no argument its check of the tree.
    Check(&'static Check),
}

/// The usage's groups, in its order: each its heading and the column its descriptions start at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Gate,
    Checks,
    Reports,
    Generators,
    Parity,
    Speed,
    Metrics,
    Dsp,
    NewProduct,
    Corpus,
    Originals,
    Ship,
    Linux,
    Phonetools,
    Midlets,
    Setup,
}

impl Group {
    const ALL: [Group; 16] = [
        Gate, Checks, Reports, Generators, Parity, Speed, Metrics, Dsp, NewProduct, Corpus, Originals, Ship, Linux,
        Phonetools, Midlets, Setup,
    ];

    /// Its heading's lines, as the usage prints them.
    fn heading(self) -> &'static [&'static str] {
        match self {
            Gate => &["The gate"],
            Checks => &["Checks (each also runs inside `validate --tier fast`)"],
            Reports => &["Reports (by hand: leads to read, no step of the gate)"],
            Generators => &[
                "Generators (each `--check` runs inside `validate --tier fast`; signatures, census, ts, flag-map and sounds run",
                "their crates' pairs of tests: tools/xtask/src/gen/pairs.rs)",
            ],
            Parity => &["Parity: Rust against Rust"],
            Speed => &["Speed (`cargo xtask bench run|ab ...` for the bench's other commands)"],
            Metrics => &["Metrics (the program of tools/measure/ngfxe-metrics, started with these arguments)"],
            Dsp => &["The Lead3 DSP (also inside `validate --tier long`; the program of tools/c55x/ngfxe-c55x-radare)"],
            NewProduct => &["Adding a phone (docs/guide/adding-a-phone.md)"],
            Corpus => &["The corpus's manifests (by hand, no step of the gate)"],
            Originals => &["The high-resolution sources (by hand; no step of the gate needs them)"],
            Ship => &[
                "What ships (the web build, the desktop programs, the gateway, deploys and releases, the images, the registry)",
            ],
            Linux => &["Linux and fuzzing (the Linux leg in `default`, the fuzz smoke in `long`)"],
            Phonetools => &["The real phone tools (also inside `validate --tier long`)"],
            Midlets => &["Test MIDlets (by hand; needs a JDK 8 and ProGuard)"],
            Setup => &["Setup"],
        }
    }

    /// The column its entries' descriptions start at.
    fn column(self) -> usize {
        match self {
            Gate => 47,
            Parity => 45,
            _ => 31,
        }
    }
}

/// Where an entry's description starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gap {
    /// Beside the synopsis's last line, at the group's column.
    Column,
    /// Beside the synopsis's last line, after this many spaces.
    Spaces(usize),
    /// On the line under the synopsis, at the group's column.
    Under,
}

/// One entry of the usage: a form of a command.
pub(crate) struct Entry {
    pub(crate) group: Group,
    /// The command's name, then its words and options; a further line starts under the word after the name.
    pub(crate) synopsis: &'static str,
    pub(crate) gap: Gap,
    /// The description's lines, each at the group's column (the first where [`Gap`] says).
    pub(crate) lines: &'static [&'static str],
}

impl Entry {
    const fn new(group: Group, synopsis: &'static str, gap: Gap, lines: &'static [&'static str]) -> Entry {
        Entry {
            group,
            synopsis,
            gap,
            lines,
        }
    }

    /// The entry as the usage prints it.
    fn lines(&self) -> Vec<String> {
        let col = self.group.column();
        let mut syn = self.synopsis.split('\n');
        let first = syn.next().unwrap_or_default();
        let under = 2 + first.split(' ').next().map_or(0, str::len) + 1;
        let mut out = vec![format!("  {first}")];
        out.extend(syn.map(|s| format!("{:under$}{s}", "")));
        let mut desc = self.lines.iter();
        if let Some(last) = out.last_mut() {
            match self.gap {
                Column => *last = format!("{last:col$}{}", desc.next().unwrap_or(&"")),
                Spaces(n) => *last = format!("{last}{:n$}{}", "", desc.next().unwrap_or(&"")),
                Under => {}
            }
        }
        out.extend(desc.map(|l| format!("{:col$}{l}", "")));
        out
    }

    /// The options its synopsis spells (`--check`, `-o`, and `--` where it passes what follows on), and `--self-test`
    /// where its description ends with "(--self-test)".
    fn options(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self
            .synopsis
            .split(|c: char| c.is_whitespace() || "[]()|,".contains(c))
            .filter(|t| *t == "--" || t.strip_prefix('-').is_some_and(starts_an_option))
            .collect();
        if self.lines.last().is_some_and(|l| l.ends_with("(--self-test)")) {
            out.push("--self-test");
        }
        out
    }

    /// The words whose arguments its synopsis passes on (`run ARGS...`).
    fn passing(&self) -> Vec<&'static str> {
        let words: Vec<&'static str> = self.synopsis.split_whitespace().collect();
        words
            .windows(2)
            .filter(|w| w[1].starts_with("ARGS..."))
            .map(|w| w[0])
            .collect()
    }
}

/// `-x` or `--name` past its first dash: an option's name, not a number.
fn starts_an_option(t: &str) -> bool {
    let t = t.strip_prefix('-').unwrap_or(t);
    t.starts_with(|c: char| c.is_ascii_lowercase())
}

/// One command: how it runs, and its entries in the usage (each names the command first).
pub(crate) struct Command {
    pub(crate) run: Run,
    pub(crate) usage: &'static [Entry],
}

impl Command {
    const fn new(run: Run, usage: &'static [Entry]) -> Command {
        Command { run, usage }
    }

    /// Its name: its entries' first word.
    pub(crate) fn name(&self) -> &'static str {
        self.usage
            .first()
            .and_then(|e| e.synopsis.split(' ').next())
            .unwrap_or_default()
    }
}

/// `cargo xtask gen <what> [--check]`: xtask's own generators and the crates' pairs of tests (`r#gen::pairs`); `gen
/// census --library L` one library's shard.
fn generate(root: &Path, rest: &[String]) -> Result<bool> {
    let check = util::args::has(rest, "--check");
    match rest.first().map(String::as_str) {
        Some("products") => Ok(r#gen::products::run(root, check)?.print()),
        Some("signatures") => Ok(r#gen::pairs::run(root, &r#gen::pairs::SIGNATURES, check, &[])?.print()),
        Some("ts") => Ok(r#gen::pairs::run(root, &r#gen::pairs::TS, check, &[])?.print()),
        Some("flag-map") => Ok(r#gen::pairs::run(root, &r#gen::pairs::FLAG_MAP, check, &[])?.print()),
        Some("crates") => r#gen::crates::command(root, rest, &ship::web::for_the_layout()),
        Some("emulation") => Ok(r#gen::emulation::run(root, check)?.print()),
        Some("sounds") => Ok(r#gen::pairs::run(root, &r#gen::pairs::SOUNDS, check, &[])?.print()),
        Some("env") => Ok(r#gen::env::generate(root, check)?.print()),
        Some("thanks") => Ok(r#gen::thanks::generate(root, check)?.print()),
        Some("census") => {
            // one library's shard, or every shard the kb holds: the pair is told which
            let report = match util::args::has(rest, "--library")
                .then(|| util::args::value(rest, "--library").unwrap_or_default())
            {
                None => r#gen::pairs::run(root, &r#gen::pairs::CENSUS, check, &[])?,
                Some(named) => {
                    // a library is named by a generation's slug: the catalog's folders, which are the tools'
                    // generations
                    anyhow::ensure!(
                        r#gen::emulation::GENERATIONS.contains(&named),
                        "gen census --library takes dct4, bb5 or dct3 (got `{named}`)"
                    );
                    r#gen::pairs::run(
                        root,
                        &r#gen::pairs::CENSUS,
                        check,
                        &[(r#gen::pairs::CENSUS_LIBRARY, named)],
                    )?
                }
            };
            Ok(report.print())
        }
        _ => anyhow::bail!(
            "usage: cargo xtask gen products|signatures|ts|flag-map|crates|emulation|census|sounds|env|thanks [--check]"
        ),
    }
}

/// `cargo xtask hooks`.
fn hooks(root: &Path, _: &[String]) -> Result<bool> {
    util::process::run_capture(root, "git", &["config", "core.hooksPath", ".githooks"])?;
    println!("hooks: core.hooksPath = .githooks");
    Ok(true)
}

/// Every command, in the usage's order.
pub(crate) static COMMANDS: &[Command] = &[
    Command::new(
        Run::Report(gate::validate::command),
        &[Entry::new(
            Gate,
            "validate [--tier fast|default|long|archive|parity] [--list] [--family F] [--builds covering|all|ID,...]\n[--from KEY | --only KEY,...] [--resume]",
            Under,
            &[
                "run a tier of the gate (default fast; parity: `parity ab --base",
                "<commit> --long`); NGFXE_REQUIRE_CORPUS: a missing input fails",
                "instead of skipping; --list: the tier's steps and keys, none run;",
                "--family F: F's steps and those of no family; --builds: the per-build",
                "rows' builds (by default the covering set from 15 verified builds);",
                "--from KEY: that step and every later one; --only KEY,...: those",
                "steps alone; --resume: skip each step the record",
                "(target/validate/steps.json) holds as passed under this run's key;",
                "the apps' end-to-end suites run only where gui-path says",
                "(NGFXE_GUI_PATH=always: always)",
            ],
        )],
    ),
    Command::new(
        Run::Exit(gate::slot::command),
        &[Entry::new(
            Gate,
            "slot [-- <command> [args...]]",
            Column,
            &[
                "the machine's heavy-gate slot: with a command, runs",
                "it in the slot, queued behind its holder (`validate --tier",
                "default|long` and `parity ab` take it themselves; the fast tier never",
                "waits); without, says who holds it and how many wait (NGFXE_SLOT: its",
                "folder, else slot/ in the user's cache folder)",
            ],
        )],
    ),
    Command::new(
        Run::Report(|root, _| gate::validate::pre_commit(root)),
        &[Entry::new(
            Gate,
            "pre-commit",
            Column,
            &["the hook's checks over the staged files"],
        )],
    ),
    Command::new(
        Run::Report(gate::fmt::command),
        &[Entry::new(
            Gate,
            "fmt [--check]",
            Column,
            &[
                "cargo fmt over the workspace in batches of packages",
                "(Windows' command-line limit)",
            ],
        )],
    ),
    Command::new(
        Run::Report(checks::commits::command),
        &[
            Entry::new(
                Checks,
                "check-commits [--base REV] [--head REV]",
                Under,
                &[
                    "the messages of the branch's commits (HEAD's without main's; without REV's; of another",
                    "head) held to CONTRIBUTING.md's rules: \"area: what changed\", \"Issue: #114\" as a line of",
                    "the last block, no word that closes an issue before its release; each refusal with the",
                    "way out (the gate's step only warns)",
                ],
            ),
            Entry::new(
                Checks,
                "check-commits --message FILE",
                Column,
                &["the message in FILE, before it is a commit's: a squash's"],
            ),
            Entry::new(
                Checks,
                "check-commits --push URL",
                Column,
                &[
                    "the pre-push hook's: the commits a push adds to ngfxe's own main (git's lines on",
                    "stdin, the remote's address URL); a push to a fork, or to another branch, is not held",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(checks::layers::command),
        &[Entry::new(
            Checks,
            "check-layers [--list-grants]",
            Column,
            &[
                "repo-policy.toml's crate dependency rules, transitively: the layer rule, the descriptor",
                "rule, the products rule, the tools-track rule (an allow-list), apps as leaves; every",
                "listed peer edge, exception and grant backed by a dependency, every exception needed",
                "(--list-grants: each grant with its dependencies); each crate's group and layer from",
                "its kind prefix, or listed; [layers.forbidden], transitively; [layers.users] (direct",
                "users, every dependency kind); no file compiled in from outside its package (#[path],",
                "include_str! and kin) but those [layers.includes] lists (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::unused_deps::CHECK),
        &[Entry::new(
            Checks,
            "check-unused-deps",
            Column,
            &[
                "every dependency a manifest declares is named in its package's sources (a doc link",
                "counts; a dependency on itself, or one a feature forwards to, is kept); no",
                "dev-dependency repeats a normal one without adding a feature (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::compositions::CHECK),
        &[Entry::new(
            Checks,
            "check-compositions",
            Column,
            &[
                "one composition per family: the two-composition idiom (Option<LlePart<..>>,",
                "lle::part/build, MemoryMap::Hle, a register table per DSP mode) only in the UPP's",
                "crates and the listed sites, counted (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::copies::CHECK),
        &[Entry::new(
            Checks,
            "check-copies",
            Column,
            &[
                "the copy register: each row of repo-policy.toml [copies] names files that exist",
                "and the test that holds them equal, and a comment calling something a copy",
                "(mirrored, kept in step, restated) sits in a file a row names (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Report(checks::homes::command),
        &[Entry::new(
            Checks,
            "check-homes [--list]",
            Column,
            &[
                "one home a helper: each hand pattern of repo-policy.toml [homes] counted outside",
                "its homes against tools/xtask/homes-baseline.toml, whose counts only fall",
                "(--list: the tree's counts) (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::fuzz_or_lint::CHECK),
        &[Entry::new(
            Checks,
            "check-fuzz-or-lint",
            Column,
            &[
                "every crate repo-policy.toml [fuzz_or_lint] lists as reading outside input carries the",
                "parser lint set at its root or is a dependency of ngfxe-fuzz (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::twins::CHECK),
        &[Entry::new(
            Checks,
            "check-twins",
            Column,
            &[
                "each TypeScript twin of a Rust rule in repo-policy.toml [twins] names its cases in its",
                "head and a test replays them; a head calling its file a twin needs a row (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::errors::CHECK),
        &[Entry::new(
            Checks,
            "check-errors",
            Column,
            &[
                "each error variant says its own words: no #[from], #[source] or",
                "#[error(transparent)] in the workspace's Rust; and no #[non_exhaustive],",
                "so a match names every variant (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&gate::scopes::CHECK),
        &[Entry::new(
            Checks,
            "check-scopes",
            Column,
            &[
                "every scoped check's glob, pattern, file, crate and layer matches something, so a",
                "rename cannot empty a check unnoticed (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::model_names::CHECK),
        &[Entry::new(
            Checks,
            "check-no-model-names",
            Column,
            &["The model-names rule: no product name in model-agnostic code (--self-test)"],
        )],
    ),
    Command::new(
        Run::Report(checks::chip_names::command),
        &[Entry::new(
            Checks,
            "check-no-chip-names [--list]",
            Column,
            &[
                "The chip-names rule: no SoC, companion, megacell or block (named from the descriptors",
                "and the IP crates' modules) in the framework, the runtime, the apps or the web sources,",
                "but the hits repo-policy.toml lists, a list that only shrinks (--list: its rows)",
                "(--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::reexports::CHECK),
        &[Entry::new(
            Checks,
            "check-reexports",
            Column,
            &[
                "The generic-machine rule: the assembly's public API re-exports no node or model item",
                "(`pub use`, `pub type`) but in the modules repo-policy.toml lists, a list that only",
                "shrinks (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::globals::CHECK),
        &[Entry::new(
            Checks,
            "check-no-globals",
            Column,
            &["no static mutable or interior-mutable state in libraries (--self-test)"],
        )],
    ),
    Command::new(
        Run::Check(&checks::unsafe_code::CHECK),
        &[Entry::new(
            Checks,
            "check-unsafe",
            Column,
            &["`allow(unsafe_code)` only in modules listed in repo-policy.toml (--self-test)"],
        )],
    ),
    Command::new(
        Run::Check(&checks::view_orders::CHECK),
        &[Entry::new(
            Checks,
            "check-view-orders",
            Column,
            &[
                "every node crate names its views' byte order: no `View::new`, `View::with_space` or",
                "`View::with_geometry` whose order a default or an inference picks (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::flags::CHECK),
        &[Entry::new(
            Checks,
            "check-flags",
            Column,
            &[
                "the app's feature flags held to their registry: its rules, the environments' files,",
                "the register, the names the code reads from its address (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::listings::CHECK),
        &[Entry::new(
            Checks,
            "check-listings",
            Column,
            &[
                "the pre-built images' listings (deploy/images/listings.toml): its reader's rules (prod",
                "lists only what dev lists; notes on one line), every build one the factory makes",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::headless::CHECK),
        &[Entry::new(
            Checks,
            "check-headless",
            Column,
            &[
                "The headless rule: nothing below the app libraries, nor either command line, reaches a",
                "GUI crate (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::send::CHECK),
        &[Entry::new(
            Checks,
            "check-send",
            Column,
            &[
                "The Send rule: no Rc, RefCell or non-Send owned trait object in machine crates",
                "(--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Check(&checks::debt::CHECK),
        &[Entry::new(
            Checks,
            "check-debt",
            Column,
            &["every model below its target rung has its fidelity-debt row (--self-test)"],
        )],
    ),
    Command::new(
        Run::Check(&checks::facts::CHECK),
        &[Entry::new(
            Checks,
            "check-facts",
            Column,
            &["no bare hardware value in a descriptor type (--self-test)"],
        )],
    ),
    Command::new(
        Run::Report(|root, _| gate::validate::check_features(root)),
        &[Entry::new(
            Checks,
            "check-features",
            Column,
            &[
                "every feature-bundle row of validate's table (its `features-*` keys) but the long tier's,",
                "run alone, each on its own line with its time",
            ],
        )],
    ),
    Command::new(
        Run::Report(checks::spdx::command),
        &[Entry::new(
            Checks,
            "check-spdx [--staged]",
            Column,
            &[
                "every text file carries the MPL-2.0 SPDX line, but those repo-policy.toml [spdx]",
                "exempts (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Report(checks::size::command),
        &[Entry::new(
            Checks,
            "check-size [--staged]",
            Column,
            &["per-file zone caps and the object stores' budgets (this repository's, each submodule's)"],
        )],
    ),
    Command::new(
        Run::Report(checks::guard::command),
        &[Entry::new(
            Checks,
            "guard [--staged|--push|--history]",
            Spaces(2),
            &["no firmware, keys, identity or passwords in git (--self-test)"],
        )],
    ),
    Command::new(
        Run::Report(checks::docs::command),
        &[Entry::new(
            Checks,
            "check-docs [--list] [--report]",
            Under,
            &[
                "what a living document points at exists: a relative link's file and #fragment, and",
                "(outside the documents of record) a code span naming a repository path or a crate;",
                "Rust doc comments held to the same path rule; the dangling ones repo-policy.toml",
                "[docs] lists, a list that only shrinks (--list: its rows; --report: each one)",
                "(--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Report(checks::host_paths::command),
        &[Entry::new(
            Checks,
            "check-paths [PATH...]",
            Under,
            &[
                "no build machine's home path or user name in what ships: every file under PATH",
                "(default: the web build and the desktop packages), in UTF-8 and UTF-16; `web build` and",
                "`desktop --release|--bundle` run it too",
            ],
        )],
    ),
    Command::new(
        Run::Report(checks::citations::command),
        &[Entry::new(
            Checks,
            "check-citations [--staged]",
            Under,
            &[
                "comments, strings and pages cite only the public documents: no internal document's",
                "id, key or path; any citation fails (--staged: the staged files alone) (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Report(checks::residue::command),
        &[Entry::new(
            Checks,
            "check-residue [--list] [--report]",
            Under,
            &[
                "the first emulator named nowhere in the code and the living documents (its keys, file",
                "names, vocabulary); the retired names ([retired_names]: its gate scripts, ngfxe's",
                "retired crates, folders and phrases) only where repo-policy.toml lists them, a list",
                "that only shrinks (--list: its rows; --report: each mention) (--self-test)",
            ],
        )],
    ),
    Command::new(
        // `skins take` writes into the assets (and their attribution): the assets' command; the rest are checks
        Run::Report(|root, rest| match rest.first().map(String::as_str) {
            Some("take") => assets::take::command(root, &rest[1..]),
            _ => checks::skins::command(root, rest),
        }),
        &[
            Entry::new(
                Checks,
                "skins check [--originals DIR]",
                Spaces(3),
                &[
                    "every built-in skin package valid, fitting the boards it names, its pictures allowed",
                    "by its manifest ([derived]); each product's default a built-in picture look; each",
                    "view's picture a lossless WebP whose original is in the originals folder (DIR: each view",
                    "made again from it, pixel for pixel; else `not made again`); each key outline and",
                    "cap scored on its picture's edges, one below the threshold refused unless placed,",
                    "pinned or listed `low` in skins/fit-list.yaml; each side key on the catalog's side",
                ],
            ),
            Entry::new(
                Checks,
                "skins fit [--originals DIR] [--only PKG[/SKIN]] [--keys A,B] [--own] [--score] [--write] [--report FILE]",
                Under,
                &[
                    "every built-in view's key outlines and caps scored against the picture's edges and",
                    "fitted to them (DIR: the originals read; --keys: only those fitted; --own: keys by",
                    "their own numbers, never redrawn as splines; --score: scored, not fitted; --write:",
                    "into the manifests; FILE: JSON, each outline before and after)",
                ],
            ),
            Entry::new(
                Checks,
                "skins take PACKAGE... [--as ID] [--dry-run]",
                Under,
                &[
                    "each package (a .ngfxe-skin or a folder) exported from the skin editor, written back",
                    "over the built-in it came from (found by its pictures, or ID): its looks and",
                    "description taken; its id, title, fits and picture records kept; its pictures held to",
                    "the built-in's byte for byte; its version one up; held to skins check first, the fit",
                    "list's low outlines made its own; then ATTRIBUTION.yaml and the skin cases written",
                    "again (--dry-run: what it would write, nothing written)",
                ],
            ),
            Entry::new(
                Checks,
                "skins schema",
                Column,
                &[
                    "the skin format's JSON Schema (schemas/ngfxe.skin-5.schema.json) held to the reader:",
                    "its own form, every built-in manifest and /5 fixture read, each refused fixture",
                    "refused in the words it names; docs/formats/skin.md held to the schema",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(checks::sounds::command),
        &[
            Entry::new(
                Checks,
                "sounds check",
                Spaces(16),
                &[
                    "the built-in sounds: the manifest canonical, each licence one",
                    "the rules allow and worldwide, a CC BY piece's credit, page, alternate and changes",
                    "present, every file of modules/ngfxe-assets/sounds/ recorded with its bytes and",
                    "SHA-256 (each earlier set it extends kept in history/ and only added to),",
                    "CREDITS.md and the set's Rust current",
                ],
            ),
            Entry::new(
                Checks,
                "sounds credits",
                Column,
                &[
                    "modules/ngfxe-assets/sounds/sounds.yaml in its canonical form, and CREDITS.md written",
                    "from it",
                ],
            ),
            Entry::new(
                Checks,
                "sounds build --sources DIR [--only ID,...] [--check] [--extends EARLIER]",
                Under,
                &[
                    "every stored sound made again from its source (outside the repository, found by",
                    "SHA-256 in DIR) by tools/lab/ngfxe-sounds-tool (ffmpeg for the MP3s, the resampling",
                    "and the speech frames): the files and the manifest's results written, then CREDITS.md",
                    "and the set's Rust (--check: compared, nothing written; --extends: a set that only",
                    "adds to the one whose manifest EARLIER is, which history/ keeps)",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(checks::clippy_conf::command),
        &[Entry::new(
            Checks,
            "clippy-conf [--check]",
            Column,
            &[
                "write (or check) the generated clippy.toml copies of host-touching packages; a lift",
                "names a group of the root policy (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Report(reports::unused_pub::command),
        &[Entry::new(
            Reports,
            "unused-pub [--crate NAME]...",
            Column,
            &[
                "public items named nowhere else, by a lexical scan of the Rust sources (a re-export",
                "names nothing): A only at its definition, B elsewhere only in tests, C only inside",
                "its crate (a pub(crate) candidate); leads with known false positives (module docs):",
                "it prints and passes (--self-test)",
            ],
        )],
    ),
    Command::new(
        Run::Report(|_, rest| reports::code_diff::command(rest)),
        &[Entry::new(
            Reports,
            "code-diff A.exe B.exe [--types A.txt B.txt] [--report FILE]",
            Under,
            &[
                "two Windows x86-64 builds compared section by section, and function by function where",
                "the functions lie at the same addresses (bytes, not decoded), to show a change leaves",
                "code alone; --types (any host): two -Zprint-type-sizes dumps, sizes and field offsets,",
                "a type on one side only failing; --report: every difference; exit 1 when they differ",
            ],
        )],
    ),
    Command::new(
        Run::Report(generate),
        &[
            Entry::new(
                Generators,
                "gen products [--check]",
                Column,
                &[
                    "each products crate's product list and machine-digest pins, from its",
                    "src/products/<slug>/ folders (a module per type designator's slug)",
                ],
            ),
            Entry::new(
                Generators,
                "gen signatures [--check]",
                Column,
                &[
                    "the built-in landmark sets as Rust (ngfxe-fw-mcu src/sig/sets/*.rs) from their",
                    "recipes and the corpus's donors (ngfxe-fw-mcu's tests/signature_sets.rs)",
                ],
            ),
            Entry::new(
                Generators,
                "gen crates [--check] [--fresh] | --self-test",
                Under,
                &[
                    "docs/architecture/repo-layout.md's generated blocks: the layers (peer edges, listed",
                    "exceptions, grants, files compiled in across packages), the kind prefixes' groups and",
                    "layers, the family index, the top-level tree, a block per folder repo-layout.toml",
                    "describes, every crate by group (layer, size, purpose, main modules, dependencies);",
                    "sizes held within a quarter (--fresh rewrites them); a crate's purpose is its",
                    "description, equal to its src/lib.rs or src/main.rs header's first sentence",
                    "(--self-test)",
                ],
            ),
            Entry::new(
                Generators,
                "gen census [--library L] [--check]",
                Under,
                &[
                    "the library census's tables, a shard per library (ngfxe-fw-kb src/census/<library>.rs",
                    "and <library>/*.rs: per product type its builds, image digests, DSP programs' CodeIds,",
                    "silicon evidence), from the records `ngfxe-fw census --library L` leaves in",
                    "<NGFXE_CORPUS>/derived/census, census-bb5 or census-dct3 (NGFXE_CENSUS: one",
                    "library's); every shard, or library L's (dct4, bb5, dct3); a record the kb's row types",
                    "do not hold is refused by name; digests and numbers only (ngfxe-fw-census'",
                    "tests/kb_tables.rs)",
                ],
            ),
            Entry::new(
                Generators,
                "gen ts [--check]",
                Column,
                &[
                    "the TypeScript and tables generated from Rust types and schemas (@ngfxe/core's, the",
                    "studio client's, @ngfxe/host-web's), each written by the pair of tests of the crate",
                    "that makes it (tools/xtask/src/gen/pairs.rs, TS)",
                ],
            ),
            Entry::new(
                Generators,
                "gen flag-map [--check]",
                Column,
                &[
                    "`ngfxe run`'s flag reference (docs/reference/cli-flag-map.md) from its clap derive",
                    "(ngfxe-args' tests/flags.rs)",
                ],
            ),
            Entry::new(
                Generators,
                "gen env [--check]",
                Column,
                &[
                    "the environment's table in docs/reference/environment.md from xtask's own (each",
                    "NGFXE_* variable xtask reads or sets: who reads it, the default, what it does; `cargo",
                    "xtask help` prints it)",
                ],
            ),
            Entry::new(
                Generators,
                "gen thanks [--check]",
                Column,
                &[
                    "the README's acknowledgements as the app's data (ngfxe-core's src/generated/thanks.json),",
                    "which Credits and notices lists under Thanks: each table's heading and its sources' words",
                    "with their links",
                ],
            ),
            Entry::new(
                Generators,
                "gen sounds [--check]",
                Column,
                &[
                    "the built-in sounds' set as Rust (ngfxe-sounds src/set.rs) from",
                    "modules/ngfxe-assets/sounds/sounds.yaml: each file's bytes and SHA-256, the decodings",
                    "the machine takes, the far end's frames (ngfxe-sounds' tests/sound_set.rs)",
                ],
            ),
            Entry::new(
                Generators,
                "gen emulation [--check]",
                Under,
                &[
                    "the emulator's data (src/emulator/data/) held to its form and joined with the product",
                    "catalog's facts: every crate it names in the workspace or designed, every code entry",
                    "in the code, every source cited; the product files' list (ngfxe-catalogue",
                    "tests/product_catalog/product_file.rs) and docs/architecture/hardware-coverage.md",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(catalog::command),
        &[
            Entry::new(
                Generators,
                "catalog gen|check",
                Column,
                &[
                    "the product catalog (src/product-catalog/data/): its YAML in canonical form,",
                    "index.yaml and the pages' generated blocks, held to its schema; the tables",
                    "written from it: the knowledge base's product table, the model-name",
                    "vocabulary, the catalogue's product lists and the dct4/ builds (check: writes",
                    "nothing; a finding or a stale file fails)",
                ],
            ),
            Entry::new(
                Generators,
                "catalog withdraw PICTURE... [--with-variants]",
                Under,
                &[
                    "take pictures down: each display copy in the assets (its path in their",
                    "product-catalog/) and its record, the next picture the lead where the lead goes",
                    "(--with-variants: the variants' same_as entries too), the generated files and",
                    "the assets' ATTRIBUTION.yaml written again",
                ],
            ),
            Entry::new(
                Originals,
                "catalog originals --at DIR",
                Spaces(4),
                &["the catalog pictures' originals, kept outside the repository, held to their records"],
            ),
        ],
    ),
    Command::new(
        Run::Report(assets::command),
        &[
            Entry::new(
                Generators,
                "assets attribution [--check]",
                Column,
                &[
                    "the assets' ATTRIBUTION.yaml (modules/ngfxe-assets) from the records: an entry per file",
                    "not the project's own (catalog pictures from facts.yaml, skin pictures from skin.json,",
                    "device content from app.yaml and cover.yaml, built-in sounds from sounds.yaml): whose",
                    "it is, where it was found and when, its terms, what was done to it; every such file",
                    "named, every entry's file present; the assets' YAML records written canonically",
                    "(--check: compared, nothing written)",
                ],
            ),
            Entry::new(
                Originals,
                "assets check --originals DIR",
                Spaces(4),
                &[
                    "the originals kept outside the repository (DIR",
                    "its folder): every original a record names (the catalog's and the built-in skins'),",
                    "by size and SHA-256, at its path or found by digest: present, missing, different or",
                    "not fetched (a Git LFS pointer); the files no record names listed",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Program(parity::ab::command),
        &[Entry::new(
            Parity,
            "parity ab --base REV [--head REV] [--long] [--expect P|--allow P|--moves FILE] [--no-cache] [ngfxe-ab options]",
            Under,
            &[
                "Rust against Rust, whether the machine moved: ngfxe built from REV in a",
                "temporary worktree against the working tree's (or --head's): 16 points",
                "of a 400 M-step boot (whole D4SN files), the DR4T of the first 6 M",
                "steps, --dsp-log --swi-log, every default-tier scenario run (stdout,",
                "stderr, the files it writes); --long adds the snapshot plans; a golden",
                "move names what it moves (tests/golden/moves/*.moves). The base's build",
                "and pass are cached in <cache>/ab, so the next A/B on the same base runs",
                "only B (--no-cache: no cache; NGFXE_AB_CACHE_GB: the cap, 12). Runs in",
                "the heavy-gate slot. Exit 0 the proof holds, 1 not",
            ],
        )],
    ),
    Command::new(
        Run::Report(parity::path::command),
        &[Entry::new(
            Parity,
            "parity-path [A..B | --base REV [--head REV]] [--list] [--json]",
            Under,
            &[
                "the parity path (the normal-dependency closure of ngfxe-emu-session,",
                "ngfxe-emu-factory, ngfxe-cli) and whether a range touches it (default:",
                "the merge base with main, or NGFXE_PARITY_BASE, to the working tree)",
            ],
        )],
    ),
    Command::new(
        Run::Report(parity::gui_path::command),
        &[Entry::new(
            Parity,
            "gui-path [A..B | --base REV [--head REV]] [--list]",
            Under,
            &[
                "the GUI path (what the web and desktop end-to-end suites test: the",
                "crates of the web modules and desktop programs, the web workspace, the",
                "suites' tests) and whether a range touches it, which decides whether the",
                "default tier runs those suites",
            ],
        )],
    ),
    Command::new(
        Run::Program(bench::command),
        &[
            Entry::new(
                Speed,
                "bench --aa|--base REV|--wasm|--browser [--only A,B] [--reps N] [--gate R] [--json FILE]",
                Under,
                &[
                    "the speed classes, each an interleaved A/B from one held snapshot (made once by",
                    "`ngfxe run --no-landmarks`, cached): CPU-time medians and B / A per class; one",
                    "comparison per run, no default",
                ],
            ),
            Entry::new(
                Speed,
                "bench --aa [--only A,B] [--reps N] [--floors FILE]",
                Under,
                &[
                    "the A/A calibration: the Rust machine on both sides, each class's floor its A/A 5th",
                    "percentile (<cache>/bench/aa-floors.json); every run's deterministic proxy (steps,",
                    "variants, bus accesses, deferred effects) equal, or exit 1",
                ],
            ),
            Entry::new(
                Speed,
                "bench --base REV [--only A,B] [--reps N] [--floors FILE]",
                Under,
                &[
                    "Rust against Rust: REV's ngfxe-bench (built in a temporary worktree) as A, this tree's",
                    "as B, each class's paired median gated at its A/A floor, the proxies compared",
                ],
            ),
            Entry::new(
                Speed,
                "bench --wasm [--only A,B] [--reps N] [--call N]",
                Under,
                &[
                    "the same classes, the Rust machine natively against its wasm build under Node in",
                    "1 M-step calls (profile.wasm-machine, wasm-bindgen pinned); the 30 M early warning",
                ],
            ),
            Entry::new(
                Speed,
                "bench --browser [--only A,B] [--reps N]",
                Under,
                &[
                    "the busy classes, the Rust machine natively against the web build's machine worker in",
                    "headless Chrome (the session sliced, unpaced); the 26 M floor",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Program(metrics::command),
        &[
            Entry::new(
                Metrics,
                "metrics [--metric NAME]... [--value NAME=V]... [--check-only] [--list] [--json] [--quiet]",
                Under,
                &[
                    "every metric of its src/defs.rs measured and judged by its rule; exit 0 PASS, 1 FAIL,",
                    "2 NO VERDICT (nothing measured is never a pass), 3 a rule that cannot fail or pass",
                ],
            ),
            Entry::new(
                Metrics,
                "metrics --self-test",
                Column,
                &["the rules proved, their mutants refused, the negative fixtures refused"],
            ),
            Entry::new(
                Metrics,
                "metrics --gate",
                Column,
                &["the default tier's step: the in-process metrics over the corpus, the falsifiers re-measured"],
            ),
        ],
    ),
    Command::new(
        Run::Program(dsp::command),
        &[
            Entry::new(
                Dsp,
                "dsp r2-compare [--build B]... [--examples N] [--keep DIR] [--synthetic N]",
                Under,
                &[
                    "the radare2 comparison: the Lead3 decoder against a stock radare2 (NGFXE_ORACLE_R2,",
                    "else PATH), out of process, over each build's reached code and linear sweep, every",
                    "instruction start in a category; without radare2, a loud skip saying how to install",
                    "it; --keep DIR (outside the checkout): the region bytes, radare2's scripts and each",
                    "start's reading (TSV); --synthetic N: N seeded samples of every row instead (bytes the",
                    "crate's encoder makes)",
                ],
            ),
            Entry::new(
                Dsp,
                "dsp r2-compare --gate",
                Column,
                &[
                    "the long tier's step alone: both comparisons, failing on any start outside",
                    "agreement and the documented categories",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(|root, rest| new_product::command(root, rest, &ship::web::for_the_layout())),
        &[
            Entry::new(
                NewProduct,
                "new-product DESIGNATOR [--family F] [--parent P] [--synthetic] [--dry-run] [--no-gen]",
                Under,
                &[
                    "the product's folder in its family's products crate (src/products/<slug>/: mod.rs,",
                    "content.rs, machine-digests.tsv), a skeleton from its catalog folder: the type",
                    "designator, names, aliases, label and radio systems, the pairing its images spell (DSP",
                    "rule All(Lle), the landmark set by key), no board (their ids the revision keys of its",
                    "HWIDs, named in its docs), no build; what the folder names that this build does not",
                    "model, in words; then gen products, gen crates and gen ts. --parent P: a twin sharing",
                    "P's builds. --synthetic: no catalog folder (a scratch tree, the scale probe, a test;",
                    "never registered on main)",
                ],
            ),
            Entry::new(
                NewProduct,
                "new-product DESIGNATOR --pin [--repin]",
                Under,
                &[
                    "the product's boards' machine digests recorded in its folder's machine-digests.tsv: a",
                    "board with no row gets one; a row that differs is refused unless --repin moves it",
                ],
            ),
            Entry::new(
                NewProduct,
                "new-product DESIGNATOR --build V... [--dry-run] [--no-gen]",
                Under,
                &[
                    "a build added to a product that has its boards: Unverified, its identity and DSP",
                    "program the catalog's row of it, its id by the grammar after the product's builds",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Exit(corpus::command),
        &[
            Entry::new(
                Corpus,
                "corpus manifest ROOT -o|--out SUMS [--exclude GLOB]... [--replace]",
                Under,
                &[
                    "every file under ROOT hashed into SUMS in the corpus's SHA256SUMS form (coreutils",
                    "binary mode, `<hex> *./posix/path`, sorted; `sha256sum -c` checks it): symbolic links",
                    "skipped and counted, SUMS never in itself, paths or base names matching GLOB (the test",
                    "kit's globs) left out; never written inside a git work tree, nor over a file unless",
                    "--replace",
                ],
            ),
            Entry::new(
                Corpus,
                "corpus verify [ROOT] [--sums SUMS] [--fast-fail] [--exclude GLOB]...",
                Under,
                &[
                    "ROOT (default: the corpus, NGFXE_CORPUS else ngfxe-corpus beside the repository) against",
                    "SUMS (default: ROOT/SHA256SUMS), every entry hashed: each failed, missing or unreadable",
                    "file named, the files it does not cover listed (SHA256SUMS* and GLOB passed over); a",
                    "manifest line that is not a SHA-256 line is an error; --fast-fail: stop at the first bad",
                    "entry. Exit 0, 1 a file failed, 2 a bad manifest, 77 no corpus (NGFXE_REQUIRE_CORPUS: 1)",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::web::build::command),
        &[
            Entry::new(
                Ship,
                "web [build|size] [--out DIR] [--no-opt] [--themes default|all] [--diag]",
                Under,
                &[
                    "build: the wasm modules (wasm-bindgen pinned and installed on demand, wasm-opt), the",
                    "graph check, the pages (app/, core/, studio/, site/), the skin packages and the sounds",
                    "into DIR (default target/web); --themes all: a development build, every UI theme beside",
                    "each page (default: a release build, the default theme alone); --diag: the",
                    "diagnostics collector in any build (a development build has it anyway); size: raw,",
                    "gzip and brotli against each module's budget; neither word: both",
                ],
            ),
            Entry::new(
                Ship,
                "web pages --from DIR --out DIR [--themes default|all] [--diag]\n[--allow-unoptimised] [--allow-named]",
                Under,
                &[
                    "the pages alone, in any shape, over another build's modules: each copy held to its",
                    "module manifest by its SHA-256; refused where its stamp is not this tree's, and for an",
                    "unoptimised or named build unless allowed",
                ],
            ),
            Entry::new(
                Ship,
                "web same-modules DIR DIR",
                Under,
                &["two builds' deployed modules (the .wasm files under app/ and studio/) by SHA-256"],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::desktop::command),
        &[Entry::new(
            Ship,
            "desktop [--app|--studio] [--release] [--no-web] [--test-host] [--bundle [--installers]] [--version V] [--counts-required] [--run [-- ARGS]]",
            Under,
            &[
                "the desktop programs: `web build`, then the emulator's app (ngfxe-desktop) and the",
                "firmware studio (ngfxe-fw-studio), Tauri 2, each with its page embedded and checked",
                "(the app with every built-in skin too); --app, --studio: one of them; --release:",
                "profile.desktop; --run: starts the app (with --studio the studio); --test-host: the",
                "end-to-end tier's programs (profile.gate); --bundle: each program's portable zip",
                "(ngfxe-windows-x64-portable.zip, ngfxe-fw-studio-windows-x64-portable.zip) and, where",
                "the release's switch or --installers says, its NSIS installer (per user), into",
                "<target>/desktop-packages/; --version V: the version stamped in the programs for their",
                "updates (with --release too; default: the workspace's); --counts-required: fails where a",
                "program would be built without the counts that lay it out, or with stale ones (`counts`)",
            ],
        )],
    ),
    Command::new(
        Run::Report(ship::android::command),
        &[
            Entry::new(
                Ship,
                "android setup [--accept LICENCE | --sdk DIR] [--signing]",
                Under,
                &[
                    "the Android app's tools (deploy/android/tools.toml: Google's build tools, platforms and",
                    "NDK, a JDK, webkit), each by its address and SHA-256, unpacked into NGFXE_ANDROID_HOME,",
                    "and the Rust target; on a Mac or Linux; --accept android-sdk-license: Google's files are",
                    "fetched only so; --sdk: they are taken from the Android SDK in DIR instead, held to the same",
                    "files' SHA-256; --signing: what `android sign` needs alone, no Rust target",
                ],
            ),
            Entry::new(
                Ship,
                "android build [--no-web] [--debug [--x86-64]] [--version V] [--build N] [--id ID] [--counts-required] [--no-oldest]",
                Under,
                &[
                    "the Android app's file (`web build`, the library for 64-bit ARM, the shell) into",
                    "<target>/android-packages/, unsigned, then its check; --build N: the build's number in",
                    "the version code (1 to 49, 90 a release's); --debug: one a computer may look into over",
                    "the cable, signed with a key made here for that alone, with --x86-64 for the virtual devices of",
                    "a PC instead; --counts-required: fails where the library would be built without the counts",
                    "that lay it out, or with stale ones (`counts`); --no-oldest: no look for calls the oldest Android lacks, where its platform is not here",
                ],
            ),
            Entry::new(
                Ship,
                "android check FILE [--debug [--x86-64] | --signed]",
                Column,
                &[
                    "the app's file held to what it may hold: its entries, its library, its manifest",
                    "(deploy/android/manifest.txt), nothing of the machine it was built on, no flash image;",
                    "--signed: a release's file, which carries the certificate deploy/android/release.pem",
                ],
            ),
            Entry::new(
                Ship,
                "android sign FILE OUT",
                Column,
                &[
                    "a release's file signed as OUT with the project's key, which NGFXE_ANDROID_KEY and",
                    "NGFXE_ANDROID_KEY_PASSWORD hold (the release workflow's secrets, never printed), and held to",
                    "deploy/android/release.pem; any other key's signature is refused",
                ],
            ),
            Entry::new(
                Ship,
                "android test",
                Column,
                &[
                    "the app's shell without an Android: its resources, its manifest and its classes made, and the",
                    "tests of what needs nothing of Android's (its addresses, the registry's files) run",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::npm::command),
        &[Entry::new(
            Ship,
            "npm licences|ci|check",
            Column,
            &[
                "the npm workspace at the repository's root: licences: each lock's packages against",
                "repo-policy.toml [npm]; ci: `npm ci --ignore-scripts` when stale; check: every",
                "workspace's typecheck and unit tests, and the root's node:test suites",
            ],
        )],
    ),
    Command::new(
        Run::Report(ship::notices::command),
        &[Entry::new(
            Ship,
            "notices check | notices gateway|web-app|studio [--out FILE]",
            Under,
            &[
                "the third-party notices' Rust half (the crates a program links, other projects' code in",
                "ngfxe's crates, what the toolchain links in): check: repo-policy.toml [notices] held to",
                "the shipped programs; gateway|web-app|studio: that set's notices written",
            ],
        )],
    ),
    Command::new(
        Run::Report(ship::web_app::command),
        &[Entry::new(
            Ship,
            "web-app [check|static|build|size DIR] [--out DIR]",
            Under,
            &[
                "the emulator's web UI (src/emulator/apps/ngfxe-app-ui), npm ci --ignore-scripts when",
                "the lockfile changed; check: TypeScript, ESLint, the CSS lint, Prettier, the pins, the",
                "unit tests; static: the whole web workspace's lint and format check (with",
                "tools/browser), the app's CSS lint and pins (the fast tier's step); build: Vite into",
                "DIR (after `web`) and size; size: a build's JavaScript against its budget (BUDGET_BR in",
                "scripts/size.mjs)",
            ],
        )],
    ),
    Command::new(
        Run::Report(ship::gateway::command),
        &[
            Entry::new(
                Ship,
                "gateway image [--tag TAG] (--port FIRST | --no-test) [--builder NAME]",
                Under,
                &[
                    "the hosted site's relay image (src/hosting/apps/ngfxe-gateway/Dockerfile, linux/amd64:",
                    "a static musl binary on distroless; NGFXE_DOCKER_BUILDER or --builder: a buildx",
                    "builder), then its tests against the image on four loopback ports from FIRST: nonroot,",
                    "no shell, the gate's refusal to start, the health check, the status, the preflight, a",
                    "canned page, the log line, the guard's refusals, and with internet access a public",
                    "page over TLS and an expired certificate refused (else skipped loudly); nothing pushed",
                ],
            ),
            Entry::new(
                Ship,
                "gateway abuse [--day YYYY-MM-DD] | block-id (--client HASH | --address IP) | block ID [--days N] | unblock ID\n| blocks [--admin HOST:PORT]",
                Under,
                &[
                    "the operator's steps, through a port-forward to the gateway's admin port",
                    "(127.0.0.1:8081 by default): a day's abusers, a client's block id, a block (30 days),",
                    "lifting it, the blocks in force",
                ],
            ),
            Entry::new(
                Ship,
                "gateway probe-relay --url ws://HOST:PORT/api/relay/v1 --origin ORIGIN --open IP:PORT --blocked IP:PORT",
                Under,
                &[
                    "the relay's WebSocket asked from ORIGIN's page (through a port-forward in a",
                    "deployment's test): a link to --open opened, one to --blocked refused by the guard, or",
                    "the run fails",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::app::command),
        &[
            Entry::new(
                Ship,
                "app render (--env NAME | --env-file FILE) --out DIR [--image REF --gate HASHES|public] [--relay URL] [--nginx FILE]",
                Under,
                &[
                    "the emulator app's per-environment files beside its build, into DIR: env.json",
                    "(deploy/env/NAME.json, or a deployment's FILE, held to the flags' rules), _headers",
                    "(the site's policy, the relay's origin in connect-src, cross-origin isolation),",
                    "pass/gate.json where gated (the access code's cookie, domain and lifetime) and, hosted",
                    "with --image and --gate, pass/gateway.json (the gateway image by digest, the gate's",
                    "hashes or public, the wire); for the local stack: --relay its gateway's URL in",
                    "env.json, --nginx FILE the same policy as an nginx server block",
                ],
            ),
            Entry::new(
                Ship,
                "app stage --env NAME --from DIR --out DIR",
                Under,
                &[
                    "a web build (DIR's app/ and studio/) as the app Worker deploys it: OUT/site/ the app,",
                    "its studio at studio/, NAME's files rendered over them; the Worker's worker.mjs and",
                    "wrangler.jsonc beside it",
                ],
            ),
            Entry::new(
                Ship,
                "app local-trial --port FIRST [--builder NAME] [--keep]",
                Under,
                &[
                    "the local stack (deploy/local) built and started as its own project on FIRST (the",
                    "site) and FIRST + 1 (the gateway): the page, env.json, /pass/, a 404, the types, the",
                    "images' range, every answer's policy, the gateway's CORS and a canned page; taken",
                    "down with its images unless --keep",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::deploy::command),
        &[
            Entry::new(
                Ship,
                "deploy check",
                Column,
                &[
                    "deploy/ and .github/workflows/ with no account touched: the pins' age (7 days, or",
                    "a usable_from), the gateway's Helm chart linted and rendered with each ci/ values file",
                    "and held to its rules and schemas (kubeconform), a tag and no origin refused; the",
                    "workflows' rules and actionlint; shellcheck over the shell scripts and run: blocks;",
                    "the tools by SHA-256",
                ],
            ),
            Entry::new(
                Ship,
                "deploy tools",
                Column,
                &["every pinned tool fetched and checked into <target>/xtask-tools/deploy/"],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::release::command),
        &[
            Entry::new(
                Ship,
                "release version [--tag vX.Y.Z]",
                Under,
                &[
                    "this checkout's version: on a release tag's run its X.Y.Z (the tag at the",
                    "checked-out commit), else a build of main: the highest release's next patch,",
                    "-dev.<commit count> (never typed in a workflow)",
                ],
            ),
            Entry::new(
                Ship,
                "release previous --version V",
                Column,
                &["the release tag just below V, the one a release compares with"],
            ),
            Entry::new(
                Ship,
                "release notes --version V [--previous vP] [--built LIST] [--kept LIST]",
                Under,
                &[
                    "the GitHub Release's notes: what ngfxe is, the files attached, whether the desktop",
                    "programs are new or the previous release's files attached again, the compare link",
                ],
            ),
            Entry::new(
                Ship,
                "release downloads",
                Column,
                &[
                    "the desktop files a release attaches, a name a line (the programs' portable zips, and",
                    "their installers where the release's switch says)",
                ],
            ),
            Entry::new(
                Ship,
                "release files",
                Column,
                &[
                    "every file a release has, a name a line: the desktop files, the Android app, the update manifest",
                    "and its signature",
                ],
            ),
            Entry::new(
                Ship,
                "release answers --site URL",
                Under,
                &[
                    "how the app at URL answers for its WebAssembly modules (found from its page and",
                    "scripts, asked for as a browser asks): each must come content-encoded or with a",
                    "Content-Length. Chrome stops a worker's body that has neither after 4 MiB while DevTools",
                    "is attached, so a failure names a module whose download can hang a phone's start there",
                ],
            ),
            Entry::new(
                Ship,
                "release images --zip FILE | --version V",
                Under,
                &[
                    "every flash image of ngfxe's public registry listed and downloaded by a release's",
                    "own ngfxe.exe and desktop app: those of the portable zip FILE, or of the one the",
                    "release attaches; in a scratch folder, on a desktop of its own, no phone started",
                    "(Windows, WebView2, Node; it uses the network, so it is no step of the gate)",
                ],
            ),
            Entry::new(
                Ship,
                "release update-manifest --version V --dir DIR",
                Under,
                &[
                    "the release's update manifest (ngfxe-update.json: the version, each desktop file in",
                    "DIR by name, size and SHA-256) and its signature, signed with the key in",
                    "NGFXE_REGISTRY_KEY (the release workflow's secret, never printed): what the desktop",
                    "programs check an update against",
                ],
            ),
            Entry::new(
                Ship,
                "release note-fixed ISSUE... [--go]",
                Under,
                &[
                    "for issues whose work the public gets with the next release: the milestone \"Next",
                    "release\", and \"Fixed, comes with the next release.\" on a report by somebody else; without",
                    "--go it says what it would do (gh, logged in)",
                ],
            ),
            Entry::new(
                Ship,
                "release close --version V [--go]",
                Under,
                &[
                    "after a release: its milestone's issues closed, \"Released in V.\" with the changelog's",
                    "words on a report by somebody else, the milestone named V and closed, a new \"Next",
                    "release\" made; what commits, milestone and changelog don't agree on said; without --go",
                    "it only says what it would do; cut anywhere, it is run again (gh, logged in)",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::affected::command),
        &[Entry::new(
            Ship,
            "affected --base REV|none [--head REV] [--only NAME] [--outputs]",
            Under,
            &[
                "which deployables (gateway, app, site, desktop) a change touches: each one's",
                "inputs from cargo's and npm's graphs and its own files, against git's diff;",
                "--only one of them; --outputs as name=true|false lines, the words on stderr",
            ],
        )],
    ),
    Command::new(
        Run::Report(ship::images::command),
        &[
            Entry::new(
                Ship,
                "images seed --s3 URL [--dry-run] [BUILD…]",
                Under,
                &[
                    "the listed builds' inputs (packages, product files, decrypted MCU images) from this",
                    "machine's library into the private installers' bucket, each once by its library path,",
                    "then inputs/library.tsv, to which each named BUILD only adds its rows",
                    "(the key from NGFXE_S3_ACCESS_KEY_ID and _SECRET_ACCESS_KEY)",
                ],
            ),
            Entry::new(
                Ship,
                "images due --index URL [--profiles LIST] [--outputs]",
                Under,
                &[
                    "the listed builds without an image of this tree's factory revision and machine",
                    "behaviour in the private index; with --profiles those of LIST alone, their images",
                    "in the index already, to have their translators' profiles made again",
                ],
            ),
            Entry::new(
                Ship,
                "images links --installers URL --staging URL --source KEY --builds LIST --out FILE [--expires S]",
                Under,
                &["a build server's links (ngfxe.build-links/2, written to FILE, never printed)"],
            ),
            Entry::new(
                Ship,
                "images catalogue --env dev|prod --files URL --index URL [--dry-run]",
                Under,
                &[
                    "the environment's catalogue from its listed builds' index entries, written once by its",
                    "SHA-256, then its pointer (manifest.json prod's, manifest-dev.json dev's)",
                ],
            ),
            Entry::new(
                Ship,
                "images s3-trial --port FIRST",
                Under,
                &[
                    "the pre-built images' object store against a local S3 stand-in (versitygw pinned by",
                    "digest, on 127.0.0.1:FIRST, a key made for the run, data in memory): ngfxe-images'",
                    "`objects` and ngfxe-cli's `publish_s3` run against it; the container removed at the end",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::registry::command),
        &[
            Entry::new(
                Ship,
                "registry check",
                Column,
                &[
                    "the registry's JSON Schema and example index held to the reader (ngfxe-registry):",
                    "the schema's ids and limits the reader's, a sub-schema for every kind read, the",
                    "example read whole and written back byte for byte",
                ],
            ),
            Entry::new(
                Ship,
                "registry keys --repo ACCOUNT/NAME [--secret NAME] [--gh GH] [--replace]",
                Under,
                &[
                    "a registry of one's own (a fork's or a self-hosted one's): its signing keys' one-time",
                    "setup: a current and a backup key pair made in memory, the current private key set as",
                    "that repository's Actions secret through gh's standard input, both public keys written",
                    "into ngfxe-signing's src/keys.rs, the backup's private key printed once; no private key",
                    "written to a file (--gh: the GitHub CLI program, default gh). ngfxe's own keys are made",
                    "by its hosting",
                ],
            ),
        ],
    ),
    Command::new(
        Run::Report(ship::counts::command),
        &[Entry::new(
            Ship,
            "counts make [--jobs N] [--android DEVICE] | check [--built] | lay [TARGET]",
            Under,
            &[
                "how often each part of the machine's code ran in trials of every phone, by which the desktop",
                "app and the Android app are laid out (data/counts): make: the trials run and machine.counts",
                "written anew, on Windows (the phones' images in NGFXE_CACHE, llvm-tools; about an hour on",
                "eight cores); --android: android.counts, the trials run on the 64-bit ARM device that `adb`",
                "calls DEVICE, a virtual one on a Mac; check: the files held to the pinned compiler and the",
                "sources (--built: to each function's shape, the app's phones compiled); lay: the variables a",
                "build by hand is laid out with",
            ],
        )],
    ),
    Command::new(
        Run::Report(ship::xlat_web::command),
        &[Entry::new(
            Ship,
            "xlat-web build|gate [--out DIR] | worlds [--only NAME,...] [--records N] | run ARGS... | browser ARGS...",
            Under,
            &[
                "the DSP translator's browser executor over the recorded worlds: build: its harness",
                "(ngfxe-xlat-web) and page into <target>/xlat-web; gate: the lockstep test over",
                "NGFXE_CACHE/xlat-worlds in Node and headless Chrome (each leg skipped loudly without",
                "its input); worlds: the worlds made (ngfxe-lab worlds, LLE mode on each tested build's",
                "die; --only: those worlds or classes, --records: the steps each records); run/browser:",
                "the harness's js/run.mjs (gate, ab, warm, entry) or js/browser.mjs (Chrome or WebKit)",
            ],
        )],
    ),
    Command::new(
        Run::Report(linux::docker::command),
        &[Entry::new(
            Linux,
            "docker [--probe]",
            Column,
            &[
                "the Linux leg: the workspace built, clippy'd (-D warnings) and tested in rust:{toolchain}",
                "(tools/xtask/docker/); without an answering Docker daemon, a loud skip",
                "(NGFXE_REQUIRE_DOCKER: a failure)",
            ],
        )],
    ),
    Command::new(
        Run::Report(linux::fuzz::command),
        &[Entry::new(
            Linux,
            "fuzz [--secs N] [--only A,B] [--host] [--list]",
            Under,
            &[
                "every cargo-fuzz target of tools/fuzz/ngfxe-fuzz-targets/ for N seconds",
                "(NGFXE_FUZZ_SECS, default 30): natively where cargo-fuzz and a nightly run (not Windows",
                "unless --host), else in the Docker image's fuzz stage, else a loud skip; the stable",
                "smoke is ngfxe-fuzz's test",
            ],
        )],
    ),
    Command::new(
        Run::Exit(phonetools::command),
        &[Entry::new(
            Phonetools,
            "phonetools [--build|-b B]... [--exe EXE] [--keep DIR]",
            Under,
            &[
                "gnokii 0.6.31 and Gammu 1.42 in their Docker kit (tools/xtask/docker/phonetools/)",
                "against `ngfxe run --fbus-tcp` on each tested build at rest (--exe: another ngfxe",
                "binary): both identify, gnokii writes and reads the phonebook and reads text messages, and",
                "Gammu writes a file and reads it ten times;",
                "without an answering Docker daemon, a loud skip, exit 77 (NGFXE_REQUIRE_DOCKER: a",
                "failure); the leg is tests/tests/hostlink_tools.rs, a build at a time",
            ],
        )],
    ),
    Command::new(
        Run::Report(midlets::command),
        &[Entry::new(
            Midlets,
            "midlets [SUITE...]",
            Column,
            &[
                "the suites of tests/midlets/ (each its suite.toml and sources) compiled against the",
                "CLDC 1.1 and MIDP 2.0 stubs (tests/midlets/stubs/) for class version 47, preverified",
                "(ProGuard's -microedition) into <target>/midlets/<suite>/ as JAR and JAD, unsigned; the",
                "tools from NGFXE_JDK (a JDK 8's home) and NGFXE_PROGUARD, or unpacked under",
                "<target>/xtask-tools/ (jdk*, proguard*)",
            ],
        )],
    ),
    Command::new(
        Run::Report(hooks),
        &[Entry::new(
            Setup,
            "hooks",
            Column,
            &["point git at .githooks (core.hooksPath)"],
        )],
    ),
];

/// The usage: its first line, then each group's heading and its entries, a blank line before each group; the pinned
/// toolchain named from the pin (`{toolchain}`).
pub(crate) fn usage() -> String {
    let mut out = vec![String::from("cargo xtask <command> [options]")];
    for g in Group::ALL {
        out.push(String::new());
        out.extend(g.heading().iter().map(|h| (*h).to_owned()));
        for c in COMMANDS {
            for e in c.usage.iter().filter(|e| e.group == g) {
                out.extend(e.lines());
            }
        }
    }
    out.join("\n").replace("{toolchain}", util::workspace::TOOLCHAIN)
}

/// The usage's entries of `cmd` under the usage's first line; the whole usage when no command is `cmd`.
pub(crate) fn usage_of(cmd: &str) -> String {
    let Some(c) = find(cmd) else {
        return usage();
    };
    let lines: Vec<String> = c.usage.iter().flat_map(Entry::lines).collect();
    format!("cargo xtask {cmd} [options]\n\n{}", lines.join("\n")).replace("{toolchain}", util::workspace::TOOLCHAIN)
}

/// `--help` or `-h` before any `--` (past it the arguments are another program's): the command's usage entries,
/// printed instead of running it (no command reads either flag itself).
pub(crate) fn help(args: &[String]) -> Option<String> {
    let (cmd, rest) = args.split_first()?;
    if matches!(cmd.as_str(), "help" | "--help" | "-h") {
        return None;
    }
    rest.iter()
        .take_while(|a| *a != "--")
        .any(|a| a == "--help" || a == "-h")
        .then(|| usage_of(cmd))
}

/// The command named `name`.
pub(crate) fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name() == name)
}

/// The options `c` takes.
pub(crate) fn options(c: &Command) -> BTreeSet<&'static str> {
    let mut out: BTreeSet<&'static str> = c.usage.iter().flat_map(Entry::options).collect();
    if let Run::Check(check) = c.run
        && check.self_test.is_some()
    {
        out.insert("--self-test");
    }
    out
}

/// `rest` held to the options `c` takes: the first other one refused.
///
/// # Errors
/// An option the command does not take.
pub(crate) fn refuse_unknown(c: &Command, rest: &[String]) -> Result<()> {
    if matches!(c.run, Run::Program(_)) {
        return Ok(());
    }
    if rest
        .first()
        .is_some_and(|w| c.usage.iter().flat_map(Entry::passing).any(|p| p == w.as_str()))
    {
        return Ok(());
    }
    let takes = options(c);
    for a in rest {
        if a == "--" && takes.contains("--") {
            break;
        }
        let option = a == "--" || a.strip_prefix('-').is_some_and(starts_an_option);
        if option && !takes.contains(a.as_str()) {
            let name = c.name();
            anyhow::bail!("{name}: unknown option `{a}` (`cargo xtask {name} --help` names its options)");
        }
    }
    Ok(())
}

/// The program held to the tree it runs in, before a command of its own reads its root: the gate, the hook's checks
/// and its fmt among them ([`util::tree::built_for`]).
fn held_to_its_tree(root: &Path) -> Result<()> {
    if let Ok(here) = std::env::current_dir() {
        util::tree::built_for(root, &here)?;
    }
    Ok(())
}

/// A command's outcome as its exit code: 0 clean, 1 findings, 2 a usage or internal error (said).
fn exit(outcome: Result<bool>) -> ExitCode {
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("xtask: error: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// `cargo xtask <args>`: the command `args` names run with the rest, its options held to its own first; no command,
/// the usage; `help`, the usage and the environment's table.
pub(crate) fn run(args: &[String]) -> ExitCode {
    let Some((name, rest)) = args.split_first() else {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    };
    if matches!(name.as_str(), "help" | "--help" | "-h") {
        println!("{}\n\n{}", usage(), util::env::help().trim_end());
        return ExitCode::SUCCESS;
    }
    let Some(c) = find(name) else {
        return exit(Err(anyhow::anyhow!("unknown command `{name}`\n\n{}", usage())));
    };
    if let Err(e) = refuse_unknown(c, rest) {
        return exit(Err(e));
    }
    let root = util::tree::repo_root();
    match &c.run {
        Run::Program(f) | Run::Exit(f) => f(&root, rest),
        Run::Report(f) => exit(held_to_its_tree(&root).and_then(|()| f(&root, rest))),
        Run::Check(check) => exit(held_to_its_tree(&root).and_then(|()| check.command(&root, rest))),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{COMMANDS, Entry, Group, Run, find, help, options, refuse_unknown, usage, usage_of};

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The hooks `cargo xtask hooks` points git at are tracked executable: git runs a hook only where its file may be
    /// run, and on macOS and Linux passes over one that may not -- a hint its only word of it -- so neither the guard
    /// nor the checks would run before a commit or a push there (Windows runs a hook whatever its mode).
    #[test]
    fn the_hooks_are_tracked_executable() {
        let root = crate::util::tree::repo_root();
        let index = crate::util::process::run_capture(&root, "git", &["ls-files", "-s", "--", ".githooks"])
            .expect("git ls-files");
        let modes: Vec<(&str, &str)> = index
            .lines()
            .filter_map(|l| {
                let (meta, path) = l.split_once('\t')?;
                Some((meta.split_whitespace().next()?, path))
            })
            .collect();
        assert_eq!(
            modes,
            [("100755", ".githooks/pre-commit"), ("100755", ".githooks/pre-push")]
        );
    }

    /// The table's own rules: a command's entries all begin with its name, no two commands share one, every group
    /// has an entry, and a check's entries say `(--self-test)` exactly when it has one.
    #[test]
    fn the_table_is_whole() {
        let mut names: Vec<&str> = COMMANDS.iter().map(super::Command::name).collect();
        assert!(names.len() > 50, "{names:?}");
        for c in COMMANDS {
            assert!(!c.usage.is_empty(), "a command with no entry");
            for e in c.usage {
                assert!(
                    e.synopsis == c.name() || e.synopsis.starts_with(&format!("{} ", c.name())),
                    "`{}`: an entry of another command's: {}",
                    c.name(),
                    e.synopsis
                );
            }
            if let Run::Check(check) = c.run {
                assert_eq!(check.name, c.name(), "a check's name is its command's");
                let says = c
                    .usage
                    .iter()
                    .any(|e| e.lines.last().is_some_and(|l| l.ends_with("(--self-test)")));
                assert_eq!(
                    says,
                    check.self_test.is_some(),
                    "`{}`: its usage and its self-test",
                    c.name()
                );
            }
        }
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!(n, names.len(), "a command twice");
        for g in Group::ALL {
            assert!(
                COMMANDS.iter().any(|c| c.usage.iter().any(|e| e.group == g)),
                "{g:?}: no entry"
            );
        }
        // `help` is the program's own, and an unknown name is no row
        assert!(find("help").is_none() && find("record").is_none());
        let programs: Vec<&str> = COMMANDS
            .iter()
            .filter(|c| matches!(c.run, Run::Program(_)))
            .map(super::Command::name)
            .collect();
        assert_eq!(programs, ["parity", "bench", "metrics", "dsp"]);
    }

    /// Every command answers `--help` and `-h` with its own entries of the usage — the program prints them and runs
    /// nothing (`main` returns before the submodules' check and the dispatch).
    #[test]
    fn every_command_answers_help_with_its_usage_and_runs_nothing() {
        for c in COMMANDS {
            let cmd = c.name();
            for flag in ["--help", "-h"] {
                let text = help(&args(&[cmd, flag])).unwrap_or_else(|| panic!("`{cmd} {flag}` is not help"));
                assert!(
                    text.starts_with(&format!("cargo xtask {cmd} [options]\n\n  {cmd}")),
                    "`{cmd} {flag}`: no entry of its own in the usage:\n{text}"
                );
            }
        }
        // after other arguments too
        assert!(help(&args(&["check-features", "--self-test", "--help"])).is_some());
        assert!(help(&args(&["gen", "ts", "-h"])).is_some_and(|t| t.contains("  gen ts")));
    }

    /// Help is only asked before `--` (past it the arguments are another program's) and never by the bare command or
    /// by `help` itself (the whole usage).
    #[test]
    fn help_is_the_commands_own_argument() {
        assert_eq!(help(&args(&["check-features"])), None);
        assert_eq!(help(&args(&["slot", "--", "git", "log", "--help"])), None);
        assert!(help(&args(&["slot", "--help", "--", "git"])).is_some());
        assert_eq!(help(&args(&["help"])), None);
        assert_eq!(help(&args(&["--help"])), None);
        assert_eq!(help(&args(&[])), None);
        // a command the usage does not know: the whole usage
        assert_eq!(help(&args(&["no-such-command", "--help"])), Some(usage()));
    }

    /// A command's lines are its entries and their continuations, every entry of it, nothing of another's.
    #[test]
    fn a_commands_usage_is_its_entries_alone() {
        let sounds = usage_of("sounds");
        for entry in ["  sounds check", "  sounds credits", "  sounds build"] {
            assert!(sounds.contains(entry), "{entry} missing:\n{sounds}");
        }
        assert!(
            !sounds.contains("clippy-conf") && !sounds.contains("  skins"),
            "{sounds}"
        );
        let features = usage_of("check-features");
        assert!(
            features.lines().count() > 2 && !features.contains("check-spdx"),
            "{features}"
        );
    }

    /// Each module's `usage: cargo xtask <command> …` line names only forms and options that command's entries spell.
    #[test]
    fn every_modules_usage_line_is_the_tables() {
        let src = crate::util::tree::repo_root().join("tools").join("xtask").join("src");
        let mut todo = vec![src];
        let mut seen = 0;
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    todo.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("commands.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let mut rest = text.as_str();
                while let Some(at) = rest.find("\"usage: cargo xtask ") {
                    rest = &rest[at + "\"usage: cargo xtask ".len()..];
                    // the literal, its line continuations joined
                    let end = rest.find('"').unwrap_or(rest.len());
                    let line: String = rest[..end]
                        .split("\\\n")
                        .map(str::trim_start)
                        .collect::<Vec<_>>()
                        .join("")
                        .replace("\\n", " ");
                    let name = line.split_whitespace().next().unwrap_or_default();
                    if name.is_empty() || name.contains('{') {
                        // a line `format!` spells for any check (`util::report::Check`), or a test's prefix
                        continue;
                    }
                    let c = find(name).unwrap_or_else(|| panic!("{}: `{line}`: no command `{name}`", path.display()));
                    if matches!(c.run, Run::Program(_)) {
                        continue;
                    }
                    let takes = options(c);
                    let words: BTreeSet<&str> = c
                        .usage
                        .iter()
                        .flat_map(|e| e.synopsis.split(|ch: char| ch.is_whitespace() || "[]()|".contains(ch)))
                        .collect();
                    // each form (` | `-separated, a parenthesised aside dropped): its options, and its first word
                    // after the command's name, its subcommand
                    let plain: String = line
                        .split('(')
                        .map(|s| s.split_once(')').map_or(s, |(_, r)| r))
                        .collect();
                    for form in plain.split(" | ").map(str::trim) {
                        // a form that spells the program again (`… xtask corpus verify …`) from the command on
                        let form = form.rsplit_once(" xtask ").map_or(form, |(_, f)| f);
                        let mut tokens = form.split_whitespace().peekable();
                        tokens.next_if(|t| *t == name);
                        if let Some(sub) = tokens
                            .peek()
                            .filter(|t| t.chars().all(|ch| ch.is_ascii_lowercase() || ch == '-'))
                        {
                            assert!(
                                sub.starts_with('-') || words.contains(sub),
                                "{}: `{line}`: `{sub}` is in no synopsis of `{name}`'s",
                                path.display()
                            );
                        }
                        for w in form.split(|ch: char| ch.is_whitespace() || "[]|,".contains(ch)) {
                            let option = w.starts_with('-')
                                && w[1..]
                                    .trim_start_matches('-')
                                    .starts_with(|ch: char| ch.is_ascii_lowercase());
                            assert!(
                                !option || takes.contains(w),
                                "{}: `{line}`: `{w}` is no option of `{name}`'s",
                                path.display()
                            );
                        }
                    }
                    seen += 1;
                }
            }
        }
        assert!(seen > 20, "{seen} usage lines");
    }

    /// The words an entry's synopsis begins with after the command's name: its subcommand (`gen products`), up to its
    /// first option, placeholder or alternative.
    fn leading_words(e: &Entry) -> Vec<&'static str> {
        e.synopsis
            .split_whitespace()
            .skip(1)
            .take_while(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !w.starts_with('-'))
            .collect()
    }

    /// Every command but another program's refuses an option it does not take before it runs (each entry's words with
    /// an unknown option, a few misspellings, `--self-test` where there is none) and takes every option its entries
    /// spell.
    #[test]
    fn every_command_refuses_an_option_it_does_not_take() {
        for c in COMMANDS {
            for e in c.usage {
                let mut a: Vec<&str> = std::iter::once(c.name()).chain(leading_words(e)).collect();
                a.push("--no-such-option");
                let refused = refuse_unknown(c, &args(&a[1..]));
                match c.run {
                    Run::Program(_) => assert!(refused.is_ok(), "`{}`: another program's", a.join(" ")),
                    _ => assert!(
                        refused.is_err_and(|e| e.to_string().contains("unknown option `--no-such-option`")),
                        "`{}` is not refused",
                        a.join(" ")
                    ),
                }
            }
            if !matches!(c.run, Run::Program(_)) {
                let takes: Vec<String> = options(c).iter().map(|o| (*o).to_owned()).collect();
                assert!(
                    refuse_unknown(c, &takes).is_ok(),
                    "`{}` refuses its own: {takes:?}",
                    c.name()
                );
            }
        }
        for typo in [
            &["gen", "products", "--check-only"][..],
            &["guard", "--stagd"],
            &["check-compositions", "--bogus"],
            &["check-listings", "--self-test"],
            &["web", "build", "--theme", "all"],
        ] {
            let c = find(typo[0]).expect("a command");
            assert!(refuse_unknown(c, &args(&typo[1..])).is_err(), "{typo:?} is not refused");
        }
        // past `--`, and a word that passes its arguments on, the arguments are another program's
        for passed in [
            &["slot", "--", "git", "log", "--oneline"][..],
            &["desktop", "--run", "--", "--fullscreen"],
            &["xlat-web", "run", "gate", "--world", "x"],
        ] {
            let c = find(passed[0]).expect("a command");
            assert!(refuse_unknown(c, &args(&passed[1..])).is_ok(), "{passed:?} is refused");
        }
        assert!(refuse_unknown(find("check-size").expect("a command"), &args(&["--"])).is_err());
    }
}
