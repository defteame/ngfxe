// SPDX-License-Identifier: MPL-2.0

//! A board's links as the machine drives them: routing, latencies, the order of arrivals, the rate check, refusals and
//! the sections.

use ngfxe_emu_core::{LinkItem, Links, NodeId, PortId, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_links::{BoardLinks, End, Latency, LinkSpec, LinksError, UartEnd};

/// A character at 1 Mbit/s with ten bits a frame, on a 2.34 GHz master: 10 µs.
const CHAR: u32 = 23_400;

const CMT: NodeId = NodeId(0);
const APE: NodeId = NodeId(1);

fn at(node: NodeId, port: u8) -> End {
    End {
        node,
        port: PortId(port),
    }
}

/// The 9500's shape: a UART with flow lines, a delayed net and a PCM link between two nodes.
fn board() -> Vec<LinkSpec> {
    vec![
        LinkSpec::Uart {
            id: "xbus",
            name: "XBUS",
            a: UartEnd {
                node: CMT,
                data: PortId(0),
                rts: Some(PortId(1)),
                cts: Some(PortId(2)),
            },
            b: UartEnd {
                node: APE,
                data: PortId(0),
                rts: Some(PortId(1)),
                cts: Some(PortId(2)),
            },
            least_char: Latency {
                ticks: u64::from(CHAR),
                basis: "the test's 1 Mbit/s",
            },
            flow: Latency {
                ticks: 2_340,
                basis: "the test's 1 µs [S]",
            },
        },
        LinkSpec::Net {
            id: "purx",
            name: "PURX",
            from: at(CMT, 3),
            to: at(APE, 3),
            latency: Latency {
                ticks: 1_000_000,
                basis: "the test's",
            },
        },
        LinkSpec::Pcm {
            id: "xabus",
            name: "XABUS",
            a: at(CMT, 4),
            b: at(APE, 4),
            latency: Latency {
                ticks: 300_000,
                basis: "the test's",
            },
        },
    ]
}

fn due(l: &mut BoardLinks, to: NodeId, now: u64) -> Vec<(PortId, LinkItem)> {
    let mut out = Vec::new();
    l.take_due(to, Time(now), &mut out);
    out
}

#[test]
fn a_character_arrives_its_line_time_after_it_was_sent() {
    let mut l = BoardLinks::new(2, &board()).expect("the board's links");
    assert_eq!(l.count(), 3);
    assert_eq!(l.lookahead(CMT, APE), Time(2_340), "the flow lines are the quickest");
    assert_eq!(l.lookahead(APE, CMT), Time(2_340));
    assert_eq!(l.lookahead(CMT, CMT), Time::NEVER, "no link from a node to itself");
    assert_eq!(l.next_due(APE), Time::NEVER);
    l.send(CMT, PortId(0), Time(1_000), LinkItem::char(0x41, CHAR))
        .expect("sent");
    assert_eq!(l.next_due(APE), Time(1_000 + u64::from(CHAR)));
    assert_eq!(l.next_due(CMT), Time::NEVER);
    assert!(due(&mut l, APE, 1_000 + u64::from(CHAR) - 1).is_empty());
    assert_eq!(
        due(&mut l, APE, 1_000 + u64::from(CHAR)),
        [(PortId(0), LinkItem::char(0x41, CHAR))]
    );
    assert_eq!(l.next_due(APE), Time::NEVER);
    // the other way, at a slower rate
    l.send(APE, PortId(0), Time(5_000), LinkItem::char(0x0D, 2 * CHAR))
        .expect("sent");
    assert_eq!(l.next_due(CMT), Time(5_000 + 2 * u64::from(CHAR)));
}

#[test]
fn levels_and_words_take_their_declared_latency() {
    let mut l = BoardLinks::new(2, &board()).expect("the board's links");
    l.send(APE, PortId(1), Time(10), LinkItem::Level(true)).expect("RTS");
    l.send(CMT, PortId(3), Time(20), LinkItem::Level(true)).expect("PURX");
    l.send(CMT, PortId(4), Time(30), LinkItem::Word(0x1234))
        .expect("a word");
    l.send(APE, PortId(4), Time(30), LinkItem::Word(0x5678))
        .expect("a word back");
    assert_eq!(
        due(&mut l, CMT, 2_350),
        [(PortId(2), LinkItem::Level(true))],
        "the APE's RTS at the CMT's CTS"
    );
    assert_eq!(due(&mut l, APE, 300_030), [(PortId(4), LinkItem::Word(0x1234))]);
    assert_eq!(due(&mut l, CMT, 300_030), [(PortId(4), LinkItem::Word(0x5678))]);
    assert_eq!(l.next_due(APE), Time(1_000_020));
    assert_eq!(due(&mut l, APE, 2_000_000), [(PortId(3), LinkItem::Level(true))]);
}

/// An analogue line carries words one way, each its latency later; a level on it, or a word back, is nobody's.
#[test]
fn an_analogue_line_carries_words_one_way() {
    let line = |id, port| LinkSpec::Line {
        id,
        name: "a receiver's output",
        from: at(CMT, port),
        to: at(APE, port),
        latency: Latency {
            ticks: 100,
            basis: "the test's",
        },
    };
    let mut l = BoardLinks::new(2, &[line("line-1", 7), line("line-2", 8)]).expect("the links");
    assert_eq!((l.lookahead(CMT, APE), l.lookahead(APE, CMT)), (Time(100), Time::NEVER));
    assert_eq!(l.rows()[0].kind, "line");
    assert!(l.sections().iter().all(|s| s.optional), "an older snapshot has none");
    l.send(CMT, PortId(7), Time(5), LinkItem::Word(0x101)).expect("a word");
    l.send(CMT, PortId(8), Time(6), LinkItem::Word(0x201)).expect("a word");
    l.send(APE, PortId(7), Time(6), LinkItem::Word(1)).expect("nobody's");
    assert!(l.send(CMT, PortId(7), Time(7), LinkItem::Level(true)).is_err());
    assert!(due(&mut l, CMT, 1_000).is_empty());
    assert_eq!(due(&mut l, APE, 105), [(PortId(7), LinkItem::Word(0x101))]);
    assert_eq!(due(&mut l, APE, 106), [(PortId(8), LinkItem::Word(0x201))]);
}

/// Items due at one time arrive by the time they were sent, then in the board's order of the links; on one wire, in
/// the order they were sent.
#[test]
fn arrivals_at_one_time_keep_a_fixed_order() {
    let mut l = BoardLinks::new(2, &board()).expect("the board's links");
    // all three due at 400_000: two words sent at 100_000 and the CMT's RTS sent at 397_660
    l.send(CMT, PortId(1), Time(397_660), LinkItem::Level(false))
        .expect("RTS");
    l.send(CMT, PortId(4), Time(100_000), LinkItem::Word(1))
        .expect("a word");
    l.send(CMT, PortId(4), Time(100_000), LinkItem::Word(2))
        .expect("a second word");
    let got = due(&mut l, APE, 400_000);
    assert_eq!(
        got,
        [
            (PortId(4), LinkItem::Word(1)),
            (PortId(4), LinkItem::Word(2)),
            (PortId(2), LinkItem::Level(false)),
        ]
    );
    // sent at one time and due at one time on two links: the board's order, whatever the order of the calls
    let nets = |first: &'static str| {
        let net = |id, port| LinkSpec::Net {
            id,
            name: id,
            from: at(CMT, port),
            to: at(APE, port),
            latency: Latency {
                ticks: 100,
                basis: "the test's",
            },
        };
        let mut n = BoardLinks::new(2, &[net("p", 5), net("q", 6)]).expect("two nets");
        for id in [first, if first == "p" { "q" } else { "p" }] {
            let port = if id == "p" { 5 } else { 6 };
            n.send(CMT, PortId(port), Time(50), LinkItem::Level(true))
                .expect("a level");
        }
        due(&mut n, APE, 150)
    };
    let p_first = nets("p");
    assert_eq!(
        p_first,
        [(PortId(5), LinkItem::Level(true)), (PortId(6), LinkItem::Level(true))]
    );
    assert_eq!(nets("q"), p_first, "not the order of the calls");
}

