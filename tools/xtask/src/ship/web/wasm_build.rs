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
const WASM_FEATURES: &[&str] = &[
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
}

impl Tools {
    /// The tools for the repository at `root`, whose target directory is `target` (wasm-bindgen installed there on
    /// demand); without `optimise` no wasm-opt is looked for.
    pub(crate) fn find(root: &Path, target: &Path, optimise: bool) -> Result<Tools> {
        let version = locked_version(root, "wasm-bindgen")?;
        let bindgen = wasm_bindgen(target, &version)?;
        let wasm_opt = if optimise { find_wasm_opt(root, target) } else { None };
        Ok(Tools {
            version,
            bindgen,
            wasm_opt,
        })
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
    crate::checks::host_paths::remap(&mut c, root, true);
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

/// `wasm-opt`, the first of [`wasm_opt_candidates`] that runs. One that is not `deploy/tools.toml`'s binaryen release
/// says so: its sizes are not measured with the budgets' version.
fn find_wasm_opt(root: &Path, target: &Path) -> Option<(PathBuf, String)> {
    let pinned = crate::ship::deploy::versions::Versions::read(root)
        .ok()
        .map(|v| v.binaryen.version);
    let found = wasm_opt_candidates(
        std::env::var_os(env::WASM_OPT).map(PathBuf::from),
        crate::util::tools::unpacked(target, "binaryen"),
        pinned.as_deref(),
    )
    .into_iter()
    .find_map(|c| version_of(&c).map(|v| (c, v)))?;
    if let Some(p) = &pinned
        && !found.1.contains(&format!("({p})"))
    {
        println!(
            "wasm-opt: `{}` is not binaryen {p}, the release the size budgets were measured with",
            found.1
        );
    }
    Some(found)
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

    use super::wasm_opt_candidates;
    use crate::util::tools::exe;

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
