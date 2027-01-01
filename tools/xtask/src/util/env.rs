// SPDX-License-Identifier: MPL-2.0

//! **The gate's environment**: every `NGFXE_*` variable xtask reads or sets for a program it starts, with who reads it,
//! the default and what it does ([`VARS`]); xtask's read sites take the name from here. The data roots and the
//! products' own variables (read by every program through `ngfxe_host::roots`) are the host's table
//! (`ngfxe_host::roots::ENV`); a test's own knob that xtask neither reads nor sets is its crate's.
//!
//! `cargo xtask help` prints both tables under "Environment" ([`help`]); `cargo xtask gen env` writes this one into
//! [`PAGE`]'s generated block (`crate::r#gen::env`; `--check`, the fast tier's step). A test holds every variable xtask's
//! sources name to a row of one table or the other, and every row to a name xtask's sources use.

/// The A/B's cap on the bases it keeps (`crate::parity::ab_cache`).
pub(crate) const AB_CACHE_GB: &str = "NGFXE_AB_CACHE_GB";
/// The apps' end-to-end suites' rows a run lets skip (`validate::runner::skips_judged`).
pub(crate) const ALLOW_SKIPS: &str = "NGFXE_ALLOW_SKIPS";
/// Where the Android app's tools are (`crate::ship::android::setup`).
pub(crate) const ANDROID_HOME: &str = "NGFXE_ANDROID_HOME";
/// The Android app's signing key, a PKCS #12 file in base64 (`crate::ship::android::sign`).
pub(crate) const ANDROID_KEY: &str = "NGFXE_ANDROID_KEY";
/// That key's password.
pub(crate) const ANDROID_KEY_PASSWORD: &str = "NGFXE_ANDROID_KEY_PASSWORD";
/// A buildx builder of one's own for the gateway's image and the local stack.
pub(crate) const DOCKER_BUILDER: &str = "NGFXE_DOCKER_BUILDER";
/// The fuzz smoke's seconds a target.
pub(crate) const FUZZ_SECS: &str = "NGFXE_FUZZ_SECS";
/// The gate's temporary folder (`crate::util::space::gate_tmp`).
pub(crate) const GATE_TMP: &str = "NGFXE_GATE_TMP";
/// The toolchain cargo-fuzz runs on natively.
pub(crate) const FUZZ_TOOLCHAIN: &str = "NGFXE_FUZZ_TOOLCHAIN";
/// The apps' end-to-end suites whatever `gui-path` says (`always`).
pub(crate) const GUI_PATH: &str = "NGFXE_GUI_PATH";
/// A file of further words and patterns `check-citations` refuses.
pub(crate) const IDENTIFIERS: &str = "NGFXE_IDENTIFIERS";
/// A JDK 8's home, for the test MIDlets.
pub(crate) const JDK: &str = "NGFXE_JDK";
/// The default tier's A/B switched off (`0`).
pub(crate) const PARITY_AB: &str = "NGFXE_PARITY_AB";
/// The base a branch's range starts at, for `parity-path`, `gui-path` and the gate's A/B.
pub(crate) const PARITY_BASE: &str = "NGFXE_PARITY_BASE";
/// One more moves file for the gate's A/B.
pub(crate) const PARITY_MOVES: &str = "NGFXE_PARITY_MOVES";
/// The scenario mode of the gate's A/B.
pub(crate) const PARITY_SCENARIO_MODE: &str = "NGFXE_PARITY_SCENARIO_MODE";
/// ProGuard, for the test MIDlets.
pub(crate) const PROGUARD: &str = "NGFXE_PROGUARD";
/// The publishing workflows' signing key (`crate::ship::registry::SECRET`).
pub(crate) const REGISTRY_KEY: &str = "NGFXE_REGISTRY_KEY";
/// No Docker daemon a failure, not a skip.
pub(crate) const REQUIRE_DOCKER: &str = "NGFXE_REQUIRE_DOCKER";
/// The heavy-gate slot's directory (`crate::util::slot`).
pub(crate) const SLOT: &str = "NGFXE_SLOT";
/// The process whose heavy-gate slot a run is within (`crate::util::slot`).
pub(crate) const SLOT_HELD: &str = "NGFXE_SLOT_HELD";
/// `cargo-tauri`, for the desktop programs.
pub(crate) const TAURI_CLI: &str = "NGFXE_TAURI_CLI";
/// wasm-bindgen, for the web build, the bench and the translator's harness.
pub(crate) const WASM_BINDGEN: &str = "NGFXE_WASM_BINDGEN";
/// A named build for the profilers.
pub(crate) const WASM_NAMES: &str = "NGFXE_WASM_NAMES";
/// A pattern wasm-opt does not inline.
pub(crate) const WASM_NOINLINE: &str = "NGFXE_WASM_NOINLINE";
/// wasm-opt, for the web build, the bench and the translator's harness.
pub(crate) const WASM_OPT: &str = "NGFXE_WASM_OPT";

