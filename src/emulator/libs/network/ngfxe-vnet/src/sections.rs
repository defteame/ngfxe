// SPDX-License-Identifier: MPL-2.0

//! The network's sections, as the node holding it registers and visits them: which it has ([`Vnet::sections`], in the
//! pinned registration order) and each one's leaf and state ([`NetSection::leaf`], [`Vnet::visit_section`]). The node
//! names them by where the network sits in it, never reaching into the network's parts.

use ngfxe_emu_core::Leaf;
use ngfxe_emu_state::{Visit, Visitor};

use crate::Vnet;

/// A section of the network's state; its key ([`NetSection::key`]) is its place in [`NetSection::ALL`].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum NetSection {
    /// `net`: the cell and clock as facts, the BSS and MSC, the subscriber, the call, the service centre, the packet
    /// side and the SGSN ([`crate::SECTION`]).
    Net,
    /// `net.ota`: the operator's over-the-air settings service, with the internet option on.
    Ota,
    /// `net.ip`: the user plane above the SGSN's GMM (session management, SNDCP, the GGSN, the operator's IP network),
    /// with a GPRS cell.
    Ip,
    /// `net.inet`: the internet port's requests waiting, with the internet through the host.
    Inet,
    /// `net.poc`: the operator's push-to-talk service.
    Poc,
    /// `net.mms`: the operator's MMSC, with the internet option on.
    Mms,
    /// `net.relay`: the relay's links, with the internet through the host and `relay=on`.
    Relay,
    /// `net.stream`: the operator's streaming server, with its internet and `stream=on`.
    Stream,
    /// `net.services`: the subscriber's services, with `services=on`.
    Services,
    /// `net.broadcast`: the cell's broadcast texts, with `broadcast=on`.
    Broadcast,
    /// `net.mail`: the operator's mail service, with its internet and `mail=on`.
    Mail,
    /// `net.sync`: the operator's Sync service, with its internet and `sync=on`.
    Sync,
    /// `net.position`: whether the phone takes position requests, and the last one, with `services=on`.
    Position,
}

impl NetSection {
    /// Every section, in the order the node registers them.
    pub const ALL: [NetSection; 13] = [
        NetSection::Net,
        NetSection::Ota,
        NetSection::Ip,
        NetSection::Inet,
        NetSection::Poc,
        NetSection::Mms,
        NetSection::Relay,
        NetSection::Stream,
        NetSection::Services,
        NetSection::Broadcast,
        NetSection::Mail,
        NetSection::Sync,
        NetSection::Position,
    ];

    /// Its key as the node registers it (`ngfxe_bts::Network::sections`): its place in [`NetSection::ALL`].
    #[must_use]
    pub const fn key(self) -> u8 {
        self as u8
    }

    /// The section of key `key`; `None` past the last.
    #[must_use]
    pub fn of_key(key: u8) -> Option<NetSection> {
        NetSection::ALL.get(usize::from(key)).copied()
    }

    /// Its leaf.
    #[must_use]
    pub const fn leaf(self) -> Leaf {
        match self {
            NetSection::Net => crate::state::SECTION,
            NetSection::Ota => crate::ota::state::SECTION,
            NetSection::Ip => crate::gprs::user::SECTION,
            NetSection::Inet => ngfxe_ipnet::inet::SECTION,
            NetSection::Poc => ngfxe_ipnet::poc::SECTION,
            NetSection::Mms => ngfxe_ipnet::mms::SECTION,
            NetSection::Relay => ngfxe_ipnet::relay::SECTION,
            NetSection::Stream => ngfxe_ipnet::stream::SECTION,
            NetSection::Services => crate::services::SECTION,
            NetSection::Broadcast => crate::broadcast::SECTION,
            NetSection::Mail => ngfxe_ipnet::mail::SECTION,
            NetSection::Sync => ngfxe_ipnet::sync::SECTION,
            NetSection::Position => crate::position::SECTION,
        }
    }
}

impl Vnet {
    /// The sections the network has, in registration order; a network without an option saves none of that option's
    /// sections.
    pub fn sections(&self) -> impl Iterator<Item = NetSection> + use<> {
        let gprs = self.cell.gprs;
        let ip = self.user_plane.ip.services();
        [
            (NetSection::Net, true),
            (NetSection::Ota, self.ota.is_some()),
            (NetSection::Ip, gprs),
            (NetSection::Inet, gprs && ip.internet),
            (NetSection::Poc, gprs && ip.poc),
            (NetSection::Mms, gprs && ip.mms),
            (NetSection::Relay, gprs && ip.relay),
            (NetSection::Stream, gprs && ip.stream),
            (NetSection::Services, self.services.is_some()),
            (NetSection::Broadcast, self.broadcast.is_some()),
            (NetSection::Mail, gprs && ip.mail),
            (NetSection::Sync, gprs && ip.sync),
            (NetSection::Position, self.services.is_some()),
        ]
        .into_iter()
        .filter_map(|(s, on)| on.then_some(s))
    }

    /// The sections a snapshot may hold though the network has none: those of the internet through the host, of
    /// push-to-talk and of the relay, which a person turns on and off, on a network with packet data and an internet.
    pub fn gone_sections(&self) -> impl Iterator<Item = NetSection> + use<> {
        let ip = self.user_plane.ip.services();
        let may = self.cell.gprs && self.ota.is_some();
        [
            (NetSection::Inet, ip.internet),
            (NetSection::Poc, ip.poc),
            (NetSection::Relay, ip.relay),
        ]
        .into_iter()
        .filter_map(move |(s, on)| (may && !on).then_some(s))
    }

