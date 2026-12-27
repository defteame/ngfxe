// SPDX-License-Identifier: MPL-2.0

//! **WTP** (WAP-224 §7, §8), responder side, for the WAP gateway. [`Wap`] joins it with [`crate::wsp`]; the internet
//! port ([`crate::inet`]) reads the same PDUs to take its methods first.
//!
//! - A class 2 Invoke gets a Result carrying the WSP reply, which acknowledges the Invoke; it is sent again (RID set)
//!   until the initiator's Ack. Class 1 is acknowledged, class 0 taken.
//! - A reply over `SEG` octets goes in groups of `GROUP` packets (§7.14), each group after the previous group's Ack,
//!   to an initiator that re-assembles; to another it goes in one datagram, which IP takes apart and joins (§4.6).
//!   A reply over what the browser's session takes (`Wap::takes`) aborts the transaction.
//! - A segmented Invoke (§7.14.2; the 6610i and the 7250i send an MMS this way, first packet GTR 0 TTR 0 \[C:run\]) is
//!   re-assembled: each group acknowledged with its PSN (§7.14.3), a gap answered with a Nack (§7.14.4).
//!
//! No TID verification (the link duplicates nothing) and no user acknowledgement beyond the Result.

use alloc::vec::Vec;

use crate::gate;
use crate::wire::{self, Ends};
use crate::wsp::{Did, Wap};

/// Transactions kept at once \[S\].
pub(crate) const TRANS: usize = 8;
/// A Result unacknowledged this long is sent again \[S\]; WAP-224 leaves timer R to the implementation.
const RESULT_RETRY_MS: u64 = 4_000;
/// Most times a Result is sent \[S\].
const RESULT_TRIES: u8 = 4;
/// Largest reply \[S\]: the Client-SDU-Size the handsets propose (65,535, measured) plus the Result's 3-octet header.
pub(crate) const RESULT_MAX: usize = 65_535 + 3;
/// The largest reply in one datagram, less the Result's 3-octet header.
const DATAGRAM_MAX: usize = wire::UDP_DATA_MAX - 3;
/// The Client-SDU-Size of a browser that proposed none (WAP-230 §8.3.3).
pub(crate) const SDU_DEFAULT: usize = 1_400;
/// Segment size (WAP-224 §7.14) \[S\]: under the 1,520-octet N-PDU, over which `ngfxe-vnet`'s SNDCP drops a packet.
const SEG: usize = 1_400;
/// Packets in a group \[S\] (WAP-224 §7.14.3: "SHOULD not be too large").
const GROUP: u8 = 3;
/// A segmented Invoke whose packets stop this long is dropped \[S\], well past the initiator's retransmissions
/// (WAP-224 §7.14.3).
const RECEIVE_WAIT_MS: u64 = 30_000;

/// WTP PDU types (WAP-224 table 11).
pub(crate) const INVOKE: u8 = 1;
const RESULT: u8 = 2;
const ACK: u8 = 3;
pub(crate) const ABORT: u8 = 4;
const SEG_INVOKE: u8 = 5;
const SEG_RESULT: u8 = 6;
const NACK: u8 = 7;
/// The Packet Sequence Number TPI (WAP-224 §8.4.5): short form, identity 3, length 1: `0 | 0011 | 0 | 01`.
const TPI_PSN: u8 = 0x19;
/// Abort type (WAP-224 §8.3.4.1, table 18): provider (WTP) …
const ABORT_PROVIDER: u8 = 0;
/// … or user (WSP).
pub(crate) const ABORT_USER: u8 = 1;
/// The abort reason `MESSAGETOOLARGE` (WAP-224 table 19).
const MESSAGE_TOO_LARGE: u8 = 0x09;

/// The PDU type in first octet `h`.
#[must_use]
pub(crate) const fn pdu_type(h: u8) -> u8 {
    (h >> 3) & 0x0F
}

/// The transaction class (TCL, WAP-224 §8.3.1.1) in an Invoke's options octet.
#[must_use]
pub(crate) const fn class(options: u8) -> u8 {
    options & 0x03
}

/// Whether the initiator does segmentation and re-assembly: GTR and TTR in its Invoke's `h` not both set (§8.2.2).
#[must_use]
pub(crate) const fn sar(h: u8) -> bool {
    (h >> 1) & 3 != 3
}

/// A responder PDU's first three octets: type `ty` with `bits` (CON, GTR, TTR, RID, or an Abort's type), then the
/// initiator's `tid` with its direction bit flipped (§7.8.1).
fn head(ty: u8, bits: u8, tid: u16) -> Vec<u8> {
    let r = tid ^ 0x8000;
    alloc::vec![(ty << 3) | bits, (r >> 8) as u8, r as u8]
}

/// The Ack of the initiator's transaction `tid`.
#[must_use]
pub(crate) fn ack(tid: u16) -> Vec<u8> {
    head(ACK, 0, tid)
}

