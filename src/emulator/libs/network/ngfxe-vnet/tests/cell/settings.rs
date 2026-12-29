// SPDX-License-Identifier: MPL-2.0

//! The settings sent over the air, and none without the internet.

use super::*;

/// With the internet option on, the operator's settings are queued at the first registration and held by the service
/// centre's wait for [`WELCOME_S`], not paged for a pump before; then all go on one connection, each part an 8-bit
/// SMS-DELIVER from the operator's short code on its own transaction, with the ports (49999 from 0xC002) and
/// concatenation in its user data header, TP-More-Messages-to-Send clear on all but the last. A text message held
/// meanwhile goes first on the same connection. The wait is no try. A save during it (the sections `net` and `net.ota`
/// as they ever were) loads into a network built the same way, which pages at the same pump.
#[test]
fn test_settings_to_ms() {
    use ngfxe_vnet::ota::{self, Settings, SettingsFormat, WELCOME_S};
    let cell = VnetCell {
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&cell));
    t.register_ms(false, true);
    let o = t.n.ota.as_deref().expect("the option builds the service");
    assert_eq!(
        (o.welcomed, o.n_sent, o.q_n),
        (true, 1, 2),
        "queued at the registration: the settings take two messages"
    );
    let at = t.n.sc_retry_at;
    assert_eq!(at, WELCOME_S * 26_000_000, "held 15 s after the registration");
    assert_eq!(t.n.page_left, 0, "not paged for");

    // a save during the wait: the twin pages at the same pump
    let mut twin = Vnet::new(&NetConfig::new(cell, 26_000_000));
    let sn = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap();
    let sa = ngfxe_emu_state::save(ota::state::SECTION.name, t.n.ota.as_deref_mut().unwrap()).unwrap();
    ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut twin, &sn).unwrap();
    ngfxe_emu_state::load(ota::state::SECTION.name, twin.ota.as_deref_mut().unwrap(), &sa).unwrap();
    assert_eq!(twin.ota, t.n.ota);
    for n in [&mut t.n, &mut twin] {
        n.pump(&mut t.fx, at - 1);
        assert_eq!(n.page_left, 0, "not paged a pump before its time");
        n.pump(&mut t.fx, at);
        assert_eq!(
            (n.page_left, n.sc_retry_at, n.sc_tries),
            (PAGE_TRIES, 0, 0),
            "paged for them at their time, no try counted"
        );
    }
    assert_eq!(twin.ota, t.n.ota);
    let want = ota::message(&Settings::of(&cell), SettingsFormat::Browser, 0, b"001010123456789");

    let part = |tpdu: &[u8], seq: u8, more: bool| -> Vec<u8> {
        assert_eq!(
            tpdu[0],
            if more { 0x40 } else { 0x44 },
            "SMS-DELIVER, TP-MMS {}, TP-UDHI",
            if more { "clear" } else { "set" }
        );
        let mut num = [0u8; 24];
        let a = sms::addr_decode(&tpdu[1..], true, &mut num) as usize;
        assert_eq!(cstr(&num), ota::SENDER);
        let k = 1 + a;
        assert_eq!(&tpdu[k..k + 2], &[0x00, sms::DCS_8BIT_CLASS1], "TP-PID, TP-DCS");
        let ud = &tpdu[k + 10..];
        assert_eq!(usize::from(tpdu[k + 9]), ud.len(), "TP-UDL counts octets");
        assert_eq!(
            &ud[..12],
            &[11, 0x05, 0x04, 0xC3, 0x4F, 0xC0, 0x02, 0x00, 0x03, 0x00, 0x02, seq]
        );
        ud[12..].to_vec()
    };

    // a text message arrives before the page is answered: it goes first, on the same connection
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    let tpdus = t.ms_take_batch(51 * 43 + 5, 3);
    assert_eq!(
        tpdus[0][0], 0x00,
        "the text message's SMS-DELIVER, more messages waiting"
    );
    let mut data = part(&tpdus[1], 1, true);
    data.extend_from_slice(&part(&tpdus[2], 2, false));
    assert_eq!(data, want.pdu, "the parts carry the push, in order");
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, o.n_delivered, o.n_refused, o.in_flight), (0, 2, 0, -1));
    assert_eq!((t.n.mt_n, t.n.n_sms_mt, t.n.page_left), (0, 1, 0));
    roundtrip(&mut t);

    // the host's event sends them again, in the format it names
    assert!(t.n.settings_to_ms(&mut t.fx, Some(SettingsFormat::Prov(ota::prov::Sec::NetwPin))));
    assert_eq!(t.n.ota.as_deref().unwrap().n_sent, 2);
    assert_eq!(
        t.n.ota.as_deref().unwrap().q[0].ud[3..5],
        [0x0B, 0x84],
        "to the push port"
    );
}

