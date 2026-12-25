// SPDX-License-Identifier: MPL-2.0

//! The internet port against a scripted handset and a canned internet, with no network: each request is answered here
//! with a fixed page, a redirect, a failure or nothing (the gateway's timeout).

#[path = "support/handset.rs"]
mod handset;

use handset::{DECK, HZ, MS, ask_proxy, datagrams, dns_query, invoke, net, page, read_answer, segments, udp};
use ngfxe_ipnet::inet::{Answer, Ask, Failure, Method, Outcome, PENDING_MAX, UPSTREAM_ACCEPT, WAIT_MS};
use ngfxe_ipnet::{GATEWAY, Network, Services};

/// A browser's request: its types and its `Accept-Charset`, as every phone's browser sends them.
const GET: &[u8] = b"GET http://example.test/ HTTP/1.1\r\nHost: example.test\r\nAccept: text/vnd.wap.wml, \
application/vnd.wap.xhtml+xml\r\nAccept-Charset: ISO-8859-1, UTF-8;q=0.800\r\nUser-Agent: Phone/2.0 \
Profile/MIDP-1.0\r\nAccept-Encoding: gzip\r\n\r\n";

#[test]
fn a_page_through_the_proxy_comes_from_the_host() {
    let mut n = net();
    let next = ask_proxy(&mut n, 1026, GET);
    let acks = segments(&mut n);
    assert!(
        acks.iter().all(|(_, _, _, d)| d.is_empty()),
        "nothing written while the internet is asked"
    );
    let r = n.take_requests();
    assert_eq!(r.len(), 1);
    let Ask::Fetch {
        method,
        url,
        headers,
        body,
    } = &r[0].ask
    else {
        panic!("{r:?}")
    };
    assert_eq!(
        (method, &url[..], body.len()),
        (&Method::Get, &b"http://example.test/"[..], 0)
    );
    let names: Vec<&[u8]> = headers.iter().map(|(k, _)| &k[..]).collect();
    assert_eq!(
        names,
        [&b"User-Agent"[..], b"Accept"],
        "the phone's User-Agent, the gateway's Accept; never the phone's Accept-Encoding"
    );
    assert_eq!(headers[1].1, UPSTREAM_ACCEPT.as_bytes(), "what the content rules read");
    assert!(n.take_requests().is_empty(), "each request once");
    assert!(n.internet_answer(
        5 * MS,
        &page(r[0].id, "https://example.test/", "text/vnd.wap.wml", DECK)
    ));
    let got = read_answer(&mut n, 1026, GET.len(), next, 5 * MS);
    let s = String::from_utf8_lossy(&got);
    assert!(
        s.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/vnd.wap.wml; charset=utf-8\r\n"),
        "{s}"
    );
    assert!(s.contains("A canned deck."), "the deck passed (the content rules): {s}");
    assert!(
        !n.internet_answer(6 * MS, &page(r[0].id, "http://example.test/", "text/plain", b"x")),
        "once"
    );
    assert_eq!((n.inet.n_pages, n.inet.n_late), (1, 1));
}

