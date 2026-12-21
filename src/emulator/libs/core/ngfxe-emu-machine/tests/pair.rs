// SPDX-License-Identifier: MPL-2.0

//! The 9500-shaped toy pair (`ngfxe_emu_testkit::pair`) as a joined machine: the modem the step node, the engine beside
//! it, over XBUS with its flow control, the wake lines, PURX and XABUS. The engine leaves reset when PURX reaches it;
//! every item crosses at its exact time; XBUS streams at its full rate both ways; flow control holds the sender back
//! within a character; the run does not depend on its slicing nor on saves and loads where it stops; and an ignored
//! test measures what the hand-offs cost.

use ngfxe_emu_core::{LinkItem, NodeRun, PortId, Time};
use ngfxe_emu_machine::{Fire, Flow, Layout, Machine, MachineConfig, RunStop, Runner};
use ngfxe_emu_state::d4sn::D4snVersion;
use ngfxe_emu_testkit::pair::{self, Ends, Pair, Traffic, port};

/// Steps a millisecond.
const MS: u64 = 26_000;

/// A step by which the engine is out of reset and running: PURX's 130 ms and some.
const BOOTED: u64 = 140 * MS;

fn config() -> MachineConfig {
    let mut cfg = MachineConfig::stepped(pair::TIME);
    cfg.layout = Layout::Tree {
        node_prefixes: vec!["cmt".into(), "ape".into()],
    };
    cfg.snapshot = D4snVersion::V3;
    cfg
}

fn machine(traffic: Traffic) -> Machine<Pair> {
    Machine::joined(pair::nodes(traffic), Box::new(pair::links()), config()).expect("the pair builds")
}

/// Counts the cadences, and those at which the engine stands elsewhere than the modem.
#[derive(Default)]
struct Watch {
    fires: u64,
    apart: u64,
}

impl Runner<Pair> for Watch {
    fn fire(&mut self, nodes: &mut [Pair], f: &mut Fire<'_>) -> Flow {
        self.fires += 1;
        if nodes.get(1).is_some_and(|n| n.now() != f.now) {
            self.apart += 1;
        }
        Flow::Go
    }
}

fn run(m: &mut Machine<Pair>, until: u64) {
    let mut w = Watch::default();
    assert_eq!(m.run(&mut w, until), RunStop::Reached);
    assert_eq!(w.apart, 0, "every cadence sees both nodes at one time");
}

/// The first step's top at or after `t`: when the modem is given what is due at `t`.
fn top_at_or_after(t: u64) -> Time {
    Time(t.div_ceil(pair::TPS) * pair::TPS)
}

/// Where what a node sends at `port` arrives at the other, and after how long.
fn crossing(port: PortId, from_modem: bool) -> (PortId, u64) {
    match port {
        port::XBUS => (port::XBUS, u64::from(pair::CHAR)),
        port::RTS => (port::CTS, pair::FLOW),
        port::WAKE_OUT if from_modem => (port::WAKE_IN, pair::WAKE_ENGINE),
        port::WAKE_OUT => (port::WAKE_IN, pair::WAKE_MODEM),
        port::PURX => (port::PURX, pair::PURX),
        port::XABUS => (port::XABUS, pair::FRAME),
        other => panic!("no link leaves port {}", other.0),
    }
}

/// Every item `from` sent and `to` was given (as far as both lists go) arrived at its time: the send's plus the
/// latency, at the first top at or after that for the modem. The items compared, per port.
fn crossed(from: &Ends, to: &Ends, to_modem: bool) -> Vec<(PortId, usize)> {
    let mut seen = Vec::new();
    for p in [port::XBUS, port::RTS, port::WAKE_OUT, port::PURX, port::XABUS] {
        let (q, latency) = crossing(p, !to_modem);
        let sent: Vec<(Time, LinkItem)> = from
            .sent_at(p)
            .map(|r| {
                let due = r.at.0 + latency;
                (if to_modem { top_at_or_after(due) } else { Time(due) }, r.item)
            })
            .collect();
        let given: Vec<(Time, LinkItem)> = to.given_at(q).map(|r| (r.at, r.item)).collect();
        let n = sent.len().min(given.len());
        assert_eq!(given[..n], sent[..n], "port {} to port {}", p.0, q.0);
        seen.push((p, n));
    }
    seen
}

