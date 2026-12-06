// SPDX-License-Identifier: MPL-2.0

//! Family B and B′ launcher overlays (`installer.is-plain`, `installer.is-plainw`): the InstallShield 7.1…2010 "plain
//! record" chain (710 archive packages) and its IS 2011 unicode form (6).
//!
//! ```text
//! B:   repeat { name\0 dest\0 version\0 decimal-size\0 data[size] }   cp1252 fields, no compression, no obfuscation
//! B′:  u32le count, then count × { the same four fields in UTF-16LE, each ending 0x0000; data[size] }
//! ```
//!
//! Parsing rule \[C\] (the census walker): four NUL-terminated fields of printable characters, each non-empty and
//! within 1,024 bytes (1,040 for UTF-16), the fourth all digits; stop at the first record that does not conform. On
//! intact files the chain consumes the overlay exactly (`ChainToEof`, 780/784 archive chains; the rest are truncated
//! or zero-filled downloads). The record names give the `dataN.cab` volume numbers directly, so volumes are never
//! numbered by an `ISc(` signature scan (the prior extractor's defect: 345/716 plain launchers misnumbered, every IS 12
//! package 0 files; `volumes-by-signature` in the repository's `tests/golden/python-defects.md`).
//!
//! Entries are the records under their destination names (`Disk1\setup.ini`), as windows of the overlay. A record cut
//! short by the end of the file (a truncated download) is listed with the bytes present, marked by a failed
//! `ChainToEof` check, and the missing range is named in the outcome's gaps: a set volume cut short still yields every
//! file before the cut (salvage; the reference tools' extractor read those files too).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::Window;
use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, NameEnc};
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::read_upto;
use ngfxe_fw_core::{Check, CheckKind, Diagnostic, Error, FormatId, Gap, OpCtx, Outcome, Source, Span, Verdict};

use crate::read::{cstr, wstr};

/// `installer.is-plain`.
pub const IS_PLAIN: FormatId = FormatId::new("installer.is-plain");
/// `installer.is-plainw`.
pub const IS_PLAINW: FormatId = FormatId::new("installer.is-plainw");

/// The longest ANSI field.
const FIELD_MAX: usize = 1024;
/// The longest UTF-16 field (bytes).
const WFIELD_MAX: usize = 1040;
/// The most records a chain may hold (9–10 measured; generous).
const RECORDS_MAX: usize = 4096;
/// How much of a record header is read at once.
const HEADER_READ: u64 = 4 * WFIELD_MAX as u64 + 16;

/// How a launcher chain writes its fields: the two families differ in nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    /// Family B: cp1252 fields (`installer.is-plain`).
    Ansi,
    /// Family B′ (IS 2011): a record count, then UTF-16LE fields (`installer.is-plainw`).
    Wide,
}

/// One record of a launcher chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The file name (`setup.ini`).
    pub name: Name,
    /// The destination (`Disk1\setup.ini`).
    pub dest: Name,
    /// The version field (`0.0.0.0` for data, the file version of `setup.exe`/`ISSetup.dll`).
    pub version: String,
    /// Where the record header starts in the overlay.
    pub header: u64,
    /// The data's range in the overlay (it may run past the end when `truncated`).
    pub data: Range<u64>,
    /// Whether the data runs past the end of the overlay.
    pub truncated: bool,
}

/// A walked chain: the records and where the chain stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    /// The records, in order.
    pub records: Vec<Record>,
    /// The offset after the last whole record.
    pub end: u64,
    /// `B′`'s declared record count.
    pub declared: Option<u32>,
}

fn digits(s: &[u8]) -> Option<u64> {
    if s.is_empty() || s.len() > 19 || !s.iter().all(u8::is_ascii_digit) {
        return None;
    }
    s.iter().try_fold(0u64, |acc, &c| {
        acc.checked_mul(10)?.checked_add(u64::from(c.saturating_sub(b'0')))
    })
}

/// The four fields of one ANSI record header at the start of `b`: `(fields, header length)`.
fn fields_ansi(b: &[u8]) -> Option<([&[u8]; 4], usize)> {
    let mut out: [&[u8]; 4] = [&[]; 4];
    let mut q = 0usize;
    for f in &mut out {
        let (s, next) = cstr(b, q, FIELD_MAX)?;
        if s.is_empty() || s.iter().any(|&c| c < 0x20) {
            return None;
        }
        *f = s;
        q = next;
    }
    Some((out, q))
}

