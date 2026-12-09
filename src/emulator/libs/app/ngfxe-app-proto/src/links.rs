// SPDX-License-Identifier: MPL-2.0

//! The PC tools' links of a running phone, as the page shows them.

use serde::{Deserialize, Serialize};

/// What a link is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum LinkStatus {
    /// Turned off.
    #[default]
    Off,
    /// The phone has no such link (a board with no infrared).
    Missing,
    /// Opening; on the web, looking for `ngfxe bridge`.
    Looking,
    /// The browser is asking the person whether the page may reach this computer.
    Asking,
    /// The browser does not let the page reach this computer.
    Denied,
    /// The browser's question was not answered: closed, or left standing.
    Unanswered,
    /// `ngfxe bridge` is not running on this computer.
    NoBridge,
    /// The bridge stopped.
    BridgeGone,
    /// Waiting for a PC tool.
    Listening {
        /// Where it connects: `127.0.0.1:6000`.
        addr: String,
    },
    /// A PC tool is connected.
    Connected {
        /// Its address.
        peer: String,
        /// What it has sent, kilobytes, rounded up.
        kb_in: u64,
        /// What the phone has sent it, kilobytes, rounded up.
        kb_out: u64,
    },
    /// ngfxe's own PC has the cable (an install): a tool connecting now waits.
    PcUsing,
    /// Another program has the port.
    PortTaken {
        /// The port.
        port: u16,
    },
    /// Another page of ngfxe's has the port.
    PortShared {
        /// The port.
        port: u16,
    },
    /// It could not be opened, in the host's words.
    Failed {
        /// Why.
        why: String,
    },
}

/// One link.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LinkView {
    /// What it is doing.
    pub state: LinkStatus,
    /// The connections closed because a browser made them (a web request, WebRTC), not a PC tool.
    #[serde(default)]
    pub web_requests: u32,
    /// The last PC tool stopped answering and was let go, and none has connected since.
    #[serde(default)]
    pub tool_stopped: bool,
}

/// Both links.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LinksView {
    /// The cable.
    pub fbus: LinkView,
    /// Infrared.
    pub ir: LinkView,
}
