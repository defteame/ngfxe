// SPDX-License-Identifier: MPL-2.0

//! A picture's CSS, held to the profile (`docs/formats/skin.md`, SVG pictures): a `style` element's rules and a
//! `style` attribute's declarations set the paint and look properties alone ([`PAINT`]), hold no at-rule (`@import`,
//! `@font-face` and the rest), and name nothing but an element of the same file (`url(#id)`). A value calls colour and
//! arithmetic functions besides ([`FUNCTIONS`]); a CSS escape (`\`) is refused, since it could spell any of these.
//!
//! Each fault ([`Fault`]) is said with where the CSS is: `sets `transform` in the style of its `rect` (line 4): a
//! picture's CSS sets paint and look alone …`.

/// The paint and look properties: the attributes a picture may give, and the only properties its CSS may set.
pub(crate) const PAINT: &[&str] = &[
    "fill",
    "fill-opacity",
    "fill-rule",
    "stroke",
    "stroke-width",
    "stroke-opacity",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "opacity",
    "color",
    "display",
    "visibility",
    "clip-path",
    "clip-rule",
    "mask",
    "paint-order",
    "vector-effect",
    "shape-rendering",
    "image-rendering",
    "stop-color",
    "stop-opacity",
    "offset",
    "marker-start",
    "marker-mid",
    "marker-end",
];

/// The functions a value may call besides `url(#id)`: colours and arithmetic, none of which loads anything.
pub(crate) const FUNCTIONS: &[&str] = &[
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "calc",
    "min",
    "max",
    "clamp",
];

/// What is wrong with a piece of CSS: what it does, and why a picture's may not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fault {
    /// What it does (`sets `transform``).
    pub(crate) what: String,
    /// Why not (`a picture's CSS sets paint and look alone`); empty where what it does says it.
    pub(crate) why: String,
}

impl Fault {
    fn new(what: impl Into<String>, why: impl Into<String>) -> Fault {
        Fault {
            what: what.into(),
            why: why.into(),
        }
    }

    /// Its words, with where the CSS is between what and why: `sets `x` in the style of its `rect` (line 4): …`.
    pub(crate) fn at(&self, place: &str) -> String {
        if self.why.is_empty() {
            format!("{} {place}", self.what)
        } else {
            format!("{} {place}: {}", self.what, self.why)
        }
    }
}

/// The CSS with its comments taken out (each left as a space).
fn uncommented(css: &str) -> Result<String, Fault> {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        out.push(' ');
        let after = &rest[i + 2..];
        let Some(j) = after.find("*/") else {
            return Err(Fault::new("holds a comment that is not closed", ""));
        };
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    if out.contains('\\') {
        return Err(Fault::new(
            "holds a CSS escape (`\\`)",
            "a picture's CSS is written plainly",
        ));
    }
    Ok(out)
}

/// The end of a string that starts at `s[0]` (a quote): the index just past its closing quote.
fn string_end(s: &[u8]) -> Result<usize, Fault> {
    let q = s.first().copied().unwrap_or(b'"');
    s.iter()
        .skip(1)
        .position(|&b| b == q)
        .map(|p| p + 2)
        .ok_or_else(|| Fault::new("holds a string that is not closed", ""))
}

/// A `style` element's style sheet: rules of declarations, no at-rule, no rule inside a rule. Each `url(#id)`'s id is
/// added to `refs`.
///
/// # Errors
/// The first fault.
pub(crate) fn sheet(css: &str, refs: &mut Vec<String>) -> Result<(), Fault> {
    let css = uncommented(css)?;
    let b = css.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => i += string_end(&b[i..])?,
            b'@' => return Err(at_rule(&css[i..])),
            b'{' => {
                // the rule's declarations, to its `}`
                let start = i + 1;
                let mut j = start;
                loop {
                    match b.get(j) {
                        None => return Err(Fault::new("holds a rule that is not closed (`{` with no `}`)", "")),
                        Some(b'"' | b'\'') => j += string_end(&b[j..])?,
                        Some(b'{') => {
                            return Err(Fault::new("holds a rule inside a rule", "a picture's CSS nests none"));
                        }
                        Some(b'@') => return Err(at_rule(&css[j..])),
                        Some(b'}') => break,
                        Some(_) => j += 1,
                    }
                }
                declarations(&css[start..j], refs)?;
                i = j + 1;
            }
            b'}' => return Err(Fault::new("holds a `}` that closes no rule", "")),
            _ => i += 1,
        }
    }
    Ok(())
}

