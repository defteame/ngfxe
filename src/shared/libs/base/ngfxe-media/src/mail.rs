// SPDX-License-Identifier: MPL-2.0

//! Mail messages: RFC 5322's head and MIME's body (RFC 2045, 2046, 2047, 2183, 2231), as the operator's mail service
//! keeps them and the phones' mail programs read and write them.
//!
//! - [`write()`] makes a message of a [`Mail`]: one text, or a `multipart/mixed` of its parts. Every line ends in CRLF
//!   and is short enough for SMTP; text goes as it is where it is plain ASCII, else quoted-printable in ISO 8859-1
//!   where that holds it, else in UTF-8; anything else goes in Base64.
//! - [`entity`] takes a message's structure apart as places in its octets ([`Entity`]), which an IMAP server answers
//!   from; [`read()`] gives the [`Mail`] back, each part decoded and each text in UTF-8.
//! - [`fields`], [`field`] and [`addresses`] read a head.
//!
//! A reader takes any octets: what is no MIME is one text, a part deeper than [`DEPTH_MAX`] or past [`PARTS_MAX`] stays
//! undivided, and nothing panics.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::base64::{base64, unbase64};

pub use crate::mms::Part;

/// Parts a message is taken apart into, at most \[S\].
pub const PARTS_MAX: usize = 64;
/// How deep a part may lie in others, at most \[S\].
pub const DEPTH_MAX: usize = 8;
/// The octets of a Base64 line's worth of data: 76 letters (RFC 2045 §6.8).
const B64_LINE: usize = 57;
/// The longest line quoted-printable writes, its soft break included (RFC 2045 §6.7).
const QP_LINE: usize = 76;
/// The longest line sent as it is (RFC 5322 §2.1.1's 998 is the bound; 78 what a line should keep to).
const PLAIN_LINE: usize = 78;
/// The octets one encoded word holds: 45 make 60 letters, 72 with the charset and the marks, under RFC 2047 §2's 75.
const WORD: usize = 45;

/// A message as a person sees it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Mail {
    /// The sender: an address, or `Name <address>`.
    pub from: String,
    /// The recipients (`To`).
    pub to: Vec<String>,
    /// The copies' recipients (`Cc`).
    pub cc: Vec<String>,
    /// The subject.
    pub subject: String,
    /// The parts, in order: a text without a name is the message's own, the others go as attachments.
    pub parts: Vec<Part>,
}

/// A mailbox's address (RFC 5322 §3.4).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Address {
    /// The name beside it, decoded; empty where there is none.
    pub name: String,
    /// What stands before the `@`.
    pub mailbox: String,
    /// What stands after it; empty where there is no `@`.
    pub host: String,
}

impl Address {
    /// `mailbox@host`, or the mailbox alone.
    #[must_use]
    pub fn addr(&self) -> String {
        if self.host.is_empty() {
            self.mailbox.clone()
        } else {
            format!("{}@{}", self.mailbox, self.host)
        }
    }

    /// The address as a person reads it: `Name <address>`, or the address alone.
    fn shown(&self) -> String {
        if self.name.is_empty() {
            self.addr()
        } else {
            format!("{} <{}>", self.name, self.addr())
        }
    }

    /// An address of these words in the one form that reads the same after it was written: the name without quotes
    /// around it, no `@` at the address's end, no space beside the one that parts it, and in it neither a character of
    /// control nor one that means something between `<` and `>`. None where nothing is left.
    fn settled(name: &str, addr: &str) -> Option<Address> {
        let mut name = one_line(name).trim().to_owned();
        while let Some(inner) = unquoted(&name) {
            name = inner.trim().to_owned();
        }
        let addr = one_line(addr).replace(['"', '(', '<', '>'], "");
        let addr = addr
            .trim_start()
            .trim_end_matches(|c: char| c == '@' || c.is_whitespace());
        if addr.is_empty() {
            return None;
        }
        let (mailbox, host) = addr.rsplit_once('@').unwrap_or((addr, ""));
        Some(Address {
            name,
            mailbox: mailbox.trim_end().to_owned(),
            host: host.trim_start().to_owned(),
        })
    }

