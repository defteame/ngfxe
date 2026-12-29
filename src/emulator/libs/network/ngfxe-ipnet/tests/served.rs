// SPDX-License-Identifier: MPL-2.0

//! The internet port with `--net content=served`, against a scripted handset and a canned internet.
//! `tests/internet.rs` covers the content adapted.

#[path = "support/handset.rs"]
mod handset;

use handset::{DECK, HZ, MS, datagrams, invoke, page, read_answer, segments, split, udp};
use ngfxe_emu_core::net_options::Content;
use ngfxe_ipnet::inet::{Answer, Ask, Failure, Method, Outcome, PAGE_MAX, SYMBIAN_FILE_MAX, UPSTREAM_ACCEPT, WAIT_MS};
use ngfxe_ipnet::{Network, Services};

/// A site's page: HTML in Windows-1251, a script, an `https://` link.
const HTML: &[u8] = b"<html><head><script>track()</script></head><body><h1>\xcf\xf0\xe8\xe2\xe5\xf2</h1>\
<a href=\"https://example.test/next\">next</a></body></html>";

/// The network with the content as served.
fn net() -> Network {
    handset::net_with(Services {
        content: Content::Served,
        ..Services::default()
    })
}

/// [`handset::ask_proxy`], the gateway's ACK discarded.
fn send(n: &mut Network, sport: u16, request: &[u8]) -> u32 {
    let next = handset::ask_proxy(n, sport, request);
    let _ = segments(n);
    next
}

fn failed(id: u32, why: Failure) -> Answer {
    Answer {
        id,
        outcome: Outcome::Failed {
            why,
            detail: b"example.test: nobody there".to_vec(),
        },
    }
}

/// An HTTP browser's request, with the gateway's page parameter name in the site's own query.
const GET: &[u8] = b"GET http://example.test/news?id=7&ngfxe-page=1 HTTP/1.1\r\nHost: example.test\r\n\
Accept: text/vnd.wap.wml, application/vnd.wap.xhtml+xml, text/html\r\nAccept-Charset: ISO-8859-1, UTF-8;q=0.800\r\n\
Accept-Language: en\r\nUser-Agent: Phone/2.0 Profile/MIDP-1.0\r\nAccept-Encoding: gzip, deflate\r\n\
Cookie: $Version=\"1\"; sid=abc; $Path=\"/\"\r\nCookie2: $Version=\"1\"\r\n\
x-wap-profile: \"http://profiles.example/phone.xml\"\r\nProxy-Connection: Keep-Alive\r\n\r\n";

fn fetch(n: &mut Network) -> (u32, Vec<u8>, Vec<(String, String)>) {
    let r = n.take_requests();
    assert_eq!(r.len(), 1, "{r:?}");
    let Ask::Fetch { url, headers, .. } = &r[0].ask else {
        panic!("{r:?}")
    };
    let hs = headers
        .iter()
        .map(|(k, v)| {
            (
                String::from_utf8_lossy(k).into_owned(),
                String::from_utf8_lossy(v).into_owned(),
            )
        })
        .collect();
    (r[0].id, url.clone(), hs)
}