/// The words for an at-rule found at `s[0]`.
fn at_rule(s: &str) -> Fault {
    let name: String = s
        .chars()
        .skip(1)
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    Fault::new(
        format!("holds the at-rule `@{name}`"),
        "a picture's CSS holds rules of declarations alone",
    )
}

/// `s` cut at each `sep` that lies outside strings and brackets.
fn split_outside(s: &str, sep: u8) -> Result<Vec<&str>, Fault> {
    let b = s.as_bytes();
    let mut parts = Vec::new();
    let (mut depth, mut from, mut i) = (0usize, 0usize, 0usize);
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => {
                i += string_end(&b[i..])?;
                continue;
            }
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            c if c == sep && depth == 0 => {
                parts.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&s[from..]);
    Ok(parts)
}

/// A `style` attribute's declarations (or a rule's): each sets one of [`PAINT`] to a value [`value`] takes.
///
/// # Errors
/// The first fault.
pub(crate) fn declarations(css: &str, refs: &mut Vec<String>) -> Result<(), Fault> {
    let css = uncommented(css)?;
    for d in split_outside(&css, b';')? {
        let d = d.trim();
        if d.is_empty() {
            continue;
        }
        let Some((name, v)) = d.split_once(':') else {
            return Err(Fault::new(format!("holds `{d}`"), "a declaration is `property: value`"));
        };
        let name = name.trim().to_ascii_lowercase();
        if !PAINT.contains(&name.as_str()) {
            return Err(Fault::new(
                format!("sets `{name}`"),
                "a picture's CSS sets paint and look alone (`fill`, `stroke`, `opacity` and their kin)",
            ));
        }
        value(v, refs)?;
    }
    Ok(())
}

/// A value of a paint or look property, in CSS or as an attribute: its functions [`FUNCTIONS`] and `url(#id)` alone.
/// Each `url(#id)`'s id is added to `refs`.
///
/// # Errors
/// The first fault.
pub(crate) fn value(v: &str, refs: &mut Vec<String>) -> Result<(), Fault> {
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => i += string_end(&b[i..])?,
            c if c.is_ascii_alphabetic() || c == b'-' || c == b'_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-' || b[i] == b'_') {
                    i += 1;
                }
                if b.get(i) != Some(&b'(') {
                    continue;
                }
                let f = v[start..i].to_ascii_lowercase();
                if f == "url" {
                    i = url(v, i + 1, refs)?;
                } else if !FUNCTIONS.contains(&f.as_str()) {
                    return Err(Fault::new(
                        format!("calls `{f}()`"),
                        "a picture's values are colours, numbers and `url(#id)`",
                    ));
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    Ok(())
}

