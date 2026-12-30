// SPDX-License-Identifier: MPL-2.0

//! The web core's way to the site's gateway, kept graceful when the gateway is not: a deadline on every request,
//! retries only where asking again can do no harm, backoff with full jitter honouring the gateway's `Retry-After`, a
//! circuit breaker, a bound on requests in flight with the rest queued, the page being offline, and what the page shows
//! ([`Health`]: nothing while it works). The policy only: the core gives the time (`now`, ms) and the jitter
//! (`0.0..1.0`), so every rule is tested natively. The desktop never reaches a gateway (its internet is this computer's
//! own, `ngfxe-host-fetch`).
//!
//! What the page can tell apart (the gateway's answers to the app's own origin, with CORS and `Retry-After` exposed, in
//! whole seconds): a `429` with the seconds to wait, for a rate or the day's share used up (*"Busy until 00:00 UTC:
//! …"*, its seconds those to midnight UTC; any other `429` says *"Busy: …"*); a `503` when its connections are full
//! (`Retry-After: 1`); a `408` when it did not take the request in time; a `403` when the access code no longer opens
//! it; a `404` on the wire's version, if the page were older than the gateway. A gateway that is down, the tunnel, the
//! edge's own pages and limits (no CORS), a connection the gateway drops past its own bound, and the page's network all
//! look the same: no readable answer ([`Tried::Unreachable`]).

use ngfxe_emu_proto::payload::{NetFailed, NetFailure};
use serde::{Deserialize, Serialize};

use super::{NO_ANSWER, NOT_ANSWERING, OFFLINE, OLD_CODE, RELOAD, TIMED_OUT, USED_UP, busy, refusal};

/// How long a request to the gateway is waited for, ms (the gateway gives up on a site after 20 s; the edge's way).
pub const FETCH_DEADLINE_MS: u32 = 30_000;
/// How long the probe — `GET` on the gateway's URL — is waited for, ms.
pub const PROBE_DEADLINE_MS: u32 = 5_000;
/// Retries at most after a request's first try.
pub const RETRIES: u32 = 2;
/// The most a request and its retries take in all, ms: inside the phone's own wait for a page (45 s), so a retry never
/// answers a phone that stopped waiting.
pub const BUDGET_MS: u64 = 40_000;
/// The longest `Retry-After` a retry waits, seconds: a longer one fails the request at once, busy.
pub const RETRY_AFTER_MAX_S: u64 = 10;
/// Consecutive requests that reach nothing before the breaker opens (a timeout opens it at once).
pub const BREAKER_FAILURES: u32 = 3;
/// The breaker's first wait before a probe, ms; each failed probe doubles it up to [`OPEN_MAX_MS`].
pub const OPEN_FIRST_MS: u64 = 5_000;
/// … at most, ms.
pub const OPEN_MAX_MS: u64 = 60_000;
/// While the breaker is open, a request is held for the next probe when that is this near, ms; else it fails at once.
pub const HOLD_MS: u64 = 10_000;
/// The gateway's fetches in flight for one client at once (its own bound: a fifth draws a `429`).
pub const IN_FLIGHT: u32 = 4;
/// The requests that wait for one of those, beyond which a request fails busy at once (the phone's gateway's queue).
pub const QUEUE: u32 = 8;
/// The relay's socket reopened after a close: the first wait, ms, doubling up to [`REOPEN_MAX_MS`].
pub const REOPEN_FIRST_MS: u64 = 1_000;
/// … at most, ms.
pub const REOPEN_MAX_MS: u64 = 30_000;
/// A connection of the phone's own that finds every place on the relay taken is held for one at most this long, ms:
/// with the far end's own time to open (8 s) well inside the phone's wait (30 s).
pub const PLACE_WAIT_MS: u64 = 8_000;
/// The gateway asked for a place while a connection is held, every so often, ms.
pub const PLACE_ASK_MS: u64 = 1_000;
/// … and later on, while the page shows the gateway busy, ms.
pub const PLACE_ASK_LATER_MS: u64 = 10_000;

/// The words of a `429` that says the day's share is used up (the gateway's `Refusal::Day` and `ClientDay`).
const DAY_WORDS: &str = "Busy until 00:00 UTC";

/// A `429`'s words say the day's share is used up.
pub(crate) fn day(words: &str) -> bool {
    words.trim_start().starts_with(DAY_WORDS)
}

/// What came of one try at the gateway, as the page saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tried {
    /// The gateway answered: a page, or the site's own failure (the gateway works).
    Answered,
    /// The gateway refused before it fetched anything: its status, its `Retry-After` (seconds) and its words.
    Refused {
        /// The HTTP status.
        status: u16,
        /// Its `Retry-After`, seconds.
        retry_after: Option<u64>,
        /// Its words (the body, a line).
        words: String,
    },
    /// No answer the page can read: the gateway down, the tunnel, the edge's pages, the page's network.
    Unreachable,
    /// No answer within the deadline ([`FETCH_DEADLINE_MS`], [`PROBE_DEADLINE_MS`]).
    TimedOut,
}

