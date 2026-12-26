// SPDX-License-Identifier: MPL-2.0

//! A PC that dials up through the phone's modem, whatever carries the modem's bytes (infrared, the USB port, a
//! Bluetooth link): the AT commands of a GPRS connection (27.007 §10.2.1.1), then PPP in HDLC-like framing (RFC 1661,
//! RFC 1662) as far as a trial needs it: LCP, PAP when the phone asks for it, IPCP for the address and the name servers
//! (RFC 1332, RFC 1877), and IPv4 packets.
//!
//! No clock and no port of its own: the bytes heard go in with [`Dialup::hear`], those to send come out of
//! [`Dialup::say`], and [`Dialup::again`] repeats an unanswered request.

pub mod call;
pub mod page;
pub mod way;

use ngfxe_gsm::sm::ppp;
use ngfxe_testkit::scratch::TempDir;

/// LCP's protocol number (RFC 1661).
const LCP: u16 = 0xC021;
/// IPv4 over PPP (RFC 1332).
const IPV4: u16 = 0x0021;
/// LCP codes past the four of a configuration.
const TERM_REQ: u8 = 5;
const TERM_ACK: u8 = 6;
const ECHO_REQ: u8 = 9;
const ECHO_REPLY: u8 = 10;
/// LCP's option Authentication-Protocol.
const OPT_AUTH: u8 = 3;
/// IPCP's option Secondary-DNS-Server (RFC 1877 §1.3).
const OPT_SECONDARY_DNS: u8 = 0x83;
/// The frame's flag and escape (RFC 1662 §4).
const FLAG: u8 = 0x7E;
const ESCAPE: u8 = 0x7D;
/// The FCS over a whole good frame, its own two octets included (RFC 1662 §C.2).
const GOOD_FCS: u16 = 0xF0B8;

/// Where the call stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The command of this index was sent and is not answered.
    Command(usize),
    /// The modem connected; the link is being agreed.
    Link,
    /// PAP's request is out.
    Password,
    /// The address is being agreed.
    Address,
    /// IPv4 packets pass.
    Up,
    /// Over, and why.
    Down(String),
}

/// A PC dialling up.
#[derive(Clone, Debug)]
pub struct Dialup {
    commands: Vec<String>,
    /// Where the call stands.
    pub stage: Stage,
    /// The modem's answers, a line each, as heard.
    pub lines: Vec<String>,
    /// The address the phone gave the PC.
    pub address: [u8; 4],
    /// The name servers it gave.
    pub dns: [[u8; 4]; 2],
    /// IPv4 packets heard and not taken yet.
    pub packets: Vec<Vec<u8>>,
    out: Vec<u8>,
    line: Vec<u8>,
    frame: Vec<u8>,
    escaped: bool,
    id: u8,
    /// Our side of the configuration was acknowledged, and we acknowledged the phone's.
    ours: bool,
    theirs: bool,
    ask_dns: bool,
    /// The phone asked for PAP.
    ask_password: bool,
}

/// RFC 1662's frame check sequence over `b`, from `fcs`.
fn fcs16(fcs: u16, b: &[u8]) -> u16 {
    b.iter().fold(fcs, |f, &x| {
        (0..8).fold(
            f ^ u16::from(x),
            |f, _| {
                if f & 1 == 0 { f >> 1 } else { (f >> 1) ^ 0x8408 }
            },
        )
    })
}

/// A frame of `protocol` around `body`, every control character escaped (RFC 1662's map until another is agreed).
fn framed(protocol: u16, body: &[u8]) -> Vec<u8> {
    let mut d = vec![0xFF, 0x03];
    d.extend(protocol.to_be_bytes());
    d.extend_from_slice(body);
    let fcs = !fcs16(0xFFFF, &d);
    d.extend(fcs.to_le_bytes());
    let mut out = vec![FLAG];
    for x in d {
        if x < 0x20 || x == FLAG || x == ESCAPE {
            out.extend([ESCAPE, x ^ 0x20]);
        } else {
            out.push(x);
        }
    }
    out.push(FLAG);
    out
}

