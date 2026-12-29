// SPDX-License-Identifier: MPL-2.0

//! An answer delivered to its waiter (an HTTP connection, a WTP Result or a connectionless Reply), each WSP method
//! counted and noted.

use super::*;

impl Network {
    /// Sends `r` to `w`: on the HTTP connection if the slot still holds it, in a WTP Result ([`wsp::Wap::result`],
    /// kept for resending until the Ack), or in a connectionless Reply.
    pub(super) fn deliver(&mut self, now: u64, w: &Waiter, method: Method, url: &str, r: &gate::Resp) {
        match *w {
            Waiter::Http {
                conn,
                remote,
                rport,
                lport,
                proxy,
                head,
                ..
            } => {
                let i = usize::from(conn);
                let still = self
                    .tcp
                    .conns
                    .get(i)
                    .is_some_and(|c| c.remote == remote && c.rport == rport && c.lport == lport && c.writable());
                self.note(format_args!(
                    "the operator's gateway: HTTP {}{} {url} -> {} (the internet: {}, {} octets{})",
                    if proxy { "(proxy) " } else { "" },
                    method.name(),
                    gate::status_text(r.status),
                    r.what,
                    r.body.len(),
                    if still { "" } else { "; the phone had gone" }
                ));
                if !still {
                    self.inet.n_late = self.inet.n_late.wrapping_add(1);
                    return;
                }
                self.n_http = self.n_http.wrapping_add(1);
                let c = &mut self.tcp.conns[i];
                http::write_resp(&mut c.send, r, head);
                c.close();
                self.poll_tcp(now);
            }
            Waiter::Wtp {
                remote,
                rport,
                tid,
                head,
                sar,
            } => {
                let mut pdu = Vec::new();
                wsp::reply_pdu(r, head, &mut pdu);
                let e = Ends {
                    src: GATEWAY,
                    dst: remote,
                    src_port: wsp::PORT_CO,
                    dst_port: rport,
                };
                let out = self.wap.result(now, remote, rport, tid, sar, pdu);
                // a Reply larger than the session takes aborts the transaction (WAP-224 table 19, MESSAGETOOLARGE; the
                // handsets show *File too large to be loaded* [C]), and the note says so
                let aborted =
                    matches!(out.as_slice(), [d] if d.first().is_some_and(|&h| wtp::pdu_type(h) == wtp::ABORT));
                self.said_wsp(
                    method,
                    url,
                    r,
                    "",
                    if aborted {
                        "; larger than the WSP session takes: transaction aborted"
                    } else {
                        ""
                    },
                );
                for d in out {
                    self.send_udp(&e, &d);
                }
            }
            Waiter::WspCl {
                remote,
                rport,
                tid,
                head,
            } => {
                let (o, another) = wsp::reply_cl(tid, r, head);
                self.said_wsp(
                    method,
                    url,
                    r,
                    " (connectionless)",
                    if another {
                        "; larger than a datagram: a page saying so instead"
                    } else {
                        ""
                    },
                );
                let e = Ends {
                    src: GATEWAY,
                    dst: remote,
                    src_port: wsp::PORT_CL,
                    dst_port: rport,
                };
                self.send_udp(&e, &o);
            }
            Waiter::Dns { .. } => {}
        }
    }

    /// Counts and notes a WSP method answered from the internet (`how` it came, `but` what became of the answer).
    fn said_wsp(&mut self, method: Method, url: &str, r: &gate::Resp, how: &str, but: &str) {
        self.n_http = self.n_http.wrapping_add(1);
        self.wap.n_methods = self.wap.n_methods.wrapping_add(1);
        self.note(format_args!(
            "the operator's gateway: WSP {}{how} {url} -> {} (the internet: {}, {} octets{but})",
            method.name(),
            gate::status_text(r.status),
            r.what,
            r.body.len()
        ));
    }
}
