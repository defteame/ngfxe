// SPDX-License-Identifier: MPL-2.0

//! `code-diff`: two builds of one binary compared by what they are. A bench moves about 3% with layout alone, so a
//! change meant to leave a hot path alone is better proved than timed: the same offsets and bytes leave nothing to time.
//!
//! **The code.** Two x86-64 PE images, each section's bytes, and, where the two exception tables list the same functions
//! at the same addresses, each function's. A function is named by its address: the image holds no names, and a PDB is
//! not read here. A difference is counted in runs, and a run that fits a 32-bit word is what a rip-relative displacement
//! or an immediate would be. That is by size alone, because the bytes are not decoded: identical bytes are a proof, a
//! run within a word is a lead. Tables that differ mean the functions moved, and then only the sections are compared.
//!
//! **The types** (`--types`). Two `-Zprint-type-sizes` dumps, every type's size and each field's offset:
//!
//! ```text
//! RUSTC_BOOTSTRAP=1 CARGO_INCREMENTAL=0 cargo rustc -p CRATE --lib --profile measure -- -Zprint-type-sizes > dump.txt
//! ```
//!
//! Make both dumps with the same features, and from a build that compiles the crate: rustc prints only the layouts it
//! computes, so an incremental or a reused build leaves types out. They show as one side's only, and they fail.
//!
//! A difference in the code or the types is exit 1. Other sections are reported and do not fail: `.rdata` holds the
//! build's own directory, the link's timestamp and the PDB's id, so two builds in two worktrees always differ there.
//! Differing bytes in `.rdata` can still be a constant the code reads, so read them with `--report`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use ngfxe_bytes::endian::{le_u16, le_u32};

/// The widest run that a displacement or an immediate would be.
const WORD: usize = 4;
/// `IMAGE_FILE_MACHINE_AMD64`.
const MACHINE_AMD64: u16 = 0x8664;
/// `IMAGE_SCN_MEM_EXECUTE`.
const SCN_EXECUTE: u32 = 0x2000_0000;
/// A row of the exception table: the function's start, its end, its unwind data.
const PDATA_ROW: usize = 12;
/// A section's runs a report lists: a moved constant shifts everything after it.
const REPORT_RUNS: usize = 200;

fn u16_at(b: &[u8], at: usize) -> Result<u16> {
    le_u16(b, at).context("the image ends early")
}

fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    le_u32(b, at).context("the image ends early")
}

/// One section: where it loads and where its bytes lie in the file.
#[derive(Debug, Clone)]
struct Section {
    name: String,
    rva: u32,
    raw: Range<usize>,
    execute: bool,
}

/// A PE image, its sections read.
struct Image {
    bytes: Vec<u8>,
    sections: Vec<Section>,
}

impl Image {
    fn parse(bytes: Vec<u8>) -> Result<Image> {
        let pe = u32_at(&bytes, 0x3C).context("not a PE image")? as usize;
        ensure!(bytes.get(pe..pe + 4) == Some(b"PE\0\0"), "not a PE image");
        let machine = u16_at(&bytes, pe + 4)?;
        ensure!(
            machine == MACHINE_AMD64,
            "machine {machine:#06x}: only x86-64 images are read"
        );
        let count = usize::from(u16_at(&bytes, pe + 6)?);
        let optional = usize::from(u16_at(&bytes, pe + 20)?);
        let first = pe + 24 + optional;
        let mut sections = Vec::with_capacity(count);
        for i in 0..count {
            let at = first + 40 * i;
            let name = bytes.get(at..at + 8).context("the image ends early")?;
            let name = String::from_utf8_lossy(name).trim_end_matches('\0').to_string();
            let (virtual_size, rva) = (u32_at(&bytes, at + 8)?, u32_at(&bytes, at + 12)?);
            let (raw_size, raw_at) = (u32_at(&bytes, at + 16)?, u32_at(&bytes, at + 20)?);
            let raw_at = raw_at as usize;
            let raw = raw_at..raw_at + virtual_size.min(raw_size) as usize;
            ensure!(raw.end <= bytes.len(), "section {name} ends past the image");
            let execute = u32_at(&bytes, at + 36)? & SCN_EXECUTE != 0;
            sections.push(Section {
                name,
                rva,
                raw,
                execute,
            });
        }
        Ok(Image { bytes, sections })
    }

