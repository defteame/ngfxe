// SPDX-License-Identifier: MPL-2.0

//! The records as JSON lines, and a record file checked against its schema.
//!
//! A census file is UTF-8 text, one record a line, each line one JSON object whose `schema` field names its kind
//! ([`IMAGE_SCHEMA`], [`PACKAGE_SCHEMA`]). Lines are appended as packages finish, so a file's order is the run's, and
//! a run that is stopped leaves at worst one broken last line, which [`complete_lines`] drops.
//!
//! The check ([`check`]) is what `ngfxe-fw census --check` runs over a file: every line parses as its kind with no
//! unknown field and with each word the kb owns (a DSP slot, a decryption outcome) one of its words; the schema is the
//! kind's; keys and digests are 64 lower-case hexadecimal digits; no key occurs twice; a 16-bit id is four upper-case
//! hexadecimal digits; lists the schema says are sorted are sorted; a DSP program's span is not empty; a package's
//! images each name a key. It reads records only, nothing of a library.
//!
//! A census directory holds the two files ([`FileKind::file_name`]); a library's own directory under
//! `<NGFXE_CORPUS>/derived` is [`directory`]'s, one table for the command that writes the records (`ngfxe-fw census
//! --library`) and the generator that reads them (`cargo xtask gen census`).

use std::collections::BTreeSet;

use ngfxe_fw_core::Generation;
use ngfxe_fw_kb::census::Plain;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::record::{Depth, IMAGE_SCHEMA, ImageRecord, PACKAGE_SCHEMA, PackageOutcome, PackageRecord};

/// A record as its line (no line end).
///
/// # Errors
/// A text when the record does not serialise (it always does: the types hold nothing a JSON value cannot).
pub fn to_line<T: Serialize>(record: &T) -> Result<String, String> {
    serde_json::to_string(record).map_err(|e| e.to_string())
}

/// A line as its record.
///
/// # Errors
/// What is wrong with the line.
pub fn from_line<T: DeserializeOwned>(line: &str) -> Result<T, String> {
    serde_json::from_str(line).map_err(|e| e.to_string())
}

/// The whole lines of `text`: every line that ends in a line end, and a last one without it only when it parses as
/// JSON (a run stopped mid-write leaves a fragment, which is dropped). Empty lines are skipped.
#[must_use]
pub fn complete_lines(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(nl) = rest.find('\n') {
        let (line, tail) = rest.split_at(nl);
        let line = line.trim_end_matches('\r');
        if !line.is_empty() {
            out.push(line);
        }
        rest = tail.get(1..).unwrap_or_default();
    }
    let last = rest.trim();
    if !last.is_empty() && serde_json::from_str::<serde_json::Value>(last).is_ok() {
        out.push(last);
    }
    out
}

/// Every record of `text` (its [`complete_lines`]).
///
/// # Errors
/// The first line that is not a record of `T`, with its number.
pub fn read_all<T: DeserializeOwned>(text: &str) -> Result<Vec<T>, String> {
    complete_lines(text)
        .iter()
        .enumerate()
        .map(|(i, l)| from_line(l).map_err(|e| format!("line {}: {e}", i.saturating_add(1))))
        .collect()
}

/// Which kind of record a file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// [`ImageRecord`]s.
    Images,
    /// [`PackageRecord`]s.
    Packages,
}

impl FileKind {
    /// The file's name in a census directory: `images.jsonl`, `packages.jsonl`.
    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            FileKind::Images => "images.jsonl",
            FileKind::Packages => "packages.jsonl",
        }
    }
}

/// The census directory of a library, by name, under `<NGFXE_CORPUS>/derived`. A library is named for the generation it
/// is kept for (the DCT-4 library, the BB5 library, the DCT-3 collection), though it holds a few images of its
/// neighbours (a record says its own platform); the DCT-4 library's directory is the plain `census`.
#[must_use]
pub const fn directory(library: Generation) -> &'static str {
    match library {
        Generation::Dct4 => "census",
        Generation::Bb5 => "census-bb5",
        Generation::Dct3 => "census-dct3",
    }
}

/// What a check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Records read.
    pub records: usize,
    /// What is wrong: `line N: …`, in file order (at most [`MAX_FINDINGS`]).
    pub findings: Vec<String>,
}

impl Report {
    /// Whether the file is as its schema says.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.findings.is_empty()
    }
}

/// The most findings a report lists.
pub const MAX_FINDINGS: usize = 100;