impl Tried {
    /// A `429` that says the day's share is used up.
    fn day(&self) -> bool {
        matches!(self, Tried::Refused { status: 429, words, .. } if day(words))
    }

    /// The failure a request that ended so says to the phone, and the page's words for it.
    #[must_use]
    pub fn failure(&self) -> NetFailed {
        match self {
            Tried::Refused {
                status,
                retry_after,
                words,
            } => refusal(*status, *retry_after, words),
            Tried::Unreachable | Tried::Answered => NetFailed::new(NetFailure::Off, NO_ANSWER),
            Tried::TimedOut => NetFailed::new(NetFailure::Timeout, TIMED_OUT),
        }
    }
}

/// What the page shows of the way to the gateway: nothing while it works ([`Health::Working`]); a state while a
/// problem lasts, gone when it is over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "RelayHealth"))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Health {
    /// It works, or nothing failed yet.
    Working,
    /// Busy — a rate, or its connections full: the phone's pages and connections wait this many seconds.
    Busy {
        /// Seconds, rounded up.
        seconds: u64,
    },
    /// The day's share used up, until 00:00 UTC.
    UsedUp,
    /// Not answering: the breaker open, the next try in this many seconds.
    Unavailable {
        /// Seconds to the next try, rounded up.
        seconds: u64,
    },
    /// This computer is offline.
    Offline,
    /// The access code no longer opens the gateway (its `403`).
    CodeChanged,
    /// The gateway no longer speaks this page's version (its `404`): the page wants a reload.
    Reload,
}

impl Health {
    /// The failure a request refused at once in this state reports to the phone, and the page's words for it (the
    /// phone's own gateway answers its *No network* or *Network busy* page).
    #[must_use]
    pub fn failure(&self) -> NetFailed {
        match self {
            Health::Busy { seconds } => NetFailed::new(NetFailure::Busy, busy(Some(*seconds))),
            Health::UsedUp => NetFailed::new(NetFailure::Busy, USED_UP),
            Health::Working | Health::Unavailable { .. } => NetFailed::new(NetFailure::Off, NOT_ANSWERING),
            Health::Offline => NetFailed::new(NetFailure::Off, OFFLINE),
            Health::CodeChanged => NetFailed::new(NetFailure::Off, OLD_CODE),
            Health::Reload => NetFailed::new(NetFailure::Off, RELOAD),
        }
    }
}

/// What a request may do now ([`Way::admit`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admit {
    /// Ask the gateway.
    Send,
    /// Wait until then (ms), and ask again.
    Wait(u64),
    /// Fail at once: the way is not there ([`Health`] says why).
    Fail,
}

/// The breaker's state.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    /// Requests go.
    Closed,
    /// Requests fail (or wait for the probe), until a probe at `retry_at`.
    Open {
        /// When the next probe goes, ms.
        retry_at: u64,
    },
    /// A probe is out; requests wait for it. `outage`: after the breaker opened (the page shows it); else the page's
    /// first question, or a socket's refusal being checked, which shows nothing until it fails.
    HalfOpen {
        /// After an opening.
        outage: bool,
    },
    /// The day's share used up until then, ms.
    UsedUp {
        /// Its end, ms.
        until: u64,
    },
    /// The access code refused: nothing goes until the page has a new one (a reload).
    CodeChanged,
    /// The page's version refused: nothing goes until a reload.
    Reload,
}

/// A place on the relay for the phone's own connections ([`Way::relay_place`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayPlace {
    /// One is free, as far as the page knows: the socket opens.
    Free,
    /// Every place is taken, or the gateway is being asked: the connections are held.
    Held,
    /// None came free in time.
    Full,
    /// The gateway names a free one and refuses the socket all the same, or did not say in time.
    Refused,
}

/// The page wants a place on the relay: the gateway refused its socket, and is asked why until there is one.
#[derive(Clone, Copy, Debug)]
struct Want {
    /// The phone's connections are held until then, ms.
    until: u64,
    /// The gateway is asked next then, ms; none: it is being asked.
    ask_at: Option<u64>,
    /// It said last that every place is taken …
    full: bool,
    /// … or that one is free, so often in a row.
    free: u32,
}

/// The way to the gateway: the breaker, the gateway's own waits, a place on its relay, the page's being offline.
#[derive(Clone, Debug)]
pub struct Way {
    state: State,
    /// Consecutive tries that reached nothing.
    failures: u32,
    /// The breaker's wait when it next opens, ms (doubled at each opening, back to the first once the gateway answers).
    open_ms: u64,
    /// The gateway asked for a wait until then, ms (a rate's `429`, a `503`).
    busy_until: u64,
    /// A place on the relay wanted, none found yet.
    want: Option<Want>,
    online: bool,
}

impl Default for Way {
    fn default() -> Self {
        Way {
            state: State::Closed,
            failures: 0,
            open_ms: OPEN_FIRST_MS,
            busy_until: 0,
            want: None,
            online: true,
        }
    }
}

