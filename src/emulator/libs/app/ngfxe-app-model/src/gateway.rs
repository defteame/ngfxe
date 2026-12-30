// SPDX-License-Identifier: MPL-2.0

//! The site's gateway as the web core asks it: its refusals in the page's words ([`refusal`], [`NO_CODE`] …), what
//! `GET` on its URL answers ([`GatewayStatus`]), and the relay WebSocket beside it for a phone's own connections
//! ([`relay_socket`], when the status names one; else the capability is unavailable: [`NO_RELAY_GATEWAY`] …).
//! [`health`] keeps the app graceful when the gateway is not. A page shows the core's text as given.

use serde::{Deserialize, Serialize};

use ngfxe_emu_proto::gateway;
use ngfxe_emu_proto::payload::{NetFailed, NetFailure};

pub mod health;

/// Why a hosted page cannot ask its relay: the page holds no access code.
pub const NO_CODE: &str = "ngfxe's gateway needs this site's access code: open the access link again";

/// The relay refused the access code the page holds: an old one (a `403`).
pub const OLD_CODE: &str = "ngfxe's gateway refused this site's access code: open the new access link";

/// The relay did not answer: down, or the edge blocked a request without a good code; a page cannot tell which.
pub const NO_ANSWER: &str = "ngfxe's gateway did not answer: if your access link changed, open the new one";

/// The relay no longer speaks this page's wire version (a `404` on the version's path): the page is older than the
/// relay.
pub const RELOAD: &str = "This page is out of date for ngfxe's gateway: reload it";

/// The relay did not answer within its deadline (`crate::gateway::health::FETCH_DEADLINE_MS`).
pub const TIMED_OUT: &str = "ngfxe's gateway did not answer in time";

/// A request failed at once while this computer is offline.
pub const OFFLINE: &str = "Offline: no internet";

/// A request failed at once while ngfxe's relay does not answer (`crate::gateway::health`'s breaker open).
pub const NOT_ANSWERING: &str = "ngfxe's gateway is not answering: the phone has no internet until it does";

/// The relay's pages for today used up (its `429` that says *Busy until 00:00 UTC*).
pub const USED_UP: &str = "ngfxe's gateway's daily limit is reached, until 00:00 UTC";

/// The page's requests waiting for the relay are as many as it keeps (`crate::gateway::health::QUEUE`).
pub const QUEUE_FULL: &str = "Too many requests from this page are waiting for ngfxe's gateway: try again in a moment";

/// The relay busy for `seconds` more.
#[must_use]
pub fn busy(seconds: Option<u64>) -> String {
    match seconds {
        Some(s) => format!("ngfxe's gateway is busy: try again in {s} s"),
        None => String::from("ngfxe's gateway is busy: try again later"),
    }
}

/// A relay's answer that is not a page (its HTTP `status`; `retry`, its `Retry-After` in seconds): the failure the
/// gateway's page reports to the phone, and the text the page shows.
#[must_use]
pub fn refusal(status: u16, retry: Option<u64>, said: &str) -> NetFailed {
    match status {
        403 => NetFailed::new(NetFailure::Off, OLD_CODE),
        404 => NetFailed::new(NetFailure::Off, RELOAD),
        429 if health::day(said) => NetFailed::new(NetFailure::Busy, USED_UP),
        // a rate or its fetches in flight; its connections full
        429 | 503 => NetFailed::new(NetFailure::Busy, busy(retry)),
        _ => {
            let said = said.trim();
            let said: String = said.chars().take(200).collect();
            NetFailed::new(NetFailure::Off, format!("ngfxe's gateway answered {status}: {said}"))
        }
    }
}

/// What `GET` on a relay's URL answers, as JSON (the gateway's `/api/internet/v1`); `POST` there takes a request's
/// canonical bytes (`ngfxe-emu-proto`'s `encode_value` of a `NetRequest`) and answers its `NetAnswer`'s.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayStatus {
    /// The relay fetches for the phones.
    pub proxy: bool,
    /// The wire versions of its WebSocket for a phone's own connections, if it has one (`"relay": [1]`); empty: none.
    #[serde(default)]
    pub relay: Vec<u16>,
    /// That WebSocket has no place for this page now (a gateway older than the question never says so).
    #[serde(default)]
    pub relay_full: bool,
}

/// The relay WebSocket's URL beside a gateway's internet route (`https://gw.ngfxe.com/api/internet/v1` →
/// `wss://gw.ngfxe.com/api/relay/v1`; a local `http://` route gives `ws://`), or none for a URL that is not a gateway's
/// (the routes of the wire versions this build speaks, `ngfxe_emu_proto::gateway`'s).
#[must_use]
pub fn relay_socket(internet: &str) -> Option<String> {
    let base = internet.strip_suffix(gateway::INTERNET_PATH)?;
    let ws = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else {
        format!("ws://{}", base.strip_prefix("http://")?)
    };
    (!ws.ends_with("://")).then(|| format!("{ws}{}", gateway::RELAY_PATH))
}

