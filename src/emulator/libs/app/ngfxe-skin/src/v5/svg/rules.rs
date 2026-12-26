// SPDX-License-Identifier: MPL-2.0

//! The static SVG profile (`docs/formats/skin.md`, SVG pictures): what an SVG picture may hold, checked in document
//! order, the first fault said in words that follow the picture's name ([`profile`](super::profile)).

use std::collections::BTreeMap;

use ngfxe_bytes::base64::unbase64_forgiving;

use super::MAX_USE_DEPTH;
use super::css;
use super::xml::{self, Element, Ns, Rules};
use crate::image::Format;
use crate::v5::{MAX_SIDE_PIXELS as MAX_SIDE, MAX_SVG_BYTES};

/// The elements a picture may hold (the root `svg` alone among the first).
const ELEMENTS: &[&str] = &[
    // structure
    "g",
    "defs",
    "symbol",
    "use",
    "title",
    "desc",
    // shapes
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    // paint
    "linearGradient",
    "radialGradient",
    "stop",
    "pattern",
    "clipPath",
    "mask",
    "marker",
    // pictures
    "image",
    // style
    "style",
];

/// The attributes of no namespace a picture's elements may give, besides the paint and look ones ([`css::PAINT`]) and
/// `href`.
const ATTRIBUTES: &[&str] = &[
    // core
    "id",
    "class",
    "style",
    "version",
    // the root, and patterns, markers and symbols
    "viewBox",
    "width",
    "height",
    "preserveAspectRatio",
    // geometry
    "x",
    "y",
    "rx",
    "ry",
    "cx",
    "cy",
    "r",
    "x1",
    "y1",
    "x2",
    "y2",
    "points",
    "d",
    "pathLength",
    "transform",
    // gradients and patterns
    "gradientUnits",
    "gradientTransform",
    "spreadMethod",
    "fx",
    "fy",
    "fr",
    "patternUnits",
    "patternContentUnits",
    "patternTransform",
    // clips, masks and markers
    "clipPathUnits",
    "maskUnits",
    "maskContentUnits",
    "markerWidth",
    "markerHeight",
    "markerUnits",
    "refX",
    "refY",
    "orient",
];

/// The elements that refer to another by `href`: `use`, gradients, patterns, and `image` (to its embedded picture).
const HREF: &[&str] = &["use", "linearGradient", "radialGradient", "pattern", "image"];

/// The namespaces a picture may declare: SVG's and XLink's.
const NAMESPACES: &[&str] = &[xml::SVG, xml::XLINK];

/// "a" or "an" before an element's name in backticks.
fn article(name: &str) -> &'static str {
    let vowel = name.chars().next().is_some_and(|c| "aeiouAEIOU".contains(c));
    if vowel && name != "use" { "an" } else { "a" }
}

/// Why an element a picture may not hold is refused.
fn refused_element(name: &str) -> &'static str {
    match name {
        "script" => ": an SVG picture is a static drawing, with no script",
        "foreignObject" => ": an SVG picture holds SVG alone",
        "a" => ": an SVG picture links nowhere",
        "animate" | "animateMotion" | "animateTransform" | "set" | "discard" | "mpath" => {
            ": an SVG picture is a still drawing"
        }
        "text" | "tspan" | "textPath" => {
            ": a drawing's lettering is saved as paths, since fonts differ from one computer to another"
        }
        f if f == "filter" || f.starts_with("fe") => ": an SVG picture takes no filter",
        _ => ", which an SVG picture may not hold",
    }
}

/// The numbers of an SVG list, as the outline import reads them.
fn numbers(s: &str) -> Option<Vec<f64>> {
    super::transform::numbers(s)
}

/// A number as SVG writes it (`624`, `-0.5`, `.5`, `1e3`); `None` for anything else.
pub(super) fn number(t: &str) -> Option<f64> {
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) {
        return None;
    }
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// A whole number from 1 to [`MAX_SIDE`].
fn side(x: f64) -> Option<u16> {
    if x.fract() == 0.0 && (1.0..=f64::from(MAX_SIDE)).contains(&x) {
        // whole and in range: exact
        Some(x as u16)
    } else {
        None
    }
}

