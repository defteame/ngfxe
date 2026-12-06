// SPDX-License-Identifier: MPL-2.0

//! The installer formats on the real installers, as loud-skip tests: every data package installer of `NGFXE_FIRMWARES`
//! and `NGFXE_CORPUS`, and every loose InstallShield set of the corpus, walked by this crate alone (PE, overlay,
//! launcher family, cabinet or record chain, the set, every file's MD5) and compared with
//!
//! - the reference tools' installer extractor: the member list it printed and its summary (extracted, skipped,
//!   failed, MD5 mismatches, name collisions, identical duplicates), derived from this crate's reading, must equal what
//!   it printed, except for the inputs listed in the repository's `tests/golden/python-defects.md` (by input SHA-256:
//!   the reference's wrong result, the right one, why). Its results are kept in `tests/golden/installer-members.tsv`;
//! - the package census (its recorded counts): files, placeholders, aliases, failures, MD5 passes and failures per
//!   installer, and the launcher family by its class. Its digests, names and counts are kept in
//!   `tests/golden/installer-census.tsv`;
//! - the tools anchors: RH-20 DP 7.0's MCU image, RH-20 DP 14.0's MCU image, PPM and UCP of variant `g`, and RM-37
//!   EMEA_APAC 9.0's `.dpc` present with their MD5 verified; the truncated RH-20 DP 4.1 classified, its truncation
//!   reported, no panic;
//! - the factory's six recipes: each installer (by the SHA-256 the catalogue pins, where the firmware library index,
//!   `NGFXE_LIBRARY`, keeps it; a loud skip without it) lists the MCU, PPM and content files its recipe takes,
//!   MD5-verified.
//!
//! Every input is verified before use: loose files against the corpus manifests, archive members against the census's
//! digests (their first 16 hex digits). The installers inside the archive zips (2,236, 77 GB) are the archive tier:
//! ignored unless `NGFXE_REQUIRE_CORPUS` is set or the run passes `--include-ignored`. Nothing is written.

#[path = "support/chunks.rs"]
mod chunks;
#[path = "support/package.rs"]
mod package;

use std::collections::BTreeMap;
use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_digest::{Hex, sha256_hex};
use ngfxe_fmt_installer::isc::{FileState, IsCabinet};
use ngfxe_fw_core::MemberId;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_testkit::corpus::{Corpus, Root};
use ngfxe_testkit::files;
use ngfxe_testkit::golden::{self, repo_file};
use ngfxe_testkit::sums::Sha256Sums;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, require_inputs};
use package::{FileSum, Package, analyse, extractor_view, sum, verdicts_from_sums};

const GOLDEN: &str = "src/firmware-tools/libs/formats/ngfxe-fmt-installer/tests/golden/installer-members.tsv";
const DEFECTS: &str = "tests/golden/python-defects.md";
const CENSUS: &str = "src/firmware-tools/libs/formats/ngfxe-fmt-installer/tests/golden/installer-census.tsv";
/// The manifest of `NGFXE_FIRMWARES`, kept in the corpus.
const FIRMWARE_SUMS: &str = "SHA256SUMS.dct4-firmwares";
/// The defect ids of the reference installer extractor in `tests/golden/python-defects.md`.
const EXTRACT_DEFECTS: &[&str] = &[
    "volumes-by-signature",
    "utf16-names-as-cp1252",
    "damaged-cabinet-aborts",
    "damaged-file-written",
];

/// The corpus installers: family A except the one family-B `.NET` launcher.
const CORPUS_INSTALLERS: &[&str] = &[
    "2-firmware/packages-downloaded/RH-20_DP_ver_4_1_mcusw_04_08-Dec23-132214.exe",
    "2-firmware/packages-downloaded/RH-20_DP_ver_7_0_mcusw_04_08-Mar10-171253.exe",
    "3-loaders-fia/flash_update_01_00_048a.exe",
    "3-loaders-fia/flash_update_02_05.exe",
    "3-loaders-fia/flash_update_02_06_001.exe",
    "3-loaders-fia/flash_update_02_10_000-nov21-075423.exe",
    "3-loaders-fia/flash_update_02_13.exe",
    "3-loaders-fia/flash_update_02_14_001-Apr12-093826.exe",
    "3-loaders-fia/flash_update_03_00_000-Jul02-110703.exe",
    "3-loaders-fia/flash_update_03_19_000-Jan10-232029.exe",
];

