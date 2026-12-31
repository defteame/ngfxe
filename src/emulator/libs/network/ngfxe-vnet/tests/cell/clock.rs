// SPDX-License-Identifier: MPL-2.0

//! The network's clock set anew while the phone runs (`--time-in`): the phone in the network is told by MM INFORMATION
//! before the release of the connection it is paged for, or of the one it has (24.008 §4.3.6).

use super::messages::Halfway;
use super::services::{PR, Phone};
use super::*;

use ngfxe_emu_state::{Loader, Visit, save};
use ngfxe_gsm::ss::op;

/// 2027-03-04 05:06:07 UTC, in seconds after 2000-01-01.
const THEN: u64 = 857_451_967;
/// Its MM INFORMATION after the two names: the zone, +02:00; the universal time in it (24.008
/// §10.5.3.9); no daylight saving.
const TOLD: [u8; 13] = [
    0x46, 0x80, 0x47, 0x72, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x49, 0x01, 0x00,
];

/// The host sets the network's clock to `seconds` at +02:00, and the phone is paged for it.
fn given(t: &mut T, seconds: u64) {
    gives(t, seconds, true);
}

fn gives(t: &mut T, seconds: u64, page: bool) {
    let at = t.n.now;
    let kind = HostKind::Time {
        seconds,
        zone_q: 8,
        dst: 0,
        page,
    };
    t.n.host_add(&HostEv {
        at,
        kind,
        ..HostEv::default()
    })
    .unwrap();
    t.n.pump(&mut t.fx, at);
}

fn saved(t: &mut T) -> Vec<u8> {
    save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap()
}

fn load(t: &mut T, bytes: &[u8]) {
    let mut v = Loader::new(ngfxe_vnet::SECTION.name, bytes);
    t.n.visit(&mut v);
    assert!(v.into_error().is_none());
}

/// What follows the names in an MM INFORMATION.
fn time_of(l3: &[u8]) -> &[u8] {
    assert_eq!(l3[..2], [0x05, 0x32], "MM INFORMATION: {l3:02X?}");
    &l3[18..]
}

/// Paged, the phone is told the time the network has now, and released. Then it isn't paged again.
#[test]
fn the_phone_is_told_the_time_given_anew() {
    let mut p = Phone::new();
    given(&mut p.t, THEN - 2);
    assert_eq!(p.t.lines(), ["NET  the network's clock is set anew"]);
    assert_eq!(p.t.n.page_left, PAGE_TRIES);
    roundtrip(&mut p.t);
    p.t.waits(2_000);
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    let l3 = p.hear();
    assert_eq!(time_of(&l3), TOLD);
    p.released();
    assert_eq!(p.t.n.page_left, 0);
    // it registers again: the clock has gone on from there
    p.t.waits(1_000);
    p.t.ms_restarts(p.rach + 51 * 40);
    assert_eq!(p.t.n.page_left, 0);
}

/// A phone that isn't in the network hears it as it registers, and needs no page after.
#[test]
fn a_phone_that_registers_hears_it_then() {
    let mut p = Phone::new();
    p.t.n.sub.registered = false;
    given(&mut p.t, THEN);
    assert_eq!(p.t.n.page_left, 0);
    p.t.ms_restarts(p.rach);
    assert_eq!(p.t.n.page_left, 0, "told");
}

/// With `time=off` the network's own clock moves, and the phone hears nothing.
#[test]
fn a_network_that_sends_no_time_sends_none() {
    let mut p = Phone::new();
    p.t.n.cell.time = false;
    given(&mut p.t, THEN);
    assert_eq!(p.t.n.page_left, 0);
}

/// On a connection for something else the phone is told as that is over, not in its middle: here a text, whose own time
/// stamp was made before.
#[test]
fn it_waits_for_the_end_of_the_connection_the_phone_has() {
    let mut h = Halfway::taking(&VnetCell::default(), "Hello");
    given(&mut h.t, THEN);
    assert_eq!(h.t.n.page_left, 0, "it needs no page");
    h.hears_nothing(6);
    h.ends_the_text(None);
    let l3 = h.hears();
    assert_eq!(time_of(&l3)[..2], TOLD[..2]);
    assert_eq!(h.hears(), [0x06, 0x0D, 0x00], "CHANNEL RELEASE");
}

/// A page no phone answers is given up, and the time goes with the next connection.
#[test]
fn a_page_no_one_answers_leaves_it_for_the_next_connection() {
    let mut p = Phone::new();
    given(&mut p.t, THEN);
    p.t.n.page_left = 0; // given up
    p.connect();
    p.register(op::INTERROGATE_SS, &[0x30, 0x03, 0x04, 0x01, 0x21]);
    assert_eq!(p.hear()[..2], [0x8B, 0x2A], "RELEASE COMPLETE");
    let l3 = p.hear();
    assert_eq!(time_of(&l3)[..2], TOLD[..2]);
    p.released();
}

/// Without a page the phone hears it at the end of the connection it has next, whatever that was for, and once. Paged for
/// it later, it is told the time of then.
#[test]
fn a_time_it_is_not_paged_for_goes_with_its_next_connection() {
    let mut p = Phone::new();
    let due = |p: &Phone| p.t.n.status().time_due;
    assert!(!due(&p));
    gives(&mut p.t, THEN, false);
    assert_eq!(p.t.lines(), ["NET  the network's clock is set anew"]);
    p.t.waits(60_000);
    assert_eq!((p.t.n.page_left, due(&p)), (0, true));
    p.connect();
    p.register(op::INTERROGATE_SS, &[0x30, 0x03, 0x04, 0x01, 0x21]);
    assert_eq!(p.hear()[..2], [0x8B, 0x2A], "RELEASE COMPLETE");
    let l3 = p.hear();
    assert_eq!(time_of(&l3)[..2], TOLD[..2]);
    assert!(p.t.lines().iter().any(|l| l == "NET  the phone is told the time"));
    p.released();
    assert_eq!((p.t.n.page_left, due(&p)), (0, false));

    gives(&mut p.t, THEN + 3_600, false);
    given(&mut p.t, THEN + 3_700);
    assert_eq!((p.t.n.page_left, due(&p)), (PAGE_TRIES, true));
}

/// A run taken back to before the time was given has the clock of before, tells the phone nothing, and gives it anew
/// when it comes to that step again; one taken back to between the two tells the phone once more.
#[test]
fn a_run_taken_back_is_given_it_again() {
    let mut p = Phone::new();
    p.t.waits(1_000);
    let before = saved(&mut p.t);
    p.t.waits(10_000);
    let step = p.t.n.now;
    given(&mut p.t, THEN);
    let between = saved(&mut p.t);
    p.t.waits(1_000);
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    p.hear();
    p.released();
    assert!(p.t.n.host_i == 1 && p.t.n.page_left == 0);

    load(&mut p.t, &between);
    assert_eq!(p.t.n.page_left, PAGE_TRIES);
    p.rach += 51 * 40;
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    assert_eq!(time_of(&p.hear())[..2], TOLD[..2]);

    load(&mut p.t, &before);
    assert_eq!((p.t.n.host_i, p.t.n.page_left), (0, 0));
    p.t.ms_restarts(p.rach + 51 * 40); // on the old clock, in UTC: nothing new for it
    assert_eq!(p.t.n.page_left, 0);
    let _ = p.t.n.clock(step);
    p.t.n.pump(&mut p.t.fx, step);
    assert_eq!((p.t.n.host_i, p.t.n.page_left), (1, PAGE_TRIES), "at its step again");
}
