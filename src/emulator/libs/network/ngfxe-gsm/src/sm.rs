// SPDX-License-Identifier: MPL-2.0

//! GPRS session management (3GPP TS 24.008 §6.1.3, §9.5, §10.5.6): the message types, the ACTIVATE PDP CONTEXT
//! REQUEST reader, the network's answers, and the protocol configuration options (§10.5.6.3), whose PPP packets are
//! answered as a GGSN does ([`build_pco`]).
//!
//! Written from the specifications; reads any conforming request. The handsets' requests were measured \[C\].
//!
//! The transaction identifier (24.007 §11.2.3.1.3) is bits 5..7 of the first octet, with the TI flag in bit 8 (0 from
//! the side that allocated the TI, 1 from the other). Value 7 announces an extension octet, which is not read: a
//! request with TI 7 is refused.

/// ACTIVATE PDP CONTEXT REQUEST (table 10.4a).
pub const ACTIVATE_REQUEST: u8 = 0x41;
/// ACTIVATE PDP CONTEXT ACCEPT.
pub const ACTIVATE_ACCEPT: u8 = 0x42;
/// ACTIVATE PDP CONTEXT REJECT.
pub const ACTIVATE_REJECT: u8 = 0x43;
/// DEACTIVATE PDP CONTEXT REQUEST.
pub const DEACTIVATE_REQUEST: u8 = 0x46;
/// DEACTIVATE PDP CONTEXT ACCEPT.
pub const DEACTIVATE_ACCEPT: u8 = 0x47;
/// MODIFY PDP CONTEXT REQUEST (MS to network).
pub const MODIFY_REQUEST_MS: u8 = 0x4A;
/// MODIFY PDP CONTEXT ACCEPT (network to MS).
pub const MODIFY_ACCEPT_NET: u8 = 0x4B;
/// SM STATUS.
pub const STATUS: u8 = 0x55;

/// The access point name, TLV (§9.5.1).
pub const IEI_APN: u8 = 0x28;
/// The protocol configuration options, TLV.
pub const IEI_PCO: u8 = 0x27;
/// The PDP address, TLV (§9.5.2).
pub const IEI_PDP_ADDRESS: u8 = 0x2B;

/// SM cause (§10.5.6.6): requested service option not subscribed.
pub const CAUSE_NOT_SUBSCRIBED: u8 = 33;
/// SM cause (§10.5.6.6): regular deactivation.
pub const CAUSE_REGULAR_DEACTIVATION: u8 = 36;
/// SM cause: message type non-existent or not implemented.
pub const CAUSE_MSG_NOT_IMPLEMENTED: u8 = 97;
/// SM cause: invalid mandatory information.
pub const CAUSE_INVALID_MANDATORY: u8 = 96;

/// PDP type organisation IETF (§10.5.6.4).
pub const PDP_ORG_IETF: u8 = 0x01;
/// PDP type number IPv4 in the IETF organisation.
pub const PDP_TYPE_IPV4: u8 = 0x21;

/// PPP protocol numbers, codes and IPCP options in the protocol configuration options.
pub mod ppp {
    /// PAP (RFC 1334).
    pub const PAP: u16 = 0xC023;
    /// CHAP (RFC 1994).
    pub const CHAP: u16 = 0xC223;
    /// IPCP (RFC 1332).
    pub const IPCP: u16 = 0x8021;
    /// LCP/IPCP code: Configure-Request.
    pub const CONF_REQ: u8 = 1;
    /// Configure-Ack.
    pub const CONF_ACK: u8 = 2;
    /// Configure-Nak.
    pub const CONF_NAK: u8 = 3;
    /// Configure-Reject.
    pub const CONF_REJ: u8 = 4;
    /// PAP: Authenticate-Request.
    pub const PAP_AUTH_REQ: u8 = 1;
    /// PAP: Authenticate-Ack.
    pub const PAP_AUTH_ACK: u8 = 2;
    /// CHAP: Response, to a challenge the MS made up itself (24.008 §10.5.6.3 NOTE).
    pub const CHAP_RESPONSE: u8 = 2;
    /// CHAP: Success.
    pub const CHAP_SUCCESS: u8 = 3;
    /// IPCP option: IP-Address (RFC 1332 §3.3).
    pub const OPT_IP_ADDRESS: u8 = 3;
    /// IPCP option: Primary-DNS-Server (RFC 1877 §1.1).
    pub const OPT_PRIMARY_DNS: u8 = 0x81;
    /// IPCP option: Primary-NBNS-Server.
    pub const OPT_PRIMARY_NBNS: u8 = 0x82;
    /// IPCP option: Secondary-DNS-Server.
    pub const OPT_SECONDARY_DNS: u8 = 0x83;
    /// IPCP option: Secondary-NBNS-Server.
    pub const OPT_SECONDARY_NBNS: u8 = 0x84;
}

