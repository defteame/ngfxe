// SPDX-License-Identifier: MPL-2.0

//! Position requests: the network's request as a phone reads it, and each answer a phone gives (24.030 s4.1).

use super::services::{PR, Phone, both_round_trip};
use super::*;

use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_gsm::lcs::Notice;
use ngfxe_gsm::ss::{self, Ber, op};
use ngfxe_vnet::NetSection;
use ngfxe_vnet::position::Fate;

/// The request's parameter for Taxi with the notice `n`.
fn taxi(n: u8) -> [u8; 21] {
    [
        0x30, 0x13, 0x80, 1, n, 0xA1, 3, 0x80, 1, 0, 0xA3, 9, 0x80, 1, 0x0F, 0x82, 4, 0xD4, 0x30, 0x3E, 0x0D,
    ]
}

/// The phone, paged for a request from `who` and connected; the request's number and parameter.
fn requested(p: &mut Phone, who: &str, notice: Notice) -> (u8, Vec<u8>) {
    assert!(p.t.n.position_to_ms(&mut p.t.fx, who, notice));
    assert_ne!(p.t.n.page_left, 0);
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    p.rach += 51 * 40;
    let (ty, id, what, arg) = p.asked();
    assert_eq!((ty, p.flag, what), (0x3B, 8, op::LOCATION_NOTIFICATION), "REGISTER");
    (id, arg)
}

/// The phone's RELEASE COMPLETE with `component`; the network's line.
fn answered(p: &mut Phone, component: &Ber) -> Vec<String> {
    p.t.lines();
    let mut m = [0u8; 251];
    let n = ss::message(p.flag, 0x2A, component.done().unwrap(), &mut m);
    p.say(&m[..n]);
    p.released();
    p.t.lines()
}

/// The result of request `id` with `answer`.
fn result(id: u8, answer: Option<u8>) -> Ber {
    let mut b = Ber::default();
    if let Some(a) = answer {
        b.tlv(0x80, &[a]);
    }
    b.wrap(0x30, 0);
    b.result(id, op::LOCATION_NOTIFICATION)
}

/// The person allows it, refuses it, or is only told; each ends the dialogue and the connection.
#[test]
fn the_phone_answers() {
    let mut p = Phone::new();
    assert_eq!(p.t.n.status().position, Fate::None);
    for (notice, n, answer, line, fate) in [
        (Notice::AskElseNo, 2, Some(1), "allowed on the phone", Fate::Allowed),
        (Notice::AskElseYes, 1, Some(0), "refused on the phone", Fate::Refused),
        (Notice::Tell, 0, None, "shown by the phone", Fate::Shown),
    ] {
        let (id, arg) = requested(&mut p, "Taxi", notice);
        assert_eq!(arg, taxi(n));
        assert_eq!(p.t.n.status().position, Fate::Waits);
        assert_eq!(
            answered(&mut p, &result(id, answer)),
            [format!("NET  position request: {line}")]
        );
        assert_eq!(p.t.n.status().position, fate);
    }
}

/// An asker with a number goes as one, and by the number as the name.
#[test]
fn a_number_asks() {
    let mut p = Phone::new();
    let (id, arg) = requested(&mut p, "+15551234", Notice::Tell);
    let number = [0xA2, 7, 0x80, 5, 0x91, 0x51, 0x55, 0x21, 0x43];
    let at = arg.windows(9).position(|w| w == number).expect("the number");
    let name = &arg[at + number.len()..];
    assert_eq!((name[0], &name[2..6]), (0xA3, &[0x80, 1, 0x0F, 0x82][..]));
    let mut text = [0u8; ss::USSD_UTF8];
    ss::packed_text(&name[7..], 0, &mut text);
    assert!(text.starts_with(b"+15551234\0"));
    answered(&mut p, &result(id, None));
}

/// A phone that can't says so, with an error or as an operation it does not know.
#[test]
fn a_phone_that_does_not_take_it() {
    let mut p = Phone::new();
    let (id, _) = requested(&mut p, "Taxi", Notice::Tell);
    assert_eq!(
        answered(&mut p, &Ber::error(id, 21)),
        ["NET  position request: the phone does not take it (error 21)"]
    );
    assert_eq!(p.t.n.status().position, Fate::NotTaken);
    let (id, _) = requested(&mut p, "Taxi", Notice::Tell);
    assert_eq!(
        answered(&mut p, &Ber::reject(id, 1)),
        ["NET  position request: the phone does not know it"]
    );
}

/// The phone's answer to a page, whose classmark 2 says its software takes no request.
const NONE: [u8; 16] = {
    let mut m = PR;
    m[6] &= !0x20;
    m
};

