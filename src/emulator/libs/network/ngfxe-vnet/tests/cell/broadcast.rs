// SPDX-License-Identifier: MPL-2.0

//! Cell broadcast: SI4's announcement, the pages on the CBCH, the subchannel no phone is given, what the host's script
//! puts on the air, and the section.

use super::*;

use ngfxe_bts::Network as _;
use ngfxe_gsm::cbs;
use ngfxe_vnet::NetSection;

fn on() -> VnetCell {
    VnetCell {
        broadcast: true,
        ..VnetCell::default()
    }
}

/// The CBCH's block in multiframe `mf` (its subchannel 2 starts at frame 8).
fn block(t: &mut T, mf: u32) -> [u8; 23] {
    let mut b = [0u8; 23];
    let (tn, sub) = (t.n.cell.sdcch_tn, cbs::SUBCHANNEL);
    assert!(t.dl(UmChan::Sdcch, tn, sub, mf * 51 + 8, &mut b));
    b
}

/// The page whose first block goes in multiframe `mf`, its four blocks numbered as they are to be.
fn page(t: &mut T, mf: u32) -> Vec<u8> {
    assert_eq!(mf % 8, 0);
    let mut p = Vec::new();
    for (n, ty) in [0x20, 0x21, 0x22, 0x33].into_iter().enumerate() {
        let b = block(t, mf + n as u32);
        assert_eq!(b[0], ty);
        p.extend_from_slice(&b[1..]);
    }
    p
}

/// A page's text in the default alphabet, without the carriage returns that fill it.
fn read(p: &[u8]) -> String {
    let mut o = [0u8; 200];
    ie::gsm7_unpack(&p[6..], 0, 93, &mut o);
    String::from_utf8_lossy(cstr(&o)).trim_end_matches('\r').to_owned()
}

/// SI4 names the CBCH where the cell has one, before its rest octets, and is what it was where it has none.
#[test]
fn si4_announces_the_channel() {
    let si4 = |t: &mut T| {
        let mut b = [0u8; 23];
        // TC 3: SI4 on the BCCH
        assert!(t.dl(UmChan::Bcch, 0, 0, 51 * 3 + 2, &mut b));
        assert_eq!(b[..3], [b[0], 0x06, 0x1C]);
        b
    };
    let (a, b) = (si4(&mut T::fresh(None)), si4(&mut T::fresh(Some(&on()))));
    assert_eq!(a[0], 0x31, "L2 pseudo length 12");
    assert_eq!(b[0], 0x41, "L2 pseudo length 16");
    assert_eq!(a[1..13], b[1..13]);
    // SDCCH/8 with its CBCH on subchannel 2, TN 1; TSC 5, no hopping, ARFCN 62
    assert_eq!(b[13..17], [0x64, 0x51, 0xA0, 0x3E]);
    assert_eq!(a[13..19], b[17..23], "the rest octets");
}

/// The area's name goes from the start, again and again; the extended channel's turns hold nothing.
#[test]
fn the_area_is_on_the_air_from_the_start() {
    let mut t = T::fresh(Some(&on()));
    for mf in [0, 8, 16] {
        let p = page(&mut t, mf);
        assert_eq!(p[2..6], [0x00, 50, 0x0F, 0x11]);
        assert_eq!(read(&p), "Area 1");
        for ext in 4..8 {
            let b = block(&mut t, mf + ext);
            assert!(b[0] == 0x2F && b[1..].iter().all(|&o| o == 0x2B), "a null message");
        }
    }
    assert_eq!(t.n.broadcast.as_deref().unwrap().n_pages, 3);
    roundtrip(&mut t);
}