/// A save taken in the middle of a delivery on one connection (the first part taken, the second's CP-DATA on its way)
/// loads into a network built the same way, which finishes it as the unbroken one: the same TPDUs, the same sections.
#[test]
fn a_save_in_the_middle_of_a_delivery_finishes_the_same() {
    use ngfxe_vnet::ota;
    let run = |swap: bool| -> (Vec<Vec<u8>>, Vec<u8>, Vec<u8>) {
        let mut t = welcomed(26_000_000_000);
        let mut fn_ = t.ms_sms_connect(51 * 43 + 5);
        let mut tpdus = vec![t.ms_sms_one(&mut fn_, 0, None)];
        if swap {
            let cell = t.n.cell;
            let mut twin = Vnet::new(&NetConfig::new(cell, 26_000_000));
            let net = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap();
            let o = ngfxe_emu_state::save(ota::state::SECTION.name, t.n.ota.as_deref_mut().unwrap()).unwrap();
            ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut twin, &net).unwrap();
            ngfxe_emu_state::load(ota::state::SECTION.name, twin.ota.as_deref_mut().unwrap(), &o).unwrap();
            t.n = twin;
        }
        tpdus.push(t.ms_sms_one(&mut fn_, 1, None));
        t.ms_sms_release(&mut fn_);
        let net = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap();
        let o = ngfxe_emu_state::save(ota::state::SECTION.name, t.n.ota.as_deref_mut().unwrap()).unwrap();
        (tpdus, net, o)
    };
    let (unbroken, broken) = (run(false), run(true));
    assert_eq!(unbroken.0.len(), 2);
    assert!(
        unbroken == broken,
        "the restored network finishes the delivery as the unbroken one"
    );
}

/// The settings' network, its phone registered and its clock at `now`, past the welcome's time: its welcome's two
/// messages queued and paged for.
fn welcomed(now: u64) -> T {
    let cell = VnetCell {
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&cell));
    t.register_ms(false, true);
    let _ = t.n.clock(now);
    assert!(now >= t.n.sc_retry_at);
    t.n.pump(&mut t.fx, now);
    assert_eq!((t.n.ota.as_deref().unwrap().q_n, t.n.page_left), (2, PAGE_TRIES));
    t
}

/// A phone not ready for messages refuses a part with RP cause 111: the service centre keeps it at the head of its queue
/// and tries again after 30 s, 60 s and 120 s, paging for nothing meanwhile but a text message, which goes as ever. A
/// part taken then is followed by the next on the same connection; one refused after the third try is dropped, and the
/// next goes on a new page.
#[test]
fn a_part_refused_by_a_phone_not_ready_is_tried_again() {
    use ngfxe_vnet::ota::RP_NOT_READY;
    let hz = 26_000_000u64;
    let mut now = 1_000 * hz;
    let held = |t: &T| {
        let o = t.n.ota.as_deref().unwrap();
        (o.q_n, o.n_delivered, o.n_refused)
    };
    for taken_at in 1..=SC_RETRY_S.len() + 1 {
        let mut t = welcomed(now);
        let first = t.n.ota.as_deref().unwrap().q[0];
        let mut mf = 43;
        for (k, s) in SC_RETRY_S.iter().enumerate().take(taken_at) {
            t.ms_answer_sms(51 * mf + 5, Some(RP_NOT_READY));
            mf += 40;
            let o = t.n.ota.as_deref().unwrap();
            assert_eq!((o.q[0], o.in_flight), (first, -1), "try {}: the part held", k + 1);
            assert_eq!(held(&t), (2, 0, k as u32 + 1));
            assert_eq!(t.n.sc_retry_at, now + s * hz, "its next try due");
            assert!(!t.n.mnrf && t.n.page_left == 0, "and no page before it");
            roundtrip(&mut t);
            if k == 0 {
                // a text message meanwhile: delivered, the part still waiting
                assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
                assert_eq!(t.ms_take_sms(51 * mf + 5)[0], 0x04, "the text message's SMS-DELIVER");
                mf += 40;
                assert_eq!((t.n.mt_n, t.n.n_sms_mt, t.n.page_left), (0, 1, 0));
                assert_eq!(t.n.sc_retry_at, now + s * hz, "its next try due as before");
            }
            t.n.pump(&mut t.fx, now + s * hz - 1);
            assert_eq!(t.n.page_left, 0, "not a step before its time");
            now += s * hz;
            let _ = t.n.clock(now);
            t.n.pump(&mut t.fx, now);
            assert_eq!((t.n.page_left, t.n.sc_tries), (PAGE_TRIES, k as u32 + 1), "paged again");
        }
        if taken_at > SC_RETRY_S.len() {
            t.ms_answer_sms(51 * mf + 5, Some(RP_NOT_READY));
            assert_eq!(held(&t), (1, 0, 4), "refused after the third try: dropped");
            assert_eq!(t.n.page_left, PAGE_TRIES, "the next part on a new page");
        } else {
            let tpdus = t.ms_take_batch(51 * mf + 5, 2);
            assert_eq!((tpdus[0][0], tpdus[1][0]), (0x40, 0x44), "TP-MMS clear on the first");
            assert_eq!(
                held(&t),
                (0, 2, taken_at as u32),
                "taken, the next on the same connection"
            );
            assert_eq!(t.n.page_left, 0, "nothing left to page for");
        }
        assert_eq!((t.n.sc_retry_at, t.n.sc_tries), (0, 0));
    }
}

