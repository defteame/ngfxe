// SPDX-License-Identifier: MPL-2.0

//! The banks the MCU holds (the one fabric): a big bank `DSP_DMIfCtrlR2` gives to the MCU is its own memory, and its
//! loads and stores there are plain ones. The 1600's firmware keeps its heap in bank 7 (`0x000E0000`, 64 KiB), so a
//! menu's drawing reads and writes it every few instructions; the 1100's, the 2300's, the 3100's and the 8310's keep
//! data there too \[C:run\].
//!
//! The window ([`crate::lle::one_fabric::banks`]) stays the device it is in the view, for the banks the DSP holds, a
//! moved bank and BRAIN's DMA. What an access of the MCU's own bank through it does besides moving the bytes is kept
//! here: the view's counts, and the code dropped where the DSP or the ARM may execute what was written. It is no read
//! of a register, so the poll detector is not told of it on either path ([`Observer::held`]); and it moves no model, so
//! it ends no step's run (`docs/architecture/machine.md#the-fast-variants`).
//!
//! With a probe armed (`--mmio-hist` and the like) or the accesses traced (`--trace`) every access takes the window, so
//! the probe or the trace has it.

use ngfxe_emu_core::{MasterId, StoreId};

use super::*;

impl Fab {
    /// Where MCU address `pa` lives when it lies in a big bank the MCU holds: its store and offset there.
    #[inline]
    pub(crate) fn held_at(&self, pa: u32) -> Option<(StoreId, u32)> {
        let b = self.d.banks.as_deref()?;
        b.held(pa, &|k| self.d.dspmif.dsp_owns(u32::from(k)))
    }

    /// Whether `master`'s access at `pa` is the MCU's of a bank it holds.
    #[inline]
    pub(super) fn own_bank(&self, master: MasterId, pa: u32) -> bool {
        master == MasterId::MCU && self.held_at(pa).is_some()
    }

    /// Which banks the MCU may reach as plain memory now, as `DSP_DMIfCtrlR2`'s bank bits read (a set bit: the DSP's);
    /// `None` when none is: without the one fabric, with a probe armed or the accesses traced, or switched off
    /// ([`crate::node::UppNode::set_held_banks`]).
    #[inline]
    pub(crate) fn held_banks(&self) -> Option<u16> {
        let seen = self.obs.probe.get().is_some() || self.cx.fx.tracing();
        (self.held_plain && self.d.banks.is_some() && !seen).then(|| self.d.dspmif.banks())
    }

    /// The MCU's load of `w` at `pa` from a bank it holds, counted as the view counts it.
    #[inline(never)]
    pub(super) fn held_read(&mut self, pa: u32, w: Width) -> Option<u32> {
        self.held_banks()?;
        let n = u32::from(w.bytes());
        let (store, at) = self.held_at(pa & !(n - 1))?;
        let at = at as usize;
        let v = self
            .stores
            .bytes(store)
            .get(at..at + n as usize)?
            .iter()
            .fold(0u32, |v, &x| (v << 8) | u32::from(x));
        self.view.counters_mut().n_reads += 1;
        Some(v)
    }

    /// The MCU's store of `w` at `pa` into a bank it holds, counted as the view counts it, the code there dropped as
    /// for any other writer. `false`: no such bank, nothing done.
    #[inline(never)]
    pub(super) fn held_write(&mut self, pa: u32, w: Width, value: u32) -> bool {
        if self.held_banks().is_none() {
            return false;
        }
        let n = u32::from(w.bytes());
        let Some((store, off)) = self.held_at(pa & !(n - 1)) else {
            return false;
        };
        let at = off as usize;
        let Some(dst) = self.stores.bytes_mut(store).get_mut(at..at + n as usize) else {
            return false;
        };
        dst.copy_from_slice(&value.to_be_bytes()[4 - n as usize..]);
        self.view.counters_mut().n_writes += 1;
        self.stores.mark_dirty(store, off, n);
        self.route_code_writes();
        true
    }
}
