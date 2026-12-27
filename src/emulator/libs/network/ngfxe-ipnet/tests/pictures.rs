// SPDX-License-Identifier: MPL-2.0

//! The operator's picture server through the proxy and as an origin server, against a scripted handset: a picture in many
//! segments across a snapshot, one the handset breaks off, one that is too large, and a phone that leaves the network.

#[path = "support/handset.rs"]
mod handset;

use handset::{MS, net_with, segments, split, tcp};
use ngfxe_emu_core::upload::Upload;
use ngfxe_ipnet::pictures::{BODY_MAX, HOST, PICTURE_MAX, URL};
use ngfxe_ipnet::wire::flag;
use ngfxe_ipnet::{Network, PORT_HTTP, Services};

/// Octets in a segment.
const SEG: usize = 1000;

fn net() -> Network {
    let mut n = net_with(Services::default());
    n.set_output(true, true);
    n
}

/// The request that uploads `data`, its head and its body.
fn upload(data: &[u8]) -> Vec<u8> {
    let field =
        |name: &str, more: &str| format!("--b\r\nContent-Disposition: form-data; name=\"{name}\"{more}\r\n\r\n");
    let mut body = [
        field("DirId", ""),
        String::from("1\r\n"),
        field("Filename", ""),
        String::from("Lake.jpg\r\n"),
    ]
    .concat()
    .into_bytes();
    body.extend(field("ImageData", "; Filename=\"Lake.jpg\"").into_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(b"\r\n--b--\r\n");
    let mut r = format!(
        "POST /upload?1 HTTP/1.1\r\nHost: {HOST}\r\nExpect: 100-continue\r\nContent-Length: {}\r\n\
         Content-Type: multipart/form-data; boundary=b\r\n\r\n",
        body.len()
    )
    .into_bytes();
    r.extend(body);
    r
}

/// The handset's side of one connection: what it has sent and read.
struct Phone {
    port: u16,
    seq: u32,
    next: u32,
    now: u64,
    got: Vec<u8>,
    closed: bool,
}

impl Phone {
    fn opens(n: &mut Network, port: u16) -> Phone {
        n.input(1, &tcp(PORT_HTTP, port, 1000, 0, flag::SYN, &[]));
        let s = segments(n);
        let iss = s.iter().find(|x| x.2 & flag::SYN != 0).expect("a SYN-ACK").0;
        Phone {
            port,
            seq: 1001,
            next: iss + 1,
            now: MS,
            got: Vec::new(),
            closed: false,
        }
    }

    /// Sends `data` in segments and reads what comes back; every octet is acknowledged.
    fn sends(&mut self, n: &mut Network, data: &[u8]) {
        for d in data.chunks(SEG) {
            self.now += 20 * MS;
            n.input(self.now, &tcp(PORT_HTTP, self.port, self.seq, self.next, flag::ACK, d));
            self.seq += d.len() as u32;
            let mut acked = self.seq - d.len() as u32;
            for (seq, ack, fl, back) in segments(n) {
                acked = ack;
                if seq == self.next {
                    self.next += back.len() as u32 + u32::from(fl & flag::FIN != 0);
                    self.got.extend(back);
                    self.closed |= fl & flag::FIN != 0;
                }
            }
            assert_eq!(acked, self.seq, "the network takes what comes");
        }
    }

    fn answer(&self) -> String {
        let (head, body) = split(&self.got);
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && self.closed, "{head}");
        String::from_utf8(body).unwrap()
    }
}

/// How far the picture is that comes: its octets here and in all.
fn coming(n: &mut Network) -> (u32, u32) {
    match n.take_uploads().as_slice() {
        [Upload::Coming { name, done, total }] if name == "Lake.jpg" => (*done, *total),
        other => panic!("{other:?}"),
    }
}

/// A picture half here goes on in a network built again from its section, whose host then hears of it too.
#[test]
fn a_picture_comes_across_a_snapshot() {
    let data: Vec<u8> = (0..40_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let r = upload(&data);
    let mut n = net();
    let mut p = Phone::opens(&mut n, 1030);
    p.sends(&mut n, &r[..20_000]);
    let (done, total) = coming(&mut n);
    assert!(done > 19_000 && total > 40_000, "{done} of {total}");
    let ip = ngfxe_emu_state::save("net.ip", &mut n).unwrap();
    let mut n = net();
    ngfxe_emu_state::load("net.ip", &mut n, &ip).unwrap_or_else(|e| panic!("load: {}", e.why));
    assert!(n.take_uploads().is_empty());
    p.sends(&mut n, &r[20_000..30_000]);
    assert_eq!(coming(&mut n).0, done + 10_000);
    p.sends(&mut n, &r[30_000..]);
    assert_eq!(p.answer(), "0\r\n");
    let name = String::from("Lake.jpg");
    assert_eq!(n.take_uploads().last(), Some(&Upload::Here { name, data }));
    // the picture's name is the person's: no line has it
    let said = [n.take_notes(), n.take_lines()].concat().concat();
    assert!(said.contains("a picture is here, 40000 octets"), "{said}");
    assert!(!said.contains("Lake"), "{said}");
}

/// The handset resets its connection, or leaves the network without a word: the picture has broken off, and the next one
/// comes. A connection left so takes no place.
#[test]
fn a_picture_breaks_off_and_the_next_comes() {
    let r = upload(&[9; 9000]);
    let mut n = net();
    for k in 0..12 {
        let mut p = Phone::opens(&mut n, 1040 + k);
        p.sends(&mut n, &r[..5000]);
        coming(&mut n);
        if k % 2 == 0 {
            n.input(
                p.now,
                &tcp(PORT_HTTP, p.port, p.seq, p.next, flag::RST | flag::ACK, &[]),
            );
        } else {
            n.phone_left();
        }
        assert_eq!(n.take_uploads(), [Upload::Broken]);
        n.phone_left();
        assert!(n.take_uploads().is_empty(), "once");
    }
    let mut p = Phone::opens(&mut n, 1060);
    p.sends(&mut n, &r);
    assert_eq!(p.answer(), "0\r\n");
    assert!(matches!(n.take_uploads().last(), Some(Upload::Here { data, .. }) if data.len() == 9000));
}

/// The largest picture comes whole; a larger one is refused at once, and the network still takes the rest of it.
#[test]
fn a_picture_too_large_is_refused_at_once() {
    let mut n = net();
    let mut p = Phone::opens(&mut n, 1030);
    p.sends(&mut n, &upload(&vec![5; PICTURE_MAX]));
    assert_eq!(p.answer(), "0\r\n");
    assert!(matches!(n.take_uploads().last(), Some(Upload::Here { data, .. }) if data.len() == PICTURE_MAX));

    let r = upload(&vec![5; BODY_MAX + 1]);
    let mut p = Phone::opens(&mut n, 1031);
    p.sends(&mut n, &r[..SEG]);
    assert_eq!(p.answer(), "1\r\n");
    p.sends(&mut n, &r[SEG..]);
    assert!(n.take_uploads().is_empty());
    let said = n.take_notes().concat();
    assert!(said.contains("refused: at most 1048576"), "{said}");
}

/// The server's name is one of the operator's, and its address has it.
#[test]
fn the_server_has_its_name() {
    assert_eq!(URL, format!("http://{HOST}"));
    assert!(ngfxe_ipnet::dns::ZONE.iter().any(|(n, _)| *n == HOST));
}