/// The loose InstallShield sets of the corpus (directories holding `data1.hdr`).
const CORPUS_SETS: &[&str] = &[
    "1-nokia-internal/faultlog-extracted/prd",
    "2-firmware/extracted/rh20-mcusw-04.07/Disk1",
    "2-firmware/mcusw-workdir/Disk1",
    "3-loaders-fia/cab_flash_update_01_00_048a",
    "3-loaders-fia/cab_flash_update_02_05",
    "3-loaders-fia/cab_flash_update_02_06_001",
    "3-loaders-fia/cab_flash_update_02_10_000-nov21-075423",
    "3-loaders-fia/cab_flash_update_02_13",
    "3-loaders-fia/cab_flash_update_02_14_001-Apr12-093826",
    "3-loaders-fia/cab_flash_update_03_00_000-Jul02-110703",
];

/// The census classes that are PE installers.
const INSTALLER_CLASSES: &[&str] = &[
    "IS-launcher-lenblob-MSCF",
    "IS-plain",
    "IS-plainW",
    "WinZip-SFX",
    "RAR-SFX",
    "top:pe",
];

fn fail<E: std::fmt::Display>(e: E) -> Failed {
    Failed::from(e.to_string())
}

// ---- committed tables ------------------------------------------------------------------------------------------

/// One input's census row: where the archive tier reads it, the census's class for it and what the census's
/// extraction counted (`None` where it read no set).
#[derive(Clone, Debug, Default)]
struct CensusRow {
    /// The zip of the firmware archive the input is a member of (its path under the archive root; empty for an input
    /// that is not), and the member's path in it.
    zip: String,
    member: String,
    class: String,
    nfile: Option<u64>,
    extracted: Option<u64>,
    invalid: Option<u64>,
    links: Option<u64>,
    failed: Option<u64>,
    md5_ok: Option<u64>,
    md5_bad: Option<u64>,
    /// The set's volumes the census counted missing (`data2.cab`: a launcher record the download cut).
    missing: Vec<String>,
}

/// The census by input: the first 16 hex digits of its SHA-256.
type Census = BTreeMap<String, CensusRow>;

/// The census's row of an input by its SHA-256 (hex).
fn census_row<'a>(census: &'a Census, sha256: &str) -> Option<&'a CensusRow> {
    census.get(sha256.get(..16)?)
}

fn load_census() -> Result<Census, String> {
    let text = String::from_utf8(repo_file(CENSUS).map_err(|e| format!("{CENSUS}: {e}"))?)
        .map_err(|e| format!("{CENSUS}: {e}"))?;
    let mut out = BTreeMap::new();
    for f in golden::table(&text, "sha16") {
        let [
            sha16,
            zip,
            member,
            class,
            nfile,
            extracted,
            invalid,
            links,
            failed,
            md5_ok,
            md5_bad,
            missing,
        ] = f.as_slice()
        else {
            return Err(format!("{CENSUS}: `{}` is not twelve columns", f.join("\t")));
        };
        if sha16.len() != 16 || !sha16.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("{CENSUS}: `{sha16}` is not 16 hex digits"));
        }
        let num = |v: &str| v.parse::<u64>().ok();
        let r = CensusRow {
            zip: (*zip).to_owned(),
            member: (*member).to_owned(),
            class: (*class).to_owned(),
            nfile: num(nfile),
            extracted: num(extracted),
            invalid: num(invalid),
            links: num(links),
            failed: num(failed),
            md5_ok: num(md5_ok),
            md5_bad: num(md5_bad),
            missing: missing
                .split(',')
                .filter(|m| !m.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        if out.insert((*sha16).to_owned(), r).is_some() {
            return Err(format!("{CENSUS}: {sha16} has two rows"));
        }
    }
    Ok(out)
}

/// One golden row: what the reference tool printed (`py`), what this crate derives (`rs`, when it differs), the
/// verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
struct GoldenRow {
    py: String,
    rs: String,
    verdict: String,
}

fn load_golden() -> Result<BTreeMap<String, GoldenRow>, String> {
    let bytes = match repo_file(GOLDEN) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("{GOLDEN}: {e}")),
    };
    let text = String::from_utf8(bytes).map_err(|e| format!("{GOLDEN}: {e}"))?;
    let mut out = BTreeMap::new();
    for (no, l) in text.lines().enumerate() {
        if l.starts_with('#') || l.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        let [sha, py, rs, verdict] = f.as_slice() else {
            return Err(format!("{GOLDEN}:{}: not four columns", no + 1));
        };
        if sha == &"sha256" {
            continue;
        }
        let rs = if rs.is_empty() {
            (*py).to_owned()
        } else {
            (*rs).to_owned()
        };
        let row = GoldenRow {
            py: (*py).to_owned(),
            rs,
            verdict: (*verdict).to_owned(),
        };
        if out.insert((*sha).to_owned(), row).is_some() {
            return Err(format!("{GOLDEN}:{}: {sha} repeats", no + 1));
        }
    }
    Ok(out)
}

