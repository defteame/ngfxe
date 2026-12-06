// SPDX-License-Identifier: MPL-2.0

//! The app's opt-in counts (`POST /api/counts/v1`). A page whose user opted in sends, every five minutes and when it is
//! hidden, what its phones did, anonymously: a JSON object of at most [`COUNTS_MAX`] octets, every key from a fixed list
//! ([`parse`]), as `text/plain` (no preflight, so a page's keepalive send works) or `application/json`, through the
//! gate and from the app's origin. Each report is added to the metrics' `ngfxe_app_*` counters ([`crate::metrics`]) and
//! nowhere else: no line is logged, and nothing of the client is kept but its rate's bucket in memory
//! ([`crate::intake::Rate`]: [`BURST`] reports, then one each [`REFILL_S`]). Answers: `204`, `400` with the reason,
//! `413`, `429` with `Retry-After` (the app drops the report).
//!
//! ```json
//! {"wire": 1, "period_s": 300, "speed": {"lt25": 0, "25to50": 1, "50to75": 2, "75to97": 5, "realtime": 292},
//!  "failures": {"panic": 0, "core_died": 0, "load_error": 1, "phone_failed": 0},
//!  "phones": {"<a model's id>": 1}, "dsp": {"hle": 1, "lle": 0}}
//! ```

use std::collections::BTreeMap;

use crate::Gateway;
use crate::gateway::{Checked, Unread};
use crate::http::{Head, Response};
use crate::intake::{self, Route};
use crate::limits::{Key, RefusalKind};
use crate::metrics::Metric;

/// A report's octets at most.
pub(crate) const COUNTS_MAX: usize = 2048;

/// The wire this gateway reads.
pub(crate) const COUNTS_WIRE: u64 = 1;

/// A report's period at most, seconds (a day).
pub(crate) const PERIOD_MAX_S: u64 = 86_400;

/// A count at most (a day's samples, a second each).
pub(crate) const VALUE_MAX: u64 = 86_400;

/// The speed buckets: below 25 % of real time, 25 to 50, 50 to 75, 75 to 97, real time.
pub(crate) const SPEED: [&str; 5] = ["lt25", "25to50", "50to75", "75to97", "realtime"];

/// The failures' kinds.
pub(crate) const FAILURES: [&str; 4] = ["panic", "core_died", "load_error", "phone_failed"];

/// The DSP's modes.
pub(crate) const DSP: [&str; 2] = ["hle", "lle"];

/// A model's count under this name when the deployment does not list it (`NGFXE_GW_COUNT_MODELS`).
pub(crate) const OTHER: &str = "other";

/// A client's reports at once \[S\] …
pub(crate) const BURST: f64 = 3.0;

/// … then one each this many seconds \[S\]: twelve an hour, enough for the five-minute batches and a few sends on hiding.
pub(crate) const REFILL_S: u64 = 300;

/// The clients whose buckets are kept at most \[S\].
pub(crate) const CLIENTS_MAX: usize = 65_536;

/// A report, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    /// The seconds it covers.
    pub period_s: u64,
    /// Each key and its count, by family (`speed`, `failures`, `phones`, `dsp`).
    pub counts: Vec<(&'static str, String, u64)>,
}

/// The family named `name`: its name, its keys, and what an unknown key is (an error, or counted under [`OTHER`]); none
/// when `name` names no family.
fn family<'a>(name: &str, models: &'a [String]) -> Option<(&'static str, Vec<&'a str>, bool)> {
    let fixed = |k: &[&'static str]| k.to_vec();
    match name {
        "speed" => Some(("speed", fixed(&SPEED), false)),
        "failures" => Some(("failures", fixed(&FAILURES), false)),
        "dsp" => Some(("dsp", fixed(&DSP), false)),
        "phones" => Some(("phones", models.iter().map(String::as_str).collect(), true)),
        _ => None,
    }
}

/// Reads a report's body; `models` are the deployment's listed models (`NGFXE_GW_COUNT_MODELS`).
///
/// # Errors
///
/// Not a report: its words, for the `400`.
pub(crate) fn parse(body: &[u8], models: &[String]) -> Result<Report, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|_| String::from("not JSON"))?;
    let o = v.as_object().ok_or("not an object")?;
    if o.get("wire").and_then(serde_json::Value::as_u64) != Some(COUNTS_WIRE) {
        return Err(format!("wire: {COUNTS_WIRE}"));
    }
    let period_s = o
        .get("period_s")
        .and_then(serde_json::Value::as_u64)
        .filter(|p| (1..=PERIOD_MAX_S).contains(p))
        .ok_or_else(|| format!("period_s: 1 to {PERIOD_MAX_S}"))?;
    let mut counts = Vec::new();
    for (k, v) in o {
        if matches!(k.as_str(), "wire" | "period_s") {
            continue;
        }
        let (fam, keys, other_ok) = family(k, models).ok_or_else(|| format!("{k}: not a key"))?;
        let m = v.as_object().ok_or_else(|| format!("{fam}: an object"))?;
        let mut sum: BTreeMap<String, u64> = BTreeMap::new();
        for (key, n) in m {
            let n = n
                .as_u64()
                .filter(|n| *n <= VALUE_MAX)
                .ok_or_else(|| format!("{fam}.{key}: 0 to {VALUE_MAX}"))?;
            let name = if keys.contains(&key.as_str()) {
                key.clone()
            } else if other_ok && key.len() <= 32 {
                String::from(OTHER)
            } else {
                return Err(format!("{fam}.{key}: not a key"));
            };
            *sum.entry(name).or_insert(0) += n;
        }
        counts.extend(sum.into_iter().map(|(k, n)| (fam, k, n)));
    }
    Ok(Report { period_s, counts })
}