/// The Ack of a segmented Invoke's group ending at packet `psn` (WAP-224 §7.14.3, the PSN TPI).
#[must_use]
fn ack_psn(tid: u16, psn: u8) -> Vec<u8> {
    let mut o = head(ACK, 0x80, tid);
    o.extend_from_slice(&[TPI_PSN, psn]);
    o
}

/// The Abort of transaction `tid`, of type `kind` ([`ABORT_PROVIDER`], [`ABORT_USER`]) with `reason`.
#[must_use]
pub(crate) fn abort(tid: u16, kind: u8, reason: u8) -> Vec<u8> {
    let mut o = head(ABORT, kind, tid);
    o.push(reason);
    o
}

/// The Nack of a segmented Invoke's group naming the packets `missing` (§7.14.4).
#[must_use]
fn nack(tid: u16, missing: &[u8]) -> Vec<u8> {
    let mut o = head(NACK, 0, tid);
    o.push(missing.len() as u8);
    o.extend_from_slice(missing);
    o
}

/// A PDU as [`read`] finds it.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Pdu<'a> {
    /// The first octet: CON, the type, GTR, TTR, RID.
    pub(crate) h: u8,
    /// The type ([`pdu_type`]).
    pub(crate) ty: u8,
    /// The TID.
    pub(crate) tid: u16,
    /// The packet sequence number from a PSN TPI.
    pub(crate) psn: Option<u8>,
    /// The body after the fixed header and TPIs; if a TPI is cut short, the rest from that TPI on.
    pub(crate) body: &'a [u8],
    /// The fixed header and every TPI were whole.
    pub(crate) whole: bool,
}

/// Reads one PDU (`None` below three octets). The fixed header is four octets for an Invoke, an Abort and a Segmented
/// Invoke (options, reason, PSN), four plus the count for a Nack, three otherwise. TPIs (`CON | id(4) | long |
/// len(2)`; a long one's length in the next octet) follow while CON is set.
#[must_use]
pub(crate) fn read(data: &[u8]) -> Option<Pdu<'_>> {
    let (&h, Some(&t1), Some(&t2)) = (data.first()?, data.get(1), data.get(2)) else {
        return None;
    };
    let ty = pdu_type(h);
    let fixed = match ty {
        INVOKE | ABORT | SEG_INVOKE => 4,
        NACK => 4 + usize::from(data.get(3).copied().unwrap_or(0)),
        _ => 3,
    };
    let (mut k, mut more, mut cut, mut psn) = (fixed, h & 0x80 != 0, false, None);
    while more {
        let Some(&t) = data.get(k) else {
            cut = true;
            break;
        };
        more = t & 0x80 != 0;
        if (t >> 3) & 0x0F == 3 && t & 0x04 == 0 {
            psn = data.get(k + usize::from(t & 0x03)).copied();
        }
        if t & 0x04 != 0 {
            let Some(&l) = data.get(k + 1) else {
                cut = true;
                break;
            };
            k += 2 + usize::from(l);
        } else {
            k += 1 + usize::from(t & 0x03);
        }
    }
    let body = data.get(k..);
    Some(Pdu {
        h,
        ty,
        tid: u16::from_be_bytes([t1, t2]),
        psn,
        body: body.unwrap_or(&[]),
        whole: !cut && body.is_some(),
    })
}

/// A concatenated PDU that runs past the datagram's end ([`pdus`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Cut;

/// A datagram's PDUs (WAP-224 §8.1 note 1, §8.5). A first octet 0 marks a concatenation, each PDU after its length
/// (one octet below 128, else two with the high bit set); otherwise the datagram is one PDU. A cut length ends the
/// list; a PDU past the end yields [`Cut`].
pub(crate) fn pdus(data: &[u8]) -> impl Iterator<Item = Result<&[u8], Cut>> {
    let mut one = (data.first() != Some(&0)).then_some(data);
    let mut k = 1usize;
    core::iter::from_fn(move || {
        if one.is_some() {
            k = data.len();
            return one.take().map(Ok);
        }
        if k >= data.len() {
            return None;
        }
        let l = data[k];
        let (n, at) = if l & 0x80 != 0 {
            let Some(&l2) = data.get(k + 1) else {
                k = data.len();
                return None;
            };
            ((usize::from(l & 0x7F) << 8) | usize::from(l2), k + 2)
        } else {
            (usize::from(l), k + 1)
        };
        match data.get(at..at + n) {
            Some(p) => {
                k = at + n;
                Some(Ok(p))
            }
            None => {
                k = data.len();
                Some(Err(Cut))
            }
        }
    })
}

