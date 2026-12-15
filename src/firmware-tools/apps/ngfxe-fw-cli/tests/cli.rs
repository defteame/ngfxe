// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-fw` run in process (`main_with`); the corpus tests skip, with a message, where the corpus or the installers
//! are missing.
//!
//! - Synthetic: usage and exit codes; `mcu tiku-dsp` and `mcu tiku-chip` on a synthesised TIKU image, and their
//!   refusal of another kind of image; `fs list`, `extract` and `compare` on a made phone; `die unscramble` and
//!   `identify` on a made phone's NOR as the chip stores it.
//! - `identify`, byte for byte: six synthesised inputs (an MCU image, a language pack's Phoenix container and window,
//!   a content pack's window, a `.pm`, unknown bytes) as `--json` and as text, against `tests/golden/identify.txt`.
//! - The MCU facts: on every input of `ngfxe-fw-mcu`'s `tests/golden/mcu-facts-ref.tsv` (hash-only, recorded on the
//!   reference implementation; its `dies:` inputs from `NGFXE_CACHE`'s `dies/`), the canonical texts of `identify
//!   --json` and `mcu landmarks --json` hash to the golden's columns.
//! - The chain: `decrypt` of the anchors' containers gives `tests/golden/dct4-chain.tsv`'s plaintext, `pm import` the
//!   factory's flat PMMs, and `die lay` and `die assemble` the recorded laid dies (`ngfxe-fw-write`'s
//!   `tests/golden/laid-dies-ref.tsv`).
//! - An 8 MiB die (the 3100's 06.31): `die lay` with the language pack's container keeps the store laid right above
//!   the pack's window, and with the pack flattened, whose window takes the default 2 MiB over the store, refuses.
//! - The NFP key (secret), on a CDMA NFP package of the DCT-3 collection (`tests/golden/dct3-nfp.tsv`): the package
//!   identifies without a key; a wrong key is refused, said and never printed; an unreadable key file is a usage
//!   error; the user's key (`NGFXE_NFP_KEY_FILE`, where present) extracts every member.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ngfxe_digest::sha256_hex;
use ngfxe_testkit::corpus::{CacheError, dies_root};
use ngfxe_testkit::golden;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::sums::sha16;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};

const MCU_FACTS: &str = include_str!("../../../libs/image/ngfxe-fw-mcu/tests/golden/mcu-facts-ref.tsv");
const CHAIN: &str = include_str!("../../../../../tests/golden/dct4-chain.tsv");
/// The chain golden's anchor rows: the three installers whose containers `decrypt` is tried on.
const ANCHORS: [&str; 3] = ["rh20-dp7.0", "rh20-dp14.0", "rm37-emea-apac-9.0"];
const LAID_DIES: &str = include_str!("../../../libs/image/ngfxe-fw-write/tests/golden/laid-dies-ref.tsv");
const DCT3_NFP: &str = include_str!("../../../../../tests/golden/dct3-nfp.tsv");
const IDENTIFY: &str = include_str!("golden/identify.txt");

fn fail(e: impl std::fmt::Display) -> Failed {
    Failed::from(e.to_string())
}

