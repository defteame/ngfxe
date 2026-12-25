// SPDX-License-Identifier: MPL-2.0

//! The bus as a full-speed device meets it: a reset, the frames, and the transactions \[C:doc: USB 2.0, 5 and 8\].
//!
//! The wire loses nothing, so a transaction is one call: a packet that a device takes or gives is acknowledged by the
//! same call. A device keeps the data toggles of its endpoints itself, as the host does, since software resets them.

/// The most bytes a control, bulk or interrupt endpoint's packet carries at full speed.
pub const PACKET_MAX: usize = 64;
/// The bytes of a SETUP packet.
pub const SETUP_LEN: usize = 8;
/// An endpoint address's direction bit: to the host.
pub const TO_HOST: u8 = 0x80;
/// An endpoint address's number.
pub const NUMBER: u8 = 0x0F;

/// What a device answers a SETUP or OUT transaction with.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Handshake {
    /// The packet is taken.
    Ack,
    /// Not now: the host tries again.
    Nak,
    /// The endpoint is halted, or the request is refused.
    Stall,
    /// Nothing: no such address or endpoint.
    Silent,
}

/// What a device answers an IN transaction with.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Given {
    /// A packet of so many bytes, with its data toggle.
    Packet {
        /// Its bytes.
        len: usize,
        /// DATA1, else DATA0.
        data1: bool,
    },
    /// Nothing yet: the host tries again.
    Nak,
    /// The endpoint is halted, or the request is refused.
    Stall,
    /// Nothing: no such address or endpoint.
    Silent,
}

/// A device controller on the bus.
pub trait Device {
    /// Whether the pull-up on D+ is on: the host sees a device.
    fn connected(&self) -> bool;
    /// The host resets the bus.
    fn reset(&mut self);
    /// That reset is over. A controller that tells its software of a reset once has nothing to do here. A device that
    /// goes in the middle of a reset is not told.
    fn reset_over(&mut self) {}
    /// The bus has been idle for 3 ms (`true`), or carries frames again.
    fn suspend(&mut self, idle: bool);
    /// Whether a transaction with endpoint `endpoint` (an endpoint address, [`TO_HOST`] in it) of device `address`
    /// would get another answer than NAK. The host need not try before.
    fn ready(&self, address: u8, endpoint: u8) -> bool;
    /// A SETUP transaction to endpoint 0 of device `address`.
    fn setup(&mut self, address: u8, packet: &[u8; SETUP_LEN]) -> Handshake;
    /// An OUT transaction to endpoint `number` of device `address`.
    fn take(&mut self, address: u8, number: u8, data1: bool, bytes: &[u8]) -> Handshake;
    /// An IN transaction from endpoint `number` of device `address`; the packet goes to `out`.
    fn give(&mut self, address: u8, number: u8, out: &mut [u8; PACKET_MAX]) -> Given;
}

/// The time a transaction with `bytes` bytes of data takes at 12 Mbit/s, in nanoseconds: the token, the data and the
/// handshake with their synchronisation, the turnarounds and the worst case of bit stuffing \[C:doc: USB 2.0, 5.11.3\].
#[must_use]
pub const fn transaction_ns(bytes: usize) -> u64 {
    // 9107 ns and 83.54 ns a bit, with 3.167 bit times and 7/6 of the bits
    9_107 + (8_354 * (3_167 + 8 * bytes as u64 * 7_000 / 6)) / 100_000 + HOST_DELAY_NS
}

/// The host's own delay in a transaction \[S\].
const HOST_DELAY_NS: u64 = 1_000;

#[cfg(test)]
mod tests {
    use super::*;

    /// Full packets fill a frame with 19 at most, as the specification's table 5-9 has it with no overhead of a host.
    #[test]
    fn a_frame_holds_what_the_specification_says() {
        let full = 1_000_000 / transaction_ns(PACKET_MAX);
        assert!((16..=19).contains(&full), "{full}");
        assert!(transaction_ns(0) < transaction_ns(8));
    }
}
