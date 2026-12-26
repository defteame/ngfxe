// SPDX-License-Identifier: MPL-2.0

use ngfxe_bytes::base64::base64;

use super::*;

/// A picture of 624 × 1020 holding `body`.
fn pic(body: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"624\" \
         height=\"1020\" viewBox=\"0 0 624 1020\">\n{body}\n</svg>\n"
    )
}

fn check(bytes: &[u8]) -> Result<[u16; 2], String> {
    profile(bytes)
}

fn refusal(text: &str) -> String {
    check(text.as_bytes()).unwrap_err()
}

/// A PNG's signature and header for a `w × h` picture.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut p = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    p.extend_from_slice(&w.to_be_bytes());
    p.extend_from_slice(&h.to_be_bytes());
    p.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    p
}

#[test]
fn a_static_drawing_passes_and_its_size_is_its_view_box() {
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<!-- drawn by hand -->\n{}",
        pic(&format!(
            r##"<title>A phone</title><desc>Its front &amp; its keys</desc>
<defs>
  <linearGradient id="g" x1="0" y1="0" x2="0" y2="1" gradientUnits="objectBoundingBox">
    <stop offset="0" stop-color="#333"/><stop offset="1" style="stop-color: #111; stop-opacity: .5"/>
  </linearGradient>
  <linearGradient id="g2" xlink:href="#g" gradientTransform="rotate(90)"/>
  <clipPath id="c"><rect width="600" height="1000" rx="40"/></clipPath>
  <symbol id="dot" viewBox="0 0 10 10"><circle cx="5" cy="5" r="5"/></symbol>
  <pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><path d="M0 0h2v2z"/></pattern>
  <marker id="m" markerWidth="4" markerHeight="4" refX="2" refY="2" orient="auto"><path d="M0 0L4 2 0 4z"/></marker>
  <mask id="k"><rect width="624" height="1020" fill="white"/></mask>
  <style><![CDATA[ .key {{ fill: url(#g2); stroke: #000 }} ]]> #body &gt; path {{ opacity: 0.9 }}</style>
</defs>
<g id="body" clip-path="url(#c)" mask="url('#k')" transform="translate(10 10)" xml:space="preserve">
  <path class="key" d="M10 10 L 100 10 L 100 100 Z" fill-rule="evenodd" marker-end="url(#m)"/>
  <use href="#dot" x="20" y="20" width="10" height="10"/>
  <use xlink:href="#dot" x="40" y="20"/>
  <ellipse cx="300" cy="500" rx="20" ry="10" style="fill: url(#p); paint-order: stroke"/>
  <polyline points="0,0 10,10 20,0" fill="none" stroke="rgb(10 20 30)" stroke-width="calc(1px + 1px)"/>
  <polygon points="1 1 2 2 3 1"/><line x1="0" y1="0" x2="1" y2="1"/>
  <image x="0" y="0" width="40" height="30" href="data:image/png;base64,{}"/>
</g>"##,
            base64(&png(40, 30))
        ))
    );
    assert_eq!(check(text.as_bytes()), Ok([624, 1020]));
    // a byte order mark, `px`, an `svg:` prefix
    let prefixed = "\u{feff}<svg:svg xmlns:svg=\"http://www.w3.org/2000/svg\" width=\"40px\" height=\"30\" \
                    viewBox=\"0,0,40,30\"><svg:rect width=\"4\" height=\"4\"/></svg:svg>";
    assert_eq!(check(prefixed.as_bytes()), Ok([40, 30]));
}

#[test]
fn the_root_gives_the_size() {
    let root = |attrs: &str| refusal(&format!("<svg xmlns=\"http://www.w3.org/2000/svg\" {attrs}/>"));
    assert_eq!(
        root("width=\"10\" height=\"10\""),
        "gives its root no `viewBox`: an SVG picture's root gives `viewBox=\"0 0 W H\"`, its size in pixels"
    );
    assert_eq!(
        root("viewBox=\"10 0 624 1020\" width=\"624\" height=\"1020\""),
        "gives its root the viewBox `10 0 624 1020`: an SVG picture's starts at 0 0, `0 0 W H`"
    );
    assert_eq!(
        root("viewBox=\"0 0 624.5 1020\" width=\"624.5\" height=\"1020\""),
        "gives its root the viewBox `0 0 624.5 1020`: its width and height are whole numbers from 1 to 16,384"
    );
    assert!(root("viewBox=\"0 0 16385 10\" width=\"16385\" height=\"10\"").contains("whole numbers from 1 to 16,384"));
    assert!(root("viewBox=\"0 0 0 10\" width=\"0\" height=\"10\"").contains("whole numbers from 1 to 16,384"));
    assert_eq!(
        root("viewBox=\"0 0 624\" width=\"624\" height=\"1020\""),
        "gives its root the viewBox `0 0 624`: four numbers, `0 0 W H`, the picture's size in pixels"
    );
    assert_eq!(
        root("viewBox=\"0 0 624 1020\" height=\"1020\""),
        "gives its root no `width`: an SVG picture's width and height are its viewBox's, 624 and 1020"
    );
    assert_eq!(
        root("viewBox=\"0 0 624 1020\" width=\"165.1mm\" height=\"1020\""),
        "gives its root the width `165.1mm`: an SVG picture's width is its viewBox's, 624 (or `624px`)"
    );
    assert_eq!(
        root("viewBox=\"0 0 624 1020\" width=\"624\" height=\"100%\""),
        "gives its root the height `100%`: an SVG picture's height is its viewBox's, 1020 (or `1020px`)"
    );
    assert_eq!(
        refusal("<svg width=\"1\" height=\"1\" viewBox=\"0 0 1 1\"/>"),
        "is not in SVG's namespace: its root `svg` (line 1) gives `xmlns=\"http://www.w3.org/2000/svg\"`"
    );
    assert_eq!(
        refusal("<html xmlns=\"http://www.w3.org/1999/xhtml\"/>"),
        "is not an SVG drawing: its root is `html`"
    );
}

#[test]
fn scripts_events_foreign_objects_and_animation_are_refused() {
    assert_eq!(
        refusal(&pic("<g>\n<script>alert(1)</script></g>")),
        "holds a `script` element (line 3): an SVG picture is a static drawing, with no script"
    );
    assert_eq!(
        refusal(&pic("<rect width=\"1\" height=\"1\" onclick=\"alert(1)\"/>")),
        "gives its `rect` (line 2) the event attribute `onclick`: an SVG picture is a static drawing, with no script"
    );
    assert!(refusal(&pic("<g ONLOAD=\"x()\"/>")).starts_with("gives its `g` (line 2) the event attribute `ONLOAD`"));
    // names whose second byte is inside a letter, and one no longer than `on`
    for a in ["\u{feff}", "o\u{e9}n", "on"] {
        assert_eq!(
            refusal(&pic(&format!("<rect {a}=\"6\"/>"))),
            format!("gives its `rect` (line 2) the attribute `{a}`, which an SVG picture may not give")
        );
    }
    assert_eq!(
        refusal(&pic("<foreignObject width=\"9\" height=\"9\"/>")),
        "holds a `foreignObject` element (line 2): an SVG picture holds SVG alone"
    );
    for a in [
        "animate",
        "animateMotion",
        "animateTransform",
        "set",
        "discard",
        "mpath",
    ] {
        assert!(
            refusal(&pic(&format!("<rect><{a}/></rect>")))
                .ends_with("element (line 2): an SVG picture is a still drawing"),
            "{a}"
        );
    }
    assert_eq!(
        refusal(&pic("<a href=\"#x\"><rect id=\"x\"/></a>")),
        "holds an `a` element (line 2): an SVG picture links nowhere"
    );
    assert!(
        refusal(&pic("<text>5</text>")).starts_with("holds a `text` element (line 2): a drawing's lettering is saved")
    );
    assert_eq!(
        refusal(&pic("<filter id=\"f\"><feGaussianBlur/></filter>")),
        "holds a `filter` element (line 2): an SVG picture takes no filter"
    );
    for e in [
        "switch",
        "view",
        "iframe",
        "video",
        "audio",
        "canvas",
        "font",
        "font-face",
        "metadata",
    ] {
        assert!(
            refusal(&pic(&format!("<{e}/>")))
                .ends_with(&format!("`{e}` element (line 2), which an SVG picture may not hold")),
            "{e}"
        );
    }
    assert_eq!(
        refusal(&pic("<g><svg viewBox=\"0 0 1 1\"/></g>")),
        "holds an `svg` element inside the drawing (line 2): an SVG picture's root is its only one"
    );
    assert_eq!(
        refusal(&pic("<rect filter=\"url(#f)\"/>")),
        "gives its `rect` (line 2) the attribute `filter`, which an SVG picture may not give"
    );
}

#[test]
fn references_name_the_same_file() {
    assert_eq!(
        refusal(&pic("<use href=\"other.svg#a\"/>")),
        "gives its `use` (line 2) the reference `other.svg#a`: a reference names an element of the same file, `#id`"
    );
    assert!(refusal(&pic("<use xlink:href=\"https://example.org/x.svg#a\"/>")).contains("the reference `https://"));
    assert_eq!(
        refusal(&pic("<rect href=\"#a\"/>")),
        "gives its `rect` (line 2) the attribute `href`: only `use`, gradients, patterns and `image` refer to another \
         element"
    );
    assert_eq!(
        refusal(&pic("<rect fill=\"url(https://example.org/p.svg#g)\"/>")),
        "names `url(https://example.org/p.svg#g)` in the `fill` of its `rect` (line 2): a picture's `url()` names an \
         element of the same file, `url(#id)`"
    );
    assert_eq!(
        refusal(&pic("<rect style=\"fill: url(p.svg#g)\"/>")),
        "names `url(p.svg#g)` in the style of its `rect` (line 2): a picture's `url()` names an element of the same \
         file, `url(#id)`"
    );
    assert_eq!(
        refusal(&pic("<rect fill=\"url(#nowhere)\"/>")),
        "names `#nowhere` in its `rect` (line 2), which it does not hold"
    );
    assert_eq!(
        refusal(&pic("<style>rect { fill: url(#g) }</style>")),
        "names `#g` in its `style` element (line 2), which it does not hold"
    );
    assert_eq!(
        refusal(&pic("<g id=\"a\"><use href=\"#a\"/></g>")),
        "refers in its `use` (line 2) to an element that holds it: its references go round in a circle"
    );
    assert!(
        refusal(&pic(
            "<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#a\"/></g>"
        ))
        .starts_with("nests its `use` references more than 8 deep, or round in a circle")
    );
    // 8 deep is the most
    let chain = |n: usize| {
        let mut s = String::from("<rect id=\"u0\"/>");
        for k in 1..=n {
            s.push_str(&format!("<g id=\"u{k}\"><use href=\"#u{}\"/></g>", k - 1));
        }
        pic(&s)
    };
    assert!(check(chain(8).as_bytes()).is_ok());
    assert_eq!(
        refusal(&chain(9)),
        "nests its `use` references more than 8 deep, or round in a circle, from its `use` (line 2)"
    );
}

#[test]
fn an_image_embeds_a_picture_alone() {
    let img = |href: &str| refusal(&pic(&format!("<image width=\"1\" height=\"1\" href=\"{href}\"/>")));
    assert_eq!(
        img("photo.png"),
        "embeds in its `image` (line 2) `photo.png`: an embedded picture is a `data:` URL of a PNG, JPEG or WebP \
         picture, base64"
    );
    assert!(img("https://example.org/a.png").starts_with("embeds in its `image` (line 2) `https://example.org"));
    assert!(
        img("data:image/svg+xml;base64,PHN2Zz4=").starts_with("embeds in its `image` (line 2) `data:image/svg+xml")
    );
    assert!(img("data:image/png,rawbytes").starts_with("embeds in its `image` (line 2) `data:image/png…`"));
    assert_eq!(
        img("data:image/png;base64,!!!"),
        "embeds in its `image` (line 2) a picture whose base64 does not read: an embedded picture is a `data:` URL of \
         a PNG, JPEG or WebP picture, base64"
    );
    assert!(
        img("data:image/png;base64,aGVsbG8=").starts_with("embeds in its `image` (line 2) bytes that are no picture")
    );
    // read as a browser reads a `data:` URL's base64 (forgiving-base64): a `=` that leaves the letters no multiple of
    // four, a lone last letter and padding inside are refused; padding left off and white space are read
    let unread = "embeds in its `image` (line 2) a picture whose base64 does not read: an embedded picture is a `data:` \
                  URL of a PNG, JPEG or WebP picture, base64";
    let text = base64(&png(40, 30));
    assert_eq!(text.len() % 4, 0, "a picture of 33 bytes: 44 letters, no padding");
    for bad in [
        format!("{text}="),
        format!("{text}Q"),
        format!("{text}QQ="),
        format!("QQ==QQ{text}"),
    ] {
        assert_eq!(img(&format!("data:image/png;base64,{bad}")), unread, "{bad}");
    }
    let doc = |href: &str| pic(&format!("<image width=\"1\" height=\"1\" href=\"{href}\"/>"));
    let mut longer = png(40, 30);
    longer.push(0);
    let padded = base64(&longer);
    assert!(padded.ends_with("=="), "34 bytes: two `=` of padding");
    let unpadded = padded.trim_end_matches('=');
    assert_eq!(
        check(doc(&format!("data:image/png;base64,{unpadded}")).as_bytes()),
        Ok([624, 1020])
    );
    let spaced: String = text.chars().flat_map(|c| [c, ' ']).collect();
    assert_eq!(
        check(doc(&format!("data:image/png;base64,{spaced}")).as_bytes()),
        Ok([624, 1020])
    );
    assert_eq!(
        img(&format!("data:image/jpeg;base64,{}", base64(&png(4, 4)))),
        "embeds in its `image` (line 2) a PNG picture its `data:` URL calls a JPEG one"
    );
    assert_eq!(
        img(&format!("data:image/png;base64,{}", base64(&png(16_385, 4)))),
        "embeds in its `image` (line 2) a picture of 16385 × 4 pixels: an embedded picture is at most 16,384 pixels a \
         side"
    );
}

#[test]
fn css_sets_paint_and_look_alone() {
    assert_eq!(
        refusal(&pic("<style>@import url(theme.css);</style>")),
        "holds the at-rule `@import` in its `style` element (line 2): a picture's CSS holds rules of declarations \
         alone"
    );
    assert!(
        refusal(&pic("<style>@font-face { font-family: x }</style>")).starts_with("holds the at-rule `@font-face`")
    );
    assert_eq!(
        refusal(&pic("<rect style=\"font-family: serif\"/>")),
        "sets `font-family` in the style of its `rect` (line 2): a picture's CSS sets paint and look alone (`fill`, \
         `stroke`, `opacity` and their kin)"
    );
    assert!(refusal(&pic("<rect style=\"fill: image-set('a.png' 1x)\"/>")).starts_with("calls `image-set()`"));
    assert!(refusal(&pic("<style>rect { background: u\\72l(x.png) }</style>")).starts_with("holds a CSS escape"));
}

#[test]
fn the_file_is_plain_static_xml_within_the_limits() {
    assert_eq!(
        refusal(&format!(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x.dtd\">\n{}",
            pic("")
        )),
        "holds a document type declaration (line 2): an SVG picture declares no document type and no entity"
    );
    assert_eq!(
        refusal(&format!(
            "<!DOCTYPE svg [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;\">]>\n{}",
            pic("<desc>&b;</desc>")
        )),
        "holds a document type declaration (line 1): an SVG picture declares no document type and no entity"
    );
    assert_eq!(
        refusal(&pic("<desc>&nbsp;</desc>")),
        "refers to the entity `&nbsp;` (line 2), which an SVG picture cannot declare"
    );
    assert!(
        refusal(&pic("<rect id=\"&ns;\"/>")).starts_with("gives its `rect` (line 2) the attribute `id` whose value")
    );
    assert_eq!(
        refusal(&format!("<?xml-stylesheet href=\"a.css\"?>\n{}", pic(""))),
        "holds the processing instruction `<?xml-stylesheet href=\"a.c…?>` (line 1): an SVG picture holds none but the \
         XML declaration"
    );
    assert_eq!(
        refusal(&format!("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>{}", pic(""))),
        "declares the encoding ISO-8859-1 (line 1): an SVG picture is UTF-8 text"
    );
    assert_eq!(
        refusal("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\" width=\"1\" height=\"1\"></g>"),
        refusal("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\" width=\"1\" height=\"1\"></g>")
    );
    assert!(
        refusal("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\" width=\"1\" height=\"1\"></g>")
            .starts_with("is not well-formed XML:")
    );
    assert_eq!(
        refusal("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\" width=\"1\" height=\"1\">\n<g>"),
        "is not well-formed XML: its element `g` (line 2) is not closed"
    );
    assert!(
        refusal(&format!("{}<svg/>", pic("")))
            .starts_with("is not well-formed XML: its element `svg` (line 4) is a second root")
    );
    assert_eq!(
        refusal(&format!("{}junk", pic(""))),
        "holds text outside its root element (line 4)"
    );
    assert_eq!(
        check(&[0x1f, 0x8b, 8, 0]).unwrap_err(),
        "is compressed (an .svgz): an SVG picture is plain XML, saved as .svg"
    );
    assert_eq!(
        check(b"\xff\xfe<\0s\0").unwrap_err(),
        "is UTF-16 text: an SVG picture is UTF-8 text"
    );
    assert_eq!(
        check(b"<svg>\xe9</svg>").unwrap_err(),
        "is not UTF-8 text: an SVG picture is UTF-8 text"
    );
    assert_eq!(check(b"   ").unwrap_err(), "holds no element: it is not an SVG drawing");
    // the limits: bytes, elements, depth
    let big = pic(&" ".repeat(crate::v5::MAX_SVG_BYTES));
    assert_eq!(
        refusal(&big),
        format!(
            "is {} bytes: an SVG picture is 4 MiB at most, its embedded pictures included",
            xml::thousands(big.len())
        )
    );
    assert!(check(pic(&"<g/>".repeat(MAX_ELEMENTS - 1)).as_bytes()).is_ok());
    assert_eq!(
        refusal(&pic(&"<g/>".repeat(MAX_ELEMENTS))),
        "holds more than 50,000 elements: an SVG drawing holds at most that many"
    );
    let nest = |n: usize| pic(&format!("{}{}", "<g>".repeat(n), "</g>".repeat(n)));
    assert!(check(nest(MAX_DEPTH - 1).as_bytes()).is_ok());
    assert_eq!(
        refusal(&nest(MAX_DEPTH)),
        "nests its elements more than 64 deep, its `g` (line 2) among them"
    );
}

#[test]
fn only_svgs_namespace_is_used() {
    assert_eq!(
        refusal(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" \
             viewBox=\"0 0 1 1\" width=\"1\" height=\"1\"/>"
        ),
        "declares the namespace `http://www.inkscape.org/namespaces/inkscape` (line 1): an SVG picture uses SVG's and \
         XLink's alone; save the drawing as plain SVG"
    );
    assert_eq!(
        refusal(&pic("<path inkscape:label=\"key-5\" d=\"M0 0\"/>")),
        "uses the prefix `inkscape` (line 2), which it does not declare"
    );
    assert_eq!(
        refusal(&pic("<g xmlns=\"\"><rect/></g>")),
        "holds the element `g` (line 2) outside SVG's namespace"
    );
    assert_eq!(
        refusal(&pic(
            "<x:namedview xmlns:x=\"http://www.w3.org/2000/svg\" x:foo=\"1\"/>"
        )),
        "holds a `namedview` element (line 2), which an SVG picture may not hold"
    );
    assert_eq!(
        refusal(&pic("<rect xml:lang=\"en\"/>")),
        "gives its `rect` (line 2) the attribute `xml:lang` of another namespace than SVG's: save the drawing as plain \
         SVG"
    );
    assert_eq!(
        refusal(&pic("<rect xlink:title=\"a\"/>")),
        "gives its `rect` (line 2) the attribute `xlink:title` of another namespace than SVG's: save the drawing as \
         plain SVG"
    );
}

#[test]
fn a_folder_s_svg_picture_is_held_to_the_profile_and_sized_by_it() {
    let text = include_str!("../../../tests/fixtures/v5/every-field.json")
        .replace("photo-back.webp", "photo-back.svg")
        .replace("photo-front.webp", "photo-front.png");
    let folder = |back: &str| {
        crate::v5::Folder::from_files(vec![
            ("skin.json".into(), text.clone().into_bytes()),
            ("photo-front.png".into(), png(400, 800)),
            ("photo-back.svg".into(), back.as_bytes().to_vec()),
            ("phone.glb".into(), b"glTF\x02\0\0\0".to_vec()),
        ])
        .unwrap()
        .0
    };
    let drawn = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"400\" height=\"800\" viewBox=\"0 0 400 800\">\n\
                 <rect width=\"400\" height=\"800\" rx=\"40\" fill=\"#222\"/></svg>";
    let ok = folder(drawn);
    assert_eq!(ok.sizes().get("photo-back.svg"), Some(&[400, 800]));
    let r = ok.check();
    assert!(!r.errors.iter().any(|e| e.contains("photo-back.svg")), "{:?}", r.errors);
    let refused = folder(&drawn.replace("<rect", "<script>x()</script><rect"));
    assert_eq!(refused.sizes().get("photo-back.svg"), None);
    assert!(
        refused.check().errors.iter().any(|e| e
            == "the picture photo-back.svg holds a `script` element (line 2): an SVG picture is a static drawing, with \
                no script"),
        "{:?}",
        refused.check().errors
    );
}
