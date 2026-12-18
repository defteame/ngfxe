// SPDX-License-Identifier: MPL-2.0

//! The node's insides for tests, the lab and the bench: [`Insides`], the accessors on `Fab` and `Devs`, and a test's
//! declared lie about a block ([`Inject`]). Hidden from the crate's documentation.
//!
//! The fabric's and the models' fields stay private: callers use one accessor a part ([`Fab::devs`], [`Devs::uem`],
//! …), so the node can change its layout freely. Nothing here is in a run's path.

use alloc::boxed::Box;

use ngfxe_cpu_arm::Arm7tdmiBe32;
use ngfxe_cpu_arm::mgba::Arm7tdmi;
use ngfxe_desc::RheaMap;
use ngfxe_emu_bus::{Be32, DevId, Stores, View};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::{Access, Ctx, ViewId};
use ngfxe_emu_instruments::observer::Observer;
use ngfxe_emu_instruments::panic::Panic;
use ngfxe_emu_instruments::probe::Probes;
use ngfxe_ip_upp::brain::Brain;
use ngfxe_ip_upp::ctsi::Ctsi;
use ngfxe_ip_upp::dspmif::DspMif;
use ngfxe_ip_upp::ebusc::Ebusc;
use ngfxe_ip_upp::pll::Pll;
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_upp::resetpath::ResetPath;
use ngfxe_ip_upp::stwire::StWire;
use ngfxe_ip_upp::uif::Uif;
use ngfxe_ip_upp::uif::wave::UifWave;
use ngfxe_part_audio::{Audio, Mic};
use ngfxe_part_display::Lcd;
use ngfxe_part_mem::nor::NorAttach;
use ngfxe_pmic_uem::Uem;

use crate::bootrom::BootRom;
use crate::devs::Devs;
use crate::fabric::{Fab, StoreIds};
use crate::lle::LleDevs;
use crate::lle::one_fabric::banks::BankWindows;
use crate::node::UppNode;
use crate::outputs::Outputs;
use crate::scratch::Scratch;
use crate::slot::DspSlot;

// what `Fab::power` and `Fab::runner` give: their modules are private
pub use crate::power::Power;
pub use crate::runner::RunnerPart;

/// The node's insides.
pub trait Insides {
    /// The fabric (the models, the view, the context).
    fn fab(&self) -> &Fab;

    /// The fabric, mutably (between runs only).
    fn fab_mut(&mut self) -> &mut Fab;

    /// The CPU and the fabric together, between steps (a harness's `cpu.reset(fab, entry)`, a test's register pokes).
    fn cpu_and_fab(&mut self) -> (&mut Arm7tdmi<Arm7tdmiBe32, Fab>, &mut Fab);

