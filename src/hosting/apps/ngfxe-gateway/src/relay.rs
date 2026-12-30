// SPDX-License-Identifier: MPL-2.0

//! The relay's WebSocket: a web page's phone's own connections (a Java app's `socket://` and `datagram://`) carried to
//! the internet. Served only with `NGFXE_GW_RELAY=on`: it relays the listed ports of any public address from the
//! server's address.
//!
//! The route: `GET /api/relay/v1` with `Upgrade: websocket` (RFC 6455, `ngfxe-ws`) and the subprotocol [`PROTOCOL`].
//! Its checks before the upgrade are the internet route's: method and path; the `Origin`, exactly the app's and
//! required (a WebSocket has no preflight, so the origin is its CSRF guard); a blocked client; the gate's cookie; then
//! the handshake's headers, the client's rate and the relay's sockets ([`crate::limits`]). Each refusal is a plain HTTP
//! answer before the upgrade (`400`, `403`, `404`, `405`, `426`, `429` with `Retry-After`). Off, the path is unknown
//! (`404`) and `GET /api/internet/v1`'s status names no relay. `ngfxe_gw_refusals_total` counts only a block's and a
//! limit's refusal here: a page asks that status at its start and when a socket will not open (the browser hides why),
//! which counts a foreign origin or an old code on the internet route, and no page of the app sends a wrong path,
//! method or handshake.
//!
//! The messages: binary frames only, each one value's canonical bytes (`ngfxe-emu-proto`'s `encode_value`): a
//! [`RelayAsk`] from the page, a [`RelayAnswer`] from the gateway. These are the session's own types, so the page passes
//! them through untranslated. At most [`FRAME_MAX`] a message; a text message closes the socket `1003`, one past the
//! bound `1009`, bytes that do not decode `1007`, a broken frame `1002`. One socket a phone; link ids are the
//! session's.
//!
//! The refusals, before anything opens: the ports the deployment lists (`Config::relay_tcp`, `Config::relay_udp`: the
//! web and mail reading over TCP, no UDP by default); a client's far addresses in the window (`Limiter::admit_far`: a
//! scan's mark; the link is refused, the socket kept); the relay's table (`ngfxe_emu_proto::relay::refusal`: the public
//! internet only, not port 0, not the mail port); and the hosted guard (`ngfxe-host-fetch`'s, without its port rule:
//! the addresses IANA marks not globally reachable, the server's own `NGFXE_GW_OWN`). Each is a `Failed` (*not
//! relayed*) whose words never name an internal address. The phone connects by address (names are resolved by the
//! internet route's `Lookup` under the hosted resolver's rules), so there is no name to rebind.
//!
//! The limits: the session's, per socket ([`crate::far`]: 4 links, 1 MiB each way, 60 s idle, 10 minutes); and the
//! client's, shared with the internet route (each link's opening takes a request of its rate; the octets both ways
//! count in its day and the environment's; a refused, timed-out or blocked opening counts toward its scan pause).
//! Past a client's limit every open link gets `Failed` (*past a limit*) and the socket closes `1013`, its reason ending
//! `try again in N s` ([`wait_reason`]), which the page waits before reopening. UDP also has \[S\]: at most
//! [`DATAGRAMS_PER_S`] datagrams and [`FLOW_OCTETS_PER_S`] octets a second a flow and [`DATAGRAM_MAX`] octets a
//! datagram; the rest is dropped and counted, so the gateway amplifies no flood. A socket with no link and nothing
//! sent for the connections' idle time closes `1000`. A page may be gone without a word (its device asleep, its network
//! lost): the relay pings each page, and one that has answered before and sends nothing for [`PONG_WITHIN_MS`] after a
//! ping is silent. It keeps its place while there is room, for it may come back; when another finds none free, the
//! longest silent makes room ([`crate::limits`]) and its socket closes `1013`. A page that never answered a ping is not
//! judged by them: something on the way may keep them.
//!
//! Back-pressure: a link stops reading its far end while [`crate::far::BACKLOG_MAX`] (64 KiB) of answers wait to be
//! written to the socket ([`crate::far::Backlog`]). The log: one line a link ([`crate::log::Log::link`]), never the
//! octets.
//!
//! The socket is the connection hyper upgraded ([`serve`]): the page's frames are read and the relay's written by
//! separate tasks, each link a task ([`crate::far`]). At the gateway's stop every open link gets `Failed` (*gone*) and
//! the socket closes `1001`. With `NGFXE_GW_INTERNET=canned:DIR` every link opens and echoes (as `ngfxe run
//! --internet-from`; a TCP link to port 80 answers one web request), under the same rules and guard, with no network.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use ngfxe_host_fetch::relay::{RelayAnswer, RelayAsk, RelayFailure};
use ngfxe_ws::{Event, FrameError, Kind, Opcode, Reassembler, close};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::config::Source;
use crate::far::{Answers, Backlog, Far};
use crate::gateway::{BLOCKED, GATE_REFUSED, NOT_THE_APP};
use crate::http::{Head, Response};
use crate::limits::{Failure, Key, Refusal, RefusalKind, Socket};
use crate::log::LinkLine;
use crate::metrics::Metric;
use crate::{Gateway, RELAY_V1};

