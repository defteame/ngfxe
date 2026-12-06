// SPDX-License-Identifier: MPL-2.0

//! A tolerant HTML tokenizer, after HTML's tokenization rules simplified: any input comes out as start tags, end tags
//! and text, never an error. Comments, doctypes and processing instructions are dropped; `<![CDATA[…]]>` and a `<`
//! that starts no tag are text; the content of the raw-text elements ([`RAW`]) is passed whole as [`Tok::Raw`], and
//! that of `title` and `textarea` ([`RCDATA`]) as decoded text. No tree is built. WML and XHTML are read the same way.

use alloc::string::String;
use alloc::vec::Vec;

use crate::entity;

/// A token.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Tok {
    /// A start tag: its name and attributes (names lower case, values decoded), and whether it closed itself
    /// (`<br/>`).
    Start(String, Vec<(String, String)>, bool),
    /// An end tag's name (lower case).
    End(String),
    /// Text, decoded.
    Text(String),
    /// A raw-text element's content, as it came.
    Raw(String),
}

/// The elements whose content is raw text.
const RAW: &[&str] = &["script", "style", "xmp", "iframe", "noembed", "noframes"];
/// The elements whose content is text with references (no tags).
const RCDATA: &[&str] = &["title", "textarea"];

/// The tokens of `src`, at most `max` (the rest dropped).
#[must_use]
pub(crate) fn tokenize(src: &str, max: usize) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0usize;
    let mut text_from = 0usize;
    let flush = |out: &mut Vec<Tok>, from: usize, to: usize| {
        if to > from {
            let t = entity::decode(&src[from..to], false);
            if let Some(Tok::Text(prev)) = out.last_mut() {
                prev.push_str(&t);
            } else {
                out.push(Tok::Text(t));
            }
        }
    };
    while i < b.len() && out.len() < max {
        if b[i] != b'<' {
            i += src[i..].find('<').unwrap_or(b.len() - i);
            continue;
        }
        let rest = &src[i..];
        // comments, CDATA, doctypes, processing instructions
        if let Some(after) = rest.strip_prefix("<!--") {
            flush(&mut out, text_from, i);
            let end = after.find("-->").map_or(b.len(), |k| i + 4 + k + 3);
            i = end;
            text_from = i;
            continue;
        }
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            flush(&mut out, text_from, i);
            let end = after.find("]]>").map_or(b.len(), |k| i + 9 + k);
            let t = String::from(&src[i + 9..end]);
            if let Some(Tok::Text(prev)) = out.last_mut() {
                prev.push_str(&t);
            } else {
                out.push(Tok::Text(t));
            }
            i = (end + 3).min(b.len());
            text_from = i;
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            flush(&mut out, text_from, i);
            i = rest.find('>').map_or(b.len(), |k| i + k + 1);
            text_from = i;
            continue;
        }
        let end_tag = rest.starts_with("</");
        let name_at = i + if end_tag { 2 } else { 1 };
        if !b.get(name_at).is_some_and(u8::is_ascii_alphabetic) {
            if end_tag && b.get(name_at) == Some(&b'>') {
                // `</>`: nothing
                flush(&mut out, text_from, i);
                i = name_at + 1;
                text_from = i;
            } else {
                i += 1; // a `<` that starts no tag: text
            }
            continue;
        }
        flush(&mut out, text_from, i);
        let mut j = name_at;
        while j < b.len() && !matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C' | b'/' | b'>') {
            j += 1;
        }
        let name = src[name_at..j].to_ascii_lowercase();
        // attributes
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C') {
                j += 1;
            }
            if j >= b.len() {
                break;
            }
            if b[j] == b'>' {
                j += 1;
                break;
            }
            if b[j] == b'/' {
                j += 1;
                if b.get(j) == Some(&b'>') {
                    self_closing = true;
                    j += 1;
                    break;
                }
                continue;
            }
            let a0 = j;
            while j < b.len() && !matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C' | b'/' | b'>' | b'=') {
                j += 1;
            }
            let an = src[a0..j].to_ascii_lowercase();
            while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C') {
                j += 1;
            }
            let mut val = String::new();
            if b.get(j) == Some(&b'=') {
                j += 1;
                while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C') {
                    j += 1;
                }
                match b.get(j) {
                    Some(&q @ (b'"' | b'\'')) => {
                        let e = src[j + 1..].find(char::from(q)).map_or(b.len(), |k| j + 1 + k);
                        val = entity::decode(&src[j + 1..e], true);
                        j = (e + 1).min(b.len());
                    }
                    Some(_) => {
                        let v0 = j;
                        while j < b.len() && !matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C' | b'>') {
                            j += 1;
                        }
                        val = entity::decode(&src[v0..j], true);
                    }
                    None => {}
                }
            }
            if !an.is_empty() && !end_tag && !attrs.iter().any(|(k, _)| *k == an) {
                attrs.push((an, val));
            }
        }
        i = j;
        text_from = i;
        if end_tag {
            out.push(Tok::End(name));
            continue;
        }
        let raw = RAW.contains(&name.as_str());
        let rc = RCDATA.contains(&name.as_str());
        out.push(Tok::Start(name.clone(), attrs, self_closing));
        if (raw || rc) && !self_closing {
            // to the matching end tag, case-insensitively
            let close = alloc::format!("</{name}");
            let lower = src[i..].to_ascii_lowercase();
            let e = lower.find(&close).map_or(b.len(), |k| i + k);
            let body = &src[i..e];
            if raw {
                out.push(Tok::Raw(String::from(body)));
            } else if !body.is_empty() {
                out.push(Tok::Text(entity::decode(body, false)));
            }
            out.push(Tok::End(name));
            i = src[e..].find('>').map_or(b.len(), |k| e + k + 1);
            text_from = i;
        }
    }
    if out.len() < max {
        flush(&mut out, text_from, i.min(b.len()));
    }
    out
}

