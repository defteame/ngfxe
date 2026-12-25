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
}

/// The phones that get more than the defaults, in the catalogue's order.
pub static NETWORKS: &[PhoneNetwork] = &[
    PhoneNetwork {
        product: "RH-12",
        services: true,
    },
    PhoneNetwork {
        product: "NHL-10",
        services: true,
    },
    PhoneNetwork {
        product: "RH-51",
        services: true,
    },
];

/// What the operator network gives the phone of type designator `product`; `None`: its defaults.
#[must_use]
pub fn network_of(product: &str) -> Option<PhoneNetwork> {
    NETWORKS.iter().find(|n| n.product == product).copied()
}
