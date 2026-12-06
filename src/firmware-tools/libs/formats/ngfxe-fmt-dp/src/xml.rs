// SPDX-License-Identifier: MPL-2.0

//! A small XML reader for the Care-era data package manifests (the VPL, the DCP's configuration
//! files, the signature file): elements, attributes, text, CDATA; comments, processing instructions and a document
//! type declaration are skipped; the five named entities and numeric character references are decoded. Input is
//! UTF-8, or UTF-16 with its byte-order mark (the `.version` files). No namespaces (a prefix stays part of the name),
//! no DTD processing, no external entities.
//!
//! Bounded: nesting depth at most [`DEPTH_MAX`], nodes at most [`NODES_MAX`]; a document past either, or one that does
//! not close its elements, is an [`XmlError`] with its byte offset, never a panic.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::Endian;
use ngfxe_fw_core::entry::{OddByte, utf16_lossy};

/// The deepest nesting accepted.
pub const DEPTH_MAX: usize = 64;
/// The most nodes (elements and text runs) accepted.
pub const NODES_MAX: usize = 200_000;

/// Why a document did not parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlError {
    /// The byte offset in the decoded text.
    pub offset: usize,
    /// What was wrong (public).
    pub what: &'static str,
}

/// A node of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// An element.
    Element(Element),
    /// Character data (entities decoded, CDATA included).
    Text(String),
}

/// An element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// The name, prefix included.
    pub name: String,
    /// The attributes, in document order.
    pub attrs: Vec<(String, String)>,
    /// The children, in document order.
    pub children: Vec<Node>,
}

impl Element {
    /// The child elements.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// The first child element named `name` (ASCII case-insensitive, as the Care tools write both cases).
    #[must_use]
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name.eq_ignore_ascii_case(name))
    }

    /// Every child element named `name`.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.elements().filter(move |e| e.name.eq_ignore_ascii_case(name))
    }

    /// The element at `path` below this one.
    #[must_use]
    pub fn path(&self, path: &[&str]) -> Option<&Element> {
        path.iter().try_fold(self, |e, p| e.child(p))
    }

    /// The text of the element (its text children concatenated), trimmed.
    #[must_use]
    pub fn text(&self) -> String {
        let mut s = String::new();
        for n in &self.children {
            if let Node::Text(t) = n {
                s.push_str(t);
            }
        }
        String::from(s.trim())
    }

    /// The trimmed, non-empty text of the child `name`.
    #[must_use]
    pub fn child_text(&self, name: &str) -> Option<String> {
        self.child(name).map(Element::text).filter(|t| !t.is_empty())
    }

    /// The attribute `name`'s value.
    #[must_use]
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Decodes a document's bytes to text: UTF-8 (a BOM dropped), or UTF-16 by its BOM; invalid sequences become
/// U+FFFD.
#[must_use]
pub fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16_lossy(rest, Endian::Little, OddByte::Replace),
        [0xFE, 0xFF, rest @ ..] => utf16_lossy(rest, Endian::Big, OddByte::Replace),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn err(offset: usize, what: &'static str) -> XmlError {
    XmlError { offset, what }
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

/// Decodes the entity and character references of `raw`.
fn unescape(raw: &str, at: usize) -> Result<String, XmlError> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let (name, tail) = after
            .split_once(';')
            .filter(|(name, _)| name.len() <= 12)
            .ok_or_else(|| err(at, "an unterminated reference"))?;
        let c = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            n if n.starts_with("#x") || n.starts_with("#X") => n
                .get(2..)
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .and_then(char::from_u32)
                .ok_or_else(|| err(at, "a bad character reference"))?,
            n if n.starts_with('#') => n
                .get(1..)
                .and_then(|d| d.parse::<u32>().ok())
                .and_then(char::from_u32)
                .ok_or_else(|| err(at, "a bad character reference"))?,
            _ => return Err(err(at, "an unknown entity")),
        };
        out.push(c);
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

