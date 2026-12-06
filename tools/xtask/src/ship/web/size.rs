// SPDX-License-Identifier: MPL-2.0

//! `web size`: each module's raw, gzip -9 and brotli 11 bytes against its budget, the skins and the sounds on
//! lines of their own, and `sizes.json`.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::build::Built;
use super::modules::MODULES;

/// The skin packages `build` left in `<out>/skins/`: each file and its size (outside the budget).
fn skin_rows(out: &Path) -> Result<Vec<(String, u64)>> {
    let skins = out.join("skins");
    let mut rows = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&skins)
        .with_context(|| "the skin packages are missing (run `web build`)".to_owned())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    dirs.sort();
    for d in dirs {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&d)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        files.sort();
        for f in files {
            let rel = f
                .strip_prefix(out)
                .unwrap_or(&f)
                .display()
                .to_string()
                .replace('\\', "/");
            rows.push((rel, file_len(&f)?));
        }
    }
    Ok(rows)
}

/// The built-in sounds `build` left in `<out>/sounds/`: each file and its size (outside the budgets).
fn sound_rows(out: &Path) -> Result<Vec<(String, u64)>> {
    fn walk(dir: &Path, out: &Path, rows: &mut Vec<(String, u64)>) -> Result<()> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| "the built-in sounds are missing (run `web build`)".to_owned())?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out, rows)?;
            } else {
                let rel = p
                    .strip_prefix(out)
                    .unwrap_or(&p)
                    .display()
                    .to_string()
                    .replace('\\', "/");
                rows.push((rel, file_len(&p)?));
            }
        }
        Ok(())
    }
    let mut rows = Vec::new();
    walk(&out.join("sounds"), out, &mut rows)?;
    Ok(rows)
}

#[derive(Copy, Clone)]
pub(super) struct Sizes {
    raw: u64,
    gzip: u64,
    brotli: u64,
}

impl Sizes {
    pub(super) fn of(bytes: &[u8]) -> Sizes {
        let gzip = ngfxe_images::gzip::gzip(bytes).len() as u64;
        let mut w = brotli::CompressorWriter::new(Vec::new(), 1 << 16, 11, 24);
        let brotli = match w.write_all(bytes).and_then(|()| w.flush()) {
            Ok(()) => w.into_inner().len() as u64,
            Err(_) => 0,
        };
        Sizes {
            raw: bytes.len() as u64,
            gzip,
            brotli,
        }
    }
}

struct Row {
    name: String,
    kind: &'static str,
    sizes: Sizes,
}

/// The files `build` leaves, by kind.
fn rows(out: &Path) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    for m in MODULES.iter().map(|m| &m.module) {
        for (name, kind) in [
            (format!("{}_bg.wasm", m.out_name), m.profile),
            (format!("{}.js", m.out_name), "glue"),
        ] {
            let p = out.join(&name);
            let bytes = std::fs::read(&p).with_context(|| format!("cannot read {} (run `web build`)", p.display()))?;
            rows.push(Row {
                name,
                kind,
                sizes: Sizes::of(&bytes),
            });
        }
    }
    Ok(rows)
}

pub(super) fn size(out: &Path, built: Option<&Built>) -> Result<bool> {
    let rows = rows(out)?;
    println!();
    println!(
        "web: {:<24} {:<13} {:>11} {:>11} {:>11}   before wasm-opt (raw / br)   cargo's .wasm",
        "file", "profile", "raw", "gzip -9", "brotli 11"
    );
    for r in &rows {
        let before = built.and_then(|b| b.before.iter().find(|(n, _, _)| *n == r.name));
        let (b, cargo) = before.map_or((String::new(), String::new()), |(_, s, c)| {
            (
                if built.is_some_and(|b| b.wasm_opt.is_some()) {
                    format!("{:>11} / {:>9}", s.raw, s.brotli)
                } else {
                    String::new()
                },
                format!("{c:>13}"),
            )
        });
        println!(
            "web: {:<24} {:<13} {:>11} {:>11} {:>11}   {b:<27}  {cargo}",
            r.name, r.kind, r.sizes.raw, r.sizes.gzip, r.sizes.brotli
        );
    }
    let brotli_of = |out_name: &str| {
        rows.iter()
            .find(|r| r.name == format!("{out_name}_bg.wasm"))
            .map_or(0, |r| r.sizes.brotli)
    };
    let mut within = true;
    let mut budgets = serde_json::Map::new();
    for m in &MODULES {
        let brotli = brotli_of(m.module.out_name);
        within &= brotli <= m.budget_br;
        budgets.insert(format!("{}_br", m.key), m.budget_br.into());
        println!(
            "web: {} {brotli} B brotli: {} {} {} B budget ({})",
            m.label,
            if brotli <= m.budget_br { "within" } else { "OVER" },
            m.whose,
            m.budget_br,
            m.why
        );
    }
    let photos = skin_rows(out)?;
    let sounds = sound_rows(out)?;
    println!(
        "web: the built-in sounds (each fetched when a phone first needs it; outside the modules and their budgets): {} \
         files, {} B",
        sounds.len(),
        sounds.iter().map(|(_, n)| n).sum::<u64>()
    );
    println!(
        "web: the skin packages (their pictures fetched when shown; outside the module, outside its budget): {} files, \
         {} B ({})",
        photos.len(),
        photos.iter().map(|(_, n)| n).sum::<u64>(),
        photos
            .iter()
            .map(|(f, n)| format!("{f} {n} B"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let graphs_ok = built.is_none_or(|b| b.graphs_ok);
    let ok = within && graphs_ok;
    let json = serde_json::json!({
        "wasm_opt": built.and_then(|b| b.wasm_opt.clone()),
        "files": rows.iter().map(|r| serde_json::json!({
            "file": r.name,
            "profile": r.kind,
            "raw": r.sizes.raw,
            "gzip9": r.sizes.gzip,
            "brotli11": r.sizes.brotli,
            "before_wasm_opt": built.and_then(|b| b.before.iter().find(|(n, _, _)| *n == r.name))
                .map(|(_, s, c)| serde_json::json!({"raw": s.raw, "gzip9": s.gzip, "brotli11": s.brotli, "cargo_wasm_raw": c})),
        })).collect::<Vec<_>>(),
        "budgets": budgets,
        "skins": photos.iter().map(|(f, n)| serde_json::json!({"file": f, "raw": n})).collect::<Vec<_>>(),
        "sounds": sounds.iter().map(|(f, n)| serde_json::json!({"file": f, "raw": n})).collect::<Vec<_>>(),
        "graphs_ok": graphs_ok,
    });
    std::fs::write(out.join("sizes.json"), serde_json::to_string_pretty(&json)?)?;
    println!("web: {} ({})", if ok { "ok" } else { "FAILED" }, out.display());
    Ok(ok)
}

pub(super) fn file_len(p: &Path) -> Result<u64> {
    Ok(std::fs::metadata(p)
        .with_context(|| format!("cannot stat {}", p.display()))?
        .len())
}

#[cfg(test)]
mod tests {
    use super::Sizes;

    /// The gzip -9 estimate of a fixed input, as the budgets were measured; the brotli column beside it.
    #[test]
    fn a_fixed_input_measures_as_before() {
        let input: Vec<u8> = (0u32..20_000)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 & 0x3f)
            .collect();
        let s = Sizes::of(&input);
        assert_eq!((s.raw, s.gzip, s.brotli), (20_000, 490, 236));
    }
}