/// The transaction identifier (value 0..6, flag) in a message's first octet; `None` for an extended TI (value 7) or
/// a protocol discriminator other than SM.
#[must_use]
pub fn ti_of(m: &[u8]) -> Option<(u8, bool)> {
    let &b = m.first()?;
    if b & 0x0F != crate::l3::PD_SM || (b >> 4) & 7 == 7 {
        return None;
    }
    Some(((b >> 4) & 7, b & 0x80 != 0))
}

/// First octet of the network's answer in the MS's transaction `ti`, TI flag set (24.007 §11.2.3.1.3).
#[must_use]
pub const fn answer_octet(ti: u8) -> u8 {
    0x80 | ((ti & 7) << 4) | crate::l3::PD_SM
}

/// An ACTIVATE PDP CONTEXT REQUEST (§9.5.1): the mandatory part and the optional IEs the network uses, as slices of
/// the message.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ActivateRequest<'a> {
    /// Transaction identifier value.
    pub ti: u8,
    /// Requested NSAPI (§10.5.6.2: 5..15 are the MS's).
    pub nsapi: u8,
    /// Requested LLC SAPI (§10.5.6.9).
    pub sapi: u8,
    /// Requested QoS value (§10.5.6.5; 3 octets from a release-97 MS).
    pub qos: &'a [u8],
    /// Requested PDP address value (§10.5.6.4: organisation, type, static address if any).
    pub pdp_address: &'a [u8],
    /// Access point name value (§10.5.6.1: length-prefixed labels); empty when absent.
    pub apn: &'a [u8],
    /// Protocol configuration options value; empty when absent.
    pub pco: &'a [u8],
}

/// An LV at `k`: its value and the index past it.
fn lv(m: &[u8], k: usize) -> Option<(&[u8], usize)> {
    let n = usize::from(*m.get(k)?);
    let v = m.get(k + 1..k + 1 + n)?;
    Some((v, k + 1 + n))
}

/// Reads an ACTIVATE PDP CONTEXT REQUEST; `None` if it is not one or its mandatory part is cut short. Optional IEs
/// are walked by format (24.007 §11.2.1.1: a type 1 IE has bit 8 of its IEI set, the others here are TLV); an IE cut
/// short ends the walk.
#[must_use]
pub fn parse_activate_request(m: &[u8]) -> Option<ActivateRequest<'_>> {
    let (ti, _) = ti_of(m)?;
    if *m.get(1)? != ACTIVATE_REQUEST {
        return None;
    }
    let nsapi = *m.get(2)? & 0x0F;
    let sapi = *m.get(3)? & 0x0F;
    let (qos, k) = lv(m, 4)?;
    let (pdp_address, mut k) = lv(m, k)?;
    let mut r = ActivateRequest {
        ti,
        nsapi,
        sapi,
        qos,
        pdp_address,
        apn: &[],
        pco: &[],
    };
    while k < m.len() {
        let iei = m[k];
        if iei & 0x80 != 0 {
            k += 1; // type 1 (request type, device properties)
            continue;
        }
        let Some((v, next)) = lv(m, k + 1) else { break };
        match iei {
            IEI_APN => r.apn = v,
            IEI_PCO => r.pco = v,
            _ => {}
        }
        k = next;
    }
    Some(r)
}

