// SPDX-License-Identifier: MPL-2.0

//! The operator's test pages (`/t/…`, linked from *About*): pages of exact sizes, pictures of each format and size,
//! forms echoed back, a cookie round trip and the request's headers. They bypass the content rules, so a page reaches
//! the browser octet for octet.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_transcode::Markup;
use ngfxe_transcode::doc::{Block, Field, Form, FormPart, Inline};
use ngfxe_transcode::image::{self, Image};
use ngfxe_transcode::url;

use crate::gate::{Req, Resp};

/// The page sizes offered, octets of the body as sent.
pub const SIZES: [usize; 22] = [
    1_000, 2_000, 4_000, 6_000, 7_000, 8_000, 8_500, 9_000, 9_500, 10_000, 10_240, 10_241, 10_500, 11_000, 12_000,
    16_000, 20_000, 24_000, 32_000, 40_000, 48_000, 64_000,
];

/// Lines of characters for the glyph test page, to see which the phone's fonts draw.
pub const GLYPHS: [&str; 12] = [
    "Q \u{201C}a\u{201D} \u{2018}b\u{2019} \u{201E}c\u{201C} \u{AB}d\u{BB}",
    "D \u{2013} \u{2014} \u{2026} \u{2022} \u{B7}",
    "C \u{20AC} \u{A3} \u{A5} \u{A2}",
    "S \u{A9} \u{AE} \u{2122} \u{B0} \u{B1} \u{BD}",
    "L1 \u{C0}\u{C9}\u{CE}\u{D5}\u{DC} \u{E0}\u{E9}\u{EE}\u{F5}\u{FC} \u{DF}\u{F1}\u{E7}",
    "L2 \u{141}\u{104}\u{118}\u{15A}\u{17B} \u{142}\u{105}\u{119}\u{15B}\u{17C} \u{10C}\u{10D}\u{158}\u{159}",
    "G \u{391}\u{392}\u{393} \u{3B1}\u{3B2}\u{3B3}",
    "R \u{41F}\u{440}\u{438}\u{432}\u{435}\u{442}",
    "A \u{2190} \u{2192} \u{2191} \u{2193}",
    "H \u{5D0}\u{5D1} \u{627}\u{644}",
    "J \u{4E2D}\u{6587} \u{65E5}\u{672C}",
    "E \u{1F600} \u{2764} \u{2713}",
];

/// The pictures offered: format, width, height, and JPEG quality or GIF/PNG colours. Colours above 1000 mean a
/// transparent ground and the value minus 1000 colours.
pub const PICTURES: [(&str, u32, u32, u32); 19] = [
    ("gif", 64, 48, 256),
    ("gif", 128, 96, 256),
    ("gif", 200, 150, 256),
    ("jpg", 128, 96, 75),
    ("jpg", 320, 240, 75),
    ("png", 128, 96, 256),
    ("png", 320, 240, 256),
    ("wbmp", 128, 96, 2),
    ("jpg", 128, 96, 100),
    ("gif", 128, 400, 256),
    ("jpg", 640, 480, 90),
    ("gif", 128, 96, 16),
    ("gif", 48, 48, 4),
    ("gif", 48, 48, 1004),
    ("gif", 128, 96, 1256),
    ("png", 48, 48, 1004),
    ("png", 128, 96, 16),
    ("png", 48, 48, 256),
    ("png", 128, 96, 1016),
];

fn text(t: &str) -> Inline {
    Inline::Text(String::from(t))
}

fn link(h: &str, t: &str) -> Inline {
    Inline::Link(String::from(h), String::from(t))
}

fn para(v: Vec<Inline>) -> Block {
    Block::Para(v)
}

/// The page `title` of `blocks` in the browser's markup.
fn page(m: Markup, title: &str, blocks: &[Block]) -> Resp {
    Resp::page(m, 200, title, blocks)
}

