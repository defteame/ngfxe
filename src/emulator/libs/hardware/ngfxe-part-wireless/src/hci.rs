// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth controller behind the 6230's module, with nobody around: it answers what the phone's
//! Bluetooth menus send as the Bluetooth specification has a controller answer when no other device is in range, and an
//! inquiry ends after its own length with no device found. It has no links, no radio and no peers \[S\]; a device in
//! range would be answered for by [`crate::controller`], which the other modules have.
//!
//! The packets are the specification's UART transport's: a type ([`kind`]), then the command, data or event. What the
//! controller keeps ([`Controller`]) lies in the module's own state.

/// The packet types \[S: the Bluetooth specification's UART transport\].
pub mod kind {
    /// An HCI command (host to chip).
    pub const COMMAND: u8 = 1;
    /// HCI ACL data.
    pub const ACL: u8 = 2;
    /// An HCI event (chip to host).
    pub const EVENT: u8 = 4;
}

/// HCI opcodes the modules know \[S: the Bluetooth specification's\].
pub mod op {
    /// The vendor command (CSR's extensions and Nokia's channel).
    pub const VENDOR: u16 = 0xFC00;
    /// Read Buffer Size.
    pub const READ_BUFFER_SIZE: u16 = 0x1005;
    /// Host Buffer Size.
    pub const HOST_BUFFER_SIZE: u16 = 0x0C33;
    /// Set Host Controller To Host Flow Control.
    pub const HOST_FLOW_CONTROL: u16 = 0x0C31;
    /// Write Connection Accept Timeout.
    pub const WRITE_ACCEPT_TIMEOUT: u16 = 0x0C16;
    /// Write Page Timeout.
    pub const WRITE_PAGE_TIMEOUT: u16 = 0x0C18;
    /// Read Local Version Information.
    pub const READ_LOCAL_VERSION: u16 = 0x1001;
    /// Read Local Supported Features.
    pub const READ_LOCAL_FEATURES: u16 = 0x1003;
    /// Write Class of Device.
    pub const WRITE_CLASS_OF_DEVICE: u16 = 0x0C24;
    /// Read BD_ADDR.
    pub const READ_BD_ADDR: u16 = 0x1009;
    /// Inquiry.
    pub const INQUIRY: u16 = 0x0401;
    /// Inquiry Cancel.
    pub const INQUIRY_CANCEL: u16 = 0x0402;
    /// Write Local Name.
    pub const WRITE_LOCAL_NAME: u16 = 0x0C13;
    /// Read Local Name.
    pub const READ_LOCAL_NAME: u16 = 0x0C14;
    /// Write Scan Enable.
    pub const WRITE_SCAN_ENABLE: u16 = 0x0C1A;
    /// Write Current IAC LAP.
    pub const WRITE_CURRENT_IAC_LAP: u16 = 0x0C3A;
}

/// An inquiry's length unit: 1.28 s \[S: the Bluetooth specification's Inquiry_Length\].
pub const INQUIRY_UNIT_US: u64 = 1_280_000;

/// Inquiry Complete, status 0 and no responses: nobody answered.
pub const INQUIRY_COMPLETE: [u8; 5] = [kind::EVENT, 0x01, 2, 0x00, 0x00];

/// The bytes of a Local Name.
pub const NAME_LEN: usize = 248;

/// The longest event built here: Read Local Name's Command Complete.
const EVENT_MAX: usize = 7 + NAME_LEN;

/// An event for the host.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Event {
    b: [u8; EVENT_MAX],
    n: usize,
}

