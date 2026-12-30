// SPDX-License-Identifier: MPL-2.0

//! The internet through this computer in the browser, the way the page's `hello` names ([`InternetWay`], from its
//! `env.json`):
//!
//! - the relay ([`InternetWay::Gateway`]): a gateway (the hosted one, `https://gw.ngfxe.com/api/internet/v1`, or a
//!   local `ngfxe-gateway`), cross-origin with `mode: "cors"` and `credentials: "include"` so the access code's cookie
//!   for `ngfxe.com` goes with it, its refusals in the page's words ([`ngfxe_app_model::gateway::refusal`]); a page
//!   that holds no code asks nothing and says so;
//! - off ([`InternetWay::Off`]), with why, including a page without an environment (the dev server's).
//!
//! A request is the protocol's canonical bytes (`ngfxe-emu-proto`'s `encode_value` of a `NetRequest`), its answer those
//! of a `NetAnswer`, sent as `application/octet-stream`, a type no form or `no-cors` fetch may send, which keeps the
//! relay's preflight.
//!
//! Graceful when the gateway is not ([`Gateway`]; the policy is `ngfxe_app_model::gateway::health`'s, tested natively,
//! the clock, timers and fetches are here): a deadline on every request (an `AbortController`), retries only where
//! safe, the gateway's `Retry-After` honoured, a circuit breaker whose probe is the question below, four requests in
//! flight and eight waiting, the page being offline (`Command::Online`). While the way fails, a request fails at once
//! (the phone's own gateway answers its *No network* or *Network busy* page) and the phone runs on. What the page shows
//! ([`Event::Gateway`]: nothing while it works) is posted when it changes, and every second while a wait counts down.
//!
//! The question, `GET` on the gateway's URL, goes at `hello` without holding the page's start: `Ready` offers the
//! internet and the phone's own connections where the environment names a gateway and the page holds its code, and
//! requests made while the question is out wait for its answer, which also says whether the gateway carries a phone's
//! own connections (its status's `relay`: `super::relay`). The same question is the breaker's probe.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::Uint8Array;
use ngfxe_app_model::gateway::health::{
    Admit, BUDGET_MS, FETCH_DEADLINE_MS, Health, Lanes, PROBE_DEADLINE_MS, Place, RelayPlace, Tried, Way, retry_delay,
};
use ngfxe_app_model::gateway::{GatewayStatus, NO_ANSWER, NO_CODE, NO_RELAY_GATEWAY, QUEUE_FULL, relay_socket};
use ngfxe_app_model::internet::{InternetWay, NO_SITE_RELAY};
use ngfxe_app_proto::protocol::Event;
use ngfxe_emu_proto::gateway;
use ngfxe_emu_proto::payload::{NetAnswer, NetAsk, NetFailed, NetFailure, NetMethod, NetRequest};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{AbortController, Performance, RequestInit, Response, WorkerGlobalScope};

use super::library::sleep_ms;
use super::{Port, js_err, post_on};
use ngfxe_app_shell::web::{clear_timeout, set_timeout};

/// Why a way that is off is off: its reason, or the environment's want of a relay when it gives none.
fn off_reason(reason: &str) -> String {
    if reason.is_empty() {
        NO_SITE_RELAY.to_owned()
    } else {
        reason.to_owned()
    }
}

/// Where a way's requests go: the relay's URL, or why there is none (off, or a page without its access code).
pub(super) fn target(way: &InternetWay) -> Result<&str, String> {
    match way {
        InternetWay::Gateway {
            cookie: Some(_),
            code: false,
            ..
        } => Err(NO_CODE.to_owned()),
        InternetWay::Gateway { relay, .. } => Ok(relay.as_str()),
        InternetWay::Off { reason } => Err(off_reason(reason)),
    }
}

/// An answer: its status, its `Retry-After` (seconds) and its body.
struct Got {
    status: u16,
    retry: Option<u64>,
    body: Vec<u8>,
}

/// A `Retry-After`'s seconds: a number, or an HTTP date.
fn retry_after(v: &str) -> Option<u64> {
    let v = v.trim();
    if let Ok(s) = v.parse() {
        return Some(s);
    }
    let at = js_sys::Date::parse(v);
    (!at.is_nan()).then(|| ((at - js_sys::Date::now()).max(0.0) / 1_000.0).ceil() as u64)
}

