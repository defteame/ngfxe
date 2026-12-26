// SPDX-License-Identifier: MPL-2.0

//! The operator's MMS service: its settings in both forms the phones take, a notification pushed in a short message,
//! and no MMSC without GPRS and the operator's internet.

use super::*;

use ngfxe_emu_core::mms::{MmsMessage, MmsPart};
use ngfxe_ipnet::mms::PARTS_MAX;
use ngfxe_media::mms as pdu;

/// The MMS settings: client provisioning names the browser and the MMS client (`w4`, through the set's proxy
/// `TO-PROXY` to the MMSC's `ADDR`; ProvCont's page 1 tokens 0x36, 0x39, 0x34), to the push port; the OTA settings
/// format carries `TYPE=MMSURL` (OTA 7.0's 0x7C) with the MMSC's address in place of a home page, to port 49999.
#[test]
fn test_mms_settings() {
    use ngfxe_vnet::ota::{self, Settings, SettingsFormat, prov};
    let cell = VnetCell::default();
    let s = Settings::of(&cell);
    let has = |d: &[u8], x: &[u8]| d.windows(x.len()).any(|w| w == x);
    let cp = ota::message(&s, SettingsFormat::CpMms, 0, b"001010123456789");
    assert_eq!((cp.dst, cp.src), (prov::PORT, prov::SRC_PORT));
    let mut app = vec![0x87, 0x36, 0x06, 0x03];
    app.extend_from_slice(b"w4\0");
    assert!(has(&cp.pdu, &app), "APPID w4");
    let mut addr = vec![0x87, 0x34, 0x06, 0x03];
    addr.extend_from_slice(b"http://mms.operator/\0");
    assert!(has(&cp.pdu, &addr), "ADDR, the MMSC");
    assert!(has(&cp.pdu, b"w2\0"), "the browser's too");
    let browser_only = ota::message(&s, SettingsFormat::Cp(prov::Sec::NetwPin), 0, b"001010123456789");
    assert!(!has(&browser_only.pdu, b"w4\0"), "cp-netwpin: no MMS application");
    let o = ota::message(&s, SettingsFormat::OtaMms, 0, b"001010123456789");
    assert_eq!((o.dst, o.src), (ota::browser::PORT, ota::browser::SRC_PORT));
    let mut url = vec![ota::browser::attr::TYPE_MMSURL, ota::browser::attr::VALUE, 0x03];
    url.extend_from_slice(b"http://mms.operator/\0");
    assert!(has(&o.pdu, &url), "TYPE=MMSURL with the MMSC");
    assert!(has(&o.pdu, b"10.64.0.1\0"), "the gateway");
    assert_eq!(SettingsFormat::from_name(b"cp-mms"), Some(SettingsFormat::CpMms));
    assert_eq!(SettingsFormat::from_name(b"ota-mms"), Some(SettingsFormat::OtaMms));
}

/// A multimedia message for the phone: the MMSC takes it and the network pushes its notification in one 8-bit short
/// message to port 2948 from 9200, a connectionless WSP Push of `application/vnd.wap.mms-message` (0xBE) with the MMS
/// user agent's `X-Wap-Application-Id` (0xAF 0x84), whose `m-notification-ind` names the message's address; `net`
/// round-trips.
#[test]
fn test_mms_notification_to_ms() {
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&cell));
    // no welcome settings: the notification is the only message
    t.n.ota.as_deref_mut().unwrap().welcomed = true;
    t.register_ms(false, true);
    let m = MmsMessage {
        from: String::from("+15551234"),
        subject: String::from("Hi"),
        parts: vec![MmsPart {
            content_type: String::from("text/plain; charset=utf-8"),
            name: String::new(),
            data: b"Hello".to_vec(),
        }],
        ..MmsMessage::default()
    };
    assert_eq!(t.n.mms_in(&m), Ok(1));
    t.n.pump(&mut t.fx, 1);
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!(o.q_n, 1, "one short message");
    let tpdu = t.ms_take_sms(51 * 43 + 5);
    assert_eq!(tpdu[0], 0x44, "SMS-DELIVER, no more messages, TP-UDHI");
    let mut num = [0u8; 24];
    let a = sms::addr_decode(&tpdu[1..], true, &mut num) as usize;
    let ud = &tpdu[1 + a + 10..];
    // the user data: its header (the ports, 2948 from 9200; one part, no concatenation), then the push
    assert_eq!(&ud[..7], &[6, 0x05, 0x04, 0x0B, 0x84, 0x23, 0xF0]);
    let push = &ud[7..];
    assert_eq!(
        &push[1..6],
        &[0x06, 0x03, 0xBE, 0xAF, 0x84],
        "Push, the MMS media, the MMS user agent"
    );
    let n = pdu::read(&push[6..], PARTS_MAX).expect("an m-notification-ind");
    assert_eq!(
        (n.kind, n.from.as_str(), n.subject.as_str(), n.location.as_str()),
        (pdu::ty::NOTIFICATION_IND, "+15551234", "Hi", "http://mms.operator/m/1")
    );
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, o.n_delivered), (0, 1));
    roundtrip(&mut t);
}

