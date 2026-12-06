// SPDX-License-Identifier: MPL-2.0

//! The `served` setting, [`as_served`]: the phone gets the site's status, body and `Content-Type` unchanged, and the
//! gateway does only what an operator's gateway of the phones' day did.
//!
//! | Upstream | WAP 2.0 browser (over HTTP) | WAP 1.x browser (over WSP) |
//! |---|---|---|
//! | WML (`text/vnd.wap.wml`) | as served | compiled to WBXML (WAP-192), the form WSP carries; not WML: a 502 notice |
//! | anything else, a redirection included | as served | the same |
//!
//! Nothing else of [`crate::for_phone`] applies: a page past the browser's limit is passed and the phone refuses it, a
//! picture is not converted, links and charsets are kept, and no type is refused (the phone shows its own "format not
//! supported"). A compressed body, a deck included, is passed with its `Content-Encoding`. WMLScript
//! (`text/vnd.wap.wmlscript`) is passed as text, where a gateway of the day compiled it for a WSP browser \[S\]: this
//! library has no WMLScript compiler.

use alloc::string::String;
use alloc::vec::Vec;

use crate::boundary::{Answer, Markup, Profile, Upstream, media, notice};
use crate::{charset, wml, xml};

/// What the phone gets, as served, for `up` and a browser of profile `p`: the upstream's status, `Content-Type` and
/// body unchanged, except a WML deck for a WSP browser, which is compiled. The headers are the upstream's `Location`
/// and `Content-Encoding`, when present.
#[must_use]
pub fn as_served(up: &Upstream<'_>, p: &Profile) -> Answer {
    let mut headers: Vec<(String, String)> = Vec::new();
    if !up.location.is_empty() {
        headers.push((String::from("Location"), String::from(up.location)));
    }
    let coded = !matches!(up.encoding.trim(), "" | "identity");
    if coded {
        headers.push((String::from("Content-Encoding"), String::from(up.encoding.trim())));
    }
    // WSP carries a deck compiled (WAP-230 §8.2.3.3, WAP-192): compile the text served
    if p.markup == Markup::Wmlc && !coded && media(up.content_type) == "text/vnd.wap.wml" && !up.body.is_empty() {
        // the charset: the header's, else the XML declaration's, else `charset::decode`'s own rules
        let cs = charset::of_content_type(up.content_type).or_else(|| charset::of_xml_decl(up.body));
        let text = charset::decode(up.body, cs.as_deref());
        return match wml::parse(&text) {
            Some(deck) => Answer {
                status: up.status,
                content_type: String::from("application/vnd.wap.wmlc"),
                headers,
                body: xml::wbxml(&deck),
                what: String::from("as served, compiled"),
            },
            None => {
                let mut a = notice(
                    p,
                    502,
                    "Not compiled",
                    &["This page is not WML the gateway can compile."],
                    None,
                );
                a.what = String::from("as served: not WML, not compiled");
                a
            }
        };
    }
    Answer {
        status: up.status,
        content_type: String::from(up.content_type),
        headers,
        body: up.body.to_vec(),
        what: String::from("as served"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up<'a>(ct: &'a str, body: &'a [u8]) -> Upstream<'a> {
        Upstream {
            url: "http://wap.example/a",
            status: 200,
            content_type: ct,
            encoding: "",
            location: "",
            body,
        }
    }

    const HTTP_ACCEPT: &str = "text/vnd.wap.wml, application/vnd.wap.xhtml+xml, image/gif, image/vnd.wap.wbmp";
    const WSP_ACCEPT: &str = "application/vnd.wap.wmlc, image/gif, image/vnd.wap.wbmp";

    /// Everything but a deck for a WSP browser passes with the site's octets and type: HTML, a page past the limit, a
    /// PNG, a charset not read here, a type no phone shows.
    #[test]
    fn a_page_passes_as_the_site_served_it() {
        let a = Profile::of(false, HTTP_ACCEPT);
        let b = Profile::of(true, WSP_ACCEPT);
        let html = "<html><head><script>x()</script></head><body><p>Hi \u{1F44B} <a href=\"https://ex.org/\">x</a></p>";
        let big = alloc::vec![b'x'; 40_000];
        let png = b"\x89PNG\r\n\x1a\n not decoded, not looked at";
        for (ct, body) in [
            ("text/html; charset=Shift_JIS", html.as_bytes()),
            ("application/vnd.wap.xhtml+xml", &big[..]),
            ("image/png", &png[..]),
            ("application/zip", &b"PK\x03\x04"[..]),
            ("text/vnd.wap.wmlscript", &b"extern function f() { return 1; }"[..]),
            ("application/vnd.wap.wmlc", &[0x03u8, 0x04, 0x6A, 0x00][..]),
            ("", &b"no type at all"[..]),
        ] {
            for p in [&a, &b] {
                let got = as_served(&up(ct, body), p);
                assert_eq!(
                    (got.status, got.content_type.as_str(), &got.body[..], got.what.as_str()),
                    (200, ct, body, "as served"),
                    "{ct}"
                );
                assert!(got.headers.is_empty());
            }
        }
        // WML to an HTTP browser: its charset and declaration untouched
        let deck =
            b"<?xml version=\"1.0\" encoding=\"windows-1251\"?><wml><card><p>\xcf\xf0\xe8\xe2\xe5\xf2</p></card></wml>";
        let got = as_served(&up("text/vnd.wap.wml", deck), &a);
        assert_eq!(
            (got.content_type.as_str(), &got.body[..]),
            ("text/vnd.wap.wml", &deck[..])
        );
        // a status and a redirection are the site's too
        let mut u = up("text/html", b"gone");
        u.status = 404;
        assert_eq!(as_served(&u, &a).status, 404);
        u.status = 301;
        u.location = "https://ex.org/new#top";
        let r = as_served(&u, &b);
        assert_eq!(
            (r.status, r.headers),
            (
                301,
                alloc::vec![(String::from("Location"), String::from("https://ex.org/new#top"))]
            )
        );
    }

    /// A deck for a WSP browser is compiled, at any size, in the charset the site named (header, else XML
    /// declaration); one that is not WML gets a 502.
    #[test]
    fn a_deck_is_compiled_for_a_wsp_browser() {
        let b = Profile::of(true, WSP_ACCEPT);
        let deck = b"<?xml version=\"1.0\"?><wml><card title=\"T\"><p>Hi <a href=\"/x\">x</a></p></card></wml>";
        let got = as_served(&up("text/vnd.wap.wml; charset=utf-8", deck), &b);
        assert_eq!(
            (got.content_type.as_str(), got.what.as_str()),
            ("application/vnd.wap.wmlc", "as served, compiled")
        );
        assert_eq!(&got.body[..4], &[0x03, 0x04, 0x6A, 0x00], "WBXML 1.3, WML 1.1, UTF-8");
        // the adapted setting compiles it to the same octets
        assert_eq!(crate::for_phone(&up("text/vnd.wap.wml", deck), 0, &b).body, got.body);
        // the XML declaration's charset, when the header names none
        let cyr =
            b"<?xml version=\"1.0\" encoding=\"windows-1251\"?><wml><card><p>\xcf\xf0\xe8\xe2\xe5\xf2</p></card></wml>";
        let got = as_served(&up("text/vnd.wap.wml", cyr), &b);
        let hello = "Привет".as_bytes();
        assert!(got.body.windows(hello.len()).any(|w| w == hello), "{:02X?}", got.body);
        // past the browsers' limit: still compiled and passed
        let mut long = String::from("<wml><card><p>");
        for k in 0..2_000 {
            long.push_str(&alloc::format!("word{k} "));
        }
        long.push_str("</p></card></wml>");
        let got = as_served(&up("text/vnd.wap.wml", long.as_bytes()), &b);
        assert!(got.body.len() > crate::boundary::WMLC_DECK_MAX, "{}", got.body.len());
        assert_eq!(got.what, "as served, compiled");
        // not WML
        let got = as_served(&up("text/vnd.wap.wml", b"<html><body>no deck</body></html>"), &b);
        assert_eq!(
            (got.status, got.content_type.as_str()),
            (502, "application/vnd.wap.wmlc")
        );
        // a compressed deck is passed as served, with its `Content-Encoding`
        let mut u = up("text/vnd.wap.wml", b"\x1f\x8b\x08 not inflated");
        u.encoding = "gzip";
        let got = as_served(&u, &b);
        assert_eq!(
            (got.content_type.as_str(), got.headers),
            (
                "text/vnd.wap.wml",
                alloc::vec![(String::from("Content-Encoding"), String::from("gzip"))]
            )
        );
    }

    /// The adapted setting changes the same pages: it rebuilds HTML and refuses an unknown type.
    #[test]
    fn the_adapted_rules_would_have_changed_them() {
        let a = Profile::of(false, HTTP_ACCEPT);
        let html = b"<html><head><script>x()</script></head><body><p>one</p></body></html>";
        let adapted = crate::for_phone(&up("text/html", html), 0, &a);
        let served = as_served(&up("text/html", html), &a);
        assert_eq!(
            adapted.content_type, "application/vnd.wap.xhtml+xml",
            "rebuilt for the phone"
        );
        assert_eq!(
            (served.content_type.as_str(), &served.body[..]),
            ("text/html", &html[..])
        );
        let zip = crate::for_phone(&up("application/zip", b"PK"), 0, &a);
        assert_eq!(
            (zip.status, as_served(&up("application/zip", b"PK"), &a).status),
            (415, 200)
        );
    }
}