    /// The address a person gives or [`read()`] shows, settled. The name is all that stands before the last `<`, a comma
    /// or a bracket in it too. Without a name it is the first address of a list, or the whole text where that would be
    /// no address (`e@[IPv6:1::2]`).
    fn given(text: &str) -> Option<Address> {
        let once = |text: &str| {
            let text = one_line(text);
            let text = text.trim();
            let parts = text.strip_suffix('>').and_then(|t| t.rsplit_once('<'));
            let (name, addr) = parts.unwrap_or(("", text));
            let named = Address::settled(name, addr).filter(|a| !a.name.is_empty());
            named.or_else(|| {
                addresses(addr)
                    .iter()
                    .find_map(|a| Address::settled(&a.name, &a.addr()))
                    .filter(|a| !a.host.is_empty() || !addr.contains('@'))
                    .or_else(|| Address::settled("", addr))
            })
        };
        // each round takes something away or is the last
        let mut a = once(text)?;
        loop {
            let next = once(&a.shown())?;
            if next == a {
                return Some(a);
            }
            a = next;
        }
    }
}

/// The days of the week from 1 January 1970, a Thursday.
const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
/// The months.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAY_S: u64 = 86_400;

/// A moment's words, from the seconds since 1970-01-01 00:00 UTC.
struct Moment {
    weekday: &'static str,
    day: u64,
    month: &'static str,
    year: u64,
    hms: [u64; 3],
}

fn moment(seconds: u64) -> Moment {
    let days = seconds / DAY_S;
    let s = seconds % DAY_S;
    let weekday = usize::try_from(days % 7).ok().and_then(|i| DAYS.get(i)).copied();
    // the days in 400 years, then a year and a month at a time: at most 400 and 12 steps
    const CYCLE: u64 = 146_097;
    let mut year = 1970u64.saturating_add((days / CYCLE).saturating_mul(400));
    let mut left = days % CYCLE;
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    loop {
        let n = if leap(year) { 366 } else { 365 };
        if left < n {
            break;
        }
        left = left.saturating_sub(n);
        year = year.saturating_add(1);
    }
    let mut month = "Dec";
    for (i, name) in MONTHS.iter().enumerate() {
        let n = match i {
            1 if leap(year) => 29,
            1 => 28,
            3 | 5 | 8 | 10 => 30,
            _ => 31,
        };
        month = name;
        if left < n {
            break;
        }
        left = left.saturating_sub(n);
    }
    Moment {
        weekday: weekday.unwrap_or("Thu"),
        day: left.saturating_add(1),
        month,
        year,
        hms: [s / 3600, s / 60 % 60, s % 60],
    }
}

/// A `Date` field's value (RFC 5322 §3.3) for the seconds since 1970-01-01 00:00 UTC:
/// `Fri, 25 Dec 2026 14:12:11 +0000`.
#[must_use]
pub fn date(seconds: u64) -> String {
    let Moment {
        weekday,
        day,
        month,
        year,
        hms: [h, m, s],
    } = moment(seconds);
    format!("{weekday}, {day} {month} {year:04} {h:02}:{m:02}:{s:02} +0000")
}

/// IMAP's `date-time` (RFC 3501 §9) for the same: `25-Dec-2026 14:12:11 +0000`, a one-figure day after a space.
#[must_use]
pub fn internal_date(seconds: u64) -> String {
    let Moment {
        day,
        month,
        year,
        hms: [h, m, s],
        ..
    } = moment(seconds);
    format!("{day:>2}-{month}-{year:04} {h:02}:{m:02}:{s:02} +0000")
}

