// SPDX-License-Identifier: MPL-2.0

//! The backends: which register model serves a companion part.
//!
//! A backend models the register map and the behaviour the firmware drives. The power-mode count is part of the
//! identity, not a parameter: UEM, UEMK, UEMEK and UEME have seven modes, UEMCLite five that are not a subset of the
//! seven \[C\].
//!
//! * [`Backend::UemkEdge`]: the UEMK_EDGE register model, 32 CBUS registers behind device 1, seven power modes, a
//!   backup cell, the 10-bit ADC over 14 multiplexer slots. It serves both UEMK parts, UEMK_EDGE (Nokia code 4370959)
//!   and UEMK 4.4 "W-DOG ENA" (4370825): the build that drives the second addresses it through a 37-entry descriptor
//!   table byte-identical to the first's, and passes every UEM power-up test against this model \[C\].
//! * [`Backend::Uemek`]: the UEM's register file at CBUS device 1, addressed by the 66-row descriptor table of the
//!   6220's late builds (one digest in every image read \[C:fw\]), and eighteen more registers at CBUS device 2
//!   ([`crate::uemek`]). Its A/D has fifteen multiplexer slots with an auxiliary input behind slot 8, its light
//!   register is one 8-bit level with a third light output (CALLED2), and `VersionR` answers a version the firmware
//!   accepts ([`Backend::version_r`]). It also serves the 6230's UEME v2.0: 05.50 addresses its power chip through a
//!   66-row table byte for byte the 6220's 06.34's \[C:fw\].
//!
//! * [`Backend::Uem44`]: the early UEM has the UEMK register map. Its keypad light uses a direct four-bit level
//!   in DriverPWMR \[D: the firmware's writes and level conversion\].
//! * [`Backend::UemcLite`]: the low-cost UEM. It has five power modes ([`UEMCLITE_MODE_NAMES`]) and no
//!   backup-battery input: its clock runs as long as the phone's battery is in \[C: the manuals\]. Its register file is
//!   the UEMK's with a few differences \[C:fw: the Nokia 1600's 7.02 names the register, the width and the bits of each
//!   field in one word\]: `DriverR` is never used, so the screen light's level alone switches it, a bit of `BuzzFreqR`
//!   switches the buzzer, and there is no separate key light; the charge PWM is always the slow one; the read side of
//!   0x19 holds a burst's sample and the write side of 0x1C is a further control register (`crate::regs`).

use ngfxe_emu_bus::RegTable;

use crate::Uem;

/// The power modes' names of the seven-mode family, as RH-20's sysmod p.9 and RH-51 p.12-13 print them \[C\].
const UEM_MODE_NAMES: [&str; 7] = [
    "NO_SUPPLY",
    "BACK_UP",
    "PWR_OFF",
    "RESET",
    "PWR_ON",
    "SLEEP",
    "PROTECTION",
];

/// UEMCLite's power modes as its manuals list them (RM-74 p.166-167, RH-64 p.8-9 \[C\]). The model keeps the family's
/// states inside ([`crate::mode`]); [`Backend::state_name`] says which of these a state is.
pub const UEMCLITE_MODE_NAMES: [&str; 5] = ["NO_SUPPLY", "ACTING_DEAD", "ACTIVE", "SLEEP", "CHARGING"];

/// A register model, chosen by the register map a part presents.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Backend {
    /// UEMK_EDGE: 32 CBUS registers, 7 power modes, a backup cell.
    UemkEdge,
    /// UEMEK: the UEM's 32 registers at CBUS device 1 and 18 more at device 2, 7 power modes, a backup cell.
    Uemek,
    /// UEM v4.4: the early light driver's encoding over the UEMK-compatible register file.
    Uem44,
    /// UEMCLite: the UEMK's registers with a few of its own, 5 power modes, no backup cell.
    UemcLite,
}

impl Backend {
    /// Every register model this crate holds.
    pub const ALL: [Backend; 4] = [Backend::UemkEdge, Backend::Uemek, Backend::Uem44, Backend::UemcLite];