/// A Java app's request (`Accept: */*` and no `Accept-Charset`, as the 6220's `HttpConnection` asks) gets its answer
/// as served, not made into a page.
#[test]
fn a_java_apps_request_is_answered_as_served() {
    let mut n = net();
    let get = b"GET http://example.test/get HTTP/1.1\r\nHost: example.test\r\nAccept: */*\r\nPragma: no-cache\r\n\
User-Agent: Phone/2.0 Profile/MIDP-1.0\r\n\r\n";
    let next = ask_proxy(&mut n, 1050, get);
    let _ = segments(&mut n);
    let id = n.take_requests()[0].id;
    assert!(n.internet_answer(
        3 * MS,
        &page(id, "http://example.test/get", "text/plain", b"ngfxe get\n")
    ));
    let s = String::from_utf8_lossy(&read_answer(&mut n, 1050, get.len(), next, 3 * MS)).into_owned();
    assert!(s.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n"), "{s}");
    assert!(s.ends_with("\r\n\r\nngfxe get\n"), "{s}");
}

/// A tone reaches the phone as the site served it with the content adapted, though the browser's `Accept` names no tone;
/// a file past what the phone takes is a page that says so, longer for a Symbian phone.
#[test]
fn a_file_is_passed_as_far_as_the_phone_takes_it() {
    let mut n = net();
    let long = vec![7u8; 300 * 1024];
    let ask = |n: &mut _, port, agent: &str, body: &[u8]| {
        let get = format!(
            "GET http://example.test/a.mid HTTP/1.1\r\nHost: example.test\r\nAccept: text/html\r\n\
Accept-Charset: UTF-8\r\nUser-Agent: {agent}\r\n\r\n"
        );
        let next = ask_proxy(n, port, get.as_bytes());
        let _ = segments(n);
        let id = n.take_requests()[0].id;
        n.internet_answer(3 * MS, &page(id, "http://example.test/a.mid", "audio/midi", body));
        handset::split(&read_answer(n, port, get.len(), next, 3 * MS))
    };
    let (head, body) = ask(&mut n, 1060, "Phone/2.0 Profile/MIDP-1.0", b"MThd");
    assert!(
        head.starts_with("HTTP/1.1 200 OK\r\nContent-Type: audio/midi\r\n"),
        "{head}"
    );
    assert_eq!(body, b"MThd");
    let (head, body) = ask(&mut n, 1061, "Phone/2.0 Profile/MIDP-1.0", &long);
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(String::from_utf8_lossy(&body).contains("This file is too large for the phone."));
    let (head, body) = ask(&mut n, 1062, "Phone/1.0 SymbianOS/7.0s Series60/2.0", &long);
    assert!(head.contains("\r\nContent-Type: audio/midi\r\n"), "{head}");
    assert!(body == long, "the file whole");
}

/// A file served with a type that says nothing of it reaches the phone with its name's: a film, a tone behind a query. A
/// type the site gives is kept, whatever the name says; plain text only gives way where the name and the content agree.
#[test]
fn a_file_of_no_type_is_told_by_its_name() {
    const FILM: &[u8] = b"\x00\x00\x00\x18ftyp3gp4";
    const TONE: &[u8] = b"MThd\x00\x00\x00\x06";
    const APP: &[u8] = b"MIDlet-1: A, , A\r\nMIDlet-Name: A\r\n";
    const CARD: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:A\r\nEND:VCARD\r\n";
    const ENTRY: &[u8] = b"BEGIN:VCALENDAR\r\nVERSION:1.0\r\nEND:VCALENDAR\r\n";
    const WORDS: &[u8] = b"About MIDlet-Name: and BEGIN:VCARD";
    const PAGE: &str = "application/vnd.wap.xhtml+xml";
    let rows: [(&str, &str, &[u8], &str); 17] = [
        ("clip.3gp", "application/octet-stream", FILM, "video/3gpp"),
        ("tune.mid?id=7", "", TONE, "audio/midi"),
        // plain text: the name and the content agree
        ("tune.mid", "text/plain", TONE, "audio/midi"),
        (
            "a.JAD",
            "text/plain; charset=utf-8",
            APP,
            "text/vnd.sun.j2me.app-descriptor",
        ),
        ("a.vcf", "text/plain", CARD, "text/x-vcard"),
        ("a.vcs", "text/plain", ENTRY, "text/x-vcalendar"),
        ("a.ics", "text/plain", ENTRY, "text/calendar"),
        // the name alone
        ("tune.mid", "text/plain", WORDS, PAGE),
        ("a.jad", "text/plain", WORDS, PAGE),
        ("a.vcf", "text/plain", WORDS, PAGE),
        ("a.vcs", "text/plain", WORDS, PAGE),
        // the content alone
        ("a.txt", "text/plain", APP, PAGE),
        ("b.txt", "text/plain", CARD, PAGE),
        ("c.txt", "text/plain", ENTRY, PAGE),
        // a type the site gives
        ("tune.mid", "audio/x-midi", b"MThd", "audio/x-midi"),
        ("tune.mid", "video/3gpp", FILM, "video/3gpp"),
        ("a.jad", "text/html", APP, PAGE),
    ];
    for (path, served, body, told) in rows {
        let (mut n, port) = (net(), 1070);
        let url = format!("http://example.test/{path}");
        let get = format!(
            "GET {url} HTTP/1.1\r\nHost: example.test\r\nAccept: application/vnd.wap.xhtml+xml, text/html\r\n\
Accept-Charset: UTF-8\r\nUser-Agent: Phone/2.0 Profile/MIDP-1.0\r\n\r\n"
        );
        let next = ask_proxy(&mut n, port, get.as_bytes());
        let _ = segments(&mut n);
        let id = n.take_requests()[0].id;
        n.internet_answer(3 * MS, &page(id, &url, served, body));
        let (head, _) = handset::split(&read_answer(&mut n, port, get.len(), next, 3 * MS));
        assert!(
            head.contains(&format!("\r\nContent-Type: {told}")),
            "{path} served as {served}: {head}"
        );
    }
}

#[test]
fn a_redirect_to_another_page_is_the_phones_to_follow() {
    let mut n = net();
    let next = ask_proxy(&mut n, 1027, GET);
    let _ = segments(&mut n);
    let id = n.take_requests()[0].id;
    n.internet_answer(3 * MS, &page(id, "https://example.test/en/", "text/vnd.wap.wml", DECK));
    let s = String::from_utf8_lossy(&read_answer(&mut n, 1027, GET.len(), next, 3 * MS)).into_owned();
    assert!(s.starts_with("HTTP/1.1 302 Found\r\n"), "{s}");
    assert!(s.contains("\r\nLocation: http://example.test/en/\r\n"), "{s}");
}

#[test]
fn failures_and_the_gateways_own_timeout_are_pages() {
    let mut n = net();
    let next = ask_proxy(&mut n, 1028, GET);
    let _ = segments(&mut n);
    let id = n.take_requests()[0].id;
    n.internet_answer(
        3 * MS,
        &Answer {
            id,
            outcome: Outcome::Failed {
                why: Failure::NoSuchName,
                detail: b"example.test: no such name".to_vec(),
            },
        },
    );
    let s = String::from_utf8_lossy(&read_answer(&mut n, 1028, GET.len(), next, 3 * MS)).into_owned();
    assert!(
        s.starts_with("HTTP/1.1 502 Bad Gateway\r\n") && s.contains("There is no site of this name."),
        "{s}"
    );

    // no answer: the gateway's 504 when the wait runs out; a late answer is dropped
    let next = ask_proxy(&mut n, 1029, GET);
    let _ = segments(&mut n);
    let id = n.take_requests()[0].id;
    let due = n.inet.next_due(MS).unwrap();
    assert_eq!(due, 2 + WAIT_MS * MS);
    assert!(n.next_due().is_some_and(|d| d <= due));
    n.poll(due);
    let s = String::from_utf8_lossy(&read_answer(&mut n, 1029, GET.len(), next, due)).into_owned();
    assert!(s.starts_with("HTTP/1.1 504 Gateway Timeout\r\n"), "{s}");
    assert!(!n.internet_answer(due + MS, &page(id, "http://example.test/", "text/plain", b"late")));
    assert_eq!(n.inet.n_timeouts, 1);
}

#[test]
fn a_full_table_answers_busy_at_once() {
    let mut n = net();
    for k in 0..PENDING_MAX {
        n.input(1, &udp(53, 1025, &dns_query(k as u16, &format!("n{k}.test"))));
    }
    assert_eq!(n.take_requests().len(), PENDING_MAX);
    let next = ask_proxy(&mut n, 3000, GET);
    let s = String::from_utf8_lossy(&read_answer(&mut n, 3000, GET.len(), next, 3)).into_owned();
    assert!(s.starts_with("HTTP/1.1 503 Service Unavailable\r\n"), "{s}");
    assert_eq!(n.inet.n_busy, 1);
}

#[test]
fn without_the_option_the_proxy_says_not_connected() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    let next = ask_proxy(&mut n, 1030, GET);
    assert!(n.take_requests().is_empty());
    let s = String::from_utf8_lossy(&read_answer(&mut n, 1030, GET.len(), next, 3)).into_owned();
    assert!(
        s.starts_with("HTTP/1.1 502 Bad Gateway\r\n") && s.contains("not connected"),
        "{s}"
    );
}