/// One row of the Python-defect list: the defect id, the reference tool's result, the right one.
#[derive(Clone, Debug)]
struct DefectRow {
    id: String,
    py: String,
    rs: String,
}

/// The rows of `tests/golden/python-defects.md` whose id is one of `ids`: `| <sha256> | <input> | <defect> | <py> |
/// <rs> | why |`.
fn load_defects(ids: &[&str]) -> Result<BTreeMap<String, DefectRow>, String> {
    let bytes = match repo_file(DEFECTS) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("{DEFECTS}: {e}")),
    };
    let text = String::from_utf8(bytes).map_err(|e| format!("{DEFECTS}: {e}"))?;
    let mut out = BTreeMap::new();
    for l in text.lines() {
        let cells: Vec<&str> = l.trim().trim_matches('|').split('|').map(str::trim).collect();
        let Some(sha) = cells.first().map(|c| c.trim_matches('`')) else {
            continue;
        };
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let cell = |i: usize| cells.get(i).map(|c| c.trim_matches('`').to_owned()).unwrap_or_default();
        if !ids.contains(&cell(2).as_str()) {
            continue;
        }
        out.insert(
            sha.to_owned(),
            DefectRow {
                id: cell(2),
                py: cell(3),
                rs: cell(4),
            },
        );
    }
    Ok(out)
}

/// Everything a test compares with, loaded once.
struct Tables {
    census: Census,
    golden: BTreeMap<String, GoldenRow>,
    defects: BTreeMap<String, DefectRow>,
}

// ---- one installer ---------------------------------------------------------------------------------------------

/// Where an installer's bytes come from.
#[derive(Clone, Debug)]
enum Input {
    /// A file of a root, verified against `manifest` (a file of the corpus root).
    File {
        root: Root,
        rel: String,
        manifest: &'static str,
    },
    /// A member of an archive zip, verified against its census digest (its SHA-256's first 16 hex digits).
    Member { zip: String, member: String, sha16: String },
}

impl Input {
    fn label(&self) -> String {
        match self {
            Input::File { root, rel, .. } => format!("{}:{rel}", short(*root)),
            Input::Member { zip, member, .. } => format!("archive:{zip}!{member}"),
        }
    }

    /// The verified bytes.
    fn load(&self) -> Result<Vec<u8>, Failed> {
        match self {
            Input::File { root, rel, manifest } => {
                let c = Corpus::open(*root)
                    .map_err(fail)?
                    .ok_or_else(|| fail(format!("{root:?} vanished")))?;
                let corpus = Corpus::open(Root::Corpus)
                    .map_err(fail)?
                    .ok_or_else(|| fail("the corpus vanished"))?;
                let sums = Sha256Sums::parse(&String::from_utf8_lossy(
                    &corpus.read(manifest).map_err(|e| fail(format!("{manifest}: {e}")))?,
                ))
                .map_err(fail)?;
                c.read_verified(rel, &sums).map_err(fail)
            }
            Input::Member { zip, member, sha16 } => {
                let c = Corpus::open(Root::Firmwares)
                    .map_err(fail)?
                    .ok_or_else(|| fail("the firmware archive vanished"))?;
                let data = files::zip_member(&c.path(zip), member).map_err(fail)?;
                let got = sha256_hex(&data).to_string();
                if got.get(..16) != Some(sha16.as_str()) {
                    return Err(fail(format!(
                        "{zip}!{member}: SHA-256 {got} differs from the census {sha16}"
                    )));
                }
                Ok(data)
            }
        }
    }
}

fn short(r: Root) -> &'static str {
    match r {
        Root::Firmwares => "firmwares",
        Root::Corpus => "corpus",
        _ => "other",
    }
}

/// This crate's result for an input, as a golden cell: the listing's compact form, or `none:<why>`.
fn rs_cell(p: &Result<Package, String>) -> String {
    match p {
        Ok(p) => match extractor_view(p) {
            Some(l) => l.compact(),
            None => match &p.cab {
                Some(Err(_)) => "none:set-header".to_owned(),
                _ => "none:no-set".to_owned(),
            },
        },
        Err(_) => "none:no-launcher".to_owned(),
    }
}

