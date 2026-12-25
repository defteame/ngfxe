// SPDX-License-Identifier: MPL-2.0

//! IrLMP over the IrLAP connection (IrLMP 1.1, Tiny TP 1.1): LSAP connections, the IAS server on LSAP 0 and its
//! client, and Tiny TP's credits where a service uses it.
//!
//! **Tiny TP as the phone sends it.** Data goes in PDUs sized to the far end's IrLAP frames, without the segmentation
//! bit: OBEX runs over Tiny TP as a stream and cuts its packets by their own length. Credit is granted back as data
//! goes out; when the far end runs low, a PDU without data (which spends none) carries credit back (Tiny TP §2.2.3).

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::{Error, NICKNAME, Peer, repr};
use ngfxe_bytes::hex::HexSpaced;

/// LM-Connect request.
pub const LM_CONNECT: u8 = 0x01;
/// LM-Connect confirm.
pub const LM_CONNECT_CNF: u8 = 0x81;
/// LM-Disconnect.
pub const LM_DISC: u8 = 0x02;
/// The IAS server's LSAP.
pub const IAS_LSAP: u8 = 0x00;
/// Our OBEX server's LSAP.
pub const OBEX_LSAP: u8 = 0x05;
/// The LSAP of the service a caller offers ([`Peer::offer`]).
pub const SERVICE_LSAP: u8 = 0x06;
/// Our IAS client's LSAP (and, one up, our OBEX client's).
pub const OUR_CLIENT_LSAP: u8 = 0x11;
/// IAS GetValueByClass.
pub const IAS_GETVALUEBYCLASS: u8 = 0x04;
/// The credit this side keeps granted.
const CREDIT: i64 = 14;
/// Tiny TP's connect parameters: the initial credit (with the parameter bit), MaxSduSize 0x2000.
pub const TTP_CONNECT: [u8; 6] = [0x80 | 14, 0x04, 0x01, 0x02, 0x20, 0x00];

/// What IrLMP delivered to a session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A connection on our LSAP is up.
    Connected(u8),
    /// The far end disconnected our LSAP.
    Disconnected(u8),
    /// Data for our LSAP (a whole Tiny TP SDU where Tiny TP runs).
    Data(u8, Vec<u8>),
}

/// An LSAP connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conn {
    /// The far end's LSAP.
    pub peer: u8,
    /// Tiny TP runs on it.
    pub ttp: bool,
    /// PDUs we may send.
    pub send_credit: i64,
    /// PDUs the far end may send.
    pub recv_credit: i64,
    /// Tiny TP PDUs waiting for credit.
    pub out: VecDeque<Vec<u8>>,
    /// A segmented SDU so far.
    pub sdu: Vec<u8>,
    /// The connection is up.
    pub up: bool,
}

/// An IAS integer value.
#[must_use]
pub fn ias_int(v: u32) -> Vec<u8> {
    let mut out = vec![0x01];
    out.extend_from_slice(&v.to_be_bytes());
    out
}

/// An IAS user string (ASCII).
#[must_use]
pub fn ias_string(s: &str) -> Vec<u8> {
    let mut out = vec![0x03, 0x00, s.len() as u8];
    out.extend_from_slice(s.as_bytes());
    out
}

/// Our IAS table: the value of (class, attribute).
#[must_use]
pub fn ias_value(class: &str, attr: &str) -> Option<Vec<u8>> {
    match (class, attr) {
        ("Device", "DeviceName") => Some(ias_string(NICKNAME)),
        ("Device", "IrLMPSupport") => Some(vec![0x02, 0x00, 0x03, 0x01, 0x00, 0x00]),
        ("OBEX" | "OBEX:IrXfer", TTP_LSAP) => Some(ias_int(u32::from(OBEX_LSAP))),
        _ => None,
    }
}

/// The attribute that says where a service over Tiny TP is.
const TTP_LSAP: &str = "IrDA:TinyTP:LsapSel";

