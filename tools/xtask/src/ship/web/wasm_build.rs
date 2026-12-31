// SPDX-License-Identifier: MPL-2.0

//! The wasm pipeline, written once ([`build_module`]): cargo for `wasm32-unknown-unknown`, wasm-bindgen at the
//! version `Cargo.lock` pins, installed on demand into the target directory, and wasm-opt when one is found. The
//! web build's modules, the bench's and the translator's harness are made by it.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use super::size::file_len;
use crate::util::env;
use crate::util::process::cargo;
use crate::util::tools::exe;

/// A wasm module the pipeline makes ([`build_module`]).
pub(crate) struct Module {
    pub(crate) package: &'static str,
    pub(crate) bin: &'static str,
    /// What cargo is given besides (`--features …`, `--no-default-features`).
    pub(crate) features: &'static [&'static str],
    pub(crate) profile: &'static str,
    /// Its files' name: `<out_name>.js`, `<out_name>_bg.wasm`.
    pub(crate) out_name: &'static str,
    /// wasm-opt's level.
    pub(crate) opt_level: &'static str,
    /// wasm-bindgen drops the name and producers sections: what ships does; a harness keeps its names.
    pub(crate) strip: bool,
}

/// The features `wasm32-unknown-unknown` enables by default on the pinned Rust (a test names the minor they were read
/// for, so a pin that leaves it asks for them to be read again); wasm-opt may use no more. A page asks its browser for
/// each before it starts the core (`@ngfxe/core`'s `needs.ts`: a module that uses them all, validated): a feature added
/// here is added to that module too.
pub(super) const WASM_FEATURES: &[&str] = &[
    "--enable-bulk-memory",
    "--enable-multivalue",
    "--enable-mutable-globals",
    "--enable-nontrapping-float-to-int",
    "--enable-reference-types",
    "--enable-sign-ext",
];

/// The pipeline's tools: wasm-bindgen at the version `Cargo.lock` pins, and a wasm-opt when one is found.
pub(crate) struct Tools {
    /// wasm-bindgen's pinned version.
    pub(crate) version: String,
    pub(super) bindgen: PathBuf,
    /// wasm-opt, and what it says its version is.
    pub(crate) wasm_opt: Option<(PathBuf, String)>,
    /// That wasm-opt held to `deploy/tools.toml`'s pin of the program itself.
    pub(crate) wasm_opt_check: WasmOpt,
}

impl Tools {
    /// The tools for the repository at `root`, whose target directory is `target` (wasm-bindgen installed there on
    /// demand); without `optimise` no wasm-opt is looked for.
    pub(crate) fn find(root: &Path, target: &Path, optimise: bool) -> Result<Tools> {
        let version = locked_version(root, "wasm-bindgen")?;
        let bindgen = wasm_bindgen(target, &version)?;
        let (wasm_opt, wasm_opt_check) = if optimise {
            find_wasm_opt(root, target)
        } else {
            (None, WasmOpt::NotAsked)
        };
        Ok(Tools {
            version,
            bindgen,
            wasm_opt,
            wasm_opt_check,
        })
    }

    /// The named line of a wasm-opt that was found and is not the pinned release's own ([`WasmOpt::Unchecked`]):
    /// for the builds that print their own line of the rest (the bench's, the translator's harness).
    pub(crate) fn unchecked_wasm_opt(&self) -> Option<String> {
        matches!(self.wasm_opt_check, WasmOpt::Unchecked { .. })
            .then(|| self.wasm_opt_check.line(self.wasm_opt.as_ref()).0)
    }
}

/// The wasm-opt a build found, held to `deploy/tools.toml`'s `[binaryen.wasm-opt]`: the program's own SHA-256 in this
/// platform's release file. Only a checked one is the release the shipped modules are optimised with; another is used
/// all the same, and named ([`WasmOpt::line`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WasmOpt {
    /// Not looked for (`--no-opt`).
    NotAsked,
    /// None found.
    Missing {
        /// The pinned release's tag, where the pins were read.
        release: Option<String>,
    },
    /// The pinned release's own program for this platform.
    Checked {
        release: String,
        platform: &'static str,
        sha256: String,
    },
    /// Another program, or one with nothing to hold it to.
    Unchecked {
        release: Option<String>,
        /// Why, in words.
        why: String,
    },
}

