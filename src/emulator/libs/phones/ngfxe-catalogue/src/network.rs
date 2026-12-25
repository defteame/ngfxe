// SPDX-License-Identifier: MPL-2.0

//! What the apps' operator network gives a phone beyond its defaults ([`NETWORKS`]): only what was tried on that phone.
//! Every other phone gets the defaults, so its kept states and recorded runs stay as they were made.

/// What the operator network gives one phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneNetwork {
    /// The phone's type designator (`RH-12`).
    pub product: &'static str,
    /// It answers the phone's services: call divert, call waiting, call barring, service codes and delivery reports
    /// (`--net services=on`).
    pub services: bool,
    /// The coding scheme of its packet data, 1 to 4 (`--net cs=`). CS-4 carries 50 octets of data a radio block, the
    /// default CS-1 carries 20.
    pub coding: u8,
}

/// The phones that get more than the defaults, in the catalogue's order.
pub static NETWORKS: &[PhoneNetwork] = &[
    PhoneNetwork {
        product: "RH-12",
        services: true,
        coding: 4,
    },
    PhoneNetwork {
        product: "NHL-10",
        services: true,
        coding: 4,
    },
    PhoneNetwork {
        product: "RH-51",
        services: true,
        coding: 4,
    },
];

/// What the operator network gives the phone of type designator `product`; `None`: its defaults.
#[must_use]
pub fn network_of(product: &str) -> Option<PhoneNetwork> {
    NETWORKS.iter().find(|n| n.product == product).copied()
}