/// The picture's size, `[W, H]`, from its root: `viewBox="0 0 W H"`, and `width` and `height` W and H (bare or `px`).
///
/// # Errors
/// What is wrong with the root's size, in words that follow the picture's name.
fn root_size(root: &Element) -> Result<[u16; 2], String> {
    let Some(vb) = root.attr("viewBox") else {
        return Err(
            "gives its root no `viewBox`: an SVG picture's root gives `viewBox=\"0 0 W H\"`, its size in pixels"
                .to_owned(),
        );
    };
    let n = numbers(vb).unwrap_or_default();
    let [x, y, w, h] = n.as_slice() else {
        return Err(format!(
            "gives its root the viewBox `{vb}`: four numbers, `0 0 W H`, the picture's size in pixels"
        ));
    };
    if *x != 0.0 || *y != 0.0 {
        return Err(format!(
            "gives its root the viewBox `{vb}`: an SVG picture's starts at 0 0, `0 0 W H`"
        ));
    }
    let (Some(w), Some(h)) = (side(*w), side(*h)) else {
        return Err(format!(
            "gives its root the viewBox `{vb}`: its width and height are whole numbers from 1 to {}",
            xml::thousands(usize::from(MAX_SIDE))
        ));
    };
    for (attr, want) in [("width", w), ("height", h)] {
        let Some(v) = root.attr(attr) else {
            return Err(format!(
                "gives its root no `{attr}`: an SVG picture's width and height are its viewBox's, {w} and {h}"
            ));
        };
        let t = v.trim();
        let bare = t.strip_suffix("px").unwrap_or(t);
        if number(bare) != Some(f64::from(want)) {
            return Err(format!(
                "gives its root the {attr} `{v}`: an SVG picture's {attr} is its viewBox's, {want} (or `{want}px`)"
            ));
        }
    }
    Ok([w, h])
}

/// A reference to check once every element is read: the id it names, and where it is named.
struct Named {
    id: String,
    line: u32,
    by: String,
}

/// The profile check: the picture's size.
pub(super) fn check(bytes: &[u8]) -> Result<[u16; 2], String> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(format!(
            "is {} bytes: an SVG picture is {} MiB at most, its embedded pictures included",
            xml::thousands(bytes.len()),
            MAX_SVG_BYTES >> 20
        ));
    }
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Err("is compressed (an .svgz): an SVG picture is plain XML, saved as .svg".to_owned());
    }
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        return Err("is UTF-16 text: an SVG picture is UTF-8 text".to_owned());
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err("is not UTF-8 text: an SVG picture is UTF-8 text".to_owned());
    };
    let els = xml::read(text, Rules::PICTURE)?;
    let root = &els[0];
    if !root.is("svg") {
        return Err(if root.local == "svg" {
            format!(
                "is not in SVG's namespace: its root `{}` (line {}) gives `xmlns=\"{}\"`",
                root.name,
                root.line,
                xml::SVG
            )
        } else {
            format!("is not an SVG drawing: its root is `{}`", root.name)
        });
    }
    let size = root_size(root)?;
    let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
    let mut named: Vec<Named> = Vec::new();
    for (i, el) in els.iter().enumerate() {
        element(i, el, &mut named)?;
        if let Some(id) = el.attr("id") {
            ids.entry(id).or_insert(i);
        }
    }
    for n in &named {
        if !ids.contains_key(n.id.as_str()) {
            return Err(format!(
                "names `#{}` in its {} (line {}), which it does not hold",
                n.id, n.by, n.line
            ));
        }
    }
    uses(&els, &ids)?;
    Ok(size)
}

/// One element held to the profile: its name, its attributes, its CSS; the references it makes added to `named`.
fn element(i: usize, el: &Element, named: &mut Vec<Named>) -> Result<(), String> {
    let (name, line) = (el.name.as_str(), el.line);
    match &el.ns {
        Ns::Svg => {}
        Ns::None => {
            return Err(format!(
                "holds the element `{name}` (line {line}) outside SVG's namespace"
            ));
        }
        _ => {
            return Err(format!(
                "holds the element `{name}` (line {line}) of another namespace than SVG's: save the drawing as plain \
                 SVG"
            ));
        }
    }
    let local = el.local.as_str();
    if local == "svg" && i > 0 {
        return Err(format!(
            "holds an `svg` element inside the drawing (line {line}): an SVG picture's root is its only one"
        ));
    }
    if local != "svg" && !ELEMENTS.contains(&local) {
        return Err(format!(
            "holds {} `{local}` element (line {line}){}",
            article(local),
            refused_element(local)
        ));
    }
    for a in &el.attrs {
        attribute(el, a, named)?;
    }
    if local == "style" {
        let mut refs = Vec::new();
        css::sheet(&el.text, &mut refs).map_err(|f| f.at(&format!("in its `style` element (line {line})")))?;
        named.extend(refs.into_iter().map(|id| Named {
            id,
            line,
            by: "`style` element".to_owned(),
        }));
    }
    Ok(())
}

