// SPDX-License-Identifier: MPL-2.0

//! A request's head and an answer, as the checks see them. HTTP/1.1 itself is hyper's ([`crate::server`]): a head of at
//! most [`HEAD_MAX`] octets and [`HEADERS_MAX`] headers; a length or chunked, never both (RFC 9112 §6.1: the coding wins
//! and the connection closes after the answer).

/// A request's head at most, octets.
pub(crate) const HEAD_MAX: usize = 16 * 1024;
/// A request's headers at most (`cloudflared` adds its own ten or so to the browser's).
pub(crate) const HEADERS_MAX: usize = 64;

/// A request's head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Head {
    /// The method, as sent.
    pub method: String,
    /// The target, as sent (a path and maybe a query).
    pub target: String,
    /// The headers, names lower case.
    pub headers: Vec<(String, String)>,
}

impl Head {
    /// The head of a request hyper read.
    #[must_use]
    pub(crate) fn of<B>(req: &::http::Request<B>) -> Head {
        Head {
            method: req.method().as_str().to_owned(),
            target: req
                .uri()
                .path_and_query()
                .map_or_else(|| String::from("/"), |p| p.as_str().to_owned()),
            headers: req
                .headers()
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_owned(),
                        String::from_utf8_lossy(v.as_bytes()).into_owned(),
                    )
                })
                .collect(),
        }
    }

    /// The values of the header `name` (lower case).
    pub(crate) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.headers
            .iter()
            .filter(move |(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The header `name`'s value when there is exactly one (two make an ambiguous request: none).
    #[must_use]
    pub(crate) fn one<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        let mut it = self.all(name);
        let v = it.next()?;
        it.next().is_none().then_some(v)
    }

    /// The target's path (without its query).
    #[must_use]
    pub(crate) fn path(&self) -> &str {
        self.target.split(['?', '#']).next().unwrap_or_default()
    }

    /// The body's length when it says one (none: chunked or no body).
    #[must_use]
    pub(crate) fn length(&self) -> Option<usize> {
        self.one("content-length").and_then(|v| v.trim().parse().ok())
    }

    /// The body's media type: its `Content-Type` without its parameters, as sent (empty: none, or two).
    #[must_use]
    pub(crate) fn media_type(&self) -> &str {
        self.one("content-type")
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
    }
}

/// An answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Response {
    /// Its status.
    pub status: u16,
    /// Its headers (beyond its length and the connection's).
    pub headers: Vec<(&'static str, String)>,
    /// Its body.
    pub body: Vec<u8>,
}

impl Response {
    /// An answer of `status` with a `content_type` body.
    #[must_use]
    pub(crate) fn new(status: u16, content_type: &str, body: Vec<u8>) -> Response {
        Response {
            status,
            headers: vec![("Content-Type", content_type.to_owned())],
            body,
        }
    }

    /// A plain-text answer of `status`: `words` and a line's end.
    #[must_use]
    pub(crate) fn plain(status: u16, words: &str) -> Response {
        Response::new(status, "text/plain; charset=utf-8", format!("{words}\n").into_bytes())
    }

    /// With a header.
    #[must_use]
    pub(crate) fn with(mut self, name: &'static str, value: impl Into<String>) -> Response {
        self.headers.push((name, value.into()));
        self
    }

    /// As hyper writes it; `close`: the connection ends after it.
    #[must_use]
    pub(crate) fn into_http(self, close: bool) -> ::http::Response<http_body_util::Full<bytes::Bytes>> {
        let mut b = ::http::Response::builder().status(self.status);
        for (k, v) in &self.headers {
            b = b.header(*k, v.as_str());
        }
        if close {
            b = b.header("Connection", "close");
        }
        b.body(http_body_util::Full::new(bytes::Bytes::from(self.body)))
            .unwrap_or_else(|_| ::http::Response::new(http_body_util::Full::new(bytes::Bytes::new())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heads_headers_are_read_as_sent() {
        let req = ::http::Request::builder()
            .method("POST")
            .uri("/api/internet/v1?x=1")
            .header("Origin", "a")
            .header("Origin", "b")
            .header("Content-Length", " 12 ")
            .body(())
            .unwrap();
        let h = Head::of(&req);
        assert_eq!((h.method.as_str(), h.path()), ("POST", "/api/internet/v1"));
        assert_eq!(h.one("origin"), None, "two origins are none");
        assert_eq!(h.all("origin").count(), 2);
        assert_eq!(h.length(), Some(12));
        assert_eq!(h.media_type(), "", "no type");
        let typed = ::http::Request::builder()
            .header("Content-Type", " Application/Octet-Stream ; charset=x")
            .body(())
            .unwrap();
        assert_eq!(Head::of(&typed).media_type(), "Application/Octet-Stream");
        let plain = Response::plain(503, "the gateway is busy");
        assert_eq!(
            plain.headers,
            [("Content-Type", String::from("text/plain; charset=utf-8"))]
        );
        assert_eq!(plain.body, b"the gateway is busy\n");
        let r = Response::new(429, "text/plain", b"busy".to_vec()).with("Retry-After", "1");
        let w = r.into_http(true);
        assert_eq!(w.status(), 429);
        assert_eq!(w.headers()["retry-after"], "1");
        assert_eq!(w.headers()["connection"], "close");
    }
}