    fn data(&self, s: &Section) -> &[u8] {
        &self.bytes[s.raw.clone()]
    }

    fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }

    /// The bytes loaded at `range`, when one section holds them.
    fn at(&self, range: &Range<u32>) -> Option<&[u8]> {
        self.sections.iter().find_map(|s| {
            let start = range.start.checked_sub(s.rva)? as usize;
            let end = range.end.checked_sub(s.rva)? as usize;
            self.data(s).get(start..end)
        })
    }

    /// The exception table's functions, by address; a chained row repeats none of them.
    fn functions(&self) -> Option<Vec<Range<u32>>> {
        let table = self.data(self.section(".pdata")?);
        let mut rows = BTreeSet::new();
        for row in table.chunks_exact(PDATA_ROW) {
            let (start, end) = (u32_at(row, 0).ok()?, u32_at(row, 4).ok()?);
            if start != 0 && start < end {
                rows.insert((start, end));
            }
        }
        Some(rows.into_iter().map(|(start, end)| start..end).collect())
    }
}

/// The differing runs of two slices of one length. A run starts at a differing byte and takes in every differing byte
/// of its word, and any that adjoin the run past it, so that a run wider than [`WORD`] is more than one operand.
fn runs(a: &[u8], b: &[u8]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < a.len() {
        if a[i] == b[i] {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        let mut k = end;
        while k < a.len() && (k < i + WORD || k == end) {
            if a[k] != b[k] {
                end = k + 1;
            }
            k += 1;
        }
        out.push(i..end);
        i = end;
    }
    out
}

/// One section of the comparison.
#[derive(Debug)]
struct SectionRow {
    name: String,
    /// Its size on each side; `None` on the side that lacks it.
    sizes: (Option<usize>, Option<usize>),
    /// The differing bytes, when both sides hold it at one size.
    differ: Option<usize>,
    /// Where the bytes first differ.
    first: Option<usize>,
    execute: bool,
    runs: Vec<Range<usize>>,
}

impl SectionRow {
    /// The two sides' bytes are one.
    fn same(&self) -> bool {
        self.differ == Some(0)
    }
}

/// One function that differs.
#[derive(Debug)]
struct FunctionRow {
    range: Range<u32>,
    runs: Vec<Range<usize>>,
}

/// Function by function, the two exception tables being the same.
#[derive(Debug, Default)]
struct Functions {
    total: usize,
    differing: Vec<FunctionRow>,
}

impl Functions {
    fn run_count(&self) -> usize {
        self.differing.iter().map(|f| f.runs.len()).sum()
    }

    fn wide_count(&self) -> usize {
        self.differing
            .iter()
            .flat_map(|f| &f.runs)
            .filter(|r| r.len() > WORD)
            .count()
    }
}

/// What the two images are to each other.
#[derive(Debug)]
struct Comparison {
    sections: Vec<SectionRow>,
    /// `None`: the functions moved, or an image has no table.
    functions: Option<Functions>,
}

impl Comparison {
    /// Every executable section of either side is byte for byte the other's.
    fn code_same(&self) -> bool {
        self.sections.iter().filter(|s| s.execute).all(SectionRow::same)
    }
}

fn compare(a: &Image, b: &Image) -> Comparison {
    let mut names: Vec<&str> = a.sections.iter().map(|s| s.name.as_str()).collect();
    for s in &b.sections {
        if !names.contains(&s.name.as_str()) {
            names.push(&s.name);
        }
    }
    let sections = names
        .into_iter()
        .map(|name| {
            let (x, y) = (a.section(name), b.section(name));
            let execute = x.or(y).is_some_and(|s| s.execute);
            let sizes = (x.map(|s| s.raw.len()), y.map(|s| s.raw.len()));
            let found = match (x, y) {
                (Some(x), Some(y)) if x.raw.len() == y.raw.len() => Some(runs(a.data(x), b.data(y))),
                _ => None,
            };
            let differ = found.as_ref().map(|r| r.iter().map(ExactSizeIterator::len).sum());
            let first = found.as_ref().and_then(|r| r.first()).map(|run| run.start);
            SectionRow {
                name: name.to_string(),
                sizes,
                differ,
                first,
                execute,
                runs: found.unwrap_or_default(),
            }
        })
        .collect();
    let functions = match (a.functions(), b.functions()) {
        (Some(x), Some(y)) if x == y => {
            let mut rows = Functions {
                total: x.len(),
                differing: Vec::new(),
            };
            for range in x {
                if let (Some(p), Some(q)) = (a.at(&range), b.at(&range))
                    && p != q
                {
                    rows.differing.push(FunctionRow {
                        runs: runs(p, q),
                        range,
                    });
                }
            }
            Some(rows)
        }
        _ => None,
    };
    Comparison { sections, functions }
}

/// `1 byte`, `2 bytes`.
fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn summary(c: &Comparison) -> String {
    let mut out = String::new();
    for s in &c.sections {
        let state = match (s.sizes, s.differ) {
            (_, Some(0)) => "the same".to_string(),
            (_, Some(n)) => format!("{} differ, the first at +{:#x}", count(n, "byte"), s.first.unwrap_or(0)),
            ((Some(x), Some(y)), None) => format!("sizes differ, {x} against {y} bytes"),
            ((Some(_), None), None) => "only in A".to_string(),
            _ => "only in B".to_string(),
        };
        let _ = writeln!(out, "  {:<8} {state}", s.name);
    }
    match &c.functions {
        Some(f) => {
            let same = f.total - f.differing.len();
            let _ = writeln!(
                out,
                "  functions: {}, {same} byte-identical, {} differ",
                f.total,
                f.differing.len()
            );
            if !f.differing.is_empty() {
                let _ = writeln!(
                    out,
                    "  {}, {} wider than a word (by size alone: the bytes are not decoded)",
                    count(f.run_count(), "differing run"),
                    f.wide_count()
                );
            }
        }
        None => out.push_str("  functions: not compared, the two exception tables differ: the functions moved\n"),
    }
    out
}

fn report(c: &Comparison) -> String {
    let mut out = String::new();
    if let Some(f) = &c.functions {
        for row in &f.differing {
            let _ = writeln!(
                out,
                "{:#x}..{:#x}: {}",
                row.range.start,
                row.range.end,
                count(row.runs.len(), "run")
            );
            for run in &row.runs {
                let _ = writeln!(out, "  +{:#x}, {}", run.start, count(run.len(), "byte"));
            }
        }
    }
    for s in c.sections.iter().filter(|s| !s.execute && !s.runs.is_empty()) {
        let _ = writeln!(out, "{}: {}", s.name, count(s.runs.len(), "run"));
        for run in s.runs.iter().take(REPORT_RUNS) {
            let _ = writeln!(out, "  +{:#x}, {}", run.start, count(run.len(), "byte"));
        }
        if s.runs.len() > REPORT_RUNS {
            let _ = writeln!(out, "  and {} more", s.runs.len() - REPORT_RUNS);
        }
    }
    out
}

/// A field's offset and size.
type Place = (u64, u64);

/// A type of a `-Zprint-type-sizes` dump: its size and alignment, and each field's place.
#[derive(Debug, Default, PartialEq, Eq)]
struct Layout {
    size: u64,
    align: u64,
    /// By variant and name, in the dump's order.
    fields: BTreeMap<String, Place>,
}

/// The number of a dump's `8 bytes`.
fn bytes_of(text: &str) -> Option<u64> {
    text.trim().strip_suffix("bytes")?.trim().parse().ok()
}

/// A dump's types, by name. A type a crate prints twice is the first's: the rest are the same layout.
fn parse_types(text: &str) -> BTreeMap<String, Layout> {
    const LINE: &str = "print-type-size";
    let mut types: BTreeMap<String, Layout> = BTreeMap::new();
    let mut current: Option<String> = None;
    let (mut offset, mut base, mut variant) = (0, 0, String::new());
    for line in text.lines() {
        let Some(row) = line.strip_prefix(LINE) else { continue };
        if let Some(rest) = row.strip_prefix(" type: `") {
            let Some((name, tail)) = rest.rsplit_once("`: ") else {
                continue;
            };
            let Some((size, align)) = tail.split_once(", alignment: ") else {
                continue;
            };
            let (Some(size), Some(align)) = (bytes_of(size), bytes_of(align)) else {
                continue;
            };
            (offset, base, variant) = (0, 0, String::new());
            current = (!types.contains_key(name)).then(|| name.to_string());
            if let Some(name) = &current {
                types.insert(
                    name.clone(),
                    Layout {
                        size,
                        align,
                        fields: BTreeMap::new(),
                    },
                );
            }
            continue;
        }
        let Some(layout) = current.as_ref().and_then(|name| types.get_mut(name)) else {
            continue;
        };
        let row = row.trim_start();
        if let Some(rest) = row.strip_prefix("discriminant: ") {
            base = bytes_of(rest).unwrap_or(0);
            offset = base;
        } else if let Some(rest) = row.strip_prefix("variant `") {
            let Some((name, _)) = rest.split_once('`') else {
                continue;
            };
            variant = format!("{name}::");
            offset = base;
        } else if let Some(rest) = row.strip_prefix("padding: ") {
            offset += bytes_of(rest).unwrap_or(0);
        } else if let Some(rest) = row.strip_prefix("field `.") {
            let Some((name, tail)) = rest.split_once("`: ") else {
                continue;
            };
            let mut parts = tail.split(", ");
            let Some(size) = parts.next().and_then(bytes_of) else {
                continue;
            };
            if let Some(at) = parts.find_map(|p| p.strip_prefix("offset: ")).and_then(bytes_of) {
                offset = at;
            }
            layout.fields.insert(format!("{variant}{name}"), (offset, size));
            offset += size;
        }
    }
    types
}

/// A type both dumps hold, its layouts not the same.
#[derive(Debug)]
struct Changed {
    name: String,
    /// Its size on each side.
    sizes: (u64, u64),
    /// A's fields.
    fields: usize,
    /// The fields both sides hold at another place: the name, then each side's.
    moved: Vec<(String, Place, Place)>,
    /// A's fields that B does not hold, and B's that A does not: a field gone inside another moves nothing, and the type
    /// can still have grown.
    gone: usize,
    new: usize,
}

/// What two dumps' types are to each other.
#[derive(Debug, Default)]
struct TypeDiff {
    total: (usize, usize),
    identical: usize,
    only_a: Vec<String>,
    only_b: Vec<String>,
    changed: Vec<Changed>,
}

impl TypeDiff {
    fn same(&self) -> bool {
        self.only_a.is_empty() && self.only_b.is_empty() && self.changed.is_empty()
    }
}

fn compare_types(a: &BTreeMap<String, Layout>, b: &BTreeMap<String, Layout>) -> TypeDiff {
    let mut diff = TypeDiff {
        total: (a.len(), b.len()),
        only_b: b.keys().filter(|k| !a.contains_key(*k)).cloned().collect(),
        ..TypeDiff::default()
    };
    for (name, x) in a {
        let Some(y) = b.get(name) else {
            diff.only_a.push(name.clone());
            continue;
        };
        if x == y {
            diff.identical += 1;
            continue;
        }
        let moved = x
            .fields
            .iter()
            .filter_map(|(f, p)| y.fields.get(f).filter(|q| *q != p).map(|q| (f.clone(), *p, *q)))
            .collect();
        diff.changed.push(Changed {
            name: name.clone(),
            sizes: (x.size, y.size),
            fields: x.fields.len(),
            moved,
            gone: x.fields.keys().filter(|f| !y.fields.contains_key(*f)).count(),
            new: y.fields.keys().filter(|f| !x.fields.contains_key(*f)).count(),
        });
    }
    diff
}

fn type_summary(d: &TypeDiff) -> String {
    let mut out = format!(
        "  types: {} against {}, {} identical, {} differ, {} only in A, {} only in B\n",
        d.total.0,
        d.total.1,
        d.identical,
        d.changed.len(),
        d.only_a.len(),
        d.only_b.len()
    );
    for c in &d.changed {
        let _ = writeln!(
            out,
            "    {}: {} -> {} bytes, {} of {} fields moved, {} gone, {} new",
            c.name,
            c.sizes.0,
            c.sizes.1,
            c.moved.len(),
            c.fields,
            c.gone,
            c.new
        );
    }
    out
}

fn type_report(d: &TypeDiff) -> String {
    let mut out = String::new();
    for c in &d.changed {
        let _ = writeln!(out, "{}", c.name);
        for (field, p, q) in &c.moved {
            let _ = writeln!(out, "  {field}: {}+{} -> {}+{}", p.0, p.1, q.0, q.1);
        }
    }
    for name in &d.only_a {
        let _ = writeln!(out, "only in A: {name}");
    }
    for name in &d.only_b {
        let _ = writeln!(out, "only in B: {name}");
    }
    out
}

fn read_image(path: &Path) -> Result<Image> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Image::parse(bytes).with_context(|| format!("reading {}", path.display()))
}