/// The subprotocol the relay speaks (`Sec-WebSocket-Protocol`), of its wire version 1 (`ngfxe_emu_proto::gateway`'s).
pub(crate) const PROTOCOL: &str = ngfxe_emu_proto::gateway::RELAY_PROTOCOL;

/// A message's octets at most (a `Send` is at most 16 KiB of the phone's octets, `ngfxe_emu_proto::relay::CHUNK_MAX`).
pub(crate) const FRAME_MAX: usize = 32 * 1024;

/// A UDP datagram's octets at most \[S\]: what fits an Ethernet frame's IPv4 and UDP headers.
pub(crate) const DATAGRAM_MAX: usize = 1472;

/// A UDP flow's datagrams a second at most \[S\].
pub(crate) const DATAGRAMS_PER_S: u32 = 20;

/// A UDP flow's octets a second at most \[S\].
pub(crate) const FLOW_OCTETS_PER_S: usize = 64 * 1024;

/// How long the page has to answer the relay's close before the connection is ended \[S\], so a page that never answers
/// does not hold the connection and its place among the relay's sockets.
pub(crate) const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// A close for a policy's sake (RFC 6455 §7.4.1): the client is blocked.
const POLICY: u16 = 1008;

/// The relay pings the page as its socket opens and then this often, ms \[S\]: under the edge's idle close (about 100 s).
pub(crate) const PING_EVERY_MS: u64 = 30_000;

/// A page that answers pings has this long for one before it is silent, ms \[S\]: more than a phone's change of network
/// takes.
pub(crate) const PONG_WITHIN_MS: u64 = 20_000;

/// The page's pings answered a second at most \[S\]; past them a ping goes unanswered, as RFC 6455 §5.5.3 allows.
pub(crate) const PONGS_PER_S: u32 = 4;

/// An upgrade admitted: what the session needs of the request.
#[derive(Debug)]
pub(crate) struct Upgrade {
    /// The handshake's `Sec-WebSocket-Accept`.
    pub accept: String,
    /// The client's key (its address or /64, maybe the edge's; its network).
    pub client: Key,
    /// Its address (the abuse store's, when it trips an abuse limit).
    pub address: std::net::IpAddr,
    /// Its place among the relay's sockets.
    pub socket: Socket,
}

/// A request for the relay's WebSocket (`GET /api/relay/v1`), checked in the order the module docs give: the upgrade
/// admitted, or the refusal to write.
///
/// # Errors
///
/// The refusal: a plain HTTP answer (its request has no body: the connection closes after it).
pub(crate) fn upgrade(gw: &Gateway, head: &Head, peer: std::net::IpAddr) -> Result<Upgrade, Response> {
    let cors = gw.is_app(head);
    let refuse = |r: Response| gw.finish(r, cors);
    if !gw.config().relay || head.path() != RELAY_V1 {
        return Err(refuse(Response::plain(404, "no such path")));
    }
    if head.method != "GET" {
        return Err(refuse(
            Response::plain(405, "the relay's socket is opened by GET").with("Allow", "GET"),
        ));
    }
    // the one app origin, required: a WebSocket has no preflight
    if head.one("origin") != Some(gw.config().origin.as_str()) {
        return Err(refuse(Response::plain(403, NOT_THE_APP)));
    }
    let (address, client) = gw.client_of(head, peer);
    if gw.is_blocked(&client) {
        gw.refusal(RefusalKind::Blocked);
        return Err(refuse(Response::plain(403, BLOCKED)));
    }
    if !gw.gate_admits(head) {
        return Err(refuse(Response::plain(403, GATE_REFUSED)));
    }
    let key = handshake(head).map_err(|(status, words)| refuse(Response::plain(status, words)))?;
    let socket = gw.limiter().open_socket(&client, gw.clock().now_ms()).map_err(|r| {
        gw.refusal(r.kind());
        gw.note_abuse(&client, address, &r);
        gw.busy(&r, false)
    })?;
    Ok(Upgrade {
        accept: ngfxe_ws::accept_key(&key),
        client,
        address,
        socket,
    })
}

/// Checks the handshake's headers (RFC 6455 §4.2.1): the client's key, or the refusal's status and words.
///
/// # Errors
///
/// Not a WebSocket opening, or not of the relay's subprotocol.
fn handshake(head: &Head) -> Result<String, (u16, &'static str)> {
    let has = |name: &str, token: &str| {
        head.all(name)
            .flat_map(|v| v.split(','))
            .any(|t| t.trim().eq_ignore_ascii_case(token))
    };
    if !has("upgrade", "websocket") || !has("connection", "upgrade") {
        return Err((426, "the relay is a WebSocket: Upgrade: websocket"));
    }
    if head.one("sec-websocket-version").map(str::trim) != Some("13") {
        return Err((426, "the relay speaks WebSocket version 13"));
    }
    let key = head.one("sec-websocket-key").map(str::trim).unwrap_or_default();
    // 16 octets in base64: 24 characters, the last two `==`
    if key.len() != 24
        || !key.ends_with("==")
        || !key[..22]
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'/')
    {
        return Err((400, "a WebSocket opening without its key"));
    }
    if !has("sec-websocket-protocol", PROTOCOL) {
        return Err((400, "the relay speaks the subprotocol ngfxe-relay.1"));
    }
    Ok(key.to_owned())
}