/// A part refused with another cause is dropped at once (95, semantically incorrect message), and settings asked for end
/// the wait for one refused as not ready.
#[test]
fn another_refusal_drops_the_part_and_new_settings_end_a_wait() {
    use ngfxe_vnet::ota::RP_NOT_READY;
    let mut t = welcomed(26_000_000_000);
    t.ms_answer_sms(51 * 43 + 5, Some(95));
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!(
        (o.q_n, o.n_refused, t.n.sc_retry_at, t.n.page_left),
        (1, 1, 0, PAGE_TRIES)
    );
    t.ms_answer_sms(51 * 83 + 5, Some(RP_NOT_READY));
    assert!(t.n.sc_retry_at != 0 && t.n.page_left == 0);
    assert!(t.n.settings_to_ms(&mut t.fx, None));
    assert_eq!((t.n.sc_retry_at, t.n.page_left), (0, PAGE_TRIES));
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 3, "the part waiting, then the new two");
}

/// Without the internet option there is no settings service, and settings are refused.
#[test]
fn test_no_settings_without_the_internet() {
    let mut t = T::fresh(None);
    assert!(t.n.ota.is_none());
    t.register_ms(false, true);
    assert!(!t.n.settings_to_ms(&mut t.fx, None));
    assert_eq!(t.n.mt_n, 0);
    assert_eq!(t.n.page_left, 0, "nothing to page for");
}

/// The pushes the service centre holds, each reassembled from its parts' user data without the header, with the port
/// the header names.
fn held(n: &Vnet) -> Vec<(u16, Vec<u8>)> {
    let o = n.ota.as_deref().expect("the service");
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for p in &o.q[..o.q_n as usize] {
        let ud = &p.ud[..usize::from(p.len)];
        cur.extend_from_slice(&ud[1 + usize::from(ud[0])..]);
        if p.seq == p.of {
            out.push((u16::from_be_bytes([ud[3], ud[4]]), core::mem::take(&mut cur)));
        }
    }
    out
}

/// A network of `cell` for `handset`.
fn network(cell: VnetCell, handset: ngfxe_vnet::Handset) -> T {
    T::with(&NetConfig {
        handset,
        ..NetConfig::new(cell, 26_000_000)
    })
}

/// Whether document `d` names application `app` (`APPID`, code page 1).
fn names_app(d: &[u8], app: &[u8]) -> bool {
    use ngfxe_vnet::ota::prov;
    let mut x = vec![0x87, prov::attr1::NAME_APPID, prov::attr::VALUE, 0x03];
    x.extend_from_slice(app);
    x.push(0);
    d.windows(x.len()).any(|w| w == x)
}

/// Whether document `d` names the browser, the MMS client and the push-to-talk client.
fn apps(d: &[u8]) -> (bool, bool, bool) {
    (names_app(d, b"w2"), names_app(d, b"w4"), names_app(d, b"w9002"))
}

/// Settings asked for before the phone first registers are signed for its number once it has told it: they are, octet for
/// octet, those asked for afterwards. Whatever else is held stays as it is, and so do settings signed by the user's PIN.
#[test]
fn settings_asked_for_before_the_phone_registers_are_signed_for_it() {
    use ngfxe_vnet::ota::{Carry, Handset, SettingsFormat, Takes, prov::Sec};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        settings: false,
        ..VnetCell::default()
    };
    let cp = Handset {
        takes: Some(Takes::Cp),
        ..Handset::default()
    };
    let asked = |before: bool| {
        let mut t = network(cell, cp);
        if !before {
            t.register_ms(false, true);
        }
        assert!(t.n.carry_to_ms(&mut t.fx, Carry::Internet));
        assert!(t.n.service_to_ms(&mut t.fx, false, "http://wap.operator/", "News"));
        assert!(t.n.settings_to_ms(&mut t.fx, Some(SettingsFormat::Cp(Sec::UserPin))));
        let unsigned = held(&t.n);
        if before {
            t.register_ms(false, true);
        }
        (unsigned, held(&t.n))
    };
    let ((early, signed), (_, after)) = (asked(true), asked(false));
    assert_eq!((signed.len(), &signed), (3, &after));
    let same: Vec<bool> = early.iter().zip(&signed).map(|(a, b)| a == b).collect();
    assert_eq!(same, [false, true, true]);
}

