// SPDX-License-Identifier: MPL-2.0

//! A drawing's shapes, read for the import of outlines (`docs/formats/skin.md#outlines-from-svg`):
//! every `path`, `rect`, `circle`, `ellipse`, `polygon` and `polyline` in the document, hidden ones included, each with
//! its name (its `inkscape:label`, else its `id`) and its geometry in picture pixels, every ancestor's `transform` and
//! its own composed and applied ([`shapes`]), and the places an export marked `smooth` or not against its drawing
//! (`ngfxe:smooth`, `ngfxe:not-smooth`, mapped the same way). Shapes in `defs`, `clipPath`, `mask`, `pattern`, `marker`
//! and `symbol` are not read, nor in a nested `svg` or an element of another namespace than SVG's, and `use` is not
//! followed.
//!
//! Units. The drawing's root has `viewBox="0 0 W H"`, or no `viewBox` and a `width` of W and a `height` of H in
//! pixels, W × H the view's picture's size: then one user unit is one picture pixel. Any other drawing is refused in
//! words.

use super::transform::{self, Affine};
use super::xml::{self, Element, INKSCAPE, NGFXE, Ns, Rules};
use crate::convert::{Shape, Xy, parse_path};

/// The elements whose content is not drawn where it stands, or is no drawing: no shape in them is read.
const NOT_DRAWN: &[&str] = &[
    "defs",
    "clipPath",
    "mask",
    "pattern",
    "marker",
    "symbol",
    "svg",
    "foreignObject",
    "metadata",
];

/// The shapes an outline is read from (and `line`, which encloses nothing).
const SHAPES: &[&str] = &["path", "rect", "circle", "ellipse", "polygon", "polyline", "line"];

/// A shape of the drawing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    /// Its name: its `inkscape:label`, else its `id`; `None` where it has neither.
    pub(crate) name: Option<String>,
    /// Where its name is its label and its `id` differs: the `id`.
    pub(crate) id: Option<String>,
    /// Its element's local name (`path`).
    pub(crate) element: String,
    /// The line it starts on.
    pub(crate) line: u32,
    /// Its geometry in picture pixels, every transform applied; or why it cannot be read, in words that follow its
    /// name (`it has 2 subpaths`).
    pub(crate) shape: Result<Shape, String>,
    /// The points an export marked `smooth` against their drawing (`ngfxe:smooth`), in picture pixels.
    pub(crate) smooth: Vec<Xy>,
    /// The points an export marked not `smooth` against their drawing (`ngfxe:not-smooth`), in picture pixels.
    pub(crate) not_smooth: Vec<Xy>,
}

/// The drawing's shapes in document order.
///
/// # Errors
/// What makes the whole drawing unreadable: not UTF-8, XML that is not well formed, beyond the limits, a root
/// that is no `svg`, units that are not the picture's pixels.
pub(crate) fn shapes(bytes: &[u8], size: [u16; 2]) -> Result<Vec<Found>, String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| "the SVG is not UTF-8 text".to_owned())?;
    let els = xml::read(text, Rules::DRAWING).map_err(|e| format!("the SVG {e}"))?;
    let root = &els[0];
    if root.local != "svg" || !matches!(root.ns, Ns::Svg | Ns::None) {
        return Err(format!("the file is not an SVG drawing: its root is `{}`", root.name));
    }
    units(root, size)?;
    // each element's map to the picture, or why it does not read; whether its shapes are read
    let mut maps: Vec<Result<Affine, String>> = Vec::with_capacity(els.len());
    let mut drawn: Vec<bool> = Vec::with_capacity(els.len());
    let mut out = Vec::new();
    for (i, el) in els.iter().enumerate() {
        let (outer, outer_drawn) = match el.parent {
            Some(p) => (maps[p].clone(), drawn[p]),
            None => (Ok(Affine::IDENTITY), true),
        };
        let svg = matches!(el.ns, Ns::Svg | Ns::None);
        let is_drawn = outer_drawn && svg && (i == 0 || !NOT_DRAWN.contains(&el.local.as_str()));
        let map = outer.and_then(|m| match el.attr("transform") {
            None => Ok(m),
            Some(t) => transform::parse(t)
                .map(|own| m.then_inner(own))
                .map_err(|e| format!("{e} (its `{}`, line {})", el.name, el.line)),
        });
        if is_drawn && SHAPES.contains(&el.local.as_str()) {
            out.push(found(el, &map));
        }
        maps.push(map);
        drawn.push(is_drawn);
    }
    Ok(out)
}

