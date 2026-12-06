// SPDX-License-Identifier: MPL-2.0

//! Two run directories compared file by file: every file one side wrote, the other must have written byte for byte, and
//! the first difference of each file is named in the file's own terms.
//!
//! | File | Named by |
//! |---|---|
//! | `*.snap` (D4SN) | the header field (`steps`, `options` identity, …) or the section and the offset in its payload, with both bytes; how many sections differ (whole files are compared, the header included) |
//! | `*.dr4t` (DR4T) | the first record that differs: its index, the fields, both records with their device |
//! | `*.out`, `*.err` (a run's stdout and stderr), `*.cmd`, `*.exit`, `*.txt`, `*.scn`, `*.json` | the first line that differs, both lines shown |
//! | anything else (PNG, WAV, a NOR image, a PPM) | the first byte that differs, and the lengths |
//!
//! **What a host writes is masked, and nothing else** (the two sides run the same command lines in the same paths, so a
//! path never differs): a `--rtc` file's `saved_unix=` line (the host's clock when the run ended), a scenario start's
//! `meta.json` `"seconds"` (how long its maker took) and, in the maker's logs (`maker-*.txt`), the name of the scratch
//! directory it worked in (its process and thread). Everything else — every path a run prints, every file it names —
//! is the same text on both sides by construction ([`crate::ab`]'s layout).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ngfxe_emu_state::d4sn::{self, HEADER_BYTES, HEADER_FIELDS};
use ngfxe_emu_state::diff::{self, DiffOptions};

use ngfxe_bytes::ByteStream;
use ngfxe_emu_instruments::dr4tcmp::{self, Dr4tDiff, tag_name};
use ngfxe_emu_instruments::trace::TraceRec;

use crate::Error;
use crate::regions::Regions;

/// How a file is compared and its first difference named.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A D4SN snapshot.
    Snapshot,
    /// A DR4T trace.
    Dr4t,
    /// Text, line by line.
    Text,
    /// Bytes.
    Bytes,
}

/// A file's kind, by its name.
#[must_use]
pub(crate) fn kind_of(path: &Path) -> Kind {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "snap" => Kind::Snapshot,
        "dr4t" => Kind::Dr4t,
        "out" | "err" | "cmd" | "exit" | "txt" | "scn" | "json" | "log" => Kind::Text,
        _ => Kind::Bytes,
    }
}

/// `bytes` with every `.tmp-<tag>` spelled `.tmp-*`: the scratch directory the scenario runner's start maker works in
/// is named after its process and thread (`<key>.tmp-<pid>-ThreadId<n>`), which the maker's logs print.
fn untag(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b".tmp-") {
            out.extend_from_slice(b".tmp-*");
            i += 5;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// The file as it is compared: the lines a host writes dropped, the maker's scratch names spelled
/// alike; `None` for a file compared as it is.
fn mask(path: &Path, bytes: &[u8]) -> Option<Vec<u8>> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name.starts_with("maker-") && name.ends_with(".txt") {
        return Some(untag(bytes));
    }
    let drop: fn(&[u8]) -> bool = match name.as_str() {
        // `ngfxe-host::rtc::format`: the host's clock when the run ended
        "rtc.txt" => |l| l.starts_with(b"saved_unix="),
        // the scenario runner's start maker: how long it took
        "meta.json" => |l| l.trim_ascii_start().starts_with(b"\"seconds\""),
        _ => return None,
    };
    let mut out = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        if !drop(line) {
            out.extend_from_slice(line);
        }
    }
    Some(out)
}

/// The first offset at which `a` and `b` differ; the shorter length when one is a prefix of the other; `None` when
/// they are equal.
#[must_use]
pub(crate) fn first_offset(a: &[u8], b: &[u8]) -> Option<usize> {
    if a == b {
        return None;
    }
    Some(
        a.iter()
            .zip(b)
            .position(|(x, y)| x != y)
            .unwrap_or_else(|| a.len().min(b.len())),
    )
}

fn byte_at(v: &[u8], at: usize) -> String {
    v.get(at)
        .map_or_else(|| String::from("(end)"), |b| format!("0x{b:02X}"))
}

/// A line as it reads: its bytes as the checkers read a run's (each byte its own character), control characters
/// escaped, at most 200 characters.
#[must_use]
pub(crate) fn show_line(line: &[u8]) -> String {
    let mut s = String::new();
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    for &b in line.strip_suffix(b"\r").unwrap_or(line) {
        match b {
            b'\r' => s.push_str("\\r"),
            b'\t' => s.push('\t'),
            0x00..=0x1F | 0x7F => s.push_str(&format!("\\x{b:02X}")),
            _ => s.push(char::from(b)),
        }
        if s.chars().count() >= 200 {
            s.push('…');
            break;
        }
    }
    s
}