/// The four fields of one UTF-16LE record header at the start of `b`.
fn fields_wide(b: &[u8]) -> Option<([&[u8]; 4], usize)> {
    let mut out: [&[u8]; 4] = [&[]; 4];
    let mut q = 0usize;
    for f in &mut out {
        let (s, next) = wstr(b, q, WFIELD_MAX)?;
        if s.is_empty() || s.chunks(2).any(|u| matches!(u, [lo, 0] if *lo < 0x20)) {
            return None;
        }
        *f = s;
        q = next;
    }
    Some((out, q))
}

/// The size field of a UTF-16 record: ASCII digits in UTF-16LE units.
fn wide_digits(s: &[u8]) -> Option<u64> {
    let mut ascii = Vec::with_capacity(s.len() / 2);
    for u in s.chunks(2) {
        match u {
            [c, 0] => ascii.push(*c),
            _ => return None,
        }
    }
    digits(&ascii)
}

/// Walks a launcher chain of `charset`'s family over the whole overlay `src`.
///
/// # Errors
/// I/O errors reading `src`; a chain that does not start with a record is an empty chain, not an error.
pub fn walk(src: &Source, charset: Charset) -> Result<Chain, Error> {
    let wide = charset == Charset::Wide;
    let len = src.len();
    let mut p = 0u64;
    let mut declared = None;
    let enc = if wide { NameEnc::Utf16Le } else { NameEnc::Cp1252 };
    if wide {
        let head = read_upto(src, 0, 4)?;
        match le_u32(&head, 0) {
            Some(n) if n > 0 && n < 10_000 => declared = Some(n),
            _ => {
                return Ok(Chain {
                    records: Vec::new(),
                    end: 0,
                    declared: None,
                });
            }
        }
        p = 4;
    }
    let mut records = Vec::new();
    while p < len && records.len() < RECORDS_MAX {
        if declared.is_some_and(|n| records.len() as u64 >= u64::from(n)) {
            break;
        }
        let h = read_upto(src, p, HEADER_READ)?;
        let parsed = if wide { fields_wide(&h) } else { fields_ansi(&h) };
        let Some(([name, dest, version, size], hlen)) = parsed else {
            break;
        };
        let n = if wide { wide_digits(size) } else { digits(size) };
        let Some(n) = n else {
            break;
        };
        let data = p.saturating_add(hlen as u64);
        let end = data.saturating_add(n);
        let truncated = end > len;
        records.push(Record {
            name: Name::decode(name, enc),
            dest: Name::decode(dest, enc),
            version: Name::decode(version, enc).display().into(),
            header: p,
            data: data..end,
            truncated,
        });
        if truncated {
            break;
        }
        p = end;
    }
    Ok(Chain {
        records,
        end: p,
        declared,
    })
}

/// An opened launcher chain.
struct PlainContainer {
    src: Source,
    chain: Chain,
    entries: Vec<Entry>,
    listed: Vec<usize>,
    checks: Vec<Check>,
    diags: Vec<Diagnostic>,
    missing: Vec<Gap>,
}

impl core::fmt::Debug for PlainContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PlainContainer")
            .field("records", &self.chain.records.len())
            .field("end", &self.chain.end)
            .finish_non_exhaustive()
    }
}

impl PlainContainer {
    fn new(src: Source, chain: Chain) -> Self {
        let len = src.len();
        let mut entries = Vec::new();
        let mut listed = Vec::new();
        let mut diags = Vec::new();
        let mut missing = Vec::new();
        for (i, r) in chain.records.iter().enumerate() {
            let name = if r.dest.raw().is_empty() { &r.name } else { &r.dest };
            if r.truncated {
                // a download cut inside a record: the record is listed with the bytes present (its damage marked),
                // so that a set volume cut short still yields every file that lies before the cut
                let present = len.saturating_sub(r.data.start);
                diags.push(codes::IS0101.diag(format!(
                    "{}: {} bytes declared, {present} present",
                    name.display(),
                    r.data.end.saturating_sub(r.data.start),
                )));
                missing.push(Gap {
                    what: format!(
                        "{}: bytes {present}..{} cut off by the end of the file",
                        name.display(),
                        r.data.end.saturating_sub(r.data.start)
                    )
                    .into(),
                });
                if present > 0 {
                    let mut e = Entry::file(name.clone(), present);
                    e.checks.push(Check::new(CheckKind::ChainToEof, Verdict::Fail));
                    entries.push(e);
                    listed.push(i);
                }
                continue;
            }
            entries.push(Entry::file(name.clone(), r.data.end.saturating_sub(r.data.start)));
            listed.push(i);
        }
        let truncated = chain.records.last().is_some_and(|r| r.truncated);
        let short_count = chain
            .declared
            .is_some_and(|n| (chain.records.len() as u64) < u64::from(n));
        let exact = !truncated && chain.end == len && !short_count;
        if !exact && !truncated {
            diags.push(
                codes::IS0102
                    .diag(format!("the chain stops at {:#x} of {:#x}", chain.end, len))
                    .at(Span::here(chain.end..len)),
            );
        }
        let mut check = Check::new(CheckKind::ChainToEof, if exact { Verdict::Pass } else { Verdict::Fail });
        check.span = Some(Span::here(0..len));
        PlainContainer {
            src,
            chain,
            entries,
            listed,
            checks: alloc::vec![check],
            diags,
            missing,
        }
    }
}

