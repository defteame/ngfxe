// SPDX-License-Identifier: MPL-2.0

//! VFS paths: the grammar, parsing and canonical rendering.
//!
//! ```text
//! vfs-path = root [ "/" inner ] *( descent [ inner ] )
//! descent  = "!" [ "[" format-id "]" ] "/"          ; "!/" = chosen interpretation, "![id]/" = forced
//! segment  = entry-seg [ ";" dup-index ] / "@" view-name [ ":" view-arg ]
//! ```
//!
//! Escapes: `!!` a literal `!`; `%2F` a `/` in a name; `%25` a `%`; `%3B` a `;`; `%40` a name's leading `@`; `%XX` any
//! raw byte without a faithful display form and every C0 control or DEL. A segment renders from the name's display form
//! when that round-trips to its raw bytes, else from the raw bytes; `.` and `..` components render escaped (`%2E`), so
//! they never climb. `render(parse(p)) == p` for every canonical path.

use std::fmt;

use ngfxe_bytes::hex::digit;
use ngfxe_fw_core::entry::Name;

/// A canonical VFS path: what persists and crosses workers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodePath(String);

impl NodePath {
    /// The path text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn new(s: String) -> Self {
        NodePath(s)
    }
}

impl fmt::Display for NodePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One path token after the root part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// `!/`, or `![id]/` when the interpretation is forced.
    Descent(Option<String>),
    /// An entry: its bytes with the escapes decoded, and its duplicate index (1 without `;n`).
    Entry {
        /// The name's bytes.
        raw: Vec<u8>,
        /// The `;n` index, 1 when absent.
        dup: u32,
    },
    /// A view: `@name[:arg]`.
    View {
        /// The view name.
        name: String,
        /// Its argument.
        arg: Option<String>,
    },
}

/// Why a path does not parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathError {
    /// Byte offset in the path.
    pub at: usize,
    /// What is wrong (public).
    pub what: &'static str,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "path: {} at byte {}", self.what, self.at)
    }
}

impl std::error::Error for PathError {}

/// A path split at its first descent: the head (the escaped host part; the grammar also lets inner segments follow a
/// root that is a directory) and the tokens from the first descent on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitPath {
    /// Everything before the first descent.
    pub head: String,
    /// The tokens from the first descent on.
    pub tokens: Vec<Token>,
}

fn is_view_name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Decodes the escapes of a segment's text (`%XX`, `!!`).
fn unescape(text: &str, base: usize) -> Result<Vec<u8>, PathError> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b.get(i) {
            Some(b'%') => {
                let v = b
                    .get(i.saturating_add(1))
                    .copied()
                    .and_then(digit)
                    .zip(b.get(i.saturating_add(2)).copied().and_then(digit))
                    .map(|(h, l)| h << 4 | l)
                    .ok_or(PathError {
                        at: base.saturating_add(i),
                        what: "`%` without two hex digits",
                    })?;
                out.push(v);
                i = i.saturating_add(3);
            }
            Some(b'!') => {
                if b.get(i.saturating_add(1)) != Some(&b'!') {
                    return Err(PathError {
                        at: base.saturating_add(i),
                        what: "a single `!` inside a segment",
                    });
                }
                out.push(b'!');
                i = i.saturating_add(2);
            }
            Some(&c) => {
                out.push(c);
                i = i.saturating_add(1);
            }
            None => break,
        }
    }
    Ok(out)
}

/// Parses one segment's text (escapes still in it).
///
/// # Errors
/// [`PathError`] for an empty segment, a bad escape, a bad view name or a bad duplicate index.
pub fn parse_segment(text: &str, base: usize) -> Result<Token, PathError> {
    if text.is_empty() {
        return Err(PathError {
            at: base,
            what: "an empty segment",
        });
    }
    if let Some(view) = text.strip_prefix('@') {
        let (name, arg) = match view.split_once(':') {
            Some((n, a)) => (n, Some(a)),
            None => (view, None),
        };
        if !is_view_name(name) {
            return Err(PathError {
                at: base,
                what: "a view name is 1*(ALPHA / DIGIT / \"-\")",
            });
        }
        let arg = match arg {
            Some("") => {
                return Err(PathError {
                    at: base,
                    what: "an empty view argument",
                });
            }
            Some(a) => Some(
                String::from_utf8_lossy(&unescape(a, base.saturating_add(name.len()).saturating_add(2))?).into_owned(),
            ),
            None => None,
        };
        return Ok(Token::View {
            name: name.to_owned(),
            arg,
        });
    }
    let (body, dup) = match text.rsplit_once(';') {
        Some((body, n)) => {
            let ok = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0') && n != "1";
            let dup = n.parse::<u32>().ok().filter(|_| ok).ok_or(PathError {
                at: base.saturating_add(body.len()),
                what: "a duplicate index is 2, 3, … without leading zeros",
            })?;
            (body, dup)
        }
        None => (text, 1),
    };
    if body.is_empty() {
        return Err(PathError {
            at: base,
            what: "an empty entry name",
        });
    }
    Ok(Token::Entry {
        raw: unescape(body, base)?,
        dup,
    })
}

