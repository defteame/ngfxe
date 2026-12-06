// SPDX-License-Identifier: MPL-2.0

//! An SVG file read as XML into the flat list of its elements in document order ([`read`]): each with its namespace
//! resolved, its attributes' values unescaped, its line, its parent and how far its descendants run, and the character
//! data directly inside it. The profile check ([`super::profile`]) reads a picture with [`Rules::PICTURE`], which refuses
//! what a static picture never holds while it reads; the import of outlines reads a drawing with [`Rules::DRAWING`],
//! which takes a drawing program's file as it comes and reads its shapes.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

/// SVG's namespace.
pub(crate) const SVG: &str = "http://www.w3.org/2000/svg";
/// XLink's namespace (SVG 1.1's `xlink:href`).
pub(crate) const XLINK: &str = "http://www.w3.org/1999/xlink";
/// Inkscape's namespace (its `inkscape:label`, the import's first choice of a shape's name).
pub(crate) const INKSCAPE: &str = "http://www.inkscape.org/namespaces/inkscape";
/// The format's own namespace, its schema's `$id`: an exported drawing's marks of what its path data cannot say
/// (`ngfxe:smooth`, `ngfxe:not-smooth`).
pub(crate) const NGFXE: &str = "https://ngfxe.com/schemas/ngfxe.skin-5.schema.json";

/// The namespace of an element's or an attribute's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ns {
    /// No namespace: an SVG attribute's own (`fill`, `d`).
    None,
    /// SVG's.
    Svg,
    /// XLink's.
    Xlink,
    /// XML's own (`xml:space`).
    Xml,
    /// A namespace declaration (`xmlns`, `xmlns:p`): its local name the prefix it declares, empty for the default.
    Xmlns,
    /// Another namespace, by its name (its URI), or by its prefix where the drawing does not declare it.
    Other(String),
}

/// An attribute of an element.
#[derive(Clone, Debug)]
pub(crate) struct Attr {
    /// Its namespace.
    pub(crate) ns: Ns,
    /// Its local name (`href` of `xlink:href`).
    pub(crate) local: String,
    /// Its name as written (`xlink:href`).
    pub(crate) name: String,
    /// Its value, unescaped and normalised as XML reads an attribute.
    pub(crate) value: String,
}

/// An element.
#[derive(Clone, Debug)]
pub(crate) struct Element {
    /// Its namespace.
    pub(crate) ns: Ns,
    /// Its local name (`rect`).
    pub(crate) local: String,
    /// Its name as written (`svg:rect`).
    pub(crate) name: String,
    /// Its attributes, in the order written.
    pub(crate) attrs: Vec<Attr>,
    /// Its parent's index; `None` for the root.
    pub(crate) parent: Option<usize>,
    /// One past the index of its last descendant: its descendants are the elements from its index + 1 to this.
    pub(crate) end: usize,
    /// The line it starts on, from 1.
    pub(crate) line: u32,
    /// The character data directly inside it, unescaped (a `style` element's CSS, a `title`'s words).
    pub(crate) text: String,
}

impl Element {
    /// The value of its attribute of the namespace `ns` named `local`, if it has it.
    pub(crate) fn attr_in(&self, ns: &Ns, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns == *ns && a.local == local)
            .map(|a| a.value.as_str())
    }

    /// The value of its attribute of no namespace named `local` (`fill`, `d`), if it has it.
    pub(crate) fn attr(&self, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns == Ns::None && a.local == local)
            .map(|a| a.value.as_str())
    }

    /// Whether it is SVG's element `local`.
    pub(crate) fn is(&self, local: &str) -> bool {
        self.ns == Ns::Svg && self.local == local
    }
}

/// How a file is read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rules {
    /// Refuse what a static picture never holds as it is read: a document type, a processing instruction other than
    /// the XML declaration, an encoding other than UTF-8, a prefix not declared, an entity other than XML's own, text
    /// outside the root. Otherwise each is passed over (a value of an unknown entity kept as written).
    pub(crate) strict: bool,
    /// The most elements.
    pub(crate) max_elements: usize,
    /// The deepest an element nests: the root is 1 deep.
    pub(crate) max_depth: usize,
}

impl Rules {
    /// An SVG picture's (`docs/formats/skin.md`, SVG pictures).
    pub(crate) const PICTURE: Rules = Rules {
        strict: true,
        max_elements: super::MAX_ELEMENTS,
        max_depth: super::MAX_DEPTH,
    };

    /// A drawing whose outlines are imported: taken as a drawing program writes it (its document type, its own
    /// namespaces, an entity it declares kept as written), within the same limits.
    pub(crate) const DRAWING: Rules = Rules {
        strict: false,
        ..Rules::PICTURE
    };
}

/// The line of each byte offset, counted as offsets grow.
struct Lines<'a> {
    text: &'a [u8],
    at: usize,
    line: u32,
}