/// `text` without a character of control: each run of them is one space, so no value ends its line.
fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars() {
        if c.is_control() {
            gap = true;
            continue;
        }
        if core::mem::take(&mut gap) && !out.is_empty() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// `text` as an unstructured field's value or a name: as it is in ASCII, else as RFC 2047's encoded words.
fn words(text: &str) -> String {
    let text = one_line(text);
    if is_plain(&text) {
        return text;
    }
    let mut out = String::new();
    let mut piece = String::new();
    let mut put = |piece: &mut String| {
        if !piece.is_empty() {
            if !out.is_empty() {
                out.push_str("\r\n ");
            }
            out.push_str("=?utf-8?B?");
            out.push_str(&base64(piece.as_bytes()));
            out.push_str("?=");
            piece.clear();
        }
    };
    for c in text.chars() {
        if piece.len().saturating_add(c.len_utf8()) > WORD {
            put(&mut piece);
        }
        piece.push(c);
    }
    put(&mut piece);
    out
}

/// `s` as a quoted string (RFC 5322 §3.2.4), its control characters gone.
fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in one_line(s).chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// What a quoted string holds, where `s` is one from its first character to its last.
fn unquoted(s: &str) -> Option<String> {
    let mut chars = s.strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return chars.next().is_none().then_some(out),
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    None
}

/// Whether `text` goes into a head as it is: ASCII, with nothing a reader takes for an encoded word.
fn is_plain(text: &str) -> bool {
    text.is_ascii() && !text.contains("=?")
}

/// An address given as text, as a head writes it.
fn address_text(given: &str) -> String {
    let Some(a) = Address::given(given) else {
        return String::new();
    };
    let addr = a.addr();
    let name = if !a.name.is_empty() && is_plain(&a.name) {
        quoted(&a.name)
    } else {
        words(&a.name)
    };
    match name.as_str() {
        // these end an address or a group's name in a list
        "" if addr.contains([',', ';', ':']) => format!("<{addr}>"),
        "" => addr,
        name => format!("{name} <{addr}>"),
    }
}

fn address_list(all: &[String]) -> String {
    let all: Vec<String> = all.iter().map(|a| address_text(a)).filter(|a| !a.is_empty()).collect();
    all.join(",\r\n ")
}

/// A name parameter, `key="name"`; a name outside ASCII in RFC 2231's form beside an encoded word, as mail programs
/// of the phones' day wrote and read it. One with an encoded word in it goes as such a word alone: a reader looks for
/// words in either form.
fn name_param(key: &str, name: &str) -> String {
    if is_plain(name) {
        return format!(";\r\n {key}={}", quoted(name));
    }
    let word = format!("=?utf-8?B?{}?=", base64(name.as_bytes()));
    if key == "filename" && !name.contains("=?") {
        let mut star = String::new();
        for b in name.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') {
                star.push(char::from(b));
            } else {
                star.push_str(&format!("%{b:02X}"));
            }
        }
        return format!(";\r\n {key}*=utf-8''{star}");
    }
    format!(";\r\n {key}=\"{word}\"")
}

/// Text's lines, whichever way each ends.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}

