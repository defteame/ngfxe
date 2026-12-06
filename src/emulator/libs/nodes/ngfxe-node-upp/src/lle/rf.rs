// SPDX-License-Identifier: MPL-2.0

//! LLE mode's RF front end, wire by wire.
//!
//! | Wire | From | To | Evidence |
//! |---|---|---|---|
//! | the RF bus (`RFBUSCLK`/`RFBUSDA`/`RFBUSEN1X`) | SCU (`ngfxe_ip_upp::scu::RfBusTarget`) | the board's RF die (`ngfxe_part_rf::Helgo`), if fitted | \[R\]; the frames the six builds send, measured |
//! | the RF die's reset | GenIO 6 (the board's `UppPoint::RfBus`) | the die's reset input, active high | \[R\]; the MCU's boot pulses the line \[C\] |
//! | DBUS (`DBUSCLK`/`DBUSDA`/`DBUSEN1X`) | MFI's SIO-A (`ngfxe_ip_upp::mfi::DbusTarget`) | the UEM's DBUS target (`ngfxe_pmic_uem::dbus`) | \[R\]; the frames, measured |
//! | the TX window | the CTSI's timing engine (`CTSITTR` on, `CTSITSTR` off: `ngfxe_ip_upp::ctsi::tdma::LINE_TX`) | the UEM's burst sample (`Uem::tx_burst`) | the sample is "synchronised to the transmitter" (ADCSDR's delay from a burst's start) \[C/D\]; the pin is \[U\], so the window's opening is chosen \[S\] |
//!
//! The TX window \[S\]: the TX line's rise starts a burst, reported to the UEM at that machine tick to arm its ADCSDR
//! sample. The line's level decides, not `CTSITTR`'s match count, so a compare pair matching at one edge opens no
//! window: 06.34's disarmed compares (`0xFFFF`) match nine times before its first RX window, the frame counter past its
//! limit (`ngfxe_ip_upp::ctsi::tdma` \[S\]) \[C\]. The six builds open no TX window in measured runs (`CTSITTR` written
//! only disarmed) \[C\]; the node's test drives the line.
//!
//! State, in LLE-mode sections: `rf.helgo` (when a die is fitted), `upp.uem.dbus` and `upp.rf.net` ([`RfNet`]).

use core::fmt;

use ngfxe_emu_state::Visit;
use ngfxe_ip_upp::{mfi, scu};
use ngfxe_part_rf::Helgo;
use ngfxe_pmic_uem::dbus::Dbus;

/// The wires' section leaf (LLE mode only; `upp.rf.net` on a one-node board).
pub const NET_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rf", "net", NET_STATE_VERSION);
/// Its version.
pub const NET_STATE_VERSION: u32 = 1;

/// The wires' state.
#[derive(Visit, Clone, Debug, PartialEq, Eq, Default)]
pub struct RfNet {
    /// The TX line's level at the last device phase.
    #[state]
    pub tx_on: bool,
    /// Bursts reported to the UEM.
    #[state]
    pub n_tx_bursts: u64,
}

/// LLE mode's RF front end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LleRf {
    /// The board's RF die on the SCU's bus; `None` if none is fitted.
    pub helgo: Option<Helgo>,
    /// The die's reset: its GenIO line and whether high resets it (the board's `UppPoint::RfBus`).
    pub reset: Option<(u32, bool)>,
    /// The UEM's DBUS target behind MFI's SIO-A.
    pub dbus: Dbus,
    /// The wires' state.
    pub net: RfNet,
}

impl LleRf {
    /// The front end for a board whose RF die is `helgo`, with its reset line `reset`.
    #[must_use]
    pub fn new(helgo: Option<Helgo>, reset: Option<(u32, bool)>) -> LleRf {
        LleRf {
            helgo,
            reset,
            dbus: Dbus::new(),
            net: RfNet::default(),
        }
    }

    /// The SCU's port to the die (unanswered without one).
    pub(crate) fn rf_port(&mut self) -> RfPort<'_> {
        RfPort(self.helgo.as_mut())
    }

    /// MFI's SIO-A port to the DBUS target.
    pub(crate) fn dbus_port(&mut self) -> DbusPort<'_> {
        DbusPort(&mut self.dbus)
    }

    /// Resamples the die's reset line from `pup` after a UPP reset, which PUP's observer does not hear.
    pub(crate) fn resample(&mut self, pup: &ngfxe_ip_upp::pup::Pup) {
        if let Some((line, _)) = self.reset {
            self.genio(line, pup.out(line));
        }
    }

    /// The die's reset line at `level` when `pin` is it (the PUP's GenIO observer).
    pub(crate) fn genio(&mut self, pin: u32, level: bool) {
        if let (Some((line, high)), Some(h)) = (self.reset, self.helgo.as_mut())
            && line == pin
        {
            h.set_reset(level == high);
        }
    }

    /// The device phase after the CTSI's tick: the TX line at `on`; a rise reports a burst at `now` to the UEM.
    pub(crate) fn tx(&mut self, on: bool, now: u64, uem: &mut ngfxe_pmic_uem::Uem) {
        if on && !self.net.tx_on {
            self.net.n_tx_bursts = self.net.n_tx_bursts.wrapping_add(1);
            uem.tx_burst(now);
        }
        self.net.tx_on = on;
    }

    /// The die's, the DBUS target's and the wires' report lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl fmt::Write) -> fmt::Result {
        match &self.helgo {
            Some(h) => h.report(f)?,
            None => writeln!(f, "rf.helgo  no RF die fitted: the SCU's transfers go unanswered")?,
        }
        self.dbus.report(f)?;
        writeln!(
            f,
            "upp.rf    {} TX burst(s) reported to the UEM (the CTSI's TX window)",
            self.net.n_tx_bursts
        )
    }
}

/// The SCU's RF-bus port: the die, or nothing.
pub(crate) struct RfPort<'a>(Option<&'a mut Helgo>);

impl scu::RfBusTarget for RfPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.as_deref_mut().and_then(|h| h.transfer(addr, bits, data))
    }
}

/// MFI's DBUS port: the UEM's DBUS target.
pub(crate) struct DbusPort<'a>(&'a mut Dbus);

impl mfi::DbusTarget for DbusPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.transfer(addr, bits, data)
    }
}
