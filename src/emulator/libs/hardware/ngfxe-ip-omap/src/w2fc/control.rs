// SPDX-License-Identifier: MPL-2.0

//! Control transfers: the requests the core answers itself, and how far the transfer under way is.

use ngfxe_emu_state::Visit;
use ngfxe_usb::bus::{SETUP_LEN, TO_HOST};

/// The standard requests' numbers \[C:doc: USB 1.1, table 9-4\].
mod request {
    pub(super) const GET_STATUS: u8 = 0;
    pub(super) const CLEAR_FEATURE: u8 = 1;
    pub(super) const SET_FEATURE: u8 = 3;
    pub(super) const SET_ADDRESS: u8 = 5;
    pub(super) const GET_DESCRIPTOR: u8 = 6;
    pub(super) const SET_DESCRIPTOR: u8 = 7;
    pub(super) const GET_CONFIGURATION: u8 = 8;
    pub(super) const SET_CONFIGURATION: u8 = 9;
    pub(super) const GET_INTERFACE: u8 = 10;
    pub(super) const SET_INTERFACE: u8 = 11;
    pub(super) const SYNCH_FRAME: u8 = 12;
}

/// `bmRequestType`: what the request is for.
const RECIPIENT: u8 = 0x1F;
/// `bmRequestType`: a standard request has neither of these bits.
const TYPE: u8 = 0x60;
const DEVICE: u8 = 0;
const INTERFACE: u8 = 1;
const ENDPOINT: u8 = 2;
/// The feature of the device that lets it wake the host.
const REMOTE_WAKEUP: u16 = 1;

/// What is to be done with a SETUP packet.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Request {
    /// The software decodes it.
    Software,
    /// The core refuses it.
    Refused,
    /// The core answers with the device's status.
    DeviceStatus,
    /// The core answers with an endpoint's (its address).
    EndpointStatus(u8),
    /// The core takes up an address.
    Address(u8),
    /// The core is allowed to wake the host, or no longer.
    Wakeup(bool),
}

impl Request {
    /// Which requests the core decodes \[C:doc: 13.2\].
    pub(super) const fn read(packet: &[u8; SETUP_LEN]) -> Request {
        let [kind, number, value_low, value_high, index, ..] = *packet;
        let value = u16::from_le_bytes([value_low, value_high]);
        if kind & TYPE != 0 {
            return Request::Software;
        }
        match (kind & RECIPIENT, number) {
            (DEVICE, request::GET_STATUS) => Request::DeviceStatus,
            (ENDPOINT, request::GET_STATUS) => Request::EndpointStatus(index),
            (DEVICE, request::CLEAR_FEATURE | request::SET_FEATURE) if value == REMOTE_WAKEUP => {
                Request::Wakeup(number == request::SET_FEATURE)
            }
            (DEVICE, request::SET_ADDRESS) => Request::Address(value_low & 0x7F),
            (DEVICE, request::GET_DESCRIPTOR | request::SET_DESCRIPTOR)
            | (DEVICE, request::GET_CONFIGURATION | request::SET_CONFIGURATION)
            | (INTERFACE, request::GET_STATUS | request::GET_DESCRIPTOR)
            | (INTERFACE, request::GET_INTERFACE | request::SET_INTERFACE)
            | (ENDPOINT, request::CLEAR_FEATURE | request::SET_FEATURE | request::SYNCH_FRAME) => Request::Software,
            _ => Request::Refused,
        }
    }
}

/// What the end of a transfer that the core answers itself brings.
pub(super) mod outcome {
    /// Nothing.
    pub(crate) const NONE: u8 = 0;
    /// The address in the first byte of the answer.
    pub(crate) const ADDRESS: u8 = 1;
    /// The device may wake the host.
    pub(crate) const WAKEUP: u8 = 2;
    /// It may not.
    pub(crate) const NO_WAKEUP: u8 = 3;
}

/// The control transfer under way.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Control {
    /// There is one: a SETUP packet came, and its status has not gone.
    #[state]
    pub(super) under_way: bool,
    /// The core answers it, not the software.
    #[state]
    pub(super) own: bool,
    /// The rest of it is refused.
    #[state]
    pub(super) refused: bool,
    /// Its data goes to the host.
    #[state]
    pub(super) to_host: bool,
    /// The bytes of data the SETUP packet names.
    #[state]
    pub(super) length: u16,
    /// Those that went or came.
    #[state]
    pub(super) moved: u16,
    /// The core's answer, or the address to take up.
    #[state]
    pub(super) answer: [u8; 2],
    /// What its end brings ([`outcome`]).
    #[state]
    pub(super) outcome: u8,
}

impl Control {
    pub(super) const NONE: Control = Control {
        under_way: false,
        own: false,
        refused: false,
        to_host: false,
        length: 0,
        moved: 0,
        answer: [0; 2],
        outcome: outcome::NONE,
    };

    /// The transfer a SETUP packet begins, the software's.
    pub(super) const fn begun(packet: &[u8; SETUP_LEN]) -> Control {
        let length = u16::from_le_bytes([packet[6], packet[7]]);
        Control {
            under_way: true,
            to_host: packet[0] & TO_HOST != 0 && length != 0,
            length,
            ..Control::NONE
        }
    }
}
