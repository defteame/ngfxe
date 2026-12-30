// SPDX-License-Identifier: MPL-2.0

//! The API's checks, in order (README.md's "A request's checks"), and the fetch; the counts' and diagnostics' checks
//! ([`crate::counts`], [`crate::diag`]) and the relay's upgrade ([`crate::relay`]) share their steps.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;

use ngfxe_host_fetch::{Internet, NetAnswer, NetAsk, NetFailure, NetOutcome, NetRequest};

use crate::blocks::{Abuse, Blocks};
use crate::client::{ClientFetcher, HostedClient};
use crate::config::Config;
use crate::counts::Counted;
use crate::diag::Diagnosed;
use crate::http::{Head, Response};
use crate::intake::Rate;
use crate::metrics::{FetchOutcome, Metric, Metrics};

use crate::limits::{Failure, Key, Limiter, Refusal, RefusalKind, SITE_WAIT, SiteTurn, Ticket};
use crate::log::{Line, Log};
use crate::{API_V1, BODY_MAX, COUNTS_V1, DIAG_V1, RELAY_WIRE, WIRE};

/// The wall clock, in milliseconds since 1970 (a test's is moved by hand).
pub trait Clock: Send + Sync {
    /// Now.
    fn now_ms(&self) -> u64;
}

/// The system's clock.
#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, crate::ms)
    }
}

/// What fetches: a blocking internet (a canned one, a test's, the desktop's fetcher) on the runtime's blocking pool,
/// or the hosted client on its own runtime ([`HostedClient`]).
#[derive(Clone)]
pub enum Fetching {
    /// A blocking internet, each answer on the blocking pool.
    Blocking(Arc<dyn Internet>),
    /// The hosted client, each answer on its own runtime.
    Hosted(Arc<HostedClient>),
}

impl std::fmt::Debug for Fetching {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Fetching::Blocking(_) => "Fetching::Blocking",
            Fetching::Hosted(_) => "Fetching::Hosted",
        })
    }
}

impl From<Arc<dyn Internet>> for Fetching {
    fn from(i: Arc<dyn Internet>) -> Fetching {
        Fetching::Blocking(i)
    }
}

impl<I: Internet + 'static> From<Arc<I>> for Fetching {
    fn from(i: Arc<I>) -> Fetching {
        Fetching::Blocking(i)
    }
}

impl From<HostedClient> for Fetching {
    fn from(c: HostedClient) -> Fetching {
        Fetching::Hosted(Arc::new(c))
    }
}

impl Fetching {
    /// What answers a fetch in its task.
    fn answering(&self) -> Answering {
        match self {
            Fetching::Blocking(i) => Answering::Blocking(Arc::clone(i)),
            Fetching::Hosted(c) => Answering::Hosted(c.fetcher()),
        }
    }

    /// Runs `task` where the fetcher's fetches run: on the hosted client's own runtime ([`HostedClient::apart`]), so a
    /// fetch's turn and place never depend on the front's, however many refusals are queued there; for a blocking
    /// internet, on the front's runtime with only its answer on the blocking pool ([`Answering::answer`]). None: the
    /// task ended without its result (a panic).
    async fn apart<T: Send + 'static>(&self, task: impl Future<Output = T> + Send + 'static) -> Option<T> {
        match self {
            Fetching::Blocking(_) => Some(task.await),
            Fetching::Hosted(c) => c.apart(task).await.ok(),
        }
    }
}

/// What answers a fetch in its task ([`Gateway::fetch`]): the hosted client's fetcher (never the client itself, so no
/// task keeps its own runtime alive), or a blocking internet.
enum Answering {
    Blocking(Arc<dyn Internet>),
    Hosted(ClientFetcher),
}