/// The parser's cursor over the decoded text.
struct Cursor<'a> {
    s: &'a str,
    at: usize,
    nodes: usize,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        self.s.get(self.at..).unwrap_or_default()
    }

    /// Moves the cursor `n` bytes on: a length within [`rest`](Self::rest), so never past the text's end.
    fn advance(&mut self, n: usize) {
        self.at = self.at.saturating_add(n);
    }

    fn skip_ws(&mut self) {
        let r = self.rest();
        self.advance(r.len().saturating_sub(r.trim_start().len()));
    }

    /// Skips past the next `pat`; an error when it never comes.
    fn skip_past(&mut self, pat: &str, what: &'static str) -> Result<(), XmlError> {
        let i = self.rest().find(pat).ok_or_else(|| err(self.at, what))?;
        self.advance(i.saturating_add(pat.len()));
        Ok(())
    }

    fn name(&mut self) -> Result<String, XmlError> {
        let r = self.rest();
        let n = r.find(|c: char| !is_name_char(c)).unwrap_or(r.len());
        if n == 0 {
            return Err(err(self.at, "a name"));
        }
        self.advance(n);
        Ok(String::from(r.get(..n).unwrap_or_default()))
    }

    fn count(&mut self) -> Result<(), XmlError> {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > NODES_MAX {
            return Err(err(self.at, "more nodes than the limit"));
        }
        Ok(())
    }

    /// Skips a comment, processing instruction or declaration at the cursor; `false` when none is there.
    fn skip_misc(&mut self) -> Result<bool, XmlError> {
        let r = self.rest();
        if r.starts_with("<!--") {
            self.skip_past("-->", "an unterminated comment")?;
        } else if r.starts_with("<?") {
            self.skip_past("?>", "an unterminated processing instruction")?;
        } else if r.starts_with("<!") && !r.starts_with("<![CDATA[") {
            self.skip_past(">", "an unterminated declaration")?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// An element whose `<` is at the cursor.
    fn element(&mut self, depth: usize) -> Result<Element, XmlError> {
        if depth > DEPTH_MAX {
            return Err(err(self.at, "nesting deeper than the limit"));
        }
        self.count()?;
        self.advance(1); // '<'
        let name = self.name()?;
        let mut e = Element {
            name,
            ..Element::default()
        };
        loop {
            self.skip_ws();
            let r = self.rest();
            if r.starts_with("/>") {
                self.advance(2);
                return Ok(e);
            }
            if r.starts_with('>') {
                self.advance(1);
                break;
            }
            let k = self.name()?;
            self.skip_ws();
            if !self.rest().starts_with('=') {
                return Err(err(self.at, "an attribute without a value"));
            }
            self.advance(1);
            self.skip_ws();
            let q = self
                .rest()
                .chars()
                .next()
                .filter(|c| *c == '"' || *c == '\'')
                .ok_or_else(|| err(self.at, "an unquoted attribute value"))?;
            self.advance(1);
            let body = self.rest();
            let end = body
                .find(q)
                .ok_or_else(|| err(self.at, "an unterminated attribute value"))?;
            let v = unescape(body.get(..end).unwrap_or_default(), self.at)?;
            self.advance(end.saturating_add(1));
            e.attrs.push((k, v));
        }
        // content
        loop {
            let r = self.rest();
            if r.is_empty() {
                return Err(err(self.at, "an element that does not close"));
            }
            if let Some(after) = r.strip_prefix("</") {
                self.advance(2);
                let n = after.find('>').ok_or_else(|| err(self.at, "an unterminated end tag"))?;
                let close = after.get(..n).unwrap_or_default().trim();
                if close != e.name {
                    return Err(err(self.at, "an end tag that closes another element"));
                }
                self.advance(n.saturating_add(1));
                return Ok(e);
            }
            if r.starts_with("<![CDATA[") {
                self.advance(9);
                let body = self.rest();
                let end = body
                    .find("]]>")
                    .ok_or_else(|| err(self.at, "an unterminated CDATA section"))?;
                self.count()?;
                e.children
                    .push(Node::Text(String::from(body.get(..end).unwrap_or_default())));
                self.advance(end.saturating_add(3));
                continue;
            }
            if self.skip_misc()? {
                continue;
            }
            if r.starts_with('<') {
                let child = self.element(depth.saturating_add(1))?;
                e.children.push(Node::Element(child));
                continue;
            }
            let end = r.find('<').unwrap_or(r.len());
            let text = unescape(r.get(..end).unwrap_or_default(), self.at)?;
            self.advance(end);
            if !text.trim().is_empty() {
                self.count()?;
                e.children.push(Node::Text(text));
            }
        }
    }
}

/// Parses a document; the root element.
///
/// # Errors
/// [`XmlError`] when the document is not well formed (as far as this reader checks) or passes a limit.
pub fn parse(bytes: &[u8]) -> Result<Element, XmlError> {
    let text = decode(bytes);
    let mut c = Cursor {
        s: &text,
        at: 0,
        nodes: 0,
    };
    loop {
        c.skip_ws();
        if !c.skip_misc()? {
            break;
        }
    }
    if !c.rest().starts_with('<') {
        return Err(err(c.at, "no root element"));
    }
    let root = c.element(0)?;
    loop {
        c.skip_ws();
        if c.rest().is_empty() {
            return Ok(root);
        }
        if !c.skip_misc()? {
            return Err(err(c.at, "content after the root element"));
        }
    }
}

/// The root element's name from a document's first bytes (a probe's view), without parsing the rest.
#[must_use]
pub fn root_name(head: &[u8]) -> Option<String> {
    let text = decode(head.get(..head.len().min(4096))?);
    let mut c = Cursor {
        s: &text,
        at: 0,
        nodes: 0,
    };
    loop {
        c.skip_ws();
        match c.skip_misc() {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) => return None,
        }
    }
    let r = c.rest();
    if !r.starts_with('<') {
        return None;
    }
    c.advance(1);
    c.name().ok()
}