impl Lines<'_> {
    /// The line the byte at `offset` is on (`offset` never less than the one asked before).
    fn of(&mut self, offset: u64) -> u32 {
        let to = usize::try_from(offset).unwrap_or(usize::MAX).min(self.text.len());
        if to > self.at {
            let n = self.text[self.at..to].iter().filter(|&&b| b == b'\n').count();
            self.line = self.line.saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
            self.at = to;
        }
        self.line
    }
}

/// A name split at its colon: its prefix (if any) and its local name.
fn split(name: &str) -> (Option<&str>, &str) {
    match name.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, name),
    }
}

/// A namespace's name as its kind.
fn kind(uri: &str) -> Ns {
    match uri {
        SVG => Ns::Svg,
        XLINK => Ns::Xlink,
        "" => Ns::None,
        other => Ns::Other(other.to_owned()),
    }
}

/// What reading has open: the declarations in scope and the elements not yet closed.
struct Scope {
    /// Each declaration in scope, innermost last: its prefix (empty for the default) and its namespace's name.
    decls: Vec<(String, String)>,
    /// The elements open, innermost last: each one's index and the declarations in scope before it.
    open: Vec<(usize, usize)>,
}

impl Scope {
    /// The namespace a prefix names (`None`: the default); `Err` names a prefix not declared.
    fn resolve(&self, prefix: Option<&str>) -> Result<Ns, String> {
        let p = prefix.unwrap_or("");
        if p == "xml" {
            return Ok(Ns::Xml);
        }
        match self.decls.iter().rev().find(|(q, _)| q == p) {
            Some((_, uri)) => Ok(kind(uri)),
            None if p.is_empty() => Ok(Ns::None),
            None => Err(p.to_owned()),
        }
    }
}

/// The file's elements in document order.
///
/// # Errors
/// What is wrong, in words that follow the file's name (`is not well-formed XML: … (line 4)`, `holds a document type
/// declaration (line 2)…`): XML that is not well formed, more elements than [`Rules::max_elements`], elements nested
/// deeper than [`Rules::max_depth`], no root or more than one; and with [`Rules::strict`], what it refuses.
pub(crate) fn read(text: &str, rules: Rules) -> Result<Vec<Element>, String> {
    let mut lines = Lines {
        text: text.as_bytes(),
        at: 0,
        line: 1,
    };
    let mut r = Reader::from_str(text);
    let mut els: Vec<Element> = Vec::new();
    let mut scope = Scope {
        decls: Vec::new(),
        open: Vec::new(),
    };
    let mut roots = 0usize;
    loop {
        let start = r.buffer_position();
        let ev = match r.read_event() {
            Ok(ev) => ev,
            Err(e) => {
                let line = lines.of(r.error_position());
                return Err(format!("is not well-formed XML: {e} (line {line})"));
            }
        };
        let line = lines.of(start);
        match ev {
            Event::Decl(d) => {
                if let Some(enc) = d.encoding() {
                    let enc = enc.map_err(|e| format!("is not well-formed XML: {e} (line {line})"))?;
                    if rules.strict && !enc.eq_ignore_ascii_case("utf-8") {
                        return Err(format!(
                            "declares the encoding {enc} (line {line}): an SVG picture is UTF-8 text"
                        ));
                    }
                }
            }
            Event::PI(pi) => {
                if rules.strict {
                    let words: String = pi.chars().take(24).collect();
                    return Err(format!(
                        "holds the processing instruction `<?{}…?>` (line {line}): an SVG picture holds none but the \
                         XML declaration",
                        words.trim_end()
                    ));
                }
            }
            Event::DocType(_) => {
                if rules.strict {
                    return Err(format!(
                        "holds a document type declaration (line {line}): an SVG picture declares no document type and \
                         no entity"
                    ));
                }
            }
            Event::Start(e) => {
                let opened = open(&e, line, rules, &mut scope, &mut els, &mut roots)?;
                scope.open.push(opened);
            }
            Event::Empty(e) => {
                // closed as it opens: its declarations leave scope at once
                let (_, mark) = open(&e, line, rules, &mut scope, &mut els, &mut roots)?;
                scope.decls.truncate(mark);
            }
            Event::End(_) => {
                if let Some((i, mark)) = scope.open.pop() {
                    let n = els.len();
                    if let Some(el) = els.get_mut(i) {
                        el.end = n;
                    }
                    scope.decls.truncate(mark);
                }
            }
            Event::Text(t) => {
                let s = t.xml10_content();
                push_text(&mut els, &scope, &s, rules, line)?;
            }
            Event::CData(c) => {
                let s = c.into_inner();
                push_text(&mut els, &scope, &s, rules, line)?;
            }
            Event::GeneralRef(g) => {
                let resolved: Option<String> = if g.is_char_ref() {
                    g.resolve_char_ref().ok().flatten().map(String::from)
                } else {
                    quick_xml::escape::resolve_predefined_entity(&g).map(str::to_owned)
                };
                match resolved {
                    Some(s) => push_text(&mut els, &scope, &s, rules, line)?,
                    None if rules.strict => {
                        return Err(format!(
                            "refers to the entity `&{};` (line {line}), which an SVG picture cannot declare",
                            &*g
                        ));
                    }
                    None => {}
                }
            }
            Event::Comment(_) => {}
            Event::Eof => break,
        }
    }
    if let Some(&(i, _)) = scope.open.last() {
        let (name, line) = els.get(i).map_or(("", 0), |e| (e.name.as_str(), e.line));
        return Err(format!(
            "is not well-formed XML: its element `{name}` (line {line}) is not closed"
        ));
    }
    if els.is_empty() {
        return Err("holds no element: it is not an SVG drawing".to_owned());
    }
    Ok(els)
}