impl Answering {
    /// A place for `ticket` at its site, `host`: the hosted client waits a moment past the site's share
    /// ([`Ticket::wait_at`]); a blocking internet gets one at once or none ([`Ticket::to`]), refused like a site with
    /// too many waiting.
    async fn place(&self, ticket: &mut Ticket, host: &str) -> SiteTurn {
        match self {
            Answering::Blocking(_) => match ticket.to(host) {
                Ok(()) => SiteTurn::AtOnce,
                Err(_) => SiteTurn::Full,
            },
            Answering::Hosted(_) => ticket.wait_at(host, SITE_WAIT).await,
        }
    }

    /// The answer to `req`: the hosted client's hops, or a blocking internet's on the blocking pool (none: it panicked).
    async fn answer(&self, req: NetRequest) -> Option<NetAnswer> {
        match self {
            Answering::Blocking(i) => {
                let i = Arc::clone(i);
                tokio::task::spawn_blocking(move || i.answer(&req)).await.ok()
            }
            Answering::Hosted(f) => Some(f.answer(&req).await),
        }
    }
}

/// The address a fetch's URL names directly, if any (four decimal numbers, the only literal the hosted rules pass to
/// the guard), read as the hop reads the host (`ngfxe_host_fetch::literal`): the far address the client's bound
/// counts.
fn literal_of(req: &NetRequest) -> Option<std::net::Ipv4Addr> {
    let NetAsk::Fetch { url, .. } = &req.ask else {
        return None;
    };
    ngfxe_host_fetch::literal(url)
}

/// How a fetch's `outcome` failed, for the scan pause: the guard's refusal, the site's (refused, silent, no such
/// name), or none.
fn failure(outcome: &NetOutcome) -> Failure {
    match outcome {
        NetOutcome::Failed {
            why: NetFailure::Blocked,
            ..
        } => Failure::Blocked,
        NetOutcome::Failed {
            why: NetFailure::Refused | NetFailure::Timeout | NetFailure::NoSuchName,
            ..
        } => Failure::AtSite,
        _ => Failure::None,
    }
}

/// A fetch decoded ([`Gateway::decoded`]): its request's id, its client, and what its answer and its log line name.
#[derive(Debug)]
struct Begun {
    id: u32,
    client: Key,
    cors: bool,
    t0: Instant,
    method: &'static str,
    host: String,
}

/// A gateway: its configuration, what fetches, its limits, its clock and its log.
pub struct Gateway {
    cfg: Config,
    fetching: Fetching,
    limiter: Arc<Limiter>,
    clock: Arc<dyn Clock>,
    log: Log,
    blocks: Blocks,
    abuse: Abuse,
    metrics: Metrics,
    counts: Rate,
    diag: Rate,
}

/// A blocked client's refusal (a request's `403`; the relay's close and its links' failures).
pub(crate) const BLOCKED: &str = "this address is blocked from ngfxe's gateway";

impl std::fmt::Debug for Gateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gateway")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

/// What the checks say of a request before its body is read ([`Gateway::check`]).
#[derive(Debug)]
pub(crate) enum Checked {
    /// An answer now (a refusal, the preflight's, the status), sent after the request's body, if any, is read and
    /// dropped (at most [`BODY_MAX`]), so the connection stays usable and the answer is never lost to a reset.
    Answer(Response),
    /// A fetch admitted: its body read next (at most [`BODY_MAX`], within the request's time), then
    /// [`Gateway::fetch`], or [`Gateway::unread`].
    Fetch(Admitted),
    /// A count report admitted: its body read next (at most [`crate::counts::COUNTS_MAX`]), then
    /// [`crate::counts::report`], or [`crate::counts::unread`].
    Counts(Counted),
    /// A diagnostics batch admitted: its body read next (at most [`crate::diag::DIAG_MAX`]), then
    /// [`crate::diag::batch`], or [`crate::diag::unread`].
    Diag(Diagnosed),
}

/// A fetch past the checks: its place among the fetches in flight, its client (and its address, for the abuse store),
/// and whether its answers carry CORS.
#[derive(Debug)]
pub(crate) struct Admitted {
    ticket: Ticket,
    client: Key,
    address: IpAddr,
    cors: bool,
    t0: Instant,
}

