// SPDX-License-Identifier: MPL-2.0

//! `guard`: no firmware, packages, keys, per-unit identity or passwords in git.
//!
//! Name rules catch a file by what it is called: `name-extension` (the extension of a flash or image file, a package or
//! archive, or a unit or credential file) and `name-family` (a `.ppm_`, `.ucp_` or `.image_` suffix family). Content
//! rules catch it whatever it is called: `cabinet` (`ISc(` / `MSCF` at offset 0), `ppm-window` (`PPM\0` / `\0MPP` in
//! the first 64 KiB), `mcu-header` (`PeaK` at +0x28; files of 1 MiB or more with a big-endian ARM branch at +0x100),
//! `flash-die` (a power-of-two die of 1 MiB or more), `pm-structure` (`.pm` structure), `imei-list` (`.psw`-like IMEI
//! lists), `password` (`Password=` with a real value), `high-entropy` (high-entropy blobs over 16 KiB), `imei-number`
//! (15-digit numbers with a valid Luhn check digit), `key-table` (key tables: a key-named TSV/CSV column with three or
//! more 16-bit hex values, or cipher-name key tokens) and `pe-image` (PE images over 64 KiB). Every rule applies to
//! every file: no path is exempt from one. The guard reads the index in `--staged` mode, so `git add fw.bin && rm
//! fw.bin` cannot slip past it.
//!
//! A deliberate binary passes by a record that names it with its SHA-256 (a skin package's pictures by its manifest, a
//! product's photo by its `facts.yaml`, a test medium by `test-media.yaml`) under `[derived]` ([`crate::checks::derived_allow`], which also refuses the
//! catalog photos and skin originals its rules name; originals are kept outside the repository,
//! `docs/decisions.md#catalog-originals-kept-out`), or by a hand row of `[guard].allow`. `--push` refuses a push that
//! carries a Git LFS pointer: the repository holds no Git LFS file.

use std::path::Path;

use anyhow::Result;
use ngfxe_bytes::endian::be_u32;
use ngfxe_digest::sha256_hex;
use ngfxe_testkit::imei;

use crate::checks::derived_allow::{self, Verdict, View};
use crate::util::policy;
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;
use crate::util::report::Print as _;

/// `guard`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("guard", |root| check(root, Source::Worktree), self_test);

const NAME_EXTS: &[&str] = &[
    // flash and image files
    "fls", "mcu", "ppm", "pmm", "ucp", "fia", "fpsx", "rpl", "mcusw", "dec", "nvram", "pmstate", "flash", "dump", "bin",
    "nor", // packages and archives
    "exe", "cab", "hdr", "dpc", "msi", "rar", "zip", "7z", "nfp", "nep", // unit and credential files
    "pm", "psw", "pri", "prl", "bss", "spt", "sim",
];
const NAME_FAMILIES: &[&str] = &[".ppm_", ".ucp_", ".image_"];

fn name_rule(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if let Some((_, ext)) = name.rsplit_once('.')
        && NAME_EXTS.contains(&ext)
    {
        return Some(format!(
            "name-extension: extension `.{ext}` is a firmware, package or unit file"
        ));
    }
    NAME_FAMILIES
        .iter()
        .find(|f| name.contains(*f))
        .map(|f| format!("name-family: suffix family `{f}*`"))
}

