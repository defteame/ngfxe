// SPDX-License-Identifier: MPL-2.0

//! `pm read|import` and `fs list|extract|compare`: permanent memory, and a phone's files from every store it keeps them in.
//!
//! A `.pm`'s values are unit data: `pm read` prints each record's area, sub-index, length and shape, never its value,
//! and `pm import` writes them into the flat PMM only (the explicit `--pm` is the consent). A factory die's files are a data
//! package's content, which is private: `fs` lists and writes them locally. `fs list --json` has them twice: the listing's
//! rows, and each file as `ngfxe files list --json` prints it (`ngfxe.files.entry/1`). A line about one file names it by
//! its number, never by its name: a phone's dump names a message by its sender's number.

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use ngfxe_fw_core::Limits;
use ngfxe_fw_core::vocab::count;
use ngfxe_fw_facade::{ExtractSink, SafePath, fm};
use ngfxe_fw_host::{FsSink, FsSinkOptions};
use serde_json::{Value, json};

use crate::io;
use crate::{Ctx, exit, exit_of};

/// `pm`'s commands.
#[derive(Subcommand, Debug)]
pub(crate) enum PmCmd {
    /// A .pm described: its areas and records (lengths and shapes, never values), its faults
    Read {
        /// The .pm
        #[arg(value_name = "FILE")]
        pm: PathBuf,
    },
    /// The flat PMM of an MCU image: a .pm's records written into its store, or a virgin store
    Import(ImportArgs),
}

/// `pm import`'s arguments.
#[derive(Args, Debug)]
pub(crate) struct ImportArgs {
    /// The .pm whose records to write (its values are unit data: they go into the flat image only)
    #[arg(
        long,
        value_name = "FILE",
        conflicts_with = "virgin",
        required_unless_present = "virgin"
    )]
    pm: Option<PathBuf>,
    /// A virgin store: the page table formatted, a synthetic identity
    #[arg(long)]
    virgin: bool,
    /// The decrypted MCU image whose PMM geometry to follow (a host path or a VFS path)
    #[arg(long, value_name = "MCU")]
    image: String,
    /// The SW-type record (4/15): `auto` (the value the image checks for) or a text
    #[arg(long, value_name = "auto|TEXT")]
    sw_type: Option<String>,
    /// The flat PMM to write
    #[arg(short, long = "flat-out", visible_alias = "out", value_name = "FLAT")]
    out: PathBuf,
    /// Replace an existing output
    #[arg(long)]
    replace: bool,
}

/// `fs`'s commands.
#[derive(Subcommand, Debug)]
pub(crate) enum FsCmd {
    /// The files and folders: paths, types, sizes
    List {
        /// A die (a host path or a VFS path)
        #[arg(value_name = "DIE")]
        die: String,
    },
    /// The files written under a directory (never overwriting)
    Extract {
        /// A die
        #[arg(value_name = "DIE")]
        die: String,
        /// The directory
        #[arg(short, long, value_name = "DIR")]
        out: PathBuf,
    },
    /// The files held against a UCP's content list, one by one
    Compare {
        /// A die
        #[arg(value_name = "DIE")]
        die: String,
        /// The UCP: a window image or its Phoenix container
        #[arg(value_name = "UCP")]
        ucp: String,
    },
}

/// `pm …`.
pub(crate) fn pm(cx: &mut Ctx<'_>, cmd: &PmCmd) -> u8 {
    match cmd {
        PmCmd::Read { pm } => read(cx, pm),
        PmCmd::Import(a) => import(cx, a),
    }
}