/// Settings named by what they carry go in the phone's form: client provisioning as one document to the push port
/// naming the browser (`w2`) and, as the set carries them, the MMS client (`w4`) and the push-to-talk client
/// (`w9002`); the OTA settings format as a message each to 49999 (browser, then MMS). `all` with the client, the
/// service and the MMSC is `cp-mms`'s document byte for byte; a phone of unknown form gets the network's default.
#[test]
fn test_settings_by_what_they_carry() {
    use ngfxe_vnet::ota::{self, Carry, Handset, Settings, SettingsFormat, Takes, browser, prov};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        poc: true,
        ..VnetCell::default()
    };
    let s = Settings::of(&cell);
    let cp = |h: Handset, c: Carry| {
        let mut t = network(cell, h);
        assert!(t.n.carry_to_ms(&mut t.fx, c), "{c:?}");
        let m = held(&t.n);
        assert_eq!(m.len(), 1, "{c:?}: one document");
        assert_eq!(m[0].0, prov::PORT);
        m[0].1.clone()
    };
    let ptt = Handset {
        takes: Some(Takes::Cp),
        poc: true,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    assert_eq!(apps(&cp(ptt, Carry::Internet)), (true, false, false));
    assert_eq!(apps(&cp(ptt, Carry::Mms)), (true, true, false));
    assert_eq!(apps(&cp(ptt, Carry::Ptt)), (true, false, true));
    let all = cp(ptt, Carry::All);
    assert_eq!(apps(&all), (true, true, true));
    assert_eq!(all, ota::message(&s, SettingsFormat::CpMms, 0, b"").pdu, "cp-mms's");
    let no_client = Handset {
        takes: Some(Takes::Cp),
        poc: false,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    assert_eq!(apps(&cp(no_client, Carry::All)), (true, true, false));
    let mut t = network(cell, no_client);
    assert!(!t.n.carry_to_ms(&mut t.fx, Carry::Ptt));
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 0);

    let ota_phone = Handset {
        takes: Some(Takes::Ota),
        poc: false,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    for (h, c, want) in [
        (ota_phone, Carry::Internet, vec![SettingsFormat::Browser]),
        (ota_phone, Carry::Mms, vec![SettingsFormat::OtaMms]),
        (
            ota_phone,
            Carry::All,
            vec![SettingsFormat::Browser, SettingsFormat::OtaMms],
        ),
        (
            Handset::default(),
            Carry::All,
            vec![SettingsFormat::Browser, SettingsFormat::OtaMms],
        ),
    ] {
        let mut t = network(cell, h);
        assert!(t.n.carry_to_ms(&mut t.fx, c), "{h:?} {c:?}");
        let expect: Vec<(u16, Vec<u8>)> = want
            .iter()
            .enumerate()
            .map(|(i, f)| (browser::PORT, ota::message(&s, *f, i as u8, b"").pdu))
            .collect();
        assert_eq!(held(&t.n), expect, "{h:?} {c:?}");
        assert_eq!(t.n.ota.as_deref().unwrap().n_sent, want.len() as u32);
    }
    let mut t = network(cell, ota_phone);
    assert!(
        !t.n.carry_to_ms(&mut t.fx, Carry::Ptt),
        "no push-to-talk in the OTA format"
    );
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 0);
}

/// Whether document `d` holds the string `x` whole: an inline string and its end (WAP-192 §5.8.4.1).
fn holds(d: &[u8], x: &str) -> bool {
    let x = [&[0x03], x.as_bytes(), &[0]].concat();
    d.windows(x.len()).any(|w| w == x)
}

/// A phone that lists an access point for each part of the document gets a name for each: the network's own for the
/// direct one, the logical proxy's and the MMS client's with an ending. In as many short messages as without. Any other
/// phone's document stays as it was, octet for octet, and names them all alike.
#[test]
fn test_each_part_has_a_name_of_its_own_where_the_phone_lists_them() {
    use ngfxe_vnet::ota::{Carry, Handset, Takes};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let sent = |takes: Takes, c: Carry| {
        let h = Handset {
            takes: Some(takes),
            poc: false,
            mail: false,
            stream: false,
            port_wait_s: 0,
            first_settings_s: 0,
            sync: false,
            sync_alone: false,
        };
        let mut t = network(cell, h);
        assert!(t.n.carry_to_ms(&mut t.fx, c), "{c:?}");
        let m = held(&t.n);
        assert_eq!(m.len(), 1, "{c:?}: one document");
        (m[0].1.clone(), t.n.ota.as_deref().unwrap().q_n)
    };
    let names = |d: &[u8]| ["ngfxe", "ngfxe Web", "ngfxe MMS"].map(|n| holds(d, n));
    let (named, parts) = sent(Takes::CpByName, Carry::All);
    assert_eq!(names(&named), [true; 3]);
    assert_eq!(apps(&named), (true, true, false));
    let (internet, _) = sent(Takes::CpByName, Carry::Internet);
    assert_eq!(names(&internet), [true, true, false], "no MMS client, no name for one");
    // the proxy's access point alone: the same but for the mark of the other, a `parm` of three octets
    let marks = |d: &[u8]| {
        use ngfxe_vnet::ota::prov::{attr, tag};
        d.windows(3)
            .filter(|x| *x == [tag::PARM | 0x80, attr::NAME_INTERNET, 0x01])
            .count()
    };
    let (through, _) = sent(Takes::CpThroughProxy, Carry::All);
    assert_eq!((marks(&named), marks(&through)), (1, 0));
    assert_eq!((names(&through), apps(&through)), (names(&named), apps(&named)));
    let (alike, as_many) = sent(Takes::Cp, Carry::All);
    assert_eq!(parts, as_many);
    assert_eq!(names(&alike), [true, false, false]);
    assert_eq!(
        ngfxe_digest::sha256_hex(&alike).to_string(),
        "aa88df2d2b2724631f8c121b42469f7db411d7a9be8c3c62e68c57897ea50bfc",
        "the document of a phone that lists none of them"
    );
}

