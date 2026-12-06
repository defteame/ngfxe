// SPDX-License-Identifier: MPL-2.0

//! The metrics: `GET /metrics` on the admin port, in Prometheus's text format (0.0.4). Few series: every label's value
//! is one of a fixed few (an outcome's class, a refusal's kind, a link's end, a close's code, a count's key), never a
//! client, an address, a host or a path. Counters count from the process's start; gauges are read at the scrape.
//! Names and kinds are [`Metric`]'s, which `contract.json`'s `metrics` lists too.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use ngfxe_host_fetch::{NetFailure, NetOutcome};

use crate::limits::RefusalKind;

/// A metric's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A counter.
    Counter,
    /// A gauge.
    Gauge,
    /// A histogram (its buckets, sum and count).
    Histogram,
}

impl Kind {
    /// Its word, as a scrape's `# TYPE` line and the contract write it.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Kind::Counter => "counter",
            Kind::Gauge => "gauge",
            Kind::Histogram => "histogram",
        }
    }
}

/// Every metric, one list: its name, its kind and what it counts. A series is counted by its [`Metric`], so a misspelt
/// name does not compile.
macro_rules! metrics {
    ($($metric:ident = $name:literal, $kind:ident, $help:literal;)*) => {
        /// A metric.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Metric {
            $(#[doc = $help] $metric,)*
        }

        impl Metric {
            /// Every metric, in a scrape's order.
            pub(crate) const ALL: &[Metric] = &[$(Metric::$metric,)*];

            /// Its name.
            #[must_use]
            pub(crate) const fn name(self) -> &'static str {
                match self {
                    $(Metric::$metric => $name,)*
                }
            }

            /// Its kind.
            #[must_use]
            pub(crate) const fn kind(self) -> Kind {
                match self {
                    $(Metric::$metric => Kind::$kind,)*
                }
            }

            /// What it counts (its `# HELP`).
            #[must_use]
            pub(crate) const fn help(self) -> &'static str {
                match self {
                    $(Metric::$metric => $help,)*
                }
            }
        }
    };
}

metrics! {
    Info = "ngfxe_gw_info", Gauge, "the gateway's version and environment (always 1)";
    Ready = "ngfxe_gw_ready", Gauge, "1 while the API listens, 0 from the stop on";
    ConnectionsOpen = "ngfxe_gw_connections_open", Gauge, "the API's connections open now";
    ConnectionsRefused = "ngfxe_gw_connections_refused_total", Counter, "connections refused past the bound";
    FetchesInFlight = "ngfxe_gw_fetches_in_flight", Gauge, "the fetches in flight now";
    Fetches = "ngfxe_gw_fetches_total", Counter,
        "fetches answered, by outcome: a status's class or a failure's kind";
    FetchBytes = "ngfxe_gw_fetch_bytes_total", Counter, "the pages' octets fetched";
    FetchSeconds = "ngfxe_gw_fetch_seconds", Histogram, "a fetch's time, from its request's head to its answer";
    Refusals = "ngfxe_gw_refusals_total", Counter, "requests refused, by kind";
    SiteWaits = "ngfxe_gw_site_waits_total", Counter,
        "waits for a place in a site's share, by end: slot or refused";
    Clients = "ngfxe_gw_clients", Gauge, "the clients the limits' table holds now";
    DayBytes = "ngfxe_gw_day_bytes", Gauge, "the environment's pages today, octets";
    DayLimitBytes = "ngfxe_gw_day_limit_bytes", Gauge, "the environment's day, octets (0: no cap)";
    RelaySocketsOpen = "ngfxe_gw_relay_sockets_open", Gauge, "the relay's sockets open now";
    RelayLinks = "ngfxe_gw_relay_links_total", Counter, "relay links ended, by protocol and end";
    RelayBytes = "ngfxe_gw_relay_bytes_total", Counter, "relay octets carried, by way: up (the phone's) or down";
    RelayCloses = "ngfxe_gw_relay_closes_total", Counter,
        "the relay's sockets closed by the relay, by close code";
    Blocks = "ngfxe_gw_blocks", Gauge, "the blocks in force now";
    Abuse = "ngfxe_gw_abuse_total", Counter, "clients noted in the abuse store, by limit";
    AppReports = "ngfxe_app_reports_total", Counter, "the app's count reports, by outcome: ok, refused, bad";
    AppSeconds = "ngfxe_app_seconds_total", Counter, "the seconds the app's count reports cover";
    AppSpeed = "ngfxe_app_speed_total", Counter, "the app's speed samples, by bucket";
    AppFailures = "ngfxe_app_failures_total", Counter, "the app's failures, by kind";
    AppPhones = "ngfxe_app_phones_total", Counter,
        "phones started in the app, by model (other: one not listed)";
    AppDsp = "ngfxe_app_dsp_total", Counter, "phones started in the app, by DSP: hle or lle";
    DiagBatches = "ngfxe_diag_batches_total", Counter,
        "a development build's diagnostics batches, by outcome: ok, refused, bad";
    DiagEvents = "ngfxe_diag_events_total", Counter,
        "their events written, by kind; dropped: an event of no kind the gateway reads";
}

