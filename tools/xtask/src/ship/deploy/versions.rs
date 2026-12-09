// SPDX-License-Identifier: MPL-2.0

//! **The pins**: `deploy/tools.toml` read, and **the version-age rule** — every release the check rests on is at least
//! [`MIN_AGE_DAYS`] days old on the day of the check, or names the day its first use waits for (`usable_from`, itself
//! at least that old by then). A tool is pinned for both platforms by its SHA-256. Beside them, the pins other files
//! spell out and xtask's tests hold them to: binaryen's release ([`Binaryen`]) and the gate's own tools ([`GATE`]).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use ngfxe_host::clock::{self, days_from_civil};
use serde::Deserialize;

use crate::util::report::Report;

/// How old a release must be before anything here rests on it (the rule for every pin).
pub(crate) const MIN_AGE_DAYS: i64 = 7;

/// The file, from the repository's root.
pub(crate) const FILE: &str = "deploy/tools.toml";

/// `deploy/tools.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Versions {
    /// The Kubernetes the chart is rendered and checked for.
    pub(crate) kubernetes: Pin,
    /// The tools the check runs.
    pub(crate) tools: BTreeMap<String, Tool>,
    /// Where kubeconform reads its schemas.
    pub(crate) schemas: Schemas,
    /// The web build's binaryen.
    pub(crate) binaryen: Binaryen,
    /// The gate's tools: each crate's version (`cargo install --locked <crate>@<version>`), [`GATE`]'s crates.
    pub(crate) gate: BTreeMap<String, String>,
}

/// binaryen's release, which the web modules' size budgets were measured with: its tag and its Linux release files'
/// SHA-256s (`binaryen-<version>-<arch>-linux.tar.gz`), which the web-tools action and the local stack's image check,
/// and wasm-opt's own, which the web build holds the program it finds to.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binaryen {
    /// The release's tag (`version_133`).
    pub(crate) version: String,
    #[serde(rename = "linux-x86_64")]
    pub(crate) linux_x86_64: String,
    #[serde(rename = "linux-aarch64")]
    pub(crate) linux_aarch64: String,
    /// wasm-opt itself in each platform's release file.
    #[serde(rename = "wasm-opt")]
    pub(crate) wasm_opt: WasmOptPins,
}

/// wasm-opt's own SHA-256 in each platform's release file of [`Binaryen`]'s release (`bin/wasm-opt`, Windows'
/// `bin/wasm-opt.exe`): `ship::web::wasm_build` holds the program it finds to this platform's.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WasmOptPins {
    #[serde(rename = "windows-x86_64")]
    pub(crate) windows_x86_64: String,
    #[serde(rename = "linux-x86_64")]
    pub(crate) linux_x86_64: String,
    #[serde(rename = "linux-aarch64")]
    pub(crate) linux_aarch64: String,
}

impl WasmOptPins {
    /// Every pin, by its platform's name.
    pub(crate) fn all(&self) -> [(&'static str, &str); 3] {
        [
            ("windows-x86_64", &self.windows_x86_64),
            ("linux-x86_64", &self.linux_x86_64),
            ("linux-aarch64", &self.linux_aarch64),
        ]
    }

    /// This machine's platform and its pin; `None` where binaryen's release is not pinned (another OS or CPU).
    pub(crate) fn here(&self) -> Option<(&'static str, &str)> {
        let here = if cfg!(all(windows, target_arch = "x86_64")) {
            "windows-x86_64"
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            "linux-x86_64"
        } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            "linux-aarch64"
        } else {
            return None;
        };
        self.all().into_iter().find(|(p, _)| *p == here)
    }
}

/// The gate's tools: each program and the crate it is installed from (the key of `[gate]`).
pub(crate) const GATE: [(&str, &str); 4] = [
    ("cargo-nextest", "cargo-nextest"),
    ("cargo-deny", "cargo-deny"),
    ("typos", "typos-cli"),
    ("taplo", "taplo-cli"),
];