/// Compares one input's result with the golden row and the defect list.
fn compare(k: &mut Checks, t: &Tables, sha: &str, label: &str, rs: &str) -> Result<(), Failed> {
    let golden = t.golden.get(sha);
    let Some(g) = golden else {
        return Err(fail(format!("{label} ({sha}): no row in {GOLDEN}")));
    };
    k.eq(
        &format!("{label}: this crate's result equals its golden row"),
        rs,
        g.rs.as_str(),
    )?;
    match g.verdict.as_str() {
        "same" => k.eq(
            &format!("{label}: as recorded beside the reference tools"),
            g.rs.as_str(),
            g.py.as_str(),
        )?,
        "none" => k.ok(
            &format!("{label}: neither lists members"),
            g.py.starts_with("crash:") && g.rs.starts_with("none:"),
        )?,
        id => {
            let row = t
                .defects
                .get(sha)
                .ok_or_else(|| fail(format!("{label}: verdict {id} but no row for {sha} in {DEFECTS}")))?;
            k.eq(&format!("{label}: the defect row's id"), row.id.as_str(), id)?;
            k.eq(
                &format!("{label}: the defect row's reference result"),
                row.py.as_str(),
                summary(&g.py),
            )?;
            k.eq(
                &format!("{label}: the defect row's right result"),
                row.rs.as_str(),
                summary(&g.rs),
            )?;
        }
    }
    Ok(())
}

/// A golden result as the defect list writes it: the summary without its listing digest (`13.7.50.0.0.0`).
fn summary(v: &str) -> &str {
    match v.rsplit_once(':') {
        Some((head, digest)) if digest.len() == 12 && digest.bytes().all(|b| b.is_ascii_hexdigit()) => head,
        _ => v,
    }
}

/// Compares the set with the package census row, when there is one with counts. Where the census read a damaged file's
/// wrong bytes and counted an MD5 failure, this crate refuses the file (a chunk that does not decode, a size that
/// disagrees): the two agree on the files attempted and the files damaged, and on everything else exactly. Aliases are
/// counted when they read, as the census counted them.
///
/// The census counted a volume whose launcher record the download cut as missing (`data2.cab`) and every file in it
/// failed; this crate, like the reference installer extractor, reads the files before the cut. Those files, each with a
/// passing MD5, are counted here as failed, as the census counted them. Two census rows have counts and such a volume:
/// the RA-8 EMEA 2.1 (31 files) and RA-2 43.1 (42) installers.
fn compare_census(k: &mut Checks, row: &CensusRow, p: &Package, label: &str) -> Result<(), Failed> {
    let Some(cab) = p.set() else {
        return Ok(());
    };
    let Some(extracted) = row.extracted else {
        return Ok(());
    };
    let h = cab.header();
    let mut placeholders = 0u64;
    let mut aliases_read = 0u64;
    let mut broken = 0u64;
    for fd in &h.files {
        match cab.state(fd.index) {
            Some(FileState::Placeholder | FileState::AliasOfPlaceholder) => placeholders += 1,
            Some(FileState::Alias { entry, .. }) => {
                if p.files.get(*entry).is_some_and(Result::is_ok) {
                    aliases_read += 1;
                }
            }
            Some(FileState::BrokenAlias) | None => broken += 1,
            Some(FileState::File { .. }) => {}
        }
    }
    let (pass, bad, _na, unreadable) = verdicts_from_sums(p);
    let listed = cab.entries().len() as u64;
    let failed = unreadable + broken;
    let (c_failed, c_bad) = (row.failed.unwrap_or(0), row.md5_bad.unwrap_or(0));
    // the cut volumes the census counted missing, and the files read from them with a passing MD5
    let missing: Vec<&str> = p
        .cut_media
        .iter()
        .map(String::as_str)
        .filter(|m| row.missing.iter().any(|x| x == m))
        .collect();
    let salvaged = (0..p.files.len())
        .filter(|&i| {
            cab.entry_descriptor(i)
                .is_some_and(|d| missing.contains(&format!("data{}.cab", d.volume).as_str()))
                && md5_passes(p, cab, i)
        })
        .count() as u64;
    let got = (
        u64::from(h.file_count),
        placeholders,
        aliases_read,
        pass - salvaged,
        listed - unreadable + failed,
        failed + bad + salvaged,
    );
    let want = (
        row.nfile.unwrap_or(0),
        row.invalid.unwrap_or(0),
        row.links.unwrap_or(0),
        row.md5_ok.unwrap_or(0),
        extracted + c_failed,
        c_failed + c_bad,
    );
    let why = if salvaged > 0 {
        format!(", {salvaged} files read before the cut in {missing:?} counted failed as the census counted them")
    } else {
        String::new()
    };
    k.eq(
        &format!("{label}: census (files, placeholders, aliases read, MD5 ok, attempted, damaged){why}"),
        got,
        want,
    )
}

