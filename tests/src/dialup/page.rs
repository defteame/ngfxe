// SPDX-License-Identifier: MPL-2.0

//! A page fetched by a PC on a dialled line: the site's name asked for, a TCP connection of the PC's own, an HTTP
//! request and the answer's octets. [`Dialup`] carries the packets; time comes from the caller.

use std::time::Duration;

use ngfxe_ipnet::tcp::{State, Tcp4};
use ngfxe_ipnet::wire::{self, Ends};
use ngfxe_ipnet::{PORT_DNS, PORT_HTTP};

use super::Dialup;

/// The PC's ports: the name's question, the page's connection.
const ASK_PORT: u16 = 1025;
const PAGE_PORT: u16 = 1026;
/// The ticks a second of the PC's TCP.
const HZ: u64 = 1_000;
/// How long the PC waits for the name server before it asks again.
const AGAIN: Duration = Duration::from_secs(5);

/// One page on its way.
#[derive(Debug)]
pub struct Page {
    host: String,
    path: String,
    /// Boxed: the page passes through the call's futures by value.
    tcp: Box<Tcp4>,
    /// The identification of the PC's last packet.
    id: u16,
    asked: Option<Duration>,
    /// The connection, once the name has its address.
    at: Option<usize>,
    requested: bool,
    /// The answer's octets so far, its head first.
    pub heard: Vec<u8>,
    /// Nothing more comes: the site closed, or refused, the connection.
    pub over: bool,
}

/// The query for the address of `host` (RFC 1035 §4.1), recursion desired.
fn query(host: &str) -> Vec<u8> {
    let mut q = vec![0x18, 0x56, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in host.split('.') {
        q.push(label.len() as u8);
        q.extend(label.bytes());
    }
    q.extend([0, 0, 1, 0, 1]);
    q
}

impl Page {
    /// `http://host/path`, nothing asked yet.
    #[must_use]
    pub fn new(host: &str, path: &str) -> Page {
        Page {
            host: host.into(),
            path: path.into(),
            tcp: Box::new(Tcp4::new(HZ)),
            id: 0,
            asked: None,
            at: None,
            requested: false,
            heard: Vec::new(),
            over: false,
        }
    }

    /// The answer's head and body, once its head is whole.
    #[must_use]
    pub fn parts(&self) -> Option<(&str, &[u8])> {
        let n = self.heard.windows(4).position(|w| w == b"\r\n\r\n")?;
        Some((std::str::from_utf8(&self.heard[..n]).ok()?, &self.heard[n + 4..]))
    }

    /// Takes what `pc` heard and gives it what goes out at `now`.
    pub fn turn(&mut self, now: Duration, pc: &mut Dialup) {
        let ticks = now.as_millis() as u64 + 1;
        let mut out = Vec::new();
        for p in std::mem::take(&mut pc.packets) {
            let Ok(ip) = wire::parse_ipv4(&p) else { continue };
            if let Some(t) = wire::parse_tcp(&ip).filter(|_| ip.proto == wire::PROTO_TCP) {
                self.tcp.input(ticks, &ip, &t, |_| false, &mut self.id, &mut out);
            } else if let Some(u) =
                wire::parse_udp(&ip).filter(|u| ip.proto == wire::PROTO_UDP && u.dst_port == ASK_PORT)
            {
                // the answer's last record is the address
                if self.at.is_none() && u.data.starts_with(&[0x18, 0x56]) && u.data.get(7).is_some_and(|n| *n != 0) {
                    let to = u.data.last_chunk::<4>().copied().unwrap_or_default();
                    self.at = self.tcp.connect(pc.address, PAGE_PORT, to, PORT_HTTP);
                }
            }
        }
        match self.at {
            None if self.asked.is_none_or(|t| now - t >= AGAIN) => {
                self.asked = Some(now);
                self.id += 1;
                let e = Ends {
                    src: pc.address,
                    dst: pc.dns[0],
                    src_port: ASK_PORT,
                    dst_port: PORT_DNS,
                };
                out.push(wire::udp_packet(&e, self.id, &query(&self.host)));
            }
            None => {}
            Some(i) => {
                let c = &mut self.tcp.conns[i];
                if c.state == State::Established && !self.requested {
                    self.requested = true;
                    let (path, host) = (&self.path, &self.host);
                    c.send.extend(
                        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: */*\r\nConnection: close\r\n\r\n")
                            .bytes(),
                    );
                }
                self.heard.append(&mut c.recv);
                if c.peer_fin {
                    c.close();
                }
                self.over |= c.peer_fin || (c.state == State::Closed);
            }
        }
        self.tcp.poll(ticks, &mut self.id, &mut out);
        for p in out {
            pc.send(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::net_options::Content;
    use ngfxe_ipnet::{GATEWAY, Network, Services, sample};

    use super::super::Stage;
    use super::*;

    /// A page of the operator's own site as served comes whole, octet for octet, one packet of the line lost.
    #[test]
    fn a_page_comes_whole_over_the_line() {
        let mut net = Network::new(
            HZ,
            b"Net",
            Services {
                content: Content::Served,
                ..Services::default()
            },
        );
        let mut pc = Dialup::new("x");
        let _ = pc.say();
        (pc.stage, pc.address, pc.dns[0]) = (Stage::Up, [10, 64, 1, 5], GATEWAY);
        let mut page = Page::new(sample::HOST, "/photo.jpg");
        let mut ear = Dialup::new("x");
        ear.stage = Stage::Up;
        let mut n = 0;
        for ms in (0..600_000).step_by(100) {
            page.turn(Duration::from_millis(ms), &mut pc);
            ear.hear(&pc.say());
            for p in std::mem::take(&mut ear.packets) {
                net.input(ms + 1, &p);
            }
            net.poll(ms + 1);
            while let Some(p) = net.pop() {
                n += 1;
                if n != 9 {
                    pc.packets.push(p);
                }
            }
            if page.over {
                break;
            }
        }
        let want = sample::fetch("GET", "/photo.jpg", None, b"").body;
        let (head, body) = page.parts().expect("an answer");
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        assert!(body == want, "{} octets of {}", body.len(), want.len());
        assert!(want.len() > 10_000, "a page of several packets");
    }
}
