// SPDX-License-Identifier: MPL-2.0

//! `archive.zip` and `archive.rar` on the real archives, as loud-skip tests. The corpus's two RAR 4 archives (product
//! files): every member read through the RAR reader (RAR 2.9's coder on all of them) must pass its `RarCrc`, and the
//! listing is the one bsdtar (libarchive 3.8.9) prints (its counts here). The zips: each zip's listing (names, sizes,
//! CRC-32s, in central-directory order) must equal the `zip` crate's (the oracle), and every member read through this
//! crate must pass its `ZipCrc`. The corpus zips run by default; the 195 zips of the firmware archive (77 GB) are the
//! archive tier, ignored unless `NGFXE_REQUIRE_CORPUS` is set or the run passes `--include-ignored`, and their listings
//! are also checked against the package census's member rows (`tests/golden/census-members.tsv`). Every zip is verified
//! against its manifest before use.

use std::collections::BTreeSet;
use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_archive::rar::{Method, RarContainer};
use ngfxe_fmt_archive::zip::ZipContainer;
use ngfxe_fw_core::Verdict;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_testkit::corpus::{Corpus, Root};
use ngfxe_testkit::files;
use ngfxe_testkit::fw::{self, Listed};
use ngfxe_testkit::golden::{self, repo_file};
use ngfxe_testkit::sums::Sha256Sums;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, require_inputs};

const CENSUS: &str = "src/firmware-tools/libs/formats/ngfxe-fmt-archive/tests/golden/census-members.tsv";
const FIRMWARE_SUMS: &str = "SHA256SUMS.dct4-firmwares";

/// The corpus zips.
const CORPUS_ZIPS: &[&str] = &[
    "1-nokia-internal/Accessories_FaultLog_Module_Install_2.13.zip",
    "1-nokia-internal/FaultLog_File_Process_Installer_1.08.zip",
    "1-nokia-internal/phoenix_internal_rd_a04_11_000.zip",
];

/// The corpus's RAR archives: each with its members' count and how many are compressed (bsdtar's listing).
const CORPUS_RARS: &[(&str, usize, usize)] = &[("4-pm-files/All_PM.rar", 62, 61), ("4-pm-files/Rh-59.rar", 1, 1)];

/// One RAR archive: its members' count, its compressed members' count, every member's `RarCrc`.
fn rar_trial(k: &mut Checks, label: &str, bytes: Vec<u8>, members: usize, compressed: usize) -> Result<(), Failed> {
    let d = DefaultCtx::default();
    let c = RarContainer::open(&Memory::source(bytes), &d.ctx()).map_err(fail)?;
    let l = &c.listing().members;
    k.eq(&format!("{label}: members"), l.len(), members)?;
    k.eq(
        &format!("{label}: compressed by RAR 2.9's coder"),
        l.iter().filter(|m| matches!(m.method, Method::Rar29 { .. })).count(),
        compressed,
    )?;
    let r = fw::Reader::new(&c);
    for (i, m) in l.iter().enumerate() {
        if m.dir {
            continue;
        }
        let crc = m.crc.ok_or_else(|| fail(format!("{label}!{}: no CRC-32", m.name)))?;
        let v = r
            .verify(i, Listed::Crc32(crc), &d.ctx())
            .map_err(|e| fail(format!("{label}!{}: {e}", m.name)))?;
        k.eq(&format!("{label}!{}: RarCrc", m.name), v, Verdict::Pass)?;
    }
    Ok(())
}

fn fail<E: std::fmt::Display>(e: E) -> Failed {
    Failed::from(e.to_string())
}

/// One zip: the listing against the `zip` crate, every member's CRC; `census` names the members the census lists
/// for it (the archive zips).
fn zip_trial(
    k: &mut Checks,
    label: &str,
    bytes: Vec<u8>,
    oracle: Vec<(String, u64, u32)>,
    census: Option<&BTreeSet<String>>,
) -> Result<(), Failed> {
    let src: Source = Memory::source(bytes);
    let d = DefaultCtx::default();
    let c = ZipContainer::open(&src, &d.ctx()).map_err(fail)?;
    let ours: Vec<(String, u64, u32)> = c
        .directory()
        .members
        .iter()
        .map(|m| (m.name.display().to_owned(), m.size, m.crc32))
        .collect();
    k.eq(
        &format!("{label}: listing (name, size, CRC-32) = the zip crate's"),
        &ours,
        &oracle,
    )?;
    if let Some(census) = census {
        let files: BTreeSet<String> = ours
            .iter()
            .filter(|m| !m.0.ends_with('/'))
            .map(|m| m.0.clone())
            .collect();
        let missing: Vec<&String> = census.difference(&files).collect();
        k.ok(
            &format!("{label}: every census member is listed (missing: {missing:?})"),
            missing.is_empty(),
        )?;
    }
    let r = fw::Reader::new(&c);
    for (i, m) in c.directory().members.iter().enumerate() {
        if m.is_dir() {
            continue;
        }
        let v = r
            .verify(i, Listed::Crc32(m.crc32), &d.ctx())
            .map_err(|e| fail(format!("{label}!{}: {e}", m.name.display())))?;
        k.eq(&format!("{label}!{}: ZipCrc", m.name.display()), v, Verdict::Pass)?;
    }
    Ok(())
}

