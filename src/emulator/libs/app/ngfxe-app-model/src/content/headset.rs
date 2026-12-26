// SPDX-License-Identifier: MPL-2.0

//! The wireless headset near the running phone (`options::PhoneOptions::bluetooth_headset`): what a person does with it
//! ([`HeadsetCmd`]) and how it stands ([`HeadsetView`]). It is there for the phone as the virtual PC is, a second device
//! on the phone's air: the phone finds it, pairs with it and has its calls' sound on it. That sound is the computer's
//! own, as the phone's is, and no part of this.

use serde::{Deserialize, Serialize};

/// What a person does with the headset: the protocol's `headset` command (`ngfxe_app_proto::protocol`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum HeadsetCmd {
    /// It comes near the phone, or goes away.
    Near {
        /// It is near.
        on: bool,
    },
    /// Its button, which takes a call and ends one. Nothing while the phone is not connected to it.
    Press,
}

/// How the headset stands.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HeadsetView {
    /// It is near the phone.
    pub near: bool,
    /// The phone is connected to it: its button works.
    pub connected: bool,
    /// A call's sound is on it.
    pub call: bool,
}