/// A shape's name and geometry.
fn found(el: &Element, map: &Result<Affine, String>) -> Found {
    let label = el
        .attr_in(&Ns::Other(INKSCAPE.to_owned()), "label")
        .or_else(|| el.attr_in(&Ns::Other("inkscape".to_owned()), "label"))
        .map(str::trim)
        .filter(|l| !l.is_empty());
    let id = el.attr("id").map(str::trim).filter(|l| !l.is_empty());
    let (name, id) = match (label, id) {
        (Some(l), Some(i)) if l != i => (Some(l.to_owned()), Some(i.to_owned())),
        (Some(l), _) => (Some(l.to_owned()), None),
        (None, i) => (i.map(str::to_owned), None),
    };
    let shape = match map {
        Err(e) => Err(format!("it does not read: {e}")),
        Ok(m) => local(el).map(|s| m.shape(&s)),
    };
    // an export's marks of `smooth` (a list that does not read is no mark)
    let marks = |local: &str| -> Vec<Xy> {
        let (Ok(m), Some(v)) = (
            map,
            el.attr_in(&Ns::Other(NGFXE.to_owned()), local)
                .or_else(|| el.attr_in(&Ns::Other("ngfxe".to_owned()), local)),
        ) else {
            return Vec::new();
        };
        match transform::numbers(v) {
            Some(n) if n.len() % 2 == 0 => n.chunks(2).map(|c| m.apply([c[0], c[1]])).collect(),
            _ => Vec::new(),
        }
    };
    Found {
        name,
        id,
        element: el.local.clone(),
        line: el.line,
        shape,
        smooth: marks("smooth"),
        not_smooth: marks("not-smooth"),
    }
}

/// A length as a shape's attribute gives it: a number of user units, bare or in `px`.
fn length(el: &Element, attr: &str) -> Result<Option<f64>, String> {
    let Some(v) = el.attr(attr) else { return Ok(None) };
    let t = v.trim();
    if t == "auto" {
        return Ok(None);
    }
    super::rules::number(t.strip_suffix("px").unwrap_or(t))
        .map(Some)
        .ok_or_else(|| format!("its {attr} `{v}` is not a length in user units"))
}

/// A length a shape needs, more than 0.
fn positive(el: &Element, attr: &str) -> Result<f64, String> {
    match length(el, attr)? {
        Some(x) if x > 0.0 => Ok(x),
        Some(x) => Err(format!("its {attr} is {x}: it draws nothing")),
        None => Err(format!("it gives no {attr}: it draws nothing")),
    }
}

/// A shape's geometry in its own user units.
fn local(el: &Element) -> Result<Shape, String> {
    let at = |a: &str| length(el, a).map(|x| x.unwrap_or(0.0));
    match el.local.as_str() {
        "path" => {
            let d = el.attr("d").ok_or_else(|| "it has no path data (`d`)".to_owned())?;
            let subpaths = parse_path(d).map_err(|e| format!("its path data does not read: {e}"))?;
            match subpaths.as_slice() {
                [] => Err("its path draws nothing".to_owned()),
                [one] => Ok(Shape::Path(one.clone())),
                more => Err(format!("it has {} subpaths: an outline is one", more.len())),
            }
        }
        "rect" => {
            let (w, h) = (positive(el, "width")?, positive(el, "height")?);
            let r = |a: &str| -> Result<f64, String> {
                match length(el, a)? {
                    Some(x) if x < 0.0 => Err(format!("its {a} is {x}, less than 0")),
                    x => Ok(x.unwrap_or(0.0)),
                }
            };
            Ok(Shape::Rect {
                x: at("x")?,
                y: at("y")?,
                w,
                h,
                rx: r("rx")?,
                ry: r("ry")?,
            })
        }
        "circle" => Ok(Shape::circle(at("cx")?, at("cy")?, positive(el, "r")?)),
        "ellipse" => Ok(Shape::Ellipse {
            cx: at("cx")?,
            cy: at("cy")?,
            rx: positive(el, "rx")?,
            ry: positive(el, "ry")?,
        }),
        "polygon" | "polyline" => {
            let v = el.attr("points").unwrap_or("");
            let n = transform::numbers(v).ok_or_else(|| format!("its points `{v}` do not read"))?;
            if n.len() % 2 == 1 {
                return Err(format!("its points `{v}` are not pairs of numbers"));
            }
            let pts: Vec<Xy> = n.chunks(2).map(|c| [c[0], c[1]]).collect();
            if pts.len() < 3 {
                return Err(format!("a {} of {} points encloses nothing", el.local, pts.len()));
            }
            Ok(Shape::Polygon(pts))
        }
        _ => Err("a line encloses nothing".to_owned()),
    }
}