/// Why an admitted fetch's, count report's or diagnostics batch's body did not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// Past its bound (`413`).
    TooLarge,
    /// Not within the request's time (`408`).
    Late,
    /// Broken: the connection failed, a chunk was malformed (`400`).
    Broken,
}

/// How long a browser may keep a preflight, seconds: two hours (Chrome's and Firefox's cap; Safari keeps ten
/// minutes) \[R: MDN's `Access-Control-Max-Age`\].
const PREFLIGHT_MAX_AGE: u32 = 2 * 60 * 60;

/// A request refused for not being the app's (`403`): the API's and the relay's words.
pub(crate) const NOT_THE_APP: &str = "this gateway serves its own app only";

/// A request the gate refuses (`403`): the API's and the relay's words.
pub(crate) const GATE_REFUSED: &str = "the access code is missing or old: open the access link again";

/// The words of a request past [`BODY_MAX`] octets (`413`).
fn too_large() -> String {
    format!("a request to the gateway is at most {BODY_MAX} octets")
}

impl Gateway {
    /// A gateway of `cfg` over `internet` (a blocking internet, or the hosted client).
    #[must_use]
    pub fn new(
        cfg: Config,
        internet: impl Into<Fetching>,
        clock: Arc<dyn Clock>,
        sink: Box<dyn crate::log::Sink>,
    ) -> Gateway {
        let limiter = Limiter::new(cfg.limits.clone());
        let log = Log::new(cfg.env.name(), sink);
        // no block key: ids use a key made at start, good until a restart
        let key = cfg.block_key.map_or_else(crate::log::fresh_key, |k| k.0);
        let blocks = Blocks::new(key, &cfg.blocks);
        let abuse = Abuse::new(cfg.env.name(), cfg.abuse_dir.as_deref());
        Gateway {
            cfg,
            fetching: internet.into(),
            limiter,
            clock,
            log,
            blocks,
            abuse,
            metrics: Metrics::default(),
            counts: Rate::new(
                crate::counts::BURST,
                crate::counts::REFILL_S,
                crate::counts::CLIENTS_MAX,
            ),
            diag: Rate::new(crate::diag::BURST, crate::diag::REFILL_S, crate::diag::CLIENTS_MAX),
        }
    }

    /// Its metrics.
    #[must_use]
    pub(crate) fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    /// Counts a refusal of `kind`.
    pub(crate) fn refusal(&self, kind: RefusalKind) {
        self.metrics.inc(Metric::Refusals, &[("kind", kind.as_str())]);
    }

    /// The scrape's text: the counters, and the gauges read now (`ready`: the API listens).
    #[must_use]
    pub fn render_metrics(&self, ready: bool) -> String {
        use crate::metrics::gauge;
        let n = |x: usize| x as f64;
        let b = |x: u64| x as f64;
        let now = self.clock.now_ms();
        self.metrics.render(&[
            gauge(
                Metric::Info,
                &[("version", env!("CARGO_PKG_VERSION")), ("env", self.cfg.env.name())],
                1.0,
            ),
            gauge(Metric::Ready, &[], if ready { 1.0 } else { 0.0 }),
            gauge(Metric::ConnectionsOpen, &[], n(self.metrics.connections_open())),
            gauge(Metric::FetchesInFlight, &[], n(self.limiter.in_flight())),
            gauge(Metric::Clients, &[], n(self.limiter.clients())),
            gauge(Metric::DayBytes, &[], b(self.limiter.day_bytes())),
            gauge(Metric::DayLimitBytes, &[], b(self.cfg.limits.day)),
            gauge(Metric::RelaySocketsOpen, &[], n(self.limiter.sockets())),
            gauge(Metric::Blocks, &[], n(self.blocks.list(now).len())),
        ])
    }

    /// Its blocks.
    #[must_use]
    pub fn blocks(&self) -> &Blocks {
        &self.blocks
    }

    /// The clients' count-report buckets.
    #[must_use]
    pub(crate) fn counts(&self) -> &Rate {
        &self.counts
    }