impl Container for PlainContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let r = self
            .listed
            .get(i)
            .and_then(|&k| self.chain.records.get(k))
            .ok_or(Error::NotFound)?;
        let end = r.data.end.min(self.src.len());
        let w = Window::new(self.src.clone(), r.data.start, end.saturating_sub(r.data.start))?;
        Ok((
            EntrySource::Bytes(Arc::new(w)),
            EntryOrigin::Window { offset: r.data.start },
        ))
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn outcome(&self) -> Outcome {
        if self.missing.is_empty() {
            Outcome::Supported
        } else {
            Outcome::Partial {
                missing: self.missing.clone(),
            }
        }
    }
}

/// The probe of one family: the first record header must parse within the head.
fn probe_chain(p: &Probe<'_>, charset: Charset, id: FormatId, out: &mut Vec<Candidate>) {
    let wide = charset == Charset::Wide;
    let (at, parsed) = if wide {
        match le_u32(p.head, 0) {
            Some(n) if n > 0 && n < 10_000 => (4usize, p.head.get(4..).and_then(fields_wide)),
            _ => return,
        }
    } else {
        (0usize, fields_ansi(p.head))
    };
    let Some(([_, _, version, size], hlen)) = parsed else {
        return;
    };
    let version_ok = if wide {
        version
            .chunks(2)
            .all(|u| matches!(u, [c, 0] if c.is_ascii_digit() || *c == b'.'))
    } else {
        version.iter().all(|c| c.is_ascii_digit() || *c == b'.')
    };
    let n = if wide { wide_digits(size) } else { digits(size) };
    let (Some(n), true) = (n, version_ok) else {
        return;
    };
    let end = (at.saturating_add(hlen) as u64).saturating_add(n);
    let fit = if end > p.len {
        ProbeFit::Truncated
    } else {
        ProbeFit::Exact
    };
    out.push(Candidate::new(id, 80, fit).because(
        "a launcher record: name, destination, version and a decimal size",
        Some(0..at.saturating_add(hlen) as u64),
    ));
}

/// The launcher-chain formats: `installer.is-plain` (family B, [`Charset::Ansi`]) and `installer.is-plainw` (family
/// B′, [`Charset::Wide`]).
#[derive(Clone, Copy, Debug)]
pub struct PlainFormat(pub Charset);

impl Format for PlainFormat {
    fn id(&self) -> FormatId {
        match self.0 {
            Charset::Ansi => IS_PLAIN,
            Charset::Wide => IS_PLAINW,
        }
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        probe_chain(p, self.0, self.id(), out);
    }

    fn open(&self, src: &Source, _c: &Candidate, _ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let chain = walk(src, self.0)?;
        if chain.records.is_empty() {
            return Err(ngfxe_fw_core::read::bad(self.id(), 0, "launcher record"));
        }
        Ok(Box::new(PlainContainer::new(src.clone(), chain)))
    }
}

#[cfg(test)]
mod tests {
    use super::{digits, fields_ansi, wide_digits};

    #[test]
    fn fields_and_sizes() {
        let b = b"setup.ini\x00Disk1\\setup.ini\x000.0.0.0\x0012\x00rest";
        let (f, n) = fields_ansi(b).unwrap();
        assert_eq!(f[0], b"setup.ini");
        assert_eq!(f[3], b"12");
        assert_eq!(n, b.len() - 4);
        assert!(fields_ansi(b"a\0\0x\0y\0").is_none(), "an empty field ends the chain");
        assert!(
            fields_ansi(b"a\x01\0b\0c\0d\0").is_none(),
            "a control character ends the chain"
        );
        assert_eq!(digits(b"0012"), Some(12));
        assert_eq!(digits(b"99999999999999999999"), None, "no overflow");
        assert_eq!(digits(b""), None);
        assert_eq!(wide_digits(&[b'4', 0, b'2', 0]), Some(42));
        assert_eq!(wide_digits(&[b'4', 1]), None);
    }
}