#[test]
fn a_name_on_the_internet_is_asked_then_kept() {
    let mut n = net();
    n.input(1, &udp(53, 1025, &dns_query(0, "example.test")));
    assert!(datagrams(&mut n).is_empty(), "the host is asked first");
    // the resolver asks again meanwhile: the newest query waits in the first's place
    n.input(2, &udp(53, 1025, &dns_query(1, "example.test")));
    let r = n.take_requests();
    assert_eq!(r.len(), 1);
    assert_eq!(
        r[0].ask,
        Ask::Resolve {
            name: b"example.test".to_vec()
        }
    );
    n.internet_answer(
        3,
        &Answer {
            id: r[0].id,
            outcome: Outcome::Resolved,
        },
    );
    let d = datagrams(&mut n);
    assert_eq!(d.len(), 1);
    assert_eq!(&d[0][..4], &[0, 1, 0x85, 0x80], "the newest query's id; RA");
    assert_eq!(&d[0][d[0].len() - 4..], &GATEWAY, "the operator's gateway fetches it");
    // kept: answered at once
    n.input(4, &udp(53, 1025, &dns_query(2, "EXAMPLE.test")));
    assert!(n.take_requests().is_empty());
    assert_eq!(datagrams(&mut n).len(), 1);
    // a name that does not exist: no such name, kept too
    n.input(5, &udp(53, 1025, &dns_query(3, "nowhere.test")));
    let id = n.take_requests()[0].id;
    n.internet_answer(
        6,
        &Answer {
            id,
            outcome: Outcome::Failed {
                why: Failure::NoSuchName,
                detail: Vec::new(),
            },
        },
    );
    let d = datagrams(&mut n);
    assert_eq!(d[0][3] & 0x0F, 3, "NXDOMAIN");
    // any other failure: a server failure, not kept
    n.input(7, &udp(53, 1025, &dns_query(4, "slow.test")));
    let id = n.take_requests()[0].id;
    n.internet_answer(
        8,
        &Answer {
            id,
            outcome: Outcome::Failed {
                why: Failure::Timeout,
                detail: Vec::new(),
            },
        },
    );
    assert_eq!(datagrams(&mut n)[0][3] & 0x0F, 2, "SERVFAIL");
    n.input(9, &udp(53, 1025, &dns_query(5, "slow.test")));
    assert_eq!(n.take_requests().len(), 1, "asked again");
}

