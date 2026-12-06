// SPDX-License-Identifier: MPL-2.0

//! URLs as the gateway handles them (RFC 3986): split, resolved against a base (§5.2), and rewritten so every link the
//! phone gets comes back through the gateway. `https://` becomes `http://` (the phone's TLS is too old for today's
//! servers; the gateway uses modern TLS upstream), fragments are dropped, and a page of a long document adds the
//! `PAGE_PARAM` query parameter, removed before the fetch.
//!
//! A redirect's `Location` is followed on the host side by `ngfxe_host_fetch::resolve`, in a layer this crate cannot
//! use. That resolver keeps what this one rewrites or refuses for the phone: a fragment, the authority's case, another
//! scheme, an absolute path's dot segments.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::percent;

/// The query parameter naming a page of a paginated document, removed before the fetch \[S\].
pub(crate) const PAGE_PARAM: &str = "ngfxe-page";

/// The longest URL written into a page \[S\]; longer links are dropped (a WAP 1.x browser's URL buffer is small, and
/// such links are mostly trackers).
pub const URL_MAX: usize = 512;

/// An absolute URL's parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Parts<'a> {
    /// The scheme, as written (`http`, `https`).
    pub scheme: &'a str,
    /// The authority (`host[:port]`, with any user info), as written.
    pub authority: &'a str,
    /// The path (empty when the URL has none).
    pub path: &'a str,
    /// The query, without its `?` (`None`: no `?`).
    pub query: Option<&'a str>,
}

impl Parts<'_> {
    /// The host, lower case, without a port or user info.
    #[must_use]
    pub fn host(&self) -> String {
        let a = self.authority.rsplit('@').next().unwrap_or("");
        let h = if a.starts_with('[') {
            // an IPv6 literal through its `]`, or all of it when unclosed (fuzz finding: a lone `[` panicked)
            a.find(']').map_or(a, |k| &a[..=k])
        } else {
            a.split(':').next().unwrap_or("")
        };
        h.to_ascii_lowercase()
    }
}

/// Whether `s` is made of a scheme's characters (RFC 3986 §3.1: letters, digits, `+`, `-`, `.`), and not empty.
fn scheme_chars(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'-' || c == b'.')
}

/// Splits an absolute URL (`scheme://authority/path?query#fragment`), dropping the fragment; `None` when it has no
/// scheme and authority.
#[must_use]
pub fn parse(u: &str) -> Option<Parts<'_>> {
    let u = u.trim();
    let colon = u.find(':')?;
    let scheme = &u[..colon];
    if !scheme_chars(scheme) || !scheme.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let rest = u[colon + 1..].strip_prefix("//")?;
    let rest = rest.split('#').next().unwrap_or("");
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let rest = &rest[end..];
    let (path, query) = match rest.find('?') {
        Some(q) => (&rest[..q], Some(&rest[q + 1..])),
        None => (rest, None),
    };
    Some(Parts {
        scheme,
        authority,
        path,
        query,
    })
}

/// `path` with its `.` and `..` segments removed (RFC 3986 §5.2.4).
fn remove_dots(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let absolute = path.starts_with('/');
    let segs: Vec<&str> = path.split('/').collect();
    let n = segs.len();
    for (i, s) in segs.iter().enumerate() {
        let last = i + 1 == n;
        match *s {
            "." => {
                if last {
                    out.push("");
                }
            }
            ".." => {
                if out.len() > usize::from(absolute) {
                    out.pop();
                }
                if last {
                    out.push("");
                }
            }
            s => out.push(s),
        }
    }
    let mut p = out.join("/");
    if absolute && !p.starts_with('/') {
        p.insert(0, '/');
    }
    p
}

