// SPDX-License-Identifier: MPL-2.0

//! The canned echo: what answers on the test names `*.relay.test` with no network (`ngfxe run --internet-from`, the
//! gateway's `NGFXE_GW_INTERNET=canned:DIR`, the tests). Every name resolves to [`crate::CANNED_ADDR`]; on it, the
//! canned relay echoes what a TCP link or a UDP flow is sent, and a web server answers on port [`WEB_PORT`], reached
//! through the relay ([`Web`]) or through the operator's gateway ([`page`], the canned internet's fetch): a GET with
//! [`GET_TEXT`], a POST with its own body. Each answer comes at once and the same every run.

use crate::NetMethod;

/// The suffix of the canned echo's names.
const SUFFIX: &str = ".relay.test";

/// The port the canned echo's web server answers on.
pub const WEB_PORT: u16 = 80;

/// What the web server answers a GET (or a HEAD's length) with.
pub const GET_TEXT: &[u8] = b"ngfxe get\n";

/// The content type of every answer.
pub const CONTENT_TYPE: &str = "text/plain";

/// A request's octets the web server gathers at most, its head and body; past them it answers 413.
pub const REQUEST_MAX: usize = 64 * 1024;

/// Whether `host` (a name, any case, a final dot allowed) is one of the canned echo's.
#[must_use]
pub fn is_echo(host: &str) -> bool {
    host.trim_end_matches('.').to_ascii_lowercase().ends_with(SUFFIX)
}

/// The web server's answer to `method` with `body`: the status and the body (of [`CONTENT_TYPE`]).
#[must_use]
pub fn page(method: NetMethod, body: &[u8]) -> (u16, Vec<u8>) {
    match method {
        NetMethod::Post => (200, body.to_vec()),
        NetMethod::Get | NetMethod::Head => (200, GET_TEXT.to_vec()),
    }
}

/// The web server on one relay link to port [`WEB_PORT`]: the phone's octets gathered until a request is whole (its
/// head, then its body by `Content-Length`), then one HTTP/1.1 answer, after which the server closes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Web {
    got: Vec<u8>,
    done: bool,
}

impl Web {
    /// Takes the phone's `data`; the answer's octets once the request is whole, and never again.
    pub fn take(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        if self.done {
            return None;
        }
        self.got.extend_from_slice(data);
        let answer = match request(&self.got) {
            Some((method, body)) => {
                let (status, body) = page(method, body);
                let shown = if method == NetMethod::Head { &[][..] } else { &body[..] };
                response(status, body.len(), shown)
            }
            None if self.got.len() > REQUEST_MAX => response(413, 0, b""),
            None => return None,
        };
        self.done = true;
        self.got = Vec::new();
        Some(answer)
    }

    /// Whether it has answered (and so closed its side).
    #[must_use]
    pub fn answered(&self) -> bool {
        self.done
    }
}

/// A whole request in `got`: its method (anything but HEAD and POST read as GET) and its body.
fn request(got: &[u8]) -> Option<(NetMethod, &[u8])> {
    let end = got.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&got[..end]);
    let mut lines = head.split("\r\n");
    let method = match lines.next()?.split(' ').next()? {
        m if m.eq_ignore_ascii_case("POST") => NetMethod::Post,
        m if m.eq_ignore_ascii_case("HEAD") => NetMethod::Head,
        _ => NetMethod::Get,
    };
    let length = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let body = got.get(end + 4..end + 4 + length)?;
    Some((method, body))
}

/// An HTTP/1.1 answer of `status` whose body is `len` octets long, `shown` of them sent.
fn response(status: u16, len: usize, shown: &[u8]) -> Vec<u8> {
    let reason = if status == 200 { "OK" } else { "Payload Too Large" };
    let mut out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {CONTENT_TYPE}\r\nContent-Length: {len}\r\n\
         Connection: close\r\n\r\n"
    )
    .into_bytes();
    out.extend_from_slice(shown);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_the_relay_tests() {
        assert!(is_echo("echo.relay.test"));
        assert!(is_echo("Echo.Relay.Test."));
        assert!(!is_echo("relay.test.example"));
        assert!(!is_echo("wap.test"));
    }

    /// A GET is answered with the known text, a POST with its body, each once and whole however the request came.
    #[test]
    fn the_web_server_answers_a_get_and_echoes_a_post() {
        let mut w = Web::default();
        assert_eq!(w.take(b"GET /get HTTP/1.1\r\nHost: echo.relay.test\r\n"), None);
        let a = w.take(b"\r\n").expect("the answer");
        assert_eq!(
            a,
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 10\r\nConnection: close\r\n\r\nngfxe get\n"
        );
        assert!(w.answered());
        assert_eq!(w.take(b"GET / HTTP/1.1\r\n\r\n"), None);
        let mut p = Web::default();
        assert_eq!(p.take(b"POST /post HTTP/1.1\r\ncontent-length: 10\r\n\r\nngfxe"), None);
        let a = p.take(b" post").expect("the answer");
        assert!(
            a.ends_with(b"Content-Length: 10\r\nConnection: close\r\n\r\nngfxe post"),
            "{a:?}"
        );
        let mut h = Web::default();
        let a = h.take(b"HEAD / HTTP/1.0\r\n\r\n").expect("the answer");
        assert!(a.ends_with(b"Content-Length: 10\r\nConnection: close\r\n\r\n"), "{a:?}");
        let mut big = Web::default();
        let a = big.take(&vec![b'a'; REQUEST_MAX + 1]).expect("refused");
        assert!(a.starts_with(b"HTTP/1.1 413 "), "{a:?}");
    }

    #[test]
    fn a_page_is_the_get_text_or_the_posts_body() {
        assert_eq!(page(NetMethod::Get, b"x"), (200, GET_TEXT.to_vec()));
        assert_eq!(page(NetMethod::Post, b"x"), (200, b"x".to_vec()));
    }
}