impl Event {
    /// Its bytes, the packet's type first.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.b.get(..self.n).unwrap_or(&[])
    }

    /// A Command Complete for `opcode`, one more command allowed, with `ret`, its status first.
    #[must_use]
    pub fn complete(opcode: u16, ret: &[u8]) -> Event {
        let mut b = [0u8; EVENT_MAX];
        let ret = &ret[..ret.len().min(EVENT_MAX - 6)];
        let [o0, o1] = opcode.to_le_bytes();
        b[..7].copy_from_slice(&[kind::EVENT, 0x0E, (3 + ret.len()) as u8, 0x01, o0, o1, 0]);
        b[6..6 + ret.len()].copy_from_slice(ret);
        Event { b, n: 6 + ret.len() }
    }

    /// A Command Complete for `opcode` with status 0 and what it reads.
    #[must_use]
    pub fn read(opcode: u16, v: &[u8]) -> Event {
        let mut ret = [0u8; 1 + NAME_LEN];
        let n = v.len().min(NAME_LEN);
        ret[1..=n].copy_from_slice(&v[..n]);
        Event::complete(opcode, &ret[..=n])
    }

    /// Read Buffer Size's answer: ACL data length, SCO data length, ACL packets, SCO packets.
    #[must_use]
    pub fn buffers((acl_len, sco_len, acl, sco): (u16, u8, u16, u16)) -> Event {
        let ([a0, a1], [n0, n1], [s0, s1]) = (acl_len.to_le_bytes(), acl.to_le_bytes(), sco.to_le_bytes());
        Event::complete(op::READ_BUFFER_SIZE, &[0x00, a0, a1, sco_len, n0, n1, s0, s1])
    }

    /// A Command Status for `opcode`: status 0, one command allowed.
    #[must_use]
    pub fn status(opcode: u16) -> Event {
        let mut b = [0u8; EVENT_MAX];
        let [o0, o1] = opcode.to_le_bytes();
        b[..7].copy_from_slice(&[kind::EVENT, 0x0F, 4, 0x00, 0x01, o0, o1]);
        Event { b, n: 7 }
    }
}

/// What the controller keeps, lent by the module whose state it is.
#[derive(Debug)]
pub struct Controller<'a> {
    /// The scans the host last enabled (Write Scan Enable: bit 0 inquiry scan, bit 1 page scan).
    pub scan: &'a mut u8,
    /// The name the host last wrote (Write Local Name), NUL-padded.
    pub name: &'a mut [u8; NAME_LEN],
    /// The step the inquiry under way ends, with no device found; 0 when none is under way.
    pub inquiry_done_at: &'a mut u64,
}

impl Controller<'_> {
    /// The answer to command `opcode` with `params` at step `now` of `step_hz` a second, for a controller whose address
    /// is `address` (the LAP's low byte first); `None` for a command that is not the menus'.
    pub fn answer(&mut self, opcode: u16, params: &[u8], address: [u8; 6], now: u64, step_hz: u64) -> Option<Event> {
        Some(match opcode {
            op::READ_BD_ADDR => {
                let [l0, l1, l2, uap, n0, n1] = address;
                Event::complete(opcode, &[0x00, l0, l1, l2, uap, n0, n1])
            }
            op::WRITE_LOCAL_NAME => {
                let n = params.len().min(NAME_LEN);
                *self.name = [0; NAME_LEN];
                self.name[..n].copy_from_slice(&params[..n]);
                Event::complete(opcode, &[0x00])
            }
            op::WRITE_SCAN_ENABLE => {
                *self.scan = params.first().copied().unwrap_or(0);
                Event::complete(opcode, &[0x00])
            }
            op::WRITE_CURRENT_IAC_LAP => Event::complete(opcode, &[0x00]),
            op::INQUIRY => {
                // its end comes once its length has passed
                let units = u64::from(params.get(3).copied().unwrap_or(1).max(1));
                *self.inquiry_done_at = now + steps(units * INQUIRY_UNIT_US, step_hz);
                Event::status(opcode)
            }
            op::INQUIRY_CANCEL => {
                *self.inquiry_done_at = 0;
                Event::complete(opcode, &[0x00])
            }
            _ => return None,
        })
    }
}

/// `us` microseconds in steps of `step_hz` a second, at least one.
#[must_use]
pub const fn steps(us: u64, step_hz: u64) -> u64 {
    let s = us * step_hz / 1_000_000;
    if s == 0 { 1 } else { s }
}
