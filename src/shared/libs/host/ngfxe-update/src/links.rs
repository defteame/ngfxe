// SPDX-License-Identifier: MPL-2.0

//! The pages outside a desktop program that a link in its window leads to: the person's own browser opens them, and
//! the window never leaves the program's page. The two shells give their window's navigations to [`navigation`] and
//! its new-window requests (`target=_blank`, `window.open`) to [`new_window`]; [`open`] hands a page to the system,
//! which opens it in the default browser.
//!
//! - Here ([`Link::Here`]): the program's own page (its origin, `tauri.localhost` over http or https in Windows' web
//!   view, `tauri://localhost` elsewhere) and what a page makes of its own (`about:`, `blob:`): the window goes there
//!   as it would.
//! - Outside ([`Link::Outside`]): a page on the web, http or https on any other host (a release's notes, the source on
//!   GitHub, the site, a credit's page): handed to the browser, the window staying where it is.
//! - Refused ([`Link::Refused`]): anything else (a file, mail, another program's scheme, `data:`): neither the window
//!   nor the browser.
//!
//! The program asks nothing of a page it hands on: the browser does, as the person's own.

use std::io;
use std::process::Command;

use url::Url;

/// The host of a desktop program's own page over http or https (Windows' web view; `tauri://localhost` elsewhere).
const OWN_HOST: &str = "tauri.localhost";

/// Where a URL the window is asked for goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// The program's own page, or what the page makes of its own: the window goes there.
    Here,
    /// A page on the web: the person's browser opens it.
    Outside,
    /// Neither the window nor the browser.
    Refused,
}

/// Where `url` goes. Read from the URL as parsed (its scheme, its host), never from its text, so a host spelled into
/// its user (`http://tauri.localhost@example.org/`) is the host it really names.
#[must_use]
pub fn link(url: &Url) -> Link {
    match url.scheme() {
        "http" | "https" if url.host_str() == Some(OWN_HOST) => Link::Here,
        "http" | "https" => Link::Outside,
        "tauri" | "about" | "blob" => Link::Here,
        _ => Link::Refused,
    }
}

/// The window's navigation to `url` (a shell's `on_navigation`): whether the window goes; an outside page is handed
/// to `open` instead, the window staying where it is.
pub fn navigation(url: &Url, open: impl FnOnce(&Url)) -> bool {
    match link(url) {
        Link::Here => true,
        Link::Outside => {
            open(url);
            false
        }
        Link::Refused => false,
    }
}

/// A new window the page asks for (a shell's `on_new_window`), which it never gets: an outside page is handed to
/// `open`, anything else comes to nothing.
pub fn new_window(url: &Url, open: impl FnOnce(&Url)) {
    if link(url) == Link::Outside {
        open(url);
    }
}

/// `url` opened by the system in the person's default browser: a page on the web only ([`Link::Outside`]).
///
/// # Errors
/// A URL that is not a page on the web (nothing started); the system's refusal to start its opener.
pub fn open(url: &Url) -> io::Result<()> {
    if link(url) != Link::Outside {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{url}: not a page on the web"),
        ));
    }
    opener().arg(url.as_str()).spawn().map(drop)
}

/// The system's opener of a URL: on Windows the shell's URL handler (`url.dll`'s `FileProtocolHandler`, which hands the
/// whole URL to the default browser, with no command interpreter between), on macOS `open`, elsewhere `xdg-open`. A
/// parsed URL is ASCII without a space or a quote, so it is one argument as it stands.
fn opener() -> Command {
    if cfg!(windows) {
        let mut c = Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    }
}

#[cfg(test)]
mod tests {
    use super::{Link, link, navigation, new_window, open};
    use url::Url;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn the_programs_own_page_stays_in_the_window() {
        for s in [
            "http://tauri.localhost/index.html?power=abc",
            "https://tauri.localhost/",
            "HTTP://TAURI.LOCALHOST/index.html",
            "tauri://localhost/index.html",
            "about:blank",
            "blob:http://tauri.localhost/6f1c2a90-0000-4000-8000-000000000000",
        ] {
            assert_eq!(link(&url(s)), Link::Here, "{s}");
        }
    }

    #[test]
    fn a_page_on_the_web_goes_to_the_browser() {
        for s in [
            "https://github.com/defteame/ngfxe/releases/tag/v0.1.3",
            "http://example.org/a,b?c=1&d=2#e",
            "HTTPS://Example.ORG/",
            "https://tauri.localhost.example.org/",
            // the own host spelled into the user: the host is example.org's
            "http://tauri.localhost@example.org/",
            "http://localhost:8080/",
            "http://127.0.0.1/",
        ] {
            assert_eq!(link(&url(s)), Link::Outside, "{s}");
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for s in [
            "file:///C:/Windows/",
            "mailto:?subject=ngfxe",
            "ms-settings:privacy",
            "data:text/html,hello",
            "javascript:void(0)",
            "ftp://example.org/",
            "ws://example.org/",
        ] {
            assert_eq!(link(&url(s)), Link::Refused, "{s}");
        }
    }

    #[test]
    fn a_navigation_hands_an_outside_page_on_and_stays() {
        let mut handed = Vec::new();
        assert!(navigation(&url("http://tauri.localhost/index.html"), |u| handed
            .push(u.to_string())));
        assert!(!navigation(&url("https://example.org/x"), |u| handed.push(u.to_string())));
        assert!(!navigation(&url("file:///C:/"), |u| handed.push(u.to_string())));
        assert_eq!(handed, ["https://example.org/x"]);
    }

    #[test]
    fn a_new_window_is_never_one_and_hands_an_outside_page_on() {
        let mut handed = Vec::new();
        new_window(&url("https://example.org/credits"), |u| handed.push(u.to_string()));
        new_window(&url("http://tauri.localhost/index.html"), |u| {
            handed.push(u.to_string())
        });
        new_window(&url("mailto:?subject=x"), |u| handed.push(u.to_string()));
        assert_eq!(handed, ["https://example.org/credits"]);
    }

    #[test]
    fn the_opener_starts_nothing_for_what_is_not_a_page_on_the_web() {
        for s in ["file:///C:/Windows/", "http://tauri.localhost/", "ms-settings:privacy"] {
            let e = open(&url(s)).expect_err(s);
            assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{s}");
        }
    }
}