/// Whether set entry `i` read and its MD5 passed (a pass of [`verdicts_from_sums`]).
fn md5_passes(p: &Package, cab: &IsCabinet, i: usize) -> bool {
    let want = cab
        .listed_descriptor(i)
        .and_then(|d| d.md5)
        .filter(|m| m.iter().any(|&b| b != 0));
    matches!((p.files.get(i), want), (Some(Ok(s)), Some(w)) if s.md5 == w)
}

/// One installer's test body.
fn installer(k: &mut Checks, t: &Tables, input: &Input) -> Result<(), Failed> {
    let label = input.label();
    let bytes = input.load()?;
    let sha = sha256_hex(&bytes).to_string();
    let src: Source = Memory::source(bytes);
    let c = DefaultCtx::default();
    let p = analyse(src, &c.ctx());
    let rs = rs_cell(&p);
    // the golden comparison first, its verdict returned after the other checks
    let compared = compare(k, t, &sha, &label, &rs);
    if let Some(row) = census_row(&t.census, &sha) {
        // the launcher family agrees with the census class (the census's structural classifier)
        let want = match row.class.as_str() {
            "IS-launcher-lenblob-MSCF" => Some("installer.pftw4"),
            "IS-plain" => Some("installer.is-plain"),
            "IS-plainW" => Some("installer.is-plainw"),
            _ => None,
        };
        let got = p.as_ref().ok().map(|p| p.family);
        k.eq(
            &format!("{label}: launcher family (census class {})", row.class),
            got,
            want,
        )?;
    } else {
        k.ok(&format!("{label}: walked"), true)?;
    }
    if let Ok(p) = &p {
        // no panic, and a set's every listed file was attempted
        if let Some(cab) = p.set() {
            k.eq(
                &format!("{label}: every listed file read"),
                p.files.len(),
                cab.entries().len(),
            )?;
        }
        if let Some(row) = census_row(&t.census, &sha) {
            compare_census(k, row, p, &label)?;
        }
    }
    compared
}

// ---- loose sets ------------------------------------------------------------------------------------------------

/// A loose set read the way the reference extractor read a directory: `data1.hdr`, then `data1.cab`, `data2.cab`, …
/// while they exist (case-insensitively, as on NTFS).
fn loose_set(k: &mut Checks, t: &Tables, corpus: &Corpus, dir: &str) -> Result<(), Failed> {
    let sums = corpus.sums().map_err(fail)?;
    let names: BTreeMap<String, String> = files::list_dir(&corpus.path(dir))
        .map_err(fail)?
        .into_iter()
        .filter(|(_, is_dir)| !is_dir)
        .map(|(n, _)| (n.to_lowercase(), n))
        .collect();
    let rel = |lower: &str| names.get(lower).map(|n| format!("{dir}/{n}"));
    let hdr_rel = rel("data1.hdr").ok_or_else(|| fail(format!("{dir}: no data1.hdr")))?;
    let hdr = corpus.read_verified(&hdr_rel, &sums).map_err(fail)?;
    let sha = sha256_hex(&hdr).to_string();
    let mut vols: Vec<(u32, Source, Option<MemberId>)> = Vec::new();
    for n in 1u32.. {
        let Some(r) = rel(&format!("data{n}.cab")) else {
            break;
        };
        vols.push((n, Memory::source(corpus.read_verified(&r, &sums).map_err(fail)?), None));
    }
    let c = DefaultCtx::default();
    let op = c.ctx();
    let cab = IsCabinet::open(&hdr, vols, &op).map_err(|e| fail(format!("{dir}: {e}")))?;
    let files: Vec<Result<FileSum, String>> = (0..cab.entries().len()).map(|i| sum(&cab, i)).collect();
    let p = Package {
        family: "installer.isc",
        outcome: String::new(),
        diags: Vec::new(),
        media: Vec::new(),
        media_errors: Vec::new(),
        cut_media: Vec::new(),
        cab: Some(Ok(cab)),
        files,
    };
    let listing = extractor_view(&p).ok_or_else(|| fail("no listing"))?;
    let rs = listing.compact();
    k.ok(&format!("{dir}: the set lists files"), !listing.lines.is_empty())?;
    compare(k, t, &sha, &format!("corpus-set:{dir}"), &rs)
}

