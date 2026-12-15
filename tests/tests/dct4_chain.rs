// SPDX-License-Identifier: MPL-2.0

//! The DCT-4 decrypt chain, through the facade's registry and VFS (`…!/@overlay!/Disk1/@is/<mcu>!/@flash:cpu`) since
//! the format crates never depend on each other: installer → InstallShield set (→ `.dpc`) → Phoenix container →
//! `@flash:cpu` → DCT4Crypt's key and verification ladders (`ngfxe-fw-mcu`'s image facts as oracles) → the plaintext
//! MCU image; then the windows, the PMM and the laid dies.
//!
//! Firmware tier; the recipes' trials also need the library index. `NGFXE_TRIAL_RECORD`: a directory to re-record
//! `dct4-chain.tsv`, `dct4-windows.tsv` and `dct4-dies-added.tsv` into.
//!
//! Keys are private or secret: a recovered key stays in memory, never printed, logged or written.

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_digest::sha256_hex;
use ngfxe_fmt_phoenix::{FlashContent, Phoenix};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{CipherId, Error, Guard, KeyMethod, KeyState, Limits, NodeId, OpCtx, Outcome, Verdict};
use ngfxe_fw_crypt::{Candidates, Decrypted, Region, decrypt, dispatch, dispatch_flat_mcu};
use ngfxe_fw_facade::{Config, HostServices, Session, package};
use ngfxe_fw_kb::ciphers::{Oracle, RegionRole};
use ngfxe_testkit::golden;
use ngfxe_testkit::sums::Sha256Sums;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::sha16;
// `ngfxe-fw-mcu`'s image facts as the ladder's oracles (the caller supplies them)
use ngfxe_fw_facade::decrypt::McuOracles;

const GOLDEN: &str = include_str!("../golden/dct4-chain.tsv");
const WINDOWS: &str = include_str!("../golden/dct4-windows.tsv");
/// The windows golden's record file under `NGFXE_TRIAL_RECORD`.
const WINDOWS_RECORD: &str = "dct4-windows.tsv";
/// The firmware root's manifest, kept in the corpus.
const FIRMWARE_SUMS: &str = "SHA256SUMS.dct4-firmwares";
/// The golden's record file under `NGFXE_TRIAL_RECORD`.
const RECORD: &str = "dct4-chain.tsv";
/// ngfxe's layings of the builds the reference implementation never laid.
const ADDED: &str = include_str!("../golden/dct4-dies-added.tsv");
/// Its record file under `NGFXE_TRIAL_RECORD`.
const ADDED_RECORD: &str = "dct4-dies-added.tsv";

// ---------------------------------------------------------------------------------------------------------------
// The golden

#[derive(Clone, Debug)]
struct Row {
    id: String,
    input: String,
    via: Option<String>,
    mcu: String,
    fls_sha256: String,
    records: String,
    out_len: String,
    out_sha256: String,
    reference: String,
}

fn golden() -> Vec<Row> {
    GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("id\t") && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Row {
                id: f[0].to_owned(),
                input: f[1].to_owned(),
                via: (f[2] != "-").then(|| f[2].to_owned()),
                mcu: f[3].to_owned(),
                fls_sha256: f[4].to_owned(),
                records: f[5].to_owned(),
                out_len: f[6].to_owned(),
                out_sha256: f[7].to_owned(),
                reference: f[8].to_owned(),
            }
        })
        .collect()
}

/// The bytes of a golden input (`corpus:` or `firmwares:`), verified against its root's manifest.
fn load(input: &str) -> Result<Vec<u8>, Failed> {
    let corpus = Corpus::open(Root::Corpus)
        .map_err(fail)?
        .ok_or_else(|| fail("the corpus vanished"))?;
    if let Some(rel) = input.strip_prefix("corpus:") {
        let sums = corpus.sums().map_err(fail)?;
        return corpus.read_verified(rel, &sums).map_err(fail);
    }
    let rel = input
        .strip_prefix("firmwares:")
        .ok_or_else(|| fail(format!("{input}: an unknown root")))?;
    let fw = Corpus::open(Root::Firmwares)
        .map_err(fail)?
        .ok_or_else(|| fail("the firmware archive vanished"))?;
    let sums = Sha256Sums::parse(&String::from_utf8_lossy(&corpus.read(FIRMWARE_SUMS).map_err(fail)?)).map_err(fail)?;
    fw.read_verified(rel, &sums).map_err(fail)
}

