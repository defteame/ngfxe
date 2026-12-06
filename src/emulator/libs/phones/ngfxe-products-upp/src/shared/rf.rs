// SPDX-License-Identifier: MPL-2.0

//! The RF die's point on a GSM UPP8M board: the SCU's RF control bus, the die's reset on GenIO 6.
//!
//! Every board of the family shares it. The line is the UPP's ("RESET (GENIO6) UPP→Helgo"), measured on RH-20's and
//! RM-37's boards, whose boots drive it alike: high twice, then low long before the DSP's first transfer \[C\] (04.08
//! `0x0144C9F0`, 03.10 `0x01431E7C`). The 3220's and the 5140's builds tune, receive and register on it \[C:run\]; the
//! 7250i's boards take it as the 6610i's literal \[D\]. Each board's RF part says which die answers (RH-20's HELGO73A,
//! RM-37's HLGA618A, the 7250i's either by HWID, the 3220's and the 5140's HELGO85).

use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{Attach, Fact};

/// The RF die on the SCU's RF control bus. Its reset input is GenIO 6, held high to reset \[D\] (`survey:dsp`).
pub const RF_BUS: Attach = Attach::Upp(UppPoint::RfBus {
    reset_genio: Fact::c(
        6,
        "survey:dsp; survey:boards (\"RESET (GENIO6) UPP→Helgo\", SYSMOD p.16); the MCU's boot pulses \
         the line (survey:dsp)",
    ),
    reset_active_high: Fact::d(
        true,
        "the MCU's boot pulses GenIO 6 high twice and leaves it low while the DSP programs the die (survey:dsp)",
    ),
});
