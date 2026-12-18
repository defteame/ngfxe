// SPDX-License-Identifier: MPL-2.0

//! `net` round trips, mid-run and after a whole session, and the host's script they keep apart.

use ngfxe_vnet::{BadEvent, HOST_MAX};

use super::*;

#[test]
fn test_state_roundtrip() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15550199", "hello"));
    let past = HostEv {
        at: 1000,
        kind: HostKind::Hangup,
        ..HostEv::default()
    };
    let next = HostEv {
        at: 9_000_000,
        kind: HostKind::Hangup,
        ..HostEv::default()
    };
    t.n.host_add(&past).unwrap();
    t.n.host_add(&next).unwrap();
    t.n.pump(&mut t.fx, 4096); // the first has happened
    assert_eq!(t.n.host_i, 1);
    let mut twin = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
    // the restored run's script: the same two events
    twin.host_add(&past).unwrap();
    twin.host_add(&next).unwrap();
    round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
    assert_eq!(twin.host_i, 1);
    let mut tfx = Effects::default();
    let mut diff = 0;
    for fn_ in 51 * 20..51 * 60u32 {
        let (mut a, mut b) = ([0u8; 23], [0u8; 23]);
        let sub = ((fn_ % 51) / 5) as u8;
        let blk = t.block(UmChan::Ccch, 0, sub, fn_);
        let ga = t.n.dl(&mut t.fx, &blk, &mut a);
        let gb = twin.dl(&mut tfx, &blk, &mut b);
        if ga != gb || (ga && a != b) {
            diff += 1;
        }
    }
    assert_eq!(diff, 0);
    assert_eq!(twin.n_page, t.n.n_page);
    assert_eq!(twin.mt_n, t.n.mt_n);
}

/// After registration, two held text messages and a call to the phone, `net` loads into a twin and saves back byte for
/// byte, its length the v5 layout's.
#[test]
fn the_section_round_trips_after_a_whole_session() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "one"));
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "two"));
    assert!(t.n.call_to_ms(&mut t.fx, b"+15551234"));
    let mut twin = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
    let bytes = round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
    assert_eq!(twin.mt, t.n.mt);
    assert_eq!(twin.call, t.n.call);
    assert_eq!(twin.sub, t.n.sub);
    assert_eq!(twin.ded, t.n.ded);
    // The v5 layout's sizes: the cell's 16 facts, its 3 fact_bytes (length and hash) and the 2 clock facts; a LAPDm
    // link 2,347 octets, a channel 73 + two links; the subscriber 21, the call 49, a held message 183; paging and the
    // RP reference; the service centre's wait (the flag 1, the next try 8, the tries 4); the packet side 239 with
    // nothing queued (V(A) 1, the two bitmaps 16, the tries 1 and the resent blocks 4 included); the marks,
    // `host_through`, `now` and the 15 counters.
    let lapdm = 2347;
    let ded = 73 + 2 * lapdm;
    let want = (18 * 8 + 3 * 16)
        + 4
        + 4
        + 9 * ded
        + 4
        + 21
        + 49
        + (4 + 2 * 183)
        + 4
        + 1
        + (1 + 8 + 4)
        + 4
        + 239
        + 4
        + 8
        + 8
        + 60;
    assert_eq!(bytes.len(), want);
    assert_eq!(want, 43_888);
}

/// A load refuses an enum value past its variants with the message every section uses, naming the field: here the
/// call's state as 12, one past RELEASE's 11.
#[test]
fn an_enum_value_past_its_variants_is_refused_naming_its_field() {
    let mut t = T::fresh(None);
    let null = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap();
    t.n.call.state = CallState::Release;
    let release = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap();
    let at: Vec<usize> = (0..null.len()).filter(|&i| null[i] != release[i]).collect();
    assert_eq!(at.len(), 1, "the call's state alone differs, in one octet");
    let mut bad = release;
    bad[at[0]] = 12;
    let mut twin = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
    let e = ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut twin, &bad).unwrap_err();
    assert_eq!(
        e.why,
        "section net: field `n->call.state` reads 12, which is not one of its values"
    );
}

/// The script holds a fixed number of events. Those that have fired make room for new ones, the oldest first, so a
/// phone takes any number of texts in a session; events still to come are never dropped.
#[test]
fn a_fired_event_makes_room_for_a_new_one() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let hangup = |at| HostEv {
        at,
        kind: HostKind::Hangup,
        ..HostEv::default()
    };
    for k in 0..3 * HOST_MAX as u64 {
        t.n.host_add(&hangup(1000 * k)).unwrap();
        t.n.pump(&mut t.fx, 1000 * k);
        assert_eq!(t.n.host_i, t.n.host_n, "event {k} has fired");
    }
    let last = 1000 * 3 * HOST_MAX as u64;
    for k in 0..HOST_MAX as u64 {
        t.n.host_add(&hangup(last + k)).unwrap();
    }
    assert_eq!((t.n.host_i, t.n.host_n as usize), (0, HOST_MAX), "all still to come");
    assert_eq!(t.n.host_add(&hangup(last)), Err(BadEvent));
    t.n.pump(&mut t.fx, last);
    assert!(t.n.host_add(&hangup(last + 100)).is_ok());
    let at: Vec<u64> = t.n.host[..t.n.host_n as usize].iter().map(|e| e.at).collect();
    let mut want: Vec<u64> = (1..HOST_MAX as u64).map(|k| last + k).collect();
    want.push(last + 100);
    assert_eq!(at, want);
    assert_eq!(t.n.host_i, 0);
}
