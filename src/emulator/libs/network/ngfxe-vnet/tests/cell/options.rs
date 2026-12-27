// SPDX-License-Identifier: MPL-2.0

//! The network's sections in a network with another name and with other services of those a person turns on and off.

use super::*;

use ngfxe_bts::Network;
use ngfxe_emu_core::net_options::Internet;
use ngfxe_emu_state::{Loader, Visit, Visitor, save};
use ngfxe_vnet::NetSection;

/// One section of a network.
struct Section<'a>(&'a mut Vnet, NetSection);

impl Visit for Section<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.0.visit_section(self.1, v);
    }
}

fn network(name: &[u8], on: bool) -> Vnet {
    let mut c = VnetCell {
        gprs: true,
        internet: if on { Internet::Host } else { Internet::Operator },
        relay: on,
        poc: on,
        ..VnetCell::default()
    };
    c.name_long = [0; 32];
    c.name_long[..name.len()].copy_from_slice(name);
    c.name_short = [0; 16];
    c.name_short[..name.len()].copy_from_slice(name);
    Vnet::new(&NetConfig::new(c, 26_000_000))
}

fn kept(n: &mut Vnet) -> Vec<(NetSection, Vec<u8>)> {
    let has: Vec<NetSection> = n.sections().collect();
    has.into_iter()
        .map(|s| (s, save(s.leaf().name, &mut Section(n, s)).unwrap()))
        .collect()
}

/// The three sections go and come with their services, every other loads as it was, and the network keeps its names.
#[test]
fn other_services_and_another_name_go_on() {
    let options = [NetSection::Inet, NetSection::Poc, NetSection::Relay];
    for on in [true, false] {
        let (mut old, mut new) = (network(b"One", !on), network(b"Another", on));
        let mut fresh = network(b"Another", on);
        let gone: Vec<NetSection> = new.gone_sections().collect();
        assert_eq!(gone, if on { &[][..] } else { &options[..] });
        let mut keyed = Vec::new();
        Network::gone_sections(&new, &mut keyed);
        assert_eq!(
            keyed,
            gone.iter().map(|s| (s.key(), s.leaf())).collect::<Vec<_>>(),
            "the node's"
        );
        let saved = kept(&mut old);
        let has: Vec<NetSection> = new.sections().collect();
        for &s in &has {
            let Some((_, b)) = saved.iter().find(|(o, _)| *o == s) else {
                assert!(options.contains(&s) && new.may_lack(s.key()), "{s:?}");
                continue;
            };
            let mut l = Loader::new(s.leaf().name, b);
            new.visit_section(s, &mut l);
            assert_eq!(l.remaining(), 0, "{s:?}");
            assert!(l.into_error().is_none(), "{s:?}");
        }
        for (s, b) in saved.iter().filter(|(s, _)| !has.contains(s)) {
            assert!(gone.contains(s), "{s:?}");
            let mut l = Loader::new(s.leaf().name, b);
            Network::visit_gone(&mut new, s.key(), &mut l);
            assert_eq!(l.remaining(), 0, "{s:?}");
            assert!(l.into_error().is_none(), "{s:?}");
        }
        assert_eq!(new.cell.name_long, fresh.cell.name_long);
        assert_eq!(kept(&mut new), kept(&mut fresh), "as if it had never been another");
    }
}

/// Without packet data, or without an internet, nothing of the three may be left over.
#[test]
fn only_a_network_with_an_internet_has_been_without_them() {
    for (gprs, internet) in [(false, Internet::Host), (true, Internet::Off)] {
        let c = VnetCell {
            gprs,
            internet,
            ..VnetCell::default()
        };
        let n = Vnet::new(&NetConfig::new(c, 26_000_000));
        assert_eq!(n.gone_sections().count(), 0, "{gprs} {internet:?}");
    }
}
