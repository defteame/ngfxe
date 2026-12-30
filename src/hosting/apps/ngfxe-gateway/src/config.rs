// SPDX-License-Identifier: MPL-2.0

//! What the server is told: its environment, the app's origin, the access gate, the limits and the switches, all from
//! the environment's variables, which the deployment sets (`deploy/charts/ngfxe-gateway`, `deploy/local/compose.yaml`).
//! Each variable's meaning, default and unit are in `contract.json`; a test holds the code and the README to it.
//! Nothing is secret but the block key, which is never printed. A switch is `on` or `off` (`1` and `0` read the same).
//!
//! Refused at start: no gate on an origin that is not loopback; a hosted environment on a loopback origin, or a local
//! one on a public origin; loopback allowed on a public origin; a malformed value.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use ngfxe_host_fetch::Guard;

use crate::gate::Gate;

/// The environment a gateway serves.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Env {
    /// `gw.ngfxe.com`, for `app.ngfxe.com`.
    Prod,
    /// `gw-dev.ngfxe.com`, for `app-dev.ngfxe.com`.
    Dev,
    /// A gateway on this machine, for a page on a loopback origin.
    Local,
}

impl Env {
    /// Its name, as the log and `GET` write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Env::Prod => "prod",
            Env::Dev => "dev",
            Env::Local => "local",
        }
    }
}

/// What answers the phones' fetches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The network, under the hosted policy.
    Network,
    /// A canned internet's folder (`DIR/<host>/<path>`): no network.
    Canned(std::path::PathBuf),
}

/// The limits \[S\].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// A client's burst of requests.
    pub burst: u32,
    /// … refilled at this many a minute.
    pub per_minute: u32,
    /// A client's pages a day, octets.
    pub client_day: u64,
    /// A network's pages a day, all its clients together (an IPv4 /24, an IPv6 /48), octets \[S\]: four clients' worth,
    /// enough for an office or a carrier's NAT, too little for one actor's range to spend the environment's day.
    pub network_day: u64,
    /// All clients' pages a day, octets (0: no cap).
    pub day: u64,
    /// Fetches in flight at once.
    pub in_flight: usize,
    /// … of one client at most (its fair share is less while many are busy: [`crate::limits`]).
    pub client_in_flight: usize,
    /// … of one network \[S\]: four clients' worth, so one network never holds every slot.
    pub network_in_flight: usize,
    /// … at one site (the asked host), all clients together \[S\]: a slow or targeted site never holds every slot, nor
    /// is hammered through the gateway.
    pub host_in_flight: usize,
    /// More than this many failed lookups or connections (`Refused`, `Timeout`, `NoSuchName`, `Blocked`) in
    /// [`Limits::scan_window`] …
    pub scan_failures: usize,
    /// … at this many sites or more (a site that is down pauses none of its readers) \[S\] …
    pub scan_destinations: usize,
    /// … in this long …
    pub scan_window: Duration,
    /// … and the client is `Busy` this long.
    pub scan_pause: Duration,
    /// Connections open at once (past them: refused at once).
    pub connections: usize,
    /// A kept-alive connection idle this long is closed: longer than `cloudflared`'s 90 s keep-alive, so the tunnel
    /// closes first and never races its next request.
    pub idle: Duration,
    /// A request's head and body within this long once it has begun.
    pub request_time: Duration,
    /// The relay's sockets open at once \[S\] (each holds a thread waiting on its far ends, and up to four links).
    pub relay_sockets: usize,
    /// … of one client \[S\] (one a phone; a second while a page reloads): a school's or a carrier's address is many
    /// people's, so eight phones at once have one behind it.
    pub client_relay_sockets: usize,
    /// … of one network \[S\]: half of them, as of the fetches. A line's many /64s and its IPv4 address together still
    /// leave eight to everybody else.
    pub network_relay_sockets: usize,
    /// A relay link's far end opened within this long (the session's `ngfxe_emu_proto::relay::CONNECT_S`) …
    pub link_connect: Duration,
    /// … the link ended after this long with nothing either way (`IDLE_S`) …
    pub link_idle: Duration,
    /// … after this long in all (`LIFE_S`) …
    pub link_life: Duration,
    /// … or past this many octets either way (`OCTETS_MAX`).
    pub link_octets: u64,
    /// At most this many far addresses for one client's relay links in [`Limits::scan_window`], pages asked by address
    /// included \[S\]: a person's apps reach a few sites, a scan many.
    pub relay_destinations: usize,
}

/// The day's cap of an environment, MiB \[S\].
fn day_mib(env: Env) -> u64 {
    match env {
        Env::Prod => 5 * 1024,
        Env::Dev | Env::Local => 1024,
    }
}

impl Limits {
    /// The limits of `env`.
    #[must_use]
    pub fn of(env: Env) -> Limits {
        Limits {
            burst: 60,
            per_minute: 30,
            client_day: 64 * 1024 * 1024,
            network_day: 256 * 1024 * 1024,
            day: day_mib(env) * 1024 * 1024,
            in_flight: 32,
            client_in_flight: 4,
            network_in_flight: 16,
            host_in_flight: 8,
            scan_failures: 20,
            scan_destinations: 4,
            scan_window: Duration::from_secs(600),
            scan_pause: Duration::from_secs(600),
            connections: 1024,
            idle: Duration::from_secs(120),
            request_time: Duration::from_secs(10),
            relay_sockets: 32,
            client_relay_sockets: 8,
            network_relay_sockets: 16,
            relay_destinations: 32,
            link_connect: Duration::from_secs(ngfxe_emu_proto::relay::CONNECT_S),
            link_idle: Duration::from_secs(ngfxe_emu_proto::relay::IDLE_S),
            link_life: Duration::from_secs(ngfxe_emu_proto::relay::LIFE_S),
            link_octets: ngfxe_emu_proto::relay::OCTETS_MAX,
        }
    }
}