/// The census's member names per archive zip (the zip's path under the archive root).
fn census_members() -> Result<std::collections::BTreeMap<String, BTreeSet<String>>, String> {
    let text = String::from_utf8(repo_file(CENSUS).map_err(|e| format!("{CENSUS}: {e}"))?)
        .map_err(|e| format!("{CENSUS}: {e}"))?;
    let mut out: std::collections::BTreeMap<String, BTreeSet<String>> = std::collections::BTreeMap::new();
    for f in golden::table(&text, "zip") {
        let [zip, member] = f.as_slice() else {
            return Err(format!("{CENSUS}: `{}` is not two columns", f.join("\t")));
        };
        out.entry((*zip).to_owned()).or_default().insert((*member).to_owned());
    }
    Ok(out)
}

fn main() {
    let mut trials = Vec::new();
    for &(rel, members, compressed) in CORPUS_RARS {
        trials.push(trial::root_trial(
            &format!("rar corpus:{rel}"),
            Root::Corpus,
            &[rel, "SHA256SUMS"],
            move |c, k| {
                let sums = c.sums().map_err(fail)?;
                let bytes = c.read_verified(rel, &sums).map_err(fail)?;
                rar_trial(k, rel, bytes, members, compressed)
            },
        ));
    }
    for rel in CORPUS_ZIPS {
        trials.push(trial::root_trial(
            &format!("zip corpus:{rel}"),
            Root::Corpus,
            &[rel, "SHA256SUMS"],
            move |c, k| {
                let sums = c.sums().map_err(fail)?;
                let bytes = c.read_verified(rel, &sums).map_err(fail)?;
                let oracle = files::zip_listing(&c.path(rel)).map_err(fail)?;
                zip_trial(k, rel, bytes, oracle, None)
            },
        ));
    }
    // the archive tier: the firmware archive's zips, from its manifest (kept in the corpus)
    let census = match census_members() {
        Ok(c) => Arc::new(c),
        Err(e) => {
            trials.push(Trial::test("zip archive: census", move || Err(Failed::from(e))));
            trial::run(trials);
        }
    };
    match (Corpus::open(Root::Corpus), Corpus::open(Root::Firmwares)) {
        (Ok(Some(corpus)), Ok(Some(_))) => {
            let sums = corpus
                .read(FIRMWARE_SUMS)
                .map_err(|e| e.to_string())
                .and_then(|b| Sha256Sums::parse(&String::from_utf8_lossy(&b)).map_err(|e| e.to_string()));
            match sums {
                Ok(sums) => {
                    let heavy = !require_inputs();
                    let zips: Vec<String> = sums
                        .entries()
                        .map(|(p, _)| p.to_owned())
                        .filter(|p| p.to_ascii_lowercase().ends_with(".zip"))
                        .collect();
                    let sums = Arc::new(sums);
                    for rel in zips {
                        let name = format!(
                            "zip archive:{rel}{}",
                            if heavy {
                                " [archive tier: NGFXE_REQUIRE_CORPUS or --include-ignored]"
                            } else {
                                ""
                            }
                        );
                        let (sums, census) = (Arc::clone(&sums), Arc::clone(&census));
                        let label = rel.clone();
                        trials.push(
                            Trial::test(name, move || {
                                let mut k = Checks::new(&label);
                                let fw = Corpus::open(Root::Firmwares)
                                    .map_err(fail)?
                                    .ok_or_else(|| fail("NGFXE_FIRMWARES vanished"))?;
                                let bytes = fw.read_verified(&label, &sums).map_err(fail)?;
                                let oracle = files::zip_listing(&fw.path(&label)).map_err(fail)?;
                                zip_trial(&mut k, &label, bytes, oracle, census.get(&label))?;
                                k.finish()
                            })
                            .with_kind("NGFXE_FIRMWARES")
                            .with_ignored_flag(heavy),
                        );
                    }
                }
                Err(e) => trials.push(Trial::test("zip archive: manifest", move || Err(Failed::from(e)))),
            }
        }
        (Err(e), _) | (_, Err(e)) => {
            let msg = e.to_string();
            trials.push(Trial::test("zip archive: the data roots", move || {
                Err(Failed::from(msg))
            }));
        }
        _ => trials.push(trial::absent(
            "zip archive: every zip of the firmware archive",
            "NGFXE_CORPUS and NGFXE_FIRMWARES",
        )),
    }
    trial::run(trials);
}
