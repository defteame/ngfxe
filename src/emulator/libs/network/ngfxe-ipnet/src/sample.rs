// SPDX-License-Identifier: MPL-2.0

//! The operator's sample of the modern web (`sample.operator`): a canned site inside the machine, written like modern
//! ones (HTML5, scripts, style sheets, trackers, lazy pictures, forms, cookies), to show the content rules
//! ([`ngfxe_transcode::for_phone`]) with no host and no network. The pictures are drawn in code.
//!
//! | Path | What |
//! |---|---|
//! | `/` | a news front page: script-built menu, then the top story's link and a lazy picture, a long article (several phone pages), comments, list, table, search form (GET) |
//! | `/story` | a filled-in comment form (POST), then the cookie's count of visits |
//! | `/search?q=…` | the words searched |
//! | `/comment` (POST) | the name and text sent |
//! | `/photo.jpg` | a 640 × 360 JPEG |
//! | `/badge.png` | a 48 × 48 PNG with transparency, on no page (keeps tests quick) |
//! | `/deck.wml` | a WML deck |
//! | `/notes.txt` | plain text |
//!
//! It keeps no state; it knows a visitor only by the cookie sent back.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_transcode::image::{self, Image};
use ngfxe_transcode::url;

/// The sample's host.
pub const HOST: &str = "sample.operator";

/// The sample's response, shaped like an upstream server's.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Reply {
    /// The status.
    pub status: u16,
    /// The content type.
    pub content_type: String,
    /// `Set-Cookie` values.
    pub set_cookies: Vec<String>,
    /// A redirection's target.
    pub location: String,
    /// The body.
    pub body: Vec<u8>,
}

fn html(body: String) -> Reply {
    Reply {
        status: 200,
        content_type: String::from("text/html; charset=utf-8"),
        body: body.into_bytes(),
        ..Reply::default()
    }
}

/// A modern page frame (head, scripts, tracker, header, footer) around `main`.
fn frame(title: &str, main: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title} | The Sample Times</title>\
         <link rel=\"stylesheet\" href=\"/assets/site.css\"><link rel=\"preload\" as=\"font\" href=\"/f.woff2\">\
         <style>body{{font-family:system-ui}} .hidden{{display:none}} nav ul{{display:flex}}</style>\
         <script async src=\"https://tracker.example/t.js\"></script>\
         <script>window.dataLayer=window.dataLayer||[];function g(){{dataLayer.push(arguments)}}\
         document.addEventListener('DOMContentLoaded',()=>{{document.body.classList.add('js')}});</script>\
         </head><body>\
         <a class=\"skip\" href=\"#main\">Skip to content</a>\
         <header class=\"top\"><div class=\"logo\"><a href=\"/\"><span class=\"mark\"></span>The Sample Times</a>\
         </div>\
         <button class=\"menu-toggle\" aria-expanded=\"false\" onclick=\"toggle()\">Menu</button>\
         <nav aria-label=\"Sections\"><ul><li><a href=\"/\">Front page</a></li><li><a href=\"/story\">Story</a></li>\
         <li><a href=\"https://{HOST}/notes.txt\">Notes</a></li><li><a href=\"/deck.wml\">WML deck</a></li></ul></nav>\
         <div class=\"cookie-banner\" hidden>We use cookies. <button>Accept all</button></div></header>\
         <main id=\"main\">{main}</main>\
         <footer><p>&copy; 2026 The Sample Times &middot; <a href=\"/about\">About</a> &middot; \
         <a href=\"javascript:openPrivacy()\">Privacy settings</a></p>\
         <img src=\"https://tracker.example/pixel.gif?p=1\" width=\"1\" height=\"1\" alt=\"\"></footer>\
         <script src=\"/assets/app.js\" defer></script><noscript>Some parts of this site need scripts.</noscript>\
         </body></html>\n"
    )
}