/// A `url(` whose argument starts at `v[from]`: its reference read (`#id` alone), the index past its `)`.
fn url(v: &str, from: usize, refs: &mut Vec<String>) -> Result<usize, Fault> {
    let b = v.as_bytes();
    let mut i = from;
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    let (target, after) = match b.get(i) {
        Some(b'"' | b'\'') => {
            let end = i + string_end(&b[i..])?;
            (&v[i + 1..end - 1], end)
        }
        _ => {
            let end = v[i..].find(')').map_or(v.len(), |p| i + p);
            (&v[i..end], end)
        }
    };
    let mut j = after;
    while b.get(j).is_some_and(u8::is_ascii_whitespace) {
        j += 1;
    }
    if b.get(j) != Some(&b')') {
        return Err(Fault::new("holds a `url(` that is not closed", ""));
    }
    let target = target.trim();
    match target.strip_prefix('#') {
        Some(id) if !id.is_empty() => {
            refs.push(id.to_owned());
            Ok(j + 1)
        }
        _ => Err(Fault::new(
            format!("names `url({target})`"),
            "a picture's `url()` names an element of the same file, `url(#id)`",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl(css: &str) -> Result<Vec<String>, String> {
        let mut refs = Vec::new();
        declarations(css, &mut refs).map(|()| refs).map_err(|f| f.at("in X"))
    }

    fn sheet_refs(css: &str) -> Result<Vec<String>, String> {
        let mut refs = Vec::new();
        sheet(css, &mut refs).map(|()| refs).map_err(|f| f.at("in X"))
    }

    #[test]
    fn paint_and_look_are_set_and_url_names_an_element() {
        assert_eq!(
            decl("fill: url(#g1) #fff; stroke:rgb(1 2 3 / 50%);stroke-width:calc(2px + 1px) ; opacity:.5;").unwrap(),
            ["g1"]
        );
        assert_eq!(
            decl("fill:url( '#a b' ) !important; mask: URL(\"#m\")").unwrap(),
            ["a b", "m"]
        );
        assert_eq!(decl("/* a comment */ fill: none").unwrap(), Vec::<String>::new());
        assert_eq!(
            sheet_refs(".k, #x > path { fill: url(#p); } path[id='a;b'] {stroke: none}").unwrap(),
            ["p"]
        );
    }

    #[test]
    fn what_css_may_not_do_is_said() {
        let e = |css: &str| decl(css).unwrap_err();
        assert_eq!(
            e("font-family: serif"),
            "sets `font-family` in X: a picture's CSS sets paint and look alone (`fill`, `stroke`, `opacity` and \
             their kin)"
        );
        assert!(e("transform: rotate(4deg)").starts_with("sets `transform` in X"));
        assert!(e("--x: 1").starts_with("sets `--x` in X"));
        assert_eq!(
            e("fill: url(https://example.org/x.svg#g)"),
            "names `url(https://example.org/x.svg#g)` in X: a picture's `url()` names an element of the same file, \
             `url(#id)`"
        );
        assert!(e("fill: url(x.svg#g)").starts_with("names `url(x.svg#g)` in X"));
        assert!(e("fill: url(#)").starts_with("names `url(#)` in X"));
        assert_eq!(
            e("fill: image-set('a.png' 1x)"),
            "calls `image-set()` in X: a picture's values are colours, numbers and `url(#id)`"
        );
        assert!(e("fill: src('a.png')").starts_with("calls `src()` in X"));
        assert_eq!(
            e("fill: u\\72l(x.png)"),
            "holds a CSS escape (`\\`) in X: a picture's CSS is written plainly"
        );
        assert_eq!(e("fill"), "holds `fill` in X: a declaration is `property: value`");
        assert_eq!(e("fill: url(#a"), "holds a `url(` that is not closed in X");
        assert_eq!(e("fill: 'a"), "holds a string that is not closed in X");
        assert_eq!(e("fill: red /* b"), "holds a comment that is not closed in X");
        let s = |css: &str| sheet_refs(css).unwrap_err();
        assert_eq!(
            s("@import url(x.css); path { fill: red }"),
            "holds the at-rule `@import` in X: a picture's CSS holds rules of declarations alone"
        );
        assert!(s("path { fill: red } @font-face { src: url(f.woff) }").starts_with("holds the at-rule `@font-face`"));
        assert!(s("path { @media print { } }").starts_with("holds the at-rule `@media`"));
        assert_eq!(
            s("g { path { fill: red } }"),
            "holds a rule inside a rule in X: a picture's CSS nests none"
        );
        assert_eq!(
            s("g { fill: red"),
            "holds a rule that is not closed (`{` with no `}`) in X"
        );
        assert_eq!(s("fill: red }"), "holds a `}` that closes no rule in X");
        assert!(s("path { animation: spin 1s }").starts_with("sets `animation`"));
        // an at sign in a string is a string's
        assert!(sheet_refs("path[id='@x'] { fill: red }").is_ok());
    }
}