/// The streaming player's access point goes to a phone that takes it, on a network with the streaming server, with
/// everything else and in no message of its own.
#[test]
fn test_the_streaming_players_settings() {
    use ngfxe_vnet::ota::{Carry, Handset, OTA_Q, Takes, prov};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        poc: true,
        mail: true,
        stream: true,
        ..VnetCell::default()
    };
    let phone = Handset {
        takes: Some(Takes::CpByName),
        poc: true,
        mail: true,
        stream: true,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    let sent = |cell: VnetCell, h: Handset, c: Carry| {
        let mut t = network(cell, h);
        assert!(t.n.carry_to_ms(&mut t.fx, c), "{c:?}");
        let m = held(&t.n);
        assert_eq!(m.len(), 1, "{c:?}: one document");
        assert_eq!(m[0].0, prov::PORT);
        (m[0].1.clone(), t.n.ota.as_deref().unwrap().q_n as usize)
    };
    let carries = |d: &[u8]| ["554", "ngfxe Streaming"].map(|x| holds(d, x));
    let (all, parts) = sent(cell, phone, Carry::All);
    assert_eq!((carries(&all), apps(&all)), ([true; 2], (true, true, true)));
    assert!(holds(&all, "143"), "the mail program's beside it");
    assert!(parts <= OTA_Q, "{parts} short messages");
    // a phone that lists no part by name: the set's name
    let (all, _) = sent(
        cell,
        Handset {
            takes: Some(Takes::Cp),
            ..phone
        },
        Carry::All,
    );
    assert_eq!(carries(&all), [true, false]);
    // not with one kind alone, nor to a phone that takes none, nor from a network without the server
    for (cell, h, c) in [
        (cell, phone, Carry::Internet),
        (cell, phone, Carry::Mail),
        (cell, Handset { stream: false, ..phone }, Carry::All),
        (VnetCell { stream: false, ..cell }, phone, Carry::All),
    ] {
        let (d, _) = sent(cell, h, c);
        assert_eq!(carries(&d), [false; 2], "{h:?} {c:?}");
    }
}

/// The mail program's settings go to a phone that takes them, on a network with the mail service: two applications on
/// the set's access point under one provider, the server to send by with the phone's address and the one to fetch from
/// with the mailbox's user. In everything too, whole in what the service centre holds, and nowhere else.
#[test]
fn test_the_mail_programs_settings() {
    use ngfxe_vnet::ota::{Carry, Handset, OTA_Q, Takes, prov};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        mail: true,
        sync: false,
        ..VnetCell::default()
    };
    let phone = Handset {
        takes: Some(Takes::CpByName),
        poc: false,
        mail: true,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    let sent = |cell: VnetCell, h: Handset, c: Carry| {
        let mut t = network(cell, h);
        assert!(t.n.carry_to_ms(&mut t.fx, c), "{c:?}");
        let m = held(&t.n);
        assert_eq!(m.len(), 1, "{c:?}: one document");
        assert_eq!(m[0].0, prov::PORT);
        (m[0].1.clone(), t.n.ota.as_deref().unwrap().q_n as usize)
    };
    let carries = |d: &[u8]| ["25", "143", "mail.operator", "ngfxe E-mail"].map(|x| holds(d, x));
    let (mail, _) = sent(cell, phone, Carry::Mail);
    assert_eq!(carries(&mail), [true; 4]);
    assert_eq!(apps(&mail), (true, false, false));
    // the phone's own address, by the name it has no token for: name="FROM" value="phone@operator"
    let from = [
        &[0x87, prov::attr::NAME, 0x03][..],
        b"FROM\0",
        &[prov::attr::VALUE, 0x03],
        b"phone@operator\0\x01",
    ]
    .concat();
    assert_eq!(mail.windows(from.len()).filter(|w| *w == from).count(), 1);
    // each server's address in its application, and for a phone that finds it nowhere else inside an APPADDR: four octets
    // more a server, and nothing but that
    let addr = [
        &[0x87, prov::attr1::NAME_ADDR, prov::attr::VALUE, 0x03][..],
        b"mail.operator\0\x01",
    ]
    .concat();
    let within = [&[0xC6, prov::attr1::TYPE_APPADDR, 0x01][..], &addr, b"\x01"].concat();
    let count = |d: &[u8], x: &[u8]| d.windows(x.len()).filter(|w| *w == x).count();
    let form = |takes| {
        let (d, _) = sent(
            cell,
            Handset {
                takes: Some(takes),
                ..phone
            },
            Carry::Mail,
        );
        (count(&d, &addr), count(&d, &within), d.len())
    };
    assert_eq!((count(&mail, &addr), count(&mail, &within)), (2, 0));
    let plain = form(Takes::Cp);
    assert_eq!((plain.0, plain.1), (2, 0));
    assert_eq!(form(Takes::CpAppAddr), (2, 2, plain.2 + 8));
    let (all, parts) = sent(cell, phone, Carry::All);
    assert_eq!((carries(&all), apps(&all)), ([true; 4], (true, true, false)));
    assert!(parts <= OTA_Q, "{parts} short messages");
    // with the push-to-talk client's beside them, the most a phone takes, still in one set
    let every = Handset {
        takes: Some(Takes::CpAppAddr),
        poc: true,
        ..phone
    };
    let (all, parts) = sent(VnetCell { poc: true, ..cell }, every, Carry::All);
    // (named as the set is, without the ending of a phone that takes it by name)
    assert_eq!(
        (carries(&all), apps(&all)),
        ([true, true, true, false], (true, true, true))
    );
    assert!(parts <= OTA_Q, "{parts} short messages");
    // a phone that takes none, and a network without the service: everything as before, the mail settings refused
    for (cell, h) in [
        (cell, Handset { mail: false, ..phone }),
        (VnetCell { mail: false, ..cell }, phone),
    ] {
        let (all, _) = sent(cell, h, Carry::All);
        assert_eq!(carries(&all), [false; 4]);
        let mut t = network(cell, h);
        assert!(!t.n.carry_to_ms(&mut t.fx, Carry::Mail));
        assert_eq!(t.n.ota.as_deref().unwrap().q_n, 0);
    }
}

