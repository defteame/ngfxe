// SPDX-License-Identifier: MPL-2.0

//! A small element tree, written as XML text or compiled to WBXML. The renderers ([`crate::render`]) build it, and an
//! upstream WML deck is read into it before it is compiled for a WSP browser.
//!
//! WBXML (WAP-192 §5; WML's tokens from WAP-191 §14): version 1.3, public identifier 0x04 (`-//WAPFORUM//DTD WML
//! 1.1//EN`), charset 106 (UTF-8), no string table. A tag's token has bit 6 set when it has content and bit 7 when it
//! has attributes, each closed by `END`. Text and attribute values are inline strings (`STR_I`); a variable reference
//! `$(name)` is `EXT_I_2` (no transformation, WAP-191 §14.1.1, table 4) and `$$` is a `$` \[D: WAP-191 §10.3.2, the
//! text form's escape\]. A tag or attribute without a WML token is left out, a tag's content kept: the phone's browser
//! would ignore it \[S\].
//!
//! The tree holds WML's own text (`$$` a dollar, `$(name)` a variable), so a renderer doubles every `$` of a
//! document's text first ([`dollars`]).

use alloc::string::String;
use alloc::vec::Vec;

/// A node.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Node {
    /// An element.
    El(El),
    /// Text (unescaped).
    Text(String),
}

/// An element.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct El {
    /// Its name.
    pub name: String,
    /// Its attributes, in order (values unescaped).
    pub attrs: Vec<(String, String)>,
    /// Its children.
    pub kids: Vec<Node>,
}

impl El {
    /// An element named `name`.
    #[must_use]
    pub fn new(name: &str) -> El {
        El {
            name: String::from(name),
            attrs: Vec::new(),
            kids: Vec::new(),
        }
    }

    /// With an attribute.
    #[must_use]
    pub fn attr(mut self, k: &str, v: &str) -> El {
        self.attrs.push((String::from(k), String::from(v)));
        self
    }

    /// With a child element.
    #[must_use]
    pub fn kid(mut self, e: El) -> El {
        self.kids.push(Node::El(e));
        self
    }

    /// With text.
    #[must_use]
    pub fn text(mut self, t: &str) -> El {
        self.kids.push(Node::Text(String::from(t)));
        self
    }

    /// Appends a child element.
    pub fn push(&mut self, e: El) {
        self.kids.push(Node::El(e));
    }

    /// Appends text, joined to a trailing text node.
    pub(crate) fn push_text(&mut self, t: &str) {
        if let Some(Node::Text(s)) = self.kids.last_mut() {
            s.push_str(t);
        } else {
            self.kids.push(Node::Text(String::from(t)));
        }
    }
}