/// The handshake's answer (`101`), the relay's subprotocol chosen.
#[must_use]
pub(crate) fn switching(accept: &str) -> ::http::Response<http_body_util::Full<bytes::Bytes>> {
    ::http::Response::builder()
        .status(101)
        .header("Upgrade", "websocket")
        .header("Connection", "Upgrade")
        .header("Sec-WebSocket-Accept", accept)
        .header("Sec-WebSocket-Protocol", PROTOCOL)
        .body(http_body_util::Full::new(bytes::Bytes::new()))
        .unwrap_or_else(|_| ::http::Response::new(http_body_util::Full::new(bytes::Bytes::new())))
}

/// What the socket's writer task writes.
enum Outgoing {
    /// A frame, and the octets of the far ends' answers it carries (given back to the backlog once written).
    Frame(Vec<u8>, usize),
    /// The relay's close (none: just shut the writing side); nothing follows it.
    Close(Vec<u8>),
}

/// The socket's writing side: frames for its writer task, nothing after the close.
struct Out {
    tx: tokio::sync::mpsc::UnboundedSender<Outgoing>,
    closed: bool,
    /// When the relay closed the socket (its close frame sent).
    closed_at: Option<Instant>,
    /// The pongs sent this second: the second, the count.
    pongs: (u64, u32),
}

/// The relay's pings and what came back.
#[derive(Debug, Default)]
struct Pings {
    /// When it last pinged the page, ms (none yet).
    sent: Option<u64>,
    /// The first ping since the page's octets last came, ms: any of them answer it.
    out: Option<u64>,
    /// The page has answered a ping, so they reach it.
    answered: bool,
    /// The limits know the page as silent.
    silent: bool,
}

impl Pings {
    /// Whether a ping is due at `now`; if so it counts as sent.
    fn due(&mut self, now: u64) -> bool {
        let due = self.sent.is_none_or(|t| now.saturating_sub(t) >= PING_EVERY_MS);
        if due {
            self.sent = Some(now);
            self.out.get_or_insert(now);
        }
        due
    }

    /// Since when the page is silent at `now`, ms: it has answered a ping before, and nothing has come for
    /// [`PONG_WITHIN_MS`] since this one.
    fn silent_since(&self, now: u64) -> Option<u64> {
        self.out
            .filter(|t| self.answered && now.saturating_sub(*t) >= PONG_WITHIN_MS)
    }
}

/// A UDP flow's count this second.
#[derive(Debug, Default)]
struct Meter {
    second: u64,
    datagrams: u32,
    octets: usize,
}

impl Meter {
    /// Whether a datagram of `n` octets at `now` (ms) is within the flow's rates (counted if it is).
    fn admit(&mut self, now: u64, n: usize) -> bool {
        let second = now / 1000;
        if second != self.second {
            *self = Meter {
                second,
                ..Meter::default()
            };
        }
        if n > DATAGRAM_MAX || self.datagrams >= DATAGRAMS_PER_S || self.octets + n > FLOW_OCTETS_PER_S {
            return false;
        }
        self.datagrams += 1;
        self.octets += n;
        true
    }
}

/// A link the socket carries.
#[derive(Debug)]
struct Link {
    udp: bool,
    far: ([u8; 4], u16),
    up: u64,
    down: u64,
    dropped: u64,
    opened: u64,
    phone_closed: bool,
    far_closed: bool,
    meter: Meter,
}

impl Link {
    /// A link to `far` (`udp`: a flow) opened at `opened` (ms), nothing carried yet.
    fn new(udp: bool, far: ([u8; 4], u16), opened: u64) -> Self {
        Link {
            udp,
            far,
            up: 0,
            down: 0,
            dropped: 0,
            opened,
            phone_closed: false,
            far_closed: false,
            meter: Meter::default(),
        }
    }
}

/// The session's state, under one lock.
struct State {
    /// The far ends: dropped, every link's task ends.
    relay: Option<Far>,
    links: BTreeMap<u32, Link>,
    /// When the page or a far end last said anything, ms.
    last: u64,
    /// Over: the socket is closing.
    ended: bool,
}

/// One socket's session.
struct Session {
    gw: Arc<Gateway>,
    client: Key,
    /// Its address (the abuse store's).
    address: std::net::IpAddr,
    out: Mutex<Out>,
    /// A frame could not be written: the page reads no more.
    broken: AtomicBool,
    st: Mutex<State>,
    backlog: Arc<Backlog>,
    pings: Mutex<Pings>,
    /// Its place among the relay's sockets, and the word that another has it.
    place: u64,
    evicted: Arc<tokio::sync::Notify>,
}