/// The modem releases PURX at its first step's end; the engine leaves reset exactly PURX's delay later, turns its flow
/// control on at once, and the modem's CTS rises a character later, at the first top after.
#[test]
fn the_engine_leaves_reset_when_purx_reaches_it() {
    let mut m = machine(Traffic::Idle);
    run(&mut m, BOOTED);
    let (modem, engine) = (m.nodes()[0].modem(), m.nodes()[1].engine());
    let purx = modem
        .ends()
        .sent_at(port::PURX)
        .next()
        .expect("the modem released PURX");
    assert_eq!(purx.at, Time(pair::TPS));
    let out = engine.out_of_reset().expect("the engine is out of reset");
    assert_eq!(out, Time(purx.at.0 + pair::PURX));
    let rts = engine
        .ends()
        .sent_at(port::RTS)
        .next()
        .expect("the engine turned its flow control on");
    assert_eq!((rts.at, rts.item), (out, LinkItem::Level(true)));
    let cts = modem.ends().given_at(port::CTS).next().expect("the modem's CTS rose");
    assert_eq!(cts.at, top_at_or_after(rts.at.0 + pair::FLOW));
    // asleep both, the engine woken at its ticks (two in the 10 ms since)
    assert!(modem.asleep() && engine.asleep());
    assert!(m.stats().sleep_skips > 0);
}

/// Messages both ways, each with its wake line's pulse: every item crosses at its exact time, each way.
#[test]
fn every_item_crosses_at_its_exact_time() {
    let mut m = machine(Traffic::PingPong);
    run(&mut m, BOOTED + 10 * MS);
    let (modem, engine) = (m.nodes()[0].modem(), m.nodes()[1].engine());
    let (mf, ef) = (modem.firmware(), engine.firmware());
    assert!(
        mf.got >= 10 && ef.got >= 10,
        "messages: modem {} engine {}",
        mf.got,
        ef.got
    );
    assert!(engine.ends().wakes >= 10 && modem.ends().wakes >= 10, "wake pulses");
    let to_engine = crossed(modem.ends(), engine.ends(), false);
    let to_modem = crossed(engine.ends(), modem.ends(), true);
    // characters, wake pulses and flow control each way; PURX to the engine
    for (seen, ports) in [
        (&to_engine, [port::XBUS, port::RTS, port::WAKE_OUT, port::PURX]),
        (&to_modem, [port::XBUS, port::RTS, port::WAKE_OUT, port::XBUS]),
    ] {
        for p in ports {
            let n = seen.iter().find(|s| s.0 == p).map_or(0, |s| s.1);
            assert!(n >= 1, "port {}: {seen:?}", p.0);
        }
    }
    assert!(
        to_engine[0].1 >= 80 && to_modem[0].1 >= 80,
        "{to_engine:?} {to_modem:?}"
    );
}

/// Both ends stream: once going, each sends a character every 10 µs, back to back, and reads all it is given; XABUS's
/// words go every 125 µs each way; and every item crosses at its exact time.
#[test]
fn xbus_streams_at_its_full_rate_both_ways() {
    let mut m = machine(Traffic::Stream);
    run(&mut m, BOOTED + 5 * MS);
    let (modem, engine) = (m.nodes()[0].modem(), m.nodes()[1].engine());
    for ends in [modem.ends(), engine.ends()] {
        let chars: Vec<u64> = ends.sent_at(port::XBUS).map(|r| r.at.0).collect();
        assert!(chars.len() > 200, "{}", chars.len());
        // back to back after the first FIFO's worth, the receiver never holding the sender back
        assert!(
            chars.windows(2).all(|w| w[1] - w[0] == u64::from(pair::CHAR)),
            "{chars:?}"
        );
        let words: Vec<u64> = ends.sent_at(port::XABUS).map(|r| r.at.0).collect();
        assert!(words.len() >= 15, "{}", words.len());
        assert!(words.windows(2).all(|w| w[1] - w[0] == pair::FRAME), "{words:?}");
        assert_eq!((ends.uart.overruns, ends.uart.framing), (0, 0));
        assert!(usize::from(ends.uart.peak) < pair::HALT, "{}", ends.uart.peak);
    }
    crossed(modem.ends(), engine.ends(), false);
    crossed(engine.ends(), modem.ends(), true);
}

