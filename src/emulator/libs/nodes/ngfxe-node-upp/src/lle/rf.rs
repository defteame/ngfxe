// SPDX-License-Identifier: MPL-2.0

//! LLE mode's RF front end, wire by wire.
//!
//! | Wire | From | To | Evidence |
//! |---|---|---|---|
//! | the RF bus (`RFBUSCLK`/`RFBUSDA`/`RFBUSEN1X`) | SCU (`ngfxe_ip_upp::scu::RfBusTarget`) | the board's RF die (`ngfxe_part_rf::RfDie`: the model its part names), if fitted | \[R\]; the frames the builds send, measured |
//! | the RF bus's scheduled frame | SCU at the CTSI's `SCSBFTCR` match (`ngfxe_ip_upp::scu::Scu::scheduled`) | the board's RF die, if its model takes scheduled frames (`ngfxe_part_rf::RfDie::takes_scheduled`); the HAGAR by its own path (`ngfxe_ip_upp::scu::Scu::scheduled_write`) | the queue and its handler \[C:fw: RH-19 06.31\]; the send at the match \[D\]; the HAGAR's \[C:run on NHM-7\]; a Helgo takes none \[S\]: the known limitation below |
//! | a whole word, at once, at the match or from a radio program | SCU and the MFI's FSMs (`ngfxe_ip_upp::scu::RfBusTarget::word`) | a die that takes whole words (`ngfxe_part_rf::RfDie::takes_words`: RH-64's Hugin+) | \[C:fw: RH-64 7.02\] |
//! | the RF die's reset | GenIO 6 (the board's `UppPoint::RfBus`); none on a board whose die has no reset line (`UppPoint::RfBusNoReset`) | the die's reset input, active high | \[R\]; the MCU's boot pulses the line \[C\] |
//! | DBUS (`DBUSCLK`/`DBUSDA`/`DBUSEN1X`) | MFI's SIO-A (`ngfxe_ip_upp::mfi::DbusTarget`) | the UEM's DBUS target (`ngfxe_pmic_uem::dbus`) | \[R\]; the frames, measured |
//! | the TX window | the CTSI's timing engine (`CTSITTR` on, `CTSITSTR` off: `ngfxe_ip_upp::ctsi::tdma::LINE_TX`) | the UEM's burst sample (`Uem::tx_burst`) | the sample is "synchronised to the transmitter" (ADCSDR's delay from a burst's start) \[C/D\]; the pin is \[U\], so the window's opening is chosen \[S\] |
//!
//! The TX window \[S\]: the TX line's rise starts a burst, reported to the UEM at that machine tick to arm its ADCSDR
//! sample. The line's level decides, not `CTSITTR`'s match count, so a compare pair matching at one edge opens no
//! window: 06.34's disarmed compares (`0xFFFF`) match nine times before its first RX window, the frame counter past its
//! limit (`ngfxe_ip_upp::ctsi::tdma` \[S\]) \[C\]. The six builds open no TX window in measured runs (`CTSITTR` written
//! only disarmed) \[C\]; the node's test drives the line.
//!
//! The scheduled frame (`crate::lle::LleDevs::scheduled_frame`): the node sends it in the step of the CTSI's match, the
//! receive path heard up to it first, only to a die whose model takes it. The Helgo builds queue their synthesiser words
//! the same way, but the Helgo's model tunes by rules that stand in for those frames (`ngfxe_part_rf::RfDie::rx_tuned`
//! and `tx_tuned`), and sending them to it stops a 6220 registering \[C:run: RH-20 06.34, 250 M steps\]: its row
//! below (`DEBT`). The NHM-7's HAGAR takes its frames by a path of its own: once after each CTSI tick or access whose
//! serial compare count moved (`crate::lle::LleDevs::scheduled_rf_write`).
//!
//! State, in LLE-mode sections: the die's model's (`rf.helgo`, `rf.hagar`, `rf.mjoelner` or `rf.hugin`, when a die is
//! fitted), `upp.uem.dbus` and `upp.rf.net` ([`RfNet`]).

use alloc::boxed::Box;
use core::fmt;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::Visit;
use ngfxe_ip_upp::{mfi, scu};
use ngfxe_part_rf::RfDie;
use ngfxe_pmic_uem::dbus::Dbus;

/// The RF front end's known-limitations row: a Helgo takes no scheduled frame.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the Helgo's tune rules stand in for the SCU's scheduled frames, which go only to a die whose model takes them
    Fidelity {
        device: "helgo-scheduled",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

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
    /// The board's RF die on the SCU's bus, as its model; `None` if none is fitted. Boxed, since the node builds its
    /// LLE blocks on the stack (`clippy::large_stack_frames`).
    pub die: Option<Box<RfDie>>,
    /// The die's reset: its GenIO line and whether high resets it (the board's `UppPoint::RfBus`); `None` without one.
    pub reset: Option<(u32, bool)>,
    /// The UEM's DBUS target behind MFI's SIO-A.
    pub dbus: Dbus,
    /// The wires' state.
    pub net: RfNet,
}

impl LleRf {
    /// The front end for a board whose RF die is `die`, with its reset line `reset`.
    #[must_use]
    pub fn new(die: Option<RfDie>, reset: Option<(u32, bool)>) -> LleRf {
        LleRf {
            die: die.map(Box::new),
            reset,
            dbus: Dbus::new(),
            net: RfNet::default(),
        }
    }

    /// The SCU's port to the die (unanswered without one).
    pub(crate) fn rf_port(&mut self) -> RfPort<'_> {
        RfPort(self.die.as_deref_mut())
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
        if let (Some((line, high)), Some(d)) = (self.reset, self.die.as_deref_mut())
            && line == pin
        {
            d.set_reset(level == high);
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
        match &self.die {
            Some(d) => d.report(f)?,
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
pub(crate) struct RfPort<'a>(Option<&'a mut RfDie>);

impl scu::RfBusTarget for RfPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.as_deref_mut().and_then(|d| d.transfer(addr, bits, data))
    }

    fn takes_words(&self) -> bool {
        self.0.as_deref().is_some_and(RfDie::takes_words)
    }

    fn word(&mut self, word: u32) {
        if let Some(d) = self.0.as_deref_mut() {
            d.word(word);
        }
    }
}

/// MFI's DBUS port: the UEM's DBUS target.
pub(crate) struct DbusPort<'a>(&'a mut Dbus);

impl mfi::DbusTarget for DbusPort<'_> {
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32> {
        self.0.transfer(addr, bits, data)
    }
}
