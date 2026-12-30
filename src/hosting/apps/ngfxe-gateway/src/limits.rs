// SPDX-License-Identifier: MPL-2.0

//! The limits \[S\], kept in memory (a restart begins the day's counts again):
//!
//! - a client's rate: a bucket of [`crate::config::Limits::burst`] requests refilled at `per_minute`;
//! - the scan throttle: a client whose fetches failed (`Refused`, `Timeout`, `NoSuchName`, or `Blocked` by the guard or
//!   a rule) more than `scan_failures` times in `scan_window`, at `scan_destinations` sites or more, is `Busy` for
//!   `scan_pause`. A scan fails at many sites; a reader of one site that is down fails at one and is never paused;
//! - a client's day: `client_day` octets of pages to 00:00 UTC; its network's day: `network_day`;
//! - the environment's day: `day` octets of pages, all clients, to 00:00 UTC (*Busy until 00:00 UTC*);
//! - in flight: `in_flight` fetches at once; per client its fair share (`in_flight` over the clients with one in
//!   flight, at least one and at most `client_in_flight`), per network `network_in_flight`, per site (the asked host)
//!   `host_in_flight` ([`Ticket::to`]). A hosted fetch past its site's share waits up to [`SITE_WAIT`] for a place,
//!   first come first served, keeping its place among the fetches in flight; at most [`SITE_WAITERS`] wait at a site
//!   ([`Ticket::wait_at`]). The share still bounds what reaches the site, and a burst of a fast site's readers is
//!   served, not refused.
//!
//! The relay counts against the same client: opening a socket and each link (a TCP link, a UDP flow) counts against
//! the rate, the scan pause and the days ([`Limiter::admit_open`]); the octets carried both ways count against the
//! days ([`Limiter::count`]); a refused, timed-out or blocked open counts toward the scan pause, its far address as the
//! site ([`Limiter::failed`]). Relay sockets are bounded apart from fetches: `relay_sockets` at once,
//! `client_relay_sockets` per client, `network_relay_sockets` per network ([`Limiter::open_socket`]). A socket whose page
//! is silent ([`Limiter::silent`]) counts as any other, and is the first to go when a newcomer finds no place: the
//! longest silent of those whose going makes the room, its own network's before another's. A client's links reach at
//! most `relay_destinations` far addresses in `scan_window` ([`Limiter::admit_far`]), pages asked by address included: a
//! fetch of `http://2.28.44.4/` is a far address just as a link to it is, so stepping through addresses meets one bound
//! either way.
//!
//! A client ([`Key`]) is an IPv4 address or an IPv6 /64 (a subscriber holds a /64 at least, so its 2^64 addresses are
//! one client, never 2^64 fresh buckets), from the connection's peer or the edge's `CF-Connecting-IP`; its network is
//! an IPv4 /24 or an IPv6 /48. The table forgets an idle client at the day's turn, and keeps to [`CLIENTS_MAX`] clients
//! and as many networks by forgetting the longest-idle eighth at a time (a sweep every [`CLIENTS_MAX`]/8 newcomers,
//! never a whole-table scan per request).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

use crate::config::Limits;
use crate::ms;

/// Clients the table holds at most (networks too).
pub(crate) const CLIENTS_MAX: usize = 100_000;

/// A day, in milliseconds.
pub const DAY_MS: u64 = 86_400_000;

/// How a fetch or a link's opening failed, for the scan throttle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// It did not fail in a way the throttle counts.
    None,
    /// The site did not answer: refused, timed out, no such name; counted at its site.
    AtSite,
    /// The guard or a rule refused it (a non-public address, a port, a notation). Never a site that is down, so each
    /// counts as a site of its own.
    Blocked,
}

/// A request in the bucket's units (a minute's milliseconds).
const UNIT: u64 = 60_000;

/// Who a request is: its client and the client's network.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    /// The client: an IPv4 address (`198.51.100.7`), an IPv6 address's /64 (`2001:db8:1:2::/64`).
    pub client: String,
    /// Its network: an IPv4 /24 (`198.51.100.0/24`), an IPv6 /48 (`2001:db8:1::/48`).
    pub network: String,
}

impl Key {
    /// The key of address `ip` (an IPv4-mapped IPv6 address is its IPv4 address).
    #[must_use]
    pub fn of(ip: IpAddr) -> Key {
        let v4 = match ip {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(v6) => v6.to_ipv4_mapped(),
        };
        match (v4, ip) {
            (Some(v4), _) => {
                let [a, b, c, _] = v4.octets();
                Key {
                    client: v4.to_string(),
                    network: format!("{a}.{b}.{c}.0/24"),
                }
            }
            (None, IpAddr::V6(v6)) => {
                let s = v6.segments();
                Key {
                    client: format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3]),
                    network: format!("{:x}:{:x}:{:x}::/48", s[0], s[1], s[2]),
                }
            }
            (None, IpAddr::V4(v4)) => Key::of(IpAddr::V4(v4)),
        }
    }
}

impl From<&str> for Key {
    /// An address's key; any other name (a test's) is a client alone in its network.
    fn from(s: &str) -> Key {
        s.parse::<IpAddr>().map_or_else(
            |_| Key {
                client: s.to_owned(),
                network: format!("{s}/net"),
            },
            Key::of,
        )
    }
}

/// Why a request is refused (each a `429`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The client's rate: retry in this many seconds.
    Rate(u64),
    /// The client failed too often: `Busy` this many seconds.
    Scanning(u64),
    /// The client's day is used up: seconds to 00:00 UTC.
    ClientDay(u64),
    /// The client's network's day is used up: seconds to 00:00 UTC.
    NetworkDay(u64),
    /// The environment's day is used up: seconds to 00:00 UTC.
    Day(u64),
    /// Too many fetches in flight (retry in a second).
    InFlight,
    /// Too many of this client's in flight (its fair share).
    ClientInFlight,
    /// Too many of this client's network's in flight.
    NetworkInFlight,
    /// Too many of all clients' in flight at the asked site.
    HostInFlight,
    /// The relay's sockets at once, all clients (retry in a second).
    Sockets,
    /// … of this client.
    ClientSockets,
    /// … of this client's network.
    NetworkSockets,
    /// The client's relay links reached too many far addresses in the window: retry in this many seconds.
    Destinations(u64),
}