/// `r` resolved against the absolute URL `base` (RFC 3986 §5.2.2, the non-strict parser); `None` for a link the phone
/// cannot follow (`javascript:`, `mailto:`, `data:` …) or when `base` is not absolute.
#[must_use]
pub fn resolve(base: &str, r: &str) -> Option<String> {
    let r = r.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\u{0}');
    let r: String = r.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    if let Some(p) = parse(&r) {
        let s = p.scheme.to_ascii_lowercase();
        if s != "http" && s != "https" {
            return None;
        }
        return Some(build(
            &s,
            p.authority,
            &remove_dots(if p.path.is_empty() { "/" } else { p.path }),
            p.query,
        ));
    }
    if let Some(c) = r.find(':')
        && scheme_chars(&r[..c])
    {
        // another scheme: mailto:, tel:, javascript: …
        return None;
    }
    let b = parse(base)?;
    let scheme = b.scheme.to_ascii_lowercase();
    if let Some(rest) = r.strip_prefix("//") {
        let u = alloc::format!("{scheme}://{rest}");
        return resolve(base, &u);
    }
    let (rpath, rquery) = match r.split('#').next().unwrap_or("").split_once('?') {
        Some((p, q)) => (String::from(p), Some(String::from(q))),
        None => (String::from(r.split('#').next().unwrap_or("")), None),
    };
    let base_path = if b.path.is_empty() { "/" } else { b.path };
    let (path, query) = if rpath.is_empty() {
        (String::from(base_path), rquery.or_else(|| b.query.map(String::from)))
    } else if rpath.starts_with('/') {
        (remove_dots(&rpath), rquery)
    } else {
        let dir = &base_path[..base_path.rfind('/').map_or(0, |i| i + 1)];
        let mut m = String::from(if dir.is_empty() { "/" } else { dir });
        m.push_str(&rpath);
        (remove_dots(&m), rquery)
    };
    Some(build(&scheme, b.authority, &path, query.as_deref()))
}

/// Joins `scheme://authority` (authority lower-cased), the path (`/` when empty) and `?query` when present.
fn build(scheme: &str, authority: &str, path: &str, query: Option<&str>) -> String {
    let mut s = String::with_capacity(scheme.len() + authority.len() + path.len() + 8);
    s.push_str(scheme);
    s.push_str("://");
    s.push_str(&authority.to_ascii_lowercase());
    s.push_str(if path.is_empty() { "/" } else { path });
    if let Some(q) = query {
        s.push('?');
        s.push_str(q);
    }
    s
}

/// The URL as the phone gets it: `http://` for `https://` (the gateway uses TLS upstream), no fragment, characters
/// outside RFC 3986 percent-encoded; `None` when not http(s) or longer than [`URL_MAX`].
#[must_use]
pub fn for_phone(u: &str) -> Option<String> {
    let p = parse(u)?;
    let s = p.scheme.to_ascii_lowercase();
    if s != "http" && s != "https" {
        return None;
    }
    let out = encode_unsafe(&build("http", p.authority, p.path, p.query));
    (out.len() <= URL_MAX).then_some(out)
}

/// `u` with the characters a URL may not carry (space, controls, non-ASCII, ``"<>\^`{|}``) percent-encoded as UTF-8.
#[must_use]
pub fn encode_unsafe(u: &str) -> String {
    percent::encode(u.as_bytes(), |c| {
        c > 0x20 && c < 0x7F && !matches!(c, b'"' | b'<' | b'>' | b'\\' | b'^' | b'`' | b'{' | b'|' | b'}')
    })
}

/// Appends `s` to `o` as a form value (`application/x-www-form-urlencoded`: letters, digits and `-_.*` kept, space as
/// `+`, the rest `%XX`).
pub fn form_encode(o: &mut String, s: &str) {
    for c in s.bytes() {
        match c {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => o.push(char::from(c)),
            b' ' => o.push('+'),
            _ => o.push_str(&percent::encode(&[c], |_| false)),
        }
    }
}

/// A form value decoded (`+` a space, `%XX` an octet; a bad escape kept as it is), lossily as UTF-8.
#[must_use]
pub fn form_decode(s: &str) -> String {
    String::from_utf8_lossy(&percent::decode_form(s)).into_owned()
}

/// The pairs of a query or a form body (`a=1&b=2`), decoded.
#[must_use]
pub fn form_pairs(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (form_decode(k), form_decode(v)),
            None => (form_decode(p), String::new()),
        })
        .collect()
}

/// `u` without the page parameter, and the page it named (0 when none).
#[must_use]
pub fn take_page(u: &str) -> (String, u16) {
    let Some(p) = parse(u) else {
        return (String::from(u), 0);
    };
    let Some(q) = p.query else {
        return (String::from(u), 0);
    };
    let mut page = 0u16;
    let mut kept: Vec<&str> = Vec::new();
    for pair in q.split('&') {
        match pair.split_once('=') {
            Some((k, v)) if k == PAGE_PARAM => page = v.parse().unwrap_or(0),
            _ => kept.push(pair),
        }
    }
    let q = kept.join("&");
    let base = &u[..u.find('?').unwrap_or(u.len())];
    let mut s = String::from(base);
    if !q.is_empty() {
        s.push('?');
        s.push_str(&q);
    }
    (s, page)
}