    /// The clients' diagnostics-batch buckets.
    #[must_use]
    pub(crate) fn diag(&self) -> &Rate {
        &self.diag
    }

    /// Its store of abusers' addresses.
    #[must_use]
    pub(crate) fn abuse(&self) -> &Abuse {
        &self.abuse
    }

    /// Whether the client whose key is `client` is blocked now.
    #[must_use]
    pub(crate) fn is_blocked(&self, client: &Key) -> bool {
        self.blocks.blocked(&client.client, self.clock.now_ms())
    }

    /// Notes in the abuse store that client `client` (from `address`) was refused `r`, when `r` is an abuse limit
    /// ([`crate::blocks`]).
    pub(crate) fn note_abuse(&self, client: &Key, address: IpAddr, r: &Refusal) {
        let kind = r.kind();
        if !kind.is_abuse() {
            return;
        }
        let now = self.clock.now_ms();
        let hash = self.log.client(&client.client, now);
        let id = self.blocks.id(&client.client);
        if self.abuse.note(now, &client.client, &hash, &id, address, kind.as_str()) {
            self.metrics.inc(Metric::Abuse, &[("limit", kind.as_str())]);
            // the shipped log's event: the day's hash alone, never the address nor the block id
            self.log
                .event(now, "abuse", &[("client", &hash), ("limit", kind.as_str())]);
        }
    }

    /// Its configuration.
    #[must_use]
    pub(crate) fn config(&self) -> &Config {
        &self.cfg
    }

    /// Its limits' table.
    #[must_use]
    pub fn limiter(&self) -> &Arc<Limiter> {
        &self.limiter
    }

    /// Its clock.
    #[must_use]
    pub(crate) fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// Its log.
    #[must_use]
    pub(crate) fn log(&self) -> &Log {
        &self.log
    }

    /// The headers every API answer carries: `no-store`, `nosniff`, a resource policy for the site, and the CORS
    /// headers when the request's origin is the app's. They go on every answer to the app, refusals included (the
    /// server's `503` past its connections too), so the page can read why.
    pub(crate) fn finish(&self, r: Response, cors: bool) -> Response {
        let mut r = r
            .with("Cache-Control", "no-store")
            .with("X-Content-Type-Options", "nosniff")
            .with("Cross-Origin-Resource-Policy", "same-site")
            .with("Vary", "Origin");
        if cors {
            r = r
                .with("Access-Control-Allow-Origin", self.cfg.origin.clone())
                .with("Access-Control-Allow-Credentials", "true")
                .with("Access-Control-Expose-Headers", "Retry-After");
        }
        r
    }

    /// Whether `head` comes from the app's own origin (exactly one `Origin`, the environment's).
    pub(crate) fn is_app(&self, head: &Head) -> bool {
        head.one("origin") == Some(self.cfg.origin.as_str())
    }

    /// The client: its address (the edge's `CF-Connecting-IP` when trusted and well formed, else the connection's peer)
    /// and its key ([`Key`]: an IPv4 address or an IPv6 /64, and its network).
    pub(crate) fn client_of(&self, head: &Head, peer: IpAddr) -> (IpAddr, Key) {
        let edge = head
            .one("cf-connecting-ip")
            .filter(|_| self.cfg.trust_cf)
            .and_then(|v| v.trim().parse::<IpAddr>().ok());
        let address = edge.unwrap_or(peer);
        (address, Key::of(address))
    }

    /// Whether the gate admits `head`: its cookies, all of its `Cookie` headers' ([`Gate::admits`]).
    ///
    /// [`Gate::admits`]: crate::gate::Gate::admits
    pub(crate) fn gate_admits(&self, head: &Head) -> bool {
        let cookies = head.all("cookie").collect::<Vec<_>>().join("; ");
        let cookies = (!cookies.is_empty()).then_some(cookies.as_str());
        self.cfg.gate.admits(cookies, &self.cfg.cookie)
    }

