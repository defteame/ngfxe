// SPDX-License-Identifier: MPL-2.0

//! Attribute lists: a JAR's manifest (the JAR File Specification's main section: `Name: value` lines, a line that
//! starts with one space continuing the one before) and a MIDlet suite's JAD (MIDP 1.0 §2.6.1: `Name: value` lines,
//! no continuation) — both UTF-8, both read with their sizes bounded ([`MAX_TEXT`], [`MAX_ATTRIBUTES`]).
//!
//! Names are case-sensitive (MIDP 1.0 §2.6.1). A name repeated keeps its first value. A line with no colon is refused.
//! A manifest's main section ends at its first empty line; the per-entry sections after it are not read.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// The largest text read, in bytes.
pub const MAX_TEXT: usize = 64 * 1024;
/// The most attributes kept.
pub const MAX_ATTRIBUTES: usize = 512;

/// Which grammar a text follows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Grammar {
    /// A JAR manifest's main section (continuation lines).
    Manifest,
    /// A JAD (no continuation lines).
    Jad,
}

/// Why an attribute list was refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AttrError {
    /// Larger than [`MAX_TEXT`].
    TooLarge(usize),
    /// Not UTF-8.
    NotUtf8,
    /// More than [`MAX_ATTRIBUTES`] attributes.
    TooMany,
    /// A line that is not `Name: value` (its number, from 1).
    BadLine(usize),
    /// A continuation line with nothing to continue.
    StrayContinuation(usize),
}

impl fmt::Display for AttrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AttrError::TooLarge(n) => write!(f, "{n} bytes, more than an attribute list holds ({MAX_TEXT})"),
            AttrError::NotUtf8 => f.write_str("not UTF-8 text"),
            AttrError::TooMany => write!(f, "more than {MAX_ATTRIBUTES} attributes"),
            AttrError::BadLine(n) => write!(f, "line {n} is not \"Name: value\""),
            AttrError::StrayContinuation(n) => write!(f, "line {n} continues nothing"),
        }
    }
}

impl core::error::Error for AttrError {}

/// Attributes in the order they came.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Attributes {
    list: Vec<(String, String)>,
}

/// Whether `name` is an attribute name: letters, digits, `-` and `_`, starting with a letter or digit.
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Attributes {
    /// Parses `text` with `grammar`.
    ///
    /// # Errors
    ///
    /// An [`AttrError`]: too large, not UTF-8, too many attributes, a line that is not an attribute.
    pub fn parse(text: &[u8], grammar: Grammar) -> Result<Attributes, AttrError> {
        if text.len() > MAX_TEXT {
            return Err(AttrError::TooLarge(text.len()));
        }
        let text = core::str::from_utf8(text).map_err(|_| AttrError::NotUtf8)?;
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut out = Attributes::default();
        // lines split at CR LF, LF or CR
        let mut lines: Vec<&str> = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            match rest.split_once(['\r', '\n']) {
                Some((line, after)) => {
                    lines.push(line);
                    let cr = rest.as_bytes().get(line.len()) == Some(&b'\r');
                    rest = after.strip_prefix('\n').filter(|_| cr).unwrap_or(after);
                }
                None => {
                    lines.push(rest);
                    rest = "";
                }
            }
        }
        let mut current: Option<(String, String)> = None;
        for (line, no) in lines.into_iter().zip(1..) {
            if grammar == Grammar::Manifest
                && let Some(more) = line.strip_prefix(' ')
            {
                let Some((_, v)) = current.as_mut() else {
                    return Err(AttrError::StrayContinuation(no));
                };
                v.push_str(more);
                continue;
            }
            if let Some(done) = current.take() {
                out.push(done)?;
            }
            if line.trim().is_empty() {
                if grammar == Grammar::Manifest && !out.list.is_empty() {
                    break; // the main section ends
                }
                continue;
            }
            let Some((name, value)) = line.split_once(':') else {
                return Err(AttrError::BadLine(no));
            };
            let name = name.trim();
            if !valid_name(name) {
                return Err(AttrError::BadLine(no));
            }
            let value = value.trim_start_matches([' ', '\t']);
            current = Some((String::from(name), String::from(value)));
        }
        if let Some(done) = current.take() {
            out.push(done)?;
        }
        for (_, v) in &mut out.list {
            let t = v.trim_end_matches([' ', '\t']).len();
            v.truncate(t);
        }
        Ok(out)
    }

    fn push(&mut self, (name, value): (String, String)) -> Result<(), AttrError> {
        if self.list.iter().any(|(n, _)| *n == name) {
            return Ok(()); // the first value stays
        }
        if self.list.len() >= MAX_ATTRIBUTES {
            return Err(AttrError::TooMany);
        }
        self.list.push((name, value));
        Ok(())
    }

    /// The value of `name`, exactly as named.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.list.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// Every attribute, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.list.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }

    /// How many attributes.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Adds `name: value` at the end (a JAD being made).
    pub fn set(&mut self, name: &str, value: &str) {
        match self.list.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => {
                v.clear();
                v.push_str(value);
            }
            None => self.list.push((String::from(name), String::from(value))),
        }
    }

    /// The list as a JAD: `Name: value` lines ending in CR LF.
    pub fn to_jad(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (n, v) in &self.list {
            out.extend_from_slice(n.as_bytes());
            out.extend_from_slice(b": ");
            out.extend_from_slice(v.as_bytes());
            out.extend_from_slice(b"\r\n");
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_s_main_section_with_continuations() {
        let m =
            b"Manifest-Version: 1.0\r\nMIDlet-Name: A long\r\n  name\r\nMIDlet-1: A, /i.png, a.B\r\n\r\nName: x\r\n";
        let a = Attributes::parse(m, Grammar::Manifest).unwrap();
        assert_eq!(a.get("MIDlet-Name"), Some("A long name"));
        assert_eq!(a.get("MIDlet-1"), Some("A, /i.png, a.B"));
        assert_eq!(a.get("Name"), None); // a per-entry section
        assert_eq!(a.get("midlet-name"), None); // names are case-sensitive
    }

    #[test]
    fn a_jad_and_its_refusals() {
        let j = b"\xEF\xBB\xBFMIDlet-Name: G\nMIDlet-Jar-Size: 10  \r\nMIDlet-Name: H\n";
        let a = Attributes::parse(j, Grammar::Jad).unwrap();
        assert_eq!(a.get("MIDlet-Name"), Some("G"));
        assert_eq!(a.get("MIDlet-Jar-Size"), Some("10"));
        assert_eq!(
            Attributes::parse(b"no colon\n", Grammar::Jad),
            Err(AttrError::BadLine(1))
        );
        assert_eq!(
            Attributes::parse(b" x\n", Grammar::Manifest),
            Err(AttrError::StrayContinuation(1))
        );
        assert_eq!(Attributes::parse(b"\xFF", Grammar::Jad), Err(AttrError::NotUtf8));
        let mut a = Attributes::default();
        a.set("MIDlet-Name", "G");
        a.set("MIDlet-Jar-Size", "12");
        a.set("MIDlet-Name", "H");
        assert_eq!(a.to_jad(), b"MIDlet-Name: H\r\nMIDlet-Jar-Size: 12\r\n");
    }
}
