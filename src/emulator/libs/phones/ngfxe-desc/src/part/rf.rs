// SPDX-License-Identifier: MPL-2.0

//! The RF die (L6): the transceiver a baseband programs over its RF control bus (on the DCT-4 boards, the Helgo family
//! on the UPP's RFBus). A machine needs its bus model, its version register's value (the baseband's code branches on
//! it) and, where its radio chain is not the first one fitted, that chain's transmit lead and receive delay.

use crate::digest::digest_fields;
use crate::fact::Fact;
use crate::part::ModelKey;

/// An RF transceiver die on the baseband's RF control bus.
#[derive(Clone, Copy, Debug)]
pub struct RfPart {
    /// The parts list's name for it.
    pub name: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its register model on the bus.
    pub model: Fact<ModelKey>,
    /// The version field its version register returns to the baseband.
    pub version: Fact<u8>,
    /// The radio chain's transmit lead in quarter bits, from the opening of the baseband's transmit window to the first
    /// sample on the air, plus the chain's receive latency: one fitted sum, as the baseband times its bursts from its
    /// own receive timing. `None`: the first chain's, 118 \[S, fitted: every burst of the first DSP generation's builds
    /// at its nominal instant on the boards fitting HLGA618A or HELGO73A\], the MFI's value. It sits on the RF die
    /// because there the boards' chains differ in a part a machine models; whether the die or the companion's
    /// converters hold a difference is \[U\]. An absent lead writes nothing to the machine digest (its growth rule).
    pub tx_lead: Option<Fact<u16>>,
    /// The radio chain's receive delay in quarter bits, from a sample's instant on the air to its word in the
    /// baseband's receive FIFO (the die's baseband filters, the companion's converters, the serial path): the baseband
    /// times what it measures by when the samples reach it, as its search does when it sets its frame from the FCCH.
    /// `None`: 0, the first chain's (the Helgo boards' timing as measured). An absent delay writes nothing to the
    /// machine digest (its growth rule).
    pub rx_delay: Option<Fact<u16>>,
}

// The machine digest's entries (`crate::digest`).

digest_fields!(RfPart {
    name => "name",
    nokia_code => "nokia-code",
    model => "model",
    version => "version",
    tx_lead => "tx-lead",
    rx_delay => "rx-delay"
});
