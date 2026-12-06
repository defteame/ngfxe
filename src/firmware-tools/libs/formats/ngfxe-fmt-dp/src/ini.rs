// SPDX-License-Identifier: MPL-2.0

//! The lenient INI reader every Phoenix configuration file goes through.
//!
//! What the files hold \[C\] (41,985 distinct product-code INIs, 509 product-type INIs): ANSI (Windows-1252) with
//! CRLF, some product-code files UTF-16LE with a BOM; `;` comments; section and key names case-insensitive in
//! practice (`ImageFile`/`Imagefile`, `PPMFile`/`PPMFILE`); spaces around `=` optional and trailing spaces in
//! values; oddities to tolerate: `[[Modes]`, `9Modes]`, VCS merge-conflict markers, keys before any section.
//!
//! The reading follows the Windows profile API that Phoenix calls: the first section of a name answers a lookup, and
//! within it the first value of a key (a repeat is reported, `DP0002`); a value is the text after the first `=` with
//! the surrounding blanks (and one pair of surrounding double quotes) removed; a `;` inside a value is part of it. A
//! line that is neither a section, a key nor a comment is kept as text and reported (`DP0001`). Nothing is rejected: a
//! configuration file with odd lines still answers every key it has.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::{Name, NameEnc, OddByte, utf16_lossy};
use ngfxe_fw_core::{Diagnostic, Endian};

/// How the file's bytes were decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IniEncoding {
    /// Windows-1252 (no byte-order mark).
    Cp1252,
    /// UTF-8 with a byte-order mark.
    Utf8,
    /// UTF-16LE with a byte-order mark.
    Utf16Le,
}

/// One key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The name as written (trimmed).
    pub name: String,
    /// The value (trimmed, one pair of surrounding quotes removed).
    pub value: String,
    /// The 1-based line.
    pub line: u32,
}

/// One section, with every key in file order (repeats included).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// The name as written (`""` for keys before the first section).
    pub name: String,
    /// The 1-based line of its header (0 for the nameless section).
    pub line: u32,
    /// The keys, in order.
    pub keys: Vec<Key>,
}

impl Section {
    /// The first value of `key` (ASCII case-insensitive).
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.keys
            .iter()
            .find(|k| k.name.eq_ignore_ascii_case(key))
            .map(|k| k.value.as_str())
    }

    /// The first value of `key`, trimmed and owned; `None` when the key is absent or its value blank.
    #[must_use]
    pub fn text(&self, key: &str) -> Option<String> {
        nonblank(self.get(key))
    }
}

/// `v` trimmed and owned, unless it is absent or blank.
fn nonblank(v: Option<&str>) -> Option<String> {
    v.map(str::trim).filter(|s| !s.is_empty()).map(ToOwned::to_owned)
}

/// A parsed INI file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ini {
    sections: Vec<Section>,
    /// Lines kept as text: `(line, text)`.
    pub text_lines: Vec<(u32, String)>,
    /// What the reader noticed.
    pub diagnostics: Vec<Diagnostic>,
    /// The decoding used (`None` for an empty file).
    pub encoding: Option<IniEncoding>,
}

/// Decodes a configuration file's bytes: a UTF-16LE or UTF-8 byte-order mark decides, Windows-1252 otherwise.
#[must_use]
pub fn decode_text(b: &[u8]) -> (String, IniEncoding) {
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return (utf16_lossy(rest, Endian::Little, OddByte::Drop), IniEncoding::Utf16Le);
    }
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), IniEncoding::Utf8);
    }
    (
        Name::decode(b, NameEnc::Cp1252).display().to_owned(),
        IniEncoding::Cp1252,
    )
}

/// The most `DP0001` diagnostics one file reports individually.
const TEXT_DIAGS_MAX: usize = 8;

impl Ini {
    /// Parses a file's bytes (see [`decode_text`]).
    #[must_use]
    pub fn parse(b: &[u8]) -> Ini {
        let (text, enc) = decode_text(b);
        let mut ini = Ini::parse_text(&text);
        ini.encoding = Some(enc);
        ini
    }