#[test]
fn a_wsp_get_is_held_on_then_answered_with_a_compiled_deck() {
    let mut n = net();
    // Connect with a User-Agent (0xA9) and an Accept (0x80 0x94) in its headers
    let mut hs = vec![0xA9];
    hs.extend_from_slice(b"Phone/1.0\0");
    hs.extend_from_slice(&[0x80, 0x94]);
    let mut connect = vec![0x01, 0x10, 0x00, hs.len() as u8];
    connect.extend_from_slice(&hs);
    let uri = b"http://example.test/";
    let mut get = vec![0x40, uri.len() as u8];
    get.extend_from_slice(uri);
    // RM-37's first datagram: the Connect and the Get concatenated
    let (a, b) = (invoke(1, &connect), invoke(2, &get));
    let mut d = vec![0x00, a.len() as u8];
    d.extend_from_slice(&a);
    d.push(b.len() as u8);
    d.extend_from_slice(&b);
    n.input(1, &udp(9201, 49152, &d));
    let out = datagrams(&mut n);
    assert_eq!(out.len(), 2, "{out:02X?}");
    assert_eq!(out[0][3], 0x02, "the gateway's ConnectReply, the Connect first");
    assert_eq!(out[1], [0x18, 0x80, 0x02], "a hold-on Ack for the Get");
    let r = n.take_requests();
    let Ask::Fetch { url, headers, .. } = &r[0].ask else {
        panic!()
    };
    assert_eq!(&url[..], uri);
    assert_eq!(
        headers[0],
        (b"User-Agent".to_vec(), b"Phone/1.0".to_vec()),
        "the session's"
    );
    assert_eq!(headers[1], (b"Accept".to_vec(), UPSTREAM_ACCEPT.as_bytes().to_vec()));
    // the Invoke again while it waits: the Ack again, no second request
    let mut again = b.clone();
    again[0] |= 1;
    n.input(2, &udp(9201, 49152, &again));
    assert_eq!(datagrams(&mut n), [vec![0x18, 0x80, 0x02]]);
    assert!(n.take_requests().is_empty());
    n.internet_answer(3, &page(r[0].id, "http://example.test/", "text/vnd.wap.wml", DECK));
    let res = &datagrams(&mut n)[0];
    assert_eq!(
        &res[..7],
        &[0x16, 0x80, 0x02, 0x04, 0x20, 0x01, 0x94],
        "Result: Reply 200, wmlc"
    );
    assert_eq!(&res[7..11], &[0x03, 0x04, 0x6A, 0x00], "a WBXML deck");
    // kept until the Ack: the Invoke again gets the Result again, from the gateway
    n.input(4, &udp(9201, 49152, &again));
    assert_eq!(datagrams(&mut n)[0][0], 0x17);
    n.input(5, &udp(9201, 49152, &[0x18, 0x00, 0x02]));
    assert!(!n.wap.trans.iter().any(|t| t.active && t.tid == 2), "ended by the Ack");
}