/// The request goes upstream as the phone made it (URL whole, its headers and cookie), and the phone gets what the
/// site served (status, type with charset, octets, `Set-Cookie`); the jar and the `https://` list stay empty.
#[test]
fn a_page_reaches_the_phone_as_its_site_served_it() {
    let mut n = net();
    let next = send(&mut n, 1026, GET);
    let (id, url, hs) = fetch(&mut n);
    assert_eq!(
        &url[..],
        b"http://example.test/news?id=7&ngfxe-page=1",
        "the URL whole: no parameter of it is the gateway's"
    );
    assert_eq!(n.inet.pending[0].page, 0);
    let names: Vec<&str> = hs.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        names,
        [
            "User-Agent",
            "Accept",
            "Accept-Charset",
            "Accept-Language",
            "Cookie",
            "Cookie2",
            "x-wap-profile"
        ],
        "the phone's own headers; never its Accept-Encoding, its Host or its proxy's"
    );
    let value = |k: &str| hs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str()).unwrap();
    assert_eq!(
        value("Accept"),
        "text/vnd.wap.wml, application/vnd.wap.xhtml+xml, text/html",
        "as the phone sent it"
    );
    assert_ne!(value("Accept"), UPSTREAM_ACCEPT);
    assert_eq!(
        value("Cookie"),
        "$Version=\"1\"; sid=abc; $Path=\"/\"",
        "the phone's own cookie"
    );
    assert_eq!(value("x-wap-profile"), "\"http://profiles.example/phone.xml\"");
    // the answer came over https (the host followed the upgrade)
    let mut a = page(
        id,
        "https://example.test/news?id=7&ngfxe-page=1",
        "text/html; charset=windows-1251",
        HTML,
    );
    if let Outcome::Page { set_cookies, .. } = &mut a.outcome {
        set_cookies.push(b"sid=xyz; Path=/".to_vec());
        set_cookies.push(b"seen=1".to_vec());
    }
    n.set_output(false, true);
    assert!(n.internet_answer(5 * MS, &a));
    let (head, body) = split(&read_answer(&mut n, 1026, GET.len(), next, 5 * MS));
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(
        head.contains("\r\nContent-Type: text/html; charset=windows-1251\r\n"),
        "the type whole, the site's charset with it: {head}"
    );
    assert!(
        head.contains("\r\nSet-Cookie: sid=xyz; Path=/\r\n") && head.contains("\r\nSet-Cookie: seen=1\r\n"),
        "the site's cookies are the phone's to keep: {head}"
    );
    assert_eq!(
        body, HTML,
        "octet for octet: not rebuilt, not made UTF-8, its https link its own"
    );
    assert!(n.jar.cookies.is_empty(), "the gateway's jar is not used");
    assert!(n.inet.secure.is_empty(), "no site is kept on https");
    let notes = n.take_notes().join("\n");
    assert!(
        notes.contains("-> 200 OK (the internet: as served, over the site's https, "),
        "the status says the page came over https: {notes}"
    );
    // the next page goes upstream over http, as the phone asks it
    let get2 = b"GET http://example.test/more HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let _ = send(&mut n, 1027, get2);
    let (_, url, hs) = fetch(&mut n);
    assert_eq!(&url[..], b"http://example.test/more");
    assert!(hs.is_empty(), "a phone that sent no header sends none upstream: {hs:?}");
}

/// A status, a type no phone reads, and no type at all pass unchanged; a HEAD has no body.
#[test]
fn nothing_is_refused_for_what_it_is() {
    let mut n = net();
    let get = b"GET http://example.test/a.zip HTTP/1.1\r\nHost: example.test\r\nAccept: text/vnd.wap.wml\r\n\r\n";
    let next = send(&mut n, 1030, get);
    let (id, _, _) = fetch(&mut n);
    let mut a = page(
        id,
        "http://example.test/a.zip",
        "application/zip",
        b"PK\x03\x04 archive",
    );
    if let Outcome::Page { status, .. } = &mut a.outcome {
        *status = 404;
    }
    n.internet_answer(3 * MS, &a);
    let (head, body) = split(&read_answer(&mut n, 1030, get.len(), next, 3 * MS));
    assert!(
        head.starts_with("HTTP/1.1 404 Not Found\r\nContent-Type: application/zip\r\n"),
        "{head}"
    );
    assert_eq!(body, b"PK\x03\x04 archive");
    // no type: no Content-Type
    let next = send(&mut n, 1031, get);
    let (id, _, _) = fetch(&mut n);
    n.internet_answer(4 * MS, &page(id, "http://example.test/a.zip", "", b"untyped"));
    let (head, body) = split(&read_answer(&mut n, 1031, get.len(), next, 4 * MS));
    assert!(!head.contains("Content-Type"), "{head}");
    assert_eq!(body, b"untyped");
    // HEAD: the head alone
    let head_req = b"HEAD http://example.test/a.zip HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let next = send(&mut n, 1032, head_req);
    let r = n.take_requests();
    assert!(matches!(
        &r[0].ask,
        Ask::Fetch {
            method: Method::Head,
            ..
        }
    ));
    n.internet_answer(
        5 * MS,
        &page(r[0].id, "http://example.test/a.zip", "application/zip", b""),
    );
    let (head, body) = split(&read_answer(&mut n, 1032, head_req.len(), next, 5 * MS));
    assert!(
        head.contains("\r\nContent-Type: application/zip\r\n") && body.is_empty(),
        "{head}"
    );
}

