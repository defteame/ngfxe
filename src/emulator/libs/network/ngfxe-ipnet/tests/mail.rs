// SPDX-License-Identifier: MPL-2.0

//! The operator's mail service over TCP, against a scripted handset: a mail sent and one fetched, a network saved and
//! loaded in the middle of a mail, the internet port beside it, and no such ports without the service.

#[path = "support/handset.rs"]
mod handset;

use handset::{HZ, MS, segments, tcp};
use ngfxe_ipnet::mail::{self, MAILBOX, PORT_IMAP, PORT_POP3, PORT_SMTP};
use ngfxe_ipnet::wire::flag;
use ngfxe_ipnet::{Network, Services};
use ngfxe_media::mail::{Mail, Part};

/// The handset's side of one connection: what it has sent and read so far.
struct Line {
    port: u16,
    sport: u16,
    seq: u32,
    next: u32,
    now: u64,
}

impl Line {
    fn open(n: &mut Network, port: u16, sport: u16) -> Line {
        n.input(1, &tcp(port, sport, 1000, 0, flag::SYN, &[]));
        let s = segments(n);
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!((s[0].1, s[0].2), (1001, flag::SYN | flag::ACK), "port {port} listens");
        Line {
            port,
            sport,
            seq: 1001,
            next: s[0].0 + 1,
            now: 1,
        }
    }

    /// Sends `data` (nothing: an acknowledgement alone) and reads until the network has nothing more to say.
    fn say(&mut self, n: &mut Network, data: &str) -> String {
        let mut got = Vec::new();
        let mut data = data.as_bytes();
        loop {
            self.now += 50 * MS;
            n.input(
                self.now,
                &tcp(self.port, self.sport, self.seq, self.next, flag::ACK | flag::PSH, data),
            );
            self.seq += data.len() as u32;
            data = &[];
            n.poll(self.now);
            let before = self.next;
            for (seq, _, _, d) in segments(n) {
                if seq == self.next {
                    got.extend_from_slice(&d);
                    self.next += d.len() as u32;
                }
            }
            if self.next == before {
                return String::from_utf8(got).unwrap();
            }
        }
    }
}

fn net() -> Network {
    let mut n = handset::net_with(Services {
        mail: true,
        ..Services::default()
    });
    n.mail_clock(1_800_000_000);
    n
}

fn lunch(text: &str) -> Mail {
    Mail {
        from: String::from("ann@example.org"),
        subject: String::from("Lunch"),
        parts: vec![Part {
            content_type: String::from("text/plain"),
            name: String::new(),
            content_id: String::new(),
            data: text.as_bytes().to_vec(),
        }],
        ..Mail::default()
    }
}

#[test]
fn a_mail_the_phone_sends_reaches_the_host() {
    let mut n = net();
    let mut l = Line::open(&mut n, PORT_SMTP, 1030);
    assert!(l.say(&mut n, "").starts_with("220 "));
    assert!(l.say(&mut n, "EHLO phone\r\n").contains("250"));
    assert!(l.say(&mut n, "MAIL FROM:<phone@operator>\r\n").starts_with("250"));
    assert!(l.say(&mut n, "RCPT TO:<ann@example.org>\r\n").starts_with("250"));
    assert!(l.say(&mut n, "DATA\r\n").starts_with("354"));
    assert!(l.say(&mut n, "Subject: Yes\r\n\r\nAt one.\r\n.\r\n").starts_with("250"));
    let sent = n.mail_take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].from.as_str(), sent[0].to.as_slice()),
        (MAILBOX, &[String::from("ann@example.org")][..])
    );
    let m = ngfxe_media::mail::read(&sent[0].raw);
    assert_eq!(
        (m.subject.as_str(), m.parts[0].data.as_slice()),
        ("Yes", &b"At one.\r\n"[..])
    );
    assert!(n.mail_take_sent().is_empty(), "once");
}

/// A mail of 20,000 octets, the network saved and loaded while the handset reads it: it comes whole, and the twin
/// saves the same sections.
#[test]
fn a_mail_fetched_across_a_snapshot_comes_whole() {
    let mut n = net();
    let text = "0123456789 abcdefghijklmnopqrstuvwxyz\r\n".repeat(500);
    assert_eq!(n.mail_deliver(&lunch(&text)), Ok(1));
    let mut l = Line::open(&mut n, PORT_POP3, 1031);
    assert!(l.say(&mut n, "").starts_with("+OK"));
    assert!(l.say(&mut n, "USER phone\r\n").starts_with("+OK"));
    assert!(l.say(&mut n, "PASS phone\r\n").starts_with("+OK"));
    // the request goes in and its first segments are left on the way
    n.input(
        l.now,
        &tcp(l.port, l.sport, l.seq, l.next, flag::ACK | flag::PSH, b"RETR 1\r\n"),
    );
    l.seq += 8;
    let (ip, box_) = (
        ngfxe_emu_state::save("net.ip", &mut n).unwrap(),
        ngfxe_emu_state::save(mail::SECTION.name, n.mail_mut().unwrap()).unwrap(),
    );
    let mut twin = net();
    ngfxe_emu_state::load("net.ip", &mut twin, &ip).unwrap_or_else(|e| panic!("load: {}", e.why));
    ngfxe_emu_state::load(mail::SECTION.name, twin.mail_mut().unwrap(), &box_)
        .unwrap_or_else(|e| panic!("load: {}", e.why));
    let got = l.say(&mut twin, "");
    assert!(
        got.starts_with("+OK") && got.ends_with("\r\n.\r\n"),
        "{} octets",
        got.len()
    );
    assert!(got.contains(&text), "the text whole");
    assert!(l.say(&mut twin, "DELE 1\r\n").starts_with("+OK"));
    assert!(l.say(&mut twin, "QUIT\r\n").starts_with("+OK"));
    assert!(twin.mail().unwrap().inbox.is_empty());
    assert_eq!(n.mail().unwrap().inbox.len(), 1, "the first network's box is its own");
}

#[test]
fn imap_lists_the_mail_in_the_box() {
    let mut n = net();
    n.mail_deliver(&lunch("At one?")).unwrap();
    let mut l = Line::open(&mut n, PORT_IMAP, 1032);
    assert!(l.say(&mut n, "").starts_with("* OK"));
    assert!(l.say(&mut n, "a1 LOGIN phone phone\r\n").contains("a1 OK"));
    let s = l.say(&mut n, "a2 SELECT INBOX\r\n");
    assert!(s.contains("* 1 EXISTS\r\n") && s.contains("a2 OK"), "{s}");
}

#[test]
fn without_the_service_its_ports_are_closed() {
    let mut n = Network::new(HZ, b"Test Net", Services::default());
    for port in [PORT_SMTP, PORT_POP3, PORT_IMAP] {
        n.input(0, &tcp(port, 3000, 1, 0, flag::SYN, &[]));
        assert_eq!(segments(&mut n)[0].2, flag::RST | flag::ACK, "port {port}");
    }
    assert!(
        n.mail_deliver(&Mail::default())
            .unwrap_err()
            .contains("no mail service")
    );
}
