// SPDX-License-Identifier: MPL-2.0

//! A development build's diagnostics (`POST /api/diag/v1`, with `NGFXE_GW_DIAG=on`, which a prod gateway refuses at
//! start). A development build's page (its `diag/` collector ships only in the development shape) sends what its
//! session does (its start, a beat every ten seconds or so, its errors, its phone's starts and stops, its sizes, its
//! sounds, a session that ended without the page's goodbye) as one batch of events in a JSON object of at most
//! [`DIAG_MAX`] octets, through the gate and from the app's origin, as `text/plain` (no preflight, so a hidden page's
//! beacon works) or `application/json`.
//!
//! Each event is read against a fixed list ([`KINDS`], [`BEAT`], [`EST`]): an unknown kind or field, a field of the
//! wrong type or past its bounds is dropped; a text is cut to its length and any IPv4 address in it masked. Each event
//! kept is one line in the log, its time and then a JSON object (`"event":"diag"`): the time, the environment, its
//! kind, its session (a random id the page made for one load), the batch's number, then its fields. Never the
//! client's address or hash: the session is the page's own, and nothing ties it to the client. The cluster's collector
//! ships dev's log lines whole for review. A client's batches are bounded by [`crate::intake::Rate`]: [`BURST`], then
//! one each [`REFILL_S`]. Answers: `204`, `400` with the reason, `413`, `429` with `Retry-After` (the page drops the
//! batch and waits that long).
//!
//! ```json
//! {"wire": 1, "session": "3f2a9c1b0d4e5f67", "seq": 4, "events": [
//!   {"kind": "beat", "t": 40012, "speed_pct": 99, "guest_ms": 38120, "fps": 59.8, "wasm_mb": 182.0,
//!    "est": {"layer_mb": 96.4, "decoded_mb": 4.1, "canvas_mb": 1.0}}]}
//! ```

use serde_json::{Map, Value};

use crate::Gateway;
use crate::gateway::{Checked, Unread};
use crate::http::{Head, Response};
use crate::intake::{self, Route};
use crate::limits::{Key, RefusalKind};
use crate::metrics::Metric;

/// A batch's octets at most.
pub const DIAG_MAX: usize = 8192;

/// The wire this gateway reads.
pub(crate) const DIAG_WIRE: u64 = 1;

/// A batch's events at most.
pub(crate) const EVENTS_MAX: usize = 32;

/// A batch's number at most.
pub(crate) const SEQ_MAX: u64 = 1_000_000_000;

/// A session's ids: 16 lower-case hexadecimal digits.
pub(crate) const SESSION_LEN: usize = 16;

/// A client's batches at once \[S\] …
pub(crate) const BURST: f64 = 20.0;

/// … then one each this many seconds \[S\]: a beat each ten seconds and the events between, with room.
pub(crate) const REFILL_S: u64 = 3;

/// The clients whose buckets are kept at most \[S\].
pub(crate) const CLIENTS_MAX: usize = 16_384;

/// What a field holds, and its bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Field {
    /// A text, cut to this many characters, an IPv4 address in it masked.
    Text(usize),
    /// A whole number from 0 to this.
    Whole(u64),
    /// A number from the first to the second.
    Number(f64, f64),
    /// `true` or `false`.
    Bool,
    /// Two whole numbers from 0 to this (a size).
    Pair(u64),
    /// An object of these fields (each read as above; one level).
    Object(&'static [(&'static str, Field)]),
}

/// A page's own estimates beside the browser's (`est`), MB: the decoded pictures it shows, its canvases' backing, and
/// the layers its own rules make (its root, a will-change, a running transform, the floor beneath its light). The
/// browser may promote more layers by overlap at large sizes.
pub(crate) const EST: &[(&str, Field)] = &[
    ("decoded_mb", Field::Number(0.0, 65_536.0)),
    ("canvas_mb", Field::Number(0.0, 65_536.0)),
    ("layer_mb", Field::Number(0.0, 65_536.0)),
    ("layers", Field::Whole(100_000)),
];