/// `ms` give or take 20 %, by `jitter` (`0.0..1.0`).
fn spread(ms: u64, jitter: f64) -> u64 {
    let j = jitter.clamp(0.0, 1.0);
    (ms as f64 * (0.8 + 0.4 * j)).round() as u64
}

/// Whole seconds from `now` to `at`, rounded up (at least 1 while it is ahead).
fn seconds(now: u64, at: u64) -> u64 {
    at.saturating_sub(now).div_ceil(1_000).max(u64::from(at > now))
}

impl Way {
    /// What a request may do at `now`.
    #[must_use]
    pub fn admit(&self, now: u64) -> Admit {
        if !self.online {
            return Admit::Fail;
        }
        match &self.state {
            State::CodeChanged | State::Reload => Admit::Fail,
            State::UsedUp { until } if now < *until => Admit::Fail,
            State::Open { retry_at } if *retry_at > now + HOLD_MS => Admit::Fail,
            // the probe is near (or out): held for it
            State::Open { retry_at } => Admit::Wait((*retry_at).max(now + 100)),
            State::HalfOpen { .. } => Admit::Wait(now + 250),
            _ if self.busy_until > now + RETRY_AFTER_MAX_S * 1_000 => Admit::Fail,
            _ if self.busy_until > now => Admit::Wait(self.busy_until),
            _ => Admit::Send,
        }
    }

    /// A try's end at `now` (a request's or the probe's), the breaker moved by it; `jitter` in `0.0..1.0`.
    pub fn record(&mut self, now: u64, tried: &Tried, jitter: f64) {
        match tried {
            Tried::Answered => self.answered(),
            Tried::Refused { status: 403, .. } => self.state = State::CodeChanged,
            Tried::Refused { status: 404, .. } => self.state = State::Reload,
            Tried::Refused {
                status: 429 | 503,
                retry_after,
                ..
            } => {
                let wait = retry_after.unwrap_or(1).max(1) * 1_000;
                if tried.day() {
                    self.answered();
                    self.state = State::UsedUp { until: now + wait };
                } else {
                    self.answered();
                    self.busy_until = self.busy_until.max(now + wait);
                }
            }
            // another refusal: the gateway answers (its words are the request's)
            Tried::Refused { .. } => self.answered(),
            Tried::Unreachable | Tried::TimedOut => {
                self.failures += 1;
                let open = matches!(tried, Tried::TimedOut)
                    || self.failures >= BREAKER_FAILURES
                    || matches!(self.state, State::HalfOpen { .. });
                if open {
                    // the next opening waits twice as long, until the gateway answers
                    self.state = State::Open {
                        retry_at: now + spread(self.open_ms, jitter),
                    };
                    self.open_ms = (self.open_ms * 2).min(OPEN_MAX_MS);
                }
            }
        }
    }

    /// The gateway answered: the breaker closed, its waits forgotten.
    fn answered(&mut self) {
        self.failures = 0;
        self.open_ms = OPEN_FIRST_MS;
        if matches!(self.state, State::Open { .. } | State::HalfOpen { .. }) {
            self.state = State::Closed;
        }
    }

    /// Sends a probe now whatever the breaker's state (the page's first question at its start, or a socket the gateway
    /// would not open), unless one is out or the gateway's answer stands until a reload; requests wait for it (half
    /// open), and its failure opens the breaker at once. Returns whether it goes.
    pub fn probe_now(&mut self) -> bool {
        match self.state {
            State::Closed | State::Open { .. } if self.online => {
                self.state = State::HalfOpen {
                    outage: self.state != State::Closed,
                };
                true
            }
            _ => false,
        }
    }

    /// Whether a probe goes now (the breaker open and its time come: it is then half-open, its probe out).
    pub fn probe_due(&mut self, now: u64) -> bool {
        match self.state {
            State::Open { retry_at } if self.online && now >= retry_at => {
                self.state = State::HalfOpen { outage: true };
                true
            }
            _ => false,
        }
    }

    /// The page went offline or online again at `now`: online, an open breaker probes at once.
    pub fn set_online(&mut self, now: u64, online: bool) {
        self.online = online;
        if online && let State::Open { retry_at } = &mut self.state {
            *retry_at = (*retry_at).min(now);
        }
    }

    /// The gateway's day share ended, or the page was shown again: an open breaker probes at once.
    pub fn wake(&mut self, now: u64) {
        if let State::Open { retry_at } = &mut self.state {
            *retry_at = (*retry_at).min(now);
        }
    }

    /// The gateway refused the relay's socket at `now` (the browser hides why): its status, asked next, says whether
    /// every place is taken.
    pub fn relay_refused(&mut self, now: u64) {
        let w = self.want.get_or_insert(Want {
            until: now + PLACE_WAIT_MS,
            ask_at: None,
            full: false,
            free: 0,
        });
        w.ask_at = None;
    }