/// A frame's protocol and body, its address, control and protocol octets compressed or not; `None` for a broken one.
fn unframed(f: &[u8]) -> Option<(u16, &[u8])> {
    if f.len() < 4 || fcs16(0xFFFF, f) != GOOD_FCS {
        return None;
    }
    let f = &f[..f.len() - 2];
    let f = f.strip_prefix(&[0xFF, 0x03]).unwrap_or(f);
    match *f {
        [a, ref rest @ ..] if a & 1 == 1 => Some((u16::from(a), rest)),
        [a, b, ref rest @ ..] => Some((u16::from_be_bytes([a, b]), rest)),
        _ => None,
    }
}

/// A configuration's options: each its type and its value.
fn options(mut b: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    while let [t, n, ..] = *b {
        let n = usize::from(n);
        let Some(v) = b.get(2..n) else { break };
        out.push((t, v));
        b = &b[n..];
    }
    out
}

/// Options written: each its type, its length and its value.
fn written(o: &[(u8, &[u8])]) -> Vec<u8> {
    o.iter()
        .flat_map(|(t, v)| [&[*t, v.len() as u8 + 2][..], v].concat())
        .collect()
}

impl Dialup {
    /// A call through the access point `apn`.
    #[must_use]
    pub fn new(apn: &str) -> Dialup {
        let mut d = Dialup {
            commands: vec![
                String::from("ATZ"),
                format!("AT+CGDCONT=1,\"IP\",\"{apn}\""),
                String::from("ATD*99***1#"),
            ],
            stage: Stage::Command(0),
            lines: Vec::new(),
            address: [0; 4],
            dns: [[0; 4]; 2],
            packets: Vec::new(),
            out: Vec::new(),
            line: Vec::new(),
            frame: Vec::new(),
            escaped: false,
            id: 0,
            ours: false,
            theirs: false,
            ask_dns: true,
            ask_password: false,
        };
        d.again();
        d
    }

    /// The bytes to send, taken.
    pub fn say(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    /// Repeats the request nothing answered: the modem's command, or the configuration.
    pub fn again(&mut self) {
        match self.stage {
            Stage::Command(i) => {
                let line = format!("{}\r", self.commands[i]);
                self.out.extend(line.bytes());
            }
            Stage::Link if !self.ours => self.packet(LCP, ppp::CONF_REQ, &[]),
            Stage::Password => self.packet(ppp::PAP, ppp::PAP_AUTH_REQ, &[0, 0]),
            Stage::Address if !self.ours => self.ask_address(),
            _ => {}
        }
    }

    /// An IPv4 packet for the network.
    pub fn send(&mut self, packet: &[u8]) {
        self.out.extend(framed(IPV4, packet));
    }

    /// Ends the call as a PC does: LCP's Terminate-Request.
    pub fn hang_up(&mut self) {
        self.packet(LCP, TERM_REQ, &[]);
    }

    /// The phone's bytes.
    pub fn hear(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if matches!(self.stage, Stage::Command(_)) {
                self.command_byte(b);
            } else {
                self.frame_byte(b);
            }
        }
    }

    fn command_byte(&mut self, b: u8) {
        if b != b'\r' && b != b'\n' {
            self.line.push(b);
            return;
        }
        let line = String::from_utf8_lossy(&std::mem::take(&mut self.line))
            .trim()
            .to_owned();
        let Stage::Command(i) = self.stage else { return };
        if line.is_empty() || line == self.commands[i] {
            return; // the echo
        }
        self.lines.push(line.clone());
        if line.starts_with("CONNECT") {
            self.enter(Stage::Link);
        } else if line == "OK" && i + 1 < self.commands.len() {
            self.enter(Stage::Command(i + 1));
        } else if line == "ERROR" && self.commands[i] == "ATZ" {
            // a modem that has no profile to go back to: its factory's settings
            self.commands[i] = String::from("AT&F");
            self.enter(Stage::Command(i));
        } else if line == "OK" || line == "ERROR" || line.starts_with("NO CARRIER") || line.starts_with("+CME ERROR") {
            self.stage = Stage::Down(format!("{} answered {line}", self.commands[i]));
        }
    }

