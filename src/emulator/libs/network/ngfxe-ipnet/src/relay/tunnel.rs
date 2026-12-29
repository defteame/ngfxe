// SPDX-License-Identifier: MPL-2.0

//! **The tunnel**: an `https://` site opened by the phone itself through the operator's proxy. The browser or the Java
//! app sends the proxy a CONNECT (RFC 9110 §9.3.6) and then speaks its own TLS to the site. The proxy asks the host for
//! the site's address, has the relay open a link to it, answers [`ESTABLISHED`] once the far end is open, and passes
//! the octets both ways unread: the phone and the site settle the encryption between them, with the phone's own
//! versions and certificates.
//!
//! - It is one of the phone's own connections, so it needs the relay (`--net relay=on`) and keeps its rules and limits
//!   ([`super`]); [`PORT`] is the only port. Whatever the content rules, nothing of it can be converted.
//! - A CONNECT for another port or for the operator's own hosts, and any without the relay, is the gateway's to refuse
//!   ([`crate::gate::handle`]). A site that isn't found, doesn't answer or isn't allowed gets the gateway's page for
//!   that instead of the tunnel; the phones show words of their own for it.
//! - Browsers here ask for a page's pictures over more connections at once than the relay carries, and one refused
//!   CONNECT makes some give up every picture of the page \[C:run\]. So a CONNECT that finds every link in use isn't
//!   refused: it waits for one (*Room*, [`super`]).
//! - A name waits as the internet port's `Ask::Lookup` with an HTTP waiter, an opening tunnel as a link with its
//!   connection's slot and no SYN.

use alloc::string::String;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use ngfxe_transcode::Profile;

use super::{Failure, Kind, Link, Proto, State, WAITS, refusal};
use crate::dns::NAME_MAX;
use crate::inet::{self, Waiter};
use crate::{Network, Text, gate, http};

/// The port a tunnel leads to: `https://`'s (RFC 9110 §4.2.2).
pub const PORT: u16 = 443;

/// The proxy's answer to a CONNECT once the far end is open; the tunnel's octets follow it.
pub const ESTABLISHED: &[u8] = b"HTTP/1.1 200 Connection established\r\n\r\n";

/// The host and port of a CONNECT's target (`host:port`).
fn target(t: &[u8]) -> Option<(&[u8], u16)> {
    let k = t.iter().rposition(|&c| c == b':').filter(|&k| k > 0)?;
    let port = core::str::from_utf8(&t[k + 1..]).ok()?.parse().ok()?;
    Some((&t[..k], port))
}

/// The gateway's page for a link that failed as `why`.
pub(super) const fn status_of(why: Failure) -> inet::Failure {
    match why {
        Failure::Refused => inet::Failure::Refused,
        Failure::Timeout => inet::Failure::Timeout,
        Failure::Blocked => inet::Failure::Blocked,
        Failure::Limit => inet::Failure::Busy,
        Failure::Off => inet::Failure::Off,
        Failure::Gone | Failure::Other => inet::Failure::Other,
    }
}

impl Network {
    /// Takes the CONNECT on connection `i` when it asks the proxy for a tunnel the relay may open (`true`); its site is
    /// looked up or opened, and the phone waits.
    pub(crate) fn tunnel_ask(&mut self, now: u64, i: usize) -> bool {
        let Some(relay) = self.relay.as_deref() else {
            return false;
        };
        let c = &self.tcp.conns[i];
        if !self.svc[i].proxy || !c.writable() {
            return false;
        }
        let Some(r) = http::parse_request(&c.recv).filter(|r| r.method == b"CONNECT") else {
            return false;
        };
        let Some((host, PORT)) = target(r.target) else {
            return false;
        };
        if gate::own_host(host) || host.len() > NAME_MAX {
            return false;
        }
        let literal = core::str::from_utf8(host).ok().and_then(|h| h.parse::<Ipv4Addr>().ok());
        let kept = match literal {
            Some(a) => Some(Some(a.octets())),
            None => relay.named(host, now),
        };
        let (host, head) = (host.to_vec(), r.head_len);
        let waiter = Waiter::Http {
            conn: i as u8,
            remote: c.remote,
            rport: c.rport,
            lport: c.lport,
            proxy: true,
            head: false,
            old: r.old(),
        };
        self.tcp.conns[i].recv.drain(..head);
        self.svc[i].answered = true;
        match kept {
            Some(a) => self.tunnel_to(now, &waiter, &host, a.ok_or(inet::Failure::NoSuchName)),
            None => {
                let ask = inet::Ask::Lookup { name: host.clone() };
                if !self.ask(now, ask, waiter.clone(), 0, Vec::new()) {
                    self.tunnel_to(now, &waiter, &host, Err(inet::Failure::Busy));
                }
            }
        }
        true
    }

