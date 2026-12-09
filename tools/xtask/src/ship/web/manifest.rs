// SPDX-License-Identifier: MPL-2.0

//! **The module manifest** ([`FILE`], beside the build's stamp): what a build's module phase made, and how. Each module
//! file's name, size and SHA-256; each module's row of [`MODULES`] as built; wasm-bindgen's version; the wasm-opt that
//! optimised them (its version line, its SHA-256, whether it is the pinned release's own program, the features it was
//! allowed), or none; and the switches of a named build (`NGFXE_WASM_NAMES`, `NGFXE_WASM_NOINLINE`). A pages-only build
//! (`web pages`, `super::reuse`) takes another build's modules only where the manifest is this table's and each copy
//! matches it. It names no path of the build machine: the host-path check reads it with the rest of the build.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::modules::MODULES;
use super::wasm_build::{Tools, WASM_FEATURES, WasmOpt};
use crate::util::env;

/// The manifest's file, in the build's folder beside its stamp.
pub(crate) const FILE: &str = "build-modules.json";

/// Its first field's value.
const SCHEMA: &str = "ngfxe.web-modules/1";

/// A build's module manifest (module docs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    pub(crate) schema: String,
    /// wasm-bindgen's version (`Cargo.lock`'s pin).
    pub(crate) wasm_bindgen: String,
    /// The wasm-opt that optimised the modules; none: they are as wasm-bindgen left them.
    pub(crate) wasm_opt: Option<Optimiser>,
    /// `NGFXE_WASM_NAMES`: the name sections kept (a named build, for the profilers; never shipped).
    pub(crate) names: bool,
    /// `NGFXE_WASM_NOINLINE`'s pattern, where one was given (a diagnostic build).
    pub(crate) noinline: Option<String>,
    /// Each module's row of the table, as built, in its order.
    pub(crate) modules: Vec<Row>,
    /// Each module file (`<out_name>.js`, `<out_name>_bg.wasm`), in the table's order.
    pub(crate) files: Vec<Made>,
}

/// The wasm-opt a build ran.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Optimiser {
    /// What it said its version is.
    pub(crate) version: String,
    /// The program's SHA-256.
    pub(crate) sha256: String,
    /// Whether that is `deploy/tools.toml`'s pin of the release's own program for the build's platform.
    pub(crate) checked: bool,
    /// The WebAssembly features it was allowed (`--enable-…`).
    pub(crate) features: Vec<String>,
}

/// One module as built: its row of [`MODULES`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Row {
    pub(crate) out_name: String,
    pub(crate) package: String,
    pub(crate) bin: String,
    pub(crate) features: Vec<String>,
    pub(crate) profile: String,
    pub(crate) opt_level: String,
    pub(crate) strip: bool,
}

/// One module file: its name in the build's folder, its size and its SHA-256.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Made {
    pub(crate) file: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
}

/// The module files of the table: `<out_name>.js` and `<out_name>_bg.wasm` of each row, in its order.
pub(crate) fn file_names() -> Vec<String> {
    MODULES
        .iter()
        .flat_map(|m| {
            [
                format!("{}.js", m.module.out_name),
                format!("{}_bg.wasm", m.module.out_name),
            ]
        })
        .collect()
}

/// The rows of the table as a manifest records them.
fn rows() -> Vec<Row> {
    MODULES
        .iter()
        .map(|m| Row {
            out_name: m.module.out_name.to_owned(),
            package: m.module.package.to_owned(),
            bin: m.module.bin.to_owned(),
            features: m.module.features.iter().map(|f| (*f).to_owned()).collect(),
            profile: m.module.profile.to_owned(),
            opt_level: m.module.opt_level.to_owned(),
            strip: m.module.strip,
        })
        .collect()
}

/// A module file in `dir`, measured.
fn made(dir: &Path, file: &str) -> Result<Made> {
    let p = dir.join(file);
    let bytes = std::fs::read(&p).with_context(|| format!("cannot read {}", p.display()))?;
    Ok(Made {
        file: file.to_owned(),
        size: bytes.len() as u64,
        sha256: ngfxe_digest::sha256_hex(&bytes).to_string(),
    })
}

impl Manifest {
    /// The manifest of the modules just built into `out` by `tools`, in this environment.
    pub(crate) fn of(out: &Path, tools: &Tools) -> Result<Manifest> {
        let wasm_opt = match (&tools.wasm_opt, &tools.wasm_opt_check) {
            (Some((program, version)), check) => {
                let bytes = std::fs::read(program).with_context(|| format!("cannot read {}", program.display()))?;
                Some(Optimiser {
                    version: version.clone(),
                    sha256: ngfxe_digest::sha256_hex(&bytes).to_string(),
                    checked: matches!(check, WasmOpt::Checked { .. }),
                    features: WASM_FEATURES.iter().map(|f| (*f).to_owned()).collect(),
                })
            }
            (None, _) => None,
        };
        let files = file_names().iter().map(|f| made(out, f)).collect::<Result<Vec<_>>>()?;
        Ok(Manifest {
            schema: SCHEMA.to_owned(),
            wasm_bindgen: tools.version.clone(),
            wasm_opt,
            names: ngfxe_host::roots::flag(env::WASM_NAMES),
            noinline: std::env::var(env::WASM_NOINLINE).ok(),
            modules: rows(),
            files,
        })
    }