/// A beat's fields (its own, and the last beat an `unclean` carries).
pub(crate) const BEAT: &[(&str, Field)] = &[
    ("t", Field::Whole(10_000_000_000)),
    ("phone", Field::Text(16)),
    ("speed_pct", Field::Whole(100_000)),
    ("guest_ms", Field::Whole(10_000_000_000_000)),
    ("frames_ms", Field::Whole(600_000)),
    ("fps", Field::Number(0.0, 1000.0)),
    ("frame_p95_ms", Field::Number(0.0, 600_000.0)),
    ("frames_over_50", Field::Whole(1_000_000)),
    ("long_tasks", Field::Whole(1_000_000)),
    ("long_task_ms", Field::Whole(10_000_000)),
    ("js_heap_mb", Field::Number(0.0, 65_536.0)),
    ("wasm_mb", Field::Number(0.0, 65_536.0)),
    ("wasm_table", Field::Whole(100_000_000)),
    ("xlat_compile_ms", Field::Number(0.0, 100_000_000.0)),
    ("stage", Field::Pair(100_000)),
    ("scale", Field::Whole(64)),
    ("fit", Field::Whole(64)),
    ("dpr", Field::Number(0.0, 16.0)),
    ("lights_lit", Field::Whole(1000)),
    ("visible", Field::Bool),
    ("audio", Field::Text(16)),
    ("cost_us", Field::Number(0.0, 10_000_000.0)),
    ("est", Field::Object(EST)),
];

/// Each kind and its fields (the `t` of each: ms since the page loaded).
pub(crate) const KINDS: &[(&str, &[(&str, Field)])] = &[
    (
        "start",
        &[
            ("t", Field::Whole(10_000_000_000)),
            ("ua", Field::Text(256)),
            ("platform", Field::Text(32)),
            ("screen", Field::Pair(100_000)),
            ("dpr", Field::Number(0.0, 16.0)),
            ("device_memory", Field::Number(0.0, 1024.0)),
            ("cores", Field::Whole(1024)),
            ("version", Field::Text(40)),
            ("commit", Field::Text(40)),
            ("model", Field::Text(64)),
            ("skin", Field::Text(64)),
            ("dsp", Field::Text(8)),
            ("theme", Field::Text(32)),
            ("mode", Field::Text(8)),
            ("stage_look", Field::Text(16)),
            ("isolated", Field::Bool),
        ],
    ),
    ("beat", BEAT),
    (
        "error",
        &[
            ("t", Field::Whole(10_000_000_000)),
            ("source", Field::Text(16)),
            ("message", Field::Text(300)),
            ("stack", Field::Text(300)),
        ],
    ),
    (
        "phone",
        &[
            ("t", Field::Whole(10_000_000_000)),
            ("action", Field::Text(16)),
            ("model", Field::Text(64)),
            ("skin", Field::Text(64)),
            ("dsp", Field::Text(8)),
        ],
    ),
    (
        "sound",
        &[("t", Field::Whole(10_000_000_000)), ("action", Field::Text(8))],
    ),
    (
        "zoom",
        &[
            ("t", Field::Whole(10_000_000_000)),
            ("from", Field::Whole(64)),
            ("to", Field::Whole(64)),
            ("how", Field::Text(8)),
        ],
    ),
    ("bars", &[("t", Field::Whole(10_000_000_000)), ("shown", Field::Bool)]),
    (
        "unclean",
        &[
            ("t", Field::Whole(10_000_000_000)),
            ("prev_session", Field::Text(SESSION_LEN)),
            ("age_ms", Field::Whole(10_000_000_000_000)),
            ("prev_visible", Field::Bool),
            ("last", Field::Object(BEAT)),
        ],
    ),
];

/// A field's spec as JSON (`{"type": "text", "max": 300}`, …), which the page's collector reads so it sends nothing the
/// gateway would drop (`gen ts`: `@ngfxe/core`'s `generated/diag.json`).
fn field_json(f: Field) -> Value {
    match f {
        Field::Text(max) => serde_json::json!({ "type": "text", "max": max }),
        Field::Whole(max) => serde_json::json!({ "type": "whole", "max": max }),
        Field::Number(lo, hi) => serde_json::json!({ "type": "number", "min": lo, "max": hi }),
        Field::Bool => serde_json::json!({ "type": "bool" }),
        Field::Pair(max) => serde_json::json!({ "type": "pair", "max": max }),
        Field::Object(fields) => serde_json::json!({ "type": "object", "fields": fields_json(fields) }),
    }
}

