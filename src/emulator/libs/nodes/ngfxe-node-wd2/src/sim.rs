// SPDX-License-Identifier: MPL-2.0

//! The SIM card in the holder (`--sim`) and SIMIF, the 2G body's SIM UART, which talks to it: the CTSI gives the
//! UART's clock (its SIM clock divider and `CTSIMCUCC1` bit 9), the power chip its supply (`SUGR`, `CBCRegR`), as on
//! the UPP and TIKU nodes.

use ngfxe_emu_core::{Ctx, Effects};
use ngfxe_ip_upp::ctsi::CC1_SIM_CLOCK;
use ngfxe_ip_upp::simif::{SimContacts, Simif, SimifCx};
use ngfxe_part_sim::{MiniSim, SimCard};
use ngfxe_pmic_uem::UemPorts;

/// The SIM card in the holder.
pub type Card = SimCard<MiniSim>;

/// The card's contacts, one call each.
struct Contacts<'a>(&'a mut Card);

impl SimContacts for Contacts<'_> {
    fn power(&mut self, on: bool) {
        self.0.power(on);
    }
    fn rx(&mut self, b: u8) {
        self.0.rx(b);
    }
    fn out_pending(&self) -> u32 {
        self.0.out_pending()
    }
    fn out_pop(&mut self) -> u8 {
        self.0.out_pop()
    }
}

/// SIMIF and the card behind it, as their other models reach them: the CTSI for the clock, the power chip for the
/// supply ([`UemPorts`]).
pub struct SimSide<'a> {
    /// The SIM UART.
    pub simif: &'a mut Simif,
    /// The card, where the run fits one.
    pub card: Option<&'a mut Card>,
}

impl SimSide<'_> {
    /// The SIM UART's clock, and the card's: the CTSI's `SFS` and `CTSIMCUCC1` bit 9, inside the write's bracket.
    pub fn clock(&mut self, fx: &mut Effects, now: u64, sfs: u16, cc1: u16) {
        let mut cx = SimifCx { fx, sched: None, now };
        let mut card = self.card.as_deref_mut().map(Contacts);
        self.simif.clock(&mut cx, sfs, cc1 & CC1_SIM_CLOCK != 0, card.as_mut());
    }

    /// One of the SIM UART's due events, of kind `kind`.
    pub fn event(&mut self, cx: &mut Ctx, kind: u16) {
        let mut card = self.card.as_deref_mut().map(Contacts);
        self.simif.event(cx, kind, card.as_mut());
    }
}

impl UemPorts for SimSide<'_> {
    fn sim_supply(&mut self, cx: &mut Ctx, sugr: u16, cbcreg: u16) {
        let mut card = self.card.as_deref_mut().map(Contacts);
        self.simif.supply(cx, sugr, cbcreg, card.as_mut());
    }
}