impl WasmOpt {
    /// The build's line for it (after `web: `), and whether it is the named outcome: no checked wasm-opt where one was
    /// asked for, a failure under `NGFXE_REQUIRE_CORPUS`. `found` is the program and its version line.
    pub(crate) fn line(&self, found: Option<&(PathBuf, String)>) -> (String, bool) {
        let named = |release: &Option<String>, why: &str| {
            format!(
                "no checked wasm-opt {}: these modules are not the optimised kind that ships ({why})",
                release.as_deref().unwrap_or("of deploy/tools.toml's binaryen")
            )
        };
        match self {
            WasmOpt::NotAsked => (String::from("--no-opt: sizes are before wasm-opt"), false),
            WasmOpt::Missing { release } => (
                named(
                    release,
                    "none found: NGFXE_WASM_OPT, <target>/xtask-tools, PATH; sizes are before wasm-opt",
                ),
                true,
            ),
            WasmOpt::Checked {
                release,
                platform,
                sha256,
            } => {
                let (path, version) = found.map_or((String::new(), ""), |(p, v)| (p.display().to_string(), v));
                (
                    format!(
                        "{version} ({path}): binaryen {release}'s own for {platform}, checked by its SHA-256 ({}…)",
                        &sha256[..12]
                    ),
                    false,
                )
            }
            WasmOpt::Unchecked { release, why } => (named(release, why), true),
        }
    }
}