/// The refusals' kinds, one list: each kind's word and its log outcome (`refused-` and the word), both static so a
/// flood of refusals builds no string.
macro_rules! refusal_kinds {
    ($($(#[doc = $doc:literal])* $kind:ident = $word:literal,)*) => {
        /// A refusal's kind: a limit's ([`Refusal::kind`]) or one of the gateway's checks. Its word is the metrics'
        /// `kind` label (and an abuse limit's `limit`); its outcome is the log's.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum RefusalKind {
            $($(#[doc = $doc])* $kind,)*
        }

        impl RefusalKind {
            /// Every kind.
            pub(crate) const ALL: &[RefusalKind] = &[$(RefusalKind::$kind,)*];

            /// Its word.
            #[must_use]
            pub(crate) const fn as_str(self) -> &'static str {
                match self {
                    $(RefusalKind::$kind => $word,)*
                }
            }

            /// Its outcome in the log: `refused-` and its word.
            #[must_use]
            pub(crate) const fn outcome(self) -> &'static str {
                match self {
                    $(RefusalKind::$kind => concat!("refused-", $word),)*
                }
            }
        }
    };
}

refusal_kinds! {
    /// [`Refusal::Rate`].
    Rate = "rate",
    /// [`Refusal::Scanning`].
    Scanning = "scanning",
    /// [`Refusal::ClientDay`].
    ClientDay = "client-day",
    /// [`Refusal::NetworkDay`].
    NetworkDay = "network-day",
    /// [`Refusal::Day`].
    Day = "day",
    /// [`Refusal::InFlight`].
    InFlight = "in-flight",
    /// [`Refusal::ClientInFlight`].
    ClientInFlight = "client-in-flight",
    /// [`Refusal::NetworkInFlight`].
    NetworkInFlight = "network-in-flight",
    /// [`Refusal::HostInFlight`].
    HostInFlight = "host-in-flight",
    /// [`Refusal::Sockets`].
    Sockets = "sockets",
    /// [`Refusal::ClientSockets`].
    ClientSockets = "client-sockets",
    /// [`Refusal::NetworkSockets`].
    NetworkSockets = "network-sockets",
    /// [`Refusal::Destinations`].
    Destinations = "destinations",
    /// No such path (`404`).
    Path = "path",
    /// A method the path does not answer (`405`).
    Method = "method",
    /// Not the app's origin (`403`).
    Origin = "origin",
    /// A blocked client (`403`).
    Blocked = "blocked",
    /// The gate: no access code, or an old one (`403`).
    Gate = "gate",
    /// A body of a type the path does not take (`415`).
    Type = "type",
    /// A body past its bound (`413`).
    Size = "size",
    /// A client's count reports past their bucket (`429`).
    CountsRate = "counts-rate",
    /// A client's diagnostics batches past their bucket (`429`).
    DiagRate = "diag-rate",
    /// A body that is not a request of the phone's gateway (`400`).
    Decode = "decode",
    /// A body not read within the request's time (`408`).
    Late = "late",
    /// A body that did not read (`400`).
    Broken = "broken",
}

impl RefusalKind {
    /// Whether it is an abuse limit (the rate, the scan pause, the relay's far addresses), whose client the operator's
    /// store keeps ([`crate::blocks`]). The days and the shares are anyone's busy hour.
    #[must_use]
    pub(crate) fn is_abuse(self) -> bool {
        matches!(
            self,
            RefusalKind::Rate | RefusalKind::Scanning | RefusalKind::Destinations
        )
    }
}

impl Refusal {
    /// The `Retry-After`, seconds.
    #[must_use]
    pub fn retry_after(&self) -> u64 {
        match self {
            Refusal::Rate(s)
            | Refusal::Scanning(s)
            | Refusal::ClientDay(s)
            | Refusal::NetworkDay(s)
            | Refusal::Day(s)
            | Refusal::Destinations(s) => (*s).max(1),
            Refusal::InFlight
            | Refusal::ClientInFlight
            | Refusal::NetworkInFlight
            | Refusal::HostInFlight
            | Refusal::Sockets
            | Refusal::ClientSockets
            | Refusal::NetworkSockets => 1,
        }
    }

    /// The words (the app shows *Busy*; the log names the kind).
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Refusal::Rate(s) => format!("Busy: too many pages asked from this address; try again in {s} s"),
            Refusal::Scanning(s) => format!("Busy: too many sites failed from this address; try again in {s} s"),
            Refusal::ClientDay(_) => String::from("Busy until 00:00 UTC: this address's pages for today are used up"),
            Refusal::NetworkDay(_) => {
                String::from("Busy until 00:00 UTC: this address's network's pages for today are used up")
            }
            Refusal::Day(_) => String::from("Busy until 00:00 UTC: the gateway's pages for today are used up"),
            Refusal::InFlight => String::from("Busy: the gateway is fetching as many pages as it may; try again"),
            Refusal::ClientInFlight => String::from("Busy: this address has as many pages in flight as it may"),
            Refusal::NetworkInFlight => {
                String::from("Busy: this address's network has as many pages in flight as it may; try again")
            }
            Refusal::HostInFlight => {
                String::from("Busy: this site has as many pages in flight through the gateway as it may; try again")
            }
            Refusal::Sockets => {
                String::from("Busy: the relay carries as many phones' own connections as it may; try again")
            }
            Refusal::Destinations(s) => {
                format!("Busy: this address reached too many sites through the gateway; try again in {s} s")
            }
            Refusal::ClientSockets => {
                String::from("Busy: this address has as many of the relay's sockets open as it may")
            }
            Refusal::NetworkSockets => String::from(
                "Busy: this address's network has as many of the relay's sockets open as it may; try again",
            ),
        }
    }

    /// Its kind, for the log and the metrics.
    #[must_use]
    pub(crate) fn kind(&self) -> RefusalKind {
        match self {
            Refusal::Rate(_) => RefusalKind::Rate,
            Refusal::Scanning(_) => RefusalKind::Scanning,
            Refusal::ClientDay(_) => RefusalKind::ClientDay,
            Refusal::NetworkDay(_) => RefusalKind::NetworkDay,
            Refusal::Day(_) => RefusalKind::Day,
            Refusal::InFlight => RefusalKind::InFlight,
            Refusal::ClientInFlight => RefusalKind::ClientInFlight,
            Refusal::NetworkInFlight => RefusalKind::NetworkInFlight,
            Refusal::HostInFlight => RefusalKind::HostInFlight,
            Refusal::Sockets => RefusalKind::Sockets,
            Refusal::ClientSockets => RefusalKind::ClientSockets,
            Refusal::NetworkSockets => RefusalKind::NetworkSockets,
            Refusal::Destinations(_) => RefusalKind::Destinations,
        }
    }
}

/// One client's state.
#[derive(Clone, Debug, Default)]
struct Client {
    /// Its bucket, in sixty-thousandths of a request, so a refill of `per_minute` units a millisecond is exact.
    units: u64,
    /// When the bucket was last filled, ms.
    filled: u64,
    /// Its pages today, octets.
    bytes: u64,
    /// Its fetches in flight.
    in_flight: usize,
    /// Its relay sockets open.
    sockets: usize,
    /// Its counted failures in the window: when, ms, and at which site (a fetch's host, a link's far address).
    failures: VecDeque<(u64, String)>,
    /// `Busy` until then, ms.
    paused_until: u64,
    /// The far addresses its relay links reached in the window, each with when it was last asked, ms.
    far: VecDeque<([u8; 4], u64)>,
    /// When it was last seen, ms.
    seen: u64,
}

impl Client {
    /// Its failures older than `window` (ms) at `now` forgotten.
    fn forget_failures(&mut self, now: u64, window: u64) {
        while self
            .failures
            .front()
            .is_some_and(|(t, _)| now.saturating_sub(*t) > window)
        {
            self.failures.pop_front();
        }
    }
}

/// One network's state.
#[derive(Clone, Debug, Default)]
struct Net {
    /// Its clients' pages today, octets.
    bytes: u64,
    /// Its clients' fetches in flight.
    in_flight: usize,
    /// Its clients' relay sockets open.
    sockets: usize,
    /// When it was last seen, ms.
    seen: u64,
}

#[derive(Debug, Default)]
struct State {
    day: u64,
    bytes: u64,
    in_flight: usize,
    /// The relay's sockets open, by their places' numbers, and the next number.
    open: BTreeMap<u64, Open>,
    next_place: u64,
    /// The clients with a fetch in flight (the fair share's divisor).
    active: usize,
    clients: BTreeMap<String, Client>,
    networks: BTreeMap<String, Net>,
    /// The sites (the asked hosts) with a fetch in flight or waiting.
    hosts: BTreeMap<String, Site>,
}

