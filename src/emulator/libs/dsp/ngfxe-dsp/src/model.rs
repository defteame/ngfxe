// SPDX-License-Identifier: MPL-2.0

//! The mailbox model's contract: a timed model behind the MDI (nothing, [`NullDsp`](crate::NullDsp); the HLE,
//! `ngfxe-dsp-hle-mdi`'s `HleDsp`; a recorded transcript, [`ReplayDsp`](crate::ReplayDsp)) and its private state. The
//! DSP's own code (LLE) is no such model: it runs on the node's Lead3 agent (`ngfxe-subsys-lead3`) and the MCU meets it
//! through the hardware. The Body devices (CTSI, DSPMIF, UIF …) are the node's; a model reaches them only through
//! [`DspPorts`].
//!
//! **Where it runs** (`docs/architecture/machine.md#timed-models-and-events`): in the UPP node's device phase, after
//! the SoC blocks' ticks and before the scheduler's due events; its due time joins the quiet window's minimum. Under
//! `Shadow` the LLE drives and the HLE predicts beside it, fed from the tap.
//!
//! **The hooks, at their call points** (`docs/architecture/machine.md#ports`):
//!
//! | Method | When |
//! |---|---|
//! | [`MailboxModel::dspmif_write`] | via DSPMIF's `on_write`: inside the MCU's DSPMIF register write, before its drain |
//! | [`MailboxModel::regevent`] | via CTSI's `on_regevent`: the CTSI's tick, at each SCC arrival at RET |
//! | [`MailboxModel::tick`] | the device phase |
//! | [`MailboxModel::tick_due`] | the quiet window's minimum |
//! | [`MailboxModel::silence`] | power off |
//! | [`MailboxModel::reset`] | the UPP's reset, power-on and software |

use ngfxe_emu_core::{DspImpl, Leaf};
use ngfxe_emu_state::Visitor;

use crate::mdi::MdiPort;
use crate::ports::{DspPorts, Wiring};

/// A timed model behind the MDI, generic over the node's [`Wiring`]; a node holds its choice in an enum of the
/// implementations it offers (one `match` per call).
pub trait MailboxModel {
    /// Which implementation it is.
    fn kind(&self) -> DspImpl;

    /// A DSPMIF register write at byte offset `off`, at `now`, inside the MCU's access and before its drain. The HLE
    /// reaches the mixer and the network clock from here (a back door). True when the model took it.
    fn dspmif_write<W: Wiring + ?Sized>(&mut self, off: u32, value: u32, now: u64, p: &mut DspPorts<'_, W>) -> bool;

    /// The CTSI's sleep counter reached RET `ret` (a registered event arrived). Only latches.
    fn regevent(&mut self, ret: u32);

    /// Power off at `now`: what the DSP was playing falls silent.
    fn silence<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>);

    /// The UPP's reset reaches the DSP at `now`: it falls silent and starts afresh, keeping its wiring.
    fn reset<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>);

    /// Brings the model to `now` in the device phase.
    fn tick<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>);

    /// The earliest `now` at which [`MailboxModel::tick`] may change anything: 0 while the mailbox gives it work at
    /// once, `u64::MAX` for never. Side-effect free; reads the mailbox and the system-select latch.
    fn tick_due<M: MdiPort + ?Sized>(&self, mdi: &M, sys_select: Option<u16>) -> u64;

    /// Its snapshot section's leaf, if it saves one (the HLE's: `hle`); the node composes the section's name from it,
    /// under the DSP's agent.
    fn section(&self) -> Option<Leaf>;

    /// Its state, both directions.
    fn visit(&mut self, v: &mut dyn Visitor);
}
