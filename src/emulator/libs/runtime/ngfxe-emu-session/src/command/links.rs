// SPDX-License-Identifier: MPL-2.0

//! The host links' commands: a frontend's bytes for a link's pump (item 17b, [`crate::drivers`]), and a link opened on
//! demand.

use alloc::vec::Vec;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::LinkId;

use super::unsupported;
use crate::session::Session;

impl Session {
    /// [`Command::LinkBytes`]: queued for the link's next pump, logged now; refused on a link that is not plugged.
    pub(super) fn link_bytes(&mut self, link: LinkId, bytes: Vec<u8>, steps: u64) {
        let Some(i) = link.index().filter(|&i| self.drivers.links.on[i]) else {
            self.drivers
                .events
                .push(unsupported(steps, "bytes on a host link that is not plugged"));
            return;
        };
        self.drivers.links.input[i].queue.extend(bytes.iter().copied());
        self.log_now(&Command::LinkBytes { link, bytes }, steps);
    }

    /// [`Command::OpenLink`]: switches the link's pump on and drops what left the pin while no cable was plugged.
    pub(super) fn open_link(&mut self, c: &Command, link: LinkId, steps: u64) {
        let no = match link {
            LinkId::FBUS => None,
            LinkId::IR if self.link_available(link) => None,
            LinkId::IR => Some("the IrDA link (the board has no IrDA transceiver)"),
            _ if self.link_available(link) => None,
            LinkId::BT => Some("the Bluetooth link (the board has no Bluetooth module)"),
            _ => Some("a host link this machine does not have"),
        };
        if let Some(no) = no {
            self.drivers.events.push(unsupported(steps, no));
            return;
        }
        let Some(i) = link.index() else { return };
        if self.drivers.links.on[i] {
            return;
        }
        self.drivers.links.on[i] = true;
        self.assembled.machine.plug_links();
        let _ = self.drivers.links.replug(self.assembled.machine.nodes_mut(), i);
        self.log_now(c, steps);
    }
}
