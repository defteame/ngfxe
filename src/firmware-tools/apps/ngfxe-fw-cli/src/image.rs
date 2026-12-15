// SPDX-License-Identifier: MPL-2.0

//! `identify`, `extract`, `decrypt`: what an input is, its entries written out, a Phoenix MCU container's plaintext or
//! a data file's of its build (MCU image facts are in [`crate::mcu`]).
//!
//! The MCU facts' fields print in the canonical text the MCU facts' golden hashes (values recorded on the reference
//! implementation): `identify --json`'s `mcu.e1` carries `ident`, `entry` and `ppm` (`mcu landmarks --json`'s `e1` the
//! rest), and `tests/cli.rs` holds them to the recorded values.

use std::path::Path;

use ngfxe_fw_core::vocab::count;
use ngfxe_fw_core::{Error, KeyState, Limits, OpCtx, Verdict};
use ngfxe_fw_facade::decrypt::{DecryptOpts, checksum_closes, decrypt_file};
use ngfxe_fw_facade::identify::{hex32, outcome_text};
use ngfxe_fw_facade::phoenix::FlashFile;
use ngfxe_fw_facade::window::window_of;
use ngfxe_fw_host::{FsSink, FsSinkOptions};
use ngfxe_fw_kb::ciphers::Oracle;
use ngfxe_fw_proto::identify::{ChecksumFacts, IdentifyRecord, IdentityFacts, PackFacts, TikuFacts};
use serde_json::{Value, json};

use crate::io::{self, Opened};
use crate::{Ctx, exit, exit_of};

/// One input's record ([`ngfxe_fw_facade::identify::record`], the DTO every surface shows) and its `--json` value.
fn identify_one(o: &Opened, c: &OpCtx<'_>) -> Result<(IdentifyRecord, Value), Error> {
    let r = ngfxe_fw_facade::identify::record(&o.session, o.node, &o.label, c)?;
    // the record is strings, numbers and lists: its value form cannot fail
    let v = serde_json::to_value(&r).map_err(|_| Error::Internal)?;
    Ok((r, v))
}

/// An optional field as the text form prints it: its text, else `null`.
fn or_null(v: Option<&str>) -> &str {
    v.unwrap_or("null")
}

/// An optional number as the text form prints it: its digits, else `null`.
fn num_or_null(v: Option<u64>) -> String {
    v.map_or_else(|| "null".to_owned(), |n| n.to_string())
}

fn identify_text(cx: &mut Ctx<'_>, r: &IdentifyRecord) {
    cx.line(&r.input);
    cx.line(&format!(
        "  format   {}  outcome {}",
        or_null(r.format.as_deref()),
        r.outcome
    ));
    if let Some(size) = r.size {
        cx.line(&format!("  bytes    {size}  sha256 {}", or_null(r.sha256.as_deref())));
    }
    if let Some(p) = &r.phoenix {
        cx.line(&format!(
            "  phoenix  {} · {} records · C2 {} · C3 {} · CPU {} + {}",
            p.role,
            p.records,
            or_null(p.c2.as_deref()),
            // the tokens as a JSON list
            serde_json::to_string(&p.c3).unwrap_or_default(),
            or_null(p.cpu_base.as_deref()),
            num_or_null(p.cpu_len)
        ));
    }
    if let Some(m) = &r.mcu {
        match &m.identity {
            IdentityFacts::Found {
                va,
                version,
                date,
                product,
            } => cx.line(&format!("  identity {product} {version} {date} (block {va})")),
            IdentityFacts::Error { error } => cx.line(&format!("  identity {error}")),
        }
        cx.line(&format!(
            "  entry    {} (word {})  span {} bytes  PPM base {}",
            or_null(m.entry.target.as_deref()),
            or_null(m.entry.word.as_deref()),
            m.span,
            or_null(m.ppm_base.as_deref())
        ));
        if let ChecksumFacts::Computed {
            stored,
            computed,
            verdict,
            ..
        } = &m.checksum
        {
            cx.line(&format!("  checksum stored {stored} computed {computed} {verdict}"));
        }
    }
    if let Some(t) = &r.tiku {
        identify_tiku(cx, t);
    }
    if let Some(p) = &r.pack {
        identify_pack(cx, p);
    }
}