#[test]
fn a_connectionless_get_is_answered_by_its_transaction_octet() {
    let mut n = net();
    let uri = b"http://example.test/t";
    let mut d = vec![0x07, 0x40, uri.len() as u8];
    d.extend_from_slice(uri);
    // a browser's request names its types: Accept application/vnd.wap.wmlc
    d.extend_from_slice(&[0x80, 0x94]);
    n.input(1, &udp(9200, 49153, &d));
    assert!(datagrams(&mut n).is_empty());
    let id = n.take_requests()[0].id;
    n.internet_answer(2, &page(id, "http://example.test/t", "text/plain", b"hello\nworld\n"));
    let r = &datagrams(&mut n)[0];
    assert_eq!(
        &r[..5],
        &[0x07, 0x04, 0x20, 0x01, 0x94],
        "a Reply by the TID, a card of the text"
    );
}

#[test]
fn a_waiting_request_survives_a_save_and_a_load() {
    let mut n = net();
    let next = ask_proxy(&mut n, 1031, GET);
    let _ = segments(&mut n);
    let r = n.take_requests();
    let ip = ngfxe_emu_state::save("net.ip", &mut n).unwrap();
    let inet = ngfxe_emu_state::save("net.inet", &mut n.inet).unwrap();
    let mut twin = net();
    ngfxe_emu_state::load("net.ip", &mut twin, &ip).unwrap_or_else(|e| panic!("{}", e.why));
    ngfxe_emu_state::load("net.inet", &mut twin.inet, &inet).unwrap_or_else(|e| panic!("{}", e.why));
    assert_eq!(
        ngfxe_emu_state::save("net.inet", &mut twin.inet).unwrap(),
        inet,
        "the twin saves the same section"
    );
    assert_eq!(twin.take_requests(), r, "after a load the host is asked again");
    for m in [&mut n, &mut twin] {
        m.internet_answer(5, &page(r[0].id, "http://example.test/", "text/vnd.wap.wml", DECK));
    }
    let a = read_answer(&mut n, 1031, GET.len(), next, 5);
    let b = read_answer(&mut twin, 1031, GET.len(), next, 5);
    assert_eq!(a, b, "the twin answers the same");
    // a section that names too many requests is refused
    let mut bad = inet.clone();
    bad[..4].copy_from_slice(&(PENDING_MAX as u32 + 1).to_le_bytes());
    let mut t2 = Network::new(HZ, b"x", Services::default());
    assert!(ngfxe_emu_state::load("net.inet", &mut t2.inet, &bad).is_err());
}