#[cfg(test)]
mod tests {
    use super::{Node, decode, parse, root_name};

    #[test]
    fn a_manifest_parses_with_entities_cdata_and_comments() {
        let doc = b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n<!-- c --><R a='1' b=\"x &amp; y\"><A>t &lt;1&gt; &#x41;&#66;</A><B/>\
<![CDATA[<raw>]]><C><D>d</D></C></R>\n";
        let r = parse(doc).unwrap();
        assert_eq!(r.name, "R");
        assert_eq!(r.attr("b"), Some("x & y"));
        assert_eq!(r.child_text("a").as_deref(), Some("t <1> AB"));
        assert!(r.child("B").unwrap().children.is_empty());
        assert_eq!(r.path(&["C", "D"]).unwrap().text(), "d");
        assert!(r.children.iter().any(|n| *n == Node::Text("<raw>".into())));
        assert_eq!(root_name(doc).as_deref(), Some("R"));
    }

    #[test]
    fn utf16_with_a_bom_decodes() {
        let mut b = alloc::vec![0xFF, 0xFE];
        for u in "<v>é</v>".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode(&b), "<v>é</v>");
        assert_eq!(parse(&b).unwrap().text(), "é");
    }

    #[test]
    fn broken_documents_are_errors_with_offsets() {
        for bad in [
            &b"<a><b></a>"[..],
            b"<a>",
            b"<a x=1/>",
            b"<a>&bogus;</a>",
            b"<a></a><b/>",
            b"text",
            b"<a><!-- never",
            b"",
        ] {
            assert!(parse(bad).is_err(), "{:?}", core::str::from_utf8(bad));
        }
        let deep: alloc::string::String = core::iter::repeat_n("<a>", 100).collect();
        assert_eq!(
            parse(deep.as_bytes()).unwrap_err().what,
            "nesting deeper than the limit"
        );
    }
}