/// A page whose body is exactly `n` octets (or as small as it can be), its size shown at the top and the end.
fn sized(m: Markup, n: usize) -> Resp {
    let top = format!("Size {n}: top");
    let end = format!("Size {n}: end");
    let title = format!("{n} octets");
    let mut filler = String::new();
    let mut k = 0u32;
    let build = |filler: &str| -> Resp {
        let blocks = [
            para(alloc::vec![text(&top)]),
            para(alloc::vec![text(filler)]),
            para(alloc::vec![text(&end), Inline::Break, link("/t/s", "Sizes")]),
        ];
        page(m, &title, &blocks)
    };
    // lines of 40 octets until the page would pass `n`, then the rest in single characters
    loop {
        let base = build(&filler).body.len();
        if base >= n {
            return build(&filler);
        }
        let room = n - base;
        if room >= 41 {
            k += 1;
            filler.push_str(&format!("line {k:04} abcdefghijklmnopqrstuvwxyz0. "));
        } else {
            for _ in 0..room {
                filler.push('.');
            }
            let r = build(&filler);
            if r.body.len() == n {
                return r;
            }
            // a character that costs more than one octet (an escape): trim until it fits
            while build(&filler).body.len() > n && filler.pop().is_some() {}
            return build(&filler);
        }
    }
}

/// The test pattern: a one-pixel frame, a cross, bands of colour and a grey ramp.
fn pattern(w: u32, h: u32, noise: bool) -> Image {
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let p = if x == 0 || y == 0 || x == w - 1 || y == h - 1 || x == y * w / h || x == w - 1 - y * w / h {
                [0, 0, 0]
            } else {
                match (y * 4 / h, x * 6 / w) {
                    (0, c) => [
                        [255, 0, 0],
                        [255, 255, 0],
                        [0, 255, 0],
                        [0, 255, 255],
                        [0, 0, 255],
                        [255, 0, 255],
                    ][c as usize],
                    (1, _) => {
                        let v = (x * 255 / w) as u8;
                        [v, v, v]
                    }
                    (2, _) => [(x * 255 / w) as u8, (y * 255 / h) as u8, 128],
                    _ => {
                        if (x / 4 + y / 4) % 2 == 0 {
                            [255, 255, 255]
                        } else {
                            [64, 64, 160]
                        }
                    }
                }
            };
            let n = if noise {
                ((x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 13) as u8 & 31
            } else {
                0
            };
            img.px[(y * w + x) as usize] = [p[0] ^ n, p[1] ^ n, p[2] ^ n, 255];
        }
    }
    img
}

/// The picture `f` (`gif`, `jpg`, `png`, `wbmp`) of `w` × `h`, `q` its JPEG quality or colours.
fn picture(f: &str, w: u32, h: u32, q: u32) -> Option<(&'static str, Vec<u8>)> {
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let mut img = pattern(w, h, f == "jpg" && q >= 90);
    let q = if q > 1000 {
        // transparent ground: only a centred disc stays opaque
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (i64::from(x) - i64::from(w / 2), i64::from(y) - i64::from(h / 2));
                if dx * dx + dy * dy > i64::from(w.min(h) / 2).pow(2) {
                    img.px[(y * w + x) as usize][3] = 0;
                }
            }
        }
        q - 1000
    } else {
        q
    };
    Some(match f {
        "gif" | "png" => {
            let (idx, pal, t) = image::quantize(&img, q.clamp(2, 256) as usize);
            if f == "gif" {
                ("image/gif", image::gif::encode(w as u16, h as u16, &idx, &pal, t))
            } else {
                ("image/png", image::png::encode(w, h, &idx, &pal, t))
            }
        }
        "jpg" => ("image/jpeg", image::jpeg::encode(&img, q.clamp(1, 100) as u8)),
        "wbmp" => ("image/vnd.wap.wbmp", image::wbmp::encode(&img)),
        _ => return None,
    })
}

/// Parses `<fmt>/<w>x<h>/<q>` (`q` defaults to 256).
fn picture_spec(s: &str) -> Option<(&str, u32, u32, u32)> {
    let mut it = s.split('/');
    let f = it.next()?;
    let (w, h) = it.next()?.split_once('x')?;
    let q = it.next().and_then(|q| q.parse().ok()).unwrap_or(256);
    Some((f, w.parse().ok()?, h.parse().ok()?, q))
}