/// The Sync program's settings go to a phone that takes them, on a network with the Sync service: one application with
/// the service's address and its stores, each store's address before its media type, as the 7610 reads them: contacts
/// and the calendar, and notes for a phone that isn't a Series 60 one.
#[test]
fn test_the_sync_programs_settings() {
    use ngfxe_vnet::ota::{Carry, Handset, OTA_Q, Takes, prov};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        mail: true,
        sync: true,
        ..VnetCell::default()
    };
    let phone = Handset {
        takes: Some(Takes::CpByName),
        poc: false,
        mail: true,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: true,
        sync_alone: false,
    };
    let sent = |cell: VnetCell, h: Handset, c: Carry| {
        let mut t = network(cell, h);
        assert!(t.n.carry_to_ms(&mut t.fx, c), "{c:?}");
        let m = held(&t.n);
        assert_eq!(m.len(), 1, "{c:?}: one document");
        (m[0].1.clone(), t.n.ota.as_deref().unwrap().q_n as usize)
    };
    let carries = |d: &[u8]| ["w5", "http://sync.operator/", "ngfxe Sync"].map(|x| holds(d, x));
    let (sync, _) = sent(cell, phone, Carry::Sync);
    assert_eq!(carries(&sync), [true; 3]);
    assert!(!holds(&sync, "143"), "nothing of the mail program's");
    let store = |uri: &str, kind: &str| {
        let parm = |name: u8, v: &str| [&[0x87, name, prov::attr::VALUE, 0x03][..], v.as_bytes(), &[0, 0x01]].concat();
        [parm(prov::attr1::NAME_URI, uri), parm(prov::attr1::NAME_AACCEPT, kind)].concat()
    };
    for (uri, kind) in [("contacts", "text/x-vcard"), ("calendar", "text/x-vcalendar")] {
        let s = store(uri, kind);
        assert_eq!(sync.windows(s.len()).filter(|w| *w == s).count(), 1, "{uri}");
    }
    let notes = store("notes", "text/plain");
    let names_notes = |d: &[u8]| d.windows(notes.len()).any(|w| w == notes);
    assert!(!names_notes(&sync));
    let plain = Handset {
        takes: Some(Takes::Cp),
        ..phone
    };
    assert!(names_notes(&sent(cell, plain, Carry::Sync).0));
    let (all, parts) = sent(cell, phone, Carry::All);
    assert_eq!(carries(&all), [true; 3]);
    assert!(holds(&all, "mail.operator"));
    assert!(parts <= OTA_Q, "{parts} short messages");
    // one that has to be made ready first: by themselves alone
    let alone = Handset {
        sync_alone: true,
        ..phone
    };
    assert_eq!(sent(cell, alone, Carry::Sync).0, sync);
    assert_eq!(carries(&sent(cell, alone, Carry::All).0), [false; 3]);
    // a phone that takes none, and a network without the service
    for (cell, h) in [
        (cell, Handset { sync: false, ..phone }),
        (VnetCell { sync: false, ..cell }, phone),
    ] {
        let (all, _) = sent(cell, h, Carry::All);
        assert_eq!(carries(&all), [false; 3]);
        let mut t = network(cell, h);
        assert!(!t.n.carry_to_ms(&mut t.fx, Carry::Sync));
        assert_eq!(t.n.ota.as_deref().unwrap().q_n, 0);
    }
}

/// What the network lacks is not sent: without GPRS there is no MMSC (`mms` refused, `all` the internet settings
/// alone), without the service no push-to-talk settings; a set the service centre cannot hold whole is not queued.
#[test]
fn test_settings_by_what_they_carry_on_a_network_without() {
    use ngfxe_vnet::ota::{Carry, Handset, Takes, prov};
    let ptt = Handset {
        takes: Some(Takes::Cp),
        poc: true,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    let bare = VnetCell {
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let mut t = network(bare, ptt);
    assert!(!t.n.carry_to_ms(&mut t.fx, Carry::Mms), "no MMSC");
    assert!(!t.n.carry_to_ms(&mut t.fx, Carry::Ptt), "no service");
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 0);
    assert!(t.n.carry_to_ms(&mut t.fx, Carry::All));
    let m = held(&t.n);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].0, prov::PORT);
    assert_eq!(apps(&m[0].1), (true, false, false));

    // the OTA format's two messages, four parts, where the service centre has room for two
    let cell = VnetCell { gprs: true, ..bare };
    let mut t = network(
        cell,
        Handset {
            takes: Some(Takes::Ota),
            poc: false,
            mail: false,
            stream: false,
            port_wait_s: 0,
            first_settings_s: 0,
            sync: false,
            sync_alone: false,
        },
    );
    assert!(t.n.carry_to_ms(&mut t.fx, Carry::Internet));
    assert!(t.n.carry_to_ms(&mut t.fx, Carry::Internet));
    assert!(t.n.carry_to_ms(&mut t.fx, Carry::Mms));
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 6);
    assert!(!t.n.carry_to_ms(&mut t.fx, Carry::All), "four parts, room for two");
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 6, "none of them queued");
}