// ---- anchors ---------------------------------------------------------------------------------------------------

/// The listed file `name` of a package's set: present, readable, its MD5 verified.
fn anchor_file(k: &mut Checks, p: &Package, what: &str, name: &str) -> Result<u64, Failed> {
    let cab = p.set().ok_or_else(|| fail(format!("{what}: no InstallShield set")))?;
    let i = cab
        .entries()
        .iter()
        .position(|e| {
            e.name
                .display()
                .rsplit(['\\', '/'])
                .next()
                .is_some_and(|l| l.eq_ignore_ascii_case(name))
        })
        .ok_or_else(|| fail(format!("{what}: {name} is not listed")))?;
    let sum = p
        .files
        .get(i)
        .cloned()
        .ok_or_else(|| fail("no summary"))?
        .map_err(fail)?;
    let want = cab
        .listed_descriptor(i)
        .and_then(|d| d.md5)
        .ok_or_else(|| fail("no MD5"))?;
    k.eq(
        &format!("{what}: {name} MD5 verified"),
        Hex(&sum.md5).to_string(),
        Hex(&want).to_string(),
    )?;
    Ok(sum.size)
}

fn anchors(k: &mut Checks, firmwares: &Corpus, corpus: &Corpus) -> Result<(), Failed> {
    let c = DefaultCtx::default();
    let op = c.ctx();
    let fsums =
        Sha256Sums::parse(&String::from_utf8_lossy(&corpus.read(FIRMWARE_SUMS).map_err(fail)?)).map_err(fail)?;
    let csums = corpus.sums().map_err(fail)?;
    let open = |root: &Corpus, sums: &Sha256Sums, rel: &str| -> Result<Package, Failed> {
        let b = root.read_verified(rel, sums).map_err(fail)?;
        analyse(Memory::source(b), &op).map_err(fail)
    };
    // RH-20 DP 7.0 (the corpus copy) holds the MCU image dec_0408.bin is decrypted from
    let dp7 = open(corpus, &csums, CORPUS_INSTALLERS[1])?;
    k.eq("rh20-dp7.0: family", dp7.family, "installer.pftw4")?;
    anchor_file(k, &dp7, "rh20-dp7.0", "rh2040pra04.080")?;
    // RH-20 DP 14.0: the MCU image, the PPM and the UCP of variant `g`
    let dp14 = open(
        firmwares,
        &fsums,
        "6220 RH-20/RH-20_DP_ver_14_0_mcusw_06_34-Mar09-141258.exe",
    )?;
    anchor_file(k, &dp14, "rh20-dp14.0", "rh2040pra06.340")?;
    anchor_file(k, &dp14, "rh20-dp14.0 ppm g", "rh2040_06.34g")?;
    anchor_file(k, &dp14, "rh20-dp14.0 ucp g", "rh2040_06.34.ucp_g")?;
    // RM-37 EMEA_APAC 9.0 carries its flash files in flashfiles.dpc (decoded by ngfxe-fmt-dp)
    let emea = open(firmwares, &fsums, "6610i RM-37/RM-37_EMEA_APAC_9.0.exe")?;
    k.eq("rm37-emea-apac-9.0: family", emea.family, "installer.is-plain")?;
    anchor_file(k, &emea, "rm37-emea-apac-9.0", "flashfiles.dpc")?;
    // the truncated RH-20 DP 4.1: classified, its truncation reported, no panic
    let dp41 = open(corpus, &csums, CORPUS_INSTALLERS[0])?;
    k.eq("rh20-dp4.1: family", dp41.family, "installer.pftw4")?;
    k.eq("rh20-dp4.1: outcome", dp41.outcome.as_str(), "Partial")?;
    k.ok(
        "rh20-dp4.1: the cabinet's truncation is diagnosed",
        dp41.diags.iter().any(|d| d.starts_with("CAB")),
    )?;
    Ok(())
}

/// The factory's six recipes: each installer (by its SHA-256, the catalogue's pins, at the path the firmware library
/// index gives it) lists the files the recipe takes from it, MD5-verified (RM-37 04.40's are inside flashfiles.dpc:
/// `ngfxe-fmt-dp`'s corpus test).
fn recipes(k: &mut Checks, firmwares: &Corpus, corpus: &Corpus, at: &[(String, &[&str])]) -> Result<(), Failed> {
    let c = DefaultCtx::default();
    let op = c.ctx();
    let fsums =
        Sha256Sums::parse(&String::from_utf8_lossy(&corpus.read(FIRMWARE_SUMS).map_err(fail)?)).map_err(fail)?;
    for (installer, files) in at {
        let b = firmwares.read_verified(installer, &fsums).map_err(fail)?;
        let p = analyse(Memory::source(b), &op).map_err(fail)?;
        for f in *files {
            anchor_file(k, &p, installer, f)?;
        }
    }
    Ok(())
}