/// The engine reads its receive FIFO only at its tick: RTS falls at the halt level, the modem stops within a character
/// of seeing CTS fall, nothing is lost, and the engine's tick lets it go on.
#[test]
fn flow_control_holds_the_sender_back_within_a_character() {
    let mut m = machine(Traffic::SlowReader);
    run(&mut m, BOOTED + 70 * MS);
    let (modem, engine) = (m.nodes()[0].modem(), m.nodes()[1].engine());
    let (tx, rx) = (&modem.ends().uart, &engine.ends().uart);
    assert_eq!((rx.overruns, rx.framing), (0, 0));
    // the character on the line when RTS fell, and the one the modem started as CTS reached it
    assert_eq!(usize::from(rx.peak), pair::HALT + 2);
    // RTS fell and rose at each of the five ticks since the engine left reset
    let rts: Vec<LinkItem> = engine.ends().sent_at(port::RTS).map(|r| r.item).collect();
    assert!(rts.len() >= 9, "{rts:?}");
    assert!(rts.windows(2).all(|w| w[0] != w[1]), "{rts:?}");
    // what the modem sent, the engine has, but the character on the line
    assert!(tx.sent - rx.received <= 1, "{} {}", tx.sent, rx.received);
    // the modem's characters stop at each fall: none starts later than a character after CTS fell at the modem
    let falls: Vec<u64> = modem
        .ends()
        .given_at(port::CTS)
        .filter(|r| r.item == LinkItem::Level(false))
        .map(|r| r.at.0)
        .collect();
    let rises: Vec<u64> = modem
        .ends()
        .given_at(port::CTS)
        .filter(|r| r.item == LinkItem::Level(true))
        .map(|r| r.at.0)
        .collect();
    assert!(falls.len() >= 4, "{falls:?}");
    for f in &falls {
        let next_rise = rises.iter().copied().find(|r| r > f).unwrap_or(u64::MAX);
        let late = modem
            .ends()
            .sent_at(port::XBUS)
            .filter(|r| r.at.0 > *f && r.at.0 < next_rise)
            .count();
        assert_eq!(late, 0, "a character started while CTS was down (fall at {f})");
    }
    crossed(modem.ends(), engine.ends(), false);
    crossed(engine.ends(), modem.ends(), true);
}

/// A small deterministic generator for slice lengths.
fn lcg(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *seed >> 33
}

/// GR1b's kind: the same run in one call, in 1 ms slices, and in seeded random slices with a save and a load into a new
/// machine at each slice's end: the same state, records, digests and links all.
#[test]
fn the_run_does_not_depend_on_its_slicing() {
    for traffic in [Traffic::PingPong, Traffic::Stream, Traffic::SlowReader] {
        let end = BOOTED + 4 * MS;
        let mut whole = machine(traffic);
        run(&mut whole, end);
        let want = whole.save().expect("a save at a top");

        let mut sliced = machine(traffic);
        let mut s = 0;
        while s < end {
            s = (s + MS).min(end);
            run(&mut sliced, s);
        }
        assert!(
            sliced.save().expect("a save at a top") == want,
            "{traffic:?} in 1 ms slices"
        );

        let mut seed = 0x9500_7710;
        let mut m = machine(traffic);
        let mut s = 0;
        let mut loads = 0;
        while s < end {
            s = (s + 1 + lcg(&mut seed) % (2 * MS)).min(end);
            run(&mut m, s);
            let b = m.save().expect("a save at a top");
            let mut fresh = machine(traffic);
            fresh.load(&b).expect("its own save loads");
            m = fresh;
            loads += 1;
        }
        assert!(loads > 100, "{loads}");
        assert!(
            m.save().expect("a save at a top") == want,
            "{traffic:?} in random slices, loaded at each"
        );
    }
}

