// SPDX-License-Identifier: MPL-2.0

//! The hosted client under the hosted policy against a loopback server in this process (no internet): the guard keeps
//! to the public internet (loopback refused by literal and by name, a name's lookup refused as *no such site*, nothing
//! connected to); a page asked by its address is reached as a name's would be, with no resolver asked (a local
//! gateway's loopback allowed by `127.0.0.1` on its own port); a name rebound between two lookups (DNS rebinding) never
//! reaches the new address; a name's address for the relay is one the guard allows; only a name's allowed addresses are
//! tried; every redirect hop meets the rules (a literal, a private name, ngfxe's own domain, a port outside the
//! policy's); the headers a hosted fetch never sends do not leave.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ngfxe_gateway::HostedClient;
use ngfxe_host_fetch::{
    Guard, Hosted, LIMITS, Limits, Lookup, NetAnswer, NetAsk, NetFailure, NetMethod, NetOutcome, NetRequest,
};
use ngfxe_testkit::http::{Route, serve_routes};

/// A resolver of a fixed table, each name's answers in turn (the last one repeated): a name rebound between lookups.
#[derive(Debug, Default)]
struct Table {
    names: Vec<(&'static str, Vec<Vec<IpAddr>>)>,
    asked: AtomicUsize,
}

impl Lookup for Table {
    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        let k = self.asked.fetch_add(1, Ordering::SeqCst);
        let Some((_, answers)) = self.names.iter().find(|(n, _)| *n == host) else {
            return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such name"));
        };
        Ok(answers[k.min(answers.len() - 1)].clone())
    }
}

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn public() -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(93, 184, 215, 14))
}

fn private() -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))
}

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

fn resolve(id: u32, name: &str) -> NetRequest {
    NetRequest {
        id,
        ask: NetAsk::Resolve { name: name.to_owned() },
    }
}

fn why(a: &NetAnswer) -> NetFailure {
    match &a.outcome {
        NetOutcome::Failed { why, .. } => *why,
        o => panic!("not a failure: {o:?}"),
    }
}

fn detail(a: &NetAnswer) -> String {
    match &a.outcome {
        NetOutcome::Failed { detail, .. } => detail.clone(),
        o => panic!("not a failure: {o:?}"),
    }
}

fn body(a: &NetAnswer) -> Vec<u8> {
    match &a.outcome {
        NetOutcome::Page { body, .. } => body.clone(),
        o => panic!("not a page: {o:?}"),
    }
}

/// Quick bounds: a test's refused connection must not wait out the real ones.
fn quick() -> Limits {
    Limits {
        connect: Duration::from_secs(2),
        time: Duration::from_secs(4),
        ..LIMITS
    }
}

