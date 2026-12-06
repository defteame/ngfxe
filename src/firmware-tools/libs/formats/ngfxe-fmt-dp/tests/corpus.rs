// SPDX-License-Identifier: MPL-2.0

//! The data package formats on real packages, as loud-skip tests:
//!
//! - `.dpc` members: the member list (names and sizes, in order) and every member's bytes this crate decodes must
//!   equal what the reference tools listed and wrote, except for the inputs listed in `tests/golden/python-defects.md`;
//!   a `.dpc` whose stream is corrupt (a damaged download's, its MD5 failed in the installer) is `damaged` on both
//!   sides: its directory lists, and neither hands out a member. The reference tools' results are kept in
//!   `tests/golden/dpc-members.tsv` (by `.dpc` SHA-256). Input: the corpus `archive.dpc`.
//! - The variant resolver against the product codes' resolution: every product code of RH-20 `rh20_408` (the
//!   corpus's extracted product folder) resolves to the MCU, PPM and content files resolved independently of this
//!   crate and kept in `tests/golden/rh20-0408-resolution.tsv`, all present;
//! - the factory's recipes (the catalogue's pins, `BuildPins::members`): rh20-0408's variant `g` resolves to the
//!   recipe's MCU, PPM and content files.
//!
//! Inputs are verified against the corpus manifests before use.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ngfxe_bytes::{Memory, NoDrive, Source};
use ngfxe_digest::{Hex, Sha256, sha256_hex};
use ngfxe_fmt_dp::dpc::DpcContainer;
use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::manifest::{ProductCodeIni, ProductTypeIni, is_code_file_name, product_type_file_name};
use ngfxe_fmt_dp::resolve::{Folder, VariantSelector, resolve};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{EntrySource, Produced};
use ngfxe_fw_core::format::Container;
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::files;
use ngfxe_testkit::golden::{self, repo_file};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};

const GOLDEN: &str = "src/firmware-tools/libs/formats/ngfxe-fmt-dp/tests/golden/dpc-members.tsv";
const DEFECTS: &str = "tests/golden/python-defects.md";
/// rh20_408's product codes, each with the files its variant resolves to.
const RH20_408_RESOLUTION: &str = "src/firmware-tools/libs/formats/ngfxe-fmt-dp/tests/golden/rh20-0408-resolution.tsv";
/// The 7z signature (a 7z-format `.dpc` is `archive.7z`'s).
const SEVEN_Z: &[u8] = b"7z\xBC\xAF\x27\x1C";

/// The corpus `.dpc` (RH-20 MCU 05.15).
const CORPUS_DPC: &str = "2-firmware/extracted/rh20-mcusw-05.15/archive.dpc";
/// The corpus product folder extracted from `rh20_408.exe`.
const RH20_408_FOLDER: &str = "2-firmware/extracted/rh20-mcusw-04.08";

fn fail<E: std::fmt::Display>(e: E) -> Failed {
    Failed::from(e.to_string())
}

fn ctx() -> DefaultCtx {
    DefaultCtx::default()
}

// ---- the .dpc decode -------------------------------------------------------------------------------------------

/// A `.dpc` decoded by this crate: the members `(name, size)` in order and each member's SHA-256, or `None` when
/// the stream is damaged (the decoder rejects it, so no member's bytes are handed out).
struct Decoded {
    members: Vec<(String, u64)>,
    digests: Option<Vec<[u8; 32]>>,
}

