// SPDX-License-Identifier: MPL-2.0

//! A UART's host side: one of the phone's serial ports as a harness outside the phone reaches it, for the FBUS cable
//! (the scripted PC, [`crate::fbus`]) and the host links (the session's pump, IrDA among them). The session implements
//! it over the node's port (`PhoneIo`'s `port_send`, `port_recv`, `port_pending`).

/// One of the phone's UARTs, from outside.
pub trait HostUart {
    /// Bytes the phone has transmitted, oldest first, into `out`; how many.
    fn host_recv(&mut self, out: &mut [u8]) -> usize;
    /// Bytes onto the phone's RX line; how many were taken.
    fn host_send(&mut self, bytes: &[u8]) -> usize;
    /// Bytes given to the line and not yet in the UART.
    fn host_pending(&self) -> u32;
}