/// The value of the attribute `name` in `attrs`.
#[must_use]
pub(crate) fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> String {
        String::from(t)
    }

    #[test]
    fn a_messy_page_tokenizes() {
        let t = tokenize(
            "<!DOCTYPE html><HTML><head><Title>A &amp; B</title><script>if (a<b) x='</div>';</script>\
             <style>p{}</style></head><body class=x><!-- c --><p id=\"a\" data-x='1'>Hi &copy; <b>there</b><br/>\
             a < b<img src=/i.png alt=\"&quot;q&quot;\" hidden></p><![CDATA[x<y]]></body>",
            1000,
        );
        let want = [
            Tok::Start(s("html"), alloc::vec![], false),
            Tok::Start(s("head"), alloc::vec![], false),
            Tok::Start(s("title"), alloc::vec![], false),
            Tok::Text(s("A & B")),
            Tok::End(s("title")),
            Tok::Start(s("script"), alloc::vec![], false),
            Tok::Raw(s("if (a<b) x='</div>';")),
            Tok::End(s("script")),
            Tok::Start(s("style"), alloc::vec![], false),
            Tok::Raw(s("p{}")),
            Tok::End(s("style")),
            Tok::End(s("head")),
            Tok::Start(s("body"), alloc::vec![(s("class"), s("x"))], false),
            Tok::Start(s("p"), alloc::vec![(s("id"), s("a")), (s("data-x"), s("1"))], false),
            Tok::Text(s("Hi © ")),
            Tok::Start(s("b"), alloc::vec![], false),
            Tok::Text(s("there")),
            Tok::End(s("b")),
            Tok::Start(s("br"), alloc::vec![], true),
            Tok::Text(s("a < b")),
            Tok::Start(
                s("img"),
                alloc::vec![(s("src"), s("/i.png")), (s("alt"), s("\"q\"")), (s("hidden"), s(""))],
                false,
            ),
            Tok::End(s("p")),
            Tok::Text(s("x<y")),
            Tok::End(s("body")),
        ];
        assert_eq!(t, want);
    }

    #[test]
    fn broken_markup_ends_as_text() {
        assert_eq!(tokenize("<", 10), [Tok::Text(s("<"))]);
        assert_eq!(tokenize("a <3 b", 10), [Tok::Text(s("a <3 b"))]);
        assert_eq!(
            tokenize("<p class=\"never closed", 10),
            [Tok::Start(s("p"), alloc::vec![(s("class"), s("never closed"))], false)]
        );
        assert_eq!(tokenize("<!-- never closed", 10), []);
        assert_eq!(
            tokenize("<script>no end", 10),
            [
                Tok::Start(s("script"), alloc::vec![], false),
                Tok::Raw(s("no end")),
                Tok::End(s("script"))
            ]
        );
    }
}