/// A release the check rests on.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pin {
    pub(crate) version: String,
    pub(crate) released: toml::value::Datetime,
    #[serde(default)]
    pub(crate) usable_from: Option<toml::value::Datetime>,
    /// Why this one (for the file's reader).
    #[serde(default)]
    #[expect(dead_code, reason = "read by serde alone: deny_unknown_fields needs the key")]
    pub(crate) why: Option<String>,
}

/// A tool, for each platform.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tool {
    pub(crate) version: String,
    pub(crate) released: toml::value::Datetime,
    /// Why this one (for the file's reader).
    #[serde(default)]
    #[expect(dead_code, reason = "read by serde alone: deny_unknown_fields needs the key")]
    pub(crate) why: Option<String>,
    #[serde(rename = "windows-amd64")]
    pub(crate) windows_amd64: Asset,
    #[serde(rename = "linux-amd64")]
    pub(crate) linux_amd64: Asset,
}

/// A tool's download for one platform: the file itself, or the member of an archive (`.zip`, `.tar.gz`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Asset {
    pub(crate) url: String,
    pub(crate) sha256: String,
    #[serde(default)]
    pub(crate) member: Option<String>,
}

/// kubeconform's schema location, at a fixed commit.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Schemas {
    pub(crate) kubernetes: String,
    /// The day the commit was read (for the file's reader: a schema is no release, so no age rule).
    #[expect(dead_code, reason = "read by serde alone: deny_unknown_fields needs the key")]
    pub(crate) committed: toml::value::Datetime,
}

impl Tool {
    /// This machine's download.
    pub(crate) fn here(&self) -> Result<&Asset> {
        if cfg!(all(windows, target_arch = "x86_64")) {
            Ok(&self.windows_amd64)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Ok(&self.linux_amd64)
        } else {
            bail!("deploy's tools are pinned for Windows and Linux on x86-64 alone")
        }
    }
}

impl Versions {
    /// The repository's file.
    pub(crate) fn read(root: &Path) -> Result<Versions> {
        let path = root.join(FILE);
        let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        Versions::parse(&text)
    }

    /// The file's text.
    pub(crate) fn parse(text: &str) -> Result<Versions> {
        toml::from_str(text).with_context(|| format!("{FILE}: not the pins' form"))
    }

    /// The Kubernetes version without its `v`.
    pub(crate) fn kubernetes(&self) -> &str {
        self.kubernetes.version.trim_start_matches('v')
    }

    /// The version-age rule and the pins' form, on `today` (days since 1970-01-01).
    pub(crate) fn check(&self, today: i64) -> Report {
        let mut r = Report::new("deploy check: the pins");
        let k = &self.kubernetes;
        aged(
            &mut r,
            today,
            &format!("kubernetes {}", k.version),
            &k.released,
            k.usable_from.as_ref(),
        );
        for (name, t) in &self.tools {
            aged(&mut r, today, &format!("tools.{name} {}", t.version), &t.released, None);
            for (platform, a) in [("windows-amd64", &t.windows_amd64), ("linux-amd64", &t.linux_amd64)] {
                if !is_sha256(&a.sha256) {
                    r.fail(format!("{FILE}: tools.{name}.{platform}: sha256 is not 64 hex digits"));
                }
                if !a.url.starts_with("https://") {
                    r.fail(format!("{FILE}: tools.{name}.{platform}: not an https:// download"));
                }
                let archive = a.url.ends_with(".zip") || a.url.ends_with(".tar.gz");
                if archive != a.member.is_some() {
                    r.fail(format!(
                        "{FILE}: tools.{name}.{platform}: an archive names its member, and a file names none"
                    ));
                }
            }
        }
        let tag = self.binaryen.version.strip_prefix("version_");
        if !tag.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            r.fail(format!(
                "{FILE}: binaryen.version `{}` is not a release's tag (version_N)",
                self.binaryen.version
            ));
        }
        for (arch, sum) in [
            ("linux-x86_64", &self.binaryen.linux_x86_64),
            ("linux-aarch64", &self.binaryen.linux_aarch64),
        ] {
            if !is_sha256(sum) {
                r.fail(format!("{FILE}: binaryen.{arch} is not 64 hex digits"));
            }
        }
        for (platform, sum) in self.binaryen.wasm_opt.all() {
            if !is_sha256(sum) {
                r.fail(format!("{FILE}: binaryen.wasm-opt.{platform} is not 64 hex digits"));
            }
        }
        let crates: Vec<&str> = self.gate.keys().map(String::as_str).collect();
        let mut named: Vec<&str> = GATE.iter().map(|(_, c)| *c).collect();
        named.sort_unstable();
        if crates != named {
            r.fail(format!(
                "{FILE}: [gate] names {crates:?}, the gate's tools are {named:?}"
            ));
        }
        r.note(format!(
            "Kubernetes and {} tools: each at least {MIN_AGE_DAYS} days old or waiting for its day",
            self.tools.len()
        ));
        r
    }
}