/// Text as its charset, transfer encoding and encoded octets. CRs after its last line end nothing and are left out.
fn encode_text(text: &str) -> (&'static str, &'static str, Vec<u8>) {
    let text = text.trim_end_matches('\r');
    let short = lines(text).all(|l| l.len() <= PLAIN_LINE && !l.starts_with("--=_") && !l.ends_with(' '));
    let plain = |c: char| c.is_ascii() && (!c.is_ascii_control() || matches!(c, '\n' | '\r' | '\t'));
    if short && text.chars().all(plain) {
        let mut out = Vec::with_capacity(text.len());
        for (i, l) in lines(text).enumerate() {
            if i > 0 {
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(l.as_bytes());
        }
        return ("us-ascii", "7bit", out);
    }
    let latin: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect();
    // C1's codes are no characters of ISO 8859-1 text, and octets that are UTF-8 as well would be read as that
    let latin = latin.filter(|b| !b.iter().any(|b| (0x80..0xA0).contains(b)));
    match latin.filter(|b| b.is_ascii() || core::str::from_utf8(b).is_err()) {
        Some(b) => ("iso-8859-1", "quoted-printable", quoted_printable(&b)),
        None => ("utf-8", "quoted-printable", quoted_printable(text.as_bytes())),
    }
}

/// Text's octets in quoted-printable (RFC 2045 §6.7): each LF, with a CR before it or not, is a line's end.
fn quoted_printable(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for (i, line) in text.split(|&b| b == b'\n').enumerate() {
        if i > 0 {
            out.extend_from_slice(b"\r\n");
        }
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let mut col = 0usize;
        let mut left = line.len();
        for &b in line {
            left = left.saturating_sub(1);
            let literal = matches!(b, b'!'..=b'<' | b'>'..=b'~') || (matches!(b, b' ' | b'\t') && left > 0);
            let n = if literal { 1 } else { 3 };
            if col.saturating_add(n) >= QP_LINE {
                out.extend_from_slice(b"=\r\n");
                col = 0;
            }
            // a line of one dot ends an SMTP message in a client that does not stuff it
            if literal && !(b == b'.' && col == 0) {
                out.push(b);
                col = col.saturating_add(1);
            } else {
                out.extend_from_slice(format!("={b:02X}").as_bytes());
                col = col.saturating_add(3);
            }
        }
    }
    out
}

/// Writes one part: its head, a blank line and its body, without a last line's end.
fn put_part(out: &mut Vec<u8>, p: &Part, own: bool) {
    let media = p.media();
    if own {
        let (charset, encoding, body) = encode_text(&String::from_utf8_lossy(&p.data));
        out.extend_from_slice(
            format!("Content-Type: text/plain; charset={charset}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n")
                .as_bytes(),
        );
        out.extend_from_slice(&body);
        return;
    }
    let media = if is_media(&media) {
        media
    } else {
        "application/octet-stream".to_owned()
    };
    let name = file_name(p);
    let name = if name.is_empty() { "attachment" } else { &name };
    out.extend_from_slice(
        format!(
            "Content-Type: {media}{}\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment{}\r\n\r\n",
            name_param("name", name),
            name_param("filename", name)
        )
        .as_bytes(),
    );
    for (i, line) in p.data.chunks(B64_LINE).enumerate() {
        if i > 0 {
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(base64(line).as_bytes());
    }
}

/// Whether `s` is a media type's two tokens (RFC 2045 §5.1).
fn is_media(s: &str) -> bool {
    let token = |t: &str| {
        !t.is_empty()
            && t.bytes()
                .all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?=".contains(&b))
    };
    s.split_once('/').is_some_and(|(a, b)| token(a) && token(b))
}

/// Part `p`'s name as a head holds it: no character of control, no space around it.
fn file_name(p: &Part) -> String {
    one_line(&p.name).trim().to_owned()
}

/// Whether part `p` is a message's own text.
fn own_text(p: &Part) -> bool {
    file_name(p).is_empty() && p.media() == "text/plain"
}

/// The message `m` in octets, its `Date` `seconds` after 1970-01-01 00:00 UTC, its `Message-ID` `<id>`.
#[must_use]
pub fn write(m: &Mail, id: &str, seconds: u64) -> Vec<u8> {
    let mut head = format!("Date: {}\r\nMessage-ID: <{}>\r\n", date(seconds), one_line(id));
    head.push_str(&format!("From: {}\r\n", address_text(&m.from)));
    for (name, all) in [("To", &m.to), ("Cc", &m.cc)] {
        if !all.is_empty() {
            head.push_str(&format!("{name}: {}\r\n", address_list(all)));
        }
    }
    head.push_str(&format!("Subject: {}\r\nMIME-Version: 1.0\r\n", words(&m.subject)));
    let mut out = head.into_bytes();
    match m.parts.as_slice() {
        [] => out.extend_from_slice(b"Content-Type: text/plain; charset=us-ascii\r\n\r\n\r\n"),
        [p] if own_text(p) => {
            put_part(&mut out, p, true);
            // a text that ends its last line itself gets no empty one after it
            if !(p.data.ends_with(b"\n") && out.ends_with(b"\r\n")) {
                out.extend_from_slice(b"\r\n");
            }
        }
        parts => {
            // no line of a part begins so: quoted-printable writes no lone `=`, Base64 no `-`, and a plain text with
            // such a line is not sent as it is
            let boundary = "=_ngfxe_part";
            out.extend_from_slice(
                format!("Content-Type: multipart/mixed;\r\n boundary=\"{boundary}\"\r\n\r\n").as_bytes(),
            );
            for p in parts {
                out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
                put_part(&mut out, p, own_text(p));
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        }
    }
    out
}

/// Where a line's content ends and the next line starts, from `at`.
fn line_at(raw: &[u8], at: usize) -> Option<(usize, usize)> {
    let rest = raw.get(at..).filter(|r| !r.is_empty())?;
    Some(match rest.iter().position(|&b| b == b'\n') {
        Some(n) => {
            let cr = n.checked_sub(1).and_then(|k| rest.get(k)) == Some(&b'\r');
            let end = if cr { n.saturating_sub(1) } else { n };
            (at.saturating_add(end), at.saturating_add(n).saturating_add(1))
        }
        None => (raw.len(), raw.len()),
    })
}

/// A head's field.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Field {
    /// Its name as written.
    pub name: String,
    /// Its value unfolded, with no space around it. Octets outside ASCII are read as UTF-8, else as ISO 8859-1.
    pub value: String,
    /// Its octets, all its lines and their ends.
    pub at: Range<usize>,
}

/// Octets as text: UTF-8 where they are it, else ISO 8859-1.
fn text_of(b: &[u8]) -> String {
    match core::str::from_utf8(b) {
        Ok(s) => s.to_owned(),
        Err(_) => b.iter().map(|&b| char::from(b)).collect(),
    }
}

/// The fields of the head that starts at `at` in `raw`, and where its body starts: after the blank line, or at the
/// first line that is no field.
#[must_use]
pub fn fields(raw: &[u8], at: usize) -> (Vec<Field>, usize) {
    let mut all: Vec<Field> = Vec::new();
    let mut k = at;
    while let Some((end, next)) = line_at(raw, k) {
        let line = raw.get(k..end).unwrap_or_default();
        if line.is_empty() {
            return (all, next);
        }
        if matches!(line.first(), Some(b' ' | b'\t')) {
            if let Some(f) = all.last_mut() {
                f.value.push(' ');
                f.value.push_str(text_of(line).trim());
                f.at.end = next;
            }
        } else {
            let colon = line.iter().position(|&b| b == b':');
            let name = colon.and_then(|c| line.get(..c)).map(<[u8]>::trim_ascii_end);
            let Some(name) = name.filter(|n| !n.is_empty() && n.iter().all(u8::is_ascii_graphic)) else {
                return (all, k);
            };
            let value = colon.and_then(|c| line.get(c.saturating_add(1)..)).unwrap_or_default();
            all.push(Field {
                name: text_of(name),
                value: text_of(value).trim().to_owned(),
                at: k..next,
            });
        }
        k = next;
    }
    (all, raw.len())
}

/// The value of the first of `all` named `name` (any case).
#[must_use]
pub fn field<'a>(all: &'a [Field], name: &str) -> Option<&'a str> {
    all.iter()
        .find(|f| f.name.eq_ignore_ascii_case(name))
        .map(|f| f.value.as_str())
}