    /// The key a catalogue part names the model by (`CompanionPart.model`, `ngfxe-parts`).
    #[must_use]
    pub const fn model_key(self) -> &'static str {
        match self {
            Backend::UemkEdge => "uemk-edge",
            Backend::Uemek => "uemek",
            Backend::Uem44 => "uem-4.4",
            Backend::UemcLite => "uemclite",
        }
    }

    /// The model's name, which is also the device name every register diagnostic carries.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Backend::UemkEdge => "UEMK_EDGE",
            Backend::Uemek => "UEMEK",
            Backend::Uem44 => "UEM 4.4",
            Backend::UemcLite => "UEMCLite",
        }
    }

    /// The CBUS device of the part's second register file ([`crate::uemek::SECOND_DEVICE`] on the UEMEK), `None` for a
    /// part with one. The first is [`crate::CBUS_DEVICE`] on every backend.
    #[must_use]
    pub const fn second_device(self) -> Option<u8> {
        match self {
            Backend::UemkEdge | Backend::Uem44 | Backend::UemcLite => None,
            Backend::Uemek => Some(crate::uemek::SECOND_DEVICE),
        }
    }

    /// Whether the part has a backup-battery input (`VBACK`); only then does the RTC's domain survive the battery's
    /// removal ([`crate::Uem::reset`]). The UEMEK's is the UEM's as far as its descriptor table shows (the same
    /// handles) \[D\]. UEMCLite has none \[C: the manuals\].
    #[must_use]
    pub const fn has_backup_battery(self) -> bool {
        match self {
            Backend::UemkEdge | Backend::Uemek | Backend::Uem44 => true,
            Backend::UemcLite => false,
        }
    }

    /// The power modes' names in order (their count is part of the identity): the UEM family's seven, UEMCLite's five.
    #[must_use]
    pub const fn power_mode_names(self) -> &'static [&'static str] {
        match self {
            Backend::UemkEdge | Backend::Uemek | Backend::Uem44 => &UEM_MODE_NAMES,
            Backend::UemcLite => &UEMCLITE_MODE_NAMES,
        }
    }

    /// What the part calls the model's power state `state` ([`crate::mode`]), `None` for one it has no mode for. On
    /// UEMCLite the two states its manuals give no name, the phone off with its battery in and the power-up sequence,
    /// keep the family's; it never enters the backup cell's or the protection state.
    #[must_use]
    pub fn state_name(self, state: u8) -> Option<&'static str> {
        use crate::mode;
        match self {
            Backend::UemkEdge | Backend::Uemek | Backend::Uem44 => UEM_MODE_NAMES.get(usize::from(state)).copied(),
            Backend::UemcLite => match state {
                mode::PWR_ON => Some("ACTIVE"),
                mode::BACK_UP | mode::PROTECTION => None,
                _ => UEM_MODE_NAMES.get(usize::from(state)).copied(),
            },
        }
    }

    /// The register file at CBUS device 1.
    #[must_use]
    pub const fn regs(self) -> &'static RegTable<Uem> {
        match self {
            Backend::UemkEdge | Backend::Uem44 => &crate::regs::UEMK_EDGE_REGS,
            Backend::Uemek => &crate::regs::UEMEK_REGS,
            Backend::UemcLite => &crate::regs::UEMCLITE_REGS,
        }
    }

    /// The pure reader of each of those registers.
    pub(crate) const fn readers(self) -> &'static [Option<crate::uem::PureRead>; crate::NREGS] {
        match self {
            Backend::UemkEdge | Backend::Uemek | Backend::Uem44 => &crate::regs::READERS,
            Backend::UemcLite => &crate::regs::UEMCLITE_READERS,
        }
    }

    /// The register whose read side holds the battery's sample of a transmitted burst ([`crate::Uem::tx_burst`]),
    /// `None` on a part without one.
    #[must_use]
    pub const fn sample_reg(self) -> Option<u8> {
        match self {
            Backend::UemkEdge | Backend::Uemek | Backend::Uem44 => None,
            Backend::UemcLite => Some(crate::consts::REG_ADCSMP),
        }
    }

    /// Whether the charge PWM has the one slow rate. The UEMK's has two, by `CharCtrlR` bit 0. UEMCLite's firmware
    /// never writes that bit, and it measures the current `duty x 1000 / 256 + 20` ms after a cycle begins: a cycle
    /// is a second \[C:fw: 7.02, `0x01132E3E`\].
    #[must_use]
    pub const fn slow_pwm_only(self) -> bool {
        matches!(self, Backend::UemcLite)
    }

    /// The A/D's multiplexer slots on the wire, `CBCtrlR`'s channel field: 14 on the UEMK ([`crate::ADC_CHANNELS`])
    /// and on UEMCLite (its read routine's bound is 13 too \[C:fw\]), 15 on the UEMEK ([`crate::uemek::ADC_SLOTS`]).
    #[must_use]
    pub const fn adc_slots(self) -> u8 {
        match self {
            Backend::UemkEdge | Backend::Uem44 | Backend::UemcLite => crate::ADC_CHANNELS,
            Backend::Uemek => crate::uemek::ADC_SLOTS,
        }
    }

    /// What `VersionR`, device 1's register 0, answers: 0 on the UEMK (the older parts' path, the version field of
    /// `0x1A` \[S\]); [`crate::uemek::VERSION_R`] on the UEMEK. What a UEMCLite answers is not known \[U\]: 0 stands
    /// for that, and 7.02 only hands the value on in an information answer, no branch of it depends on it \[C:fw\].
    #[must_use]
    pub const fn version_r(self) -> u16 {
        match self {
            Backend::UemkEdge | Backend::Uem44 | Backend::UemcLite => 0,
            Backend::Uemek => crate::uemek::VERSION_R,
        }
    }

    /// The backend a catalogue's model key names ([`Backend::model_key`]), `None` for a key no register model serves.
    #[must_use]
    pub fn from_model_key(key: &str) -> Option<Backend> {
        Backend::ALL.into_iter().find(|b| b.model_key() == key)
    }
}