/// A fetch's time's buckets, seconds \[S\].
pub(crate) const SECONDS: [f64; 8] = [0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0];

/// How a fetch is counted (`ngfxe_gw_fetches_total`'s `outcome`): its page's status's class, a name resolved, an
/// address, or its failure's kind ([`crate::log::failure_kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FetchOutcome {
    /// A page of a 1xx or a 2xx status.
    Page2xx,
    /// … of a 3xx.
    Page3xx,
    /// … of a 4xx.
    Page4xx,
    /// … of any other.
    Page5xx,
    /// A name resolved.
    Resolved,
    /// An address.
    Address,
    /// A failure, of this kind.
    Failed(NetFailure),
}

impl FetchOutcome {
    /// Every outcome, each counted apart.
    pub(crate) const ALL: [FetchOutcome; 16] = [
        FetchOutcome::Page2xx,
        FetchOutcome::Page3xx,
        FetchOutcome::Page4xx,
        FetchOutcome::Page5xx,
        FetchOutcome::Resolved,
        FetchOutcome::Address,
        FetchOutcome::Failed(NetFailure::NoSuchName),
        FetchOutcome::Failed(NetFailure::Refused),
        FetchOutcome::Failed(NetFailure::Timeout),
        FetchOutcome::Failed(NetFailure::TooLarge),
        FetchOutcome::Failed(NetFailure::Redirects),
        FetchOutcome::Failed(NetFailure::Blocked),
        FetchOutcome::Failed(NetFailure::Tls),
        FetchOutcome::Failed(NetFailure::Busy),
        FetchOutcome::Failed(NetFailure::Off),
        FetchOutcome::Failed(NetFailure::Other),
    ];

    /// How the fetch that answered `o` is counted.
    #[must_use]
    pub(crate) fn of(o: &NetOutcome) -> FetchOutcome {
        match o {
            NetOutcome::Page { status, .. } => match status / 100 {
                1 | 2 => FetchOutcome::Page2xx,
                3 => FetchOutcome::Page3xx,
                4 => FetchOutcome::Page4xx,
                _ => FetchOutcome::Page5xx,
            },
            NetOutcome::Resolved => FetchOutcome::Resolved,
            NetOutcome::Address { .. } => FetchOutcome::Address,
            NetOutcome::Failed { why, .. } => FetchOutcome::Failed(*why),
        }
    }

    /// Its word, the label's value.
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            FetchOutcome::Page2xx => "2xx",
            FetchOutcome::Page3xx => "3xx",
            FetchOutcome::Page4xx => "4xx",
            FetchOutcome::Page5xx => "5xx",
            FetchOutcome::Resolved => "resolved",
            FetchOutcome::Address => "address",
            FetchOutcome::Failed(why) => crate::log::failure_kind(why),
        }
    }
}

/// How a wait for a place at a site ended, counted apart.
pub(crate) const SITE_WAIT_ENDS: &[&str] = &["slot", "refused"];

/// The counters and the histogram. The busy ones (the refusals, the connections refused, the fetches, their octets and
/// time, the waits at a site) are each an atomic per series, keyed once at the start; the rest (the relay's links, the
/// app's counts) live in a map under a lock. A scrape writes both as one.
#[derive(Debug)]
pub(crate) struct Metrics {
    /// The counters counted apart, by name.
    fixed: Vec<Family>,
    /// The fetches' time.
    seconds: Seconds,
    /// Any other series (`name` or `name{labels}`) and its value.
    series: Mutex<BTreeMap<String, f64>>,
    /// The API's connections open now.
    open: AtomicUsize,
}