/// Text in its charset as UTF-8: UTF-8 and ASCII by name, anything else as [`text_of`] reads it.
fn decode_text(b: &[u8], charset: &str) -> String {
    let utf8 = charset.eq_ignore_ascii_case("utf-8") || charset.eq_ignore_ascii_case("us-ascii");
    if utf8 {
        String::from_utf8_lossy(b).into_owned()
    } else {
        text_of(b)
    }
}

/// A value's encoded words (RFC 2047) read; anything else as it is.
#[must_use]
pub fn decode_words(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    let mut after_word = false;
    while let Some(k) = rest.find("=?") {
        let (before, tail) = rest.split_at(k);
        let Some((text, end)) = one_word(tail) else {
            let (mark, more) = tail.split_at(2);
            out.push_str(before);
            out.push_str(mark);
            rest = more;
            after_word = false;
            continue;
        };
        // the space between two words joins them
        if !(after_word && before.trim().is_empty()) {
            out.push_str(before);
        }
        out.push_str(&text);
        rest = tail.get(end..).unwrap_or_default();
        after_word = true;
    }
    out.push_str(rest);
    out
}

/// The encoded word `s` starts with, and its length.
fn one_word(s: &str) -> Option<(String, usize)> {
    let inner = s.strip_prefix("=?")?;
    let (charset, tail) = inner.split_once('?')?;
    let (kind, tail) = tail.split_once('?')?;
    let (data, after) = tail.split_once("?=")?;
    if charset.contains(char::is_whitespace) || data.contains(char::is_whitespace) {
        return None;
    }
    let octets = match kind {
        "B" | "b" => unbase64(data)?,
        "Q" | "q" => unquote(data.replace('_', " ").as_bytes()),
        _ => return None,
    };
    let charset = charset.split('*').next().unwrap_or_default();
    Some((decode_text(&octets, charset), s.len().saturating_sub(after.len())))
}