fn find(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Binary rules: apply everywhere, the record included.
fn binary_rules(d: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if d.starts_with(b"ISc(") {
        out.push("cabinet: InstallShield cabinet (`ISc(` at 0)".to_owned());
    }
    if d.starts_with(b"MSCF") && be_u32(d, 4) == Some(0) {
        out.push("cabinet: Microsoft cabinet (`MSCF` at 0)".to_owned());
    }
    let head = &d[..d.len().min(64 * 1024)];
    if find(head, b"PPM\0") || find(head, b"\0MPP") {
        out.push("ppm-window: PPM window (`PPM\\0` or `\\0MPP`)".to_owned());
    }
    if d.get(0x28..0x2C) == Some(b"PeaK") {
        out.push("mcu-header: MCU header (`PeaK` at +0x28)".to_owned());
    }
    if d.len() >= 1 << 20 && d.get(0x100) == Some(&0xEA) {
        out.push("mcu-header: 1 MiB or more with a big-endian ARM branch at +0x100".to_owned());
    }
    if d.len() >= 1 << 20 && d.len().is_power_of_two() && d.get(0x28..0x2C) == Some(b"PeaK") {
        out.push("flash-die: a power-of-two die with an MCU header".to_owned());
    }
    if d.len() > 64 * 1024
        && d.starts_with(b"MZ")
        && let Some(pe) = d
            .get(0x3C..0x40)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        && d.get(pe..pe + 4) == Some(b"PE\0\0")
    {
        out.push("pe-image: a PE image over 64 KiB".to_owned());
    }
    out
}

/// Text rules: everywhere except the frozen record.
fn text_rules(path: &str, d: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if util::tree::binary(d) {
        // `high-entropy`: binary blobs over 16 KiB that are not a known media type
        let media = [
            "png", "jpg", "jpeg", "webp", "gif", "ico", "pdf", "woff", "woff2", "ttf", "wasm",
        ];
        let ext = path
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if d.len() > 16 * 1024 && !media.contains(&ext.as_str()) && entropy(d) > 7.5 {
            out.push("high-entropy: a high-entropy binary blob over 16 KiB".to_owned());
        }
        return out;
    }
    let text = String::from_utf8_lossy(d);
    let key_token = ["dct4", "crypt:"].concat();
    let mut pm_sections = 0;
    let mut pm_values = 0;
    let mut psw_rows = 0;
    for (no, line) in text.lines().enumerate() {
        let t = line.trim();
        // `password`
        if let Some(v) = t.strip_prefix("Password=") {
            let v = v.trim();
            if !v.is_empty() && !(v.starts_with('<') && v.ends_with('>')) {
                out.push(format!("password: line {}: `Password=` with a value", no + 1));
            }
        }
        // `pm-structure`
        if t.starts_with('[')
            && t.ends_with(']')
            && t.len() > 2
            && t[1..t.len() - 1].bytes().all(|c| c.is_ascii_digit())
        {
            pm_sections += 1;
        }
        if let Some((k, v)) = t.split_once('=')
            && !k.is_empty()
            && k.bytes().all(|c| c.is_ascii_digit())
            && !v.is_empty()
            && v.bytes().all(|c| c.is_ascii_hexdigit())
        {
            pm_values += 1;
        }
        // `imei-list` and `imei-number`: standalone 15-digit numbers with a valid Luhn digit (a run inside a hex string
        // or an identifier is not an IMEI: both neighbours must be non-alphanumeric)
        let b = line.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_digit()) {
                let mut j = i;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                let alone =
                    (i == 0 || !b[i - 1].is_ascii_alphanumeric()) && (j == b.len() || !b[j].is_ascii_alphanumeric());
                if j - i == 15 && alone && std::str::from_utf8(&b[i..j]).is_ok_and(imei::is_luhn_valid) {
                    out.push(format!(
                        "imei-number: line {}: a 15-digit number with a valid Luhn check digit (an IMEI?)",
                        no + 1
                    ));
                    if line.contains('\t') {
                        psw_rows += 1;
                    }
                }
                i = j;
            } else {
                i += 1;
            }
        }
        // `key-table`: key tokens written as the cipher name, a colon and four hex digits (the needle is built at run
        // time so that this file does not match itself)
        let lower_line = line.to_ascii_lowercase();
        let mut from = 0;
        while let Some(at) = lower_line[from..].find(&key_token) {
            let after = from + at + key_token.len();
            let hex = lower_line
                .as_bytes()
                .get(after..after + 4)
                .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit));
            if hex {
                out.push(format!("key-table: line {}: a cipher-name key token", no + 1));
                break;
            }
            from = after;
        }
    }
    if pm_sections >= 2 && pm_values >= 3 {
        out.push(format!(
            "pm-structure: `.pm` structure ({pm_sections} [n] sections, {pm_values} n=HEX lines)"
        ));
    }
    if psw_rows >= 3 {
        out.push(format!(
            "imei-list: {psw_rows} tab-separated rows with IMEI-format numbers (a .psw list?)"
        ));
    }
    // `key-table`: key-named columns in TSV/CSV with >= 3 16-bit hex values
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".tsv") || lower.ends_with(".csv") {
        let sep = if lower.ends_with(".tsv") { '\t' } else { ',' };
        let mut lines = text.lines().filter(|l| !l.starts_with('#'));
        if let Some(header) = lines.next() {
            let cols: Vec<usize> = header
                .split(sep)
                .enumerate()
                .filter(|(_, h)| {
                    let h = h.to_ascii_lowercase();
                    h.contains("key") || h.contains("basecode")
                })
                .map(|(i, _)| i)
                .collect();
            if !cols.is_empty() {
                let mut hexes = 0;
                for l in lines {
                    let cells: Vec<&str> = l.split(sep).collect();
                    for &c in &cols {
                        if let Some(v) = cells.get(c) {
                            let v = v.trim().trim_start_matches("0x");
                            if v.len() == 4 && v.bytes().all(|b| b.is_ascii_hexdigit()) {
                                hexes += 1;
                            }
                        }
                    }
                }
                if hexes >= 3 {
                    out.push(format!(
                        "key-table: a key-named column holds {hexes} 16-bit hex values (a key table)"
                    ));
                }
            }
        }
    }
    out
}

