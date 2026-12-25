// SPDX-License-Identifier: MPL-2.0

//! A package's variants and its packs' languages (firmware tier; skipped without the library or the corpus):
//!
//! - every registered build's package, checked against its pin's size and SHA-256: its variants
//!   (`ngfxe_fw_facade::package::variants`) held to `tests/golden/package-variants.tsv` (counts, the entry the recipe
//!   lays, and a SHA-256 of the listing, so no group or file name is in git), every entry complete. A package without a
//!   product-type file has the row `no-type-file` (the 3220's 06.22 package, whose type file is in no member
//!   \[C:run\]). An early package's table (one laid without a content, the 8310's first) is read in its product's own
//!   folder, as the factory reads it. Of a build of two installers (the 6600's) both are read, the second one's entries
//!   after the first one's, as the apps list them;
//! - the names table (`ngfxe-fw-kb`'s `languages`) against every language pack in those packages and the corpus. A pack
//!   its build keeps enciphered is read with the build's main image, through the table of variants.
//!
//! A trial's name has its build's family, by which the gate runs the families behind a feature of their own.
//!
//! `NGFXE_TRIAL_RECORD`: a directory to re-record the golden into.

use std::collections::{BTreeSet, VecDeque};

use ngfxe_bytes::Memory;
use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::{FilePin, ImageRole};
use ngfxe_digest::sha256_hex;
use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fmt_ppm::model::{Ppm, magic};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{Error, FormatId, Limits, NodeId};
use ngfxe_fw_facade::package::{self, PackageVariant};
use ngfxe_fw_facade::phoenix::FlashFile;
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_kb::languages::{pack_language, pack_language_numbered};
use ngfxe_testkit::golden;
use ngfxe_testkit::sums::sha16;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;

const GOLDEN: &str = include_str!("../golden/package-variants.tsv");

/// How deep the walk for packs descends through transport containers.
const DEPTH: usize = 8;

/// The languages of one language pack: `(name, id)` in its order.
type Languages = Vec<(String, u32)>;

/// Whether a node of `format` may be a language pack: a Phoenix container or a PPM window.
fn pack_format(format: FormatId) -> bool {
    [ngfxe_fmt_phoenix::ids::FAMILY, ngfxe_fmt_ppm::ids::FAMILY].contains(&format.family())
}

/// A node's language pack: a Phoenix container whose CPU space is a language pack's window, or such a window itself.
fn pack_languages(s: &Session, n: NodeId, format: FormatId) -> Option<Languages> {
    let b = package::bytes(s, n).ok()?;
    let w = if format.family() == ngfxe_fmt_phoenix::ids::FAMILY {
        let c = FlashFile::parse(b, &Limits::default()).ok()?;
        if !matches!(c.model.role, FlashContent::Ppm | FlashContent::PpmLe) {
            return None;
        }
        c.flash_cpu_bytes().ok()?.1
    } else if magic(&b).is_some() {
        b
    } else {
        return None;
    };
    let p = Ppm::parse(&w).ok()?;
    if p.header.is_ucp() {
        return None;
    }
    let l = ngfxe_fw_facade::window::languages(&p);
    Some(l.into_iter().map(|l| (l.name, l.id)).collect())
}

/// Every language pack under `root`, breadth first through transport containers (installers, archives, `.dpc`),
/// directories and views: `(where, languages)`.
fn packs_under(s: &Session, root: NodeId, label: &str) -> Vec<(String, Languages)> {
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let mut out = Vec::new();
    let mut q = VecDeque::from([(root, 0usize)]);
    while let Some((n, depth)) = q.pop_front() {
        let Ok(path) = s.path_of(n) else { continue };
        let seg = package::last_segment(path.as_str()).to_owned();
        if depth > DEPTH || seg.starts_with("@flash") {
            continue;
        }
        let format = s.interpretation(n, &ctx).ok().flatten().map(|c| c.format);
        let bytes = s.node(n).is_ok_and(|x| x.source.is_some());
        // a transport container by its format's declaration; else the root, a view or a directory
        let transport = match format.and_then(|f| package::transport(s, f)) {
            Some(t) => t,
            None => depth == 0 || seg.starts_with('@') || !bytes,
        };
        if transport {
            if let Ok(kids) = s.children(n, &ctx) {
                q.extend(kids.iter().map(|k| (*k, depth + 1)));
            }
        } else if bytes
            && let Some(f) = format.filter(|f| pack_format(*f))
            && let Some(l) = pack_languages(s, n, f)
        {
            out.push((format!("{label}!{seg}"), l));
        }
    }
    out
}

/// The language packs of a file of `bytes` named `name`: a pack itself, or the packs inside it.
fn packs_of(bytes: Vec<u8>, name: &str) -> Vec<(String, Languages)> {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let Ok(root) = s.open_source(Memory::source(bytes), name, &ctx) else {
        return Vec::new();
    };
    let format = s.interpretation(root, &ctx).ok().flatten().map(|c| c.format);
    match format {
        Some(f) if pack_format(f) => pack_languages(&s, root, f)
            .map(|l| vec![(name.to_owned(), l)])
            .unwrap_or_default(),
        Some(f) if package::transport(&s, f) == Some(true) => packs_under(&s, root, name),
        _ => Vec::new(),
    }
}