/// Appends `s` escaped for XML (`&`, `<`, `>`, `"`, `'`), each character first folded as the phone draws it
/// ([`crate::charset::for_phone`]); WML's `$` is left to [`dollars`].
pub fn escape(o: &mut String, s: &str) {
    for c in s.chars().filter_map(crate::charset::for_phone) {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
}

/// Text for a WML tree: every `$` doubled (WML's escape for a literal dollar).
#[must_use]
pub fn dollars(s: &str) -> String {
    s.replace('$', "$$")
}

/// Appends `e` as XML text.
pub fn write(o: &mut String, e: &El) {
    o.push('<');
    o.push_str(&e.name);
    for (k, v) in &e.attrs {
        o.push(' ');
        o.push_str(k);
        o.push_str("=\"");
        escape(o, v);
        o.push('"');
    }
    if e.kids.is_empty() {
        o.push_str("/>");
        return;
    }
    o.push('>');
    for k in &e.kids {
        match k {
            Node::El(c) => write(o, c),
            Node::Text(t) => escape(o, t),
        }
    }
    o.push_str("</");
    o.push_str(&e.name);
    o.push('>');
}

// ---- WBXML --------------------------------------------------------------------------------------------------------

const END: u8 = 0x01;
const STR_I: u8 = 0x03;
const EXT_I_2: u8 = 0x42;
const CONTENT: u8 = 0x40;
const ATTRS: u8 = 0x80;

/// WML's tag tokens (WAP-191 table 5).
const TAGS: &[(&str, u8)] = &[
    ("a", 0x1C),
    ("td", 0x1D),
    ("tr", 0x1E),
    ("table", 0x1F),
    ("p", 0x20),
    ("postfield", 0x21),
    ("anchor", 0x22),
    ("access", 0x23),
    ("b", 0x24),
    ("big", 0x25),
    ("br", 0x26),
    ("card", 0x27),
    ("do", 0x28),
    ("em", 0x29),
    ("fieldset", 0x2A),
    ("go", 0x2B),
    ("head", 0x2C),
    ("i", 0x2D),
    ("img", 0x2E),
    ("input", 0x2F),
    ("meta", 0x30),
    ("noop", 0x31),
    ("prev", 0x32),
    ("onevent", 0x33),
    ("optgroup", 0x34),
    ("option", 0x35),
    ("refresh", 0x36),
    ("select", 0x37),
    ("small", 0x38),
    ("strong", 0x39),
    ("template", 0x3B),
    ("timer", 0x3C),
    ("u", 0x3D),
    ("setvar", 0x3E),
    ("wml", 0x3F),
    ("pre", 0x1B),
];

/// WML's attribute start tokens without a value prefix (WAP-191 table 6).
const ATTR_NAMES: &[(&str, u8)] = &[
    ("accept-charset", 0x05),
    ("align", 0x52),
    ("alt", 0x0C),
    ("content", 0x0D),
    ("domain", 0x0F),
    ("format", 0x12),
    ("height", 0x13),
    ("hspace", 0x14),
    ("ivalue", 0x15),
    ("iname", 0x16),
    ("label", 0x18),
    ("localsrc", 0x19),
    ("maxlength", 0x1A),
    ("name", 0x21),
    ("onpick", 0x24),
    ("onenterbackward", 0x25),
    ("onenterforward", 0x26),
    ("ontimer", 0x27),
    ("path", 0x2A),
    ("scheme", 0x2E),
    ("size", 0x31),
    ("src", 0x32),
    ("tabindex", 0x35),
    ("title", 0x36),
    ("type", 0x37),
    ("href", 0x4A),
    ("value", 0x4D),
    ("vspace", 0x4E),
    ("width", 0x4F),
    ("xml:lang", 0x50),
    ("columns", 0x53),
    ("class", 0x54),
    ("id", 0x55),
    ("http-equiv", 0x5A),
    ("accesskey", 0x5E),
    ("enctype", 0x5F),
];

/// WML's attribute start tokens that carry their value (WAP-191 table 6): attribute, value, token.
const ATTR_VALUES: &[(&str, &str, u8)] = &[
    ("align", "bottom", 0x06),
    ("align", "center", 0x07),
    ("align", "left", 0x08),
    ("align", "middle", 0x09),
    ("align", "right", 0x0A),
    ("align", "top", 0x0B),
    ("emptyok", "false", 0x10),
    ("emptyok", "true", 0x11),
    ("method", "get", 0x1B),
    ("method", "post", 0x1C),
    ("mode", "nowrap", 0x1D),
    ("mode", "wrap", 0x1E),
    ("multiple", "false", 0x1F),
    ("multiple", "true", 0x20),
    ("newcontext", "false", 0x22),
    ("newcontext", "true", 0x23),
    ("optional", "false", 0x28),
    ("optional", "true", 0x29),
    ("sendreferer", "false", 0x2F),
    ("sendreferer", "true", 0x30),
    ("ordered", "true", 0x33),
    ("ordered", "false", 0x34),
    ("type", "accept", 0x38),
    ("type", "delete", 0x39),
    ("type", "help", 0x3A),
    ("type", "password", 0x3B),
    ("type", "onpick", 0x3C),
    ("type", "onenterbackward", 0x3D),
    ("type", "onenterforward", 0x3E),
    ("type", "ontimer", 0x3F),
    ("type", "options", 0x45),
    ("type", "prev", 0x46),
    ("type", "reset", 0x47),
    ("type", "text", 0x48),
    ("forua", "false", 0x56),
    ("forua", "true", 0x57),
    ("enctype", "application/x-www-form-urlencoded", 0x60),
    ("enctype", "multipart/form-data", 0x61),
    ("xml:space", "preserve", 0x62),
    ("xml:space", "default", 0x63),
    ("cache-control", "no-cache", 0x64),
];

/// Attribute start tokens that carry a prefix of their value (WAP-191 table 6): attribute, prefix, token.
const ATTR_PREFIXES: &[(&str, &str, u8)] = &[
    ("href", "http://", 0x4B),
    ("href", "https://", 0x4C),
    ("src", "http://", 0x58),
    ("src", "https://", 0x59),
];

fn tag_token(name: &str) -> Option<u8> {
    TAGS.iter().find(|&&(n, _)| n == name).map(|&(_, t)| t)
}

/// Appends `s` compiled: inline strings, with variable references (`$(name)`, `$name`, `$(name:conv)`) as `EXT_I_2`
/// and `$$` as `$` (the text form's escapes, WAP-191 §10.3).
fn wbxml_text(o: &mut Vec<u8>, s: &str) {
    let folded = crate::charset::fold(s);
    let s = folded.as_str();
    let b = s.as_bytes();
    let mut run: Vec<u8> = Vec::new();
    let flush = |o: &mut Vec<u8>, run: &mut Vec<u8>| {
        if !run.is_empty() {
            o.push(STR_I);
            o.extend(run.iter().copied().filter(|&c| c != 0));
            o.push(0);
            run.clear();
        }
    };
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'$' {
            run.push(b[i]);
            i += 1;
            continue;
        }
        if b.get(i + 1) == Some(&b'$') {
            run.push(b'$');
            i += 2;
            continue;
        }
        let (name, next) = if b.get(i + 1) == Some(&b'(') {
            match b[i + 2..].iter().position(|&c| c == b')') {
                Some(e) => {
                    let inner = &s[i + 2..i + 2 + e];
                    (inner.split(':').next().unwrap_or("").trim(), i + 3 + e)
                }
                None => ("", b.len()),
            }
        } else {
            let e = b[i + 1..]
                .iter()
                .position(|&c| !(c.is_ascii_alphanumeric() || c == b'_'))
                .map_or(b.len(), |p| i + 1 + p);
            (&s[i + 1..e], e)
        };
        if name.is_empty() {
            run.push(b'$');
            i += 1;
            continue;
        }
        flush(o, &mut run);
        o.push(EXT_I_2);
        o.extend_from_slice(name.as_bytes());
        o.push(0);
        i = next;
    }
    flush(o, &mut run);
}