fn is_digest(s: &str) -> bool {
    ngfxe_digest::is_lower_hex(s, 64)
}

fn is_id4(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|c| c.is_ascii_digit() || (b'A'..=b'F').contains(&c))
}

fn check_image(r: &ImageRecord, bad: &mut dyn FnMut(String)) {
    if r.schema != IMAGE_SCHEMA {
        bad(format!("schema `{}`, not `{IMAGE_SCHEMA}`", r.schema));
    }
    if !is_digest(&r.key) {
        bad("key is not 64 lower-case hexadecimal digits".to_owned());
    }
    if r.name.is_empty() {
        bad("no name".to_owned());
    }
    if let Some(c) = &r.container {
        if c.asic_ids.iter().any(|a| !is_id4(a)) {
            bad("an ASIC id that is not four upper-case hexadecimal digits".to_owned());
        }
        if c.erase.iter().any(|[a, z]| a > z) {
            bad("an erase area that ends before it starts".to_owned());
        }
    }
    if let Some(p) = &r.plain
        && !is_digest(&p.sha256)
    {
        bad("the plaintext's digest is not a SHA-256".to_owned());
    }
    if r.plain.is_some() && r.decrypt.as_ref().is_some_and(|d| d.outcome == Plain::Failed) {
        bad("a plaintext beside a failed decryption".to_owned());
    }
    if let Some(d) = &r.dsp {
        for p in &d.programs {
            if !is_digest(&p.code_id) || p.id().is_none() {
                bad(format!("the `{}` program's CodeId is not a SHA-256", p.slot.name()));
            }
            if p.len == 0 {
                bad(format!("the `{}` program is empty", p.slot.name()));
            }
        }
        if !d.programs.iter().map(|p| p.at).is_sorted() {
            bad("DSP programs out of address order".to_owned());
        }
    }
    if let Some(n) = &r.names {
        for (what, list) in [
            ("drivers", &n.hw),
            ("tasks", &n.tasks),
            ("self-tests", &n.selftests),
            ("ROM drivers", &n.rom_drivers),
            ("makers", &n.makers),
        ] {
            if !list.is_sorted() {
                bad(format!("{what} not sorted"));
            }
        }
    }
    if let Some(s) = &r.silicon {
        if !s.mmio.iter().map(|m| m.base).is_sorted() {
            bad("device-address buckets not sorted".to_owned());
        }
        if let Some(f) = &s.flash
            && !f.ids.is_sorted()
        {
            bad("flash parts not sorted".to_owned());
        }
        if let Some(c) = &s.cp15
            && c.ops.iter().map(|o| u64::from(o.n)).sum::<u64>() != u64::from(c.sites)
        {
            bad("the coprocessor-15 operations do not sum to the sites".to_owned());
        }
    }
    if let Some(i) = &r.identity
        && (i.version.is_empty() || i.source.is_empty())
    {
        bad("an identity without a version or a source".to_owned());
    }
    if let Some(b) = &r.bb5 {
        // a security partition is named, and nothing else of it is recorded
        if b.partitions.iter().any(|p| {
            crate::record::bb5_security_partition(&p.name)
                && (!p.security || p.at.is_some() || p.size.is_some() || p.written.is_some() || !p.holds.is_empty())
        }) {
            bad("a security partition recorded with more than its name".to_owned());
        }
        if b.code
            .iter()
            .any(|c| crate::record::bb5_security_partition(&c.name) || !is_digest(&c.sha256))
        {
            bad("a code partition that is a security partition, or whose digest is not a SHA-256".to_owned());
        }
        if b.code
            .iter()
            .flat_map(|c| c.load_map.iter())
            .any(|row| crate::record::bb5_security_partition(&row.name) && (row.at.is_some() || row.word.is_some()))
        {
            bad("a security partition's row of a layout table recorded with more than its name".to_owned());
        }
        if b.asic_ids.iter().any(|a| a.len() != 16) {
            bad("a BB5 ASIC id that is not sixteen hexadecimal digits".to_owned());
        }
    }
    if let Some(d) = &r.dct3 {
        if d.runs.iter().any(|[a, z]| a >= z) || !d.runs.is_sorted() {
            bad("DCT-3 address runs that are empty or out of order".to_owned());
        }
        if d.c54x.iter().any(|x| !is_digest(&x.code_id) || x.len == 0) {
            bad("a C54x region without bytes or whose identity is not a SHA-256".to_owned());
        }
    }
}