/// The drawing's units held to the picture's pixels.
fn units(root: &Element, size: [u16; 2]) -> Result<(), String> {
    let [w, h] = size;
    let picture = format!("the picture is {w} × {h}");
    if let Some(vb) = root.attr("viewBox") {
        let n = transform::numbers(vb).unwrap_or_default();
        return match n.as_slice() {
            [x, y, vw, vh] if *x == 0.0 && *y == 0.0 => {
                if *vw == f64::from(w) && *vh == f64::from(h) {
                    Ok(())
                } else {
                    Err(format!("the SVG is {} × {}; {picture}", number(*vw), number(*vh)))
                }
            }
            _ => Err(format!(
                "the SVG's viewBox is `{vb}`; {picture}, so its viewBox is `0 0 {w} {h}`"
            )),
        };
    }
    let px = |a: &str| {
        root.attr(a).and_then(|v| {
            let t = v.trim();
            super::rules::number(t.strip_suffix("px").unwrap_or(t))
        })
    };
    match (px("width"), px("height")) {
        (Some(sw), Some(sh)) if sw == f64::from(w) && sh == f64::from(h) => Ok(()),
        (Some(sw), Some(sh)) => Err(format!("the SVG is {} × {}; {picture}", number(sw), number(sh))),
        _ => Err(format!(
            "the SVG gives no viewBox, and no width and height in pixels; {picture}, so its viewBox is `0 0 {w} {h}`"
        )),
    }
}

