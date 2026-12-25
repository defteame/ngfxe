// SPDX-License-Identifier: MPL-2.0

//! vCard (2.1 and 3.0) and vCalendar (1.0): recognised by their `BEGIN` lines and read far enough to check the object
//! is whole and to take what a phonebook write needs — the name and the telephone numbers (the versit consortium's
//! vCard 2.1 §2, vCalendar 1.0 §2; RFC 2426 for 3.0; read for facts). The phone's own reader takes the rest when the
//! object goes to its inbox: it is sent as it came.
//!
//! The lines themselves are [`ngfxe_media::personal::versit`]'s. Quoted-printable values are decoded for the name and
//! the numbers only.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_media::personal::versit::{Property, properties};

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

fn text(b: &[u8]) -> Result<&str, VersitError> {
    if b.len() > MAX_OBJECT {
        return Err(VersitError::TooLarge(b.len()));
    }
    let t = core::str::from_utf8(b).map_err(|_| VersitError::NotText)?;
    Ok(t.strip_prefix('\u{FEFF}').unwrap_or(t))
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
    let value = Property::text;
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
        let v = vcalendar(c).unwrap();
        assert_eq!((v.events, v.todos, v.summary.as_str()), (1, 0, "x"));
        assert_eq!(
            vcalendar(b"BEGIN:VCALENDAR\nVERSION:1.0\nEND:VCALENDAR\n"),
            Err(VersitError::Empty)
        );
        assert!(vcalendar(b"BEGIN:VCALENDAR\nVERSION:1.0\nBEGIN:VEVENT\nEND:VCALENDAR\n").is_err());
    }
}
