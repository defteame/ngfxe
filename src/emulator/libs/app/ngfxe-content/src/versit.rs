// SPDX-License-Identifier: MPL-2.0

//! vCard (2.1 and 3.0) and vCalendar (1.0): recognised by their `BEGIN` lines and read far enough to check the object
//! is whole and to take what a phonebook write needs — the name and the telephone numbers (the versit consortium's
//! vCard 2.1 §2, vCalendar 1.0 §2; RFC 2426 for 3.0; read for facts). The phone's own reader takes the rest when the
//! object goes to its inbox: it is sent as it came.
//!
//! Lines are unfolded (a line starting with a space or a tab continues the one before, RFC 2425 §5.8.1; vCard 2.1's
//! folding is the same whitespace rule); property names and `BEGIN`/`END` values compare without case; parameters
//! (`TEL;CELL;TYPE=…`) are kept as written. Quoted-printable values are decoded for the name and the numbers only.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// The largest object read, in bytes.
pub const MAX_OBJECT: usize = 64 * 1024;

/// Why a vCard or vCalendar was refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum VersitError {
    /// Larger than [`MAX_OBJECT`].
    TooLarge(usize),
    /// Not UTF-8 text.
    NotText,
    /// No `BEGIN`, or no `END` matching it.
    Unbalanced(&'static str),
    /// A `VERSION` this reader does not take.
    Version(String),
    /// A calendar with no event or to-do.
    Empty,
}

impl fmt::Display for VersitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VersitError::TooLarge(n) => write!(f, "{n} bytes, more than a card or a calendar entry holds"),
            VersitError::NotText => f.write_str("not UTF-8 text"),
            VersitError::Unbalanced(w) => write!(f, "{w} does not begin and end"),
            VersitError::Version(v) => write!(f, "version {v:?}, which the phones do not read"),
            VersitError::Empty => f.write_str("a calendar with no event and no to-do"),
        }
    }
}

impl core::error::Error for VersitError {}

/// One property line, unfolded: its name (upper case), its parameters as written, its value.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Property {
    /// The name, upper case (`TEL`).
    pub name: String,
    /// The parameters after the name, as written (`CELL`, `TYPE=HOME`).
    pub params: Vec<String>,
    /// The value, as written.
    pub value: String,
}

/// The unfolded property lines of `text`.
fn properties(text: &str) -> Vec<Property> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push_str(&line[1..]);
            }
            continue;
        }
        // quoted-printable soft line breaks (vCard 2.1): a value ending in '=' continues on the next line
        if let Some(last) = lines.last_mut()
            && last.ends_with('=')
            && last.to_ascii_uppercase().contains("QUOTED-PRINTABLE")
        {
            last.pop();
            last.push_str(line);
            continue;
        }
        lines.push(String::from(line));
    }
    let mut out = Vec::new();
    for l in lines {
        let Some(colon) = l.find(':') else { continue };
        let (head, value) = (&l[..colon], &l[colon + 1..]);
        let mut parts = head.split(';');
        let name = parts.next().unwrap_or("");
        // a group prefix (`item1.TEL`) is dropped
        let name = name.rsplit('.').next().unwrap_or(name);
        out.push(Property {
            name: name.trim().to_ascii_uppercase(),
            params: parts.map(|p| String::from(p.trim())).collect(),
            value: String::from(value),
        });
    }
    out
}

/// A quoted-printable value decoded (only `=XX` escapes; bytes that do not form UTF-8 are replaced).
fn unquote(value: &str) -> String {
    let b = value.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' && i + 2 < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn text(b: &[u8]) -> Result<&str, VersitError> {
    if b.len() > MAX_OBJECT {
        return Err(VersitError::TooLarge(b.len()));
    }
    let t = core::str::from_utf8(b).map_err(|_| VersitError::NotText)?;
    Ok(t.strip_prefix('\u{FEFF}').unwrap_or(t))
}

fn is_begin(b: &[u8], what: &str) -> bool {
    let mut s = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    while let Some((&c, rest)) = s.split_first() {
        if !c.is_ascii_whitespace() {
            break;
        }
        s = rest;
    }
    let n = 6 + what.len();
    s.len() >= n && s[..6].eq_ignore_ascii_case(b"BEGIN:") && s[6..n].eq_ignore_ascii_case(what.as_bytes())
}

/// Whether `b` starts as a vCard.
pub fn is_vcard(b: &[u8]) -> bool {
    is_begin(b, "VCARD")
}

/// Whether `b` starts as a vCalendar.
pub fn is_vcalendar(b: &[u8]) -> bool {
    is_begin(b, "VCALENDAR")
}

/// A vCard, read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VCard {
    /// Its version (`2.1`, `3.0`).
    pub version: String,
    /// The name to file it under: `FN`, else `N`'s given and family names.
    pub name: String,
    /// Its telephone numbers, with their parameters.
    pub numbers: Vec<(Vec<String>, String)>,
    /// Every property.
    pub properties: Vec<Property>,
}