/// A relay socket's place.
#[derive(Debug)]
struct Open {
    key: Key,
    /// Since when its page is silent, ms (none: it is not).
    silent: Option<u64>,
    /// Told when another has the place.
    evicted: Arc<Notify>,
}

/// A site's share: its places (`host_in_flight`, handed out first come first served), and who holds or waits for one.
#[derive(Debug)]
struct Site {
    places: Arc<Semaphore>,
    /// The fetches in flight there and those waiting: the entry goes with the last of them.
    held: usize,
    /// Those waiting.
    waiting: usize,
}

impl Site {
    fn new(places: usize) -> Site {
        Site {
            places: Arc::new(Semaphore::new(places)),
            held: 0,
            waiting: 0,
        }
    }
}

/// A fetch waiting for a place at a site. Dropped (placed, timed out or cancelled), it stops waiting; unplaced, it
/// also releases its hold on the site's entry.
struct Waiter<'a> {
    limiter: &'a Limiter,
    host: &'a str,
    placed: bool,
}

impl Drop for Waiter<'_> {
    fn drop(&mut self) {
        let mut st = self.limiter.lock();
        if let Some(s) = st.hosts.get_mut(self.host) {
            s.waiting = s.waiting.saturating_sub(1);
            if !self.placed {
                s.held = s.held.saturating_sub(1);
                if s.held == 0 {
                    st.hosts.remove(self.host);
                }
            }
        }
    }
}

impl State {
    /// The socket at `place` is no longer counted; what it was, unless it had left already.
    fn leave(&mut self, place: u64) -> Option<Open> {
        let o = self.open.remove(&place)?;
        if let Some(c) = self.clients.get_mut(&o.key.client) {
            c.sockets = c.sockets.saturating_sub(1);
        }
        if let Some(n) = self.networks.get_mut(&o.key.network) {
            n.sockets = n.sockets.saturating_sub(1);
        }
        Some(o)
    }

    /// The day's turn at `now`: the days' counts begin again, an idle client or network is forgotten.
    fn turn(&mut self, now: u64) {
        let today = now / DAY_MS;
        if self.day != today {
            self.day = today;
            self.bytes = 0;
            self.clients
                .retain(|_, c| c.in_flight > 0 || c.sockets > 0 || c.paused_until > now);
            for c in self.clients.values_mut() {
                c.bytes = 0;
            }
            self.networks.retain(|_, n| n.in_flight > 0 || n.sockets > 0);
            for n in self.networks.values_mut() {
                n.bytes = 0;
            }
        }
    }

    /// Keeps the table's bound before `key` comes in at `now`: past [`CLIENTS_MAX`], one sweep forgets the longest-idle
    /// eighth of the clients (or networks) with nothing in flight and no socket, paused ones last.
    fn bound(&mut self, key: &Key, now: u64) {
        if self.clients.len() >= CLIENTS_MAX && !self.clients.contains_key(&key.client) {
            let idle: Vec<((bool, u64), String)> = self
                .clients
                .iter()
                .filter(|(_, c)| c.in_flight == 0 && c.sockets == 0)
                .map(|(k, c)| ((c.paused_until > now, c.seen), k.clone()))
                .collect();
            for k in oldest(idle, CLIENTS_MAX / 8) {
                self.clients.remove(&k);
            }
        }
        if self.networks.len() >= CLIENTS_MAX && !self.networks.contains_key(&key.network) {
            let idle: Vec<((bool, u64), String)> = self
                .networks
                .iter()
                .filter(|(_, n)| n.in_flight == 0 && n.sockets == 0)
                .map(|(k, n)| ((false, n.seen), k.clone()))
                .collect();
            for k in oldest(idle, CLIENTS_MAX / 8) {
                self.networks.remove(&k);
            }
        }
    }
}

/// The `n` names of `items` whose ranks are least (the oldest), in no order: a selection, not a sort.
fn oldest(mut items: Vec<((bool, u64), String)>, n: usize) -> Vec<String> {
    let n = n.min(items.len());
    if n == 0 {
        return Vec::new();
    }
    items.select_nth_unstable(n - 1);
    items.truncate(n);
    items.into_iter().map(|(_, k)| k).collect()
}

/// The limits' table.
#[derive(Debug)]
pub struct Limiter {
    limits: Limits,
    state: Mutex<State>,
}

/// A hosted fetch past its site's share waits for a place this long at most \[S\]: long enough for a site that answers
/// in milliseconds to serve a burst, short enough that a slow site holds no fetch's place for long.
pub const SITE_WAIT: Duration = Duration::from_millis(100);

/// … and at most this many wait at a site; past them, refused at once \[S\].
pub(crate) const SITE_WAITERS: usize = 32;

/// How a fetch came by its place at its site, or did not ([`Ticket::wait_at`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteTurn {
    /// A place at once.
    AtOnce,
    /// A place, after a wait.
    Waited,
    /// None: too many waiting already.
    Full,
    /// None within the wait.
    TimedOut,
}

/// A relay socket admitted: it counts as open until dropped, or until another has its place.
#[derive(Debug)]
pub struct Socket {
    limiter: Arc<Limiter>,
    place: u64,
    evicted: Arc<Notify>,
}

impl Socket {
    /// Its place's number, for [`Limiter::silent`].
    #[must_use]
    pub fn place(&self) -> u64 {
        self.place
    }

    /// Told once another has the place: the socket is to close.
    #[must_use]
    pub fn evicted(&self) -> Arc<Notify> {
        Arc::clone(&self.evicted)
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.limiter.lock().leave(self.place);
    }
}

/// A fetch admitted: it counts as in flight until it is [finished](Ticket::finish) or dropped — at its site too, once
/// the site is known ([`Ticket::to`]).
#[derive(Debug)]
pub struct Ticket {
    limiter: Arc<Limiter>,
    key: Key,
    host: Option<String>,
    /// Its place in the site's share (dropped: the next waiter's).
    place: Option<OwnedSemaphorePermit>,
    done: bool,
}

/// Takes a free place at the site `host` (share `max`), making the site's entry if needed and counting the holder; with
/// the share full, returns the site's entry.
fn take_place<'a>(st: &'a mut State, host: &str, max: usize) -> Result<OwnedSemaphorePermit, &'a mut Site> {
    let site = st.hosts.entry(host.to_owned()).or_insert_with(|| Site::new(max));
    match Arc::clone(&site.places).try_acquire_owned() {
        Ok(place) => {
            site.held += 1;
            Ok(place)
        }
        Err(_) => Err(site),
    }
}

/// Seconds from `now` (ms) to the next 00:00 UTC.
#[must_use]
pub(crate) fn to_midnight(now: u64) -> u64 {
    (DAY_MS - now % DAY_MS).div_ceil(1000)
}