    fn frame_byte(&mut self, b: u8) {
        match b {
            FLAG => {
                self.escaped = false;
                let f = std::mem::take(&mut self.frame);
                if let Some((protocol, body)) = unframed(&f) {
                    self.heard(protocol, body);
                }
            }
            ESCAPE => self.escaped = true,
            _ => {
                self.frame.push(if self.escaped { b ^ 0x20 } else { b });
                self.escaped = false;
            }
        }
    }

    fn enter(&mut self, stage: Stage) {
        self.stage = stage;
        (self.ours, self.theirs) = (false, false);
        self.again();
    }

    fn packet(&mut self, protocol: u16, code: u8, body: &[u8]) {
        self.id = self.id.wrapping_add(1);
        self.answer(protocol, code, self.id, body);
    }

    fn answer(&mut self, protocol: u16, code: u8, id: u8, body: &[u8]) {
        let mut p = vec![code, id];
        p.extend((body.len() as u16 + 4).to_be_bytes());
        p.extend_from_slice(body);
        self.out.extend(framed(protocol, &p));
    }

    fn ask_address(&mut self) {
        let (address, dns) = (self.address, self.dns);
        let mut o: Vec<(u8, &[u8])> = vec![(ppp::OPT_IP_ADDRESS, &address)];
        if self.ask_dns {
            o.push((ppp::OPT_PRIMARY_DNS, &dns[0]));
            o.push((OPT_SECONDARY_DNS, &dns[1]));
        }
        self.packet(ppp::IPCP, ppp::CONF_REQ, &written(&o));
    }

    /// A PPP packet heard.
    fn heard(&mut self, protocol: u16, body: &[u8]) {
        if protocol == IPV4 {
            self.packets.push(body.to_vec());
            return;
        }
        let [code, id, hi, lo, ref rest @ ..] = *body else {
            return;
        };
        let n = usize::from(u16::from_be_bytes([hi, lo])).saturating_sub(4);
        let Some(data) = rest.get(..n) else { return };
        match (protocol, code) {
            (LCP, TERM_REQ) => {
                self.answer(LCP, TERM_ACK, id, &[]);
                self.stage = Stage::Down(String::from("the phone ended the connection"));
            }
            (LCP, TERM_ACK) => self.stage = Stage::Down(String::from("hung up")),
            (LCP, ECHO_REQ) => self.answer(LCP, ECHO_REPLY, id, &[0; 4]),
            (LCP | ppp::IPCP, ppp::CONF_REQ) => self.theirs_asked(protocol, id, data),
            (LCP | ppp::IPCP, ppp::CONF_ACK) => {
                self.ours = true;
                self.agreed(protocol);
            }
            (ppp::IPCP, ppp::CONF_NAK) => {
                for (t, v) in options(data) {
                    let Ok(v) = <[u8; 4]>::try_from(v) else { continue };
                    match t {
                        ppp::OPT_IP_ADDRESS => self.address = v,
                        ppp::OPT_PRIMARY_DNS => self.dns[0] = v,
                        OPT_SECONDARY_DNS => self.dns[1] = v,
                        _ => {}
                    }
                }
                self.ask_address();
            }
            (ppp::IPCP, ppp::CONF_REJ) => {
                self.ask_dns = false;
                self.ask_address();
            }
            (ppp::PAP, ppp::PAP_AUTH_ACK) => self.enter(Stage::Address),
            (ppp::PAP, _) => self.stage = Stage::Down(String::from("the phone refused the empty password")),
            _ => {}
        }
    }

    /// The phone's Configure-Request: taken as it is, but for a password protocol other than PAP.
    fn theirs_asked(&mut self, protocol: u16, id: u8, data: &[u8]) {
        let auth = options(data)
            .into_iter()
            .find(|(t, _)| protocol == LCP && *t == OPT_AUTH);
        let pap = ppp::PAP.to_be_bytes();
        match auth {
            Some((_, v)) if v != pap => self.answer(protocol, ppp::CONF_NAK, id, &written(&[(OPT_AUTH, &pap)])),
            _ => {
                self.answer(protocol, ppp::CONF_ACK, id, data);
                self.theirs = true;
                if protocol == LCP {
                    self.ask_password = auth.is_some();
                }
                self.agreed(protocol);
            }
        }
    }

