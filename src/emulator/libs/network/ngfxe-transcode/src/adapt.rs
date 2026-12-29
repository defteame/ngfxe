// SPDX-License-Identifier: MPL-2.0

//! The `adapted` setting, [`for_phone`]: what the phone gets for an upstream response.
//!
//! | Upstream | WAP 2.0 browser (XHTML-MP over HTTP) | WAP 1.x browser (WML over WSP) |
//! |---|---|---|
//! | WML (`text/vnd.wap.wml`) | passed when it fits and `Accept` names WML | compiled to WBXML when it fits |
//! | compiled WML | a notice: it cannot be shown | passed when it fits |
//! | XHTML-MP ([`written_for_phones`]) | passed as the first page when it fits | rebuilt |
//! | HTML, other XHTML | rebuilt ([`crate::build`]): text, links, images, forms; paginated | the same, as WML |
//! | plain text | paragraphs, paginated | the same |
//! | a picture | [`crate::image::adapt`]: passed, or scaled and converted, under the cap | the same |
//! | a file the phone hands on (a tone, a film, an app …: [`handed_off`]), or a type its `Accept` names | passed up to [`Profile::file_max`], past it a notice | the same |
//! | anything else | a notice naming the type and size | the same |
//!
//! An app's request (a Java app's `HttpConnection`: [`crate::is_app`], [`Profile::is_app`]) reads the body itself, so
//! its answer is passed as the site served it, inflated, whatever its type; a redirection is rewritten as for the
//! browser.
//!
//! WML or XHTML that is not passed is rebuilt like HTML. A redirection's `Location` is rewritten for the phone; a gzip
//! or deflate body is inflated first. Pages link to their neighbours with the `ngfxe-page` parameter
//! ([`crate::url::with_page`]), and each page is made from a new fetch of the upstream URL: nothing is kept between
//! requests (the cookie jar is `ngfxe-ipnet`'s).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::boundary::{Answer, Markup, Profile, Upstream, accepts, media, notice};
use crate::doc::{Block, Doc, Inline};
use crate::image::{self, Format};
use crate::render::{self, Nav};
use crate::{build, charset, fit, page, url, wml, xml};

/// The types a phone's browser hands to another of its programs, beside sound and video ([`handed_off`]): passed
/// whatever its `Accept` names. \[C:run\] The 5140 and the 3220 fetch a Java app's descriptor with their pages' `Accept`
/// (WML, XHTML, HTML, `*/*`, no Java type) and only its archive with their installer's
/// (`text/vnd.sun.j2me.app-descriptor, application/java, application/java-archive`); the 6230 a tone and a protected
/// file likewise. \[C:fw\] Each but the last installer's is named in the 6230's, the 3220's, the 5140's or the 7610's
/// firmware.
pub(crate) const HANDED_OFF: [&str; 26] = [
    // the installers' (RH-20 also names `application/x-java-archive`)
    "text/vnd.sun.j2me.app-descriptor",
    "application/java-archive",
    "application/java",
    "application/x-java-archive",
    "application/vnd.symbian.install",
    "x-epoc/x-sisx-app",
    // Contacts' and the Calendar's
    "text/x-vcard",
    "text/vcard",
    "text/x-vcalendar",
    "text/vcalendar",
    "text/calendar",
    // the Gallery's: a theme, tones served as another type, a game's data
    "application/vnd.nok-s40theme",
    "application/vnd.nokia.ringing-tone",
    "application/vnd.smaf",
    "text/x-imelody",
    "application/vnd.nokia.gamedata",
    "application/x-nokiagamedata",
    // protected files (OMA DRM 1.0) and what describes a download
    "application/vnd.oma.drm.message",
    "application/vnd.oma.drm.content",
    "application/vnd.oma.drm.rights+xml",
    "application/vnd.oma.drm.rights+wbxml",
    "application/vnd.oma.dd+xml",
    // the player's
    "application/vnd.rn-realmedia",
    "application/x-pn-realmedia",
    "application/smil",
    "application/sdp",
];

/// Whether the browser of a phone hands a file of type `t` (lower case) to another of its programs: sound, video, a
/// picture of a type of Nokia's (`image/vnd.nok-wallpaper`: what it is for, which a conversion would lose) and
/// [`HANDED_OFF`].
fn handed_off(t: &str) -> bool {
    ["audio/", "video/", "image/vnd.nok"].iter().any(|k| t.starts_with(k)) || HANDED_OFF.contains(&t)
}

/// What a page that cannot be made short enough for the phone says \[S\].
const TOO_LARGE: &str = "This page is too large for the phone.";
/// What the phone is told in place of a file past [`Profile::file_max`] \[S\].
pub const FILE_TOO_LARGE: &str = "This file is too large for the phone.";

/// The largest body the gateway inflates from a compressed response \[S\].
const INFLATE_MAX: usize = 8 << 20;