/// Opens and fully decodes a `.dpc`, hashing each member as the stream passes (never holding the whole output).
fn decode(bytes: Vec<u8>) -> Result<Decoded, Failed> {
    let src: Source = Memory::source(bytes);
    let d = ctx();
    let c = DpcContainer::open(&src, &d.ctx()).map_err(fail)?;
    let dir = c.directory().clone();
    let members: Vec<(String, u64)> = dir
        .members
        .iter()
        .map(|m| (m.name.display().to_owned(), m.size))
        .collect();
    let EntrySource::Stream(mut spec) = c.shared_stream(0, &d.ctx()).map_err(fail)? else {
        return Err(fail("the solid stream is not progressive"));
    };
    let mut p = spec.factory.build(&NoDrive).map_err(fail)?;
    let mut digests = Vec::with_capacity(members.len());
    let mut idx = 0usize;
    let mut left = members.first().map_or(0, |m| m.1);
    let mut sha = Sha256::new();
    let mut produced = 0u64;
    // members of size 0 at the start
    while idx < members.len() && left == 0 {
        digests.push(core::mem::take(&mut sha).finalize());
        idx += 1;
        left = members.get(idx).map_or(0, |m| m.1);
    }
    loop {
        let r = p.produce(
            &mut |mut b| {
                produced += b.len() as u64;
                while !b.is_empty() {
                    let n = (left as usize).min(b.len());
                    let (head, rest) = b.split_at(n);
                    sha.update(head);
                    left -= n as u64;
                    b = rest;
                    while left == 0 && idx < members.len() {
                        digests.push(core::mem::take(&mut sha).finalize());
                        idx += 1;
                        left = members.get(idx).map_or(0, |m| m.1);
                        if idx >= members.len() {
                            break;
                        }
                    }
                    if idx >= members.len() && !b.is_empty() {
                        return Err(ngfxe_bytes::IoError::Decode {
                            codec: "lzma-alone",
                            input_offset: 0,
                            produced,
                        });
                    }
                }
                Ok(())
            },
            &NoDrive,
        );
        match r {
            Ok(Produced::Done) => break,
            Ok(_) => {}
            // a corrupt stream (a damaged download's `.dpc`, its MD5 failed in the installer): the decoder
            // rejects it and no member is handed out; the reference tools stopped on it too (`LZMAError`)
            Err(ngfxe_bytes::IoError::Decode { .. }) => {
                return Ok(Decoded { members, digests: None });
            }
            Err(e) => return Err(fail(e)),
        }
    }
    if produced != spec.len || digests.len() != members.len() {
        return Err(fail(format!(
            "decoded {produced} of {} bytes, {} of {} members",
            spec.len,
            digests.len(),
            members.len()
        )));
    }
    Ok(Decoded {
        members,
        digests: Some(digests),
    })
}

impl Decoded {
    /// The listing's compact form: `members.total:<12 hex of the listing digest>`.
    fn listing(&self) -> String {
        let mut h = Sha256::new();
        for (n, s) in &self.members {
            h.update(format!("{n}\t{s}\n").as_bytes());
        }
        let total: u64 = self.members.iter().map(|m| m.1).sum();
        format!(
            "{}.{}:{}",
            self.members.len(),
            total,
            &Hex(&h.finalize()).to_string()[..12]
        )
    }

    /// The content digest the extractor's output would have: per written file name (the last member of a name
    /// wins, as the reference tools overwrote), sorted, `name\tsha256\n`, hashed; `damaged` when the stream is.
    fn written(&self) -> String {
        let Some(digests) = &self.digests else {
            return "damaged".to_owned();
        };
        let mut by: BTreeMap<String, [u8; 32]> = BTreeMap::new();
        for ((n, _), d) in self.members.iter().zip(digests) {
            let leaf = n.rsplit(['\\', '/']).next().unwrap_or(n).to_lowercase();
            by.insert(leaf, *d);
        }
        let mut h = Sha256::new();
        for (n, d) in &by {
            h.update(format!("{n}\t{}\n", Hex(d)).as_bytes());
        }
        Hex(&h.finalize()).to_string()[..12].to_owned()
    }
}

// ---- committed tables ------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct GoldenRow {
    py_list: String,
    py_written: String,
    rs_list: String,
    rs_written: String,
    verdict: String,
}

fn load_golden() -> Result<BTreeMap<String, GoldenRow>, String> {
    let bytes = match repo_file(GOLDEN) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("{GOLDEN}: {e}")),
    };
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let mut out = BTreeMap::new();
    for l in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        let [sha, py_list, py_written, rs_list, rs_written, verdict] = f.as_slice() else {
            return Err(format!("{GOLDEN}: `{l}` is not six columns"));
        };
        if *sha == "sha256" {
            continue;
        }
        let or = |a: &str, b: &str| if a.is_empty() { b.to_owned() } else { a.to_owned() };
        out.insert(
            (*sha).to_owned(),
            GoldenRow {
                py_list: (*py_list).to_owned(),
                py_written: (*py_written).to_owned(),
                rs_list: or(rs_list, py_list),
                rs_written: or(rs_written, py_written),
                verdict: (*verdict).to_owned(),
            },
        );
    }
    Ok(out)
}

