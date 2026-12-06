// SPDX-License-Identifier: MPL-2.0

//! The settings sent over the air, and none without the internet.

use super::*;

/// With the internet option on, the operator's settings go out after registration, one part per connection, each an
/// 8-bit SMS-DELIVER from the operator's short code with the ports (49999 from 0xC002) and concatenation in its user
/// data header. A text message held meanwhile goes first; `net.ota` round-trips half-way.
#[test]
fn test_settings_to_ms() {
    use ngfxe_vnet::ota::{self, Settings, SettingsFormat};
    let cell = VnetCell {
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&cell));
    t.register_ms(false, true);
    let o = t.n.ota.as_deref().expect("the option builds the service");
    assert!(o.welcomed && o.n_sent == 1);
    assert_eq!(o.q_n, 2, "the settings take two messages");
    let want = ota::message(&Settings::of(&cell), SettingsFormat::Browser, 0, b"001010123456789");

    let first = t.n.ota.as_ref().unwrap().q[0];
    let part = |tpdu: &[u8], seq: u8| -> Vec<u8> {
        assert_eq!(tpdu[0], 0x44, "SMS-DELIVER, no more messages, TP-UDHI");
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

    let tpdu = t.ms_take_sms(51 * 43 + 5);
    let mut data = part(&tpdu, 1);
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, o.n_delivered, o.in_flight), (1, 1, -1));
    assert_ne!(o.q[0], first, "the first part went");

    // half-way: `net.ota` round-trips and the twin holds the same
    let mut twin = Vnet::new(&NetConfig::new(cell, 26_000_000));
    let sa = ngfxe_emu_state::save(ota::state::SECTION.name, t.n.ota.as_deref_mut().unwrap()).unwrap();
    ngfxe_emu_state::load(ota::state::SECTION.name, twin.ota.as_deref_mut().unwrap(), &sa).unwrap();
    assert_eq!(twin.ota, t.n.ota);
    assert_eq!(
        ngfxe_emu_state::save(ota::state::SECTION.name, twin.ota.as_deref_mut().unwrap()).unwrap(),
        sa
    );

    // a text message arrives: it goes first, and is taken for itself
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", b"Hi"));
    let tpdu = t.ms_take_sms(51 * 83 + 5);
    assert_eq!(tpdu[0], 0x04, "the text message's SMS-DELIVER");
    assert_eq!((t.n.mt_n, t.n.n_sms_mt), (0, 1));
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 1, "the settings' part still held");

    let tpdu = t.ms_take_sms(51 * 123 + 5);
    data.extend_from_slice(&part(&tpdu, 2));
    assert_eq!(data, want.pdu, "the parts carry the push, in order");
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, o.n_delivered, o.n_refused), (0, 2, 0));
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
    };
    assert_eq!(apps(&cp(no_client, Carry::All)), (true, true, false));
    let mut t = network(cell, no_client);
    assert!(!t.n.carry_to_ms(&mut t.fx, Carry::Ptt));
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 0);

    let ota_phone = Handset {
        takes: Some(Takes::Ota),
        poc: false,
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

/// What the network lacks is not sent: without GPRS there is no MMSC (`mms` refused, `all` the internet settings
/// alone), without the service no push-to-talk settings; a set the service centre cannot hold whole is not queued.
#[test]
fn test_settings_by_what_they_carry_on_a_network_without() {
    use ngfxe_vnet::ota::{Carry, Handset, Takes, prov};
    let ptt = Handset {
        takes: Some(Takes::Cp),
        poc: true,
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
/// document without the client's.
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
        },
    );
    for (at, name) in [(100u64, &b"mms"[..]), (200, b"nonsense")] {
        let mut e = HostEv {
            at,
            kind: HostKind::Settings,
            ..HostEv::default()
        };
        e.text[..name.len()].copy_from_slice(name);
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