fn policy(port: u16, loopback: bool, names: Vec<(&'static str, Vec<Vec<IpAddr>>)>) -> (Hosted, Arc<Table>) {
    let table = Arc::new(Table {
        names,
        asked: AtomicUsize::new(0),
    });
    let mut h = Hosted::new(Guard {
        own: Vec::new(),
        loopback,
    })
    .refusing(&["ngfxe.com"]);
    h.ports.push(port);
    h.lookup = Some(Arc::clone(&table) as Arc<dyn Lookup>);
    (h, table)
}

/// The hosted client with [`quick`] bounds under `hosted`, and the test's own runtime awaiting its answers, as the
/// gateway's front does.
struct Client {
    client: HostedClient,
    front: tokio::runtime::Runtime,
}

impl Client {
    fn new(hosted: Hosted) -> Client {
        Client {
            client: HostedClient::new(quick(), hosted).expect("the fetches' runtime"),
            front: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        }
    }

    /// The answer to `r`, fetched on the client's runtime.
    fn answer(&self, r: &NetRequest) -> NetAnswer {
        let (f, r) = (self.client.fetcher(), r.clone());
        self.front
            .block_on(self.client.apart(async move { f.answer(&r).await }))
            .expect("the fetch's task")
    }
}

#[test]
fn the_guard_keeps_to_the_public_internet() {
    let (port, seen) = serve_routes(vec![Route::new("/", 200, "", b"local".to_vec())]);
    // the system's resolver: `localhost` resolves to loopback, which the guard refuses
    let mut h = Hosted::new(Guard::default());
    h.ports.push(port);
    let f = Client::new(h);
    let a = f.answer(&get(1, format!("http://127.0.0.1:{port}/"), Vec::new()));
    assert_eq!(why(&a), NetFailure::Blocked, "loopback by its address: {}", detail(&a));
    let a = f.answer(&get(2, format!("http://localhost:{port}/"), Vec::new()));
    assert_eq!(
        why(&a),
        NetFailure::NoSuchName,
        "a name by the addresses it resolves to"
    );
    assert_eq!(detail(&a), "localhost: no such site", "one answer, no word of why");
    assert_eq!(
        why(&f.answer(&get(3, String::from("http://[::1]/"), Vec::new()))),
        NetFailure::Blocked
    );
    assert_eq!(
        why(&f.answer(&get(4, String::from("http://2130706433/"), Vec::new()))),
        NetFailure::Blocked
    );
    let r = f.answer(&resolve(5, "localhost"));
    assert_eq!(
        (why(&r), detail(&r)),
        (NetFailure::NoSuchName, String::from("localhost: no such site"))
    );
    assert_eq!(why(&f.answer(&resolve(6, "127.0.0.1"))), NetFailure::NoSuchName);
    assert!(seen.lock().unwrap().is_empty(), "nothing reached the loopback server");
}

/// A page asked by its address (`http://a.b.c.d/`, as a person types one) is judged by the guard as a name's addresses
/// are, with no resolver asked: a local gateway's loopback reaches the server by `127.0.0.1` on its own port (the
/// policy's ports apply to the public internet only), while another notation of the same address is still refused
/// before anything connects.
#[test]
fn a_page_asked_by_its_address_is_judged_by_the_guard() {
    let (port, seen) = serve_routes(vec![Route::new("/", 200, "", b"by address".to_vec())]);
    // loopback allowed, the port not among the policy's; a resolver that knows no name (asked for none)
    let table = Arc::new(Table {
        names: Vec::new(),
        asked: AtomicUsize::new(0),
    });
    let mut h = Hosted::new(Guard {
        own: Vec::new(),
        loopback: true,
    });
    h.lookup = Some(Arc::clone(&table) as Arc<dyn Lookup>);
    let f = Client::new(h);
    let a = f.answer(&get(1, format!("http://127.0.0.1:{port}/"), Vec::new()));
    assert_eq!(body(&a), b"by address", "{a:?}");
    assert_eq!(
        table.asked.load(Ordering::SeqCst),
        0,
        "no resolver asked for an address"
    );
    for (id, url) in [
        (2, format!("http://127.1:{port}/")),
        (3, format!("http://2130706433:{port}/")),
        (4, format!("http://[::1]:{port}/")),
    ] {
        assert_eq!(
            why(&f.answer(&get(id, url.clone(), Vec::new()))),
            NetFailure::Blocked,
            "{url}"
        );
    }
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "only the page asked by its address reached the server"
    );
}

#[test]
fn a_rebound_name_never_reaches_the_address_it_was_rebound_to() {
    let (port, seen) = serve_routes(vec![Route::new("/", 200, "", b"inside".to_vec())]);
    // first a public address (the name's check), then loopback (the connection's lookup)
    let (h, table) = policy(port, false, vec![("rebind.test", vec![vec![public()], vec![LOOPBACK]])]);
    let f = Client::new(h);
    assert_eq!(f.answer(&resolve(1, "rebind.test")).outcome, NetOutcome::Resolved);
    let a = f.answer(&get(2, format!("http://rebind.test:{port}/"), Vec::new()));
    assert_eq!(
        (why(&a), detail(&a)),
        (NetFailure::NoSuchName, String::from("rebind.test: no such site"))
    );
    assert!(
        table.asked.load(Ordering::SeqCst) >= 2,
        "the connection looked the name up again"
    );
    assert!(
        seen.lock().unwrap().is_empty(),
        "the rebound address was never connected to"
    );
}

/// A name's address for the relay (`NetAsk::Lookup`): the first IPv4 address the guard allows. A name with none, an
/// address literal and a refused domain each get *no such site*, never an address of the server's network.
#[test]
fn a_names_address_is_one_the_guard_allows() {
    let (h, _) = policy(
        80,
        false,
        vec![
            ("mixed.test", vec![vec![private(), public()]]),
            ("inside.test", vec![vec![private(), LOOPBACK]]),
            ("app.ngfxe.com", vec![vec![public()]]),
        ],
    );
    let f = Client::new(h);
    let lookup = |id: u32, name: &str| {
        f.answer(&NetRequest {
            id,
            ask: NetAsk::Lookup { name: name.to_owned() },
        })
    };
    assert_eq!(
        lookup(1, "mixed.test").outcome,
        NetOutcome::Address {
            addr: [93, 184, 215, 14]
        }
    );
    for (id, name) in [
        (2, "inside.test"),
        (3, "127.0.0.1"),
        (4, "app.ngfxe.com"),
        (5, "nowhere.test"),
    ] {
        let a = lookup(id, name);
        assert_eq!(
            (why(&a), detail(&a)),
            (NetFailure::NoSuchName, format!("{name}: no such site")),
            "{name}"
        );
    }
}

