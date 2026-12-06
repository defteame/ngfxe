// SPDX-License-Identifier: MPL-2.0

//! `SHA256SUMS` manifests (GNU coreutils format, binary mode, `./`-relative, POSIX separators): inputs are verified
//! before use, and a mismatch fails the trial and names the file. The format's one reader ([`Sha256Sums::parse`]) and
//! writer ([`line()`]), the corpus commands' too (`cargo xtask corpus`): `sha256sum -c` checks what [`line()`] writes
//! on any host, and a line that is not a SHA-256 line is an error, never skipped.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use ngfxe_digest::{Hex, sha256, unhex};

/// A parsed manifest: relative path → SHA-256.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sha256Sums {
    entries: BTreeMap<String, [u8; 32]>,
}

/// Why a verification failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SumError {
    /// The manifest or the file could not be read.
    Io(String, String),
    /// A manifest line (1-based) does not parse, and why.
    BadLine(usize, LineError),
    /// The file has no manifest entry.
    NotListed(String),
    /// The file's digest differs from the manifest.
    Mismatch {
        /// The file.
        path: String,
        /// The manifest's digest (hex).
        expected: String,
        /// The file's digest (hex).
        actual: String,
    },
}

/// Why a manifest line does not parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineError {
    /// Shorter than a digest, a space, the mode and a path, or no space after the 64 digits.
    NotSha256,
    /// The 64 digits hold a character that is not a hexadecimal digit.
    BadDigest,
    /// Neither `*` (binary) nor a second space (text) between the digest and the path.
    BadMode,
    /// No path, or only `./`.
    EmptyPath,
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LineError::NotSha256 => "not a sha256 line",
            LineError::BadDigest => "bad digest field",
            LineError::BadMode => "expected ' *name' or '  name'",
            LineError::EmptyPath => "empty path",
        })
    }
}

impl fmt::Display for SumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SumError::Io(p, e) => write!(f, "{p}: {e}"),
            SumError::BadLine(n, why) => write!(f, "SHA256SUMS line {n}: {why}"),
            SumError::NotListed(p) => write!(f, "{p}: not listed in SHA256SUMS"),
            SumError::Mismatch { path, expected, actual } => {
                write!(f, "{path}: SHA-256 {actual} differs from SHA256SUMS {expected}")
            }
        }
    }
}

impl std::error::Error for SumError {}

/// The first 16 hex digits of `data`'s SHA-256 (its first eight bytes, lower case): how the trials and the tools' tests
/// pin a trace, a table, an input or a run's output in a line of a golden.
#[must_use]
pub fn sha16(data: impl AsRef<[u8]>) -> String {
    let mut h = ngfxe_digest::sha256_hex(data.as_ref()).to_string();
    h.truncate(16);
    h
}

/// A manifest line as the corpus's are written: binary mode, `./`-relative, `<64 lower-case hex> *./<rel>` (no line
/// end), which [`Sha256Sums::parse`] reads back.
#[must_use]
pub fn line(rel: &str, digest: &[u8; 32]) -> String {
    format!("{} *./{rel}", Hex(digest))
}

/// One manifest line: `None` for a blank line or a `#` comment (indented or not); else its relative path and digest —
/// `<64 hex digits, either case> *<path>` (binary mode) or `<64 hex>  <path>` (text mode), the path's `\` read as `/`
/// and every leading `./` dropped.
fn parse_line(line: &str) -> Result<Option<(String, [u8; 32])>, LineError> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.trim().is_empty() || line.trim_start().starts_with('#') {
        return Ok(None);
    }
    if line.len() < 67 || line.as_bytes().get(64) != Some(&b' ') {
        return Err(LineError::NotSha256);
    }
    // byte 64 is a space: both cuts fall on characters' starts
    let digest = line.get(..64).ok_or(LineError::NotSha256)?;
    let digest = unhex::<32>(digest).ok_or(LineError::BadDigest)?;
    let rest = line.get(65..).ok_or(LineError::NotSha256)?;
    let path = rest
        .strip_prefix('*')
        .or_else(|| rest.strip_prefix(' '))
        .ok_or(LineError::BadMode)?;
    let mut path = path.replace('\\', "/");
    while let Some(p) = path.strip_prefix("./") {
        path = p.to_owned();
    }
    if path.is_empty() {
        return Err(LineError::EmptyPath);
    }
    Ok(Some((path, digest)))
}

impl Sha256Sums {
    /// Parses manifest text, line by line ([`line()`]'s form, or text mode's two spaces; blank lines and `#` comments
    /// skipped); a path listed twice keeps its last digest.
    ///
    /// # Errors
    /// [`SumError::BadLine`] with the 1-based line number and why.
    pub fn parse(text: &str) -> Result<Self, SumError> {
        let mut entries = BTreeMap::new();
        for (no, l) in text.lines().enumerate() {
            if let Some((path, digest)) = parse_line(l).map_err(|why| SumError::BadLine(no + 1, why))? {
                entries.insert(path, digest);
            }
        }
        Ok(Sha256Sums { entries })
    }