/// A list of fields as JSON, by name.
fn fields_json(fields: &[(&str, Field)]) -> Value {
    Value::Object(fields.iter().map(|(n, f)| ((*n).to_owned(), field_json(*f))).collect())
}

/// Every kind and its fields as JSON, by kind.
#[must_use]
pub fn kinds_json() -> Value {
    Value::Object(KINDS.iter().map(|(k, f)| ((*k).to_owned(), fields_json(f))).collect())
}

/// A batch, read: its session, its number, its events (each one line's fields, kind first), and how many were dropped
/// (an unknown kind, or not an object).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Batch {
    /// The page's session.
    pub session: String,
    /// The batch's number in it.
    pub seq: u64,
    /// The events kept, each its kind and its fields.
    pub events: Vec<(&'static str, Map<String, Value>)>,
    /// The events dropped.
    pub dropped: usize,
}

/// `text` with each IPv4 address in it masked (`<ip>`), so no line names one.
#[must_use]
pub(crate) fn mask_ipv4(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        // an address here: four groups of 1 to 3 digits joined by dots, not part of a longer run of digits and dots
        let starts = b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_digit() || b[i - 1] == b'.'));
        if starts && let Some(n) = ipv4_at(&b[i..]) {
            out.push_str("<ip>");
            i += n;
            continue;
        }
        // a whole character copied (the text is UTF-8)
        let ch = text[i..].chars().next().unwrap_or('\u{fffd}');
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    out
}

/// The length of an IPv4 address at the start of `b`, if one is there (not followed by more digits or a dot and a
/// digit).
fn ipv4_at(b: &[u8]) -> Option<usize> {
    let mut i = 0;
    for group in 0..4 {
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() && i - start < 3 {
            i += 1;
        }
        if i == start {
            return None;
        }
        if group < 3 {
            if b.get(i) != Some(&b'.') {
                return None;
            }
            i += 1;
        }
    }
    let more = b.get(i).is_some_and(u8::is_ascii_digit)
        || (b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit));
    (!more).then_some(i)
}

/// One field's value read against its spec: kept (perhaps cut), or dropped (`None`).
fn read_field(spec: Field, v: &Value) -> Option<Value> {
    match spec {
        Field::Text(max) => {
            let s = v.as_str()?;
            let cut: String = s.chars().take(max).collect();
            Some(Value::String(mask_ipv4(&cut)))
        }
        Field::Whole(max) => v.as_u64().filter(|n| *n <= max).map(Value::from),
        Field::Number(lo, hi) => {
            let n = v.as_f64().filter(|n| n.is_finite() && *n >= lo && *n <= hi)?;
            // two decimals are enough for a reading, and keep the line short
            serde_json::Number::from_f64((n * 100.0).round() / 100.0).map(Value::Number)
        }
        Field::Bool => v.as_bool().map(Value::Bool),
        Field::Pair(max) => {
            let a = v.as_array().filter(|a| a.len() == 2)?;
            let x = a[0].as_u64().filter(|n| *n <= max)?;
            let y = a[1].as_u64().filter(|n| *n <= max)?;
            Some(Value::from(vec![x, y]))
        }
        Field::Object(fields) => {
            let o = v.as_object()?;
            let m = read_fields(fields, o);
            (!m.is_empty()).then_some(Value::Object(m))
        }
    }
}

/// An object's fields read against `fields`: the known ones kept, in the list's order.
fn read_fields(fields: &[(&str, Field)], o: &Map<String, Value>) -> Map<String, Value> {
    let mut m = Map::new();
    for (name, spec) in fields {
        if let Some(v) = o.get(*name).and_then(|v| read_field(*spec, v)) {
            m.insert((*name).to_owned(), v);
        }
    }
    m
}