/// The factory recipes: the installer, by its SHA-256 (the catalogue's pins: `ngfxe-products-upp`), and the files the
/// factory takes from it.
const RECIPES: &[(&str, &[&str])] = &[
    (
        "d59095c71d87ef70eb3fcb7ac01644ea50274737d39b4bba90e1f70e64e1b0c8",
        &["rh2040pra04.080", "rh2040_04.08g", "rh2040_04.08.ucp_g"],
    ),
    (
        "72fbd1bc683d1d3d9bc9c9965de74a9a52159b518707fdca79689ac7cc44e9b5",
        &["rh2040pra06.340", "rh2040_06.34g", "rh2040_06.34.ucp_g"],
    ),
    (
        "75ced707fecc4d7aec12475b1dacc47ceec7ecf3684d6e167396a4e521383d7f",
        &["rm-3703.100", "rm-3703.10c", "rm-3703.10.ucp_c"],
    ),
    (
        "91145f6124ba1b6281a9578b74e82295d7a601383d86bbe8640a699b16ba05ea",
        &["rm-3704.100", "rm-3704.10c", "rm-3704.10.ucp_c"],
    ),
    (
        "4dc06278cdc2ba20bd012bfb2cd4b4bb35e0d78578f6e940c1f6024c2fa4ca1d",
        &["rm-3704.200", "rm-3704.20c", "rm-3704.20.ucp_c"],
    ),
    (
        "abef2755c46d773bbc3599062270149f5c77d41479969a085ef4fcf0ee160ca4",
        &["flashfiles.dpc"],
    ),
];

/// [`RECIPES`]' installers where the firmware library index keeps them, or why not (a loud skip's words).
fn recipes_located() -> Result<Vec<(String, &'static [&'static str])>, String> {
    let mut out = Vec::new();
    for (sha, files) in RECIPES {
        match ngfxe_testkit::corpus::library_located(Root::Firmwares, sha)? {
            Some(rel) => out.push((rel, *files)),
            None => {
                return Err(format!(
                    "NGFXE_LIBRARY: no index, or it holds no installer {}",
                    &sha[..16]
                ));
            }
        }
    }
    Ok(out)
}
// ---- the golden and the defect list agree ----------------------------------------------------------------------

fn tables_agree(k: &mut Checks, t: &Tables) -> Result<(), Failed> {
    for (sha, d) in &t.defects {
        let g = t
            .golden
            .get(sha)
            .ok_or_else(|| fail(format!("{DEFECTS}: {sha} has no row in {GOLDEN}")))?;
        k.eq(&format!("{sha}: defect id"), d.id.as_str(), g.verdict.as_str())?;
    }
    for (sha, g) in &t.golden {
        let known = matches!(g.verdict.as_str(), "same" | "none") || t.defects.contains_key(sha);
        k.ok(&format!("{sha}: verdict {} is documented", g.verdict), known)?;
        if g.verdict == "same" {
            k.eq(
                &format!("{sha}: a `same` row has one result"),
                g.rs.as_str(),
                g.py.as_str(),
            )?;
        }
    }
    Ok(())
}

// ---- registration ----------------------------------------------------------------------------------------------