/// A WTP transaction this side responds to. A segmented Invoke coming in uses the same fields, so `net.ip` needs none
/// more: [`Trans::tries`] 0, `result` the WSP PDU so far, `next` the packet expected, `last` the last GTR packet
/// acknowledged, `sent_at` the last packet's arrival.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Trans {
    /// In use.
    pub active: bool,
    /// The initiator's address.
    pub remote: [u8; 4],
    /// The initiator's port.
    pub rport: u16,
    /// The initiator's TID.
    pub tid: u16,
    /// The Result's datagram payload; segmented ([`Trans::segs`] > 1), the WSP reply alone.
    pub result: Vec<u8>,
    /// When it was last sent, ticks.
    pub sent_at: u64,
    /// Times sent.
    pub tries: u8,
    /// Packets in the reply (0: not segmented).
    pub segs: u8,
    /// The first packet of the group being sent.
    pub next: u8,
    /// That group's last packet.
    pub last: u8,
}

impl Trans {
    /// Whether it holds a segmented Invoke coming in.
    #[must_use]
    pub(crate) fn receiving(&self) -> bool {
        self.active && self.tries == 0
    }

    /// Packet `psn` of a segmented reply, RID set if `rid`: a Result for packet 0, then Segmented Results (WAP-224
    /// §8.3.2, §8.3.6); GTR on a group's last packet, TTR on the message's last (§8.2.2, table 12).
    fn packet(&self, psn: u8, rid: bool) -> Vec<u8> {
        let (gtr, ttr) = if psn + 1 >= self.segs {
            (0, 1)
        } else if psn == self.last {
            (1, 0)
        } else {
            (0, 0)
        };
        let flags = gtr << 2 | ttr << 1 | u8::from(rid);
        let at = usize::from(psn) * SEG;
        let chunk = &self.result[at.min(self.result.len())..(at + SEG).min(self.result.len())];
        let mut o = if psn == 0 {
            head(RESULT, flags, self.tid)
        } else {
            let mut o = head(SEG_RESULT, flags, self.tid);
            o.push(psn);
            o
        };
        o.extend_from_slice(chunk);
        o
    }

    /// The octets of a segmented reply past the group being sent.
    fn unsent(&self) -> usize {
        if self.segs > 1 {
            self.result.len().saturating_sub((usize::from(self.last) + 1) * SEG)
        } else {
            0
        }
    }

    /// Every packet of the group being sent.
    fn group(&self, rid: bool) -> Vec<Vec<u8>> {
        (self.next..=self.last).map(|p| self.packet(p, rid)).collect()
    }
}

/// The WTP responder.
impl Wap {
    /// Handles a WTP datagram (port 9201) from `e`'s far end, PDU by PDU; returns the datagrams to send back and what
    /// was done. RM-37 03.10's browser sends its Connect as concatenated PDUs \[C\].
    pub(crate) fn wtp(&mut self, now: u64, e: &Ends, data: &[u8], ctx: &mut gate::Ctx<'_>) -> (Vec<Vec<u8>>, Vec<Did>) {
        let (mut out, mut did) = (Vec::new(), Vec::new());
        for pdu in pdus(data) {
            match pdu {
                Ok(pdu) => {
                    let (o, d) = self.wtp_one(now, e, pdu, ctx);
                    out.extend(o);
                    did.push(d);
                }
                // a PDU cut off by the datagram's end
                Err(Cut) => self.n_bad = self.n_bad.wrapping_add(1),
            }
        }
        (out, did)
    }