/// The gateway's configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// The environment.
    pub env: Env,
    /// The app's origin, exactly as a browser sends it (`https://app.ngfxe.com`): the one origin answered with CORS.
    pub origin: String,
    /// The access code's cookie.
    pub cookie: String,
    /// What admits a request.
    pub gate: Gate,
    /// The image's digest (`sha256:…`), or `local`.
    pub build: String,
    /// The server's own addresses (refused by the guard).
    pub own: Vec<IpAddr>,
    /// Domains refused by name with every subdomain.
    pub refuse: Vec<String>,
    /// The API's address.
    pub listen: SocketAddr,
    /// The health checks' address.
    pub admin: SocketAddr,
    /// The metrics port's address: the admin's interface, `NGFXE_GW_METRICS_PORT`'s port. It serves `GET /metrics`
    /// alone, so a scraper is let reach it and never the admin port.
    pub metrics: SocketAddr,
    /// What answers the fetches.
    pub source: Source,
    /// The limits.
    pub limits: Limits,
    /// The guard lets loopback through (local only).
    pub allow_loopback: bool,
    /// A client is keyed by `CF-Connecting-IP` (set by the edge in front, and trusted only when asked: nothing must reach
    /// the gateway around the edge), else by the connection's peer.
    pub trust_cf: bool,
    /// The relay's WebSocket is served (`NGFXE_GW_RELAY=on`).
    pub relay: bool,
    /// The TCP ports the relay reaches ([`RELAY_TCP`] unless `NGFXE_GW_RELAY_TCP` says otherwise), ascending.
    pub relay_tcp: Vec<u16>,
    /// The UDP ports the relay reaches (`RELAY_UDP`: none, unless `NGFXE_GW_RELAY_UDP` says otherwise), ascending.
    pub relay_udp: Vec<u16>,
    /// The log's folder: a file a day, kept seven days ([`crate::days::Days`]); none, standard output.
    pub log_dir: Option<std::path::PathBuf>,
    /// The log's folder at most, octets ([`crate::days::Days::with_max`]).
    pub log_max: u64,
    /// At the stop, how long the connections and the relay's sockets are given to finish (`server`): within
    /// a pod's grace, less its `preStop` pause.
    pub drain: Duration,
    /// The block ids' key (none: one made at start).
    pub block_key: Option<BlockKey>,
    /// The blocks kept across restarts: an id and its end, ms (`u64::MAX`: none).
    pub blocks: Vec<(String, u64)>,
    /// The operator's store of abusers' addresses: its folder (none: memory).
    pub abuse_dir: Option<std::path::PathBuf>,
    /// The models the app's counts name; another is counted as `other` (a bound on the metrics' series).
    pub count_models: Vec<String>,
    /// A development build's diagnostics are taken (`NGFXE_GW_DIAG=on`; never in prod).
    pub diag: bool,
    /// The runtime's worker threads (none: [`Config::workers`]'s count).
    pub workers: Option<usize>,
}

impl Config {
    /// The guard its fetches and the relay's far ends go through: the server's own addresses refused, loopback let
    /// through when allowed.
    #[must_use]
    pub fn guard(&self) -> Guard {
        Guard {
            own: self.own.clone(),
            loopback: self.allow_loopback,
        }
    }

    /// The log's lines of `day`, when they go to its folder ([`Config::log_dir`]); none, when to standard output.
    #[must_use]
    pub(crate) fn log_day(&self, day: &str) -> Option<crate::days::DayLines> {
        self.log_dir
            .as_deref()
            .map(|dir| crate::days::DayLines::in_folder(dir, day))
    }

    /// The runtime's worker threads: `NGFXE_GW_WORKERS`, or the cores the process may use — on Linux its CPU affinity
    /// and its cgroup's CPU quota (a container's share, `taskset`'s), as `std::thread::available_parallelism` reads
    /// them; on Windows every core, its affinity not read.
    #[must_use]
    pub fn workers(&self) -> usize {
        self.workers
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get))
    }
}

/// The models the app's counts name unless `NGFXE_GW_COUNT_MODELS` says otherwise: the contract's `counts.models`,
/// which the app reads too.
fn contract_models() -> Vec<String> {
    let c: serde_json::Value = serde_json::from_str(include_str!("../contract.json")).unwrap_or_default();
    c["counts"]["models"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// The block ids' key (`NGFXE_GW_BLOCK_KEY`): a Secret's, never printed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BlockKey(pub [u8; 32]);

impl std::fmt::Debug for BlockKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlockKey(..)")
    }
}

/// `NGFXE_GW_BLOCKS`: ids, each with its end (`:YYYY-MM-DD`, 00:00 UTC) or none.
fn blocks_of(v: &str) -> Result<Vec<(String, u64)>, String> {
    let mut out = Vec::new();
    for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (id, end) = match item.split_once(':') {
            Some((id, day)) => {
                let n = crate::days::day_number(day)
                    .and_then(|n| u64::try_from(n).ok())
                    .ok_or_else(|| format!("NGFXE_GW_BLOCKS: {item:?}: an id's end is a day, YYYY-MM-DD"))?;
                (id, n.saturating_mul(crate::limits::DAY_MS))
            }
            None => (item, u64::MAX),
        };
        if !crate::blocks::is_id(id) {
            return Err(format!(
                "NGFXE_GW_BLOCKS: {id:?}: a block id is 16 lower-case hexadecimal digits"
            ));
        }
        out.push((id.to_owned(), end));
    }
    Ok(out)
}

/// A switch's value: unset, `0` or `off` is off; `1` or `on` is on; anything else is refused.
fn switch(name: &str, v: Option<&str>) -> Result<bool, String> {
    match v {
        None | Some("0" | "off") => Ok(false),
        Some("1" | "on") => Ok(true),
        Some(o) => Err(format!("{name}={o:?}: 0, 1, on or off")),
    }
}

/// Whether an origin is a loopback one: `http://` on a loopback host ([`ngfxe_host::url::is_loopback_host`]), with or
/// without a port.
#[must_use]
pub(crate) fn is_loopback_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://") else {
        return false;
    };
    let host = match rest.rsplit_once(':') {
        Some((h, p)) if p.bytes().all(|c| c.is_ascii_digit()) && !p.is_empty() => h,
        _ => rest,
    };
    ngfxe_host::url::is_loopback_host(host)
}