/// The article's paragraphs, long enough to take several phone pages.
const ARTICLE: [&str; 23] = [
    "The old handsets are back on the network. In a lab that keeps a dozen phones from 2003 in a drawer, an \
     emulator now runs their own firmware, and the phones ask a gateway for pages as they did when GPRS was new.",
    "The gateway reads today's pages for them. It drops the scripts, the style sheets and the trackers, keeps the \
     text, the links, the pictures and the forms, and cuts a long page into pieces a small browser can take.",
    "A picture ten times wider than the phone's screen arrives a hundred and twenty pixels wide, in a format the \
     phone draws, and small enough to come over a slow link in a few seconds.",
    "Links come back through the gateway: an address that starts with https is written with http for the phone, \
     and the gateway goes back to the secure address when it fetches the page again.",
    "Forms work too. A search box sends its words as the page asked, and a comment form posts its fields; the \
     gateway passes the answer back in whatever form the phone reads.",
    "The phones differ. One family speaks HTTP through a proxy and reads XHTML Mobile Profile; the other speaks \
     WSP to a WAP gateway and reads WML compiled to a binary form. The gateway answers each in its own language.",
    "Their limits were measured, not guessed: how large a page each takes before it gives up, which picture formats \
     it draws, how wide its screen really is once the scroll bar takes its share.",
    "Cookies stay with the gateway. The phones' browsers keep few or none, so the gateway remembers what each \
     site set and sends it back the next time the phone asks that site for a page.",
    "Nothing here reaches the real internet: this page, its picture and its forms are the operator's own sample, \
     so the same run always shows the same screens.",
    "What today's sites send is mostly not for reading. A front page of a few kilobytes of words comes wrapped in \
     hundreds of kilobytes of scripts, style sheets, fonts, advertising frames and measuring pixels.",
    "None of that means anything to a browser from 2003, which cannot run the scripts and would run out of memory \
     long before it had read the style sheets. The gateway leaves it all behind.",
    "Menus built by scripts become the plain links they were made of. Pictures that load only when scrolled into \
     view are found by the address they would have loaded, and fetched like any other picture.",
    "Hidden panels stay hidden: cookie banners, pop-up dialogs and the text meant only for screen readers do not \
     crowd the small screen.",
    "Tables become lines of text with their cells side by side, and lists keep their bullets or their numbers, so \
     the order of things survives even where the layout cannot.",
    "At the end of every piece of a long page are the links to the pieces before and after it, and the page's own \
     links take the phone wherever the page pointed, through the gateway again.",
    "Some things do not survive the trip. A page that is nothing but a script, drawing its words only after it has \
     run, arrives as an empty page with a note that it needs scripts.",
    "Videos, maps and games have nothing a phone of that age could show, and the gateway says so rather than \
     sending a file the phone would refuse.",
    "Logging in works where the site uses a plain form and a cookie. Where it wants a script to prove the visitor \
     is a person, the phone cannot answer, and the page says as much.",
    "Speed is the other limit. A GPRS phone of 2003 took about a kilobyte a second on a quiet cell, so a page of \
     five kilobytes and two small pictures is a matter of ten seconds or so.",
    "That is why the gateway cuts pages at five kilobytes and pictures at twelve: well under what the browsers \
     could take, and short enough that the wait feels like browsing rather than downloading.",
    "The phones themselves never know any of this happened. To them the gateway is the operator's, the pages are \
     WAP pages, and the internet is exactly as small as it was when they were new.",
    "Anyone can try it: the emulator's option sends the operator's settings to the phone, the phone saves them, \
     and the browser opens the operator's home page. From there, the sample, and then the web.",
    "If a page looks wrong, the gateway's log says what it did with it: which parts it kept, how many pieces it \
     cut, which pictures it scaled and to what size.",
];