/// A decrypted TIKU image's lines: its identity, its header's window, entry and end, its DSP programs one a line.
fn identify_tiku(cx: &mut Ctx<'_>, t: &TikuFacts) {
    let s = |v: Option<&str>| v.unwrap_or("-").to_owned();
    let range = |v: Option<&[String; 2]>| v.map_or_else(|| "-".to_owned(), |[a, z]| format!("{a}..{z}"));
    if t.version.is_none() {
        cx.line("  identity no identity block");
    } else {
        cx.line(&format!(
            "  identity {} {} {} · {}",
            s(t.product.as_deref()),
            s(t.version.as_deref()),
            s(t.date.as_deref()),
            t.designators.join(" ")
        ));
    }
    cx.line(&format!(
        "  tiku     window {} · entry {} · end {} · C-DSP range {}",
        range(t.window.as_ref()),
        s(t.entry.as_deref()),
        s(t.end.as_deref()),
        range(t.cdsp_range.as_ref())
    ));
    for p in &t.programs {
        cx.line(&format!(
            "  dsp      {} {}..{} · {} bytes · {}",
            p.slot, p.start, p.end, p.len, p.rule
        ));
    }
}

/// A pack's lines: what it is, then a language pack's languages one per line, in order: the pack's name, Nokia's number,
/// and the tools' table's tag, English name and own name (or that the table lacks it).
fn identify_pack(cx: &mut Ctx<'_>, p: &PackFacts) {
    if p.kind == "content" {
        cx.line(&format!("  pack     content · {} files", num_or_null(p.files)));
        return;
    }
    cx.line(&format!(
        "  pack     language {} · {} languages · banner {}",
        p.letter.as_deref().unwrap_or("(no letter)"),
        p.languages.len(),
        p.banner.join(" | ")
    ));
    for l in &p.languages {
        let named = match &l.tag {
            None => "(not in the tools' table)".to_owned(),
            Some(tag) => format!(
                "{tag} {} · {}",
                l.english.as_deref().unwrap_or_default(),
                l.own.as_deref().unwrap_or_default()
            ),
        };
        cx.line(&format!("  language {} 0x{:02X} {named}", l.name, l.id));
    }
}

/// `identify`.
pub(crate) fn identify(cx: &mut Ctx<'_>, inputs: &[String]) -> u8 {
    let d = io::ctx(&cx.keys);
    let c = d.ctx();
    let mut records = Vec::new();
    let mut code = exit::OK;
    for input in inputs {
        let r = io::open(input, &c).and_then(|o| identify_one(&o, &c));
        match r {
            Ok((r, v)) => {
                if !cx.json {
                    identify_text(cx, &r);
                }
                records.push(v);
            }
            Err(e) => {
                let e_code = exit_of(&e);
                // one target: its exit; several: a partial job
                code = if inputs.len() == 1 { e_code } else { exit::PARTIAL };
                let why = cx.keys.explain(&e);
                if !cx.json {
                    cx.eline(&format!("ngfxe-fw: {input}: {why}"));
                }
                records.push(json!({"input": input, "error": why, "exit": e_code}));
            }
        }
    }
    if cx.json {
        cx.doc(&json!({"schema": "ngfxe.fw.identify/1", "records": records}));
    }
    code
}