/// A counter whose series are a fixed few: no label, or one label of a fixed few values.
#[derive(Debug)]
struct Family {
    metric: Metric,
    /// The label (empty: none, one series).
    label: &'static str,
    series: Vec<Fixed>,
}

/// One series counted apart: its label value, its key as a scrape writes it, its count, and whether it has been counted
/// at all (a series never counted is not written; a counter with none reads `name 0`).
#[derive(Debug)]
struct Fixed {
    value: &'static str,
    key: String,
    count: AtomicU64,
    counted: AtomicBool,
}

/// The fetches' time: a count a bucket of [`SECONDS`] and `+Inf`, the seconds' sum (an `f64`'s bits), the count.
#[derive(Debug)]
struct Seconds {
    buckets: [AtomicU64; SECONDS.len() + 1],
    sum: AtomicU64,
    count: AtomicU64,
}

impl Family {
    fn new(metric: Metric, label: &'static str, values: impl IntoIterator<Item = &'static str>) -> Family {
        let name = metric.name();
        let series = values
            .into_iter()
            .map(|v| Fixed {
                value: v,
                key: if label.is_empty() {
                    name.to_owned()
                } else {
                    key(name, &[(label, v)])
                },
                count: AtomicU64::new(0),
                counted: AtomicBool::new(false),
            })
            .collect();
        Family { metric, label, series }
    }

    /// The series of `labels`, if it is one of the few.
    fn of(&self, labels: &[(&str, &str)]) -> Option<&Fixed> {
        match labels {
            [] if self.label.is_empty() => self.series.first(),
            [(l, v)] if *l == self.label => self.series.iter().find(|s| s.value == *v),
            _ => None,
        }
    }
}

impl Default for Metrics {
    fn default() -> Metrics {
        let kinds = || RefusalKind::ALL.iter().copied();
        Metrics {
            fixed: vec![
                // every refusal's kind (no key built, no lock: a flood's refusals count here)
                Family::new(Metric::Refusals, "kind", kinds().map(RefusalKind::as_str)),
                Family::new(Metric::ConnectionsRefused, "", [""]),
                Family::new(Metric::Fetches, "outcome", FetchOutcome::ALL.map(FetchOutcome::as_str)),
                Family::new(Metric::FetchBytes, "", [""]),
                // the abuse limits: a limit whose client the store keeps
                Family::new(
                    Metric::Abuse,
                    "limit",
                    kinds().filter(|k| k.is_abuse()).map(RefusalKind::as_str),
                ),
                Family::new(Metric::SiteWaits, "end", SITE_WAIT_ENDS.iter().copied()),
            ],
            seconds: Seconds {
                buckets: std::array::from_fn(|_| AtomicU64::new(0)),
                sum: AtomicU64::new(0f64.to_bits()),
                count: AtomicU64::new(0),
            },
            series: Mutex::default(),
            open: AtomicUsize::new(0),
        }
    }
}

/// A series' key: its name, and its labels as Prometheus writes them.
fn key(name: &str, labels: &[(&str, &str)]) -> String {
    if labels.is_empty() {
        return name.to_owned();
    }
    let mut k = format!("{name}{{");
    for (i, (l, v)) in labels.iter().enumerate() {
        if i > 0 {
            k.push(',');
        }
        let v = v.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
        let _ = write!(k, "{l}=\"{v}\"");
    }
    k.push('}');
    k
}

/// One connection open (dropped: closed).
#[derive(Debug)]
pub(crate) struct Open<'a>(&'a Metrics);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Metrics {
    /// Adds `n` to the counter `metric` of `labels` (each value one of a fixed few). A series counted apart takes whole
    /// numbers (a count, octets): `n`'s fraction is dropped.
    pub(crate) fn add(&self, metric: Metric, labels: &[(&str, &str)], n: f64) {
        if let Some(s) = self
            .fixed
            .iter()
            .find(|f| f.metric == metric)
            .and_then(|f| f.of(labels))
        {
            s.count.fetch_add(n as u64, Ordering::Relaxed);
            s.counted.store(true, Ordering::Relaxed);
            return;
        }
        let mut s = self.series.lock().unwrap_or_else(PoisonError::into_inner);
        *s.entry(key(metric.name(), labels)).or_insert(0.0) += n;
    }

    /// One more of the counter `metric` of `labels`.
    pub(crate) fn inc(&self, metric: Metric, labels: &[(&str, &str)]) {
        self.add(metric, labels, 1.0);
    }

