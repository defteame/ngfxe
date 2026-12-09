// SPDX-License-Identifier: MPL-2.0

//! `web size`: each module's raw, gzip -9 and brotli 11 bytes against its budget, the skins and the sounds on
//! lines of their own, and `sizes.json`. Each file is compressed once, on a bounded pool of threads ([`measure`]); a
//! module's sizes before wasm-opt only where `web` built it and wasm-opt then changed it (without wasm-opt they are its
//! sizes, the same bytes).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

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

/// At most this many compressions at once (one brotli 11 holds 150-200 MB): within the job quota (`NGFXE_JOBS`, else
/// the host's threads), never more on a machine others share.
const MOST_AT_ONCE: usize = 6;

/// Each of `inputs` measured ([`Sizes::of`]) on a pool of [`MOST_AT_ONCE`] threads at most, the largest first; the
/// sizes in `inputs`' order, the same as one by one.
pub(super) fn measure(inputs: &[&[u8]]) -> Vec<Sizes> {
    let threads = crate::util::roots::jobs()
        .unwrap_or(1)
        .clamp(1, MOST_AT_ONCE)
        .min(inputs.len().max(1));
    let mut order: Vec<usize> = (0..inputs.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(inputs[i].len()));
    let next = AtomicUsize::new(0);
    let sizes: Vec<Mutex<Option<Sizes>>> = inputs.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let measured = Sizes::of(inputs[i]);
                    *sizes[i].lock().unwrap_or_else(PoisonError::into_inner) = Some(measured);
                }
            });
        }
    });
    sizes
        .into_iter()
        .map(|m| {
            m.into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .expect("every input is measured once the pool has ended")
        })
        .collect()
}

struct Row {
    name: String,
    kind: &'static str,
    sizes: Sizes,
}

/// The files `build` leaves, by kind, with their bytes.
fn files(out: &Path) -> Result<Vec<(String, &'static str, Vec<u8>)>> {
    let mut files = Vec::new();
    for m in MODULES.iter().map(|m| &m.module) {
        for (name, kind) in [
            (format!("{}_bg.wasm", m.out_name), m.profile),
            (format!("{}.js", m.out_name), "glue"),
        ] {
            let p = out.join(&name);
            let bytes = std::fs::read(&p).with_context(|| format!("cannot read {} (run `web build`)", p.display()))?;
            files.push((name, kind, bytes));
        }
    }
    Ok(files)
}

/// Each module's sizes before wasm-opt and its cargo `.wasm`'s size, by file, from what `build` kept (`built`) and the
/// files' own sizes (`rows`): measured from the module as wasm-bindgen left it where wasm-opt ran (`bound`, in
/// `built`'s order), else the file's own, the same bytes.
fn before(built: &Built, rows: &[Row], bound: &[Sizes]) -> Vec<(String, Sizes, u64)> {
    let mut at = 0;
    built
        .bound
        .iter()
        .map(|(name, kept, cargo_raw)| {
            let sizes = if built.wasm_opt.is_some() && kept.is_some() {
                at += 1;
                bound[at - 1]
            } else {
                rows.iter().find(|r| r.name == *name).map_or(
                    Sizes {
                        raw: 0,
                        gzip: 0,
                        brotli: 0,
                    },
                    |r| r.sizes,
                )
            };
            (name.clone(), sizes, *cargo_raw)
        })
        .collect()
}

pub(super) fn size(out: &Path, built: Option<&Built>) -> Result<bool> {
    let files = files(out)?;
    // one pool for every file and, where wasm-opt changed them, the modules as wasm-bindgen left them
    let bound: Vec<&[u8]> = built
        .filter(|b| b.wasm_opt.is_some())
        .map(|b| b.bound.iter().filter_map(|(_, kept, _)| kept.as_deref()).collect())
        .unwrap_or_default();
    let mut inputs: Vec<&[u8]> = files.iter().map(|(_, _, bytes)| bytes.as_slice()).collect();
    inputs.extend(&bound);
    let measured = measure(&inputs);
    let rows: Vec<Row> = files
        .iter()
        .zip(&measured)
        .map(|((name, kind, _), sizes)| Row {
            name: name.clone(),
            kind,
            sizes: *sizes,
        })
        .collect();
    let pre_opt: Option<Vec<(String, Sizes, u64)>> = built.map(|b| before(b, &rows, &measured[files.len()..]));
    println!();
    println!(
        "web: {:<24} {:<13} {:>11} {:>11} {:>11}   before wasm-opt (raw / br)   cargo's .wasm",
        "file", "profile", "raw", "gzip -9", "brotli 11"
    );
    for r in &rows {
        let before = pre_opt.as_ref().and_then(|b| b.iter().find(|(n, _, _)| *n == r.name));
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
            "before_wasm_opt": pre_opt.as_ref().and_then(|b| b.iter().find(|(n, _, _)| *n == r.name))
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
    use super::*;

    /// The pool measures what one by one measures, in the inputs' order, whatever their sizes.
    #[test]
    fn the_pool_measures_as_one_by_one() {
        let inputs: Vec<Vec<u8>> = (0..9u32)
            .map(|k| {
                (0..k * 3_001 + 17)
                    .map(|i| (i.wrapping_mul(2_654_435_761 ^ k) >> 11) as u8 & 0x7f)
                    .collect()
            })
            .collect();
        let refs: Vec<&[u8]> = inputs.iter().map(Vec::as_slice).collect();
        let triple = |s: &Sizes| (s.raw, s.gzip, s.brotli);
        let alone: Vec<(u64, u64, u64)> = refs.iter().map(|b| triple(&Sizes::of(b))).collect();
        assert_eq!(measure(&refs).iter().map(triple).collect::<Vec<_>>(), alone);
        assert!(measure(&[]).is_empty());
    }

    /// A module's sizes before wasm-opt: where wasm-opt ran, its bytes as wasm-bindgen left them; where none ran, the
    /// file's own, the same bytes (as `sizes.json` has always said); cargo's `.wasm` beside them either way.
    #[test]
    fn the_sizes_before_wasm_opt_are_the_bound_modules_or_the_files_own() {
        let sizes = |raw, gzip, brotli| Sizes { raw, gzip, brotli };
        let rows = [
            Row {
                name: String::from("a_bg.wasm"),
                kind: "wasm-machine",
                sizes: sizes(10, 5, 4),
            },
            Row {
                name: String::from("a.js"),
                kind: "glue",
                sizes: sizes(3, 2, 1),
            },
        ];
        let built = |wasm_opt: Option<&str>| Built {
            bound: vec![(String::from("a_bg.wasm"), Some(vec![0; 20]), 33)],
            wasm_opt: wasm_opt.map(str::to_owned),
            graphs_ok: true,
        };
        let flat = |v: Vec<(String, Sizes, u64)>| -> Vec<(String, u64, u64, u64, u64)> {
            v.into_iter().map(|(n, s, c)| (n, s.raw, s.gzip, s.brotli, c)).collect()
        };
        assert_eq!(
            flat(before(&built(None), &rows, &[])),
            [(String::from("a_bg.wasm"), 10, 5, 4, 33)]
        );
        assert_eq!(
            flat(before(
                &built(Some("wasm-opt version 133 (version_133)")),
                &rows,
                &[sizes(20, 9, 7)]
            )),
            [(String::from("a_bg.wasm"), 20, 9, 7, 33)]
        );
    }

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