/// The table's verdict on the packs: one check, failing with every name it lacks and every id other than its row's.
fn names_held(c: &mut Checks, what: &str, packs: &[(String, Languages)]) -> Result<(), Failed> {
    let mut lacking: BTreeSet<String> = BTreeSet::new();
    for (at, langs) in packs {
        for (name, id) in langs {
            match pack_language(name) {
                None => {
                    lacking.insert(format!("{name} (id 0x{id:02X}, in {at}): not in the table"));
                }
                Some(r) if pack_language_numbered(name, *id).is_none() => {
                    lacking.insert(format!(
                        "{name} (id 0x{id:02X}, in {at}): the table's id is 0x{:02X}",
                        r.id
                    ));
                }
                Some(_) => {}
            }
        }
    }
    c.ok(&format!("{what}: language packs found"), !packs.is_empty())?;
    if lacking.is_empty() {
        c.ok(&format!("{what}: every language named by the table"), true)
    } else {
        Err(fail(format!(
            "{what}: {} name(s) the table lacks or numbers otherwise:\n  {}",
            lacking.len(),
            lacking.into_iter().collect::<Vec<_>>().join("\n  ")
        )))
    }
}

/// The listing, one line per entry, whose SHA-256 the golden holds.
fn listing_text(v: &[PackageVariant]) -> String {
    let opt = |o: &Option<String>| o.clone().unwrap_or_else(|| "-".to_owned());
    v.iter()
        .map(|e| {
            let rows: Vec<String> = e
                .rows
                .iter()
                .map(|r| format!("{}={}", r.code, r.group.as_deref().unwrap_or("-")))
                .collect();
            let langs: Vec<String> = e.languages.iter().map(|l| format!("{}:{}", l.name, l.id)).collect();
            format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                opt(&e.code),
                rows.join(","),
                opt(&e.mcu),
                opt(&e.version),
                opt(&e.container),
                opt(&e.ppm),
                opt(&e.content),
                opt(&e.letter),
                langs.join(","),
                e.content_files.map_or_else(|| "-".to_owned(), |n| n.to_string()),
                e.complete
            )
        })
        .collect()
}

/// The golden's row of `build`.
fn golden_row(build: &str) -> Option<&'static str> {
    GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("build\t") && !l.trim().is_empty())
        .find(|l| l.split('\t').next() == Some(build))
}

/// The package `pin` at `rel` in the library, held to its pin, and its file name.
fn pinned(fw: &Corpus, build: &str, pin: &FilePin, rel: &str, c: &mut Checks) -> Result<(Vec<u8>, String), Failed> {
    let bytes = fw.read(rel).map_err(fail)?;
    let what = |x: &str| format!("{build}: {}: {x}", pin.name);
    c.eq(&what("its size"), bytes.len() as u64, pin.digest.size)?;
    c.eq(
        &what("its SHA-256"),
        sha256_hex(&bytes).to_string(),
        pin.digest.sha256.to_owned(),
    )?;
    Ok((bytes, rel.rsplit('/').next().unwrap_or(rel).to_owned()))
}