/// One variable of the table.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Var {
    /// Its name.
    pub(crate) name: &'static str,
    /// Who reads it: xtask's commands, or the program xtask sets it for.
    pub(crate) read_by: &'static str,
    /// What of xtask's sets it for that program (empty: xtask reads it, and the person running it sets it).
    pub(crate) set_by: &'static str,
    /// What holds while it is unset (or empty).
    pub(crate) unset: &'static str,
    /// What it says.
    pub(crate) says: &'static str,
}

/// A variable xtask reads.
const fn v(name: &'static str, read_by: &'static str, unset: &'static str, says: &'static str) -> Var {
    Var {
        name,
        read_by,
        set_by: "",
        unset,
        says,
    }
}

/// A variable xtask sets (`set_by`) for the program that reads it.
const fn s(
    name: &'static str,
    read_by: &'static str,
    set_by: &'static str,
    unset: &'static str,
    says: &'static str,
) -> Var {
    Var {
        name,
        read_by,
        set_by,
        unset,
        says,
    }
}

/// The table: first what xtask reads ([`v`], and the slot's mark, which xtask alone sets), then what it sets for the
/// programs it starts ([`s`]).
pub(crate) const VARS: [Var; 65] = [
    // ---- read by xtask
    v(
        AB_CACHE_GB,
        "xtask: parity ab",
        "12",
        "the cap on the bases the A/B keeps (`<cache>/ab`), in gigabytes",
    ),
    v(
        ALLOW_SKIPS,
        "xtask: validate",
        "none: a row of the apps' end-to-end suites that skips loudly fails its step, and any other step with a \
         skip counts as skipped",
        "the rows allowed to skip, each by its full name (`<binary>::<test>`, separated by commas or spaces; no wildcard)",
    ),
    v(
        ANDROID_HOME,
        "xtask: android",
        "`<target>/xtask-tools/android/`",
        "the folder the Android app's tools are unpacked in (`android setup`; about 4 GB)",
    ),
    v(
        ANDROID_KEY,
        "xtask: android sign",
        "the command refuses and signs nothing",
        "the Android app's signing key, a PKCS #12 file in base64: a secret of the release workflow's environment \
         `android`, never a flag, never printed",
    ),
    v(
        ANDROID_KEY_PASSWORD,
        "xtask: android sign",
        "the command refuses and signs nothing",
        "that key's password, kept and handed over the same way",
    ),
    v(
        DOCKER_BUILDER,
        "xtask: gateway image, app local-trial",
        "docker's own builder",
        "a buildx builder of one's own (`--builder` wins)",
    ),
    v(
        FUZZ_SECS,
        "xtask: fuzz",
        "30",
        "each cargo-fuzz target's seconds (`--secs` wins)",
    ),
    v(
        FUZZ_TOOLCHAIN,
        "xtask: fuzz",
        "nightly",
        "the toolchain cargo-fuzz runs on natively",
    ),
    v(
        GATE_TMP,
        "xtask: validate",
        "beside the target directory (`<target>-tmp`), or `tmp` in it where it is in the checkout",
        "the temporary folder of every program validate starts (`TMP`, `TEMP`, `TMPDIR`, `NGFXE_TEST_TMP`)",
    ),
    v(
        GUI_PATH,
        "xtask: validate",
        "the apps' end-to-end suites run where `gui-path` says the branch touches what they test",
        "`always`: they run whatever it says",
    ),
    v(
        IDENTIFIERS,
        "xtask: check-citations",
        "none: the check's own kinds alone, and its note says so",
        "a file of further words and patterns `check-citations` refuses, kept outside the repository: one a line, a \
         literal or `re:` and a regular expression; a file it names that cannot be read fails the check",
    ),
    v(
        JDK,
        "xtask: midlets, validate",
        "a JDK unpacked under `<target>/xtask-tools/`, else `javac` on the path; with no JDK 8, the gate's `midlets` \
         step skips loudly (a failure in the firmware profile)",
        "a JDK 8's home, for the test MIDlets",
    ),
    v(
        PARITY_AB,
        "xtask: validate",
        "the default tier's A/B runs where the branch touches the parity path",
        "`0`: the A/B step is off, whatever the profile",
    ),
    v(
        PARITY_BASE,
        "xtask: parity-path, gui-path, validate",
        "the merge base with main",
        "the base the branch's range starts at",
    ),
    v(
        PARITY_MOVES,
        "xtask: validate",
        "the moves files the branch adds alone",
        "one more moves file the gate's A/B takes",
    ),
    v(
        PARITY_SCENARIO_MODE,
        "xtask: validate",
        "the A/B's own",
        "the gate's A/B's `--scenario-mode` (`record` when a move re-pins checkpoints)",
    ),
    v(
        PROGUARD,
        "xtask: midlets, validate",
        "ProGuard unpacked under `<target>/xtask-tools/`; without it, the gate's `midlets` step skips loudly (a failure \
         in the firmware profile)",
        "ProGuard (its folder or its jar), for the test MIDlets",
    ),
    v(
        REGISTRY_KEY,
        "xtask: images catalogue, release update-manifest",
        "the command refuses and writes no signed index or manifest",
        "the publishing workflows' signing key: a workflow secret, never a flag, never printed",
    ),
    v(
        REQUIRE_DOCKER,
        "xtask: docker, fuzz, phonetools",
        "no answering Docker daemon is a loud skip",
        "set: it is a failure",
    ),
    v(
        SLOT,
        "xtask: the heavy-gate slot",
        "the user's cache directory's `slot/`",
        "the heavy-gate slot's directory",
    ),
    // read by xtask, and set by xtask alone: a person never sets it
    s(
        SLOT_HELD,
        "xtask: the heavy-gate slot",
        "the slot's holder, for every program it starts",
        "a run that takes the slot waits in line",
        "the process whose slot a run is within",
    ),
    v(
        TAURI_CLI,
        "xtask: desktop",
        "the target directory's tools, `PATH`, or installed on demand",
        "cargo-tauri",
    ),
    v(
        WASM_BINDGEN,
        "xtask: web, bench, xlat-web",
        "the target directory's tools, `PATH`, or installed on demand",
        "wasm-bindgen, at the pinned version",
    ),
    v(
        WASM_OPT,
        "xtask: web, bench, xlat-web",
        "a binaryen release under `<target>/xtask-tools/`, else `PATH`",
        "wasm-opt",
    ),
    v(
        WASM_NAMES,
        "xtask: web",
        "a release's build",
        "`1`: a named build for the profilers, the functions' names kept",
    ),
    v(
        WASM_NOINLINE,
        "xtask: web",
        "none",
        "a pattern wasm-opt does not inline (`--no-inline=PATTERN`)",
    ),
    // ---- set by xtask for a program it starts
    s(
        "NGFXE_UI_THEMES",
        "the app's and the studio's Vite builds",
        "`web build`",
        "the default theme alone",
        "the UI themes built beside each page, from `--themes`, whatever the shell has",
    ),
    s(
        "NGFXE_UI_DIAG",
        "the app's Vite build",
        "`web build`",
        "the shape's own (the collector in the development shape alone)",
        "`on`: the diagnostics collector beside the app's page in any shape, from `--diag`, whatever the shell has",
    ),
    s(
        "NGFXE_UI_SKINS",
        "the app's Vite build",
        "`web build`",
        "a page that asks its skins' files without a sum",
        "the folder of the skin packages laid beside the page, whose sums it asks their files with",
    ),
    s(
        "NGFXE_FOR_OTHERS",
        "ngfxe-host, at build time",
        "the builds for others",
        "the repository's path is built in",
        "set: a program built for others, which bakes no repository path in",
    ),
    s(
        "NGFXE_DESKTOP_APP",
        "the desktop programs' build scripts",
        "`desktop` and the gate's desktop builds",
        "the build fails",
        "the page's folder the program embeds",
    ),
    s(
        "NGFXE_RELEASE",
        "ngfxe-update, at build time",
        "`desktop --version`, `android build --version`",
        "a developer's build, which never updates itself",
        "the release's version the program knows itself by",
    ),
    s(
        "NGFXE_COUNTS_APART",
        "xtask, started as the compiler's wrapper",
        "the builds laid out by the counts",
        "xtask is itself",
        "the folder where each crate's functions are kept whose counts do not fit",
    ),
    s(
        "NGFXE_TEST_TIME_SCALE",
        "the xlat-web browser trials (their own wait, the driver's slack)",
        "npm check, from the host's load",
        "1: their own timers",
        "how many times longer the web tests' own timers run on a host other runs load: 7.5 where a thread gets less \
         than 0.95 of a core there",
    ),
    s(
        "NGFXE_TEST_TMP",
        "the end-to-end suites' and the web tests' scripts",
        "validate: its temporary folder",
        "the system's temporary folder",
        "where the scripts make their downloads, browser profiles and scratch files",
    ),
    s(
        "NGFXE_BUILDS",
        "ngfxe-tests' per-build trials",
        "validate",
        "every build",
        "the builds the per-build trial rows run on (`validate --builds`)",
    ),
    s(
        "NGFXE_GOLDEN_TRIALS",
        "ngfxe-tests' golden_trials",
        "its step",
        "its trials ignored",
        "set: the golden trials run",
    ),
    s(
        "NGFXE_XLAT_LOCKSTEP",
        "ngfxe-tests' xlat_lockstep",
        "its step",
        "its trials ignored",
        "set: the translator's lockstep trials run",
    ),
    s(
        "NGFXE_SNAPSHOT_PLANS",
        "ngfxe-tests' snapshot_plans",
        "its step",
        "its trials ignored",
        "set: the snapshot plans run",
    ),
    s(
        "NGFXE_POC_LINK",
        "ngfxe-tests' poc_link",
        "its step",
        "its trials ignored",
        "set: the PoC link's trials run",
    ),
    s(
        "NGFXE_AUDIT_STEPS",
        "ngfxe-tests' audit_boots",
        "its step: 400M",
        "5 M",
        "the sampled audit's steps of the boot",
    ),
    s(
        "NGFXE_AUDIT_FULL_STEPS",
        "ngfxe-tests' audit_boots",
        "its step: 20M",
        "500 k",
        "the full audit's steps",
    ),
    s(
        "NGFXE_BB5_FULL",
        "ngfxe-tests' bb5_corpus",
        "the archive tier",
        "its whole-collection trials ignored",
        "set: they walk the whole BB5 collection",
    ),
    s(
        "NGFXE_SINGLESTEP_MAX",
        "ngfxe-testkit's SingleStepTests reader",
        "the long tier: 0",
        "2,000 vectors a file",
        "the vectors a trial runs from each file, `0` all of them",
    ),
    s(
        "NGFXE_DIFF_SCALE",
        "ngfxe-c55x-kit's differential",
        "its step: 2, unless the shell sets it",
        "1",
        "the heavy runs' multiplier",
    ),
    s(
        "NGFXE_WEB_DIST",
        "ngfxe-tests' web trials",
        "their steps",
        "the trial's own build",
        "the web build's folder the trial serves",
    ),
    s(
        "NGFXE_GATEWAY_EXE",
        "ngfxe-tests' web_app",
        "its step",
        "the trial builds it",
        "the gateway the step built",
    ),
    s(
        "NGFXE_SAME_CLI",
        "ngfxe-bench's same",
        "its step",
        "the trial fails without it",
        "the ngfxe (with tiku) the step built, whose runs the bench's must equal",
    ),
    s(
        "NGFXE_DESKTOP_EXE",
        "ngfxe-tests' desktop_app",
        "its step",
        "the trial builds it",
        "the desktop app the step built",
    ),
    s(
        "NGFXE_STUDIO_EXE",
        "ngfxe-tests' desktop_studio",
        "its step",
        "the trial builds it",
        "the firmware studio the step built",
    ),
    s(
        "NGFXE_UPDATE_ZIPS",
        "ngfxe-tests' desktop_update",
        "its step",
        "the trial skips",
        "the desktop app's portable zips of two releases the step built, `OLD.zip,NEW.zip`, each named by its version",
    ),
    s(
        "NGFXE_LINK_EXE",
        "ngfxe-tests' host-link trials",
        "`phonetools`: the release build, or `--exe`'s",
        "the trial's own binary as `ngfxe`",
        "the `ngfxe` the trials run as the phone",
    ),
    s(
        "NGFXE_LINK_BUILDS",
        "ngfxe-tests' host-link trials",
        "`phonetools`: `--build`'s, removed without it",
        "every tested build",
        "the builds they run on, a comma list",
    ),
    s(
        "NGFXE_LINK_KEEP",
        "ngfxe-tests' host-link trials",
        "`phonetools`: `--keep`'s, removed without it",
        "each run's files removed",
        "the folder each run's files are kept in (the phone's log, a tool's transcript)",
    ),
    s(
        "NGFXE_S3_TRIAL",
        "ngfxe-images-publish's objects and ngfxe-cli's publish_s3 tests",
        "`images s3-trial`",
        "their trials skipped",
        "the S3 stand-in's URL",
    ),
    s(
        "NGFXE_S3_TRIAL_KEY",
        "ngfxe-images-publish's objects and ngfxe-cli's publish_s3 tests",
        "`images s3-trial`",
        "their trials skipped",
        "the stand-in's access key, made for the run",
    ),
    s(
        "NGFXE_S3_TRIAL_SECRET",
        "ngfxe-images-publish's objects and ngfxe-cli's publish_s3 tests",
        "`images s3-trial`",
        "their trials skipped",
        "the stand-in's secret key, made for the run",
    ),
    s(
        "NGFXE_CENSUS_LIBRARY",
        "ngfxe-fw-census' kb_tables pair",
        "`gen census --library`",
        "every library's shard",
        "the one library's shard written or checked",
    ),
    s(
        "NGFXE_PORT",
        "deploy/local's compose file",
        "`app local-trial`",
        "8433",
        "the local stack's site port",
    ),
    s(
        "NGFXE_GW_PORT",
        "deploy/local's compose file",
        "`app local-trial`",
        "8434",
        "the local stack's gateway port",
    ),
    s(
        "NGFXE_IMAGES_DIR",
        "deploy/local's compose file",
        "`app local-trial`",
        "../ngfxe-images beside the checkout",
        "the published images folder the local stack serves",
    ),
    s(
        "NGFXE_GW_ENV",
        "the gateway, in its containers",
        "`gateway image`'s tests",
        "the gateway's own",
        "its environment (`local`, `prod`)",
    ),
    s(
        "NGFXE_GW_ORIGIN",
        "the gateway, in its containers",
        "`gateway image`'s tests",
        "the gateway's own",
        "the origin it answers",
    ),
    s(
        "NGFXE_GW_INTERNET",
        "the gateway, in its containers",
        "`gateway image`'s tests, `app local-trial`",
        "the gateway's own",
        "its internet: a canned folder (`canned:/…`) in the trials",
    ),
    s(
        "NGFXE_STORE_KEYS",
        "the app Worker's tests (`deploy/workers/app/worker.test.mjs`)",
        "`deploy check`",
        "their test of the files' bucket's keys skipped",
        "the files' bucket's keys as the publisher names them, each with the path the app asks it by",
    ),
];