/// The worker's `fetch` of `url` with `init`, cross-origin with cookies, given up after `deadline` ms: what came of it,
/// and the answer when one came.
async fn attempt(url: &str, init: &RequestInit, deadline: u32) -> (Tried, Option<Got>) {
    let _ = js_sys::Reflect::set(init, &"mode".into(), &"cors".into());
    let _ = js_sys::Reflect::set(init, &"credentials".into(), &"include".into());
    let Ok(ctl) = AbortController::new() else {
        return (Tried::Unreachable, None);
    };
    let signal = ctl.signal();
    init.set_signal(Some(&signal));
    // the deadline: the fetch and its body's reading both end at the abort
    let abort = Closure::<dyn FnMut()>::new(move || ctl.abort());
    let timer = set_timeout(abort.as_ref().unchecked_ref(), deadline as i32);
    let got = fetch_raw(url, init).await;
    clear_timeout(&timer);
    drop(abort);
    match got {
        Ok(g) if g.status == 200 => (Tried::Answered, Some(g)),
        Ok(g) => (
            Tried::Refused {
                status: g.status,
                retry_after: g.retry,
                words: String::from_utf8_lossy(&g.body).trim().chars().take(200).collect(),
            },
            Some(g),
        ),
        Err(_) if signal.aborted() => (Tried::TimedOut, None),
        // down, the tunnel, the edge's pages (no CORS) or the page's network: a page cannot tell them apart
        Err(_) => (Tried::Unreachable, None),
    }
}

/// The `fetch` itself: an answer, or why none.
async fn fetch_raw(url: &str, init: &RequestInit) -> Result<Got, String> {
    let scope: WorkerGlobalScope = js_sys::global().unchecked_into();
    let resp = JsFuture::from(scope.fetch_with_str_and_init(url, init))
        .await
        .map_err(|e| js_err(&e))?;
    let resp: Response = resp.dyn_into().map_err(|_| String::from("not a response"))?;
    let status = resp.status();
    let retry = resp
        .headers()
        .get("Retry-After")
        .ok()
        .flatten()
        .and_then(|v| retry_after(&v));
    let buf = JsFuture::from(resp.array_buffer().map_err(|e| js_err(&e))?)
        .await
        .map_err(|e| js_err(&e))?;
    Ok(Got {
        status,
        retry,
        body: Uint8Array::new(&buf).to_vec(),
    })
}

/// Asking again can do no harm: a `GET`, a `HEAD`, a name's lookup.
fn idempotent(ask: &NetAsk) -> bool {
    match ask {
        NetAsk::Fetch { method, .. } => !matches!(method, NetMethod::Post),
        NetAsk::Resolve { .. } | NetAsk::Lookup { .. } => true,
    }
}

/// A number in `0.0..1.0` for the waits' jitter.
fn jitter() -> f64 {
    js_sys::Math::random()
}

/// What the page is told of the way.
type Told = (Health, Option<String>, Option<String>);

/// The way to the site's gateway as the web core keeps it.
pub(super) struct Gateway {
    port: Port,
    perf: Performance,
    /// The gateway's URL (`…/api/internet/v1`); empty: the page has none to ask.
    url: String,
    way: Way,
    lanes: Lanes,
    /// Why the gateway's answer leaves the phone no internet (a gateway that fetches nothing), if it does.
    internet_off: Option<String>,
    /// Why it carries no connection of the phone's own (its status names no relay), if it carries none.
    relay_off: Option<String>,
    /// What the page was last told.
    told: Told,
    /// The timer runs: probes due, waits counted down.
    ticking: bool,
}

/// The gateway's way, shared by the core and its requests' tasks.
pub(super) type Shared = Rc<RefCell<Gateway>>;

impl Gateway {
    /// None to ask yet (`hello` names it).
    pub(super) fn new(port: Port, perf: Performance) -> Shared {
        Rc::new(RefCell::new(Gateway {
            port,
            perf,
            url: String::new(),
            way: Way::default(),
            lanes: Lanes::default(),
            internet_off: None,
            relay_off: None,
            told: (Health::Working, None, None),
            ticking: false,
        }))
    }

    /// The core's clock, ms (`performance.now`).
    pub(super) fn now(&self) -> u64 {
        self.perf.now().max(0.0) as u64
    }