/// Character data added to the element open, or, outside the root, refused where it is more than white space.
fn push_text(els: &mut [Element], scope: &Scope, s: &str, rules: Rules, line: u32) -> Result<(), String> {
    match scope.open.last() {
        Some(&(i, _)) => {
            if let Some(el) = els.get_mut(i) {
                el.text.push_str(s);
            }
            Ok(())
        }
        None if rules.strict && !s.trim().is_empty() => {
            // the line of its first character that is not white space
            let lead = &s[..s.len() - s.trim_start().len()];
            let line = line.saturating_add(u32::try_from(lead.matches('\n').count()).unwrap_or(u32::MAX));
            Err(format!("holds text outside its root element (line {line})"))
        }
        None => Ok(()),
    }
}

/// An element opened: its declarations brought into scope, its name and attributes resolved, the limits held. Its
/// index, and the declarations in scope before its own (what closing it returns to).
fn open(
    e: &BytesStart<'_>,
    line: u32,
    rules: Rules,
    scope: &mut Scope,
    els: &mut Vec<Element>,
    roots: &mut usize,
) -> Result<(usize, usize), String> {
    let name = e.name().as_ref().to_owned();
    if els.len() >= rules.max_elements {
        return Err(format!(
            "holds more than {} elements: an SVG drawing holds at most that many",
            thousands(rules.max_elements)
        ));
    }
    let depth = scope.open.len() + 1;
    if depth > rules.max_depth {
        return Err(format!(
            "nests its elements more than {} deep, its `{name}` (line {line}) among them",
            rules.max_depth
        ));
    }
    if scope.open.is_empty() {
        *roots += 1;
        if *roots > 1 {
            return Err(format!(
                "is not well-formed XML: its element `{name}` (line {line}) is a second root"
            ));
        }
    }
    // the attributes as written, their values unescaped
    let mut raw: Vec<(String, String)> = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|err| format!("is not well-formed XML: {err} (line {line})"))?;
        let key = a.key.as_ref().to_owned();
        let value = match a.normalized_value(XmlVersion::Implicit1_0) {
            Ok(v) => v.into_owned(),
            Err(err) if rules.strict => {
                return Err(format!(
                    "gives its `{name}` (line {line}) the attribute `{key}` whose value XML cannot read: {err}"
                ));
            }
            Err(_) => a.value.into_owned(),
        };
        raw.push((key, value));
    }
    // its declarations first: they name its own name's and its attributes' namespaces
    let mark = scope.decls.len();
    for (k, v) in &raw {
        if k == "xmlns" {
            scope.decls.push((String::new(), v.clone()));
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            scope.decls.push((p.to_owned(), v.clone()));
        }
    }
    let undeclared = |p: String| format!("uses the prefix `{p}` (line {line}), which it does not declare");
    let (prefix, local) = split(&name);
    let ns = match scope.resolve(prefix) {
        Ok(ns) => ns,
        Err(p) if rules.strict => return Err(undeclared(p)),
        Err(p) => Ns::Other(p),
    };
    let mut attrs = Vec::with_capacity(raw.len());
    for (k, value) in raw {
        let (ns, local) = if k == "xmlns" {
            (Ns::Xmlns, String::new())
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            (Ns::Xmlns, p.to_owned())
        } else {
            match split(&k) {
                (None, l) => (Ns::None, l.to_owned()),
                (Some(p), l) => match scope.resolve(Some(p)) {
                    Ok(ns) => (ns, l.to_owned()),
                    Err(p) if rules.strict => return Err(undeclared(p)),
                    Err(p) => (Ns::Other(p), l.to_owned()),
                },
            }
        };
        attrs.push(Attr {
            ns,
            local,
            name: k,
            value,
        });
    }
    let i = els.len();
    els.push(Element {
        ns,
        local: local.to_owned(),
        name: name.clone(),
        attrs,
        parent: scope.open.last().map(|&(p, _)| p),
        end: i + 1,
        line,
        text: String::new(),
    });
    Ok((i, mark))
}

/// A count with its thousands apart: `50,000`.
pub(crate) fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