/// The version-age rule for one release.
fn aged(
    r: &mut Report,
    today: i64,
    name: &str,
    released: &toml::value::Datetime,
    usable: Option<&toml::value::Datetime>,
) {
    let Some(day) = days(released) else {
        r.fail(format!("{FILE}: {name}: `released` is no date"));
        return;
    };
    let old = today - day;
    if old >= MIN_AGE_DAYS {
        return;
    }
    match usable.and_then(days) {
        Some(from) if from >= day + MIN_AGE_DAYS => {
            if today < from {
                r.note(format!(
                    "{name}: released {old} days ago; its first use waits for {} (usable_from)",
                    crate::util::time::date_text(from)
                ));
            }
        }
        Some(_) => r.fail(format!(
            "{FILE}: {name}: usable_from is less than {MIN_AGE_DAYS} days after its release"
        )),
        None => r.fail(format!(
            "{FILE}: {name} was released {old} day(s) ago, under the {MIN_AGE_DAYS} days every pin waits (or name \
             the day its first use waits for: usable_from)"
        )),
    }
}

/// Whether `s` is 64 lower-case hex digits.
pub(crate) fn is_sha256(s: &str) -> bool {
    ngfxe_digest::is_lower_hex(s, 64)
}

/// A TOML date's days since 1970-01-01.
pub(crate) fn days(d: &toml::value::Datetime) -> Option<i64> {
    let date = d.date?;
    Some(days_from_civil(
        i64::from(date.year),
        u32::from(date.month),
        u32::from(date.day),
    ))
}

