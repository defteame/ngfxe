// SPDX-License-Identifier: MPL-2.0

//! **The tiers' steps, one typed table**: every step of every tier is a row of [`STEPS`] (key, name, tiers, what it
//! runs, family, whether its time grows with the builds, whether it is an end-to-end suite), in the order the tiers run
//! them; `validate` walks the table ([`super::tiers`]). Test binaries run in [`Run::Trial`] rows. What a step runs is
//! data, which the coverage check (`check-scopes`, [`super::tiers::covers`]) and the timing file (`steps.json`) read.
//!
//! **The tiers**: a fast-tier row also runs in the default and long tiers, a default-tier row in the long tier. The A/B
//! is two rows at one place: the default tier's and its long twin (with the snapshot plans).
//!
//! **A row's family** (`--family F`: the rows of F and of none): the family whose builds it runs on, or `None` for a
//! check of the tree or a test over no build or every family's. **Per build**: its time grows with its builds (the
//! covering set narrows them once sampling is on, `super::sampling`). **The apps' end-to-end suites** (`gui`): the
//! default tier runs them only where `gui-path` says the change touches what they test, and says why it skips them.

use std::path::Path;

use anyhow::Result;

use super::ab::ab_gate;
use super::android::{android_library_step, android_shell_step};
use super::desktop::{DESKTOP_APP, DESKTOP_STUDIO, TierProgram};
use super::runner::{Outcome, chip_names_step, family_scenario_step, fmt_step, midlets_step, scenario_step};
use super::tiers::{
    DESKTOP_FACTORY_BUILD, DESKTOP_FOLDER_BUILD, DESKTOP_UNLISTED_BUILD, WEB_UNLISTED_BUILD, archive_step,
    bench_browser_step, bench_step, clippy_alone_step, clippy_step, deny_step, doctests_step, firmware_trials_step,
    fuzz_lock_step, gui_path_step, no_std_step, parity_path_step, phonetools_step, rustdoc_step, test_host_tests_step,
    tests_step, wasm32_clippy_step, xlat_web_step,
};
use crate::r#gen::pairs;
use crate::util::report::{Check, Report};
use crate::util::tree::validate_dir;
use crate::{
    checks::clippy_conf, checks::debt, checks::docs, checks::facts, checks::globals, checks::guard, checks::headless,
    checks::layers, checks::model_names, checks::send, checks::size, checks::spdx, checks::unsafe_code, gate::scopes,
    r#gen::crates, r#gen::products,
};

/// The tiers a row runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum In {
    /// The fast tier, and so the default and long tiers.
    Fast,
    /// The default tier, and so the long tier.
    Default,
    /// The default tier only: its twin ([`In::LongTwin`]) runs at its place in the long tier.
    DefaultOnly,
    /// The long tier, at its [`In::DefaultOnly`] twin's place among the default tier's rows.
    LongTwin,
    /// The long tier.
    Long,
    /// The archive tier: the corpus walks.
    Archive,
    /// The parity tier: the A/B with every leg.
    Parity,
}

impl In {
    /// Whether a row of this kind runs in `tier` (`validate --tier`'s name).
    pub(super) fn runs_in(self, tier: &str) -> bool {
        matches!(
            (self, tier),
            (In::Fast, "fast" | "default" | "long")
                | (In::Default, "default" | "long")
                | (In::DefaultOnly, "default")
                | (In::LongTwin | In::Long, "long")
                | (In::Archive, "archive")
                | (In::Parity, "parity")
        )
    }
}

/// What a row runs.
#[derive(Clone, Copy)]
pub(super) enum Run {
    /// A check in this process: its report.
    Check(fn(&Path) -> Result<Report>),
    /// A check's self-test: its report.
    SelfTest(fn() -> Report),
    /// A feature bundle's build or test (`check-features`): cargo's arguments, its log the row's key, and what a
    /// failure means.
    Feature(&'static [&'static str], &'static str),
    /// A tool on `PATH` with its arguments (skipped loudly without it).
    Tool(&'static str, &'static [&'static str]),
    /// Test binaries in the gate profile: a trial row.
    Trial(Trial),
    /// Anything else: a step of the tree, its log (if it writes one) the row's key.
    Step(fn(&Path) -> (Outcome, String)),
}

/// A step of the default and long tiers that runs test binaries in the gate profile — `cargo test --profile gate
/// --locked -p <package> --test <target>… [-- <args>… --test-threads=N]`; its log is its row's key.
#[derive(Clone, Copy)]
pub(super) struct Trial {
    /// The package and its test targets (`--test`, each).
    pub(super) package: &'static str,
    pub(super) tests: &'static [&'static str],
    /// What follows `--` before the thread count: `--ignored`, the audit's filters, `--skip`, `--exact`.
    pub(super) args: &'static [&'static str],
    pub(super) threads: Threads,
    /// The child's variables.
    pub(super) envs: &'static [Env],
    pub(super) harness: Harness,
    /// What the step needs before it runs: a skip, or the step's failure, without it.
    pub(super) needs: Needs,
}

/// How many trials a row's binaries run at once: `--test-threads=N` after `--`, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Threads {
    /// Libtest's own count (nothing passed).
    Own,
    /// One at a time (a browser's or WebView2's trial, a replay).
    One,
    /// The job quota (`NGFXE_JOBS`, else the host's parallelism: [`crate::util::roots::jobs`]).
    Quota,
    /// The job quota, at most N (the trialled builds' runs side by side).
    QuotaUpTo(usize),
    /// `NGFXE_JOBS` when it is set, else N (not the host's parallelism).
    SetOr(usize),
}

/// A variable a row's child is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Env {
    /// A fixed value: a tier's switch or count.
    Set(&'static str, &'static str),
    /// The web build the default tier's wasm step made (`target/validate/web`).
    WebDist(&'static str),
    /// The variable's own value when it is set and not empty, else the default.
    OwnOr(&'static str, &'static str),
    /// The program the row's [`Needs::Program`] built.
    Program(&'static str),
}

/// How a row's outcome is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Harness {
    /// Libtest's: the step passes or fails as cargo exits.
    Libtest,
    /// Libtest-mimic's (`harness = false`): the summary as the step's note, every trial ignored a skip with why
    /// ([`super::runner::mimic_outcome`]).
    Mimic,
}

/// What a row needs before its binaries run.
#[derive(Clone, Copy)]
pub(super) enum Needs {
    Nothing,
    /// A die in `ngfxe factory`'s cache ([`super::tiers::any_die`]); skipped loudly without one.
    Die,
    /// A desktop program built with the tier's host first ([`super::desktop::desktop_build`]), named to the trial by
    /// an [`Env::Program`].
    Program(&'static TierProgram),
    /// The desktop app of two releases in their portable zips, made first ([`super::desktop::update_zips`]), named to
    /// the trial by an [`Env::Program`] (`NGFXE_UPDATE_ZIPS`).
    Releases,
    /// The hosted site's relay, `ngfxe-gateway`, built first ([`super::desktop::gateway_build`]), named to the trial by
    /// an [`Env::Program`] (`NGFXE_GATEWAY_EXE`).
    Gateway,
    /// The command line, `ngfxe` with the feature `tiku`, built first ([`super::desktop::cli_build`]), named to the
    /// trial by an [`Env::Program`] (`NGFXE_SAME_CLI`).
    Cli,
}

/// One row of the table.
#[derive(Clone, Copy)]
pub(super) struct Row {
    /// Its key: unique; its log's name (`target/validate/<key>.log`) where it writes one, its id in `steps.json`.
    pub(super) key: &'static str,
    /// Its name, as the tier prints it (`{toolchain}` stands for the toolchain's version).
    pub(super) name: &'static str,
    /// The tiers it runs in.
    pub(super) tier: In,
    /// What it runs.
    pub(super) run: Run,
    /// The family whose builds it runs on, or `None`.
    pub(super) family: Option<&'static str>,
    /// Its time grows with the builds it runs on.
    pub(super) per_build: bool,
    /// One of the apps' end-to-end suites: run only where `gui-path` says the change touches what it tests.
    pub(super) gui: bool,
    /// A feature bundle's test programs (its `--test` targets) run at once, each in a `cargo test` of its own after one
    /// build of them all (`super::tiers::feature_at_once`); else one `cargo test` runs them one after another.
    pub(super) at_once: bool,
}

impl Row {
    /// A row of no family, over no build, not one of the apps' suites.
    const fn new(key: &'static str, name: &'static str, tier: In, run: Run) -> Row {
        Row {
            key,
            name,
            tier,
            run,
            family: None,
            per_build: false,
            gui: false,
            at_once: false,
        }
    }

    /// A check's row of the fast tier: its command's name its key and name, its check what it runs.
    const fn check_of(c: &'static Check) -> Row {
        Row::new(c.name, c.name, In::Fast, Run::Check(c.check))
    }

    /// A check's self-test's row of the fast tier: `<name>-self-test`, `<name> --self-test`.
    const fn self_test_of(c: &'static Check) -> Row {
        match &c.self_test {
            Some(t) => Row::new(t.key, t.name, In::Fast, Run::SelfTest(t.run)),
            None => panic!("a self-test's row of a check with none"),
        }
    }

    /// Of `family`, run on its builds one by one (its time grows with them).
    const fn on_builds(self, family: &'static str) -> Row {
        Row {
            family: Some(family),
            per_build: true,
            ..self
        }
    }

    /// Of `family`, on one of its builds or none of them one by one.
    const fn of(self, family: &'static str) -> Row {
        Row {
            family: Some(family),
            ..self
        }
    }

    /// One of the apps' end-to-end suites.
    const fn gui(self) -> Row {
        Row { gui: true, ..self }
    }

    /// Its test programs run at once ([`Row::at_once`]): programs that share no state, none paced by the wall clock,
    /// their row given no thread count to share.
    const fn at_once(self) -> Row {
        Row { at_once: true, ..self }
    }