#[test]
fn the_rate_check_marks_a_character_the_receiver_samples_wrong() {
    let mut l = BoardLinks::new(2, &board()).expect("the board's links");
    // the APE has not told its character time: no check
    l.send(CMT, PortId(0), Time(0), LinkItem::char(1, 2 * CHAR))
        .expect("sent");
    assert_eq!(due(&mut l, APE, 50_000), [(PortId(0), LinkItem::char(1, 2 * CHAR))]);
    // told: 1 Mbit/s; a character at half the rate is a framing error, one at the rate is not
    l.send(APE, PortId(0), Time(60_000), LinkItem::CharTime(CHAR))
        .expect("told");
    assert_eq!(
        l.next_due(CMT),
        Time::NEVER,
        "the receiver's character time goes nowhere"
    );
    l.send(CMT, PortId(0), Time(60_000), LinkItem::char(2, 2 * CHAR))
        .expect("sent");
    l.send(CMT, PortId(0), Time(110_000), LinkItem::char(3, CHAR))
        .expect("sent");
    let got = due(&mut l, APE, 200_000);
    assert_eq!(
        got,
        [
            (
                PortId(0),
                LinkItem::Char {
                    data: 2,
                    ticks: 2 * CHAR,
                    flags: LinkItem::FRAMING
                }
            ),
            (PortId(0), LinkItem::char(3, CHAR)),
        ]
    );
    // off: no check
    l.send(APE, PortId(0), Time(200_000), LinkItem::CharTime(0))
        .expect("off");
    l.send(CMT, PortId(0), Time(200_000), LinkItem::char(4, 3 * CHAR))
        .expect("sent");
    assert_eq!(due(&mut l, APE, 300_000), [(PortId(0), LinkItem::char(4, 3 * CHAR))]);
}