    /// Written into `dir`.
    pub(crate) fn write(&self, dir: &Path) -> Result<()> {
        let p = dir.join(FILE);
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        std::fs::write(&p, text).with_context(|| format!("cannot write {}", p.display()))
    }

    /// The manifest in `dir`.
    pub(crate) fn read(dir: &Path) -> Result<Manifest> {
        let p = dir.join(FILE);
        let text = std::fs::read_to_string(&p).with_context(|| {
            format!(
                "{} has no module manifest ({FILE}): a build by `cargo xtask web` writes one",
                dir.display()
            )
        })?;
        let m: Manifest =
            serde_json::from_str(&text).with_context(|| format!("{}: not a module manifest", p.display()))?;
        if m.schema != SCHEMA {
            bail!("{}: `{}` is not {SCHEMA}", p.display(), m.schema);
        }
        Ok(m)
    }

    /// Where this manifest's modules were made otherwise than this tree's table and tools would make them
    /// (`wasm_bindgen`: the version `Cargo.lock` pins now), each in words; none: the same.
    pub(crate) fn other_recipe(&self, wasm_bindgen: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.wasm_bindgen != wasm_bindgen {
            out.push(format!(
                "wasm-bindgen {}, not Cargo.lock's {wasm_bindgen}",
                self.wasm_bindgen
            ));
        }
        let rows = rows();
        if self.modules != rows {
            let theirs: Vec<&str> = self.modules.iter().map(|r| r.out_name.as_str()).collect();
            let ours: Vec<&str> = rows.iter().map(|r| r.out_name.as_str()).collect();
            out.push(if theirs == ours {
                String::from("the modules' table (a package, a feature, a profile or a level) is not this tree's")
            } else {
                format!("the modules {theirs:?}, not this tree's {ours:?}")
            });
        }
        if let Some(o) = &self.wasm_opt
            && o.features != WASM_FEATURES
        {
            out.push(format!("wasm-opt allowed {:?}, not {WASM_FEATURES:?}", o.features));
        }
        out
    }

    /// Whether the modules are the optimised kind that ships: the pinned release's own wasm-opt ran.
    pub(crate) fn optimised(&self) -> bool {
        self.wasm_opt.as_ref().is_some_and(|o| o.checked)
    }

    /// Whether the build kept names or held functions apart for a diagnosis (larger, never shipped).
    pub(crate) fn named(&self) -> bool {
        self.names || self.noinline.is_some()
    }

    /// Each module file in `dir` held to this manifest, by size and SHA-256: what differs, in words; none: all the
    /// same. The manifest names exactly the table's files.
    pub(crate) fn differences(&self, dir: &Path) -> Vec<String> {
        let names: Vec<&str> = self.files.iter().map(|f| f.file.as_str()).collect();
        let table = file_names();
        if names != table.iter().map(String::as_str).collect::<Vec<_>>() {
            return vec![format!("the manifest names {names:?}, the table's files are {table:?}")];
        }
        let mut out = Vec::new();
        for want in &self.files {
            match made(dir, &want.file) {
                Ok(got) if got == *want => {}
                Ok(got) => out.push(format!(
                    "{}: {} B, SHA-256 {}…, not the manifest's {} B, {}…",
                    want.file,
                    got.size,
                    &got.sha256[..12],
                    want.size,
                    &want.sha256[..12.min(want.sha256.len())]
                )),
                Err(e) => out.push(format!("{}: {e:#}", want.file)),
            }
        }
        out
    }
}

