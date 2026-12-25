// SPDX-License-Identifier: MPL-2.0

//! The host links' pump, the machine's half (item 17b): the phone's bytes out as events, a frontend's bytes in at the
//! lead the UART keeps queued; and a link re-plugged after a restore.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use ngfxe_assembly::AnyNode;
use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_script::uart::HostUart;

use ngfxe_emu_proto::api::Event;

/// Bytes a link keeps queued in the phone's UART (the lead): at 115,200 baud 1 ms is 11.5 bytes, well inside it.
pub(crate) const LINK_LEAD: u32 = 64;
/// Bytes the pump takes at once from what the frontend gave (one read of the endpoint).
pub(crate) const LINK_HOLD: usize = 512;

/// A UART's host side ([`HostUart`]) on its node, for a host link (the FBUS cable, the air in front of an IrDA
/// transceiver) and for the scripted PC's cable.
pub(crate) struct PortUart<'a> {
    /// The node whose port it is.
    pub(crate) node: &'a mut AnyNode,
    /// The port, by the node's number.
    pub(crate) port: usize,
}

impl HostUart for PortUart<'_> {
    fn host_send(&mut self, bytes: &[u8]) -> usize {
        self.node.port_send(self.port, bytes)
    }
    fn host_recv(&mut self, out: &mut [u8]) -> usize {
        self.node.port_recv(self.port, out)
    }
    fn host_pending(&self) -> u32 {
        self.node.port_pending(self.port)
    }
}

/// A link's bytes on their way in: what the frontend gave and the pump has not taken (the endpoint's buffer), and the
/// hold the pump feeds the UART from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LinkIn {
    pub(crate) queue: VecDeque<u8>,
    pub(crate) hold: Vec<u8>,
}

/// One pump of one link, without its endpoint: takes whatever left the phone's pin, then feeds the frontend's bytes in,
/// keeping no more than [`LINK_LEAD`] queued in the UART and refilling the hold [`LINK_HOLD`] at a time. Returns the
/// phone's bytes and the bytes taken into the hold (logged `>>` as they leave the endpoint).
pub(crate) fn pump_link(uart: &mut dyn HostUart, li: &mut LinkIn) -> (Vec<u8>, Vec<u8>) {
    let mut out = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let n = uart.host_recv(&mut buf);
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    let mut taken = Vec::new();
    loop {
        let queued = uart.host_pending();
        if queued >= LINK_LEAD {
            break;
        }
        if li.hold.is_empty() {
            let n = li.queue.len().min(LINK_HOLD);
            if n == 0 {
                break;
            }
            li.hold.extend(li.queue.drain(..n));
            taken.extend_from_slice(&li.hold);
        }
        let want = ((LINK_LEAD - queued) as usize).min(li.hold.len());
        let took = uart.host_send(&li.hold[..want]);
        if took == 0 {
            break;
        }
        li.hold.drain(..took);
    }
    (out, taken)
}

/// The far end plugged back in after a restore. The bytes that had left the phone's pin went down the old cable and are
/// dropped, and so is the hold. The bytes in the UART were restored with it and stay, as does what the frontend gave
/// and the pump has not taken (the world outside the phone). Returns the count dropped.
pub(crate) fn replug_link(uart: &mut dyn HostUart, li: &mut LinkIn) -> u32 {
    let mut buf = [0u8; 512];
    let mut dropped = 0u32;
    loop {
        let n = uart.host_recv(&mut buf);
        if n == 0 {
            break;
        }
        dropped = dropped.wrapping_add(n as u32);
    }
    li.hold.clear();
    dropped
}

/// The host links, each in the place [`LinkId::ALL`] has it.
pub(crate) struct Links {
    /// The open links: those the options name (`--fbus-tcp`, `--ir-tcp`) or a command opened. Only these are pumped;
    /// a closed link's UART host side is machine state, left alone.
    pub(crate) on: [bool; LinkId::COUNT],
    /// Each link's node and port, as the board's surface names them; `None`: the board has no such link.
    pub(crate) at: [Option<(usize, usize)>; LinkId::COUNT],
    /// What a frontend gave each link, waiting for the pump, and its hold.
    pub(crate) input: [LinkIn; LinkId::COUNT],
    /// Host-link pumps run while the phone runs (a flush every 100).
    pub(crate) pumps: u32,
}

impl Links {
    /// Item 17b (and every off-branch iteration): each open link's pump, its bytes as events; a flush every 100 pumps
    /// of a running phone (the off branch counts none).
    pub(crate) fn pump(
        &mut self,
        nodes: &mut [AnyNode],
        (steps, tick): (u64, u64),
        off: bool,
        events: &mut Vec<Event>,
    ) {
        for (i, link) in LinkId::ALL.into_iter().enumerate() {
            if !self.on[i] {
                continue;
            }
            let Some((n, port)) = self.at[i] else {
                continue;
            };
            let Some(node) = nodes.get_mut(n) else {
                continue;
            };
            let (out, taken) = pump_link(&mut PortUart { node, port }, &mut self.input[i]);
            for (to_phone, bytes) in [(false, out), (true, taken)] {
                if !bytes.is_empty() {
                    events.push(Event::LinkBytes {
                        link,
                        to_phone,
                        step: steps,
                        tick,
                        bytes,
                    });
                }
            }
        }
        if !off {
            self.pumps = self.pumps.wrapping_add(1);
            if self.pumps.is_multiple_of(100) {
                events.push(Event::Flush);
            }
        }
    }