/// The form's fields: a text, a password, a choice, a checkbox, a hidden value, the button.
fn the_form(post: bool) -> Form {
    Form {
        action: String::from("/t/e"),
        post,
        parts: alloc::vec![
            FormPart::Text(String::from(if post { "POST form" } else { "GET form" })),
            FormPart::Field(Field::Text {
                name: String::from("q"),
                value: String::from("abc"),
                password: false,
            }),
            FormPart::Field(Field::Text {
                name: String::from("pw"),
                value: String::new(),
                password: true,
            }),
            FormPart::Field(Field::Select {
                name: String::from("c"),
                options: alloc::vec![
                    (String::from("r"), String::from("Red")),
                    (String::from("g"), String::from("Green")),
                    (String::from("b"), String::from("Blue")),
                ],
                selected: 1,
            }),
            FormPart::Field(Field::Select {
                name: String::from("k"),
                options: alloc::vec![
                    (String::new(), String::from("No")),
                    (String::from("on"), String::from("Yes"))
                ],
                selected: 0,
            }),
            FormPart::Field(Field::Hidden {
                name: String::from("h"),
                value: String::from("x y&z"),
            }),
            FormPart::Field(Field::Submit {
                name: String::new(),
                label: String::from("Send"),
            }),
        ],
    }
}

/// The markup a test page's `m=` forces (`x` XHTML-MP, `h` XHTML, `t` the same as HTML, `w` WML as text, `c` WML compiled), whatever the
/// browser's `Accept`.
fn forced(query: &str) -> Option<(Markup, String)> {
    let v = url::form_pairs(query).into_iter().find(|(k, _)| k == "m")?.1;
    let m = match v.as_str() {
        "x" => Markup::XhtmlMp,
        "h" => Markup::Xhtml,
        "t" => Markup::Html,
        "w" => Markup::Wml,
        "c" => Markup::Wmlc,
        _ => return None,
    };
    Some((m, v))
}