/// Sends a Connect, then a class 2 Get of `uri` in a WTP Invoke; returns the request's id.
fn wsp_session_get(n: &mut Network, uri: &[u8]) -> u32 {
    let connect = [0x01u8, 0x10, 0x00, 0x00];
    n.input(1, &udp(9201, 49154, &invoke(1, &connect)));
    let _ = datagrams(n);
    n.input(2, &udp(9201, 49154, &[0x18, 0x00, 0x01])); // the ConnectReply acknowledged
    let mut get = vec![0x40, uri.len() as u8];
    get.extend_from_slice(uri);
    n.input(3, &udp(9201, 49154, &invoke(2, &get)));
    assert_eq!(datagrams(n), [vec![0x18, 0x80, 0x02]], "held on");
    n.take_requests()[0].id
}

#[test]
fn a_long_page_goes_to_a_wsp_browser_in_segments() {
    let mut n = net();
    let id = wsp_session_get(&mut n, b"http://example.test/long");
    let mut text = String::new();
    for k in 0..300 {
        text.push_str(&format!("Line {k} of a long plain text page.\n\n"));
    }
    n.internet_answer(4, &page(id, "http://example.test/long", "text/plain", text.as_bytes()));
    let out = datagrams(&mut n);
    // a page past one packet goes as a group of segments (WAP-224 §7.14): the Result, then Segmented Results
    assert!(out.len() >= 2, "{}", out.len());
    assert_eq!((out[0][0] >> 3) & 0x0F, 2, "a Result first");
    assert_eq!((out[1][0] >> 3) & 0x0F, 6, "then a Segmented Result");
    assert_eq!(&out[0][3..5], &[0x04, 0x20], "Reply 200");
}