fn read_types(path: &Path) -> Result<BTreeMap<String, Layout>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(parse_types(&text))
}

pub(crate) fn command(rest: &[String]) -> Result<bool> {
    let (mut images, mut types, mut out_file) = (Vec::new(), None, None);
    let mut args = rest.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--types" => {
                let pair = (args.next(), args.next());
                let (Some(x), Some(y)) = pair else {
                    bail!("--types takes two dumps")
                };
                types = Some((x, y));
            }
            "--report" => out_file = Some(args.next().context("--report takes a file")?),
            other if other.starts_with('-') => bail!("code-diff: unknown option {other}"),
            _ => images.push(arg),
        }
    }
    let [a, b] = images.as_slice() else {
        bail!("code-diff takes two images: code-diff A.exe B.exe")
    };
    let comparison = compare(&read_image(Path::new(a))?, &read_image(Path::new(b))?);
    print!("code-diff: {a} against {b}\n{}", summary(&comparison));
    let mut ok = comparison.code_same();
    println!(
        "code-diff: the code {}",
        if ok { "is byte for byte the same" } else { "differs" }
    );
    let mut text = report(&comparison);
    if let Some((x, y)) = types {
        let diff = compare_types(&read_types(Path::new(x))?, &read_types(Path::new(y))?);
        print!("{}", type_summary(&diff));
        ok &= diff.same();
        println!(
            "code-diff: the types {}",
            if diff.same() { "are the same" } else { "differ" }
        );
        text.push_str(&type_report(&diff));
    }
    if let Some(file) = out_file {
        std::fs::write(file, text).with_context(|| format!("writing {file}"))?;
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT_RVA: u32 = 0x1000;
    const HEADERS: usize = 0x200;

    /// A small image: `.text`, `.rdata` and `.pdata`, the table's functions as given.
    fn image(text: &[u8], rdata: &[u8], functions: &[(u32, u32)]) -> Vec<u8> {
        let pdata: Vec<u8> = functions
            .iter()
            .flat_map(|(s, e)| [s.to_le_bytes(), e.to_le_bytes(), 0u32.to_le_bytes()].concat())
            .collect();
        let sections: [(&[u8; 8], &[u8], u32, u32); 3] = [
            (b".text\0\0\0", text, TEXT_RVA, SCN_EXECUTE),
            (b".rdata\0\0", rdata, 0x2000, 0),
            (b".pdata\0\0", &pdata, 0x3000, 0),
        ];
        let mut out = vec![0; HEADERS];
        out[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        out[0x80..0x84].copy_from_slice(b"PE\0\0");
        out[0x84..0x86].copy_from_slice(&MACHINE_AMD64.to_le_bytes());
        out[0x86..0x88].copy_from_slice(&3u16.to_le_bytes());
        let table = 0x80 + 24;
        for (i, (name, data, rva, flags)) in sections.into_iter().enumerate() {
            let at = table + 40 * i;
            let len = u32::try_from(data.len()).expect("a small image");
            let raw = u32::try_from(out.len()).expect("a small image");
            out[at..at + 8].copy_from_slice(name);
            out[at + 8..at + 12].copy_from_slice(&len.to_le_bytes());
            out[at + 12..at + 16].copy_from_slice(&rva.to_le_bytes());
            out[at + 16..at + 20].copy_from_slice(&len.to_le_bytes());
            out[at + 20..at + 24].copy_from_slice(&raw.to_le_bytes());
            out[at + 36..at + 40].copy_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    fn parsed(bytes: Vec<u8>) -> Image {
        Image::parse(bytes).expect("the test's image")
    }

    const TWO: &[(u32, u32)] = &[(0x1000, 0x1010), (0x1010, 0x1020)];

    #[test]
    fn the_same_image_is_the_same() {
        let bytes = image(&[0x90; 0x20], b"constants", TWO);
        let c = compare(&parsed(bytes.clone()), &parsed(bytes));
        assert!(c.code_same());
        let f = c.functions.as_ref().expect("one table");
        assert_eq!((f.total, f.differing.len()), (2, 0));
        assert!(
            summary(&c).contains("functions: 2, 2 byte-identical, 0 differ"),
            "{}",
            summary(&c)
        );
    }

    #[test]
    fn a_word_in_one_function_is_named_by_its_address() {
        let mut other = [0x90; 0x20];
        other[0x14..0x16].copy_from_slice(&[1, 2]);
        let c = compare(
            &parsed(image(&[0x90; 0x20], b"k", TWO)),
            &parsed(image(&other, b"k", TWO)),
        );
        assert!(!c.code_same());
        let f = c.functions.as_ref().expect("one table");
        assert_eq!(f.differing.len(), 1);
        assert_eq!(f.differing[0].range, 0x1010..0x1020);
        assert_eq!((f.differing[0].runs.len(), f.differing[0].runs[0].clone()), (1, 4..6));
        assert_eq!((f.run_count(), f.wide_count()), (1, 0));
    }

    #[test]
    fn a_run_past_a_word_is_counted_wide() {
        let mut other = [0x90; 0x20];
        other[2..8].fill(1);
        let c = compare(
            &parsed(image(&[0x90; 0x20], b"k", TWO)),
            &parsed(image(&other, b"k", TWO)),
        );
        assert_eq!(c.functions.as_ref().expect("one table").wide_count(), 1);
    }

    #[test]
    fn runs_gather_a_word_and_stop_at_a_gap() {
        let a = [0u8; 12];
        let mut b = [0u8; 12];
        (b[1], b[3], b[9]) = (1, 1, 1);
        assert_eq!(runs(&a, &b), vec![1..4, 9..10]);
    }

    #[test]
    fn moved_functions_are_not_compared_and_the_code_differs() {
        let moved = &[(0x1000, 0x1008), (0x1008, 0x1020)];
        let c = compare(
            &parsed(image(&[0x90; 0x20], b"k", TWO)),
            &parsed(image(&[0x91; 0x20], b"k", moved)),
        );
        assert!(c.functions.is_none());
        assert!(!c.code_same());
        assert!(summary(&c).contains("the functions moved"), "{}", summary(&c));
    }

    #[test]
    fn a_constant_alone_leaves_the_code_the_same_and_is_reported() {
        let c = compare(
            &parsed(image(&[0x90; 0x20], b"wt1", TWO)),
            &parsed(image(&[0x90; 0x20], b"wt2", TWO)),
        );
        assert!(c.code_same());
        assert!(
            summary(&c).contains("1 byte differ, the first at +0x2"),
            "{}",
            summary(&c)
        );
        assert!(report(&c).contains(".rdata: 1 run\n"), "{}", report(&c));
    }

    #[test]
    fn a_grown_section_says_so() {
        let c = compare(
            &parsed(image(&[0x90; 0x20], b"k", TWO)),
            &parsed(image(&[0x90; 0x28], b"k", TWO)),
        );
        assert!(!c.code_same());
        assert!(
            summary(&c).contains("sizes differ, 32 against 40 bytes"),
            "{}",
            summary(&c)
        );
    }

    #[test]
    fn what_is_not_a_pe_image_is_refused() {
        assert!(Image::parse(b"not an image".to_vec()).is_err());
        assert!(Image::parse(vec![0; 0x200]).is_err());
    }

    const DUMP: &str = "\
print-type-size type: `a::Hot`: 16 bytes, alignment: 8 bytes
print-type-size     field `.x`: 8 bytes
print-type-size     field `.y`: 2 bytes
print-type-size     padding: 2 bytes
print-type-size     field `.z`: 4 bytes, alignment: 4 bytes
print-type-size type: `a::Hot`: 16 bytes, alignment: 8 bytes
print-type-size     field `.x`: 8 bytes
print-type-size type: `a::Kind`: 8 bytes, alignment: 4 bytes
print-type-size     discriminant: 4 bytes
print-type-size     variant `One`: 4 bytes
print-type-size         field `.0`: 4 bytes
print-type-size     variant `Two`: 0 bytes
some compiler's other line
";

    #[test]
    fn a_dump_gives_each_field_its_offset() {
        let t = parse_types(DUMP);
        assert_eq!(t.len(), 2);
        let hot = &t["a::Hot"];
        assert_eq!((hot.size, hot.align), (16, 8));
        assert_eq!(hot.fields["x"], (0, 8));
        assert_eq!(hot.fields["y"], (8, 2));
        assert_eq!(
            hot.fields["z"],
            (12, 4),
            "past the padding; the repeat of the type adds nothing"
        );
        assert_eq!(t["a::Kind"].fields["One::0"], (4, 4));
    }

    #[test]
    fn a_moved_field_and_a_partial_dump_both_fail() {
        let a = parse_types(DUMP);
        assert!(compare_types(&a, &a).same());
        assert_eq!(compare_types(&a, &a).identical, 2);

        let moved = parse_types(&DUMP.replace("field `.x`: 8 bytes", "field `.x`: 16 bytes"));
        let d = compare_types(&a, &moved);
        assert!(!d.same());
        assert_eq!(d.changed.len(), 1);
        let hot = &d.changed[0];
        assert_eq!((hot.name.as_str(), hot.fields), ("a::Hot", 3));
        assert_eq!(
            hot.moved.iter().filter(|r| r.0 == "y").map(|r| (r.1, r.2)).next(),
            Some(((8, 2), (16, 2)))
        );
        let line = "a::Hot: 16 -> 16 bytes, 3 of 3 fields moved, 0 gone, 0 new";
        assert!(type_summary(&d).contains(line), "{}", type_summary(&d));

        // a field gone inside another moves nothing, and the line must still say so
        let split = parse_types(&DUMP.replace("field `.y`: 2 bytes", "field `.w`: 2 bytes"));
        let d = compare_types(&a, &split);
        let line = "a::Hot: 16 -> 16 bytes, 0 of 3 fields moved, 1 gone, 1 new";
        assert!(type_summary(&d).contains(line), "{}", type_summary(&d));

        // what an incremental build's dump is: the types it did not rebuild are not there
        let partial = parse_types(DUMP.split("print-type-size type: `a::Kind`").next().expect("the dump"));
        let d = compare_types(&a, &partial);
        assert!(!d.same());
        assert_eq!(d.only_a, vec!["a::Kind".to_string()]);
    }
}