/// Where two texts part: the first line that differs (numbered from 1), both lines shown; `None` when equal.
#[must_use]
pub(crate) fn first_text_difference(a: &[u8], b: &[u8]) -> Option<String> {
    if a == b {
        return None;
    }
    let la: Vec<&[u8]> = a.split_inclusive(|&c| c == b'\n').collect();
    let lb: Vec<&[u8]> = b.split_inclusive(|&c| c == b'\n').collect();
    let k = la
        .iter()
        .zip(&lb)
        .position(|(x, y)| x != y)
        .unwrap_or_else(|| la.len().min(lb.len()));
    let ending = |l: &[u8]| {
        if l.ends_with(b"\r\n") {
            "CR LF"
        } else if l.ends_with(b"\n") {
            "LF"
        } else {
            "none"
        }
    };
    Some(match (la.get(k), lb.get(k)) {
        (Some(x), Some(y)) if show_line(x) == show_line(y) => format!(
            "line {}: the line endings differ ({} in A, {} in B): «{}»",
            k + 1,
            ending(x),
            ending(y),
            show_line(x)
        ),
        (Some(x), Some(y)) => format!("line {}: A «{}», B «{}»", k + 1, show_line(x), show_line(y)),
        (Some(x), None) => format!("B ends after line {k}; A's line {}: «{}»", k + 1, show_line(x)),
        (None, Some(y)) => format!("A ends after line {k}; B's line {}: «{}»", k + 1, show_line(y)),
        (None, None) => String::from("the texts differ only in their last line's end"),
    })
}

/// Where two files of bytes part: the offset, both bytes, the lengths; `None` when equal.
#[must_use]
pub(crate) fn first_byte_difference(a: &[u8], b: &[u8]) -> Option<String> {
    let at = first_offset(a, b)?;
    Some(format!(
        "byte {at}: A {}, B {} ({} bytes in A, {} in B)",
        byte_at(a, at),
        byte_at(b, at),
        a.len(),
        b.len()
    ))
}

/// Where two D4SN snapshots part, the whole file compared (the header included): a header field by name, or the
/// section and the offset in its payload with both bytes, and how many sections differ; a file that does not frame as
/// D4SN (a later version, a torn file) by its first differing byte. `None` when equal.
#[must_use]
pub(crate) fn first_snapshot_difference(a: &[u8], b: &[u8]) -> Option<String> {
    let at = first_offset(a, b)?;
    if at < HEADER_BYTES && a.len() >= HEADER_BYTES && b.len() >= HEADER_BYTES {
        let (from, to, name) = HEADER_FIELDS
            .iter()
            .copied()
            .find(|(f, t, _)| (*f..*t).contains(&at))
            .unwrap_or((at, at + 1, "byte"));
        let (va, vb) = (d4sn::field(a, from, to), d4sn::field(b, from, to));
        return Some(format!(
            "header {name} (bytes {from}..{to}): A {va} (0x{va:X}), B {vb} (0x{vb:X})"
        ));
    }
    let (Ok(fa), Ok(fb)) = (d4sn::File::parse(a, "A"), d4sn::File::parse(b, "B")) else {
        return first_byte_difference(a, b).map(|d| format!("{d} (not framed as D4SN version 2)"));
    };
    let differing = diff::files(
        &fa,
        &fb,
        None,
        &DiffOptions {
            fields: 1,
            header: false,
        },
    );
    let mut names: Vec<&str> = Vec::new();
    for d in &differing {
        if let Some(s) = d.section()
            && !names.contains(&s)
        {
            names.push(s);
        }
    }
    let count = match names.len() {
        0 => String::new(),
        1 => String::from("; 1 section differs"),
        n => format!(
            "; {n} sections differ: {}{}",
            names.iter().take(6).copied().collect::<Vec<_>>().join(", "),
            if n > 6 { ", …" } else { "" }
        ),
    };
    let at64 = at as u64;
    if let Some(s) = fa
        .sections
        .iter()
        .find(|s| at64 >= s.start && at64 < s.start + s.length)
    {
        return Some(format!(
            "{}+{} (byte {at} of the file): A {}, B {}{count}",
            s.name,
            at64 - s.start,
            byte_at(a, at),
            byte_at(b, at)
        ));
    }
    let next = fa.sections.iter().find(|s| s.start > at64).map_or_else(
        || String::from("after the last section"),
        |s| format!("the frame of section {}", s.name),
    );
    Some(format!(
        "{next} (byte {at} of the file): A {}, B {} ({} bytes in A, {} in B){count}",
        byte_at(a, at),
        byte_at(b, at),
        a.len(),
        b.len()
    ))
}