    /// A fetch's time, `secs`, in [`SECONDS`]'s buckets.
    pub(crate) fn fetch_seconds(&self, secs: f64) {
        let h = &self.seconds;
        for (le, b) in SECONDS.iter().zip(&h.buckets) {
            if secs <= *le {
                b.fetch_add(1, Ordering::Relaxed);
            }
        }
        h.buckets[SECONDS.len()].fetch_add(1, Ordering::Relaxed);
        let _ = h.sum.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |bits| {
            Some((f64::from_bits(bits) + secs).to_bits())
        });
        h.count.fetch_add(1, Ordering::Relaxed);
    }

    /// A connection opened: counted open until the guard drops.
    pub(crate) fn open(&self) -> Open<'_> {
        self.open.fetch_add(1, Ordering::Relaxed);
        Open(self)
    }

    /// The API's connections open now.
    #[must_use]
    pub(crate) fn connections_open(&self) -> usize {
        self.open.load(Ordering::Relaxed)
    }

    /// The text a scrape reads: every [`Metric`] with its help and kind, its series in their keys' order (a counter not
    /// yet counted reads 0), and `gauges` (a gauge's series and value, read now).
    #[must_use]
    pub(crate) fn render(&self, gauges: &[(String, f64)]) -> String {
        let s = self.series.lock().unwrap_or_else(PoisonError::into_inner);
        let mut out = String::new();
        for &metric in Metric::ALL {
            let (name, kind, help) = (metric.name(), metric.kind(), metric.help());
            let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {}", kind.as_str());
            if kind == Kind::Histogram {
                // every bucket, in order, the empty ones 0
                let h = &self.seconds;
                let les = SECONDS.iter().map(f64::to_string).chain([String::from("+Inf")]);
                for (le, b) in les.zip(&h.buckets) {
                    let series = key(&format!("{name}_bucket"), &[("le", &le)]);
                    let _ = writeln!(out, "{series} {}", b.load(Ordering::Relaxed));
                }
                let sum = f64::from_bits(h.sum.load(Ordering::Relaxed));
                let _ = writeln!(out, "{name}_sum {sum}");
                let _ = writeln!(out, "{name}_count {}", h.count.load(Ordering::Relaxed));
                continue;
            }
            let mine = |series: &str| series == name || series.starts_with(&format!("{name}{{"));
            // the series counted apart and the map's, one order (the keys')
            let mut counted: Vec<(&str, String)> = self
                .fixed
                .iter()
                .filter(|f| f.metric == metric)
                .flat_map(|f| &f.series)
                .filter(|x| x.counted.load(Ordering::Relaxed))
                .map(|x| (x.key.as_str(), x.count.load(Ordering::Relaxed).to_string()))
                .chain(
                    s.iter()
                        .filter(|(k, _)| mine(k))
                        .map(|(k, v)| (k.as_str(), v.to_string())),
                )
                .collect();
            counted.sort_unstable_by(|a, b| a.0.cmp(b.0));
            let mut any = false;
            for (series, v) in &counted {
                let _ = writeln!(out, "{series} {v}");
                any = true;
            }
            for (series, v) in gauges.iter().filter(|(k, _)| mine(k)) {
                let _ = writeln!(out, "{series} {v}");
                any = true;
            }
            if !any && kind == Kind::Counter {
                let _ = writeln!(out, "{name} 0");
            }
        }
        out
    }
}