    /// Handles one WTP PDU.
    fn wtp_one(&mut self, now: u64, e: &Ends, data: &[u8], ctx: &mut gate::Ctx<'_>) -> (Vec<Vec<u8>>, Did) {
        let mut out = Vec::new();
        if data.is_empty() {
            return (out, Did::Quiet);
        }
        let Some(Pdu {
            h, ty, tid, psn, body, ..
        }) = read(data)
        else {
            self.n_bad = self.n_bad.wrapping_add(1);
            return (out, Did::Quiet);
        };
        let (remote, rport) = (e.dst, e.dst_port);
        let slot = self
            .trans
            .iter()
            .position(|t| t.active && t.remote == remote && t.rport == rport && t.tid == tid);
        match ty {
            INVOKE => {
                let Some(&opt) = data.get(3) else {
                    return (out, Did::Quiet);
                };
                let class = class(opt);
                let (gtr, ttr) = (h & 0x04 != 0, h & 0x02 != 0);
                if let Some(i) = slot.filter(|&i| self.trans[i].receiving()) {
                    // a segmented Invoke's packet 0 again: Ack again if it ended a group (§7.14.3)
                    if gtr && !ttr && self.trans[i].last == 0 && self.trans[i].next == 1 {
                        out.push(ack_psn(tid, 0));
                    }
                    return (out, Did::Quiet);
                }
                if let Some(i) = slot {
                    // a repeated Invoke: the Result again, RID set
                    let t = &mut self.trans[i];
                    if t.segs > 1 {
                        t.tries = t.tries.saturating_add(1);
                        t.sent_at = now;
                        self.n_again = self.n_again.wrapping_add(1);
                        out.extend(t.group(true));
                    } else if !t.result.is_empty() {
                        let mut r = t.result.clone();
                        r[0] |= 0x01;
                        t.tries = t.tries.saturating_add(1);
                        t.sent_at = now;
                        self.n_again = self.n_again.wrapping_add(1);
                        out.push(r);
                    }
                    return (out, Did::Quiet);
                }
                if class == 2 && !ttr {
                    // packet 0 of a segmented Invoke (§7.14.2)
                    let i = self.slot();
                    self.trans[i] = Trans {
                        active: true,
                        remote,
                        rport,
                        tid,
                        result: body.to_vec(),
                        sent_at: now,
                        tries: 0,
                        segs: 0,
                        next: 1,
                        last: 0,
                    };
                    if gtr {
                        out.push(ack_psn(tid, 0));
                    }
                    return (out, Did::Quiet);
                }
                match class {
                    0 => {
                        self.invoke_class_0(remote, rport, body);
                        (out, Did::Quiet)
                    }
                    1 => {
                        out.push(ack(tid));
                        (out, Did::Quiet)
                    }
                    _ => self.invoke(now, remote, rport, tid, h, body, ctx),
                }
            }
            SEG_INVOKE => {
                let Some(i) = slot.filter(|&i| self.trans[i].receiving()) else {
                    return (out, Did::Quiet);
                };
                let (Some(&p), gtr, ttr) = (data.get(3), h & 0x04 != 0, h & 0x02 != 0) else {
                    return (out, Did::Quiet);
                };
                let t = &mut self.trans[i];
                t.sent_at = now;
                if p == t.next {
                    if t.result.len() + body.len() + 3 > RESULT_MAX {
                        // over RESULT_MAX
                        self.trans[i] = Trans::default();
                        out.push(abort(tid, ABORT_PROVIDER, MESSAGE_TOO_LARGE));
                        return (out, Did::Quiet);
                    }
                    t.result.extend_from_slice(body);
                    t.next = t.next.saturating_add(1);
                }
                if !(gtr || ttr) {
                    return (out, Did::Quiet);
                }
                if p.wrapping_add(1) != t.next {
                    // a gap in the group: Nack the missing packets (§7.14.4)
                    let missing: Vec<u8> = (t.next..=p).take(255).collect();
                    out.push(nack(tid, &missing));
                    return (out, Did::Quiet);
                }
                if !ttr {
                    t.last = p;
                    out.push(ack_psn(tid, p));
                    return (out, Did::Quiet);
                }
                // the last packet: answer the whole Invoke
                let pdu = core::mem::take(&mut t.result);
                self.trans[i] = Trans::default();
                let (o, did) = self.invoke(now, remote, rport, tid, h, &pdu, ctx);
                out.extend(o);
                let did = match did {
                    Did::Answered(u, s, n, t) => {
                        Did::Answered(u, s, n, t + &alloc::format!("; {} packets", u32::from(p) + 1))
                    }
                    d => d,
                };
                (out, did)
            }
            ACK => {
                if let Some(i) = slot {
                    let t = &mut self.trans[i];
                    let acked = psn.unwrap_or(t.last);
                    if t.segs > 1 && acked + 1 < t.segs {
                        if acked == t.last {
                            // the group is acknowledged: send the next
                            t.next = t.last + 1;
                            t.last = (t.next + GROUP).min(t.segs) - 1;
                            t.tries = 1;
                            t.sent_at = now;
                            out.extend(t.group(false));
                        }
                    } else {
                        self.trans[i] = Trans::default();
                    }
                }
                (out, Did::Quiet)
            }
            NACK => {
                // resend the packets named, or the whole group if none (§7.14.4)
                if let Some(i) = slot {
                    let t = &mut self.trans[i];
                    if t.segs > 1 {
                        let n = usize::from(data[3]);
                        t.sent_at = now;
                        self.n_again = self.n_again.wrapping_add(1);
                        if n == 0 {
                            out.extend(t.group(true));
                        } else {
                            for &p in data.get(4..4 + n).unwrap_or(&[]) {
                                if p < t.segs {
                                    out.push(t.packet(p, true));
                                }
                            }
                        }
                    }
                }
                (out, Did::Quiet)
            }
            ABORT => {
                if let Some(i) = slot {
                    self.trans[i] = Trans::default();
                }
                (out, Did::Quiet)
            }
            _ => (out, Did::Quiet),
        }
    }

    /// The largest WSP reply, in octets, the browser at `remote:rport` takes: the Client-SDU-Size its session proposed
    /// (WAP-230 §8.3.2.1), up to what one transaction carries. Where the session proposed none (or 0, no limit), that
    /// much for an initiator that re-assembles (`sar`), [`SDU_DEFAULT`] for another.
    #[must_use]
    pub(crate) fn takes(&self, remote: [u8; 4], rport: u16, sar: bool) -> usize {
        let most = if sar { RESULT_MAX - 3 } else { DATAGRAM_MAX };
        match self.session(remote, rport).map_or(0, |s| s.client_sdu as usize) {
            0 if sar => most,
            0 => SDU_DEFAULT,
            n => n.min(most),
        }
    }

