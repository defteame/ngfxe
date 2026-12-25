// SPDX-License-Identifier: MPL-2.0

//! The operator's service messages: a page pushed to the phone's browser in short messages, from the host's script.

use super::*;

use ngfxe_vnet::ota::{self, service};

/// The operator's network on a GPRS cell, for a phone that has had its settings.
fn network() -> T {
    let mut t = T::fresh(Some(&VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        settings: false,
        ..VnetCell::default()
    }));
    t.register_ms(false, true);
    t
}

/// What of an SMS-DELIVER's header joins it to others, the push port checked; the datagram's octets it carries; and
/// whether more messages wait.
fn part(tpdu: &[u8]) -> (&[u8], Vec<u8>, bool) {
    let mut num = [0u8; 24];
    let k = 1 + sms::addr_decode(&tpdu[1..], true, &mut num) as usize;
    assert_eq!(cstr(&num), ota::SENDER, "the operator's short code");
    assert_eq!(&tpdu[k..k + 2], &[0x00, sms::DCS_8BIT], "TP-PID, TP-DCS");
    let ud = &tpdu[k + 10..];
    let h = usize::from(ud[0]);
    assert_eq!(&ud[1..7], &[0x05, 0x04, 0x0B, 0x84, 0x23, 0xF0], "to 2948 from 9200");
    (&ud[7..=h], ud[1 + h..].to_vec(), tpdu[0] & sms::TP_MMS == 0)
}

/// The host's script sends a page the phone opens by itself: one short message, whose push is the compiled Service
/// Loading. It is none of the operator's settings, which are not due again while it is held.
#[test]
fn a_page_the_phone_opens_goes_in_one_message() {
    let mut t = network();
    let e = HostEv {
        at: 100,
        kind: HostKind::Service { opens: true },
        text: String::from("http://wap.operator/ "),
        ..HostEv::default()
    };
    t.n.host_add(&e).unwrap();
    t.n.pump(&mut t.fx, 300);
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, o.n_sent, t.n.page_left), (1, 0, PAGE_TRIES), "held, paged for");
    assert_eq!(t.n.settings_due(), Some(false));
    let tpdu = t.ms_take_sms(51 * 43 + 5);
    let (joins, push, more) = part(&tpdu);
    assert!(joins.is_empty() && !more, "alone");
    assert_eq!(push, service::message(0, true, "http://wap.operator/", "").pdu);
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, o.n_delivered), (0, 1));
    roundtrip(&mut t);
}

/// A page with a long text goes in as many messages as it takes, joined by one reference; the parts after the first are
/// the service message's too, not settings that would be due.
#[test]
fn a_page_with_a_long_text_goes_in_parts() {
    let mut t = network();
    let text = "News of the day. ".repeat(12);
    assert!(t.n.service_to_ms(&mut t.fx, false, "http://wap.operator/news", &text));
    assert_eq!(t.n.ota.as_deref().unwrap().q_n, 2);
    let mut fn_ = t.ms_sms_connect(51 * 43 + 5);
    let first = t.ms_sms_one(&mut fn_, 0, None);
    assert_eq!(t.n.settings_due(), Some(false), "its second part held");
    let second = t.ms_sms_one(&mut fn_, 1, None);
    t.ms_sms_release(&mut fn_);
    let ((a, mut pdu, more), (b, rest, last)) = (part(&first), part(&second));
    assert_eq!((a, more), (&[0x00, 0x03, 0x00, 2, 1][..], true));
    assert_eq!((b, last), (&[0x00, 0x03, 0x00, 2, 2][..], false));
    pdu.extend_from_slice(&rest);
    assert_eq!(pdu, service::message(0, false, "http://wap.operator/news", &text).pdu);
    roundtrip(&mut t);
}

/// What the network does not send: an address that is not a page's, a text too long, one more than the service centre
/// holds, and anything without the operator's internet.
#[test]
fn a_service_message_the_network_does_not_take() {
    let mut t = network();
    assert!(!t.n.service_to_ms(&mut t.fx, false, "wap.operator", "News"));
    assert!(!t.n.service_to_ms(&mut t.fx, false, "http://wap.operator/", &"x".repeat(480)));
    let o = t.n.ota.as_deref().unwrap();
    assert_eq!((o.q_n, t.n.page_left), (0, 0), "nothing held, no page");
    let long = "x".repeat(400);
    let sent = (0..5)
        .filter(|_| t.n.service_to_ms(&mut t.fx, false, "http://wap.operator/", &long))
        .count();
    assert_eq!(sent, 2, "four parts each, of the eight it holds");

    let mut t = T::fresh(None);
    t.register_ms(false, true);
    assert!(!t.n.service_to_ms(&mut t.fx, false, "http://wap.operator/", "News"));
}