/// Splits `path` into its head and the tokens from its first descent on.
///
/// # Errors
/// [`PathError`] for a malformed descent, an empty segment, two descents in a row or a bad escape.
pub fn split(path: &str) -> Result<SplitPath, PathError> {
    let b = path.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if path.get(i..).is_some_and(|r| r.starts_with("!!")) {
            i = i.saturating_add(2);
        } else if b.get(i) == Some(&b'!') {
            break;
        } else {
            i = i.saturating_add(1);
        }
    }
    let head = path.get(..i).unwrap_or_default().to_owned();
    let mut tokens = Vec::new();
    while i < b.len() {
        // at a single `!`: a descent
        let start = i;
        i = i.saturating_add(1);
        let forced = if b.get(i) == Some(&b'[') {
            let close = path.get(i..).and_then(|r| r.find(']')).ok_or(PathError {
                at: i,
                what: "`![` without `]`",
            })?;
            let id = path
                .get(i.saturating_add(1)..i.saturating_add(close))
                .unwrap_or_default();
            if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-') {
                return Err(PathError {
                    at: i,
                    what: "a forced format id is 1*(ALPHA / DIGIT / \".\" / \"-\")",
                });
            }
            i = i.saturating_add(close).saturating_add(1);
            Some(id.to_owned())
        } else {
            None
        };
        if b.get(i) != Some(&b'/') {
            return Err(PathError {
                at: i,
                what: "a descent is `!/` or `![id]/`",
            });
        }
        i = i.saturating_add(1);
        tokens.push(Token::Descent(forced));
        let single_bang = |i: usize| b.get(i) == Some(&b'!') && b.get(i.saturating_add(1)) != Some(&b'!');
        if i >= b.len() {
            break; // a trailing descent: the interpretation itself
        }
        if single_bang(i) {
            return Err(PathError {
                at: start,
                what: "two descents in a row",
            });
        }
        // the inner segments up to the next single `!`
        let mut seg_start = i;
        loop {
            let at_end = i >= b.len();
            if at_end || single_bang(i) || b.get(i) == Some(&b'/') {
                let text = path.get(seg_start..i).unwrap_or_default();
                tokens.push(parse_segment(text, seg_start)?);
                if at_end || single_bang(i) {
                    break;
                }
                i = i.saturating_add(1);
                seg_start = i;
            } else if b.get(i) == Some(&b'!') {
                i = i.saturating_add(2); // `!!`
            } else {
                i = i.saturating_add(1);
            }
        }
    }
    Ok(SplitPath { head, tokens })
}

/// Parses the inner segments of a head remainder (`a/b;2/@is`).
///
/// # Errors
/// [`PathError`] as [`parse_segment`].
pub fn parse_inner(s: &str) -> Result<Vec<Token>, PathError> {
    let mut out = Vec::new();
    let mut base = 0usize;
    for seg in s.split('/') {
        out.push(parse_segment(seg, base)?);
        base = base.saturating_add(seg.len()).saturating_add(1);
    }
    Ok(out)
}

fn push_escaped_byte(out: &mut String, b: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    out.push('%');
    out.push(char::from(HEX.get(usize::from(b >> 4)).copied().unwrap_or(b'0')));
    out.push(char::from(HEX.get(usize::from(b & 15)).copied().unwrap_or(b'0')));
}

fn push_escaped_char(out: &mut String, c: char, first: bool, leading_at: bool) {
    match c {
        '!' => out.push_str("!!"),
        '/' | '%' | ';' => push_escaped_byte(out, c as u8),
        '@' if first && leading_at => push_escaped_byte(out, b'@'),
        c if c.is_control() => {
            let mut buf = [0u8; 4];
            for &b in c.encode_utf8(&mut buf).as_bytes() {
                push_escaped_byte(out, b);
            }
        }
        c => out.push(c),
    }
}

/// The host part of a root, escaped (`!` → `!!`).
#[must_use]
pub fn escape_host(host: &str) -> String {
    host.replace('!', "!!")
}