#[test]
fn a_character_faster_than_declared_or_the_wrong_item_is_refused() {
    let mut l = BoardLinks::new(2, &board()).expect("the board's links");
    let e = l
        .send(CMT, PortId(0), Time(7), LinkItem::char(0x55, CHAR - 1))
        .expect_err("too fast");
    assert_eq!(
        e.why,
        "XBUS: a character of 23399 master ticks, sent at master tick 7; the link is declared for characters of at \
         least 23400 (the test's 1 Mbit/s)"
    );
    let e = l
        .send(CMT, PortId(4), Time(7), LinkItem::Level(true))
        .expect_err("a level on the PCM link");
    assert_eq!(
        e.why,
        "XABUS carries words from node 0's port 4, which sent Level(true)"
    );
    assert_eq!(l.next_due(APE), Time::NEVER, "nothing went in flight");
    // a port no link joins drops what it sends
    l.send(CMT, PortId(9), Time(7), LinkItem::Word(1)).expect("dropped");
    assert_eq!(l.next_due(APE), Time::NEVER);
}

#[test]
fn a_board_with_a_bad_link_is_refused() {
    let net = |id, from: End, to: End, ticks| LinkSpec::Net {
        id,
        name: "N",
        from,
        to,
        latency: Latency { ticks, basis: "" },
    };
    let refused = |specs: &[LinkSpec]| BoardLinks::new(2, specs).expect_err("refused");
    assert_eq!(
        refused(&[net("n", at(CMT, 0), at(APE, 0), 1)]),
        LinksError::Latency { link: "n", ticks: 1 }
    );
    assert_eq!(
        refused(&[net("n", at(CMT, 0), at(NodeId(2), 0), 9)]),
        LinksError::Node {
            link: "n",
            node: NodeId(2)
        }
    );
    assert_eq!(
        refused(&[net("n", at(CMT, 0), at(CMT, 1), 9)]),
        LinksError::Loop { link: "n" }
    );
    assert_eq!(
        refused(&[net("n", at(CMT, 0), at(APE, 0), 9), net("m", at(CMT, 0), at(APE, 1), 9)]),
        LinksError::Port {
            link: "m",
            end: at(CMT, 0)
        }
    );
    assert_eq!(
        refused(&[net("n", at(CMT, 0), at(APE, 0), 9), net("n", at(CMT, 1), at(APE, 1), 9)]),
        LinksError::Id { link: "n" }
    );
    let long = "a-link-id-of-thirty-five-bytes-long";
    assert_eq!(long.len(), 35);
    assert_eq!(
        refused(&[net(long, at(CMT, 0), at(APE, 0), 9)]),
        LinksError::Id { link: long }
    );
    assert_eq!(
        refused(&[net("n", at(CMT, 0), at(APE, 0), 0)]).to_string(),
        "link n: a latency of 0 master ticks; a link declares at least 2"
    );
    // a UART's data port both sends and receives, on its two wires
    assert!(BoardLinks::new(2, &board()).is_ok());
}