/// Quoted-printable read (RFC 2045 §6.7): a `=` that starts no code stays.
fn unquote(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut k = 0usize;
    while let Some(&c) = b.get(k) {
        k = k.saturating_add(1);
        if c != b'=' {
            out.push(c);
            continue;
        }
        match b.get(k..).unwrap_or_default() {
            [b'\r', b'\n', ..] => k = k.saturating_add(2),
            [b'\n', ..] => k = k.saturating_add(1),
            [a, z, ..] if a.is_ascii_hexdigit() && z.is_ascii_hexdigit() => {
                let v = |d: u8| {
                    char::from(d)
                        .to_digit(16)
                        .and_then(|d| u8::try_from(d).ok())
                        .unwrap_or(0)
                };
                out.push(v(*a).wrapping_shl(4) | v(*z));
                k = k.saturating_add(2);
            }
            _ => out.push(b'='),
        }
    }
    out
}

/// The addresses of an address list (RFC 5322 §3.4): names decoded, comments and groups' names left out.
#[must_use]
pub fn addresses(list: &str) -> Vec<Address> {
    let mut all = Vec::new();
    // one address: the words outside `<>`, and what stands in them
    let (mut outside, mut inside, mut angle) = (String::new(), None::<String>, false);
    let mut done = |outside: &mut String, inside: &mut Option<String>| {
        let name = core::mem::take(outside);
        let (name, addr) = match inside.take() {
            Some(a) => (decode_words(name.trim()), a),
            None => (String::new(), name),
        };
        let addr = addr.trim();
        if !addr.is_empty() {
            let (mailbox, host) = addr.rsplit_once('@').unwrap_or((addr, ""));
            all.push(Address {
                name,
                mailbox: mailbox.trim().to_owned(),
                host: host.trim().to_owned(),
            });
        }
    };
    let mut depth = 0usize;
    let mut chars = list.chars();
    while let Some(c) = chars.next() {
        let to = match inside.as_mut() {
            Some(i) if angle => i,
            _ => &mut outside,
        };
        match c {
            '(' => depth = depth.saturating_add(1),
            ')' if depth > 0 => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            '"' => {
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => to.extend(chars.next()),
                        q => to.push(q),
                    }
                }
            }
            '<' => {
                inside = Some(String::new());
                angle = true;
            }
            '>' => angle = false,
            ',' | ';' if !angle => done(&mut outside, &mut inside),
            // a group's name
            ':' if !angle => outside.clear(),
            c => to.push(c),
        }
    }
    done(&mut outside, &mut inside);
    all
}