fn front() -> Reply {
    let mut main = String::from(
        "<article><p class=\"kicker\"><a href=\"https://sample.operator/story\">Top story: have your say</a></p>\
         <figure class=\"hero\"><img class=\"lazy\" src=\"data:image/gif;base64,R0lGODlhAQABAAAAACw=\" \
         data-src=\"/photo.jpg\" alt=\"A drawer of phones\" loading=\"lazy\"></figure>\
         <h1>Old phones, new pages</h1><p class=\"byline\">By <b>A. Writer</b> &middot; 30 September 2026</p>",
    );
    for (k, p) in ARTICLE.iter().enumerate() {
        if k == 3 {
            main.push_str("<h2>How it works</h2>");
        }
        if k == 9 {
            main.push_str("<h2>What the sites send</h2>");
        }
        if k == 15 {
            main.push_str("<h2>What does not work</h2>");
        }
        main.push_str("<p>");
        main.push_str(p);
        main.push_str("</p>");
    }
    main.push_str(
        "<h2>What the phones take</h2><ul><li>XHTML Mobile Profile</li><li>WML, compiled</li>\
         <li>GIF, JPEG and WBMP pictures</li></ul><table class=\"data\"><thead><tr><th>Family</th><th>Browser</th>\
         </tr></thead><tbody><tr><td>A</td><td>HTTP proxy</td></tr><tr><td>B</td><td>WSP gateway</td></tr></tbody>\
         </table><p>Read <a href=\"https://sample.operator/story\">the story</a>.</p></article>\
         <section class=\"comments\"><h2>Comments (8)</h2><ol>\
         <li><b>Mika</b>: I still have mine in a box. The battery is the only thing that died.</li>\
         <li><b>Jo</b>: The first time I used GPRS on a phone like that the page took half a minute, and I \
         thought it was magic.</li>\
         <li><b>Sam</b>: Does the gateway keep my password? <i>Reply:</i> it keeps cookies, not what you type.</li>\
         <li><b>Ana</b>: The pictures look better than I remember, which is probably the scaling.</li>\
         <li><b>Lee</b>: Twelve bit colour was a big deal at the time.</li>\
         <li><b>Kai</b>: I would like to see a real search engine on it. Some of them still have a light page.</li>\
         <li><b>Ola</b>: The keypad is what I miss. Typing a web address on it is another story.</li>\
         <li><b>Ren</b>: Remember when every operator had its own portal on the home page?</li>\
         </ol><p><a href=\"/story\">Add a comment</a></p></section>\
         <aside><h2>Search</h2><form action=\"/search\" method=\"get\" role=\"search\"><label for=\"q\">Words:</label>\
         <input type=\"search\" id=\"q\" name=\"q\" value=\"phones\"><input type=\"hidden\" name=\"src\" value=\"front\">\
         <button type=\"submit\">Search</button></form></aside>",
    );
    html(frame("Front page", &main))
}

fn story(cookie: Option<&str>) -> Reply {
    let visits = cookie
        .and_then(|c| c.split(';').find_map(|kv| kv.trim().strip_prefix("visits=")))
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
        + 1;
    let main = format!(
        "<h1>The story</h1><form method=\"post\" action=\"/comment\"><p><label>Name <input name=\"name\" \
         value=\"Ann\"></label></p><p><label>Comment <textarea name=\"text\">It works.</textarea></label></p>\
         <p><label><input type=\"checkbox\" name=\"notify\" value=\"yes\"> Tell me about replies</label></p>\
         <input type=\"hidden\" name=\"story\" value=\"1\"><input type=\"submit\" value=\"Post\"></form>\
         <p>You have opened this story {visits} time{}.</p><p><a href=\"/\">Front page</a></p>",
        if visits == 1 { "" } else { "s" }
    );
    let mut r = html(frame("The story", &main));
    r.set_cookies
        .push(format!("visits={visits}; Path=/; Max-Age=31536000; SameSite=Lax"));
    r
}

fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
    o
}

/// The sample photo, drawn at `w` × `h`: sky, sea, sun and jetty.
fn photo(w: u32, h: u32) -> Image {
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let horizon = h * 11 / 20;
            let mut p = if y < horizon {
                let t = y * 255 / horizon;
                [(90 + t / 3) as u8, (140 + t / 3) as u8, (230 - t / 5) as u8]
            } else {
                let t = (y - horizon) * 255 / (h - horizon);
                [(20 + t / 6) as u8, (70 + t / 5) as u8, (120 - t / 4) as u8]
            };
            let (dx, dy) = (x as i64 - i64::from(w * 3 / 4), y as i64 - i64::from(h / 4));
            if dx * dx + dy * dy < i64::from(h * h / 64) {
                p = [255, 220, 90];
            }
            if y > h * 3 / 5 && y < h * 3 / 5 + h / 30 && x < w / 2 {
                p = [110, 80, 50];
            }
            if y >= h * 3 / 5 && x % (w / 8) < w / 80 && x < w / 2 {
                p = [90, 60, 40];
            }
            img.px[(y * w + x) as usize] = [p[0], p[1], p[2], 255];
        }
    }
    img
}

/// The sample's badge: a round mark on a transparent ground.
fn badge() -> Vec<u8> {
    let n = 48u32;
    let mut img = Image::new(n, n);
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as i64 - 24, y as i64 - 24);
            let d = dx * dx + dy * dy;
            if d < 22 * 22 {
                img.px[(y * n + x) as usize] = if d < 14 * 14 {
                    [255, 255, 255, 255]
                } else {
                    [200, 30, 40, 255]
                };
            }
        }
    }
    let (idx, pal, t) = image::quantize(&img, 16);
    image::png::encode(n, n, &idx, &pal, t)
}