/// One attribute held to the profile.
fn attribute(el: &Element, a: &xml::Attr, named: &mut Vec<Named>) -> Result<(), String> {
    let (name, line, local) = (el.name.as_str(), el.line, a.local.as_str());
    let other = || {
        format!(
            "gives its `{name}` (line {line}) the attribute `{}` of another namespace than SVG's: save the drawing as \
             plain SVG",
            a.name
        )
    };
    match &a.ns {
        Ns::Xmlns => {
            return if NAMESPACES.contains(&a.value.as_str()) {
                Ok(())
            } else {
                Err(format!(
                    "declares the namespace `{}` (line {line}): an SVG picture uses SVG's and XLink's alone; save the \
                     drawing as plain SVG",
                    a.value
                ))
            };
        }
        Ns::Xml if local == "space" => return Ok(()),
        Ns::Xlink if local == "href" => {}
        Ns::None => {}
        _ => return Err(other()),
    }
    if local == "href" {
        return href(el, a, named);
    }
    // a name may begin with a letter of more than one byte, so it is cut only where one ends
    if local.split_at_checked(2).is_some_and(|(on, event)| {
        on.eq_ignore_ascii_case("on") && !event.is_empty() && event.bytes().all(|b| b.is_ascii_alphabetic())
    }) {
        return Err(format!(
            "gives its `{name}` (line {line}) the event attribute `{local}`: an SVG picture is a static drawing, with \
             no script"
        ));
    }
    let mut refs = Vec::new();
    if local == "style" {
        css::declarations(&a.value, &mut refs)
            .map_err(|f| f.at(&format!("in the style of its `{name}` (line {line})")))?;
    } else if css::PAINT.contains(&local) {
        css::value(&a.value, &mut refs)
            .map_err(|f| f.at(&format!("in the `{local}` of its `{name}` (line {line})")))?;
    } else if !ATTRIBUTES.contains(&local) {
        return Err(format!(
            "gives its `{name}` (line {line}) the attribute `{local}`, which an SVG picture may not give"
        ));
    }
    named.extend(refs.into_iter().map(|id| Named {
        id,
        line,
        by: format!("`{name}`"),
    }));
    Ok(())
}

/// An `href` (or `xlink:href`): on `use`, a gradient or a pattern, `#id` of the same file; on `image`, its embedded
/// picture.
fn href(el: &Element, a: &xml::Attr, named: &mut Vec<Named>) -> Result<(), String> {
    let (name, line, local) = (el.name.as_str(), el.line, el.local.as_str());
    if !HREF.contains(&local) {
        return Err(format!(
            "gives its `{name}` (line {line}) the attribute `{}`: only `use`, gradients, patterns and `image` refer \
             to another element",
            a.name
        ));
    }
    let v = a.value.trim();
    if local == "image" {
        return embedded(v).map_err(|e| format!("embeds in its `image` (line {line}) {e}"));
    }
    match v.strip_prefix('#') {
        Some(id) if !id.is_empty() => {
            named.push(Named {
                id: id.to_owned(),
                line,
                by: format!("`{name}`"),
            });
            Ok(())
        }
        _ => Err(format!(
            "gives its `{name}` (line {line}) the reference `{}`: a reference names an element of the same file, \
             `#id`",
            short(v)
        )),
    }
}

/// A value cut to a few words for a refusal's words.
fn short(v: &str) -> String {
    if v.chars().count() > 48 {
        format!("{}…", v.chars().take(48).collect::<String>())
    } else {
        v.to_owned()
    }
}

/// An `image`'s picture: a `data:` URL of a PNG, JPEG or WebP picture, base64, at most [`MAX_SIDE`] pixels a side,
/// its base64 read as a browser reads it ([`unbase64_forgiving`]: what a browser refuses, the profile refuses). The
/// words follow "embeds in its `image` (line n)".
fn embedded(v: &str) -> Result<(), String> {
    let what = "a `data:` URL of a PNG, JPEG or WebP picture, base64";
    let Some((head, data)) = v.split_once(',') else {
        return Err(format!("`{}`: an embedded picture is {what}", short(v)));
    };
    let head = head.trim().to_ascii_lowercase();
    let want = match head.as_str() {
        "data:image/png;base64" => Format::Png,
        "data:image/jpeg;base64" => Format::Jpeg,
        "data:image/webp;base64" => Format::Webp,
        _ => return Err(format!("`{}…`: an embedded picture is {what}", short(&head))),
    };
    let bytes = unbase64_forgiving(data)
        .ok_or_else(|| format!("a picture whose base64 does not read: an embedded picture is {what}"))?;
    let (Some(got), Some([w, h])) = (
        Format::sniff(&bytes),
        Format::sniff(&bytes).and_then(|f| f.size_of(&bytes)),
    ) else {
        return Err(format!("bytes that are no picture: an embedded picture is {what}"));
    };
    if got != want {
        return Err(format!(
            "a {} picture its `data:` URL calls a {} one",
            got.name().to_ascii_uppercase(),
            want.name().to_ascii_uppercase()
        ));
    }
    if w > u32::from(MAX_SIDE) || h > u32::from(MAX_SIDE) {
        return Err(format!(
            "a picture of {w} × {h} pixels: an embedded picture is at most {} pixels a side",
            xml::thousands(usize::from(MAX_SIDE))
        ));
    }
    Ok(())
}