/// Reads one vCard (the first, when there are several).
///
/// # Errors
///
/// [`VersitError`]: too large, not text, not begun and ended, a version other than 2.1 or 3.0.
pub fn vcard(b: &[u8]) -> Result<VCard, VersitError> {
    let t = text(b)?;
    let props = properties(t);
    let begin = props
        .iter()
        .position(|p| p.name == "BEGIN" && p.value.trim().eq_ignore_ascii_case("VCARD"))
        .ok_or(VersitError::Unbalanced("the vCard"))?;
    let end = props[begin..]
        .iter()
        .position(|p| p.name == "END" && p.value.trim().eq_ignore_ascii_case("VCARD"))
        .ok_or(VersitError::Unbalanced("the vCard"))?
        + begin;
    let body = &props[begin + 1..end];
    let version = body
        .iter()
        .find(|p| p.name == "VERSION")
        .map(|p| String::from(p.value.trim()))
        .unwrap_or_default();
    if version != "2.1" && version != "3.0" {
        return Err(VersitError::Version(version));
    }
    let value = |p: &Property| {
        if p.params
            .iter()
            .any(|x| x.eq_ignore_ascii_case("QUOTED-PRINTABLE") || x.eq_ignore_ascii_case("ENCODING=QUOTED-PRINTABLE"))
        {
            unquote(&p.value)
        } else {
            p.value.clone()
        }
    };
    let name = match body.iter().find(|p| p.name == "FN") {
        Some(p) if !value(p).trim().is_empty() => String::from(value(p).trim()),
        _ => body
            .iter()
            .find(|p| p.name == "N")
            .map(|p| {
                let v = value(p);
                let f: Vec<&str> = v.split(';').collect();
                let given = f.get(1).map_or("", |s| s.trim());
                let family = f.first().map_or("", |s| s.trim());
                let mut n = String::from(given);
                if !family.is_empty() {
                    if !n.is_empty() {
                        n.push(' ');
                    }
                    n.push_str(family);
                }
                n
            })
            .unwrap_or_default(),
    };
    let numbers = body
        .iter()
        .filter(|p| p.name == "TEL")
        .map(|p| (p.params.clone(), String::from(value(p).trim())))
        .filter(|(_, n)| !n.is_empty())
        .collect();
    Ok(VCard {
        version,
        name,
        numbers,
        properties: body.to_vec(),
    })
}

/// A vCalendar, read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VCalendar {
    /// Its events.
    pub events: usize,
    /// Its to-dos.
    pub todos: usize,
    /// The first entry's summary.
    pub summary: String,
}

/// Reads a vCalendar 1.0: begun and ended, holding at least one event or to-do.
///
/// # Errors
///
/// [`VersitError`]: too large, not text, unbalanced, a version other than 1.0, empty.
pub fn vcalendar(b: &[u8]) -> Result<VCalendar, VersitError> {
    let t = text(b)?;
    let props = properties(t);
    let mut depth: Vec<String> = Vec::new();
    let (mut events, mut todos) = (0, 0);
    let mut summary = String::new();
    let mut version = String::new();
    for p in &props {
        match p.name.as_str() {
            "BEGIN" => depth.push(p.value.trim().to_ascii_uppercase()),
            "END" => {
                let v = p.value.trim().to_ascii_uppercase();
                if depth.pop().as_deref() != Some(v.as_str()) {
                    return Err(VersitError::Unbalanced("the vCalendar"));
                }
                match v.as_str() {
                    "VEVENT" => events += 1,
                    "VTODO" => todos += 1,
                    _ => {}
                }
            }
            "VERSION" if depth.len() == 1 => version = String::from(p.value.trim()),
            "SUMMARY" if summary.is_empty() => summary = String::from(p.value.trim()),
            _ => {}
        }
    }
    if !depth.is_empty() || props.first().is_none_or(|p| p.name != "BEGIN") {
        return Err(VersitError::Unbalanced("the vCalendar"));
    }
    if version != "1.0" {
        return Err(VersitError::Version(version));
    }
    if events + todos == 0 {
        return Err(VersitError::Empty);
    }
    Ok(VCalendar { events, todos, summary })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vcard_s_name_and_numbers() {
        let c = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nTEL;CELL:+15550099\r\nTEL;HOME:\r\n +15550100\r\nEND:VCARD\r\n";
        assert!(is_vcard(c));
        let v = vcard(c).unwrap();
        assert_eq!(v.name, "Iris Tester");
        assert_eq!(v.numbers.len(), 2);
        assert_eq!(v.numbers[1].1, "+15550100");
        let q = b"begin:vcard\nversion:2.1\nFN;ENCODING=QUOTED-PRINTABLE:J=C3=B6rg\nend:vcard\n";
        assert_eq!(vcard(q).unwrap().name, "J\u{f6}rg");
        assert!(matches!(
            vcard(b"BEGIN:VCARD\nVERSION:4.0\nEND:VCARD\n"),
            Err(VersitError::Version(_))
        ));
        assert!(matches!(
            vcard(b"BEGIN:VCARD\nVERSION:2.1\n"),
            Err(VersitError::Unbalanced(_))
        ));
    }

    #[test]
    fn a_vcalendar_s_entries() {
        let c = b"BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:x\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        assert!(is_vcalendar(c));
        let v = vcalendar(c).unwrap();
        assert_eq!((v.events, v.todos, v.summary.as_str()), (1, 0, "x"));
        assert_eq!(
            vcalendar(b"BEGIN:VCALENDAR\nVERSION:1.0\nEND:VCALENDAR\n"),
            Err(VersitError::Empty)
        );
        assert!(vcalendar(b"BEGIN:VCALENDAR\nVERSION:1.0\nBEGIN:VEVENT\nEND:VCALENDAR\n").is_err());
    }
}