/// Appends an attribute as WML tokens: one token for name and value; else one for the name and a value prefix, the rest
/// as text; else the name's token and the value as text. Dropped when WML has no token for it.
fn wbxml_attr(o: &mut Vec<u8>, name: &str, v: &str) {
    if let Some(&(_, _, t)) = ATTR_VALUES
        .iter()
        .find(|&&(n, val, _)| n == name && val.eq_ignore_ascii_case(v))
    {
        o.push(t);
        return;
    }
    if let Some(&(_, p, t)) = ATTR_PREFIXES
        .iter()
        // a value whose first bytes end inside a character matches no (ASCII) prefix (fuzz finding: cutting there
        // panicked)
        .find(|&&(n, p, _)| n == name && v.len() > p.len() && v.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)))
    {
        o.push(t);
        wbxml_text(o, &v[p.len()..]);
        return;
    }
    if let Some(&(_, t)) = ATTR_NAMES.iter().find(|&&(n, _)| n == name) {
        o.push(t);
        if v.is_empty() {
            // an empty value as an empty inline string: RM-37 03.10's browser hid an option whose `value` token had no
            // string after it [C: the form page]
            o.extend_from_slice(&[STR_I, 0]);
        } else {
            wbxml_text(o, v);
        }
    }
}

/// The content of `e`, compiled.
fn wbxml_kids(o: &mut Vec<u8>, e: &El) {
    for k in &e.kids {
        match k {
            Node::El(c) => wbxml_el(o, c),
            Node::Text(s) => wbxml_text(o, s),
        }
    }
}

