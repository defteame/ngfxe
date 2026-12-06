// SPDX-License-Identifier: MPL-2.0

//! The CIM-50M5A IrDA transceiver (Vishay's; the TIKU EDGE boards' N350): the optical front end of the accessory
//! interface's infrared, with receive and transmit on two pins and shutdown (SD) on a third.
//!
//! What the firmware does \[C:fw: the 6230's 05.50\]: the infrared driver powers the transceiver by driving SD low
//! (`0xC0F42`) and shuts it down by driving it high (`0xC0F84`), as the 6220's driver does its RPM960. The infrared
//! self-test (`0x9E6C0`, the infrared task's answer to a self-test request) is the 6220's loopback. With the
//! transceiver powered, the slow-infrared (SIR) path on at 9,600 bit/s, the receiver hearing the phone's own light (the
//! controller's echo-suppression bit cleared) and a byte per receive word, it writes N words of `0x6969` to the ring
//! with a pause after each and wants more than N/2 receive interrupts. Then, with SIR off, it writes N words of
//! `0x9696` and wants none. It drives SIR, the ring and the echo, not the fast-infrared block.
//!
//! The light's path is the controller's (its echo in `ngfxe-ip-upp`'s ACCIF: the receiver hears the transmitter while
//! SIR is on, the ring is routed to infrared and the transceiver is powered). The model is the transceiver's power from
//! the SD level ([`Cim50m5a::powered`]), which the node hands the controller. It has no state: the controller saves
//! whether it is powered.

/// The transceiver: its SD line's polarity.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Cim50m5a {
    /// The SD level that shuts the transceiver down.
    pub sd_active_high: bool,
}

impl Cim50m5a {
    /// The transceiver whose SD line shuts it down at its high level, as the TIKU EDGE boards drive it \[C:fw\].
    pub const SD_HIGH: Cim50m5a = Cim50m5a { sd_active_high: true };

    /// Whether the transceiver is powered with its SD line at `sd`.
    #[must_use]
    pub const fn powered(&self, sd: bool) -> bool {
        sd != self.sd_active_high
    }
}