/// The page that holds the table.
pub(crate) const PAGE: &str = "docs/reference/environment.md";

/// A Markdown table cell: its `|` escaped.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

/// The table as the page's block holds it.
pub(crate) fn markdown() -> String {
    let mut out = String::from("| Variable | Read by | Set by | Unset | What it says |\n|---|---|---|---|---|\n");
    for x in &VARS {
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            x.name,
            cell(x.read_by),
            if x.set_by.is_empty() {
                "—".to_owned()
            } else {
                cell(x.set_by)
            },
            cell(x.unset),
            cell(x.says)
        ));
    }
    out
}

/// `text` from column `indent` on, folded at `width` columns, its first line behind `head` (padded to `indent`).
fn fold(head: &str, text: &str, indent: usize, width: usize) -> String {
    let mut lines = vec![format!("{head:<indent$}")];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("a line");
        let used = line.chars().count();
        if used > indent && used + 1 + word.chars().count() > width {
            lines.push(format!("{:indent$}{word}", ""));
        } else {
            if used > indent {
                line.push(' ');
            } else {
                // the head may be longer than the indent: one space after it
                if used > 0 && !line.ends_with(' ') {
                    line.push(' ');
                }
            }
            line.push_str(word);
        }
    }
    lines.join("\n")
}

/// `cargo xtask help`'s "Environment": this table, then the host's.
pub(crate) fn help() -> String {
    let mut out = String::from(
        "Environment (each NGFXE_* variable xtask reads, or sets for what it starts; docs/reference/environment.md)\n",
    );
    for x in &VARS {
        let text = if x.set_by.is_empty() {
            format!("{} (unset: {}; read by {})", x.says, x.unset, x.read_by)
        } else {
            format!(
                "{} (unset: {}; read by {}, set by {})",
                x.says, x.unset, x.read_by, x.set_by
            )
        };
        out.push_str(&fold(&format!("  {}", x.name), &text, 31, 120));
        out.push('\n');
    }
    out.push_str(
        "\nThe host's (ngfxe_host::roots::ENV: the data roots and the products' own, every program's; \
         docs/guide/running-ngfxe.md)\n",
    );
    for x in &ngfxe_host::roots::ENV {
        // the host words its defaults as what holds when unset (`unset`, `unset: …`, or the value)
        let unset = x.default.strip_prefix("unset: ").unwrap_or(x.default);
        let text = if unset == "unset" {
            x.meaning.to_owned()
        } else {
            format!("{} (unset: {unset})", x.meaning)
        };
        out.push_str(&fold(&format!("  {}", x.canonical), &text, 31, 120));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{VARS, fold, help, markdown};

    /// Names that look like variables in xtask's sources but are no variable xtask reads or sets: why each is not a row.
    const NOT_VARIABLES: [(&str, &str); 1] = [(
        "NGFXE_GW_GATE",
        "the gateway's own variable, in the refusal `gateway image`'s test reads when it leaves it unset",
    )];

    /// xtask's sources, `env.rs` and the deploy lint apart (it names the workflows' secrets and the chart's values, no
    /// variable of xtask's): each file's text.
    fn sources() -> Vec<(String, String)> {
        let src = crate::util::tree::repo_root().join("tools").join("xtask").join("src");
        let (mut todo, mut out) = (vec![src.clone()], Vec::new());
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path
                    .strip_prefix(&src)
                    .unwrap()
                    .display()
                    .to_string()
                    .replace('\\', "/");
                if path.is_dir() {
                    todo.push(path);
                } else if name.ends_with(".rs") && name != "util/env.rs" && name != "ship/deploy/lint.rs" {
                    out.push((name, std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        out
    }

    /// Every variable xtask's sources name as a string of its own (`"NGFXE_…"`) is a row of this table or of the
    /// host's, or is no variable (and says why); every row is named or its constant used somewhere in them.
    #[test]
    fn the_table_is_every_variable_xtask_reads_or_sets() {
        let files = sources();
        assert!(files.len() > 60, "xtask's sources were read: {}", files.len());
        let rows: BTreeSet<&str> = VARS.iter().map(|x| x.name).collect();
        assert_eq!(rows.len(), VARS.len(), "a row a variable");
        let host: BTreeSet<&str> = ngfxe_host::roots::ENV.iter().map(|x| x.canonical).collect();
        assert!(rows.is_disjoint(&host), "the host's rows are the host's");
        let not: BTreeSet<&str> = NOT_VARIABLES.iter().map(|(n, _)| *n).collect();
        let re = regex::Regex::new(r#""(NGFXE_[A-Z0-9_]+)""#).unwrap();
        let mut unlisted = Vec::new();
        for (name, text) in &files {
            for c in re.captures_iter(text) {
                let var = &c[1];
                if !rows.contains(var) && !host.contains(var) && !not.contains(var) {
                    unlisted.push(format!("{name}: {var}"));
                }
            }
        }
        assert!(unlisted.is_empty(), "named in xtask and in neither table: {unlisted:?}");
        let used = |var: &str| {
            let constant = format!("env::{}", var.trim_start_matches("NGFXE_"));
            files.iter().any(|(_, t)| {
                t.contains(var)
                    || t.match_indices(&constant)
                        .any(|(at, m)| !t[at + m.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
            })
        };
        let stale: Vec<&str> = VARS.iter().map(|x| x.name).filter(|v| !used(v)).collect();
        assert!(stale.is_empty(), "rows xtask no longer reads or sets: {stale:?}");
    }

    /// The help folds each row at 120 columns under its name, and the page's block is a table of a row a variable.
    #[test]
    fn the_table_is_printed_and_written() {
        assert_eq!(
            fold("  NGFXE_X", "a b c", 12, 120),
            format!("  NGFXE_X{}a b c", " ".repeat(3))
        );
        assert_eq!(
            fold("  N", "aaaa bbbb cccc", 6, 14),
            "  N   aaaa\n      bbbb\n      cccc"
        );
        assert_eq!(
            fold("  A_NAME_LONGER_THAN_IT", "x", 6, 40),
            "  A_NAME_LONGER_THAN_IT x",
            "a long head, one space"
        );
        let h = help();
        assert!(h.lines().all(|l| l.chars().count() <= 120 || !l.contains(' ')), "{h}");
        assert!(h.contains("  NGFXE_SLOT  ") && h.contains("  NGFXE_CORPUS "), "{h}");
        let md = markdown();
        assert_eq!(md.lines().count(), VARS.len() + 2);
        assert!(
            md.contains("| `NGFXE_SLOT_HELD` | xtask: the heavy-gate slot |"),
            "{md}"
        );
    }
}
