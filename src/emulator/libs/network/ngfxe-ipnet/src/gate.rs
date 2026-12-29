// SPDX-License-Identifier: MPL-2.0

//! The operator's gateway: routes a request from [`crate::http`] or [`crate::wsp`] by its URL and answers in the
//! browser's markup ([`Markup::of`], from its `Accept`). The operator's hosts serve the sample, the MMSC, the Java
//! apps, the test pages (`/t/…`) and the site; any other host gets the "No internet" page, unless the internet port
//! ([`crate::inet`]) took the request first.
//!
//! **The content setting** ([`Content`], `--net content=`) applies to the internet's and the sample's pages. *Adapted*
//! (the default) runs the content rules (`for_phone`) and uses the gateway's cookie jar. *Served* passes the site's
//! octets and type (`as_served` only compiles a deck, for a WSP browser) and the phone's own cookies.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::net_options::Content;
use ngfxe_transcode::doc::{Block, Doc};
use ngfxe_transcode::render::{self, Nav};
use ngfxe_transcode::{Markup, Profile, Upstream, as_served, for_phone, url};

use crate::cookie::Jar;
use crate::{dns, probe, sample, site};

/// A request in text form, whether it came over HTTP or WSP.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Req {
    /// `GET`, `HEAD`, `POST`.
    pub method: String,
    /// The absolute URL (`http://host/path?query`).
    pub url: String,
    /// The headers as the browser sent them (WSP's decoded to text by [`crate::wsph`]).
    pub headers: Vec<(String, String)>,
    /// The body's content type (POST).
    pub content_type: String,
    /// The body.
    pub body: Vec<u8>,
}

impl Req {
    /// The first header named `name` (any case).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        crate::http::header(&self.headers, name)
    }
}

/// A response.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Resp {
    /// The status code.
    pub status: u16,
    /// The content type.
    pub content_type: String,
    /// Headers beyond the content type and length (`Set-Cookie`, `Location`).
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
    /// What the gateway did, for the trace (`page 1 of 3`); empty when served unchanged.
    pub what: String,
    /// Whether HTTP sends it in pieces, its length not named (`Resp::to`).
    pub in_pieces: bool,
}

impl Resp {
    /// This answer for a browser of profile `p`: a page goes in pieces to a browser of HTML that shows pictures,
    /// unless it asked in HTTP/1.0 (`old`), which knows no pieces.
    ///
    /// The length of a page would be the gateway's own word: the host hands it a page without saying whether its site
    /// named one. Told a length, the 9500's browser begins no picture before nine tenths of the page are there. It lays
    /// the page out at its first part all the same, and a picture not begun by then is never drawn \[C:fw: RA-2
    /// 05.22(07), `Oprmodel.dll` 0x50D2B3FC, 0x50D3F9A8, 0x50D24CB8; C:run\].
    #[must_use]
    pub(crate) fn to(mut self, p: &Profile, old: bool) -> Resp {
        let t = self
            .content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        self.in_pieces = !old && p.shows_html() && (t == "text/html" || t.ends_with("xhtml+xml"));
        self
    }

    /// `200` with `body` of `content_type`.
    #[must_use]
    pub fn ok(content_type: &str, body: Vec<u8>) -> Resp {
        Resp {
            status: 200,
            content_type: String::from(content_type),
            headers: Vec::new(),
            body,
            what: String::new(),
            in_pieces: false,
        }
    }

    /// `status` with the page `title` of `blocks` in the markup `m` ([`render::page`]).
    #[must_use]
    pub fn page(m: Markup, status: u16, title: &str, blocks: &[Block]) -> Resp {
        let (ct, body) = render::page(m, title, blocks, &Nav::default());
        Resp {
            status,
            ..Resp::ok(ct, body)
        }
    }

    /// The site's "no such page" in `m`.
    #[must_use]
    pub fn not_found(m: Markup) -> Resp {
        own(m, site::page("/404-not-found", b""))
    }
}