/// The text rules over a commit's message (`check-commits`): an IMEI, a password, a key, a unit's `.pm` lines.
pub(crate) fn message_findings(message: &str) -> Vec<String> {
    text_rules("", message.as_bytes())
}

fn entropy(d: &[u8]) -> f64 {
    let mut counts = [0u64; 256];
    for &b in d {
        counts[b as usize] += 1;
    }
    let n = d.len() as f64;
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f64 / n;
            -p * p.log2()
        })
        .sum()
}

/// All findings for one file.
fn scan(path: &str, d: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(n) = name_rule(path) {
        out.push(n);
    }
    out.extend(binary_rules(d));
    out.extend(text_rules(path, d));
    out
}

/// Every blob a set of commits adds or changes, as (commit, path, blob id), deduplicated by blob.
fn commit_blobs(root: &Path, commits: &[String]) -> Result<Vec<(String, String, String)>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for c in commits {
        let raw = util::process::run_capture(
            root,
            "git",
            &[
                "diff-tree",
                "-r",
                "--no-commit-id",
                "--root",
                "-z",
                "--diff-filter=ACMR",
                c,
            ],
        )?;
        let mut parts = raw.split('\0').filter(|s| !s.is_empty());
        while let (Some(meta), Some(path)) = (parts.next(), parts.next()) {
            // `:<old mode> <new mode> <old id> <new id> <status>`; a submodule's commit is not a blob here
            if meta.split_whitespace().nth(1) == Some(util::tree::GITLINK_MODE) {
                continue;
            }
            let blob = meta.split_whitespace().nth(3).unwrap_or_default().to_owned();
            if blob.chars().all(|ch| ch == '0') || !seen.insert(blob.clone()) {
                continue;
            }
            out.push((c.clone(), path.to_owned(), blob));
        }
    }
    Ok(out)
}

/// `cargo xtask guard [--staged|--push|--history] | --self-test`: the report printed, whether it is clean.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let has = |name: &str| util::args::has(rest, name);
    Ok(if has("--self-test") {
        self_test().print()
    } else if has("--push") {
        check_commits(root, false)?.print()
    } else if has("--history") {
        check_commits(root, true)?.print()
    } else {
        check(root, Source::of(rest))?.print()
    })
}