fn check_package(r: &PackageRecord, bad: &mut dyn FnMut(String)) {
    if r.schema != PACKAGE_SCHEMA {
        bad(format!("schema `{}`, not `{PACKAGE_SCHEMA}`", r.schema));
    }
    // a listed package was not read: it has no digest, and says so by its depth and its outcome
    let listed = r.depth == Depth::Listed;
    if listed != (r.outcome == PackageOutcome::Listed) {
        bad("a listed package whose outcome is not `listed`, or the reverse".to_owned());
    }
    if listed && (!r.key.is_empty() || !r.images.is_empty()) {
        bad("a listed package with a digest or images: nothing of it was read".to_owned());
    }
    if !listed && !is_digest(&r.key) {
        bad("key is not 64 lower-case hexadecimal digits".to_owned());
    }
    if r.locator.archive.is_empty() {
        bad("no archive in the locator".to_owned());
    }
    if r.crc32
        .as_ref()
        .is_some_and(|c| c.len() != 8 || !c.bytes().all(|x| x.is_ascii_digit() || (b'A'..=b'F').contains(&x)))
    {
        bad("a CRC-32 that is not eight upper-case hexadecimal digits".to_owned());
    }
    if (r.outcome == PackageOutcome::Failed) != r.error.is_some() {
        bad("a failure without its reason, or a reason without a failure".to_owned());
    }
    if r.images.iter().any(|i| !is_digest(&i.key)) {
        bad("an image reference whose key is not a SHA-256".to_owned());
    }
}