    /// The `GET` answer to `client`: whether it fetches, its build, its gate's fingerprint, the wires it serves, and the
    /// relay's when it is on (a page asks once whether the gateway has a relay), with `relay_full` while the relay has
    /// no place for that client (a page whose socket was refused asks why: the browser hides the `429`).
    fn status(&self, client: &Key) -> Response {
        let mut body = serde_json::json!({
            "proxy": true,
            "build": self.cfg.build,
            "gate": self.cfg.gate.fingerprint(),
            "wire": WIRE,
            "env": self.cfg.env.name(),
        });
        if self.cfg.relay {
            body["relay"] = serde_json::json!(RELAY_WIRE);
            if !self.limiter.has_place(client) {
                body["relay_full"] = serde_json::json!(true);
            }
        }
        Response::new(200, "application/json", body.to_string().into_bytes())
    }

    /// One request's checks, in order, before its body is read: an answer now, or a fetch admitted whose body the
    /// server reads next ([`Gateway::fetch`]).
    pub(crate) fn check(&self, head: &Head, peer: IpAddr) -> Checked {
        let t0 = Instant::now();
        // whether the answer, a refusal included, carries the CORS headers: only for the app's origin
        let origin = head.one("origin");
        let cors = self.is_app(head);
        // method and path
        let path = head.path();
        let counts = path == COUNTS_V1;
        // diagnostics: their path is known only with `NGFXE_GW_DIAG=on`
        let diag = self.cfg.diag && path == DIAG_V1;
        if path != API_V1 && !counts && !diag {
            self.refusal(RefusalKind::Path);
            return Checked::Answer(self.finish(Response::plain(404, "no such path"), cors));
        }
        let method = head.method.as_str();
        if diag && !matches!(method, "POST" | "OPTIONS") {
            self.refusal(RefusalKind::Method);
            let r = Response::plain(405, "the diagnostics are sent by POST").with("Allow", "POST, OPTIONS");
            return Checked::Answer(self.finish(r, cors));
        }
        if counts && !matches!(method, "POST" | "OPTIONS") {
            self.refusal(RefusalKind::Method);
            let r = Response::plain(405, "the counts are sent by POST").with("Allow", "POST, OPTIONS");
            return Checked::Answer(self.finish(r, cors));
        }
        if !matches!(method, "GET" | "POST" | "OPTIONS") {
            self.refusal(RefusalKind::Method);
            let r =
                Response::plain(405, "the gateway answers GET, POST and OPTIONS").with("Allow", "GET, POST, OPTIONS");
            return Checked::Answer(self.finish(r, cors));
        }
        // the one app origin
        if (origin.is_some() && !cors) || (origin.is_none() && method != "GET") {
            self.refusal(RefusalKind::Origin);
            return Checked::Answer(self.finish(Response::plain(403, NOT_THE_APP), false));
        }
        // the preflight
        if method == "OPTIONS" {
            return Checked::Answer(self.preflight(head));
        }
        // a blocked client (the operator's block, by its id)
        let (address, client) = self.client_of(head, peer);
        if self.is_blocked(&client) {
            self.refused(&client, t0, RefusalKind::Blocked);
            return Checked::Answer(self.finish(Response::plain(403, BLOCKED), cors));
        }
        // the gate
        if !self.gate_admits(head) {
            if method == "POST" {
                self.refused(&client, t0, RefusalKind::Gate);
            } else {
                self.refusal(RefusalKind::Gate);
            }
            return Checked::Answer(self.finish(Response::plain(403, GATE_REFUSED), cors));
        }
        if counts {
            return crate::counts::check(self, head, &client, cors);
        }
        if diag {
            return crate::diag::check(self, head, &client, cors);
        }
        if method == "GET" {
            return Checked::Answer(self.finish(self.status(&client), cors));
        }
        // the body's type and size
        if !head.media_type().eq_ignore_ascii_case("application/octet-stream") {
            self.refusal(RefusalKind::Type);
            let r = Response::plain(415, "a request to the gateway is sent as application/octet-stream");
            return Checked::Answer(self.finish(r, cors));
        }
        if head.length().is_some_and(|n| n > BODY_MAX) {
            self.refusal(RefusalKind::Size);
            return Checked::Answer(self.finish(Response::plain(413, &too_large()), cors));
        }
        // the limits
        let now = self.clock.now_ms();
        match self.limiter.admit(&client, now) {
            Ok(ticket) => Checked::Fetch(Admitted {
                ticket,
                client,
                address,
                cors,
                t0,
            }),
            Err(r) => {
                self.refused(&client, t0, r.kind());
                self.note_abuse(&client, address, &r);
                Checked::Answer(self.busy(&r, cors))
            }
        }
    }