/// Our IAS table's classes.
const IAS_CLASSES: [&str; 3] = ["Device", "OBEX", "OBEX:IrXfer"];

/// An LMP PDU: the destination LSAP (0x80 on a control PDU), the source LSAP, the rest.
#[must_use]
pub fn pdu(dlsap: u8, slsap: u8, data: &[u8], ctrl: bool) -> Vec<u8> {
    let mut out = vec![(if ctrl { 0x80 } else { 0 }) | dlsap, slsap];
    out.extend_from_slice(data);
    out
}

impl Peer {
    /// A new connection record on our LSAP `lsap` to the far end's `peer`.
    pub fn new_conn(&mut self, lsap: u8, peer: u8, ttp: bool) -> &mut Conn {
        let c = self.conns.entry(lsap).or_default();
        *c = Conn {
            peer,
            ttp,
            ..Conn::default()
        };
        c
    }

    /// The connection on our LSAP `lsap`.
    #[must_use]
    pub fn conn(&self, lsap: u8) -> Option<&Conn> {
        self.conns.get(&lsap)
    }

    /// A control PDU queued for the phone.
    pub fn send_ctrl(&mut self, dlsap: u8, slsap: u8, op: u8, param: u8, user: &[u8]) {
        let mut d = vec![op, param];
        d.extend_from_slice(user);
        self.queue(pdu(dlsap, slsap, &d, true));
    }

    /// Sends Tiny TP data on our LSAP `lsap`, in PDUs sized to the far end's frames.
    ///
    /// # Errors
    ///
    /// [`Error::Protocol`] when there is no connection on `lsap` (the far end dropped it).
    pub fn ttp_send(&mut self, lsap: u8, sdu: &[u8]) -> Result<(), Error> {
        let seg = self.max_i.saturating_sub(3).max(1);
        let Some(c) = self.conns.get_mut(&lsap) else {
            return Err(Error::Protocol(format!("no connection on LSAP {lsap:#x}")));
        };
        if sdu.is_empty() {
            c.out.push_back(vec![0x00]);
        }
        for piece in sdu.chunks(seg) {
            let mut p = vec![0x00];
            p.extend_from_slice(piece);
            c.out.push_back(p);
        }
        self.flush(lsap);
        Ok(())
    }

    /// Sends what Tiny TP credit allows on `lsap`, granting credit back as it goes.
    pub fn flush(&mut self, lsap: u8) {
        let mut ready = Vec::new();
        if let Some(c) = self.conns.get_mut(&lsap) {
            while c.send_credit > 0 {
                let Some(mut p) = c.out.pop_front() else { break };
                let grant = (CREDIT - c.recv_credit).clamp(0, 0x7F);
                p[0] |= grant as u8;
                c.recv_credit += grant;
                c.send_credit -= 1;
                ready.push(pdu(c.peer, lsap, &p, false));
            }
        }
        for p in ready {
            self.queue(p);
        }
    }