/// A `1013`'s reason: the refusal's `words` (without their own wait), then `; try again in N s` in whole seconds, all
/// within a close's 123 octets (the words are cut, never the wait).
#[must_use]
pub(crate) fn wait_reason(words: &str, secs: u64) -> String {
    let wait = format!("; try again in {secs} s");
    let base = words.split("; try again").next().unwrap_or(words);
    let mut end = base.len().min(123usize.saturating_sub(wait.len()));
    while !base.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{wait}", &base[..end])
}

/// How a failure ends a link, as the log says it.
fn failure(why: RelayFailure) -> &'static str {
    match why {
        RelayFailure::Refused => "refused",
        RelayFailure::Timeout => "timeout",
        RelayFailure::Blocked => "blocked",
        RelayFailure::Limit => "limit",
        RelayFailure::Off => "off",
        RelayFailure::Gone => "gone",
        RelayFailure::Other => "failed",
    }
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> u64 {
        self.gw.clock().now_ms()
    }

    /// Queues one frame for the writer task (carrying `n` octets of the far ends' answers) unless the socket is
    /// closing; false when it cannot be sent.
    fn send(&self, frame: Vec<u8>, n: usize) -> bool {
        let o = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        !o.closed && !self.broken.load(Ordering::SeqCst) && o.tx.send(Outgoing::Frame(frame, n)).is_ok()
    }

    /// An answer as a frame.
    fn answer_frame(a: &RelayAnswer) -> Option<Vec<u8>> {
        ngfxe_emu_proto::encode_value(a)
            .ok()
            .map(|b| ngfxe_ws::frame(Opcode::Binary, &b))
    }

    /// Ends link `id` (`how`): writes its line and frees its place.
    fn finish(&self, st: &mut State, id: u32, how: &'static str, now: u64) {
        if let Some(l) = st.links.remove(&id) {
            let m = self.gw.metrics();
            m.inc(
                Metric::RelayLinks,
                &[("proto", if l.udp { "udp" } else { "tcp" }), ("end", how)],
            );
            m.add(Metric::RelayBytes, &[("way", "up")], l.up as f64);
            m.add(Metric::RelayBytes, &[("way", "down")], l.down as f64);
            self.gw.log().link(
                now,
                &self.client.client,
                &LinkLine {
                    udp: l.udp,
                    far: l.far,
                    end: how,
                    up: l.up,
                    down: l.down,
                    dropped: l.dropped,
                    ms: now.saturating_sub(l.opened),
                },
            );
        }
    }

    /// Closes the socket with `code` (`why`: the reason's words): nothing more is written and the stream's writing side
    /// is shut; the page's side is read for its answer for at most [`CLOSE_GRACE`], so a page that ignores the close
    /// cannot hold the connection and its socket's place for ever.
    fn close(&self, code: u16, why: &str) {
        if !self.is_closed() {
            self.gw
                .metrics()
                .inc(Metric::RelayCloses, &[("code", &code.to_string())]);
        }
        self.closing(ngfxe_ws::close_frame(code, why));
    }

    /// Sends the close frame `f` once: nothing after it, the page's side read no longer than the grace.
    fn closing(&self, f: Vec<u8>) {
        let mut o = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        if !o.closed {
            o.closed = true;
            o.closed_at = Some(Instant::now());
            let _ = o.tx.send(Outgoing::Close(f));
        }
    }

    /// Whether the relay has closed the socket.
    fn is_closed(&self) -> bool {
        self.out.lock().unwrap_or_else(PoisonError::into_inner).closed
    }

    /// Whether the page's side is given up on: a frame could not be written, or the relay's close has gone unanswered
    /// for [`CLOSE_GRACE`].
    fn given_up(&self) -> bool {
        self.broken.load(Ordering::SeqCst)
            || self
                .out
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .closed_at
                .is_some_and(|t| t.elapsed() >= CLOSE_GRACE)
    }

    /// Answers the page's ping, at most [`PONGS_PER_S`] a second of the gateway's clock; the rest of a flood goes
    /// unanswered (RFC 6455 §5.5.3).
    fn pong(&self, payload: &[u8]) {
        let second = self.now() / 1000;
        {
            let mut o = self.out.lock().unwrap_or_else(PoisonError::into_inner);
            if o.pongs.0 == second {
                o.pongs.1 = o.pongs.1.saturating_add(1);
            } else {
                o.pongs = (second, 1);
            }
            if o.pongs.1 > PONGS_PER_S {
                return;
            }
        }
        let _ = self.send(ngfxe_ws::frame(Opcode::Pong, payload), 0);
    }

    /// Ends the socket: every open link gets `Failed` (`why`, its `detail`) and ends `how`, the far ends' sockets
    /// closing with it; false when it was over already. The caller closes, after the answers.
    fn fail_links(&self, why: RelayFailure, detail: &str, how: &'static str) -> bool {
        let now = self.now();
        let mut st = self.lock();
        if st.ended {
            return false;
        }
        st.ended = true;
        let ids: Vec<u32> = st.links.keys().copied().collect();
        for id in ids {
            let a = RelayAnswer::Failed {
                id,
                why,
                detail: String::from(detail),
            };
            if let Some(f) = Self::answer_frame(&a) {
                let _ = self.send(f, 0);
            }
            self.finish(&mut st, id, how, now);
        }
        st.relay = None;
        true
    }

    /// The gateway stops: every open link answered `Failed` (`Gone`), then the socket closed `1001`.
    fn going_away(&self) {
        let words = "ngfxe's gateway is restarting: the phone's own connections reopen in a moment";
        if self.fail_links(RelayFailure::Gone, words, "gone") {
            self.close(close::GOING_AWAY, words);
        }
    }

    fn pings(&self) -> MutexGuard<'_, Pings> {
        self.pings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The page's octets came (`pong`: an answer to a ping): it is not silent.
    fn heard(&self, pong: bool) {
        let mut p = self.pings();
        p.out = None;
        p.answered |= pong;
        if core::mem::take(&mut p.silent) {
            self.gw.limiter().silent(self.place, None);
        }
    }

    /// The limits told once that the page is silent, if it is at `now` (ms).
    fn listen(&self, now: u64) {
        let mut p = self.pings();
        let since = p.silent_since(now);
        if since.is_some() && !p.silent {
            p.silent = true;
            self.gw.limiter().silent(self.place, since);
        }
    }

    /// A ping to the page when one is due at `now` (ms), so the edge's idle close never takes a socket whose links are
    /// quiet, and a silent page is known.
    fn ping(&self, now: u64) {
        if self.pings().due(now) {
            let _ = self.send(ngfxe_ws::frame(Opcode::Ping, b""), 0);
        }
    }

    /// The silent page's place is another's: every open link ended, then the socket closed `1013`.
    fn makes_room(&self) {
        let words = "Busy: this page did not answer for a while, and another phone has its place";
        if self.fail_links(RelayFailure::Limit, words, "gone") {
            self.close(close::TRY_LATER, &wait_reason(words, 1));
        }
    }

    /// Past a client's limit (`r`): every open link gets `Failed` (*past a limit*), then the socket closes `1013`.
    fn past(&self, r: &Refusal) {
        let words = r.words();
        if self.fail_links(RelayFailure::Limit, &words, "limit") {
            self.close(close::TRY_LATER, &wait_reason(&words, r.retry_after()));
        }
    }

    /// A link's opening admitted against the client's block and limits, or the socket closed.
    fn admit_open(&self, now: u64) -> bool {
        if self.gw.is_blocked(&self.client) {
            self.blocked();
            return false;
        }
        match self.gw.limiter().admit_open(&self.client, now) {
            Ok(()) => true,
            Err(r) => {
                self.gw.note_abuse(&self.client, self.address, &r);
                self.past(&r);
                false
            }
        }
    }

    /// The client was blocked while its socket is open: every open link gets `Failed` (*blocked*), then the socket
    /// closes `1008` (policy).
    fn blocked(&self) {
        if self.fail_links(RelayFailure::Blocked, BLOCKED, "blocked") {
            self.close(POLICY, BLOCKED);
        }
    }

    /// Octets carried, counted in the days; false past them (the socket closed).
    fn count(&self, n: usize, now: u64) -> bool {
        match self.gw.limiter().count(&self.client, n as u64, now) {
            Ok(()) => true,
            Err(r) => {
                self.past(&r);
                false
            }
        }
    }

    /// Why a new link to `addr`:`port` (`udp`: a flow) is not relayed, checked before anything opens: a port the relay
    /// does not reach (`NGFXE_GW_RELAY_TCP`, `NGFXE_GW_RELAY_UDP`), or an address past the client's far addresses in the
    /// window. The words name the port, never an address.
    fn not_relayed(&self, udp: bool, addr: [u8; 4], port: u16, now: u64) -> Option<(RelayFailure, String)> {
        let cfg = self.gw.config();
        let list = |p: &[u16]| p.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
        if udp && cfg.relay_udp.is_empty() {
            return Some((RelayFailure::Blocked, String::from("the relay carries no UDP")));
        }
        if udp && !cfg.relay_udp.contains(&port) {
            let words = format!("UDP port {port} is not relayed (only {})", list(&cfg.relay_udp));
            return Some((RelayFailure::Blocked, words));
        }
        if !udp && !cfg.relay_tcp.contains(&port) {
            let words = format!("port {port} is not relayed (only {})", list(&cfg.relay_tcp));
            return Some((RelayFailure::Blocked, words));
        }
        self.gw.limiter().admit_far(&self.client, addr, now).err().map(|r| {
            self.gw.note_abuse(&self.client, self.address, &r);
            (RelayFailure::Limit, r.words())
        })
    }

    /// A new link `id` to `far` (`udp`: a flow) at `now`: the lock (`st`) is released while its opening is admitted
    /// against the client's block and limits, then the link is kept and checked against the relay's ports and the
    /// client's far addresses. Returns the lock with the link in it; or, breaking off, what the ask comes to (false:
    /// the socket is over).
    fn open_link<'a>(
        &'a self,
        st: MutexGuard<'a, State>,
        id: u32,
        udp: bool,
        far: ([u8; 4], u16),
        now: u64,
    ) -> ControlFlow<bool, MutexGuard<'a, State>> {
        drop(st);
        if !self.admit_open(now) {
            return ControlFlow::Break(false);
        }
        let mut st = self.lock();
        if st.ended {
            return ControlFlow::Break(false);
        }
        st.links.insert(id, Link::new(udp, far, now));
        if let Some((why, detail)) = self.not_relayed(udp, far.0, far.1, now) {
            drop(st);
            return ControlFlow::Break(self.answer(RelayAnswer::Failed { id, why, detail }, 0));
        }
        ControlFlow::Continue(st)
    }

    /// The page's ask: false once the socket is over.
    fn ask(&self, a: RelayAsk) -> bool {
        let now = self.now();
        let mut st = self.lock();
        if st.ended {
            return false;
        }
        st.last = now;
        match &a {
            RelayAsk::Open { id, addr, port } => {
                if !st.links.contains_key(id) {
                    st = match self.open_link(st, *id, false, (*addr, *port), now) {
                        ControlFlow::Continue(st) => st,
                        ControlFlow::Break(go_on) => return go_on,
                    };
                }
            }
            RelayAsk::Datagram { id, addr, port, data } => {
                if !st.links.contains_key(id) {
                    st = match self.open_link(st, *id, true, (*addr, *port), now) {
                        ControlFlow::Continue(st) => st,
                        ControlFlow::Break(go_on) => return go_on,
                    };
                }
                if let Some(l) = st.links.get_mut(id) {
                    if !l.meter.admit(now, data.len()) {
                        // past the flow's rate or a datagram's size: dropped, as a network may
                        l.dropped += 1;
                        return true;
                    }
                    l.up += data.len() as u64;
                }
                let n = data.len();
                drop(st);
                if !self.count(n, now) {
                    return false;
                }
                st = self.lock();
                if st.ended {
                    return false;
                }
            }
            RelayAsk::Send { id, data } => {
                if let Some(l) = st.links.get_mut(id) {
                    l.up += data.len() as u64;
                }
                let n = data.len();
                drop(st);
                if !self.count(n, now) {
                    return false;
                }
                st = self.lock();
                if st.ended {
                    return false;
                }
            }
            RelayAsk::Close { id } => {
                let done = st.links.get_mut(id).is_some_and(|l| {
                    l.phone_closed = true;
                    l.udp || l.far_closed
                });
                if done {
                    self.finish(&mut st, *id, "closed", now);
                }
            }
        }
        // what answers at once (a refusal, the canned relay's echo), taken after the lock
        let at_once = st.relay.as_mut().map(|r| r.ask(a)).unwrap_or_default();
        drop(st);
        at_once.into_iter().all(|x| self.answer(x, 0))
    }

    /// A far end's answer (carrying `held` octets of the backlog): counted, logged when it ends a link, and written;
    /// false once the socket is over (the octets are given back).
    fn answer(&self, a: RelayAnswer, held: usize) -> bool {
        let now = self.now();
        let n = match &a {
            RelayAnswer::Data { data, .. } | RelayAnswer::Datagram { data, .. } => data.len(),
            _ => 0,
        };
        let frame = {
            let mut st = self.lock();
            if st.ended {
                drop(st);
                self.backlog.taken(held);
                return false;
            }
            st.last = now;
            if let Some(r) = st.relay.as_mut() {
                r.settle(&a);
            }
            let id = a.id();
            match &a {
                RelayAnswer::Data { .. } | RelayAnswer::Datagram { .. } => {
                    if let Some(l) = st.links.get_mut(&id) {
                        l.down += n as u64;
                    }
                }
                RelayAnswer::Closed { .. } => {
                    let done = st.links.get_mut(&id).is_some_and(|l| {
                        l.far_closed = true;
                        l.phone_closed
                    });
                    if done {
                        self.finish(&mut st, id, "closed", now);
                    }
                }
                RelayAnswer::Failed { why, .. } => {
                    let opening = st.links.get(&id).filter(|l| l.up == 0 && l.down == 0).map(|l| l.far.0);
                    let how = match why {
                        RelayFailure::Blocked => Failure::Blocked,
                        RelayFailure::Refused | RelayFailure::Timeout => Failure::AtSite,
                        _ => Failure::None,
                    };
                    if let Some(ip) = opening
                        && how != Failure::None
                    {
                        self.gw
                            .limiter()
                            .failed(&self.client, &std::net::Ipv4Addr::from(ip).to_string(), how, now);
                    }
                    self.finish(&mut st, id, failure(*why), now);
                }
                _ => {}
            }
            Self::answer_frame(&a)
        };
        // the writer task gives the octets back once the frame is written; a frame that cannot be sent gives them now
        let written = frame.is_some_and(|f| self.send(f, held));
        if !written {
            self.backlog.taken(held);
            return false;
        }
        n == 0 || self.count(n, now)
    }

    /// Over: every link left ends `gone`.
    fn end(&self) {
        let now = self.now();
        let mut st = self.lock();
        st.ended = true;
        let ids: Vec<u32> = st.links.keys().copied().collect();
        for id in ids {
            self.finish(&mut st, id, "gone", now);
        }
        st.relay = None;
        drop(st);
        self.backlog.close();
    }

    /// Once a second: closes a socket with no link and nothing sent for the connections' idle time (`1000`); else tells
    /// the limits of a silent page and pings the page when due.
    fn tick(&self) {
        let now = self.now();
        let idle = crate::ms(self.gw.config().limits.idle);
        let st = self.lock();
        if st.ended {
            return;
        }
        let quiet = st.links.is_empty() && now.saturating_sub(st.last) > idle;
        drop(st);
        if quiet {
            self.close(close::NORMAL, "idle");
        } else {
            self.listen(now);
            self.ping(now);
        }
    }
}