fn read(cx: &mut Ctx<'_>, path: &Path) -> u8 {
    let text = match io::read(path) {
        Ok(t) => t,
        Err(why) => return cx.fail(exit::REJECTED, &why),
    };
    let pm = ngfxe_fw_facade::pm::read(&text);
    let areas: Vec<Value> = pm
        .area_order()
        .iter()
        .map(|a| {
            json!({"area": a, "bytes": pm.area_bytes(*a), "records": pm.area(*a).map(|r| json!({
                "sub": r.sub, "len": r.len(), "shape": r.shape()})).collect::<Vec<_>>()})
        })
        .collect();
    let faults: Vec<String> = pm
        .malformed
        .iter()
        .map(ngfxe_fw_facade::pm::Fault::tuple_text)
        .collect();
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.pm-view/1",
            "pm": path.display().to_string(),
            "class": pm.class().name(),
            "lines": pm.lines,
            "records": pm.record_count(),
            "payload_bytes": pm.payload_bytes(),
            "well_formed": pm.is_well_formed(),
            "faults": faults,
            "areas": areas,
        }));
    } else {
        cx.line(&format!(
            "{}: {}, {} areas, {} records, {} payload bytes{}",
            path.display(),
            pm.class().name(),
            pm.area_order().len(),
            pm.record_count(),
            pm.payload_bytes(),
            if pm.is_well_formed() { "" } else { " -- MALFORMED" }
        ));
        for f in &faults {
            cx.line(&format!("  fault {f}"));
        }
        for a in pm.area_order() {
            let recs: Vec<String> = pm
                .area(*a)
                .map(|r| format!("{}:{}B {}", r.sub, r.len(), r.shape()))
                .collect();
            cx.line(&format!("  [{a}] {}", recs.join("  ")));
        }
    }
    if pm.is_well_formed() { exit::OK } else { exit::FAILURE }
}

fn import(cx: &mut Ctx<'_>, a: &ImportArgs) -> u8 {
    let mcu = match io::read_input(cx, &a.image) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let opts = ngfxe_fw_facade::pm::ImportOptions {
        sw_type: a.sw_type.as_ref().map(|t| {
            if t == "auto" {
                ngfxe_fw_facade::pm::SwType::Auto
            } else {
                ngfxe_fw_facade::pm::SwType::Text(t.clone())
            }
        }),
        ..ngfxe_fw_facade::pm::ImportOptions::default()
    };
    let written = if let Some(p) = &a.pm {
        let text = match io::read(p) {
            Ok(t) => t,
            Err(why) => return cx.fail(exit::REJECTED, &why),
        };
        ngfxe_fw_facade::pm::import(&mcu, &ngfxe_fw_facade::pm::read(&text), &opts)
    } else {
        ngfxe_fw_facade::pm::virgin(&mcu, &ngfxe_fw_facade::pm::VirginIdentity::default(), &opts)
    };
    let written = match written {
        Ok(w) => w,
        Err(e) => return cx.fail(exit_of(&e), &format!("{e}")),
    };
    if let Err(why) = io::write_file(&a.out, &written.flat, a.replace, cx.allow_git_tree) {
        return cx.fail(exit::FAILURE, &why);
    }
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.pm-import/1",
            "image": a.image,
            "source": if a.virgin { "virgin" } else { "pm" },
            "out": a.out.display().to_string(),
            "base": format!("0x{:08X}", written.base),
            "size": written.flat.len(),
            "sha256": ngfxe_digest::sha256_hex(&written.flat).to_string(),
            "pages": written.pages.len(),
            "records": written.records.len(),
            "warnings": written.warnings.iter().map(|w| json!({"code": w.code, "message": w.message}))
                .collect::<Vec<_>>(),
            "sw_type": written.sw_type.as_ref().map(|s| s.text.clone()),
        }));
    } else {
        cx.line(&format!(
            "flat -> {} (base 0x{:08X}, {} bytes, sha256 {})",
            a.out.display(),
            written.base,
            written.flat.len(),
            ngfxe_digest::sha256_hex(&written.flat)
        ));
        for l in written.summary() {
            cx.line(&l);
        }
    }
    exit::OK
}

/// The files of `bytes`, read from `die`.
fn media<'b>(cx: &mut Ctx<'_>, die: &str, bytes: &'b [u8]) -> Result<fm::Files<'b>, u8> {
    fm::media(bytes).map_err(|e| cx.fail(exit_of(&e), &format!("{die}: {e}")))
}

/// What a line calls the file of `id`, which is never its name.
fn nameless(id: fm::EntryId) -> String {
    let what = if id.is_in_volume() { "file" } else { "object" };
    format!("{what} {}", fm::number(id))
}