/// Opens a WSP session when `first`, then Gets `uri` under TID `tid`; returns the request's id and its upstream
/// headers.
fn wsp_get(n: &mut Network, first: bool, tid: u16, uri: &[u8]) -> (u32, Vec<(String, String)>) {
    if first {
        let mut hs = vec![0xA9];
        hs.extend_from_slice(b"Phone/1.0\0");
        hs.extend_from_slice(&[0x80, 0x94]); // Accept: application/vnd.wap.wmlc
        hs.extend_from_slice(&[0x80, 0x82]); // Accept: text/html
        hs.extend_from_slice(&[0x81, 0xEA]); // Accept-Charset: utf-8
        hs.extend_from_slice(&[0x81, 0x03, 0x02, 0x08, 0xCB]); // Accept-Charset: windows-1251 by its number, 2251
        hs.extend_from_slice(&[0x81, 0x03, 0x02, 0x03, 0xF7]); // Accept-Charset: utf-16 by its number, 1015
        hs.extend_from_slice(&[0x81, 0x03, 0x02, 0x07, 0xEB]); // Accept-Charset: a number the gateway has no name for
        hs.extend_from_slice(&[0x80, 0xC6]); // Accept: a type by a number the gateway's table has no name for
        hs.extend_from_slice(&[0x83, 0xA1]); // Accept-Language: a language by such a number
        hs.push(0xB5); // Profile
        hs.extend_from_slice(b"http://profiles.example/p.xml\0");
        let mut connect = vec![0x01, 0x10, 0x00, hs.len() as u8];
        connect.extend_from_slice(&hs);
        n.input(1, &udp(9201, 49154, &invoke(1, &connect)));
        let _ = datagrams(n);
        n.input(2, &udp(9201, 49154, &[0x18, 0x00, 0x01]));
    }
    let mut get = vec![0x40, uri.len() as u8];
    get.extend_from_slice(uri);
    n.input(3, &udp(9201, 49154, &invoke(tid, &get)));
    let r = (tid ^ 0x8000).to_be_bytes();
    assert_eq!(datagrams(n), [vec![0x18, r[0], r[1]]], "held on");
    let (id, _, hs) = fetch(n);
    (id, hs)
}

/// The Result's WSP Reply, re-assembled from its packets (the handset acknowledging each group).
fn wsp_reply(n: &mut Network, tid: u16) -> Vec<u8> {
    let mut whole = Vec::new();
    let mut last = 0u8;
    for _ in 0..64 {
        let out = datagrams(n);
        if out.is_empty() {
            break;
        }
        let mut done = false;
        for p in &out {
            match (p[0] >> 3) & 0x0F {
                2 => whole.extend_from_slice(&p[3..]),
                6 => {
                    last = p[3];
                    whole.extend_from_slice(&p[4..]);
                }
                _ => panic!("{p:02X?}"),
            }
            done |= p[0] & 0x02 != 0;
        }
        let t = tid.to_be_bytes();
        if done {
            n.input(9, &udp(9201, 49154, &[0x18, t[0], t[1]]));
            break;
        }
        n.input(9, &udp(9201, 49154, &[0x80 | 0x18, t[0], t[1], 0x19, last]));
    }
    whole
}