/// The body, inflated when compressed; `None` when that fails or the coding is unknown.
fn inflate(up: &Upstream<'_>) -> Option<Vec<u8>> {
    let e = up.encoding.trim().to_ascii_lowercase();
    let b = up.body;
    match e.as_str() {
        "" | "identity" => Some(b.to_vec()),
        "gzip" | "x-gzip" => {
            // RFC 1952: header fields skipped and the trailer not checked, as browsers do
            if b.len() < 18 || b[0] != 0x1F || b[1] != 0x8B || b[2] != 8 {
                return None;
            }
            let flg = b[3];
            let mut k = 10usize;
            if flg & 4 != 0 {
                let n = usize::from(u16::from_le_bytes([*b.get(k)?, *b.get(k + 1)?]));
                k += 2 + n;
            }
            for bit in [8u8, 16] {
                if flg & bit != 0 {
                    k += b.get(k..)?.iter().position(|&c| c == 0)? + 1;
                }
            }
            if flg & 2 != 0 {
                k += 2;
            }
            miniz_oxide::inflate::decompress_to_vec_with_limit(b.get(k..)?, INFLATE_MAX).ok()
        }
        "deflate" => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(b, INFLATE_MAX)
            .or_else(|_| miniz_oxide::inflate::decompress_to_vec_with_limit(b, INFLATE_MAX))
            .ok(),
        _ => None,
    }
}

/// Whether a page was written for a phone's browser: served as `application/vnd.wap.xhtml+xml`, or with an XHTML Mobile
/// Profile, XHTML Basic or WAP Forum doctype. Only such a page passes unchanged; any other is rebuilt \[S: RH-20 04.08
/// dropped its connection on a search engine's XHTML page passed unchanged, and took the rebuilt pages\].
fn written_for_phones(media: &str, text: &str) -> bool {
    if media == "application/vnd.wap.xhtml+xml" {
        return true;
    }
    // the first 512 bytes, cut at a character boundary (fuzz finding: a character across byte 512 panicked)
    let head = &text[..text.floor_char_boundary(512)];
    let doctype = head
        .find("<!DOCTYPE")
        .or_else(|| head.find("<!doctype"))
        .map_or("", |k| &head[k..]);
    let doctype = &doctype[..doctype.find('>').unwrap_or(doctype.len())];
    doctype.contains("XHTML Mobile") || doctype.contains("XHTML Basic") || doctype.contains("WAPFORUM")
}

/// Page `n` of `doc` for the phone; `at` is the upstream URL. No page is longer than the browser takes
/// ([`Profile::room`]).
fn paged(p: &Profile, doc: Doc, at: &str, n: u16, status: u16) -> Answer {
    let phone_url = url::for_phone(at).unwrap_or_default();
    let link = phone_url.len() + 20;
    // a long address twice would take half of a short page: the link to the next page alone
    let both = page::overhead(p.markup, "", 2 * link) <= p.room / 2;
    let urls = if both { 2 * link } else { link };
    let doc = fit::fit(doc, p.markup, p.room, p.pieces, urls);
    let pages = page::paginate(&doc, p.markup, p.budget, p.pieces, urls);
    let count = pages.len().min(usize::from(u16::MAX)) as u16;
    let n = n.min(count - 1);
    let nav = Nav {
        prev: (both && n > 0).then(|| url::with_page(&phone_url, n - 1)),
        next: (n + 1 < count).then(|| url::with_page(&phone_url, n + 1)),
        n: n + 1,
        of: count,
    };
    let (ct, body) = render::page(p.markup, &doc.title, &pages[usize::from(n)], &nav);
    if body.len() > p.room {
        return notice(p, 502, "Too large", &[TOO_LARGE], None);
    }
    Answer::new(status, ct, body, format!("page {} of {count}", n + 1))
}

/// Plain text as a document titled with the host: a paragraph per block between blank lines, its line breaks kept.
fn text_doc(t: &str, at: &str) -> Doc {
    let mut d = Doc {
        title: url::parse(at).map(|p| p.host()).unwrap_or_default(),
        blocks: Vec::new(),
    };
    for para in t.split("\n\n") {
        let mut v: Vec<Inline> = Vec::new();
        for (i, line) in para.lines().enumerate() {
            if i > 0 {
                v.push(Inline::Break);
            }
            let line = line.trim_end();
            if !line.is_empty() {
                v.push(Inline::Text(String::from(line)));
            }
        }
        if v.iter().any(|i| !matches!(i, Inline::Break)) {
            d.blocks.push(Block::Para(v));
        }
    }
    d
}