/// `fs …`.
pub(crate) fn fs(cx: &mut Ctx<'_>, cmd: &FsCmd) -> u8 {
    match cmd {
        FsCmd::List { die } => list(cx, die),
        FsCmd::Extract { die, out } => extract(cx, die, out),
        FsCmd::Compare { die, ucp } => compare(cx, die, ucp),
    }
}

fn list(cx: &mut Ctx<'_>, die: &str) -> u8 {
    let bytes = match io::read_input(cx, die) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let files = match media(cx, die, &bytes) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let rows = fm::listing(&files);
    if cx.json {
        let files: Vec<fm::Listed> = files.entries().iter().map(Into::into).collect();
        cx.doc(&json!({
            "schema": "ngfxe.fw.fs-list/1",
            "die": die,
            "objects": rows.iter().map(|r| json!({"id": r.id, "path": r.path, "folder": r.folder,
                "size": r.size, "type": r.typ, "time": r.time.map(|t| t.to_string())})).collect::<Vec<_>>(),
            "files": files,
        }));
    } else {
        for r in &rows {
            let kind = if r.folder { "dir " } else { "file" };
            cx.line(&format!("{kind} {:>8}  {}", r.size, r.path));
        }
        cx.line(&count(rows.len(), "object"));
    }
    exit::OK
}

fn extract(cx: &mut Ctx<'_>, die: &str, out: &Path) -> u8 {
    let bytes = match io::read_input(cx, die) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let files = match media(cx, die, &bytes) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let (files, bad) = fm::extraction(&files);
    let mut sink = match FsSink::new(
        out,
        FsSinkOptions {
            allow_git_tree: cx.allow_git_tree,
        },
    ) {
        Ok(s) => s,
        Err(e) => return cx.fail(exit_of(&e), &format!("{}: {e}", out.display())),
    };
    let mut written = 0usize;
    let mut failed = Vec::new();
    let bad: Vec<String> = bad.into_iter().map(nameless).collect();
    for fm::Good { path, id, data } in &files {
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let r = SafePath::new(parts).and_then(|sp| {
            let mut w = sink.create_file(&sp, data.len() as u64)?;
            w.write(data)?;
            w.commit()
        });
        match r {
            Ok(()) => written += 1,
            Err(e) => failed.push(format!("{}: {e}", nameless(*id))),
        }
    }
    if cx.json {
        cx.doc(
            &json!({"schema": "ngfxe.fw.fs-extract/1", "die": die, "out": out.display().to_string(),
                       "extracted": written, "bad": bad, "failed": failed}),
        );
    } else {
        for b in &bad {
            cx.eline(&format!("  bad      {b}"));
        }
        for f in &failed {
            cx.eline(&format!("  failed   {f}"));
        }
        cx.line(&format!(
            "extracted {} -> {}; {} bad, {} failed",
            count(written, "file"),
            out.display(),
            bad.len(),
            failed.len()
        ));
    }
    if failed.is_empty() && bad.is_empty() {
        exit::OK
    } else {
        exit::PARTIAL
    }
}

fn compare(cx: &mut Ctx<'_>, die: &str, ucp: &str) -> u8 {
    let die_b = match io::read_input(cx, die) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let ucp_b = match io::read_input(cx, ucp) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let win = match ngfxe_fw_facade::window::window(ucp_b, &Limits::default()) {
        Ok(w) => w,
        Err(e) => return cx.fail(exit_of(&e), &format!("{ucp}: {e}")),
    };
    let cmp = match fm::compare(&die_b, &win.bytes) {
        Ok(c) => c,
        Err(e) => return cx.fail(exit_of(&e), &format!("{e}")),
    };
    if cx.json {
        cx.doc(
            &json!({"schema": "ngfxe.fw.fm-compare/1", "die": die, "ucp": ucp, "identical": cmp.identical,
                       "bytes": cmp.bytes, "folders": cmp.folders, "problems": cmp.problems, "ok": cmp.ok()}),
        );
    } else {
        for p in &cmp.problems {
            cx.line(p);
        }
        cx.line(&cmp.summary());
    }
    if cmp.ok() { exit::OK } else { exit::FAILURE }
}