impl Answers for Session {
    fn answer(&self, a: RelayAnswer, held: usize) -> bool {
        Session::answer(self, a, held)
    }
}

/// Serves an upgraded connection (the `101` written) until its socket closes. `stop` turns true when the gateway stops:
/// every link then fails `Gone` and the socket closes `1001`.
pub(crate) async fn serve<IO>(gw: Arc<Gateway>, io: IO, up: Upgrade, mut stop: tokio::sync::watch::Receiver<bool>)
where
    IO: AsyncRead + AsyncWrite + Send + 'static,
{
    let Upgrade {
        client,
        address,
        socket,
        ..
    } = up;
    let cfg = gw.config();
    let guard = cfg.guard();
    let echo = matches!(cfg.source, Source::Canned(_));
    let now = gw.clock().now_ms();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let s = Arc::new_cyclic(|me: &Weak<Session>| {
        let to: Weak<dyn Answers> = me.clone();
        let far = if echo {
            Far::echo(guard, &cfg.limits, to)
        } else {
            Far::network(guard, &cfg.limits, to)
        };
        Session {
            gw: Arc::clone(&gw),
            client,
            address,
            out: Mutex::new(Out {
                tx,
                closed: false,
                closed_at: None,
                pongs: (0, 0),
            }),
            broken: AtomicBool::new(false),
            backlog: far.backlog(),
            st: Mutex::new(State {
                relay: Some(far),
                links: BTreeMap::new(),
                last: now,
                ended: false,
            }),
            pings: Mutex::new(Pings::default()),
            place: socket.place(),
            evicted: socket.evicted(),
        }
    });
    let (mut rd, wr) = tokio::io::split(io);
    let writer = tokio::spawn(write_frames(wr, rx, Arc::clone(&s)));
    let mut buf = Vec::with_capacity(4096);
    // whether the relay closed the socket (else the page did, or the connection ended)
    let ours = read_frames(&s, &mut rd, &mut stop, &mut buf).await;
    if ours {
        // wait up to the grace for the page's close (dropping its frames), so the relay's close is not lost to a reset
        drain(&s, &mut rd, &mut buf).await;
    }
    s.end();
    {
        let o = s.out.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = o.tx.send(Outgoing::Close(Vec::new()));
    }
    let _ = tokio::time::timeout(CLOSE_GRACE, writer).await;
    drop(socket);
}

