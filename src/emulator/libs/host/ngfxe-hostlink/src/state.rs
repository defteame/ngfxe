// SPDX-License-Identifier: MPL-2.0

//! What a host link is doing ([`LinkState`]), typed once for every host: the native port, the web page's search for
//! `ngfxe bridge`, and who has the cable. The apps word it (`ngfxe-app-model`); nothing matches on its words.

use core::fmt;

/// What a link is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum LinkState {
    /// No link: none asked for.
    #[default]
    Off,
    /// Web: looking for `ngfxe bridge` on this computer.
    Looking,
    /// Web: the browser is asking the person whether the page may reach this computer.
    Asking,
    /// Web: the browser does not let the page reach this computer; the person said no, now or before.
    Denied,
    /// Web: the browser's question was not answered: closed, or left standing. An answer that comes still counts.
    Unanswered,
    /// Web: `ngfxe bridge` is at none of its ports.
    NoBridge,
    /// Web: the bridge stopped, or the connection to it broke.
    BridgeGone,
    /// Waiting for a PC tool at this address.
    Listening {
        /// `127.0.0.1:6000`.
        addr: String,
    },
    /// A PC tool is connected.
    Connected {
        /// The tool's address.
        peer: String,
        /// Bytes it has sent since it connected.
        bytes_in: u64,
        /// Bytes the phone has sent it since then.
        bytes_out: u64,
    },
    /// ngfxe's own PC has the cable; a tool connecting now waits.
    PcUsing,
    /// Another program has the port.
    PortTaken {
        /// The port asked for.
        port: u16,
    },
    /// Another page of ngfxe's has the port (through the same bridge).
    PortShared {
        /// The port asked for.
        port: u16,
    },
    /// It could not be opened for another reason, in the host's words.
    Failed {
        /// Why.
        why: String,
    },
}

/// Why a link did not open: what to show, and the refusal's words for a command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoLink {
    /// [`LinkState::PortTaken`] or [`LinkState::Failed`], or the search's end.
    pub state: LinkState,
    /// The reason, with the host's error number when there is one.
    pub words: String,
}

impl fmt::Display for NoLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

impl core::error::Error for NoLink {}