#[test]
fn what_is_in_flight_is_saved_and_loaded_back() {
    let mut l = BoardLinks::new(2, &board()).expect("the board's links");
    l.send(APE, PortId(0), Time(0), LinkItem::CharTime(CHAR)).expect("told");
    l.send(CMT, PortId(0), Time(10), LinkItem::char(0x7E, 2 * CHAR))
        .expect("sent");
    l.send(CMT, PortId(1), Time(20), LinkItem::Level(true)).expect("RTS");
    l.send(CMT, PortId(3), Time(30), LinkItem::Level(true)).expect("PURX");
    l.send(APE, PortId(4), Time(40), LinkItem::Word(0xCAFE))
        .expect("a word");
    let names: Vec<String> = l.sections().iter().map(|d| d.name.to_string()).collect();
    assert_eq!(names, ["link.xbus", "link.purx", "link.xabus"]);
    // the PCM link's alone may be missing, in a snapshot from before it was joined
    let optional: Vec<bool> = l.sections().iter().map(|d| d.optional).collect();
    assert_eq!(optional, [false, false, true]);
    let saved: Vec<Vec<u8>> = (0..3)
        .map(|i| {
            let mut s = Saver::new(&names[i]);
            l.visit_section(i, &mut s);
            s.finish().expect("saved")
        })
        .collect();
    let mut back = BoardLinks::new(2, &board()).expect("a fresh set");
    for (i, b) in saved.iter().enumerate() {
        let mut r = Loader::new(&names[i], b);
        back.visit_section(i, &mut r);
        assert_eq!(r.remaining(), 0);
        assert_eq!(r.into_error(), None);
    }
    back.loaded();
    for node in [CMT, APE] {
        assert_eq!(back.next_due(node), l.next_due(node));
        assert_eq!(due(&mut back, node, u64::MAX - 1), due(&mut l, node, u64::MAX - 1));
    }
    // a snapshot without the PCM link, into links with a word on its way: the word is gone, the rest is the snapshot's
    let mut old = BoardLinks::new(2, &board()).expect("a fresh set");
    old.send(CMT, PortId(4), Time(5), LinkItem::Word(0xBEEF))
        .expect("a word");
    for (i, b) in saved[..2].iter().enumerate() {
        old.visit_section(i, &mut Loader::new(&names[i], b));
    }
    old.loaded();
    assert_eq!(old.next_due(CMT), Time::NEVER);
    let got = due(&mut old, APE, u64::MAX - 1);
    assert!(
        got.len() == 3 && !got.iter().any(|(_, i)| matches!(i, LinkItem::Word(_))),
        "{got:?}"
    );
    // the XBUS alone: its flow line's level, and the receiver's character time came back too, so the slow character
    // is marked
    let mut again = BoardLinks::new(2, &board()).expect("a fresh set");
    let mut r = Loader::new(&names[0], &saved[0]);
    again.visit_section(0, &mut r);
    let got = due(&mut again, APE, u64::MAX - 1);
    assert_eq!(
        got,
        [
            (PortId(2), LinkItem::Level(true)),
            (
                PortId(0),
                LinkItem::Char {
                    data: 0x7E,
                    ticks: 2 * CHAR,
                    flags: LinkItem::FRAMING
                }
            )
        ]
    );
}

#[test]
fn a_section_out_of_order_is_refused() {
    let mut l = BoardLinks::new(2, &board()).expect("the board's links");
    l.send(CMT, PortId(3), Time(30), LinkItem::Level(true)).expect("PURX");
    l.send(CMT, PortId(3), Time(40), LinkItem::Level(false)).expect("PURX");
    let mut s = Saver::new("link.purx");
    l.visit_section(1, &mut s);
    let mut b = s.finish().expect("saved");
    // the count (4 bytes), then the first entry's due (8): make it later than the second's
    b[4..12].copy_from_slice(&u64::MAX.to_le_bytes());
    let mut back = BoardLinks::new(2, &board()).expect("a fresh set");
    let mut r = Loader::new("link.purx", &b);
    back.visit_section(1, &mut r);
    let e = r.into_error().expect("refused");
    assert_eq!(e.why, "section link.purx: a wire's items in flight are out of order");
}
