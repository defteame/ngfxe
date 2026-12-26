// SPDX-License-Identifier: MPL-2.0

//! A PC with Bluetooth in front of the phone, sans-IO.
//!
//! The phone's controller (`ngfxe-part-wireless`) carries what goes over its air as frames ([`ngfxe_bluetooth::air`]);
//! this module is the device at the other end. [`station`] is the device on the air, there whether a job runs or not: a
//! phone finds it, pairs with it and sends it files. [`session`] is what a job does with it: find the phone, ask for
//! its services, open one. Between them lie the host's layers, each in its own module: [`l2cap`], [`sdp`] and
//! [`rfcomm`]; OBEX is [`crate::obex`], the same as over infrared and USB. A [`headset`] is the same station with
//! another service.
//!
//! Everything follows the published specifications (the Bluetooth core specification 1.1 and 1.2 and its profiles,
//! GSM TS 07.10 for RFCOMM's frames). Pairing is the outcome alone: a code entered on both sides, equal or not. No key
//! is computed and nothing is ciphered.

pub mod headset;
pub mod l2cap;
pub mod rfcomm;
pub mod sdp;
pub mod session;
pub mod station;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;
use core::time::Duration;

use ngfxe_bluetooth::air::Address;

pub use headset::Heard;
pub use station::{Device, Event, Kind, Station};

/// The device, shared by its caller and the running job on one thread; no borrow is held across a wait.
#[derive(Clone, Debug)]
pub struct Radio(Rc<RefCell<Station>>);

impl Radio {
    /// `device`, coming on the air at `now`.
    #[must_use]
    pub fn new(device: Device, now: Duration) -> Radio {
        Radio(Rc::new(RefCell::new(Station::new(device, now))))
    }

    /// Does `f` with the station.
    pub fn with<T>(&self, f: impl FnOnce(&mut Station) -> T) -> T {
        f(&mut self.0.borrow_mut())
    }
}

/// An address as it is written, the high byte first: `02:00:00:00:C1:0A`.
#[must_use]
pub fn written(a: Address) -> String {
    let [f, e, d, c, b, a] = a;
    format!("{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}")
}