    /// Why the phone's own connections are not carried, as the gateway's answer found, if they are not.
    pub(super) fn relay_off(&self) -> Option<&str> {
        self.relay_off.as_deref()
    }

    /// Why an ask of the gateway fails at once now, if it does (the way's state's words).
    pub(super) fn refused_now(&self) -> Option<String> {
        let now = self.now();
        matches!(self.way.admit(now), Admit::Fail).then(|| self.way.health(now).failure().detail)
    }

    /// Whether the relay's socket opens now for a connection of the phone's own, or the connection is held
    /// ([`Way::relay_wanted`]).
    pub(super) fn relay_wanted(&mut self) -> RelayPlace {
        let now = self.now();
        self.way.relay_wanted(now)
    }

    /// Whether the connections held for a place on the relay go on waiting ([`Way::relay_place`]).
    pub(super) fn relay_place(&self) -> RelayPlace {
        self.way.relay_place(self.now())
    }

    /// The relay's socket is open, or its connections failed ([`Way::relay_settled`]).
    pub(super) fn relay_settled(&mut self) {
        self.way.relay_settled();
    }

    /// The page told what changed; whether the timer must run (a state shown, or a probe ahead).
    fn tell(&mut self) -> bool {
        let health = self.way.health(self.now());
        let now: Told = (health, self.internet_off.clone(), self.relay_off.clone());
        if now != self.told {
            post_on(
                &self.port,
                &Event::Gateway {
                    health: now.0.clone(),
                    internet_off: now.1.clone(),
                    relay_off: now.2.clone(),
                },
                None,
            );
            self.told = now;
        }
        self.told.0 != Health::Working
    }
}

/// The page's way named at `hello`: its gateway asked at once, the start not held ([`Gateway`]).
pub(super) fn start(g: &Shared, url: &str) {
    let go = {
        let mut gb = g.borrow_mut();
        gb.url = url.to_owned();
        gb.way.probe_now()
    };
    if go {
        spawn_probe(g);
    }
}

/// The page went offline or online again, or was shown again ([`ngfxe_app_proto::protocol::Command::Online`]).
pub(super) fn online(g: &Shared, online: bool) {
    let mut gb = g.borrow_mut();
    if gb.url.is_empty() {
        return;
    }
    let now = gb.now();
    gb.way.set_online(now, online);
    drop(gb);
    settle(g);
}

/// The gateway would not open a socket of the relay (the browser hides why): a probe says why, unless one is out, and
/// whether every place is taken ([`Way::relay_refused`]).
pub(super) fn ask_why(g: &Shared) {
    let go = {
        let mut gb = g.borrow_mut();
        let now = gb.now();
        gb.way.relay_refused(now);
        !gb.url.is_empty() && gb.way.probe_now()
    };
    if go {
        spawn_probe(g);
    }
}

/// The page told; the timer started if it must run.
fn settle(g: &Shared) {
    let start = {
        let mut gb = g.borrow_mut();
        let run = gb.tell();
        let start = run && !gb.ticking;
        gb.ticking |= start;
        start
    };
    if start {
        let g = Rc::clone(g);
        wasm_bindgen_futures::spawn_local(async move { tick(&g).await });
    }
}

/// The timer: probes when they are due, the page told each change (a wait's seconds), until nothing is shown.
async fn tick(g: &Shared) {
    loop {
        sleep_ms(250).await;
        let (probe, run) = {
            let mut gb = g.borrow_mut();
            let now = gb.now();
            let probe = gb.way.probe_due(now) || gb.way.relay_due(now);
            let run = gb.tell();
            if !run && !probe {
                gb.ticking = false;
            }
            (probe, run || probe)
        };
        if probe {
            spawn_probe(g);
        }
        if !run {
            return;
        }
    }
}

fn spawn_probe(g: &Shared) {
    let g = Rc::clone(g);
    wasm_bindgen_futures::spawn_local(async move { probe(&g).await });
}