/// The socket's writer task: each frame whole, in order, within 30 s; the relay's close last.
async fn write_frames<W>(mut wr: W, mut rx: tokio::sync::mpsc::UnboundedReceiver<Outgoing>, s: Arc<Session>)
where
    W: AsyncWrite + Unpin,
{
    while let Some(o) = rx.recv().await {
        match o {
            Outgoing::Frame(f, n) => {
                let ok = matches!(
                    tokio::time::timeout(Duration::from_secs(30), async {
                        wr.write_all(&f).await?;
                        wr.flush().await
                    })
                    .await,
                    Ok(Ok(()))
                );
                s.backlog.taken(n);
                if !ok {
                    s.broken.store(true, Ordering::SeqCst);
                    break;
                }
            }
            Outgoing::Close(f) => {
                if !f.is_empty() {
                    let _ = tokio::time::timeout(CLOSE_GRACE, async {
                        wr.write_all(&f).await?;
                        wr.flush().await
                    })
                    .await;
                }
                let _ = wr.shutdown().await;
                break;
            }
        }
    }
    // frames never written give their octets back, so no link's reader waits for room
    rx.close();
    while let Ok(o) = rx.try_recv() {
        if let Outgoing::Frame(_, n) = o {
            s.backlog.taken(n);
        }
    }
}