/// Why the browser carries no connection of the phone's own: the site's gateway has no relay for them (its
/// `NGFXE_GW_RELAY` off).
pub const NO_RELAY_GATEWAY: &str = "No direct connections on this site";

/// The relay's socket closed under a phone's open connections (the gateway gone, or the page's network), or never
/// opened.
pub const RELAY_GONE: &str = "ngfxe's gateway closed the phone's own connections: a new one opens them again";

/// No place came free on the relay for a connection of the phone's own (`crate::gateway::health::PLACE_WAIT_MS`).
pub const RELAY_FULL: &str =
    "ngfxe's gateway carries as many phones' own connections as it may: none came free in time";

/// A connection of the phone's own asked while the relay's socket waits to open again after a close (`seconds` more).
#[must_use]
pub fn relay_reopens(seconds: u64) -> String {
    format!("ngfxe's gateway closed the phone's own connections: it is asked again in {seconds} s")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each of the relay's refusals in the page's words.
    #[test]
    fn the_relays_refusals_are_worded() {
        assert_eq!(refusal(403, None, "x"), NetFailed::new(NetFailure::Off, OLD_CODE));
        assert_eq!(refusal(404, None, ""), NetFailed::new(NetFailure::Off, RELOAD));
        let NetFailed { why, detail: words } = refusal(429, Some(2), "Busy");
        assert_eq!(
            (why, words.as_str()),
            (NetFailure::Busy, "ngfxe's gateway is busy: try again in 2 s")
        );
        assert_eq!(
            refusal(503, Some(1), "the gateway is busy\n"),
            NetFailed::new(NetFailure::Busy, busy(Some(1)))
        );
        assert_eq!(
            refusal(
                429,
                Some(9_000),
                "Busy until 00:00 UTC: the gateway's pages for today are used up"
            ),
            NetFailed::new(NetFailure::Busy, USED_UP)
        );
        let NetFailed { why, detail: words } = refusal(
            415,
            None,
            "a request to the gateway is sent as application/octet-stream\n",
        );
        assert_eq!(why, NetFailure::Off);
        assert!(words.ends_with("octet-stream"), "{words}");
        for w in [
            NO_CODE,
            OLD_CODE,
            NO_ANSWER,
            RELOAD,
            NO_RELAY_GATEWAY,
            TIMED_OUT,
            OFFLINE,
            NOT_ANSWERING,
            USED_UP,
            QUEUE_FULL,
            RELAY_GONE,
            RELAY_FULL,
        ] {
            assert!(!w.contains("  ") && !w.ends_with('.'), "{w}");
        }
        assert!(NO_CODE.contains("access link") && OLD_CODE.contains("new access link"));
        // a person reads the relay as ngfxe's gateway
        for w in [
            NO_CODE,
            OLD_CODE,
            NO_ANSWER,
            TIMED_OUT,
            NOT_ANSWERING,
            USED_UP,
            QUEUE_FULL,
            RELAY_GONE,
            RELAY_FULL,
        ] {
            assert!(w.contains("ngfxe's gateway") && !w.contains("relay"), "{w}");
        }
        assert!(!busy(None).contains("relay") && !relay_reopens(3).contains("relay"));
    }

    /// The relay WebSocket beside the internet route, and the status that names it.
    #[test]
    fn the_relays_socket_is_beside_its_internet_route() {
        assert_eq!(
            relay_socket("https://gw.ngfxe.com/api/internet/v1").as_deref(),
            Some("wss://gw.ngfxe.com/api/relay/v1")
        );
        assert_eq!(
            relay_socket("http://127.0.0.1:8434/api/internet/v1").as_deref(),
            Some("ws://127.0.0.1:8434/api/relay/v1")
        );
        for not in [
            "https://gw.ngfxe.com/api/internet/v2",
            "ftp://gw/api/internet/v1",
            "https:///api/internet/v1",
            "/api/internet/v1",
        ] {
            assert_eq!(relay_socket(not), None, "{not}");
        }
        let s: GatewayStatus = serde_json::from_str(r#"{"proxy":true,"wire":[1],"relay":[1]}"#).unwrap();
        assert_eq!((s.relay.as_slice(), s.relay_full), (&[gateway::RELAY_WIRE][..], false));
        let s: GatewayStatus = serde_json::from_str(r#"{"proxy":true,"relay":[1],"relay_full":true}"#).unwrap();
        assert!(s.relay_full);
        let s: GatewayStatus = serde_json::from_str(r#"{"proxy":true,"wire":[1]}"#).unwrap();
        assert!(s.relay.is_empty(), "a gateway without the relay names none");
    }
}