/// Writes the access point name (§10.5.6.1, 23.003 §9.1: length-prefixed labels, as in DNS) into `out` as a dotted
/// name and returns its length. A label that runs past the IE or past `out` ends the name.
pub fn apn_text(apn: &[u8], out: &mut [u8]) -> usize {
    let (mut i, mut o) = (0usize, 0usize);
    while i < apn.len() {
        let n = usize::from(apn[i]);
        i += 1;
        if i + n > apn.len() || o + n + usize::from(o != 0) > out.len() {
            break;
        }
        if o != 0 {
            out[o] = b'.';
            o += 1;
        }
        out[o..o + n].copy_from_slice(&apn[i..i + n]);
        o += n;
        i += n;
    }
    o
}

/// What the handset's PPP packets ask of the network.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct PcoAsked {
    /// Identifier of a PAP Authenticate-Request.
    pub pap: Option<u8>,
    /// Identifier of a CHAP Response.
    pub chap: Option<u8>,
    /// Identifier of an IPCP Configure-Request.
    pub ipcp: Option<u8>,
    /// IPCP asks for the primary DNS server (RFC 1877 §1.1).
    pub dns1: bool,
    /// IPCP asks for the secondary DNS server.
    pub dns2: bool,
    /// IPCP names an IP address (RFC 1332 §3.3).
    pub ip: bool,
    /// Other IPCP options as they came (type, length, value), for a Configure-Reject returning them unmodified
    /// (RFC 1661 §5.4); as many as fit.
    pub rejected: [u8; 32],
    /// Octets used in `rejected`.
    pub n_rejected: u8,
}

/// Reads the handset's protocol configuration options (§10.5.6.3): the configuration protocol must be PPP (0); each
/// container is `[protocol u16][length][contents]`.
#[must_use]
pub fn parse_pco(pco: &[u8]) -> PcoAsked {
    let mut a = PcoAsked::default();
    if pco.first().is_none_or(|&b| b & 0x07 != 0) {
        return a;
    }
    let mut k = 1usize;
    while k + 3 <= pco.len() {
        let proto = u16::from_be_bytes([pco[k], pco[k + 1]]);
        let n = usize::from(pco[k + 2]);
        let Some(c) = pco.get(k + 3..k + 3 + n) else { break };
        k += 3 + n;
        if c.len() < 4 {
            continue;
        }
        let (code, id) = (c[0], c[1]);
        match proto {
            ppp::PAP if code == ppp::PAP_AUTH_REQ => a.pap = Some(id),
            ppp::CHAP if code == ppp::CHAP_RESPONSE => a.chap = Some(id),
            ppp::IPCP if code == ppp::CONF_REQ => {
                a.ipcp = Some(id);
                let plen = usize::from(u16::from_be_bytes([c[2], c[3]])).min(c.len());
                let mut o = 4usize;
                while o + 2 <= plen {
                    let (t, l) = (c[o], usize::from(c[o + 1]));
                    if l < 2 || o + l > plen {
                        break;
                    }
                    match t {
                        ppp::OPT_PRIMARY_DNS => a.dns1 = true,
                        ppp::OPT_SECONDARY_DNS => a.dns2 = true,
                        ppp::OPT_IP_ADDRESS => a.ip = true,
                        _ => {
                            let at = usize::from(a.n_rejected);
                            if let Some(d) = a.rejected.get_mut(at..at + l) {
                                d.copy_from_slice(&c[o..o + l]);
                                a.n_rejected += l as u8;
                            }
                        }
                    }
                    o += l;
                }
            }
            _ => {}
        }
    }
    a
}

/// A bounded writer into `b`, `n` octets written.
struct W<'a> {
    b: &'a mut [u8],
    n: usize,
}

impl W<'_> {
    fn put(&mut self, s: &[u8]) -> bool {
        let Some(d) = self.b.get_mut(self.n..self.n + s.len()) else {
            return false;
        };
        d.copy_from_slice(s);
        self.n += s.len();
        true
    }
}