/// Checks the record file `text` of `kind`.
#[must_use]
pub fn check(text: &str, kind: FileKind) -> Report {
    let mut report = Report::default();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for (i, line) in complete_lines(text).iter().enumerate() {
        let n = i.saturating_add(1);
        let mut found: Vec<String> = Vec::new();
        let key = match kind {
            FileKind::Images => match from_line::<ImageRecord>(line) {
                Ok(r) => {
                    check_image(&r, &mut |s| found.push(s));
                    Some(r.key)
                }
                Err(e) => {
                    found.push(e);
                    None
                }
            },
            FileKind::Packages => match from_line::<PackageRecord>(line) {
                Ok(r) => {
                    check_package(&r, &mut |s| found.push(s));
                    // a package is one place of the library: its locator is its identity in the file (two places may
                    // hold one file, and so one key)
                    Some(format!(
                        "{}\u{1f}{}\u{1f}{}",
                        r.locator.root, r.locator.archive, r.locator.member
                    ))
                }
                Err(e) => {
                    found.push(e);
                    None
                }
            },
        };
        if let Some(k) = key
            && !keys.insert(k)
        {
            found.push("a record of this key is already in the file".to_owned());
        }
        report.records = report.records.saturating_add(1);
        for f in found {
            if report.findings.len() < MAX_FINDINGS {
                report.findings.push(format!("line {n}: {f}"));
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_kb::census::{Plain, Slot};

    use super::{FileKind, check, complete_lines, from_line, read_all, to_line};
    use crate::record::{
        DecryptFacts, Depth, Dsp, DspProgram, IMAGE_SCHEMA, ImageKind, ImageRecord, Locator, PackageOutcome,
        PackageRecord, Platform,
    };

    /// A library's records are a directory of its own, and the two files are named by their kind.
    #[test]
    fn a_library_s_records_have_a_directory_of_their_own() {
        use ngfxe_fw_core::Generation;
        let dirs: Vec<&str> = Generation::ALL.iter().map(|g| super::directory(*g)).collect();
        let unique: std::collections::BTreeSet<&str> = dirs.iter().copied().collect();
        assert_eq!(unique.len(), Generation::ALL.len(), "{dirs:?}");
        assert_eq!(
            super::directory(Generation::Dct4),
            "census",
            "the first library censused"
        );
        for g in [Generation::Bb5, Generation::Dct3] {
            assert_eq!(super::directory(g), format!("census-{g}"));
        }
        assert_eq!(
            (FileKind::Images.file_name(), FileKind::Packages.file_name()),
            ("images.jsonl", "packages.jsonl")
        );
    }

    fn image(key_byte: char) -> ImageRecord {
        let mut r = ImageRecord::new(
            std::iter::repeat_n(key_byte, 64).collect(),
            1234,
            "rh900_28_11005.500".to_owned(),
            ImageKind::Mcu,
            Platform::Tiku,
        );
        r.dsp = Some(Dsp {
            interfaces: vec!["MDI".to_owned(), "MADI".to_owned()],
            programs: vec![DspProgram {
                slot: Slot::Adsp,
                at: 0x80_0000,
                len: 0xA_0000,
                code_id: std::iter::repeat_n('1', 64).collect(),
                rule: "tiku-heads".to_owned(),
                vec: None,
                walk: None,
            }],
        });
        r
    }

    fn package(member: &str) -> PackageRecord {
        let locator = Locator {
            archive: "9990 RH-900.zip".to_owned(),
            member: member.to_owned(),
            size: 99,
            root: String::new(),
        };
        let mut p = PackageRecord::new(std::iter::repeat_n('c', 64).collect(), locator, PackageOutcome::Ok);
        p.format = Some("installer.pe".to_owned());
        p.files = 3;
        p
    }

    #[test]
    fn a_record_round_trips_through_its_line_and_absent_parts_are_left_out() {
        let r = image('a');
        let line = to_line(&r).unwrap();
        assert!(!line.contains('\n') && line.contains(IMAGE_SCHEMA));
        assert!(!line.contains("silicon") && !line.contains("identity"), "{line}");
        assert_eq!(from_line::<ImageRecord>(&line).unwrap(), r);
        // an unknown field is refused: the schema is closed
        let extra = line.replacen('{', "{\"extra\":1,", 1);
        assert!(from_line::<ImageRecord>(&extra).is_err());
    }

    #[test]
    fn a_broken_last_line_is_dropped_and_whole_lines_are_kept() {
        let a = to_line(&image('a')).unwrap();
        let b = to_line(&image('b')).unwrap();
        let text = format!("{a}\r\n\n{b}\n{}", &a[..a.len() / 2]);
        assert_eq!(complete_lines(&text), vec![a.as_str(), b.as_str()]);
        assert_eq!(read_all::<ImageRecord>(&text).unwrap().len(), 2);
        // a whole last line without its line end still counts
        assert_eq!(complete_lines(&format!("{a}\n{b}")).len(), 2);
        assert!(read_all::<ImageRecord>("{}\n").is_err());
    }

    #[test]
    fn the_check_passes_good_files_and_names_each_fault_by_line() {
        let good = format!("{}\n{}\n", to_line(&image('a')).unwrap(), to_line(&image('b')).unwrap());
        let r = check(&good, FileKind::Images);
        assert!(r.ok() && r.records == 2, "{:?}", r.findings);

        let mut twice = image('a');
        twice.schema = "ngfxe.fw.census.image/0".to_owned();
        let mut bad_dsp = image('d');
        if let Some(d) = &mut bad_dsp.dsp {
            d.programs[0].code_id = "12".to_owned();
            d.programs[0].len = 0;
        }
        let text = format!(
            "{}\n{}\n{}\nnot json at all\n",
            to_line(&image('a')).unwrap(),
            to_line(&twice).unwrap(),
            to_line(&bad_dsp).unwrap()
        );
        let r = check(&text, FileKind::Images);
        assert_eq!(r.records, 4);
        let all = r.findings.join("\n");
        assert!(all.contains("line 2: schema"), "{all}");
        assert!(
            all.contains("line 2: a record of this key is already in the file"),
            "{all}"
        );
        assert!(all.contains("line 3: the `adsp` program's CodeId"), "{all}");
        assert!(all.contains("line 3: the `adsp` program is empty"), "{all}");
        assert!(all.contains("line 4: "), "{all}");

        let packages = format!(
            "{}\n{}\n",
            to_line(&package("a.exe")).unwrap(),
            to_line(&package("b.exe")).unwrap()
        );
        assert!(
            check(&packages, FileKind::Packages).ok(),
            "two places may hold one file"
        );
        let mut failed = package("c.exe");
        failed.outcome = PackageOutcome::Failed;
        let dup = format!(
            "{packages}{}\n{}\n",
            to_line(&package("a.exe")).unwrap(),
            to_line(&failed).unwrap()
        );
        let r = check(&dup, FileKind::Packages);
        assert_eq!(r.findings.len(), 2, "{:?}", r.findings);
        // an image file read as packages fails on every line
        assert!(!check(&good, FileKind::Packages).ok());
    }

    /// A package's outcome is one of its words, written as it spells it; another fails the line.
    #[test]
    fn a_package_outcome_is_one_of_its_words() {
        let line = to_line(&package("a.exe")).unwrap();
        assert!(line.contains(r#""outcome":"ok""#), "{line}");
        for o in PackageOutcome::ALL {
            let text = line.replace(r#""outcome":"ok""#, &format!(r#""outcome":"{}""#, o.name()));
            assert_eq!(from_line::<PackageRecord>(&text).unwrap().outcome, *o);
        }
        let text = line.replace(r#""outcome":"ok""#, r#""outcome":"opened""#);
        let report = check(&format!("{text}\n"), FileKind::Packages);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.starts_with("line 1: outcome `opened`")),
            "{:?}",
            report.findings
        );
    }

    /// A package walked whole says no depth; a sample and a listed one say theirs; `full` spelled, or another word,
    /// fails the line.
    #[test]
    fn a_depth_is_said_only_when_it_is_not_full() {
        let full = to_line(&package("a.exe")).unwrap();
        assert!(!full.contains("depth"), "{full}");
        assert_eq!(from_line::<PackageRecord>(&full).unwrap().depth, Depth::Full);
        let mut sample = package("a.exe");
        sample.depth = Depth::Sampled;
        let line = to_line(&sample).unwrap();
        assert!(line.contains(r#""depth":"sampled""#), "{line}");
        assert_eq!(from_line::<PackageRecord>(&line).unwrap(), sample);
        assert_eq!(
            from_line::<PackageRecord>(&line.replace("sampled", "listed"))
                .unwrap()
                .depth,
            Depth::Listed
        );
        for word in ["full", "deep"] {
            let text = line.replace("sampled", word);
            let report = check(&format!("{text}\n"), FileKind::Packages);
            let want = format!("line 1: depth `{word}`");
            assert!(
                report.findings.iter().any(|f| f.starts_with(&want)),
                "{:?}",
                report.findings
            );
        }
        assert!(
            Depth::Listed < Depth::Sampled && Depth::Sampled < Depth::Full,
            "deeper is greater"
        );
    }

    /// A slot is an agent id (`dsp`, `adsp`, `cdsp`, the kb's words) whichever library the image is of; a partition's
    /// name or an ISA's fails the line.
    #[test]
    fn a_dsp_slot_is_an_agent_id() {
        let line = to_line(&image('a')).unwrap();
        assert!(
            line.contains(r#""slot":"adsp""#),
            "the slot is written as its word: {line}"
        );
        for (slot, ok) in [
            ("dsp", true),
            ("adsp", true),
            ("cdsp", true),
            ("dsp0", false),
            ("c54x", false),
            ("DSP", false),
        ] {
            let text = line.replace(r#""slot":"adsp""#, &format!(r#""slot":"{slot}""#));
            let report = check(&format!("{text}\n"), FileKind::Images);
            assert_eq!(report.ok(), ok, "{slot}: {:?}", report.findings);
            if ok {
                let r = from_line::<ImageRecord>(&text).unwrap();
                assert_eq!(r.dsp.unwrap().programs[0].slot.name(), slot);
            } else {
                let want = format!("line 1: a DSP slot `{slot}`");
                assert!(
                    report.findings.iter().any(|f| f.starts_with(&want)),
                    "{:?}",
                    report.findings
                );
            }
        }
    }

    /// A decryption outcome is one of the kb's words, written as it spells it; another fails the line.
    #[test]
    fn a_decrypt_outcome_is_the_kb_s_word() {
        let mut r = image('a');
        r.decrypt = Some(DecryptFacts {
            profile: "tiku.mcu".to_owned(),
            outcome: Plain::Plaintext,
            ladder: Vec::new(),
            error: None,
        });
        let line = to_line(&r).unwrap();
        assert!(line.contains(r#""outcome":"plaintext""#), "{line}");
        assert_eq!(from_line::<ImageRecord>(&line).unwrap(), r);
        for p in Plain::ALL {
            let text = line.replace(r#""outcome":"plaintext""#, &format!(r#""outcome":"{}""#, p.name()));
            assert_eq!(from_line::<ImageRecord>(&text).unwrap().decrypt.unwrap().outcome, *p);
        }
        let text = line.replace(r#""outcome":"plaintext""#, r#""outcome":"half""#);
        let report = check(&format!("{text}\n"), FileKind::Images);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.starts_with("line 1: decrypt outcome `half`")),
            "{:?}",
            report.findings
        );
    }
}