/// A field's value and its parameters (`text/plain; charset="x"`), the parameters' names in lower case. A name in RFC
/// 2231's form is decoded and loses its `*`.
#[must_use]
pub fn parameters(value: &str) -> (String, Vec<(String, String)>) {
    let mut pieces: Vec<String> = alloc::vec![String::new()];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        let Some(last) = pieces.last_mut() else { break };
        match c {
            '"' => {
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => last.extend(chars.next()),
                        q => last.push(q),
                    }
                }
            }
            ';' => pieces.push(String::new()),
            c => last.push(c),
        }
    }
    let mut all = pieces.into_iter();
    let first = all.next().unwrap_or_default().trim().to_owned();
    let params = all
        .filter_map(|p| {
            let (k, v) = p.split_once('=')?;
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            Some(match k.strip_suffix('*') {
                Some(k) => {
                    let mut three = v.splitn(3, '\'');
                    let charset = three.next().unwrap_or_default();
                    let text = three.nth(1).unwrap_or(v);
                    let octets = unquote(text.replace('=', "=3D").replace('%', "=").as_bytes());
                    (k.to_owned(), decode_text(&octets, charset))
                }
                None => (k, v.to_owned()),
            })
        })
        .collect();
    (first, params)
}

/// The value of the parameter named `name`.
#[must_use]
pub fn parameter<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

/// A message or a part of one, as places in the message's octets.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Entity {
    /// Its head's octets, the blank line included.
    pub head: Range<usize>,
    /// Its body's.
    pub body: Range<usize>,
    /// Its media type, in lower case (`text/plain`).
    pub media: String,
    /// The type's parameters.
    pub params: Vec<(String, String)>,
    /// `Content-ID`, as written.
    pub id: Option<String>,
    /// `Content-Description`, as written.
    pub description: Option<String>,
    /// `Content-Transfer-Encoding`, in lower case (`7bit` where none is said).
    pub encoding: String,
    /// `Content-Disposition` and its parameters.
    pub disposition: Option<(String, Vec<(String, String)>)>,
    /// A multipart's parts; a `message/rfc822`'s message, alone.
    pub parts: Vec<Entity>,
}

impl Entity {
    /// Whether its body is divided into parts.
    #[must_use]
    pub fn multipart(&self) -> bool {
        self.media.starts_with("multipart/") && !self.parts.is_empty()
    }

    /// Its file's name, from its disposition or its type; decoded.
    #[must_use]
    pub fn name(&self) -> Option<String> {
        let d = self.disposition.as_ref().and_then(|(_, p)| parameter(p, "filename"));
        d.or_else(|| parameter(&self.params, "name")).map(decode_words)
    }

    /// Its body's octets, its transfer encoding undone.
    #[must_use]
    pub fn data(&self, raw: &[u8]) -> Vec<u8> {
        let body = raw.get(self.body.clone()).unwrap_or_default();
        match self.encoding.as_str() {
            "base64" => {
                // letters outside the alphabet are passed over (RFC 2045 §6.8)
                let ok = |b: &&u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
                let letters: String = body.iter().filter(ok).map(|&b| char::from(b)).collect();
                unbase64(&letters).unwrap_or_default()
            }
            "quoted-printable" => unquote(body),
            _ => body.to_vec(),
        }
    }
}

/// The structure of the message `raw`.
#[must_use]
pub fn entity(raw: &[u8]) -> Entity {
    let mut room = PARTS_MAX;
    part_at(raw, 0..raw.len(), 0, &mut room)
}

