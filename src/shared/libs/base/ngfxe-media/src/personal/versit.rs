// SPDX-License-Identifier: MPL-2.0

//! The property lines vCard (2.1 and 3.0) and vCalendar (1.0) are made of (the versit consortium's vCard 2.1 §2 and
//! vCalendar 1.0 §2; RFC 2425 §5.8 and RFC 2426 for 3.0; read for facts).
//!
//! Lines are unfolded (a line starting with a space or a tab continues the one before, RFC 2425 §5.8.1; vCard 2.1's
//! folding is the same whitespace rule), and a quoted-printable one continues where it ends in `=`. Property names and
//! what parameters say compare without case; parameters (`TEL;CELL;TYPE=…`) are kept as written.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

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

impl Property {
    /// Whether a parameter says `word`: by itself as in vCard 2.1 (`CELL`, `QUOTED-PRINTABLE`), or in a list with its
    /// name as in 3.0 (`TYPE=home,voice`, `ENCODING=b`).
    #[must_use]
    pub fn says(&self, word: &str) -> bool {
        self.params
            .iter()
            .flat_map(|p| p.split_once('=').map_or(p.as_str(), |(_, v)| v).split(','))
            .any(|w| w.trim_matches('"').eq_ignore_ascii_case(word))
    }

    /// The value as the octets it stands for: base64 and quoted-printable read, any other as it is.
    #[must_use]
    pub fn octets(&self) -> Vec<u8> {
        if self.says("BASE64") || self.says("B") {
            ngfxe_bytes::base64::unbase64_forgiving(&self.value).unwrap_or_default()
        } else if self.says("QUOTED-PRINTABLE") {
            unquote(&self.value)
        } else {
            self.value.clone().into_bytes()
        }
    }

    /// The value as text, its escapes left as they are.
    #[must_use]
    pub fn text(&self) -> String {
        self.decoded(&self.value)
    }

    /// The value's parts, between its semicolons (`N`, `ADR`, `ORG`), without their escapes. `newer`: by vCard 3.0's
    /// rules, where a comma and an end of line are escaped too.
    #[must_use]
    pub fn parts(&self, newer: bool) -> Vec<String> {
        let mut parts = alloc::vec![String::new()];
        let mut escaped = false;
        for c in self.value.chars() {
            if c == ';' && !escaped {
                parts.push(String::new());
            } else if let Some(last) = parts.last_mut() {
                last.push(c);
            }
            escaped = c == '\\' && !escaped;
        }
        parts.iter().map(|p| plain(&self.decoded(p), newer)).collect()
    }

    /// The whole value without its escapes; `newer` as in [`Property::parts`].
    #[must_use]
    pub fn whole(&self, newer: bool) -> String {
        plain(&self.text(), newer)
    }

    /// This property of a card of 3.0 as 2.1 has it: what kind it is by itself (`TEL;CELL`), its value in UTF-8 and
    /// quoted-printable where it is more than one line of ASCII.
    #[must_use]
    pub fn older(&self) -> Property {
        let mut params: Vec<String> = Vec::new();
        for p in &self.params {
            let (what, says) = p.split_once('=').unwrap_or(("TYPE", p));
            if what.eq_ignore_ascii_case("TYPE") {
                let kinds = says.split(',').map(|k| k.trim_matches('"').to_ascii_uppercase());
                params.extend(kinds.filter(|k| !k.is_empty()));
            }
        }
        let value = if self.name == "VERSION" {
            String::from("2.1")
        } else if self.says("B") || self.says("BASE64") {
            params.push(String::from("ENCODING=BASE64"));
            self.value.clone()
        } else {
            let part = |t: &String| t.replace('\\', "\\\\").replace(';', "\\;");
            let parts: Vec<String> = self.parts(true).iter().map(part).collect();
            let text = parts.join(";").replace("\r\n", "\n").replace('\n', "\r\n");
            if plain_ascii(&text) {
                text
            } else {
                params.push(String::from("CHARSET=UTF-8"));
                params.push(String::from("ENCODING=QUOTED-PRINTABLE"));
                quote(&text)
            }
        };
        Property {
            name: self.name.clone(),
            params,
            value,
        }
    }