/// The phone says by its classmark whether it takes a request. One already on its way to a phone that then says no is
/// not sent; after that none goes, until the phone says otherwise.
#[test]
fn the_classmark_decides() {
    let mut p = Phone::new();
    assert_eq!(p.t.n.status().takes_positions, None, "nothing heard yet");
    assert!(
        p.t.n.position_to_ms(&mut p.t.fx, "Taxi", Notice::Tell),
        "so it is asked"
    );
    p.t.lines();
    p.t.ms_access(0x80, p.rach, &NONE, &mut p.fn_);
    p.rach += 51 * 40;
    let no = "not sent, the phone's software takes none";
    assert_eq!(p.t.lines(), [format!("NET  position request: {no}")]);
    p.released(); // no request: the connection ends at once
    assert_eq!(p.t.n.status().position, Fate::NotTaken);
    assert_eq!(p.t.n.status().takes_positions, Some(false));

    assert!(!p.t.n.position_to_ms(&mut p.t.fx, "Taxi", Notice::Tell));
    assert_eq!(p.t.n.page_left, 0);
    assert_eq!(
        p.t.lines(),
        [format!("NET  position request for the phone from Taxi: {no}")]
    );

    assert!(p.t.n.ussd_to_ms(&mut p.t.fx, "hello", false), "a service message goes");
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    assert_eq!(p.t.n.status().takes_positions, Some(true));
}

/// The network's part of a snapshot that holds what the phone said.
struct Said<'a>(&'a mut Vnet);

impl Visit for Said<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(NetSection::Position, v);
    }
}

/// What the phone said is kept in a snapshot; one from before it was kept has nothing heard.
#[test]
fn a_snapshot_keeps_the_classmark() {
    let mut p = Phone::new();
    let (id, _) = requested(&mut p, "Taxi", Notice::Tell);
    answered(&mut p, &result(id, None));
    let (net, said) = (ngfxe_vnet::SECTION.name, NetSection::Position.leaf().name);
    let before = ngfxe_emu_state::save(net, &mut p.t.n).unwrap();
    let kept = ngfxe_emu_state::save(said, &mut Said(&mut p.t.n)).unwrap();

    let mut twin = Vnet::new(&NetConfig::new(p.t.n.cell, 26_000_000));
    ngfxe_emu_state::load(net, &mut twin, &before).unwrap();
    assert_eq!(twin.status().takes_positions, None);
    ngfxe_emu_state::load(said, &mut Said(&mut twin), &kept).unwrap();
    assert_eq!(twin.status().takes_positions, Some(true));
    assert_eq!(twin.status().position, Fate::Shown);
}

/// A network without the services asks no phone.
#[test]
fn without_the_services() {
    assert_eq!(T::fresh(None).n.status().takes_positions, Some(false));
}

/// Nobody answers: after 20 s the network ends it and takes the default the request came with; a page without an answer
/// drops the request.
#[test]
fn nobody_answers() {
    let mut p = Phone::new();
    for (notice, line, fate) in [
        (Notice::AskElseNo, "which refuses it", Fate::NobodyRefused),
        (Notice::AskElseYes, "which allows it", Fate::NobodyAllowed),
    ] {
        requested(&mut p, "Taxi", notice);
        p.t.lines();
        p.t.n.now += 19 * 26_000_000;
        p.t.n.pump(&mut p.t.fx, 1);
        assert!(p.t.lines().is_empty(), "19 s: still waiting");
        p.t.n.now += 2 * 26_000_000;
        p.t.n.pump(&mut p.t.fx, 1);
        assert_eq!(
            p.t.lines(),
            [format!("NET  position request: no answer from the phone, {line}")]
        );
        assert_eq!(p.t.n.status().position, fate);
        assert!(p.end().is_empty());
    }

    assert!(p.t.n.position_to_ms(&mut p.t.fx, "Taxi", Notice::Tell));
    p.t.lines();
    let (mut b, mut f) = ([0u8; 23], 51 * 800 + 36);
    while p.t.n.page_left != 0 {
        p.t.dl(UmChan::Ccch, 0, 6, f, &mut b);
        f += 51;
    }
    assert_eq!(
        p.t.lines(),
        [
            "NET  paging unanswered: the phone is not reachable",
            "NET  position request dropped: the phone did not answer"
        ]
    );
    assert_eq!(p.t.n.status().position, Fate::Unreached);
}

/// During a call the request goes on the call's channel, no page before it, and the call stays.
#[test]
fn a_request_during_a_call() {
    let mut p = Phone::new();
    p.in_a_call();
    assert!(p.t.n.position_to_ms(&mut p.t.fx, "Taxi", Notice::AskElseNo));
    assert_eq!(p.t.n.page_left, 0);
    let (ty, id, what, arg) = p.asked();
    assert_eq!((ty, what, arg), (0x3B, op::LOCATION_NOTIFICATION, taxi(2).to_vec()));
    p.t.lines();
    let mut m = [0u8; 251];
    let n = ss::message(p.flag, 0x2A, result(id, Some(1)).done().unwrap(), &mut m);
    p.say(&m[..n]);
    assert_eq!(p.t.lines(), ["NET  position request: allowed on the phone"]);
    assert_eq!(p.t.n.call.state, CallState::Active);
}

/// A request held for the phone, and one it is asked about, are kept in a snapshot.
#[test]
fn a_snapshot_keeps_it() {
    let mut p = Phone::new();
    assert!(p.t.n.position_to_ms(&mut p.t.fx, "Taxi", Notice::AskElseYes));
    both_round_trip(&mut p.t);
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    p.asked();
    both_round_trip(&mut p.t);
}
