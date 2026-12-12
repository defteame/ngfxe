// SPDX-License-Identifier: MPL-2.0

//! The models of a supported family the apps hold back ([`HELD_FROM_APPS`]): a phone being brought up that has not yet
//! been verified at real time in a browser, at idle, in its menus and in a call, with its internet working. Every build
//! has it: the command line and the gate run it, but the support table leaves it out (`crate::support::table_of`), so
//! Home and the quick guide never offer it.

/// A model the apps hold back: its type designator and its marketing name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldBack {
    /// Its type designator (`NHM-7`).
    pub product: &'static str,
    /// Its marketing name (`Nokia 8310`).
    pub model: &'static str,
}

/// The models of a supported family the apps hold back until they are verified at real time, in the catalogue's
/// order. The commit that records a model's verified real-time figures takes it off.
pub static HELD_FROM_APPS: &[HeldBack] = &[HeldBack {
    product: "NHM-7",
    model: "Nokia 8310",
}];

/// Whether the apps hold back the model of type designator `product` ([`HELD_FROM_APPS`]).
#[must_use]
pub fn held_from_apps(product: &str) -> bool {
    HELD_FROM_APPS.iter().any(|h| h.product == product)
}