    /// The gateway's status at `now`: every place on the relay taken for this page (`full`), or not; none: it did not
    /// answer. Nothing where the page wants no place.
    pub fn relay_said(&mut self, now: u64, full: Option<bool>) {
        let Some(w) = self.want.as_mut() else { return };
        match full {
            Some(true) => (w.full, w.free) = (true, 0),
            Some(false) => (w.full, w.free) = (false, w.free + 1),
            None => {}
        }
        if full == Some(false) && now >= w.until {
            // a place, and no connection held for it
            self.want = None;
            return;
        }
        let every = if now < w.until {
            PLACE_ASK_MS
        } else {
            PLACE_ASK_LATER_MS
        };
        w.ask_at = Some(now + every);
    }

    /// Whether the gateway's status is asked now for a place on the relay (it is then being asked).
    pub fn relay_due(&mut self, now: u64) -> bool {
        // while the breaker is not closed its own probe asks the same
        if !self.online || self.state != State::Closed {
            return false;
        }
        match self.want.as_mut() {
            Some(w) if w.full && w.ask_at.is_some_and(|at| now >= at) => {
                w.ask_at = None;
                true
            }
            _ => false,
        }
    }

    /// The phone asks for a connection of its own at `now`, with no socket open and none held: whether the socket opens
    /// ([`RelayPlace::Free`]), or the connection is held from now on (every place was taken when the gateway last said:
    /// it is asked again at once).
    pub fn relay_wanted(&mut self, now: u64) -> RelayPlace {
        match self.want.as_mut() {
            Some(w) if w.full => {
                w.until = now + PLACE_WAIT_MS;
                w.ask_at = w.ask_at.map(|at| at.min(now));
            }
            _ => self.want = None,
        }
        self.relay_place(now)
    }

    /// Whether the connections held for a place on the relay go on waiting at `now`.
    #[must_use]
    pub fn relay_place(&self, now: u64) -> RelayPlace {
        match &self.want {
            None => RelayPlace::Free,
            Some(w) if w.full && now < w.until => RelayPlace::Held,
            Some(w) if w.full => RelayPlace::Full,
            Some(w) if w.ask_at.is_none() && now < w.until => RelayPlace::Held,
            Some(w) if w.ask_at.is_some() && w.free == 1 => RelayPlace::Free,
            Some(_) => RelayPlace::Refused,
        }
    }

    /// The relay's socket is open, or its connections failed for another reason than a full relay.
    pub fn relay_settled(&mut self) {
        self.want = None;
    }

    /// What the page shows at `now`.
    #[must_use]
    pub fn health(&self, now: u64) -> Health {
        if !self.online {
            return Health::Offline;
        }
        match &self.state {
            State::CodeChanged => Health::CodeChanged,
            State::Reload => Health::Reload,
            State::UsedUp { until } if now < *until => Health::UsedUp,
            State::Open { retry_at } => Health::Unavailable {
                seconds: seconds(now, *retry_at),
            },
            State::HalfOpen { outage: true } => Health::Unavailable { seconds: 0 },
            _ if self.busy_until > now => Health::Busy {
                seconds: seconds(now, self.busy_until),
            },
            // every place on the relay taken: the next time the gateway is asked for one (the phone's pages go on)
            _ => match &self.want {
                Some(w) if w.full => Health::Busy {
                    seconds: w.ask_at.map_or(1, |at| seconds(now, at).max(1)),
                },
                _ => Health::Working,
            },
        }
    }
}

/// How long to wait before asking again after a failed try, ms, or `None`: no retry. `idempotent`: asking again can do
/// no harm (a `GET` or `HEAD`, a name lookup); a `POST` is retried only after a refusal the gateway gave before
/// fetching anything (its `429`, `503`, and `408` for a request not taken in time), never after a failure whose end the
/// page cannot see. `attempt`: the retries so far; `elapsed`: the request's time so far, ms ([`BUDGET_MS`]). The wait
/// is the gateway's `Retry-After` or backoff with full jitter, `jitter × min(8 s, 0.5 s × 2^attempt)`, whichever is
/// longer.
#[must_use]
pub fn retry_delay(idempotent: bool, attempt: u32, tried: &Tried, elapsed: u64, jitter: f64) -> Option<u64> {
    if attempt >= RETRIES {
        return None;
    }
    let backoff = (jitter.clamp(0.0, 1.0) * (500u64 << attempt.min(4)).min(8_000) as f64).round() as u64;
    let wait = match tried {
        Tried::Unreachable | Tried::TimedOut if idempotent => backoff,
        Tried::Refused {
            status: 429 | 503,
            retry_after,
            ..
        } if !tried.day() => {
            let after = retry_after.unwrap_or(1);
            if after > RETRY_AFTER_MAX_S {
                return None;
            }
            backoff.max(after * 1_000)
        }
        // the gateway gave up reading the request: nothing was fetched
        Tried::Refused { status: 408, .. } => backoff.max(1_000),
        _ => return None,
    };
    (elapsed + wait + u64::from(FETCH_DEADLINE_MS) / 3 <= BUDGET_MS).then_some(wait)
}