/// An origin as a browser writes it: a scheme, a host and an optional port, no path, no trailing slash.
fn origin_form(s: &str) -> Result<String, String> {
    let o = s.trim().trim_end_matches('/').to_owned();
    let rest = o
        .strip_prefix("https://")
        .or_else(|| o.strip_prefix("http://"))
        .ok_or_else(|| format!("{o:?}: an origin is http:// or https:// and a host"))?;
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) || rest.bytes().any(|c| c.is_ascii_uppercase()) {
        return Err(format!(
            "{o:?}: an origin is a scheme and a host (lower case) with an optional port"
        ));
    }
    Ok(o)
}

impl Config {
    /// The configuration the variables give; `var` reads one (the binary passes the process's environment).
    ///
    /// # Errors
    ///
    /// Why the gateway must not start.
    pub fn from_vars(var: &dyn Fn(&str) -> Option<String>) -> Result<Config, String> {
        let get = |k: &str| var(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let env = match get("NGFXE_GW_ENV").as_deref() {
            Some("prod") => Env::Prod,
            Some("dev") => Env::Dev,
            Some("local") => Env::Local,
            Some(o) => return Err(format!("NGFXE_GW_ENV={o:?}: prod, dev or local")),
            None => return Err(String::from("NGFXE_GW_ENV is not set (prod, dev or local)")),
        };
        let origin = origin_form(&get("NGFXE_GW_ORIGIN").ok_or("NGFXE_GW_ORIGIN is not set (the app's origin)")?)?;
        let loopback = is_loopback_origin(&origin);
        match (env, loopback) {
            (Env::Local, false) => {
                return Err(format!("{origin}: a local gateway serves a loopback origin only"));
            }
            (Env::Prod | Env::Dev, true) => {
                return Err(format!(
                    "{origin}: a hosted gateway serves its app's https:// origin, not a loopback one"
                ));
            }
            (Env::Prod | Env::Dev, false) if !origin.starts_with("https://") => {
                return Err(format!("{origin}: a hosted gateway serves an https:// origin"));
            }
            _ => {}
        }
        let gate = match get("NGFXE_GW_GATE") {
            Some(g) => Gate::parse(&g).map_err(|e| format!("NGFXE_GW_GATE: {e}"))?,
            None if loopback => Gate::Off,
            None => {
                return Err(String::from(
                    "NGFXE_GW_GATE is not set: a gateway on a public origin starts only with the code's hashes or \
                     `public`",
                ));
            }
        };
        let build = match (env, get("NGFXE_GW_BUILD")) {
            (_, Some(b))
                if b.strip_prefix("sha256:")
                    .is_some_and(|h| ngfxe_digest::is_lower_hex(h, 64)) =>
            {
                b
            }
            (Env::Local, None) => String::from("local"),
            (Env::Local, Some(b)) if b == "local" => b,
            (_, b) => {
                return Err(format!(
                    "NGFXE_GW_BUILD={:?}: the image's digest, sha256: and 64 lower-case hexadecimal digits",
                    b.unwrap_or_default()
                ));
            }
        };
        let own = match get("NGFXE_GW_OWN") {
            Some(list) => list
                .split(',')
                .map(|a| {
                    a.trim()
                        .parse::<IpAddr>()
                        .map_err(|_| format!("NGFXE_GW_OWN: {a:?} is not an address"))
                })
                .collect::<Result<Vec<_>, _>>()?,
            None => Vec::new(),
        };
        let refuse = get("NGFXE_GW_REFUSE").map_or_else(
            || vec![String::from("ngfxe.com")],
            |l| {
                l.split(',')
                    .map(|d| d.trim().to_ascii_lowercase())
                    .filter(|d| !d.is_empty())
                    .collect()
            },
        );
        let addr = |k: &str, default: &str| -> Result<SocketAddr, String> {
            let v = get(k).unwrap_or_else(|| String::from(default));
            v.parse().map_err(|_| format!("{k}={v:?}: an address and a port"))
        };
        let local = env == Env::Local;
        let listen = addr("NGFXE_GW_LISTEN", if local { "127.0.0.1:8434" } else { "0.0.0.0:8080" })?;
        let admin = addr("NGFXE_GW_ADMIN", admin_default(local))?;
        let metrics_port = match get("NGFXE_GW_METRICS_PORT") {
            None => metrics_default(local),
            Some(p) => p
                .parse::<u16>()
                .map_err(|_| format!("NGFXE_GW_METRICS_PORT={p:?}: a port (0: any free one)"))?,
        };
        let metrics = SocketAddr::new(admin.ip(), metrics_port);
        let source = match get("NGFXE_GW_INTERNET").as_deref() {
            None | Some("network") => Source::Network,
            Some(s) => match s.strip_prefix("canned:") {
                Some(dir) if !dir.is_empty() => Source::Canned(dir.into()),
                _ => return Err(format!("NGFXE_GW_INTERNET={s:?}: network, or canned:DIR")),
            },
        };
        let mut limits = Limits::of(env);
        if let Some(m) = get("NGFXE_GW_DAY_MIB") {
            let mib: u64 = m
                .parse()
                .map_err(|_| format!("NGFXE_GW_DAY_MIB={m:?}: a number of MiB"))?;
            limits.day = mib * 1024 * 1024;
        }
        let allow_loopback = switch("NGFXE_GW_ALLOW_LOOPBACK", get("NGFXE_GW_ALLOW_LOOPBACK").as_deref())?;
        if allow_loopback && !loopback {
            return Err(String::from(
                "NGFXE_GW_ALLOW_LOOPBACK: only a gateway on a loopback origin",
            ));
        }
        // a client-address header is trusted only when asked: reached around the proxy that sets it, the gateway would
        // let any client choose the address its limits, log and scan pause are keyed by
        let trust_cf = switch("NGFXE_GW_TRUST_CF", get("NGFXE_GW_TRUST_CF").as_deref())?;
        let relay = switch("NGFXE_GW_RELAY", get("NGFXE_GW_RELAY").as_deref())?;
        // diagnostics: never in prod, whose pages carry no collector
        let diag = switch("NGFXE_GW_DIAG", get("NGFXE_GW_DIAG").as_deref())?;
        if diag && env == Env::Prod {
            return Err(String::from(
                "NGFXE_GW_DIAG=on: a development build's diagnostics, never prod's",
            ));
        }
        let relay_tcp = match get("NGFXE_GW_RELAY_TCP") {
            None => RELAY_TCP.to_vec(),
            Some(l) => ports("NGFXE_GW_RELAY_TCP", &l, true)?,
        };
        // empty is a value here (no UDP): read without `get`'s filter
        let relay_udp = match var("NGFXE_GW_RELAY_UDP") {
            None => RELAY_UDP.to_vec(),
            Some(l) => ports("NGFXE_GW_RELAY_UDP", &l, false)?,
        };
        let log_dir = get("NGFXE_GW_LOG_DIR").map(std::path::PathBuf::from);
        let block_key = match get("NGFXE_GW_BLOCK_KEY") {
            None => None,
            Some(k) => Some(BlockKey(
                ngfxe_digest::unhex::<32>(&k).ok_or("NGFXE_GW_BLOCK_KEY: 64 hexadecimal digits (32 octets)")?,
            )),
        };
        let blocks = match get("NGFXE_GW_BLOCKS") {
            None => Vec::new(),
            Some(v) => blocks_of(&v)?,
        };
        if !blocks.is_empty() && block_key.is_none() {
            return Err(String::from(
                "NGFXE_GW_BLOCKS: its ids are NGFXE_GW_BLOCK_KEY's; set the key too",
            ));
        }
        let abuse_dir = get("NGFXE_GW_ABUSE_DIR").map(std::path::PathBuf::from);
        let workers = match get("NGFXE_GW_WORKERS") {
            None => None,
            Some(w) => match w.parse::<usize>() {
                Ok(n @ 1..=256) => Some(n),
                _ => return Err(format!("NGFXE_GW_WORKERS={w:?}: a count of worker threads, 1 to 256")),
            },
        };
        let count_models = match get("NGFXE_GW_COUNT_MODELS") {
            None => contract_models(),
            Some(v) => {
                let models: Vec<String> = v
                    .split(',')
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned)
                    .collect();
                let ok = |m: &String| {
                    m.len() <= 32
                        && m != crate::counts::OTHER
                        && m.bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
                };
                if let Some(bad) = models.iter().find(|m| !ok(m)) {
                    return Err(format!(
                        "NGFXE_GW_COUNT_MODELS: {bad:?}: a model's id is at most 32 of a-z, 0-9, - and _"
                    ));
                }
                if models.len() > 64 {
                    return Err(String::from("NGFXE_GW_COUNT_MODELS: at most 64 models"));
                }
                models
            }
        };
        if abuse_dir.is_some() && abuse_dir == log_dir {
            return Err(String::from(
                "NGFXE_GW_ABUSE_DIR: a folder of its own, never the log's (whose lines are shipped)",
            ));
        }
        let drain = match get("NGFXE_GW_DRAIN_S") {
            None => DRAIN,
            Some(s) => match s.parse::<u64>() {
                Ok(n) if n <= 600 => Duration::from_secs(n),
                _ => return Err(format!("NGFXE_GW_DRAIN_S={s:?}: a number of seconds, at most 600")),
            },
        };
        let log_max = match get("NGFXE_GW_LOG_MAX_MIB") {
            None => crate::days::DAYS_MAX_MIB,
            Some(m) => match m.parse::<u64>() {
                Ok(n) if n > 0 => n,
                _ => return Err(format!("NGFXE_GW_LOG_MAX_MIB={m:?}: a number of MiB, at least 1")),
            },
        } * 1024
            * 1024;
        let cookie = get("NGFXE_GW_COOKIE").unwrap_or_else(|| format!("__Secure-ngfxe_code_{}", env.name()));
        Ok(Config {
            env,
            origin,
            cookie,
            gate,
            build,
            own,
            refuse,
            listen,
            admin,
            metrics,
            source,
            limits,
            allow_loopback,
            trust_cf,
            relay,
            relay_tcp,
            relay_udp,
            log_dir,
            log_max,
            drain,
            block_key,
            blocks,
            abuse_dir,
            count_models,
            diag,
            workers,
        })
    }