/// `guard --push` (the pre-push hook: git's `<local ref> <local sha> <remote ref> <remote sha>` lines on stdin) and
/// `guard --history` (every reachable commit): the content and name rules over every blob those commits add.
pub(crate) fn check_commits(root: &Path, history: bool) -> Result<Report> {
    let mut r = Report::new(if history { "guard --history" } else { "guard --push" });
    let pol = policy::load(root)?;
    let mut commits: Vec<String> = Vec::new();
    if history {
        commits = util::process::run_capture(root, "git", &["rev-list", "--all"])?
            .lines()
            .map(str::to_owned)
            .collect();
    } else {
        let mut input = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)?;
        for line in input.lines() {
            let f: Vec<&str> = line.split_whitespace().collect();
            let (Some(local), Some(remote)) = (f.get(1), f.get(3)) else {
                continue;
            };
            if local.chars().all(|c| c == '0') {
                continue; // a branch deletion pushes nothing
            }
            let range: Vec<String> = if remote.chars().all(|c| c == '0') {
                vec![(*local).to_owned(), "--not".to_owned(), "--remotes".to_owned()]
            } else {
                vec![format!("{remote}..{local}")]
            };
            let mut args = vec!["rev-list"];
            args.extend(range.iter().map(String::as_str));
            commits.extend(
                util::process::run_capture(root, "git", &args)?
                    .lines()
                    .map(str::to_owned),
            );
        }
    }
    let blobs = commit_blobs(root, &commits)?;
    let data = util::tree::read_blobs(root, &blobs.iter().map(|(_, _, b)| b.clone()).collect::<Vec<_>>())?;
    // the records each commit holds judge the files it adds
    let mut verdicts = vec![Verdict::Unrecorded; blobs.len()];
    let mut by_commit: std::collections::BTreeMap<&str, Vec<usize>> = std::collections::BTreeMap::new();
    for (i, (c, _, _)) in blobs.iter().enumerate() {
        by_commit.entry(c.as_str()).or_default().push(i);
    }
    for (c, idx) in by_commit {
        let entries: Vec<(&str, &[u8])> = idx
            .iter()
            .filter_map(|&i| Some((blobs.get(i)?.1.as_str(), data.get(i)?.as_slice())))
            .collect();
        let judged = derived_allow::judge(&View::Commit(root, c), &pol.derived, &entries)?;
        for (i, v) in idx.into_iter().zip(judged) {
            if let Some(slot) = verdicts.get_mut(i) {
                *slot = v;
            }
        }
    }
    // a push carrying a Git LFS pointer is refused
    if !history {
        let pointers: Vec<&str> = blobs
            .iter()
            .zip(&data)
            .filter(|(_, d)| util::tree::lfs_pointer(d).is_some())
            .map(|((_, p, _), _)| p.as_str())
            .collect();
        if let Some(first) = pointers.first() {
            r.fail(format!(
                "the push carries {} Git LFS pointer(s) ({first}{}): the repository holds no Git LFS file (every \
                 committed picture is ordinary git, the high-resolution sources are held outside it) — \
                 commit the file itself, or hold it outside and record it held",
                pointers.len(),
                if pointers.len() > 1 { ", …" } else { "" }
            ));
        }
    }
    let mut allowed = 0;
    for (((commit, path, _), bytes), verdict) in blobs.iter().zip(data).zip(&verdicts) {
        match verdict {
            Verdict::Refused(why) => {
                r.fail(format!("{} ({}): {why}", path, &commit[..commit.len().min(12)]));
                continue;
            }
            Verdict::Allowed(_) => {
                allowed += 1;
                continue;
            }
            Verdict::Unrecorded => {}
        }
        let findings = scan(path, &bytes);
        if findings.is_empty() {
            continue;
        }
        let sha = sha256_hex(&bytes).to_string();
        if pol.guard.allow.iter().any(|a| a.path == *path && a.sha256 == sha) {
            continue;
        }
        for x in findings {
            r.fail(format!("{} ({}): {x}", path, &commit[..commit.len().min(12)]));
        }
    }
    r.note(format!(
        "{} commits, {} blobs scanned, {allowed} allowed by their records ([derived])",
        commits.len(),
        blobs.len()
    ));
    Ok(r)
}

pub(crate) fn check(root: &Path, source: Source) -> Result<Report> {
    let name = if source == Source::Staged {
        "guard --staged"
    } else {
        "guard"
    };
    let mut r = Report::new(name);
    let pol = policy::load(root)?;
    for a in &pol.guard.allow {
        if a.reason.trim().is_empty() {
            r.fail(format!("[guard].allow `{}`: say why its findings may pass", a.path));
        }
    }
    let files = util::tree::files(root, source)?;
    let n = files.len();
    let view = if source == Source::Staged {
        View::Index(root)
    } else {
        View::Worktree(root)
    };
    let entries: Vec<(&str, &[u8])> = files.iter().map(|f| (f.path.as_str(), f.data.as_slice())).collect();
    let verdicts = derived_allow::judge(&view, &pol.derived, &entries)?;
    let mut allowed = 0;
    for (f, verdict) in files.iter().zip(verdicts) {
        match verdict {
            Verdict::Refused(why) => {
                r.fail(format!("{}: {why}", f.path));
                continue;
            }
            Verdict::Allowed(_) => {
                allowed += 1;
                continue;
            }
            Verdict::Unrecorded => {}
        }
        let findings = scan(&f.path, &f.data);
        if findings.is_empty() {
            continue;
        }
        let sha = sha256_hex(&f.data).to_string();
        if pol.guard.allow.iter().any(|a| a.path == f.path && a.sha256 == sha) {
            continue;
        }
        for x in findings {
            r.fail(format!("{}: {x}", f.path));
        }
    }
    r.note(format!(
        "{n} files scanned, {allowed} allowed by their records ([derived])"
    ));
    Ok(r)
}