/// Today, in days since 1970-01-01 (UTC; 0 while the clock reads before 1970).
pub(crate) fn today() -> i64 {
    clock::unix_now().map_or(0, |s| i64::try_from(s / 86_400).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_counts_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 10, 29) - days_from_civil(2026, 10, 15), 14);
    }

    #[test]
    fn the_age_rule_holds_the_pins() {
        let text = |released: &str, usable: &str| {
            let sum = "0".repeat(64);
            format!(
                "[kubernetes]\nversion = \"v1\"\nreleased = {released}\n{usable}\n[tools]\n\
                 [schemas]\nkubernetes = \"k\"\ncommitted = 2026-10-25\n\
                 [binaryen]\nversion = \"version_1\"\nlinux-x86_64 = \"{sum}\"\nlinux-aarch64 = \"{sum}\"\n\
                 [binaryen.wasm-opt]\nwindows-x86_64 = \"{sum}\"\nlinux-x86_64 = \"{sum}\"\nlinux-aarch64 = \"{sum}\"\n\
                 [gate]\ncargo-nextest = \"1\"\ncargo-deny = \"1\"\ntypos-cli = \"1\"\ntaplo-cli = \"1\"\n"
            )
        };
        let today = days_from_civil(2026, 10, 26);
        let ok = Versions::parse(&text("2026-09-29", "")).unwrap().check(today);
        assert!(ok.ok(), "{:?}", ok.failures);
        let week = Versions::parse(&text("2026-10-15", "")).unwrap().check(today);
        assert!(week.ok(), "eleven days old: {:?}", week.failures);
        let young = Versions::parse(&text("2026-10-22", "")).unwrap().check(today);
        assert!(!young.ok(), "four days old");
        let waits = Versions::parse(&text("2026-10-22", "usable_from = 2026-10-29"))
            .unwrap()
            .check(today);
        assert!(waits.ok(), "{:?}", waits.failures);
        let short = Versions::parse(&text("2026-10-22", "usable_from = 2026-10-27"))
            .unwrap()
            .check(today);
        assert!(!short.ok(), "usable from before a week");
        // wasm-opt's own pins: each 64 hex digits, each platform named, none other
        let odd = text("2026-09-29", "").replacen(
            &format!("windows-x86_64 = \"{}\"", "0".repeat(64)),
            "windows-x86_64 = \"0\"",
            1,
        );
        let r = Versions::parse(&odd).unwrap().check(today);
        assert!(
            r.failures
                .iter()
                .any(|f| f.contains("binaryen.wasm-opt.windows-x86_64")),
            "{:?}",
            r.failures
        );
        let more = text("2026-09-29", "").replace(
            "[binaryen.wasm-opt]\n",
            &format!("[binaryen.wasm-opt]\nmacos-arm64 = \"{}\"\n", "0".repeat(64)),
        );
        assert!(
            Versions::parse(&more).is_err(),
            "a platform the web build does not read"
        );
        let none = text("2026-09-29", "").replace(
            &format!(
                "[binaryen.wasm-opt]\nwindows-x86_64 = \"{0}\"\nlinux-x86_64 = \"{0}\"\nlinux-aarch64 = \"{0}\"\n",
                "0".repeat(64)
            ),
            "",
        );
        assert!(Versions::parse(&none).is_err(), "no pin of wasm-opt itself");
    }

    #[test]
    fn the_pins_of_the_repository_read_and_hold() {
        let v = Versions::read(&crate::util::tree::repo_root()).unwrap();
        assert!(v.kubernetes.version.starts_with('v'));
        for t in ["helm", "kubeconform", "actionlint", "shellcheck"] {
            assert!(v.tools.contains_key(t), "{t}");
        }
        // the rule on the day the pins were read (2026-10-27)
        let r = v.check(days_from_civil(2026, 10, 27));
        assert!(r.ok(), "{:?}", r.failures);
    }

    /// The workflows' files and their own actions', each read whole.
    fn workflow_files(root: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (dir, file) in [(".github/workflows", None), (".github/actions", Some("action.yml"))] {
            let mut paths: Vec<_> = std::fs::read_dir(root.join(dir))
                .unwrap()
                .filter_map(|e| e.ok().map(|e| e.path()))
                .map(|p| match file {
                    Some(f) => p.join(f),
                    None => p,
                })
                .filter(|p| p.extension().is_some_and(|x| x == "yml") && p.is_file())
                .collect();
            paths.sort();
            for p in paths {
                let name = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.push((name, std::fs::read_to_string(&p).unwrap()));
            }
        }
        out
    }

    /// Node's pin is the root's `.node-version` alone: every `actions/setup-node` step of the workflows and of their
    /// actions reads it (`node-version-file`), none names a version of its own, and the local stack's image is Node of
    /// that version.
    #[test]
    fn node_is_pinned_in_one_file() {
        let root = crate::util::tree::repo_root();
        let node = std::fs::read_to_string(root.join(".node-version")).unwrap();
        let node = node.strip_suffix('\n').unwrap_or(&node);
        let parts: Vec<&str> = node.split('.').collect();
        assert!(
            parts.len() == 3
                && parts
                    .iter()
                    .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
            ".node-version: `{node}` is not one version, X.Y.Z"
        );
        let docker = std::fs::read_to_string(root.join("deploy/local/Dockerfile")).unwrap();
        assert!(
            docker
                .lines()
                .any(|l| l.starts_with(&format!("ARG NODE_IMAGE=node:{node}-"))),
            "deploy/local/Dockerfile's NODE_IMAGE is not Node {node}"
        );
        let mut setups = 0;
        for (name, text) in workflow_files(&root) {
            assert!(
                !text.lines().any(|l| l.trim_start().starts_with("node-version:")),
                "{name}: a setup-node step names a version of its own; it reads .node-version"
            );
            let uses = text.lines().filter(|l| l.contains("uses: actions/setup-node@")).count();
            let reads = text
                .lines()
                .filter(|l| l.trim() == "node-version-file: .node-version")
                .count();
            assert_eq!(uses, reads, "{name}: each setup-node step reads .node-version");
            setups += uses;
        }
        assert!(setups > 0, "no setup-node step found: the workflows' files moved?");
    }

    /// binaryen's release is `[binaryen]` alone: the web-tools action's and the local stack's image's version and
    /// sums, and the folder the image's wasm-opt is named in.
    #[test]
    fn binaryen_is_pinned_in_the_table() {
        let root = crate::util::tree::repo_root();
        let b = Versions::read(&root).unwrap().binaryen;
        let lines = |p: &str| -> Vec<String> {
            let text = std::fs::read_to_string(root.join(p)).unwrap();
            text.lines().map(|l| l.trim().to_owned()).collect()
        };
        let action = lines(".github/actions/web-tools/action.yml");
        for want in [format!("BINARYEN: {}", b.version), format!("SUM: {}", b.linux_x86_64)] {
            assert!(action.contains(&want), "the web-tools action: no `{want}`");
        }
        let docker = lines("deploy/local/Dockerfile");
        for want in [
            format!("ARG BINARYEN={}", b.version),
            format!("ENV NGFXE_WASM_OPT=/opt/binaryen-{}/bin/wasm-opt", b.version),
        ] {
            assert!(docker.contains(&want), "deploy/local/Dockerfile: no `{want}`");
        }
        for (arch, sum) in [("amd64)", &b.linux_x86_64), ("arm64)", &b.linux_aarch64)] {
            assert!(
                docker
                    .iter()
                    .any(|l| l.starts_with(arch) && l.contains(&format!("sum={sum} "))),
                "deploy/local/Dockerfile: its {arch} line's sum is not [binaryen]'s"
            );
        }
        // wasm-opt itself is pinned for each platform a web build runs on: this PC's Windows, the runners' and the
        // local stack's Linux
        assert!(b.wasm_opt.all().iter().all(|(_, s)| is_sha256(s)), "{:?}", b.wasm_opt);
        if cfg!(any(
            all(windows, target_arch = "x86_64"),
            all(
                target_os = "linux",
                any(target_arch = "x86_64", target_arch = "aarch64")
            )
        )) {
            assert!(b.wasm_opt.here().is_some(), "no wasm-opt pin for this platform");
        }
    }

    /// The gate's tools are `[gate]` alone: CONTRIBUTING's setup installs each at its version, and the Docker image's
    /// Linux leg nextest at its.
    #[test]
    fn the_gates_tools_are_pinned_in_the_table() {
        let root = crate::util::tree::repo_root();
        let v = Versions::read(&root).unwrap();
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let install: Vec<String> = GATE
            .iter()
            .map(|(_, c)| format!("{c}@{}", v.gate.get(*c).unwrap_or_else(|| panic!("[gate] has no {c}"))))
            .collect();
        let install = format!("`cargo install --locked {}`", install.join(" "));
        assert!(
            read("CONTRIBUTING.md").contains(&install),
            "CONTRIBUTING.md's setup does not say {install}"
        );
        let nextest = format!("ARG NEXTEST_VERSION={}", v.gate["cargo-nextest"]);
        assert!(
            read("tools/xtask/docker/Dockerfile").lines().any(|l| l == nextest),
            "tools/xtask/docker/Dockerfile: no `{nextest}`"
        );
    }
}