    /// A local gateway for the loopback `origin`, on `listen` and `admin` (its metrics on any free port of the admin's
    /// interface), fetching from `source`, all else as [`Config::from_vars`] gives for `NGFXE_GW_ENV=local` (the gate
    /// off): what the tests and a local stack start.
    ///
    /// # Panics
    ///
    /// `origin` is not a loopback origin.
    #[must_use]
    pub fn local(origin: &str, listen: SocketAddr, admin: SocketAddr, source: Source) -> Config {
        let vars = |k: &str| match k {
            "NGFXE_GW_ENV" => Some(String::from("local")),
            "NGFXE_GW_ORIGIN" => Some(origin.to_owned()),
            _ => None,
        };
        let c = Config::from_vars(&vars).unwrap_or_else(|e| panic!("{origin}: not a loopback origin ({e})"));
        Config {
            listen,
            admin,
            metrics: SocketAddr::new(admin.ip(), 0),
            source,
            ..c
        }
    }
}

/// The admin port's default address: every interface for a hosted gateway, loopback for a `local` one.
/// `ngfxe-gateway health` asks it too (an unspecified address on loopback).
#[must_use]
pub fn admin_default(local: bool) -> &'static str {
    if local { "127.0.0.1:8435" } else { "0.0.0.0:8081" }
}

/// The metrics port's default: 8082 for a hosted gateway, 8436 for a `local` one (beside its 8434 and 8435).
const fn metrics_default(local: bool) -> u16 {
    if local { 8436 } else { 8082 }
}

/// At the stop, how long the connections and the relay's sockets are given by default \[S\]: within Kubernetes' default
/// grace of 30 s, with room for a `preStop` pause and a margin.
pub(crate) const DRAIN: Duration = Duration::from_secs(20);

/// The TCP ports the relay reaches by default \[S\]: the web (80, 443, 8080) and mail reading (POP3 110, IMAP 143, TLS
/// 993, 995), which the phones' Java apps and mail clients use. Never mail sending (25, 465, 587), a remote shell, a
/// desktop or a file share (22, 23, 3389, 445, 5900 …): a relay open to everyone would carry scans and brute force
/// to them from the server's address.
pub const RELAY_TCP: [u16; 7] = [80, 110, 143, 443, 993, 995, 8080];