/// The question: whether the gateway answers, whether it fetches, whether it carries a phone's own connections.
async fn probe(g: &Shared) {
    let url = g.borrow().url.clone();
    let init = RequestInit::new();
    init.set_method("GET");
    let (tried, got) = attempt(&url, &init, PROBE_DEADLINE_MS).await;
    {
        let mut gb = g.borrow_mut();
        let mut relay_full = None;
        if let (Tried::Answered, Some(got)) = (&tried, &got) {
            match serde_json::from_slice::<GatewayStatus>(&got.body) {
                Ok(s) if s.proxy => {
                    relay_full = Some(s.relay_full);
                    gb.internet_off = None;
                    gb.relay_off = (!(s.relay.contains(&gateway::RELAY_WIRE) && relay_socket(&url).is_some()))
                        .then(|| NO_RELAY_GATEWAY.to_owned());
                }
                _ => gb.internet_off = Some(NO_ANSWER.to_owned()),
            }
        }
        let now = gb.now();
        gb.way.record(now, &tried, jitter());
        gb.way.relay_said(now, relay_full);
    }
    settle(g);
}

/// `r` fetched through the gateway: its answer, or the reason there is none as a failure (which the phone's own gateway
/// reports to the phone).
pub(super) async fn fetch(g: &Shared, r: &NetRequest) -> NetAnswer {
    let failed = |f: NetFailed| NetAnswer {
        id: r.id,
        outcome: f.into(),
    };
    let (url, t0) = {
        let gb = g.borrow();
        if let Some(why) = &gb.internet_off {
            return failed(NetFailed::new(NetFailure::Off, why.clone()));
        }
        (gb.url.clone(), gb.now())
    };
    let Ok(body) = ngfxe_emu_proto::encode_value(r) else {
        return failed(NetFailed::new(NetFailure::Other, "the request did not encode"));
    };
    // a lane, or a place in the queue
    let mut queued = false;
    loop {
        let place = g.borrow_mut().lanes.enter(queued);
        match place {
            Place::Go => break,
            Place::Full => return failed(NetFailed::new(NetFailure::Busy, QUEUE_FULL)),
            Place::Queued => {
                queued = true;
                let waited = g.borrow().now().saturating_sub(t0);
                if waited + u64::from(FETCH_DEADLINE_MS) / 3 > BUDGET_MS {
                    g.borrow_mut().lanes.leave();
                    return failed(NetFailed::new(NetFailure::Busy, QUEUE_FULL));
                }
                sleep_ms(50).await;
            }
        }
    }
    let a = tries(g, r, &url, &body, t0).await;
    g.borrow_mut().lanes.done();
    a.unwrap_or_else(failed)
}

/// A request's tries, in a lane: its answer, or its failure and words.
async fn tries(g: &Shared, r: &NetRequest, url: &str, body: &[u8], t0: u64) -> Result<NetAnswer, NetFailed> {
    let idempotent = idempotent(&r.ask);
    let mut retries = 0;
    loop {
        let (now, admit) = {
            let gb = g.borrow();
            let now = gb.now();
            (now, gb.way.admit(now))
        };
        match admit {
            Admit::Send => {}
            Admit::Wait(at) => {
                // held for the probe, or the gateway's wait — inside the phone's own
                if at.saturating_sub(t0) + u64::from(FETCH_DEADLINE_MS) / 3 > BUDGET_MS {
                    return Err(g.borrow().way.health(now).failure());
                }
                sleep_ms(at.saturating_sub(now).clamp(1, 10_000) as i32).await;
                continue;
            }
            Admit::Fail => return Err(g.borrow().way.health(now).failure()),
        }
        let init = RequestInit::new();
        init.set_method("POST");
        // the relay takes only this type: no form, no `no-cors` fetch of another site's page can send it
        let headers = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&headers, &"Content-Type".into(), &"application/octet-stream".into());
        init.set_headers(&headers);
        init.set_body(&JsValue::from(Uint8Array::from(body)));
        let (tried, got) = attempt(url, &init, FETCH_DEADLINE_MS).await;
        let elapsed = {
            let mut gb = g.borrow_mut();
            let now = gb.now();
            gb.way.record(now, &tried, jitter());
            now.saturating_sub(t0)
        };
        settle(g);
        if let (Tried::Answered, Some(got)) = (&tried, got) {
            return match ngfxe_emu_proto::decode_value::<NetAnswer>(&got.body) {
                Ok(mut a) => {
                    a.id = r.id;
                    Ok(a)
                }
                Err(_) => Err(NetFailed::new(NetFailure::Other, "the relay's answer did not decode")),
            };
        }
        match retry_delay(idempotent, retries, &tried, elapsed, jitter()) {
            Some(wait) => {
                retries += 1;
                sleep_ms(wait.max(1) as i32).await;
            }
            None => return Err(tried.failure()),
        }
    }
}