/// Every rule fires on a synthetic positive and stays quiet on its near miss (the samples are built at run time so
/// that this source itself never trips the guard).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("guard --self-test");
    let mut expect = |label: &str, path: &str, data: Vec<u8>, want: &str| {
        let got = scan(path, &data);
        let hit = got.iter().any(|g| g.starts_with(want));
        if !hit {
            r.fail(format!("{label}: expected a {want} finding, got {got:?}"));
        }
    };
    // names
    expect("name .fls", "a/x.fls", b"x".to_vec(), "name-extension");
    expect("name .ppm_x", "a/x.ppm_e", b"x".to_vec(), "name-family");
    // `cabinet`
    let mut isc = b"ISc".to_vec();
    isc.push(b'(');
    isc.extend_from_slice(&[0; 60]);
    expect("InstallShield", "a/blob", isc, "cabinet");
    // `ppm-window`
    let mut ppm = vec![1u8; 100];
    ppm.extend_from_slice(b"PP");
    ppm.extend_from_slice(b"M\0");
    expect("PPM", "a/blob", ppm, "ppm-window");
    // `mcu-header`
    let mut mcu = vec![0u8; 0x40];
    mcu[0x28..0x2C].copy_from_slice(b"PeaK");
    expect("PeaK", "a/blob", mcu, "mcu-header");
    // `password`
    let pw = format!("[Information]\n{}=hunter2\n", ["Pass", "word"].concat());
    expect("password", "a/h.txt", pw.into_bytes(), "password");
    // `imei-number`: build a Luhn-valid 15-digit number at run time
    let mut digits: Vec<u8> = b"35000000000000".iter().map(|c| c - b'0').collect();
    digits.push(imei::luhn_digit(&digits));
    let number: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
    let imei_line = format!("id {number}\n");
    expect("imei", "a/n.txt", imei_line.into_bytes(), "imei-number");
    // `key-table`
    let table = format!("build\t{}\na\t1A2B\nb\t3C4D\nc\t5E6F\n", ["crypt", "key"].concat());
    expect("key table", "a/t.tsv", table.into_bytes(), "key-table");
    let token = format!("the key is {}1A2B\n", ["dct4", "crypt:"].concat());
    expect("key token", "a/n.md", token.into_bytes(), "key-table");
    // `pm-structure`
    let pm = "[1]\n1=0A0B\n2=0C\n[2]\n3=FF\n";
    expect("pm", "a/p.txt", pm.as_bytes().to_vec(), "pm-structure");
    // `pe-image`
    let mut pe = vec![0u8; 70 * 1024];
    pe[0] = b'M';
    pe[1] = b'Z';
    pe[0x3C] = 0x80;
    pe[0x80..0x84].copy_from_slice(&[b'P', b'E', 0, 0]);
    expect("pe", "a/blob", pe, "pe-image");
    // near misses: nothing
    let quiet: [(&str, Vec<u8>); 5] = [
        ("a/readme.md", b"Password=<your password>\nPassword=\n".to_vec()),
        (
            "a/n.txt",
            b"a 14-digit run 12345678901234 and a 16-digit run 1234567890123456\n".to_vec(),
        ),
        ("a/t.tsv", b"build\tversion\na\t1A2B\nb\t3C4D\nc\t5E6F\n".to_vec()),
        (
            "a/code.rs",
            b"let magic = 0x5050_4D00; // a PPM magic as a number\n".to_vec(),
        ),
        (
            "a/crate.md",
            format!("{}: dispatch, key ladders\n", ["DCT4", "Crypt"].concat()).into_bytes(),
        ),
    ];
    for (p, d) in quiet {
        let got = scan(p, &d);
        if !got.is_empty() {
            r.fail(format!("near miss {p} flagged: {got:?}"));
        }
    }
    // the allow rows derived from records: the accepts and the refusals (the photo rules)
    derived_allow::self_test(&mut r);
    r
}