/// `extract`.
pub(crate) fn extract(cx: &mut Ctx<'_>, input: &str, out: &Path, flat: bool) -> u8 {
    let d = io::ctx(&cx.keys);
    let c = d.ctx();
    let o = match io::open(input, &c) {
        Ok(o) => o,
        Err(e) => {
            let why = cx.keys.explain(&e);
            return cx.fail(exit_of(&e), &format!("{input}: {why}"));
        }
    };
    let mut sink = match FsSink::new(
        out,
        FsSinkOptions {
            allow_git_tree: cx.allow_git_tree,
        },
    ) {
        Ok(s) => s,
        Err(e) => return cx.fail(exit_of(&e), &format!("{}: {e}", out.display())),
    };
    let opts = extract_opts(flat);
    match o.session.extract(o.node, &opts, &mut sink, &c) {
        Ok(m) => {
            let bytes: u64 = m.files.iter().map(|f| f.size).sum();
            if cx.json {
                cx.doc(&json!({
                    "schema": "ngfxe.fw.extract/1",
                    "input": input,
                    "out": out.display().to_string(),
                    "extracted": m.files.iter().filter(|f| f.same_as.is_none()).count(),
                    "identical_dupes": m.files.iter().filter(|f| f.same_as.is_some()).count(),
                    "skipped": m.skipped.len(),
                    "bytes": bytes,
                    "files": m.files.iter().map(|f| json!({"path": f.path, "size": f.size,
                        "sha256": ngfxe_digest::Hex(&f.sha256).to_string(), "same_as": f.same_as})).collect::<Vec<_>>(),
                    "skips": m.skipped.iter().map(|s| json!({"name": s.name, "reason": s.reason.to_string()}))
                        .collect::<Vec<_>>(),
                }));
            } else {
                for s in &m.skipped {
                    cx.eline(&format!("  skipped  {}: {}", s.name, s.reason));
                }
                cx.line(&format!(
                    "extracted {}, {bytes} bytes -> {}; {} skipped",
                    count(m.files.len(), "file"),
                    out.display(),
                    m.skipped.len()
                ));
            }
            if m.skipped.is_empty() { exit::OK } else { exit::PARTIAL }
        }
        Err(e) => {
            let why = cx.keys.explain(&e);
            cx.fail(exit_of(&e), &format!("{input}: {why}"))
        }
    }
}

fn extract_opts(flat: bool) -> ngfxe_fw_facade::ExtractOpts {
    ngfxe_fw_facade::ExtractOpts {
        layout: if flat {
            ngfxe_fw_facade::ExtractLayout::Flat
        } else {
            ngfxe_fw_facade::ExtractLayout::Tree
        },
    }
}

/// A user key file: four hex digits (a DCT4Crypt basecode), surrounding whitespace ignored. Secret: read into memory,
/// never printed.
fn user_key(path: &Path) -> Result<ngfxe_fw_crypt::Key, String> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("--key-file {}: {e}", path.display()))?;
    let t = t.trim();
    if t.len() != 4 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("--key-file {}: not four hex digits", path.display()));
    }
    u16::from_str_radix(t, 16)
        .map(ngfxe_fw_crypt::Key::new)
        .map_err(|_| format!("--key-file {}: not four hex digits", path.display()))
}

/// `decrypt`.
pub(crate) fn decrypt(cx: &mut Ctx<'_>, input: &str, out: &Path, key_file: Option<&Path>, replace: bool) -> u8 {
    let bytes = match io::read_input(cx, input) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let sha = ngfxe_digest::sha256(&bytes);
    let container = match FlashFile::parse(bytes, &Limits::default()) {
        Ok(c) => c,
        Err(e) => return cx.fail(exit::REJECTED, &format!("{input}: not a Phoenix flash container ({e})")),
    };
    let user = match key_file.map(user_key).transpose() {
        Ok(k) => k,
        Err(why) => return cx.fail(exit::USAGE, &why),
    };
    let opts = DecryptOpts { user };
    let dec = match decrypt_file(&container, &opts) {
        Ok(x) => x,
        Err(e) => {
            if cx.json {
                cx.doc(
                    &json!({"schema": "ngfxe.fw.decrypt/1", "input": input, "error": e.to_string(),
                               "exit": exit_of(&e)}),
                );
            }
            return cx.fail(exit_of(&e), &format!("{input}: refused: {e}"));
        }
    };
    if let Err(why) = io::write_file(out, &dec.plain, replace, cx.allow_git_tree) {
        return cx.fail(exit::FAILURE, &why);
    }
    let method = match &dec.report.key {
        KeyState::Recovered(m) => m.id(),
        other => other.id(),
    };
    let checksum = dec
        .report
        .steps
        .iter()
        .find(|s| matches!(s.oracle, Oracle::McuChecksum | Oracle::WindowSum))
        .map(|s| s.verdict);
    let ladder: Vec<Value> = dec
        .report
        .steps
        .iter()
        .map(|s| json!({"check": s.oracle.name(), "verdict": s.verdict.name()}))
        .collect();
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.decrypt/1",
            "input": input,
            "container": {"records": dec.records, "role": dec.role.name(), "sha256": ngfxe_digest::Hex(&sha).to_string()},
            "image": {"base": hex32(dec.base), "len": dec.plain.len(), "sha256": ngfxe_digest::sha256_hex(&dec.plain).to_string()},
            "key": {"method": method},
            "ladder": ladder,
            "outcome": outcome_text(&dec.report.outcome),
            "output": out.display().to_string(),
        }));
    } else {
        cx.line(&format!("decrypted  {input} -> {}", out.display()));
        cx.line(&format!(
            "  container {} records · sha256 {}",
            dec.records,
            ngfxe_digest::Hex(&sha)
        ));
        cx.line(&format!(
            "  image     base {} · {} B · sha256 {}",
            hex32(dec.base),
            dec.plain.len(),
            ngfxe_digest::sha256_hex(&dec.plain)
        ));
        cx.line(&format!("  key       <private>  method {method}"));
        cx.line(&format!(
            "  ladder    {}",
            dec.report
                .steps
                .iter()
                .map(|s| format!("{} {}", s.oracle.name(), s.verdict.name()))
                .collect::<Vec<_>>()
                .join(" · ")
        ));
    }
    if checksum == Some(Verdict::Fail) {
        exit::FAILURE
    } else {
        exit::OK
    }
}