    /// The answer to a body that did not read (`why`): past its bound (`413`), not within the request's time (`408`),
    /// broken (`400`).
    pub(crate) fn unread_answer(&self, why: Unread, too_large: fn() -> String, cors: bool) -> Response {
        let r = match why {
            Unread::TooLarge => Response::plain(413, &too_large()),
            Unread::Late => Response::plain(408, "the request took too long"),
            Unread::Broken => Response::plain(400, "the request's body did not read"),
        };
        self.finish(r, cors)
    }

    /// An admitted fetch whose body did not read (`why`); gives back its place among the fetches in flight.
    #[must_use]
    pub(crate) fn unread(&self, a: Admitted, why: Unread) -> Response {
        let Admitted { ticket, cors, .. } = a;
        drop(ticket);
        self.refusal(match why {
            Unread::TooLarge => RefusalKind::Size,
            Unread::Late => RefusalKind::Late,
            Unread::Broken => RefusalKind::Broken,
        });
        self.unread_answer(why, too_large, cors)
    }

    /// An admitted fetch with its body read: decoded here; then, in one task where its fetcher runs
    /// ([`Fetching::apart`]), it takes a place at its site, fetches (the fetcher applies the hosted rules and the guard)
    /// and frees the place when the answer comes; then the answer is counted, logged and encoded ([`Gateway::end`]).
    /// Past the site's share it is refused (`429`).
    pub(crate) async fn fetch(&self, a: Admitted, body: &[u8]) -> Response {
        let (begun, mut ticket, req) = match self.decoded(a, body) {
            Ok(x) => x,
            Err(r) => return r,
        };
        let cors = begun.cors;
        let (answering, clock, host) = (self.fetching.answering(), Arc::clone(&self.clock), begun.host.clone());
        let fetched = self.fetching.apart(async move {
            let turn = answering.place(&mut ticket, &host).await;
            if matches!(turn, SiteTurn::Full | SiteTurn::TimedOut) {
                return Some((turn, None));
            }
            let answer = answering.answer(req).await?;
            ticket.finish(
                crate::log::outcome(&answer.outcome).1,
                failure(&answer.outcome),
                clock.now_ms(),
            );
            Some((turn, Some(answer)))
        });
        let Some((turn, answer)) = fetched.await.flatten() else {
            return self.fetch_failed(cors);
        };
        match turn {
            SiteTurn::Waited => self.metrics.inc(Metric::SiteWaits, &[("end", "slot")]),
            SiteTurn::TimedOut => self.metrics.inc(Metric::SiteWaits, &[("end", "refused")]),
            SiteTurn::AtOnce | SiteTurn::Full => {}
        }
        match answer {
            Some(answer) => self.end(begun, answer),
            None => {
                let r = Refusal::HostInFlight;
                self.refused(&begun.client, begun.t0, r.kind());
                self.busy(&r, cors)
            }
        }
    }

    /// The page reads this one too: a failure, not the network's.
    fn fetch_failed(&self, cors: bool) -> Response {
        self.finish(Response::plain(500, "the fetch failed"), cors)
    }