    /// Its name as the tier prints it.
    pub(super) fn name(&self) -> String {
        self.name.replace("{toolchain}", crate::util::workspace::TOOLCHAIN)
    }
}

/// The commit messages' row.
pub(super) const COMMITS: &str = "check-commits";

/// `check-commits` over the branch, first and as a warning alone: the push to main refuses, where a message costs
/// nothing but its own mending, and a contributor's is written anew as it lands. Passes whatever it finds.
fn commits_step(root: &Path) -> (Outcome, String) {
    (Outcome::Noted(crate::checks::commits::of_the_gate(root)), String::new())
}

/// Every step of every tier, in order. The feature rows ([`Run::Feature`], run alone by `check-features` but for the
/// long tier's) hold three invariants: cargo unifies features across a build, so a feature only adds; a family is a
/// build feature that selects crates, never behaviour (the family-feature rule), so with a family off the workspace
/// still builds and refuses its boards in words; and a package's own targets build with the features they name.
pub(super) static STEPS: &[Row] = &[
    // ---- the fast tier ----------------------------------------------------------------------------------------
    // the new commits' messages: a warning, never a failure ([`commits_step`])
    Row::new(COMMITS, "check-commits (the new commits' messages: a warning)", In::Fast, Run::Step(commits_step)),
    Row::new("fmt", "fmt", In::Fast, Run::Step(fmt_step)),
    Row::new("clippy", "clippy", In::Fast, Run::Step(clippy_step)),
    // what a wasm32 build alone compiles, linted (the native rows never see it): the workspace's wasm32 check too,
    // which clippy makes whole (no code builds otherwise under clippy: check-homes' `cfg-clippy`)
    Row::new("clippy-wasm32", "clippy for wasm32 (-D warnings)", In::Fast, Run::Step(wasm32_clippy_step)),
    // each crate whose clippy lint hangs on a feature its tests turn on, linted alone without it ([clippy].alone)
    Row::new(
        "clippy-alone",
        "clippy alone: the crates whose clippy allows hang on a feature ([clippy].alone)",
        In::Fast,
        Run::Step(clippy_alone_step),
    ),
    // what a build for Android alone compiles, linted, and the app's shell in Java: no other row sees either
    Row::new(
        "android-library",
        "android: clippy on the app's library for Android itself (-D warnings)",
        In::Fast,
        Run::Step(android_library_step),
    ),
    Row::new(
        "android-shell",
        "android: the app's manifest, resources and shell in Java, and the shell's tests",
        In::Fast,
        Run::Step(android_shell_step),
    ),
    // every test but the firmware tests (the default tier's)
    Row::new("tests", "tests (unit and device, no firmware trial)", In::Fast, Run::Step(tests_step)),
    // the tiers' hosts' own tests (each crate declaring `test-host`): the row above turns no crate's features on
    Row::new(
        "tests-test-host",
        "tests with the tier's host: each crate that declares `test-host`, tested with it",
        In::Fast,
        Run::Step(test_host_tests_step),
    ),
    Row::new("rustdoc", "rustdoc (-D warnings)", In::Fast, Run::Step(rustdoc_step)),
    Row::new("doctests", "doc tests", In::Fast, Run::Step(doctests_step)),
    Row::new("no_std", "no_std build", In::Fast, Run::Step(no_std_step)),
    Row::new(
        "features-all",
        "check-features: the workspace with every feature",
        In::Fast,
        Run::Feature(
            &["check", "--workspace", "--all-features", "--all-targets", "--locked"],
            "a feature is not additive -- turning every feature on breaks a crate -- or an item behind one does not build",
        ),
    ),
    Row::new(
        "features-catalogue",
        "check-features: the catalogue without a family",
        In::Fast,
        Run::Feature(
            &["check", "-p", "ngfxe-catalogue", "--no-default-features", "--locked"],
            "ngfxe-catalogue does not build without its upp family (--no-default-features)",
        ),
    ),
    // the translator's crates as a build without a family whose DSP has TI's hardware extensions compiles them (their
    // feature `copr` off, which only a node turns on): `features-all` and the tests build them with it
    Row::new(
        "features-xlat-without-copr",
        "check-features: the translator's crates without the hardware extensions' operation (copr off)",
        In::Fast,
        Run::Feature(
            &[
                "check",
                "-p",
                "ngfxe-xlat",
                "-p",
                "ngfxe-xlat-c55x",
                "-p",
                "ngfxe-xlat-native",
                "-p",
                "ngfxe-xlat-wasm",
                "--all-targets",
                "--locked",
            ],
            "the translator's crates do not build with their feature copr off, as a build without the tiku family has them",
        ),
    ),
    // the assembly's tests without LLE mode: the workspace's run turns its `dsp-lle` on through ngfxe-emu-session, the
    // web's machine module leaves it off
    Row::new(
        "features-assembly-without-lle",
        "check-features: the assembly's tests without LLE mode",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-assembly", "--locked"],
            "the assembly's tests fail without LLE mode (its feature dsp-lle off, as the web's machine module builds it): a \
             test, or a slot's default, leans on the workspace's unified features",
        ),
    ),
    // the workspace's run leaves `tiku` off, so a test that takes every registered board for a UPP one fails only here;
    // nor does it turn `upp-omap1` on (and `joined` with it), so a machine of several nodes is built and run only here
    Row::new(
        "features-assembly-with-tiku",
        "check-features: the assembly's own tests with the tiku and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-assembly",
                "--features",
                "tiku,upp-omap1",
                "--locked",
            ],
            "the assembly's own tests fail with the tiku and upp-omap1 families on (its features of those names): a \
             test takes every registered board's node for a UPP one, or a machine of two nodes does not run",
        ),
    ),
    // nor does anything else test the factory with it: the parts of the 6230's first boot and what tells them
    Row::new(
        "features-factory-with-tiku",
        "check-features: the factory's own tests with the tiku family",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-emu-factory", "--features", "tiku", "--lib", "--locked"],
            "the factory's own tests fail with the tiku family on (its feature tiku): the parts of a phone's first \
             boot do not climb through its build, or a part begun is not told as it moves",
        ),
    ),
    // the tiku family is in no default bundle, so nothing else builds its tests; the firmware legs are the default
    // tier's
    Row::new(
        "features-tiku-trials",
        "check-features: the tiku family's boot trial, its legs with no firmware",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_boot",
                "--locked",
                "--",
                "no firmware",
            ],
            "the tiku family's boot trial does not build, or a leg that needs no firmware fails",
        ),
    ),
    // the trials the families share, their tiku part: neither needs firmware
    Row::new(
        "features-tiku-tables",
        "check-features: the content plans and the section shapes with the tiku family",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "content_plans",
                "--test",
                "section_shapes",
                "--locked",
            ],
            "with the tiku family on (ngfxe-tests' feature tiku) a phone's content does not go where its plan \
             says, or a section of its snapshot is not its recorded line",
        ),
    ),
    // the shell with the tiku family: a flash image of the 6230 is taken, which the workspace's run refuses
    Row::new(
        "features-shell-with-tiku",
        "check-features: the app shell's own tests with the tiku family",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-app-shell", "--features", "tiku", "--locked"],
            "the app shell's tests fail with the tiku family on (its feature tiku): a flash image of its phone is not \
             taken as its own, or another test takes the family for one this version leaves out",
        ),
    ),
    // the committed scenarios with the family's own (tests/scenarios/tiku/) parsed with its board's keys
    Row::new(
        "features-tiku-scenarios",
        "check-features: the tiku family's scenarios read, and each golden names a checkpoint",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "scenarios",
                "--locked",
            ],
            "a scenario of the tiku family's does not parse, or its goldens and scripts differ in their checkpoints",
        ),
    ),
    // the programs built with the tiku family take it in every crate they share (each one's features as cargo resolves
    // them for it alone): a crate's part of the family one program lacks shows here, not in a person's hands
    Row::new(
        "features-tiku-alike",
        "check-features: the programs built with the tiku family take it in every crate they share",
        In::Fast,
        Run::Step(super::features::tiku_alike_step),
    ),
    // another profile's xtask: the running program's own file is in use
    Row::new(
        "features-model-names-with-tiku",
        "check-features: check-no-model-names with the tiku family",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "tiku",
                "--locked",
                "--",
                "check-no-model-names",
            ],
            "a model name the tiku family's products add reaches shared code",
        ),
    ),
    Row::new(
        "features-chip-names-with-tiku",
        "check-features: check-no-chip-names with the tiku family",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "tiku",
                "--locked",
                "--",
                "check-no-chip-names",
            ],
            "a chip name the tiku family's products add reaches shared code",
        ),
    ),
    // the default build's `skins check` only notes a tiku package; here it must fit its products' boards
    Row::new(
        "features-skins-with-tiku",
        "check-features: skins check with the tiku family",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "tiku",
                "--locked",
                "--",
                "skins",
                "check",
            ],
            "a built-in skin package of the tiku family does not fit its products' boards, or a tiku product's default \
             is not a built-in picture look offered on every board of it",
        ),
    ),
    // the catalogue's own tests and its readers with the tiku family registered: a board's digest is compared only
    // where its family is, so no other row sees a value of the 6230's boards move
    Row::new(
        "features-catalogue-with-tiku",
        "check-features: the catalogue's tests with the tiku family",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-catalogue", "--features", "tiku", "--locked"],
            "the catalogue's readers fail with the tiku family registered (its feature tiku): a fact without evidence, \
             an id or version off its form's grammar, a board's digest, its catalog folder or a reference board moved",
        ),
    ),
    // the wd2 family is in no default bundle either: the assembly's own tests with its boards registered (each machine
    // built, on blank media too, its DSP slot offered, and a small program run on each board)
    Row::new(
        "features-assembly-with-wd2",
        "check-features: the assembly's own tests with the wd2 family",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-assembly",
                "--features",
                "wd2",
                "--test",
                "app_ring",
                "--test",
                "boards_assemble",
                "--test",
                "capabilities",
                "--test",
                "dsp_offer",
                "--test",
                "wd2_board",
                "--lib",
                "--locked",
            ],
            "the assembly's own tests fail with the wd2 family on (its feature wd2): its board's node, its machine \
             built or built on blank media, the captures an app keeps of it, its DSP slot's offer, or its boards' power, \
             keys, display and flash read by a small program",
        ),
    ),
    // its machine in LLE mode, on made-up programs and a network put in a call: the MCU's sleep and what ends it, the far
    // end's sound asked of the host, the chip's reset and the phone off and on again, and a transfer of the DSP's own
    // DMA
    Row::new(
        "features-assembly-wd2-lle",
        "check-features: the assembly's WD2 machine in LLE mode",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-assembly",
                "--features",
                "wd2,dsp-lle",
                "--test",
                "wd2_sleep",
                "--test",
                "wd2_far_end",
                "--test",
                "wd2_restart",
                "--test",
                "wd2_dsp_dma",
                "--locked",
            ],
            "the wd2 family's machine in LLE mode (the features wd2 and dsp-lle): its MCU does not stop in its sleep, an \
             interrupt does not end it, or a skip or a speed switch changes the state; a call's far end is not asked of \
             the host or does not reach the network; a reset of the chip or the power off and on leaves it other than \
             the chip would be, or not the same from a snapshot or with a speed switch off; or a transfer of the DSP's \
             own DMA does not end",
        ),
    ),
    // nor does anything else test the factory with it: the WD2 bring-up lay's module, the procedure table with its row,
    // and a build of two installers (the 6600's)
    Row::new(
        "features-factory-with-wd2",
        "check-features: the factory's own tests with the wd2 and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-emu-factory",
                "--features",
                "wd2,upp-omap1",
                "--lib",
                "--test",
                "two_installers",
                "--locked",
            ],
            "the factory's own tests fail with the wd2 and upp-omap1 families on (its features of those names): the \
             WD2 bring-up lay's module or the application engine's, the procedure table with their rows, or what it \
             says of and makes from a build's two installers",
        ),
    ),
    // as the tiku family's row: it needs no firmware
    Row::new(
        "features-wd2-tables",
        "check-features: the section shapes with the wd2 family",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "section_shapes",
                "--locked",
            ],
            "with the wd2 family on (ngfxe-tests' feature wd2) a section of a phone's snapshot is not its recorded line",
        ),
    ),
    // the wd2 family's factory trial, its synthetic pair (the 7610's legs, ignored, are the default tier's), and the
    // restart trial's synthetic phone (its legs on the phones' dies, ignored, are the long tier's)
    Row::new(
        "features-wd2-trials",
        "check-features: the wd2 family's factory and restart trials, their legs with no firmware",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_factory",
                "--test",
                "wd2_restart",
                "--locked",
            ],
            "the wd2 family's factory trial does not build, or its synthetic pair is not laid and held to both of \
             Nokia's ROM digests; or a phone that resets itself passes a trial that asks for none",
        ),
    ),
    // nor does anything else test the session with it: its WD2 opener's own tests; nor with the upp-omap1 family, whose
    // phone it starts from its modem's image alone
    Row::new(
        "features-session-with-wd2",
        "check-features: the session's own tests with the wd2 and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-emu-session",
                "--features",
                "wd2,upp-omap1",
                "--lib",
                "--test",
                "modem_alone",
                "--locked",
            ],
            "the session's own tests fail with the wd2 and upp-omap1 families on (its features of those names): its \
             WD2 opener does not read a core, an installer's pair or a die by its ROM, or does not lay its board's \
             boot slot; or a two-node phone does not start from its modem's image alone",
        ),
    ),
    // the wd2 family's opener trial, its synthetic legs (the 7610's legs, ignored, are the default tier's)
    Row::new(
        "features-wd2-identify-trial",
        "check-features: the wd2 family's opener trial, its legs with no firmware",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-tests", "--features", "wd2", "--test", "wd2_identify", "--locked"],
            "the wd2 family's opener trial does not build, or a synthetic core, its pair, their installer or their \
             die is not named by its ROM on the family's first board, or a run on the die does not open its machine, \
             or a package of versions no build registers is not offered by its own cores",
        ),
    ),
    // the committed scenarios with the family's own (tests/scenarios/wd2/) parsed with its boards' keys
    Row::new(
        "features-wd2-scenarios",
        "check-features: the wd2 family's scenarios read, and each golden names a checkpoint",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-tests", "--features", "wd2", "--test", "scenarios", "--locked"],
            "a scenario of the wd2 family's does not parse, or its goldens and scripts differ in their checkpoints",
        ),
    ),
    // the shell with the wd2 family: its reading of a die as its board's boot slot, the family's marks and its models
    // offered, which the apps' web module and the desktop take
    Row::new(
        "features-shell-with-wd2",
        "check-features: the app shell's own tests with the wd2 family",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-app-shell", "--features", "wd2", "--locked"],
            "the app shell's tests fail with the wd2 family on (its feature wd2): a die laid on its board's boot slot is \
             not that board's machine, or the family's marks or early models are not what the page's tables say",
        ),
    ),
    // as the tiku family's row: what one program does with the family the other does too
    Row::new(
        "features-wd2-alike",
        "check-features: the programs built with the wd2 family take it in every crate they share",
        In::Fast,
        Run::Step(super::features::wd2_alike_step),
    ),
    // another profile's xtask: the running program's own file is in use
    Row::new(
        "features-model-names-with-wd2",
        "check-features: check-no-model-names with the wd2 and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "wd2,upp-omap1",
                "--locked",
                "--",
                "check-no-model-names",
            ],
            "a model name the wd2 or the upp-omap1 family's products add reaches shared code",
        ),
    ),
    Row::new(
        "features-chip-names-with-wd2",
        "check-features: check-no-chip-names with the wd2 and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "wd2,upp-omap1",
                "--locked",
                "--",
                "check-no-chip-names",
            ],
            "a chip name the wd2 or the upp-omap1 family's products add reaches shared code",
        ),
    ),
    // as the tiku family's row: a wd2 package must fit its products' boards
    Row::new(
        "features-skins-with-wd2",
        "check-features: skins check with the wd2 family",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "wd2",
                "--locked",
                "--",
                "skins",
                "check",
            ],
            "a built-in skin package of the wd2 family does not fit its products' boards, or a wd2 product's default \
             is not a built-in picture look offered on every board of it",
        ),
    ),
    // as the tiku family's row: an upp-omap1 package must fit its products' boards
    Row::new(
        "features-skins-with-upp-omap1",
        "check-features: skins check with the upp-omap1 family",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "upp-omap1",
                "--locked",
                "--",
                "skins",
                "check",
            ],
            "a built-in skin package of the upp-omap1 family does not fit its products' boards, or an upp-omap1 \
             product's default is not a built-in picture look offered on every board of it",
        ),
    ),
    // the same program: only with the upp-omap1 family does a pairing declare a node absent
    Row::new(
        "features-debt-with-upp-omap1",
        "check-features: check-debt with the wd2 and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &[
                "run",
                "--profile",
                "firmware",
                "-p",
                "xtask",
                "--features",
                "wd2,upp-omap1",
                "--locked",
                "--",
                "check-debt",
            ],
            "the known-limitations table does not name a node the upp-omap1 family's phone runs without, or a slot of \
             one of the two families held in reset",
        ),
    ),
    // the same with the wd2 family registered
    Row::new(
        "features-catalogue-with-wd2",
        "check-features: the catalogue's tests with the wd2 family",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-catalogue", "--features", "wd2", "--locked"],
            "the catalogue's readers fail with the wd2 family registered (its feature wd2): a fact without evidence, \
             an id or version off its form's grammar, a board's digest, its catalog folder or a reference board moved",
        ),
    ),
    // and with both, as a build that runs the phones of both has them
    Row::new(
        "features-catalogue-with-tiku-wd2",
        "check-features: the catalogue's tests with the tiku and wd2 families",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-catalogue", "--features", "tiku,wd2", "--locked"],
            "the catalogue's tests fail with the tiku and wd2 families registered together (its features tiku and wd2)",
        ),
    ),
    // and with the upp-omap1 family, whose phone has two nodes
    Row::new(
        "features-catalogue-with-upp-omap1",
        "check-features: the catalogue's tests with the wd2 and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-catalogue", "--features", "wd2,upp-omap1", "--locked"],
            "the catalogue's tests fail with the upp-omap1 family registered (its feature upp-omap1): a test takes \
             every registered board for one of a single node",
        ),
    ),
    // nor does anything else run the command line's tests with a family: its images of a lay of its own, which a
    // registry has in a part, published, listed and fetched
    Row::new(
        "features-cli-images",
        "check-features: the command line's pre-built images with the tiku and wd2 families",
        In::Fast,
        Run::Feature(
            &["test", "-p", "ngfxe-cli", "--features", "tiku,wd2", "--test", "images", "--locked"],
            "ngfxe images or factory publish fails with the tiku and wd2 families on: an image of a lay of its own is \
             not published, or not listed or fetched from a registry's part",
        ),
    ),
    // the tiku family's code under clippy: what its feature turns on in each crate that has it, the trials among them
    Row::new(
        "features-tiku-clippy",
        "check-features: clippy with the tiku family",
        In::Fast,
        Run::Feature(
            &[
                "clippy",
                "--workspace",
                "--features",
                "ngfxe-android/tiku,ngfxe-app-driver/tiku,ngfxe-app-model/tiku,ngfxe-app-shell/tiku,\
                 ngfxe-assembly/tiku,ngfxe-bench/tiku,ngfxe-catalogue/tiku,ngfxe-cli/tiku,ngfxe-desktop/tiku,\
                 ngfxe-emu-factory/tiku,\
                 ngfxe-emu-session/tiku,ngfxe-tests/tiku,ngfxe-trial-builds/tiku,ngfxe-web-factory/tiku,\
                 ngfxe-web-pc/tiku,xtask/tiku",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            "the code the tiku family's feature turns on fails clippy -D warnings",
        ),
    ),
    // the apps with the upp-omap1 family: a phone of two nodes told by its modem's image, offered beside the others and
    // opened by the driver and by the desktop's core (the run from its two files needs its die in NGFXE_CACHE; it skips,
    // and says so, without it)
    Row::new(
        "features-apps-with-upp-omap1",
        "check-features: the app shell's and the driver's tests of a phone of two nodes",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-app-shell",
                "-p",
                "ngfxe-app-driver",
                "--features",
                "ngfxe-app-driver/upp-omap1,ngfxe-app-driver/native",
                "--lib",
                "--test",
                "intake",
                "--test",
                "native_two_nodes",
                "--test",
                "two_nodes",
                "--locked",
            ],
            "the app shell's or the driver's tests fail with the upp-omap1 family on (its feature upp-omap1): the \
             phone is not told by its modem's image, or the driver or the desktop's core does not open it",
        ),
    ),
    // every phone with a camera with every setting its page has for it: all the families at once, so a board that joins
    // any of them is tried too
    Row::new(
        "features-camera-settings",
        "check-features: every phone with a camera opens with every setting of it",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku,wd2,upp-omap1",
                "--test",
                "camera_settings",
                "--locked",
            ],
            "a phone with a camera does not open with one of the settings its page has for it (ngfxe-tests' features \
             tiku, wd2 and upp-omap1), or its camera sees something else",
        ),
    ),
    // the flash chip every registered image runs on, all the families at once; the trials on the dies skip without them
    Row::new(
        "features-board-flash",
        "check-features: every registered image runs on its own board's flash chip",
        In::Fast,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku,wd2,upp-omap1",
                "--test",
                "board_flash",
                "--locked",
            ],
            "a registered build's image gets another flash chip than its board has (ngfxe-tests' features tiku, wd2 and \
             upp-omap1), a build has no row in the trial's table, or a board has a part that the reader of an image's \
             table of parts wouldn't know",
        ),
    ),
    // the wd2 and upp-omap1 families' code under clippy: what their features turn on in each crate that has them, the
    // trials among them
    Row::new(
        "features-wd2-clippy",
        "check-features: clippy with the wd2 and upp-omap1 families",
        In::Fast,
        Run::Feature(
            &[
                "clippy",
                "--workspace",
                "--features",
                "ngfxe-android/wd2,ngfxe-app-driver/wd2,ngfxe-app-model/wd2,ngfxe-app-shell/wd2,ngfxe-assembly/wd2,\
                 ngfxe-catalogue/wd2,ngfxe-cli/wd2,ngfxe-desktop/wd2,ngfxe-emu-factory/wd2,ngfxe-emu-session/wd2,\
                 ngfxe-tests/wd2,ngfxe-web-factory/wd2,ngfxe-web-pc/wd2,xtask/wd2,\
                 ngfxe-android/upp-omap1,ngfxe-app-driver/upp-omap1,ngfxe-app-model/upp-omap1,\
                 ngfxe-app-shell/upp-omap1,\
                 ngfxe-assembly/upp-omap1,ngfxe-bench/upp-omap1,ngfxe-catalogue/upp-omap1,\
                 ngfxe-cli/upp-omap1,ngfxe-desktop/upp-omap1,ngfxe-emu-factory/upp-omap1,\
                 ngfxe-emu-session/upp-omap1,ngfxe-tests/upp-omap1,ngfxe-web-factory/upp-omap1,\
                 ngfxe-web-pc/upp-omap1,xtask/upp-omap1",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            "the code the wd2 and upp-omap1 families' features turn on fails clippy -D warnings",
        ),
    ),
    // both families on, as a build that runs the phones of both has them: what only the two together turn on
    Row::new(
        "features-tiku-wd2-clippy",
        "check-features: clippy with the tiku and the wd2 family",
        In::Fast,
        Run::Feature(
            &[
                "clippy",
                "--workspace",
                "--features",
                "ngfxe-android/tiku,ngfxe-android/wd2,\
                 ngfxe-app-driver/tiku,ngfxe-app-driver/wd2,ngfxe-app-model/tiku,ngfxe-app-model/wd2,\
                 ngfxe-app-shell/tiku,ngfxe-app-shell/wd2,ngfxe-assembly/tiku,ngfxe-assembly/wd2,ngfxe-bench/tiku,\
                 ngfxe-catalogue/tiku,ngfxe-catalogue/wd2,ngfxe-cli/tiku,ngfxe-cli/wd2,ngfxe-desktop/tiku,\
                 ngfxe-desktop/wd2,ngfxe-emu-factory/tiku,ngfxe-emu-factory/wd2,ngfxe-emu-session/tiku,\
                 ngfxe-emu-session/wd2,ngfxe-tests/tiku,ngfxe-tests/wd2,ngfxe-trial-builds/tiku,\
                 ngfxe-web-factory/tiku,ngfxe-web-factory/wd2,ngfxe-web-pc/tiku,ngfxe-web-pc/wd2,xtask/tiku,\
                 xtask/wd2",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            "the code the tiku and the wd2 family's features turn on together fails clippy -D warnings",
        ),
    ),
    // the desktop programs alone, with the features the clippy step unified (its artefacts reused)
    Row::new(
        "features-desktop-test-host-clippy",
        "check-features: clippy on the desktop tier's programs",
        In::Fast,
        Run::Feature(
            &[
                "clippy",
                "--workspace",
                "--features",
                "ngfxe-desktop/test-host,ngfxe-fw-studio/test-host",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            "the desktop tier's programs (ngfxe-desktop and ngfxe-fw-studio, feature test-host) fail clippy -D warnings",
        ),
    ),
    Row::self_test_of(&layers::CHECK),
    Row::check_of(&layers::CHECK),
    Row::self_test_of(&crate::checks::unused_deps::CHECK),
    Row::check_of(&crate::checks::unused_deps::CHECK),
    Row::self_test_of(&crate::checks::compositions::CHECK),
    Row::check_of(&crate::checks::compositions::CHECK),
    Row::self_test_of(&crate::checks::copies::CHECK),
    Row::check_of(&crate::checks::copies::CHECK),
    // Each error variant says its own words
    Row::self_test_of(&crate::checks::errors::CHECK),
    Row::check_of(&crate::checks::errors::CHECK),
    Row::self_test_of(&crate::checks::homes::CHECK),
    Row::check_of(&crate::checks::homes::CHECK),
    Row::self_test_of(&crate::checks::fuzz_or_lint::CHECK),
    Row::check_of(&crate::checks::fuzz_or_lint::CHECK),
    Row::self_test_of(&crate::checks::twins::CHECK),
    Row::check_of(&crate::checks::twins::CHECK),
    // no scoped check is vacuous, and every ignored test is run by a step
    Row::self_test_of(&scopes::CHECK),
    Row::check_of(&scopes::CHECK),
    Row::self_test_of(&model_names::CHECK),
    Row::check_of(&model_names::CHECK),
    Row::new(
        "check-no-chip-names-self-test",
        "check-no-chip-names --self-test",
        In::Fast,
        Run::SelfTest(crate::checks::chip_names::self_test),
    ),
    Row::new("check-no-chip-names", "check-no-chip-names", In::Fast, Run::Step(chip_names_step)),
    Row::self_test_of(&crate::checks::reexports::CHECK),
    Row::check_of(&crate::checks::reexports::CHECK),
    Row::self_test_of(&globals::CHECK),
    Row::check_of(&globals::CHECK),
    Row::self_test_of(&unsafe_code::CHECK),
    Row::check_of(&unsafe_code::CHECK),
    Row::self_test_of(&crate::checks::view_orders::CHECK),
    Row::check_of(&crate::checks::view_orders::CHECK),
    Row::self_test_of(&crate::checks::flags::CHECK),
    Row::check_of(&crate::checks::flags::CHECK),
    Row::check_of(&crate::checks::listings::CHECK),
    Row::new("check-registry", "registry check", In::Fast, Run::Check(crate::ship::registry::check)),
    // the skin format as published (its schema) held to the reader: the built-in packages, the fixtures, the refused
    Row::new("check-skin-schema", "skins schema", In::Fast, Run::Check(crate::checks::skins::schema::check)),
    Row::self_test_of(&headless::CHECK),
    Row::check_of(&headless::CHECK),
    Row::self_test_of(&crate::checks::residue::CHECK),
    Row::check_of(&crate::checks::residue::CHECK),
    Row::self_test_of(&crate::checks::citations::CHECK),
    Row::check_of(&crate::checks::citations::CHECK),
    Row::self_test_of(&send::CHECK),
    Row::check_of(&send::CHECK),
    Row::self_test_of(&debt::CHECK),
    Row::check_of(&debt::CHECK),
    Row::self_test_of(&facts::CHECK),
    Row::check_of(&facts::CHECK),
    Row::new("metrics-self-test", "metrics --self-test", In::Fast, Run::Check(crate::metrics::self_test)),
    Row::new("gen-products", "gen products --check", In::Fast, Run::Check(|root| products::run(root, true))),
    Row::new(
        "gen-signatures",
        "gen signatures --check",
        In::Fast,
        Run::Check(|root| pairs::run(root, &pairs::SIGNATURES, true, &[])),
    ),
    Row::new(
        "gen-census",
        "gen census --check",
        In::Fast,
        Run::Check(|root| pairs::run(root, &pairs::CENSUS, true, &[])),
    ),
    Row::new("gen-ts", "gen ts --check", In::Fast, Run::Check(|root| pairs::run(root, &pairs::TS, true, &[]))),
    Row::new(
        "gen-flag-map",
        "gen flag-map --check",
        In::Fast,
        Run::Check(|root| pairs::run(root, &pairs::FLAG_MAP, true, &[])),
    ),
    Row::new("gen-crates", "gen crates --check", In::Fast, Run::Check(|root| crates::run(root, true, false, &crate::ship::web::for_the_layout()))),
    Row::new("gen-env", "gen env --check", In::Fast, Run::Check(|root| crate::r#gen::env::generate(root, true))),
    Row::new("gen-thanks", "gen thanks --check", In::Fast, Run::Check(|root| crate::r#gen::thanks::generate(root, true))),
    Row::new("catalog-check", "catalog check", In::Fast, Run::Check(crate::catalog::check)),
    Row::new("gen-emulation", "gen emulation --check", In::Fast, Run::Check(|root| crate::r#gen::emulation::run(root, true))),
    Row::new("npm-licences", "npm licences", In::Fast, Run::Check(crate::ship::npm::licences)),
    Row::new(
        "npm-check",
        "npm check (the web workspace: tsc, Vitest, node:test)",
        In::Fast,
        Run::Check(crate::ship::npm::check),
    ),
    Row::new("notices-check", "notices check", In::Fast, Run::Check(crate::ship::notices::check)),
    Row::check_of(&spdx::CHECK),
    Row::check_of(&size::CHECK),
    Row::self_test_of(&guard::CHECK),
    Row::check_of(&guard::CHECK),
    Row::check_of(&docs::CHECK),
    Row::new("skins-check", "skins check", In::Fast, Run::Check(|root| crate::checks::skins::check(root, None))),
    Row::new("sounds-check", "sounds check", In::Fast, Run::Check(crate::checks::sounds::check)),
    Row::new(
        "assets-attribution",
        "assets attribution --check",
        In::Fast,
        Run::Check(crate::assets::attribution::check),
    ),
    Row::new("counts-check", "counts check", In::Fast, Run::Check(crate::ship::counts::check)),
    Row::new("clippy-conf", "clippy-conf --check", In::Fast, Run::Check(|root| clippy_conf::run(root, true))),
    // informational: whether this branch owes the default tier's A/B
    Row::new(
        "parity-path",
        "parity-path (the closure; whether the branch touches it)",
        In::Fast,
        Run::Step(parity_path_step),
    ),
    // informational: whether the default tier runs the apps' end-to-end suites
    Row::new(
        "gui-path",
        "gui-path (the end-to-end suites' closure; whether the branch touches it)",
        In::Fast,
        Run::Step(gui_path_step),
    ),
    // `npm run static`: ESLint and Prettier over every package's `static` and tools/browser/'s drivers, the app's CSS
    // lint and its pins and layers (`npm run deps`); the typecheck and unit tests are the step above's
    Row::new(
        "web-static",
        "web: lint and format (every package of the workspace and the drivers), the app's CSS lint and pins",
        In::Fast,
        Run::Check(crate::ship::web_app::gate),
    ),
    Row::new("typos", "typos", In::Fast, Run::Tool("typos", &[])),
    Row::new("taplo", "taplo", In::Fast, Run::Tool("taplo", &["fmt", "--check"])),
    Row::new("deny", "deny", In::Fast, Run::Step(deny_step)),
    // the cargo-fuzz targets' lockfile (their own workspace) held current with the crates ngfxe-fuzz reaches
    Row::new(
        "fuzz-lock",
        "the fuzz targets' lockfile current (cargo metadata --locked)",
        In::Fast,
        Run::Step(fuzz_lock_step),
    ),
    // ---- the default tier -------------------------------------------------------------------------------------
    // with a family off the workspace still builds and refuses its boards in words
    Row::new(
        "features-assembly-no-family",
        "check-features: the assembly without a family",
        In::Default,
        Run::Feature(
            &["check", "-p", "ngfxe-assembly", "--no-default-features", "--locked"],
            "ngfxe-assembly does not build without a family and its node crates (--no-default-features)",
        ),
    ),
    Row::new(
        "features-toy-family",
        "check-features: the toy family with upp off",
        In::Default,
        Run::Feature(
            &["test", "-p", "ngfxe-catalogue", "--no-default-features", "--test", "toy_family", "--locked"],
            "the toy family does not resolve with the catalogue's upp off (tests/toy_family.rs, --no-default-features)",
        ),
    ),
    Row::new(
        "features-family-no-node",
        "check-features: the upp family's boards without their node crate",
        In::Default,
        Run::Feature(
            &[
                "test",
                "-p",
                "ngfxe-assembly",
                "--no-default-features",
                "--features",
                "ngfxe-catalogue/upp",
                "--lib",
                "--locked",
            ],
            "with the upp family on and its node crate off, a registered board is not refused in words at blank_machine",
        ),
    )
    .of("upp"),
    Row::new(
        "features-tiku-alone",
        "check-features: the tiku family's bundle alone",
        In::Default,
        Run::Feature(
            &[
                "check",
                "-p",
                "ngfxe-assembly",
                "--no-default-features",
                "--features",
                "tiku",
                "--all-targets",
                "--locked",
            ],
            "ngfxe-assembly does not build with the tiku family's bundle alone (--no-default-features --features tiku)",
        ),
    )
    .of("tiku"),
    // the family's firmware on its node to its scheduler, its bring-up die laid from its package, its die made by the
    // first boot, its plugs, radio, camera and memory card worked on that die (needs NGFXE_FIRMWARES), and its two
    // memories and a card saved, loaded and replayed on a hand-made die (needs none)
    Row::new(
        "features-tiku-boot",
        "check-features: the tiku family's firmware trials",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_boot",
                "--test",
                "tiku_bringup",
                "--test",
                "tiku_first_boot",
                "--test",
                "tiku_devices",
                "--test",
                "tiku_card",
                "--test",
                "tiku_media",
                "--locked",
            ],
            "the tiku family's firmware no longer reaches its scheduler on its node, its bring-up die moved, its first \
             boot no longer makes its die, a plug, the FM radio, the camera or the memory card no longer works, it no \
             longer switches on again by its key or an alarm or starts again after a restart of its own, or a machine \
             with its two memories and a card no longer saves, loads and replays exactly",
        ),
    )
    .of("tiku")
    .at_once(),
    // what the five phones' steps hold of content (personal-data, phone-files, content-install, virtual-pc), here; the filter is
    // the family's one build with a die, so no other family's trial runs twice
    Row::new(
        "features-tiku-content",
        "check-features: content on the tiku family's phone: its files and lists read, files put and deleted, installs",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "phone_media",
                "--test",
                "phone_files",
                "--test",
                "phone_changes",
                "--test",
                "personal_data",
                "--test",
                "content_install",
                "--test",
                "hostlink_fbus",
                "--test",
                "virtual_pc",
                "--locked",
                "--",
                "--ignored",
                "v0550",
            ],
            "a phone of the tiku family no longer takes content over its cable and by infrared, or its files, its lists or a \
             change to them are read otherwise than the phone has them",
        ),
    )
    .of("tiku"),
    // the phone on the virtual network, the shortest trials that show it: the camp, a call in, a message in and out, the
    // GPRS attach (needs NGFXE_FIRMWARES); the rest are the long tier's
    Row::new(
        "features-tiku-radio",
        "check-features: the tiku family's phone on the network",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_radio",
                "--locked",
            ],
            "the tiku family's phone no longer camps, takes a call, sends and receives messages or attaches to GPRS",
        ),
    )
    .of("tiku"),
    // the desktop's core with the family's phone, whose memory is two files: its process ended at each step of the
    // first Stop, and the phone started again; and the phone made from one of the two, the NOR (needs its die in
    // NGFXE_CACHE); a minute. The browser's are web-core's
    Row::new(
        "features-tiku-app-stop",
        "the desktop's core ended in the tiku family's phone's first Stop, and a phone made from its NOR alone (native_stop)",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-app-driver",
                "--features",
                "tiku,native",
                "--test",
                "native_stop",
                "--locked",
                "--",
                "--ignored",
                "--test-threads=1",
            ],
            "a phone of the tiku family no longer starts again in the desktop's core whose process was ended while it wrote \
             the phone's first state (one of its two memory files was kept without the other), or no longer starts where it \
             was made from its NOR alone",
        ),
    )
    .of("tiku"),
    Row::new(
        "features-wd2-alone",
        "check-features: the wd2 family's bundle alone",
        In::Default,
        Run::Feature(
            &[
                "check",
                "-p",
                "ngfxe-assembly",
                "--no-default-features",
                "--features",
                "wd2",
                "--all-targets",
                "--locked",
            ],
            "ngfxe-assembly does not build with the wd2 family's bundle alone (--no-default-features --features wd2)",
        ),
    )
    .of("wd2"),
    Row::new(
        "features-upp-omap1-alone",
        "check-features: the upp-omap1 family's bundle alone",
        In::Default,
        Run::Feature(
            &[
                "check",
                "-p",
                "ngfxe-assembly",
                "--no-default-features",
                "--features",
                "upp-omap1",
                "--all-targets",
                "--locked",
            ],
            "ngfxe-assembly does not build with the upp-omap1 family's bundle alone (--no-default-features --features \
             upp-omap1)",
        ),
    )
    .of("upp-omap1"),
    // the wd2 family's factory trial with the 7610's legs: its first build laid and held to both of Nokia's ROM
    // digests, then booted for its factory state and its first boot, each step held to the phone's own answer (the
    // factory set, the start-up reason and the receive tuning written and read back, the C: drive formatted, the
    // phone's own write of the reason read back, the power-offs), its die made once and kept in the die cache
    // (NGFXE_CACHE) and started again, keeping its C: drive; its installer's table offering its reference variant;
    // and the 6600's build made the same way into the die it pins (needs NGFXE_FIRMWARES; each leg skips, and says so,
    // without it)
    Row::new(
        "features-wd2-factory",
        "check-features: the wd2 family's factory trials",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_factory",
                "--locked",
                "--",
                "--include-ignored",
            ],
            "the wd2 family's first build no longer lays a die both of Nokia's ROM digests match over, its factory \
             state's steps are no longer answered by the phone as recorded (the factory set, the start-up reason and \
             the receive tuning written and read back, the power-off), its first boot no longer finds the reason and \
             formats its C: drive by the phone's own code as recorded or no longer writes its own reason (100) once \
             its factory settings are restored, its die is no longer the one its build pins, the die started again no \
             longer mounts and keeps its C: drive (no block erased) with the screen recorded, its installer's \
             table no longer offers its reference variant, or the family's second phone is no longer made into the \
             die its build pins as recorded",
        ),
    )
    .of("wd2"),
    // the upp-omap1 family's factory trial: the 9500's first build laid from its package and its flash loader's, the
    // modem's flash and the engine's DiskOnChip as recorded, then its first start answered to the desk, the die twice the
    // same (needs NGFXE_FIRMWARES; skips, and says so, without it)
    Row::new(
        "features-upp-omap1-factory",
        "check-features: the upp-omap1 family's factory trial",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "upp-omap1",
                "--test",
                "omap1_factory",
                "--locked",
                "--",
                "--include-ignored",
            ],
            "the first build is no longer laid as recorded: its modem's image, or its engine's DiskOnChip as the \
             chip's own loader writes it; or its first start takes another way; or two makes of it differ",
        ),
    )
    .of("upp-omap1"),
    // the upp-omap1 family's phones started from their finished dies to the desk and the network, and switched off and on
    // again (needs both dies, each with its DiskOnChip beside it, in NGFXE_CACHE; it skips a phone, and says so, without
    // them)
    Row::new(
        "features-upp-omap1-phones",
        "the upp-omap1 family's phones come to their desk and the network, and off and on again (omap1_desk)",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "upp-omap1",
                "--test",
                "omap1_desk",
                "--locked",
            ],
            "a phone of the upp-omap1 family no longer comes to its desk or to the network, falls on the way, goes on \
             otherwise from its saved machine, or does not come back once it is switched off",
        ),
    )
    .of("upp-omap1"),
    // the same phones used by their keys and pen: a call each way with its sound, a text each way, a page over GPRS and the
    // radio (needs both dies as above; it skips a phone, and says so, without them)
    Row::new(
        "features-upp-omap1-use",
        "the upp-omap1 family's phones used: calls, texts, a page, the radio",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "upp-omap1",
                "--test",
                "omap1_calls",
                "--test",
                "omap1_texts",
                "--test",
                "omap1_page",
                "--test",
                "omap1_radio",
                "--locked",
            ],
            "a phone of the upp-omap1 family no longer takes or makes a call, takes or sends a text, or fetches a page over \
             GPRS, or the radio is not heard",
        ),
    )
    .of("upp-omap1"),
    // the wd2 family's opener trial with the 7610's legs: its first build's installer, its core alone and the die the
    // factory lays, each named by its ROM (RH-51 and 4.0421.4, the boot map's 17 rows, the files over both dies, every
    // SoC row with its evidence), and two later packages known by their cores (needs NGFXE_FIRMWARES; each leg skips,
    // and says so, without it)
    Row::new(
        "features-wd2-identify",
        "check-features: the wd2 family's opener trials",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_identify",
                "--locked",
                "--",
                "--include-ignored",
            ],
            "the wd2 family's first build's installer, core or die is no longer named by its ROM (its identity, the \
             boot memory map's rows, the ROM's files over both dies, its SoC table's evidence), or a run on its die \
             does not open its machine, or a later version's package is no longer known by its cores",
        ),
    )
    .of("wd2"),
    // the packages' variants of the families behind a feature of their own, each with its family's build of the tests
    // (firmware-trials runs those of every other build): the list a person chooses from, held to its golden, and every
    // language named by the kb's table (needs NGFXE_FIRMWARES; each trial skips, and says so, without it)
    Row::new(
        "features-tiku-variants",
        "check-features: the tiku family's packages list their variants, each language named",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "package_variants",
                "--locked",
                "--",
                "package variants, tiku: ",
            ],
            "a package of the tiku family lists other variants than its golden holds, or a language pack of it names a \
             language the kb's table lacks",
        ),
    )
    .of("tiku"),
    Row::new(
        "features-wd2-variants",
        "check-features: the wd2 family's packages list their variants, each language named",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "package_variants",
                "--locked",
                "--",
                "package variants, wd2: ",
            ],
            "a package of the wd2 family lists other variants than its golden holds (of a build of two installers, both \
             tables), or a variant of it numbers a language the kb's table lacks",
        ),
    )
    .of("wd2"),
    // the wd2 family's boot code trials: that build's boot code from reset past its MMU on to its power-on check's CBUS
    // transfer, on the architecture core alone, its NOR dies on the NOR model, at virtual addresses on its own tables
    // once the MMU is on, in step with the ARM reference where NGFXE_ARM_REF names it; and each part of its NOR parts
    // list identified by its own code (needs NGFXE_FIRMWARES; each skips, and says so, without it)
    Row::new(
        "features-wd2-mcu-boot",
        "check-features: the wd2 family's boot code on the core",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_mcu_boot",
                "--locked",
                "--",
                "--include-ignored",
            ],
            "the wd2 family's first build's boot code no longer runs past the write that turns its MMU on to its \
             power-on check's CBUS transfer, on the core alone (its register accesses, its NOR dies identified and \
             timed, the SDRAM probe, the PLL, the page directory, the MMU's walks and the coprocessor operations at \
             virtual addresses), steps apart from the ARM reference, or a part of its NOR parts list is no longer \
             identified as the NOR model answers it",
        ),
    )
    .of("wd2"),
    // the wd2 family's node trials: that build's boot code from reset past its MMU on, its power-on check and its ROM
    // digests to its hand-off to the kernel, on its node (its models' register writes, the NOR dies, the PLL, the
    // display port, the memory controller against the unit's, the page directory, the MMU's walks at virtual addresses,
    // the power chip's CBUS transfers, Timer0's interrupt, the boot's own MD5), then the kernel's start to its first
    // thread switch (its exec calls, interrupts and FIQs, its scheduler's current-thread word, its tick's timer, what
    // it and the cellular software touched), in step with the ARM reference where NGFXE_ARM_REF names it (one
    // difference declared, a Thumb BX PC at a halfword address); the cellular software's start-up self-tests by its own
    // table and results (the nine it runs at power-up passed on the board's nets, its MTC's state not the fatal
    // path's); its DSP in LLE mode from its release to its idle (its
    // reset handler's copies, its main, its first MDI record) and on past the cellular software's wait for it with no
    // stop (its router, its MTC and the variant's state by peeks, the DSP's start report in the MDI's transcript, the ISA
    // tap's first frames), the trace window's messages on the way (the kernel's debug text, the cellular software's by
    // port), its tables against a unit's live ones where NGFXE_WD2_KMEM names them; a session on its procedure's lay
    // running its budget with no stop, its events carrying the same messages (the accessory server finding nothing
    // plugged in), the same self-tests' results, its screen the panel's (the display driver's transfers by the DMA,
    // each completion served, every command the panel's or declared, the frame equal to S60's frame buffer); its FBUS
    // cable reaching the cellular software (the phone's broadcast, the PERM server's answer to a read of the start-up
    // reason, the phone's own power-off ending the run); its keys reaching the keyboard driver as it scans them (none
    // held at rest, a key of each wire held as its position and scan code, then let go); and the on-chip ROM's entry
    // table as its cellular software holds it, the node's declared stand-ins in it (needs NGFXE_FIRMWARES; each skips,
    // and says so, without it)
    Row::new(
        "features-wd2-boot",
        "check-features: the wd2 family's boot code on its node",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_boot",
                "--locked",
                "--",
                "--include-ignored",
            ],
            "the wd2 family's first build's boot code no longer runs from reset through its power-on check and its \
             ROM digests to its hand-off to the kernel, through the kernel's start to its first thread switch and on \
             past the cellular software's wait for its DSP, on its node (its register writes and their values, its NOR \
             dies identified, the PLL locked, the display port, the page directory, the MMU's walks at virtual \
             addresses, the power chip's transfers, Timer0's interrupt, both digests on the boot's own MD5, the \
             kernel's exec calls, interrupts and FIQs, its current-thread word, its tick, what it touched, the trace \
             window's messages, the DSP start's copies; the cellular software's start-up self-tests, which no longer \
             all pass by its own results, or its MTC's start-up state; the DSP's release, its copies, main, the \
             interrupts it takes and its idle, its start report and the mail both ways in the MDI's transcript, the \
             cellular software's state past its wait, the ISA tap's first frames), steps \
             apart from the ARM reference, its tables no longer count against the unit's as recorded, a session on its \
             procedure's lay no longer runs its budget with no stop, its accessory server finds something plugged in, \
             its self-tests no longer pass, or its panel no longer shows S60's frame buffer (the display driver's \
             transfers and their completions, the panel's commands, the screen's digest), its FBUS cable no longer \
             reaches the PERM server or the phone's own power-off no longer ends the run as recorded, its keys no \
             longer reach the keyboard driver as it scans them (none held at rest, a key of each wire held and let \
             go), or the on-chip ROM's entry table or the node's stand-ins in it are no longer the ones recorded",
        ),
    )
    .of("wd2"),
    // the tools' WD2 trials on that build's package: its core and variant laid and held to both of Nokia's ROM digests,
    // its listing pairing the variant with the core, the core's ROM read over die 1; the ISA boundary its image's tables
    // name, on that pair and on the last core's with its variant; the DSP program the core carries, read by its own
    // reset handler, on that core, the last and the China core (needs NGFXE_FIRMWARES; each skips, and says so,
    // without it); its check of a ROM dump is a developer's own, run by hand
    Row::new(
        "fw-wd2-trials",
        "the tools' WD2 firmware trials",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-fw-facade",
            tests: &["wd2"],
            args: &["--ignored", "--skip", "dump_is_its_build_laid"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ),
    // the app driver's tests and examples as `cargo test -p` builds them: the workspace's run turns its `native` on
    // through the desktop, so a target that needs a feature it does not name builds only there
    Row::new(
        "features-driver-alone",
        "check-features: the app driver's own tests and examples alone",
        In::Default,
        Run::Feature(
            &["test", "-p", "ngfxe-app-driver", "--locked"],
            "ngfxe-app-driver's tests or examples do not build or pass alone: a target leans on a feature the workspace \
             unifies on (the desktop's `native`) instead of naming it (required-features, or a cfg)",
        ),
    ),
    Row::new(
        "firmware-trials",
        "firmware trials (the corpus and tools trials fast leaves out)",
        In::Default,
        Run::Step(firmware_trials_step),
    ),
    Row::new(
        "golden-trials",
        "golden trials (boot guard, boot progress, boot order, scratch, keys)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["golden_trials"],
            args: &[],
            threads: Threads::Quota,
            envs: &[Env::Set("NGFXE_GOLDEN_TRIALS", "1")],
            harness: Harness::Mimic,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // most runs start from the booted phone's snapshot
    Row::new(
        "scenarios-default",
        "scenario tier (default)",
        In::Default,
        Run::Step(|root| scenario_step(root, "scenarios-default", &[])),
    )
    .on_builds("upp"),
    // the tiku family's own scenarios (tests/scenarios/tiku/), by the command line with its feature
    Row::new(
        "scenarios-tiku",
        "scenario tier (default) on the tiku family's phone",
        In::Default,
        Run::Step(|root| family_scenario_step(root, "scenarios-tiku", "tiku", &[])),
    )
    .on_builds("tiku"),
    // the wd2 family's own (tests/scenarios/wd2/), the same way
    Row::new(
        "scenarios-wd2",
        "scenario tier (default) on the wd2 family's phones",
        In::Default,
        Run::Step(|root| family_scenario_step(root, "scenarios-wd2", "wd2", &[])),
    )
    .on_builds("wd2"),
    // the test MIDlets (tests/midlets) for the trials that offer them, ahead of those rows: the internet row's Java
    // cells and the web app's own connections
    Row::new(
        "midlets",
        "test MIDlets (tests/midlets, built with a JDK 8 and ProGuard)",
        In::Default,
        Run::Step(midlets_step),
    ),
    // the real-time suite's rows on the tiku family's phone with no timing (tools/measure/ngfxe-bench/js/rt-rows.mjs):
    // the heavy load's scenes (tests/midlets/rt-load, built by the row above) each to its end with its counts in its
    // cells, two clips, a large JPEG zoomed, a call ringing with the vibra and the light, a photo taken; each a run of
    // `ngfxe` judged by what the guest shows, so a loaded host cannot turn it red (needs NGFXE_CACHE's die)
    Row::new(
        "features-tiku-load",
        "check-features: the real-time suite's rows on the tiku family's phone, with no timing",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_load",
                "--locked",
            ],
            "the real-time suite's rows no longer run on the tiku family's phone: a scene of the heavy load ends \
             without its counts or below its floor, or a clip, a large JPEG, a ringing call or a photo no longer shows \
             or sounds as it did",
        ),
    )
    .of("tiku"),
    // each build's files as its reader gives them from the flash, against the phone's own listing over the cable
    Row::new(
        "phone-media",
        "phone files (each build's flash read, against the phone's own listing over the cable)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["phone_media"],
            args: &["--ignored"],
            threads: Threads::Quota,
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    )
    .on_builds("upp"),
    // a phone's NOR read off the chip (`NGFXE_NOR_DUMP`, a person's file outside git) unscrambled: its MCU the
    // factory's flash image byte for byte but the phone's own bytes, its language pack its installer's; a loud skip
    // without it
    Row::new(
        "nor-dump",
        "a phone's NOR read off the chip: its MCU the factory's, its language pack its installer's (nor_dump)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["nor_dump"],
            args: &["--ignored"],
            threads: Threads::Quota,
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    ),
    // the internet row (internet_row): on each DSP it offers, every build loads mix.test's deck from the canned internet,
    // the content adapted and as served, and where it runs Java takes Hello over the air from the operator and from a
    // site of the internet in both settings, and runs Net test's own connections to the canned echo, each cell within
    // its measured end and 2 guest seconds (Net test's 11), on the packet data the apps give the phone; 90 cells of 15
    // to 100 s each
    Row::new(
        "internet",
        "internet row (every product's page in both content settings on each DSP, a Java app over the air and its own \
         connections)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["internet_row"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    )
    .on_builds("upp"),
    // the same for the wd2 family (wd2_internet): each of its phones, the die started again, saves the settings the
    // operator sends it by itself and opens the canned internet's pages, set as an app starts a new phone: the content
    // adapted, direct connections on (needs the dies in NGFXE_CACHE; it skips a phone, and says so, without its own).
    // The other settings are features-wd2-internet-long's
    Row::new(
        "features-wd2-internet",
        "the wd2 family's internet row (each phone's pages as an app starts a new phone) (wd2_internet)",
        In::Default,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_internet",
                "--locked",
            ],
            "a phone of the wd2 family no longer opens a page of the internet: the operator's settings did not come or \
             were not saved, the gateway did not hand the page and its picture over as the content setting says, or \
             the page is not on the screen",
        ),
    )
    .of("wd2"),
    // the operator's settings, which the internet needs, come to a new phone by themselves once, however its first start
    // ends, and again when asked for (operator_settings): the first phone of each form they go in, four starts each
    Row::new(
        "operator-settings",
        "the operator's settings reach a phone by themselves once, and when asked for (operator_settings)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["operator_settings"],
            args: &["--ignored"],
            threads: Threads::Quota,
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    )
    .of("upp"),
    // each product's newest build, nobody using it, hears the time by itself after the computer slept (left_alone): two to
    // five minutes of its time each
    Row::new(
        "left-alone",
        "each phone left alone hears the time after the computer slept (left_alone)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["left_alone"],
            args: &["--ignored"],
            threads: Threads::Quota,
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    )
    .of("upp"),
    // the A/B (super::ab): the default tier's, and its long twin with the snapshot plans
    Row::new(
        "parity-ab",
        "A/B, Rust against Rust",
        In::DefaultOnly,
        Run::Step(|root| ab_gate(root, false, false)),
    ),
    Row::new(
        "parity-ab-long",
        "A/B, Rust against Rust (with the snapshot plans)",
        In::LongTwin,
        Run::Step(|root| ab_gate(root, true, false)),
    ),
    // every D4SN section equal at the end of the replay
    Row::new(
        "replay-trial",
        "replay trial (a logged session replayed by ngfxe run --replay)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["replay_trial"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // on the boards with a camera: the viewfinder shows the pattern, the recorder's DSP hears the tone, each log replays
    // and is refused without its live inputs
    Row::new(
        "live-media",
        "live media trial (a live camera and microphone on the camera boards)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["live_media"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // over the recorded worlds (calls, tunes, search and idle of both DSP families; NGFXE_CACHE/xlat-worlds, private
    // firmware data outside the tree): every block compared, the end hashes, the coverage floor, snapshots identical
    Row::new(
        "xlat-lockstep",
        "the translator in lockstep with the interpreter over the recorded worlds (xlat_lockstep)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["xlat_lockstep"],
            args: &[],
            threads: Threads::Quota,
            envs: &[Env::Set("NGFXE_XLAT_LOCKSTEP", "1")],
            harness: Harness::Mimic,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // the same worlds through the translator's browser executor in Node and headless Chrome's worker
    Row::new(
        "xlat-web",
        "the lockstep's wasm half: the browser executor over the recorded worlds in Node and Chrome (xlat-web gate)",
        In::Default,
        Run::Step(xlat_web_step),
    )
    .on_builds("upp"),
    // the Rust peer as the PC, `ngfxe run` (the test binary itself) as the phone, wall-clock paced
    Row::new(
        "hostlink-fbus",
        "host links: FBUS Levels 0-1 on the tested builds (hostlink_fbus)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["hostlink_fbus"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Die,
        }),
    ).on_builds("upp"),
    // and the cable as a serial port: Nokia PC Suite's opening, the modem's answers and the way back (`cable_serial`)
    Row::new(
        "session-links",
        "host links under the audit, and a client of ngfxe run (session_links)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["session_links", "cable_serial"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    ).on_builds("upp"),
    // an FBUS identify equal to `ngfxe fbus`'s over TCP, infrared turned on by the keys, a discovery and an OBEX
    // session, the run replayed to the same machine
    Row::new(
        "virtual-pc",
        "the virtual PC: identify, infrared, replay on the tested builds (virtual_pc)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["virtual_pc"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // by the install flow on the virtual PC: a MIDlet over the cable, launched; a picture over the cable and a tone by
    // infrared, read back; refusals; the replay; `ngfxe run --install` and its replay
    Row::new(
        "content-install",
        "content install: a MIDlet run, a picture, a tone, refusals, replays on the tested builds (content_install)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["content_install"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // a contact and a text message put on the SIM card in one session, read in the next from the card's file beside the
    // die, and that session's replay; then the phone goes on with the full card, started and restored
    Row::new(
        "sim-kept",
        "the SIM card kept between a phone's sessions, replayed, then the full one, on the shipped models (sim_kept)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["sim_kept"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(5),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // the 8310 started again and again on the memory its last start left, until one erases a block first
    Row::new(
        "start-again",
        "a phone started again on a memory it was tidying when it was stopped (start_again)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["start_again"],
            args: &["--ignored"],
            threads: Threads::Quota,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // contacts, messages, calendar and calls written through the phone's own ways, read over the cable and exported; a
    // file of the Gallery read, deleted, and its number's next file left alone
    Row::new(
        "personal-data",
        "personal data read over the cable and exported, and files put and deleted, on the shipped models, and what they have kept the same as a PC (personal_data, phone_changes, phone_sync)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["personal_data", "phone_changes", "phone_sync"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(5),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // every file the flash holds read over the cable too, an install back from the flash image, a photo, a clip and a
    // sound taken once they are whole; the 3220's Gallery is the longest
    Row::new(
        "phone-files",
        "a phone's files from its flash: the phone's own, an install's, and none taken before it is whole (phone_files)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["phone_files"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(9),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // RH-37's Fun Shell (`--fit cover=fun-shell`) read at 0x1FC as its firmware reads a cover; a snapshot mid-read
    // restored; about half a minute
    Row::new(
        "cover",
        "the Fun Shell fitted: found, powered and read, restored mid-read (cover_trial)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["cover_trial"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(3),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // HLE and LLE: the same machine with the table and without it (every snapshot, the DR4T trace), its report under
    // --quiet, its rows in the file; about a minute
    Row::new(
        "coverage",
        "the coverage table on a real boot: the same machine, its report, its rows (coverage_trial)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["coverage_trial"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(2),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // a car kit identified at the Pop-Port (`--fit pop-port=car-kit`) through the accessory-line engine, a snapshot
    // mid-identification restored; a car kit and a loopset plugged in and out while the phone runs; a snapshot made
    // without the line restored with it; phones charged while off, switched on by their key
    Row::new(
        "accessory",
        "an identified accessory: fitted, plugged in and out while the phone runs, a phone made before its line restored with it; the charger in a phone that is off (accessory_trial)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["accessory_trial"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(2),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // plugged in, out and in again (the idle icon); where the board has the FM receiver, Radio's search stopping on a
    // station; a few minutes
    Row::new(
        "headset",
        "a basic headset taken on each build and the FM radio heard (headset_trial)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["headset_trial"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(1),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // the core both apps run, its LLE phone natively on one die: a text message through the DSP's own code, a sound
    // kept whole, the rewind capture on an injected abort, the replay to the same snapshot; about a minute
    Row::new(
        "web-dsp",
        "the app core's LLE phone and its replay, natively (web_dsp)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["web_dsp"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).of("upp"),
    // the desktop's core with a phone's files: listed, saved and exported by the files helper, a file whole though its phone
    // was stopped as it wrote it; a phone whose program was ended, gone on with and nothing it saved undone; a phone its
    // firmware reset, started again from its kept memory on every shipped model; a phone let go as it starts for the
    // first time, at its idle screen the next time; a phone started fast beside the same started as ever
    Row::new(
        "desktop-trials",
        "the desktop's core with a phone's files, a disk that refuses its state, a phone whose program was ended, one its firmware reset, one let go as it starts, and one started fast (native_files, native_kept, native_resume, stopped_writes, tool_links, fast_start)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-app-driver",
            tests: &["native_files", "native_kept", "native_resume", "stopped_writes", "tool_links", "fast_start"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(3),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).of("upp").gui(),
    Row::new("linux-leg", "Linux leg (Docker rust:{toolchain})", In::Default, Run::Check(crate::linux::docker::gate)),
    // its tools fetched by SHA-256 on first use; its tool-free half is also in xtask's tests
    Row::new(
        "deploy-check",
        "deploy check (the pins, the gateway's chart, the workflows)",
        In::Default,
        Run::Check(crate::ship::deploy::check::check),
    ),
    Row::new("web-build", "wasm build (cargo xtask web)", In::Default, Run::Check(crate::ship::web::build::gate)),
    // the desktop's core natively on one die (a phone over the protocol, the translator profile, the warm start,
    // snapshots) and a person's package identified; the factory build is the long tier's. After the wasm build: a
    // phone's snapshot goes to the browser's core of the build just made (`NGFXE_WEB_DIST`), never to an older one
    Row::new(
        "desktop-core",
        "the desktop's core natively: a phone, the LLE warm start, the phones and snapshots, a person's package \
         (desktop_core)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["desktop_core"],
            args: &[
                "--ignored",
                "--skip",
                DESKTOP_FACTORY_BUILD,
                "--skip",
                DESKTOP_FOLDER_BUILD,
                "--skip",
                DESKTOP_UNLISTED_BUILD,
            ],
            threads: Threads::QuotaUpTo(6),
            envs: &[Env::WebDist("NGFXE_WEB_DIST")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).of("upp").gui(),
    // the development shape over the build just made (a pages-only build, every theme), held to differ from it by the
    // themes alone: the check dev makes after a push, made before landing where the UI's closure moved
    Row::new(
        "web-themes",
        "web: the development shape over the same modules, held to differ by the themes alone (shapes.mjs)",
        In::Default,
        Run::Check(crate::ship::web::reuse::themes_gate),
    )
    .gui(),
    // on the build just made: the same folds as native under Node and in headless Chrome's worker, @ngfxe/core's demo
    // running a phone, the factory module building a die from an installer alone; the page's checks are web-app's
    Row::new(
        "web-core",
        "web: the core in the browser (the boot's folds natively, under Node and in Chrome; @ngfxe/core's demo)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["web_core"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[Env::WebDist("NGFXE_WEB_DIST")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).of("upp").gui(),
    // the sounds module under Node: every decoding the set names equal to the native one
    Row::new(
        "web-sounds",
        "web: the sounds module's decodings the native ones (sounds_decoders)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["sounds_decoders"],
            args: &["--ignored", "--skip", "variants_"],
            threads: Threads::One,
            envs: &[Env::WebDist("NGFXE_WEB_DIST")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ),
    // the app's JavaScript against its budget (scripts/size.mjs); the browser run is `web-app-browser`
    Row::new(
        "web-app-size",
        "web app: its size in the web build (cargo xtask web-app size)",
        In::Default,
        Run::Check(|root| crate::ship::web_app::size(root, &validate_dir(root).join("web").join("app"))),
    ),
    // the studio page's JavaScript and a visit against their budgets (its `scripts/size.mjs`)
    Row::new(
        "studio-size",
        "the firmware studio's page: its size in the web build (its own budgets)",
        In::Default,
        Run::Check(|root| crate::ship::web_app::studio_size(root, &validate_dir(root).join("web").join("studio"))),
    ),
    // headless Chrome driving the app on @ngfxe/core's mock and on the machine's core with one die: the boot and keys,
    // the kept phone in OPFS and IndexedDB, export, a phone folder by picker and drop, the links through `ngfxe
    // bridge`, the live camera and microphone, a game installed over the emulated cable
    Row::new(
        "web-app-browser",
        "web app: in the browser (web_app: the mock core; the 04.08 die booted, keys, reload, export, import, \
         links, a game installed)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["web_app"],
            // a version no build registers built in the browser is the long tier's row's (`web-app-unlisted`)
            args: &["--ignored", "--skip", WEB_UNLISTED_BUILD],
            threads: Threads::One,
            // the relay's trials drive the app through a local gateway, cross-origin
            envs: &[Env::WebDist("NGFXE_WEB_DIST"), Env::Program("NGFXE_GATEWAY_EXE")],
            harness: Harness::Libtest,
            needs: Needs::Gateway,
        }),
    ).of("upp").gui(),
    // headless Chrome driving the studio page over fixtures made in code: the Die view, the keys, the hex view, an
    // export, a phone's files, the installer walked to its MCU image
    Row::new(
        "web-studio-browser",
        "web studio: in the browser (web_studio: a die and an installer explored)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["web_studio"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[Env::WebDist("NGFXE_WEB_DIST")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).gui(),
    // the catalog browser's page built with Vite, then its walk in headless Chrome over the test catalog, with a mouse
    // and a finger (tests/tests/web_catalog.rs; skips loudly without Node or Chrome)
    Row::new(
        "web-catalog-browser",
        "web catalog: in the browser (web_catalog: the lists, a product type, the comparison, a phone's window)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["web_catalog"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).gui(),
    // the shell built with the tier's host (`profile.gate`, `test-host`: its dialogs answered from a script), its page
    // driven in WebView2 over the DevTools protocol with the web tier's helpers; on a desktop of its own and silent, so
    // it runs while somebody works at the computer
    Row::new(
        "desktop-app",
        "desktop app: end to end in WebView2 (desktop_app: a phone, the dialogs, a skin, content and drags, \
         pre-built images, both DSP modes on DSP families A and B, the links)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["desktop_app"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[Env::Program("NGFXE_DESKTOP_EXE")],
            harness: Harness::Libtest,
            needs: Needs::Program(&DESKTOP_APP),
        }),
    ).of("upp").gui(),
    // the app of one release updated to the next by its own notice, over a fake GitHub on the loopback: both built with
    // their version stamped in and packed as a release is; on a desktop of its own, so with no window on the screen
    Row::new(
        "desktop-update",
        "desktop app: a release updated to the next in WebView2 (desktop_update)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["desktop_update"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[Env::Program("NGFXE_UPDATE_ZIPS")],
            harness: Harness::Libtest,
            needs: Needs::Releases,
        }),
    ).gui(),
    // built with the tier's host, its page driven in WebView2: a deep link, Open…, a drop, an export and one refused
    // inside the work tree, the recent list after a restart; on a desktop of its own
    Row::new(
        "desktop-studio",
        "desktop studio: end to end in WebView2 (desktop_studio: a deep link, dialogs, a drop, exports, recent)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["desktop_studio"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[Env::Program("NGFXE_STUDIO_EXE")],
            harness: Harness::Libtest,
            needs: Needs::Program(&DESKTOP_STUDIO),
        }),
    ).gui(),
    // Chrome's fake camera and microphone through @ngfxe/core's attachCamera and attachMic into the viewfinder and voice
    // recorder; the live media kept beside the logs and read back as a replay reads them
    Row::new(
        "web-live",
        "web: a live camera and microphone in the browser (web_live)",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["web_live"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[Env::WebDist("NGFXE_WEB_DIST")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).of("upp").gui(),
    Row::new("metrics", "metrics (measured over the corpus)", In::Default, Run::Check(crate::metrics::gate)),
    // the boots side by side within the job quota, the step counts in the tier's variable; a tested build's die missing
    // beside others fails
    Row::new(
        "audit-sampled",
        "audit (sampled) over the tested builds' boots to idle (400 M steps each), and its negative control",
        In::Default,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["audit_boots"],
            args: &["--ignored", "sampled"],
            threads: Threads::QuotaUpTo(6),
            envs: &[Env::Set("NGFXE_AUDIT_STEPS", "400M")],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    ).on_builds("upp"),
    // ---- the long tier ----------------------------------------------------------------------------------------
    // the rest of the phone's trials on the network: left alone, a call out, the browser, the multimedia messages, a Java
    // app over the air (needs NGFXE_FIRMWARES, and `cargo xtask midlets` for the last)
    Row::new(
        "features-tiku-radio-long",
        "check-features: the tiku family's phone on the network (the long trials)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_radio",
                "--locked",
                "--",
                "--ignored",
            ],
            "the tiku family's phone left alone loses the cell, or its calls out, browser, multimedia messages or \
             Java apps over the air fail",
        ),
    )
    .of("tiku"),
    // a PC's call through the phone's modem by infrared, on the network with GPRS (needs NGFXE_FIRMWARES)
    Row::new(
        "features-tiku-infrared-long",
        "check-features: a PC dials up through the tiku family's phone by infrared (the long trial)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_infrared",
                "--locked",
                "--",
                "--ignored",
            ],
            "the tiku family's phone no longer connects a PC to the internet: the PC did not find its modem, got no \
             address, the picture came with other octets, or the modem did not hang up",
        ),
    )
    .of("tiku"),
    // the phone's Bluetooth menus with nobody around: on, a search, hidden and shown, renamed, off (about ten minutes of
    // run; needs NGFXE_FIRMWARES)
    Row::new(
        "features-tiku-devices-long",
        "check-features: the tiku family's phone's Bluetooth (the long trial)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_devices",
                "--locked",
                "--",
                "--ignored",
            ],
            "the tiku family's phone no longer switches Bluetooth on and off, searches, hides and shows itself or takes \
             a new name, or a call no longer goes to a Bluetooth headset, both ways, by the headset's button",
        ),
    )
    .of("tiku"),
    // the phone's parts one by one on its firmware (each needs NGFXE_FIRMWARES): its two DSPs on their own code
    Row::new(
        "features-tiku-dsps",
        "check-features: the tiku family's two DSPs on their own code",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_dsps",
                "--locked",
            ],
            "the two DSPs of the tiku family's phone no longer start from their reset targets, run their first \
             steps as a core on a flat memory does, answer their mail and idle, or go on from a snapshot as before it",
        ),
    )
    .of("tiku"),
    // its MCU asleep at the idle screen, and what a save inside that sleep keeps
    Row::new(
        "features-tiku-idle",
        "check-features: the tiku family's MCU asleep at its idle screen",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_idle",
                "--locked",
            ],
            "the MCU of the tiku family's phone no longer sleeps once its idle task may, or a snapshot taken in its \
             sleep does not go on as the machine that saved it",
        ),
    )
    .of("tiku"),
    // its front panel and its lights
    Row::new(
        "features-tiku-panel",
        "check-features: the tiku family's front panel and lights",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_panel",
                "--locked",
            ],
            "the tiku family's phone at its idle screen no longer has its power, its SIM, its charged battery or its \
             display's and keypad's lights on its panel",
        ),
    )
    .of("tiku"),
    // its self-test's parts, and its radio self-test at power-up
    Row::new(
        "features-tiku-selftest-parts",
        "check-features: the tiku family's self-test parts",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_selftest_parts",
                "--locked",
            ],
            "the self-test parts of the tiku family's phone are not composed from its board, or its radio self-test at \
             power-up no longer passes on its tuner",
        ),
    )
    .of("tiku"),
    // music and clips put on it and played (needs the 6230's finished image in the factory's cache, which
    // `features-tiku-boot`'s trials make there)
    Row::new(
        "features-tiku-music-clips",
        "check-features: music and clips put on the tiku family's phone and played",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_content",
                "--locked",
            ],
            "music or a clip put on the tiku family's phone over its cable or onto its card does not play from there, \
             or a file deleted or a transfer cancelled is not gone, or stops the phone",
        ),
    )
    .of("tiku"),
    // a kept phone's clock: the phone set by its own messages over the cable, started again a day later and asked, and the
    // second session's log replayed (needs NGFXE_FIRMWARES, and makes the die)
    Row::new(
        "features-tiku-clock",
        "a kept phone's clock of the tiku family goes on from one session to the next (tiku_clock)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_clock",
                "--locked",
            ],
            "a kept phone of the tiku family no longer has the right time in its next session, or the session's log \
             does not replay to its end",
        ),
    )
    .of("tiku"),
    // the 6230's USB cable with ngfxe's own PC at its other end: the Gallery's files both ways, a music file and a Java app
    // by Nokia's own function, the cable pulled out in the middle, the session's log replayed; and a PC's call through
    // its modem, on the network with GPRS (needs NGFXE_FIRMWARES)
    Row::new(
        "features-tiku-usb",
        "a TIKU phone on a USB cable gives and takes files, does the FBUS cable's work there and is a PC's modem \
         (tiku_usb)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_usb",
                "--locked",
            ],
            "a TIKU phone no longer serves a PC on its USB cable: a file not written, read back other than it was, a \
             music file or an application not taken, no service after the cable was out, no way to the internet \
             through its modem, or the session's log does not replay to its end",
        ),
    )
    .of("tiku"),
    // the 6230 and ngfxe's own PC synchronised over the USB cable and over infrared: entries both ways, one changed with
    // the phone's keys, the cable pulled out in the middle, an empty PC, the session's log replayed (needs
    // NGFXE_FIRMWARES)
    Row::new(
        "features-tiku-sync",
        "a TIKU phone and a PC keep the same contacts, calendar and notes (tiku_sync)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku",
                "--test",
                "tiku_sync",
                "--locked",
            ],
            "a TIKU phone no longer synchronises with a PC: an entry that did not go over, one doubled after the cable \
             was out, a session taken when the phone takes none, or the session's log does not replay to its end",
        ),
    )
    .of("tiku"),
    // the same phones' longer trials: the lid in a call, the memory card, photo and clip, the voice recorder, a call
    // heard both ways, a text in a call, what is kept over a start (needs both dies as above)
    Row::new(
        "features-upp-omap1-use-long",
        "the upp-omap1 family's phones used at length: lid, card, camera, recorder, kept phones",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "upp-omap1",
                "--test",
                "omap1_texts",
                "--test",
                "omap1_page",
                "--test",
                "omap1_lid",
                "--test",
                "omap1_sound",
                "--test",
                "omap1_camera",
                "--locked",
                "--",
                "--ignored",
            ],
            "a phone of the upp-omap1 family fails at its lid in a call, its memory card, its camera, its voice recorder, a \
             text in a call, or at what it keeps over a start",
        ),
    )
    .of("upp-omap1"),
    // the speed bench's TIKU machine is the one `ngfxe run` runs: the 6230's idle, call and recorder states made by both
    // from power-on with the same presses, and a stretch of each class from them, byte for byte (`ngfxe-bench same`;
    // ngfxe built with tiku first; the 6230's die from ngfxe factory's cache, without which the trial fails)
    Row::new(
        "bench-same",
        "bench: the bench runs the machine the command line runs (same: the tiku family's idle, call and recorder)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-bench",
            tests: &["same"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[Env::Program("NGFXE_SAME_CLI")],
            harness: Harness::Libtest,
            needs: Needs::Cli,
        }),
    )
    .of("tiku"),
    Row::new(
        "scenarios-long",
        "scenario tier (long)",
        In::Long,
        Run::Step(|root| scenario_step(root, "scenarios-long", &["--only-long"])),
    )
    .on_builds("upp"),
    Row::new(
        "scenarios-tiku-long",
        "scenario tier (long) on the tiku family's phone",
        In::Long,
        Run::Step(|root| family_scenario_step(root, "scenarios-tiku-long", "tiku", &["--only-long"])),
    )
    .on_builds("tiku"),
    Row::new(
        "scenarios-wd2-long",
        "scenario tier (long) on the wd2 family's phones",
        In::Long,
        Run::Step(|root| family_scenario_step(root, "scenarios-wd2-long", "wd2", &["--only-long"])),
    )
    .on_builds("wd2"),
    // the same scripts and goldens on each build's die laid from its installer alone (`<build>-bare`), so such a build
    // stays one the tests run; about 7 and 19 minutes at two runs at once
    Row::new(
        "scenarios-bare",
        "scenario tier (default) on the dies laid without a product file",
        In::Long,
        Run::Step(|root| scenario_step(root, "scenarios-bare", &["--no-product-file"])),
    )
    .on_builds("upp"),
    Row::new(
        "scenarios-bare-long",
        "scenario tier (long) on the dies laid without a product file",
        In::Long,
        Run::Step(|root| scenario_step(root, "scenarios-bare-long", &["--only-long", "--no-product-file"])),
    )
    .on_builds("upp"),
    // sessions replayed with the network off to the same machine: internet-page's, internet-served's, and a Java app's
    // link through the canned relay (its format 17 log)
    Row::new(
        "internet-replay",
        "internet replay (a canned internet's pages, the log replayed with no network)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["internet_replay"],
            args: &["--ignored"],
            threads: Threads::One,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // two processes joined over a loopback port; each side's log replayed alone to its machine byte for byte
    Row::new(
        "poc-link",
        "push-to-talk link (two phones, two processes, each log replayed alone)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["poc_link"],
            args: &[],
            threads: Threads::One,
            envs: &[Env::Set("NGFXE_POC_LINK", "1")],
            harness: Harness::Mimic,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // a run started from a snapshot prints what a booted one does, line for line
    Row::new(
        "scenarios-starts",
        "snapshot starts (a restored run is the booted one)",
        In::Long,
        Run::Step(|root| {
            scenario_step(
                root,
                "scenarios-starts",
                &["--snapshot-check", "menu-scroll", "call-in", "settings-persist"],
            )
        }),
    )
    .on_builds("upp"),
    // the 45 snapshot plans, the --pc-hist B2 leg included
    Row::new(
        "snapshot-plans",
        "snapshot plans (45, byte-identical restores)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["snapshot_plans"],
            args: &[],
            threads: Threads::Quota,
            envs: &[Env::Set("NGFXE_SNAPSHOT_PLANS", "1")],
            harness: Harness::Mimic,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // each die equal to its shard's, its stage A and FINAL dies to the laid dies' golden; ~3 G steps a build
    Row::new(
        "factory-build",
        "the factory: the tested builds' dies built by ngfxe factory (in process)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["factory"],
            args: &["--ignored"],
            threads: Threads::SetOr(3),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // a person's package built into the reference die byte for byte, and a phone of it run; ~30 s
    Row::new(
        "desktop-core-factory",
        "the factory's desktop half: a firmware image built from a person's package, from a person's folder, and of a version \
         no build registers, by the desktop's core (desktop_core)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["desktop_core"],
            args: &[
                "--ignored",
                "--exact",
                DESKTOP_FACTORY_BUILD,
                DESKTOP_FOLDER_BUILD,
                DESKTOP_UNLISTED_BUILD,
            ],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).of("upp"),
    // a version no build registers, built in the browser from its installer alone by the factory's LLE module and run
    // to idle (~90 s)
    Row::new(
        "web-app-unlisted",
        "web app: a version no build registers built in the browser (web_app)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["web_app"],
            args: &["--ignored", "--exact", WEB_UNLISTED_BUILD],
            threads: Threads::One,
            envs: &[Env::WebDist("NGFXE_WEB_DIST")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).of("upp").gui(),
    // the Rust peer as the PC; gnokii and Gammu in Docker are the next step's
    Row::new(
        "hostlink-irda",
        "host links: the IrDA flows on the tested builds (hostlink_irda)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["hostlink_irda"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Die,
        }),
    ).on_builds("upp"),
    // the phones' own modem with a PC that dials up: the network's PPP to an address, a picture of the operator's site
    // fetched octet for octet, and the modem's word that it hung up
    Row::new(
        "upp-modem",
        "host links: a PC dials up through each phone, by infrared and over the cable (upp_modem)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["upp_modem"],
            args: &["--ignored"],
            threads: Threads::QuotaUpTo(6),
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    ).on_builds("upp"),
    Row::new(
        "phonetools",
        "host links: gnokii and Gammu (Docker, tools/xtask/docker/phonetools)",
        In::Long,
        Run::Step(phonetools_step),
    )
    .on_builds("upp"),
    // every vector of the ARM core's SingleStepTests (NGFXE_SINGLESTEP_MAX=0: no cap)
    Row::new(
        "singlestep-all",
        "SingleStepTests (all 2.25 M vectors)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-cpu-arm",
            tests: &["singlestep"],
            args: &[],
            threads: Threads::Own,
            envs: &[Env::Set("NGFXE_SINGLESTEP_MAX", "0")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ),
    Row::new(
        "audit-full",
        "audit (full) over the tested builds' boots' first 20 M steps",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["audit_boots"],
            args: &["--ignored", "full"],
            threads: Threads::QuotaUpTo(6),
            envs: &[Env::Set("NGFXE_AUDIT_FULL_STEPS", "20M")],
            harness: Harness::Mimic,
            needs: Needs::Die,
        }),
    ).on_builds("upp"),
    Row::new(
        "bench",
        "bench (Rust against Rust: the base commit, every class at its A/A floor)",
        In::Long,
        Run::Step(bench_step),
    ),
    Row::new(
        "bench-browser",
        "bench --browser (the speed in the browser: the busy classes in the worker, 26 M steps/s, reported)",
        In::Long,
        Run::Step(bench_browser_step),
    ),
    Row::new("radare2-compare", "dsp r2-compare: the decoder against a stock radare2", In::Long, Run::Check(crate::dsp::gate)),
    // whole boots to main's first idle; the ISR traces and the boots' first records are the default tier's
    Row::new(
        "c55x-replay-boots",
        "the trace replay: the tested builds' LSD1 traces replayed on the reference (c55x_replay)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["c55x_replay"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // liveness over 200 guest seconds (no reset, a PN_ALIVE answered, or the build's pinned open clause) and
    // determinism (two runs to 400 M steps identical, three saves going on identically); the STI test is the default
    // tier's
    Row::new(
        "lle-liveness-determinism",
        "the LLE machine's liveness over 200 s and determinism to 400 M steps (lle_runs)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_runs"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // 30-minute soaks: --dsp lle under the strict watchdog (no DSP reset, no starvation, every PN_ALIVE probe answered
    // or the pinned open clause) and --dsp shadow (nothing missing, extra or outside a window but the pinned mismatches),
    // a shadow run equal to the lle run at 16 points, the calibration race's controls. The longest step: 06.34's MIDI
    // loop keeps both cores busy
    Row::new(
        "lle-soaks",
        "the 30-minute soaks (lle, shadow), a shadow run the lle run, the calibration race (lle_soak)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_soak"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // F3, E8 and E9 in Shadow over the scenarios' key sequences (voice-recorder and voice-tag on DSP family A), the
    // tones within one analysis bin and the tunes' onsets after a fitted tempo (verdicts pinned as measured), the codec
    // path's and the mixer's formats as HLE mode's
    Row::new(
        "lle-sound",
        "sound through the DSP -- the dialogues in Shadow, the tones and the onsets, the codec path (lle_sound)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_sound"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // each sound at the level its setting gives it: the defaults at the boards' references, a call's volume key, the
    // loudest profile's key tone by its code's gain
    Row::new(
        "volume",
        "each sound at its setting's level -- the defaults, a call's volume, the loudest profile (volume_trial)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["volume_trial"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    )
    .on_builds("upp"),
    // T00-T20 and T22 on 04.08 in the eight modes, MR475 phased as pinned; needs NGFXE_ORACLE_AMR
    Row::new(
        "dsp-amr",
        "the DSP's AMR codec bit for bit on the 26.074 sequences, the run of record (dsp_amr)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["dsp_amr"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // heard, band scan, FCCH and SCH, BCCH, camped, access, assignment, registration, measurement reports, DRX, paged;
    // 65 tests, about half an hour with two jobs
    Row::new(
        "lle-ladder",
        "the radio ladder through the DSP's own code on the tested builds (lle_ladder)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_ladder"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // the setting, the control's attach, packet access, DSP_GPRS, the PDCH both ways, the attach; 30 tests, two minutes
    // with two jobs on a machine with nothing beside, up to ten on a busy one
    Row::new(
        "lle-gprs",
        "GPRS through the DSP's own code on the tested builds (lle_gprs)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_gprs"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // the wd2 family's DSP past its band scans with no network on the air, the first build's die started again with no
    // SIM card in and with one: four of its software's 32 s looks at it since the first scan, and a question whether it
    // is alive answered, past 6 G steps (needs the die in NGFXE_CACHE, which features-wd2-factory makes; it skips, and
    // says so, without it)
    Row::new(
        "features-wd2-liveness",
        "the wd2 family's DSP past its band scans with no network on the air (wd2_liveness)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_liveness",
                "--locked",
            ],
            "the wd2 family's DSP no longer answers its software past a band scan with no network on the air: a scan \
             not reported or a channel found in the noise, a question whether it is alive not answered, the chip reset",
        ),
    )
    .of("wd2"),
    // the wd2 family on the built-in network, the first build's die started again with the built-in SIM card in and the
    // default cell: its location update accepted, its access bursts heard, every block of its own taken good, the burst
    // coder's fire code both ways; then a minute of idle by its own clock and the machine's, a key, a text and a call
    // held for a minute, and one out, the far end heard in both (needs the die in NGFXE_CACHE, which
    // features-wd2-factory makes; it skips, and says so, without it)
    Row::new(
        "features-wd2-network",
        "the wd2 family registers on the built-in network, idles, wakes for a key, a text and a call, and hears the \
         far end in calls in and out (wd2_network)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_network",
                "--locked",
            ],
            "the wd2 family no longer registers on the built-in network: its location update not accepted, its access \
             bursts unheard, a block of its own failing its check, or a block the burst coder refused; or its clock \
             does not keep the machine's time while it idles, its MCU does not stop, a key, a text or a call does not \
             wake it, a call it answers does not hold, or a call's far end is not heard",
        ),
    )
    .of("wd2"),
    // operator-settings for the families with a feature of their own: the first phone of each form the settings go in
    Row::new(
        "features-operator-settings",
        "the operator's settings reach a phone of the tiku and wd2 families by themselves once, and when asked for \
         (operator_settings)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku,wd2",
                "--test",
                "operator_settings",
                "--locked",
            ],
            "the operator's settings no longer come to a new phone, come again at a later start, are lost when the phone \
             is switched off before they arrive, or do not come when they are asked for",
        ),
    ),
    // left-alone for the families with a feature of their own
    Row::new(
        "features-left-alone",
        "each phone of the tiku, wd2 and upp-omap1 families left alone hears the time after the computer slept \
         (left_alone)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "tiku,wd2,upp-omap1",
                "--test",
                "left_alone",
                "--locked",
            ],
            "a phone nobody uses is not told the time after the computer slept: its display's light no longer goes out by \
             itself, its idle screen moves, or it doesn't answer the page or take the time",
        ),
    ),
    // the wd2 family's internet row in its other settings (features-wd2-internet has the first): the content as served,
    // and direct connections off
    Row::new(
        "features-wd2-internet-long",
        "the wd2 family's internet row in its other settings (wd2_internet, the long trials)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_internet",
                "--locked",
                "--",
                "--ignored",
            ],
            "a phone of the wd2 family no longer opens a page of the internet with its content as served or its direct \
             connections off: the gateway did not hand the pages over as the setting says, or they are not on the \
             screen",
        ),
    )
    .of("wd2"),
    // the translator's profile the wd2 family's images bring, made by a session of each finished die; then a new phone's
    // first call with it and without: the same state, most of the call's blocks named (needs the dies in NGFXE_CACHE,
    // which features-wd2-factory makes; it skips, and says so, without them)
    Row::new(
        "features-wd2-profile",
        "the wd2 family's images bring a translator's profile: a new phone's first call finds its blocks named, in the \
         same state as without (wd2_profile)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_profile",
                "--locked",
            ],
            "the factory's session of a wd2 die no longer goes from its start through a call, the profile it leaves is \
             not in its plain form or holds the die's bytes, a new phone with it ends in another state, or its first \
             call still brings blocks nothing named",
        ),
    )
    .of("wd2"),
    // an alarm set in the Clock of each of the wd2 family's phones, its die started again: it rings at its time, the
    // cellular software asleep until then (needs the dies in NGFXE_CACHE, which features-wd2-factory makes; it skips,
    // and says so, without one)
    Row::new(
        "features-wd2-alarm",
        "the wd2 family's alarm rings at its time (wd2_alarm)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_alarm",
                "--locked",
            ],
            "the wd2 family's alarm rang before or after its time, or not at all, or could not be stopped: the phone's \
             clock does not keep the machine's time while its MCU sleeps, or the timer does not wake it",
        ),
    )
    .of("wd2"),
    // the clock of a kept phone of the wd2 family, each one's die started, switched off and started again a day later, and
    // the second session's log replayed (needs the dies in NGFXE_CACHE, which features-wd2-factory makes; each skips, and
    // says so, without its own)
    Row::new(
        "features-wd2-clock",
        "a kept phone's clock of the wd2 family goes on from one session to the next (wd2_clock)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_clock",
                "--locked",
            ],
            "a kept phone of the wd2 family no longer has the right time in its next session, asks for it again, or \
             the session's log does not replay to its end",
        ),
    )
    .of("wd2"),
    // the wd2 family's panel in 12 bits a pixel, by a program made in code on both phones and by the 6600's game Mix Pix
    // (needs the dies in NGFXE_CACHE, which features-wd2-factory makes; it skips, and says so, without them)
    Row::new(
        "features-wd2-panel",
        "a program of the wd2 family that draws in 4,096 colours is on the screen as it draws it (wd2_panel)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_panel",
                "--locked",
            ],
            "the wd2 family's screen no longer shows what a program in 4,096 colours draws, does not change between the \
             two pixel formats, or dropped a part of what the phone sent it",
        ),
    )
    .of("wd2"),
    // the wd2 family's memory card, the first build's die started again with a blank card in its slot: its driver powers
    // and starts the card and reads its first sector through the DMA, writing nothing (needs the die in NGFXE_CACHE, which
    // features-wd2-factory makes; it skips, and says so, without it)
    Row::new(
        "features-wd2-card",
        "the wd2 family starts a memory card and reads it (wd2_card)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_card",
                "--locked",
            ],
            "the wd2 family no longer starts its memory card: the card not started by its driver, no sector read \
             through the DMA, a sector written to a blank card, or the run stopped",
        ),
    )
    .of("wd2"),
    // the wd2 family's own drive, each phone's die started again with the drive used up but for its last blocks: its
    // flash driver erases blocks and uses them again, and the drive stays whole (needs the die in NGFXE_CACHE, which
    // features-wd2-factory makes; it skips, and says so, without it)
    Row::new(
        "features-wd2-flash",
        "the wd2 family uses its drive's flash blocks again (wd2_flash)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_flash",
                "--locked",
            ],
            "the wd2 family's drive does not outlive its blocks' reuse: no block erased, an entry or its data written \
             wrong, the first question not asked, or the run stopped",
        ),
    )
    .of("wd2"),
    // the wd2 family's own files, each phone's die started again with a card in its slot: its File manager copies the card's
    // file into the phone's memory, and the apps' reader gives it from the flash (needs the dies in NGFXE_CACHE, which
    // features-wd2-factory makes; it skips a phone, and says so, without its die)
    Row::new(
        "features-wd2-files",
        "a file the wd2 family's phones copy into their memory is read from their flash (wd2_files)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_files",
                "--locked",
            ],
            "the apps' reader does not give the wd2 family's own files: the drive in the flash not read, a tone of the ROM \
             missing, a system file listed, the copied file not the card's, or the listing lost while the phone writes",
        ),
    )
    .of("wd2"),
    // the wd2 family's microphone, each phone's die started again with a tone in the microphone: the voice recorder
    // records it and plays it back, and a sound cut off in the middle of it ends without a louder rest (needs the dies
    // in NGFXE_CACHE, which features-wd2-factory makes; it skips, and says so, without one)
    Row::new(
        "features-wd2-recorder",
        "the wd2 family's voice recorder records the microphone and plays it back, the same with the speed switches an app \
         sets, and a sound cut off is no louder after its end (wd2_recorder)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_recorder",
                "--locked",
            ],
            "the wd2 family's microphone is no longer recorded: the DSP read no microphone word while the recorder \
             recorded, the playback did not carry the tone, or the run stopped; or the recording or the machine is another \
             with the speed switches on; or a sound's rest is heard louder once the phone has switched its loudspeaker off",
        ),
    )
    .of("wd2"),
    // the wd2 family's camera, each phone's die started again with the module seeing the test card: Camera's viewfinder
    // shows it and a picture taken stands (needs the dies in NGFXE_CACHE, which features-wd2-factory makes; it skips,
    // and says so, without one)
    Row::new(
        "features-wd2-camera",
        "the wd2 family's camera shows its viewfinder and takes a picture (wd2_camera)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_camera",
                "--locked",
            ],
            "the wd2 family's camera no longer shows its picture: no picture came in at the camera port, the \
             viewfinder or the picture taken does not show the test card's bars, or the run stopped",
        ),
    )
    .of("wd2"),
    // the 6600's infrared with a computer in front of it, its die started for the first time: an app and a picture
    // arrive, and the picture goes back (needs the die in NGFXE_CACHE, which features-wd2-factory makes; it skips, and
    // says so, without one)
    Row::new(
        "features-wd2-infrared",
        "a WD2 phone's infrared takes an app and a picture from a computer and sends one back (wd2_infrared)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_infrared",
                "--locked",
            ],
            "files no longer go both ways over a WD2 phone's infrared: the computer did not find the phone or lost it, a \
             file came with another name, length or content, the phone did not install the app or start it, or the run \
             stopped",
        ),
    )
    .of("wd2"),
    // the 6600's and the 7610's Bluetooth with a computer beside them, their dies started for the first time: a picture is
    // refused, then taken, and goes back; a business card is taken and sent on from the contacts (needs the dies in
    // NGFXE_CACHE, which features-wd2-factory makes; it skips a phone, and says so, without its die)
    Row::new(
        "features-wd2-bluetooth",
        "the wd2 family's Bluetooth takes a picture from a computer once its person says yes and sends it back \
         (wd2_bluetooth)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_bluetooth",
                "--locked",
            ],
            "files no longer go both ways over the wd2 family's Bluetooth: something passed while it was off, the \
             computer did not find the phone or the phone the computer, a refused file was taken for sent, a file came \
             with another name, length or content, or the run stopped",
        ),
    )
    .of("wd2"),
    // a call on each WD2 phone, its die started for the first time, with a Bluetooth headset beside it: paired, connected,
    // rung, taken and ended by its button, the far end heard on it (needs the dies in NGFXE_CACHE, which
    // features-wd2-factory makes; it skips a phone, and says so, without its die)
    Row::new(
        "features-wd2-headset",
        "a call on the wd2 family's Bluetooth headset is taken by its button, heard, and ended (wd2_headset)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_headset",
                "--locked",
            ],
            "a call no longer goes to the wd2 family's Bluetooth headset: the phone did not find it, pair with it or open \
             its line, the call did not ring there, its button did not take or end it, the voice link did not come up or \
             nobody was heard on it, a speech frame failed its check, or the run stopped",
        ),
    )
    .of("wd2"),
    // the 7610's USB cable with ngfxe's own PC at its other end: files both ways, a Java app and a Symbian one handed over
    // and installed, the cable pulled out in the middle of a file, the session's log replayed (needs the die in NGFXE_CACHE,
    // which features-wd2-factory makes; it skips, and says so, without it)
    Row::new(
        "features-wd2-usb",
        "a WD2 phone on a USB cable gives and takes files and installs what the PC hands it (wd2_usb)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_usb",
                "--locked",
            ],
            "a WD2 phone no longer serves a PC on its USB cable: a file not written, read back other than it was, \
             an application not asked about or not installed, no service after the cable was out, or the session's \
             log does not replay to its end",
        ),
    )
    .of("wd2"),
    // the 7610 and ngfxe's own PC synchronised over the USB cable: entries both ways, one deleted with the phone's keys,
    // the cable pulled out in the middle, a snapshot there, an empty PC, the session's log replayed (needs the die in
    // NGFXE_CACHE, which features-wd2-factory makes; it skips, and says so, without it)
    Row::new(
        "features-wd2-sync",
        "a WD2 phone and a PC keep the same contacts, calendar and notes (wd2_sync)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_sync",
                "--locked",
            ],
            "a WD2 phone no longer synchronises with a PC: an entry that did not go over, one doubled after the cable \
             was out or from a snapshot, or the session's log does not replay to its end",
        ),
    )
    .of("wd2"),
    // the desktop's core with each phone's die started again: files put on the running phone's memory card and deleted from
    // it, the phone switched off for it and on again; and every file of its drives saved as the die has it; and the 7610
    // started fast beside the same started as ever (needs the dies in NGFXE_CACHE, which features-wd2-factory makes; it skips
    // a phone, and says so, without its die)
    Row::new(
        "features-wd2-app-card",
        "the desktop's core puts files on the wd2 family's memory card, deletes them, saves its drives, and has what the \
         phone sends, and starts one fast (native_files, fast_start)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-app-driver",
                "--features",
                "wd2,native",
                "--test",
                "native_files",
                "--test",
                "fast_start",
                "--locked",
                "--",
                "--ignored",
                "a_running_phones_card_takes_files",
                "every_file_of_a_phones_drives",
                "a_picture_sent_from_the_phone",
                "a_running_phone_takes_files_and_programs",
                "a_running_phone_s_folders_change",
                "a_file_sent_while_the_phone_asks",
                "a_fast_start_changes_nothing",
                "every_sound_of_a_fast_start",
            ],
            "files no longer go on the memory card of a running phone of the wd2 family through the desktop's core: the \
             phone not switched off for it once it had written, not on again after it, or a file added not listed, not \
             read or not deleted, a file of the phone's drives is not saved as its flash image has it, a picture the \
             phone sends over infrared does not come to the page whole, or a WD2 phone takes no file or program over its \
             USB cable, or its folders are not made and deleted over it, or one started fast is another phone after it or \
             does not play its start-up tune whole",
        ),
    )
    .of("wd2"),
    // the 6600 with a computer that has its files, contacts and calendar behind mRouter, its die started for the first
    // time (needs the die in NGFXE_CACHE, which features-wd2-factory makes; it skips, and says so, without one)
    Row::new(
        "features-wd2-mrouter",
        "a computer changes a WD2 phone's own data over infrared, and its files over Bluetooth (wd2_mrouter)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_mrouter",
                "--locked",
            ],
            "a computer no longer gets at a WD2 phone's own data: the phone did not call it or log in, a No on the \
             phone went unnoticed, a file, a contact or a meeting came back as another or was not deleted, or the run \
             stopped",
        ),
    )
    .of("wd2"),
    // a PC's call through the 6600's modem by infrared and through the 7610's by USB, on the network with GPRS, each
    // die started for the first time (needs the dies in NGFXE_CACHE, which features-wd2-factory makes; each skips, and
    // says so, without its own)
    Row::new(
        "features-wd2-modem",
        "a PC dials up through a WD2 phone's infrared and through one's USB cable (wd2_modem)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_modem",
                "--locked",
            ],
            "a WD2 phone no longer connects a PC to the internet: the PC did not find its modem, got no address, the \
             picture came with other octets, or the modem did not hang up",
        ),
    )
    .of("wd2"),
    // the wd2 family's battery with a chosen charge, each phone's die started again (needs the dies in NGFXE_CACHE,
    // which features-wd2-factory makes; each skips, and says so, without its own)
    Row::new(
        "features-wd2-battery",
        "the wd2 family's battery follows its chosen charge, and charges (wd2_battery)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_battery",
                "--locked",
            ],
            "a phone of the wd2 family no longer follows its battery's charge: its bars, its warning, its switching \
             off when it is empty, or its charging to the end",
        ),
    )
    .of("wd2"),
    // the wd2 family's phones off and on again and restarted by their software, each one's die started again (needs the
    // dies in NGFXE_CACHE, which features-wd2-factory makes; each skips, and says so, without its own)
    Row::new(
        "features-wd2-restart",
        "the wd2 family's phones switched off and on again, and restarted by their software (wd2_restart)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_restart",
                "--locked",
                "--",
                "--ignored",
            ],
            "a phone of the wd2 family no longer switches off by its power key and on again with what it kept in its \
             flash, or a restart its software asks for does not come up, or a night off is not counted and slept through, \
             or an alarm does not start it, or a snapshot taken around a fall, or a speed switch off, ends in another \
             state",
        ),
    )
    .of("wd2"),
    // the wd2 family's phones with the full SIM card, each one's die started for the first time (needs the dies in
    // NGFXE_CACHE, which features-wd2-factory makes; each skips, and says so, without its own)
    Row::new(
        "features-wd2-sim",
        "the wd2 family's phones with the full SIM card: its texts, and fixed dialling (wd2_sim)",
        In::Long,
        Run::Feature(
            &[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--features",
                "wd2",
                "--test",
                "wd2_sim",
                "--locked",
                "--",
                "--ignored",
            ],
            "a phone of the wd2 family no longer copies a text from the full SIM card, deletes it there or lists the \
             rest after a restart, or fixed dialling is not switched on with PIN2, lets a number off the card's list \
             be called, or refuses one on it, or is off after a restart",
        ),
    )
    .of("wd2"),
    // the decoder built for AVX2 and for wasm's simd128 (two builds of their own): every decoding equal to the native
    // one
    Row::new(
        "long-sounds-variants",
        "the built-in sounds' decodings in the AVX2 and simd128 builds (sounds_decoders)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["sounds_decoders"],
            args: &["--ignored", "variants_"],
            threads: Threads::One,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ),
    // the long legs: each binary's `--ignored` tests but its speed smokes (run by hand), `NGFXE_JOBS` at a time
    Row::new(
        "long-lle-codecs",
        "the sound's long legs: the codecs' every test sequence on the tested builds, the echo (lle_codecs)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_codecs"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    Row::new(
        "long-lle-shadow",
        "the soaks' long legs: Shadow to 200 s, the batch under Shadow, the calibration pair on the tested builds \
         (lle_shadow)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_shadow"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    Row::new(
        "long-lle-batch",
        "the batch's long leg: the batch exact over three idle band scans (lle_batch)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_batch"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    Row::new(
        "long-lle-interleave",
        "the interleave's long leg: the interleaved batch, the skip and the lead exact to 400 M steps (lle_interleave)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_interleave"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    Row::new(
        "long-lle-rf",
        "the RF front end's long leg: into DSP family A's second band scan (lle_rf)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_rf"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // the 3100's 06.31: its factory die, and that die's store padded by superseded records, each registers on the cell
    Row::new(
        "long-lle-search",
        "the cell search on one build's die and on its stores padded by superseded records (lle_search)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_search"],
            args: &["--ignored"],
            threads: Threads::Quota,
            envs: &[],
            harness: Harness::Mimic,
            needs: Needs::Nothing,
        }),
    ).of("upp"),
    Row::new(
        "long-lle-speech",
        "the sound's speech legs: the voice tag, Shadow, the levels, the timing on DSP family A (lle_speech)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["lle_speech"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    Row::new(
        "long-hle-speech",
        "the long leg: HLE mode's speech server against the DSP's code (hle_speech)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["hle_speech"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    Row::new(
        "long-hle-audio",
        "the long leg: HLE mode's sound against the DSP's on the tested builds (hle_audio)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["hle_audio"],
            args: &["--ignored", "--skip", "speed smoke"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ).on_builds("upp"),
    // the heavy runs (the smoke runs are the fast tier's); NGFXE_DIFF_SCALE multiplies their sizes (default 2: 10⁸
    // compared boundaries)
    Row::new(
        "differential-heavy",
        "the core against the N-version reference: the decode, row, program and mode differentials (c55x_decode, _rows, _sequences, _modes)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-tests",
            tests: &["c55x_decode", "c55x_rows", "c55x_sequences", "c55x_modes"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[Env::OwnOr("NGFXE_DIFF_SCALE", "2")],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    ),
    // the programs of the fast tier's test, none left out
    Row::new(
        "timer-stores-heavy",
        "stores to the wd2 node's timers at any time against the machine's own steps, every program (quiet_timers)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-node-wd2",
            tests: &["quiet_timers"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    )
    .of("wd2"),
    // the ways of the fast tier's tests that run the program again for each place they are set back at, none left out
    Row::new(
        "two-cores-heavy",
        "both DSPs' copies with the A-DSP on a processor core of its own, set back at every place (two_cores)",
        In::Long,
        Run::Trial(Trial {
            package: "ngfxe-node-tiku",
            tests: &["two_cores"],
            args: &["--ignored"],
            threads: Threads::Own,
            envs: &[],
            harness: Harness::Libtest,
            needs: Needs::Nothing,
        }),
    )
    .of("tiku"),
    // what a release's build refuses: counts a busy function has lost since they were made
    Row::new("counts-fit", "counts check --built", In::Long, Run::Check(crate::ship::counts::built)),
    Row::new("fuzz-smoke", "fuzz smoke (cargo-fuzz)", In::Long, Run::Check(crate::linux::fuzz::gate)),
    Row::new(
        "guard-history",
        "guard --history",
        In::Long,
        Run::Check(|root| guard::check_commits(root, true)),
    ),
    // ---- the archive tier: the corpus walks (super::tiers::archive_step) ---------------------------------------
    Row::new("archive", "archive: the corpus walks (every archive-tier trial)", In::Archive, Run::Step(archive_step)),
    // ---- the parity tier (super::ab) ----------------------------------------------------------------------------
    Row::new(
        "parity-tier-ab",
        "parity: A/B, Rust against Rust, the base commit (--long: every leg, the snapshot plans)",
        In::Parity,
        Run::Step(|root| ab_gate(root, true, true)),
    ),
];

#[cfg(test)]
mod tests {
    use super::{Run, STEPS};

    /// Every self-test row of the table passes (`cargo test -p xtask` runs each once, as the fast tier does).
    #[test]
    fn every_self_test_row_passes() {
        let mut n = 0;
        for s in STEPS {
            if let Run::SelfTest(f) = s.run {
                let r = f();
                assert!(r.ok(), "{}: {:#?}", s.key, r.failures);
                n += 1;
            }
        }
        assert!(n >= 16, "{n} self-test rows");
    }
}