/// What a found wasm-opt is held to: the pinned release's tag and this platform's name and pin of the program (none
/// where the platform has none), or why `deploy/tools.toml` was not read.
type Pins = Result<(String, Option<(&'static str, String)>), String>;

/// `program` (`version`: its version line) held to `pins`.
fn check_wasm_opt(program: &Path, version: &str, pins: &Pins) -> WasmOpt {
    let (release, pin) = match pins {
        Ok((release, pin)) => (release.clone(), pin.clone()),
        Err(e) => {
            return WasmOpt::Unchecked {
                release: None,
                why: format!(
                    "deploy/tools.toml not read ({e}): `{}` is held to nothing",
                    program.display()
                ),
            };
        }
    };
    let Some((platform, pinned)) = pin else {
        return WasmOpt::Unchecked {
            release: Some(release.clone()),
            why: format!(
                "no SHA-256 of binaryen {release}'s wasm-opt is pinned for this platform: `{}` ({version}) is held to \
                 nothing",
                program.display()
            ),
        };
    };
    let sha256 = match std::fs::read(program) {
        Ok(bytes) => ngfxe_digest::sha256_hex(&bytes).to_string(),
        Err(e) => {
            return WasmOpt::Unchecked {
                release: Some(release),
                why: format!("`{}` not read: {e}", program.display()),
            };
        }
    };
    if sha256 == pinned {
        WasmOpt::Checked {
            release,
            platform,
            sha256,
        }
    } else {
        WasmOpt::Unchecked {
            why: format!(
                "`{}` ({version}) is SHA-256 {}…, not binaryen {release}'s wasm-opt for {platform} ({}…)",
                program.display(),
                &sha256[..12],
                &pinned[..12.min(pinned.len())]
            ),
            release: Some(release),
        }
    }
}

/// What [`build_module`] made.
pub(crate) struct Made {
    /// The module as wasm-bindgen left it, before wasm-opt.
    pub(super) bound: Vec<u8>,
    /// The size of cargo's `.wasm`.
    pub(super) cargo_raw: u64,
    /// Cargo's `.wasm`, as wasm-bindgen was given it.
    pub(super) input: PathBuf,
}

/// **The wasm pipeline**: `m`'s binary built by cargo for `wasm32-unknown-unknown` in its profile,
/// bound by `wasm-bindgen --target web` into `out` under its name (`<out_name>.js`, `<out_name>_bg.wasm`), and that
/// module optimised in place by wasm-opt at its level when `tools` has one. An error says which step failed, not for
/// whom: the caller adds that.
///
/// **A named build for the profilers** (a measurement's, never a release's): with `NGFXE_WASM_NAMES` on the name
/// section stays (wasm-bindgen's strip skipped, wasm-opt's `-g`), so V8's and Gecko's profilers and `node --cpu-prof`
/// name the functions; `NGFXE_WASM_NOINLINE=PATTERN` hands wasm-opt `--no-inline=PATTERN` before its level — its
/// inliner takes no notice of Rust's `#[inline(never)]` — so the functions whose names match (one wildcard; the names
/// carry their crates' hashes, `*dispatch::Translator*`) stay apart in a diagnostic build. The budgets are a release
/// build's: a named build is larger.
pub(crate) fn build_module(root: &Path, target: &Path, m: &Module, out: &Path, tools: &Tools) -> Result<Made> {
    let mut c = cargo();
    c.args([
        "build",
        "--locked",
        "--target",
        "wasm32-unknown-unknown",
        "--profile",
        m.profile,
        "-p",
    ])
    .arg(m.package)
    .args(["--bin", m.bin])
    .args(m.features)
    .current_dir(root);
    // the build machine's paths remapped: a module is for others (`crate::checks::host_paths`)
    crate::checks::host_paths::remap(&mut c, root, true, Vec::new());
    let status = c.status().context("cannot run cargo")?;
    if !status.success() {
        bail!("cargo build of `{}` ({}) failed", m.bin, m.profile);
    }
    let input = target
        .join("wasm32-unknown-unknown")
        .join(m.profile)
        .join(format!("{}.wasm", m.bin));
    let cargo_raw = file_len(&input)?;
    std::fs::create_dir_all(out).with_context(|| format!("cannot create {}", out.display()))?;
    let mut bind = Command::new(&tools.bindgen);
    bind.args(["--target", "web", "--no-typescript"]);
    let names = ngfxe_host::roots::flag(env::WASM_NAMES);
    if m.strip && !names {
        bind.args(["--remove-name-section", "--remove-producers-section"]);
    }
    let status = bind
        .arg("--out-dir")
        .arg(out)
        .args(["--out-name", m.out_name])
        .arg(&input)
        .status()
        .context("cannot run wasm-bindgen")?;
    if !status.success() {
        bail!("wasm-bindgen failed on {}", input.display());
    }
    let wasm = out.join(format!("{}_bg.wasm", m.out_name));
    let bound = std::fs::read(&wasm).with_context(|| format!("cannot read {}", wasm.display()))?;
    if let Some((opt, _)) = &tools.wasm_opt {
        let status = Command::new(opt)
            .args(
                std::env::var(env::WASM_NOINLINE)
                    .ok()
                    .map(|p| format!("--no-inline={p}")),
            )
            .arg(m.opt_level)
            .args(if names { &["-g"][..] } else { &[][..] })
            .args(WASM_FEATURES)
            .arg(&wasm)
            .arg("-o")
            .arg(&wasm)
            .status()
            .context("cannot run wasm-opt")?;
        if !status.success() {
            bail!("wasm-opt {} failed on {}", m.opt_level, wasm.display());
        }
    }
    Ok(Made {
        bound,
        cargo_raw,
        input,
    })
}

/// The version `Cargo.lock` pins for a package (the first entry of that name).
pub(crate) fn locked_version(root: &Path, package: &str) -> Result<String> {
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).context("cannot read Cargo.lock")?;
    let mut lines = lock.lines();
    while let Some(l) = lines.next() {
        if l.trim() == format!("name = \"{package}\"") {
            let v = lines.next().unwrap_or_default().trim();
            if let Some(v) = v.strip_prefix("version = \"").and_then(|v| v.strip_suffix('"')) {
                return Ok(v.to_owned());
            }
        }
    }
    bail!("Cargo.lock pins no `{package}`")
}

fn version_of(program: &Path) -> Option<String> {
    let out = Command::new(program).arg("--version").output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// `wasm-bindgen` at exactly `version` (`crate::util::tools::pinned_cargo_tool`: `NGFXE_WASM_BINDGEN`, the target
/// directory's tools, `PATH`, or installed there).
fn wasm_bindgen(target: &Path, version: &str) -> Result<PathBuf> {
    crate::util::tools::pinned_cargo_tool(
        target,
        &crate::util::tools::CargoTool {
            said: "web",
            krate: "wasm-bindgen-cli",
            version,
            version_spec: version,
            bin: "wasm-bindgen",
            var: env::WASM_BINDGEN,
            probe: &["--version"],
            want: &format!("wasm-bindgen {version}"),
        },
    )
}

/// `wasm-opt`, the first of [`wasm_opt_candidates`] that runs, held to `deploy/tools.toml`'s pin of the program
/// itself ([`check_wasm_opt`]): one that is not the release's is used all the same, and its check says so.
fn find_wasm_opt(root: &Path, target: &Path) -> (Option<(PathBuf, String)>, WasmOpt) {
    let pins: Pins = crate::ship::deploy::versions::Versions::read(root)
        .map(|v| {
            let here = v.binaryen.wasm_opt.here().map(|(p, s)| (p, s.to_owned()));
            (v.binaryen.version, here)
        })
        .map_err(|e| format!("{e:#}"));
    let release = pins.as_ref().ok().map(|(r, _)| r.clone());
    let found = wasm_opt_candidates(
        std::env::var_os(env::WASM_OPT).map(PathBuf::from),
        crate::util::tools::unpacked(target, "binaryen"),
        release.as_deref(),
    )
    .into_iter()
    .find_map(|c| version_of(&c).map(|v| (c, v)));
    let check = match &found {
        Some((program, version)) => check_wasm_opt(program, version, &pins),
        None => WasmOpt::Missing { release },
    };
    (found, check)
}

/// The wasm-opt programs to try, in order: the one `NGFXE_WASM_OPT` names, the `pinned` release's folder among the
/// `unpacked` binaryen folders, the other unpacked folders, then `PATH`'s.
fn wasm_opt_candidates(named: Option<PathBuf>, unpacked: Vec<PathBuf>, pinned: Option<&str>) -> Vec<PathBuf> {
    let pinned_dir = pinned.map(|p| format!("binaryen-{p}"));
    let (first, rest): (Vec<PathBuf>, Vec<PathBuf>) = unpacked
        .into_iter()
        .partition(|f| pinned_dir.is_some() && f.file_name().and_then(|n| n.to_str()) == pinned_dir.as_deref());
    named
        .into_iter()
        .chain(
            first
                .into_iter()
                .chain(rest)
                .map(|f| f.join("bin").join(exe("wasm-opt"))),
        )
        .chain(std::iter::once(PathBuf::from(exe("wasm-opt"))))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{WasmOpt, check_wasm_opt, wasm_opt_candidates};
    use crate::util::tools::exe;

    /// The program found is held to this platform's pin: the pinned bytes are checked; other bytes, a platform with no
    /// pin, pins not read and a program not read are each named, with why; none found is named; `--no-opt` is not.
    #[test]
    fn wasm_opt_is_held_to_its_pin() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("wasm-opt-pin").unwrap();
        let program = scratch.path().join(exe("wasm-opt"));
        std::fs::write(&program, b"the pinned program").unwrap();
        let other = scratch.path().join("other");
        std::fs::write(&other, b"another program").unwrap();
        let pin = ngfxe_digest::sha256_hex(b"the pinned program").to_string();
        let pins = Ok((String::from("version_133"), Some(("windows-x86_64", pin.clone()))));
        let v = "wasm-opt version 133 (version_133)";
        let found = (program.clone(), v.to_owned());
        let checked = check_wasm_opt(&program, v, &pins);
        assert_eq!(
            checked,
            WasmOpt::Checked {
                release: String::from("version_133"),
                platform: "windows-x86_64",
                sha256: pin.clone()
            }
        );
        let (line, named) = checked.line(Some(&found));
        assert!(!named, "{line}");
        assert!(
            line.starts_with(v) && line.contains("checked by its SHA-256") && line.contains(&pin[..12]),
            "{line}"
        );
        for (c, why) in [
            (
                check_wasm_opt(&other, v, &pins),
                "not binaryen version_133's wasm-opt for windows-x86_64",
            ),
            (
                check_wasm_opt(&program, v, &Ok((String::from("version_133"), None))),
                "no SHA-256 of binaryen version_133's wasm-opt is pinned for this platform",
            ),
            (
                check_wasm_opt(&program, v, &Err(String::from("no such file"))),
                "deploy/tools.toml not read (no such file)",
            ),
            (check_wasm_opt(&scratch.path().join("absent"), v, &pins), "not read:"),
        ] {
            let (line, named) = c.line(Some(&found));
            assert!(named, "{why}: {line}");
            assert!(
                line.starts_with("no checked wasm-opt ") && line.contains("not the optimised kind that ships"),
                "{line}"
            );
            assert!(line.contains(why), "{why}: {line}");
        }
        let (line, named) = WasmOpt::Missing {
            release: Some(String::from("version_133")),
        }
        .line(None);
        assert!(named && line.starts_with("no checked wasm-opt version_133: "), "{line}");
        assert_eq!(
            WasmOpt::NotAsked.line(None),
            (String::from("--no-opt: sizes are before wasm-opt"), false)
        );
    }

    /// The pinned release's folder comes before every other unpacked one, the named program before all.
    #[test]
    fn the_pinned_wasm_opt_is_tried_first() {
        let unpacked: Vec<PathBuf> = ["binaryen-version_99", "binaryen-version_134", "binaryen-version_133"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let tried = |named: Option<&str>, pinned: Option<&str>| -> Vec<String> {
            wasm_opt_candidates(named.map(PathBuf::from), unpacked.clone(), pinned)
                .iter()
                .map(|p| p.display().to_string().replace('\\', "/"))
                .collect()
        };
        let bin = |f: &str| format!("{f}/bin/{}", exe("wasm-opt"));
        assert_eq!(
            tried(None, Some("version_133")),
            [
                bin("binaryen-version_133"),
                bin("binaryen-version_99"),
                bin("binaryen-version_134"),
                exe("wasm-opt")
            ]
        );
        assert_eq!(
            tried(Some("w"), Some("version_133"))[..2],
            ["w".to_owned(), bin("binaryen-version_133")]
        );
        assert_eq!(tried(None, None)[0], bin("binaryen-version_99"));
    }

    /// [`WASM_FEATURES`] is a fact of one Rust minor's `wasm32-unknown-unknown`: when the toolchain pin leaves it, the
    /// target's default features are read again and this minor moves with the list.
    #[test]
    fn the_wasm_features_were_read_for_the_pinned_toolchain() {
        let read_for = "1.97";
        assert!(
            crate::util::workspace::TOOLCHAIN.starts_with(&format!("{read_for}.")),
            "rust-toolchain.toml pins {}, the wasm features were read for {read_for}",
            crate::util::workspace::TOOLCHAIN
        );
    }
}