/// Where two DR4T traces part: the first record that differs, its fields and both records; `None` when equal.
///
/// # Errors
///
/// A trace that does not read.
pub(crate) fn first_dr4t_difference(a: &Path, b: &Path) -> Result<Option<String>, Error> {
    let (mut fa, la) = TraceFile::open(a)?;
    let (mut fb, lb) = TraceFile::open(b)?;
    let c = dr4tcmp::compare(&mut fa, la, &mut fb, lb).map_err(|e| {
        let p = if e.which == dr4tcmp::Which::A { a } else { b };
        Error::Format(format!("{}: {}", p.display(), e.why))
    })?;
    let regions = Regions::upp8m();
    Ok(c.first.map(|d| match d {
        Dr4tDiff::Header { what } => format!("the headers: {what}"),
        Dr4tDiff::Record { index, a, b, fields } => {
            let show = |r: Option<&TraceRec>| {
                r.map_or_else(|| String::from("(the trace ended)"), |r| describe_record(r, &regions))
            };
            format!(
                "record {index} of {} in A, {} in B{}: A {}; B {}",
                c.records_a,
                c.records_b,
                if fields.is_empty() {
                    String::new()
                } else {
                    format!(" ({} differ)", fields.join(", "))
                },
                show(a.as_ref()),
                show(b.as_ref())
            )
        }
    }))
}

/// A trace file, read in order (the instruments' DR4T comparison streams it: a trace needs no memory).
struct TraceFile(std::io::BufReader<std::fs::File>);

impl TraceFile {
    fn open(path: &Path) -> Result<(TraceFile, u64), Error> {
        let f = std::fs::File::open(path).map_err(|e| Error::io("open", path, &e))?;
        let len = f.metadata().map_err(|e| Error::io("stat", path, &e))?.len();
        Ok((TraceFile(std::io::BufReader::with_capacity(1 << 20, f)), len))
    }
}

impl ByteStream for TraceFile {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, String> {
        std::io::Read::read(&mut self.0, out).map_err(|e| e.to_string())
    }
}

/// `ts=… pc=… lr=… MMIO W16 [0x06010112 CTSI] = 0x0018 flags=… aux=…`: a record, its device named.
fn describe_record(r: &TraceRec, regions: &Regions) -> String {
    let dev = regions.name(r.addr).unwrap_or("unmapped");
    let width = usize::from(r.size.clamp(1, 4)) * 2;
    format!(
        "ts={} pc=0x{:08X} lr=0x{:08X} {} {}{} [0x{:08X} {dev}] = 0x{:0width$X} flags=0x{:02X} aux=0x{:X}",
        r.ts,
        r.pc,
        r.lr,
        tag_name(r),
        if r.is_write { "W" } else { "R" },
        u32::from(r.size) * 8,
        r.addr,
        r.value,
        r.flags,
        r.aux
    )
}

/// One file's difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Diff {
    /// The file, relative to the two trees' roots.
    pub(crate) path: PathBuf,
    /// What differs, in the file's terms.
    pub(crate) what: String,
}

/// Two trees compared.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TreeCompare {
    /// Files both trees have.
    pub(crate) files: usize,
    /// Their bytes (A's).
    pub(crate) bytes: u64,
    /// The differences, in path order: files one tree lacks, and files that differ.
    pub(crate) diffs: Vec<Diff>,
}

/// Every file under `dir`, relative to it, in order.
///
/// # Errors
///
/// A directory that cannot be listed.
pub(crate) fn files(dir: &Path) -> Result<BTreeSet<PathBuf>, Error> {
    let mut out = BTreeSet::new();
    let mut todo = vec![PathBuf::new()];
    while let Some(rel) = todo.pop() {
        let here = dir.join(&rel);
        let rd = std::fs::read_dir(&here).map_err(|e| Error::io("list", &here, &e))?;
        for e in rd {
            let e = e.map_err(|e| Error::io("list", &here, &e))?;
            let r = rel.join(e.file_name());
            let ft = e.file_type().map_err(|x| Error::io("stat", &e.path(), &x))?;
            if ft.is_dir() {
                todo.push(r);
            } else {
                out.insert(r);
            }
        }
    }
    Ok(out)
}