/// The GGSN's protocol configuration options answering `a` (29.061 §11.2.1.3): PAP Authenticate-Ack or CHAP Success
/// (every subscriber is let in); for IPCP, a Configure-Nak with the DNS server `dns` (and the handset's address `ip`,
/// if one was named), since options asked with the zero address are "supported but incorrect", and a Configure-Reject
/// of the rest. Returns the value's length, 0 when there is nothing to answer.
pub fn build_pco(a: &PcoAsked, dns: [u8; 4], ip: [u8; 4], out: &mut [u8]) -> usize {
    let mut w = W { b: out, n: 0 };
    if !w.put(&[0x80]) {
        return 0;
    }
    if let Some(id) = a.pap {
        // Authenticate-Ack: code, identifier, length 5, message length 0
        let [hi, lo] = ppp::PAP.to_be_bytes();
        let _ = w.put(&[hi, lo, 5, ppp::PAP_AUTH_ACK, id, 0x00, 0x05, 0x00]);
    }
    if let Some(id) = a.chap {
        let [hi, lo] = ppp::CHAP.to_be_bytes();
        let _ = w.put(&[hi, lo, 4, ppp::CHAP_SUCCESS, id, 0x00, 0x04]);
    }
    if let Some(id) = a.ipcp {
        let [hi, lo] = ppp::IPCP.to_be_bytes();
        let mut opts = [0u8; 18];
        let mut n = 0usize;
        if a.ip {
            opts[n..n + 6].copy_from_slice(&[ppp::OPT_IP_ADDRESS, 6, ip[0], ip[1], ip[2], ip[3]]);
            n += 6;
        }
        if a.dns1 {
            opts[n..n + 6].copy_from_slice(&[ppp::OPT_PRIMARY_DNS, 6, dns[0], dns[1], dns[2], dns[3]]);
            n += 6;
        }
        if a.dns2 {
            opts[n..n + 6].copy_from_slice(&[ppp::OPT_SECONDARY_DNS, 6, dns[0], dns[1], dns[2], dns[3]]);
            n += 6;
        }
        if n != 0 {
            let len = 4 + n;
            let _ = w.put(&[hi, lo, len as u8, ppp::CONF_NAK, id, 0x00, len as u8]);
            let _ = w.put(&opts[..n]);
        }
        if a.n_rejected != 0 {
            let k = usize::from(a.n_rejected);
            let len = 4 + k;
            let _ = w.put(&[hi, lo, len as u8, ppp::CONF_REJ, id, 0x00, len as u8]);
            let _ = w.put(&a.rejected[..k]);
        }
    }
    if w.n == 1 { 0 } else { w.n }
}