/// An operator page, given as its status and document, rendered in `m`.
fn own(m: Markup, (status, d): (u16, Doc)) -> Resp {
    Resp::page(m, status, &d.title, &d.blocks)
}

/// The reason phrase of `code` (RFC 9110 §15).
#[must_use]
pub fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        410 => "Gone",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

/// The status code and reason (`200 OK`), for the trace and the NET lines.
#[must_use]
pub fn status_text(code: u16) -> String {
    alloc::format!("{code} {}", reason(code))
}

/// Whether `host` is the operator's: a name in [`dns::ZONE`] (any case), the gateway's address, or empty.
#[must_use]
pub fn own_host(host: &[u8]) -> bool {
    host.is_empty() || host == crate::GATEWAY_TEXT.as_bytes() || matches!(dns::lookup(host), dns::Lookup::Found(_))
}

/// The URL's host (lower case, no port) and its path with the query (`/` when empty).
#[must_use]
pub fn split(u: &str) -> (String, String) {
    match url::parse(u) {
        Some(p) => {
            let mut path = String::from(if p.path.is_empty() { "/" } else { p.path });
            if let Some(q) = p.query {
                path.push('?');
                path.push_str(q);
            }
            (p.host(), path)
        }
        None => (String::new(), String::from(if u.starts_with('/') { u } else { "/" })),
    }
}

/// Whether `path` is one of the test pages (`/t`, `/t/…`, `/t?…`).
fn is_probe(path: &str) -> bool {
    path == "/t" || path.starts_with("/t/") || path.starts_with("/t?")
}

/// What the gateway needs besides the request.
pub struct Ctx<'a> {
    /// The network's name, shown on its pages.
    pub name: &'a [u8],
    /// The gateway's cookie jar for the phone (saved in `net.ip`).
    pub jar: &'a mut Jar,
    /// The content setting for pages that are not the operator's.
    pub content: Content,
    /// The largest body, in octets, the browser's session takes; `usize::MAX` over HTTP, which sets no limit.
    pub room: usize,
    /// The operator's MMSC, when the network has one.
    pub mms: Option<&'a mut crate::mms::Mmsc>,
    /// The operator's Sync service, when the network has one.
    pub sync: Option<&'a mut crate::sync::Sync>,
    /// The operator's picture server.
    pub pictures: &'a mut crate::pictures::Pictures,
    /// The Java apps offered over the air ([`crate::apps`]).
    pub apps: &'a crate::apps::Apps,
    /// The network has the streaming server ([`crate::stream`]): the home page links its clip.
    pub stream: bool,
}

/// The browser's `Accept` headers joined (a WSP browser sends one per type).
#[must_use]
pub fn accept_of(r: &Req) -> String {
    let mut a = String::new();
    for (k, v) in &r.headers {
        if k.eq_ignore_ascii_case("accept") {
            if !a.is_empty() {
                a.push_str(", ");
            }
            a.push_str(v);
        }
    }
    a
}

/// Answers a request for the [`sample`] with the content adapted for `profile`: the gateway's page parameter taken
/// off, cookies from the jar.
fn from_sample(r: &Req, profile: &Profile, ctx: &mut Ctx<'_>) -> Resp {
    if ctx.content == Content::Served {
        return from_sample_served(r, profile);
    }
    let (asked, page) = url::take_page(&r.url);
    let (_, path) = split(&asked);
    let cookie = ctx.jar.header(&asked);
    let up = sample::fetch(&r.method, &path, cookie.as_deref(), &r.body);
    for c in &up.set_cookies {
        ctx.jar.set(&asked, c);
    }
    let a = for_phone(
        &Upstream {
            url: &asked,
            status: up.status,
            content_type: &up.content_type,
            encoding: "",
            location: &up.location,
            body: &up.body,
        },
        page,
        profile,
    );
    Resp {
        status: a.status,
        content_type: a.content_type,
        headers: a.headers,
        body: if r.method == "HEAD" { Vec::new() } else { a.body },
        what: a.what,
        in_pieces: false,
    }
}