    /// Opens the tunnel the CONNECT in `w` waits for, to `host` at address `found`, or answers it with the gateway's
    /// page for why there is none.
    pub(crate) fn tunnel_to(&mut self, now: u64, w: &Waiter, host: &[u8], found: Result<[u8; 4], inet::Failure>) {
        let &Waiter::Http {
            conn, remote, rport, ..
        } = w
        else {
            return;
        };
        let mut l = Link {
            kind: Kind::Tunnel,
            state: State::Waiting,
            phone: remote,
            phone_port: rport,
            port: PORT,
            conn,
            since: now,
            last: now,
            ..Link::default()
        };
        if found.is_ok_and(|a| refusal(a, PORT, Proto::Tcp).is_none()) {
            self.relay_room(now);
        }
        let Some(r) = self.relay.as_deref_mut() else {
            return;
        };
        let refused = match found {
            Err(why) => Some((why, "")),
            Ok(a) => {
                l.addr = a;
                if let Some(what) = refusal(a, PORT, Proto::Tcp) {
                    Some((inet::Failure::Blocked, what))
                } else if r.full() && r.crowded() {
                    Some((inet::Failure::Busy, "the relay's links are all in use"))
                } else {
                    None
                }
            }
        };
        if let Some((why, what)) = refused {
            if !what.is_empty() {
                r.n_refused = r.n_refused.wrapping_add(1);
                self.note(format_args!("the relay: no tunnel to {}:{PORT}: {what}", Text(host)));
            }
            self.tunnel_refused(&l, why);
            return;
        }
        l.id = r.id();
        r.n_links = r.n_links.wrapping_add(1);
        let full = r.full();
        self.note(format_args!(
            "the relay: tunnel {} to {}:{PORT} ({}) asked for (the phone's port {rport}){}",
            l.id,
            Text(host),
            Ipv4Addr::from(l.addr),
            if full { WAITS } else { "" }
        ));
        if let Some(r) = self.relay.as_deref_mut() {
            r.links.push(l);
        }
        self.links_start(now);
    }

    /// Answers the CONNECT that tunnel `l` was to serve with the gateway's page for `why`, if the phone still waits.
    pub(super) fn tunnel_refused(&mut self, l: &Link, why: inet::Failure) {
        let i = usize::from(l.conn);
        if !super::conn_is(&self.tcp, i, l.ends()) || !self.tcp.conns[i].writable() {
            return;
        }
        let r = inet::failure_page(&Profile::of(false, ""), why, b"", "");
        let c = &mut self.tcp.conns[i];
        http::write_resp(&mut c.send, &r, false);
        c.close();
        self.n_http = self.n_http.wrapping_add(1);
        self.note(format_args!(
            "the operator's gateway: HTTP (proxy) CONNECT -> {} ({}; the phone's port {})",
            gate::status_text(r.status),
            why.name(),
            l.phone_port
        ));
    }

    /// The host's answer `found` to the lookup of `name` for the CONNECT in `w` (request `id`): the address (kept, as a
    /// missing name is), or why there is none.
    pub(crate) fn tunnel_found(
        &mut self,
        now: u64,
        id: u32,
        name: &[u8],
        w: &Waiter,
        found: Result<[u8; 4], inet::Failure>,
    ) {
        match found {
            Ok(a) => self.relay_keep(now, name, Some(a)),
            Err(inet::Failure::NoSuchName) => self.relay_keep(now, name, None),
            Err(_) => self.inet.n_failed = self.inet.n_failed.wrapping_add(1),
        }
        self.line(format_args!(
            "INET answer {id}: {} -> {}",
            Text(name),
            match found {
                Ok(a) => alloc::format!("{}", Ipv4Addr::from(a)),
                Err(why) => String::from(why.name()),
            }
        ));
        self.tunnel_to(now, w, name, found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_a_host_and_a_port() {
        assert_eq!(target(b"a.test:443"), Some((&b"a.test"[..], 443)));
        assert_eq!(target(b"a.test:8443"), Some((&b"a.test"[..], 8443)));
        for bad in [&b"a.test"[..], b":443", b"a.test:", b"a.test:x", b"a.test:70000"] {
            assert_eq!(target(bad), None, "{}", Text(bad));
        }
    }
}