    /// Keeps WSP PDU `pdu` as the Result of class 2 transaction `tid` and returns the datagrams to send: the Result,
    /// or its first group when `pdu` is over [`SEG`] and the initiator re-assembles (`sar`, §7.14). A reply over what
    /// the browser takes ([`Wap::takes`]) aborts instead (PROVIDER, `MESSAGETOOLARGE`, WAP-224 table 19).
    pub(crate) fn result(
        &mut self,
        now: u64,
        remote: [u8; 4],
        rport: u16,
        tid: u16,
        sar: bool,
        pdu: Vec<u8>,
    ) -> Vec<Vec<u8>> {
        if pdu.len() > self.takes(remote, rport, sar) {
            return alloc::vec![abort(tid, ABORT_PROVIDER, MESSAGE_TOO_LARGE)];
        }
        let i = self.slot();
        if sar && pdu.len() > SEG {
            let segs = pdu.len().div_ceil(SEG) as u8;
            self.trans[i] = Trans {
                active: true,
                remote,
                rport,
                tid,
                result: pdu,
                sent_at: now,
                tries: 1,
                segs,
                next: 0,
                last: GROUP.min(segs) - 1,
            };
            return self.trans[i].group(false);
        }
        let mut res = head(RESULT, 0x06, tid);
        res.extend_from_slice(&pdu);
        self.trans[i] = Trans {
            active: true,
            remote,
            rport,
            tid,
            result: res.clone(),
            sent_at: now,
            tries: 1,
            ..Trans::default()
        };
        alloc::vec![res]
    }

    /// A slot for a new transaction: a free one, else the least recently sent.
    fn slot(&self) -> usize {
        self.trans
            .iter()
            .position(|t| !t.active)
            .unwrap_or_else(|| (0..TRANS).min_by_key(|&i| self.trans[i].sent_at).unwrap_or(0))
    }

    /// Resends each Result unacknowledged past its time (up to [`RESULT_TRIES`]) and drops stalled segmented Invokes;
    /// returns `(remote, port, payload)` per resend.
    pub(crate) fn poll(&mut self, now: u64, ticks_ms: u64) -> Vec<([u8; 4], u16, Vec<u8>)> {
        let mut out = Vec::new();
        for t in &mut self.trans {
            if t.receiving() {
                if now >= t.sent_at + RECEIVE_WAIT_MS * ticks_ms {
                    *t = Trans::default();
                }
                continue;
            }
            if !t.active || now < t.sent_at + RESULT_RETRY_MS * ticks_ms {
                continue;
            }
            if t.tries >= RESULT_TRIES {
                *t = Trans::default();
                continue;
            }
            // segmented: the group's last packet again (§7.14.3); else the whole Result
            let r = if t.segs > 1 {
                t.packet(t.last, true)
            } else {
                let mut r = t.result.clone();
                r[0] |= 0x01;
                r
            };
            t.tries += 1;
            t.sent_at = now;
            self.n_again = self.n_again.wrapping_add(1);
            out.push((t.remote, t.rport, r));
        }
        out
    }

    /// The octets its replies have for the handsets and have not sent yet.
    #[must_use]
    pub(crate) fn unsent(&self) -> usize {
        self.trans.iter().map(Trans::unsent).sum()
    }

