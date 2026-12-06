// SPDX-License-Identifier: MPL-2.0

//! Which implementation runs one DSP slot (`docs/architecture/processors-and-dsp.md#the-dsp-slot`). Framework
//! vocabulary, so the descriptors can state a slot's default (`ngfxe-desc`'s `DspDefaults`: the pairing's rule, a
//! build's override) and the DSP boundary can say what sits in a slot (`ngfxe-dsp` re-exports it). `DspChoice`
//! (`ngfxe-emu-proto`) spells it on the wire and the command line.
//!
//! A slot is named by its path, `<node id>.<agent>` (`upp.dsp`, `tiku.cdsp`, `tiku.adsp`, `cmt.dsp`, `ape.dsp`); the
//! implementation is never a machine "mode".

/// Which implementation runs one DSP slot.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum DspImpl {
    /// Nothing behind the interface: the core held in reset, the megacell's peripherals and memories live. The rings
    /// are never serviced; where the MCU gives up is the measurement.
    Null,
    /// A model of the DSP's firmware at its interface (the UPP line's: `ngfxe-dsp-hle-mdi`): an optional accelerator,
    /// for the programs it knows.
    Hle,
    /// A recorded transcript driven into the interface: bring-up and regression.
    Replay,
    /// The DSP's own code on the emulated core: the truth, and the default of every build nobody verified.
    Lle,
    /// The LLE driving, the HLE predicting from the tap, a comparator between them (`ngfxe-dsp`'s `shadow`). An
    /// instrument, never a default.
    Shadow,
}

impl DspImpl {
    /// Every implementation, in the order the command line's refusal lists them (`DspChoice::NAMES`; a session test
    /// keeps the two equal).
    pub const ALL: [DspImpl; 5] = [
        DspImpl::Hle,
        DspImpl::Null,
        DspImpl::Replay,
        DspImpl::Lle,
        DspImpl::Shadow,
    ];

    /// The implementation `--dsp NAME` names, as [`DspImpl::name`] spells it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<DspImpl> {
        DspImpl::ALL.into_iter().find(|d| d.name() == name)
    }

    /// Its name, as the command line and a report spell it (`--dsp NAME`; `DspChoice`'s names).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            DspImpl::Null => "null",
            DspImpl::Hle => "hle",
            DspImpl::Replay => "replay",
            DspImpl::Lle => "lle",
            DspImpl::Shadow => "shadow",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DspImpl;

    #[test]
    fn the_names_are_the_command_line_s() {
        assert_eq!(
            DspImpl::ALL.map(DspImpl::name),
            ["hle", "null", "replay", "lle", "shadow"]
        );
        for d in DspImpl::ALL {
            assert_eq!(DspImpl::from_name(d.name()), Some(d));
        }
        assert_eq!(DspImpl::from_name("replay:x"), None);
    }
}