/// Writes an ACTIVATE PDP CONTEXT ACCEPT (§9.5.2) into `out`: negotiated LLC SAPI, negotiated QoS value `qos` (as
/// long as the request's), radio priority, PDP address (IETF IPv4 `ip`) and the PCO value if not empty. Returns the
/// length, 0 if it does not fit.
pub fn build_activate_accept(
    ti: u8,
    sapi: u8,
    qos: &[u8],
    radio_priority: u8,
    ip: [u8; 4],
    pco: &[u8],
    out: &mut [u8],
) -> usize {
    let mut w = W { b: out, n: 0 };
    let mut ok = w.put(&[answer_octet(ti), ACTIVATE_ACCEPT, sapi & 0x0F, qos.len() as u8]);
    ok &= w.put(qos);
    ok &= w.put(&[radio_priority & 0x07]);
    ok &= w.put(&[
        IEI_PDP_ADDRESS,
        6,
        PDP_ORG_IETF,
        PDP_TYPE_IPV4,
        ip[0],
        ip[1],
        ip[2],
        ip[3],
    ]);
    if !pco.is_empty() {
        ok &= w.put(&[IEI_PCO, pco.len() as u8]);
        ok &= w.put(pco);
    }
    if ok { w.n } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request RH-20 04.08's browser sends with empty factory settings: NSAPI 5, SAPI 3, a release-97 QoS, a
    /// dynamic IPv4 address, no APN, PAP with empty credentials and IPCP asking for both DNS servers.
    const REQ: [u8; 42] = [
        0x0A, 0x41, 0x05, 0x03, 0x03, 0x00, 0x00, 0x1F, 0x02, 0x01, 0x21, 0x27, 0x1D, 0x80, 0xC0, 0x23, 0x06, 0x01,
        0x01, 0x00, 0x06, 0x00, 0x00, 0x80, 0x21, 0x10, 0x01, 0x01, 0x00, 0x10, 0x81, 0x06, 0x00, 0x00, 0x00, 0x00,
        0x83, 0x06, 0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn the_handsets_request_reads() {
        let r = parse_activate_request(&REQ).unwrap();
        assert_eq!((r.ti, r.nsapi, r.sapi), (0, 5, 3));
        assert_eq!(r.qos, &[0x00, 0x00, 0x1F]);
        assert_eq!(r.pdp_address, &[0x01, 0x21]);
        assert!(r.apn.is_empty());
        assert_eq!(r.pco.len(), 29);
        let a = parse_pco(r.pco);
        assert_eq!(a.pap, Some(1));
        assert_eq!(a.ipcp, Some(1));
        assert!(a.dns1 && a.dns2 && !a.ip && a.chap.is_none() && a.n_rejected == 0);
        assert!(parse_activate_request(&REQ[..8]).is_none(), "cut in the QoS");
        let mut other = REQ;
        other[1] = DEACTIVATE_REQUEST;
        assert!(parse_activate_request(&other).is_none());
    }

    #[test]
    fn an_apn_and_a_type_1_ie_are_walked() {
        let mut m = REQ[..11].to_vec();
        m.extend_from_slice(&[0x28, 9, 8, b'i', b'n', b't', b'e', b'r', b'n', b'e', b't']);
        m.push(0xA1); // request type, type 1
        m.extend_from_slice(&REQ[11..]);
        let r = parse_activate_request(&m).unwrap();
        let mut t = [0u8; 16];
        let n = apn_text(r.apn, &mut t);
        assert_eq!(&t[..n], b"internet");
        assert_eq!(r.pco.len(), 29);
        let mut t = [0u8; 32];
        let n = apn_text(&[3, b'w', b'a', b'p', 2, b'o', b'p', 9, b'x'], &mut t);
        assert_eq!(&t[..n], b"wap.op", "a label past the IE ends the name");
    }

    #[test]
    fn the_ggsn_answers_pap_chap_and_ipcp() {
        let a = parse_pco(&REQ[13..]);
        let mut out = [0u8; 64];
        let n = build_pco(&a, [10, 64, 0, 1], [10, 64, 1, 1], &mut out);
        let mut ask = a;
        ask.dns2 = false;
        ask.rejected[..6].copy_from_slice(&[0x82, 6, 0, 0, 0, 0]);
        ask.n_rejected = 6;
        let mut o2 = [0u8; 64];
        let m = build_pco(&ask, [10, 64, 0, 1], [10, 64, 1, 1], &mut o2);
        assert_eq!(
            &o2[22..m],
            &[0x80, 0x21, 10, 4, 1, 0, 10, 0x82, 6, 0, 0, 0, 0],
            "rejected unmodified"
        );
        assert_eq!(
            &out[..n],
            &[
                0x80, 0xC0, 0x23, 5, 2, 1, 0, 5, 0, 0x80, 0x21, 16, 3, 1, 0, 16, 0x81, 6, 10, 64, 0, 1, 0x83, 6, 10,
                64, 0, 1
            ]
        );
        assert_eq!(build_pco(&PcoAsked::default(), [0; 4], [0; 4], &mut out), 0);
        // CHAP Success: protocol, code 3, identifier, length 4
        let chap = PcoAsked {
            chap: Some(7),
            ..PcoAsked::default()
        };
        let n = build_pco(&chap, [0; 4], [0; 4], &mut out);
        assert_eq!(&out[..n], &[0x80, 0xC2, 0x23, 4, 3, 7, 0x00, 0x04]);
    }

    #[test]
    fn the_accept_is_24_008s() {
        let mut out = [0u8; 64];
        let n = build_activate_accept(0, 3, &[0x23, 0x42, 0x1F], 4, [10, 64, 1, 1], &[0x80], &mut out);
        assert_eq!(
            &out[..n],
            &[
                0x8A, 0x42, 0x03, 3, 0x23, 0x42, 0x1F, 0x04, 0x2B, 6, 0x01, 0x21, 10, 64, 1, 1, 0x27, 1, 0x80
            ]
        );
        assert_eq!(
            build_activate_accept(0, 3, &[0; 3], 4, [0; 4], &[], &mut out[..10]),
            0,
            "too small"
        );
        assert_eq!(ti_of(&[0x8A]), Some((0, true)));
        assert_eq!(ti_of(&[0x7A]), None, "extended TI");
        assert_eq!(ti_of(&[0x08]), None, "GMM");
    }
}
