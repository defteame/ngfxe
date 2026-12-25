// SPDX-License-Identifier: MPL-2.0

//! A Symbian phone's end of the line, as far as the login: a PPP client that asks for an address, a name server and
//! header compression, a resolver, one connection to port 3004, the file service or the agenda service behind port 3000
//! and the contact service behind port 3002. Written from the RFCs and from what the 6600's software sends \[C:fw\].

use core::time::Duration;

use ngfxe_pc::ppp::frame::{Style, Unwrap, wrap};
use ngfxe_tcpip::tcp::{State, Tcp4};
use ngfxe_tcpip::wire::{self, Ends};

use super::agnda::Agnda;
use super::contpro::Contpro;
use super::scrfs::Scrfs;

/// How a phone differs from the usual one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Quirk {
    None,
    /// It sends a name and a password that nobody asked for.
    Password,
    /// The frame of this number never reaches the PC.
    Loses(usize),
    /// It says nothing at all.
    Silent,
    /// It asks for the PC's address and leaves it there.
    StopsAfterName,
}

/// The phone.
pub(crate) struct Phone {
    quirk: Quirk,
    unwrap: Unwrap,
    out: Vec<u8>,
    sent: usize,
    now: Duration,
    /// When its unanswered request goes again.
    again: Option<Duration>,
    link: (bool, bool),
    net: (bool, bool),
    compression: bool,
    id: u8,
    /// The address it was given.
    pub(crate) address: [u8; 4],
    /// The name server it was given.
    pub(crate) server: [u8; 4],
    /// The name and password were accepted.
    pub(crate) accepted: bool,
    /// The PC's answer to its first octets.
    pub(crate) hello: Option<[u8; 4]>,
    named: bool,
    pc: Option<[u8; 4]>,
    tcp: Tcp4,
    ip_id: u16,
    slot: Option<usize>,
    told: bool,
    /// Its file service, behind port 3000.
    pub(crate) files: Scrfs,
    /// Its agenda service, behind the same port, where that is the one asked for.
    pub(crate) agenda: Option<Agnda>,
    /// Its contact service, behind port 3002.
    pub(crate) contacts: Contpro,
    come: Vec<u8>,
}

fn ticks(t: Duration) -> u64 {
    t.as_millis() as u64 + 1
}

impl Phone {
    pub(crate) fn new(quirk: Quirk) -> Phone {
        Phone {
            quirk,
            unwrap: Unwrap::default(),
            out: Vec::new(),
            sent: 0,
            now: Duration::ZERO,
            again: (quirk != Quirk::Silent).then_some(Duration::ZERO),
            link: (false, false),
            net: (false, false),
            compression: true,
            id: 0,
            address: [0; 4],
            server: [0; 4],
            accepted: false,
            hello: None,
            named: false,
            pc: None,
            tcp: Tcp4::new(1000),
            ip_id: 0,
            slot: None,
            told: false,
            files: Scrfs::default(),
            agenda: None,
            contacts: Contpro::default(),
            come: Vec::new(),
        }
    }

    pub(crate) fn next_due(&self) -> Option<Duration> {
        let tcp = self.tcp.next_due().map(|t| Duration::from_millis(t.saturating_sub(1)));
        self.again.into_iter().chain(tcp).min()
    }

    fn say(&mut self, protocol: u16, body: &[u8]) {
        let n = self.sent;
        self.sent += 1;
        if self.quirk != Quirk::Loses(n) {
            wrap(&mut self.out, protocol, body, Style::PLAIN);
        }
    }

    fn control(&mut self, protocol: u16, code: u8, id: u8, body: &[u8]) {
        let mut p = vec![code, id];
        p.extend_from_slice(&(body.len() as u16 + 4).to_be_bytes());
        p.extend_from_slice(body);
        self.say(protocol, &p);
    }