/// What the phone gets for `up`: page `n` (the `ngfxe-page` parameter, 0 the first) for a browser of profile `p`.
#[must_use]
pub fn for_phone(up: &Upstream<'_>, n: u16, p: &Profile) -> Answer {
    // a redirection, its target rewritten for the phone
    if (300..400).contains(&up.status) && !up.location.is_empty() {
        let to = url::resolve(up.url, up.location).and_then(|u| url::for_phone(&u));
        if let Some(to) = to {
            let mut a = notice(p, up.status, "Moved", &["This page moved."], None);
            a.headers.push((String::from("Location"), to.clone()));
            a.what = format!("redirect to {to}");
            return a;
        }
    }
    let Some(body) = inflate(up) else {
        return notice(
            p,
            502,
            "Cannot show",
            &["The site compressed this page in a way the gateway cannot read."],
            Some(up.url),
        );
    };
    // an app's request: its answer as served, the redirection above aside (a page made for a browser would break it)
    if p.is_app() {
        return Answer::new(up.status, up.content_type, body, String::from("passed"));
    }
    let m = media(up.content_type);
    let cs = charset::of_content_type(up.content_type);
    // a browser of HTML is told the size a site gives its pictures: it keeps their place from the start
    let sizes = p.shows_html().then_some(&p.pictures);
    match m.as_str() {
        "text/vnd.wap.wml" => {
            if p.markup == Markup::Wml || (p.markup.is_xhtml() && accepts(&p.accept, "text/vnd.wap.wml")) {
                if body.len() <= p.page_max {
                    let text = charset::utf8_xml(&charset::decode(&body, cs.as_deref()));
                    let ct = "text/vnd.wap.wml; charset=utf-8";
                    return Answer::new(up.status, ct, text.into_bytes(), String::from("passed"));
                }
            } else if p.markup == Markup::Wmlc {
                let text = charset::decode(&body, cs.as_deref());
                if let Some(deck) = wml::parse(&text) {
                    let c = xml::wbxml(&deck);
                    if c.len() <= p.page_max {
                        return Answer::new(up.status, "application/vnd.wap.wmlc", c, String::from("compiled"));
                    }
                }
            }
            // too large or not WML: rebuilt like HTML
            let text = charset::decode(&body, cs.as_deref());
            paged(p, build::build(&text, up.url, sizes), up.url, n, up.status)
        }
        "application/vnd.wap.wmlc" => {
            let reads = p.markup == Markup::Wmlc;
            if reads && body.len() <= p.page_max {
                return Answer::new(up.status, "application/vnd.wap.wmlc", body, String::from("passed"));
            }
            let why = if reads {
                TOO_LARGE
            } else {
                "This page is compiled WML, which this browser does not read."
            };
            notice(p, 415, "Cannot show", &[why], Some(up.url))
        }
        "application/vnd.wap.xhtml+xml" | "application/xhtml+xml" | "text/html" => {
            let text = charset::decode(&body, cs.as_deref());
            if p.markup.is_xhtml() && n == 0 && body.len() <= p.page_max && written_for_phones(&m, &text) {
                let ct = if accepts(&p.accept, &m) {
                    m.as_str()
                } else {
                    p.markup.media_type()
                };
                let ct = format!("{ct}; charset=utf-8");
                let body = charset::utf8_xml(&text).into_bytes();
                return Answer::new(up.status, &ct, body, String::from("passed"));
            }
            paged(p, build::build(&text, up.url, sizes), up.url, n, up.status)
        }
        "text/plain" => {
            let text = charset::decode(&body, cs.as_deref());
            paged(p, text_doc(&text, up.url), up.url, n, up.status)
        }
        t if !handed_off(t) && (t.starts_with("image/") || is_picture(&body)) => {
            match image::adapt(&body, &p.pictures) {
                Some(o) => {
                    let what = if o.passed {
                        String::from("picture passed")
                    } else {
                        format!("picture {}x{} {}", o.w, o.h, o.format.content_type())
                    };
                    Answer::new(up.status, o.format.content_type(), o.bytes, what)
                }
                // a kind of picture not read here that the phone names (`image/bmp`): as any other file
                None if !Format::is_read(t) && accepts(&p.accept, t) => file(p, up.status, t, body),
                None => Answer::new(415, "text/plain", Vec::new(), String::from("picture refused")),
            }
        }
        t if !t.is_empty() && (handed_off(t) || accepts(&p.accept, t)) => file(p, up.status, t, body),
        t => {
            let what = format!("{} ({} octets)", if t.is_empty() { "unknown" } else { t }, body.len());
            notice(p, 415, "Cannot show", &["The phone cannot show this:", &what], None)
        }
    }
}

/// Whether `body`, of a type that is no picture's, is one all the same. A WBMP begins with two zero octets, as many a
/// file does (a 3GP film's first box), so it needs its type.
fn is_picture(body: &[u8]) -> bool {
    image::sniff(body).is_some_and(|(f, ..)| f != Format::Wbmp)
}

