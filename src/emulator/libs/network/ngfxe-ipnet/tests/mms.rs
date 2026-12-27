// SPDX-License-Identifier: MPL-2.0

//! The MMSC through the proxy, against a scripted handset.

#[path = "support/handset.rs"]
mod handset;

use handset::{HZ, MS, read_answer, segments, split, tcp};
use ngfxe_ipnet::mms::{self, Mmsc, Part};
use ngfxe_ipnet::wire::flag;
use ngfxe_ipnet::{Network, PORT_PROXY, Services};
use ngfxe_media::mms as pdu;

fn net() -> Network {
    let mut n = Network::new(
        HZ,
        b"Test Net",
        Services {
            mms: true,
            ..Services::default()
        },
    );
    n.set_output(false, true);
    n
}

/// Sends `request` through the proxy in 1,400-octet segments within the gateway's window; returns the answer up to the
/// gateway's FIN.
fn exchange(n: &mut Network, sport: u16, request: &[u8]) -> Vec<u8> {
    let mut now = MS;
    n.input(now, &tcp(PORT_PROXY, sport, 1000, 0, flag::SYN, &[]));
    let iss = segments(n).iter().find(|s| s.2 & flag::SYN != 0).expect("a SYN-ACK").0;
    let (mut sent, mut acked) = (0usize, 0usize);
    while acked < request.len() {
        while sent < request.len() && sent < acked + 8192 {
            let k = (request.len() - sent).min(1400);
            now += MS;
            n.input(
                now,
                &tcp(
                    PORT_PROXY,
                    sport,
                    1001 + sent as u32,
                    iss + 1,
                    flag::ACK | flag::PSH,
                    &request[sent..sent + k],
                ),
            );
            sent += k;
        }
        for (_, ack, _, _) in segments(n) {
            acked = acked.max(ack.wrapping_sub(1001) as usize);
        }
        now += 50 * MS;
        n.poll(now);
        assert!(acked <= request.len());
        if sent == request.len() && acked < sent {
            // the last window's ACK came with the answer (read below)
            break;
        }
    }
    read_answer(n, sport, request.len(), iss + 1, now)
}

/// A 30 KB message, several times the gateway's 8 KiB window (`ngfxe_ipnet::tcp::WINDOW`), as the 3220 sends one
/// \[C:run\], is taken whole and kept for the host.
#[test]
fn a_picture_message_through_the_proxy_is_taken_whole() {
    let mut n = net();
    let picture = Part {
        content_type: String::from("image/gif"),
        name: String::from("Arrows.gif"),
        content_id: String::from("a1"),
        data: (0..30_000u32).map(|i| (i * 7) as u8).collect(),
    };
    let text = Part {
        content_type: String::from("text/plain; charset=utf-8"),
        name: String::from("t.txt"),
        content_id: String::from("t1"),
        data: b"Gm".to_vec(),
    };
    let pdu = pdu::send_req("Tq", &[String::from("5550100")], "", &[picture.clone(), text.clone()]);
    assert!(pdu.len() > 30_000);
    let mut req = format!(
        "POST http://mms.operator/ HTTP/1.1\r\nHost: mms.operator\r\nContent-Type: application/vnd.wap.mms-message\r\n\
         Content-Length: {}\r\n\r\n",
        pdu.len()
    )
    .into_bytes();
    req.extend_from_slice(&pdu);
    let a = exchange(&mut n, 1030, &req);
    let (head, b) = split(&a);
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    let c = pdu::read(&b, mms::PARTS_MAX).expect("an m-send-conf");
    assert_eq!((c.kind, c.tid.as_str()), (pdu::ty::SEND_CONF, "Tq"));
    let sent = n.mms_take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].parts, [picture, text]);
    let notes = n.take_notes();
    assert!(
        notes
            .iter()
            .any(|l| l.starts_with("the MMSC: the phone sent message 1 to 5550100: 2 part(s)")),
        "{notes:?}"
    );
}

/// A message for the phone is fetched through the proxy, also after the MMSC's section is saved and loaded.
#[test]
fn a_message_for_the_phone_is_fetched_through_the_proxy_and_saved_beside_the_network() {
    let mut n = net();
    n.mms_clock(1_790_000_000, false);
    let id = n
        .mms_deliver(
            "+15551234",
            "Hi",
            vec![Part {
                content_type: String::from("text/plain; charset=utf-8"),
                name: String::new(),
                content_id: String::new(),
                data: b"Hello".to_vec(),
            }],
        )
        .unwrap();
    assert_eq!(n.mms_take_pushes(8, true).len(), 1);
    // a twin loaded from the saved section answers the same
    let mut m: Mmsc = n.mms().unwrap().clone();
    let saved = ngfxe_emu_state::save(mms::SECTION.name, &mut m).unwrap();
    let mut twin = net();
    ngfxe_emu_state::load(mms::SECTION.name, twin.mms_mut().unwrap(), &saved).unwrap();
    let get = format!(
        "GET {} HTTP/1.1\r\nHost: mms.operator\r\nAccept: application/vnd.wap.mms-message\r\n\r\n",
        mms::location(id)
    );
    for x in [&mut n, &mut twin] {
        let a = exchange(x, 1031, get.as_bytes());
        let (head, b) = split(&a);
        assert!(head.contains("Content-Type: application/vnd.wap.mms-message"), "{head}");
        let r = pdu::read(&b, mms::PARTS_MAX).unwrap();
        assert_eq!(
            (r.kind, r.from.as_str(), r.subject.as_str()),
            (pdu::ty::RETRIEVE_CONF, "+15551234", "Hi")
        );
        assert_eq!(r.parts[1].data, b"Hello");
    }
}