/// A gauge's series, `metric` of `labels`, and its value.
#[must_use]
pub(crate) fn gauge(metric: Metric, labels: &[(&str, &str)], v: f64) -> (String, f64) {
    (key(metric.name(), labels), v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_a_scrape_reads() {
        let m = Metrics::default();
        m.inc(Metric::Refusals, &[("kind", "rate")]);
        m.inc(Metric::Refusals, &[("kind", "rate")]);
        m.add(Metric::FetchBytes, &[], 1234.0);
        m.fetch_seconds(0.3);
        let open = m.open();
        assert_eq!(m.connections_open(), 1);
        drop(open);
        assert_eq!(m.connections_open(), 0);
        let text = m.render(&[gauge(Metric::Ready, &[], 1.0)]);
        for line in [
            "# TYPE ngfxe_gw_refusals_total counter",
            "ngfxe_gw_refusals_total{kind=\"rate\"} 2",
            "ngfxe_gw_fetch_bytes_total 1234",
            "ngfxe_gw_fetch_seconds_bucket{le=\"0.25\"} 0",
            "ngfxe_gw_fetch_seconds_bucket{le=\"0.5\"} 1",
            "ngfxe_gw_fetch_seconds_bucket{le=\"+Inf\"} 1",
            "ngfxe_gw_fetch_seconds_count 1",
            "ngfxe_gw_ready 1",
            // a counter not yet counted reads 0
            "ngfxe_gw_relay_links_total 0",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
        assert!(
            !text.contains("ngfxe_gw_fetch_seconds_bucket{le=\"0.25\"} 1"),
            "0.3 s is past 0.25"
        );
    }

    /// The counters at their plainest, every series a built key in a map under one lock: a scrape reads the same, byte
    /// for byte, however [`Metrics`] keeps the busy ones.
    #[derive(Default)]
    struct Plain(BTreeMap<String, f64>);

    impl Plain {
        fn add(&mut self, metric: Metric, labels: &[(&str, &str)], n: f64) {
            *self.0.entry(key(metric.name(), labels)).or_insert(0.0) += n;
        }

        fn fetch_seconds(&mut self, secs: f64) {
            let s = &mut self.0;
            for le in SECONDS {
                if secs <= le {
                    *s.entry(key("ngfxe_gw_fetch_seconds_bucket", &[("le", &le.to_string())]))
                        .or_insert(0.0) += 1.0;
                }
            }
            *s.entry(key("ngfxe_gw_fetch_seconds_bucket", &[("le", "+Inf")]))
                .or_insert(0.0) += 1.0;
            *s.entry(String::from("ngfxe_gw_fetch_seconds_sum")).or_insert(0.0) += secs;
            *s.entry(String::from("ngfxe_gw_fetch_seconds_count")).or_insert(0.0) += 1.0;
        }

        fn render(&self, gauges: &[(String, f64)]) -> String {
            let s = &self.0;
            let mut out = String::new();
            for &metric in Metric::ALL {
                let (name, kind, help) = (metric.name(), metric.kind(), metric.help());
                let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {}", kind.as_str());
                if kind == Kind::Histogram {
                    let les = SECONDS.iter().map(f64::to_string).chain([String::from("+Inf")]);
                    for le in les {
                        let series = key(&format!("{name}_bucket"), &[("le", &le)]);
                        let _ = writeln!(out, "{series} {}", s.get(&series).copied().unwrap_or(0.0));
                    }
                    for suffix in ["_sum", "_count"] {
                        let series = format!("{name}{suffix}");
                        let _ = writeln!(out, "{series} {}", s.get(&series).copied().unwrap_or(0.0));
                    }
                    continue;
                }
                let mine = |series: &str| series == name || series.starts_with(&format!("{name}{{"));
                let mut any = false;
                for (series, v) in s.iter().filter(|(k, _)| mine(k)) {
                    let _ = writeln!(out, "{series} {v}");
                    any = true;
                }
                for (series, v) in gauges.iter().filter(|(k, _)| mine(k)) {
                    let _ = writeln!(out, "{series} {v}");
                    any = true;
                }
                if !any && kind == Kind::Counter {
                    let _ = writeln!(out, "{name} 0");
                }
            }
            out
        }
    }

    /// The same counting, both ways, the scrapes compared at the start, midway and at the end: every refusal kind, a
    /// kind not among the few (the map's), the abuse limits, the fetches' outcomes (some never counted), octets (0
    /// too), the connections refused, the fetches' time, the relay's and the app's series (the map's), the gauges.
    #[test]
    fn the_scrape_reads_as_the_plain_counters_byte_for_byte() {
        let (now, mut plain) = (Metrics::default(), Plain::default());
        let gauges = [
            gauge(Metric::Info, &[("version", "0.1.0"), ("env", "prod")], 1.0),
            gauge(Metric::Ready, &[], 1.0),
            gauge(Metric::ConnectionsOpen, &[], 3.0),
            gauge(Metric::DayBytes, &[], 123_456.0),
            gauge(Metric::Blocks, &[], 0.0),
        ];
        assert_eq!(now.render(&gauges), plain.render(&gauges), "at the start");
        fn both(now: &Metrics, plain: &mut Plain, metric: Metric, labels: &[(&str, &str)], n: f64) {
            now.add(metric, labels, n);
            plain.add(metric, labels, n);
        }
        for (i, k) in RefusalKind::ALL.iter().enumerate() {
            for _ in 0..=i % 4 {
                both(&now, &mut plain, Metric::Refusals, &[("kind", k.as_str())], 1.0);
            }
        }
        both(
            &now,
            &mut plain,
            Metric::Refusals,
            &[("kind", "a-kind-not-listed")],
            1.0,
        );
        both(&now, &mut plain, Metric::Abuse, &[("limit", "rate")], 1.0);
        both(&now, &mut plain, Metric::ConnectionsRefused, &[], 1.0);
        both(&now, &mut plain, Metric::FetchBytes, &[], 0.0);
        let (mid_now, mid_plain) = (now.render(&gauges), plain.render(&gauges));
        assert_eq!(mid_now, mid_plain, "midway");
        for o in ["2xx", "2xx", "4xx", "resolved", "timeout", "no-such-name"] {
            both(&now, &mut plain, Metric::Fetches, &[("outcome", o)], 1.0);
        }
        both(&now, &mut plain, Metric::FetchBytes, &[], 1234.0);
        both(&now, &mut plain, Metric::FetchBytes, &[], 600.0 * 1024.0);
        both(&now, &mut plain, Metric::ConnectionsRefused, &[], 1.0);
        both(&now, &mut plain, Metric::Abuse, &[("limit", "destinations")], 1.0);
        both(&now, &mut plain, Metric::SiteWaits, &[("end", "slot")], 1.0);
        both(
            &now,
            &mut plain,
            Metric::RelayLinks,
            &[("proto", "tcp"), ("end", "closed")],
            1.0,
        );
        both(&now, &mut plain, Metric::RelayBytes, &[("way", "up")], 13.0);
        both(&now, &mut plain, Metric::RelayBytes, &[("way", "down")], 13.0);
        both(&now, &mut plain, Metric::AppReports, &[("outcome", "ok")], 1.0);
        both(&now, &mut plain, Metric::AppPhones, &[("model", "other")], 2.0);
        for secs in [0.05, 0.3, 0.3, 0.1, 2.7, 31.0, 0.000_123] {
            now.fetch_seconds(secs);
            plain.fetch_seconds(secs);
        }
        assert_eq!(now.render(&gauges), plain.render(&gauges), "at the end");
    }

    /// Every refusal's kind, every abuse limit and every outcome a fetch is counted by is among the few counted apart
    /// (a new outcome would count in the map, under its lock).
    #[test]
    fn the_busy_series_are_counted_apart() {
        let failures = [
            NetFailure::NoSuchName,
            NetFailure::Refused,
            NetFailure::Timeout,
            NetFailure::TooLarge,
            NetFailure::Redirects,
            NetFailure::Blocked,
            NetFailure::Tls,
            NetFailure::Busy,
            NetFailure::Off,
            NetFailure::Other,
        ];
        for f in failures {
            match f {
                NetFailure::NoSuchName
                | NetFailure::Refused
                | NetFailure::Timeout
                | NetFailure::TooLarge
                | NetFailure::Redirects
                | NetFailure::Blocked
                | NetFailure::Tls
                | NetFailure::Busy
                | NetFailure::Off
                | NetFailure::Other => {}
            }
            assert!(FetchOutcome::ALL.contains(&FetchOutcome::Failed(f)), "{f:?}");
        }
        // the labels' words, as the scrapes have read them
        assert_eq!(
            FetchOutcome::ALL.map(FetchOutcome::as_str),
            [
                "2xx",
                "3xx",
                "4xx",
                "5xx",
                "resolved",
                "address",
                "no-such-name",
                "refused",
                "timeout",
                "too-large",
                "redirects",
                "blocked",
                "tls",
                "busy",
                "off",
                "other"
            ]
        );
        let m = Metrics::default();
        for k in RefusalKind::ALL {
            m.inc(Metric::Refusals, &[("kind", k.as_str())]);
            if k.is_abuse() {
                m.inc(Metric::Abuse, &[("limit", k.as_str())]);
            }
        }
        for o in FetchOutcome::ALL {
            m.inc(Metric::Fetches, &[("outcome", o.as_str())]);
        }
        for e in SITE_WAIT_ENDS {
            m.inc(Metric::SiteWaits, &[("end", e)]);
        }
        m.inc(Metric::ConnectionsRefused, &[]);
        m.add(Metric::FetchBytes, &[], 1234.0);
        m.fetch_seconds(0.3);
        assert!(m.series.lock().unwrap().is_empty(), "a busy series counted in the map");
    }
}