/// Runs `ngfxe-fw ARGS`: its exit code, stdout, stderr.
fn run(args: &[&str]) -> (u8, String, String) {
    let mut argv: Vec<OsString> = vec![OsString::from("ngfxe-fw")];
    argv.extend(args.iter().map(OsString::from));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = ngfxe_fw_cli::main_with(argv, &mut out, &mut err);
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

fn run_json(args: &[&str]) -> Result<(u8, serde_json::Value), Failed> {
    let mut a = vec!["--json"];
    a.extend_from_slice(args);
    let (code, out, err) = run(&a);
    let v = serde_json::from_str(&out).map_err(|e| fail(format!("{args:?}: {e}; stderr {err}")))?;
    Ok((code, v))
}

// ---------------------------------------------------------------------------------------------------------------
// synthetic

fn usage() -> Result<(), Failed> {
    let mut c = Checks::new("usage");
    c.eq("no verb", run(&[]).0, 2)?;
    c.eq("an unknown verb", run(&["frobnicate"]).0, 2)?;
    c.eq("--help", run(&["--help"]).0, 0)?;
    c.eq("--version", run(&["--version"]).0, 0)?;
    c.eq("decrypt without -o", run(&["decrypt", "x"]).0, 2)?;
    c.eq(
        "a missing input is not found",
        run(&["identify", "no/such/file.bin"]).0,
        3,
    )?;
    c.finish()
}

/// What `identify` prints of the six synthesised inputs, as the golden writes it: per input the `--json` document,
/// then the text, each under a `== ` line; the temporary folder written `<T>` and the separator after it `/`.
fn identify_printed() -> Result<String, Failed> {
    use ngfxe_testkit::synth::die::{WINDOW_BASE, mcu, ppm};
    use ngfxe_testkit::synth::phoenix::{container, records_from_image, typical_mcu_tokens};
    use ngfxe_testkit::synth::ppm::{ChunkSpec, FmanEntry, SubSpec, WindowSpec, window};
    // a language pack of letter E: two names the tools' table gives, one it lacks; its common strings left out
    let sub = |name: &[u8; 4], id: u32| SubSpec {
        id,
        name: *name,
        flags: [0x98, 0, 0, 0],
        body: vec![0; 4],
    };
    let lang = window(&WindowSpec {
        letter: *b"E\0\0\0",
        ..WindowSpec::ppm(vec![ChunkSpec::new(
            b"TEXT",
            b"ABC0101",
            vec![
                sub(b"EN00", 0x01),
                sub(b"UK00", 0x29),
                sub(b"ZZ99", 0x63),
                sub(b"COMM", 0x35),
            ],
        )])
    });
    let content = window(&WindowSpec::ucp(&[
        FmanEntry::folder("/", "Gallery"),
        FmanEntry::file("/Gallery/", "a.txt", 1, b"a"),
        FmanEntry::file("/Gallery/", "b.txt", 1, b"b"),
    ]));
    let t = TempDir::new("fw-cli-identify").map_err(fail)?;
    let fls = container(
        0xA2,
        &typical_mcu_tokens(&[(WINDOW_BASE, 0x019F_FFFF)]),
        &records_from_image(WINDOW_BASE, &ppm(), 0x4000, &[]),
    );
    let dir = t.path().display().to_string();
    let json_dir = serde_json::to_string(&dir).map_err(fail)?;
    let json_dir = json_dir.trim_matches('"');
    let mut printed = String::new();
    for (name, bytes) in [
        ("mcu.bin", mcu()),
        ("lang.fls", fls),
        ("pack.ppm", lang),
        ("content.ucp", content),
        ("unit.pm", b"[1]\r\n0=0102\r\n".to_vec()),
        ("blob.bin", vec![0x5A; 4096]),
    ] {
        let p = t.write(name, &bytes).map_err(fail)?.display().to_string();
        for form in [&["--json", "identify"][..], &["identify"][..]] {
            let mut args = form.to_vec();
            args.push(&p);
            let (code, out, err) = run(&args);
            if code != 0 || !err.is_empty() {
                return Err(fail(format!("{} {name}: exit {code}, stderr {err}", form.join(" "))));
            }
            printed.push_str(&format!("== {} {name}\n", form.join(" ")));
            // the folder as JSON escapes it, then as it is; the host's separator after it as `/`
            let out = out.replace(json_dir, "<T>").replace(&dir, "<T>");
            printed.push_str(&out.replace("<T>\\\\", "<T>/").replace("<T>\\", "<T>/"));
        }
    }
    Ok(printed)
}

/// A synthetic little-endian TIKU image (built here, never cut from firmware): the A-DSP's and the C-DSP's heads, each
/// with a boot block of one `B $` at its reset target, and the four chip tables of `ngfxe-fw-mcu`'s own synthetic
/// image (a block table of 20 rows, four interrupt banks with five sources, three timers, ten pad settings).
fn tiku_image() -> Vec<u8> {
    let mut img = vec![0xFFu8; 0x0090_0000];
    let put = |img: &mut Vec<u8>, at: u32, bytes: &[u8]| {
        for (k, b) in bytes.iter().enumerate() {
            img[(at as usize + k) ^ 1] = *b;
        }
    };
    let le = |img: &mut Vec<u8>, at: usize, v: &[u32]| {
        for (k, x) in v.iter().enumerate() {
            img[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
        }
    };
    // B $ (a 16-bit relative branch back over itself), then NOPs
    let mut boot = vec![0x20u8; 0x500];
    boot[..3].copy_from_slice(&[0x06, 0xFF, 0xFD]);
    put(&mut img, 0x0080_0100, &[0x12, 0x34, 0x00, 0x00, 0x00, 0x08]);
    put(&mut img, 0x0080_0106, &[0x6A, 0x80, 0x01, 0x00, 0x20, 0x20, 0x20, 0x20]);
    put(&mut img, 0x0080_0206, &boot);
    let pat: Vec<u8> = (0..48).map(|k| if k % 3 == 0 { 0x00 } else { 0xFF }).collect();
    put(&mut img, 0x008A_0000, &pat);
    put(&mut img, 0x008C_00C0, &[0x6A, 0x80, 0x00, 0xC0, 0x20, 0x20, 0x20, 0x20]);
    put(&mut img, 0x008C_00CA, &boot);
    img[0..0x4000].fill(0);
    let blocks: Vec<u32> = (0..20u32)
        .flat_map(|k| [0x0C34_8000 + 0x100 * k, 0x10 + 2 * k, 3])
        .collect();
    le(&mut img, 0x400, &blocks);
    let banks: Vec<u32> = (0..4u32)
        .flat_map(|k| [0x0C3A_2010 + 0x40 * k, 0x0C3A_200C + 0x40 * k, 0x0C3A_2008 + 0x40 * k])
        .collect();
    le(&mut img, 0x1000, &banks);
    for (k, s) in [0x0003u16, 0x0002, 0x0101, 0x031F, 0x0002, 0x0020].iter().enumerate() {
        img[0x1030 + 2 * k..0x1032 + 2 * k].copy_from_slice(&s.to_le_bytes());
    }
    let t = |n: u32, base: u32, mask: u32, clock: f32| [n, 0, 0, base, 0, mask, 0xFFF, clock.to_bits()];
    let mut timers = Vec::new();
    timers.extend(t(54, 0x0C3C_0000, 0x00FF_FFFF, 20.583_334));
    timers.extend(t(55, 0x0C3C_0020, 0x00FF_FFFF, 20.583_334));
    timers.extend(t(59, 0x0C3C_5000, 0xFFFF_FFFF, 32.768));
    le(&mut img, 0x2000, &timers);
    let pads: Vec<u32> = (0..10u32).flat_map(|k| [0x0C30_6000 + 2 * k, 0x400 + k]).collect();
    le(&mut img, 0x3004, &pads);
    img
}

/// `mcu tiku-dsp` and `mcu tiku-chip` on the synthetic TIKU image, and their refusal of an image of another kind.
fn tiku_verbs() -> Result<(), Failed> {
    let mut c = Checks::new("tiku");
    let t = TempDir::new("fw-cli-tiku").map_err(fail)?;
    let img = t.path().join("tiku.bin");
    std::fs::write(&img, tiku_image()).map_err(fail)?;
    let p = img.to_str().unwrap();
    let (code, v) = run_json(&["mcu", "tiku-dsp", "--census", p])?;
    c.eq("tiku-dsp", code, 0)?;
    c.eq("its schema", v["schema"].as_str(), Some("ngfxe.fw.mcu-tiku-dsp/1"))?;
    let progs = v["programs"].as_array().cloned().unwrap_or_default();
    c.eq("two programs", progs.len(), 2)?;
    c.eq(
        "the A-DSP's reset",
        progs[0]["handover"]["reset"].as_u64(),
        Some(0x0080_0100),
    )?;
    c.eq("the C-DSP's page", progs[1]["page"].as_u64(), Some(5))?;
    c.eq(
        "its loaders end at B $",
        progs[1]["walk"]["ends"][0].as_str(),
        Some("halt at 0x8000C0"),
    )?;
    c.eq("no loads", progs[0]["walk"]["loads"].as_array().map(Vec::len), Some(0))?;
    c.ok("the analysis", progs[0]["analysis"]["classes"].is_array())?;
    let (code, text, _) = run(&["mcu", "tiku-dsp", p]);
    c.eq("tiku-dsp as text", code, 0)?;
    c.ok("names the A-DSP", text.starts_with("adsp program  0x00800000"))?;
    c.ok(
        "and how its place was found, in the census's word",
        text.lines().next().is_some_and(|l| l.ends_with("(heads)")),
    )?;
    let (code, v) = run_json(&["mcu", "tiku-chip", p])?;
    c.eq("tiku-chip", code, 0)?;
    c.eq("blocks", v["blocks"]["rows"].as_array().map(Vec::len), Some(20))?;
    c.eq("banks", v["interrupts"]["banks"].as_array().map(Vec::len), Some(4))?;
    c.eq("sources", v["interrupts"]["sources"].as_array().map(Vec::len), Some(5))?;
    c.eq(
        "a timer's clock",
        v["timers"]["rows"][2]["clock_milli"].as_u64(),
        Some(32_768),
    )?;
    c.eq("pads", v["pads"]["rows"].as_array().map(Vec::len), Some(10))?;
    let (code, text, _) = run(&["mcu", "tiku-chip", p]);
    c.eq("tiku-chip as text", code, 0)?;
    c.ok("the draft's header", text.starts_with("# ngfxe.tiku.chip-draft/1"))?;
    c.ok("its timers", text.contains("[timers]	3 at 0x00002000"))?;
    // an image of another kind: refused
    let other = t.path().join("other.bin");
    std::fs::write(&other, vec![0u8; 0x1000]).map_err(fail)?;
    let o = other.to_str().unwrap();
    c.eq("tiku-dsp refuses", run(&["mcu", "tiku-dsp", o]).0, 3)?;
    c.eq("tiku-chip refuses", run(&["mcu", "tiku-chip", o]).0, 3)?;
    c.finish()
}

/// `fs list`, `extract` and `compare` on a made phone with a Gallery in a volume of its own: every store's files in one
/// listing, a file cut short left out, two files at one path never one over the other, and no file's name on stderr.
fn files_verbs() -> Result<(), Failed> {
    use ngfxe_testkit::synth::fat::{FatFile, FatSpec, volume};
    use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
    use ngfxe_testkit::synth::ppm::{FmanEntry, WindowSpec, window};
    let mut c = Checks::new("files");
    let t = TempDir::new("fw-cli-files").map_err(fail)?;
    let at = |name: &str| t.path().join(name).display().to_string();
    let made = phone(&PhoneSpec {
        files: vec![
            FileSpec::new("java/a.jar", 0x10_0001, b"one"),
            FileSpec::new("java/a.jar", 0x10_0001, b"two!"),
            FileSpec {
                size: 9,
                ..FileSpec::new("java/cut.jar", 0x10_0001, b"cut")
            },
        ],
        sectors: ngfxe_testkit::synth::cnt::store(&ngfxe_testkit::synth::cnt::slots_of(&volume(&FatSpec::phone(
            vec![FatFile::new("photos/Image001.jpg", &[7; 600])],
        )))),
        ..PhoneSpec::default()
    });
    let (die, ucp, out) = (at("phone.nor"), at("content.ucp"), at("out"));
    std::fs::write(&die, &made.die).map_err(fail)?;
    let (code, text, _) = run(&["fs", "list", &die]);
    let lines = [
        "dir         0  /",
        "dir         0  /java",
        "file        3  /java/a.jar",
        "file        4  /java/a.jar",
        "file        9  /java/cut.jar",
        "dir         0  /photos",
        "file      600  /photos/Image001.jpg",
        "7 objects",
    ];
    c.eq("list", (code, text.lines().collect::<Vec<_>>()), (0, lines.to_vec()))?;
    let (code, text, err) = run(&["fs", "extract", &die, "--out", &out]);
    c.eq("extract", code, 4)?;
    c.ok(
        &format!("what it wrote: {text}"),
        text.starts_with("extracted 2 files") && text.trim_end().ends_with("1 bad, 1 failed"),
    )?;
    c.ok(
        &format!("by their numbers: {err}"),
        err.lines()
            .any(|l| l.trim() == format!("bad      object {}", made.ids[2]))
            && err.contains(&format!("failed   object {}: ", made.ids[1]))
            && !err.contains("jar"),
    )?;
    let read = |p: &str| std::fs::read(t.path().join("out").join(p)).ok();
    c.eq("the first of the two", read("java/a.jar"), Some(b"one".to_vec()))?;
    c.eq("the Gallery's", read("photos/Image001.jpg"), Some(vec![7; 600]))?;
    c.eq("none cut short", read("java/cut.jar"), None)?;
    let content = [
        FmanEntry::file("/photos/", "Image001.jpg", 1, &[7; 600]),
        FmanEntry::file("/java/", "b.jar", 1, b"b"),
    ];
    std::fs::write(&ucp, window(&WindowSpec::ucp(&content))).map_err(fail)?;
    let (code, text, _) = run(&["fs", "compare", &die, &ucp]);
    let lines = [
        "MISSING /java/b.jar",
        "-- 1 UCP file(s) byte-identical on the die (600 bytes), 0 UCP folder(s), 1 problem(s)",
    ];
    c.eq("compare", (code, text.lines().collect::<Vec<_>>()), (1, lines.to_vec()))?;
    let blank = at("blank.nor");
    std::fs::write(&blank, vec![0xFF; 4096]).map_err(fail)?;
    let (code, _, err) = run(&["fs", "list", &blank]);
    c.ok(
        &format!("no phone's: {code} {err}"),
        code != 0 && err.contains("whose files can be read"),
    )?;
    c.finish()
}

/// `die unscramble` on a made phone's NOR as the chip stores it (its MCU enciphered by the test kit's reference): the
/// flash image written byte for byte; `identify` tells the NOR by its MCU's identity, its language pack beside; a flash
/// image in plaintext refused.
fn unscramble_verb() -> Result<(), Failed> {
    use ngfxe_testkit::synth::crypt::encrypt;
    use ngfxe_testkit::synth::die::ppm;
    use ngfxe_testkit::synth::phone::{PhoneSpec, phone};
    let mut c = Checks::new("die unscramble");
    let die = phone(&PhoneSpec {
        window: ppm(),
        ..PhoneSpec::default()
    })
    .die;
    let end = u32::from_be_bytes([die[0xFC], die[0xFD], die[0xFE], die[0xFF]]);
    let span = (end - 0x0100_0000 + 1) as usize;
    let mut nor = die.clone();
    encrypt(&mut nor[..span], 0x0100_0000, 0x2B67, 0x84, &[]);
    let t = TempDir::new("fw-cli-unscramble").map_err(fail)?;
    let (input, out, again) = (
        t.path().join("read.bin"),
        t.path().join("die.nor"),
        t.path().join("again.nor"),
    );
    std::fs::write(&input, &nor).map_err(fail)?;
    let (i, o, a) = (
        input.display().to_string(),
        out.display().to_string(),
        again.display().to_string(),
    );
    let (code, v) = run_json(&["die", "unscramble", &i, "-o", &o])?;
    c.eq("exit", code, 0)?;
    c.ok(
        "the flash image, byte for byte",
        std::fs::read(&out).map_err(fail)? == die,
    )?;
    c.eq("the MCU's span", v["mcu_bytes"].as_u64(), Some(span as u64))?;
    c.eq("the key's method", v["key"]["method"].as_str(), Some("anchor4"))?;
    c.eq("the MCU's identity", v["identity"]["product"].as_str(), Some("ZZ-0"))?;
    let (code, v) = run_json(&["identify", &i])?;
    c.eq("identify's exit", code, 0)?;
    let r = &v["records"][0];
    c.eq("its format", r["format"].as_str(), Some("phone.dct4-nor-stored"))?;
    c.eq(
        "its MCU's version",
        r["mcu"]["identity"]["version"].as_str(),
        Some("z9.99"),
    )?;
    c.eq("its language pack", r["pack"]["kind"].as_str(), Some("language"))?;
    c.eq(
        "a flash image in plaintext is refused",
        run(&["die", "unscramble", &o, "-o", &a]).0,
        3,
    )?;
    c.ok("and nothing written", !again.exists())?;
    c.finish()
}

/// `decrypt --mcu`: a pack its build keeps enciphered, in plaintext from its own base under the key of the build's MCU
/// image; refused without the image, with another file in its place and over an existing file.
fn decrypt_data_verb() -> Result<(), Failed> {
    use ngfxe_testkit::synth::die::{ENCIPHERED_BASE, enciphered, ppm};
    let mut c = Checks::new("decrypt --mcu");
    let (main, pack) = enciphered(&ppm(), 0x2B67, false);
    let t = TempDir::new("fw-cli-decrypt-data").map_err(fail)?;
    let at = |name: &str| t.path().join(name).display().to_string();
    let (m, p, o) = (at("main.fls"), at("pack.fls"), at("pack.bin"));
    std::fs::write(&m, &main).map_err(fail)?;
    std::fs::write(&p, &pack).map_err(fail)?;
    c.eq("a pack alone is refused", run(&["decrypt", &p, "-o", &o]).0, 2)?;
    c.eq(
        "a pack for an image is refused",
        run(&["decrypt", &p, "--mcu", &p, "-o", &o]).0,
        2,
    )?;
    let (code, v) = run_json(&["decrypt", &p, "--mcu", &m, "-o", &o])?;
    c.eq("exit", code, 0)?;
    c.ok("the plaintext", std::fs::read(&o).map_err(fail)? == ppm())?;
    let base = format!("0x{ENCIPHERED_BASE:08X}");
    c.eq("its base", v["image"]["base"].as_str(), Some(base.as_str()))?;
    c.eq("its window", v["window"].as_str(), Some(base.as_str()))?;
    c.ok(
        "the key's report is its method alone",
        v["key"].as_object().is_some_and(|k| k.len() == 1),
    )?;
    let (code, out, _) = run(&["decrypt", &p, "--mcu", &m, "-o", &o]);
    c.eq("not over an existing file", code, 1)?;
    c.ok("nor the key printed", !out.to_lowercase().contains("2b67"))?;
    c.finish()
}

fn identify_golden() -> Result<(), Failed> {
    let mut c = Checks::new("identify");
    let printed = identify_printed()?;
    let golden: String = IDENTIFY
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect();
    if printed != golden {
        // the whole text, for a deliberate re-record (the golden's `#` lines stay as they are)
        golden::record_line("identify.txt", printed.trim_end_matches('\n')).map_err(fail)?;
        let at = printed
            .lines()
            .zip(golden.lines())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| printed.lines().count().min(golden.lines().count()));
        return Err(fail(format!(
            "identify prints other bytes than tests/golden/identify.txt from line {}: {:?} for {:?}",
            at + 1,
            printed.lines().nth(at),
            golden.lines().nth(at)
        )));
    }
    c.ok("the six inputs, both forms", true)?;
    c.finish()
}

// ---------------------------------------------------------------------------------------------------------------
// the MCU facts, the tools' half

/// A golden input's file: under the corpus, or a die or a work file of `ngfxe factory build` under ngfxe's dies
/// (`dies:<build>/r3/final.nor`, `dies:<build>/r3/work/…`).
fn facts_input(corpus: &Corpus, dies: Option<&Path>, input: &str) -> Option<PathBuf> {
    if let Some(rel) = input.strip_prefix("corpus:") {
        return Some(corpus.path(rel));
    }
    let rel = input.strip_prefix("dies:")?;
    dies.map(|d| rel.split('/').fold(d.to_path_buf(), |p, s| p.join(s)))
}

/// `f` over `items` on [`trial::jobs`] threads, the results in `items`' order.
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let jobs = trial::jobs().clamp(1, items.len().max(1));
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..jobs)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            break mine;
                        };
                        mine.push((i, f(item)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

/// `identify --json` and `mcu landmarks --json` on one input.
fn facts_run(path: &Path) -> Result<(serde_json::Value, serde_json::Value), Failed> {
    let p = path.to_str().unwrap();
    let (_, id) = run_json(&["identify", p])?;
    let (_, lm) = run_json(&["mcu", "landmarks", p])?;
    Ok((id, lm))
}

fn mcu_facts(corpus: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    // a broken cache root fails the trial; without the dies their rows are left out
    let dies = match dies_root() {
        Ok(d) => Some(d),
        Err(e @ CacheError::Usage(_)) => return Err(Failed::from(e.to_string())),
        Err(CacheError::Unavailable(_)) => None,
    };
    let rows: Vec<(golden::McuFactsRow, PathBuf)> = golden::mcu_facts(MCU_FACTS)
        .into_iter()
        .filter_map(|row| {
            let path = facts_input(corpus, dies.as_deref(), &row.input)?;
            path.is_file().then_some((row, path))
        })
        .collect();
    // the inputs are independent: they run on the job quota's threads, the checks below in the golden's order
    let outs = par_map(&rows, |(_, path)| facts_run(path));
    let mut ran = 0;
    for ((row, _), out) in rows.iter().zip(outs) {
        let (id, lm) = out?;
        let r = &id["records"][0];
        let m = &r["mcu"];
        let what = &row.input;
        // an input that is no MCU image prints no facts: the golden's FORMAT texts
        let text = |v: &serde_json::Value| v.as_str().map(str::to_owned);
        let ident = text(&m["e1"]["ident"]).unwrap_or_else(|| "FORMAT".to_owned());
        let entry = text(&m["e1"]["entry"]);
        let ppm = text(&m["e1"]["ppm"]);
        c.eq(&format!("{what}: ident"), sha16(&ident), row.groups[0].clone())?;
        if let (Some(entry), Some(ppm)) = (entry, ppm) {
            c.eq(&format!("{what}: entry"), sha16(&entry), row.groups[1].clone())?;
            c.eq(&format!("{what}: ppm"), sha16(&ppm), row.groups[2].clone())?;
            c.eq(&format!("{what}: span"), m["span"].as_u64(), Some(u64::from(row.span)))?;
        }
        c.eq(
            &format!("{what}: rw"),
            lm["e1"]["rw"].as_str().map(sha16),
            Some(row.groups[3].clone()),
        )?;
        c.eq(
            &format!("{what}: sig"),
            lm["e1"]["sig"].as_str().map(sha16),
            Some(row.groups[4].clone()),
        )?;
        c.eq(
            &format!("{what}: landmarks' span"),
            lm["span"].as_u64(),
            Some(u64::from(row.span)),
        )?;
        ran += 1;
    }
    c.ok(&format!("{ran} inputs, at least the corpus's 34"), ran >= 34)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the chain through the surface

/// The VFS path of member `name` (through `via`) in the installer at `path`, as the session names it.
fn member_path(path: &Path, via: Option<&str>, name: &str) -> Result<String, Failed> {
    let s = ngfxe_fw_facade::Session::new(
        ngfxe_fw_facade::Config::default(),
        ngfxe_fw_facade::HostServices::default(),
    )
    .map_err(fail)?;
    let d = ngfxe_fw_core::ctx::DefaultCtx::default();
    let ctx = d.ctx();
    let root = ngfxe_fw_host::open_path(&s, path, &ctx).map_err(fail)?;
    let from = match via {
        Some(v) => ngfxe_fw_facade::package::find(&s, root, v, &ctx).map_err(fail)?,
        None => root,
    };
    let n = ngfxe_fw_facade::package::find(&s, from, name, &ctx).map_err(fail)?;
    Ok(s.path_of(n).map_err(fail)?.as_str().to_owned())
}

/// The bytes of the member `name` of the installer at `path` (inside `via` when given).
fn member_bytes(path: &Path, via: Option<&str>, name: &str) -> Result<Vec<u8>, Failed> {
    let s = ngfxe_fw_facade::Session::new(
        ngfxe_fw_facade::Config::default(),
        ngfxe_fw_facade::HostServices::default(),
    )
    .map_err(fail)?;
    let d = ngfxe_fw_core::ctx::DefaultCtx::default();
    let ctx = d.ctx();
    let root = ngfxe_fw_host::open_path(&s, path, &ctx).map_err(fail)?;
    let from = match via {
        Some(v) => ngfxe_fw_facade::package::find(&s, root, v, &ctx).map_err(fail)?,
        None => root,
    };
    let n = ngfxe_fw_facade::package::find(&s, from, name, &ctx).map_err(fail)?;
    ngfxe_fw_facade::package::bytes(&s, n).map_err(fail)
}

fn root_path(input: &str) -> Option<PathBuf> {
    let (root, rel) = match input.split_once(':')? {
        ("corpus", r) => (Root::Corpus, r),
        ("firmwares", r) => (Root::Firmwares, r),
        _ => return None,
    };
    Corpus::open(root).ok().flatten().map(|c| c.path(rel))
}

fn decrypts(c: &mut Checks) -> Result<(), Failed> {
    let t = TempDir::new("fw-decrypt").map_err(fail)?;
    for l in CHAIN
        .lines()
        .filter(|l| l.split('\t').next().is_some_and(|id| ANCHORS.contains(&id)))
    {
        let f: Vec<&str> = l.split('\t').collect();
        let Some(inst) = root_path(f[1]) else { continue };
        let via = (f[2] != "-").then_some(f[2]);
        let vfs = member_path(&inst, via, f[3])?;
        let out = t.path().join(format!("{}.bin", f[0]));
        let (code, v) = run_json(&["decrypt", &vfs, "-o", out.to_str().unwrap()])?;
        c.eq(&format!("{}: exit", f[0]), code, 0)?;
        c.eq(
            &format!("{}: the plaintext", f[0]),
            v["image"]["sha256"].as_str().map(str::to_owned),
            Some(f[7].to_owned()),
        )?;
        c.eq(
            &format!("{}: the key's method", f[0]),
            v["key"]["method"].as_str(),
            Some("anchor4"),
        )?;
        c.ok(
            &format!("{}: no key value printed", f[0]),
            v["key"].get("value").is_none(),
        )?;
        c.ok(
            &format!("{}: the key's report is its method alone", f[0]),
            v["key"].as_object().is_some_and(|k| k.len() == 1),
        )?;
        let written = std::fs::read(&out).map_err(fail)?;
        c.eq(
            &format!("{}: the file", f[0]),
            sha256_hex(&written).to_string(),
            f[7].to_owned(),
        )?;
        c.eq(
            &format!("{}: not over an existing file", f[0]),
            run(&["decrypt", &vfs, "-o", out.to_str().unwrap()]).0,
            1,
        )?;
    }
    Ok(())
}

fn pm_and_dies(corpus: &Corpus, fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let t = TempDir::new("fw-dies").map_err(fail)?;
    // the reference implementation's laid dies
    let layings = golden::layings(LAID_DIES);
    let row = |b: &str, v: &str| golden::laying(&layings, b, v).ok_or_else(|| fail("no laid-dies row"));
    // (build, installer, mcu member, ppm, ucp, the corpus MCU, .pm, --sw-type)
    type Case<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        Option<&'a str>,
    );
    let cases: [Case<'_>; 2] = [
        (
            "rh20-0408",
            "6220 RH-20/rh20_408.exe",
            "rh2040pra04.080",
            "rh2040_04.08g",
            "rh2040_04.08.ucp_g",
            "2-firmware/decrypted/dec_0408.bin",
            "4-pm-files/6220.pm",
            None,
        ),
        (
            "rm37-0310",
            "6610i RM-37/RM-37_DP_ver_1_0_mcusw_03_10.exe",
            "rm-3703.100",
            "rm-3703.10c",
            "rm-3703.10.ucp_c",
            "2-firmware/decrypted-siblings/6610i-RM37-03.10.bin",
            "4-pm-files/6610i.pm",
            Some("auto"),
        ),
    ];
    for (b, inst, mcu, ppm, ucp, image, pm, sw) in cases {
        let inst_path = fw.path(inst);
        if !inst_path.is_file() {
            continue;
        }
        let img = corpus.path(image);
        let pm_path = corpus.path(pm);
        let flat = t.path().join(format!("{b}.pmm"));
        let mut a = vec![
            "pm",
            "import",
            "--pm",
            pm_path.to_str().unwrap(),
            "--image",
            img.to_str().unwrap(),
            "-o",
            flat.to_str().unwrap(),
        ];
        if let Some(s) = sw {
            a.extend(["--sw-type", s]);
        }
        let (code, v) = run_json(&a)?;
        c.eq(&format!("{b}: pm import"), code, 0)?;
        let stage_a = row(b, "mcu+ucp+pmm")?;
        c.eq(
            &format!("{b}: the flat PMM (the factory's)"),
            v["sha256"].as_str().map(|s| &s[..16]),
            stage_a.input("pmm"),
        )?;
        // the factory's content-extraction die: the MCU, the UCP's container, the flat PMM
        let ucp_vfs = member_path(&inst_path, None, ucp)?;
        let die = t.path().join(format!("{b}-a.nor"));
        let (code, v) = run_json(&[
            "die",
            "lay",
            "--firmware",
            img.to_str().unwrap(),
            "--ppm",
            &ucp_vfs,
            "--pmm",
            flat.to_str().unwrap(),
            "-o",
            die.to_str().unwrap(),
        ])?;
        c.eq(&format!("{b}: die lay"), code, 0)?;
        c.eq(
            &format!("{b}: the laid die (mcu+ucp+pmm)"),
            v["sha256"].as_str(),
            Some(stage_a.laid.as_str()),
        )?;
        // the static die from the containers: the laid die of mcu+ppm+pmm
        let want = &row(b, "mcu+ppm+pmm")?.laid;
        let mcu_vfs = member_path(&inst_path, None, mcu)?;
        let ppm_vfs = member_path(&inst_path, None, ppm)?;
        let st = t.path().join(format!("{b}-s.nor"));
        let mut a = vec![
            "die",
            "assemble",
            "--mcu",
            &mcu_vfs,
            "--ppm",
            &ppm_vfs,
            "--pm",
            pm_path.to_str().unwrap(),
            "-o",
            st.to_str().unwrap(),
        ];
        if let Some(s) = sw {
            a.extend(["--sw-type", s]);
        }
        let (code, v) = run_json(&a)?;
        c.eq(&format!("{b}: die assemble"), code, 0)?;
        c.eq(
            &format!("{b}: the static die (mcu+ppm+pmm)"),
            v["summary"]["sha256"].as_str(),
            Some(want.as_str()),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// an 8 MiB die

/// The 3100's 06.31 on its 8 MiB die: its MCU image decrypted, its store imported from the product file, then laid with
/// the language pack's container (the window its erase area, `0x01550000..=0x0167FFFF`) and with the pack flattened.
fn eight_mib_lay(corpus: &Corpus, fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    const STORE: usize = 0x0068_0000;
    let inst = fw.path("3100-3120 RH-19/RH-19dp_v_10.00__mcu06.31.exe");
    let t = TempDir::new("fw-8mib").map_err(fail)?;
    let at = |name: &str| t.path().join(name).display().to_string();
    let (img, flat, kept, flat_ppm, refused) =
        (at("mcu.img"), at("store.pmm"), at("kept.nor"), at("c.ppm"), at("x.nor"));
    let mcu = member_path(&inst, Some("archive.dpc"), "rh19__06.310")?;
    let ppm = member_path(&inst, Some("archive.dpc"), "rh19__06.31c")?;
    c.eq("06.31: decrypt", run(&["decrypt", &mcu, "-o", &img]).0, 0)?;
    let pm = corpus.path("4-pm-files/3100.PM").display().to_string();
    let (code, v) = run_json(&["pm", "import", "--pm", &pm, "--image", &img, "-o", &flat])?;
    c.eq("06.31: pm import", code, 0)?;
    c.eq("06.31: the store's base", v["base"].as_str(), Some("0x01680000"))?;
    // with the pack's container: the store stays
    let lay = |ppm: &str, out: &str| {
        run(&[
            "die",
            "lay",
            "--firmware",
            &img,
            "--ppm",
            ppm,
            "--pmm",
            &flat,
            "--pmm-base",
            "0x01680000",
            "--nor-size",
            "0x800000",
            "-o",
            out,
        ])
    };
    c.eq("06.31: die lay with the pack's container", lay(&ppm, &kept).0, 0)?;
    let die = std::fs::read(&kept).map_err(fail)?;
    let store = std::fs::read(&flat).map_err(fail)?;
    c.eq("06.31: the die's size", die.len(), 0x0080_0000)?;
    c.ok(
        "06.31: the store laid above the window stays",
        die.get(STORE..STORE + store.len()) == Some(&store[..]),
    )?;
    // with the pack flattened: the header's window at the default size would cover the store, refused in words
    let pack = member_bytes(&inst, Some("archive.dpc"), "rh19__06.31c")?;
    let window = ngfxe_fw_facade::window::window(pack, &ngfxe_fw_core::Limits::default()).map_err(fail)?;
    std::fs::write(&flat_ppm, &window.bytes).map_err(fail)?;
    let (code, _, err) = lay(&flat_ppm, &refused);
    c.ok("06.31: die lay with the pack flattened is refused", code != 0)?;
    c.ok(
        "06.31: the refusal says why",
        err.contains("the PPM window 0x01550000 + 2097152, the default size at the image header's base, would erase"),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the NFP key (secret)

/// The first NFP package of `tests/golden/dct3-nfp.tsv` whose members are all encrypted: its file under the DCT-3
/// root, the package's path inside it, its member count.
fn nfp_package() -> (&'static str, &'static str, usize) {
    DCT3_NFP
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("file\t"))
        .find_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let (members, encrypted) = (f.get(2)?.parse().ok()?, f.get(3)?.parse::<usize>().ok()?);
            (members == encrypted).then_some((f[0], f[1], members))
        })
        .unwrap()
}

/// The user's NFP key file, when this host has one (`NGFXE_NFP_KEY_FILE`).
fn user_key_file() -> Option<PathBuf> {
    std::env::var_os("NGFXE_NFP_KEY_FILE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn nfp_key(dct3: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (file, path, members) = nfp_package();
    let pkg = format!("{}!/{path}", dct3.path(file).to_str().unwrap());
    let t = TempDir::new("fw-nfp").map_err(fail)?;
    let (code, v) = run_json(&["identify", &pkg])?;
    c.eq("the package identifies without a key", code, 0)?;
    c.eq(
        "… as an NFP package",
        v["records"][0]["format"].as_str(),
        Some("archive.zip.nfp"),
    )?;
    let out = |n: &str| t.path().join(n).to_str().unwrap().to_owned();
    if user_key_file().is_none() {
        let (code, _, err) = run(&["extract", &pkg, "-o", &out("none")]);
        c.eq("no key: the members are key-gated", code, 3)?;
        c.ok(
            "… a ZipCrypto key required, no key was given",
            err.contains("`zipcrypto` key is required") && !err.contains("not accepted"),
        )?;
    }
    // a wrong key: offered to the archive layer, refused on its fingerprint; nothing decrypts, nothing prints it
    let secret = "ngfxe-fw-cli-not-the-nfp-key";
    let wrong = t.path().join("wrong.key");
    std::fs::write(&wrong, format!("{secret}\r\n")).map_err(fail)?;
    let wrong = wrong.to_str().unwrap();
    let (code, stdout, err) = run(&["--nfp-key-file", wrong, "extract", &pkg, "-o", &out("wrong")]);
    c.eq("a wrong key: still key-gated", code, 3)?;
    c.ok(
        "… the key given named as not accepted",
        err.contains("was not accepted"),
    )?;
    c.ok(
        "… the key never printed",
        !stdout.contains(secret) && !err.contains(secret),
    )?;
    let (code, v) = run_json(&["--nfp-key-file", wrong, "identify", &pkg])?;
    c.eq("a wrong key: the package still identifies", code, 0)?;
    c.ok("… the key never printed (JSON)", !v.to_string().contains(secret))?;
    // a key file that cannot be read: a usage error naming the flag, before any verb runs
    let (code, _, err) = run(&["--nfp-key-file", &out("absent.key"), "identify", &pkg]);
    c.eq("an unreadable key file", code, 2)?;
    c.ok("… named by its flag", err.contains("--nfp-key-file"))?;
    // the user's key, where this host has it: every member decrypts (the archive layer checks each CRC-32)
    if let Some(key) = user_key_file() {
        let (code, v) = run_json(&[
            "--nfp-key-file",
            key.to_str().unwrap(),
            "extract",
            &pkg,
            "-o",
            &out("keyed"),
        ])?;
        c.eq("the user's key: every member extracted", code, 0)?;
        c.eq("… all of them", v["extracted"].as_u64(), Some(members as u64))?;
        let key_bytes = std::fs::read(&key).map_err(fail)?;
        let key_text = String::from_utf8_lossy(&key_bytes).trim_end().to_owned();
        c.ok("… the key never printed", !v.to_string().contains(&key_text))?;
    }
    Ok(())
}

fn main() {
    let mut trials = vec![
        Trial::test("ngfxe-fw: usage and exit codes", usage),
        Trial::test(
            "ngfxe-fw: a made phone's files listed, written out and compared",
            files_verbs,
        ),
        Trial::test(
            "ngfxe-fw: identify prints the golden's bytes of six synthesised inputs (--json and text)",
            identify_golden,
        ),
        Trial::test(
            "ngfxe-fw: mcu tiku-dsp and tiku-chip on a synthesised TIKU image",
            tiku_verbs,
        ),
        Trial::test(
            "ngfxe-fw: die unscramble and identify on a made phone's NOR as the chip stores it",
            unscramble_verb,
        ),
        Trial::test(
            "ngfxe-fw: decrypt --mcu on a synthesised build's enciphered pack",
            decrypt_data_verb,
        ),
    ];
    trials.push(trial::root_trial(
        "ngfxe-fw: the MCU facts, the tools' half (identify, mcu landmarks) against the recorded values",
        Root::Corpus,
        &["2-firmware/decrypted-siblings"],
        mcu_facts,
    ));
    trials.push(trial::root_trial(
        "ngfxe-fw: decrypt the anchors' containers through their installers",
        Root::Firmwares,
        &["6220 RH-20", "6610i RM-37"],
        |_, c| decrypts(c),
    ));
    trials.push(trial::root_trial(
        "ngfxe-fw: pm import, die lay and die assemble give the factory's inputs and the recorded laid dies",
        Root::Firmwares,
        &["6220 RH-20/rh20_408.exe"],
        |fw, c| {
            let corpus = Corpus::open(Root::Corpus)
                .map_err(fail)?
                .ok_or_else(|| fail("no corpus"))?;
            pm_and_dies(&corpus, fw, c)
        },
    ));
    trials.push(trial::root_trial(
        "ngfxe-fw: die lay on an 8 MiB die keeps the store with the pack's container, refuses with it flattened",
        Root::Firmwares,
        &["3100-3120 RH-19/RH-19dp_v_10.00__mcu06.31.exe"],
        |fw, c| {
            let corpus = Corpus::open(Root::Corpus)
                .map_err(fail)?
                .ok_or_else(|| fail("no corpus"))?;
            eight_mib_lay(&corpus, fw, c)
        },
    ));
    trials.push(trial::root_trial(
        "ngfxe-fw: the NFP key offered to every operation (--nfp-key-file, NGFXE_NFP_KEY_FILE), never printed",
        Root::Dct3Firmwares,
        &[nfp_package().0],
        nfp_key,
    ));
    trial::run(trials);
}