/// A count report past the checks: whether its answer carries CORS.
#[derive(Debug)]
pub(crate) struct Counted {
    cors: bool,
}

/// The words of a report past [`COUNTS_MAX`] octets (`413`).
fn too_large() -> String {
    intake::too_large(ROUTE.noun, ROUTE.max)
}

/// A report's route for the checks before its body ([`crate::intake`]).
const ROUTE: Route = Route {
    metric: Metric::AppReports,
    refusal: RefusalKind::CountsRate,
    noun: "counts",
    max: COUNTS_MAX,
};

/// A report's checks after the gate: its type, its size, the client's bucket.
pub(crate) fn check(gw: &Gateway, head: &Head, client: &Key, cors: bool) -> Checked {
    match intake::check(gw, &ROUTE, gw.counts(), head, client, cors) {
        Ok(()) => Checked::Counts(Counted { cors }),
        Err(answer) => Checked::Answer(answer),
    }
}

/// A report, its body read: added to the metrics (`204`), or why not (`400`). Nothing is logged.
#[must_use]
pub(crate) fn report(gw: &Gateway, c: Counted, body: &[u8]) -> Response {
    let metrics = gw.metrics();
    match parse(body, &gw.config().count_models) {
        Ok(r) => {
            metrics.inc(Metric::AppReports, &[("outcome", "ok")]);
            metrics.add(Metric::AppSeconds, &[], r.period_s as f64);
            for (family, key, n) in &r.counts {
                let (name, label) = match *family {
                    "speed" => (Metric::AppSpeed, "bucket"),
                    "failures" => (Metric::AppFailures, "kind"),
                    "phones" => (Metric::AppPhones, "model"),
                    _ => (Metric::AppDsp, "mode"),
                };
                metrics.add(name, &[(label, key)], *n as f64);
            }
            let mut a = Response::new(204, "text/plain; charset=utf-8", Vec::new());
            a.headers.clear();
            gw.finish(a, c.cors)
        }
        Err(why) => {
            metrics.inc(Metric::AppReports, &[("outcome", "bad")]);
            gw.finish(Response::plain(400, &format!("not a count report: {why}")), c.cors)
        }
    }
}

/// A report whose body did not read (`why`).
#[must_use]
pub(crate) fn unread(gw: &Gateway, c: Counted, why: Unread) -> Response {
    gw.metrics().inc(Metric::AppReports, &[("outcome", "bad")]);
    gw.unread_answer(why, too_large, c.cors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_read_its_keys_fixed() {
        let models = vec![String::from("m1"), String::from("m2")];
        let r = parse(
            br#"{"wire":1,"period_s":300,"speed":{"lt25":1,"realtime":299},"failures":{"panic":0},
                "phones":{"m1":2,"unknown":1,"elsewhere":1},"dsp":{"lle":2}}"#,
            &models,
        )
        .unwrap();
        assert_eq!(r.period_s, 300);
        assert!(r.counts.contains(&("speed", String::from("realtime"), 299)));
        assert!(r.counts.contains(&("phones", String::from("m1"), 2)));
        assert!(r.counts.contains(&("phones", String::from(OTHER), 2)), "{:?}", r.counts);
        assert!(r.counts.contains(&("dsp", String::from("lle"), 2)));
        for bad in [
            &br#"{"wire":2,"period_s":300}"#[..],
            br#"{"wire":1}"#,
            br#"{"wire":1,"period_s":0}"#,
            br#"{"wire":1,"period_s":300,"id":"abc"}"#,
            br#"{"wire":1,"period_s":300,"speed":{"fast":1}}"#,
            br#"{"wire":1,"period_s":300,"speed":{"lt25":-1}}"#,
            br#"{"wire":1,"period_s":300,"dsp":{"lle":100000}}"#,
            br#"{"wire":1,"period_s":300,"failures":[1]}"#,
            br#"[1]"#,
            b"not json",
        ] {
            assert!(parse(bad, &models).is_err(), "{}", String::from_utf8_lossy(bad));
        }
        // the words the 400 says
        let why = |b: &[u8]| parse(b, &models).unwrap_err();
        assert_eq!(why(br#"{"wire":1,"period_s":300,"id":"abc"}"#), "id: not a key");
        assert_eq!(
            why(br#"{"wire":1,"period_s":300,"speed":{"fast":1}}"#),
            "speed.fast: not a key"
        );
        assert_eq!(
            why(br#"{"wire":1,"period_s":300,"failures":[1]}"#),
            "failures: an object"
        );
    }
}