/// The defect ids of `tests/golden/python-defects.md` by input SHA-256.
fn load_defects() -> Result<BTreeMap<String, String>, String> {
    let bytes = match repo_file(DEFECTS) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("{DEFECTS}: {e}")),
    };
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    Ok(text
        .lines()
        .filter_map(|l| {
            let cells: Vec<&str> = l.trim().trim_matches('|').split('|').map(str::trim).collect();
            let sha = cells.first()?.trim_matches('`');
            let id = cells.get(2).map(|c| c.trim_matches('`').to_owned()).unwrap_or_default();
            // only the reference `.dpc` extractor's rows: the other tools' rows key other inputs
            (sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) && id == DPC_DEFECT)
                .then(|| (sha.to_owned(), id))
        })
        .collect())
}

/// The defect id of the reference `.dpc` extractor in `tests/golden/python-defects.md`.
const DPC_DEFECT: &str = "dpc-properties-refused";

struct Tables {
    golden: BTreeMap<String, GoldenRow>,
    defects: BTreeMap<String, String>,
}

// ---- one .dpc --------------------------------------------------------------------------------------------------

/// Compares a `.dpc`'s `bytes` with its golden row.
fn dpc_members(k: &mut Checks, t: &Tables, label: &str, bytes: Vec<u8>) -> Result<(), Failed> {
    let sha = sha256_hex(&bytes).to_string();
    if bytes.starts_with(SEVEN_Z) {
        // a 7z-format `.dpc` (148 in the archive) is `archive.7z`'s (ngfxe-fmt-archive): dp.dpc does not claim it, and
        // the reference tools refused it too
        let p = ngfxe_fw_core::format::Probe {
            head: bytes.get(..bytes.len().min(64 * 1024)).unwrap_or_default(),
            tail: &[],
            len: bytes.len() as u64,
            name: None,
            parent: None,
            siblings: &ngfxe_fw_core::format::NoSiblings,
        };
        let mut claims = Vec::new();
        ngfxe_fw_core::format::Format::probe(&ngfxe_fmt_dp::dpc::DpcFormat, &p, &mut claims);
        k.ok(&format!("{label}: a 7z-format .dpc is not dp.dpc's"), claims.is_empty())?;
        return Ok(());
    }
    let dec = decode(bytes)?;
    k.ok(&format!("{label}: members decoded"), !dec.members.is_empty())?;
    let (rs_list, rs_written) = (dec.listing(), dec.written());
    let golden = t.golden.get(&sha);
    let Some(g) = golden else {
        return Err(fail(format!("{label} ({sha}): no row in {GOLDEN}")));
    };
    k.eq(&format!("{label}: listing"), rs_list.as_str(), g.rs_list.as_str())?;
    k.eq(
        &format!("{label}: member bytes"),
        rs_written.as_str(),
        g.rs_written.as_str(),
    )?;
    if g.verdict == "same" {
        k.eq(
            &format!("{label}: as recorded beside the reference tools"),
            (&g.rs_list, &g.rs_written),
            (&g.py_list, &g.py_written),
        )?;
    } else {
        k.eq(
            &format!("{label}: the defect is documented"),
            t.defects.get(&sha),
            Some(&g.verdict),
        )?;
    }
    Ok(())
}

// ---- the resolver ----------------------------------------------------------------------------------------------

/// One product code's resolution: `(code, mcu, ppm, content, present)`.
type ResolutionRow = (String, String, String, String, bool);

/// A resolution golden's rows (`code`, `mcu`, `ppm`, `content`, `present`: `yes` or `no`), in its order.
fn resolution_rows(golden: &str) -> Result<Vec<ResolutionRow>, Failed> {
    let text = String::from_utf8(repo_file(golden).map_err(|e| fail(format!("{golden}: {e}")))?).map_err(fail)?;
    golden::table(&text, "code")
        .map(|f| match f.as_slice() {
            [code, mcu, ppm, content, present] => Ok((
                (*code).to_owned(),
                (*mcu).to_owned(),
                (*ppm).to_owned(),
                (*content).to_owned(),
                *present == "yes",
            )),
            _ => Err(fail(format!("{golden}: `{}` is not five columns", f.join("\t")))),
        })
        .collect()
}