fn wbxml_el(o: &mut Vec<u8>, e: &El) {
    let Some(t) = tag_token(&e.name) else {
        // a tag WML has no token for: its content alone
        wbxml_kids(o, e);
        return;
    };
    let mut attrs = Vec::new();
    for (k, v) in &e.attrs {
        wbxml_attr(&mut attrs, k, v);
    }
    let mut tok = t;
    if !attrs.is_empty() {
        tok |= ATTRS;
    }
    if !e.kids.is_empty() {
        tok |= CONTENT;
    }
    o.push(tok);
    if !attrs.is_empty() {
        o.extend_from_slice(&attrs);
        o.push(END);
    }
    if !e.kids.is_empty() {
        wbxml_kids(o, e);
        o.push(END);
    }
}

/// The deck `wml` (the `wml` element) compiled: WBXML 1.3, WML 1.1, UTF-8, no string table.
#[must_use]
pub fn wbxml(wml: &El) -> Vec<u8> {
    let mut o = Vec::with_capacity(512);
    o.extend_from_slice(&[0x03, 0x04, 0x6A, 0x00]);
    wbxml_el(&mut o, wml);
    o
}

/// The length `e` takes compiled (without the document's header).
#[must_use]
pub(crate) fn wbxml_len(e: &El) -> usize {
    let mut o = Vec::new();
    wbxml_el(&mut o, e);
    o.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wap_191s_example_compiles_but_for_its_string_table() {
        // WAP-191 §14.4's deck (its string table's references here as inline strings)
        let deck = El::new("wml").kid(
            El::new("card").attr("id", "abc").attr("ordered", "true").kid(
                El::new("p")
                    .kid(
                        El::new("do")
                            .attr("type", "accept")
                            .kid(El::new("go").attr("href", "http://xyz.org/s")),
                    )
                    .text(" X: $(X)")
                    .kid(El::new("br"))
                    .text(" Y: $(Y)")
                    .kid(El::new("br"))
                    .text(" Enter name: ")
                    .kid(El::new("input").attr("type", "text").attr("name", "N")),
            ),
        );
        let w = wbxml(&deck);
        let want: &[u8] = &[
            0x03, 0x04, 0x6A, 0x00, 0x7F, 0xE7, 0x55, 0x03, b'a', b'b', b'c', 0x00, 0x33, 0x01, 0x60, 0xE8, 0x38, 0x01,
            0xAB, 0x4B, 0x03, b'x', b'y', b'z', b'.', b'o', b'r', b'g', b'/', b's', 0x00, 0x01, 0x01, 0x03, b' ', b'X',
            b':', b' ', 0x00, 0x42, b'X', 0x00, 0x26, 0x03, b' ', b'Y', b':', b' ', 0x00, 0x42, b'Y', 0x00, 0x26, 0x03,
            b' ', b'E', b'n', b't', b'e', b'r', b' ', b'n', b'a', b'm', b'e', b':', b' ', 0x00, 0xAF, 0x48, 0x21, 0x03,
            b'N', 0x00, 0x01, 0x01, 0x01, 0x01,
        ];
        assert_eq!(w, want);
    }

    #[test]
    fn text_escapes() {
        let mut s = String::new();
        write(
            &mut s,
            &El::new("p")
                .text(&dollars("a<b & $5"))
                .kid(El::new("postfield").attr("name", "q").attr("value", "$(v1)")),
        );
        assert_eq!(s, "<p>a&lt;b &amp; $$5<postfield name=\"q\" value=\"$(v1)\"/></p>");
        let mut o = Vec::new();
        wbxml_text(&mut o, "5$$ $x y");
        assert_eq!(o, [STR_I, b'5', b'$', b' ', 0, EXT_I_2, b'x', 0, STR_I, b' ', b'y', 0]);
    }
}
