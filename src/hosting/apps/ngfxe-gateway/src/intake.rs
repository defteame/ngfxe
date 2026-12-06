// SPDX-License-Identifier: MPL-2.0

//! The checks on the app's opt-in posts (the counts, [`crate::counts`]; a development build's diagnostics,
//! [`crate::diag`]) before a body is read: the type (`415`), the size (`413`), the client's bucket ([`Rate`]: a burst,
//! then one each refill; `429` with `Retry-After`).

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use crate::Gateway;
use crate::http::{Head, Response};
use crate::limits::{Key, RefusalKind};
use crate::metrics::Metric;

/// A route's settings: its metric (outcome `bad` or `refused`), its rate's refusal, its words' noun, its body's most
/// octets.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Route {
    pub metric: Metric,
    pub refusal: RefusalKind,
    pub noun: &'static str,
    pub max: usize,
}

/// The words of a body past `max` octets (`413`).
pub(crate) fn too_large(noun: &str, max: usize) -> String {
    format!("the {noun} are at most {max} octets")
}

/// The clients' buckets, in memory alone: `burst` posts at once, then one each `refill_s` seconds; at most
/// `clients_max` clients kept.
#[derive(Debug)]
pub(crate) struct Rate {
    burst: f64,
    refill_s: u64,
    clients_max: usize,
    t: Mutex<BTreeMap<String, (f64, u64)>>,
}

impl Rate {
    /// Empty buckets.
    #[must_use]
    pub(crate) fn new(burst: f64, refill_s: u64, clients_max: usize) -> Rate {
        Rate {
            burst,
            refill_s,
            clients_max,
            t: Mutex::new(BTreeMap::new()),
        }
    }

    /// A post of the client whose key is `client` at `now` (ms): admitted, or the seconds to wait.
    ///
    /// # Errors
    ///
    /// Past its bucket: the seconds until one more is admitted.
    pub(crate) fn admit(&self, client: &str, now: u64) -> Result<(), u64> {
        let mut t = self.t.lock().unwrap_or_else(PoisonError::into_inner);
        let refill_ms = self.refill_s * 1000;
        if t.len() >= self.clients_max && !t.contains_key(client) {
            // forget the buckets refilled whole first (they are back to the burst anyway), then the rest if still full
            let whole = self.burst * refill_ms as f64;
            t.retain(|_, (_, at)| (now.saturating_sub(*at) as f64) < whole);
            if t.len() >= self.clients_max {
                t.clear();
            }
        }
        let (tokens, at) = t.entry(client.to_owned()).or_insert((self.burst, now));
        let refilled = now.saturating_sub(*at) as f64 / refill_ms as f64;
        *tokens = (*tokens + refilled).min(self.burst);
        *at = now;
        if *tokens >= 1.0 {
            *tokens -= 1.0;
            Ok(())
        } else {
            let wait = ((1.0 - *tokens) * self.refill_s as f64).ceil() as u64;
            Err(wait.max(1))
        }
    }
}

/// A post's checks after the gate: its type, its size, the client's bucket in `rate`; returns the refusal's finished
/// answer.
pub(crate) fn check(
    gw: &Gateway,
    route: &Route,
    rate: &Rate,
    head: &Head,
    client: &Key,
    cors: bool,
) -> Result<(), Response> {
    let ct = head.media_type().to_ascii_lowercase();
    if ct != "text/plain" && ct != "application/json" {
        gw.refusal(RefusalKind::Type);
        gw.metrics().inc(route.metric, &[("outcome", "bad")]);
        let words = format!("the {} are sent as text/plain or application/json", route.noun);
        return Err(gw.finish(Response::plain(415, &words), cors));
    }
    if head.length().is_some_and(|n| n > route.max) {
        gw.refusal(RefusalKind::Size);
        gw.metrics().inc(route.metric, &[("outcome", "bad")]);
        let words = too_large(route.noun, route.max);
        return Err(gw.finish(Response::plain(413, &words), cors));
    }
    rate.admit(&client.client, gw.clock().now_ms()).map_err(|wait| {
        gw.refusal(route.refusal);
        gw.metrics().inc(route.metric, &[("outcome", "refused")]);
        let words = format!("Busy: the {} wait; try again in {wait} s", route.noun);
        gw.finish(Response::plain(429, &words).with("Retry-After", wait.to_string()), cors)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The counts' bucket: three reports, then one each five minutes.
    #[test]
    fn a_counts_client_has_its_burst_then_one_each_five_minutes() {
        let r = Rate::new(
            crate::counts::BURST,
            crate::counts::REFILL_S,
            crate::counts::CLIENTS_MAX,
        );
        let t = 1_000_000;
        for _ in 0..3 {
            assert_eq!(r.admit("a", t), Ok(()));
        }
        assert_eq!(r.admit("a", t), Err(300));
        assert_eq!(r.admit("b", t), Ok(()), "another client");
        assert_eq!(r.admit("a", t + 150_000), Err(150));
        assert_eq!(r.admit("a", t + 300_000), Ok(()));
    }

    /// The diagnostics' bucket: twenty batches, then one each three seconds.
    #[test]
    fn a_diag_client_has_its_burst_then_one_each_few_seconds() {
        let r = Rate::new(crate::diag::BURST, crate::diag::REFILL_S, crate::diag::CLIENTS_MAX);
        let t = 1_000_000;
        for _ in 0..20 {
            assert_eq!(r.admit("a", t), Ok(()));
        }
        assert_eq!(r.admit("a", t), Err(3));
        assert_eq!(r.admit("b", t), Ok(()), "another client");
        assert_eq!(r.admit("a", t + 3_000), Ok(()));
    }

    /// A full table forgets the buckets refilled whole first; if none is, it forgets them all; a new client is always
    /// admitted.
    #[test]
    fn a_full_table_forgets_its_whole_buckets_first() {
        let r = Rate::new(3.0, 300, 2);
        let t = 1_000_000;
        assert_eq!(r.admit("a", t), Ok(()));
        for _ in 0..3 {
            assert_eq!(r.admit("b", t + 900_000), Ok(()));
        }
        // a's bucket is whole again (900 s), b's is empty: a is forgotten, b kept
        assert_eq!(r.admit("c", t + 900_000), Ok(()));
        assert_eq!(r.admit("b", t + 900_000), Err(300), "kept, empty");
        // none whole: all forgotten
        assert_eq!(r.admit("d", t + 900_001), Ok(()));
        assert_eq!(r.admit("b", t + 900_001), Ok(()), "forgotten, back to its burst");
    }
}