/// The canonical text of an entry segment, with `;n` for duplicates.
#[must_use]
pub fn render_entry(name: &Name, dup: u32) -> String {
    let mut out = String::new();
    if name.display() == "." || name.display() == ".." {
        for _ in 0..name.display().len() {
            push_escaped_byte(&mut out, b'.');
        }
    } else if name.round_trips() && !name.display().is_empty() {
        for (i, c) in name.display().chars().enumerate() {
            push_escaped_char(&mut out, c, i == 0, true);
        }
    } else {
        for (i, &b) in name.raw().iter().enumerate() {
            match b {
                b'!' => out.push_str("!!"),
                b'@' if i == 0 => push_escaped_byte(&mut out, b),
                0x20..=0x7E if !matches!(b, b'/' | b'%' | b';') => out.push(char::from(b)),
                _ => push_escaped_byte(&mut out, b),
            }
        }
    }
    if dup >= 2 {
        out.push(';');
        out.push_str(&dup.to_string());
    }
    out
}

/// The canonical text of a view segment.
#[must_use]
pub fn render_view(name: &str, arg: Option<&str>) -> String {
    let mut out = String::from("@");
    out.push_str(name);
    if let Some(a) = arg {
        out.push(':');
        for c in a.chars() {
            push_escaped_char(&mut out, c, false, false);
        }
    }
    out
}

/// The canonical text of a descent.
#[must_use]
pub fn render_descent(forced: Option<&str>) -> String {
    forced.map_or_else(|| "!/".to_owned(), |id| format!("![{id}]/"))
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_core::entry::{Name, NameEnc};

    use super::{PathError, Token, escape_host, parse_segment, render_entry, render_view, split};

    fn entry(s: &str, dup: u32) -> Token {
        Token::Entry {
            raw: s.as_bytes().to_vec(),
            dup,
        }
    }

    #[test]
    fn a_full_path_splits_into_head_and_tokens() {
        let p = split("C:/pkgs/a!!b.exe!/@overlay!/Disk1/@is/x%2Fy;2![archive.7z]/z").unwrap();
        assert_eq!(p.head, "C:/pkgs/a!!b.exe");
        assert_eq!(
            p.tokens,
            vec![
                Token::Descent(None),
                Token::View {
                    name: "overlay".into(),
                    arg: None
                },
                Token::Descent(None),
                entry("Disk1", 1),
                Token::View {
                    name: "is".into(),
                    arg: None
                },
                entry("x/y", 2),
                Token::Descent(Some("archive.7z".into())),
                entry("z", 1),
            ]
        );
        assert_eq!(split("f.zip!/").unwrap().tokens, vec![Token::Descent(None)]);
        assert!(split("f.zip!/!/x").is_err(), "two descents in a row");
        assert!(split("f.zip!/a//b").is_err(), "an empty segment");
        assert!(split("f.zip!x").is_err());
        assert!(split("f.zip![]/x").is_err());
    }

    #[test]
    fn segments_decode_their_escapes() {
        assert_eq!(parse_segment("%40at!!bang%3Bx", 0).unwrap(), entry("@at!bang;x", 1));
        assert_eq!(parse_segment("a;10", 0).unwrap(), entry("a", 10));
        for bad in ["a;1", "a;02", "a;", ";2", "%4", "a!b", ""] {
            assert!(parse_segment(bad, 0).is_err(), "{bad}");
        }
        assert_eq!(
            parse_segment("@flash:cpu", 0).unwrap(),
            Token::View {
                name: "flash".into(),
                arg: Some("cpu".into())
            }
        );
        assert!(matches!(parse_segment("@fl ash", 0), Err(PathError { .. })));
    }

    #[test]
    fn rendering_is_canonical_and_round_trips() {
        assert_eq!(render_entry(&Name::utf8("a/b;c%d!e"), 1), "a%2Fb%3Bc%25d!!e");
        assert_eq!(render_entry(&Name::utf8("@x"), 3), "%40x;3");
        assert_eq!(render_entry(&Name::utf8(".."), 1), "%2E%2E");
        assert_eq!(render_entry(&Name::utf8("tab\there"), 1), "tab%09here");
        // a cp1252 name renders from its display form; an undecodable byte from raw
        assert_eq!(
            render_entry(&Name::decode(&[0x41, 0xE9], NameEnc::Cp1252), 1),
            "A\u{e9}"
        );
        assert_eq!(render_entry(&Name::decode(&[0x41, 0x81], NameEnc::Cp1252), 1), "A%81");
        assert_eq!(render_view("flash", Some("cpu")), "@flash:cpu");
        assert_eq!(escape_host("C:/a!b"), "C:/a!!b");
        for name in [
            "plain.txt",
            "a b",
            "x%y",
            "@lead",
            "semi;colon",
            "bang!",
            "é-ü",
            ".",
            "a.b.",
        ] {
            let n = Name::utf8(name);
            for dup in [1, 2, 11] {
                let text = render_entry(&n, dup);
                let tok = parse_segment(&text, 0).unwrap();
                let want_raw = if name == "." || name == ".." {
                    name.as_bytes().to_vec()
                } else {
                    n.raw().to_vec()
                };
                assert_eq!(tok, Token::Entry { raw: want_raw, dup }, "{name}");
            }
        }
    }
}