/// The host's script puts a text on a topic: its pages go in turn with the area's; a second text on the topic takes its
/// place and is a new message to the phone.
#[test]
fn a_text_from_the_script_goes_in_turn() {
    let mut t = T::fresh(Some(&on()));
    let long = "Roads are closed today. ".repeat(5);
    let long = long.trim_end();
    let mut e = HostEv {
        at: 100,
        kind: HostKind::Broadcast { topic: 40 },
        text: String::from(long),
        ..HostEv::default()
    };
    e.from[..2].copy_from_slice(b"en");
    t.n.host_add(&e).unwrap();
    t.n.pump(&mut t.fx, 300);
    let area = page(&mut t, 0);
    let (one, two) = (page(&mut t, 8), page(&mut t, 16));
    assert_eq!(read(&area), "Area 1");
    assert_eq!(
        (&one[2..6], &two[2..6]),
        (&[0, 40, 0x01, 0x12][..], &[0, 40, 0x01, 0x22][..])
    );
    assert_eq!(one[..2], two[..2], "one message");
    assert_eq!(read(&one) + &read(&two), long);
    assert_eq!(page(&mut t, 24), area, "and the area again");

    assert!(t.n.broadcast_put(&mut t.fx, 40, "", "Open"));
    let again: Vec<_> = (4..6).map(|k| page(&mut t, 8 * k)).collect();
    let new = again.iter().find(|p| p[3] == 40).unwrap();
    assert_eq!(read(new), "Open");
    assert_ne!(new[..2], one[..2], "a new serial number");
    twin_of(&mut t.n);
    roundtrip(&mut t);
}

/// A network built the same way with `n`'s section, which saves the same octets.
fn twin_of(n: &mut Vnet) -> T {
    let mut twin = T::fresh(Some(&on()));
    let of = |n: &mut Vnet| n.broadcast.take().unwrap();
    let (mut a, mut b) = (of(n), of(&mut twin.n));
    round_trip_bytes(ngfxe_vnet::broadcast::SECTION.name, &mut *a, &mut *b);
    (n.broadcast, twin.n.broadcast) = (Some(a), Some(b));
    twin
}

/// A page is on the air to its end though its text is taken off meanwhile, over a snapshot too.
#[test]
fn a_page_is_not_cut_in_two() {
    let mut t = T::fresh(Some(&on()));
    let whole = page(&mut t, 0);
    let first = [block(&mut t, 8), block(&mut t, 9)];
    assert!(t.n.broadcast_put(&mut t.fx, 50, "", "Area 2"));
    let mut twin = twin_of(&mut t.n);
    let rest = [block(&mut twin, 10), block(&mut twin, 11)];
    let got: Vec<u8> = first.iter().chain(&rest).flat_map(|b| b[1..].to_vec()).collect();
    assert_eq!(got, whole);
    assert_eq!(read(&page(&mut twin, 16)), "Area 2");
}

/// What no broadcast holds, and anything in a cell without the channel.
#[test]
fn a_broadcast_the_cell_does_not_send() {
    let mut t = T::fresh(Some(&on()));
    assert!(!t.n.broadcast_put(&mut t.fx, 1000, "", "Open"));
    assert!(!t.n.broadcast_put(&mut t.fx, 40, "EN", "Open"));
    assert!(!t.n.broadcast_put(&mut t.fx, 40, "", " "));
    assert!(!t.n.broadcast_put(&mut t.fx, 40, "", &"x".repeat(1396)));
    assert!(t.n.broadcast_put(&mut t.fx, 40, "", &"x".repeat(1395)));
    let mut t = T::fresh(None);
    assert!(!t.n.broadcast_put(&mut t.fx, 40, "", "Open"));
    let mut b = [0u8; 23];
    assert!(!t.dl(UmChan::Sdcch, 1, 2, 8, &mut b), "no channel, nothing on it");
}

/// Eight phones' accesses are given the SDCCH/8's other seven subchannels.
#[test]
fn no_phone_is_given_the_channel() {
    let mut t = T::fresh(Some(&on()));
    let mut given = Vec::new();
    let mut b = [0u8; 23];
    for k in 0..8u32 {
        let (fn_, ra) = (51 * (20 + 6 * k) + 5, 0xE0 | k as u8);
        t.rach(62, fn_, ra);
        if t.find_ia(ra, fn_, &mut b) {
            given.push((b[4] >> 3) & 7);
        }
    }
    assert_eq!(given, [0, 1, 3, 4, 5, 6, 7]);
}

/// A snapshot of a version without the channel has no section for it: the cell starts with its area's name.
#[test]
fn a_snapshot_may_lack_the_section() {
    let t = T::fresh(Some(&on()));
    let keys: Vec<_> = (0..16)
        .filter(|&k| NetSection::of_key(k) == Some(NetSection::Broadcast))
        .collect();
    assert_eq!(keys.len(), 1);
    assert!(t.n.may_lack(keys[0]));
}
