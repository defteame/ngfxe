// SPDX-License-Identifier: MPL-2.0

//! The backends: which register model serves a companion part.
//!
//! A backend models the register map and the behaviour the firmware drives. The
//! power-mode count is part of the identity, not a parameter: UEM, UEMK, UEMEK and UEME have seven modes, UEMCLite five
//! that are not a subset of the seven \[C\].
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
//!
//! UEMCLite has five modes (`NO_SUPPLY`, `ACTING_DEAD`, `ACTIVE`, `SLEEP`, `CHARGING`, RM-74 p.166-167 \[C\]) and no
//! backup-battery input, so it would need a separate backend, not this one with a count changed. Its register map is
//! not established \[C for the identity\], so there is none (the descriptors hold the part's identity:
//! `ngfxe-desc`'s `companion::uem`).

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

/// A register model, chosen by the register map a part presents.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Backend {
    /// UEMK_EDGE: 32 CBUS registers, 7 power modes, a backup cell.
    UemkEdge,
    /// UEMEK: the UEM's 32 registers at CBUS device 1 and 18 more at device 2, 7 power modes, a backup cell.
    Uemek,
    /// UEM v4.4: the early light driver's encoding over the UEMK-compatible register file.
    Uem44,
}

impl Backend {
    /// Every register model this crate holds.
    pub const ALL: [Backend; 3] = [Backend::UemkEdge, Backend::Uemek, Backend::Uem44];

    /// The key a catalogue part names the model by (`CompanionPart.model`, `ngfxe-parts`).
    #[must_use]
    pub const fn model_key(self) -> &'static str {
        match self {
            Backend::UemkEdge => "uemk-edge",
            Backend::Uemek => "uemek",
            Backend::Uem44 => "uem-4.4",
        }
    }

    /// The model's name, which is also the device name every register diagnostic carries.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Backend::UemkEdge => "UEMK_EDGE",
            Backend::Uemek => "UEMEK",
            Backend::Uem44 => "UEM 4.4",
        }
    }

    /// The CBUS device of the part's second register file ([`crate::uemek::SECOND_DEVICE`] on the UEMEK), `None` for a
    /// part with one. The first is [`crate::CBUS_DEVICE`] on every backend.
    #[must_use]
    pub const fn second_device(self) -> Option<u8> {
        match self {
            Backend::UemkEdge | Backend::Uem44 => None,
            Backend::Uemek => Some(crate::uemek::SECOND_DEVICE),
        }
    }

    /// Whether the part has a backup-battery input (`VBACK`); only then does the RTC's domain survive a power-on reset.
    /// The UEMEK's is the UEM's as far as its descriptor table shows (the same handles) \[D\].
    #[must_use]
    pub const fn has_backup_battery(self) -> bool {
        match self {
            Backend::UemkEdge | Backend::Uemek | Backend::Uem44 => true,
        }
    }

    /// The power modes' names in order (their count is part of the identity): the UEM family's seven for both.
    #[must_use]
    pub const fn power_mode_names(self) -> &'static [&'static str] {
        match self {
            Backend::UemkEdge | Backend::Uemek | Backend::Uem44 => &UEM_MODE_NAMES,
        }
    }

    /// The register file at CBUS device 1.
    #[must_use]
    pub const fn regs(self) -> &'static RegTable<Uem> {
        match self {
            Backend::UemkEdge | Backend::Uem44 => &crate::regs::UEMK_EDGE_REGS,
            Backend::Uemek => &crate::regs::UEMEK_REGS,
        }
    }

    /// The A/D's multiplexer slots on the wire, `CBCtrlR`'s channel field: 14 on the UEMK ([`crate::ADC_CHANNELS`]),
    /// 15 on the UEMEK ([`crate::uemek::ADC_SLOTS`]).
    #[must_use]
    pub const fn adc_slots(self) -> u8 {
        match self {
            Backend::UemkEdge | Backend::Uem44 => crate::ADC_CHANNELS,
            Backend::Uemek => crate::uemek::ADC_SLOTS,
        }
    }

    /// What `VersionR`, device 1's register 0, answers: 0 on the UEMK (the older parts' path, the version field of
    /// `0x1A` \[S\]); [`crate::uemek::VERSION_R`] on the UEMEK.
    #[must_use]
    pub const fn version_r(self) -> u16 {
        match self {
            Backend::UemkEdge | Backend::Uem44 => 0,
            Backend::Uemek => crate::uemek::VERSION_R,
        }
    }

    /// The backend a catalogue's model key names ([`Backend::model_key`]), `None` for a key no register model serves.
    #[must_use]
    pub fn from_model_key(key: &str) -> Option<Backend> {
        Backend::ALL.into_iter().find(|b| b.model_key() == key)
    }
}