    /// Decodes an admitted fetch's body: what its end needs, its ticket and its request; or its `400`; or, for a page
    /// asked by address with the client's far addresses past their bound, a `429`.
    fn decoded(&self, a: Admitted, body: &[u8]) -> Result<(Begun, Ticket, NetRequest), Response> {
        let Admitted {
            ticket,
            client,
            address,
            cors,
            t0,
        } = a;
        let Ok(req) = ngfxe_emu_proto::decode_value::<NetRequest>(body) else {
            drop(ticket);
            self.refusal(RefusalKind::Decode);
            return Err(self.finish(
                Response::plain(400, "the body is not a request of the phone's gateway"),
                cors,
            ));
        };
        // a page asked by address counts as a relay link's far address (`Limiter::admit_far`): one bound on scanning
        // either way out, refused and noted as the relay does
        if let Some(far) = literal_of(&req)
            && let Err(r) = self.limiter.admit_far(&client, far.octets(), self.clock.now_ms())
        {
            drop(ticket);
            self.refused(&client, t0, r.kind());
            self.note_abuse(&client, address, &r);
            return Err(self.busy(&r, cors));
        }
        let (method, host) = crate::log::method_and_host(&req);
        Ok((
            Begun {
                id: req.id,
                client,
                cors,
                t0,
                method,
                host,
            },
            ticket,
            req,
        ))
    }

    /// A fetch's end: its `answer` counted, logged and encoded.
    #[must_use]
    fn end(&self, b: Begun, answer: NetAnswer) -> Response {
        let Begun {
            id,
            client,
            cors,
            t0,
            method: m,
            host,
        } = b;
        let answer = NetAnswer { id, ..answer };
        let (outcome, bytes) = crate::log::outcome(&answer.outcome);
        let end = self.clock.now_ms();
        let counted = FetchOutcome::of(&answer.outcome).as_str();
        self.metrics.inc(Metric::Fetches, &[("outcome", counted)]);
        self.metrics.add(Metric::FetchBytes, &[], bytes as f64);
        self.metrics.fetch_seconds(t0.elapsed().as_secs_f64());
        self.log.write(
            end,
            &client.client,
            &Line {
                method: m,
                host,
                outcome,
                bytes,
                ms: crate::ms(t0.elapsed()),
            },
        );
        match ngfxe_emu_proto::encode_value(&answer) {
            Ok(out) => self.finish(Response::new(200, "application/octet-stream", out), cors),
            Err(_) => self.finish(Response::plain(500, "the answer did not encode"), cors),
        }
    }

    /// The CORS preflight (the origin already the app's): `POST` or `GET`, with no header but `Content-Type`.
    fn preflight(&self, head: &Head) -> Response {
        let method_ok = head
            .one("access-control-request-method")
            .is_some_and(|m| m == "POST" || m == "GET");
        let headers_ok = head
            .all("access-control-request-headers")
            .flat_map(|v| v.split(','))
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .all(|h| h.eq_ignore_ascii_case("content-type"));
        if !method_ok || !headers_ok {
            return self.finish(
                Response::plain(403, "the gateway takes a POST of application/octet-stream"),
                false,
            );
        }
        self.finish(Response::new(204, "text/plain", Vec::new()), true)
            .with("Access-Control-Allow-Methods", "GET, POST")
            .with("Access-Control-Allow-Headers", "Content-Type")
            .with("Access-Control-Max-Age", PREFLIGHT_MAX_AGE.to_string())
    }

    /// A limit's `429`.
    pub(crate) fn busy(&self, r: &Refusal, cors: bool) -> Response {
        self.finish(Response::plain(429, &r.words()), cors)
            .with("Retry-After", r.retry_after().to_string())
    }

    /// Refuses a request of `client` (`kind`): counted and logged (a client's first refusal of a kind in a minute is a
    /// line; the rest are counted: [`Log::refused`]).
    fn refused(&self, client: &Key, t0: Instant, kind: RefusalKind) {
        self.refusal(kind);
        self.log.refused(
            self.clock.now_ms(),
            &client.client,
            kind.outcome(),
            crate::ms(t0.elapsed()),
        );
    }
}