    /// Goes on once both sides of `protocol` are acknowledged.
    fn agreed(&mut self, protocol: u16) {
        if !(self.ours && self.theirs) {
            return;
        }
        match (&self.stage, protocol) {
            (Stage::Link, LCP) if self.ask_password => self.enter(Stage::Password),
            (Stage::Link, LCP) => self.enter(Stage::Address),
            (Stage::Address, ppp::IPCP) => self.stage = Stage::Up,
            _ => {}
        }
    }
}

/// The folder of the call `what`'s files: `modem/<what>` in the one `NGFXE_LINK_KEEP` names, emptied and kept, else a
/// temporary one removed on drop.
///
/// # Errors
/// `NGFXE_LINK_KEEP` lies in a git tree, or the folder cannot be made.
pub fn folder(what: &str) -> Result<TempDir, String> {
    TempDir::in_or_fresh("NGFXE_LINK_KEEP", &format!("modem/{what}"), "modem")
}

/// A UDP packet from `src` to `dst`, its checksums filled in as a PC's are.
#[must_use]
pub fn udp(src: ([u8; 4], u16), dst: ([u8; 4], u16), data: &[u8]) -> Vec<u8> {
    let sum = |parts: &[&[u8]]| -> u16 {
        let all = parts.concat();
        let mut s: u32 = all
            .chunks(2)
            .map(|c| u32::from(c[0]) << 8 | u32::from(c.get(1).copied().unwrap_or(0)))
            .sum();
        while s > 0xFFFF {
            s = (s & 0xFFFF) + (s >> 16);
        }
        !(s as u16)
    };
    let n = data.len() as u16 + 8;
    let mut u = [src.1.to_be_bytes(), dst.1.to_be_bytes(), n.to_be_bytes(), [0, 0]].concat();
    u.extend_from_slice(data);
    let pseudo = [&src.0[..], &dst.0, &[0, 17], &n.to_be_bytes()].concat();
    let c = sum(&[&pseudo, &u]).to_be_bytes();
    u[6..8].copy_from_slice(&c);
    let mut ip = vec![0x45, 0];
    ip.extend((n + 20).to_be_bytes());
    ip.extend([0, 1, 0, 0, 64, 17, 0, 0]);
    ip.extend(src.0);
    ip.extend(dst.0);
    let c = sum(&[&ip]).to_be_bytes();
    ip[10..12].copy_from_slice(&c);
    ip.extend(u);
    ip
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The packets of `protocol` in what `d` says: code, id, body.
    fn said(d: &mut Dialup, protocol: u16) -> Vec<(u8, u8, Vec<u8>)> {
        let mut ear = Dialup::new("x");
        ear.stage = Stage::Up;
        let mut out = Vec::new();
        for b in d.say() {
            if b == FLAG
                && let Some((p, f)) = unframed(&std::mem::take(&mut ear.frame))
            {
                assert_eq!(p, protocol, "the protocol spoken");
                out.push((f[0], f[1], f[4..].to_vec()));
            } else if b != FLAG {
                ear.frame_byte(b);
            }
        }
        out
    }

    fn phone(protocol: u16, code: u8, id: u8, body: &[u8]) -> Vec<u8> {
        let mut p = vec![code, id];
        p.extend((body.len() as u16 + 4).to_be_bytes());
        p.extend_from_slice(body);
        framed(protocol, &p)
    }

    #[test]
    fn a_frame_is_checked_and_reads_back() {
        // the check value of the FCS (CRC-16/X-25)
        assert_eq!(!fcs16(0xFFFF, b"123456789"), 0x906E);
        let f = framed(0x0021, &[0x7E, 0x7D, 0x00, 0x45]);
        assert!(f.starts_with(&[
            0x7E, 0xFF, 0x7D, 0x23, 0x7D, 0x20, 0x21, 0x7D, 0x5E, 0x7D, 0x5D, 0x7D, 0x20, 0x45
        ]));
        let mut d = Dialup::new("x");
        d.stage = Stage::Up;
        d.hear(&f);
        assert_eq!(d.packets, [vec![0x7E, 0x7D, 0x00, 0x45]]);
        let mut broken = f;
        broken[13] ^= 1;
        d.hear(&broken);
        assert_eq!(d.packets.len(), 1, "a broken frame is dropped");
    }

    #[test]
    fn a_call_goes_from_the_commands_to_an_address() {
        let mut d = Dialup::new("internet");
        assert_eq!(d.say(), b"ATZ\r");
        d.hear(b"ATZ\r\r\nOK\r\n");
        assert_eq!(d.say(), b"AT+CGDCONT=1,\"IP\",\"internet\"\r");
        d.hear(b"\r\nOK\r\n");
        assert_eq!(d.say(), b"ATD*99***1#\r");
        d.hear(b"\r\nCONNECT\r\n");
        assert_eq!(d.stage, Stage::Link);
        assert_eq!(said(&mut d, LCP), [(ppp::CONF_REQ, 1, vec![])]);
        // CHAP is asked for, PAP is offered instead
        d.hear(&phone(LCP, ppp::CONF_REQ, 7, &[OPT_AUTH, 5, 0xC2, 0x23, 5]));
        assert_eq!(said(&mut d, LCP), [(ppp::CONF_NAK, 7, vec![OPT_AUTH, 4, 0xC0, 0x23])]);
        d.hear(&phone(LCP, ppp::CONF_REQ, 8, &[OPT_AUTH, 4, 0xC0, 0x23]));
        assert_eq!(said(&mut d, LCP)[0].0, ppp::CONF_ACK);
        d.hear(&phone(LCP, ppp::CONF_ACK, 1, &[]));
        assert_eq!(d.stage, Stage::Password);
        assert_eq!(said(&mut d, ppp::PAP), [(ppp::PAP_AUTH_REQ, 2, vec![0, 0])]);
        d.hear(&phone(ppp::PAP, ppp::PAP_AUTH_ACK, 2, &[0]));
        assert_eq!(d.stage, Stage::Address);
        let asked = said(&mut d, ppp::IPCP);
        assert_eq!(options(&asked[0].2).len(), 3);
        d.hear(&phone(
            ppp::IPCP,
            ppp::CONF_NAK,
            3,
            &[3, 6, 10, 64, 1, 5, 0x81, 6, 10, 64, 0, 1],
        ));
        assert_eq!((d.address, d.dns[0]), ([10, 64, 1, 5], [10, 64, 0, 1]));
        assert_eq!(options(&said(&mut d, ppp::IPCP)[0].2)[0], (3, &[10, 64, 1, 5][..]));
        d.hear(&phone(ppp::IPCP, ppp::CONF_REQ, 1, &[3, 6, 10, 0, 0, 1]));
        d.hear(&phone(ppp::IPCP, ppp::CONF_ACK, 4, &[]));
        assert_eq!(d.stage, Stage::Up);
    }

    #[test]
    fn a_refused_command_ends_the_call_with_its_words() {
        let mut d = Dialup::new("x");
        // no profile to go back to: the factory's settings instead
        d.hear(b"\r\nERROR\r\n");
        assert_eq!((d.stage.clone(), d.say()), (Stage::Command(0), b"ATZ\rAT&F\r".to_vec()));
        d.hear(b"\r\nERROR\r\n");
        assert_eq!(d.stage, Stage::Down(String::from("AT&F answered ERROR")));
    }

    #[test]
    fn a_udp_packet_has_a_pcs_checksums() {
        let p = udp(([10, 64, 1, 5], 1025), ([10, 64, 0, 1], 53), b"abc");
        assert_eq!((p.len(), p[9], &p[2..4]), (31, 17, &[0, 31][..]));
        let sum: u32 = p[..20].chunks(2).map(|c| u32::from(c[0]) << 8 | u32::from(c[1])).sum();
        assert_eq!((sum & 0xFFFF) + (sum >> 16), 0xFFFF);
    }
}