/// After the first registration the operator sends every setting the phone takes, in its form: to the 5140's (with
/// the client) on a GPRS cell with the service, one document naming the browser, the MMS client and the push-to-talk
/// client, `cp-mms`'s byte for byte; to the 6610i's, the browser and MMS settings, a message each; to the 6220's, the
/// document without the client's; to the 2300's, which has no browser, nothing.
#[test]
fn test_the_welcome_is_what_the_phone_takes() {
    use ngfxe_vnet::ota::{self, Handset, Settings, SettingsFormat, Takes, browser, prov};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        poc: true,
        ..VnetCell::default()
    };
    let imsi = b"001010123456789";
    let s = Settings::of(&cell);
    let welcome = |h: Handset| {
        let mut t = network(cell, h);
        t.register_ms(false, true);
        let o = t.n.ota.as_deref().unwrap();
        assert!(o.welcomed);
        let m = held(&t.n);
        assert_eq!(o.n_sent, m.len() as u32);
        m
    };
    let cp = |poc| Handset {
        takes: Some(Takes::Cp),
        poc,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    let m = welcome(cp(true));
    assert_eq!(m, [(prov::PORT, ota::message(&s, SettingsFormat::CpMms, 0, imsi).pdu)]);
    assert_eq!(apps(&m[0].1), (true, true, true));
    let m = welcome(cp(false));
    assert_eq!(m.len(), 1);
    assert_eq!(apps(&m[0].1), (true, true, false), "no client: none of the service's");
    let m = welcome(Handset {
        takes: Some(Takes::Ota),
        poc: false,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    });
    assert_eq!(
        m,
        [
            (browser::PORT, ota::message(&s, SettingsFormat::Browser, 0, imsi).pdu),
            (browser::PORT, ota::message(&s, SettingsFormat::OtaMms, 1, imsi).pdu)
        ]
    );
    // a phone of unknown form: the network's default internet settings alone
    assert_eq!(
        welcome(Handset::default()),
        [(browser::PORT, ota::message(&s, SettingsFormat::Browser, 0, imsi).pdu)]
    );
    // a phone without a browser: nothing
    assert!(
        welcome(Handset {
            takes: Some(Takes::Nothing),
            poc: false,
            mail: false,
            stream: false,
            port_wait_s: 0,
            first_settings_s: 0,
            sync: false,
            sync_alone: false,
        })
        .is_empty()
    );
}

/// A phone that has had the operator's settings ([`VnetCell::settings`] off) gets none by itself, however long it waits.
/// Asked for, they go at once, byte for byte those of the welcome.
#[test]
fn a_phone_that_has_had_the_settings_gets_them_only_when_asked_for() {
    use ngfxe_vnet::ota::{Carry, Handset, Takes, WELCOME_S};
    let new = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let h = Handset {
        takes: Some(Takes::Cp),
        poc: false,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    let mut first = network(new, h);
    first.register_ms(false, true);
    let sent = held(&first.n);
    assert_eq!(sent.len(), 1, "a new phone: one message, by itself");

    let mut t = network(VnetCell { settings: false, ..new }, h);
    let n_sent = |t: &T| t.n.ota.as_deref().unwrap().n_sent;
    t.register_ms(false, true);
    assert_eq!((held(&t.n).len(), n_sent(&t), t.n.sc_retry_at), (0, 0, 0));
    let late = 4 * WELCOME_S * 26_000_000;
    let _ = t.n.clock(late);
    t.n.pump(&mut t.fx, late);
    assert_eq!((held(&t.n).len(), t.n.page_left), (0, 0), "nothing held, no page");
    assert!(t.n.carry_to_ms(&mut t.fx, Carry::All));
    assert_eq!(
        (held(&t.n), n_sent(&t), t.n.page_left),
        (sent, 1, PAGE_TRIES),
        "asked for"
    );
}

/// The settings are due to a phone until it has taken them whole, not until they are sent ([`Vnet::settings_due`]): not
/// registered yet, held for it, one part of two taken, or every part refused. Due again while some it was sent on
/// request are held. An MMS notification held for it is none of them, a phone without a browser is due none, and a
/// network without the internet does not say. What it says is what a save holds.
#[test]
fn the_settings_are_due_until_the_phone_has_taken_them() {
    use ngfxe_vnet::ota::{Handset, OtaPart, Takes};
    let cell = VnetCell {
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let due = |t: &T| t.n.settings_due();
    assert_eq!(due(&T::fresh(Some(&cell))), Some(true), "new, not registered");
    let mut t = welcomed(26_000_000_000);
    assert_eq!(due(&t), Some(true), "held for it");
    let mut fn_ = t.ms_sms_connect(51 * 43 + 5);
    let _ = t.ms_sms_one(&mut fn_, 0, None);
    assert_eq!(t.n.ota.as_deref().unwrap().n_delivered, 1);
    assert_eq!(due(&t), Some(true), "one part of two taken");
    let saved = ngfxe_emu_state::save(ngfxe_vnet::ota::state::SECTION.name, t.n.ota.as_deref_mut().unwrap()).unwrap();
    let _ = t.ms_sms_one(&mut fn_, 1, None);
    t.ms_sms_release(&mut fn_);
    assert_eq!(due(&t), Some(false), "taken whole");
    let mut twin = Vnet::new(&NetConfig::new(
        VnetCell {
            settings: false,
            ..cell
        },
        26_000_000,
    ));
    assert_eq!(twin.settings_due(), Some(false), "a phone that has had them");
    ngfxe_emu_state::load(
        ngfxe_vnet::ota::state::SECTION.name,
        twin.ota.as_deref_mut().unwrap(),
        &saved,
    )
    .unwrap();
    assert_eq!(twin.settings_due(), Some(true), "back to a save from before");
    // on request
    assert!(t.n.settings_to_ms(&mut t.fx, None));
    assert_eq!(due(&t), Some(true));

    // refused, every part
    let mut t = welcomed(26_000_000_000);
    t.ms_answer_sms(51 * 43 + 5, Some(95));
    t.ms_answer_sms(51 * 83 + 5, Some(95));
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, o.n_delivered, o.n_refused), (0, 0, 2));
    assert_eq!(due(&t), Some(true), "none of it taken");

    // an MMS notification held for a phone that has had its settings
    let push = ngfxe_vnet::mms::push(0, b"\x8C\x82");
    let mut part = OtaPart {
        seq: 1,
        of: 1,
        len: push.pdu.len() as u8 + 1,
        ..OtaPart::default()
    };
    part.ud[1..=push.pdu.len()].copy_from_slice(&push.pdu);
    let mut t = T::fresh(Some(&VnetCell {
        settings: false,
        ..cell
    }));
    let o = t.n.ota.as_deref_mut().unwrap();
    (o.q[0], o.q_n) = (part, 1);
    assert_eq!(due(&t), Some(false), "a notification is no setting");

    let nothing = Handset {
        takes: Some(Takes::Nothing),
        poc: false,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync: false,
        sync_alone: false,
    };
    assert_eq!(due(&network(cell, nothing)), Some(false), "no browser");
    assert_eq!(due(&T::fresh(None)), None, "no internet");
}