/// The seconds the gateway's words name (`… try again in 12 s`), if they name some.
#[must_use]
pub fn seconds_in(words: &str) -> Option<u64> {
    let (_, after) = words.rsplit_once(" in ")?;
    let n = after
        .strip_suffix(" s")
        .or_else(|| after.split_once(" s").map(|(n, _)| n))?;
    n.trim().parse().ok()
}

/// The relay's socket reopened after its `n`th close in a row (from 0), ms: 1, 2, 4 … 30 s, give or take 20 %.
#[must_use]
pub fn reopen_delay(n: u32, jitter: f64) -> u64 {
    spread((REOPEN_FIRST_MS << n.min(5)).min(REOPEN_MAX_MS), jitter)
}

/// The requests to the gateway at once ([`IN_FLIGHT`]) and those waiting for one ([`QUEUE`]).
#[derive(Clone, Debug, Default)]
pub struct Lanes {
    in_flight: u32,
    waiting: u32,
}

/// A request's place in [`Lanes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// It goes now (a lane taken: give it back with [`Lanes::done`]).
    Go,
    /// It waits for a lane (in the queue: leave it with [`Lanes::leave`], then ask again).
    Queued,
    /// The queue is full: it fails busy at once.
    Full,
}

impl Lanes {
    /// A request's place: a lane if one is free, else the queue if it has room. `queued`: the request is already queued
    /// (asking again for a lane).
    pub fn enter(&mut self, queued: bool) -> Place {
        if self.in_flight < IN_FLIGHT {
            if queued {
                self.waiting -= 1;
            }
            self.in_flight += 1;
            return Place::Go;
        }
        if queued {
            return Place::Queued;
        }
        if self.waiting < QUEUE {
            self.waiting += 1;
            return Place::Queued;
        }
        Place::Full
    }