/// The `use` references: none refers to an element holding it, and none nests deeper than [`MAX_USE_DEPTH`] or in a
/// circle. A `use`'s depth is 1 more than the deepest `use` inside what it refers to; it is found a level a round, so a
/// file of many `use`s is read in a bounded time.
fn uses(els: &[Element], ids: &BTreeMap<&str, usize>) -> Result<(), String> {
    let target = |el: &Element| -> Option<usize> {
        el.attrs
            .iter()
            .find(|a| a.local == "href" && matches!(a.ns, Ns::None | Ns::Xlink))
            .and_then(|a| a.value.trim().strip_prefix('#'))
            .and_then(|id| ids.get(id).copied())
    };
    let all: Vec<usize> = (0..els.len()).filter(|&i| els[i].is("use")).collect();
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(all.len());
    for &u in &all {
        let Some(t) = target(&els[u]) else {
            spans.push((0, 0));
            continue;
        };
        let end = els[t].end;
        if (t..end).contains(&u) {
            return Err(format!(
                "refers in its `use` (line {}) to an element that holds it: its references go round in a circle",
                els[u].line
            ));
        }
        spans.push((all.partition_point(|&k| k < t), all.partition_point(|&k| k < end)));
    }
    let mut depth = vec![0u8; all.len()];
    for _ in 0..=MAX_USE_DEPTH {
        let most = RangeMax::new(&depth);
        let next: Vec<u8> = spans
            .iter()
            .map(|&(lo, hi)| most.of(lo, hi).saturating_add(1))
            .collect();
        if next == depth {
            break;
        }
        depth = next;
    }
    if let Some(k) = depth.iter().position(|&d| usize::from(d) > MAX_USE_DEPTH) {
        return Err(format!(
            "nests its `use` references more than {MAX_USE_DEPTH} deep, or round in a circle, from its `use` (line {})",
            els[all[k]].line
        ));
    }
    Ok(())
}

/// The largest value of any run of a list, each answered at once (a sparse table).
struct RangeMax {
    levels: Vec<Vec<u8>>,
}

impl RangeMax {
    fn new(v: &[u8]) -> RangeMax {
        let mut levels = vec![v.to_vec()];
        let mut w = 1;
        while 2 * w <= v.len() {
            let prev = &levels[levels.len() - 1];
            let next: Vec<u8> = (0..=v.len() - 2 * w).map(|i| prev[i].max(prev[i + w])).collect();
            levels.push(next);
            w *= 2;
        }
        RangeMax { levels }
    }

    /// The largest value from `lo` up to (not including) `hi`; 0 for no value.
    fn of(&self, lo: usize, hi: usize) -> u8 {
        if hi <= lo {
            return 0;
        }
        let k = (usize::BITS - 1 - (hi - lo).leading_zeros()) as usize;
        let row = &self.levels[k];
        row[lo].max(row[hi - (1 << k)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_s_largest_value() {
        let v = [3u8, 1, 4, 1, 5, 9, 2, 6];
        let m = RangeMax::new(&v);
        for lo in 0..v.len() {
            for hi in lo..=v.len() {
                assert_eq!(m.of(lo, hi), v[lo..hi].iter().copied().max().unwrap_or(0), "{lo}..{hi}");
            }
        }
        assert_eq!(RangeMax::new(&[]).of(0, 0), 0);
    }

    #[test]
    fn numbers_read_as_svg_writes_them() {
        assert_eq!(numbers("0 0 624 1020"), Some(vec![0.0, 0.0, 624.0, 1020.0]));
        assert_eq!(numbers("0,0, 624\t1020"), Some(vec![0.0, 0.0, 624.0, 1020.0]));
        assert_eq!(numbers("0,0,624,1020"), Some(vec![0.0, 0.0, 624.0, 1020.0]));
        assert_eq!(numbers("0.0.0 624 1020"), Some(vec![0.0, 0.0, 624.0, 1020.0]));
        assert_eq!(numbers("0 0 624 10e"), None);
        assert_eq!(number(".5"), Some(0.5));
        assert_eq!(number("1e3"), Some(1000.0));
        assert_eq!(number("inf"), None);
        assert_eq!(number("NaN"), None);
        assert_eq!(number("12px"), None);
    }
}