/// For tests: the table's files written into `dir` (each its own bytes), and the manifest a build of them by
/// wasm-bindgen 0.2.128 and the pinned wasm-opt writes, nothing named.
#[cfg(test)]
pub(crate) fn sample(dir: &Path) -> Manifest {
    std::fs::create_dir_all(dir).unwrap();
    for (i, f) in file_names().iter().enumerate() {
        std::fs::write(dir.join(f), format!("module file {i}: {f}")).unwrap();
    }
    Manifest {
        schema: SCHEMA.to_owned(),
        wasm_bindgen: String::from("0.2.128"),
        wasm_opt: Some(Optimiser {
            version: String::from("wasm-opt version 133 (version_133)"),
            sha256: "0".repeat(64),
            checked: true,
            features: WASM_FEATURES.iter().map(|f| (*f).to_owned()).collect(),
        }),
        names: false,
        noinline: None,
        modules: rows(),
        files: file_names().iter().map(|f| made(dir, f).unwrap()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    /// What `build_module` reads besides the tree (the stamp's part) and its module's row, and where the manifest has it:
    /// a test holds `build_module`'s source to this list, so an input it gains is recorded here too, or said not to be.
    const INPUTS: [(&str, &str); 6] = [
        ("tools.bindgen", "wasm_bindgen (its version, which Cargo.lock pins)"),
        ("tools.wasm_opt", "wasm_opt"),
        ("WASM_FEATURES", "wasm_opt.features"),
        ("env::WASM_NAMES", "names"),
        ("env::WASM_NOINLINE", "noinline"),
        (
            "remap(",
            "not recorded: the caller's rustflags and this machine's paths, remapped (a build for others)",
        ),
    ];

    /// Written and read back the same; another schema, or a file that is not one, refused.
    #[test]
    fn a_manifest_reads_back_as_written() {
        let scratch = TempDir::new("web-manifest").unwrap();
        let dir = scratch.path();
        let m = sample(dir);
        m.write(dir).unwrap();
        assert_eq!(Manifest::read(dir).unwrap(), m);
        assert!(m.differences(dir).is_empty(), "{:?}", m.differences(dir));
        assert!(m.other_recipe("0.2.128").is_empty());
        assert!(m.optimised() && !m.named());
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        std::fs::write(dir.join(FILE), text.replace(SCHEMA, "ngfxe.web-modules/0")).unwrap();
        assert!(Manifest::read(dir).is_err());
        std::fs::write(dir.join(FILE), "{}").unwrap();
        assert!(Manifest::read(dir).is_err());
        std::fs::remove_file(dir.join(FILE)).unwrap();
        assert!(
            format!("{:#}", Manifest::read(dir).unwrap_err()).contains("has no module manifest"),
            "a folder without one"
        );
    }

    /// A copy that differs by a byte, a missing file, a manifest of other files: each named.
    #[test]
    fn each_file_is_held_to_the_manifest() {
        let scratch = TempDir::new("web-manifest-files").unwrap();
        let dir = scratch.path();
        let m = sample(dir);
        let names = file_names();
        std::fs::write(dir.join(&names[1]), "module file 1: changed").unwrap();
        std::fs::remove_file(dir.join(&names[3])).unwrap();
        let d = m.differences(dir);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d[0].starts_with(&names[1]) && d[1].starts_with(&names[3]), "{d:?}");
        let mut fewer = m.clone();
        fewer.files.pop();
        assert_eq!(fewer.differences(dir).len(), 1, "a file the manifest leaves out");
    }

    /// Another recipe is named: wasm-bindgen, a row of the table, the features wasm-opt was allowed; the kind of build
    /// is read from the optimiser and the switches.
    #[test]
    fn another_recipe_and_another_kind_are_told() {
        let scratch = TempDir::new("web-manifest-recipe").unwrap();
        let dir = scratch.path();
        let m = sample(dir);
        assert_eq!(m.other_recipe("0.2.129").len(), 1);
        let mut row = m.clone();
        row.modules[0].features.push(String::from("--features"));
        assert_eq!(row.other_recipe("0.2.128").len(), 1);
        let mut fewer = m.clone();
        fewer.modules.pop();
        assert!(fewer.other_recipe("0.2.128")[0].starts_with("the modules ["));
        let mut features = m.clone();
        if let Some(o) = features.wasm_opt.as_mut() {
            o.features.pop();
        }
        assert_eq!(features.other_recipe("0.2.128").len(), 1);
        let mut unchecked = m.clone();
        if let Some(o) = unchecked.wasm_opt.as_mut() {
            o.checked = false;
        }
        assert!(!unchecked.optimised());
        let none = Manifest {
            wasm_opt: None,
            ..m.clone()
        };
        assert!(!none.optimised() && none.other_recipe("0.2.128").is_empty());
        assert!(
            Manifest {
                names: true,
                ..m.clone()
            }
            .named()
        );
        assert!(
            Manifest {
                noinline: Some(String::from("*x*")),
                ..m.clone()
            }
            .named()
        );
    }

    /// Every input `build_module` reads besides its row and the tree is one [`INPUTS`] names: its environment's
    /// variables, the tools' fields, the constants it hands a tool, the flags it adds.
    #[test]
    fn the_manifest_follows_what_build_module_reads() {
        let source =
            std::fs::read_to_string(crate::util::tree::repo_root().join("tools/xtask/src/ship/web/wasm_build.rs"))
                .unwrap();
        let start = source.find("pub(crate) fn build_module(").expect("build_module");
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").expect("its end")];
        let words = regex::Regex::new(r"env::[A-Z_]+|tools\.[a-z_]+|\b[A-Z][A-Z0-9_]{2,}\b|\bremap\(").unwrap();
        let mut read: Vec<&str> = words.find_iter(body).map(|m| m.as_str()).collect();
        read.sort_unstable();
        read.dedup();
        for r in &read {
            assert!(
                INPUTS.iter().any(|(k, _)| k == r),
                "build_module reads `{r}`: record it in the module manifest, or say in INPUTS why not"
            );
        }
        for (k, _) in INPUTS {
            assert!(
                read.contains(&k),
                "INPUTS names `{k}`, which build_module no longer reads"
            );
        }
    }
}