    /// A lane given back.
    pub fn done(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);
    }

    /// A queued request gave up its place.
    pub fn leave(&mut self) {
        self.waiting = self.waiting.saturating_sub(1);
    }

    /// The requests in flight and waiting.
    #[must_use]
    pub const fn counts(&self) -> (u32, u32) {
        (self.in_flight, self.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, retry_after: Option<u64>, words: &str) -> Tried {
        Tried::Refused {
            status,
            retry_after,
            words: words.to_owned(),
        }
    }

    /// The gateway's refusals of a fetch past its share, in its contract's words and wait (held to its code by its own
    /// test): the retry path, never the day's, for a `POST` too after the gateway's wait, without moving the breaker;
    /// the refusal after the last retry ends the request busy.
    #[test]
    fn a_fetch_past_its_share_at_the_gateway_is_asked_again() {
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../hosting/apps/ngfxe-gateway/contract.json"
        ))
        .unwrap();
        let said = &contract["refusals"];
        let after = said["retry_after_s"].as_u64().unwrap();
        let words = said["words"].as_object().unwrap();
        assert!(words.contains_key("in-flight"), "{words:?}");
        for (kind, w) in words {
            let w = w.as_str().unwrap();
            assert!(!day(w), "{kind}: a day's words");
            let tried = refused(429, Some(after), w);
            for idempotent in [true, false] {
                for attempt in 0..RETRIES {
                    assert_eq!(
                        retry_delay(idempotent, attempt, &tried, 0, 0.0),
                        Some(after * 1_000),
                        "{kind}: try {attempt}"
                    );
                }
                assert_eq!(
                    retry_delay(idempotent, RETRIES, &tried, 0, 0.0),
                    None,
                    "{kind}: the last"
                );
            }
            assert_eq!(
                tried.failure(),
                NetFailed::new(NetFailure::Busy, busy(Some(after))),
                "{kind}"
            );
            let mut w = Way::default();
            w.record(0, &tried, 0.5);
            assert_eq!(w.health(0), Health::Busy { seconds: after }, "{kind}");
            assert_eq!(
                w.health(after * 1_000),
                Health::Working,
                "{kind}: the breaker not moved"
            );
        }
    }

    #[test]
    fn a_working_way_shows_nothing_and_lets_every_request_go() {
        let w = Way::default();
        assert_eq!(w.health(0), Health::Working);
        assert_eq!(w.admit(0), Admit::Send);
    }

    #[test]
    fn three_requests_that_reach_nothing_open_the_breaker_and_a_probe_closes_it() {
        let mut w = Way::default();
        w.record(1_000, &Tried::Unreachable, 0.5);
        w.record(1_100, &Tried::Unreachable, 0.5);
        assert_eq!(w.health(1_100), Health::Working, "two are not yet an outage");
        w.record(1_200, &Tried::Unreachable, 0.5);
        // open: the next probe 5 s on (±20 %: 0.5 is the middle)
        assert_eq!(w.health(1_200), Health::Unavailable { seconds: 5 });
        // a request far from the probe fails at once; one near it is held for it
        assert_eq!(w.admit(1_200 + 100), Admit::Wait(6_200));
        assert_eq!(w.admit(1_200), Admit::Wait(6_200));
        assert!(!w.probe_due(6_000));
        assert!(w.probe_due(6_200));
        assert_eq!(w.admit(6_300), Admit::Wait(6_550), "a probe out: held");
        w.record(6_400, &Tried::Answered, 0.5);
        assert_eq!((w.health(6_400), w.admit(6_400)), (Health::Working, Admit::Send));
    }

    #[test]
    fn a_failed_probe_doubles_the_wait_up_to_a_minute_and_a_timeout_opens_at_once() {
        let mut w = Way::default();
        w.record(0, &Tried::TimedOut, 0.5);
        assert_eq!(w.health(0), Health::Unavailable { seconds: 5 });
        let mut now = 5_000;
        let mut waits = Vec::new();
        for _ in 0..6 {
            assert!(w.probe_due(now));
            w.record(now, &Tried::Unreachable, 0.5);
            let Health::Unavailable { seconds } = w.health(now) else {
                panic!("open")
            };
            waits.push(seconds);
            now += seconds * 1_000;
        }
        assert_eq!(waits, [10, 20, 40, 60, 60, 60]);
        // a request then, far from the next probe, fails at once
        assert_eq!(w.admit(now - 59_000), Admit::Fail);
    }

    #[test]
    fn the_gateways_waits_are_honoured_and_its_day_is_used_up_until_midnight() {
        let mut w = Way::default();
        w.record(
            0,
            &refused(
                429,
                Some(12),
                "Busy: too many pages asked from this address; try again in 12 s",
            ),
            0.5,
        );
        assert_eq!(w.health(0), Health::Busy { seconds: 12 });
        // past the longest wait a retry takes: fail at once, busy
        assert_eq!(w.admit(0), Admit::Fail);
        assert_eq!(w.admit(3_000), Admit::Wait(12_000));
        assert_eq!((w.health(12_000), w.admit(12_000)), (Health::Working, Admit::Send));
        let mut full = Way::default();
        full.record(0, &refused(503, Some(1), "the gateway is busy"), 0.5);
        assert_eq!(full.admit(500), Admit::Wait(1_000));
        let mut d = Way::default();
        d.record(
            0,
            &refused(
                429,
                Some(3_600),
                "Busy until 00:00 UTC: this address's pages for today are used up",
            ),
            0.5,
        );
        assert_eq!((d.health(1_000), d.admit(1_000)), (Health::UsedUp, Admit::Fail));
        assert_eq!(
            (d.health(3_600_000), d.admit(3_600_000)),
            (Health::Working, Admit::Send)
        );
    }

    #[test]
    fn a_changed_code_and_an_old_page_stop_every_request_until_a_reload() {
        let mut w = Way::default();
        w.record(0, &refused(403, None, "the access code is not this site's"), 0.5);
        assert_eq!((w.health(1), w.admit(1)), (Health::CodeChanged, Admit::Fail));
        w.record(5, &Tried::Answered, 0.5);
        assert_eq!(w.health(5), Health::CodeChanged, "only a new page mends it");
        let mut v = Way::default();
        v.record(0, &refused(404, None, "not found"), 0.5);
        assert_eq!((v.health(1), v.admit(1)), (Health::Reload, Admit::Fail));
    }

    #[test]
    fn the_first_probe_holds_the_requests_and_its_failure_opens_the_breaker_at_once() {
        let mut w = Way::default();
        assert!(w.probe_now());
        assert!(!w.probe_now(), "one probe out at once");
        assert_eq!(
            (w.health(0), w.admit(0)),
            (Health::Working, Admit::Wait(250)),
            "nothing shown while it asks"
        );
        w.record(5_000, &Tried::Unreachable, 0.5);
        assert_eq!(
            w.health(5_000),
            Health::Unavailable { seconds: 5 },
            "the first wait, not doubled"
        );
        // a probe the breaker's schedule sends after it answers: closed
        assert!(w.probe_due(10_000));
        w.record(10_100, &Tried::Answered, 0.5);
        assert_eq!((w.health(10_100), w.admit(10_100)), (Health::Working, Admit::Send));
        // the gateway's refusal of the code stands: no probe mends it
        w.record(11_000, &refused(403, None, "x"), 0.5);
        assert!(!w.probe_now());
    }

    #[test]
    fn offline_says_so_and_online_again_probes_at_once() {
        let mut w = Way::default();
        w.set_online(0, false);
        assert_eq!((w.health(0), w.admit(0)), (Health::Offline, Admit::Fail));
        w.record(10, &Tried::Unreachable, 0.5);
        w.record(20, &Tried::Unreachable, 0.5);
        w.record(30, &Tried::Unreachable, 0.5);
        assert!(!w.probe_due(60_000), "no probe while offline");
        w.set_online(100, true);
        assert!(w.probe_due(100));
        w.record(150, &Tried::Answered, 0.5);
        assert_eq!(w.health(150), Health::Working);
    }

    #[test]
    fn a_get_is_asked_again_after_any_failure_and_a_post_only_after_a_refusal() {
        // a network failure: a GET again with backoff, never a POST
        let wait = retry_delay(true, 0, &Tried::Unreachable, 0, 1.0).unwrap();
        assert_eq!(wait, 500);
        assert_eq!(retry_delay(true, 1, &Tried::TimedOut, 0, 1.0), Some(1_000));
        assert_eq!(
            retry_delay(true, 0, &Tried::Unreachable, 0, 0.0),
            Some(0),
            "full jitter"
        );
        assert_eq!(retry_delay(false, 0, &Tried::Unreachable, 0, 0.5), None);
        assert_eq!(retry_delay(false, 0, &Tried::TimedOut, 0, 0.5), None);
        // a refusal before any fetch: both, after its Retry-After
        let busy = refused(429, Some(2), "Busy");
        assert_eq!(retry_delay(false, 0, &busy, 0, 0.5), Some(2_000));
        assert_eq!(
            retry_delay(true, 0, &refused(503, Some(1), "full"), 0, 0.0),
            Some(1_000)
        );
        // too long a wait, a day's share, a site's own failure, the retries spent, the phone's wait run out: none
        assert_eq!(retry_delay(true, 0, &refused(429, Some(30), "Busy"), 0, 0.5), None);
        assert_eq!(
            retry_delay(true, 0, &refused(429, Some(9), "Busy until 00:00 UTC: …"), 0, 0.5),
            None
        );
        assert_eq!(retry_delay(true, 0, &refused(500, None, "x"), 0, 0.5), None);
        // a request the gateway did not take in time: asked again, a POST too; a malformed or too large one: not
        assert_eq!(retry_delay(false, 0, &refused(408, None, "x"), 0, 0.5), Some(1_000));
        assert_eq!(retry_delay(true, 0, &refused(400, None, "x"), 0, 0.5), None);
        assert_eq!(retry_delay(true, 0, &refused(413, None, "x"), 0, 0.5), None);
        assert_eq!(retry_delay(true, RETRIES, &Tried::Unreachable, 0, 0.5), None);
        assert_eq!(retry_delay(true, 0, &busy, 35_000, 0.5), None);
    }

    #[test]
    fn four_go_at_once_eight_wait_and_the_next_fails() {
        let mut l = Lanes::default();
        for _ in 0..IN_FLIGHT {
            assert_eq!(l.enter(false), Place::Go);
        }
        for _ in 0..QUEUE {
            assert_eq!(l.enter(false), Place::Queued);
        }
        assert_eq!(l.enter(false), Place::Full);
        assert_eq!(l.counts(), (IN_FLIGHT, QUEUE));
        // a queued one asks again: still full, then a lane freed
        assert_eq!(l.enter(true), Place::Queued);
        l.done();
        assert_eq!(l.enter(true), Place::Go);
        assert_eq!(l.counts(), (IN_FLIGHT, QUEUE - 1));
        l.leave();
        assert_eq!(l.counts(), (IN_FLIGHT, QUEUE - 2));
    }

    #[test]
    fn the_relays_socket_reopens_later_each_time_up_to_half_a_minute() {
        let waits: Vec<u64> = (0..7).map(|n| reopen_delay(n, 0.5)).collect();
        assert_eq!(waits, [1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000]);
        assert_eq!(reopen_delay(0, 0.0), 800);
        assert_eq!(reopen_delay(0, 1.0), 1_200);
        // a limit's close names its wait
        assert_eq!(
            seconds_in("Busy: too many pages asked from this address; try again in 12 s"),
            Some(12)
        );
        assert_eq!(seconds_in("try again in 7 s."), Some(7));
        assert_eq!(
            seconds_in("Busy: the relay carries as many phones' own connections as it may; try again"),
            None
        );
    }

    /// Every place on the relay taken: the phone's connection is held, the gateway asked each second, the page shows it
    /// busy while the phone's pages go on; a place given back opens the socket. Past eight seconds the connection fails,
    /// and the gateway is still asked, more slowly, until a place is free.
    #[test]
    fn a_connection_waits_eight_seconds_for_a_place_on_the_relay() {
        let mut w = Way::default();
        assert_eq!(w.relay_wanted(0), RelayPlace::Free);
        w.relay_said(0, Some(true));
        assert_eq!(
            w.health(0),
            Health::Working,
            "a full relay is nothing to a page that wants no place"
        );
        w.relay_refused(1_000);
        assert!(w.probe_now());
        assert_eq!(
            (w.relay_place(1_050), w.health(1_050)),
            (RelayPlace::Held, Health::Working)
        );
        w.record(1_100, &Tried::Answered, 0.5);
        w.relay_said(1_100, Some(true));
        assert_eq!(
            (w.relay_place(1_100), w.health(1_100), w.admit(1_100)),
            (RelayPlace::Held, Health::Busy { seconds: 1 }, Admit::Send)
        );
        assert!(!w.relay_due(2_000));
        assert!(w.relay_due(2_100) && !w.relay_due(2_100), "one question at once");
        assert_eq!(
            (w.relay_place(2_150), w.health(2_150)),
            (RelayPlace::Held, Health::Busy { seconds: 1 })
        );
        // a place given back: taken by another before the socket opened, then free again
        w.relay_said(2_200, Some(false));
        assert_eq!(
            (w.relay_place(2_200), w.health(2_200)),
            (RelayPlace::Free, Health::Working)
        );
        w.relay_refused(2_300);
        assert_eq!(w.relay_place(2_300), RelayPlace::Held);
        w.relay_said(2_400, Some(true));
        assert!(w.relay_due(3_400));
        w.relay_said(3_450, Some(false));
        assert_eq!(w.relay_place(3_450), RelayPlace::Free);
        w.relay_settled();
        assert_eq!(
            (w.relay_place(3_500), w.health(3_500)),
            (RelayPlace::Free, Health::Working)
        );

        // none given back in time
        w.relay_refused(10_000);
        for now in (10_000..18_000).step_by(1_000) {
            assert_eq!(w.relay_place(now), RelayPlace::Held);
            w.relay_said(now, Some(true));
            assert!(w.relay_due(now + 1_000));
        }
        assert_eq!(w.relay_place(18_000), RelayPlace::Full);
        w.relay_said(18_050, Some(true));
        assert_eq!(w.health(18_050), Health::Busy { seconds: 10 });
        assert!(!w.relay_due(28_000));
        // the phone tries again: held anew, the gateway asked at once
        assert_eq!(w.relay_wanted(20_000), RelayPlace::Held);
        assert!(w.relay_due(20_000));
        w.relay_said(20_100, Some(true));
        assert_eq!(w.relay_place(28_000), RelayPlace::Full);
        // nobody waits when a place comes free: the page shows nothing
        assert!(w.relay_due(28_000));
        w.relay_said(28_100, Some(false));
        assert_eq!(
            (w.relay_place(28_100), w.health(28_100)),
            (RelayPlace::Free, Health::Working)
        );
    }

    /// A socket refused for another reason than a full relay: one more try, then the connection fails at once, as with
    /// a gateway that does not answer or is older than the question.
    #[test]
    fn a_socket_refused_with_places_free_is_not_waited_for() {
        let mut w = Way::default();
        w.relay_refused(0);
        w.relay_said(100, Some(false));
        assert_eq!(w.relay_place(100), RelayPlace::Free);
        w.relay_refused(200);
        w.relay_said(300, Some(false));
        assert_eq!(
            (w.relay_place(300), w.health(300)),
            (RelayPlace::Refused, Health::Working)
        );
        w.relay_settled();
        w.relay_refused(1_000);
        w.relay_said(6_000, None);
        assert_eq!(w.relay_place(6_000), RelayPlace::Refused);
        assert!(!w.relay_due(60_000));
        assert_eq!(
            w.relay_wanted(60_000),
            RelayPlace::Free,
            "the next connection asks anew"
        );
        // an answer that never came
        w.relay_refused(70_000);
        assert_eq!(w.relay_place(77_999), RelayPlace::Held);
        assert_eq!(w.relay_place(78_000), RelayPlace::Refused);
        // offline, or while the breaker's own probes ask, no question of its own
        w.relay_said(78_100, Some(true));
        w.set_online(78_200, false);
        assert!(!w.relay_due(90_000));
        assert_eq!(w.health(90_000), Health::Offline);
        w.set_online(90_000, true);
        w.record(90_000, &Tried::TimedOut, 0.5);
        assert!(!w.relay_due(90_001));
        assert_eq!(w.health(90_001), Health::Unavailable { seconds: 5 });
    }

    #[test]
    fn a_request_refused_at_once_says_why_to_the_phone() {
        assert_eq!(Health::Offline.failure(), NetFailed::new(NetFailure::Off, OFFLINE));
        assert_eq!(Health::Busy { seconds: 3 }.failure().why, NetFailure::Busy);
        assert_eq!(Health::UsedUp.failure(), NetFailed::new(NetFailure::Busy, USED_UP));
        assert_eq!(
            Tried::TimedOut.failure(),
            NetFailed::new(NetFailure::Timeout, TIMED_OUT)
        );
        assert_eq!(Tried::Unreachable.failure(), NetFailed::new(NetFailure::Off, NO_ANSWER));
        assert_eq!(
            refused(403, None, "x").failure(),
            NetFailed::new(NetFailure::Off, OLD_CODE)
        );
    }

    #[test]
    fn the_health_travels_as_the_page_reads_it() {
        assert_eq!(
            serde_json::to_string(&Health::Working).unwrap(),
            r#"{"state":"working"}"#
        );
        assert_eq!(
            serde_json::to_string(&Health::Busy { seconds: 12 }).unwrap(),
            r#"{"state":"busy","seconds":12}"#
        );
        assert_eq!(
            serde_json::to_string(&Health::CodeChanged).unwrap(),
            r#"{"state":"code_changed"}"#
        );
    }
}