    /// Appends the property as a file of 2.1 has it, a value in quoted-printable or base64 in lines of 76 octets at
    /// most.
    pub fn put(&self, out: &mut String) {
        out.push_str(&self.name);
        for p in &self.params {
            out.push(';');
            out.push_str(p);
        }
        out.push(':');
        if self.says("BASE64") || self.says("B") {
            for line in self.value.as_bytes().chunks(72) {
                out.push_str("\r\n ");
                out.extend(line.iter().filter(|c| c.is_ascii_graphic()).map(|c| char::from(*c)));
            }
            out.push_str("\r\n"); // an empty line ends it
        } else if self.says("QUOTED-PRINTABLE") {
            let mut line = out
                .len()
                .saturating_sub(out.rfind('\n').map_or(0, |k| k.saturating_add(1)));
            let mut rest = self.value.as_str();
            while let Some(c) = rest.chars().next() {
                // an octet of three characters stays whole
                let n = if c == '=' { rest.len().min(3) } else { c.len_utf8() };
                let (some, more) = rest.split_at_checked(n).unwrap_or((rest, ""));
                if line.saturating_add(some.len()) > 75 {
                    out.push_str("=\r\n");
                    line = 0;
                }
                out.push_str(some);
                line = line.saturating_add(some.len());
                rest = more;
            }
        } else {
            out.push_str(&self.value);
        }
        out.push_str("\r\n");
    }

    /// `value`, all of this property's or a part of it, in its character set.
    fn decoded(&self, value: &str) -> String {
        if !self.says("QUOTED-PRINTABLE") {
            return String::from(value);
        }
        let b = unquote(value);
        if self.says("ISO-8859-1") {
            latin(&b)
        } else {
            readable(&b).into_owned()
        }
    }
}

/// A text without its escapes.
fn plain(text: &str, newer: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.clone().next() {
            // 2.1 has no escape for the backslash itself, and the phones write one [C:run: the 6600's 5.53.0]
            Some(e @ (';' | '\\')) => out.push(e),
            Some(',') if newer => out.push(','),
            Some('n' | 'N') if newer => out.push('\n'),
            _ => {
                out.push(c);
                continue;
            }
        }
        chars.next();
    }
    out
}

/// Octets as text in ISO 8859-1.
fn latin(b: &[u8]) -> String {
    b.iter().map(|c| char::from(*c)).collect()
}

/// Octets as text: UTF-8 where they are that, else ISO 8859-1, the older phones' other character set.
#[must_use]
pub fn readable(b: &[u8]) -> Cow<'_, str> {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    core::str::from_utf8(b).map_or_else(|_| Cow::Owned(latin(b)), Cow::Borrowed)
}

/// The unfolded property lines of `text`.
#[must_use]
pub fn properties(text: &str) -> Vec<Property> {
    let mut lines: Vec<String> = Vec::new();
    // what the last line's value is written in, as far as it says how it goes on
    let (mut quoted, mut base64) = (false, false);
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(last) = lines.last_mut() {
            // quoted-printable soft line breaks (vCard 2.1): a value ending in '=' continues on the next line
            if quoted && last.ends_with('=') {
                last.pop();
                last.push_str(line);
                continue;
            }
            // some writers leave base64's lines unindented; it has no colon, and every property has
            if line.starts_with([' ', '\t']) || base64 && !line.is_empty() && !line.contains(':') {
                last.push_str(line.strip_prefix([' ', '\t']).unwrap_or(line));
                continue;
            }
        }
        let head = line.split(':').next().unwrap_or("").to_ascii_uppercase();
        quoted = head.contains("QUOTED-PRINTABLE");
        base64 = head.contains("BASE64") || head.contains("ENCODING=B");
        lines.push(String::from(line));
    }
    let mut out = Vec::new();
    for l in lines {
        let Some((head, value)) = l.split_once(':') else {
            continue;
        };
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

/// Whether `text` is one line of ASCII.
fn plain_ascii(text: &str) -> bool {
    text.bytes().all(|c| c == b' ' || c.is_ascii_graphic())
}

/// `text` in UTF-8 as quoted-printable, in one line.
fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.bytes() {
        if c != b'=' && (c == b' ' || c.is_ascii_graphic()) {
            out.push(char::from(c));
        } else {
            out.push_str(&alloc::format!("={c:02X}"));
        }
    }
    out
}