/// Reads more of the page's octets into `buf`, waiting a second at most: `Some(true)` some came, `Some(false)` the
/// connection ended, `None` none this second.
async fn more<R>(rd: &mut R, buf: &mut Vec<u8>) -> Option<bool>
where
    R: AsyncRead + Unpin,
{
    match tokio::time::timeout(Duration::from_secs(1), rd.read_buf(buf)).await {
        Ok(Ok(0) | Err(_)) => Some(false),
        Ok(Ok(_)) => Some(true),
        Err(_) => None,
    }
}

/// The page's frames, until a close: true when the relay closed the socket (a message it does not take, a limit, its
/// idle close, the gateway's stop), false when the page did or the connection ended under a socket still open.
async fn read_frames<R>(
    s: &Session,
    rd: &mut R,
    stop: &mut tokio::sync::watch::Receiver<bool>,
    buf: &mut Vec<u8>,
) -> bool
where
    R: AsyncRead + Unpin,
{
    // the page's frames joined: a message, whole or of fragments, at most 32 KiB
    let mut joined = Reassembler::new(FRAME_MAX);
    let mut stop_gone = false;
    // the page pinged before anything is read of it
    s.ping(s.now());
    // an idle socket closed, the page pinged again
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        loop {
            let event = match ngfxe_ws::parse_frame(buf, FRAME_MAX) {
                Ok(Some((h, payload))) => {
                    buf.drain(..h.header_len + h.len);
                    joined.push(h.fin, h.opcode, payload)
                }
                Ok(None) => break,
                Err(e) => Err(e),
            };
            match event {
                Err(FrameError::TooBig) => {
                    s.close(close::TOO_BIG, "a message past the relay's 32 KiB");
                    return true;
                }
                Err(FrameError::Protocol(_)) => {
                    s.close(close::PROTOCOL, "a frame the relay does not read");
                    return true;
                }
                Ok(None) => {}
                Ok(Some(Event::Pong)) => s.heard(true),
                // the page's close, answered with its code (RFC 6455 §5.5.1)
                Ok(Some(Event::Close(payload))) => {
                    s.closing(ngfxe_ws::close_reply(&payload));
                    return false;
                }
                Ok(Some(Event::Ping(payload))) => s.pong(&payload),
                Ok(Some(Event::Message(Kind::Text, _))) => {
                    s.close(close::UNSUPPORTED, "the relay speaks binary messages");
                    return true;
                }
                Ok(Some(Event::Message(Kind::Binary, b))) => match ngfxe_emu_proto::decode_value::<RelayAsk>(&b) {
                    Ok(a) => {
                        if !s.ask(a) {
                            return true;
                        }
                    }
                    Err(_) => {
                        s.close(close::INVALID, "not a relay's ask");
                        return true;
                    }
                },
            }
        }
        tokio::select! {
            got = more(rd, buf) => match got {
                Some(true) => s.heard(false),
                // the connection ended: the relay's doing if it had closed the socket
                Some(false) => return s.is_closed(),
                None => {
                    if s.given_up() {
                        return true;
                    }
                }
            },
            _ = tick.tick() => {
                s.tick();
                if s.given_up() {
                    return true;
                }
            }
            () = s.evicted.notified() => {
                s.makes_room();
                return true;
            }
            changed = stop.changed(), if !stop_gone => match changed {
                Ok(()) if *stop.borrow() => {
                    s.going_away();
                    return true;
                }
                Ok(()) => {}
                Err(_) => stop_gone = true,
            },
        }
    }
}