/// A browser that does not re-assemble gets a long page in parts its session takes, the Reply's head counted, each in
/// one datagram; each part's Next asks for the one after it, up to the last, and no line of the page is lost. So does a
/// connectionless browser, which takes the default size.
#[test]
fn a_long_page_goes_in_parts_the_session_takes() {
    let mut text = String::new();
    for k in 0..300 {
        text.push_str(&format!("Line {k} of a long plain text page.\n\n"));
    }
    for (size, takes) in [(Some(2_800usize), 2_800usize), (None, 1_400)] {
        let mut n = net();
        // the Connect's Client-SDU-Size, as a uintvar, and Accept (compiled WML); the connectionless browser sends no
        // Connect and names its Accept in each Get
        if let Some(s) = size {
            let (hi, lo) = (0x80 | (s >> 7) as u8, (s & 0x7F) as u8);
            let connect = [0x01, 0x10, 0x04, 0x02, 0x03, 0x80, hi, lo, 0x80, 0x94];
            n.input(
                1,
                &udp(9201, 49154, &[&[0x0E, 0x00, 0x01, 0x12][..], &connect].concat()),
            );
            let _ = datagrams(&mut n);
            n.input(2, &udp(9201, 49154, &[0x18, 0x00, 0x01]));
        }
        let mut url = String::from("http://example.test/long");
        let (mut seen, mut parts) = (String::new(), 0u8);
        loop {
            parts += 1;
            let accept: &[u8] = if size.is_some() { &[] } else { &[0x80, 0x94] };
            let get = [&[0x40, url.len() as u8][..], url.as_bytes(), accept].concat();
            let reply = if size.is_some() {
                let tid = parts + 1;
                n.input(3, &udp(9201, 49154, &[&[0x0E, 0x00, tid, 0x12][..], &get].concat()));
                assert_eq!(datagrams(&mut n), [vec![0x18, 0x80, tid]], "held on");
                let id = n.take_requests()[0].id;
                n.internet_answer(4, &page(id, "http://example.test/long", "text/plain", text.as_bytes()));
                let out = datagrams(&mut n);
                assert_eq!((out.len(), out[0][0]), (1, 0x16), "one Result, GTR and TTR");
                n.input(5, &udp(9201, 49154, &[0x18, 0x00, tid]));
                out[0][3..].to_vec()
            } else {
                n.input(3, &udp(9200, 49155, &[&[parts][..], &get].concat()));
                let id = n.take_requests()[0].id;
                n.internet_answer(4, &page(id, "http://example.test/long", "text/plain", text.as_bytes()));
                let out = datagrams(&mut n);
                assert_eq!((out.len(), out[0][0]), (1, parts), "one Reply under its transaction id");
                out[0].clone()
            };
            assert!(reply.len() <= takes, "part {parts}: {} octets", reply.len());
            let deck = String::from_utf8_lossy(&reply).into_owned();
            seen.push_str(&deck);
            let next = format!("example.test/long?ngfxe-page={parts}\0");
            if !deck.contains(&next) {
                break;
            }
            url = format!("http://example.test/long?ngfxe-page={parts}");
        }
        assert!(parts > 3, "{parts}");
        assert!((0..300).all(|k| seen.contains(&format!("Line {k} of"))), "every line");
    }
}

#[test]
fn the_gateway_keeps_the_sites_cookies_and_its_page_parameter() {
    let mut n = net();
    let get = b"GET http://example.test/news?id=7&ngfxe-page=1 HTTP/1.1\r\nHost: example.test\r\nAccept: \
application/vnd.wap.xhtml+xml\r\nAccept-Charset: UTF-8\r\n\r\n";
    let next = ask_proxy(&mut n, 1040, get);
    let _ = segments(&mut n);
    let r = n.take_requests();
    let Ask::Fetch { url, headers, .. } = &r[0].ask else {
        panic!()
    };
    assert_eq!(
        &url[..],
        b"http://example.test/news?id=7",
        "the gateway's parameter taken off"
    );
    assert!(!headers.iter().any(|(k, _)| k == b"Cookie"), "no cookie yet");
    assert_eq!(n.inet.pending[0].page, 1, "the page kept with the request");
    let mut a = page(r[0].id, "https://example.test/news?id=7", "text/plain", b"one\n\ntwo\n");
    if let Outcome::Page { set_cookies, .. } = &mut a.outcome {
        set_cookies.push(b"sid=abc; Path=/; Secure".to_vec());
    }
    n.internet_answer(5, &a);
    let s = String::from_utf8_lossy(&read_answer(&mut n, 1040, get.len(), next, 5)).into_owned();
    assert!(
        s.starts_with("HTTP/1.1 200 OK\r\n") && !s.contains("sid="),
        "the phone never sees a cookie: {s}"
    );
    assert_eq!(n.jar.cookies.len(), 1, "the jar keeps it");
    // the site moved http:// to https://: later requests go over https:// with its secure cookie
    let get2 = b"GET http://example.test/more HTTP/1.1\r\nHost: example.test\r\n\r\n";
    let _ = ask_proxy(&mut n, 1041, get2);
    let _ = segments(&mut n);
    let r = n.take_requests();
    let Ask::Fetch { url, headers, .. } = &r[0].ask else {
        panic!()
    };
    assert_eq!(&url[..], b"https://example.test/more");
    assert!(
        headers.contains(&(b"Cookie".to_vec(), b"sid=abc".to_vec())),
        "{headers:?}"
    );
}