/// How two files differ, in their kind's terms; `None` when they are equal (after the host's lines are
/// masked).
///
/// # Errors
///
/// A file that does not read.
pub(crate) fn compare_files(a: &Path, b: &Path) -> Result<Option<String>, Error> {
    let ba = std::fs::read(a).map_err(|e| Error::io("read", a, &e))?;
    let bb = std::fs::read(b).map_err(|e| Error::io("read", b, &e))?;
    if ba == bb {
        return Ok(None);
    }
    if let (Some(ma), Some(mb)) = (mask(a, &ba), mask(b, &bb))
        && ma == mb
    {
        return Ok(None);
    }
    Ok(match kind_of(a) {
        Kind::Snapshot => first_snapshot_difference(&ba, &bb),
        Kind::Dr4t => first_dr4t_difference(a, b)?.or_else(|| first_byte_difference(&ba, &bb)),
        Kind::Text => {
            let (ma, mb) = (mask(a, &ba), mask(b, &bb));
            first_text_difference(ma.as_deref().unwrap_or(&ba), mb.as_deref().unwrap_or(&bb))
        }
        Kind::Bytes => first_byte_difference(&ba, &bb),
    })
}

/// Compares every file of `a` with the file of the same path in `b`.
///
/// # Errors
///
/// A tree or a file that does not read.
pub(crate) fn compare_trees(a: &Path, b: &Path) -> Result<TreeCompare, Error> {
    let fa = files(a)?;
    let fb = files(b)?;
    let mut out = TreeCompare::default();
    for p in fa.union(&fb) {
        match (fa.contains(p), fb.contains(p)) {
            (true, true) => {
                out.files += 1;
                out.bytes += std::fs::metadata(a.join(p)).map_or(0, |m| m.len());
                if let Some(what) = compare_files(&a.join(p), &b.join(p))? {
                    out.diffs.push(Diff { path: p.clone(), what });
                }
            }
            (true, false) => out.diffs.push(Diff {
                path: p.clone(),
                what: String::from("only A wrote it"),
            }),
            _ => out.diffs.push(Diff {
                path: p.clone(),
                what: String::from("only B wrote it"),
            }),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_state::d4sn::{self, SnapId, SnapInfo};

    /// A D4SN file of `sections` (name, version, payload), at `steps`.
    fn snap(steps: u64, sections: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let mut reg = (sections.len() as u32).to_le_bytes().to_vec();
        for (name, ver, payload) in sections {
            reg.extend_from_slice(&(name.len() as u16).to_le_bytes());
            reg.extend_from_slice(name.as_bytes());
            reg.extend_from_slice(&ver.to_le_bytes());
            reg.extend_from_slice(&(payload.len() as u64).to_le_bytes());
            reg.extend_from_slice(payload);
        }
        let info = SnapInfo {
            id: SnapId {
                machine_config: 0x1111,
                firmware: 0x2222,
                options: 0x3333,
                die: 0x4444,
            },
            tick: steps * 90,
            steps,
            payload_len: 0,
        };
        d4sn::write(&info, &reg)
    }

    #[test]
    fn a_one_byte_change_in_a_section_is_named_by_section_and_offset() {
        let a = snap(25_000_000, &[("cpu", 4, &[1, 2, 3, 4]), ("upp.ctsi", 1, &[0xFF; 8])]);
        let mut b = a.clone();
        assert_eq!(first_snapshot_difference(&a, &b), None, "equal files");
        // byte 6 of upp.ctsi's payload
        let f = d4sn::File::parse(&a, "a").unwrap();
        let at = usize::try_from(f.section("upp.ctsi").unwrap().start).unwrap() + 6;
        b[at] ^= 0x01;
        let d = first_snapshot_difference(&a, &b).unwrap();
        assert!(d.starts_with("upp.ctsi+6 "), "{d}");
        assert!(d.contains("A 0xFF, B 0xFE") && d.contains("1 section differs"), "{d}");
    }

    #[test]
    fn a_header_difference_is_named_by_its_field() {
        let a = snap(25_000_000, &[("cpu", 4, &[1, 2, 3, 4])]);
        let b = snap(25_000_001, &[("cpu", 4, &[1, 2, 3, 4])]);
        let d = first_snapshot_difference(&a, &b).unwrap();
        assert_eq!(
            d, "header tick (bytes 40..48): A 2250000000 (0x861C4680), B 2250000090 (0x861C46DA)",
            "the tick comes first"
        );
        let mut c = a.clone();
        c[24] ^= 0x80;
        let d = first_snapshot_difference(&a, &c).unwrap();
        assert_eq!(
            d,
            "header options identity (bytes 24..32): A 13107 (0x3333), B 13235 (0x33B3)"
        );
    }

    #[test]
    fn a_torn_snapshot_falls_back_to_bytes() {
        let a = snap(1, &[("cpu", 4, &[1, 2, 3, 4])]);
        let mut b = a.clone();
        b.truncate(a.len() - 2);
        let d = first_snapshot_difference(&a, &b).unwrap();
        assert!(d.contains("not framed as D4SN"), "{d}");
    }

    #[test]
    fn a_swapped_line_is_named_with_both_lines() {
        let a = b"flash die\nOSMO one\nOSMO two\nend\n";
        let b = b"flash die\nOSMO two\nOSMO one\nend\n";
        let d = first_text_difference(a, b).unwrap();
        assert_eq!(d, "line 2: A «OSMO one», B «OSMO two»");
        assert_eq!(first_text_difference(a, a), None);
        let d = first_text_difference(b"x\ny\n", b"x\n").unwrap();
        assert_eq!(d, "B ends after line 1; A's line 2: «y»");
        let d = first_text_difference(b"x\r\n", b"x\n").unwrap();
        assert_eq!(d, "line 1: the line endings differ (CR LF in A, LF in B): «x»");
        let d = first_text_difference(b"a\rb\r\n", b"a b\r\n").unwrap();
        assert_eq!(d, "line 1: A «a\\rb», B «a b»", "a carriage return inside a line shows");
    }

    #[test]
    fn bytes_are_named_by_offset() {
        assert_eq!(first_byte_difference(b"abc", b"abc"), None);
        assert_eq!(
            first_byte_difference(b"abc", b"abx").unwrap(),
            "byte 2: A 0x63, B 0x78 (3 bytes in A, 3 in B)"
        );
        assert_eq!(
            first_byte_difference(b"ab", b"abc").unwrap(),
            "byte 2: A (end), B 0x63 (2 bytes in A, 3 in B)"
        );
    }

    #[test]
    fn what_a_host_writes_is_masked_and_nothing_else() {
        let p = Path::new("rtc.txt");
        let a = b"seconds=100\nsaved_unix=1790000000\n";
        let b = b"seconds=100\nsaved_unix=1790000001\n";
        assert_eq!(mask(p, a), mask(p, b));
        let c = b"seconds=101\nsaved_unix=1790000000\n";
        assert_ne!(mask(p, a), mask(p, c), "the RTC's own count is the machine's");
        let k = Path::new("maker-boot.txt");
        assert_eq!(
            mask(k, b"x\\ab12.tmp-1234-ThreadId5\\maker.scn\n"),
            mask(k, b"x\\ab12.tmp-99-ThreadId12\\maker.scn\n")
        );
        assert_ne!(mask(k, b"x.tmp-1 a\n"), mask(k, b"x.tmp-1 b\n"));
        let m = Path::new("meta.json");
        assert_eq!(
            mask(m, b"{\n  \"at\": 5,\n  \"seconds\": 1.5\n}\n"),
            mask(m, b"{\n  \"at\": 5,\n  \"seconds\": 9.0\n}\n")
        );
        assert_eq!(mask(Path::new("0.out"), a), None, "stdout is never masked");
    }

    #[test]
    fn trees_compare_file_by_file() {
        let root = std::env::temp_dir().join(format!("ngfxe-parity-tree-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        for d in [&a, &b] {
            std::fs::create_dir_all(d.join("sub")).unwrap();
            std::fs::write(d.join("sub").join("0.out"), b"one\ntwo\n").unwrap();
            std::fs::write(d.join("rtc.txt"), b"seconds=1\nsaved_unix=5\n").unwrap();
        }
        std::fs::write(b.join("rtc.txt"), b"seconds=1\nsaved_unix=6\n").unwrap();
        let t = compare_trees(&a, &b).unwrap();
        assert!(t.diffs.is_empty(), "{:?}", t.diffs);
        assert_eq!(t.files, 2);
        std::fs::write(b.join("sub").join("0.out"), b"two\none\n").unwrap();
        std::fs::write(a.join("only-a.png"), b"x").unwrap();
        let t = compare_trees(&a, &b).unwrap();
        assert_eq!(t.diffs.len(), 2, "{:?}", t.diffs);
        assert_eq!(t.diffs[0].path, Path::new("only-a.png"));
        assert_eq!(t.diffs[0].what, "only A wrote it");
        assert_eq!(t.diffs[1].what, "line 1: A «one», B «two»");
        let _ = std::fs::remove_dir_all(&root);
    }
}
