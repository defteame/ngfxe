// SPDX-License-Identifier: MPL-2.0

//! The fetcher against a loopback server in this process: the gateway's headers sent as given, no `https://` try on a
//! site's own port, relative redirects followed and named, a redirect loop, a body past the bound, a site that never
//! answers, a POST turned GET by a 303, and cookies passed back and sent to their own site only.

use std::time::Duration;

use ngfxe_host_fetch::{
    Fetcher, Internet, LIMITS, Limits, NetAnswer, NetAsk, NetFailure, NetMethod, NetOutcome, NetRequest,
};
use ngfxe_testkit::http::{Route, serve_routes};

fn get(id: u32, url: String, headers: Vec<(String, String)>) -> NetRequest {
    NetRequest {
        id,
        ask: NetAsk::Fetch {
            method: NetMethod::Get,
            url,
            headers,
            body: Vec::new(),
        },
    }
}

fn page(a: &NetAnswer) -> (u16, &str, &str, &[u8]) {
    match &a.outcome {
        NetOutcome::Page {
            status,
            url,
            content_type,
            body,
            ..
        } => (*status, url, content_type, body),
        o => panic!("{o:?}"),
    }
}

fn why(a: &NetAnswer) -> NetFailure {
    match &a.outcome {
        NetOutcome::Failed { why, .. } => *why,
        o => panic!("{o:?}"),
    }
}

#[test]
fn pages_redirects_and_bounds() {
    let (port, seen) = serve_routes(vec![
        Route::new("/", 200, "Content-Type: text/vnd.wap.wml\r\n", b"<wml/>".to_vec()),
        Route::new("/r", 302, "Location: sub/page\r\n", Vec::new()),
        Route::new("/sub/page", 200, "Content-Type: text/plain\r\n", b"moved here".to_vec()),
        Route::new("/loop", 301, "Location: /loop\r\n", Vec::new()),
        Route::new("/big", 200, "Content-Type: text/plain\r\n", vec![b'x'; 5000]),
        Route::new("/form", 303, "Location: /\r\n", Vec::new()),
        Route::hanging("/slow"),
    ]);
    // the whole time of [`LIMITS`], which a busy computer keeps; only the answer that never comes gets a short one
    let limits = Limits { body: 4096, ..LIMITS };
    let f = Fetcher::new(limits);
    let hurried = Fetcher::new(Limits {
        time: Duration::from_secs(2),
        ..limits
    });
    let base = format!("http://127.0.0.1:{port}");
    let ua = (String::from("User-Agent"), String::from("Phone/2.0 Profile/MIDP-1.0"));
    let a = f.answer(&get(1, format!("{base}/"), vec![ua.clone()]));
    assert_eq!(
        page(&a),
        (200, &*format!("{base}/"), "text/vnd.wap.wml", &b"<wml/>"[..])
    );
    let first = seen.lock().unwrap()[0].head.clone();
    assert!(
        first.starts_with("GET / HTTP/1.1\r\n"),
        "no https try on a site's own port: {first}"
    );
    assert!(
        first
            .to_ascii_lowercase()
            .contains("user-agent: phone/2.0 profile/midp-1.0\r\n"),
        "{first}"
    );
    assert!(
        first.to_ascii_lowercase().contains("accept-encoding: identity"),
        "{first}"
    );
    let a = f.answer(&get(2, format!("{base}/r"), Vec::new()));
    assert_eq!(page(&a).1, format!("{base}/sub/page"), "the page's own URL");
    assert_eq!(
        why(&f.answer(&get(3, format!("{base}/loop"), Vec::new()))),
        NetFailure::Redirects
    );
    assert_eq!(
        why(&f.answer(&get(4, format!("{base}/big"), Vec::new()))),
        NetFailure::TooLarge
    );
    assert_eq!(
        why(&hurried.answer(&get(5, format!("{base}/slow"), Vec::new()))),
        NetFailure::Timeout
    );
    assert_eq!(
        why(&f.answer(&get(6, String::from("ftp://x.test/"), Vec::new()))),
        NetFailure::Blocked
    );
    let post = NetRequest {
        id: 7,
        ask: NetAsk::Fetch {
            method: NetMethod::Post,
            url: format!("{base}/form"),
            headers: vec![(
                String::from("Content-Type"),
                String::from("application/x-www-form-urlencoded"),
            )],
            body: b"a=1".to_vec(),
        },
    };
    assert_eq!(page(&f.answer(&post)).3, b"<wml/>", "a 303 after a POST is a GET");
    let posted = seen
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.head.starts_with("POST"))
        .cloned()
        .unwrap();
    assert_eq!(posted.body, b"a=1", "{posted:?}");
}

#[test]
fn cookies_come_back_and_stay_with_their_site() {
    let (other, seen_other) = serve_routes(vec![Route::new(
        "/seen",
        200,
        "Content-Type: text/plain\r\n",
        b"other".to_vec(),
    )]);
    let (port, seen) = serve_routes(vec![
        Route::new(
            "/set",
            200,
            "Content-Type: text/plain\r\nSet-Cookie: a=1; Path=/\r\nSet-Cookie: b=2\r\n",
            b"set".to_vec(),
        ),
        Route::new(
            "/away",
            302,
            format!("Location: http://localhost:{other}/seen\r\n"),
            Vec::new(),
        ),
    ]);
    let f = Fetcher::new(LIMITS);
    let base = format!("http://127.0.0.1:{port}");
    let a = f.answer(&get(1, format!("{base}/set"), Vec::new()));
    let NetOutcome::Page { set_cookies, .. } = &a.outcome else {
        panic!("{a:?}")
    };
    assert_eq!(set_cookies, &[String::from("a=1; Path=/"), String::from("b=2")]);
    let jar = vec![(String::from("Cookie"), String::from("a=1; b=2"))];
    let a = f.answer(&get(2, format!("{base}/away"), jar));
    assert_eq!(page(&a).3, b"other");
    let asked = seen
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.head.starts_with("GET /away"))
        .map(|s| s.head.clone())
        .unwrap();
    assert!(asked.to_ascii_lowercase().contains("cookie: a=1; b=2\r\n"), "{asked}");
    let there = seen_other.lock().unwrap()[0].head.clone();
    assert!(
        !there.to_ascii_lowercase().contains("cookie:"),
        "another host gets none of them: {there}"
    );
}
