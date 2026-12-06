// SPDX-License-Identifier: MPL-2.0

//! The UEM's ports: what it calls in the models around it, and when (`docs/architecture/machine.md#ports`).
//!
//! The calling model's crate defines the port for what it needs, taken as a generic parameter at the call point
//! (monomorphic, `&mut`); the node adapts the concrete models with thin wrappers, and no model crate depends on
//! another. This crate's port is [`UemPorts`], the calls the UEM makes of its four peers:
//!
//! - the battery scenario ([`UemPorts::adc_input`], [`UemPorts::charge_note`]), which `ngfxe-part-power`'s
//!   `BatteryWire` and `Battery` serve call for call;
//! - the SIM UART's supply ([`UemPorts::sim_supply`]): SUGR and CBCRegR handed to the UPP's SIMIF (`ngfxe-ip-upp`). The
//!   card sees VCC through the SIMIF's contact port, never the UEM;
//! - the outputs ([`UemPorts::output`]), read through [`Uem::lights`], [`Uem::vibra`] and [`Uem::buzzer`];
//! - an observer of every CBUS access ([`UemPorts::observe`]; [`UemPorts::observe_second`] for a UEMEK's device 2).
//!
//! The other crates define the other direction by the same rule: the node implements the UIF's CBUS port with
//! [`Uem::cbus_read`] and [`Uem::cbus_write`], and LLE mode's TX window reports a burst with [`Uem::tx_burst`].
//!
//! | Call | Kind | Called |
//! |---|---|---|
//! | [`UemPorts::adc_input`] | query: may mutate its callee (the cell's lazy integration) | at a conversion, inside the CBCtrlR write's bracket |
//! | [`UemPorts::charge_note`] | signal, before the charge current changes | CharCtrlR/CharPWMR writes (bracket), power off, PURX release, the charger in or out |
//! | [`UemPorts::sim_supply`] | signal | SUGR/CBCRegR writes (bracket), power off (0, 0), PURX release |
//! | [`UemPorts::output`] | signal, after a write to an output register retired | after the bracket drained |
//! | [`UemPorts::observe`] | observer of every CBUS access | after the bracket, before `output` |
//! | [`UemPorts::observe_second`] | observer of every CBUS access to a UEMEK's device 2 | after the bracket, before `output` |
//!
//! A recorded port call keeps its order. A register handler reaches only the UEM and its
//! [`Effects`](ngfxe_emu_core::Effects), so it records a port call at its point, with the UEM state that call reads
//! taken there. The operation's entry point applies it right after the handler returns, still inside the same bracket,
//! before its drain. The result is the same as a direct call because in every UEM path nothing with an effect follows
//! a port call inside its handler (the SUGR and CBCRegR writes and the power-off latch push UEMINT's lower first, then
//! the supply call makes its posts; the CBCtrlR write writes the conversion's answer last), and no port reads UEM
//! state a later statement changes: each gets what it reads as arguments ([`ChargeSwitch`]). So the ring holds the
//! same items in the same order, SIMIF's KICK posts are deferred and counted inside the retirement's bracket, and the
//! battery integrates to the same instant under the same current. Operations outside a bracket (the runner's inputs,
//! the watchdog's event, the PURX release) apply their calls at their end, and no effect follows a port call there
//! either.

use ngfxe_emu_core::{AccessCtx, Ctx};

use crate::Uem;

/// What the charge switch is doing at one instant, and whether the phone draws current: what a battery model reads of
/// the UEM ([`Uem::charge_switch`]). Field for field the `ChargeSwitch` that `ngfxe-part-power`'s `BatteryWire` takes.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ChargeSwitch {
    /// The switch passes the charger's current at this instant.
    pub closed: bool,
    /// The fraction of the time it does, in 1/256.
    pub avg_q8: u32,
    /// The UEM is in `PWR_ON`: the phone draws its own current.
    pub powered_on: bool,
}

