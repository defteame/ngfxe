// SPDX-License-Identifier: MPL-2.0

//! **The network as the handset's node holds it** (`impl ngfxe_bts::Network for Vnet`): the port the assembly hands the
//! node whose radio camps on the network. The radio boundary under it is in `bss::radio`; the assembly calls the host's
//! side (`operator` and the script) itself.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_bts::Network;
use ngfxe_bts::speech::{FarForm, Plan};
use ngfxe_emu_core::Leaf;
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_state::Visitor;
use ngfxe_um::Cs;

use crate::{CallState, NetSection, Vnet};

impl Network for Vnet {
    fn on_air(&self) -> bool {
        self.on_air
    }

    fn call_active(&self) -> bool {
        self.call.state == CallState::Active
    }

    fn call_active_at(&self) -> u64 {
        self.call.active_at
    }

    fn far_plan(&self) -> Option<Plan> {
        Vnet::far_plan(self)
    }

    fn far_wants(&self, form: FarForm, out: &mut Vec<[u8; 32]>) {
        Vnet::far_wants(self, form, out);
    }

    fn far_give(&mut self, sha256: [u8; 32], content: &SoundContent) {
        Vnet::far_give(self, sha256, content);
    }

    fn far_content(&self, sha256: &[u8; 32]) -> Option<&SoundContent> {
        Vnet::far_content(self, sha256)
    }

    fn sections(&self, out: &mut Vec<(u8, Leaf)>) {
        out.extend(Vnet::sections(self).map(|s| (s.key(), s.leaf())));
    }

    fn may_lack(&self, key: u8) -> bool {
        matches!(
            NetSection::of_key(key),
            Some(
                NetSection::Inet
                    | NetSection::Poc
                    | NetSection::Relay
                    | NetSection::Services
                    | NetSection::Broadcast
                    | NetSection::Mail
                    | NetSection::Sync
                    | NetSection::Position
            )
        )
    }

    fn visit_section(&mut self, key: u8, v: &mut dyn Visitor) {
        if let Some(s) = NetSection::of_key(key) {
            Vnet::visit_section(self, s, v);
        }
    }

    fn gone_sections(&self, out: &mut Vec<(u8, Leaf)>) {
        out.extend(Vnet::gone_sections(self).map(|s| (s.key(), s.leaf())));
    }

    fn visit_gone(&mut self, key: u8, v: &mut dyn Visitor) {
        if let Some(s) = NetSection::of_key(key) {
            Vnet::visit_gone(self, s, v);
        }
    }

    fn set_coding(&mut self, cs: Cs) {
        self.goes_on_in(cs);
    }

    fn twin(&self) -> Option<Box<dyn Network>> {
        Some(Box::new(self.clone()))
    }

    fn facts(&self) -> Option<Vec<u8>> {
        self.to_facts()
    }

    fn given(&self, out: &mut Vec<[u8; 32]>) {
        self.far.names(out);
    }

    fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        Vnet::report(self, f)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use super::*;
    use crate::{Internet, NetConfig, VnetCell};

    /// The port gives the network's on-air state, call, keyed sections in registration order, and report.
    #[test]
    fn the_port_is_the_network() {
        let cell = VnetCell {
            gprs: true,
            internet: Internet::Host,
            ..VnetCell::default()
        };
        let mut n = Vnet::new(&NetConfig::new(cell, 26_000_000));
        let off = Vnet::new(&NetConfig {
            on_air: false,
            ..NetConfig::new(cell, 26_000_000)
        });
        assert!(Network::on_air(&n) && !Network::on_air(&off));
        assert!(!n.call_active() && n.call_active_at() == 0 && Network::far_plan(&n).is_none());
        n.call.state = CallState::Active;
        n.call.active_at = 99;
        assert!(n.call_active() && n.call_active_at() == 99);
        let mut keyed = Vec::new();
        Network::sections(&n, &mut keyed);
        let names: Vec<&str> = keyed.iter().map(|(_, l)| l.name).collect();
        let own: Vec<&str> = Vnet::sections(&n).map(|s| s.leaf().name).collect();
        assert_eq!(names, own);
        assert!(
            keyed
                .iter()
                .all(|(k, l)| NetSection::of_key(*k).map(NetSection::leaf) == Some(*l))
        );
        let (mut port, mut own) = (String::new(), String::new());
        assert!(Network::report(&n, &mut port).is_ok() && n.report(&mut own).is_ok());
        assert_eq!(port, own);
    }
}