impl Limiter {
    /// A table of `limits`.
    #[must_use]
    pub fn new(limits: Limits) -> Arc<Limiter> {
        Arc::new(Limiter {
            limits,
            state: Mutex::new(State::default()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Admits a fetch of client `key` at `now` (ms), or says why not (the checks in the crate's order: the
    /// client's rate, its scan pause and its day, its network's day; the environment's day; in flight: all, the
    /// client's fair share, its network's).
    ///
    /// # Errors
    ///
    /// The refusal.
    pub fn admit(self: &Arc<Self>, key: &Key, now: u64) -> Result<Ticket, Refusal> {
        let l = &self.limits;
        let mut st = self.lock();
        self.enter(&mut st, key, now, &|st, c, n| {
            if st.in_flight >= l.in_flight {
                return Err(Refusal::InFlight);
            }
            // the fair share: the fetches in flight over the clients with one, this one among them
            let active = st.active + usize::from(c.in_flight == 0);
            let share = (l.in_flight / active.max(1)).clamp(1, l.client_in_flight.max(1));
            if c.in_flight >= share {
                return Err(Refusal::ClientInFlight);
            }
            if n.in_flight >= l.network_in_flight {
                return Err(Refusal::NetworkInFlight);
            }
            Ok(())
        })?;
        if let Some(c) = st.clients.get_mut(&key.client) {
            c.in_flight += 1;
            if c.in_flight == 1 {
                st.active += 1;
            }
        }
        if let Some(n) = st.networks.get_mut(&key.network) {
            n.in_flight += 1;
        }
        st.in_flight += 1;
        Ok(Ticket {
            place: None,
            limiter: Arc::clone(self),
            key: key.clone(),
            host: None,
            done: false,
        })
    }

    /// Admits the opening of a relay socket of client `key` at `now` (ms): a request of its rate, and a socket of the
    /// relay's bound, the client's and its network's. Past one of them it has a silent page's place, if there is one
    /// ([`Limiter::silent`]).
    ///
    /// # Errors
    ///
    /// The refusal.
    pub fn open_socket(self: &Arc<Self>, key: &Key, now: u64) -> Result<Socket, Refusal> {
        let mut st = self.lock();
        self.enter(&mut st, key, now, &|st, _, _| self.room(st, key).map(|_| ()))?;
        if let Some(o) = self.room(&st, key)?.and_then(|place| st.leave(place)) {
            o.evicted.notify_one();
        }
        if let Some(c) = st.clients.get_mut(&key.client) {
            c.sockets += 1;
        }
        if let Some(n) = st.networks.get_mut(&key.network) {
            n.sockets += 1;
        }
        let place = st.next_place;
        st.next_place += 1;
        let evicted = Arc::new(Notify::new());
        st.open.insert(
            place,
            Open {
                key: key.clone(),
                silent: None,
                evicted: Arc::clone(&evicted),
            },
        );
        Ok(Socket {
            limiter: Arc::clone(self),
            place,
            evicted,
        })
    }

    /// Whether client `key` finds a place on the relay: a free one, or the silent page's whose going makes the room (the
    /// longest silent; of the client where its own bound is met, of its network where that is, else of its network
    /// before another's).
    fn room(&self, st: &State, key: &Key) -> Result<Option<u64>, Refusal> {
        let l = &self.limits;
        let all = st.open.len() >= l.relay_sockets;
        let client = st
            .clients
            .get(&key.client)
            .is_some_and(|c| c.sockets >= l.client_relay_sockets);
        let network = st
            .networks
            .get(&key.network)
            .is_some_and(|n| n.sockets >= l.network_relay_sockets);
        if !(all || client || network) {
            return Ok(None);
        }
        st.open
            .iter()
            .filter(|(_, o)| (!client || o.key.client == key.client) && (!network || o.key.network == key.network))
            .filter_map(|(place, o)| Some((o.key.network != key.network, o.silent?, *place)))
            .min()
            .map(|(_, _, place)| Some(place))
            .ok_or(if all {
                Refusal::Sockets
            } else if client {
                Refusal::ClientSockets
            } else {
                Refusal::NetworkSockets
            })
    }

    /// Whether the relay has a place for client `key` now: what [`Limiter::open_socket`] would answer.
    #[must_use]
    pub fn has_place(&self, key: &Key) -> bool {
        self.room(&self.lock(), key).is_ok()
    }

    /// The page of the socket at `place` is silent `since` then (ms), or not (none). A silent page keeps its place until
    /// another finds none free.
    pub fn silent(&self, place: u64, since: Option<u64>) {
        if let Some(o) = self.lock().open.get_mut(&place) {
            o.silent = since;
        }
    }

    /// Admits a relay link of client `key` to the far address `addr` at `now` (ms), or a page it asks by that address
    /// (`crate::gateway`'s fetch): at most `relay_destinations` addresses in `scan_window`, an address reached again
    /// counting once.
    ///
    /// # Errors
    ///
    /// [`Refusal::Destinations`], with the seconds until the oldest address leaves the window.
    pub fn admit_far(&self, key: &Key, addr: [u8; 4], now: u64) -> Result<(), Refusal> {
        let window = ms(self.limits.scan_window);
        let max = self.limits.relay_destinations;
        let mut st = self.lock();
        let c = st.clients.entry(key.client.clone()).or_default();
        while c.far.front().is_some_and(|(_, t)| now.saturating_sub(*t) > window) {
            c.far.pop_front();
        }
        if let Some(k) = c.far.iter().position(|(a, _)| *a == addr) {
            c.far.remove(k);
        } else if c.far.len() >= max {
            let oldest = c.far.front().map_or(now, |(_, t)| *t);
            let wait_ms = oldest.saturating_add(window).saturating_sub(now);
            return Err(Refusal::Destinations(wait_ms.div_ceil(1000)));
        }
        c.far.push_back((addr, now));
        Ok(())
    }

    /// Admits a relay link's opening (a TCP link, a UDP flow) of client `key` at `now` (ms): a request of its rate,
    /// its scan pause, the days.
    ///
    /// # Errors
    ///
    /// The refusal.
    pub fn admit_open(&self, key: &Key, now: u64) -> Result<(), Refusal> {
        let mut st = self.lock();
        self.enter(&mut st, key, now, &|_, _, _| Ok(()))
    }

    /// `octets` a relay link carried for client `key` at `now` (ms), counted in the days: refused once one is past
    /// (the link's socket then closes).
    ///
    /// # Errors
    ///
    /// The day past.
    pub fn count(&self, key: &Key, octets: u64, now: u64) -> Result<(), Refusal> {
        let l = &self.limits;
        let mut st = self.lock();
        st.turn(now);
        st.bytes = st.bytes.saturating_add(octets);
        let past_day = l.day != 0 && st.bytes > l.day;
        let n = st.networks.entry(key.network.clone()).or_default();
        n.bytes = n.bytes.saturating_add(octets);
        let past_network = n.bytes > l.network_day;
        let c = st.clients.entry(key.client.clone()).or_default();
        c.bytes = c.bytes.saturating_add(octets);
        if c.bytes > l.client_day {
            return Err(Refusal::ClientDay(to_midnight(now)));
        }
        if past_network {
            return Err(Refusal::NetworkDay(to_midnight(now)));
        }
        if past_day {
            return Err(Refusal::Day(to_midnight(now)));
        }
        Ok(())
    }

    /// A relay link's opening of client `key` to `far` (its address) failing `how` at `now` (ms): counted toward its
    /// scan pause.
    pub fn failed(&self, key: &Key, far: &str, how: Failure, now: u64) {
        let mut st = self.lock();
        st.turn(now);
        let c = st.clients.entry(key.client.clone()).or_default();
        self.failure(c, far, how, now);
    }

    /// Counts a failure of client `c` at site `site` (`how`) at `now` (ms): past `scan_failures` in the window, at
    /// `scan_destinations` sites or more, the client is paused.
    fn failure(&self, c: &mut Client, site: &str, how: Failure, now: u64) {
        let l = &self.limits;
        let (window, pause) = (ms(l.scan_window), ms(l.scan_pause));
        c.forget_failures(now, window);
        match how {
            Failure::None => return,
            Failure::AtSite => c.failures.push_back((now, site.to_owned())),
            // a refusal is no site that is down: each one counts as its own site
            Failure::Blocked => c
                .failures
                .push_back((now, format!("{site}#blocked{}", c.failures.len()))),
        }
        if c.failures.len() > l.scan_failures {
            let sites: BTreeSet<&str> = c.failures.iter().map(|(_, s)| s.as_str()).collect();
            if sites.len() >= l.scan_destinations {
                c.paused_until = now.saturating_add(pause);
                c.failures.clear();
            } else {
                // a few sites failing again and again: the oldest forgotten, never a pause
                c.failures.pop_front();
            }
        }
    }

    /// The checks every admission makes for client `key` at `now` (ms) — the day's turn, the table's bound, the
    /// client's rate, its scan pause and its day, its network's day, the environment's day — then `more`'s (of the
    /// table, the client and its network); one request taken from the client's bucket when they all pass.
    fn enter(
        &self,
        st: &mut State,
        key: &Key,
        now: u64,
        more: &dyn Fn(&State, &Client, &Net) -> Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        let l = &self.limits;
        st.turn(now);
        st.bound(key, now);
        let full = u64::from(l.burst) * UNIT;
        let window = ms(l.scan_window);
        {
            let c = st.clients.entry(key.client.clone()).or_insert_with(|| Client {
                units: full,
                filled: now,
                ..Client::default()
            });
            c.seen = now;
            // the bucket, refilled at per_minute: per_minute units a millisecond
            let refill = now.saturating_sub(c.filled).saturating_mul(u64::from(l.per_minute));
            c.units = c.units.saturating_add(refill).min(full);
            c.filled = now;
            c.forget_failures(now, window);
        }
        st.networks.entry(key.network.clone()).or_default().seen = now;
        let (Some(c), Some(n)) = (st.clients.get(&key.client), st.networks.get(&key.network)) else {
            return Err(Refusal::InFlight);
        };
        if c.units < UNIT {
            let wait_ms = (UNIT - c.units).div_ceil(u64::from(l.per_minute.max(1)));
            return Err(Refusal::Rate(wait_ms.div_ceil(1000)));
        }
        if c.paused_until > now {
            return Err(Refusal::Scanning((c.paused_until - now).div_ceil(1000)));
        }
        if c.bytes >= l.client_day {
            return Err(Refusal::ClientDay(to_midnight(now)));
        }
        if n.bytes >= l.network_day {
            return Err(Refusal::NetworkDay(to_midnight(now)));
        }
        if !(st.bytes < l.day || l.day == 0) {
            return Err(Refusal::Day(to_midnight(now)));
        }
        more(st, c, n)?;
        if let Some(c) = st.clients.get_mut(&key.client) {
            c.units -= UNIT;
        }
        Ok(())
    }

    /// The fetches in flight now.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.lock().in_flight
    }

    /// The pages fetched today, all clients, octets.
    #[must_use]
    pub fn day_bytes(&self) -> u64 {
        self.lock().bytes
    }

    /// The relay's sockets open now.
    #[must_use]
    pub fn sockets(&self) -> usize {
        self.lock().open.len()
    }

    /// The clients the table holds now.
    #[must_use]
    pub fn clients(&self) -> usize {
        self.lock().clients.len()
    }

    fn release(&self, t: &Ticket, bytes: u64, failed: Failure, now: u64) {
        let mut st = self.lock();
        st.in_flight = st.in_flight.saturating_sub(1);
        st.bytes = st.bytes.saturating_add(bytes);
        if let Some(h) = &t.host
            && let Some(s) = st.hosts.get_mut(h)
        {
            s.held = s.held.saturating_sub(1);
            if s.held == 0 {
                st.hosts.remove(h);
            }
        }
        if let Some(n) = st.networks.get_mut(&t.key.network) {
            n.in_flight = n.in_flight.saturating_sub(1);
            n.bytes = n.bytes.saturating_add(bytes);
        }
        let mut idle = false;
        if let Some(c) = st.clients.get_mut(&t.key.client) {
            if c.in_flight == 1 {
                idle = true;
            }
            c.in_flight = c.in_flight.saturating_sub(1);
            c.bytes = c.bytes.saturating_add(bytes);
            self.failure(c, t.host.as_deref().unwrap_or("-"), failed, now);
        }
        if idle {
            st.active = st.active.saturating_sub(1);
        }
    }
}

impl Ticket {
    /// The fetch's site, once its request is read: `host` (the asked host, a lookup's name) has at most
    /// `host_in_flight` fetches of all clients in flight, this one among them from now on.
    ///
    /// # Errors
    ///
    /// [`Refusal::HostInFlight`].
    pub fn to(&mut self, host: &str) -> Result<(), Refusal> {
        let max = self.limiter.limits.host_in_flight;
        let mut st = self.limiter.lock();
        match take_place(&mut st, host, max) {
            Ok(place) => {
                drop(st);
                self.placed(host, place);
                Ok(())
            }
            Err(site) => {
                if site.held == 0 {
                    st.hosts.remove(host);
                }
                Err(Refusal::HostInFlight)
            }
        }
    }

    /// Records its place at the site `host`.
    fn placed(&mut self, host: &str, place: OwnedSemaphorePermit) {
        self.host = Some(host.to_owned());
        self.place = Some(place);
    }

    /// [`Ticket::to`], or past the site's share a wait of at most `wait` for a place, first come first served, keeping
    /// this ticket's place among the fetches in flight. At most [`SITE_WAITERS`] wait at a site; others are refused at
    /// once. The share is unchanged: at most `host_in_flight` fetches at the site.
    pub async fn wait_at(&mut self, host: &str, wait: Duration) -> SiteTurn {
        let places = {
            let max = self.limiter.limits.host_in_flight;
            let mut st = self.limiter.lock();
            let site = match take_place(&mut st, host, max) {
                Ok(place) => {
                    drop(st);
                    self.placed(host, place);
                    return SiteTurn::AtOnce;
                }
                Err(site) => site,
            };
            if site.waiting >= SITE_WAITERS {
                return SiteTurn::Full;
            }
            site.waiting += 1;
            site.held += 1;
            Arc::clone(&site.places)
        };
        let mut waiter = Waiter {
            limiter: &self.limiter,
            host,
            placed: false,
        };
        let Ok(Ok(place)) = tokio::time::timeout(wait, places.acquire_owned()).await else {
            return SiteTurn::TimedOut;
        };
        waiter.placed = true;
        drop(waiter);
        self.placed(host, place);
        SiteTurn::Waited
    }

    /// The fetch is over at `now`: `bytes` of page, and how it failed for the scan throttle.
    pub fn finish(mut self, bytes: u64, failed: Failure, now: u64) {
        self.done = true;
        drop(self.place.take());
        self.limiter.release(&self, bytes, failed, now);
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.done {
            // a fetch that never finished (a body that did not read, a panic): out of flight, nothing counted
            self.done = true;
            drop(self.place.take());
            self.limiter.release(self, 0, Failure::None, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Env;

    fn k(s: &str) -> Key {
        Key::from(s)
    }

    #[test]
    fn a_client_has_its_burst_then_its_rate() {
        let l = Limiter::new(Limits::of(Env::Prod));
        let t0 = 1_000_000;
        for _ in 0..60 {
            l.admit(&k("a"), t0).unwrap().finish(0, Failure::None, t0);
        }
        let r = l.admit(&k("a"), t0).unwrap_err();
        assert_eq!(r, Refusal::Rate(2), "30 a minute: a request every two seconds");
        assert!(l.admit(&k("b"), t0).is_ok(), "another client has its own bucket");
        assert!(l.admit(&k("a"), t0 + 1_999).is_err());
        assert!(l.admit(&k("a"), t0 + 2_000).is_ok());
    }

    #[test]
    fn in_flight_is_bounded_and_released() {
        let l = Limiter::new(Limits::of(Env::Prod));
        let mine: Vec<Ticket> = (0..4).map(|_| l.admit(&k("a"), 5).unwrap()).collect();
        assert_eq!(l.admit(&k("a"), 5).unwrap_err(), Refusal::ClientInFlight);
        let others: Vec<Ticket> = (0..28).map(|n| l.admit(&k(&format!("c{n}")), 5).unwrap()).collect();
        assert_eq!(l.in_flight(), 32);
        assert_eq!(l.admit(&k("z"), 5).unwrap_err(), Refusal::InFlight);
        drop(mine);
        assert_eq!(l.in_flight(), 28, "a dropped ticket is out of flight");
        drop(others);
        assert!(l.admit(&k("z"), 5).is_ok());
    }

    /// The fetches in flight shared fairly: with many clients busy, each holds fewer; a newcomer always gets one while
    /// any is free.
    #[test]
    fn the_fetches_in_flight_are_shared_fairly() {
        let l = Limiter::new(Limits::of(Env::Prod));
        // sixteen clients with one each: a seventeenth client's share is 32 / 17, one
        let held: Vec<Ticket> = (0..16).map(|n| l.admit(&k(&format!("c{n}")), 5).unwrap()).collect();
        let first = l.admit(&k("late"), 5).unwrap();
        assert_eq!(
            l.admit(&k("late"), 5).unwrap_err(),
            Refusal::ClientInFlight,
            "its share is one"
        );
        // the first clients' share too: 32 / 17 is one, and each holds it
        assert_eq!(l.admit(&k("c0"), 5).unwrap_err(), Refusal::ClientInFlight);
        drop(held);
        // alone again: four
        let more: Vec<Ticket> = (0..3).map(|_| l.admit(&k("late"), 5).unwrap()).collect();
        assert_eq!(l.admit(&k("late"), 5).unwrap_err(), Refusal::ClientInFlight);
        drop((first, more));
        assert_eq!(l.in_flight(), 0);
    }

    /// An IPv6 /64 is one client and a /48 one network; an IPv4 /24 one network; a network holds at most its share.
    #[test]
    fn a_client_is_its_address_or_its_64_and_a_network_its_24_or_its_48() {
        assert_eq!(
            Key::from("2001:db8:1:2:aaaa::1"),
            Key {
                client: String::from("2001:db8:1:2::/64"),
                network: String::from("2001:db8:1::/48"),
            }
        );
        assert_eq!(
            Key::from("2001:db8:1:2:ffff:ffff:ffff:ffff").client,
            "2001:db8:1:2::/64"
        );
        assert_eq!(Key::from("::ffff:198.51.100.7"), Key::from("198.51.100.7"));
        assert_eq!(Key::from("198.51.100.7").network, "198.51.100.0/24");
        let l = Limiter::new(Limits::of(Env::Prod));
        // a /64's addresses share one bucket
        for n in 0..60u32 {
            l.admit(&k(&format!("2001:db8:1:2::{n:x}")), 5)
                .unwrap()
                .finish(0, Failure::None, 5);
        }
        assert!(matches!(l.admit(&k("2001:db8:1:2::ffff"), 5), Err(Refusal::Rate(_))));
        assert!(l.admit(&k("2001:db8:1:3::1"), 5).is_ok(), "another /64, another client");
        // a /24 holds sixteen in flight
        let held: Vec<Ticket> = (1..=16)
            .map(|n| l.admit(&k(&format!("203.0.113.{n}")), 5).unwrap())
            .collect();
        assert_eq!(l.admit(&k("203.0.113.200"), 5).unwrap_err(), Refusal::NetworkInFlight);
        assert!(l.admit(&k("203.0.114.1"), 5).is_ok(), "another network");
        drop(held);
        assert!(l.admit(&k("203.0.113.200"), 5).is_ok());
    }

    /// A site holds at most eight fetches of all clients in flight.
    /// The contract gives the app the words and the wait of a fetch past its share (its retry reads them).
    #[test]
    fn the_contract_has_the_words_of_a_fetch_past_its_share() {
        let contract: serde_json::Value = serde_json::from_str(include_str!("../contract.json")).unwrap();
        let said = &contract["refusals"];
        let all = [
            Refusal::InFlight,
            Refusal::ClientInFlight,
            Refusal::NetworkInFlight,
            Refusal::HostInFlight,
        ];
        assert_eq!(said["words"].as_object().unwrap().len(), all.len());
        for r in all {
            let kind = r.kind().as_str();
            assert_eq!(said["words"][kind].as_str(), Some(r.words().as_str()), "{kind}");
            assert_eq!(said["retry_after_s"].as_u64(), Some(r.retry_after()), "{kind}");
        }
    }

    #[test]
    fn a_site_holds_its_share_of_the_fetches_in_flight() {
        let l = Limiter::new(Limits::of(Env::Prod));
        let mut held = Vec::new();
        for n in 0..8 {
            let mut t = l.admit(&k(&format!("c{n}")), 5).unwrap();
            t.to("wap.example").unwrap();
            held.push(t);
        }
        let mut t = l.admit(&k("c9"), 5).unwrap();
        assert_eq!(t.to("wap.example").unwrap_err(), Refusal::HostInFlight);
        assert!(t.to("other.example").is_ok());
        drop(held);
        let mut u = l.admit(&k("c10"), 5).unwrap();
        assert!(u.to("wap.example").is_ok(), "the site's place back");
    }

    /// Limits where 60 clients may each hold a fetch, whatever their network: only the site's share and its waiters
    /// bound what these tests do.
    fn many() -> Limits {
        let mut limits = Limits::of(Env::Prod);
        limits.in_flight = 200;
        limits.network_in_flight = 200;
        limits
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_time()
            .build()
            .unwrap()
    }

    /// Past a site's share a fetch waits: the place of the one that ended is the first waiter's, the share never
    /// past its bound; a wait that runs out refused; every count given back with the last ticket.
    #[test]
    fn a_fetch_past_its_sites_share_waits_for_a_place() {
        let rt = runtime();
        rt.block_on(async {
            let l = Arc::new(Limiter::new(many()));
            let mut held = Vec::new();
            for n in 0..8 {
                let mut t = l.admit(&k(&format!("c{n}")), 5).unwrap();
                assert_eq!(t.wait_at("wap.example", SITE_WAIT).await, SiteTurn::AtOnce);
                held.push(t);
            }
            let mut late = l.admit(&k("late"), 5).unwrap();
            assert_eq!(
                late.wait_at("wap.example", Duration::from_millis(20)).await,
                SiteTurn::TimedOut,
                "no place came"
            );
            assert_eq!(late.to("wap.example").unwrap_err(), Refusal::HostInFlight);
            drop(late);
            let (first, second) = (l.admit(&k("first"), 5).unwrap(), l.admit(&k("second"), 5).unwrap());
            let wait = |mut t: Ticket| {
                tokio::spawn(async move {
                    let turn = t.wait_at("wap.example", Duration::from_secs(30)).await;
                    (turn, t)
                })
            };
            let a = wait(first);
            while l.lock().hosts["wap.example"].waiting < 1 {
                tokio::task::yield_now().await;
            }
            let b = wait(second);
            while l.lock().hosts["wap.example"].waiting < 2 {
                tokio::task::yield_now().await;
            }
            held.pop().unwrap().finish(0, Failure::None, 5);
            let (turn, first) = a.await.unwrap();
            assert_eq!(turn, SiteTurn::Waited, "the first waiter has the place");
            assert!(!b.is_finished(), "the second still waits: eight at the site");
            drop(first);
            let (turn, second) = b.await.unwrap();
            assert_eq!(turn, SiteTurn::Waited);
            drop((held, second));
            assert!(l.lock().hosts.is_empty(), "the site's entry goes with its last fetch");
        });
    }

    /// At most [`SITE_WAITERS`] wait at a site, the next refused at once; a waiter cancelled gives its turn back.
    #[test]
    fn a_site_has_a_bound_on_its_waiters() {
        let rt = runtime();
        rt.block_on(async {
            let mut limits = many();
            limits.client_in_flight = 200;
            let l = Arc::new(Limiter::new(limits));
            let mut held = Vec::new();
            for n in 0..8 {
                let mut t = l.admit(&k(&format!("c{n}")), 5).unwrap();
                t.to("wap.example").unwrap();
                held.push(t);
            }
            let mut waiting = Vec::new();
            for n in 0..SITE_WAITERS {
                let mut t = l.admit(&k(&format!("w{n}")), 5).unwrap();
                waiting.push(tokio::spawn(async move {
                    t.wait_at("wap.example", Duration::from_secs(30)).await
                }));
            }
            while l.lock().hosts["wap.example"].waiting < SITE_WAITERS {
                tokio::task::yield_now().await;
            }
            let mut full = l.admit(&k("full"), 5).unwrap();
            assert_eq!(full.wait_at("wap.example", SITE_WAIT).await, SiteTurn::Full);
            for w in &waiting {
                w.abort();
            }
            for w in waiting {
                assert!(w.await.unwrap_err().is_cancelled());
            }
            assert_eq!(l.lock().hosts["wap.example"].waiting, 0, "the cancelled wait no more");
            assert_eq!(l.lock().hosts["wap.example"].held, 8);
            drop(held);
            assert!(full.wait_at("wap.example", SITE_WAIT).await == SiteTurn::AtOnce);
            drop(full);
            assert!(l.lock().hosts.is_empty());
        });
    }

    #[test]
    fn the_days_are_counted_to_midnight() {
        let mut limits = Limits::of(Env::Dev);
        limits.day = 1000;
        limits.client_day = 600;
        let l = Limiter::new(limits);
        let noon = 20_000 * DAY_MS + DAY_MS / 2;
        l.admit(&k("a"), noon).unwrap().finish(600, Failure::None, noon);
        assert_eq!(l.admit(&k("a"), noon).unwrap_err(), Refusal::ClientDay(43_200));
        l.admit(&k("b"), noon).unwrap().finish(500, Failure::None, noon);
        assert_eq!(l.day_bytes(), 1100);
        assert_eq!(l.admit(&k("c"), noon).unwrap_err(), Refusal::Day(43_200));
        let next = 20_001 * DAY_MS;
        assert!(
            l.admit(&k("a"), next).is_ok() && l.admit(&k("c"), next).is_ok(),
            "00:00 UTC begins a new day"
        );
        assert_eq!(to_midnight(next - 1), 1);
        // a network's day: its clients' pages together
        let mut limits = Limits::of(Env::Prod);
        limits.network_day = 1000;
        let l = Limiter::new(limits);
        l.admit(&k("198.51.100.1"), noon)
            .unwrap()
            .finish(600, Failure::None, noon);
        l.admit(&k("198.51.100.2"), noon)
            .unwrap()
            .finish(600, Failure::None, noon);
        assert_eq!(
            l.admit(&k("198.51.100.3"), noon).unwrap_err(),
            Refusal::NetworkDay(43_200)
        );
        assert!(l.admit(&k("198.51.101.3"), noon).is_ok());
    }

    #[test]
    fn the_relays_sockets_and_links_count_as_the_clients_requests() {
        let mut limits = Limits::of(Env::Prod);
        limits.client_day = 1000;
        limits.client_relay_sockets = 2;
        let l = Limiter::new(limits);
        let t = 9_000_000;
        let a = l.open_socket(&k("a"), t).unwrap();
        let b = l.open_socket(&k("a"), t).unwrap();
        assert_eq!(l.open_socket(&k("a"), t).unwrap_err(), Refusal::ClientSockets);
        drop(b);
        let _b = l.open_socket(&k("a"), t).unwrap();
        // the sockets and the links take the rate's requests: 60 at once, then 30 a minute
        for _ in 0..57 {
            l.admit_open(&k("a"), t).unwrap();
        }
        assert!(matches!(l.admit_open(&k("a"), t), Err(Refusal::Rate(_))));
        assert!(l.admit(&k("a"), t).is_err(), "the fetches share the rate");
        // the octets both ways count in the client's day
        assert!(l.count(&k("a"), 999, t).is_ok());
        assert_eq!(l.count(&k("a"), 2, t).unwrap_err(), Refusal::ClientDay(to_midnight(t)));
        // refused opens at many far addresses pause it as failed fetches do
        let (s, mut t2) = (k("s"), 20_000_000);
        for n in 0..21 {
            l.admit_open(&s, t2).unwrap();
            l.failed(&s, &format!("1.2.3.{n}"), Failure::AtSite, t2);
            t2 += 2_000;
        }
        assert!(matches!(l.admit_open(&s, t2), Err(Refusal::Scanning(_))));
        // the sockets of all clients are bounded
        let l = Limiter::new(Limits::of(Env::Prod));
        let open: Vec<Socket> = (0..32)
            .map(|n| l.open_socket(&k(&format!("c{n}")), t).unwrap())
            .collect();
        assert_eq!(l.open_socket(&k("z"), t).unwrap_err(), Refusal::Sockets);
        drop(open);
        assert!(l.open_socket(&k("z"), t).is_ok());
        drop(a);
    }

    /// The people behind one address (a school's, a carrier's) have a phone each on the relay, and neither they nor a
    /// line's many /64s hold every place, the line's IPv4 address with them.
    #[test]
    fn a_shared_address_has_places_for_many_and_a_network_never_holds_them_all() {
        let l = Limiter::new(Limits::of(Env::Prod));
        let t = 9_000_000;
        let open = |ip: String| l.open_socket(&k(&ip), t);
        let school: Vec<Socket> = (0..8).map(|_| open(String::from("198.51.100.7")).unwrap()).collect();
        assert_eq!(open(String::from("198.51.100.7")).unwrap_err(), Refusal::ClientSockets);
        // every /64 of a /56 asks for all it may have
        let line: Vec<Socket> = (0..256)
            .flat_map(|n| (0..8).map(move |_| format!("2001:db8:1:{n:x}::1")))
            .filter_map(|ip| open(ip).ok())
            .collect();
        assert_eq!(line.len(), 16);
        assert_eq!(
            open(String::from("2001:db8:1:ff::1")).unwrap_err(),
            Refusal::NetworkSockets
        );
        assert_eq!(l.sockets(), 24);
        let others: Vec<Socket> = (0..8).map(|n| open(format!("203.0.{n}.1")).unwrap()).collect();
        assert_eq!(open(String::from("192.0.2.1")).unwrap_err(), Refusal::Sockets);
        // a socket that closes gives its network's place back
        drop((others, line));
        assert!(open(String::from("2001:db8:1:ff::1")).is_ok());
        drop(school);
        assert_eq!(l.sockets(), 0);
        // the day's turn forgets no open socket
        let held: Vec<Socket> = (0..16)
            .map(|n| l.open_socket(&k(&format!("2001:db8:2:{n:x}::1")), t).unwrap())
            .collect();
        let next = t + DAY_MS;
        assert_eq!(
            l.open_socket(&k("2001:db8:2:ff::1"), next).unwrap_err(),
            Refusal::NetworkSockets
        );
        drop(held);
        assert!(l.open_socket(&k("2001:db8:2:ff::1"), next).is_ok());
    }

    /// A silent page keeps its place while there is room. A newcomer past a bound has the place of the longest silent
    /// whose going makes the room, its own network's first; none silent, it is refused.
    #[test]
    fn the_longest_silent_page_makes_room_for_a_newcomer() {
        let l = Limiter::new(Limits::of(Env::Prod));
        let t = 9_000_000;
        let there = |s: &Socket| l.lock().open.contains_key(&s.place());
        let mut held: Vec<Socket> = (0..32)
            .map(|n| l.open_socket(&k(&format!("203.0.{}.{n}", n / 2)), t).unwrap())
            .collect();
        l.silent(held[9].place(), Some(t - 5));
        l.silent(held[5].place(), Some(t - 9));
        l.silent(held[20].place(), Some(t - 1));
        assert_eq!(l.sockets(), 32, "silent, each has its place");
        // 203.0.10.0/24 has a silent page of its own, the least silent of the three
        let near = l.open_socket(&k("203.0.10.99"), t).unwrap();
        assert!(!there(&held[20]) && there(&held[5]) && there(&held[9]));
        let first = l.open_socket(&k("192.0.2.1"), t).unwrap();
        assert!(!there(&held[5]) && there(&held[9]), "the longest silent of the others");
        assert_eq!(l.sockets(), 32);
        // the page is heard again
        l.silent(held[9].place(), None);
        assert_eq!(l.open_socket(&k("192.0.2.2"), t).unwrap_err(), Refusal::Sockets);
        // a page whose place went gives none back at its end
        drop(held.remove(20));
        drop(held.remove(5));
        assert_eq!(l.sockets(), 32);
        drop((held, near, first));
        assert_eq!(l.sockets(), 0);
        // past the client's own bound, or its network's, only their own pages make room
        let elsewhere = l.open_socket(&k("192.0.2.1"), t).unwrap();
        l.silent(elsewhere.place(), Some(t - 100));
        let line: Vec<Socket> = (0..16)
            .map(|n| l.open_socket(&k(&format!("2001:db8:1:{:x}::1", n / 8)), t).unwrap())
            .collect();
        assert_eq!(
            l.open_socket(&k("2001:db8:1::1"), t).unwrap_err(),
            Refusal::ClientSockets
        );
        assert_eq!(
            l.open_socket(&k("2001:db8:1:9::1"), t).unwrap_err(),
            Refusal::NetworkSockets
        );
        l.silent(line[8].place(), Some(t));
        assert_eq!(
            l.open_socket(&k("2001:db8:1::1"), t).unwrap_err(),
            Refusal::ClientSockets
        );
        let _new = l.open_socket(&k("2001:db8:1:9::1"), t).unwrap();
        assert!(!there(&line[8]) && there(&elsewhere));
        l.silent(line[0].place(), Some(t));
        let _new = l.open_socket(&k("2001:db8:1::1"), t).unwrap();
        assert!(!there(&line[0]) && there(&elsewhere));
        assert_eq!(l.sockets(), 17);
    }

    #[test]
    fn a_scanning_client_is_paused() {
        let l = Limiter::new(Limits::of(Env::Prod));
        let mut t = 7_000_000;
        for n in 0..21 {
            let mut tk = l.admit(&k("s"), t).unwrap();
            tk.to(&format!("site{}.example", n % 5)).unwrap();
            tk.finish(0, Failure::AtSite, t);
            t += 2_000; // inside its rate
        }
        // paused at the 21st failure, two seconds before
        assert_eq!(l.admit(&k("s"), t).unwrap_err(), Refusal::Scanning(598));
        assert!(l.admit(&k("s"), t + 598_000).is_ok(), "the pause ends");
        // twenty failures spread over more than the window never pause
        let l = Limiter::new(Limits::of(Env::Prod));
        let mut t = 7_000_000;
        for n in 0..40 {
            let mut tk = l.admit(&k("f"), t).unwrap();
            tk.to(&format!("site{n}.example")).unwrap();
            tk.finish(0, Failure::AtSite, t);
            t += 31_000;
        }
        assert!(l.admit(&k("f"), t).is_ok());
    }

    /// One site that is down fails every reader of it, again and again: no reader is paused for it (a scan fails at
    /// many sites).
    #[test]
    fn a_site_that_is_down_pauses_none_of_its_readers() {
        let l = Limiter::new(Limits::of(Env::Prod));
        let mut t = 7_000_000;
        for _ in 0..100 {
            for reader in ["r1", "r2"] {
                let mut tk = l.admit(&k(reader), t).unwrap();
                tk.to("down.example").unwrap();
                tk.finish(0, Failure::AtSite, t);
            }
            t += 2_000;
        }
        assert!(l.admit(&k("r1"), t).is_ok() && l.admit(&k("r2"), t).is_ok());
    }

    /// Past the table's bound the longest idle go an eighth at a time: the table never grows past it, and a newcomer
    /// costs no scan of the whole table each.
    #[test]
    fn the_table_keeps_its_bound_a_sweep_at_a_time() {
        let mut limits = Limits::of(Env::Prod);
        limits.network_in_flight = usize::MAX;
        let l = Limiter::new(limits);
        let held = l.admit(&k("10.255.255.255"), 1).unwrap();
        let socket = l.open_socket(&k("10.254.255.255"), 1).unwrap();
        let t0 = std::time::Instant::now();
        for n in 0..(CLIENTS_MAX as u32 + 50_000) {
            let ip = std::net::Ipv4Addr::from(0x0B00_0000 + n);
            l.admit(&Key::of(IpAddr::V4(ip)), u64::from(n) + 2)
                .unwrap()
                .finish(0, Failure::None, u64::from(n) + 2);
        }
        assert!(l.clients() <= CLIENTS_MAX, "{}", l.clients());
        assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", t0.elapsed());
        assert_eq!(l.in_flight(), 1, "the one with a fetch in flight kept");
        assert_eq!(l.lock().networks["10.254.255.0/24"].sockets, 1, "and one with a socket");
        drop((held, socket));
        assert_eq!((l.in_flight(), l.sockets()), (0, 0));
    }
}