/// The UDP ports the relay reaches by default \[S\]: none. The emulated operator answers the phones' name lookups, and
/// no public WAP gateway answers on UDP.
pub(crate) const RELAY_UDP: [u16; 0] = [];

/// A list of ports: comma-separated, each 1–65535; `tcp`: never 25 (no mail is sent through the relay). Ascending, each
/// once; empty when the value is.
fn ports(name: &str, value: &str, tcp: bool) -> Result<Vec<u16>, String> {
    let mut out = Vec::new();
    for p in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match p.parse::<u16>() {
            Ok(0) | Err(_) => return Err(format!("{name}={value:?}: {p:?} is not a port (1-65535)")),
            Ok(25) if tcp => return Err(format!("{name}={value:?}: 25, the mail port, is never relayed")),
            Ok(n) => out.push(n),
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Result<Config, String> {
        let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        Config::from_vars(&move |k| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()))
    }

    const HASH: &str = "8d969eef6ecad3c29a3a629280e686cf0c3f5d5a86aff3ca12020c923adc6c92";
    const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn a_hosted_gateway_starts_only_with_its_gate() {
        let c = vars(&[
            ("NGFXE_GW_ENV", "prod"),
            ("NGFXE_GW_ORIGIN", "https://app.ngfxe.com/"),
            ("NGFXE_GW_GATE", HASH),
            ("NGFXE_GW_BUILD", DIGEST),
            ("NGFXE_GW_OWN", "203.0.113.7, 2001:db8::7"),
        ])
        .unwrap();
        assert_eq!(c.origin, "https://app.ngfxe.com");
        assert_eq!(c.cookie, "__Secure-ngfxe_code_prod");
        assert_eq!((c.listen.port(), c.admin.port()), (8080, 8081));
        assert_eq!(c.limits.day, 5 * 1024 * 1024 * 1024);
        assert_eq!(c.own.len(), 2);
        assert_eq!(c.refuse, ["ngfxe.com"]);
        assert!(
            !c.trust_cf && !c.allow_loopback && !c.relay,
            "no client-address header trusted, and the relay off, unless asked"
        );
        let mut behind = vec![
            ("NGFXE_GW_ENV", "prod"),
            ("NGFXE_GW_ORIGIN", "https://app.ngfxe.com"),
            ("NGFXE_GW_GATE", HASH),
            ("NGFXE_GW_BUILD", DIGEST),
        ];
        assert!(
            !vars(&behind).unwrap().trust_cf,
            "a hosted gateway trusts no forwarded header by default"
        );
        behind.push(("NGFXE_GW_TRUST_CF", "1"));
        assert!(
            vars(&behind).unwrap().trust_cf,
            "behind an edge that sets it, when asked"
        );
        let ok = [
            ("NGFXE_GW_ENV", "dev"),
            ("NGFXE_GW_ORIGIN", "https://app-dev.ngfxe.com"),
            ("NGFXE_GW_GATE", "public"),
            ("NGFXE_GW_BUILD", DIGEST),
        ];
        assert_eq!(vars(&ok).unwrap().gate, Gate::Public);
        let mut on = ok.to_vec();
        on.push(("NGFXE_GW_RELAY", "on"));
        assert!(vars(&on).unwrap().relay);
        for (k, v, why) in [
            ("NGFXE_GW_GATE", "", "no gate on a public origin"),
            ("NGFXE_GW_BUILD", "latest", "a build that is not a digest"),
            (
                "NGFXE_GW_ORIGIN",
                "http://127.0.0.1:8431",
                "a hosted gateway on a loopback origin",
            ),
            (
                "NGFXE_GW_ORIGIN",
                "http://app-dev.ngfxe.com",
                "a hosted gateway on http://",
            ),
            (
                "NGFXE_GW_ORIGIN",
                "https://app-dev.ngfxe.com/x",
                "an origin with a path",
            ),
            ("NGFXE_GW_ALLOW_LOOPBACK", "1", "loopback allowed on a public origin"),
            ("NGFXE_GW_ENV", "staging", "an environment it does not know"),
            ("NGFXE_GW_RELAY", "yes", "a relay neither on nor off"),
        ] {
            let mut v2: Vec<(&str, &str)> = ok.iter().copied().filter(|(n, _)| *n != k).collect();
            v2.push((k, v));
            assert!(vars(&v2).is_err(), "{why}");
        }
    }

    /// The variables' names in `text` (the prefix is split in two here, so this test names none itself).
    fn names(text: &str) -> std::collections::BTreeSet<String> {
        let prefix = concat!("NGFXE", "_GW_");
        let mut out = std::collections::BTreeSet::new();
        let mut rest = text;
        while let Some(k) = rest.find(prefix) {
            let tail = &rest[k..];
            let end = tail
                .bytes()
                .position(|c| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'))
                .unwrap_or(tail.len());
            out.insert(tail[..end].to_owned());
            rest = &tail[end..];
        }
        out
    }

    /// The contract (`contract.json`) names every variable the code reads and the README describes, and its defaults
    /// are the code's.
    #[test]
    fn the_contract_lists_every_variable_with_the_codes_defaults() {
        let contract: serde_json::Value = serde_json::from_str(include_str!("../contract.json")).unwrap();
        let entries = contract["variables"].as_array().unwrap();
        let listed: std::collections::BTreeSet<String> =
            entries.iter().map(|v| v["name"].as_str().unwrap().to_owned()).collect();
        assert_eq!(listed.len(), entries.len(), "a variable listed twice");
        let mut code = names(include_str!("config.rs"));
        code.extend(names(include_str!("main.rs")));
        assert_eq!(code, listed, "the variables the code reads, and the contract's");
        assert_eq!(
            names(include_str!("../README.md")),
            listed,
            "the README's, and the contract's"
        );
        let default = |name: &str, env: &str| {
            let d = &entries.iter().find(|v| v["name"] == name).unwrap()["default"];
            if d.is_object() { d[env].clone() } else { d.clone() }
        };
        for (env, origin, gate) in [
            ("prod", "https://app.ngfxe.com", HASH),
            ("dev", "https://app-dev.ngfxe.com", "public"),
            ("local", "http://127.0.0.1:8431", ""),
        ] {
            let mut v = vec![("NGFXE_GW_ENV", env), ("NGFXE_GW_ORIGIN", origin)];
            if env != "local" {
                v.extend([("NGFXE_GW_GATE", gate), ("NGFXE_GW_BUILD", DIGEST)]);
            }
            let c = vars(&v).unwrap();
            assert_eq!(
                default("NGFXE_GW_LISTEN", env),
                serde_json::json!(c.listen.to_string()),
                "{env}"
            );
            assert_eq!(
                default("NGFXE_GW_ADMIN", env),
                serde_json::json!(c.admin.to_string()),
                "{env}"
            );
            assert_eq!(
                default("NGFXE_GW_METRICS_PORT", env),
                serde_json::json!(c.metrics.port()),
                "{env}"
            );
            assert_eq!(
                c.metrics.ip(),
                c.admin.ip(),
                "{env}: the metrics on the admin's interface"
            );
            assert_eq!(
                default("NGFXE_GW_DAY_MIB", env),
                serde_json::json!(c.limits.day / (1024 * 1024)),
                "{env}"
            );
            assert_eq!(
                default("NGFXE_GW_LOG_MAX_MIB", env),
                serde_json::json!(c.log_max / (1024 * 1024)),
                "{env}"
            );
            assert_eq!(
                default("NGFXE_GW_REFUSE", env),
                serde_json::json!(c.refuse.join(",")),
                "{env}"
            );
            let joined = |p: &[u16]| p.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
            assert_eq!(
                default("NGFXE_GW_RELAY_TCP", env),
                serde_json::json!(joined(&c.relay_tcp)),
                "{env}"
            );
            assert_eq!(
                default("NGFXE_GW_RELAY_UDP", env),
                serde_json::json!(joined(&c.relay_udp)),
                "{env}"
            );
            // what a fence reads: the relay's ports, the same
            assert_eq!(
                default("NGFXE_GW_DRAIN_S", env),
                serde_json::json!(c.drain.as_secs()),
                "{env}"
            );
            assert_eq!(contract["relay"]["tcp"], serde_json::json!(c.relay_tcp), "{env}");
            assert_eq!(contract["relay"]["udp"], serde_json::json!(c.relay_udp), "{env}");
        }
        assert!(
            vars(&[
                ("NGFXE_GW_ENV", "local"),
                ("NGFXE_GW_ORIGIN", "http://127.0.0.1:1"),
                ("NGFXE_GW_LOG_MAX_MIB", "0")
            ])
            .is_err()
        );
        let paths: Vec<&str> = contract["admin"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["path"].as_str().unwrap())
            .collect();
        assert_eq!(
            paths,
            [
                "/livez",
                "/readyz",
                "/log/<YYYY-MM-DD>",
                "/abuse/<YYYY-MM-DD>",
                "/block-id?client=<hash>",
                "POST /block?id=<id>&days=<n>",
                "POST /unblock?id=<id>",
                "/blocks",
                "/metrics"
            ]
        );
        let paths: Vec<&str> = contract["metrics_port"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["path"].as_str().unwrap())
            .collect();
        assert_eq!(paths, ["/metrics"], "the metrics port serves /metrics alone");
        let set = |p: &str| {
            vars(&[
                ("NGFXE_GW_ENV", "local"),
                ("NGFXE_GW_ORIGIN", "http://127.0.0.1:1"),
                ("NGFXE_GW_ADMIN", "127.0.0.1:9001"),
                ("NGFXE_GW_METRICS_PORT", p),
            ])
        };
        assert_eq!(set("9002").unwrap().metrics, "127.0.0.1:9002".parse().unwrap());
        assert_eq!(set("0").unwrap().metrics.port(), 0, "any free port");
        assert_eq!(set("").unwrap().metrics.port(), 8436, "unset: the default");
        for bad in ["65536", "-1", "127.0.0.1:9002"] {
            assert!(set(bad).is_err(), "{bad:?}");
        }
    }

    /// The contract's metrics and counts: the code's, name for name and key for key.
    #[test]
    fn the_contract_lists_the_metrics_and_the_counts_keys() {
        let contract: serde_json::Value = serde_json::from_str(include_str!("../contract.json")).unwrap();
        let listed: Vec<(String, String)> = contract["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["name"].as_str().unwrap().to_owned(),
                    m["type"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        let code: Vec<(String, String)> = crate::metrics::Metric::ALL
            .iter()
            .map(|m| (m.name().to_owned(), m.kind().as_str().to_owned()))
            .collect();
        assert_eq!(listed, code);
        let buckets: Vec<f64> = contract["metrics"][7]["buckets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b.as_f64().unwrap())
            .collect();
        assert_eq!(buckets, crate::metrics::SECONDS);
        let c = &contract["counts"];
        assert_eq!(c["path"], crate::COUNTS_V1);
        assert_eq!(c["wire"], crate::counts::COUNTS_WIRE);
        assert_eq!(c["octets_max"], crate::counts::COUNTS_MAX);
        assert_eq!(c["period_s_max"], crate::counts::PERIOD_MAX_S);
        assert_eq!(c["count_max"], crate::counts::VALUE_MAX);
        assert_eq!(c["speed"], serde_json::json!(crate::counts::SPEED));
        assert_eq!(c["failures"], serde_json::json!(crate::counts::FAILURES));
        assert_eq!(c["dsp"], serde_json::json!(crate::counts::DSP));
        assert_eq!(c["rate"]["refill_s"], crate::counts::REFILL_S);
        // the models: the default's, each a good id
        let local = vars(&[("NGFXE_GW_ENV", "local"), ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431")]).unwrap();
        assert!(!local.count_models.is_empty());
        assert_eq!(c["models"], serde_json::json!(local.count_models));
        let joined = local.count_models.join(",");
        let again = vars(&[
            ("NGFXE_GW_ENV", "local"),
            ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431"),
            ("NGFXE_GW_COUNT_MODELS", &joined),
        ])
        .unwrap();
        assert_eq!(again.count_models, local.count_models, "each a good id");
        assert!(
            vars(&[
                ("NGFXE_GW_ENV", "local"),
                ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431"),
                ("NGFXE_GW_COUNT_MODELS", "Bad Model")
            ])
            .is_err()
        );
        assert_eq!(c["rate"]["burst"].as_f64(), Some(crate::counts::BURST));
    }

    /// Diagnostics: off unless asked; on in dev and local; refused with prod; the contract's facts match the code.
    #[test]
    fn the_diagnostics_are_off_unless_asked_and_never_in_prod() {
        let local = [("NGFXE_GW_ENV", "local"), ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431")];
        assert!(!vars(&local).unwrap().diag);
        let mut on = local.to_vec();
        on.push(("NGFXE_GW_DIAG", "on"));
        assert!(vars(&on).unwrap().diag);
        let mut odd = local.to_vec();
        odd.push(("NGFXE_GW_DIAG", "yes"));
        assert!(vars(&odd).is_err());
        let prod = [
            ("NGFXE_GW_ENV", "prod"),
            ("NGFXE_GW_ORIGIN", "https://app.ngfxe.com"),
            ("NGFXE_GW_GATE", HASH),
            ("NGFXE_GW_BUILD", DIGEST),
        ];
        assert!(!vars(&prod).unwrap().diag, "prod as it runs");
        for v in ["on", "1"] {
            let mut prod_on = prod.to_vec();
            prod_on.push(("NGFXE_GW_DIAG", v));
            let err = vars(&prod_on).unwrap_err();
            assert!(err.contains("never prod's"), "{err}");
        }
        let contract: serde_json::Value = serde_json::from_str(include_str!("../contract.json")).unwrap();
        let d = &contract["diag"];
        assert_eq!(d["path"], crate::DIAG_V1);
        assert_eq!(d["wire"], crate::diag::DIAG_WIRE);
        assert_eq!(d["octets_max"], crate::diag::DIAG_MAX);
        assert_eq!(d["events_max"], crate::diag::EVENTS_MAX);
        assert_eq!(d["session_len"], crate::diag::SESSION_LEN);
        assert_eq!(d["seq_max"], crate::diag::SEQ_MAX);
        let kinds: Vec<&str> = crate::diag::KINDS.iter().map(|(k, _)| *k).collect();
        assert_eq!(d["kinds"], serde_json::json!(kinds));
        assert_eq!(d["rate"]["burst"].as_f64(), Some(crate::diag::BURST));
        assert_eq!(d["rate"]["refill_s"], crate::diag::REFILL_S);
    }

    /// The blocks: a key of 64 hexadecimal digits, never printed; kept blocks' ids and ends, which need the key; the
    /// abuse store's folder is never the log's.
    #[test]
    fn the_blocks_their_key_and_the_abuse_store() {
        let base = [("NGFXE_GW_ENV", "local"), ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431")];
        let with = |more: &[(&'static str, &'static str)]| {
            let mut x = base.to_vec();
            x.extend_from_slice(more);
            vars(&x)
        };
        let key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let c = with(&[
            ("NGFXE_GW_BLOCK_KEY", key),
            ("NGFXE_GW_BLOCKS", "0123456789abcdef:2026-11-30, fedcba9876543210"),
            ("NGFXE_GW_ABUSE_DIR", "/abuse"),
        ])
        .unwrap();
        assert_eq!(c.block_key.unwrap().0[..2], [0x00, 0x11]);
        assert!(!format!("{c:?}").contains("aabbccdd"), "the key never printed");
        // 2026-11-30T00:00:00Z
        assert_eq!(
            c.blocks,
            [
                (
                    String::from("0123456789abcdef"),
                    1_764_460_800_000 + 365 * crate::limits::DAY_MS
                ),
                (String::from("fedcba9876543210"), u64::MAX)
            ]
        );
        assert_eq!(c.abuse_dir, Some(std::path::PathBuf::from("/abuse")));
        for bad in [
            vec![("NGFXE_GW_BLOCK_KEY", "0011")],
            vec![("NGFXE_GW_BLOCK_KEY", key), ("NGFXE_GW_BLOCKS", "0123456789ABCDEF")],
            vec![
                ("NGFXE_GW_BLOCK_KEY", key),
                ("NGFXE_GW_BLOCKS", "0123456789abcdef:30-11-2026"),
            ],
            vec![
                ("NGFXE_GW_BLOCK_KEY", key),
                ("NGFXE_GW_BLOCKS", "0123456789abcdef:2026-02-30"),
            ],
            vec![("NGFXE_GW_BLOCKS", "0123456789abcdef")],
            vec![("NGFXE_GW_LOG_DIR", "/log"), ("NGFXE_GW_ABUSE_DIR", "/log")],
        ] {
            assert!(with(&bad).is_err(), "{bad:?}");
        }
        let no_day = with(&[
            ("NGFXE_GW_BLOCK_KEY", key),
            ("NGFXE_GW_BLOCKS", "0123456789abcdef:2026-13-45"),
        ]);
        assert!(no_day.unwrap_err().contains("an id's end is a day, YYYY-MM-DD"));
    }

    /// The block key's 64 digits are hexadecimal digits of either case and nothing else: a sign is not one.
    #[test]
    fn the_block_key_is_hexadecimal_digits_alone() {
        let with_key = |k: &str| {
            vars(&[
                ("NGFXE_GW_ENV", "local"),
                ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431"),
                ("NGFXE_GW_BLOCK_KEY", k),
            ])
        };
        let upper = "00112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF";
        assert_eq!(
            with_key(upper).unwrap().block_key.unwrap().0[..6],
            [0x00, 0x11, 0x22, 0x33, 0x44, 0x55]
        );
        for bad in ["+a".repeat(32), format!("+0{}", &upper[2..])] {
            assert_eq!(
                with_key(&bad).unwrap_err(),
                "NGFXE_GW_BLOCK_KEY: 64 hexadecimal digits (32 octets)",
                "{bad}"
            );
        }
    }

    /// The relay's ports: the web and mail read by default, no UDP; a deployment's own lists, ascending, each once;
    /// never 25 over TCP, never 0, never a word.
    #[test]
    fn the_relays_ports_are_a_list_of_the_deployments() {
        let base = [("NGFXE_GW_ENV", "local"), ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431")];
        let c = vars(&base).unwrap();
        assert_eq!(c.relay_tcp, [80, 110, 143, 443, 993, 995, 8080]);
        assert!(c.relay_udp.is_empty(), "no UDP unless asked");
        let with = |k: &str, v: &str| {
            let mut x = base.to_vec();
            x.push((k, v));
            vars(&x)
        };
        assert_eq!(
            with("NGFXE_GW_RELAY_TCP", " 443, 80,443 ").unwrap().relay_tcp,
            [80, 443]
        );
        assert_eq!(with("NGFXE_GW_RELAY_UDP", "51820,123").unwrap().relay_udp, [123, 51820]);
        assert!(
            with("NGFXE_GW_RELAY_UDP", "").unwrap().relay_udp.is_empty(),
            "empty: no UDP"
        );
        for (k, v) in [
            ("NGFXE_GW_RELAY_TCP", "80,25"),
            ("NGFXE_GW_RELAY_TCP", "0"),
            ("NGFXE_GW_RELAY_TCP", "http"),
            ("NGFXE_GW_RELAY_UDP", "70000"),
        ] {
            assert!(with(k, v).is_err(), "{k}={v}");
        }
        assert_eq!(
            with("NGFXE_GW_RELAY_UDP", "25").unwrap().relay_udp,
            [25],
            "UDP 25 is no mail"
        );
    }

    /// What the tests and a local stack start: the variables' local gateway, on the addresses and the source given.
    #[test]
    fn a_local_config_is_the_variables_local_gateway() {
        let (listen, admin): (SocketAddr, SocketAddr) =
            ("127.0.0.1:1".parse().unwrap(), "127.0.0.1:2".parse().unwrap());
        let c = Config::local("http://127.0.0.1:8431", listen, admin, Source::Canned("canned".into()));
        assert_eq!(
            (c.env, c.origin.as_str(), c.gate),
            (Env::Local, "http://127.0.0.1:8431", Gate::Off)
        );
        assert_eq!(
            (c.cookie.as_str(), c.build.as_str()),
            ("__Secure-ngfxe_code_local", "local")
        );
        assert_eq!(
            (c.listen, c.admin, c.source),
            (listen, admin, Source::Canned("canned".into()))
        );
        assert_eq!(
            (c.refuse, c.limits),
            (vec![String::from("ngfxe.com")], Limits::of(Env::Local))
        );
        assert!(!c.relay && !c.allow_loopback && !c.trust_cf && c.own.is_empty());
        assert_eq!((c.relay_tcp, c.relay_udp), (RELAY_TCP.to_vec(), RELAY_UDP.to_vec()));
        assert_eq!((c.drain, c.log_max), (DRAIN, crate::days::DAYS_MAX_MIB * 1024 * 1024));
        assert_eq!(c.count_models, contract_models());
        assert!(c.log_dir.is_none() && c.abuse_dir.is_none() && c.block_key.is_none() && c.blocks.is_empty());
        assert!(c.workers.is_none());
        let refused =
            std::panic::catch_unwind(|| Config::local("https://app.ngfxe.com", listen, admin, Source::Network));
        assert!(refused.is_err(), "a public origin");
    }

    #[test]
    fn a_local_gateway_serves_a_loopback_origin_with_the_gate_off() {
        let c = vars(&[("NGFXE_GW_ENV", "local"), ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431")]).unwrap();
        assert_eq!(
            (c.gate.clone(), c.build.as_str(), c.trust_cf),
            (Gate::Off, "local", false)
        );
        assert_eq!(c.listen, "127.0.0.1:8434".parse().unwrap());
        assert!(
            vars(&[
                ("NGFXE_GW_ENV", "local"),
                ("NGFXE_GW_ORIGIN", "http://localhost:5173"),
                ("NGFXE_GW_ALLOW_LOOPBACK", "1"),
                ("NGFXE_GW_INTERNET", "canned:/srv/canned"),
            ])
            .unwrap()
            .allow_loopback
        );
        assert!(vars(&[("NGFXE_GW_ENV", "local"), ("NGFXE_GW_ORIGIN", "https://app.ngfxe.com")]).is_err());
        let keyed = vars(&[
            ("NGFXE_GW_ENV", "local"),
            ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431"),
            ("NGFXE_GW_TRUST_CF", "1"),
        ])
        .unwrap();
        assert!(keyed.trust_cf, "a local measurement keys its clients as the edge would");
        assert!(
            vars(&[
                ("NGFXE_GW_ENV", "local"),
                ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431"),
                ("NGFXE_GW_TRUST_CF", "yes")
            ])
            .is_err()
        );
        for o in [
            "http://127.0.0.1:8431",
            "http://localhost:5173",
            "http://[::1]:8431",
            "http://127.0.0.1",
        ] {
            assert!(is_loopback_origin(o), "{o}");
        }
        for o in [
            "https://127.0.0.1:8431",
            "http://127.0.0.2:80",
            "http://localhost.example:80",
            "http://a@127.0.0.1",
        ] {
            assert!(!is_loopback_origin(o), "{o}");
        }
    }

    /// A switch reads `on`, `off`, `1` and `0`, and refuses anything else.
    #[test]
    fn a_switch_is_on_or_off_one_or_zero() {
        let local = [("NGFXE_GW_ENV", "local"), ("NGFXE_GW_ORIGIN", "http://127.0.0.1:8431")];
        for name in [
            "NGFXE_GW_ALLOW_LOOPBACK",
            "NGFXE_GW_TRUST_CF",
            "NGFXE_GW_RELAY",
            "NGFXE_GW_DIAG",
        ] {
            for (v, ok) in [
                ("on", true),
                ("1", true),
                ("off", true),
                ("0", true),
                ("yes", false),
                ("ON", false),
            ] {
                let mut x = local.to_vec();
                x.push((name, v));
                assert_eq!(vars(&x).is_ok(), ok, "{name}={v}");
            }
        }
        assert_eq!(
            switch("NGFXE_GW_RELAY", Some("yes")),
            Err(String::from("NGFXE_GW_RELAY=\"yes\": 0, 1, on or off"))
        );
        assert_eq!(switch("NGFXE_GW_RELAY", None), Ok(false));
    }
}
