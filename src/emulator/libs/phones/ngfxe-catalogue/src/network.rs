// SPDX-License-Identifier: MPL-2.0

//! What the apps' operator network gives a phone beyond its defaults ([`NETWORKS`]): only what was tried on that phone.
//! Every other phone gets the defaults, so its kept states and recorded runs stay as they were made.

/// What the operator network gives one phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneNetwork {
    /// The phone's type designator (`RH-12`).
    pub product: &'static str,
    /// The coding scheme of its packet data, 1 to 4 (`--net cs=`). CS-4 carries 50 octets of data a radio block, the
    /// default CS-1 carries 20.
    pub coding: u8,
    /// How many timeslots carry its downloads, 1 to 4 (`--net slots=`): at most what the phone's multislot class has. The
    /// 6230 names class 10 as it registers (four down), the 7610 and the 6600 class 6 (three).
    pub slots: u8,
}

/// The phones that get more than the defaults, in the catalogue's order.
pub static NETWORKS: &[PhoneNetwork] = &[
    PhoneNetwork {
        product: "RH-12",
        coding: 4,
        slots: 4,
    },
    PhoneNetwork {
        product: "NHL-10",
        coding: 4,
        slots: 3,
    },
    PhoneNetwork {
        product: "RH-51",
        coding: 4,
        // its browser closes on some long pages; more timeslots are not shown to be safe for it
        slots: 1,
    },
];

/// What the operator network gives the phone of type designator `product`; `None`: its defaults.
#[must_use]
pub fn network_of(product: &str) -> Option<PhoneNetwork> {
    NETWORKS.iter().find(|n| n.product == product).copied()
}