/// Everything the UEM calls of its peers, the generic its operations take. The node implements it over the four peers'
/// models; a test's recorder implements only the calls it watches. Every method defaults to nothing bound, and `()`
/// binds nothing.
pub trait UemPorts {
    /// The reading a conversion of `channel` takes, given the stored input (`stored`, ICHAR's switch-dependent value
    /// already applied). A live source such as the battery scenario may integrate itself to `cx.now` first. Runs inside
    /// the CBCtrlR write's bracket with a shared context: the callee may update its own state and nothing else. The
    /// default returns `stored`.
    fn adc_input(&mut self, cx: &Ctx, channel: u8, stored: u16, charge: ChargeSwitch) -> u16 {
        let _ = (cx, channel, charge);
        stored
    }

    /// The charge current is about to change; `charge` is the switch as it was until now. The default does nothing.
    fn charge_note(&mut self, cx: &Ctx, charge: ChargeSwitch) {
        let _ = (cx, charge);
    }

    /// SUGR (0x08: bit 3 = VSIM on) and CBCRegR (0x0B: bit 3 = 3 V) as the SIM UART's supply. Inside a CBUS
    /// retirement's bracket `cx.fx.in_callback()` holds and whatever the SIM UART posts must be deferred; outside one
    /// it may post directly. The default does nothing.
    fn sim_supply(&mut self, cx: &mut Ctx, sugr: u16, cbcreg: u16) {
        let _ = (cx, sugr, cbcreg);
    }

    /// A CBUS write to an output register (`OUTPUT_REGS`: the lights, the vibra, the buzzer) retired; `uem` holds the
    /// new contents. Called after the bracket drained. The default does nothing.
    fn output(&mut self, cx: &mut Ctx, uem: &Uem, reg: u8) {
        let _ = (cx, uem, reg);
    }

    /// Every CBUS access that reached the register file, after it completed; a read comes with the value it returned.
    /// An observer: it must not change the machine. The default does nothing.
    fn observe(&mut self, cx: &Ctx, origin: &AccessCtx, reg: u8, value: u32, write: bool) {
        let _ = (cx, origin, reg, value, write);
    }

    /// The same for an access to a UEMEK's second device, `name` its register's ([`crate::uemek::reg_name`]). The
    /// default does nothing.
    fn observe_second(
        &mut self,
        cx: &Ctx,
        origin: &AccessCtx,
        reg: u8,
        name: Option<&'static str>,
        value: u32,
        write: bool,
    ) {
        let _ = (cx, origin, reg, name, value, write);
    }
}

/// No peer bound: a conversion reads the stored input, and nothing else is called.
impl UemPorts for () {}

/// One port call a handler recorded.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum PortCall {
    /// [`UemPorts::charge_note`], with the switch as it was.
    Charge(ChargeSwitch),
    /// [`UemPorts::adc_input`]: a conversion of `channel` whose stored input is `stored`; the answer becomes the ADC
    /// result.
    Adc {
        /// The channel.
        channel: u8,
        /// The stored input.
        stored: u16,
        /// The switch at the conversion.
        charge: ChargeSwitch,
    },
    /// [`UemPorts::sim_supply`].
    Sim {
        /// SUGR.
        sugr: u16,
        /// CBCRegR.
        cbcreg: u16,
    },
}

/// The calls of one operation: at most two in any UEM path (a power-off's charge note and SIM supply), four held.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct PortQueue {
    calls: [Option<PortCall>; 4],
    len: u8,
    overflow: bool,
}

impl PortQueue {
    /// Records `call`; a fifth in one operation is dropped and flagged (a bug of this crate, reported as an
    /// invariant by the flush).
    pub(crate) fn push(&mut self, call: PortCall) {
        match self.calls.get_mut(usize::from(self.len)) {
            Some(slot) => {
                *slot = Some(call);
                self.len += 1;
            }
            None => self.overflow = true,
        }
    }

    /// Takes the recorded calls, oldest first, and whether any was dropped.
    pub(crate) fn take(&mut self) -> ([Option<PortCall>; 4], bool) {
        let out = (self.calls, self.overflow);
        *self = PortQueue::default();
        out
    }

    /// Whether nothing is recorded.
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0 && !self.overflow
    }
}