/// `decrypt --mcu`: `input`, a data file of the build whose MCU image's container is `mcu`, in plaintext from its own
/// base.
pub(crate) fn decrypt_data(cx: &mut Ctx<'_>, input: &str, mcu: &str, out: &Path, replace: bool) -> u8 {
    let mut files = Vec::with_capacity(2);
    for name in [mcu, input] {
        let bytes = match io::read_input(cx, name) {
            Ok(b) => b,
            Err(code) => return code,
        };
        match FlashFile::parse(bytes, &Limits::default()) {
            Ok(c) => files.push(c),
            Err(e) => return cx.fail(exit::REJECTED, &format!("{name}: not a Phoenix flash container ({e})")),
        }
    }
    let [main, data] = files.as_slice() else {
        return cx.fail(exit::FAILURE, "two containers are read");
    };
    let image = match decrypt_file(main, &DecryptOpts::default()) {
        Ok(d) => d,
        Err(e) => return cx.fail(exit_of(&e), &format!("{mcu}: refused: {e}")),
    };
    let cipher = checksum_closes(&image.report).then(|| image.data_cipher()).flatten();
    let Some(cipher) = cipher else {
        return cx.fail(
            exit::REJECTED,
            &format!("{mcu}: no verified image of a build that enciphers its data files"),
        );
    };
    let (base, plain) = match cipher.decrypt(data) {
        Ok(Some(d)) => d,
        Ok(None) => {
            return cx.fail(
                exit::REJECTED,
                &format!("{input}: the phone reads it in the clear: the file is plaintext as it is"),
            );
        }
        Err(e) => return cx.fail(exit_of(&e), &format!("{input}: {e}")),
    };
    // where its window starts, in a pack
    let window = match window_of(data.bytes.clone(), &Limits::default(), || Some(cipher)) {
        Ok(w) => w.base,
        Err(_) => None,
    };
    if let Err(why) = io::write_file(out, &plain, replace, cx.allow_git_tree) {
        return cx.fail(exit::FAILURE, &why);
    }
    let (records, role) = (data.model.records().len(), data.model.role.name());
    let (container, sha) = (ngfxe_digest::sha256_hex(&data.bytes), ngfxe_digest::sha256_hex(&plain));
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.decrypt/1",
            "input": input,
            "mcu": mcu,
            "container": {"records": records, "role": role, "sha256": container.to_string()},
            "image": {"base": hex32(base), "len": plain.len(), "sha256": sha.to_string()},
            "key": {"method": "build"},
            "window": window.map(hex32),
            "output": out.display().to_string(),
        }));
    } else {
        cx.line(&format!("decrypted  {input} -> {}", out.display()));
        cx.line(&format!("  container {records} records · sha256 {container}"));
        cx.line(&format!(
            "  image     base {} · {} B · sha256 {sha}",
            hex32(base),
            plain.len()
        ));
        cx.line("  key       <private>  its build's");
        match window {
            Some(at) => cx.line(&format!("  window    a pack's, from {}", hex32(at))),
            None => cx.line("  window    none: another build's file, or no pack"),
        }
    }
    exit::OK
}