/// The phone's own `Cookie` headers in `r`, joined.
#[must_use]
pub fn own_cookie(r: &Req) -> Option<String> {
    let mut c = String::new();
    for (k, v) in &r.headers {
        if k.eq_ignore_ascii_case("cookie") && !v.is_empty() {
            if !c.is_empty() {
                c.push_str("; ");
            }
            c.push_str(v);
        }
    }
    (!c.is_empty()).then_some(c)
}

/// Answers a request for the sample with the content served: the URL as asked, the phone's own cookies both ways,
/// the answer through [`as_served`].
fn from_sample_served(r: &Req, profile: &Profile) -> Resp {
    let (_, path) = split(&r.url);
    let cookie = own_cookie(r);
    let up = sample::fetch(&r.method, &path, cookie.as_deref(), &r.body);
    let a = as_served(
        &Upstream {
            url: &r.url,
            status: up.status,
            content_type: &up.content_type,
            encoding: "",
            location: &up.location,
            body: &up.body,
        },
        profile,
    );
    let mut headers = a.headers;
    headers.extend(up.set_cookies.into_iter().map(|c| (String::from("Set-Cookie"), c)));
    Resp {
        status: a.status,
        content_type: a.content_type,
        headers,
        body: if r.method == "HEAD" { Vec::new() } else { a.body },
        what: a.what,
        in_pieces: false,
    }
}