/// One registered build's package (`rel`, and `second`: its variants' own, where it has one): its variants against the
/// golden, its packs against the table.
fn package_trial(build: &'static str, rel: &str, second: Option<&str>, c: &mut Checks) -> Result<(), Failed> {
    let (product, b) = CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build}: not registered")))?;
    let pins = b.pins.ok_or_else(|| fail(format!("{build}: no pins")))?;
    let fw = Corpus::open(Root::Firmwares)
        .map_err(fail)?
        .ok_or_else(|| fail("the firmware library vanished"))?;
    let (bytes, name) = pinned(&fw, build, &pins.package, rel, c)?;
    let second = match (&pins.variant_package, second) {
        (Some(pin), Some(rel)) => Some(pinned(&fw, build, pin, rel, c)?),
        _ => None,
    };

    // the variants
    let s = Session::new(Config::default(), HostServices::default()).map_err(fail)?;
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s
        .open_source(Memory::source(bytes.clone()), &name, &ctx)
        .map_err(fail)?;
    let early = [ImageRole::Ucp, ImageRole::ContentImage]
        .iter()
        .all(|role| pins.member(*role).is_none());
    let at = if early {
        package::product_folder(&s, root, product.designator, &ctx).map_err(fail)?
    } else {
        None
    };
    // the packs the table reads, with their build's main image where they are enciphered
    let mut packs: Vec<(String, Languages)> = Vec::new();
    let table = package::variants(&s, at.unwrap_or(root), product.designator, &ctx).and_then(|mut v| {
        let own = v.len();
        if let Some((bytes, name)) = &second {
            let beside = s.open_source(Memory::source(bytes.clone()), name, &ctx)?;
            let member = pins.member(ImageRole::Ppm).ok_or(Error::NotFound)?;
            let at = at.unwrap_or(root);
            v.extend(package::variants_beside(
                &s,
                beside,
                member,
                at,
                product.designator,
                &ctx,
            )?);
        }
        Ok((v, own))
    });
    let row = match table {
        Err(Error::NotFound) => format!("{build}\tno-type-file\t-\t-\t-\t-\t-\t-"),
        Err(e) => return Err(fail(format!("{build}: {e}"))),
        Ok((v, own)) => {
            packs.extend(v.iter().enumerate().map(|(i, e)| {
                // the installer whose table the variant is of
                let of = second.as_ref().filter(|_| i >= own).map_or(&name, |(_, n)| n);
                let languages = e.languages.iter().map(|l| (l.name.clone(), l.id)).collect();
                (format!("{of}!{}", e.ppm.as_deref().unwrap_or("-")), languages)
            }));
            let member = |role: ImageRole| pins.members.iter().find(|(r, _)| *r == role).map(|(_, m)| *m);
            let same = |a: &Option<String>, b: Option<&str>| match (a.as_deref(), b) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (None, None) => true,
                _ => false,
            };
            let reference = v
                .iter()
                .find(|e| {
                    same(&e.mcu, member(ImageRole::Mcu))
                        && same(&e.ppm, member(ImageRole::Ppm))
                        && same(&e.content, member(ImageRole::Ucp))
                })
                .ok_or_else(|| fail(format!("{build}: no entry lays the recipe's members")))?;
            if let Some(code) = product.reference_variant.and_then(|r| r.code.value()) {
                c.ok(
                    &format!("{build}: the product's reference code {code} is a row of the recipe's entry"),
                    reference.codes().any(|k| k == code),
                )?;
            }
            for e in &v {
                c.ok(
                    &format!(
                        "{build}: entry {} is complete",
                        e.code.as_deref().or(e.letter.as_deref()).unwrap_or("-")
                    ),
                    e.complete,
                )?;
            }
            let by_code = v.iter().filter(|e| e.code.is_some()).count();
            let rows: usize = v.iter().map(|e| e.rows.len()).sum();
            format!(
                "{build}\t{}\t{by_code}\t{}\t{rows}\t{}\t{}\t{}",
                v.len(),
                v.len() - by_code,
                v.iter().filter(|e| e.complete).count(),
                reference.code.as_deref().unwrap_or("-"),
                sha16(listing_text(&v))
            )
        }
    };
    if golden::recording() {
        golden::record_line("package-variants.tsv", &row).map_err(fail)?;
        c.ok("recorded", true)?;
    } else {
        c.eq(
            &format!("{build}: the golden's row"),
            Some(row.as_str()),
            golden_row(build),
        )?;
    }

    // its packs' languages
    packs.extend(packs_of(bytes, &name));
    packs.extend(second.into_iter().flat_map(|(bytes, name)| packs_of(bytes, &name)));
    names_held(c, build, &packs)
}

/// The corpus's language packs against the table, the files read in parallel.
fn corpus_trial(corpus: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let files: Vec<std::path::PathBuf> = match ngfxe_testkit::files::walk(&corpus.path("")) {
        Ok(f) => f.into_iter().map(|(_, p)| p).collect(),
        Err(e) => return c.ok(&format!("the corpus reads: {e}"), false),
    };
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<(String, Languages)>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..trial::jobs().clamp(1, 8) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = files.get(i) else { break };
                    let Ok(bytes) = std::fs::read(p) else { continue };
                    let name = p.strip_prefix(corpus.path("")).unwrap_or(p).display().to_string();
                    let packs = packs_of(bytes, &name);
                    found.lock().unwrap().extend(packs);
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    found.sort();
    names_held(c, "the corpus", &found)
}

fn main() {
    let mut trials = Vec::new();
    let on_library = ngfxe_tests::library::on_library;
    let index = ngfxe_tests::library::held();
    for t in ngfxe_tests::builds() {
        let Some(pins) = t.build.pins else { continue };
        let name = format!("package variants, {}: {} ({})", t.family, t.id, pins.package.name);
        // the package, and the variants' own where the build has one: both, or neither
        let rels: Option<Vec<String>> = index.as_ref().ok().and_then(|i| {
            pins.packages()
                .map(|p| i.locate(p.digest.sha256).map(|e| e.path.clone()))
                .collect()
        });
        let trial = match rels {
            Some(rels) => {
                let build = t.id;
                let needs: Vec<&str> = rels.iter().map(String::as_str).collect();
                trial::root_trial(&name, Root::Firmwares, &needs, {
                    let rels = rels.clone();
                    move |_, c| package_trial(build, &rels[0], rels.get(1).map(String::as_str), c)
                })
            }
            None if index.is_ok() => trial::absent(&name, "the library index lacks the package"),
            None => Trial::test(name.clone(), || Ok(())),
        };
        trials.push(on_library(&name, trial));
    }
    trials.push(trial::root_trial(
        "package variants: the corpus's language packs are named by the table",
        Root::Corpus,
        &["2-firmware"],
        corpus_trial,
    ));
    trial::run(trials);
}
