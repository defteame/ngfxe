// SPDX-License-Identifier: MPL-2.0

//! The operator's built-in site at `home.operator`. Each page is a [`Doc`] that the gateway renders in the browser's
//! markup ([`crate::gate::Resp::page`]: XHTML Mobile Profile or WML 1.1 as text over HTTP, compiled WML over WSP). The
//! pages show the network's name (the cell's long name).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_transcode::doc::{Block, Doc, Inline};

/// A paragraph of text.
fn text(t: &str) -> Block {
    Block::Para(alloc::vec![Inline::Text(String::from(t))])
}

/// A paragraph holding one link.
fn link(href: &str, t: &str) -> Block {
    Block::Para(alloc::vec![Inline::Link(String::from(href), String::from(t))])
}

/// The network's name for its pages: `name` as UTF-8, an invalid sequence (a name cut inside a character) as U+FFFD.
fn named(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}

/// The home page's welcome.
const WELCOME: &str = "Welcome. This page comes from your operator's own network, inside the emulator.";

/// The words of the home page's link to the streaming server's clip ([`crate::stream`]).
pub const STREAM_LINK: &str = "Streaming test";

/// The home page's link to *About*.
fn about() -> Block {
    link("/about", "About this network")
}

/// Whether `path` (its query aside) is the home page's.
#[must_use]
pub fn is_home(path: &str) -> bool {
    matches!(path.split('?').next().unwrap_or("/"), "/" | "/index.html" | "/home")
}

/// The home page: a link to each Java app offered over the air (`links`: title and URL, [`crate::apps`]), and one to the
/// streaming server's clip where the network has the server (`stream`).
#[must_use]
pub fn home(name: &[u8], links: &[(String, String)], stream: bool) -> Doc {
    let name = named(name);
    let mut blocks = alloc::vec![text(&name), text(WELCOME)];
    if !links.is_empty() {
        blocks.push(text("Applications offered over the air:"));
        blocks.extend(links.iter().map(|(title, url)| link(url, title)));
    }
    if stream {
        blocks.push(link(crate::stream::ADDRESS, STREAM_LINK));
    }
    blocks.push(about());
    Doc { title: name, blocks }
}

/// The operator's page at `path` for the network `name`, with status 200 or 404; its home page the plain one ([`home`]).
#[must_use]
pub fn page(path: &str, name: &[u8]) -> (u16, Doc) {
    if is_home(path) {
        return (200, home(name, &[], false));
    }
    let (status, title, blocks): (u16, &str, Vec<Block>) = match path.split('?').next().unwrap_or("/") {
        "/about" => (
            200,
            "About",
            alloc::vec![
                text("GPRS, with the operator's DNS and web gateway at 10.64.0.1."),
                link("http://sample.operator/", "Sample of the web"),
                link("/t", "Browser tests"),
                link("/", "Home"),
            ],
        ),
        _ => (
            404,
            "Not found",
            alloc::vec![text("There is no such page here."), link("/", "Home")],
        ),
    };
    (
        status,
        Doc {
            title: String::from(title),
            blocks,
        },
    )
}

/// The 502 page for an internet URL when the network has no internet port ([`crate::inet`]).
#[must_use]
pub fn no_internet(host: &str, path: &str) -> (u16, Doc) {
    (
        502,
        Doc {
            title: String::from("No internet"),
            blocks: alloc::vec![
                text("This network is not connected to the internet."),
                text(&format!("http://{host}{path}")),
                link("http://home.operator/", "Home"),
            ],
        },
    )
}

#[cfg(test)]
mod tests {
    use ngfxe_transcode::Markup;
    use ngfxe_transcode::render::{self, Nav};

    use super::*;

    /// Page `d` rendered in `m`, as text.
    fn written(m: Markup, d: &Doc) -> String {
        String::from_utf8(render::page(m, &d.title, &d.blocks, &Nav::default()).1).unwrap()
    }

    #[test]
    fn the_home_page_names_the_network() {
        let (status, d) = page("/?x=1", b"Test <Net>");
        assert_eq!((status, d.title.as_str()), (200, "Test <Net>"));
        let s = written(Markup::XhtmlMp, &d);
        assert!(
            s.contains("<title>Test &lt;Net&gt;</title>") && s.contains("href=\"/about\""),
            "{s}"
        );
        assert_eq!(page("/nope", b"x").0, 404);
        let w = written(Markup::Wml, &page("/about", b"x").1);
        assert!(
            w.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE wml"),
            "{w}"
        );
        let (status, d) = no_internet("example.org", "/a?b");
        assert_eq!(status, 502);
        assert_eq!(d.blocks[1], text("http://example.org/a?b"));
        // a name cut inside a character: the character is U+FFFD
        assert_eq!(page("/", b"Net \xC3").1.title, "Net \u{FFFD}");
    }

    /// The home page lists offered suites between the welcome and *About*.
    #[test]
    fn the_home_page_lists_the_suites() {
        let links = [(String::from("Game"), String::from("http://apps.operator/g.jad"))];
        let d = home(b"Net", &links, false);
        assert_eq!(d.blocks[3], link("http://apps.operator/g.jad", "Game"));
        let plain = home(b"Net", &[], false);
        assert_eq!(
            plain.blocks,
            [text("Net"), text(WELCOME), link("/about", "About this network")]
        );
        assert_eq!(plain, page("/home", b"Net").1);
    }

    /// The streaming server's clip is the last link before *About*, its address written whole in either markup.
    #[test]
    fn the_home_page_links_the_stream() {
        let links = [(String::from("Game"), String::from("http://apps.operator/g.jad"))];
        for links in [&links[..], &[]] {
            let d = home(b"Net", links, true);
            let mut without = home(b"Net", links, false);
            let at = without.blocks.len() - 1;
            without
                .blocks
                .insert(at, link("rtsp://operator/clip.3gp", "Streaming test"));
            assert_eq!(d, without);
            for m in [Markup::XhtmlMp, Markup::Wml] {
                let s = written(m, &d);
                assert!(s.contains("href=\"rtsp://operator/clip.3gp\""), "{s}");
            }
        }
    }
}