    /// Takes what IrLAP delivered: control PDUs, IAS queries to our server, data for our connections.
    ///
    /// # Errors
    ///
    /// [`Error::Protocol`] for an IAS query too short to read.
    pub fn lmp_take(&mut self) -> Result<(), Error> {
        while let Some(d) = self.rxq.pop_front() {
            if d.len() < 2 {
                continue;
            }
            let (ctrl, dlsap, slsap) = (d[0] & 0x80 != 0, d[0] & 0x7F, d[1] & 0x7F);
            if ctrl {
                let op = d.get(2).copied().unwrap_or(0);
                let user = d.get(4..).unwrap_or(&[]);
                match op {
                    LM_CONNECT => self.on_connect(dlsap, slsap, user),
                    LM_CONNECT_CNF => {
                        if let Some(c) = self.conns.get_mut(&dlsap) {
                            c.peer = slsap;
                            c.up = true;
                            if c.ttp
                                && let Some(&u) = user.first()
                            {
                                c.send_credit += i64::from(u & 0x7F);
                            }
                            self.events.push(Event::Connected(dlsap));
                        }
                    }
                    LM_DISC => {
                        self.events.push(Event::Disconnected(dlsap));
                        self.conns.remove(&dlsap);
                    }
                    _ => {}
                }
                continue;
            }
            let Some(ttp) = self.conns.get(&dlsap).map(|c| c.ttp) else {
                continue;
            };
            if dlsap == IAS_LSAP && !ttp {
                self.on_ias(slsap, &d[2..])?;
                continue;
            }
            if !ttp {
                self.events.push(Event::Data(dlsap, d[2..].to_vec()));
                continue;
            }
            if d.len() <= 2 {
                continue;
            }
            let mut sdu_done = None;
            if let Some(c) = self.conns.get_mut(&dlsap) {
                c.send_credit += i64::from(d[2] & 0x7F);
                if d.len() > 3 {
                    c.recv_credit = (c.recv_credit - 1).max(0); // one without data spends none (Tiny TP §2.2.3)
                }
                c.sdu.extend_from_slice(&d[3..]);
                if d[2] & 0x80 == 0 && (d.len() > 3 || !c.sdu.is_empty()) {
                    sdu_done = Some(core::mem::take(&mut c.sdu));
                }
            }
            if let Some(sdu) = sdu_done {
                self.events.push(Event::Data(dlsap, sdu));
            }
            self.flush(dlsap);
            let mut credit_pdu = None;
            if let Some(c) = self.conns.get_mut(&dlsap)
                && c.recv_credit < 4
                && c.out.is_empty()
            {
                // Tiny TP §2.2.3: a PDU without data spends no credit and can carry some back
                let grant = CREDIT - c.recv_credit;
                c.recv_credit += grant;
                credit_pdu = Some(pdu(c.peer, dlsap, &[grant as u8], false));
            }
            if let Some(p) = credit_pdu {
                self.queue(p);
            }
        }
        Ok(())
    }

    /// Offers a service over Tiny TP: the IAS names `class` at [`SERVICE_LSAP`], and a connection to it is taken.
    pub fn offer(&mut self, class: &'static str) {
        self.offers = Some(class);
    }

    /// The far end connects to one of our LSAPs: the IAS server, OBEX or the service offered (Tiny TP), or nothing ("no
    /// such LSAP").
    fn on_connect(&mut self, dlsap: u8, slsap: u8, user: &[u8]) {
        match dlsap {
            IAS_LSAP => {
                self.new_conn(IAS_LSAP, slsap, false).up = true;
                self.send_ctrl(slsap, IAS_LSAP, LM_CONNECT_CNF, 0, &[]);
                self.log_info(&format!("IAS: the far end's LSAP {slsap:#x} connects to ours"));
            }
            OBEX_LSAP => self.on_service(OBEX_LSAP, "OBEX", slsap, user),
            SERVICE_LSAP if let Some(class) = self.offers => self.on_service(SERVICE_LSAP, class, slsap, user),
            _ => self.send_ctrl(slsap, dlsap, LM_DISC, 0x03, &[]),
        }
    }

    /// The far end connects to the service `name` on our LSAP `lsap`, over Tiny TP.
    fn on_service(&mut self, lsap: u8, name: &str, slsap: u8, user: &[u8]) {
        let c = self.new_conn(lsap, slsap, true);
        c.up = true;
        c.send_credit = user.first().map_or(0, |&u| i64::from(u & 0x7F));
        c.recv_credit = CREDIT;
        let credit = c.send_credit;
        self.send_ctrl(slsap, lsap, LM_CONNECT_CNF, 0, &TTP_CONNECT);
        self.log_info(&format!(
            "Tiny TP: the far end's LSAP {slsap:#x} connects to {name}; it grants {credit} credit(s)"
        ));
        self.events.push(Event::Connected(lsap));
    }