/// A WSP browser's headers go upstream with WML's text type added; a deck comes back compiled, anything else as
/// served with its charset and cookie.
#[test]
fn a_wsp_browser_gets_a_deck_compiled_and_any_other_page_as_served() {
    let mut n = net();
    let (id, hs) = wsp_get(&mut n, true, 2, b"http://example.test/");
    let value = |k: &str| hs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(value("User-Agent"), Some("Phone/1.0"), "the session's");
    assert_eq!(
        value("Accept"),
        Some("application/vnd.wap.wmlc, text/html, text/vnd.wap.wml"),
        "the phone's types, joined, and WML's text: the gateway compiles it"
    );
    assert_eq!(
        value("Accept-Charset"),
        Some("utf-8, windows-1251, utf-16"),
        "the phone's charsets by their names, joined; a number without a name left out"
    );
    assert_eq!(
        value("Accept-Language"),
        None,
        "a number without a name is no header a site reads"
    );
    assert_eq!(
        value("x-wap-profile"),
        Some("http://profiles.example/p.xml"),
        "WSP's Profile by HTTP's name"
    );
    n.internet_answer(
        4,
        &page(id, "http://example.test/", "text/vnd.wap.wml; charset=utf-8", DECK),
    );
    let reply = wsp_reply(&mut n, 2);
    assert_eq!(
        &reply[..4],
        &[0x04, 0x20, 0x01, 0x94],
        "Reply 200, application/vnd.wap.wmlc"
    );
    assert_eq!(&reply[4..8], &[0x03, 0x04, 0x6A, 0x00], "a WBXML deck");
    // one compiler for both settings; here the link stays the site's
    let text = String::from_utf8_lossy(&reply);
    assert!(text.contains("example.test/next"), "{text}");

    // HTML over WSP: the site's octets, type and charset in the general form, the cookie a Reply header
    let (id, _) = wsp_get(&mut n, false, 3, b"http://example.test/page");
    let mut a = page(id, "http://example.test/page", "text/html; charset=windows-1251", HTML);
    if let Outcome::Page { set_cookies, .. } = &mut a.outcome {
        set_cookies.push(b"sid=xyz".to_vec());
    }
    n.internet_answer(6, &a);
    let reply = wsp_reply(&mut n, 3);
    assert_eq!(&reply[..2], &[0x04, 0x20], "Reply 200");
    let headers_len = usize::from(reply[2]);
    let headers = &reply[3..3 + headers_len];
    assert_eq!(
        &headers[..6],
        &[0x05, 0x82, 0x81, 0x02, 0x08, 0xCB],
        "text/html; charset=windows-1251 (MIBenum 2251)"
    );
    assert_eq!(&headers[6..], b"Set-Cookie\0sid=xyz\0");
    assert_eq!(&reply[3 + headers_len..], HTML);
    assert!(n.jar.cookies.is_empty());
}

/// A page past the WSP session's Client-SDU-Size aborts the transaction (the handsets show *File too large to be
/// loaded*).
#[test]
fn a_page_past_the_wsp_sessions_size_aborts_its_transaction() {
    let mut n = net();
    n.set_output(false, true);
    let (id, _) = wsp_get(&mut n, true, 2, b"http://example.test/big");
    let big = vec![b'x'; 100_000];
    n.internet_answer(4, &page(id, "http://example.test/big", "text/html", &big));
    assert_eq!(
        datagrams(&mut n),
        [vec![0x20, 0x80, 0x02, 0x09]],
        "Abort, PROVIDER, MESSAGETOOLARGE"
    );
    let notes = n.take_notes().join("\n");
    assert!(
        notes.ends_with(
            "-> 200 OK (the internet: as served, 100000 octets; larger than the WSP session takes: transaction \
             aborted)"
        ),
        "{notes}"
    );
}

/// A page typed WML that is not WML cannot be compiled: the WSP browser gets the gateway's 502.
#[test]
fn a_deck_that_is_no_wml_is_the_gateways_502() {
    let mut n = net();
    let (id, _) = wsp_get(&mut n, true, 2, b"http://example.test/");
    n.internet_answer(
        4,
        &page(
            id,
            "http://example.test/",
            "text/vnd.wap.wml",
            b"<html>not a deck</html>",
        ),
    );
    let reply = wsp_reply(&mut n, 2);
    assert_eq!(&reply[..4], &[0x04, 0x62, 0x01, 0x94], "Reply 502, a deck saying so");
}