#[test]
fn only_the_addresses_the_guard_allows_are_tried() {
    let (port, seen) = serve_routes(vec![Route::new("/", 200, "", b"page".to_vec())]);
    // a private address first: if it were tried, the fetch would reach it or time out at the connect bound
    let (h, _) = policy(port, true, vec![("site.test", vec![vec![private(), LOOPBACK]])]);
    let f = Client::new(h);
    assert_eq!(
        body(&f.answer(&get(1, format!("http://site.test:{port}/"), Vec::new()))),
        b"page"
    );
    assert_eq!(seen.lock().unwrap().len(), 1);
    let (h, _) = policy(port, true, vec![("inside.test", vec![vec![private()]])]);
    let f = Client::new(h);
    assert_eq!(
        why(&f.answer(&get(2, format!("http://inside.test:{port}/"), Vec::new()))),
        NetFailure::NoSuchName
    );
    assert_eq!(why(&f.answer(&resolve(3, "inside.test"))), NetFailure::NoSuchName);
    assert_eq!(why(&f.answer(&resolve(4, "nowhere.test"))), NetFailure::NoSuchName);
}

#[test]
fn every_redirect_hop_meets_the_rules() {
    let to = |loc: String| format!("Location: {loc}\r\n");
    let other = 1u16; // a port the policy does not allow
    let (port, seen) = serve_routes(vec![
        Route::new("/literal", 302, to(String::from("http://10.0.0.1/")), Vec::new()),
        Route::new("/own", 302, to(String::from("http://gw.ngfxe.com/api")), Vec::new()),
        Route::new("/port", 302, to(format!("http://site.test:{other}/")), Vec::new()),
        Route::new("/fine", 302, to(String::from("/page")), Vec::new()),
        Route::new("/page", 200, "", b"page".to_vec()),
    ]);
    let names = vec![
        ("site.test", vec![vec![LOOPBACK]]),
        ("inside.test", vec![vec![private()]]),
    ];
    let (h, _) = policy(port, true, names);
    let f = Client::new(h);
    let base = format!("http://site.test:{port}");
    let a = f.answer(&get(1, format!("{base}/literal"), Vec::new()));
    assert_eq!(why(&a), NetFailure::Blocked, "{}", detail(&a));
    let a = f.answer(&get(2, format!("{base}/own"), Vec::new()));
    assert_eq!(
        (why(&a), detail(&a)),
        (
            NetFailure::Blocked,
            String::from("gw.ngfxe.com: ngfxe's own hosts are not fetched")
        )
    );
    let a = f.answer(&get(3, format!("{base}/port"), Vec::new()));
    assert_eq!(why(&a), NetFailure::Blocked, "{}", detail(&a));
    assert_eq!(body(&f.answer(&get(4, format!("{base}/fine"), Vec::new()))), b"page");
    let a = f.answer(&get(5, format!("http://inside.test:{port}/"), Vec::new()));
    assert_eq!(why(&a), NetFailure::NoSuchName);
    let a = f.answer(&get(6, String::from("http://ngfxe.com/"), Vec::new()));
    assert_eq!(why(&a), NetFailure::Blocked, "refused by name before any lookup");
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.len(),
        5,
        "the four redirects and /page; nothing past a refused hop: {seen:?}"
    );
}

#[test]
fn proxies_and_hop_by_hop_headers_never_leave() {
    let (port, seen) = serve_routes(vec![Route::new("/", 200, "", b"page".to_vec())]);
    let (h, _) = policy(port, true, vec![("site.test", vec![vec![LOOPBACK]])]);
    let f = Client::new(h);
    let headers = [
        ("User-Agent", "Phone/2.0 Profile/MIDP-1.0"),
        ("X-Forwarded-For", "10.0.0.9"),
        ("CF-Connecting-IP", "10.0.0.9"),
        ("Via", "1.1 proxy"),
        ("Proxy-Authorization", "Basic eA=="),
        ("Upgrade", "h2c"),
        ("X-Wap-Profile", "\"http://uaprof.example/phone.xml\""),
    ]
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .to_vec();
    assert_eq!(
        body(&f.answer(&get(1, format!("http://site.test:{port}/"), headers))),
        b"page"
    );
    let head = seen.lock().unwrap()[0].head.to_ascii_lowercase();
    assert!(
        head.contains("user-agent: phone/2.0") && head.contains("x-wap-profile:"),
        "{head}"
    );
    for h in [
        "x-forwarded-for",
        "cf-connecting-ip",
        "via:",
        "proxy-authorization",
        "upgrade:",
    ] {
        assert!(!head.contains(h), "{h} left: {head}");
    }
}