/// The sample's response to `method` on `path_and_query`; `cookie` is the `Cookie` header sent (the jar's, or the
/// phone's with the content served).
#[must_use]
pub fn fetch(method: &str, path_and_query: &str, cookie: Option<&str>, body: &[u8]) -> Reply {
    let (path, query) = path_and_query.split_once('?').unwrap_or((path_and_query, ""));
    match (method, path) {
        ("GET" | "HEAD", "/" | "/index.html") => front(),
        ("GET" | "HEAD", "/story") => story(cookie),
        ("GET" | "HEAD", "/search") => {
            let words = url::form_pairs(query)
                .into_iter()
                .find(|(k, _)| k == "q")
                .map(|(_, v)| v)
                .unwrap_or_default();
            let main = format!(
                "<h1>Search</h1><p>You searched for <b>{}</b>.</p><ol><li><a href=\"/\">Old phones, new pages</a>\
                 </li><li><a href=\"/story\">The story</a></li></ol>",
                escape(&words)
            );
            html(frame("Search", &main))
        }
        ("POST", "/comment") => {
            let fields = url::form_pairs(&String::from_utf8_lossy(body));
            let get = |k: &str| {
                fields
                    .iter()
                    .find(|(n, _)| n == k)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default()
            };
            let main = format!(
                "<h1>Thank you</h1><p>Comment from <b>{}</b>:</p><blockquote>{}</blockquote><p>Replies: {}.</p>\
                 <p><a href=\"/story\">Back to the story</a></p>",
                escape(&get("name")),
                escape(&get("text")),
                if get("notify").is_empty() { "no" } else { "yes" }
            );
            html(frame("Comment", &main))
        }
        ("GET" | "HEAD", "/photo.jpg") => Reply {
            status: 200,
            content_type: String::from("image/jpeg"),
            body: image::jpeg::encode(&photo(640, 360), 80),
            ..Reply::default()
        },
        ("GET" | "HEAD", "/badge.png") => Reply {
            status: 200,
            content_type: String::from("image/png"),
            body: badge(),
            ..Reply::default()
        },
        ("GET" | "HEAD", "/deck.wml") => Reply {
            status: 200,
            content_type: String::from("text/vnd.wap.wml; charset=utf-8"),
            body: Vec::from(
                &b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE wml PUBLIC \"-//WAPFORUM//DTD WML 1.1//EN\" \
                   \"http://www.wapforum.org/DTD/wml_1.1.xml\">\n<wml>\n<card id=\"main\" title=\"WML deck\">\n\
                   <p>A deck written in WML, as WAP sites were.</p>\n<p><a href=\"#two\">Second card</a></p>\n\
                   <p><a href=\"/\">Front page</a></p>\n</card>\n<card id=\"two\" title=\"Card two\">\n\
                   <p>The second card of the same deck.</p>\n<p><a href=\"#main\">Back</a></p>\n</card>\n</wml>\n"[..],
            ),
            ..Reply::default()
        },
        ("GET" | "HEAD", "/notes.txt") => Reply {
            status: 200,
            content_type: String::from("text/plain; charset=utf-8"),
            body: Vec::from(
                &b"Notes on the sample\n\nThis is plain text.\nThe gateway shows it as paragraphs.\n\nThe end.\n"[..],
            ),
            ..Reply::default()
        },
        ("GET" | "HEAD", "/old") => Reply {
            status: 301,
            content_type: String::from("text/html"),
            location: String::from("https://sample.operator/story"),
            ..Reply::default()
        },
        _ => {
            let mut r = html(frame("Not found", "<h1>Not found</h1><p>There is no such page.</p>"));
            r.status = 404;
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_answers_as_a_site_does() {
        let f = fetch("GET", "/", None, b"");
        assert_eq!((f.status, f.content_type.as_str()), (200, "text/html; charset=utf-8"));
        assert!(f.body.len() > 5_000);
        let s = fetch("GET", "/story", Some("visits=2"), b"");
        assert!(String::from_utf8_lossy(&s.body).contains("3 times"));
        assert_eq!(s.set_cookies[0].split(';').next(), Some("visits=3"));
        let c = fetch("POST", "/comment", None, b"name=Ann&text=Hi+there&notify=yes");
        let t = String::from_utf8_lossy(&c.body);
        assert!(t.contains("<b>Ann</b>") && t.contains("Hi there") && t.contains("Replies: yes"));
        let p = fetch("GET", "/photo.jpg", None, b"");
        assert_eq!(image::sniff(&p.body).map(|s| (s.1, s.2)), Some((640, 360)));
        assert_eq!(fetch("GET", "/nope", None, b"").status, 404);
    }
}