/// A redirect the host followed to another resource is a 302 for the phone, `https://` written `http://`.
#[test]
fn a_redirect_the_host_followed_is_the_phones_to_follow() {
    let mut n = net();
    let get = b"GET http://example.test/ HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let next = send(&mut n, 1040, get);
    let (id, _, _) = fetch(&mut n);
    n.internet_answer(3 * MS, &page(id, "https://www.example.test/en/", "text/html", HTML));
    let (head, _) = split(&read_answer(&mut n, 1040, get.len(), next, 3 * MS));
    assert!(head.starts_with("HTTP/1.1 302 Found\r\n"), "{head}");
    assert!(head.contains("\r\nLocation: http://www.example.test/en/\r\n"), "{head}");
    assert_eq!(n.inet.n_pages, 0);
}

/// A site that moves every `http://` request to `https://` under a new address is asked over `https://` once it has
/// moved the phone: the phone's next request is answered, not moved again.
#[test]
fn a_site_that_moves_each_request_to_https_does_not_send_the_phone_round() {
    let mut n = net();
    n.set_output(false, true);
    let get = b"GET http://example.test/find?q=a HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let next = send(&mut n, 1041, get);
    let (id, url, _) = fetch(&mut n);
    assert_eq!(&url[..], b"http://example.test/find?q=a");
    let moved = "https://example.test/find?q=a&moved=1";
    n.internet_answer(3 * MS, &page(id, moved, "text/html", HTML));
    let (head, _) = split(&read_answer(&mut n, 1041, get.len(), next, 3 * MS));
    assert!(
        head.contains("\r\nLocation: http://example.test/find?q=a&moved=1\r\n"),
        "{head}"
    );
    assert_eq!(n.inet.secure, [b"example.test".to_vec()]);
    let get = b"GET http://example.test/find?q=a&moved=1 HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let next = send(&mut n, 1042, get);
    let (id, url, _) = fetch(&mut n);
    assert_eq!(&url[..], moved.as_bytes(), "asked where the site moved it");
    n.internet_answer(5 * MS, &page(id, moved, "text/html", HTML));
    let (head, body) = split(&read_answer(&mut n, 1042, get.len(), next, 5 * MS));
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert_eq!(body, HTML);
    let notes = n.take_notes().join("\n");
    assert!(
        notes.contains("(the internet: as served, over the site's https"),
        "{notes}"
    );
}