/// The root and the relative path a golden input needs present.
fn needs(input: &str) -> (Root, String) {
    match input.split_once(':') {
        Some(("firmwares", rel)) => (Root::Firmwares, rel.to_owned()),
        Some((_, rel)) => (Root::Corpus, rel.to_owned()),
        None => (Root::Corpus, input.to_owned()),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The chain

/// What the chain produced for one input.
struct Chained {
    fls: Vec<u8>,
    model: Phoenix,
    decrypted: Decrypted,
}

/// Finds `name` (case-insensitive) under `root` as the facade finds a package member: through containers,
/// directories and views, never into a payload.
fn find(s: &Session, root: NodeId, name: &str, ctx: &OpCtx<'_>) -> Result<NodeId, Failed> {
    package::find(s, root, name, ctx).map_err(|e| match e {
        Error::NotFound => fail(format!("{name}: not found in the installer")),
        e => fail(e),
    })
}

/// A Phoenix container found in an installer, with its `@flash:cpu` view.
struct Found {
    fls: Vec<u8>,
    model: Phoenix,
    cpu: Source,
}

/// Opens `installer` in a facade session and finds `via` (a `.dpc`), then each of `names` with its `@flash:cpu`. The
/// session is returned too: it must outlive the views.
fn containers(
    installer: Vec<u8>,
    name: &str,
    via: Option<&str>,
    names: &[&str],
) -> Result<(Session, Vec<Found>), Failed> {
    let s = Session::new(Config::default(), HostServices::default()).map_err(fail)?;
    let d = DefaultCtx::default();
    let ctx = d.ctx();
    let root = s.open_source(Memory::source(installer), name, &ctx).map_err(fail)?;
    let from = match via {
        Some(v) => find(&s, root, v, &ctx)?,
        None => root,
    };
    let mut out = Vec::new();
    for want in names {
        let fls_node = find(&s, from, want, &ctx)?;
        let fls_src = s
            .node(fls_node)
            .map_err(fail)?
            .source
            .clone()
            .ok_or_else(|| fail(format!("{want}: no bytes")))?;
        let mut fls = vec![0u8; usize::try_from(fls_src.len()).map_err(fail)?];
        fls_src.read_exact_at(0, &mut fls).map_err(fail)?;
        let model = Phoenix::parse(&fls, &Limits::desktop()).map_err(fail)?;
        let flash = format!("{}!/@flash:cpu", s.path_of(fls_node).map_err(fail)?.as_str());
        let cpu_node = s.resolve(&flash, &ctx).map_err(fail)?;
        let cpu: Source = s
            .node(cpu_node)
            .map_err(fail)?
            .source
            .clone()
            .ok_or_else(|| fail(format!("{want}!/@flash:cpu: no bytes")))?;
        out.push(Found { fls, model, cpu });
    }
    Ok((s, out))
}

/// Runs [`containers`] for `mcu` alone and decrypts its `@flash:cpu`.
fn chain(installer: Vec<u8>, name: &str, via: Option<&str>, mcu: &str) -> Result<Chained, Failed> {
    let (_session, mut found) = containers(installer, name, via, &[mcu])?;
    let f = found.pop().ok_or_else(|| fail(format!("{mcu}: not found")))?;
    let decrypted = decrypt_found(&f, mcu)?;
    let Found { fls, model, .. } = f;
    Ok(Chained { fls, model, decrypted })
}

/// Decrypts a found MCU container's `@flash:cpu` under the profile its `C2`/`C3` choose.
fn decrypt_found(f: &Found, mcu: &str) -> Result<Decrypted, Failed> {
    let c2 = f.model.token_value(0xC2);
    let c3: Vec<&[u8]> = f.model.token_values(0xC3).collect();
    let (disp, _) = dispatch(c2, &c3);
    let disp = disp.ok_or_else(|| fail(format!("{mcu}: no cipher profile for its C2/C3")))?;
    let base = u32::try_from(f.model.cpu().map_or(0, |v| v.base)).map_err(fail)?;
    let region = Region {
        src: f.cpu.clone(),
        base,
        role: RegionRole::Mcu,
    };
    decrypt(&region, &disp, &Candidates::default(), &McuOracles)
        .map_err(|r| fail(format!("{mcu}: refused: {} ({:?})", r.error, r.report.outcome)))
}

fn step(d: &Decrypted, o: Oracle) -> Option<Verdict> {
    d.report.steps.iter().find(|s| s.oracle == o).map(|s| s.verdict)
}

/// One input against its row of `tests/golden/dct4-chain.tsv`, by size and SHA-256: the anchors (`rh20-dp7.0` →
/// `dec_0408.bin`, `rh20-dp14.0` → `dec_0634.bin`, `rm37-emea-apac-9.0` → `flashfiles.dpc` → `rm-3704.400`; 446, 460
/// and 385 records) and each registered recipe's MCU (recorded equal to the reference tools' decrypted image). The MCU
/// checksum closes on every one.
fn check_row(row: &Row, c: &mut Checks) -> Result<(), Failed> {
    let installer = load(&row.input)?;
    let name = row.input.rsplit('/').next().unwrap_or(&row.input).to_owned();
    let got = chain(installer, &name, row.via.as_deref(), &row.mcu)?;
    let d = &got.decrypted;
    let measured = format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        row.id,
        row.input,
        row.via.as_deref().unwrap_or("-"),
        row.mcu,
        sha256_hex(&got.fls),
        got.model.records().len(),
        d.plain.len(),
        sha256_hex(&d.plain),
        row.reference
    );
    golden::record_line(RECORD, &measured).map_err(fail)?;
    c.eq("container role", got.model.role, FlashContent::McuDct4)?;
    c.eq("the container walks to EOF", got.model.outcome(), Outcome::Supported)?;
    c.eq("fls sha256", sha256_hex(&got.fls).to_string(), row.fls_sha256.clone())?;
    c.eq("records", got.model.records().len().to_string(), row.records.clone())?;
    let holes = got
        .model
        .cpu()
        .map(ngfxe_fmt_phoenix::SpaceView::holes)
        .unwrap_or_default();
    c.eq("one hole: the 56 bytes at +0x2C", holes.len(), 1)?;
    c.eq("the hole", holes.first().cloned(), Some(0x2C..0x64))?;
    c.eq("key", d.report.key.clone(), KeyState::Recovered(KeyMethod::Anchor4))?;
    c.eq("outcome", d.report.outcome.clone(), Outcome::Supported)?;
    for o in [Oracle::Anchor4, Oracle::McuChecksum, Oracle::RoundTrip] {
        c.eq(&format!("{o:?}"), step(d, o), Some(Verdict::Pass))?;
    }
    c.ok(
        "end pointer: valid or absent",
        matches!(
            step(d, Oracle::EndPointer),
            Some(Verdict::Pass | Verdict::NotApplicable)
        ),
    )?;
    c.eq("out len", d.plain.len().to_string(), row.out_len.clone())?;
    c.eq("out sha256", sha256_hex(&d.plain).to_string(), row.out_sha256.clone())?;
    // a corpus reference image (the others are held by the SHA-256 alone)
    if let Some(rel) = row.reference.strip_prefix("corpus:") {
        let corpus = Corpus::open(Root::Corpus)
            .map_err(fail)?
            .ok_or_else(|| fail("no corpus"))?;
        let sums = corpus.sums().map_err(fail)?;
        let want = corpus.read_verified(rel, &sums).map_err(fail)?;
        c.eq(
            "equals the corpus image",
            sha256_hex(&d.plain).to_string(),
            sha256_hex(&want).to_string(),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The recipes

/// One registered build's recipe: installer (firmware-root relative), `.dpc`, MCU, PPM (language pack) and UCP
/// (content) container names, `.pm` (corpus-relative), and whether the SW-type record is provisioned.
#[derive(Clone, Debug)]
struct Recipe {
    build: String,
    installer: String,
    dpc: Option<String>,
    mcu: String,
    ppm: String,
    ucp: String,
    pm: String,
    sw_type: bool,
    /// The lay procedure its package rule names ([`Lay`]).
    procedure: &'static str,
}

/// The registered recipes that name a product file, in the catalogue's order.
fn recipes() -> Vec<Recipe> {
    ngfxe_tests::library::recipes()
        .into_iter()
        .filter_map(|r| {
            Some(Recipe {
                pm: r.pm?,
                build: r.build,
                installer: r.installer,
                dpc: r.dpc,
                mcu: r.mcu,
                ppm: r.ppm,
                ucp: r.ucp,
                sw_type: r.sw_type.is_some(),
                procedure: r.procedure.0,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The negative control and the guard

/// The two RH-12 TIKU ciphertext images and every decrypted corpus image.
fn flat_inputs(corpus: &Corpus) -> Result<(Vec<String>, Vec<String>), Failed> {
    let mut cipher = Vec::new();
    let mut plain = Vec::new();
    for dir in ["2-firmware/decrypted-siblings", "2-firmware/decrypted"] {
        for (name, is_dir) in ngfxe_testkit::files::list_dir(&corpus.path(dir)).map_err(fail)? {
            if is_dir || !name.ends_with(".bin") {
                continue;
            }
            let rel = format!("{dir}/{name}");
            if name.contains("ENCRYPTED") {
                cipher.push(rel);
            } else {
                plain.push(rel);
            }
        }
    }
    Ok((cipher, plain))
}

/// The TIKU control: the two RH-12 ciphertext images decrypt under the TIKU profile, the key from Nokia's checksum at
/// `+0x170`, which closes (`Supported`); forced through the DCT4 profile, the anchor refuses them (`NotRecovered`) and
/// gives no plaintext.
fn negative_control(corpus: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let sums = corpus.sums().map_err(fail)?;
    let (cipher, _) = flat_inputs(corpus)?;
    c.eq("the two RH-12 controls", cipher.len(), 2)?;
    let dct4 = dispatch(Some(b"DCT4"), &[b"DCT4 ALGORITHM"]).0.unwrap();
    for rel in cipher {
        let bytes = corpus.read_verified(&rel, &sums).map_err(fail)?;
        let src: Source = Arc::new(Memory::new(bytes.clone()));
        let t = dispatch_flat_mcu(&bytes).ok_or_else(|| fail(format!("{rel}: not identified")))?;
        c.eq(&format!("{rel}: the TIKU profile"), t.profile().id, CipherId::TIKU_MCU)?;
        let region = Region {
            src: src.clone(),
            base: 0,
            role: RegionRole::Mcu,
        };
        let d = decrypt(&region, &t, &Candidates::default(), &McuOracles)
            .map_err(|r| fail(format!("{rel}: refused under the TIKU profile: {}", r.error)))?;
        c.eq(
            &format!("{rel}: TIKU outcome"),
            d.report.outcome.clone(),
            Outcome::Supported,
        )?;
        c.eq(
            &format!("{rel}: TIKU key method"),
            d.report.key.clone(),
            KeyState::Recovered(KeyMethod::WindowSum),
        )?;
        for o in [Oracle::WindowSum, Oracle::EntryArm, Oracle::RoundTrip] {
            c.eq(&format!("{rel}: TIKU {o:?}"), step(&d, o), Some(Verdict::Pass))?;
        }
        c.eq(&format!("{rel}: TIKU length"), d.plain.len(), bytes.len())?;
        // forced through DCT4Crypt: nothing proves a key
        let forced = Region {
            src,
            base: 0x0100_0000,
            role: RegionRole::Mcu,
        };
        let e = decrypt(&forced, &dct4, &Candidates::default(), &McuOracles)
            .err()
            .ok_or_else(|| fail(format!("{rel}: DCT4Crypt produced plaintext from a TIKU image")))?;
        c.ok(
            &format!("{rel}: not recovered under DCT4Crypt"),
            matches!(
                e.error,
                Error::Encrypted {
                    key: KeyState::NotRecovered { .. },
                    ..
                }
            ),
        )?;
    }
    Ok(())
}

/// The plaintext guard refuses every decrypted corpus image (30 siblings and the two images).
fn guard(corpus: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let sums = corpus.sums().map_err(fail)?;
    let (_, plain) = flat_inputs(corpus)?;
    c.eq("decrypted corpus images", plain.len(), 32)?;
    for rel in plain {
        let bytes = corpus.read_verified(&rel, &sums).map_err(fail)?;
        let d = dispatch_flat_mcu(&bytes).ok_or_else(|| fail(format!("{rel}: not a DCT-4 image")))?;
        let region = Region {
            src: Arc::new(Memory::new(bytes)),
            base: 0x0100_0000,
            role: RegionRole::Mcu,
        };
        let e = decrypt(&region, &d, &Candidates::default(), &McuOracles).err();
        c.ok(
            &format!("{rel}: refused by the plaintext guard"),
            matches!(
                e.map(|e| e.error),
                Some(Error::Rejected {
                    guard: Guard::PlaintextGuard,
                    ..
                })
            ),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The windows

/// The windows golden: `build part` -> the row's line.
fn windows_golden() -> Vec<(String, String, String)> {
    WINDOWS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("build\t") && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.splitn(3, '\t').collect();
            (f[0].to_owned(), f[1].to_owned(), l.to_owned())
        })
        .collect()
}

/// A recipe's PPM and UCP windows (`@flash:cpu`) against `tests/golden/dct4-windows.tsv`, recorded equal to the
/// reference tools' flattened windows.
fn windows(r: &Recipe, golden: &[(String, String, String)], c: &mut Checks) -> Result<(), Failed> {
    let installer = load(&format!("firmwares:{}", r.installer))?;
    let name = r.installer.rsplit('/').next().unwrap_or(&r.installer).to_owned();
    let (_session, found) = containers(installer, &name, r.dpc.as_deref(), &[&r.ppm, &r.ucp])?;
    let mut measured_rows = Vec::new();
    for (part, cname, f) in [("ppm", &r.ppm, &found[0]), ("ucp", &r.ucp, &found[1])] {
        let what = format!("{} {part} {cname}", r.build);
        let mut win = vec![0u8; usize::try_from(f.cpu.len()).map_err(fail)?];
        f.cpu.read_exact_at(0, &mut win).map_err(fail)?;
        // the golden's `reference` column: where the reference tools' window was kept
        let reference = format!("ref:{}/work/{part}.win", r.build);
        let measured = format!(
            "{}\t{part}\t{cname}\t{}\t{}\t{}\t{}\t{reference}",
            r.build,
            sha256_hex(&f.fls),
            f.model.records().len(),
            win.len(),
            sha256_hex(&win)
        );
        golden::record_line(WINDOWS_RECORD, &measured).map_err(fail)?;
        c.eq(&format!("{what}: a PPM container"), f.model.role, FlashContent::Ppm)?;
        c.eq(&format!("{what}: walks to EOF"), f.model.outcome(), Outcome::Supported)?;
        c.ok(&format!("{what}: the window starts PPM\\0"), win.starts_with(b"PPM\0"))?;
        measured_rows.push((part, what.clone(), measured));
    }
    for (part, what, measured) in measured_rows {
        let want = golden
            .iter()
            .find(|(b, p, _)| *b == r.build && p == part)
            .map(|(_, _, l)| l.as_str());
        c.eq(&format!("{what}: against the golden"), Some(measured.as_str()), want)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The dies, from the installers alone

/// The flat PMM a build's `.pm` lays (SHA-256 prefix), from its `mcu+pmm` row: the reference tools' for the reference
/// set (RH-20 builds `6220.pm`'s, `ea0cbe69…`; RM-37 builds `6610i.pm`'s with the SW-type record, `2bafd9f1…`), or
/// ngfxe's recorded one for an added build (the 7250i gets the 6610i's by a rule on its name). `None` without a row.
fn flat_pmm_target(rows: &Rows, build: &str) -> Option<String> {
    rows.get(&(build.to_owned(), "mcu+pmm".to_owned()))?
        .input("pmm")
        .map(String::from)
}

/// The measured static die: 04.08 with PPM `g` and no PMM (the reference tools' and an independent assembly's).
const MEASURED_STATIC: &str = "4cab66b04dd29b73";
/// 06.34 + PPM `g` + a virgin PMM, as the reference tools lay it.
const VIRGIN_PMM_DIE: &str = "e749021d5b18c21653bbafd26ba0def7f769478e47ee8998bf8cefb9643464e7";

/// A build's inputs, taken out of its installer and the corpus in process.
struct Inputs {
    mcu: Vec<u8>,
    runs: Vec<core::ops::Range<u32>>,
    mcu_areas: Vec<(u32, u32)>,
    windows: Vec<Win>, // the PPM, the UCP
    pm: Vec<u8>,
}

/// A window taken out of its container.
struct Win {
    bytes: Vec<u8>,
    base: u32,
    areas: Vec<(u32, u32)>,
}

/// A container's `C8` erase areas: inclusive `{u32be start, u32be end}` pairs.
fn erase_areas(model: &Phoenix) -> Vec<(u32, u32)> {
    model
        .token_value(0xC8)
        .unwrap_or_default()
        .chunks_exact(8)
        .map(|p| {
            (
                u32::from_be_bytes([p[0], p[1], p[2], p[3]]),
                u32::from_be_bytes([p[4], p[5], p[6], p[7]]),
            )
        })
        .collect()
}

fn read_all(src: &Source) -> Result<Vec<u8>, Failed> {
    let mut v = vec![0u8; usize::try_from(src.len()).map_err(fail)?];
    src.read_exact_at(0, &mut v).map_err(fail)?;
    Ok(v)
}

fn recipe_inputs(r: &Recipe) -> Result<Inputs, Failed> {
    let installer = load(&format!("firmwares:{}", r.installer))?;
    let name = r.installer.rsplit('/').next().unwrap_or(&r.installer).to_owned();
    let (_session, found) = containers(installer, &name, r.dpc.as_deref(), &[&r.mcu, &r.ppm, &r.ucp])?;
    let dec = decrypt_found(&found[0], &r.mcu)?;
    let cpu = found[0].model.cpu().ok_or_else(|| fail("no cpu space"))?;
    let base = u32::try_from(cpu.base).map_err(fail)?;
    let runs = cpu
        .runs
        .iter()
        .map(|x| base + x.range.start as u32..base + x.range.end as u32)
        .collect();
    let mut windows = Vec::new();
    for f in &found[1..] {
        let v = f.model.cpu().ok_or_else(|| fail("no cpu space"))?;
        windows.push(Win {
            bytes: read_all(&f.cpu)?,
            base: u32::try_from(v.base).map_err(fail)?,
            areas: erase_areas(&f.model),
        });
    }
    let corpus = Corpus::open(Root::Corpus)
        .map_err(fail)?
        .ok_or_else(|| fail("no corpus"))?;
    Ok(Inputs {
        mcu: dec.plain,
        runs,
        mcu_areas: erase_areas(&found[0].model),
        windows,
        pm: corpus.read(&r.pm).map_err(fail)?,
    })
}

/// A layings golden's rows by `(build, variant)`.
type Rows = std::collections::BTreeMap<(String, String), golden::LayingRow>;

/// The laid dies' golden: the reference implementation's layings of the reference set.
const LAID_DIES: &str =
    include_str!("../../src/firmware-tools/libs/image/ngfxe-fw-write/tests/golden/laid-dies-ref.tsv");

fn parse_rows(text: &str) -> Rows {
    golden::layings(text)
        .into_iter()
        .map(|r| ((r.build.clone(), r.variant.clone()), r))
        .collect()
}

/// Every build's layings: the reference golden's, then ngfxe's for the builds it never laid (the golden wins).
fn laid_rows() -> Rows {
    let mut rows = parse_rows(ADDED);
    rows.extend(parse_rows(LAID_DIES));
    rows
}

/// Whether the reference golden has rows for `build`.
fn in_golden(build: &str) -> bool {
    parse_rows(LAID_DIES).keys().any(|(b, _)| b == build)
}

/// The windows walked by `ngfxe-fmt-ppm`: complete, every chunk sum and every content file's CRC good.
fn check_windows(b: &str, inp: &Inputs, c: &mut Checks) -> Result<(), Failed> {
    for (what, w) in [("ppm", &inp.windows[0].bytes), ("ucp", &inp.windows[1].bytes)] {
        let p = ngfxe_fmt_ppm::Ppm::parse(w).map_err(fail)?;
        c.ok(&format!("{b} {what}: walks to DUMFILE"), p.complete())?;
        c.eq(&format!("{b} {what}: bad chunk sums"), p.bad_sums(), 0)?;
        let e = ngfxe_fmt_ppm::fman::entries(&p, w);
        c.eq(&format!("{b} {what}: content list"), e.is_empty(), what == "ppm")?;
        c.ok(
            &format!("{b} {what}: every CRC"),
            e.iter().all(|x| x.crc_ok(w) != Some(false)),
        )?;
    }
    Ok(())
}

/// How a recipe's procedure lays its dies from these inputs: the static lay (`dct4`: the DCT-4 boards' 16 MiB NOR, the
/// PMM at `0x01A00000`), or by its containers' areas (`dct4-areas`: its board's NOR, the window where the language
/// pack's container puts it, the PMM in the MCU container's area above it; the 3100's 06.31: 8 MiB, the PMM at
/// `0x01680000`), the layout `ngfxe-emu-factory`'s procedure takes.
#[derive(Clone, Copy)]
enum Lay {
    Static,
    Areas {
        nor: ngfxe_fw_write::layout::Nor,
        layout: ngfxe_fw_write::layout::DieLayout,
    },
}

impl Lay {
    fn of(r: &Recipe, inp: &Inputs) -> Result<Lay, Failed> {
        use ngfxe_fw_write::layout::{ContainerAreas, DieLayout, Nor, Placed};

        let b = &r.build;
        match r.procedure {
            "dct4" => Ok(Lay::Static),
            "dct4-areas" => {
                let board = ngfxe_tests::builds()
                    .get(b)
                    .and_then(|t| t.board())
                    .ok_or_else(|| fail(format!("{b}: no board")))?;
                let dies = ngfxe_catalogue::media::flash_dies(board).map_err(fail)?;
                let [d] = dies.as_slice() else {
                    return Err(fail(format!(
                        "{b}: the board fits {} flash dies; the lay takes one",
                        dies.len()
                    )));
                };
                let nor = Nor {
                    base: d.base,
                    size: d.bytes,
                };
                let (ppm, ucp) = (&inp.windows[0], &inp.windows[1]);
                let len = |x: &[u8]| u32::try_from(x.len()).unwrap_or(u32::MAX);
                // the language pack's container's window, holding the larger of the two windows
                let window = Placed {
                    base: ppm.base,
                    len: len(&ppm.bytes).max(len(&ucp.bytes)),
                    areas: &ppm.areas,
                };
                let layout = DieLayout::of_image(&inp.mcu, nor)
                    .with_areas(&ContainerAreas {
                        mcu: &inp.mcu_areas,
                        window: Some(window),
                        content: None,
                    })
                    .map_err(|e| fail(format!("{b}: the layout: {e}")))?;
                Ok(Lay::Areas { nor, layout })
            }
            other => Err(fail(format!(
                "{b}: the procedure {other} lays no die from the installer here"
            ))),
        }
    }
}

/// The PMM: the `.pm` read by `ngfxe-fmt-pm` (through its privacy boundary) and written by `ngfxe-fw-write` (with the
/// SW-type record where the recipe asks) equals [`flat_pmm_target`], at the base its lay gives, and reads back record
/// for record.
fn write_pmm(r: &Recipe, inp: &Inputs, lay: Lay, c: &mut Checks) -> Result<ngfxe_fw_write::pmm::Written, Failed> {
    use ngfxe_fw_write::pmm::{self, Options, SwType};

    let b = &r.build;
    let pm = ngfxe_fmt_pm::PmFile::parse(&inp.pm);
    c.ok(&format!("{b}: the .pm is well formed"), pm.is_well_formed())?;
    let opts = Options {
        sw_type: r.sw_type.then_some(SwType::Auto),
        ..Options::default()
    };
    let written = pmm::import_pm(&inp.mcu, &ngfxe_fw_facade::pm::areas(&pm).map_err(fail)?, &opts).map_err(fail)?;
    match flat_pmm_target(&laid_rows(), b) {
        Some(want) => c.eq(&format!("{b}: the flat PMM"), sha16(&written.flat), want)?,
        // recording (`NGFXE_TRIAL_RECORD`): a build without rows is recorded, not held
        None if golden::recording() => {}
        None => {
            return Err(fail(format!(
                "{b}: no flat PMM of record (no `mcu+pmm` row): record its layings with NGFXE_TRIAL_RECORD \
                 (tests/golden/dct4-dies-added.tsv)"
            )));
        }
    }
    // the static lay's store at 0x01A00000; by the containers' areas, the start of the MCU container's area above
    // the window
    let base = match lay {
        Lay::Static => 0x01A0_0000,
        Lay::Areas { layout, .. } => layout.pmm.base,
    };
    c.eq(&format!("{b}: its base"), written.base, base)?;
    let g = ngfxe_fmt_pm::Geometry::locate(&inp.mcu).map_err(fail)?;
    let space = ngfxe_fmt_pm::Space::flat(written.base, &written.flat);
    let s = ngfxe_fmt_pm::scan(&space, &g, 0);
    let mut got: Vec<(u16, u16, u32)> = s.records.iter().map(|x| (x.id, x.sub, x.addr)).collect();
    let mut want: Vec<(u16, u16, u32)> = written.records.iter().map(|x| (x.id, x.sub, x.addr)).collect();
    got.sort_unstable();
    want.sort_unstable();
    c.eq(&format!("{b}: the reader finds the writer's records"), got, want)?;
    c.eq(&format!("{b}: the reader's errors"), s.errors().count(), 0)?;
    Ok(written)
}

/// The five layings from these inputs, by the recipe's lay, each input digest, flag and die equal to the build's rows:
/// the reference implementation's (`laid-dies-ref.tsv`) or, for a build it never laid (the 7250i, the 3100's 06.31),
/// ngfxe's (`tests/golden/dct4-dies-added.tsv`). Returns the dies' SHA-256 by variant.
fn check_layings(
    b: &str,
    inp: &Inputs,
    written: &ngfxe_fw_write::pmm::Written,
    how: Lay,
    c: &mut Checks,
) -> Result<std::collections::BTreeMap<String, String>, Failed> {
    use ngfxe_fw_write::lay::{DieBoard, Spec, lay};
    use ngfxe_fw_write::layout::Nor;

    let pmm_flat = written.flat.as_slice();
    let (nor, layout) = match how {
        Lay::Static => (Nor::DCT4, None),
        Lay::Areas { nor, layout } => (nor, Some(layout)),
    };

    let rows = laid_rows();
    let reference = parse_rows(LAID_DIES);
    let added = !in_golden(b);
    let mut out = std::collections::BTreeMap::new();
    let board = DieBoard {
        // the board its reference die is laid on (the catalogue's)
        id: ngfxe_tests::builds()
            .get(b)
            .and_then(|t| t.board())
            .map_or("", |x| x.id),
        nor,
    };
    let (ppm, ucp) = (&inp.windows[0].bytes, &inp.windows[1].bytes);
    type Variant<'a> = (&'a str, Option<(&'a str, &'a Vec<u8>)>, bool);
    let variants: [Variant<'_>; 5] = [
        ("mcu", None, false),
        ("mcu+pmm", None, true),
        ("mcu+ppm", Some(("ppm", ppm)), false),
        ("mcu+ppm+pmm", Some(("ppm", ppm)), true),
        ("mcu+ucp+pmm", Some(("ucp", ucp)), true),
    ];
    for (variant, window, with_pmm) in variants {
        let mut spec = Spec::firmware("mcu", &inp.mcu);
        if let Some(l) = layout {
            spec = spec.with_layout(l);
        }
        let mut parts: Vec<(&str, &[u8])> = vec![("mcu", &inp.mcu)];
        if let Some((k, w)) = window {
            spec = spec.with_ppm(k, w);
            parts.push((k, w));
        }
        if with_pmm {
            spec = spec.with_pmm("pmm", pmm_flat);
            if layout.is_some() {
                spec = spec.with_pmm_base(written.base);
            }
            parts.push(("pmm", pmm_flat));
        }
        let laid = lay(&board, &spec).map_err(|e| fail(format!("{b} {variant}: {e}")))?;
        let fp = parts
            .iter()
            .map(|(k, v)| format!("{k}:{}", sha16(v)))
            .collect::<Vec<_>>()
            .join(",");
        c.eq(
            &format!("{b} {variant}: the die fills the NOR"),
            laid.die.len(),
            usize::try_from(nor.size).map_err(fail)?,
        )?;
        let sha = sha256_hex(&laid.die).to_string();
        // an added build's row: the golden's flags for the variant; by the containers' areas, with the store's base
        // and the NOR's size (`ngfxe-fw die lay`'s, the window laid by its container's areas)
        let mut args = reference
            .iter()
            .find(|((_, v), _)| v == variant)
            .map_or_else(String::new, |(_, r)| r.args.clone());
        if layout.is_some() {
            if with_pmm {
                args = format!("{args} --pmm-base 0x{:08X}", written.base);
            }
            args = format!("{args} --nor-size {}", nor.size);
        }
        if added {
            golden::record_line(ADDED_RECORD, &format!("{b}\t{variant}\t{args}\t{fp}\t{sha}")).map_err(fail)?;
        }
        out.insert(variant.to_owned(), sha.clone());
        let Some(row) = rows.get(&(b.to_owned(), variant.to_owned())) else {
            if added && golden::recording() {
                continue;
            }
            return Err(fail(format!(
                "{b} {variant}: no row (the golden's, or a build added's in tests/golden/dct4-dies-added.tsv)"
            )));
        };
        c.eq(
            &format!("{b} {variant}: the inputs are the golden's"),
            fp,
            row.inputs.clone(),
        )?;
        if added {
            c.eq(&format!("{b} {variant}: the flags"), args, row.args.clone())?;
        }
        c.eq(&format!("{b} {variant}: the laid die"), sha, row.laid.clone())?;
    }
    Ok(out)
}

fn static_die(
    inp: &Inputs,
    w: &Win,
    mode: ngfxe_fw_write::die::WindowMode,
    pmm: Option<&ngfxe_fw_write::pmm::Written>,
) -> Result<ngfxe_fw_write::die::Die, Failed> {
    use ngfxe_fw_write::die::{self, DieSize, DieSpec, McuInput, UnitData, WindowInput};

    die::assemble(&DieSpec {
        base: 0x0100_0000,
        size: DieSize::Auto,
        mcu: McuInput {
            plain: &inp.mcu,
            runs: Some(&inp.runs),
            erase_areas: Some(&inp.mcu_areas),
        },
        window: Some(WindowInput {
            bytes: &w.bytes,
            base: w.base,
            erase_areas: Some(&w.areas),
            mode,
        }),
        pmm,
        unit: UnitData::default(),
        blobs: &[],
    })
    .map_err(|e| fail(format!("the static die: {e}")))
}

/// The static die (`ngfxe-fw-write::die`) equals the laid die for MCU + PPM (on 04.08 also [`MEASURED_STATIC`]),
/// MCU + PPM + PMM and MCU + UCP + PMM; 06.34's with a virgin PMM is pinned.
fn check_static(
    b: &str,
    inp: &Inputs,
    written: &ngfxe_fw_write::pmm::Written,
    laid_dies: &std::collections::BTreeMap<String, String>,
    c: &mut Checks,
) -> Result<(), Failed> {
    use ngfxe_fw_write::die::WindowMode;
    use ngfxe_fw_write::pmm::{self, Options, VirginIdentity};

    let laid = |v: &str| laid_dies.get(v).cloned().unwrap_or_default();
    let d = static_die(inp, &inp.windows[0], WindowMode::Ppm, None)?;
    c.eq(&format!("{b}: the static die is 16 MiB"), d.image.len(), 0x0100_0000)?;
    c.eq(
        &format!("{b}: the static die (MCU + PPM) is the laid one"),
        sha256_hex(&d.image).to_string(),
        laid("mcu+ppm"),
    )?;
    if b == "rh20-0408" {
        c.eq(
            "rh20-0408: the measured static die",
            sha16(&d.image).as_str(),
            MEASURED_STATIC,
        )?;
    }
    drop(d);
    let d = static_die(inp, &inp.windows[0], WindowMode::Ppm, Some(written))?;
    c.eq(
        &format!("{b}: the static die (MCU + PPM + PMM) is the laid one"),
        sha256_hex(&d.image).to_string(),
        laid("mcu+ppm+pmm"),
    )?;
    drop(d);
    let d = static_die(inp, &inp.windows[1], WindowMode::Ucp, Some(written))?;
    c.eq(
        &format!("{b}: the static stage-A die (MCU + UCP + PMM) is the laid one"),
        sha256_hex(&d.image).to_string(),
        laid("mcu+ucp+pmm"),
    )?;
    drop(d);
    if b == "rh20-0634" {
        let v = pmm::virgin(&inp.mcu, &VirginIdentity::default(), &Options::default()).map_err(fail)?;
        c.eq(
            "rh20-0634 virgin: pages and records",
            (v.pages.len(), v.records.len()),
            (4, 78),
        )?;
        let virgin = static_die(inp, &inp.windows[0], WindowMode::Ppm, Some(&v))?;
        c.eq(
            "rh20-0634: the die with a virgin PMM",
            sha256_hex(&virgin.image).to_string(),
            VIRGIN_PMM_DIE.to_owned(),
        )?;
    }
    Ok(())
}

/// A recipe's dies from its installer alone.
fn dies(r: &Recipe, c: &mut Checks) -> Result<(), Failed> {
    let inp = recipe_inputs(r)?;
    check_windows(&r.build, &inp, c)?;
    let how = Lay::of(r, &inp)?;
    let written = write_pmm(r, &inp, how, c)?;
    let laid = check_layings(&r.build, &inp, &written, how, c)?;
    match how {
        Lay::Static => check_static(&r.build, &inp, &written, &laid, c),
        // the static die (`ngfxe-fw-write::die`) is the static lay's second assembly: by the containers' areas the
        // layings are held by their rows
        Lay::Areas { .. } => Ok(()),
    }
}

fn main() {
    let rows = golden();
    let mut trials = Vec::new();
    let on_library = ngfxe_tests::library::on_library;

    // the dies from the installers alone
    for r in recipes() {
        let name = format!(
            "dct4 chain: {} laid from its installer alone ({}, {})",
            r.build, r.ppm, r.pm
        );
        let rel = r.installer.clone();
        let pm = r.pm.clone();
        let rr = r.clone();
        let t = match Corpus::open(Root::Corpus) {
            Ok(Some(c)) if !c.has(&pm) => trial::absent(&name, &format!("NGFXE_CORPUS lacks {pm}")),
            _ => trial::root_trial(&name, Root::Firmwares, &[rel.as_str()], move |_, c| dies(&rr, c)),
        };
        trials.push(on_library(&name, t));
    }

    {
        let rows = rows.clone();
        let recipes = recipes();
        let name = "dct4 chain: the registered builds' recipes are golden rows";
        trials.push(on_library(
            name,
            Trial::test(name, move || {
                let mut c = Checks::new("recipes");
                // the reference set's six among them
                for (_, b) in ngfxe_catalogue::CATALOGUE.reference().builds() {
                    c.ok(
                        &format!("{}: a registered build's recipe", b.id),
                        recipes.iter().any(|r| r.build == b.id),
                    )?;
                }
                for r in &recipes {
                    let g = rows
                        .iter()
                        .find(|g| g.id == r.build)
                        .ok_or_else(|| fail(format!("{}: no golden row", r.build)))?;
                    c.eq(
                        &format!("{}: input", r.build),
                        g.input.clone(),
                        format!("firmwares:{}", r.installer),
                    )?;
                    c.eq(&format!("{}: via", r.build), &g.via, &r.dpc)?;
                    c.eq(&format!("{}: mcu", r.build), &g.mcu, &r.mcu)?;
                }
                c.finish()
            })
            .with_kind(ngfxe_host::library::VAR),
        ));
    }

    for row in rows.iter().cloned() {
        let (root, rel) = needs(&row.input);
        let name = format!("dct4 chain: {} ({})", row.id, row.mcu);
        trials.push(trial::root_trial(&name, root, &[rel.as_str()], move |_, c| {
            check_row(&row, c)
        }));
    }

    {
        let golden = windows_golden();
        let recipes = recipes();
        let listed: Vec<(String, String)> = golden.iter().map(|(b, p, _)| (b.clone(), p.clone())).collect();
        let want: Vec<(String, String)> = recipes
            .iter()
            .flat_map(|r| [(r.build.clone(), "ppm".to_owned()), (r.build.clone(), "ucp".to_owned())])
            .collect();
        trials.push(Trial::test(
            "dct4 chain: the windows golden lists every recipe's PPM and UCP",
            move || {
                let mut c = Checks::new("windows golden");
                c.eq("rows", listed, want)?;
                c.finish()
            },
        ));
        for r in recipes {
            let golden = golden.clone();
            let name = format!("dct4 chain: {} windows ({}, {})", r.build, r.ppm, r.ucp);
            let rel = r.installer.clone();
            let t = trial::root_trial(&name, Root::Firmwares, &[rel.as_str()], move |_, c| {
                windows(&r, &golden, c)
            });
            trials.push(on_library(&name, t));
        }
    }

    trials.push(trial::root_trial(
        "dct4 chain: the RH-12 ciphertexts decrypt as TIKU and not as DCT4Crypt",
        Root::Corpus,
        &["2-firmware/decrypted-siblings"],
        negative_control,
    ));
    trials.push(trial::root_trial(
        "dct4 chain: the plaintext guard refuses every decrypted corpus image",
        Root::Corpus,
        &["2-firmware/decrypted-siblings", "2-firmware/decrypted"],
        guard,
    ));
    trial::run(trials);
}