fn part_at(raw: &[u8], at: Range<usize>, depth: usize, room: &mut usize) -> Entity {
    let all = raw.get(..at.end).unwrap_or(raw);
    let (head, body) = fields(all, at.start);
    let (media, params) = parameters(field(&head, "Content-Type").unwrap_or("text/plain"));
    let media = media.to_ascii_lowercase();
    let media = if is_media(&media) {
        media
    } else {
        "text/plain".to_owned()
    };
    let own = |name: &str| field(&head, name).filter(|v| !v.is_empty()).map(str::to_owned);
    let mut e = Entity {
        head: at.start..body,
        body: body..at.end.max(body),
        id: own("Content-ID"),
        description: own("Content-Description"),
        encoding: own("Content-Transfer-Encoding").map_or_else(|| "7bit".to_owned(), |v| v.to_ascii_lowercase()),
        disposition: own("Content-Disposition").map(|v| parameters(&v)),
        media,
        params,
        parts: Vec::new(),
    };
    if depth >= DEPTH_MAX {
        return e;
    }
    let deeper = depth.saturating_add(1);
    if e.media == "message/rfc822" {
        if let Some(left) = room.checked_sub(1) {
            *room = left;
            e.parts.push(part_at(raw, e.body.clone(), deeper, room));
        }
    } else if e.media.starts_with("multipart/")
        && let Some(b) = parameter(&e.params, "boundary").filter(|b| !b.is_empty())
    {
        for p in split(all, e.body.clone(), b.as_bytes()) {
            let Some(left) = room.checked_sub(1) else { break };
            *room = left;
            e.parts.push(part_at(raw, p, deeper, room));
        }
    }
    e
}

/// The parts of a multipart's body (RFC 2046 §5.1.1): what lies between its boundary's lines, without the line's end
/// before each.
fn split(raw: &[u8], body: Range<usize>, boundary: &[u8]) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    let mut start: Option<usize> = None;
    // where the line before this one ended, its line's end left out
    let mut before = body.start;
    let mut k = body.start;
    while let Some((end, next)) = line_at(raw, k) {
        let line = raw.get(k..end).unwrap_or_default().trim_ascii_end();
        if let Some(rest) = line.strip_prefix(b"--").and_then(|l| l.strip_prefix(boundary))
            && (rest.is_empty() || rest == b"--")
        {
            if let Some(s) = start.take() {
                parts.push(s..before.max(s));
            }
            if !rest.is_empty() {
                return parts;
            }
            start = Some(next);
            before = next;
        } else {
            before = end;
        }
        k = next;
    }
    if let Some(s) = start {
        parts.push(s..body.end.max(s));
    }
    parts
}

/// The message `raw` as a person sees it: its parts decoded, texts in UTF-8, a multipart's in order.
#[must_use]
pub fn read(raw: &[u8]) -> Mail {
    let (head, _) = fields(raw, 0);
    let list = |name: &str| -> Vec<String> {
        head.iter()
            .filter(|f| f.name.eq_ignore_ascii_case(name))
            .flat_map(|f| addresses(&f.value))
            .map(|a| a.shown())
            .collect()
    };
    let mut parts = Vec::new();
    flat(raw, &entity(raw), &mut parts);
    Mail {
        from: list("From").into_iter().next().unwrap_or_default(),
        to: list("To"),
        cc: list("Cc"),
        subject: decode_words(field(&head, "Subject").unwrap_or_default()),
        parts,
    }
}

fn flat(raw: &[u8], e: &Entity, out: &mut Vec<Part>) {
    if e.multipart() {
        for p in &e.parts {
            flat(raw, p, out);
        }
        return;
    }
    let mut data = e.data(raw);
    let mut content_type = e.media.clone();
    if e.media.starts_with("text/") {
        data = decode_text(&data, parameter(&e.params, "charset").unwrap_or("us-ascii-or-latin")).into_bytes();
        content_type.push_str("; charset=utf-8");
    }
    let id = e.id.as_deref().unwrap_or_default();
    out.push(Part {
        content_type,
        name: e.name().unwrap_or_default(),
        content_id: id.trim_start_matches('<').trim_end_matches('>').to_owned(),
        data,
    });
}

#[cfg(test)]
mod tests;