/// A product folder: its file names and the bytes of its INIs.
struct ProductFolder {
    names: Vec<String>,
    inis: BTreeMap<String, Vec<u8>>,
}

impl ProductFolder {
    /// Every file under `dir` (product-relative, `/`-separated); INIs read.
    fn from_dir(dir: &Path) -> Result<ProductFolder, Failed> {
        let mut names = Vec::new();
        let mut inis = BTreeMap::new();
        for (rel, path) in files::walk(dir).map_err(fail)? {
            if rel.to_ascii_lowercase().ends_with(".ini") {
                inis.insert(rel.to_ascii_lowercase(), files::read(&path).map_err(fail)?);
            }
            names.push(rel);
        }
        Ok(ProductFolder { names, inis })
    }

    /// The product-type INI for `pt`, found by name anywhere in the folder.
    fn type_ini(&self, pt: &str) -> Option<ProductTypeIni> {
        let want = product_type_file_name(pt);
        self.inis
            .iter()
            .find(|(n, _)| n.rsplit('/').next() == Some(want.as_str()))
            .and_then(|(_, b)| ProductTypeIni::from_ini(&Ini::parse(b)))
    }

    /// The product-code INI for `code`.
    fn code_ini(&self, code: &str) -> Option<ProductCodeIni> {
        let want = format!("{code}.ini");
        self.inis
            .iter()
            .find(|(n, _)| n.rsplit('/').next() == Some(want.as_str()))
            .and_then(|(_, b)| ProductCodeIni::from_ini(&Ini::parse(b)))
    }

    /// The product folder's own names, relative to it: the directory of the type INI (or of the first code INI)
    /// is the folder, as Phoenix installs a DP's product files under `Products\<type>\`.
    fn product_names(&self, pt: &str) -> Vec<String> {
        let want = product_type_file_name(pt);
        let anchor = self
            .inis
            .keys()
            .find(|n| n.rsplit('/').next() == Some(want.as_str()))
            .or_else(|| self.inis.keys().find(|n| is_code_file_name(n)));
        let prefix = anchor
            .and_then(|a| a.rsplit_once('/').map(|(d, _)| format!("{d}/")))
            .unwrap_or_default();
        self.names
            .iter()
            .filter_map(|n| {
                let lower = n.to_ascii_lowercase();
                lower
                    .starts_with(&prefix)
                    .then(|| n.get(prefix.len()..).unwrap_or_default().to_owned())
            })
            .collect()
    }
}

/// Resolves every row of the DP `label`'s resolution golden `golden` against `folder` (plus `extra` names, e.g. `.dpc`
/// members) and compares with the row, resolved for that DP alone; a minor DP's `base` (its major) supplies the type
/// INI and code INIs it lacks, and with the base's files as the lower layer every variant must then be complete.
fn resolve_rows(
    k: &mut Checks,
    label: &str,
    golden: &str,
    pt: &str,
    folder: &ProductFolder,
    extra: &[String],
    base: Option<&ProductFolder>,
) -> Result<usize, Failed> {
    let rows = resolution_rows(golden)?;
    k.ok(&format!("{label}: resolution rows"), !rows.is_empty())?;
    // the DP's own layers (each row resolved for its DP alone), and with a minor DP's base below them
    let mut names = folder.product_names(pt);
    names.extend(extra.iter().cloned());
    let f = Folder::new(names.clone());
    let stacked = base.map(|b| {
        let mut all = b.product_names(pt);
        all.extend(names);
        Folder::new(all)
    });
    let t = folder
        .type_ini(pt)
        .or_else(|| base.and_then(|b| b.type_ini(pt)))
        .ok_or_else(|| fail(format!("{label}: no {}", product_type_file_name(pt))))?;
    for (code, mcu, ppm, content, present) in &rows {
        let v = folder.code_ini(code).or_else(|| base.and_then(|b| b.code_ini(code)));
        let s = resolve(&t, v.as_ref(), &VariantSelector::Code(code.clone()), &f);
        let name = |x: &Option<String>| {
            x.as_deref()
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_lowercase()
        };
        k.eq(
            &format!("{label} {code}: MCU, PPM, content"),
            (name(&s.mcu.expected), name(&s.ppm.expected), name(&s.content.expected)),
            (mcu.to_lowercase(), ppm.to_lowercase(), content.to_lowercase()),
        )?;
        k.eq(
            &format!("{label} {code}: all flash files present"),
            s.complete(),
            *present,
        )?;
        if let Some(stacked) = &stacked {
            let s = resolve(&t, v.as_ref(), &VariantSelector::Code(code.clone()), stacked);
            k.ok(&format!("{label} {code}: complete over its base DP"), s.complete())?;
        }
    }
    Ok(rows.len())
}