/// A file for the phone, passed as the site served it, or past [`Profile::file_max`] a page that says so. The page
/// goes as a 200: the browsers show a page of their own words for an error's status and drop ours \[C:run: the 6230
/// 05.50 says "File format unknown" for a 415\].
fn file(p: &Profile, status: u16, t: &str, body: Vec<u8>) -> Answer {
    if body.len() <= p.file_max {
        return Answer::new(status, t, body, String::from("passed"));
    }
    let size = format!("{} KB, of at most {}", body.len().div_ceil(1024), p.file_max / 1024);
    let mut a = notice(p, 200, "Too large", &[FILE_TOO_LARGE, &size], None);
    a.what = format!("a file of {} octets, too large", body.len());
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boundary::PAGE_BUDGET;

    fn up<'a>(ct: &'a str, body: &'a [u8]) -> Upstream<'a> {
        Upstream {
            url: "https://ex.org/a/b",
            status: 200,
            content_type: ct,
            encoding: "",
            location: "",
            body,
        }
    }

    const XHTML_ACCEPT: &str = "text/vnd.wap.wml, application/vnd.wap.xhtml+xml, application/xhtml+xml, \
                                image/gif, image/jpeg, image/png, text/html, application/java-archive";
    const WSP_ACCEPT: &str = "application/vnd.wap.wmlc, text/html, image/gif, image/jpeg, image/vnd.wap.wbmp";
    /// The 9500's browser (RA-2 05.22(07)) \[C:run\].
    const RA2_ACCEPT: &str =
        "application/vnd.oma.drm.message, text/html, image/png, image/jpeg, image/gif, image/x-xbitmap, */*";

    #[test]
    fn profiles_follow_the_browser() {
        let a = Profile::of(false, XHTML_ACCEPT);
        assert_eq!(
            (a.markup, a.markup.content_type()),
            (Markup::XhtmlMp, "application/vnd.wap.xhtml+xml")
        );
        assert!(a.pictures.formats.has(Format::Gif) && !a.pictures.formats.has(Format::Png));
        let b = Profile::of(true, WSP_ACCEPT);
        assert_eq!(b.markup, Markup::Wmlc);
        assert_eq!(Profile::of(false, "text/vnd.wap.wml").markup, Markup::Wml);
        // a one-bit screen's browser names WBMP and no JPEG; one that names no picture type gets colours
        let two = |accept: &str| {
            let p = Profile::of(true, accept).pictures;
            (p.two_tone, p.max_w)
        };
        assert_eq!(
            two("application/vnd.wap.wmlc, image/vnd.wap.wbmp, image/gif"),
            (true, 83)
        );
        for accept in [WSP_ACCEPT, "", "*/*", "image/gif", "application/vnd.wap.wmlc"] {
            assert_eq!(two(accept), (false, 120), "{accept:?}");
        }
    }

    /// The markup chosen from `Accept`, by `Markup::of` and `Profile::of` alike.
    #[test]
    fn the_markup_follows_accept() {
        for (wsp, accept, m) in [
            (true, WSP_ACCEPT, Markup::Wmlc),
            (true, "", Markup::Wmlc),
            (false, XHTML_ACCEPT, Markup::XhtmlMp),
            (
                false,
                "application/vnd.wap.xhtml+xml;q=0.9, text/vnd.wap.wml",
                Markup::XhtmlMp,
            ),
            (false, "", Markup::XhtmlMp),
            (false, "text/vnd.wap.wml, image/vnd.wap.wbmp", Markup::Wml),
            (false, "text/html, text/vnd.wap.wml", Markup::Wml),
            (false, "application/xhtml+xml, text/vnd.wap.wml", Markup::Xhtml),
            (false, "text/html, */*", Markup::Html),
            (false, RA2_ACCEPT, Markup::Html),
            (false, "text/html, application/xhtml+xml", Markup::Xhtml),
            (false, "image/gif", Markup::Xhtml),
        ] {
            assert_eq!(Markup::of(wsp, accept), m, "{wsp} {accept:?}");
            assert_eq!(Profile::of(wsp, accept).markup, m, "{wsp} {accept:?}");
        }
        assert_eq!(Markup::Xhtml.content_type(), "application/xhtml+xml");
        // a browser of HTML is told the charset, for a page made here and for one passed
        assert_eq!(Markup::Html.content_type(), "text/html; charset=utf-8");
        assert!(Markup::Xhtml.is_xhtml() && Markup::Html.is_xhtml() && !Markup::Wml.is_xhtml());
        let made_for_phones = "<!DOCTYPE html PUBLIC \"-//WAPFORUM//DTD XHTML Mobile 1.0//EN\" \"x\"><html><body>\
                               <p>\u{B7}</p></body></html>";
        for (page, what) in [("<p>\u{B7}</p>", "page 1 of 1"), (made_for_phones, "passed")] {
            let a = for_phone(
                &up("text/html; charset=utf-8", page.as_bytes()),
                0,
                &Profile::of(false, RA2_ACCEPT),
            );
            assert_eq!(
                (a.what.as_str(), a.content_type.as_str()),
                (what, "text/html; charset=utf-8")
            );
        }
    }

    #[test]
    fn a_browser_of_html_is_told_the_pictures_size() {
        // (the site's attributes, what the 9500's page gets): fitted to the width and height a picture gets
        for (given, told) in [
            ("width=\"640\" height=\"360\"", " width=\"120\" height=\"68\""),
            ("width=\"64px\" height=\"48px\"", " width=\"64\" height=\"48\""),
            ("width=\"100\" height=\"4000\"", " width=\"12\" height=\"480\""),
            ("width=\"640\"", ""),
            ("width=\"100%\" height=\"auto\"", ""),
            ("", ""),
        ] {
            let page = format!("<p>a</p><img src=\"/p.jpg\" alt=\"b\" {given}>");
            let page = up("text/html", page.as_bytes());
            let shown = |accept| {
                let a = for_phone(&page, 0, &Profile::of(false, accept));
                String::from_utf8(a.body).unwrap()
            };
            let img = |size| format!("<img src=\"http://ex.org/p.jpg\" alt=\"b\"{size}/>");
            assert!(shown(RA2_ACCEPT).contains(&img(told)), "{given}");
            // a browser of XHTML gets no size, nor does an app that asks for HTML alone
            for other in [XHTML_ACCEPT, "text/html"] {
                assert!(shown(other).contains(&img("")), "{given} {other}");
            }
        }
    }

    /// Pages with what is hard to cut: long paragraphs, many links, a link's and a picture's text longer than a page, a
    /// long title, a form that holds a whole page, one with a list longer than a page, one with a page-long hidden
    /// value. Each with words that a reader must still find.
    fn hard_pages() -> Vec<(&'static str, String, Vec<String>)> {
        let words = |p: &str, n: usize| (0..n).map(|k| format!("{p}{k}.")).collect::<Vec<_>>();
        let own = |v: &[&str]| v.iter().map(|w| String::from(*w)).collect::<Vec<_>>();
        let (a, b) = (words("text", 900), words("more", 700));
        let (ta, tb) = (a.join(" "), b.join(" "));
        let both = [&a[..], &b].concat();
        let heads: Vec<String> = (0..120).map(|k| format!("headline{k} of")).collect();
        let mut links = String::new();
        for (k, h) in heads.iter().enumerate() {
            links.push_str(&format!(
                "<li><a href=\"/news/2026/story-{k}.html\">{h} the day</a></li>"
            ));
        }
        let mut choices = String::new();
        for k in 0..240 {
            let chosen = if k == 200 { " selected" } else { "" };
            choices.push_str(&format!("<option value=\"c{k}\"{chosen}>country{k}</option>"));
        }
        let hidden = "x".repeat(9_000);
        let page =
            |title: &str, body: String| format!("<html><head><title>{title}</title></head><body>{body}</body></html>");
        alloc::vec![
            ("paragraphs", page("T", format!("<p>{ta}</p><p>{tb}</p>")), both.clone()),
            ("links", page("T", format!("<ul>{links}</ul>")), heads),
            (
                "a long link",
                page("T", format!("<p><a href=\"/x\">{tb}</a> after</p>")),
                [&b[..], &own(&["after"])].concat(),
            ),
            (
                "a picture's text",
                page("T", format!("<p>before <img src=\"/p.gif\" alt=\"{tb}\"> after</p>")),
                own(&["before", "more0.", "after"]),
            ),
            ("a long title", page(&tb, format!("<p>{ta}</p>")), a.clone()),
            (
                "a page in a form",
                page(
                    "T",
                    format!(
                        "<form action=\"/s\" method=\"post\"><p>{ta}</p>Your name: <input name=\"who\"><p>{tb}</p></form>"
                    ),
                ),
                [&both[..], &own(&["name:", "who", "Submit"])].concat(),
            ),
            (
                "a long list",
                page(
                    "T",
                    format!(
                        "<p>Choose</p><form action=\"/s\">Country: <select name=\"c\">{choices}</select>\
                         <input type=\"submit\" value=\"Go\"></form>"
                    ),
                ),
                own(&[
                    "Choose",
                    "Country:",
                    "country0",
                    "country200",
                    "Not all the choices fit on the phone.",
                    "Go",
                ]),
            ),
            (
                "a long hidden value",
                page(
                    "T",
                    format!(
                        "<form action=\"/s\" method=\"post\"><input type=\"hidden\" name=\"state\" value=\"{hidden}\">\
                         Name: <input name=\"n\"></form><p>end</p>"
                    ),
                ),
                own(&["This form is too large for the phone.", "end"]),
            ),
        ]
    }

    /// Every page of `body` for `p`, following the next-page parameter.
    fn all_pages(p: &Profile, at: &str, ct: &str, body: &[u8]) -> Vec<Answer> {
        let get = |n| {
            for_phone(
                &Upstream {
                    url: at,
                    ..up(ct, body)
                },
                n,
                p,
            )
        };
        let first = get(0);
        let count: u16 = first.what.rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or(1);
        core::iter::once(first).chain((1..count).map(get)).collect()
    }

    /// For a session that takes short replies, every page the gateway writes fits, at a short address and at the
    /// longest, and no word is lost.
    #[test]
    fn every_page_fits_a_short_session() {
        let long = format!("https://ex.org/{}", "d/".repeat(240));
        for room in [1_396, 2_796] {
            let p = Profile::of(true, WSP_ACCEPT).within(room);
            for at in ["https://ex.org/a/b", &long] {
                for (name, page, words) in hard_pages() {
                    let pages = all_pages(&p, at, "text/html; charset=utf-8", page.as_bytes());
                    let mut seen = String::new();
                    for (k, a) in pages.iter().enumerate() {
                        assert!(a.what.starts_with("page "), "{name}, {room}: {} is {}", k, a.what);
                        assert!(a.body.len() <= room, "{name}: page {k} is {} of {room}", a.body.len());
                        seen.push_str(&String::from_utf8_lossy(&a.body));
                        seen.push('\n');
                        let next = format!("ngfxe-page={}\0", k + 1);
                        assert_eq!(seen.contains(&next), k + 1 < pages.len(), "{name}: page {k} leads on");
                    }
                    for w in &words {
                        assert!(seen.contains(w.as_str()), "{name}, {room}: {w} is lost");
                    }
                }
            }
        }
    }

    /// A page has no more pieces than its browser has memory for, however short they are: 400 lines of a number each
    /// were dropped by the 3100 (RH-19 03.10), and 104 lines, 1,155 octets compiled, stopped the 8310 (NHM-7 06.20),
    /// whose session takes short replies. A form of more fields than that is not sent to it.
    #[test]
    fn a_page_has_few_enough_pieces_for_its_browser() {
        let lines = |n: usize| -> String { (0..n).map(|k| format!("<p>Text {k}</p>")).collect() };
        let fields: String = (0..80).map(|k| format!("<input name=\"n{k}\">")).collect();
        let form = format!("<form action=\"/s\">{fields}<input type=\"submit\" value=\"Go\"></form>");
        let free = Profile::of(true, WSP_ACCEPT);
        let short = free.clone().within(2_796);
        let of = |p: &Profile, page: &str| all_pages(p, "https://ex.org/", "text/html", page.as_bytes());
        let told = |a: &Answer| String::from_utf8_lossy(&a.body).contains("too large for the phone");
        let xhtml = Profile::of(false, XHTML_ACCEPT);
        assert_eq!([&free, &xhtml].map(|p| of(p, &lines(245)).len()), [1, 1]);
        assert_eq!([&free, &xhtml].map(|p| of(p, &lines(246)).len()), [2, 1]);
        let pages = of(&short, &lines(104));
        assert_eq!(pages.len(), 2);
        let seen: String = pages.iter().map(|a| String::from_utf8_lossy(&a.body)).collect();
        assert!((0..104).all(|k| seen.contains(&format!("Text {k}\0"))));
        assert!(!of(&free, &form).iter().any(told) && of(&short, &form).iter().any(told));
    }

    /// A session that takes as much as the shipped WAP 1.x browsers' sessions do changes no page or picture: the same
    /// octets as without a limit.
    #[test]
    fn a_session_that_takes_more_changes_nothing() {
        let free = Profile::of(true, WSP_ACCEPT);
        let p = free.clone().within(65_531);
        for (name, page, _) in hard_pages() {
            for ct in ["text/html; charset=utf-8", "text/plain"] {
                let of = |p: &Profile| all_pages(p, "https://ex.org/a/b", ct, page.as_bytes());
                assert_eq!(of(&free), of(&p), "{name}, {ct}");
            }
        }
        let img = image::Image::new(400, 300);
        let gif = image::gif::encode(
            400,
            300,
            &alloc::vec![0; img.px.len()],
            &[[0, 0, 0], [255, 255, 255]],
            None,
        );
        assert_eq!(
            for_phone(&up("image/gif", &gif), 0, &free),
            for_phone(&up("image/gif", &gif), 0, &p)
        );
    }

    #[test]
    fn html_is_paginated_with_links_back_through_the_gateway() {
        let mut page = String::from("<html><head><title>Long</title></head><body>");
        for k in 0..200 {
            page.push_str(&format!(
                "<p>Paragraph {k} with <a href=\"/p{k}\">a link</a> and some words to fill it.</p>"
            ));
        }
        let b = Profile::of(true, WSP_ACCEPT);
        let a0 = for_phone(&up("text/html; charset=utf-8", page.as_bytes()), 0, &b);
        assert_eq!(a0.content_type, "application/vnd.wap.wmlc");
        assert!(a0.body.len() <= PAGE_BUDGET, "{}", a0.body.len());
        assert!(a0.what.starts_with("page 1 of "), "{}", a0.what);
        let s = String::from_utf8_lossy(&a0.body);
        assert!(s.contains("ex.org/p0") && s.contains("ex.org/a/b?ngfxe-page=1"), "{s}");
        let a = Profile::of(false, XHTML_ACCEPT);
        let x2 = for_phone(&up("text/html", page.as_bytes()), 2, &a);
        let s = String::from_utf8(x2.body).unwrap();
        assert!(
            s.contains("<a href=\"http://ex.org/a/b?ngfxe-page=1\">&lt; Prev</a>"),
            "{s}"
        );
        assert!(x2.what.starts_with("page 3 of "));
        assert_eq!(
            for_phone(&up("text/html", page.as_bytes()), 2, &a).body,
            s.into_bytes(),
            "the same octets"
        );
    }

    #[test]
    fn what_the_browser_reads_passes_and_wml_is_compiled() {
        let a = Profile::of(false, XHTML_ACCEPT);
        let b = Profile::of(true, WSP_ACCEPT);
        let x = b"<?xml version=\"1.0\"?><html><body><p>hi</p></body></html>";
        assert_eq!(for_phone(&up("application/vnd.wap.xhtml+xml", x), 0, &a).what, "passed");
        // XHTML not written for phones is rebuilt; with XHTML-MP's doctype it passes
        assert_eq!(for_phone(&up("application/xhtml+xml", x), 0, &a).what, "page 1 of 1");
        let mp = b"<!DOCTYPE html PUBLIC \"-//WAPFORUM//DTD XHTML Mobile 1.0//EN\" \"x\"><html><body/></html>";
        assert_eq!(for_phone(&up("application/xhtml+xml", mp), 0, &a).what, "passed");
        // the browsers refuse a page holding an emoji: it is dropped, whether the page is passed or rebuilt
        let e = "<html><body><p>Hi \u{1F44B} there</p></body></html>";
        let got = for_phone(&up("application/vnd.wap.xhtml+xml", e.as_bytes()), 0, &a);
        assert!(String::from_utf8(got.body).unwrap().contains("Hi  there"));
        let got = for_phone(&up("text/html", e.as_bytes()), 0, &b);
        assert!(!got.body.windows(4).any(|w| w == "\u{1F44B}".as_bytes()));
        assert!(
            Profile::of(false, "text/html, */*").pictures.formats.has(Format::Jpeg),
            "06.34's Accept"
        );
        let w = b"<wml><card title=\"T\"><p>Hi <a href=\"/x\">x</a></p></card></wml>";
        assert_eq!(for_phone(&up("text/vnd.wap.wml", w), 0, &a).what, "passed");
        let c = for_phone(&up("text/vnd.wap.wml", w), 0, &b);
        assert_eq!(
            (c.what.as_str(), c.content_type.as_str()),
            ("compiled", "application/vnd.wap.wmlc")
        );
        assert_eq!(&c.body[..6], &[0x03, 0x04, 0x6A, 0x00, 0x7F, 0xE7]);
        let j = for_phone(&up("application/java-archive", b"PK\x03\x04"), 0, &a);
        assert_eq!(j.what, "passed");
        let z = for_phone(&up("application/zip", b"PK\x03\x04"), 0, &a);
        assert_eq!(z.status, 415);
    }

    /// The 5140's and the 3220's pages' `Accept` and their installer's \[C:run\].
    const S40_PAGES_ACCEPT: &str = "application/vnd.wap.wmlscriptc, text/vnd.wap.wml, application/vnd.wap.xhtml+xml, \
                                    application/xhtml+xml, text/html, multipart/mixed, */*";
    const S40_INSTALLER_ACCEPT: &str = "text/vnd.sun.j2me.app-descriptor, application/java, application/java-archive";

    /// A Java app's descriptor and archive pass whatever the browser's `Accept` names: the 5140 and the 3220 ask for the
    /// descriptor with their pages' `Accept`, which names no Java type; `*/*` passes nothing else.
    #[test]
    fn a_java_app_passes_with_the_pages_accept() {
        for accept in [S40_PAGES_ACCEPT, S40_INSTALLER_ACCEPT] {
            let p = Profile::of(false, accept);
            for t in HANDED_OFF {
                let a = for_phone(&up(t, b"MIDlet-Name: Hello\n"), 0, &p);
                assert_eq!(
                    (a.status, a.what.as_str(), a.content_type.as_str()),
                    (200, "passed", t),
                    "{accept}: {t}"
                );
            }
        }
        let z = for_phone(
            &up("application/zip", b"PK\x03\x04"),
            0,
            &Profile::of(false, S40_PAGES_ACCEPT),
        );
        assert_eq!(z.status, 415);
    }

    /// What a phone's browser hands to another of its programs arrives as the site served it, its type kept, whatever
    /// the pages' `Accept` names: tones, films, protected files, cards, themes and the installers' files; a picture of a
    /// type of Nokia's says what it is for, so it is not made another; and a kind of picture not read here goes to a
    /// phone that names it.
    #[test]
    fn a_file_the_phone_hands_on_passes_whole() {
        let p = Profile::of(false, S40_PAGES_ACCEPT);
        let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
        for (t, body) in [
            ("audio/midi", &b"MThd\x00\x00\x00\x06"[..]),
            ("audio/amr", b"#!AMR\n"),
            ("video/3gpp", b"\x00\x00\x00\x18ftyp3gp4"),
            ("application/vnd.oma.drm.message", b"--b\r\n"),
            ("text/x-vcard", b"BEGIN:VCARD\r\n"),
            ("text/x-vcalendar", b"BEGIN:VCALENDAR\r\n"),
            ("application/vnd.nok-s40theme", b"PK\x03\x04"),
            ("application/vnd.symbian.install", b"\x00\x00\x00\x00"),
            ("image/vnd.nok-wallpaper", gif),
        ] {
            let served = format!("{}; name=\"a\"", t.to_ascii_uppercase());
            let a = for_phone(&up(&served, body), 0, &p);
            assert_eq!(
                (a.status, a.content_type.as_str(), &a.body[..], a.what.as_str()),
                (200, t, body, "passed"),
                "{t}"
            );
        }
        let bmp = up("image/bmp", b"BM\x00\x00");
        assert_eq!(for_phone(&bmp, 0, &p).status, 415, "no phone's Accept names it");
        let names = Profile::of(false, "text/html, image/gif, image/bmp");
        assert_eq!(for_phone(&bmp, 0, &names).what, "passed");
        let broken = up("image/gif", b"no picture");
        assert_eq!(for_phone(&broken, 0, &names).what, "picture refused");
        // a film's first box, read as a WBMP's head, is no picture
        let film = up(
            "application/octet-stream",
            b"\x00\x00\x00\x18ftyp3gp4\x00\x00\x00\x003gp4isom",
        );
        assert_eq!(for_phone(&film, 0, &p).status, 415);
    }

    /// A file past what the phone takes is a page that says so, a 200 (an error's page the browser would not show);
    /// the longer files of a phone that takes them pass, as far as its browser's session has room.
    #[test]
    fn a_file_past_the_phones_limit_is_a_page_that_says_so() {
        let p = Profile::of(false, S40_PAGES_ACCEPT);
        let most = alloc::vec![7u8; p.file_max];
        assert_eq!(for_phone(&up("audio/midi", &most), 0, &p).body, most);
        let long = alloc::vec![7u8; p.file_max + 1];
        for t in ["audio/midi", "application/vnd.symbian.install"] {
            let a = for_phone(&up(t, &long), 0, &p);
            let said = String::from_utf8_lossy(&a.body).into_owned();
            assert_eq!(
                (a.status, a.content_type.as_str()),
                (200, p.markup.content_type()),
                "{t}"
            );
            assert!(
                said.contains(FILE_TOO_LARGE) && said.contains("257 KB, of at most 256"),
                "{said}"
            );
            let q = p.clone().taking(4 << 20);
            assert_eq!(for_phone(&up(t, &long), 0, &q).body, long, "{t}");
            let short = p.clone().within(30_000).taking(4 << 20);
            assert_eq!(short.file_max, 30_000);
            assert_eq!(for_phone(&up(t, &long), 0, &short).status, 200);
        }
    }

    /// Each request measured \[C:run\]: what made it, its headers as the gateway read them (one a line; an `Accept` of
    /// many types cut to its first ones; the `Host` left out), for a method of a WSP session whether it named its own
    /// `Accept`, and whether it is an app's. The browser's pages and pictures (the 6220's Reload too), the installer's
    /// archive, and Java's `HttpConnection` as it asks and with an `Accept` the app set itself. Over WSP the session's
    /// headers come first and the method's own after them (the 7250i's as the 6610i's). They are kept as data, a block
    /// a request, in `tests/fixtures/measured-requests.txt`: the products they name are the evidence, never a branch.
    const MEASURED: &str = include_str!("../tests/fixtures/measured-requests.txt");

    /// A measured request: what made it, its headers, whether a method of a WSP session named its own `Accept`, and
    /// whether it is an app's.
    type Measured = (&'static str, Vec<(String, String)>, Option<bool>, bool);

    /// The measured requests read from [`MEASURED`].
    fn measured() -> Vec<Measured> {
        let mut out: Vec<Measured> = Vec::new();
        for l in MEASURED.lines() {
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            if let Some(what) = l.strip_prefix("== ") {
                out.push((what, Vec::new(), None, false));
                continue;
            }
            let at = out.last_mut().expect("a header before the first block");
            if let Some(w) = l.strip_prefix("wsp-own: ") {
                at.2 = match w {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            } else if let Some(a) = l.strip_prefix("app: ") {
                at.3 = a == "true";
            } else if let Some((k, v)) = l.split_once(": ") {
                at.1.push((String::from(k), String::from(v)));
            }
        }
        out
    }

    /// Every measured request is told apart as its maker is: the browser's answers converted, an app's (the
    /// installer's too) passed as served whatever `Accept` the app set.
    #[test]
    fn an_apps_request_is_told_from_the_browsers_and_answered_as_served() {
        let m = measured();
        assert_eq!(m.len(), 19, "the measured requests read");
        for (what, hs, wsp_own, app) in m {
            assert_eq!(crate::is_app(&hs, wsp_own), app, "{what}");
            // the Accept the gateway keeps for the content rules
            let accept = if app {
                String::from(crate::APP_ACCEPT)
            } else {
                let a: Vec<&str> = hs
                    .iter()
                    .filter(|(k, _)| k == "Accept")
                    .map(|(_, v)| v.as_str())
                    .collect();
                a.join(", ")
            };
            let p = Profile::of(wsp_own.is_some(), &accept);
            assert_eq!(p.is_app(), app, "{what}");
            let a = for_phone(&up("text/plain", b"ngfxe get\n"), 0, &p);
            if app {
                assert_eq!(
                    (a.status, a.content_type.as_str(), &a.body[..], a.what.as_str()),
                    (200, "text/plain", &b"ngfxe get\n"[..], "passed"),
                    "{what}"
                );
            } else {
                assert_ne!(a.what, "passed", "{what}: converted");
            }
        }
        // an app's answer passes whatever its type
        let z = for_phone(
            &up("application/zip", b"PK\x03\x04"),
            0,
            &Profile::of(false, crate::APP_ACCEPT),
        );
        assert_eq!((z.status, &z.body[..]), (200, &b"PK\x03\x04"[..]));
    }

    #[test]
    fn a_redirect_and_a_compressed_body() {
        let a = Profile::of(false, XHTML_ACCEPT);
        let mut u = up("text/html", b"");
        u.status = 301;
        u.location = "https://www.ex.org/new";
        let r = for_phone(&u, 0, &a);
        assert_eq!(
            r.headers,
            [(String::from("Location"), String::from("http://www.ex.org/new"))]
        );
        let body = b"<p>compressed</p>";
        // a zlib stream of one stored block (RFC 1950, 1951 §3.2.4)
        let mut z = alloc::vec![0x78, 0x01, 1];
        z.extend_from_slice(&(body.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(body.len() as u16)).to_le_bytes());
        z.extend_from_slice(body);
        z.extend_from_slice(&ngfxe_digest::sum::adler32(body).to_be_bytes());
        let mut u = up("text/html", &z);
        u.encoding = "deflate";
        let s = String::from_utf8(for_phone(&u, 0, &a).body).unwrap();
        assert!(s.contains("<p>compressed</p>"), "{s}");
    }
}