/// The host's script names settings by what they carry as it names a form (`--settings-in STEP:mms`); an unknown name
/// gets the network's default form.
#[test]
fn test_settings_named_in_the_script() {
    use ngfxe_emu_core::surface::HostKind;
    use ngfxe_vnet::ota::{Handset, Takes, browser, prov};
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let mut t = network(
        cell,
        Handset {
            takes: Some(Takes::Cp),
            poc: false,
            mail: false,
            stream: false,
            port_wait_s: 0,
            first_settings_s: 0,
            sync: false,
            sync_alone: false,
        },
    );
    for (at, name) in [(100u64, "mms"), (200, "nonsense")] {
        let e = HostEv {
            at,
            kind: HostKind::Settings,
            text: String::from(name),
            ..HostEv::default()
        };
        t.n.host_add(&e).unwrap();
    }
    t.n.pump(&mut t.fx, 300);
    let m = held(&t.n);
    assert_eq!(m.len(), 2);
    assert_eq!(
        (m[0].0, apps(&m[0].1)),
        (prov::PORT, (true, true, false)),
        "the MMS settings in the phone's form"
    );
    assert_eq!(m[1].0, browser::PORT, "the network's own");
}

/// A phone with a Sync program that takes the OTA settings format gets that program's settings as a message of their
/// own to port 49996, behind the others with all of them; a phone without the program, or a network without the
/// service, has the messages it had.
#[test]
fn the_sync_settings_of_the_older_form_are_a_message_of_their_own() {
    use ngfxe_vnet::ota::{self, Carry, Handset, Settings, SettingsFormat, Takes, browser, syncset};
    let cell = |sync| VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        sync,
        ..VnetCell::default()
    };
    let phone = |sync| Handset {
        takes: Some(Takes::Ota),
        poc: false,
        mail: false,
        stream: false,
        port_wait_s: 0,
        first_settings_s: 0,
        sync,
        sync_alone: false,
    };
    let s = Settings::of(&cell(true));
    let all = [
        (browser::PORT, SettingsFormat::Browser),
        (browser::PORT, SettingsFormat::OtaMms),
        (syncset::PORT, SettingsFormat::OtaSync),
    ];
    for (service, program, carry, want) in [
        (true, true, Carry::Sync, &all[2..]),
        (true, true, Carry::All, &all[..]),
        (true, false, Carry::All, &all[..2]),
        (false, true, Carry::All, &all[..2]),
        (true, false, Carry::Sync, &all[..0]),
        (false, true, Carry::Sync, &all[..0]),
    ] {
        let mut t = network(cell(service), phone(program));
        assert_eq!(
            t.n.carry_to_ms(&mut t.fx, carry),
            !want.is_empty(),
            "{service} {program} {carry:?}"
        );
        let want: Vec<(u16, Vec<u8>)> = (0u8..)
            .zip(want)
            .map(|(i, (port, f))| (*port, ota::message(&s, *f, i, b"").pdu))
            .collect();
        assert_eq!(held(&t.n), want, "{service} {program} {carry:?}");
    }
}