/// A quoted-printable value's octets: each `=XX` is one, all else is as it is.
fn unquote(value: &str) -> Vec<u8> {
    let hex = |c: u8| char::from(c).to_digit(16);
    let mut out = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let [first, tail @ ..] = rest {
        rest = tail;
        if let (b'=', [h, l, after @ ..]) = (first, tail)
            && let (Some(h), Some(l)) = (hex(*h), hex(*l))
        {
            out.push((h << 4 | l) as u8);
            rest = after;
        } else {
            out.push(*first);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> Property {
        properties(line).remove(0)
    }

    #[test]
    fn a_line_is_a_name_its_parameters_and_a_value() {
        let p = one("item1.tel;CELL;type=\"home\",Voice:+1555:01");
        assert_eq!((p.name.as_str(), p.value.as_str()), ("TEL", "+1555:01"));
        assert!(p.says("cell") && p.says("HOME") && p.says("voice") && !p.says("WORK"));
        assert!(properties("no colon\r\n\r\n").is_empty());
    }

    #[test]
    fn long_lines_go_on_in_the_next() {
        assert_eq!(one("NOTE:one \r\n two\r\n\tthree").value, "one twothree");
        let q = one("NOTE;ENCODING=QUOTED-PRINTABLE:a=C3=\r\n=B6b=\r\n c");
        assert_eq!(q.text(), "a\u{f6}b c");
        // base64 with and without its indent, up to an empty line
        for sep in ["\r\n ", "\r\n"] {
            let all = alloc::format!("PHOTO;BASE64:QUJD{sep}REVG\r\n\r\nTEL:1");
            let all = properties(&all);
            assert_eq!(all[0].octets(), b"ABCDEF");
            assert_eq!(all[1].name, "TEL");
        }
    }

    #[test]
    fn character_sets() {
        assert_eq!(one("N;CHARSET=ISO-8859-1;QUOTED-PRINTABLE:J=F6rg").text(), "J\u{f6}rg");
        assert_eq!(one("N;QUOTED-PRINTABLE:J=F6rg").text(), "J\u{f6}rg");
        assert_eq!(one("N;CHARSET=UTF-8;QUOTED-PRINTABLE:=D0=9E").text(), "\u{41e}");
        assert_eq!(readable(b"\xEF\xBB\xBFx"), "x");
        // no escape at the end, and none that is no number
        assert_eq!(one("N;QUOTED-PRINTABLE:a=4").text(), "a=4");
        assert_eq!(one("N;QUOTED-PRINTABLE:a=zz").text(), "a=zz");
    }

    #[test]
    fn a_value_s_parts() {
        let older = one("ADR;QUOTED-PRINTABLE:;;A\\;b=3B=0D=0Ac;C:\\new,x");
        assert_eq!(older.parts(false), ["", "", "A;b;\r\nc", "C:\\new,x"]);
        let newer = one("ADR:a\\, b\\nc;d\\\\;e");
        assert_eq!(newer.parts(true), ["a, b\nc", "d\\", "e"]);
        assert_eq!(one("NOTE:x\\,y\\;").whole(true), "x,y;");
    }
}