    /// Parses decoded text.
    #[must_use]
    pub fn parse_text(text: &str) -> Ini {
        let mut ini = Ini::default();
        let mut cur: Option<Section> = None;
        let mut text_count = 0usize;
        for (i, raw) in text.split('\n').enumerate() {
            let no = u32::try_from(i.saturating_add(1)).unwrap_or(u32::MAX);
            let line = raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}');
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                let inner = line.trim_start_matches('[');
                if let Some(end) = inner.find(']') {
                    if let Some(done) = cur.take() {
                        ini.sections.push(done);
                    }
                    let name = inner.get(..end).unwrap_or_default().trim().to_owned();
                    cur = Some(Section {
                        name,
                        line: no,
                        keys: Vec::new(),
                    });
                    continue;
                }
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                if !k.is_empty() {
                    let mut v = v.trim();
                    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
                        v = v.get(1..v.len().saturating_sub(1)).unwrap_or(v);
                    }
                    let sec = cur.get_or_insert_with(|| Section {
                        name: String::new(),
                        line: 0,
                        keys: Vec::new(),
                    });
                    if sec.keys.iter().any(|x| x.name.eq_ignore_ascii_case(k)) {
                        ini.diagnostics.push(codes::DP0002.diag(format!(
                            "line {no}: [{}] {k} repeats (the first value is used)",
                            sec.name
                        )));
                    }
                    sec.keys.push(Key {
                        name: k.to_owned(),
                        value: v.to_owned(),
                        line: no,
                    });
                    continue;
                }
            }
            text_count = text_count.saturating_add(1);
            if text_count <= TEXT_DIAGS_MAX {
                ini.diagnostics.push(codes::DP0001.diag(format!("line {no}")));
            }
            ini.text_lines.push((no, line.to_owned()));
        }
        if let Some(done) = cur.take() {
            ini.sections.push(done);
        }
        if text_count > TEXT_DIAGS_MAX {
            ini.diagnostics.push(codes::DP0001.diag(format!(
                "{} more lines kept as text",
                text_count.saturating_sub(TEXT_DIAGS_MAX)
            )));
        }
        ini
    }

    /// Every section, in file order.
    #[must_use]
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The first section named `name` (ASCII case-insensitive).
    #[must_use]
    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// The first value of `key` in the first section named `section`.
    #[must_use]
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.section(section).and_then(|s| s.get(key))
    }

    /// The first value of `key` in the first section named `section`, as [`Section::text`] gives it.
    #[must_use]
    pub fn text(&self, section: &str, key: &str) -> Option<String> {
        nonblank(self.get(section, key))
    }
}

/// Whether `head` (a file's first bytes) reads as an INI: text without NUL bytes (or UTF-16LE with a BOM) whose
/// first line that is not blank or a comment is a `[section]` header.
#[must_use]
pub fn looks_like_ini(head: &[u8]) -> bool {
    let utf16 = head.starts_with(&[0xFF, 0xFE]);
    if !utf16 && head.contains(&0) {
        return false;
    }
    let (text, _) = decode_text(head);
    text.split('\n')
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}'))
        .find(|l| !l.is_empty() && !l.starts_with(';') && !l.starts_with('#'))
        .is_some_and(|l| l.starts_with('[') && l.contains(']'))
}

#[cfg(test)]
mod tests {
    use super::{Ini, IniEncoding, looks_like_ini};

    #[test]
    fn lenient_windows_semantics() {
        let t = "; comment\r\nstray=1\r\n[ProductInfo]\r\nProductType = XX-00 \r\nPpmId=g\r\nppmid=h\r\n\
                 [[Modes]\r\nDefault=Test\r\n<<<<<<< Y:\\release\r\n9Modes]\r\nValue=a;b\r\nQ=\"quoted\"\r\n\
                 [productinfo]\r\nPpmId=z\r\n";
        let ini = Ini::parse(t.as_bytes());
        assert_eq!(ini.encoding, Some(IniEncoding::Cp1252));
        assert_eq!(ini.get("PRODUCTINFO", "producttype"), Some("XX-00"));
        // the first value and the first section win
        assert_eq!(ini.get("ProductInfo", "PpmId"), Some("g"));
        assert_eq!(ini.get("Modes", "Default"), Some("Test"));
        assert_eq!(ini.get("Modes", "Value"), Some("a;b"));
        assert_eq!(ini.get("Modes", "Q"), Some("quoted"));
        assert_eq!(ini.get("", "stray"), Some("1"));
        assert_eq!(ini.text_lines.len(), 2);
        assert!(
            ini.diagnostics
                .iter()
                .any(|d| d.code == ngfxe_fw_core::diag::codes::DP0002.code)
        );
        assert!(
            ini.diagnostics
                .iter()
                .any(|d| d.code == ngfxe_fw_core::diag::codes::DP0001.code)
        );
        assert_eq!(ini.sections().len(), 4);
    }

    #[test]
    fn text_is_trimmed_and_never_blank() {
        let ini = Ini::parse(b"[a]\nk = \" v \"\nblank=\nq=\"\"\n");
        assert_eq!(ini.text("A", "k").as_deref(), Some("v"));
        assert_eq!(ini.text("a", "blank"), None);
        assert_eq!(ini.section("a").and_then(|s| s.text("q")), None);
        assert_eq!(ini.text("a", "absent"), None);
    }

    #[test]
    fn utf16_and_cp1252() {
        let mut b = alloc::vec![0xFF, 0xFE];
        for u in "[ProductInfo]\r\nDescription=\u{e9}t\u{e9}\r\n".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        let ini = Ini::parse(&b);
        assert_eq!(ini.encoding, Some(IniEncoding::Utf16Le));
        assert_eq!(ini.get("productinfo", "description"), Some("\u{e9}t\u{e9}"));
        assert!(looks_like_ini(&b));
        let ini = Ini::parse(b"[a]\nk=\x80\xe9\n");
        assert_eq!(ini.get("a", "k"), Some("\u{20ac}\u{e9}"));
        assert!(looks_like_ini(b"; x\r\n\r\n[a]\r\n"));
        assert!(!looks_like_ini(b"k=v\n[a]\n"));
        assert!(!looks_like_ini(b"[a]\0"));
    }
}