/// Reads a batch's body.
///
/// # Errors
///
/// Not a batch: its words, for the `400`.
pub(crate) fn parse(body: &[u8]) -> Result<Batch, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| String::from("not JSON"))?;
    let o = v.as_object().ok_or("not an object")?;
    if o.get("wire").and_then(Value::as_u64) != Some(DIAG_WIRE) {
        return Err(format!("wire: {DIAG_WIRE}"));
    }
    let session = o
        .get("session")
        .and_then(Value::as_str)
        .filter(|s| s.len() == SESSION_LEN && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
        .ok_or_else(|| format!("session: {SESSION_LEN} lower-case hexadecimal digits"))?
        .to_owned();
    let seq = o
        .get("seq")
        .and_then(Value::as_u64)
        .filter(|n| *n <= SEQ_MAX)
        .ok_or_else(|| format!("seq: 0 to {SEQ_MAX}"))?;
    let events = o
        .get("events")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= EVENTS_MAX)
        .ok_or_else(|| format!("events: 1 to {EVENTS_MAX}"))?;
    let mut batch = Batch {
        session,
        seq,
        events: Vec::new(),
        dropped: 0,
    };
    for e in events {
        let kind = e
            .as_object()
            .and_then(|e| e.get("kind"))
            .and_then(Value::as_str)
            .and_then(|k| KINDS.iter().find(|(name, _)| *name == k));
        match (kind, e.as_object()) {
            (Some((name, fields)), Some(e)) => batch.events.push((*name, read_fields(fields, e))),
            _ => batch.dropped += 1,
        }
    }
    Ok(batch)
}

/// The line an event becomes: after the log's time and environment, its kind, the session, the batch's number, then its
/// fields.
#[must_use]
pub(crate) fn line_fields(batch: &Batch, kind: &str, fields: &Map<String, Value>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(String::from("kind"), Value::from(kind));
    m.insert(String::from("session"), Value::from(batch.session.as_str()));
    m.insert(String::from("seq"), Value::from(batch.seq));
    for (k, v) in fields {
        m.insert(k.clone(), v.clone());
    }
    m
}

/// A batch past the checks: whether its answer carries CORS.
#[derive(Debug)]
pub(crate) struct Diagnosed {
    cors: bool,
}

/// The words of a batch past [`DIAG_MAX`] octets (`413`).
fn too_large() -> String {
    intake::too_large(ROUTE.noun, ROUTE.max)
}

/// A batch's route for the checks before its body ([`crate::intake`]).
const ROUTE: Route = Route {
    metric: Metric::DiagBatches,
    refusal: RefusalKind::DiagRate,
    noun: "diagnostics",
    max: DIAG_MAX,
};

/// A batch's checks after the gate: its type, its size, the client's bucket.
pub(crate) fn check(gw: &Gateway, head: &Head, client: &Key, cors: bool) -> Checked {
    match intake::check(gw, &ROUTE, gw.diag(), head, client, cors) {
        Ok(()) => Checked::Diag(Diagnosed { cors }),
        Err(answer) => Checked::Answer(answer),
    }
}

/// A batch, its body read: each event kept one line in the log (`204`), or why not (`400`).
#[must_use]
pub(crate) fn batch(gw: &Gateway, d: Diagnosed, body: &[u8]) -> Response {
    let metrics = gw.metrics();
    match parse(body) {
        Ok(b) => {
            metrics.inc(Metric::DiagBatches, &[("outcome", "ok")]);
            let now = gw.clock().now_ms();
            for (kind, fields) in &b.events {
                metrics.inc(Metric::DiagEvents, &[("kind", *kind)]);
                gw.log().object(now, "diag", line_fields(&b, kind, fields));
            }
            if b.dropped > 0 {
                metrics.add(Metric::DiagEvents, &[("kind", "dropped")], b.dropped as f64);
            }
            let mut a = Response::new(204, "text/plain; charset=utf-8", Vec::new());
            a.headers.clear();
            gw.finish(a, d.cors)
        }
        Err(why) => {
            metrics.inc(Metric::DiagBatches, &[("outcome", "bad")]);
            gw.finish(Response::plain(400, &format!("not a diagnostics batch: {why}")), d.cors)
        }
    }
}