    /// Its next request, or the one that got no answer again.
    fn ask(&mut self) {
        self.again = Some(self.now + Duration::from_secs(2));
        self.id += 1;
        if !self.link.0 {
            // the usual size, no escapes wanted, a magic number, both short forms
            let ask = [1, 4, 0x05, 0xDC, 2, 6, 0, 0, 0, 0, 5, 6, 9, 8, 7, 6, 7, 2, 8, 2];
            self.control(0xC021, 1, self.id, &ask);
        } else if self.link.1 && !self.net.0 {
            let mut ask = Vec::new();
            if self.compression {
                ask.extend_from_slice(&[2, 6, 0x00, 0x2D, 0x0F, 0x01]);
            }
            for (kind, a) in [(3, self.address), (129, self.server), (131, self.server)] {
                ask.extend_from_slice(&[kind, 6]);
                ask.extend_from_slice(&a);
            }
            self.control(0x8021, 1, self.id, &ask);
        } else if self.net == (true, true) && self.pc.is_none() {
            let mut q = vec![0, 9, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            q.extend_from_slice(b"\x09wsockhost\x07mrouter\x00\x00\x01\x00\x01");
            let e = Ends {
                src: self.address,
                dst: self.server,
                src_port: 1025,
                dst_port: 53,
            };
            self.named = true;
            self.ip_id += 1;
            self.say(0x0021, &wire::udp_packet(&e, self.ip_id, &q));
        } else {
            self.again = None;
        }
    }

    /// Takes the PC's bytes at `now`; what it says.
    pub(crate) fn hears(&mut self, now: Duration, bytes: &[u8]) -> Vec<u8> {
        self.now = now;
        for (protocol, p) in self.unwrap.feed(bytes) {
            if self.quirk != Quirk::Silent {
                self.frame(protocol, &p);
            }
        }
        if self.again.is_some_and(|t| now >= t) {
            self.ask();
        }
        self.login();
        for c in self.tcp.conns.iter_mut().filter(|c| matches!(c.lport, 3000 | 3002)) {
            self.come.append(&mut c.recv);
            match &mut self.agenda {
                _ if c.lport == 3002 => self.contacts.hears(&mut self.come, &mut c.send),
                Some(a) => a.hears(&mut self.come, &mut c.send),
                None => self.files.hears(&mut self.come, &mut c.send),
            }
            if c.peer_fin {
                c.close();
            }
        }
        let mut out = Vec::new();
        self.tcp.poll(ticks(now), &mut self.ip_id, &mut out);
        for p in out {
            self.say(0x0021, &p);
        }
        core::mem::take(&mut self.out)
    }

    fn frame(&mut self, protocol: u16, p: &[u8]) {
        match (protocol, p[0]) {
            // all the PC asks is granted
            (0xC021 | 0x8021, 1) => {
                self.control(protocol, 2, p[1], &p[4..]);
                if protocol == 0xC021 {
                    self.link.1 = true;
                    if self.link.0 {
                        self.ask();
                    }
                } else {
                    self.net.1 = true;
                    if self.net.0 {
                        self.ask();
                    }
                }
            }
            (0xC021, 2) if p[1] == self.id => {
                self.link.0 = true;
                if self.quirk == Quirk::Password {
                    self.control(0xC023, 1, 1, b"\x07someone\x05zebra");
                }
                self.ask();
            }
            (0xC023, 2) => self.accepted = true,
            // the PC ends the link
            (0xC021, 5) => self.control(protocol, 6, p[1], &[]),
            (0x8021, 2) if p[1] == self.id => {
                self.net.0 = true;
                self.ask();
            }
            (0x8021, 3) if p[1] == self.id => {
                for o in p[4..].chunks(6) {
                    let a = [o[2], o[3], o[4], o[5]];
                    if o[0] == 3 {
                        self.address = a;
                    } else {
                        self.server = a;
                    }
                }
                self.ask();
            }
            (0x8021, 4) if p[1] == self.id => {
                assert_eq!(
                    p[4..],
                    [2, 6, 0x00, 0x2D, 0x0F, 0x01],
                    "the compression alone is refused"
                );
                self.compression = false;
                self.ask();
            }
            (0x0021, _) => self.packet(p),
            (_, code) => panic!("the phone expects no {protocol:#06x} code {code}"),
        }
    }

    fn packet(&mut self, p: &[u8]) {
        let ip = wire::parse_ipv4(p).expect("a packet");
        assert_eq!(ip.dst, self.address);
        if let Some(u) = wire::parse_udp(&ip).filter(|_| ip.proto == wire::PROTO_UDP) {
            let a: [u8; 4] = *u.data.last_chunk().expect("an answer");
            assert_eq!(u.data[3] & 0x0F, 0, "the name is known");
            self.again = None;
            if self.pc.replace(a).is_none() && self.quirk != Quirk::StopsAfterName {
                self.slot = self.tcp.connect(self.address, 1026, a, 3004);
            }
        } else if let Some(t) = wire::parse_tcp(&ip) {
            let mut out = Vec::new();
            self.tcp.input(
                ticks(self.now),
                &ip,
                &t,
                |port| matches!(port, 3000 | 3002),
                &mut self.ip_id,
                &mut out,
            );
            for p in out {
                self.say(0x0021, &p);
            }
        }
    }

    /// The login's steps on its connection.
    fn login(&mut self) {
        let Some(c) = self.slot.and_then(|i| self.tcp.conns.get_mut(i)) else {
            return;
        };
        if c.state != State::Established {
            return;
        }
        if !self.told {
            self.told = true;
            c.send.extend_from_slice(&[0x20, 0x00, 0x02, 0x00]);
        }
        if let (None, Some(h)) = (self.hello, c.recv.first_chunk::<4>()) {
            self.hello = Some(*h);
            for (tag, text) in [
                (1u32, "secret-machine"),
                (2, "001122334455"),
                (0x11, "My phone"),
                (3, "Nokia"),
                (4, "UID=0x101fxxxx"),
                (0x10, "Infrared"),
                (0x21, "SymbianOS"),
                (0x22, "ECTCPADAPTER:3000"),
                (0x22, "CONTPRO:3002"),
                (0x22, "BACKUPPRO:3003"),
                (0, ""),
            ] {
                let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
                c.send.extend_from_slice(&tag.to_le_bytes());
                c.send.extend_from_slice(&(text.len() as u32).to_le_bytes());
                c.send.extend_from_slice(&text);
            }
        }
    }
}