/// After the relay's close: drops what the page sends until its close, the connection's end or the grace's. Past a frame
/// the relay does not read no other is told apart: every octet is dropped.
async fn drain<R>(s: &Session, rd: &mut R, buf: &mut Vec<u8>)
where
    R: AsyncRead + Unpin,
{
    let mut lost = false;
    loop {
        while !lost {
            match ngfxe_ws::parse_frame(buf, FRAME_MAX) {
                Ok(Some((h, _))) => {
                    buf.drain(..h.header_len + h.len);
                    if h.opcode == Opcode::Close {
                        return;
                    }
                }
                Ok(None) => break,
                Err(_) => lost = true,
            }
        }
        if lost {
            buf.clear();
        }
        if more(rd, buf).await == Some(false) || s.given_up() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_1013_ends_with_its_wait_in_seconds() {
        assert_eq!(
            wait_reason(
                "Busy until 00:00 UTC: this address's pages for today are used up",
                43_200
            ),
            "Busy until 00:00 UTC: this address's pages for today are used up; try again in 43200 s"
        );
        // words with a wait of their own: one wait, the reason's
        assert_eq!(
            wait_reason("Busy: too many pages asked from this address; try again in 12 s", 12),
            "Busy: too many pages asked from this address; try again in 12 s"
        );
        // long words cut, never the wait
        let r = wait_reason(&"é".repeat(100), 7);
        assert!(r.len() <= 123 && r.ends_with("; try again in 7 s"), "{r}");
    }

    #[test]
    fn a_flows_datagrams_are_bounded_a_second() {
        let mut m = Meter::default();
        let t = 5_000;
        assert!(!m.admit(t, DATAGRAM_MAX + 1), "a datagram past 1,472 octets");
        for _ in 0..DATAGRAMS_PER_S {
            assert!(m.admit(t, 10));
        }
        assert!(!m.admit(t + 999, 10), "the 21st in the second");
        assert!(m.admit(t + 1000, 10), "the next second");
        let mut m = Meter::default();
        for _ in 0..(FLOW_OCTETS_PER_S / DATAGRAM_MAX) {
            assert!(m.admit(t, DATAGRAM_MAX) || m.datagrams == DATAGRAMS_PER_S);
        }
        assert!(m.octets <= FLOW_OCTETS_PER_S);
    }
}