    /// Loads section `s` of [`Vnet::gone_sections`], the network's own loaded: what waits for the internet is answered as
    /// this network answers, the relay's links end, and push-to-talk's state is let go.
    pub fn visit_gone(&mut self, s: NetSection, v: &mut dyn Visitor) {
        let now = self.now;
        let ip = &mut self.user_plane.ip;
        match s {
            NetSection::Inet => ip.inet_gone(now, v),
            NetSection::Relay => ip.relay_gone(now, v),
            NetSection::Poc => ngfxe_ipnet::poc::Service::default().visit(v),
            _ => {}
        }
    }

    /// Visits section `s`'s state; a section the network lacks visits nothing.
    pub fn visit_section(&mut self, s: NetSection, v: &mut dyn Visitor) {
        match s {
            NetSection::Net => self.visit(v),
            NetSection::Ota => {
                if let Some(o) = self.ota.as_deref_mut() {
                    o.visit(v);
                }
            }
            NetSection::Ip => self.user_plane.visit(v),
            NetSection::Inet => self.user_plane.ip.inet.visit(v),
            NetSection::Poc => {
                if let Some(p) = self.user_plane.ip.poc_mut() {
                    p.visit(v);
                }
            }
            NetSection::Mms => {
                if let Some(m) = self.user_plane.ip.mms_mut() {
                    m.visit(v);
                }
            }
            NetSection::Relay => {
                if let Some(r) = self.user_plane.ip.relay_mut() {
                    r.visit(v);
                }
            }
            NetSection::Stream => {
                if let Some(s) = self.user_plane.ip.stream_mut() {
                    s.visit(v);
                }
            }
            NetSection::Services => {
                if let Some(s) = self.services.as_deref_mut() {
                    s.visit(v);
                }
            }
            NetSection::Broadcast => {
                if let Some(b) = self.broadcast.as_deref_mut() {
                    b.visit(v);
                }
            }
            NetSection::Mail => {
                if let Some(m) = self.user_plane.ip.mail_mut() {
                    m.visit(v);
                }
            }
            NetSection::Sync => {
                if let Some(s) = self.user_plane.ip.sync_mut() {
                    s.visit(v);
                }
            }
            NetSection::Position => {
                if let Some(s) = self.services.as_deref_mut() {
                    s.positions.visit(v);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::{Internet, NetConfig, VnetCell};

    /// Every combination of the deciding options gives the pinned registration order.
    #[test]
    fn the_sections_are_the_registration_of_record() {
        for gprs in [false, true] {
            for internet in Internet::ALL {
                for on in 0..128 {
                    let [poc, relay, stream, services, broadcast, mail, sync] =
                        [1, 2, 4, 8, 16, 32, 64].map(|b| on & b != 0);
                    let cell = VnetCell {
                        gprs,
                        internet,
                        poc,
                        relay,
                        stream,
                        services,
                        broadcast,
                        mail,
                        sync,
                        ..VnetCell::default()
                    };
                    let n = Vnet::new(&NetConfig::new(cell, 26_000_000));
                    let on = internet != Internet::Off;
                    let host = internet == Internet::Host;
                    let mut want = alloc::vec!["net"];
                    if on {
                        want.push("net.ota");
                    }
                    if gprs {
                        want.push("net.ip");
                        if host {
                            want.push("net.inet");
                        }
                        if poc && on {
                            want.push("net.poc");
                        }
                        if on {
                            want.push("net.mms");
                        }
                        if relay && host {
                            want.push("net.relay");
                        }
                        if stream && on {
                            want.push("net.stream");
                        }
                    }
                    if services {
                        want.push("net.services");
                    }
                    if broadcast {
                        want.push("net.broadcast");
                    }
                    if gprs && mail && on {
                        want.push("net.mail");
                    }
                    if gprs && sync && on {
                        want.push("net.sync");
                    }
                    if services {
                        want.push("net.position");
                    }
                    let got: Vec<_> = n.sections().map(|s| s.leaf().name).collect();
                    assert_eq!(got, want, "{cell:?}");
                }
            }
        }
    }

    /// A section's key is its place among them all, and names it back.
    #[test]
    fn a_key_names_its_section() {
        for (k, s) in NetSection::ALL.iter().enumerate() {
            assert_eq!((usize::from(s.key()), NetSection::of_key(s.key())), (k, Some(*s)));
        }
        let past = u8::try_from(NetSection::ALL.len()).expect("few sections");
        assert_eq!(NetSection::of_key(past), None);
    }

    /// A section the network does not have visits nothing.
    #[test]
    fn a_section_it_has_not_is_empty() {
        let mut n = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
        for s in [
            NetSection::Ota,
            NetSection::Poc,
            NetSection::Mms,
            NetSection::Relay,
            NetSection::Stream,
            NetSection::Services,
            NetSection::Broadcast,
            NetSection::Mail,
            NetSection::Sync,
            NetSection::Position,
        ] {
            let mut w = ngfxe_emu_state::Saver::new(s.leaf().name);
            n.visit_section(s, &mut w);
            assert_eq!(w.finish().map(|b| b.len()), Ok(0), "{s:?}");
        }
    }
}