    /// An IAS query to our server: GetValueByClass answered from our table; any other operation refused.
    fn on_ias(&mut self, peer: u8, q: &[u8]) -> Result<(), Error> {
        let Some(&q0) = q.first() else { return Ok(()) };
        let op = q0 & 0x3F;
        if op != IAS_GETVALUEBYCLASS {
            self.queue(pdu(peer, IAS_LSAP, &[0x80 | op, 0xFF], false));
            return Ok(());
        }
        let short = || Error::Protocol(format!("a short IAS query: {}", HexSpaced(q)));
        let n = usize::from(*q.get(1).ok_or_else(short)?);
        let latin1 = |b: &[u8]| b.iter().map(|&x| char::from(x)).collect::<String>();
        let class = latin1(q.get(2..(2 + n).min(q.len())).unwrap_or(&[]));
        let m = usize::from(*q.get(2 + n).ok_or_else(short)?);
        let attr = latin1(q.get((3 + n).min(q.len())..(3 + n + m).min(q.len())).unwrap_or(&[]));
        let offered = self.offers == Some(class.as_str());
        let val = ias_value(&class, &attr)
            .or_else(|| (offered && attr == TTP_LSAP).then(|| ias_int(u32::from(SERVICE_LSAP))));
        self.log_info(&format!(
            "IAS: GetValueByClass({}, {}) -> {}",
            repr(&class),
            repr(&attr),
            val.as_deref()
                .map_or_else(|| String::from("no such"), |v| HexSpaced(v).to_string())
        ));
        match val {
            None => {
                let rc = if offered || IAS_CLASSES.contains(&class.as_str()) {
                    2
                } else {
                    1
                };
                self.queue(pdu(peer, IAS_LSAP, &[0x80 | op, rc], false));
            }
            Some(v) => {
                let mut a = vec![0x80 | op, 0x00, 0x00, 0x01, 0x00, 0x00];
                a.extend(v);
                self.queue(pdu(peer, IAS_LSAP, &a, false));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Options;
    use super::*;
    use crate::io::Io;

    #[test]
    fn the_ias_table_answers_obex_and_the_device_name() {
        assert_eq!(
            ias_value("OBEX", "IrDA:TinyTP:LsapSel"),
            Some(vec![0x01, 0, 0, 0, 0x05])
        );
        assert_eq!(
            ias_value("OBEX:IrXfer", "IrDA:TinyTP:LsapSel"),
            Some(vec![0x01, 0, 0, 0, 0x05])
        );
        assert_eq!(
            ias_value("Device", "DeviceName"),
            Some(b"\x03\x00\x08ngfxe PC".to_vec())
        );
        assert_eq!(ias_value("IrLPT", "IrDA:IrLMP:LsapSel"), None);
    }

    #[test]
    fn repr_quotes_and_escapes() {
        assert_eq!(repr("OBEX"), "'OBEX'");
        assert_eq!(repr("it's"), "\"it's\"");
        assert_eq!(repr("a\nb"), "'a\\nb'");
    }

    #[test]
    fn a_packet_that_only_grants_credit_spends_none() {
        let opts = Options {
            seed: 1,
            log: None,
            raw: false,
        };
        let mut p = Peer::new(Io::new(core::time::Duration::ZERO), opts);
        let c = p.new_conn(OBEX_LSAP, 0x12, true);
        (c.up, c.send_credit, c.recv_credit) = (true, 1, CREDIT);
        for _ in 0..200 {
            p.rxq.push_back(pdu(OBEX_LSAP, 0x12, &[1], false));
        }
        p.rxq.push_back(pdu(OBEX_LSAP, 0x12, b"\x00data", false));
        p.lmp_take().expect("taken");
        assert_eq!(p.events, [Event::Data(OBEX_LSAP, b"data".to_vec())]);
        p.ttp_send(OBEX_LSAP, b"ours").expect("sent");
        // the one packet with data is all there is to give back
        assert_eq!(p.txq, [pdu(0x12, OBEX_LSAP, b"\x01ours", false)]);
        assert_eq!(p.conn(OBEX_LSAP).map(|c| c.recv_credit), Some(CREDIT));
    }
}