/// The test page at `path` (below `/t`) for `r`.
#[must_use]
pub fn serve(r: &Req, m: Markup, path: &str) -> Resp {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let rest = path.strip_prefix("/t").unwrap_or(path).trim_start_matches('/');
    let (m, keep) = match forced(query) {
        Some((f, v)) => (f, Some(v)),
        None => (m, None),
    };
    // a link keeps the forced markup
    let at = |p: &str| -> String {
        match &keep {
            Some(v) => format!("{p}{}m={v}", if p.contains('?') { '&' } else { '?' }),
            None => String::from(p),
        }
    };
    let lk = |p: &str, t: &str| link(&at(p), t);
    match rest {
        "" => page(
            m,
            "Tests",
            &[
                para(alloc::vec![lk("/t/s", "Sizes")]),
                para(alloc::vec![lk("/t/i", "Pictures")]),
                para(alloc::vec![lk("/t/f", "Form GET")]),
                para(alloc::vec![lk("/t/fp", "Form POST")]),
                para(alloc::vec![lk("/t/c", "Cookie")]),
                para(alloc::vec![lk("/t/h", "Headers")]),
                para(alloc::vec![lk("/t/u", "Glyphs")]),
                para(alloc::vec![link("/t?m=x", "As XHTML-MP")]),
                para(alloc::vec![link("/t?m=w", "As WML")]),
                para(alloc::vec![link("/t?m=c", "As WMLC")]),
                para(alloc::vec![link("/", "Home")]),
            ],
        ),
        "s" => {
            let blocks: Vec<Block> = SIZES
                .iter()
                .map(|n| para(alloc::vec![lk(&format!("/t/s/{n}"), &format!("{n}"))]))
                .collect();
            page(m, "Sizes", &blocks)
        }
        "i" => {
            let blocks: Vec<Block> = PICTURES
                .iter()
                .map(|&(f, w, h, q)| {
                    let s = format!("{f}/{w}x{h}/{q}");
                    para(alloc::vec![lk(&format!("/t/i/{s}"), &s)])
                })
                .collect();
            page(m, "Pictures", &blocks)
        }
        "f" | "fp" => {
            let mut f = the_form(rest == "fp");
            if let Some(v) = &keep {
                f.parts.insert(
                    1,
                    FormPart::Field(Field::Hidden {
                        name: String::from("m"),
                        value: v.clone(),
                    }),
                );
            }
            page(
                m,
                if rest == "fp" { "Form POST" } else { "Form GET" },
                &[Block::Form(f)],
            )
        }
        "e" => {
            let from = if r.method == "POST" {
                String::from_utf8_lossy(&r.body).into_owned()
            } else {
                String::from(query)
            };
            let (m, _) = forced(&from).unwrap_or((m, String::new()));
            let mut blocks = alloc::vec![para(alloc::vec![text(&format!(
                "{} {}",
                r.method,
                if r.content_type.is_empty() { "" } else { &r.content_type }
            ))])];
            for (k, v) in url::form_pairs(&from) {
                blocks.push(para(alloc::vec![text(&format!("{k} = [{v}]"))]));
            }
            blocks.push(para(alloc::vec![lk("/t", "Tests")]));
            page(m, "Echo", &blocks)
        }
        "c" | "c2" => {
            let got = r.header("cookie").unwrap_or("(none)");
            let blocks = [
                para(alloc::vec![text(&format!("Cookie: {got}"))]),
                para(alloc::vec![lk("/t/c2", "Again")]),
                para(alloc::vec![lk("/t", "Tests")]),
            ];
            let mut resp = page(m, "Cookie", &blocks);
            if rest == "c" {
                resp.headers
                    .push((String::from("Set-Cookie"), String::from("probe=1; Path=/")));
            }
            resp
        }
        "u" => {
            // lines in groups, one page each: a character a browser refuses loses only its page
            let blocks: Vec<Block> = ["0-5", "0-2", "3-5", "6-8", "9", "10", "11", "0-11"]
                .iter()
                .map(|g| para(alloc::vec![lk(&format!("/t/u/{g}"), g)]))
                .collect();
            page(m, "Glyphs", &blocks)
        }
        r if r.starts_with("u/") => {
            let (a, b) = r[2..].split_once('-').unwrap_or((&r[2..], &r[2..]));
            let (a, b) = (a.parse::<usize>().unwrap_or(0), b.parse::<usize>().unwrap_or(0));
            let blocks: Vec<Block> = GLYPHS
                .iter()
                .enumerate()
                .filter(|(k, _)| (a..=b).contains(k))
                .map(|(_, g)| para(alloc::vec![text(g)]))
                .collect();
            page(m, &format!("Glyphs {a}-{b}"), &blocks)
        }
        "h" => {
            let mut blocks = alloc::vec![para(alloc::vec![text(&format!("{} {}", r.method, r.url))])];
            for (k, v) in &r.headers {
                blocks.push(para(alloc::vec![text(&format!("{k}: {v}"))]));
            }
            page(m, "Headers", &blocks)
        }
        _ => {
            if let Some(n) = rest.strip_prefix("s/").and_then(|n| n.parse::<usize>().ok()) {
                return sized(m, n.clamp(200, 200_000));
            }
            if let Some((f, w, h, q)) = rest.strip_prefix("i/").and_then(picture_spec) {
                let s = format!("{f}/{w}x{h}/{q}");
                let blocks = [
                    para(alloc::vec![text(&s)]),
                    para(alloc::vec![Inline::Image(format!("/t/p/{s}"), format!("[{s}]"), None)]),
                    para(alloc::vec![text("after"), Inline::Break, lk("/t/i", "Pictures")]),
                ];
                return page(m, &s, &blocks);
            }
            if let Some((ct, b)) = rest
                .strip_prefix("p/")
                .and_then(picture_spec)
                .and_then(|(f, w, h, q)| picture(f, w, h, q))
            {
                return Resp::ok(ct, b);
            }
            Resp::not_found(m)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(path: &str) -> Req {
        Req {
            method: String::from("GET"),
            url: format!("http://home.operator{path}"),
            headers: Vec::new(),
            content_type: String::new(),
            body: Vec::new(),
        }
    }

    #[test]
    fn sized_pages_are_their_size() {
        for m in [Markup::XhtmlMp, Markup::Wml, Markup::Wmlc] {
            for n in [1_000usize, 1_401, 12_345] {
                let r = serve(&req(""), m, &format!("/t/s/{n}"));
                assert_eq!(r.body.len(), n, "{m:?} {n}");
            }
        }
    }

    #[test]
    fn pictures_are_what_they_say() {
        for &(f, w, h, q) in &PICTURES {
            let r = serve(&req(""), Markup::XhtmlMp, &format!("/t/p/{f}/{w}x{h}/{q}"));
            assert_eq!(r.status, 200);
            let (_, sw, sh) = image::sniff(&r.body).unwrap();
            assert_eq!((sw, sh), (w, h), "{f} {w}x{h}");
        }
    }
}