/// What the hand-offs cost, on the host's clock.
mod cost {
    #![allow(
        clippy::print_stdout,
        clippy::disallowed_macros,
        clippy::disallowed_methods,
        clippy::disallowed_types,
        reason = "a measurement: the host's clock, its table printed"
    )]

    use std::time::{Duration, Instant};

    use ngfxe_emu_machine::{Machine, MachineConfig, RunStop, Stats};
    use ngfxe_emu_testkit::pair::{self, Pair, Traffic};

    use super::{BOOTED, Watch, machine};

    /// What one measured run did and took.
    struct Measured {
        host: Duration,
        stats: Stats,
    }

    /// The fastest of three runs of `secs` guest seconds of `make`'s machine from step `from`.
    fn measure(make: impl Fn() -> Machine<Pair>, from: u64, secs: u64) -> Measured {
        let mut best: Option<Measured> = None;
        for _ in 0..3 {
            let mut m = make();
            let mut w = Watch::default();
            assert_eq!(m.run(&mut w, from), RunStop::Reached);
            let s0 = *m.stats();
            let t = Instant::now();
            assert_eq!(m.run(&mut w, from + secs * 26_000_000), RunStop::Reached);
            let host = t.elapsed();
            let s1 = *m.stats();
            let stats = Stats {
                general_steps: s1.general_steps - s0.general_steps,
                plain_steps: s1.plain_steps - s0.plain_steps,
                sleep_skips: s1.sleep_skips - s0.sleep_skips,
                handoffs: s1.handoffs - s0.handoffs,
                beside_runs: s1.beside_runs - s0.beside_runs,
                link_sends: s1.link_sends - s0.link_sends,
                link_deliveries: s1.link_deliveries - s0.link_deliveries,
                ..Stats::default()
            };
            if best.as_ref().is_none_or(|b| host < b.host) {
                best = Some(Measured { host, stats });
            }
        }
        best.expect("three runs")
    }

    /// The modem alone, one node: what the modem's own work costs.
    fn alone(traffic: Traffic) -> Machine<Pair> {
        let cfg = MachineConfig::stepped(pair::TIME);
        Machine::stepped(Pair::Modem(pair::Modem::new(traffic)), cfg).expect("the modem alone builds")
    }

    /// The hand-off's cost: for each traffic, two guest seconds after the engine's start, the host's time, the
    /// hand-offs and the runs beside the step node per guest second, and what each hand-off costs over the modem alone
    /// (idle and busy) or at most (the rest). A measurement, in release: `cargo test --release -p ngfxe-emu-machine
    /// --test pair -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement: run it in release, alone"]
    fn the_hand_off_cost() {
        const SECS: u64 = 2;
        println!(
            "| traffic | host ms per guest s | hand-offs per guest s | runs beside per guest s | sends per guest s | \
             general steps per guest s | ns per hand-off |"
        );
        println!("|---|---|---|---|---|---|---|");
        for traffic in [Traffic::Idle, Traffic::PingPong, Traffic::Stream, Traffic::Busy] {
            let j = measure(|| machine(traffic), BOOTED, SECS);
            let base =
                matches!(traffic, Traffic::Idle | Traffic::Busy).then(|| measure(|| alone(traffic), BOOTED, SECS));
            let per = |n: u64| n / SECS;
            let ns = |d: Duration| d.as_nanos() as f64;
            let cost = match &base {
                Some(b) => format!(
                    "{:.0} (alone: {:.2} ms per guest s)",
                    (ns(j.host) - ns(b.host)) / j.stats.handoffs.max(1) as f64,
                    ns(b.host) / 1e6 / SECS as f64
                ),
                None => format!("at most {:.0}", ns(j.host) / j.stats.handoffs.max(1) as f64),
            };
            println!(
                "| {traffic:?} | {:.2} | {} | {} | {} | {} | {cost} |",
                ns(j.host) / 1e6 / SECS as f64,
                per(j.stats.handoffs),
                per(j.stats.beside_runs),
                per(j.stats.link_sends),
                per(j.stats.general_steps),
            );
        }
    }
}