/// Answers `r` in the browser's markup; `wsp` for a WSP browser ([`Profile::of`]). A CONNECT that comes here, by which
/// a browser asks for a tunnel to an `https://` site, is refused, for the operator's own hosts as for any other: the
/// relay took the ones it carries ([`crate::relay::tunnel`]), and a phone told `200` waits for a tunnel.
#[must_use]
pub fn handle(r: &Req, wsp: bool, ctx: &mut Ctx<'_>) -> Resp {
    let profile = Profile::of(wsp, &accept_of(r)).within(ctx.room);
    let m = profile.markup;
    let (host, path) = split(&r.url);
    if r.method == "CONNECT" {
        return own(m, site::no_internet(&host, &path));
    }
    if host == sample::HOST {
        return from_sample(r, &profile, ctx);
    }
    if host == crate::mms::HOST
        && let Some(mmsc) = ctx.mms.as_deref_mut()
    {
        return mmsc.serve(r);
    }
    if host == crate::sync::HOST
        && let Some(sync) = ctx.sync.as_deref_mut()
    {
        return sync.serve(r);
    }
    if host == crate::pictures::HOST {
        return ctx.pictures.serve(r);
    }
    if host == crate::apps::HOST {
        return ctx.apps.serve(r).unwrap_or_else(|| Resp::not_found(m));
    }
    if own_host(host.as_bytes()) {
        if is_probe(&path) {
            return probe::serve(r, m, &path);
        }
        // the home page lists what the network offers
        if site::is_home(&path) {
            return own(m, (200, site::home(ctx.name, &ctx.apps.links(), ctx.stream)));
        }
        return own(m, site::page(&path, ctx.name));
    }
    own(m, site::no_internet(&host, &path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Ctx<'static> {
        Ctx {
            name: b"Net",
            jar: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            content: Content::Adapted,
            room: usize::MAX,
            mms: None,
            sync: None,
            pictures: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            apps: &crate::apps::NONE,
            stream: false,
        }
    }

    fn get(url: &str, accept: &str) -> Req {
        Req {
            method: String::from("GET"),
            url: String::from(url),
            headers: alloc::vec![(String::from("Accept"), String::from(accept))],
            ..Req::default()
        }
    }

    const A: &str = "text/vnd.wap.wml, application/vnd.wap.xhtml+xml, application/xhtml+xml, image/gif, image/jpeg, \
                     image/png, text/html";
    const B: &str = "application/vnd.wap.wmlc";

    #[test]
    fn the_sample_of_the_web_through_the_content_rules() {
        let mut jar = Jar::default();
        let mut ctx = Ctx {
            name: b"Net",
            jar: &mut jar,
            content: Content::Adapted,
            room: usize::MAX,
            mms: None,
            sync: None,
            pictures: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            apps: &crate::apps::NONE,
            stream: false,
        };
        // the front page: several pages for either browser, each under the budget
        for (wsp, accept, ct) in [
            (true, B, "application/vnd.wap.wmlc"),
            (false, A, "application/vnd.wap.xhtml+xml"),
        ] {
            let r = handle(&get("http://sample.operator/", accept), wsp, &mut ctx);
            assert_eq!((r.status, r.content_type.as_str()), (200, ct));
            assert!(
                r.what.starts_with("page 1 of ") && !r.what.ends_with(" 1"),
                "{} {}",
                r.what,
                r.body.len()
            );
            assert!(r.body.len() <= ngfxe_transcode::PAGE_BUDGET);
            let text = String::from_utf8_lossy(&r.body);
            assert!(
                text.contains("sample.operator/photo.jpg") && !text.contains("tracker.example"),
                "{text}"
            );
            let r2 = handle(&get("http://sample.operator/?ngfxe-page=1", accept), wsp, &mut ctx);
            assert!(r2.what.starts_with("page 2 of "), "{}", r2.what);
        }
        // the photo scaled for the screen; the PNG badge becomes a GIF
        let p = handle(&get("http://sample.operator/photo.jpg", A), false, &mut ctx);
        assert_eq!(
            (p.content_type.as_str(), p.what.as_str()),
            ("image/jpeg", "picture 120x68 image/jpeg")
        );
        let b = handle(&get("http://sample.operator/badge.png", A), false, &mut ctx);
        assert_eq!(b.content_type, "image/gif");
        // the jar: the story's cookie comes back
        let s1 = handle(&get("http://sample.operator/story", B), true, &mut ctx);
        assert!(String::from_utf8_lossy(&s1.body).contains("1 time."));
        let s2 = handle(&get("http://sample.operator/story", B), true, &mut ctx);
        assert!(String::from_utf8_lossy(&s2.body).contains("2 times."));
        assert!(
            s2.headers.is_empty(),
            "the phone gets no Set-Cookie: the gateway keeps them"
        );
        // a POST's fields reach the site
        let mut post = get("http://sample.operator/comment", B);
        post.method = String::from("POST");
        post.content_type = String::from("application/x-www-form-urlencoded");
        post.body = Vec::from(&b"name=Ann&text=Hello&story=1"[..]);
        let c = handle(&post, true, &mut ctx);
        let t = String::from_utf8_lossy(&c.body);
        assert!(t.contains("Ann") && t.contains("Hello"), "{t}");
        // WML: passed to the HTTP browser, compiled for the WSP one
        let d = handle(&get("http://sample.operator/deck.wml", A), false, &mut ctx);
        assert_eq!(
            (d.content_type.as_str(), d.what.as_str()),
            ("text/vnd.wap.wml; charset=utf-8", "passed")
        );
        let d = handle(&get("http://sample.operator/deck.wml", B), true, &mut ctx);
        assert_eq!(
            (d.content_type.as_str(), d.what.as_str()),
            ("application/vnd.wap.wmlc", "compiled")
        );
    }

    /// With the content served, the sample's pages reach the phone unchanged, cookies are the phone's, only a WSP
    /// browser gets a compiled deck, and the operator's pages are as with the content adapted.
    #[test]
    fn the_sample_of_the_web_as_served() {
        let mut jar = Jar::default();
        let mut ctx = Ctx {
            name: b"Net",
            jar: &mut jar,
            content: Content::Served,
            room: usize::MAX,
            mms: None,
            sync: None,
            pictures: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            apps: &crate::apps::NONE,
            stream: false,
        };
        let front = sample::fetch("GET", "/", None, b"");
        for (wsp, accept) in [(true, B), (false, A)] {
            let r = handle(&get("http://sample.operator/", accept), wsp, &mut ctx);
            assert_eq!(
                (r.status, r.content_type.as_str(), r.what.as_str()),
                (200, "text/html; charset=utf-8", "as served")
            );
            assert_eq!(
                r.body, front.body,
                "the site's own octets: its scripts, its tracker, its whole length"
            );
            assert!(r.body.len() > ngfxe_transcode::PAGE_BUDGET, "no page of it cut off");
            // the gateway's page parameter stays in the URL
            let r2 = handle(&get("http://sample.operator/?ngfxe-page=1", accept), wsp, &mut ctx);
            assert_eq!(r2.body, front.body);
        }
        let photo = sample::fetch("GET", "/photo.jpg", None, b"");
        let p = handle(&get("http://sample.operator/photo.jpg", A), false, &mut ctx);
        assert_eq!(
            (p.content_type.as_str(), &p.body, p.what.as_str()),
            ("image/jpeg", &photo.body, "as served")
        );
        let b = handle(&get("http://sample.operator/badge.png", B), true, &mut ctx);
        assert_eq!(b.content_type, "image/png", "not made a GIF");
        // Set-Cookie reaches the phone, its Cookie the site
        let s1 = handle(&get("http://sample.operator/story", A), false, &mut ctx);
        let set: Vec<&str> = s1
            .headers
            .iter()
            .filter(|(k, _)| k == "Set-Cookie")
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(set.len(), 1, "{:?}", s1.headers);
        assert!(String::from_utf8_lossy(&s1.body).contains("1 time."));
        let mut again = get("http://sample.operator/story", A);
        let pair = set[0].split(';').next().unwrap();
        again.headers.push((String::from("Cookie"), String::from(pair)));
        let s2 = handle(&again, false, &mut ctx);
        assert!(String::from_utf8_lossy(&s2.body).contains("2 times."));
        // a deck: as served to the HTTP browser, compiled for the WSP one
        let deck = sample::fetch("GET", "/deck.wml", None, b"");
        let d = handle(&get("http://sample.operator/deck.wml", A), false, &mut ctx);
        assert_eq!(
            (d.content_type.as_str(), &d.body, d.what.as_str()),
            ("text/vnd.wap.wml; charset=utf-8", &deck.body, "as served")
        );
        let d = handle(&get("http://sample.operator/deck.wml", B), true, &mut ctx);
        assert_eq!(
            (d.content_type.as_str(), d.what.as_str()),
            ("application/vnd.wap.wmlc", "as served, compiled")
        );
        // the operator's pages do not depend on the setting
        let own = handle(&get("http://home.operator/", B), true, &mut ctx);
        let mut adapted = Ctx {
            name: b"Net",
            jar: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            content: Content::Adapted,
            room: usize::MAX,
            mms: None,
            sync: None,
            pictures: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            apps: &crate::apps::NONE,
            stream: false,
        };
        assert_eq!(own, handle(&get("http://home.operator/", B), true, &mut adapted));
        assert!(jar.cookies.is_empty(), "the gateway's jar is not used");
    }

    /// The operator's pages use the markup the content rules choose for the same `Accept`, and render as expected.
    #[test]
    fn the_operators_pages_are_the_page_renderers() {
        for (wsp, accept, ct) in [
            (true, B, "application/vnd.wap.wmlc"),
            (false, A, "application/vnd.wap.xhtml+xml"),
            (false, "", "application/vnd.wap.xhtml+xml"),
            (false, "text/html, text/vnd.wap.wml", "text/vnd.wap.wml"),
            (false, "text/html, */*", "text/html; charset=utf-8"),
            (false, "image/gif", "application/xhtml+xml"),
        ] {
            let about = handle(&get("http://home.operator/about", accept), wsp, &mut ctx());
            let (status, d) = site::page("/about", b"Net");
            let want = render::page(Markup::of(wsp, accept), &d.title, &d.blocks, &Nav::default());
            assert_eq!(
                (about.status, about.content_type.as_str(), &about.body[..]),
                (status, ct, &want.1[..]),
                "{accept:?}"
            );
            let sample = handle(&get("http://sample.operator/", accept), wsp, &mut ctx());
            assert_eq!(sample.content_type, ct, "the content rules' markup for {accept:?}");
        }
        // the compiled "no such page": a card `c` and its title, a paragraph, a link
        let nf = handle(&get("http://home.operator/nope", B), true, &mut ctx());
        let mut want = alloc::vec![0x03, 0x04, 0x6A, 0x00, 0x7F, 0xE7, 0x55, 0x03, b'c', 0x00, 0x36, 0x03];
        want.extend_from_slice(b"Not found\0\x01\x60\x03There is no such page here.\0\x01");
        want.extend_from_slice(b"\x60\xDC\x4A\x03/\0\x01\x03Home\0\x01\x01\x01\x01");
        assert_eq!((nf.status, nf.body), (404, want));
        // a link to an http:// address: WML's `http://` token, then the rest
        let about = handle(&get("http://home.operator/about", B), true, &mut ctx());
        let link = [&[0xDC, 0x4B, 0x03][..], b"sample.operator/\0"].concat();
        assert!(about.body.windows(link.len()).any(|w| w == link), "{:02X?}", about.body);
        // XHTML-MP and WML as text
        let x = handle(&get("http://home.operator/", A), false, &mut ctx());
        let x = String::from_utf8(x.body).unwrap();
        let head = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Net</title></head><body>\n<p>Net</p>\n";
        let end = "<p><a href=\"/about\">About this network</a></p>\n</body></html>\n";
        assert!(x.contains(head) && x.ends_with(end), "{x}");
        let w = handle(&get("http://home.operator/", "text/vnd.wap.wml"), false, &mut ctx());
        let w = String::from_utf8(w.body).unwrap();
        assert!(
            w.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE wml")
                && w.ends_with(
                    "<wml><card id=\"c\" title=\"Net\"><p>Net</p><p>Welcome. This page comes from your \
                                operator&#39;s own network, inside the emulator.</p><p><a href=\"/about\">About this \
                                network</a></p></card></wml>\n"
                ),
            "{w}"
        );
    }

    #[test]
    fn urls_route() {
        assert_eq!(
            split("http://Home.Operator:80/a?b"),
            (String::from("home.operator"), String::from("/a?b"))
        );
        assert!(own_host(b"home.operator") && own_host(b"10.64.0.1") && !own_host(b"example.org"));
        let [a, b, c, d] = crate::GATEWAY;
        assert_eq!(
            crate::GATEWAY_TEXT,
            alloc::format!("{a}.{b}.{c}.{d}"),
            "the gateway's address, once as text"
        );
        assert_eq!(
            crate::GATEWAY[..2],
            crate::NET,
            "the gateway is in the operator's network"
        );
        let r = Req {
            method: String::from("GET"),
            url: String::from("http://example.org/"),
            ..Req::default()
        };
        assert_eq!(handle(&r, true, &mut ctx()).status, 502);
        let r = Req {
            url: String::from("http://10.64.0.1/"),
            ..r
        };
        let a = handle(&r, true, &mut ctx());
        assert_eq!((a.status, a.content_type.as_str()), (200, "application/vnd.wap.wmlc"));
        let r = Req {
            url: String::from("http://home.operator/t"),
            ..r
        };
        assert_eq!(handle(&r, false, &mut ctx()).status, 200);
    }
}