/// A message's number begins at the clock given for the run, so two starts of the phone give no number twice; without
/// a clock given it is 1. The host counts from 1.
#[test]
fn test_mms_numbers_begin_at_a_given_clock() {
    let first = |start: Option<u64>| {
        let cell = VnetCell {
            gprs: true,
            internet: ngfxe_emu_core::net_options::Internet::Operator,
            start: start.unwrap_or(VnetCell::default().start),
            start_given: start.is_some(),
            ..VnetCell::default()
        };
        let mut n = Vnet::new(&NetConfig::new(cell, 26_000_000));
        let m = MmsMessage {
            parts: vec![MmsPart {
                content_type: String::from("text/plain"),
                name: String::new(),
                data: b"Hi".to_vec(),
            }],
            ..MmsMessage::default()
        };
        assert_eq!((n.mms_in(&m), n.mms_in(&m)), (Ok(1), Ok(2)));
        n.user_plane.ip.mms_mut().unwrap().inbox[0].msg.id
    };
    assert_eq!(first(Some(851_526_732)), 851_526_732);
    assert_eq!(first(Some(851_526_800)), 851_526_800);
    assert_eq!(first(None), 1);
}

/// A retrieved message's `Date` (OMA-TS-MMS-ENC §7.3.12: seconds since 1970-01-01 UTC) is the network's day: at the
/// default cell's epoch, 2026-01-01.
#[test]
fn test_mms_retrieved_date_is_the_networks_day() {
    let cell = VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        ..VnetCell::default()
    };
    let mut n = Vnet::new(&NetConfig::new(cell, 26_000_000));
    let m = MmsMessage {
        parts: vec![MmsPart {
            content_type: String::from("text/plain"),
            name: String::new(),
            data: b"Hi".to_vec(),
        }],
        ..MmsMessage::default()
    };
    assert_eq!(n.mms_in(&m), Ok(1));
    let req = ngfxe_ipnet::gate::Req {
        method: String::from("GET"),
        url: ngfxe_ipnet::mms::location(1),
        ..ngfxe_ipnet::gate::Req::default()
    };
    let conf = n.user_plane.ip.mms_mut().unwrap().serve(&req).body;
    assert_eq!(
        pdu::read(&conf, PARTS_MAX).map(|p| p.kind),
        Some(pdu::ty::RETRIEVE_CONF)
    );
    // the head's text fields are ASCII and the version's octet is 0x9x: the first 0x85 is `Date`, a long integer
    let at = conf.iter().position(|&b| b == 0x85).expect("a Date");
    let len = usize::from(conf[at + 1]);
    let date = conf[at + 2..at + 2 + len]
        .iter()
        .fold(0u64, |v, &b| (v << 8) | u64::from(b));
    assert_eq!(
        date - date % 86_400,
        1_767_225_600,
        "2026-01-01, not {date} s after 1970"
    );
}

/// Without GPRS or the operator's internet there is no MMSC: a message is refused with a reason, and the echo is not
/// taken.
#[test]
fn test_no_mmsc_without_the_internet() {
    for cell in [
        VnetCell {
            internet: ngfxe_emu_core::net_options::Internet::Operator,
            ..VnetCell::default()
        },
        VnetCell {
            gprs: true,
            ..VnetCell::default()
        },
    ] {
        let mut n = Vnet::new(&NetConfig::new(cell, 26_000_000));
        assert!(n.user_plane.ip.mms().is_none());
        assert!(n.mms_in(&MmsMessage::default()).unwrap_err().contains("no MMSC"));
        assert!(!n.mms_echo(true));
    }
}