/// A plain fetch that found nobody is retried once over `https://` while the phone waits.
#[test]
fn https_is_tried_when_the_plain_fetch_found_nobody() {
    let mut n = net();
    n.set_output(false, true);
    let get = b"GET http://example.test/a?b=1 HTTP/1.1\r\nHost: example.test\r\nUser-Agent: Phone/2.0\r\n\r\n";
    let next = send(&mut n, 1050, get);
    let (id, url, hs) = fetch(&mut n);
    assert_eq!(&url[..], b"http://example.test/a?b=1");
    assert!(
        n.internet_answer(3 * MS, &failed(id, Failure::Refused)),
        "taken: it is logged"
    );
    assert!(
        segments(&mut n).iter().all(|s| s.3.is_empty()),
        "nothing for the phone yet"
    );
    let (id2, url2, hs2) = fetch(&mut n);
    assert_ne!(id2, id);
    assert_eq!(&url2[..], b"https://example.test/a?b=1");
    assert_eq!(hs2, hs, "the same request");
    assert_eq!(n.inet.pending[0].asked_at, 2, "the wait began with the first");
    assert!(
        !n.internet_answer(4 * MS, &failed(id, Failure::Refused)),
        "the first id is done"
    );
    n.internet_answer(5 * MS, &page(id2, "https://example.test/a?b=1", "text/plain", b"hello"));
    let (head, body) = split(&read_answer(&mut n, 1050, get.len(), next, 5 * MS));
    assert!(
        head.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n"),
        "{head}"
    );
    assert_eq!(body, b"hello");
    let notes = n.take_notes().join("\n");
    assert!(
        notes.contains(&format!(
            "request {id2}: GET https://example.test/a?b=1 (request {id} found nobody over http)"
        )),
        "{notes}"
    );
    // nobody over https either: the failure's page, once
    let next = send(&mut n, 1051, get);
    let (id, _, _) = fetch(&mut n);
    n.internet_answer(6 * MS, &failed(id, Failure::Timeout));
    let (id2, url2, _) = fetch(&mut n);
    assert_eq!(&url2[..8], b"https://");
    n.internet_answer(7 * MS, &failed(id2, Failure::Refused));
    assert!(n.take_requests().is_empty(), "not a third time");
    let (head, _) = split(&read_answer(&mut n, 1051, get.len(), next, 7 * MS));
    assert!(head.starts_with("HTTP/1.1 502 Bad Gateway\r\n"), "{head}");
    // no retry for no such name, a site on its own port, or a POST that timed out
    for (k, (request, why)) in [
        (&get[..], Failure::NoSuchName),
        (
            &b"GET http://example.test:8000/ HTTP/1.1\r\nHost: example.test:8000\r\n\r\n"[..],
            Failure::Refused,
        ),
        (
            &b"POST http://example.test/f HTTP/1.1\r\nHost: example.test\r\nContent-Length: 3\r\n\r\na=1"[..],
            Failure::Timeout,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let sport = 1060 + k as u16;
        let next = send(&mut n, sport, request);
        let (id, _, _) = fetch(&mut n);
        n.internet_answer(8 * MS, &failed(id, why));
        assert!(n.take_requests().is_empty(), "{why:?}");
        let (head, _) = split(&read_answer(&mut n, sport, request.len(), next, 8 * MS));
        assert!(head.starts_with("HTTP/1.1 50"), "{head}");
    }
    // the gateway's wait (`WAIT_MS`) ends in a 504, whatever the scheme
    let next = send(&mut n, 1070, get);
    let (_, _, _) = fetch(&mut n);
    let due = n.inet.next_due(MS).unwrap();
    assert_eq!(due, 2 + WAIT_MS * MS);
    n.poll(due);
    assert!(n.take_requests().is_empty());
    let (head, _) = split(&read_answer(&mut n, 1070, get.len(), next, due));
    assert!(head.starts_with("HTTP/1.1 504 Gateway Timeout\r\n"), "{head}");
}

/// With the content adapted nothing is retried: a refusal gets its failure page.
#[test]
fn adapted_a_refusal_is_its_page() {
    let mut n = handset::net();
    let get = b"GET http://example.test/ HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let next = send(&mut n, 1080, get);
    let (id, _, hs) = fetch(&mut n);
    assert_eq!(hs, [(String::from("Accept"), String::from(UPSTREAM_ACCEPT))]);
    n.internet_answer(3 * MS, &failed(id, Failure::Refused));
    assert!(n.take_requests().is_empty());
    let (head, _) = split(&read_answer(&mut n, 1080, get.len(), next, 3 * MS));
    assert!(head.starts_with("HTTP/1.1 502 Bad Gateway\r\n"), "{head}");
}

/// A page of exactly the port's bound passes whole, also across a save; one octet more gets the gateway's "too large".
#[test]
fn a_page_of_the_ports_bound_passes_and_one_past_it_is_too_large() {
    let mut n = net();
    let get = b"GET http://example.test/big HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let next = send(&mut n, 1090, get);
    let (id, _, _) = fetch(&mut n);
    let big: Vec<u8> = (0..PAGE_MAX).map(|k| (k % 251) as u8).collect();
    n.internet_answer(
        3 * MS,
        &page(id, "http://example.test/big", "application/octet-stream", &big),
    );
    let saved = ngfxe_emu_state::save("net.ip", &mut n).unwrap_or_else(|e| panic!("{}", e.why));
    let mut twin = Network::new(HZ, b"Test Net", Services::default());
    ngfxe_emu_state::load("net.ip", &mut twin, &saved).unwrap_or_else(|e| panic!("{}", e.why));
    let (head, body) = split(&read_answer(&mut n, 1090, get.len(), next, 3 * MS));
    assert!(head.contains(&format!("\r\nContent-Length: {PAGE_MAX}\r\n")), "{head}");
    assert!(body == big, "the page whole");
    let next = send(&mut n, 1091, get);
    let (id, _, _) = fetch(&mut n);
    let mut more = big;
    more.push(0);
    n.internet_answer(
        4 * MS,
        &page(id, "http://example.test/big", "application/octet-stream", &more),
    );
    let (head, body) = split(&read_answer(&mut n, 1091, get.len(), next, 4 * MS));
    // the test's request names no type, as an app's
    assert!(head.starts_with("HTTP/1.1 502 Bad Gateway\r\n"), "{head}");
    assert!(String::from_utf8_lossy(&body).contains("too large for the phone"));
}

/// A page goes in pieces, its length not named, to a browser of HTML that shows pictures (the 9500's `Accept`), with
/// the content adapted or served, the operator's own pages too. Everything else names its length: the same browser's
/// pictures and files, its pages asked in HTTP/1.0, a browser of XHTML's pages. The same after a save and a load.
#[test]
fn a_browser_of_html_is_not_told_a_pages_length() {
    const RA2: &str =
        "application/vnd.oma.drm.message, text/html, image/png, image/jpeg, image/gif, image/x-xbitmap, */*";
    const XHTML: &str = "application/vnd.wap.xhtml+xml, text/html, image/gif";
    let html = format!(
        "<html><body><p>{}</p><img src=\"/a.gif\"></body></html>",
        "word ".repeat(300)
    );
    let html = html.as_bytes();
    // a picture of one pixel, as the gateway converts it
    let gif = &b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;"[..];
    let sis = &b"a file"[..];
    let mut port = 1200;
    for content in [Content::Served, Content::Adapted] {
        for (url, accept, version, sent, in_pieces) in [
            ("http://example.test/", RA2, "1.1", Some(("text/html", html)), true),
            ("http://example.test/", RA2, "1.0", Some(("text/html", html)), false),
            ("http://example.test/a.gif", RA2, "1.1", Some(("image/gif", gif)), false),
            (
                "http://example.test/a.sis",
                RA2,
                "1.1",
                Some(("application/vnd.symbian.install", sis)),
                false,
            ),
            ("http://example.test/", XHTML, "1.1", Some(("text/html", html)), false),
            ("http://home.operator/", RA2, "1.1", None, true),
            ("http://home.operator/", RA2, "1.0", None, false),
            ("http://home.operator/", XHTML, "1.1", None, false),
        ] {
            let services = || Services {
                content,
                ..Services::default()
            };
            let mut n = handset::net_with(services());
            port += 1;
            let get = format!("GET {url} HTTP/{version}\r\nAccept: {accept}\r\nAccept-Charset: UTF-8\r\n\r\n");
            let next = handset::ask_proxy(&mut n, port, get.as_bytes());
            if let Some((kind, body)) = sent {
                let ip = ngfxe_emu_state::save("net.ip", &mut n).unwrap();
                let inet = ngfxe_emu_state::save("net.inet", &mut n.inet).unwrap();
                n = handset::net_with(services());
                ngfxe_emu_state::load("net.ip", &mut n, &ip).unwrap_or_else(|e| panic!("{}", e.why));
                ngfxe_emu_state::load("net.inet", &mut n.inet, &inet).unwrap_or_else(|e| panic!("{}", e.why));
                let (id, ..) = fetch(&mut n);
                n.internet_answer(3 * MS, &page(id, url, kind, body));
            }
            let (head, body) = split(&read_answer(&mut n, port, get.len(), next, 3 * MS));
            let what = format!("{content:?} {url} {accept} {version}: {head}");
            assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{what}");
            assert_eq!(head.contains("\r\nTransfer-Encoding: chunked\r\n"), in_pieces, "{what}");
            let whole = if in_pieces { joined(&body) } else { body };
            let length = format!("\r\nContent-Length: {}\r\n", whole.len());
            assert_eq!(head.contains(&length), !in_pieces, "{what}");
            assert_eq!(head.contains("Content-Length"), !in_pieces, "{what}");
            match sent {
                Some((_, body)) if content == Content::Served || body == sis => assert!(whole == body, "{what}"),
                Some(("image/gif", _)) => {}
                _ => assert!(whole.trim_ascii_end().ends_with(b"</html>"), "{what}"),
            }
        }
    }
}

/// The body whose pieces are `b` (RFC 9112 §7.1), each at most 500 octets, the last one empty.
fn joined(mut b: &[u8]) -> Vec<u8> {
    let mut whole = Vec::new();
    loop {
        let end = b.windows(2).position(|w| w == b"\r\n").expect("a piece's length");
        let n = usize::from_str_radix(std::str::from_utf8(&b[..end]).unwrap(), 16).unwrap();
        assert!(n <= 500 && b[end + 2 + n..].starts_with(b"\r\n"), "{n}");
        whole.extend_from_slice(&b[end + 2..end + 2 + n]);
        b = &b[end + 4 + n..];
        if n == 0 {
            assert!(b.is_empty(), "nothing after the last piece");
            return whole;
        }
    }
}

/// A Symbian phone, told by its `User-Agent`, gets a file as long as it takes, whole, also across a save; one octet
/// more is a page of the gateway's that its browser shows.
#[test]
fn a_symbian_phones_file_may_be_longer() {
    let mut n = net();
    let get = b"GET http://example.test/a.sis HTTP/1.1\r\nHost: example.test\r\nAccept: text/html\r\n\
Accept-Charset: UTF-8\r\nUser-Agent: Phone/1.0 SymbianOS/7.0s Series60/2.0\r\n\r\n";
    let sis = "application/vnd.symbian.install";
    let next = send(&mut n, 1092, get);
    let (id, _, _) = fetch(&mut n);
    let big: Vec<u8> = (0..SYMBIAN_FILE_MAX).map(|k| (k % 251) as u8).collect();
    n.internet_answer(3 * MS, &page(id, "http://example.test/a.sis", sis, &big));
    let saved = ngfxe_emu_state::save("net.ip", &mut n).unwrap_or_else(|e| panic!("{}", e.why));
    let mut twin = Network::new(HZ, b"Test Net", Services::default());
    ngfxe_emu_state::load("net.ip", &mut twin, &saved).unwrap_or_else(|e| panic!("{}", e.why));
    let (head, body) = split(&read_answer(&mut n, 1092, get.len(), next, 3 * MS));
    assert!(
        head.contains(&format!("\r\nContent-Length: {SYMBIAN_FILE_MAX}\r\n")),
        "{head}"
    );
    assert!(body == big, "the file whole");
    let next = send(&mut n, 1093, get);
    let (id, _, _) = fetch(&mut n);
    let mut more = big;
    more.push(0);
    n.internet_answer(4 * MS, &page(id, "http://example.test/a.sis", sis, &more));
    let (head, body) = split(&read_answer(&mut n, 1093, get.len(), next, 4 * MS));
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(String::from_utf8_lossy(&body).contains("This file is too large for the phone."));
}

/// Waiting requests save and load with the phone's headers; the twin asks the host again and answers the same.
#[test]
fn a_waiting_request_survives_a_save_and_a_load() {
    let mut n = net();
    let next = send(&mut n, 1100, GET);
    let r = n.take_requests();
    let ip = ngfxe_emu_state::save("net.ip", &mut n).unwrap();
    let inet = ngfxe_emu_state::save("net.inet", &mut n.inet).unwrap();
    let mut twin = net();
    ngfxe_emu_state::load("net.ip", &mut twin, &ip).unwrap_or_else(|e| panic!("{}", e.why));
    ngfxe_emu_state::load("net.inet", &mut twin.inet, &inet).unwrap_or_else(|e| panic!("{}", e.why));
    assert_eq!(ngfxe_emu_state::save("net.inet", &mut twin.inet).unwrap(), inet);
    assert_eq!(twin.take_requests(), r, "after a load the host is asked again");
    for m in [&mut n, &mut twin] {
        m.internet_answer(
            5,
            &page(r[0].id, "http://example.test/news?id=7&ngfxe-page=1", "text/html", HTML),
        );
    }
    let a = read_answer(&mut n, 1100, GET.len(), next, 5);
    let b = read_answer(&mut twin, 1100, GET.len(), next, 5);
    assert_eq!(a, b, "the twin answers the same");
    assert_eq!(split(&a).1, HTML);
}