/// The URL `u` (as the phone gets it) naming page `n` of its document (0: the URL itself).
#[must_use]
pub fn with_page(u: &str, n: u16) -> String {
    let mut s = String::from(u);
    if n == 0 {
        return s;
    }
    s.push(if u.contains('?') { '&' } else { '?' });
    s.push_str(PAGE_PARAM);
    s.push('=');
    s.push_str(&alloc::format!("{n}"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::ToString;

    #[test]
    fn rfc_3986s_examples_resolve() {
        // RFC 3986 §5.4.1, the base http://a/b/c/d;p?q
        let base = "http://a/b/c/d;p?q";
        for (r, want) in [
            ("g", "http://a/b/c/g"),
            ("./g", "http://a/b/c/g"),
            ("g/", "http://a/b/c/g/"),
            ("/g", "http://a/g"),
            ("//g", "http://g/"),
            ("?y", "http://a/b/c/d;p?y"),
            ("g?y", "http://a/b/c/g?y"),
            ("#s", "http://a/b/c/d;p?q"),
            ("g#s", "http://a/b/c/g"),
            (";x", "http://a/b/c/;x"),
            ("", "http://a/b/c/d;p?q"),
            (".", "http://a/b/c/"),
            ("./", "http://a/b/c/"),
            ("..", "http://a/b/"),
            ("../", "http://a/b/"),
            ("../g", "http://a/b/g"),
            ("../..", "http://a/"),
            ("../../g", "http://a/g"),
            ("../../../g", "http://a/g"),
            ("/./g", "http://a/g"),
            ("g.", "http://a/b/c/g."),
            ("g/../h", "http://a/b/c/h"),
        ] {
            assert_eq!(resolve(base, r).as_deref(), Some(want), "{r}");
        }
        assert_eq!(resolve(base, "javascript:void(0)"), None);
        assert_eq!(resolve(base, "mailto:x@y"), None);
        assert_eq!(resolve(base, "HTTPS://Ex.org"), Some("https://ex.org/".to_string()));
    }

    #[test]
    fn the_phone_gets_http_and_the_page_parameter_comes_off() {
        assert_eq!(
            for_phone("https://Ex.org/a b?x=é#f").as_deref(),
            Some("http://ex.org/a%20b?x=%C3%A9")
        );
        assert_eq!(for_phone("ftp://x/"), None);
        let u = with_page("http://x/a?b=1", 3);
        assert_eq!(u, "http://x/a?b=1&ngfxe-page=3");
        assert_eq!(take_page(&u), ("http://x/a?b=1".to_string(), 3));
        assert_eq!(take_page("http://x/?ngfxe-page=2"), ("http://x/".to_string(), 2));
        assert_eq!(take_page("http://x/y"), ("http://x/y".to_string(), 0));
    }

    #[test]
    fn forms_encode_and_decode() {
        let mut s = String::new();
        form_encode(&mut s, "a b&c=é");
        assert_eq!(s, "a+b%26c%3D%C3%A9");
        assert_eq!(form_decode(&s), "a b&c=é");
        assert_eq!(form_decode("100%"), "100%");
        assert_eq!(
            form_decode("%+5%4"),
            "% 5%4",
            "a bad escape kept, the plus after it a space"
        );
        assert_eq!(form_decode("%2B%c3%a9"), "+é");
        assert_eq!(
            form_pairs("q=a+b&x&y=%41"),
            [
                ("q".to_string(), "a b".to_string()),
                ("x".to_string(), String::new()),
                ("y".to_string(), "A".to_string())
            ]
        );
    }

    #[test]
    fn an_unsafe_character_or_a_form_values_byte_escaped_in_upper_case() {
        let ascii: String = (0..0x80u8).map(char::from).chain(['é']).collect();
        let (mut unsafe_, mut form) = (String::new(), String::new());
        for b in ascii.bytes() {
            let escaped = format!("%{b:02X}");
            let bad = b <= 0x20 || b >= 0x7F || b"\"<>\\^`{|}".contains(&b);
            if bad {
                unsafe_.push_str(&escaped);
            } else {
                unsafe_.push(char::from(b));
            }
            match b {
                b' ' => form.push('+'),
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => form.push(char::from(b)),
                _ => form.push_str(&escaped),
            }
        }
        assert_eq!(encode_unsafe(&ascii), unsafe_);
        let mut s = String::new();
        form_encode(&mut s, &ascii);
        assert_eq!(s, form);
        assert_eq!(form_decode(&s), ascii);
    }
}