    /// Attaches LLE mode's RHEA dual view alone (the build step `UppNode::attach_rhea`): the DSP's I/O view `io` from
    /// `map`; `extra` are the blocks only the DSP reaches.
    ///
    /// # Errors
    ///
    /// The facts, the MCU's map, a block or the I/O view refused; nothing is attached then.
    fn attach_rhea(
        &mut self,
        map: &RheaMap,
        io: ViewId,
        extra: &[(&'static str, u16, u32, DevId)],
    ) -> Result<View, NodeRefusal>;

    /// Attaches LLE mode's DSP I/O on the one fabric (the build step `UppNode::attach_dsp_io`): the RHEA dual view,
    /// its I/O view handed to the fabric; `extra` as in [`Insides::attach_rhea`].
    ///
    /// # Errors
    ///
    /// The node has no one fabric, the I/O view is attached already, or the RHEA bus refuses (nothing is attached
    /// then).
    fn attach_dsp_io(&mut self, extra: &[(&'static str, u16, u32, DevId)]) -> Result<(), NodeRefusal>;
}

impl Insides for UppNode {
    fn fab(&self) -> &Fab {
        &self.fab
    }

    fn fab_mut(&mut self) -> &mut Fab {
        &mut self.fab
    }

    fn cpu_and_fab(&mut self) -> (&mut Arm7tdmi<Arm7tdmiBe32, Fab>, &mut Fab) {
        (&mut self.cpu, &mut self.fab)
    }

    fn attach_rhea(
        &mut self,
        map: &RheaMap,
        io: ViewId,
        extra: &[(&'static str, u16, u32, DevId)],
    ) -> Result<View, NodeRefusal> {
        UppNode::attach_rhea(self, map, io, extra)
    }

    fn attach_dsp_io(&mut self, extra: &[(&'static str, u16, u32, DevId)]) -> Result<(), NodeRefusal> {
        UppNode::attach_dsp_io(self, extra)
    }
}

/// Accessors to the fabric's parts.
#[doc(hidden)]
impl Fab {
    /// The models.
    #[must_use]
    pub fn devs(&self) -> &Devs {
        &self.d
    }

    /// The models, mutably.
    pub fn devs_mut(&mut self) -> &mut Devs {
        &mut self.d
    }

    /// The machine context (its step count and time, its effects).
    #[must_use]
    pub fn ctx(&self) -> &Ctx {
        &self.cx
    }

    /// The machine context, mutably.
    pub fn ctx_mut(&mut self) -> &mut Ctx {
        &mut self.cx
    }

    /// The models and the machine context together, mutably.
    pub fn devs_and_ctx_mut(&mut self) -> (&mut Devs, &mut Ctx) {
        (&mut self.d, &mut self.cx)
    }

    /// The MCU's view.
    #[must_use]
    pub fn view(&self) -> &View<Be32> {
        &self.view
    }

    /// The MCU's view, mutably (a test re-points a region).
    pub fn view_mut(&mut self) -> &mut View<Be32> {
        &mut self.view
    }

    /// The stores.
    #[must_use]
    pub fn stores(&self) -> &Stores {
        &self.stores
    }

    /// The stores, mutably.
    pub fn stores_mut(&mut self) -> &mut Stores {
        &mut self.stores
    }

    /// The stores by role.
    #[must_use]
    pub fn ids(&self) -> StoreIds {
        self.ids
    }

    /// The PDRAM's base (where the vectors are laid).
    #[must_use]
    pub fn pdram_base(&self) -> u32 {
        self.pdram_base
    }

    /// Device phases that did work (the deterministic proxy; not state).
    #[must_use]
    pub fn device_phases(&self) -> u64 {
        self.device_phases
    }

    /// The machine's power (the `power` section).
    #[must_use]
    pub fn power(&self) -> &Power {
        &self.power
    }

    /// The machine's power, mutably.
    pub fn power_mut(&mut self) -> &mut Power {
        &mut self.power
    }

    /// The panic interception at the landmarks (the `panic` section).
    #[must_use]
    pub fn panic(&self) -> &Panic {
        &self.panic
    }

    /// The boot ROM.
    #[must_use]
    pub fn rom(&self) -> &BootRom {
        &self.rom
    }

    /// The node's part of the `runner` section.
    #[must_use]
    pub fn runner(&self) -> &RunnerPart {
        &self.run
    }

    /// BRAIN.
    #[must_use]
    pub fn brain(&self) -> &Brain {
        &self.brain
    }

    /// The bus observer (the poll detector, the probes).
    #[must_use]
    pub fn observer(&self) -> &Observer<Probes> {
        &self.obs
    }

    /// Tells the outputs what the UEM drives now (`Outputs::on_uem`), after a test set its registers by hand. A run
    /// gets this from the register write itself.
    pub fn uem_output(&mut self) {
        let d = &mut *self.d;
        d.outputs
            .on_uem(&d.uem, self.cx.now, self.cx.steps, Some(&mut *d.audio), &mut self.cx.fx);
    }
}

/// Accessors to the models.
#[doc(hidden)]
impl Devs {
    /// The interrupt controller and system timer.
    #[must_use]
    pub fn ctsi(&self) -> &Ctsi {
        &self.ctsi
    }

    /// The interrupt controller, mutably.
    pub fn ctsi_mut(&mut self) -> &mut Ctsi {
        &mut self.ctsi
    }

    /// DSPPLL, MCUPLL, ACCPLL.
    #[must_use]
    pub fn pll(&self) -> &[Pll; 3] {
        &self.pll
    }

    /// UIF with its CBUS master.
    #[must_use]
    pub fn uif(&self) -> &Uif {
        &self.uif
    }

    /// The GenIO banks.
    #[must_use]
    pub fn pup(&self) -> &Pup {
        &self.pup
    }

    /// The self-test wiring (with TESTIF), when the board's wiring is given.
    #[must_use]
    pub fn stwire(&self) -> Option<&StWire> {
        self.stwire.as_ref()
    }

    /// STI and the CTSIARR decode.
    #[must_use]
    pub fn resetpath(&self) -> &ResetPath {
        &self.resetpath
    }

    /// STI and the CTSIARR decode, mutably.
    pub fn resetpath_mut(&mut self) -> &mut ResetPath {
        &mut self.resetpath
    }

    /// The external bus controller.
    #[must_use]
    pub fn ebusc(&self) -> &Ebusc {
        &self.ebusc
    }

    /// The MCU's side of the DSP.
    #[must_use]
    pub fn dspmif(&self) -> &DspMif {
        &self.dspmif
    }

    /// The MCU's side of the DSP, mutably.
    pub fn dspmif_mut(&mut self) -> &mut DspMif {
        &mut self.dspmif
    }

    /// The unmodelled blocks, in the block table's order.
    #[must_use]
    pub fn scratch(&self) -> &[Scratch] {
        &self.scratch
    }

    /// The NOR die and its two windows.
    #[must_use]
    pub fn nor(&self) -> &NorAttach {
        &self.nor
    }

    /// The NOR die and its windows, mutably.
    pub fn nor_mut(&mut self) -> &mut NorAttach {
        &mut self.nor
    }

    /// The companion.
    #[must_use]
    pub fn uem(&self) -> &Uem {
        &self.uem
    }

    /// The companion, mutably.
    pub fn uem_mut(&mut self) -> &mut Uem {
        &mut self.uem
    }

    /// The panel on the 9-bit link, when fitted.
    #[must_use]
    pub fn lcd(&self) -> Option<&Lcd> {
        self.lcd.as_ref()
    }

    /// What sits behind the MDI: the DSP slot.
    #[must_use]
    pub fn dsp(&self) -> &DspSlot {
        &self.dsp
    }

    /// The DSP slot, mutably.
    pub fn dsp_mut(&mut self) -> &mut DspSlot {
        &mut self.dsp
    }

    /// The mixer.
    #[must_use]
    pub fn audio(&self) -> &Audio {
        &self.audio
    }

    /// The outputs binding.
    #[must_use]
    pub fn outputs(&self) -> &Outputs {
        &self.outputs
    }

    /// The microphone.
    #[must_use]
    pub fn mic(&self) -> &Mic {
        &self.mic
    }

    /// Sets or clears (`None`) a test's [`Inject`].
    pub fn set_inject(&mut self, lie: Option<Box<dyn Inject + Send>>) {
        self.inject = lie;
    }

    /// The one fabric's MCU windows onto the shared banks; `None` on the `MemoryMap::Hle` map.
    #[must_use]
    pub fn banks(&self) -> Option<&BankWindows> {
        self.banks.as_deref()
    }

    /// LLE mode's own blocks and the MDI's interrupt logic; `None` outside LLE mode.
    #[must_use]
    pub fn lle(&self) -> Option<&LleDevs> {
        self.lle.as_deref()
    }

    /// LLE mode's own blocks, mutably.
    pub fn lle_mut(&mut self) -> Option<&mut LleDevs> {
        self.lle.as_deref_mut()
    }

    /// The codec interface fed by the MCU; `None` on a die whose main processor sends no sound.
    #[must_use]
    pub fn wave(&self) -> Option<&UifWave> {
        self.wave.as_deref()
    }
}

/// A declared lie about a block, for the boot checkpoints' fault-injection tests (`tests/tests/assembled_firmware.rs`).
/// When set, the device dispatch passes every access of every master through it, after the device answers a read and
/// before a write reaches it. Unset, it costs a null check per device access. Not state.
pub trait Inject: Send {
    /// After device `dev` answered the read `a` with `value`: the value the bus returns.
    fn read(&mut self, dev: DevId, a: &Access, value: u32) -> u32 {
        let _ = (dev, a);
        value
    }
    /// Before the write `a` of `value` reaches device `dev`: whether it does.
    fn write(&mut self, dev: DevId, a: &Access, value: u32) -> bool {
        let _ = (dev, a, value);
        true
    }
}
