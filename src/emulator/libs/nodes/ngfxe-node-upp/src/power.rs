// SPDX-License-Identifier: MPL-2.0

//! The machine's power. The UEM decides when the phone has power (PWR_OFF, the power-up sequence, PURX), the UPP when
//! it resets itself (CTSIARR). The node applies their effects in this order (`docs/architecture/machine.md#the-step`):
//!
//! | Event | Order |
//! |---|---|
//! | PURX released | volatile RAMs and MDI cursors zeroed, panel reset, then the UPP reset |
//! | UPP reset | blocks → NOR → DSP (silence, re-init) → poll detector → CPU at the entry |
//! | software reset (CTSIARR) | the UPP reset alone: RAM, the UEM and the panel keep going |
//! | power off | panel reset dark, camera unpowered, DSP silenced; the CPU keeps its state |
//!
//! State: the `power` section (version 2): whether the rails are up, and the power history.

use ngfxe_emu_state::{Skip, Visit, Visitor};

/// The `power` section's version.
pub(crate) const STATE_VERSION: u32 = 2;
/// The section's leaf: `power`, flat on a one-node board.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("power", STATE_VERSION);

/// The maximum volatile memories a power-up loses (PDRAM, SRAM, the DSP and MDI windows, the two discovery windows):
/// the length of [`crate::fabric::StoreIds::volatile`]. A board without external SRAM has one fewer populated memory,
/// while keeping the fixed store list used by existing snapshots.
pub(crate) const VOLATILE_RAMS: u32 = 6;
/// The populated volatile memories when the external SRAM chip select is open.
pub(crate) const VOLATILE_RAMS_WITHOUT_SRAM: u32 = VOLATILE_RAMS - 1;

/// The machine's power state (the `power` section).
#[derive(Clone, Debug)]
pub struct Power {
    /// The machine clock (a fact).
    pub machine_hz: u64,
    /// The entry point (a fact).
    pub entry: u32,
    /// The number of volatile memories (a fact).
    pub nram: u32,
    /// The rails are up and PURX released.
    pub on: bool,
    /// Power-ups.
    pub n_power_ups: u64,
    /// Power-offs.
    pub n_power_offs: u64,
    /// Software resets.
    pub n_sw_resets: u64,
    /// The tick of the last power-off.
    pub off_since: u64,
    /// Ticks spent off.
    pub off_ticks: u64,
}

impl Power {
    /// Power on, as a run starts.
    #[must_use]
    pub const fn new(machine_hz: u64, entry: u32) -> Power {
        Self::with_nram(machine_hz, entry, VOLATILE_RAMS)
    }

    /// Power on for a board whose external SRAM may be absent.
    #[must_use]
    pub const fn with_external_ram(machine_hz: u64, entry: u32, external_ram: bool) -> Power {
        Self::with_nram(
            machine_hz,
            entry,
            if external_ram {
                VOLATILE_RAMS
            } else {
                VOLATILE_RAMS_WITHOUT_SRAM
            },
        )
    }

    const fn with_nram(machine_hz: u64, entry: u32, nram: u32) -> Power {
        Power {
            machine_hz,
            entry,
            nram,
            on: true,
            n_power_ups: 0,
            n_power_offs: 0,
            n_sw_resets: 0,
            off_since: 0,
            off_ticks: 0,
        }
    }

    /// The end-of-run `power` line; `None` when nothing happened.
    #[must_use]
    pub fn summary(&self, now: u64, steps: u64) -> Option<alloc::string::String> {
        if self.n_power_offs == 0 && self.n_sw_resets == 0 {
            return None;
        }
        let off = self.off_ticks + if self.on { 0 } else { now.wrapping_sub(self.off_since) };
        Some(alloc::format!(
            "power     {} power-off(s), {} power-up(s), {} software reset(s); off for {} of {} steps",
            self.n_power_offs,
            self.n_power_ups,
            self.n_sw_resets,
            off,
            steps
        ))
    }
}

/// The `power` section (65 bytes).
impl Visit for Power {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for _ in 0..11 {
            v.skip(Skip::Wiring); // cpu, ctx, upp, nor, lcd, cam, dsp, mdi, poll, um, sleep
        }
        v.field("m->machine_hz");
        v.fact(self.machine_hz, "the machine clock");
        v.field("m->entry");
        v.fact(u64::from(self.entry), "the entry point");
        v.skip(Skip::Wiring); // the RAM regions: the space's
        v.field("m->nram");
        v.fact(u64::from(self.nram), "the number of volatile memories");
        v.field("m->on");
        v.bool(&mut self.on);
        v.field("m->n_power_ups");
        v.u64(&mut self.n_power_ups);
        v.field("m->n_power_offs");
        v.u64(&mut self.n_power_offs);
        v.field("m->n_sw_resets");
        v.u64(&mut self.n_sw_resets);
        v.field("m->off_since");
        v.u64(&mut self.off_since);
        v.field("m->off_ticks");
        v.u64(&mut self.off_ticks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_section_is_65_bytes() {
        let mut p = Power::new(26_000_000, 0x0100_0000);
        assert_eq!(ngfxe_emu_state::save(SECTION.name, &mut p).unwrap().len(), 65);
        assert!(p.summary(0, 0).is_none());

        assert_eq!(
            Power::with_external_ram(26_000_000, 0x0100_0000, true).nram,
            VOLATILE_RAMS
        );
        assert_eq!(
            Power::with_external_ram(26_000_000, 0x0100_0000, false).nram,
            VOLATILE_RAMS_WITHOUT_SRAM
        );
    }
}