    /// The earliest tick a timer runs out (a Result's retry or a segmented Invoke's wait).
    #[must_use]
    pub(crate) fn next_due(&self, ticks_ms: u64) -> Option<u64> {
        self.trans
            .iter()
            .filter(|t| t.active)
            .map(|t| {
                let wait = if t.receiving() {
                    RECEIVE_WAIT_MS
                } else {
                    RESULT_RETRY_MS
                };
                t.sent_at + wait * ticks_ms
            })
            .min()
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use super::*;
    use crate::wsp::tests::{ctx, ends, last};
    use crate::wsp::{CONNECT_REPLY, REPLY};

    #[test]
    fn a_concatenated_datagram_splits_into_its_pdus() {
        let a = [0x0Au8, 0, 1, 0x12, 1];
        let b = alloc::vec![0x0Au8; 200];
        let mut d = alloc::vec![0u8, 5];
        d.extend_from_slice(&a);
        d.extend_from_slice(&[0x80, 200]);
        d.extend_from_slice(&b);
        let p: Vec<_> = pdus(&d).collect();
        assert_eq!(p, [Ok(&a[..]), Ok(&b[..])]);
        assert_eq!(pdus(&a).collect::<Vec<_>>(), [Ok(&a[..])]);
        assert_eq!(
            pdus(&[]).collect::<Vec<_>>(),
            [Ok(&[][..])],
            "an empty datagram is one empty PDU"
        );
        // a PDU past the end yields Cut; a cut length ends the list
        assert_eq!(pdus(&d[..d.len() - 1]).collect::<Vec<_>>(), [Ok(&a[..]), Err(Cut)]);
        assert_eq!(pdus(&d[..8]).collect::<Vec<_>>(), [Ok(&a[..])]);
    }

    #[test]
    fn a_pdu_reads_its_header_tpis_and_body() {
        // an Invoke, class 2, TID 1, with a body
        let p = read(&[0x0E, 0x00, 0x01, 0x12, 0x40, 0x01]).unwrap();
        assert_eq!(
            (p.ty, p.tid, p.psn, p.body, p.whole),
            (INVOKE, 1, None, &[0x40, 0x01][..], true)
        );
        assert!(read(&[0x0E, 0x00]).is_none());
        // an Ack with the PSN TPI
        let p = read(&[0x80 | (ACK << 3), 0x00, 0x05, TPI_PSN, 2]).unwrap();
        assert_eq!((p.psn, p.body, p.whole), (Some(2), &[][..], true));
        // a long TPI without its length: the body runs from the TPI, not whole
        let p = read(&[0x80 | (INVOKE << 3), 0x00, 0x05, 0x12, 0x04]).unwrap();
        assert_eq!((p.body, p.whole), (&[0x04][..], false));
        // a TPI past the end
        let p = read(&[0x80 | (INVOKE << 3), 0x00, 0x05, 0x12, 0x03]).unwrap();
        assert_eq!((p.body, p.whole), (&[][..], false));
        // a Nack's fixed header names its packets
        let p = read(&[NACK << 3, 0x00, 0x05, 2, 1, 2]).unwrap();
        assert_eq!((p.body, p.whole), (&[][..], true));
    }

    #[test]
    fn the_responders_pdus_are_wap_224s() {
        assert_eq!(ack(7), [0x18, 0x80, 0x07]);
        assert_eq!(ack_psn(7, 2), [0x98, 0x80, 0x07, 0x19, 2]);
        assert_eq!(abort(7, ABORT_PROVIDER, MESSAGE_TOO_LARGE), [0x20, 0x80, 0x07, 0x09]);
        assert_eq!(abort(7, ABORT_USER, 0xE0), [0x21, 0x80, 0x07, 0xE0]);
        assert_eq!(nack(7, &[1, 2]), [0x38, 0x80, 0x07, 2, 1, 2]);
        assert!(sar(0x0A) && !sar(0x0E));
    }

    #[test]
    fn a_result_too_large_aborts_its_transaction() {
        let mut w = Wap::default();
        // over the default to an initiator without segmentation or session: MESSAGETOOLARGE
        let out = w.result(0, [10, 64, 1, 5], 49152, 7, false, alloc::vec![0u8; SDU_DEFAULT + 1]);
        assert_eq!(out, [alloc::vec![ABORT << 3, 0x80, 0x07, 0x09]]);
        // over RESULT_MAX, even with segmentation
        let out = w.result(0, [10, 64, 1, 5], 49152, 8, true, alloc::vec![0u8; RESULT_MAX]);
        assert_eq!(out[0][3], 0x09);
        assert!(w.trans.iter().all(|t| !t.active));
        // a short one: one Result, kept
        let out = w.result(0, [10, 64, 1, 5], 49152, 9, true, alloc::vec![0x04, 0x20, 0x00]);
        assert_eq!(out, [alloc::vec![(RESULT << 3) | 0x06, 0x80, 0x09, 0x04, 0x20, 0x00]]);
        assert!(w.trans[0].active);
    }

    /// A reply is no longer than the Client-SDU-Size its session proposed, whether or not the browser re-assembles. To
    /// one that does not it goes whole in one Result, however long.
    #[test]
    fn a_reply_is_as_long_as_its_session_takes() {
        let (remote, rport) = (ends().dst, ends().dst_port);
        let mut w = Wap::default();
        let both = |w: &Wap| [false, true].map(|sar| w.takes(remote, rport, sar));
        assert_eq!(
            both(&w),
            [1_400, 65_535],
            "no session: the default, or the most a transaction carries"
        );
        // a Connect that proposes 2,800, then Gets of test pages one octet under, at and over it with the Reply's head
        let connect = [0x0E, 0x00, 0x01, 0x12, 0x01, 0x10, 0x04, 0x00, 0x03, 0x80, 0x95, 0x70];
        w.wtp(0, &ends(), &connect, &mut ctx());
        assert_eq!(both(&w), [2_800, 2_800]);
        let mut get = |tid: u8, n: usize| {
            let uri = alloc::format!("http://home.operator/t/s/{n}");
            let mut d = alloc::vec![0x0E, 0x00, tid, 0x12, 0x40, uri.len() as u8];
            d.extend_from_slice(uri.as_bytes());
            w.wtp(0, &ends(), &d, &mut ctx()).0
        };
        for (tid, n) in [(2, 2_795), (3, 2_796)] {
            let out = get(tid, n);
            assert_eq!(out.len(), 1, "one datagram");
            assert_eq!((out[0][0], out[0].len()), ((RESULT << 3) | 0x06, 3 + 4 + n));
        }
        assert_eq!(get(4, 2_797), [abort(4, ABORT_PROVIDER, MESSAGE_TOO_LARGE)]);
        // proposals past what a transaction carries, and 0, no limit
        w.sessions[0].client_sdu = 1 << 20;
        assert_eq!(both(&w), [65_504, 65_535]);
        w.sessions[0].client_sdu = 0;
        assert_eq!(both(&w), [1_400, 65_535]);
    }

    /// A WSP Post (WAP-230 §8.2.3.2) of `n` form octets to the echo test page, cut into [`SEG`]-octet chunks.
    fn segmented_post(n: usize) -> Vec<Vec<u8>> {
        let uri = b"http://home.operator/t/e";
        let mut pdu = alloc::vec![0x60, uri.len() as u8, 0x01];
        pdu.extend_from_slice(uri);
        pdu.push(0x80 | 0x12);
        pdu.extend_from_slice(b"f=");
        pdu.extend(core::iter::repeat_n(b'a', n));
        pdu.chunks(SEG).map(<[u8]>::to_vec).collect()
    }

    /// Packet `psn` of a segmented Invoke, TID 7 (WAP-224 §8.3.1, §8.3.5): a class 2 Invoke for packet 0, a Segmented
    /// Invoke after it; GTR and TTR as given.
    fn packet(psn: u8, data: &[u8], gtr: bool, ttr: bool) -> Vec<u8> {
        let flags = u8::from(gtr) << 2 | u8::from(ttr) << 1;
        let mut o = if psn == 0 {
            alloc::vec![(INVOKE << 3) | flags, 0x00, 0x07, 0x12]
        } else {
            alloc::vec![(SEG_INVOKE << 3) | flags, 0x00, 0x07, psn]
        };
        o.extend_from_slice(data);
        o
    }

    /// A segmented Invoke (WAP-224 §7.14) is re-assembled: GTR packets acknowledged with their PSN, one Result at the
    /// TTR packet, a gap Nacked, a repeated packet 0 that closed a group acknowledged again; aborted over the bound,
    /// dropped when silent.
    #[test]
    fn a_segmented_invoke_is_reassembled() {
        let mut w = Wap::default();
        let p = segmented_post(5_000);
        assert_eq!(p.len(), 4);
        let e = ends();
        // the first group: packets 0, 1, 2 (GTR)
        assert!(w.wtp(0, &e, &packet(0, &p[0], false, false), &mut ctx()).0.is_empty());
        assert!(w.trans[0].receiving());
        assert!(w.wtp(0, &e, &packet(1, &p[1], false, false), &mut ctx()).0.is_empty());
        let (out, _) = w.wtp(0, &e, &packet(2, &p[2], true, false), &mut ctx());
        assert_eq!(
            out,
            [alloc::vec![0x98, 0x80, 0x07, 0x19, 2]],
            "the group's Ack, its PSN TPI"
        );
        // the last: one Result for the whole message, naming the fields
        let (out, did) = w.wtp(0, &e, &packet(3, &p[3], false, true), &mut ctx());
        let Did::Answered(_, status, _, trace) = last(did) else {
            panic!()
        };
        assert_eq!(status, "200 OK");
        assert!(trace.starts_with("POST") && trace.ends_with("; 4 packets"), "{trace}");
        let text = String::from_utf8_lossy(&out.concat()).into_owned();
        assert!(text.contains("POST application/x-www-form-urlencoded"), "{text}");
        assert!(!w.trans.iter().any(Trans::receiving));
        // a packet missing from the group: a Nack names it
        let mut w = Wap::default();
        w.wtp(0, &e, &packet(0, &p[0], false, false), &mut ctx());
        let (out, _) = w.wtp(0, &e, &packet(2, &p[2], true, false), &mut ctx());
        assert_eq!(out, [alloc::vec![NACK << 3, 0x80, 0x07, 2, 1, 2]]);
        // … sent again, then the GTR packet again: the Ack
        w.wtp(0, &e, &packet(1, &p[1], false, false), &mut ctx());
        let (out, _) = w.wtp(0, &e, &packet(2, &p[2], true, false), &mut ctx());
        assert_eq!(out, [alloc::vec![0x98, 0x80, 0x07, 0x19, 2]]);
        // packet 0 as a group of one, sent again (RID): acknowledged again
        let mut w = Wap::default();
        let mut first = packet(0, &p[0], true, false);
        assert_eq!(
            w.wtp(0, &e, &first, &mut ctx()).0,
            [alloc::vec![0x98, 0x80, 0x07, 0x19, 0]]
        );
        first[0] |= 1;
        assert_eq!(
            w.wtp(0, &e, &first, &mut ctx()).0,
            [alloc::vec![0x98, 0x80, 0x07, 0x19, 0]]
        );
        // silent past the wait: dropped
        let due = w.next_due(26_000).unwrap();
        assert_eq!(due, RECEIVE_WAIT_MS * 26_000);
        assert!(w.poll(due, 26_000).is_empty());
        assert!(w.trans.iter().all(|t| !t.active));
        // over RESULT_MAX: aborted, MESSAGETOOLARGE
        let mut w = Wap::default();
        let big = segmented_post(RESULT_MAX);
        w.wtp(0, &e, &packet(0, &big[0], false, false), &mut ctx());
        let mut aborted = Vec::new();
        for (i, d) in big.iter().enumerate().skip(1) {
            aborted.extend(w.wtp(0, &e, &packet(i as u8, d, false, false), &mut ctx()).0);
        }
        assert_eq!(aborted, [alloc::vec![ABORT << 3, 0x80, 0x07, MESSAGE_TOO_LARGE]]);
    }

    #[test]
    fn a_long_reply_goes_in_groups_of_segments() {
        let mut w = Wap::default();
        let uri = b"http://home.operator/t/s/4321";
        // an initiator that does segmentation: GTR 0, TTR 1 (the handsets' `0x0A`)
        let mut inv = alloc::vec![0x0A, 0x00, 0x05, 0x12, 0x40, uri.len() as u8];
        inv.extend_from_slice(uri);
        let (out, _) = w.wtp(0, &ends(), &inv, &mut ctx());
        assert_eq!(out.len(), 3, "the first group");
        assert_eq!(out[0][..3], [(RESULT << 3), 0x80, 0x05]);
        assert_eq!(out[1][..4], [(SEG_RESULT << 3), 0x80, 0x05, 1]);
        assert_eq!(
            out[2][..4],
            [(SEG_RESULT << 3) | 0x04, 0x80, 0x05, 2],
            "GTR on the group's last"
        );
        assert!(out.iter().all(|p| p.len() <= SEG + 4));
        assert_eq!(w.unsent(), 3 + 1 + 4321 - 3 * SEG, "what the next group brings");
        // no Ack: the group's last packet again, RID set
        let due = w.next_due(26_000).unwrap();
        let again = w.poll(due, 26_000);
        assert_eq!(again[0].2[..4], [(SEG_RESULT << 3) | 0x05, 0x80, 0x05, 2]);
        // a Nack for packet 1
        let (re, _) = w.wtp(due, &ends(), &[NACK << 3, 0x00, 0x05, 1, 1], &mut ctx());
        assert_eq!(re[0][..4], [(SEG_RESULT << 3) | 0x01, 0x80, 0x05, 1]);
        // the group acknowledged (PSN TPI 2): the next group, the message's last packet with TTR
        let (next, _) = w.wtp(due, &ends(), &[0x80 | (ACK << 3), 0x00, 0x05, 0x19, 2], &mut ctx());
        assert_eq!(next.len(), 1);
        assert_eq!(next[0][..4], [(SEG_RESULT << 3) | 0x02, 0x80, 0x05, 3]);
        assert_eq!(w.unsent(), 0);
        let mut whole: Vec<u8> = out[0][3..].to_vec();
        for p in out[1..].iter().chain(&next) {
            whole.extend_from_slice(&p[4..]);
        }
        assert_eq!(&whole[..3], &[REPLY, 0x20, 0x01]);
        assert_eq!(
            whole.len(),
            3 + 1 + 4321,
            "the reply whole: its header, the content type, the deck"
        );
        // the last acknowledged: the transaction ends
        let (_, _) = w.wtp(due, &ends(), &[0x80 | (ACK << 3), 0x00, 0x05, 0x19, 3], &mut ctx());
        assert!(w.trans.iter().all(|t| !t.active));
    }

    #[test]
    fn concatenated_pdus_are_taken_one_by_one() {
        let mut w = Wap::default();
        let uri = b"http://home.operator/";
        let connect = [0x0Au8, 0x00, 0x01, 0x12, 0x01, 0x10, 0x00, 0x00];
        let mut get = alloc::vec![0x0A, 0x00, 0x02, 0x12, 0x40, uri.len() as u8];
        get.extend_from_slice(uri);
        let mut d = alloc::vec![0x00, connect.len() as u8];
        d.extend_from_slice(&connect);
        d.extend_from_slice(&[0x80, get.len() as u8]); // the two-octet length form
        d.extend_from_slice(&get);
        let (out, did) = w.wtp(0, &ends(), &d, &mut ctx());
        assert_eq!(out.len(), 2, "a Result for each");
        assert_eq!(out[0][3], CONNECT_REPLY);
        assert_eq!(out[1][3], REPLY);
        assert!(matches!(did[0], Did::Connected(1, _)));
        assert!(matches!(last(did), Did::Answered(_, ref s, _, _) if s == "200 OK"));
    }
}