/// A batch whose body did not read (`why`).
#[must_use]
pub(crate) fn unread(gw: &Gateway, d: Diagnosed, why: Unread) -> Response {
    gw.metrics().inc(Metric::DiagBatches, &[("outcome", "bad")]);
    gw.unread_answer(why, too_large, d.cors)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "3f2a9c1b0d4e5f67";

    #[test]
    fn a_batch_keeps_the_known_fields_and_drops_the_rest() {
        let b = parse(
            format!(
                r#"{{"wire":1,"session":"{S}","seq":4,"events":[
                {{"kind":"beat","t":40012,"speed_pct":99,"fps":59.876,"wasm_mb":182,"name":"x","visible":true,
                  "stage":[430,932],"est":{{"layer_mb":96.4,"who":"y"}},"scale":"6"}},
                {{"kind":"secret","t":1}},
                {{"kind":"error","source":"window","message":"failed at 10.0.0.12 and 1.2.3.4.5","stack":7}},
                3]}}"#
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!((b.session.as_str(), b.seq, b.events.len(), b.dropped), (S, 4, 2, 2));
        let (kind, beat) = &b.events[0];
        assert_eq!(*kind, "beat");
        assert_eq!(beat.get("fps"), Some(&Value::from(59.88)));
        assert_eq!(beat.get("stage"), Some(&serde_json::json!([430, 932])));
        assert_eq!(beat.get("est"), Some(&serde_json::json!({"layer_mb": 96.4})));
        assert!(beat.get("name").is_none() && beat.get("scale").is_none(), "{beat:?}");
        let (_, err) = &b.events[1];
        assert_eq!(
            err.get("message"),
            Some(&Value::from("failed at <ip> and 1.2.3.4.5")),
            "an address masked; a longer run of dots and digits is no address"
        );
        assert!(err.get("stack").is_none());
        let line = line_fields(&b, "beat", beat);
        assert_eq!(line.get("kind"), Some(&Value::from("beat")));
        assert_eq!(line.get("session"), Some(&Value::from(S)));
        assert_eq!(line.get("seq"), Some(&Value::from(4)));
        assert_eq!(line.get("speed_pct"), Some(&Value::from(99)));
    }

    #[test]
    fn a_text_is_cut_and_a_bound_holds() {
        let long = "a".repeat(400);
        let b = parse(
            format!(r#"{{"wire":1,"session":"{S}","seq":0,"events":[{{"kind":"error","message":"{long}","t":-1}}]}}"#)
                .as_bytes(),
        )
        .unwrap();
        let (_, e) = &b.events[0];
        assert_eq!(e.get("message").and_then(Value::as_str).map(str::len), Some(300));
        assert!(e.get("t").is_none(), "a negative time is dropped");
    }

    #[test]
    fn what_is_no_batch_is_refused() {
        let many = format!(
            r#"[{}]"#,
            vec![r#"{"kind":"bars","shown":true}"#; EVENTS_MAX + 1].join(",")
        );
        for bad in [
            format!(r#"{{"wire":2,"session":"{S}","seq":0,"events":[{{"kind":"bars"}}]}}"#),
            String::from(r#"{"wire":1,"session":"ABC","seq":0,"events":[{"kind":"bars"}]}"#),
            format!(r#"{{"wire":1,"session":"{S}","seq":-1,"events":[{{"kind":"bars"}}]}}"#),
            format!(r#"{{"wire":1,"session":"{S}","seq":0,"events":[]}}"#),
            format!(r#"{{"wire":1,"session":"{S}","seq":0,"events":{many}}}"#),
            String::from("[1]"),
            String::from("not json"),
        ] {
            assert!(parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_unclean_end_carries_the_last_beat() {
        let b = parse(
            format!(
                r#"{{"wire":1,"session":"{S}","seq":0,"events":[{{"kind":"unclean","prev_session":"0011223344556677",
                "age_ms":2400,"prev_visible":true,"last":{{"wasm_mb":410.5,"est":{{"layer_mb":220}},"evil":1}}}}]}}"#
            )
            .as_bytes(),
        )
        .unwrap();
        let (_, e) = &b.events[0];
        assert_eq!(
            e.get("last"),
            Some(&serde_json::json!({"wasm_mb": 410.5, "est": {"layer_mb": 220.0}}))
        );
    }
}