    /// Re-plugs every open link after a restore ([`replug_link`]); returns the bytes each dropped.
    pub(crate) fn replug_all(&mut self, nodes: &mut [AnyNode]) -> [Option<u32>; LinkId::COUNT] {
        let mut out = [None; LinkId::COUNT];
        for (i, o) in out.iter_mut().enumerate() {
            if self.on[i] {
                *o = Some(self.replug(nodes, i));
            }
        }
        out
    }

    /// Plugs link `i` in again or for the first time ([`replug_link`]); returns the bytes dropped (0
    /// on a board without the link).
    pub(crate) fn replug(&mut self, nodes: &mut [AnyNode], i: usize) -> u32 {
        let Some((n, port)) = self.at[i] else {
            return 0;
        };
        let Some(node) = nodes.get_mut(n) else {
            return 0;
        };
        replug_link(&mut PortUart { node, port }, &mut self.input[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test UART: what reached the phone in order, how much of it the "firmware" has not taken, what the phone
    /// transmitted.
    #[derive(Default)]
    struct FakeUart {
        got: Vec<u8>,
        unread: u32,
        out: Vec<u8>,
    }

    impl HostUart for FakeUart {
        fn host_send(&mut self, bytes: &[u8]) -> usize {
            self.got.extend_from_slice(bytes);
            self.unread += bytes.len() as u32;
            bytes.len()
        }
        fn host_recv(&mut self, out: &mut [u8]) -> usize {
            let k = self.out.len().min(out.len());
            out[..k].copy_from_slice(&self.out[..k]);
            self.out.drain(..k);
            k
        }
        fn host_pending(&self) -> u32 {
            self.unread
        }
    }

    /// 200 bytes at once: at most the lead queued in the UART, all in order as the firmware reads; the hold is taken
    /// once and reported once.
    #[test]
    fn the_pump_keeps_the_lead_queued_and_no_more() {
        let mut u = FakeUart::default();
        let mut li = LinkIn::default();
        let big: Vec<u8> = (0..200u8).collect();
        li.queue.extend(big.iter().copied());
        let (out, taken) = pump_link(&mut u, &mut li);
        assert!(out.is_empty());
        assert_eq!(taken, big, "the hold takes 200 of up to 512 at once");
        assert_eq!(u.unread, LINK_LEAD, "no more than the lead");
        while u.got.len() < big.len() {
            u.unread = 0; // the firmware reads
            let (_, taken) = pump_link(&mut u, &mut li);
            assert!(taken.is_empty(), "the hold still has them");
        }
        assert_eq!(u.got, big, "all of it, in order");
        // a burst past the hold's size is taken in two
        u = FakeUart::default();
        li.queue.extend(core::iter::repeat_n(7u8, LINK_HOLD + 10));
        let (_, taken) = pump_link(&mut u, &mut li);
        assert_eq!(taken.len(), LINK_HOLD);
        while li.queue.len() == 10 {
            u.unread = 0;
            let (_, taken) = pump_link(&mut u, &mut li);
            if !taken.is_empty() {
                assert_eq!(taken.len(), 10);
            }
        }
        assert!(li.queue.is_empty());
    }

    /// The phone's bytes go out whole, whatever their size.
    #[test]
    fn the_phones_bytes_go_out() {
        let mut u = FakeUart {
            out: (0..=255u8).cycle().take(1300).collect(),
            ..FakeUart::default()
        };
        let (out, _) = pump_link(&mut u, &mut LinkIn::default());
        assert_eq!(out.len(), 1300);
        assert_eq!(out[1299], (1299 % 256) as u8);
    }

    /// A re-plug drops and counts the frame the phone had sent, and drops the hold; the UART's RX bytes and what the
    /// frontend gave stay.
    #[test]
    fn a_replug_drops_what_left_the_phone_and_keeps_the_rest() {
        let mut u = FakeUart {
            out: alloc::vec![0x1E, 0x0C, 0x00, 0x7F, 0x00, 0x02, 0x01, 0x40],
            unread: 3,
            ..FakeUart::default()
        };
        let mut li = LinkIn {
            queue: [1u8, 2].into_iter().collect(),
            hold: alloc::vec![9, 9],
        };
        assert_eq!(replug_link(&mut u, &mut li), 8);
        assert!(u.out.is_empty());
        assert_eq!(u.unread, 3, "the UART's: kept");
        assert!(li.hold.is_empty(), "the old cable's");
        assert_eq!(li.queue.len(), 2, "the world outside the phone");
        u.out.extend_from_slice(b"NEW");
        let (out, _) = pump_link(&mut u, &mut li);
        assert_eq!(out, b"NEW", "what the phone sends from now on is the new client's");
    }
}