/// A number in its shortest decimal (`624`, `165.1`).
fn number(x: f64) -> String {
    format!("{x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(attrs: &str, body: &str) -> String {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" \
             {attrs}>\n{body}\n</svg>"
        )
    }

    fn read(body: &str) -> Vec<Found> {
        shapes(drawing("viewBox=\"0 0 200 400\"", body).as_bytes(), [200, 400]).unwrap()
    }

    #[test]
    fn units_are_the_picture_s_pixels() {
        let ok = |attrs: &str| shapes(drawing(attrs, "").as_bytes(), [624, 1020]);
        assert!(ok("viewBox=\"0 0 624 1020\"").is_ok());
        assert!(ok("viewBox=\"0,0,624,1020\" width=\"165.1mm\" height=\"269.88mm\"").is_ok());
        assert!(ok("width=\"624\" height=\"1020px\"").is_ok());
        assert_eq!(
            ok("viewBox=\"0 0 1248 2040\"").unwrap_err(),
            "the SVG is 1248 × 2040; the picture is 624 × 1020"
        );
        assert_eq!(
            ok("width=\"1248\" height=\"2040\"").unwrap_err(),
            "the SVG is 1248 × 2040; the picture is 624 × 1020"
        );
        assert_eq!(
            ok("viewBox=\"10 0 624 1020\"").unwrap_err(),
            "the SVG's viewBox is `10 0 624 1020`; the picture is 624 × 1020, so its viewBox is `0 0 624 1020`"
        );
        assert_eq!(
            ok("width=\"165.1mm\" height=\"269.88mm\"").unwrap_err(),
            "the SVG gives no viewBox, and no width and height in pixels; the picture is 624 × 1020, so its viewBox is \
             `0 0 624 1020`"
        );
        assert_eq!(
            shapes(b"<html/>", [1, 1]).unwrap_err(),
            "the file is not an SVG drawing: its root is `html`"
        );
        assert!(
            shapes(b"<svg><g></svg>", [1, 1])
                .unwrap_err()
                .starts_with("the SVG is not well-formed XML")
        );
    }

    #[test]
    fn shapes_are_read_with_their_names_and_transforms() {
        let f = read(
            "<g transform=\"translate(10 20)\">\n\
               <rect id=\"key-1\" x=\"1\" y=\"2\" width=\"30\" height=\"40\" rx=\"4\"/>\n\
               <g transform=\"scale(2)\"><circle id=\"c\" inkscape:label=\"light-torch\" cx=\"5\" cy=\"5\" r=\"2\"/></g>\n\
             </g>\n\
             <defs><path id=\"key-2\" d=\"M0 0h1v1z\"/></defs>\n\
             <clipPath id=\"clip\"><rect id=\"key-3\" width=\"1\" height=\"1\"/></clipPath>\n\
             <path inkscape:label=\"key-4\" id=\"key-4\" style=\"display:none\" d=\"M0 0 L10 0 L10 10 Z\"/>\n\
             <polygon points=\"0,0 10,0 10,10\"/>\n\
             <line id=\"key-5\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"/>\n\
             <use href=\"#key-1\" id=\"key-6\"/>",
        );
        let names: Vec<_> = f.iter().map(|s| (s.name.as_deref(), s.id.as_deref(), s.line)).collect();
        assert_eq!(
            names,
            [
                (Some("key-1"), None, 3),
                (Some("light-torch"), Some("c"), 4),
                (Some("key-4"), None, 8),
                (None, None, 9),
                (Some("key-5"), None, 10)
            ]
        );
        assert_eq!(
            f[0].shape,
            Ok(Shape::Rect {
                x: 11.0,
                y: 22.0,
                w: 30.0,
                h: 40.0,
                rx: 4.0,
                ry: 0.0
            })
        );
        assert_eq!(f[1].shape, Ok(Shape::circle(20.0, 30.0, 4.0)));
        assert_eq!(f[4].shape, Err("a line encloses nothing".to_owned()));
    }

    #[test]
    fn what_cannot_be_read_is_said() {
        let why = |body: &str| read(body).remove(0).shape.unwrap_err();
        assert_eq!(
            why("<path id=\"a\" d=\"M0 0h1v1z M5 5h1v1z\"/>"),
            "it has 2 subpaths: an outline is one"
        );
        assert!(why("<path id=\"a\" d=\"M0 0 Q\"/>").starts_with("its path data does not read: "));
        assert_eq!(why("<path id=\"a\"/>"), "it has no path data (`d`)");
        assert_eq!(
            why("<rect id=\"a\" width=\"0\" height=\"4\"/>"),
            "its width is 0: it draws nothing"
        );
        assert_eq!(
            why("<rect id=\"a\" height=\"4\"/>"),
            "it gives no width: it draws nothing"
        );
        assert_eq!(
            why("<rect id=\"a\" width=\"2mm\" height=\"4\"/>"),
            "its width `2mm` is not a length in user units"
        );
        assert_eq!(
            why("<polyline id=\"a\" points=\"0 0 1 1\"/>"),
            "a polyline of 2 points encloses nothing"
        );
        assert_eq!(
            why("<polygon id=\"a\" points=\"0 0 1 1 2\"/>"),
            "its points `0 0 1 1 2` are not pairs of numbers"
        );
        assert_eq!(
            why("<g transform=\"spin(3)\"><circle id=\"a\" r=\"2\"/></g>"),
            "it does not read: the transform `spin(3)` does not read (its `g`, line 2)"
        );
        // a polyline is closed by a straight side
        assert_eq!(
            read("<polyline id=\"a\" points=\"0,0 10,0 10,10\"/>")[0].shape,
            Ok(Shape::Polygon(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]))
        );
    }
}