/// A factory recipe: the selector resolves to the three files the recipe names, all present.
fn recipe(
    k: &mut Checks,
    name: &str,
    folder: &ProductFolder,
    pt: &str,
    extra: &[String],
    sel: &VariantSelector,
    want: [&str; 3],
) -> Result<(), Failed> {
    let mut names = folder.product_names(pt);
    names.extend(extra.iter().cloned());
    let f = Folder::new(names);
    let t = folder
        .type_ini(pt)
        .ok_or_else(|| fail(format!("{name}: no {}", product_type_file_name(pt))))?;
    let v = match sel {
        VariantSelector::Code(c) => folder.code_ini(c),
        VariantSelector::Letter(_) => None,
    };
    let s = resolve(&t, v.as_ref(), sel, &f);
    let file = |x: &Option<String>| {
        x.as_deref()
            .unwrap_or("")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_lowercase()
    };
    k.eq(
        &format!("{name}: the recipe's MCU, PPM and content"),
        [file(&s.mcu.file), file(&s.ppm.file), file(&s.content.file)],
        want.map(str::to_owned),
    )?;
    k.ok(&format!("{name}: every flash file present"), s.complete())
}

// ---- registration ----------------------------------------------------------------------------------------------

fn main() {
    let tables = match (load_golden(), load_defects()) {
        (Ok(golden), Ok(defects)) => Arc::new(Tables { golden, defects }),
        (a, b) => {
            let why = [a.err(), b.err()].into_iter().flatten().collect::<Vec<_>>().join("; ");
            trial::run(vec![Trial::test("dp trials: tables", move || Err(Failed::from(why)))]);
        }
    };
    let mut trials = Vec::new();
    {
        let t = Arc::clone(&tables);
        trials.push(trial::root_trial(
            "dpc: the corpus archive.dpc lists and decodes as recorded",
            Root::Corpus,
            &[CORPUS_DPC, "SHA256SUMS"],
            move |c, k| {
                let sums = c.sums().map_err(fail)?;
                let b = c.read_verified(CORPUS_DPC, &sums).map_err(fail)?;
                dpc_members(k, &t, CORPUS_DPC, b)
            },
        ));
    }
    trials.push(trial::root_trial(
        "resolve: every product code of rh20_408 resolves as the table recorded (corpus product folder)",
        Root::Corpus,
        &[&format!("{RH20_408_FOLDER}/rh_20.ini")],
        |c, k| {
            let folder = ProductFolder::from_dir(&c.path(RH20_408_FOLDER))?;
            // every code INI in the folder has a row, and every row a code INI
            let codes = folder.inis.keys().filter(|n| is_code_file_name(n)).count();
            let n = resolve_rows(k, "rh20_408", RH20_408_RESOLUTION, "RH-20", &folder, &[], None)?;
            k.eq("rh20_408: code INIs = table rows", codes, n)?;
            // the factory's rh20-0408 recipe: variant `g`
            recipe(
                k,
                "rh20-0408",
                &folder,
                "RH-20",
                &[],
                &VariantSelector::Letter("g".into()),
                ["rh2040pra04.080", "rh2040_04.08g", "rh2040_04.08.ucp_g"],
            )
        },
    ));
    trial::run(trials);
}