    /// How many entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every `(relative path, digest)`, in path order: a manifest doubles as the inventory of its root.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &[u8; 32])> {
        self.entries.iter().map(|(p, d)| (p.as_str(), d))
    }

    /// The digest listed for `rel`.
    #[must_use]
    pub fn get(&self, rel: &str) -> Option<&[u8; 32]> {
        self.entries.get(rel.strip_prefix("./").unwrap_or(rel))
    }

    /// Checks `data` against the entry for `rel`.
    ///
    /// # Errors
    /// [`SumError::NotListed`] or [`SumError::Mismatch`].
    pub fn verify(&self, rel: &str, data: &[u8]) -> Result<(), SumError> {
        let want = self.get(rel).ok_or_else(|| SumError::NotListed(rel.to_owned()))?;
        let got = sha256(data);
        if &got == want {
            Ok(())
        } else {
            Err(SumError::Mismatch {
                path: rel.to_owned(),
                expected: Hex(want).to_string(),
                actual: Hex(&got).to_string(),
            })
        }
    }
}

/// Loads a manifest file.
///
/// # Errors
/// [`SumError::Io`] or [`SumError::BadLine`].
pub fn load(path: &Path) -> Result<Sha256Sums, SumError> {
    let text = std::fs::read_to_string(path).map_err(|e| SumError::Io(path.display().to_string(), e.to_string()))?;
    Sha256Sums::parse(&text)
}

#[cfg(test)]
mod tests {
    use ngfxe_digest::sha256_hex;

    use super::{LineError, Sha256Sums, SumError, line, sha16};

    #[test]
    fn sha16_is_the_first_sixteen_digits_of_the_digest() {
        assert_eq!(sha16(b"abc"), "ba7816bf8f01cfea");
        assert_eq!(sha16("abc"), sha256_hex(b"abc").to_string()[..16]);
        assert_eq!(sha16(Vec::<u8>::new()), "e3b0c44298fc1c14");
    }

    #[test]
    fn parses_both_modes_and_verifies() {
        let abc = sha256_hex(b"abc").to_string();
        let text = format!("# comment\n{abc} *./dir/a.bin\r\n{abc}  b.txt\n\n");
        let s = Sha256Sums::parse(&text).unwrap();
        assert_eq!(s.len(), 2);
        s.verify("dir/a.bin", b"abc").unwrap();
        s.verify("./b.txt", b"abc").unwrap();
        assert!(matches!(s.verify("dir/a.bin", b"abX"), Err(SumError::Mismatch { .. })));
        assert!(matches!(s.verify("c", b"abc"), Err(SumError::NotListed(_))));
        assert_eq!(
            Sha256Sums::parse("xyz *a"),
            Err(SumError::BadLine(1, LineError::NotSha256))
        );
    }

    /// The tolerant edges: an indented comment, upper-case digits, `\` separators and repeated `./`; and what is never
    /// skipped: a line that is not a SHA-256 line, a bad digit, a bad mode, an empty path, each by its line.
    #[test]
    fn reads_the_edges_and_refuses_a_bad_line() {
        let h = "0".repeat(64);
        let up = sha256_hex(b"abc").to_string().to_ascii_uppercase();
        let t = format!("  # c\n\n{h} *./a/b.bin\n{h}  c.txt\n{h} *.\\d\\e\n{up} *././f\n");
        let s = Sha256Sums::parse(&t).unwrap();
        assert_eq!(
            s.entries().map(|(p, _)| p).collect::<Vec<_>>(),
            ["a/b.bin", "c.txt", "d/e", "f"]
        );
        s.verify("f", b"abc").unwrap();
        let bad = |text: &str| Sha256Sums::parse(&format!("{h} *ok\n{text}\n")).err();
        assert_eq!(bad("not a line"), Some(SumError::BadLine(2, LineError::NotSha256)));
        assert_eq!(bad(&format!("{h}*x")), Some(SumError::BadLine(2, LineError::NotSha256)));
        assert_eq!(
            bad(&format!("{} *./x", "g".repeat(64))),
            Some(SumError::BadLine(2, LineError::BadDigest))
        );
        assert_eq!(bad(&format!("{h} ./x")), Some(SumError::BadLine(2, LineError::BadMode)));
        assert_eq!(
            bad(&format!("{h} *./")),
            Some(SumError::BadLine(2, LineError::EmptyPath))
        );
        assert_eq!(
            SumError::BadLine(2, LineError::BadMode).to_string(),
            "SHA256SUMS line 2: expected ' *name' or '  name'"
        );
    }

    #[test]
    fn a_written_line_reads_back() {
        let d = ngfxe_digest::sha256(b"abc");
        let l = line("dir/a.bin", &d);
        assert_eq!(l, format!("{} *./dir/a.bin", sha256_hex(b"abc")));
        let s = Sha256Sums::parse(&format!("{l}\n")).unwrap();
        assert_eq!(s.get("dir/a.bin"), Some(&d));
    }
}