fn main() {
    let tables = match (load_census(), load_golden(), load_defects(EXTRACT_DEFECTS)) {
        (Ok(census), Ok(golden), Ok(defects)) => Arc::new(Tables {
            census,
            golden,
            defects,
        }),
        (a, b, c) => {
            let why = [a.err(), b.err(), c.err()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("; ");
            trial::run(vec![Trial::test("installer trials: tables", move || {
                Err(Failed::from(why))
            })]);
        }
    };
    let mut trials = Vec::new();
    {
        let t = Arc::clone(&tables);
        trials.push(Trial::test(
            "golden: installer-members.tsv and python-defects.md agree",
            move || {
                let mut k = Checks::new("golden");
                tables_agree(&mut k, &t)?;
                k.finish()
            },
        ));
    }
    trials.push(trial::root_trial(
        "anchors: RH-20 DP 7.0 and 14.0 MD5-verified, RM-37 EMEA_APAC 9.0's flashfiles.dpc present, DP 4.1 classified",
        Root::Firmwares,
        &[],
        |firmwares, k| {
            let corpus = Corpus::open(Root::Corpus)
                .map_err(fail)?
                .ok_or_else(|| fail("NGFXE_CORPUS is absent"))?;
            anchors(k, firmwares, &corpus)
        },
    ));
    // the factory's six recipes, their installers where the firmware library index keeps them
    let name = "recipes: the factory's six installers list the files their recipes take, MD5-verified";
    trials.push(match recipes_located() {
        Err(why) => trial::absent(name, &why),
        Ok(at) => trial::root_trial(name, Root::Firmwares, &[], move |firmwares, k| {
            let corpus = Corpus::open(Root::Corpus)
                .map_err(fail)?
                .ok_or_else(|| fail("NGFXE_CORPUS is absent"))?;
            recipes(k, firmwares, &corpus, &at)
        }),
    });
    // the loose installers of NGFXE_FIRMWARES, from its manifest (kept in the corpus), one per digest
    match (Corpus::open(Root::Corpus), Corpus::open(Root::Firmwares)) {
        (Ok(Some(corpus)), Ok(Some(_))) => {
            let manifest = corpus
                .read(FIRMWARE_SUMS)
                .map_err(|e| e.to_string())
                .and_then(|b| Sha256Sums::parse(&String::from_utf8_lossy(&b)).map_err(|e| e.to_string()));
            match manifest {
                Ok(sums) => {
                    let mut seen = BTreeMap::new();
                    for (rel, digest) in sums.entries() {
                        if !rel.to_ascii_lowercase().ends_with(".exe") || seen.insert(*digest, ()).is_some() {
                            continue;
                        }
                        let input = Input::File {
                            root: Root::Firmwares,
                            rel: rel.to_owned(),
                            manifest: FIRMWARE_SUMS,
                        };
                        trials.push(installer_trial(&tables, input, false));
                    }
                    // the archive tier: every installer inside the archive zips, one per digest (a row of the
                    // census each), verified against its census digest
                    for (sha16, r) in &tables.census {
                        if !r.zip.to_ascii_lowercase().ends_with(".zip")
                            || !INSTALLER_CLASSES.contains(&r.class.as_str())
                        {
                            continue;
                        }
                        let input = Input::Member {
                            zip: r.zip.clone(),
                            member: r.member.clone(),
                            sha16: sha16.clone(),
                        };
                        trials.push(installer_trial(&tables, input, true));
                    }
                }
                Err(e) => trials.push(Trial::test("installers: NGFXE_FIRMWARES manifest", move || {
                    Err(Failed::from(e))
                })),
            }
        }
        (Err(e), _) | (_, Err(e)) => {
            let msg = e.to_string();
            trials.push(Trial::test("installers: the data roots", move || {
                Err(Failed::from(msg))
            }));
        }
        _ => trials.push(trial::absent(
            "installers: every data package installer of the archive",
            "NGFXE_CORPUS and NGFXE_FIRMWARES",
        )),
    }
    // the corpus installers and loose sets
    for rel in CORPUS_INSTALLERS {
        let input = Input::File {
            root: Root::Corpus,
            rel: (*rel).to_owned(),
            manifest: "SHA256SUMS",
        };
        let t = Arc::clone(&tables);
        trials.push(trial::root_trial(
            &format!("installer {}", input.label()),
            Root::Corpus,
            &[rel],
            move |_, k| installer(k, &t, &input),
        ));
    }
    for dir in CORPUS_SETS {
        let t = Arc::clone(&tables);
        trials.push(trial::root_trial(
            &format!("is-set corpus:{dir}"),
            Root::Corpus,
            &[&format!("{dir}/data1.hdr")],
            move |c, k| loose_set(k, &t, c, dir),
        ));
    }
    trial::run(trials);
}

/// A test over one installer of a present root; archive-tier ones are ignored unless required or included.
fn installer_trial(tables: &Arc<Tables>, input: Input, archive_tier: bool) -> Trial {
    let t = Arc::clone(tables);
    let label = input.label();
    let heavy = archive_tier && !require_inputs();
    let name = if heavy {
        format!("installer {label} [archive tier: NGFXE_REQUIRE_CORPUS or --include-ignored]")
    } else {
        format!("installer {label}")
    };
    Trial::test(name, move || {
        let mut k = Checks::new(&label);
        installer(&mut k, &t, &input)?;
        k.finish()
    })
    .with_kind("NGFXE_FIRMWARES")
    .with_ignored_flag(heavy)
}
